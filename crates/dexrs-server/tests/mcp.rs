//! Comprehensive integration tests for the MCP `2025-03-26` server (`docs/DAEMON.md` §5):
//! stdio / stream transport, all 25 tools over real fixture DEXs, resources & templates,
//! prompts, multi-project `project_id` ergonomics, Loopback Streamable HTTP conformance &
//! security, cancellation, and hostile frames.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::print_stdout
)]

use std::fmt::Write as _;
use std::fs;
use std::io::{Cursor, Read as _, Write as _};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use dexrs_json::JsonValue;
use dexrs_server::mcp::{McpError, McpOptions, serve_stream, start_http};
use dexrs_server::{
    INVALID_PARAMS, INVALID_REQUEST, MAX_BATCH_LEN, MAX_FRAME_BYTES, METHOD_NOT_FOUND, PARSE_ERROR,
    ProjectManager, REQUEST_CANCELLED,
};

static TEST_SEQ: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let seq = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("dexrs-mcp-it-{}-{tag}-{seq}", std::process::id()));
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

/// Runs a sequence of raw NDJSON input lines through `serve_stream` and parses every emitted
/// response line as a [`JsonValue`].
fn run_ndjson(manager: Arc<ProjectManager>, opts: McpOptions, lines: &[String]) -> Vec<JsonValue> {
    let mut input = String::new();
    for line in lines {
        input.push_str(line);
        input.push('\n');
    }
    let reader = Cursor::new(input.into_bytes());
    let mut output = Vec::new();
    serve_stream(manager, opts, reader, &mut output).unwrap();
    let text = String::from_utf8(output).unwrap();
    text.lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| JsonValue::parse(l).expect("valid JSON-RPC response line"))
        .collect()
}

fn req_line(id: JsonValue, method: &str, params: Option<JsonValue>) -> String {
    let mut members = vec![
        ("jsonrpc".to_owned(), JsonValue::str("2.0")),
        ("id".to_owned(), id),
        ("method".to_owned(), JsonValue::str(method)),
    ];
    if let Some(p) = params {
        members.push(("params".to_owned(), p));
    }
    JsonValue::Object(members).to_json()
}

fn notif_line(method: &str, params: Option<JsonValue>) -> String {
    let mut members = vec![
        ("jsonrpc".to_owned(), JsonValue::str("2.0")),
        ("method".to_owned(), JsonValue::str(method)),
    ];
    if let Some(p) = params {
        members.push(("params".to_owned(), p));
    }
    JsonValue::Object(members).to_json()
}

fn tool_call_line(id: i64, name: &str, arguments: JsonValue) -> String {
    req_line(
        JsonValue::int(id),
        "tools/call",
        Some(JsonValue::object([
            ("name", JsonValue::str(name)),
            ("arguments", arguments),
        ])),
    )
}

fn init_lines(version: &str) -> Vec<String> {
    vec![
        req_line(
            JsonValue::int(1),
            "initialize",
            Some(JsonValue::object([
                ("protocolVersion", JsonValue::str(version)),
                (
                    "clientInfo",
                    JsonValue::object([
                        ("name", JsonValue::str("test-client")),
                        ("version", JsonValue::str("1.0")),
                    ]),
                ),
                (
                    "capabilities",
                    JsonValue::object(std::iter::empty::<(&str, JsonValue)>()),
                ),
            ])),
        ),
        notif_line("notifications/initialized", None),
    ]
}

fn parse_tool_payload(resp: &JsonValue) -> (bool, JsonValue) {
    let result = resp.get("result").expect("JSON-RPC result");
    let is_error = result
        .get("isError")
        .and_then(JsonValue::as_bool)
        .unwrap_or(false);
    let text = result.get("content").unwrap().items()[0]
        .get("text")
        .and_then(JsonValue::as_string)
        .unwrap();
    let parsed = JsonValue::parse(&text).unwrap_or_else(|_| JsonValue::str(&text));
    (is_error, parsed)
}

fn by_id<'a>(resps: &'a [JsonValue], id: &JsonValue) -> &'a JsonValue {
    resps
        .iter()
        .find(|r| r.get("id") == Some(id))
        .unwrap_or_else(|| panic!("missing response for id {id:?} in {resps:?}"))
}

