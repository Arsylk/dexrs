//! Integration tests for interactive sandbox evaluation (`EvalService`) wired into
//! `dexrs-server`: `ProjectManager::eval_method`, read-only `ServerApkContext`, MCP tool #29
//! `eval_method`, LSP extension `dexrs/eval`, and `NoopHookFactory` behavior (`docs/VM.md` §2–§3).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

use std::collections::{BTreeMap, VecDeque};
use std::fs;
use std::io::{self, BufReader, Cursor, Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::Duration;

use dexrs_ir::Fuel;
use dexrs_json::JsonValue;
use dexrs_model::{MethodId, Program};
use dexrs_plugin::{
    EvalApkContext, EvalArtifact, EvalArtifactKind, EvalCallerOverride, EvalCapturedEvent,
    EvalEventKind, EvalHttpMock, EvalMethodOverride, EvalMissingEnv, EvalMock, EvalOptions,
    EvalOverlay, EvalReport, EvalRequest, EvalResponse, EvalService, EvalSessionCallRequest,
    EvalSessionCloseResult, EvalSessionOpenResult, EvalSetupCall, EvalStaticChange, EvalStatus,
    EvalTraceEntry, EvalWire, MemberRef, PluginOptions, WireArray, WireValue,
};
use dexrs_server::lsp::{LspOptions, serve_stream as serve_lsp_stream};
use dexrs_server::mcp::{McpOptions, serve_stream as serve_mcp_stream};
use dexrs_server::project::{EvalSessionCallParams, EvalSessionOpenParams};
use dexrs_server::{
    ClassFilter, DiskCache, EvalMethodParams, EvalMethodTarget, HookFactory, HookSession,
    MAX_FRAME_BYTES, NoopHookSession, ProjectError, ProjectManager, ProjectSpec, RequestId,
    RpcMessage, RpcNotification, RpcRequest, RpcResponse, read_content_length_message,
    write_content_length_message,
};

static TEST_SEQ: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let seq = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("dexrs-eval-it-{}-{tag}-{seq}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn fixture(name: &str) -> PathBuf {
    dexrs_testkit::fixtures_dir().join(name)
}

// ---------------------------------------------------------------------------
// Synthetic APK builder (stored ZIP + AXML manifest + resources.arsc + assets)
// ---------------------------------------------------------------------------

fn crc32_ieee(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            if (crc & 1) != 0 {
                crc = (crc >> 1) ^ 0xEDB8_8320;
            } else {
                crc >>= 1;
            }
        }
    }
    !crc
}

fn build_stored_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for &(name, data) in entries {
        let offset = out.len() as u32;
        let crc = crc32_ieee(data);
        let size = data.len() as u32;
        let name_bytes = name.as_bytes();
        let name_len = name_bytes.len() as u16;

        // Local file header
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes()); // version needed
        out.extend_from_slice(&0u16.to_le_bytes()); // flags
        out.extend_from_slice(&0u16.to_le_bytes()); // method: stored
        out.extend_from_slice(&0u16.to_le_bytes()); // mod time
        out.extend_from_slice(&0u16.to_le_bytes()); // mod date
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // extra len
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(data);

        // Central directory header
        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes()); // version made by
        central.extend_from_slice(&20u16.to_le_bytes()); // version needed
        central.extend_from_slice(&0u16.to_le_bytes()); // flags
        central.extend_from_slice(&0u16.to_le_bytes()); // method: stored
        central.extend_from_slice(&0u16.to_le_bytes()); // mod time
        central.extend_from_slice(&0u16.to_le_bytes()); // mod date
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&name_len.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes()); // extra len
        central.extend_from_slice(&0u16.to_le_bytes()); // comment len
        central.extend_from_slice(&0u16.to_le_bytes()); // disk start
        central.extend_from_slice(&0u16.to_le_bytes()); // internal attrs
        central.extend_from_slice(&0u32.to_le_bytes()); // external attrs
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name_bytes);
    }
    let cd_offset = out.len() as u32;
    let cd_size = central.len() as u32;
    let count = entries.len() as u16;
    out.extend_from_slice(&central);

    // End of central directory
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // disk number
    out.extend_from_slice(&0u16.to_le_bytes()); // cd disk
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // comment len
    out
}

fn push_chunk_hdr(buf: &mut Vec<u8>, ty: u16, hdr: u16, size: u32) {
    buf.extend_from_slice(&ty.to_le_bytes());
    buf.extend_from_slice(&hdr.to_le_bytes());
    buf.extend_from_slice(&size.to_le_bytes());
}

fn encode_utf16_string_pool(strings: &[&str]) -> Vec<u8> {
    const RES_STRING_POOL_TYPE: u16 = 0x0001;
    let mut offsets = Vec::with_capacity(strings.len());
    let mut data = Vec::new();
    for &s in strings {
        offsets.push(data.len() as u32);
        let units: Vec<u16> = s.encode_utf16().collect();
        data.extend_from_slice(&(units.len() as u16).to_le_bytes());
        for u in units {
            data.extend_from_slice(&u.to_le_bytes());
        }
        data.extend_from_slice(&0u16.to_le_bytes());
    }
    while data.len() % 4 != 0 {
        data.push(0);
    }
    let hdr_size: u16 = 28;
    let strings_start = u32::from(hdr_size) + (strings.len() as u32) * 4;
    let total = strings_start + data.len() as u32;
    let mut chunk = Vec::with_capacity(total as usize);
    push_chunk_hdr(&mut chunk, RES_STRING_POOL_TYPE, hdr_size, total);
    chunk.extend_from_slice(&(strings.len() as u32).to_le_bytes());
    chunk.extend_from_slice(&0u32.to_le_bytes()); // style_count
    chunk.extend_from_slice(&0u32.to_le_bytes()); // flags (UTF-16)
    chunk.extend_from_slice(&strings_start.to_le_bytes());
    chunk.extend_from_slice(&0u32.to_le_bytes()); // styles_start
    for off in offsets {
        chunk.extend_from_slice(&off.to_le_bytes());
    }
    chunk.extend_from_slice(&data);
    chunk
}

/// Builds a minimal binary `AndroidManifest.xml` with `package` and `android:versionCode`.
fn build_manifest_axml(package: &str, version_code: i32) -> Vec<u8> {
    const RES_XML_TYPE: u16 = 0x0003;
    const RES_XML_START_ELEMENT_TYPE: u16 = 0x0102;
    const RES_XML_END_ELEMENT_TYPE: u16 = 0x0103;
    const RES_XML_RESOURCE_MAP_TYPE: u16 = 0x0180;
    const NO_INDEX: u32 = 0xFFFF_FFFF;
    const TYPE_STRING: u8 = 0x03;
    const TYPE_INT_DEC: u8 = 0x10;
    const ATTR_VERSION_CODE: u32 = 0x0101_021b;
    const ANDROID_NS: &str = "http://schemas.android.com/apk/res/android";

    // String pool indices:
    // 0: "versionCode" (mapped via resource map to ATTR_VERSION_CODE)
    // 1: "manifest"
    // 2: "package"
    // 3: <package>
    // 4: ANDROID_NS
    let pool =
        encode_utf16_string_pool(&["versionCode", "manifest", "package", package, ANDROID_NS]);

    let mut res_map = Vec::new();
    push_chunk_hdr(&mut res_map, RES_XML_RESOURCE_MAP_TYPE, 8, 12);
    res_map.extend_from_slice(&ATTR_VERSION_CODE.to_le_bytes());

    let start_total: u32 = 16 + 20 + 2 * 20;
    let mut start = Vec::with_capacity(start_total as usize);
    push_chunk_hdr(&mut start, RES_XML_START_ELEMENT_TYPE, 16, start_total);
    start.extend_from_slice(&1u32.to_le_bytes()); // line
    start.extend_from_slice(&NO_INDEX.to_le_bytes()); // comment
    start.extend_from_slice(&NO_INDEX.to_le_bytes()); // ns
    start.extend_from_slice(&1u32.to_le_bytes()); // name = "manifest"
    start.extend_from_slice(&20u16.to_le_bytes()); // attr_start
    start.extend_from_slice(&20u16.to_le_bytes()); // attr_size
    start.extend_from_slice(&2u16.to_le_bytes()); // attr_count
    start.extend_from_slice(&0u16.to_le_bytes()); // id_index
    start.extend_from_slice(&0u16.to_le_bytes()); // class_index
    start.extend_from_slice(&0u16.to_le_bytes()); // style_index

    // Attr 0: package="<package>"
    start.extend_from_slice(&NO_INDEX.to_le_bytes());
    start.extend_from_slice(&2u32.to_le_bytes());
    start.extend_from_slice(&3u32.to_le_bytes());
    start.extend_from_slice(&8u16.to_le_bytes());
    start.push(0);
    start.push(TYPE_STRING);
    start.extend_from_slice(&3u32.to_le_bytes());

    // Attr 1: android:versionCode=<version_code>
    start.extend_from_slice(&4u32.to_le_bytes()); // ns = ANDROID_NS
    start.extend_from_slice(&0u32.to_le_bytes()); // name = "versionCode"
    start.extend_from_slice(&NO_INDEX.to_le_bytes());
    start.extend_from_slice(&8u16.to_le_bytes());
    start.push(0);
    start.push(TYPE_INT_DEC);
    start.extend_from_slice(&(version_code as u32).to_le_bytes());

    let mut end = Vec::new();
    push_chunk_hdr(&mut end, RES_XML_END_ELEMENT_TYPE, 16, 24);
    end.extend_from_slice(&1u32.to_le_bytes());
    end.extend_from_slice(&NO_INDEX.to_le_bytes());
    end.extend_from_slice(&NO_INDEX.to_le_bytes());
    end.extend_from_slice(&1u32.to_le_bytes());

    let total = (8 + pool.len() + res_map.len() + start.len() + end.len()) as u32;
    let mut out = Vec::with_capacity(total as usize);
    push_chunk_hdr(&mut out, RES_XML_TYPE, 8, total);
    out.extend_from_slice(&pool);
    out.extend_from_slice(&res_map);
    out.extend_from_slice(&start);
    out.extend_from_slice(&end);
    out
}

/// Builds a minimal `resources.arsc` defining `0x7f010000` (`@string/<key_name> = <value>`).
fn build_single_string_arsc(package: &str, key_name: &str, value: &str) -> Vec<u8> {
    const RES_TABLE_TYPE: u16 = 0x0002;
    const RES_TABLE_PACKAGE_TYPE: u16 = 0x0200;
    const RES_TABLE_TYPE_TYPE: u16 = 0x0201;
    const TYPE_STRING: u8 = 0x03;

    let global_pool = encode_utf16_string_pool(&[value]);
    let type_pool = encode_utf16_string_pool(&["string"]);
    let key_pool = encode_utf16_string_pool(&[key_name]);

    // Type chunk (id = 1 -> 0x7f010000): 1 entry at offset 0.
    let config = [0u8; 48];
    let mut config_bytes = Vec::with_capacity(48);
    config_bytes.extend_from_slice(&(config.len() as u32).to_le_bytes());
    config_bytes.extend_from_slice(&config[4..]);

    let type_hdr_size = (20 + config_bytes.len()) as u16;
    let entries_start = u32::from(type_hdr_size) + 4; // 1 offset (u32)
    let entry_size = 16u32; // ResTable_entry (8) + Res_value (8)
    let type_total = entries_start + entry_size;
    let mut type_chunk = Vec::with_capacity(type_total as usize);
    push_chunk_hdr(
        &mut type_chunk,
        RES_TABLE_TYPE_TYPE,
        type_hdr_size,
        type_total,
    );
    type_chunk.push(1); // type_id = 1
    type_chunk.push(0); // flags = 0
    type_chunk.extend_from_slice(&0u16.to_le_bytes()); // res0
    type_chunk.extend_from_slice(&1u32.to_le_bytes()); // entry_count = 1
    type_chunk.extend_from_slice(&entries_start.to_le_bytes());
    type_chunk.extend_from_slice(&config_bytes);
    type_chunk.extend_from_slice(&0u32.to_le_bytes()); // entry[0] offset = 0
    // ResTable_entry + Res_value
    type_chunk.extend_from_slice(&8u16.to_le_bytes()); // entry.size
    type_chunk.extend_from_slice(&0u16.to_le_bytes()); // entry.flags
    type_chunk.extend_from_slice(&0u32.to_le_bytes()); // entry.key = 0 (key_name)
    type_chunk.extend_from_slice(&8u16.to_le_bytes()); // Res_value.size
    type_chunk.push(0); // res0
    type_chunk.push(TYPE_STRING);
    type_chunk.extend_from_slice(&0u32.to_le_bytes()); // data = global_pool[0]

    // Package chunk (288-byte header)
    let pkg_hdr: u16 = 288;
    let type_strings_off = u32::from(pkg_hdr);
    let key_strings_off = type_strings_off + type_pool.len() as u32;
    let pkg_total = key_strings_off + key_pool.len() as u32 + type_chunk.len() as u32;
    let mut pkg_chunk = Vec::with_capacity(pkg_total as usize);
    push_chunk_hdr(&mut pkg_chunk, RES_TABLE_PACKAGE_TYPE, pkg_hdr, pkg_total);
    pkg_chunk.extend_from_slice(&0x7fu32.to_le_bytes()); // package_id
    let mut name_units = [0u16; 128];
    for (dst, u) in name_units.iter_mut().zip(package.encode_utf16()) {
        *dst = u;
    }
    for u in name_units {
        pkg_chunk.extend_from_slice(&u.to_le_bytes());
    }
    pkg_chunk.extend_from_slice(&type_strings_off.to_le_bytes());
    pkg_chunk.extend_from_slice(&1u32.to_le_bytes()); // last_public_type
    pkg_chunk.extend_from_slice(&key_strings_off.to_le_bytes());
    pkg_chunk.extend_from_slice(&1u32.to_le_bytes()); // last_public_key
    pkg_chunk.extend_from_slice(&0u32.to_le_bytes()); // type_id_offset
    pkg_chunk.extend_from_slice(&type_pool);
    pkg_chunk.extend_from_slice(&key_pool);
    pkg_chunk.extend_from_slice(&type_chunk);

    // Table root chunk
    let table_total = (12 + global_pool.len() + pkg_chunk.len()) as u32;
    let mut table = Vec::with_capacity(table_total as usize);
    push_chunk_hdr(&mut table, RES_TABLE_TYPE, 12, table_total);
    table.extend_from_slice(&1u32.to_le_bytes()); // package_count = 1
    table.extend_from_slice(&global_pool);
    table.extend_from_slice(&pkg_chunk);
    table
}

// ---------------------------------------------------------------------------
// Fake EvalService & HookFactory for decoupled testing
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct ObservedCall {
    thread_name: String,
    method_desc: String,
    lifted_blocks: Option<usize>,
    package_name: Option<String>,
    version_code: Option<i64>,
    apk_min_sdk: Option<u32>,
    dex_sources_len: usize,
    res_string: Option<String>,
    res_missing: Option<String>,
    asset_config: Option<Vec<u8>>,
    asset_nested: Option<Vec<u8>>,
    asset_traversal_dotdot: Option<Vec<u8>>,
    asset_traversal_nested: Option<Vec<u8>>,
    asset_huge_capped: Option<Vec<u8>>,
    args: Vec<WireValue>,
    mocks: Vec<EvalMock>,
    max_fuel: u64,
    max_depth: usize,
    use_jdk_helper: bool,
    trace_calls: bool,
    caller: Option<EvalCallerOverride>,
    min_sdk: Option<u32>,
    silent_logging: bool,
    wires: Vec<EvalWire>,
    overlays: Vec<EvalOverlay>,
    target_method_override: Option<EvalMethodOverride>,
    device: Option<String>,
    use_runidbg: bool,
    runidbg_path: Option<PathBuf>,
    setup_calls: Vec<EvalSetupCall>,
    trace_limit: Option<usize>,
    trace_program_only: bool,
    trace_include: Vec<String>,
    trace_exclude: Vec<String>,
    capture_calls: Vec<String>,
    http_mocks: Vec<EvalHttpMock>,
}

#[derive(Clone, Debug)]
struct ObservedSessionOpen {
    thread_name: String,
    session_id: String,
    package_name: Option<String>,
    dex_sources_len: usize,
    options: EvalOptions,
}

#[derive(Clone, Debug)]
struct ObservedSessionCall {
    thread_name: String,
    session_id: String,
    request: EvalSessionCallRequest,
}

struct FakeSessionState {
    apk_ctx: Arc<dyn EvalApkContext>,
    total_calls: u64,
    total_fuel: u64,
    artifacts: Vec<EvalArtifact>,
    events: Vec<EvalCapturedEvent>,
}

struct FakeEvalService {
    reports: Mutex<VecDeque<EvalReport>>,
    calls: Mutex<Vec<ObservedCall>>,
    next_session: AtomicU64,
    sessions: Mutex<BTreeMap<String, FakeSessionState>>,
    session_opens: Mutex<Vec<ObservedSessionOpen>>,
    session_calls: Mutex<Vec<ObservedSessionCall>>,
    session_closes: Mutex<Vec<String>>,
    attempted_session_closes: Mutex<Vec<String>>,
}

impl FakeEvalService {
    fn new(responses: Vec<EvalResponse>) -> Self {
        Self::with_reports(responses.into_iter().map(EvalReport::from).collect())
    }

    fn with_reports(reports: Vec<EvalReport>) -> Self {
        Self {
            reports: Mutex::new(reports.into()),
            calls: Mutex::new(Vec::new()),
            next_session: AtomicU64::new(1),
            sessions: Mutex::new(BTreeMap::new()),
            session_opens: Mutex::new(Vec::new()),
            session_calls: Mutex::new(Vec::new()),
            session_closes: Mutex::new(Vec::new()),
            attempted_session_closes: Mutex::new(Vec::new()),
        }
    }

    fn take_calls(&self) -> Vec<ObservedCall> {
        std::mem::take(&mut *self.calls.lock().unwrap())
    }

    fn take_session_opens(&self) -> Vec<ObservedSessionOpen> {
        std::mem::take(&mut *self.session_opens.lock().unwrap())
    }

    fn take_session_calls(&self) -> Vec<ObservedSessionCall> {
        std::mem::take(&mut *self.session_calls.lock().unwrap())
    }

    fn take_session_closes(&self) -> Vec<String> {
        std::mem::take(&mut *self.session_closes.lock().unwrap())
    }

    fn take_attempted_session_closes(&self) -> Vec<String> {
        std::mem::take(&mut *self.attempted_session_closes.lock().unwrap())
    }

    fn expire_session(&self, session_id: &str) -> bool {
        self.sessions.lock().unwrap().remove(session_id).is_some()
    }
}

impl EvalService for FakeEvalService {
    fn eval_method(
        &self,
        program: &Program<'_>,
        lift: &(dyn Fn(MethodId, &mut Fuel) -> Option<dexrs_ir::MethodIr> + Sync),
        apk_ctx: Option<&dyn EvalApkContext>,
        req: &EvalRequest,
    ) -> EvalResponse {
        self.eval_method_with_options(program, lift, apk_ctx, req, &EvalOptions::default())
            .unwrap()
            .response
    }

    fn eval_method_with_options(
        &self,
        program: &Program<'_>,
        lift: &(dyn Fn(MethodId, &mut Fuel) -> Option<dexrs_ir::MethodIr> + Sync),
        apk_ctx: Option<&dyn EvalApkContext>,
        req: &EvalRequest,
        opts: &EvalOptions,
    ) -> Result<EvalReport, String> {
        let thread_name = thread::current().name().unwrap_or("").to_owned();
        let method_desc = match &opts.target_method_override {
            Some(EvalMethodOverride::FullDescriptor(desc)) => desc.clone(),
            Some(EvalMethodOverride::ByClassAndName {
                class,
                name,
                descriptor,
            }) => format!("{class}->{name}{}", descriptor.as_deref().unwrap_or("")),
            None => program.symbols().method_descriptor(req.method),
        };
        let mut lift_fuel = Fuel::new(1_000_000);
        let lifted_blocks = lift(req.method, &mut lift_fuel).map(|ir| ir.blocks.len());

        let (
            package_name,
            version_code,
            apk_min_sdk,
            dex_sources_len,
            res_string,
            res_missing,
            asset_config,
            asset_nested,
            asset_traversal_dotdot,
            asset_traversal_nested,
            asset_huge_capped,
        ) = match apk_ctx {
            Some(ctx) => (
                ctx.package_name().map(ToOwned::to_owned),
                ctx.version_code(),
                ctx.min_sdk(),
                ctx.dex_sources().map_or(0, |v| v.len()),
                ctx.string_resource(0x7f01_0000),
                ctx.string_resource(0x7f01_9999),
                ctx.read_asset("config.txt"),
                ctx.read_asset("nested/key.bin"),
                ctx.read_asset("../AndroidManifest.xml"),
                ctx.read_asset("nested/../../AndroidManifest.xml"),
                ctx.read_asset("huge.bin"),
            ),
            None => (
                None, None, None, 0, None, None, None, None, None, None, None,
            ),
        };

        self.calls.lock().unwrap().push(ObservedCall {
            thread_name,
            method_desc,
            lifted_blocks,
            package_name,
            version_code,
            apk_min_sdk,
            dex_sources_len,
            res_string,
            res_missing,
            asset_config,
            asset_nested,
            asset_traversal_dotdot,
            asset_traversal_nested,
            asset_huge_capped,
            args: req.args.clone(),
            mocks: req.mocks.clone(),
            max_fuel: req.max_fuel,
            max_depth: req.max_depth,
            use_jdk_helper: req.use_jdk_helper,
            trace_calls: req.trace_calls,
            caller: req.caller.clone(),
            min_sdk: opts.min_sdk,
            silent_logging: opts.silent_logging,
            wires: opts.wires.clone(),
            overlays: opts.overlays.clone(),
            target_method_override: opts.target_method_override.clone(),
            device: opts.device.clone(),
            use_runidbg: opts.use_runidbg,
            runidbg_path: opts.runidbg_path.clone(),
            setup_calls: opts.setup_calls.clone(),
            trace_limit: opts.trace_limit,
            trace_program_only: opts.trace_program_only,
            trace_include: opts.trace_include.clone(),
            trace_exclude: opts.trace_exclude.clone(),
            capture_calls: opts.capture_calls.clone(),
            http_mocks: opts.http_mocks.clone(),
        });

        Ok(self.reports.lock().unwrap().pop_front().unwrap_or_else(|| {
            EvalReport::from(EvalResponse {
                status: EvalStatus::Void,
                value: None,
                threw_class: None,
                threw_message: None,
                stack_trace: Vec::new(),
                refusal: None,
                trace: Vec::new(),
                mutated_statics: Vec::new(),
                fuel_used: 1,
            })
        }))
    }

    fn open_eval_session(
        &self,
        apk_ctx: Arc<dyn EvalApkContext>,
        opts: &EvalOptions,
    ) -> Result<EvalSessionOpenResult, String> {
        let thread_name = thread::current().name().unwrap_or("").to_owned();
        let seq = self.next_session.fetch_add(1, Ordering::Relaxed);
        let session_id = format!("fake-sess-{seq}");
        let package_name = apk_ctx.package_name().map(ToOwned::to_owned);
        let dex_sources_len = apk_ctx.dex_sources().map_or(0, |v| v.len());

        let mut setup_reports = Vec::with_capacity(opts.setup_calls.len());
        let mut total_fuel = 0u64;
        for _ in &opts.setup_calls {
            let rep = EvalReport::from(EvalResponse {
                status: EvalStatus::Void,
                value: None,
                threw_class: None,
                threw_message: None,
                stack_trace: Vec::new(),
                refusal: None,
                trace: Vec::new(),
                mutated_statics: Vec::new(),
                fuel_used: 5,
            });
            total_fuel += rep.response.fuel_used;
            setup_reports.push(rep);
        }

        self.session_opens
            .lock()
            .unwrap()
            .push(ObservedSessionOpen {
                thread_name,
                session_id: session_id.clone(),
                package_name,
                dex_sources_len,
                options: opts.clone(),
            });

        self.sessions.lock().unwrap().insert(
            session_id.clone(),
            FakeSessionState {
                apk_ctx,
                total_calls: 0,
                total_fuel,
                artifacts: Vec::new(),
                events: Vec::new(),
            },
        );

        Ok(EvalSessionOpenResult {
            session_id: session_id.into_boxed_str(),
            setup_reports,
        })
    }

    fn call_eval_session(
        &self,
        session_id: &str,
        req: &EvalSessionCallRequest,
    ) -> Result<EvalReport, String> {
        let thread_name = thread::current().name().unwrap_or("").to_owned();
        let mut sessions = self.sessions.lock().unwrap();
        let Some(state) = sessions.get_mut(session_id) else {
            return Err(format!("unknown or closed eval session `{session_id}`"));
        };
        let report = self.reports.lock().unwrap().pop_front().unwrap_or_else(|| {
            EvalReport::from(EvalResponse {
                status: EvalStatus::Returned,
                value: Some(WireValue::Int(42)),
                threw_class: None,
                threw_message: None,
                stack_trace: Vec::new(),
                refusal: None,
                trace: Vec::new(),
                mutated_statics: Vec::new(),
                fuel_used: 10,
            })
        });
        let _ = state.apk_ctx.package_name();
        state.total_calls += 1;
        state.total_fuel += report.response.fuel_used;
        state.artifacts.extend(report.artifacts.iter().cloned());
        state.events.extend(report.events.iter().cloned());
        drop(sessions);

        self.session_calls
            .lock()
            .unwrap()
            .push(ObservedSessionCall {
                thread_name,
                session_id: session_id.to_owned(),
                request: req.clone(),
            });

        Ok(report)
    }

    fn close_eval_session(&self, session_id: &str) -> Result<EvalSessionCloseResult, String> {
        self.attempted_session_closes
            .lock()
            .unwrap()
            .push(session_id.to_owned());
        let state = self
            .sessions
            .lock()
            .unwrap()
            .remove(session_id)
            .ok_or_else(|| format!("unknown or already closed eval session `{session_id}`"))?;
        self.session_closes
            .lock()
            .unwrap()
            .push(session_id.to_owned());
        Ok(EvalSessionCloseResult {
            closed: true,
            total_calls: state.total_calls,
            total_fuel: state.total_fuel,
            artifacts: state.artifacts,
            events: state.events,
        })
    }
}

struct FakeHookFactory {
    eval: Arc<FakeEvalService>,
}

impl HookFactory for FakeHookFactory {
    fn create(
        &self,
        plugins: &[String],
        plugin_options: &[(String, String)],
    ) -> Result<(PluginOptions, Box<dyn HookSession>), String> {
        if !plugins.is_empty() || !plugin_options.is_empty() {
            return Err("unexpected plugins".to_owned());
        }
        Ok((PluginOptions::new(), Box::new(NoopHookSession)))
    }

    fn eval_service(&self) -> Option<&dyn EvalService> {
        Some(&*self.eval)
    }
}

fn find_sample_methods(
    mgr: &ProjectManager,
    pid: &dexrs_server::ProjectId,
) -> (String, String, String, String) {
    let classes = mgr
        .list_classes(pid, &ClassFilter::default(), 100, None)
        .unwrap();
    for cls in &classes.items {
        let outline = mgr.class_outline(pid, &cls.descriptor).unwrap();
        for m in &outline.outline.methods {
            if m.has_code && m.name.as_ref() != "<init>" && m.name.as_ref() != "<clinit>" {
                // Check if this method name is unique in this class.
                let same_name_count = outline
                    .outline
                    .methods
                    .iter()
                    .filter(|other| other.name == m.name)
                    .count();
                if same_name_count == 1 {
                    return (
                        cls.descriptor.to_string(),
                        m.name.to_string(),
                        m.proto_descriptor.to_string(),
                        m.descriptor.to_string(),
                    );
                }
            }
        }
    }
    panic!("fixture DEX had no unique coded method");
}

struct OverloadedMethod {
    class_desc: String,
    name: String,
    overloads: Vec<(String, String)>,
}

fn find_overloaded_method(
    mgr: &ProjectManager,
    pid: &dexrs_server::ProjectId,
) -> Option<OverloadedMethod> {
    let classes = mgr
        .list_classes(pid, &ClassFilter::default(), 200, None)
        .unwrap();
    for cls in &classes.items {
        let outline = mgr.class_outline(pid, &cls.descriptor).unwrap();
        let mut by_name: std::collections::BTreeMap<&str, Vec<(String, String)>> =
            std::collections::BTreeMap::new();
        for m in &outline.outline.methods {
            by_name
                .entry(&m.name)
                .or_default()
                .push((m.proto_descriptor.to_string(), m.descriptor.to_string()));
        }
        for (name, overloads) in by_name {
            if overloads.len() > 1 {
                return Some(OverloadedMethod {
                    class_desc: cls.descriptor.to_string(),
                    name: name.to_owned(),
                    overloads,
                });
            }
        }
    }
    None
}

// ---------------------------------------------------------------------------
// 1. ProjectManager::eval_method + compute lane + ServerApkContext + resolution
// ---------------------------------------------------------------------------

#[test]
fn project_manager_eval_runs_on_compute_lane_with_apk_context_and_lift() {
    let tmp = TempDir::new("pm-eval");
    let dex_bytes = fs::read(fixture("java-invoke.dex")).unwrap();
    let manifest_bytes = build_manifest_axml("com.example.evaltest", 42);
    let arsc_bytes =
        build_single_string_arsc("com.example.evaltest", "api_key", "secret-from-arsc");
    let huge_asset = vec![0x41u8; 4 * 1024 * 1024 + 16];
    let apk_bytes = build_stored_zip(&[
        ("classes.dex", &dex_bytes),
        ("AndroidManifest.xml", &manifest_bytes),
        ("resources.arsc", &arsc_bytes),
        ("assets/config.txt", b"hello-asset"),
        ("assets/nested/key.bin", b"\xde\xad\xbe\xef"),
        ("assets/huge.bin", &huge_asset),
    ]);
    let apk_path = tmp.0.join("sample.apk");
    fs::write(&apk_path, &apk_bytes).unwrap();

    let fake_eval = Arc::new(FakeEvalService::new(vec![
        EvalResponse {
            status: EvalStatus::Returned,
            value: Some(WireValue::string("ok-1")),
            threw_class: None,
            threw_message: None,
            stack_trace: Vec::new(),
            refusal: None,
            trace: Vec::new(),
            mutated_statics: Vec::new(),
            fuel_used: 77,
        },
        EvalResponse {
            status: EvalStatus::Returned,
            value: Some(WireValue::Int(99)),
            threw_class: None,
            threw_message: None,
            stack_trace: Vec::new(),
            refusal: None,
            trace: Vec::new(),
            mutated_statics: Vec::new(),
            fuel_used: 12,
        },
        EvalResponse {
            status: EvalStatus::Void,
            value: None,
            threw_class: None,
            threw_message: None,
            stack_trace: Vec::new(),
            refusal: None,
            trace: Vec::new(),
            mutated_statics: Vec::new(),
            fuel_used: 5,
        },
    ]));

    let cache = DiskCache::new(tmp.0.join("cache"));
    let mgr = ProjectManager::new(
        cache,
        Arc::new(FakeHookFactory {
            eval: Arc::clone(&fake_eval),
        }),
    )
    .unwrap();

    let mut spec = ProjectSpec::new(&apk_path);
    spec.project_file = Some(tmp.0.join("sample.dexrs-project.json"));
    let summary = mgr.open_project(spec).unwrap();

    let (class_desc, method_name, proto_desc, full_desc) = find_sample_methods(&mgr, &summary.id);
    let cancel = AtomicBool::new(false);

    // 1. Resolve by full DEX descriptor.
    let resp1 = mgr
        .eval_method(
            &summary.id,
            EvalMethodParams {
                target: EvalMethodTarget::FullDescriptor(full_desc.clone()),
                args: vec![WireValue::Int(7), WireValue::string("arg")],
                mocks: vec![EvalMock {
                    member: MemberRef::new("Landroid/os/Build;", "MODEL", "Ljava/lang/String;"),
                    return_value: WireValue::string("Pixel"),
                }],
                max_fuel: 50_000,
                max_depth: 16,
                use_jdk_helper: true,
                trace_calls: true,
                caller: Some(EvalCallerOverride {
                    class_name: "com.example.Main".into(),
                    method_name: "onCreate".into(),
                    file_name: Some("Main.java".into()),
                    line_number: 10,
                }),
                min_sdk: None,
                silent_logging: true,
                wires: Vec::new(),
                overlays: Vec::new(),
                ..EvalMethodParams::default()
            },
            &cancel,
        )
        .unwrap();
    assert_eq!(resp1.status, EvalStatus::Returned);
    assert_eq!(resp1.value, Some(WireValue::string("ok-1")));

    // 2. Resolve by (class, name) without descriptor (unique match).
    let resp2 = mgr
        .eval_method(
            &summary.id,
            EvalMethodParams {
                target: EvalMethodTarget::ByClassAndName {
                    class: class_desc.clone(),
                    name: method_name.clone(),
                    descriptor: None,
                },
                args: Vec::new(),
                mocks: Vec::new(),
                max_fuel: 0,
                max_depth: 0,
                use_jdk_helper: false,
                trace_calls: false,
                caller: None,
                min_sdk: None,
                silent_logging: true,
                wires: Vec::new(),
                overlays: Vec::new(),
                ..EvalMethodParams::default()
            },
            &cancel,
        )
        .unwrap();
    assert_eq!(resp2.value, Some(WireValue::Int(99)));

    // 3. Resolve by (class, name, Some(proto)).
    let resp3 = mgr
        .eval_method(
            &summary.id,
            EvalMethodParams {
                target: EvalMethodTarget::ByClassAndName {
                    class: class_desc,
                    name: method_name,
                    descriptor: Some(proto_desc),
                },
                args: Vec::new(),
                mocks: Vec::new(),
                max_fuel: 1000,
                max_depth: 4,
                use_jdk_helper: false,
                trace_calls: false,
                caller: None,
                min_sdk: None,
                silent_logging: true,
                wires: Vec::new(),
                overlays: Vec::new(),
                ..EvalMethodParams::default()
            },
            &cancel,
        )
        .unwrap();
    assert_eq!(resp3.status, EvalStatus::Void);

    // Inspect recorded calls!
    let calls = fake_eval.take_calls();
    assert_eq!(calls.len(), 3);
    let c0 = &calls[0];
    assert!(
        c0.thread_name.starts_with("dexrs-comp-"),
        "eval_method must execute on compute lane, got thread `{}`",
        c0.thread_name
    );
    assert_eq!(c0.method_desc, full_desc);
    assert!(
        c0.lifted_blocks.is_some_and(|n| n > 0),
        "lift callback must lift real DEX IR"
    );
    assert_eq!(c0.package_name.as_deref(), Some("com.example.evaltest"));
    assert_eq!(c0.version_code, Some(42));
    assert_eq!(c0.apk_min_sdk, None);
    assert_eq!(c0.dex_sources_len, 1);
    assert_eq!(c0.res_string.as_deref(), Some("secret-from-arsc"));
    assert_eq!(c0.res_missing, None);
    assert_eq!(c0.asset_config.as_deref(), Some(b"hello-asset".as_slice()));
    assert_eq!(
        c0.asset_nested.as_deref(),
        Some(b"\xde\xad\xbe\xef".as_slice())
    );
    assert_eq!(c0.asset_traversal_dotdot, None);
    assert_eq!(c0.asset_traversal_nested, None);
    assert_eq!(c0.asset_huge_capped, None);
    assert_eq!(c0.max_fuel, 50_000);
    assert_eq!(c0.max_depth, 16);
    assert!(c0.use_jdk_helper);
    assert!(c0.trace_calls);
    assert_eq!(c0.args.len(), 2);
    assert_eq!(c0.mocks.len(), 1);
    assert_eq!(c0.caller.as_ref().map(|c| c.line_number), Some(10));

    // 4. Ambiguous overload resolution lists available overloads.
    let mut found_ov = None;
    for candidate in [
        "java-invoke.dex",
        "java-types.dex",
        "java-naming.dex",
        "java-generics.dex",
        "java-interfaces.dex",
        "java-arith.dex",
    ] {
        let ov_dex = tmp.0.join(candidate);
        fs::copy(fixture(candidate), &ov_dex).unwrap();
        let mut ov_spec = ProjectSpec::new(&ov_dex);
        ov_spec.project_file = Some(tmp.0.join(format!("{candidate}.dexrs-project.json")));
        let ov_sum = mgr.open_project(ov_spec).unwrap();
        if let Some(hit) = find_overloaded_method(&mgr, &ov_sum.id) {
            found_ov = Some((ov_sum.id, hit));
            break;
        }
    }
    let (
        ov_pid,
        OverloadedMethod {
            class_desc: ov_cls,
            name: ov_name,
            overloads,
        },
    ) = found_ov.expect("at least one fixture DEX must have overloaded methods");

    let ambig_err = mgr
        .eval_method(
            &ov_pid,
            EvalMethodParams {
                target: EvalMethodTarget::ByClassAndName {
                    class: ov_cls.clone(),
                    name: ov_name.clone(),
                    descriptor: None,
                },
                args: Vec::new(),
                mocks: Vec::new(),
                max_fuel: 1000,
                max_depth: 8,
                use_jdk_helper: false,
                trace_calls: false,
                caller: None,
                min_sdk: None,
                silent_logging: true,
                wires: Vec::new(),
                overlays: Vec::new(),
                ..EvalMethodParams::default()
            },
            &cancel,
        )
        .unwrap_err();
    let err_msg = ambig_err.to_string();
    assert!(
        matches!(ambig_err, ProjectError::InvalidInput(_)),
        "{err_msg}"
    );
    assert!(err_msg.contains("ambiguous"), "{err_msg}");
    for (_, full) in &overloads {
        assert!(
            err_msg.contains(full),
            "missing overload `{full}` in `{err_msg}`"
        );
    }

    // Disambiguating with `descriptor` succeeds!
    let (want_proto, want_full) = &overloads[0];
    mgr.eval_method(
        &ov_pid,
        EvalMethodParams {
            target: EvalMethodTarget::ByClassAndName {
                class: ov_cls,
                name: ov_name,
                descriptor: Some(want_proto.clone()),
            },
            args: Vec::new(),
            mocks: Vec::new(),
            max_fuel: 1000,
            max_depth: 8,
            use_jdk_helper: false,
            trace_calls: false,
            caller: None,
            min_sdk: None,
            silent_logging: true,
            wires: Vec::new(),
            overlays: Vec::new(),
            ..EvalMethodParams::default()
        },
        &cancel,
    )
    .unwrap();
    let ov_calls = fake_eval.take_calls();
    assert_eq!(ov_calls.len(), 1);
    assert_eq!(&ov_calls[0].method_desc, want_full);
}

