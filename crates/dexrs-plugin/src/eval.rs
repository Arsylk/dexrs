//! Protocol v2 stateful JVM session types and the server-neutral interactive evaluation
//! bridge (`docs/VM.md` §3–§4).
//!
//! All types in this module are additive: the Protocol v1 [`JdkOracle`](crate::JdkOracle) API
//! and every existing plugin hook remain unchanged.

use dexrs_json::{Element, JsonValue};

use crate::error::{Error, Result};
use crate::jdk::{JdkFailure, lossy_field};
use crate::value::{
    MemberRef, WireValue, collect, field, is_reference_descriptor, list_field, text_field,
};

/// A value crossing the Protocol v2 stateful JVM session boundary (`docs/VM.md` §3–§4).
///
/// Either a plain [`WireValue`] or a live handle to an object allocated inside the open JVM
/// helper session.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum SessionValue {
    /// A plain wire value (primitive, string, array, class, null, unknown, or object recipe).
    Wire(WireValue),
    /// A session-scoped handle to an object held inside the JVM helper.
    Handle {
        /// Handle identifier scoped to the open session.
        id: u64,
        /// The object's runtime class descriptor (for example `Ljava/util/ArrayList;`).
        class: Box<str>,
    },
}

impl SessionValue {
    /// Encodes the session value as JSON.
    ///
    /// [`SessionValue::Wire`] uses [`WireValue::to_json`]; [`SessionValue::Handle`] encodes as
    /// `{"t": "handle", "id": <u64>, "class": <descriptor>}`.
    #[must_use]
    pub fn to_json(&self) -> JsonValue {
        match self {
            Self::Wire(v) => v.to_json(),
            Self::Handle { id, class } => JsonValue::object([
                ("t", JsonValue::str("handle")),
                ("id", JsonValue::Number(id.to_string())),
                ("class", JsonValue::str(class)),
            ]),
        }
    }

    /// Checks the value against the decoder's rules.
    ///
    /// # Errors
    ///
    /// [`Error::Decode`] when a wire value fails [`WireValue::check`] or a handle carries a
    /// malformed class descriptor.
    pub fn check(&self) -> Result<()> {
        match self {
            Self::Wire(v) => v.check(),
            Self::Handle { class, .. } => {
                if !is_reference_descriptor(class) {
                    return Err(Error::decode(
                        "session value",
                        format!("bad handle class `{class}`"),
                    ));
                }
                Ok(())
            }
        }
    }

    /// Decodes a session value from JSON.
    ///
    /// # Errors
    ///
    /// [`Error::Decode`] when `v` is not a valid handle or wire value.
    pub fn from_json(v: &JsonValue) -> Result<Self> {
        const WHAT: &str = "session value";
        if !matches!(v, JsonValue::Object(_)) {
            return Err(Error::decode(WHAT, "not an object"));
        }
        let t = text_field(v, "t", WHAT)?;
        if &*t == "handle" {
            let id = field(v, "id", WHAT)?
                .as_u64()
                .ok_or_else(|| Error::decode(WHAT, "a handle's `id` is not a u64"))?;
            let class = text_field(v, "class", WHAT)?;
            if !is_reference_descriptor(&class) {
                return Err(Error::decode(WHAT, format!("bad handle class `{class}`")));
            }
            return Ok(Self::Handle { id, class });
        }
        WireValue::from_json(v).map(Self::Wire)
    }

    /// Parses and decodes a session value from JSON text.
    ///
    /// # Errors
    ///
    /// [`Error::Json`] for text that does not parse, else as [`from_json`](Self::from_json).
    pub fn parse(text: &str) -> Result<Self> {
        Self::from_json(&JsonValue::parse_compact(text)?)
    }
}

/// One method or constructor invocation inside an open Protocol v2 JVM session
/// (`docs/VM.md` §3–§4).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SessionCall {
    /// The member: its class descriptor, name, and method descriptor.
    pub member: MemberRef,
    /// The receiver of an instance member, or `None` for a static member or constructor.
    pub receiver: Option<SessionValue>,
    /// The arguments, in declaration order.
    pub args: Vec<SessionValue>,
}

