//! Local variable naming (`docs/DECOMPILE.md` §7, "Names").
//!
//! One pass per piece of code (a method body, a field initialiser, an enum constant's
//! arguments) assigns every local a name before printing:
//!
//! 1. A pre-walk numbers the references in source order, finds the last reference of each
//!    local, decides which `for` initialisers print before their loop (their variables are
//!    used after it, or the initialiser cannot be written in the header), and collects the
//!    static fields of the current class the code names (they print by simple name, so no
//!    local may take their names).
//! 2. A scoped walk names each local where it is declared, avoiding the names live in
//!    enclosing scopes; a name freed when its scope ends may be reused by a sibling. A
//!    local declared more than once (in disjoint sibling scopes, as duplicated code does)
//!    keeps one name, which stays taken for the rest of the code once given.
//!
//! A local's base is its hint (the program's name or a provider's proposal,
//! `docs/PLUGINS.md` §4.3) when that is a Java identifier and not a restricted identifier,
//! else `e` for a catch parameter, else a name from its type. A base already taken gets the
//! next free numeric suffix from 2 (`str`, `str2`). With numbering on
//! ([`NameInputs::number_duplicates`]), a base more than one local of the code takes gets a
//! suffix from 1 for every one of them, in declaration order (`str1`, `str2`), each the
//! next number whose name is free; a base one local takes stays plain.

use std::collections::{HashMap, HashSet};

use dexrs_model::{FieldId, Prim, Symbols, TypeId};

use crate::alias::{AliasTable, RESTRICTED_IDENTIFIERS, is_java_identifier};
use crate::expr::{Expr, ExprKind, LambdaBody, LocalId};
use crate::stmt::{LocalDecl, LocalRole, NameHint, Stmt};
use crate::ty::JType;

/// The names of one piece of code's locals and the layout decisions taken with them.
#[derive(Debug, Default)]
pub(crate) struct LocalNames {
    /// The name of each local, by `LocalId`.
    pub names: Vec<Box<str>>,
    /// The `for` statements (by address) whose initialiser prints before the loop.
    pub hoisted: HashSet<usize>,
    /// The expression statements (by address) that print as a fresh declaration, with the
    /// fresh variable's name.
    pub unused: HashMap<usize, Box<str>>,
}

impl LocalNames {
    /// The name of `id`.
    pub(crate) fn name(&self, id: LocalId) -> &str {
        self.names.get(id.index()).map_or("local$unknown", |n| n)
    }
}

/// The address of a statement, the identity the printer and the namer share.
pub(crate) fn addr(s: &Stmt) -> usize {
    std::ptr::from_ref(s) as usize
}

/// What the namer needs from outside the code.
pub(crate) struct NameInputs<'a> {
    pub symbols: &'a Symbols,
    pub aliases: &'a AliasTable,
    /// Names no local may take: the simple names and root packages of the types the unit
    /// prints, its classes and type parameters.
    pub avoid: &'a HashSet<Box<str>>,
    /// The class whose code this is; its static fields print by simple name.
    pub class: Option<TypeId>,
    /// The names the lexically enclosing code gives its locals (for captures).
    pub enclosing: Option<&'a LocalNames>,
    /// Parameters whose names Java fixes: those of a record's canonical constructor carry
    /// the components' names (JLS §8.10.4). They get exactly these names, whatever else
    /// would avoid them, and every other local avoids them.
    pub fixed: &'a [(LocalId, Box<str>)],
    /// The nesting levels the printer will follow in this code; deeper parts print as a
    /// marker and are not walked.
    pub limit: usize,
    /// Whether a base that several locals take is numbered from 1 for all of them
    /// (`PrintOptions::number_duplicates`, `docs/PLUGINS.md` §4.3).
    pub number_duplicates: bool,
    /// Whether Kotlin identifier rules apply (`print_kotlin`).
    pub kotlin: bool,
    /// Whether this code is a Kotlin property accessor body (`field` is reserved there).
    pub in_accessor: bool,
    /// Kotlin: the properties that fields back; an access to such a field prints the
    /// property's name.
    pub field_props: Option<&'a HashMap<FieldId, super::kotlin::FieldProp<'a>>>,
}

