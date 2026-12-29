//! Unit, adversarial, and real-APK tests for `dexrs_server::axml`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::print_stdout,
    clippy::print_stderr
)]

use std::path::PathBuf;

use dexrs_container::{Artifact, Bytes};
use dexrs_json::JsonValue;
use dexrs_plugin::EvalMetaValue;
use dexrs_server::axml::{
    AxmlError, MAX_DEPTH, ManifestComponentKind, parse_axml, parse_manifest_from_artifact,
};

// ---------------------------------------------------------------------------
// Synthetic binary AXML encoder for deterministic test fixtures
// ---------------------------------------------------------------------------

const RES_STRING_POOL_TYPE: u16 = 0x0001;
const RES_XML_TYPE: u16 = 0x0003;
const RES_XML_START_NAMESPACE_TYPE: u16 = 0x0100;
const RES_XML_END_NAMESPACE_TYPE: u16 = 0x0101;
const RES_XML_START_ELEMENT_TYPE: u16 = 0x0102;
const RES_XML_END_ELEMENT_TYPE: u16 = 0x0103;
const RES_XML_CDATA_TYPE: u16 = 0x0104;
const RES_XML_RESOURCE_MAP_TYPE: u16 = 0x0180;

const NO_INDEX: u32 = 0xFFFF_FFFF;

const TYPE_REFERENCE: u8 = 0x01;
const TYPE_STRING: u8 = 0x03;
const TYPE_INT_DEC: u8 = 0x10;
const TYPE_INT_HEX: u8 = 0x11;
const TYPE_INT_BOOLEAN: u8 = 0x12;

const ANDROID_NS: &str = "http://schemas.android.com/apk/res/android";

// Well-known android.R.attr IDs
const ATTR_NAME: u32 = 0x0101_0003;
const ATTR_PERMISSION: u32 = 0x0101_0006;
const ATTR_ENABLED: u32 = 0x0101_000e;
const ATTR_DEBUGGABLE: u32 = 0x0101_000f;
const ATTR_EXPORTED: u32 = 0x0101_0010;
const ATTR_PROCESS: u32 = 0x0101_0011;
const ATTR_AUTHORITIES: u32 = 0x0101_001e;
const ATTR_VALUE: u32 = 0x0101_0024;
const ATTR_RESOURCE: u32 = 0x0101_0025;
const ATTR_MIME_TYPE: u32 = 0x0101_0026;
const ATTR_SCHEME: u32 = 0x0101_0027;
const ATTR_HOST: u32 = 0x0101_0028;
const ATTR_PORT: u32 = 0x0101_0029;
const ATTR_PATH_PREFIX: u32 = 0x0101_002b;
const ATTR_MIN_SDK: u32 = 0x0101_020c;
const ATTR_VERSION_CODE: u32 = 0x0101_021b;
const ATTR_VERSION_NAME: u32 = 0x0101_021c;
const ATTR_TARGET_SDK: u32 = 0x0101_0270;
const ATTR_MAX_SDK: u32 = 0x0101_0271;
const ATTR_ALLOW_BACKUP: u32 = 0x0101_0280;
const ATTR_CLEARTEXT: u32 = 0x0101_04ec;
const ATTR_NET_SEC_CFG: u32 = 0x0101_0527;
const ATTR_EXTRACT_NATIVE_LIBS: u32 = 0x0101_04ea;
const ATTR_VERSION_CODE_MAJOR: u32 = 0x0101_0576;

#[derive(Clone, Copy)]
enum PoolEncoding {
    Utf16,
    Utf8,
}

#[derive(Clone)]
enum RawString {
    Text(String),
    Utf16Units(Vec<u16>),
    Utf8Bytes { utf16_len: usize, bytes: Vec<u8> },
}

struct AxmlBuilder {
    encoding: PoolEncoding,
    strings: Vec<RawString>,
    res_ids: Vec<u32>,
    chunks: Vec<Vec<u8>>,
    extra_node_header_bytes: u16,
}

#[derive(Clone, Copy)]
struct AttrSpec {
    ns: u32,
    name: u32,
    raw_value: u32,
    data_type: u8,
    data: u32,
}

impl AxmlBuilder {
    fn new(encoding: PoolEncoding) -> Self {
        Self {
            encoding,
            strings: Vec::new(),
            res_ids: Vec::new(),
            chunks: Vec::new(),
            extra_node_header_bytes: 0,
        }
    }

    fn add_res_attr(&mut self, name: &str, res_id: u32) -> u32 {
        assert_eq!(
            self.strings.len(),
            self.res_ids.len(),
            "add_res_attr must be called before non-resource strings"
        );
        let idx = self.strings.len() as u32;
        self.strings.push(RawString::Text(name.to_owned()));
        self.res_ids.push(res_id);
        idx
    }

    fn add_str(&mut self, s: &str) -> u32 {
        let idx = self.strings.len() as u32;
        self.strings.push(RawString::Text(s.to_owned()));
        idx
    }

    fn add_raw_utf16(&mut self, units: Vec<u16>) -> u32 {
        let idx = self.strings.len() as u32;
        self.strings.push(RawString::Utf16Units(units));
        idx
    }

    fn add_raw_utf8(&mut self, utf16_len: usize, bytes: Vec<u8>) -> u32 {
        let idx = self.strings.len() as u32;
        self.strings.push(RawString::Utf8Bytes { utf16_len, bytes });
        idx
    }

    fn start_ns(&mut self, prefix: u32, uri: u32) {
        let header_size = 16 + self.extra_node_header_bytes;
        let total = u32::from(header_size) + 8;
        let mut buf = Vec::with_capacity(total as usize);
        push_chunk_header(&mut buf, RES_XML_START_NAMESPACE_TYPE, header_size, total);
        buf.extend_from_slice(&1u32.to_le_bytes()); // line
        buf.extend_from_slice(&NO_INDEX.to_le_bytes()); // comment
        buf.resize(usize::from(header_size), 0);
        buf.extend_from_slice(&prefix.to_le_bytes());
        buf.extend_from_slice(&uri.to_le_bytes());
        self.chunks.push(buf);
    }

