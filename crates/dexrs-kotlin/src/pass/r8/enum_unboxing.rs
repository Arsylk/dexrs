//! `docs/KOTLIN.md` §4.15, row 3 (`enum unboxing`):
//!
//! Retypes intra-method `int` `0..n` flows from `ordinal + 1` constants into R8 unboxing utility
//! methods and switches back to the enum (`0` as `null`, utility calls as enum members). Strictly
//! refuses arithmetic on unboxed values or cross-signature flows (parameters, returns, fields stay
//! `int` with a constant-name comment).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use dexrs_ast::{
    CaseLabel, ElvisDefault, Expr, ExprKind, JBinOp, JString, JType, KBlock, KLocal, KLog, KNull,
    KType, LambdaBody, Literal, LocalId, LocalRole, MemberAst, MethodAst, Provenance, Stmt, Tier,
    UnitAst, WhenArm, WhenCond, WhenExpr, WhenOrigin, WhenSubject,
};
use dexrs_idioms::{IdiomTarget, Pass, UnitFacts, walk};
use dexrs_ir::{
    BinOp, BlockId, Cond, ConstValue, Def, Fuel, InvokeKind, InvokeTarget, MethodIr, Op,
    Terminator, ValueId,
};
use dexrs_model::{ClassDef, ClassId, FieldId, MethodId, Program, TypeId};

use crate::pass::metadata::km_ast::planned_of;
use crate::plan::{KotlinProgram, shape};

/// Pass name in `docs/KOTLIN.md` §4.15.
pub(crate) const PASS_NAME: &str = "enum unboxing";

/// Row 3 of `docs/KOTLIN.md` §4.15 (`enum unboxing`).
pub(crate) struct EnumUnboxingPass;

/// Static instance registered in `pass::r8::ROWS`.
pub(crate) static ENUM_UNBOXING: EnumUnboxingPass = EnumUnboxingPass;

const MAX_DEPTH: usize = walk::WALK_DEPTH;
/// Deepest body (in `walk::nesting` levels) the pass analyses; see `process_method`.
const MAX_BODY_NESTING: usize = 100;
/// Largest DEX code size (code units) of a method classified as an unboxing utility.
const MAX_UTILITY_CODE_UNITS: usize = 8192;

/// A resolved program enum class with its constants in ordinal order `0..n-1`.
#[derive(Clone, Debug, PartialEq, Eq)]
struct EnumInfo {
    class: ClassId,
    ty: TypeId,
    /// `(constant_name, static_enum_field)` in ordinal order (`ordinal = index`, unboxed value = `index + 1`).
    constants: Vec<(String, FieldId)>,
}

/// Identity of an unboxed enum discovered from an R8 local unboxing utility.
#[derive(Clone, Debug, PartialEq, Eq)]
enum EnumTarget {
    /// Matched uniquely to an existing enum class in the program.
    Resolved(EnumInfo),
    /// Original enum class was removed by R8; only the constant names in ordinal order survive.
    Unresolved { names: Vec<String> },
}

impl EnumTarget {
    fn len(&self) -> usize {
        match self {
            Self::Resolved(info) => info.constants.len(),
            Self::Unresolved { names } => names.len(),
        }
    }

    fn names(&self) -> Vec<&str> {
        match self {
            Self::Resolved(info) => info.constants.iter().map(|(n, _)| n.as_str()).collect(),
            Self::Unresolved { names } => names.iter().map(String::as_str).collect(),
        }
    }

