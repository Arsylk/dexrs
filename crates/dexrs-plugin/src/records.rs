//! The records a hook's results reach the output and the report through
//! (`docs/PLUGINS.md` §3.4, `docs/DEOBF.md` §12.2, §12.3): a method's [`MethodDeobf`] with its
//! [`FoldRecord`]s and their [`FoldRoot`]s, refusals by reason, the sites the assumption modes
//! would fold ([`AssumptionSite`]) and pipeline notes ([`PipelineNote`]); and the stage's
//! section of `report.json`, [`StageReport`]. Each writes its JSON in a fixed key order.

use std::collections::BTreeMap;

use dexrs_json::JsonValue;
use dexrs_model::CodeUnit;

use crate::error::{Error, Result};
use crate::value::{
    MemberRef, WireValue, collect, element_int, field, list_field, optional_value, text_field,
    values_field,
};

/// The category of a fold record (`docs/DEOBF.md` §12.3), which the report counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FoldKind {
    /// Arithmetic or a conversion folded (§6.2).
    Constant,
    /// A program method call folded (§6.2).
    HelperCall,
    /// A JDK call folded, in Rust or by the JVM helper (§3).
    JdkCall,
    /// A reflective chain folded (§8.1).
    ReflectiveChain,
    /// An out-param decoder's result folded (§10.1).
    OutParam,
    /// A `StringBuilder` replay folded (§5.4).
    Builder,
    /// An opaque branch removed (§7.4).
    Branch,
    /// A reflective call made direct (§8.2).
    DeIndirection,
    /// A forwarding wrapper inlined (§9).
    InlinedWrapper,
    /// A fold that rests on an assumption mode (§11).
    Assumption,
    /// A replacement pipeline's `replace` (`docs/PLUGINS.md` §4.4).
    Pipeline,
    /// Dead feeder code removed (§7).
    Removal,
}

impl FoldKind {
    /// Every kind, in report order.
    pub const ALL: [Self; 12] = [
        Self::Constant,
        Self::HelperCall,
        Self::JdkCall,
        Self::ReflectiveChain,
        Self::OutParam,
        Self::Builder,
        Self::Branch,
        Self::DeIndirection,
        Self::InlinedWrapper,
        Self::Assumption,
        Self::Pipeline,
        Self::Removal,
    ];

    /// The kind's name in records and the report.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Constant => "constant",
            Self::HelperCall => "helper-call",
            Self::JdkCall => "jdk-call",
            Self::ReflectiveChain => "reflective-chain",
            Self::OutParam => "out-param",
            Self::Builder => "builder",
            Self::Branch => "branch",
            Self::DeIndirection => "de-indirection",
            Self::InlinedWrapper => "inlined-wrapper",
            Self::Assumption => "assumption",
            Self::Pipeline => "pipeline",
            Self::Removal => "removal",
        }
    }

    /// The kind a name gives, `None` for another name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|k| k.name() == name)
    }
}

/// What produced a folded value (`docs/DEOBF.md` §12.2); the probes re-run it (§13.2).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum FoldRoot {
    /// The outermost call whose evaluation produced the value, with its receiver and
    /// arguments as values (an opaque one as [`WireValue::Unknown`], marked `receiver` when
    /// the evaluation used it as a receiver).
    Call {
        /// The class the call names, a type descriptor.
        class: Box<str>,
        /// The method's name.
        name: Box<str>,
        /// The method's descriptor.
        descriptor: Box<str>,
        /// The receiver, `None` for a static call.
        receiver: Option<WireValue>,
        /// The arguments, in declaration order.
        args: Vec<WireValue>,
    },
    /// An element of a static array field.
    StaticElement {
        /// The field.
        field: MemberRef,
        /// The indices, outermost first.
        indices: Vec<i32>,
    },
    /// A field of a singleton held in a static field.
    SingletonField {
        /// The static field that holds the singleton.
        holder: MemberRef,
        /// The singleton's field.
        field: MemberRef,
    },
    /// Anything else, a call with an operand that has no value form included.
    Other,
}

