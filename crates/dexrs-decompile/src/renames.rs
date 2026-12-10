//! User-specified symbol and local-variable renames (`docs/DAEMON.md` §3.6).
//!
//! [`UserRenames`] holds analyst rename overrides keyed by program ids (`ClassId`,
//! `FieldId`, `MethodId`) and per-method local/parameter keys, with a descriptor-based
//! constructor [`UserRenames::from_descriptors`] matching `.dexrs-project.json`.

use std::collections::BTreeMap;

use dexrs_ast::{
    RESTRICTED_IDENTIFIERS, is_java_identifier, is_kotlin_hard_keyword, is_kotlin_identifier,
    is_reserved_word,
};
use dexrs_model::{ClassId, CodeUnit, FieldId, MethodId, Program, Resolution};

/// Analyst-specified renames applied on top of automatic alias planning and local naming.
///
/// Class, field, and method renames are applied in `aliases::compute` (even when the
/// original name is already valid) and propagated across override groups and resolved
/// references. Parameter and local renames are applied in `finish::propose_locals` as
/// [`dexrs_ast::NameHint::User`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UserRenames {
    /// Class renames by [`ClassId`] (new simple name).
    pub classes: BTreeMap<ClassId, Box<str>>,
    /// Field renames by [`FieldId`] (new field name).
    pub fields: BTreeMap<FieldId, Box<str>>,
    /// Method renames by [`MethodId`] (new method name, propagated across override groups).
    pub methods: BTreeMap<MethodId, Box<str>>,
    /// Parameter renames by `(MethodId, param_index)` (0-based parameter index excluding
    /// `this`; corresponds to `#param:<k>`).
    pub params: BTreeMap<(MethodId, u16), Box<str>>,
    /// Local variable renames by `(MethodId, def_at)` (corresponds to `#def:@0x<cu>`).
    pub locals_by_def: BTreeMap<(MethodId, CodeUnit), Box<str>>,
    /// Fallback local variable renames by `(MethodId, LocalId.0)` (corresponds to
    /// `#local:<idx>`).
    pub locals_by_index: BTreeMap<(MethodId, u32), Box<str>>,
}

impl UserRenames {
    /// Creates an empty rename table.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            classes: BTreeMap::new(),
            fields: BTreeMap::new(),
            methods: BTreeMap::new(),
            params: BTreeMap::new(),
            locals_by_def: BTreeMap::new(),
            locals_by_index: BTreeMap::new(),
        }
    }

    /// Whether no renames are recorded.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        !self.has_plan_renames() && !self.has_local_renames()
    }

    /// Whether any class, field, or method rename is recorded.
    #[must_use]
    pub fn has_plan_renames(&self) -> bool {
        !self.classes.is_empty() || !self.fields.is_empty() || !self.methods.is_empty()
    }

    /// Whether any parameter or local variable rename is recorded.
    #[must_use]
    pub fn has_local_renames(&self) -> bool {
        !self.params.is_empty()
            || !self.locals_by_def.is_empty()
            || !self.locals_by_index.is_empty()
    }

    /// Builds a [`UserRenames`] table by resolving descriptor keys (as stored in
    /// `.dexrs-project.json`, `docs/DAEMON.md` §3.6) against `program`.
    ///
    /// Unresolved descriptors and empty replacement names are skipped.
    ///
    /// - `classes`: DEX descriptor (`"La/b;"`) or dotted binary name (`"a.b"`) -> new simple
    ///   name.
    /// - `fields`: `"La/b;->c:Ljava/lang/String;"` -> new field name.
    /// - `methods`: `"La/b;->d(I)Z"` -> new method name.
    /// - `locals`: `"<method_desc>#param:<k>"`, `"<method_desc>#def:@0x<hex>"`, or
    ///   `"<method_desc>#local:<idx>"` -> new local name.
    #[must_use]
    pub fn from_descriptors<'a>(
        program: &Program<'_>,
        classes: impl IntoIterator<Item = (&'a str, &'a str)>,
        fields: impl IntoIterator<Item = (&'a str, &'a str)>,
        methods: impl IntoIterator<Item = (&'a str, &'a str)>,
        locals: impl IntoIterator<Item = (&'a str, &'a str)>,
    ) -> Self {
        let mut out = Self::new();
        let s = program.symbols();
        for (desc, new_name) in classes {
            if new_name.is_empty() {
                continue;
            }
            if let Some(cid) = resolve_class_desc(program, desc) {
                out.classes.insert(cid, new_name.into());
            }
        }
        for (desc, new_name) in fields {
            if new_name.is_empty() {
                continue;
            }
            if let Some(fid) = resolve_field_desc(program, desc) {
                out.fields.insert(fid, new_name.into());
            }
        }
        for (desc, new_name) in methods {
            if new_name.is_empty() {
                continue;
            }
            if let Some(mid) = s.lookup_method_desc(desc) {
                out.methods.insert(mid, new_name.into());
            }
        }
        for (key, new_name) in locals {
            if new_name.is_empty() {
                continue;
            }
            let Some((method_desc, suffix)) = key.rsplit_once('#') else {
                continue;
            };
            let Some(mid) = s.lookup_method_desc(method_desc) else {
                continue;
            };
            if let Some(rest) = suffix.strip_prefix("param:") {
                if let Ok(idx) = rest.parse::<u16>() {
                    out.params.insert((mid, idx), new_name.into());
                }
            } else if let Some(rest) = suffix.strip_prefix("def:") {
                if let Some(cu) = parse_code_unit(rest) {
                    out.locals_by_def.insert((mid, cu), new_name.into());
                }
            } else if let Some(rest) = suffix.strip_prefix("local:") {
                if let Ok(idx) = rest.parse::<u32>() {
                    out.locals_by_index.insert((mid, idx), new_name.into());
                }
            }
        }
        out
    }
}