/// Names the locals of a piece of code: `params` (in order), then everything `stmts` and
/// `exprs` declare.
pub(crate) fn name_locals(
    inputs: &NameInputs<'_>,
    locals: &[LocalDecl],
    params: &[LocalId],
    stmts: &[Stmt],
    exprs: &[&Expr],
) -> LocalNames {
    name_locals_with_blocks(inputs, locals, params, stmts, &[], exprs)
}

/// Like [`name_locals`], also walking each statement slice in `scoped_blocks` in its own
/// lexical scope without cloning the statements (for Kotlin `init` blocks).
pub(crate) fn name_locals_with_blocks(
    inputs: &NameInputs<'_>,
    locals: &[LocalDecl],
    params: &[LocalId],
    stmts: &[Stmt],
    scoped_blocks: &[&[Stmt]],
    exprs: &[&Expr],
) -> LocalNames {
    let mut pre = PreWalk {
        symbols: inputs.symbols,
        locals,
        class: inputs.class,
        seq: 0,
        last_use: vec![0; locals.len()],
        decls: vec![0; locals.len()],
        fors: Vec::new(),
        statics: HashSet::new(),
        catch_params: vec![false; locals.len()],
        depth: 0,
        limit: inputs.limit,
    };
    for s in stmts {
        pre.stmt(s);
    }
    for block in scoped_blocks {
        for s in *block {
            pre.stmt(s);
        }
    }
    for e in exprs {
        pre.expr(e);
    }
    // The unit-wide names are borrowed, not copied: copying them for every piece of code
    // made printing quadratic in the size of the unit.
    let statics: HashSet<Box<str>> = pre
        .statics
        .iter()
        .flat_map(|f| {
            let prop = inputs.field_props.and_then(|p| p.get(f));
            let own = prop
                .is_none_or(|p| !p.write)
                .then(|| inputs.aliases.field_name(inputs.symbols, *f));
            [prop.map(|p| p.name), own]
        })
        .flatten()
        .map(Into::into)
        .collect();
    let mut hoisted = HashSet::new();
    for (a, init_locals, end, inline) in &pre.fors {
        let used_after = init_locals
            .iter()
            .any(|l| pre.last_use.get(l.index()).is_some_and(|u| u > end));
        if inputs.kotlin || used_after || !inline {
            hoisted.insert(*a);
        }
    }
    let mut n = Namer {
        inputs,
        locals,
        statics,
        multi: pre.decls.iter().map(|d| *d > 1).collect(),
        catch_params: pre.catch_params,
        names: vec![None; locals.len()],
        live: HashSet::new(),
        scopes: vec![Vec::new()],
        counters: HashMap::new(),
        numbered: HashSet::new(),
        hoisted,
        unused: HashMap::new(),
        given: Vec::new(),
        also_taken: HashSet::new(),
        depth: 0,
        limit: inputs.limit,
        in_it_lambda: 0,
    };
    if inputs.number_duplicates {
        // The locals the code names: a variable counts once the code declares or reads it;
        // a table entry nothing reaches (a local an idiom pass inlined) is never printed.
        let reached: Vec<bool> = pre
            .decls
            .iter()
            .zip(&pre.last_use)
            .map(|(d, u)| *d > 0 || *u > 0)
            .collect();
        n.count_bases(params, &reached);
    }
    for p in params {
        match inputs.fixed.iter().find(|(l, _)| l == p) {
            Some((_, name)) => n.declare_fixed(*p, name),
            None => n.declare(*p, false),
        }
    }
    for (i, d) in locals.iter().enumerate() {
        if let Some(id) = LocalId::from_index(i) {
            match d.role {
                LocalRole::Param => n.declare(id, false),
                LocalRole::Captured(outer) => n.capture(id, outer),
                LocalRole::Var => {}
            }
        }
    }
    for s in stmts {
        n.stmt(s);
    }
    for block in scoped_blocks {
        n.block(block);
    }
    for e in exprs {
        n.expr(e);
    }
    // Locals never declared nor used still get names, unique in the whole code.
    for i in 0..locals.len() {
        if let Some(id) = LocalId::from_index(i) {
            n.name_unscoped(id);
        }
    }
    LocalNames {
        names: n
            .names
            .into_iter()
            .map(|x| x.unwrap_or_else(|| "local$unknown".into()))
            .collect(),
        hoisted: n.hoisted,
        unused: n.unused,
    }
}