impl FoldRoot {
    /// The root as JSON: `{"kind": "call" | "static-element" | "singleton-field" | "other",
    /// ..}`.
    #[must_use]
    pub fn to_json(&self) -> JsonValue {
        let kind = |k: &str| ("kind", JsonValue::str(k));
        match self {
            Self::Call {
                class,
                name,
                descriptor,
                receiver,
                args,
            } => JsonValue::object([
                kind("call"),
                ("class", JsonValue::str(class)),
                ("name", JsonValue::str(name)),
                ("descriptor", JsonValue::str(descriptor)),
                (
                    "receiver",
                    receiver
                        .as_ref()
                        .map_or(JsonValue::Null, WireValue::to_json),
                ),
                (
                    "args",
                    JsonValue::Array(args.iter().map(WireValue::to_json).collect()),
                ),
            ]),
            Self::StaticElement { field, indices } => JsonValue::object([
                kind("static-element"),
                ("field", field.to_json()),
                (
                    "indices",
                    JsonValue::Array(
                        indices
                            .iter()
                            .map(|i| JsonValue::int(i64::from(*i)))
                            .collect(),
                    ),
                ),
            ]),
            Self::SingletonField { holder, field } => JsonValue::object([
                kind("singleton-field"),
                ("holder", holder.to_json()),
                ("field", field.to_json()),
            ]),
            Self::Other => JsonValue::object([kind("other")]),
        }
    }

    /// Checks the root against the decoder's rules: members pass [`MemberRef::check`] (a
    /// call's is a method, a field's a field) and values pass [`WireValue::check`]. The stage
    /// records [`Other`](Self::Other) for a root that fails, so that every recorded root reads
    /// back (`docs/DEOBF.md` §13.2).
    ///
    /// # Errors
    ///
    /// [`Error::Decode`], as decoding the root's encoding would fail.
    pub fn check(&self) -> Result<()> {
        const WHAT: &str = "fold root";
        match self {
            Self::Call {
                class,
                name,
                descriptor,
                receiver,
                args,
            } => {
                let m = MemberRef::new(class, name, descriptor);
                m.check()?;
                if !m.is_method() {
                    return Err(Error::decode(WHAT, "a call's descriptor is not a method's"));
                }
                receiver.iter().chain(args).try_for_each(WireValue::check)
            }
            Self::StaticElement { field, .. } => field_check(field),
            Self::SingletonField { holder, field } => {
                field_check(holder)?;
                field_check(field)
            }
            Self::Other => Ok(()),
        }
    }

    /// Decodes a root.
    ///
    /// # Errors
    ///
    /// [`Error::Decode`] when `v` is not a root of a known kind or a part of it does not
    /// decode.
    pub fn from_json(v: &JsonValue) -> Result<Self> {
        const WHAT: &str = "fold root";
        Ok(match &*text_field(v, "kind", WHAT)? {
            "call" => {
                let m = MemberRef::read(v, WHAT)?;
                if !m.is_method() {
                    return Err(Error::decode(WHAT, "a call's descriptor is not a method's"));
                }
                Self::Call {
                    class: m.class,
                    name: m.name,
                    descriptor: m.descriptor,
                    receiver: optional_value(v, "receiver", WHAT)?,
                    args: values_field(v, "args", WHAT, 0)?,
                }
            }
            "static-element" => {
                let indices = collect(list_field(v, "indices", WHAT)?, |e| {
                    element_int(e, WHAT, "index")
                })?;
                Self::StaticElement {
                    field: field_ref(field(v, "field", WHAT)?)?,
                    indices,
                }
            }
            "singleton-field" => Self::SingletonField {
                holder: field_ref(field(v, "holder", WHAT)?)?,
                field: field_ref(field(v, "field", WHAT)?)?,
            },
            "other" => Self::Other,
            other => return Err(Error::decode(WHAT, format!("unknown kind `{other}`"))),
        })
    }
}

