//! MCP `2025-03-26` (and `2024-11-05`) session state machine and JSON-RPC 2.0 dispatcher
//! (`docs/DAEMON.md` §5.1).

use std::collections::HashSet;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use dexrs_json::JsonValue;

use crate::mcp::resources::{
    get_prompt, list_prompts, list_resource_templates, list_resources, read_resource,
};
use crate::mcp::schema::{invalid_params, tool_definitions};
use crate::mcp::tools::call_tool;
use crate::mcp::{MCP_PROTOCOL_VERSION, MCP_SUPPORTED_VERSIONS};
use crate::project::ProjectManager;
use crate::rpc::{
    CancelRegistry, INVALID_REQUEST, METHOD_NOT_FOUND, RequestId, RpcErrorObject, RpcMessage,
    RpcNotification, RpcRequest, RpcResponse,
};

/// Maximum number of pre-cancelled request IDs remembered before they start executing.
const MAX_PRECANCELLED_IDS: usize = 256;

/// Isolated per-client MCP session holding protocol state and a cooperative
/// [`CancelRegistry`] (`docs/DAEMON.md` §5.1, §6).
#[derive(Debug)]
pub(crate) struct McpSession {
    manager: Arc<ProjectManager>,
    state: Mutex<SessionState>,
    cancels: CancelRegistry,
    pre_cancelled: Mutex<HashSet<RequestId>>,
}

#[derive(Debug, Default)]
struct SessionState {
    initialized: bool,
    client_ready: bool,
    protocol_version: Option<String>,
}

impl McpSession {
    /// Creates a new uninitialized MCP session backed by `manager`.
    #[must_use]
    pub(crate) fn new(manager: Arc<ProjectManager>) -> Self {
        Self {
            manager,
            state: Mutex::new(SessionState::default()),
            cancels: CancelRegistry::new(),
            pre_cancelled: Mutex::new(HashSet::new()),
        }
    }

    /// Signals cooperative cancellation for `id` immediately (safe to call from a reader
    /// thread while the request is executing on a worker thread, or even before it starts).
    pub(crate) fn cancel_request(&self, id: &RequestId) {
        if let Ok(mut pre) = self.pre_cancelled.lock() {
            if !self.cancels.cancel(id) {
                if pre.len() >= MAX_PRECANCELLED_IDS {
                    pre.clear();
                }
                pre.insert(id.clone());
            }
        }
    }

    /// Processes a `notifications/cancelled` payload immediately on the reader loop.
    pub(crate) fn handle_cancel_notification(&self, params: Option<&JsonValue>) {
        if let Some(id_val) = params.and_then(|p| p.get("requestId")) {
            if let Ok(id) = RequestId::from_json(id_val) {
                self.cancel_request(&id);
            }
        }
    }

    /// Dispatches a parsed [`RpcMessage`] (single request, notification, response, or bounded
    /// batch), returning `Some(RpcMessage)` when one or more JSON-RPC responses must be sent
    /// back, or `None` when the message consisted solely of notifications/responses.
    pub(crate) fn dispatch_message(&self, message: RpcMessage) -> Option<RpcMessage> {
        match message {
            RpcMessage::Request(req) => Some(RpcMessage::Response(self.dispatch_request(req))),
            RpcMessage::Notification(notif) => {
                self.dispatch_notification(&notif);
                None
            }
            RpcMessage::Response(_) => None,
            RpcMessage::Batch(items) => {
                let mut responses = Vec::new();
                for item in items {
                    match item {
                        RpcMessage::Request(req) => {
                            responses.push(RpcMessage::Response(self.dispatch_request(req)));
                        }
                        RpcMessage::Notification(notif) => {
                            self.dispatch_notification(&notif);
                        }
                        RpcMessage::Response(_) => {}
                        RpcMessage::Batch(_) => {
                            responses.push(RpcMessage::Response(RpcResponse::err(
                                None,
                                INVALID_REQUEST,
                                "nested JSON-RPC batches are not allowed",
                            )));
                        }
                    }
                }
                if responses.is_empty() {
                    None
                } else {
                    Some(RpcMessage::Batch(responses))
                }
            }
        }
    }

    /// Handles one JSON-RPC notification.
    pub(crate) fn dispatch_notification(&self, notif: &RpcNotification) {
        match notif.method.as_str() {
            "notifications/initialized" => {
                if let Ok(mut st) = self.state.lock() {
                    st.client_ready = true;
                }
            }
            "notifications/cancelled" => {
                self.handle_cancel_notification(notif.params.as_ref());
            }
            _ => {}
        }
    }

