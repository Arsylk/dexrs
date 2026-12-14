//! The scan of one method's lifted IR (`docs/DEOBF.md` §4.2 to §4.4): its init-graph edges,
//! its writes outside their trusted writers, its reflective writes and lookups, and the
//! static arrays whose values it uses in a way §4.4 does not allow.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use dexrs_ir::{
    ConstValue, FieldTarget, Fuel, Inst, InstId, InvokeTarget, MethodIr, NumKind, Op, Terminator,
    UnOp, ValueId,
};
use dexrs_model::{
    ClassDef, HandleTarget, InvokeKind, MethodId, Overridden, Program, ProgramValue, Resolution,
    Role, Symbols, TypeId,
};

use super::ir::{
    Callee, ClassName, Denote, Descs, Stale, Use, Uses, const_class_name, denote_class,
    denote_member, invoke_names, is_const_int, is_const_string, this_values, value_type,
};
use super::refl::{
    FieldSearch, Filter, Resolver, Statics, Target, Width, is_unsafe, is_updater,
    names_static_offset, unsafe_width, updater_unknown, updater_width,
};
use super::{
    Edge, IntHelperInst, IntHelperSummary, Lookup, MAX_INT_HELPER_INSTS, MethodScan, Write,
};
use crate::facts::WriteKind;
use crate::local::read_only_consumer;

/// What the scan knows of a method's role in its class's initialisation (§4.3, §4.5,
/// §10.4).
#[derive(Clone, Copy, Debug)]
pub(crate) enum InitRole<'a> {
    /// An ordinary method: every static store is untrusted.
    None,
    /// The class's `<clinit>`: its stores of its own statics among `exact` (the prefix
    /// instructions the simulation evaluated exactly) are trusted.
    Clinit {
        /// The instructions of the prefix evaluated exactly.
        exact: &'a HashSet<InstId>,
        /// What the first inexact write of the prefix made stale.
        stale: &'a Stale,
    },
    /// A class-init helper the simulation entered: its stores of its class's statics among
    /// `exact` are trusted when the merge confirms the helper (§10.4).
    Helper {
        /// The instructions of its prefix, all evaluated exactly; empty for a helper whose
        /// run was not exact.
        exact: &'a HashSet<InstId>,
        /// What the first inexact write of `<clinit>`'s prefix made stale in it.
        stale: &'a Stale,
    },
}

impl InitRole<'_> {
    fn exact(&self) -> Option<&HashSet<InstId>> {
        match self {
            Self::None => None,
            Self::Clinit { exact, .. } | Self::Helper { exact, .. } => Some(exact),
        }
    }

    fn stale(&self) -> Option<&Stale> {
        match self {
            Self::None => None,
            Self::Clinit { stale, .. } | Self::Helper { stale, .. } => Some(stale),
        }
    }
}

/// The edges and facts of single instructions, accumulated over a method or a prefix.
#[derive(Debug)]
pub(crate) struct Acc {
    pub scan: MethodScan,
    string_1arg_calls: BTreeSet<MethodId>,
    non_string_1arg_calls: BTreeSet<MethodId>,
}

impl Acc {
    /// Nothing accumulated yet, for method `id`.
    pub(crate) fn new(id: MethodId) -> Self {
        Self {
            scan: MethodScan::new(id),
            string_1arg_calls: BTreeSet::new(),
            non_string_1arg_calls: BTreeSet::new(),
        }
    }
}

/// The modelled reference types §3 makes evaluator values that no program class can extend
/// (§4.2, first bullet).
pub(crate) const MODELLED_FINAL: &[&str] = &[
    "Ljava/lang/String;",
    "Ljava/lang/StringBuilder;",
    "Ljava/lang/StringBuffer;",
    "Ljava/lang/Boolean;",
    "Ljava/lang/Byte;",
    "Ljava/lang/Character;",
    "Ljava/lang/Short;",
    "Ljava/lang/Integer;",
    "Ljava/lang/Long;",
    "Ljava/lang/Float;",
    "Ljava/lang/Double;",
    "Ljava/lang/Void;",
    "Ljava/lang/Class;",
    "Ljava/util/Locale;",
    "Ljava/util/Base64$Encoder;",
    "Ljava/util/Base64$Decoder;",
    "Ljava/lang/reflect/Method;",
    "Ljava/lang/reflect/Field;",
    "Ljava/lang/reflect/Constructor;",
];

/// The modelled reference types a program class could extend or implement: a reference of
/// one of them is a callback only when one does (§4.2, the second case of the first bullet).
const MODELLED_OPEN: &[&str] = &[
    "Ljava/lang/CharSequence;",
    "Ljava/lang/Comparable;",
    "Ljava/lang/Appendable;",
    "Ljava/lang/Number;",
    "Ljava/util/Random;",
    "Ljava/security/MessageDigest;",
    "Ljava/nio/charset/Charset;",
    "Ljava/math/BigInteger;",
    "Ljava/math/BigDecimal;",
    "Ljava/nio/ByteBuffer;",
    "Ljava/nio/CharBuffer;",
    "Ljavax/crypto/Cipher;",
    "Ljavax/crypto/Mac;",
    "Ljavax/crypto/spec/SecretKeySpec;",
    "Ljavax/crypto/spec/IvParameterSpec;",
    "Ljavax/crypto/spec/GCMParameterSpec;",
    "Ljava/lang/reflect/AccessibleObject;",
];

/// The types a reference that may be a `Class` value has (§4.2: it counts as an unresolved
/// reflective invocation on the classes it may denote).
const CLASS_SUPERTYPES: &[&str] = &[
    "Ljava/lang/Class;",
    "Ljava/lang/Object;",
    "Ljava/io/Serializable;",
    "Ljava/lang/reflect/Type;",
    "Ljava/lang/reflect/GenericDeclaration;",
    "Ljava/lang/reflect/AnnotatedElement;",
    "Ljava/lang/constant/Constable;",
    "Ljava/lang/invoke/TypeDescriptor;",
    "Ljava/lang/invoke/TypeDescriptor$OfField;",
];

/// The class-loader classes whose construction §4.1 reports.
const LOADERS: &[&str] = &[
    "Ldalvik/system/DexClassLoader;",
    "Ldalvik/system/PathClassLoader;",
    "Ldalvik/system/InMemoryDexClassLoader;",
    "Ldalvik/system/BaseDexClassLoader;",
    "Ldalvik/system/DelegateLastClassLoader;",
];

/// `java.lang.String`'s descriptor.
const STRING: &str = "Ljava/lang/String;";
/// `java.lang.Class`'s descriptor.
const CLASS: &str = "Ljava/lang/Class;";

/// How the scan treats a framework reference type at a call (§4.2).
enum TypeClass {
    /// An evaluator value no program class can extend.
    Final,
    /// An evaluator value a program class might extend or implement.
    Open,
    /// Not an evaluator value.
    Unmodelled,
}

