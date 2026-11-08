//! Class-level fallback (`docs/DECOMPILE.md` §11): a class whose Java form is a class-level
//! construct prints in that form even when its pass did not apply.
//!
//! - **Enums.** An enum the enums pass did not rewrite (no member hidden as its support,
//!   no constructor whose `Enum(String, int)` call it marked implicit) prints through the
//!   fallback; one the pass rewrote, with or without constants, does not. The constants
//!   come from the `ACC_ENUM` fields, each passing cast default
//!   arguments to an enum constructor (whose `name` and `ordinal` parameters Java does not
//!   write); `values()`, `valueOf(String)`, `$values()`, `$VALUES` and the constant-building
//!   statements of `<clinit>` are hidden; a constant whose field `<clinit>` assigns an
//!   instance of an `ACC_ENUM` subclass prints that subclass as its body, without its
//!   constructors; an `ACC_ENUM` subclass never prints as a class. The constructors only
//!   throw (bytecode tier). When `<clinit>` cannot be read, the enum's abstract methods
//!   become throwing stubs, so constants without bodies stay legal.
//! - **Records.** The components come from the `dalvik.annotation.Record` annotation or the
//!   instance fields; the component fields are hidden; the canonical constructor's
//!   superclass call is marked implicit and its parameters take the components' names; a
//!   constructor that calls `super(..)` other than the canonical one drops to the bytecode
//!   tier, whose stub calls the canonical constructor.
//! - **Interface static initialisers.** An interface cannot declare `static { }`: an empty
//!   `<clinit>` is hidden; any other goes to the bytecode tier and is hidden, and every
//!   static field without an initialiser calls a private static method that throws.

use std::collections::{BTreeMap, BTreeSet};

use dexrs_ast::{
    CtorKind, Expr, ExprKind, HiddenReason, HideKind, JClassKind, JEnumConstant, JRecordComponent,
    JType, JTypeParam, JTypeVarOwner, MemberAst, MemberKey, MethodKind, Stmt, SynthMethodAst, Tier,
    UnitAst,
};
use dexrs_ir::{Def, Op};
use dexrs_model::{AccessFlags, ClassId, FieldId, MethodId, TypeId};

use crate::driver::{Cx, MethodState};
use crate::names::default_value;
use crate::stubs::throw_stmt;

/// The name of the method an interface's fallback field initialisers call.
pub(crate) const CLINIT_FAILED: &str = "dexrs$clinitFailed";

