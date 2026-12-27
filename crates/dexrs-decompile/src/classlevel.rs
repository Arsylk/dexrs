//! Class-level fallback (`docs/DECOMPILE.md` §11): a class whose Java form is a class-level
//! construct prints in that form even when its pass did not apply.
//!
//! - **Enums.** An enum the enums pass did not rewrite (no member hidden as its support,
//!   no constructor whose `Enum(String, int)` call it marked implicit) prints through the
//!   fallback; one the pass rewrote, with or without constants, does not. The constants
//!   come from the `ACC_ENUM` fields in ordinal order ([`crate::enum_order`]), each passing cast default
//!   arguments to an enum constructor (whose `name` and `ordinal` parameters Java does not
//!   write), with a comment saying so when the enum's constructors take any; `values()`, `valueOf(String)`, `$values()` and `$VALUES` are hidden; a
//!   constant whose field `<clinit>` assigns an instance of a subclass prints that subclass
//!   as its body, without its constructors; a subclass of the enum never prints as a class.
//!   javac's constant bodies are `ACC_ENUM` anonymous classes, kotlinc's enum entry classes
//!   named member classes without the flag; Java can declare either only as a body. A constructor that only
//!   passes the name and ordinal on prints as the pass would print it, and a constant whose
//!   creation was read passes its own arguments ([`EnumParts`]); the other constructors only
//!   throw (bytecode tier). `<clinit>` is read
//!   from its IR, lifted on demand when it was forced to the bytecode tier; when it has
//!   none, the enum's abstract methods become throwing stubs, so constants without bodies
//!   stay legal. A printed `<clinit>` loses what builds the constants and their array,
//!   found by what each local holds rather than by statement kind
//!   ([`ClinitShape::rewrite`]): the rest reads `values()` for the array and the constant
//!   for a local holding its instance.
//! - **Records.** The components come from the `dalvik.annotation.Record` annotation or the
//!   instance fields in component order ([`crate::driver::RecordShape`]); the component fields are hidden; the canonical constructor's
//!   superclass call is marked implicit and its parameters take the components' names; a
//!   constructor that calls `super(..)` other than the canonical one drops to the bytecode
//!   tier, whose stub calls the canonical constructor.
//! - **Interface static initialisers.** An interface cannot declare `static { }`: an empty
//!   `<clinit>` is hidden; any other goes to the bytecode tier and is hidden, and every
//!   static field without an initialiser calls a private static method that throws.

use std::collections::{BTreeMap, BTreeSet};

use dexrs_ast::{
    CtorKind, Expr, ExprKind, HiddenReason, HideKind, JClassKind, JEnumConstant,
    JEnumConstantNamed, JRecordComponent, JType, JTypeParam, JTypeVarOwner, LocalId, MemberAst,
    MemberKey, MethodKind, Stmt, SynthMethodAst, Tier, UnitAst,
};
use dexrs_idioms::class::EnumParts;
use dexrs_idioms::{UnitFacts, walk};
use dexrs_ir::Fuel;
use dexrs_model::{AccessFlags, ClassId, FieldId, MethodId, TypeId};

use crate::driver::{Cx, MethodState};
use crate::enum_order::ConstantOrder;
use crate::names::default_value;
use crate::stubs::throw_stmt;

/// The comment on an enum constant whose real constructor arguments the fallback drops.
const ARGS_DROPPED: &str = "dex-rs: constructor arguments not recovered";

/// The name of the method an interface's fallback field initialisers call.
pub(crate) const CLINIT_FAILED: &str = "dexrs$clinitFailed";

/// A class printed through a class-level fallback.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ClassFallback {
    /// The construct (`enum`, `record`).
    pub kind: &'static str,
    /// Where the order of the members it lists came from: an enum's constants
    /// ([`ConstantOrder`]), a record's components ([`RecordShape::order`]).
    ///
    /// [`RecordShape::order`]: crate::driver::RecordShape::order
    pub order: &'static str,
    /// Why the enums pass left the enum alone the first time (its constructors dropped to
    /// the bytecode tier are a later round's reason, not the cause).
    pub why: Option<String>,
}

/// A method a class-level fallback drops to the bytecode tier: the reason, and the detail
/// for the report.
pub(crate) type Forced = (MethodId, String, Option<String>);

