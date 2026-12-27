//! Definite assignment of final fields (`docs/DECOMPILE.md` §9, "Final fields").
//!
//! The JVM lets any code of a class store into its final fields, any number of times, and
//! read them before (JVMS §6.5 `putfield`, `putstatic`); ART checks no more than that the
//! store lies in the class. Java allows one store on every path, in an initialiser or a
//! constructor of the class, before every read by simple name or `this.f` (JLS §16). R8
//! breaks these rules when it merges classes and constructors or drops the store of a
//! default value, and obfuscators do when they fill `static final` tables in a helper
//! method.
//!
//! [`relax`] runs in every finish round on the unit as it prints and finds each final field
//! of an ordinary class or enum whose printed code breaks a rule, following javac's own
//! analysis (`com.sun.tools.javac.comp.Flow.AssignAnalyzer`) over the initialisers and
//! constructors. Such a field prints without `final` and with a comment that says why. That
//! changes no value any code reads: the field keeps its stores and their order, and a static
//! field with a non-default DEX value that `<clinit>` overwrites, for which `final` left no
//! room, prints that value as its initialiser again. What is lost is the modifier itself
//! (`Field.getModifiers()`, and the freeze at the end of the constructor, JLS §17.5), which
//! the comment records. A field with a constant initialiser that nothing else stores keeps
//! `final` and so stays a constant variable.
//!
//! Interface fields and record components have no other form and are left alone.
//!
//! A static initialiser must also be able to complete normally (JLS §8.7): one that always
//! throws is put into `if (true) { .. }`, which javac counts as able to complete (JLS
//! §14.22) and which leaves the blank finals assigned vacuously, as in the stubs of §11.

use std::collections::{BTreeMap, BTreeSet};

use dexrs_ast::{
    ClassAst, CtorKind, Expr, ExprKind, JBinOp, JClassKind, JEnumConstantRef, JType, JUnOp,
    LabelId, LambdaBody, Literal, MemberAst, MethodKind, Stmt, UnitAst, can_complete_normally,
};
use dexrs_idioms::{printed_classes, walk};
use dexrs_model::{AccessFlags, ClassId, FieldId, Program, Resolution};

use crate::values;

/// What the comments of the relaxed fields start with.
const NOTE: &str = "final in the input: ";

/// Prints without `final` every final field of `ast` whose printed code Java's definite
/// assignment rejects, and makes every static initialiser able to complete normally.
/// `outside` tells whether code of another unit stores into a field.
pub(crate) fn relax(program: &Program<'_>, ast: &mut UnitAst, outside: &dyn Fn(FieldId) -> bool) {
    for c in &mut ast.classes {
        for m in &mut c.members {
            if let MemberAst::Method(m) = m {
                if m.kind == MethodKind::StaticInit
                    && !m.has_no_body()
                    && !can_complete_normally(&m.body.stmts)
                {
                    let then = std::mem::take(&mut m.body.stmts);
                    m.body.stmts.push(Stmt::If {
                        cond: Expr::lit(Literal::Bool(true), JType::BOOLEAN),
                        then,
                        else_: Vec::new(),
                    });
                }
            }
        }
    }
    let printed: BTreeSet<ClassId> = printed_classes(ast).into_iter().collect();
    let mut broken = stored_elsewhere(program, ast, &printed);
    for c in &ast.classes {
        if !matches!(c.kind, JClassKind::Class | JClassKind::Enum) || !printed.contains(&c.id) {
            continue;
        }
        for f in c.fields().filter(|f| f.access.is_final()) {
            if outside(f.id) {
                broken.entry(f.id).or_insert("another class stores into it");
            }
        }
        for is_static in [true, false] {
            for (f, why) in analyse(program, c, is_static) {
                broken.entry(f).or_insert(why);
            }
        }
    }
    if broken.is_empty() {
        return;
    }
    for c in &mut ast.classes {
        if !matches!(c.kind, JClassKind::Class | JClassKind::Enum) {
            continue;
        }
        for m in &mut c.members {
            let MemberAst::Field(f) = m else {
                continue;
            };
            let Some(why) = broken.get(&f.id).filter(|_| f.access.is_final()) else {
                continue;
            };
            f.access = f.access.without(AccessFlags::FINAL);
            f.comments.push(format!("{NOTE}{why}").into());
            if f.access.is_static() && f.init.is_none() {
                // The value the field holds until its first store.
                f.init = program
                    .field_decl(f.id)
                    .and_then(|d| d.constant)
                    .filter(|v| !values::is_default(v))
                    .and_then(|v| values::constant_expr(program, &v, &f.ty));
            }
        }
    }
}

