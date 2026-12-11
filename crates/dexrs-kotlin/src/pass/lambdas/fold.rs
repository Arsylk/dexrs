//! Shared creation-site fold and lambda-inlining helpers (`docs/KOTLIN.md` §4.3).
//!
//! [`fold_at_site`] is the crate-internal seam K1 fixed and K3 fills; §4.3's class-lambda
//! row, §4.4's composable-lambda row and K4's suspend-lambda row all call it.

use std::collections::{BTreeMap, BTreeSet};

use dexrs_ast::{
    Body, ElvisDefault, Expr, ExprKind, HiddenReason, HideKind, JBinOp, JType, JTypeArg, KBlock,
    KInit, KotlinHide, LabelId, LambdaBody, Literal, LocalId, LocalRole, MemberAst, MemberKey,
    MethodAst, Stmt, TemplatePart, UnitAst, WhenCond,
};
use dexrs_idioms::{RefKey, UnitFacts, hide, printed_refs_without};
use dexrs_ir::{Fuel, InvokeKind, InvokeTarget};
use dexrs_model::{ClassId, FieldId, MethodId, Prim, Program, TypeId};

use crate::plan::{KotlinPlanned, RuntimeRole};

/// Maximum recursion depth for AST traversals in lambda passes.
pub(crate) const MAX_DEPTH: usize = dexrs_ast::MAX_DEPTH;

/// Retrieves the [`KotlinPlanned`] attachment from `facts`.
#[must_use]
pub(crate) fn kotlin_plan<'a>(facts: &'a UnitFacts<'_>) -> Option<&'a KotlinPlanned> {
    facts
        .plan
        .kotlin()
        .and_then(|k| k.as_any().downcast_ref::<KotlinPlanned>())
}

/// Identifies a `static final` `INSTANCE` field on `class` (same type as `class`), if one
/// exists and is initialised in `<clinit>` without side effects outside creating the singleton.
///
/// Falls back to `facts.ir(clinit.id)` when `<clinit>` dropped to Tier 3/4 (e.g. `no Kotlin form:
/// static initialiser outside an object` on synthetic `Lambda` / `FunctionReferenceImpl` classes).
#[must_use]
pub(crate) fn find_instance_field(
    unit: &UnitAst,
    class: ClassId,
    facts: &UnitFacts<'_>,
) -> Option<FieldId> {
    let c = unit.class(class)?;
    let class_ty = c.ty;
    let field = c.fields().find(|f| {
        f.access.is_static() && f.access.is_final() && f.ty.class_id() == Some(class_ty)
    })?;
    // Verify `<clinit>` only creates `new C(...)` and stores it into `field.id` (or field has
    // an already-folded init of `new C(...)`).
    if let Some(init) = &field.init {
        if matches!(&init.kind, ExprKind::New { ty, body: None, .. } if ty.class_id() == Some(class_ty))
        {
            return Some(field.id);
        }
    }
    let clinit = c
        .methods()
        .find(|m| m.kind == dexrs_ast::MethodKind::StaticInit)?;
    if clinit.has_no_body()
        || matches!(
            clinit.tier,
            dexrs_ast::Tier::Listing | dexrs_ast::Tier::Bytecode
        )
    {
        let ir = facts.ir(clinit.id)?;
        return clinit_ir_stores_new_instance(&ir, class_ty, field.id, facts).then_some(field.id);
    }
    let mut saw_store = false;
    let mut created_local: Option<LocalId> = None;
    for stmt in &clinit.body.stmts {
        match stmt {
            Stmt::Comment(_) | Stmt::Return(None) => {}
            Stmt::Declare {
                local,
                init: Some(val),
            } if created_local.is_none()
                && !saw_store
                && matches!(&val.kind, ExprKind::New { ty, body: None, .. } if ty.class_id() == Some(class_ty)) =>
            {
                created_local = Some(*local);
            }
            Stmt::Expr(e) => {
                if let ExprKind::Assign {
                    target,
                    op: None,
                    value,
                } = &e.kind
                {
                    let stores_self = matches!(
                        &target.kind,
                        ExprKind::Field { obj: None, field: f } if *f == field.id
                    );
                    let creates_self = matches!(
                        &value.kind,
                        ExprKind::New { ty, body: None, .. } if ty.class_id() == Some(class_ty)
                    );
                    let from_local = created_local
                        .is_some_and(|l| matches!(value.kind, ExprKind::Local(x) if x == l));
                    if stores_self && (creates_self || from_local) && !saw_store {
                        saw_store = true;
                        continue;
                    }
                }
                return None;
            }
            _ => return None,
        }
    }
    saw_store.then_some(field.id)
}

/// Checks via IR that `<clinit>` only allocates `new class_ty()`, invokes `class_ty.<init>(..)`,
/// stores it into `field`, and returns.
fn clinit_ir_stores_new_instance(
    ir: &dexrs_ir::MethodIr,
    class_ty: TypeId,
    field: FieldId,
    facts: &UnitFacts<'_>,
) -> bool {
    if ir.blocks.len() != 1 {
        return false;
    }
    let Some(blk) = ir.blocks.first() else {
        return false;
    };
    if !matches!(blk.term, dexrs_ir::Terminator::Return(None)) {
        return false;
    }
    let s = facts.symbols();
    let mut new_val = None;
    let mut saw_init = false;
    let mut saw_put = false;
    for &ii in &blk.insts {
        let Some(inst) = ir.inst(ii) else {
            return false;
        };
        match inst.op {
            dexrs_ir::Op::Const { .. } => {}
            dexrs_ir::Op::NewInstance { ty, dst } if ty == class_ty && new_val.is_none() => {
                new_val = Some(dst);
            }
            dexrs_ir::Op::Invoke {
                kind: InvokeKind::Direct,
                target: InvokeTarget::Method(m),
                args,
                ..
            } if !saw_init => {
                let sym = s.method(m);
                let ops = ir.operands_of(args);
                if sym.class == class_ty
                    && s.get_string(sym.name) == Some("<init>")
                    && ops.first().copied() == new_val
                    && new_val.is_some()
                {
                    saw_init = true;
                } else {
                    return false;
                }
            }
            dexrs_ir::Op::StaticPut {
                field: f, value, ..
            } if f == field && Some(value) == new_val && saw_init && !saw_put => {
                saw_put = true;
            }
            _ => return false,
        }
    }
    saw_put
}

/// Where a creation site lives inside `unit`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum SiteOwner {
    Method {
        class_idx: usize,
        member_idx: usize,
        method_id: MethodId,
    },
    PropGet {
        class_idx: usize,
        prop_idx: usize,
    },
    PropSet {
        class_idx: usize,
        prop_idx: usize,
    },
}

/// Returns a mutable reference to the [`Body`] identified by `owner`.
pub(crate) fn owner_body_mut(unit: &mut UnitAst, owner: SiteOwner) -> Option<&mut Body> {
    match owner {
        SiteOwner::Method {
            class_idx,
            member_idx,
            ..
        } => {
            let MemberAst::Method(m) = unit
                .classes
                .get_mut(class_idx)
                .and_then(|c| c.members.get_mut(member_idx))?
            else {
                return None;
            };
            Some(&mut m.body)
        }
        SiteOwner::PropGet {
            class_idx,
            prop_idx,
        } => unit
            .classes
            .get_mut(class_idx)
            .and_then(|c| c.kotlin.as_deref_mut())
            .and_then(|k| k.properties.get_mut(prop_idx))
            .and_then(|p| p.get_body.as_mut()),
        SiteOwner::PropSet {
            class_idx,
            prop_idx,
        } => unit
            .classes
            .get_mut(class_idx)
            .and_then(|c| c.kotlin.as_deref_mut())
            .and_then(|k| k.properties.get_mut(prop_idx))
            .and_then(|p| p.set_body.as_mut()),
    }
}

/// Counts occurrences of `new class_ty(..)` or `class_ty.instance_field` in `stmts`, and checks
/// whether any other reference to `class_ty` appears outside those creation/INSTANCE sites.
struct SiteScan<'a> {
    class_ty: TypeId,
    instance_field: Option<FieldId>,
    symbols: &'a dexrs_model::Symbols,
    sites: usize,
    other_refs: bool,
    depth_exceeded: bool,
}

impl<'a> SiteScan<'a> {
    fn new(
        class_ty: TypeId,
        instance_field: Option<FieldId>,
        symbols: &'a dexrs_model::Symbols,
    ) -> Self {
        Self {
            class_ty,
            instance_field,
            symbols,
            sites: 0,
            other_refs: false,
            depth_exceeded: false,
        }
    }

    fn is_site(&self, e: &Expr) -> bool {
        match &e.kind {
            ExprKind::New {
                ty,
                outer: None,
                body: None,
                ..
            } => ty.class_id() == Some(self.class_ty),
            ExprKind::Field { obj: None, field } => self.instance_field == Some(*field),
            _ => false,
        }
    }

    fn visit_stmts(&mut self, stmts: &[Stmt], depth: usize) {
        if depth >= MAX_DEPTH {
            self.depth_exceeded = true;
            return;
        }
        for s in stmts {
            s.for_each_expr(|e| self.visit_expr(e, depth + 1));
            for list in s.child_lists() {
                self.visit_stmts(list, depth + 1);
            }
        }
    }

    fn visit_block(&mut self, b: &KBlock, depth: usize) {
        if depth >= MAX_DEPTH {
            self.depth_exceeded = true;
            return;
        }
        self.visit_stmts(&b.stmts, depth + 1);
        if let Some(v) = &b.value {
            self.visit_expr(v, depth + 1);
        }
    }