    fn end_ns(&mut self, prefix: u32, uri: u32) {
        let header_size = 16 + self.extra_node_header_bytes;
        let total = u32::from(header_size) + 8;
        let mut buf = Vec::with_capacity(total as usize);
        push_chunk_header(&mut buf, RES_XML_END_NAMESPACE_TYPE, header_size, total);
        buf.extend_from_slice(&1u32.to_le_bytes());
        buf.extend_from_slice(&NO_INDEX.to_le_bytes());
        buf.resize(usize::from(header_size), 0);
        buf.extend_from_slice(&prefix.to_le_bytes());
        buf.extend_from_slice(&uri.to_le_bytes());
        self.chunks.push(buf);
    }

    fn start_elem(&mut self, ns: u32, name: u32, attrs: &[AttrSpec]) {
        let header_size = 16 + self.extra_node_header_bytes;
        let total = u32::from(header_size) + 20 + (attrs.len() as u32) * 20;
        let mut buf = Vec::with_capacity(total as usize);
        push_chunk_header(&mut buf, RES_XML_START_ELEMENT_TYPE, header_size, total);
        buf.extend_from_slice(&1u32.to_le_bytes());
        buf.extend_from_slice(&NO_INDEX.to_le_bytes());
        buf.resize(usize::from(header_size), 0);
        buf.extend_from_slice(&ns.to_le_bytes());
        buf.extend_from_slice(&name.to_le_bytes());
        buf.extend_from_slice(&20u16.to_le_bytes()); // attribute_start
        buf.extend_from_slice(&20u16.to_le_bytes()); // attribute_size
        buf.extend_from_slice(&(attrs.len() as u16).to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes()); // id_index
        buf.extend_from_slice(&0u16.to_le_bytes()); // class_index
        buf.extend_from_slice(&0u16.to_le_bytes()); // style_index
        for a in attrs {
            buf.extend_from_slice(&a.ns.to_le_bytes());
            buf.extend_from_slice(&a.name.to_le_bytes());
            buf.extend_from_slice(&a.raw_value.to_le_bytes());
            buf.extend_from_slice(&8u16.to_le_bytes()); // Res_value.size
            buf.push(0); // res0
            buf.push(a.data_type);
            buf.extend_from_slice(&a.data.to_le_bytes());
        }
        self.chunks.push(buf);
    }

    fn end_elem(&mut self, ns: u32, name: u32) {
        let header_size = 16 + self.extra_node_header_bytes;
        let total = u32::from(header_size) + 8;
        let mut buf = Vec::with_capacity(total as usize);
        push_chunk_header(&mut buf, RES_XML_END_ELEMENT_TYPE, header_size, total);
        buf.extend_from_slice(&1u32.to_le_bytes());
        buf.extend_from_slice(&NO_INDEX.to_le_bytes());
        buf.resize(usize::from(header_size), 0);
        buf.extend_from_slice(&ns.to_le_bytes());
        buf.extend_from_slice(&name.to_le_bytes());
        self.chunks.push(buf);
    }

    fn cdata(&mut self, str_idx: u32) {
        let header_size = 16 + self.extra_node_header_bytes;
        let total = u32::from(header_size) + 12;
        let mut buf = Vec::with_capacity(total as usize);
        push_chunk_header(&mut buf, RES_XML_CDATA_TYPE, header_size, total);
        buf.extend_from_slice(&1u32.to_le_bytes());
        buf.extend_from_slice(&NO_INDEX.to_le_bytes());
        buf.resize(usize::from(header_size), 0);
        buf.extend_from_slice(&str_idx.to_le_bytes());
        buf.extend_from_slice(&8u16.to_le_bytes());
        buf.push(0);
        buf.push(TYPE_STRING);
        buf.extend_from_slice(&str_idx.to_le_bytes());
        self.chunks.push(buf);
    }

    fn unknown_chunk(&mut self, chunk_type: u16, payload: &[u8]) {
        let total = 8 + payload.len() as u32;
        let mut buf = Vec::with_capacity(total as usize);
        push_chunk_header(&mut buf, chunk_type, 8, total);
        buf.extend_from_slice(payload);
        self.chunks.push(buf);
    }

    fn build(&self) -> Vec<u8> {
        let pool_chunk = self.encode_string_pool();
        let res_map_chunk = if self.res_ids.is_empty() {
            Vec::new()
        } else {
            let total = 8 + (self.res_ids.len() as u32) * 4;
            let mut buf = Vec::with_capacity(total as usize);
            push_chunk_header(&mut buf, RES_XML_RESOURCE_MAP_TYPE, 8, total);
            for &id in &self.res_ids {
                buf.extend_from_slice(&id.to_le_bytes());
            }
            buf
        };

        let body_len = pool_chunk.len()
            + res_map_chunk.len()
            + self.chunks.iter().map(Vec::len).sum::<usize>();
        let total = (8 + body_len) as u32;
        let mut out = Vec::with_capacity(total as usize);
        push_chunk_header(&mut out, RES_XML_TYPE, 8, total);
        out.extend_from_slice(&pool_chunk);
        out.extend_from_slice(&res_map_chunk);
        for c in &self.chunks {
            out.extend_from_slice(c);
        }
        out
    }

    fn encode_string_pool(&self) -> Vec<u8> {
        let count = self.strings.len();
        let mut offsets = Vec::with_capacity(count);
        let mut data = Vec::new();
        let flags: u32 = match self.encoding {
            PoolEncoding::Utf16 => 0,
            PoolEncoding::Utf8 => 0x0100,
        };

        for entry in &self.strings {
            offsets.push(data.len() as u32);
            match self.encoding {
                PoolEncoding::Utf16 => {
                    let units: Vec<u16> = match entry {
                        RawString::Text(s) => s.encode_utf16().collect(),
                        RawString::Utf16Units(u) => u.clone(),
                        RawString::Utf8Bytes { .. } => {
                            panic!("Utf8Bytes entry in Utf16 pool")
                        }
                    };
                    let len = units.len();
                    if len > 0x7FFF {
                        let hi = ((len >> 16) as u16) | 0x8000;
                        let lo = (len & 0xFFFF) as u16;
                        data.extend_from_slice(&hi.to_le_bytes());
                        data.extend_from_slice(&lo.to_le_bytes());
                    } else {
                        data.extend_from_slice(&(len as u16).to_le_bytes());
                    }
                    for u in units {
                        data.extend_from_slice(&u.to_le_bytes());
                    }
                    data.extend_from_slice(&0u16.to_le_bytes());
                }
                PoolEncoding::Utf8 => {
                    let (utf16_len, bytes): (usize, Vec<u8>) = match entry {
                        RawString::Text(s) => (s.encode_utf16().count(), s.as_bytes().to_vec()),
                        RawString::Utf8Bytes { utf16_len, bytes } => (*utf16_len, bytes.clone()),
                        RawString::Utf16Units(_) => panic!("Utf16Units entry in Utf8 pool"),
                    };
                    write_utf8_len(&mut data, utf16_len);
                    write_utf8_len(&mut data, bytes.len());
                    data.extend_from_slice(&bytes);
                    data.push(0);
                }
            }
        }

        // Pad string data to 4-byte alignment.
        while data.len() % 4 != 0 {
            data.push(0);
        }

        let header_size: u16 = 28;
        let strings_start = u32::from(header_size) + (count as u32) * 4;
        let total = strings_start + data.len() as u32;
        let mut buf = Vec::with_capacity(total as usize);
        push_chunk_header(&mut buf, RES_STRING_POOL_TYPE, header_size, total);
        buf.extend_from_slice(&(count as u32).to_le_bytes());
        buf.extend_from_slice(&0u32.to_le_bytes()); // style_count
        buf.extend_from_slice(&flags.to_le_bytes());
        buf.extend_from_slice(&strings_start.to_le_bytes());
        buf.extend_from_slice(&0u32.to_le_bytes()); // styles_start
        for off in offsets {
            buf.extend_from_slice(&off.to_le_bytes());
        }
        buf.extend_from_slice(&data);
        buf
    }
}

