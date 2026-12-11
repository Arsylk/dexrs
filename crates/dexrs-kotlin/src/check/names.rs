//! Kotlin member-name mapping and Java property-syntax field checks (`docs/KOTLIN.md` §5.6).
//!
//! The mapped-builtins table mirrors `dexrs-ast`'s Kotlin printer (`BUILTINS` of §5.6) so
//! that overload resolution sees the exact name kotlinc resolves for a JDK method call
//! (`List.remove(int)` as `removeAt`, `String.length()` as `length`, ...).

use std::collections::BTreeSet;

use dexrs_model::{AccessFlags, MethodId, Program, Subtype, Symbols, TypeId};

/// How many classes a supertype walk visits at most.
const MAX_SUPER_WALK: usize = 64;

/// How a JDK member that Kotlin maps to a builtin prints (`docs/KOTLIN.md` §5.6).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum BuiltinForm {
    /// A property, `recv.name`.
    Property,
    /// A call, `recv.name(args)`.
    Call,
    /// A member the Kotlin type does not expose, printed on `(recv as JavaClass)`.
    JavaReceiver(&'static str),
}

/// A mapped JDK builtin entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct BuiltinEntry {
    /// The Kotlin member name.
    pub(crate) name: &'static str,
    /// How it prints.
    pub(crate) form: BuiltinForm,
}

struct BuiltinRow {
    owner: &'static str,
    name: &'static str,
    desc: &'static str,
    params: &'static [&'static str],
    ret: &'static str,
    kotlin: &'static str,
    form: BuiltinForm,
}

const fn row(
    owner: &'static str,
    name: &'static str,
    desc: &'static str,
    params: &'static [&'static str],
    ret: &'static str,
    kotlin: &'static str,
    form: BuiltinForm,
) -> BuiltinRow {
    BuiltinRow {
        owner,
        name,
        desc,
        params,
        ret,
        kotlin,
        form,
    }
}

use BuiltinForm::{Call, JavaReceiver, Property};