/// Whether a `for` initialiser can be written in the loop header: one declaration, several
/// declarations of one type and finality, or expression statements only.
pub(crate) fn init_is_inline(init: &[Stmt], locals: &[LocalDecl]) -> bool {
    let decls: Vec<&LocalDecl> = init
        .iter()
        .filter_map(|s| match s {
            Stmt::Declare { local, .. } => locals.get(local.index()),
            _ => None,
        })
        .collect();
    if decls.len() == init.len() {
        return match decls.split_first() {
            None => true,
            Some((first, rest)) => rest
                .iter()
                .all(|d| d.ty == first.ty && d.is_final == first.is_final),
        };
    }
    init.iter()
        .all(|s| matches!(s, Stmt::Expr(e) if e.is_statement_expression()))
}

struct PreWalk<'a> {
    symbols: &'a Symbols,
    locals: &'a [LocalDecl],
    class: Option<TypeId>,
    seq: u32,
    last_use: Vec<u32>,
    /// How many times each local is declared (saturating).
    decls: Vec<u8>,
    /// `for` statements: address, locals the initialiser declares, the sequence number at
    /// the end of the loop, and whether the initialiser can stay in the header.
    fors: Vec<(usize, Vec<LocalId>, u32, bool)>,
    statics: HashSet<FieldId>,
    /// Which locals are catch parameters (their base is `e` without a hint).
    catch_params: Vec<bool>,
    depth: usize,
    limit: usize,
}

impl PreWalk<'_> {
    fn tick(&mut self) {
        self.seq = self.seq.saturating_add(1);
    }

    fn declared(&mut self, l: LocalId) {
        if let Some(d) = self.decls.get_mut(l.index()) {
            *d = d.saturating_add(1);
        }
    }

    fn stmt(&mut self, s: &Stmt) {
        if self.depth > self.limit {
            return;
        }
        self.depth += 1;
        self.tick();
        s.for_each_expr(|e| self.expr(e));
        if let Stmt::Labeled { stmt, .. } = s {
            self.stmt(stmt);
        } else if let Stmt::For { init, body, .. } = s {
            // The header's expressions were visited above; the initialiser and body in
            // source order here (updates run after the body but print before it, which
            // does not matter for "used after the loop").
            for x in init {
                self.stmt(x);
            }
            for x in body {
                self.stmt(x);
            }
            let declared = init
                .iter()
                .filter_map(|x| match x {
                    Stmt::Declare { local, .. } => Some(*local),
                    _ => None,
                })
                .collect();
            self.tick();
            let inline = init_is_inline(init, self.locals);
            self.fors.push((addr(s), declared, self.seq, inline));
        } else {
            for list in s.child_lists() {
                for x in list {
                    self.stmt(x);
                }
            }
        }
        match s {
            Stmt::Try {
                resources, catches, ..
            } => {
                for r in resources {
                    self.use_local(r.local);
                    if r.init.is_some() {
                        self.declared(r.local);
                    }
                }
                for c in catches {
                    self.declared(c.param);
                    if let Some(slot) = self.catch_params.get_mut(c.param.index()) {
                        *slot = true;
                    }
                }
            }
            Stmt::Declare { local, .. } => {
                self.use_local(*local);
                self.declared(*local);
            }
            Stmt::ForEach { var, .. } | Stmt::ForIn { var, .. } => self.declared(*var),
            _ => {}
        }
        self.depth -= 1;
    }

    fn use_local(&mut self, l: LocalId) {
        self.tick();
        if let Some(u) = self.last_use.get_mut(l.index()) {
            *u = self.seq;
        }
    }

    fn expr(&mut self, e: &Expr) {
        if self.depth > self.limit {
            return;
        }
        self.depth += 1;
        match &e.kind {
            ExprKind::Local(l) => self.use_local(*l),
            ExprKind::Lambda {
                params,
                body: LambdaBody::Expr(_),
                ..
            } => {
                for p in params {
                    self.declared(*p);
                }
            }
            ExprKind::Field { obj: None, field } => {
                let class = self.symbols.get_field(*field).map(|f| f.class);
                if class.is_some() && class == self.class {
                    self.statics.insert(*field);
                }
            }
            ExprKind::Lambda {
                params,
                body: LambdaBody::Block(stmts),
                ..
            } => {
                for p in params {
                    self.declared(*p);
                }
                for s in stmts {
                    self.stmt(s);
                }
            }
            ExprKind::When(w) => {
                if let Some(b) = w.subject.as_ref().and_then(|s| s.binding) {
                    self.declared(b);
                }
            }
            ExprKind::TryExpr { catches, .. } => {
                for c in catches {
                    self.declared(c.param);
                    if let Some(slot) = self.catch_params.get_mut(c.param.index()) {
                        *slot = true;
                    }
                }
            }
            ExprKind::KLambda(l) => {
                for p in &l.params {
                    self.declared(p.local);
                }
            }
            _ => {}
        }
        e.for_each_child(|c| self.expr(c));
        e.for_each_block(|b| {
            for s in &b.stmts {
                self.stmt(s);
            }
            if let Some(v) = &b.value {
                self.expr(v);
            }
        });
        for list in e.kind.stmt_lists() {
            for s in list {
                self.stmt(s);
            }
        }
        self.depth -= 1;
    }
}