fn push_chunk_header(buf: &mut Vec<u8>, chunk_type: u16, header_size: u16, size: u32) {
    buf.extend_from_slice(&chunk_type.to_le_bytes());
    buf.extend_from_slice(&header_size.to_le_bytes());
    buf.extend_from_slice(&size.to_le_bytes());
}

fn write_utf8_len(out: &mut Vec<u8>, len: usize) {
    if len > 0x7F {
        out.push(((len >> 8) as u8) | 0x80);
        out.push((len & 0xFF) as u8);
    } else {
        out.push(len as u8);
    }
}

fn attr_str(ns: u32, name: u32, val_idx: u32) -> AttrSpec {
    AttrSpec {
        ns,
        name,
        raw_value: val_idx,
        data_type: TYPE_STRING,
        data: val_idx,
    }
}

fn attr_bool(ns: u32, name: u32, val: bool) -> AttrSpec {
    AttrSpec {
        ns,
        name,
        raw_value: NO_INDEX,
        data_type: TYPE_INT_BOOLEAN,
        data: if val { 0xFFFF_FFFF } else { 0 },
    }
}

fn attr_int(ns: u32, name: u32, val: i32) -> AttrSpec {
    AttrSpec {
        ns,
        name,
        raw_value: NO_INDEX,
        data_type: TYPE_INT_DEC,
        data: val as u32,
    }
}

fn attr_hex(ns: u32, name: u32, val: u32) -> AttrSpec {
    AttrSpec {
        ns,
        name,
        raw_value: NO_INDEX,
        data_type: TYPE_INT_HEX,
        data: val,
    }
}

fn attr_ref(ns: u32, name: u32, res_id: u32) -> AttrSpec {
    AttrSpec {
        ns,
        name,
        raw_value: NO_INDEX,
        data_type: TYPE_REFERENCE,
        data: res_id,
    }
}