/// A member that must be a field.
fn field_ref(v: &JsonValue) -> Result<MemberRef> {
    let m = MemberRef::from_json(v)?;
    field_check(&m)?;
    Ok(m)
}

/// Checks a member that must be a field.
fn field_check(m: &MemberRef) -> Result<()> {
    m.check()?;
    if m.is_method() {
        return Err(Error::decode(
            "fold root",
            "a field's descriptor is a method's",
        ));
    }
    Ok(())
}

/// One fold, removal or de-indirection of a method (`docs/DEOBF.md` §12.2).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FoldRecord {
    /// The code unit of the instruction the change replaced or removed.
    pub at: CodeUnit,
    /// The category.
    pub kind: FoldKind,
    /// The folded value, `None` for a change that folds none (a removal, a
    /// de-indirection).
    pub value: Option<WireValue>,
    /// What produced the value.
    pub root: FoldRoot,
    /// The assumption the change rests on (`assumes ..`, `pipeline <name> <version>`),
    /// `None` for a sound fold.
    pub assumption: Option<Box<str>>,
}

impl FoldRecord {
    /// The record as JSON: `at`, `kind`, `value`, `root`, `assumption`, in that order.
    #[must_use]
    pub fn to_json(&self) -> JsonValue {
        JsonValue::object([
            ("at", JsonValue::int(i64::from(self.at.0))),
            ("kind", JsonValue::str(self.kind.name())),
            (
                "value",
                self.value
                    .as_ref()
                    .map_or(JsonValue::Null, WireValue::to_json),
            ),
            ("root", self.root.to_json()),
            (
                "assumption",
                self.assumption
                    .as_deref()
                    .map_or(JsonValue::Null, JsonValue::str),
            ),
        ])
    }

    /// Decodes a fold record from its JSON representation (`at`, `kind`, `value`, `root`,
    /// `assumption`), matching [`to_json`](Self::to_json). Returns `None` when any required
    /// member is missing or malformed.
    #[must_use]
    pub fn from_json(v: &JsonValue) -> Option<Self> {
        const WHAT: &str = "fold record";
        let at_raw = v.get("at")?.as_i64()?;
        let at = CodeUnit(u32::try_from(at_raw).ok()?);
        let kind_name = text_field(v, "kind", WHAT).ok()?;
        let kind = FoldKind::from_name(&kind_name)?;
        let value = optional_value(v, "value", WHAT).ok()?;
        let root = FoldRoot::from_json(field(v, "root", WHAT).ok()?).ok()?;
        let assumption = match field(v, "assumption", WHAT).ok()? {
            JsonValue::Null => None,
            _ => Some(text_field(v, "assumption", WHAT).ok()?),
        };
        Some(Self {
            at,
            kind,
            value,
            root,
            assumption,
        })
    }
}

/// A site an assumption mode would fold were it on (`docs/DEOBF.md` §11), which the report
/// counts so that a user sees what enabling the mode would give.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct AssumptionSite {
    /// The code unit of the instruction.
    pub at: CodeUnit,
    /// The mode's option name (`device-ranges`, `appended-key-cipher`).
    pub mode: &'static str,
}

/// A note a replacement pipeline attached to a call (`docs/PLUGINS.md` §4.4), printed in the
/// method comment untruncated.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PipelineNote {
    /// The code unit of the call.
    pub at: CodeUnit,
    /// The pipeline's name.
    pub pipeline: Box<str>,
    /// The note.
    pub text: Box<str>,
}

/// What the stage did and declined in one method (`docs/DEOBF.md` §1.1, §12.2): its fold
/// records in the order the stage made them, its refusals by reason, the sites the assumption
/// modes would fold, and pipeline notes. An unchanged or refused method's record has no fold
/// records but keeps the rest.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MethodDeobf {
    /// The folds, removals and de-indirections, in the order the stage made them.
    pub folds: Vec<FoldRecord>,
    /// How many times each reason refused a fold, by reason (`budget`, `verify`,
    /// `unrepresentable`, `helper-refused`, ...).
    pub refusals: BTreeMap<&'static str, u32>,
    /// The sites the assumption modes would fold, in order.
    pub would_fold: Vec<AssumptionSite>,
    /// The pipeline notes, in order.
    pub notes: Vec<PipelineNote>,
}