    fn key(&self) -> EnumKey {
        match self {
            Self::Resolved(info) => EnumKey::Resolved(info.class),
            Self::Unresolved { names } => EnumKey::Unresolved(names.clone()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum EnumKey {
    Resolved(ClassId),
    Unresolved(Vec<String>),
}

/// Classification of an R8 enum unboxing utility method.
#[derive(Clone, Debug)]
enum UtilityKind {
    /// `$EnumUnboxingSharedUtility.zeroCheck(int)` / `checkNotZero(int)` `(I)V` or `(ILString;)V`.
    ZeroCheck,
    /// `$EnumUnboxingSharedUtility.ordinal(int)I`.
    Ordinal,
    /// `$EnumUnboxingSharedUtility.compareTo(int, int)I`.
    CompareTo,
    /// `$EnumUnboxingSharedUtility.equals(int, int)Z` (`throws_on_zero_lhs` distinguishes
    /// `e.equals(other)` from `Objects.equals(a, b)`).
    Equals { throws_on_zero_lhs: bool },
    /// `$EnumUnboxingSharedUtility.boxedOrdinalOrNull(int)Ljava/lang/Integer;`.
    BoxedOrdinalOrNull,
    /// `<Enum>$EnumUnboxingLocalUtility.name(int)String` or `toString(int)String`.
    NameOrToString {
        target: EnumTarget,
        /// `true` for `stringValueOf(int)` (returns `"null"` for `0`), `false` for `name`/`toString` (throws on `0`).
        null_returns_string: bool,
        /// `true` if the method name confirms `toString` (or `false` for `name`).
        is_to_string: bool,
    },
    /// `<Enum>$EnumUnboxingLocalUtility.valueOf(String)I`.
    ValueOf { target: EnumTarget },
}

struct UnboxingIndex<'a, 'p> {
    program: &'p Program<'p>,
    kp: &'a KotlinProgram,
    facts: &'a UnitFacts<'p>,
    /// Program enums whose constant names are exactly a given name list (scan results, keyed
    /// by the list; only complete scans are cached).
    enums_by_names: BTreeMap<Vec<String>, Vec<EnumInfo>>,
    /// Cache of classified utility methods (`None` = not an unboxing utility).
    util_cache: BTreeMap<MethodId, Option<UtilityKind>>,
    /// Cache of "static utility holder" checks per class.
    holder_cache: BTreeMap<ClassId, bool>,
}

impl<'a, 'p> UnboxingIndex<'a, 'p> {
    fn new(facts: &'a UnitFacts<'p>, kp: &'a KotlinProgram) -> Self {
        Self {
            program: facts.program,
            kp,
            facts,
            enums_by_names: BTreeMap::new(),
            util_cache: BTreeMap::new(),
            holder_cache: BTreeMap::new(),
        }
    }

    /// The program enums whose constants are exactly `names` in ordinal order. Scans only
    /// direct subclasses of `java.lang.Enum` (already indexed in `ClassId` order by the
    /// program hierarchy) at one fuel each, filters by the constant fields' names (no lift),
    /// and lifts only the `<clinit>` of the enums left. `None` when the budget ran out
    /// (nothing is cached).
    fn enums_named(&mut self, names: &[String], fuel: &mut Fuel) -> Option<Vec<EnumInfo>> {
        if let Some(found) = self.enums_by_names.get(names) {
            return Some(found.clone());
        }
        let s = self.program.symbols();
        let Some(enum_ty) = s.lookup_type("Ljava/lang/Enum;") else {
            self.enums_by_names.insert(names.to_vec(), Vec::new());
            return Some(Vec::new());
        };
        let wanted: BTreeSet<&str> = names.iter().map(String::as_str).collect();
        let mut found = Vec::new();
        for &cid in self.program.subclasses(enum_ty) {
            fuel.consume(1).ok()?;
            let Some(def) = self.program.get_class_by_id(cid) else {
                continue;
            };
            if !def.access.is_enum() {
                continue;
            }
            let mut count = 0usize;
            let mut all_named = true;
            for f in def
                .fields
                .iter()
                .filter(|f| f.is_static && f.access.is_enum())
            {
                count += 1;
                let name = s
                    .get_field(f.id)
                    .and_then(|fs| s.get_string(fs.name))
                    .unwrap_or("");
                all_named &= wanted.contains(name);
            }
            if count != names.len() || !all_named {
                continue;
            }
            if let Some(info) = extract_enum_info(self.program, self.facts, def.id, fuel) {
                if info.constants.iter().map(|(n, _)| n).eq(names.iter()) {
                    found.push(info);
                }
            }
            if fuel.is_exhausted() {
                return None;
            }
        }
        self.enums_by_names.insert(names.to_vec(), found.clone());
        Some(found)
    }

    /// Whether `def` is a static utility holder (no instance methods but `<init>`), charging
    /// one fuel per method on the first query of each class.
    fn is_static_holder(&mut self, def: &ClassDef, fuel: &mut Fuel) -> bool {
        if let Some(&cached) = self.holder_cache.get(&def.id) {
            return cached;
        }
        let mut ok = true;
        for other in &def.methods {
            if fuel.consume(1).is_err() {
                return false;
            }
            if !(other.access.is_static() || shape::name(self.program, other.id) == "<init>") {
                ok = false;
                break;
            }
        }
        self.holder_cache.insert(def.id, ok);
        ok
    }

    fn classify_method(&mut self, m: MethodId, fuel: &mut Fuel) -> Option<UtilityKind> {
        if let Some(cached) = self.util_cache.get(&m) {
            return cached.clone();
        }
        let kind = self.classify_uncached(m, fuel);
        self.util_cache.insert(m, kind.clone());
        kind
    }

    fn classify_uncached(&mut self, m: MethodId, fuel: &mut Fuel) -> Option<UtilityKind> {
        let s = self.program.symbols();
        let msym = s.get_method(m)?;
        let cid = self.program.class_id(msym.class)?;
        // R8 unboxing utility classes carry no Kotlin metadata.
        if self.kp.metadata(cid).is_some() || self.kp.is_kotlin_class(cid) {
            return None;
        }
        let def = self.program.get_class_by_id(cid)?;
        let cdesc = s.type_desc(def.ty);
        let name_confirms = cdesc.contains("EnumUnboxing");
        // Must be synthetic or confirmed by `$EnumUnboxing*` name, and a static utility holder.
        if !def.access.is_synthetic() && !name_confirms {
            return None;
        }
        if def.access.is_interface() || def.access.is_enum() || def.access.is_annotation() {
            return None;
        }
        let (_, m_idx) = self.program.method_def(m)?;
        let md = def.methods.get(m_idx)?;
        if !md.access.is_static() || md.code.is_none() {
            return None;
        }
        // Utility classes have no instance methods (except optional private <init>).
        if !self.is_static_holder(def, fuel) {
            return None;
        }

        let proto = s.get_proto(msym.proto)?;
        let ret_desc = s.type_desc(proto.ret);
        let param_descs: Vec<&str> = proto.params.iter().map(|&p| s.type_desc(p)).collect();

        // Bound the lift by the DEX code size (a 256-constant `name`/`valueOf` utility stays
        // well below this) and never lift on an exhausted budget.
        if shape::code_units(self.program, md, def).is_none_or(|n| n > MAX_UTILITY_CODE_UNITS)
            || fuel.is_exhausted()
        {
            return None;
        }
        let ir = self.facts.ir(m)?;
        if fuel.consume((ir.insts.len() as u64).max(1)).is_err() {
            return None;
        }
        if !ir_utility_ops_ok(self.program, &ir) {
            return None;
        }
        let mname = s.get_string(msym.name).unwrap_or("");

        match (param_descs.as_slice(), ret_desc) {
            // zeroCheck(int)V or zeroCheck(int, String)V
            (["I"] | ["I", "Ljava/lang/String;"], "V") => {
                if ir_is_zero_check(self.program, &ir) {
                    return Some(UtilityKind::ZeroCheck);
                }
            }
            // ordinal(int)I
            (["I"], "I") => {
                if ir_is_ordinal(self.program, &ir, name_confirms) {
                    return Some(UtilityKind::Ordinal);
                }
            }
            // compareTo(int, int)I
            (["I", "I"], "I") => {
                if ir_is_compare_to(self.program, &ir) {
                    return Some(UtilityKind::CompareTo);
                }
            }
            // equals(int, int)Z
            (["I", "I"], "Z") => {
                if let Some(throws_on_zero_lhs) = ir_is_equals(self.program, &ir, name_confirms) {
                    return Some(UtilityKind::Equals { throws_on_zero_lhs });
                }
            }
            // boxedOrdinalOrNull(int)Integer
            (["I"], "Ljava/lang/Integer;") => {
                if ir_is_boxed_ordinal_or_null(self.program, &ir) {
                    return Some(UtilityKind::BoxedOrdinalOrNull);
                }
            }
            // name(int)String / toString(int)String / stringValueOf(int)String
            (["I"], "Ljava/lang/String;") => {
                if let Some((names, null_returns_string)) =
                    ir_is_name_or_to_string(self.program, &ir)
                {
                    let target = self.match_enum_target(cdesc, names, fuel)?;
                    let is_to_string = mname == "toString" || mname.contains("toString");
                    return Some(UtilityKind::NameOrToString {
                        target,
                        null_returns_string,
                        is_to_string,
                    });
                }
            }
            // valueOf(String)I
            (["Ljava/lang/String;"], "I") => {
                if let Some(names) = ir_is_value_of(self.program, &ir) {
                    let target = self.match_enum_target(cdesc, names, fuel)?;
                    return Some(UtilityKind::ValueOf { target });
                }
            }
            _ => {}
        }
        None
    }

    fn match_enum_target(
        &mut self,
        util_desc: &str,
        names: Vec<String>,
        fuel: &mut Fuel,
    ) -> Option<EnumTarget> {
        // `<Owner>$EnumUnboxingLocalUtility;` names its enum: look the owner up directly.
        if let Some(owner_desc) = util_desc
            .strip_suffix("$EnumUnboxingLocalUtility;")
            .map(|p| format!("{p};"))
        {
            let owner = self
                .program
                .symbols()
                .lookup_type(&owner_desc)
                .and_then(|t| self.program.class_id(t));
            let Some(owner) = owner else {
                // R8 removed the enum class: only its constant names survive.
                return Some(EnumTarget::Unresolved { names });
            };
            // The owner exists: it must be that enum with exactly these constants.
            let info = extract_enum_info(self.program, self.facts, owner, fuel)?;
            let names_match = info.constants.iter().map(|(n, _)| n).eq(names.iter());
            return names_match.then_some(EnumTarget::Resolved(info));
        }
        let matches = self.enums_named(&names, fuel)?;
        match matches.as_slice() {
            [only] => Some(EnumTarget::Resolved(only.clone())),
            [] => Some(EnumTarget::Unresolved { names }),
            // Multiple distinct enums share the exact same constant name sequence: ambiguous.
            _ => None,
        }
    }
}

/// Extracts an enum's `(name, FieldId)` list in ordinal order `0..n-1` from its `<clinit>`.
fn extract_enum_info(
    program: &Program<'_>,
    facts: &UnitFacts<'_>,
    cid: ClassId,
    fuel: &mut Fuel,
) -> Option<EnumInfo> {
    let def = program.get_class_by_id(cid)?;
    if !def.access.is_enum() {
        return None;
    }
    let enum_fields: BTreeSet<FieldId> = def
        .fields
        .iter()
        .filter(|f| f.is_static && f.access.is_enum())
        .map(|f| f.id)
        .collect();
    if enum_fields.is_empty() {
        return None;
    }
    let clinit = def
        .methods
        .iter()
        .find(|m| shape::name(program, m.id) == "<clinit>")?
        .id;
    let ir = facts.ir(clinit)?;
    if fuel.consume((ir.insts.len() as u64).max(1)).is_err() {
        return None;
    }

    // Track `new E(name, ordinal, ...)` for every allocated enum constant.
    let mut ctor_info: BTreeMap<ValueId, (String, i32)> = BTreeMap::new();
    for inst in &ir.insts {
        if let Op::Invoke {
            target: InvokeTarget::Method(m),
            args,
            ..
        } = inst.op
        {
            if shape::name(program, m) == "<init>" {
                let a = ir.operands_of(args);
                if let [this_v, name_v, ord_v, ..] = a {
                    let name_s = const_string_val(program, &ir, *name_v);
                    let ord = const_i32_val(&ir, *ord_v);
                    if let (Some(n), Some(o)) = (name_s, ord) {
                        ctor_info.entry(*this_v).or_insert((n, o));
                    }
                }
            }
        }
    }

    let mut by_ord: BTreeMap<usize, (String, FieldId)> = BTreeMap::new();
    for inst in &ir.insts {
        if let Op::StaticPut { field, value, .. } = inst.op {
            if !enum_fields.contains(&field) {
                continue;
            }
            let (name, ord) = ctor_info.get(&value)?;
            let ord_u = usize::try_from(*ord).ok()?;
            if by_ord.insert(ord_u, (name.clone(), field)).is_some() {
                return None;
            }
        }
    }
    if by_ord.len() != enum_fields.len() {
        return None;
    }
    let mut constants = Vec::with_capacity(by_ord.len());
    for i in 0..by_ord.len() {
        constants.push(by_ord.remove(&i)?);
    }
    Some(EnumInfo {
        class: cid,
        ty: def.ty,
        constants,
    })
}

fn def_op(ir: &MethodIr, v: ValueId) -> Option<&Op> {
    match ir.value(v)?.def {
        Def::Inst(i) => ir.inst(i).map(|x| &x.op),
        _ => None,
    }
}

fn const_i32_val(ir: &MethodIr, v: ValueId) -> Option<i32> {
    match def_op(ir, v)? {
        Op::Const {
            value: ConstValue::I32(x),
            ..
        } => Some(*x),
        _ => None,
    }
}

fn const_string_val(program: &Program<'_>, ir: &MethodIr, v: ValueId) -> Option<String> {
    match def_op(ir, v)? {
        Op::Const {
            value: ConstValue::String(sid),
            ..
        } => program.symbols().get_string(*sid).map(str::to_owned),
        _ => None,
    }
}

fn is_param(ir: &MethodIr, v: ValueId, idx: u16) -> bool {
    ir.value(v).is_some_and(|val| val.def == Def::Param(idx))
}

/// Whether `block` (following trivial `Goto`s) unconditionally terminates in `throw null` or
/// `throw new NullPointerException(..)`: the exception `e!!` (and every enum member call on a
/// `null` receiver) throws, so the utility's zero case maps onto Kotlin exactly.
fn block_always_throws(program: &Program<'_>, ir: &MethodIr, b: BlockId) -> bool {
    block_throws_one_of(program, ir, b, &["Ljava/lang/NullPointerException;"])
}

/// Whether `b` (following trivial `Goto`s) terminates in `throw null` or in a throw of a fresh
/// instance of one of `classes`.
fn block_throws_one_of(
    program: &Program<'_>,
    ir: &MethodIr,
    mut b: BlockId,
    classes: &[&str],
) -> bool {
    let mut visited = BTreeSet::new();
    while visited.insert(b) && visited.len() <= 8 {
        let Some(blk) = ir.block(b) else {
            return false;
        };
        match blk.term {
            Terminator::Throw(v) => {
                return match def_op(ir, v) {
                    // `throw null` (Dalvik's `null` is the constant `0`).
                    Some(Op::Const {
                        value: ConstValue::I32(0),
                        ..
                    }) => true,
                    Some(Op::NewInstance { ty, .. }) => {
                        classes.contains(&program.symbols().type_desc(*ty))
                    }
                    _ => false,
                };
            }
            Terminator::Goto(target) => b = target,
            _ => return false,
        }
    }
    false
}

/// Whether every instruction of a candidate utility is one R8's unboxing utilities use, with no
/// exception handler anywhere: constants, phis, `int` `+`/`-`, `Integer.valueOf(int)`,
/// `String.equals`, and building a `NullPointerException` / `IllegalArgumentException`
/// (with `StringBuilder` / `String` message helpers). Anything else (a store, another call, a
/// monitor) is an effect the rewrite would delete, so the method is no utility.
fn ir_utility_ops_ok(program: &Program<'_>, ir: &MethodIr) -> bool {
    const ALLOC_OK: &[&str] = &[
        "Ljava/lang/NullPointerException;",
        "Ljava/lang/IllegalArgumentException;",
        "Ljava/lang/StringBuilder;",
    ];
    let s = program.symbols();
    for b in ir.block_ids() {
        let Some(blk) = ir.block(b) else {
            return false;
        };
        if !blk.catches.is_empty() {
            return false;
        }
    }
    for inst in &ir.insts {
        let ok = match inst.op {
            Op::Const { value, .. } => matches!(value, ConstValue::I32(_) | ConstValue::String(_)),
            Op::Phi { .. }
            | Op::Binary {
                op: BinOp::Add | BinOp::Sub,
                kind: dexrs_ir::NumKind::Int,
                ..
            } => true,
            Op::NewInstance { ty, .. } => ALLOC_OK.contains(&s.type_desc(ty)),
            Op::Invoke {
                target: InvokeTarget::Method(m),
                ..
            } => s.get_method(m).is_some_and(|ms| {
                let class = s.type_desc(ms.class);
                let name = s.get_string(ms.name).unwrap_or("");
                match class {
                    "Ljava/lang/Integer;" => name == "valueOf",
                    "Ljava/lang/String;" => matches!(name, "equals" | "valueOf" | "concat"),
                    "Ljava/lang/StringBuilder;" => {
                        matches!(name, "<init>" | "append" | "toString")
                    }
                    "Ljava/lang/NullPointerException;" | "Ljava/lang/IllegalArgumentException;" => {
                        name == "<init>"
                    }
                    _ => false,
                }
            }),
            _ => false,
        };
        if !ok {
            return false;
        }
    }
    true
}

/// `v`, or — when `v` is a phi of block `at` — its argument for the edge from `prev`.
fn through_phi(ir: &MethodIr, at: BlockId, prev: Option<BlockId>, v: ValueId) -> Option<ValueId> {
    let Some(Def::Phi(iid)) = ir.value(v).map(|x| x.def) else {
        return Some(v);
    };
    let Some(Op::Phi { args, .. }) = ir.inst(iid).map(|i| i.op) else {
        return Some(v);
    };
    let blk = ir.block(at)?;
    if !blk.insts.contains(&iid) {
        return None;
    }
    let prev = prev?;
    let vals = ir.operands_of(args);
    let mut found = None;
    for (p, &a) in blk.preds.iter().zip(vals) {
        if p.block == prev {
            if found.is_some_and(|f| f != a) {
                return None;
            }
            found = Some(a);
        }
    }
    found
}

/// Checks if `blk.term` tests `param_idx == 0` (or `!= 0`) and returns `(zero_branch, nonzero_branch)`.
fn split_zero_test(ir: &MethodIr, b: BlockId, param_idx: u16) -> Option<(BlockId, BlockId)> {
    let blk = ir.block(b)?;
    let Terminator::If {
        cond,
        lhs,
        rhs,
        then_,
        else_,
    } = blk.term
    else {
        return None;
    };
    let lhs_is_p = is_param(ir, lhs, param_idx);
    let rhs_is_zero = rhs.is_none_or(|r| const_i32_val(ir, r) == Some(0));
    if lhs_is_p && rhs_is_zero {
        return match cond {
            Cond::Eq => Some((then_, else_)),
            Cond::Ne => Some((else_, then_)),
            _ => None,
        };
    }
    if let Some(r) = rhs {
        if is_param(ir, r, param_idx) && const_i32_val(ir, lhs) == Some(0) {
            return match cond {
                Cond::Eq => Some((then_, else_)),
                Cond::Ne => Some((else_, then_)),
                _ => None,
            };
        }
    }
    None
}

/// Checks if `b` (following trivial `Goto`s) returns `param_idx - 1`.
fn block_returns_param_minus_one(ir: &MethodIr, mut b: BlockId, param_idx: u16) -> bool {
    let mut visited = BTreeSet::new();
    while visited.insert(b) && visited.len() <= 8 {
        let Some(blk) = ir.block(b) else {
            return false;
        };
        match blk.term {
            Terminator::Goto(target) => b = target,
            Terminator::Return(Some(v)) => {
                return match def_op(ir, v) {
                    Some(Op::Binary {
                        op: BinOp::Sub,
                        lhs,
                        rhs,
                        ..
                    }) => is_param(ir, *lhs, param_idx) && const_i32_val(ir, *rhs) == Some(1),
                    Some(Op::Binary {
                        op: BinOp::Add,
                        lhs,
                        rhs,
                        ..
                    }) => {
                        (is_param(ir, *lhs, param_idx) && const_i32_val(ir, *rhs) == Some(-1))
                            || (is_param(ir, *rhs, param_idx)
                                && const_i32_val(ir, *lhs) == Some(-1))
                    }
                    _ => false,
                };
            }
            _ => return false,
        }
    }
    false
}

fn ir_is_zero_check(program: &Program<'_>, ir: &MethodIr) -> bool {
    if ir.blocks.len() > 6 {
        return false;
    }
    let Some((zero_b, nz_b)) = split_zero_test(ir, ir.entry, 0) else {
        return false;
    };
    if !block_always_throws(program, ir, zero_b) {
        return false;
    }
    let mut cur = nz_b;
    let mut visited = BTreeSet::new();
    while visited.insert(cur) && visited.len() <= 4 {
        let Some(blk) = ir.block(cur) else {
            return false;
        };
        if !blk.insts.is_empty() {
            return false;
        }
        match blk.term {
            Terminator::Return(None) => return true,
            Terminator::Goto(target) => cur = target,
            _ => return false,
        }
    }
    false
}

fn ir_is_ordinal(program: &Program<'_>, ir: &MethodIr, name_confirms: bool) -> bool {
    if ir.blocks.len() > 6 {
        return false;
    }
    if let Some((zero_b, nz_b)) = split_zero_test(ir, ir.entry, 0) {
        return block_always_throws(program, ir, zero_b)
            && block_returns_param_minus_one(ir, nz_b, 0);
    }
    // Straight `return p0 - 1` only when class name confirms `EnumUnboxing`.
    name_confirms && block_returns_param_minus_one(ir, ir.entry, 0)
}

fn ir_is_compare_to(program: &Program<'_>, ir: &MethodIr) -> bool {
    if ir.blocks.len() > 8 {
        return false;
    }
    let Some((z0, nz0)) = split_zero_test(ir, ir.entry, 0) else {
        return false;
    };
    if !block_always_throws(program, ir, z0) {
        return false;
    }
    let Some((z1, nz1)) = split_zero_test(ir, nz0, 1) else {
        return false;
    };
    if !block_always_throws(program, ir, z1) {
        return false;
    }
    let Some(blk) = ir.block(nz1) else {
        return false;
    };
    let Terminator::Return(Some(v)) = blk.term else {
        return false;
    };
    matches!(
        def_op(ir, v),
        Some(Op::Binary {
            op: BinOp::Sub,
            lhs,
            rhs,
            ..
        }) if is_param(ir, *lhs, 0) && is_param(ir, *rhs, 1)
    )
}

/// Checks `equals(int, int)Z`: returns `Some(throws_on_zero_lhs)`.
fn ir_is_equals(program: &Program<'_>, ir: &MethodIr, name_confirms: bool) -> Option<bool> {
    if ir.blocks.len() > 8 {
        return None;
    }
    let (start_b, throws_on_zero) = if let Some((z0, nz0)) = split_zero_test(ir, ir.entry, 0) {
        if block_always_throws(program, ir, z0) {
            (nz0, true)
        } else {
            (ir.entry, false)
        }
    } else if name_confirms {
        (ir.entry, false)
    } else {
        return None;
    };
    let blk = ir.block(start_b)?;
    let Terminator::If {
        cond,
        lhs,
        rhs: Some(rhs),
        then_,
        else_,
    } = blk.term
    else {
        return None;
    };
    let cmp_params = (is_param(ir, lhs, 0) && is_param(ir, rhs, 1))
        || (is_param(ir, lhs, 1) && is_param(ir, rhs, 0));
    if !cmp_params {
        return None;
    }
    let (eq_b, ne_b) = match cond {
        Cond::Eq => (then_, else_),
        Cond::Ne => (else_, then_),
        _ => return None,
    };
    if block_returns_i32(ir, start_b, eq_b) == Some(1)
        && block_returns_i32(ir, start_b, ne_b) == Some(0)
    {
        return Some(throws_on_zero);
    }
    None
}

/// The `int` constant returned by `b` (entered from `from`, following trivial `Goto`s and
/// resolving a phi of a shared return block through the edge taken).
fn block_returns_i32(ir: &MethodIr, from: BlockId, mut b: BlockId) -> Option<i32> {
    let mut prev = Some(from);
    let mut visited = BTreeSet::new();
    while visited.insert(b) && visited.len() <= 6 {
        let blk = ir.block(b)?;
        match blk.term {
            Terminator::Goto(target) => {
                prev = Some(b);
                b = target;
            }
            Terminator::Return(Some(v)) => return const_i32_val(ir, through_phi(ir, b, prev, v)?),
            _ => return None,
        }
    }
    None
}

fn ir_is_boxed_ordinal_or_null(program: &Program<'_>, ir: &MethodIr) -> bool {
    if ir.blocks.len() > 8 {
        return false;
    }
    let Some((z0, nz0)) = split_zero_test(ir, ir.entry, 0) else {
        return false;
    };
    if block_returns_i32(ir, ir.entry, z0) != Some(0) {
        return false;
    }
    let Some(blk) = ir.block(nz0) else {
        return false;
    };
    let Terminator::Return(Some(v)) = blk.term else {
        return false;
    };
    // `Integer.valueOf(p0 - 1)`
    if let Some(Op::Invoke {
        target: InvokeTarget::Method(m),
        args,
        ..
    }) = def_op(ir, v)
    {
        let s = program.symbols();
        if let Some(msym) = s.get_method(*m) {
            if s.type_desc(msym.class) == "Ljava/lang/Integer;"
                && s.get_string(msym.name) == Some("valueOf")
            {
                let a = ir.operands_of(*args);
                if let [arg] = a {
                    return matches!(
                        def_op(ir, *arg),
                        Some(Op::Binary {
                            op: BinOp::Sub,
                            lhs,
                            rhs,
                            ..
                        }) if is_param(ir, *lhs, 0) && const_i32_val(ir, *rhs) == Some(1)
                    );
                }
            }
        }
    }
    false
}

/// Follows trivial `Goto` blocks and returns the constant string returned by `b`, if any.
/// Follows trivial `Goto` blocks from `b` (entered from `from`) and returns the constant
/// string returned, resolving a phi of a shared return block through the edge taken.
fn block_returns_string(
    program: &Program<'_>,
    ir: &MethodIr,
    from: BlockId,
    mut b: BlockId,
) -> Option<String> {
    let mut prev = Some(from);
    let mut visited = BTreeSet::new();
    while visited.insert(b) && visited.len() <= 8 {
        let blk = ir.block(b)?;
        match blk.term {
            Terminator::Goto(target) => {
                prev = Some(b);
                b = target;
            }
            Terminator::Return(Some(v)) => {
                return const_string_val(program, ir, through_phi(ir, b, prev, v)?);
            }
            _ => return None,
        }
    }
    None
}

/// Recognises `<Enum>$EnumUnboxingLocalUtility.{name,toString,stringValueOf}(int)String`:
/// switches or if-chains on `p0` over `1..=n` returning distinct non-empty string constants,
/// with default/0 either throwing (`null_returns_string = false`) or returning `"null"` (`true`).
fn ir_is_name_or_to_string(program: &Program<'_>, ir: &MethodIr) -> Option<(Vec<String>, bool)> {
    // `key -> (dispatch block, case block)`.
    let mut key_to_block: BTreeMap<i32, (BlockId, BlockId)> = BTreeMap::new();
    let default_block: BlockId;
    let default_from: BlockId;

    let entry = ir.block(ir.entry)?;
    match entry.term {
        Terminator::Switch {
            key,
            table,
            default,
        } => {
            if !is_param(ir, key, 0) {
                return None;
            }
            let sw = ir.switch_table(table)?;
            // Bound the table before allocating anything for it (hostile 65,535-case tables).
            if sw.cases.len() > 257 {
                return None;
            }
            for c in &sw.cases {
                if key_to_block.insert(c.key, (ir.entry, c.target)).is_some() {
                    return None;
                }
            }
            default_block = default;
            default_from = ir.entry;
        }
        Terminator::If { .. } => {
            // Walk an if-chain comparing `p0` with distinct integer constants.
            let mut cur = ir.entry;
            let mut prev = ir.entry;
            let mut visited = BTreeSet::new();
            loop {
                if !visited.insert(cur) || visited.len() > 64 {
                    return None;
                }
                let blk = ir.block(cur)?;
                let Terminator::If {
                    cond,
                    lhs,
                    rhs,
                    then_,
                    else_,
                } = blk.term
                else {
                    default_block = cur;
                    default_from = prev;
                    break;
                };
                let key = if is_param(ir, lhs, 0) {
                    rhs.map_or(Some(0), |r| const_i32_val(ir, r))?
                } else if rhs.is_some_and(|r| is_param(ir, r, 0)) {
                    const_i32_val(ir, lhs)?
                } else {
                    return None;
                };
                let (hit, next) = match cond {
                    Cond::Eq => (then_, else_),
                    Cond::Ne => (else_, then_),
                    _ => return None,
                };
                // A repeated key would make the later arm dead; refuse such shapes.
                if key_to_block.insert(key, (cur, hit)).is_some() {
                    return None;
                }
                prev = cur;
                cur = next;
            }
        }
        _ => return None,
    }

    // Check default / 0 behavior: either throws, or returns `"null"`.
    let default_string = block_returns_string(program, ir, default_from, default_block);
    let null_returns_string = if block_always_throws(program, ir, default_block) {
        false
    } else if default_string.as_deref() == Some("null") {
        true
    } else {
        return None;
    };

    // Optional explicit `0 -> "null"` or `0 -> throw`.
    if let Some((from0, b0)) = key_to_block.remove(&0) {
        let ok = if null_returns_string {
            block_returns_string(program, ir, from0, b0).as_deref() == Some("null")
        } else {
            block_always_throws(program, ir, b0)
        };
        if !ok {
            return None;
        }
    }

    let n = key_to_block.len();
    if n == 0 || n > 256 {
        return None;
    }
    let mut names = Vec::with_capacity(n);
    let mut seen = BTreeSet::new();
    for k in 1..=i32::try_from(n).ok()? {
        let (from, target) = *key_to_block.get(&k)?;
        let s = block_returns_string(program, ir, from, target)?;
        if s.is_empty() || !seen.insert(s.clone()) {
            return None;
        }
        names.push(s);
    }
    Some((names, null_returns_string))
}

/// Recognises `<Enum>$EnumUnboxingLocalUtility.valueOf(String)I`:
/// checks `p0 == null` -> throws, then compares `p0` via `String.equals` against distinct string
/// constants returning `1..=n`, else throws.
fn ir_is_value_of(program: &Program<'_>, ir: &MethodIr) -> Option<Vec<String>> {
    let mut cur = ir.entry;
    let mut visited = BTreeSet::new();
    let mut by_val: BTreeMap<i32, String> = BTreeMap::new();

    // Optional initial null check on p0.
    if let Some((null_b, nn_b)) = split_zero_test(ir, cur, 0) {
        if block_always_throws(program, ir, null_b) {
            cur = nn_b;
        }
    }

    let s = program.symbols();
    loop {
        if !visited.insert(cur) || visited.len() > 260 {
            return None;
        }
        let blk = ir.block(cur)?;
        match blk.term {
            Terminator::Throw(_) => {
                // No match: `Enum.valueOf` throws `IllegalArgumentException` (a `null` name
                // throws `NullPointerException`); any other exception is no `valueOf`.
                if !block_throws_one_of(
                    program,
                    ir,
                    cur,
                    &[
                        "Ljava/lang/IllegalArgumentException;",
                        "Ljava/lang/NullPointerException;",
                    ],
                ) {
                    return None;
                }
                break;
            }
            Terminator::If {
                cond,
                lhs,
                rhs,
                then_,
                else_,
            } => {
                let rhs_zero = rhs.is_none_or(|r| const_i32_val(ir, r) == Some(0));
                if !rhs_zero {
                    return None;
                }
                let Some(Op::Invoke {
                    target: InvokeTarget::Method(m),
                    args,
                    ..
                }) = def_op(ir, lhs)
                else {
                    return None;
                };
                let msym = s.get_method(*m)?;
                if s.type_desc(msym.class) != "Ljava/lang/String;"
                    || s.get_string(msym.name) != Some("equals")
                {
                    return None;
                }
                let [a0, a1] = ir.operands_of(*args) else {
                    return None;
                };
                let name = if is_param(ir, *a0, 0) {
                    const_string_val(program, ir, *a1)?
                } else if is_param(ir, *a1, 0) {
                    const_string_val(program, ir, *a0)?
                } else {
                    return None;
                };
                let (hit_b, next_b) = match cond {
                    Cond::Ne => (then_, else_),
                    Cond::Eq => (else_, then_),
                    _ => return None,
                };
                let k = block_returns_i32(ir, cur, hit_b)?;
                if k <= 0 || by_val.insert(k, name).is_some() {
                    return None;
                }
                cur = next_b;
            }
            _ => return None,
        }
    }

    let n = by_val.len();
    if n == 0 || n > 256 {
        return None;
    }
    let mut names = Vec::with_capacity(n);
    let mut seen = BTreeSet::new();
    for k in 1..=i32::try_from(n).ok()? {
        let nm = by_val.remove(&k)?;
        if nm.is_empty() || !seen.insert(nm.clone()) {
            return None;
        }
        names.push(nm);
    }
    Some(names)
}

// ---------------------------------------------------------------------------
// Union-Find & Intra-Method Flow Analysis
// ---------------------------------------------------------------------------

struct UnionFind {
    parent: Vec<usize>,
}

impl UnionFind {
    fn new(n: usize) -> Self {
        Self {
            parent: (0..n).collect(),
        }
    }

    fn find(&mut self, mut x: usize) -> usize {
        while let Some(&p) = self.parent.get(x) {
            if p == x {
                break;
            }
            if let Some(&gp) = self.parent.get(p) {
                if let Some(slot) = self.parent.get_mut(x) {
                    *slot = gp;
                }
                x = gp;
            } else {
                break;
            }
        }
        x
    }

    fn union(&mut self, a: usize, b: usize) {
        let ra = self.find(a);
        let rb = self.find(b);
        if ra != rb {
            if let Some(slot) = self.parent.get_mut(ra) {
                *slot = rb;
            }
        }
    }
}

#[derive(Default)]
struct ComponentAnalysis {
    locals: BTreeSet<LocalId>,
    targets: BTreeMap<EnumKey, EnumTarget>,
    has_arithmetic: bool,
    crosses_signature: bool,
    out_of_range: bool,
    switch_out_of_range: bool,
    /// A `switch` on the component falls through between cases or `break`s out of a case
    /// from a nested position: no Kotlin `when` expresses it.
    switch_falls_through: bool,
    nullable: bool,
    needs_name_sym: bool,
    needs_ordinal_sym: bool,
}

fn as_static_method(e: &Expr) -> Option<MethodId> {
    match &e.kind {
        ExprKind::Call {
            recv: None,
            target: InvokeTarget::Method(m),
            kind: InvokeKind::Static,
            ..
        } => Some(*m),
        _ => None,
    }
}

fn local_id_of(e: &Expr) -> Option<LocalId> {
    match e.kind {
        ExprKind::Local(id) => Some(id),
        _ => None,
    }
}

fn is_int_local(m: &MethodAst, id: LocalId) -> bool {
    m.body.local(id).is_some_and(|d| d.ty == JType::INT)
}

/// Phase 1: Discover union-find edges and utility seeds across `m.body.stmts`.
fn collect_flow_seeds(
    m: &MethodAst,
    idx: &mut UnboxingIndex<'_, '_>,
    uf: &mut UnionFind,
    seeds: &mut BTreeMap<LocalId, Vec<EnumTarget>>,
    fuel: &mut Fuel,
) {
    let _ = walk::for_each_stmt(&m.body.stmts, &mut |st| {
        if fuel.consume(1).is_err() {
            return;
        }
        match st {
            Stmt::Declare {
                local,
                init: Some(init_e),
            } if is_int_local(m, *local) => {
                link_expr_to_local(m, *local, init_e, idx, uf, seeds, fuel, 0);
            }
            Stmt::Expr(e) => {
                if let ExprKind::Assign {
                    target,
                    op: None,
                    value,
                } = &e.kind
                {
                    if let Some(lid) = local_id_of(target) {
                        if is_int_local(m, lid) {
                            link_expr_to_local(m, lid, value, idx, uf, seeds, fuel, 0);
                        }
                    }
                }
            }
            _ => {}
        }
    });

    let _ = walk::for_each_expr(&m.body.stmts, &mut |e| {
        if fuel.consume(1).is_err() {
            return;
        }
        match &e.kind {
            ExprKind::Binary {
                op: JBinOp::Eq | JBinOp::Ne,
                l,
                r,
            } => {
                if let (Some(a), Some(b)) = (local_id_of(l), local_id_of(r)) {
                    if is_int_local(m, a) && is_int_local(m, b) {
                        uf.union(a.index(), b.index());
                    }
                }
            }
            ExprKind::Call {
                recv: None,
                target: InvokeTarget::Method(callee),
                kind: InvokeKind::Static,
                args,
                ..
            } => {
                if let Some(uk) = idx.classify_method(*callee, fuel) {
                    match &uk {
                        UtilityKind::NameOrToString { target, .. } => {
                            if let Some(a0) = args.first().and_then(local_id_of) {
                                if is_int_local(m, a0) {
                                    seeds.entry(a0).or_default().push(target.clone());
                                }
                            }
                        }
                        UtilityKind::Equals { .. } | UtilityKind::CompareTo => {
                            if let (Some(a0), Some(a1)) = (
                                args.first().and_then(local_id_of),
                                args.get(1).and_then(local_id_of),
                            ) {
                                if is_int_local(m, a0) && is_int_local(m, a1) {
                                    uf.union(a0.index(), a1.index());
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    });
}

#[allow(
    clippy::too_many_arguments,
    reason = "threaded flow-seed state, plus the recursion bound"
)]
fn link_expr_to_local(
    m: &MethodAst,
    dst: LocalId,
    src: &Expr,
    idx: &mut UnboxingIndex<'_, '_>,
    uf: &mut UnionFind,
    seeds: &mut BTreeMap<LocalId, Vec<EnumTarget>>,
    fuel: &mut Fuel,
    depth: usize,
) {
    // A missed link only leaves a local out of a component, which then sees the use and
    // refuses (or never seeds); stopping is safe.
    if depth >= MAX_DEPTH || fuel.consume(1).is_err() {
        return;
    }
    match &src.kind {
        ExprKind::Local(b) if is_int_local(m, *b) => {
            uf.union(dst.index(), b.index());
        }
        ExprKind::Call {
            recv: None,
            target: InvokeTarget::Method(callee),
            kind: InvokeKind::Static,
            ..
        } => {
            if let Some(UtilityKind::ValueOf { target }) = idx.classify_method(*callee, fuel) {
                seeds.entry(dst).or_default().push(target);
            }
        }
        ExprKind::Cond { t, e, .. } => {
            link_expr_to_local(m, dst, t, idx, uf, seeds, fuel, depth + 1);
            link_expr_to_local(m, dst, e, idx, uf, seeds, fuel, depth + 1);
        }
        ExprKind::IfExpr { then, else_, .. } => {
            if let Some(v) = &then.value {
                link_expr_to_local(m, dst, v, idx, uf, seeds, fuel, depth + 1);
            }
            if let Some(v) = &else_.value {
                link_expr_to_local(m, dst, v, idx, uf, seeds, fuel, depth + 1);
            }
        }
        _ => {}
    }
}

/// Phase 2: Validate EVERY definition and use of every local belonging to a seeded component.
fn validate_components(
    m: &MethodAst,
    idx: &mut UnboxingIndex<'_, '_>,
    local_to_comp: &BTreeMap<LocalId, usize>,
    comps: &mut BTreeMap<usize, ComponentAnalysis>,
    fuel: &mut Fuel,
) {
    // Parameters and captures immediately cross a signature boundary.
    for (&lid, &root) in local_to_comp {
        if let Some(decl) = m.body.local(lid) {
            if !matches!(decl.role, LocalRole::Var) {
                if let Some(ca) = comps.get_mut(&root) {
                    ca.crosses_signature = true;
                }
            }
        }
    }

    validate_stmts(&m.body.stmts, idx, local_to_comp, comps, fuel, 0);
}

fn validate_stmts(
    stmts: &[Stmt],
    idx: &mut UnboxingIndex<'_, '_>,
    local_to_comp: &BTreeMap<LocalId, usize>,
    comps: &mut BTreeMap<usize, ComponentAnalysis>,
    fuel: &mut Fuel,
    depth: usize,
) {
    if depth >= MAX_DEPTH || fuel.is_exhausted() {
        poison_all(comps);
        return;
    }
    for st in stmts {
        if fuel.consume(1).is_err() {
            poison_all(comps);
            return;
        }
        match st {
            Stmt::Declare {
                local,
                init: Some(init_e),
            } => {
                if let Some(&root) = local_to_comp.get(local) {
                    validate_assigned_rhs(init_e, root, idx, local_to_comp, comps, fuel, depth + 1);
                } else {
                    validate_expr(init_e, idx, local_to_comp, comps, fuel, depth + 1);
                }
            }
            Stmt::Expr(e) | Stmt::Throw(e) | Stmt::Monitor { obj: e, .. } => {
                validate_expr(e, idx, local_to_comp, comps, fuel, depth + 1);
            }
            Stmt::Return(Some(e)) => {
                // Any component local flowing into a method return crosses the signature!
                mark_crossing_if_component_expr(e, local_to_comp, comps);
                validate_expr(e, idx, local_to_comp, comps, fuel, depth + 1);
            }
            Stmt::Switch { subject, cases } => {
                if let Some(lid) = local_id_of(subject) {
                    if let Some(&root) = local_to_comp.get(&lid) {
                        let max_n = comps
                            .get(&root)
                            .and_then(|c| c.targets.values().next())
                            .map_or(0, EnumTarget::len);
                        if !switch_maps_to_when(cases) {
                            if let Some(ca) = comps.get_mut(&root) {
                                ca.switch_falls_through = true;
                            }
                        }
                        for case in cases {
                            for lbl in &case.labels {
                                match lbl {
                                    CaseLabel::Lit(Literal::Int(k)) => {
                                        if *k == 0 {
                                            if let Some(ca) = comps.get_mut(&root) {
                                                ca.nullable = true;
                                            }
                                        } else if *k < 0
                                            || usize::try_from(*k).ok().is_none_or(|u| u > max_n)
                                        {
                                            if let Some(ca) = comps.get_mut(&root) {
                                                ca.switch_out_of_range = true;
                                            }
                                        }
                                    }
                                    _ => {
                                        if let Some(ca) = comps.get_mut(&root) {
                                            ca.switch_out_of_range = true;
                                        }
                                    }
                                }
                            }
                            validate_stmts(&case.body, idx, local_to_comp, comps, fuel, depth + 1);
                        }
                        continue;
                    }
                }
                validate_expr(subject, idx, local_to_comp, comps, fuel, depth + 1);
                for case in cases {
                    validate_stmts(&case.body, idx, local_to_comp, comps, fuel, depth + 1);
                }
            }
            Stmt::If { cond, then, else_ } => {
                validate_expr(cond, idx, local_to_comp, comps, fuel, depth + 1);
                validate_stmts(then, idx, local_to_comp, comps, fuel, depth + 1);
                validate_stmts(else_, idx, local_to_comp, comps, fuel, depth + 1);
            }
            Stmt::While { cond, body, .. } | Stmt::DoWhile { body, cond, .. } => {
                validate_expr(cond, idx, local_to_comp, comps, fuel, depth + 1);
                validate_stmts(body, idx, local_to_comp, comps, fuel, depth + 1);
            }
            Stmt::For {
                init,
                cond,
                update,
                body,
                ..
            } => {
                validate_stmts(init, idx, local_to_comp, comps, fuel, depth + 1);
                if let Some(c) = cond {
                    validate_expr(c, idx, local_to_comp, comps, fuel, depth + 1);
                }
                for u in update {
                    validate_expr(u, idx, local_to_comp, comps, fuel, depth + 1);
                }
                validate_stmts(body, idx, local_to_comp, comps, fuel, depth + 1);
            }
            Stmt::ForEach { iter, body, .. } => {
                validate_expr(iter, idx, local_to_comp, comps, fuel, depth + 1);
                validate_stmts(body, idx, local_to_comp, comps, fuel, depth + 1);
            }
            Stmt::ForIn { range, body, .. } => {
                validate_expr(range, idx, local_to_comp, comps, fuel, depth + 1);
                validate_stmts(body, idx, local_to_comp, comps, fuel, depth + 1);
            }
            Stmt::Try {
                resources,
                body,
                catches,
                finally,
            } => {
                for r in resources {
                    if let Some(init) = &r.init {
                        validate_expr(init, idx, local_to_comp, comps, fuel, depth + 1);
                    }
                }
                validate_stmts(body, idx, local_to_comp, comps, fuel, depth + 1);
                for c in catches {
                    validate_stmts(&c.body, idx, local_to_comp, comps, fuel, depth + 1);
                }
                if let Some(f) = finally {
                    validate_stmts(f, idx, local_to_comp, comps, fuel, depth + 1);
                }
            }
            Stmt::Synchronized { lock, body } => {
                validate_expr(lock, idx, local_to_comp, comps, fuel, depth + 1);
                validate_stmts(body, idx, local_to_comp, comps, fuel, depth + 1);
            }
            Stmt::Assert { cond, message } => {
                validate_expr(cond, idx, local_to_comp, comps, fuel, depth + 1);
                if let Some(msg) = message {
                    validate_expr(msg, idx, local_to_comp, comps, fuel, depth + 1);
                }
            }
            Stmt::CtorCall { outer, args, .. } => {
                if let Some(o) = outer {
                    validate_expr(o, idx, local_to_comp, comps, fuel, depth + 1);
                }
                for a in args {
                    mark_crossing_if_component_expr(a, local_to_comp, comps);
                    validate_expr(a, idx, local_to_comp, comps, fuel, depth + 1);
                }
            }
            Stmt::Labeled { stmt, .. } => {
                validate_stmts(
                    std::slice::from_ref(&**stmt),
                    idx,
                    local_to_comp,
                    comps,
                    fuel,
                    depth + 1,
                );
            }
            Stmt::Nested(body) => {
                validate_stmts(body, idx, local_to_comp, comps, fuel, depth + 1);
            }
            Stmt::ComposeKey { keys, body } => {
                for k in keys {
                    mark_crossing_if_component_expr(k, local_to_comp, comps);
                    validate_expr(k, idx, local_to_comp, comps, fuel, depth + 1);
                }
                validate_stmts(body, idx, local_to_comp, comps, fuel, depth + 1);
            }
            Stmt::Declare { init: None, .. }
            | Stmt::Return(None)
            | Stmt::LocalClass(_)
            | Stmt::Break(_)
            | Stmt::Continue(_)
            | Stmt::Comment(_) => {}
        }
    }
}

fn validate_kblock(
    block: &KBlock,
    idx: &mut UnboxingIndex<'_, '_>,
    local_to_comp: &BTreeMap<LocalId, usize>,
    comps: &mut BTreeMap<usize, ComponentAnalysis>,
    fuel: &mut Fuel,
    depth: usize,
) {
    if depth >= MAX_DEPTH || fuel.is_exhausted() {
        poison_all(comps);
        return;
    }
    validate_stmts(&block.stmts, idx, local_to_comp, comps, fuel, depth + 1);
    if let Some(v) = &block.value {
        validate_expr(v, idx, local_to_comp, comps, fuel, depth + 1);
    }
}

/// Validates an RHS expression being assigned to a local in component `root`.
fn validate_assigned_rhs(
    rhs: &Expr,
    root: usize,
    idx: &mut UnboxingIndex<'_, '_>,
    local_to_comp: &BTreeMap<LocalId, usize>,
    comps: &mut BTreeMap<usize, ComponentAnalysis>,
    fuel: &mut Fuel,
    depth: usize,
) {
    if depth >= MAX_DEPTH || fuel.is_exhausted() {
        poison_all(comps);
        return;
    }
    let max_n = comps
        .get(&root)
        .and_then(|c| c.targets.values().next())
        .map_or(0, EnumTarget::len);
    match &rhs.kind {
        ExprKind::Lit(Literal::Int(k)) => {
            if *k == 0 {
                if let Some(ca) = comps.get_mut(&root) {
                    ca.nullable = true;
                }
            } else if *k < 0 || usize::try_from(*k).ok().is_none_or(|u| u > max_n) {
                if let Some(ca) = comps.get_mut(&root) {
                    ca.out_of_range = true;
                }
            }
        }
        ExprKind::Local(other) => {
            if local_to_comp.get(other) != Some(&root) {
                if let Some(ca) = comps.get_mut(&root) {
                    ca.crosses_signature = true;
                }
            }
        }
        ExprKind::Call {
            recv: None,
            target: InvokeTarget::Method(callee),
            kind: InvokeKind::Static,
            args,
            ..
        } => {
            if let Some(UtilityKind::ValueOf { .. }) = idx.classify_method(*callee, fuel) {
                for a in args {
                    validate_expr(a, idx, local_to_comp, comps, fuel, depth + 1);
                }
            } else {
                if let Some(ca) = comps.get_mut(&root) {
                    ca.crosses_signature = true;
                }
                validate_expr(rhs, idx, local_to_comp, comps, fuel, depth + 1);
            }
        }
        ExprKind::Cond { c, t, e } => {
            validate_expr(c, idx, local_to_comp, comps, fuel, depth + 1);
            validate_assigned_rhs(t, root, idx, local_to_comp, comps, fuel, depth + 1);
            validate_assigned_rhs(e, root, idx, local_to_comp, comps, fuel, depth + 1);
        }
        ExprKind::IfExpr { cond, then, else_ } => {
            validate_expr(cond, idx, local_to_comp, comps, fuel, depth + 1);
            validate_stmts(&then.stmts, idx, local_to_comp, comps, fuel, depth + 1);
            validate_stmts(&else_.stmts, idx, local_to_comp, comps, fuel, depth + 1);
            if let Some(v) = &then.value {
                validate_assigned_rhs(v, root, idx, local_to_comp, comps, fuel, depth + 1);
            }
            if let Some(v) = &else_.value {
                validate_assigned_rhs(v, root, idx, local_to_comp, comps, fuel, depth + 1);
            }
        }
        ExprKind::Binary { .. } | ExprKind::Unary { .. } | ExprKind::Cast { .. } => {
            if let Some(ca) = comps.get_mut(&root) {
                ca.has_arithmetic = true;
            }
            validate_expr(rhs, idx, local_to_comp, comps, fuel, depth + 1);
        }
        _ => {
            if let Some(ca) = comps.get_mut(&root) {
                ca.crosses_signature = true;
            }
            validate_expr(rhs, idx, local_to_comp, comps, fuel, depth + 1);
        }
    }
}

/// Refuses every component: validation stopped early (depth bound or exhausted fuel), so an
/// unvalidated use may exist.
fn poison_all(comps: &mut BTreeMap<usize, ComponentAnalysis>) {
    for ca in comps.values_mut() {
        ca.crosses_signature = true;
    }
}

/// Whether a `switch` maps onto a Kotlin `when` exactly: every case but the last ends in a
/// jump (no fallthrough), and no case `break`s out of the switch from a nested position
/// (only a trailing `break;` is dropped by the rewrite).
fn switch_maps_to_when(cases: &[dexrs_ast::Case]) -> bool {
    let n = cases.len();
    for (i, c) in cases.iter().enumerate() {
        let body = match c.body.last() {
            Some(Stmt::Break(None)) => c.body.get(..c.body.len() - 1).unwrap_or(&[]),
            Some(Stmt::Return(_) | Stmt::Throw(_) | Stmt::Continue(_) | Stmt::Break(Some(_))) => {
                &c.body[..]
            }
            _ if i + 1 == n => &c.body[..],
            _ => return false,
        };
        if has_switch_break(body, 0) {
            return false;
        }
    }
    true
}

/// Whether `stmts` holds an unlabeled `break` that would leave the enclosing `switch` (not one
/// owned by a nested loop or switch). Conservatively `true` past the depth bound.
fn has_switch_break(stmts: &[Stmt], depth: usize) -> bool {
    if depth >= MAX_DEPTH {
        return true;
    }
    stmts.iter().any(|st| match st {
        Stmt::Break(None) => true,
        Stmt::If { then, else_, .. } => {
            has_switch_break(then, depth + 1) || has_switch_break(else_, depth + 1)
        }
        Stmt::Try {
            body,
            catches,
            finally,
            ..
        } => {
            has_switch_break(body, depth + 1)
                || catches.iter().any(|c| has_switch_break(&c.body, depth + 1))
                || finally
                    .as_ref()
                    .is_some_and(|f| has_switch_break(f, depth + 1))
        }
        Stmt::Labeled { stmt, .. } => has_switch_break(std::slice::from_ref(&**stmt), depth + 1),
        Stmt::Nested(b) | Stmt::Synchronized { body: b, .. } | Stmt::ComposeKey { body: b, .. } => {
            has_switch_break(b, depth + 1)
        }
        // Loops and nested switches own their unlabeled breaks.
        _ => false,
    })
}

fn mark_crossing_if_component_expr(
    e: &Expr,
    local_to_comp: &BTreeMap<LocalId, usize>,
    comps: &mut BTreeMap<usize, ComponentAnalysis>,
) {
    if let Some(lid) = local_id_of(e) {
        if let Some(&root) = local_to_comp.get(&lid) {
            if let Some(ca) = comps.get_mut(&root) {
                ca.crosses_signature = true;
            }
        }
    }
}

fn validate_expr(
    e: &Expr,
    idx: &mut UnboxingIndex<'_, '_>,
    local_to_comp: &BTreeMap<LocalId, usize>,
    comps: &mut BTreeMap<usize, ComponentAnalysis>,
    fuel: &mut Fuel,
    depth: usize,
) {
    if depth >= MAX_DEPTH || fuel.is_exhausted() || fuel.consume(1).is_err() {
        poison_all(comps);
        return;
    }
    match &e.kind {
        // Whitelist: every sanctioned use of a component local (assignment to it, `==`/`!=`,
        // a utility argument, a `switch`/`when` subject) is consumed by its own arm without
        // visiting the local; any other position that reaches it here (string templates,
        // arrays, ranges, conditionals, lambda results, ...) keeps the flow as `int`.
        ExprKind::Local(lid) => {
            if let Some(&root) = local_to_comp.get(lid) {
                if let Some(ca) = comps.get_mut(&root) {
                    ca.crosses_signature = true;
                }
            }
        }
        ExprKind::Assign { target, op, value } => {
            if let Some(lid) = local_id_of(target) {
                if let Some(&root) = local_to_comp.get(&lid) {
                    if op.is_some() {
                        if let Some(ca) = comps.get_mut(&root) {
                            ca.has_arithmetic = true;
                        }
                        validate_expr(value, idx, local_to_comp, comps, fuel, depth + 1);
                    } else {
                        validate_assigned_rhs(
                            value,
                            root,
                            idx,
                            local_to_comp,
                            comps,
                            fuel,
                            depth + 1,
                        );
                    }
                    return;
                }
            }
            // Assigning a component local to a field, property, array, or other variable crosses signature!
            mark_crossing_if_component_expr(value, local_to_comp, comps);
            validate_expr(target, idx, local_to_comp, comps, fuel, depth + 1);
            validate_expr(value, idx, local_to_comp, comps, fuel, depth + 1);
        }
        ExprKind::Binary { op, l, r } => {
            let lhs_comp = local_id_of(l).and_then(|id| local_to_comp.get(&id).copied());
            let rhs_comp = local_id_of(r).and_then(|id| local_to_comp.get(&id).copied());
            match op {
                JBinOp::Eq | JBinOp::Ne => {
                    if let Some(root) = lhs_comp {
                        validate_compared_operand(r, root, local_to_comp, comps);
                        if rhs_comp.is_none() {
                            validate_expr(r, idx, local_to_comp, comps, fuel, depth + 1);
                        }
                        return;
                    }
                    if let Some(root) = rhs_comp {
                        validate_compared_operand(l, root, local_to_comp, comps);
                        validate_expr(l, idx, local_to_comp, comps, fuel, depth + 1);
                        return;
                    }
                }
                _ => {
                    // Any arithmetic / bitwise / shift / ordering operator on a component local is REFUSED!
                    for root in [lhs_comp, rhs_comp].into_iter().flatten() {
                        if let Some(ca) = comps.get_mut(&root) {
                            ca.has_arithmetic = true;
                        }
                    }
                }
            }
            validate_expr(l, idx, local_to_comp, comps, fuel, depth + 1);
            validate_expr(r, idx, local_to_comp, comps, fuel, depth + 1);
        }
        ExprKind::Unary { e: inner, .. } | ExprKind::Cast { e: inner, .. } => {
            if let Some(root) = local_id_of(inner).and_then(|l| local_to_comp.get(&l).copied()) {
                if let Some(ca) = comps.get_mut(&root) {
                    ca.has_arithmetic = true;
                }
            }
            validate_expr(inner, idx, local_to_comp, comps, fuel, depth + 1);
        }
        ExprKind::Call {
            recv: None,
            target: InvokeTarget::Method(callee),
            kind: InvokeKind::Static,
            args,
            ..
        } => {
            if let Some(uk) = idx.classify_method(*callee, fuel) {
                let comp_of =
                    |a: &Expr| local_id_of(a).and_then(|l| local_to_comp.get(&l).copied());
                match uk {
                    UtilityKind::ZeroCheck => {
                        if let Some(root) = args.first().and_then(comp_of) {
                            if let Some(ca) = comps.get_mut(&root) {
                                ca.nullable = true;
                                // `c!!` drops `zeroCheck(c, message)`'s message argument:
                                // exact only when that argument is a plain literal.
                                if args.get(1).is_some_and(|m| {
                                    !matches!(
                                        m.kind,
                                        ExprKind::Lit(Literal::Str(_) | Literal::Null)
                                    )
                                }) {
                                    ca.crosses_signature = true;
                                }
                            }
                        }
                    }
                    UtilityKind::Ordinal => {
                        if let Some(a0) = args.first().and_then(local_id_of) {
                            if let Some(&root) = local_to_comp.get(&a0) {
                                if let Some(ca) = comps.get_mut(&root) {
                                    ca.needs_ordinal_sym = true;
                                }
                            }
                        }
                    }
                    UtilityKind::BoxedOrdinalOrNull => {
                        if let Some(a0) = args.first().and_then(local_id_of) {
                            if let Some(&root) = local_to_comp.get(&a0) {
                                if let Some(ca) = comps.get_mut(&root) {
                                    ca.nullable = true;
                                    ca.needs_ordinal_sym = true;
                                }
                            }
                        }
                    }
                    UtilityKind::NameOrToString {
                        null_returns_string,
                        is_to_string,
                        ..
                    } => {
                        if let Some(a0) = args.first().and_then(local_id_of) {
                            if let Some(&root) = local_to_comp.get(&a0) {
                                if let Some(ca) = comps.get_mut(&root) {
                                    if null_returns_string {
                                        ca.nullable = true;
                                    } else if !is_to_string {
                                        ca.needs_name_sym = true;
                                    }
                                }
                            }
                        }
                    }
                    UtilityKind::CompareTo => {
                        // `Enum.compareTo` takes a non-null enum: `compareTo(c, 0)` (`null`)
                        // has no Kotlin form.
                        if let (Some(a0), Some(a1)) = (args.first(), args.get(1)) {
                            let zero = |e: &Expr| matches!(e.kind, ExprKind::Lit(Literal::Int(0)));
                            if let Some(root) = comp_of(a0).or_else(|| comp_of(a1)) {
                                if zero(a0) || zero(a1) {
                                    if let Some(ca) = comps.get_mut(&root) {
                                        ca.out_of_range = true;
                                    }
                                }
                            }
                            if let Some(root) = comp_of(a0) {
                                validate_compared_operand(a1, root, local_to_comp, comps);
                            } else if let Some(root) = comp_of(a1) {
                                validate_compared_operand(a0, root, local_to_comp, comps);
                            }
                        }
                    }
                    UtilityKind::Equals { .. } => {
                        if let (Some(a0), Some(a1)) = (args.first(), args.get(1)) {
                            if let Some(root) =
                                local_id_of(a0).and_then(|l| local_to_comp.get(&l).copied())
                            {
                                validate_compared_operand(a1, root, local_to_comp, comps);
                            } else if let Some(root) =
                                local_id_of(a1).and_then(|l| local_to_comp.get(&l).copied())
                            {
                                validate_compared_operand(a0, root, local_to_comp, comps);
                            }
                        }
                    }
                    UtilityKind::ValueOf { .. } => {}
                }
                // Arguments other than a direct component local (the `valueOf` name, a
                // `zeroCheck` message, a compared expression) are ordinary uses.
                for a in args {
                    if comp_of(a).is_none() {
                        validate_expr(a, idx, local_to_comp, comps, fuel, depth + 1);
                    }
                }
                return;
            }
            // Non-utility call: passing any component local crosses a signature!
            for a in args {
                mark_crossing_if_component_expr(a, local_to_comp, comps);
                validate_expr(a, idx, local_to_comp, comps, fuel, depth + 1);
            }
        }
        ExprKind::Call { recv, args, .. }
        | ExprKind::ExternCall { recv, args, .. }
        | ExprKind::SynthCall { recv, args, .. } => {
            if let Some(r) = recv {
                mark_crossing_if_component_expr(r, local_to_comp, comps);
                validate_expr(r, idx, local_to_comp, comps, fuel, depth + 1);
            }
            for a in args {
                mark_crossing_if_component_expr(a, local_to_comp, comps);
                validate_expr(a, idx, local_to_comp, comps, fuel, depth + 1);
            }
        }
        ExprKind::KCall(kc) => {
            if let Some(r) = &kc.recv {
                mark_crossing_if_component_expr(r, local_to_comp, comps);
                validate_expr(r, idx, local_to_comp, comps, fuel, depth + 1);
            }
            for a in &kc.args {
                mark_crossing_if_component_expr(&a.value, local_to_comp, comps);
                validate_expr(&a.value, idx, local_to_comp, comps, fuel, depth + 1);
            }
        }
        ExprKind::New { outer, args, .. } => {
            if let Some(o) = outer {
                validate_expr(o, idx, local_to_comp, comps, fuel, depth + 1);
            }
            for a in args {
                mark_crossing_if_component_expr(a, local_to_comp, comps);
                validate_expr(a, idx, local_to_comp, comps, fuel, depth + 1);
            }
        }
        ExprKind::ArrayIndex { arr, idx: index } => {
            mark_crossing_if_component_expr(index, local_to_comp, comps);
            validate_expr(arr, idx, local_to_comp, comps, fuel, depth + 1);
            validate_expr(index, idx, local_to_comp, comps, fuel, depth + 1);
        }
        ExprKind::When(w) => {
            if let Some(sub) = &w.subject {
                if let Some(lid) = local_id_of(&sub.e) {
                    if let Some(&root) = local_to_comp.get(&lid) {
                        let max_n = comps
                            .get(&root)
                            .and_then(|c| c.targets.values().next())
                            .map_or(0, EnumTarget::len);
                        for arm in &w.arms {
                            for cond in &arm.conds {
                                match cond {
                                    WhenCond::Value(v) => {
                                        if let ExprKind::Lit(Literal::Int(k)) = v.kind {
                                            if k == 0 {
                                                if let Some(ca) = comps.get_mut(&root) {
                                                    ca.nullable = true;
                                                }
                                            } else if k < 0
                                                || usize::try_from(k).ok().is_none_or(|u| u > max_n)
                                            {
                                                if let Some(ca) = comps.get_mut(&root) {
                                                    ca.switch_out_of_range = true;
                                                }
                                            }
                                        } else if let Some(ca) = comps.get_mut(&root) {
                                            ca.switch_out_of_range = true;
                                        }
                                    }
                                    WhenCond::Null => {
                                        if let Some(ca) = comps.get_mut(&root) {
                                            ca.nullable = true;
                                        }
                                    }
                                    _ => {
                                        if let Some(ca) = comps.get_mut(&root) {
                                            ca.switch_out_of_range = true;
                                        }
                                    }
                                }
                            }
                            validate_kblock(&arm.body, idx, local_to_comp, comps, fuel, depth + 1);
                        }
                        if let Some(el) = &w.else_ {
                            validate_kblock(el, idx, local_to_comp, comps, fuel, depth + 1);
                        }
                        return;
                    }
                }
                validate_expr(&sub.e, idx, local_to_comp, comps, fuel, depth + 1);
            }
            for arm in &w.arms {
                for cond in &arm.conds {
                    if let WhenCond::Value(v) | WhenCond::In { range: v, .. } = cond {
                        validate_expr(v, idx, local_to_comp, comps, fuel, depth + 1);
                    }
                }
                validate_kblock(&arm.body, idx, local_to_comp, comps, fuel, depth + 1);
            }
            if let Some(el) = &w.else_ {
                validate_kblock(el, idx, local_to_comp, comps, fuel, depth + 1);
            }
        }
        ExprKind::IfExpr { cond, then, else_ } => {
            validate_expr(cond, idx, local_to_comp, comps, fuel, depth + 1);
            validate_kblock(then, idx, local_to_comp, comps, fuel, depth + 1);
            validate_kblock(else_, idx, local_to_comp, comps, fuel, depth + 1);
        }
        ExprKind::TryExpr {
            body,
            catches,
            finally,
        } => {
            validate_kblock(body, idx, local_to_comp, comps, fuel, depth + 1);
            for c in catches {
                validate_kblock(&c.body, idx, local_to_comp, comps, fuel, depth + 1);
            }
            if let Some(f) = finally {
                validate_stmts(f, idx, local_to_comp, comps, fuel, depth + 1);
            }
        }
        ExprKind::Run(b) => validate_kblock(b, idx, local_to_comp, comps, fuel, depth + 1),
        ExprKind::Remember { keys, calc } => {
            for k in keys {
                mark_crossing_if_component_expr(k, local_to_comp, comps);
                validate_expr(k, idx, local_to_comp, comps, fuel, depth + 1);
            }
            validate_kblock(calc, idx, local_to_comp, comps, fuel, depth + 1);
        }
        ExprKind::Lambda { body, .. } => match body {
            LambdaBody::Expr(inner) => {
                validate_expr(inner, idx, local_to_comp, comps, fuel, depth + 1);
            }
            LambdaBody::Block(stmts) => {
                validate_stmts(stmts, idx, local_to_comp, comps, fuel, depth + 1);
            }
        },
        ExprKind::KLambda(kl) => {
            validate_kblock(&kl.body, idx, local_to_comp, comps, fuel, depth + 1);
        }
        ExprKind::Elvis { value, default } => {
            validate_expr(value, idx, local_to_comp, comps, fuel, depth + 1);
            match &**default {
                ElvisDefault::Expr(d) | ElvisDefault::Throw(d) | ElvisDefault::Return(Some(d)) => {
                    validate_expr(d, idx, local_to_comp, comps, fuel, depth + 1);
                }
                _ => {}
            }
        }
        _ => {
            e.for_each_child(|child| {
                validate_expr(child, idx, local_to_comp, comps, fuel, depth + 1);
            });
        }
    }
}

fn validate_compared_operand(
    other: &Expr,
    root: usize,
    local_to_comp: &BTreeMap<LocalId, usize>,
    comps: &mut BTreeMap<usize, ComponentAnalysis>,
) {
    let max_n = comps
        .get(&root)
        .and_then(|c| c.targets.values().next())
        .map_or(0, EnumTarget::len);
    match &other.kind {
        ExprKind::Lit(Literal::Int(k)) => {
            if *k == 0 {
                if let Some(ca) = comps.get_mut(&root) {
                    ca.nullable = true;
                }
            } else if *k < 0 || usize::try_from(*k).ok().is_none_or(|u| u > max_n) {
                if let Some(ca) = comps.get_mut(&root) {
                    ca.out_of_range = true;
                }
            }
        }
        ExprKind::Local(l) => {
            if local_to_comp.get(l) != Some(&root) {
                if let Some(ca) = comps.get_mut(&root) {
                    ca.crosses_signature = true;
                }
            }
        }
        _ => {
            if let Some(ca) = comps.get_mut(&root) {
                ca.crosses_signature = true;
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Phase 3: Rewriting Approved Components
// ---------------------------------------------------------------------------

struct ApprovedEnum {
    info: EnumInfo,
    nullable: bool,
    enum_name_method: Option<MethodId>,
    enum_ordinal_method: Option<MethodId>,
}

fn lookup_enum_member(
    program: &Program<'_>,
    enum_ty: TypeId,
    name: &str,
    desc: &str,
) -> Option<MethodId> {
    let s = program.symbols();
    let proto = s.lookup_proto_desc(desc)?;
    if let Some(m) = s.lookup_method(enum_ty, name, proto) {
        return Some(m);
    }
    let java_enum = s.lookup_type("Ljava/lang/Enum;")?;
    s.lookup_method(java_enum, name, proto)
}

fn enum_const_expr(info: &EnumInfo, k: i32, prov: Option<Provenance>) -> Option<Expr> {
    if k == 0 {
        return Some(Expr::new(ExprKind::Lit(Literal::Null), JType::Null, prov));
    }
    let ord = usize::try_from(k).ok()?.checked_sub(1)?;
    let (_, fid) = info.constants.get(ord)?;
    Some(Expr::new(
        ExprKind::Field {
            obj: None,
            field: *fid,
        },
        JType::class(info.ty),
        prov,
    ))
}

#[allow(
    clippy::too_many_arguments,
    reason = "threaded AST rewriting state for approved unboxed enum components"
)]
fn rewrite_unboxed_expr(
    e: &mut Expr,
    expected_root: Option<usize>,
    program: &Program<'_>,
    idx: &mut UnboxingIndex<'_, '_>,
    local_to_comp: &BTreeMap<LocalId, usize>,
    approved: &BTreeMap<usize, ApprovedEnum>,
    fuel: &mut Fuel,
    depth: usize,
) -> bool {
    if depth >= MAX_DEPTH || fuel.is_exhausted() || fuel.consume(1).is_err() {
        return false;
    }
    let mut changed = false;

    // If an expected enum root is given and `e` is a literal int in `0..=n`, rewrite to null / E.CONST.
    if let Some(root) = expected_root {
        if let Some(ae) = approved.get(&root) {
            if let ExprKind::Lit(Literal::Int(k)) = e.kind {
                if let Some(new_e) = enum_const_expr(&ae.info, k, e.prov) {
                    *e = new_e;
                    return true;
                }
            }
            if let ExprKind::Local(lid) = e.kind {
                if local_to_comp.get(&lid) == Some(&root) {
                    e.ty = JType::class(ae.info.ty);
                    return true;
                }
            }
        }
    }

    match &mut e.kind {
        ExprKind::Local(lid) => {
            if let Some(&root) = local_to_comp.get(lid) {
                if let Some(ae) = approved.get(&root) {
                    let target_ty = JType::class(ae.info.ty);
                    if e.ty != target_ty {
                        e.ty = target_ty;
                        return true;
                    }
                }
            }
            false
        }
        ExprKind::Assign {
            target,
            op: None,
            value,
        } => {
            let root = local_id_of(target)
                .and_then(|l| local_to_comp.get(&l).copied())
                .filter(|r| approved.contains_key(r));
            changed |= rewrite_unboxed_expr(
                target,
                root,
                program,
                idx,
                local_to_comp,
                approved,
                fuel,
                depth + 1,
            );
            changed |= rewrite_unboxed_expr(
                value,
                root,
                program,
                idx,
                local_to_comp,
                approved,
                fuel,
                depth + 1,
            );
            if let Some(r) = root {
                if let Some(ae) = approved.get(&r) {
                    e.ty = JType::class(ae.info.ty);
                }
            }
            changed
        }
        ExprKind::Binary {
            op: JBinOp::Eq | JBinOp::Ne,
            l,
            r,
        } => {
            let lhs_root = local_id_of(l)
                .and_then(|id| local_to_comp.get(&id).copied())
                .filter(|rt| approved.contains_key(rt));
            let rhs_root = local_id_of(r)
                .and_then(|id| local_to_comp.get(&id).copied())
                .filter(|rt| approved.contains_key(rt));
            let root = lhs_root.or(rhs_root);
            changed |= rewrite_unboxed_expr(
                l,
                root,
                program,
                idx,
                local_to_comp,
                approved,
                fuel,
                depth + 1,
            );
            changed |= rewrite_unboxed_expr(
                r,
                root,
                program,
                idx,
                local_to_comp,
                approved,
                fuel,
                depth + 1,
            );
            changed
        }
        ExprKind::Cond { c, t, e: else_e } => {
            changed |= rewrite_unboxed_expr(
                c,
                None,
                program,
                idx,
                local_to_comp,
                approved,
                fuel,
                depth + 1,
            );
            changed |= rewrite_unboxed_expr(
                t,
                expected_root,
                program,
                idx,
                local_to_comp,
                approved,
                fuel,
                depth + 1,
            );
            changed |= rewrite_unboxed_expr(
                else_e,
                expected_root,
                program,
                idx,
                local_to_comp,
                approved,
                fuel,
                depth + 1,
            );
            if let Some(r) = expected_root {
                if let Some(ae) = approved.get(&r) {
                    e.ty = JType::class(ae.info.ty);
                }
            }
            changed
        }
        ExprKind::IfExpr { cond, then, else_ } => {
            changed |= rewrite_unboxed_expr(
                cond,
                None,
                program,
                idx,
                local_to_comp,
                approved,
                fuel,
                depth + 1,
            );
            changed |= rewrite_unboxed_kblock(
                then,
                expected_root,
                program,
                idx,
                local_to_comp,
                approved,
                fuel,
                depth + 1,
            );
            changed |= rewrite_unboxed_kblock(
                else_,
                expected_root,
                program,
                idx,
                local_to_comp,
                approved,
                fuel,
                depth + 1,
            );
            if let Some(r) = expected_root {
                if let Some(ae) = approved.get(&r) {
                    e.ty = JType::class(ae.info.ty);
                }
            }
            changed
        }
        ExprKind::Call {
            recv: None,
            target: InvokeTarget::Method(callee),
            kind: InvokeKind::Static,
            args,
            ..
        } => {
            let callee = *callee;
            let prov = e.prov;
            // Nested argument expressions first (the `valueOf` name, a compared expression):
            // the utility rewrite below consumes only direct locals and literals.
            for a in args.iter_mut() {
                if !matches!(a.kind, ExprKind::Local(_)) {
                    changed |= rewrite_unboxed_expr(
                        a,
                        None,
                        program,
                        idx,
                        local_to_comp,
                        approved,
                        fuel,
                        depth + 1,
                    );
                }
            }
            if let Some(uk) = idx.classify_method(callee, fuel) {
                if let Some(rewritten) = rewrite_utility_call(
                    &uk,
                    args,
                    expected_root,
                    prov,
                    program,
                    local_to_comp,
                    approved,
                ) {
                    *e = rewritten;
                    return true;
                }
            }
            for a in args
                .iter_mut()
                .filter(|a| matches!(a.kind, ExprKind::Local(_)))
            {
                changed |= rewrite_unboxed_expr(
                    a,
                    None,
                    program,
                    idx,
                    local_to_comp,
                    approved,
                    fuel,
                    depth + 1,
                );
            }
            changed
        }
        ExprKind::When(w) => {
            let subj_root = w
                .subject
                .as_ref()
                .and_then(|s| local_id_of(&s.e))
                .and_then(|l| local_to_comp.get(&l).copied())
                .filter(|r| approved.contains_key(r));
            if let Some(root) = subj_root {
                if let Some(ae) = approved.get(&root) {
                    if let Some(sub) = &mut w.subject {
                        sub.e.ty = JType::class(ae.info.ty);
                    }
                    let mut covered_ordinals: BTreeSet<usize> = BTreeSet::new();
                    let mut covered_null = false;
                    for arm in &mut w.arms {
                        for cond in &mut arm.conds {
                            if let WhenCond::Value(v) = cond {
                                if let ExprKind::Lit(Literal::Int(k)) = v.kind {
                                    if k == 0 {
                                        *cond = WhenCond::Null;
                                        covered_null = true;
                                    } else if let Some(ce) = enum_const_expr(&ae.info, k, v.prov) {
                                        if let Ok(ord) = usize::try_from(k - 1) {
                                            covered_ordinals.insert(ord);
                                        }
                                        *v = ce;
                                    }
                                }
                            } else if matches!(cond, WhenCond::Null) {
                                covered_null = true;
                            }
                        }
                        let _ = rewrite_unboxed_kblock(
                            &mut arm.body,
                            None,
                            program,
                            idx,
                            local_to_comp,
                            approved,
                            fuel,
                            depth + 1,
                        );
                    }
                    if let Some(el) = &mut w.else_ {
                        let _ = rewrite_unboxed_kblock(
                            el,
                            None,
                            program,
                            idx,
                            local_to_comp,
                            approved,
                            fuel,
                            depth + 1,
                        );
                    } else if covered_ordinals.len() < ae.info.constants.len()
                        || (ae.nullable && !covered_null)
                    {
                        w.else_ = Some(KBlock::stmts(Vec::new()));
                    }
                    w.origin = WhenOrigin::EnumOrdinal;
                    return true;
                }
            }
            if let Some(sub) = &mut w.subject {
                changed |= rewrite_unboxed_expr(
                    &mut sub.e,
                    None,
                    program,
                    idx,
                    local_to_comp,
                    approved,
                    fuel,
                    depth + 1,
                );
            }
            for arm in &mut w.arms {
                for cond in &mut arm.conds {
                    if let WhenCond::Value(v) | WhenCond::In { range: v, .. } = cond {
                        changed |= rewrite_unboxed_expr(
                            v,
                            None,
                            program,
                            idx,
                            local_to_comp,
                            approved,
                            fuel,
                            depth + 1,
                        );
                    }
                }
                changed |= rewrite_unboxed_kblock(
                    &mut arm.body,
                    None,
                    program,
                    idx,
                    local_to_comp,
                    approved,
                    fuel,
                    depth + 1,
                );
            }
            if let Some(el) = &mut w.else_ {
                changed |= rewrite_unboxed_kblock(
                    el,
                    None,
                    program,
                    idx,
                    local_to_comp,
                    approved,
                    fuel,
                    depth + 1,
                );
            }
            changed
        }
        ExprKind::TryExpr {
            body,
            catches,
            finally,
        } => {
            changed |= rewrite_unboxed_kblock(
                body,
                expected_root,
                program,
                idx,
                local_to_comp,
                approved,
                fuel,
                depth + 1,
            );
            for c in catches {
                changed |= rewrite_unboxed_kblock(
                    &mut c.body,
                    expected_root,
                    program,
                    idx,
                    local_to_comp,
                    approved,
                    fuel,
                    depth + 1,
                );
            }
            if let Some(f) = finally {
                changed |= rewrite_unboxed_stmts(
                    f,
                    program,
                    idx,
                    local_to_comp,
                    approved,
                    fuel,
                    depth + 1,
                );
            }
            changed
        }
        ExprKind::Run(b) => rewrite_unboxed_kblock(
            b,
            expected_root,
            program,
            idx,
            local_to_comp,
            approved,
            fuel,
            depth + 1,
        ),
        ExprKind::Remember { keys, calc } => {
            for k in keys {
                changed |= rewrite_unboxed_expr(
                    k,
                    None,
                    program,
                    idx,
                    local_to_comp,
                    approved,
                    fuel,
                    depth + 1,
                );
            }
            changed |= rewrite_unboxed_kblock(
                calc,
                None,
                program,
                idx,
                local_to_comp,
                approved,
                fuel,
                depth + 1,
            );
            changed
        }
        ExprKind::Lambda { body, .. } => match body {
            LambdaBody::Expr(inner) => rewrite_unboxed_expr(
                inner,
                None,
                program,
                idx,
                local_to_comp,
                approved,
                fuel,
                depth + 1,
            ),
            LambdaBody::Block(stmts) => rewrite_unboxed_stmts(
                stmts,
                program,
                idx,
                local_to_comp,
                approved,
                fuel,
                depth + 1,
            ),
        },
        ExprKind::KLambda(kl) => rewrite_unboxed_kblock(
            &mut kl.body,
            None,
            program,
            idx,
            local_to_comp,
            approved,
            fuel,
            depth + 1,
        ),
        ExprKind::Elvis { value, default } => {
            changed |= rewrite_unboxed_expr(
                value,
                None,
                program,
                idx,
                local_to_comp,
                approved,
                fuel,
                depth + 1,
            );
            match &mut **default {
                ElvisDefault::Expr(d) | ElvisDefault::Throw(d) | ElvisDefault::Return(Some(d)) => {
                    changed |= rewrite_unboxed_expr(
                        d,
                        None,
                        program,
                        idx,
                        local_to_comp,
                        approved,
                        fuel,
                        depth + 1,
                    );
                }
                _ => {}
            }
            changed
        }
        _ => {
            e.for_each_child_mut(|child| {
                changed |= rewrite_unboxed_expr(
                    child,
                    None,
                    program,
                    idx,
                    local_to_comp,
                    approved,
                    fuel,
                    depth + 1,
                );
            });
            changed
        }
    }
}

fn rewrite_utility_call(
    uk: &UtilityKind,
    args: &[Expr],
    expected_root: Option<usize>,
    prov: Option<Provenance>,
    program: &Program<'_>,
    local_to_comp: &BTreeMap<LocalId, usize>,
    approved: &BTreeMap<usize, ApprovedEnum>,
) -> Option<Expr> {
    let s = program.symbols();
    let str_ty = s
        .lookup_type("Ljava/lang/String;")
        .map_or(JType::Null, JType::class);

    match uk {
        UtilityKind::ZeroCheck => {
            let a0 = args.first()?;
            let lid = local_id_of(a0)?;
            let root = local_to_comp.get(&lid)?;
            let ae = approved.get(root)?;
            let mut recv = a0.clone();
            recv.ty = JType::class(ae.info.ty);
            Some(Expr::new(
                ExprKind::NotNull(Box::new(recv)),
                JType::class(ae.info.ty),
                prov,
            ))
        }
        UtilityKind::Ordinal => {
            let a0 = args.first()?;
            let lid = local_id_of(a0)?;
            let root = local_to_comp.get(&lid)?;
            let ae = approved.get(root)?;
            let ord_m = ae.enum_ordinal_method?;
            let mut recv = a0.clone();
            recv.ty = JType::class(ae.info.ty);
            let recv = if ae.nullable {
                Expr::new(
                    ExprKind::NotNull(Box::new(recv)),
                    JType::class(ae.info.ty),
                    prov,
                )
            } else {
                recv
            };
            Some(Expr::new(
                ExprKind::Call {
                    recv: Some(Box::new(recv)),
                    target: InvokeTarget::Method(ord_m),
                    kind: InvokeKind::Virtual,
                    type_args: Vec::new(),
                    args: Vec::new(),
                },
                JType::INT,
                prov,
            ))
        }
        UtilityKind::BoxedOrdinalOrNull => {
            let a0 = args.first()?;
            let lid = local_id_of(a0)?;
            let root = local_to_comp.get(&lid)?;
            let ae = approved.get(root)?;
            let ord_m = ae.enum_ordinal_method?;
            let mut recv = a0.clone();
            recv.ty = JType::class(ae.info.ty);
            let integer_ty = s
                .lookup_type("Ljava/lang/Integer;")
                .map_or(JType::INT, JType::class);
            let call = Expr::new(
                ExprKind::Call {
                    recv: None,
                    target: InvokeTarget::Method(ord_m),
                    kind: InvokeKind::Virtual,
                    type_args: Vec::new(),
                    args: Vec::new(),
                },
                JType::INT,
                prov,
            );
            Some(Expr::new(
                ExprKind::SafeCall {
                    recv: Box::new(recv),
                    call: Box::new(call),
                },
                integer_ty,
                prov,
            ))
        }
        UtilityKind::CompareTo => {
            let (a0, a1) = (args.first()?, args.get(1)?);
            let root = local_id_of(a0)
                .and_then(|l| local_to_comp.get(&l).copied())
                .or_else(|| local_id_of(a1).and_then(|l| local_to_comp.get(&l).copied()))?;
            let ae = approved.get(&root)?;
            let e0 = operand_as_enum(a0, ae, prov)?;
            let e1 = operand_as_enum(a1, ae, prov)?;
            let e0 = if ae.nullable && matches!(e0.kind, ExprKind::Local(_)) {
                Expr::new(
                    ExprKind::NotNull(Box::new(e0)),
                    JType::class(ae.info.ty),
                    prov,
                )
            } else {
                e0
            };
            let e1 = if ae.nullable && matches!(e1.kind, ExprKind::Local(_)) {
                Expr::new(
                    ExprKind::NotNull(Box::new(e1)),
                    JType::class(ae.info.ty),
                    prov,
                )
            } else {
                e1
            };
            Some(Expr::new(
                ExprKind::ExternCall {
                    class: ae.info.ty,
                    recv: Some(Box::new(e0)),
                    kind: InvokeKind::Virtual,
                    name: "compareTo".into(),
                    descriptor: "(Ljava/lang/Enum;)I".into(),
                    type_args: Vec::new(),
                    args: vec![e1],
                },
                JType::INT,
                prov,
            ))
        }
        UtilityKind::Equals { throws_on_zero_lhs } => {
            let (a0, a1) = (args.first()?, args.get(1)?);
            let root = local_id_of(a0)
                .and_then(|l| local_to_comp.get(&l).copied())
                .or_else(|| local_id_of(a1).and_then(|l| local_to_comp.get(&l).copied()))?;
            let ae = approved.get(&root)?;
            let mut e0 = operand_as_enum(a0, ae, prov)?;
            let e1 = operand_as_enum(a1, ae, prov)?;
            if *throws_on_zero_lhs && ae.nullable {
                e0 = Expr::new(
                    ExprKind::NotNull(Box::new(e0)),
                    JType::class(ae.info.ty),
                    prov,
                );
            }
            Some(Expr::new(
                ExprKind::Binary {
                    op: JBinOp::Eq,
                    l: Box::new(e0),
                    r: Box::new(e1),
                },
                JType::BOOLEAN,
                prov,
            ))
        }
        UtilityKind::NameOrToString {
            null_returns_string,
            is_to_string,
            ..
        } => {
            let a0 = args.first()?;
            let lid = local_id_of(a0)?;
            let root = local_to_comp.get(&lid)?;
            let ae = approved.get(root)?;
            let mut recv = a0.clone();
            recv.ty = JType::class(ae.info.ty);
            if *null_returns_string {
                let to_str = Expr::new(
                    ExprKind::ExternCall {
                        class: ae.info.ty,
                        recv: Some(Box::new(recv.clone())),
                        kind: InvokeKind::Virtual,
                        name: "toString".into(),
                        descriptor: "()Ljava/lang/String;".into(),
                        type_args: Vec::new(),
                        args: Vec::new(),
                    },
                    str_ty.clone(),
                    prov,
                );
                if ae.nullable {
                    let cond = Expr::new(
                        ExprKind::Binary {
                            op: JBinOp::Eq,
                            l: Box::new(recv),
                            r: Box::new(Expr::new(ExprKind::Lit(Literal::Null), JType::Null, prov)),
                        },
                        JType::BOOLEAN,
                        prov,
                    );
                    let null_str = Expr::new(
                        ExprKind::Lit(Literal::Str(JString::from("null"))),
                        str_ty.clone(),
                        prov,
                    );
                    Some(Expr::new(
                        ExprKind::Cond {
                            c: Box::new(cond),
                            t: Box::new(null_str),
                            e: Box::new(to_str),
                        },
                        str_ty,
                        prov,
                    ))
                } else {
                    Some(to_str)
                }
            } else if *is_to_string {
                let recv = if ae.nullable {
                    Expr::new(
                        ExprKind::NotNull(Box::new(recv)),
                        JType::class(ae.info.ty),
                        prov,
                    )
                } else {
                    recv
                };
                Some(Expr::new(
                    ExprKind::ExternCall {
                        class: ae.info.ty,
                        recv: Some(Box::new(recv)),
                        kind: InvokeKind::Virtual,
                        name: "toString".into(),
                        descriptor: "()Ljava/lang/String;".into(),
                        type_args: Vec::new(),
                        args: Vec::new(),
                    },
                    str_ty,
                    prov,
                ))
            } else {
                let name_m = ae.enum_name_method?;
                let recv = if ae.nullable {
                    Expr::new(
                        ExprKind::NotNull(Box::new(recv)),
                        JType::class(ae.info.ty),
                        prov,
                    )
                } else {
                    recv
                };
                Some(Expr::new(
                    ExprKind::Call {
                        recv: Some(Box::new(recv)),
                        target: InvokeTarget::Method(name_m),
                        kind: InvokeKind::Virtual,
                        type_args: Vec::new(),
                        args: Vec::new(),
                    },
                    str_ty,
                    prov,
                ))
            }
        }
        UtilityKind::ValueOf { .. } => {
            let root = expected_root?;
            let ae = approved.get(&root)?;
            let arg0 = args.first()?.clone();
            let edesc = s.type_desc(ae.info.ty);
            Some(Expr::new(
                ExprKind::ExternCall {
                    class: ae.info.ty,
                    recv: None,
                    kind: InvokeKind::Static,
                    name: "valueOf".into(),
                    descriptor: format!("(Ljava/lang/String;){edesc}").into(),
                    type_args: Vec::new(),
                    args: vec![arg0],
                },
                JType::class(ae.info.ty),
                prov,
            ))
        }
    }
}

fn operand_as_enum(e: &Expr, ae: &ApprovedEnum, prov: Option<Provenance>) -> Option<Expr> {
    match &e.kind {
        ExprKind::Lit(Literal::Int(k)) => enum_const_expr(&ae.info, *k, prov),
        ExprKind::Local(_) => {
            let mut copy = e.clone();
            copy.ty = JType::class(ae.info.ty);
            Some(copy)
        }
        _ => None,
    }
}

#[allow(
    clippy::too_many_arguments,
    reason = "threaded AST rewriting state for approved unboxed enum components"
)]
fn rewrite_unboxed_kblock(
    block: &mut KBlock,
    expected_root: Option<usize>,
    program: &Program<'_>,
    idx: &mut UnboxingIndex<'_, '_>,
    local_to_comp: &BTreeMap<LocalId, usize>,
    approved: &BTreeMap<usize, ApprovedEnum>,
    fuel: &mut Fuel,
    depth: usize,
) -> bool {
    if depth >= MAX_DEPTH || fuel.is_exhausted() {
        return false;
    }
    let mut changed = rewrite_unboxed_stmts(
        &mut block.stmts,
        program,
        idx,
        local_to_comp,
        approved,
        fuel,
        depth + 1,
    );
    if let Some(v) = &mut block.value {
        changed |= rewrite_unboxed_expr(
            v,
            expected_root,
            program,
            idx,
            local_to_comp,
            approved,
            fuel,
            depth + 1,
        );
    }
    changed
}

fn rewrite_unboxed_stmts(
    stmts: &mut [Stmt],
    program: &Program<'_>,
    idx: &mut UnboxingIndex<'_, '_>,
    local_to_comp: &BTreeMap<LocalId, usize>,
    approved: &BTreeMap<usize, ApprovedEnum>,
    fuel: &mut Fuel,
    depth: usize,
) -> bool {
    if depth >= MAX_DEPTH || fuel.is_exhausted() {
        return false;
    }
    let mut changed = false;
    for st in stmts {
        if fuel.consume(1).is_err() {
            return changed;
        }
        match st {
            Stmt::Declare { local, init } => {
                let root = local_to_comp
                    .get(local)
                    .copied()
                    .filter(|r| approved.contains_key(r));
                if let Some(init_e) = init {
                    changed |= rewrite_unboxed_expr(
                        init_e,
                        root,
                        program,
                        idx,
                        local_to_comp,
                        approved,
                        fuel,
                        depth + 1,
                    );
                }
            }
            Stmt::Switch { subject, cases } => {
                let root = local_id_of(subject)
                    .and_then(|l| local_to_comp.get(&l).copied())
                    .filter(|r| approved.contains_key(r));
                if let Some(root) = root {
                    if let Some(ae) = approved.get(&root) {
                        let mut arms = Vec::new();
                        let mut else_ = None;
                        let mut covered_ordinals: BTreeSet<usize> = BTreeSet::new();
                        let mut covered_null = false;
                        let mut subj = subject.clone();
                        subj.ty = JType::class(ae.info.ty);
                        let prov = subj.prov;
                        for case in cases.iter_mut() {
                            rewrite_unboxed_stmts(
                                &mut case.body,
                                program,
                                idx,
                                local_to_comp,
                                approved,
                                fuel,
                                depth + 1,
                            );
                            // Strip trailing unlabeled `break;` from switch case bodies for `when`.
                            if matches!(case.body.last(), Some(Stmt::Break(None))) {
                                case.body.pop();
                            }
                            let mut conds = Vec::new();
                            let is_default = case.is_default;
                            for lbl in &case.labels {
                                match lbl {
                                    CaseLabel::Lit(Literal::Int(0)) => {
                                        conds.push(WhenCond::Null);
                                        covered_null = true;
                                    }
                                    CaseLabel::Lit(Literal::Int(k)) => {
                                        if let Some(ce) = enum_const_expr(&ae.info, *k, prov) {
                                            if let Ok(ord) = usize::try_from(*k - 1) {
                                                covered_ordinals.insert(ord);
                                            }
                                            conds.push(WhenCond::Value(ce));
                                        }
                                    }
                                    _ => {}
                                }
                            }
                            let body = KBlock::stmts(std::mem::take(&mut case.body));
                            if is_default && conds.is_empty() {
                                else_ = Some(body);
                            } else if is_default {
                                arms.push(WhenArm {
                                    conds,
                                    body: body.clone(),
                                });
                                else_ = Some(body);
                            } else if !conds.is_empty() {
                                arms.push(WhenArm { conds, body });
                            }
                        }
                        if else_.is_none()
                            && (covered_ordinals.len() < ae.info.constants.len()
                                || (ae.nullable && !covered_null))
                        {
                            else_ = Some(KBlock::stmts(Vec::new()));
                        }
                        *st = Stmt::Expr(Expr::new(
                            ExprKind::When(Box::new(WhenExpr {
                                subject: Some(WhenSubject {
                                    e: subj,
                                    binding: None,
                                }),
                                arms,
                                else_,
                                origin: WhenOrigin::EnumOrdinal,
                                exhaustive: None,
                            })),
                            JType::VOID,
                            prov,
                        ));
                        changed = true;
                        continue;
                    }
                }
                changed |= rewrite_unboxed_expr(
                    subject,
                    None,
                    program,
                    idx,
                    local_to_comp,
                    approved,
                    fuel,
                    depth + 1,
                );
                for case in cases {
                    changed |= rewrite_unboxed_stmts(
                        &mut case.body,
                        program,
                        idx,
                        local_to_comp,
                        approved,
                        fuel,
                        depth + 1,
                    );
                }
            }
            Stmt::Expr(e)
            | Stmt::Throw(e)
            | Stmt::Monitor { obj: e, .. }
            | Stmt::Return(Some(e)) => {
                changed |= rewrite_unboxed_expr(
                    e,
                    None,
                    program,
                    idx,
                    local_to_comp,
                    approved,
                    fuel,
                    depth + 1,
                );
            }
            Stmt::If { cond, then, else_ } => {
                changed |= rewrite_unboxed_expr(
                    cond,
                    None,
                    program,
                    idx,
                    local_to_comp,
                    approved,
                    fuel,
                    depth + 1,
                );
                changed |= rewrite_unboxed_stmts(
                    then,
                    program,
                    idx,
                    local_to_comp,
                    approved,
                    fuel,
                    depth + 1,
                );
                changed |= rewrite_unboxed_stmts(
                    else_,
                    program,
                    idx,
                    local_to_comp,
                    approved,
                    fuel,
                    depth + 1,
                );
            }
            Stmt::While { cond, body, .. } | Stmt::DoWhile { body, cond, .. } => {
                changed |= rewrite_unboxed_expr(
                    cond,
                    None,
                    program,
                    idx,
                    local_to_comp,
                    approved,
                    fuel,
                    depth + 1,
                );
                changed |= rewrite_unboxed_stmts(
                    body,
                    program,
                    idx,
                    local_to_comp,
                    approved,
                    fuel,
                    depth + 1,
                );
            }
            Stmt::For {
                init,
                cond,
                update,
                body,
                ..
            } => {
                changed |= rewrite_unboxed_stmts(
                    init,
                    program,
                    idx,
                    local_to_comp,
                    approved,
                    fuel,
                    depth + 1,
                );
                if let Some(c) = cond {
                    changed |= rewrite_unboxed_expr(
                        c,
                        None,
                        program,
                        idx,
                        local_to_comp,
                        approved,
                        fuel,
                        depth + 1,
                    );
                }
                for u in update {
                    changed |= rewrite_unboxed_expr(
                        u,
                        None,
                        program,
                        idx,
                        local_to_comp,
                        approved,
                        fuel,
                        depth + 1,
                    );
                }
                changed |= rewrite_unboxed_stmts(
                    body,
                    program,
                    idx,
                    local_to_comp,
                    approved,
                    fuel,
                    depth + 1,
                );
            }
            Stmt::ForEach { iter, body, .. } => {
                changed |= rewrite_unboxed_expr(
                    iter,
                    None,
                    program,
                    idx,
                    local_to_comp,
                    approved,
                    fuel,
                    depth + 1,
                );
                changed |= rewrite_unboxed_stmts(
                    body,
                    program,
                    idx,
                    local_to_comp,
                    approved,
                    fuel,
                    depth + 1,
                );
            }
            Stmt::ForIn { range, body, .. } => {
                changed |= rewrite_unboxed_expr(
                    range,
                    None,
                    program,
                    idx,
                    local_to_comp,
                    approved,
                    fuel,
                    depth + 1,
                );
                changed |= rewrite_unboxed_stmts(
                    body,
                    program,
                    idx,
                    local_to_comp,
                    approved,
                    fuel,
                    depth + 1,
                );
            }
            Stmt::Try {
                resources,
                body,
                catches,
                finally,
            } => {
                for r in resources {
                    if let Some(init) = &mut r.init {
                        changed |= rewrite_unboxed_expr(
                            init,
                            None,
                            program,
                            idx,
                            local_to_comp,
                            approved,
                            fuel,
                            depth + 1,
                        );
                    }
                }
                changed |= rewrite_unboxed_stmts(
                    body,
                    program,
                    idx,
                    local_to_comp,
                    approved,
                    fuel,
                    depth + 1,
                );
                for c in catches {
                    changed |= rewrite_unboxed_stmts(
                        &mut c.body,
                        program,
                        idx,
                        local_to_comp,
                        approved,
                        fuel,
                        depth + 1,
                    );
                }
                if let Some(f) = finally {
                    changed |= rewrite_unboxed_stmts(
                        f,
                        program,
                        idx,
                        local_to_comp,
                        approved,
                        fuel,
                        depth + 1,
                    );
                }
            }
            Stmt::Synchronized { lock, body } => {
                changed |= rewrite_unboxed_expr(
                    lock,
                    None,
                    program,
                    idx,
                    local_to_comp,
                    approved,
                    fuel,
                    depth + 1,
                );
                changed |= rewrite_unboxed_stmts(
                    body,
                    program,
                    idx,
                    local_to_comp,
                    approved,
                    fuel,
                    depth + 1,
                );
            }
            Stmt::Assert { cond, message } => {
                changed |= rewrite_unboxed_expr(
                    cond,
                    None,
                    program,
                    idx,
                    local_to_comp,
                    approved,
                    fuel,
                    depth + 1,
                );
                if let Some(msg) = message {
                    changed |= rewrite_unboxed_expr(
                        msg,
                        None,
                        program,
                        idx,
                        local_to_comp,
                        approved,
                        fuel,
                        depth + 1,
                    );
                }
            }
            Stmt::CtorCall { outer, args, .. } => {
                if let Some(o) = outer {
                    changed |= rewrite_unboxed_expr(
                        o,
                        None,
                        program,
                        idx,
                        local_to_comp,
                        approved,
                        fuel,
                        depth + 1,
                    );
                }
                for a in args {
                    changed |= rewrite_unboxed_expr(
                        a,
                        None,
                        program,
                        idx,
                        local_to_comp,
                        approved,
                        fuel,
                        depth + 1,
                    );
                }
            }
            Stmt::Labeled { stmt, .. } => {
                changed |= rewrite_unboxed_stmts(
                    std::slice::from_mut(&mut **stmt),
                    program,
                    idx,
                    local_to_comp,
                    approved,
                    fuel,
                    depth + 1,
                );
            }
            Stmt::Nested(body) => {
                changed |= rewrite_unboxed_stmts(
                    body,
                    program,
                    idx,
                    local_to_comp,
                    approved,
                    fuel,
                    depth + 1,
                );
            }
            Stmt::ComposeKey { keys, body } => {
                for k in keys {
                    changed |= rewrite_unboxed_expr(
                        k,
                        None,
                        program,
                        idx,
                        local_to_comp,
                        approved,
                        fuel,
                        depth + 1,
                    );
                }
                changed |= rewrite_unboxed_stmts(
                    body,
                    program,
                    idx,
                    local_to_comp,
                    approved,
                    fuel,
                    depth + 1,
                );
            }
            Stmt::Return(None)
            | Stmt::LocalClass(_)
            | Stmt::Break(_)
            | Stmt::Continue(_)
            | Stmt::Comment(_) => {}
        }
    }
    changed
}

/// Formats the constant-name comment emitted for a refused cross-signature or removed-enum flow
/// (`docs/KOTLIN.md` §4.15: "kept `int`, printed with the constant names as a comment").
fn format_enum_comment(program: &Program<'_>, target: &EnumTarget) -> Box<str> {
    let label = match target {
        EnumTarget::Resolved(info) => {
            let desc = program.symbols().type_desc(info.ty);
            desc.strip_prefix('L')
                .and_then(|s| s.strip_suffix(';'))
                .and_then(|s| s.rsplit('/').next())
                .unwrap_or("enum")
                .to_owned()
        }
        EnumTarget::Unresolved { .. } => "enum".to_owned(),
    };
    let mut out = format!("unboxed {label}: 0=null");
    for (i, name) in target.names().into_iter().enumerate() {
        let _ = write!(out, ", {}={name}", i + 1);
    }
    out.into_boxed_str()
}

fn clear_refusals(log: &mut Vec<(&'static str, KLog)>) {
    log.retain(|(p, k)| !(*p == PASS_NAME && matches!(k, KLog::Refused(_))));
}

fn process_method(m: &mut MethodAst, idx: &mut UnboxingIndex<'_, '_>, fuel: &mut Fuel) -> bool {
    if m.hidden.is_some() || m.tier >= Tier::Listing || m.has_no_body() {
        return false;
    }
    clear_refusals(&mut m.kotlin_log);

    // Quick scan: skip methods that contain no static call to an unboxing utility at all.
    let mut has_util_call = false;
    let _ = walk::for_each_expr(&m.body.stmts, &mut |e| {
        if has_util_call || fuel.consume(1).is_err() {
            return;
        }
        if let Some(callee) = as_static_method(e) {
            if idx.classify_method(callee, fuel).is_some() {
                has_util_call = true;
            }
        }
    });
    if !has_util_call || fuel.is_exhausted() {
        return false;
    }
    // Every recursive walk below stays far inside `MAX_DEPTH` (a few levels of recursion per
    // AST level) only for bodies of bounded nesting; deeper bodies are left alone.
    if walk::nesting(&m.body.stmts, MAX_BODY_NESTING) > MAX_BODY_NESTING {
        m.kotlin_log
            .push((PASS_NAME, KLog::Refused("body too deep".into())));
        return false;
    }

    let n_locals = m.body.locals.len();
    let mut uf = UnionFind::new(n_locals);
    let mut seeds: BTreeMap<LocalId, Vec<EnumTarget>> = BTreeMap::new();
    collect_flow_seeds(m, idx, &mut uf, &mut seeds, fuel);
    if seeds.is_empty() || fuel.is_exhausted() {
        return false;
    }

    // Group all int locals into components that received at least one enum seed.
    let mut seeded_roots: BTreeMap<usize, ComponentAnalysis> = BTreeMap::new();
    for (&lid, targets) in &seeds {
        let root = uf.find(lid.index());
        let entry = seeded_roots.entry(root).or_default();
        for t in targets {
            entry.targets.insert(t.key(), t.clone());
        }
    }
    let mut local_to_comp: BTreeMap<LocalId, usize> = BTreeMap::new();
    for i in 0..n_locals {
        if let Some(lid) = LocalId::from_index(i) {
            if is_int_local(m, lid) {
                let root = uf.find(i);
                if let Some(ca) = seeded_roots.get_mut(&root) {
                    ca.locals.insert(lid);
                    local_to_comp.insert(lid, root);
                }
            }
        }
    }

    validate_components(m, idx, &local_to_comp, &mut seeded_roots, fuel);
    // An exhausted validation proves nothing (`poison_all` already refused every component);
    // stop before touching the method at all.
    if fuel.is_exhausted() {
        return false;
    }

    // Decide per component: approve for full retyping, or refuse (emitting constant-name comment
    // for cross-signature / removed-enum flows).
    let program = idx.program;
    let mut approved: BTreeMap<usize, ApprovedEnum> = BTreeMap::new();
    let mut comments_to_add: BTreeSet<Box<str>> = BTreeSet::new();

    for (root, ca) in &seeded_roots {
        if ca.targets.len() != 1 {
            m.kotlin_log
                .push((PASS_NAME, KLog::Refused("conflicting enums".into())));
            continue;
        }
        let Some(target) = ca.targets.values().next() else {
            continue;
        };
        if ca.has_arithmetic {
            m.kotlin_log.push((
                PASS_NAME,
                KLog::Refused("arithmetic on unboxed enum".into()),
            ));
            continue;
        }
        if ca.out_of_range || ca.switch_out_of_range {
            m.kotlin_log
                .push((PASS_NAME, KLog::Refused("constant out of range".into())));
            continue;
        }
        if ca.switch_falls_through {
            m.kotlin_log
                .push((PASS_NAME, KLog::Refused("switch falls through".into())));
            continue;
        }
        if ca.crosses_signature {
            m.kotlin_log
                .push((PASS_NAME, KLog::Refused("crosses signature".into())));
            comments_to_add.insert(format_enum_comment(program, target));
            continue;
        }
        match target {
            EnumTarget::Unresolved { .. } => {
                m.kotlin_log
                    .push((PASS_NAME, KLog::Refused("enum class removed".into())));
                comments_to_add.insert(format_enum_comment(program, target));
            }
            EnumTarget::Resolved(info) => {
                let enum_name_method =
                    lookup_enum_member(program, info.ty, "name", "()Ljava/lang/String;");
                let enum_ordinal_method = lookup_enum_member(program, info.ty, "ordinal", "()I");
                if ca.needs_name_sym && enum_name_method.is_none() {
                    m.kotlin_log
                        .push((PASS_NAME, KLog::Refused("missing Enum.name symbol".into())));
                    comments_to_add.insert(format_enum_comment(program, target));
                    continue;
                }
                if ca.needs_ordinal_sym && enum_ordinal_method.is_none() {
                    m.kotlin_log.push((
                        PASS_NAME,
                        KLog::Refused("missing Enum.ordinal symbol".into()),
                    ));
                    comments_to_add.insert(format_enum_comment(program, target));
                    continue;
                }
                approved.insert(
                    *root,
                    ApprovedEnum {
                        info: info.clone(),
                        nullable: ca.nullable,
                        enum_name_method,
                        enum_ordinal_method,
                    },
                );
            }
        }
    }

    // Rewrite a copy of the body first: the retyping below is committed only when the copy
    // was rewritten completely (no budget exhaustion part-way), so a half-enum/half-int body
    // can never escape.
    let mut new_stmts = None;
    if !approved.is_empty() {
        let mut stmts = m.body.stmts.clone();
        let body_changed =
            rewrite_unboxed_stmts(&mut stmts, program, idx, &local_to_comp, &approved, fuel, 0);
        if fuel.is_exhausted() {
            return false;
        }
        if body_changed {
            new_stmts = Some(stmts);
        }
    }

    let mut changed = false;
    if let Some(stmts) = new_stmts {
        m.body.stmts = stmts;
        // Retype every local in every approved component.
        for (&lid, &root) in &local_to_comp {
            if let Some(ae) = approved.get(&root) {
                if let Some(decl) = m.body.local_mut(lid) {
                    let jty = JType::class(ae.info.ty);
                    decl.ty = jty.clone();
                    let kty = if ae.nullable {
                        KType::nullable(jty)
                    } else {
                        KType::not_null(jty)
                    };
                    decl.kotlin = Some(KLocal {
                        ty: kty,
                        null: if ae.nullable {
                            KNull::Nullable
                        } else {
                            KNull::NotNull
                        },
                        // A nullable enum local always states `: E?`: its initialiser may be
                        // a non-null constant while a later assignment stores `null`.
                        explicit_type: ae.nullable,
                    });
                }
            }
        }
        m.kotlin_log.push((PASS_NAME, KLog::Rewrite));
        changed = true;
    }

    // Emit constant-name comments idempotently for refused cross-signature / removed-enum flows.
    for comment in comments_to_add {
        let already = m
            .body
            .stmts
            .iter()
            .any(|s| matches!(s, Stmt::Comment(c) if *c == comment));
        if !already {
            // Insert after any leading constructor call so we never violate `verify_kotlin`'s
            // constructor-first rule.
            let pos = usize::from(matches!(m.body.stmts.first(), Some(Stmt::CtorCall { .. })));
            m.body.stmts.insert(pos, Stmt::Comment(comment));
            changed = true;
        }
    }
    changed
}

impl Pass for EnumUnboxingPass {
    fn name(&self) -> &'static str {
        PASS_NAME
    }

    fn targets(&self) -> &'static [IdiomTarget] {
        &[IdiomTarget::Kotlin]
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        let Some(planned) = planned_of(facts) else {
            return false;
        };
        if fuel.is_exhausted() {
            return false;
        }
        let mut idx = UnboxingIndex::new(facts, &planned.program);
        let mut changed = false;

        for class in &mut unit.classes {
            if class.hidden.is_some() {
                continue;
            }
            if fuel.consume(1).is_err() {
                return changed;
            }
            for mem in &mut class.members {
                if let MemberAst::Method(m) = mem {
                    if fuel.consume(1).is_err() {
                        return changed;
                    }
                    changed |= process_method(m, &mut idx, fuel);
                }
            }
        }

        changed
    }
}

#[cfg(test)]
mod tests {
    use super::UnionFind;

    #[test]
    fn union_find_groups_transitive_components() {
        let mut uf = UnionFind::new(5);
        uf.union(0, 2);
        uf.union(2, 4);
        uf.union(1, 3);
        assert_eq!(uf.find(0), uf.find(4));
        assert_eq!(uf.find(1), uf.find(3));
        assert_ne!(uf.find(0), uf.find(1));
    }
}
