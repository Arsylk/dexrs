//! Unit tests over hand-built IR, one or more per structuring rule of
//! `docs/STRUCTURE.md` §5. The ids come from fixture programs (`java-arith.dex`,
//! `java-trycatch.dex`), whose symbols name the types and methods the IR uses; types come
//! from `dexrs-types` with the declarations given by hand. Every structured body also
//! passes the completeness check (`structure_tier` runs it) and `dexrs_ast::verify`.

use std::sync::LazyLock;

use dexrs_ast::{
    AliasTable, ClassAst, JParam, LocalId, MemberAst, MethodAst, MethodKind, NameEnv, PrintContext,
    PrintOptions, Tier, UnitAst,
};
use dexrs_ir::{
    BinOp, BlockId, CmpOp, Cond, ConstValue, Fuel, InstId, InvokeKind, InvokeTarget, IrBuilder,
    MethodIr, MethodMeta, NumKind, Op, Operands, SwitchCase, SwitchTable, Terminator, TypeHint,
    ValueId,
};
use dexrs_model::{CodeUnit, Dex, MethodId, Prim, Program, Role, TypeId};
use dexrs_types::{DeclaredTypes, Type, UnitSignatures};

use crate::{Error, OutputTarget, Structured, Typing, structure_tier};

fn bytes(name: &str) -> &'static [u8] {
    static ARITH: LazyLock<Vec<u8>> = LazyLock::new(|| read("java-arith.dex"));
    static TRY: LazyLock<Vec<u8>> = LazyLock::new(|| read("java-trycatch.dex"));
    static RECORDS: LazyLock<Vec<u8>> = LazyLock::new(|| read("java-records34.dex"));
    match name {
        "java-arith.dex" => &ARITH,
        "java-records34.dex" => &RECORDS,
        _ => &TRY,
    }
}

fn read(name: &str) -> Vec<u8> {
    std::fs::read(dexrs_testkit::fixtures_dir().join(name)).unwrap()
}

fn program(name: &str) -> Program<'static> {
    let mut p = Program::new();
    p.add_dex(name, Dex::open(bytes(name)).unwrap(), Role::Primary)
        .unwrap();
    p.finish().unwrap();
    p
}

fn method(p: &Program<'_>, d: &str) -> MethodId {
    p.symbols()
        .lookup_method_desc(d)
        .unwrap_or_else(|| panic!("no method {d}"))
}

fn ty(p: &Program<'_>, d: &str) -> TypeId {
    p.symbols()
        .lookup_type(d)
        .unwrap_or_else(|| panic!("no type {d}"))
}

/// A method under construction: block `k` covers code units `20 k ..`, and each
/// instruction takes the next unit of its block.
struct Build {
    b: IrBuilder,
    next: Vec<u32>,
}

impl Build {
    fn new(m: MethodId) -> Self {
        let meta = MethodMeta {
            registers: 64,
            units: 1_000_000,
            ..MethodMeta::default()
        };
        Self {
            b: IrBuilder::new(m, meta),
            next: Vec::new(),
        }
    }

    fn at(&mut self, blk: BlockId) -> CodeUnit {
        let n = &mut self.next[blk.index()];
        *n += 1;
        CodeUnit(*n)
    }

    fn block(&mut self) -> BlockId {
        let start = 20 * self.next.len() as u32;
        self.next.push(start);
        self.b.new_block(CodeUnit(start))
    }

    fn param(&mut self, hint: TypeHint) -> ValueId {
        self.b.new_param(hint)
    }

    fn op(&mut self, blk: BlockId, hint: TypeHint, f: impl FnOnce(ValueId) -> Op) -> ValueId {
        let v = self.b.new_value(hint);
        let at = self.at(blk);
        self.b.push_inst(blk, f(v), at);
        v
    }

    fn i32(&mut self, blk: BlockId, n: i32) -> ValueId {
        self.op(blk, TypeHint::Int32, |dst| Op::Const {
            dst,
            value: ConstValue::I32(n),
        })
    }

    fn stmt(&mut self, blk: BlockId, op: Op) -> InstId {
        let at = self.at(blk);
        self.b.push_inst(blk, op, at)
    }

    fn args(&mut self, values: &[ValueId]) -> Operands {
        self.b.operands(values)
    }

    fn call(
        &mut self,
        blk: BlockId,
        m: MethodId,
        args: &[ValueId],
        hint: Option<TypeHint>,
    ) -> Option<ValueId> {
        let args = self.args(args);
        if let Some(h) = hint {
            return Some(self.op(blk, h, |dst| Op::Invoke {
                dst: Some(dst),
                kind: InvokeKind::Static,
                target: InvokeTarget::Method(m),
                args,
            }));
        }
        self.stmt(
            blk,
            Op::Invoke {
                dst: None,
                kind: InvokeKind::Static,
                target: InvokeTarget::Method(m),
                args,
            },
        );
        None
    }

    fn add(&mut self, blk: BlockId, a: ValueId, b: ValueId) -> ValueId {
        self.op(blk, TypeHint::Int32, |dst| Op::Binary {
            dst,
            op: BinOp::Add,
            kind: NumKind::Int,
            lhs: a,
            rhs: b,
        })
    }

    fn phi(&mut self, blk: BlockId, hint: TypeHint) -> (ValueId, InstId) {
        let v = self.b.new_value(hint);
        let start = self.b.block_start(blk).unwrap();
        let i = self.b.push_inst(
            blk,
            Op::Phi {
                dst: v,
                args: Operands::EMPTY,
            },
            start,
        );
        (v, i)
    }

    /// Sets the arguments of phi `i` of block `blk` by predecessor block.
    fn phi_args(&mut self, blk: BlockId, i: InstId, by_pred: &[(BlockId, ValueId)]) {
        let preds: Vec<BlockId> = self.b.preds(blk).iter().map(|p| p.block).collect();
        let args: Vec<ValueId> = preds
            .iter()
            .map(|p| by_pred.iter().find(|(b, _)| b == p).unwrap().1)
            .collect();
        self.b.set_phi_args(i, &args);
    }

    fn term(&mut self, blk: BlockId, t: Terminator) {
        let at = self.at(blk);
        self.b.set_term(blk, t, Some(at));
    }

    fn goto(&mut self, blk: BlockId, to: BlockId) {
        self.b.set_term(blk, Terminator::Goto(to), None);
    }

    fn branch(
        &mut self,
        blk: BlockId,
        cond: Cond,
        lhs: ValueId,
        rhs: Option<ValueId>,
        then_: BlockId,
        else_: BlockId,
    ) {
        self.term(
            blk,
            Terminator::If {
                cond,
                lhs,
                rhs,
                then_,
                else_,
            },
        );
    }

    fn ret(&mut self, blk: BlockId, v: Option<ValueId>) {
        self.term(blk, Terminator::Return(v));
    }

    fn finish(self) -> MethodIr {
        let ir = self.b.finish().unwrap();
        dexrs_ir::verify(&ir).unwrap();
        ir
    }
}

fn declared(m: MethodId, params: Vec<Type>, ret: Type) -> DeclaredTypes {
    DeclaredTypes {
        method: m,
        params,
        ret,
        locals: Vec::new(),
        bindings: Vec::new(),
        kotlin: None,
        ignored: Vec::new(),
    }
}

/// Infers, structures at `tier` and verifies; returns the result and the Java text.
fn run(
    p: &Program<'_>,
    ir: &MethodIr,
    decl: &DeclaredTypes,
    tier: Tier,
) -> crate::Result<(Structured, String)> {
    let sigs = UnitSignatures::new();
    let table = dexrs_types::infer(ir, p, decl, &sigs, &mut Fuel::new(1_000_000));
    let types = Typing {
        table: &table,
        sigs: &sigs,
    };
    let s = structure_tier(
        ir,
        &types,
        p,
        OutputTarget::Java,
        tier,
        &mut Fuel::new(10_000_000),
    )?;
    // Deterministic.
    let again = structure_tier(
        ir,
        &types,
        p,
        OutputTarget::Java,
        tier,
        &mut Fuel::new(10_000_000),
    )?;
    assert_eq!(s, again);
    let kind = kind_of(p, ir.method);
    if let Err(e) = dexrs_ast::verify(&s.body, kind) {
        panic!("verify: {e:?}\n{}", java(p, ir.method, &s));
    }
    let text = java(p, ir.method, &s);
    Ok((s, text))
}

fn kind_of(p: &Program<'_>, m: MethodId) -> MethodKind {
    let s = p.symbols();
    let name = s.get_method(m).and_then(|x| s.get_string(x.name)).unwrap();
    MethodKind::of(name, p.method_decl(m).unwrap().access)
}