/// The declaration a field reference resolves to, the reference itself when it does not.
fn declared(program: &Program<'_>, f: FieldId) -> FieldId {
    match program.resolve_field(f) {
        Resolution::Defined { class, def }
        | Resolution::DefinedInSuper {
            found: class, def, ..
        } => program
            .get_class_by_id(class)
            .and_then(|c| c.fields.get(def))
            .map_or(f, |d| d.id),
        _ => f,
    }
}

/// The field `e` stores into, with its receiver, when it is an assignment or increment.
fn stored(e: &Expr) -> Option<(Option<&Expr>, FieldId)> {
    let target = match &e.kind {
        ExprKind::Assign { target, .. } => target,
        ExprKind::Unary { op, e } if op.is_increment() => e,
        _ => return None,
    };
    walk::as_field(target)
}

/// The fields of the unit that printed code stores into where Java allows no store of a
/// final field: outside the initialisers and constructors of their class, or in an object
/// other than `this`.
fn stored_elsewhere(
    program: &Program<'_>,
    ast: &UnitAst,
    printed: &BTreeSet<ClassId>,
) -> BTreeMap<FieldId, &'static str> {
    const WHY: &str = "stored outside the initialisers of its class";
    let mut out: BTreeMap<FieldId, &'static str> = BTreeMap::new();
    for c in ast.classes.iter().filter(|c| printed.contains(&c.id)) {
        let own: BTreeMap<FieldId, bool> =
            c.fields().map(|f| (f.id, f.access.is_static())).collect();
        // `init`: whether static (`true`) or instance fields may be stored here.
        let mut note = |e: &Expr, init: Option<bool>| {
            let Some((obj, f)) = stored(e) else {
                return;
            };
            let f = declared(program, f);
            let here = own
                .get(&f)
                .is_some_and(|&is_static| init == Some(is_static))
                && obj.is_none_or(|o| matches!(o.kind, ExprKind::This));
            if !here {
                out.insert(f, WHY);
            }
        };
        for m in &c.members {
            match m {
                MemberAst::Method(m) if m.hidden.is_none() => {
                    let init = match m.kind {
                        MethodKind::StaticInit => Some(true),
                        MethodKind::Constructor => Some(false),
                        MethodKind::Instance | MethodKind::Static => None,
                    };
                    walk::for_each_expr(&m.body.stmts, &mut |e| note(e, init));
                }
                MemberAst::Synth(s) => {
                    let init = s.constructor.then_some(false);
                    walk::for_each_expr(&s.body.stmts, &mut |e| note(e, init));
                }
                MemberAst::Field(f) if f.hidden.is_none() => {
                    if let Some(init) = &f.init {
                        walk::for_each_expr_in(init, &mut |e| note(e, None));
                    }
                }
                MemberAst::Method(_) | MemberAst::Field(_) | MemberAst::Class(_) => {}
            }
        }
        for a in c.enum_constants_in_order().flat_map(JEnumConstantRef::args) {
            walk::for_each_expr_in(a, &mut |e| note(e, None));
        }
    }
    out
}

/// A set of the analysed fields, by slot.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Bits(Vec<u64>);

impl Bits {
    fn filled(slots: usize, on: bool) -> Self {
        Self(vec![if on { !0 } else { 0 }; slots.div_ceil(64)])
    }

    fn has(&self, i: usize) -> bool {
        self.0
            .get(i / 64)
            .is_some_and(|w| w & (1u64 << (i % 64)) != 0)
    }

    fn set(&mut self, i: usize, on: bool) {
        if let Some(w) = self.0.get_mut(i / 64) {
            let bit = 1u64 << (i % 64);
            *w = if on { *w | bit } else { *w & !bit };
        }
    }