    /// Handles one JSON-RPC request and produces a matching [`RpcResponse`] preserving the
    /// exact [`RequestId`] type (`Int` vs `Str`).
    pub(crate) fn dispatch_request(&self, req: RpcRequest) -> RpcResponse {
        // Hold `pre_cancelled` across both registration and check/removal (same lock order as
        // `cancel_request`) so cancellation and request start are strictly linearizable.
        let guard = if let Ok(mut pre) = self.pre_cancelled.lock() {
            let guard = self.cancels.register(req.id.clone());
            if pre.remove(&req.id) {
                guard.token().store(true, Ordering::SeqCst);
            }
            guard
        } else {
            self.cancels.register(req.id.clone())
        };
        let cancel_token = guard.token();

        let outcome = match req.method.as_str() {
            "initialize" => self.handle_initialize(req.params.as_ref()),
            "ping" => Ok(JsonValue::object(std::iter::empty::<(&str, JsonValue)>())),
            other => {
                let is_init = self.state.lock().is_ok_and(|st| st.initialized);
                if !is_init {
                    return RpcResponse::err(
                        Some(req.id),
                        INVALID_REQUEST,
                        "server not initialized; call `initialize` first",
                    );
                }
                match other {
                    "tools/list" => Ok(JsonValue::object([(
                        "tools",
                        JsonValue::Array(tool_definitions()),
                    )])),
                    "tools/call" => self.handle_tools_call(req.params.as_ref(), &cancel_token),
                    "resources/list" => Ok(list_resources(&self.manager)),
                    "resources/templates/list" => Ok(list_resource_templates()),
                    "resources/read" => {
                        read_resource(&self.manager, req.params.as_ref(), &cancel_token)
                    }
                    "prompts/list" => Ok(list_prompts()),
                    "prompts/get" => get_prompt(req.params.as_ref()),
                    _ => Err(RpcErrorObject::new(
                        METHOD_NOT_FOUND,
                        format!("unknown MCP method `{other}`"),
                    )),
                }
            }
        };

        drop(guard);
        match outcome {
            Ok(result) => RpcResponse::ok(req.id, result),
            Err(error) => RpcResponse::Err {
                id: Some(req.id),
                error,
            },
        }
    }

    fn handle_initialize(&self, params: Option<&JsonValue>) -> Result<JsonValue, RpcErrorObject> {
        let requested = params
            .and_then(|p| p.get("protocolVersion"))
            .and_then(JsonValue::as_string);
        if let Some(p) = params {
            if !matches!(p, JsonValue::Object(_) | JsonValue::Null) {
                return Err(invalid_params(
                    "`params` for `initialize` must be an object",
                ));
            }
            if let Some(pv) = p.get("protocolVersion") {
                if pv.as_string().is_none() {
                    return Err(invalid_params("`params.protocolVersion` must be a string"));
                }
            }
        }

        // Negotiate cleanly: echo `2024-11-05` if specifically requested, otherwise serve
        // `2025-03-26` (per MCP version negotiation rules).
        let negotiated = match requested.as_deref() {
            Some(v) if MCP_SUPPORTED_VERSIONS.contains(&v) => v,
            _ => MCP_PROTOCOL_VERSION,
        };

        if let Ok(mut st) = self.state.lock() {
            st.initialized = true;
            st.protocol_version = Some(negotiated.to_owned());
        }

        Ok(JsonValue::object([
            ("protocolVersion", JsonValue::str(negotiated)),
            (
                "capabilities",
                JsonValue::object([
                    (
                        "tools",
                        JsonValue::object(std::iter::empty::<(&str, JsonValue)>()),
                    ),
                    (
                        "resources",
                        JsonValue::object(std::iter::empty::<(&str, JsonValue)>()),
                    ),
                    (
                        "prompts",
                        JsonValue::object(std::iter::empty::<(&str, JsonValue)>()),
                    ),
                ]),
            ),
            (
                "serverInfo",
                JsonValue::object([
                    ("name", JsonValue::str("dexrs")),
                    ("version", JsonValue::str(env!("CARGO_PKG_VERSION"))),
                ]),
            ),
        ]))
    }

    fn handle_tools_call(
        &self,
        params: Option<&JsonValue>,
        cancel: &std::sync::atomic::AtomicBool,
    ) -> Result<JsonValue, RpcErrorObject> {
        let params = params.ok_or_else(|| invalid_params("missing `params` for tools/call"))?;
        if !matches!(params, JsonValue::Object(_)) {
            return Err(invalid_params("`params` for tools/call must be an object"));
        }
        let name = params
            .get("name")
            .and_then(JsonValue::as_string)
            .ok_or_else(|| invalid_params("missing string `params.name` for tools/call"))?;
        let empty_args = JsonValue::object(std::iter::empty::<(&str, JsonValue)>());
        let args = match params.get("arguments") {
            None | Some(JsonValue::Null) => &empty_args,
            Some(obj @ JsonValue::Object(_)) => obj,
            Some(_) => {
                return Err(invalid_params(
                    "`params.arguments` for tools/call must be a JSON object",
                ));
            }
        };
        call_tool(&self.manager, &name, args, cancel)
    }
}
