//! The string concat pass: `new StringBuilder(..).append(..)…toString()` and `invoke-custom`
//! to `StringConcatFactory.makeConcatWithConstants` are string concatenations
//! (`docs/DECOMPILE.md` §8, JLS §15.18.1).
//!
//! Operands keep `String.valueOf` semantics: no `append(char[])` (which appends the
//! characters, where `+` would append the array's `toString()`), no `append(CharSequence)`
//! (which reads the characters, not `toString()`), no other `append` or `insert`; an operand
//! whose string conversion would differ from the overload's is cast to the overload's
//! parameter (`(int) c` for a `char` given to `append(int)`); the builder is one expression,
//! so the chain is not used otherwise; and the leftmost operand is a `String` or a `""` is
//! added. `new StringBuilder(s)` starts a chain only for a string literal or a
//! `String.valueOf` call, which are never null (the constructor throws on null where `+`
//! would print `null`).
//!
//! d8 evaluates a concatenation's operands into temporaries before it creates the builder;
//! a temporary declared right before the statement, read once there and nowhere else, and
//! read before anything with an effect, is inlined back into its operand position.
//!
//! A concatenation of `n` operands is a left-deep `+` tree `n` levels deep, so the pass
//! bounds what it builds: never more than [`MAX_OPERANDS`] operands, and a fold that would
//! make the code nest deeper than [`dexrs_ast::MAX_DEPTH`] (counted from the depth the body
//! had, [`Cx::body_depth`]) is not made. Such a chain stays as it is: d8's release
//! statement form (`sb.append(x);` statements) is ordinary Java, and so is a builder chain.

use dexrs_ast::{Expr, ExprKind, JBinOp, JString, JType, Literal, Stmt, UnitAst};
use dexrs_ir::Fuel;
use dexrs_model::{HandleTarget, InvokeKind, Prim, ProgramValue};

use crate::driver::Pass;
use crate::expr::cx::{Cx, rewrite_inits, rewrite_methods};
use crate::expr::for_each::uses_of;
use crate::expr::util::{as_call, cast, inline_temp, method_is, type_desc};
use crate::facts::UnitFacts;
use crate::walk::{self, LocalUses};

/// `StringBuilder` chains and concat call sites to `+`.
pub(crate) struct StringConcat;

const SB: &str = "Ljava/lang/StringBuilder;";
const STRING: &str = "Ljava/lang/String;";

/// The most operands a folded concatenation has: its `+` tree is as deep, and deeper code
/// fails `dexrs_ast::verify` anyway.
const MAX_OPERANDS: usize = dexrs_ast::MAX_DEPTH - 1;

/// How the value of an operand is converted to text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Conv {
    /// `String.valueOf(Object)` (and `String`, `StringBuffer`): any reference.
    Object,
    /// `String.valueOf(String)`: the operand is a `String`.
    Str,
    /// A primitive's `valueOf`.
    Prim(Prim),
}

/// The conversion an `append` (or `valueOf`, or concat argument) parameter of descriptor
/// `d` applies, `None` for one a concatenation does not express.
fn conv_of(d: &str) -> Option<Conv> {
    Some(match d {
        STRING => Conv::Str,
        "Ljava/lang/Object;" | "Ljava/lang/StringBuffer;" => Conv::Object,
        "Z" => Conv::Prim(Prim::Boolean),
        "C" => Conv::Prim(Prim::Char),
        "I" => Conv::Prim(Prim::Int),
        "J" => Conv::Prim(Prim::Long),
        "F" => Conv::Prim(Prim::Float),
        "D" => Conv::Prim(Prim::Double),
        _ => return None,
    })
}

/// The single parameter descriptor of method `m`.
fn single_param<'s>(cx: &Cx<'s>, m: dexrs_model::MethodId) -> Option<&'s str> {
    let symbols = cx.symbols();
    let proto = symbols.get_proto(symbols.get_method(m)?.proto)?;
    let [p] = &*proto.params else {
        return None;
    };
    type_desc(symbols, *p)
}