fn classify_type(desc: &str) -> TypeClass {
    if desc.starts_with('[') {
        let elem = desc.trim_start_matches('[');
        return if !elem.starts_with('L') || elem == STRING {
            TypeClass::Final
        } else {
            TypeClass::Unmodelled
        };
    }
    if !desc.starts_with('L') {
        return TypeClass::Final;
    }
    if MODELLED_FINAL.contains(&desc) {
        TypeClass::Final
    } else if MODELLED_OPEN.contains(&desc) {
        TypeClass::Open
    } else {
        TypeClass::Unmodelled
    }
}

/// Whether `c` is a member §3 models as making no callback (§4.2). A modelled framework
/// constructor counts as one only when every parameter it declares has a type no program
/// class can extend: given a program `CharSequence`, `StringBuilder(CharSequence)` calls
/// its `length()` and `charAt()`, which the generic rule then sees.
fn no_callback(s: &Symbols, c: &Callee<'_>, descs: &Descs) -> bool {
    match (c.class, c.name) {
        ("Ljava/lang/Object;", "<init>")
        | (
            "Ljava/lang/Class;",
            "getName" | "getSimpleName" | "getCanonicalName" | "getTypeName" | "isInstance"
            | "isAssignableFrom" | "getModifiers" | "isArray" | "isInterface" | "getComponentType"
            | "getSuperclass" | "getInterfaces",
        ) => true,
        (_, "getClass") => c.is(s, &[], CLASS),
        (_, "<init>") => {
            c.params
                .iter()
                .all(|&t| matches!(classify_type(s.type_desc(t)), TypeClass::Final))
                && crate::jdk::lookup(c.class, c.name, &descs.of(s, c.proto)).is_some()
        }
        _ => false,
    }
}

/// Whether a method of an `Unsafe` class writes memory.
fn unsafe_writes(name: &str) -> bool {
    [
        "put",
        "compareAndSwap",
        "compareAndSet",
        "compareAndExchange",
        "weakCompareAndSet",
        "getAndSet",
        "getAndAdd",
        "getAndBitwise",
        "copyMemory",
        "setMemory",
    ]
    .iter()
    .any(|p| name.starts_with(p))
}

/// Whether a `VarHandle` access mode writes.
fn var_handle_writes(name: &str) -> bool {
    [
        "set",
        "compareAndSet",
        "compareAndExchange",
        "weakCompareAndSet",
        "getAndSet",
        "getAndAdd",
        "getAndBitwise",
    ]
    .iter()
    .any(|p| name.starts_with(p))
}

/// Whether a `Field` method reads or writes the field's value (and so initialises the
/// declaring class of a static field, `java_lang_reflect_Field.cc`).
fn field_value_access(name: &str) -> bool {
    matches!(
        name,
        "get"
            | "getBoolean"
            | "getByte"
            | "getChar"
            | "getShort"
            | "getInt"
            | "getLong"
            | "getFloat"
            | "getDouble"
    ) || (name.starts_with("set") && name != "setAccessible")
}

/// Whether parameter `k` of framework member `class.name` (descriptor parameters
/// `params`) is an array the member writes and does not keep, with a result that cannot
/// alias it: an exact call in a simulated prefix may take a tracked array there (the
/// char-pool idiom's `CharBuffer.get(char[], ..)`, §4.5). A member that keeps the array, a
/// view such as `ByteBuffer.wrap` or `CharBuffer.wrap`, is not one.
fn writes_not_retains(s: &Symbols, c: &Callee<'_>, k: usize) -> bool {
    let param = |i: usize| c.params.get(i).map_or("", |&t| s.type_desc(t));
    match (c.class, c.name) {
        ("Ljava/nio/CharBuffer;", "get") => k == 0 && param(0) == "[C",
        ("Ljava/nio/ByteBuffer;", "get") => k == 0 && param(0) == "[B",
        ("Ljava/lang/String;", "getChars") => k == 2 && c.is(s, &["I", "I", "[C", "I"], "V"),
        ("Ljava/lang/System;", "arraycopy") => k == 2,
        ("Ljava/util/Arrays;", "fill") => k == 0,
        _ => false,
    }
}

/// The fields a `VarHandle` write access mode may write: those that are not `final` (a
/// `VarHandle` of a `final` field supports no write mode, §3.6 P18), or every field where P18
/// does not hold (`p18`).
fn var_handle_filter(p18: bool) -> Filter {
    Filter {
        width: Width::Any,
        volatile_only: false,
        non_final: p18,
    }
}

/// The fields an `Atomic*FieldUpdater` write may write: `volatile` fields of its kind
/// (`newUpdater` accepts no other, §3.6 P18), or every field of the kind where P18 does not
/// hold (`p18`).
fn updater_filter(class: &str, p18: bool) -> Filter {
    Filter {
        width: updater_width(class),
        volatile_only: p18,
        non_final: false,
    }
}

/// The scan of one method's IR.
pub(crate) struct MethodScanner<'a, 'p> {
    program: &'a Program<'p>,
    ir: &'a MethodIr,
    /// The class that declares the method.
    class: &'a ClassDef,
    role: InitRole<'a>,
    descs: &'a Descs,
    uses: Uses,
    this: BTreeSet<ValueId>,
    is_ctor: bool,
    is_static: bool,
    is_static_prim_array_getter: bool,
    cfg_enabled: bool,
    /// Whether §3.6 P18 holds from the run's `min-sdk` on.
    p18: bool,
}

impl<'a, 'p> MethodScanner<'a, 'p> {
    /// A scanner of `ir`, a method of `class`, in its initialisation role `role`, with the
    /// class scan's descriptor cache `descs`; `p18` says whether §3.6 P18 holds from the run's
    /// `min-sdk` on.
    pub(crate) fn new(
        program: &'a Program<'p>,
        ir: &'a MethodIr,
        class: &'a ClassDef,
        role: InitRole<'a>,
        descs: &'a Descs,
        p18: bool,
    ) -> Self {
        let s = program.symbols();
        let name = s
            .get_method(ir.method)
            .and_then(|m| s.get_string(m.name))
            .unwrap_or("");
        let is_ctor = name == "<init>";
        let is_clinit = name == "<clinit>";
        let is_static = class
            .methods
            .iter()
            .find(|md| md.id == ir.method)
            .is_some_and(|md| md.access.is_static());
        let cfg_enabled = super::cfg_scan_enabled();
        let is_static_prim_array_getter = cfg_enabled
            && is_static
            && !is_clinit
            && !is_ctor
            && ir.params.is_empty()
            && s.get_method(ir.method)
                .and_then(|ms| s.get_proto(ms.proto))
                .is_some_and(|pr| pr.params.is_empty() && is_prim_array_desc(s.type_desc(pr.ret)));
        Self {
            program,
            ir,
            class,
            role,
            descs,
            uses: Uses::new(ir),
            this: if is_ctor {
                this_values(ir)
            } else {
                BTreeSet::new()
            },
            is_ctor,
            is_static,
            is_static_prim_array_getter,
            cfg_enabled,
            p18,
        }
    }