impl SessionCall {
    /// Encodes the session call as JSON:
    /// `{"class": .., "name": .., "descriptor": .., "receiver": <value|null>, "args": [..]}`.
    #[must_use]
    pub fn to_json(&self) -> JsonValue {
        let mut v = self.member.to_json();
        if let JsonValue::Object(members) = &mut v {
            members.push((
                "receiver".to_owned(),
                self.receiver
                    .as_ref()
                    .map_or(JsonValue::Null, SessionValue::to_json),
            ));
            members.push((
                "args".to_owned(),
                JsonValue::Array(self.args.iter().map(SessionValue::to_json).collect()),
            ));
        }
        v
    }

    /// Checks the call against the decoder's rules.
    ///
    /// # Errors
    ///
    /// [`Error::Decode`] when the member is not a valid method or any value fails
    /// [`SessionValue::check`].
    pub fn check(&self) -> Result<()> {
        self.member.check()?;
        if !self.member.is_method() {
            return Err(Error::decode("session call", "the member is not a method"));
        }
        self.receiver
            .iter()
            .chain(&self.args)
            .try_for_each(SessionValue::check)
    }

    /// Decodes a session call from JSON.
    ///
    /// # Errors
    ///
    /// [`Error::Decode`] when a key is missing, the member is not a method, or a value does
    /// not decode.
    pub fn from_json(v: &JsonValue) -> Result<Self> {
        const WHAT: &str = "session call";
        let member = MemberRef::read(v, WHAT)?;
        if !member.is_method() {
            return Err(Error::decode(WHAT, "the member is not a method"));
        }
        let receiver = match field(v, "receiver", WHAT)? {
            JsonValue::Null => None,
            x => Some(SessionValue::from_json(x)?),
        };
        let args = collect(list_field(v, "args", WHAT)?, |e| match e {
            Element::Compound(item) => SessionValue::from_json(item),
            Element::Scalar(_) => Err(Error::decode(WHAT, "an argument is not an object")),
        })?;
        Ok(Self {
            member,
            receiver,
            args,
        })
    }

    /// Parses and decodes a session call from JSON text.
    ///
    /// # Errors
    ///
    /// [`Error::Json`] for text that does not parse, else as [`from_json`](Self::from_json).
    pub fn parse(text: &str) -> Result<Self> {
        Self::from_json(&JsonValue::parse_compact(text)?)
    }
}

/// The JVM helper's answer to a [`SessionCall`] (`docs/VM.md` §3–§4).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum SessionReply {
    /// The member returned a wire value or a session handle.
    Value(SessionValue),
    /// The member returned normally and is `void`.
    Void,
    /// The member threw an exception.
    Threw {
        /// The exception's class descriptor.
        class: Box<str>,
        /// The exception's message (`Throwable.getMessage()`), if any.
        message: Option<Box<str>>,
    },
    /// The helper refused the call (outside the whitelist, handle cap, or budget).
    Refused(Box<str>),
}

impl SessionReply {
    /// Encodes the session reply as JSON.
    #[must_use]
    pub fn to_json(&self) -> JsonValue {
        let reply = |k: &str| ("reply", JsonValue::str(k));
        match self {
            Self::Value(v) => JsonValue::object([reply("value"), ("value", v.to_json())]),
            Self::Void => JsonValue::object([reply("void")]),
            Self::Threw { class, message } => {
                let mut members = vec![
                    ("reply".to_owned(), JsonValue::str("threw")),
                    ("class".to_owned(), JsonValue::str(class)),
                ];
                if let Some(msg) = message {
                    members.push(("message".to_owned(), JsonValue::str(msg)));
                }
                JsonValue::Object(members)
            }
            Self::Refused(reason) => {
                JsonValue::object([reply("refused"), ("reason", JsonValue::str(reason))])
            }
        }
    }