impl MethodDeobf {
    /// Counts one refusal for `reason`.
    pub fn refuse(&mut self, reason: &'static str) {
        let n = self.refusals.entry(reason).or_insert(0);
        *n = n.saturating_add(1);
    }

    /// The fold records of category `kind`.
    pub fn folds_of(&self, kind: FoldKind) -> impl Iterator<Item = &FoldRecord> {
        self.folds.iter().filter(move |f| f.kind == kind)
    }

    /// The record without its fold records, as an unchanged or refused method keeps it.
    #[must_use]
    pub fn without_folds(mut self) -> Self {
        self.folds.clear();
        self
    }

    /// The record as JSON: `folds`, `refusals` (by reason, in reason order), `would_fold` and
    /// `notes`, in that order.
    #[must_use]
    pub fn to_json(&self) -> JsonValue {
        JsonValue::object([
            (
                "folds",
                JsonValue::Array(self.folds.iter().map(FoldRecord::to_json).collect()),
            ),
            (
                "refusals",
                JsonValue::object(
                    self.refusals
                        .iter()
                        .map(|(k, n)| (*k, JsonValue::int(i64::from(*n)))),
                ),
            ),
            (
                "would_fold",
                JsonValue::Array(
                    self.would_fold
                        .iter()
                        .map(|s| {
                            JsonValue::object([
                                ("at", JsonValue::int(i64::from(s.at.0))),
                                ("mode", JsonValue::str(s.mode)),
                            ])
                        })
                        .collect(),
                ),
            ),
            (
                "notes",
                JsonValue::Array(
                    self.notes
                        .iter()
                        .map(|n| {
                            JsonValue::object([
                                ("at", JsonValue::int(i64::from(n.at.0))),
                                ("pipeline", JsonValue::str(&n.pipeline)),
                                ("text", JsonValue::str(&n.text)),
                            ])
                        })
                        .collect(),
                ),
            ),
        ])
    }
}

/// The stage's section of `report.json` (`docs/DEOBF.md` §12.3): JSON members in the fixed
/// order the stage gives them, which `export` writes unchanged.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StageReport {
    members: Vec<(String, JsonValue)>,
}

