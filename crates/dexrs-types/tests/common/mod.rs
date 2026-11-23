//! Shared helpers of the integration tests: loading fixtures into programs, the class set
//! of the local SDK's `android.jar`, lifting, and the comparisons of the oracle.

#![allow(
    dead_code,
    reason = "each test crate uses a different part of the helpers"
)]

use std::path::Path;
use std::sync::LazyLock;
use std::time::Instant;

use dexrs_classfile::{ClassFile, CpClass, CpUtf8};
use dexrs_container::{Artifact, DexEntry, ZipArchive};
use dexrs_ir::ValueId;
use dexrs_ir::{Fuel, MethodIr};
use dexrs_model::classset::{
    ClassRecord, ClassSetBuilder, FieldRecord, InnerRecord, MethodRecord, ParamRecord,
};
use dexrs_model::{ClassDef, ClassSet, Program, Role, Subtype, TypeId};
use dexrs_types::{Type, UnitSignatures, UseAt, UseSite, erased_subtype};

/// The SDK jar the class set is built from.
pub const ANDROID_JAR: &str = "/opt/android-sdk/platforms/android-37.0/android.jar";

/// Opens an artifact, panicking with its path on failure.
pub fn open(path: &Path) -> Artifact {
    Artifact::open(path).unwrap_or_else(|e| panic!("open {}: {e}", path.display()))
}

/// The DEX entries of an artifact in load order.
pub fn entries(artifact: &Artifact) -> Vec<DexEntry<'_>> {
    artifact
        .dex_entries()
        .unwrap_or_else(|e| panic!("{}: {e}", artifact.path().display()))
}

/// A finished program of every entry as primary code, with `framework` joined.
pub fn program<'a>(entries: &'a [DexEntry<'_>], framework: Option<&'a ClassSet>) -> Program<'a> {
    let mut program = Program::new();
    if let Some(set) = framework {
        program.set_framework(set).unwrap();
    }
    for entry in entries {
        let dex = entry.open().unwrap_or_else(|e| panic!("{entry}: {e}"));
        program
            .add_dex_with(
                &entry.to_string(),
                dex,
                Role::Primary,
                entry.is_art_loadable(),
            )
            .unwrap_or_else(|e| panic!("{entry}: {e}"));
    }
    program.finish().unwrap();
    program
}

/// The class set of `android.jar`, built once per test process through
/// `dexrs-classfile` and `dexrs-container`; `None` (with the reason printed) when the jar
/// is missing.
pub fn android_set() -> Option<&'static ClassSet> {
    static SET: LazyLock<Option<ClassSet>> = LazyLock::new(build_android_set);
    SET.as_ref()
}

fn add_jar(builder: &mut ClassSetBuilder, path: &Path) -> usize {
    let bytes = std::fs::read(path).unwrap();
    let zip = ZipArchive::parse(&bytes).unwrap();
    let mut n = 0;
    for entry in zip.entries() {
        let entry = entry.unwrap();
        let name = entry.name();
        if !name.ends_with(".class") || name.ends_with("module-info.class") {
            continue;
        }
        let data = entry.read().unwrap();
        let cf = ClassFile::parse(&data).unwrap_or_else(|e| panic!("{name}: {e}"));
        let Some(record) = record(&cf) else {
            continue;
        };
        if builder.add(record).unwrap() {
            n += 1;
        }
    }
    n
}

fn build_android_set() -> Option<ClassSet> {
    let path = Path::new(ANDROID_JAR);
    if !path.exists() {
        eprintln!("no framework class set: {ANDROID_JAR} is missing");
        return None;
    }
    let t = Instant::now();
    let mut builder = ClassSetBuilder::new();
    builder.set_label("android-37.0/android.jar");
    let n = add_jar(&mut builder, path);
    let set = ClassSet::from_bytes(builder.build().unwrap()).unwrap();
    eprintln!(
        "framework class set: {n} classes of android.jar in {:.2} s",
        t.elapsed().as_secs_f64()
    );
    Some(set)
}