    /// Decodes a session reply from JSON.
    ///
    /// # Errors
    ///
    /// [`Error::Decode`] when `v` is not a reply of a known kind or a part of it does not
    /// decode.
    pub fn from_json(v: &JsonValue) -> Result<Self> {
        const WHAT: &str = "session reply";
        Ok(match &*text_field(v, "reply", WHAT)? {
            "value" => Self::Value(SessionValue::from_json(field(v, "value", WHAT)?)?),
            "void" => Self::Void,
            "refused" => Self::Refused(lossy_field(v, "reason", WHAT)?),
            "threw" => {
                let class = text_field(v, "class", WHAT)?;
                if !is_reference_descriptor(&class) {
                    return Err(Error::decode(
                        WHAT,
                        format!("bad exception class `{class}`"),
                    ));
                }
                let message = match v.get("message") {
                    None | Some(JsonValue::Null) => None,
                    Some(m) => Some(
                        m.as_string()
                            .map(String::into_boxed_str)
                            .ok_or_else(|| Error::decode(WHAT, "`message` is not a string"))?,
                    ),
                };
                Self::Threw { class, message }
            }
            other => return Err(Error::decode(WHAT, format!("unknown reply `{other}`"))),
        })
    }

    /// Parses and decodes a session reply from JSON text.
    ///
    /// # Errors
    ///
    /// [`Error::Json`] for text that does not parse, else as [`from_json`](Self::from_json).
    pub fn parse(text: &str) -> Result<Self> {
        Self::from_json(&JsonValue::parse_compact(text)?)
    }
}

/// Stateful Protocol v2 JVM helper session delegate (`docs/VM.md` §3–§4).
///
/// Implemented by the `dexrs` binary over the `tools/jdkhelper` child process; library crates
/// never spawn or hold a process.
pub trait JdkSession: Send + Sync {
    /// Opens a new isolated helper session and returns its session identifier.
    ///
    /// # Errors
    ///
    /// [`JdkFailure`] on an unrecoverable helper infrastructure failure.
    fn open_session(&self) -> std::result::Result<u64, JdkFailure>;

    /// Invokes one allowlisted member within `session`.
    ///
    /// # Errors
    ///
    /// [`JdkFailure`] on an unrecoverable helper infrastructure failure.
    fn call(
        &self,
        session: u64,
        req: &SessionCall,
    ) -> std::result::Result<SessionReply, JdkFailure>;

    /// Closes `session` and drops all handles allocated inside it.
    ///
    /// # Errors
    ///
    /// [`JdkFailure`] on an unrecoverable helper infrastructure failure.
    fn close_session(&self, session: u64) -> std::result::Result<(), JdkFailure>;
}

/// A user-supplied return-value mock for interactive sandbox evaluation (`docs/VM.md` §2–§3).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct EvalMock {
    /// The mocked method or field member reference.
    pub member: MemberRef,
    /// The value returned when `member` is invoked or read.
    pub return_value: WireValue,
}

/// Optional synthetic caller frame for stack-trace inspection during interactive evaluation
/// (`docs/VM.md` §2–§3).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct EvalCallerOverride {
    /// Binary class name (for example `com.example.Main`).
    pub class_name: Box<str>,
    /// Calling method name (for example `onCreate`).
    pub method_name: Box<str>,
    /// Optional source file name (for example `Main.java`).
    pub file_name: Option<Box<str>>,
    /// 1-based line number, or `-1` when unknown.
    pub line_number: i32,
}

/// Read-only APK metadata and resources exposed to interactive sandbox evaluation
/// (`docs/VM.md` §2–§3).
pub trait EvalApkContext: Send + Sync {
    /// The APK's manifest package name, if available.
    fn package_name(&self) -> Option<&str>;

    /// The APK's manifest version code, if available.
    fn version_code(&self) -> Option<i64>;

    /// Resolves an Android string resource by its 32-bit resource ID.
    fn string_resource(&self, res_id: u32) -> Option<String>;

    /// Reads a file from the APK's `assets/` directory by relative path.
    fn read_asset(&self, path: &str) -> Option<Vec<u8>>;
}

/// Inputs and limits for one interactive method evaluation (`docs/VM.md` §3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvalRequest {
    /// Target method to invoke.
    pub method: dexrs_model::MethodId,
    /// Arguments in declaration order (receiver first for instance methods).
    pub args: Vec<WireValue>,
    /// User-supplied member mocks applied during this evaluation.
    pub mocks: Vec<EvalMock>,
    /// Maximum fuel budget for the evaluation.
    pub max_fuel: u64,
    /// Maximum call-stack depth.
    pub max_depth: usize,
    /// Whether the JVM helper may be consulted for allowlisted JDK members.
    pub use_jdk_helper: bool,
    /// Whether to record a call trace in [`EvalResponse::trace`].
    pub trace_calls: bool,
    /// Optional synthetic caller frame prepended to the call stack.
    pub caller: Option<EvalCallerOverride>,
}