/// `operand` made to convert as `conv` does under `+`, or `None` when it cannot be.
fn convert(cx: &Cx<'_>, operand: Expr, conv: Conv) -> Option<Expr> {
    let t = cx.typed(&operand);
    match conv {
        Conv::Object | Conv::Str => Some(operand),
        Conv::Prim(p) => {
            let same = t.sure
                && match (&t.ty, p) {
                    (JType::Prim(q), _) if *q == p => true,
                    // An integral value prints the same digits as an `int` or a `long`.
                    (JType::Prim(Prim::Byte | Prim::Short | Prim::Int), Prim::Int | Prim::Long) => {
                        true
                    }
                    _ => false,
                };
            if same {
                return Some(operand);
            }
            // A boolean converts to nothing else, nothing else converts to a boolean.
            if p == Prim::Boolean || (t.sure && t.ty == JType::BOOLEAN) {
                return None;
            }
            Some(cast(JType::Prim(p), operand))
        }
    }
}

/// `String.valueOf(x)` for any overload but `char[]`'s: its operand and conversion.
fn value_of<'e>(cx: &Cx<'_>, e: &'e Expr) -> Option<(&'e Expr, Conv)> {
    let (m, None, [x]) = as_call(e)? else {
        return None;
    };
    let symbols = cx.symbols();
    if type_desc(symbols, symbols.get_method(m)?.class)? != STRING {
        return None;
    }
    let d = single_param(cx, m)?;
    if !method_is(symbols, m, "valueOf", &[d], STRING) {
        return None;
    }
    // `valueOf(String)` does not exist; Object covers it. char[] differs from `+`.
    Some((x, conv_of(d).filter(|c| *c != Conv::Str)?))
}

/// Whether `e` is `x.toString()` on a `StringBuilder`; gives `x`.
fn to_string_of<'e>(cx: &Cx<'_>, e: &'e Expr) -> Option<&'e Expr> {
    let symbols = cx.symbols();
    let (to_string, Some(recv), []) = as_call(e)? else {
        return None;
    };
    (type_desc(symbols, symbols.get_method(to_string)?.class)? == SB
        && method_is(symbols, to_string, "toString", &[], STRING))
    .then_some(recv)
}

/// The operands `new StringBuilder(..)` itself starts a chain with, when it can start one.
fn creation_ops(cx: &Cx<'_>, e: &Expr) -> Option<Vec<(Expr, Conv)>> {
    let symbols = cx.symbols();
    let ExprKind::New {
        ty,
        ctor: Some(c),
        args,
        outer: None,
        body: None,
    } = &e.kind
    else {
        return None;
    };
    if ty.class_id().and_then(|t| type_desc(symbols, t)) != Some(SB) {
        return None;
    }
    match args.as_slice() {
        [] if method_is(symbols, *c, "<init>", &[], "V") => Some(Vec::new()),
        [s] if method_is(symbols, *c, "<init>", &[STRING], "V") => {
            let never_null =
                matches!(s.kind, ExprKind::Lit(Literal::Str(_))) || value_of(cx, s).is_some();
            never_null.then(|| vec![(s.clone(), Conv::Str)])
        }
        _ => None,
    }
}

/// The operands the `append` calls of chain `e` add, outermost last, and the expression
/// the chain starts from (the receiver of the innermost `append`).
fn appends<'e>(cx: &Cx<'_>, e: &'e Expr) -> Option<(Vec<(Expr, Conv)>, &'e Expr)> {
    let symbols = cx.symbols();
    let mut ops: Vec<(Expr, Conv)> = Vec::new();
    let mut cur = e;
    let mut depth = 0;
    while let ExprKind::Call {
        recv: Some(r),
        kind: InvokeKind::Virtual,
        ..
    } = &cur.kind
    {
        depth += 1;
        if depth > walk::WALK_DEPTH {
            return None;
        }
        let (m, _, [a]) = as_call(cur)? else {
            return None;
        };
        if type_desc(symbols, symbols.get_method(m)?.class)? != SB {
            return None;
        }
        let d = single_param(cx, m)?;
        if !method_is(symbols, m, "append", &[d], SB) {
            return None;
        }
        let conv = conv_of(d)?;
        let mut op = a.clone();
        if op.prov.is_none() {
            op.prov = cur.prov;
        }
        ops.push((op, conv));
        cur = r;
    }
    ops.reverse();
    Some((ops, cur))
}