/// Builds a rich synthetic manifest with either UTF-16LE or UTF-8 string pool.
/// When `strip_attr_names` is true, all Android resource-mapped attribute names are
/// replaced with empty/mangled strings so decoding relies solely on `RES_XML_RESOURCE_MAP_TYPE`.
fn build_full_manifest(encoding: PoolEncoding, strip_attr_names: bool) -> Vec<u8> {
    let mut b = AxmlBuilder::new(encoding);
    let attr_label = |real: &str, idx: usize| -> String {
        if strip_attr_names {
            if idx % 2 == 0 {
                String::new()
            } else {
                format!("x{idx}")
            }
        } else {
            real.to_owned()
        }
    };

    // Resource-mapped Android attributes come first so indices align with resource_map.
    let a_name = b.add_res_attr(&attr_label("name", 0), ATTR_NAME);
    let a_exported = b.add_res_attr(&attr_label("exported", 1), ATTR_EXPORTED);
    let a_permission = b.add_res_attr(&attr_label("permission", 2), ATTR_PERMISSION);
    let a_debuggable = b.add_res_attr(&attr_label("debuggable", 3), ATTR_DEBUGGABLE);
    let a_min_sdk = b.add_res_attr(&attr_label("minSdkVersion", 4), ATTR_MIN_SDK);
    let a_target_sdk = b.add_res_attr(&attr_label("targetSdkVersion", 5), ATTR_TARGET_SDK);
    let a_max_sdk = b.add_res_attr(&attr_label("maxSdkVersion", 6), ATTR_MAX_SDK);
    let a_ver_code = b.add_res_attr(&attr_label("versionCode", 7), ATTR_VERSION_CODE);
    let a_ver_code_major =
        b.add_res_attr(&attr_label("versionCodeMajor", 8), ATTR_VERSION_CODE_MAJOR);
    let a_ver_name = b.add_res_attr(&attr_label("versionName", 9), ATTR_VERSION_NAME);
    let a_authorities = b.add_res_attr(&attr_label("authorities", 10), ATTR_AUTHORITIES);
    let a_process = b.add_res_attr(&attr_label("process", 11), ATTR_PROCESS);
    let a_cleartext = b.add_res_attr(&attr_label("usesCleartextTraffic", 12), ATTR_CLEARTEXT);
    let a_net_sec = b.add_res_attr(&attr_label("networkSecurityConfig", 13), ATTR_NET_SEC_CFG);
    let a_extract_native = b.add_res_attr(
        &attr_label("extractNativeLibs", 14),
        ATTR_EXTRACT_NATIVE_LIBS,
    );
    let a_allow_backup = b.add_res_attr(&attr_label("allowBackup", 15), ATTR_ALLOW_BACKUP);
    let a_scheme = b.add_res_attr(&attr_label("scheme", 16), ATTR_SCHEME);
    let a_host = b.add_res_attr(&attr_label("host", 17), ATTR_HOST);
    let a_port = b.add_res_attr(&attr_label("port", 18), ATTR_PORT);
    let a_path_prefix = b.add_res_attr(&attr_label("pathPrefix", 19), ATTR_PATH_PREFIX);
    let a_mime_type = b.add_res_attr(&attr_label("mimeType", 20), ATTR_MIME_TYPE);
    let a_icon = b.add_res_attr(&attr_label("icon", 21), 0x0101_0002);

    // Non-resource strings (tag names, package attr, namespaces, values).
    let s_ns_prefix = b.add_str("android");
    let s_ns_uri = b.add_str(ANDROID_NS);
    let a_package = b.add_str("package");

    let t_manifest = b.add_str("manifest");
    let t_uses_sdk = b.add_str("uses-sdk");
    let t_uses_perm = b.add_str("uses-permission");
    let t_uses_perm23 = b.add_str("uses-permission-sdk-23");
    let t_perm = b.add_str("permission");
    let t_queries = b.add_str("queries");
    let t_application = b.add_str("application");
    let t_activity = b.add_str("activity");
    let t_activity_alias = b.add_str("activity-alias");
    let t_service = b.add_str("service");
    let t_receiver = b.add_str("receiver");
    let t_provider = b.add_str("provider");
    let t_intent_filter = b.add_str("intent-filter");
    let t_action = b.add_str("action");
    let t_category = b.add_str("category");
    let t_data = b.add_str("data");

    let v_pkg = b.add_str("com.example.demo");
    let v_ver_name = b.add_str("2.4.1-beta😀");
    let v_perm_net = b.add_str("android.permission.INTERNET");
    let v_perm_cam = b.add_str("android.permission.CAMERA");
    let v_perm_custom = b.add_str("com.example.demo.permission.INTERNAL");
    let v_app_cls = b.add_str(".DemoApplication");
    let v_main_act = b.add_str(".MainActivity");
    let v_alias_act = b.add_str("ShortcutAlias");
    let v_service_cls = b.add_str("com.other.SyncService");
    let v_service_proc = b.add_str(":sync");
    let v_receiver_cls = b.add_str(".BootReceiver");
    let v_provider_cls = b.add_str(".DataProvider");
    let v_authorities = b.add_str("com.example.demo.provider");
    let v_queries_auth = b.add_str("com.third.party.provider");
    let v_act_main = b.add_str("android.intent.action.MAIN");
    let v_cat_launcher = b.add_str("android.intent.category.LAUNCHER");
    let v_act_view = b.add_str("android.intent.action.VIEW");
    let v_cat_browsable = b.add_str("android.intent.category.BROWSABLE");
    let v_act_boot = b.add_str("android.intent.action.BOOT_COMPLETED");
    let v_scheme = b.add_str("https");
    let v_host = b.add_str("app.example.com");
    let v_path_prefix = b.add_str("/deep");
    let v_mime = b.add_str("text/plain");
    let v_cdata = b.add_str("ignored cdata");

    b.start_ns(s_ns_prefix, s_ns_uri);

    b.start_elem(
        NO_INDEX,
        t_manifest,
        &[
            attr_str(NO_INDEX, a_package, v_pkg),
            attr_int(s_ns_uri, a_ver_code, 42),
            attr_int(s_ns_uri, a_ver_code_major, 1),
            attr_str(s_ns_uri, a_ver_name, v_ver_name),
        ],
    );

    // Unknown chunk inside root XML should be skipped cleanly.
    b.unknown_chunk(0x0299, &[1, 2, 3, 4]);

    // <uses-sdk>
    b.start_elem(
        NO_INDEX,
        t_uses_sdk,
        &[
            attr_int(s_ns_uri, a_min_sdk, 24),
            attr_int(s_ns_uri, a_target_sdk, 34),
            attr_hex(s_ns_uri, a_max_sdk, 35),
        ],
    );
    b.end_elem(NO_INDEX, t_uses_sdk);

    // Permissions
    b.start_elem(
        NO_INDEX,
        t_uses_perm,
        &[attr_str(s_ns_uri, a_name, v_perm_net)],
    );
    b.end_elem(NO_INDEX, t_uses_perm);

    b.start_elem(
        NO_INDEX,
        t_uses_perm23,
        &[attr_str(s_ns_uri, a_name, v_perm_cam)],
    );
    b.end_elem(NO_INDEX, t_uses_perm23);

    b.start_elem(
        NO_INDEX,
        t_perm,
        &[attr_str(s_ns_uri, a_name, v_perm_custom)],
    );
    b.end_elem(NO_INDEX, t_perm);

    // <queries><provider .../></queries> MUST NOT become an application component.
    b.start_elem(NO_INDEX, t_queries, &[]);
    b.start_elem(
        NO_INDEX,
        t_provider,
        &[attr_str(s_ns_uri, a_authorities, v_queries_auth)],
    );
    b.end_elem(NO_INDEX, t_provider);
    b.end_elem(NO_INDEX, t_queries);

    // <application>
    b.start_elem(
        NO_INDEX,
        t_application,
        &[
            attr_str(s_ns_uri, a_name, v_app_cls),
            attr_bool(s_ns_uri, a_debuggable, true),
            attr_bool(s_ns_uri, a_allow_backup, false),
            attr_bool(s_ns_uri, a_cleartext, false),
            attr_ref(s_ns_uri, a_net_sec, 0x7f13_0001),
            attr_ref(s_ns_uri, a_icon, 0x7f0d_0002),
            attr_bool(s_ns_uri, a_extract_native, true),
        ],
    );

    b.cdata(v_cdata);

    // 1. Launcher + deep link Activity (.MainActivity)
    b.start_elem(
        NO_INDEX,
        t_activity,
        &[
            attr_str(s_ns_uri, a_name, v_main_act),
            attr_bool(s_ns_uri, a_exported, true),
        ],
    );
    b.start_elem(NO_INDEX, t_intent_filter, &[]);
    b.start_elem(
        NO_INDEX,
        t_action,
        &[attr_str(s_ns_uri, a_name, v_act_main)],
    );
    b.end_elem(NO_INDEX, t_action);
    b.start_elem(
        NO_INDEX,
        t_category,
        &[attr_str(s_ns_uri, a_name, v_cat_launcher)],
    );
    b.end_elem(NO_INDEX, t_category);
    b.end_elem(NO_INDEX, t_intent_filter);

    b.start_elem(NO_INDEX, t_intent_filter, &[]);
    b.start_elem(
        NO_INDEX,
        t_action,
        &[attr_str(s_ns_uri, a_name, v_act_view)],
    );
    b.end_elem(NO_INDEX, t_action);
    b.start_elem(
        NO_INDEX,
        t_category,
        &[attr_str(s_ns_uri, a_name, v_cat_browsable)],
    );
    b.end_elem(NO_INDEX, t_category);
    b.start_elem(
        NO_INDEX,
        t_data,
        &[
            attr_str(s_ns_uri, a_scheme, v_scheme),
            attr_str(s_ns_uri, a_host, v_host),
            attr_int(s_ns_uri, a_port, 443),
            attr_str(s_ns_uri, a_path_prefix, v_path_prefix),
            attr_str(s_ns_uri, a_mime_type, v_mime),
        ],
    );
    b.end_elem(NO_INDEX, t_data);
    b.end_elem(NO_INDEX, t_intent_filter);
    b.end_elem(NO_INDEX, t_activity);

    // 2. ActivityAlias with unqualified class name (no dot -> prepends package)
    b.start_elem(
        NO_INDEX,
        t_activity_alias,
        &[attr_str(s_ns_uri, a_name, v_alias_act)],
    );
    b.end_elem(NO_INDEX, t_activity_alias);

    // 3. Service (explicit exported=false, fully-qualified different package)
    b.start_elem(
        NO_INDEX,
        t_service,
        &[
            attr_str(s_ns_uri, a_name, v_service_cls),
            attr_bool(s_ns_uri, a_exported, false),
            attr_str(s_ns_uri, a_permission, v_perm_custom),
            attr_str(s_ns_uri, a_process, v_service_proc),
        ],
    );
    b.end_elem(NO_INDEX, t_service);

    // 4. Receiver (implicit exported via intent-filter)
    b.start_elem(
        NO_INDEX,
        t_receiver,
        &[attr_str(s_ns_uri, a_name, v_receiver_cls)],
    );
    b.start_elem(NO_INDEX, t_intent_filter, &[]);
    b.start_elem(
        NO_INDEX,
        t_action,
        &[attr_str(s_ns_uri, a_name, v_act_boot)],
    );
    b.end_elem(NO_INDEX, t_action);
    b.end_elem(NO_INDEX, t_intent_filter);
    b.end_elem(NO_INDEX, t_receiver);

    // 5. Provider (authorities + permission, implicit exported=false because min/target >= 17)
    b.start_elem(
        NO_INDEX,
        t_provider,
        &[
            attr_str(s_ns_uri, a_name, v_provider_cls),
            attr_str(s_ns_uri, a_authorities, v_authorities),
            attr_str(s_ns_uri, a_permission, v_perm_custom),
        ],
    );
    b.end_elem(NO_INDEX, t_provider);

    b.end_elem(NO_INDEX, t_application);
    b.end_elem(NO_INDEX, t_manifest);
    b.end_ns(s_ns_prefix, s_ns_uri);

    b.build()
}