struct HttpResponse {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl HttpResponse {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    fn body_str(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

fn send_raw_http(addr: SocketAddr, raw: &[u8]) -> HttpResponse {
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(5)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    stream
        .set_write_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    stream.write_all(raw).unwrap();
    stream.flush().unwrap();

    let mut resp_bytes = Vec::new();
    stream.read_to_end(&mut resp_bytes).unwrap();
    let split = resp_bytes
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .expect("HTTP response header terminator");
    let head = std::str::from_utf8(&resp_bytes[..split]).unwrap();
    let body = resp_bytes[split + 4..].to_vec();

    let mut lines = head.split("\r\n");
    let status_line = lines.next().unwrap();
    let status: u16 = status_line
        .split_whitespace()
        .nth(1)
        .unwrap()
        .parse()
        .unwrap();
    let mut headers = Vec::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            headers.push((k.trim().to_owned(), v.trim().to_owned()));
        }
    }
    HttpResponse {
        status,
        headers,
        body,
    }
}

fn http_req(
    addr: SocketAddr,
    method: &str,
    path: &str,
    extra_headers: &[(&str, &str)],
    body: &str,
) -> HttpResponse {
    let mut has_host = false;
    let mut has_ct = false;
    for (k, _) in extra_headers {
        if k.eq_ignore_ascii_case("Host") {
            has_host = true;
        }
        if k.eq_ignore_ascii_case("Content-Type") {
            has_ct = true;
        }
    }
    let mut raw = format!("{method} {path} HTTP/1.1\r\n");
    if !has_host {
        let _ = write!(raw, "Host: 127.0.0.1:{}\r\n", addr.port());
    }
    if method == "POST" && !has_ct {
        raw.push_str("Content-Type: application/json\r\n");
    }
    for (k, v) in extra_headers {
        let _ = write!(raw, "{k}: {v}\r\n");
    }
    let _ = write!(raw, "Content-Length: {}\r\n\r\n{body}", body.len());
    send_raw_http(addr, raw.as_bytes())
}

// ---------------------------------------------------------------------------
// 1. Handshake (2025-03-26 & 2024-11-05), ping, tools/list, resources, prompts
// ---------------------------------------------------------------------------

#[test]
fn stdio_handshake_capabilities_tools_annotations_resources_and_prompts() {
    let tmp = TempDir::new("handshake");
    let mgr = Arc::new(ProjectManager::with_defaults(tmp.0.join("cache")).unwrap());
    let dex_copy = tmp.0.join("interfaces.dex");
    fs::copy(fixture("java-interfaces.dex"), &dex_copy).unwrap();

    // 1. Negotiate 2024-11-05 cleanly, also verify pre-init rejection & ping before init.
    let pre_and_2024 = run_ndjson(
        Arc::clone(&mgr),
        McpOptions::default(),
        &[
            req_line(JsonValue::str("pre-1"), "tools/list", None),
            req_line(JsonValue::int(10), "ping", None),
            req_line(
                JsonValue::str("init-2024"),
                "initialize",
                Some(JsonValue::object([(
                    "protocolVersion",
                    JsonValue::str("2024-11-05"),
                )])),
            ),
            notif_line("notifications/initialized", None),
        ],
    );
    assert_eq!(pre_and_2024.len(), 3);
    let r_pre1 = by_id(&pre_and_2024, &JsonValue::str("pre-1"));
    assert_eq!(
        r_pre1
            .get("error")
            .unwrap()
            .get("code")
            .and_then(JsonValue::as_i64),
        Some(INVALID_REQUEST)
    );
    let r_ping = by_id(&pre_and_2024, &JsonValue::int(10));
    assert!(r_ping.get("result").is_some());
    let r_init_2024 = by_id(&pre_and_2024, &JsonValue::str("init-2024"));
    assert_eq!(
        r_init_2024
            .get("result")
            .unwrap()
            .get("protocolVersion")
            .and_then(JsonValue::as_string)
            .as_deref(),
        Some("2024-11-05")
    );

    // 2. Negotiate 2025-03-26, inspect all 18 tools & annotations, open project, read resources & prompts.
    let mut lines = init_lines("2025-03-26");
    lines.push(req_line(JsonValue::int(2), "tools/list", None));
    lines.push(req_line(
        JsonValue::int(3),
        "resources/templates/list",
        None,
    ));
    lines.push(req_line(JsonValue::int(4), "prompts/list", None));
    lines.push(req_line(
        JsonValue::int(5),
        "prompts/get",
        Some(JsonValue::object([
            ("name", JsonValue::str("triage_apk")),
            (
                "arguments",
                JsonValue::object([("focus", JsonValue::str("crypto"))]),
            ),
        ])),
    ));
    lines.push(req_line(
        JsonValue::int(6),
        "prompts/get",
        Some(JsonValue::object([
            ("name", JsonValue::str("trace_method")),
            (
                "arguments",
                JsonValue::object([(
                    "method",
                    JsonValue::str("Lfx/java/interfaces/Impl;->run()V"),
                )]),
            ),
        ])),
    ));
    // Missing required prompt arg -> -32602.
    lines.push(req_line(
        JsonValue::int(7),
        "prompts/get",
        Some(JsonValue::object([(
            "name",
            JsonValue::str("trace_method"),
        )])),
    ));
    // Unknown RPC method -> -32601.
    lines.push(req_line(JsonValue::str("unk"), "does/notExist", None));
    // Open project so resources/list populates concrete resources.
    lines.push(tool_call_line(
        8,
        "open_project",
        JsonValue::object([("path", JsonValue::str(&dex_copy.to_string_lossy()))]),
    ));
    lines.push(req_line(JsonValue::int(9), "resources/list", None));

    let resps = run_ndjson(Arc::clone(&mgr), McpOptions::default(), &lines);
    assert_eq!(resps.len(), 10);

    // Initialize response checks.
    let init_res = by_id(&resps, &JsonValue::int(1)).get("result").unwrap();
    assert_eq!(
        init_res
            .get("protocolVersion")
            .and_then(JsonValue::as_string)
            .as_deref(),
        Some("2025-03-26")
    );
    assert_eq!(
        init_res
            .get("serverInfo")
            .unwrap()
            .get("name")
            .and_then(JsonValue::as_string)
            .as_deref(),
        Some("dexrs")
    );
    let caps = init_res.get("capabilities").unwrap();
    assert!(caps.get("tools").is_some());
    assert!(caps.get("resources").is_some());
    assert!(caps.get("prompts").is_some());

    // tools/list: all 32 tools with annotations!
    let tools = by_id(&resps, &JsonValue::int(2))
        .get("result")
        .unwrap()
        .get("tools")
        .unwrap()
        .items();
    assert_eq!(tools.len(), 32);
    let expected_tools = [
        ("open_project", false, true),
        ("list_projects", true, true),
        ("close_project", false, true),
        ("get_apk_info", true, true),
        ("list_packages", true, true),
        ("list_classes", true, true),
        ("get_class_outline", true, true),
        ("decompile_class", true, true),
        ("decompile_method", true, true),
        ("disassemble_method", true, true),
        ("search_symbols", true, true),
        ("search_strings", true, true),
        ("get_xrefs", true, true),
        ("get_call_graph", true, true),
        ("get_type_hierarchy", true, true),
        ("find_fallbacks", true, true),
        ("rename_symbol", false, true),
        ("set_comment", false, true),
        ("get_filters", true, true),
        ("set_filters", false, false),
        ("search_constants", true, true),
        ("find_calls", true, true),
        ("find_call_path", true, true),
        ("import_mappings", false, false),
        ("export_mappings", true, true),
        ("read_archive_entry", true, true),
        ("get_edits", true, true),
        ("resolve_resource", true, true),
        ("eval_method", true, false),
        ("eval_session_open", false, false),
        ("eval_session_call", false, false),
        ("eval_session_close", false, true),
    ];
    for (name, expected_ro, expected_idempotent) in expected_tools {
        let tool = tools
            .iter()
            .find(|t| t.get("name").and_then(JsonValue::as_string).as_deref() == Some(name))
            .unwrap_or_else(|| panic!("missing tool `{name}`"));
        assert!(
            tool.get("inputSchema").is_some(),
            "missing schema on {name}"
        );
        let ann = tool
            .get("annotations")
            .unwrap_or_else(|| panic!("missing annotations on {name}"));
        assert_eq!(
            ann.get("readOnlyHint").and_then(JsonValue::as_bool),
            Some(expected_ro),
            "readOnlyHint mismatch for {name}"
        );
        assert_eq!(
            ann.get("destructiveHint").and_then(JsonValue::as_bool),
            Some(false)
        );
        assert_eq!(
            ann.get("idempotentHint").and_then(JsonValue::as_bool),
            Some(expected_idempotent),
            "idempotentHint mismatch for {name}"
        );
        assert_eq!(
            ann.get("openWorldHint").and_then(JsonValue::as_bool),
            Some(false)
        );
    }

    // Resource templates.
    let templates = by_id(&resps, &JsonValue::int(3))
        .get("result")
        .unwrap()
        .get("resourceTemplates")
        .unwrap()
        .items();
    assert_eq!(templates.len(), 2);
    let tmpl_uris: Vec<String> = templates
        .iter()
        .filter_map(|t| t.get("uriTemplate").and_then(JsonValue::as_string))
        .collect();
    assert!(tmpl_uris.contains(&"dexrs://{project_id}/class/{descriptor}".to_owned()));
    assert!(tmpl_uris.contains(&"dexrs://{project_id}/smali/{descriptor}".to_owned()));

    // Prompts list + get.
    let prompts = by_id(&resps, &JsonValue::int(4))
        .get("result")
        .unwrap()
        .get("prompts")
        .unwrap()
        .items();
    assert_eq!(prompts.len(), 2);
    assert!(
        by_id(&resps, &JsonValue::int(5))
            .get("result")
            .unwrap()
            .get("messages")
            .unwrap()
            .items()[0]
            .get("content")
            .unwrap()
            .get("text")
            .and_then(JsonValue::as_string)
            .unwrap()
            .contains("crypto")
    );
    assert!(
        by_id(&resps, &JsonValue::int(6))
            .get("result")
            .unwrap()
            .get("messages")
            .unwrap()
            .items()[0]
            .get("content")
            .unwrap()
            .get("text")
            .and_then(JsonValue::as_string)
            .unwrap()
            .contains("Lfx/java/interfaces/Impl;->run()V")
    );
    assert_eq!(
        by_id(&resps, &JsonValue::int(7))
            .get("error")
            .unwrap()
            .get("code")
            .and_then(JsonValue::as_i64),
        Some(INVALID_PARAMS)
    );
    assert_eq!(
        by_id(&resps, &JsonValue::str("unk"))
            .get("error")
            .unwrap()
            .get("code")
            .and_then(JsonValue::as_i64),
        Some(METHOD_NOT_FOUND)
    );

    // Concrete resources/list + resources/read (summary, edits, percent-encoded class, dotted class, smali).
    let (is_err, open_payload) = parse_tool_payload(by_id(&resps, &JsonValue::int(8)));
    assert!(!is_err);
    let pid = open_payload
        .get("project_id")
        .and_then(JsonValue::as_string)
        .unwrap();

    let concrete = by_id(&resps, &JsonValue::int(9))
        .get("result")
        .unwrap()
        .get("resources")
        .unwrap()
        .items();
    assert_eq!(concrete.len(), 2);
    let summary_uri = format!("dexrs://{pid}/summary");
    let edits_uri = format!("dexrs://{pid}/edits");
    let uris: Vec<String> = concrete
        .iter()
        .filter_map(|r| r.get("uri").and_then(JsonValue::as_string))
        .collect();
    assert!(uris.contains(&summary_uri));
    assert!(uris.contains(&edits_uri));

    // Session 2 over the SAME manager verifies previous session close did NOT kill ProjectManager!
    let classes = mgr
        .list_classes(
            &dexrs_server::ProjectId::parse(&pid).unwrap(),
            &dexrs_server::ClassFilter::default(),
            10,
            None,
        )
        .unwrap();
    let sample_desc = &classes.items[0].descriptor;
    let sample_dotted = &classes.items[0].printed_name;
    let pct_desc = sample_desc.replace('/', "%2F").replace(';', "%3B");

    let mut read_lines = init_lines("2025-03-26");
    read_lines.push(req_line(
        JsonValue::int(20),
        "resources/read",
        Some(JsonValue::object([("uri", JsonValue::str(&summary_uri))])),
    ));
    read_lines.push(req_line(
        JsonValue::int(21),
        "resources/read",
        Some(JsonValue::object([("uri", JsonValue::str(&edits_uri))])),
    ));
    read_lines.push(req_line(
        JsonValue::int(22),
        "resources/read",
        Some(JsonValue::object([(
            "uri",
            JsonValue::str(&format!("dexrs://{pid}/class/{pct_desc}")),
        )])),
    ));
    read_lines.push(req_line(
        JsonValue::int(23),
        "resources/read",
        Some(JsonValue::object([(
            "uri",
            JsonValue::str(&format!("dexrs://{pid}/class/{sample_dotted}")),
        )])),
    ));
    read_lines.push(req_line(
        JsonValue::int(24),
        "resources/read",
        Some(JsonValue::object([(
            "uri",
            JsonValue::str(&format!("dexrs://{pid}/smali/{pct_desc}")),
        )])),
    ));
    let read_resps = run_ndjson(Arc::clone(&mgr), McpOptions::default(), &read_lines);
    assert_eq!(read_resps.len(), 6);
    for id in 20..=24 {
        let resp = by_id(&read_resps, &JsonValue::int(id));
        let contents = resp.get("result").unwrap().get("contents").unwrap().items();
        assert_eq!(contents.len(), 1);
        let text = contents[0]
            .get("text")
            .and_then(JsonValue::as_string)
            .unwrap();
        assert!(!text.is_empty(), "empty resource at id {id}");
    }
    let smali_text = by_id(&read_resps, &JsonValue::int(24))
        .get("result")
        .unwrap()
        .get("contents")
        .unwrap()
        .items()[0]
        .get("text")
        .and_then(JsonValue::as_string)
        .unwrap();
    assert!(smali_text.contains(".class"));
}

// ---------------------------------------------------------------------------
// 2. End-to-end tool calls across all 18 tools on real DEX fixtures
// ---------------------------------------------------------------------------

#[test]
fn end_to_end_all_18_tools_over_real_dex_fixtures() {
    let tmp = TempDir::new("all18");
    let mgr = Arc::new(ProjectManager::with_defaults(tmp.0.join("cache")).unwrap());

    let interfaces_dex = tmp.0.join("java-interfaces.dex");
    let strings_dex = tmp.0.join("java-strings.dex");
    let kotlin_dex = tmp.0.join("kotlin-basics.dex");
    fs::copy(fixture("java-interfaces.dex"), &interfaces_dex).unwrap();
    fs::copy(fixture("java-strings.dex"), &strings_dex).unwrap();
    fs::copy(fixture("kotlin-basics.dex"), &kotlin_dex).unwrap();

    let sidecar = tmp.0.join("interfaces.dexrs-project.json");

    // Step A: Open java-interfaces.dex and discover a concrete class & method.
    let mut lines = init_lines("2025-03-26");
    lines.push(tool_call_line(
        10,
        "open_project",
        JsonValue::object([
            ("path", JsonValue::str(&interfaces_dex.to_string_lossy())),
            ("project_file", JsonValue::str(&sidecar.to_string_lossy())),
        ]),
    ));
    lines.push(tool_call_line(
        11,
        "list_projects",
        JsonValue::object(std::iter::empty::<(&str, JsonValue)>()),
    ));
    lines.push(tool_call_line(
        12,
        "get_apk_info",
        JsonValue::object([("include_archive_entries", JsonValue::Bool(true))]),
    ));
    lines.push(tool_call_line(
        13,
        "list_packages",
        JsonValue::object([("limit", JsonValue::int(20))]),
    ));
    lines.push(tool_call_line(
        14,
        "list_classes",
        JsonValue::object([("limit", JsonValue::int(50))]),
    ));

    let resps_a = run_ndjson(Arc::clone(&mgr), McpOptions::default(), &lines);
    let (err, open_json) = parse_tool_payload(by_id(&resps_a, &JsonValue::int(10)));
    assert!(!err, "open_project failed: {open_json:?}");
    let pid_iface = open_json
        .get("project_id")
        .and_then(JsonValue::as_string)
        .unwrap();
    assert_eq!(pid_iface.len(), 16);

    let (err, list_json) = parse_tool_payload(by_id(&resps_a, &JsonValue::int(11)));
    assert!(!err);
    assert_eq!(list_json.get("total").and_then(JsonValue::as_u64), Some(1));

    let (err, apk_json) = parse_tool_payload(by_id(&resps_a, &JsonValue::int(12)));
    assert!(!err);
    assert_eq!(apk_json.get("dex_entries").unwrap().items().len(), 1);
    assert!(
        apk_json.get("manifest").is_some_and(JsonValue::is_null),
        "bare DEX get_apk_info should include `manifest: null`"
    );

    let (err, pkg_json) = parse_tool_payload(by_id(&resps_a, &JsonValue::int(13)));
    assert!(!err);
    assert!(!pkg_json.get("items").unwrap().items().is_empty());

    let (err, cls_json) = parse_tool_payload(by_id(&resps_a, &JsonValue::int(14)));
    assert!(!err);
    let class_items = cls_json.get("items").unwrap().items();
    assert!(!class_items.is_empty());

    // Pick a concrete top-level non-interface class with methods from java-interfaces.dex.
    let target_class_item = class_items
        .iter()
        .find(|c| {
            let desc = c
                .get("descriptor")
                .and_then(JsonValue::as_string)
                .unwrap_or_default();
            !desc.contains('$')
                && !c
                    .get("flags")
                    .and_then(JsonValue::as_string)
                    .unwrap_or_default()
                    .contains("interface")
                && c.get("method_count")
                    .and_then(JsonValue::as_u64)
                    .unwrap_or(0)
                    > 0
        })
        .unwrap_or(&class_items[0]);
    let target_class_desc = target_class_item
        .get("descriptor")
        .and_then(JsonValue::as_string)
        .unwrap();
    let target_class_dotted = target_class_item
        .get("printed_name")
        .and_then(JsonValue::as_string)
        .unwrap();

    // Step B: Outline, decompile_class (full + sliced), search_symbols, type_hierarchy, find_fallbacks.
    let mut lines_b = init_lines("2025-03-26");
    lines_b.push(tool_call_line(
        20,
        "get_class_outline",
        JsonValue::object([("class", JsonValue::str(&target_class_dotted))]),
    ));
    lines_b.push(tool_call_line(
        21,
        "decompile_class",
        JsonValue::object([
            ("class", JsonValue::str(&target_class_desc)),
            ("line_start", JsonValue::int(1)),
            ("line_limit", JsonValue::int(3)),
        ]),
    ));
    lines_b.push(tool_call_line(
        22,
        "search_symbols",
        JsonValue::object([
            ("query", JsonValue::str("Interfaces")),
            ("kind", JsonValue::str("all")),
        ]),
    ));
    lines_b.push(tool_call_line(
        23,
        "get_type_hierarchy",
        JsonValue::object([
            ("class", JsonValue::str(&target_class_desc)),
            ("direction", JsonValue::str("both")),
            ("depth", JsonValue::int(4)),
        ]),
    ));

    let resps_b = run_ndjson(Arc::clone(&mgr), McpOptions::default(), &lines_b);
    let (err, outline_json) = parse_tool_payload(by_id(&resps_b, &JsonValue::int(20)));
    assert!(!err, "outline failed: {outline_json:?}");
    assert_eq!(
        outline_json
            .get("descriptor")
            .and_then(JsonValue::as_string)
            .as_deref(),
        Some(target_class_desc.as_str())
    );
    let outline_methods = outline_json.get("methods").unwrap().items();
    assert!(!outline_methods.is_empty());
    let target_method_desc = outline_methods
        .iter()
        .find(|m| {
            m.get("has_code").and_then(JsonValue::as_bool) == Some(true)
                && m.get("name").and_then(JsonValue::as_string).as_deref() != Some("<init>")
                && m.get("name").and_then(JsonValue::as_string).as_deref() != Some("<clinit>")
        })
        .unwrap_or(&outline_methods[0])
        .get("descriptor")
        .and_then(JsonValue::as_string)
        .unwrap();

    // Check decompile_class line slicing.
    let (err, dec_cls) = parse_tool_payload(by_id(&resps_b, &JsonValue::int(21)));
    assert!(!err, "decompile_class failed: {dec_cls:?}");
    let total_lines = dec_cls
        .get("total_lines")
        .and_then(JsonValue::as_u64)
        .unwrap();
    assert!(total_lines >= 3);
    assert_eq!(
        dec_cls.get("line_start").and_then(JsonValue::as_u64),
        Some(1)
    );
    assert_eq!(dec_cls.get("line_end").and_then(JsonValue::as_u64), Some(3));
    if total_lines > 3 {
        assert_eq!(
            dec_cls.get("truncated").and_then(JsonValue::as_bool),
            Some(true)
        );
        assert_eq!(
            dec_cls.get("next_line_start").and_then(JsonValue::as_u64),
            Some(4)
        );
    }
    assert_eq!(
        dec_cls
            .get("code")
            .and_then(JsonValue::as_string)
            .unwrap()
            .lines()
            .count(),
        3
    );

    let (err, sym_json) = parse_tool_payload(by_id(&resps_b, &JsonValue::int(22)));
    assert!(!err);
    assert!(sym_json.get("total").and_then(JsonValue::as_u64).unwrap() > 0);

    let (err, hier_json) = parse_tool_payload(by_id(&resps_b, &JsonValue::int(23)));
    assert!(!err);
    assert_eq!(
        hier_json
            .get("root")
            .unwrap()
            .get("descriptor")
            .and_then(JsonValue::as_string)
            .as_deref(),
        Some(target_class_desc.as_str())
    );
    assert!(hier_json.get("supertypes_total").is_some());
    assert!(hier_json.get("subtypes_total").is_some());
    assert_eq!(
        hier_json.get("truncated").and_then(JsonValue::as_bool),
        Some(false)
    );

    // Run find_fallbacks (`cached` and `all`) after `decompile_class` has warmed the cache.
    let mut lines_fb = init_lines("2025-03-26");
    lines_fb.push(tool_call_line(
        24,
        "find_fallbacks",
        JsonValue::object([("scope", JsonValue::str("cached"))]),
    ));
    lines_fb.push(tool_call_line(
        25,
        "find_fallbacks",
        JsonValue::object([("scope", JsonValue::str("all"))]),
    ));
    let resps_fb = run_ndjson(Arc::clone(&mgr), McpOptions::default(), &lines_fb);
    let (err, fb_cached) = parse_tool_payload(by_id(&resps_fb, &JsonValue::int(24)));
    assert!(!err);
    assert!(
        fb_cached
            .get("scanned_units")
            .and_then(JsonValue::as_u64)
            .unwrap()
            >= 1
    );
    let (err, fb_all) = parse_tool_payload(by_id(&resps_fb, &JsonValue::int(25)));
    assert!(!err);
    assert!(
        fb_all
            .get("scanned_units")
            .and_then(JsonValue::as_u64)
            .unwrap()
            >= 1
    );

    // Step C: decompile_method, disassemble_method (smali + ir), get_xrefs, get_call_graph,
    // rename_symbol (rename + revert), set_comment (set + delete), plus domain errors.
    let mut lines_c = init_lines("2025-03-26");
    lines_c.push(tool_call_line(
        30,
        "decompile_method",
        JsonValue::object([("method", JsonValue::str(&target_method_desc))]),
    ));
    lines_c.push(tool_call_line(
        31,
        "disassemble_method",
        JsonValue::object([
            ("method", JsonValue::str(&target_method_desc)),
            ("format", JsonValue::str("smali")),
        ]),
    ));
    lines_c.push(tool_call_line(
        32,
        "disassemble_method",
        JsonValue::object([
            ("method", JsonValue::str(&target_method_desc)),
            ("format", JsonValue::str("ir")),
        ]),
    ));
    lines_c.push(tool_call_line(
        33,
        "get_xrefs",
        JsonValue::object([
            ("target", JsonValue::str(&target_class_desc)),
            ("direction", JsonValue::str("both")),
        ]),
    ));
    lines_c.push(tool_call_line(
        34,
        "get_call_graph",
        JsonValue::object([
            ("method", JsonValue::str(&target_method_desc)),
            ("direction", JsonValue::str("both")),
            ("depth", JsonValue::int(2)),
            ("max_nodes", JsonValue::int(25)),
        ]),
    ));
    // Rename class -> decompile -> verify -> revert "" -> verify!
    lines_c.push(tool_call_line(
        35,
        "rename_symbol",
        JsonValue::object([
            ("kind", JsonValue::str("class")),
            ("target", JsonValue::str(&target_class_desc)),
            ("new_name", JsonValue::str("McpRenamedClass")),
        ]),
    ));
    lines_c.push(tool_call_line(
        36,
        "decompile_class",
        JsonValue::object([("class", JsonValue::str(&target_class_desc))]),
    ));
    lines_c.push(tool_call_line(
        37,
        "rename_symbol",
        JsonValue::object([
            ("kind", JsonValue::str("class")),
            ("target", JsonValue::str(&target_class_desc)),
            ("new_name", JsonValue::str("")),
        ]),
    ));
    lines_c.push(tool_call_line(
        38,
        "decompile_class",
        JsonValue::object([("class", JsonValue::str(&target_class_desc))]),
    ));
    // Set comment -> verify in outline -> delete "" -> verify deleted!
    lines_c.push(tool_call_line(
        39,
        "set_comment",
        JsonValue::object([
            ("kind", JsonValue::str("class")),
            ("target", JsonValue::str(&target_class_desc)),
            ("text", JsonValue::str("Verified by MCP test")),
        ]),
    ));
    lines_c.push(tool_call_line(
        40,
        "get_class_outline",
        JsonValue::object([("class", JsonValue::str(&target_class_desc))]),
    ));
    lines_c.push(tool_call_line(
        41,
        "set_comment",
        JsonValue::object([
            ("kind", JsonValue::str("class")),
            ("target", JsonValue::str(&target_class_desc)),
            ("text", JsonValue::str("")),
        ]),
    ));
    lines_c.push(tool_call_line(
        42,
        "get_class_outline",
        JsonValue::object([("class", JsonValue::str(&target_class_desc))]),
    ));
    // Domain errors -> isError: true (not JSON-RPC error).
    lines_c.push(tool_call_line(
        43,
        "get_class_outline",
        JsonValue::object([("class", JsonValue::str("Lno/such/Class;"))]),
    ));
    lines_c.push(tool_call_line(
        44,
        "rename_symbol",
        JsonValue::object([
            ("kind", JsonValue::str("class")),
            ("target", JsonValue::str(&target_class_desc)),
            ("new_name", JsonValue::str("class")),
        ]),
    ));

    let resps_c = run_ndjson(Arc::clone(&mgr), McpOptions::default(), &lines_c);

    let (err, dec_m) = parse_tool_payload(by_id(&resps_c, &JsonValue::int(30)));
    assert!(!err, "decompile_method failed: {dec_m:?}");
    assert!(
        !dec_m
            .get("code")
            .and_then(JsonValue::as_string)
            .unwrap()
            .is_empty()
    );

    let (err, smali_m) = parse_tool_payload(by_id(&resps_c, &JsonValue::int(31)));
    assert!(!err);
    assert_eq!(
        smali_m
            .get("format")
            .and_then(JsonValue::as_string)
            .as_deref(),
        Some("smali")
    );
    assert!(
        smali_m
            .get("text")
            .and_then(JsonValue::as_string)
            .unwrap()
            .contains(".method")
    );

    let (err, ir_m) = parse_tool_payload(by_id(&resps_c, &JsonValue::int(32)));
    assert!(!err);
    assert_eq!(
        ir_m.get("format").and_then(JsonValue::as_string).as_deref(),
        Some("ir")
    );
    assert!(
        !ir_m
            .get("text")
            .and_then(JsonValue::as_string)
            .unwrap()
            .trim()
            .is_empty()
    );

    let (err, xref_json) = parse_tool_payload(by_id(&resps_c, &JsonValue::int(33)));
    assert!(!err);
    assert!(xref_json.get("items").is_some());

    let (err, cg_json) = parse_tool_payload(by_id(&resps_c, &JsonValue::int(34)));
    assert!(!err);
    assert!(
        cg_json
            .get("total_nodes")
            .and_then(JsonValue::as_u64)
            .unwrap()
            >= 1
    );

    let (err, ren_ok) = parse_tool_payload(by_id(&resps_c, &JsonValue::int(35)));
    assert!(!err, "rename failed: {ren_ok:?}");
    assert_eq!(
        ren_ok.get("changed").and_then(JsonValue::as_bool),
        Some(true)
    );
    assert_eq!(
        ren_ok.get("reverted").and_then(JsonValue::as_bool),
        Some(false)
    );

    let (err, dec_renamed) = parse_tool_payload(by_id(&resps_c, &JsonValue::int(36)));
    assert!(!err);
    assert!(
        dec_renamed
            .get("code")
            .and_then(JsonValue::as_string)
            .unwrap()
            .contains("McpRenamedClass")
    );

    let (err, rev_ok) = parse_tool_payload(by_id(&resps_c, &JsonValue::int(37)));
    assert!(!err);
    assert_eq!(
        rev_ok.get("reverted").and_then(JsonValue::as_bool),
        Some(true)
    );

    let (err, dec_reverted) = parse_tool_payload(by_id(&resps_c, &JsonValue::int(38)));
    assert!(!err);
    assert!(
        !dec_reverted
            .get("code")
            .and_then(JsonValue::as_string)
            .unwrap()
            .contains("McpRenamedClass")
    );

    let (err, com_set) = parse_tool_payload(by_id(&resps_c, &JsonValue::int(39)));
    assert!(!err);
    assert_eq!(
        com_set.get("deleted").and_then(JsonValue::as_bool),
        Some(false)
    );

    let (err, out_with_com) = parse_tool_payload(by_id(&resps_c, &JsonValue::int(40)));
    assert!(!err);
    assert_eq!(
        out_with_com
            .get("comment")
            .and_then(JsonValue::as_string)
            .as_deref(),
        Some("Verified by MCP test")
    );

    let (err, com_del) = parse_tool_payload(by_id(&resps_c, &JsonValue::int(41)));
    assert!(!err);
    assert_eq!(
        com_del.get("deleted").and_then(JsonValue::as_bool),
        Some(true)
    );

    let (err, out_no_com) = parse_tool_payload(by_id(&resps_c, &JsonValue::int(42)));
    assert!(!err);
    assert!(out_no_com.get("comment").unwrap().is_null());

    // Domain errors returned as `isError: true`.
    let (is_err_missing, _) = parse_tool_payload(by_id(&resps_c, &JsonValue::int(43)));
    assert!(is_err_missing);
    let (is_err_keyword, _) = parse_tool_payload(by_id(&resps_c, &JsonValue::int(44)));
    assert!(is_err_keyword);

    // Step D: Close interfaces project, open java-strings.dex -> search_strings (`contains` + `glob`),
    // then open kotlin-basics.dex with `target: "kotlin"` -> `has_kotlin: true`.
    let mut lines_d = init_lines("2025-03-26");
    lines_d.push(tool_call_line(
        50,
        "close_project",
        JsonValue::object([("project_id", JsonValue::str(&pid_iface))]),
    ));
    lines_d.push(tool_call_line(
        51,
        "open_project",
        JsonValue::object([("path", JsonValue::str(&strings_dex.to_string_lossy()))]),
    ));
    lines_d.push(tool_call_line(
        52,
        "search_strings",
        JsonValue::object([
            ("query", JsonValue::str("plain ascii")),
            ("match_mode", JsonValue::str("contains")),
        ]),
    ));
    lines_d.push(tool_call_line(
        53,
        "search_strings",
        JsonValue::object([
            ("query", JsonValue::str("*plain*ascii*")),
            ("match_mode", JsonValue::str("glob")),
        ]),
    ));
    lines_d.push(tool_call_line(
        54,
        "open_project",
        JsonValue::object([
            ("path", JsonValue::str(&kotlin_dex.to_string_lossy())),
            ("target", JsonValue::str("kotlin")),
        ]),
    ));

    let resps_d = run_ndjson(Arc::clone(&mgr), McpOptions::default(), &lines_d);
    let (err, close_json) = parse_tool_payload(by_id(&resps_d, &JsonValue::int(50)));
    assert!(!err);
    assert_eq!(
        close_json.get("closed").and_then(JsonValue::as_bool),
        Some(true)
    );

    let (err, str_open) = parse_tool_payload(by_id(&resps_d, &JsonValue::int(51)));
    assert!(!err);
    let pid_strings = str_open
        .get("project_id")
        .and_then(JsonValue::as_string)
        .unwrap();

    let (err, s_contains) = parse_tool_payload(by_id(&resps_d, &JsonValue::int(52)));
    assert!(!err);
    let (err, s_glob) = parse_tool_payload(by_id(&resps_d, &JsonValue::int(53)));
    assert!(!err);
    assert_eq!(
        s_contains.get("total").and_then(JsonValue::as_u64),
        s_glob.get("total").and_then(JsonValue::as_u64)
    );
    assert!(
        s_contains.get("total").and_then(JsonValue::as_u64).unwrap() > 0,
        "expected java-strings.dex to contain strings matching `plain ascii`"
    );
    assert!(
        !s_contains.get("items").unwrap().items()[0]
            .get("sites")
            .unwrap()
            .items()
            .is_empty(),
        "expected const-string reference site for `plain ascii`"
    );

    let (err, kt_open) = parse_tool_payload(by_id(&resps_d, &JsonValue::int(54)));
    assert!(!err);
    let pid_kt = kt_open
        .get("project_id")
        .and_then(JsonValue::as_string)
        .unwrap();
    assert_eq!(
        kt_open
            .get("target")
            .and_then(JsonValue::as_string)
            .as_deref(),
        Some("kotlin")
    );
    assert!(
        kt_open
            .get("kotlin_class_count")
            .and_then(JsonValue::as_u64)
            .unwrap()
            > 0
    );

    // Query Kotlin classes explicitly using `project_id` while 2 projects are open!
    let mut lines_e = init_lines("2025-03-26");
    lines_e.push(tool_call_line(
        60,
        "list_classes",
        JsonValue::object([
            ("project_id", JsonValue::str(&pid_kt)),
            ("has_kotlin", JsonValue::Bool(true)),
        ]),
    ));
    lines_e.push(tool_call_line(
        61,
        "close_project",
        JsonValue::object([("project_id", JsonValue::str(&pid_strings))]),
    ));
    lines_e.push(tool_call_line(
        62,
        "close_project",
        JsonValue::object([("project_id", JsonValue::str(&pid_kt))]),
    ));
    let resps_e = run_ndjson(Arc::clone(&mgr), McpOptions::default(), &lines_e);
    let (err, kt_classes) = parse_tool_payload(&resps_e[1]);
    assert!(!err);
    assert!(
        !kt_classes.get("items").unwrap().items().is_empty(),
        "expected Kotlin classes in kotlin-basics.dex"
    );
}

// ---------------------------------------------------------------------------
// 3. Multi-project `project_id` omission ergonomics (0, 1, 2+ projects)
// ---------------------------------------------------------------------------

#[test]
fn project_id_omission_ergonomics_zero_one_and_multiple_projects() {
    let tmp = TempDir::new("ambiguity");
    let mgr = Arc::new(ProjectManager::with_defaults(tmp.0.join("cache")).unwrap());
    let dex_a = tmp.0.join("a.dex");
    let dex_b = tmp.0.join("b.dex");
    fs::copy(fixture("java-interfaces.dex"), &dex_a).unwrap();
    fs::copy(fixture("java-strings.dex"), &dex_b).unwrap();

    let mut lines = init_lines("2025-03-26");
    // 0 open projects -> isError instructing open_project.
    lines.push(tool_call_line(
        10,
        "list_packages",
        JsonValue::object(std::iter::empty::<(&str, JsonValue)>()),
    ));
    // Open 1st project -> omitted project_id auto-selects it.
    lines.push(tool_call_line(
        11,
        "open_project",
        JsonValue::object([("path", JsonValue::str(&dex_a.to_string_lossy()))]),
    ));
    lines.push(tool_call_line(
        12,
        "list_packages",
        JsonValue::object(std::iter::empty::<(&str, JsonValue)>()),
    ));
    // Open 2nd project -> omitted project_id returns isError listing all open projects.
    lines.push(tool_call_line(
        13,
        "open_project",
        JsonValue::object([("path", JsonValue::str(&dex_b.to_string_lossy()))]),
    ));
    lines.push(tool_call_line(
        14,
        "list_packages",
        JsonValue::object(std::iter::empty::<(&str, JsonValue)>()),
    ));

    let resps = run_ndjson(Arc::clone(&mgr), McpOptions::default(), &lines);

    // 0 projects.
    let (is_err_0, payload_0) = parse_tool_payload(&resps[1]);
    assert!(is_err_0);
    assert!(payload_0.as_string().unwrap().contains("open_project"));

    // 1 project auto-selected.
    let (is_err_open1, open1) = parse_tool_payload(&resps[2]);
    assert!(!is_err_open1);
    let pid1 = open1
        .get("project_id")
        .and_then(JsonValue::as_string)
        .unwrap();
    let (is_err_1, pkgs_1) = parse_tool_payload(&resps[3]);
    assert!(!is_err_1);
    assert_eq!(
        pkgs_1
            .get("project_id")
            .and_then(JsonValue::as_string)
            .as_deref(),
        Some(pid1.as_str())
    );

    // 2+ projects -> ambiguous error listing both `{ project_id, input, target }`.
    let (is_err_open2, open2) = parse_tool_payload(&resps[4]);
    assert!(!is_err_open2);
    let pid2 = open2
        .get("project_id")
        .and_then(JsonValue::as_string)
        .unwrap();
    let (is_err_2, ambig) = parse_tool_payload(&resps[5]);
    assert!(is_err_2);
    let open_list = ambig.get("open_projects").unwrap().items();
    assert_eq!(open_list.len(), 2);
    let ids: Vec<String> = open_list
        .iter()
        .filter_map(|p| p.get("project_id").and_then(JsonValue::as_string))
        .collect();
    assert!(ids.contains(&pid1));
    assert!(ids.contains(&pid2));
    for item in open_list {
        assert!(item.get("input").and_then(JsonValue::as_string).is_some());
        assert!(item.get("target").and_then(JsonValue::as_string).is_some());
    }
}

// ---------------------------------------------------------------------------
// 4. Streamable HTTP 2025-03-26 conformance, security, batches, auth, sessions
// ---------------------------------------------------------------------------

#[test]
fn streamable_http_conformance_security_sessions_and_batches() {
    let tmp = TempDir::new("http");
    let mgr = Arc::new(ProjectManager::with_defaults(tmp.0.join("cache")).unwrap());
    let dex_copy = tmp.0.join("interfaces.dex");
    fs::copy(fixture("java-interfaces.dex"), &dex_copy).unwrap();

    // Remote bind refused without both allow_remote and auth_token.
    let remote_addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0);
    assert!(matches!(
        start_http(Arc::clone(&mgr), remote_addr, McpOptions::default()),
        Err(McpError::RemoteBindRefused(_))
    ));
    let remote_no_token = McpOptions {
        allow_remote: true,
        ..McpOptions::default()
    };
    assert!(matches!(
        start_http(Arc::clone(&mgr), remote_addr, remote_no_token),
        Err(McpError::RemoteBindRefused(_))
    ));