/// Whether `name` is a valid analyst-chosen identifier for a class (`is_type == true`) or
/// member/local (`is_type == false`) under the given target language (`kotlin`).
///
/// Rejects empty strings, `<init>`/`<clinit>`, Java keywords and restricted identifiers,
/// synthetic reserved prefixes (`$assertionsDisabled`, `$deserializeLambda$`, `val$`,
/// `lambda$`), and under Kotlin also non-writable names and Kotlin hard keywords.
#[must_use]
pub fn is_valid_user_identifier(name: &str, is_type: bool, kotlin: bool) -> bool {
    if name.is_empty() || name == "<init>" || name == "<clinit>" {
        return false;
    }
    if !is_java_identifier(name) || is_reserved_word(name) {
        return false;
    }
    if RESTRICTED_IDENTIFIERS.contains(&name) {
        return false;
    }
    if !is_type
        && (name == "$assertionsDisabled"
            || name == "$deserializeLambda$"
            || name.starts_with("val$")
            || name.starts_with("lambda$"))
    {
        return false;
    }
    if kotlin
        && (!is_kotlin_identifier(name)
            || !crate::kotlin_plan::is_kotlin_writable(name)
            || is_kotlin_hard_keyword(name))
    {
        return false;
    }
    true
}

fn resolve_class_desc(program: &Program<'_>, desc: &str) -> Option<ClassId> {
    let s = program.symbols();
    let ty = if desc.starts_with('L') && desc.ends_with(';') {
        s.lookup_type(desc)?
    } else {
        let formatted = format!("L{};", desc.replace('.', "/"));
        s.lookup_type(&formatted)?
    };
    program.class_id(ty)
}

fn resolve_field_desc(program: &Program<'_>, desc: &str) -> Option<FieldId> {
    let (cls, rest) = desc.split_once("->")?;
    let (name, field_ty) = rest.split_once(':')?;
    let s = program.symbols();
    let cls_ty = s.lookup_type(cls)?;
    let f_ty = s.lookup_type(field_ty)?;
    let fid = s.lookup_field(cls_ty, name, f_ty)?;
    if program.field_def(fid).is_some() {
        return Some(fid);
    }
    match program.resolve_field(fid) {
        Resolution::Defined { class, def }
        | Resolution::DefinedInSuper {
            found: class, def, ..
        } => program
            .get_class_by_id(class)
            .and_then(|c| c.fields.get(def))
            .map(|d| d.id),
        _ => Some(fid),
    }
}

fn parse_code_unit(s: &str) -> Option<CodeUnit> {
    let s = s.strip_prefix('@').unwrap_or(s);
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        u32::from_str_radix(hex, 16).ok().map(CodeUnit)
    } else {
        s.parse::<u32>().ok().map(CodeUnit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_user_identifiers_reject_keywords_and_special_names() {
        assert!(is_valid_user_identifier("AuthClient", true, false));
        assert!(is_valid_user_identifier("AuthClient", true, true));
        assert!(is_valid_user_identifier("verifyToken", false, false));
        assert!(is_valid_user_identifier("verifyToken", false, true));
        for bad in [
            "",
            "<init>",
            "<clinit>",
            "class",
            "return",
            "var",
            "record",
            "123abc",
            "a-b",
            "a b",
            "$assertionsDisabled",
            "val$x",
            "lambda$0",
        ] {
            assert!(!is_valid_user_identifier(bad, false, false), "{bad}");
        }
        // Kotlin hard keywords and `$` identifiers rejected when kotlin == true.
        assert!(!is_valid_user_identifier("fun", false, true));
        assert!(!is_valid_user_identifier("object", true, true));
        assert!(!is_valid_user_identifier("when", false, true));
        assert!(!is_valid_user_identifier("_", false, true));
        assert!(!is_valid_user_identifier("foo$bar", false, true));
        assert!(!is_valid_user_identifier("$token", false, true));
        assert!(!is_valid_user_identifier("My$Class", true, true));
        // `$` remains valid in Java identifiers (except reserved synthetic prefixes).
        assert!(is_valid_user_identifier("foo$bar", false, false));
        assert!(is_valid_user_identifier("My$Class", true, false));
    }

    #[test]
    fn parse_code_unit_supports_hex_and_decimal() {
        assert_eq!(parse_code_unit("@0x000c"), Some(CodeUnit(12)));
        assert_eq!(parse_code_unit("@0X1A"), Some(CodeUnit(26)));
        assert_eq!(parse_code_unit("0x10"), Some(CodeUnit(16)));
        assert_eq!(parse_code_unit("42"), Some(CodeUnit(42)));
        assert_eq!(parse_code_unit("bogus"), None);
    }
}
