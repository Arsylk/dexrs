//! Kotlin plan helpers (`docs/KOTLIN.md` §1.3, §2.1, §5.1, §7): downcasting
//! [`dexrs_idioms::Plan::kotlin`] to [`dexrs_kotlin::KotlinPlanned`], building
//! [`KotlinUnit`] for the skeleton, checking property accessors for smart naming, and Kotlin
//! name writability for the alias table.

use dexrs_ast::{FacadeDecl, FacadeKind, GroupId, KotlinUnit};
use dexrs_idioms::{Plan, UnitId};
use dexrs_kotlin::{KotlinMetadata, KotlinPlanned, KotlinProgram, KotlinUnits, MemberDeclKind};
use dexrs_model::{ClassId, MethodId, Program};

/// The Kotlin plan held by `plan`, `None` under `--target java`.
#[must_use]
pub(crate) fn of(plan: &Plan) -> Option<&KotlinPlanned> {
    plan.kotlin()?.as_any().downcast_ref::<KotlinPlanned>()
}

/// Whether method `m` is named by a `KmProperty` in `kp` (its getter, setter, annotations or
/// delegate method): smart-naming's accessor rule skips such methods under `--target kotlin`
/// so their JVM names stay foldable into the property (`docs/KOTLIN.md` §7).
#[must_use]
pub(crate) fn is_property_member(kp: &KotlinProgram, m: MethodId) -> bool {
    kp.decl_of_method(m).is_some_and(|d| {
        matches!(
            d.kind,
            MemberDeclKind::Getter(_)
                | MemberDeclKind::Setter(_)
                | MemberDeclKind::Annotations(_)
                | MemberDeclKind::Delegate(_)
        )
    })
}

/// Builds the [`KotlinUnit`] metadata attached to `UnitAst::kotlin` for a Kotlin unit
/// (`docs/KOTLIN.md` §1.3, §8).
#[must_use]
pub(crate) fn kotlin_unit_meta(
    kp: &KotlinProgram,
    ku: &KotlinUnits,
    program: &Program<'_>,
    aliases: &dexrs_ast::AliasTable,
    unit: UnitId,
    top: ClassId,
) -> KotlinUnit {
    let group = GroupId(ku.group_of(unit));
    let module: Box<str> = ku.module_name(unit).into();
    let facade = match kp.metadata(top).map(|m| &m.metadata) {
        Some(KotlinMetadata::FileFacade(_)) => Some(file_facade_decl(program, aliases, top)),
        Some(KotlinMetadata::MultiFileClassPart {
            facade_class_name, ..
        }) => {
            // The name the facade prints under where the program holds it (R8 renames the class
            // and leaves its name in the parts), else the one the metadata gives.
            let printed = kp
                .index()
                .facade_of_part(top)
                .map(|f| aliases.class_name(program.symbols(), f).simple.into_owned());
            let facade_simple = printed.as_deref().unwrap_or_else(|| {
                facade_class_name
                    .rsplit('/')
                    .next()
                    .unwrap_or(facade_class_name.as_str())
            });
            Some(FacadeDecl {
                class: top,
                kind: FacadeKind::MultifilePart {
                    facade: facade_simple.into(),
                },
                jvm_name: Some(facade_simple.into()),
            })
        }
        None if kp.options().stripped != dexrs_kotlin::StrippedKotlinMode::Off
            && kp.facts().is_structural_facade(top) =>
        {
            Some(file_facade_decl(program, aliases, top))
        }
        _ => None,
    };
    KotlinUnit {
        group,
        facade,
        module,
        jvm_default: ku.jvm_default_mode(unit),
        concat: ku.concat_mode(unit),
    }
}

fn file_facade_decl(
    program: &Program<'_>,
    aliases: &dexrs_ast::AliasTable,
    top: ClassId,
) -> FacadeDecl {
    let simple = program
        .get_class_by_id(top)
        .map(|d| {
            aliases
                .class_name(program.symbols(), d.ty)
                .simple
                .into_owned()
        })
        .unwrap_or_default();
    // `@file:JvmName` is needed whenever kotlinc's default facade class name for the lone `.kt`
    // file stem (`PackagePartClassUtils`: uppercase first char + `Kt`) differs from `simple`
    // (e.g. lowercase `fooKt` compiles from `foo.kt` to `FooKt`, or R8-obfuscated `a`).
    // `export.rs` re-checks against the final written filename for merged groups and `$unitN.kt`
    // collision renames.
    let lone_stem = simple
        .strip_suffix("Kt")
        .filter(|s| !s.is_empty())
        .unwrap_or(&simple);
    let needs_jvm_name = !simple.is_empty() && default_facade_class_name(lone_stem) != simple;
    let jvm_name = needs_jvm_name.then(|| simple.into_boxed_str());
    FacadeDecl {
        class: top,
        kind: FacadeKind::File,
        jvm_name,
    }
}