/// One entry in an interactive evaluation's call trace (`docs/VM.md` §3).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct EvalTraceEntry {
    /// 0-based call depth of the invocation.
    pub depth: u16,
    /// Target method signature.
    pub method: Box<str>,
    /// Compact summary of the arguments passed to the call.
    pub args_summary: Box<str>,
    /// Compact summary of the call outcome.
    pub outcome: Box<str>,
}

/// A static field mutated during a sandboxed evaluation (`docs/VM.md` §3).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct EvalStaticChange {
    /// Field signature (for example `Lpkg/Cls;->FIELD:I`).
    pub field: Box<str>,
    /// Final value stored in the static field.
    pub value: WireValue,
}

/// Terminal outcome of an interactive evaluation (`docs/VM.md` §3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EvalStatus {
    /// The method returned a value.
    Returned,
    /// The method completed normally with a `void` return type.
    Void,
    /// The method terminated with an uncaught exception.
    Threw,
    /// Evaluation refused to proceed (budget, unmodelled operation, etc.).
    Refused,
}

/// Result of one interactive method evaluation (`docs/VM.md` §3).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvalResponse {
    /// Overall outcome status.
    pub status: EvalStatus,
    /// Returned value when `status` is [`EvalStatus::Returned`].
    pub value: Option<WireValue>,
    /// Exception class descriptor when `status` is [`EvalStatus::Threw`].
    pub threw_class: Option<Box<str>>,
    /// Exception message when `status` is [`EvalStatus::Threw`].
    pub threw_message: Option<Box<str>>,
    /// Formatted stack frames when `status` is [`EvalStatus::Threw`].
    pub stack_trace: Vec<Box<str>>,
    /// Refusal reason when `status` is [`EvalStatus::Refused`].
    pub refusal: Option<Box<str>>,
    /// Recorded call trace when [`EvalRequest::trace_calls`] was enabled.
    pub trace: Vec<EvalTraceEntry>,
    /// Static fields mutated during the sandboxed evaluation.
    pub mutated_statics: Vec<EvalStaticChange>,
    /// Total fuel consumed by the evaluation.
    pub fuel_used: u64,
}

/// Server-neutral evaluation bridge (`docs/VM.md` §3).
///
/// Implemented by the `dexrs` binary over `dexrs-vm` so `dexrs-server` can serve interactive
/// evaluation requests without depending on `dexrs-vm` or `dexrs-deobf`.
pub trait EvalService: Send + Sync {
    /// Evaluates `req.method` over `program`, using `lift` to lift method IR on demand.
    fn eval_method(
        &self,
        program: &dexrs_model::Program<'_>,
        lift: &(
             dyn Fn(dexrs_model::MethodId, &mut dexrs_ir::Fuel) -> Option<dexrs_ir::MethodIr> + Sync
         ),
        apk_ctx: Option<&dyn EvalApkContext>,
        req: &EvalRequest,
    ) -> EvalResponse;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::value::WireArray;

    #[test]
    fn session_values_round_trip() {
        let cases = [
            SessionValue::Wire(WireValue::Int(42)),
            SessionValue::Wire(WireValue::Long(i64::MIN)),
            SessionValue::Wire(WireValue::string("hello")),
            SessionValue::Wire(WireValue::Array(WireArray::Byte(vec![1, -2, 127]))),
            SessionValue::Wire(WireValue::Null("Ljava/lang/String;".into())),
            SessionValue::Handle {
                id: 0,
                class: "Ljava/util/ArrayList;".into(),
            },
            SessionValue::Handle {
                id: u64::MAX,
                class: "Ljavax/crypto/Cipher;".into(),
            },
        ];
        for v in cases {
            assert!(v.check().is_ok(), "{v:?}");
            let text = v.to_json().to_json();
            assert_eq!(SessionValue::parse(&text).unwrap(), v, "{text}");
        }
        let handle = SessionValue::Handle {
            id: 7,
            class: "Ljava/io/ByteArrayOutputStream;".into(),
        };
        assert_eq!(
            handle.to_json().to_json(),
            r#"{"t":"handle","id":7,"class":"Ljava/io/ByteArrayOutputStream;"}"#
        );
    }