    fn and(&mut self, other: &Self) {
        for (a, b) in self.0.iter_mut().zip(&other.0) {
            *a &= b;
        }
    }

    fn or(&mut self, other: &Self) {
        for (a, b) in self.0.iter_mut().zip(&other.0) {
            *a |= b;
        }
    }
}

/// What is known at a point of the code: the fields definitely assigned, and those
/// definitely unassigned. Both hold for every field where the code is unreachable.
#[derive(Clone, Debug, PartialEq, Eq)]
struct State {
    assigned: Bits,
    unassigned: Bits,
}

impl State {
    fn merge(&mut self, other: &Self) {
        self.assigned.and(&other.assigned);
        self.unassigned.and(&other.unassigned);
    }
}

/// A jump out of the statements analysed so far.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Exit {
    Break(Option<LabelId>),
    Continue(Option<LabelId>),
    Return,
}

/// The final fields of class `c`, static or not, whose initialisers and constructors break
/// a rule of JLS §16, each with which one.
fn analyse(program: &Program<'_>, c: &ClassAst, is_static: bool) -> Vec<(FieldId, &'static str)> {
    let fields: Vec<_> = c
        .fields()
        .filter(|f| f.hidden.is_none() && f.access.is_final() && f.access.is_static() == is_static)
        .collect();
    // A final field with an initialiser is analysed only when something stores into it.
    let mut slots: BTreeMap<FieldId, usize> = BTreeMap::new();
    let mut stores: BTreeSet<FieldId> = BTreeSet::new();
    if fields.iter().any(|f| f.init.is_some()) {
        for m in c.methods().filter(|m| m.hidden.is_none()) {
            if matches!(m.kind, MethodKind::StaticInit | MethodKind::Constructor) {
                walk::for_each_expr(&m.body.stmts, &mut |e| {
                    stores.extend(stored(e).map(|(_, f)| declared(program, f)));
                });
            }
        }
    }
    for f in fields {
        if f.init.is_none() || stores.contains(&f.id) {
            let n = slots.len();
            slots.insert(f.id, n);
        }
    }
    if slots.is_empty() {
        return Vec::new();
    }
    let n = slots.len();
    let mut a = Analyser {
        program,
        slots: &slots,
        is_static,
        declared: Bits::filled(n, !is_static),
        state: State {
            assigned: Bits::filled(n, false),
            unassigned: Bits::filled(n, true),
        },
        try_unassigned: Bits::filled(n, true),
        exits: Vec::new(),
        in_lambda: false,
        broken: BTreeMap::new(),
        after_super: None,
    };
    let start = a.state.clone();
    if is_static {
        for x in c.enum_constants_in_order().flat_map(JEnumConstantRef::args) {
            a.expr(x, 0);
        }
    }
    for m in &c.members {
        match m {
            MemberAst::Field(f) if f.hidden.is_none() && f.access.is_static() == is_static => {
                if let Some(init) = &f.init {
                    a.expr(init, 0);
                }
                if let Some(&slot) = slots.get(&f.id) {
                    a.declared.set(slot, true);
                    if f.init.is_some() {
                        a.assign(slot);
                    }
                }
            }
            MemberAst::Method(m)
                if is_static && m.kind == MethodKind::StaticInit && m.hidden.is_none() =>
            {
                a.stmts(&m.body.stmts, 0);
            }
            _ => {}
        }
    }
    if is_static {
        a.finish();
    } else {
        let after = a.state.clone();
        let written = c
            .methods()
            .filter(|m| m.kind == MethodKind::Constructor && m.hidden.is_none())
            .map(|m| &m.body.stmts);
        let added = c
            .synth_methods()
            .filter(|s| s.constructor)
            .map(|s| &s.body.stmts);
        let mut any = false;
        for stmts in written.chain(added) {
            any = true;
            let calls = stmts.iter().any(|s| matches!(s, Stmt::CtorCall { .. }));
            a.state = if calls { start.clone() } else { after.clone() };
            a.after_super = Some(after.clone());
            a.try_unassigned = Bits::filled(n, true);
            a.stmts(stmts, 0);
            a.finish();
        }
        if !any {
            // javac's default constructor, or an anonymous class.
            a.finish();
        }
    }
    slots
        .iter()
        .filter_map(|(f, slot)| Some((*f, *a.broken.get(slot)?)))
        .collect()
}