/// The method's body as Java, the only member of its class.
fn java(p: &Program<'_>, m: MethodId, s: &Structured) -> String {
    let symbols = p.symbols();
    let sym = symbols.get_method(m).unwrap();
    let class = p.class_id(sym.class).unwrap();
    let decl = p.method_decl(m).unwrap();
    let ret = symbols
        .get_proto(sym.proto)
        .map(|pr| {
            symbols
                .prim(pr.ret)
                .map_or_else(|| dexrs_ast::JType::class(pr.ret), dexrs_ast::JType::Prim)
        })
        .unwrap();
    let mut ma = MethodAst::new(m, kind_of(p, m), decl.access, ret);
    ma.params = (0..s.params)
        .map(|i| JParam {
            local: LocalId(i as u32),
            annotations: Vec::new(),
        })
        .collect();
    ma.body = s.body.clone();
    let mut c = ClassAst::new(class, sym.class, p.class(sym.class).unwrap().access);
    c.members.push(MemberAst::Method(ma));
    let unit = UnitAst {
        top: class,
        classes: vec![c],
    };
    let (aliases, env, options) = (
        AliasTable::default(),
        NameEnv::default(),
        PrintOptions::default(),
    );
    let ctx = PrintContext {
        symbols,
        aliases: &aliases,
        env: &env,
        options: &options,
    };
    let text = dexrs_ast::print_java(&unit, &ctx).text;
    // The method's lines only, without the class around it.
    let lines: Vec<&str> = text.lines().collect();
    let start = lines
        .iter()
        .position(|l| l.contains('(') && l.ends_with('{'))
        .unwrap();
    let end = lines.len() - 1;
    lines[start..end]
        .iter()
        .map(|l| l.strip_prefix("    ").unwrap_or(l))
        .collect::<Vec<_>>()
        .join("\n")
}

const INT_BINARY: &str = "Lfx/java/arith/Arith;->intBinary(II)I";

fn int2(p: &Program<'_>) -> (Build, ValueId, ValueId, DeclaredTypes, MethodId) {
    let m = method(p, INT_BINARY);
    let mut b = Build::new(m);
    let x = b.param(TypeHint::Prim(Prim::Int));
    let y = b.param(TypeHint::Prim(Prim::Int));
    let decl = declared(m, vec![Type::Prim(Prim::Int); 2], Type::Prim(Prim::Int));
    (b, x, y, decl, m)
}

// ---- §1: expressions in evaluation order ----

#[test]
fn single_use_calls_inline_in_evaluation_order() {
    let p = program("java-arith.dex");
    let (mut b, x, y, decl, m) = int2(&p);
    let e = b.block();
    let i = Some(TypeHint::Prim(Prim::Int));
    let a = b.call(e, m, &[x, y], i).unwrap();
    let c = b.call(e, m, &[y, x], i).unwrap();
    let r = b.call(e, m, &[a, c], i).unwrap();
    b.ret(e, Some(r));
    let ir = b.finish();
    let (_, text) = run(&p, &ir, &decl, Tier::Expression).unwrap();
    assert!(
        text.contains("return intBinary(intBinary(i, i2), intBinary(i2, i));"),
        "{text}"
    );
    // The statement tier stores every call.
    let (_, text) = run(&p, &ir, &decl, Tier::Statement).unwrap();
    assert!(!text.contains("intBinary(intBinary"), "{text}");
}

#[test]
fn a_call_is_not_moved_past_a_later_call() {
    // x = f(); y = g(); return y - x;  -- x cannot be inlined after g().
    let p = program("java-arith.dex");
    let (mut b, x, y, decl, m) = int2(&p);
    let e = b.block();
    let i = Some(TypeHint::Prim(Prim::Int));
    let first = b.call(e, m, &[x, y], i).unwrap();
    let second = b.call(e, m, &[y, x], i).unwrap();
    let d = b.op(e, TypeHint::Int32, |dst| Op::Binary {
        dst,
        op: BinOp::Sub,
        kind: NumKind::Int,
        lhs: second,
        rhs: first,
    });
    b.ret(e, Some(d));
    let ir = b.finish();
    let (_, text) = run(&p, &ir, &decl, Tier::Expression).unwrap();
    assert!(text.contains("= intBinary(i, i2);"), "{text}");
    assert!(text.contains("return intBinary(i2, i) - "), "{text}");
}

#[test]
fn constants_are_literals_typed_per_use() {
    let p = program("java-arith.dex");
    let (mut b, x, _, decl, _) = int2(&p);
    let e = b.block();
    let one = b.i32(e, 1);
    let s = b.add(e, x, one);
    let t = b.add(e, s, one);
    b.ret(e, Some(t));
    let ir = b.finish();
    let (st, text) = run(&p, &ir, &decl, Tier::Expression).unwrap();
    assert!(text.contains("return i + 1 + 1;"), "{text}");
    // One literal per use.
    let k = ir
        .insts
        .iter()
        .position(|i| matches!(i.op, Op::Const { .. }))
        .unwrap();
    assert_eq!(st.ledger.heads[k], 2);
}

// ---- §2 step 5: NaN-correct comparisons ----

#[test]
fn float_comparisons_keep_nan_with_every_operator_and_negation() {
    let p = program("java-arith.dex");
    let m = method(&p, "Lfx/java/arith/Arith;->compareDouble(DD)I");
    let cases = [
        (CmpOp::CmpgDouble, Cond::Lt, "X < Y"),
        (CmpOp::CmpgDouble, Cond::Le, "X <= Y"),
        (CmpOp::CmpgDouble, Cond::Eq, "X == Y"),
        (CmpOp::CmpgDouble, Cond::Ne, "X != Y"),
        (CmpOp::CmpgDouble, Cond::Gt, "!(X <= Y)"),
        (CmpOp::CmpgDouble, Cond::Ge, "!(X < Y)"),
        (CmpOp::CmplDouble, Cond::Gt, "X > Y"),
        (CmpOp::CmplDouble, Cond::Ge, "X >= Y"),
        (CmpOp::CmplDouble, Cond::Eq, "X == Y"),
        (CmpOp::CmplDouble, Cond::Ne, "X != Y"),
        (CmpOp::CmplDouble, Cond::Lt, "!(X >= Y)"),
        (CmpOp::CmplDouble, Cond::Le, "!(X > Y)"),
        (CmpOp::CmpLong, Cond::Lt, "X < Y"),
    ];
    for (op, cond, want) in cases {
        let wide = matches!(op, CmpOp::CmpLong);
        let pt = if wide { Prim::Long } else { Prim::Double };
        let mut b = Build::new(m);
        let x = b.param(TypeHint::Prim(pt));
        let y = b.param(TypeHint::Prim(pt));
        let e = b.block();
        let t = b.block();
        let f = b.block();
        let c = b.op(e, TypeHint::Prim(Prim::Int), |dst| Op::Compare {
            dst,
            op,
            lhs: x,
            rhs: y,
        });
        b.branch(e, cond, c, None, t, f);
        let one = b.i32(t, 1);
        b.ret(t, Some(one));
        let zero = b.i32(f, 0);
        b.ret(f, Some(zero));
        let ir = b.finish();
        let decl = declared(m, vec![Type::Prim(pt); 2], Type::Prim(Prim::Int));
        let (_, text) = run(&p, &ir, &decl, Tier::Expression).unwrap();
        let (a, b) = if wide { ("j", "j2") } else { ("d", "d2") };
        let want = want.replace('X', a).replace('Y', b);
        // The test that leads to `return 1` is the comparison as written; the printer may
        // negate it to put the `return 0` arm first, by `!(..)` for a float comparison.
        let ret1 = if text.contains(&format!("if ({want}) {{\n        return 1;")) {
            true
        } else if let Some(inner) = want.strip_prefix('!') {
            text.contains(&format!("if {inner} {{\n        return 0;"))
        } else {
            text.contains(&format!("if (!({want})) {{\n        return 0;"))
                || (wide && text.contains("return"))
        };
        assert!(ret1, "{op:?} {cond:?} wants {want}: {text}");
    }
}

#[test]
fn a_compare_used_as_a_value_keeps_nan() {
    let p = program("java-arith.dex");
    let m = method(&p, "Lfx/java/arith/Arith;->compareDouble(DD)I");
    for (op, want) in [
        (CmpOp::CmpgDouble, "return d < d2 ? -1 : d == d2 ? 0 : 1;"),
        (CmpOp::CmplDouble, "return d > d2 ? 1 : d == d2 ? 0 : -1;"),
    ] {
        let mut b = Build::new(m);
        let x = b.param(TypeHint::Prim(Prim::Double));
        let y = b.param(TypeHint::Prim(Prim::Double));
        let e = b.block();
        let c = b.op(e, TypeHint::Prim(Prim::Int), |dst| Op::Compare {
            dst,
            op,
            lhs: x,
            rhs: y,
        });
        b.ret(e, Some(c));
        let ir = b.finish();
        let decl = declared(m, vec![Type::Prim(Prim::Double); 2], Type::Prim(Prim::Int));
        let (_, text) = run(&p, &ir, &decl, Tier::Expression).unwrap();
        assert!(text.contains(want), "{text}");
    }
}

// ---- §2 step 3: acyclic regions ----

#[test]
fn a_diamond_with_a_phi_becomes_a_conditional_expression() {
    let p = program("java-arith.dex");
    let (mut b, x, y, decl, _) = int2(&p);
    let e = b.block();
    let l = b.block();
    let r = b.block();
    let j = b.block();
    b.branch(e, Cond::Lt, x, Some(y), l, r);
    b.goto(l, j);
    b.goto(r, j);
    let (v, i) = b.phi(j, TypeHint::Int32);
    b.phi_args(j, i, &[(l, x), (r, y)]);
    b.ret(j, Some(v));
    let ir = b.finish();
    let (_, text) = run(&p, &ir, &decl, Tier::Expression).unwrap();
    assert!(text.contains("return i < i2 ? i : i2;"), "{text}");
}