    #[test]
    fn session_calls_and_replies_round_trip() {
        let call = SessionCall {
            member: MemberRef::new("Ljavax/crypto/Cipher;", "update", "([B)[B"),
            receiver: Some(SessionValue::Handle {
                id: 3,
                class: "Ljavax/crypto/Cipher;".into(),
            }),
            args: vec![SessionValue::Wire(WireValue::Array(WireArray::Byte(vec![
                10, 20, 30,
            ])))],
        };
        assert!(call.check().is_ok());
        let text = call.to_json().to_json();
        assert_eq!(SessionCall::parse(&text).unwrap(), call, "{text}");

        let static_call = SessionCall {
            member: MemberRef::new(
                "Ljavax/crypto/Cipher;",
                "getInstance",
                "(Ljava/lang/String;)Ljavax/crypto/Cipher;",
            ),
            receiver: None,
            args: vec![SessionValue::Wire(WireValue::string("AES/GCM/NoPadding"))],
        };
        assert!(static_call.check().is_ok());
        let text = static_call.to_json().to_json();
        assert!(text.contains(r#""receiver":null"#));
        assert_eq!(SessionCall::parse(&text).unwrap(), static_call, "{text}");

        let replies = [
            SessionReply::Value(SessionValue::Wire(WireValue::string("ok"))),
            SessionReply::Value(SessionValue::Handle {
                id: 19,
                class: "Ljava/util/zip/GZIPInputStream;".into(),
            }),
            SessionReply::Void,
            SessionReply::Threw {
                class: "Ljavax/crypto/BadPaddingException;".into(),
                message: Some("bad padding".into()),
            },
            SessionReply::Threw {
                class: "Ljava/lang/NullPointerException;".into(),
                message: None,
            },
            SessionReply::Refused("handle cap exceeded".into()),
        ];
        for reply in replies {
            let text = reply.to_json().to_json();
            assert_eq!(SessionReply::parse(&text).unwrap(), reply, "{text}");
        }
        // Explicit `"message": null` also decodes to `None`.
        assert_eq!(
            SessionReply::parse(
                r#"{"reply":"threw","class":"Ljava/lang/RuntimeException;","message":null}"#
            )
            .unwrap(),
            SessionReply::Threw {
                class: "Ljava/lang/RuntimeException;".into(),
                message: None,
            }
        );
    }

    #[test]
    fn malformed_session_frames_are_refused() {
        for bad in [
            r#"{"t":"handle","id":-1,"class":"Ljava/lang/Object;"}"#,
            r#"{"t":"handle","id":"1","class":"Ljava/lang/Object;"}"#,
            r#"{"t":"handle","id":1,"class":"I"}"#,
            r#"{"t":"handle","id":1}"#,
            r"42",
        ] {
            assert!(SessionValue::parse(bad).is_err(), "{bad}");
        }
        for bad in [
            r#"{"class":"Ljava/lang/Math;","name":"PI","descriptor":"D","receiver":null,"args":[]}"#,
            r#"{"class":"Ljava/lang/Math;","name":"abs","descriptor":"(I)I","args":[]}"#,
            r#"{"class":"Ljava/lang/Math;","name":"abs","descriptor":"(I)I","receiver":null,"args":[1]}"#,
        ] {
            assert!(SessionCall::parse(bad).is_err(), "{bad}");
        }
        for bad in [
            r#"{"reply":"value"}"#,
            r#"{"reply":"threw","class":"I"}"#,
            r#"{"reply":"threw","class":"Ljava/lang/Error;","message":123}"#,
            r#"{"reply":"refused"}"#,
            r#"{"reply":"other"}"#,
        ] {
            assert!(SessionReply::parse(bad).is_err(), "{bad}");
        }
    }
}