/// javac's assignment analysis over the initialisers of one class, or one of its
/// constructors after them.
struct Analyser<'x> {
    program: &'x Program<'x>,
    /// The analysed fields.
    slots: &'x BTreeMap<FieldId, usize>,
    is_static: bool,
    /// The fields declared before the code: a static field declared later is read by its
    /// qualified name, which no rule covers.
    declared: Bits,
    state: State,
    /// The fields unassigned at every point of the enclosing `try` statement so far.
    try_unassigned: Bits,
    /// The jumps not yet at their target, with the state each leaves with.
    exits: Vec<(Exit, State)>,
    in_lambda: bool,
    /// The slots that break a rule, each with the first one found.
    broken: BTreeMap<usize, &'static str>,
    /// What the instance initialisers assign, which run after `super(..)`.
    after_super: Option<State>,
}

impl Analyser<'_> {
    fn dead(&self) -> State {
        State {
            assigned: Bits::filled(self.slots.len(), true),
            unassigned: Bits::filled(self.slots.len(), true),
        }
    }

    /// Leaves the current state and makes the code after it unreachable.
    fn leave(&mut self) -> State {
        let dead = self.dead();
        std::mem::replace(&mut self.state, dead)
    }

    fn assign(&mut self, slot: usize) {
        if self.in_lambda {
            self.broken.entry(slot).or_insert("stored in a lambda");
        } else if !self.state.unassigned.has(slot) {
            self.broken.entry(slot).or_insert("stored more than once");
        }
        self.state.assigned.set(slot, true);
        self.state.unassigned.set(slot, false);
        self.try_unassigned.set(slot, false);
    }

    fn read(&mut self, slot: usize) {
        if self.declared.has(slot) && !self.state.assigned.has(slot) {
            self.broken
                .entry(slot)
                .or_insert("read before it is stored");
        }
    }

    /// The end of the static initialisers, or of a constructor: every field is assigned
    /// there and at every `return`.
    fn finish(&mut self) {
        let end = self.leave();
        let exits = std::mem::take(&mut self.exits);
        for state in exits
            .iter()
            .filter(|(e, _)| *e == Exit::Return)
            .map(|(_, s)| s)
            .chain([&end])
        {
            for slot in 0..self.slots.len() {
                if !state.assigned.has(slot) {
                    self.broken
                        .entry(slot)
                        .or_insert("not stored on every path");
                }
            }
        }
    }

    /// Merges into the state the exits since `from` that `here` accepts.
    fn arrive(&mut self, from: usize, here: impl Fn(Exit) -> bool) {
        let mut k = from;
        while let Some((e, _)) = self.exits.get(k) {
            if here(*e) {
                let (_, s) = self.exits.remove(k);
                self.state.merge(&s);
            } else {
                k += 1;
            }
        }
    }

    fn stmts(&mut self, stmts: &[Stmt], depth: usize) {
        for s in stmts {
            self.stmt(s, depth + 1);
        }
    }

    fn stmt(&mut self, s: &Stmt, depth: usize) {
        if depth > walk::WALK_DEPTH {
            return;
        }
        let from = self.exits.len();
        match s {
            Stmt::If { cond, then, else_ } => {
                let (yes, no) = self.cond(cond, depth);
                self.state = yes;
                self.stmts(then, depth);
                let after = std::mem::replace(&mut self.state, no);
                self.stmts(else_, depth);
                self.state.merge(&after);
            }
            Stmt::While { cond, body, label } => {
                self.repeat(|a| {
                    let (yes, no) = a.cond(cond, depth);
                    a.state = yes;
                    a.stmts(body, depth);
                    a.arrive(from, |e| continues(e, *label));
                    no
                });
                self.arrive(from, |e| breaks(e, *label));
            }
            Stmt::DoWhile { body, cond, label } => {
                self.repeat(|a| {
                    a.stmts(body, depth);
                    a.arrive(from, |e| continues(e, *label));
                    let (yes, no) = a.cond(cond, depth);
                    a.state = yes;
                    no
                });
                self.arrive(from, |e| breaks(e, *label));
            }
            Stmt::For {
                init,
                cond,
                update,
                body,
                label,
            } => {
                self.stmts(init, depth);
                self.repeat(|a| {
                    let no = if let Some(c) = cond {
                        let (yes, no) = a.cond(c, depth);
                        a.state = yes;
                        no
                    } else {
                        a.dead()
                    };
                    a.stmts(body, depth);
                    a.arrive(from, |e| continues(e, *label));
                    for u in update {
                        a.expr(u, depth);
                    }
                    no
                });
                self.arrive(from, |e| breaks(e, *label));
            }
            Stmt::ForEach {
                iter, body, label, ..
            } => {
                self.expr(iter, depth);
                self.repeat(|a| {
                    let no = a.state.clone();
                    a.stmts(body, depth);
                    a.arrive(from, |e| continues(e, *label));
                    no
                });
                self.arrive(from, |e| breaks(e, *label));
            }
            Stmt::Switch { subject, cases } => {
                self.expr(subject, depth);
                let start = self.leave();
                for case in cases {
                    self.state.merge(&start);
                    self.stmts(&case.body, depth);
                }
                if !cases.iter().any(|c| c.is_default) {
                    self.state.merge(&start);
                }
                self.arrive(from, |e| e == Exit::Break(None));
            }
            Stmt::Try {
                resources,
                body,
                catches,
                finally,
            } => self.try_(resources, body, catches, finally.as_deref(), depth),
            Stmt::Labeled { label, stmt } => {
                self.stmt(stmt, depth + 1);
                self.arrive(from, |e| e == Exit::Break(Some(*label)));
            }
            Stmt::Break(l) => {
                let state = self.leave();
                self.exits.push((Exit::Break(*l), state));
            }
            Stmt::Continue(l) => {
                let state = self.leave();
                self.exits.push((Exit::Continue(*l), state));
            }
            Stmt::Return(e) => {
                if let Some(e) = e {
                    self.expr(e, depth);
                }
                let state = self.leave();
                self.exits.push((Exit::Return, state));
            }
            Stmt::Throw(e) => {
                self.expr(e, depth);
                self.leave();
            }
            Stmt::Assert { cond, message } => {
                let mut after = self.state.clone();
                let (yes, no) = self.cond(cond, depth);
                self.state = no;
                if let Some(m) = message {
                    self.expr(m, depth);
                }
                after.unassigned.and(&yes.unassigned);
                self.state = after;
            }
            Stmt::CtorCall { kind, .. } => {
                s.for_each_expr(|e| self.expr(e, depth));
                match kind {
                    CtorKind::Super => {
                        if let Some(init) = self.after_super.clone() {
                            self.state.assigned.or(&init.assigned);
                            self.state.unassigned.and(&init.unassigned);
                        }
                    }
                    // The other constructor assigned every field.
                    CtorKind::This => {
                        for slot in 0..self.slots.len() {
                            self.assign(slot);
                        }
                    }
                }
            }
            _ => {
                s.for_each_expr(|e| self.expr(e, depth));
                for list in s.child_lists() {
                    self.stmts(list, depth);
                }
            }
        }
    }

    /// A loop whose one round `round` analyses, from the loop's start to the jump back, and
    /// whose result is the state in which the loop ends by its condition. A field stored in
    /// the loop is not definitely unassigned at its start: then the round is analysed again
    /// from there, once, as javac does.
    fn repeat(&mut self, mut round: impl FnMut(&mut Self) -> State) {
        let from = self.exits.len();
        let mut start = self.state.clone();
        let mut no = round(self);
        let mut again = start.unassigned.clone();
        again.and(&self.state.unassigned);
        if again != start.unassigned {
            start.unassigned = again;
            self.exits.truncate(from);
            self.state = start;
            no = round(self);
        }
        self.state = no;
    }

    fn try_(
        &mut self,
        resources: &[dexrs_ast::TryResource],
        body: &[Stmt],
        catches: &[dexrs_ast::CatchClause],
        finally: Option<&[Stmt]>,
        depth: usize,
    ) {
        let from = self.exits.len();
        let start = self.state.clone();
        let outer = std::mem::replace(&mut self.try_unassigned, start.unassigned.clone());
        for e in resources.iter().filter_map(|r| r.init.as_ref()) {
            self.expr(e, depth);
        }
        self.stmts(body, depth);
        self.try_unassigned.and(&self.state.unassigned);
        let mut end = self.state.clone();
        let caught = State {
            assigned: start.assigned.clone(),
            unassigned: self.try_unassigned.clone(),
        };
        for c in catches {
            self.state = caught.clone();
            self.stmts(&c.body, depth);
            end.merge(&self.state);
        }
        if let Some(f) = finally {
            self.state = State {
                assigned: start.assigned,
                unassigned: self.try_unassigned.clone(),
            };
            // The finally block's own jumps come after those that run it.
            let through = self.exits.split_off(from);
            self.stmts(f, depth);
            if can_complete_normally(f) {
                let own = self.exits.split_off(from);
                for (e, mut s) in through {
                    s.assigned.or(&self.state.assigned);
                    s.unassigned.and(&self.state.unassigned);
                    self.exits.push((e, s));
                }
                self.exits.extend(own);
                self.state.unassigned.and(&end.unassigned);
                self.state.assigned.or(&end.assigned);
            }
        } else {
            self.state = end;
        }
        self.try_unassigned.and(&outer);
        self.try_unassigned.and(&self.state.unassigned);
    }

    /// The slot of the analysed field `e` names by its simple name or through `this`.
    fn slot(&self, e: &Expr) -> Option<usize> {
        let (obj, f) = walk::as_field(e)?;
        let own = match obj {
            None => self.is_static,
            Some(o) => !self.is_static && matches!(o.kind, ExprKind::This),
        };
        if !own {
            return None;
        }
        self.slots
            .get(&f)
            .or_else(|| self.slots.get(&declared(self.program, f)))
            .copied()
    }

    /// Analyses condition `e`: the states in which it is true and false. The state is left
    /// unspecified.
    fn cond(&mut self, e: &Expr, depth: usize) -> (State, State) {
        if depth > walk::WALK_DEPTH {
            return (self.state.clone(), self.state.clone());
        }
        match &e.kind {
            ExprKind::Lit(Literal::Bool(b)) => {
                let here = self.leave();
                let never = self.dead();
                if *b { (here, never) } else { (never, here) }
            }
            ExprKind::Unary { op: JUnOp::Not, e } => {
                let (yes, no) = self.cond(e, depth + 1);
                (no, yes)
            }
            ExprKind::Binary {
                op: op @ (JBinOp::CondAnd | JBinOp::CondOr),
                l,
                r,
            } => {
                let and = *op == JBinOp::CondAnd;
                let (yes, no) = self.cond(l, depth + 1);
                let (next, mut done) = if and { (yes, no) } else { (no, yes) };
                self.state = next;
                let (yes, no) = self.cond(r, depth + 1);
                if and {
                    done.merge(&no);
                    (yes, done)
                } else {
                    done.merge(&yes);
                    (done, no)
                }
            }
            ExprKind::Cond { c, t, e: f } if e.ty == JType::BOOLEAN => {
                let (yes, no) = self.cond(c, depth + 1);
                self.state = yes;
                let (mut when, mut unless) = self.cond(t, depth + 1);
                self.state = no;
                let (yes, no) = self.cond(f, depth + 1);
                when.merge(&yes);
                unless.merge(&no);
                (when, unless)
            }
            _ => {
                self.expr(e, depth + 1);
                (self.state.clone(), self.state.clone())
            }
        }
    }

    fn expr(&mut self, e: &Expr, depth: usize) {
        if depth > walk::WALK_DEPTH {
            return;
        }
        match &e.kind {
            ExprKind::Assign { target, op, value } => {
                let slot = self.slot(target);
                match slot {
                    Some(slot) if op.is_some() => self.read(slot),
                    Some(_) => {}
                    None if matches!(target.kind, ExprKind::Local(_)) => {}
                    None => self.expr(target, depth + 1),
                }
                self.expr(value, depth + 1);
                if let Some(slot) = slot {
                    self.assign(slot);
                }
            }
            ExprKind::Unary { op, e: x } if op.is_increment() => {
                self.expr(x, depth + 1);
                if let Some(slot) = self.slot(x) {
                    self.assign(slot);
                }
            }
            ExprKind::Unary { op: JUnOp::Not, .. }
            | ExprKind::Binary {
                op: JBinOp::CondAnd | JBinOp::CondOr,
                ..
            } => {
                let (mut yes, no) = self.cond(e, depth);
                yes.merge(&no);
                self.state = yes;
            }
            ExprKind::Cond { c, t, e: f } => {
                let (yes, no) = self.cond(c, depth + 1);
                self.state = yes;
                self.expr(t, depth + 1);
                let after = std::mem::replace(&mut self.state, no);
                self.expr(f, depth + 1);
                self.state.merge(&after);
            }
            ExprKind::Lambda { body, .. } => {
                let state = self.state.clone();
                let try_unassigned = self.try_unassigned.clone();
                let exits = std::mem::take(&mut self.exits);
                let outer = std::mem::replace(&mut self.in_lambda, true);
                match body {
                    LambdaBody::Expr(x) => self.expr(x, depth + 1),
                    LambdaBody::Block(stmts) => self.stmts(stmts, depth + 1),
                }
                self.in_lambda = outer;
                self.exits = exits;
                self.try_unassigned = try_unassigned;
                self.state = state;
            }
            _ => {
                if let Some(slot) = self.slot(e) {
                    self.read(slot);
                } else {
                    e.for_each_child(|x| self.expr(x, depth + 1));
                }
            }
        }
    }
}