/// Kotlinc's default JVM file-facade simple name for a `.kt` file whose stem is `stem`
/// (`PackagePartClassUtils.getFilePartShortName` / `NameUtils.getPackagePartClassNamePrefix`):
/// non-alphanumeric characters (other than `_`) become `_`, the first character is uppercased,
/// and `Kt` is appended.
#[must_use]
pub(crate) fn default_facade_class_name(stem: &str) -> String {
    if stem.is_empty() {
        return "_DefaultPackageKt".to_owned();
    }
    let mut out = String::with_capacity(stem.len().saturating_add(2));
    for (i, ch) in stem.chars().enumerate() {
        let c = if ch.is_alphanumeric() || ch == '_' {
            ch
        } else {
            '_'
        };
        if i == 0 {
            for up in c.to_uppercase() {
                out.push(up);
            }
        } else {
            out.push(c);
        }
    }
    out.push_str("Kt");
    out
}

/// The `.kt` filename stem of a relative export path like `com/x/Foo.kt` (`"Foo"`).
#[must_use]
pub(crate) fn kt_file_stem(path: &str) -> &str {
    let file = path.rsplit('/').next().unwrap_or(path);
    file.strip_suffix(".kt").unwrap_or(file)
}

/// Formats `@file:JvmName("...")` with Kotlin string escaping.
#[must_use]
pub(crate) fn file_jvm_name_annotation(simple: &str) -> String {
    let mut escaped = String::with_capacity(simple.len() + 20);
    escaped.push_str("@file:JvmName(\"");
    for ch in simple.chars() {
        match ch {
            '\\' => escaped.push_str("\\\\"),
            '"' => escaped.push_str("\\\""),
            '$' => escaped.push_str("\\$"),
            '\n' => escaped.push_str("\\n"),
            '\r' => escaped.push_str("\\r"),
            '\t' => escaped.push_str("\\t"),
            c => escaped.push(c),
        }
    }
    escaped.push_str("\")");
    escaped
}

/// Whether `name` is writable in Kotlin (bare or in backticks), matching `docs/KOTLIN.md`
/// §5.1: non-empty, not made only of underscores, holding no character kotlinc rejects even
/// in backticks (`.`, `;`, `[`, `]`, `/`, `<`, `>`, `:`, `\`, `` ` ``, CR, LF) and only
/// printable characters.
#[must_use]
pub(crate) fn is_kotlin_writable(s: &str) -> bool {
    !s.is_empty()
        && !s.chars().all(|c| c == '_')
        && s.chars().all(|c| {
            !matches!(
                c,
                '.' | ';' | '[' | ']' | '/' | '<' | '>' | ':' | '\\' | '`' | '\r' | '\n'
            ) && dexrs_ast::is_printable(c)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kotlin_writability_rejects_unprintable_and_all_underscores() {
        assert!(is_kotlin_writable("foo"));
        assert!(is_kotlin_writable("a-b"));
        assert!(is_kotlin_writable("in"));
        assert!(!is_kotlin_writable(""));
        assert!(!is_kotlin_writable("_"));
        assert!(!is_kotlin_writable("__"));
        assert!(!is_kotlin_writable("___"));
        for bad in [
            "a.b", "a;b", "a[0]", "a/b", "a<b>", "a:b", "a\\b", "a`b", "a\nb",
        ] {
            assert!(!is_kotlin_writable(bad), "{bad}");
        }
    }

    #[test]
    fn default_facade_class_name_matches_kotlinc_rules() {
        assert_eq!(default_facade_class_name("Foo"), "FooKt");
        // Lowercase first letter is capitalized by kotlinc, so `fooKt` needs `@file:JvmName`.
        assert_eq!(default_facade_class_name("foo"), "FooKt");
        assert_ne!(default_facade_class_name("foo"), "fooKt");
        // Merged group or collision-renamed stem does not match `BarKt`/`FooKt`.
        assert_eq!(default_facade_class_name("MyFile"), "MyFileKt");
        assert_ne!(default_facade_class_name("MyFile"), "BarKt");
        assert_eq!(default_facade_class_name("Foo$unit1"), "Foo_unit1Kt");
        assert_ne!(default_facade_class_name("Foo$unit1"), "FooKt");
        assert_eq!(kt_file_stem("com/x/MyFile.kt"), "MyFile");
        assert_eq!(
            file_jvm_name_annotation("fooKt"),
            "@file:JvmName(\"fooKt\")"
        );
    }
}
