//! Replacement pipelines (`docs/PLUGINS.md` §4.4): user code, out of process, that decides
//! the value of a call the built-in folds left alone. This module holds the host trait, the
//! registration ([`PipelineSpec`], [`PipelineMatcher`]) and the JSON protocol: the `hello`
//! frame, one [`PipelineRequest`] per candidate call and one [`PipelineResponse`] per request.
//!
//! Encodings (values in the value form of [`WireValue`]):
//!
//! - `hello`: `{"pipelines": [{"name": .., "version": .., "matcher": <matcher>}, ..]}`, a
//!   matcher being `{"exact": <raw id>}`, `{"owner": <raw class name>}`, `{"name": ..}`,
//!   `{"returns": <descriptor>}`, `{"descriptor": <short id suffix>}`, `{"anyOf": [..]}` or
//!   `{"allOf": [..]}`;
//! - request: `pipeline`, `id`, `owner`, `name`, `shortId`, `returnType`, `targetType`,
//!   `args` (each a value or `null`), `receiver` (a value or `null`), `rawArgs`;
//! - response: `{"action": "keep"}`, `{"action": "comment", "comment": ..}`,
//!   `{"action": "fail", "message": ..}`, or `{"action": "replace", "value": <value>}` with
//!   optional `targetType`, `cleanupArgs` (declared-argument indices) and `comment`.
//!
//! Raw ids follow the jadx plugin: the raw class name is the dotted binary name
//! (`da.ba.aa.fa`, an inner class `a.b.O$I`, a class of the default package `Foo`), and
//! `java.lang.Object` for an array type, which jadx's `ClassInfo` gives every array; the short
//! id is the name and descriptor (`s(CLjava/lang/String;)Ljava/lang/String;`); the raw id
//! joins them with a dot.
//!
//! The frame parsers read with `JsonValue::parse_compact`, so a large primitive array in a
//! frame costs about its text (see the value form, [`WireValue`]).

use std::collections::BTreeSet;

use dexrs_json::{Element, JsonValue, Scalar};

use crate::error::{Error, Result};
use crate::jdk::{JdkFailure, lossy_field};
use crate::value::{
    WireValue, collect, element_int, element_value, field, is_member_name, is_method_descriptor,
    is_reference_descriptor, is_type_descriptor, list_field, optional_value, text_field,
    values_field,
};

/// The deepest nesting of matchers (`anyOf` and `allOf` in each other) the decoder accepts.
pub const MAX_MATCHER_DEPTH: usize = 32;

/// The pipeline host (`docs/PLUGINS.md` §4.4): the binary's transport to the pipelines, or a
/// test's in-process host. dexrs calls the host; the host never calls dexrs.
pub trait PipelineHost: Send + Sync {
    /// The registered pipelines, fixed before `plan()` (announced in the `hello` frame), in
    /// registration order.
    fn pipelines(&self) -> &[PipelineSpec];

    /// Sends one request frame (a [`PipelineRequest`] as JSON text) to pipeline `pipeline`
    /// (an index into [`pipelines`](Self::pipelines)) and returns the response frame's text.
    /// Responses are cached for the run by (pipeline, request).
    ///
    /// # Errors
    ///
    /// [`JdkFailure`] for a transport failure: a missed deadline, a closed channel, a
    /// malformed frame. A pipeline's own error is a `fail` response, not an error.
    fn call(&self, pipeline: usize, frame: &str) -> std::result::Result<Box<str>, JdkFailure>;
}

/// A registered pipeline: its name, its author's version string and its matcher.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PipelineSpec {
    /// The pipeline's name.
    pub name: Box<str>,
    /// Its version; part of the cache key and of `report.json`.
    pub version: Box<str>,
    /// Which calls it is asked about.
    pub matcher: PipelineMatcher,
}

/// Which calls a pipeline is asked about (the jadx plugin's `PipelineMatcher`). A pipeline
/// whose matcher is [`Exact`](Self::Exact) at the top is an exact-id pipeline: those run
/// before predicate ones.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum PipelineMatcher {
    /// The call's raw id equals this one.
    Exact(Box<str>),
    /// The called method's raw class name equals this one.
    Owner(Box<str>),
    /// The called method's name equals this one.
    Name(Box<str>),
    /// The called method's return type equals this descriptor.
    Returns(Box<str>),
    /// The called method's short id ends with this text.
    Descriptor(Box<str>),
    /// Any of the matchers matches.
    AnyOf(Vec<PipelineMatcher>),
    /// Every matcher matches.
    AllOf(Vec<PipelineMatcher>),
}