    fn visit_expr(&mut self, e: &Expr, depth: usize) {
        if depth >= MAX_DEPTH {
            self.depth_exceeded = true;
            return;
        }
        if self.is_site(e) {
            self.sites = self.sites.saturating_add(1);
            if let ExprKind::New { args, .. } = &e.kind {
                for a in args {
                    self.visit_expr(a, depth + 1);
                }
            }
            return;
        }
        // Check for other references to `self.class_ty` (casts, instanceof, class literals,
        // member calls/field reads on `self.class_ty`, callable refs, etc.).
        match &e.kind {
            ExprKind::Cast { ty, .. }
            | ExprKind::InstanceOf { ty, .. }
            | ExprKind::ClassLit(ty)
            | ExprKind::New { ty, .. }
            | ExprKind::NewArray { ty, .. } => {
                if ty_mentions(ty, self.class_ty) {
                    self.other_refs = true;
                }
            }
            ExprKind::SafeCast { ty, .. } => {
                if ty_mentions(&ty.ty, self.class_ty) {
                    self.other_refs = true;
                }
            }
            ExprKind::ObjectRef(t) if *t == self.class_ty => {
                self.other_refs = true;
            }
            ExprKind::Call {
                target: InvokeTarget::Method(m),
                ..
            } => {
                if self
                    .symbols
                    .get_method(*m)
                    .is_some_and(|s| s.class == self.class_ty)
                {
                    self.other_refs = true;
                }
            }
            ExprKind::KCall(k) => {
                if self
                    .symbols
                    .get_method(k.target)
                    .is_some_and(|s| s.class == self.class_ty)
                {
                    self.other_refs = true;
                }
            }
            ExprKind::Field { field, .. } => {
                if self
                    .symbols
                    .get_field(*field)
                    .is_some_and(|s| s.class == self.class_ty)
                {
                    self.other_refs = true;
                }
            }
            ExprKind::CallableRef { target, .. } => {
                let hits = match target {
                    dexrs_ast::RefTarget::Method(m) | dexrs_ast::RefTarget::Ctor(m) => self
                        .symbols
                        .get_method(*m)
                        .is_some_and(|s| s.class == self.class_ty),
                    dexrs_ast::RefTarget::Property(dexrs_ast::PropRef::JavaGetter { get, set }) => {
                        self.symbols
                            .get_method(*get)
                            .is_some_and(|s| s.class == self.class_ty)
                            || set.is_some_and(|sm| {
                                self.symbols
                                    .get_method(sm)
                                    .is_some_and(|s| s.class == self.class_ty)
                            })
                    }
                    dexrs_ast::RefTarget::Property(dexrs_ast::PropRef::Kotlin(_)) => false,
                };
                if hits {
                    self.other_refs = true;
                }
            }
            _ => {}
        }
        e.for_each_child(|c| self.visit_expr(c, depth + 1));
        e.for_each_block(|b| self.visit_block(b, depth + 1));
        if let ExprKind::Lambda {
            body: LambdaBody::Block(stmts),
            ..
        } = &e.kind
        {
            self.visit_stmts(stmts, depth + 1);
        }
    }
}

pub(crate) fn ty_mentions(ty: &JType, target: TypeId) -> bool {
    ty_mentions_depth(ty, target, 0)
}

fn ty_mentions_depth(ty: &JType, target: TypeId, depth: usize) -> bool {
    if depth >= MAX_DEPTH {
        return true;
    }
    match ty {
        JType::Class { ty: t, outer, args } => {
            *t == target
                || outer
                    .as_deref()
                    .is_some_and(|o| ty_mentions_depth(o, target, depth + 1))
                || args.iter().any(|a| match a {
                    JTypeArg::Type(inner) | JTypeArg::Extends(inner) | JTypeArg::Super(inner) => {
                        ty_mentions_depth(inner, target, depth + 1)
                    }
                    JTypeArg::Any => false,
                })
        }
        JType::Array(elem) => ty_mentions_depth(elem, target, depth + 1),
        _ => false,
    }
}

/// Per-candidate summary collected by [`UnitSiteIndex`] in a single `O(S)` pass over `unit`.
#[derive(Clone, Debug, Default)]
pub(crate) struct IndexedSites {
    pub sites: usize,
    pub instance_reads: usize,
    pub first_owner: Option<SiteOwner>,
    pub other_refs: bool,
    pub depth_exceeded: bool,
}

/// Pre-indexed creation/`INSTANCE` sites and remaining-reference flags for a batch of candidate
/// lambda classes in one `UnitAst`, avoiding `O(N * S)` rescans in `ClassLambdaPass`.
pub(crate) struct UnitSiteIndex {
    entries: BTreeMap<ClassId, IndexedSites>,
}