/// Applies the class-level fallbacks to the classes of `ast` the passes left; returns the
/// methods that must drop to the bytecode tier, with the reason.
pub(crate) fn apply(
    cx: &Cx<'_, '_>,
    ast: &mut UnitAst,
    states: &mut [MethodState],
    fallbacks: &mut BTreeMap<ClassId, &'static str>,
) -> Vec<(MethodId, String)> {
    let mut forced = Vec::new();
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
            enum_fallback(cx, ast, id, states, &mut forced);
            fallbacks.insert(id, "enum");
        }
        let record = cx.info(id).and_then(|i| i.record.clone());
        if let Some(r) = record {
            if ast
                .classes
                .get(i)
                .is_some_and(|c| c.kind != JClassKind::Record)
            {
                record_fallback(ast, id, &r, &mut forced, cx);
                fallbacks.insert(id, "record");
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

/// The enum fallback of class `id`.
fn enum_fallback(
    cx: &Cx<'_, '_>,
    ast: &mut UnitAst,
    id: ClassId,
    states: &[MethodState],
    forced: &mut Vec<(MethodId, String)>,
) {
    let s = cx.program.symbols();
    let Some(c) = ast.class(id) else { return };
    let ty = c.ty;
    let string = s.lookup_type("Ljava/lang/String;");
    // Constant fields, in order.
    let constants: Vec<FieldId> = c
        .fields()
        .filter(|f| f.access.is_enum() && f.access.is_static())
        .map(|f| f.id)
        .collect();
    let constant_set: BTreeSet<FieldId> = constants.iter().copied().collect();
    let array_of_e = s.array_of(ty);
    // Support members: $VALUES, values(), valueOf(String), $values().
    let mut hide_keys: Vec<MemberKey> = Vec::new();
    for f in c.fields() {
        let fty = s.get_field(f.id).map(|x| x.ty);
        let name = s.get_field(f.id).and_then(|x| s.get_string(x.name));
        if f.access.is_static()
            && (name == Some("$VALUES")
                || (f.access.is_synthetic() && fty.is_some() && fty == array_of_e))
        {
            hide_keys.push(MemberKey::Field(f.id));
        }
    }
    let mut clinit = None;
    let mut ctors = Vec::new();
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
                let support = (name == "values" && params.is_empty() && ret == array_of_e)
                    || (name == "valueOf"
                        && params.len() == 1
                        && params.first().copied() == string
                        && ret == Some(ty))
                    || (name == "$values" && params.is_empty() && m.access.is_synthetic());
                if support {
                    hide_keys.push(MemberKey::Method(m.id));
                }
            }
            MethodKind::Instance => {}
        }
    }
    // The subclass each constant's field is assigned an instance of, from <clinit>.
    let mut bodies: BTreeMap<FieldId, TypeId> = BTreeMap::new();
    let clinit_ir = clinit.and_then(|m| cx.facts_ir(m));
    if let Some(ir) = clinit_ir {
        for inst in &ir.insts {
            let Op::StaticPut { field, value, .. } = inst.op else {
                continue;
            };
            if !constant_set.contains(&field) {
                continue;
            }
            let Some(v) = ir.values.get(value.index()) else {
                continue;
            };
            if let Def::Inst(i) = v.def {
                if let Some(Op::NewInstance { ty: alloc, .. }) =
                    ir.insts.get(i.index()).map(|x| &x.op)
                {
                    if *alloc != ty {
                        bodies.insert(field, *alloc);
                    }
                }
            }
        }
    }
    // ACC_ENUM subclasses of the enum in the unit.
    let subclasses: Vec<(ClassId, TypeId)> = ast
        .classes
        .iter()
        .filter(|k| {
            k.id != id
                && cx
                    .program
                    .get_class_by_id(k.id)
                    .is_some_and(|d| d.superclass == Some(ty) && d.access.is_enum())
        })
        .map(|k| (k.id, k.ty))
        .collect();
    // Constructors: no name and ordinal parameters; bodies only throw.
    let mut ctor_params: Option<Vec<JType>> = None;
    for &m in &ctors {
        if let Some(ma) = ast.method_mut(m) {
            let drop_two = ma.params.len() >= 2 && {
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
            if ctor_params.is_none() {
                ctor_params = Some(
                    ma.params
                        .iter()
                        .filter_map(|p| ma.body.local(p.local).map(|l| l.ty.clone()))
                        .collect(),
                );
            }
        }
        if states
            .iter()
            .any(|st| st.id == m && st.tier < Tier::Bytecode && st.has_code)
        {
            forced.push((m, "class-level fallback: enum".to_owned()));
        }
    }
    let args: Vec<Expr> = ctor_params
        .unwrap_or_default()
        .iter()
        .map(default_value)
        .collect();
    let mut matched: BTreeSet<ClassId> = BTreeSet::new();
    let mut enum_constants = Vec::new();
    for &f in &constants {
        let body = bodies
            .get(&f)
            .and_then(|t| subclasses.iter().find(|(_, st)| st == t))
            .map(|(c, _)| *c);
        if let Some(b) = body {
            matched.insert(b);
        }
        let annotations = ast
            .field(f)
            .map(|(_, fa)| fa.annotations.clone())
            .unwrap_or_default();
        enum_constants.push(JEnumConstant {
            field: f,
            args: args.clone(),
            body,
            locals: Vec::new(),
            annotations,
            comments: Vec::new(),
        });
        hide_keys.push(MemberKey::Field(f));
    }
    for key in hide_keys {
        dexrs_idioms::hide::hide(ast, key, HiddenReason::new(HideKind::EnumSupport));
    }
    // Subclasses: matched ones lose their constructors, the others never print.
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
    }
    // <clinit>: drop the statements that build the constants.
    if let Some(m) = clinit {
        let sub_types: BTreeSet<TypeId> = subclasses.iter().map(|(_, t)| *t).collect();
        let values_methods: BTreeSet<MethodId> = ast
            .class(id)
            .map(|k| {
                k.methods()
                    .filter(|x| x.hidden.is_some() && x.kind == MethodKind::Static)
                    .map(|x| x.id)
                    .collect()
            })
            .unwrap_or_default();
        let hidden_fields: BTreeSet<FieldId> = ast
            .class(id)
            .map(|k| {
                k.fields()
                    .filter(|f| f.hidden.is_some())
                    .map(|f| f.id)
                    .collect()
            })
            .unwrap_or_default();
        if let Some(ma) = ast.method_mut(m) {
            if ma.tier <= Tier::Statement {
                ma.body.stmts.retain(|st| {
                    !builds_constants(st, ty, &sub_types, &hidden_fields, &values_methods)
                });
            }
        }
    }
    if clinit_ir.is_none() {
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
}