impl PipelineMatcher {
    /// The raw id of an exact-id matcher, `None` for a predicate.
    #[must_use]
    pub fn exact_id(&self) -> Option<&str> {
        match self {
            Self::Exact(id) => Some(id),
            _ => None,
        }
    }

    /// Whether the matcher selects the call `req` describes (its `pipeline` is not read).
    #[must_use]
    pub fn matches(&self, req: &PipelineRequest) -> bool {
        match self {
            Self::Exact(id) => *req.id == **id,
            Self::Owner(owner) => *req.owner == **owner,
            Self::Name(name) => *req.name == **name,
            Self::Returns(ty) => *req.return_type == **ty,
            Self::Descriptor(suffix) => req.short_id.ends_with(&**suffix),
            Self::AnyOf(ms) => ms.iter().any(|m| m.matches(req)),
            Self::AllOf(ms) => ms.iter().all(|m| m.matches(req)),
        }
    }

    /// The matcher as JSON.
    #[must_use]
    pub fn to_json(&self) -> JsonValue {
        let one = |k: &str, v: &str| JsonValue::object([(k, JsonValue::str(v))]);
        let many = |k: &str, ms: &[Self]| {
            JsonValue::object([(k, JsonValue::Array(ms.iter().map(Self::to_json).collect()))])
        };
        match self {
            Self::Exact(v) => one("exact", v),
            Self::Owner(v) => one("owner", v),
            Self::Name(v) => one("name", v),
            Self::Returns(v) => one("returns", v),
            Self::Descriptor(v) => one("descriptor", v),
            Self::AnyOf(ms) => many("anyOf", ms),
            Self::AllOf(ms) => many("allOf", ms),
        }
    }

    /// Decodes a matcher.
    ///
    /// # Errors
    ///
    /// [`Error::Decode`] when `v` is not an object with exactly one known key, a `returns`
    /// type is not a descriptor, or matchers nest deeper than [`MAX_MATCHER_DEPTH`].
    pub fn from_json(v: &JsonValue) -> Result<Self> {
        Self::decode(v, 0)
    }

    fn decode(v: &JsonValue, depth: usize) -> Result<Self> {
        const WHAT: &str = "pipeline matcher";
        if depth >= MAX_MATCHER_DEPTH {
            return Err(Error::decode(WHAT, "matchers nest too deep"));
        }
        let [(key, _)] = v.members() else {
            return Err(Error::decode(WHAT, "not an object with one key"));
        };
        let text = || text_field(v, key, WHAT);
        Ok(match key.as_str() {
            "exact" => Self::Exact(text()?),
            "owner" => Self::Owner(text()?),
            "name" => Self::Name(text()?),
            "returns" => {
                let ty = text()?;
                if !is_type_descriptor(&ty, true) {
                    return Err(Error::decode(WHAT, format!("bad return type `{ty}`")));
                }
                Self::Returns(ty)
            }
            "descriptor" => Self::Descriptor(text()?),
            "anyOf" | "allOf" => {
                let ms = collect(list_field(v, key, WHAT)?, |e| match e {
                    Element::Compound(m) => Self::decode(m, depth + 1),
                    Element::Scalar(_) => Err(Error::decode(WHAT, "not an object with one key")),
                })?;
                if key == "anyOf" {
                    Self::AnyOf(ms)
                } else {
                    Self::AllOf(ms)
                }
            }
            other => return Err(Error::decode(WHAT, format!("unknown matcher `{other}`"))),
        })
    }
}

impl PipelineSpec {
    /// The spec as JSON: `name`, `version`, `matcher`.
    #[must_use]
    pub fn to_json(&self) -> JsonValue {
        JsonValue::object([
            ("name", JsonValue::str(&self.name)),
            ("version", JsonValue::str(&self.version)),
            ("matcher", self.matcher.to_json()),
        ])
    }