    // Start loopback HTTP server on ephemeral port.
    let loopback = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0);
    let handle = start_http(Arc::clone(&mgr), loopback, McpOptions::default()).unwrap();
    let addr = handle.local_addr();
    assert!(addr.port() > 0);

    // 1. initialize -> 200 OK + 32-hex Mcp-Session-Id.
    let init_body = req_line(
        JsonValue::int(1),
        "initialize",
        Some(JsonValue::object([(
            "protocolVersion",
            JsonValue::str("2025-03-26"),
        )])),
    );
    let r_init = http_req(addr, "POST", "/mcp", &[], &init_body);
    assert_eq!(r_init.status, 200);
    let session_id = r_init
        .header("Mcp-Session-Id")
        .expect("Mcp-Session-Id header")
        .to_owned();
    assert_eq!(session_id.len(), 32);
    assert!(
        session_id
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    );
    let init_json = JsonValue::parse(&r_init.body_str()).unwrap();
    assert_eq!(
        init_json
            .get("result")
            .unwrap()
            .get("protocolVersion")
            .and_then(JsonValue::as_string)
            .as_deref(),
        Some("2025-03-26")
    );

    // 2. notifications/initialized -> 202 Accepted (empty body).
    let notif_body = notif_line("notifications/initialized", None);
    let r_notif = http_req(
        addr,
        "POST",
        "/mcp",
        &[
            ("Mcp-Session-Id", &session_id),
            ("MCP-Protocol-Version", "2025-03-26"),
        ],
        &notif_body,
    );
    assert_eq!(r_notif.status, 202);
    assert!(r_notif.body.is_empty());

    // 3. tools/call open_project -> 200 OK with application/json.
    let open_body = tool_call_line(
        2,
        "open_project",
        JsonValue::object([("path", JsonValue::str(&dex_copy.to_string_lossy()))]),
    );
    let r_open = http_req(
        addr,
        "POST",
        "/mcp",
        &[
            ("Mcp-Session-Id", &session_id),
            ("Origin", "http://127.0.0.1:5173"),
        ],
        &open_body,
    );
    assert_eq!(r_open.status, 200);
    assert_eq!(r_open.header("Content-Type"), Some("application/json"));
    let open_rpc = JsonValue::parse(&r_open.body_str()).unwrap();
    let (is_err, open_payload) = parse_tool_payload(&open_rpc);
    assert!(!is_err);
    assert!(open_payload.get("project_id").is_some());

    // 4. Missing session post-init -> 400; unknown session -> 404.
    let ping_body = req_line(JsonValue::int(3), "ping", None);
    let r_no_sess = http_req(addr, "POST", "/mcp", &[], &ping_body);
    assert_eq!(r_no_sess.status, 400);
    let r_bad_sess = http_req(
        addr,
        "POST",
        "/mcp",
        &[("Mcp-Session-Id", "00000000000000000000000000000000")],
        &ping_body,
    );
    assert_eq!(r_bad_sess.status, 404);

    // 5. Unsupported MCP-Protocol-Version -> 400.
    let r_bad_ver = http_req(
        addr,
        "POST",
        "/mcp",
        &[
            ("Mcp-Session-Id", &session_id),
            ("MCP-Protocol-Version", "1999-01-01"),
        ],
        &ping_body,
    );
    assert_eq!(r_bad_ver.status, 400);

    // 6. GET /mcp -> 405 Method Not Allowed with Allow: POST, DELETE.
    let r_get = http_req(addr, "GET", "/mcp", &[], "");
    assert_eq!(r_get.status, 405);
    assert_eq!(r_get.header("Allow"), Some("POST, DELETE"));

    // 7. Non-loopback Host -> 403; non-loopback Origin -> 403.
    let r_bad_host = http_req(
        addr,
        "POST",
        "/mcp",
        &[("Host", "evil.example"), ("Mcp-Session-Id", &session_id)],
        &ping_body,
    );
    assert_eq!(r_bad_host.status, 403);

    let r_bad_origin = http_req(
        addr,
        "POST",
        "/mcp",
        &[
            ("Origin", "http://localhost.evil.example"),
            ("Mcp-Session-Id", &session_id),
        ],
        &ping_body,
    );
    assert_eq!(r_bad_origin.status, 403);

    // 8. Wrong Content-Type -> 415.
    let r_bad_ct = http_req(
        addr,
        "POST",
        "/mcp",
        &[
            ("Content-Type", "text/plain"),
            ("Mcp-Session-Id", &session_id),
        ],
        &ping_body,
    );
    assert_eq!(r_bad_ct.status, 415);

    // 9. JSON-RPC batch array (mixed int/str IDs + notification) -> 200 with 2 responses.
    let batch_ok = format!(
        "[{},{},{}]",
        req_line(JsonValue::int(100), "ping", None),
        notif_line("notifications/initialized", None),
        req_line(JsonValue::str("100"), "ping", None),
    );
    let r_batch = http_req(
        addr,
        "POST",
        "/mcp",
        &[("Mcp-Session-Id", &session_id)],
        &batch_ok,
    );
    assert_eq!(r_batch.status, 200);
    let batch_arr = JsonValue::parse(&r_batch.body_str()).unwrap();
    let items = batch_arr.items();
    assert_eq!(items.len(), 2);
    assert_eq!(items[0].get("id"), Some(&JsonValue::int(100)));
    assert_eq!(items[1].get("id"), Some(&JsonValue::str("100")));

    // 10. Batch > MAX_BATCH_LEN (33) -> 400 with -32600.
    let batch_too_big = format!(
        "[{}]",
        vec![req_line(JsonValue::int(1), "ping", None); MAX_BATCH_LEN + 1].join(",")
    );
    let r_big_batch = http_req(
        addr,
        "POST",
        "/mcp",
        &[("Mcp-Session-Id", &session_id)],
        &batch_too_big,
    );
    assert_eq!(r_big_batch.status, 400);
    let big_err = JsonValue::parse(&r_big_batch.body_str()).unwrap();
    assert_eq!(
        big_err
            .get("error")
            .unwrap()
            .get("code")
            .and_then(JsonValue::as_i64),
        Some(INVALID_REQUEST)
    );

    // 11. DELETE /mcp -> 204 No Content (without Content-Length per RFC 9110 §8.6);
    // subsequent DELETE or POST returns 404.
    let r_del = http_req(
        addr,
        "DELETE",
        "/mcp",
        &[("Mcp-Session-Id", &session_id)],
        "",
    );
    assert_eq!(r_del.status, 204);
    assert!(
        r_del.header("Content-Length").is_none(),
        "204 No Content MUST omit Content-Length header"
    );
    assert!(r_del.body.is_empty());
    let r_del2 = http_req(
        addr,
        "DELETE",
        "/mcp",
        &[("Mcp-Session-Id", &session_id)],
        "",
    );
    assert_eq!(r_del2.status, 404);
    let r_post_deleted = http_req(
        addr,
        "POST",
        "/mcp",
        &[("Mcp-Session-Id", &session_id)],
        &ping_body,
    );
    assert_eq!(r_post_deleted.status, 404);

    // 12. Hostile HTTP oversized Content-Length (> 16 MiB) -> 413; oversized headers (> 16 KiB) -> 431.
    let oversized_len_req = format!(
        "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n",
        addr.port(),
        MAX_FRAME_BYTES + 1
    );
    let r_413 = send_raw_http(addr, oversized_len_req.as_bytes());
    assert_eq!(r_413.status, 413);

    let huge_hdr = format!(
        "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nX-Big: {}\r\n\r\n",
        addr.port(),
        "A".repeat(20 * 1024)
    );
    let r_431 = send_raw_http(addr, huge_hdr.as_bytes());
    assert_eq!(r_431.status, 431);

    handle.join();

    // 13. Auth token enforcement on HTTP (401 without / wrong token, 200 with exact Bearer token).
    let auth_opts = McpOptions {
        auth_token: Some("super-secret-token".to_owned()),
        ..McpOptions::default()
    };
    let auth_handle = start_http(Arc::clone(&mgr), loopback, auth_opts).unwrap();
    let auth_addr = auth_handle.local_addr();

    let r_unauth = http_req(auth_addr, "POST", "/mcp", &[], &init_body);
    assert_eq!(r_unauth.status, 401);
    let r_wrong_tok = http_req(
        auth_addr,
        "POST",
        "/mcp",
        &[("Authorization", "Bearer wrong-token")],
        &init_body,
    );
    assert_eq!(r_wrong_tok.status, 401);
    let r_good_tok = http_req(
        auth_addr,
        "POST",
        "/mcp",
        &[("Authorization", "Bearer super-secret-token")],
        &init_body,
    );
    assert_eq!(r_good_tok.status, 200);

    auth_handle.join();
}

