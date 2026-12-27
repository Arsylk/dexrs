//! Generic correctness over javac and d8 output: the shapes of `tests/data/generics`
//! (built with `d8 --release`, so no debug local gives a type), each a value whose type
//! only inference gives: a wildcard receiver inside its own class and in a static method,
//! a wildcard of the receiver nested below the top level, a phi of two parameterizations,
//! an undetermined method type variable inside a type argument, a raw receiver of a
//! generic method, a variable two arguments bind differently. The test asserts the exact
//! inferred types and then declares each value as a local of its inferred type in Java
//! source and compiles it with javac: what the printer would emit must compile.

#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::print_stdout,
    clippy::indexing_slicing,
    clippy::many_single_char_names,
    clippy::print_stderr,
    clippy::expect_used,
    clippy::explicit_iter_loop,
    reason = "tests fail by panicking on the inputs they chose, print what they measured and name hand-built values briefly"
)]

use super::common;

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use dexrs_ir::{Fuel, InvokeTarget, MethodIr, Op, ValueId};
use dexrs_model::Program;
use dexrs_types::{
    DeclaredTypes, Type, TypeArg, TypeTable, TypeVarOwner, UnitSignatures, Variance, infer,
};

fn data(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/data")
        .join(name)
}

/// The value an instruction of `ir` defines: an invoke whose callee's descriptor
/// contains `callee`, or a field read whose field's contains `field`; the `nth` such.
fn defined_by(program: &Program<'_>, ir: &MethodIr, needle: &str, nth: usize) -> ValueId {
    let s = program.symbols();
    ir.insts
        .iter()
        .filter_map(|inst| {
            let (dst, desc) = match inst.op {
                Op::Invoke {
                    dst: Some(d),
                    target: InvokeTarget::Method(m),
                    ..
                } => (d, s.method_descriptor(m)),
                Op::InstanceGet { dst, field, .. } => (dst, s.field_descriptor(field)),
                _ => return None,
            };
            desc.contains(needle).then_some(dst)
        })
        .nth(nth)
        .unwrap_or_else(|| {
            panic!(
                "{}: no {needle} #{nth}",
                program.symbols().method_descriptor(ir.method)
            )
        })
}

/// The phi values of `ir` whose hint is a reference.
fn ref_phis(ir: &MethodIr) -> Vec<ValueId> {
    ir.insts
        .iter()
        .filter_map(|inst| match inst.op {
            Op::Phi { dst, .. } => Some(dst),
            _ => None,
        })
        .filter(|&v| {
            matches!(
                ir.value(v).unwrap().hint,
                dexrs_ir::TypeHint::Ref | dexrs_ir::TypeHint::Exact(_)
            )
        })
        .collect()
}

/// Java source for `t`: nested classes with dots, a type variable by its name, and a
/// class with a hole among its arguments raw (a hole prints raw, `docs/TYPES.md` §3.2).
fn java_src(t: &Type, program: &Program<'_>, sigs: &UnitSignatures) -> String {
    let mut out = String::new();
    write_src(t, program, sigs, &mut out);
    out
}

fn write_src(t: &Type, program: &Program<'_>, sigs: &UnitSignatures, out: &mut String) {
    match t {
        Type::Prim(p) => out.push_str(dexrs_types::lattice::prim_name(*p)),
        Type::Class { ty, args } => {
            out.push_str(&program.symbols().java_name(*ty).replace('$', "."));
            if args.is_empty() || args.iter().any(arg_has_hole) {
                return;
            }
            out.push('<');
            for (i, a) in args.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                match a {
                    TypeArg::Type(x) => write_src(x, program, sigs, out),
                    TypeArg::Wildcard(None) => out.push('?'),
                    TypeArg::Wildcard(Some((v, x))) => {
                        out.push_str(match v {
                            Variance::Extends => "? extends ",
                            Variance::Super => "? super ",
                        });
                        write_src(x, program, sigs, out);
                    }
                }
            }
            out.push('>');
        }
        Type::Array(c) => {
            write_src(c, program, sigs, out);
            out.push_str("[]");
        }
        Type::TypeVar(v) => out.push_str(&sigs.type_param(*v).unwrap().name),
        other => panic!("no Java type for {other:?}"),
    }
}

fn arg_has_hole(a: &TypeArg) -> bool {
    match a {
        TypeArg::Type(t) | TypeArg::Wildcard(Some((_, t))) => has_hole(t),
        TypeArg::Wildcard(None) => false,
    }
}

fn has_hole(t: &Type) -> bool {
    match t {
        Type::Hole(_) => true,
        Type::Class { args, .. } => args.iter().any(arg_has_hole),
        Type::Array(c) => has_hole(c),
        _ => false,
    }
}