    /// Decodes a spec.
    ///
    /// # Errors
    ///
    /// [`Error::Decode`] when a key is missing, the name is empty, or the matcher does not
    /// decode.
    pub fn from_json(v: &JsonValue) -> Result<Self> {
        const WHAT: &str = "pipeline";
        let name = text_field(v, "name", WHAT)?;
        if name.is_empty() {
            return Err(Error::decode(WHAT, "empty pipeline name"));
        }
        Ok(Self {
            name,
            version: text_field(v, "version", WHAT)?,
            matcher: PipelineMatcher::from_json(field(v, "matcher", WHAT)?)?,
        })
    }
}

/// The `hello` frame announcing `specs`, as JSON text.
#[must_use]
pub fn hello_frame(specs: &[PipelineSpec]) -> String {
    JsonValue::object([(
        "pipelines",
        JsonValue::Array(specs.iter().map(PipelineSpec::to_json).collect()),
    )])
    .to_json()
}

/// The pipelines a `hello` frame announces, in registration order.
///
/// # Errors
///
/// [`Error::Json`] for text that does not parse, [`Error::Decode`] when it is not a `hello`
/// frame or two pipelines share a name.
pub fn parse_hello(text: &str) -> Result<Vec<PipelineSpec>> {
    const WHAT: &str = "hello frame";
    let v = JsonValue::parse_compact(text)?;
    let specs = collect(list_field(&v, "pipelines", WHAT)?, |e| match e {
        Element::Compound(spec) => PipelineSpec::from_json(spec),
        Element::Scalar(_) => Err(Error::decode(WHAT, "a pipeline is not an object")),
    })?;
    let mut names = BTreeSet::new();
    for s in &specs {
        if !names.insert(&*s.name) {
            return Err(Error::decode(
                WHAT,
                format!("two pipelines named `{}`", s.name),
            ));
        }
    }
    Ok(specs)
}

/// One request: a candidate call the built-ins did not fold, with what the stage proved
/// about its operands (`docs/PLUGINS.md` §4.4).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PipelineRequest {
    /// The pipeline asked.
    pub pipeline: Box<str>,
    /// The call's raw id (`da.ba.aa.fa.s(CLjava/lang/String;)Ljava/lang/String;`).
    pub id: Box<str>,
    /// The called method's raw class name (`da.ba.aa.fa`).
    pub owner: Box<str>,
    /// The called method's name.
    pub name: Box<str>,
    /// The called method's short id (`s(CLjava/lang/String;)Ljava/lang/String;`).
    pub short_id: Box<str>,
    /// The called method's return type, a descriptor.
    pub return_type: Box<str>,
    /// The type a replacement must stay assignable to (the result's type, else the return
    /// type), a descriptor.
    pub target_type: Box<str>,
    /// The declared arguments, each `None` when not constant.
    pub args: Vec<Option<WireValue>>,
    /// The receiver, `None` for a static call or one not constant.
    pub receiver: Option<WireValue>,
    /// The invoke's operands in order, the receiver first for an instance call; one the
    /// stage did not prove constant is [`WireValue::Unknown`].
    pub raw_args: Vec<WireValue>,
}

impl PipelineRequest {
    /// A request for a call of `name` with method descriptor `descriptor` on the class
    /// whose type descriptor is `class`, its raw ids derived as the jadx plugin derives them
    /// (an array class's raw class name is `java.lang.Object`). `pipeline` is empty: set it
    /// before sending.
    ///
    /// Returns `None` for a request whose frame would not decode: `class` is not a reference
    /// type descriptor, `name` not a member name, `descriptor` not a method descriptor,
    /// `target_type` not a type descriptor, or a value fails [`WireValue::check`].
    #[must_use]
    pub fn for_call(
        class: &str,
        name: &str,
        descriptor: &str,
        target_type: &str,
        receiver: Option<WireValue>,
        args: Vec<Option<WireValue>>,
        raw_args: Vec<WireValue>,
    ) -> Option<Self> {
        let values_fit = receiver
            .iter()
            .chain(args.iter().flatten())
            .chain(&raw_args)
            .all(|v| v.check().is_ok());
        if !is_reference_descriptor(class)
            || !is_member_name(name)
            || !is_method_descriptor(descriptor)
            || !is_type_descriptor(target_type, true)
            || !values_fit
        {
            return None;
        }
        let return_type = descriptor.rsplit_once(')').map(|(_, r)| r)?;
        let owner = raw_class_name(class);
        let short_id = format!("{name}{descriptor}");
        Some(Self {
            pipeline: Box::default(),
            id: format!("{owner}.{short_id}").into(),
            owner: owner.into(),
            name: name.into(),
            short_id: short_id.into(),
            return_type: return_type.into(),
            target_type: target_type.into(),
            args,
            receiver,
            raw_args,
        })
    }