    /// Scans the whole method, charging one unit per instruction and terminator and per use
    /// the §4.4 check visits. `None` when the fuel runs out.
    pub(crate) fn scan(&self, fuel: &mut Fuel) -> Option<MethodScan> {
        let p = self.program;
        let s = p.symbols();
        let mut acc = Acc::new(self.ir.method);
        acc.scan.is_ctor = self.is_ctor;
        acc.scan.is_clinit = s
            .get_method(self.ir.method)
            .and_then(|m| s.get_string(m.name))
            == Some("<clinit>");
        acc.scan.overrides_framework = !self.is_ctor
            && p.overridden_by(self.ir.method).iter().any(|o| match o {
                Overridden::Framework { .. } => true,
                Overridden::Method(m) => s.get_method(*m).is_some_and(|ms| {
                    p.class(ms.class)
                        .is_none_or(|cd| p.role(cd.dex) != dexrs_model::Role::Primary)
                }),
            });
        for b in self.ir.block_ids() {
            fuel.consume(1).ok()?;
            for (i, inst) in self.ir.insts_of(b) {
                fuel.consume(1).ok()?;
                self.inst(i, inst, &mut acc, fuel)?;
            }
        }
        if self.cfg_enabled && self.is_static && !acc.scan.is_ctor && !acc.scan.is_clinit {
            if let Some(proto) = s
                .get_method(self.ir.method)
                .and_then(|ms| s.get_proto(ms.proto))
            {
                if proto.params.len() == self.ir.params.len() {
                    for (k, (&param_v, &param_ty)) in
                        self.ir.params.iter().zip(proto.params.iter()).enumerate()
                    {
                        if is_prim_array_desc(s.type_desc(param_ty))
                            && self.array_uses_ok(param_v, None, None, false, false, fuel)?
                        {
                            if let Ok(idx) = u16::try_from(k) {
                                acc.scan.readonly_array_params.push(idx);
                            }
                        }
                    }
                }
            }
        }
        let sc = &mut acc.scan;
        sc.string_only_static_calls = acc
            .string_1arg_calls
            .difference(&acc.non_string_1arg_calls)
            .copied()
            .collect();
        sc.calls.sort_unstable_by_key(|&(m, k)| (m, k as u8));
        sc.calls.dedup();
        sc.direct.sort_unstable();
        sc.direct.dedup();
        sc.static_calls.sort_unstable();
        sc.static_calls.dedup();
        sc.inits.sort_unstable();
        sc.inits.dedup();
        sc.edges.sort();
        sc.edges.dedup();
        sc.untrusted.sort_unstable();
        sc.untrusted.dedup();
        sc.helper_writes.sort_unstable();
        sc.helper_writes.dedup();
        sc.helper_array_bad.sort_unstable();
        sc.helper_array_bad.dedup();
        sc.poison.sort();
        sc.poison.dedup();
        sc.lookups.sort();
        sc.lookups.dedup();
        sc.array_bad.sort_unstable();
        sc.array_bad.dedup();
        sc.getter_array_bad.sort_unstable();
        sc.getter_array_bad.dedup();
        sc.readonly_array_params.sort_unstable();
        sc.readonly_array_params.dedup();
        sc.reads.sort_unstable();
        sc.reads.dedup();
        sc.handle_fields.sort_unstable();
        sc.handle_fields.dedup();
        sc.const_classes.sort_unstable();
        sc.const_classes.dedup();
        sc.const_strings.sort_unstable();
        sc.const_strings.dedup();
        sc.static_int_const_writes.sort_unstable();
        sc.static_int_const_writes.dedup();
        sc.static_int_nonconst_writes.sort_unstable();
        sc.static_int_nonconst_writes.dedup();
        sc.is_hashcode_proxy =
            !sc.is_ctor && !sc.is_clinit && is_hashcode_proxy(p, self.class, self.ir);
        Some(acc.scan)
    }

    /// The init-graph edges of instruction `i` alone (calls, class initialisations and the
    /// other edges), for §4.6 rule 3 and the constructor scan.
    pub(crate) fn edges_of(&self, i: InstId, acc: &mut Acc, fuel: &mut Fuel) -> Option<()> {
        let inst = *self.ir.inst(i)?;
        self.inst(i, &inst, acc, fuel)
    }

    /// Records instruction `i`.
    fn inst(&self, i: InstId, inst: &Inst, acc: &mut Acc, fuel: &mut Fuel) -> Option<()> {
        let p = self.program;
        let s = p.symbols();
        let at = inst.at;
        let sc = &mut acc.scan;
        match inst.op {
            Op::Const { value, .. } => match value {
                ConstValue::Class(t) => sc.const_classes.push(t),
                ConstValue::String(id) => {
                    sc.const_strings.push(id);
                    if s.get_string(id).is_some_and(names_static_offset) {
                        sc.static_offsets = true;
                    }
                }
                ConstValue::MethodHandle(h) => self.handle(h, sc),
                _ => {}
            },
            Op::NewInstance { ty, .. } => {
                if LOADERS.contains(&s.type_desc(ty)) {
                    sc.loader = true;
                }
                if p.class_id(ty).is_some() {
                    sc.inits.push(ty);
                }
            }
            Op::StaticGet { dst, field, .. } => {
                // An extern field is a framework field: no program class to record.
                if let Some((cd, fd)) = field.field().and_then(|f| self.field_def(f)) {
                    if fd.is_static {
                        sc.inits.push(cd.ty);
                        sc.reads.push(fd.id);
                        let field_desc = s.type_desc(s.get_field(fd.id).map_or(cd.ty, |f| f.ty));
                        if array_like(field_desc) {
                            let own = cd.ty == self.class.ty;
                            let exact = self.role.exact().filter(|_| own);
                            let stale = self.role.stale().filter(|_| own);
                            if !self.array_uses_ok(dst, exact, stale, own, false, fuel)? {
                                if self.is_static_prim_array_getter
                                    && is_prim_array_desc(field_desc)
                                    && self.array_uses_ok(dst, None, None, false, true, fuel)?
                                {
                                    sc.getter_array_bad.push((fd.id, self.ir.method));
                                } else {
                                    sc.array_bad.push(fd.id);
                                }
                            } else if own
                                && matches!(self.role, InitRole::Helper { .. })
                                && !self.array_uses_ok(dst, None, None, own, false, fuel)?
                            {
                                // Allowed only as a helper's simulated write: the array is
                                // mutable unless the merge confirms the helper (§10.4).
                                sc.helper_array_bad.push(fd.id);
                            }
                        }
                    }
                }
            }
            Op::StaticPut { field, value, .. } => {
                if let Some((cd, fd)) = self.field_def(field) {
                    if fd.is_static {
                        sc.inits.push(cd.ty);
                        let own = cd.ty == self.class.ty;
                        match self.role {
                            InitRole::Clinit { exact, .. } if own && exact.contains(&i) => {}
                            InitRole::Helper { exact, .. } if own && exact.contains(&i) => {
                                sc.helper_writes.push(fd.id);
                            }
                            _ => {
                                sc.untrusted.push((fd.id, at));
                                if s.get_field(fd.id)
                                    .is_some_and(|fs| s.type_desc(fs.ty) == "I")
                                {
                                    match super::ir::def_inst(self.ir, value).map(|(_, d)| d.op) {
                                        Some(Op::Const {
                                            value: ConstValue::I32(k),
                                            ..
                                        }) => sc.static_int_const_writes.push((fd.id, k, i)),
                                        _ => sc.static_int_nonconst_writes.push(fd.id),
                                    }
                                }
                            }
                        }
                    }
                }
            }
            Op::InstancePut { obj, field, .. } => {
                if let Some((cd, fd)) = self.field_def(field) {
                    if !fd.is_static {
                        let trusted =
                            self.is_ctor && cd.ty == self.class.ty && self.this.contains(&obj);
                        if !trusted {
                            sc.untrusted.push((fd.id, at));
                        }
                    }
                }
            }
            Op::Invoke {
                kind, target, args, ..
            } => self.invoke(kind, target, self.ir.operands_of(args), at, acc, fuel)?,
            _ => {}
        }
        Some(())
    }

