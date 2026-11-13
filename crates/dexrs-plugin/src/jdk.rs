//! The JVM helper's trait (`docs/PLUGINS.md` §3.5) and the values that cross to it
//! (`docs/DEOBF.md` §3.4).
//!
//! A request names one whitelisted JDK member with an optional receiver and the arguments,
//! all in the value form (JDK objects as [`WireValue::Object`] recipes); a reply is a value,
//! `void`, a refusal with its reason, or the class of the exception the member threw. Every
//! request is self-contained. The process, its framing (the frame id travels outside these
//! encodings), its restarts and the per-run reply cache belong to the `dexrs` binary; no
//! library crate holds a process handle or a lock.
//!
//! Encodings:
//!
//! - request: `{"class": <descriptor>, "name": .., "descriptor": <method descriptor>,
//!   "receiver": <value> | null, "args": [<value>, ..]}`;
//! - reply: `{"reply": "value", "value": <value>}`, `{"reply": "void"}`,
//!   `{"reply": "refused", "reason": ..}` or `{"reply": "threw", "class": <descriptor>}`;
//! - identity: `{"vendor": .., "version": ..}`.
//!
//! The frame parsers read with `JsonValue::parse_compact`, so a large primitive array in a
//! frame costs about its text (see the value form, [`WireValue`]).

use std::fmt;

use dexrs_json::JsonValue;

use crate::error::{Error, Result};
use crate::value::{MemberRef, WireValue, field, optional_value, text_field, values_field};

/// The JVM helper (`docs/PLUGINS.md` §3.5), which the binary implements over a child process.
pub trait JdkOracle: Send + Sync {
    /// The helper's JDK, vendor and version; part of the cache key and of `report.json`.
    fn identity(&self) -> &JdkIdentity;

    /// Calls one member. A reply is a pure function of the request and the identity.
    ///
    /// # Errors
    ///
    /// [`JdkFailure`] for an infrastructure failure the implementation could not recover
    /// from by its retries; the stage that receives one stops the run.
    fn call(&self, req: &JdkRequest) -> std::result::Result<JdkReply, JdkFailure>;
}

/// The JVM that runs the helper.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct JdkIdentity {
    /// The JDK's vendor (`java.vendor`).
    pub vendor: Box<str>,
    /// The JDK's version (`java.version`).
    pub version: Box<str>,
}

impl JdkIdentity {
    /// The identity as JSON: `{"vendor": .., "version": ..}`.
    #[must_use]
    pub fn to_json(&self) -> JsonValue {
        JsonValue::object([
            ("vendor", JsonValue::str(&self.vendor)),
            ("version", JsonValue::str(&self.version)),
        ])
    }

    /// Decodes an identity.
    ///
    /// # Errors
    ///
    /// [`Error::Decode`] when a key is missing or not a string.
    pub fn from_json(v: &JsonValue) -> Result<Self> {
        const WHAT: &str = "JDK identity";
        Ok(Self {
            vendor: text_field(v, "vendor", WHAT)?,
            version: text_field(v, "version", WHAT)?,
        })
    }
}

impl fmt::Display for JdkIdentity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.vendor, self.version)
    }
}

/// One call of a whitelisted JDK member (`docs/DEOBF.md` §3.4).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct JdkRequest {
    /// The member: its class's descriptor, its name and its method descriptor.
    pub member: MemberRef,
    /// The receiver of an instance member, `None` for a static one.
    pub receiver: Option<WireValue>,
    /// The arguments, in declaration order.
    pub args: Vec<WireValue>,
}

impl JdkRequest {
    /// The most recipe steps one request may hold, its objects' nested recipes included: the
    /// helper's `Exec.MAX_STEPS`. The `dexrs` client refuses a request past it without
    /// sending it, and the evaluator never builds one.
    pub const MAX_RECIPE_STEPS: usize = 4096;

    /// The recipe steps of the request's JDK objects (receiver and arguments, the objects
    /// nested in arrays and in the steps' arguments included), saturating. Iterative, so
    /// that a deep value costs no stack.
    #[must_use]
    pub fn recipe_steps(&self) -> usize {
        let mut n = 0usize;
        let mut stack: Vec<&WireValue> = self.receiver.iter().chain(&self.args).collect();
        while let Some(v) = stack.pop() {
            match v {
                WireValue::Array(crate::value::WireArray::Ref { items, .. }) => {
                    stack.extend(items.iter());
                }
                WireValue::Object { build, .. } => {
                    n = n.saturating_add(build.len());
                    stack.extend(build.iter().flat_map(|step| step.args.iter()));
                }
                _ => {}
            }
        }
        n
    }