// ---------------------------------------------------------------------------
// 5. Hostile stdio frames, invalid JSON recovery, and cooperative cancellation
// ---------------------------------------------------------------------------

#[test]
fn hostile_stdio_invalid_json_oversized_frame_and_cancellation() {
    let tmp = TempDir::new("hostile");
    let mgr = Arc::new(ProjectManager::with_defaults(tmp.0.join("cache")).unwrap());
    let dex_copy = tmp.0.join("interfaces.dex");
    fs::copy(fixture("java-interfaces.dex"), &dex_copy).unwrap();

    // 1. Invalid JSON -> -32700 parse error, and subsequent valid request still succeeds!
    let mut lines = init_lines("2025-03-26");
    lines.push("{not valid json".to_owned());
    lines.push(req_line(JsonValue::int(99), "ping", None));
    let resps = run_ndjson(Arc::clone(&mgr), McpOptions::default(), &lines);
    assert_eq!(resps.len(), 3);
    assert_eq!(
        resps[1]
            .get("error")
            .unwrap()
            .get("code")
            .and_then(JsonValue::as_i64),
        Some(PARSE_ERROR)
    );
    assert!(resps[1].get("id").unwrap().is_null());
    assert_eq!(resps[2].get("id"), Some(&JsonValue::int(99)));
    assert!(resps[2].get("result").is_some());

    // 2. Hostile oversized NDJSON line (> 16 MiB) -> -32600 error, no panic.
    let mut oversized = vec![b'x'; MAX_FRAME_BYTES + 16];
    oversized.push(b'\n');
    let mut out = Vec::new();
    serve_stream(
        Arc::clone(&mgr),
        McpOptions::default(),
        Cursor::new(oversized),
        &mut out,
    )
    .unwrap();
    let out_str = String::from_utf8(out).unwrap();
    let err_json = JsonValue::parse(out_str.trim()).unwrap();
    assert_eq!(
        err_json
            .get("error")
            .unwrap()
            .get("code")
            .and_then(JsonValue::as_i64),
        Some(INVALID_REQUEST)
    );

    // 3. Cooperative cancellation via `notifications/cancelled`.
    let mut cancel_lines = init_lines("2025-03-26");
    cancel_lines.push(tool_call_line(
        10,
        "open_project",
        JsonValue::object([("path", JsonValue::str(&dex_copy.to_string_lossy()))]),
    ));
    cancel_lines.push(notif_line(
        "notifications/cancelled",
        Some(JsonValue::object([("requestId", JsonValue::int(77))])),
    ));
    cancel_lines.push(tool_call_line(
        77,
        "find_fallbacks",
        JsonValue::object([("scope", JsonValue::str("all"))]),
    ));
    // 4. Schema validation errors -> JSON-RPC -32602 (not domain isError).
    cancel_lines.push(tool_call_line(
        78,
        "unknown_tool_xyz",
        JsonValue::object(std::iter::empty::<(&str, JsonValue)>()),
    ));
    cancel_lines.push(tool_call_line(
        79,
        "list_packages",
        JsonValue::object([("limit", JsonValue::str("not-an-integer"))]),
    ));
    // 5. Stdio batch array + oversized batch (> 32).
    cancel_lines.push(format!(
        "[{},{}]",
        req_line(JsonValue::int(80), "ping", None),
        req_line(JsonValue::str("80"), "ping", None)
    ));
    cancel_lines.push(format!(
        "[{}]",
        vec![req_line(JsonValue::int(1), "ping", None); MAX_BATCH_LEN + 1].join(",")
    ));

    let cancel_resps = run_ndjson(Arc::clone(&mgr), McpOptions::default(), &cancel_lines);
    assert_eq!(cancel_resps.len(), 7);
    let r77 = by_id(&cancel_resps, &JsonValue::int(77));
    let (is_err, payload) = parse_tool_payload(r77);
    assert!(is_err, "cancelled tool call should return isError: true");
    assert!(
        payload
            .as_string()
            .unwrap()
            .to_lowercase()
            .contains("cancel"),
        "expected cancel message, got {payload:?}"
    );
    assert_eq!(
        by_id(&cancel_resps, &JsonValue::int(78))
            .get("error")
            .unwrap()
            .get("code")
            .and_then(JsonValue::as_i64),
        Some(INVALID_PARAMS)
    );
    assert_eq!(
        by_id(&cancel_resps, &JsonValue::int(79))
            .get("error")
            .unwrap()
            .get("code")
            .and_then(JsonValue::as_i64),
        Some(INVALID_PARAMS)
    );
    assert_eq!(cancel_resps[5].items().len(), 2);
    assert_eq!(
        cancel_resps[5].items()[0].get("id"),
        Some(&JsonValue::int(80))
    );
    assert_eq!(
        cancel_resps[5].items()[1].get("id"),
        Some(&JsonValue::str("80"))
    );
    assert_eq!(
        cancel_resps[6]
            .get("error")
            .unwrap()
            .get("code")
            .and_then(JsonValue::as_i64),
        Some(INVALID_REQUEST)
    );
}

#[test]
fn mcp_options_defaults_initial_spec_and_http_session_eviction_and_chunked() {
    let defaults = McpOptions::default();
    assert!(defaults.initial_spec.is_none());
    assert_eq!(defaults.max_sessions, 64);
    assert_eq!(defaults.session_ttl_secs, 1800);
    assert_eq!(defaults.max_concurrent_http, 32);
    assert!(!defaults.allow_remote);
    assert!(defaults.auth_token.is_none());

    let tmp = TempDir::new("http-evict");
    let mgr = Arc::new(ProjectManager::with_defaults(tmp.0.join("cache")).unwrap());
    let dex_copy = tmp.0.join("interfaces.dex");
    fs::copy(fixture("java-interfaces.dex"), &dex_copy).unwrap();

    let opts = McpOptions {
        initial_spec: Some(dexrs_server::ProjectSpec::new(&dex_copy)),
        max_sessions: 2,
        ..McpOptions::default()
    };

    let loopback = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0);
    let handle = start_http(Arc::clone(&mgr), loopback, opts).unwrap();
    let addr = handle.local_addr();

    // Create 3 sessions when max_sessions == 2 -> session 1 gets evicted.
    let init_body = req_line(
        JsonValue::int(1),
        "initialize",
        Some(JsonValue::object([(
            "protocolVersion",
            JsonValue::str("2025-03-26"),
        )])),
    );
    let s1 = http_req(addr, "POST", "/mcp", &[], &init_body)
        .header("Mcp-Session-Id")
        .unwrap()
        .to_owned();
    let s2 = http_req(addr, "POST", "/mcp", &[], &init_body)
        .header("Mcp-Session-Id")
        .unwrap()
        .to_owned();
    let s3 = http_req(addr, "POST", "/mcp", &[], &init_body)
        .header("Mcp-Session-Id")
        .unwrap()
        .to_owned();

    let list_body = tool_call_line(
        2,
        "list_projects",
        JsonValue::object(std::iter::empty::<(&str, JsonValue)>()),
    );
    assert_eq!(
        http_req(addr, "POST", "/mcp", &[("Mcp-Session-Id", &s1)], &list_body).status,
        404
    );
    let r2 = http_req(addr, "POST", "/mcp", &[("Mcp-Session-Id", &s2)], &list_body);
    assert_eq!(r2.status, 200);
    let (is_err, payload) = parse_tool_payload(&JsonValue::parse(&r2.body_str()).unwrap());
    assert!(!is_err);
    assert_eq!(
        payload.get("total").and_then(JsonValue::as_u64),
        Some(1),
        "initial_spec should have pre-opened the project"
    );

    // Chunked transfer encoding works cleanly on POST /mcp.
    let ping_body = req_line(JsonValue::int(9), "ping", None);
    let chunked_raw = format!(
        "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nContent-Type: application/json\r\nTransfer-Encoding: chunked\r\nMcp-Session-Id: {s3}\r\n\r\n{:x}\r\n{ping_body}\r\n0\r\n\r\n",
        addr.port(),
        ping_body.len()
    );
    let r_chunked = send_raw_http(addr, chunked_raw.as_bytes());
    assert_eq!(r_chunked.status, 200);
    let chunked_json = JsonValue::parse(&r_chunked.body_str()).unwrap();
    assert_eq!(chunked_json.get("id"), Some(&JsonValue::int(9)));

    handle.join();
}