    /// The program definition a field reference resolves to.
    fn field_def(&self, f: dexrs_model::FieldId) -> Option<(&'a ClassDef, dexrs_model::FieldDef)> {
        let p: &'a Program<'p> = self.program;
        let (cid, idx) = p.resolve_field_def(f)?;
        let cd = p.get_class_by_id(cid)?;
        let fd = *cd.fields.get(idx)?;
        Some((cd, fd))
    }

    /// Records method handle `h`: a method it names is reached directly, a field it names
    /// has an untrusted write (§4.3).
    fn handle(&self, h: dexrs_model::MethodHandleId, sc: &mut MethodScan) {
        match self.program.method_handle(h).map(|m| m.target) {
            Ok(HandleTarget::Method(m)) => {
                if invoke_names(self.program, InvokeTarget::Method(m))
                    .is_some_and(|c| is_unsafe(c.class) && names_static_offset(c.name))
                {
                    sc.static_offsets = true;
                }
                sc.direct.push(m);
                sc.calls.push((m, InvokeKind::Virtual));
                sc.calls.push((m, InvokeKind::Direct));
            }
            Ok(HandleTarget::Field(f)) => {
                let resolved = self.field_def(f).map_or(f, |(_, fd)| fd.id);
                sc.handle_fields.push(resolved);
            }
            Err(_) => {}
        }
    }

    /// Records an invoke. `None` when the fuel runs out.
    fn invoke(
        &self,
        kind: InvokeKind,
        target: InvokeTarget,
        args: &[ValueId],
        at: dexrs_model::CodeUnit,
        acc: &mut Acc,
        fuel: &mut Fuel,
    ) -> Option<()> {
        let p = self.program;
        let sc = &mut acc.scan;
        match target {
            InvokeTarget::Method(m) => {
                sc.calls.push((m, kind));
                match p.resolve_method(m, kind) {
                    Resolution::Defined { class, def }
                    | Resolution::DefinedInSuper {
                        found: class, def, ..
                    } => {
                        let program_def = p
                            .get_class_by_id(class)
                            .filter(|cd| p.role(cd.dex) == dexrs_model::Role::Primary)
                            .and_then(|cd| Some((cd.ty, cd.methods.get(def)?.id)));
                        match program_def {
                            Some((ty, id)) => {
                                if kind == InvokeKind::Static {
                                    sc.inits.push(ty);
                                    sc.static_calls.push(id);
                                    let is_string_1arg = match args {
                                        &[arg0] => {
                                            is_const_string(p, self.ir, arg0)
                                                || value_type(self.ir, arg0).is_some_and(|t| {
                                                    p.symbols().type_desc(t) == STRING
                                                })
                                        }
                                        _ => false,
                                    };
                                    if is_string_1arg {
                                        acc.string_1arg_calls.insert(id);
                                    } else {
                                        acc.non_string_1arg_calls.insert(id);
                                    }
                                }
                            }
                            None => self.framework_call(kind, target, args, at, sc, fuel)?,
                        }
                    }
                    Resolution::External { .. } => {
                        self.framework_call(kind, target, args, at, sc, fuel)?;
                    }
                    Resolution::Unresolved => {}
                }
            }
            InvokeTarget::Polymorphic { method, .. } => {
                let Some(c) = invoke_names(p, InvokeTarget::Method(method)) else {
                    return Some(());
                };
                match c.class {
                    "Ljava/lang/invoke/MethodHandle;" => {
                        if let Some(&h) = args.first() {
                            self.invoke_handle(h, at, sc);
                        }
                    }
                    "Ljava/lang/invoke/VarHandle;" if var_handle_writes(c.name) => {
                        self.var_handle_write(args.first().copied(), at, sc, fuel)?;
                    }
                    _ => {}
                }
            }
            InvokeTarget::CallSite(cs) => {
                if let Ok(site) = p.call_site(cs) {
                    if let Ok(HandleTarget::Method(b)) =
                        p.method_handle(site.bootstrap).map(|m| m.target)
                    {
                        sc.direct.push(b);
                    }
                    for a in &site.args {
                        if let ProgramValue::MethodHandle(h) = a {
                            self.handle(*h, sc);
                        }
                    }
                }
            }
            InvokeTarget::Extern(_) => {}
        }
        Some(())
    }

    /// A `VarHandle` write access mode on handle `h` (§4.3): of its resolved field, or of the
    /// non-`final` fields its lookup may denote (P18), every non-`final` field for a handle
    /// of unknown origin. `None` when the fuel runs out.
    fn var_handle_write(
        &self,
        h: Option<ValueId>,
        at: dexrs_model::CodeUnit,
        sc: &mut MethodScan,
        fuel: &mut Fuel,
    ) -> Option<()> {
        let r = Resolver::new(self.program, self.ir, self.p18);
        let target = match h {
            Some(h) => r.var_handle(h, fuel)?,
            None => Target::ALL,
        };
        sc.poison.push((
            at,
            Write {
                kind: WriteKind::VarHandle,
                target,
                fallback: Target::ALL,
                filter: var_handle_filter(self.p18),
            },
        ));
        Some(())
    }