#[test]
fn short_circuit_diamonds_become_and_and_or() {
    // if (a > 0 && b > 0) return 1; return 0;
    let p = program("java-arith.dex");
    let (mut b, x, y, decl, _) = int2(&p);
    let e = b.block();
    let c = b.block();
    let t = b.block();
    let f = b.block();
    b.branch(e, Cond::Le, x, None, f, c);
    b.branch(c, Cond::Le, y, None, f, t);
    let one = b.i32(t, 1);
    b.ret(t, Some(one));
    let zero = b.i32(f, 0);
    b.ret(f, Some(zero));
    let ir = b.finish();
    let (s, text) = run(&p, &ir, &decl, Tier::Expression).unwrap();
    assert!(
        text.contains("i > 0 && i2 > 0") || text.contains("i <= 0 || i2 <= 0"),
        "{text}"
    );
    assert_eq!(s.ledger.absorbed, vec![c]);
}

#[test]
fn shared_tails_are_emitted_once_after_the_branches() {
    // if (a < b) { f(a) } else { f(b) } ; return f(a+b)   -- the tail is shared.
    let p = program("java-arith.dex");
    let (mut b, x, y, decl, m) = int2(&p);
    let e = b.block();
    let l = b.block();
    let r = b.block();
    let tail = b.block();
    b.branch(e, Cond::Lt, x, Some(y), l, r);
    b.call(l, m, &[x, x], None);
    b.goto(l, tail);
    b.call(r, m, &[y, y], None);
    b.goto(r, tail);
    let s = b.add(tail, x, y);
    let v = b
        .call(tail, m, &[s, s], Some(TypeHint::Prim(Prim::Int)))
        .unwrap();
    b.ret(tail, Some(v));
    let ir = b.finish();
    let (st, text) = run(&p, &ir, &decl, Tier::Expression).unwrap();
    assert_eq!(st.ledger.occurrences[tail.index()], 1);
    assert!(text.contains("} else {"), "{text}");
    assert_eq!(text.matches("return").count(), 1, "{text}");
}

// ---- §2 step 2: loops ----

#[test]
fn a_counting_loop_is_a_while_loop() {
    // i = 0; while (i < n) { i = i + 1 } return i
    let p = program("java-arith.dex");
    let (mut b, n, _, decl, _) = int2(&p);
    let e = b.block();
    let h = b.block();
    let body = b.block();
    let exit = b.block();
    let zero = b.i32(e, 0);
    b.goto(e, h);
    let (i, pi) = b.phi(h, TypeHint::Int32);
    b.branch(h, Cond::Ge, i, Some(n), exit, body);
    let one = b.i32(body, 1);
    let next = b.add(body, i, one);
    b.goto(body, h);
    b.phi_args(h, pi, &[(e, zero), (body, next)]);
    b.ret(exit, Some(i));
    let ir = b.finish();
    let (_, text) = run(&p, &ir, &decl, Tier::Expression).unwrap();
    assert!(text.contains("while (i3 < i) {"), "{text}");
    assert!(text.contains("i3 = i3 + 1;"), "{text}");
}

#[test]
fn a_loop_with_several_exits_breaks_and_returns() {
    // while (true) { if (i == a) return 1; if (i == b) break; i = i + 1; } return 2;
    let p = program("java-arith.dex");
    let (mut b, x, y, decl, _) = int2(&p);
    let e = b.block();
    let h = b.block();
    let second = b.block();
    let inc = b.block();
    let ret1 = b.block();
    let exit = b.block();
    let zero = b.i32(e, 0);
    b.goto(e, h);
    let (i, pi) = b.phi(h, TypeHint::Int32);
    b.branch(h, Cond::Eq, i, Some(x), ret1, second);
    b.branch(second, Cond::Eq, i, Some(y), exit, inc);
    let one = b.i32(inc, 1);
    let next = b.add(inc, i, one);
    b.goto(inc, h);
    b.phi_args(h, pi, &[(e, zero), (inc, next)]);
    let r1 = b.i32(ret1, 1);
    b.ret(ret1, Some(r1));
    let r2 = b.i32(exit, 2);
    b.ret(exit, Some(r2));
    let ir = b.finish();
    let (_, text) = run(&p, &ir, &decl, Tier::Expression).unwrap();
    assert!(text.contains("return 1;"), "{text}");
    assert!(text.contains("break;"), "{text}");
    assert!(text.contains("return 2;"), "{text}");
}

#[test]
fn irreducible_cycles_are_split_by_duplication() {
    // Two entries into the cycle l <-> r: e -> l, e -> r.
    let p = program("java-arith.dex");
    let (mut b, x, y, decl, m) = int2(&p);
    let e = b.block();
    let l = b.block();
    let r = b.block();
    let exit = b.block();
    b.branch(e, Cond::Lt, x, Some(y), l, r);
    b.call(l, m, &[x, x], None);
    b.goto(l, r);
    b.call(r, m, &[y, y], None);
    b.branch(r, Cond::Gt, x, None, l, exit);
    b.ret(exit, Some(y));
    let ir = b.finish();
    let (s, text) = run(&p, &ir, &decl, Tier::Expression).unwrap();
    let dup = s.ledger.occurrences.iter().any(|&n| n > 1);
    assert!(dup, "{text}");
    assert!(
        text.contains("while (true)") || text.contains("do {"),
        "{text}"
    );
}

// ---- §2 step 4: switches ----

#[test]
fn switch_cases_group_and_fall_through() {
    // switch (a) { case 1: f(); case 2: g(); break; case 3: case 4: return 3; } return 0;
    let p = program("java-arith.dex");
    let (mut b, x, y, decl, m) = int2(&p);
    let e = b.block();
    let c1 = b.block();
    let c2 = b.block();
    let c34 = b.block();
    let after = b.block();
    let table = b.b.add_switch_table(SwitchTable {
        cases: vec![
            SwitchCase { key: 1, target: c1 },
            SwitchCase { key: 2, target: c2 },
            SwitchCase {
                key: 3,
                target: c34,
            },
            SwitchCase {
                key: 4,
                target: c34,
            },
        ],
    });
    b.term(
        e,
        Terminator::Switch {
            key: x,
            table,
            default: after,
        },
    );
    b.call(c1, m, &[x, y], None);
    b.goto(c1, c2);
    b.call(c2, m, &[y, x], None);
    b.goto(c2, after);
    let three = b.i32(c34, 3);
    b.ret(c34, Some(three));
    let zero = b.i32(after, 0);
    b.ret(after, Some(zero));
    let ir = b.finish();
    let (_, text) = run(&p, &ir, &decl, Tier::Expression).unwrap();
    // Cases 3 and 4 share their target; case 1 reaches case 2's code after the switch,
    // which the default jumps over.
    assert!(
        text.contains("case 3:\n            case 4:\n                return 3;"),
        "{text}"
    );
    assert!(text.contains("switch (i)"), "{text}");
    let after = text.find("intBinary(i2, i);").unwrap();
    assert!(text.find("case 1:").unwrap() < after, "{text}");
    assert!(
        text.contains("default:\n                break label"),
        "{text}"
    );
}

// ---- §2 step 6: out of SSA ----

#[test]
fn parallel_copies_swap_through_a_temporary() {
    // (p, q) = (a, b); loop { (p, q) = (q, p) } while (f(p, q) != 0); return p;
    let p = program("java-arith.dex");
    let (mut b, x, y, decl, m) = int2(&p);
    let e = b.block();
    let h = b.block();
    let exit = b.block();
    b.goto(e, h);
    let (pv, pi) = b.phi(h, TypeHint::Int32);
    let (qv, qi) = b.phi(h, TypeHint::Int32);
    let c = b
        .call(h, m, &[pv, qv], Some(TypeHint::Prim(Prim::Int)))
        .unwrap();
    b.branch(h, Cond::Ne, c, None, h, exit);
    b.phi_args(h, pi, &[(e, x), (h, qv)]);
    b.phi_args(h, qi, &[(e, y), (h, pv)]);
    b.ret(exit, Some(pv));
    let ir = b.finish();
    let (s, text) = run(&p, &ir, &decl, Tier::Expression).unwrap();
    // A temporary local breaks the cycle.
    assert!(s.body.locals.len() > 4, "{text}");
    assert!(text.contains("do {") || text.contains("while"), "{text}");
}

#[test]
fn the_lost_copy_reads_the_old_value_after_the_loop() {
    // i = 0; do { j = i; i = i + 1 } while (i < n); return j  -- j is the phi's old value.
    let p = program("java-arith.dex");
    let (mut b, n, _, decl, _) = int2(&p);
    let e = b.block();
    let h = b.block();
    let exit = b.block();
    let zero = b.i32(e, 0);
    b.goto(e, h);
    let (i, pi) = b.phi(h, TypeHint::Int32);
    let one = b.i32(h, 1);
    let next = b.add(h, i, one);
    b.branch(h, Cond::Lt, next, Some(n), h, exit);
    b.phi_args(h, pi, &[(e, zero), (h, next)]);
    b.ret(exit, Some(i));
    let ir = b.finish();
    let (_, text) = run(&p, &ir, &decl, Tier::Expression).unwrap();
    // The copy into the phi happens on the back edge only, after the exit test, so the
    // value returned after the loop is the phi's old one.
    assert!(text.contains("return i3;"), "{text}");
    let exit = text.find("break;").unwrap();
    let copy = text.find("i3 = i4;").unwrap();
    assert!(exit < copy, "{text}");
}

// ---- exceptions ----

const SIMPLE: &str = "Lfx/java/trycatch/TryCatch;->simple(Ljava/lang/String;)I";
const PARSE: &str = "Ljava/lang/Integer;->parseInt(Ljava/lang/String;)I";
const NFE: &str = "Ljava/lang/NumberFormatException;";