fn assert_full_manifest(bytes: &[u8], expect_stripped_anomaly: bool) {
    let manifest = parse_axml(bytes).expect("synthetic manifest should parse");

    assert_eq!(manifest.package.as_ref(), "com.example.demo");
    assert_eq!(manifest.version_code, Some((1i64 << 32) | 0x002a));
    assert_eq!(manifest.version_name.as_deref(), Some("2.4.1-beta😀"));
    assert_eq!(manifest.min_sdk, Some(24));
    assert_eq!(manifest.target_sdk, Some(34));
    assert_eq!(manifest.max_sdk, Some(35));
    assert_eq!(
        manifest.application_name.as_deref(),
        Some("com.example.demo.DemoApplication")
    );
    assert!(manifest.debuggable);
    assert_eq!(manifest.allow_backup, Some(false));
    assert_eq!(manifest.uses_cleartext_traffic, Some(false));
    assert_eq!(manifest.network_security_config, Some(0x7f13_0001));
    assert_eq!(manifest.icon, Some(0x7f0d_0002));
    assert_eq!(manifest.extract_native_libs, Some(true));

    assert_eq!(
        manifest.permissions,
        vec![
            Box::from("android.permission.INTERNET"),
            Box::from("android.permission.CAMERA"),
        ]
    );
    assert_eq!(
        manifest.declared_permissions,
        vec![Box::from("com.example.demo.permission.INTERNAL")]
    );

    // Must have 5 application components (the <queries><provider> must NOT appear).
    assert_eq!(manifest.components.len(), 5);

    let act = &manifest.components[0];
    assert_eq!(act.kind, ManifestComponentKind::Activity);
    assert_eq!(act.raw_name.as_ref(), ".MainActivity");
    assert_eq!(act.name.as_ref(), "com.example.demo.MainActivity");
    assert_eq!(act.descriptor.as_ref(), "Lcom/example/demo/MainActivity;");
    assert_eq!(act.exported, Some(true));
    assert!(act.effective_exported);
    assert_eq!(act.intent_filters.len(), 2);

    let alias = &manifest.components[1];
    assert_eq!(alias.kind, ManifestComponentKind::ActivityAlias);
    assert_eq!(alias.kind.as_str(), "activity-alias");
    assert_eq!(alias.raw_name.as_ref(), "ShortcutAlias");
    assert_eq!(alias.name.as_ref(), "com.example.demo.ShortcutAlias");
    assert_eq!(
        alias.descriptor.as_ref(),
        "Lcom/example/demo/ShortcutAlias;"
    );
    assert_eq!(alias.exported, None);
    assert!(!alias.effective_exported);

    let svc = &manifest.components[2];
    assert_eq!(svc.kind, ManifestComponentKind::Service);
    assert_eq!(svc.name.as_ref(), "com.other.SyncService");
    assert_eq!(svc.descriptor.as_ref(), "Lcom/other/SyncService;");
    assert_eq!(svc.exported, Some(false));
    assert!(!svc.effective_exported);
    assert_eq!(
        svc.permission.as_deref(),
        Some("com.example.demo.permission.INTERNAL")
    );
    assert_eq!(svc.process.as_deref(), Some(":sync"));

    let rcv = &manifest.components[3];
    assert_eq!(rcv.kind, ManifestComponentKind::Receiver);
    assert_eq!(rcv.name.as_ref(), "com.example.demo.BootReceiver");
    assert_eq!(rcv.exported, None);
    assert!(rcv.effective_exported); // implicit exported due to intent-filter

    let prv = &manifest.components[4];
    assert_eq!(prv.kind, ManifestComponentKind::Provider);
    assert_eq!(prv.name.as_ref(), "com.example.demo.DataProvider");
    assert_eq!(
        prv.authorities.as_deref(),
        Some("com.example.demo.provider")
    );
    assert_eq!(
        prv.permission.as_deref(),
        Some("com.example.demo.permission.INTERNAL")
    );
    assert_eq!(prv.exported, None);
    assert!(!prv.effective_exported);

    // Convenience methods
    let launchers = manifest.launcher_activities();
    assert_eq!(launchers.len(), 1);
    assert_eq!(launchers[0].name.as_ref(), "com.example.demo.MainActivity");

    let exported = manifest.exported_components();
    assert_eq!(exported.len(), 2);
    assert_eq!(exported[0].name.as_ref(), "com.example.demo.MainActivity");
    assert_eq!(exported[1].name.as_ref(), "com.example.demo.BootReceiver");

    let deep_links = manifest.deep_links();
    assert_eq!(deep_links.len(), 1);
    assert_eq!(
        deep_links[0].0.name.as_ref(),
        "com.example.demo.MainActivity"
    );
    assert_eq!(deep_links[0].1.scheme.as_deref(), Some("https"));
    assert_eq!(deep_links[0].1.host.as_deref(), Some("app.example.com"));
    assert_eq!(deep_links[0].1.port.as_deref(), Some("443"));
    assert_eq!(deep_links[0].1.path_prefix.as_deref(), Some("/deep"));
    assert_eq!(deep_links[0].1.mime_type.as_deref(), Some("text/plain"));

    // Anomaly checks: unknown chunk skipped; stripped attr recovery if requested.
    assert!(
        manifest.anomalies.iter().any(|a| a.contains("0x0299")),
        "expected unknown chunk anomaly, got: {:?}",
        manifest.anomalies
    );
    assert_eq!(
        manifest.anomalies.iter().any(|a| a.contains("resource ID")),
        expect_stripped_anomaly,
        "anomalies: {:?}",
        manifest.anomalies
    );

    // JSON serialization round-trip
    let json = manifest.to_json();
    let parsed_json = JsonValue::parse(&json.to_json()).expect("valid JSON output");
    assert_eq!(parsed_json, json);
    assert_eq!(
        json.get("package")
            .and_then(JsonValue::as_string)
            .as_deref(),
        Some("com.example.demo")
    );
    assert_eq!(
        json.get("network_security_config")
            .and_then(JsonValue::as_string)
            .as_deref(),
        Some("@0x7f130001")
    );
    assert_eq!(json.get("components").map(|c| c.items().len()), Some(5));
}