/// Builds a framework class set combining `android.jar` and `extra_jars` (such as a Kotlin
/// fixture set's recorded classpath jars).
pub fn class_set_with_jars(extra_jars: &[std::path::PathBuf]) -> Option<ClassSet> {
    let path = Path::new(ANDROID_JAR);
    if !path.exists() {
        return None;
    }
    let mut builder = ClassSetBuilder::new();
    builder.set_label("android-37.0/android.jar+classpath");
    add_jar(&mut builder, path);
    for jar in extra_jars {
        add_jar(&mut builder, jar);
    }
    Some(ClassSet::from_bytes(builder.build().unwrap()).unwrap())
}

fn text(u: CpUtf8<'_>) -> Option<String> {
    u.to_str().ok().map(std::borrow::Cow::into_owned)
}

fn class_desc(c: CpClass<'_>) -> Option<String> {
    let n = text(c.name)?;
    Some(if n.starts_with('[') {
        n
    } else {
        format!("L{n};")
    })
}

/// The declarations of one class file as a class-set record.
fn record(cf: &ClassFile<'_>) -> Option<ClassRecord> {
    let this = class_desc(cf.this_class())?;
    Some(ClassRecord {
        descriptor: this,
        access: u32::from(cf.access().0),
        superclass: cf.super_class().and_then(class_desc),
        interfaces: cf
            .interfaces()
            .iter()
            .filter_map(|c| class_desc(*c))
            .collect(),
        signature: cf.signature().and_then(text),
        inner: cf.own_inner_class().map(|ic| InnerRecord {
            outer: ic.outer_class.and_then(class_desc),
            name: ic.inner_name.and_then(text),
            access: u32::from(ic.access.0),
        }),
        member_classes: cf
            .member_classes()
            .filter(|ic| ic.inner_name.is_some())
            .filter_map(|ic| class_desc(ic.inner_class))
            .collect(),
        fields: cf
            .fields()
            .iter()
            .filter_map(|f| {
                Some(FieldRecord {
                    name: text(f.name)?,
                    descriptor: text(f.descriptor)?,
                    access: u32::from(f.access.0),
                    signature: f.signature.and_then(text),
                    constant: None,
                })
            })
            .collect(),
        methods: cf
            .methods()
            .iter()
            .filter_map(|m| {
                Some(MethodRecord {
                    name: text(m.name)?,
                    descriptor: text(m.descriptor)?,
                    access: u32::from(m.access.0),
                    signature: m.signature.and_then(text),
                    exceptions: m
                        .exceptions
                        .iter()
                        .flatten()
                        .filter_map(|c| class_desc(*c))
                        .collect(),
                    parameters: m.parameters.as_ref().map(|ps| {
                        ps.iter()
                            .map(|p| ParamRecord {
                                name: p.name.and_then(text),
                                access: u32::from(p.access.0),
                            })
                            .collect()
                    }),
                    annotation_default: None,
                })
            })
            .collect(),
    })
}

/// The lifted methods of one class, with the ones that fail to lift counted.
pub fn lift_class(program: &Program<'_>, class: &ClassDef, failed: &mut u64) -> Vec<MethodIr> {
    let mut out = Vec::new();
    for m in class.methods.iter() {
        if m.code.is_none() {
            continue;
        }
        match dexrs_lift::lift_method(program, m.id, &mut Fuel::new(50_000_000)) {
            Ok(ir) => out.push(ir),
            Err(_) => *failed += 1,
        }
    }
    out
}

/// The descriptor of a method, `Lclass;->name(params)ret`.
pub fn method_name(program: &Program<'_>, ir: &MethodIr) -> String {
    program.symbols().method_descriptor(ir.method)
}

/// The descriptor of a type.
pub fn desc(program: &Program<'_>, t: TypeId) -> String {
    program.symbols().type_desc(t).to_owned()
}

/// Whether inferred type `t` (with its widened mark) agrees with declared type `d`.
pub fn agrees(
    program: &Program<'_>,
    sigs: &UnitSignatures,
    t: &Type,
    widened: bool,
    d: TypeId,
) -> bool {
    let s = program.symbols();
    if let Some(p) = s.prim(d) {
        return *t == Type::Prim(p);
    }
    match t {
        Type::Null => true,
        Type::Hole(_) | Type::Bottom | Type::Prim(_) => false,
        t => {
            if widened {
                return false;
            }
            match Type::of_descriptor(s, d) {
                Some(dt) => {
                    let e = sigs.erasure(program, t);
                    e == dt || erased_subtype(program, sigs, &e, &dt) == Subtype::Yes
                }
                None => false,
            }
        }
    }
}