    /// The request as JSON, keys in the documented order.
    #[must_use]
    pub fn to_json(&self) -> JsonValue {
        let opt = |v: &Option<WireValue>| v.as_ref().map_or(JsonValue::Null, WireValue::to_json);
        JsonValue::object([
            ("pipeline", JsonValue::str(&self.pipeline)),
            ("id", JsonValue::str(&self.id)),
            ("owner", JsonValue::str(&self.owner)),
            ("name", JsonValue::str(&self.name)),
            ("shortId", JsonValue::str(&self.short_id)),
            ("returnType", JsonValue::str(&self.return_type)),
            ("targetType", JsonValue::str(&self.target_type)),
            (
                "args",
                JsonValue::Array(self.args.iter().map(opt).collect()),
            ),
            ("receiver", opt(&self.receiver)),
            (
                "rawArgs",
                JsonValue::Array(self.raw_args.iter().map(WireValue::to_json).collect()),
            ),
        ])
    }

    /// The request frame: [`to_json`](Self::to_json) as compact text.
    #[must_use]
    pub fn frame(&self) -> String {
        self.to_json().to_json()
    }

    /// Decodes a request.
    ///
    /// # Errors
    ///
    /// [`Error::Decode`] when a key is missing, a type is not a descriptor, or a value does
    /// not decode.
    pub fn from_json(v: &JsonValue) -> Result<Self> {
        const WHAT: &str = "pipeline request";
        let return_type = text_field(v, "returnType", WHAT)?;
        let target_type = text_field(v, "targetType", WHAT)?;
        if !is_type_descriptor(&return_type, true) || !is_type_descriptor(&target_type, true) {
            return Err(Error::decode(WHAT, "a type is not a descriptor"));
        }
        let args = collect(list_field(v, "args", WHAT)?, |e| match e {
            Element::Scalar(Scalar::Null) => Ok(None),
            e => element_value(e, 0).map(Some),
        })?;
        Ok(Self {
            pipeline: text_field(v, "pipeline", WHAT)?,
            id: text_field(v, "id", WHAT)?,
            owner: text_field(v, "owner", WHAT)?,
            name: text_field(v, "name", WHAT)?,
            short_id: text_field(v, "shortId", WHAT)?,
            return_type,
            target_type,
            args,
            receiver: optional_value(v, "receiver", WHAT)?,
            raw_args: values_field(v, "rawArgs", WHAT, 0)?,
        })
    }

    /// Parses and decodes a request frame.
    ///
    /// # Errors
    ///
    /// [`Error::Json`] for text that does not parse, else as [`from_json`](Self::from_json).
    pub fn parse(text: &str) -> Result<Self> {
        Self::from_json(&JsonValue::parse_compact(text)?)
    }
}

/// The raw class name of a reference type descriptor, as jadx's
/// `ClassInfo.makeRawFullName` spells it: `Lda/ba/aa/fa;` gives `da.ba.aa.fa`, `La/b/O$I;`
/// gives `a.b.O$I`; an array type gives `java.lang.Object`, since `ClassInfo.checkClassType`
/// turns every array into `Object`.
fn raw_class_name(class: &str) -> String {
    if class.starts_with('[') {
        return "java.lang.Object".to_owned();
    }
    class
        .strip_prefix('L')
        .and_then(|c| c.strip_suffix(';'))
        .map_or_else(|| class.to_owned(), |c| c.replace('/', "."))
}

/// A pipeline's answer to one request (`docs/PLUGINS.md` §4.4).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum PipelineResponse {
    /// Decline; the next pipeline gets a turn.
    Keep,
    /// A note for the method comment, no replacement; the next pipeline gets a turn.
    Comment {
        /// The note.
        comment: Box<str>,
    },
    /// A controlled failure, counted, no replacement; the next pipeline gets a turn.
    Fail {
        /// The message.
        message: Box<str>,
    },
    /// Replace the call with `value`; the first `replace` wins.
    Replace {
        /// The replacement, which passes the value boundary of the built-in folds.
        value: WireValue,
        /// The type the replacement must stay assignable to, overriding the request's.
        target_type: Option<Box<str>>,
        /// The declared arguments whose builds the consumed-blob sweep may remove.
        cleanup_args: Vec<u32>,
        /// A note for the method comment.
        comment: Option<Box<str>>,
    },
}