// ---------------------------------------------------------------------------
// 2. MCP tools/list (#29) + tools/call eval_method (Returned / Threw / Refused)
// ---------------------------------------------------------------------------

fn mcp_req(id: i64, method: &str, params: Option<JsonValue>) -> String {
    let mut members = vec![
        ("jsonrpc".to_owned(), JsonValue::str("2.0")),
        ("id".to_owned(), JsonValue::int(id)),
        ("method".to_owned(), JsonValue::str(method)),
    ];
    if let Some(p) = params {
        members.push(("params".to_owned(), p));
    }
    JsonValue::Object(members).to_json()
}

fn run_mcp_lines(mgr: Arc<ProjectManager>, lines: &[String]) -> Vec<JsonValue> {
    let mut input = String::new();
    for l in lines {
        input.push_str(l);
        input.push('\n');
    }
    let mut out = Vec::new();
    serve_mcp_stream(
        mgr,
        McpOptions::default(),
        Cursor::new(input.into_bytes()),
        &mut out,
    )
    .unwrap();
    String::from_utf8(out)
        .unwrap()
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| JsonValue::parse(l).unwrap())
        .collect()
}

fn by_id(resps: &[JsonValue], id: i64) -> &JsonValue {
    resps
        .iter()
        .find(|r| r.get("id").and_then(JsonValue::as_i64) == Some(id))
        .unwrap_or_else(|| panic!("missing MCP response for id={id}; got {resps:?}"))
}

fn parse_mcp_tool_json(resp: &JsonValue) -> (bool, JsonValue) {
    let result = resp.get("result").expect("MCP tool result");
    let is_err = result
        .get("isError")
        .and_then(JsonValue::as_bool)
        .unwrap_or(false);
    let text = result.get("content").unwrap().items()[0]
        .get("text")
        .and_then(JsonValue::as_string)
        .unwrap();
    let parsed = JsonValue::parse(&text).unwrap_or_else(|_| JsonValue::str(&text));
    (is_err, parsed)
}

#[test]
fn mcp_eval_method_tool_returned_threw_refused_and_typed_args() {
    let tmp = TempDir::new("mcp-eval");
    let dex_copy = tmp.0.join("invoke.dex");
    fs::copy(fixture("java-invoke.dex"), &dex_copy).unwrap();

    let fake_eval = Arc::new(FakeEvalService::new(vec![
        EvalResponse {
            status: EvalStatus::Returned,
            value: Some(WireValue::Array(WireArray::Byte(vec![
                0xca_u8 as i8,
                0xfe_u8 as i8,
                0xba_u8 as i8,
                0xbe_u8 as i8,
            ]))),
            threw_class: None,
            threw_message: None,
            stack_trace: Vec::new(),
            refusal: None,
            trace: vec![EvalTraceEntry {
                depth: 0,
                method: "La/B;->m()V".into(),
                args_summary: "()".into(),
                outcome: "returned byte[4]".into(),
            }],
            mutated_statics: vec![EvalStaticChange {
                field: "La/B;->KEY:Ljava/lang/String;".into(),
                value: WireValue::string("k1"),
            }],
            fuel_used: 321,
        },
        EvalResponse {
            status: EvalStatus::Threw,
            value: None,
            threw_class: Some("Ljava/lang/IllegalArgumentException;".into()),
            threw_message: Some("bad key".into()),
            stack_trace: vec!["com.example.Main.onCreate(Main.java:42)".into()],
            refusal: None,
            trace: Vec::new(),
            mutated_statics: Vec::new(),
            fuel_used: 44,
        },
        EvalResponse {
            status: EvalStatus::Refused,
            value: None,
            threw_class: None,
            threw_message: None,
            stack_trace: Vec::new(),
            refusal: Some("fuel budget exhausted".into()),
            trace: Vec::new(),
            mutated_statics: Vec::new(),
            fuel_used: 1000,
        },
    ]));

    let cache = DiskCache::new(tmp.0.join("cache"));
    let mgr = Arc::new(
        ProjectManager::new(
            cache,
            Arc::new(FakeHookFactory {
                eval: Arc::clone(&fake_eval),
            }),
        )
        .unwrap(),
    );
    let mut spec = ProjectSpec::new(&dex_copy);
    spec.project_file = Some(tmp.0.join("invoke.dexrs-project.json"));
    let summary = mgr.open_project(spec).unwrap();
    let (_, _, _, full_desc) = find_sample_methods(&mgr, &summary.id);

    let init = mcp_req(
        1,
        "initialize",
        Some(JsonValue::object([
            ("protocolVersion", JsonValue::str("2025-03-26")),
            (
                "capabilities",
                JsonValue::object(Vec::<(&str, JsonValue)>::new()),
            ),
            (
                "clientInfo",
                JsonValue::object([
                    ("name", JsonValue::str("test")),
                    ("version", JsonValue::str("1")),
                ]),
            ),
        ])),
    );
    let initialized = JsonValue::object([
        ("jsonrpc", JsonValue::str("2.0")),
        ("method", JsonValue::str("notifications/initialized")),
    ])
    .to_json();
    let list_tools = mcp_req(2, "tools/list", None);

    let call_returned = mcp_req(
        3,
        "tools/call",
        Some(JsonValue::object([
            ("name", JsonValue::str("eval_method")),
            (
                "arguments",
                JsonValue::parse(&format!(
                    r#"{{
                        "project": "{}",
                        "method": "{full_desc}",
                        "args": [
                            null,
                            true,
                            42,
                            "hello",
                            {{"type":"byte[]","base64":"AQID"}},
                            {{"type":"byte[]","hex":"dead"}},
                            {{"type":"long","value":"9223372036854775807"}},
                            {{"type":"String[]","values":["x", null]}}
                        ],
                        "mocks": [
                            {{"class":"Landroid/os/Build;","name":"BRAND","descriptor":"Ljava/lang/String;","return":"google"}}
                        ],
                        "max_fuel": 25000,
                        "max_depth": 12,
                        "use_jdk_helper": true,
                        "trace_calls": true,
                        "caller": {{"class":"com.example.Main","method":"onCreate","file":"Main.java","line":42}}
                    }}"#,
                    summary.id.as_str()
                ))
                .unwrap(),
            ),
        ])),
    );

    let call_threw = mcp_req(
        4,
        "tools/call",
        Some(JsonValue::object([
            ("name", JsonValue::str("eval_method")),
            (
                "arguments",
                JsonValue::object([("method", JsonValue::str(&full_desc))]),
            ),
        ])),
    );

    let call_refused = mcp_req(
        5,
        "tools/call",
        Some(JsonValue::object([
            ("name", JsonValue::str("eval_method")),
            (
                "arguments",
                JsonValue::object([
                    ("method", JsonValue::str(&full_desc)),
                    ("max_fuel", JsonValue::int(1000)),
                ]),
            ),
        ])),
    );

    let resps_1 = run_mcp_lines(
        Arc::clone(&mgr),
        &[init.clone(), initialized.clone(), list_tools, call_returned],
    );
    let resps_2 = run_mcp_lines(
        Arc::clone(&mgr),
        &[init.clone(), initialized.clone(), call_threw],
    );
    let resps_3 = run_mcp_lines(Arc::clone(&mgr), &[init, initialized, call_refused]);

    // Check tools/list (#32 + annotations)
    let tools = by_id(&resps_1, 2)
        .get("result")
        .unwrap()
        .get("tools")
        .unwrap()
        .items();
    assert_eq!(tools.len(), 32);
    let eval_tool = tools
        .iter()
        .find(|t| t.get("name").and_then(JsonValue::as_string).as_deref() == Some("eval_method"))
        .expect("eval_method in tools/list");
    let ann = eval_tool.get("annotations").unwrap();
    assert_eq!(
        ann.get("readOnlyHint").and_then(JsonValue::as_bool),
        Some(true)
    );
    assert_eq!(
        ann.get("destructiveHint").and_then(JsonValue::as_bool),
        Some(false)
    );
    assert_eq!(
        ann.get("idempotentHint").and_then(JsonValue::as_bool),
        Some(false)
    );
    assert_eq!(
        ann.get("openWorldHint").and_then(JsonValue::as_bool),
        Some(false)
    );
    assert_eq!(
        eval_tool
            .get("inputSchema")
            .and_then(|s| s.get("properties"))
            .and_then(|p| p.get("max_depth"))
            .and_then(|d| d.get("maximum"))
            .and_then(JsonValue::as_i64),
        Some(64)
    );

    // Check Returned
    let (is_err, payload) = parse_mcp_tool_json(by_id(&resps_1, 3));
    assert!(!is_err, "{payload}");
    assert_eq!(
        payload
            .get("project_id")
            .and_then(JsonValue::as_string)
            .as_deref(),
        Some(summary.id.as_str())
    );
    assert_eq!(
        payload
            .get("status")
            .and_then(JsonValue::as_string)
            .as_deref(),
        Some("returned")
    );
    assert_eq!(
        payload
            .get("value")
            .unwrap()
            .get("hex")
            .and_then(JsonValue::as_string)
            .as_deref(),
        Some("cafebabe")
    );
    assert_eq!(payload.get("trace").unwrap().items().len(), 1);
    assert_eq!(payload.get("mutatedStatics").unwrap().items().len(), 1);
    assert_eq!(
        payload.get("fuelUsed").and_then(JsonValue::as_u64),
        Some(321)
    );

    // Check Threw
    let (is_err, payload) = parse_mcp_tool_json(by_id(&resps_2, 4));
    assert!(!is_err, "{payload}");
    assert_eq!(
        payload
            .get("status")
            .and_then(JsonValue::as_string)
            .as_deref(),
        Some("threw")
    );
    assert_eq!(
        payload
            .get("threw")
            .unwrap()
            .get("class")
            .and_then(JsonValue::as_string)
            .as_deref(),
        Some("Ljava/lang/IllegalArgumentException;")
    );
    assert_eq!(
        payload
            .get("threw")
            .unwrap()
            .get("message")
            .and_then(JsonValue::as_string)
            .as_deref(),
        Some("bad key")
    );
    assert_eq!(payload.get("stackTrace").unwrap().items().len(), 1);

    // Check Refused
    let (is_err, payload) = parse_mcp_tool_json(by_id(&resps_3, 5));
    assert!(!is_err, "{payload}");
    assert_eq!(
        payload
            .get("status")
            .and_then(JsonValue::as_string)
            .as_deref(),
        Some("refused")
    );
    assert_eq!(
        payload
            .get("refusal")
            .and_then(JsonValue::as_string)
            .as_deref(),
        Some("fuel budget exhausted")
    );

    // Verify parsed typed args arrived accurately at EvalService
    let calls = fake_eval.take_calls();
    assert_eq!(calls.len(), 3);
    assert_eq!(
        calls[0].args,
        vec![
            WireValue::Null("Ljava/lang/Object;".into()),
            WireValue::Boolean(true),
            WireValue::Int(42),
            WireValue::string("hello"),
            WireValue::Array(WireArray::Byte(vec![1, 2, 3])),
            WireValue::Array(WireArray::Byte(vec![0xde_u8 as i8, 0xad_u8 as i8])),
            WireValue::Long(i64::MAX),
            WireValue::Array(WireArray::Ref {
                ty: "[Ljava/lang/String;".into(),
                items: vec![
                    WireValue::string("x"),
                    WireValue::Null("Ljava/lang/String;".into()),
                ],
            }),
        ]
    );
    assert_eq!(calls[0].mocks.len(), 1);
    assert_eq!(calls[0].max_fuel, 25_000);
    assert_eq!(calls[0].max_depth, 12);
    assert!(calls[0].use_jdk_helper);
    assert!(calls[0].trace_calls);
    assert_eq!(calls[0].caller.as_ref().unwrap().line_number, 42);
}

// ---------------------------------------------------------------------------
// 3. LSP `dexrs/eval` extension
// ---------------------------------------------------------------------------

struct PipeInner {
    buf: VecDeque<u8>,
    closed: bool,
}

struct MemPipe;

impl MemPipe {
    fn pair() -> (PipeReader, PipeWriter) {
        let shared = Arc::new((
            Mutex::new(PipeInner {
                buf: VecDeque::new(),
                closed: false,
            }),
            Condvar::new(),
        ));
        (
            PipeReader {
                state: Arc::clone(&shared),
            },
            PipeWriter { state: shared },
        )
    }
}

struct PipeReader {
    state: Arc<(Mutex<PipeInner>, Condvar)>,
}

impl Read for PipeReader {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let (lock, cv) = &*self.state;
        let mut guard = lock.lock().unwrap();
        while guard.buf.is_empty() && !guard.closed {
            let (g, _) = cv.wait_timeout(guard, Duration::from_secs(5)).unwrap();
            guard = g;
        }
        let mut n = 0;
        while n < out.len() {
            if let Some(b) = guard.buf.pop_front() {
                out[n] = b;
                n += 1;
            } else {
                break;
            }
        }
        Ok(n)
    }
}

struct PipeWriter {
    state: Arc<(Mutex<PipeInner>, Condvar)>,
}

impl Write for PipeWriter {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        let (lock, cv) = &*self.state;
        let mut guard = lock.lock().unwrap();
        guard.buf.extend(data);
        cv.notify_all();
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Drop for PipeWriter {
    fn drop(&mut self) {
        let (lock, cv) = &*self.state;
        let mut guard = lock.lock().unwrap();
        guard.closed = true;
        cv.notify_all();
    }
}

fn send_lsp_req(writer: &mut PipeWriter, id: i64, method: &str, params: Option<JsonValue>) {
    write_content_length_message(
        writer,
        &RpcMessage::Request(RpcRequest {
            id: RequestId::Int(id),
            method: method.to_owned(),
            params,
        }),
    )
    .unwrap();
}

fn send_lsp_notif(writer: &mut PipeWriter, method: &str, params: Option<JsonValue>) {
    write_content_length_message(
        writer,
        &RpcMessage::Notification(RpcNotification {
            method: method.to_owned(),
            params,
        }),
    )
    .unwrap();
}

fn recv_lsp_response(reader: &mut BufReader<PipeReader>, want_id: i64) -> RpcResponse {
    loop {
        let msg = read_content_length_message(reader, MAX_FRAME_BYTES)
            .unwrap()
            .expect("LSP message");
        if let RpcMessage::Response(resp) = msg {
            let id = match &resp {
                RpcResponse::Ok { id, .. } => Some(id),
                RpcResponse::Err { id, .. } => id.as_ref(),
            };
            if id == Some(&RequestId::Int(want_id)) {
                return resp;
            }
        }
    }
}

#[test]
fn lsp_dexrs_eval_returns_expected_json_and_handles_noop_factory() {
    let tmp = TempDir::new("lsp-eval");
    let dex_copy = tmp.0.join("invoke.dex");
    fs::copy(fixture("java-invoke.dex"), &dex_copy).unwrap();

    let fake_eval = Arc::new(FakeEvalService::new(vec![
        EvalResponse {
            status: EvalStatus::Returned,
            value: Some(WireValue::string("lsp-ok")),
            threw_class: None,
            threw_message: None,
            stack_trace: Vec::new(),
            refusal: None,
            trace: Vec::new(),
            mutated_statics: Vec::new(),
            fuel_used: 55,
        },
        EvalResponse {
            status: EvalStatus::Threw,
            value: None,
            threw_class: Some("Ljava/lang/NullPointerException;".into()),
            threw_message: None,
            stack_trace: vec!["a.b.C.m(C.java:7)".into()],
            refusal: None,
            trace: Vec::new(),
            mutated_statics: Vec::new(),
            fuel_used: 19,
        },
    ]));

    let cache = DiskCache::new(tmp.0.join("cache"));
    let mgr = Arc::new(
        ProjectManager::new(
            cache,
            Arc::new(FakeHookFactory {
                eval: Arc::clone(&fake_eval),
            }),
        )
        .unwrap(),
    );
    let mut spec = ProjectSpec::new(&dex_copy);
    spec.project_file = Some(tmp.0.join("invoke.dexrs-project.json"));
    let summary = mgr.open_project(spec).unwrap();
    let (cls_desc, method_name, proto_desc, full_desc) = find_sample_methods(&mgr, &summary.id);

    let (srv_r, mut cli_w) = MemPipe::pair();
    let (cli_r, srv_w) = MemPipe::pair();
    let mgr_bg = Arc::clone(&mgr);
    let srv_handle = thread::spawn(move || {
        serve_lsp_stream(mgr_bg, LspOptions::default(), srv_r, srv_w).unwrap();
    });

    let mut reader = BufReader::new(cli_r);

    // Initialize handshake
    send_lsp_req(
        &mut cli_w,
        1,
        "initialize",
        Some(JsonValue::object([(
            "capabilities",
            JsonValue::object(Vec::<(&str, JsonValue)>::new()),
        )])),
    );
    assert!(matches!(
        recv_lsp_response(&mut reader, 1),
        RpcResponse::Ok { .. }
    ));

    send_lsp_notif(&mut cli_w, "initialized", None);

    // Call `dexrs/eval` by full `method` with camelCase options
    send_lsp_req(
        &mut cli_w,
        2,
        "dexrs/eval",
        Some(
            JsonValue::parse(&format!(
                r#"{{
                    "project": "{}",
                    "method": "{full_desc}",
                    "args": [123, {{"type":"char","value":"Z"}}],
                    "maxFuel": 9000,
                    "maxDepth": 10,
                    "useJdkHelper": true,
                    "traceCalls": true,
                    "caller": {{"class":"a.B","method":"run","file":"B.java","line":3}}
                }}"#,
                summary.id.as_str()
            ))
            .unwrap(),
        ),
    );
    let RpcResponse::Ok { result, .. } = recv_lsp_response(&mut reader, 2) else {
        panic!("expected Ok response for dexrs/eval");
    };
    assert_eq!(
        result
            .get("projectId")
            .and_then(JsonValue::as_string)
            .as_deref(),
        Some(summary.id.as_str())
    );
    assert_eq!(
        result
            .get("status")
            .and_then(JsonValue::as_string)
            .as_deref(),
        Some("returned")
    );
    assert_eq!(
        result
            .get("value")
            .unwrap()
            .get("value")
            .and_then(JsonValue::as_string)
            .as_deref(),
        Some("lsp-ok")
    );
    assert_eq!(result.get("fuelUsed").and_then(JsonValue::as_u64), Some(55));

    // Call `dexrs/eval` by (class, name, descriptor)
    send_lsp_req(
        &mut cli_w,
        3,
        "dexrs/eval",
        Some(JsonValue::object([
            ("class", JsonValue::str(&cls_desc)),
            ("name", JsonValue::str(&method_name)),
            ("descriptor", JsonValue::str(&proto_desc)),
        ])),
    );
    let RpcResponse::Ok {
        result: threw_res, ..
    } = recv_lsp_response(&mut reader, 3)
    else {
        panic!("expected Ok response for dexrs/eval threw");
    };
    assert_eq!(
        threw_res
            .get("status")
            .and_then(JsonValue::as_string)
            .as_deref(),
        Some("threw")
    );
    assert_eq!(
        threw_res
            .get("threw")
            .unwrap()
            .get("class")
            .and_then(JsonValue::as_string)
            .as_deref(),
        Some("Ljava/lang/NullPointerException;")
    );

    // Shutdown cleanly
    send_lsp_req(&mut cli_w, 99, "shutdown", None);
    let _ = recv_lsp_response(&mut reader, 99);
    send_lsp_notif(&mut cli_w, "exit", None);
    drop(cli_w);
    srv_handle.join().unwrap();

    let calls = fake_eval.take_calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0].args,
        vec![WireValue::Int(123), WireValue::Char(b'Z' as u16)]
    );
    assert_eq!(calls[0].max_fuel, 9000);
    assert_eq!(calls[0].max_depth, 10);
    assert!(calls[0].use_jdk_helper);
    assert!(calls[0].trace_calls);
}

// ---------------------------------------------------------------------------
// 4. NoopHookFactory returns clean error across ProjectManager, MCP, and LSP
// ---------------------------------------------------------------------------

#[test]
fn noop_hook_factory_returns_clean_error_without_panicking() {
    let tmp = TempDir::new("noop-eval");
    let dex_copy = tmp.0.join("invoke.dex");
    fs::copy(fixture("java-invoke.dex"), &dex_copy).unwrap();

    let mgr = Arc::new(ProjectManager::with_defaults(tmp.0.join("cache")).unwrap());
    let mut spec = ProjectSpec::new(&dex_copy);
    spec.project_file = Some(tmp.0.join("invoke.dexrs-project.json"));
    let summary = mgr.open_project(spec).unwrap();
    let (_, _, _, full_desc) = find_sample_methods(&mgr, &summary.id);
    let cancel = AtomicBool::new(false);

    // 1. ProjectManager::eval_method
    let err = mgr
        .eval_method(
            &summary.id,
            EvalMethodParams {
                target: EvalMethodTarget::FullDescriptor(full_desc.clone()),
                args: Vec::new(),
                mocks: Vec::new(),
                max_fuel: 1000,
                max_depth: 8,
                use_jdk_helper: false,
                trace_calls: false,
                caller: None,
                min_sdk: None,
                silent_logging: true,
                wires: Vec::new(),
                overlays: Vec::new(),
                ..EvalMethodParams::default()
            },
            &cancel,
        )
        .unwrap_err();
    assert!(
        err.to_string()
            .contains("evaluation service is not available in this server build"),
        "{err}"
    );

    // 2. MCP eval_method
    let init = mcp_req(
        1,
        "initialize",
        Some(JsonValue::object([
            ("protocolVersion", JsonValue::str("2025-03-26")),
            (
                "capabilities",
                JsonValue::object(Vec::<(&str, JsonValue)>::new()),
            ),
            (
                "clientInfo",
                JsonValue::object([
                    ("name", JsonValue::str("test")),
                    ("version", JsonValue::str("1")),
                ]),
            ),
        ])),
    );
    let initialized = JsonValue::object([
        ("jsonrpc", JsonValue::str("2.0")),
        ("method", JsonValue::str("notifications/initialized")),
    ])
    .to_json();
    let call = mcp_req(
        2,
        "tools/call",
        Some(JsonValue::object([
            ("name", JsonValue::str("eval_method")),
            (
                "arguments",
                JsonValue::object([("method", JsonValue::str(&full_desc))]),
            ),
        ])),
    );
    let resps = run_mcp_lines(Arc::clone(&mgr), &[init, initialized, call]);
    let (is_err, payload) = parse_mcp_tool_json(by_id(&resps, 2));
    assert!(is_err, "expected MCP tool error, got {payload}");
    assert!(
        payload
            .to_json()
            .contains("evaluation service is not available in this server build"),
        "{payload}"
    );

    // 3. LSP dexrs/eval
    let (srv_r, mut cli_w) = MemPipe::pair();
    let (cli_r, srv_w) = MemPipe::pair();
    let mgr_bg = Arc::clone(&mgr);
    let srv_handle = thread::spawn(move || {
        serve_lsp_stream(mgr_bg, LspOptions::default(), srv_r, srv_w).unwrap();
    });
    let mut reader = BufReader::new(cli_r);
    send_lsp_req(
        &mut cli_w,
        1,
        "initialize",
        Some(JsonValue::object([(
            "capabilities",
            JsonValue::object(Vec::<(&str, JsonValue)>::new()),
        )])),
    );
    let _ = recv_lsp_response(&mut reader, 1);
    send_lsp_notif(&mut cli_w, "initialized", None);
    send_lsp_req(
        &mut cli_w,
        2,
        "dexrs/eval",
        Some(JsonValue::object([("method", JsonValue::str(&full_desc))])),
    );
    let RpcResponse::Err { error: rpc_err, .. } = recv_lsp_response(&mut reader, 2) else {
        panic!("expected LSP RPC error for NoopHookFactory");
    };
    assert!(
        rpc_err
            .message
            .contains("evaluation service is not available in this server build"),
        "{rpc_err:?}"
    );
    send_lsp_req(&mut cli_w, 99, "shutdown", None);
    let _ = recv_lsp_response(&mut reader, 99);
    send_lsp_notif(&mut cli_w, "exit", None);
    drop(cli_w);
    srv_handle.join().unwrap();
}

// ---------------------------------------------------------------------------
// 5. Security regression: unpacked APK directory symlink escape & bad paths
// ---------------------------------------------------------------------------

#[cfg(unix)]
#[test]
fn unpacked_dir_read_asset_rejects_intermediate_and_leaf_symlinks_and_bad_paths() {
    use std::os::unix::fs::symlink;

    type AssetProbeEntry = (&'static str, Option<Vec<u8>>);

    struct SymlinkProbeEvalService {
        results: Mutex<Vec<AssetProbeEntry>>,
    }

    impl EvalService for SymlinkProbeEvalService {
        fn eval_method(
            &self,
            _program: &Program<'_>,
            _lift: &(dyn Fn(MethodId, &mut Fuel) -> Option<dexrs_ir::MethodIr> + Sync),
            apk_ctx: Option<&dyn EvalApkContext>,
            _req: &EvalRequest,
        ) -> EvalResponse {
            let ctx = apk_ctx.expect("ServerApkContext must be provided");
            let mut out = self.results.lock().unwrap();
            for path in [
                "ok.txt",
                "sub/secret.txt",
                "leaf_link.txt",
                "C:secret",
                "/ok.txt",
                "./ok.txt",
                "sub/../ok.txt",
            ] {
                out.push((path, ctx.read_asset(path)));
            }
            EvalResponse {
                status: EvalStatus::Void,
                value: None,
                threw_class: None,
                threw_message: None,
                stack_trace: Vec::new(),
                refusal: None,
                trace: Vec::new(),
                mutated_statics: Vec::new(),
                fuel_used: 1,
            }
        }
    }

    struct ProbeFactory(Arc<SymlinkProbeEvalService>);

    impl HookFactory for ProbeFactory {
        fn create(
            &self,
            _plugins: &[String],
            _plugin_options: &[(String, String)],
        ) -> Result<(PluginOptions, Box<dyn HookSession>), String> {
            Ok((PluginOptions::new(), Box::new(NoopHookSession)))
        }

        fn eval_service(&self) -> Option<&dyn EvalService> {
            Some(&*self.0)
        }
    }

    let tmp = TempDir::new("unpacked-symlink");
    let outside = tmp.0.join("outside");
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("secret.txt"), b"TOP-SECRET").unwrap();

    let unpacked = tmp.0.join("unpacked_apk");
    let assets_dir = unpacked.join("assets");
    fs::create_dir_all(&assets_dir).unwrap();
    fs::copy(fixture("java-invoke.dex"), unpacked.join("classes.dex")).unwrap();
    fs::write(assets_dir.join("ok.txt"), b"allowed-asset").unwrap();
    // Intermediate directory symlink escaping `assets/`
    symlink(&outside, assets_dir.join("sub")).unwrap();
    // Leaf file symlink escaping `assets/`
    symlink(outside.join("secret.txt"), assets_dir.join("leaf_link.txt")).unwrap();

    let probe = Arc::new(SymlinkProbeEvalService {
        results: Mutex::new(Vec::new()),
    });
    let mgr = ProjectManager::new(
        DiskCache::new(tmp.0.join("cache")),
        Arc::new(ProbeFactory(Arc::clone(&probe))),
    )
    .unwrap();
    let mut spec = ProjectSpec::new(&unpacked);
    spec.project_file = Some(tmp.0.join("unpacked.dexrs-project.json"));
    let summary = mgr.open_project(spec).unwrap();
    let (_, _, _, full_desc) = find_sample_methods(&mgr, &summary.id);
    let cancel = AtomicBool::new(false);

    mgr.eval_method(
        &summary.id,
        EvalMethodParams {
            target: EvalMethodTarget::FullDescriptor(full_desc),
            args: Vec::new(),
            mocks: Vec::new(),
            max_fuel: 1000,
            max_depth: 8,
            use_jdk_helper: false,
            trace_calls: false,
            caller: None,
            min_sdk: None,
            silent_logging: true,
            wires: Vec::new(),
            overlays: Vec::new(),
            ..EvalMethodParams::default()
        },
        &cancel,
    )
    .unwrap();

    let observed = probe.results.lock().unwrap();
    assert_eq!(observed.len(), 7);
    assert_eq!(observed[0], ("ok.txt", Some(b"allowed-asset".to_vec())));
    assert_eq!(
        observed[1],
        ("sub/secret.txt", None),
        "intermediate symlink escape must be rejected"
    );
    assert_eq!(
        observed[2],
        ("leaf_link.txt", None),
        "leaf symlink escape must be rejected"
    );
    assert_eq!(observed[3], ("C:secret", None));
    assert_eq!(observed[4], ("/ok.txt", None));
    assert_eq!(observed[5], ("./ok.txt", None));
    assert_eq!(observed[6], ("sub/../ok.txt", None));
}

// ---------------------------------------------------------------------------
// 6. LSP `dexrs/eval` strict -32602 parameter validation
// ---------------------------------------------------------------------------