/// Applies the class-level fallbacks to the classes of `ast` the passes left; returns the
/// methods that must drop to the bytecode tier, with the reason.
pub(crate) fn apply(
    cx: &Cx<'_, '_>,
    facts: &UnitFacts<'_>,
    fuel: &mut Fuel,
    ast: &mut UnitAst,
    states: &mut [MethodState],
    fallbacks: &mut BTreeMap<ClassId, ClassFallback>,
    refusals: &mut BTreeMap<ClassId, String>,
) -> Vec<Forced> {
    let mut forced = Vec::new();
    for c in &mut ast.classes {
        if let Some(why) = dexrs_idioms::class::take_enum_refusal(c) {
            refusals.entry(c.id).or_insert(why);
        }
    }
    // The classes are visited by position: only the few that need a fallback are looked up
    // by id.
    for i in 0..ast.classes.len() {
        let Some(c) = ast.classes.get(i) else {
            continue;
        };
        let id = c.id;
        if c.kind == JClassKind::Enum
            && c.enum_constants.is_empty()
            && c.hidden.is_none()
            && !enum_pass_applied(c)
        {
            let why = refusals.get(&id).cloned();
            let parts = dexrs_idioms::class::recover_parts(ast, facts, id, fuel);
            let order = enum_fallback(cx, ast, id, states, &mut forced, why.as_deref(), parts);
            fallbacks.insert(
                id,
                ClassFallback {
                    kind: "enum",
                    order: order.as_str(),
                    why,
                },
            );
        }
        let record = cx.info(id).and_then(|i| i.record.clone());
        if let Some(r) = record {
            if ast
                .classes
                .get(i)
                .is_some_and(|c| c.kind != JClassKind::Record)
            {
                record_fallback(ast, id, &r, &mut forced, cx);
                fallbacks.insert(
                    id,
                    ClassFallback {
                        kind: "record",
                        order: r.order,
                        why: None,
                    },
                );
            }
        }
        if ast.classes.get(i).is_some_and(|c| c.kind.is_interface()) {
            interface_clinit(cx, ast, id, states);
        }
    }
    forced
}

/// Whether the enums pass rewrote enum `c`: it hid a support member (`$VALUES`, `values()`,
/// `valueOf(String)`, `$values()`), or a constructor's `Enum(String, int)` call is marked
/// implicit. An enum without constants that the pass rewrote needs no fallback, and its
/// constructors no longer take the name and ordinal.
fn enum_pass_applied(c: &dexrs_ast::ClassAst) -> bool {
    c.members.iter().any(|m| match m {
        MemberAst::Method(x) => {
            x.hidden
                .as_ref()
                .is_some_and(|h| h.why == HideKind::EnumSupport)
                || (x.kind == MethodKind::Constructor && rewritten_ctor(&x.body.stmts))
        }
        MemberAst::Field(f) => f
            .hidden
            .as_ref()
            .is_some_and(|h| h.why == HideKind::EnumSupport),
        MemberAst::Synth(_) | MemberAst::Class(_) => false,
    })
}

/// Whether a constructor body's superclass call is the implicit one the enums pass leaves.
fn rewritten_ctor(stmts: &[Stmt]) -> bool {
    stmts.iter().any(|st| {
        matches!(
            st,
            Stmt::CtorCall {
                kind: CtorKind::Super,
                implicit: true,
                ..
            }
        )
    })
}

