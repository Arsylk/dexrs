//! Legal names for what the program only refers to (`docs/DECOMPILE.md` §2, "Aliases").
//!
//! A class, field or method of a library the input does not hold may have a name no Java
//! source can write: Kotlin's mangled functions (`toPx-0680j_4`), okio's `-Buffer` class,
//! the package `auth-api`. The alias table renames a declaration to a name derived from its
//! id; here nothing declares the name, so what prints keeps as much of it as Java allows:
//! every character that cannot stand in an identifier becomes `_`. The name depends on the
//! original alone, and no two names of the program share it, so every reference, and every
//! method of the program that overrides an outside one, prints alike. A use prints the
//! original in a comment, since no declaration shows it.

use std::collections::{BTreeMap, BTreeSet};

use dexrs_ast::{AliasTable, ClassAlias, is_java_identifier};
use dexrs_model::{Program, StringId, Symbols, TypeId};

use super::aliases::{is_valid_type_name, java_package_for, last_segment};
use crate::names::binary_name;

/// The legal names of the member names Java cannot write.
#[derive(Debug, Default)]
pub(crate) struct LegalNames {
    names: BTreeMap<StringId, String>,
}

impl LegalNames {
    /// The names of every field and method the program names.
    pub(crate) fn of_members(s: &Symbols) -> Self {
        let mut bad: BTreeSet<&str> = BTreeSet::new();
        let mut ids: BTreeSet<StringId> = BTreeSet::new();
        let methods = s
            .method_ids()
            .filter_map(|m| s.get_method(m))
            .map(|m| m.name);
        let fields = s.field_ids().filter_map(|f| s.get_field(f)).map(|f| f.name);
        let mut last = None;
        for n in methods.chain(fields) {
            if last.replace(n) == Some(n) || ids.contains(&n) {
                continue;
            }
            if let Some(t) = s.get_string(n) {
                if !is_java_identifier(t) && t != "<init>" && t != "<clinit>" {
                    ids.insert(n);
                    bad.insert(t);
                }
            }
        }
        // In the order of the names, so that the answer does not depend on the ids.
        let mut taken: BTreeSet<String> = BTreeSet::new();
        let mut names = BTreeMap::new();
        for t in bad {
            let name = free(legal(t), |n| {
                s.lookup_string(n).is_some() || taken.contains(n)
            });
            taken.insert(name.clone());
            if let Some(id) = s.lookup_string(t) {
                names.insert(id, name);
            }
        }
        Self { names }
    }

    /// The legal name for `name`, `None` when Java can write it as it is.
    pub(crate) fn get(&self, name: StringId) -> Option<&str> {
        self.names.get(&name).map(String::as_str)
    }

    /// Gives every method and field id the table does not rename its legal name, marked as
    /// external: whatever the program declares under such a name was renamed before, or
    /// overrides a method whose name is not its own to change.
    pub(crate) fn members(&self, program: &Program<'_>, t: &mut AliasTable) {
        if self.names.is_empty() {
            return;
        }
        let s = program.symbols();
        for m in s.method_ids() {
            let Some(name) = s.get_method(m).map(|x| x.name) else {
                continue;
            };
            if let (Some(new), None) = (self.get(name), t.method(m)) {
                t.rename_method(m, new, s.get_string(name).unwrap_or(""));
                if program.method_def(m).is_none() {
                    t.mark_external_method(m);
                }
            }
        }
        for f in s.field_ids() {
            let Some(name) = s.get_field(f).map(|x| x.name) else {
                continue;
            };
            if let (Some(new), None) = (self.get(name), t.field(f)) {
                t.rename_field(f, new, s.get_string(name).unwrap_or(""));
                if program.field_def(f).is_none() {
                    t.mark_external_field(f);
                }
            }
        }
    }
}

/// Gives every class the program names and nothing defines a legal name where its own is
/// none, its package as the packages of the program's classes print.
pub(crate) fn classes(program: &Program<'_>, t: &mut AliasTable) {
    let s = program.symbols();
    let mut out: Vec<(TypeId, ClassAlias)> = Vec::new();
    for ty in s.type_ids() {
        if !s.type_desc(ty).starts_with('L')
            || program.is_defined(ty)
            || t.class(ty).is_some()
            || program.class_decl(ty).is_some()
        {
            continue;
        }
        let binary = binary_name(s, ty);
        let (package, changed) = java_package_for(binary, false);
        let last = last_segment(binary);
        let valid = is_valid_type_name(last);
        if valid && !changed {
            continue;
        }
        let simple = if valid {
            last.to_owned()
        } else {
            let dir = package.replace('.', "/");
            free(legal(last), |n| {
                let desc = if dir.is_empty() {
                    format!("L{n};")
                } else {
                    format!("L{dir}/{n};")
                };
                s.lookup_type(&desc).is_some()
            })
        };
        let alias = ClassAlias::top_level(&package, &simple).renamed(&binary.replace('/', "."));
        out.push((ty, alias));
    }
    for (ty, alias) in out {
        t.set_class(ty, alias);
        t.mark_external_class(ty);
    }
}

/// `name` with `_` for every character that cannot stand in a Java identifier, and before a
/// first one that cannot start it or a word Java reserves.
fn legal(name: &str) -> String {
    let mut out: String = name
        .chars()
        .map(|c| {
            if is_java_identifier(&format!("a{c}")) {
                c
            } else {
                '_'
            }
        })
        .collect();
    if !is_valid_type_name(&out) {
        out.insert(0, '_');
    }
    out
}

/// `name`, with as many `_` after it as it takes until it is not `taken`.
fn free(mut name: String, mut taken: impl FnMut(&str) -> bool) -> String {
    // Each step names another string of the program, so it ends.
    while taken(&name) || !is_java_identifier(&name) {
        name.push('_');
    }
    name
}

#[cfg(test)]
mod tests {
    use super::{free, legal};

    #[test]
    fn illegal_names_keep_what_java_can_write() {
        assert_eq!(legal("toPx-0680j_4"), "toPx_0680j_4");
        assert_eq!(legal("-Buffer"), "_Buffer");
        assert_eq!(legal("1x"), "_1x");
        assert_eq!(legal("class"), "_class");
        assert_eq!(free(legal("-"), |_| false), "__");
        assert_eq!(free(legal("a-b"), |n| n == "a_b"), "a_b_");
    }
}