impl PipelineResponse {
    /// The response as JSON; optional members of `replace` are written only when set.
    #[must_use]
    pub fn to_json(&self) -> JsonValue {
        let action = |a: &str| ("action".to_owned(), JsonValue::str(a));
        match self {
            Self::Keep => JsonValue::Object(vec![action("keep")]),
            Self::Comment { comment } => JsonValue::Object(vec![
                action("comment"),
                ("comment".to_owned(), JsonValue::str(comment)),
            ]),
            Self::Fail { message } => JsonValue::Object(vec![
                action("fail"),
                ("message".to_owned(), JsonValue::str(message)),
            ]),
            Self::Replace {
                value,
                target_type,
                cleanup_args,
                comment,
            } => {
                let mut members = vec![action("replace"), ("value".to_owned(), value.to_json())];
                if let Some(t) = target_type {
                    members.push(("targetType".to_owned(), JsonValue::str(t)));
                }
                if !cleanup_args.is_empty() {
                    members.push((
                        "cleanupArgs".to_owned(),
                        JsonValue::Array(
                            cleanup_args
                                .iter()
                                .map(|i| JsonValue::int(i64::from(*i)))
                                .collect(),
                        ),
                    ));
                }
                if let Some(c) = comment {
                    members.push(("comment".to_owned(), JsonValue::str(c)));
                }
                JsonValue::Object(members)
            }
        }
    }

    /// Decodes a response.
    ///
    /// # Errors
    ///
    /// [`Error::Decode`] when the action is unknown, a member it needs is missing or of the
    /// wrong kind, the value does not decode, or a cleanup index is not a non-negative
    /// integer.
    pub fn from_json(v: &JsonValue) -> Result<Self> {
        const WHAT: &str = "pipeline response";
        Ok(match &*text_field(v, "action", WHAT)? {
            "keep" => Self::Keep,
            "comment" => Self::Comment {
                comment: lossy_field(v, "comment", WHAT)?,
            },
            "fail" => Self::Fail {
                message: lossy_field(v, "message", WHAT)?,
            },
            "replace" => {
                let target_type = match v.get("targetType") {
                    None | Some(JsonValue::Null) => None,
                    Some(_) => {
                        let t = text_field(v, "targetType", WHAT)?;
                        if !is_type_descriptor(&t, false) {
                            return Err(Error::decode(WHAT, format!("bad target type `{t}`")));
                        }
                        Some(t)
                    }
                };
                let cleanup_args = match v.get("cleanupArgs") {
                    None | Some(JsonValue::Null) => Vec::new(),
                    Some(list) => collect(
                        list.elements()
                            .ok_or_else(|| Error::decode(WHAT, "`cleanupArgs` is not a list"))?,
                        |e| element_int(e, WHAT, "cleanup argument index"),
                    )?,
                };
                let comment = match v.get("comment") {
                    None | Some(JsonValue::Null) => None,
                    Some(_) => Some(lossy_field(v, "comment", WHAT)?),
                };
                Self::Replace {
                    value: WireValue::from_json(field(v, "value", WHAT)?)?,
                    target_type,
                    cleanup_args,
                    comment,
                }
            }
            other => return Err(Error::decode(WHAT, format!("unknown action `{other}`"))),
        })
    }