/// The enum fallback of class `id`; where the order of its constants came from.
fn enum_fallback(
    cx: &Cx<'_, '_>,
    ast: &mut UnitAst,
    id: ClassId,
    states: &[MethodState],
    forced: &mut Vec<Forced>,
    why: Option<&str>,
    mut parts: EnumParts,
) -> ConstantOrder {
    let s = cx.program.symbols();
    let Some(c) = ast.class(id) else {
        return ConstantOrder::None;
    };
    let ty = c.ty;
    let string = s.lookup_type("Ljava/lang/String;");
    // Constant fields, in DEX order (sorted by name) until <clinit> orders them: the static
    // `ACC_ENUM` fields typed as the enum or as one of its subclasses (R8 narrows the type
    // of a constant with a body). An `ACC_ENUM` field of another type is no constant: R8's
    // enum unboxing turns the constants into `int` fields and keeps their flags, and the
    // class keeps its `InnerClass` enum flag.
    let constant_type = |t: TypeId| {
        t == ty
            || cx
                .program
                .class(t)
                .is_some_and(|d| d.superclass == Some(ty))
    };
    let constants: Vec<FieldId> = c
        .fields()
        .filter(|f| {
            f.access.is_enum()
                && f.access.is_static()
                && s.get_field(f.id).is_some_and(|x| constant_type(x.ty))
        })
        .map(|f| f.id)
        .collect();
    let constant_set: BTreeSet<FieldId> = constants.iter().copied().collect();
    let array_of_e = s.array_of(ty);
    // Support members: $VALUES, values(), valueOf(String), $values().
    let mut hide_keys: Vec<MemberKey> = Vec::new();
    let mut array_fields: BTreeSet<FieldId> = BTreeSet::new();
    for f in c.fields() {
        let fty = s.get_field(f.id).map(|x| x.ty);
        let name = s.get_field(f.id).and_then(|x| s.get_string(x.name));
        if f.access.is_static()
            && !f.access.is_enum()
            && (name == Some("$VALUES")
                || (f.access.is_synthetic() && fty.is_some() && fty == array_of_e))
        {
            hide_keys.push(MemberKey::Field(f.id));
            array_fields.insert(f.id);
        }
    }
    let mut clinit = None;
    let mut ctors = Vec::new();
    // `$values()`, whose calls stand for `values()`.
    let mut builders: BTreeSet<MethodId> = BTreeSet::new();
    for m in c.methods() {
        let sym = s.get_method(m.id);
        let name = sym.and_then(|x| s.get_string(x.name)).unwrap_or("");
        let params = sym
            .and_then(|x| s.get_proto(x.proto))
            .map(|p| p.params.clone())
            .unwrap_or_default();
        let ret = sym.and_then(|x| s.get_proto(x.proto)).map(|p| p.ret);
        match m.kind {
            MethodKind::StaticInit => clinit = Some(m.id),
            MethodKind::Constructor => ctors.push(m.id),
            MethodKind::Static => {
                let builder = name == "$values" && params.is_empty() && m.access.is_synthetic();
                let support = (name == "values" && params.is_empty() && ret == array_of_e)
                    || (name == "valueOf"
                        && params.len() == 1
                        && params.first().copied() == string
                        && ret == Some(ty))
                    || builder;
                if support {
                    hide_keys.push(MemberKey::Method(m.id));
                }
                if builder {
                    builders.insert(m.id);
                }
            }
            MethodKind::Instance => {}
        }
    }
    // The constants in ordinal order (`docs/DECOMPILE.md` §11) and the subclass each
    // constant's field is assigned an instance of, from <clinit> (lifted when it was
    // forced to the bytecode tier).
    let facts = cx.on_demand.enum_facts(cx, ty, clinit, &constants);
    // Subclasses of the enum in the unit: the constant bodies that can print. javac marks
    // them `ACC_ENUM`; kotlinc's enum entry classes are named member classes without the
    // flag. Java can declare a subclass of an enum only as a constant body, so every one
    // counts.
    let subclasses: Vec<(ClassId, TypeId)> = ast
        .classes
        .iter()
        .filter(|k| {
            k.id != id
                && cx
                    .program
                    .get_class_by_id(k.id)
                    .is_some_and(|d| d.superclass == Some(ty))
        })
        .map(|k| (k.id, k.ty))
        .collect();
    // Constructors: no name and ordinal parameters; bodies only throw.
    let mut ctor_params: Option<Vec<JType>> = None;
    // Whether a constructor of the source takes arguments the constants do not print.
    let mut takes_args = false;
    for &m in &ctors {
        if let Some(ma) = ast.method_mut(m) {
            let kept = parts.ctors.contains(&m);
            let drop_two = !kept && ma.params.len() >= 2 && {
                let t0 = ma
                    .params
                    .first()
                    .and_then(|p| ma.body.local(p.local))
                    .map(|l| &l.ty);
                let t1 = ma
                    .params
                    .get(1)
                    .and_then(|p| ma.body.local(p.local))
                    .map(|l| &l.ty);
                matches!(t0, Some(JType::Class { ty, .. }) if Some(*ty) == string)
                    && t1 == Some(&JType::INT)
            };
            if drop_two {
                ma.params.drain(..2);
            }
            takes_args |= !ma.params.is_empty() && !ma.access.is_synthetic();
            if ctor_params.is_none() {
                ctor_params = Some(
                    ma.params
                        .iter()
                        .filter_map(|p| ma.body.local(p.local).map(|l| l.ty.clone()))
                        .collect(),
                );
            }
        }
        if !parts.ctors.contains(&m)
            && states
                .iter()
                .any(|st| st.id == m && st.tier < Tier::Bytecode && st.has_code)
        {
            forced.push((
                m,
                "class-level fallback: enum".to_owned(),
                why.map(|w| format!("enum constants not recovered: {w}")),
            ));
        }
    }
    let args: Vec<Expr> = ctor_params
        .unwrap_or_default()
        .iter()
        .map(default_value)
        .collect();
    let comments: Vec<Box<str>> = if takes_args || !args.is_empty() {
        vec![ARGS_DROPPED.into()]
    } else {
        Vec::new()
    };
    let mut matched: BTreeSet<ClassId> = BTreeSet::new();
    let mut enum_constants = Vec::new();
    for &f in &facts.constants {
        let body = facts
            .bodies
            .get(&f)
            .and_then(|t| subclasses.iter().find(|(_, st)| st == t))
            .map(|(c, _)| *c);
        if let Some(b) = body {
            matched.insert(b);
        }
        let part = parts.constants.remove(&f);
        let annotations = ast
            .field(f)
            .map(|(_, fa)| fa.annotations.clone())
            .unwrap_or_default();
        enum_constants.push(JEnumConstant {
            field: f,
            args: part
                .as_ref()
                .map_or_else(|| args.clone(), |p| p.args.clone()),
            body,
            locals: Vec::new(),
            annotations,
            comments: part.map_or_else(|| comments.clone(), |p| p.comments),
        });
        hide_keys.push(MemberKey::Field(f));
    }
    // The constants whose fields R8 removed, at their ordinals.
    let named_enum_constants: Vec<(usize, JEnumConstantNamed)> = parts
        .named
        .into_iter()
        .map(|(at, name, p)| {
            matched.extend(p.body);
            (
                at,
                JEnumConstantNamed {
                    name,
                    args: p.args,
                    body: p.body,
                    locals: Vec::new(),
                    annotations: Vec::new(),
                    comments: p.comments,
                },
            )
        })
        .collect();
    for key in hide_keys {
        dexrs_idioms::hide::hide(ast, key, HiddenReason::new(HideKind::EnumSupport));
    }
    // Subclasses: matched ones lose their constructors and print only as their constant's
    // body (a named member class is no member any more), the others never print.
    for c in &mut ast.classes {
        c.members
            .retain(|m| !matches!(m, MemberAst::Class(k) if matched.contains(k)));
    }
    for (sub, _) in &subclasses {
        if matched.contains(sub) {
            let ctor_ids: Vec<MethodId> = ast
                .class(*sub)
                .map(|k| {
                    k.methods()
                        .filter(|m| m.kind == MethodKind::Constructor)
                        .map(|m| m.id)
                        .collect()
                })
                .unwrap_or_default();
            for m in ctor_ids {
                dexrs_idioms::hide::hide(
                    ast,
                    MemberKey::Method(m),
                    HiddenReason::new(HideKind::EnumSupport),
                );
            }
        } else if let Some(k) = ast.class_mut(*sub) {
            k.hidden
                .get_or_insert(HiddenReason::new(HideKind::EnumSupport));
        }
    }
    if let Some(c) = ast.class_mut(id) {
        c.enum_constants = enum_constants;
        c.named_enum_constants = named_enum_constants;
    }
    // <clinit>: drop the statements that build the constants and their array.
    if let Some(m) = clinit {
        // Every subclass of the enum in the program, also a constant body outside the
        // enum's unit: Java cannot create any of them.
        let mut bodies: BTreeSet<TypeId> = cx
            .program
            .subclasses(ty)
            .iter()
            .filter_map(|&k| cx.program.get_class_by_id(k))
            .map(|d| d.ty)
            .collect();
        bodies.extend(subclasses.iter().map(|(_, t)| *t));
        let field_types: BTreeMap<FieldId, JType> = ast
            .class(id)
            .map(|k| {
                k.fields()
                    .filter(|f| constant_set.contains(&f.id))
                    .map(|f| (f.id, f.ty.clone()))
                    .collect()
            })
            .unwrap_or_default();
        let shape = ClinitShape {
            enum_ty: ty,
            array_ty: array_of_e,
            bodies: &bodies,
            constants: &field_types,
            array_fields: &array_fields,
            builders: &builders,
        };
        if let Some(ma) = ast.method_mut(m) {
            if ma.tier <= Tier::Statement {
                // Without its listing nothing would show that a constant is missing.
                let rewritten = if parts.missing {
                    Err("a constant without a field is missing".to_owned())
                } else {
                    shape.rewrite(cx, &mut ma.body.stmts)
                };
                if rewritten.is_ok() && ma.body.stmts.is_empty() {
                    ma.hidden
                        .get_or_insert(HiddenReason::new(HideKind::EnumSupport));
                }
                if let Err(left) = rewritten {
                    forced.push((
                        m,
                        format!("class-level fallback: enum: {left}"),
                        why.map(|w| format!("enum constants not recovered: {w}")),
                    ));
                }
            }
        }
    }
    // A constant whose body R8 moved out of the unit prints without it, like every
    // constant when <clinit> cannot be read.
    let unmatched = facts.constants.iter().any(|f| {
        facts
            .bodies
            .get(f)
            .is_some_and(|t| !subclasses.iter().any(|(_, st)| st == t))
    });
    if !facts.readable || unmatched {
        // Constants cannot be matched to bodies: abstract methods become throwing stubs.
        let abstract_ids: Vec<MethodId> = ast
            .class(id)
            .map(|k| {
                k.methods()
                    .filter(|m| m.access.is_abstract())
                    .map(|m| m.id)
                    .collect()
            })
            .unwrap_or_default();
        for m in abstract_ids {
            if let Some(ma) = ast.method_mut(m) {
                ma.access = ma.access.without(AccessFlags::ABSTRACT);
                ma.tier = Tier::Bytecode;
                ma.body.stmts = vec![throw_stmt(cx, "class-level fallback: enum")];
            }
        }
    }
    facts.order
}