#[test]
fn lsp_dexrs_eval_rejects_malformed_param_types_and_conflicting_project_aliases() {
    let tmp = TempDir::new("lsp-eval-validate");
    let dex_copy = tmp.0.join("invoke.dex");
    fs::copy(fixture("java-invoke.dex"), &dex_copy).unwrap();

    let fake_eval = Arc::new(FakeEvalService::new(Vec::new()));
    let mgr = Arc::new(
        ProjectManager::new(
            DiskCache::new(tmp.0.join("cache")),
            Arc::new(FakeHookFactory {
                eval: Arc::clone(&fake_eval),
            }),
        )
        .unwrap(),
    );
    let mut spec = ProjectSpec::new(&dex_copy);
    spec.project_file = Some(tmp.0.join("invoke.dexrs-project.json"));
    let summary = mgr.open_project(spec).unwrap();
    let (_, _, _, full_desc) = find_sample_methods(&mgr, &summary.id);

    let (srv_r, mut cli_w) = MemPipe::pair();
    let (cli_r, srv_w) = MemPipe::pair();
    let mgr_bg = Arc::clone(&mgr);
    let srv_handle = thread::spawn(move || {
        serve_lsp_stream(mgr_bg, LspOptions::default(), srv_r, srv_w).unwrap();
    });
    let mut reader = BufReader::new(cli_r);

    send_lsp_req(
        &mut cli_w,
        1,
        "initialize",
        Some(JsonValue::object([(
            "capabilities",
            JsonValue::object(Vec::<(&str, JsonValue)>::new()),
        )])),
    );
    let _ = recv_lsp_response(&mut reader, 1);
    send_lsp_notif(&mut cli_w, "initialized", None);

    let bad_cases = [
        format!(r#"{{"method":"{full_desc}","useJdkHelper":"true"}}"#),
        format!(r#"{{"method":"{full_desc}","traceCalls":1}}"#),
        r#"{"method":123}"#.to_owned(),
        r#"{"class":true,"name":"foo"}"#.to_owned(),
        r#"{"class":"La/B;","name":42}"#.to_owned(),
        r#"{"class":"La/B;","name":"foo","descriptor":[]}"#.to_owned(),
        format!(
            r#"{{"projectId":"{}","project":"0000000000000000","method":"{full_desc}"}}"#,
            summary.id.as_str()
        ),
        format!(
            r#"{{"projectId":"{}","project_id":"0000000000000000","method":"{full_desc}"}}"#,
            summary.id.as_str()
        ),
    ];

    for (idx, body) in bad_cases.iter().enumerate() {
        let req_id = (idx as i64) + 10;
        send_lsp_req(
            &mut cli_w,
            req_id,
            "dexrs/eval",
            Some(JsonValue::parse(body).unwrap()),
        );
        let RpcResponse::Err { error, .. } = recv_lsp_response(&mut reader, req_id) else {
            panic!("expected -32602 error for `{body}`");
        };
        assert_eq!(
            error.code, -32602,
            "expected -32602 for `{body}`, got {error:?}"
        );
    }

    send_lsp_req(&mut cli_w, 99, "shutdown", None);
    let _ = recv_lsp_response(&mut reader, 99);
    send_lsp_notif(&mut cli_w, "exit", None);
    drop(cli_w);
    srv_handle.join().unwrap();
}

// ---------------------------------------------------------------------------
// 7. Wave 11A-3: default use_jdk_helper=true, wires, overlays, min_sdk,
//    silent_logging, and missing_env round-trip across MCP & LSP
// ---------------------------------------------------------------------------

#[test]
fn mcp_and_lsp_eval_defaults_wires_overlays_min_sdk_and_missing_env_round_trip() {
    let tmp = TempDir::new("eval-w11a3");
    let dex_copy = tmp.0.join("invoke.dex");
    fs::copy(fixture("java-invoke.dex"), &dex_copy).unwrap();

    let missing_entry = EvalMissingEnv {
        kind: "method".to_owned(),
        class: "Landroid/provider/Settings$Secure;".to_owned(),
        name: "getString".to_owned(),
        descriptor: "(Landroid/content/ContentResolver;Ljava/lang/String;)Ljava/lang/String;"
            .to_owned(),
        reason: "unmodelled method".to_owned(),
        caller: Some("Lcom/example/App;->id()Ljava/lang/String;".to_owned()),
        suggested_mock:
            "--mock 'Landroid/provider/Settings$Secure;->getString(Landroid/content/ContentResolver;Ljava/lang/String;)Ljava/lang/String;=str:0000000000000000'"
                .to_owned(),
    };

    let fake_eval = Arc::new(FakeEvalService::with_reports(vec![
        // 1. MCP default call (use_jdk_helper omitted -> true, silent_logging omitted -> true)
        EvalReport {
            response: EvalResponse {
                status: EvalStatus::Refused,
                value: None,
                threw_class: None,
                threw_message: None,
                stack_trace: Vec::new(),
                refusal: Some("unmodelled".into()),
                trace: Vec::new(),
                mutated_statics: Vec::new(),
                fuel_used: 11,
            },
            missing_env: vec![missing_entry.clone()],
            artifacts: Vec::new(),
            events: Vec::new(),
        },
        // 2. MCP explicit options (use_jdk_helper: false, silent_logging: false, min_sdk: 26, wires, overlays)
        EvalReport::from(EvalResponse {
            status: EvalStatus::Returned,
            value: Some(WireValue::Int(77)),
            threw_class: None,
            threw_message: None,
            stack_trace: Vec::new(),
            refusal: None,
            trace: Vec::new(),
            mutated_statics: Vec::new(),
            fuel_used: 22,
        }),
        // 3. LSP default call (useJdkHelper omitted -> true, missing_env serialized)
        EvalReport {
            response: EvalResponse {
                status: EvalStatus::Refused,
                value: None,
                threw_class: None,
                threw_message: None,
                stack_trace: Vec::new(),
                refusal: Some("unmodelled".into()),
                trace: Vec::new(),
                mutated_statics: Vec::new(),
                fuel_used: 33,
            },
            missing_env: vec![missing_entry],
            artifacts: Vec::new(),
            events: Vec::new(),
        },
        // 4. LSP explicit camelCase options
        EvalReport::from(EvalResponse {
            status: EvalStatus::Returned,
            value: Some(WireValue::Int(88)),
            threw_class: None,
            threw_message: None,
            stack_trace: Vec::new(),
            refusal: None,
            trace: Vec::new(),
            mutated_statics: Vec::new(),
            fuel_used: 44,
        }),
    ]));

    let mgr = Arc::new(
        ProjectManager::new(
            DiskCache::new(tmp.0.join("cache")),
            Arc::new(FakeHookFactory {
                eval: Arc::clone(&fake_eval),
            }),
        )
        .unwrap(),
    );
    let mut spec = ProjectSpec::new(&dex_copy);
    spec.project_file = Some(tmp.0.join("invoke.dexrs-project.json"));
    let summary = mgr.open_project(spec).unwrap();
    let (_, _, _, full_desc) = find_sample_methods(&mgr, &summary.id);

    // MCP calls
    let init = mcp_req(
        1,
        "initialize",
        Some(JsonValue::object([
            ("protocolVersion", JsonValue::str("2025-03-26")),
            (
                "capabilities",
                JsonValue::object(Vec::<(&str, JsonValue)>::new()),
            ),
            (
                "clientInfo",
                JsonValue::object([
                    ("name", JsonValue::str("test")),
                    ("version", JsonValue::str("1")),
                ]),
            ),
        ])),
    );
    let initialized = JsonValue::object([
        ("jsonrpc", JsonValue::str("2.0")),
        ("method", JsonValue::str("notifications/initialized")),
    ])
    .to_json();
    let list_tools = mcp_req(2, "tools/list", None);
    let mcp_default = mcp_req(
        3,
        "tools/call",
        Some(JsonValue::object([
            ("name", JsonValue::str("eval_method")),
            (
                "arguments",
                JsonValue::object([("method", JsonValue::str(&full_desc))]),
            ),
        ])),
    );
    let mcp_full = mcp_req(
        4,
        "tools/call",
        Some(JsonValue::object([
            ("name", JsonValue::str("eval_method")),
            (
                "arguments",
                JsonValue::parse(&format!(
                    r#"{{
                        "method": "{full_desc}",
                        "use_jdk_helper": false,
                        "min_sdk": 26,
                        "silent_logging": false,
                        "wires": [
                            {{"target": "Lcom/example/A;->bad()I", "replacement": "Lprobe/K;->good()I"}}
                        ],
                        "overlays": [
                            {{"dex_path": "/tmp/probe.dex"}},
                            {{"filename": "K.java", "java_source": "package probe; public class K {{ public static int good() {{ return 77; }} }}"}}
                        ]
                    }}"#
                ))
                .unwrap(),
            ),
        ])),
    );

    let resps_1 = run_mcp_lines(
        Arc::clone(&mgr),
        &[init.clone(), initialized.clone(), list_tools, mcp_default],
    );
    let resps_2 = run_mcp_lines(Arc::clone(&mgr), &[init, initialized, mcp_full]);

    // Check MCP schema documents use_jdk_helper default true + new properties
    let tools = by_id(&resps_1, 2)
        .get("result")
        .unwrap()
        .get("tools")
        .unwrap()
        .items();
    let eval_tool = tools
        .iter()
        .find(|t| t.get("name").and_then(JsonValue::as_string).as_deref() == Some("eval_method"))
        .unwrap();
    let props = eval_tool
        .get("inputSchema")
        .unwrap()
        .get("properties")
        .unwrap();
    assert!(
        props
            .get("use_jdk_helper")
            .and_then(|p| p.get("description"))
            .and_then(JsonValue::as_string)
            .unwrap()
            .contains("default: true")
    );
    assert!(props.get("min_sdk").is_some());
    assert!(props.get("silent_logging").is_some());
    assert!(props.get("wires").is_some());
    assert!(props.get("overlays").is_some());

    // Check MCP response 1 has `missing_env`
    let (is_err, payload1) = parse_mcp_tool_json(by_id(&resps_1, 3));
    assert!(!is_err, "{payload1}");
    let env1 = payload1.get("missing_env").unwrap().items();
    assert_eq!(env1.len(), 1);
    assert_eq!(
        env1[0]
            .get("class")
            .and_then(JsonValue::as_string)
            .as_deref(),
        Some("Landroid/provider/Settings$Secure;")
    );

    // Check MCP response 2 omits empty `missing_env`
    let (is_err, payload2) = parse_mcp_tool_json(by_id(&resps_2, 4));
    assert!(!is_err, "{payload2}");
    assert!(payload2.get("missing_env").is_none());

    // LSP calls
    let (srv_r, mut cli_w) = MemPipe::pair();
    let (cli_r, srv_w) = MemPipe::pair();
    let mgr_bg = Arc::clone(&mgr);
    let srv_handle = thread::spawn(move || {
        serve_lsp_stream(mgr_bg, LspOptions::default(), srv_r, srv_w).unwrap();
    });
    let mut reader = BufReader::new(cli_r);
    send_lsp_req(
        &mut cli_w,
        1,
        "initialize",
        Some(JsonValue::object([(
            "capabilities",
            JsonValue::object(Vec::<(&str, JsonValue)>::new()),
        )])),
    );
    let _ = recv_lsp_response(&mut reader, 1);
    send_lsp_notif(&mut cli_w, "initialized", None);

    send_lsp_req(
        &mut cli_w,
        2,
        "dexrs/eval",
        Some(JsonValue::object([("method", JsonValue::str(&full_desc))])),
    );
    let RpcResponse::Ok { result: lsp_r1, .. } = recv_lsp_response(&mut reader, 2) else {
        panic!("expected LSP ok");
    };
    assert_eq!(lsp_r1.get("missing_env").unwrap().items().len(), 1);

    send_lsp_req(
        &mut cli_w,
        3,
        "dexrs/eval",
        Some(
            JsonValue::parse(&format!(
                r#"{{
                    "method": "{full_desc}",
                    "useJdkHelper": false,
                    "minSdk": 28,
                    "silentLogging": false,
                    "wires": [
                        {{"targetClass": "Lcom/example/B;", "targetName": "x", "targetDescriptor": "()I", "replacementClass": "Lprobe/H;", "replacementName": "y", "replacementDescriptor": "()I"}}
                    ],
                    "overlays": [
                        {{"javaPath": "/tmp/H.java"}}
                    ]
                }}"#
            ))
            .unwrap(),
        ),
    );
    let RpcResponse::Ok { result: lsp_r2, .. } = recv_lsp_response(&mut reader, 3) else {
        panic!("expected LSP ok");
    };
    assert!(lsp_r2.get("missing_env").is_none());

    send_lsp_req(&mut cli_w, 99, "shutdown", None);
    let _ = recv_lsp_response(&mut reader, 99);
    send_lsp_notif(&mut cli_w, "exit", None);
    drop(cli_w);
    srv_handle.join().unwrap();

    // Verify all 4 observed calls!
    let calls = fake_eval.take_calls();
    assert_eq!(calls.len(), 4);
    // Call 0: MCP defaults
    assert!(
        calls[0].use_jdk_helper,
        "MCP default use_jdk_helper must be true"
    );
    assert!(
        calls[0].silent_logging,
        "MCP default silent_logging must be true"
    );
    assert_eq!(calls[0].min_sdk, None);
    assert!(calls[0].wires.is_empty());
    assert!(calls[0].overlays.is_empty());

    // Call 1: MCP explicit
    assert!(!calls[1].use_jdk_helper);
    assert!(!calls[1].silent_logging);
    assert_eq!(calls[1].min_sdk, Some(26));
    assert_eq!(calls[1].wires.len(), 1);
    assert_eq!(calls[1].overlays.len(), 2);

    // Call 2: LSP defaults
    assert!(
        calls[2].use_jdk_helper,
        "LSP default use_jdk_helper must be true"
    );
    assert!(
        calls[2].silent_logging,
        "LSP default silent_logging must be true"
    );
    assert_eq!(calls[2].min_sdk, None);

    // Call 3: LSP explicit camelCase
    assert!(!calls[3].use_jdk_helper);
    assert!(!calls[3].silent_logging);
    assert_eq!(calls[3].min_sdk, Some(28));
    assert_eq!(calls[3].wires.len(), 1);
    assert_eq!(calls[3].wires[0].replacement_name, "y");
    assert_eq!(
        calls[3].overlays,
        vec![EvalOverlay::JavaFile(PathBuf::from("/tmp/H.java"))]
    );
}

// ---------------------------------------------------------------------------
// 8. Wave 11 blind-review fixes: ByClassAndName overlay override, fail-closed
//    default EvalService, host-path policy, and strict wire/overlay validation
// ---------------------------------------------------------------------------

#[test]
fn eval_overlay_by_class_and_name_override_and_host_path_policy() {
    let tmp = TempDir::new("eval-w11-fixes");
    let dex_copy = tmp.0.join("invoke.dex");
    fs::copy(fixture("java-invoke.dex"), &dex_copy).unwrap();

    let fake_eval = Arc::new(FakeEvalService::new(vec![
        EvalResponse {
            status: EvalStatus::Returned,
            value: Some(WireValue::Int(101)),
            threw_class: None,
            threw_message: None,
            stack_trace: Vec::new(),
            refusal: None,
            trace: Vec::new(),
            mutated_statics: Vec::new(),
            fuel_used: 9,
        },
        EvalResponse {
            status: EvalStatus::Returned,
            value: Some(WireValue::Int(202)),
            threw_class: None,
            threw_message: None,
            stack_trace: Vec::new(),
            refusal: None,
            trace: Vec::new(),
            mutated_statics: Vec::new(),
            fuel_used: 10,
        },
    ]));

    let mgr = Arc::new(
        ProjectManager::new(
            DiskCache::new(tmp.0.join("cache")),
            Arc::new(FakeHookFactory {
                eval: Arc::clone(&fake_eval),
            }),
        )
        .unwrap()
        .with_allow_host_overlay_paths(false),
    );
    assert!(!mgr.allow_host_overlay_paths());

    let mut spec = ProjectSpec::new(&dex_copy);
    spec.project_file = Some(tmp.0.join("invoke.dexrs-project.json"));
    let summary = mgr.open_project(spec).unwrap();
    let cancel = AtomicBool::new(false);

    // 1. ByClassAndName targeting an overlay class forwards EvalMethodOverride::ByClassAndName!
    let report = mgr
        .eval_method_report(
            &summary.id,
            EvalMethodParams {
                target: EvalMethodTarget::ByClassAndName {
                    class: "probe.OverlayEntry".to_owned(),
                    name: "run".to_owned(),
                    descriptor: Some("(I)I".to_owned()),
                },
                args: vec![WireValue::Int(5)],
                mocks: Vec::new(),
                max_fuel: 1000,
                max_depth: 8,
                use_jdk_helper: false,
                trace_calls: false,
                caller: None,
                min_sdk: Some(21),
                silent_logging: true,
                wires: Vec::new(),
                overlays: vec![EvalOverlay::JavaSource {
                    filename: "OverlayEntry.java".to_owned(),
                    source: "package probe; public class OverlayEntry { public static int run(int x) { return x; } }".to_owned(),
                }],
                ..EvalMethodParams::default()
            },
            &cancel,
        )
        .unwrap();
    assert_eq!(report.response.value, Some(WireValue::Int(101)));

    // 2. Same ByClassAndName without descriptor also forwards cleanly.
    let report2 = mgr
        .eval_method_report(
            &summary.id,
            EvalMethodParams {
                target: EvalMethodTarget::ByClassAndName {
                    class: "Lprobe/OverlayEntry;".to_owned(),
                    name: "run".to_owned(),
                    descriptor: None,
                },
                args: Vec::new(),
                mocks: Vec::new(),
                max_fuel: 1000,
                max_depth: 8,
                use_jdk_helper: false,
                trace_calls: false,
                caller: None,
                min_sdk: None,
                silent_logging: true,
                wires: Vec::new(),
                overlays: vec![EvalOverlay::JavaSource {
                    filename: "OverlayEntry.java".to_owned(),
                    source: "package probe; public class OverlayEntry { public static int run() { return 202; } }".to_owned(),
                }],
                ..EvalMethodParams::default()
            },
            &cancel,
        )
        .unwrap();
    assert_eq!(report2.response.value, Some(WireValue::Int(202)));

    let calls = fake_eval.take_calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0].target_method_override,
        Some(EvalMethodOverride::ByClassAndName {
            class: "probe.OverlayEntry".to_owned(),
            name: "run".to_owned(),
            descriptor: Some("(I)I".to_owned()),
        })
    );
    assert_eq!(
        calls[1].target_method_override,
        Some(EvalMethodOverride::ByClassAndName {
            class: "Lprobe/OverlayEntry;".to_owned(),
            name: "run".to_owned(),
            descriptor: None,
        })
    );

    // 3. Host filesystem overlays (`dex_path` / `java_path`) are refused when disabled.
    for host_ov in [
        EvalOverlay::DexFile(PathBuf::from("/tmp/probe.dex")),
        EvalOverlay::JavaFile(PathBuf::from("/tmp/Probe.java")),
    ] {
        let err = mgr
            .eval_method_report(
                &summary.id,
                EvalMethodParams {
                    target: EvalMethodTarget::ByClassAndName {
                        class: "probe.OverlayEntry".to_owned(),
                        name: "run".to_owned(),
                        descriptor: None,
                    },
                    args: Vec::new(),
                    mocks: Vec::new(),
                    max_fuel: 1000,
                    max_depth: 8,
                    use_jdk_helper: false,
                    trace_calls: false,
                    caller: None,
                    min_sdk: None,
                    silent_logging: true,
                    wires: Vec::new(),
                    overlays: vec![host_ov],
                    ..EvalMethodParams::default()
                },
                &cancel,
            )
            .unwrap_err();
        assert!(
            matches!(err, ProjectError::InvalidInput(ref msg) if msg.contains("host filesystem overlays")),
            "{err}"
        );
    }

    // 4. MCP rejects unknown keys in wires/overlays and invalid filenames (`@arg.java`, `-bad.java`).
    let init = mcp_req(
        1,
        "initialize",
        Some(JsonValue::object([
            ("protocolVersion", JsonValue::str("2025-03-26")),
            (
                "capabilities",
                JsonValue::object(Vec::<(&str, JsonValue)>::new()),
            ),
            (
                "clientInfo",
                JsonValue::object([
                    ("name", JsonValue::str("test")),
                    ("version", JsonValue::str("1")),
                ]),
            ),
        ])),
    );
    let initialized = JsonValue::object([
        ("jsonrpc", JsonValue::str("2.0")),
        ("method", JsonValue::str("notifications/initialized")),
    ])
    .to_json();
    let (_, _, _, full_desc) = find_sample_methods(&mgr, &summary.id);
    let bad_mcp_args = [
        format!(
            r#"{{"method":"{full_desc}","wires":[{{"target":"La/A;->m()V","replacement":"Lb/B;->n()V","extra":true}}]}}"#
        ),
        format!(
            r#"{{"method":"{full_desc}","wires":[{{"target":123,"replacement":"Lb/B;->n()V"}}]}}"#
        ),
        format!(
            r#"{{"method":"{full_desc}","overlays":[{{"filename":"@arg.java","java_source":"class A {{}}"}}]}}"#
        ),
        format!(
            r#"{{"method":"{full_desc}","overlays":[{{"filename":"-bad.java","java_source":"class B {{}}"}}]}}"#
        ),
        format!(
            r#"{{"method":"{full_desc}","overlays":[{{"filename":"K.java","java_source":"class K {{}}","extra":1}}]}}"#
        ),
    ];
    for (idx, body) in bad_mcp_args.iter().enumerate() {
        let req_id = 10 + idx as i64;
        let call = mcp_req(
            req_id,
            "tools/call",
            Some(JsonValue::object([
                ("name", JsonValue::str("eval_method")),
                ("arguments", JsonValue::parse(body).unwrap()),
            ])),
        );
        let resps = run_mcp_lines(Arc::clone(&mgr), &[init.clone(), initialized.clone(), call]);
        let resp = by_id(&resps, req_id);
        let code = resp
            .get("error")
            .and_then(|e| e.get("code"))
            .and_then(JsonValue::as_i64);
        assert_eq!(
            code,
            Some(-32602),
            "expected -32602 for `{body}`, got {resp}"
        );
    }
}

#[test]
fn legacy_eval_service_default_impl_fails_closed_through_project_manager() {
    struct LegacyOnlyEvalService;

    impl EvalService for LegacyOnlyEvalService {
        fn eval_method(
            &self,
            _program: &Program<'_>,
            _lift: &(dyn Fn(MethodId, &mut Fuel) -> Option<dexrs_ir::MethodIr> + Sync),
            _apk_ctx: Option<&dyn EvalApkContext>,
            _req: &EvalRequest,
        ) -> EvalResponse {
            EvalResponse {
                status: EvalStatus::Void,
                value: None,
                threw_class: None,
                threw_message: None,
                stack_trace: Vec::new(),
                refusal: None,
                trace: Vec::new(),
                mutated_statics: Vec::new(),
                fuel_used: 1,
            }
        }
    }

    struct LegacyFactory(LegacyOnlyEvalService);

    impl HookFactory for LegacyFactory {
        fn create(
            &self,
            _plugins: &[String],
            _plugin_options: &[(String, String)],
        ) -> Result<(PluginOptions, Box<dyn HookSession>), String> {
            Ok((PluginOptions::new(), Box::new(NoopHookSession)))
        }

        fn eval_service(&self) -> Option<&dyn EvalService> {
            Some(&self.0)
        }
    }

    let tmp = TempDir::new("legacy-fail-closed");
    let dex_copy = tmp.0.join("invoke.dex");
    fs::copy(fixture("java-invoke.dex"), &dex_copy).unwrap();

    let mgr = ProjectManager::new(
        DiskCache::new(tmp.0.join("cache")),
        Arc::new(LegacyFactory(LegacyOnlyEvalService)),
    )
    .unwrap();
    let mut spec = ProjectSpec::new(&dex_copy);
    spec.project_file = Some(tmp.0.join("invoke.dexrs-project.json"));
    let summary = mgr.open_project(spec).unwrap();
    let (_, _, _, full_desc) = find_sample_methods(&mgr, &summary.id);
    let cancel = AtomicBool::new(false);

    // Plain eval succeeds on legacy backend.
    let ok = mgr
        .eval_method_report(
            &summary.id,
            EvalMethodParams {
                target: EvalMethodTarget::FullDescriptor(full_desc.clone()),
                args: Vec::new(),
                mocks: Vec::new(),
                max_fuel: 1000,
                max_depth: 8,
                use_jdk_helper: false,
                trace_calls: false,
                caller: None,
                min_sdk: None,
                silent_logging: true,
                wires: Vec::new(),
                overlays: Vec::new(),
                ..EvalMethodParams::default()
            },
            &cancel,
        )
        .unwrap();
    assert_eq!(ok.response.status, EvalStatus::Void);

    // Overlays targeting an overlay class fail closed instead of silently running MethodId(0)!
    let err = mgr
        .eval_method_report(
            &summary.id,
            EvalMethodParams {
                target: EvalMethodTarget::ByClassAndName {
                    class: "probe.OnlyOverlay".to_owned(),
                    name: "run".to_owned(),
                    descriptor: None,
                },
                args: Vec::new(),
                mocks: Vec::new(),
                max_fuel: 1000,
                max_depth: 8,
                use_jdk_helper: false,
                trace_calls: false,
                caller: None,
                min_sdk: None,
                silent_logging: true,
                wires: Vec::new(),
                overlays: vec![EvalOverlay::JavaSource {
                    filename: "OnlyOverlay.java".to_owned(),
                    source:
                        "package probe; public class OnlyOverlay { public static void run() {} }"
                            .to_owned(),
                }],
                ..EvalMethodParams::default()
            },
            &cancel,
        )
        .unwrap_err();
    assert!(
        err.to_string().contains("does not support overlays, wires"),
        "{err}"
    );
}

// ---------------------------------------------------------------------------
// 9. Wave 11B-2: Unicode `\uXXXX` escapes, analyst rename resolution, and
//    confusable homoglyph `did you mean:` suggestions
// ---------------------------------------------------------------------------

fn encode_uleb128(mut v: u32, out: &mut Vec<u8>) {
    loop {
        let mut b = (v & 0x7F) as u8;
        v >>= 7;
        if v != 0 {
            b |= 0x80;
        }
        out.push(b);
        if v == 0 {
            break;
        }
    }
}

fn build_unicode_method_dex(class_desc: &str, method_name: &str, return_value: u32) -> Vec<u8> {
    let mut strings: Vec<&str> = vec!["I", "Ljava/lang/Object;", class_desc, method_name];
    strings.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
    strings.dedup();
    let idx_of = |needle: &str| -> u32 {
        strings
            .iter()
            .position(|&s| s == needle)
            .expect("string in table") as u32
    };
    let s_i = idx_of("I");
    let s_obj = idx_of("Ljava/lang/Object;");
    let s_cls = idx_of(class_desc);
    let s_method = idx_of(method_name);

    let mut type_string_idxs = vec![s_i, s_obj, s_cls];
    type_string_idxs.sort_unstable();
    type_string_idxs.dedup();
    let ty_of = |s_idx: u32| -> u32 {
        type_string_idxs
            .iter()
            .position(|&x| x == s_idx)
            .expect("type in table") as u32
    };
    let t_i = ty_of(s_i);
    let t_obj = ty_of(s_obj);
    let t_cls = ty_of(s_cls);

    let mut buf = vec![0u8; 0x70];

    let string_ids_off = buf.len() as u32;
    buf.resize(buf.len() + strings.len() * 4, 0);

    let type_ids_off = buf.len() as u32;
    for &s_idx in &type_string_idxs {
        buf.extend_from_slice(&s_idx.to_le_bytes());
    }

    let proto_ids_off = buf.len() as u32;
    buf.extend_from_slice(&s_i.to_le_bytes()); // shorty_idx = "I"
    buf.extend_from_slice(&t_i.to_le_bytes()); // return_type_idx = "I"
    buf.extend_from_slice(&0u32.to_le_bytes()); // parameters_off = 0

    let method_ids_off = buf.len() as u32;
    buf.extend_from_slice(&(t_cls as u16).to_le_bytes()); // class_idx
    buf.extend_from_slice(&0u16.to_le_bytes()); // proto_idx = ()I
    buf.extend_from_slice(&s_method.to_le_bytes()); // name_idx

    let class_defs_off = buf.len() as u32;
    buf.resize(buf.len() + 32, 0);

    let data_off = buf.len() as u32;

    while buf.len() % 4 != 0 {
        buf.push(0);
    }
    let code_off = buf.len() as u32;
    buf.extend_from_slice(&1u16.to_le_bytes()); // registers_size
    buf.extend_from_slice(&0u16.to_le_bytes()); // ins_size
    buf.extend_from_slice(&0u16.to_le_bytes()); // outs_size
    buf.extend_from_slice(&0u16.to_le_bytes()); // tries_size
    buf.extend_from_slice(&0u32.to_le_bytes()); // debug_info_off
    buf.extend_from_slice(&4u32.to_le_bytes()); // insns_size = 4 code units
    buf.extend_from_slice(&0x0014u16.to_le_bytes()); // const v0, #+BBBBBBBB
    buf.extend_from_slice(&((return_value & 0xFFFF) as u16).to_le_bytes());
    buf.extend_from_slice(&((return_value >> 16) as u16).to_le_bytes());
    buf.extend_from_slice(&0x000Fu16.to_le_bytes()); // return v0

    let string_data_off = buf.len() as u32;
    for (idx, s) in strings.iter().enumerate() {
        let off = buf.len() as u32;
        let slot = (string_ids_off as usize) + idx * 4;
        buf[slot..slot + 4].copy_from_slice(&off.to_le_bytes());
        encode_uleb128(s.encode_utf16().count() as u32, &mut buf);
        buf.extend_from_slice(s.as_bytes());
        buf.push(0);
    }

    let class_data_off = buf.len() as u32;
    encode_uleb128(0, &mut buf); // static_fields_size
    encode_uleb128(0, &mut buf); // instance_fields_size
    encode_uleb128(1, &mut buf); // direct_methods_size
    encode_uleb128(0, &mut buf); // virtual_methods_size
    encode_uleb128(0, &mut buf); // method_idx_diff = 0
    encode_uleb128(0x0009, &mut buf); // ACC_PUBLIC | ACC_STATIC
    encode_uleb128(code_off, &mut buf);

    let cd = class_defs_off as usize;
    buf[cd..cd + 4].copy_from_slice(&t_cls.to_le_bytes());
    buf[cd + 4..cd + 8].copy_from_slice(&0x0001u32.to_le_bytes()); // ACC_PUBLIC
    buf[cd + 8..cd + 12].copy_from_slice(&t_obj.to_le_bytes());
    buf[cd + 12..cd + 16].copy_from_slice(&0u32.to_le_bytes());
    buf[cd + 16..cd + 20].copy_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
    buf[cd + 20..cd + 24].copy_from_slice(&0u32.to_le_bytes());
    buf[cd + 24..cd + 28].copy_from_slice(&class_data_off.to_le_bytes());
    buf[cd + 28..cd + 32].copy_from_slice(&0u32.to_le_bytes());

    while buf.len() % 4 != 0 {
        buf.push(0);
    }
    let map_off = buf.len() as u32;
    let map_items: &[(u16, u32, u32)] = &[
        (0x0000, 1, 0),
        (0x0001, strings.len() as u32, string_ids_off),
        (0x0002, type_string_idxs.len() as u32, type_ids_off),
        (0x0003, 1, proto_ids_off),
        (0x0005, 1, method_ids_off),
        (0x0006, 1, class_defs_off),
        (0x2001, 1, code_off),
        (0x2002, strings.len() as u32, string_data_off),
        (0x2000, 1, class_data_off),
        (0x1000, 1, map_off),
    ];
    buf.extend_from_slice(&(map_items.len() as u32).to_le_bytes());
    for &(ty, size, off) in map_items {
        buf.extend_from_slice(&ty.to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes());
        buf.extend_from_slice(&size.to_le_bytes());
        buf.extend_from_slice(&off.to_le_bytes());
    }

    let file_size = buf.len() as u32;
    let data_size = file_size - data_off;
    buf[0..8].copy_from_slice(b"dex\n035\0");
    buf[32..36].copy_from_slice(&file_size.to_le_bytes());
    buf[36..40].copy_from_slice(&0x70u32.to_le_bytes());
    buf[40..44].copy_from_slice(&0x1234_5678u32.to_le_bytes());
    buf[52..56].copy_from_slice(&map_off.to_le_bytes());
    buf[56..60].copy_from_slice(&(strings.len() as u32).to_le_bytes());
    buf[60..64].copy_from_slice(&string_ids_off.to_le_bytes());
    buf[64..68].copy_from_slice(&(type_string_idxs.len() as u32).to_le_bytes());
    buf[68..72].copy_from_slice(&type_ids_off.to_le_bytes());
    buf[72..76].copy_from_slice(&1u32.to_le_bytes());
    buf[76..80].copy_from_slice(&proto_ids_off.to_le_bytes());
    buf[88..92].copy_from_slice(&1u32.to_le_bytes());
    buf[92..96].copy_from_slice(&method_ids_off.to_le_bytes());
    buf[96..100].copy_from_slice(&1u32.to_le_bytes());
    buf[100..104].copy_from_slice(&class_defs_off.to_le_bytes());
    buf[104..108].copy_from_slice(&data_size.to_le_bytes());
    buf[108..112].copy_from_slice(&data_off.to_le_bytes());

    let mut a: u32 = 1;
    let mut b: u32 = 0;
    for &byte in &buf[12..] {
        a = (a + u32::from(byte)) % 65521;
        b = (b + a) % 65521;
    }
    let checksum = (b << 16) | a;
    buf[8..12].copy_from_slice(&checksum.to_le_bytes());
    buf
}