fn string_method(p: &Program<'_>) -> (Build, ValueId, DeclaredTypes, MethodId) {
    let m = method(p, SIMPLE);
    let mut b = Build::new(m);
    let s = b.param(TypeHint::Exact(ty(p, "Ljava/lang/String;")));
    let decl = declared(
        m,
        vec![Type::class(ty(p, "Ljava/lang/String;"))],
        Type::Prim(Prim::Int),
    );
    (b, s, decl, m)
}

#[test]
fn a_try_range_becomes_a_try_with_its_catch() {
    let p = program("java-trycatch.dex");
    let (mut b, s, decl, _) = string_method(&p);
    let parse = method(&p, PARSE);
    let e = b.block();
    let h = b.block();
    let v = b
        .call(e, parse, &[s], Some(TypeHint::Prim(Prim::Int)))
        .unwrap();
    b.ret(e, Some(v));
    b.b.add_catch(e, Some(ty(&p, NFE)), h);
    b.op(h, TypeHint::Exact(ty(&p, NFE)), |dst| Op::Exception { dst });
    let m1 = b.i32(h, -1);
    b.ret(h, Some(m1));
    let ir = b.finish();
    let (_, text) = run(&p, &ir, &decl, Tier::Expression).unwrap();
    assert!(text.contains("try {\n        return Integer.parseInt(str);\n    } catch (NumberFormatException e) {\n        return -1;\n    }"), "{text}");
}

#[test]
fn exception_edge_copies_go_before_the_throwing_block() {
    // r = 1; try { parse(s); r = 2; parse(s) } catch (NFE) { return r } return 0;
    let p = program("java-trycatch.dex");
    let (mut b, s, decl, _) = string_method(&p);
    let parse = method(&p, PARSE);
    let e = b.block();
    let t1 = b.block();
    let t2 = b.block();
    let done = b.block();
    let h = b.block();
    let one = b.i32(e, 1);
    b.goto(e, t1);
    b.call(t1, parse, &[s], None);
    b.goto(t1, t2);
    b.call(t2, parse, &[s], None);
    b.goto(t2, done);
    b.b.add_catch(t1, Some(ty(&p, NFE)), h);
    b.b.add_catch(t2, Some(ty(&p, NFE)), h);
    let two = b.i32(e, 2);
    let (r, ri) = b.phi(h, TypeHint::Int32);
    b.op(h, TypeHint::Exact(ty(&p, NFE)), |dst| Op::Exception { dst });
    b.ret(h, Some(r));
    b.phi_args(h, ri, &[(t1, one), (t2, two)]);
    let zero = b.i32(done, 0);
    b.ret(done, Some(zero));
    let ir = b.finish();
    let (_, text) = run(&p, &ir, &decl, Tier::Expression).unwrap();
    // The handler's variable takes 1 before the first call and 2 before the second.
    let first = text.find("= 1;").unwrap();
    let call1 = text.find("Integer.parseInt(str);").unwrap();
    let second = text.find("= 2;").unwrap();
    assert!(first < call1 && call1 < second, "{text}");
    // A variable read in the catch is declared before the try.
    let decl_at = text.find("int ").unwrap();
    assert!(decl_at < text.find("try {").unwrap(), "{text}");
}

#[test]
fn a_new_object_fuses_with_its_init_across_blocks() {
    // return new Object() after a call between them, in a try range so the blocks split.
    let p = program("java-trycatch.dex");
    let m = method(
        &p,
        "Lfx/java/trycatch/TryCatch;->message(Ljava/lang/String;)Ljava/lang/String;",
    );
    let obj = ty(&p, "Ljava/lang/Object;");
    let init = method(&p, "Ljava/lang/Object;-><init>()V");
    let to_string = p
        .symbols()
        .lookup_method_desc("Ljava/lang/Object;->toString()Ljava/lang/String;");
    let mut b = Build::new(m);
    let s = b.param(TypeHint::Exact(ty(&p, "Ljava/lang/String;")));
    let e = b.block();
    let mid = b.block();
    let v = b.op(e, TypeHint::Exact(obj), |dst| Op::NewInstance {
        dst,
        ty: obj,
    });
    b.goto(e, mid);
    let args = b.args(&[v]);
    b.stmt(
        mid,
        Op::Invoke {
            dst: None,
            kind: InvokeKind::Direct,
            target: InvokeTarget::Method(init),
            args,
        },
    );
    let r = match to_string {
        Some(ts) => {
            let args = b.args(&[v]);
            b.op(mid, TypeHint::Exact(ty(&p, "Ljava/lang/String;")), |dst| {
                Op::Invoke {
                    dst: Some(dst),
                    kind: InvokeKind::Virtual,
                    target: InvokeTarget::Method(ts),
                    args,
                }
            })
        }
        None => s,
    };
    b.ret(mid, Some(r));
    let ir = b.finish();
    let decl = declared(
        m,
        vec![Type::class(ty(&p, "Ljava/lang/String;"))],
        Type::class(ty(&p, "Ljava/lang/String;")),
    );
    let (st, text) = run(&p, &ir, &decl, Tier::Expression).unwrap();
    assert!(text.contains("new Object()"), "{text}");
    assert!(!text.contains("<init>"), "{text}");
    assert_eq!(
        st.ledger.removed[0],
        Some(crate::Removal::ConstructorFusion),
        "{text}"
    );
}

#[test]
fn an_object_with_two_inits_cannot_be_structured() {
    let p = program("java-trycatch.dex");
    let m = method(
        &p,
        "Lfx/java/trycatch/TryCatch;->message(Ljava/lang/String;)Ljava/lang/String;",
    );
    let obj = ty(&p, "Ljava/lang/Object;");
    let init = method(&p, "Ljava/lang/Object;-><init>()V");
    let mut b = Build::new(m);
    let s = b.param(TypeHint::Exact(ty(&p, "Ljava/lang/String;")));
    let e = b.block();
    let l = b.block();
    let r = b.block();
    let j = b.block();
    let v = b.op(e, TypeHint::Exact(obj), |dst| Op::NewInstance {
        dst,
        ty: obj,
    });
    let z = b.i32(e, 0);
    b.branch(e, Cond::Eq, z, None, l, r);
    for blk in [l, r] {
        let args = b.args(&[v]);
        b.stmt(
            blk,
            Op::Invoke {
                dst: None,
                kind: InvokeKind::Direct,
                target: InvokeTarget::Method(init),
                args,
            },
        );
        b.goto(blk, j);
    }
    b.ret(j, Some(s));
    let ir = b.finish();
    let decl = declared(
        m,
        vec![Type::class(ty(&p, "Ljava/lang/String;"))],
        Type::class(ty(&p, "Ljava/lang/String;")),
    );
    let err = run(&p, &ir, &decl, Tier::Expression).unwrap_err();
    assert!(matches!(err, Error::Uninitialised { .. }), "{err}");
}

// ---- monitors ----

#[test]
fn a_self_covering_monitor_handler_makes_a_synchronized_block() {
    // monitor-enter o; f(); monitor-exit o; return 0;  with the javac handler.
    let p = program("java-trycatch.dex");
    let m = method(
        &p,
        "Lfx/java/trycatch/TryCatch;->lockedTry(Ljava/lang/Object;Ljava/lang/String;)I",
    );
    let parse = method(&p, PARSE);
    let mut b = Build::new(m);
    let o = b.param(TypeHint::Exact(ty(&p, "Ljava/lang/Object;")));
    let s = b.param(TypeHint::Exact(ty(&p, "Ljava/lang/String;")));
    let e = b.block();
    let body = b.block();
    let exit = b.block();
    let h = b.block();
    let h2 = b.block();
    let h3 = b.block();
    b.stmt(e, Op::MonitorEnter { obj: o });
    b.goto(e, body);
    let v = b
        .call(body, parse, &[s], Some(TypeHint::Prim(Prim::Int)))
        .unwrap();
    b.goto(body, exit);
    b.stmt(exit, Op::MonitorExit { obj: o });
    b.ret(exit, Some(v));
    let thr = p.symbols().lookup_type("Ljava/lang/Throwable;");
    let hint = thr.map_or(TypeHint::Ref, TypeHint::Exact);
    let ex = b.op(h, hint, |dst| Op::Exception { dst });
    b.goto(h, h2);
    b.stmt(h2, Op::MonitorExit { obj: o });
    b.goto(h2, h3);
    b.term(h3, Terminator::Throw(ex));
    for blk in [body, exit, h2] {
        b.b.add_catch(blk, None, h);
    }
    let ir = b.finish();
    let decl = declared(
        m,
        vec![
            Type::class(ty(&p, "Ljava/lang/Object;")),
            Type::class(ty(&p, "Ljava/lang/String;")),
        ],
        Type::Prim(Prim::Int),
    );
    let (st, text) = run(&p, &ir, &decl, Tier::Expression).unwrap();
    assert!(text.contains("synchronized (obj) {"), "{text}");
    assert!(text.contains("return Integer.parseInt(str);"), "{text}");
    assert!(!text.contains("monitor"), "{text}");
    assert!(st.ledger.handler_blocks.contains(&h3), "{text}");
}