/// What an enum's `<clinit>` rewrite knows of the enum.
struct ClinitShape<'a> {
    /// The enum.
    enum_ty: TypeId,
    /// `E[]`, when interned.
    array_ty: Option<TypeId>,
    /// Its subclasses (constant bodies), wherever they are.
    bodies: &'a BTreeSet<TypeId>,
    /// Its constants, with their printed types.
    constants: &'a BTreeMap<FieldId, JType>,
    /// Its hidden constants arrays (`$VALUES`).
    array_fields: &'a BTreeSet<FieldId>,
    /// Its hidden `$values()`.
    builders: &'a BTreeSet<MethodId>,
}

/// What a local whose defining statement the `<clinit>` rewrite dropped stands for.
#[derive(Clone, Debug)]
enum Removed {
    /// The constants array: reads become `values()`.
    Values,
    /// The instance stored into this constant: reads become the constant.
    Constant(FieldId),
    /// An instance of a constant without a field (R8 removed it): it cannot be read.
    Gone,
}

impl ClinitShape<'_> {
    /// Rewrites the top-level statements `stmts` of the enum's `<clinit>`: drops what builds
    /// the constants and their array (the creations of the enum and of its subclasses with
    /// the locals they define, the stores into the constants and the array fields, the
    /// array's allocation, its element stores, `$values()`), and makes the statements left
    /// read `values()` for the array (a local holding it, `$VALUES`, `$values()`) and the
    /// constant for a local holding a constant's instance. Calls of `values()` and
    /// `valueOf(..)` stay: javac declares both. Fails, naming why, when a statement left
    /// would still read or write something the rewrite removed; `stmts` is then unchanged.
    fn rewrite(&self, cx: &Cx<'_, '_>, stmts: &mut Vec<Stmt>) -> Result<(), String> {
        // The locals holding the constants array: stored into an array field, or the
        // result of `$values()`.
        let mut arrays: BTreeSet<LocalId> = BTreeSet::new();
        for st in stmts.iter() {
            if let Some((f, v)) = static_store(st) {
                if self.array_fields.contains(&f) {
                    if let ExprKind::Local(l) = walk::strip_casts(v).kind {
                        arrays.insert(l);
                    }
                }
            }
            if let Some((l, v)) = local_def(st) {
                if self.calls_builder(v) {
                    arrays.insert(l);
                }
            }
        }
        let mut removed: BTreeMap<LocalId, Removed> = BTreeMap::new();
        let mut keep: Vec<bool> = Vec::with_capacity(stmts.len());
        for st in stmts.iter() {
            keep.push(!self.drops(cx, st, &arrays, &mut removed));
        }
        // What the statements left must not touch, and what their reads become.
        let mut bad: Option<String> = None;
        for (st, _) in stmts.iter().zip(&keep).filter(|(_, k)| **k) {
            walk::for_each_expr(std::slice::from_ref(st), &mut |e| {
                if bad.is_some() {
                    return;
                }
                match &e.kind {
                    ExprKind::Assign { target, .. } => match &target.kind {
                        ExprKind::Local(l) if removed.contains_key(l) => {
                            bad = Some(format!("<clinit> writes the removed local {l}"));
                        }
                        ExprKind::Field { obj: None, field }
                            if self.constants.contains_key(field)
                                || self.array_fields.contains(field) =>
                        {
                            bad = Some("<clinit> assigns a constant in nested code".into());
                        }
                        _ => {}
                    },
                    ExprKind::Local(l) if matches!(removed.get(l), Some(Removed::Gone)) => {
                        bad = Some(format!("<clinit> reads a removed constant ({l})"));
                    }
                    _ => {}
                }
            });
            if bad.is_none() {
                walk::for_each_stmt(std::slice::from_ref(st), &mut |x| {
                    if let Stmt::ForEach { var, .. } = x {
                        if removed.contains_key(var) {
                            bad = Some(format!("<clinit> writes the removed local {var}"));
                        }
                    }
                });
            }
            if let Some(why) = bad.take() {
                return Err(why);
            }
        }
        let mut kept: Vec<Stmt> = stmts
            .iter()
            .zip(&keep)
            .filter(|(_, k)| **k)
            .map(|(st, _)| st.clone())
            .collect();
        let values = self.values_call();
        let rewritten = walk::rewrite_exprs(&mut kept, |e| {
            let new = match &e.kind {
                ExprKind::Local(l) => match removed.get(l) {
                    Some(Removed::Values) => values.clone(),
                    Some(Removed::Constant(f)) => Expr::synth(
                        ExprKind::Field {
                            obj: None,
                            field: *f,
                        },
                        self.constants
                            .get(f)
                            .cloned()
                            .unwrap_or_else(|| e.ty.clone()),
                    ),
                    _ => return false,
                },
                ExprKind::Field { obj: None, field } if self.array_fields.contains(field) => {
                    values.clone()
                }
                ExprKind::Call {
                    target: dexrs_ir::InvokeTarget::Method(m),
                    ..
                } if self.builders.contains(m) => values.clone(),
                _ => return false,
            };
            walk::replace_expr(e, new);
            true
        });
        if rewritten.walked.truncated {
            return Err("<clinit> nested too deeply to rewrite".into());
        }
        *stmts = kept;
        Ok(())
    }

    /// Whether `st` builds the constants or their array and is dropped; records in
    /// `removed` what a local it defines stands for.
    fn drops(
        &self,
        cx: &Cx<'_, '_>,
        st: &Stmt,
        arrays: &BTreeSet<LocalId>,
        removed: &mut BTreeMap<LocalId, Removed>,
    ) -> bool {
        if let Some((l, v)) = local_def(st) {
            let v = walk::strip_casts(v);
            if arrays.contains(&l) && self.is_array_value(cx, v, arrays) {
                removed.insert(l, Removed::Values);
                return true;
            }
            if self.creates_constant(v) {
                removed.insert(l, Removed::Gone);
                return true;
            }
            if let ExprKind::Local(src) = v.kind {
                if let Some(r) = removed.get(&src).cloned() {
                    removed.insert(l, r);
                    return true;
                }
            }
            return false;
        }
        if let Some((f, v)) = static_store(st) {
            if self.constants.contains_key(&f) {
                if let ExprKind::Local(l) = walk::strip_casts(v).kind {
                    if let Some(r @ Removed::Gone) = removed.get_mut(&l) {
                        *r = Removed::Constant(f);
                    }
                }
                return true;
            }
            return self.array_fields.contains(&f);
        }
        match st {
            // `arr[k] = x;` into the constants array.
            Stmt::Expr(Expr {
                kind: ExprKind::Assign {
                    target, op: None, ..
                },
                ..
            }) => matches!(
                &target.kind,
                ExprKind::ArrayIndex { arr, .. }
                    if matches!(arr.kind, ExprKind::Local(a)
                        if matches!(removed.get(&a), Some(Removed::Values)))
            ),
            // `new E(..);` (a constant whose field R8 removed), `$values();`.
            Stmt::Expr(e) => self.creates_constant(e) || self.calls_builder(e),
            _ => false,
        }
    }

    /// Whether `e` creates an instance of the enum or of one of its subclasses.
    fn creates_constant(&self, e: &Expr) -> bool {
        matches!(&e.kind, ExprKind::New { ty, body: None, .. }
            if ty.class_id().is_some_and(|t| t == self.enum_ty || self.bodies.contains(&t)))
    }

    /// Whether `e` calls `$values()`.
    fn calls_builder(&self, e: &Expr) -> bool {
        matches!(&walk::strip_casts(e).kind, ExprKind::Call {
            target: dexrs_ir::InvokeTarget::Method(m),
            ..
        } if self.builders.contains(m))
    }

    /// Whether `e`, assigned to a local whose value `<clinit>` stores into the constants
    /// array field, only builds or reads that array: `new E[..]`, `{..}`, `$VALUES`,
    /// another such local, or a static method of the enum taking nothing and returning
    /// `E[]` (`$values()` and `values()`, which R8 may rename).
    fn is_array_value(&self, cx: &Cx<'_, '_>, e: &Expr, arrays: &BTreeSet<LocalId>) -> bool {
        match &e.kind {
            ExprKind::NewArray { .. } | ExprKind::ArrayLit(_) => true,
            ExprKind::Local(l) => arrays.contains(l),
            ExprKind::Field { obj: None, field } => self.array_fields.contains(field),
            ExprKind::SynthCall { name, args, .. } => &**name == "values" && args.is_empty(),
            ExprKind::Call {
                target: dexrs_ir::InvokeTarget::Method(m),
                recv: None,
                args,
                ..
            } => {
                let s = cx.program.symbols();
                args.is_empty()
                    && s.get_method(*m).is_some_and(|x| {
                        x.class == self.enum_ty
                            && s.get_proto(x.proto).is_some_and(|p| {
                                p.params.is_empty() && Some(p.ret) == self.array_ty
                            })
                    })
            }
            _ => false,
        }
    }

    /// `values()`, which javac declares in every enum.
    fn values_call(&self) -> Expr {
        Expr::synth(
            ExprKind::SynthCall {
                class: self.enum_ty,
                name: "values".into(),
                recv: None,
                type_args: Vec::new(),
                args: Vec::new(),
            },
            JType::class(self.enum_ty).array_of(),
        )
    }
}