#[test]
fn eval_unicode_escapes_in_method_class_name_wires_and_mocks() {
    let tmp = TempDir::new("eval-unicode-escapes");
    let dex_path = tmp.0.join("unicode.dex");
    // Cyrillic 'е' = U+0435
    let cyr_method = "\u{0435}ay";
    fs::write(
        &dex_path,
        build_unicode_method_dex("Lpkg/Target;", cyr_method, 42),
    )
    .unwrap();

    let fake_eval = Arc::new(FakeEvalService::new(vec![
        EvalResponse {
            status: EvalStatus::Returned,
            value: Some(WireValue::Int(42)),
            threw_class: None,
            threw_message: None,
            stack_trace: Vec::new(),
            refusal: None,
            trace: Vec::new(),
            mutated_statics: Vec::new(),
            fuel_used: 5,
        },
        EvalResponse {
            status: EvalStatus::Returned,
            value: Some(WireValue::Int(42)),
            threw_class: None,
            threw_message: None,
            stack_trace: Vec::new(),
            refusal: None,
            trace: Vec::new(),
            mutated_statics: Vec::new(),
            fuel_used: 5,
        },
    ]));

    let mgr = Arc::new(
        ProjectManager::new(
            DiskCache::new(tmp.0.join("cache")),
            Arc::new(FakeHookFactory {
                eval: Arc::clone(&fake_eval),
            }),
        )
        .unwrap(),
    );
    let mut spec = ProjectSpec::new(&dex_path);
    spec.project_file = Some(tmp.0.join("unicode.dexrs-project.json"));
    let summary = mgr.open_project(spec).unwrap();

    let init = mcp_req(
        1,
        "initialize",
        Some(JsonValue::object([
            ("protocolVersion", JsonValue::str("2025-03-26")),
            (
                "capabilities",
                JsonValue::object(Vec::<(&str, JsonValue)>::new()),
            ),
            (
                "clientInfo",
                JsonValue::object([
                    ("name", JsonValue::str("test")),
                    ("version", JsonValue::str("1")),
                ]),
            ),
        ])),
    );
    let initialized = JsonValue::object([
        ("jsonrpc", JsonValue::str("2.0")),
        ("method", JsonValue::str("notifications/initialized")),
    ])
    .to_json();

    // 1. MCP `eval_method` with double-escaped `\\u0435` (so JSON parser yields literal `\u0435`)
    // in `method`, `wires`, and `mocks`.
    let call_full = mcp_req(
        2,
        "tools/call",
        Some(JsonValue::object([
            ("name", JsonValue::str("eval_method")),
            (
                "arguments",
                JsonValue::parse(&format!(
                    r#"{{
                        "project": "{}",
                        "method": "Lpkg/Target;->\\u0435ay()I",
                        "wires": [
                            {{"target": "Lpkg/Target;->\\u0435ay()I", "replacement": "Lprobe/Hook;->\\u0430lt()I"}}
                        ],
                        "mocks": [
                            {{"class": "Lpkg/\\u0412ox;", "name": "\\u0435ay", "descriptor": "()I", "return": 7}}
                        ]
                    }}"#,
                    summary.id.as_str()
                ))
                .unwrap(),
            ),
        ])),
    );

    // 2. MCP `eval_method` with `class` + `name` using literal `\u0435`
    let call_by_name = mcp_req(
        3,
        "tools/call",
        Some(JsonValue::object([
            ("name", JsonValue::str("eval_method")),
            (
                "arguments",
                JsonValue::parse(&format!(
                    r#"{{
                        "project": "{}",
                        "class": "pkg.Target",
                        "name": "\\u0435ay",
                        "descriptor": "()I"
                    }}"#,
                    summary.id.as_str()
                ))
                .unwrap(),
            ),
        ])),
    );

    let resps = run_mcp_lines(
        Arc::clone(&mgr),
        &[init, initialized, call_full, call_by_name],
    );
    let (err1, p1) = parse_mcp_tool_json(by_id(&resps, 2));
    assert!(!err1, "{p1}");
    let (err2, p2) = parse_mcp_tool_json(by_id(&resps, 3));
    assert!(!err2, "{p2}");

    let calls = fake_eval.take_calls();
    assert_eq!(calls.len(), 2);
    // MCP requests run concurrently on the compute lane, so find each call regardless of order.
    let full_call = calls
        .iter()
        .find(|c| !c.wires.is_empty())
        .expect("expected call_full with wire");
    let by_name_call = calls
        .iter()
        .find(|c| c.wires.is_empty())
        .expect("expected call_by_name without wires");
    assert_eq!(full_call.method_desc, "Lpkg/Target;->\u{0435}ay()I");
    assert_eq!(full_call.wires.len(), 1);
    assert_eq!(full_call.wires[0].target_name, "\u{0435}ay");
    assert_eq!(full_call.wires[0].replacement_name, "\u{0430}lt");
    assert_eq!(full_call.mocks.len(), 1);
    assert_eq!(full_call.mocks[0].member.class.as_ref(), "Lpkg/\u{0412}ox;");
    assert_eq!(full_call.mocks[0].member.name.as_ref(), "\u{0435}ay");
    assert_eq!(by_name_call.method_desc, "Lpkg/Target;->\u{0435}ay()I");
}

#[test]
fn eval_resolves_analyst_renamed_class_and_method_symbols() {
    let tmp = TempDir::new("eval-renamed-symbols");
    let dex_path = tmp.0.join("unicode.dex");
    fs::write(
        &dex_path,
        build_unicode_method_dex("Lpkg/Target;", "\u{0435}ay", 99),
    )
    .unwrap();

    let fake_eval = Arc::new(FakeEvalService::new(vec![
        EvalResponse {
            status: EvalStatus::Returned,
            value: Some(WireValue::Int(99)),
            threw_class: None,
            threw_message: None,
            stack_trace: Vec::new(),
            refusal: None,
            trace: Vec::new(),
            mutated_statics: Vec::new(),
            fuel_used: 3,
        };
        5
    ]));
    let mgr = Arc::new(
        ProjectManager::new(
            DiskCache::new(tmp.0.join("cache")),
            Arc::new(FakeHookFactory {
                eval: Arc::clone(&fake_eval),
            }),
        )
        .unwrap(),
    );
    let mut spec = ProjectSpec::new(&dex_path);
    spec.project_file = Some(tmp.0.join("unicode.dexrs-project.json"));
    let summary = mgr.open_project(spec).unwrap();
    let cancel = AtomicBool::new(false);

    // 1. Rename method via `\u0435`-escaped descriptor -> ASCII `decryptKey`
    mgr.apply_rename(
        &summary.id,
        dexrs_server::RenameKind::Method,
        r"Lpkg/Target;->\u0435ay()I",
        "decryptKey",
    )
    .unwrap();

    // Resolve by (class, renamed_method)
    mgr.eval_method(
        &summary.id,
        EvalMethodParams {
            target: EvalMethodTarget::ByClassAndName {
                class: "pkg.Target".to_owned(),
                name: "decryptKey".to_owned(),
                descriptor: None,
            },
            args: Vec::new(),
            mocks: Vec::new(),
            max_fuel: 1000,
            max_depth: 8,
            use_jdk_helper: false,
            trace_calls: false,
            caller: None,
            min_sdk: None,
            silent_logging: true,
            wires: Vec::new(),
            overlays: Vec::new(),
            ..EvalMethodParams::default()
        },
        &cancel,
    )
    .unwrap();

    // Resolve by FullDescriptor using renamed method name
    mgr.eval_method(
        &summary.id,
        EvalMethodParams {
            target: EvalMethodTarget::FullDescriptor("Lpkg/Target;->decryptKey()I".to_owned()),
            args: Vec::new(),
            mocks: Vec::new(),
            max_fuel: 1000,
            max_depth: 8,
            use_jdk_helper: false,
            trace_calls: false,
            caller: None,
            min_sdk: None,
            silent_logging: true,
            wires: Vec::new(),
            overlays: Vec::new(),
            ..EvalMethodParams::default()
        },
        &cancel,
    )
    .unwrap();

    // 2. Also rename class `Lpkg/Target;` -> `CryptoBox`
    mgr.apply_rename(
        &summary.id,
        dexrs_server::RenameKind::Class,
        "Lpkg/Target;",
        "CryptoBox",
    )
    .unwrap();

    for target in [
        EvalMethodTarget::ByClassAndName {
            class: "pkg.CryptoBox".to_owned(),
            name: "decryptKey".to_owned(),
            descriptor: Some("()I".to_owned()),
        },
        EvalMethodTarget::ByClassAndName {
            class: "CryptoBox".to_owned(),
            name: "decryptKey".to_owned(),
            descriptor: None,
        },
        EvalMethodTarget::FullDescriptor("Lpkg/CryptoBox;->decryptKey()I".to_owned()),
    ] {
        mgr.eval_method(
            &summary.id,
            EvalMethodParams {
                target,
                args: Vec::new(),
                mocks: Vec::new(),
                max_fuel: 1000,
                max_depth: 8,
                use_jdk_helper: false,
                trace_calls: false,
                caller: None,
                min_sdk: None,
                silent_logging: true,
                wires: Vec::new(),
                overlays: Vec::new(),
                ..EvalMethodParams::default()
            },
            &cancel,
        )
        .unwrap();
    }

    let calls = fake_eval.take_calls();
    assert_eq!(calls.len(), 5);
    for c in &calls {
        assert_eq!(c.method_desc, "Lpkg/Target;->\u{0435}ay()I");
    }
}

#[test]
fn eval_symbol_not_found_suggests_confusable_homoglyph_with_unicode_escape() {
    let tmp = TempDir::new("eval-homoglyph-hint");
    let dex_path = tmp.0.join("unicode.dex");
    fs::write(
        &dex_path,
        build_unicode_method_dex("Lvdc/xf/ml/Vo;", "\u{0435}ay", 13),
    )
    .unwrap();

    let fake_eval = Arc::new(FakeEvalService::new(Vec::new()));
    let mgr = ProjectManager::new(
        DiskCache::new(tmp.0.join("cache")),
        Arc::new(FakeHookFactory { eval: fake_eval }),
    )
    .unwrap();
    let mut spec = ProjectSpec::new(&dex_path);
    spec.project_file = Some(tmp.0.join("unicode.dexrs-project.json"));
    let summary = mgr.open_project(spec).unwrap();
    let cancel = AtomicBool::new(false);

    for target in [
        EvalMethodTarget::ByClassAndName {
            class: "Lvdc/xf/ml/Vo;".to_owned(),
            name: "eay".to_owned(),
            descriptor: None,
        },
        EvalMethodTarget::ByClassAndName {
            class: "vdc.xf.ml.Vo".to_owned(),
            name: "eay".to_owned(),
            descriptor: Some("()I".to_owned()),
        },
        EvalMethodTarget::FullDescriptor("Lvdc/xf/ml/Vo;->eay()I".to_owned()),
    ] {
        let err = mgr
            .eval_method(
                &summary.id,
                EvalMethodParams {
                    target,
                    args: Vec::new(),
                    mocks: Vec::new(),
                    max_fuel: 1000,
                    max_depth: 8,
                    use_jdk_helper: false,
                    trace_calls: false,
                    caller: None,
                    min_sdk: None,
                    silent_logging: true,
                    wires: Vec::new(),
                    overlays: Vec::new(),
                    ..EvalMethodParams::default()
                },
                &cancel,
            )
            .unwrap_err();
        let msg = err.to_string();
        assert!(
            matches!(err, ProjectError::SymbolNotFound(_)),
            "expected SymbolNotFound, got {err:?}"
        );
        assert!(
            msg.contains("did you mean:")
                && msg.contains(r"Lvdc/xf/ml/Vo;->\u0435ay()I")
                && msg.contains("(\"\u{0435}ay\")"),
            "unexpected hint message: {msg}"
        );
    }
}

// ---------------------------------------------------------------------------
// 10. Wave 12A-2: ServerApkContext signing_certs (v2 + v1 fallback),
//     version_name, list_native_libs, native_lib & path-traversal refusal
// ---------------------------------------------------------------------------

fn build_stored_zip_with_sig_block(entries: &[(&str, &[u8])], sig_block: Option<&[u8]>) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for &(name, data) in entries {
        let offset = out.len() as u32;
        let crc = crc32_ieee(data);
        let size = data.len() as u32;
        let name_bytes = name.as_bytes();
        let name_len = name_bytes.len() as u16;

        // Local file header
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(data);

        // Central directory header
        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&name_len.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name_bytes);
    }
    if let Some(block) = sig_block {
        out.extend_from_slice(block);
    }
    let cd_offset = out.len() as u32;
    let cd_size = central.len() as u32;
    let count = entries.len() as u16;
    out.extend_from_slice(&central);

    // End of central directory
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

fn build_manifest_axml_with_version_name(
    package: &str,
    version_code: i32,
    version_name: &str,
) -> Vec<u8> {
    const RES_XML_TYPE: u16 = 0x0003;
    const RES_XML_START_ELEMENT_TYPE: u16 = 0x0102;
    const RES_XML_END_ELEMENT_TYPE: u16 = 0x0103;
    const RES_XML_RESOURCE_MAP_TYPE: u16 = 0x0180;
    const NO_INDEX: u32 = 0xFFFF_FFFF;
    const TYPE_STRING: u8 = 0x03;
    const TYPE_INT_DEC: u8 = 0x10;
    const ATTR_VERSION_CODE: u32 = 0x0101_021b;
    const ATTR_VERSION_NAME: u32 = 0x0101_021c;
    const ANDROID_NS: &str = "http://schemas.android.com/apk/res/android";

    // 0: versionCode, 1: versionName, 2: manifest, 3: package, 4: <package>, 5: <version_name>, 6: ANDROID_NS
    let pool = encode_utf16_string_pool(&[
        "versionCode",
        "versionName",
        "manifest",
        "package",
        package,
        version_name,
        ANDROID_NS,
    ]);

    let mut res_map = Vec::new();
    push_chunk_hdr(&mut res_map, RES_XML_RESOURCE_MAP_TYPE, 8, 16);
    res_map.extend_from_slice(&ATTR_VERSION_CODE.to_le_bytes());
    res_map.extend_from_slice(&ATTR_VERSION_NAME.to_le_bytes());

    let start_total: u32 = 16 + 20 + 3 * 20;
    let mut start = Vec::with_capacity(start_total as usize);
    push_chunk_hdr(&mut start, RES_XML_START_ELEMENT_TYPE, 16, start_total);
    start.extend_from_slice(&1u32.to_le_bytes());
    start.extend_from_slice(&NO_INDEX.to_le_bytes());
    start.extend_from_slice(&NO_INDEX.to_le_bytes());
    start.extend_from_slice(&2u32.to_le_bytes()); // "manifest"
    start.extend_from_slice(&20u16.to_le_bytes());
    start.extend_from_slice(&20u16.to_le_bytes());
    start.extend_from_slice(&3u16.to_le_bytes()); // 3 attrs
    start.extend_from_slice(&0u16.to_le_bytes());
    start.extend_from_slice(&0u16.to_le_bytes());
    start.extend_from_slice(&0u16.to_le_bytes());

    // Attr 0: package
    start.extend_from_slice(&NO_INDEX.to_le_bytes());
    start.extend_from_slice(&3u32.to_le_bytes());
    start.extend_from_slice(&4u32.to_le_bytes());
    start.extend_from_slice(&8u16.to_le_bytes());
    start.push(0);
    start.push(TYPE_STRING);
    start.extend_from_slice(&4u32.to_le_bytes());

    // Attr 1: android:versionCode
    start.extend_from_slice(&6u32.to_le_bytes());
    start.extend_from_slice(&0u32.to_le_bytes());
    start.extend_from_slice(&NO_INDEX.to_le_bytes());
    start.extend_from_slice(&8u16.to_le_bytes());
    start.push(0);
    start.push(TYPE_INT_DEC);
    start.extend_from_slice(&(version_code as u32).to_le_bytes());

    // Attr 2: android:versionName
    start.extend_from_slice(&6u32.to_le_bytes());
    start.extend_from_slice(&1u32.to_le_bytes());
    start.extend_from_slice(&5u32.to_le_bytes());
    start.extend_from_slice(&8u16.to_le_bytes());
    start.push(0);
    start.push(TYPE_STRING);
    start.extend_from_slice(&5u32.to_le_bytes());

    let mut end = Vec::new();
    push_chunk_hdr(&mut end, RES_XML_END_ELEMENT_TYPE, 16, 24);
    end.extend_from_slice(&1u32.to_le_bytes());
    end.extend_from_slice(&NO_INDEX.to_le_bytes());
    end.extend_from_slice(&NO_INDEX.to_le_bytes());
    end.extend_from_slice(&2u32.to_le_bytes());

    let total = (8 + pool.len() + res_map.len() + start.len() + end.len()) as u32;
    let mut out = Vec::with_capacity(total as usize);
    push_chunk_hdr(&mut out, RES_XML_TYPE, 8, total);
    out.extend_from_slice(&pool);
    out.extend_from_slice(&res_map);
    out.extend_from_slice(&start);
    out.extend_from_slice(&end);
    out
}

fn test_der_tlv(tag: u8, value: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    out.push(tag);
    if value.len() < 0x80 {
        out.push(value.len() as u8);
    } else {
        out.push(0x82);
        out.extend_from_slice(&(value.len() as u16).to_be_bytes());
    }
    out.extend_from_slice(value);
    out
}

fn build_test_pkcs7_rsa(cert: &[u8]) -> Vec<u8> {
    let version = test_der_tlv(0x02, &[1]);
    let digest_algs = test_der_tlv(0x31, &[]);
    let encap_ci = test_der_tlv(
        0x30,
        &test_der_tlv(
            0x06,
            &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x07, 0x01],
        ),
    );
    let certs = test_der_tlv(0xa0, cert);
    let signer_infos = test_der_tlv(0x31, &[]);

    let mut sd = Vec::new();
    sd.extend_from_slice(&version);
    sd.extend_from_slice(&digest_algs);
    sd.extend_from_slice(&encap_ci);
    sd.extend_from_slice(&certs);
    sd.extend_from_slice(&signer_infos);

    let explicit_0 = test_der_tlv(0xa0, &test_der_tlv(0x30, &sd));
    let oid = test_der_tlv(
        0x06,
        &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x07, 0x02],
    );
    let mut ci = Vec::new();
    ci.extend_from_slice(&oid);
    ci.extend_from_slice(&explicit_0);
    test_der_tlv(0x30, &ci)
}

fn build_test_v2_sig_block(cert: &[u8]) -> Vec<u8> {
    let lp = |b: &[u8]| -> Vec<u8> {
        let mut out = Vec::with_capacity(4 + b.len());
        out.extend_from_slice(&(b.len() as u32).to_le_bytes());
        out.extend_from_slice(b);
        out
    };
    let digests = lp(&[0x01, 0x02, 0x03, 0x04]);
    let certs = lp(&lp(cert));
    let mut signed_data = Vec::new();
    signed_data.extend_from_slice(&digests);
    signed_data.extend_from_slice(&certs);
    signed_data.extend_from_slice(&lp(&[]));

    let mut signer = Vec::new();
    signer.extend_from_slice(&lp(&signed_data));
    signer.extend_from_slice(&lp(&[]));
    signer.extend_from_slice(&lp(&[0xde, 0xad]));

    let v2_payload = lp(&lp(&signer));
    let pair_len = (4 + v2_payload.len()) as u64;
    let mut pairs = Vec::new();
    pairs.extend_from_slice(&pair_len.to_le_bytes());
    pairs.extend_from_slice(&0x7109_871au32.to_le_bytes());
    pairs.extend_from_slice(&v2_payload);

    let size_of_block = (pairs.len() + 8 + 16) as u64;
    let mut block = Vec::new();
    block.extend_from_slice(&size_of_block.to_le_bytes());
    block.extend_from_slice(&pairs);
    block.extend_from_slice(&size_of_block.to_le_bytes());
    block.extend_from_slice(b"APK Sig Block 42");
    block
}

#[derive(Clone, Debug)]
struct CertAndNativeSnapshot {
    version_name: Option<String>,
    signing_certs: Vec<Vec<u8>>,
    signing_certs_second_call: Vec<Vec<u8>>,
    native_libs: Vec<String>,
    libdemo: Option<Vec<u8>>,
    traversal_parent_dex: Option<Vec<u8>>,
    traversal_parent_so: Option<Vec<u8>>,
    traversal_slash: Option<Vec<u8>>,
    traversal_backslash: Option<Vec<u8>>,
    traversal_dotdot_name: Option<Vec<u8>>,
    non_so_entry: Option<Vec<u8>>,
    missing_lib: Option<Vec<u8>>,
    symlink_evil_lib: Option<Vec<u8>>,
}

struct CertNativeProbeService {
    snapshots: Mutex<Vec<CertAndNativeSnapshot>>,
}

impl EvalService for CertNativeProbeService {
    fn eval_method(
        &self,
        _program: &Program<'_>,
        _lift: &(dyn Fn(MethodId, &mut Fuel) -> Option<dexrs_ir::MethodIr> + Sync),
        apk_ctx: Option<&dyn EvalApkContext>,
        _req: &EvalRequest,
    ) -> EvalResponse {
        let ctx = apk_ctx.expect("ServerApkContext must be provided");
        self.snapshots.lock().unwrap().push(CertAndNativeSnapshot {
            version_name: ctx.version_name().map(ToOwned::to_owned),
            signing_certs: ctx.signing_certs(),
            signing_certs_second_call: ctx.signing_certs(),
            native_libs: ctx.list_native_libs(),
            libdemo: ctx.native_lib("libdemo.so"),
            traversal_parent_dex: ctx.native_lib("../classes.dex"),
            traversal_parent_so: ctx.native_lib("../libdemo.so"),
            traversal_slash: ctx.native_lib("sub/libdemo.so"),
            traversal_backslash: ctx.native_lib("..\\libdemo.so"),
            traversal_dotdot_name: ctx.native_lib("a..b.so"),
            non_so_entry: ctx.native_lib("README.txt"),
            missing_lib: ctx.native_lib("libmissing.so"),
            symlink_evil_lib: ctx.native_lib("libevil.so"),
        });
        EvalResponse {
            status: EvalStatus::Void,
            value: None,
            threw_class: None,
            threw_message: None,
            stack_trace: Vec::new(),
            refusal: None,
            trace: Vec::new(),
            mutated_statics: Vec::new(),
            fuel_used: 1,
        }
    }
}

struct CertNativeProbeFactory(Arc<CertNativeProbeService>);

impl HookFactory for CertNativeProbeFactory {
    fn create(
        &self,
        _plugins: &[String],
        _plugin_options: &[(String, String)],
    ) -> Result<(PluginOptions, Box<dyn HookSession>), String> {
        Ok((PluginOptions::new(), Box::new(NoopHookSession)))
    }

    fn eval_service(&self) -> Option<&dyn EvalService> {
        Some(&*self.0)
    }
}

#[test]
fn server_apk_context_extracts_signing_certs_version_name_and_native_libs() {
    let tmp = TempDir::new("apk-certs-native");
    let dex_bytes = fs::read(fixture("java-invoke.dex")).unwrap();
    let manifest_bytes =
        build_manifest_axml_with_version_name("com.example.certtest", 7, "2.3.4-beta");

    let v2_cert = test_der_tlv(0x30, &[0x22; 32]);
    let v1_cert = test_der_tlv(0x30, &[0x11; 28]);
    let cert_rsa = build_test_pkcs7_rsa(&v1_cert);
    let sig_block = build_test_v2_sig_block(&v2_cert);
    let demo_so = b"\x7fELF-demo-arm64";
    let zeta_so = b"\x7fELF-zeta-arm64";

    // 1. APK with BOTH v2 signing block + META-INF/CERT.RSA + lib/arm64-v8a/*.so
    let apk_v2 = build_stored_zip_with_sig_block(
        &[
            ("classes.dex", &dex_bytes),
            ("AndroidManifest.xml", &manifest_bytes),
            ("META-INF/CERT.RSA", &cert_rsa),
            ("lib/arm64-v8a/libzeta.so", zeta_so),
            ("lib/arm64-v8a/libdemo.so", demo_so),
            ("lib/armeabi-v7a/libold.so", b"\x7fELF-v7a"),
            ("lib/arm64-v8a/README.txt", b"not-a-shared-object"),
        ],
        Some(&sig_block),
    );
    let apk_v2_path = tmp.0.join("signed_v2.apk");
    fs::write(&apk_v2_path, &apk_v2).unwrap();

    // 2. APK with v1 JAR signing only (META-INF/CERT.RSA, no APK Signing Block)
    let apk_v1 = build_stored_zip_with_sig_block(
        &[
            ("classes.dex", &dex_bytes),
            ("AndroidManifest.xml", &manifest_bytes),
            ("META-INF/CERT.RSA", &cert_rsa),
            ("lib/arm64-v8a/libdemo.so", demo_so),
        ],
        None,
    );
    let apk_v1_path = tmp.0.join("signed_v1.apk");
    fs::write(&apk_v1_path, &apk_v1).unwrap();

    let probe = Arc::new(CertNativeProbeService {
        snapshots: Mutex::new(Vec::new()),
    });
    let mgr = ProjectManager::new(
        DiskCache::new(tmp.0.join("cache")),
        Arc::new(CertNativeProbeFactory(Arc::clone(&probe))),
    )
    .unwrap();
    let cancel = AtomicBool::new(false);

    for (tag, path) in [("v2", &apk_v2_path), ("v1", &apk_v1_path)] {
        let mut spec = ProjectSpec::new(path);
        spec.project_file = Some(tmp.0.join(format!("{tag}.dexrs-project.json")));
        let summary = mgr.open_project(spec).unwrap();
        let (_, _, _, full_desc) = find_sample_methods(&mgr, &summary.id);
        mgr.eval_method(
            &summary.id,
            EvalMethodParams {
                target: EvalMethodTarget::FullDescriptor(full_desc),
                args: Vec::new(),
                mocks: Vec::new(),
                max_fuel: 1000,
                max_depth: 8,
                use_jdk_helper: false,
                trace_calls: false,
                caller: None,
                min_sdk: None,
                silent_logging: true,
                wires: Vec::new(),
                overlays: Vec::new(),
                ..EvalMethodParams::default()
            },
            &cancel,
        )
        .unwrap();
    }

    let snaps = probe.snapshots.lock().unwrap();
    assert_eq!(snaps.len(), 2);

    // Check v2+v1 APK: prefers v2 signing block, caches result, lists sorted arm64 libs, refuses traversal
    let s_v2 = &snaps[0];
    assert_eq!(s_v2.version_name.as_deref(), Some("2.3.4-beta"));
    assert_eq!(s_v2.signing_certs, vec![v2_cert]);
    assert_eq!(s_v2.signing_certs_second_call, s_v2.signing_certs);
    assert_eq!(
        s_v2.native_libs,
        vec!["libdemo.so".to_owned(), "libzeta.so".to_owned()]
    );
    assert_eq!(s_v2.libdemo.as_deref(), Some(demo_so.as_slice()));
    assert_eq!(s_v2.traversal_parent_dex, None);
    assert_eq!(s_v2.traversal_parent_so, None);
    assert_eq!(s_v2.traversal_slash, None);
    assert_eq!(s_v2.traversal_backslash, None);
    assert_eq!(s_v2.traversal_dotdot_name, None);
    assert_eq!(s_v2.non_so_entry, None);
    assert_eq!(s_v2.missing_lib, None);

    // Check v1-only APK: falls back cleanly to META-INF/CERT.RSA PKCS#7 extraction
    let s_v1 = &snaps[1];
    assert_eq!(s_v1.version_name.as_deref(), Some("2.3.4-beta"));
    assert_eq!(s_v1.signing_certs, vec![v1_cert]);
    assert_eq!(s_v1.native_libs, vec!["libdemo.so".to_owned()]);
    assert_eq!(s_v1.libdemo.as_deref(), Some(demo_so.as_slice()));
    assert_eq!(s_v1.traversal_parent_dex, None);
}

#[cfg(unix)]
#[test]
fn server_apk_context_unpacked_dir_certs_and_native_libs_reject_symlinks() {
    use std::os::unix::fs::symlink;

    let tmp = TempDir::new("unpacked-certs-native");
    let outside = tmp.0.join("outside");
    fs::create_dir_all(&outside).unwrap();

    let v1_cert = test_der_tlv(0x30, &[0x33; 24]);
    let evil_cert = test_der_tlv(0x30, &[0x99; 24]);
    let cert_rsa = build_test_pkcs7_rsa(&v1_cert);
    let evil_rsa = build_test_pkcs7_rsa(&evil_cert);
    fs::write(outside.join("evil.rsa"), &evil_rsa).unwrap();
    fs::write(outside.join("libevil.so"), b"\x7fELF-secret").unwrap();

    let unpacked = tmp.0.join("unpacked_apk");
    let meta_inf = unpacked.join("META-INF");
    let abi_dir = unpacked.join("lib").join("arm64-v8a");
    fs::create_dir_all(&meta_inf).unwrap();
    fs::create_dir_all(&abi_dir).unwrap();
    fs::copy(fixture("java-invoke.dex"), unpacked.join("classes.dex")).unwrap();
    fs::write(
        unpacked.join("AndroidManifest.xml"),
        build_manifest_axml_with_version_name("com.example.unpacked", 9, "9.0.1"),
    )
    .unwrap();
    fs::write(meta_inf.join("CERT.RSA"), &cert_rsa).unwrap();
    symlink(outside.join("evil.rsa"), meta_inf.join("EVIL.RSA")).unwrap();

    let demo_so = b"\x7fELF-unpacked-demo";
    fs::write(abi_dir.join("libdemo.so"), demo_so).unwrap();
    symlink(outside.join("libevil.so"), abi_dir.join("libevil.so")).unwrap();

    let probe = Arc::new(CertNativeProbeService {
        snapshots: Mutex::new(Vec::new()),
    });
    let mgr = ProjectManager::new(
        DiskCache::new(tmp.0.join("cache")),
        Arc::new(CertNativeProbeFactory(Arc::clone(&probe))),
    )
    .unwrap();
    let mut spec = ProjectSpec::new(&unpacked);
    spec.project_file = Some(tmp.0.join("unpacked.dexrs-project.json"));
    let summary = mgr.open_project(spec).unwrap();
    let (_, _, _, full_desc) = find_sample_methods(&mgr, &summary.id);
    let cancel = AtomicBool::new(false);

    mgr.eval_method(
        &summary.id,
        EvalMethodParams {
            target: EvalMethodTarget::FullDescriptor(full_desc),
            args: Vec::new(),
            mocks: Vec::new(),
            max_fuel: 1000,
            max_depth: 8,
            use_jdk_helper: false,
            trace_calls: false,
            caller: None,
            min_sdk: None,
            silent_logging: true,
            wires: Vec::new(),
            overlays: Vec::new(),
            ..EvalMethodParams::default()
        },
        &cancel,
    )
    .unwrap();

    let snaps = probe.snapshots.lock().unwrap();
    assert_eq!(snaps.len(), 1);
    let s = &snaps[0];
    assert_eq!(s.version_name.as_deref(), Some("9.0.1"));
    assert_eq!(s.signing_certs, vec![v1_cert]);
    assert_eq!(s.native_libs, vec!["libdemo.so".to_owned()]);
    assert_eq!(s.libdemo.as_deref(), Some(demo_so.as_slice()));
    assert_eq!(s.symlink_evil_lib, None);
    assert_eq!(s.traversal_parent_dex, None);
}

// ---------------------------------------------------------------------------
// 11. Wave 12B-2: device, use_runidbg, runidbg_path, and setup_calls across
//     MCP `eval_method`, LSP `dexrs/eval`, validation, and remote-HTTP gating
// ---------------------------------------------------------------------------