    /// A `MethodHandle.invoke*` on handle value `h`: resolved when the handle is a
    /// `const-method-handle`, else an unresolved invocation (§4.2).
    fn invoke_handle(&self, h: ValueId, at: dexrs_model::CodeUnit, sc: &mut MethodScan) {
        if let Some((_, inst)) = super::ir::def_inst(self.ir, h) {
            if let Op::Const {
                value: ConstValue::MethodHandle(id),
                ..
            } = inst.op
            {
                self.handle(id, sc);
                return;
            }
        }
        sc.edges
            .push((at, Edge::Reflect(denote_member(self.program, self.ir, h))));
    }

    /// Records a call to a framework (or other non-program) member. Allocates nothing but
    /// the entries it records (and, once per prototype of the class scan, the descriptor of
    /// a modelled constructor). `None` when the fuel runs out (a reflective lookup the scan
    /// resolves through §8.1 charges it).
    #[allow(
        clippy::too_many_lines,
        clippy::many_single_char_names,
        reason = "one arm per reflective family, kept together, in the scan's short names"
    )]
    fn framework_call(
        &self,
        kind: InvokeKind,
        target: InvokeTarget,
        args: &[ValueId],
        at: dexrs_model::CodeUnit,
        sc: &mut MethodScan,
        fuel: &mut Fuel,
    ) -> Option<()> {
        let p = self.program;
        let s = p.symbols();
        let ir = self.ir;
        let Some(callee) = invoke_names(p, target) else {
            sc.edges.push((at, Edge::Callback));
            return Some(());
        };
        let (class, name) = (callee.class, callee.name);
        let arg = |k: usize| args.get(k).copied();
        // Instance members take the receiver first.
        let first = usize::from(kind != InvokeKind::Static);
        let r = Resolver::new(p, ir, self.p18);
        match (class, name) {
            ("Ljava/lang/reflect/Method;", "invoke")
            | ("Ljava/lang/reflect/Constructor;", "newInstance") => {
                let d = arg(0).map_or(Denote::All, |v| denote_member(p, ir, v));
                sc.edges.push((at, Edge::Reflect(d)));
                return Some(());
            }
            ("Ljava/lang/Class;", "newInstance") => {
                let d = arg(0).map_or(Denote::All, |v| denote_class(p, ir, v));
                sc.edges.push((at, Edge::Reflect(d)));
                return Some(());
            }
            (
                "Ljava/lang/invoke/MethodHandle;",
                "invoke" | "invokeExact" | "invokeWithArguments",
            ) => {
                if let Some(h) = arg(0) {
                    self.invoke_handle(h, at, sc);
                }
                return Some(());
            }
            ("Ljava/lang/Class;", "forName") => {
                let init = if callee.is(s, &[STRING], CLASS) {
                    true
                } else if callee.is(s, &[STRING, "Z", "Ljava/lang/ClassLoader;"], CLASS) {
                    !arg(1).is_some_and(|v| is_const_int(ir, v, 0))
                } else {
                    false
                };
                let name_of = arg(0).map_or(ClassName::Computed, |v| const_class_name(p, ir, v));
                match name_of {
                    ClassName::Known(t) => {
                        if init && p.class_id(t).is_some() {
                            sc.inits.push(t);
                        }
                    }
                    ClassName::Other => {}
                    ClassName::Computed => {
                        sc.computed_names = true;
                        if init {
                            sc.edges.push((at, Edge::AllClinits));
                        }
                    }
                }
                // The class loader it may take runs program code: the generic rule below.
            }
            (_, "loadClass" | "findClass") if class.ends_with("ClassLoader;") => {
                if !arg(first).is_some_and(|v| is_const_string(p, ir, v)) {
                    sc.computed_names = true;
                }
                return Some(());
            }
            ("Ljava/lang/reflect/Field;", n) if field_value_access(n) => {
                // The access initialises the declaring class of a static field (§4.2).
                let d = arg(0).map_or(Denote::All, |v| denote_member(p, ir, v));
                sc.edges.push((at, Edge::Init(d)));
                if n.starts_with("set") {
                    // §4.3: a resolved Field.set* writes its field; an unresolved one the
                    // fields its lookup may denote, narrowed by class and name.
                    let target = match arg(0) {
                        Some(f) => r.field(f, fuel)?,
                        None => Target::ALL,
                    };
                    sc.poison.push((
                        at,
                        Write {
                            kind: WriteKind::FieldSet,
                            target,
                            fallback: Target::ALL,
                            filter: Filter::ANY,
                        },
                    ));
                    return Some(());
                }
                // A getter: the generic rule below, for the object it reads.
            }
            (
                "Ljava/lang/Class;",
                "getField" | "getDeclaredField" | "getFields" | "getDeclaredFields",
            ) => {
                let target = match name {
                    "getField" | "getDeclaredField" => {
                        let search = if name == "getField" {
                            FieldSearch::Public
                        } else {
                            FieldSearch::Declared
                        };
                        r.named(arg(0), arg(1), search, Statics::Yes, true, fuel)?
                    }
                    _ => {
                        let classes = arg(0).map_or(Denote::All, |v| denote_class(p, ir, v));
                        let inherited = name == "getFields";
                        Target::Set {
                            classes: match classes {
                                Denote::Sub(_) if inherited => Denote::All,
                                c => c,
                            },
                            inherited,
                            name: None,
                            statics: Statics::Yes,
                            instances: true,
                        }
                    }
                };
                sc.lookups.push(Lookup {
                    target,
                    fallback: Target::ALL,
                });
                if matches!(name, "getField" | "getDeclaredField")
                    && !arg(1).is_some_and(|v| is_const_string(p, ir, v))
                {
                    sc.computed_names = true;
                }
                return Some(());
            }
            ("Ljava/lang/Class;", "getMethod" | "getDeclaredMethod") => {
                if !arg(1).is_some_and(|v| is_const_string(p, ir, v)) {
                    sc.computed_names = true;
                }
                return Some(());
            }
            (c, n) if is_unsafe(c) => {
                if names_static_offset(n) {
                    sc.static_offsets = true;
                }
                if unsafe_writes(n) {
                    self.unsafe_write(&callee, kind, args, at, sc, fuel)?;
                }
                if n == "allocateInstance" {
                    // It initialises the class it instantiates.
                    let d = arg(first).map_or(Denote::All, |v| denote_class(p, ir, v));
                    sc.edges.push((at, Edge::Init(d)));
                }
                return Some(());
            }
            (c, n) if is_updater(c) => {
                if n == "newUpdater" {
                    let names = if class.contains("Reference") { 2 } else { 1 };
                    if !arg(names).is_some_and(|v| is_const_string(p, ir, v)) {
                        sc.computed_names = true;
                    }
                } else if kind != InvokeKind::Static
                    && !matches!(n, "get" | "getClass" | "toString" | "hashCode" | "equals")
                {
                    // §4.3: the updater's field, or the volatile instance fields of its
                    // kind its newUpdater may denote (P18).
                    let target = match arg(0) {
                        Some(u) => r.updater(u, fuel)?,
                        None => updater_unknown(self.p18),
                    };
                    sc.poison.push((
                        at,
                        Write {
                            kind: WriteKind::Updater,
                            target,
                            fallback: updater_unknown(self.p18),
                            filter: updater_filter(class, self.p18),
                        },
                    ));
                }
                return Some(());
            }
            ("Ljava/lang/invoke/VarHandle;", n) => {
                if var_handle_writes(n) {
                    self.var_handle_write(arg(0), at, sc, fuel)?;
                }
                return Some(());
            }
            ("Ljava/lang/invoke/MethodHandles$Lookup;", n) => {
                // A handle that writes a field is an untrusted write, recorded at the lookup
                // site, of the field it resolves to or of the fields of the classes it may
                // denote with its constant name (§4.3); one that reads it is a reflective
                // lookup (§4.4). The lookup searches the class, then its superclasses
                // (`findFieldOfType`).
                let on = |statics: Statics, instances: bool, fuel: &mut Fuel| {
                    r.named(
                        arg(first),
                        arg(first + 1),
                        FieldSearch::Superclasses,
                        statics,
                        instances,
                        fuel,
                    )
                };
                let member = |fuel: &mut Fuel| match arg(first) {
                    Some(f) => r.field(f, fuel),
                    None => Some(Target::ALL),
                };
                let write = |target: Target, filter: Filter, sc: &mut MethodScan| {
                    sc.poison.push((
                        at,
                        Write {
                            kind: WriteKind::MethodHandle,
                            target,
                            fallback: Target::ALL,
                            filter,
                        },
                    ));
                };
                let lookup = |target: Target, sc: &mut MethodScan| {
                    sc.lookups.push(Lookup {
                        target,
                        fallback: Target::ALL,
                    });
                };
                match n {
                    "findSetter" => write(on(Statics::No, true, fuel)?, Filter::ANY, sc),
                    "findStaticSetter" => write(on(Statics::Yes, false, fuel)?, Filter::ANY, sc),
                    "findVarHandle" => {
                        let t = on(Statics::No, true, fuel)?;
                        write(t.clone(), var_handle_filter(self.p18), sc);
                        lookup(t, sc);
                    }
                    "findStaticVarHandle" => {
                        let t = on(Statics::Yes, false, fuel)?;
                        write(t.clone(), var_handle_filter(self.p18), sc);
                        lookup(t, sc);
                    }
                    "findGetter" => lookup(on(Statics::No, true, fuel)?, sc),
                    "findStaticGetter" => lookup(on(Statics::Yes, false, fuel)?, sc),
                    "unreflectSetter" => write(member(fuel)?, Filter::ANY, sc),
                    "unreflectVarHandle" => {
                        let t = member(fuel)?;
                        write(t.clone(), var_handle_filter(self.p18), sc);
                        lookup(t, sc);
                    }
                    "unreflectGetter" => lookup(member(fuel)?, sc),
                    _ => {}
                }
                if matches!(
                    n,
                    "findVirtual"
                        | "findStatic"
                        | "findSpecial"
                        | "findGetter"
                        | "findSetter"
                        | "findStaticGetter"
                        | "findStaticSetter"
                        | "findVarHandle"
                        | "findStaticVarHandle"
                ) && !arg(first + 1).is_some_and(|v| is_const_string(p, ir, v))
                {
                    sc.computed_names = true;
                }
                // The generic rule below: the lookup and the `Class` values it takes.
            }
            _ => {}
        }
        if (LOADERS.contains(&class) && name == "<init>")
            || (class == "Ldalvik/system/DexFile;" && matches!(name, "loadDex" | "<init>"))
        {
            sc.loader = true;
        }
        if no_callback(s, &callee, self.descs) {
            return Some(());
        }
        // The references the member receives: the receiver, then the reference parameters.
        let receiver = (kind != InvokeKind::Static)
            .then(|| arg(0).map(|r| (r, class)))
            .flatten();
        let params = callee.params.iter().enumerate().filter_map(|(k, &pt)| {
            let pd = s.type_desc(pt);
            if pd.starts_with('L') || pd.starts_with('[') {
                arg(first + k).map(|v| (v, pd))
            } else {
                None
            }
        });
        let is_object_hashcode =
            class == "Ljava/lang/Object;" && name == "hashCode" && callee.is(s, &[], "I");
        let mut callback = false;
        let mut open: Vec<TypeId> = Vec::new();
        for (v, declared) in receiver.into_iter().chain(params) {
            if matches!(ir.value(v).map(|x| x.hint), Some(dexrs_ir::TypeHint::Null)) {
                continue;
            }
            let ty = value_type(ir, v).filter(|&t| s.is_class(t) || s.is_array(t));
            let desc_of = ty.map_or(declared, |t| s.type_desc(t));
            if !is_object_hashcode && CLASS_SUPERTYPES.contains(&desc_of) {
                sc.edges.push((at, Edge::Reflect(denote_class(p, ir, v))));
            }
            match classify_type(desc_of) {
                TypeClass::Final => {}
                TypeClass::Open => match s.lookup_type(desc_of) {
                    Some(t) => open.push(t),
                    None => callback = true,
                },
                TypeClass::Unmodelled => callback = true,
            }
        }
        if callback {
            sc.edges.push((at, Edge::Callback));
        } else if !open.is_empty() {
            open.sort_unstable();
            open.dedup();
            sc.edges
                .push((at, Edge::MaybeCallback(open.into_boxed_slice())));
        }
        Some(())
    }

    /// An `Unsafe` member that writes memory (§4.3): the field of its offset when the offset
    /// resolves (`objectFieldOffset(f)`, directly or through a holder), otherwise every
    /// instance field of its value kind declared by a class its object operand may be an
    /// instance of, and every static field of that kind when the program names
    /// `staticFieldOffset` or `staticFieldBase` (P18). A raw-address member (whose first
    /// parameter is a `long`) writes no field. `None` when the fuel runs out.
    fn unsafe_write(
        &self,
        callee: &super::ir::Callee<'_>,
        kind: InvokeKind,
        args: &[ValueId],
        at: dexrs_model::CodeUnit,
        sc: &mut MethodScan,
        fuel: &mut Fuel,
    ) -> Option<()> {
        let s = self.program.symbols();
        let first = usize::from(kind != InvokeKind::Static);
        let param = |k: usize| callee.params.get(k).map_or("", |&t| s.type_desc(t));
        let r = Resolver::new(self.program, self.ir, self.p18);
        // copyMemory(Object src, long, Object dest, long, long) writes its destination.
        let (obj_at, off_at) = if callee.name.starts_with("copyMemory") && callee.params.len() == 5
        {
            (2, 3)
        } else {
            (0, 1)
        };
        if !param(obj_at).starts_with('L') || param(off_at) != "J" {
            // A raw address: native memory, no field.
            return Some(());
        }
        let width = if callee.name.starts_with("copyMemory") || callee.name.starts_with("setMemory")
        {
            Width::Any
        } else {
            unsafe_width(callee.name)
        };
        let obj = args.get(first + obj_at).copied();
        let (classes, inherited) = r.instance_classes(obj);
        // P18: Android's Unsafe yields no static offset, so an unresolved write reaches
        // statics only when the program names staticFieldOffset or staticFieldBase; until
        // P18 is confirmed, its fallback: static fields too.
        let fallback = Target::Set {
            classes,
            inherited,
            name: None,
            statics: if self.p18 {
                Statics::IfOffsets
            } else {
                Statics::Yes
            },
            instances: true,
        };
        let target = match args.get(first + off_at) {
            Some(&o) => r.offset(o, fallback.clone(), fuel)?,
            None => fallback.clone(),
        };
        sc.poison.push((
            at,
            Write {
                kind: WriteKind::Unsafe,
                target,
                fallback,
                filter: Filter {
                    width,
                    volatile_only: false,
                    non_final: false,
                },
            },
        ));
        Some(())
    }

    /// Whether every use of `root`, traced through phis and casts, is one §4.4 allows for a
    /// value read from a static array (`aget` of an element, `array-length`, an argument
    /// the read-only list names). In a `<clinit>` simulation's prefix (`exact`), the
    /// simulated writes are allowed too (§4.5): `aput` and `fill-array-data` on the value,
    /// with `own` an `sput` into one of the class's own statics, and an argument of a
    /// framework member that writes the array without keeping it; but not a write after
    /// the prefix's first inexact write (`stale`) whose index or value may be stale, nor a
    /// call there. `None` when the fuel runs out.
    pub(crate) fn array_uses_ok(
        &self,
        root: ValueId,
        exact: Option<&HashSet<InstId>>,
        stale: Option<&Stale>,
        own: bool,
        allow_return: bool,
        fuel: &mut Fuel,
    ) -> Option<bool> {
        let ir = self.ir;
        let mut seen = BTreeSet::new();
        let mut work = vec![root];
        let late = |i: InstId| stale.is_some_and(|s| s.late(i));
        let stale_value = |v: ValueId| stale.is_some_and(|s| s.value(v));
        while let Some(v) = work.pop() {
            if !seen.insert(v) {
                continue;
            }
            for u in self.uses.of(v) {
                fuel.consume(1).ok()?;
                let i = match *u {
                    Use::Term(b) => {
                        if allow_return
                            && ir
                                .block(b)
                                .is_some_and(|blk| blk.term == Terminator::Return(Some(v)))
                        {
                            continue;
                        }
                        // A null check (`if-eqz` / `if-nez`) neither mutates nor escapes the array.
                        if ir.block(b).is_some_and(|blk| {
                            matches!(
                                blk.term,
                                Terminator::If {
                                    cond: dexrs_ir::Cond::Eq | dexrs_ir::Cond::Ne,
                                    lhs,
                                    rhs: None,
                                    ..
                                } if lhs == v
                            )
                        }) {
                            continue;
                        }
                        return Some(false);
                    }
                    Use::Inst(i) => i,
                };
                let Some(inst) = ir.inst(i) else {
                    return Some(false);
                };
                let in_prefix = exact.is_some_and(|e| e.contains(&i));
                let ok = match inst.op {
                    Op::Phi { dst, .. } | Op::CheckCast { dst, .. } => {
                        work.push(dst);
                        true
                    }
                    Op::ArrayGet { array, index, .. } => array == v && index != v,
                    Op::ArrayLength { .. } => true,
                    Op::ArrayPut {
                        array,
                        index,
                        value,
                        ..
                    } => {
                        in_prefix
                            && array == v
                            && index != v
                            && value != v
                            && !(late(i) && (stale_value(index) || stale_value(value)))
                    }
                    Op::FillArrayData { .. } => in_prefix,
                    Op::StaticPut { field, .. } => {
                        in_prefix
                            && own
                            && self
                                .field_def(field)
                                .is_some_and(|(cd, fd)| fd.is_static && cd.ty == self.class.ty)
                    }
                    // A framework member the simulation evaluated exactly that writes the
                    // array and keeps no reference to it: its writes are in the simulated
                    // value (the char-pool idiom, §4.5). A program method is never one
                    // (§4.4: `fill(KEY)`), nor a view such as `ByteBuffer.wrap`.
                    Op::Invoke {
                        kind, target, args, ..
                    } => {
                        let args = ir.operands_of(args);
                        (in_prefix && !late(i) && self.write_only_call(kind, target, args, v))
                            || self.read_only_call(kind, target, args, v)
                    }
                    _ => false,
                };
                if !ok {
                    return Some(false);
                }
            }
        }
        Some(true)
    }

    /// Whether an invoke names a member outside the program's primary code.
    fn is_external(&self, kind: InvokeKind, target: InvokeTarget) -> bool {
        target.method().is_some_and(|m| {
            matches!(
                self.program.resolve_method(m, kind),
                Resolution::External { .. }
            )
        })
    }

    /// Whether every position of `v` among `args` is an array parameter that a framework
    /// member writes without keeping (see [`writes_not_retains`]).
    fn write_only_call(
        &self,
        kind: InvokeKind,
        target: InvokeTarget,
        args: &[ValueId],
        v: ValueId,
    ) -> bool {
        let Some(c) = invoke_names(self.program, target) else {
            return false;
        };
        if !self.is_external(kind, target) {
            return false;
        }
        let s = self.program.symbols();
        let first = usize::from(kind != InvokeKind::Static);
        args.iter()
            .enumerate()
            .all(|(k, &a)| a != v || (k >= first && writes_not_retains(s, &c, k - first)))
    }

    /// Whether every position of `v` among `args` is an array parameter of a member on the
    /// read-only list (§4.4).
    pub(crate) fn read_only_call(
        &self,
        kind: InvokeKind,
        target: InvokeTarget,
        args: &[ValueId],
        v: ValueId,
    ) -> bool {
        let Some(c) = invoke_names(self.program, target) else {
            return false;
        };
        if !self.is_external(kind, target) {
            return false;
        }
        let desc = self.descs.of(self.program.symbols(), c.proto);
        let first = usize::from(kind != InvokeKind::Static);
        args.iter().enumerate().all(|(k, &a)| {
            a != v || (k >= first && read_only_consumer(c.class, c.name, &desc, k - first))
        })
    }

    /// The constructor-relevant `this` values (empty for other methods).
    pub(crate) fn this(&self) -> &BTreeSet<ValueId> {
        &self.this
    }

    /// The IR.
    pub(crate) fn ir(&self) -> &'a MethodIr {
        self.ir
    }
}