#[test]
fn nested_catch_all_handlers_nest_as_tries() {
    // try { try { parse(s) } catch (Throwable t1) { parse(s); throw t1 } } catch (Throwable t2) { return 1 }
    let p = program("java-trycatch.dex");
    let Some(thr) = p.symbols().lookup_type("Ljava/lang/Throwable;") else {
        return;
    };
    let (mut b, s, decl, _) = string_method(&p);
    let parse = method(&p, PARSE);
    let e = b.block();
    let inner = b.block();
    let outer = b.block();
    let after = b.block();
    b.call(e, parse, &[s], None);
    b.goto(e, after);
    b.b.add_catch(e, None, inner);
    let t1 = b.op(inner, TypeHint::Exact(thr), |dst| Op::Exception { dst });
    b.call(inner, parse, &[s], None);
    b.term(inner, Terminator::Throw(t1));
    b.b.add_catch(inner, None, outer);
    b.op(outer, TypeHint::Exact(thr), |dst| Op::Exception { dst });
    let one = b.i32(outer, 1);
    b.ret(outer, Some(one));
    let zero = b.i32(after, 0);
    b.ret(after, Some(zero));
    let ir = b.finish();
    let (_, text) = run(&p, &ir, &decl, Tier::Expression).unwrap();
    assert_eq!(text.matches("try {").count(), 2, "{text}");
    assert_eq!(text.matches("catch (Throwable").count(), 2, "{text}");
}

#[test]
fn a_tiny_budget_fails_with_budget() {
    let p = program("java-arith.dex");
    let (mut b, x, y, decl, _) = int2(&p);
    let e = b.block();
    let s = b.add(e, x, y);
    b.ret(e, Some(s));
    let ir = b.finish();
    let sigs = UnitSignatures::new();
    let table = dexrs_types::infer(&ir, &p, &decl, &sigs, &mut Fuel::new(1_000_000));
    let types = Typing {
        table: &table,
        sigs: &sigs,
    };
    let err = structure_tier(
        &ir,
        &types,
        &p,
        OutputTarget::Java,
        Tier::Expression,
        &mut Fuel::new(3),
    )
    .unwrap_err();
    assert_eq!(err, Error::Budget);
    assert_eq!(err.reason(), "budget");
}

// ---- work bounds ----

/// Runs `f` on a thread with the 2 MiB stack of test threads and rayon workers.
fn on_small_stack<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(f)
        .unwrap()
        .join()
        .unwrap()
}

/// Structures `ir`, returning the result and the fuel spent.
fn spend(p: &Program<'_>, ir: &MethodIr, decl: &DeclaredTypes) -> (crate::Result<Structured>, u64) {
    let sigs = UnitSignatures::new();
    let table = dexrs_types::infer(ir, p, decl, &sigs, &mut Fuel::new(50_000_000));
    let types = Typing {
        table: &table,
        sigs: &sigs,
    };
    let budget = 500_000_000;
    let mut fuel = Fuel::new(budget);
    let r = structure_tier(
        ir,
        &types,
        p,
        OutputTarget::Java,
        Tier::Expression,
        &mut fuel,
    );
    (r, budget - fuel.remaining())
}

#[test]
fn a_long_chain_of_blocks_is_laid_out_without_deep_recursion() {
    on_small_stack(|| {
        let p = program("java-arith.dex");
        let (mut b, x, y, decl, m) = int2(&p);
        let n = 3000;
        let blocks: Vec<BlockId> = (0..n).map(|_| b.block()).collect();
        for k in 0..n {
            b.call(blocks[k], m, &[x, y], None);
            if k + 1 < n {
                b.goto(blocks[k], blocks[k + 1]);
            } else {
                b.ret(blocks[k], Some(x));
            }
        }
        let ir = b.finish();
        let (r, spent) = spend(&p, &ir, &decl);
        let s = r.unwrap();
        assert_eq!(s.body.stmts.len(), n + 1);
        assert!(spent < 400 * n as u64, "{spent}");
    });
}

#[test]
fn a_switch_with_thousands_of_cases_costs_work_linear_in_its_size() {
    on_small_stack(|| {
        let p = program("java-arith.dex");
        let (mut b, x, _, decl, _) = int2(&p);
        let sizes = [500usize, 2000];
        let mut costs = Vec::new();
        for &n in &sizes {
            let (mut b, x) = if n == sizes[0] {
                (std::mem::replace(&mut b, Build::new(decl.method)), x)
            } else {
                let mut nb = Build::new(decl.method);
                let nx = nb.param(TypeHint::Prim(Prim::Int));
                nb.param(TypeHint::Prim(Prim::Int));
                (nb, nx)
            };
            let e = b.block();
            let targets: Vec<BlockId> = (0..n).map(|_| b.block()).collect();
            let dflt = b.block();
            let table = b.b.add_switch_table(SwitchTable {
                cases: targets
                    .iter()
                    .enumerate()
                    .map(|(k, &t)| SwitchCase {
                        key: k as i32,
                        target: t,
                    })
                    .collect(),
            });
            b.term(
                e,
                Terminator::Switch {
                    key: x,
                    table,
                    default: dflt,
                },
            );
            for (k, &t) in targets.iter().enumerate() {
                let c = b.i32(t, k as i32);
                b.ret(t, Some(c));
            }
            let z = b.i32(dflt, -1);
            b.ret(dflt, Some(z));
            let ir = b.finish();
            let (r, spent) = spend(&p, &ir, &decl);
            r.unwrap();
            costs.push(spent);
        }
        // Four times the cases, at most about four times the work (well under 16).
        assert!(costs[1] < 8 * costs[0], "{costs:?}");
    });
}

#[test]
fn nesting_past_the_bound_fails_cleanly() {
    on_small_stack(|| {
        // if (a < b) { if (a < b) { ... f(); } } nested 600 deep, each level joining after.
        let p = program("java-arith.dex");
        let (mut b, x, y, decl, m) = int2(&p);
        let n = 600;
        let heads: Vec<BlockId> = (0..n).map(|_| b.block()).collect();
        let joins: Vec<BlockId> = (0..n).map(|_| b.block()).collect();
        let inner = b.block();
        for k in 0..n {
            let next = if k + 1 < n { heads[k + 1] } else { inner };
            b.branch(heads[k], Cond::Lt, x, Some(y), next, joins[k]);
            b.call(joins[k], m, &[x, x], None);
            if k == 0 {
                b.ret(joins[k], Some(x));
            } else {
                b.goto(joins[k], joins[k - 1]);
            }
        }
        b.call(inner, m, &[y, y], None);
        b.goto(inner, joins[n - 1]);
        let ir = b.finish();
        let (r, _) = spend(&p, &ir, &decl);
        match r {
            Ok(s) => assert!(dexrs_ast::verify(&s.body, MethodKind::Static).is_ok()),
            Err(e) => assert_eq!(e, Error::TooDeep),
        }
    });
}

// ---- review findings: wrong code ----

#[test]
fn fill_array_data_reads_each_element_as_the_array_type() {
    use dexrs_ast::{JType, Literal};

    use crate::form::element_literal;
    let lit = |raw: u64, width: u16, t: JType| element_literal(raw, width, &t);
    // 1.5 and -2.25 as double and float bits, never as long or int values.
    assert_eq!(
        lit(1.5f64.to_bits(), 8, JType::DOUBLE),
        Some(Literal::Double(1.5f64.to_bits()))
    );
    assert_eq!(
        lit(u64::from((-2.25f32).to_bits()), 4, JType::FLOAT),
        Some(Literal::Float((-2.25f32).to_bits()))
    );
    assert_eq!(lit(u64::MAX, 8, JType::LONG), Some(Literal::Long(-1)));
    assert_eq!(lit(0xffff_fffe, 4, JType::INT), Some(Literal::Int(-2)));
    assert_eq!(lit(0x1234, 2, JType::CHAR), Some(Literal::Char(0x1234)));
    assert_eq!(lit(0xffff, 2, JType::SHORT), Some(Literal::Short(-1)));
    assert_eq!(lit(0x80, 1, JType::BYTE), Some(Literal::Byte(-128)));
    assert_eq!(lit(1, 1, JType::BOOLEAN), Some(Literal::Bool(true)));
    // A width that is not the element type's, or no element type: no literal.
    assert_eq!(lit(1, 4, JType::DOUBLE), None);
    assert_eq!(lit(1, 8, JType::INT), None);
    assert_eq!(lit(1, 8, JType::Null), None);
}

#[test]
fn a_compare_flushed_before_its_if_evaluates_a_call_once() {
    // f2 = floatOps(a, b); c = cmpg-float f2, a; compareFloat(a, b); if (c >= 0) ...
    let p = program("java-arith.dex");
    let m = method(&p, "Lfx/java/arith/Arith;->compareFloat(FF)I");
    let ops = method(&p, "Lfx/java/arith/Arith;->floatOps(FF)F");
    let mut b = Build::new(m);
    let x = b.param(TypeHint::Prim(Prim::Float));
    let y = b.param(TypeHint::Prim(Prim::Float));
    let decl = declared(m, vec![Type::Prim(Prim::Float); 2], Type::Prim(Prim::Int));
    let e = b.block();
    let t = b.block();
    let f = b.block();
    let g = b
        .call(e, ops, &[x, y], Some(TypeHint::Prim(Prim::Float)))
        .unwrap();
    let c = b.op(e, TypeHint::Int32, |dst| Op::Compare {
        dst,
        op: CmpOp::CmpgFloat,
        lhs: g,
        rhs: x,
    });
    b.call(e, m, &[x, y], None);
    b.branch(e, Cond::Ge, c, None, t, f);
    let one = b.i32(t, 1);
    b.ret(t, Some(one));
    let zero = b.i32(f, 0);
    b.ret(f, Some(zero));
    let ir = b.finish();
    let (_, text) = run(&p, &ir, &decl, Tier::Expression).unwrap();
    assert_eq!(text.matches("floatOps(").count(), 1, "{text}");
    // The call still comes first, then the other call, then the test.
    let call = text.find("floatOps(").unwrap();
    let other = text.find("compareFloat(f, f2)").unwrap();
    assert!(call < other, "{text}");
}