/// The mapped-builtins table of `docs/KOTLIN.md` §5.6.
const BUILTINS: &[BuiltinRow] = &[
    row(
        "Ljava/util/List;",
        "remove",
        "(I)Ljava/lang/Object;",
        &["I"],
        "Ljava/lang/Object;",
        "removeAt",
        Call,
    ),
    row(
        "Ljava/lang/String;",
        "length",
        "()I",
        &[],
        "I",
        "length",
        Property,
    ),
    row(
        "Ljava/lang/CharSequence;",
        "length",
        "()I",
        &[],
        "I",
        "length",
        Property,
    ),
    row(
        "Ljava/util/Collection;",
        "size",
        "()I",
        &[],
        "I",
        "size",
        Property,
    ),
    row("Ljava/util/Map;", "size", "()I", &[], "I", "size", Property),
    row(
        "Ljava/util/Map;",
        "keySet",
        "()Ljava/util/Set;",
        &[],
        "Ljava/util/Set;",
        "keys",
        Property,
    ),
    row(
        "Ljava/util/Map;",
        "values",
        "()Ljava/util/Collection;",
        &[],
        "Ljava/util/Collection;",
        "values",
        Property,
    ),
    row(
        "Ljava/util/Map;",
        "entrySet",
        "()Ljava/util/Set;",
        &[],
        "Ljava/util/Set;",
        "entries",
        Property,
    ),
    row(
        "Ljava/lang/String;",
        "charAt",
        "(I)C",
        &["I"],
        "C",
        "get",
        Call,
    ),
    row(
        "Ljava/lang/CharSequence;",
        "charAt",
        "(I)C",
        &["I"],
        "C",
        "get",
        Call,
    ),
    row(
        "Ljava/lang/Number;",
        "intValue",
        "()I",
        &[],
        "I",
        "toInt",
        Call,
    ),
    row(
        "Ljava/lang/Number;",
        "longValue",
        "()J",
        &[],
        "J",
        "toLong",
        Call,
    ),
    row(
        "Ljava/lang/Number;",
        "shortValue",
        "()S",
        &[],
        "S",
        "toShort",
        Call,
    ),
    row(
        "Ljava/lang/Number;",
        "byteValue",
        "()B",
        &[],
        "B",
        "toByte",
        Call,
    ),
    row(
        "Ljava/lang/Number;",
        "floatValue",
        "()F",
        &[],
        "F",
        "toFloat",
        Call,
    ),
    row(
        "Ljava/lang/Number;",
        "doubleValue",
        "()D",
        &[],
        "D",
        "toDouble",
        Call,
    ),
    row(
        "Ljava/lang/Enum;",
        "ordinal",
        "()I",
        &[],
        "I",
        "ordinal",
        Property,
    ),
    row(
        "Ljava/lang/Enum;",
        "name",
        "()Ljava/lang/String;",
        &[],
        "Ljava/lang/String;",
        "name",
        Property,
    ),
    row(
        "Ljava/lang/Throwable;",
        "getMessage",
        "()Ljava/lang/String;",
        &[],
        "Ljava/lang/String;",
        "message",
        Property,
    ),
    row(
        "Ljava/lang/Throwable;",
        "getCause",
        "()Ljava/lang/Throwable;",
        &[],
        "Ljava/lang/Throwable;",
        "cause",
        Property,
    ),
    row(
        "Ljava/lang/Object;",
        "getClass",
        "()Ljava/lang/Class;",
        &[],
        "Ljava/lang/Class;",
        "javaClass",
        Property,
    ),
    row(
        "Ljava/util/Map$Entry;",
        "getKey",
        "()Ljava/lang/Object;",
        &[],
        "Ljava/lang/Object;",
        "key",
        Property,
    ),
    row(
        "Ljava/util/Map$Entry;",
        "getValue",
        "()Ljava/lang/Object;",
        &[],
        "Ljava/lang/Object;",
        "value",
        Property,
    ),
    row(
        "Ljava/lang/Object;",
        "wait",
        "()V",
        &[],
        "V",
        "wait",
        JavaReceiver("java.lang.Object"),
    ),
    row(
        "Ljava/lang/Object;",
        "wait",
        "(J)V",
        &["J"],
        "V",
        "wait",
        JavaReceiver("java.lang.Object"),
    ),
    row(
        "Ljava/lang/Object;",
        "wait",
        "(JI)V",
        &["J", "I"],
        "V",
        "wait",
        JavaReceiver("java.lang.Object"),
    ),
    row(
        "Ljava/lang/Object;",
        "notify",
        "()V",
        &[],
        "V",
        "notify",
        JavaReceiver("java.lang.Object"),
    ),
    row(
        "Ljava/lang/Object;",
        "notifyAll",
        "()V",
        &[],
        "V",
        "notifyAll",
        JavaReceiver("java.lang.Object"),
    ),
    row(
        "Ljava/lang/Character;",
        "charValue",
        "()C",
        &[],
        "C",
        "charValue",
        JavaReceiver("java.lang.Character"),
    ),
    row(
        "Ljava/lang/Boolean;",
        "booleanValue",
        "()Z",
        &[],
        "Z",
        "booleanValue",
        JavaReceiver("java.lang.Boolean"),
    ),
];

/// The six numeric box descriptors whose `xValue()` methods are [`Number`]'s.
const NUMBER_BOXES: &[&str] = &[
    "Ljava/lang/Integer;",
    "Ljava/lang/Long;",
    "Ljava/lang/Short;",
    "Ljava/lang/Byte;",
    "Ljava/lang/Float;",
    "Ljava/lang/Double;",
];