struct Namer<'a> {
    inputs: &'a NameInputs<'a>,
    locals: &'a [LocalDecl],
    /// The names of the static fields of the class this code names by simple name.
    statics: HashSet<Box<str>>,
    /// The locals declared more than once.
    multi: Vec<bool>,
    /// The catch parameters.
    catch_params: Vec<bool>,
    names: Vec<Option<Box<str>>>,
    live: HashSet<Box<str>>,
    scopes: Vec<Vec<Box<str>>>,
    counters: HashMap<Box<str>, u32>,
    /// With numbering on, the bases more than one local takes.
    numbered: HashSet<Box<str>>,
    hoisted: HashSet<usize>,
    unused: HashMap<usize, Box<str>>,
    /// Every name [`Self::fresh_from`] gave, in order: the names an initialiser's lambdas
    /// declare are those given while it was walked.
    given: Vec<Box<str>>,
    /// Names a declaration avoids besides the live ones (those its initialiser's lambdas
    /// declared), set only while it is named.
    also_taken: HashSet<Box<str>>,
    depth: usize,
    limit: usize,
    /// Number of enclosing Kotlin lambdas that declare an implicit `it` parameter (`it` is
    /// renamed for locals declared inside).
    in_it_lambda: u32,
}

impl Namer<'_> {
    fn push(&mut self) {
        self.scopes.push(Vec::new());
    }

    fn pop(&mut self) {
        if let Some(names) = self.scopes.pop() {
            for n in names {
                self.live.remove(&n);
            }
        }
    }

    fn taken(&self, c: &str) -> bool {
        if self.live.contains(c)
            || self.also_taken.contains(c)
            || self.inputs.avoid.contains(c)
            || self.statics.contains(c)
        {
            return true;
        }
        if self.inputs.kotlin {
            !super::kotlin::is_kotlin_identifier(c)
                || (self.inputs.in_accessor && c == "field")
                || (self.in_it_lambda > 0 && c == "it")
        } else {
            !is_java_identifier(c) || RESTRICTED_IDENTIFIERS.contains(&c)
        }
    }

    /// With numbering on: records the bases more than one local takes, counting every
    /// local the code names from a base: the parameters, and the variables the code
    /// declares or reads (`reached`, by `LocalId`), not a capture that takes the enclosing
    /// code's name, nor a parameter whose name Java fixes.
    fn count_bases(&mut self, params: &[LocalId], reached: &[bool]) {
        let mut seen: HashMap<String, u32> = HashMap::new();
        let fixed =
            |id: LocalId| params.contains(&id) && self.inputs.fixed.iter().any(|(l, _)| *l == id);
        for (i, d) in self.locals.iter().enumerate() {
            let Some(id) = LocalId::from_index(i) else {
                continue;
            };
            let skip = match d.role {
                LocalRole::Captured(outer) => self
                    .inputs
                    .enclosing
                    .is_some_and(|e| e.names.get(outer.index()).is_some()),
                LocalRole::Var => {
                    !params.contains(&id) && !reached.get(i).copied().unwrap_or(false)
                }
                LocalRole::Param => false,
            };
            if skip || fixed(id) {
                continue;
            }
            let catch = self.catch_params.get(i).copied().unwrap_or(false);
            let base = self.base(id, catch);
            let count = seen.entry(base).or_insert(0);
            *count = count.saturating_add(1);
        }
        self.numbered = seen
            .into_iter()
            .filter(|(_, n)| *n > 1)
            .map(|(b, _)| b.into())
            .collect();
    }

    /// A fresh name from `base`, made live in the current scope.
    fn fresh(&mut self, base: &str) -> Box<str> {
        self.fresh_from(base, false)
    }

    /// A fresh name from `base`, made live in the current scope: `base` itself when it is
    /// free and not `numbered`, else `base` with the next free number (from 1 when
    /// `numbered`, from 2 otherwise).
    fn fresh_from(&mut self, base: &str, numbered: bool) -> Box<str> {
        let name: Box<str> = if numbered || self.taken(base) {
            let first = if numbered { 1 } else { 2 };
            let mut k = self.counters.get(base).copied().unwrap_or(first);
            loop {
                let c = format!("{base}{k}");
                k = k.saturating_add(1);
                if !self.taken(&c) || k == u32::MAX {
                    self.counters.insert(base.into(), k);
                    break c.into();
                }
            }
        } else {
            base.into()
        };
        self.live.insert(name.clone());
        if let Some(s) = self.scopes.last_mut() {
            s.push(name.clone());
        }
        self.given.push(name.clone());
        name
    }

    /// Declares `id`, whose initialiser was walked after `mark` names had been given: the
    /// local's scope includes its own initialiser (JLS §6.3, and a resource's §14.20.3), so
    /// it may not take a name a lambda there declared (§6.4), which that lambda's scope no
    /// longer holds live. Where no lambda took the name it would get, it gets that name.
    fn declare_after_init(&mut self, id: LocalId, mark: usize) {
        let inner = self.given.get(mark..).unwrap_or(&[]);
        if inner.is_empty() {
            self.declare(id, false);
            return;
        }
        self.also_taken = inner.iter().cloned().collect();
        self.declare(id, false);
        self.also_taken.clear();
    }

    fn declare(&mut self, id: LocalId, catch_param: bool) {
        // A local declared again (in a sibling scope) keeps its name, which stayed live.
        if self.names.get(id.index()).is_none_or(Option::is_some) {
            return;
        }
        let base = self.base(id, catch_param);
        let numbered = self.numbered.contains(base.as_str());
        let name = self.fresh_from(&base, numbered);
        if self.multi.get(id.index()).copied().unwrap_or(false) {
            // Never freed: no other local may take the name before a later declaration.
            if let Some(s) = self.scopes.last_mut() {
                s.pop();
            }
        }
        if let Some(slot) = self.names.get_mut(id.index()) {
            *slot = Some(name);
        }
    }

    /// Gives `id` the name `name`, live in the current scope, unless it already has one.
    fn declare_fixed(&mut self, id: LocalId, name: &str) {
        if self.names.get(id.index()).is_none_or(Option::is_some) {
            return;
        }
        let name: Box<str> = name.into();
        self.live.insert(name.clone());
        if let Some(s) = self.scopes.last_mut() {
            s.push(name.clone());
        }
        if let Some(slot) = self.names.get_mut(id.index()) {
            *slot = Some(name);
        }
    }

    fn capture(&mut self, id: LocalId, outer: LocalId) {
        let name: Option<Box<str>> = self
            .inputs
            .enclosing
            .and_then(|e| e.names.get(outer.index()))
            .cloned();
        match name {
            Some(n) => {
                self.live.insert(n.clone());
                if let Some(s) = self.scopes.first_mut() {
                    s.push(n.clone());
                }
                if let Some(slot) = self.names.get_mut(id.index()) {
                    *slot = Some(n);
                }
            }
            None => self.declare(id, false),
        }
    }

    /// Names a local outside every nested scope (an undeclared one), keeping it live.
    fn name_unscoped(&mut self, id: LocalId) {
        if self.names.get(id.index()).is_none_or(Option::is_some) {
            return;
        }
        let saved = std::mem::replace(&mut self.scopes, vec![Vec::new()]);
        self.declare(id, false);
        let mut first = std::mem::replace(&mut self.scopes, saved);
        if let (Some(dst), Some(src)) = (self.scopes.first_mut(), first.first_mut()) {
            dst.append(src);
        }
    }

    fn base(&self, id: LocalId, catch_param: bool) -> String {
        let Some(decl) = self.locals.get(id.index()) else {
            return "obj".into();
        };
        let hint = match &decl.name_hint {
            Some(NameHint::Dex(h)) => self.inputs.symbols.get_string(*h),
            Some(h) => h.text(),
            None => None,
        };
        if let Some(s) = hint {
            let valid = if self.inputs.kotlin {
                super::kotlin::is_kotlin_identifier(s)
            } else {
                is_java_identifier(s) && !RESTRICTED_IDENTIFIERS.contains(&s)
            };
            if valid {
                return s.into();
            }
        }
        if catch_param {
            return "e".into();
        }
        let base = type_base(&decl.ty, self.inputs.symbols, self.inputs.aliases);
        // A Java identifier that no Kotlin identifier extends (a class name with a `$` or
        // a letter Kotlin does not take): `fresh_from` would search every number for a free
        // name and find none.
        if self.inputs.kotlin && !super::kotlin::is_kotlin_identifier(&format!("{base}1")) {
            return "obj".into();
        }
        base
    }

    fn block(&mut self, stmts: &[Stmt]) {
        self.push();
        for s in stmts {
            self.stmt(s);
        }
        self.pop();
    }

    fn stmt(&mut self, s: &Stmt) {
        if self.depth > self.limit {
            return;
        }
        self.depth += 1;
        self.stmt_inner(s);
        self.depth -= 1;
    }

    fn stmt_inner(&mut self, s: &Stmt) {
        match s {
            Stmt::Expr(e) => {
                self.expr(e);
                if !e.is_statement_expression() {
                    let name = self.fresh("unused");
                    self.unused.insert(addr(s), name);
                }
            }
            Stmt::Declare { local, init } => {
                let mark = self.given.len();
                if let Some(e) = init {
                    self.expr(e);
                }
                self.declare_after_init(*local, mark);
            }
            Stmt::If { cond, then, else_ } => {
                self.expr(cond);
                self.block(then);
                self.block(else_);
            }
            Stmt::While { cond, body, .. } => {
                self.expr(cond);
                self.block(body);
            }
            Stmt::DoWhile { body, cond, .. } => {
                self.block(body);
                self.expr(cond);
            }
            Stmt::For {
                init,
                cond,
                update,
                body,
                ..
            } => {
                let hoist = self.hoisted.contains(&addr(s));
                if !hoist {
                    self.push();
                }
                for x in init {
                    self.stmt(x);
                }
                if let Some(c) = cond {
                    self.expr(c);
                }
                for u in update {
                    self.expr(u);
                }
                self.block(body);
                if !hoist {
                    self.pop();
                }
            }
            Stmt::ForEach {
                var, iter, body, ..
            } => {
                self.expr(iter);
                self.push();
                self.declare(*var, false);
                self.block(body);
                self.pop();
            }
            Stmt::Switch { subject, cases } => {
                self.expr(subject);
                for c in cases {
                    self.block(&c.body);
                }
            }
            Stmt::Try {
                resources,
                body,
                catches,
                finally,
            } => {
                self.push();
                for r in resources {
                    if let Some(e) = &r.init {
                        let mark = self.given.len();
                        self.expr(e);
                        self.declare_after_init(r.local, mark);
                    }
                }
                self.block(body);
                self.pop();
                for c in catches {
                    self.push();
                    self.declare(c.param, true);
                    self.block(&c.body);
                    self.pop();
                }
                if let Some(f) = finally {
                    self.block(f);
                }
            }
            Stmt::Synchronized { lock, body } => {
                self.expr(lock);
                self.block(body);
            }
            Stmt::CtorCall { outer, args, .. } => {
                if let Some(o) = outer {
                    self.expr(o);
                }
                for a in args {
                    self.expr(a);
                }
            }
            Stmt::Return(Some(e)) | Stmt::Throw(e) | Stmt::Monitor { obj: e, .. } => {
                self.expr(e);
            }
            Stmt::ForIn {
                var, range, body, ..
            } => {
                self.expr(range);
                self.push();
                self.declare(*var, false);
                self.block(body);
                self.pop();
            }
            Stmt::ComposeKey { keys, body } => {
                for k in keys {
                    self.expr(k);
                }
                self.block(body);
            }
            Stmt::Assert { cond, message } => {
                self.expr(cond);
                if let Some(m) = message {
                    self.expr(m);
                }
            }
            Stmt::Labeled { stmt, .. } => self.stmt(stmt),
            Stmt::Nested(stmts) => self.block(stmts),
            Stmt::Return(None)
            | Stmt::LocalClass(_)
            | Stmt::Break(_)
            | Stmt::Continue(_)
            | Stmt::Comment(_) => {}
        }
    }

    fn expr(&mut self, e: &Expr) {
        if self.depth > self.limit {
            return;
        }
        self.depth += 1;
        match &e.kind {
            ExprKind::Lambda { params, body, .. } => {
                self.push();
                for p in params {
                    self.declare(*p, false);
                }
                match body {
                    LambdaBody::Expr(b) => self.expr(b),
                    LambdaBody::Block(stmts) => self.block(stmts),
                }
                self.pop();
            }
            ExprKind::Local(l) => self.name_unscoped(*l),
            ExprKind::When(w) => {
                self.push();
                if let Some(s) = &w.subject {
                    self.expr(&s.e);
                    if let Some(b) = s.binding {
                        self.declare(b, false);
                    }
                }
                for arm in &w.arms {
                    for c in &arm.conds {
                        match c {
                            crate::kotlin::WhenCond::Value(x)
                            | crate::kotlin::WhenCond::In { range: x, .. } => self.expr(x),
                            crate::kotlin::WhenCond::Null | crate::kotlin::WhenCond::Is { .. } => {}
                        }
                    }
                    self.kblock(&arm.body);
                }
                if let Some(b) = &w.else_ {
                    self.kblock(b);
                }
                self.pop();
            }
            ExprKind::IfExpr { cond, then, else_ } => {
                self.expr(cond);
                self.kblock(then);
                self.kblock(else_);
            }
            ExprKind::TryExpr {
                body,
                catches,
                finally,
            } => {
                self.kblock(body);
                for c in catches {
                    self.push();
                    self.declare(c.param, true);
                    self.kblock(&c.body);
                    self.pop();
                }
                if let Some(f) = finally {
                    self.block(f);
                }
            }
            ExprKind::Run(b) => self.kblock(b),
            ExprKind::Remember { keys, calc } => {
                for k in keys {
                    self.expr(k);
                }
                self.kblock(calc);
            }
            ExprKind::KLambda(l) => {
                let implicit_it = matches!(l.params.as_slice(), [p] if p.it);
                self.push();
                if implicit_it {
                    if let Some(p) = l.params.first() {
                        if let Some(slot) = self.names.get_mut(p.local.index()) {
                            *slot = Some("it".into());
                        }
                    }
                    self.in_it_lambda = self.in_it_lambda.saturating_add(1);
                } else {
                    for p in &l.params {
                        self.declare(p.local, false);
                    }
                }
                self.kblock(&l.body);
                if implicit_it {
                    self.in_it_lambda = self.in_it_lambda.saturating_sub(1);
                }
                self.pop();
            }
            _ => e.for_each_child(|c| self.expr(c)),
        }
        self.depth -= 1;
    }

    fn kblock(&mut self, b: &crate::kotlin::KBlock) {
        self.push();
        for s in &b.stmts {
            self.stmt(s);
        }
        if let Some(v) = &b.value {
            self.expr(v);
        }
        self.pop();
    }
}