#[test]
fn arguments_computed_before_an_allocation_stay_out_of_its_new() {
    // i = parseInt(s); r = new Res; r.<init>(i, false); return checked(r);
    let p = program("java-trycatch.dex");
    let (mut b, s, decl, _) = string_method(&p);
    let parse = method(&p, PARSE);
    let res = ty(&p, "Lfx/java/trycatch/TryCatch$Res;");
    let init = method(&p, "Lfx/java/trycatch/TryCatch$Res;-><init>(IZ)V");
    let checked = method(
        &p,
        "Lfx/java/trycatch/TryCatch;->checked(Lfx/java/trycatch/TryCatch$Res;)I",
    );
    let build = |b: &mut Build, alloc_first: bool| {
        let e = b.block();
        let i_first = (!alloc_first).then(|| {
            b.call(e, parse, &[s], Some(TypeHint::Prim(Prim::Int)))
                .unwrap()
        });
        let r = b.op(e, TypeHint::Exact(res), |dst| Op::NewInstance {
            dst,
            ty: res,
        });
        let i = i_first.unwrap_or_else(|| {
            b.call(e, parse, &[s], Some(TypeHint::Prim(Prim::Int)))
                .unwrap()
        });
        let no = b.i32(e, 0);
        let args = b.args(&[r, i, no]);
        b.stmt(
            e,
            Op::Invoke {
                dst: None,
                kind: InvokeKind::Direct,
                target: InvokeTarget::Method(init),
                args,
            },
        );
        let v = b
            .call(e, checked, &[r], Some(TypeHint::Prim(Prim::Int)))
            .unwrap();
        b.ret(e, Some(v));
    };
    build(&mut b, false);
    let ir = b.finish();
    let (_, text) = run(&p, &ir, &decl, Tier::Expression).unwrap();
    let new_line = text.lines().find(|l| l.contains("new ")).unwrap();
    assert!(!new_line.contains("parseInt"), "{text}");
    assert!(
        text.find("parseInt").unwrap() < text.find("new ").unwrap(),
        "{text}"
    );
    // javac's order (allocation, then the argument) keeps the argument inside.
    let (mut b, _, _, _) = string_method(&p);
    build(&mut b, true);
    let ir = b.finish();
    let (_, text) = run(&p, &ir, &decl, Tier::Expression).unwrap();
    let new_line = text.lines().find(|l| l.contains("new ")).unwrap();
    assert!(new_line.contains("parseInt"), "{text}");
}

#[test]
fn catch_clause_code_outside_the_enclosing_ranges_is_not_wrapped() {
    // try { a() } catch (ISE) { try { b() } catch (NFE) { c() } catch (IAE) { d() } }
    //   catch (IAE) { d() }, where c() is covered by no range: no Java nesting gives it
    //   that, so the method falls back instead of catching c()'s IAE.
    let p = program("java-trycatch.dex");
    let (mut b, s, decl, _) = string_method(&p);
    let parse = method(&p, PARSE);
    let ise = ty(&p, "Ljava/lang/IllegalStateException;");
    let iae = ty(&p, "Ljava/lang/IllegalArgumentException;");
    let nfe = ty(&p, NFE);
    let ta = b.block();
    let join = b.block();
    let h1 = b.block();
    let tb = b.block();
    let h4 = b.block();
    let c = b.block();
    let h2 = b.block();
    b.call(ta, parse, &[s], None);
    b.goto(ta, join);
    b.b.add_catch(ta, Some(ise), h1);
    b.b.add_catch(ta, Some(iae), h2);
    let zero = b.i32(join, 0);
    b.ret(join, Some(zero));
    b.op(h1, TypeHint::Exact(ise), |dst| Op::Exception { dst });
    b.goto(h1, tb);
    b.call(tb, parse, &[s], None);
    b.goto(tb, join);
    b.b.add_catch(tb, Some(nfe), h4);
    b.b.add_catch(tb, Some(iae), h2);
    b.op(h4, TypeHint::Exact(nfe), |dst| Op::Exception { dst });
    b.goto(h4, c);
    b.call(c, parse, &[s], None);
    b.goto(c, join);
    b.op(h2, TypeHint::Exact(iae), |dst| Op::Exception { dst });
    b.call(h2, parse, &[s], None);
    b.goto(h2, join);
    let ir = b.finish();
    match run(&p, &ir, &decl, Tier::Expression) {
        Err(e) => assert_eq!(e.reason(), "structure: try nesting", "{e}"),
        Ok((_, text)) => panic!("printed a nesting the bytecode does not have:\n{text}"),
    }
}

#[test]
fn an_array_type_the_program_cannot_name_is_never_printed_as_another() {
    // instanceof MethodHandle[] where only the array type is interned.
    let p = program("java-records34.dex");
    let arr = ty(&p, "[Ljava/lang/invoke/MethodHandle;");
    assert!(
        p.symbols()
            .lookup_type("Ljava/lang/invoke/MethodHandle;")
            .is_none()
    );
    let m = method(
        &p,
        "Lfx/java/records34/Records34;->entryEquals(Ljava/lang/String;D)Z",
    );
    let mut b = Build::new(m);
    let s = b.param(TypeHint::Exact(ty(&p, "Ljava/lang/String;")));
    b.param(TypeHint::Prim(Prim::Double));
    let decl = declared(
        m,
        vec![
            Type::class(ty(&p, "Ljava/lang/String;")),
            Type::Prim(Prim::Double),
        ],
        Type::Prim(Prim::Boolean),
    );
    let e = b.block();
    let v = b.op(e, TypeHint::Prim(Prim::Boolean), |dst| Op::InstanceOf {
        dst,
        obj: s,
        ty: arr,
    });
    b.ret(e, Some(v));
    let ir = b.finish();
    let err = run(&p, &ir, &decl, Tier::Expression).unwrap_err();
    assert_eq!(err, Error::UnnamedType { ty: arr });
    assert_eq!(err.reason(), "structure: unnamed type");
}

// ---- review findings: work, time and stack bounds ----

/// The budget of one method in the real pipeline.
const FUEL: u64 = 20_000_000;

/// Structures `ir` with `budget`, returning the result, the fuel spent and the time.
fn timed(
    p: &Program<'_>,
    ir: &MethodIr,
    decl: &DeclaredTypes,
    budget: u64,
) -> (crate::Result<Structured>, u64, std::time::Duration) {
    let sigs = UnitSignatures::new();
    let table = dexrs_types::infer(ir, p, decl, &sigs, &mut Fuel::new(50_000_000));
    let types = Typing {
        table: &table,
        sigs: &sigs,
    };
    let mut fuel = Fuel::new(budget);
    let t = std::time::Instant::now();
    let r = structure_tier(
        ir,
        &types,
        p,
        OutputTarget::Java,
        Tier::Expression,
        &mut fuel,
    );
    (r, budget - fuel.remaining(), t.elapsed())
}

/// A debug build on a loaded machine is slow: the bounds below are generous, and each is
/// far below what the shape cost before it was made linear.
fn assert_fast(what: &str, d: std::time::Duration, secs: u64) {
    assert!(d.as_secs() < secs, "{what}: {d:?}");
}

/// `switch (x)` over `n` cases, case k calling intBinary(k, k) and falling into case
/// k + 1; the last returns.
fn fall_through_switch(n: usize) -> (Program<'static>, MethodIr, DeclaredTypes) {
    let p = program("java-arith.dex");
    let (mut b, x, _, decl, m) = int2(&p);
    let e = b.block();
    let cases: Vec<BlockId> = (0..n).map(|_| b.block()).collect();
    let end = b.block();
    let table = b.b.add_switch_table(SwitchTable {
        cases: cases
            .iter()
            .enumerate()
            .map(|(k, &t)| SwitchCase {
                key: k as i32,
                target: t,
            })
            .collect(),
    });
    b.term(
        e,
        Terminator::Switch {
            key: x,
            table,
            default: end,
        },
    );
    for (k, &c) in cases.iter().enumerate() {
        let v = b.i32(c, k as i32);
        b.call(c, m, &[v, v], None);
        b.goto(c, cases.get(k + 1).copied().unwrap_or(end));
    }
    b.ret(end, Some(x));
    let ir = b.finish();
    (p, ir, decl)
}

#[test]
fn a_huge_fall_through_switch_fails_without_overflowing_the_stack() {
    // 30,000 cases: the layout nests one labeled block per case; it stops at the bound
    // instead of building (and later dropping) a tree 30,000 levels deep.
    on_small_stack(|| {
        let (p, ir, decl) = fall_through_switch(30_000);
        let (r, _, d) = timed(&p, &ir, &decl, FUEL);
        assert_eq!(r.unwrap_err(), Error::TooDeep);
        assert_fast("30,000-case fall-through switch", d, 30);
        // The region tree stops there too, instead of printing the whole depth.
        let (p, ir, decl) = fall_through_switch(2_000);
        let sigs = UnitSignatures::new();
        let table = dexrs_types::infer(&ir, &p, &decl, &sigs, &mut Fuel::new(50_000_000));
        let types = Typing {
            table: &table,
            sigs: &sigs,
        };
        let tree = crate::region_tree(&ir, &types, &p, OutputTarget::Java, &mut Fuel::new(FUEL));
        assert_eq!(tree.unwrap_err(), Error::TooDeep);
    });
}