#[test]
fn full_manifest_utf16_string_pool() {
    let bytes = build_full_manifest(PoolEncoding::Utf16, false);
    assert_full_manifest(&bytes, false);
}

#[test]
fn full_manifest_utf8_string_pool() {
    let bytes = build_full_manifest(PoolEncoding::Utf8, false);
    assert_full_manifest(&bytes, false);
}

#[test]
fn resource_id_fallback_recovers_stripped_and_mangled_attribute_names() {
    let bytes_u16 = build_full_manifest(PoolEncoding::Utf16, true);
    assert_full_manifest(&bytes_u16, true);

    let bytes_u8 = build_full_manifest(PoolEncoding::Utf8, true);
    assert_full_manifest(&bytes_u8, true);
}

#[test]
fn provider_implicit_exported_on_legacy_sdk_and_late_uses_sdk() {
    // Place <uses-sdk> AFTER <application> with minSdk=15, targetSdk=16 -> provider defaults exported=true.
    let mut b = AxmlBuilder::new(PoolEncoding::Utf8);
    let t_manifest = b.add_str("manifest");
    let a_package = b.add_str("package");
    let v_pkg = b.add_str("com.legacy.app");
    let t_app = b.add_str("application");
    let t_provider = b.add_str("provider");
    let a_name = b.add_str("name");
    let v_prov = b.add_str(".LegacyProvider");
    let t_uses_sdk = b.add_str("uses-sdk");
    let a_min = b.add_str("minSdkVersion");
    let a_target = b.add_str("targetSdkVersion");
    let s_ns = b.add_str(ANDROID_NS);
    // Also test non-standard larger XML node header_size (24 instead of 16).
    b.extra_node_header_bytes = 8;

    b.start_elem(
        NO_INDEX,
        t_manifest,
        &[attr_str(NO_INDEX, a_package, v_pkg)],
    );
    b.start_elem(NO_INDEX, t_app, &[]);
    b.start_elem(NO_INDEX, t_provider, &[attr_str(s_ns, a_name, v_prov)]);
    b.end_elem(NO_INDEX, t_provider);
    b.end_elem(NO_INDEX, t_app);
    b.start_elem(
        NO_INDEX,
        t_uses_sdk,
        &[attr_int(s_ns, a_min, 15), attr_int(s_ns, a_target, 16)],
    );
    b.end_elem(NO_INDEX, t_uses_sdk);
    b.end_elem(NO_INDEX, t_manifest);

    // Append trailing zero padding after root chunk (must be tolerated cleanly).
    let mut bytes = b.build();
    bytes.extend_from_slice(&[0u8; 12]);

    let manifest = parse_axml(&bytes).expect("manifest without resource map should parse");
    assert_eq!(manifest.package.as_ref(), "com.legacy.app");
    assert_eq!(manifest.min_sdk, Some(15));
    assert_eq!(manifest.target_sdk, Some(16));
    assert_eq!(manifest.components.len(), 1);
    assert_eq!(manifest.components[0].exported, None);
    assert!(manifest.components[0].effective_exported);
}