/// The Kotlin builtin name of `method` when Kotlin maps that JDK method to a builtin
/// (`docs/KOTLIN.md` §5.6): `Some("removeAt")` for `List.remove(int)`, `Some("length")`
/// for `String.length()`, `Some("toInt")` for `Number.intValue()`, and so on; `None` for
/// every other method.
#[must_use]
pub fn kotlin_member_name(program: &Program<'_>, method: MethodId) -> Option<&'static str> {
    kotlin_builtin(program, method).map(|b| b.name)
}

/// The mapped-builtin entry of `method`, if it is one of §5.6's JDK builtins.
/// Zero-allocation: compares `proto.params` and `proto.ret` directly against [`BUILTINS`].
pub(crate) fn kotlin_builtin(program: &Program<'_>, method: MethodId) -> Option<BuiltinEntry> {
    let s = program.symbols();
    let sym = s.get_method(method)?;
    let name = s.get_string(sym.name)?;
    let proto = s.get_proto(sym.proto)?;
    let owner_desc = s.type_desc(sym.class);
    let ret_desc = s.type_desc(proto.ret);
    for r in BUILTINS {
        if r.name != name
            || r.ret != ret_desc
            || r.params.len() != proto.params.len()
            || !r
                .params
                .iter()
                .zip(proto.params.iter())
                .all(|(&want, &got)| s.type_desc(got) == want)
        {
            continue;
        }
        let hit = owner_desc == r.owner
            || (r.owner == "Ljava/lang/Number;" && NUMBER_BOXES.contains(&owner_desc))
            || s.lookup_type(r.owner)
                .is_some_and(|rt| program.is_subtype(sym.class, rt) == Subtype::Yes);
        if hit {
            return Some(BuiltinEntry {
                name: r.kotlin,
                form: r.form,
            });
        }
    }
    None
}

/// The mapped-builtin entry of `(owner_desc, owner_ty, name, desc)`.
pub(crate) fn kotlin_builtin_by_desc(
    program: &Program<'_>,
    owner_desc: &str,
    owner_ty: Option<TypeId>,
    name: &str,
    desc: &str,
) -> Option<BuiltinEntry> {
    let s = program.symbols();
    for r in BUILTINS {
        if r.name != name || r.desc != desc {
            continue;
        }
        let hit = owner_desc == r.owner
            || (r.owner == "Ljava/lang/Number;" && NUMBER_BOXES.contains(&owner_desc))
            || owner_ty.is_some_and(|oty| {
                s.lookup_type(r.owner)
                    .is_some_and(|rt| program.is_subtype(oty, rt) == Subtype::Yes)
            });
        if hit {
            return Some(BuiltinEntry {
                name: r.kotlin,
                form: r.form,
            });
        }
    }
    None
}

/// The method descriptor `(..)R` of prototype `proto`.
pub(crate) fn proto_descriptor(symbols: &Symbols, proto: dexrs_model::ProtoId) -> Option<String> {
    let p = symbols.get_proto(proto)?;
    let mut s = String::from("(");
    for &t in &p.params {
        s.push_str(symbols.type_desc(t));
    }
    s.push(')');
    s.push_str(symbols.type_desc(p.ret));
    Some(s)
}

/// The synthetic property name Kotlin derives for a Java getter `name` (`docs/KOTLIN.md`
/// §5.6): `getURL` gives `url`, `getURLString` gives `urlString`, `getX` gives `x`, and
/// `isActive` (with `is_boolean`) gives `isActive`. `None` when `name` is not a getter.
pub(crate) fn java_property_name(name: &str, is_boolean: bool) -> Option<String> {
    if is_boolean {
        if let Some(rest) = name.strip_prefix("is") {
            if rest.chars().next().is_some_and(|c| !c.is_ascii_lowercase()) {
                return Some(name.to_owned());
            }
        }
    }
    let rest = name.strip_prefix("get")?;
    let first = rest.chars().next()?;
    if first.is_ascii_lowercase() {
        return None;
    }
    Some(decapitalize_smart(rest))
}

/// Kotlin's `decapitalizeSmart(asciiOnly = true)`.
fn decapitalize_smart(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let upper = |i: usize| chars.get(i).is_some_and(char::is_ascii_uppercase);
    if !upper(0) {
        return s.to_owned();
    }
    if !upper(1) {
        let mut out = String::with_capacity(s.len());
        out.extend(chars.first().map(char::to_ascii_lowercase));
        out.extend(chars.iter().skip(1));
        return out;
    }
    let Some(first_lower) = (0..chars.len()).find(|&i| !upper(i)) else {
        return s.to_ascii_lowercase();
    };
    let split = first_lower.saturating_sub(1);
    let mut out: String = chars
        .iter()
        .take(split)
        .map(char::to_ascii_lowercase)
        .collect();
    out.extend(chars.iter().skip(split));
    out
}

/// The package prefix of a class descriptor (`Lcom/a/B;` -> `Lcom/a/`, `LB;` -> `L`).
fn package_of(desc: &str) -> &str {
    match desc.rfind('/') {
        Some(i) => desc.get(..=i).unwrap_or("L"),
        None => "L",
    }
}

/// Whether a field declared on `(decl_desc, decl_ty)` with flags `access` is accessible from
/// `from_ty`. `via_super_of_from` is true when the declaring class is a supertype of
/// `from_ty` reached during a walk starting from a subtype of `from_ty`.
fn field_accessible_desc(
    program: &Program<'_>,
    from_ty: TypeId,
    decl_desc: &str,
    decl_ty: Option<TypeId>,
    access: AccessFlags,
    via_super_of_from: bool,
) -> bool {
    if access.is_synthetic() || access.is_static() {
        return false;
    }
    if access.is_public() {
        return true;
    }
    if decl_ty == Some(from_ty) {
        return true;
    }
    if access.is_private() {
        return false;
    }
    let s = program.symbols();
    let same_pkg = package_of(s.type_desc(from_ty)) == package_of(decl_desc);
    if same_pkg {
        return true;
    }
    access.is_protected()
        && (via_super_of_from
            || decl_ty.is_some_and(|dt| program.is_subtype(from_ty, dt) == Subtype::Yes))
}

/// Whether `recv_ty` or any of its supertypes declares a non-static field named `field_name`
/// accessible from `from_class` (`docs/KOTLIN.md` §5.6, Java property syntax).
pub(crate) fn has_accessible_field(
    program: &Program<'_>,
    from_class: TypeId,
    recv_ty: TypeId,
    field_name: &str,
    step: &mut impl FnMut() -> bool,
) -> bool {
    let s = program.symbols();
    let recv_is_from_or_sub =
        recv_ty == from_class || program.is_subtype(from_class, recv_ty) == Subtype::Yes;
    let mut visited: BTreeSet<&str> = BTreeSet::new();
    let mut queue: Vec<(&str, Option<TypeId>)> = vec![(s.type_desc(recv_ty), Some(recv_ty))];
    while let Some((desc, opt_ty)) = queue.pop() {
        if visited.len() >= MAX_SUPER_WALK || !visited.insert(desc) {
            continue;
        }
        if !step() {
            return false;
        }
        let ty = opt_ty.or_else(|| s.lookup_type(desc));
        if let Some(def) = ty.and_then(|t| program.class(t)) {
            for f in &def.fields {
                if !step() {
                    return false;
                }
                let Some(fsym) = s.get_field(f.id) else {
                    continue;
                };
                if s.get_string(fsym.name) == Some(field_name)
                    && field_accessible_desc(
                        program,
                        from_class,
                        desc,
                        ty,
                        f.access,
                        recv_is_from_or_sub,
                    )
                {
                    return true;
                }
            }
            if let Some(sup) = def.superclass {
                queue.push((s.type_desc(sup), Some(sup)));
            }
            for &iface in def.interfaces.iter() {
                queue.push((s.type_desc(iface), Some(iface)));
            }
        } else if let Some(fw) = program.framework() {
            if let Some(c) = fw.find(desc) {
                for f in c.fields() {
                    if !step() {
                        return false;
                    }
                    if f.name() == field_name
                        && field_accessible_desc(
                            program,
                            from_class,
                            desc,
                            ty,
                            AccessFlags(f.access()),
                            recv_is_from_or_sub,
                        )
                    {
                        return true;
                    }
                }
                if let Some(sup) = c.superclass() {
                    queue.push((sup, s.lookup_type(sup)));
                }
                for iface in c.interfaces() {
                    queue.push((iface, s.lookup_type(iface)));
                }
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtins_params_and_ret_match_desc() {
        for r in BUILTINS {
            let mut built = String::from("(");
            for p in r.params {
                built.push_str(p);
            }
            built.push(')');
            built.push_str(r.ret);
            assert_eq!(built, r.desc, "mismatch for {}.{}", r.owner, r.name);
        }
    }

    #[test]
    fn java_property_names_match_kotlinc() {
        assert_eq!(java_property_name("getX", false).as_deref(), Some("x"));
        assert_eq!(java_property_name("getURL", false).as_deref(), Some("url"));
        assert_eq!(
            java_property_name("getURLString", false).as_deref(),
            Some("urlString")
        );
        assert_eq!(
            java_property_name("isActive", true).as_deref(),
            Some("isActive")
        );
        assert_eq!(java_property_name("isActive", false), None);
        assert_eq!(java_property_name("get", false), None);
        assert_eq!(java_property_name("getx", false), None);
        assert_eq!(java_property_name("isx", true), None);
    }
}