/// The local statement `st` defines and its value: `T l = v;` or `l = v;`.
fn local_def(st: &Stmt) -> Option<(LocalId, &Expr)> {
    match st {
        Stmt::Declare {
            local,
            init: Some(v),
        } => Some((*local, v)),
        Stmt::Expr(Expr {
            kind:
                ExprKind::Assign {
                    target,
                    op: None,
                    value,
                },
            ..
        }) => match target.kind {
            ExprKind::Local(l) => Some((l, value)),
            _ => None,
        },
        _ => None,
    }
}

/// The static field statement `st` assigns and the value: `F = v;`.
fn static_store(st: &Stmt) -> Option<(FieldId, &Expr)> {
    match st {
        Stmt::Expr(Expr {
            kind:
                ExprKind::Assign {
                    target,
                    op: None,
                    value,
                },
            ..
        }) => match target.kind {
            ExprKind::Field { obj: None, field } => Some((field, value)),
            _ => None,
        },
        _ => None,
    }
}

/// The record fallback of class `id`.
fn record_fallback(
    ast: &mut UnitAst,
    id: ClassId,
    r: &crate::driver::RecordShape,
    forced: &mut Vec<Forced>,
    cx: &Cx<'_, '_>,
) {
    let s = cx.program.symbols();
    let Some(c) = ast.class(id) else { return };
    let varargs = r
        .canonical
        .and_then(|m| c.method(m))
        .is_some_and(|m| m.access.is_varargs());
    let n = r.components.len();
    // The class's fields by id: one pass, not a scan per component.
    let fields: BTreeMap<FieldId, &dexrs_ast::FieldAst> = c.fields().map(|f| (f.id, f)).collect();
    let components: Vec<JRecordComponent> = r
        .components
        .iter()
        .enumerate()
        .map(|(i, &f)| {
            let (ty, annotations) = fields.get(&f).map_or((JType::Null, Vec::new()), |fa| {
                (fa.ty.clone(), fa.annotations.clone())
            });
            JRecordComponent {
                field: f,
                varargs: varargs && i + 1 == n && matches!(ty, JType::Array(_)),
                ty,
                annotations,
            }
        })
        .collect();
    let ctors: Vec<(MethodId, Tier, bool)> = c
        .methods()
        .filter(|m| m.kind == MethodKind::Constructor)
        .map(|m| {
            let calls_super = m
                .body
                .stmts
                .iter()
                .find(|st| !matches!(st, Stmt::Comment(_)))
                .is_some_and(|st| {
                    matches!(
                        st,
                        Stmt::CtorCall {
                            kind: CtorKind::Super,
                            ..
                        }
                    )
                });
            (m.id, m.tier, calls_super)
        })
        .collect();
    for (m, tier, calls_super) in ctors {
        let canonical = r.canonical == Some(m);
        let Some(ma) = ast.method_mut(m) else {
            continue;
        };
        if canonical {
            for st in &mut ma.body.stmts {
                if let Stmt::CtorCall {
                    kind: CtorKind::Super,
                    implicit,
                    ..
                } = st
                {
                    *implicit = true;
                }
            }
            // The canonical constructor's parameters are named after the components.
            let params: Vec<_> = ma.params.iter().map(|p| p.local).collect();
            for (p, &f) in params.iter().zip(&r.components) {
                let name = s.get_field(f).map(|x| x.name);
                if let Some(l) = ma.body.local_mut(*p) {
                    l.name_hint = name.map(dexrs_ast::NameHint::Dex);
                }
            }
        } else if tier <= Tier::Statement && calls_super {
            forced.push((m, "class-level fallback: record".to_owned(), None));
        }
    }
    let Some(c) = ast.class_mut(id) else { return };
    c.kind = JClassKind::Record;
    c.record_components = components;
    let component_set: BTreeSet<FieldId> = r.components.iter().copied().collect();
    for member in &mut c.members {
        if let MemberAst::Field(f) = member {
            if component_set.contains(&f.id) {
                f.hidden
                    .get_or_insert(HiddenReason::new(HideKind::RecordSupport));
            }
        }
    }
}