#[test]
fn meta_data_of_the_application_and_its_components() {
    let mut b = AxmlBuilder::new(PoolEncoding::Utf8);
    let a_name = b.add_res_attr("name", ATTR_NAME);
    let a_enabled = b.add_res_attr("enabled", ATTR_ENABLED);
    let a_value = b.add_res_attr("value", ATTR_VALUE);
    let a_resource = b.add_res_attr("resource", ATTR_RESOURCE);
    let s_ns = b.add_str(ANDROID_NS);
    let t_manifest = b.add_str("manifest");
    let a_package = b.add_str("package");
    let v_pkg = b.add_str("com.acme.meta");
    let t_app = b.add_str("application");
    let t_service = b.add_str("service");
    let t_meta = b.add_str("meta-data");
    let v_service = b.add_str(".Discovery");
    let v_text = b.add_str("text");

    b.start_elem(
        NO_INDEX,
        t_manifest,
        &[attr_str(NO_INDEX, a_package, v_pkg)],
    );
    b.start_elem(NO_INDEX, t_app, &[]);
    let meta = |b: &mut AxmlBuilder, value: Option<AttrSpec>| {
        let mut attrs = vec![attr_str(s_ns, a_name, v_text)];
        attrs.extend(value);
        b.start_elem(NO_INDEX, t_meta, &attrs);
        b.end_elem(NO_INDEX, t_meta);
    };
    meta(&mut b, Some(attr_bool(s_ns, a_value, true)));
    b.start_elem(
        NO_INDEX,
        t_service,
        &[
            attr_str(s_ns, a_name, v_service),
            attr_ref(s_ns, a_enabled, 0x7f05_0001),
        ],
    );
    meta(&mut b, Some(attr_str(s_ns, a_value, v_text)));
    meta(&mut b, Some(attr_int(s_ns, a_value, -7)));
    meta(&mut b, Some(attr_ref(s_ns, a_value, 0x7f03_0001)));
    meta(&mut b, Some(attr_ref(s_ns, a_resource, 0x7f03_0002)));
    meta(&mut b, None);
    b.end_elem(NO_INDEX, t_service);
    b.end_elem(NO_INDEX, t_app);
    b.end_elem(NO_INDEX, t_manifest);

    let manifest = parse_axml(&b.build()).unwrap();
    let text = || "text".to_owned();
    assert_eq!(manifest.meta_data, [(text(), EvalMetaValue::Bool(true))]);
    let service = &manifest.eval_components()[0];
    assert_eq!(service.name, "com.acme.meta.Discovery");
    assert_eq!(service.enabled, EvalMetaValue::Resource(0x7f05_0001));
    assert_eq!(
        service.meta_data,
        [
            (text(), EvalMetaValue::Text(text())),
            (text(), EvalMetaValue::Int(-7)),
            (text(), EvalMetaValue::Resource(0x7f03_0001)),
            (text(), EvalMetaValue::Int(0x7f03_0002)),
        ]
    );
}

#[test]
fn utf16_and_mutf8_unpaired_surrogates_and_surrogate_pairs_decode_safely() {
    // 1. UTF-16LE pool with a valid surrogate pair (U+1F600) AND an unpaired high surrogate (0xD800).
    let mut b16 = AxmlBuilder::new(PoolEncoding::Utf16);
    let a_ver_name = b16.add_res_attr("versionName", ATTR_VERSION_NAME);
    let t_manifest = b16.add_str("manifest");
    let a_package = b16.add_str("package");
    let v_pkg = b16.add_str("com.surrogate.u16");
    let v_bad_u16 = b16.add_raw_utf16(vec![b'a' as u16, 0xD83D, 0xDE00, 0xD800, b'z' as u16]);
    b16.start_elem(
        NO_INDEX,
        t_manifest,
        &[
            attr_str(NO_INDEX, a_package, v_pkg),
            attr_str(NO_INDEX, a_ver_name, v_bad_u16),
        ],
    );
    b16.end_elem(NO_INDEX, t_manifest);

    let m16 = parse_axml(&b16.build()).expect("unpaired UTF-16 surrogate must decode lossily");
    assert_eq!(m16.version_name.as_deref(), Some("a😀\u{FFFD}z"));
    assert!(
        m16.anomalies
            .iter()
            .any(|a| a.contains("unpaired surrogate"))
    );

    // 2. UTF-8/MUTF-8 pool with CESU-8 surrogate pair for U+1F600 + unpaired high surrogate + unpaired low surrogate.
    // U+D83D -> ED A0 BD, U+DE00 -> ED B8 80, lone U+D800 -> ED A0 80, lone U+DC00 -> ED B0 80.
    let mut b8 = AxmlBuilder::new(PoolEncoding::Utf8);
    let a_ver_name = b8.add_res_attr("versionName", ATTR_VERSION_NAME);
    let t_manifest = b8.add_str("manifest");
    let a_package = b8.add_str("package");
    let v_pkg = b8.add_str("com.surrogate.u8");
    let raw_mutf8 = vec![
        b'a', 0xED, 0xA0, 0xBD, 0xED, 0xB8, 0x80, // valid CESU-8 pair -> 😀
        0xED, 0xA0, 0x80, // lone high surrogate -> U+FFFD
        b'x', // separator so high+low don't form a valid pair!
        0xED, 0xB0, 0x80, // lone low surrogate -> U+FFFD
        0xC0, 0x80, // MUTF-8 NUL -> '\0'
        b'z',
    ];
    let v_bad_u8 = b8.add_raw_utf8(8, raw_mutf8);
    b8.start_elem(
        NO_INDEX,
        t_manifest,
        &[
            attr_str(NO_INDEX, a_package, v_pkg),
            attr_str(NO_INDEX, a_ver_name, v_bad_u8),
        ],
    );
    b8.end_elem(NO_INDEX, t_manifest);

    let m8 = parse_axml(&b8.build()).expect("unpaired MUTF-8 surrogate must decode lossily");
    assert_eq!(m8.version_name.as_deref(), Some("a😀\u{FFFD}x\u{FFFD}\0z"));
    assert!(
        m8.anomalies
            .iter()
            .any(|a| a.contains("unpaired surrogate"))
    );
}