    /// The request as JSON.
    #[must_use]
    pub fn to_json(&self) -> JsonValue {
        let mut v = self.member.to_json();
        if let JsonValue::Object(members) = &mut v {
            members.push((
                "receiver".to_owned(),
                self.receiver
                    .as_ref()
                    .map_or(JsonValue::Null, WireValue::to_json),
            ));
            members.push((
                "args".to_owned(),
                JsonValue::Array(self.args.iter().map(WireValue::to_json).collect()),
            ));
        }
        v
    }

    /// Checks the request against the decoder's rules: the member is a method that passes
    /// [`MemberRef::check`], and the receiver and every argument pass [`WireValue::check`].
    /// The stage sends only requests that pass; a value that fails is unrepresentable
    /// (`docs/DEOBF.md` §6.3).
    ///
    /// # Errors
    ///
    /// [`Error::Decode`], as decoding the request's encoding would fail.
    pub fn check(&self) -> Result<()> {
        self.member.check()?;
        if !self.member.is_method() {
            return Err(Error::decode("JDK request", "the member is not a method"));
        }
        self.receiver
            .iter()
            .chain(&self.args)
            .try_for_each(WireValue::check)
    }

    /// Decodes a request.
    ///
    /// # Errors
    ///
    /// [`Error::Decode`] when a key is missing, the member is not a method, or a value does
    /// not decode.
    pub fn from_json(v: &JsonValue) -> Result<Self> {
        const WHAT: &str = "JDK request";
        let member = MemberRef::read(v, WHAT)?;
        if !member.is_method() {
            return Err(Error::decode(WHAT, "the member is not a method"));
        }
        Ok(Self {
            member,
            receiver: optional_value(v, "receiver", WHAT)?,
            args: values_field(v, "args", WHAT, 0)?,
        })
    }

    /// Parses and decodes a request from JSON text.
    ///
    /// # Errors
    ///
    /// [`Error::Json`] for text that does not parse, else as [`from_json`](Self::from_json).
    pub fn parse(text: &str) -> Result<Self> {
        Self::from_json(&JsonValue::parse_compact(text)?)
    }

    /// The fuel this call charges with `reply` as its answer (`docs/DEOBF.md` §3.3): one unit,
    /// plus, in the receiver, the arguments and the reply's value, one per element of every
    /// array and per code unit of every string, and one per recipe step and per argument of
    /// each step of every JDK object (nested ones included), so that the work of sending,
    /// replaying and caching a recipe is charged by its size, not only by its elements. It
    /// depends on the request and the reply only, so a reply served from the per-run cache
    /// charges what the request charged when the helper answered it (§1.5). Saturates at
    /// `u64::MAX`.
    #[must_use]
    pub fn fuel(&self, reply: &JdkReply) -> u64 {
        let mut n = 1u64;
        for v in self.receiver.iter().chain(&self.args) {
            n = n.saturating_add(elements(v));
        }
        if let JdkReply::Value(v) = reply {
            n = n.saturating_add(elements(v));
        }
        n
    }
}

/// The units of `v` that [`JdkRequest::fuel`] counts: a string's code units, an array's
/// elements, an object's recipe steps and their arguments and, inside a reference array or an
/// object's recipe, those of every nested value. Iterative, so that a deep value costs no
/// stack.
fn elements(v: &WireValue) -> u64 {
    let mut n = 0u64;
    let mut stack = vec![v];
    while let Some(v) = stack.pop() {
        match v {
            WireValue::String(units) => n = n.saturating_add(units.len() as u64),
            WireValue::Array(a) => {
                n = n.saturating_add(a.len() as u64);
                if let crate::value::WireArray::Ref { items, .. } = a {
                    stack.extend(items.iter());
                }
            }
            WireValue::Object { build, .. } => {
                n = n.saturating_add(build.len() as u64);
                for step in build {
                    n = n.saturating_add(step.args.len() as u64);
                    stack.extend(step.args.iter());
                }
            }
            _ => {}
        }
    }
    n
}

/// The helper's answer to one request.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum JdkReply {
    /// The member returned this value.
    Value(WireValue),
    /// The member returned normally and is `void`.
    Void,
    /// The helper refused the request (outside the whitelist, a budget or size cap), with
    /// the reason. A deterministic refusal: the call is not folded, the same way every run.
    Refused {
        /// Why.
        reason: Box<str>,
    },
    /// The member threw; the stage treats it as a refusal (`docs/DEOBF.md` §3.1).
    Threw {
        /// The exception's class, a descriptor.
        class: Box<str>,
    },
}