impl StageReport {
    /// An empty section.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            members: Vec::new(),
        }
    }

    /// Sets member `key` to `value`: in its place when the section has it, else last.
    pub fn set(&mut self, key: &str, value: JsonValue) {
        match self.members.iter_mut().find(|(k, _)| k == key) {
            Some((_, v)) => *v = value,
            None => self.members.push((key.to_owned(), value)),
        }
    }

    /// The member `key`, `None` when the section has none.
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&JsonValue> {
        self.members.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    /// The members, in order.
    #[must_use]
    pub fn members(&self) -> &[(String, JsonValue)] {
        &self.members
    }

    /// Whether the section has no member.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.members.is_empty()
    }

    /// The section as one JSON object.
    #[must_use]
    pub fn to_json(&self) -> JsonValue {
        JsonValue::Object(self.members.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call_root() -> FoldRoot {
        FoldRoot::Call {
            class: "Lda/ba/aa/fa;".into(),
            name: "s".into(),
            descriptor: "(CLjava/lang/String;)Ljava/lang/String;".into(),
            receiver: None,
            args: vec![
                WireValue::Char(7),
                WireValue::Unknown {
                    ty: "Ljava/lang/String;".into(),
                    receiver: false,
                },
            ],
        }
    }

    #[test]
    fn roots_round_trip() {
        let field = MemberRef::new("La/T;", "TABLE", "[[I");
        let roots = [
            call_root(),
            FoldRoot::Call {
                class: "Ljava/lang/String;".into(),
                name: "length".into(),
                descriptor: "()I".into(),
                receiver: Some(WireValue::string("abc")),
                args: vec![],
            },
            FoldRoot::StaticElement {
                field: field.clone(),
                indices: vec![2, -1],
            },
            FoldRoot::SingletonField {
                holder: MemberRef::new("La/S;", "INSTANCE", "La/S;"),
                field: MemberRef::new("La/S;", "key", "Ljava/lang/String;"),
            },
            FoldRoot::Other,
        ];
        for r in &roots {
            let text = r.to_json().to_json();
            for v in [
                JsonValue::parse(&text).unwrap(),
                JsonValue::parse_compact(&text).unwrap(),
            ] {
                assert_eq!(&FoldRoot::from_json(&v).unwrap(), r, "{text}");
            }
            assert!(r.check().is_ok(), "{text}");
        }
        // A root whose encoding would not decode fails its check, and the stage records
        // `Other` in its place.
        for bad in [
            FoldRoot::Call {
                class: "Lda/ba/aa/fa;".into(),
                name: "a/b".into(),
                descriptor: "()V".into(),
                receiver: None,
                args: vec![],
            },
            FoldRoot::Call {
                class: "La;".into(),
                name: "f".into(),
                descriptor: "I".into(),
                receiver: None,
                args: vec![],
            },
            FoldRoot::Call {
                class: "La;".into(),
                name: "m".into(),
                descriptor: "(I)V".into(),
                receiver: None,
                args: vec![WireValue::Null("I".into())],
            },
            FoldRoot::StaticElement {
                field: MemberRef::new("La//T;", "TABLE", "[I"),
                indices: vec![0],
            },
            FoldRoot::SingletonField {
                holder: MemberRef::new("La/S;", "INSTANCE", "La/S;"),
                field: MemberRef::new("La/S;", "key", "()V"),
            },
        ] {
            assert!(bad.check().is_err(), "{bad:?}");
            let text = bad.to_json().to_json();
            assert!(
                FoldRoot::from_json(&JsonValue::parse(&text).unwrap()).is_err(),
                "{text}"
            );
        }
        assert_eq!(
            call_root().to_json().to_json(),
            r#"{"kind":"call","class":"Lda/ba/aa/fa;","name":"s","descriptor":"(CLjava/lang/String;)Ljava/lang/String;","receiver":null,"args":[{"t":"char","v":7},{"t":"unknown","type":"Ljava/lang/String;"}]}"#
        );
        for bad in [
            r#"{"kind":"call","class":"La;","name":"m","descriptor":"I","receiver":null,"args":[]}"#,
            r#"{"kind":"call","class":"La;","name":"m","descriptor":"()V","args":[]}"#,
            r#"{"kind":"static-element","field":{"class":"La;","name":"f","descriptor":"()V"},"indices":[]}"#,
            r#"{"kind":"static-element","field":{"class":"La;","name":"f","descriptor":"I"},"indices":[1.5]}"#,
            r#"{"kind":"singleton-field","holder":{"class":"La;","name":"f","descriptor":"La;"}}"#,
            r#"{"kind":"nope"}"#,
            r"{}",
        ] {
            let v = JsonValue::parse(bad).unwrap();
            assert!(FoldRoot::from_json(&v).is_err(), "{bad}");
        }
    }

    #[test]
    fn records_write_their_keys_in_order() {
        let mut d = MethodDeobf::default();
        d.folds.push(FoldRecord {
            at: CodeUnit(0x12),
            kind: FoldKind::HelperCall,
            value: Some(WireValue::string("hi")),
            root: call_root(),
            assumption: None,
        });
        d.folds.push(FoldRecord {
            at: CodeUnit(0x20),
            kind: FoldKind::Removal,
            value: None,
            root: FoldRoot::Other,
            assumption: Some("pipeline p 1".into()),
        });
        d.refuse("unrepresentable");
        d.refuse("budget");
        d.refuse("unrepresentable");
        d.would_fold.push(AssumptionSite {
            at: CodeUnit(3),
            mode: "device-ranges",
        });
        d.notes.push(PipelineNote {
            at: CodeUnit(4),
            pipeline: "p".into(),
            text: "seen".into(),
        });
        let text = d.to_json().to_json();
        assert!(
            text.starts_with(
                r#"{"folds":[{"at":18,"kind":"helper-call","value":{"t":"string","v":"hi"},"root":{"kind":"call","#
            ),
            "{text}"
        );
        assert!(text.contains(r#"{"at":32,"kind":"removal","value":null,"root":{"kind":"other"},"assumption":"pipeline p 1"}"#));
        assert!(text.contains(r#""refusals":{"budget":1,"unrepresentable":2}"#));
        assert!(text.ends_with(
            r#""would_fold":[{"at":3,"mode":"device-ranges"}],"notes":[{"at":4,"pipeline":"p","text":"seen"}]}"#
        ));
        assert_eq!(d.folds_of(FoldKind::Removal).count(), 1);
        let bare = d.clone().without_folds();
        assert!(bare.folds.is_empty());
        assert_eq!(bare.refusals, d.refusals);
        for k in FoldKind::ALL {
            assert_eq!(FoldKind::from_name(k.name()), Some(k));
        }
        assert_eq!(FoldKind::from_name("bogus"), None);
    }

    #[test]
    fn stage_reports_keep_their_order() {
        let mut r = StageReport::new();
        assert!(r.is_empty());
        r.set("assumptions", JsonValue::Array(vec![]));
        r.set("folds", JsonValue::int(3));
        r.set("assumptions", JsonValue::int(1));
        assert_eq!(r.to_json().to_json(), r#"{"assumptions":1,"folds":3}"#);
        assert_eq!(r.get("folds"), Some(&JsonValue::int(3)));
        assert_eq!(r.members().len(), 2);
        assert!(r.get("nope").is_none());
    }

    #[test]
    fn fold_records_round_trip() {
        let records = [
            FoldRecord {
                at: CodeUnit(0x12),
                kind: FoldKind::HelperCall,
                value: Some(WireValue::string("hello")),
                root: call_root(),
                assumption: None,
            },
            FoldRecord {
                at: CodeUnit(0x20),
                kind: FoldKind::Removal,
                value: None,
                root: FoldRoot::Other,
                assumption: Some("pipeline p 1".into()),
            },
            FoldRecord {
                at: CodeUnit(0),
                kind: FoldKind::Constant,
                value: Some(WireValue::Int(-42)),
                root: FoldRoot::StaticElement {
                    field: MemberRef::new("La/T;", "TABLE", "[I"),
                    indices: vec![3],
                },
                assumption: Some("assumes device-ranges".into()),
            },
        ];
        for r in &records {
            let text = r.to_json().to_json();
            for v in [
                JsonValue::parse(&text).unwrap(),
                JsonValue::parse_compact(&text).unwrap(),
            ] {
                assert_eq!(FoldRecord::from_json(&v).as_ref(), Some(r), "{text}");
            }
        }
        for bad in [
            r"{}",
            r#"{"at":-1,"kind":"constant","value":null,"root":{"kind":"other"},"assumption":null}"#,
            r#"{"at":1,"kind":"unknown-kind","value":null,"root":{"kind":"other"},"assumption":null}"#,
            r#"{"at":1,"kind":"constant","value":123,"root":{"kind":"other"},"assumption":null}"#,
            r#"{"at":1,"kind":"constant","value":null,"root":{"kind":"nope"},"assumption":null}"#,
            r#"{"at":1,"kind":"constant","value":null,"root":{"kind":"other"},"assumption":123}"#,
            r#"{"at":1,"kind":"constant","value":null,"root":{"kind":"other"}}"#,
        ] {
            let v = JsonValue::parse(bad).unwrap();
            assert!(FoldRecord::from_json(&v).is_none(), "{bad}");
        }
    }
}
