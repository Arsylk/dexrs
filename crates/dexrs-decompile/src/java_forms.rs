//! The Java text of the methods a Kotlin unit could not print (`docs/DECOMPILE.md` §11).
//!
//! A method that falls back under `--target kotlin` keeps its tier, its reason and its
//! `throw`; its comment shows the method as the Java pipeline prints it, which most of them
//! survive, instead of the IR listing or the smali. The text is cut out of the unit printed
//! as Java ([`crate::driver::java_unit`]) by its source map, so it is what a Java unit of
//! the same plan prints, names included.

use std::collections::{BTreeMap, BTreeSet};

use dexrs_ast::{
    ClassAst, CtorKind, HideKind, MemberKey, MethodAst, MethodKind, SpanId, Stmt, Tier,
};
use dexrs_model::{ClassId, FieldId, MethodId};

use crate::driver::{Cx, UnitOutput};

/// The first line of a comment that holds a method's Java form.
pub(crate) const LABEL: &str = "dex-rs: Java form of this method:";

/// [`LABEL`] for a method the Java pipeline prints at the statement tier.
const LABEL_STATEMENT: &str = "dex-rs: Java form of this method (tier 2, statement):";

/// The comment text of every method of one unit that has a Java form.
#[derive(Debug, Default)]
pub(crate) struct JavaForms(BTreeMap<MethodId, Box<str>>);

impl JavaForms {
    /// The comment text of method `m`, its label first; `None` when the Java pipeline
    /// prints no body for it either.
    pub(crate) fn get(&self, m: MethodId) -> Option<&str> {
        self.0.get(&m).map(AsRef::as_ref)
    }

    /// Reads the forms from `out`, unit `cx` printed as Java.
    pub(crate) fn of(cx: &Cx<'_, '_>, out: &UnitOutput) -> Self {
        let text = Declarations::of(out);
        // A class-level fallback makes its enum's constants up (`docs/DECOMPILE.md` §11):
        // they are not what `<clinit>` does.
        let made_up: BTreeSet<ClassId> = out
            .classes
            .iter()
            .filter(|c| c.fallback.is_some())
            .map(|c| c.class)
            .collect();
        let mut forms = BTreeMap::new();
        for c in &out.ast.classes {
            for m in c.methods() {
                if m.has_no_body() || m.hollowed || m.tier >= Tier::Listing {
                    continue;
                }
                let moved = match m.kind {
                    MethodKind::StaticInit if made_up.contains(&c.id) => continue,
                    MethodKind::StaticInit => static_initialisers(cx, c, &text),
                    MethodKind::Constructor if !calls_this(m) => c
                        .fields()
                        .filter(|f| !f.access.is_static() && f.init.is_some())
                        .flat_map(|f| text.get(MemberKey::Field(f.id)))
                        .cloned()
                        .collect(),
                    _ => Vec::new(),
                };
                let own = text.get(MemberKey::Method(m.id));
                // A method that prints nowhere has a form only when all its code moved
                // into the initialisers.
                let all_moved = m.kind == MethodKind::StaticInit
                    || m.hidden
                        .as_ref()
                        .is_some_and(|h| h.why == HideKind::DefaultConstructor);
                if own.is_empty() && (moved.is_empty() || !all_moved) {
                    continue;
                }
                let mut form = String::from(if m.tier == Tier::Statement {
                    LABEL_STATEMENT
                } else {
                    LABEL
                });
                for part in &moved {
                    form.push('\n');
                    form.push_str(part);
                }
                for (i, part) in own.iter().enumerate() {
                    form.push_str(if i > 0 || !moved.is_empty() {
                        "\n\n"
                    } else {
                        "\n"
                    });
                    form.push_str(part);
                }
                forms.insert(m.id, form.into_boxed_str());
            }
        }
        Self(forms)
    }
}

/// Whether constructor `m` calls another constructor of its class, which runs the
/// instance initialisers for it.
fn calls_this(m: &MethodAst) -> bool {
    matches!(
        m.body.stmts.iter().find(|s| !matches!(s, Stmt::Comment(_))),
        Some(Stmt::CtorCall {
            kind: CtorKind::This,
            ..
        })
    )
}