impl UnitSiteIndex {
    pub(crate) fn build(
        unit: &UnitAst,
        facts: &UnitFacts<'_>,
        candidates: &[(ClassId, TypeId, Option<FieldId>)],
    ) -> Self {
        let mut by_ty: BTreeMap<TypeId, ClassId> = BTreeMap::new();
        let mut by_inst_field: BTreeMap<FieldId, ClassId> = BTreeMap::new();
        let mut entries: BTreeMap<ClassId, IndexedSites> = BTreeMap::new();
        for &(cid, ty, inst_f) in candidates {
            by_ty.insert(ty, cid);
            if let Some(f) = inst_f {
                by_inst_field.insert(f, cid);
            }
            entries.insert(cid, IndexedSites::default());
        }
        if entries.is_empty() {
            return Self { entries };
        }

        let symbols = facts.symbols();
        for (ci, c) in unit.classes.iter().enumerate() {
            if c.hidden.is_some() {
                continue;
            }
            let skip_cid = c.id;
            // Non-body references (class headers, fields, enum constants, Kotlin decls).
            let mut non_body = MultiSiteScan {
                by_ty: &by_ty,
                by_inst_field: &by_inst_field,
                symbols,
                skip_cid,
                owner: None,
                entries: &mut entries,
            };
            if let Some(sup) = &c.superclass {
                non_body.visit_jtype(sup, 0);
            }
            for t in c.interfaces.iter().chain(c.permits.iter()) {
                non_body.visit_jtype(t, 0);
            }
            for ec in &c.enum_constants {
                for a in &ec.args {
                    non_body.visit_expr(a, 0);
                }
            }
            for (_, ec) in &c.named_enum_constants {
                for a in &ec.args {
                    non_body.visit_expr(a, 0);
                }
            }
            for member in &c.members {
                match member {
                    MemberAst::Field(f) if f.hidden.is_none() => {
                        non_body.visit_jtype(&f.ty, 0);
                        if let Some(init) = &f.init {
                            non_body.visit_expr(init, 0);
                        }
                    }
                    MemberAst::Method(m) if m.hidden.is_none() => {
                        non_body.visit_jtype(&m.ret, 0);
                        for p in &m.params {
                            if let Some(d) = m.body.local(p.local) {
                                non_body.visit_jtype(&d.ty, 0);
                            }
                        }
                        if let Some(km) = &m.kotlin {
                            for p in &km.params {
                                if let Some(d) = &p.default {
                                    non_body.visit_expr(d, 0);
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
            if let Some(kd) = &c.kotlin {
                if let Some(p) = &kd.primary {
                    for param in &p.params {
                        if let Some(d) = &param.default {
                            non_body.visit_expr(d, 0);
                        }
                    }
                    if let Some(del) = &p.delegation {
                        for e in del {
                            non_body.visit_expr(e, 0);
                        }
                    }
                }
                for prop in &kd.properties {
                    non_body.visit_jtype(&prop.ty.ty, 0);
                    if let Some(e) = &prop.init {
                        non_body.visit_expr(e, 0);
                    }
                    if let Some(e) = &prop.delegate {
                        non_body.visit_expr(e, 0);
                    }
                }
                for init in &kd.init_order {
                    if let KInit::Block(stmts) = init {
                        non_body.visit_stmts(stmts, 0);
                    }
                }
            }

            // Method bodies.
            for (mi, member) in c.members.iter().enumerate() {
                let MemberAst::Method(m) = member else {
                    continue;
                };
                if m.hidden.is_some() {
                    continue;
                }
                let owner = SiteOwner::Method {
                    class_idx: ci,
                    member_idx: mi,
                    method_id: m.id,
                };
                let mut scan = MultiSiteScan {
                    by_ty: &by_ty,
                    by_inst_field: &by_inst_field,
                    symbols,
                    skip_cid,
                    owner: Some(owner),
                    entries: &mut entries,
                };
                scan.visit_stmts(&m.body.stmts, 0);
            }

            // Property custom accessor bodies.
            if let Some(kd) = &c.kotlin {
                for (pi, prop) in kd.properties.iter().enumerate() {
                    if let Some(b) = &prop.get_body {
                        let owner = SiteOwner::PropGet {
                            class_idx: ci,
                            prop_idx: pi,
                        };
                        let mut scan = MultiSiteScan {
                            by_ty: &by_ty,
                            by_inst_field: &by_inst_field,
                            symbols,
                            skip_cid,
                            owner: Some(owner),
                            entries: &mut entries,
                        };
                        scan.visit_stmts(&b.stmts, 0);
                    }
                    if let Some(b) = &prop.set_body {
                        let owner = SiteOwner::PropSet {
                            class_idx: ci,
                            prop_idx: pi,
                        };
                        let mut scan = MultiSiteScan {
                            by_ty: &by_ty,
                            by_inst_field: &by_inst_field,
                            symbols,
                            skip_cid,
                            owner: Some(owner),
                            entries: &mut entries,
                        };
                        scan.visit_stmts(&b.stmts, 0);
                    }
                }
            }
        }

        Self { entries }
    }

    pub(crate) fn get(&self, cid: ClassId) -> Option<&IndexedSites> {
        self.entries.get(&cid)
    }
}

struct MultiSiteScan<'a> {
    by_ty: &'a BTreeMap<TypeId, ClassId>,
    by_inst_field: &'a BTreeMap<FieldId, ClassId>,
    symbols: &'a dexrs_model::Symbols,
    skip_cid: ClassId,
    owner: Option<SiteOwner>,
    entries: &'a mut BTreeMap<ClassId, IndexedSites>,
}

impl MultiSiteScan<'_> {
    fn mark_other_ty(&mut self, ty: TypeId) {
        if let Some(&cid) = self.by_ty.get(&ty) {
            if cid != self.skip_cid {
                if let Some(e) = self.entries.get_mut(&cid) {
                    e.other_refs = true;
                }
            }
        }
    }

    fn visit_jtype(&mut self, ty: &JType, depth: usize) {
        if depth >= MAX_DEPTH {
            for e in self.entries.values_mut() {
                e.depth_exceeded = true;
            }
            return;
        }
        match ty {
            JType::Class { ty: t, outer, args } => {
                self.mark_other_ty(*t);
                if let Some(o) = outer {
                    self.visit_jtype(o, depth + 1);
                }
                for a in args {
                    match a {
                        JTypeArg::Type(inner)
                        | JTypeArg::Extends(inner)
                        | JTypeArg::Super(inner) => self.visit_jtype(inner, depth + 1),
                        JTypeArg::Any => {}
                    }
                }
            }
            JType::Array(elem) => self.visit_jtype(elem, depth + 1),
            _ => {}
        }
    }

    fn visit_stmts(&mut self, stmts: &[Stmt], depth: usize) {
        if depth >= MAX_DEPTH {
            for e in self.entries.values_mut() {
                e.depth_exceeded = true;
            }
            return;
        }
        for s in stmts {
            s.for_each_expr(|e| self.visit_expr(e, depth + 1));
            for list in s.child_lists() {
                self.visit_stmts(list, depth + 1);
            }
        }
    }

    fn visit_block(&mut self, b: &KBlock, depth: usize) {
        if depth >= MAX_DEPTH {
            for e in self.entries.values_mut() {
                e.depth_exceeded = true;
            }
            return;
        }
        self.visit_stmts(&b.stmts, depth + 1);
        if let Some(v) = &b.value {
            self.visit_expr(v, depth + 1);
        }
    }

    fn visit_expr(&mut self, e: &Expr, depth: usize) {
        if depth >= MAX_DEPTH {
            for entry in self.entries.values_mut() {
                entry.depth_exceeded = true;
            }
            return;
        }
        match &e.kind {
            ExprKind::New {
                ty,
                outer: None,
                args,
                body: None,
                ..
            } => {
                if let Some(t) = ty.class_id() {
                    if let Some(&cid) = self.by_ty.get(&t) {
                        if cid != self.skip_cid {
                            if let Some(entry) = self.entries.get_mut(&cid) {
                                if let Some(owner) = self.owner {
                                    entry.sites = entry.sites.saturating_add(1);
                                    if entry.first_owner.is_none() {
                                        entry.first_owner = Some(owner);
                                    }
                                } else {
                                    entry.other_refs = true;
                                }
                            }
                            for a in args {
                                self.visit_expr(a, depth + 1);
                            }
                            return;
                        }
                    }
                }
                self.visit_jtype(ty, depth + 1);
            }
            ExprKind::Field { obj: None, field } => {
                if let Some(&cid) = self.by_inst_field.get(field) {
                    if cid != self.skip_cid {
                        if let Some(entry) = self.entries.get_mut(&cid) {
                            entry.instance_reads = entry.instance_reads.saturating_add(1);
                            if let Some(owner) = self.owner {
                                entry.sites = entry.sites.saturating_add(1);
                                if entry.first_owner.is_none() {
                                    entry.first_owner = Some(owner);
                                }
                            } else {
                                entry.other_refs = true;
                            }
                        }
                        return;
                    }
                }
                if let Some(f) = self.symbols.get_field(*field) {
                    self.mark_other_ty(f.class);
                }
            }
            ExprKind::Field { field, .. } => {
                if let Some(f) = self.symbols.get_field(*field) {
                    self.mark_other_ty(f.class);
                }
            }
            ExprKind::Cast { ty, .. }
            | ExprKind::InstanceOf { ty, .. }
            | ExprKind::ClassLit(ty)
            | ExprKind::New { ty, .. }
            | ExprKind::NewArray { ty, .. } => {
                self.visit_jtype(ty, depth + 1);
            }
            ExprKind::SafeCast { ty, .. } => {
                self.visit_jtype(&ty.ty, depth + 1);
            }
            ExprKind::ObjectRef(t) => {
                self.mark_other_ty(*t);
            }
            ExprKind::Call {
                target: InvokeTarget::Method(m),
                ..
            } => {
                if let Some(s) = self.symbols.get_method(*m) {
                    self.mark_other_ty(s.class);
                }
            }
            ExprKind::KCall(k) => {
                if let Some(s) = self.symbols.get_method(k.target) {
                    self.mark_other_ty(s.class);
                }
            }
            ExprKind::CallableRef { target, .. } => match target {
                dexrs_ast::RefTarget::Method(m) | dexrs_ast::RefTarget::Ctor(m) => {
                    if let Some(s) = self.symbols.get_method(*m) {
                        self.mark_other_ty(s.class);
                    }
                }
                dexrs_ast::RefTarget::Property(dexrs_ast::PropRef::JavaGetter { get, set }) => {
                    if let Some(s) = self.symbols.get_method(*get) {
                        self.mark_other_ty(s.class);
                    }
                    if let Some(sm) = set {
                        if let Some(s) = self.symbols.get_method(*sm) {
                            self.mark_other_ty(s.class);
                        }
                    }
                }
                dexrs_ast::RefTarget::Property(dexrs_ast::PropRef::Kotlin(_)) => {}
            },
            _ => {}
        }
        e.for_each_child(|c| self.visit_expr(c, depth + 1));
        e.for_each_block(|b| self.visit_block(b, depth + 1));
        if let ExprKind::Lambda {
            body: LambdaBody::Block(stmts),
            ..
        } = &e.kind
        {
            self.visit_stmts(stmts, depth + 1);
        }
    }
}

/// Folds a single-site class at an already-indexed [`SiteOwner`] without rescanning `unit` or
/// running `printed_refs_without` per class. Caller is responsible for verifying no external
/// references remain (and rolling back `owner`'s [`Body`] on failure).
pub(crate) fn fold_at_indexed_owner(
    unit: &mut UnitAst,
    class: ClassId,
    class_ty: TypeId,
    instance_field: Option<FieldId>,
    owner: SiteOwner,
    make: impl FnOnce(&mut Body, &[Expr]) -> Option<Expr>,
) -> bool {
    let Some(body_mut) = owner_body_mut(unit, owner) else {
        return false;
    };
    let Some(captures) = find_first_site_captures(&body_mut.stmts, class_ty, instance_field, 0)
    else {
        return false;
    };
    let saved_body = body_mut.clone();
    let Some(replacement) = make(body_mut, &captures) else {
        *body_mut = saved_body;
        return false;
    };
    let rep_ty = replacement.ty.clone();
    if !replace_first_site(
        &mut body_mut.stmts,
        class_ty,
        instance_field,
        replacement,
        0,
    ) {
        *body_mut = saved_body;
        return false;
    }
    for decl in &mut body_mut.locals {
        if decl.ty.class_id() == Some(class_ty) {
            decl.ty = rep_ty.clone();
            if let Some(kl) = &mut decl.kotlin {
                if kl.ty.ty.class_id() == Some(class_ty) {
                    kl.ty.ty = rep_ty.clone();
                }
            }
        }
    }
    let _ = class;
    true
}

/// Folds a single-site lambda or suspend-lambda `class` at its creation site (`new C(captures)`
/// or `C.INSTANCE`) in `unit` (`docs/KOTLIN.md` §4.3), calling `make` with the enclosing
/// method's [`Body`] and the capture expressions to build the replacement expression and hiding
/// `class` with `hide`.
#[must_use]
pub(crate) fn fold_at_site(
    unit: &mut UnitAst,
    facts: &UnitFacts<'_>,
    class: ClassId,
    hide_kind: KotlinHide,
    make: impl FnOnce(&mut Body, &[Expr]) -> Option<Expr>,
    fuel: &mut Fuel,
) -> bool {
    if fuel.consume(1).is_err() {
        return false;
    }
    let Some(class_ast) = unit.class(class) else {
        return false;
    };
    if class_ast.hidden.is_some() {
        return false;
    }
    let class_ty = class_ast.ty;
    if !facts.all_refs_in_unit(RefKey::Class(class_ty)) {
        return false;
    }
    let instance_field = find_instance_field(unit, class, facts);

    // Scan every printed class/member outside `class` to verify exactly ONE creation/INSTANCE
    // site exists and no other reference to `class_ty` exists in bodies/initialisers.
    let mut total_sites = 0usize;
    let mut found_owner: Option<SiteOwner> = None;

    for (ci, c) in unit.classes.iter().enumerate() {
        if c.id == class || c.hidden.is_some() {
            continue;
        }
        // Check non-body expressions (field inits, enum args, class-level inits) for refs:
        // if any site or ref lives outside a `Body`, refuse (cannot pass `&mut Body` to `make`).
        let mut non_body = SiteScan::new(class_ty, instance_field, facts.symbols());
        for ec in &c.enum_constants {
            for a in &ec.args {
                non_body.visit_expr(a, 0);
            }
        }
        for (_, ec) in &c.named_enum_constants {
            for a in &ec.args {
                non_body.visit_expr(a, 0);
            }
        }
        for member in &c.members {
            if let MemberAst::Field(f) = member {
                if f.hidden.is_none() {
                    if let Some(init) = &f.init {
                        non_body.visit_expr(init, 0);
                    }
                }
            }
        }
        if let Some(kd) = &c.kotlin {
            if let Some(p) = &kd.primary {
                for param in &p.params {
                    if let Some(d) = &param.default {
                        non_body.visit_expr(d, 0);
                    }
                }
                if let Some(del) = &p.delegation {
                    for e in del {
                        non_body.visit_expr(e, 0);
                    }
                }
            }
            for prop in &kd.properties {
                if let Some(e) = &prop.init {
                    non_body.visit_expr(e, 0);
                }
                if let Some(e) = &prop.delegate {
                    non_body.visit_expr(e, 0);
                }
            }
            for init in &kd.init_order {
                if let KInit::Block(stmts) = init {
                    non_body.visit_stmts(stmts, 0);
                }
            }
        }
        if non_body.sites > 0 || non_body.other_refs || non_body.depth_exceeded {
            return false;
        }

        // Check method bodies.
        for (mi, member) in c.members.iter().enumerate() {
            let MemberAst::Method(m) = member else {
                continue;
            };
            if m.hidden.is_some() {
                continue;
            }
            // Check parameter defaults (not inside `m.body.stmts`).
            if let Some(km) = &m.kotlin {
                let mut def_scan = SiteScan::new(class_ty, instance_field, facts.symbols());
                for p in &km.params {
                    if let Some(d) = &p.default {
                        def_scan.visit_expr(d, 0);
                    }
                }
                if def_scan.sites > 0 || def_scan.other_refs || def_scan.depth_exceeded {
                    return false;
                }
            }
            let mut scan = SiteScan::new(class_ty, instance_field, facts.symbols());
            scan.visit_stmts(&m.body.stmts, 0);
            if scan.other_refs || scan.depth_exceeded {
                return false;
            }
            if scan.sites > 0 {
                total_sites = total_sites.saturating_add(scan.sites);
                if total_sites > 1 {
                    return false;
                }
                found_owner = Some(SiteOwner::Method {
                    class_idx: ci,
                    member_idx: mi,
                    method_id: m.id,
                });
            }
        }

        // Check property custom accessor bodies.
        if let Some(kd) = &c.kotlin {
            for (pi, prop) in kd.properties.iter().enumerate() {
                if let Some(b) = &prop.get_body {
                    let mut scan = SiteScan::new(class_ty, instance_field, facts.symbols());
                    scan.visit_stmts(&b.stmts, 0);
                    if scan.other_refs || scan.depth_exceeded {
                        return false;
                    }
                    if scan.sites > 0 {
                        total_sites = total_sites.saturating_add(scan.sites);
                        if total_sites > 1 {
                            return false;
                        }
                        found_owner = Some(SiteOwner::PropGet {
                            class_idx: ci,
                            prop_idx: pi,
                        });
                    }
                }
                if let Some(b) = &prop.set_body {
                    let mut scan = SiteScan::new(class_ty, instance_field, facts.symbols());
                    scan.visit_stmts(&b.stmts, 0);
                    if scan.other_refs || scan.depth_exceeded {
                        return false;
                    }
                    if scan.sites > 0 {
                        total_sites = total_sites.saturating_add(scan.sites);
                        if total_sites > 1 {
                            return false;
                        }
                        found_owner = Some(SiteOwner::PropSet {
                            class_idx: ci,
                            prop_idx: pi,
                        });
                    }
                }
            }
        }
    }

    if total_sites != 1 {
        return false;
    }
    let Some(owner) = found_owner else {
        return false;
    };

    // Snapshot the enclosing body before mutating so any failure (including remaining printed
    // references or `printed_refs_without` truncation) leaves the AST completely untouched.
    let saved_body = {
        let Some(body_mut) = owner_body_mut(unit, owner) else {
            return false;
        };
        let Some(captures) = find_first_site_captures(&body_mut.stmts, class_ty, instance_field, 0)
        else {
            return false;
        };
        let saved = body_mut.clone();
        let Some(replacement) = make(body_mut, &captures) else {
            *body_mut = saved;
            return false;
        };
        let rep_ty = replacement.ty.clone();
        if !replace_first_site(
            &mut body_mut.stmts,
            class_ty,
            instance_field,
            replacement,
            0,
        ) {
            *body_mut = saved;
            return false;
        }
        // Retype any local in the enclosing body whose declared type was the folded lambda class
        // (e.g. `Holder$0 v0 = new Holder$0(this);`) to the replacement's interface type so the
        // hidden lambda class is no longer referenced by `body.locals`!
        for decl in &mut body_mut.locals {
            if decl.ty.class_id() == Some(class_ty) {
                decl.ty = rep_ty.clone();
                if let Some(kl) = &mut decl.kotlin {
                    if kl.ty.ty.class_id() == Some(class_ty) {
                        kl.ty.ty = rep_ty.clone();
                    }
                }
            }
        }
        saved
    };

    // Verify no remaining printed references to `class` exist in `unit` before hiding.
    let refs = printed_refs_without(unit, facts.symbols(), MemberKey::Class(class));
    if refs.truncated || refs.refers_to(unit, MemberKey::Class(class)) {
        if let Some(body_mut) = owner_body_mut(unit, owner) {
            *body_mut = saved_body;
        }
        return false;
    }

    let reason = match owner {
        SiteOwner::Method { method_id, .. } => {
            HiddenReason::absorbed(HideKind::Kotlin(hide_kind), MemberKey::Method(method_id))
        }
        SiteOwner::PropGet { .. } | SiteOwner::PropSet { .. } => {
            HiddenReason::new(HideKind::Kotlin(hide_kind))
        }
    };
    if !hide::hide(unit, MemberKey::Class(class), reason) {
        if let Some(body_mut) = owner_body_mut(unit, owner) {
            *body_mut = saved_body;
        }
        return false;
    }
    true
}

fn find_first_site_captures(
    stmts: &[Stmt],
    class_ty: TypeId,
    instance_field: Option<FieldId>,
    depth: usize,
) -> Option<Vec<Expr>> {
    if depth >= MAX_DEPTH {
        return None;
    }
    for s in stmts {
        let mut found = None;
        s.for_each_expr(|e| {
            if found.is_none() {
                found = find_first_site_captures_expr(e, class_ty, instance_field, depth + 1);
            }
        });
        if found.is_some() {
            return found;
        }
        for list in s.child_lists() {
            if let Some(c) = find_first_site_captures(list, class_ty, instance_field, depth + 1) {
                return Some(c);
            }
        }
    }
    None
}

fn find_first_site_captures_block(
    b: &KBlock,
    class_ty: TypeId,
    instance_field: Option<FieldId>,
    depth: usize,
) -> Option<Vec<Expr>> {
    if depth >= MAX_DEPTH {
        return None;
    }
    if let Some(c) = find_first_site_captures(&b.stmts, class_ty, instance_field, depth + 1) {
        return Some(c);
    }
    b.value
        .as_deref()
        .and_then(|v| find_first_site_captures_expr(v, class_ty, instance_field, depth + 1))
}

fn find_first_site_captures_expr(
    e: &Expr,
    class_ty: TypeId,
    instance_field: Option<FieldId>,
    depth: usize,
) -> Option<Vec<Expr>> {
    if depth >= MAX_DEPTH {
        return None;
    }
    match &e.kind {
        ExprKind::New {
            ty,
            outer: None,
            args,
            body: None,
            ..
        } if ty.class_id() == Some(class_ty) => return Some(args.clone()),
        ExprKind::Field { obj: None, field } if instance_field == Some(*field) => {
            return Some(Vec::new());
        }
        _ => {}
    }
    let mut found = None;
    e.for_each_child(|c| {
        if found.is_none() {
            found = find_first_site_captures_expr(c, class_ty, instance_field, depth + 1);
        }
    });
    if found.is_some() {
        return found;
    }
    e.for_each_block(|b| {
        if found.is_none() {
            found = find_first_site_captures_block(b, class_ty, instance_field, depth + 1);
        }
    });
    if found.is_some() {
        return found;
    }
    if let ExprKind::Lambda {
        body: LambdaBody::Block(stmts),
        ..
    } = &e.kind
    {
        return find_first_site_captures(stmts, class_ty, instance_field, depth + 1);
    }
    None
}

fn replace_first_site(
    stmts: &mut [Stmt],
    class_ty: TypeId,
    instance_field: Option<FieldId>,
    replacement: Expr,
    depth: usize,
) -> bool {
    let mut slot = Some(replacement);
    replace_first_site_stmts(stmts, class_ty, instance_field, &mut slot, depth);
    slot.is_none()
}

fn replace_first_site_stmts(
    stmts: &mut [Stmt],
    class_ty: TypeId,
    instance_field: Option<FieldId>,
    slot: &mut Option<Expr>,
    depth: usize,
) {
    if depth >= MAX_DEPTH || slot.is_none() {
        return;
    }
    for s in stmts {
        if slot.is_none() {
            return;
        }
        visit_stmt_exprs_mut(s, &mut |e| {
            replace_first_site_expr(e, class_ty, instance_field, slot, depth + 1);
        });
        if slot.is_none() {
            return;
        }
        visit_stmt_children_mut(s, &mut |list| {
            replace_first_site_stmts(list, class_ty, instance_field, slot, depth + 1);
        });
    }
}

fn replace_first_site_block(
    b: &mut KBlock,
    class_ty: TypeId,
    instance_field: Option<FieldId>,
    slot: &mut Option<Expr>,
    depth: usize,
) {
    if depth >= MAX_DEPTH || slot.is_none() {
        return;
    }
    replace_first_site_stmts(&mut b.stmts, class_ty, instance_field, slot, depth + 1);
    if let Some(v) = &mut b.value {
        replace_first_site_expr(v, class_ty, instance_field, slot, depth + 1);
    }
}

fn replace_first_site_expr(
    e: &mut Expr,
    class_ty: TypeId,
    instance_field: Option<FieldId>,
    slot: &mut Option<Expr>,
    depth: usize,
) {
    if depth >= MAX_DEPTH || slot.is_none() {
        return;
    }
    let is_match = match &e.kind {
        ExprKind::New {
            ty,
            outer: None,
            body: None,
            ..
        } => ty.class_id() == Some(class_ty),
        ExprKind::Field { obj: None, field } => instance_field == Some(*field),
        _ => false,
    };
    if is_match {
        if let Some(mut rep) = slot.take() {
            if rep.prov.is_none() {
                rep.prov = e.prov;
            }
            *e = rep;
        }
        return;
    }
    for_each_expr_child_mut(e, &mut |child| match child {
        ChildMut::Expr(c) => replace_first_site_expr(c, class_ty, instance_field, slot, depth + 1),
        ChildMut::Block(b) => {
            replace_first_site_block(b, class_ty, instance_field, slot, depth + 1);
        }
        ChildMut::Stmts(stmts) => {
            replace_first_site_stmts(stmts, class_ty, instance_field, slot, depth + 1);
        }
    });
}

/// Visits direct expressions inside statement `s` mutably (not recursing into child statement
/// lists).
pub(crate) fn visit_stmt_exprs_mut(s: &mut Stmt, f: &mut dyn FnMut(&mut Expr)) {
    match s {
        Stmt::Expr(e)
        | Stmt::Throw(e)
        | Stmt::Return(Some(e))
        | Stmt::Declare { init: Some(e), .. } => f(e),
        Stmt::If { cond, .. } | Stmt::While { cond, .. } | Stmt::DoWhile { cond, .. } => f(cond),
        Stmt::For { cond, update, .. } => {
            if let Some(c) = cond {
                f(c);
            }
            for u in update {
                f(u);
            }
        }
        Stmt::ForEach { iter, .. } => f(iter),
        Stmt::ForIn { range, .. } => f(range),
        Stmt::Switch { subject, .. } => f(subject),
        Stmt::Try { resources, .. } => {
            for r in resources {
                if let Some(init) = &mut r.init {
                    f(init);
                }
            }
        }
        Stmt::Synchronized { lock, .. } => f(lock),
        Stmt::Assert { cond, message } => {
            f(cond);
            if let Some(m) = message {
                f(m);
            }
        }
        Stmt::Monitor { obj, .. } => f(obj),
        Stmt::CtorCall { outer, args, .. } => {
            if let Some(o) = outer {
                f(o);
            }
            for a in args {
                f(a);
            }
        }
        Stmt::ComposeKey { keys, .. } => {
            for k in keys {
                f(k);
            }
        }
        Stmt::Labeled { stmt, .. } => visit_stmt_exprs_mut(stmt, f),
        Stmt::Declare { init: None, .. }
        | Stmt::Return(None)
        | Stmt::Break(_)
        | Stmt::Continue(_)
        | Stmt::Nested(_)
        | Stmt::LocalClass(_)
        | Stmt::Comment(_) => {}
    }
}

/// Visits direct child statement lists of `s` mutably.
pub(crate) fn visit_stmt_children_mut(s: &mut Stmt, f: &mut dyn FnMut(&mut Vec<Stmt>)) {
    match s {
        Stmt::Nested(stmts)
        | Stmt::While { body: stmts, .. }
        | Stmt::DoWhile { body: stmts, .. }
        | Stmt::ForEach { body: stmts, .. }
        | Stmt::ForIn { body: stmts, .. }
        | Stmt::Synchronized { body: stmts, .. }
        | Stmt::ComposeKey { body: stmts, .. } => f(stmts),
        Stmt::Labeled { stmt, .. } => visit_stmt_children_mut(stmt, f),
        Stmt::For { init, body, .. } => {
            f(init);
            f(body);
        }
        Stmt::If { then, else_, .. } => {
            f(then);
            f(else_);
        }
        Stmt::Switch { cases, .. } => {
            for c in cases {
                f(&mut c.body);
            }
        }
        Stmt::Try {
            body,
            catches,
            finally,
            ..
        } => {
            f(body);
            for c in catches {
                f(&mut c.body);
            }
            if let Some(fin) = finally {
                f(fin);
            }
        }
        _ => {}
    }
}

/// A direct mutable child of an [`Expr`].
pub(crate) enum ChildMut<'a> {
    /// A child expression.
    Expr(&'a mut Expr),
    /// A child Kotlin block.
    Block(&'a mut KBlock),
    /// A child statement list (of `ExprKind::Lambda` or `ExprKind::TryExpr::finally`).
    Stmts(&'a mut Vec<Stmt>),
}

/// Visits every direct mutable child of `e` through one callback `f` (avoids multiple
/// simultaneous `&mut` closure borrows).
pub(crate) fn for_each_expr_child_mut(e: &mut Expr, f: &mut dyn FnMut(ChildMut<'_>)) {
    match &mut e.kind {
        ExprKind::Unary { e, .. }
        | ExprKind::Cast { e, .. }
        | ExprKind::InstanceOf { e, .. }
        | ExprKind::ArrayLength(e)
        | ExprKind::NotNull(e)
        | ExprKind::SafeCast { e, .. }
        | ExprKind::NotNullCast { e, .. }
        | ExprKind::LocalDelegate(e)
        | ExprKind::Spread(e)
        | ExprKind::ComposeConsume { local: e, .. } => f(ChildMut::Expr(e)),
        ExprKind::Binary { l, r, .. } | ExprKind::StructEq { l, r, .. } => {
            f(ChildMut::Expr(l));
            f(ChildMut::Expr(r));
        }
        ExprKind::Assign { target, value, .. } => {
            f(ChildMut::Expr(target));
            f(ChildMut::Expr(value));
        }
        ExprKind::Cond { c, t, e } => {
            f(ChildMut::Expr(c));
            f(ChildMut::Expr(t));
            f(ChildMut::Expr(e));
        }
        ExprKind::Field { obj, .. } => {
            if let Some(o) = obj {
                f(ChildMut::Expr(o));
            }
        }
        ExprKind::ArrayIndex { arr, idx } => {
            f(ChildMut::Expr(arr));
            f(ChildMut::Expr(idx));
        }
        ExprKind::Call { recv, args, .. }
        | ExprKind::SynthCall { recv, args, .. }
        | ExprKind::ExternCall { recv, args, .. } => {
            if let Some(r) = recv {
                f(ChildMut::Expr(r));
            }
            for a in args {
                f(ChildMut::Expr(a));
            }
        }
        ExprKind::New { outer, args, .. } => {
            if let Some(o) = outer {
                f(ChildMut::Expr(o));
            }
            for a in args {
                f(ChildMut::Expr(a));
            }
        }
        ExprKind::NewArray { dims, init, .. } => {
            for d in dims {
                f(ChildMut::Expr(d));
            }
            if let Some(items) = init {
                for i in items {
                    f(ChildMut::Expr(i));
                }
            }
        }
        ExprKind::ArrayLit(items) | ExprKind::CallSite { args: items, .. } => {
            for i in items {
                f(ChildMut::Expr(i));
            }
        }
        ExprKind::Lambda { body, .. } => match body {
            LambdaBody::Expr(inner) => f(ChildMut::Expr(inner)),
            LambdaBody::Block(stmts) => f(ChildMut::Stmts(stmts)),
        },
        ExprKind::MethodRef { qualifier, .. } => {
            if let dexrs_ast::JRefQualifier::Expr(r) = qualifier {
                f(ChildMut::Expr(r));
            }
        }
        ExprKind::SafeCall { recv, call } => {
            f(ChildMut::Expr(recv));
            f(ChildMut::Expr(call));
        }
        ExprKind::Elvis { value, default } => {
            f(ChildMut::Expr(value));
            match &mut **default {
                ElvisDefault::Expr(d) | ElvisDefault::Throw(d) | ElvisDefault::Return(Some(d)) => {
                    f(ChildMut::Expr(d));
                }
                ElvisDefault::Return(None) | ElvisDefault::Break(_) | ElvisDefault::Continue(_) => {
                }
            }
        }
        ExprKind::StringTemplate(parts) => {
            for p in parts {
                if let TemplatePart::Expr(x) = p {
                    f(ChildMut::Expr(x));
                }
            }
        }
        ExprKind::When(w) => {
            if let Some(s) = &mut w.subject {
                f(ChildMut::Expr(&mut s.e));
            }
            for arm in &mut w.arms {
                for c in &mut arm.conds {
                    match c {
                        WhenCond::Value(x) | WhenCond::In { range: x, .. } => f(ChildMut::Expr(x)),
                        WhenCond::Null | WhenCond::Is { .. } => {}
                    }
                }
                f(ChildMut::Block(&mut arm.body));
            }
            if let Some(el) = &mut w.else_ {
                f(ChildMut::Block(el));
            }
        }
        ExprKind::IfExpr { cond, then, else_ } => {
            f(ChildMut::Expr(cond));
            f(ChildMut::Block(then));
            f(ChildMut::Block(else_));
        }
        ExprKind::TryExpr {
            body,
            catches,
            finally,
        } => {
            f(ChildMut::Block(body));
            for c in catches {
                f(ChildMut::Block(&mut c.body));
            }
            if let Some(fin) = finally {
                f(ChildMut::Stmts(fin));
            }
        }
        ExprKind::Run(b) => f(ChildMut::Block(b)),
        ExprKind::Range { from, to, step, .. } => {
            f(ChildMut::Expr(from));
            f(ChildMut::Expr(to));
            if let Some(s) = step {
                f(ChildMut::Expr(s));
            }
        }
        ExprKind::In { e, range, .. } => {
            f(ChildMut::Expr(e));
            f(ChildMut::Expr(range));
        }
        ExprKind::KCall(k) => {
            if let Some(r) = &mut k.recv {
                f(ChildMut::Expr(r));
            }
            for a in &mut k.args {
                f(ChildMut::Expr(&mut a.value));
            }
        }
        ExprKind::KLambda(l) => f(ChildMut::Block(&mut l.body)),
        ExprKind::CallableRef { recv, .. }
        | ExprKind::PropertyRead { recv, .. }
        | ExprKind::IsInitialized { recv, .. } => {
            if let Some(r) = recv {
                f(ChildMut::Expr(r));
            }
        }
        ExprKind::Remember { keys, calc } => {
            for k in keys {
                f(ChildMut::Expr(k));
            }
            f(ChildMut::Block(calc));
        }
        ExprKind::KNew(n) => {
            if let Some(o) = &mut n.outer {
                f(ChildMut::Expr(o));
            }
            for a in &mut n.args {
                f(ChildMut::Expr(&mut a.value));
            }
        }
        ExprKind::Lit(_)
        | ExprKind::Local(_)
        | ExprKind::This
        | ExprKind::Super
        | ExprKind::OuterThis(_)
        | ExprKind::OuterSuper(_)
        | ExprKind::ExternField { .. }
        | ExprKind::ClassLit(_)
        | ExprKind::MethodHandleConst(_)
        | ExprKind::MethodTypeConst(_)
        | ExprKind::ObjectRef(_)
        | ExprKind::CoroutineContext
        | ExprKind::BackingField => {}
    }
}

/// Computes the set of locals in `body` that are effectively final (assigned at most once by
/// `Declare` or plain `Assign`, never incremented/reassigned, and never assigned inside a loop
/// while declared outside that loop).
#[must_use]
pub(crate) fn final_locals(body: &Body) -> BTreeSet<LocalId> {
    let mut writes: BTreeMap<LocalId, u32> = BTreeMap::new();
    let mut decl_depth: BTreeMap<LocalId, usize> = BTreeMap::new();
    for (i, d) in body.locals.iter().enumerate() {
        if matches!(d.role, LocalRole::Param | LocalRole::Captured(_)) {
            if let Some(id) = LocalId::from_index(i) {
                writes.insert(id, 1);
                decl_depth.insert(id, 0);
            }
        }
    }
    count_writes_stmts(&body.stmts, &mut writes, &mut decl_depth, 0, 0);
    body.locals
        .iter()
        .enumerate()
        .filter_map(|(i, _)| {
            let id = LocalId::from_index(i)?;
            let count = writes.get(&id).copied().unwrap_or(0);
            (count <= 1).then_some(id)
        })
        .collect()
}

fn count_writes_stmts(
    stmts: &[Stmt],
    writes: &mut BTreeMap<LocalId, u32>,
    decl_depth: &mut BTreeMap<LocalId, usize>,
    loop_depth: usize,
    depth: usize,
) {
    if depth >= MAX_DEPTH {
        return;
    }
    for s in stmts {
        match s {
            Stmt::Declare { local, init } => {
                let dd = *decl_depth.entry(*local).or_insert(loop_depth);
                if let Some(init_e) = init {
                    let delta = if dd < loop_depth { 2 } else { 1 };
                    *writes.entry(*local).or_insert(0) += delta;
                    count_writes_expr(init_e, writes, decl_depth, loop_depth, depth + 1);
                }
            }
            Stmt::While { cond, body, .. } => {
                count_writes_expr(cond, writes, decl_depth, loop_depth + 1, depth + 1);
                count_writes_stmts(body, writes, decl_depth, loop_depth + 1, depth + 1);
            }
            Stmt::DoWhile { body, cond, .. } => {
                count_writes_stmts(body, writes, decl_depth, loop_depth + 1, depth + 1);
                count_writes_expr(cond, writes, decl_depth, loop_depth + 1, depth + 1);
            }
            Stmt::For {
                init,
                cond,
                update,
                body,
                ..
            } => {
                count_writes_stmts(init, writes, decl_depth, loop_depth, depth + 1);
                if let Some(c) = cond {
                    count_writes_expr(c, writes, decl_depth, loop_depth + 1, depth + 1);
                }
                for u in update {
                    count_writes_expr(u, writes, decl_depth, loop_depth + 1, depth + 1);
                }
                count_writes_stmts(body, writes, decl_depth, loop_depth + 1, depth + 1);
            }
            Stmt::ForEach {
                var, iter, body, ..
            } => {
                decl_depth.entry(*var).or_insert(loop_depth);
                *writes.entry(*var).or_insert(0) += 2;
                count_writes_expr(iter, writes, decl_depth, loop_depth, depth + 1);
                count_writes_stmts(body, writes, decl_depth, loop_depth + 1, depth + 1);
            }
            Stmt::ForIn {
                var, range, body, ..
            } => {
                decl_depth.entry(*var).or_insert(loop_depth);
                *writes.entry(*var).or_insert(0) += 2;
                count_writes_expr(range, writes, decl_depth, loop_depth, depth + 1);
                count_writes_stmts(body, writes, decl_depth, loop_depth + 1, depth + 1);
            }
            Stmt::Try {
                resources,
                body,
                catches,
                finally,
            } => {
                for r in resources {
                    if let Some(e) = &r.init {
                        count_writes_expr(e, writes, decl_depth, loop_depth, depth + 1);
                    }
                }
                count_writes_stmts(body, writes, decl_depth, loop_depth, depth + 1);
                for c in catches {
                    decl_depth.entry(c.param).or_insert(loop_depth);
                    *writes.entry(c.param).or_insert(0) += 1;
                    count_writes_stmts(&c.body, writes, decl_depth, loop_depth, depth + 1);
                }
                if let Some(fin) = finally {
                    count_writes_stmts(fin, writes, decl_depth, loop_depth, depth + 1);
                }
            }
            _ => {
                s.for_each_expr(|e| {
                    count_writes_expr(e, writes, decl_depth, loop_depth, depth + 1);
                });
                for list in s.child_lists() {
                    count_writes_stmts(list, writes, decl_depth, loop_depth, depth + 1);
                }
            }
        }
    }
}

fn count_writes_block(
    b: &KBlock,
    writes: &mut BTreeMap<LocalId, u32>,
    decl_depth: &mut BTreeMap<LocalId, usize>,
    loop_depth: usize,
    depth: usize,
) {
    if depth >= MAX_DEPTH {
        return;
    }
    count_writes_stmts(&b.stmts, writes, decl_depth, loop_depth, depth + 1);
    if let Some(v) = &b.value {
        count_writes_expr(v, writes, decl_depth, loop_depth, depth + 1);
    }
}

fn count_writes_expr(
    e: &Expr,
    writes: &mut BTreeMap<LocalId, u32>,
    decl_depth: &mut BTreeMap<LocalId, usize>,
    loop_depth: usize,
    depth: usize,
) {
    if depth >= MAX_DEPTH {
        return;
    }
    match &e.kind {
        ExprKind::Assign { target, op, .. } => {
            if let ExprKind::Local(l) = target.kind {
                let dd = decl_depth.get(&l).copied().unwrap_or(0);
                let delta = if op.is_some() || dd < loop_depth {
                    2
                } else {
                    1
                };
                *writes.entry(l).or_insert(0) += delta;
            }
        }
        ExprKind::Unary { op, e: inner } if op.is_increment() => {
            if let ExprKind::Local(l) = inner.kind {
                *writes.entry(l).or_insert(0) += 2;
            }
        }
        ExprKind::When(w) => {
            if let Some(s) = &w.subject {
                if let Some(b) = s.binding {
                    decl_depth.entry(b).or_insert(loop_depth);
                    *writes.entry(b).or_insert(0) += 1;
                }
            }
        }
        ExprKind::TryExpr { catches, .. } => {
            for c in catches {
                decl_depth.entry(c.param).or_insert(loop_depth);
                *writes.entry(c.param).or_insert(0) += 1;
            }
        }
        _ => {}
    }
    e.for_each_child(|c| count_writes_expr(c, writes, decl_depth, loop_depth, depth + 1));
    e.for_each_block(|b| count_writes_block(b, writes, decl_depth, loop_depth, depth + 1));
    if let ExprKind::Lambda {
        body: LambdaBody::Block(stmts),
        ..
    } = &e.kind
    {
        count_writes_stmts(stmts, writes, decl_depth, loop_depth, depth + 1);
    }
}

/// Whether `e` is a safe capture expression to substitute into a lambda body (an effectively
/// final local, `this`, `Outer.this`, a literal, an `ObjectRef`, or a read of a `static final`
/// or effectively-final receiver's final field).
#[must_use]
pub(crate) fn is_safe_capture(e: &Expr, finals: &BTreeSet<LocalId>) -> bool {
    match &e.kind {
        ExprKind::Local(l) => finals.contains(l),
        ExprKind::This | ExprKind::OuterThis(_) | ExprKind::Lit(_) | ExprKind::ObjectRef(_) => true,
        ExprKind::Cast { e: inner, .. } => is_safe_capture(inner, finals),
        _ => false,
    }
}

/// Computes the next unused [`LabelId`] in `stmts`.
#[must_use]
pub(crate) fn next_label(stmts: &[Stmt]) -> u32 {
    let mut max = 0u32;
    max_label_stmts(stmts, &mut max, 0);
    max
}

fn max_label_stmts(stmts: &[Stmt], max: &mut u32, depth: usize) {
    if depth >= MAX_DEPTH {
        return;
    }
    for s in stmts {
        let lbl = match s {
            Stmt::While { label, .. }
            | Stmt::DoWhile { label, .. }
            | Stmt::For { label, .. }
            | Stmt::ForEach { label, .. }
            | Stmt::ForIn { label, .. } => *label,
            Stmt::Labeled { label, .. } => Some(*label),
            Stmt::Break(l) | Stmt::Continue(l) => *l,
            _ => None,
        };
        if let Some(LabelId(n)) = lbl {
            *max = (*max).max(n.saturating_add(1));
        }
        for list in s.child_lists() {
            max_label_stmts(list, max, depth + 1);
        }
    }
}

/// Substitutions applied when inlining a lambda body into an enclosing [`Body`].
pub(crate) struct InlineSubst<'a> {
    /// Local id remap from the source body to the target body.
    pub locals: BTreeMap<LocalId, LocalId>,
    /// Source locals replaced directly by an expression (e.g., captured parameters of a
    /// `lambda$` helper).
    pub local_exprs: BTreeMap<LocalId, Expr>,
    /// `this.field` reads replaced directly by a capture expression (e.g., `this.f$0` or
    /// `this.$k` of a class lambda).
    pub field_exprs: BTreeMap<FieldId, Expr>,
    /// Replacement for bare `this` inside the inlined body (e.g., an instance `lambda$`
    /// helper's captured receiver).
    pub this_expr: Option<Expr>,
    /// Label id shift to avoid clashing with the enclosing body's labels.
    pub label_shift: u32,
    /// Phantom lifetime marker if needed later.
    pub _marker: std::marker::PhantomData<&'a ()>,
}

/// Copies the non-substituted locals of `src` into `dst`, returning the local remap table,
/// and clones + rewrites `src_stmts` under `subst`.
#[must_use]
pub(crate) fn copy_locals_into(
    src: &MethodAst,
    dst: &mut Body,
    skip_locals: &BTreeSet<LocalId>,
) -> Option<BTreeMap<LocalId, LocalId>> {
    let mut map = BTreeMap::new();
    for (i, decl) in src.body.locals.iter().enumerate() {
        let old = LocalId::from_index(i)?;
        if skip_locals.contains(&old) {
            continue;
        }
        let mut cloned = decl.clone();
        if cloned.origin.is_none() {
            cloned.origin = Some(src.id);
        }
        // In `dexrs-ast`, `LocalRole::Param` is reserved for the enclosing method's own
        // parameters; lambda parameters and locals inlined into an enclosing body MUST have
        // `LocalRole::Var` so `verify_kotlin`'s `self.declare(p.local)` accepts them!
        cloned.role = LocalRole::Var;
        let new = dst.add_local(cloned)?;
        map.insert(old, new);
    }
    Some(map)
}

/// Applies `subst` in-place to `stmts`.
pub(crate) fn apply_subst_stmts(stmts: &mut [Stmt], subst: &InlineSubst<'_>, depth: usize) {
    if depth >= MAX_DEPTH {
        return;
    }
    for s in stmts {
        match s {
            Stmt::Declare { local, .. }
            | Stmt::ForEach { var: local, .. }
            | Stmt::ForIn { var: local, .. } => {
                if let Some(&new) = subst.locals.get(local) {
                    *local = new;
                }
            }
            Stmt::Try {
                resources, catches, ..
            } => {
                for r in resources {
                    if let Some(&new) = subst.locals.get(&r.local) {
                        r.local = new;
                    }
                }
                for c in catches {
                    if let Some(&new) = subst.locals.get(&c.param) {
                        c.param = new;
                    }
                }
            }
            _ => {}
        }
        // Shift labels.
        match s {
            Stmt::While { label, .. }
            | Stmt::DoWhile { label, .. }
            | Stmt::For { label, .. }
            | Stmt::ForEach { label, .. }
            | Stmt::ForIn { label, .. }
            | Stmt::Break(label)
            | Stmt::Continue(label) => {
                if let Some(LabelId(n)) = label {
                    *n = n.saturating_add(subst.label_shift);
                }
            }
            Stmt::Labeled {
                label: LabelId(n), ..
            } => {
                *n = n.saturating_add(subst.label_shift);
            }
            _ => {}
        }
        visit_stmt_exprs_mut(s, &mut |e| apply_subst_expr(e, subst, depth + 1));
        visit_stmt_children_mut(s, &mut |list| apply_subst_stmts(list, subst, depth + 1));
    }
}

/// Applies `subst` in-place to `b`.
pub(crate) fn apply_subst_block(b: &mut KBlock, subst: &InlineSubst<'_>, depth: usize) {
    if depth >= MAX_DEPTH {
        return;
    }
    apply_subst_stmts(&mut b.stmts, subst, depth + 1);
    if let Some(v) = &mut b.value {
        apply_subst_expr(v, subst, depth + 1);
    }
}

/// Applies `subst` in-place to `e`.
pub(crate) fn apply_subst_expr(e: &mut Expr, subst: &InlineSubst<'_>, depth: usize) {
    if depth >= MAX_DEPTH {
        return;
    }
    match &e.kind {
        ExprKind::Field {
            obj: Some(obj),
            field,
        } if matches!(obj.kind, ExprKind::This) => {
            if let Some(rep) = subst.field_exprs.get(field) {
                let mut cloned = rep.clone();
                if cloned.prov.is_none() {
                    cloned.prov = e.prov;
                }
                *e = cloned;
                return;
            }
        }
        ExprKind::Local(l) => {
            if let Some(rep) = subst.local_exprs.get(l) {
                let mut cloned = rep.clone();
                if cloned.prov.is_none() {
                    cloned.prov = e.prov;
                }
                *e = cloned;
                return;
            }
            if let Some(&new) = subst.locals.get(l) {
                e.kind = ExprKind::Local(new);
                return;
            }
        }
        ExprKind::This => {
            if let Some(rep) = &subst.this_expr {
                let mut cloned = rep.clone();
                if cloned.prov.is_none() {
                    cloned.prov = e.prov;
                }
                *e = cloned;
                return;
            }
        }
        _ => {}
    }

    // Remap inner binders and labels.
    match &mut e.kind {
        ExprKind::Lambda { params, .. } => {
            for p in params {
                if let Some(&new) = subst.locals.get(p) {
                    *p = new;
                }
            }
        }
        ExprKind::KLambda(kl) => {
            for p in &mut kl.params {
                if let Some(&new) = subst.locals.get(&p.local) {
                    p.local = new;
                }
            }
        }
        ExprKind::When(w) => {
            if let Some(s) = &mut w.subject {
                if let Some(b) = &mut s.binding {
                    if let Some(&new) = subst.locals.get(b) {
                        *b = new;
                    }
                }
            }
        }
        ExprKind::TryExpr { catches, .. } => {
            for c in catches {
                if let Some(&new) = subst.locals.get(&c.param) {
                    c.param = new;
                }
            }
        }
        ExprKind::Elvis { default, .. } => match &mut **default {
            ElvisDefault::Break(Some(LabelId(n))) | ElvisDefault::Continue(Some(LabelId(n))) => {
                *n = n.saturating_add(subst.label_shift);
            }
            _ => {}
        },
        _ => {}
    }

    for_each_expr_child_mut(e, &mut |child| match child {
        ChildMut::Expr(c) => apply_subst_expr(c, subst, depth + 1),
        ChildMut::Block(b) => apply_subst_block(b, subst, depth + 1),
        ChildMut::Stmts(stmts) => apply_subst_stmts(stmts, subst, depth + 1),
    });
}

/// Checks whether `e` is a read of `kotlin.Unit.INSTANCE` (by runtime role or name).
#[must_use]
pub(crate) fn is_unit_instance(e: &Expr, facts: &UnitFacts<'_>) -> bool {
    let ExprKind::Field { obj: None, field } = e.kind else {
        return false;
    };
    if let Some(kp) = kotlin_plan(facts) {
        if kp
            .program
            .runtime()
            .fields(RuntimeRole::Unit)
            .contains(&field)
        {
            return true;
        }
    }
    let sym = facts.symbols().field(field);
    facts.symbols().type_desc(sym.class) == "Lkotlin/Unit;"
        && facts.symbols().get_string(sym.name) == Some("INSTANCE")
}

/// Checks whether `m` is a `java.lang.<Box>.valueOf(<prim>)` boxing call, returning the
/// primitive if so.
#[must_use]
pub(crate) fn is_box_value_of(program: &Program<'_>, m: MethodId) -> Option<Prim> {
    let s = program.symbols();
    let sym = s.get_method(m)?;
    if s.get_string(sym.name)? != "valueOf" {
        return None;
    }
    let desc = s.type_desc(sym.class);
    let proto = s.proto_descriptor(sym.proto);
    match (desc, proto.as_str()) {
        ("Ljava/lang/Boolean;", "(Z)Ljava/lang/Boolean;") => Some(Prim::Boolean),
        ("Ljava/lang/Byte;", "(B)Ljava/lang/Byte;") => Some(Prim::Byte),
        ("Ljava/lang/Short;", "(S)Ljava/lang/Short;") => Some(Prim::Short),
        ("Ljava/lang/Character;", "(C)Ljava/lang/Character;") => Some(Prim::Char),
        ("Ljava/lang/Integer;", "(I)Ljava/lang/Integer;") => Some(Prim::Int),
        ("Ljava/lang/Long;", "(J)Ljava/lang/Long;") => Some(Prim::Long),
        ("Ljava/lang/Float;", "(F)Ljava/lang/Float;") => Some(Prim::Float),
        ("Ljava/lang/Double;", "(D)Ljava/lang/Double;") => Some(Prim::Double),
        _ => None,
    }
}

/// Checks whether `m` is an unboxing method (`Number.intValue()`, `Integer.intValue()`,
/// `Boolean.booleanValue()`, etc.), returning the primitive if so.
#[must_use]
pub(crate) fn is_unbox_method(program: &Program<'_>, m: MethodId) -> Option<Prim> {
    let s = program.symbols();
    let sym = s.get_method(m)?;
    let name = s.get_string(sym.name)?;
    let desc = s.type_desc(sym.class);
    let proto = s.proto_descriptor(sym.proto);
    match (desc, name, proto.as_str()) {
        ("Ljava/lang/Boolean;", "booleanValue", "()Z") => Some(Prim::Boolean),
        ("Ljava/lang/Character;", "charValue", "()C") => Some(Prim::Char),
        ("Ljava/lang/Byte;" | "Ljava/lang/Number;", "byteValue", "()B") => Some(Prim::Byte),
        ("Ljava/lang/Short;" | "Ljava/lang/Number;", "shortValue", "()S") => Some(Prim::Short),
        ("Ljava/lang/Integer;" | "Ljava/lang/Number;", "intValue", "()I") => Some(Prim::Int),
        ("Ljava/lang/Long;" | "Ljava/lang/Number;", "longValue", "()J") => Some(Prim::Long),
        ("Ljava/lang/Float;" | "Ljava/lang/Number;", "floatValue", "()F") => Some(Prim::Float),
        ("Ljava/lang/Double;" | "Ljava/lang/Number;", "doubleValue", "()D") => Some(Prim::Double),
        _ => None,
    }
}

/// Strips a single primitive `Box.valueOf(x)` call if `e` is one.
#[must_use]
pub(crate) fn unwrap_box_expr(mut e: Expr, program: &Program<'_>) -> Expr {
    let is_box = matches!(
        &e.kind,
        ExprKind::Call {
            recv: None,
            target: InvokeTarget::Method(m),
            kind: InvokeKind::Static,
            args,
            ..
        } if args.len() == 1 && is_box_value_of(program, *m).is_some()
    );
    if is_box {
        if let ExprKind::Call { mut args, .. } = std::mem::replace(&mut e.kind, ExprKind::This) {
            if let Some(inner) = args.pop() {
                return inner;
            }
        }
    }
    e
}

/// Converts a statement list (from a lambda's implementation method) into a [`KBlock`]:
/// - strips a trailing `return Unit.INSTANCE;` or `return;` when `returns_unit` is true;
/// - turns a trailing `return expr;` into `KBlock::value` (unwrapping `Box.valueOf` when
///   `unwrap_return_box` is true);
/// - removes trailing `Unit.INSTANCE;` expression statements when `returns_unit` is true.
#[must_use]
pub(crate) fn stmts_to_kblock(
    mut stmts: Vec<Stmt>,
    facts: &UnitFacts<'_>,
    returns_unit: bool,
    unwrap_return_box: bool,
) -> KBlock {
    // Strip any `return Unit.INSTANCE;` on non-trailing paths into bare `return;` when returning Unit.
    if returns_unit {
        strip_unit_returns_in(&mut stmts, facts, 0);
    }
    // Trim trailing `return;` or `return Unit.INSTANCE;` or `return expr;`.
    let value = match stmts.pop() {
        Some(Stmt::Return(None)) | None => None,
        Some(Stmt::Return(Some(e))) if returns_unit && is_unit_instance(&e, facts) => None,
        Some(Stmt::Return(Some(e))) => {
            let e = if unwrap_return_box {
                unwrap_box_expr(e, facts.program)
            } else {
                e
            };
            Some(Box::new(e))
        }
        Some(other) => {
            stmts.push(other);
            None
        }
    };
    // Also drop trailing bare `Unit.INSTANCE;` expression statement when returning Unit.
    if returns_unit && value.is_none() {
        while matches!(stmts.last(), Some(Stmt::Expr(e)) if is_unit_instance(e, facts)) {
            stmts.pop();
        }
    }
    KBlock { stmts, value }
}

fn strip_unit_returns_in(stmts: &mut [Stmt], facts: &UnitFacts<'_>, depth: usize) {
    if depth >= MAX_DEPTH {
        return;
    }
    for s in stmts {
        if let Stmt::Return(Some(e)) = s {
            if is_unit_instance(e, facts) {
                *s = Stmt::Return(None);
                continue;
            }
        }
        visit_stmt_children_mut(s, &mut |list| {
            strip_unit_returns_in(list, facts, depth + 1);
        });
    }
}

/// Checks whether `ty` is a `Function`-family interface (`kotlin.jvm.functions.FunctionN` or
/// obfuscated equivalent), returning its arity `N` if known.
#[must_use]
pub(crate) fn function_family_arity(ty: TypeId, facts: &UnitFacts<'_>) -> Option<usize> {
    let kp = kotlin_plan(facts)?;
    let family = kp.program.runtime().types(RuntimeRole::FunctionFamily);
    if !family.contains(&ty) {
        return None;
    }
    // Check interface's single abstract method parameter count, or descriptor name `FunctionN`.
    if let Some(def) = facts.program.class(ty) {
        let abstracts: Vec<_> = def
            .methods
            .iter()
            .filter(|m| !m.access.is_static() && m.access.is_abstract())
            .collect();
        if let [only] = abstracts.as_slice() {
            if let Some(proto) = facts
                .symbols()
                .get_method(only.id)
                .and_then(|s| facts.symbols().get_proto(s.proto))
            {
                return Some(proto.params.len());
            }
        }
    }
    // Referenced runtime interface (not defined in program): parse `Lkotlin/jvm/functions/Function<N>;`.
    let desc = facts.symbols().type_desc(ty);
    let inner = desc
        .strip_prefix("Lkotlin/jvm/functions/Function")?
        .strip_suffix(';')?;
    inner.parse::<usize>().ok()
}

/// Checks whether `ty` is a SAM interface (a Java interface with one abstract method, or a
/// Kotlin `fun interface` by metadata), returning its single abstract method's `(name, arity)`
/// or `None`.
#[must_use]
pub(crate) fn sam_interface_arity(ty: TypeId, facts: &UnitFacts<'_>) -> Option<usize> {
    if let Some(n) = function_family_arity(ty, facts) {
        return Some(n);
    }
    if let Some(def) = facts.program.class(ty) {
        if !def.access.is_interface() {
            return None;
        }
        // If the class has Kotlin metadata, it is a SAM interface ONLY if marked `fun interface`.
        if let Some(kp) = kotlin_plan(facts) {
            if let Some(meta) = kp.program.metadata(def.id) {
                let is_fun = matches!(
                    &meta.metadata,
                    crate::metadata::KotlinMetadata::Class(k) if k.flags.is_fun_interface()
                );
                if !is_fun {
                    return None;
                }
            }
        }
        let abstracts: Vec<_> = def
            .methods
            .iter()
            .filter(|m| {
                if m.access.is_static() || !m.access.is_abstract() {
                    return false;
                }
                let sym = facts.symbols().method(m.id);
                let name = facts.symbols().get_string(sym.name).unwrap_or("");
                let pdesc = facts.symbols().proto_descriptor(sym.proto);
                !is_object_method(name, &pdesc)
            })
            .collect();
        if let [only] = abstracts.as_slice() {
            let proto = facts
                .symbols()
                .get_method(only.id)
                .and_then(|s| facts.symbols().get_proto(s.proto))?;
            return Some(proto.params.len());
        }
        return None;
    }
    // Check library metadata for Kotlin `fun interface` types.
    if let Some(kp) = kotlin_plan(facts) {
        if let Some(meta) = kp.program.library().metadata(ty) {
            if let crate::metadata::KotlinMetadata::Class(k) = &meta.metadata {
                if k.flags.is_fun_interface() {
                    let abstracts: Vec<_> = k
                        .functions
                        .iter()
                        .filter(|f| f.flags.modality() == crate::KmModality::Abstract)
                        .collect();
                    if let [only] = abstracts.as_slice() {
                        return Some(only.value_parameters.len());
                    }
                }
                return None;
            }
        }
    }
    // Check framework class set for Java SAM interfaces (`Runnable`, `Callable`, `Comparator`, etc.).
    let desc = facts.symbols().type_desc(ty);
    if let Some(fw) = facts.program.framework() {
        if let Some(ci) = fw.find(desc) {
            let acc = dexrs_model::AccessFlags(ci.access());
            if !acc.is_interface() || acc.is_annotation() {
                return None;
            }
            let abstracts: Vec<_> = ci
                .methods()
                .filter(|m| {
                    let macc = dexrs_model::AccessFlags(m.access());
                    !macc.is_static()
                        && macc.is_abstract()
                        && !is_object_method(m.name(), m.descriptor())
                })
                .collect();
            if let [only] = abstracts.as_slice() {
                return count_proto_params(only.descriptor());
            }
        }
    }
    None
}

fn is_object_method(name: &str, desc: &str) -> bool {
    matches!(
        (name, desc),
        ("equals", "(Ljava/lang/Object;)Z")
            | ("hashCode", "()I")
            | ("toString", "()Ljava/lang/String;")
    )
}

/// Counts JVM parameters in a method descriptor `(..)R`.
#[must_use]
pub(crate) fn count_proto_params(desc: &str) -> Option<usize> {
    let bytes = desc.as_bytes();
    if bytes.first() != Some(&b'(') {
        return None;
    }
    let mut i = 1usize;
    let mut count = 0usize;
    while i < bytes.len() {
        match bytes.get(i).copied()? {
            b')' => return Some(count),
            b'[' => i += 1,
            b'L' => {
                while i < bytes.len() && bytes.get(i).copied() != Some(b';') {
                    i += 1;
                }
                i += 1;
                count += 1;
            }
            b'B' | b'C' | b'D' | b'F' | b'I' | b'J' | b'S' | b'Z' => {
                i += 1;
                count += 1;
            }
            _ => return None,
        }
    }
    None
}

/// Extracts an integer constant value from `e`, if it is one.
#[must_use]
pub(crate) fn const_i64(e: &Expr) -> Option<i64> {
    match &e.kind {
        ExprKind::Lit(Literal::Int(n)) => Some(i64::from(*n)),
        ExprKind::Lit(Literal::Byte(n)) => Some(i64::from(*n)),
        ExprKind::Lit(Literal::Short(n)) => Some(i64::from(*n)),
        ExprKind::Lit(Literal::Char(c)) => Some(i64::from(*c)),
        ExprKind::Lit(Literal::Long(n)) => Some(*n),
        ExprKind::Unary {
            op: dexrs_ast::JUnOp::Neg,
            e: inner,
        } => const_i64(inner).and_then(i64::checked_neg),
        ExprKind::Binary {
            op: JBinOp::Add,
            l,
            r,
        } => const_i64(l)?.checked_add(const_i64(r)?),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dexrs_ast::LocalDecl;

    #[test]
    fn final_locals_rejects_outer_var_assigned_once_inside_loop() {
        // `int x; for (int i = 0; i < 3; i++) { x = i; }` -> `x` MUST NOT be effectively final!
        let mut body = Body::new();
        let x = body.add_local(LocalDecl::var(JType::INT)).unwrap();
        let i = body.add_local(LocalDecl::var(JType::INT)).unwrap();
        let inner_y = body.add_local(LocalDecl::var(JType::INT)).unwrap();
        body.stmts.push(Stmt::Declare {
            local: x,
            init: None,
        });
        body.stmts.push(Stmt::For {
            init: vec![Stmt::Declare {
                local: i,
                init: Some(Expr::lit(Literal::Int(0), JType::INT)),
            }],
            cond: Some(Expr::synth(
                ExprKind::Binary {
                    op: JBinOp::Lt,
                    l: Box::new(Expr::local(i, JType::INT)),
                    r: Box::new(Expr::lit(Literal::Int(3), JType::INT)),
                },
                JType::BOOLEAN,
            )),
            update: vec![Expr::synth(
                ExprKind::Unary {
                    op: dexrs_ast::JUnOp::PostInc,
                    e: Box::new(Expr::local(i, JType::INT)),
                },
                JType::INT,
            )],
            body: vec![
                Stmt::Expr(Expr::synth(
                    ExprKind::Assign {
                        target: Box::new(Expr::local(x, JType::INT)),
                        op: None,
                        value: Box::new(Expr::local(i, JType::INT)),
                    },
                    JType::INT,
                )),
                // A fresh variable declared AND initialised once inside the loop IS effectively final.
                Stmt::Declare {
                    local: inner_y,
                    init: Some(Expr::local(i, JType::INT)),
                },
            ],
            label: None,
        });

        let finals = final_locals(&body);
        assert!(
            !finals.contains(&x),
            "variable declared outside loop and assigned inside loop must NOT be effectively final"
        );
        assert!(
            !finals.contains(&i),
            "loop counter incremented in update must NOT be effectively final"
        );
        assert!(
            finals.contains(&inner_y),
            "variable declared and initialised once inside loop body IS effectively final"
        );
    }
}