/// Whether `desc` is a 1D primitive array descriptor supported by table recovery
/// (`[B`, `[C`, `[S`, `[I`, `[J`).
pub(crate) fn is_prim_array_desc(desc: &str) -> bool {
    matches!(desc, "[B" | "[C" | "[S" | "[I" | "[J")
}

/// Whether a static of type `desc` may hold an array: an array type, or one of the types
/// arrays are assignable to.
pub(crate) fn array_like(desc: &str) -> bool {
    desc.starts_with('[')
        || matches!(
            desc,
            "Ljava/lang/Object;" | "Ljava/lang/Cloneable;" | "Ljava/io/Serializable;"
        )
}

/// Extracts a compact [`IntHelperSummary`] if `ir` is a pure single-block 0-arg static `()I`
/// helper method (e.g. `return 0xFFFFFDC3 ^ C264.f264;`), reading static integral fields
/// from at most one declaring class with no catches or side effects.
pub(crate) fn extract_int_helper(
    program: &Program<'_>,
    cd: &ClassDef,
    ir: &MethodIr,
) -> Option<IntHelperSummary> {
    if !ir.params.is_empty() {
        return None;
    }
    let s = program.symbols();
    let sym = s.get_method(ir.method)?;
    let proto = s.get_proto(sym.proto)?;
    if !proto.params.is_empty() || s.type_desc(proto.ret) != "I" {
        return None;
    }
    let blk = ir.block(ir.entry)?;
    if !blk.catches.is_empty() || blk.insts.is_empty() || blk.insts.len() > MAX_INT_HELPER_INSTS {
        return None;
    }
    let Terminator::Return(Some(ret_val)) = blk.term else {
        return None;
    };

    let mut val_slot: BTreeMap<ValueId, u8> = BTreeMap::new();
    let mut insts: Vec<IntHelperInst> = Vec::with_capacity(blk.insts.len());
    let mut field_class: Option<TypeId> = None;

    for &i in &blk.insts {
        let inst = ir.inst(i)?;
        let slot = u8::try_from(insts.len()).ok()?;
        let (dst, encoded) = match inst.op {
            Op::Const {
                dst,
                value: ConstValue::I32(k),
            } => (dst, IntHelperInst::Const(k)),
            Op::StaticGet {
                dst,
                field: FieldTarget::Field(fid),
                ..
            } => {
                let (cid, idx) = program.resolve_field_def(fid)?;
                let f_cd = program.get_class_by_id(cid)?;
                if program.role(f_cd.dex) != Role::Primary {
                    return None;
                }
                let fd = f_cd.fields.get(idx)?;
                if !fd.is_static {
                    return None;
                }
                let fs = s.get_field(fd.id)?;
                if !matches!(s.type_desc(fs.ty), "I" | "B" | "S" | "C" | "Z") {
                    return None;
                }
                match field_class {
                    None => field_class = Some(f_cd.ty),
                    Some(prev) if prev == f_cd.ty => {}
                    Some(_) => return None,
                }
                (dst, IntHelperInst::StaticGet(fd.id))
            }
            Op::Unary { dst, op, src }
                if matches!(
                    op,
                    UnOp::NegInt
                        | UnOp::NotInt
                        | UnOp::IntToByte
                        | UnOp::IntToChar
                        | UnOp::IntToShort
                ) =>
            {
                let src_slot = *val_slot.get(&src)?;
                (dst, IntHelperInst::Unary { op, src: src_slot })
            }
            Op::Binary {
                dst,
                op,
                kind: NumKind::Int,
                lhs,
                rhs,
            } => {
                let lhs_slot = *val_slot.get(&lhs)?;
                let rhs_slot = *val_slot.get(&rhs)?;
                (
                    dst,
                    IntHelperInst::Binary {
                        op,
                        lhs: lhs_slot,
                        rhs: rhs_slot,
                    },
                )
            }
            _ => return None,
        };
        val_slot.insert(dst, slot);
        insts.push(encoded);
    }

    let ret = *val_slot.get(&ret_val)?;
    Some(IntHelperSummary {
        method: ir.method,
        class: field_class.unwrap_or(cd.ty),
        insts,
        ret,
    })
}

