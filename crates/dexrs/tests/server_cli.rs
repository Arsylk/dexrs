//! End-to-end integration tests for `dexrs lsp`, `dexrs mcp`, and `dexrs serve`
//! (`docs/DAEMON.md` §4–§6).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic
)]

#[cfg(feature = "server")]
mod server_enabled {
    use std::fs;
    use std::io::{BufReader, Read, Write};
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    use dexrs_plugin::json::JsonValue;
    use dexrs_server::rpc::{
        MAX_FRAME_BYTES, RequestId, RpcMessage, RpcNotification, RpcRequest, RpcResponse,
        read_content_length_message, read_ndjson_message, write_content_length_message,
        write_ndjson_message,
    };
    use dexrs_testkit::fixtures_dir;

    static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(label: &str) -> Self {
            let seq = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
            let ts = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            // Keep path short so Unix domain socket sun_path stays well under 104 bytes.
            let base = std::env::temp_dir()
                .join(format!("dxcli-{label}-{}-{seq}-{ts}", std::process::id()));
            fs::create_dir_all(&base).unwrap();
            Self(base)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn fixture(name: &str) -> PathBuf {
        fixtures_dir().join(name)
    }

    fn dexrs_bin() -> Command {
        Command::new(env!("CARGO_BIN_EXE_dexrs"))
    }

    fn send_lsp_request<W: Write>(w: &mut W, id: i64, method: &str, params: Option<JsonValue>) {
        write_content_length_message(
            w,
            &RpcMessage::Request(RpcRequest {
                id: RequestId::Int(id),
                method: method.to_owned(),
                params,
            }),
        )
        .unwrap();
    }

    fn send_lsp_notification<W: Write>(w: &mut W, method: &str, params: Option<JsonValue>) {
        write_content_length_message(
            w,
            &RpcMessage::Notification(RpcNotification {
                method: method.to_owned(),
                params,
            }),
        )
        .unwrap();
    }

    fn empty_obj() -> JsonValue {
        JsonValue::Object(Vec::new())
    }

    /// Reads LSP frames until the response matching `expected_id` arrives (skipping notifications
    /// such as `window/logMessage` or `textDocument/publishDiagnostics`).
    fn read_lsp_response<R: Read>(reader: &mut BufReader<R>, expected_id: i64) -> JsonValue {
        loop {
            let msg = read_content_length_message(reader, MAX_FRAME_BYTES)
                .unwrap()
                .unwrap_or_else(|| {
                    panic!("unexpected EOF waiting for LSP response id={expected_id}")
                });
            if let RpcMessage::Response(resp) = msg {
                match resp {
                    RpcResponse::Ok { id, result } if id == RequestId::Int(expected_id) => {
                        return result;
                    }
                    RpcResponse::Err { id, error } if id == Some(RequestId::Int(expected_id)) => {
                        panic!("unexpected LSP error for id={expected_id}: {error:?}");
                    }
                    _ => {}
                }
            }
        }
    }

    fn send_mcp_request<W: Write>(w: &mut W, id: i64, method: &str, params: Option<JsonValue>) {
        write_ndjson_message(
            w,
            &RpcMessage::Request(RpcRequest {
                id: RequestId::Int(id),
                method: method.to_owned(),
                params,
            }),
        )
        .unwrap();
    }

    fn send_mcp_notification<W: Write>(w: &mut W, method: &str, params: Option<JsonValue>) {
        write_ndjson_message(
            w,
            &RpcMessage::Notification(RpcNotification {
                method: method.to_owned(),
                params,
            }),
        )
        .unwrap();
    }

    fn read_mcp_response<R: Read>(reader: &mut BufReader<R>, expected_id: i64) -> JsonValue {
        loop {
            let msg = read_ndjson_message(reader, MAX_FRAME_BYTES)
                .unwrap()
                .unwrap_or_else(|| {
                    panic!("unexpected EOF waiting for MCP response id={expected_id}")
                });
            if let RpcMessage::Response(resp) = msg {
                match resp {
                    RpcResponse::Ok { id, result } if id == RequestId::Int(expected_id) => {
                        return result;
                    }
                    RpcResponse::Err { id, error } if id == Some(RequestId::Int(expected_id)) => {
                        panic!("unexpected MCP error for id={expected_id}: {error:?}");
                    }
                    _ => {}
                }
            }
        }
    }

    fn parse_mcp_tool_payload(result: &JsonValue) -> (bool, JsonValue) {
        let is_error = result
            .get("isError")
            .and_then(JsonValue::as_bool)
            .unwrap_or(false);
        let text = result
            .get("content")
            .unwrap()
            .items()
            .first()
            .unwrap()
            .get("text")
            .and_then(JsonValue::as_string)
            .unwrap();
        let payload = JsonValue::parse(&text).unwrap();
        (is_error, payload)
    }

    #[test]
    fn help_texts_for_lsp_mcp_and_serve() {
        for (subcmd, expected_prefix, expected_flag) in [
            ("lsp", "usage: dexrs lsp [options]", "--connect <socket>"),
            ("mcp", "usage: dexrs mcp [options]", "--http <addr>"),
            (
                "serve",
                "usage: dexrs serve [options]",
                "--lsp-socket <path>",
            ),
        ] {
            let out = dexrs_bin().args([subcmd, "--help"]).output().unwrap();
            assert_eq!(out.status.code(), Some(0), "{subcmd} --help failed");
            let stdout = String::from_utf8(out.stdout).unwrap();
            assert!(stdout.starts_with(expected_prefix), "{stdout}");
            assert!(stdout.contains(expected_flag), "{stdout}");
            assert!(
                out.stderr.is_empty(),
                "{:?}",
                String::from_utf8_lossy(&out.stderr)
            );
        }

        let top = dexrs_bin().arg("--help").output().unwrap();
        assert_eq!(top.status.code(), Some(0));
        let top_stdout = String::from_utf8(top.stdout).unwrap();
        assert!(top_stdout.contains("lsp [options]"));
        assert!(top_stdout.contains("mcp [options]"));
        assert!(top_stdout.contains("serve [options]"));
    }

    #[test]
    fn live_lsp_stdio_session_and_clean_exit_code() {
        let tmp = TempDir::new("lsp");
        let cache_dir = tmp.path().join("cache");

        let mut child = dexrs_bin()
            .args([
                "lsp",
                "--input",
                fixture("java-interfaces.dex").to_str().unwrap(),
                "--cache-dir",
                cache_dir.to_str().unwrap(),
                "--no-jdk-helper",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();

        let mut stdin = child.stdin.take().unwrap();
        let mut stdout = BufReader::new(child.stdout.take().unwrap());

        send_lsp_request(
            &mut stdin,
            1,
            "initialize",
            Some(JsonValue::object([
                ("processId", JsonValue::Null),
                ("rootUri", JsonValue::Null),
                ("capabilities", empty_obj()),
            ])),
        );
        let init_res = read_lsp_response(&mut stdout, 1);
        assert!(init_res.get("capabilities").is_some(), "{init_res:?}");

        send_lsp_notification(&mut stdin, "initialized", Some(empty_obj()));

        send_lsp_request(
            &mut stdin,
            2,
            "workspace/symbol",
            Some(JsonValue::object([("query", JsonValue::str(""))])),
        );
        let symbols = read_lsp_response(&mut stdout, 2);
        assert!(
            !symbols.items().is_empty(),
            "expected workspace/symbol hits from java-interfaces.dex"
        );

        send_lsp_request(&mut stdin, 3, "shutdown", None);
        let shut_res = read_lsp_response(&mut stdout, 3);
        assert_eq!(shut_res, JsonValue::Null);

        send_lsp_notification(&mut stdin, "exit", None);
        drop(stdin);

        let status = child.wait().unwrap();
        assert_eq!(
            status.code(),
            Some(0),
            "LSP exit after shutdown must return exit code 0"
        );
    }

    #[test]
    fn live_lsp_stdio_exit_without_shutdown_returns_exit_code_1() {
        let tmp = TempDir::new("lsp-unclean");
        let cache_dir = tmp.path().join("cache");

        let mut child = dexrs_bin()
            .args([
                "lsp",
                "--cache-dir",
                cache_dir.to_str().unwrap(),
                "--no-jdk-helper",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();

        let mut stdin = child.stdin.take().unwrap();
        let mut stdout = BufReader::new(child.stdout.take().unwrap());

        send_lsp_request(
            &mut stdin,
            1,
            "initialize",
            Some(JsonValue::object([
                ("processId", JsonValue::Null),
                ("rootUri", JsonValue::Null),
                ("capabilities", empty_obj()),
            ])),
        );
        let _ = read_lsp_response(&mut stdout, 1);

        // Send `exit` directly without `shutdown` -> LSP 3.17 mandates exit code 1.
        send_lsp_notification(&mut stdin, "exit", None);
        drop(stdin);

        let status = child.wait().unwrap();
        assert_eq!(
            status.code(),
            Some(1),
            "LSP exit without shutdown must return exit code 1"
        );
    }

    #[test]
    fn live_mcp_stdio_session_lists_28_tools_and_searches_strings() {
        let tmp = TempDir::new("mcp");
        let cache_dir = tmp.path().join("cache");

        let mut child = dexrs_bin()
            .args([
                "mcp",
                "--input",
                fixture("java-strings.dex").to_str().unwrap(),
                "--cache-dir",
                cache_dir.to_str().unwrap(),
                "--no-jdk-helper",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();

        let mut stdin = child.stdin.take().unwrap();
        let mut stdout = BufReader::new(child.stdout.take().unwrap());

        send_mcp_request(
            &mut stdin,
            1,
            "initialize",
            Some(JsonValue::object([
                ("protocolVersion", JsonValue::str("2025-03-26")),
                ("capabilities", empty_obj()),
                (
                    "clientInfo",
                    JsonValue::object([
                        ("name", JsonValue::str("server-cli-test")),
                        ("version", JsonValue::str("1.0")),
                    ]),
                ),
            ])),
        );
        let init_res = read_mcp_response(&mut stdout, 1);
        assert_eq!(
            init_res
                .get("protocolVersion")
                .and_then(JsonValue::as_string)
                .as_deref(),
            Some("2025-03-26")
        );

        send_mcp_notification(&mut stdin, "notifications/initialized", None);

        send_mcp_request(&mut stdin, 2, "tools/list", Some(empty_obj()));
        let list_res = read_mcp_response(&mut stdout, 2);
        let tools = list_res.get("tools").unwrap().items();
        assert_eq!(
            tools.len(),
            28,
            "expected exactly 28 MCP tools, got {}",
            tools.len()
        );

        send_mcp_request(
            &mut stdin,
            3,
            "tools/call",
            Some(JsonValue::object([
                ("name", JsonValue::str("search_strings")),
                (
                    "arguments",
                    JsonValue::object([("query", JsonValue::str("plain ascii"))]),
                ),
            ])),
        );
        let search_res = read_mcp_response(&mut stdout, 3);
        let (is_error, payload) = parse_mcp_tool_payload(&search_res);
        assert!(!is_error, "search_strings failed: {payload:?}");
        let total = payload.get("total").and_then(JsonValue::as_u64).unwrap();
        assert!(
            total > 0,
            "expected java-strings.dex to contain `plain ascii` string hits"
        );

        drop(stdin);
        let status = child.wait().unwrap();
        assert_eq!(status.code(), Some(0));
    }

    #[test]
    fn cli_conflict_errors_return_exit_code_2() {
        let cases: [(&[&str], &str); 12] = [
            (
                &["lsp", "--connect", "/tmp/l.sock", "--input", "a.dex"],
                "--input cannot be combined with --connect",
            ),
            (
                &["mcp", "--connect", "/tmp/m.sock", "--input", "a.dex"],
                "--input cannot be combined with --connect",
            ),
            (
                &["mcp", "--allow-remote"],
                "--allow-remote requires --http <addr>",
            ),
            (
                &["mcp", "--auth-token", "tok"],
                "--auth-token requires --http <addr>",
            ),
            (&["mcp", "--http", "0.0.0.0:8765"], "non-loopback"),
            (
                &["mcp", "--http", "0.0.0.0:8765", "--allow-remote"],
                "non-loopback",
            ),
            (
                &["mcp", "--http", "0.0.0.0:8765", "--auth-token", "tok"],
                "non-loopback",
            ),
            (
                &["serve", "--allow-remote"],
                "--allow-remote requires --http <addr>",
            ),
            (
                &["serve", "--auth-token", "tok"],
                "--auth-token requires --http <addr>",
            ),
            (&["serve", "--http", "0.0.0.0:8765"], "non-loopback"),
            (
                &["serve", "--http", "0.0.0.0:8765", "--allow-remote"],
                "non-loopback",
            ),
            (
                &["serve", "--http", "0.0.0.0:8765", "--auth-token", "tok"],
                "non-loopback",
            ),
        ];

        for (args, expected) in cases {
            let out = dexrs_bin().args(args).output().unwrap();
            assert_eq!(
                out.status.code(),
                Some(2),
                "{args:?}: stderr={}",
                String::from_utf8_lossy(&out.stderr)
            );
            assert!(out.stdout.is_empty(), "{args:?}");
            let stderr = String::from_utf8(out.stderr).unwrap();
            assert!(stderr.contains(expected), "{args:?}: {stderr}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn shared_daemon_concurrent_lsp_mcp_http_and_connect_proxy() {
        use std::net::TcpStream;
        use std::os::unix::fs::{DirBuilderExt as _, PermissionsExt as _};
        use std::os::unix::net::{UnixListener, UnixStream};

        use dexrs::cli::ServeCliOptions;
        use dexrs::commands::serve::start_daemon;
        use dexrs::jdkhelper::JdkChoice;
        use dexrs_server::uri_to_path;

        let tmp = TempDir::new("srv");
        let cache_dir = tmp.path().join("cache");
        let sock_dir = tmp.path().join("run");
        let lsp_sock = sock_dir.join("lsp.sock");
        let mcp_sock = sock_dir.join("mcp.sock");

        // Copy fixture into temp dir so `.dexrs-project.json` sidecar edits stay isolated.
        let dex_copy = tmp.path().join("java-interfaces.dex");
        fs::copy(fixture("java-interfaces.dex"), &dex_copy).unwrap();

        // Create a private 0700 socket directory and plant a stale (unbound) socket at lsp_sock
        // to verify probe-before-unlink recovery without mutating directory permissions.
        fs::DirBuilder::new()
            .mode(0o700)
            .recursive(true)
            .create(&sock_dir)
            .unwrap();
        {
            let stale = UnixListener::bind(&lsp_sock).unwrap();
            drop(stale);
        }
        assert!(
            lsp_sock.exists(),
            "stale socket file should exist before startup"
        );

        let serve_opts = ServeCliOptions {
            lsp_socket: Some(lsp_sock.clone()),
            mcp_socket: Some(mcp_sock.clone()),
            http: Some("127.0.0.1:0".parse().unwrap()),
            allow_remote: false,
            auth_token: None,
            cache_dir: Some(cache_dir),
            jdk: JdkChoice::Off,
            max_projects: Some(4),
        };

        let daemon = start_daemon(&serve_opts).unwrap();
        let http_addr = daemon.http_addr().expect("HTTP listener should be bound");
        assert_eq!(daemon.lsp_socket(), Some(lsp_sock.as_path()));
        assert_eq!(daemon.mcp_socket(), Some(mcp_sock.as_path()));

        // Verify 0700 directory and 0600 socket permissions.
        assert_eq!(
            fs::metadata(&sock_dir).unwrap().permissions().mode() & 0o777,
            0o700
        );
        assert_eq!(
            fs::metadata(&lsp_sock).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(
            fs::metadata(&mcp_sock).unwrap().permissions().mode() & 0o777,
            0o600
        );

        // Starting a second daemon on an active socket must be refused without unlinking it.
        let second_err = start_daemon(&ServeCliOptions {
            lsp_socket: Some(lsp_sock.clone()),
            ..ServeCliOptions::default()
        })
        .unwrap_err();
        assert!(
            second_err.to_string().contains("already active"),
            "expected active socket refusal, got: {second_err}"
        );

        // Connect MCP client 1 + LSP client 1 concurrently to the SAME daemon.
        let mut mcp_write = UnixStream::connect(&mcp_sock).unwrap();
        let mut mcp_read = BufReader::new(mcp_write.try_clone().unwrap());

        let mut lsp1_write = UnixStream::connect(&lsp_sock).unwrap();
        let mut lsp1_read = BufReader::new(lsp1_write.try_clone().unwrap());

        // Initialize MCP client 1.
        send_mcp_request(
            &mut mcp_write,
            1,
            "initialize",
            Some(JsonValue::object([
                ("protocolVersion", JsonValue::str("2025-03-26")),
                ("capabilities", empty_obj()),
                (
                    "clientInfo",
                    JsonValue::object([("name", JsonValue::str("mcp-1"))]),
                ),
            ])),
        );
        let _ = read_mcp_response(&mut mcp_read, 1);
        send_mcp_notification(&mut mcp_write, "notifications/initialized", None);

        // Initialize LSP client 1.
        send_lsp_request(
            &mut lsp1_write,
            1,
            "initialize",
            Some(JsonValue::object([
                ("processId", JsonValue::Null),
                ("rootUri", JsonValue::Null),
                ("capabilities", empty_obj()),
            ])),
        );
        let _ = read_lsp_response(&mut lsp1_read, 1);
        send_lsp_notification(&mut lsp1_write, "initialized", Some(empty_obj()));

        // Open project via MCP client 1 -> immediately visible in the shared ProjectManager!
        send_mcp_request(
            &mut mcp_write,
            2,
            "tools/call",
            Some(JsonValue::object([
                ("name", JsonValue::str("open_project")),
                (
                    "arguments",
                    JsonValue::object([("path", JsonValue::str(dex_copy.to_str().unwrap()))]),
                ),
            ])),
        );
        let (is_err, open_payload) = parse_mcp_tool_payload(&read_mcp_response(&mut mcp_read, 2));
        assert!(!is_err, "open_project failed: {open_payload:?}");

        // Pick a concrete class from MCP `list_classes`.
        send_mcp_request(
            &mut mcp_write,
            3,
            "tools/call",
            Some(JsonValue::object([
                ("name", JsonValue::str("list_classes")),
                ("arguments", empty_obj()),
            ])),
        );
        let (is_err, classes_payload) =
            parse_mcp_tool_payload(&read_mcp_response(&mut mcp_read, 3));
        assert!(!is_err, "list_classes failed: {classes_payload:?}");
        let target_desc = classes_payload
            .get("items")
            .unwrap()
            .items()
            .first()
            .unwrap()
            .get("descriptor")
            .and_then(JsonValue::as_string)
            .unwrap();

        // Inspect the class via MCP `decompile_class` (brings project to Level 2 / Planned),
        // then rename it via MCP `rename_symbol`.
        send_mcp_request(
            &mut mcp_write,
            30,
            "tools/call",
            Some(JsonValue::object([
                ("name", JsonValue::str("decompile_class")),
                (
                    "arguments",
                    JsonValue::object([("class", JsonValue::str(&target_desc))]),
                ),
            ])),
        );
        let (is_err, dec_payload) = parse_mcp_tool_payload(&read_mcp_response(&mut mcp_read, 30));
        assert!(!is_err, "decompile_class failed: {dec_payload:?}");

        // Rename that class via MCP `rename_symbol`.
        let new_class_name = "RenamedByMcpClient";
        send_mcp_request(
            &mut mcp_write,
            4,
            "tools/call",
            Some(JsonValue::object([
                ("name", JsonValue::str("rename_symbol")),
                (
                    "arguments",
                    JsonValue::object([
                        ("kind", JsonValue::str("class")),
                        ("target", JsonValue::str(&target_desc)),
                        ("new_name", JsonValue::str(new_class_name)),
                    ]),
                ),
            ])),
        );
        let (is_err, rename_payload) = parse_mcp_tool_payload(&read_mcp_response(&mut mcp_read, 4));
        assert!(!is_err, "rename_symbol failed: {rename_payload:?}");

        // Immediately query LSP client 1 `workspace/symbol` -> must see `RenamedByMcpClient`!
        send_lsp_request(
            &mut lsp1_write,
            2,
            "workspace/symbol",
            Some(JsonValue::object([(
                "query",
                JsonValue::str(new_class_name),
            )])),
        );
        let ws_syms = read_lsp_response(&mut lsp1_read, 2);
        let renamed_sym = ws_syms
            .items()
            .iter()
            .find(|s| {
                s.get("name").and_then(JsonValue::as_string).as_deref() == Some(new_class_name)
            })
            .cloned()
            .unwrap_or_else(|| {
                panic!(
                    "LSP workspace/symbol did not see MCP rename `{new_class_name}`: {ws_syms:?}"
                )
            });

        // Resolve the renamed symbol, open the materialized file, and verify `textDocument/hover`
        // immediately reflects `RenamedByMcpClient`!
        send_lsp_request(
            &mut lsp1_write,
            3,
            "workspaceSymbol/resolve",
            Some(renamed_sym),
        );
        let resolved = read_lsp_response(&mut lsp1_read, 3);
        let loc = resolved.get("location").unwrap();
        let uri = loc.get("uri").and_then(JsonValue::as_string).unwrap();
        let start_pos = loc.get("range").unwrap().get("start").unwrap().clone();
        let file_text = fs::read_to_string(uri_to_path(&uri).unwrap()).unwrap();
        assert!(
            file_text.contains(new_class_name),
            "materialized file should reflect renamed class:\n{file_text}"
        );

        send_lsp_notification(
            &mut lsp1_write,
            "textDocument/didOpen",
            Some(JsonValue::object([(
                "textDocument",
                JsonValue::object([
                    ("uri", JsonValue::str(&uri)),
                    ("languageId", JsonValue::str("java")),
                    ("version", JsonValue::int(1)),
                    ("text", JsonValue::str(&file_text)),
                ]),
            )])),
        );
        send_lsp_request(
            &mut lsp1_write,
            4,
            "textDocument/hover",
            Some(JsonValue::object([
                (
                    "textDocument",
                    JsonValue::object([("uri", JsonValue::str(&uri))]),
                ),
                ("position", start_pos),
            ])),
        );
        let hover = read_lsp_response(&mut lsp1_read, 4);
        let hover_text = hover
            .get("contents")
            .and_then(|c| c.get("value"))
            .and_then(JsonValue::as_string)
            .unwrap_or_default();
        assert!(
            hover_text.contains(new_class_name),
            "expected LSP hover to contain `{new_class_name}`, got: {hover:?}"
        );

        // Verify HTTP endpoint shares the exact same ProjectManager (POST /mcp initialize).
        {
            let body = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26","capabilities":{},"clientInfo":{"name":"http-client"}}}"#;
            let req = format!(
                "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                http_addr.port(),
                body.len()
            );
            let mut tcp = TcpStream::connect(http_addr).unwrap();
            tcp.write_all(req.as_bytes()).unwrap();
            let mut resp = String::new();
            tcp.read_to_string(&mut resp).unwrap();
            assert!(resp.starts_with("HTTP/1.1 200 OK"), "{resp}");
            assert!(resp.contains("2025-03-26"), "{resp}");
        }

        // Close LSP client 1 cleanly (`shutdown` + `exit`) — daemon MUST stay alive!
        send_lsp_request(&mut lsp1_write, 5, "shutdown", None);
        assert_eq!(read_lsp_response(&mut lsp1_read, 5), JsonValue::Null);
        send_lsp_notification(&mut lsp1_write, "exit", None);
        drop(lsp1_write);
        drop(lsp1_read);

        // Connect LSP client 2 via real `dexrs lsp --connect <lsp_sock>` binary proxy!
        {
            let mut proxy_lsp = dexrs_bin()
                .args(["lsp", "--connect", lsp_sock.to_str().unwrap()])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            let mut p_in = proxy_lsp.stdin.take().unwrap();
            let mut p_out = BufReader::new(proxy_lsp.stdout.take().unwrap());

            send_lsp_request(
                &mut p_in,
                1,
                "initialize",
                Some(JsonValue::object([
                    ("processId", JsonValue::Null),
                    ("rootUri", JsonValue::Null),
                    ("capabilities", empty_obj()),
                ])),
            );
            let _ = read_lsp_response(&mut p_out, 1);
            send_lsp_notification(&mut p_in, "initialized", Some(empty_obj()));

            send_lsp_request(
                &mut p_in,
                2,
                "workspace/symbol",
                Some(JsonValue::object([(
                    "query",
                    JsonValue::str(new_class_name),
                )])),
            );
            let syms2 = read_lsp_response(&mut p_out, 2);
            assert!(
                syms2.items().iter().any(|s| {
                    s.get("name").and_then(JsonValue::as_string).as_deref() == Some(new_class_name)
                }),
                "LSP client 2 via --connect should still see `{new_class_name}`: {syms2:?}"
            );

            send_lsp_request(&mut p_in, 3, "shutdown", None);
            assert_eq!(read_lsp_response(&mut p_out, 3), JsonValue::Null);
            send_lsp_notification(&mut p_in, "exit", None);
            drop(p_in);

            let status = proxy_lsp.wait().unwrap();
            assert_eq!(status.code(), Some(0));
        }

        // Connect MCP client 2 via real `dexrs mcp --connect <mcp_sock>` binary proxy!
        {
            let mut proxy_mcp = dexrs_bin()
                .args(["mcp", "--connect", mcp_sock.to_str().unwrap()])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            let mut p_in = proxy_mcp.stdin.take().unwrap();
            let mut p_out = BufReader::new(proxy_mcp.stdout.take().unwrap());

            send_mcp_request(
                &mut p_in,
                1,
                "initialize",
                Some(JsonValue::object([
                    ("protocolVersion", JsonValue::str("2025-03-26")),
                    ("capabilities", empty_obj()),
                    (
                        "clientInfo",
                        JsonValue::object([("name", JsonValue::str("mcp-proxy"))]),
                    ),
                ])),
            );
            let _ = read_mcp_response(&mut p_out, 1);
            send_mcp_notification(&mut p_in, "notifications/initialized", None);

            send_mcp_request(
                &mut p_in,
                2,
                "tools/call",
                Some(JsonValue::object([
                    ("name", JsonValue::str("list_projects")),
                    ("arguments", empty_obj()),
                ])),
            );
            let (is_err, list_payload) = parse_mcp_tool_payload(&read_mcp_response(&mut p_out, 2));
            assert!(!is_err, "list_projects failed: {list_payload:?}");
            assert_eq!(
                list_payload.get("projects").unwrap().items().len(),
                1,
                "proxied MCP client should see the shared daemon's open project"
            );

            drop(p_in);
            let status = proxy_mcp.wait().unwrap();
            assert_eq!(status.code(), Some(0));
        }

        drop(mcp_write);
        drop(mcp_read);

        // Cleanly shut down the shared daemon and verify socket cleanup.
        daemon.join();
        assert!(
            !lsp_sock.exists(),
            "lsp socket should be removed on shutdown"
        );
        assert!(
            !mcp_sock.exists(),
            "mcp socket should be removed on shutdown"
        );
    }

    #[cfg(unix)]
    #[test]
    fn daemon_rejects_non_private_and_symlinked_socket_parent_dir() {
        use std::os::unix::fs::{DirBuilderExt as _, PermissionsExt as _, symlink};

        use dexrs::cli::ServeCliOptions;
        use dexrs::commands::serve::start_daemon;
        use dexrs::jdkhelper::JdkChoice;

        let tmp = TempDir::new("perm");
        let cache_dir = tmp.path().join("cache");

        // Pre-existing 0755 directory must be rejected cleanly and never chmod'ed.
        let wide_dir = tmp.path().join("wide");
        fs::create_dir_all(&wide_dir).unwrap();
        fs::set_permissions(&wide_dir, fs::Permissions::from_mode(0o755)).unwrap();

        let err = start_daemon(&ServeCliOptions {
            lsp_socket: Some(wide_dir.join("lsp.sock")),
            cache_dir: Some(cache_dir.clone()),
            jdk: JdkChoice::Off,
            ..ServeCliOptions::default()
        })
        .unwrap_err();
        let msg = err.to_string();
        assert!(
            msg.contains("0700") && msg.contains("0755"),
            "expected clear 0700 directory error, got: {msg}"
        );
        assert_eq!(
            fs::metadata(&wide_dir).unwrap().permissions().mode() & 0o777,
            0o755,
            "pre-existing directory permissions must not be modified"
        );

        // Symlinked parent directory pointing to a 0700 directory must also be rejected.
        let real_priv = tmp.path().join("priv");
        fs::DirBuilder::new()
            .mode(0o700)
            .create(&real_priv)
            .unwrap();
        let link_dir = tmp.path().join("link");
        symlink(&real_priv, &link_dir).unwrap();

        let link_err = start_daemon(&ServeCliOptions {
            lsp_socket: Some(link_dir.join("lsp.sock")),
            cache_dir: Some(cache_dir.clone()),
            jdk: JdkChoice::Off,
            ..ServeCliOptions::default()
        })
        .unwrap_err();
        assert!(
            link_err.to_string().contains("symlink"),
            "expected symlink refusal, got: {link_err}"
        );

        // A non-existent nested parent directory is created atomically with 0700 permissions.
        let fresh_dir = tmp.path().join("fresh").join("sub");
        let fresh_sock = fresh_dir.join("lsp.sock");
        let daemon = start_daemon(&ServeCliOptions {
            lsp_socket: Some(fresh_sock.clone()),
            cache_dir: Some(cache_dir),
            jdk: JdkChoice::Off,
            ..ServeCliOptions::default()
        })
        .unwrap();
        assert_eq!(
            fs::metadata(&fresh_dir).unwrap().permissions().mode() & 0o777,
            0o700
        );
        assert_eq!(
            fs::metadata(&fresh_sock).unwrap().permissions().mode() & 0o777,
            0o600
        );
        daemon.join();
    }

    #[cfg(unix)]
    #[test]
    fn daemon_shutdown_unblocks_active_client_and_unlinked_socket() {
        use std::os::unix::net::UnixStream;
        use std::sync::mpsc;
        use std::time::Duration;

        use dexrs::cli::ServeCliOptions;
        use dexrs::commands::serve::start_daemon;
        use dexrs::jdkhelper::JdkChoice;

        let tmp = TempDir::new("shut");
        let cache_dir = tmp.path().join("cache");
        let sock_dir = tmp.path().join("run");
        let lsp_sock = sock_dir.join("lsp.sock");
        let mcp_sock = sock_dir.join("mcp.sock");

        let daemon = start_daemon(&ServeCliOptions {
            lsp_socket: Some(lsp_sock.clone()),
            mcp_socket: Some(mcp_sock.clone()),
            cache_dir: Some(cache_dir),
            jdk: JdkChoice::Off,
            ..ServeCliOptions::default()
        })
        .unwrap();

        // Connect active LSP and MCP clients and complete initialize so both session threads are
        // actively blocked in read() waiting for further frames.
        let mut lsp_write = UnixStream::connect(&lsp_sock).unwrap();
        let mut lsp_read = BufReader::new(lsp_write.try_clone().unwrap());
        send_lsp_request(
            &mut lsp_write,
            1,
            "initialize",
            Some(JsonValue::object([
                ("processId", JsonValue::Null),
                ("rootUri", JsonValue::Null),
                ("capabilities", empty_obj()),
            ])),
        );
        let _ = read_lsp_response(&mut lsp_read, 1);

        let mut mcp_write = UnixStream::connect(&mcp_sock).unwrap();
        let mut mcp_read = BufReader::new(mcp_write.try_clone().unwrap());
        send_mcp_request(
            &mut mcp_write,
            1,
            "initialize",
            Some(JsonValue::object([
                ("protocolVersion", JsonValue::str("2025-03-26")),
                ("capabilities", empty_obj()),
                (
                    "clientInfo",
                    JsonValue::object([("name", JsonValue::str("active-client"))]),
                ),
            ])),
        );
        let _ = read_mcp_response(&mut mcp_read, 1);

        // Externally unlink both socket files while the daemon and clients are still live.
        fs::remove_file(&lsp_sock).unwrap();
        fs::remove_file(&mcp_sock).unwrap();
        assert!(!lsp_sock.exists() && !mcp_sock.exists());

        // Shutdown + join must complete promptly without deadlocking on either the unlinked
        // listeners or the idle connected client sessions.
        let (tx, rx) = mpsc::channel();
        let joiner = std::thread::spawn(move || {
            daemon.shutdown();
            daemon.join();
            let _ = tx.send(());
        });
        rx.recv_timeout(Duration::from_secs(5))
            .expect("ServeHandle::shutdown/join deadlocked with active client and unlinked socket");
        joiner.join().unwrap();

        // Both connected client streams must observe EOF (or reset) now that sessions were shut
        // down.
        let mut buf = [0u8; 16];
        let lsp_eof = lsp_read.read(&mut buf);
        assert!(
            matches!(lsp_eof, Ok(0) | Err(_)),
            "expected LSP client stream to close on daemon shutdown, got {lsp_eof:?}"
        );
        let mcp_eof = mcp_read.read(&mut buf);
        assert!(
            matches!(mcp_eof, Ok(0) | Err(_)),
            "expected MCP client stream to close on daemon shutdown, got {mcp_eof:?}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn daemon_http_only_wait_wakes_on_shutdown() {
        use std::sync::mpsc;
        use std::time::Duration;

        use dexrs::cli::ServeCliOptions;
        use dexrs::commands::serve::start_daemon;
        use dexrs::jdkhelper::JdkChoice;

        let tmp = TempDir::new("httponly");
        let daemon = start_daemon(&ServeCliOptions {
            http: Some("127.0.0.1:0".parse().unwrap()),
            cache_dir: Some(tmp.path().join("cache")),
            jdk: JdkChoice::Off,
            ..ServeCliOptions::default()
        })
        .unwrap();
        assert!(daemon.http_addr().is_some());
        assert!(daemon.lsp_socket().is_none());
        assert!(daemon.mcp_socket().is_none());

        daemon.shutdown();
        let (tx, rx) = mpsc::channel();
        let waiter = std::thread::spawn(move || {
            daemon.wait();
            let _ = tx.send(());
        });
        rx.recv_timeout(Duration::from_secs(5))
            .expect("HTTP-only ServeHandle::wait did not wake on shutdown");
        waiter.join().unwrap();
    }
}

#[cfg(not(feature = "server"))]
mod server_disabled {
    use std::process::Command;

    #[test]
    fn server_subcommands_return_clean_usage_error_without_server_feature() {
        for subcmd in ["lsp", "mcp", "serve"] {
            let out = Command::new(env!("CARGO_BIN_EXE_dexrs"))
                .arg(subcmd)
                .output()
                .unwrap();
            assert_eq!(out.status.code(), Some(2), "{subcmd}");
            assert!(out.stdout.is_empty());
            let stderr = String::from_utf8(out.stderr).unwrap();
            assert!(
                stderr.contains("without the `server` feature"),
                "{subcmd}: {stderr}"
            );

            let help = Command::new(env!("CARGO_BIN_EXE_dexrs"))
                .args([subcmd, "--help"])
                .output()
                .unwrap();
            assert_eq!(help.status.code(), Some(0), "{subcmd} --help");
        }
    }
}