/// The operands of the `StringBuilder` chain `e` ends (`….toString()`), with their
/// conversions and the provenance of the call that appended each.
fn builder_chain(cx: &Cx<'_>, e: &Expr) -> Option<Vec<(Expr, Conv)>> {
    let recv = to_string_of(cx, e)?;
    let (more, base) = appends(cx, recv)?;
    let mut ops = creation_ops(cx, base)?;
    ops.extend(more);
    Some(ops)
}

/// The operands of a `makeConcatWithConstants` call site: the recipe's text, the dynamic
/// arguments with the conversions their types give, and the constants.
fn call_site_concat(cx: &Cx<'_>, e: &Expr) -> Option<Vec<(Expr, Conv)>> {
    let ExprKind::CallSite { site, args } = &e.kind else {
        return None;
    };
    let program = cx.program();
    let symbols = cx.symbols();
    let cs = program.call_site(*site).ok()?;
    let handle = program.method_handle(cs.bootstrap).ok()?;
    let HandleTarget::Method(bsm) = handle.target else {
        return None;
    };
    if type_desc(symbols, symbols.get_method(bsm)?.class)?
        != "Ljava/lang/invoke/StringConcatFactory;"
    {
        return None;
    }
    let name = symbols.get_string(symbols.get_method(bsm)?.name)?;
    let proto = symbols.get_proto(cs.proto)?;
    if proto.params.len() != args.len() || type_desc(symbols, proto.ret)? != STRING {
        return None;
    }
    let mut convs = Vec::with_capacity(args.len());
    for p in &*proto.params {
        let d = type_desc(symbols, *p)?;
        convs.push(if d.starts_with('L') || d.starts_with('[') {
            Conv::Object
        } else {
            conv_of(d)?
        });
    }
    let mut dynamic = args.iter().zip(convs);
    let mut ops: Vec<(Expr, Conv)> = Vec::new();
    match name {
        "makeConcat" => {
            for (a, c) in dynamic {
                if ops.len() >= MAX_OPERANDS {
                    return None;
                }
                ops.push((a.clone(), c));
            }
        }
        "makeConcatWithConstants" => {
            let (ProgramValue::String(recipe), constants) = cs.args.split_first()? else {
                return None;
            };
            let recipe = JString::from_mutf8(symbols.get_string_mutf8(*recipe)?)?;
            let mut constants = constants.iter();
            let mut text: Vec<u16> = Vec::new();
            let flush = |text: &mut Vec<u16>, ops: &mut Vec<(Expr, Conv)>| {
                if !text.is_empty() {
                    let s = JString::from_utf16(std::mem::take(text));
                    ops.push((Expr::lit(Literal::Str(s), cx.string_type()?), Conv::Str));
                }
                Some(())
            };
            for &u in recipe.units() {
                if ops.len() >= MAX_OPERANDS {
                    return None;
                }
                match u {
                    1 => {
                        flush(&mut text, &mut ops)?;
                        let (a, c) = dynamic.next()?;
                        ops.push((a.clone(), c));
                    }
                    2 => {
                        flush(&mut text, &mut ops)?;
                        ops.push((constant(cx, constants.next()?)?, Conv::Object));
                    }
                    other => text.push(other),
                }
            }
            flush(&mut text, &mut ops)?;
            if dynamic.next().is_some() {
                return None;
            }
        }
        _ => return None,
    }
    Some(ops)
}

/// A bootstrap constant of a concat recipe as a literal.
fn constant(cx: &Cx<'_>, v: &ProgramValue) -> Option<Expr> {
    let symbols = cx.symbols();
    Some(match v {
        ProgramValue::String(s) => Expr::lit(
            Literal::Str(JString::from_mutf8(symbols.get_string_mutf8(*s)?)?),
            cx.string_type()?,
        ),
        ProgramValue::Int(x) => Expr::lit(Literal::Int(*x), JType::INT),
        ProgramValue::Long(x) => Expr::lit(Literal::Long(*x), JType::LONG),
        ProgramValue::Float(x) => Expr::lit(Literal::float(*x), JType::FLOAT),
        ProgramValue::Double(x) => Expr::lit(Literal::double(*x), JType::DOUBLE),
        ProgramValue::Char(x) => Expr::lit(Literal::Char(*x), JType::CHAR),
        ProgramValue::Boolean(x) => Expr::lit(Literal::Bool(*x), JType::BOOLEAN),
        _ => return None,
    })
}