    /// Parses and decodes a response frame.
    ///
    /// # Errors
    ///
    /// [`Error::Json`] for text that does not parse, else as [`from_json`](Self::from_json).
    pub fn parse(text: &str) -> Result<Self> {
        Self::from_json(&JsonValue::parse_compact(text)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request() -> PipelineRequest {
        PipelineRequest::for_call(
            "Lda/ba/aa/fa;",
            "s",
            "(CLjava/lang/String;)Ljava/lang/String;",
            "Ljava/lang/String;",
            None,
            vec![Some(WireValue::Char(3)), None],
            vec![
                WireValue::Char(3),
                WireValue::Unknown {
                    ty: "Ljava/lang/String;".into(),
                    receiver: false,
                },
            ],
        )
        .unwrap()
    }

    #[test]
    fn requests_carry_the_raw_ids_and_round_trip() {
        let mut r = request();
        assert_eq!(
            &*r.id,
            "da.ba.aa.fa.s(CLjava/lang/String;)Ljava/lang/String;"
        );
        assert_eq!(&*r.owner, "da.ba.aa.fa");
        assert_eq!(&*r.short_id, "s(CLjava/lang/String;)Ljava/lang/String;");
        assert_eq!(&*r.return_type, "Ljava/lang/String;");
        r.pipeline = "decoder".into();
        let frame = r.frame();
        assert_eq!(
            frame,
            r#"{"pipeline":"decoder","id":"da.ba.aa.fa.s(CLjava/lang/String;)Ljava/lang/String;","owner":"da.ba.aa.fa","name":"s","shortId":"s(CLjava/lang/String;)Ljava/lang/String;","returnType":"Ljava/lang/String;","targetType":"Ljava/lang/String;","args":[{"t":"char","v":3},null],"receiver":null,"rawArgs":[{"t":"char","v":3},{"t":"unknown","type":"Ljava/lang/String;"}]}"#
        );
        assert_eq!(PipelineRequest::parse(&frame).unwrap(), r);
        assert!(PipelineRequest::for_call("La;", "m", "I", "I", None, vec![], vec![]).is_none());
        // An array receiver's raw class name is `java.lang.Object`, as jadx's `ClassInfo`
        // makes it; an inner class keeps its `$`, a default-package class has no dot.
        let call = |class: &str| {
            PipelineRequest::for_call(
                class,
                "clone",
                "()Ljava/lang/Object;",
                "Ljava/lang/Object;",
                None,
                vec![],
                vec![],
            )
            .unwrap()
        };
        let arr = call("[I");
        assert_eq!(&*arr.id, "java.lang.Object.clone()Ljava/lang/Object;");
        assert_eq!(&*arr.owner, "java.lang.Object");
        assert!(PipelineMatcher::Owner("java.lang.Object".into()).matches(&arr));
        assert_eq!(&*call("[[Ljava/lang/String;").owner, "java.lang.Object");
        let inner = call("La/b/O$I;");
        assert_eq!(&*inner.id, "a.b.O$I.clone()Ljava/lang/Object;");
        assert_eq!(&*inner.owner, "a.b.O$I");
        let top = call("LFoo;");
        assert_eq!(&*top.id, "Foo.clone()Ljava/lang/Object;");
        assert_eq!(&*top.owner, "Foo");
        for bad in [
            r#"{"pipeline":"p"}"#,
            &frame.replace(
                r#""returnType":"Ljava/lang/String;""#,
                r#""returnType":"String""#,
            ),
            &frame.replace(r#""args":[{"t":"char","v":3},null]"#, r#""args":{}"#),
        ] {
            assert!(PipelineRequest::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn requests_whose_frames_would_not_decode_are_not_built() {
        let unknown = WireValue::Unknown {
            ty: "Ljava/lang/String;".into(),
            receiver: false,
        };
        let build = |class: &str, name: &str, target: &str, arg: WireValue| {
            PipelineRequest::for_call(
                class,
                name,
                "(Ljava/lang/String;)Ljava/lang/String;",
                target,
                None,
                vec![Some(arg.clone())],
                vec![arg],
            )
        };
        assert!(build("La/O$I;", "s", "Ljava/lang/String;", unknown.clone()).is_some());
        // The review's cases: a target type and a class that are not descriptors.
        assert!(build("La/b/O$I;", "s", "not a type", unknown.clone()).is_none());
        assert!(build("I", "s", "Ljava/lang/String;", unknown.clone()).is_none());
        assert!(build("La;", "a.b", "Ljava/lang/String;", unknown.clone()).is_none());
        // A value nested past the limit, or one whose element does not fit its array.
        let mut deep = WireValue::Int(1);
        for _ in 0..200 {
            deep = WireValue::Object {
                ty: "Lx;".into(),
                build: vec![crate::value::BuildStep {
                    member: crate::value::MemberRef::new("Lx;", "<init>", "(Ljava/lang/Object;)V"),
                    args: vec![deep],
                }],
            };
        }
        assert!(build("La;", "s", "Ljava/lang/String;", deep).is_none());
        let misfit = WireValue::Array(crate::value::WireArray::Ref {
            ty: "[[I".into(),
            items: vec![WireValue::string("x")],
        });
        assert!(build("La;", "s", "Ljava/lang/String;", misfit).is_none());
        // `V` is a target type the decoder accepts, so `for_call` does too.
        let void = PipelineRequest::for_call("La;", "run", "()V", "V", None, vec![], vec![]);
        assert!(PipelineRequest::parse(&void.unwrap().frame()).is_ok());
    }

    #[test]
    fn matchers_select_as_the_plugin_does() {
        let r = request();
        let yes = [
            PipelineMatcher::Exact("da.ba.aa.fa.s(CLjava/lang/String;)Ljava/lang/String;".into()),
            PipelineMatcher::Owner("da.ba.aa.fa".into()),
            PipelineMatcher::Name("s".into()),
            PipelineMatcher::Returns("Ljava/lang/String;".into()),
            PipelineMatcher::Descriptor("(CLjava/lang/String;)Ljava/lang/String;".into()),
            PipelineMatcher::AllOf(vec![]),
            PipelineMatcher::AnyOf(vec![
                PipelineMatcher::Name("t".into()),
                PipelineMatcher::Name("s".into()),
            ]),
        ];
        for m in &yes {
            assert!(m.matches(&r), "{m:?}");
        }
        let no = [
            PipelineMatcher::Exact("da.ba.aa.fa.s()V".into()),
            PipelineMatcher::Owner("da/ba/aa/fa".into()),
            PipelineMatcher::Returns("I".into()),
            PipelineMatcher::Descriptor("(I)Ljava/lang/String;".into()),
            PipelineMatcher::AnyOf(vec![]),
            PipelineMatcher::AllOf(vec![
                PipelineMatcher::Name("s".into()),
                PipelineMatcher::Owner("x".into()),
            ]),
        ];
        for m in &no {
            assert!(!m.matches(&r), "{m:?}");
        }
        assert_eq!(yes[0].exact_id(), Some(&*r.id));
        assert_eq!(yes[1].exact_id(), None);
    }

    #[test]
    fn hello_frames_round_trip() {
        let specs = vec![
            PipelineSpec {
                name: "exact".into(),
                version: "1.0".into(),
                matcher: PipelineMatcher::Exact("a.B.c()Ljava/lang/String;".into()),
            },
            PipelineSpec {
                name: "pred".into(),
                version: "2".into(),
                matcher: PipelineMatcher::AllOf(vec![
                    PipelineMatcher::Owner("a.B".into()),
                    PipelineMatcher::AnyOf(vec![
                        PipelineMatcher::Returns("Ljava/lang/String;".into()),
                        PipelineMatcher::Descriptor("(I)I".into()),
                    ]),
                ]),
            },
        ];
        let text = hello_frame(&specs);
        assert_eq!(parse_hello(&text).unwrap(), specs);
        assert!(text.starts_with(
            r#"{"pipelines":[{"name":"exact","version":"1.0","matcher":{"exact":"a.B.c()Ljava/lang/String;"}}"#
        ));
        for bad in [
            r"{}",
            r#"{"pipelines":{}}"#,
            r#"{"pipelines":[{"name":"","version":"1","matcher":{"name":"m"}}]}"#,
            r#"{"pipelines":[{"name":"a","version":"1","matcher":{"name":"m","owner":"o"}}]}"#,
            r#"{"pipelines":[{"name":"a","version":"1","matcher":{"returns":"String"}}]}"#,
            r#"{"pipelines":[{"name":"a","version":"1","matcher":{"bogus":"x"}}]}"#,
            r#"{"pipelines":[{"name":"a","version":"1","matcher":{"anyOf":{}}}]}"#,
            r#"{"pipelines":[{"name":"a","version":"1","matcher":{"name":"m"}},{"name":"a","version":"2","matcher":{"name":"n"}}]}"#,
        ] {
            assert!(parse_hello(bad).is_err(), "{bad}");
        }
        for bad in [
            r#"{"pipelines":[1]}"#,
            r#"{"pipelines":[{"name":"a","version":"1","matcher":{"anyOf":[1,2]}}]}"#,
        ] {
            assert!(parse_hello(bad).is_err(), "{bad}");
        }
        let mut deep = r#"{"name":"m"}"#.to_owned();
        for _ in 0..MAX_MATCHER_DEPTH {
            deep = format!(r#"{{"anyOf":[{deep}]}}"#);
        }
        assert!(PipelineMatcher::from_json(&JsonValue::parse(&deep).unwrap()).is_err());
    }

    #[test]
    fn a_large_hello_reads_in_n_log_n() {
        // 100,000 pipelines: comparing every name with every earlier one took 32 s for 80,000
        // in release; the set takes well under a second on an idle machine. The bound only
        // catches the quadratic return on a loaded one.
        let n = 100_000;
        let specs: Vec<PipelineSpec> = (0..n)
            .map(|i| PipelineSpec {
                name: format!("p{i}").into(),
                version: "1".into(),
                matcher: PipelineMatcher::Name("m".into()),
            })
            .collect();
        let mut text = hello_frame(&specs);
        let start = std::time::Instant::now();
        assert_eq!(parse_hello(&text).unwrap().len(), n);
        let took = start.elapsed();
        assert!(took.as_secs() < 60, "{took:?}");
        // The last name repeats the first.
        text = text.replace(r#""name":"p99999""#, r#""name":"p0""#);
        let e = parse_hello(&text).unwrap_err();
        assert!(e.to_string().contains("two pipelines named `p0`"), "{e}");
    }

    #[test]
    fn every_response_kind_round_trips() {
        let cases = [
            (PipelineResponse::Keep, r#"{"action":"keep"}"#),
            (
                PipelineResponse::Comment {
                    comment: "seen".into(),
                },
                r#"{"action":"comment","comment":"seen"}"#,
            ),
            (
                PipelineResponse::Fail {
                    message: "bad key".into(),
                },
                r#"{"action":"fail","message":"bad key"}"#,
            ),
            (
                PipelineResponse::Replace {
                    value: WireValue::string("hello"),
                    target_type: None,
                    cleanup_args: vec![],
                    comment: None,
                },
                r#"{"action":"replace","value":{"t":"string","v":"hello"}}"#,
            ),
            (
                PipelineResponse::Replace {
                    value: WireValue::Int(4),
                    target_type: Some("I".into()),
                    cleanup_args: vec![0, 2],
                    comment: Some("decoded".into()),
                },
                r#"{"action":"replace","value":{"t":"int","v":4},"targetType":"I","cleanupArgs":[0,2],"comment":"decoded"}"#,
            ),
        ];
        for (r, text) in &cases {
            assert_eq!(r.to_json().to_json(), *text);
            assert_eq!(&PipelineResponse::parse(text).unwrap(), r);
        }
        // Optional members may be null.
        assert_eq!(
            PipelineResponse::parse(
                r#"{"action":"replace","value":{"t":"int","v":1},"targetType":null,"cleanupArgs":null,"comment":null}"#
            )
            .unwrap(),
            PipelineResponse::Replace {
                value: WireValue::Int(1),
                target_type: None,
                cleanup_args: vec![],
                comment: None
            }
        );
        // A note's lone surrogate becomes U+FFFD; notes only reach comments.
        assert_eq!(
            PipelineResponse::parse(r#"{"action":"comment","comment":"a\ud800"}"#).unwrap(),
            PipelineResponse::Comment {
                comment: "a\u{fffd}".into()
            }
        );
        // A frame read compactly decodes its lists as a tree's would.
        let text = r#"{"action":"replace","value":{"t":"[B","v":[1,2]},"cleanupArgs":[0,2]}"#;
        assert_eq!(
            PipelineResponse::parse(text).unwrap(),
            PipelineResponse::from_json(&JsonValue::parse(text).unwrap()).unwrap()
        );
        for bad in [
            r#"{"action":"replace"}"#,
            r#"{"action":"replace","value":{"t":"int","v":1},"cleanupArgs":[-1]}"#,
            r#"{"action":"replace","value":{"t":"int","v":1},"cleanupArgs":[[0]]}"#,
            r#"{"action":"replace","value":{"t":"long","v":4609434218613702700}}"#,
            r#"{"action":"replace","value":{"t":"int","v":1},"cleanupArgs":3}"#,
            r#"{"action":"replace","value":{"t":"int","v":1},"targetType":"V"}"#,
            r#"{"action":"comment"}"#,
            r#"{"action":"fail","message":1}"#,
            r#"{"action":"explode"}"#,
            r"not json",
        ] {
            assert!(PipelineResponse::parse(bad).is_err(), "{bad}");
        }
    }
}