/// Whether exit `e` is a `break` out of the loop labeled `label`.
fn breaks(e: Exit, label: Option<LabelId>) -> bool {
    matches!(e, Exit::Break(l) if l.is_none() || l == label)
}

/// Whether exit `e` is a `continue` of the loop labeled `label`.
fn continues(e: Exit, label: Option<LabelId>) -> bool {
    matches!(e, Exit::Continue(l) if l.is_none() || l == label)
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    reason = "test failures are the test's"
)]
mod tests {
    use dexrs_ast::{CatchClause, FieldAst, LocalDecl, LocalId, MethodAst};
    use dexrs_model::{MethodId, TypeId};

    use super::*;

    const F: FieldId = FieldId(0);

    fn int(v: i32) -> Expr {
        Expr::lit(Literal::Int(v), JType::INT)
    }

    /// The field `F` as code of its class names it.
    fn field(is_static: bool) -> Expr {
        let this = Expr::synth(ExprKind::This, JType::class(TypeId(0)));
        Expr::synth(
            ExprKind::Field {
                obj: (!is_static).then(|| Box::new(this)),
                field: F,
            },
            JType::INT,
        )
    }

    fn store(is_static: bool, v: i32) -> Stmt {
        Stmt::Expr(Expr::synth(
            ExprKind::Assign {
                target: Box::new(field(is_static)),
                op: None,
                value: Box::new(int(v)),
            },
            JType::INT,
        ))
    }

