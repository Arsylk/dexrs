//! Integration tests for interactive sandbox evaluation (`EvalService`) wired into
//! `dexrs-server`: `ProjectManager::eval_method`, read-only `ServerApkContext`, MCP tool #29
//! `eval_method`, LSP extension `dexrs/eval`, and `NoopHookFactory` behavior (`docs/VM.md` §2–§3).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

use std::collections::VecDeque;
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
    EvalApkContext, EvalCallerOverride, EvalMethodOverride, EvalMissingEnv, EvalMock, EvalOptions,
    EvalOverlay, EvalReport, EvalRequest, EvalResponse, EvalService, EvalStaticChange, EvalStatus,
    EvalTraceEntry, EvalWire, MemberRef, PluginOptions, WireArray, WireValue,
};
use dexrs_server::lsp::{LspOptions, serve_stream as serve_lsp_stream};
use dexrs_server::mcp::{McpOptions, serve_stream as serve_mcp_stream};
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
}

struct FakeEvalService {
    reports: Mutex<VecDeque<EvalReport>>,
    calls: Mutex<Vec<ObservedCall>>,
}

impl FakeEvalService {
    fn new(responses: Vec<EvalResponse>) -> Self {
        Self::with_reports(responses.into_iter().map(EvalReport::from).collect())
    }

    fn with_reports(reports: Vec<EvalReport>) -> Self {
        Self {
            reports: Mutex::new(reports.into()),
            calls: Mutex::new(Vec::new()),
        }
    }

    fn take_calls(&self) -> Vec<ObservedCall> {
        std::mem::take(&mut *self.calls.lock().unwrap())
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

    // Check tools/list (#29 + annotations)
    let tools = by_id(&resps_1, 2)
        .get("result")
        .unwrap()
        .get("tools")
        .unwrap()
        .items();
    assert_eq!(tools.len(), 29);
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
            },
            &cancel,
        )
        .unwrap_err();
    assert!(
        err.to_string()
            .contains("does not support overlays, wires, or target overrides"),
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