#[test]
fn hostile_and_malformed_inputs_return_err_without_panic_or_oom() {
    // 1. Empty / truncated header
    assert!(matches!(parse_axml(&[]), Err(AxmlError::Truncated { .. })));
    assert!(matches!(
        parse_axml(&[0x03, 0x00, 0x08, 0x00]),
        Err(AxmlError::Truncated { .. })
    ));

    // 2. Non-AXML plain text XML and ZIP magic
    assert!(matches!(
        parse_axml(b"<?xml version=\"1.0\"?><manifest/>"),
        Err(AxmlError::InvalidMagic { .. })
    ));
    assert!(matches!(
        parse_axml(b"PK\x03\x04\x14\x00\x00\x00\x08\x00"),
        Err(AxmlError::InvalidMagic { .. })
    ));

    // 3. Zero chunk size on root
    let mut zero_root = Vec::new();
    push_chunk_header(&mut zero_root, RES_XML_TYPE, 8, 0);
    assert!(matches!(
        parse_axml(&zero_root),
        Err(AxmlError::InvalidChunkHeader { .. })
    ));

    // 4. Zero chunk size on inner chunk (must NOT infinite loop!)
    let mut zero_inner = Vec::new();
    push_chunk_header(&mut zero_inner, RES_XML_TYPE, 8, 16);
    push_chunk_header(&mut zero_inner, RES_STRING_POOL_TYPE, 8, 0);
    assert!(matches!(
        parse_axml(&zero_inner),
        Err(AxmlError::InvalidChunkHeader { .. })
    ));

    // 5. Chunk size larger than buffer (root and inner)
    let mut oversized_root = Vec::new();
    push_chunk_header(&mut oversized_root, RES_XML_TYPE, 8, 4096);
    assert!(matches!(
        parse_axml(&oversized_root),
        Err(AxmlError::Truncated { .. })
    ));

    let mut oversized_inner = Vec::new();
    push_chunk_header(&mut oversized_inner, RES_XML_TYPE, 8, 24);
    push_chunk_header(&mut oversized_inner, RES_STRING_POOL_TYPE, 28, 9999);
    oversized_inner.extend_from_slice(&[0u8; 8]);
    assert!(matches!(
        parse_axml(&oversized_inner),
        Err(AxmlError::Truncated { .. })
    ));

    // 6. Huge string count (0xFFFF_FFFF -> must return LimitExceeded, never OOM!)
    let mut huge_strings = Vec::new();
    push_chunk_header(&mut huge_strings, RES_XML_TYPE, 8, 36);
    push_chunk_header(&mut huge_strings, RES_STRING_POOL_TYPE, 28, 28);
    huge_strings.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes()); // string_count
    huge_strings.extend_from_slice(&0u32.to_le_bytes()); // style_count
    huge_strings.extend_from_slice(&0u32.to_le_bytes()); // flags
    huge_strings.extend_from_slice(&28u32.to_le_bytes()); // strings_start
    huge_strings.extend_from_slice(&0u32.to_le_bytes()); // styles_start
    assert!(matches!(
        parse_axml(&huge_strings),
        Err(AxmlError::LimitExceeded { .. })
    ));

    // 7. Deeply nested elements (> MAX_DEPTH)
    let mut deep = AxmlBuilder::new(PoolEncoding::Utf8);
    let t_manifest = deep.add_str("manifest");
    let t_node = deep.add_str("node");
    deep.start_elem(NO_INDEX, t_manifest, &[]);
    for _ in 0..=MAX_DEPTH {
        deep.start_elem(NO_INDEX, t_node, &[]);
    }
    assert!(matches!(
        parse_axml(&deep.build()),
        Err(AxmlError::MaxDepthExceeded { limit: MAX_DEPTH })
    ));

    // 8. Valid AXML without a <manifest> root (e.g. a compiled layout resource)
    let mut layout = AxmlBuilder::new(PoolEncoding::Utf16);
    let t_linear = layout.add_str("LinearLayout");
    layout.start_elem(NO_INDEX, t_linear, &[]);
    layout.end_elem(NO_INDEX, t_linear);
    assert_eq!(
        parse_axml(&layout.build()),
        Err(AxmlError::MissingManifestRoot)
    );
}

#[test]
fn parse_manifest_from_bare_dex_artifact_returns_none() {
    let dex_path = dexrs_testkit::fixtures_dir().join("java-interfaces.dex");
    let raw = std::fs::read(&dex_path).expect("fixture readable");
    let artifact = Artifact::from_bytes(&dex_path, Bytes::from_vec(raw)).expect("valid DEX");
    assert!(parse_manifest_from_artifact(&artifact).is_none());
}

// ---------------------------------------------------------------------------
// Real-APK integration test (`DEXRS_APKS` / `DEXRS_MOBYWATEL_APK`)
// ---------------------------------------------------------------------------

fn env_apk_paths() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Ok(raw) = std::env::var("DEXRS_APKS") {
        for part in raw.split(':') {
            let trimmed = part.trim();
            if !trimmed.is_empty() {
                paths.push(PathBuf::from(trimmed));
            }
        }
    }
    if paths.is_empty() {
        if let Ok(single) = std::env::var("DEXRS_MOBYWATEL_APK") {
            let trimmed = single.trim();
            if !trimmed.is_empty() {
                paths.push(PathBuf::from(trimmed));
            }
        }
    }
    paths
}

#[test]
#[ignore = "real-application manifest test (set DEXRS_APKS)"]
fn apk_real_manifests_parse_cleanly() {
    let apks = env_apk_paths();
    if apks.is_empty() {
        eprintln!("skipping apk_real_manifests_parse_cleanly: set DEXRS_APKS");
        return;
    }

    let mut tested = 0usize;
    for apk in &apks {
        if !apk.is_file() {
            eprintln!("skipping missing APK path: {}", apk.display());
            continue;
        }
        let artifact = Artifact::open(apk).expect("open APK artifact");
        let manifest = parse_manifest_from_artifact(&artifact)
            .expect("APK should contain AndroidManifest.xml")
            .unwrap_or_else(|e| panic!("failed to parse manifest of {}: {e}", apk.display()));

        assert!(
            !manifest.package.is_empty(),
            "{}: package must not be empty",
            apk.display()
        );
        assert!(
            manifest.min_sdk.is_some(),
            "{}: expected min_sdk",
            apk.display()
        );
        assert!(
            !manifest.permissions.is_empty(),
            "{}: expected non-empty permissions",
            apk.display()
        );
        assert!(
            !manifest.components.is_empty(),
            "{}: expected non-empty components",
            apk.display()
        );
        let launchers = manifest.launcher_activities();
        assert!(
            !launchers.is_empty(),
            "{}: expected at least one launcher activity",
            apk.display()
        );

        let json = manifest.to_json();
        let reparsed = JsonValue::parse(&json.to_json()).expect("valid JSON output");
        assert_eq!(reparsed, json);

        println!(
            "APK={} package={} version={:?} ({:?}) sdk={:?}/{:?} debuggable={} perms={} components={} exported={} launchers={} deep_links={} anomalies={:?}",
            apk.file_name().unwrap().to_string_lossy(),
            manifest.package,
            manifest.version_name,
            manifest.version_code,
            manifest.min_sdk,
            manifest.target_sdk,
            manifest.debuggable,
            manifest.permissions.len(),
            manifest.components.len(),
            manifest.exported_components().len(),
            launchers.len(),
            manifest.deep_links().len(),
            manifest.anomalies,
        );
        tested += 1;
    }

    assert!(
        tested > 0,
        "expected at least one readable APK in DEXRS_APKS"
    );
}