// ---------------------------------------------------------------------------
// 6. Review-D3 security, framing, hierarchy cap, schema & cancellation regressions
// ---------------------------------------------------------------------------

#[test]
fn http_security_and_framing_regressions() {
    let tmp = TempDir::new("http-regressions");
    let mgr = Arc::new(ProjectManager::with_defaults(tmp.0.join("cache")).unwrap());
    let loopback = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0);

    // max_sessions == 1 so we can prove failed `initialize` does NOT insert or evict.
    let opts = McpOptions {
        max_sessions: 1,
        ..McpOptions::default()
    };
    let handle = start_http(Arc::clone(&mgr), loopback, opts).unwrap();
    let addr = handle.local_addr();

    let init_ok_body = req_line(
        JsonValue::int(1),
        "initialize",
        Some(JsonValue::object([(
            "protocolVersion",
            JsonValue::str("2025-03-26"),
        )])),
    );
    let r_init = http_req(addr, "POST", "/mcp", &[], &init_ok_body);
    assert_eq!(r_init.status, 200);
    let sid = r_init
        .header("Mcp-Session-Id")
        .expect("Mcp-Session-Id header")
        .to_owned();

    // 1. Failed `initialize` (invalid protocolVersion type -> -32602) MUST NOT mint a session
    //    or evict the active session.
    let bad_init_body = req_line(
        JsonValue::int(2),
        "initialize",
        Some(JsonValue::object([(
            "protocolVersion",
            JsonValue::int(123),
        )])),
    );
    let r_bad_init = http_req(addr, "POST", "/mcp", &[], &bad_init_body);
    assert_eq!(r_bad_init.status, 200);
    assert!(
        r_bad_init.header("Mcp-Session-Id").is_none(),
        "failed initialize must not emit Mcp-Session-Id"
    );
    let bad_init_json = JsonValue::parse(&r_bad_init.body_str()).unwrap();
    assert_eq!(
        bad_init_json
            .get("error")
            .unwrap()
            .get("code")
            .and_then(JsonValue::as_i64),
        Some(INVALID_PARAMS)
    );
    // Existing session must still be live (not evicted by failed initialize).
    let ping_body = req_line(JsonValue::int(3), "ping", None);
    let r_still_alive = http_req(
        addr,
        "POST",
        "/mcp",
        &[("Mcp-Session-Id", &sid)],
        &ping_body,
    );
    assert_eq!(r_still_alive.status, 200);

    // 2. Duplicate Host and duplicate Origin headers -> 400 Bad Request.
    let dup_host_raw = format!(
        "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{0}\r\nHost: 127.0.0.1:{0}\r\nContent-Type: application/json\r\nMcp-Session-Id: {sid}\r\nContent-Length: {1}\r\n\r\n{ping_body}",
        addr.port(),
        ping_body.len()
    );
    assert_eq!(send_raw_http(addr, dup_host_raw.as_bytes()).status, 400);

    let dup_origin_raw = format!(
        "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{0}\r\nOrigin: http://127.0.0.1:5173\r\nOrigin: http://127.0.0.1:5173\r\nContent-Type: application/json\r\nMcp-Session-Id: {sid}\r\nContent-Length: {1}\r\n\r\n{ping_body}",
        addr.port(),
        ping_body.len()
    );
    assert_eq!(send_raw_http(addr, dup_origin_raw.as_bytes()).status, 400);

    // Duplicate Mcp-Session-Id / Content-Type / MCP-Protocol-Version -> 400 Bad Request.
    let dup_sess_raw = format!(
        "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{0}\r\nContent-Type: application/json\r\nMcp-Session-Id: {sid}\r\nMcp-Session-Id: {sid}\r\nContent-Length: {1}\r\n\r\n{ping_body}",
        addr.port(),
        ping_body.len()
    );
    assert_eq!(send_raw_http(addr, dup_sess_raw.as_bytes()).status, 400);

    // 3. Header-name whitespace (RFC 9112 §5.1) and bare LF in header block -> 400 Bad Request.
    let ws_before_colon = format!(
        "POST /mcp HTTP/1.1\r\nHost : 127.0.0.1:{0}\r\nContent-Type: application/json\r\nContent-Length: {1}\r\n\r\n{ping_body}",
        addr.port(),
        ping_body.len()
    );
    assert_eq!(send_raw_http(addr, ws_before_colon.as_bytes()).status, 400);

    let leading_ws_name = format!(
        "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{0}\r\n X-Smuggled: 1\r\nContent-Type: application/json\r\nContent-Length: {1}\r\n\r\n{ping_body}",
        addr.port(),
        ping_body.len()
    );
    assert_eq!(send_raw_http(addr, leading_ws_name.as_bytes()).status, 400);

    let bare_lf_header = format!(
        "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{0}\nX-Bare: 1\r\nContent-Type: application/json\r\nContent-Length: {1}\r\n\r\n{ping_body}",
        addr.port(),
        ping_body.len()
    );
    assert_eq!(send_raw_http(addr, bare_lf_header.as_bytes()).status, 400);

    // 4. Chunked `+10` size, bare-LF chunk size, and chunk-size hex overflow rejections.
    let chunk_plus_raw = format!(
        "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nContent-Type: application/json\r\nTransfer-Encoding: chunked\r\nMcp-Session-Id: {sid}\r\n\r\n+10\r\n0123456789abcdef\r\n0\r\n\r\n",
        addr.port()
    );
    assert_eq!(send_raw_http(addr, chunk_plus_raw.as_bytes()).status, 400);

    let chunk_bare_lf_raw = format!(
        "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nContent-Type: application/json\r\nTransfer-Encoding: chunked\r\nMcp-Session-Id: {sid}\r\n\r\n4\n{{}}\r\n\r\n0\r\n\r\n",
        addr.port()
    );
    assert_eq!(
        send_raw_http(addr, chunk_bare_lf_raw.as_bytes()).status,
        400
    );

    let chunk_overflow_raw = format!(
        "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nContent-Type: application/json\r\nTransfer-Encoding: chunked\r\nMcp-Session-Id: {sid}\r\n\r\nffffffffffffffffffffffffffff\r\n",
        addr.port()
    );
    assert_eq!(
        send_raw_http(addr, chunk_overflow_raw.as_bytes()).status,
        413
    );

    // 5. DELETE -> 204 No Content MUST omit Content-Length header.
    let r_del = http_req(addr, "DELETE", "/mcp", &[("Mcp-Session-Id", &sid)], "");
    assert_eq!(r_del.status, 204);
    assert!(r_del.header("Content-Length").is_none());
    assert!(r_del.body.is_empty());

    handle.join();

    // 6. Pre-auth 401 MUST reject before reading body bytes (even when Content-Length is huge
    //    and the client sends ZERO body bytes while keeping the TCP stream open).
    let auth_opts = McpOptions {
        auth_token: Some("secret-bearer".to_owned()),
        ..McpOptions::default()
    };
    let auth_handle = start_http(Arc::clone(&mgr), loopback, auth_opts).unwrap();
    let auth_addr = auth_handle.local_addr();

    let mut stream = TcpStream::connect_timeout(&auth_addr, Duration::from_secs(5)).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    stream
        .set_write_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    let head_only = format!(
        "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nContent-Type: application/json\r\nExpect: 100-continue\r\nContent-Length: 1048576\r\n\r\n",
        auth_addr.port()
    );
    stream.write_all(head_only.as_bytes()).unwrap();
    stream.flush().unwrap();
    // Do NOT send any body bytes and do NOT shutdown write half; server must immediately reply 401!
    let mut resp_bytes = Vec::new();
    stream.read_to_end(&mut resp_bytes).unwrap();
    let resp_text = String::from_utf8_lossy(&resp_bytes);
    assert!(
        resp_text.starts_with("HTTP/1.1 401 "),
        "expected immediate 401 without reading body, got: {resp_text:?}"
    );
    assert!(
        !resp_text.contains("100 Continue"),
        "server must not emit 100 Continue before auth check"
    );

    auth_handle.join();
}

#[test]
fn mcp_tool_schema_hierarchy_cap_and_cancellation_regressions() {
    let tmp = TempDir::new("tool-regressions");
    let mgr = Arc::new(ProjectManager::with_defaults(tmp.0.join("cache")).unwrap());
    let dex_copy = tmp.0.join("interfaces.dex");
    fs::copy(fixture("java-interfaces.dex"), &dex_copy).unwrap();

    let mut lines = init_lines("2025-03-26");
    lines.push(tool_call_line(
        10,
        "open_project",
        JsonValue::object([("path", JsonValue::str(&dex_copy.to_string_lossy()))]),
    ));
    // 1. Unknown tool argument keys -> JSON-RPC -32602 (additionalProperties: false).
    lines.push(tool_call_line(
        11,
        "list_projects",
        JsonValue::object([("unexpected_key", JsonValue::Bool(true))]),
    ));
    lines.push(tool_call_line(
        12,
        "list_packages",
        JsonValue::object([("bogus_param", JsonValue::int(42))]),
    ));
    // 2. get_type_hierarchy `max_nodes` cap on java.lang.Object (has multiple subtypes in fixture).
    lines.push(tool_call_line(
        13,
        "get_type_hierarchy",
        JsonValue::object([
            ("class", JsonValue::str("Ljava/lang/Object;")),
            ("direction", JsonValue::str("subtypes")),
            ("depth", JsonValue::int(4)),
            ("max_nodes", JsonValue::int(1)),
        ]),
    ));
    // 3. Batch-embedded `notifications/cancelled` cancelling a subsequent request.
    lines.push(format!(
        "[{}]",
        notif_line(
            "notifications/cancelled",
            Some(JsonValue::object([("requestId", JsonValue::int(14))])),
        )
    ));
    lines.push(tool_call_line(
        14,
        "find_fallbacks",
        JsonValue::object([("scope", JsonValue::str("all"))]),
    ));

    let resps = run_ndjson(Arc::clone(&mgr), McpOptions::default(), &lines);
    let (err, open_payload) = parse_tool_payload(by_id(&resps, &JsonValue::int(10)));
    assert!(!err);
    let pid = open_payload
        .get("project_id")
        .and_then(JsonValue::as_string)
        .unwrap();

    // Unknown argument keys rejected with -32602.
    assert_eq!(
        by_id(&resps, &JsonValue::int(11))
            .get("error")
            .unwrap()
            .get("code")
            .and_then(JsonValue::as_i64),
        Some(INVALID_PARAMS)
    );
    assert_eq!(
        by_id(&resps, &JsonValue::int(12))
            .get("error")
            .unwrap()
            .get("code")
            .and_then(JsonValue::as_i64),
        Some(INVALID_PARAMS)
    );

    // get_type_hierarchy capped at max_nodes == 1.
    let (err, hier) = parse_tool_payload(by_id(&resps, &JsonValue::int(13)));
    assert!(!err, "get_type_hierarchy failed: {hier:?}");
    let subtypes = hier.get("subtypes").unwrap().items();
    let subtypes_total = hier
        .get("subtypes_total")
        .and_then(JsonValue::as_u64)
        .unwrap();
    assert!(
        subtypes_total >= 2,
        "expected java.lang.Object to have >= 2 subtypes in java-interfaces.dex, got {subtypes_total}"
    );
    assert_eq!(subtypes.len(), 1);
    assert_eq!(
        hier.get("truncated").and_then(JsonValue::as_bool),
        Some(true)
    );

    // Batch-embedded cancellation took effect on request 14.
    let (is_err_14, payload_14) = parse_tool_payload(by_id(&resps, &JsonValue::int(14)));
    assert!(is_err_14);
    assert!(
        payload_14
            .as_string()
            .unwrap()
            .to_lowercase()
            .contains("cancel"),
        "expected cancel message for batch-cancelled request 14, got {payload_14:?}"
    );

    // 4. `resources/read` cancellation maps `ProjectError::Cancelled` to REQUEST_CANCELLED (-32800).
    let classes = mgr
        .list_classes(
            &dexrs_server::ProjectId::parse(&pid).unwrap(),
            &dexrs_server::ClassFilter::default(),
            5,
            None,
        )
        .unwrap();
    let sample_dotted = &classes.items[0].printed_name;

    let mut res_cancel_lines = init_lines("2025-03-26");
    res_cancel_lines.push(notif_line(
        "notifications/cancelled",
        Some(JsonValue::object([("requestId", JsonValue::int(55))])),
    ));
    res_cancel_lines.push(req_line(
        JsonValue::int(55),
        "resources/read",
        Some(JsonValue::object([(
            "uri",
            JsonValue::str(&format!("dexrs://{pid}/class/{sample_dotted}")),
        )])),
    ));
    let res_cancel_resps = run_ndjson(Arc::clone(&mgr), McpOptions::default(), &res_cancel_lines);
    let r55 = by_id(&res_cancel_resps, &JsonValue::int(55));
    assert_eq!(
        r55.get("error")
            .unwrap()
            .get("code")
            .and_then(JsonValue::as_i64),
        Some(REQUEST_CANCELLED)
    );
}

// ---------------------------------------------------------------------------
// 7. Phase 5 Wave 2 (D6): manifest, filters, constants, calls, call paths, mappings
// ---------------------------------------------------------------------------