/// The `+` expression of operands `ops`: each made to convert as its source did, a
/// `String.valueOf` call reduced to its operand, and `""` first unless the first operand
/// is a `String`.
fn build(cx: &Cx<'_>, ops: Vec<(Expr, Conv)>, prov: Option<dexrs_ast::Provenance>) -> Option<Expr> {
    if ops.len() > MAX_OPERANDS {
        return None;
    }
    let string = cx.string_type()?;
    let mut operands: Vec<Expr> = Vec::with_capacity(ops.len() + 1);
    for (op, conv) in ops {
        let (op, conv) = match value_of(cx, &op) {
            Some((x, c)) => (x.clone().with_prov(op.prov.or(x.prov)), c),
            None => (op, conv),
        };
        operands.push(convert(cx, op, conv)?);
    }
    let first_is_string = operands.first().is_some_and(|o| {
        let t = cx.typed(o);
        t.sure && cx.is_string(&t.ty)
    });
    if !first_is_string || operands.len() < 2 {
        operands.insert(0, Expr::lit(Literal::string(""), string.clone()));
    }
    let mut it = operands.into_iter();
    let mut acc = it.next()?;
    for op in it {
        acc = Expr::new(
            ExprKind::Binary {
                op: JBinOp::Add,
                l: Box::new(acc),
                r: Box::new(op),
            },
            string.clone(),
            None,
        );
    }
    acc.prov = prov;
    Some(acc)
}

/// Rewrites `e` when it ends a builder chain or is a concat call site.
fn rewrite(cx: &Cx<'_>, e: &mut Expr) -> bool {
    let ops = match &e.kind {
        ExprKind::Call { .. } => builder_chain(cx, e),
        ExprKind::CallSite { .. } => call_site_concat(cx, e),
        _ => None,
    };
    let Some(ops) = ops else {
        return false;
    };
    let Some(c) = build(cx, ops, e.prov) else {
        return false;
    };
    // A builder chain is as deep as its `+` form; a call site's recipe may be deeper. `e`
    // lies no deeper than the body did.
    let new = walk::expr_nesting_of(&c, walk::WALK_DEPTH);
    if new > walk::expr_nesting_of(e, walk::WALK_DEPTH)
        && cx.body_depth.saturating_add(new) > dexrs_ast::MAX_DEPTH
    {
        return false;
    }
    walk::replace_expr(e, c);
    true
}

/// Drops a `String.valueOf(x)` call that is an operand of the concatenation `e` when the
/// other operand is a `String` (so the `+` stays a concatenation), casting `x` when its
/// conversion would differ from the overload's.
fn strip_value_of(cx: &Cx<'_>, e: &mut Expr) -> bool {
    let ExprKind::Binary {
        op: JBinOp::Add,
        l,
        r,
    } = &mut e.kind
    else {
        return false;
    };
    let surely_string = |x: &Expr| {
        let t = cx.typed(x);
        t.sure && cx.is_string(&t.ty)
    };
    let mut changed = false;
    for left in [true, false] {
        let (slot, other) = if left {
            (&mut **l, &**r)
        } else {
            (&mut **r, &**l)
        };
        if !surely_string(other) {
            continue;
        }
        let Some((x, conv)) = value_of(cx, slot) else {
            continue;
        };
        let x = x.clone();
        if let Some(op) = convert(cx, x, conv) {
            walk::replace_expr(slot, op);
            changed = true;
        }
    }
    changed
}

/// Whether `e` holds a concatenation (`+` of `String` type).
fn has_concat(cx: &Cx<'_>, e: &Expr) -> bool {
    let mut hit = false;
    walk::for_each_expr_in(e, &mut |x| {
        hit |= matches!(
            x.kind,
            ExprKind::Binary {
                op: JBinOp::Add,
                ..
            }
        ) && cx.is_string(&x.ty);
    });
    hit
}

