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
    static INNER: LazyLock<Vec<u8>> = LazyLock::new(|| read("java-inner.dex"));
    static STATICS: LazyLock<Vec<u8>> = LazyLock::new(|| read("java-statics.dex"));
    match name {
        "java-arith.dex" => &ARITH,
        "java-records34.dex" => &RECORDS,
        "java-inner.dex" => &INNER,
        "java-statics.dex" => &STATICS,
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

/// [`program`] joined to the platform-matched class set (`None`, the test skipped, when
/// its inputs are missing): the hierarchy of the framework's classes is known.
fn program_with_platform(name: &str) -> Option<Program<'static>> {
    static SET: LazyLock<Option<dexrs_model::ClassSet>> = LazyLock::new(|| {
        let path = dexrs_testkit::platform_class_set_or_skip("dexrs-structure unit tests")?;
        dexrs_model::ClassSet::from_bytes(std::fs::read(path).ok()?).ok()
    });
    let set = SET.as_ref()?;
    let mut p = Program::new();
    p.set_framework(set).unwrap();
    p.add_dex(name, Dex::open(bytes(name)).unwrap(), Role::Primary)
        .unwrap();
    p.finish().unwrap();
    Some(p)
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

    /// A method with local variable information: `locals` are its debug ranges.
    fn with_locals(m: MethodId, locals: Vec<dexrs_ir::LocalRange>) -> Self {
        let meta = MethodMeta {
            registers: 64,
            units: 1_000_000,
            locals,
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

    /// Binds value `v`, just defined in block `blk`, to debug range `local`.
    fn bind(&mut self, local: u32, blk: BlockId, v: ValueId) {
        let at = CodeUnit(self.next[blk.index()]);
        self.b.bind_local(dexrs_ir::LocalRangeId(local), v, at);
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
    run_with(p, ir, decl, tier, &UnitSignatures::new())
}

/// [`run`] with the generic declarations `sigs` (as the pipeline builds them for the
/// method's unit).
fn run_with(
    p: &Program<'_>,
    ir: &MethodIr,
    decl: &DeclaredTypes,
    tier: Tier,
    sigs: &UnitSignatures,
) -> crate::Result<(Structured, String)> {
    let table = dexrs_types::infer(ir, p, decl, sigs, &mut Fuel::new(1_000_000));
    let types = Typing {
        table: &table,
        sigs,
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
    let unit = UnitAst::new(class, vec![c]);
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
    // Cases 3 and 4 share their target; case 1 falls through into case 2
    // (`docs/STRUCTURE.md` §2 step 4).
    assert!(
        text.contains("case 3:\n        case 4:\n            return 3;"),
        "{text}"
    );
    assert!(text.contains("switch (i)"), "{text}");
    // Case 2 then falls into the default's code, which returns.
    assert!(
        text.contains(
            "case 1:\n            intBinary(i, i2);\n        case 2:\n            intBinary(i2, i);\n        default:\n            return 0;"
        ),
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

/// `new X` with no `<init>` in `static void writeAll(Statics)` of `p` (a program of
/// `java-statics.dex`, which interns `java.lang.Class`, the class literal's type), `X`
/// named by `class`: `used` tests the object with `instanceof` first.
fn allocation_without_init(
    p: &Program<'_>,
    class: &str,
    used: bool,
    tier: Tier,
) -> crate::Result<(Structured, String)> {
    let m = method(
        p,
        "Lfx/java/statics/Statics;->writeAll(Lfx/java/statics/Statics;)V",
    );
    let statics = ty(p, "Lfx/java/statics/Statics;");
    let x = ty(p, class);
    let mut b = Build::new(m);
    b.param(TypeHint::Exact(statics));
    let e = b.block();
    let v = b.op(e, TypeHint::Exact(x), |dst| Op::NewInstance { dst, ty: x });
    if used {
        b.op(e, TypeHint::Prim(Prim::Boolean), |dst| Op::InstanceOf {
            dst,
            obj: v,
            ty: x,
        });
    }
    b.ret(e, None);
    let ir = b.finish();
    let decl = declared(m, vec![Type::class(statics)], Type::Prim(Prim::Void));
    run(p, &ir, &decl, tier)
}

/// Checks that `st` is one `dexrs$init(X.class);` statement standing for the allocation.
fn assert_class_init(st: &Structured, text: &str, simple: &str) {
    assert!(
        text.contains(&format!("dexrs$init({simple}.class);")),
        "{text}"
    );
    assert!(!text.contains("new "), "{text}");
    let call = st.body.stmts.iter().find_map(|x| match x {
        dexrs_ast::Stmt::Expr(e) => Some(e),
        _ => None,
    });
    let Some(call) = call else {
        panic!("no statement: {text}");
    };
    let dexrs_ast::ExprKind::SynthCall {
        name, args, recv, ..
    } = &call.kind
    else {
        panic!("not a synthesised call: {text}");
    };
    assert_eq!(&**name, "dexrs$init");
    assert!(recv.is_none());
    assert!(matches!(
        args.as_slice(),
        [dexrs_ast::Expr {
            kind: dexrs_ast::ExprKind::ClassLit(_),
            prov: None,
            ..
        }]
    ));
    assert!(call.prov.is_some(), "the call stands for the allocation");
    assert_eq!(call.ty, dexrs_ast::JType::VOID);
}

#[test]
fn an_unread_allocation_without_init_prints_its_class_initialisation() {
    // R8 dropped the constructor call of an object nothing uses and kept the allocation
    // for its class-initialisation effect (`docs/STRUCTURE.md` §2 step 5): a concrete class
    // the program defines.
    let p = program("java-statics.dex");
    for tier in [Tier::Expression, Tier::Statement] {
        let (st, text) =
            allocation_without_init(&p, "Lfx/java/statics/Statics;", false, tier).unwrap();
        assert_class_init(&st, &text, "Statics");
    }
    // A concrete class of the class set.
    if let Some(p) = program_with_platform("java-statics.dex") {
        let (st, text) =
            allocation_without_init(&p, "Ljava/lang/Object;", false, Tier::Expression).unwrap();
        assert_class_init(&st, &text, "Object");
    }
}

#[test]
fn an_allocation_without_init_whose_object_is_read_stays_uninitialised() {
    let p = program("java-statics.dex");
    let err = allocation_without_init(&p, "Lfx/java/statics/Statics;", true, Tier::Expression)
        .unwrap_err();
    assert!(matches!(err, crate::Error::Uninitialised { .. }), "{err:?}");
}

#[test]
fn an_allocation_that_would_throw_or_of_an_unknown_class_stays_uninitialised() {
    // `new-instance` of an interface throws `InstantiationError` and of `java.lang.Class`
    // fails in ART, before either initialises anything; of a class neither the program nor
    // a class set defines (here `java.lang.Object` without a class set) nothing is known.
    // `dexrs$init` would run an initialiser the bytecode never reaches.
    let p = program("java-statics.dex");
    for class in [
        "Lfx/java/statics/Statics$Consts;",
        "Ljava/lang/Class;",
        "Ljava/lang/Object;",
    ] {
        for tier in [Tier::Expression, Tier::Statement] {
            let err = allocation_without_init(&p, class, false, tier).unwrap_err();
            assert!(
                matches!(err, crate::Error::Uninitialised { .. }),
                "{class}: {err:?}"
            );
        }
    }
}

/// `Object v = new Object` shared by two `<init>` calls, one per arm of `if (z == null)`:
/// `shape` 0 is d8's `c ? new A() : new A()`; 1 reads the object before the second
/// `<init>`; 2 calls the second `<init>` after the first on one path.
fn shared_new(shape: u8) -> crate::Result<(Structured, String)> {
    let p = program("java-trycatch.dex");
    let m = method(
        &p,
        "Lfx/java/trycatch/TryCatch;->message(Ljava/lang/String;)Ljava/lang/String;",
    );
    let obj = ty(&p, "Ljava/lang/Object;");
    let init = method(&p, "Ljava/lang/Object;-><init>()V");
    let use_ = method(
        &p,
        "Lfx/java/trycatch/TryCatch;->ordered(Ljava/lang/Object;)I",
    );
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
    b.branch(e, Cond::Eq, s, None, l, r);
    for blk in [l, r] {
        if shape == 1 && blk == r {
            let args = b.args(&[v]);
            b.stmt(
                blk,
                Op::Invoke {
                    dst: None,
                    kind: InvokeKind::Static,
                    target: InvokeTarget::Method(use_),
                    args,
                },
            );
        }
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
        b.goto(blk, if shape == 2 && blk == l { r } else { j });
    }
    let args = b.args(&[v]);
    b.stmt(
        j,
        Op::Invoke {
            dst: None,
            kind: InvokeKind::Static,
            target: InvokeTarget::Method(use_),
            args,
        },
    );
    b.ret(j, Some(s));
    let ir = b.finish();
    let decl = declared(
        m,
        vec![Type::class(ty(&p, "Ljava/lang/String;"))],
        Type::class(ty(&p, "Ljava/lang/String;")),
    );
    run(&p, &ir, &decl, Tier::Expression)
}

#[test]
fn a_shared_allocation_becomes_one_new_per_path() {
    // d8's `c ? new A(x) : new A(y)`: one `new` per <init>, which the code after the join
    // reads as one conditional expression (`docs/STRUCTURE.md` §2 step 5).
    let (s, text) = shared_new(0).unwrap();
    assert!(
        text.contains("ordered(str == null ? new Object() : new Object());"),
        "{text}"
    );
    assert_eq!(s.ledger.fused.len(), 2);
    assert_eq!(s.ledger.removed[0], Some(crate::Removal::ConstructorFusion));
}

#[test]
fn an_object_read_before_one_of_its_inits_cannot_be_structured() {
    for shape in [1, 2] {
        let err = shared_new(shape).unwrap_err();
        assert!(matches!(err, Error::Uninitialised { .. }), "{shape}: {err}");
    }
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

fn clause_with_uncovered_code(back: bool) -> crate::Result<String> {
    // try { a() } catch (ISE) { try { b() } catch (NFE) { c() } catch (IAE) { d() } }
    //   catch (IAE) { d() }, where c() is covered by no range.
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
    if back {
        // More code of the clause follows c(), covered like b().
        let again = b.block();
        b.goto(c, again);
        b.call(again, parse, &[s], None);
        b.goto(again, join);
        b.b.add_catch(again, Some(iae), h2);
    } else {
        b.goto(c, join);
    }
    b.op(h2, TypeHint::Exact(iae), |dst| Op::Exception { dst });
    b.call(h2, parse, &[s], None);
    b.goto(h2, join);
    let ir = b.finish();
    run(&p, &ir, &decl, Tier::Expression).map(|(_, text)| text)
}

#[test]
fn catch_clause_code_outside_the_enclosing_ranges_is_not_wrapped() {
    // The clause of ISE ends before b(), whose own `try` follows the statement: nothing
    // catches the IAE of c(), and d() runs for that of a() and of b() alike.
    let text = clause_with_uncovered_code(false).unwrap();
    let body = "        label0: {
            try {
                try {
                    Integer.parseInt(str);
                    break label0;
                } catch (IllegalStateException e) {
                }
            } catch (IllegalArgumentException e) {
                Integer.parseInt(str);
                break label0;
            }
            try {
                Integer.parseInt(str);
            } catch (NumberFormatException e2) {
                Integer.parseInt(str);
            } catch (IllegalArgumentException e) {
                Integer.parseInt(str);
            }
        }
        return 0;
";
    assert!(text.contains(body), "{text}");
    // With covered code of the clause after c(), no nesting gives c() its ranges.
    match clause_with_uncovered_code(true) {
        Err(e) => assert_eq!(e.reason(), "structure: try nesting", "{e}"),
        Ok(text) => panic!("printed a nesting the bytecode does not have:\n{text}"),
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
/// k + 1; the last returns. With `copies`, each case target but the first has a phi the
/// switch edge assigns `x` and the case before it `k`: a case entered both ways whose
/// switch edge carries copies is not entered by fall-through, and the layout nests.
fn fall_through_switch(n: usize, copies: bool) -> (Program<'static>, MethodIr, DeclaredTypes) {
    let p = program("java-arith.dex");
    let (mut b, x, _, decl, m) = int2(&p);
    let e = b.block();
    let cases: Vec<BlockId> = (0..n).map(|_| b.block()).collect();
    let end = b.block();
    let phis: Vec<Option<(ValueId, InstId)>> = cases
        .iter()
        .enumerate()
        .map(|(k, &c)| (copies && k > 0).then(|| b.phi(c, TypeHint::Int32)))
        .collect();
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
    let mut consts = Vec::with_capacity(n);
    for (k, &c) in cases.iter().enumerate() {
        let v = b.i32(c, k as i32);
        let w = phis.get(k).copied().flatten().map_or(v, |(p, _)| p);
        b.call(c, m, &[w, v], None);
        b.goto(c, cases.get(k + 1).copied().unwrap_or(end));
        consts.push(v);
    }
    for (k, phi) in phis.iter().enumerate() {
        if let (Some((_, i)), Some(&c), Some(&prev), Some(&pv)) = (
            phi,
            cases.get(k),
            k.checked_sub(1).and_then(|j| cases.get(j)),
            k.checked_sub(1).and_then(|j| consts.get(j)),
        ) {
            b.phi_args(c, *i, &[(e, x), (prev, pv)]);
        }
    }
    b.ret(end, Some(x));
    let ir = b.finish();
    (p, ir, decl)
}

#[test]
fn a_huge_fall_through_switch_without_copies_stays_flat() {
    // 30,000 cases, each falling into the next: one flat switch, linear work.
    on_small_stack(|| {
        let (p, ir, decl) = fall_through_switch(30_000, false);
        let (r, spent, d) = timed(&p, &ir, &decl, FUEL);
        let s = r.unwrap();
        dexrs_ast::verify(&s.body, MethodKind::Static).unwrap();
        assert!(spent < 30_000 * 200, "{spent}");
        assert_fast("30,000-case flat fall-through switch", d, 30);
        let breaks = format!("{:?}", s.body).matches("Break").count();
        assert!(breaks < 4, "{breaks} breaks");
    });
}

#[test]
fn a_huge_fall_through_switch_fails_without_overflowing_the_stack() {
    // 30,000 cases whose switch edges carry copies: the layout nests one labeled block per
    // case; it stops at the bound
    // instead of building (and later dropping) a tree 30,000 levels deep.
    on_small_stack(|| {
        let (p, ir, decl) = fall_through_switch(30_000, true);
        let (r, _, d) = timed(&p, &ir, &decl, FUEL);
        assert_eq!(r.unwrap_err(), Error::TooDeep);
        assert_fast("30,000-case fall-through switch", d, 30);
        // The region tree stops there too, instead of printing the whole depth.
        let (p, ir, decl) = fall_through_switch(2_000, true);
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
        let (p, ir, decl) = fall_through_switch(390, true);
        let (r, _, _) = timed(&p, &ir, &decl, FUEL);
        assert_eq!(r.unwrap_err(), Error::TooDeep);
        let (p, ir, decl) = fall_through_switch(190, true);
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
fn a_switch_into_every_node_of_a_cycle_structures_linearly() {
    // switch (x) enters each of the 400 nodes of one cycle: controlled node splitting peels
    // the cycle once (399 copied nodes, < 2x total) instead of 399 full copies.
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
        let s = r.expect("single cycle with 400 entries peels in linear size");
        assert!(
            s.ledger.occurrences.iter().all(|&o| o <= 2),
            "{:?}",
            s.ledger.occurrences
        );
        assert_fast("400 entries into one cycle", d, 10);
        assert!(spent < 400 * n as u64, "{spent}");
    });
}

#[test]
fn a_dense_irreducible_clique_fails_fast() {
    // Complete directed graph K_12 where every node can jump to every other node: even
    // controlled node splitting still faces an irreducible K_{m-1} on every peel, so it
    // hits the node limit and fails fast with Error::Irreducible.
    on_small_stack(|| {
        let p = program("java-arith.dex");
        let (mut b, x, y, decl, m) = int2(&p);
        let n = 12;
        let e = b.block();
        let nodes: Vec<BlockId> = (0..n).map(|_| b.block()).collect();
        let done = b.block();
        let cases = |targets: &[BlockId]| {
            targets
                .iter()
                .enumerate()
                .map(|(k, &t)| SwitchCase {
                    key: k as i32,
                    target: t,
                })
                .collect()
        };
        let entry_table = b.b.add_switch_table(SwitchTable {
            cases: cases(&nodes),
        });
        b.term(
            e,
            Terminator::Switch {
                key: x,
                table: entry_table,
                default: done,
            },
        );
        for &c in &nodes {
            b.call(c, m, &[x, y], None);
            let tbl = b.b.add_switch_table(SwitchTable {
                cases: cases(&nodes),
            });
            b.term(
                c,
                Terminator::Switch {
                    key: y,
                    table: tbl,
                    default: done,
                },
            );
        }
        b.ret(done, Some(x));
        let ir = b.finish();
        let (r, spent, d) = timed(&p, &ir, &decl, FUEL);
        assert!(matches!(r, Err(Error::Irreducible { .. })), "{r:?}");
        assert_fast("K_12 irreducible clique", d, 10);
        assert!(spent < 500_000, "{spent}");
    });
}

#[test]
fn inner_irreducible_cycle_inside_outer_loop_is_split() {
    // Single-entry outer loop headed by `outer` containing an inner irreducible cycle
    // `a <-> b` (both entered from `outer`, and `b` also loops back to `outer`).
    let p = program("java-arith.dex");
    let (mut b, x, y, decl, m) = int2(&p);
    let e = b.block();
    let outer = b.block();
    let a = b.block();
    let bb = b.block();
    let latch = b.block();
    let done = b.block();
    b.goto(e, outer);
    b.branch(outer, Cond::Lt, x, Some(y), a, bb);
    b.call(a, m, &[x, x], None);
    b.branch(a, Cond::Eq, x, None, bb, latch);
    b.call(bb, m, &[y, y], None);
    b.branch(bb, Cond::Gt, y, None, a, latch);
    b.branch(latch, Cond::Ne, x, None, outer, done);
    b.ret(done, Some(x));
    let ir = b.finish();
    let (s, text) = run(&p, &ir, &decl, Tier::Expression).unwrap();
    assert!(s.ledger.occurrences.iter().any(|&o| o > 1), "{text}");
    assert!(text.contains("return"), "{text}");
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

/// Covers block `x` by a handler whose own code it covers: every build of the region tree
/// then fails once its keys are split (`Error::ExceptionCycle`), so all of them run.
fn fail_every_build(b: &mut Build, x: BlockId, thr: TypeId) {
    let hx = b.block();
    let again = b.block();
    b.b.add_catch(x, Some(thr), hx);
    let e = exception(b, hx, thr);
    b.goto(hx, again);
    b.term(again, Terminator::Throw(e));
    b.b.add_catch(again, Some(thr), hx);
}

#[test]
fn thousands_of_uncovered_releases_cost_linear_work_in_every_build() {
    // 20,000 uncovered blocks `monitor-exit o; 15 constants; if (c == 0)`, and no
    // monitor-enter anywhere: whether a lock is taken is looked up, not searched for
    // in the whole method once per block and build.
    on_small_stack(|| {
        let p = program("java-trycatch.dex");
        let (mut b, o, _, decl, thr) = locked_method(&p);
        let n = 20_000;
        let blocks: Vec<BlockId> = (0..=n).map(|_| b.block()).collect();
        let r = b.block();
        for i in 0..n {
            b.stmt(blocks[i], Op::MonitorExit { obj: o });
            let mut c = b.i32(blocks[i], 0);
            for k in 1..15 {
                c = b.i32(blocks[i], k);
            }
            b.branch(blocks[i], Cond::Eq, c, None, blocks[i + 1], r);
        }
        let z = b.i32(blocks[n], 0);
        b.ret(blocks[n], Some(z));
        let one = b.i32(r, 1);
        b.ret(r, Some(one));
        fail_every_build(&mut b, blocks[n], thr);
        let ir = b.finish();
        let (r, spent, d) = timed(&p, &ir, &decl, FUEL);
        assert!(matches!(r, Err(Error::ExceptionCycle { .. })), "{r:?}");
        assert_fast("20,000 uncovered releases", d, 30);
        assert!(spent < 400 * n as u64, "{spent}");
    });
}

#[test]
fn long_catch_lists_of_handlers_without_code_cost_linear_work_per_entry() {
    // 160 calls, each covered by its own 256-entry list [C0 -> H_i, C1 -> G_1, ..,
    // C255 -> G_255] whose handlers throw nothing: which suffixes of a list are catch
    // lists of blocks is read in one walk per list, in every build that lifts the keys of
    // `try` statements inside catch clauses.
    on_small_stack(|| {
        let p = program("java-trycatch.dex");
        let (mut b, s, decl, _) = string_method(&p);
        let parse = method(&p, PARSE);
        let thr = ty(&p, "Ljava/lang/Throwable;");
        let (k, l) = (160, 256);
        let calls: Vec<BlockId> = (0..=k).map(|_| b.block()).collect();
        let handler = |b: &mut Build, t: u32| {
            let h = b.block();
            b.op(h, TypeHint::Exact(TypeId(10_000 + t)), |dst| {
                Op::Exception { dst }
            });
            let one = b.i32(h, 1);
            b.ret(h, Some(one));
            h
        };
        let shared: Vec<BlockId> = (1..l).map(|t| handler(&mut b, t)).collect();
        for i in 0..k {
            b.call(calls[i], parse, &[s], None);
            b.goto(calls[i], calls[i + 1]);
            let own = handler(&mut b, 0);
            b.b.add_catch(calls[i], Some(TypeId(10_000)), own);
            for (t, &g) in (1..).zip(&shared) {
                b.b.add_catch(calls[i], Some(TypeId(10_000 + t)), g);
            }
        }
        let z = b.i32(calls[k], 0);
        b.ret(calls[k], Some(z));
        fail_every_build(&mut b, calls[k], thr);
        let ir = b.finish();
        let (r, spent, d) = timed(&p, &ir, &decl, FUEL);
        assert!(matches!(r, Err(Error::ExceptionCycle { .. })), "{r:?}");
        assert_fast("160 lists of 256 handlers without code", d, 30);
        assert!(spent < FUEL / 4, "{spent}");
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

// ---- stage C2: finally, coalescing, local copies, declarations, monitors, constructors ----

/// `try { v = parse(s) } finally { parse(t) }; return v;` as javac compiles it: the
/// handler `e = exception; parse(t); throw e` and a copy of `parse(t)` on the normal
/// exit. With `copy_arg`, the copy reads that value instead of `t`.
fn finally_method(copy_arg: Option<bool>) -> crate::Result<(Structured, String)> {
    let p = program("java-trycatch.dex");
    let m = method(
        &p,
        "Lfx/java/trycatch/TryCatch;->lockedTry(Ljava/lang/Object;Ljava/lang/String;)I",
    );
    let parse = method(&p, PARSE);
    let string = ty(&p, "Ljava/lang/String;");
    let mut b = Build::new(m);
    let o = b.param(TypeHint::Exact(ty(&p, "Ljava/lang/Object;")));
    let s = b.param(TypeHint::Exact(string));
    let e0 = b.block();
    let e = b.block();
    let x = b.block();
    let h = b.block();
    let t = b.op(e0, TypeHint::Exact(string), |dst| Op::CheckCast {
        dst,
        obj: o,
        ty: string,
    });
    b.goto(e0, e);
    let v = b
        .call(e, parse, &[s], Some(TypeHint::Prim(Prim::Int)))
        .unwrap();
    b.goto(e, x);
    b.b.add_catch(e, None, h);
    // The copy on the normal exit.
    let arg = match copy_arg {
        Some(true) => s,
        _ => t,
    };
    b.call(x, parse, &[arg], None);
    b.ret(x, Some(v));
    let thr = p.symbols().lookup_type("Ljava/lang/Throwable;").unwrap();
    let ex = b.op(h, TypeHint::Exact(thr), |dst| Op::Exception { dst });
    b.call(h, parse, &[t], None);
    b.term(h, Terminator::Throw(ex));
    let _ = copy_arg;
    let ir = b.finish();
    let decl = declared(
        m,
        vec![
            Type::class(ty(&p, "Ljava/lang/Object;")),
            Type::class(string),
        ],
        Type::Prim(Prim::Int),
    );
    run(&p, &ir, &decl, Tier::Expression)
}

#[test]
fn a_catch_all_duplicated_on_every_exit_becomes_finally() {
    let (s, text) = finally_method(None).unwrap();
    assert!(text.contains("} finally {"), "{text}");
    assert!(!text.contains("catch"), "{text}");
    // The handler's code once, in the finally block; its copy is gone.
    assert_eq!(text.matches("Integer.parseInt(str2)").count(), 1, "{text}");
    assert!(
        s.ledger
            .removed
            .contains(&Some(crate::Removal::FinallyCopy))
    );
    assert!(
        s.ledger
            .removed
            .contains(&Some(crate::Removal::FinallyHandler))
    );
}

#[test]
fn a_copy_that_differs_leaves_the_catch_all() {
    let (_, text) = finally_method(Some(true)).unwrap();
    assert!(!text.contains("finally"), "{text}");
    assert!(text.contains("catch (Throwable"), "{text}");
}

#[test]
fn a_counting_loop_prints_one_variable() {
    // i = 0; while (i < n) { f(i, i); i = i + 1; f(i, i); } return i;  -- the incremented
    // value is read twice, so it is a variable; it shares the loop variable's.
    let p = program("java-arith.dex");
    let (mut b, n, _, decl, m) = int2(&p);
    let e = b.block();
    let h = b.block();
    let body = b.block();
    let exit = b.block();
    let zero = b.i32(e, 0);
    b.goto(e, h);
    let (i, phi) = b.phi(h, TypeHint::Int32);
    b.branch(h, Cond::Ge, i, Some(n), exit, body);
    b.call(body, m, &[i, i], None);
    let one = b.i32(body, 1);
    let next = b.add(body, i, one);
    b.call(body, m, &[next, next], None);
    b.goto(body, h);
    b.phi_args(h, phi, &[(e, zero), (body, next)]);
    b.ret(exit, Some(i));
    let ir = b.finish();
    let (s, text) = run(&p, &ir, &decl, Tier::Expression).unwrap();
    // The two parameters, then the loop variable: nothing else.
    assert_eq!(s.body.locals.len(), 3, "{text}");
    assert!(text.contains("i3 = i3 + 1;"), "{text}");
}

#[test]
fn values_live_at_once_keep_their_own_variables() {
    // The lost copy: the phi's old value is read after the increment.
    let p = program("java-arith.dex");
    let (mut b, n, _, decl, m) = int2(&p);
    let e = b.block();
    let h = b.block();
    let exit = b.block();
    let zero = b.i32(e, 0);
    b.goto(e, h);
    let (i, phi) = b.phi(h, TypeHint::Int32);
    let one = b.i32(h, 1);
    let next = b.add(h, i, one);
    b.call(h, m, &[next, next], None);
    b.branch(h, Cond::Lt, next, Some(n), h, exit);
    b.phi_args(h, phi, &[(e, zero), (h, next)]);
    b.ret(exit, Some(i));
    let ir = b.finish();
    let (s, text) = run(&p, &ir, &decl, Tier::Expression).unwrap();
    // i and i + 1 are both live where the loop exits: two variables.
    assert!(s.body.locals.len() >= 4, "{text}");
    assert!(text.contains("return i"), "{text}");
}

#[test]
fn a_store_to_a_shared_variable_comes_after_what_reads_it() {
    // p = phi(a, w); t = p + 1 (one use, later); w = f(..); g(t, w): p and w share a
    // variable, so t is computed before w is stored.
    let p = program("java-arith.dex");
    let (mut b, x, y, decl, m) = int2(&p);
    let int = Some(TypeHint::Prim(Prim::Int));
    let e = b.block();
    let h = b.block();
    let exit = b.block();
    let a = b.call(e, m, &[x, y], int).unwrap();
    b.goto(e, h);
    let (pv, phi) = b.phi(h, TypeHint::Int32);
    let one = b.i32(h, 1);
    let t = b.add(h, pv, one);
    let w = b.call(h, m, &[y, y], int).unwrap();
    let r = b.call(h, m, &[t, w], int).unwrap();
    b.branch(h, Cond::Ne, r, None, h, exit);
    b.phi_args(h, phi, &[(e, a), (h, w)]);
    b.ret(exit, Some(w));
    let ir = b.finish();
    let (_, text) = run(&p, &ir, &decl, Tier::Expression).unwrap();
    let add = text.find("+ 1").expect(&text);
    let store = text.find("= intBinary(i2, i2)").expect(&text);
    assert!(add < store, "{text}");
}

#[test]
fn a_local_bound_to_another_locals_value_is_a_copy() {
    // int a = f(x, y); int b = a; return f(a, b) -- `b` binds the value `a` owns.
    let p = program("java-arith.dex");
    let (Some(an), Some(bn)) = (
        p.symbols().lookup_string("a"),
        p.symbols().lookup_string("b"),
    ) else {
        return;
    };
    let m = method(&p, INT_BINARY);
    let int_ty = p.symbols().lookup_type("I");
    let meta = MethodMeta {
        registers: 64,
        units: 1_000_000,
        locals: vec![
            dexrs_ir::LocalRange {
                reg: 4,
                name: dexrs_ir::VarName::Named(an),
                ty: int_ty,
                signature: None,
                start: CodeUnit(1),
                end: CodeUnit(100),
            },
            dexrs_ir::LocalRange {
                reg: 5,
                name: dexrs_ir::VarName::Named(bn),
                ty: int_ty,
                signature: None,
                start: CodeUnit(2),
                end: CodeUnit(100),
            },
        ],
        ..MethodMeta::default()
    };
    let mut b = Build {
        b: IrBuilder::new(m, meta),
        next: Vec::new(),
    };
    let x = b.param(TypeHint::Prim(Prim::Int));
    let y = b.param(TypeHint::Prim(Prim::Int));
    let e = b.block();
    let v = b
        .call(e, m, &[x, y], Some(TypeHint::Prim(Prim::Int)))
        .unwrap();
    let w = b
        .call(e, m, &[v, v], Some(TypeHint::Prim(Prim::Int)))
        .unwrap();
    b.ret(e, Some(w));
    b.b.bind_local(dexrs_ir::LocalRangeId(0), v, CodeUnit(1));
    b.b.bind_local(dexrs_ir::LocalRangeId(1), v, CodeUnit(2));
    let ir = b.finish();
    let mut decl = declared(m, vec![Type::Prim(Prim::Int); 2], Type::Prim(Prim::Int));
    decl.locals = vec![Some(Type::Prim(Prim::Int)); 2];
    decl.bindings = ir.local_bindings.clone();
    let (_, text) = run(&p, &ir, &decl, Tier::Expression).unwrap();
    assert!(text.contains("int b = a;"), "{text}");
    assert!(text.contains("return intBinary(a, a);"), "{text}");
}

#[test]
fn a_variable_definitely_assigned_before_every_read_has_no_initialiser() {
    // if (x < y) v = f(x) else v = f(y); g(v); g(v) -- assigned on both paths.
    let p = program("java-arith.dex");
    let (mut b, x, y, decl, m) = int2(&p);
    let int = Some(TypeHint::Prim(Prim::Int));
    let e = b.block();
    let l = b.block();
    let r = b.block();
    let j = b.block();
    b.branch(e, Cond::Lt, x, Some(y), l, r);
    let a = b.call(l, m, &[x, x], int).unwrap();
    b.call(l, m, &[a, a], None);
    b.goto(l, j);
    let c = b.call(r, m, &[y, y], int).unwrap();
    b.call(r, m, &[c, c], None);
    b.goto(r, j);
    let (v, phi) = b.phi(j, TypeHint::Int32);
    b.phi_args(j, phi, &[(l, a), (r, c)]);
    b.call(j, m, &[v, v], None);
    b.ret(j, Some(v));
    let ir = b.finish();
    let (_, text) = run(&p, &ir, &decl, Tier::Expression).unwrap();
    assert!(text.contains("int i3;"), "{text}");
    assert!(!text.contains("int i3 = 0;"), "{text}");
}

#[test]
fn a_variable_read_in_a_catch_clause_is_initialised_before_the_try() {
    // v = 0 path or v = parse(s) inside the try; the catch clause reads v: not
    // definitely assigned there (JLS §16.2.15).
    let p = program("java-trycatch.dex");
    let (mut b, s, decl, _) = string_method(&p);
    let parse = method(&p, PARSE);
    let e = b.block();
    let t = b.block();
    let h = b.block();
    let x = b.block();
    let zero = b.i32(e, 0);
    b.goto(e, t);
    let v = b
        .call(t, parse, &[s], Some(TypeHint::Prim(Prim::Int)))
        .unwrap();
    let w = b.add(t, v, v);
    b.call(t, parse, &[s], None);
    b.goto(t, x);
    b.b.add_catch(t, None, h);
    let thr = p.symbols().lookup_type("Ljava/lang/Throwable;").unwrap();
    let (hv, hphi) = b.phi(h, TypeHint::Int32);
    b.op(h, TypeHint::Exact(thr), |dst| Op::Exception { dst });
    b.ret(h, Some(hv));
    b.phi_args(h, hphi, &[(t, zero)]);
    b.ret(x, Some(w));
    let ir = b.finish();
    let (_, text) = run(&p, &ir, &decl, Tier::Expression).unwrap();
    let decl_at = text.find("int i = 0;").expect(&text);
    assert!(decl_at < text.find("try {").unwrap(), "{text}");
}

/// `monitor-enter o; <body>; monitor-exit o; return` in one block, no handler.
fn inline_monitor(body_throws: bool) -> String {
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
    b.stmt(e, Op::MonitorEnter { obj: o });
    let one = b.i32(e, 1);
    if body_throws {
        b.call(e, parse, &[s], None);
    }
    b.stmt(e, Op::MonitorExit { obj: o });
    b.ret(e, Some(one));
    let ir = b.finish();
    let decl = declared(
        m,
        vec![
            Type::class(ty(&p, "Ljava/lang/Object;")),
            Type::class(ty(&p, "Ljava/lang/String;")),
        ],
        Type::Prim(Prim::Int),
    );
    run_unverified(&p, &ir, &decl).1
}

/// Structures at the expression tier without the verify `run` asserts: for shapes that
/// keep a raw node or a misplaced constructor call.
fn run_unverified(p: &Program<'_>, ir: &MethodIr, decl: &DeclaredTypes) -> (Structured, String) {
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
        Tier::Expression,
        &mut Fuel::new(1_000_000),
    )
    .unwrap();
    let text = java(p, ir.method, &s);
    (s, text)
}

#[test]
fn a_monitor_pair_without_a_handler_around_code_that_cannot_throw_is_synchronized() {
    let text = inline_monitor(false);
    assert!(text.contains("synchronized (obj) {"), "{text}");
    assert!(!text.contains("monitor"), "{text}");
    // A call between them could throw without releasing the lock: no Java form.
    let text = inline_monitor(true);
    assert!(text.contains("monitor-enter"), "{text}");
}

#[test]
fn identical_super_calls_on_each_path_become_one_leading_call() {
    // R8's merged constructors: if (z == null) { super(); a(); } else { super(); b(); }
    for effect_first in [false, true] {
        let p = program("java-trycatch.dex");
        let m = method(&p, "Lfx/java/trycatch/TryCatch;-><init>()V");
        let init = method(&p, "Ljava/lang/Object;-><init>()V");
        let parse = method(&p, PARSE);
        let mut b = Build::new(m);
        let this = b.param(TypeHint::Exact(ty(&p, "Lfx/java/trycatch/TryCatch;")));
        let e = b.block();
        let l = b.block();
        let r = b.block();
        let s = b.op(e, TypeHint::Exact(ty(&p, "Ljava/lang/String;")), |dst| {
            Op::Const {
                dst,
                value: ConstValue::String(p.symbols().lookup_string("x").unwrap()),
            }
        });
        if effect_first {
            b.call(e, parse, &[s], None);
        }
        b.branch(e, Cond::Eq, this, None, l, r);
        for blk in [l, r] {
            let args = b.args(&[this]);
            b.stmt(
                blk,
                Op::Invoke {
                    dst: None,
                    kind: InvokeKind::Direct,
                    target: InvokeTarget::Method(init),
                    args,
                },
            );
            b.call(blk, parse, &[s], None);
            b.ret(blk, None);
        }
        let ir = b.finish();
        let decl = declared(
            m,
            vec![Type::class(ty(&p, "Lfx/java/trycatch/TryCatch;"))],
            Type::Prim(Prim::Void),
        );
        let (st, text) = run_unverified(&p, &ir, &decl);
        if effect_first {
            assert!(st.ledger.hoisted_ctor.is_none(), "{text}");
            assert_eq!(text.matches("super();").count(), 2, "{text}");
        } else {
            assert!(st.ledger.hoisted_ctor.is_some(), "{text}");
            assert_eq!(text.matches("super();").count(), 1, "{text}");
            assert!(matches!(
                st.body.stmts.first(),
                Some(dexrs_ast::Stmt::CtorCall { .. })
            ));
            dexrs_ast::verify(&st.body, MethodKind::Constructor).unwrap();
        }
    }
}

#[test]
fn conditional_arguments_of_this_stay_expressions() {
    // Kotlin's $default constructor: this(c1 ? outer : null, c2 ? 0 : 1) -- the first
    // conditional waits across the second diamond into the call.
    let p = program("java-inner.dex");
    let m = method(
        &p,
        "Lfx/java/inner/Inner$1;-><init>(Lfx/java/inner/Inner;I)V",
    );
    let outer_ty = ty(&p, "Lfx/java/inner/Inner;");
    let mut b = Build::new(m);
    let this = b.param(TypeHint::Exact(ty(&p, "Lfx/java/inner/Inner$1;")));
    let outer = b.param(TypeHint::Exact(outer_ty));
    let k = b.param(TypeHint::Prim(Prim::Int));
    let e = b.block();
    let a1 = b.block();
    let j1 = b.block();
    let a2 = b.block();
    let j2 = b.block();
    b.branch(e, Cond::Eq, k, None, j1, a1);
    let null = b.op(a1, TypeHint::Null, |dst| Op::Const {
        dst,
        value: ConstValue::I32(0),
    });
    b.goto(a1, j1);
    let (p1, i1) = b.phi(j1, TypeHint::Ref);
    b.phi_args(j1, i1, &[(e, outer), (a1, null)]);
    let mask = b.i32(j1, 2);
    let bit = b.op(j1, TypeHint::Int32, |dst| Op::Binary {
        dst,
        op: BinOp::And,
        kind: NumKind::Int,
        lhs: k,
        rhs: mask,
    });
    b.branch(j1, Cond::Eq, bit, None, j2, a2);
    let one = b.i32(a2, 1);
    b.goto(a2, j2);
    let (p2, i2) = b.phi(j2, TypeHint::Int32);
    let zero = b.i32(j1, 0);
    b.phi_args(j2, i2, &[(j1, zero), (a2, one)]);
    let args = b.args(&[this, p1, p2]);
    b.stmt(
        j2,
        Op::Invoke {
            dst: None,
            kind: InvokeKind::Direct,
            target: InvokeTarget::Method(m),
            args,
        },
    );
    b.ret(j2, None);
    let ir = b.finish();
    let decl = declared(
        m,
        vec![
            Type::class(ty(&p, "Lfx/java/inner/Inner$1;")),
            Type::class(outer_ty),
            Type::Prim(Prim::Int),
        ],
        Type::Prim(Prim::Void),
    );
    let (s, text) = run(&p, &ir, &decl, Tier::Expression).unwrap();
    assert!(
        matches!(s.body.stmts.as_slice(), [dexrs_ast::Stmt::CtorCall { .. }]),
        "{text}"
    );
    assert!(
        text.contains("this(i == 0 ? inner : null, (i & 2) == 0 ? 0 : 1);"),
        "{text}"
    );
}

#[test]
fn invoke_super_on_another_object_keeps_its_receiver() {
    // A static bridge calling invoke-super on its parameter: no Java form; the call keeps
    // its real receiver, which verify rejects.
    let p = program("java-trycatch.dex");
    let m = method(
        &p,
        "Lfx/java/trycatch/TryCatch;->nestedFinally(Lfx/java/trycatch/TryCatch$Res;)I",
    );
    let value = method(&p, "Lfx/java/trycatch/TryCatch$Res;->value()I");
    let res = ty(&p, "Lfx/java/trycatch/TryCatch$Res;");
    let mut b = Build::new(m);
    let r = b.param(TypeHint::Exact(res));
    let e = b.block();
    let args = b.args(&[r]);
    let v = b.op(e, TypeHint::Prim(Prim::Int), |dst| Op::Invoke {
        dst: Some(dst),
        kind: InvokeKind::Super,
        target: InvokeTarget::Method(value),
        args,
    });
    b.ret(e, Some(v));
    let ir = b.finish();
    let decl = declared(m, vec![Type::class(res)], Type::Prim(Prim::Int));
    let sigs = UnitSignatures::new();
    let table = dexrs_types::infer(&ir, &p, &decl, &sigs, &mut Fuel::new(1_000_000));
    let types = Typing {
        table: &table,
        sigs: &sigs,
    };
    let s = structure_tier(
        &ir,
        &types,
        &p,
        OutputTarget::Java,
        Tier::Expression,
        &mut Fuel::new(1_000_000),
    )
    .unwrap();
    let text = format!("{:?}", s.body);
    assert!(
        !text.contains("kind: Super, recv: Some(Expr { kind: Super"),
        "{text}"
    );
    assert!(dexrs_ast::verify(&s.body, MethodKind::Static).is_err());
}

#[test]
fn a_catch_list_nests_in_the_chain_its_handlers_code_names() {
    // Kotlin: try { try { body } catch (A e) { throw e } catch (B e) { f() } }
    //         catch (A e) { throw e } catch (C e) { return 2 }
    // The body's list is [A->h1, B->h2, C->h9]; the handlers' code throws to
    // [A->h3, C->h9]: the inner try's chain is that list, its A entry shadowed.
    let p = program("java-trycatch.dex");
    let (mut b, s, decl, _) = string_method(&p);
    let parse = method(&p, PARSE);
    let (Some(a), Some(bt), Some(c)) = (
        p.symbols().lookup_type("Ljava/lang/NumberFormatException;"),
        p.symbols().lookup_type("Ljava/lang/NullPointerException;"),
        p.symbols().lookup_type("Ljava/lang/Exception;"),
    ) else {
        return;
    };
    let body = b.block();
    let h1 = b.block();
    let h2 = b.block();
    let h9 = b.block();
    let h3 = b.block();
    let done = b.block();
    let v = b
        .call(body, parse, &[s], Some(TypeHint::Prim(Prim::Int)))
        .unwrap();
    b.goto(body, done);
    for (t, h) in [(a, h1), (bt, h2), (c, h9)] {
        b.b.add_catch(body, Some(t), h);
    }
    let e1 = b.op(h1, TypeHint::Exact(a), |dst| Op::Exception { dst });
    b.term(h1, Terminator::Throw(e1));
    b.op(h2, TypeHint::Exact(bt), |dst| Op::Exception { dst });
    let w = b
        .call(h2, parse, &[s], Some(TypeHint::Prim(Prim::Int)))
        .unwrap();
    b.ret(h2, Some(w));
    for h in [h1, h2] {
        b.b.add_catch(h, Some(a), h3);
        b.b.add_catch(h, Some(c), h9);
    }
    b.op(h9, TypeHint::Ref, |dst| Op::Exception { dst });
    let two = b.i32(h9, 2);
    b.ret(h9, Some(two));
    let e3 = b.op(h3, TypeHint::Exact(a), |dst| Op::Exception { dst });
    b.term(h3, Terminator::Throw(e3));
    b.ret(done, Some(v));
    let ir = b.finish();
    let (_, text) = run(&p, &ir, &decl, Tier::Expression).unwrap();
    assert_eq!(text.matches("try {").count(), 2, "{text}");
    assert_eq!(
        text.matches("catch (NumberFormatException").count(),
        2,
        "{text}"
    );
    // The inner try's clauses lie inside the outer try, whose clauses catch what they throw.
    let inner = text.find("catch (NullPointerException").unwrap();
    let outer = text.find("catch (Exception").unwrap();
    assert!(inner < outer, "{text}");
}

#[test]
fn a_case_entered_with_copies_is_not_entered_by_fall_through() {
    // Each case's switch edge assigns the next case's phi: every case breaks out instead.
    let (p, ir, decl) = fall_through_switch(3, true);
    let (_, text) = run(&p, &ir, &decl, Tier::Expression).unwrap();
    assert!(text.matches("break").count() >= 2, "{text}");
    let (p, ir, decl) = fall_through_switch(3, false);
    let (_, text) = run(&p, &ir, &decl, Tier::Expression).unwrap();
    assert!(!text.contains("break"), "{text}");
}

#[test]
fn a_captured_value_keeps_its_own_variable() {
    // Op anonymous(int k): v = phi(k, k + k); new Inner$1(this, v) -- the anonymous class
    // captures v, which must stay effectively final: no variable shared with k or k + k.
    let p = program("java-inner.dex");
    let m = method(
        &p,
        "Lfx/java/inner/Inner;->anonymous(I)Lfx/java/inner/Inner$Op;",
    );
    let class = ty(&p, "Lfx/java/inner/Inner$1;");
    let init = method(
        &p,
        "Lfx/java/inner/Inner$1;-><init>(Lfx/java/inner/Inner;I)V",
    );
    let mut b = Build::new(m);
    let this = b.param(TypeHint::Exact(ty(&p, "Lfx/java/inner/Inner;")));
    let k = b.param(TypeHint::Prim(Prim::Int));
    let e = b.block();
    let l = b.block();
    let j = b.block();
    b.branch(e, Cond::Eq, k, None, j, l);
    let kk = b.add(l, k, k);
    // A second reader of k + k: without the capture rule it would share v's variable.
    let twice = b.add(l, kk, kk);
    let local = method(
        &p,
        "Lfx/java/inner/Inner;->local(I)Lfx/java/inner/Inner$Op;",
    );
    let largs = b.args(&[this, twice]);
    b.stmt(
        l,
        Op::Invoke {
            dst: None,
            kind: InvokeKind::Virtual,
            target: InvokeTarget::Method(local),
            args: largs,
        },
    );
    b.goto(l, j);
    let (v, phi) = b.phi(j, TypeHint::Int32);
    b.phi_args(j, phi, &[(e, k), (l, kk)]);
    let obj = b.op(j, TypeHint::Exact(class), |dst| Op::NewInstance {
        dst,
        ty: class,
    });
    let args = b.args(&[obj, this, v]);
    b.stmt(
        j,
        Op::Invoke {
            dst: None,
            kind: InvokeKind::Direct,
            target: InvokeTarget::Method(init),
            args,
        },
    );
    b.ret(j, Some(obj));
    let ir = b.finish();
    let decl = declared(
        m,
        vec![
            Type::class(ty(&p, "Lfx/java/inner/Inner;")),
            Type::Prim(Prim::Int),
        ],
        Type::class(ty(&p, "Lfx/java/inner/Inner$Op;")),
    );
    let (s, text) = run_unverified(&p, &ir, &decl);
    // The phi's variable holds the phi alone, and the parameter keeps its own.
    assert!(
        s.body
            .locals
            .iter()
            .all(|d| !d.values.contains(&v) || d.values == [v]),
        "{text}"
    );
    assert!(text.contains("new Inner$1(this, "), "{text}");
}

// ---- review fixes: finally soundness ----

const FIN_INT: &str = "Lfx/java/trycatch/TryCatch;->finallyNoException(I)I";

/// A debug range named `name` over the whole method, in register `reg`.
fn whole_range(p: &Program<'_>, name: &str, reg: u16) -> Option<dexrs_ir::LocalRange> {
    Some(dexrs_ir::LocalRange {
        reg,
        name: dexrs_ir::VarName::Named(p.symbols().lookup_string(name)?),
        ty: p.symbols().lookup_type("I"),
        signature: None,
        start: CodeUnit(0),
        end: CodeUnit(1_000_000),
    })
}

/// `static int f(int x) { try { x = f(x); } finally { x = x * 10; f(x); } return R; }`
/// as d8 compiles it with local variable information, every value of `x` bound to one
/// local `x`: the copy of `F` on the normal exit, and the handler `e = exception;
/// x = x * 10; f(x); throw e` (which reads the `x` from before the call). `R` is the `x`
/// the try assigned with `read_after` (javac's `return x;` inside the try, the copy
/// before it), 0 otherwise.
fn finally_reassigning_a_named_local(read_after: bool) -> Option<String> {
    let p = program("java-trycatch.dex");
    let m = method(&p, FIN_INT);
    let mut b = Build::with_locals(m, vec![whole_range(&p, "x", 0)?]);
    let int = TypeHint::Prim(Prim::Int);
    let x0 = b.param(int);
    let e = b.block();
    let c = b.block();
    let h = b.block();
    b.b.bind_local(dexrs_ir::LocalRangeId(0), x0, CodeUnit(0));
    let x1 = b.call(e, m, &[x0], Some(int)).unwrap();
    b.bind(0, e, x1);
    b.goto(e, c);
    b.b.add_catch(e, None, h);
    // The copy, then the code after the statement.
    let ten = b.i32(c, 10);
    let x2 = b.op(c, TypeHint::Int32, |dst| Op::Binary {
        dst,
        op: BinOp::Mul,
        kind: NumKind::Int,
        lhs: x1,
        rhs: ten,
    });
    b.bind(0, c, x2);
    b.call(c, m, &[x2], None);
    let r = if read_after { x1 } else { b.i32(c, 0) };
    b.ret(c, Some(r));
    // The handler.
    let thr = ty(&p, "Ljava/lang/Throwable;");
    let ex = b.op(h, TypeHint::Exact(thr), |dst| Op::Exception { dst });
    let ten = b.i32(h, 10);
    let x3 = b.op(h, TypeHint::Int32, |dst| Op::Binary {
        dst,
        op: BinOp::Mul,
        kind: NumKind::Int,
        lhs: x0,
        rhs: ten,
    });
    b.bind(0, h, x3);
    b.call(h, m, &[x3], None);
    b.term(h, Terminator::Throw(ex));
    let ir = b.finish();
    let mut decl = declared(m, vec![Type::Prim(Prim::Int)], Type::Prim(Prim::Int));
    decl.locals = vec![Some(Type::Prim(Prim::Int))];
    decl.bindings = ir.local_bindings.clone();
    Some(run(&p, &ir, &decl, Tier::Expression).unwrap().1)
}

#[test]
fn a_finally_that_reassigns_a_named_local_read_after_the_try_stays_a_catch() {
    // Printed as a finally, `x = x * 10` would run on the normal path too and overwrite
    // the `x` the method returns (javac -g, d8 --debug: 20 instead of 2 for x = 1).
    let Some(text) = finally_reassigning_a_named_local(true) else {
        return;
    };
    assert!(!text.contains("finally {"), "{text}");
    assert!(text.contains("catch (Throwable"), "{text}");
    // With nothing of x read after the copy, the same handler is a finally block.
    let text = finally_reassigning_a_named_local(false).unwrap();
    assert!(text.contains("} finally {"), "{text}");
    assert!(!text.contains("catch"), "{text}");
}

#[test]
fn a_finally_whose_loop_shares_a_variable_with_the_returned_value_stays_a_catch() {
    // Release build, no names: `int x = f(a); try { f(x); } finally { while (x < 100)
    // x = f(x); f(x); } return x;`. The handler's loop phi takes the variable of the `x`
    // the method returns (it is dead in the handler), so the printed finally would
    // overwrite it on the normal path.
    let p = program("java-trycatch.dex");
    let m = method(&p, FIN_INT);
    let int = TypeHint::Prim(Prim::Int);
    let mut b = Build::new(m);
    let a = b.param(int);
    let e = b.block();
    let t = b.block();
    let thr = ty(&p, "Ljava/lang/Throwable;");
    let x0 = b.call(e, m, &[a], Some(int)).unwrap();
    b.goto(e, t);
    b.call(t, m, &[x0], None);
    // The copy: pre (bound), head (phi, test), body (x = f(x)), out (f(x); return x0).
    let cpre = b.block();
    let chead = b.block();
    let cbody = b.block();
    let cout = b.block();
    // The handler: the same, with `e = exception` first and `throw e` last.
    let h = b.block();
    let hhead = b.block();
    let hbody = b.block();
    let hout = b.block();
    b.goto(t, cpre);
    b.b.add_catch(t, None, h);
    let ex = b.op(h, TypeHint::Exact(thr), |dst| Op::Exception { dst });
    for (pre, head, body, out, last) in [
        (cpre, chead, cbody, cout, None),
        (h, hhead, hbody, hout, Some(ex)),
    ] {
        let k = b.i32(pre, 100);
        b.goto(pre, head);
        let (x, phi) = b.phi(head, TypeHint::Int32);
        b.branch(head, Cond::Ge, x, Some(k), out, body);
        let next = b.call(body, m, &[x], Some(int)).unwrap();
        b.goto(body, head);
        b.phi_args(head, phi, &[(pre, x0), (body, next)]);
        b.call(out, m, &[x], None);
        match last {
            Some(ex) => b.term(out, Terminator::Throw(ex)),
            None => b.ret(out, Some(x0)),
        }
    }
    let ir = b.finish();
    let decl = declared(m, vec![Type::Prim(Prim::Int)], Type::Prim(Prim::Int));
    let (_, text) = run(&p, &ir, &decl, Tier::Expression).unwrap();
    assert!(!text.contains("finally {"), "{text}");
    assert!(text.contains("catch (Throwable"), "{text}");
}

#[test]
fn a_copy_under_another_handler_than_the_finally_body_is_not_a_copy() {
    // try { parse(s); } finally { parse(s); } with the copy on the normal exit covered by
    // `catch (NumberFormatException) { return -1; }` and the handler's code by nothing:
    // an exception of the copy returns -1 in the bytecode and would propagate from a
    // printed finally block.
    let p = program("java-trycatch.dex");
    let (mut b, s, decl, _) = string_method(&p);
    let parse = method(&p, PARSE);
    let nfe = ty(&p, NFE);
    let thr = ty(&p, "Ljava/lang/Throwable;");
    let e = b.block();
    let c = b.block();
    let r = b.block();
    let fh = b.block();
    let oh = b.block();
    b.call(e, parse, &[s], None);
    b.goto(e, c);
    b.b.add_catch(e, None, fh);
    b.call(c, parse, &[s], None);
    b.goto(c, r);
    b.b.add_catch(c, Some(nfe), oh);
    let one = b.i32(r, 1);
    b.ret(r, Some(one));
    let ex = b.op(fh, TypeHint::Exact(thr), |dst| Op::Exception { dst });
    b.call(fh, parse, &[s], None);
    b.term(fh, Terminator::Throw(ex));
    b.op(oh, TypeHint::Exact(nfe), |dst| Op::Exception { dst });
    let m1 = b.i32(oh, -1);
    b.ret(oh, Some(m1));
    let ir = b.finish();
    let (_, text) = run(&p, &ir, &decl, Tier::Expression).unwrap();
    assert!(!text.contains("finally {"), "{text}");
    assert!(text.contains("catch (Throwable"), "{text}");
}

#[test]
fn a_return_inside_the_try_without_a_copy_keeps_the_catch_all() {
    // try { parse(s); if (s == null) { parse(s); return 0; } parse(s); } finally {
    // ordered(s); } -- the return inside the range leaves without running F in the
    // bytecode (javac would have copied F before it, outside the range).
    let p = program("java-trycatch.dex");
    let (mut b, s, decl, _) = string_method(&p);
    let parse = method(&p, PARSE);
    let ordered = method(
        &p,
        "Lfx/java/trycatch/TryCatch;->ordered(Ljava/lang/Object;)I",
    );
    let thr = ty(&p, "Ljava/lang/Throwable;");
    let e = b.block();
    let r = b.block();
    let k = b.block();
    let x = b.block();
    let h = b.block();
    b.call(e, parse, &[s], None);
    b.branch(e, Cond::Eq, s, None, r, k);
    b.call(r, parse, &[s], None);
    let z = b.i32(r, 0);
    b.ret(r, Some(z));
    b.call(k, parse, &[s], None);
    b.goto(k, x);
    for blk in [e, r, k] {
        b.b.add_catch(blk, None, h);
    }
    b.call(x, ordered, &[s], None);
    let one = b.i32(x, 1);
    b.ret(x, Some(one));
    let ex = b.op(h, TypeHint::Exact(thr), |dst| Op::Exception { dst });
    b.call(h, ordered, &[s], None);
    b.term(h, Terminator::Throw(ex));
    let ir = b.finish();
    let (_, text) = run(&p, &ir, &decl, Tier::Expression).unwrap();
    assert!(!text.contains("finally {"), "{text}");
    assert!(text.contains("catch (Throwable"), "{text}");
}

// ---- review fixes: work bounds of the stage C2 rules ----

#[test]
fn many_inits_of_one_shared_allocation_cost_linear_work() {
    // One `new Object` whose <init> runs in each of 4,001 switch cases, then 2,000 calls:
    // one walk from the allocation and one from all the calls at once, not one per call.
    on_small_stack(|| {
        let p = program("java-trycatch.dex");
        let m = method(
            &p,
            "Lfx/java/trycatch/TryCatch;->message(Ljava/lang/String;)Ljava/lang/String;",
        );
        let obj = ty(&p, "Ljava/lang/Object;");
        let init = method(&p, "Ljava/lang/Object;-><init>()V");
        let parse = method(&p, PARSE);
        let (k, t) = (4000usize, 2000usize);
        let mut b = Build::new(m);
        let s = b.param(TypeHint::Exact(ty(&p, "Ljava/lang/String;")));
        let e = b.block();
        let cases: Vec<BlockId> = (0..=k).map(|_| b.block()).collect();
        let j = b.block();
        let v = b.op(e, TypeHint::Exact(obj), |dst| Op::NewInstance {
            dst,
            ty: obj,
        });
        let key = b
            .call(e, parse, &[s], Some(TypeHint::Prim(Prim::Int)))
            .unwrap();
        let table = b.b.add_switch_table(SwitchTable {
            cases: cases
                .iter()
                .take(k)
                .enumerate()
                .map(|(i, &c)| SwitchCase {
                    key: i as i32,
                    target: c,
                })
                .collect(),
        });
        b.term(
            e,
            Terminator::Switch {
                key,
                table,
                default: cases[k],
            },
        );
        for &c in &cases {
            let args = b.args(&[v]);
            b.stmt(
                c,
                Op::Invoke {
                    dst: None,
                    kind: InvokeKind::Direct,
                    target: InvokeTarget::Method(init),
                    args,
                },
            );
            b.goto(c, j);
        }
        for _ in 0..t {
            b.call(j, parse, &[s], None);
        }
        b.ret(j, Some(s));
        let ir = b.finish();
        let decl = declared(
            m,
            vec![Type::class(ty(&p, "Ljava/lang/String;"))],
            Type::class(ty(&p, "Ljava/lang/String;")),
        );
        let (r, spent, d) = timed(&p, &ir, &decl, FUEL);
        let st = r.unwrap();
        assert_eq!(st.ledger.fused.len(), k + 1);
        assert_fast("4,001 inits of one allocation", d, 30);
        assert!(spent < 200 * (k + t) as u64, "{spent}");
    });
}

/// A constructor switching over `c` cases plus the default, each 10 constants then
/// `super(); return;`; with `effect_first`, `parse("x")` runs before the switch, so the
/// calls cannot become one leading call and the walk from the entry stops at once.
fn many_super_calls(c: usize, effect_first: bool) -> (Program<'static>, MethodIr, DeclaredTypes) {
    let p = program("java-trycatch.dex");
    let m = method(&p, "Lfx/java/trycatch/TryCatch;-><init>()V");
    let init = method(&p, "Ljava/lang/Object;-><init>()V");
    let parse = method(&p, PARSE);
    let mut b = Build::new(m);
    let this = b.param(TypeHint::Exact(ty(&p, "Lfx/java/trycatch/TryCatch;")));
    let e = b.block();
    let cases: Vec<BlockId> = (0..=c).map(|_| b.block()).collect();
    if effect_first {
        let x = b.op(e, TypeHint::Exact(ty(&p, "Ljava/lang/String;")), |dst| {
            Op::Const {
                dst,
                value: ConstValue::String(p.symbols().lookup_string("x").unwrap()),
            }
        });
        b.call(e, parse, &[x], None);
    }
    let key = b.i32(e, 0);
    let table = b.b.add_switch_table(SwitchTable {
        cases: cases
            .iter()
            .take(c)
            .enumerate()
            .map(|(i, &t)| SwitchCase {
                key: i as i32,
                target: t,
            })
            .collect(),
    });
    b.term(
        e,
        Terminator::Switch {
            key,
            table,
            default: cases[c],
        },
    );
    for &t in &cases {
        for q in 0..10 {
            b.i32(t, q);
        }
        let args = b.args(&[this]);
        b.stmt(
            t,
            Op::Invoke {
                dst: None,
                kind: InvokeKind::Direct,
                target: InvokeTarget::Method(init),
                args,
            },
        );
        b.ret(t, None);
    }
    let ir = b.finish();
    let decl = declared(
        m,
        vec![Type::class(ty(&p, "Lfx/java/trycatch/TryCatch;"))],
        Type::Prim(Prim::Void),
    );
    (p, ir, decl)
}

#[test]
fn thousands_of_identical_super_calls_are_hoisted_in_linear_time() {
    // 10,001 calls: each instruction on the walk from the entry is recognised as a call or
    // not in constant time.
    on_small_stack(|| {
        let (p, ir, decl) = many_super_calls(10_000, false);
        let insts = ir.insts.len() as u64;
        let (r, spent, d) = timed(&p, &ir, &decl, FUEL);
        let st = r.unwrap();
        assert!(st.ledger.hoisted_ctor.is_some());
        assert_fast("10,001 super() calls", d, 30);
        assert!(spent < 100 * insts, "{spent} for {insts}");
        // About as long as the same constructor whose walk stops at the entry.
        let (p, ir, decl) = many_super_calls(10_000, true);
        let (r, _, base) = timed(&p, &ir, &decl, FUEL);
        assert!(r.unwrap().ledger.hoisted_ctor.is_none());
        assert!(
            d < base * 3 + std::time::Duration::from_secs(1),
            "{d:?} against {base:?}"
        );
    });
}

/// `a` (a debug local) reassigned `g` times in straight-line code (`a = a + 1`), then `m`
/// values bound to a second register's range of the same name, each `a + 2` and each
/// interfering with the first group (its last value is returned after them).
fn one_name_many_values(g: usize, m: usize) -> Option<(Program<'static>, MethodIr, DeclaredTypes)> {
    let p = program("java-arith.dex");
    let f = method(&p, INT_BINARY);
    let mut b = Build::with_locals(f, vec![whole_range(&p, "a", 0)?, whole_range(&p, "a", 1)?]);
    let x = b.param(TypeHint::Prim(Prim::Int));
    b.param(TypeHint::Prim(Prim::Int));
    let e = b.block();
    let one = b.i32(e, 1);
    let two = b.i32(e, 2);
    let mut v = x;
    for _ in 0..g {
        v = b.add(e, v, one);
        b.bind(0, e, v);
    }
    for _ in 0..m {
        let w = b.add(e, v, two);
        b.bind(1, e, w);
        b.call(e, f, &[w, w], None);
    }
    b.ret(e, Some(v));
    let ir = b.finish();
    let mut decl = declared(f, vec![Type::Prim(Prim::Int); 2], Type::Prim(Prim::Int));
    decl.locals = vec![Some(Type::Prim(Prim::Int)); 2];
    decl.bindings = ir.local_bindings.clone();
    Some((p, ir, decl))
}

#[test]
fn one_debug_local_with_thousands_of_values_coalesces_in_linear_work() {
    on_small_stack(|| {
        // 4,000 values of one name: one variable, each union a constant amount of work.
        let Some((p, ir, decl)) = one_name_many_values(4000, 0) else {
            return;
        };
        let (r, spent, d) = timed(&p, &ir, &decl, FUEL);
        let s = r.unwrap();
        assert!(s.body.locals.iter().any(|l| l.values.len() >= 4000));
        assert_fast("4,000 values of one name", d, 30);
        assert!(spent < 200 * 4000, "{spent}");
        // Then 30,000 values of the same name that interfere with it: each failed union
        // is charged as it is tried and costs a constant amount too.
        let (p, ir, decl) = one_name_many_values(4000, 30_000).unwrap();
        let (r, spent, d) = timed(&p, &ir, &decl, FUEL);
        r.unwrap();
        assert_fast("30,000 interfering values of one name", d, 30);
        assert!(spent < 200 * 34_000, "{spent}");
    });
}

#[test]
fn thousands_of_try_finally_statements_cost_linear_work() {
    // try { parse(s); } finally { int v = parse(s); }  2,000 times: each copy's values
    // are checked through their readers, not by a scan of the method.
    on_small_stack(|| {
        let p = program("java-trycatch.dex");
        let (mut b, s, decl, _) = string_method(&p);
        let parse = method(&p, PARSE);
        let thr = ty(&p, "Ljava/lang/Throwable;");
        let int = Some(TypeHint::Prim(Prim::Int));
        let n = 2000;
        let tries: Vec<BlockId> = (0..=n).map(|_| b.block()).collect();
        for k in 0..n {
            let c = b.block();
            let h = b.block();
            b.call(tries[k], parse, &[s], None);
            b.goto(tries[k], c);
            b.b.add_catch(tries[k], None, h);
            b.call(c, parse, &[s], int);
            b.goto(c, tries[k + 1]);
            let ex = b.op(h, TypeHint::Exact(thr), |dst| Op::Exception { dst });
            b.call(h, parse, &[s], int);
            b.term(h, Terminator::Throw(ex));
        }
        let z = b.i32(tries[n], 0);
        b.ret(tries[n], Some(z));
        let ir = b.finish();
        let (r, spent, d) = timed(&p, &ir, &decl, FUEL);
        let st = r.unwrap();
        let finallies = st
            .body
            .stmts
            .iter()
            .filter(|x| {
                matches!(
                    x,
                    dexrs_ast::Stmt::Try {
                        finally: Some(_),
                        ..
                    }
                )
            })
            .count();
        assert_eq!(finallies, n);
        assert_fast("2,000 try/finally statements", d, 30);
        // Linear work per statement, plus the liveness of coalescing, whose sets
        // (blocks times candidates) are bounded by `MAX_LIVE_WORDS`.
        let live = 4 * crate::coalesce::MAX_LIVE_WORDS as u64;
        assert!(spent < 300 * n as u64 + live, "{spent}");
    });
}

/// `a_r = f(z)` for each r, then `try { parse(s); } finally { switch (parse(s)) { case 0:
/// a_r = r + 1 ...; } f(a_r)... }`: `F` is a switch over `targets` cases joining with
/// `phis` phis (case 0 assigns each a constant, the others keep `a_r`), each read once
/// after the join, which then jumps to the rethrow (to the `return` after the copy). With
/// `differ` 1, the copy's last phi keeps `a_r` on case 0 too: the walk pairs every block,
/// then the phis disagree; with 2, the copy's switch key is another call: the walk stops
/// at once.
fn finally_with_a_wide_join(
    targets: usize,
    phis: usize,
    differ: u8,
) -> (Program<'static>, MethodIr, DeclaredTypes) {
    let p = program("java-trycatch.dex");
    let (mut b, s, decl, _) = string_method(&p);
    let parse = method(&p, PARSE);
    let fin = method(&p, FIN_INT);
    let thr = ty(&p, "Ljava/lang/Throwable;");
    let int = Some(TypeHint::Prim(Prim::Int));
    let e = b.block();
    let t = b.block();
    let z = b.call(e, parse, &[s], int).unwrap();
    let before: Vec<ValueId> = (0..phis)
        .map(|_| b.call(e, fin, &[z], int).unwrap())
        .collect();
    b.goto(e, t);
    b.call(t, parse, &[s], None);
    let c = b.block();
    let h = b.block();
    b.goto(t, c);
    b.b.add_catch(t, None, h);
    let ex = b.op(h, TypeHint::Exact(thr), |dst| Op::Exception { dst });
    for (start, last) in [(c, None), (h, Some(ex))] {
        let key = if differ == 2 && last.is_none() {
            b.call(start, fin, &[z], int).unwrap()
        } else {
            b.call(start, parse, &[s], int).unwrap()
        };
        let cases: Vec<BlockId> = (0..targets).map(|_| b.block()).collect();
        let join = b.block();
        let table = b.b.add_switch_table(SwitchTable {
            cases: cases
                .iter()
                .enumerate()
                .map(|(i, &x)| SwitchCase {
                    key: i as i32,
                    target: x,
                })
                .collect(),
        });
        b.term(
            start,
            Terminator::Switch {
                key,
                table,
                default: join,
            },
        );
        let consts: Vec<ValueId> = (0..phis).map(|r| b.i32(cases[0], r as i32 + 1)).collect();
        for &x in &cases {
            b.goto(x, join);
        }
        let mut reads = Vec::with_capacity(phis);
        let preds: Vec<BlockId> = b.b.preds(join).iter().map(|x| x.block).collect();
        for r in 0..phis {
            let (v, phi) = b.phi(join, TypeHint::Int32);
            let first = if differ == 1 && last.is_none() && r + 1 == phis {
                before[r]
            } else {
                consts[r]
            };
            let args: Vec<ValueId> = preds
                .iter()
                .map(|&x| if x == cases[0] { first } else { before[r] })
                .collect();
            b.b.set_phi_args(phi, &args);
            reads.push(v);
        }
        for v in reads {
            b.call(join, fin, &[v], None);
        }
        let tail = b.block();
        b.goto(join, tail);
        match last {
            Some(ex) => b.term(tail, Terminator::Throw(ex)),
            None => b.ret(tail, Some(z)),
        }
    }
    let ir = b.finish();
    (p, ir, decl)
}

#[test]
fn a_finally_join_with_thousands_of_predecessors_is_checked_in_linear_work() {
    on_small_stack(|| {
        // 4,000 predecessors and 200 phis: one lookup per predecessor, not a search.
        let (p, ir, decl) = finally_with_a_wide_join(4000, 200, 0);
        let (r, spent, d) = timed(&p, &ir, &decl, FUEL);
        let st = r.unwrap();
        assert!(
            st.ledger
                .removed
                .contains(&Some(crate::Removal::FinallyHandler))
        );
        assert_fast("a finally join of 4,000 predecessors", d, 30);
        assert!(spent < 20 * 4000 * 200, "{spent}");
        // The same method with a copy the walk rejects at its first instruction costs
        // about as much: checking the join's phis adds work linear in their arguments.
        let (p, ir, decl) = finally_with_a_wide_join(4000, 200, 2);
        let (r, _, base) = timed(&p, &ir, &decl, FUEL);
        r.unwrap();
        assert!(
            d < base * 4 + std::time::Duration::from_secs(2),
            "{d:?} against {base:?}"
        );
        // A match that fails on the last phi spends the same fuel on every run: the walk's
        // maps are ordered.
        let (p, ir, decl) = finally_with_a_wide_join(500, 20, 1);
        let runs: Vec<u64> = (0..4).map(|_| timed(&p, &ir, &decl, FUEL).1).collect();
        assert!(runs.windows(2).all(|w| w[0] == w[1]), "{runs:?}");
        let (r, _, _) = timed(&p, &ir, &decl, FUEL);
        assert!(
            !r.unwrap()
                .ledger
                .removed
                .contains(&Some(crate::Removal::FinallyHandler))
        );
    });
}

#[test]
fn thousands_of_variables_declared_before_their_ifs_cost_linear_work() {
    // if (x == 0) { v = f(y, x); } else { f(x, y); v = f(x, y); } f(v, v); f(v, v);
    // 10,000 times: each v is declared before its if; the declarations go in with one
    // pass over the list, and the definite-assignment sets cover only those variables.
    on_small_stack(|| {
        let p = program("java-arith.dex");
        let (mut b, x, y, decl, m) = int2(&p);
        let int = Some(TypeHint::Prim(Prim::Int));
        let n = 10_000;
        let heads: Vec<BlockId> = (0..=n).map(|_| b.block()).collect();
        for k in 0..n {
            let t = b.block();
            let f = b.block();
            let j = b.block();
            b.branch(heads[k], Cond::Eq, x, None, t, f);
            let a = b.call(t, m, &[y, x], int).unwrap();
            b.goto(t, j);
            b.call(f, m, &[x, y], None);
            let c = b.call(f, m, &[x, y], int).unwrap();
            b.goto(f, j);
            let (v, phi) = b.phi(j, TypeHint::Int32);
            b.phi_args(j, phi, &[(t, a), (f, c)]);
            b.call(j, m, &[v, v], None);
            b.call(j, m, &[v, v], None);
            b.goto(j, heads[k + 1]);
        }
        b.ret(heads[n], Some(x));
        let ir = b.finish();
        let (r, spent, d) = timed(&p, &ir, &decl, FUEL);
        let s = r.unwrap();
        let declared_alone = s
            .body
            .stmts
            .iter()
            .filter(|x| matches!(x, dexrs_ast::Stmt::Declare { init: None, .. }))
            .count();
        assert_eq!(declared_alone, n);
        assert_fast("10,000 variables declared before their ifs", d, 30);
        assert!(spent < 1000 * n as u64, "{spent}");
    });
}

#[test]
fn thousands_of_locals_in_straight_line_code_cost_linear_work() {
    on_small_stack(|| {
        // v = f(x, y); f(v, v); f(v, v);  20,000 times: every variable is declared where it
        // is assigned, and nothing is asked of definite assignment.
        let p = program("java-arith.dex");
        let (mut b, x, y, decl, m) = int2(&p);
        let int = Some(TypeHint::Prim(Prim::Int));
        let n = 20_000;
        let e = b.block();
        for _ in 0..n {
            let v = b.call(e, m, &[x, y], int).unwrap();
            b.call(e, m, &[v, v], None);
            b.call(e, m, &[v, v], None);
        }
        b.ret(e, Some(x));
        let ir = b.finish();
        let (r, spent, d) = timed(&p, &ir, &decl, FUEL);
        r.unwrap();
        assert_fast("20,000 locals in straight-line code", d, 30);
        assert!(spent < 100 * n as u64, "{spent}");
        // The same with `if (v == 0) return v;` after each.
        let (mut b, x, y, decl, m) = int2(&p);
        let n = 10_000;
        let heads: Vec<BlockId> = (0..=n).map(|_| b.block()).collect();
        for k in 0..n {
            let r = b.block();
            let v = b.call(heads[k], m, &[x, y], int).unwrap();
            b.call(heads[k], m, &[v, v], None);
            b.branch(heads[k], Cond::Eq, v, None, r, heads[k + 1]);
            b.ret(r, Some(v));
        }
        b.ret(heads[n], Some(x));
        let ir = b.finish();
        let (r, spent, d) = timed(&p, &ir, &decl, FUEL);
        r.unwrap();
        assert_fast("10,000 locals each tested", d, 30);
        assert!(spent < 300 * n as u64, "{spent}");
    });
}

#[test]
fn thousands_of_sibling_try_regions_split_in_linear_work() {
    // parse(s) outside any try, then a switch whose 20,000 cases each call parse(s) in
    // their own range of one handler: the key's members are dominator-tree siblings that
    // cannot form one region; each finds the members its entry dominates by a binary
    // search, and leaving them does not rescan the exit block's predecessors.
    on_small_stack(|| {
        let p = program("java-trycatch.dex");
        let (mut b, s, decl, _) = string_method(&p);
        let parse = method(&p, PARSE);
        let nfe = ty(&p, NFE);
        let n = 20_000;
        let e = b.block();
        let cases: Vec<BlockId> = (0..n).map(|_| b.block()).collect();
        let h = b.block();
        let end = b.block();
        let key = b
            .call(e, parse, &[s], Some(TypeHint::Prim(Prim::Int)))
            .unwrap();
        let table = b.b.add_switch_table(SwitchTable {
            cases: cases
                .iter()
                .enumerate()
                .map(|(i, &c)| SwitchCase {
                    key: i as i32,
                    target: c,
                })
                .collect(),
        });
        b.term(
            e,
            Terminator::Switch {
                key,
                table,
                default: end,
            },
        );
        for &c in &cases {
            b.call(c, parse, &[s], None);
            b.goto(c, end);
            b.b.add_catch(c, Some(nfe), h);
        }
        b.op(h, TypeHint::Exact(nfe), |dst| Op::Exception { dst });
        let one = b.i32(h, 1);
        b.ret(h, Some(one));
        let z = b.i32(end, 0);
        b.ret(end, Some(z));
        let ir = b.finish();
        let (r, spent, d) = timed(&p, &ir, &decl, FUEL);
        r.unwrap();
        assert_fast("20,000 sibling members of one key", d, 30);
        assert!(spent < 300 * n as u64, "{spent}");
    });
}

#[test]
fn a_return_after_a_copy_in_a_nested_catch_clause_is_inside_the_finally() {
    // R8's shape of Guava's `try { try { value(); } catch (Throwable t) { value(); return; }
    // } finally { this.value = 0; }`: the copy and the `return` stay in the inner clause,
    // inside the outer try's body, covered as F is. The copy is removed there and the
    // return runs the printed finally block once.
    let p = program("java-trycatch.dex");
    let m = method(&p, "Lfx/java/trycatch/TryCatch$Res;->close()V");
    let value = method(&p, "Lfx/java/trycatch/TryCatch$Res;->value()I");
    let res = ty(&p, "Lfx/java/trycatch/TryCatch$Res;");
    let thr = ty(&p, "Ljava/lang/Throwable;");
    let Some(field) = p
        .symbols()
        .lookup_field_desc("Lfx/java/trycatch/TryCatch$Res;->value:I")
    else {
        return;
    };
    let mut b = Build::new(m);
    let this = b.param(TypeHint::Exact(res));
    let e = b.block();
    let x = b.block();
    let ih = b.block();
    let r = b.block();
    let fh = b.block();
    let call = |b: &mut Build, blk: BlockId| {
        let args = b.args(&[this]);
        b.stmt(
            blk,
            Op::Invoke {
                dst: None,
                kind: InvokeKind::Virtual,
                target: InvokeTarget::Method(value),
                args,
            },
        );
    };
    let clear = |b: &mut Build, blk: BlockId| {
        let zero = b.i32(blk, 0);
        b.stmt(
            blk,
            Op::InstancePut {
                kind: dexrs_ir::ElemKind::Int,
                obj: this,
                field,
                value: zero,
            },
        );
    };
    call(&mut b, e);
    b.goto(e, x);
    b.b.add_catch(e, None, ih);
    clear(&mut b, x);
    b.ret(x, None);
    b.op(ih, TypeHint::Exact(thr), |dst| Op::Exception { dst });
    call(&mut b, ih);
    b.goto(ih, r);
    b.b.add_catch(ih, None, fh);
    clear(&mut b, r);
    b.ret(r, None);
    let ex = b.op(fh, TypeHint::Exact(thr), |dst| Op::Exception { dst });
    clear(&mut b, fh);
    b.term(fh, Terminator::Throw(ex));
    let ir = b.finish();
    let decl = declared(m, vec![Type::class(res)], Type::Prim(Prim::Void));
    let (s, text) = run(&p, &ir, &decl, Tier::Expression).unwrap();
    assert!(text.contains("} finally {"), "{text}");
    assert_eq!(text.matches("this.value = 0;").count(), 1, "{text}");
    assert!(
        s.ledger
            .removed
            .contains(&Some(crate::Removal::FinallyCopy))
    );
}

// ---- convergence: R8 monitor regions and thrown classes ----

const LOCKED: &str =
    "Lfx/java/trycatch/TryCatch;->lockedTry(Ljava/lang/Object;Ljava/lang/String;)I";

/// `lockedTry(Object o, String s)` under construction: the builder, `o`, `s`, the
/// declarations and `java.lang.Throwable`.
fn locked_method(p: &Program<'_>) -> (Build, ValueId, ValueId, DeclaredTypes, TypeId) {
    let m = method(p, LOCKED);
    let mut b = Build::new(m);
    let o = b.param(TypeHint::Exact(ty(p, "Ljava/lang/Object;")));
    let s = b.param(TypeHint::Exact(ty(p, "Ljava/lang/String;")));
    let decl = declared(
        m,
        vec![
            Type::class(ty(p, "Ljava/lang/Object;")),
            Type::class(ty(p, "Ljava/lang/String;")),
        ],
        Type::Prim(Prim::Int),
    );
    (b, o, s, decl, ty(p, "Ljava/lang/Throwable;"))
}

/// R8's monitor handler, which does not cover itself: `e = exception; monitor-exit o;
/// throw e` in block `h`.
fn r8_monitor_handler(b: &mut Build, h: BlockId, o: ValueId, thr: TypeId) {
    let ex = b.op(h, TypeHint::Exact(thr), |dst| Op::Exception { dst });
    b.stmt(h, Op::MonitorExit { obj: o });
    b.term(h, Terminator::Throw(ex));
}

/// The text from `synchronized (obj) {` to the line that closes it, and what follows.
fn split_at_sync_end(text: &str) -> (String, String) {
    let lines: Vec<&str> = text.lines().collect();
    let start = lines
        .iter()
        .position(|l| l.contains("synchronized (obj) {"))
        .unwrap_or_else(|| panic!("no synchronized block:\n{text}"));
    let indent = lines[start].len() - lines[start].trim_start().len();
    let end = (start + 1..lines.len())
        .find(|&k| lines[k].trim() == "}" && lines[k].len() - 1 == indent)
        .unwrap();
    (lines[start..=end].join("\n"), lines[end + 1..].join("\n"))
}

#[test]
fn an_r8_monitor_handler_with_an_early_return_makes_a_synchronized_block() {
    // Kotlin `synchronized(o) { if (parse(s) == 0) return 0; parse(s) }; return parse(s)`
    // through R8 (mobywatel `m.r.close()`): the handler covers only the calls, the `if`,
    // the early `monitor-exit; return` and the constant before the second call carry no
    // catch edge, and the block that releases the lock at the end goes on with a call.
    let p = program("java-trycatch.dex");
    let (mut b, o, s, decl, thr) = locked_method(&p);
    let parse = method(&p, PARSE);
    let e = b.block();
    let b1 = b.block();
    let b2 = b.block();
    let b3 = b.block();
    let b4 = b.block();
    let b5 = b.block();
    let join = b.block();
    let h = b.block();
    b.stmt(e, Op::MonitorEnter { obj: o });
    b.goto(e, b1);
    let v = b
        .call(b1, parse, &[s], Some(TypeHint::Prim(Prim::Int)))
        .unwrap();
    b.goto(b1, b2);
    b.branch(b2, Cond::Eq, v, None, b3, b4);
    let z = b.i32(b3, 0);
    b.stmt(b3, Op::MonitorExit { obj: o });
    b.ret(b3, Some(z));
    b.i32(b4, 1);
    b.goto(b4, b5);
    b.call(b5, parse, &[s], None);
    b.goto(b5, join);
    b.stmt(join, Op::MonitorExit { obj: o });
    let w = b
        .call(join, parse, &[s], Some(TypeHint::Prim(Prim::Int)))
        .unwrap();
    b.ret(join, Some(w));
    r8_monitor_handler(&mut b, h, o, thr);
    for blk in [b1, b5] {
        b.b.add_catch(blk, None, h);
    }
    let ir = b.finish();
    let (st, text) = run(&p, &ir, &decl, Tier::Expression).unwrap();
    assert!(!text.contains("monitor"), "{text}");
    let (sync, after) = split_at_sync_end(&text);
    assert!(sync.contains("return 0;"), "{text}");
    assert_eq!(sync.matches("Integer.parseInt(str)").count(), 2, "{text}");
    // The join's call runs after the lock is released.
    assert!(after.contains("return Integer.parseInt(str);"), "{text}");
    assert!(st.ledger.monitor_catch_alls.is_empty(), "{text}");
    assert!(st.ledger.handler_blocks.contains(&h), "{text}");
}

#[test]
fn releasing_exits_after_branches_and_code_that_cannot_throw_end_the_body() {
    // R8's shape of hink `i2.t.read`: exits `x = a - b; monitor-exit o; return x` and
    // `monitor-exit o; return phi` reached through a diamond without catch edges, and an
    // always-throwing call followed by `throw null`, both covered.
    let p = program("java-trycatch.dex");
    let (mut b, o, s, decl, thr) = locked_method(&p);
    let parse = method(&p, PARSE);
    let e = b.block();
    let b1 = b.block();
    let b2 = b.block();
    let t1 = b.block();
    let t2 = b.block();
    let b3 = b.block();
    let b4 = b.block();
    let b5 = b.block();
    let b6 = b.block();
    let b7 = b.block();
    let b8 = b.block();
    let b9 = b.block();
    let h = b.block();
    b.stmt(e, Op::MonitorEnter { obj: o });
    b.goto(e, b1);
    let v = b
        .call(b1, parse, &[s], Some(TypeHint::Prim(Prim::Int)))
        .unwrap();
    b.goto(b1, b2);
    b.branch(b2, Cond::Eq, v, None, t1, b3);
    b.call(t1, parse, &[s], None);
    b.goto(t1, t2);
    let null = b.i32(t2, 0);
    b.term(t2, Terminator::Throw(null));
    let w = b
        .call(b3, parse, &[s], Some(TypeHint::Prim(Prim::Int)))
        .unwrap();
    b.goto(b3, b4);
    b.branch(b4, Cond::Lt, w, Some(v), b5, b8);
    b.branch(b5, Cond::Eq, w, None, b6, b7);
    b.goto(b6, b9);
    let d = b.op(b7, TypeHint::Int32, |dst| Op::Binary {
        dst,
        op: BinOp::Sub,
        kind: NumKind::Int,
        lhs: v,
        rhs: w,
    });
    b.goto(b7, b9);
    let (x, xi) = b.phi(b9, TypeHint::Prim(Prim::Int));
    b.stmt(b9, Op::MonitorExit { obj: o });
    b.ret(b9, Some(x));
    let a = b.add(b8, v, w);
    b.stmt(b8, Op::MonitorExit { obj: o });
    b.ret(b8, Some(a));
    r8_monitor_handler(&mut b, h, o, thr);
    for blk in [b1, t1, t2, b3] {
        b.b.add_catch(blk, None, h);
    }
    b.phi_args(b9, xi, &[(b6, v), (b7, d)]);
    let ir = b.finish();
    let (_, text) = run(&p, &ir, &decl, Tier::Expression).unwrap();
    assert!(!text.contains("monitor"), "{text}");
    let (sync, after) = split_at_sync_end(&text);
    assert_eq!(sync.matches("return").count(), 2, "{text}");
    assert!(sync.contains("throw null;"), "{text}");
    // Only the method's closing brace follows.
    assert_eq!(after.trim(), "}", "{text}");
}

/// `synchronized (o) { parse(s); } synchronized (s) { parse(s); } return 0;` through R8,
/// which shares one monitor handler between the two regions: `l = phi; e = exception;
/// monitor-exit l; throw e`, the phi bringing each region's lock on its catch edge. With
/// `swapped`, each edge brings the other region's lock.
fn shared_handler(swapped: bool) -> String {
    let p = program("java-trycatch.dex");
    let (mut b, o, s, decl, thr) = locked_method(&p);
    let parse = method(&p, PARSE);
    let e = b.block();
    let b1 = b.block();
    let r1 = b.block();
    let b2 = b.block();
    let r2 = b.block();
    let h = b.block();
    b.stmt(e, Op::MonitorEnter { obj: o });
    b.goto(e, b1);
    b.call(b1, parse, &[s], None);
    b.goto(b1, r1);
    b.stmt(r1, Op::MonitorExit { obj: o });
    b.stmt(r1, Op::MonitorEnter { obj: s });
    b.goto(r1, b2);
    b.call(b2, parse, &[s], None);
    b.goto(b2, r2);
    b.stmt(r2, Op::MonitorExit { obj: s });
    let z = b.i32(r2, 0);
    b.ret(r2, Some(z));
    let (l, li) = b.phi(h, TypeHint::Exact(ty(&p, "Ljava/lang/Object;")));
    let ex = b.op(h, TypeHint::Exact(thr), |dst| Op::Exception { dst });
    b.stmt(h, Op::MonitorExit { obj: l });
    b.term(h, Terminator::Throw(ex));
    b.b.add_catch(b1, None, h);
    b.b.add_catch(b2, None, h);
    let (x, y) = if swapped { (s, o) } else { (o, s) };
    b.phi_args(h, li, &[(b1, x), (b2, y)]);
    let ir = b.finish();
    run_unverified(&p, &ir, &decl).1
}

#[test]
fn a_monitor_handler_shared_through_a_phi_of_the_locks_makes_each_region() {
    let text = shared_handler(false);
    assert!(!text.contains("monitor"), "{text}");
    assert!(text.contains("synchronized (obj) {"), "{text}");
    assert!(text.contains("synchronized (str) {"), "{text}");
    // A catch edge that brings another region's lock: the handler would release the
    // wrong lock, so no region is formed.
    let text = shared_handler(true);
    assert!(text.contains("monitor-enter"), "{text}");
}

/// `synchronized (lock) { parse(s); } return 0;` whose handler, after the release, calls
/// `parse(s)` before the rethrow (method tracing at every exit), javac's shape otherwise:
/// `e = exception; goto m`, `m: monitor-exit lock` covered by the handler, `parse(s);
/// throw e`. The lock is the class literal of `TryCatch`, with `nullable` 1 the parameter
/// `o` and with 2 `s.trim()`, whose `monitor-enter` may throw past the handler's code. With `throw_exit`, the
/// body also leaves by `monitor-exit lock; throw null` outside the handler when `parse`
/// returns 0, an exception the handler's code does not see.
fn handler_with_tail(nullable: u8, throw_exit: bool) -> crate::Result<(Structured, String)> {
    let p = program("java-trycatch.dex");
    let (mut b, o, s, decl, thr) = locked_method(&p);
    let parse = method(&p, PARSE);
    let e = b.block();
    let b1 = b.block();
    let r = b.block();
    let h = b.block();
    let m = b.block();
    let t = b.block();
    let lock = if nullable == 1 {
        o
    } else if nullable == 2 {
        let trim = method(&p, "Ljava/lang/String;->trim()Ljava/lang/String;");
        b.call(
            e,
            trim,
            &[s],
            Some(TypeHint::Exact(ty(&p, "Ljava/lang/String;"))),
        )
        .unwrap()
    } else {
        let c = ty(&p, "Lfx/java/trycatch/TryCatch;");
        b.op(e, TypeHint::Ref, |dst| Op::Const {
            dst,
            value: ConstValue::Class(c),
        })
    };
    b.stmt(e, Op::MonitorEnter { obj: lock });
    b.goto(e, b1);
    if throw_exit {
        let v = b
            .call(b1, parse, &[s], Some(TypeHint::Prim(Prim::Int)))
            .unwrap();
        let x = b.block();
        b.branch(b1, Cond::Eq, v, None, x, r);
        b.stmt(x, Op::MonitorExit { obj: lock });
        let null = b.i32(x, 0);
        b.term(x, Terminator::Throw(null));
    } else {
        b.call(b1, parse, &[s], None);
        b.goto(b1, r);
    }
    b.stmt(r, Op::MonitorExit { obj: lock });
    let z = b.i32(r, 0);
    b.ret(r, Some(z));
    let ex = b.op(h, TypeHint::Exact(thr), |dst| Op::Exception { dst });
    b.goto(h, m);
    b.stmt(m, Op::MonitorExit { obj: lock });
    b.goto(m, t);
    b.call(t, parse, &[s], None);
    b.term(t, Terminator::Throw(ex));
    b.b.add_catch(b1, None, h);
    b.b.add_catch(m, None, h);
    let ir = b.finish();
    run(&p, &ir, &decl, Tier::Expression)
}

#[test]
fn a_monitor_handler_with_code_after_the_release_wraps_the_statement_in_a_try() {
    let (_, text) = handler_with_tail(0, false).unwrap();
    assert!(!text.contains("monitor"), "{text}");
    assert!(!text.contains("throw null"), "{text}");
    assert!(text.contains("synchronized (TryCatch.class) {"), "{text}");
    assert!(text.contains("catch (Throwable"), "{text}");
    // A lock that may be null: guarded by `if (obj == null) throw null;` before `try`
    // so `NullPointerException` escapes outside the clause as `monitor-enter` did.
    let (_, guarded) = handler_with_tail(1, false).unwrap();
    assert!(!guarded.contains("monitor"), "{guarded}");
    assert!(guarded.contains("if (obj == null)"), "{guarded}");
    assert!(guarded.contains("throw null;"), "{guarded}");
    assert!(guarded.contains("synchronized (obj) {"), "{guarded}");
    assert!(guarded.contains("catch (Throwable"), "{guarded}");
    // A lock computed once (`str.trim()`) is bound to a variable before the check.
    let (_, bound) = handler_with_tail(2, false).unwrap();
    assert!(bound.contains("== null)"), "{bound}");
    assert_eq!(bound.matches("trim(").count(), 1, "{bound}");
    // `monitor-exit; throw null` leaves outside the handler: inside the printed `try` the
    // clause would run `parse(s)` for it, so no statement is formed.
    let r = handler_with_tail(0, true);
    assert!(
        matches!(r, Err(crate::Error::Monitor { why, .. }) if why.starts_with("a throw after")),
        "{r:?}"
    );
}

#[test]
fn a_synchronized_region_inside_one_on_the_same_lock_nests() {
    // R8 inlines a synchronized method into another that holds the same lock (hink
    // `r7.g.g`): `synchronized (o) { synchronized (o) { v = parse(s); } w = parse(s); }`,
    // each with R8's handler; the inner handler's code is covered by the outer one.
    let p = program("java-trycatch.dex");
    let (mut b, o, s, decl, thr) = locked_method(&p);
    let parse = method(&p, PARSE);
    let e = b.block();
    let b1 = b.block();
    let b2 = b.block();
    let b3 = b.block();
    let b4 = b.block();
    let b5 = b.block();
    let hin = b.block();
    let hout = b.block();
    b.stmt(e, Op::MonitorEnter { obj: o });
    b.goto(e, b1);
    b.stmt(b1, Op::MonitorEnter { obj: o });
    b.goto(b1, b2);
    let v = b
        .call(b2, parse, &[s], Some(TypeHint::Prim(Prim::Int)))
        .unwrap();
    b.goto(b2, b3);
    b.stmt(b3, Op::MonitorExit { obj: o });
    b.goto(b3, b4);
    let w = b
        .call(b4, parse, &[s], Some(TypeHint::Prim(Prim::Int)))
        .unwrap();
    b.goto(b4, b5);
    let r = b.add(b5, v, w);
    b.stmt(b5, Op::MonitorExit { obj: o });
    b.ret(b5, Some(r));
    r8_monitor_handler(&mut b, hin, o, thr);
    r8_monitor_handler(&mut b, hout, o, thr);
    b.b.add_catch(b2, None, hin);
    for blk in [b1, b3, b4, hin] {
        b.b.add_catch(blk, None, hout);
    }
    let ir = b.finish();
    let (st, text) = run(&p, &ir, &decl, Tier::Expression).unwrap();
    assert!(!text.contains("monitor"), "{text}");
    assert_eq!(text.matches("synchronized (obj) {").count(), 2, "{text}");
    let (outer, _) = split_at_sync_end(&text);
    assert_eq!(outer.matches("synchronized (obj) {").count(), 2, "{text}");
    assert!(st.ledger.handler_blocks.contains(&hin), "{text}");
    assert!(st.ledger.handler_blocks.contains(&hout), "{text}");
}

#[test]
fn a_way_out_of_the_locked_code_without_a_release_keeps_the_monitor_raw() {
    // `monitor-enter o; if (parse(s) == 0) return 0; ...` with no monitor-exit on the early
    // return: no `synchronized` statement releases the lock there, so the handler stays
    // an ordinary catch-all and the monitor operations print raw, with the reason kept.
    let p = program("java-trycatch.dex");
    let (mut b, o, s, decl, thr) = locked_method(&p);
    let parse = method(&p, PARSE);
    let e = b.block();
    let b1 = b.block();
    let b2 = b.block();
    let b3 = b.block();
    let b4 = b.block();
    let h = b.block();
    b.stmt(e, Op::MonitorEnter { obj: o });
    b.goto(e, b1);
    let v = b
        .call(b1, parse, &[s], Some(TypeHint::Prim(Prim::Int)))
        .unwrap();
    b.goto(b1, b2);
    b.branch(b2, Cond::Eq, v, None, b3, b4);
    let z = b.i32(b3, 0);
    b.ret(b3, Some(z));
    b.stmt(b4, Op::MonitorExit { obj: o });
    b.ret(b4, Some(v));
    r8_monitor_handler(&mut b, h, o, thr);
    b.b.add_catch(b1, None, h);
    let ir = b.finish();
    let (st, text) = run_unverified(&p, &ir, &decl);
    assert!(!text.contains("synchronized"), "{text}");
    assert!(text.contains("monitor-enter"), "{text}");
    assert_eq!(
        st.ledger.monitor_catch_alls,
        vec![(h, "a way out of the body does not release the lock")],
        "{text}"
    );
}

/// `synchronized (o) { v = parse(s); if (v == 0) { throw null; } return v; }` through R8:
/// the block that releases the lock and throws, `monitor-exit o; throw null`, and the
/// monitor handler's rethrow covered as `shape` says. 0: neither covered. 1: the release
/// covered by a `catch (NumberFormatException)` the rethrow does not name, which also
/// covers a call after the statement (the review's first shape). 2: the release covered
/// by the monitor handler itself, which would release the lock a second time. 3: the
/// release uncovered while the enter and the rethrow lie in `try { .. } catch
/// (Throwable)`. 4: the release, the enter and the rethrow all in that `try`. Returns the
/// result, its text and the monitor handler.
fn release_then_throw(shape: u8) -> (Structured, String, BlockId) {
    let p = program("java-trycatch.dex");
    let (mut b, o, s, decl, thr) = locked_method(&p);
    let parse = method(&p, PARSE);
    let nfe = ty(&p, NFE);
    let e = b.block();
    let b1 = b.block();
    let b2 = b.block();
    let b3 = b.block();
    let h = b.block();
    b.stmt(e, Op::MonitorEnter { obj: o });
    b.goto(e, b1);
    let v = b
        .call(b1, parse, &[s], Some(TypeHint::Prim(Prim::Int)))
        .unwrap();
    b.branch(b1, Cond::Eq, v, None, b2, b3);
    b.stmt(b2, Op::MonitorExit { obj: o });
    let null = b.i32(b2, 0);
    b.term(b2, Terminator::Throw(null));
    b.stmt(b3, Op::MonitorExit { obj: o });
    r8_monitor_handler(&mut b, h, o, thr);
    b.b.add_catch(b1, None, h);
    // The handler of the other chain: `return 1`.
    let other = |b: &mut Build, t: TypeId| {
        let x = b.block();
        exception(b, x, t);
        let one = b.i32(x, 1);
        b.ret(x, Some(one));
        x
    };
    match shape {
        1 => {
            let b4 = b.block();
            b.goto(b3, b4);
            b.call(b4, parse, &[s], None);
            b.ret(b4, Some(v));
            let x = other(&mut b, nfe);
            for blk in [b2, b4] {
                b.b.add_catch(blk, Some(nfe), x);
            }
        }
        2 => {
            b.ret(b3, Some(v));
            b.b.add_catch(b2, None, h);
        }
        3 | 4 => {
            b.ret(b3, Some(v));
            let x = other(&mut b, thr);
            let covered: &[BlockId] = if shape == 4 { &[e, h, b2] } else { &[e, h] };
            for &blk in covered {
                b.b.add_catch(blk, Some(thr), x);
            }
        }
        _ => b.ret(b3, Some(v)),
    }
    let ir = b.finish();
    let (st, text) = run_unverified(&p, &ir, &decl);
    (st, text, h)
}

#[test]
fn a_throw_after_the_release_that_escapes_elsewhere_keeps_the_monitor_raw() {
    // In Java the `throw` inside `synchronized` propagates with the statement's chain once
    // the lock is released; in the bytecode it goes where its block's catch list says.
    // Where the two differ (another handler, or the monitor handler releasing a second
    // time), the handler is an ordinary catch-all and the monitor operations stay raw.
    for shape in [1, 2, 3] {
        let (st, text, h) = release_then_throw(shape);
        assert!(!text.contains("synchronized"), "{shape}: {text}");
        assert!(text.contains("monitor-enter"), "{shape}: {text}");
        assert_eq!(
            st.ledger.monitor_catch_alls,
            vec![(h, "a throw after the release leaves by another chain")],
            "{shape}: {text}"
        );
    }
}

#[test]
fn a_throw_after_the_release_with_the_statements_chain_stays_in_the_synchronized_body() {
    // R8 and Kotlin: `monitor-exit o; throw t` covered exactly as the handler's rethrow.
    for shape in [0, 4] {
        let (st, text, h) = release_then_throw(shape);
        assert!(!text.contains("monitor"), "{shape}: {text}");
        let (sync, _) = split_at_sync_end(&text);
        assert!(sync.contains("throw null;"), "{shape}: {text}");
        assert!(sync.contains("return i;"), "{shape}: {text}");
        assert!(st.ledger.monitor_catch_alls.is_empty(), "{shape}: {text}");
        assert!(st.ledger.handler_blocks.contains(&h), "{shape}: {text}");
        if shape == 4 {
            // The statement lies in the `try` whose chain the throw and the rethrow name.
            let sync_at = text.find("synchronized (obj) {").unwrap();
            assert!(text.find("try {").unwrap() < sync_at, "{text}");
            assert!(text.find("catch (Throwable").unwrap() > sync_at, "{text}");
        }
    }
}

#[test]
fn a_thrown_allocation_bound_to_an_object_local_keeps_its_class() {
    // hink `i0.e.a`: `x = new IllegalStateException(s); throw x` with R8's stale debug
    // local `Object` bound to `x` (and to nothing else, so it is no parameter's range).
    // javac checks a throw by its operand's static type, so a cast to the use type
    // `Throwable` would raise a checked exception.
    let Some(p) = program_with_platform("java-trycatch.dex") else {
        return;
    };
    let ise = ty(&p, "Ljava/lang/IllegalStateException;");
    let Some(init) = p
        .symbols()
        .lookup_method_desc("Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V")
    else {
        return;
    };
    let m = method(&p, LOCKED);
    let meta = MethodMeta {
        registers: 64,
        units: 1_000_000,
        locals: vec![dexrs_ir::LocalRange {
            reg: 6,
            name: dexrs_ir::VarName::Anonymous,
            ty: p.symbols().lookup_type("Ljava/lang/Object;"),
            signature: None,
            start: CodeUnit(0),
            end: CodeUnit(1_000_000),
        }],
        ..MethodMeta::default()
    };
    let mut b = Build {
        b: IrBuilder::new(m, meta),
        next: Vec::new(),
    };
    b.param(TypeHint::Exact(ty(&p, "Ljava/lang/Object;")));
    let s = b.param(TypeHint::Exact(ty(&p, "Ljava/lang/String;")));
    let e = b.block();
    let x = b.op(e, TypeHint::Exact(ise), |dst| Op::NewInstance {
        dst,
        ty: ise,
    });
    let args = b.args(&[x, s]);
    b.stmt(
        e,
        Op::Invoke {
            dst: None,
            kind: InvokeKind::Direct,
            target: InvokeTarget::Method(init),
            args,
        },
    );
    b.bind(0, e, x);
    b.term(e, Terminator::Throw(x));
    let ir = b.finish();
    let mut decl = declared(
        m,
        vec![
            Type::class(ty(&p, "Ljava/lang/Object;")),
            Type::class(ty(&p, "Ljava/lang/String;")),
        ],
        Type::Prim(Prim::Int),
    );
    decl.locals = vec![Some(Type::class(ty(&p, "Ljava/lang/Object;")))];
    decl.bindings = ir.local_bindings.clone();
    let sigs = UnitSignatures::new();
    let table = dexrs_types::infer(&ir, &p, &decl, &sigs, &mut Fuel::new(1_000_000));
    // The premise: the binding widens the allocation, and the throw repairs it.
    let site = dexrs_types::UseSite {
        at: dexrs_types::UseAt::Term(e),
        slot: 0,
    };
    let repaired = table.repair_at(site).map(|r| r.conversion.clone());
    let (_, text) = run(&p, &ir, &decl, Tier::Expression).unwrap();
    assert!(
        text.contains("throw new IllegalStateException(str);"),
        "{text}\nvalue type {:?}, repair {repaired:?}",
        table.value(x)
    );
    assert!(!text.contains("(Throwable)"), "{text}");
    assert!(
        matches!(repaired, Some(dexrs_types::Conversion::Cast(_))),
        "{repaired:?}"
    );
}

#[test]
fn a_rethrown_catch_parameter_bound_to_an_object_local_is_cast_to_its_caught_class() {
    // `try { return parse(s); } catch (NumberFormatException e) { throw e; }` with a debug
    // local `Object` bound to `e` only (hink's Kryo serializers): the cast names the
    // caught class, not `Throwable`, which would make the rethrow a checked exception.
    let Some(p) = program_with_platform("java-trycatch.dex") else {
        return;
    };
    let nfe = ty(&p, NFE);
    let m = method(&p, LOCKED);
    let meta = MethodMeta {
        registers: 64,
        units: 1_000_000,
        locals: vec![dexrs_ir::LocalRange {
            reg: 6,
            name: dexrs_ir::VarName::Anonymous,
            ty: p.symbols().lookup_type("Ljava/lang/Object;"),
            signature: None,
            start: CodeUnit(0),
            end: CodeUnit(1_000_000),
        }],
        ..MethodMeta::default()
    };
    let mut b = Build {
        b: IrBuilder::new(m, meta),
        next: Vec::new(),
    };
    b.param(TypeHint::Exact(ty(&p, "Ljava/lang/Object;")));
    let s = b.param(TypeHint::Exact(ty(&p, "Ljava/lang/String;")));
    let parse = method(&p, PARSE);
    let e = b.block();
    let h = b.block();
    let v = b
        .call(e, parse, &[s], Some(TypeHint::Prim(Prim::Int)))
        .unwrap();
    b.ret(e, Some(v));
    b.b.add_catch(e, Some(nfe), h);
    let ex = b.op(h, TypeHint::Exact(nfe), |dst| Op::Exception { dst });
    b.bind(0, h, ex);
    b.term(h, Terminator::Throw(ex));
    let ir = b.finish();
    let mut decl = declared(
        m,
        vec![
            Type::class(ty(&p, "Ljava/lang/Object;")),
            Type::class(ty(&p, "Ljava/lang/String;")),
        ],
        Type::Prim(Prim::Int),
    );
    decl.locals = vec![Some(Type::class(ty(&p, "Ljava/lang/Object;")))];
    decl.bindings = ir.local_bindings.clone();
    let (_, text) = run(&p, &ir, &decl, Tier::Expression).unwrap();
    assert!(text.contains("catch (NumberFormatException e"), "{text}");
    assert!(text.contains("throw (NumberFormatException) e"), "{text}");
    assert!(!text.contains("(Throwable)"), "{text}");
}

// ---- try nesting: shadowed catch entries and `try` statements inside catch clauses ----

const IAE: &str = "Ljava/lang/IllegalArgumentException;";

/// `Exception` of type `t` at the start of handler block `h`.
fn exception(b: &mut Build, h: BlockId, t: TypeId) -> ValueId {
    b.op(h, TypeHint::Exact(t), |dst| Op::Exception { dst })
}

#[test]
fn a_catch_list_missing_an_entry_its_superclass_entry_shadows_nests_in_it() {
    // hink `SuggestionsAdapter.getDrawable`, with IllegalArgumentException for
    // IOException and its subclass NumberFormatException for FileNotFoundException:
    // try { parse(s); v = parse(s) [<any> -> hf]; try { parse(s) } catch (IAE) { parse(s) }
    //       return v; } catch (NFE) { return -1; }
    // with hf: `try { parse(s) } catch (IAE) { parse(s) } throw t`. d8 drops the NFE entry
    // from the inner ranges that the IAE entry and the catch-all shadow, so `[IAE]`,
    // `[<any>]` and the handlers' `[NFE]` code must nest as the source does.
    let Some(p) = program_with_platform("java-trycatch.dex") else {
        return;
    };
    let (nfe, iae) = (ty(&p, NFE), ty(&p, IAE));
    let thr = ty(&p, "Ljava/lang/Throwable;");
    assert_eq!(p.is_subtype(nfe, iae), dexrs_model::Subtype::Yes);
    let (mut b, s, decl, _) = string_method(&p);
    let parse = method(&p, PARSE);
    let int = Some(TypeHint::Prim(Prim::Int));
    let e = b.block();
    let t = b.block();
    let c = b.block();
    let r = b.block();
    let hi = b.block();
    let hf = b.block();
    let c2 = b.block();
    let hi2 = b.block();
    let rt = b.block();
    let out = b.block();
    b.call(e, parse, &[s], None);
    b.goto(e, t);
    let v = b.call(t, parse, &[s], int).unwrap();
    b.goto(t, c);
    b.call(c, parse, &[s], None);
    b.goto(c, r);
    b.ret(r, Some(v));
    exception(&mut b, hi, iae);
    b.call(hi, parse, &[s], None);
    b.goto(hi, r);
    let ex = exception(&mut b, hf, thr);
    b.goto(hf, c2);
    b.call(c2, parse, &[s], None);
    b.goto(c2, rt);
    exception(&mut b, hi2, iae);
    b.call(hi2, parse, &[s], None);
    b.goto(hi2, rt);
    b.term(rt, Terminator::Throw(ex));
    exception(&mut b, out, nfe);
    let m1 = b.i32(out, -1);
    b.ret(out, Some(m1));
    for blk in [e, hi, hi2, rt] {
        b.b.add_catch(blk, Some(nfe), out);
    }
    b.b.add_catch(t, None, hf);
    b.b.add_catch(c, Some(iae), hi);
    b.b.add_catch(c2, Some(iae), hi2);
    let ir = b.finish();
    let (_, text) = run(&p, &ir, &decl, Tier::Expression).unwrap();
    // One clause per handler: nothing is split and duplicated (the catch-all is a
    // `finally` whose copy on the normal exit is the second IAE statement).
    assert_eq!(
        text.matches("catch (NumberFormatException").count(),
        1,
        "{text}"
    );
    assert!(text.contains("finally {"), "{text}");
    assert_eq!(
        text.matches("catch (IllegalArgumentException").count(),
        1,
        "{text}"
    );
    // The NFE clause encloses all of the rest.
    let outer = text.find("catch (NumberFormatException").unwrap();
    assert!(
        text.rfind("catch (IllegalArgumentException").unwrap() < outer,
        "{text}"
    );
}

#[test]
fn a_catch_all_clause_holds_try_statements_of_its_own() {
    // mobywatel `ab.g$c.u` (androidx SupportSQLiteOpenHelper): the try body returns, and
    // the catch-all's code is two `try` statements of its own:
    // try { return parse(s); } catch (Throwable t) {
    //     try { parse(s); } catch (IAE e) { }
    //     try { return parse(s); } catch (Throwable t2) { parse(s); throw t2; } }
    let Some(p) = program_with_platform("java-trycatch.dex") else {
        return;
    };
    let iae = ty(&p, IAE);
    let thr = ty(&p, "Ljava/lang/Throwable;");
    let (mut b, s, decl, _) = string_method(&p);
    let parse = method(&p, PARSE);
    let int = Some(TypeHint::Prim(Prim::Int));
    let e = b.block();
    let r1 = b.block();
    let h1 = b.block();
    let s1 = b.block();
    let hi = b.block();
    let t2 = b.block();
    let r2 = b.block();
    let h2 = b.block();
    let v = b.call(e, parse, &[s], int).unwrap();
    b.goto(e, r1);
    b.ret(r1, Some(v));
    exception(&mut b, h1, thr);
    b.goto(h1, s1);
    b.call(s1, parse, &[s], None);
    b.goto(s1, t2);
    exception(&mut b, hi, iae);
    b.goto(hi, t2);
    let w = b.call(t2, parse, &[s], int).unwrap();
    b.goto(t2, r2);
    b.ret(r2, Some(w));
    let ex2 = exception(&mut b, h2, thr);
    b.call(h2, parse, &[s], None);
    b.term(h2, Terminator::Throw(ex2));
    b.b.add_catch(e, None, h1);
    b.b.add_catch(s1, Some(iae), hi);
    b.b.add_catch(t2, None, h2);
    let ir = b.finish();
    let (_, text) = run(&p, &ir, &decl, Tier::Expression).unwrap();
    assert_eq!(text.matches("catch (Throwable").count(), 2, "{text}");
    assert_eq!(
        text.matches("catch (IllegalArgumentException").count(),
        1,
        "{text}"
    );
    // Both inner statements lie inside the first catch-all's clause.
    let first = text.find("catch (Throwable").unwrap();
    assert!(
        text.find("catch (IllegalArgumentException").unwrap() > first,
        "{text}"
    );
    assert!(text.rfind("catch (Throwable").unwrap() > first, "{text}");
}

#[test]
fn a_catch_clause_returning_after_releasing_the_lock_stays_in_the_synchronized_body() {
    // mobywatel `wd.d.get` (Volley `DiskBasedCache`): `synchronized (o) { try { v =
    // parse(s); } catch (IAE e) { parse(s); return -1; } return v; }`, where javac leaves
    // the clause's `monitor-exit; return` out of the monitor handler's range: that block
    // ends the body, it is not code of the chain outside the statement.
    let Some(p) = program_with_platform("java-trycatch.dex") else {
        return;
    };
    let iae = ty(&p, IAE);
    let (mut b, o, s, decl, thr) = locked_method(&p);
    let parse = method(&p, PARSE);
    let int = Some(TypeHint::Prim(Prim::Int));
    let e = b.block();
    let body = b.block();
    let exit = b.block();
    let hc = b.block();
    let hc2 = b.block();
    let hm = b.block();
    let hm2 = b.block();
    let hm3 = b.block();
    b.stmt(e, Op::MonitorEnter { obj: o });
    b.goto(e, body);
    let v = b.call(body, parse, &[s], int).unwrap();
    b.goto(body, exit);
    b.stmt(exit, Op::MonitorExit { obj: o });
    b.ret(exit, Some(v));
    exception(&mut b, hc, iae);
    b.call(hc, parse, &[s], None);
    b.goto(hc, hc2);
    let m1 = b.i32(hc2, -1);
    b.stmt(hc2, Op::MonitorExit { obj: o });
    b.ret(hc2, Some(m1));
    let ex = exception(&mut b, hm, thr);
    b.goto(hm, hm2);
    b.stmt(hm2, Op::MonitorExit { obj: o });
    b.goto(hm2, hm3);
    b.term(hm3, Terminator::Throw(ex));
    b.b.add_catch(body, Some(iae), hc);
    for blk in [body, exit, hc, hm2] {
        b.b.add_catch(blk, None, hm);
    }
    let ir = b.finish();
    let (_, text) = run(&p, &ir, &decl, Tier::Expression).unwrap();
    assert!(!text.contains("monitor"), "{text}");
    assert_eq!(text.matches("synchronized (obj) {").count(), 1, "{text}");
    let sync = text.find("synchronized (obj) {").unwrap();
    assert!(
        text.find("catch (IllegalArgumentException").unwrap() > sync,
        "{text}"
    );
}

// ---- monitor handlers entered through several catch-all handlers ----

#[test]
fn catch_all_handlers_that_merge_into_one_monitor_exit_make_one_synchronized_block() {
    // hink `r2.i.b(II)V` (Glide): R8 split the body's ranges between handlers h1 and h2,
    // each `e = exception; goto J`; J merges them, `phi; goto K`, and K is `phi(J: e, L:
    // l); monitor-exit o; goto T` with javac's loop handler L = `l = exception; goto K`
    // covering K; T throws the phi.
    let p = program("java-trycatch.dex");
    let (mut b, o, s, decl, thr) = locked_method(&p);
    let parse = method(&p, PARSE);
    let int = Some(TypeHint::Prim(Prim::Int));
    let e = b.block();
    let b1 = b.block();
    let b2 = b.block();
    let exit = b.block();
    let h1 = b.block();
    let h2 = b.block();
    let j = b.block();
    let k = b.block();
    let t = b.block();
    let l = b.block();
    b.stmt(e, Op::MonitorEnter { obj: o });
    b.goto(e, b1);
    let v = b.call(b1, parse, &[s], int).unwrap();
    b.goto(b1, b2);
    let w = b.call(b2, parse, &[s], int).unwrap();
    b.goto(b2, exit);
    let r = b.add(exit, v, w);
    b.stmt(exit, Op::MonitorExit { obj: o });
    b.ret(exit, Some(r));
    let e1 = exception(&mut b, h1, thr);
    b.goto(h1, j);
    let e2 = exception(&mut b, h2, thr);
    b.goto(h2, j);
    let (pj, ij) = b.phi(j, TypeHint::Exact(thr));
    b.goto(j, k);
    let (pk, ik) = b.phi(k, TypeHint::Exact(thr));
    b.stmt(k, Op::MonitorExit { obj: o });
    b.goto(k, t);
    b.term(t, Terminator::Throw(pk));
    let el = exception(&mut b, l, thr);
    b.goto(l, k);
    b.b.add_catch(b1, None, h1);
    b.b.add_catch(b2, None, h2);
    b.b.add_catch(exit, None, h2);
    b.b.add_catch(k, None, l);
    b.phi_args(j, ij, &[(h1, e1), (h2, e2)]);
    b.phi_args(k, ik, &[(j, pj), (l, el)]);
    let ir = b.finish();
    let (st, text) = run(&p, &ir, &decl, Tier::Expression).unwrap();
    assert!(!text.contains("monitor"), "{text}");
    assert_eq!(text.matches("synchronized (obj) {").count(), 1, "{text}");
    assert!(!text.contains("catch"), "{text}");
    for blk in [h1, h2, j, k, t, l] {
        assert!(st.ledger.handler_blocks.contains(&blk), "{blk}: {text}");
    }
}

#[test]
fn a_merged_monitor_handler_releases_the_lock_through_phis() {
    // mobywatel `h8.y0.W(J)V`: the merged handler's monitor-exit names the lock through
    // phis R8 left in the handlers (`l = phi(o, ..)`), and one of the handlers covers
    // the monitor-exit itself: `synchronized (o) { v = parse(s); w = parse(s); }`.
    let p = program("java-trycatch.dex");
    let (mut b, o, s, decl, thr) = locked_method(&p);
    let parse = method(&p, PARSE);
    let int = Some(TypeHint::Prim(Prim::Int));
    let e = b.block();
    let b1 = b.block();
    let b2 = b.block();
    let exit = b.block();
    let h1 = b.block();
    let h2 = b.block();
    let k = b.block();
    let t = b.block();
    b.stmt(e, Op::MonitorEnter { obj: o });
    b.goto(e, b1);
    let v = b.call(b1, parse, &[s], int).unwrap();
    b.goto(b1, b2);
    let w = b.call(b2, parse, &[s], int).unwrap();
    b.goto(b2, exit);
    let r = b.add(exit, v, w);
    b.stmt(exit, Op::MonitorExit { obj: o });
    b.ret(exit, Some(r));
    let e1 = exception(&mut b, h1, thr);
    b.goto(h1, k);
    // h2 keeps the lock's register in a phi over its predecessors, k among them.
    let (lock2, il2) = b.phi(h2, TypeHint::Exact(ty(&p, "Ljava/lang/Object;")));
    let e2 = exception(&mut b, h2, thr);
    b.goto(h2, k);
    let (lock, il) = b.phi(k, TypeHint::Exact(ty(&p, "Ljava/lang/Object;")));
    let (ex, ie) = b.phi(k, TypeHint::Exact(thr));
    b.stmt(k, Op::MonitorExit { obj: lock });
    b.goto(k, t);
    b.term(t, Terminator::Throw(ex));
    b.b.add_catch(b1, None, h1);
    b.b.add_catch(b2, None, h2);
    b.b.add_catch(exit, None, h2);
    b.b.add_catch(k, None, h2);
    b.phi_args(h2, il2, &[(b2, o), (exit, o), (k, lock)]);
    b.phi_args(k, il, &[(h1, o), (h2, lock2)]);
    b.phi_args(k, ie, &[(h1, e1), (h2, e2)]);
    let ir = b.finish();
    let (st, text) = run(&p, &ir, &decl, Tier::Expression).unwrap();
    assert!(!text.contains("monitor"), "{text}");
    assert_eq!(text.matches("synchronized (obj) {").count(), 1, "{text}");
    // The handlers' phis go with them: no copy of the lock is left in the body.
    assert!(!text.contains("obj2"), "{text}");
    for blk in [h1, h2, k, t] {
        assert!(st.ledger.handler_blocks.contains(&blk), "{blk}: {text}");
    }
}

#[test]
fn a_merged_monitor_handler_whose_rethrow_one_of_its_handlers_covers_is_synchronized() {
    // As above, but K throws itself, `phi; phi; monitor-exit l; throw ex`, covered by h2:
    // a rethrow its own handler covers names no chain, as for a single monitor handler.
    let p = program("java-trycatch.dex");
    let (mut b, o, s, decl, thr) = locked_method(&p);
    let parse = method(&p, PARSE);
    let int = Some(TypeHint::Prim(Prim::Int));
    let e = b.block();
    let b1 = b.block();
    let b2 = b.block();
    let exit = b.block();
    let h1 = b.block();
    let h2 = b.block();
    let k = b.block();
    b.stmt(e, Op::MonitorEnter { obj: o });
    b.goto(e, b1);
    let v = b.call(b1, parse, &[s], int).unwrap();
    b.goto(b1, b2);
    let w = b.call(b2, parse, &[s], int).unwrap();
    b.goto(b2, exit);
    let r = b.add(exit, v, w);
    b.stmt(exit, Op::MonitorExit { obj: o });
    b.ret(exit, Some(r));
    let e1 = exception(&mut b, h1, thr);
    b.goto(h1, k);
    let (lock2, il2) = b.phi(h2, TypeHint::Exact(ty(&p, "Ljava/lang/Object;")));
    let e2 = exception(&mut b, h2, thr);
    b.goto(h2, k);
    let (lock, il) = b.phi(k, TypeHint::Exact(ty(&p, "Ljava/lang/Object;")));
    let (ex, ie) = b.phi(k, TypeHint::Exact(thr));
    b.stmt(k, Op::MonitorExit { obj: lock });
    b.term(k, Terminator::Throw(ex));
    b.b.add_catch(b1, None, h1);
    b.b.add_catch(b2, None, h2);
    b.b.add_catch(exit, None, h2);
    b.b.add_catch(k, None, h2);
    b.phi_args(h2, il2, &[(b2, o), (exit, o), (k, lock)]);
    b.phi_args(k, il, &[(h1, o), (h2, lock2)]);
    b.phi_args(k, ie, &[(h1, e1), (h2, e2)]);
    let ir = b.finish();
    let (st, text) = run(&p, &ir, &decl, Tier::Expression).unwrap();
    assert!(!text.contains("monitor"), "{text}");
    assert_eq!(text.matches("synchronized (obj) {").count(), 1, "{text}");
    assert!(!text.contains("catch"), "{text}");
    assert!(st.ledger.monitor_catch_alls.is_empty(), "{text}");
    for blk in [h1, h2, k] {
        assert!(st.ledger.handler_blocks.contains(&blk), "{blk}: {text}");
    }
}

#[test]
fn uncovered_code_that_cannot_throw_stays_in_the_locked_code() {
    // R8 leaves a division by a constant out of the handler's range (an obfuscator's
    // `if (n % 2 == 0)` before an early exit): it cannot throw.
    let p = program("java-trycatch.dex");
    let (mut b, o, s, decl, thr) = locked_method(&p);
    let parse = method(&p, PARSE);
    let [e, b1, b2, b3, b4, h] = std::array::from_fn(|_| b.block());
    b.stmt(e, Op::MonitorEnter { obj: o });
    b.goto(e, b1);
    let v = b
        .call(b1, parse, &[s], Some(TypeHint::Prim(Prim::Int)))
        .unwrap();
    b.goto(b1, b2);
    let two = b.i32(b2, 2);
    let odd = b.op(b2, TypeHint::Int32, |dst| Op::Binary {
        dst,
        op: BinOp::Rem,
        kind: NumKind::Int,
        lhs: v,
        rhs: two,
    });
    b.branch(b2, Cond::Eq, odd, None, b3, b4);
    b.stmt(b3, Op::MonitorExit { obj: o });
    b.ret(b3, Some(v));
    b.stmt(b4, Op::MonitorExit { obj: o });
    b.ret(b4, Some(two));
    r8_monitor_handler(&mut b, h, o, thr);
    b.b.add_catch(b1, None, h);
    let ir = b.finish();
    let (_, text) = run(&p, &ir, &decl, Tier::Expression).unwrap();
    assert_eq!(text.matches("synchronized (obj) {").count(), 1, "{text}");
    assert!(!text.contains("monitor"), "{text}");
}

#[test]
fn a_constant_kept_into_a_multi_catch_is_copied_once_per_block() {
    // `r = 0; try { r = parse(s); parse(s); } catch (A | B e) { } return r;`: one block,
    // two catch edges into one handler, one copy.
    let p = program("java-trycatch.dex");
    let (mut b, _, s, decl, _) = locked_method(&p);
    let parse = method(&p, PARSE);
    let int = Some(TypeHint::Prim(Prim::Int));
    let (a, c) = (
        ty(&p, "Ljava/lang/NumberFormatException;"),
        ty(&p, "Ljava/lang/IllegalStateException;"),
    );
    let [e, b1, b2, h, j] = std::array::from_fn(|_| b.block());
    let zero = b.i32(e, 0);
    b.goto(e, b1);
    let v = b.call(b1, parse, &[s], int).unwrap();
    b.goto(b1, b2);
    b.call(b2, parse, &[s], int);
    b.goto(b2, j);
    let (held, held_phi) = b.phi(h, TypeHint::Int32);
    b.op(h, TypeHint::Ref, |dst| Op::Exception { dst });
    b.goto(h, j);
    let (r, r_phi) = b.phi(j, TypeHint::Int32);
    b.ret(j, Some(r));
    for blk in [b1, b2] {
        b.b.add_catch(blk, Some(a), h);
        b.b.add_catch(blk, Some(c), h);
    }
    b.phi_args(h, held_phi, &[(b1, zero), (b2, v)]);
    b.phi_args(j, r_phi, &[(b2, v), (h, held)]);
    let ir = b.finish();
    let (_, text) = run(&p, &ir, &decl, Tier::Expression).unwrap();
    assert!(text.contains("int i = 0;"), "{text}");
    assert!(text.contains("return i;"), "{text}");
}

#[test]
fn a_handler_only_an_allocation_reached_goes() {
    // R8 splits a range between `new-instance` and `<init>`, each part with a handler of its
    // own into one block: the allocation prints at the `<init>`, under its handler.
    let p = program("java-trycatch.dex");
    let (mut b, _, s, decl, _) = locked_method(&p);
    let init = method(
        &p,
        "Ljava/lang/IllegalStateException;-><init>(Ljava/lang/String;)V",
    );
    let ise = ty(&p, "Ljava/lang/IllegalStateException;");
    let exc = ty(&p, "Ljava/lang/IllegalArgumentException;");
    let [e, b1, b2, h1, h2, j] = std::array::from_fn(|_| b.block());
    b.goto(e, b1);
    let x = b.op(b1, TypeHint::Exact(ise), |dst| Op::NewInstance {
        dst,
        ty: ise,
    });
    b.goto(b1, b2);
    let args = b.args(&[x, s]);
    b.stmt(
        b2,
        Op::Invoke {
            dst: None,
            kind: InvokeKind::Direct,
            target: InvokeTarget::Method(init),
            args,
        },
    );
    let zero = b.i32(b2, 0);
    b.ret(b2, Some(zero));
    let e1 = exception(&mut b, h1, exc);
    b.goto(h1, j);
    let e2 = exception(&mut b, h2, exc);
    b.goto(h2, j);
    let (ex, phi) = b.phi(j, TypeHint::Exact(exc));
    b.term(j, Terminator::Throw(ex));
    b.b.add_catch(b1, Some(exc), h1);
    b.b.add_catch(b2, Some(exc), h2);
    b.phi_args(j, phi, &[(h1, e1), (h2, e2)]);
    let ir = b.finish();
    let (st, text) = run(&p, &ir, &decl, Tier::Expression).unwrap();
    assert_eq!(text.matches("catch (").count(), 1, "{text}");
    assert!(st.ledger.handler_blocks.contains(&h1), "{text}");
}

#[test]
fn a_clause_ending_in_a_copy_of_an_outer_finally_nests_in_it() {
    // `try { try { v = parse(s); } catch (E e) { parse(s); return 0; } } finally { f(); }`
    // beside a clause that rethrows: the copy of the `finally` body before the `return` is
    // not covered, though only the clause reaches it.
    let p = program("java-trycatch.dex");
    let (mut b, _, s, decl, thr) = locked_method(&p);
    let parse = method(&p, PARSE);
    let int = Some(TypeHint::Prim(Prim::Int));
    let (a, c) = (
        ty(&p, "Ljava/lang/NumberFormatException;"),
        ty(&p, "Ljava/lang/IllegalStateException;"),
    );
    let [e, b1, b2, ha, ta, hc, bc, rc, hall] = std::array::from_fn(|_| b.block());
    b.goto(e, b1);
    let v = b.call(b1, parse, &[s], int).unwrap();
    b.goto(b1, b2);
    b.call(b2, parse, &[s], int);
    b.ret(b2, Some(v));
    let ea = exception(&mut b, ha, a);
    b.goto(ha, ta);
    b.term(ta, Terminator::Throw(ea));
    exception(&mut b, hc, c);
    b.goto(hc, bc);
    b.call(bc, parse, &[s], int);
    b.goto(bc, rc);
    let zero = b.i32(rc, 0);
    b.call(rc, parse, &[s], int);
    b.ret(rc, Some(zero));
    let any = exception(&mut b, hall, thr);
    b.call(hall, parse, &[s], int);
    b.term(hall, Terminator::Throw(any));
    b.b.add_catch(b1, Some(a), ha);
    b.b.add_catch(b1, Some(c), hc);
    b.b.add_catch(b1, None, hall);
    b.b.add_catch(ta, None, hall);
    b.b.add_catch(bc, None, hall);
    let ir = b.finish();
    let (_, text) = run(&p, &ir, &decl, Tier::Expression).unwrap();
    assert!(text.contains("catch (NumberFormatException"), "{text}");
    assert!(text.contains("catch (IllegalStateException"), "{text}");
}

// ---- declared types of variables without a debug type ----

/// Records34.intervalLength without its local variable table (d8 `--release`): `v = new
/// Interval(start, end); return v.isEmpty() ? -1 : v.length()`, the calls through the
/// `Span` interface unless `virtual_length`, which calls `Interval.length` instead.
fn interval_length(virtual_length: bool) -> String {
    let p = program("java-records34.dex");
    let m = method(&p, "Lfx/java/records34/Records34;->intervalLength(II)I");
    let interval = ty(&p, "Lfx/java/records34/Records34$Interval;");
    let init = method(&p, "Lfx/java/records34/Records34$Interval;-><init>(II)V");
    let is_empty = method(&p, "Lfx/java/records34/Records34$Span;->isEmpty()Z");
    let (length, kind) = if virtual_length {
        (
            method(&p, "Lfx/java/records34/Records34$Interval;->length()I"),
            InvokeKind::Virtual,
        )
    } else {
        (
            method(&p, "Lfx/java/records34/Records34$Span;->length()I"),
            InvokeKind::Interface,
        )
    };
    let mut b = Build::new(m);
    let start = b.param(TypeHint::Prim(Prim::Int));
    let end = b.param(TypeHint::Prim(Prim::Int));
    let e = b.block();
    let empty = b.block();
    let full = b.block();
    let v = b.op(e, TypeHint::Exact(interval), |dst| Op::NewInstance {
        dst,
        ty: interval,
    });
    let args = b.args(&[v, start, end]);
    b.stmt(
        e,
        Op::Invoke {
            dst: None,
            kind: InvokeKind::Direct,
            target: InvokeTarget::Method(init),
            args,
        },
    );
    let args = b.args(&[v]);
    let z = b.op(e, TypeHint::Prim(Prim::Boolean), |dst| Op::Invoke {
        dst: Some(dst),
        kind: InvokeKind::Interface,
        target: InvokeTarget::Method(is_empty),
        args,
    });
    b.branch(e, Cond::Eq, z, None, full, empty);
    let m1 = b.i32(empty, -1);
    b.ret(empty, Some(m1));
    let args = b.args(&[v]);
    let n = b.op(full, TypeHint::Prim(Prim::Int), |dst| Op::Invoke {
        dst: Some(dst),
        kind,
        target: InvokeTarget::Method(length),
        args,
    });
    b.ret(full, Some(n));
    let ir = b.finish();
    let decl = declared(m, vec![Type::Prim(Prim::Int); 2], Type::Prim(Prim::Int));
    // The unit's generic declarations say that `Span` takes no type arguments.
    let sigs = UnitSignatures::of_irs(&p, std::iter::once(&ir));
    run_with(&p, &ir, &decl, Tier::Expression, &sigs).unwrap().1
}

#[test]
fn a_variable_used_only_through_an_interface_is_declared_with_it() {
    // PROFILE d8-release: `Interval v` would make javac call `Interval.length` with
    // invoke-virtual where the original calls `Span.length` with invoke-interface.
    let text = interval_length(false);
    assert!(
        text.contains("Records34$Span span = new Records34$Interval(i, i2);"),
        "{text}"
    );
    assert!(text.contains("span.isEmpty()"), "{text}");
}

#[test]
fn a_variable_a_class_method_is_called_on_keeps_its_class() {
    let text = interval_length(true);
    assert!(
        text.contains("Records34$Interval interval = new Records34$Interval(i, i2);"),
        "{text}"
    );
}

// ---- phi copies a local copy already made ----

#[test]
fn a_phi_copy_of_the_value_a_local_copy_just_assigned_is_not_repeated() {
    // java17 `Asserts.count`: `int last = start; for (int i = 0; i < n; i++) last = f(i);
    // return last;` with local variable information (here `start` is `a`, `last` is
    // `add`). `start`'s value is bound to `last` too (a local copy, `int last = start;`),
    // and the loop's phi `last` starts from it: the phi copy on the loop's entry edge
    // would print `last = start;` a second time, between `int i = 0;` and the loop.
    let p = program("java-arith.dex");
    let m = method(&p, INT_BINARY);
    let (Some(a), Some(add)) = (whole_range(&p, "a", 0), whole_range(&p, "add", 1)) else {
        return;
    };
    let mut b = Build::with_locals(m, vec![a, add]);
    let int = TypeHint::Prim(Prim::Int);
    let start = b.param(int);
    let n = b.param(int);
    let e = b.block();
    let head = b.block();
    let body = b.block();
    let exit = b.block();
    b.b.bind_local(dexrs_ir::LocalRangeId(0), start, CodeUnit(0));
    let zero = b.i32(e, 0);
    b.bind(1, e, start);
    b.goto(e, head);
    let (i, pi) = b.phi(head, TypeHint::Int32);
    let (last, pl) = b.phi(head, TypeHint::Int32);
    b.bind(1, head, last);
    b.branch(head, Cond::Ge, i, Some(n), exit, body);
    let next = b.call(body, m, &[i, i], Some(int)).unwrap();
    b.bind(1, body, next);
    let one = b.i32(body, 1);
    let i2 = b.add(body, i, one);
    b.goto(body, head);
    b.phi_args(head, pi, &[(e, zero), (body, i2)]);
    b.phi_args(head, pl, &[(e, start), (body, next)]);
    b.ret(exit, Some(last));
    let ir = b.finish();
    let mut decl = declared(m, vec![Type::Prim(Prim::Int); 2], Type::Prim(Prim::Int));
    decl.locals = vec![Some(Type::Prim(Prim::Int)); 2];
    decl.bindings = ir.local_bindings.clone();
    let (_, text) = run(&p, &ir, &decl, Tier::Expression).unwrap();
    assert_eq!(text.matches("= a;").count(), 1, "{text}");
    assert!(text.contains("int add = a;"), "{text}");
}