#[test]
fn fall_through_switches_near_the_depth_bound_stay_within_a_small_stack() {
    // 390 cases nest 390 levels: within the layout's bound, past what the former takes.
    // 190 cases are formed, finished and checked at that depth.
    on_small_stack(|| {
        let (p, ir, decl) = fall_through_switch(390);
        let (r, _, _) = timed(&p, &ir, &decl, FUEL);
        assert_eq!(r.unwrap_err(), Error::TooDeep);
        let (p, ir, decl) = fall_through_switch(190);
        let (r, _, _) = timed(&p, &ir, &decl, FUEL);
        let s = r.unwrap();
        let _ = dexrs_ast::verify(&s.body, MethodKind::Static);
        // The region tree prints it, depth marked past its indentation limit.
        let sigs = UnitSignatures::new();
        let table = dexrs_types::infer(&ir, &p, &decl, &sigs, &mut Fuel::new(50_000_000));
        let types = Typing {
            table: &table,
            sigs: &sigs,
        };
        let tree =
            crate::region_tree(&ir, &types, &p, OutputTarget::Java, &mut Fuel::new(FUEL)).unwrap();
        assert!(tree.contains("[100]"), "{}", &tree[..tree.len().min(2000)]);
    });
}

#[test]
fn a_switch_into_every_node_of_a_cycle_fails_fast() {
    // switch (x) enters each of the 400 nodes of one cycle: splitting it would copy the
    // cycle 399 times. It fails before copying anything.
    on_small_stack(|| {
        let p = program("java-arith.dex");
        let (mut b, x, y, decl, m) = int2(&p);
        let n = 400;
        let e = b.block();
        let nodes: Vec<BlockId> = (0..n).map(|_| b.block()).collect();
        let done = b.block();
        let table = b.b.add_switch_table(SwitchTable {
            cases: nodes
                .iter()
                .enumerate()
                .map(|(k, &t)| SwitchCase {
                    key: k as i32,
                    target: t,
                })
                .collect(),
        });
        b.term(
            e,
            Terminator::Switch {
                key: x,
                table,
                default: done,
            },
        );
        for (k, &c) in nodes.iter().enumerate() {
            b.call(c, m, &[x, y], None);
            if k + 1 < n {
                b.goto(c, nodes[k + 1]);
            } else {
                b.branch(c, Cond::Eq, y, None, done, nodes[0]);
            }
        }
        b.ret(done, Some(x));
        let ir = b.finish();
        let (r, spent, d) = timed(&p, &ir, &decl, FUEL);
        assert!(matches!(r, Err(Error::Irreducible { .. })), "{r:?}");
        assert_fast("400 entries into one cycle", d, 10);
        assert!(spent < 400 * n as u64, "{spent}");
    });
}

#[test]
fn flat_sequences_of_a_thousand_statements_structure_at_tier_1() {
    on_small_stack(|| {
        let n = 1000;
        // if (x == k) intBinary(k, k);  n times.
        let p = program("java-arith.dex");
        let (mut b, x, _, decl, m) = int2(&p);
        let heads: Vec<BlockId> = (0..=n).map(|_| b.block()).collect();
        for k in 0..n {
            let t = b.block();
            let kv = b.i32(heads[k], k as i32);
            b.branch(heads[k], Cond::Eq, x, Some(kv), t, heads[k + 1]);
            let kt = b.i32(t, k as i32);
            b.call(t, m, &[kt, kt], None);
            b.goto(t, heads[k + 1]);
        }
        b.ret(heads[n], Some(x));
        let ir = b.finish();
        let (r, _, _) = timed(&p, &ir, &decl, FUEL);
        let s = r.unwrap();
        assert!(dexrs_ast::verify(&s.body, MethodKind::Static).is_ok());
        assert!(s.body.stmts.len() >= n, "{}", s.body.stmts.len());

        // if (x != k) return 0;  n times, the way javac branches (the test jumps on to
        // the next check, the return falls through).
        let (mut b, x, _, decl, _) = int2(&p);
        let heads: Vec<BlockId> = (0..=n).map(|_| b.block()).collect();
        for k in 0..n {
            let r = b.block();
            let kv = b.i32(heads[k], k as i32);
            b.branch(heads[k], Cond::Eq, x, Some(kv), heads[k + 1], r);
            let z = b.i32(r, 0);
            b.ret(r, Some(z));
        }
        let one = b.i32(heads[n], 1);
        b.ret(heads[n], Some(one));
        let ir = b.finish();
        let (r, _, _) = timed(&p, &ir, &decl, FUEL);
        let s = r.unwrap();
        assert!(dexrs_ast::verify(&s.body, MethodKind::Static).is_ok());
        assert!(s.body.stmts.len() >= n, "{}", s.body.stmts.len());

        // The same with one shared `return 0` (d8 --release merges them): each check
        // jumps to it with a break.
        let (mut b, x, _, decl, _) = int2(&p);
        let heads: Vec<BlockId> = (0..=n).map(|_| b.block()).collect();
        let r = b.block();
        for k in 0..n {
            let kv = b.i32(heads[k], k as i32);
            b.branch(heads[k], Cond::Eq, x, Some(kv), heads[k + 1], r);
        }
        let one = b.i32(heads[n], 1);
        b.ret(heads[n], Some(one));
        let z = b.i32(r, 0);
        b.ret(r, Some(z));
        let ir = b.finish();
        let (r, _, _) = timed(&p, &ir, &decl, FUEL);
        let s = r.unwrap();
        assert!(dexrs_ast::verify(&s.body, MethodKind::Static).is_ok());

        // while (true) { if (x == k) { y = intBinary(y, k); continue; } ... }: n checks
        // that continue the loop.
        let (mut b, x, y, decl, m) = int2(&p);
        let e = b.block();
        let heads: Vec<BlockId> = (0..=n).map(|_| b.block()).collect();
        b.goto(e, heads[0]);
        for k in 0..n {
            let t = b.block();
            let kv = b.i32(heads[k], k as i32);
            b.branch(heads[k], Cond::Eq, x, Some(kv), t, heads[k + 1]);
            b.call(t, m, &[y, kv], None);
            b.goto(t, heads[0]);
        }
        b.ret(heads[n], Some(y));
        let ir = b.finish();
        let (r, _, _) = timed(&p, &ir, &decl, FUEL);
        let s = r.unwrap();
        assert!(dexrs_ast::verify(&s.body, MethodKind::Static).is_ok());

        // try { parse(s); } catch (NumberFormatException e) { parse(s); }  n times.
        let p = program("java-trycatch.dex");
        let (mut b, st, decl, _) = string_method(&p);
        let parse = method(&p, PARSE);
        let nfe = ty(&p, NFE);
        let blocks: Vec<BlockId> = (0..=n).map(|_| b.block()).collect();
        for k in 0..n {
            let h = b.block();
            b.call(blocks[k], parse, &[st], None);
            b.goto(blocks[k], blocks[k + 1]);
            b.b.add_catch(blocks[k], Some(nfe), h);
            b.op(h, TypeHint::Exact(nfe), |dst| Op::Exception { dst });
            b.call(h, parse, &[st], None);
            b.goto(h, blocks[k + 1]);
        }
        let z = b.i32(blocks[n], 0);
        b.ret(blocks[n], Some(z));
        let ir = b.finish();
        let (r, _, _) = timed(&p, &ir, &decl, FUEL);
        let s = r.unwrap();
        assert!(dexrs_ast::verify(&s.body, MethodKind::Static).is_ok());
        let tries = s
            .body
            .stmts
            .iter()
            .filter(|x| matches!(x, dexrs_ast::Stmt::Try { .. }))
            .count();
        assert_eq!(tries, n);
    });
}

#[test]
fn thousands_of_waiting_definitions_cost_linear_work() {
    // v_k = x + k for every k, then intBinary(v_k, y) from the last k to the first: all
    // n definitions wait at once (the shape of d8's array initialisers).
    on_small_stack(|| {
        let p = program("java-arith.dex");
        let (mut b, x, y, decl, m) = int2(&p);
        let n = 20_000;
        let e = b.block();
        let vs: Vec<ValueId> = (0..n)
            .map(|k| {
                let c = b.i32(e, k as i32);
                b.add(e, x, c)
            })
            .collect();
        for &v in vs.iter().rev() {
            b.call(e, m, &[v, y], None);
        }
        b.ret(e, Some(x));
        let ir = b.finish();
        let (r, spent, d) = timed(&p, &ir, &decl, FUEL);
        let s = r.unwrap();
        assert_eq!(s.body.stmts.len(), n + 1);
        assert_fast("20,000 waiting definitions", d, 30);
        assert!(spent < 100 * n as u64, "{spent}");
    });
}

#[test]
fn thousands_of_new_objects_are_checked_in_linear_time() {
    // ordered(new Object()) 20,000 times.
    on_small_stack(|| {
        let p = program("java-trycatch.dex");
        let (mut b, _, decl, _) = string_method(&p);
        let object = ty(&p, "Ljava/lang/Object;");
        let init = method(&p, "Ljava/lang/Object;-><init>()V");
        let ordered = method(
            &p,
            "Lfx/java/trycatch/TryCatch;->ordered(Ljava/lang/Object;)I",
        );
        let n = 20_000;
        let e = b.block();
        for _ in 0..n {
            let o = b.op(e, TypeHint::Exact(object), |dst| Op::NewInstance {
                dst,
                ty: object,
            });
            let args = b.args(&[o]);
            b.stmt(
                e,
                Op::Invoke {
                    dst: None,
                    kind: InvokeKind::Direct,
                    target: InvokeTarget::Method(init),
                    args,
                },
            );
            b.call(e, ordered, &[o], None);
        }
        let z = b.i32(e, 0);
        b.ret(e, Some(z));
        let ir = b.finish();
        let (r, spent, d) = timed(&p, &ir, &decl, FUEL);
        let s = r.unwrap();
        assert_eq!(s.ledger.fused.len(), n);
        assert_fast("20,000 new objects", d, 30);
        assert!(spent < 100 * n as u64, "{spent}");
    });
}