/// The statement form d8's release builds leave: `StringBuilder sb = new StringBuilder();
/// sb.append(a); ..; <statement reading sb.toString()>`, the builder read by nothing else,
/// its `toString()` evaluated first in the last statement. Folds the run at `stmts[k]`
/// into that statement; returns whether it did.
fn statement_chain(cx: &Cx<'_>, stmts: &mut Vec<Stmt>, k: usize, uses: &[LocalUses]) -> bool {
    let Some(Stmt::Declare {
        local: sb,
        init: Some(init),
    }) = stmts.get(k)
    else {
        return false;
    };
    let sb = *sb;
    let Some(mut ops) =
        creation_ops(cx, init).or_else(|| creation_from_local(cx, stmts, k, init, uses))
    else {
        return false;
    };
    let Some(u) = uses.get(sb.index()) else {
        return false;
    };
    let mut n = 0;
    for s in stmts.iter().skip(k + 1) {
        let Stmt::Expr(e) = s else {
            break;
        };
        let Some((more, base)) = appends(cx, e) else {
            break;
        };
        if more.is_empty() || walk::as_local(base) != Some(sb) {
            break;
        }
        if more
            .iter()
            .any(|(op, _)| crate::expr::util::mentions(op, sb))
        {
            return false;
        }
        ops.extend(more);
        if ops.len() > MAX_OPERANDS {
            return false;
        }
        n += 1;
    }
    // The builder: written once, read by each append statement and one `toString()`.
    if u.writes != 1 || u.in_lambda || u.reads != n as u32 + 1 {
        return false;
    }
    let Some(last) = stmts.get(k + n + 1) else {
        return false;
    };
    let Some(head) = crate::expr::util::head_expr(last) else {
        return false;
    };
    // The `toString()` read, replaced by a marker, must be evaluated first.
    let marker = dexrs_ast::LocalId(u32::MAX);
    let mut probe = head.clone();
    let mut found = 0;
    walk::rewrite_expr_tree(&mut probe, |x| {
        if to_string_of(cx, x).and_then(walk::as_local) == Some(sb) {
            found += 1;
            *x = Expr::local(marker, x.ty.clone());
            return true;
        }
        false
    });
    let string = cx.facts.plan.known().string;
    if found != 1
        || crate::expr::util::first_read(&probe, marker, string) != crate::expr::util::Flow::First
    {
        return false;
    }
    let prov = init.prov;
    let Some(concat) = build(cx, ops, prov) else {
        return false;
    };
    // The statement nests no deeper than the body did, its head one level below it, and
    // the `toString()` read `at` levels below the head: the `+` tree goes there.
    let Some(at) = walk::level_of(&probe, |x| walk::as_local(x) == Some(marker)) else {
        return false;
    };
    let grows = walk::expr_nesting_of(&concat, walk::WALK_DEPTH);
    if cx.body_depth.saturating_add(at).saturating_add(grows) > dexrs_ast::MAX_DEPTH {
        return false;
    }
    let Some(head) = stmts
        .get_mut(k + n + 1)
        .and_then(crate::expr::util::head_expr_mut)
    else {
        return false;
    };
    let mut concat = Some(concat);
    walk::rewrite_expr_tree(head, |x| {
        if to_string_of(cx, x).and_then(walk::as_local) == Some(sb) {
            if let Some(c) = concat.take() {
                walk::replace_expr(x, c);
                return true;
            }
        }
        false
    });
    stmts.drain(k..=k + n);
    true
}

/// `new StringBuilder(s)` with `s` a local assigned once, by a declaration earlier in the
/// list whose value is never null (R8 moves a first operand it proved non-null into the
/// constructor): the operands it starts with.
fn creation_from_local(
    cx: &Cx<'_>,
    stmts: &[Stmt],
    k: usize,
    init: &Expr,
    uses: &[LocalUses],
) -> Option<Vec<(Expr, Conv)>> {
    let symbols = cx.symbols();
    let ExprKind::New {
        ty,
        ctor: Some(c),
        args,
        outer: None,
        body: None,
    } = &init.kind
    else {
        return None;
    };
    if ty.class_id().and_then(|t| type_desc(symbols, t)) != Some(SB)
        || !method_is(symbols, *c, "<init>", &[STRING], "V")
    {
        return None;
    }
    let [arg] = args.as_slice() else {
        return None;
    };
    let l = walk::as_local(arg)?;
    if uses.get(l.index())?.writes != 1 {
        return None;
    }
    let decl = stmts.get(..k)?.iter().find_map(|s| match s {
        Stmt::Declare {
            local,
            init: Some(e),
        } if *local == l => Some(e),
        _ => None,
    })?;
    let never_null = matches!(decl.kind, ExprKind::Lit(Literal::Str(_)))
        || value_of(cx, decl).is_some()
        || (matches!(
            decl.kind,
            ExprKind::Binary {
                op: JBinOp::Add,
                ..
            }
        ) && cx.is_string(&decl.ty));
    never_null.then(|| vec![(arg.clone(), Conv::Str)])
}