/// The most specific of the declared types of one value.
pub fn most_specific(program: &Program<'_>, decls: &[TypeId]) -> TypeId {
    for &d in decls {
        if decls
            .iter()
            .all(|&o| o == d || program.is_subtype(d, o) == Subtype::Yes)
        {
            return d;
        }
    }
    decls[0]
}

pub fn uses_of(ir: &MethodIr, v: ValueId) -> (Vec<UseSite>, bool) {
    let mut sites = Vec::new();
    let mut feeds_phi = false;
    for (b, block) in ir.blocks.iter().enumerate() {
        for &i in &block.insts {
            let inst = ir.inst(i).unwrap();
            for (slot, u) in ir.uses_of(inst).enumerate() {
                if u == v {
                    feeds_phi |= inst.op.is_phi();
                    sites.push(UseSite {
                        at: UseAt::Inst(i),
                        slot: slot as u32,
                    });
                }
            }
        }
        for (slot, u) in block.term.uses().into_iter().enumerate() {
            if u == Some(v) {
                sites.push(UseSite {
                    at: UseAt::Term(dexrs_ir::BlockId(b as u32)),
                    slot: slot as u32,
                });
            }
        }
    }
    (sites, feeds_phi)
}

/// The array accesses of `ir` (`array-length`, `aget`, `aput`, `fill-array-data`) whose
/// array operand `table` types as a reference that is not an array, with no repair at the
/// operand: the printed access would read a non-array (`obj.length`), which javac
/// rejects. A `null` operand, a hole or `Bottom` is not counted.
pub fn unrepaired_array_accesses(ir: &MethodIr, table: &dexrs_types::TypeTable) -> Vec<String> {
    use dexrs_ir::Op;
    let mut out = Vec::new();
    for (i, inst) in ir.insts.iter().enumerate() {
        let (Op::ArrayLength { array, .. }
        | Op::ArrayGet { array, .. }
        | Op::ArrayPut { array, .. }
        | Op::FillArrayData { array, .. }) = inst.op
        else {
            continue;
        };
        let t = table.value(array);
        if matches!(
            t,
            Type::Array(_) | Type::Null | Type::Hole(_) | Type::Bottom
        ) || !t.is_reference()
        {
            continue;
        }
        let site = UseSite {
            at: UseAt::Inst(dexrs_ir::InstId(i as u32)),
            slot: 0,
        };
        if table.repair_at(site).is_none() {
            out.push(format!("{} v{} ({})", inst.op.name(), array.0, inst.at.0));
        }
    }
    out
}

/// The `aput-object` stores of `ir` whose stored value `table` casts with a cast that can
/// fail at run time: a cast whose erasure the value's own erasure is not provably a
/// subtype of. Such a cast would throw `ClassCastException` where the bytecode's store
/// check throws `ArrayStoreException` (`docs/TYPES.md` §4, repair 2 at a covariant store):
/// a value that does not fit is stored through the array cast to `Object[]` instead. An
/// unchecked cast (to a raw type or a type variable the value's erasure meets) is not
/// counted.
pub fn failing_store_casts(
    program: &Program<'_>,
    sigs: &UnitSignatures,
    ir: &MethodIr,
    table: &dexrs_types::TypeTable,
) -> Vec<String> {
    use dexrs_ir::{ElemKind, Op};
    use dexrs_types::Conversion;
    let mut out = Vec::new();
    for (i, inst) in ir.insts.iter().enumerate() {
        let Op::ArrayPut {
            kind: ElemKind::Object,
            value,
            ..
        } = inst.op
        else {
            continue;
        };
        let site = UseSite {
            at: UseAt::Inst(dexrs_ir::InstId(i as u32)),
            slot: 2,
        };
        let Some(Conversion::Cast(cast)) = table.repair_at(site).map(|r| &r.conversion) else {
            continue;
        };
        let vt = table.const_use(site).unwrap_or_else(|| table.value(value));
        let target = sigs.erasure(program, cast);
        if erased_subtype(program, sigs, vt, &target) != Subtype::Yes {
            out.push(format!(
                "aput-object v{} ({}) cast {}",
                value.0,
                inst.at.0,
                cast.java(program.symbols())
            ));
        }
    }
    out
}
