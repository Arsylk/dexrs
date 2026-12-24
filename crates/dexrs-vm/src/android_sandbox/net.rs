//! Offline C2 network and OS process capture sinks (`URL`, `HttpURLConnection`, `InetAddress`,
//! `Socket`, `Runtime.exec`, `ProcessBuilder`).

use super::{
    AndroidObj, ArrData, BTreeMap, EvalEventKind, EvalResult, EvalValue, Evaluator,
    MAX_CAPTURED_EVENT_BODY_BYTES, MAX_CAPTURED_EVENTS, MAX_HTTP_HEADER_VALUE_BYTES,
    MAX_HTTP_TOTAL_HEADER_BYTES, ObjId, ParsedUri, Reason, refuse, resolve_relative_url,
    truncate_utf8_bytes,
};
use crate::registry::maps::JMap;

impl Evaluator<'_, '_> {
    // -----------------------------------------------------------------------
    // Offline C2 & Process Capture Sinks (EvalMode::Sandbox ONLY — ZERO real
    // network sockets or OS subprocesses!)
    // -----------------------------------------------------------------------

    pub(super) fn lookup_http_mock(&self, url: &str) -> (u16, Vec<u8>) {
        for mock in &self.policy.sandbox.http_mocks {
            if mock.url_prefix.is_empty() || url.contains(&*mock.url_prefix) {
                return (mock.status, mock.body.clone());
            }
        }
        (200, Vec::new())
    }

    pub(super) fn record_or_update_http_conn(&mut self, conn_id: ObjId) {
        let Some(sb) = self.sandbox.as_mut() else {
            return;
        };
        let (url, detail, event_idx) = match sb.android.objects.get(&conn_id) {
            Some(AndroidObj::HttpConn {
                url,
                method,
                headers,
                event_idx,
                ..
            }) => {
                let detail = if headers.is_empty() {
                    method.clone()
                } else {
                    let hdrs = headers
                        .iter()
                        .map(|(k, v)| format!("{k}: {v}"))
                        .collect::<Vec<_>>()
                        .join(", ");
                    format!("{method} headers={{{hdrs}}}")
                };
                (url.clone(), detail, *event_idx)
            }
            _ => return,
        };
        if let Some(idx) = event_idx {
            sb.update_event(idx, None, Some(&detail));
        } else if sb.events.len() < MAX_CAPTURED_EVENTS {
            let body_opt = match sb.android.objects.get(&conn_id) {
                Some(AndroidObj::HttpConn { req_body, .. }) if !req_body.is_empty() => {
                    Some(req_body.clone())
                }
                _ => None,
            };
            let idx = sb.record_event(EvalEventKind::HttpRequest, url, detail, body_opt);
            if let Some(AndroidObj::HttpConn {
                event_idx: slot, ..
            }) = sb.android.objects.get_mut(&conn_id)
            {
                *slot = idx;
            }
        }
    }

    pub(super) fn handle_url_init(
        &mut self,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let Some(recv) = args.first().cloned() else {
            return refuse(Reason::Unmodelled, "URL.<init> receiver");
        };
        let raw_url = match desc {
            "(Ljava/lang/String;)V" => {
                let Some(spec_arg) = args.get(1) else {
                    return refuse(Reason::Unmodelled, "URL(String) arg");
                };
                let Some(spec) = self.read_str_opt(spec_arg)? else {
                    return self.throw_runtime(
                        "Ljava/net/MalformedURLException;",
                        Some("null URL"),
                        "URL(null)",
                    );
                };
                let parsed = ParsedUri::parse(&spec);
                if parsed.scheme.is_none() {
                    return self.throw_runtime(
                        "Ljava/net/MalformedURLException;",
                        Some(&format!("no protocol: {spec}")),
                        "URL missing protocol",
                    );
                }
                spec
            }
            "(Ljava/net/URL;Ljava/lang/String;)V" => {
                let Some(base_arg) = args.get(1) else {
                    return refuse(Reason::Unmodelled, "URL(URL, String) base");
                };
                let Some(spec_arg) = args.get(2) else {
                    return refuse(Reason::Unmodelled, "URL(URL, String) spec");
                };
                let Some(spec) = self.read_str_opt(spec_arg)? else {
                    return self.throw_runtime(
                        "Ljava/net/MalformedURLException;",
                        Some("null spec"),
                        "URL(base, null)",
                    );
                };
                let base_str = if base_arg.is_null() {
                    None
                } else if let EvalValue::Ref(bid) = base_arg {
                    match self.android_obj_by_id(*bid) {
                        Some(AndroidObj::Url(u)) => Some(u.clone()),
                        _ => return refuse(Reason::Unmodelled, "URL(URL, String) base type"),
                    }
                } else {
                    return refuse(Reason::Unmodelled, "URL(URL, String) base type");
                };
                let resolved = resolve_relative_url(base_str.as_deref(), &spec);
                if ParsedUri::parse(&resolved).scheme.is_none() {
                    return self.throw_runtime(
                        "Ljava/net/MalformedURLException;",
                        Some(&format!("no protocol: {resolved}")),
                        "URL missing protocol",
                    );
                }
                resolved
            }
            "(Ljava/lang/String;Ljava/lang/String;Ljava/lang/String;)V" => {
                let proto = args
                    .get(1)
                    .map(|v| self.read_str_opt(v))
                    .transpose()?
                    .flatten()
                    .unwrap_or_default();
                let host = args
                    .get(2)
                    .map(|v| self.read_str_opt(v))
                    .transpose()?
                    .flatten()
                    .unwrap_or_default();
                let file = args
                    .get(3)
                    .map(|v| self.read_str_opt(v))
                    .transpose()?
                    .flatten()
                    .unwrap_or_default();
                if proto.is_empty() {
                    return self.throw_runtime(
                        "Ljava/net/MalformedURLException;",
                        Some("empty protocol"),
                        "URL empty protocol",
                    );
                }
                if file.is_empty() || file.starts_with('/') {
                    format!("{proto}://{host}{file}")
                } else {
                    format!("{proto}://{host}/{file}")
                }
            }
            "(Ljava/lang/String;Ljava/lang/String;ILjava/lang/String;)V" => {
                let proto = args
                    .get(1)
                    .map(|v| self.read_str_opt(v))
                    .transpose()?
                    .flatten()
                    .unwrap_or_default();
                let host = args
                    .get(2)
                    .map(|v| self.read_str_opt(v))
                    .transpose()?
                    .flatten()
                    .unwrap_or_default();
                let port = args.get(3).and_then(EvalValue::as_i32).unwrap_or(-1);
                let file = args
                    .get(4)
                    .map(|v| self.read_str_opt(v))
                    .transpose()?
                    .flatten()
                    .unwrap_or_default();
                if proto.is_empty() {
                    return self.throw_runtime(
                        "Ljava/net/MalformedURLException;",
                        Some("empty protocol"),
                        "URL empty protocol",
                    );
                }
                let host_port = if port >= 0 {
                    format!("{host}:{port}")
                } else {
                    host
                };
                if file.is_empty() || file.starts_with('/') {
                    format!("{proto}://{host_port}{file}")
                } else {
                    format!("{proto}://{host_port}/{file}")
                }
            }
            _ => return refuse(Reason::Unmodelled, "URL constructor"),
        };
        self.init_android_obj(&recv, "Ljava/net/URL;", AndroidObj::Url(raw_url))?;
        Ok(None)
    }