    fn flag() -> Expr {
        Expr::local(LocalId(0), JType::BOOLEAN)
    }

    /// Whether `F` stays final in a class whose methods are `bodies`, and its comment.
    fn after(is_static: bool, bodies: Vec<(MethodKind, Vec<Stmt>)>) -> (bool, Option<String>) {
        let mut program = Program::new();
        program.finish().unwrap();
        let access = if is_static {
            AccessFlags::FINAL.with(AccessFlags::STATIC)
        } else {
            AccessFlags::FINAL
        };
        let mut class = ClassAst::new(ClassId(0), TypeId(0), AccessFlags::PUBLIC);
        class
            .members
            .push(MemberAst::Field(FieldAst::new(F, access, JType::INT)));
        for (i, (kind, stmts)) in bodies.into_iter().enumerate() {
            let id = MethodId(u32::try_from(i).unwrap());
            let mut m = MethodAst::new(id, kind, AccessFlags::PUBLIC, JType::VOID);
            m.body.add_local(LocalDecl::param(JType::BOOLEAN));
            m.body.stmts = stmts;
            class.members.push(MemberAst::Method(m));
        }
        let mut unit = UnitAst::new(ClassId(0), vec![class]);
        relax(&program, &mut unit, &|_| false);
        let f = unit.classes[0].fields().next().unwrap();
        (
            f.access.is_final(),
            f.comments.first().map(ToString::to_string),
        )
    }