impl JdkReply {
    /// The reply as JSON.
    #[must_use]
    pub fn to_json(&self) -> JsonValue {
        let reply = |k: &str| ("reply", JsonValue::str(k));
        match self {
            Self::Value(v) => JsonValue::object([reply("value"), ("value", v.to_json())]),
            Self::Void => JsonValue::object([reply("void")]),
            Self::Refused { reason } => {
                JsonValue::object([reply("refused"), ("reason", JsonValue::str(reason))])
            }
            Self::Threw { class } => {
                JsonValue::object([reply("threw"), ("class", JsonValue::str(class))])
            }
        }
    }

    /// Decodes a reply.
    ///
    /// # Errors
    ///
    /// [`Error::Decode`] when `v` is not a reply of a known kind or a part of it does not
    /// decode.
    pub fn from_json(v: &JsonValue) -> Result<Self> {
        const WHAT: &str = "JDK reply";
        Ok(match &*text_field(v, "reply", WHAT)? {
            "value" => Self::Value(WireValue::from_json(field(v, "value", WHAT)?)?),
            "void" => Self::Void,
            "refused" => Self::Refused {
                reason: lossy_field(v, "reason", WHAT)?,
            },
            "threw" => {
                let class = text_field(v, "class", WHAT)?;
                if !crate::value::is_reference_descriptor(&class) {
                    return Err(Error::decode(
                        WHAT,
                        format!("bad exception class `{class}`"),
                    ));
                }
                Self::Threw { class }
            }
            other => return Err(Error::decode(WHAT, format!("unknown reply `{other}`"))),
        })
    }

    /// Parses and decodes a reply from JSON text.
    ///
    /// # Errors
    ///
    /// [`Error::Json`] for text that does not parse, else as [`from_json`](Self::from_json).
    pub fn parse(text: &str) -> Result<Self> {
        Self::from_json(&JsonValue::parse_compact(text)?)
    }
}

/// The text of string member `key`, any lone surrogate replaced by U+FFFD (for free text
/// such as reasons and notes, which only reach comments and the report).
pub(crate) fn lossy_field(v: &JsonValue, key: &str, what: &'static str) -> Result<Box<str>> {
    field(v, key, what)?
        .as_string()
        .map(String::into_boxed_str)
        .ok_or_else(|| Error::decode(what, format!("`{key}` is not a string")))
}

/// An infrastructure failure of the JVM helper or of a pipeline host: a crash, a closed
/// channel, a malformed frame or a missed deadline, after the implementation's retries
/// (`docs/DEOBF.md` §3.4). It stops the run; it never turns into "not folded".
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct JdkFailure {
    message: Box<str>,
}

impl JdkFailure {
    /// A failure described by `message`.
    #[must_use]
    pub fn new(message: impl Into<Box<str>>) -> Self {
        Self {
            message: message.into(),
        }
    }

    /// What failed.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }
}

impl fmt::Display for JdkFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for JdkFailure {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::value::{BuildStep, WireArray};