/// The name a local of type `ty` gets when the code gives none.
pub(crate) fn type_base(ty: &JType, symbols: &Symbols, aliases: &AliasTable) -> String {
    match ty {
        JType::Prim(p) => match p {
            Prim::Boolean => "z",
            Prim::Byte => "b",
            Prim::Short => "s",
            Prim::Char => "c",
            Prim::Int | Prim::Void => "i",
            Prim::Long => "j",
            Prim::Float => "f",
            Prim::Double => "d",
        }
        .into(),
        JType::Array(_) => "arr".into(),
        JType::TypeVar { name, .. } => {
            let lower = lower_first(name);
            if is_java_identifier(&lower) {
                lower
            } else {
                "obj".into()
            }
        }
        JType::Class { ty, .. } => {
            let name = aliases.class_name(symbols, *ty);
            let simple = name.simple.rsplit('$').next().unwrap_or("");
            let special = match (name.package.as_ref(), simple) {
                ("java.lang", "String") => Some("str"),
                ("java.lang", "Object") => Some("obj"),
                ("java.lang", "Class") => Some("cls"),
                ("java.lang", "StringBuilder") => Some("sb"),
                ("java.lang", "Integer") => Some("num"),
                ("java.lang", "Boolean") => Some("bool"),
                ("java.lang", "Character") => Some("ch"),
                ("java.lang", "Throwable") => Some("th"),
                ("java.lang", "Exception") => Some("e"),
                ("java.util", "List") => Some("list"),
                ("java.util", "Map") => Some("map"),
                ("java.util", "Set") => Some("set"),
                ("java.util", "Iterator") => Some("it"),
                _ => None,
            };
            if let Some(s) = special {
                return s.into();
            }
            let lower = lower_first(simple);
            if is_java_identifier(&lower) {
                lower
            } else {
                "obj".into()
            }
        }
        JType::Wildcard(_) | JType::Null | JType::Intersection(_) => "obj".into(),
    }
}

/// `s` with its first character in lower case, or all of a leading run of upper-case
/// letters for an acronym (`URL` → `url`, `URLConnection` → `urlConnection`).
fn lower_first(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let upper_run = chars.iter().take_while(|c| c.is_uppercase()).count();
    let keep = if upper_run > 1 && upper_run < chars.len() {
        upper_run - 1
    } else {
        upper_run.max(1)
    };
    let mut out = String::with_capacity(s.len());
    for (i, c) in chars.iter().enumerate() {
        if i < keep {
            out.extend(c.to_lowercase());
        } else {
            out.push(*c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lower_first_handles_acronyms() {
        assert_eq!(lower_first("ArrayList"), "arrayList");
        assert_eq!(lower_first("URL"), "url");
        assert_eq!(lower_first("URLConnection"), "urlConnection");
        assert_eq!(lower_first("a"), "a");
        assert_eq!(lower_first(""), "");
    }
}