/// The interface fallback of `<clinit>` for class `id`.
fn interface_clinit(cx: &Cx<'_, '_>, ast: &mut UnitAst, id: ClassId, states: &mut [MethodState]) {
    let Some(c) = ast.class(id) else { return };
    let Some(clinit) = c
        .methods()
        .find(|m| m.kind == MethodKind::StaticInit && m.hidden.is_none())
        .map(|m| (m.id, is_empty(&m.body.stmts)))
    else {
        return;
    };
    let (m, empty) = clinit;
    if empty {
        dexrs_idioms::hide::hide(
            ast,
            MemberKey::Method(m),
            HiddenReason::new(HideKind::Pass("empty static initializer")),
        );
        return;
    }
    let reason = "no Java form: static initializer of an interface";
    if let Some(st) = states.iter_mut().find(|s| s.id == m) {
        if st.tier < Tier::Bytecode {
            st.tier = Tier::Bytecode;
            st.structured = None;
            st.note(reason.to_owned(), None);
        }
    }
    dexrs_idioms::hide::hide(
        ast,
        MemberKey::Method(m),
        HiddenReason::new(HideKind::Pass("interface static initializer")),
    );
    let Some(c) = ast.class_mut(id) else { return };
    let ty = c.ty;
    let mut needs = false;
    for member in &mut c.members {
        if let MemberAst::Field(f) = member {
            if f.access.is_static() && f.init.is_none() && f.hidden.is_none() {
                f.init = Some(Expr::synth(
                    ExprKind::SynthCall {
                        class: ty,
                        name: CLINIT_FAILED.into(),
                        recv: None,
                        type_args: Vec::new(),
                        args: Vec::new(),
                    },
                    f.ty.clone(),
                ));
                needs = true;
            }
        }
    }
    if needs && c.synth_method(CLINIT_FAILED).is_none() {
        let t = JType::TypeVar {
            owner: JTypeVarOwner::Synth,
            index: 0,
            name: "T".into(),
        };
        let mut sm = SynthMethodAst::new(
            CLINIT_FAILED.into(),
            MemberKey::Method(m),
            AccessFlags::PRIVATE.with(AccessFlags::STATIC),
            t,
        );
        sm.type_params = vec![JTypeParam {
            name: "T".into(),
            bounds: Vec::new(),
        }];
        sm.body.stmts = vec![throw_stmt(cx, reason)];
        c.members.push(MemberAst::Synth(sm));
    }
}

/// Whether a body does nothing: no statements but a trailing `return;` and comments.
fn is_empty(stmts: &[Stmt]) -> bool {
    stmts
        .iter()
        .all(|s| matches!(s, Stmt::Return(None) | Stmt::Comment(_)))
}