    pub(super) fn try_url_call(
        &mut self,
        raw: &str,
        name: &str,
        desc: &str,
    ) -> Option<EvalResult<Option<EvalValue>>> {
        let raw_owned = raw.to_owned();
        match (name, desc) {
            ("toExternalForm" | "toString", "()Ljava/lang/String;") => Some(
                self.charge(1)
                    .and_then(|()| self.alloc_str(&raw_owned).map(Some)),
            ),
            ("getProtocol", "()Ljava/lang/String;") => Some((|| {
                self.charge(1)?;
                let proto = ParsedUri::parse(&raw_owned)
                    .scheme
                    .unwrap_or("")
                    .to_ascii_lowercase();
                self.alloc_str(&proto).map(Some)
            })()),
            ("getHost", "()Ljava/lang/String;") => Some((|| {
                self.charge(1)?;
                let host = ParsedUri::parse(&raw_owned).host.unwrap_or("").to_owned();
                self.alloc_str(&host).map(Some)
            })()),
            ("getPort", "()I") => Some((|| {
                self.charge(1)?;
                let port = ParsedUri::parse(&raw_owned).port;
                Ok(Some(EvalValue::I32(port)))
            })()),
            ("getDefaultPort", "()I") => Some((|| {
                self.charge(1)?;
                let port = match ParsedUri::parse(&raw_owned)
                    .scheme
                    .map(str::to_ascii_lowercase)
                    .as_deref()
                {
                    Some("http") => 80,
                    Some("https") => 443,
                    Some("ftp") => 21,
                    _ => -1,
                };
                Ok(Some(EvalValue::I32(port)))
            })()),
            ("getPath", "()Ljava/lang/String;") => Some((|| {
                self.charge(1)?;
                let path = ParsedUri::parse(&raw_owned).path.unwrap_or("").to_owned();
                self.alloc_str(&path).map(Some)
            })()),
            ("getFile", "()Ljava/lang/String;") => Some((|| {
                self.charge(1)?;
                let parsed = ParsedUri::parse(&raw_owned);
                let path = parsed.path.unwrap_or("");
                let file = match parsed.query {
                    Some(q) => format!("{path}?{q}"),
                    None => path.to_owned(),
                };
                self.alloc_str(&file).map(Some)
            })()),
            ("getQuery", "()Ljava/lang/String;") => Some((|| {
                self.charge(1)?;
                match ParsedUri::parse(&raw_owned).query {
                    Some(q) => self.alloc_str(q).map(Some),
                    None => Ok(Some(EvalValue::Null)),
                }
            })()),
            ("openConnection", "()Ljava/net/URLConnection;") => Some((|| {
                self.charge(1)?;
                let is_https = ParsedUri::parse(&raw_owned)
                    .scheme
                    .is_some_and(|s| s.eq_ignore_ascii_case("https"));
                let conn_cls = if is_https {
                    "Ljavax/net/ssl/HttpsURLConnection;"
                } else {
                    "Ljava/net/HttpURLConnection;"
                };
                self.alloc_android_obj(
                    conn_cls,
                    AndroidObj::HttpConn {
                        url: raw_owned,
                        method: "GET".to_owned(),
                        headers: BTreeMap::new(),
                        header_bytes: 0,
                        req_body: Vec::new(),
                        event_idx: None,
                    },
                )
                .map(Some)
            })()),
            ("openStream", "()Ljava/io/InputStream;")
                if raw_owned.starts_with("jar:file:") && raw_owned.contains("!/") =>
            {
                Some((|| {
                    self.charge(1)?;
                    let Some((jar, entry)) = raw_owned
                        .strip_prefix("jar:file:")
                        .and_then(|r| r.split_once("!/"))
                    else {
                        return refuse(Reason::Unmodelled, "jar URL");
                    };
                    let bytes = if self.is_virtual_apk_path(jar) {
                        self.read_apk_entry_bounded(entry)?
                    } else {
                        None
                    };
                    match bytes {
                        Some(b) => self.new_byte_stream(&b).map(Some),
                        None => self.throw_runtime(
                            "Ljava/io/FileNotFoundException;",
                            Some(&raw_owned),
                            "jar URL entry not found",
                        ),
                    }
                })())
            }
            ("openStream", "()Ljava/io/InputStream;") => Some((|| {
                self.charge(1)?;
                let (status, body) = self.lookup_http_mock(&raw_owned);
                if let Some(sb) = self.sandbox.as_mut() {
                    sb.record_event(EvalEventKind::HttpRequest, raw_owned, "GET", None);
                }
                if status >= 400 {
                    return self.throw_runtime(
                        "Ljava/io/IOException;",
                        Some(&format!("HTTP error status {status}")),
                        "URL.openStream HTTP error",
                    );
                }
                self.charge(body.len() as u64)?;
                self.new_byte_stream(&body).map(Some)
            })()),
            _ => None,
        }
    }