    fn choose(then: Vec<Stmt>, else_: Vec<Stmt>) -> Stmt {
        Stmt::If {
            cond: flag(),
            then,
            else_,
        }
    }

    #[test]
    fn a_static_final_field_keeps_final_when_every_path_stores_it_once() {
        use MethodKind::{Static, StaticInit};
        let init = |stmts| after(true, vec![(StaticInit, stmts)]);
        let throws = || Stmt::Throw(Expr::lit(Literal::Null, JType::Null));
        let caught = |body, handler| Stmt::Try {
            resources: Vec::new(),
            body,
            catches: vec![CatchClause {
                types: vec![JType::class(TypeId(1))],
                param: LocalId(0),
                body: handler,
            }],
            finally: None,
        };
        for stmts in [
            vec![store(true, 1)],
            vec![choose(vec![store(true, 1)], vec![store(true, 2)])],
            vec![choose(vec![throws()], vec![]), store(true, 1)],
            vec![caught(vec![store(true, 1)], vec![throws()])],
            // A loop left right after the store.
            vec![Stmt::While {
                cond: Expr::lit(Literal::Bool(true), JType::BOOLEAN),
                body: vec![store(true, 1), Stmt::Break(None)],
                label: None,
            }],
        ] {
            assert_eq!(init(stmts.clone()), (true, None), "{stmts:?}");
        }
        for (stmts, why) in [
            (
                vec![choose(vec![store(true, 1)], vec![])],
                "not stored on every path",
            ),
            (
                vec![store(true, 1), store(true, 2)],
                "stored more than once",
            ),
            // The handler can run after the store.
            (
                vec![caught(vec![store(true, 1)], vec![store(true, 2)])],
                "stored more than once",
            ),
            (
                vec![Stmt::While {
                    cond: flag(),
                    body: vec![store(true, 1)],
                    label: None,
                }],
                "stored more than once",
            ),
            (
                vec![Stmt::Expr(field(true)), store(true, 1)],
                "read before it is stored",
            ),
        ] {
            assert_eq!(init(stmts), (false, Some(format!("{NOTE}{why}"))));
        }
        // An obfuscator's `init$0()`, called by the static initialiser.
        let (kept, why) = after(
            true,
            vec![(StaticInit, vec![]), (Static, vec![store(true, 1)])],
        );
        assert!(!kept && why.unwrap().contains("outside the initialisers"));
    }

    #[test]
    fn an_instance_final_field_is_checked_in_every_constructor() {
        let ctor = |kind, rest: Vec<Stmt>| {
            let mut stmts = vec![Stmt::CtorCall {
                kind,
                outer: None,
                ctor: None,
                args: Vec::new(),
                implicit: false,
            }];
            stmts.extend(rest);
            (MethodKind::Constructor, stmts)
        };
        let own = || ctor(CtorKind::Super, vec![store(false, 1)]);
        assert!(after(false, vec![own(), ctor(CtorKind::This, vec![])]).0);
        // R8 dropped the store of a default value from one constructor; another stores the
        // field again after `this(..)`.
        assert!(!after(false, vec![own(), ctor(CtorKind::Super, vec![])]).0);
        assert!(
            !after(
                false,
                vec![own(), ctor(CtorKind::This, vec![store(false, 2)])]
            )
            .0
        );
        assert!(
            !after(
                false,
                vec![own(), ctor(CtorKind::Super, vec![Stmt::Return(None)])]
            )
            .0
        );
    }
}