    #[test]
    fn requests_and_replies_round_trip() {
        let req = JdkRequest {
            member: MemberRef::new(
                "Ljava/math/BigInteger;",
                "divide",
                "(Ljava/math/BigInteger;)Ljava/math/BigInteger;",
            ),
            receiver: Some(WireValue::Object {
                ty: "Ljava/math/BigInteger;".into(),
                build: vec![BuildStep {
                    member: MemberRef::new("Ljava/math/BigInteger;", "<init>", "([B)V"),
                    args: vec![WireValue::Array(WireArray::Byte(vec![1, 0]))],
                }],
            }),
            args: vec![WireValue::Object {
                ty: "Ljava/math/BigInteger;".into(),
                build: vec![BuildStep {
                    member: MemberRef::new(
                        "Ljava/math/BigInteger;",
                        "valueOf",
                        "(J)Ljava/math/BigInteger;",
                    ),
                    args: vec![WireValue::Long(3)],
                }],
            }],
        };
        let text = req.to_json().to_json();
        assert!(text.starts_with(
            r#"{"class":"Ljava/math/BigInteger;","name":"divide","descriptor":"(Ljava/math/BigInteger;)Ljava/math/BigInteger;","receiver":{"t":"object""#
        ));
        assert_eq!(JdkRequest::parse(&text).unwrap(), req);
        let stat = JdkRequest {
            member: MemberRef::new("Ljava/lang/StrictMath;", "sin", "(D)D"),
            receiver: None,
            args: vec![WireValue::Double(1.0f64.to_bits())],
        };
        let text = stat.to_json().to_json();
        assert!(text.contains(r#""receiver":null"#));
        assert_eq!(JdkRequest::parse(&text).unwrap(), stat);
        for reply in [
            JdkReply::Value(WireValue::string("x")),
            JdkReply::Void,
            JdkReply::Refused {
                reason: "outside the whitelist".into(),
            },
            JdkReply::Threw {
                class: "Ljavax/crypto/BadPaddingException;".into(),
            },
        ] {
            let text = reply.to_json().to_json();
            assert_eq!(JdkReply::parse(&text).unwrap(), reply, "{text}");
        }
        assert_eq!(JdkReply::Void.to_json().to_json(), r#"{"reply":"void"}"#);
        let id = JdkIdentity {
            vendor: "Eclipse Adoptium".into(),
            version: "21.0.4".into(),
        };
        assert_eq!(JdkIdentity::from_json(&id.to_json()).unwrap(), id);
        assert_eq!(id.to_string(), "Eclipse Adoptium 21.0.4");
    }

    #[test]
    fn a_large_blob_crosses_as_one_list() {
        // A 4,000,000-byte blob for `Cipher.doFinal([B)[B` and the reply holding it: each
        // frame's tree holds one scalar list for the array, not a node per byte.
        let blob: Vec<i8> = (0..4_000_000_u32).map(|i| (i % 253) as u8 as i8).collect();
        let req = JdkRequest {
            member: MemberRef::new("Ljavax/crypto/Cipher;", "doFinal", "([B)[B"),
            receiver: Some(WireValue::Object {
                ty: "Ljavax/crypto/Cipher;".into(),
                build: vec![BuildStep {
                    member: MemberRef::new(
                        "Ljavax/crypto/Cipher;",
                        "getInstance",
                        "(Ljava/lang/String;)Ljavax/crypto/Cipher;",
                    ),
                    args: vec![WireValue::string("AES/ECB/PKCS5Padding")],
                }],
            }),
            args: vec![WireValue::Array(WireArray::Byte(blob.clone()))],
        };
        let json = req.to_json();
        let arg = &json.get("args").unwrap().items()[0];
        assert!(matches!(arg.get("v"), Some(JsonValue::Scalars(_))));
        let start = std::time::Instant::now();
        let text = json.to_json();
        assert_eq!(JdkRequest::parse(&text).unwrap(), req);
        let reply = JdkReply::Value(WireValue::Array(WireArray::Byte(blob)));
        assert_eq!(JdkReply::parse(&reply.to_json().to_json()).unwrap(), reply);
        let took = start.elapsed();
        // Well under a second in release on an idle machine; the bound catches a return to
        // a node per element only on a loaded one.
        assert!(took.as_secs() < 60, "{took:?}");
    }

    #[test]
    fn malformed_requests_and_replies_are_refused() {
        for bad in [
            r#"{"class":"Ljava/lang/Math;","name":"PI","descriptor":"D","receiver":null,"args":[]}"#,
            r#"{"class":"Ljava/lang/Math;","name":"abs","descriptor":"(I)I","args":[]}"#,
            r#"{"class":"Ljava/lang/Math;","name":"abs","descriptor":"(I)I","receiver":null}"#,
            r#"{"class":"java.lang.Math","name":"abs","descriptor":"(I)I","receiver":null,"args":[]}"#,
            r"[1]",
            r#"{"class":"#,
        ] {
            assert!(JdkRequest::parse(bad).is_err(), "{bad}");
        }
        for bad in [
            r#"{"reply":"value"}"#,
            r#"{"reply":"threw","class":"I"}"#,
            r#"{"reply":"refused"}"#,
            r#"{"reply":"maybe"}"#,
            r"{}",
        ] {
            assert!(JdkReply::parse(bad).is_err(), "{bad}");
        }
        // A request whose encoding would not decode fails its check.
        let ok = JdkRequest {
            member: MemberRef::new("Ljava/lang/StrictMath;", "sin", "(D)D"),
            receiver: None,
            args: vec![WireValue::Double(0)],
        };
        assert!(ok.check().is_ok());
        for bad in [
            JdkRequest {
                member: MemberRef::new("Ljava/lang/Math;", "PI", "D"),
                ..ok.clone()
            },
            JdkRequest {
                member: MemberRef::new("Ljava/lang/Math;", "a/b", "()V"),
                ..ok.clone()
            },
            JdkRequest {
                args: vec![WireValue::Null("I".into())],
                ..ok.clone()
            },
            JdkRequest {
                receiver: Some(WireValue::Class("La//b;".into())),
                ..ok.clone()
            },
        ] {
            assert!(bad.check().is_err(), "{bad:?}");
            assert!(
                JdkRequest::parse(&bad.to_json().to_json()).is_err(),
                "{bad:?}"
            );
        }
        let f = JdkFailure::new("the helper closed its pipe");
        assert_eq!(f.to_string(), "the helper closed its pipe");
        assert_eq!(f.message(), "the helper closed its pipe");
    }

    #[test]
    fn a_call_charges_its_elements_and_its_result() {
        let key = WireValue::Object {
            ty: "Ljavax/crypto/spec/SecretKeySpec;".into(),
            build: vec![BuildStep {
                member: MemberRef::new(
                    "Ljavax/crypto/spec/SecretKeySpec;",
                    "<init>",
                    "([BLjava/lang/String;)V",
                ),
                args: vec![
                    WireValue::Array(WireArray::Byte(vec![0; 16])),
                    WireValue::string("AES"),
                ],
            }],
        };
        let req = JdkRequest {
            member: MemberRef::new("Ljavax/crypto/Cipher;", "doFinal", "([B)[B"),
            receiver: Some(WireValue::Object {
                ty: "Ljavax/crypto/Cipher;".into(),
                build: vec![BuildStep {
                    member: MemberRef::new(
                        "Ljavax/crypto/Cipher;",
                        "init",
                        "(ILjava/security/Key;)V",
                    ),
                    args: vec![WireValue::Int(2), key],
                }],
            }),
            args: vec![WireValue::Array(WireArray::Byte(vec![1; 32]))],
        };
        // 1 + the key's 16 bytes and 3 units of "AES" + the 32 input bytes + the two recipe
        // steps (the cipher's `init`, the key's constructor) and their four arguments.
        assert_eq!(req.fuel(&JdkReply::Void), 1 + 16 + 3 + 32 + 2 + 4);
        assert_eq!(req.recipe_steps(), 2);
        let reply = JdkReply::Value(WireValue::Array(WireArray::Ref {
            ty: "[Ljava/lang/String;".into(),
            items: vec![WireValue::string("ab"), WireValue::string("c")],
        }));
        // The reply's two elements and their three code units.
        assert_eq!(req.fuel(&reply), 1 + 16 + 3 + 32 + 2 + 4 + 2 + 3);
        assert_eq!(
            req.fuel(&JdkReply::Refused { reason: "x".into() }),
            req.fuel(&JdkReply::Void)
        );
    }

    #[test]
    fn recipe_steps_charge_linearly_in_their_number() {
        // A digest fed one byte at a time: every `update(B)V` step costs its step and its
        // argument, though no step holds an element (DEOBF §3.3).
        let digest = |n: usize| {
            let mut build = vec![BuildStep {
                member: MemberRef::new(
                    "Ljava/security/MessageDigest;",
                    "getInstance",
                    "(Ljava/lang/String;)Ljava/security/MessageDigest;",
                ),
                args: vec![WireValue::string("MD5")],
            }];
            build.extend((0..n).map(|i| BuildStep {
                member: MemberRef::new("Ljava/security/MessageDigest;", "update", "(B)V"),
                args: vec![WireValue::Byte(i as i8)],
            }));
            JdkRequest {
                member: MemberRef::new("Ljava/security/MessageDigest;", "digest", "()[B"),
                receiver: Some(WireValue::Object {
                    ty: "Ljava/security/MessageDigest;".into(),
                    build,
                }),
                args: Vec::new(),
            }
        };
        for n in [0usize, 1, 100, 4000] {
            let req = digest(n);
            assert_eq!(req.recipe_steps(), n + 1);
            // 1 + "MD5" + the getInstance step and its argument + 2 per update.
            assert_eq!(req.fuel(&JdkReply::Void), 1 + 3 + 2 + 2 * n as u64);
        }
        // Objects nested in reference arrays and in step arguments count too.
        let inner = digest(3).receiver.unwrap();
        let req = JdkRequest {
            member: MemberRef::new("Ljava/util/Arrays;", "toString", "([Ljava/lang/Object;)V"),
            receiver: None,
            args: vec![WireValue::Array(WireArray::Ref {
                ty: "[Ljava/lang/Object;".into(),
                items: vec![inner.clone(), inner],
            })],
        };
        assert_eq!(req.recipe_steps(), 8);
    }
}