/// Whether statement `st` of an enum's `<clinit>` builds its constants: it assigns a
/// hidden field, creates the enum or one of its subclasses, or calls a hidden support
/// method.
fn builds_constants(
    st: &Stmt,
    enum_ty: TypeId,
    subs: &BTreeSet<TypeId>,
    hidden_fields: &BTreeSet<FieldId>,
    hidden_methods: &BTreeSet<MethodId>,
) -> bool {
    let mut hit = false;
    dexrs_idioms::walk::for_each_expr(std::slice::from_ref(st), &mut |e| match &e.kind {
        ExprKind::Assign { target, .. } => {
            if let ExprKind::Field { field, .. } = &target.kind {
                if hidden_fields.contains(field) {
                    hit = true;
                }
            }
        }
        ExprKind::New { ty, .. } => {
            if let Some(t) = ty.class_id() {
                if t == enum_ty || subs.contains(&t) {
                    hit = true;
                }
            }
        }
        ExprKind::Call {
            target: dexrs_ir::InvokeTarget::Method(m),
            ..
        } if hidden_methods.contains(m) => hit = true,
        _ => {}
    });
    hit
}

/// The record fallback of class `id`.
fn record_fallback(
    ast: &mut UnitAst,
    id: ClassId,
    r: &crate::driver::RecordShape,
    forced: &mut Vec<(MethodId, String)>,
    cx: &Cx<'_, '_>,
) {
    let s = cx.program.symbols();
    let Some(c) = ast.class(id) else { return };
    let varargs = r
        .canonical
        .and_then(|m| c.method(m))
        .is_some_and(|m| m.access.is_varargs());
    let n = r.components.len();
    let components: Vec<JRecordComponent> = r
        .components
        .iter()
        .enumerate()
        .map(|(i, &f)| {
            let (ty, annotations) = c.field(f).map_or((JType::Null, Vec::new()), |fa| {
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
                    l.name_hint = name;
                }
            }
        } else if tier <= Tier::Statement && calls_super {
            forced.push((m, "class-level fallback: record".to_owned()));
        }
    }
    let Some(c) = ast.class_mut(id) else { return };
    c.kind = JClassKind::Record;
    c.record_components = components;
    for f in &r.components {
        dexrs_idioms::hide::hide(
            ast,
            MemberKey::Field(*f),
            HiddenReason::new(HideKind::RecordSupport),
        );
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
            st.reasons.push(reason.to_owned());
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