/// Inlines the temporaries right before each statement of `list` that holds a
/// concatenation, as long as one inlines.
fn inline_operands(
    cx: &Cx<'_>,
    list: &mut Vec<Stmt>,
    uses: &[LocalUses],
    touched: &[bool],
) -> bool {
    let mut changed = false;
    let mut k = list.len();
    while k > 0 {
        k -= 1;
        if !touched.get(k).copied().unwrap_or(false) {
            continue;
        }
        let mut at = k;
        while at > 0 && inline_temp(cx, list, at - 1, uses) {
            at -= 1;
            changed = true;
        }
        k = at;
    }
    changed
}

/// Whether `stmts` holds a call or call site a chain could end in.
fn has_candidate(stmts: &[Stmt]) -> bool {
    walk::any_expr(stmts, |e| {
        matches!(&e.kind, ExprKind::Call { recv: Some(_), args, .. } if args.is_empty())
            || matches!(e.kind, ExprKind::CallSite { .. })
    })
}

impl Pass for StringConcat {
    fn name(&self) -> &'static str {
        "string concat"
    }

    fn run(&self, unit: &mut UnitAst, facts: &UnitFacts<'_>, fuel: &mut Fuel) -> bool {
        if facts.plan.known().string.is_none() {
            return false;
        }
        let a = rewrite_methods(
            unit,
            facts,
            fuel,
            |m| has_candidate(&m.body.stmts),
            |cx, stmts| {
                let (uses, complete) = uses_of(cx, stmts);
                let cx: &Cx<'_> = cx;
                walk::rewrite_stmt_lists(stmts, |list| {
                    let mut touched = vec![false; list.len()];
                    let mut changed = false;
                    for (s, t) in list.iter_mut().zip(touched.iter_mut()) {
                        walk::stmt_parts_mut(s, &mut |p| {
                            if let walk::PartMut::Expr(e) = p {
                                if walk::rewrite_expr_tree(e, |x| rewrite(cx, x)).changed {
                                    *t = true;
                                    changed = true;
                                }
                            }
                        });
                    }
                    if complete {
                        let mut k = 0;
                        while k < list.len() {
                            if statement_chain(cx, list, k, &uses) {
                                changed = true;
                                if let Some(t) = touched.get_mut(k) {
                                    *t = true;
                                }
                            }
                            k += 1;
                        }
                        touched.resize(list.len(), false);
                    }
                    // d8's temporaries also precede chains a previous round folded.
                    for (s, t) in list.iter().zip(touched.iter_mut()) {
                        if !*t {
                            *t = crate::expr::util::head_expr(s).is_some_and(|e| has_concat(cx, e));
                        }
                    }
                    if complete && inline_operands(cx, list, &uses, &touched) {
                        changed = true;
                        for s in list.iter_mut() {
                            if let Some(e) = crate::expr::util::head_expr_mut(s) {
                                changed |= walk::rewrite_expr_tree(e, |x| {
                                    cx.is_string(&x.ty) && strip_value_of(cx, x)
                                })
                                .changed;
                            }
                        }
                    }
                    changed
                })
                .changed
            },
        );
        let b = rewrite_inits(unit, facts, fuel, |cx, e, _| {
            let cx: &Cx<'_> = cx;
            walk::rewrite_expr_tree(e, |x| rewrite(cx, x)).changed
        });
        a | b
    }

    fn run_tracking(
        &self,
        unit: &mut UnitAst,
        facts: &UnitFacts<'_>,
        fuel: &mut Fuel,
    ) -> Option<(bool, Vec<dexrs_model::MethodId>)> {
        Some(crate::expr::cx::track_pass(|| self.run(unit, facts, fuel)))
    }
}