/// Builds a minimal valid binary `AndroidManifest.xml` (AXML) with `<manifest package="...">`.
fn minimal_manifest_axml(package: &str) -> Vec<u8> {
    const RES_STRING_POOL_TYPE: u16 = 0x0001;
    const RES_XML_TYPE: u16 = 0x0003;
    const RES_XML_START_ELEMENT_TYPE: u16 = 0x0102;
    const RES_XML_END_ELEMENT_TYPE: u16 = 0x0103;
    const NO_INDEX: u32 = 0xFFFF_FFFF;
    const TYPE_STRING: u8 = 0x03;

    let push_hdr = |buf: &mut Vec<u8>, ty: u16, hdr: u16, size: u32| {
        buf.extend_from_slice(&ty.to_le_bytes());
        buf.extend_from_slice(&hdr.to_le_bytes());
        buf.extend_from_slice(&size.to_le_bytes());
    };

    // String pool: 0="manifest", 1="package", 2=<package>
    let strings = ["manifest", "package", package];
    let mut offsets = Vec::with_capacity(strings.len());
    let mut pool_data = Vec::new();
    for s in strings {
        offsets.push(pool_data.len() as u32);
        let units: Vec<u16> = s.encode_utf16().collect();
        pool_data.extend_from_slice(&(units.len() as u16).to_le_bytes());
        for u in units {
            pool_data.extend_from_slice(&u.to_le_bytes());
        }
        pool_data.extend_from_slice(&0u16.to_le_bytes());
    }
    while pool_data.len() % 4 != 0 {
        pool_data.push(0);
    }
    let pool_hdr: u16 = 28;
    let strings_start = u32::from(pool_hdr) + (strings.len() as u32) * 4;
    let pool_total = strings_start + pool_data.len() as u32;
    let mut pool_chunk = Vec::with_capacity(pool_total as usize);
    push_hdr(&mut pool_chunk, RES_STRING_POOL_TYPE, pool_hdr, pool_total);
    pool_chunk.extend_from_slice(&(strings.len() as u32).to_le_bytes());
    pool_chunk.extend_from_slice(&0u32.to_le_bytes()); // style_count
    pool_chunk.extend_from_slice(&0u32.to_le_bytes()); // flags (UTF-16)
    pool_chunk.extend_from_slice(&strings_start.to_le_bytes());
    pool_chunk.extend_from_slice(&0u32.to_le_bytes()); // styles_start
    for off in offsets {
        pool_chunk.extend_from_slice(&off.to_le_bytes());
    }
    pool_chunk.extend_from_slice(&pool_data);

    // Start <manifest package="<package>">
    let start_total: u32 = 16 + 20 + 20;
    let mut start_chunk = Vec::with_capacity(start_total as usize);
    push_hdr(
        &mut start_chunk,
        RES_XML_START_ELEMENT_TYPE,
        16,
        start_total,
    );
    start_chunk.extend_from_slice(&1u32.to_le_bytes()); // line
    start_chunk.extend_from_slice(&NO_INDEX.to_le_bytes()); // comment
    start_chunk.extend_from_slice(&NO_INDEX.to_le_bytes()); // ns
    start_chunk.extend_from_slice(&0u32.to_le_bytes()); // name = "manifest"
    start_chunk.extend_from_slice(&20u16.to_le_bytes()); // attr_start
    start_chunk.extend_from_slice(&20u16.to_le_bytes()); // attr_size
    start_chunk.extend_from_slice(&1u16.to_le_bytes()); // attr_count
    start_chunk.extend_from_slice(&0u16.to_le_bytes()); // id_index
    start_chunk.extend_from_slice(&0u16.to_le_bytes()); // class_index
    start_chunk.extend_from_slice(&0u16.to_le_bytes()); // style_index
    // Attribute: package="<package>"
    start_chunk.extend_from_slice(&NO_INDEX.to_le_bytes()); // ns
    start_chunk.extend_from_slice(&1u32.to_le_bytes()); // name = "package"
    start_chunk.extend_from_slice(&2u32.to_le_bytes()); // raw_value = <package>
    start_chunk.extend_from_slice(&8u16.to_le_bytes()); // Res_value.size
    start_chunk.push(0); // res0
    start_chunk.push(TYPE_STRING);
    start_chunk.extend_from_slice(&2u32.to_le_bytes()); // data = <package>

    // End </manifest>
    let end_total: u32 = 16 + 8;
    let mut end_chunk = Vec::with_capacity(end_total as usize);
    push_hdr(&mut end_chunk, RES_XML_END_ELEMENT_TYPE, 16, end_total);
    end_chunk.extend_from_slice(&1u32.to_le_bytes());
    end_chunk.extend_from_slice(&NO_INDEX.to_le_bytes());
    end_chunk.extend_from_slice(&NO_INDEX.to_le_bytes());
    end_chunk.extend_from_slice(&0u32.to_le_bytes());

    let total = (8 + pool_chunk.len() + start_chunk.len() + end_chunk.len()) as u32;
    let mut out = Vec::with_capacity(total as usize);
    push_hdr(&mut out, RES_XML_TYPE, 8, total);
    out.extend_from_slice(&pool_chunk);
    out.extend_from_slice(&start_chunk);
    out.extend_from_slice(&end_chunk);
    out
}

#[test]
fn d6_filters_manifest_and_ignore_filters_across_search_and_list_tools() {
    let tmp = TempDir::new("d6-filters");
    let mgr = Arc::new(ProjectManager::with_defaults(tmp.0.join("cache")).unwrap());

    // Build an unpacked APK directory with two packages (`fx.java.invoke` & `fx.java.strings`)
    // and a valid binary `AndroidManifest.xml` declaring package `fx.java.invoke`.
    let unpacked = tmp.0.join("unpacked_apk");
    fs::create_dir_all(&unpacked).unwrap();
    fs::copy(fixture("java-invoke.dex"), unpacked.join("classes.dex")).unwrap();
    fs::copy(fixture("java-strings.dex"), unpacked.join("classes2.dex")).unwrap();
    fs::write(
        unpacked.join("AndroidManifest.xml"),
        minimal_manifest_axml("fx.java.invoke"),
    )
    .unwrap();

    // Step 1: open unpacked APK dir, check get_apk_info manifest + initial get_filters.
    let mut lines_1 = init_lines("2025-03-26");
    lines_1.push(tool_call_line(
        10,
        "open_project",
        JsonValue::object([("path", JsonValue::str(&unpacked.to_string_lossy()))]),
    ));
    lines_1.push(tool_call_line(
        11,
        "get_apk_info",
        JsonValue::object(std::iter::empty::<(&str, JsonValue)>()),
    ));
    lines_1.push(tool_call_line(
        12,
        "get_filters",
        JsonValue::object(std::iter::empty::<(&str, JsonValue)>()),
    ));
    let resps_1 = run_ndjson(Arc::clone(&mgr), McpOptions::default(), &lines_1);

    let (err, _) = parse_tool_payload(by_id(&resps_1, &JsonValue::int(10)));
    assert!(!err);

    // Check get_apk_info manifest + existing fields.
    let (err, apk_info) = parse_tool_payload(by_id(&resps_1, &JsonValue::int(11)));
    assert!(!err, "get_apk_info failed: {apk_info:?}");
    assert_eq!(apk_info.get("dex_entries").unwrap().items().len(), 2);
    let manifest = apk_info.get("manifest").unwrap();
    assert!(!manifest.is_null(), "expected decoded manifest JSON");
    assert_eq!(
        manifest
            .get("package")
            .and_then(JsonValue::as_string)
            .as_deref(),
        Some("fx.java.invoke")
    );

    // Check initial get_filters.
    let (err, f_init) = parse_tool_payload(by_id(&resps_1, &JsonValue::int(12)));
    assert!(!err, "get_filters failed: {f_init:?}");
    assert_eq!(
        f_init.get("mode").and_then(JsonValue::as_string).as_deref(),
        Some("unfiltered")
    );
    assert_eq!(
        f_init
            .get("app_package")
            .and_then(JsonValue::as_string)
            .as_deref(),
        Some("fx.java.invoke")
    );
    let presets = f_init.get("builtin_presets").unwrap().items();
    assert_eq!(presets.len(), 5);
    assert!(presets.iter().all(|p| {
        p.get("active").and_then(JsonValue::as_bool) == Some(false)
            && p.get("id").and_then(JsonValue::as_string).is_some()
            && p.get("description")
                .and_then(JsonValue::as_string)
                .is_some()
    }));

    // Step 2: Exclude `fx.java.strings` via add_exclude_package.
    let mut lines_2 = init_lines("2025-03-26");
    lines_2.push(tool_call_line(
        13,
        "set_filters",
        JsonValue::object([("add_exclude_package", JsonValue::str("fx.java.strings"))]),
    ));
    let resps_2 = run_ndjson(Arc::clone(&mgr), McpOptions::default(), &lines_2);
    let (err, f_excl) = parse_tool_payload(by_id(&resps_2, &JsonValue::int(13)));
    assert!(!err, "set_filters add_exclude_package failed: {f_excl:?}");
    assert_eq!(
        f_excl.get("mode").and_then(JsonValue::as_string).as_deref(),
        Some("exclude_only")
    );
    assert!(
        f_excl
            .get("stats")
            .unwrap()
            .get("hidden_classes")
            .and_then(JsonValue::as_u64)
            .unwrap()
            > 0
    );

    // Step 3: Verify list_packages, list_classes, search_symbols, search_strings filtered vs ignore_filters.
    let mut lines_3 = init_lines("2025-03-26");
    lines_3.push(tool_call_line(
        14,
        "list_packages",
        JsonValue::object(std::iter::empty::<(&str, JsonValue)>()),
    ));
    lines_3.push(tool_call_line(
        15,
        "list_packages",
        JsonValue::object([("ignore_filters", JsonValue::Bool(true))]),
    ));
    lines_3.push(tool_call_line(
        16,
        "list_classes",
        JsonValue::object([("package", JsonValue::str("fx.java.strings"))]),
    ));
    lines_3.push(tool_call_line(
        17,
        "list_classes",
        JsonValue::object([
            ("package", JsonValue::str("fx.java.strings")),
            ("ignore_filters", JsonValue::Bool(true)),
        ]),
    ));
    lines_3.push(tool_call_line(
        18,
        "search_symbols",
        JsonValue::object([("query", JsonValue::str("Strings"))]),
    ));
    lines_3.push(tool_call_line(
        19,
        "search_symbols",
        JsonValue::object([
            ("query", JsonValue::str("Strings")),
            ("ignore_filters", JsonValue::Bool(true)),
        ]),
    ));
    lines_3.push(tool_call_line(
        20,
        "search_strings",
        JsonValue::object([("query", JsonValue::str("plain ascii"))]),
    ));
    lines_3.push(tool_call_line(
        21,
        "search_strings",
        JsonValue::object([
            ("query", JsonValue::str("plain ascii")),
            ("ignore_filters", JsonValue::Bool(true)),
        ]),
    ));
    let resps_3 = run_ndjson(Arc::clone(&mgr), McpOptions::default(), &lines_3);

    // list_packages filtered vs ignore_filters.
    let (err, pkgs_filt) = parse_tool_payload(by_id(&resps_3, &JsonValue::int(14)));
    assert!(!err);
    let filt_pkg_names: Vec<String> = pkgs_filt
        .get("items")
        .unwrap()
        .items()
        .iter()
        .filter_map(|p| p.get("name").and_then(JsonValue::as_string))
        .collect();
    assert!(filt_pkg_names.contains(&"fx.java.invoke".to_owned()));
    assert!(!filt_pkg_names.contains(&"fx.java.strings".to_owned()));

    let (err, pkgs_all) = parse_tool_payload(by_id(&resps_3, &JsonValue::int(15)));
    assert!(!err);
    let all_pkg_names: Vec<String> = pkgs_all
        .get("items")
        .unwrap()
        .items()
        .iter()
        .filter_map(|p| p.get("name").and_then(JsonValue::as_string))
        .collect();
    assert!(all_pkg_names.contains(&"fx.java.invoke".to_owned()));
    assert!(all_pkg_names.contains(&"fx.java.strings".to_owned()));

    // list_classes filtered vs ignore_filters.
    let (err, cls_filt) = parse_tool_payload(by_id(&resps_3, &JsonValue::int(16)));
    assert!(!err);
    assert_eq!(cls_filt.get("total").and_then(JsonValue::as_u64), Some(0));
    let (err, cls_all) = parse_tool_payload(by_id(&resps_3, &JsonValue::int(17)));
    assert!(!err);
    assert!(cls_all.get("total").and_then(JsonValue::as_u64).unwrap() > 0);

    // search_symbols filtered vs ignore_filters.
    let (err, sym_filt) = parse_tool_payload(by_id(&resps_3, &JsonValue::int(18)));
    assert!(!err);
    assert_eq!(sym_filt.get("total").and_then(JsonValue::as_u64), Some(0));
    let (err, sym_all) = parse_tool_payload(by_id(&resps_3, &JsonValue::int(19)));
    assert!(!err);
    assert!(sym_all.get("total").and_then(JsonValue::as_u64).unwrap() > 0);

    // search_strings filtered vs ignore_filters.
    let (err, str_filt) = parse_tool_payload(by_id(&resps_3, &JsonValue::int(20)));
    assert!(!err);
    assert_eq!(str_filt.get("total").and_then(JsonValue::as_u64), Some(0));
    let (err, str_all) = parse_tool_payload(by_id(&resps_3, &JsonValue::int(21)));
    assert!(!err);
    assert!(str_all.get("total").and_then(JsonValue::as_u64).unwrap() > 0);

    // Step 4: Toggle preset `app_only` on, then off, then reset.
    let mut lines_4 = init_lines("2025-03-26");
    lines_4.push(tool_call_line(
        22,
        "set_filters",
        JsonValue::object([("toggle_preset", JsonValue::str("app_only"))]),
    ));
    let resps_4 = run_ndjson(Arc::clone(&mgr), McpOptions::default(), &lines_4);
    let (err, f_tog_on) = parse_tool_payload(by_id(&resps_4, &JsonValue::int(22)));
    assert!(!err, "toggle_preset on failed: {f_tog_on:?}");
    let app_only_on = f_tog_on
        .get("builtin_presets")
        .unwrap()
        .items()
        .iter()
        .find(|p| p.get("id").and_then(JsonValue::as_string).as_deref() == Some("app_only"))
        .unwrap();
    assert_eq!(
        app_only_on.get("active").and_then(JsonValue::as_bool),
        Some(true)
    );
    assert_eq!(
        f_tog_on
            .get("mode")
            .and_then(JsonValue::as_string)
            .as_deref(),
        Some("include_and_exclude")
    );

    let mut lines_5 = init_lines("2025-03-26");
    lines_5.push(tool_call_line(
        23,
        "set_filters",
        JsonValue::object([("toggle_preset", JsonValue::str("app_only"))]),
    ));
    let resps_5 = run_ndjson(Arc::clone(&mgr), McpOptions::default(), &lines_5);
    let (err, f_tog_off) = parse_tool_payload(by_id(&resps_5, &JsonValue::int(23)));
    assert!(!err);
    let app_only_off = f_tog_off
        .get("builtin_presets")
        .unwrap()
        .items()
        .iter()
        .find(|p| p.get("id").and_then(JsonValue::as_string).as_deref() == Some("app_only"))
        .unwrap();
    assert_eq!(
        app_only_off.get("active").and_then(JsonValue::as_bool),
        Some(false)
    );

    let mut lines_6 = init_lines("2025-03-26");
    lines_6.push(tool_call_line(
        24,
        "set_filters",
        JsonValue::object([("reset", JsonValue::Bool(true))]),
    ));
    let resps_6 = run_ndjson(Arc::clone(&mgr), McpOptions::default(), &lines_6);
    let (err, f_reset) = parse_tool_payload(by_id(&resps_6, &JsonValue::int(24)));
    assert!(!err, "reset failed: {f_reset:?}");
    assert_eq!(
        f_reset
            .get("mode")
            .and_then(JsonValue::as_string)
            .as_deref(),
        Some("unfiltered")
    );
    assert_eq!(
        f_reset
            .get("stats")
            .unwrap()
            .get("hidden_classes")
            .and_then(JsonValue::as_u64),
        Some(0)
    );
    assert!(
        !f_reset
            .get("config")
            .unwrap()
            .get("history")
            .unwrap()
            .items()
            .is_empty(),
        "reset must preserve filter history"
    );

    let mut lines_7 = init_lines("2025-03-26");
    lines_7.push(tool_call_line(
        25,
        "list_packages",
        JsonValue::object(std::iter::empty::<(&str, JsonValue)>()),
    ));
    let resps_7 = run_ndjson(Arc::clone(&mgr), McpOptions::default(), &lines_7);
    let (err, pkgs_after_reset) = parse_tool_payload(by_id(&resps_7, &JsonValue::int(25)));
    assert!(!err);
    assert_eq!(
        pkgs_after_reset.get("items").unwrap().items().len(),
        all_pkg_names.len()
    );
}