#[test]
fn mcp_and_lsp_eval_device_runidbg_and_setup_calls_round_trip() {
    let tmp = TempDir::new("eval-w12b2-rt");
    let dex_copy = tmp.0.join("invoke.dex");
    fs::copy(fixture("java-invoke.dex"), &dex_copy).unwrap();

    let fake_eval = Arc::new(FakeEvalService::new(vec![
        EvalResponse {
            status: EvalStatus::Returned,
            value: Some(WireValue::Int(11)),
            threw_class: None,
            threw_message: None,
            stack_trace: Vec::new(),
            refusal: None,
            trace: Vec::new(),
            mutated_statics: Vec::new(),
            fuel_used: 15,
        },
        EvalResponse {
            status: EvalStatus::Returned,
            value: Some(WireValue::Int(22)),
            threw_class: None,
            threw_message: None,
            stack_trace: Vec::new(),
            refusal: None,
            trace: Vec::new(),
            mutated_statics: Vec::new(),
            fuel_used: 25,
        },
        EvalResponse {
            status: EvalStatus::Returned,
            value: Some(WireValue::Int(33)),
            threw_class: None,
            threw_message: None,
            stack_trace: Vec::new(),
            refusal: None,
            trace: Vec::new(),
            mutated_statics: Vec::new(),
            fuel_used: 35,
        },
    ]));

    let mgr = Arc::new(
        ProjectManager::new(
            DiskCache::new(tmp.0.join("cache")),
            Arc::new(FakeHookFactory {
                eval: Arc::clone(&fake_eval),
            }),
        )
        .unwrap(),
    );
    let mut spec = ProjectSpec::new(&dex_copy);
    spec.project_file = Some(tmp.0.join("invoke.dexrs-project.json"));
    let summary = mgr.open_project(spec).unwrap();
    let (_, _, _, full_desc) = find_sample_methods(&mgr, &summary.id);

    // 1. MCP tools/list schema + tools/call eval_method with device, use_runidbg, runidbg_path, setup_calls
    let init = mcp_req(
        1,
        "initialize",
        Some(JsonValue::object([
            ("protocolVersion", JsonValue::str("2025-03-26")),
            (
                "capabilities",
                JsonValue::object(Vec::<(&str, JsonValue)>::new()),
            ),
            (
                "clientInfo",
                JsonValue::object([
                    ("name", JsonValue::str("test")),
                    ("version", JsonValue::str("1")),
                ]),
            ),
        ])),
    );
    let initialized = JsonValue::object([
        ("jsonrpc", JsonValue::str("2.0")),
        ("method", JsonValue::str("notifications/initialized")),
    ])
    .to_json();
    let list_tools = mcp_req(2, "tools/list", None);
    let mcp_call = mcp_req(
        3,
        "tools/call",
        Some(JsonValue::object([
            ("name", JsonValue::str("eval_method")),
            (
                "arguments",
                JsonValue::parse(&format!(
                    r#"{{
                        "method": "{full_desc}",
                        "device": "Pixel8Pro",
                        "use_runidbg": true,
                        "runidbg_path": "/opt/tools/runidbg-cli",
                        "setup_calls": [
                            {{"method": "Lcom/example/Init;->\\u0435nit(I)V", "args": [42]}},
                            {{"class": "com.example.\\u0412oot", "name": "seed", "descriptor": "(Ljava/lang/String;)V", "args": ["abc"]}},
                            {{"class": "Lcom/example/Once;", "name": "\\u005cu0435"}}
                        ]
                    }}"#
                ))
                .unwrap(),
            ),
        ])),
    );
    let mcp_resps = run_mcp_lines(Arc::clone(&mgr), &[init, initialized, list_tools, mcp_call]);

    // Check schema properties for Wave 12B-2 fields
    let tools = by_id(&mcp_resps, 2)
        .get("result")
        .unwrap()
        .get("tools")
        .unwrap()
        .items();
    let eval_tool = tools
        .iter()
        .find(|t| t.get("name").and_then(JsonValue::as_string).as_deref() == Some("eval_method"))
        .unwrap();
    let props = eval_tool
        .get("inputSchema")
        .unwrap()
        .get("properties")
        .unwrap();
    assert!(props.get("device").is_some());
    assert!(props.get("use_runidbg").is_some());
    assert!(props.get("runidbg_path").is_some());
    assert!(props.get("setup_calls").is_some());

    let (is_err, payload) = parse_mcp_tool_json(by_id(&mcp_resps, 3));
    assert!(!is_err, "{payload}");
    assert_eq!(
        payload
            .get("value")
            .unwrap()
            .get("value")
            .and_then(JsonValue::as_i64),
        Some(11)
    );

    // 2. LSP dexrs/eval with camelCase AND snake_case aliases
    let (srv_r, mut cli_w) = MemPipe::pair();
    let (cli_r, srv_w) = MemPipe::pair();
    let mgr_bg = Arc::clone(&mgr);
    let srv_handle = thread::spawn(move || {
        serve_lsp_stream(mgr_bg, LspOptions::default(), srv_r, srv_w).unwrap();
    });
    let mut reader = BufReader::new(cli_r);
    send_lsp_req(
        &mut cli_w,
        1,
        "initialize",
        Some(JsonValue::object([(
            "capabilities",
            JsonValue::object(Vec::<(&str, JsonValue)>::new()),
        )])),
    );
    let _ = recv_lsp_response(&mut reader, 1);
    send_lsp_notif(&mut cli_w, "initialized", None);

    // 2a. camelCase options
    send_lsp_req(
        &mut cli_w,
        2,
        "dexrs/eval",
        Some(
            JsonValue::parse(&format!(
                r#"{{
                    "method": "{full_desc}",
                    "device": "S24Ultra",
                    "useRunidbg": true,
                    "runidbgPath": "/usr/local/bin/runidbg-cli",
                    "setupCalls": [
                        {{"method": "Lcom/example/State;->init([B)V", "args": [{{"type":"byte[]","hex":"cafe"}}]}},
                        {{"class": "com.example.State", "name": "warm"}}
                    ]
                }}"#
            ))
            .unwrap(),
        ),
    );
    assert!(matches!(
        recv_lsp_response(&mut reader, 2),
        RpcResponse::Ok { .. }
    ));

    // 2b. snake_case options in LSP
    send_lsp_req(
        &mut cli_w,
        3,
        "dexrs/eval",
        Some(
            JsonValue::parse(&format!(
                r#"{{
                    "method": "{full_desc}",
                    "device": "XIAOMI14",
                    "use_runidbg": true,
                    "runidbg_path": "/opt/runidbg",
                    "setup_calls": [
                        {{"class": "com.example.App", "name": "bootstrap", "descriptor": "()V"}}
                    ]
                }}"#
            ))
            .unwrap(),
        ),
    );
    assert!(matches!(
        recv_lsp_response(&mut reader, 3),
        RpcResponse::Ok { .. }
    ));

    send_lsp_req(&mut cli_w, 99, "shutdown", None);
    let _ = recv_lsp_response(&mut reader, 99);
    send_lsp_notif(&mut cli_w, "exit", None);
    drop(cli_w);
    srv_handle.join().unwrap();

    // Verify all 3 observed EvalOptions!
    let calls = fake_eval.take_calls();
    assert_eq!(calls.len(), 3);

    assert_eq!(calls[0].device.as_deref(), Some("pixel8pro"));
    assert!(calls[0].use_runidbg);
    assert_eq!(
        calls[0].runidbg_path,
        Some(PathBuf::from("/opt/tools/runidbg-cli"))
    );
    assert_eq!(
        calls[0].setup_calls,
        vec![
            EvalSetupCall {
                target: EvalMethodOverride::FullDescriptor(
                    "Lcom/example/Init;->\u{0435}nit(I)V".to_owned()
                ),
                args: vec![WireValue::Int(42)],
            },
            EvalSetupCall {
                target: EvalMethodOverride::ByClassAndName {
                    class: "com.example.\u{0412}oot".to_owned(),
                    name: "seed".to_owned(),
                    descriptor: Some("(Ljava/lang/String;)V".to_owned()),
                },
                args: vec![WireValue::string("abc")],
            },
            EvalSetupCall {
                target: EvalMethodOverride::ByClassAndName {
                    class: "Lcom/example/Once;".to_owned(),
                    name: r"\u0435".to_owned(),
                    descriptor: None,
                },
                args: Vec::new(),
            },
        ]
    );

    assert_eq!(calls[1].device.as_deref(), Some("s24ultra"));
    assert!(calls[1].use_runidbg);
    assert_eq!(
        calls[1].runidbg_path,
        Some(PathBuf::from("/usr/local/bin/runidbg-cli"))
    );
    assert_eq!(
        calls[1].setup_calls,
        vec![
            EvalSetupCall {
                target: EvalMethodOverride::FullDescriptor(
                    "Lcom/example/State;->init([B)V".to_owned()
                ),
                args: vec![WireValue::Array(WireArray::Byte(vec![
                    0xca_u8 as i8,
                    0xfe_u8 as i8,
                ]))],
            },
            EvalSetupCall {
                target: EvalMethodOverride::ByClassAndName {
                    class: "com.example.State".to_owned(),
                    name: "warm".to_owned(),
                    descriptor: None,
                },
                args: Vec::new(),
            },
        ]
    );

    assert_eq!(calls[2].device.as_deref(), Some("xiaomi14"));
    assert!(calls[2].use_runidbg);
    assert_eq!(calls[2].runidbg_path, Some(PathBuf::from("/opt/runidbg")));
    assert_eq!(
        calls[2].setup_calls,
        vec![EvalSetupCall {
            target: EvalMethodOverride::ByClassAndName {
                class: "com.example.App".to_owned(),
                name: "bootstrap".to_owned(),
                descriptor: Some("()V".to_owned()),
            },
            args: Vec::new(),
        }]
    );
}