/// Every method of the fixture, inferred with its unit's signatures and no bindings.
struct Inferred<'p> {
    program: &'p Program<'p>,
    methods: BTreeMap<String, (MethodIr, TypeTable, UnitSignatures)>,
}

impl Inferred<'_> {
    fn get(&self, name: &str) -> &(MethodIr, TypeTable, UnitSignatures) {
        self.methods
            .iter()
            .find_map(|(k, v)| k.contains(name).then_some(v))
            .unwrap_or_else(|| panic!("no method {name}"))
    }

    /// The type of the `nth` value `needle` defines in method `name`, as Java names it
    /// in a diagnostic and as source.
    fn ty(&self, name: &str, needle: &str, nth: usize) -> (String, String) {
        let (ir, table, sigs) = self.get(name);
        let v = defined_by(self.program, ir, needle, nth);
        let t = table.value(v);
        (
            t.java(self.program.symbols()),
            java_src(t, self.program, sigs),
        )
    }
}

#[test]
fn generic_shapes_infer_types_javac_accepts() {
    let path = data("generics.dex");
    let artifact = common::open(&path);
    let entries = common::entries(&artifact);
    let Some(set) = common::android_set() else {
        println!("skipped: no android.jar class set");
        return;
    };
    let program = common::program(&entries, Some(set));
    let mut methods = BTreeMap::new();
    for class in program.classes() {
        let mut failed = 0;
        let irs = common::lift_class(&program, class, &mut failed);
        assert_eq!(failed, 0);
        for ir in irs {
            let sigs = UnitSignatures::of_irs(&program, [&ir]);
            let decl = DeclaredTypes::of_method(&ir, &program, &sigs).without_bindings();
            let table = infer(&ir, &program, &decl, &sigs, &mut Fuel::new(2_000_000));
            assert!(!table.budget_exhausted());
            assert!(
                !table.has_bottom(),
                "{}",
                common::method_name(&program, &ir)
            );
            methods.insert(common::method_name(&program, &ir), (ir, table, sigs));
        }
    }
    let inf = Inferred {
        program: &program,
        methods,
    };

    // A wildcard receiver inside its own class: the field and the call give T's bound,
    // never the class's own T (javac: CAP#1 cannot be converted to T).
    let copy = inf.ty("G;->copyFrom(", "->value:", 0);
    assert_eq!(copy.0, "java.lang.Object");
    let copy2 = inf.ty("G;->copyFrom2(", "->get()", 0);
    assert_eq!(copy2.0, "java.lang.Object");
    let copy_super = inf.ty("G;->copySuper(", "->value:", 0);
    assert_eq!(copy_super.0, "java.lang.Object");
    // ... and in a static method of the class, where T cannot be named at all.
    let in_static = inf.ty("Box;->s(", "->v:", 0);
    assert_eq!(in_static.0, "java.lang.Object");
    let in_static2 = inf.ty("Box;->s(", "->v:", 1);
    assert_eq!(in_static2.0, "java.lang.Object");
    // The receiver's wildcard below the top level widens the argument holding it.
    let entries_ty = inf.ty("->count(", "->entrySet()", 0);
    assert_eq!(
        entries_ty.0,
        "java.util.Set<? extends java.util.Map$Entry<java.lang.String, ?>>"
    );
    let iter = inf.ty("->count(", "->iterator()", 0);
    assert_eq!(
        iter.0,
        "java.util.Iterator<? extends java.util.Map$Entry<java.lang.String, ?>>"
    );
    let next = inf.ty("->count(", "->next()", 0);
    assert_eq!(next.0, "java.util.Map$Entry<java.lang.String, ?>");
    // ... and stays as it is where it is the direct argument.
    let values = inf.ty("->values(", "->values()", 0);
    assert_eq!(values.0, "java.util.Collection<?>");
    // A phi of List<String> and List<Integer>: their arguments differ, so the join's is
    // a wildcard, whichever operand comes first.
    let (ir, table, sigs) = inf.get("->phi(");
    let phis = ref_phis(ir);
    assert_eq!(phis.len(), 1, "{}", dexrs_ir::print(ir, program.symbols()));
    let phi = table.value(phis[0]);
    assert!(
        matches!(phi, Type::Class { args, .. } if matches!(&args[..], [TypeArg::Wildcard(_)])),
        "{}",
        phi.java(program.symbols())
    );
    let phi = (phi.java(program.symbols()), java_src(phi, &program, sigs));
    // An undetermined method type variable inside a type argument is a hole (raw).
    let collector = inf.ty("->names(", "Collectors;->toList()", 0);
    assert_eq!(
        collector.0,
        "java.util.stream.Collector<hole{ref}, ?, java.util.List<hole{ref}>>"
    );
    let collected = inf.ty("->names(", "->collect(", 0);
    assert_eq!(collected.0, "java.util.List<hole{ref}>");
    assert_eq!(collected.1, "java.util.List");
    // A raw receiver erases the member's type (JLS §4.8).
    let to_array = inf.ty("->raw(", "->toArray(", 0);
    assert_eq!(to_array.0, "java.lang.Object[]");
    // A variable two arguments bind takes their join.
    let picked = inf.ty("->pickBoth(", "->pick(", 0);
    assert_eq!(picked.0, "java.lang.Number");

    // What javac says: each value declared as a local of its inferred type.
    let check = format!(
        r#"package fx.types.generics;

import java.util.*;
import java.util.stream.*;

@SuppressWarnings({{"rawtypes", "unchecked", "unused"}})
class Check {{
    static class GCheck<T> extends Shapes.G<T> {{
        void checkCopyFrom(Shapes.G<?> other) {{ {copy} x = other.value; }}
        void checkCopyFrom2(Shapes.G<?> other) {{ {copy2} x = other.get(); }}
        void checkCopySuper(Shapes.G<? super Integer> other) {{ {copy_super} x = other.value; }}
    }}
    static class BoxCheck<T> extends Shapes.Box<T> {{
        static void checkS(Shapes.Box<?> b) {{ {in_static} x = b.v; {in_static2} y = b.v; }}
    }}
    static void count(Map<String, ?> m) {{
        {entries_ty} a = m.entrySet();
        {iter} it = a.iterator();
        {next} e = it.next();
    }}
    static void values(Map<String, ?> m) {{ {values} c = m.values(); }}
    static void phi(boolean c, List<String> a, List<Integer> b) {{
        {phi} l;
        if (c) {{ l = a; }} else {{ l = b; }}
        l.size();
    }}
    static List<String> names(Stream<String> s) {{
        {collector} k = Collectors.toList();
        {collected} l = s.collect(Collectors.toList());
        l.add("x");
        return l;
    }}
    static void raw(List<String> src) {{
        ArrayList list = new ArrayList();
        {to_array} arr = list.toArray(new String[0]);
    }}
    static void pickBoth(boolean c, Integer i, Double d) {{ {picked} n = Shapes.pick(c, i, d); }}
}}
"#,
        copy = copy.1,
        copy2 = copy2.1,
        copy_super = copy_super.1,
        in_static = in_static.1,
        in_static2 = in_static2.1,
        entries_ty = entries_ty.1,
        iter = iter.1,
        next = next.1,
        values = values.1,
        phi = phi.1,
        collector = collector.1,
        collected = collected.1,
        to_array = to_array.1,
        picked = picked.1,
    );
    let Ok(jdk) = dexrs_testkit::jdk() else {
        println!("skipped the javac check: no JDK");
        return;
    };
    let scratch = dexrs_testkit::ScratchDir::new("types-generics");
    let src = scratch.join("src/fx/types/generics");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::copy(
        data("generics/fx/types/generics/Shapes.java"),
        src.join("Shapes.java"),
    )
    .unwrap();
    std::fs::write(src.join("Check.java"), &check).unwrap();
    let out = Command::new(&jdk.javac)
        .arg("--release")
        .arg("17")
        .arg("-nowarn")
        .arg("-d")
        .arg(scratch.join("classes"))
        .arg(src.join("Shapes.java"))
        .arg(src.join("Check.java"))
        .output()
        .unwrap();
    let mut report = String::new();
    let _ = write!(
        report,
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(out.status.success(), "javac rejects:\n{check}\n{report}");
    println!("javac accepts every inferred type:\n{check}");
    // The owner of a class type variable never leaks into these types.
    for (name, (_, table, _)) in &inf.methods {
        for t in table.values() {
            assert!(
                !mentions_class_var(t) || !name.contains("->s("),
                "{name}: {}",
                t.java(program.symbols())
            );
        }
    }
}

fn mentions_class_var(t: &Type) -> bool {
    match t {
        Type::TypeVar(v) => matches!(v.owner, TypeVarOwner::Class(_)),
        Type::Class { args, .. } => args.iter().any(|a| match a {
            TypeArg::Type(x) | TypeArg::Wildcard(Some((_, x))) => mentions_class_var(x),
            TypeArg::Wildcard(None) => false,
        }),
        Type::Array(c) => mentions_class_var(c),
        _ => false,
    }
}