/// Returns `true` if `ir` is a pure single-block 1-arg static `hashCode()` proxy
/// (`m(Object|String) -> int`) whose body contains only optional `CheckCast`s to
/// `String`/`Object`, a single `InvokeKind::Virtual` to `Object.hashCode()I` or
/// `String.hashCode()I` on `param0` (through casts), and `Terminator::Return(Some(r))`.
pub(crate) fn is_hashcode_proxy(program: &Program<'_>, cd: &ClassDef, ir: &MethodIr) -> bool {
    let &[param0] = ir.params.as_slice() else {
        return false;
    };
    if ir.blocks.len() != 1 {
        return false;
    }
    let is_static = cd
        .methods
        .iter()
        .find(|md| md.id == ir.method)
        .is_some_and(|md| md.access.is_static());
    if !is_static {
        return false;
    }
    let s = program.symbols();
    let Some(sym) = s.get_method(ir.method) else {
        return false;
    };
    let Some(proto) = s.get_proto(sym.proto) else {
        return false;
    };
    let &[p0_ty] = &*proto.params else {
        return false;
    };
    if !matches!(
        s.type_desc(p0_ty),
        "Ljava/lang/Object;" | "Ljava/lang/String;"
    ) || s.type_desc(proto.ret) != "I"
    {
        return false;
    }
    let Some(blk) = ir.block(ir.entry) else {
        return false;
    };
    if !blk.catches.is_empty() {
        return false;
    }
    let Terminator::Return(Some(ret_val)) = blk.term else {
        return false;
    };

    let mut aliases: Vec<ValueId> = vec![param0];
    let mut invoke_res: Option<ValueId> = None;

    for &i in &blk.insts {
        let Some(inst) = ir.inst(i) else {
            return false;
        };
        match inst.op {
            Op::CheckCast { dst, obj, ty }
                if invoke_res.is_none()
                    && aliases.contains(&obj)
                    && matches!(s.type_desc(ty), "Ljava/lang/String;" | "Ljava/lang/Object;") =>
            {
                aliases.push(dst);
            }
            Op::Invoke {
                dst: Some(r),
                kind: InvokeKind::Virtual,
                target: InvokeTarget::Method(t),
                args,
            } if invoke_res.is_none() => {
                let &[arg0] = ir.operands_of(args) else {
                    return false;
                };
                if !aliases.contains(&arg0) {
                    return false;
                }
                let Some(ms) = s.get_method(t) else {
                    return false;
                };
                if !matches!(
                    s.type_desc(ms.class),
                    "Ljava/lang/Object;" | "Ljava/lang/String;"
                ) || s.get_string(ms.name) != Some("hashCode")
                {
                    return false;
                }
                let Some(mp) = s.get_proto(ms.proto) else {
                    return false;
                };
                if !mp.params.is_empty() || s.type_desc(mp.ret) != "I" {
                    return false;
                }
                invoke_res = Some(r);
            }
            _ => return false,
        }
    }

    invoke_res == Some(ret_val)
}