    pub(super) fn try_http_conn_call(
        &mut self,
        recv_id: ObjId,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            ("setRequestMethod", "(Ljava/lang/String;)V") => {
                let method_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let method =
                        self.read_str_req(&method_arg, "HttpURLConnection.setRequestMethod(null)")?;
                    if let Some(AndroidObj::HttpConn { method: slot, .. }) =
                        self.android_obj_by_id_mut(recv_id)
                    {
                        *slot = method;
                    }
                    Ok(None)
                })())
            }
            ("getRequestMethod", "()Ljava/lang/String;") => Some((|| {
                self.charge(1)?;
                let method = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::HttpConn { method, .. }) => method.clone(),
                    _ => "GET".to_owned(),
                };
                self.alloc_str(&method).map(Some)
            })()),
            ("setRequestProperty", "(Ljava/lang/String;Ljava/lang/String;)V") => {
                let key_arg = args.get(1)?.clone();
                let val_arg = args.get(2)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let key =
                        self.read_str_req(&key_arg, "URLConnection.setRequestProperty(null)")?;
                    let val = self.read_str_opt(&val_arg)?.unwrap_or_default();
                    self.charge(
                        1u64.saturating_add(key.len() as u64)
                            .saturating_add(val.len() as u64),
                    )?;
                    if let Some(AndroidObj::HttpConn {
                        headers,
                        header_bytes,
                        ..
                    }) = self.android_obj_by_id_mut(recv_id)
                    {
                        if let Some(existing) = headers.get_mut(&key) {
                            let base = header_bytes.saturating_sub(existing.len());
                            let rem_total = MAX_HTTP_TOTAL_HEADER_BYTES.saturating_sub(base);
                            let allowed = MAX_HTTP_HEADER_VALUE_BYTES.min(rem_total);
                            let capped_val = truncate_utf8_bytes(&val, allowed);
                            *header_bytes = base.saturating_add(capped_val.len());
                            existing.clear();
                            existing.push_str(capped_val);
                        } else if headers.len() < 128 && key.len() <= MAX_HTTP_HEADER_VALUE_BYTES {
                            if let Some(rem_val) = MAX_HTTP_TOTAL_HEADER_BYTES
                                .saturating_sub(*header_bytes)
                                .checked_sub(key.len())
                            {
                                let allowed = MAX_HTTP_HEADER_VALUE_BYTES.min(rem_val);
                                let capped_val = truncate_utf8_bytes(&val, allowed);
                                *header_bytes = header_bytes
                                    .saturating_add(key.len())
                                    .saturating_add(capped_val.len());
                                headers.insert(key, capped_val.to_owned());
                            }
                        }
                    }
                    Ok(None)
                })())
            }
            ("addRequestProperty", "(Ljava/lang/String;Ljava/lang/String;)V") => {
                let key_arg = args.get(1)?.clone();
                let val_arg = args.get(2)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let key =
                        self.read_str_req(&key_arg, "URLConnection.addRequestProperty(null)")?;
                    let val = self.read_str_opt(&val_arg)?.unwrap_or_default();
                    self.charge(
                        1u64.saturating_add(key.len() as u64)
                            .saturating_add(val.len() as u64),
                    )?;
                    if let Some(AndroidObj::HttpConn {
                        headers,
                        header_bytes,
                        ..
                    }) = self.android_obj_by_id_mut(recv_id)
                    {
                        if let Some(existing) = headers.get_mut(&key) {
                            let rem_val =
                                MAX_HTTP_HEADER_VALUE_BYTES.saturating_sub(existing.len());
                            let rem_total =
                                MAX_HTTP_TOTAL_HEADER_BYTES.saturating_sub(*header_bytes);
                            let avail = rem_val.min(rem_total);
                            if let Some(after_sep) = avail.checked_sub(2) {
                                let capped_val = truncate_utf8_bytes(&val, after_sep);
                                if !capped_val.is_empty() || val.is_empty() {
                                    existing.push_str(", ");
                                    existing.push_str(capped_val);
                                    *header_bytes = header_bytes
                                        .saturating_add(2)
                                        .saturating_add(capped_val.len());
                                }
                            }
                        } else if headers.len() < 128 && key.len() <= MAX_HTTP_HEADER_VALUE_BYTES {
                            if let Some(rem_val) = MAX_HTTP_TOTAL_HEADER_BYTES
                                .saturating_sub(*header_bytes)
                                .checked_sub(key.len())
                            {
                                let allowed = MAX_HTTP_HEADER_VALUE_BYTES.min(rem_val);
                                let capped_val = truncate_utf8_bytes(&val, allowed);
                                *header_bytes = header_bytes
                                    .saturating_add(key.len())
                                    .saturating_add(capped_val.len());
                                headers.insert(key, capped_val.to_owned());
                            }
                        }
                    }
                    Ok(None)
                })())
            }
            ("getRequestProperty", "(Ljava/lang/String;)Ljava/lang/String;") => {
                let key_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let Some(key) = self.read_str_opt(&key_arg)? else {
                        return Ok(Some(EvalValue::Null));
                    };
                    let val = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::HttpConn { headers, .. }) => headers.get(&key).cloned(),
                        _ => None,
                    };
                    match val {
                        Some(v) => self.alloc_str(&v).map(Some),
                        None => Ok(Some(EvalValue::Null)),
                    }
                })())
            }
            (
                "setDoOutput" | "setDoInput" | "setUseCaches" | "setInstanceFollowRedirects",
                "(Z)V",
            )
            | (
                "setConnectTimeout"
                | "setReadTimeout"
                | "setChunkedStreamingMode"
                | "setFixedLengthStreamingMode",
                "(I)V",
            )
            | ("setFixedLengthStreamingMode", "(J)V") => Some(self.charge(1).map(|()| None)),
            ("getURL", "()Ljava/net/URL;") => Some((|| {
                self.charge(1)?;
                let url = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::HttpConn { url, .. }) => url.clone(),
                    _ => String::new(),
                };
                self.alloc_android_obj("Ljava/net/URL;", AndroidObj::Url(url))
                    .map(Some)
            })()),
            ("getOutputStream", "()Ljava/io/OutputStream;") => Some((|| {
                self.charge(1)?;
                self.alloc_android_obj(
                    "Ljava/io/OutputStream;",
                    AndroidObj::HttpReqStream {
                        conn_id: recv_id,
                        closed: false,
                    },
                )
                .map(Some)
            })()),
            ("connect", "()V") => Some((|| {
                self.charge(1)?;
                self.record_or_update_http_conn(recv_id);
                Ok(None)
            })()),
            ("getResponseCode", "()I") => Some((|| {
                self.charge(1)?;
                self.record_or_update_http_conn(recv_id);
                let url = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::HttpConn { url, .. }) => url.clone(),
                    _ => String::new(),
                };
                let (status, _) = self.lookup_http_mock(&url);
                Ok(Some(EvalValue::I32(i32::from(status))))
            })()),
            ("getResponseMessage", "()Ljava/lang/String;") => Some((|| {
                self.charge(1)?;
                self.record_or_update_http_conn(recv_id);
                let url = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::HttpConn { url, .. }) => url.clone(),
                    _ => String::new(),
                };
                let (status, _) = self.lookup_http_mock(&url);
                let msg = match status {
                    201 => "Created",
                    204 => "No Content",
                    301 => "Moved Permanently",
                    302 => "Found",
                    400 => "Bad Request",
                    401 => "Unauthorized",
                    403 => "Forbidden",
                    404 => "Not Found",
                    500 => "Internal Server Error",
                    _ => "OK",
                };
                self.alloc_str(msg).map(Some)
            })()),
            ("getInputStream", "()Ljava/io/InputStream;") => Some((|| {
                self.charge(1)?;
                self.record_or_update_http_conn(recv_id);
                let url = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::HttpConn { url, .. }) => url.clone(),
                    _ => String::new(),
                };
                let (status, body) = self.lookup_http_mock(&url);
                if status >= 400 {
                    return self.throw_runtime(
                        "Ljava/io/IOException;",
                        Some(&format!("HTTP response code: {status}")),
                        "HttpURLConnection.getInputStream HTTP error",
                    );
                }
                self.charge(body.len() as u64)?;
                self.new_byte_stream(&body).map(Some)
            })()),
            ("getErrorStream", "()Ljava/io/InputStream;") => Some((|| {
                self.charge(1)?;
                self.record_or_update_http_conn(recv_id);
                let url = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::HttpConn { url, .. }) => url.clone(),
                    _ => String::new(),
                };
                let (status, body) = self.lookup_http_mock(&url);
                if status < 400 {
                    return Ok(Some(EvalValue::Null));
                }
                self.charge(body.len() as u64)?;
                self.new_byte_stream(&body).map(Some)
            })()),
            ("getContentLength", "()I") => Some((|| {
                self.charge(1)?;
                let url = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::HttpConn { url, .. }) => url.clone(),
                    _ => String::new(),
                };
                let (_, body) = self.lookup_http_mock(&url);
                Ok(Some(EvalValue::I32(
                    i32::try_from(body.len()).unwrap_or(-1),
                )))
            })()),
            ("getContentLengthLong", "()J") => Some((|| {
                self.charge(1)?;
                let url = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::HttpConn { url, .. }) => url.clone(),
                    _ => String::new(),
                };
                let (_, body) = self.lookup_http_mock(&url);
                Ok(Some(EvalValue::I64(body.len() as i64)))
            })()),
            ("getHeaderField", "(Ljava/lang/String;)Ljava/lang/String;") => {
                let hdr_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let Some(hdr) = self.read_str_opt(&hdr_arg)? else {
                        return Ok(Some(EvalValue::Null));
                    };
                    let url = match self.android_obj_by_id(recv_id) {
                        Some(AndroidObj::HttpConn { url, .. }) => url.clone(),
                        _ => String::new(),
                    };
                    let (_, body) = self.lookup_http_mock(&url);
                    if hdr.eq_ignore_ascii_case("content-length") {
                        self.alloc_str(&body.len().to_string()).map(Some)
                    } else if hdr.eq_ignore_ascii_case("content-type") {
                        self.alloc_str("application/octet-stream").map(Some)
                    } else {
                        Ok(Some(EvalValue::Null))
                    }
                })())
            }
            ("disconnect", "()V") => Some((|| {
                self.charge(1)?;
                self.record_or_update_http_conn(recv_id);
                Ok(None)
            })()),
            _ => None,
        }
    }

    pub(super) fn try_http_req_stream_call(
        &mut self,
        recv_id: ObjId,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            ("write", "(I)V") => {
                let b = args.get(1)?.as_i32()?;
                Some(self.http_req_stream_write(recv_id, &[b as u8]))
            }
            ("write", "([B)V") => {
                let arr_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let bytes = self.read_byte_array_slice(&arr_arg, None, None)?;
                    self.http_req_stream_write(recv_id, &bytes)
                })())
            }
            ("write", "([BII)V") => {
                let arr_arg = args.get(1)?.clone();
                let off = args.get(2)?.as_i32()?;
                let len = args.get(3)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    let bytes = self.read_byte_array_slice(&arr_arg, Some(off), Some(len))?;
                    self.http_req_stream_write(recv_id, &bytes)
                })())
            }
            ("flush", "()V") => Some(self.charge(1).map(|()| None)),
            ("close", "()V") => Some((|| {
                self.charge(1)?;
                if let Some(AndroidObj::HttpReqStream { closed, .. }) =
                    self.android_obj_by_id_mut(recv_id)
                {
                    *closed = true;
                }
                Ok(None)
            })()),
            _ => None,
        }
    }

    pub(super) fn http_req_stream_write(
        &mut self,
        recv_id: ObjId,
        data: &[u8],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1u64.saturating_add(data.len() as u64))?;
        let (conn_id, closed) = match self.android_obj_by_id(recv_id) {
            Some(AndroidObj::HttpReqStream { conn_id, closed }) => (*conn_id, *closed),
            _ => return refuse(Reason::Unmodelled, "not an HttpReqStream"),
        };
        if closed {
            return self.throw_runtime(
                "Ljava/io/IOException;",
                Some("Stream closed"),
                "HttpURLConnection OutputStream closed",
            );
        }
        if let Some(sb) = self.sandbox.as_mut() {
            let (event_idx, accepted_len) = match sb.android.objects.get_mut(&conn_id) {
                Some(AndroidObj::HttpConn {
                    req_body,
                    event_idx,
                    ..
                }) => {
                    if req_body.len() >= MAX_CAPTURED_EVENT_BODY_BYTES {
                        return Ok(None);
                    }
                    let rem = MAX_CAPTURED_EVENT_BODY_BYTES.saturating_sub(req_body.len());
                    let take = data.len().min(rem);
                    if let Some(slice) = data.get(..take) {
                        req_body.extend_from_slice(slice);
                        (*event_idx, slice.len())
                    } else {
                        (None, 0)
                    }
                }
                _ => (None, 0),
            };
            if let Some(idx) = event_idx {
                if let Some(slice) = data.get(..accepted_len) {
                    sb.append_event_body(idx, slice);
                }
            }
        }
        Ok(None)
    }

    pub(super) fn try_inet_address_static_call(
        &mut self,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        const SYNTHETIC_IP: &str = "198.51.100.1";
        match (name, desc) {
            ("getByName", "(Ljava/lang/String;)Ljava/net/InetAddress;") => {
                let host_arg = args.first()?.clone();
                Some((|| {
                    self.charge(1)?;
                    let host = self
                        .read_str_opt(&host_arg)?
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| "localhost".to_owned());
                    if let Some(sb) = self.sandbox.as_mut() {
                        sb.record_event(
                            EvalEventKind::DnsLookup,
                            host.clone(),
                            format!("A {SYNTHETIC_IP}"),
                            None,
                        );
                    }
                    self.alloc_android_obj(
                        "Ljava/net/InetAddress;",
                        AndroidObj::InetAddr {
                            host,
                            ip: SYNTHETIC_IP.to_owned(),
                        },
                    )
                    .map(Some)
                })())
            }
            ("getAllByName", "(Ljava/lang/String;)[Ljava/net/InetAddress;") => {
                let host_arg = args.first()?.clone();
                Some((|| {
                    self.charge(1)?;
                    let host = self
                        .read_str_opt(&host_arg)?
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| "localhost".to_owned());
                    if let Some(sb) = self.sandbox.as_mut() {
                        sb.record_event(
                            EvalEventKind::DnsLookup,
                            host.clone(),
                            format!("A {SYNTHETIC_IP}"),
                            None,
                        );
                    }
                    let addr = self.alloc_android_obj(
                        "Ljava/net/InetAddress;",
                        AndroidObj::InetAddr {
                            host,
                            ip: SYNTHETIC_IP.to_owned(),
                        },
                    )?;
                    self.heap
                        .array("[Ljava/net/InetAddress;", ArrData::L(vec![addr]))
                        .map(Some)
                })())
            }
            ("getLocalHost" | "getLoopbackAddress", "()Ljava/net/InetAddress;") => {
                Some(self.charge(1).and_then(|()| {
                    self.alloc_android_obj(
                        "Ljava/net/InetAddress;",
                        AndroidObj::InetAddr {
                            host: "localhost".to_owned(),
                            ip: "127.0.0.1".to_owned(),
                        },
                    )
                    .map(Some)
                }))
            }
            _ => None,
        }
    }

    pub(super) fn try_inet_addr_call(
        &mut self,
        host: &str,
        ip: &str,
        name: &str,
        desc: &str,
    ) -> Option<EvalResult<Option<EvalValue>>> {
        let host_owned = host.to_owned();
        let ip_owned = ip.to_owned();
        match (name, desc) {
            ("getHostAddress", "()Ljava/lang/String;") => Some(
                self.charge(1)
                    .and_then(|()| self.alloc_str(&ip_owned).map(Some)),
            ),
            ("getHostName" | "getCanonicalHostName", "()Ljava/lang/String;") => Some(
                self.charge(1)
                    .and_then(|()| self.alloc_str(&host_owned).map(Some)),
            ),
            ("getAddress", "()[B") => Some((|| {
                self.charge(1)?;
                let octets: Vec<i8> = if ip_owned == "127.0.0.1" {
                    vec![127, 0, 0, 1]
                } else {
                    vec![198u8 as i8, 51, 100, 1]
                };
                self.heap.array("[B", ArrData::B(octets)).map(Some)
            })()),
            ("isReachable", "(I)Z") => {
                Some(self.charge(1).map(|()| Some(EvalValue::boolean(true))))
            }
            _ => None,
        }
    }

    pub(super) fn handle_inet_socket_addr_init(
        &mut self,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let Some(recv) = args.first().cloned() else {
            return refuse(Reason::Unmodelled, "InetSocketAddress.<init> receiver");
        };
        let (host, port) = match desc {
            "(Ljava/lang/String;I)V" => {
                let Some(h_arg) = args.get(1) else {
                    return refuse(Reason::Unmodelled, "InetSocketAddress host");
                };
                let host = self.read_str_req(h_arg, "InetSocketAddress(null)")?;
                let port = args.get(2).and_then(EvalValue::as_i32).unwrap_or(0);
                (host, port)
            }
            "(Ljava/net/InetAddress;I)V" => {
                let port = args.get(2).and_then(EvalValue::as_i32).unwrap_or(0);
                let host = match args.get(1) {
                    Some(EvalValue::Ref(id)) => match self.android_obj_by_id(*id) {
                        Some(AndroidObj::InetAddr { host, .. }) => host.clone(),
                        _ => "198.51.100.1".to_owned(),
                    },
                    _ => "0.0.0.0".to_owned(),
                };
                (host, port)
            }
            "(I)V" => {
                let port = args.get(1).and_then(EvalValue::as_i32).unwrap_or(0);
                ("0.0.0.0".to_owned(), port)
            }
            _ => return refuse(Reason::Unmodelled, "InetSocketAddress constructor"),
        };
        self.init_android_obj(
            &recv,
            "Ljava/net/InetSocketAddress;",
            AndroidObj::InetSocketAddr { host, port },
        )?;
        Ok(None)
    }

    pub(super) fn try_inet_socket_addr_call(
        &mut self,
        host: &str,
        port: i32,
        name: &str,
        desc: &str,
    ) -> Option<EvalResult<Option<EvalValue>>> {
        let host_owned = host.to_owned();
        match (name, desc) {
            ("getHostName" | "getHostString", "()Ljava/lang/String;") => Some(
                self.charge(1)
                    .and_then(|()| self.alloc_str(&host_owned).map(Some)),
            ),
            ("getPort", "()I") => Some(self.charge(1).map(|()| Some(EvalValue::I32(port)))),
            ("getAddress", "()Ljava/net/InetAddress;") => Some(self.charge(1).and_then(|()| {
                self.alloc_android_obj(
                    "Ljava/net/InetAddress;",
                    AndroidObj::InetAddr {
                        host: host_owned,
                        ip: "198.51.100.1".to_owned(),
                    },
                )
                .map(Some)
            })),
            _ => None,
        }
    }

    pub(super) fn record_or_update_socket_event(&mut self, socket_id: ObjId) {
        let Some(sb) = self.sandbox.as_mut() else {
            return;
        };
        let (connected, event_idx, target, detail) = match sb.android.objects.get(&socket_id) {
            Some(AndroidObj::Socket {
                host,
                port,
                connected,
                event_idx,
                ..
            }) => (
                *connected,
                *event_idx,
                format!("{host}:{port}"),
                format!("connect {host}:{port}"),
            ),
            _ => return,
        };
        if !connected {
            return;
        }
        if let Some(idx) = event_idx {
            sb.update_event(idx, Some(&target), Some(&detail));
        } else if sb.events.len() < MAX_CAPTURED_EVENTS {
            let body_opt = match sb.android.objects.get(&socket_id) {
                Some(AndroidObj::Socket { out_buf, .. }) if !out_buf.is_empty() => {
                    Some(out_buf.clone())
                }
                _ => None,
            };
            let idx = sb.record_event(EvalEventKind::SocketConnect, target, detail, body_opt);
            if let Some(AndroidObj::Socket {
                event_idx: slot, ..
            }) = sb.android.objects.get_mut(&socket_id)
            {
                *slot = idx;
            }
        }
    }

    pub(super) fn handle_socket_init(
        &mut self,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let Some(recv) = args.first().cloned() else {
            return refuse(Reason::Unmodelled, "Socket.<init> receiver");
        };
        let (host, port, connected) = match desc {
            "()V" => (String::new(), 0, false),
            "(Ljava/lang/String;I)V" => {
                let Some(h_arg) = args.get(1) else {
                    return refuse(Reason::Unmodelled, "Socket(String, int) host");
                };
                let host = self
                    .read_str_opt(h_arg)?
                    .unwrap_or_else(|| "127.0.0.1".to_owned());
                let port = args.get(2).and_then(EvalValue::as_i32).unwrap_or(0);
                (host, port, true)
            }
            "(Ljava/net/InetAddress;I)V" => {
                let Some(addr_arg) = args.get(1) else {
                    return refuse(Reason::Unmodelled, "Socket(InetAddress, int) addr");
                };
                if addr_arg.is_null() {
                    return self.throw_runtime(
                        "Ljava/lang/NullPointerException;",
                        Some("null InetAddress"),
                        "Socket(null, port)",
                    );
                }
                let host = match addr_arg {
                    EvalValue::Ref(id) => match self.android_obj_by_id(*id) {
                        Some(AndroidObj::InetAddr { host, .. }) => host.clone(),
                        _ => "198.51.100.1".to_owned(),
                    },
                    _ => "198.51.100.1".to_owned(),
                };
                let port = args.get(2).and_then(EvalValue::as_i32).unwrap_or(0);
                (host, port, true)
            }
            _ => return refuse(Reason::Unmodelled, "Socket constructor"),
        };
        self.init_android_obj(
            &recv,
            "Ljava/net/Socket;",
            AndroidObj::Socket {
                host,
                port,
                out_buf: Vec::new(),
                connected,
                closed: false,
                event_idx: None,
            },
        )?;
        if connected {
            if let EvalValue::Ref(sid) = recv {
                self.record_or_update_socket_event(sid);
            }
        }
        Ok(None)
    }

    pub(super) fn try_socket_call(
        &mut self,
        recv_id: ObjId,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            ("connect", "(Ljava/net/SocketAddress;)V" | "(Ljava/net/SocketAddress;I)V") => {
                let addr_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    if addr_arg.is_null() {
                        return self.throw_runtime(
                            "Ljava/lang/IllegalArgumentException;",
                            Some("null SocketAddress"),
                            "Socket.connect(null)",
                        );
                    }
                    let (host, port) = match addr_arg {
                        EvalValue::Ref(id) => match self.android_obj_by_id(id) {
                            Some(AndroidObj::InetSocketAddr { host, port }) => {
                                (host.clone(), *port)
                            }
                            _ => {
                                return refuse(
                                    Reason::Unmodelled,
                                    "Socket.connect unsupported SocketAddress",
                                );
                            }
                        },
                        _ => {
                            return refuse(
                                Reason::Unmodelled,
                                "Socket.connect unsupported SocketAddress",
                            );
                        }
                    };
                    if let Some(AndroidObj::Socket {
                        host: h_slot,
                        port: p_slot,
                        connected,
                        ..
                    }) = self.android_obj_by_id_mut(recv_id)
                    {
                        *h_slot = host;
                        *p_slot = port;
                        *connected = true;
                    }
                    self.record_or_update_socket_event(recv_id);
                    Ok(None)
                })())
            }
            ("getOutputStream", "()Ljava/io/OutputStream;") => Some((|| {
                self.charge(1)?;
                self.alloc_android_obj(
                    "Ljava/io/OutputStream;",
                    AndroidObj::SocketOutStream {
                        socket_id: recv_id,
                        closed: false,
                    },
                )
                .map(Some)
            })()),
            ("getInputStream", "()Ljava/io/InputStream;") => Some((|| {
                self.charge(1)?;
                self.new_byte_stream(&Vec::new()).map(Some)
            })()),
            ("close", "()V") => Some((|| {
                self.charge(1)?;
                if let Some(AndroidObj::Socket { closed, .. }) = self.android_obj_by_id_mut(recv_id)
                {
                    *closed = true;
                }
                self.record_or_update_socket_event(recv_id);
                Ok(None)
            })()),
            ("shutdownOutput", "()V") => Some((|| {
                self.charge(1)?;
                self.record_or_update_socket_event(recv_id);
                Ok(None)
            })()),
            ("shutdownInput", "()V")
            | ("setSoTimeout", "(I)V")
            | ("setTcpNoDelay" | "setKeepAlive", "(Z)V") => Some(self.charge(1).map(|()| None)),
            ("isConnected", "()Z") => Some((|| {
                self.charge(1)?;
                let connected = matches!(
                    self.android_obj_by_id(recv_id),
                    Some(AndroidObj::Socket {
                        connected: true,
                        ..
                    })
                );
                Ok(Some(EvalValue::boolean(connected)))
            })()),
            ("isClosed", "()Z") => Some((|| {
                self.charge(1)?;
                let closed = matches!(
                    self.android_obj_by_id(recv_id),
                    Some(AndroidObj::Socket { closed: true, .. })
                );
                Ok(Some(EvalValue::boolean(closed)))
            })()),
            ("getPort", "()I") => Some((|| {
                self.charge(1)?;
                let port = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::Socket { port, .. }) => *port,
                    _ => 0,
                };
                Ok(Some(EvalValue::I32(port)))
            })()),
            ("getInetAddress", "()Ljava/net/InetAddress;") => Some((|| {
                self.charge(1)?;
                let host = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::Socket { host, .. }) => host.clone(),
                    _ => "198.51.100.1".to_owned(),
                };
                self.alloc_android_obj(
                    "Ljava/net/InetAddress;",
                    AndroidObj::InetAddr {
                        host,
                        ip: "198.51.100.1".to_owned(),
                    },
                )
                .map(Some)
            })()),
            _ => None,
        }
    }

    pub(super) fn try_socket_out_stream_call(
        &mut self,
        recv_id: ObjId,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            ("write", "(I)V") => {
                let b = args.get(1)?.as_i32()?;
                Some(self.socket_out_stream_write(recv_id, &[b as u8]))
            }
            ("write", "([B)V") => {
                let arr_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let bytes = self.read_byte_array_slice(&arr_arg, None, None)?;
                    self.socket_out_stream_write(recv_id, &bytes)
                })())
            }
            ("write", "([BII)V") => {
                let arr_arg = args.get(1)?.clone();
                let off = args.get(2)?.as_i32()?;
                let len = args.get(3)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    let bytes = self.read_byte_array_slice(&arr_arg, Some(off), Some(len))?;
                    self.socket_out_stream_write(recv_id, &bytes)
                })())
            }
            ("flush", "()V") => Some(self.charge(1).map(|()| None)),
            ("close", "()V") => Some((|| {
                self.charge(1)?;
                if let Some(AndroidObj::SocketOutStream { closed, .. }) =
                    self.android_obj_by_id_mut(recv_id)
                {
                    *closed = true;
                }
                Ok(None)
            })()),
            _ => None,
        }
    }

    pub(super) fn socket_out_stream_write(
        &mut self,
        recv_id: ObjId,
        data: &[u8],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1u64.saturating_add(data.len() as u64))?;
        let (socket_id, closed) = match self.android_obj_by_id(recv_id) {
            Some(AndroidObj::SocketOutStream { socket_id, closed }) => (*socket_id, *closed),
            _ => return refuse(Reason::Unmodelled, "not a SocketOutStream"),
        };
        if closed {
            return self.throw_runtime(
                "Ljava/io/IOException;",
                Some("Stream closed"),
                "Socket OutputStream closed",
            );
        }
        if let Some(sb) = self.sandbox.as_mut() {
            let (event_idx, accepted_len) = match sb.android.objects.get_mut(&socket_id) {
                Some(AndroidObj::Socket {
                    out_buf, event_idx, ..
                }) => {
                    if out_buf.len() >= MAX_CAPTURED_EVENT_BODY_BYTES {
                        return Ok(None);
                    }
                    let rem = MAX_CAPTURED_EVENT_BODY_BYTES.saturating_sub(out_buf.len());
                    let take = data.len().min(rem);
                    if let Some(slice) = data.get(..take) {
                        out_buf.extend_from_slice(slice);
                        (*event_idx, slice.len())
                    } else {
                        (None, 0)
                    }
                }
                _ => (None, 0),
            };
            if let Some(idx) = event_idx {
                if let Some(slice) = data.get(..accepted_len) {
                    sb.append_event_body(idx, slice);
                }
            }
        }
        Ok(None)
    }

    pub(super) fn read_string_array_arg(&mut self, arr_arg: &EvalValue) -> EvalResult<Vec<String>> {
        if arr_arg.is_null() {
            return self.throw_runtime(
                "Ljava/lang/NullPointerException;",
                Some("null command array"),
                "exec(null)",
            );
        }
        let elems = {
            let Some(arr) = self.heap.array_of(arr_arg)? else {
                return self.throw_runtime(
                    "Ljava/lang/NullPointerException;",
                    Some("null command array"),
                    "exec(null)",
                );
            };
            let ArrData::L(elems) = &arr.data else {
                return refuse(Reason::Unmodelled, "expected String[]");
            };
            elems.clone()
        };
        self.charge(elems.len() as u64)?;
        let mut out = Vec::with_capacity(elems.len());
        for item in &elems {
            if let Some(s) = self.read_str_opt(item)? {
                out.push(s);
            }
        }
        Ok(out)
    }

    pub(super) fn record_process_exec(
        &mut self,
        cmd: Vec<String>,
    ) -> EvalResult<Option<EvalValue>> {
        let exe = cmd.first().cloned().unwrap_or_default();
        let full_cmd = cmd.join(" ");
        if let Some(sb) = self.sandbox.as_mut() {
            sb.record_event(EvalEventKind::ProcessExec, exe, full_cmd, None);
        }
        self.alloc_android_obj("Ljava/lang/Process;", AndroidObj::Process { cmd })
            .map(Some)
    }

    pub(super) fn try_runtime_call(
        &mut self,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            (
                "exec",
                "(Ljava/lang/String;)Ljava/lang/Process;"
                | "(Ljava/lang/String;[Ljava/lang/String;)Ljava/lang/Process;"
                | "(Ljava/lang/String;[Ljava/lang/String;Ljava/io/File;)Ljava/lang/Process;",
            ) => {
                let cmd_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let cmd_str = self.read_str_req(&cmd_arg, "Runtime.exec(null)")?;
                    let tokens: Vec<String> =
                        cmd_str.split_whitespace().map(str::to_owned).collect();
                    let exe = tokens.first().cloned().unwrap_or_default();
                    if let Some(sb) = self.sandbox.as_mut() {
                        sb.record_event(EvalEventKind::ProcessExec, exe, cmd_str, None);
                    }
                    self.alloc_android_obj(
                        "Ljava/lang/Process;",
                        AndroidObj::Process { cmd: tokens },
                    )
                    .map(Some)
                })())
            }
            (
                "exec",
                "([Ljava/lang/String;)Ljava/lang/Process;"
                | "([Ljava/lang/String;[Ljava/lang/String;)Ljava/lang/Process;"
                | "([Ljava/lang/String;[Ljava/lang/String;Ljava/io/File;)Ljava/lang/Process;",
            ) => {
                let arr_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let cmd = self.read_string_array_arg(&arr_arg)?;
                    self.record_process_exec(cmd)
                })())
            }
            ("availableProcessors", "()I") => {
                let cores = self.policy.sandbox.device.cores();
                Some(self.charge(1).map(|()| Some(EvalValue::I32(cores))))
            }
            ("maxMemory", "()J") => {
                let max = self.policy.sandbox.device.max_heap_bytes();
                Some(self.charge(1).map(|()| Some(EvalValue::I64(max))))
            }
            ("totalMemory", "()J") => {
                Some(self.charge(1).map(|()| Some(EvalValue::I64(67_108_864))))
            }
            ("freeMemory", "()J") => {
                Some(self.charge(1).map(|()| Some(EvalValue::I64(33_554_432))))
            }
            ("gc", "()V") => Some(self.charge(1).map(|()| None)),
            _ => None,
        }
    }

    pub(super) fn handle_process_builder_init(
        &mut self,
        desc: &str,
        args: &[EvalValue],
    ) -> EvalResult<Option<EvalValue>> {
        self.charge(1)?;
        let Some(recv) = args.first().cloned() else {
            return refuse(Reason::Unmodelled, "ProcessBuilder.<init> receiver");
        };
        let cmd = match desc {
            "([Ljava/lang/String;)V" => {
                let Some(arr_arg) = args.get(1).cloned() else {
                    return refuse(Reason::Unmodelled, "ProcessBuilder(String[]) arg");
                };
                self.read_string_array_arg(&arr_arg)?
            }
            "(Ljava/util/List;)V" => {
                let Some(list_arg) = args.get(1).cloned() else {
                    return refuse(Reason::Unmodelled, "ProcessBuilder(List) arg");
                };
                if list_arg.is_null() {
                    return self.throw_runtime(
                        "Ljava/lang/NullPointerException;",
                        Some("null command list"),
                        "ProcessBuilder(null)",
                    );
                }
                let raw_items = self.coll_items(&list_arg)?;
                self.charge(raw_items.len() as u64)?;
                let mut out = Vec::with_capacity(raw_items.len());
                for item in &raw_items {
                    if let Some(s) = self.read_str_opt(item)? {
                        out.push(s);
                    }
                }
                out
            }
            _ => return refuse(Reason::Unmodelled, "ProcessBuilder constructor"),
        };
        self.init_android_obj(
            &recv,
            "Ljava/lang/ProcessBuilder;",
            AndroidObj::ProcessBuilder {
                cmd,
                redirect_error: false,
            },
        )?;
        Ok(None)
    }

    pub(super) fn try_process_builder_call(
        &mut self,
        recv_id: ObjId,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            ("command", "([Ljava/lang/String;)Ljava/lang/ProcessBuilder;") => {
                let arr_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    let cmd = self.read_string_array_arg(&arr_arg)?;
                    if let Some(AndroidObj::ProcessBuilder { cmd: slot, .. }) =
                        self.android_obj_by_id_mut(recv_id)
                    {
                        *slot = cmd;
                    }
                    Ok(Some(EvalValue::Ref(recv_id)))
                })())
            }
            ("command", "(Ljava/util/List;)Ljava/lang/ProcessBuilder;") => {
                let list_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    if list_arg.is_null() {
                        return self.throw_runtime(
                            "Ljava/lang/NullPointerException;",
                            Some("null command list"),
                            "ProcessBuilder.command(null)",
                        );
                    }
                    let raw_items = self.coll_items(&list_arg)?;
                    self.charge(raw_items.len() as u64)?;
                    let mut out = Vec::with_capacity(raw_items.len());
                    for item in &raw_items {
                        if let Some(s) = self.read_str_opt(item)? {
                            out.push(s);
                        }
                    }
                    if let Some(AndroidObj::ProcessBuilder { cmd: slot, .. }) =
                        self.android_obj_by_id_mut(recv_id)
                    {
                        *slot = out;
                    }
                    Ok(Some(EvalValue::Ref(recv_id)))
                })())
            }
            ("command", "()Ljava/util/List;") => Some((|| {
                self.charge(1)?;
                let cmd = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::ProcessBuilder { cmd, .. }) => cmd.clone(),
                    _ => Vec::new(),
                };
                let mut items = Vec::with_capacity(cmd.len());
                for part in &cmd {
                    items.push(self.alloc_str(part)?);
                }
                self.new_list(items).map(Some)
            })()),
            ("redirectErrorStream", "(Z)Ljava/lang/ProcessBuilder;") => {
                let flag = args.get(1)?.as_i32()? != 0;
                Some((|| {
                    self.charge(1)?;
                    if let Some(AndroidObj::ProcessBuilder { redirect_error, .. }) =
                        self.android_obj_by_id_mut(recv_id)
                    {
                        *redirect_error = flag;
                    }
                    Ok(Some(EvalValue::Ref(recv_id)))
                })())
            }
            ("redirectErrorStream", "()Z") => Some((|| {
                self.charge(1)?;
                let flag = matches!(
                    self.android_obj_by_id(recv_id),
                    Some(AndroidObj::ProcessBuilder {
                        redirect_error: true,
                        ..
                    })
                );
                Ok(Some(EvalValue::boolean(flag)))
            })()),
            ("directory", "(Ljava/io/File;)Ljava/lang/ProcessBuilder;") => {
                Some(self.charge(1).map(|()| Some(EvalValue::Ref(recv_id))))
            }
            ("environment", "()Ljava/util/Map;") => Some(
                self.charge(1)
                    .and_then(|()| self.new_map(JMap::hash(), Vec::new()).map(Some)),
            ),
            ("start", "()Ljava/lang/Process;") => Some((|| {
                self.charge(1)?;
                let cmd = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::ProcessBuilder { cmd, .. }) => cmd.clone(),
                    _ => Vec::new(),
                };
                self.record_process_exec(cmd)
            })()),
            _ => None,
        }
    }

    pub(super) fn try_process_call(
        &mut self,
        recv_id: ObjId,
        name: &str,
        desc: &str,
        _args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            ("getInputStream" | "getErrorStream", "()Ljava/io/InputStream;") => Some((|| {
                self.charge(1)?;
                let output = match self.android_obj_by_id(recv_id) {
                    Some(AndroidObj::Process { cmd }) if name == "getInputStream" => {
                        self.getprop_output(cmd)
                    }
                    _ => String::new(),
                };
                self.new_byte_stream(output.as_bytes()).map(Some)
            })(
            )),
            ("getOutputStream", "()Ljava/io/OutputStream;") => Some((|| {
                self.charge(1)?;
                self.alloc_android_obj(
                    "Ljava/io/OutputStream;",
                    AndroidObj::SinkOutputStream { closed: false },
                )
                .map(Some)
            })()),
            ("waitFor" | "exitValue", "()I") => {
                Some(self.charge(1).map(|()| Some(EvalValue::I32(0))))
            }
            ("waitFor", "(JLjava/util/concurrent/TimeUnit;)Z") => {
                Some(self.charge(1).map(|()| Some(EvalValue::boolean(true))))
            }
            ("isAlive", "()Z") => Some(self.charge(1).map(|()| Some(EvalValue::boolean(false)))),
            ("destroy", "()V") => Some(self.charge(1).map(|()| None)),
            ("destroyForcibly", "()Ljava/lang/Process;") => {
                Some(self.charge(1).map(|()| Some(EvalValue::Ref(recv_id))))
            }
            _ => None,
        }
    }

    pub(super) fn try_sink_output_stream_call(
        &mut self,
        recv_id: ObjId,
        name: &str,
        desc: &str,
        args: &[EvalValue],
    ) -> Option<EvalResult<Option<EvalValue>>> {
        match (name, desc) {
            ("write", "(I)V") => Some((|| {
                self.charge(1)?;
                if matches!(
                    self.android_obj_by_id(recv_id),
                    Some(AndroidObj::SinkOutputStream { closed: true })
                ) {
                    return self.throw_runtime(
                        "Ljava/io/IOException;",
                        Some("Stream closed"),
                        "OutputStream closed",
                    );
                }
                Ok(None)
            })()),
            ("write", "([B)V") => {
                let arr_arg = args.get(1)?.clone();
                Some((|| {
                    self.charge(1)?;
                    if matches!(
                        self.android_obj_by_id(recv_id),
                        Some(AndroidObj::SinkOutputStream { closed: true })
                    ) {
                        return self.throw_runtime(
                            "Ljava/io/IOException;",
                            Some("Stream closed"),
                            "OutputStream closed",
                        );
                    }
                    let _ = self.read_byte_array_slice(&arr_arg, None, None)?;
                    Ok(None)
                })())
            }
            ("write", "([BII)V") => {
                let arr_arg = args.get(1)?.clone();
                let off = args.get(2)?.as_i32()?;
                let len = args.get(3)?.as_i32()?;
                Some((|| {
                    self.charge(1)?;
                    if matches!(
                        self.android_obj_by_id(recv_id),
                        Some(AndroidObj::SinkOutputStream { closed: true })
                    ) {
                        return self.throw_runtime(
                            "Ljava/io/IOException;",
                            Some("Stream closed"),
                            "OutputStream closed",
                        );
                    }
                    let _ = self.read_byte_array_slice(&arr_arg, Some(off), Some(len))?;
                    Ok(None)
                })())
            }
            ("flush", "()V") => Some(self.charge(1).map(|()| None)),
            ("close", "()V") => Some((|| {
                self.charge(1)?;
                if let Some(AndroidObj::SinkOutputStream { closed }) =
                    self.android_obj_by_id_mut(recv_id)
                {
                    *closed = true;
                }
                Ok(None)
            })()),
            _ => None,
        }
    }
}