#[test]
fn mcp_and_lsp_eval_rejects_invalid_device_runidbg_path_and_setup_calls() {
    let tmp = TempDir::new("eval-w12b2-validate");
    let dex_copy = tmp.0.join("invoke.dex");
    fs::copy(fixture("java-invoke.dex"), &dex_copy).unwrap();

    let fake_eval = Arc::new(FakeEvalService::new(Vec::new()));
    let mgr = Arc::new(
        ProjectManager::new(
            DiskCache::new(tmp.0.join("cache")),
            Arc::new(FakeHookFactory {
                eval: Arc::clone(&fake_eval),
            }),
        )
        .unwrap(),
    );
    let mut spec = ProjectSpec::new(&dex_copy);
    spec.project_file = Some(tmp.0.join("invoke.dexrs-project.json"));
    let summary = mgr.open_project(spec).unwrap();
    let (_, _, _, full_desc) = find_sample_methods(&mgr, &summary.id);

    let seventeen_setup_calls: String = (0..17)
        .map(|i| format!(r#"{{"method":"La/A;->m{i}()V"}}"#))
        .collect::<Vec<_>>()
        .join(",");
    let huge_path = "x".repeat(4097);

    let shared_bad = vec![
        format!(r#"{{"method":"{full_desc}","device":"iphone15"}}"#),
        format!(r#"{{"method":"{full_desc}","device":""}}"#),
        format!(r#"{{"method":"{full_desc}","device":123}}"#),
        format!(r#"{{"method":"{full_desc}","use_runidbg":"yes"}}"#),
        format!(r#"{{"method":"{full_desc}","runidbg_path":""}}"#),
        format!(r#"{{"method":"{full_desc}","runidbg_path":"/tmp/a\u0000b"}}"#),
        format!(r#"{{"method":"{full_desc}","runidbg_path":"{huge_path}"}}"#),
        format!(r#"{{"method":"{full_desc}","setup_calls":[{seventeen_setup_calls}]}}"#),
        format!(
            r#"{{"method":"{full_desc}","setup_calls":[{{"method":"La/A;->m()V","extra":1}}]}}"#
        ),
        format!(
            r#"{{"method":"{full_desc}","setup_calls":[{{"method":"La/A;->m()V","class":"La/A;"}}]}}"#
        ),
        format!(r#"{{"method":"{full_desc}","setup_calls":[{{"class":"La/A;"}}]}}"#),
        format!(r#"{{"method":"{full_desc}","setup_calls":"not-array"}}"#),
    ];

    // 1. MCP validation (-32602)
    let init = mcp_req(
        1,
        "initialize",
        Some(JsonValue::object([
            ("protocolVersion", JsonValue::str("2025-03-26")),
            (
                "capabilities",
                JsonValue::object(Vec::<(&str, JsonValue)>::new()),
            ),
            (
                "clientInfo",
                JsonValue::object([
                    ("name", JsonValue::str("test")),
                    ("version", JsonValue::str("1")),
                ]),
            ),
        ])),
    );
    let initialized = JsonValue::object([
        ("jsonrpc", JsonValue::str("2.0")),
        ("method", JsonValue::str("notifications/initialized")),
    ])
    .to_json();

    for (idx, body) in shared_bad.iter().enumerate() {
        let req_id = 10 + idx as i64;
        let call = mcp_req(
            req_id,
            "tools/call",
            Some(JsonValue::object([
                ("name", JsonValue::str("eval_method")),
                ("arguments", JsonValue::parse(body).unwrap()),
            ])),
        );
        let resps = run_mcp_lines(Arc::clone(&mgr), &[init.clone(), initialized.clone(), call]);
        let resp = by_id(&resps, req_id);
        let code = resp
            .get("error")
            .and_then(|e| e.get("code"))
            .and_then(JsonValue::as_i64);
        assert_eq!(
            code,
            Some(-32602),
            "expected MCP -32602 for `{body}`, got {resp}"
        );
    }

    // 2. LSP validation (-32602), including camelCase/snake_case conflict checks
    let mut lsp_bad = shared_bad;
    lsp_bad.push(format!(
        r#"{{"method":"{full_desc}","useRunidbg":true,"use_runidbg":false}}"#
    ));
    lsp_bad.push(format!(
        r#"{{"method":"{full_desc}","runidbgPath":"/a","runidbg_path":"/b"}}"#
    ));
    lsp_bad.push(format!(
        r#"{{"method":"{full_desc}","setupCalls":[{{"method":"La/A;->m()V"}}],"setup_calls":[{{"method":"Lb/B;->n()V"}}]}}"#
    ));

    let (srv_r, mut cli_w) = MemPipe::pair();
    let (cli_r, srv_w) = MemPipe::pair();
    let mgr_bg = Arc::clone(&mgr);
    let srv_handle = thread::spawn(move || {
        serve_lsp_stream(mgr_bg, LspOptions::default(), srv_r, srv_w).unwrap();
    });
    let mut reader = BufReader::new(cli_r);
    send_lsp_req(
        &mut cli_w,
        1,
        "initialize",
        Some(JsonValue::object([(
            "capabilities",
            JsonValue::object(Vec::<(&str, JsonValue)>::new()),
        )])),
    );
    let _ = recv_lsp_response(&mut reader, 1);
    send_lsp_notif(&mut cli_w, "initialized", None);

    for (idx, body) in lsp_bad.iter().enumerate() {
        let req_id = 10 + idx as i64;
        send_lsp_req(
            &mut cli_w,
            req_id,
            "dexrs/eval",
            Some(JsonValue::parse(body).unwrap()),
        );
        let RpcResponse::Err { error, .. } = recv_lsp_response(&mut reader, req_id) else {
            panic!("expected LSP -32602 error for `{body}`");
        };
        assert_eq!(
            error.code, -32602,
            "expected LSP -32602 for `{body}`, got {error:?}"
        );
    }

    send_lsp_req(&mut cli_w, 99, "shutdown", None);
    let _ = recv_lsp_response(&mut reader, 99);
    send_lsp_notif(&mut cli_w, "exit", None);
    drop(cli_w);
    srv_handle.join().unwrap();

    assert!(
        fake_eval.take_calls().is_empty(),
        "no invalid eval request should reach EvalService"
    );
}

#[test]
fn eval_remote_session_rejects_runidbg_across_manager_mcp_and_lsp() {
    let tmp = TempDir::new("eval-w12b2-remote");
    let dex_copy = tmp.0.join("invoke.dex");
    fs::copy(fixture("java-invoke.dex"), &dex_copy).unwrap();

    let fake_eval = Arc::new(FakeEvalService::new(vec![
        EvalResponse {
            status: EvalStatus::Returned,
            value: Some(WireValue::Int(7)),
            threw_class: None,
            threw_message: None,
            stack_trace: Vec::new(),
            refusal: None,
            trace: Vec::new(),
            mutated_statics: Vec::new(),
            fuel_used: 5,
        };
        2
    ]));

    let mgr = Arc::new(
        ProjectManager::new(
            DiskCache::new(tmp.0.join("cache")),
            Arc::new(FakeHookFactory {
                eval: Arc::clone(&fake_eval),
            }),
        )
        .unwrap()
        .with_allow_host_overlay_paths(false),
    );
    let mut spec = ProjectSpec::new(&dex_copy);
    spec.project_file = Some(tmp.0.join("invoke.dexrs-project.json"));
    let summary = mgr.open_project(spec).unwrap();
    let (_, _, _, full_desc) = find_sample_methods(&mgr, &summary.id);
    let cancel = AtomicBool::new(false);

    // 1. ProjectManager directly rejects use_runidbg=true, runidbg_path=Some(..), and both.
    for (use_runidbg, runidbg_path) in [
        (true, None),
        (false, Some(PathBuf::from("/opt/runidbg-cli"))),
        (true, Some(PathBuf::from("/opt/runidbg-cli"))),
    ] {
        let err = mgr
            .eval_method_report(
                &summary.id,
                EvalMethodParams {
                    target: EvalMethodTarget::FullDescriptor(full_desc.clone()),
                    use_runidbg,
                    runidbg_path,
                    ..EvalMethodParams::default()
                },
                &cancel,
            )
            .unwrap_err();
        assert!(
            matches!(err, ProjectError::InvalidInput(ref msg) if msg.contains("use_runidbg") && msg.contains("runidbg_path")),
            "unexpected error for ({use_runidbg}): {err}"
        );
    }

    // 2. MCP eval_method rejects use_runidbg & runidbg_path on remote sessions, but allows device + setup_calls.
    let init = mcp_req(
        1,
        "initialize",
        Some(JsonValue::object([
            ("protocolVersion", JsonValue::str("2025-03-26")),
            (
                "capabilities",
                JsonValue::object(Vec::<(&str, JsonValue)>::new()),
            ),
            (
                "clientInfo",
                JsonValue::object([
                    ("name", JsonValue::str("test")),
                    ("version", JsonValue::str("1")),
                ]),
            ),
        ])),
    );
    let initialized = JsonValue::object([
        ("jsonrpc", JsonValue::str("2.0")),
        ("method", JsonValue::str("notifications/initialized")),
    ])
    .to_json();
    let mcp_use_runidbg = mcp_req(
        2,
        "tools/call",
        Some(JsonValue::object([
            ("name", JsonValue::str("eval_method")),
            (
                "arguments",
                JsonValue::parse(&format!(r#"{{"method":"{full_desc}","use_runidbg":true}}"#))
                    .unwrap(),
            ),
        ])),
    );
    let mcp_runidbg_path = mcp_req(
        3,
        "tools/call",
        Some(JsonValue::object([
            ("name", JsonValue::str("eval_method")),
            (
                "arguments",
                JsonValue::parse(&format!(
                    r#"{{"method":"{full_desc}","runidbg_path":"/opt/runidbg-cli"}}"#
                ))
                .unwrap(),
            ),
        ])),
    );
    let mcp_allowed = mcp_req(
        4,
        "tools/call",
        Some(JsonValue::object([
            ("name", JsonValue::str("eval_method")),
            (
                "arguments",
                JsonValue::parse(&format!(
                    r#"{{"method":"{full_desc}","device":"pixel5","setup_calls":[{{"method":"La/A;->init()V"}}]}}"#
                ))
                .unwrap(),
            ),
        ])),
    );
    let resps = run_mcp_lines(
        Arc::clone(&mgr),
        &[
            init,
            initialized,
            mcp_use_runidbg,
            mcp_runidbg_path,
            mcp_allowed,
        ],
    );
    let (err2, p2) = parse_mcp_tool_json(by_id(&resps, 2));
    assert!(err2 && p2.to_json().contains("use_runidbg"), "{p2}");
    let (err3, p3) = parse_mcp_tool_json(by_id(&resps, 3));
    assert!(err3 && p3.to_json().contains("runidbg_path"), "{p3}");
    let (err4, p4) = parse_mcp_tool_json(by_id(&resps, 4));
    assert!(!err4, "{p4}");

    // 3. LSP dexrs/eval rejects useRunidbg & runidbgPath on remote sessions, but allows device + setupCalls.
    let (srv_r, mut cli_w) = MemPipe::pair();
    let (cli_r, srv_w) = MemPipe::pair();
    let mgr_bg = Arc::clone(&mgr);
    let srv_handle = thread::spawn(move || {
        serve_lsp_stream(mgr_bg, LspOptions::default(), srv_r, srv_w).unwrap();
    });
    let mut reader = BufReader::new(cli_r);
    send_lsp_req(
        &mut cli_w,
        1,
        "initialize",
        Some(JsonValue::object([(
            "capabilities",
            JsonValue::object(Vec::<(&str, JsonValue)>::new()),
        )])),
    );
    let _ = recv_lsp_response(&mut reader, 1);
    send_lsp_notif(&mut cli_w, "initialized", None);

    send_lsp_req(
        &mut cli_w,
        2,
        "dexrs/eval",
        Some(
            JsonValue::parse(&format!(r#"{{"method":"{full_desc}","useRunidbg":true}}"#)).unwrap(),
        ),
    );
    let RpcResponse::Err { error: err_u, .. } = recv_lsp_response(&mut reader, 2) else {
        panic!("expected LSP error for useRunidbg on remote session");
    };
    assert!(err_u.message.contains("use_runidbg"), "{err_u:?}");

    send_lsp_req(
        &mut cli_w,
        3,
        "dexrs/eval",
        Some(
            JsonValue::parse(&format!(
                r#"{{"method":"{full_desc}","runidbgPath":"/opt/runidbg-cli"}}"#
            ))
            .unwrap(),
        ),
    );
    let RpcResponse::Err { error: err_p, .. } = recv_lsp_response(&mut reader, 3) else {
        panic!("expected LSP error for runidbgPath on remote session");
    };
    assert!(err_p.message.contains("runidbg_path"), "{err_p:?}");

    send_lsp_req(
        &mut cli_w,
        4,
        "dexrs/eval",
        Some(
            JsonValue::parse(&format!(
                r#"{{"method":"{full_desc}","device":"pixel5","setupCalls":[{{"method":"La/A;->init()V"}}]}}"#
            ))
            .unwrap(),
        ),
    );
    assert!(matches!(
        recv_lsp_response(&mut reader, 4),
        RpcResponse::Ok { .. }
    ));

    send_lsp_req(&mut cli_w, 99, "shutdown", None);
    let _ = recv_lsp_response(&mut reader, 99);
    send_lsp_notif(&mut cli_w, "exit", None);
    drop(cli_w);
    srv_handle.join().unwrap();

    let calls = fake_eval.take_calls();
    assert_eq!(calls.len(), 2);
    for c in &calls {
        assert_eq!(c.device.as_deref(), Some("pixel5"));
        assert!(!c.use_runidbg);
        assert_eq!(c.runidbg_path, None);
        assert_eq!(c.setup_calls.len(), 1);
    }
}

#[test]
fn eval_setup_calls_resolve_analyst_renamed_symbols() {
    let tmp = TempDir::new("eval-w12b2-setup-rename");
    let dex_path = tmp.0.join("unicode.dex");
    fs::write(
        &dex_path,
        build_unicode_method_dex("Lpkg/Target;", "\u{0435}ay", 55),
    )
    .unwrap();

    let fake_eval = Arc::new(FakeEvalService::new(vec![EvalResponse {
        status: EvalStatus::Returned,
        value: Some(WireValue::Int(55)),
        threw_class: None,
        threw_message: None,
        stack_trace: Vec::new(),
        refusal: None,
        trace: Vec::new(),
        mutated_statics: Vec::new(),
        fuel_used: 4,
    }]));
    let mgr = ProjectManager::new(
        DiskCache::new(tmp.0.join("cache")),
        Arc::new(FakeHookFactory {
            eval: Arc::clone(&fake_eval),
        }),
    )
    .unwrap();
    let mut spec = ProjectSpec::new(&dex_path);
    spec.project_file = Some(tmp.0.join("unicode.dexrs-project.json"));
    let summary = mgr.open_project(spec).unwrap();
    let cancel = AtomicBool::new(false);

    mgr.apply_rename(
        &summary.id,
        dexrs_server::RenameKind::Class,
        "Lpkg/Target;",
        "CryptoBox",
    )
    .unwrap();
    mgr.apply_rename(
        &summary.id,
        dexrs_server::RenameKind::Method,
        r"Lpkg/Target;->\u0435ay()I",
        "initKey",
    )
    .unwrap();

    mgr.eval_method_report(
        &summary.id,
        EvalMethodParams {
            target: EvalMethodTarget::FullDescriptor("Lpkg/CryptoBox;->initKey()I".to_owned()),
            setup_calls: vec![
                EvalSetupCall {
                    target: EvalMethodOverride::ByClassAndName {
                        class: "pkg.CryptoBox".to_owned(),
                        name: "initKey".to_owned(),
                        descriptor: None,
                    },
                    args: Vec::new(),
                },
                EvalSetupCall {
                    target: EvalMethodOverride::ByClassAndName {
                        class: "probe.OverlayHelper".to_owned(),
                        name: "prepare".to_owned(),
                        descriptor: None,
                    },
                    args: vec![WireValue::Int(9)],
                },
            ],
            ..EvalMethodParams::default()
        },
        &cancel,
    )
    .unwrap();

    let calls = fake_eval.take_calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls[0].setup_calls,
        vec![
            EvalSetupCall {
                target: EvalMethodOverride::FullDescriptor(
                    "Lpkg/Target;->\u{0435}ay()I".to_owned()
                ),
                args: Vec::new(),
            },
            EvalSetupCall {
                target: EvalMethodOverride::ByClassAndName {
                    class: "probe.OverlayHelper".to_owned(),
                    name: "prepare".to_owned(),
                    descriptor: None,
                },
                args: vec![WireValue::Int(9)],
            },
        ]
    );
}

#[test]
fn eval_mcp_and_lsp_trace_limit_and_filters_round_trip() {
    let tmp = TempDir::new("w12c-trace-filters");
    let dex_copy = tmp.0.join("arith.dex");
    fs::copy(fixture("java-arith.dex"), &dex_copy).unwrap();

    let large_trace: Vec<EvalTraceEntry> = (0..605)
        .map(|i| EvalTraceEntry {
            depth: 1,
            method: "Lpkg/T;->step(I)I".into(),
            args_summary: i.to_string().into_boxed_str(),
            outcome: format!("= {i}").into_boxed_str(),
        })
        .collect();
    let large_resp = EvalResponse {
        status: EvalStatus::Returned,
        value: Some(WireValue::Int(605)),
        threw_class: None,
        threw_message: None,
        stack_trace: Vec::new(),
        refusal: None,
        trace: large_trace,
        mutated_statics: Vec::new(),
        fuel_used: 2000,
    };
    let ok_void = EvalResponse {
        status: EvalStatus::Void,
        value: None,
        threw_class: None,
        threw_message: None,
        stack_trace: Vec::new(),
        refusal: None,
        trace: Vec::new(),
        mutated_statics: Vec::new(),
        fuel_used: 10,
    };

    let fake_eval = Arc::new(FakeEvalService::new(vec![
        large_resp.clone(),
        ok_void.clone(),
        ok_void.clone(),
        large_resp,
        ok_void.clone(),
        ok_void,
    ]));
    let factory: Arc<dyn HookFactory> = Arc::new(FakeHookFactory {
        eval: Arc::clone(&fake_eval),
    });
    let mgr = Arc::new(ProjectManager::new(DiskCache::new(tmp.0.join("cache")), factory).unwrap());
    let mut spec = ProjectSpec::new(&dex_copy);
    spec.project_file = Some(tmp.0.join("trace.dexrs-project.json"));
    let summary = mgr.open_project(spec).unwrap();
    let (_, _, _, full_desc) = find_sample_methods(&mgr, &summary.id);

    // 1. MCP `eval_method`:
    //    - `trace_limit: 0` (unlimited) + `trace_program_only: true` + `trace_include` + `trace_exclude`
    //      auto-enables `trace_calls` and returns all 605 trace entries (> 512) without truncation!
    //    - `trace_limit: null` also means unlimited (`None`).
    //    - Explicit `trace_calls: false` is respected even when `trace_limit` is supplied.
    //    - Invalid `trace_limit: -1` returns `-32602 Invalid params`.
    let init = mcp_req(
        1,
        "initialize",
        Some(JsonValue::object([
            ("protocolVersion", JsonValue::str("2025-03-26")),
            (
                "capabilities",
                JsonValue::object(Vec::<(&str, JsonValue)>::new()),
            ),
            (
                "clientInfo",
                JsonValue::object([
                    ("name", JsonValue::str("test")),
                    ("version", JsonValue::str("1")),
                ]),
            ),
        ])),
    );
    let initialized = JsonValue::object([
        ("jsonrpc", JsonValue::str("2.0")),
        ("method", JsonValue::str("notifications/initialized")),
    ])
    .to_json();
    let call_2 = format!(
        r#"{{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{{"name":"eval_method","arguments":{{"method":"{full_desc}","trace_limit":0,"trace_program_only":true,"trace_include":["com.example","\\u0435ay"],"trace_exclude":["noise"]}}}}}}"#
    );
    let call_3 = format!(
        r#"{{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{{"name":"eval_method","arguments":{{"method":"{full_desc}","trace_limit":null}}}}}}"#
    );
    let call_4 = format!(
        r#"{{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{{"name":"eval_method","arguments":{{"method":"{full_desc}","trace_calls":false,"trace_limit":128}}}}}}"#
    );
    let call_5 = format!(
        r#"{{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{{"name":"eval_method","arguments":{{"method":"{full_desc}","trace_limit":-1}}}}}}"#
    );

    let r2 = run_mcp_lines(
        Arc::clone(&mgr),
        &[init.clone(), initialized.clone(), call_2],
    );
    let r3 = run_mcp_lines(
        Arc::clone(&mgr),
        &[init.clone(), initialized.clone(), call_3],
    );
    let r4 = run_mcp_lines(
        Arc::clone(&mgr),
        &[init.clone(), initialized.clone(), call_4],
    );
    let r5 = run_mcp_lines(Arc::clone(&mgr), &[init, initialized, call_5]);

    let (is_err, r2_payload) = parse_mcp_tool_json(by_id(&r2, 2));
    assert!(!is_err, "{r2_payload}");
    assert_eq!(r2_payload.get("trace").unwrap().items().len(), 605);
    assert_eq!(
        r2_payload.get("trace").unwrap().items()[7]
            .get("args")
            .and_then(JsonValue::as_string)
            .as_deref(),
        Some("7")
    );
    let (is_err3, _) = parse_mcp_tool_json(by_id(&r3, 3));
    assert!(!is_err3);
    let (is_err4, _) = parse_mcp_tool_json(by_id(&r4, 4));
    assert!(!is_err4);
    assert_eq!(
        by_id(&r5, 5)
            .get("error")
            .and_then(|e| e.get("code"))
            .and_then(JsonValue::as_i64),
        Some(-32602)
    );

    let mcp_calls = fake_eval.take_calls();
    assert_eq!(mcp_calls.len(), 3);
    assert!(mcp_calls[0].trace_calls);
    assert_eq!(mcp_calls[0].trace_limit, None);
    assert!(mcp_calls[0].trace_program_only);
    assert_eq!(
        mcp_calls[0].trace_include,
        vec!["com.example", "\u{0435}ay"]
    );
    assert_eq!(mcp_calls[0].trace_exclude, vec!["noise"]);

    assert!(mcp_calls[1].trace_calls);
    assert_eq!(mcp_calls[1].trace_limit, None);
    assert!(!mcp_calls[1].trace_program_only);

    assert!(!mcp_calls[2].trace_calls);
    assert_eq!(mcp_calls[2].trace_limit, Some(128));

    // 2. LSP `dexrs/eval`:
    //    - camelCase `traceLimit: null`, `traceProgramOnly: true`, `traceInclude`, `traceExclude`
    //    - `traceLimit: 0` (unlimited) and positive `traceLimit: 4096`
    //    - conflicting `traceLimit` vs `trace_limit` rejected with `-32602`.
    let (srv_r, mut cli_w) = MemPipe::pair();
    let (cli_r, srv_w) = MemPipe::pair();
    let mgr_bg = Arc::clone(&mgr);
    let srv_handle = thread::spawn(move || {
        serve_lsp_stream(mgr_bg, LspOptions::default(), srv_r, srv_w).unwrap();
    });
    let mut reader = BufReader::new(cli_r);

    send_lsp_req(
        &mut cli_w,
        1,
        "initialize",
        Some(JsonValue::object([(
            "capabilities",
            JsonValue::object(Vec::<(&str, JsonValue)>::new()),
        )])),
    );
    assert!(matches!(
        recv_lsp_response(&mut reader, 1),
        RpcResponse::Ok { .. }
    ));
    send_lsp_notif(&mut cli_w, "initialized", None);

    send_lsp_req(
        &mut cli_w,
        2,
        "dexrs/eval",
        Some(
            JsonValue::parse(&format!(
                r#"{{"method":"{full_desc}","traceLimit":null,"traceProgramOnly":true,"traceInclude":["pkg.Demo"],"traceExclude":["skipMe"]}}"#
            ))
            .unwrap(),
        ),
    );
    let RpcResponse::Ok { result: l2, .. } = recv_lsp_response(&mut reader, 2) else {
        panic!("expected Ok for LSP id=2");
    };
    assert_eq!(l2.get("trace").unwrap().items().len(), 605);

    send_lsp_req(
        &mut cli_w,
        3,
        "dexrs/eval",
        Some(JsonValue::parse(&format!(r#"{{"method":"{full_desc}","traceLimit":0}}"#)).unwrap()),
    );
    assert!(matches!(
        recv_lsp_response(&mut reader, 3),
        RpcResponse::Ok { .. }
    ));

    send_lsp_req(
        &mut cli_w,
        4,
        "dexrs/eval",
        Some(
            JsonValue::parse(&format!(
                r#"{{"method":"{full_desc}","traceLimit":4096,"traceCalls":false}}"#
            ))
            .unwrap(),
        ),
    );
    assert!(matches!(
        recv_lsp_response(&mut reader, 4),
        RpcResponse::Ok { .. }
    ));

    send_lsp_req(
        &mut cli_w,
        5,
        "dexrs/eval",
        Some(
            JsonValue::parse(&format!(
                r#"{{"method":"{full_desc}","traceLimit":10,"trace_limit":20}}"#
            ))
            .unwrap(),
        ),
    );
    let RpcResponse::Err { error, .. } = recv_lsp_response(&mut reader, 5) else {
        panic!("expected Err for conflicting traceLimit/trace_limit");
    };
    assert_eq!(error.code, -32602);

    send_lsp_req(&mut cli_w, 6, "shutdown", None);
    assert!(matches!(
        recv_lsp_response(&mut reader, 6),
        RpcResponse::Ok { .. }
    ));
    send_lsp_notif(&mut cli_w, "exit", None);
    drop(cli_w);
    srv_handle.join().unwrap();

    let lsp_calls = fake_eval.take_calls();
    assert_eq!(lsp_calls.len(), 3);
    assert!(lsp_calls[0].trace_calls);
    assert_eq!(lsp_calls[0].trace_limit, None);
    assert!(lsp_calls[0].trace_program_only);
    assert_eq!(lsp_calls[0].trace_include, vec!["pkg.Demo"]);
    assert_eq!(lsp_calls[0].trace_exclude, vec!["skipMe"]);

    assert!(lsp_calls[1].trace_calls);
    assert_eq!(lsp_calls[1].trace_limit, None);

    assert!(!lsp_calls[2].trace_calls);
    assert_eq!(lsp_calls[2].trace_limit, Some(4096));
}

#[test]
fn eval_remote_session_enforces_trace_limit_cap_while_local_allows_unlimited() {
    let tmp = TempDir::new("w12-remote-trace-limit");
    let dex_copy = tmp.0.join("arith.dex");
    fs::copy(fixture("java-arith.dex"), &dex_copy).unwrap();

    let ok_resp = EvalResponse {
        status: EvalStatus::Returned,
        value: Some(WireValue::Int(1)),
        threw_class: None,
        threw_message: None,
        stack_trace: Vec::new(),
        refusal: None,
        trace: Vec::new(),
        mutated_statics: Vec::new(),
        fuel_used: 5,
    };

    // 1. Remote session (`allow_host_overlay_paths == false`):
    //    rejects `None` (null/0) and `Some(100_000)` (> 32_768), accepts `Some(8192)` and `Some(32_768)`.
    let remote_fake = Arc::new(FakeEvalService::new(vec![ok_resp.clone(); 8]));
    let remote_mgr = Arc::new(
        ProjectManager::new(
            DiskCache::new(tmp.0.join("cache-remote")),
            Arc::new(FakeHookFactory {
                eval: Arc::clone(&remote_fake),
            }),
        )
        .unwrap()
        .with_allow_host_overlay_paths(false),
    );
    let mut remote_spec = ProjectSpec::new(&dex_copy);
    remote_spec.project_file = Some(tmp.0.join("remote.dexrs-project.json"));
    let remote_sum = remote_mgr.open_project(remote_spec).unwrap();
    let (_, _, _, full_desc) = find_sample_methods(&remote_mgr, &remote_sum.id);
    let cancel = AtomicBool::new(false);

    // 1a. ProjectManager directly
    for bad_limit in [None, Some(32_769), Some(100_000)] {
        let err = remote_mgr
            .eval_method_report(
                &remote_sum.id,
                EvalMethodParams {
                    target: EvalMethodTarget::FullDescriptor(full_desc.clone()),
                    trace_calls: true,
                    trace_limit: bad_limit,
                    ..EvalMethodParams::default()
                },
                &cancel,
            )
            .unwrap_err();
        assert!(
            matches!(err, ProjectError::InvalidInput(ref msg) if msg.contains("trace_limit") && msg.contains("32768")),
            "expected InvalidInput for remote trace_limit={bad_limit:?}, got {err}"
        );
    }
    for ok_limit in [
        Some(8192),
        Some(dexrs_server::eval_json::MAX_REMOTE_TRACE_LIMIT),
    ] {
        let rep = remote_mgr
            .eval_method_report(
                &remote_sum.id,
                EvalMethodParams {
                    target: EvalMethodTarget::FullDescriptor(full_desc.clone()),
                    trace_calls: true,
                    trace_limit: ok_limit,
                    ..EvalMethodParams::default()
                },
                &cancel,
            )
            .unwrap();
        assert_eq!(rep.response.status, EvalStatus::Returned);
    }

    // 1b. MCP eval_method on remote session
    let init = mcp_req(
        1,
        "initialize",
        Some(JsonValue::object([
            ("protocolVersion", JsonValue::str("2025-03-26")),
            (
                "capabilities",
                JsonValue::object(Vec::<(&str, JsonValue)>::new()),
            ),
            (
                "clientInfo",
                JsonValue::object([
                    ("name", JsonValue::str("test")),
                    ("version", JsonValue::str("1")),
                ]),
            ),
        ])),
    );
    let initialized = JsonValue::object([
        ("jsonrpc", JsonValue::str("2.0")),
        ("method", JsonValue::str("notifications/initialized")),
    ])
    .to_json();
    let mcp_null = format!(
        r#"{{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{{"name":"eval_method","arguments":{{"method":"{full_desc}","trace_limit":null}}}}}}"#
    );
    let mcp_zero = format!(
        r#"{{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{{"name":"eval_method","arguments":{{"method":"{full_desc}","trace_limit":0}}}}}}"#
    );
    let mcp_huge = format!(
        r#"{{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{{"name":"eval_method","arguments":{{"method":"{full_desc}","trace_limit":100000}}}}}}"#
    );
    let mcp_ok = format!(
        r#"{{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{{"name":"eval_method","arguments":{{"method":"{full_desc}","trace_limit":8192}}}}}}"#
    );
    let mcp_resps = run_mcp_lines(
        Arc::clone(&remote_mgr),
        &[
            init.clone(),
            initialized.clone(),
            mcp_null,
            mcp_zero,
            mcp_huge,
            mcp_ok,
        ],
    );
    for id in [2, 3, 4] {
        let (is_err, payload) = parse_mcp_tool_json(by_id(&mcp_resps, id));
        assert!(
            is_err && payload.to_json().contains("trace_limit"),
            "expected remote MCP rejection for id={id}, got {payload}"
        );
    }
    let (is_err_ok, payload_ok) = parse_mcp_tool_json(by_id(&mcp_resps, 5));
    assert!(
        !is_err_ok,
        "expected remote MCP acceptance for 8192: {payload_ok}"
    );

    // 1c. LSP dexrs/eval on remote session
    let (srv_r, mut cli_w) = MemPipe::pair();
    let (cli_r, srv_w) = MemPipe::pair();
    let mgr_bg = Arc::clone(&remote_mgr);
    let srv_handle = thread::spawn(move || {
        serve_lsp_stream(mgr_bg, LspOptions::default(), srv_r, srv_w).unwrap();
    });
    let mut reader = BufReader::new(cli_r);
    send_lsp_req(
        &mut cli_w,
        1,
        "initialize",
        Some(JsonValue::object([(
            "capabilities",
            JsonValue::object(Vec::<(&str, JsonValue)>::new()),
        )])),
    );
    let _ = recv_lsp_response(&mut reader, 1);
    send_lsp_notif(&mut cli_w, "initialized", None);

    for (req_id, raw_limit) in [(2, "null"), (3, "0"), (4, "100000")] {
        send_lsp_req(
            &mut cli_w,
            req_id,
            "dexrs/eval",
            Some(
                JsonValue::parse(&format!(
                    r#"{{"method":"{full_desc}","traceLimit":{raw_limit}}}"#
                ))
                .unwrap(),
            ),
        );
        let RpcResponse::Err { error, .. } = recv_lsp_response(&mut reader, req_id) else {
            panic!("expected remote LSP rejection for traceLimit={raw_limit}");
        };
        assert!(error.message.contains("trace_limit"), "{error:?}");
    }
    send_lsp_req(
        &mut cli_w,
        5,
        "dexrs/eval",
        Some(
            JsonValue::parse(&format!(r#"{{"method":"{full_desc}","traceLimit":8192}}"#)).unwrap(),
        ),
    );
    assert!(matches!(
        recv_lsp_response(&mut reader, 5),
        RpcResponse::Ok { .. }
    ));
    send_lsp_req(&mut cli_w, 99, "shutdown", None);
    let _ = recv_lsp_response(&mut reader, 99);
    send_lsp_notif(&mut cli_w, "exit", None);
    drop(cli_w);
    srv_handle.join().unwrap();

    // 2. Local session (`allow_host_overlay_paths == true`, default):
    //    continues to accept `trace_limit: null` / `0` / `100_000`!
    let local_fake = Arc::new(FakeEvalService::new(vec![ok_resp; 4]));
    let local_mgr = Arc::new(
        ProjectManager::new(
            DiskCache::new(tmp.0.join("cache-local")),
            Arc::new(FakeHookFactory {
                eval: Arc::clone(&local_fake),
            }),
        )
        .unwrap(),
    );
    assert!(local_mgr.allow_host_overlay_paths());
    let mut local_spec = ProjectSpec::new(&dex_copy);
    local_spec.project_file = Some(tmp.0.join("local.dexrs-project.json"));
    let _local_sum = local_mgr.open_project(local_spec).unwrap();

    let local_null = format!(
        r#"{{"jsonrpc":"2.0","id":10,"method":"tools/call","params":{{"name":"eval_method","arguments":{{"method":"{full_desc}","trace_limit":null}}}}}}"#
    );
    let local_zero = format!(
        r#"{{"jsonrpc":"2.0","id":11,"method":"tools/call","params":{{"name":"eval_method","arguments":{{"method":"{full_desc}","trace_limit":0}}}}}}"#
    );
    let local_big = format!(
        r#"{{"jsonrpc":"2.0","id":12,"method":"tools/call","params":{{"name":"eval_method","arguments":{{"method":"{full_desc}","trace_limit":100000}}}}}}"#
    );
    let local_resps = run_mcp_lines(
        Arc::clone(&local_mgr),
        &[init, initialized, local_null, local_zero, local_big],
    );
    for id in [10, 11, 12] {
        let (is_err, payload) = parse_mcp_tool_json(by_id(&local_resps, id));
        assert!(!is_err, "local MCP should allow id={id}, got {payload}");
    }
    let local_calls = local_fake.take_calls();
    assert_eq!(local_calls.len(), 3);
    assert_eq!(
        local_calls
            .iter()
            .filter(|c| c.trace_limit.is_none())
            .count(),
        2
    );
    assert!(local_calls.iter().any(|c| c.trace_limit == Some(100_000)));
}

// ---------------------------------------------------------------------------
// 12. Wave 13B: ServerApkContext raw_resource / read_apk_entry / list_apk_entries
//     (ZIP APK + unpacked dir with traversal/symlink refusal) and
//     MCP/LSP `captured_artifacts` serialization
// ---------------------------------------------------------------------------

/// Builds a `resources.arsc` with:
/// - `0x7f010000`: `@string/plain` = `"not-an-entry-path"`
/// - `0x7f020000`: `@raw/payload` = `"res/raw/payload.bin"`
/// - `0x7f020001`: `@raw/short_raw` = `"res/ab.bin"`
/// - `0x7f020002`: `@raw/traversal_raw` = `"../outside/secret.txt"`
/// - `0x7f020003`: `@raw/alias_raw` = `@0x7f020000` (`TYPE_REFERENCE`)
/// - `0x7f020004`: `@raw/symlink_raw` = `"res/raw/evil_link.bin"`
fn build_wave13_arsc(package: &str) -> Vec<u8> {
    const RES_TABLE_TYPE: u16 = 0x0002;
    const RES_TABLE_PACKAGE_TYPE: u16 = 0x0200;
    const RES_TABLE_TYPE_TYPE: u16 = 0x0201;
    const TYPE_REFERENCE: u8 = 0x01;
    const TYPE_STRING: u8 = 0x03;

    let global_pool = encode_utf16_string_pool(&[
        "not-an-entry-path",
        "res/raw/payload.bin",
        "res/ab.bin",
        "../outside/secret.txt",
        "res/raw/evil_link.bin",
    ]);
    let type_pool = encode_utf16_string_pool(&["string", "raw"]);
    let key_pool = encode_utf16_string_pool(&[
        "plain",
        "payload",
        "short_raw",
        "traversal_raw",
        "alias_raw",
        "symlink_raw",
    ]);

    let build_type_chunk = |type_id: u8, entries: &[(u32, u8, u32)]| -> Vec<u8> {
        let mut config_bytes = vec![0u8; 48];
        config_bytes[..4].copy_from_slice(&48u32.to_le_bytes());
        let type_hdr_size = (20 + config_bytes.len()) as u16;
        let entries_start = u32::from(type_hdr_size) + (entries.len() as u32) * 4;
        let type_total = entries_start + (entries.len() as u32) * 16;
        let mut chunk = Vec::with_capacity(type_total as usize);
        push_chunk_hdr(&mut chunk, RES_TABLE_TYPE_TYPE, type_hdr_size, type_total);
        chunk.push(type_id);
        chunk.push(0); // flags
        chunk.extend_from_slice(&0u16.to_le_bytes());
        chunk.extend_from_slice(&(entries.len() as u32).to_le_bytes());
        chunk.extend_from_slice(&entries_start.to_le_bytes());
        chunk.extend_from_slice(&config_bytes);
        for i in 0..entries.len() {
            chunk.extend_from_slice(&((i as u32) * 16).to_le_bytes());
        }
        for &(key_idx, data_type, data) in entries {
            chunk.extend_from_slice(&8u16.to_le_bytes()); // entry.size
            chunk.extend_from_slice(&0u16.to_le_bytes()); // entry.flags
            chunk.extend_from_slice(&key_idx.to_le_bytes());
            chunk.extend_from_slice(&8u16.to_le_bytes()); // Res_value.size
            chunk.push(0);
            chunk.push(data_type);
            chunk.extend_from_slice(&data.to_le_bytes());
        }
        chunk
    };

    let type1 = build_type_chunk(1, &[(0, TYPE_STRING, 0)]);
    let type2 = build_type_chunk(
        2,
        &[
            (1, TYPE_STRING, 1),
            (2, TYPE_STRING, 2),
            (3, TYPE_STRING, 3),
            (4, TYPE_REFERENCE, 0x7f02_0000),
            (5, TYPE_STRING, 4),
        ],
    );

    let pkg_hdr: u16 = 288;
    let type_strings_off = u32::from(pkg_hdr);
    let key_strings_off = type_strings_off + type_pool.len() as u32;
    let pkg_total =
        key_strings_off + key_pool.len() as u32 + type1.len() as u32 + type2.len() as u32;
    let mut pkg_chunk = Vec::with_capacity(pkg_total as usize);
    push_chunk_hdr(&mut pkg_chunk, RES_TABLE_PACKAGE_TYPE, pkg_hdr, pkg_total);
    pkg_chunk.extend_from_slice(&0x7fu32.to_le_bytes());
    let mut name_units = [0u16; 128];
    for (dst, u) in name_units.iter_mut().zip(package.encode_utf16()) {
        *dst = u;
    }
    for u in name_units {
        pkg_chunk.extend_from_slice(&u.to_le_bytes());
    }
    pkg_chunk.extend_from_slice(&type_strings_off.to_le_bytes());
    pkg_chunk.extend_from_slice(&2u32.to_le_bytes());
    pkg_chunk.extend_from_slice(&key_strings_off.to_le_bytes());
    pkg_chunk.extend_from_slice(&6u32.to_le_bytes());
    pkg_chunk.extend_from_slice(&0u32.to_le_bytes());
    pkg_chunk.extend_from_slice(&type_pool);
    pkg_chunk.extend_from_slice(&key_pool);
    pkg_chunk.extend_from_slice(&type1);
    pkg_chunk.extend_from_slice(&type2);

    let table_total = (12 + global_pool.len() + pkg_chunk.len()) as u32;
    let mut table = Vec::with_capacity(table_total as usize);
    push_chunk_hdr(&mut table, RES_TABLE_TYPE, 12, table_total);
    table.extend_from_slice(&1u32.to_le_bytes());
    table.extend_from_slice(&global_pool);
    table.extend_from_slice(&pkg_chunk);
    table
}

#[derive(Clone, Debug)]
struct ApkEntriesSnapshot {
    entries: Vec<String>,
    manifest: Option<Vec<u8>>,
    manifest_leading_slash: Option<Vec<u8>>,
    payload: Option<Vec<u8>>,
    short_entry: Option<Vec<u8>>,
    asset_cfg: Option<Vec<u8>>,
    bad_reads: Vec<(&'static str, Option<Vec<u8>>)>,
    too_long_path: Option<Vec<u8>>,
    raw_payload: Option<Vec<u8>>,
    raw_short: Option<Vec<u8>>,
    raw_alias: Option<Vec<u8>>,
    raw_plain_string: Option<Vec<u8>>,
    raw_traversal: Option<Vec<u8>>,
    raw_symlink: Option<Vec<u8>>,
    raw_missing: Option<Vec<u8>>,
}

struct ApkEntriesProbeService {
    snapshots: Mutex<Vec<ApkEntriesSnapshot>>,
}

impl EvalService for ApkEntriesProbeService {
    fn eval_method(
        &self,
        _program: &Program<'_>,
        _lift: &(dyn Fn(MethodId, &mut Fuel) -> Option<dexrs_ir::MethodIr> + Sync),
        apk_ctx: Option<&dyn EvalApkContext>,
        _req: &EvalRequest,
    ) -> EvalResponse {
        let ctx = apk_ctx.expect("ServerApkContext must be provided");
        let bad_paths: &[&'static str] = &[
            "",
            "/",
            "//AndroidManifest.xml",
            "../outside/secret.txt",
            "res/../AndroidManifest.xml",
            "./AndroidManifest.xml",
            "res//ab.bin",
            "res\\ab.bin",
            "res/\0ab.bin",
            "res/\nab.bin",
            "C:secret",
            "res/raw/evil_link.bin",
            "link_dir/secret.txt",
            "does/not/exist.bin",
        ];
        let bad_reads = bad_paths
            .iter()
            .map(|&p| (p, ctx.read_apk_entry(p)))
            .collect();
        let overlong = "a".repeat(1025);
        self.snapshots.lock().unwrap().push(ApkEntriesSnapshot {
            entries: ctx.list_apk_entries(),
            manifest: ctx.read_apk_entry("AndroidManifest.xml"),
            manifest_leading_slash: ctx.read_apk_entry("/AndroidManifest.xml"),
            payload: ctx.read_apk_entry("res/raw/payload.bin"),
            short_entry: ctx.read_apk_entry("res/ab.bin"),
            asset_cfg: ctx.read_apk_entry("assets/cfg.bin"),
            bad_reads,
            too_long_path: ctx.read_apk_entry(&overlong),
            raw_payload: ctx.raw_resource(0x7f02_0000),
            raw_short: ctx.raw_resource(0x7f02_0001),
            raw_alias: ctx.raw_resource(0x7f02_0003),
            raw_plain_string: ctx.raw_resource(0x7f01_0000),
            raw_traversal: ctx.raw_resource(0x7f02_0002),
            raw_symlink: ctx.raw_resource(0x7f02_0004),
            raw_missing: ctx.raw_resource(0x7f09_9999),
        });
        EvalResponse {
            status: EvalStatus::Void,
            value: None,
            threw_class: None,
            threw_message: None,
            stack_trace: Vec::new(),
            refusal: None,
            trace: Vec::new(),
            mutated_statics: Vec::new(),
            fuel_used: 1,
        }
    }
}

struct ApkEntriesProbeFactory(Arc<ApkEntriesProbeService>);

impl HookFactory for ApkEntriesProbeFactory {
    fn create(
        &self,
        _plugins: &[String],
        _plugin_options: &[(String, String)],
    ) -> Result<(PluginOptions, Box<dyn HookSession>), String> {
        Ok((PluginOptions::new(), Box::new(NoopHookSession)))
    }

    fn eval_service(&self) -> Option<&dyn EvalService> {
        Some(&*self.0)
    }
}

#[test]
fn server_apk_context_read_apk_entry_list_apk_entries_and_raw_resource_zip_and_unpacked() {
    let tmp = TempDir::new("w13b-apk-entries");
    let dex_bytes = fs::read(fixture("java-invoke.dex")).unwrap();
    let manifest_bytes = build_manifest_axml("com.example.w13b", 13);
    let arsc_bytes = build_wave13_arsc("com.example.w13b");
    let payload_bytes = b"RAW-PAYLOAD-BYTES-\xde\xad\xbe\xef";
    let short_bytes = b"AAPT2-SHORT-RAW";
    let asset_cfg_bytes = b"cfg=1";

    // 1. ZIP APK
    let apk_bytes = build_stored_zip(&[
        ("classes.dex", &dex_bytes),
        ("AndroidManifest.xml", &manifest_bytes),
        ("resources.arsc", &arsc_bytes),
        ("res/raw/payload.bin", payload_bytes),
        ("res/ab.bin", short_bytes),
        ("assets/cfg.bin", asset_cfg_bytes),
        ("res/raw/", b""), // directory entry must be excluded from list_apk_entries
    ]);
    let apk_path = tmp.0.join("w13b.apk");
    fs::write(&apk_path, &apk_bytes).unwrap();

    // 2. Unpacked directory (with symlinks on unix)
    let outside = tmp.0.join("outside");
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("secret.txt"), b"OUTSIDE-SECRET").unwrap();

    let unpacked = tmp.0.join("unpacked_w13b");
    fs::create_dir_all(unpacked.join("res").join("raw")).unwrap();
    fs::create_dir_all(unpacked.join("assets")).unwrap();
    fs::write(unpacked.join("classes.dex"), &dex_bytes).unwrap();
    fs::write(unpacked.join("AndroidManifest.xml"), &manifest_bytes).unwrap();
    fs::write(unpacked.join("resources.arsc"), &arsc_bytes).unwrap();
    fs::write(
        unpacked.join("res").join("raw").join("payload.bin"),
        payload_bytes,
    )
    .unwrap();
    fs::write(unpacked.join("res").join("ab.bin"), short_bytes).unwrap();
    fs::write(unpacked.join("assets").join("cfg.bin"), asset_cfg_bytes).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        symlink(
            outside.join("secret.txt"),
            unpacked.join("res").join("raw").join("evil_link.bin"),
        )
        .unwrap();
        symlink(&outside, unpacked.join("link_dir")).unwrap();
    }

    let probe = Arc::new(ApkEntriesProbeService {
        snapshots: Mutex::new(Vec::new()),
    });
    let mgr = ProjectManager::new(
        DiskCache::new(tmp.0.join("cache")),
        Arc::new(ApkEntriesProbeFactory(Arc::clone(&probe))),
    )
    .unwrap();
    let cancel = AtomicBool::new(false);

    for (tag, path) in [("zip", &apk_path), ("unpacked", &unpacked)] {
        let mut spec = ProjectSpec::new(path);
        spec.project_file = Some(tmp.0.join(format!("{tag}.dexrs-project.json")));
        let summary = mgr.open_project(spec).unwrap();
        let (_, _, _, full_desc) = find_sample_methods(&mgr, &summary.id);
        mgr.eval_method(
            &summary.id,
            EvalMethodParams {
                target: EvalMethodTarget::FullDescriptor(full_desc),
                ..EvalMethodParams::default()
            },
            &cancel,
        )
        .unwrap();
    }

    let expected_entries = vec![
        "AndroidManifest.xml".to_owned(),
        "assets/cfg.bin".to_owned(),
        "classes.dex".to_owned(),
        "res/ab.bin".to_owned(),
        "res/raw/payload.bin".to_owned(),
        "resources.arsc".to_owned(),
    ];

    let snaps = probe.snapshots.lock().unwrap();
    assert_eq!(snaps.len(), 2);
    for (idx, snap) in snaps.iter().enumerate() {
        let mode = if idx == 0 { "zip" } else { "unpacked" };
        assert_eq!(snap.entries, expected_entries, "list_apk_entries ({mode})");
        assert_eq!(
            snap.manifest.as_deref(),
            Some(manifest_bytes.as_slice()),
            "manifest ({mode})"
        );
        assert_eq!(
            snap.manifest_leading_slash.as_deref(),
            Some(manifest_bytes.as_slice()),
            "leading slash ({mode})"
        );
        assert_eq!(
            snap.payload.as_deref(),
            Some(payload_bytes.as_slice()),
            "payload ({mode})"
        );
        assert_eq!(
            snap.short_entry.as_deref(),
            Some(short_bytes.as_slice()),
            "short entry ({mode})"
        );
        assert_eq!(
            snap.asset_cfg.as_deref(),
            Some(asset_cfg_bytes.as_slice()),
            "asset ({mode})"
        );
        for &(bad_path, ref res) in &snap.bad_reads {
            assert_eq!(
                res, &None,
                "bad path `{bad_path}` must be rejected ({mode})"
            );
        }
        assert_eq!(snap.too_long_path, None, "overlong path ({mode})");
        assert_eq!(
            snap.raw_payload.as_deref(),
            Some(payload_bytes.as_slice()),
            "raw_resource payload ({mode})"
        );
        assert_eq!(
            snap.raw_short.as_deref(),
            Some(short_bytes.as_slice()),
            "raw_resource shortened ({mode})"
        );
        assert_eq!(
            snap.raw_alias.as_deref(),
            Some(payload_bytes.as_slice()),
            "raw_resource reference alias ({mode})"
        );
        assert_eq!(snap.raw_plain_string, None, "plain string res ({mode})");
        assert_eq!(snap.raw_traversal, None, "traversal res ({mode})");
        assert_eq!(snap.raw_symlink, None, "symlink res ({mode})");
        assert_eq!(snap.raw_missing, None, "missing res ({mode})");
    }
}

#[test]
fn mcp_and_lsp_eval_serializes_captured_artifacts() {
    let tmp = TempDir::new("w13b-artifacts-mcp-lsp");
    let dex_copy = tmp.0.join("invoke.dex");
    fs::copy(fixture("java-invoke.dex"), &dex_copy).unwrap();

    let dex_payload: Vec<u8> = b"dex\n035\0\x11\x22\x33\x44\x55\x66\x77\x88\x99\xaa".to_vec();
    let jar_payload: Vec<u8> = b"PK\x03\x04stage2-jar".to_vec();
    let small_vfs_payload: Vec<u8> = b"dropped-config".to_vec();
    let large_vfs_payload: Vec<u8> =
        vec![0xABu8; dexrs_server::eval_json::MAX_INLINE_ARTIFACT_B64_BYTES + 17];

    let report_with_artifacts = EvalReport {
        response: EvalResponse {
            status: EvalStatus::Returned,
            value: Some(WireValue::string("unpacked")),
            threw_class: None,
            threw_message: None,
            stack_trace: Vec::new(),
            refusal: None,
            trace: Vec::new(),
            mutated_statics: Vec::new(),
            fuel_used: 123,
        },
        missing_env: Vec::new(),
        artifacts: vec![
            EvalArtifact {
                kind: EvalArtifactKind::DynamicDex,
                path: "in-memory-dex-0.dex".into(),
                bytes: dex_payload.clone(),
            },
            EvalArtifact {
                kind: EvalArtifactKind::DynamicJar,
                path: "/data/data/com.app/files/stage2.jar".into(),
                bytes: jar_payload.clone(),
            },
            EvalArtifact {
                kind: EvalArtifactKind::VfsFile,
                path: "/data/data/com.app/files/cfg.txt".into(),
                bytes: small_vfs_payload.clone(),
            },
            EvalArtifact {
                kind: EvalArtifactKind::VfsFile,
                path: "/data/data/com.app/files/huge_dump.bin".into(),
                bytes: large_vfs_payload.clone(),
            },
        ],
        events: Vec::new(),
    };
    let report_empty = EvalReport::from(EvalResponse {
        status: EvalStatus::Void,
        value: None,
        threw_class: None,
        threw_message: None,
        stack_trace: Vec::new(),
        refusal: None,
        trace: Vec::new(),
        mutated_statics: Vec::new(),
        fuel_used: 7,
    });

    let fake_eval = Arc::new(FakeEvalService::with_reports(vec![
        report_with_artifacts.clone(),
        report_empty.clone(),
        report_with_artifacts,
        report_empty,
    ]));

    let mgr = Arc::new(
        ProjectManager::new(
            DiskCache::new(tmp.0.join("cache")),
            Arc::new(FakeHookFactory {
                eval: Arc::clone(&fake_eval),
            }),
        )
        .unwrap(),
    );
    let mut spec = ProjectSpec::new(&dex_copy);
    spec.project_file = Some(tmp.0.join("invoke.dexrs-project.json"));
    let summary = mgr.open_project(spec).unwrap();
    let (_, _, _, full_desc) = find_sample_methods(&mgr, &summary.id);

    let assert_artifacts = |payload: &JsonValue, label: &str| {
        assert!(
            payload.get("captured_artifacts_truncated").is_none(),
            "{label}: unexpected truncation flag"
        );
        let items = payload
            .get("captured_artifacts")
            .unwrap_or_else(|| panic!("{label}: missing captured_artifacts in {payload}"))
            .items();
        assert_eq!(items.len(), 4, "{label}");

        // 0: DynamicDex
        assert_eq!(
            items[0]
                .get("kind")
                .and_then(JsonValue::as_string)
                .as_deref(),
            Some("dynamic_dex"),
            "{label}"
        );
        assert_eq!(
            items[0]
                .get("path")
                .and_then(JsonValue::as_string)
                .as_deref(),
            Some("in-memory-dex-0.dex"),
            "{label}"
        );
        assert_eq!(
            items[0].get("size").and_then(JsonValue::as_u64),
            Some(dex_payload.len() as u64),
            "{label}"
        );
        assert_eq!(
            items[0]
                .get("head_hex")
                .and_then(JsonValue::as_string)
                .as_deref(),
            Some("6465780a303335001122334455667788"),
            "{label}"
        );
        let b64_0 = items[0]
            .get("base64")
            .and_then(JsonValue::as_string)
            .unwrap();
        assert_eq!(
            dexrs_server::eval_json::decode_base64(&b64_0, 1024).unwrap(),
            dex_payload,
            "{label}"
        );
        assert!(items[0].get("base64_truncated").is_none(), "{label}");

        // 1: DynamicJar
        assert_eq!(
            items[1]
                .get("kind")
                .and_then(JsonValue::as_string)
                .as_deref(),
            Some("dynamic_jar"),
            "{label}"
        );
        assert_eq!(
            items[1].get("size").and_then(JsonValue::as_u64),
            Some(jar_payload.len() as u64),
            "{label}"
        );
        assert!(
            items[1]
                .get("head_hex")
                .and_then(JsonValue::as_string)
                .unwrap()
                .starts_with("504b0304"),
            "{label}"
        );
        let b64_1 = items[1]
            .get("base64")
            .and_then(JsonValue::as_string)
            .unwrap();
        assert_eq!(
            dexrs_server::eval_json::decode_base64(&b64_1, 1024).unwrap(),
            jar_payload,
            "{label}"
        );

        // 2: small VfsFile
        assert_eq!(
            items[2]
                .get("kind")
                .and_then(JsonValue::as_string)
                .as_deref(),
            Some("vfs_file"),
            "{label}"
        );
        let b64_2 = items[2]
            .get("base64")
            .and_then(JsonValue::as_string)
            .unwrap();
        assert_eq!(
            dexrs_server::eval_json::decode_base64(&b64_2, 1024).unwrap(),
            small_vfs_payload,
            "{label}"
        );
        assert!(items[2].get("base64_truncated").is_none(), "{label}");

        // 3: large VfsFile (> 256 KiB -> base64 omitted, base64_truncated: true)
        assert_eq!(
            items[3]
                .get("kind")
                .and_then(JsonValue::as_string)
                .as_deref(),
            Some("vfs_file"),
            "{label}"
        );
        assert_eq!(
            items[3].get("size").and_then(JsonValue::as_u64),
            Some(large_vfs_payload.len() as u64),
            "{label}"
        );
        assert_eq!(
            items[3]
                .get("head_hex")
                .and_then(JsonValue::as_string)
                .as_deref(),
            Some("abababababababababababababababab"),
            "{label}"
        );
        assert!(items[3].get("base64").is_none(), "{label}");
        assert_eq!(
            items[3]
                .get("base64_truncated")
                .and_then(JsonValue::as_bool),
            Some(true),
            "{label}"
        );
    };

    // 1. MCP `eval_method`
    let init = mcp_req(
        1,
        "initialize",
        Some(JsonValue::object([
            ("protocolVersion", JsonValue::str("2025-03-26")),
            (
                "capabilities",
                JsonValue::object(Vec::<(&str, JsonValue)>::new()),
            ),
            (
                "clientInfo",
                JsonValue::object([
                    ("name", JsonValue::str("test")),
                    ("version", JsonValue::str("1")),
                ]),
            ),
        ])),
    );
    let initialized = JsonValue::object([
        ("jsonrpc", JsonValue::str("2.0")),
        ("method", JsonValue::str("notifications/initialized")),
    ])
    .to_json();
    let mcp_call_1 = mcp_req(
        2,
        "tools/call",
        Some(JsonValue::object([
            ("name", JsonValue::str("eval_method")),
            (
                "arguments",
                JsonValue::object([("method", JsonValue::str(&full_desc))]),
            ),
        ])),
    );
    let mcp_call_2 = mcp_req(
        3,
        "tools/call",
        Some(JsonValue::object([
            ("name", JsonValue::str("eval_method")),
            (
                "arguments",
                JsonValue::object([("method", JsonValue::str(&full_desc))]),
            ),
        ])),
    );

    let r1 = run_mcp_lines(
        Arc::clone(&mgr),
        &[init.clone(), initialized.clone(), mcp_call_1],
    );
    let r2 = run_mcp_lines(Arc::clone(&mgr), &[init, initialized, mcp_call_2]);
    let (err1, mcp_p1) = parse_mcp_tool_json(by_id(&r1, 2));
    assert!(!err1, "{mcp_p1}");
    assert_artifacts(&mcp_p1, "MCP");
    let (err2, mcp_p2) = parse_mcp_tool_json(by_id(&r2, 3));
    assert!(!err2, "{mcp_p2}");
    assert!(mcp_p2.get("captured_artifacts").is_none());

    // 2. LSP `dexrs/eval`
    let (srv_r, mut cli_w) = MemPipe::pair();
    let (cli_r, srv_w) = MemPipe::pair();
    let mgr_bg = Arc::clone(&mgr);
    let srv_handle = thread::spawn(move || {
        serve_lsp_stream(mgr_bg, LspOptions::default(), srv_r, srv_w).unwrap();
    });
    let mut reader = BufReader::new(cli_r);
    send_lsp_req(
        &mut cli_w,
        1,
        "initialize",
        Some(JsonValue::object([(
            "capabilities",
            JsonValue::object(Vec::<(&str, JsonValue)>::new()),
        )])),
    );
    let _ = recv_lsp_response(&mut reader, 1);
    send_lsp_notif(&mut cli_w, "initialized", None);

    send_lsp_req(
        &mut cli_w,
        2,
        "dexrs/eval",
        Some(JsonValue::object([("method", JsonValue::str(&full_desc))])),
    );
    let RpcResponse::Ok { result: lsp_p1, .. } = recv_lsp_response(&mut reader, 2) else {
        panic!("expected LSP Ok for id=2");
    };
    assert_artifacts(&lsp_p1, "LSP");

    send_lsp_req(
        &mut cli_w,
        3,
        "dexrs/eval",
        Some(JsonValue::object([("method", JsonValue::str(&full_desc))])),
    );
    let RpcResponse::Ok { result: lsp_p2, .. } = recv_lsp_response(&mut reader, 3) else {
        panic!("expected LSP Ok for id=3");
    };
    assert!(lsp_p2.get("captured_artifacts").is_none());

    send_lsp_req(&mut cli_w, 99, "shutdown", None);
    let _ = recv_lsp_response(&mut reader, 99);
    send_lsp_notif(&mut cli_w, "exit", None);
    drop(cli_w);
    srv_handle.join().unwrap();
}

// ---------------------------------------------------------------------------
// 13. Wave 13 blind-audit fixes: `apk_entry_size` (zero decompression / zero
//     file reading + 16 MiB cap) and cumulative 2 MiB inline Base64 budget
// ---------------------------------------------------------------------------

/// Builds a ZIP archive whose entries can specify custom compression method and header
/// `uncompressed_size` (allowing tests to prove `apk_entry_size` never decompresses payloads).
fn build_custom_zip(entries: &[(&str, &[u8], u16, Option<u32>)]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for &(name, data, method, uncompressed_override) in entries {
        let offset = out.len() as u32;
        let crc = crc32_ieee(data);
        let compressed = data.len() as u32;
        let uncompressed = uncompressed_override.unwrap_or(compressed);
        let name_bytes = name.as_bytes();
        let name_len = name_bytes.len() as u16;

        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&method.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&compressed.to_le_bytes());
        out.extend_from_slice(&uncompressed.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(data);

        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&method.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&compressed.to_le_bytes());
        central.extend_from_slice(&uncompressed.to_le_bytes());
        central.extend_from_slice(&name_len.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name_bytes);
    }
    let cd_offset = out.len() as u32;
    let cd_size = central.len() as u32;
    let count = entries.len() as u16;
    out.extend_from_slice(&central);

    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

#[test]
fn server_apk_context_apk_entry_size_returns_exact_size_without_decompressing_or_reading() {
    #[derive(Clone, Debug)]
    struct SizeSnapshot {
        small_size: Option<u64>,
        small_leading_slash_size: Option<u64>,
        huge_uncompressed_size: Option<u64>,
        huge_read_capped: Option<Vec<u8>>,
        dir_size: Option<u64>,
        traversal_size: Option<u64>,
        symlink_size: Option<u64>,
        missing_size: Option<u64>,
    }

    struct SizeProbeService {
        snaps: Mutex<Vec<SizeSnapshot>>,
    }

    impl EvalService for SizeProbeService {
        fn eval_method(
            &self,
            _program: &Program<'_>,
            _lift: &(dyn Fn(MethodId, &mut Fuel) -> Option<dexrs_ir::MethodIr> + Sync),
            apk_ctx: Option<&dyn EvalApkContext>,
            _req: &EvalRequest,
        ) -> EvalResponse {
            let ctx = apk_ctx.expect("ServerApkContext must be provided");
            self.snaps.lock().unwrap().push(SizeSnapshot {
                small_size: ctx.apk_entry_size("assets/small.bin"),
                small_leading_slash_size: ctx.apk_entry_size("/assets/small.bin"),
                huge_uncompressed_size: ctx.apk_entry_size("assets/huge_uncompressed.bin"),
                huge_read_capped: ctx.read_apk_entry("assets/huge_uncompressed.bin"),
                dir_size: ctx.apk_entry_size("assets/"),
                traversal_size: ctx.apk_entry_size("../outside/secret.txt"),
                symlink_size: ctx.apk_entry_size("assets/evil_link.bin"),
                missing_size: ctx.apk_entry_size("assets/does_not_exist.bin"),
            });
            EvalResponse {
                status: EvalStatus::Void,
                value: None,
                threw_class: None,
                threw_message: None,
                stack_trace: Vec::new(),
                refusal: None,
                trace: Vec::new(),
                mutated_statics: Vec::new(),
                fuel_used: 1,
            }
        }
    }

    struct SizeProbeFactory(Arc<SizeProbeService>);

    impl HookFactory for SizeProbeFactory {
        fn create(
            &self,
            _plugins: &[String],
            _plugin_options: &[(String, String)],
        ) -> Result<(PluginOptions, Box<dyn HookSession>), String> {
            Ok((PluginOptions::new(), Box::new(NoopHookSession)))
        }

        fn eval_service(&self) -> Option<&dyn EvalService> {
            Some(&*self.0)
        }
    }

    let tmp = TempDir::new("w13-apk-entry-size");
    let dex_bytes = fs::read(fixture("java-invoke.dex")).unwrap();
    let small_payload = b"hello-entry-size-12345";
    // 50 MiB declared uncompressed size with unsupported compression method 99 and 4-byte dummy
    // payload: proves `apk_entry_size` reads central-directory metadata with ZERO decompression,
    // while `read_apk_entry` enforces the 16 MiB cap (and refuses to read/decompress it).
    let declared_huge_size: u32 = 50 * 1024 * 1024;
    let apk_bytes = build_custom_zip(&[
        ("classes.dex", &dex_bytes, 0, None),
        ("assets/small.bin", small_payload, 0, None),
        (
            "assets/huge_uncompressed.bin",
            b"xxxx",
            99,
            Some(declared_huge_size),
        ),
        ("assets/", b"", 0, None),
    ]);
    let apk_path = tmp.0.join("sizes.apk");
    fs::write(&apk_path, &apk_bytes).unwrap();

    // Also test unpacked APK directory (metadata-only `len()`, rejecting symlinks).
    let outside = tmp.0.join("outside");
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("secret.txt"), b"SECRET").unwrap();

    let unpacked = tmp.0.join("unpacked_sizes");
    fs::create_dir_all(unpacked.join("assets")).unwrap();
    fs::write(unpacked.join("classes.dex"), &dex_bytes).unwrap();
    fs::write(unpacked.join("assets").join("small.bin"), small_payload).unwrap();
    // Create a 17 MiB sparse file (> 16 MiB `MAX_APK_ENTRY_BYTES` cap): `apk_entry_size` returns
    // `Some(17 MiB)` via `symlink_metadata().len()` without reading the file, while
    // `read_apk_entry` rejects it due to the 16 MiB cap!
    let unpacked_huge_len: u64 = 17 * 1024 * 1024;
    let huge_file =
        fs::File::create(unpacked.join("assets").join("huge_uncompressed.bin")).unwrap();
    huge_file.set_len(unpacked_huge_len).unwrap();
    drop(huge_file);
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        symlink(
            outside.join("secret.txt"),
            unpacked.join("assets").join("evil_link.bin"),
        )
        .unwrap();
    }

    let probe = Arc::new(SizeProbeService {
        snaps: Mutex::new(Vec::new()),
    });
    let mgr = ProjectManager::new(
        DiskCache::new(tmp.0.join("cache")),
        Arc::new(SizeProbeFactory(Arc::clone(&probe))),
    )
    .unwrap();
    let cancel = AtomicBool::new(false);

    for (tag, path) in [("zip", &apk_path), ("unpacked", &unpacked)] {
        let mut spec = ProjectSpec::new(path);
        spec.project_file = Some(tmp.0.join(format!("{tag}.dexrs-project.json")));
        let summary = mgr.open_project(spec).unwrap();
        let (_, _, _, full_desc) = find_sample_methods(&mgr, &summary.id);
        mgr.eval_method(
            &summary.id,
            EvalMethodParams {
                target: EvalMethodTarget::FullDescriptor(full_desc),
                ..EvalMethodParams::default()
            },
            &cancel,
        )
        .unwrap();
    }

    let snaps = probe.snaps.lock().unwrap();
    assert_eq!(snaps.len(), 2);

    // ZIP APK checks
    assert_eq!(snaps[0].small_size, Some(small_payload.len() as u64));
    assert_eq!(
        snaps[0].small_leading_slash_size,
        Some(small_payload.len() as u64)
    );
    assert_eq!(
        snaps[0].huge_uncompressed_size,
        Some(u64::from(declared_huge_size))
    );
    assert_eq!(snaps[0].huge_read_capped, None);
    assert_eq!(snaps[0].dir_size, None);
    assert_eq!(snaps[0].traversal_size, None);
    assert_eq!(snaps[0].symlink_size, None);
    assert_eq!(snaps[0].missing_size, None);

    // Unpacked APK directory checks
    assert_eq!(snaps[1].small_size, Some(small_payload.len() as u64));
    assert_eq!(
        snaps[1].small_leading_slash_size,
        Some(small_payload.len() as u64)
    );
    assert_eq!(snaps[1].huge_uncompressed_size, Some(unpacked_huge_len));
    assert_eq!(snaps[1].huge_read_capped, None);
    assert_eq!(snaps[1].dir_size, None);
    assert_eq!(snaps[1].traversal_size, None);
    assert_eq!(snaps[1].symlink_size, None);
    assert_eq!(snaps[1].missing_size, None);
}

#[test]
fn eval_report_and_mcp_enforce_cumulative_2mib_inline_base64_artifact_budget() {
    let tmp = TempDir::new("w13-cumulative-b64-budget");
    let dex_copy = tmp.0.join("invoke.dex");
    fs::copy(fixture("java-invoke.dex"), &dex_copy).unwrap();

    // 11 artifacts of 200 KiB each:
    // - Each is <= 256 KiB (`MAX_INLINE_ARTIFACT_B64_BYTES`)
    // - First 10 consume 2000 KiB <= 2048 KiB (`MAX_TOTAL_INLINE_ARTIFACT_B64_BYTES` = 2 MiB)
    // - 11th needs 200 KiB > 48 KiB remaining -> omits `base64`, sets `base64_truncated: true`!
    let chunk = vec![0x3Cu8; 200 * 1024];
    let artifacts: Vec<EvalArtifact> = (0..11)
        .map(|i| EvalArtifact {
            kind: EvalArtifactKind::VfsFile,
            path: format!("/data/user/0/app/files/chunk_{i:02}.bin").into(),
            bytes: chunk.clone(),
        })
        .collect();

    let report = EvalReport {
        response: EvalResponse {
            status: EvalStatus::Returned,
            value: Some(WireValue::Int(11)),
            threw_class: None,
            threw_message: None,
            stack_trace: Vec::new(),
            refusal: None,
            trace: Vec::new(),
            mutated_statics: Vec::new(),
            fuel_used: 42,
        },
        missing_env: Vec::new(),
        artifacts,
        events: Vec::new(),
    };

    // 1. Direct `eval_json::eval_report_to_json` check
    assert_eq!(
        dexrs_server::eval_json::MAX_TOTAL_INLINE_ARTIFACT_B64_BYTES,
        2 * 1024 * 1024
    );
    let direct_json = dexrs_server::eval_json::eval_report_to_json(&report);
    let assert_budget = |payload: &JsonValue, label: &str| {
        let items = payload.get("captured_artifacts").unwrap().items();
        assert_eq!(items.len(), 11, "{label}");
        for (idx, item) in items.iter().take(10).enumerate() {
            assert!(
                item.get("base64").and_then(JsonValue::as_string).is_some(),
                "{label}: artifact #{idx} must include inline base64"
            );
            assert!(
                item.get("base64_truncated").is_none(),
                "{label}: artifact #{idx} must not be truncated"
            );
        }
        assert!(
            items[10].get("base64").is_none(),
            "{label}: 11th 200 KiB artifact must omit base64 once 2 MiB budget is exhausted"
        );
        assert_eq!(
            items[10]
                .get("base64_truncated")
                .and_then(JsonValue::as_bool),
            Some(true),
            "{label}: 11th 200 KiB artifact must set base64_truncated: true"
        );
    };
    assert_budget(&direct_json, "eval_report_to_json");

    // 2. End-to-end through MCP `eval_method`
    let fake_eval = Arc::new(FakeEvalService::with_reports(vec![report]));
    let mgr = Arc::new(
        ProjectManager::new(
            DiskCache::new(tmp.0.join("cache")),
            Arc::new(FakeHookFactory { eval: fake_eval }),
        )
        .unwrap(),
    );
    let mut spec = ProjectSpec::new(&dex_copy);
    spec.project_file = Some(tmp.0.join("invoke.dexrs-project.json"));
    let summary = mgr.open_project(spec).unwrap();
    let (_, _, _, full_desc) = find_sample_methods(&mgr, &summary.id);

    let init = mcp_req(
        1,
        "initialize",
        Some(JsonValue::object([
            ("protocolVersion", JsonValue::str("2025-03-26")),
            (
                "capabilities",
                JsonValue::object(Vec::<(&str, JsonValue)>::new()),
            ),
            (
                "clientInfo",
                JsonValue::object([
                    ("name", JsonValue::str("test")),
                    ("version", JsonValue::str("1")),
                ]),
            ),
        ])),
    );
    let initialized = JsonValue::object([
        ("jsonrpc", JsonValue::str("2.0")),
        ("method", JsonValue::str("notifications/initialized")),
    ])
    .to_json();
    let call = mcp_req(
        2,
        "tools/call",
        Some(JsonValue::object([
            ("name", JsonValue::str("eval_method")),
            (
                "arguments",
                JsonValue::object([("method", JsonValue::str(&full_desc))]),
            ),
        ])),
    );
    let resps = run_mcp_lines(Arc::clone(&mgr), &[init, initialized, call]);
    let (is_err, mcp_payload) = parse_mcp_tool_json(by_id(&resps, 2));
    assert!(!is_err, "{mcp_payload}");
    assert_budget(&mcp_payload, "MCP");
}

// ---------------------------------------------------------------------------
// 14. Wave 15 Track #2: `captured_events`, `capture_calls`, `http_mocks`,
//     cumulative 1 MiB event body truncation, persistent eval sessions
//     (`eval_session_{open,call,close}` & `dexrs/evalSession{Open,Call,Close}`),
//     analyst-rename resolution, and remote security gating
// ---------------------------------------------------------------------------

#[test]
fn mcp_and_lsp_eval_capture_calls_http_mocks_and_captured_events_round_trip() {
    let tmp = TempDir::new("w15-events-and-mocks");
    let dex_copy = tmp.0.join("invoke.dex");
    fs::copy(fixture("java-invoke.dex"), &dex_copy).unwrap();

    // 17 events * 64 KiB = 1088 KiB > 1 MiB cumulative cap:
    // first 16 get inline `body_base64`, 17th omits `body_base64` and sets `body_base64_truncated: true`.
    let chunk_size = dexrs_server::eval_json::MAX_INLINE_EVENT_BODY_BYTES;
    assert_eq!(chunk_size, 64 * 1024);
    assert_eq!(
        dexrs_server::eval_json::MAX_TOTAL_INLINE_EVENT_BODY_BYTES,
        1024 * 1024
    );
    let mut events_17: Vec<EvalCapturedEvent> = (0..17)
        .map(|i| EvalCapturedEvent {
            kind: if i == 0 {
                EvalEventKind::HttpRequest
            } else {
                EvalEventKind::CallCapture
            },
            target: if i == 0 {
                "https://c2.example/beacon".into()
            } else {
                format!("Lpkg/Crypto;->step{i}([B)[B").into()
            },
            detail: format!("event-{i}").into(),
            body: Some(vec![(i as u8).wrapping_add(1); chunk_size]),
        })
        .collect();
    events_17.push(EvalCapturedEvent {
        kind: EvalEventKind::DnsLookup,
        target: "c2.example".into(),
        detail: "InetAddress.getByName".into(),
        body: None,
    });

    let report_with_events = EvalReport {
        response: EvalResponse {
            status: EvalStatus::Returned,
            value: Some(WireValue::string("tapped")),
            threw_class: None,
            threw_message: None,
            stack_trace: Vec::new(),
            refusal: None,
            trace: Vec::new(),
            mutated_statics: Vec::new(),
            fuel_used: 88,
        },
        missing_env: Vec::new(),
        artifacts: Vec::new(),
        events: events_17,
    };

    let fake_eval = Arc::new(FakeEvalService::with_reports(vec![
        report_with_events.clone(),
        report_with_events,
    ]));
    let mgr = Arc::new(
        ProjectManager::new(
            DiskCache::new(tmp.0.join("cache")),
            Arc::new(FakeHookFactory {
                eval: Arc::clone(&fake_eval),
            }),
        )
        .unwrap(),
    );
    let mut spec = ProjectSpec::new(&dex_copy);
    spec.project_file = Some(tmp.0.join("invoke.dexrs-project.json"));
    let summary = mgr.open_project(spec).unwrap();
    let (_, _, _, full_desc) = find_sample_methods(&mgr, &summary.id);

    let assert_events = |payload: &JsonValue, label: &str| {
        assert!(
            payload.get("captured_events_truncated").is_none(),
            "{label}"
        );
        let items = payload
            .get("captured_events")
            .unwrap_or_else(|| panic!("{label}: missing captured_events in {payload}"))
            .items();
        assert_eq!(items.len(), 18, "{label}");
        assert_eq!(
            items[0]
                .get("kind")
                .and_then(JsonValue::as_string)
                .as_deref(),
            Some("http_request"),
            "{label}"
        );
        assert_eq!(
            items[0].get("body_size").and_then(JsonValue::as_u64),
            Some(chunk_size as u64),
            "{label}"
        );
        assert_eq!(
            items[0]
                .get("body_head_hex")
                .and_then(JsonValue::as_string)
                .as_deref(),
            Some("01010101010101010101010101010101"),
            "{label}"
        );
        for (idx, item) in items.iter().take(16).enumerate() {
            assert!(
                item.get("body_base64")
                    .and_then(JsonValue::as_string)
                    .is_some(),
                "{label}: event #{idx} must inline body_base64"
            );
            assert!(
                item.get("body_base64_truncated").is_none(),
                "{label}: event #{idx} must not be truncated"
            );
        }
        assert!(
            items[16].get("body_base64").is_none(),
            "{label}: 17th 64 KiB event must omit body_base64 once 1 MiB budget is exhausted"
        );
        assert_eq!(
            items[16]
                .get("body_base64_truncated")
                .and_then(JsonValue::as_bool),
            Some(true),
            "{label}: 17th 64 KiB event must set body_base64_truncated: true"
        );
        // 18th event has no body
        assert_eq!(
            items[17]
                .get("kind")
                .and_then(JsonValue::as_string)
                .as_deref(),
            Some("dns_lookup"),
            "{label}"
        );
        assert!(items[17].get("body_size").is_none(), "{label}");
        assert!(items[17].get("body_base64").is_none(), "{label}");
    };

    // 1. MCP `eval_method` with capture_calls + http_mocks (plus invalid rejection)
    let init = mcp_req(
        1,
        "initialize",
        Some(JsonValue::object([
            ("protocolVersion", JsonValue::str("2025-03-26")),
            (
                "capabilities",
                JsonValue::object(Vec::<(&str, JsonValue)>::new()),
            ),
            (
                "clientInfo",
                JsonValue::object([
                    ("name", JsonValue::str("test")),
                    ("version", JsonValue::str("1")),
                ]),
            ),
        ])),
    );
    let initialized = JsonValue::object([
        ("jsonrpc", JsonValue::str("2.0")),
        ("method", JsonValue::str("notifications/initialized")),
    ])
    .to_json();
    let mcp_ok = mcp_req(
        2,
        "tools/call",
        Some(JsonValue::object([
            ("name", JsonValue::str("eval_method")),
            (
                "arguments",
                JsonValue::parse(&format!(
                    r#"{{
                        "method": "{full_desc}",
                        "capture_calls": ["Ljavax/crypto/Cipher;->doFinal", "Lpkg/\\u0412ox;->\\u0435ay"],
                        "http_mocks": [
                            {{"url_prefix": "https://c2.example/cfg", "status": 201, "body": "ok-cfg"}},
                            {{"url_prefix": "https://c2.example/bin", "body_base64": "AQID"}}
                        ]
                    }}"#
                ))
                .unwrap(),
            ),
        ])),
    );
    let mcp_bad_mock = mcp_req(
        3,
        "tools/call",
        Some(JsonValue::object([
            ("name", JsonValue::str("eval_method")),
            (
                "arguments",
                JsonValue::parse(&format!(
                    r#"{{"method":"{full_desc}","http_mocks":[{{"body":"a","body_base64":"YQ=="}}]}}"#
                ))
                .unwrap(),
            ),
        ])),
    );
    let mcp_resps = run_mcp_lines(Arc::clone(&mgr), &[init, initialized, mcp_ok, mcp_bad_mock]);
    let (is_err, mcp_p) = parse_mcp_tool_json(by_id(&mcp_resps, 2));
    assert!(!is_err, "{mcp_p}");
    assert_events(&mcp_p, "MCP");
    assert_eq!(
        by_id(&mcp_resps, 3)
            .get("error")
            .and_then(|e| e.get("code"))
            .and_then(JsonValue::as_i64),
        Some(-32602)
    );

    // 2. LSP `dexrs/eval` with camelCase `captureCalls` + `httpMocks`
    let (srv_r, mut cli_w) = MemPipe::pair();
    let (cli_r, srv_w) = MemPipe::pair();
    let mgr_bg = Arc::clone(&mgr);
    let srv_handle = thread::spawn(move || {
        serve_lsp_stream(mgr_bg, LspOptions::default(), srv_r, srv_w).unwrap();
    });
    let mut reader = BufReader::new(cli_r);
    send_lsp_req(
        &mut cli_w,
        1,
        "initialize",
        Some(JsonValue::object([(
            "capabilities",
            JsonValue::object(Vec::<(&str, JsonValue)>::new()),
        )])),
    );
    let _ = recv_lsp_response(&mut reader, 1);
    send_lsp_notif(&mut cli_w, "initialized", None);

    send_lsp_req(
        &mut cli_w,
        2,
        "dexrs/eval",
        Some(
            JsonValue::parse(&format!(
                r#"{{
                    "method": "{full_desc}",
                    "captureCalls": ["MessageDigest;->digest"],
                    "httpMocks": [
                        {{"urlPrefix": "https://api.example/", "status": 202, "bodyBase64": "AQIDBA=="}}
                    ]
                }}"#
            ))
            .unwrap(),
        ),
    );
    let RpcResponse::Ok { result: lsp_p, .. } = recv_lsp_response(&mut reader, 2) else {
        panic!("expected LSP Ok for dexrs/eval");
    };
    assert_events(&lsp_p, "LSP");

    // Conflicting camelCase vs snake_case rejected with -32602
    send_lsp_req(
        &mut cli_w,
        3,
        "dexrs/eval",
        Some(
            JsonValue::parse(&format!(
                r#"{{"method":"{full_desc}","captureCalls":["a"],"capture_calls":["b"]}}"#
            ))
            .unwrap(),
        ),
    );
    let RpcResponse::Err { error, .. } = recv_lsp_response(&mut reader, 3) else {
        panic!("expected -32602 for conflicting captureCalls/capture_calls");
    };
    assert_eq!(error.code, -32602);

    send_lsp_req(&mut cli_w, 99, "shutdown", None);
    let _ = recv_lsp_response(&mut reader, 99);
    send_lsp_notif(&mut cli_w, "exit", None);
    drop(cli_w);
    srv_handle.join().unwrap();

    // Verify both observed calls carried exact capture_calls and http_mocks!
    let calls = fake_eval.take_calls();
    assert_eq!(calls.len(), 2);
    assert_eq!(
        calls[0].capture_calls,
        vec![
            "Ljavax/crypto/Cipher;->doFinal".to_owned(),
            "Lpkg/\u{0412}ox;->\u{0435}ay".to_owned(),
        ]
    );
    assert_eq!(
        calls[0].http_mocks,
        vec![
            EvalHttpMock {
                url_prefix: "https://c2.example/cfg".into(),
                status: 201,
                body: b"ok-cfg".to_vec(),
            },
            EvalHttpMock {
                url_prefix: "https://c2.example/bin".into(),
                status: 200,
                body: vec![1, 2, 3],
            },
        ]
    );
    assert_eq!(
        calls[1].capture_calls,
        vec!["MessageDigest;->digest".to_owned()]
    );
    assert_eq!(
        calls[1].http_mocks,
        vec![EvalHttpMock {
            url_prefix: "https://api.example/".into(),
            status: 202,
            body: vec![1, 2, 3, 4],
        }]
    );
}

#[test]
fn mcp_and_lsp_eval_session_open_call_close_and_rename_resolution() {
    let tmp = TempDir::new("w15-sessions-rt");
    let dex_bytes = build_unicode_method_dex("Lpkg/Target;", "\u{0435}ay", 77);
    let manifest_bytes = build_manifest_axml("com.example.sessionapp", 15);
    let apk_bytes = build_stored_zip(&[
        ("classes.dex", &dex_bytes),
        ("AndroidManifest.xml", &manifest_bytes),
    ]);
    let apk_path = tmp.0.join("session.apk");
    fs::write(&apk_path, &apk_bytes).unwrap();

    let call_report_1 = EvalReport {
        response: EvalResponse {
            status: EvalStatus::Returned,
            value: Some(WireValue::Int(77)),
            threw_class: None,
            threw_message: None,
            stack_trace: Vec::new(),
            refusal: None,
            trace: Vec::new(),
            mutated_statics: Vec::new(),
            fuel_used: 111,
        },
        missing_env: Vec::new(),
        artifacts: vec![EvalArtifact {
            kind: EvalArtifactKind::DynamicDex,
            path: "stage2.dex".into(),
            bytes: b"dex\n035\0stage2".to_vec(),
        }],
        events: vec![EvalCapturedEvent {
            kind: EvalEventKind::HttpRequest,
            target: "https://c2.example/s1".into(),
            detail: "GET".into(),
            body: Some(b"hello-c2".to_vec()),
        }],
    };
    let call_report_2 = EvalReport {
        response: EvalResponse {
            status: EvalStatus::Returned,
            value: Some(WireValue::string("second-turn")),
            threw_class: None,
            threw_message: None,
            stack_trace: Vec::new(),
            refusal: None,
            trace: Vec::new(),
            mutated_statics: Vec::new(),
            fuel_used: 222,
        },
        missing_env: Vec::new(),
        artifacts: Vec::new(),
        events: vec![EvalCapturedEvent {
            kind: EvalEventKind::CallCapture,
            target: "Lpkg/Target;->\u{0435}ay()I".into(),
            detail: "ret=77".into(),
            body: None,
        }],
    };

    let fake_eval = Arc::new(FakeEvalService::with_reports(vec![
        call_report_1.clone(),
        call_report_2.clone(),
        call_report_1,
        call_report_2,
    ]));
    let mgr = Arc::new(
        ProjectManager::new(
            DiskCache::new(tmp.0.join("cache")),
            Arc::new(FakeHookFactory {
                eval: Arc::clone(&fake_eval),
            }),
        )
        .unwrap(),
    );
    let mut spec = ProjectSpec::new(&apk_path);
    spec.project_file = Some(tmp.0.join("session.dexrs-project.json"));
    let summary = mgr.open_project(spec).unwrap();

    // Rename class `Lpkg/Target;` -> `CryptoBox` and method `\u0435ay` -> `decryptKey`
    mgr.apply_rename(
        &summary.id,
        dexrs_server::RenameKind::Class,
        "Lpkg/Target;",
        "CryptoBox",
    )
    .unwrap();
    mgr.apply_rename(
        &summary.id,
        dexrs_server::RenameKind::Method,
        r"Lpkg/Target;->\u0435ay()I",
        "decryptKey",
    )
    .unwrap();

    // 1. Full MCP round-trip: eval_session_open -> eval_session_call (x2 with renames!) -> eval_session_close
    let init = mcp_req(
        1,
        "initialize",
        Some(JsonValue::object([
            ("protocolVersion", JsonValue::str("2025-03-26")),
            (
                "capabilities",
                JsonValue::object(Vec::<(&str, JsonValue)>::new()),
            ),
            (
                "clientInfo",
                JsonValue::object([
                    ("name", JsonValue::str("test")),
                    ("version", JsonValue::str("1")),
                ]),
            ),
        ])),
    );
    let initialized = JsonValue::object([
        ("jsonrpc", JsonValue::str("2.0")),
        ("method", JsonValue::str("notifications/initialized")),
    ])
    .to_json();

    let mcp_open = mcp_req(
        2,
        "tools/call",
        Some(JsonValue::object([
            ("name", JsonValue::str("eval_session_open")),
            (
                "arguments",
                JsonValue::parse(&format!(
                    r#"{{
                        "project": "{}",
                        "device": "pixel8pro",
                        "setup_calls": [{{"class": "pkg.CryptoBox", "name": "decryptKey"}}],
                        "capture_calls": ["Cipher;->doFinal"],
                        "http_mocks": [{{"url_prefix": "https://c2.example/", "status": 200, "body": "ok"}}]
                    }}"#,
                    summary.id.as_str()
                ))
                .unwrap(),
            ),
        ])),
    );
    let open_resps = run_mcp_lines(
        Arc::clone(&mgr),
        &[init.clone(), initialized.clone(), mcp_open],
    );
    let (err_open, open_payload) = parse_mcp_tool_json(by_id(&open_resps, 2));
    assert!(!err_open, "{open_payload}");
    assert_eq!(
        open_payload
            .get("project_id")
            .and_then(JsonValue::as_string)
            .as_deref(),
        Some(summary.id.as_str())
    );
    let mcp_session_id = open_payload
        .get("session_id")
        .and_then(JsonValue::as_string)
        .unwrap();
    assert_eq!(open_payload.get("setup_reports").unwrap().items().len(), 1);

    // Call #1 via renamed `class` + `name`
    let mcp_call_1 = mcp_req(
        3,
        "tools/call",
        Some(JsonValue::object([
            ("name", JsonValue::str("eval_session_call")),
            (
                "arguments",
                JsonValue::parse(&format!(
                    r#"{{
                        "session_id": "{mcp_session_id}",
                        "class": "pkg.CryptoBox",
                        "name": "decryptKey",
                        "args": [1],
                        "trace_limit": 256
                    }}"#
                ))
                .unwrap(),
            ),
        ])),
    );
    let c1_resps = run_mcp_lines(
        Arc::clone(&mgr),
        &[init.clone(), initialized.clone(), mcp_call_1],
    );
    let (err_c1, c1_payload) = parse_mcp_tool_json(by_id(&c1_resps, 3));
    assert!(!err_c1, "{c1_payload}");
    assert_eq!(
        c1_payload
            .get("session_id")
            .and_then(JsonValue::as_string)
            .as_deref(),
        Some(mcp_session_id.as_str())
    );
    assert_eq!(
        c1_payload
            .get("value")
            .unwrap()
            .get("value")
            .and_then(JsonValue::as_i64),
        Some(77)
    );
    assert_eq!(c1_payload.get("captured_events").unwrap().items().len(), 1);

    // Call #2 via renamed full `method` + per-call capture_calls & http_mocks
    let mcp_call_2 = mcp_req(
        4,
        "tools/call",
        Some(JsonValue::object([
            ("name", JsonValue::str("eval_session_call")),
            (
                "arguments",
                JsonValue::parse(&format!(
                    r#"{{
                        "session_id": "{mcp_session_id}",
                        "method": "Lpkg/CryptoBox;->decryptKey()I",
                        "capture_calls": ["Lpkg/Target;->\\u0435ay"],
                        "http_mocks": [{{"url_prefix": "https://c2.example/s2", "status": 204}}]
                    }}"#
                ))
                .unwrap(),
            ),
        ])),
    );
    let c2_resps = run_mcp_lines(
        Arc::clone(&mgr),
        &[init.clone(), initialized.clone(), mcp_call_2],
    );
    let (err_c2, c2_payload) = parse_mcp_tool_json(by_id(&c2_resps, 4));
    assert!(!err_c2, "{c2_payload}");
    assert_eq!(
        c2_payload
            .get("value")
            .unwrap()
            .get("value")
            .and_then(JsonValue::as_string)
            .as_deref(),
        Some("second-turn")
    );

    // Close MCP session
    let mcp_close = mcp_req(
        5,
        "tools/call",
        Some(JsonValue::object([
            ("name", JsonValue::str("eval_session_close")),
            (
                "arguments",
                JsonValue::object([("session_id", JsonValue::str(&mcp_session_id))]),
            ),
        ])),
    );
    let close_resps = run_mcp_lines(
        Arc::clone(&mgr),
        &[init.clone(), initialized.clone(), mcp_close],
    );
    let (err_close, close_payload) = parse_mcp_tool_json(by_id(&close_resps, 5));
    assert!(!err_close, "{close_payload}");
    assert_eq!(
        close_payload.get("closed").and_then(JsonValue::as_bool),
        Some(true)
    );
    assert_eq!(
        close_payload.get("total_calls").and_then(JsonValue::as_u64),
        Some(2)
    );
    // 5 (setup) + 111 + 222 = 338
    assert_eq!(
        close_payload.get("total_fuel").and_then(JsonValue::as_u64),
        Some(338)
    );
    assert_eq!(
        close_payload
            .get("captured_artifacts")
            .unwrap()
            .items()
            .len(),
        1
    );
    assert_eq!(
        close_payload.get("captured_events").unwrap().items().len(),
        2
    );

    // Calling after close fails cleanly (domain error, isError: true)
    let mcp_after_close = mcp_req(
        6,
        "tools/call",
        Some(JsonValue::object([
            ("name", JsonValue::str("eval_session_call")),
            (
                "arguments",
                JsonValue::object([
                    ("session_id", JsonValue::str(&mcp_session_id)),
                    ("method", JsonValue::str("Lpkg/CryptoBox;->decryptKey()I")),
                ]),
            ),
        ])),
    );
    let after_resps = run_mcp_lines(Arc::clone(&mgr), &[init, initialized, mcp_after_close]);
    let (err_after, _) = parse_mcp_tool_json(by_id(&after_resps, 6));
    assert!(err_after, "expected error when calling closed session");

    // 2. Full LSP round-trip: dexrs/evalSessionOpen -> dexrs/evalSessionCall (x2) -> dexrs/evalSessionClose
    let (srv_r, mut cli_w) = MemPipe::pair();
    let (cli_r, srv_w) = MemPipe::pair();
    let mgr_bg = Arc::clone(&mgr);
    let srv_handle = thread::spawn(move || {
        serve_lsp_stream(mgr_bg, LspOptions::default(), srv_r, srv_w).unwrap();
    });
    let mut reader = BufReader::new(cli_r);
    send_lsp_req(
        &mut cli_w,
        1,
        "initialize",
        Some(JsonValue::object([(
            "capabilities",
            JsonValue::object(Vec::<(&str, JsonValue)>::new()),
        )])),
    );
    let _ = recv_lsp_response(&mut reader, 1);
    send_lsp_notif(&mut cli_w, "initialized", None);

    send_lsp_req(
        &mut cli_w,
        2,
        "dexrs/evalSessionOpen",
        Some(
            JsonValue::parse(&format!(
                r#"{{
                    "projectId": "{}",
                    "minSdk": 28,
                    "silentLogging": false,
                    "setupCalls": [{{"method": "Lpkg/CryptoBox;->decryptKey()I"}}],
                    "captureCalls": ["Ljavax/crypto/Mac;->doFinal"],
                    "httpMocks": [{{"urlPrefix": "https://lsp.example/", "status": 200, "body": "lsp"}}]
                }}"#,
                summary.id.as_str()
            ))
            .unwrap(),
        ),
    );
    let RpcResponse::Ok {
        result: lsp_open, ..
    } = recv_lsp_response(&mut reader, 2)
    else {
        panic!("expected LSP Ok for dexrs/evalSessionOpen");
    };
    assert_eq!(
        lsp_open
            .get("projectId")
            .and_then(JsonValue::as_string)
            .as_deref(),
        Some(summary.id.as_str())
    );
    let lsp_session_id = lsp_open
        .get("session_id")
        .and_then(JsonValue::as_string)
        .unwrap();

    // LSP Call #1 via renamed class+name
    send_lsp_req(
        &mut cli_w,
        3,
        "dexrs/evalSessionCall",
        Some(
            JsonValue::parse(&format!(
                r#"{{
                    "sessionId": "{lsp_session_id}",
                    "class": "CryptoBox",
                    "name": "decryptKey",
                    "traceProgramOnly": true
                }}"#
            ))
            .unwrap(),
        ),
    );
    let RpcResponse::Ok { result: lsp_c1, .. } = recv_lsp_response(&mut reader, 3) else {
        panic!("expected LSP Ok for dexrs/evalSessionCall #1");
    };
    assert_eq!(
        lsp_c1
            .get("sessionId")
            .and_then(JsonValue::as_string)
            .as_deref(),
        Some(lsp_session_id.as_str())
    );
    assert_eq!(lsp_c1.get("captured_events").unwrap().items().len(), 1);

    // LSP Call #2 via renamed full descriptor + snake_case session_id
    send_lsp_req(
        &mut cli_w,
        4,
        "dexrs/evalSessionCall",
        Some(
            JsonValue::parse(&format!(
                r#"{{
                    "session_id": "{lsp_session_id}",
                    "method": "Lpkg/CryptoBox;->decryptKey()I"
                }}"#
            ))
            .unwrap(),
        ),
    );
    let RpcResponse::Ok { result: lsp_c2, .. } = recv_lsp_response(&mut reader, 4) else {
        panic!("expected LSP Ok for dexrs/evalSessionCall #2");
    };
    assert_eq!(
        lsp_c2
            .get("value")
            .unwrap()
            .get("value")
            .and_then(JsonValue::as_string)
            .as_deref(),
        Some("second-turn")
    );

    // LSP Close
    send_lsp_req(
        &mut cli_w,
        5,
        "dexrs/evalSessionClose",
        Some(JsonValue::object([(
            "sessionId",
            JsonValue::str(&lsp_session_id),
        )])),
    );
    let RpcResponse::Ok {
        result: lsp_close, ..
    } = recv_lsp_response(&mut reader, 5)
    else {
        panic!("expected LSP Ok for dexrs/evalSessionClose");
    };
    assert_eq!(
        lsp_close.get("closed").and_then(JsonValue::as_bool),
        Some(true)
    );
    assert_eq!(
        lsp_close.get("total_calls").and_then(JsonValue::as_u64),
        Some(2)
    );
    assert_eq!(
        lsp_close.get("total_fuel").and_then(JsonValue::as_u64),
        Some(338)
    );
    assert_eq!(
        lsp_close.get("captured_artifacts").unwrap().items().len(),
        1
    );
    assert_eq!(lsp_close.get("captured_events").unwrap().items().len(), 2);

    send_lsp_req(&mut cli_w, 99, "shutdown", None);
    let _ = recv_lsp_response(&mut reader, 99);
    send_lsp_notif(&mut cli_w, "exit", None);
    drop(cli_w);
    srv_handle.join().unwrap();

    // Verify FakeEvalService observations: compute lane, owned Arc<dyn EvalApkContext>, resolved renames!
    let opens = fake_eval.take_session_opens();
    assert_eq!(opens.len(), 2);
    assert_eq!(opens[0].session_id, mcp_session_id);
    assert_eq!(opens[1].session_id, lsp_session_id);
    for op in &opens {
        assert!(
            op.thread_name.starts_with("dexrs-comp-"),
            "eval_session_open must run on compute lane, got `{}`",
            op.thread_name
        );
        assert_eq!(op.package_name.as_deref(), Some("com.example.sessionapp"));
        assert_eq!(op.dex_sources_len, 1);
        assert_eq!(
            op.options.setup_calls[0].target,
            EvalMethodOverride::FullDescriptor("Lpkg/Target;->\u{0435}ay()I".to_owned())
        );
    }

    let scalls = fake_eval.take_session_calls();
    assert_eq!(scalls.len(), 4);
    assert_eq!(scalls[0].session_id, mcp_session_id);
    assert_eq!(scalls[1].session_id, mcp_session_id);
    assert_eq!(scalls[2].session_id, lsp_session_id);
    assert_eq!(scalls[3].session_id, lsp_session_id);
    for sc in &scalls {
        assert!(
            sc.thread_name.starts_with("dexrs-comp-"),
            "eval_session_call must run on compute lane, got `{}`",
            sc.thread_name
        );
        assert_eq!(
            sc.request.target,
            EvalMethodOverride::FullDescriptor("Lpkg/Target;->\u{0435}ay()I".to_owned()),
            "analyst-renamed target must resolve to canonical raw DEX descriptor"
        );
    }
    assert!(scalls[0].request.trace_calls);
    assert_eq!(scalls[0].request.options.trace_limit, Some(256));
    assert_eq!(
        scalls[1].request.options.capture_calls,
        vec!["Lpkg/Target;->\u{0435}ay".to_owned()]
    );
    assert_eq!(scalls[1].request.options.http_mocks.len(), 1);
    assert!(scalls[2].request.trace_calls);
    assert!(scalls[2].request.options.trace_program_only);

    let closes = fake_eval.take_session_closes();
    assert_eq!(closes, vec![mcp_session_id, lsp_session_id]);
}

#[test]
fn eval_session_remote_security_gates_reject_session_open_and_unlimited_trace() {
    let tmp = TempDir::new("w15-session-remote-sec");
    let dex_copy = tmp.0.join("invoke.dex");
    fs::copy(fixture("java-invoke.dex"), &dex_copy).unwrap();

    let fake_eval = Arc::new(FakeEvalService::new(vec![
        EvalResponse {
            status: EvalStatus::Returned,
            value: Some(WireValue::Int(1)),
            threw_class: None,
            threw_message: None,
            stack_trace: Vec::new(),
            refusal: None,
            trace: Vec::new(),
            mutated_statics: Vec::new(),
            fuel_used: 5,
        };
        8
    ]));
    let mgr = Arc::new(
        ProjectManager::new(
            DiskCache::new(tmp.0.join("cache")),
            Arc::new(FakeHookFactory {
                eval: Arc::clone(&fake_eval),
            }),
        )
        .unwrap()
        .with_allow_host_overlay_paths(false),
    );
    let mut spec = ProjectSpec::new(&dex_copy);
    spec.project_file = Some(tmp.0.join("invoke.dexrs-project.json"));
    let summary = mgr.open_project(spec).unwrap();
    let (_, _, _, full_desc) = find_sample_methods(&mgr, &summary.id);
    let cancel = AtomicBool::new(false);

    // 1. ProjectManager::eval_session_open rejects ALL persistent sessions on remote servers
    //    (default, inline java_source, runidbg, host overlays) so remote clients cannot pin global
    //    worker threads.
    for bad_open in [
        EvalSessionOpenParams::default(),
        EvalSessionOpenParams {
            overlays: vec![EvalOverlay::JavaSource {
                filename: "Safe.java".to_owned(),
                source: "class Safe {}".to_owned(),
            }],
            ..EvalSessionOpenParams::default()
        },
        EvalSessionOpenParams {
            use_runidbg: true,
            ..EvalSessionOpenParams::default()
        },
        EvalSessionOpenParams {
            runidbg_path: Some(PathBuf::from("/opt/runidbg-cli")),
            ..EvalSessionOpenParams::default()
        },
        EvalSessionOpenParams {
            overlays: vec![EvalOverlay::DexFile(PathBuf::from("/tmp/probe.dex"))],
            ..EvalSessionOpenParams::default()
        },
        EvalSessionOpenParams {
            overlays: vec![EvalOverlay::JavaFile(PathBuf::from("/tmp/Probe.java"))],
            ..EvalSessionOpenParams::default()
        },
    ] {
        let err = mgr
            .eval_session_open(&summary.id, bad_open, &cancel)
            .unwrap_err();
        assert!(
            matches!(
                err,
                ProjectError::InvalidInput(ref msg)
                    if msg.contains("persistent eval sessions are disabled on remote servers")
                        && msg.contains("setup_calls")
            ),
            "expected remote session-open rejection, got {err:?}"
        );
    }
    assert!(
        fake_eval.take_session_opens().is_empty(),
        "remote eval_session_open must never spawn a worker session"
    );

    // 2. ProjectManager::eval_session_call still enforces trace_limit caps as defense-in-depth.
    let sid = "fake-remote-sid";
    for bad_limit in [None, Some(32_769), Some(100_000)] {
        let err = mgr
            .eval_session_call(
                sid,
                EvalSessionCallParams {
                    target: EvalMethodTarget::FullDescriptor(full_desc.clone()),
                    trace_calls: true,
                    trace_limit: bad_limit,
                    ..EvalSessionCallParams::default()
                },
                &cancel,
            )
            .unwrap_err();
        assert!(
            matches!(err, ProjectError::InvalidInput(ref msg) if msg.contains("trace_limit") && msg.contains("32768")),
            "expected remote trace_limit error for {bad_limit:?}, got {err}"
        );
    }

    // 3. MCP enforces remote rejection on eval_session_open & trace_limit cap on eval_session_call.
    let init = mcp_req(
        1,
        "initialize",
        Some(JsonValue::object([
            ("protocolVersion", JsonValue::str("2025-03-26")),
            (
                "capabilities",
                JsonValue::object(Vec::<(&str, JsonValue)>::new()),
            ),
            (
                "clientInfo",
                JsonValue::object([
                    ("name", JsonValue::str("test")),
                    ("version", JsonValue::str("1")),
                ]),
            ),
        ])),
    );
    let initialized = JsonValue::object([
        ("jsonrpc", JsonValue::str("2.0")),
        ("method", JsonValue::str("notifications/initialized")),
    ])
    .to_json();
    let mcp_bad_open_plain = mcp_req(
        2,
        "tools/call",
        Some(JsonValue::object([
            ("name", JsonValue::str("eval_session_open")),
            (
                "arguments",
                JsonValue::object(Vec::<(&str, JsonValue)>::new()),
            ),
        ])),
    );
    let mcp_bad_open_overlay = mcp_req(
        3,
        "tools/call",
        Some(JsonValue::object([
            ("name", JsonValue::str("eval_session_open")),
            (
                "arguments",
                JsonValue::parse(
                    r#"{"overlays":[{"filename":"S.java","java_source":"class S {}"}]}"#,
                )
                .unwrap(),
            ),
        ])),
    );
    let mcp_bad_call_trace = mcp_req(
        4,
        "tools/call",
        Some(JsonValue::object([
            ("name", JsonValue::str("eval_session_call")),
            (
                "arguments",
                JsonValue::parse(&format!(
                    r#"{{"session_id":"{sid}","method":"{full_desc}","trace_limit":0}}"#
                ))
                .unwrap(),
            ),
        ])),
    );
    let mcp_resps = run_mcp_lines(
        Arc::clone(&mgr),
        &[
            init,
            initialized,
            mcp_bad_open_plain,
            mcp_bad_open_overlay,
            mcp_bad_call_trace,
        ],
    );
    let (e2, p2) = parse_mcp_tool_json(by_id(&mcp_resps, 2));
    assert!(
        e2 && p2
            .to_json()
            .contains("persistent eval sessions are disabled on remote servers"),
        "{p2}"
    );
    let (e3, p3) = parse_mcp_tool_json(by_id(&mcp_resps, 3));
    assert!(
        e3 && p3
            .to_json()
            .contains("persistent eval sessions are disabled on remote servers"),
        "{p3}"
    );
    let (e4, p4) = parse_mcp_tool_json(by_id(&mcp_resps, 4));
    assert!(e4 && p4.to_json().contains("trace_limit"), "{p4}");

    // 4. LSP enforces remote rejection on dexrs/evalSessionOpen & trace_limit on dexrs/evalSessionCall.
    let (srv_r, mut cli_w) = MemPipe::pair();
    let (cli_r, srv_w) = MemPipe::pair();
    let mgr_bg = Arc::clone(&mgr);
    let srv_handle = thread::spawn(move || {
        serve_lsp_stream(mgr_bg, LspOptions::default(), srv_r, srv_w).unwrap();
    });
    let mut reader = BufReader::new(cli_r);
    send_lsp_req(
        &mut cli_w,
        1,
        "initialize",
        Some(JsonValue::object([(
            "capabilities",
            JsonValue::object(Vec::<(&str, JsonValue)>::new()),
        )])),
    );
    let _ = recv_lsp_response(&mut reader, 1);
    send_lsp_notif(&mut cli_w, "initialized", None);

    send_lsp_req(
        &mut cli_w,
        2,
        "dexrs/evalSessionOpen",
        Some(JsonValue::parse("{}").unwrap()),
    );
    let RpcResponse::Err { error: le2, .. } = recv_lsp_response(&mut reader, 2) else {
        panic!("expected LSP error for remote dexrs/evalSessionOpen");
    };
    assert!(
        le2.message
            .contains("persistent eval sessions are disabled on remote servers"),
        "{le2:?}"
    );

    send_lsp_req(
        &mut cli_w,
        3,
        "dexrs/evalSessionOpen",
        Some(JsonValue::parse(r#"{"useRunidbg":true}"#).unwrap()),
    );
    let RpcResponse::Err { error: le3, .. } = recv_lsp_response(&mut reader, 3) else {
        panic!("expected LSP error for remote dexrs/evalSessionOpen with useRunidbg");
    };
    assert!(
        le3.message
            .contains("persistent eval sessions are disabled on remote servers"),
        "{le3:?}"
    );

    send_lsp_req(
        &mut cli_w,
        4,
        "dexrs/evalSessionCall",
        Some(
            JsonValue::parse(&format!(
                r#"{{"sessionId":"{sid}","method":"{full_desc}","traceLimit":null}}"#
            ))
            .unwrap(),
        ),
    );
    let RpcResponse::Err { error: le4, .. } = recv_lsp_response(&mut reader, 4) else {
        panic!("expected LSP error for remote null traceLimit");
    };
    assert!(le4.message.contains("trace_limit"), "{le4:?}");

    send_lsp_req(&mut cli_w, 99, "shutdown", None);
    let _ = recv_lsp_response(&mut reader, 99);
    send_lsp_notif(&mut cli_w, "exit", None);
    drop(cli_w);
    srv_handle.join().unwrap();

    assert!(fake_eval.take_session_opens().is_empty());
}

#[test]
fn eval_session_close_project_closes_bound_sessions_and_expired_call_prunes_mapping() {
    let tmp = TempDir::new("w15-session-close-prune");
    let dex_p1 = tmp.0.join("p1.dex");
    let dex_p2 = tmp.0.join("p2.dex");
    fs::copy(fixture("java-invoke.dex"), &dex_p1).unwrap();
    fs::copy(fixture("java-arith.dex"), &dex_p2).unwrap();

    let fake_eval = Arc::new(FakeEvalService::new(vec![
        EvalResponse {
            status: EvalStatus::Returned,
            value: Some(WireValue::Int(7)),
            threw_class: None,
            threw_message: None,
            stack_trace: Vec::new(),
            refusal: None,
            trace: Vec::new(),
            mutated_statics: Vec::new(),
            fuel_used: 3,
        };
        8
    ]));
    let mgr = ProjectManager::new(
        DiskCache::new(tmp.0.join("cache")),
        Arc::new(FakeHookFactory {
            eval: Arc::clone(&fake_eval),
        }),
    )
    .unwrap();

    let mut spec1 = ProjectSpec::new(&dex_p1);
    spec1.project_file = Some(tmp.0.join("p1.dexrs-project.json"));
    let p1 = mgr.open_project(spec1).unwrap();

    let mut spec2 = ProjectSpec::new(&dex_p2);
    spec2.project_file = Some(tmp.0.join("p2.dexrs-project.json"));
    let p2 = mgr.open_project(spec2).unwrap();

    let (_, _, _, p1_method) = find_sample_methods(&mgr, &p1.id);
    let (_, _, _, p2_method) = find_sample_methods(&mgr, &p2.id);
    let cancel = AtomicBool::new(false);

    // Open two sessions on project 1 and one session on project 2.
    let s1 = mgr
        .eval_session_open(&p1.id, EvalSessionOpenParams::default(), &cancel)
        .unwrap()
        .session_id
        .to_string();
    let s2 = mgr
        .eval_session_open(&p1.id, EvalSessionOpenParams::default(), &cancel)
        .unwrap()
        .session_id
        .to_string();
    let s3 = mgr
        .eval_session_open(&p2.id, EvalSessionOpenParams::default(), &cancel)
        .unwrap()
        .session_id
        .to_string();

    // Expire `s1` behind ProjectManager's back and invoke it: the error must prune `s1` from
    // `session_project`.
    assert!(fake_eval.expire_session(&s1));
    let expired_err = mgr
        .eval_session_call(
            &s1,
            EvalSessionCallParams {
                target: EvalMethodTarget::FullDescriptor(p1_method.clone()),
                ..EvalSessionCallParams::default()
            },
            &cancel,
        )
        .unwrap_err();
    assert!(
        matches!(expired_err, ProjectError::InvalidInput(ref msg) if msg.contains("unknown or closed eval session")),
        "expected expired/closed session error for s1, got {expired_err:?}"
    );

    // Closing project 1 must close its still-live session `s2`, must NOT attempt to close the
    // already-pruned `s1`, and must leave project 2's session `s3` untouched.
    assert!(mgr.close_project(&p1.id).unwrap());
    let attempted = fake_eval.take_attempted_session_closes();
    let closed = fake_eval.take_session_closes();
    assert_eq!(
        attempted,
        vec![s2.clone()],
        "close_project must only close live bound sessions (pruned s1 must not be retried)"
    );
    assert_eq!(closed, vec![s2.clone()]);

    // Calling `s2` after closing project 1 fails cleanly because its backend session was closed.
    let s2_err = mgr
        .eval_session_call(
            &s2,
            EvalSessionCallParams {
                target: EvalMethodTarget::FullDescriptor(p1_method),
                ..EvalSessionCallParams::default()
            },
            &cancel,
        )
        .unwrap_err();
    assert!(
        matches!(s2_err, ProjectError::InvalidInput(_)),
        "{s2_err:?}"
    );

    // Project 2's session `s3` remains live and callable until project 2 is closed.
    let s3_ok = mgr
        .eval_session_call(
            &s3,
            EvalSessionCallParams {
                target: EvalMethodTarget::FullDescriptor(p2_method),
                ..EvalSessionCallParams::default()
            },
            &cancel,
        )
        .unwrap();
    assert_eq!(s3_ok.response.status, EvalStatus::Returned);

    assert!(mgr.close_project(&p2.id).unwrap());
    assert_eq!(fake_eval.take_session_closes(), vec![s3]);
}

/// Builds a two-package `resources.arsc` defining:
/// - `0x7f010000`: `com.example.resapp:string/app_name` = `"DemoApp"`
/// - `0x7f020000`: `com.example.resapp:raw/payload` = `"res/raw/payload.bin"`
/// - `0x80010000`: `com.example.reslib:string/app_name` = `"LibApp"`
fn build_w16_resource_id_arsc() -> Vec<u8> {
    const RES_TABLE_TYPE: u16 = 0x0002;
    const RES_TABLE_PACKAGE_TYPE: u16 = 0x0200;
    const RES_TABLE_TYPE_TYPE: u16 = 0x0201;
    const TYPE_STRING: u8 = 0x03;

    let global_pool = encode_utf16_string_pool(&["DemoApp", "res/raw/payload.bin", "LibApp"]);

    let build_type_chunk = |type_id: u8, entries: &[(u32, u32)]| -> Vec<u8> {
        let mut config_bytes = vec![0u8; 48];
        config_bytes[..4].copy_from_slice(&48u32.to_le_bytes());
        let type_hdr_size = (20 + config_bytes.len()) as u16;
        let entries_start = u32::from(type_hdr_size) + (entries.len() as u32) * 4;
        let type_total = entries_start + (entries.len() as u32) * 16;
        let mut chunk = Vec::with_capacity(type_total as usize);
        push_chunk_hdr(&mut chunk, RES_TABLE_TYPE_TYPE, type_hdr_size, type_total);
        chunk.push(type_id);
        chunk.push(0); // flags
        chunk.extend_from_slice(&0u16.to_le_bytes());
        chunk.extend_from_slice(&(entries.len() as u32).to_le_bytes());
        chunk.extend_from_slice(&entries_start.to_le_bytes());
        chunk.extend_from_slice(&config_bytes);
        for i in 0..entries.len() {
            chunk.extend_from_slice(&((i as u32) * 16).to_le_bytes());
        }
        for &(key_idx, global_str_idx) in entries {
            chunk.extend_from_slice(&8u16.to_le_bytes()); // entry.size
            chunk.extend_from_slice(&0u16.to_le_bytes()); // entry.flags
            chunk.extend_from_slice(&key_idx.to_le_bytes());
            chunk.extend_from_slice(&8u16.to_le_bytes()); // Res_value.size
            chunk.push(0);
            chunk.push(TYPE_STRING);
            chunk.extend_from_slice(&global_str_idx.to_le_bytes());
        }
        chunk
    };

    let build_pkg_chunk = |pkg_id: u32,
                           pkg_name: &str,
                           types: &[&str],
                           keys: &[&str],
                           chunks: &[Vec<u8>]|
     -> Vec<u8> {
        let type_pool = encode_utf16_string_pool(types);
        let key_pool = encode_utf16_string_pool(keys);
        let pkg_hdr: u16 = 288;
        let type_strings_off = u32::from(pkg_hdr);
        let key_strings_off = type_strings_off + type_pool.len() as u32;
        let chunks_len: u32 = chunks.iter().map(|c| c.len() as u32).sum();
        let pkg_total = key_strings_off + key_pool.len() as u32 + chunks_len;
        let mut pkg = Vec::with_capacity(pkg_total as usize);
        push_chunk_hdr(&mut pkg, RES_TABLE_PACKAGE_TYPE, pkg_hdr, pkg_total);
        pkg.extend_from_slice(&pkg_id.to_le_bytes());
        let mut name_units = [0u16; 128];
        for (dst, u) in name_units.iter_mut().zip(pkg_name.encode_utf16()) {
            *dst = u;
        }
        for u in name_units {
            pkg.extend_from_slice(&u.to_le_bytes());
        }
        pkg.extend_from_slice(&type_strings_off.to_le_bytes());
        pkg.extend_from_slice(&(types.len() as u32).to_le_bytes());
        pkg.extend_from_slice(&key_strings_off.to_le_bytes());
        pkg.extend_from_slice(&(keys.len() as u32).to_le_bytes());
        pkg.extend_from_slice(&0u32.to_le_bytes());
        pkg.extend_from_slice(&type_pool);
        pkg.extend_from_slice(&key_pool);
        for c in chunks {
            pkg.extend_from_slice(c);
        }
        pkg
    };

    let pkg1 = build_pkg_chunk(
        0x7f,
        "com.example.resapp",
        &["string", "raw"],
        &["app_name", "payload"],
        &[
            build_type_chunk(1, &[(0, 0)]),
            build_type_chunk(2, &[(1, 1)]),
        ],
    );
    let pkg2 = build_pkg_chunk(
        0x80,
        "com.example.reslib",
        &["string"],
        &["app_name"],
        &[build_type_chunk(1, &[(0, 2)])],
    );

    let table_total = (12 + global_pool.len() + pkg1.len() + pkg2.len()) as u32;
    let mut table = Vec::with_capacity(table_total as usize);
    push_chunk_hdr(&mut table, RES_TABLE_TYPE, 12, table_total);
    table.extend_from_slice(&2u32.to_le_bytes());
    table.extend_from_slice(&global_pool);
    table.extend_from_slice(&pkg1);
    table.extend_from_slice(&pkg2);
    table
}

#[test]
fn server_apk_context_resource_id_resolves_all_get_identifier_forms() {
    #[derive(Clone, Debug)]
    struct ResIdSnapshot {
        separate_app: Option<u32>,
        separate_lib: Option<u32>,
        separate_empty_pkg: Option<u32>,
        separate_unknown_pkg_multi: Option<u32>,
        type_slash_name: Option<u32>,
        type_slash_overrides_def_type: Option<u32>,
        pkg_type_slash_name_app: Option<u32>,
        pkg_type_slash_name_lib: Option<u32>,
        pkg_colon_name_with_def_type: Option<u32>,
        inline_unknown_pkg_full: Option<u32>,
        inline_unknown_pkg_with_def_pkg: Option<u32>,
        inline_unknown_pkg_colon_name: Option<u32>,
        unknown_name: Option<u32>,
        wrong_type: Option<u32>,
        empty_name: Option<u32>,
        empty_type: Option<u32>,
        empty_pkg_colon: Option<u32>,
        trailing_slash: Option<u32>,
        empty_inline_type: Option<u32>,
    }

    struct ResIdProbeService {
        snaps: Mutex<Vec<ResIdSnapshot>>,
    }

    impl EvalService for ResIdProbeService {
        fn eval_method(
            &self,
            _program: &Program<'_>,
            _lift: &(dyn Fn(MethodId, &mut Fuel) -> Option<dexrs_ir::MethodIr> + Sync),
            apk_ctx: Option<&dyn EvalApkContext>,
            _req: &EvalRequest,
        ) -> EvalResponse {
            let ctx = apk_ctx.expect("ServerApkContext must be provided");
            self.snaps.lock().unwrap().push(ResIdSnapshot {
                separate_app: ctx.resource_id("app_name", "string", "com.example.resapp"),
                separate_lib: ctx.resource_id("app_name", "string", "com.example.reslib"),
                separate_empty_pkg: ctx.resource_id("app_name", "string", ""),
                separate_unknown_pkg_multi: ctx.resource_id(
                    "app_name",
                    "string",
                    "com.repackaged.other",
                ),
                type_slash_name: ctx.resource_id("raw/payload", "", ""),
                type_slash_overrides_def_type: ctx.resource_id(
                    "raw/payload",
                    "string",
                    "com.example.resapp",
                ),
                pkg_type_slash_name_app: ctx.resource_id(
                    "com.example.resapp:string/app_name",
                    "",
                    "",
                ),
                pkg_type_slash_name_lib: ctx.resource_id(
                    "com.example.reslib:string/app_name",
                    "raw",
                    "com.example.resapp",
                ),
                pkg_colon_name_with_def_type: ctx.resource_id(
                    "com.example.reslib:app_name",
                    "string",
                    "com.example.resapp",
                ),
                inline_unknown_pkg_full: ctx.resource_id("com.other:string/app_name", "", ""),
                inline_unknown_pkg_with_def_pkg: ctx.resource_id(
                    "com.other:string/app_name",
                    "",
                    "com.example.resapp",
                ),
                inline_unknown_pkg_colon_name: ctx.resource_id(
                    "com.other:app_name",
                    "string",
                    "com.example.resapp",
                ),
                unknown_name: ctx.resource_id("does_not_exist", "string", "com.example.resapp"),
                wrong_type: ctx.resource_id("app_name", "raw", "com.example.resapp"),
                empty_name: ctx.resource_id("", "string", "com.example.resapp"),
                empty_type: ctx.resource_id("app_name", "", "com.example.resapp"),
                empty_pkg_colon: ctx.resource_id(":string/app_name", "", ""),
                trailing_slash: ctx.resource_id("com.example.resapp:string/", "", ""),
                empty_inline_type: ctx.resource_id("com.example.resapp:/app_name", "", ""),
            });
            EvalResponse {
                status: EvalStatus::Void,
                value: None,
                threw_class: None,
                threw_message: None,
                stack_trace: Vec::new(),
                refusal: None,
                trace: Vec::new(),
                mutated_statics: Vec::new(),
                fuel_used: 1,
            }
        }
    }

    struct ResIdProbeFactory(Arc<ResIdProbeService>);

    impl HookFactory for ResIdProbeFactory {
        fn create(
            &self,
            _plugins: &[String],
            _plugin_options: &[(String, String)],
        ) -> Result<(PluginOptions, Box<dyn HookSession>), String> {
            Ok((PluginOptions::new(), Box::new(NoopHookSession)))
        }

        fn eval_service(&self) -> Option<&dyn EvalService> {
            Some(&*self.0)
        }
    }

    let tmp = TempDir::new("w16-server-resource-id");
    let dex_bytes = fs::read(fixture("java-invoke.dex")).unwrap();
    let manifest_bytes = build_manifest_axml("com.example.resapp", 16);
    let arsc_bytes = build_w16_resource_id_arsc();

    // 1. ZIP APK
    let apk_bytes = build_stored_zip(&[
        ("classes.dex", &dex_bytes),
        ("AndroidManifest.xml", &manifest_bytes),
        ("resources.arsc", &arsc_bytes),
    ]);
    let apk_path = tmp.0.join("w16-resid.apk");
    fs::write(&apk_path, &apk_bytes).unwrap();

    // 2. Unpacked APK directory
    let unpacked = tmp.0.join("unpacked_w16_resid");
    fs::create_dir_all(&unpacked).unwrap();
    fs::write(unpacked.join("classes.dex"), &dex_bytes).unwrap();
    fs::write(unpacked.join("AndroidManifest.xml"), &manifest_bytes).unwrap();
    fs::write(unpacked.join("resources.arsc"), &arsc_bytes).unwrap();

    // 3. Single-package repackaged APK (manifest package differs from `resources.arsc` package)
    let single_arsc = build_single_string_arsc("com.example.orig", "app_name", "OrigApp");
    let single_apk_bytes = build_stored_zip(&[
        ("classes.dex", &dex_bytes),
        ("AndroidManifest.xml", &manifest_bytes),
        ("resources.arsc", &single_arsc),
    ]);
    let single_apk_path = tmp.0.join("w16-resid-single.apk");
    fs::write(&single_apk_path, &single_apk_bytes).unwrap();

    let probe = Arc::new(ResIdProbeService {
        snaps: Mutex::new(Vec::new()),
    });
    let mgr = ProjectManager::new(
        DiskCache::new(tmp.0.join("cache")),
        Arc::new(ResIdProbeFactory(Arc::clone(&probe))),
    )
    .unwrap();
    let cancel = AtomicBool::new(false);

    for (tag, path) in [
        ("zip", &apk_path),
        ("unpacked", &unpacked),
        ("single", &single_apk_path),
    ] {
        let mut spec = ProjectSpec::new(path);
        spec.project_file = Some(tmp.0.join(format!("{tag}.dexrs-project.json")));
        let summary = mgr.open_project(spec).unwrap();
        let (_, _, _, full_desc) = find_sample_methods(&mgr, &summary.id);
        mgr.eval_method(
            &summary.id,
            EvalMethodParams {
                target: EvalMethodTarget::FullDescriptor(full_desc),
                ..EvalMethodParams::default()
            },
            &cancel,
        )
        .unwrap();
    }

    let snaps = probe.snaps.lock().unwrap();
    assert_eq!(snaps.len(), 3);
    for (mode, snap) in [("zip", &snaps[0]), ("unpacked", &snaps[1])] {
        assert_eq!(snap.separate_app, Some(0x7f01_0000), "{mode}");
        assert_eq!(snap.separate_lib, Some(0x8001_0000), "{mode}");
        assert_eq!(snap.separate_empty_pkg, Some(0x7f01_0000), "{mode}");
        assert_eq!(snap.separate_unknown_pkg_multi, None, "{mode}");
        assert_eq!(snap.type_slash_name, Some(0x7f02_0000), "{mode}");
        assert_eq!(
            snap.type_slash_overrides_def_type,
            Some(0x7f02_0000),
            "{mode}"
        );
        assert_eq!(snap.pkg_type_slash_name_app, Some(0x7f01_0000), "{mode}");
        assert_eq!(snap.pkg_type_slash_name_lib, Some(0x8001_0000), "{mode}");
        assert_eq!(
            snap.pkg_colon_name_with_def_type,
            Some(0x8001_0000),
            "{mode}"
        );
        assert_eq!(snap.inline_unknown_pkg_full, None, "{mode}");
        assert_eq!(snap.inline_unknown_pkg_with_def_pkg, None, "{mode}");
        assert_eq!(snap.inline_unknown_pkg_colon_name, None, "{mode}");
        assert_eq!(snap.unknown_name, None, "{mode}");
        assert_eq!(snap.wrong_type, None, "{mode}");
        assert_eq!(snap.empty_name, None, "{mode}");
        assert_eq!(snap.empty_type, None, "{mode}");
        assert_eq!(snap.empty_pkg_colon, None, "{mode}");
        assert_eq!(snap.trailing_slash, None, "{mode}");
        assert_eq!(snap.empty_inline_type, None, "{mode}");
    }

    // Single-package repackaged APK: non-matching `def_pkg` falls back, while inline `pkg:` stays strict.
    let single_snap = &snaps[2];
    assert_eq!(single_snap.separate_unknown_pkg_multi, Some(0x7f01_0000));
    assert_eq!(single_snap.separate_empty_pkg, Some(0x7f01_0000));
    assert_eq!(single_snap.inline_unknown_pkg_full, None);
    assert_eq!(single_snap.inline_unknown_pkg_with_def_pkg, None);
    assert_eq!(single_snap.inline_unknown_pkg_colon_name, None);
}