/// What the Java form of class `c` declares with code of its `<clinit>`: its enum constants,
/// then the static fields `<clinit>` assigns that print with an initialiser.
fn static_initialisers(cx: &Cx<'_, '_>, c: &ClassAst, text: &Declarations) -> Vec<String> {
    let Some(info) = cx.info(c.id) else {
        return Vec::new();
    };
    let stores = crate::skeleton::clinit_stores(cx, info.def);
    let stored = |f: &FieldId| stores.contains(f);
    let mut parts: Vec<String> = c
        .enum_constants_in_order()
        .filter_map(dexrs_ast::JEnumConstantRef::field)
        .filter(stored)
        .flat_map(|f| text.get(MemberKey::Field(f)))
        .map(|t| format!("{t},"))
        .collect();
    if let Some(last) = parts.last_mut() {
        last.pop();
        last.push(';');
    }
    parts.extend(
        c.fields()
            .filter(|f| f.access.is_static() && f.init.is_some() && stored(&f.id))
            .flat_map(|f| text.get(MemberKey::Field(f.id)))
            .cloned(),
    );
    parts
}

/// The printed text of a unit's fields and methods, a method's with the helpers a pass
/// synthesised for it, each without its indentation.
struct Declarations(BTreeMap<MemberKey, Vec<String>>);

impl Declarations {
    fn get(&self, key: MemberKey) -> &[String] {
        self.0.get(&key).map_or(&[], Vec::as_slice)
    }

    fn of(out: &UnitOutput) -> Self {
        let spans: Vec<(MemberKey, u32, u32)> = out
            .source_map
            .spans
            .iter()
            .filter_map(|s| match s.id {
                SpanId::Field(f) => Some((MemberKey::Field(f), s.start, s.end)),
                SpanId::Method(m) => Some((MemberKey::Method(m), s.start, s.end)),
                SpanId::Class(_) | SpanId::Expr(_) => None,
            })
            .collect();
        // The spans count UTF-16 code units: the byte offset of every end, in one walk.
        let mut cuts: Vec<u32> = spans.iter().flat_map(|&(_, a, b)| [a, b]).collect();
        cuts.sort_unstable();
        cuts.dedup();
        let mut bytes: Vec<usize> = Vec::with_capacity(cuts.len());
        let mut pos = 0u32;
        for (at, ch) in out.text.char_indices() {
            while cuts.get(bytes.len()).is_some_and(|&cut| cut <= pos) {
                bytes.push(at);
            }
            pos = pos.saturating_add(if u32::from(ch) > 0xFFFF { 2 } else { 1 });
        }
        bytes.resize(cuts.len(), out.text.len());
        let byte = |cut: u32| {
            cuts.binary_search(&cut)
                .ok()
                .and_then(|i| bytes.get(i))
                .copied()
        };
        let mut found: BTreeMap<MemberKey, Vec<String>> = BTreeMap::new();
        for (key, a, b) in spans {
            let (Some(a), Some(b)) = (byte(a), byte(b)) else {
                continue;
            };
            let (Some(before), Some(decl)) = (out.text.get(..a), out.text.get(a..b)) else {
                continue;
            };
            let column = before.len() - before.rfind('\n').map_or(0, |i| i + 1);
            found.entry(key).or_default().push(plain(
                decl,
                column,
                matches!(key, MemberKey::Method(_)),
            ));
        }
        Self(found)
    }
}

/// Declaration `decl`, printed from column `column`, moved to column 0; a method's without
/// the marker lines before it (`method`), which its Kotlin declaration has as well.
fn plain(decl: &str, column: usize, method: bool) -> String {
    let marker = |l: &str| {
        method
            && (l == "/* synthetic */"
                || l == "/* bridge */"
                || l.starts_with("/* renamed from: ")
                || l.starts_with("/* dex-rs: tier "))
    };
    let mut out = String::with_capacity(decl.len());
    let lines = decl.split('\n').map(|l| {
        let indent = l.bytes().take(column).take_while(|&b| b == b' ').count();
        l.get(indent..).unwrap_or(l)
    });
    for l in lines.skip_while(|l| marker(l)) {
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(l);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_declaration_loses_its_indentation_and_markers() {
        let decl = "/* dex-rs: tier 2 (statement) */\n    /* synthetic */\n    void f() {\n        \
                    g();\n\n    }";
        assert_eq!(plain(decl, 4, true), "void f() {\n    g();\n\n}");
    }
}