#[test]
fn d6_search_constants_int_hex_range_float_and_bytes() {
    let tmp = TempDir::new("d6-constants");
    let mgr = Arc::new(ProjectManager::with_defaults(tmp.0.join("cache")).unwrap());

    // Combine java-arith.dex, java-switches.dex, and java-arrays.dex in one unpacked dir.
    let unpacked = tmp.0.join("const_dir");
    fs::create_dir_all(&unpacked).unwrap();
    fs::copy(fixture("java-arith.dex"), unpacked.join("classes.dex")).unwrap();
    fs::copy(fixture("java-switches.dex"), unpacked.join("classes2.dex")).unwrap();
    fs::copy(fixture("java-arrays.dex"), unpacked.join("classes3.dex")).unwrap();

    let mut lines = init_lines("2025-03-26");
    lines.push(tool_call_line(
        10,
        "open_project",
        JsonValue::object([("path", JsonValue::str(&unpacked.to_string_lossy()))]),
    ));
    // 1. Integer value (JSON int) -> 0x5555 AluLiteral in java-arith.dex.
    lines.push(tool_call_line(
        11,
        "search_constants",
        JsonValue::object([("value", JsonValue::int(0x5555))]),
    ));
    // 2. Integer value (hex string) -> same matches as JSON int.
    lines.push(tool_call_line(
        12,
        "search_constants",
        JsonValue::object([("value", JsonValue::str("0x5555"))]),
    ));
    // 3. Negative string value -> -1000 SwitchKey in java-switches.dex.
    lines.push(tool_call_line(
        13,
        "search_constants",
        JsonValue::object([("value", JsonValue::str("-1000"))]),
    ));
    // 4. Integer range [min, max] -> matches -1000 and 500 in java-switches.dex.
    lines.push(tool_call_line(
        14,
        "search_constants",
        JsonValue::object([
            ("min", JsonValue::str("-1000")),
            ("max", JsonValue::int(500)),
            ("limit", JsonValue::int(100)),
        ]),
    ));
    // 5. Byte sequence via hex -> fillBytes() payload [01 fe 03 7f 80 00 2a] in java-arrays.dex.
    lines.push(tool_call_line(
        15,
        "search_constants",
        JsonValue::object([("hex", JsonValue::str("7f 80 00 2a"))]),
    ));
    // 6. Float32 query -> 1.5f in java-arrays.dex / java-arith.dex.
    lines.push(tool_call_line(
        16,
        "search_constants",
        JsonValue::object([("float32", JsonValue::Number("1.5".to_owned()))]),
    ));
    // 7. Validation errors: missing query mode -> -32602; ambiguous mode -> -32602; bad hex -> isError.
    lines.push(tool_call_line(
        17,
        "search_constants",
        JsonValue::object(std::iter::empty::<(&str, JsonValue)>()),
    ));
    lines.push(tool_call_line(
        18,
        "search_constants",
        JsonValue::object([
            ("value", JsonValue::int(1)),
            ("hex", JsonValue::str("deadbeef")),
        ]),
    ));
    lines.push(tool_call_line(
        19,
        "search_constants",
        JsonValue::object([("hex", JsonValue::str("zzzz"))]),
    ));

    let resps = run_ndjson(Arc::clone(&mgr), McpOptions::default(), &lines);

    let (err, _) = parse_tool_payload(by_id(&resps, &JsonValue::int(10)));
    assert!(!err);

    // Integer vs hex string match identically.
    let (err, r_int) = parse_tool_payload(by_id(&resps, &JsonValue::int(11)));
    assert!(!err, "search_constants int failed: {r_int:?}");
    let (err, r_hex_int) = parse_tool_payload(by_id(&resps, &JsonValue::int(12)));
    assert!(!err, "search_constants hex string failed: {r_hex_int:?}");
    assert_eq!(
        r_int.get("total").and_then(JsonValue::as_u64),
        r_hex_int.get("total").and_then(JsonValue::as_u64)
    );
    assert!(
        r_int.get("items").unwrap().items().iter().any(|m| m
            .get("kind")
            .and_then(JsonValue::as_string)
            .as_deref()
            == Some("alu_literal")
            && m.get("offset").and_then(JsonValue::as_string).is_some()
            && m.get("member_descriptor")
                .and_then(JsonValue::as_string)
                .is_some()),
        "expected alu_literal hit for 0x5555, got {r_int:?}"
    );

    // Negative string "-1000" -> switch_key.
    let (err, r_neg) = parse_tool_payload(by_id(&resps, &JsonValue::int(13)));
    assert!(!err, "search_constants -1000 failed: {r_neg:?}");
    assert!(
        r_neg.get("items").unwrap().items().iter().any(|m| m
            .get("kind")
            .and_then(JsonValue::as_string)
            .as_deref()
            == Some("switch_key")),
        "expected switch_key hit for -1000, got {r_neg:?}"
    );

    // IntRange [-1000, 500].
    let (err, r_range) = parse_tool_payload(by_id(&resps, &JsonValue::int(14)));
    assert!(!err, "search_constants range failed: {r_range:?}");
    assert!(r_range.get("total").and_then(JsonValue::as_u64).unwrap() >= 2);

    // Byte sequence in fill-array-data payload.
    let (err, r_bytes) = parse_tool_payload(by_id(&resps, &JsonValue::int(15)));
    assert!(!err, "search_constants hex failed: {r_bytes:?}");
    let byte_items = r_bytes.get("items").unwrap().items();
    assert!(!byte_items.is_empty(), "expected byte array hit");
    assert!(
        byte_items.iter().any(|m| {
            m.get("kind").and_then(JsonValue::as_string).as_deref() == Some("array_data")
                && m.get("byte_offset").and_then(JsonValue::as_u64) == Some(3)
        }),
        "expected array_data match at byte_offset 3, got {r_bytes:?}"
    );

    // Float32 match.
    let (err, r_f32) = parse_tool_payload(by_id(&resps, &JsonValue::int(16)));
    assert!(!err, "search_constants float32 failed: {r_f32:?}");
    assert!(r_f32.get("total").and_then(JsonValue::as_u64).unwrap() >= 1);

    // Missing / ambiguous -> -32602; malformed hex -> isError: true.
    assert_eq!(
        by_id(&resps, &JsonValue::int(17))
            .get("error")
            .unwrap()
            .get("code")
            .and_then(JsonValue::as_i64),
        Some(INVALID_PARAMS)
    );
    assert_eq!(
        by_id(&resps, &JsonValue::int(18))
            .get("error")
            .unwrap()
            .get("code")
            .and_then(JsonValue::as_i64),
        Some(INVALID_PARAMS)
    );
    let (is_err_hex, _) = parse_tool_payload(by_id(&resps, &JsonValue::int(19)));
    assert!(is_err_hex);
}

#[test]
fn d6_find_calls_and_find_call_path() {
    let tmp = TempDir::new("d6-calls");
    let mgr = Arc::new(ProjectManager::with_defaults(tmp.0.join("cache")).unwrap());

    let unpacked = tmp.0.join("calls_dir");
    fs::create_dir_all(&unpacked).unwrap();
    fs::copy(fixture("java-interfaces.dex"), unpacked.join("classes.dex")).unwrap();
    fs::copy(fixture("java-strings.dex"), unpacked.join("classes2.dex")).unwrap();

    // Step 1: open project and run find_calls (external JDK method, defined method, empty error).
    let mut lines = init_lines("2025-03-26");
    lines.push(tool_call_line(
        10,
        "open_project",
        JsonValue::object([("path", JsonValue::str(&unpacked.to_string_lossy()))]),
    ));
    // External framework API call: StringBuilder.append.
    lines.push(tool_call_line(
        11,
        "find_calls",
        JsonValue::object([
            ("class_pattern", JsonValue::str("StringBuilder")),
            ("method_pattern", JsonValue::str("append")),
        ]),
    ));
    // Defined package call: methods in `fx.java.interfaces`.
    lines.push(tool_call_line(
        12,
        "find_calls",
        JsonValue::object([("class_pattern", JsonValue::str("fx.java.interfaces"))]),
    ));
    // Missing all patterns -> tool_err (isError: true).
    lines.push(tool_call_line(
        13,
        "find_calls",
        JsonValue::object(std::iter::empty::<(&str, JsonValue)>()),
    ));

    let resps = run_ndjson(Arc::clone(&mgr), McpOptions::default(), &lines);
    let (err, _) = parse_tool_payload(by_id(&resps, &JsonValue::int(10)));
    assert!(!err);

    let (err, ext_calls) = parse_tool_payload(by_id(&resps, &JsonValue::int(11)));
    assert!(!err, "find_calls external failed: {ext_calls:?}");
    assert!(
        ext_calls
            .get("matched_targets")
            .and_then(JsonValue::as_u64)
            .unwrap()
            >= 1
    );
    let ext_items = ext_calls.get("items").unwrap().items();
    assert!(!ext_items.is_empty());
    let first_ext = &ext_items[0];
    let ext_caller = first_ext
        .get("caller_descriptor")
        .and_then(JsonValue::as_string)
        .unwrap();
    let ext_callee = first_ext
        .get("callee_descriptor")
        .and_then(JsonValue::as_string)
        .unwrap();
    assert!(ext_callee.contains("StringBuilder"));
    assert!(
        first_ext
            .get("offset")
            .and_then(JsonValue::as_string)
            .is_some()
    );
    assert!(
        first_ext
            .get("invoke_kind")
            .and_then(JsonValue::as_string)
            .is_some()
    );

    let (err, def_calls) = parse_tool_payload(by_id(&resps, &JsonValue::int(12)));
    assert!(!err, "find_calls defined failed: {def_calls:?}");
    let def_items = def_calls.get("items").unwrap().items();
    assert!(!def_items.is_empty());
    let def_caller = def_items[0]
        .get("caller_descriptor")
        .and_then(JsonValue::as_string)
        .unwrap();
    let def_callee = def_items[0]
        .get("callee_descriptor")
        .and_then(JsonValue::as_string)
        .unwrap();

    let (is_err_empty, _) = parse_tool_payload(by_id(&resps, &JsonValue::int(13)));
    assert!(
        is_err_empty,
        "empty find_calls patterns must return isError"
    );

    // Step 2: find_call_path — direct (string args), array args, unreachable, and unknown endpoint.
    let mut path_lines = init_lines("2025-03-26");
    path_lines.push(tool_call_line(
        20,
        "find_call_path",
        JsonValue::object([
            ("from", JsonValue::str(&ext_caller)),
            ("to", JsonValue::str(&ext_callee)),
        ]),
    ));
    path_lines.push(tool_call_line(
        21,
        "find_call_path",
        JsonValue::object([
            ("from", JsonValue::strs([&def_caller])),
            ("to", JsonValue::strs([&def_callee])),
            ("max_depth", JsonValue::int(4)),
            ("max_paths", JsonValue::int(2)),
        ]),
    ));
    // Unreachable: external StringBuilder.append never calls back into `def_caller`.
    path_lines.push(tool_call_line(
        22,
        "find_call_path",
        JsonValue::object([
            ("from", JsonValue::str(&ext_callee)),
            ("to", JsonValue::str(&def_caller)),
            ("max_depth", JsonValue::int(4)),
        ]),
    ));
    // Non-existent endpoint -> isError: true.
    path_lines.push(tool_call_line(
        23,
        "find_call_path",
        JsonValue::object([
            ("from", JsonValue::str("Lno/such/Cls;->foo()V")),
            ("to", JsonValue::str(&ext_callee)),
        ]),
    ));

    let path_resps = run_ndjson(Arc::clone(&mgr), McpOptions::default(), &path_lines);

    let (err, p_ext) = parse_tool_payload(by_id(&path_resps, &JsonValue::int(20)));
    assert!(!err, "find_call_path direct failed: {p_ext:?}");
    let paths_ext = p_ext.get("paths").unwrap().items();
    assert_eq!(paths_ext.len(), 1);
    assert_eq!(
        paths_ext[0].get("depth").and_then(JsonValue::as_u64),
        Some(1)
    );
    let steps = paths_ext[0].get("steps").unwrap().items();
    assert_eq!(steps.len(), 1);
    assert_eq!(
        steps[0]
            .get("caller_descriptor")
            .and_then(JsonValue::as_string)
            .as_deref(),
        Some(ext_caller.as_str())
    );
    assert_eq!(
        steps[0]
            .get("callee_descriptor")
            .and_then(JsonValue::as_string)
            .as_deref(),
        Some(ext_callee.as_str())
    );
    assert!(
        p_ext
            .get("visited_nodes")
            .and_then(JsonValue::as_u64)
            .unwrap()
            >= 1
    );

    let (err, p_def) = parse_tool_payload(by_id(&path_resps, &JsonValue::int(21)));
    assert!(!err, "find_call_path array args failed: {p_def:?}");
    assert!(!p_def.get("paths").unwrap().items().is_empty());

    let (err, p_unreach) = parse_tool_payload(by_id(&path_resps, &JsonValue::int(22)));
    assert!(
        !err,
        "unreachable find_call_path should not error: {p_unreach:?}"
    );
    assert!(p_unreach.get("paths").unwrap().items().is_empty());

    let (is_err_missing, _) = parse_tool_payload(by_id(&path_resps, &JsonValue::int(23)));
    assert!(is_err_missing);
}