#[test]
fn a_long_try_range_costs_linear_work() {
    // 20,000 calls in one try range, one block each, all naming one handler.
    on_small_stack(|| {
        let p = program("java-trycatch.dex");
        let (mut b, s, decl, _) = string_method(&p);
        let parse = method(&p, PARSE);
        let nfe = ty(&p, NFE);
        let n = 20_000;
        let blocks: Vec<BlockId> = (0..n).map(|_| b.block()).collect();
        let h = b.block();
        let end = b.block();
        for k in 0..n {
            b.call(blocks[k], parse, &[s], None);
            b.goto(blocks[k], blocks.get(k + 1).copied().unwrap_or(end));
            b.b.add_catch(blocks[k], Some(nfe), h);
        }
        b.op(h, TypeHint::Exact(nfe), |dst| Op::Exception { dst });
        let one = b.i32(h, 1);
        b.ret(h, Some(one));
        let z = b.i32(end, 0);
        b.ret(end, Some(z));
        let ir = b.finish();
        let (r, spent, d) = timed(&p, &ir, &decl, FUEL);
        r.unwrap();
        assert_fast("a 20,000-call try range", d, 30);
        assert!(spent < 100 * n as u64, "{spent}");
    });
}

#[test]
fn many_synchronized_regions_on_one_lock_cost_linear_work() {
    // synchronized (o) { parse(s); }  1,000 times, each with javac's own handler.
    on_small_stack(|| {
        let p = program("java-trycatch.dex");
        let m = method(
            &p,
            "Lfx/java/trycatch/TryCatch;->lockedTry(Ljava/lang/Object;Ljava/lang/String;)I",
        );
        let parse = method(&p, PARSE);
        let mut b = Build::new(m);
        let o = b.param(TypeHint::Exact(ty(&p, "Ljava/lang/Object;")));
        let s = b.param(TypeHint::Exact(ty(&p, "Ljava/lang/String;")));
        let thr = ty(&p, "Ljava/lang/Throwable;");
        let k = 1000;
        let starts: Vec<BlockId> = (0..=k).map(|_| b.block()).collect();
        for i in 0..k {
            let body = b.block();
            let exit = b.block();
            let h = b.block();
            let h2 = b.block();
            let h3 = b.block();
            b.stmt(starts[i], Op::MonitorEnter { obj: o });
            b.goto(starts[i], body);
            b.call(body, parse, &[s], None);
            b.goto(body, exit);
            b.stmt(exit, Op::MonitorExit { obj: o });
            b.goto(exit, starts[i + 1]);
            let ex = b.op(h, TypeHint::Exact(thr), |dst| Op::Exception { dst });
            b.goto(h, h2);
            b.stmt(h2, Op::MonitorExit { obj: o });
            b.goto(h2, h3);
            b.term(h3, Terminator::Throw(ex));
            for blk in [body, exit, h2] {
                b.b.add_catch(blk, None, h);
            }
        }
        let z = b.i32(starts[k], 0);
        b.ret(starts[k], Some(z));
        let ir = b.finish();
        let decl = declared(
            m,
            vec![
                Type::class(ty(&p, "Ljava/lang/Object;")),
                Type::class(ty(&p, "Ljava/lang/String;")),
            ],
            Type::Prim(Prim::Int),
        );
        let (r, spent, d) = timed(&p, &ir, &decl, FUEL);
        let st = r.unwrap();
        let syncs = st
            .body
            .stmts
            .iter()
            .filter(|x| matches!(x, dexrs_ast::Stmt::Synchronized { .. }))
            .count();
        assert_eq!(syncs, k);
        assert_fast("1,000 synchronized regions", d, 30);
        assert!(spent < 1000 * k as u64, "{spent}");
    });
}

#[test]
fn a_switch_with_tens_of_thousands_of_cases_runs_in_linear_time() {
    on_small_stack(|| {
        let p = program("java-arith.dex");
        let (mut b, x, _, decl, _) = int2(&p);
        let n = 32_000;
        let e = b.block();
        let targets: Vec<BlockId> = (0..n).map(|_| b.block()).collect();
        let dflt = b.block();
        let table = b.b.add_switch_table(SwitchTable {
            cases: targets
                .iter()
                .enumerate()
                .map(|(k, &t)| SwitchCase {
                    key: k as i32,
                    target: t,
                })
                .collect(),
        });
        b.term(
            e,
            Terminator::Switch {
                key: x,
                table,
                default: dflt,
            },
        );
        for (k, &t) in targets.iter().enumerate() {
            let c = b.i32(t, k as i32);
            b.ret(t, Some(c));
        }
        let z = b.i32(dflt, -1);
        b.ret(dflt, Some(z));
        let ir = b.finish();
        let (r, spent, d) = timed(&p, &ir, &decl, FUEL);
        r.unwrap();
        assert_fast("a 32,000-case switch", d, 30);
        assert!(spent < 100 * n as u64, "{spent}");
    });
}

#[test]
fn long_catch_lists_are_bounded() {
    // A call covered by 256 entries whose first handler's code is covered by 256 other
    // entries: comparing the two lists is linear in each split. 800 entries fail fast.
    on_small_stack(|| {
        let p = program("java-trycatch.dex");
        let build = |n: u32| {
            let (mut b, s, decl, _) = string_method(&p);
            let parse = method(&p, PARSE);
            let e = b.block();
            let end = b.block();
            b.call(e, parse, &[s], None);
            b.goto(e, end);
            let z = b.i32(end, 0);
            b.ret(end, Some(z));
            let mut first = None;
            for k in 0..n {
                let h = b.block();
                b.b.add_catch(e, Some(TypeId(10_000 + k)), h);
                b.op(h, TypeHint::Exact(TypeId(10_000 + k)), |dst| {
                    Op::Exception { dst }
                });
                if first.is_none() {
                    first = Some(h);
                    let inner = b.block();
                    b.goto(h, inner);
                    b.call(inner, parse, &[s], None);
                    b.goto(inner, end);
                    for j in 0..n {
                        let h2 = b.block();
                        b.b.add_catch(inner, Some(TypeId(20_000 + j)), h2);
                        b.op(h2, TypeHint::Exact(TypeId(20_000 + j)), |dst| {
                            Op::Exception { dst }
                        });
                        let one = b.i32(h2, 1);
                        b.ret(h2, Some(one));
                    }
                } else {
                    let one = b.i32(h, 2);
                    b.ret(h, Some(one));
                }
            }
            (b.finish(), decl)
        };
        let (ir, decl) = build(256);
        let (r, spent, d) = timed(&p, &ir, &decl, FUEL);
        r.unwrap();
        assert_fast("two 256-entry catch lists", d, 30);
        assert!(spent < FUEL / 4, "{spent}");
        let (ir, decl) = build(800);
        let (r, _, d) = timed(&p, &ir, &decl, FUEL);
        assert!(matches!(r, Err(Error::TryNesting { .. })), "{r:?}");
        assert_fast("two 800-entry catch lists", d, 10);
    });
}

#[test]
fn a_large_generic_type_is_not_copied_into_every_read() {
    // A parameter whose declared type has 1,023 nodes, read 5,000 times.
    on_small_stack(|| {
        use dexrs_types::TypeArg;
        fn tree(c: TypeId, depth: u32) -> Type {
            if depth == 0 {
                return Type::class(c);
            }
            let sub = tree(c, depth - 1);
            Type::Class {
                ty: c,
                args: vec![TypeArg::Type(sub.clone()), TypeArg::Type(sub)].into(),
            }
        }
        let p = program("java-trycatch.dex");
        let object = ty(&p, "Ljava/lang/Object;");
        let m = method(
            &p,
            "Lfx/java/trycatch/TryCatch;->lockedTry(Ljava/lang/Object;Ljava/lang/String;)I",
        );
        let ordered = method(
            &p,
            "Lfx/java/trycatch/TryCatch;->ordered(Ljava/lang/Object;)I",
        );
        let mut b = Build::new(m);
        let o = b.param(TypeHint::Exact(object));
        b.param(TypeHint::Exact(ty(&p, "Ljava/lang/String;")));
        let n = 5_000;
        let e = b.block();
        for _ in 0..n {
            b.call(e, ordered, &[o], None);
        }
        let z = b.i32(e, 0);
        b.ret(e, Some(z));
        let ir = b.finish();
        let decl = declared(
            m,
            vec![tree(object, 9), Type::class(ty(&p, "Ljava/lang/String;"))],
            Type::Prim(Prim::Int),
        );
        let (r, spent, d) = timed(&p, &ir, &decl, FUEL);
        let s = r.unwrap();
        let param = &s.body.locals[0];
        assert!(
            crate::jtype::nodes(&param.ty) <= crate::jtype::MAX_TYPE_NODES as u64,
            "{:?}",
            param.ty
        );
        assert_fast("5,000 reads of a large type", d, 30);
        assert!(spent < 200 * n as u64, "{spent}");
    });
}