#[test]
fn d6_import_and_export_mappings_round_trip() {
    let tmp = TempDir::new("d6-mappings");
    let mgr = Arc::new(ProjectManager::with_defaults(tmp.0.join("cache")).unwrap());
    let dex_copy = tmp.0.join("interfaces.dex");
    fs::copy(fixture("java-interfaces.dex"), &dex_copy).unwrap();
    let sidecar = tmp.0.join("mappings.dexrs-project.json");

    // Step 1: open project and pick a real class + non-ctor method.
    let mut lines_a = init_lines("2025-03-26");
    lines_a.push(tool_call_line(
        10,
        "open_project",
        JsonValue::object([
            ("path", JsonValue::str(&dex_copy.to_string_lossy())),
            ("project_file", JsonValue::str(&sidecar.to_string_lossy())),
        ]),
    ));
    lines_a.push(tool_call_line(
        11,
        "list_classes",
        JsonValue::object([("limit", JsonValue::int(50))]),
    ));
    let resps_a = run_ndjson(Arc::clone(&mgr), McpOptions::default(), &lines_a);
    let (err, _) = parse_tool_payload(by_id(&resps_a, &JsonValue::int(10)));
    assert!(!err);
    let (err, cls_json) = parse_tool_payload(by_id(&resps_a, &JsonValue::int(11)));
    assert!(!err);
    let target_cls = cls_json
        .get("items")
        .unwrap()
        .items()
        .iter()
        .find(|c| {
            let desc = c
                .get("descriptor")
                .and_then(JsonValue::as_string)
                .unwrap_or_default();
            !desc.contains('$')
                && c.get("method_count")
                    .and_then(JsonValue::as_u64)
                    .unwrap_or(0)
                    > 0
        })
        .unwrap();
    let cls_desc = target_cls
        .get("descriptor")
        .and_then(JsonValue::as_string)
        .unwrap();
    let cls_dotted = target_cls
        .get("printed_name")
        .and_then(JsonValue::as_string)
        .unwrap();

    // Get outline + warm Level-2 plan so import_mappings reports affected files.
    let mut lines_out = init_lines("2025-03-26");
    lines_out.push(tool_call_line(
        12,
        "get_class_outline",
        JsonValue::object([("class", JsonValue::str(&cls_desc))]),
    ));
    lines_out.push(tool_call_line(
        13,
        "decompile_class",
        JsonValue::object([("class", JsonValue::str(&cls_desc))]),
    ));
    let resps_out = run_ndjson(Arc::clone(&mgr), McpOptions::default(), &lines_out);
    let (err, outline) = parse_tool_payload(by_id(&resps_out, &JsonValue::int(12)));
    assert!(!err);
    let (err, _) = parse_tool_payload(by_id(&resps_out, &JsonValue::int(13)));
    assert!(!err);
    let target_m = outline
        .get("methods")
        .unwrap()
        .items()
        .iter()
        .find(|m| {
            let name = m
                .get("name")
                .and_then(JsonValue::as_string)
                .unwrap_or_default();
            name != "<init>" && name != "<clinit>"
        })
        .unwrap();
    let method_name = target_m.get("name").and_then(JsonValue::as_string).unwrap();
    let method_proto = target_m
        .get("proto")
        .and_then(JsonValue::as_string)
        .unwrap();

    // JOBF format: `c <dotted> = NewClass` and `m <dotted>.<method><proto> = newMethod`
    let jobf_content = format!(
        "c {cls_dotted} = MappedClassAlpha\nm {cls_dotted}.{method_name}{method_proto} = mappedMethodBeta\n"
    );

    // Step 2: import inline JOBF, then export as proguard / tiny2 / jobf and verify decompile.
    let mut lines_imp = init_lines("2025-03-26");
    lines_imp.push(tool_call_line(
        20,
        "import_mappings",
        JsonValue::object([
            ("content", JsonValue::str(&jobf_content)),
            ("format", JsonValue::str("auto")),
        ]),
    ));
    let resps_imp = run_ndjson(Arc::clone(&mgr), McpOptions::default(), &lines_imp);
    let (err, imp) = parse_tool_payload(by_id(&resps_imp, &JsonValue::int(20)));
    assert!(!err, "import_mappings failed: {imp:?}");
    assert_eq!(imp.get("changed").and_then(JsonValue::as_bool), Some(true));
    assert!(imp.get("revision").and_then(JsonValue::as_u64).unwrap() >= 1);
    assert!(
        imp.get("affected_file_count")
            .and_then(JsonValue::as_u64)
            .unwrap()
            >= 1
    );
    let report = imp.get("report").unwrap();
    assert_eq!(
        report.get("classes_applied").and_then(JsonValue::as_u64),
        Some(1)
    );
    assert_eq!(
        report.get("methods_applied").and_then(JsonValue::as_u64),
        Some(1)
    );

    let mut lines_b = init_lines("2025-03-26");
    lines_b.push(tool_call_line(
        21,
        "export_mappings",
        JsonValue::object([("format", JsonValue::str("proguard"))]),
    ));
    lines_b.push(tool_call_line(
        22,
        "export_mappings",
        JsonValue::object([("format", JsonValue::str("tiny2"))]),
    ));
    lines_b.push(tool_call_line(
        23,
        "export_mappings",
        JsonValue::object([("format", JsonValue::str("jobf"))]),
    ));
    lines_b.push(tool_call_line(
        24,
        "decompile_class",
        JsonValue::object([("class", JsonValue::str(&cls_desc))]),
    ));
    // Validation errors: neither path nor content -> -32602; both -> -32602; missing file -> isError.
    lines_b.push(tool_call_line(
        25,
        "import_mappings",
        JsonValue::object(std::iter::empty::<(&str, JsonValue)>()),
    ));
    lines_b.push(tool_call_line(
        26,
        "import_mappings",
        JsonValue::object([
            ("path", JsonValue::str("/tmp/a.txt")),
            ("content", JsonValue::str("c a.B = C\n")),
        ]),
    ));
    lines_b.push(tool_call_line(
        27,
        "import_mappings",
        JsonValue::object([("path", JsonValue::str("/nonexistent/path/mapping.txt"))]),
    ));

    let resps_b = run_ndjson(Arc::clone(&mgr), McpOptions::default(), &lines_b);

    let (err, exp_pg) = parse_tool_payload(by_id(&resps_b, &JsonValue::int(21)));
    assert!(!err, "export proguard failed: {exp_pg:?}");
    assert_eq!(
        exp_pg
            .get("format")
            .and_then(JsonValue::as_string)
            .as_deref(),
        Some("proguard")
    );
    let pg_text = exp_pg
        .get("content")
        .and_then(JsonValue::as_string)
        .unwrap();
    assert!(pg_text.contains("MappedClassAlpha"));
    assert!(pg_text.contains("mappedMethodBeta"));

    let (err, exp_tiny) = parse_tool_payload(by_id(&resps_b, &JsonValue::int(22)));
    assert!(!err, "export tiny2 failed: {exp_tiny:?}");
    assert_eq!(
        exp_tiny
            .get("format")
            .and_then(JsonValue::as_string)
            .as_deref(),
        Some("tiny_v2")
    );
    let tiny_text = exp_tiny
        .get("content")
        .and_then(JsonValue::as_string)
        .unwrap();
    assert!(tiny_text.starts_with("tiny\t2\t0\t"));
    assert!(tiny_text.contains("MappedClassAlpha"));

    let (err, exp_jobf) = parse_tool_payload(by_id(&resps_b, &JsonValue::int(23)));
    assert!(!err, "export jobf failed: {exp_jobf:?}");
    let jobf_out = exp_jobf
        .get("content")
        .and_then(JsonValue::as_string)
        .unwrap();
    assert!(jobf_out.contains("MappedClassAlpha"));
    assert!(jobf_out.contains("mappedMethodBeta"));

    let (err, dec) = parse_tool_payload(by_id(&resps_b, &JsonValue::int(24)));
    assert!(!err);
    let code = dec.get("code").and_then(JsonValue::as_string).unwrap();
    assert!(code.contains("MappedClassAlpha"));
    assert!(code.contains("mappedMethodBeta"));

    // Validation checks.
    assert_eq!(
        by_id(&resps_b, &JsonValue::int(25))
            .get("error")
            .unwrap()
            .get("code")
            .and_then(JsonValue::as_i64),
        Some(INVALID_PARAMS)
    );
    assert_eq!(
        by_id(&resps_b, &JsonValue::int(26))
            .get("error")
            .unwrap()
            .get("code")
            .and_then(JsonValue::as_i64),
        Some(INVALID_PARAMS)
    );
    let (is_err_missing_file, _) = parse_tool_payload(by_id(&resps_b, &JsonValue::int(27)));
    assert!(is_err_missing_file);

    // Step 3: Round-trip file-based import (`path` + `overwrite: true`) with renamed ProGuard file!
    let updated_pg = pg_text.replace("MappedClassAlpha", "FileImportedClassGamma");
    let map_file = tmp.0.join("mapping.txt");
    fs::write(&map_file, &updated_pg).unwrap();

    let mut lines_c1 = init_lines("2025-03-26");
    lines_c1.push(tool_call_line(
        30,
        "import_mappings",
        JsonValue::object([
            ("path", JsonValue::str(&map_file.to_string_lossy())),
            ("format", JsonValue::str("proguard")),
            ("overwrite", JsonValue::Bool(true)),
        ]),
    ));
    let resps_c1 = run_ndjson(Arc::clone(&mgr), McpOptions::default(), &lines_c1);
    let (err, imp_file) = parse_tool_payload(by_id(&resps_c1, &JsonValue::int(30)));
    assert!(!err, "file import_mappings failed: {imp_file:?}");
    assert_eq!(
        imp_file.get("changed").and_then(JsonValue::as_bool),
        Some(true)
    );

    let mut lines_c2 = init_lines("2025-03-26");
    lines_c2.push(tool_call_line(
        31,
        "export_mappings",
        JsonValue::object(std::iter::empty::<(&str, JsonValue)>()),
    ));
    let resps_c2 = run_ndjson(Arc::clone(&mgr), McpOptions::default(), &lines_c2);
    let (err, exp_after) = parse_tool_payload(by_id(&resps_c2, &JsonValue::int(31)));
    assert!(!err);
    let content_after = exp_after
        .get("content")
        .and_then(JsonValue::as_string)
        .unwrap();
    assert!(content_after.contains("FileImportedClassGamma"));
}

#[test]
fn d6_polish_regex_strings_read_archive_entry_get_edits_and_target_override() {
    let tmp = TempDir::new("mcp_d6_polish");
    let mgr = Arc::new(ProjectManager::with_defaults(tmp.0.join("cache")).unwrap());

    let unpacked = tmp.0.join("unpacked_polish");
    fs::create_dir_all(unpacked.join("assets")).unwrap();
    fs::copy(fixture("kotlin-basics.dex"), unpacked.join("classes.dex")).unwrap();
    fs::write(
        unpacked.join("AndroidManifest.xml"),
        minimal_manifest_axml("com.example.polish"),
    )
    .unwrap();
    fs::write(
        unpacked.join("assets/config.json"),
        br#"{"endpoint":"https://api.example.test/v1","debug":false}"#,
    )
    .unwrap();
    fs::write(unpacked.join("assets/blob.bin"), [0xdeu8, 0xad, 0xbe, 0xef]).unwrap();
    fs::write(tmp.0.join("secret_outside.txt"), b"should-never-escape").unwrap();

    let summary = mgr
        .open_project(dexrs_server::ProjectSpec::new(&unpacked))
        .unwrap();

    // 1. Add a comment and read it back via `get_edits` tool.
    let classes = mgr
        .list_classes(&summary.id, &dexrs_server::ClassFilter::default(), 50, None)
        .unwrap();
    let sample_cls = classes.items[0].descriptor.to_string();

    let mut lines = init_lines("2025-03-26");
    lines.push(tool_call_line(
        10,
        "set_comment",
        JsonValue::object([
            ("kind", JsonValue::str("class")),
            ("target", JsonValue::str(&sample_cls)),
            ("text", JsonValue::str("analyst note via MCP")),
        ]),
    ));
    lines.push(tool_call_line(
        11,
        "get_edits",
        JsonValue::object(std::iter::empty::<(&str, JsonValue)>()),
    ));
    // 2. Regex string search (valid + invalid regex).
    lines.push(tool_call_line(
        12,
        "search_strings",
        JsonValue::object([
            ("query", JsonValue::str("^[A-Za-z]+$")),
            ("match_mode", JsonValue::str("regex")),
            ("limit", JsonValue::int(20)),
        ]),
    ));
    lines.push(tool_call_line(
        13,
        "search_strings",
        JsonValue::object([
            ("query", JsonValue::str("[unclosed")),
            ("match_mode", JsonValue::str("regex")),
        ]),
    ));
    // 3. read_archive_entry: auto UTF-8 asset, auto AXML manifest, hex binary, traversal rejected.
    lines.push(tool_call_line(
        14,
        "read_archive_entry",
        JsonValue::object([("entry", JsonValue::str("assets/config.json"))]),
    ));
    lines.push(tool_call_line(
        15,
        "read_archive_entry",
        JsonValue::object([("entry", JsonValue::str("AndroidManifest.xml"))]),
    ));
    lines.push(tool_call_line(
        16,
        "read_archive_entry",
        JsonValue::object([
            ("entry", JsonValue::str("assets/blob.bin")),
            ("encoding", JsonValue::str("hex")),
        ]),
    ));
    lines.push(tool_call_line(
        17,
        "read_archive_entry",
        JsonValue::object([("entry", JsonValue::str("../secret_outside.txt"))]),
    ));
    // 4. Seamless on-the-fly Kotlin target override on a Java project!
    lines.push(tool_call_line(
        18,
        "decompile_class",
        JsonValue::object([
            ("class", JsonValue::str(&sample_cls)),
            ("target", JsonValue::str("kotlin")),
        ]),
    ));

    let resps = run_ndjson(Arc::clone(&mgr), McpOptions::default(), &lines);

    let (err, edits_res) = parse_tool_payload(by_id(&resps, &JsonValue::int(11)));
    assert!(!err, "get_edits failed: {edits_res:?}");
    let cls_comments = edits_res
        .get("edits")
        .unwrap()
        .get("comments")
        .unwrap()
        .get("classes")
        .unwrap();
    assert_eq!(
        cls_comments
            .get(&sample_cls)
            .and_then(JsonValue::as_string)
            .as_deref(),
        Some("analyst note via MCP")
    );

    let (err, re_ok) = parse_tool_payload(by_id(&resps, &JsonValue::int(12)));
    assert!(!err, "regex search_strings failed: {re_ok:?}");
    assert!(
        re_ok.get("total").and_then(JsonValue::as_u64).unwrap_or(0) > 0,
        "expected regex matches on kotlin-basics.dex"
    );

    let (is_err, _) = parse_tool_payload(by_id(&resps, &JsonValue::int(13)));
    assert!(is_err, "invalid regex must return actionable tool error");

    let (err, asset_res) = parse_tool_payload(by_id(&resps, &JsonValue::int(14)));
    assert!(!err, "read_archive_entry UTF-8 failed: {asset_res:?}");
    assert_eq!(
        asset_res
            .get("encoding")
            .and_then(JsonValue::as_string)
            .as_deref(),
        Some("utf8")
    );
    assert!(
        asset_res
            .get("content")
            .and_then(JsonValue::as_string)
            .unwrap()
            .contains("api.example.test")
    );

    let (err, xml_res) = parse_tool_payload(by_id(&resps, &JsonValue::int(15)));
    assert!(!err, "read_archive_entry AXML failed: {xml_res:?}");
    assert_eq!(
        xml_res
            .get("encoding")
            .and_then(JsonValue::as_string)
            .as_deref(),
        Some("axml")
    );
    let xml_text = xml_res
        .get("content")
        .and_then(JsonValue::as_string)
        .unwrap();
    assert!(xml_text.contains("<manifest"));
    assert!(xml_text.contains("com.example.polish"));

    let (err, hex_res) = parse_tool_payload(by_id(&resps, &JsonValue::int(16)));
    assert!(!err, "read_archive_entry hex failed: {hex_res:?}");
    assert_eq!(
        hex_res
            .get("content")
            .and_then(JsonValue::as_string)
            .as_deref(),
        Some("deadbeef")
    );

    let (is_traversal_err, _) = parse_tool_payload(by_id(&resps, &JsonValue::int(17)));
    assert!(
        is_traversal_err,
        "path traversal in read_archive_entry must be rejected"
    );

    let (err, kt_res) = parse_tool_payload(by_id(&resps, &JsonValue::int(18)));
    assert!(
        !err,
        "decompile_class with on-the-fly target: kotlin should succeed on Java project: {kt_res:?}"
    );
    assert!(
        !kt_res
            .get("code")
            .and_then(JsonValue::as_string)
            .unwrap()
            .is_empty()
    );
}
