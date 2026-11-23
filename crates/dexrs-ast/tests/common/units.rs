//! Hand-built units covering every construct the Java printer handles. They are valid Java
//! (the javac test compiles them) and their printed form is pinned by golden files.

use dexrs_ast::{
    Case, CaseLabel, CatchClause, ClassNesting, CtorKind, Expr, ExprKind, HiddenReason, HideKind,
    JAnnotation, JAnnotationElement, JBinOp, JClassKind, JElementValue, JEnumConstant,
    JEnumConstantNamed, JRecordComponent, JRefQualifier, JType, JTypeArg, JTypeParam,
    JTypeVarOwner, JUnOp, LabelId, LambdaBody, Literal, LocalDecl, LocalRole, MemberAst, MemberKey,
    MethodKind, Stmt, Tier, TryResource, UnitAst,
};
use dexrs_ir::{InvokeKind, InvokeTarget};
use dexrs_model::{AccessFlags, MethodId};

use super::*;

fn string_ty(w: &mut World) -> JType {
    w.j("Ljava/lang/String;")
}

fn object_ty(w: &mut World) -> JType {
    w.j("Ljava/lang/Object;")
}

fn generic(w: &mut World, desc: &str, args: Vec<JType>) -> JType {
    let t = w.t(desc);
    JType::generic(t, args.into_iter().map(JTypeArg::Type).collect())
}

fn while_(cond: Expr, body: Vec<Stmt>) -> Stmt {
    Stmt::While {
        cond,
        body,
        label: None,
    }
}

fn if_(cond: Expr, then: Vec<Stmt>, else_: Vec<Stmt>) -> Stmt {
    Stmt::If { cond, then, else_ }
}

fn lt(l: Expr, r: Expr) -> Expr {
    bin(JBinOp::Lt, l, r, JType::BOOLEAN)
}

fn inc(e: Expr) -> Expr {
    let ty = e.ty.clone();
    un(JUnOp::PostInc, e, ty)
}

fn case(labels: Vec<CaseLabel>, is_default: bool, body: Vec<Stmt>) -> Case {
    Case {
        labels,
        is_default,
        body,
    }
}

/// `com.example.Basics`: statements, expressions, precedence, literals, naming.
pub fn basics(w: &mut World) -> UnitAst {
    let cls = "Lcom/example/Basics;";
    let i = JType::INT;
    let string = string_ty(w);
    let object = object_ty(w);
    let mut c = w.class(cls, PUB);
    c.superclass = Some(object.clone());

    // Fields.
    let limit = w.f(cls, "LIMIT", "I");
    c.members.push(field(
        limit,
        acc(&[PUB, STATIC, FINAL]),
        i.clone(),
        Some(int(10)),
    ));
    let total = w.f(cls, "total", "I");
    c.members.push(field(total, STATIC, i.clone(), None));
    let count = w.f(cls, "count", "I");
    c.members.push(field(count, PRIV, i.clone(), None));
    let names = w.f(cls, "NAMES", "[Ljava/lang/String;");
    let names_init = Expr::synth(
        ExprKind::ArrayLit(vec![w.string("a"), w.string("b")]),
        string.clone().array_of(),
    );
    c.members.push(field(
        names,
        acc(&[STATIC, FINAL]),
        string.clone().array_of(),
        Some(names_init),
    ));

    // static { total = 3; System.out.println(Basics.total); }
    let clinit = w.m(cls, "<clinit>", "()V");
    let mut mb = Mb::new(clinit, MethodKind::StaticInit, STATIC, JType::VOID);
    let tw = w.sfield(cls, "total", "I");
    mb.push(expr(at(assign(tw, int(3)), clinit, 0)));
    let tr = w.sfield(cls, "total", "I");
    let p = w.println(at(tr, clinit, 2), "(I)V");
    mb.push(p);
    c.members.push(mb.done());

    // public Basics() { this(1); }
    let ctor0 = w.m(cls, "<init>", "()V");
    let ctor1 = w.m(cls, "<init>", "(I)V");
    let mut mb = Mb::new(ctor0, MethodKind::Constructor, PUB, JType::VOID);
    mb.push(Stmt::CtorCall {
        kind: CtorKind::This,
        outer: None,
        ctor: Some(ctor1),
        args: vec![at(int(1), ctor0, 1)],
        implicit: false,
    });
    c.members.push(mb.done());

    // public Basics(int start) { super(); this.count = start; }
    let obj_ctor = w.m("Ljava/lang/Object;", "<init>", "()V");
    let mut mb = Mb::new(ctor1, MethodKind::Constructor, PUB, JType::VOID);
    let start = mb.param(w, i.clone(), "start");
    mb.push(Stmt::CtorCall {
        kind: CtorKind::Super,
        outer: None,
        ctor: Some(obj_ctor),
        args: vec![],
        implicit: true,
    });
    let this_ty = w.j(cls);
    let cf = w.ifield(this(&this_ty), cls, "count", "I");
    mb.push(expr(at(assign(cf, local(start, &i)), ctor1, 3)));
    c.members.push(mb.done());

    c.members.push(precedence(w, cls));
    c.members.push(literals(w, cls));
    c.members.push(control(w, cls));
    c.members.push(instance(w, cls));
    c.members.push(unused(w, cls));
    c.members.push(forever(w, cls));

    // A renamed method, called once.
    let bad = w.m(cls, "bad-name", "()I");
    w.aliases.rename_method(bad, "m12", "bad-name");
    let mut mb = Mb::new(bad, MethodKind::Static, STATIC, i.clone());
    mb.push(Stmt::Comment("a comment with */ and \\u000a inside".into()));
    let lim = w.sfield(cls, "LIMIT", "I");
    mb.push(ret(lim));
    mb.m.tier = Tier::Statement;
    mb.m.comments.push("dex-rs: reason: test".into());
    c.members.push(mb.done());

    UnitAst {
        top: c.id,
        classes: vec![c],
        kotlin: None,
    }
}

fn precedence(w: &mut World, cls: &str) -> MemberAst {
    let i = JType::INT;
    let z = JType::BOOLEAN;
    let l = JType::LONG;
    let string = string_ty(w);
    let object = object_ty(w);
    let m = w.m(cls, "precedence", "(IIJZZ)I");
    let mut mb = Mb::new(m, MethodKind::Static, acc(&[PUB, STATIC]), i.clone());
    let a = mb.param(w, i.clone(), "a");
    let b = mb.param(w, i.clone(), "b");
    let cc = mb.param(w, l.clone(), "c");
    let p = mb.param(w, z.clone(), "p");
    let q = mb.param(w, z.clone(), "q");
    let (va, vb) = (|| local(a, &JType::INT), || local(b, &JType::INT));
    // int x = (a + b) * 2 - a % b;
    let x = mb.var(w, i.clone(), Some("x"));
    let sum = bin(JBinOp::Add, va(), vb(), i.clone());
    let mul = bin(JBinOp::Mul, sum, int(2), i.clone());
    let rem = bin(JBinOp::Rem, va(), vb(), i.clone());
    mb.push(decl(
        x,
        Some(at(bin(JBinOp::Sub, mul, rem, i.clone()), m, 4)),
    ));
    // int y = a - (b - 1);
    let y = mb.var(w, i.clone(), Some("y"));
    let inner = bin(JBinOp::Sub, vb(), int(1), i.clone());
    mb.push(decl(y, Some(bin(JBinOp::Sub, va(), inner, i.clone()))));
    // int z = -(-a) + (a << b + 1);
    let zz = mb.var(w, i.clone(), Some("z"));
    let negneg = un(JUnOp::Neg, un(JUnOp::Neg, va(), i.clone()), i.clone());
    let shift = bin(
        JBinOp::Shl,
        va(),
        bin(JBinOp::Add, vb(), int(1), i.clone()),
        i.clone(),
    );
    mb.push(decl(zz, Some(bin(JBinOp::Add, negneg, shift, i.clone()))));
    // boolean r = p && (q || p); boolean s = p && q || !p;
    let r = mb.var(w, z.clone(), Some("r"));
    let qp = bin(JBinOp::CondOr, local(q, &z), local(p, &z), z.clone());
    mb.push(decl(
        r,
        Some(bin(JBinOp::CondAnd, local(p, &z), qp, z.clone())),
    ));
    let s = mb.var(w, z.clone(), Some("s"));
    let pq = bin(JBinOp::CondAnd, local(p, &z), local(q, &z), z.clone());
    let notp = un(JUnOp::Not, local(p, &z), z.clone());
    mb.push(decl(s, Some(bin(JBinOp::CondOr, pq, notp, z.clone()))));
    // int t = (a & 255) == 0 ? a >>> 1 : ~b;
    let t = mb.var(w, i.clone(), Some("t"));
    let masked = bin(JBinOp::And, va(), int(255), i.clone());
    let eq = bin(JBinOp::Eq, masked, int(0), z.clone());
    let ushr = bin(JBinOp::Ushr, va(), int(1), i.clone());
    let not = un(JUnOp::BitNot, vb(), i.clone());
    mb.push(decl(t, Some(cond(eq, ushr, not))));
    // long u = c * (long) a;
    let u = mb.var(w, l.clone(), Some("u"));
    let widened = cast(l.clone(), va());
    mb.push(decl(
        u,
        Some(bin(JBinOp::Mul, local(cc, &l), widened, l.clone())),
    ));
    // x += y; x++; --y;
    mb.push(expr(compound(local(x, &i), JBinOp::Add, local(y, &i))));
    mb.push(expr(inc(local(x, &i))));
    mb.push(expr(un(JUnOp::PreDec, local(y, &i), i.clone())));
    // Object o = (Object) (-a);  a reference cast of a negative operand needs parentheses.
    let o = mb.var(w, object.clone(), Some("o"));
    let neg = un(JUnOp::Neg, va(), i.clone());
    mb.push(decl(o, Some(cast(object.clone(), neg))));
    // String str = "v" + (a + b) + a;
    let st = mb.var(w, string.clone(), Some("str"));
    let v = w.string("v");
    let ab = bin(JBinOp::Add, va(), vb(), i.clone());
    let left = bin(JBinOp::Add, v, ab, string.clone());
    mb.push(decl(st, Some(bin(JBinOp::Add, left, va(), string.clone()))));
    // return x + y + z + (r ? 1 : 0) - (a - - b) + (int) u + (o == null ? 0 : 1) + str.length();
    let mut acc_e = bin(JBinOp::Add, local(x, &i), local(y, &i), i.clone());
    acc_e = bin(JBinOp::Add, acc_e, local(zz, &i), i.clone());
    acc_e = bin(
        JBinOp::Add,
        acc_e,
        cond(local(r, &z), int(1), int(0)),
        i.clone(),
    );
    let minus_neg = bin(
        JBinOp::Sub,
        va(),
        un(JUnOp::Neg, vb(), i.clone()),
        i.clone(),
    );
    acc_e = bin(JBinOp::Sub, acc_e, minus_neg, i.clone());
    acc_e = bin(
        JBinOp::Add,
        acc_e,
        cond(local(s, &z), int(2), int(-3)),
        i.clone(),
    );
    acc_e = bin(JBinOp::Add, acc_e, local(t, &i), i.clone());
    acc_e = bin(JBinOp::Add, acc_e, cast(i.clone(), local(u, &l)), i.clone());
    let isnull = bin(JBinOp::Eq, local(o, &object), null(), z.clone());
    acc_e = bin(JBinOp::Add, acc_e, cond(isnull, int(0), int(1)), i.clone());
    let len = w.call(
        InvokeKind::Virtual,
        Some(local(st, &string)),
        "Ljava/lang/String;",
        "length",
        "()I",
        vec![],
    );
    acc_e = bin(JBinOp::Add, acc_e, len, i.clone());
    mb.push(ret(at(acc_e, m, 0x20)));
    mb.done()
}

fn literals(w: &mut World, cls: &str) -> MemberAst {
    let m = w.m(cls, "literals", "()V");
    let mut mb = Mb::new(m, MethodKind::Static, acc(&[PUB, STATIC]), JType::VOID);
    let string = string_ty(w);
    let cases: Vec<(JType, Literal)> = vec![
        (JType::CHAR, Literal::Char(u16::from(b'a'))),
        (JType::CHAR, Literal::Char(u16::from(b'\n'))),
        (JType::CHAR, Literal::Char(u16::from(b'\''))),
        (JType::CHAR, Literal::Char(0)),
        (JType::CHAR, Literal::Char(0xD800)),
        (JType::CHAR, Literal::Char(0xE9)),
        (JType::BYTE, Literal::Byte(-5)),
        (JType::BYTE, Literal::Byte(i8::MIN)),
        (JType::SHORT, Literal::Short(i16::MAX)),
        (JType::SHORT, Literal::Short(300)),
        (JType::INT, Literal::Int(i32::MIN)),
        (JType::INT, Literal::Int(-2_147_483_647)),
        (JType::LONG, Literal::Long(i64::MIN)),
        (JType::LONG, Literal::Long(-42)),
        (JType::FLOAT, Literal::float(1.5)),
        (JType::FLOAT, Literal::float(f32::NAN)),
        (JType::FLOAT, Literal::float(-f32::MAX)),
        (JType::FLOAT, Literal::float(1e-40)),
        (JType::DOUBLE, Literal::double(-0.0)),
        (JType::DOUBLE, Literal::double(1e300)),
        (JType::DOUBLE, Literal::double(f64::NEG_INFINITY)),
        (JType::DOUBLE, Literal::double(f64::from_bits(1))),
        (JType::DOUBLE, Literal::double(0.1)),
        (JType::BOOLEAN, Literal::Bool(false)),
        (
            string.clone(),
            Literal::string("tab\t\"quote\" \\ é 😀 \u{202e} \u{0}"),
        ),
        (
            string.clone(),
            Literal::Str(dexrs_ast::JString::from_utf16(vec![0xD83D, 0x41])),
        ),
        (string.clone(), Literal::string("\\u0041 is not an escape")),
        (string, Literal::Null),
    ];
    for (k, (ty, l)) in cases.into_iter().enumerate() {
        let v = mb.var(w, ty.clone(), Some(&format!("v{k}")));
        mb.push(decl(v, Some(lit(l, ty))));
    }
    mb.done()
}

#[allow(clippy::too_many_lines)]
fn control(w: &mut World, cls: &str) -> MemberAst {
    let i = JType::INT;
    let z = JType::BOOLEAN;
    let string = string_ty(w);
    let m = w.m(cls, "control", "(ILjava/lang/String;C)I");
    let mut mb = Mb::new(m, MethodKind::Static, acc(&[PUB, STATIC]), i.clone());
    let n = mb.param(w, i.clone(), "n");
    let key = mb.param(w, string.clone(), "key");
    let ch = mb.param(w, JType::CHAR, "ch");
    let sum = mb.var(w, i.clone(), Some("sum"));
    let vs = || local(sum, &JType::INT);
    let vn = || local(n, &JType::INT);
    mb.push(decl(sum, Some(int(0))));

    // label0: for (int i = 0; i < n; i++) { for (int j = 0; j < i; j++) { .. } }
    let l0 = LabelId(0);
    let iv = mb.var(w, i.clone(), Some("i"));
    let jv = mb.var(w, i.clone(), Some("j"));
    let prod = bin(JBinOp::Mul, local(iv, &i), local(jv, &i), i.clone());
    let inner = Stmt::For {
        init: vec![decl(jv, Some(int(0)))],
        cond: Some(lt(local(jv, &i), local(iv, &i))),
        update: vec![inc(local(jv, &i))],
        body: vec![
            if_(
                bin(JBinOp::Eq, local(jv, &i), int(3), z.clone()),
                vec![Stmt::Continue(Some(l0))],
                vec![],
            ),
            if_(
                bin(JBinOp::Gt, prod, int(50), z.clone()),
                vec![Stmt::Break(Some(l0))],
                vec![],
            ),
            expr(compound(vs(), JBinOp::Add, local(jv, &i))),
        ],
        label: None,
    };
    mb.push(Stmt::For {
        init: vec![decl(iv, Some(int(0)))],
        cond: Some(lt(local(iv, &i), vn())),
        update: vec![inc(local(iv, &i))],
        body: vec![inner],
        label: Some(l0),
    });
    // A for whose variable is used after the loop: declared before it.
    let k = mb.var(w, i.clone(), Some("k"));
    mb.push(Stmt::For {
        init: vec![decl(k, Some(int(0)))],
        cond: Some(lt(local(k, &i), vn())),
        update: vec![inc(local(k, &i))],
        body: vec![expr(inc(vs()))],
        label: None,
    });
    mb.push(expr(compound(vs(), JBinOp::Add, local(k, &i))));
    // A sibling loop reusing the name `i` (the first loop's scope has ended).
    let i2 = mb.var(w, i.clone(), Some("i"));
    mb.push(Stmt::For {
        init: vec![decl(i2, Some(int(0)))],
        cond: Some(lt(local(i2, &i), int(2))),
        update: vec![inc(local(i2, &i))],
        body: vec![expr(compound(vs(), JBinOp::Sub, local(i2, &i)))],
        label: None,
    });
    // while (sum > 100) { sum /= 2; }  do { sum--; } while (sum > 1000);
    mb.push(while_(
        bin(JBinOp::Gt, vs(), int(100), z.clone()),
        vec![expr(compound(vs(), JBinOp::Div, int(2)))],
    ));
    mb.push(Stmt::DoWhile {
        body: vec![expr(un(JUnOp::PostDec, vs(), i.clone()))],
        cond: bin(JBinOp::Gt, vs(), int(1000), z.clone()),
        label: None,
    });
    // Arrays.
    let ia = i.clone().array_of();
    let arr = mb.var(w, ia.clone(), Some("arr"));
    mb.push(decl(
        arr,
        Some(Expr::synth(
            ExprKind::NewArray {
                ty: ia.clone(),
                dims: vec![vn()],
                init: None,
            },
            ia.clone(),
        )),
    ));
    let grid_ty = ia.clone().array_of();
    let grid = mb.var(w, grid_ty.clone(), Some("grid"));
    mb.push(decl(
        grid,
        Some(Expr::synth(
            ExprKind::NewArray {
                ty: grid_ty.clone(),
                dims: vec![int(2)],
                init: None,
            },
            grid_ty.clone(),
        )),
    ));
    let init = mb.var(w, ia.clone(), Some("init"));
    mb.push(decl(
        init,
        Some(Expr::synth(
            ExprKind::NewArray {
                ty: ia.clone(),
                dims: vec![],
                init: Some(vec![int(1), int(2), int(3)]),
            },
            ia.clone(),
        )),
    ));
    let v = mb.var(w, i.clone(), Some("v"));
    mb.push(Stmt::ForEach {
        var: v,
        iter: local(init, &ia),
        body: vec![expr(compound(vs(), JBinOp::Add, local(v, &i)))],
        label: None,
    });
    let len = Expr::synth(ExprKind::ArrayLength(Box::new(local(arr, &ia))), i.clone());
    mb.push(expr(assign(index(local(arr, &ia), int(0)), len)));
    let row = index(local(grid, &grid_ty), int(0));
    mb.push(expr(assign(row, local(arr, &ia))));
    // switch (n) with grouped labels, a braced group and a default.
    let local_v = mb.var(w, i.clone(), Some("local"));
    mb.push(Stmt::Switch {
        subject: vn(),
        cases: vec![
            case(
                vec![
                    CaseLabel::Lit(Literal::Int(1)),
                    CaseLabel::Lit(Literal::Int(2)),
                ],
                false,
                vec![expr(inc(vs())), Stmt::Break(None)],
            ),
            case(
                vec![CaseLabel::Lit(Literal::Int(3))],
                false,
                vec![
                    decl(local_v, Some(bin(JBinOp::Mul, vn(), int(2), i.clone()))),
                    expr(compound(vs(), JBinOp::Add, local(local_v, &i))),
                    Stmt::Break(None),
                ],
            ),
            case(
                vec![],
                true,
                vec![expr(un(JUnOp::PostDec, vs(), i.clone()))],
            ),
        ],
    });
    // switch on a String; a return then a dropped break.
    mb.push(Stmt::Switch {
        subject: local(key, &string),
        cases: vec![
            case(
                vec![CaseLabel::Lit(Literal::string("a"))],
                false,
                vec![ret(int(1)), Stmt::Break(None)],
            ),
            case(
                vec![CaseLabel::Lit(Literal::string("b"))],
                false,
                vec![expr(assign(vs(), int(2))), Stmt::Break(None)],
            ),
            case(vec![], true, vec![Stmt::Break(None)]),
        ],
    });
    // switch on a char: int labels print as characters.
    mb.push(Stmt::Switch {
        subject: local(ch, &JType::CHAR),
        cases: vec![case(
            vec![CaseLabel::Lit(Literal::Int(i32::from(b'x')))],
            false,
            vec![expr(inc(vs())), Stmt::Break(None)],
        )],
    });
    // while (true) { if (sum > 5) break; sum++; }
    mb.push(while_(
        boolean(true),
        vec![
            if_(
                bin(JBinOp::Gt, vs(), int(5), z.clone()),
                vec![Stmt::Break(None)],
                vec![],
            ),
            expr(inc(vs())),
        ],
    ));
    // synchronized (Basics.class) { sum++; }
    let class_lit = Expr::synth(ExprKind::ClassLit(w.j(cls)), w.j("Ljava/lang/Class;"));
    mb.push(Stmt::Synchronized {
        lock: class_lit,
        body: vec![expr(inc(vs()))],
    });
    // try { sum = Integer.parseInt(key); } catch (NFE | NPE e) { sum = -1; } finally { sum++; }
    let parse = w.call(
        InvokeKind::Static,
        None,
        "Ljava/lang/Integer;",
        "parseInt",
        "(Ljava/lang/String;)I",
        vec![local(key, &string)],
    );
    let nfe = w.j("Ljava/lang/NumberFormatException;");
    let npe = w.j("Ljava/lang/NullPointerException;");
    let e1 = mb.var(w, nfe.clone(), None);
    mb.push(Stmt::Try {
        resources: vec![],
        body: vec![expr(assign(vs(), parse))],
        catches: vec![CatchClause {
            types: vec![nfe, npe],
            param: e1,
            body: vec![expr(assign(vs(), int(-1)))],
        }],
        finally: Some(vec![expr(inc(vs()))]),
    });
    // try (StringReader r = new StringReader(key)) { sum += r.read(); }
    // catch (IOException e) { throw new IllegalStateException(e); }
    let reader_ty = w.j("Ljava/io/StringReader;");
    let rd = mb.var(w, reader_ty.clone(), None);
    let new_reader = w.new_obj(
        "Ljava/io/StringReader;",
        "(Ljava/lang/String;)V",
        vec![local(key, &string)],
    );
    let read = w.call(
        InvokeKind::Virtual,
        Some(local(rd, &reader_ty)),
        "Ljava/io/StringReader;",
        "read",
        "()I",
        vec![],
    );
    let ioe = w.j("Ljava/io/IOException;");
    let e2 = mb.var(w, ioe.clone(), None);
    let ise = w.new_obj(
        "Ljava/lang/IllegalStateException;",
        "(Ljava/lang/Throwable;)V",
        vec![local(e2, &ioe)],
    );
    mb.push(Stmt::Try {
        resources: vec![TryResource {
            local: rd,
            init: Some(new_reader),
        }],
        body: vec![expr(compound(vs(), JBinOp::Add, read))],
        catches: vec![CatchClause {
            types: vec![ioe],
            param: e2,
            body: vec![Stmt::Throw(ise)],
        }],
        finally: None,
    });
    mb.push(ret(vs()));
    // Unreachable after the return: not printed.
    mb.push(expr(inc(vs())));
    mb.done()
}

fn instance(w: &mut World, cls: &str) -> MemberAst {
    let i = JType::INT;
    let this_ty = w.j(cls);
    let m = w.m(cls, "instance", "()I");
    let mut mb = Mb::new(m, MethodKind::Instance, PUB, i.clone());
    // int count = this.count;  (the local may shadow the field: it is read as this.count)
    let count = mb.var(w, i.clone(), Some("count"));
    let f = w.ifield(this(&this_ty), cls, "count", "I");
    mb.push(decl(count, Some(f)));
    // total++;  (a static field of this class, by its simple name)
    let total = w.sfield(cls, "total", "I");
    mb.push(expr(inc(total)));
    // this.count = count + LIMIT;
    let lim = w.sfield(cls, "LIMIT", "I");
    let target = w.ifield(this(&this_ty), cls, "count", "I");
    mb.push(expr(assign(
        target,
        bin(JBinOp::Add, local(count, &i), lim, i.clone()),
    )));
    // An instance call on this to a method of the class prints unqualified.
    let call = w.call(
        InvokeKind::Virtual,
        Some(this(&this_ty)),
        cls,
        "instance",
        "()I",
        vec![],
    );
    let total = mb.var(w, i.clone(), Some("total"));
    mb.push(decl(total, Some(call)));
    // `assert c : m;` (JLS §14.10).
    mb.push(Stmt::Assert {
        cond: bin(JBinOp::Ge, local(count, &i), int(0), JType::BOOLEAN),
        message: Some(lit(
            Literal::Str(dexrs_ast::JString::from("negative")),
            string_ty(w),
        )),
    });
    mb.push(ret(local(count, &i)));
    mb.done()
}

fn unused(w: &mut World, cls: &str) -> MemberAst {
    let m = w.m(cls, "unused", "([I)V");
    let mut mb = Mb::new(m, MethodKind::Static, STATIC, JType::VOID);
    let ia = JType::INT.array_of();
    let a = mb.param(w, ia.clone(), "a");
    // `a.length;` is not a statement: it prints as a fresh declaration.
    let len = Expr::synth(ExprKind::ArrayLength(Box::new(local(a, &ia))), JType::INT);
    mb.push(expr(len));
    let len2 = Expr::synth(ExprKind::ArrayLength(Box::new(local(a, &ia))), JType::INT);
    mb.push(expr(len2));
    mb.done()
}

fn forever(w: &mut World, cls: &str) -> MemberAst {
    let m = w.m(cls, "forever", "()V");
    let mut mb = Mb::new(m, MethodKind::Instance, AccessFlags::NONE, JType::VOID);
    mb.push(while_(boolean(true), vec![]));
    // Unreachable: dropped.
    mb.push(Stmt::Return(None));
    mb.done()
}

/// `com.example.Shapes`: generics, nested, inner, anonymous and local classes, lambdas,
/// method references, interface default methods and `Iface.super`.
#[allow(clippy::too_many_lines)]
pub fn shapes(w: &mut World) -> UnitAst {
    let cls = "Lcom/example/Shapes;";
    let named = "Lcom/example/Shapes$Named;";
    let square = "Lcom/example/Shapes$Square;";
    let inner = "Lcom/example/Shapes$Inner;";
    let anon = "Lcom/example/Shapes$1;";
    let local_c = "Lcom/example/Shapes$1Local;";
    w.nest(named, cls, "Named");
    w.nest(square, cls, "Square");
    w.nest(inner, cls, "Inner");
    w.local_class(anon, cls, "1", ClassNesting::Anonymous);
    w.local_class(local_c, cls, "Local", ClassNesting::Local);
    let shapes_t = w.t(cls);
    let named_t = w.t(named);
    let object = object_ty(w);
    let string = string_ty(w);
    let i = JType::INT;
    let d = JType::DOUBLE;

    // public abstract class Shapes<T extends Comparable<T>> implements Comparable<Shapes<T>>
    let mut c = w.class(cls, acc(&[PUB, AccessFlags::ABSTRACT]));
    let tvar = JType::TypeVar {
        owner: JTypeVarOwner::Class(shapes_t),
        index: 0,
        name: "T".into(),
    };
    let comparable_t = generic(w, "Ljava/lang/Comparable;", vec![tvar.clone()]);
    c.type_params = vec![JTypeParam {
        name: "T".into(),
        bounds: vec![comparable_t],
    }];
    c.superclass = Some(object.clone());
    let shapes_of_t = generic(w, cls, vec![tvar.clone()]);
    let comparable_shapes = generic(w, "Ljava/lang/Comparable;", vec![shapes_of_t.clone()]);
    c.interfaces = vec![comparable_shapes];

    // protected final List<T> items = new ArrayList<T>();
    let list_t = generic(w, "Ljava/util/List;", vec![tvar.clone()]);
    let items = w.f(cls, "items", "Ljava/util/List;");
    let mut new_list = w.new_obj("Ljava/util/ArrayList;", "()V", vec![]);
    let al = w.t("Ljava/util/ArrayList;");
    if let ExprKind::New { ty, .. } = &mut new_list.kind {
        *ty = JType::generic(al, vec![JTypeArg::Type(tvar.clone())]);
    }
    c.members.push(field(
        items,
        acc(&[AccessFlags::PROTECTED, FINAL]),
        list_t.clone(),
        Some(new_list),
    ));

    // A constructor with an implicit super().
    let ctor = w.m(cls, "<init>", "()V");
    let obj_ctor = w.m("Ljava/lang/Object;", "<init>", "()V");
    let mut mb = Mb::new(ctor, MethodKind::Constructor, PUB, JType::VOID);
    mb.push(Stmt::CtorCall {
        kind: CtorKind::Super,
        outer: None,
        ctor: Some(obj_ctor),
        args: vec![],
        implicit: true,
    });
    c.members.push(mb.done());

    // public abstract double area();
    let area = w.m(cls, "area", "()D");
    c.members.push(
        Mb::new(
            area,
            MethodKind::Instance,
            acc(&[PUB, AccessFlags::ABSTRACT]),
            d.clone(),
        )
        .done(),
    );

    // public int compareTo(Shapes<T> other) { return Double.compare(this.area(), other.area()); }
    let cmp = w.m(cls, "compareTo", "(Lcom/example/Shapes;)I");
    let mut mb = Mb::new(cmp, MethodKind::Instance, PUB, i.clone());
    let other = mb.param(w, shapes_of_t.clone(), "other");
    let this_ty = shapes_of_t.clone();
    let a1 = w.call(
        InvokeKind::Virtual,
        Some(this(&this_ty)),
        cls,
        "area",
        "()D",
        vec![],
    );
    let a2 = w.call(
        InvokeKind::Virtual,
        Some(local(other, &shapes_of_t)),
        cls,
        "area",
        "()D",
        vec![],
    );
    let dc = w.call(
        InvokeKind::Static,
        None,
        "Ljava/lang/Double;",
        "compare",
        "(DD)I",
        vec![a1, a2],
    );
    mb.push(ret(dc));
    c.members.push(mb.done());

    // public static <E extends Number & Comparable<E>> E first(List<? extends E> list)
    let first = w.m(cls, "first", "(Ljava/util/List;)Ljava/lang/Number;");
    let evar = JType::TypeVar {
        owner: JTypeVarOwner::Method(first),
        index: 0,
        name: "E".into(),
    };
    let number = w.j("Ljava/lang/Number;");
    let comparable_e = generic(w, "Ljava/lang/Comparable;", vec![evar.clone()]);
    let mut mb = Mb::new(first, MethodKind::Static, acc(&[PUB, STATIC]), evar.clone());
    mb.m.type_params = vec![JTypeParam {
        name: "E".into(),
        bounds: vec![number, comparable_e],
    }];
    let list_t_id = w.t("Ljava/util/List;");
    let list_ext_e = JType::generic(list_t_id, vec![JTypeArg::Extends(evar.clone())]);
    let lp = mb.param(w, list_ext_e.clone(), "list");
    let mut get = w.call(
        InvokeKind::Interface,
        Some(local(lp, &list_ext_e)),
        "Ljava/util/List;",
        "get",
        "(I)Ljava/lang/Object;",
        vec![int(0)],
    );
    get.ty = evar.clone();
    mb.push(ret(get));
    c.members.push(mb.done());

    // interface Named { String name(); default String describe() { return "named " + name(); } }
    let mut nc = w.class(
        named,
        acc(&[AccessFlags::INTERFACE, AccessFlags::ABSTRACT, STATIC]),
    );
    let name_m = w.m(named, "name", "()Ljava/lang/String;");
    nc.members.push(
        Mb::new(
            name_m,
            MethodKind::Instance,
            acc(&[PUB, AccessFlags::ABSTRACT]),
            string.clone(),
        )
        .done(),
    );
    let describe = w.m(named, "describe", "()Ljava/lang/String;");
    let mut mb = Mb::new(describe, MethodKind::Instance, PUB, string.clone());
    let named_ty = w.j(named);
    let call_name = w.call(
        InvokeKind::Interface,
        Some(this(&named_ty)),
        named,
        "name",
        "()Ljava/lang/String;",
        vec![],
    );
    let prefix = w.string("named ");
    mb.push(ret(bin(JBinOp::Add, prefix, call_name, string.clone())));
    nc.members.push(mb.done());
    c.members.push(MemberAst::Class(nc.id));

    // static final class Square extends Shapes<Integer> implements Named
    let mut sc = w.class(square, acc(&[STATIC, FINAL]));
    let integer = w.j("Ljava/lang/Integer;");
    sc.superclass = Some(generic(w, cls, vec![integer]));
    sc.interfaces = vec![JType::class(named_t)];
    let side = w.f(square, "side", "D");
    sc.members
        .push(field(side, acc(&[PRIV, FINAL]), d.clone(), None));
    let sq_ctor = w.m(square, "<init>", "(D)V");
    let mut mb = Mb::new(
        sq_ctor,
        MethodKind::Constructor,
        AccessFlags::NONE,
        JType::VOID,
    );
    let sp = mb.param(w, d.clone(), "side");
    mb.push(Stmt::CtorCall {
        kind: CtorKind::Super,
        outer: None,
        ctor: Some(ctor),
        args: vec![],
        implicit: true,
    });
    let sq_ty = w.j(square);
    let sf = w.ifield(this(&sq_ty), square, "side", "D");
    mb.push(expr(assign(sf, local(sp, &d))));
    sc.members.push(mb.done());
    let sq_area = w.m(square, "area", "()D");
    let mut mb = Mb::new(sq_area, MethodKind::Instance, PUB, d.clone());
    let s1 = w.ifield(this(&sq_ty), square, "side", "D");
    let s2 = w.ifield(this(&sq_ty), square, "side", "D");
    mb.push(ret(bin(JBinOp::Mul, s1, s2, d.clone())));
    sc.members.push(mb.done());
    let sq_name = w.m(square, "name", "()Ljava/lang/String;");
    let mut mb = Mb::new(sq_name, MethodKind::Instance, PUB, string.clone());
    let lit_sq = w.string("square");
    mb.push(ret(lit_sq));
    sc.members.push(mb.done());
    // public String describe() { return Named.super.describe() + "!"; }
    let sq_desc = w.m(square, "describe", "()Ljava/lang/String;");
    let mut mb = Mb::new(sq_desc, MethodKind::Instance, PUB, string.clone());
    let sup = Expr::synth(ExprKind::Super, named_ty.clone());
    let sup_call = w.call(
        InvokeKind::Super,
        Some(sup),
        named,
        "describe",
        "()Ljava/lang/String;",
        vec![],
    );
    let bang = w.string("!");
    mb.push(ret(bin(JBinOp::Add, sup_call, bang, string.clone())));
    sc.members.push(mb.done());
    c.members.push(MemberAst::Class(sc.id));

    // class Inner { int size() { return Shapes.this.items.size(); } }
    let mut ic = w.class(inner, AccessFlags::NONE);
    ic.superclass = Some(object.clone());
    let size = w.m(inner, "size", "()I");
    let mut mb = Mb::new(size, MethodKind::Instance, AccessFlags::NONE, i.clone());
    let outer_this = Expr::synth(ExprKind::OuterThis(shapes_t), shapes_of_t.clone());
    let items_f = w.ifield(outer_this, cls, "items", "Ljava/util/List;");
    let size_call = w.call(
        InvokeKind::Interface,
        Some(items_f),
        "Ljava/util/List;",
        "size",
        "()I",
        vec![],
    );
    mb.push(ret(size_call));
    ic.members.push(mb.done());
    c.members.push(MemberAst::Class(ic.id));

    // public Runnable task(final int n) { .. lambdas, references, anonymous and local class .. }
    let runnable = w.j("Ljava/lang/Runnable;");
    let task = w.m(cls, "task", "(I)Ljava/lang/Runnable;");
    let lambda0 = w.m(cls, "lambda$task$0", "(I)V");
    let mut mb = Mb::new(task, MethodKind::Instance, PUB, runnable.clone());
    let n = mb.param(w, i.clone(), "n");
    if let Some(dn) = mb.m.body.local_mut(n) {
        dn.is_final = true;
    }
    let base = mb.var(w, i.clone(), Some("base"));
    mb.push(decl(
        base,
        Some(bin(JBinOp::Add, local(n, &i), int(1), i.clone())),
    ));
    // Runnable r = () -> System.out.println(base);
    let r = mb.var(w, runnable.clone(), Some("r"));
    let pr = w.println(at(local(base, &i), lambda0, 2), "(I)V");
    let Stmt::Expr(pr_e) = pr else { unreachable!() };
    let lam = Expr::synth(
        ExprKind::Lambda {
            params: vec![],
            typed_params: false,
            body: LambdaBody::Expr(Box::new(pr_e)),
            origin: dexrs_ast::LambdaOrigin::Impl(dexrs_model::MethodId(0)),
        },
        runnable.clone(),
    );
    mb.push(decl(r, Some(at(lam, task, 6))));
    // Function<Integer, Integer> f = x -> { int y = x + base; return y; };
    let integer = w.j("Ljava/lang/Integer;");
    let fn_ii = generic(
        w,
        "Ljava/util/function/Function;",
        vec![integer.clone(), integer.clone()],
    );
    let f = mb.var(w, fn_ii.clone(), Some("f"));
    let x = mb.var(w, integer.clone(), Some("x"));
    let y = mb.var(w, i.clone(), Some("y"));
    let block = vec![
        decl(
            y,
            Some(bin(
                JBinOp::Add,
                local(x, &integer),
                local(base, &i),
                i.clone(),
            )),
        ),
        ret(local(y, &i)),
    ];
    let lam2 = Expr::synth(
        ExprKind::Lambda {
            params: vec![x],
            typed_params: false,
            body: LambdaBody::Block(block),
            origin: dexrs_ast::LambdaOrigin::Impl(dexrs_model::MethodId(0)),
        },
        fn_ii,
    );
    mb.push(decl(f, Some(lam2)));
    // Function<String, Integer> len = String::length;
    let fn_si = generic(
        w,
        "Ljava/util/function/Function;",
        vec![string.clone(), integer.clone()],
    );
    let len = mb.var(w, fn_si.clone(), Some("len"));
    let length = w.m("Ljava/lang/String;", "length", "()I");
    mb.push(decl(
        len,
        Some(Expr::synth(
            ExprKind::MethodRef {
                qualifier: JRefQualifier::Type(string.clone()),
                method: Some(length),
                type_args: vec![],
            },
            fn_si,
        )),
    ));
    // Supplier<List<String>> s = ArrayList::new;
    let list_s = generic(w, "Ljava/util/List;", vec![string.clone()]);
    let sup_ls = generic(w, "Ljava/util/function/Supplier;", vec![list_s]);
    let sv = mb.var(w, sup_ls.clone(), Some("s"));
    let al_ctor = w.m("Ljava/util/ArrayList;", "<init>", "()V");
    let al_ty = w.j("Ljava/util/ArrayList;");
    mb.push(decl(
        sv,
        Some(Expr::synth(
            ExprKind::MethodRef {
                qualifier: JRefQualifier::Type(al_ty),
                method: Some(al_ctor),
                type_args: vec![],
            },
            sup_ls,
        )),
    ));
    // IntFunction<String[]> mk = String[]::new;
    let int_fn = generic(
        w,
        "Ljava/util/function/IntFunction;",
        vec![string.clone().array_of()],
    );
    let mk = mb.var(w, int_fn.clone(), Some("mk"));
    mb.push(decl(
        mk,
        Some(Expr::synth(
            ExprKind::MethodRef {
                qualifier: JRefQualifier::Type(string.clone().array_of()),
                method: None,
                type_args: vec![],
            },
            int_fn,
        )),
    ));
    // Function<Object, String> ts = String::valueOf;  and a bound reference this::toString
    let supplier_s = generic(w, "Ljava/util/function/Supplier;", vec![string.clone()]);
    let ts = mb.var(w, supplier_s.clone(), Some("ts"));
    let to_string = w.m("Ljava/lang/Object;", "toString", "()Ljava/lang/String;");
    mb.push(decl(
        ts,
        Some(Expr::synth(
            ExprKind::MethodRef {
                qualifier: JRefQualifier::Expr(Box::new(this(&shapes_of_t))),
                method: Some(to_string),
                type_args: vec![],
            },
            supplier_s,
        )),
    ));
    // Runnable anon = new Runnable() { public void run() { System.out.println(n); } };
    let mut ac = w.class(anon, AccessFlags::NONE);
    ac.superclass = Some(object.clone());
    ac.interfaces = vec![runnable.clone()];
    ac.hidden = Some(HiddenReason::new(HideKind::Anonymous));
    let run_a = w.m(anon, "run", "()V");
    let mut amb = Mb::new(run_a, MethodKind::Instance, PUB, JType::VOID);
    let cap = amb
        .m
        .body
        .add_local(LocalDecl {
            name_hint: None,
            ty: i.clone(),
            values: vec![],
            is_final: false,
            role: LocalRole::Captured(n),
            origin: None,
            kotlin: None,
        })
        .unwrap();
    let pa = w.println(local(cap, &i), "(I)V");
    amb.push(pa);
    ac.members.push(amb.done());
    let an = mb.var(w, runnable.clone(), Some("anon"));
    let new_anon = Expr::synth(
        ExprKind::New {
            outer: None,
            ty: runnable.clone(),
            ctor: None,
            args: vec![],
            body: Some(ac.id),
        },
        runnable.clone(),
    );
    mb.push(decl(an, Some(new_anon)));
    // class Local implements Runnable { public void run() { System.out.println(base); } }
    let mut lc = w.class(local_c, AccessFlags::NONE);
    lc.superclass = Some(object.clone());
    lc.interfaces = vec![runnable.clone()];
    let run_l = w.m(local_c, "run", "()V");
    let mut lmb = Mb::new(run_l, MethodKind::Instance, PUB, JType::VOID);
    let cap2 = lmb
        .m
        .body
        .add_local(LocalDecl {
            name_hint: None,
            ty: i.clone(),
            values: vec![],
            is_final: false,
            role: LocalRole::Captured(base),
            origin: None,
            kotlin: None,
        })
        .unwrap();
    let pl = w.println(local(cap2, &i), "(I)V");
    lmb.push(pl);
    lc.members.push(lmb.done());
    mb.push(Stmt::LocalClass(lc.id));
    // Map.Entry<String, Integer> e = Map.entry("a", 1);
    let entry_ty = generic(
        w,
        "Ljava/util/Map$Entry;",
        vec![string.clone(), integer.clone()],
    );
    let e = mb.var(w, entry_ty.clone(), Some("e"));
    let lit_a = w.string("a");
    let boxed = w.call(
        InvokeKind::Static,
        None,
        "Ljava/lang/Integer;",
        "valueOf",
        "(I)Ljava/lang/Integer;",
        vec![int(1)],
    );
    let mut entry_call = w.call(
        InvokeKind::Static,
        None,
        "Ljava/util/Map;",
        "entry",
        "(Ljava/lang/Object;Ljava/lang/Object;)Ljava/util/Map$Entry;",
        vec![lit_a, boxed],
    );
    entry_call.ty = entry_ty;
    mb.push(decl(e, Some(entry_call)));
    let local_ty = w.j(local_c);
    let new_local = w.new_obj(local_c, "()V", vec![]);
    let _ = local_ty;
    mb.push(ret(new_local));
    c.members.push(mb.done());

    // The lambda's implementation method, hidden and absorbed by task.
    let mut hidden = Mb::new(
        lambda0,
        MethodKind::Static,
        acc(&[PRIV, STATIC, AccessFlags::SYNTHETIC]),
        JType::VOID,
    );
    hidden.m.hidden = Some(HiddenReason::absorbed(
        HideKind::Lambda,
        MemberKey::Method(task),
    ));
    c.members.push(hidden.done());

    UnitAst {
        top: c.id,
        classes: vec![c, nc, sc, ic, ac, lc],
        kotlin: None,
    }
}

/// `com.example.Kinds`: an enum with constant bodies, a record, an annotation type with
/// defaults, annotations with every element kind, a sealed interface, an enum switch.
#[allow(clippy::too_many_lines)]
pub fn kinds(w: &mut World) -> UnitAst {
    let cls = "Lcom/example/Kinds;";
    let tag = "Lcom/example/Kinds$Tag;";
    let color = "Lcom/example/Kinds$Color;";
    let green = "Lcom/example/Kinds$Color$1;";
    let point = "Lcom/example/Kinds$Point;";
    let shape = "Lcom/example/Kinds$Shape;";
    let circle = "Lcom/example/Kinds$Circle;";
    let rect = "Lcom/example/Kinds$Rect;";
    for (d, s) in [
        (tag, "Tag"),
        (color, "Color"),
        (point, "Point"),
        (shape, "Shape"),
        (circle, "Circle"),
        (rect, "Rect"),
    ] {
        w.nest(d, cls, s);
    }
    w.local_class(green, color, "1", ClassNesting::Anonymous);
    let object = object_ty(w);
    let string = string_ty(w);
    let i = JType::INT;

    let mut c = w.class(cls, acc(&[PUB, FINAL]));
    c.superclass = Some(object.clone());

    // @Retention(RetentionPolicy.RUNTIME) @Target({ElementType.TYPE, ElementType.METHOD})
    // @interface Tag { String value() default "x"; int[] nums() default {1, 2};
    //                  Class<?> type() default Object.class; ElementType kind() default ElementType.FIELD; }
    let retention = w.t("Ljava/lang/annotation/Retention;");
    let target = w.t("Ljava/lang/annotation/Target;");
    let runtime = w.f(
        "Ljava/lang/annotation/RetentionPolicy;",
        "RUNTIME",
        "Ljava/lang/annotation/RetentionPolicy;",
    );
    let et = "Ljava/lang/annotation/ElementType;";
    let et_type = w.f(et, "TYPE", et);
    let et_method = w.f(et, "METHOD", et);
    let et_field = w.f(et, "FIELD", et);
    let mut tc = w.class(
        tag,
        acc(&[
            AccessFlags::INTERFACE,
            AccessFlags::ANNOTATION,
            AccessFlags::ABSTRACT,
            STATIC,
        ]),
    );
    tc.annotations = vec![
        JAnnotation {
            ty: retention,
            elements: vec![JAnnotationElement {
                name: "value".into(),
                method: None,
                value: JElementValue::Enum(runtime),
            }],
        },
        JAnnotation {
            ty: target,
            elements: vec![JAnnotationElement {
                name: "value".into(),
                method: None,
                value: JElementValue::Array(vec![
                    JElementValue::Enum(et_type),
                    JElementValue::Enum(et_method),
                ]),
            }],
        },
    ];
    let elements: Vec<(&str, &str, JType, JElementValue)> = vec![
        (
            "value",
            "()Ljava/lang/String;",
            string.clone(),
            JElementValue::Lit(Literal::string("x")),
        ),
        (
            "nums",
            "()[I",
            i.clone().array_of(),
            JElementValue::Array(vec![
                JElementValue::Lit(Literal::Int(1)),
                JElementValue::Lit(Literal::Int(2)),
            ]),
        ),
        (
            "type",
            "()Ljava/lang/Class;",
            {
                let class_t = w.t("Ljava/lang/Class;");
                JType::generic(class_t, vec![JTypeArg::Any])
            },
            JElementValue::Class(object.clone()),
        ),
        (
            "kind",
            "()Ljava/lang/annotation/ElementType;",
            w.j(et),
            JElementValue::Enum(et_field),
        ),
        (
            "weight",
            "()F",
            JType::FLOAT,
            JElementValue::Lit(Literal::float(0.5)),
        ),
    ];
    let mut tag_methods = Vec::new();
    for (name, proto, ty, default) in elements {
        let m = w.m(tag, name, proto);
        tag_methods.push(m);
        let mut mb = Mb::new(
            m,
            MethodKind::Instance,
            acc(&[PUB, AccessFlags::ABSTRACT]),
            ty,
        );
        mb.m.default_value = Some(default);
        tc.members.push(mb.done());
    }
    c.members.push(MemberAst::Class(tc.id));
    let tag_t = w.t(tag);

    // enum Color { RED("r"), GREEN("g") { String code() { return "G"; } }, BLUE("b"); .. }
    let mut ec = w.class(color, acc(&[STATIC, FINAL, AccessFlags::ENUM]));
    let enum_t = w.t("Ljava/lang/Enum;");
    let color_t = w.t(color);
    ec.superclass = Some(JType::generic(
        enum_t,
        vec![JTypeArg::Type(JType::class(color_t))],
    ));
    let mut gc = w.class(green, acc(&[FINAL, AccessFlags::ENUM]));
    gc.superclass = Some(JType::class(color_t));
    gc.hidden = Some(HiddenReason::new(HideKind::Anonymous));
    let gcode = w.m(green, "code", "()Ljava/lang/String;");
    let mut mb = Mb::new(
        gcode,
        MethodKind::Instance,
        AccessFlags::NONE,
        string.clone(),
    );
    let lit_g = w.string("G");
    mb.push(ret(lit_g));
    gc.members.push(mb.done());
    for (name, arg, body) in [
        ("RED", "r", None),
        ("GREEN", "g", Some(gc.id)),
        ("BLUE", "b", None),
    ] {
        let f = w.f(color, name, color);
        let a = w.string(arg);
        ec.enum_constants.push(JEnumConstant {
            field: f,
            args: vec![a],
            body,
            locals: vec![],
            annotations: vec![],
            comments: vec![],
        });
    }
    // AMBER, between GREEN and BLUE, has no field (R8 removed it: nothing reads it).
    let a = w.string("a");
    ec.named_enum_constants.push((
        2,
        JEnumConstantNamed {
            name: "AMBER".into(),
            args: vec![a],
            body: None,
            locals: vec![],
            annotations: vec![],
            comments: vec![],
        },
    ));
    let cfield = w.f(color, "c", "Ljava/lang/String;");
    ec.members
        .push(field(cfield, acc(&[PRIV, FINAL]), string.clone(), None));
    let ector = w.m(color, "<init>", "(Ljava/lang/String;ILjava/lang/String;)V");
    let enum_ctor = w.m("Ljava/lang/Enum;", "<init>", "(Ljava/lang/String;I)V");
    let mut mb = Mb::new(ector, MethodKind::Constructor, PRIV, JType::VOID);
    let cp = mb.param(w, string.clone(), "c");
    mb.push(Stmt::CtorCall {
        kind: CtorKind::Super,
        outer: None,
        ctor: Some(enum_ctor),
        args: vec![],
        implicit: true,
    });
    let color_ty = w.j(color);
    let cf = w.ifield(this(&color_ty), color, "c", "Ljava/lang/String;");
    mb.push(expr(assign(cf, local(cp, &string))));
    ec.members.push(mb.done());
    let code = w.m(color, "code", "()Ljava/lang/String;");
    let mut mb = Mb::new(
        code,
        MethodKind::Instance,
        AccessFlags::NONE,
        string.clone(),
    );
    let cf = w.ifield(this(&color_ty), color, "c", "Ljava/lang/String;");
    mb.push(ret(cf));
    ec.members.push(mb.done());
    c.members.push(MemberAst::Class(ec.id));

    // record Point(int x, int y) implements Comparable<Point> { public int compareTo(Point o) .. }
    let mut rc = w.class(point, acc(&[STATIC, FINAL]));
    rc.kind = JClassKind::Record;
    let point_t = w.t(point);
    let record_t = w.j("Ljava/lang/Record;");
    rc.superclass = Some(record_t);
    rc.interfaces = vec![generic(
        w,
        "Ljava/lang/Comparable;",
        vec![JType::class(point_t)],
    )];
    let px = w.f(point, "x", "I");
    let py = w.f(point, "y", "I");
    for f in [px, py] {
        rc.record_components.push(JRecordComponent {
            field: f,
            ty: i.clone(),
            varargs: false,
            annotations: vec![],
        });
        let mut fa = dexrs_ast::FieldAst::new(f, acc(&[PRIV, FINAL]), i.clone());
        fa.hidden = Some(HiddenReason::new(HideKind::RecordSupport));
        rc.members.push(MemberAst::Field(fa));
    }
    let pcmp = w.m(point, "compareTo", "(Lcom/example/Kinds$Point;)I");
    let mut mb = Mb::new(pcmp, MethodKind::Instance, PUB, i.clone());
    let point_ty = w.j(point);
    let o = mb.param(w, point_ty.clone(), "o");
    let a = w.ifield(this(&point_ty), point, "x", "I");
    let b = w.ifield(local(o, &point_ty), point, "x", "I");
    let ic = w.call(
        InvokeKind::Static,
        None,
        "Ljava/lang/Integer;",
        "compare",
        "(II)I",
        vec![a, b],
    );
    mb.push(ret(ic));
    rc.members.push(mb.done());
    c.members.push(MemberAst::Class(rc.id));

    // sealed interface Shape permits Circle, Rect {}  final class Circle; non-sealed class Rect
    let mut shc = w.class(
        shape,
        acc(&[AccessFlags::INTERFACE, AccessFlags::ABSTRACT, STATIC]),
    );
    let circle_t = w.j(circle);
    let rect_t = w.j(rect);
    shc.permits = vec![circle_t, rect_t];
    let shape_t = w.j(shape);
    let mut cc = w.class(circle, acc(&[STATIC, FINAL]));
    cc.superclass = Some(object.clone());
    cc.interfaces = vec![shape_t.clone()];
    let mut rcl = w.class(rect, STATIC);
    rcl.superclass = Some(object.clone());
    rcl.interfaces = vec![shape_t];
    rcl.non_sealed = true;
    c.members.push(MemberAst::Class(shc.id));
    c.members.push(MemberAst::Class(cc.id));
    c.members.push(MemberAst::Class(rcl.id));

    // @Tag(value = "m", nums = {3}) static int use(@Tag Color c) { switch (c) { .. } }
    let use_m = w.m(cls, "use", "(Lcom/example/Kinds$Color;)I");
    let mut mb = Mb::new(use_m, MethodKind::Static, STATIC, i.clone());
    mb.m.annotations = vec![JAnnotation {
        ty: tag_t,
        elements: vec![
            JAnnotationElement {
                name: "value".into(),
                method: tag_methods.first().copied(),
                value: JElementValue::Lit(Literal::string("m")),
            },
            JAnnotationElement {
                name: "nums".into(),
                method: tag_methods.get(1).copied(),
                value: JElementValue::Array(vec![JElementValue::Lit(Literal::Int(3))]),
            },
            JAnnotationElement {
                name: "type".into(),
                method: tag_methods.get(2).copied(),
                value: JElementValue::Class(JType::INT.array_of()),
            },
        ],
    }];
    let cp = mb.param(w, color_ty.clone(), "c");
    let red = w.f(color, "RED", color);
    let green_f = w.f(color, "GREEN", color);
    mb.push(Stmt::Switch {
        subject: local(cp, &color_ty),
        cases: vec![
            case(vec![CaseLabel::Enum(red)], false, vec![ret(int(1))]),
            case(vec![CaseLabel::Enum(green_f)], false, vec![ret(int(2))]),
            case(vec![], true, vec![ret(int(0))]),
        ],
    });
    c.members.push(mb.done());

    // @Tag("only") static void single() {}
    let single = w.m(cls, "single", "()V");
    let mut mb = Mb::new(single, MethodKind::Static, STATIC, JType::VOID);
    mb.m.annotations = vec![JAnnotation {
        ty: tag_t,
        elements: vec![JAnnotationElement {
            name: "value".into(),
            method: None,
            value: JElementValue::Lit(Literal::string("only")),
        }],
    }];
    c.members.push(mb.done());

    UnitAst {
        top: c.id,
        classes: vec![c, tc, ec, gc, rc, shc, cc, rcl],
        kotlin: None,
    }
}

/// `com.example.Names`: import conflicts, hidden `java.lang` names, obscuring fields, local
/// name collisions.
pub fn names(w: &mut World) -> UnitAst {
    let cls = "Lcom/example/Names;";
    let string_nested = "Lcom/example/Names$String;";
    w.nest(string_nested, cls, "String");
    let object = object_ty(w);
    let jstring = string_ty(w);
    let mut c = w.class(cls, PUB);
    c.superclass = Some(object.clone());

    // A member class named String hides java.lang.String in the whole unit.
    let mut sc = w.class(string_nested, STATIC);
    sc.superclass = Some(object.clone());
    c.members.push(MemberAst::Class(sc.id));
    let names_t = w.t(cls);
    w.env.add_member_type(names_t, "String");

    // A field named System obscures the class System in expressions.
    let sys = w.f(cls, "System", "I");
    c.members.push(field(sys, STATIC, JType::INT, None));

    // java.util.List and java.awt.List: one imported, the other qualified.
    let m = w.m(
        cls,
        "lists",
        "(Ljava/util/List;Ljava/awt/List;)Ljava/lang/String;",
    );
    let mut mb = Mb::new(m, MethodKind::Static, STATIC, jstring.clone());
    let ul = w.j("Ljava/util/List;");
    let al = w.j("Ljava/awt/List;");
    let a = mb.param(w, ul.clone(), "a");
    let b = mb.param(w, al.clone(), "b");
    // Two locals hinted `str`, one in a nested scope: renamed apart.
    let s1 = mb.var(w, jstring.clone(), Some("str"));
    let s2 = mb.var(w, jstring.clone(), Some("str"));
    let lit = w.string("x");
    mb.push(decl(s1, Some(lit)));
    let ts = w.call(
        InvokeKind::Virtual,
        Some(local(a, &ul)),
        "Ljava/lang/Object;",
        "toString",
        "()Ljava/lang/String;",
        vec![],
    );
    mb.push(Stmt::Nested(vec![decl(s2, Some(ts)), {
        let out = w.sfield("Ljava/lang/System;", "out", "Ljava/io/PrintStream;");
        let println = w.call(
            InvokeKind::Virtual,
            Some(out),
            "Ljava/io/PrintStream;",
            "println",
            "(Ljava/lang/String;)V",
            vec![local(s2, &jstring)],
        );
        expr(println)
    }]));
    // An unhinted local of type java.awt.List is named from the type.
    let l3 = mb.var(w, al.clone(), None);
    mb.push(decl(l3, Some(local(b, &al))));
    mb.push(ret(local(s1, &jstring)));
    c.members.push(mb.done());

    UnitAst {
        top: c.id,
        classes: vec![c, sc],
        kotlin: None,
    }
}

/// `com.example.Scopes`: name resolution the printer must get right: member types named in
/// a class's own header, a field obscuring a member type in expressions, a local class
/// shadowing a member type, `Outer.super` calls, methods named `yield`, compound
/// assignments in a static initialiser before the fields' declarations, and a local
/// declared again in a sibling scope.
#[allow(clippy::too_many_lines)]
pub fn scopes(w: &mut World) -> UnitAst {
    let cls = "Lcom/example/Scopes;";
    let holder = "Lcom/example/Scopes$Holder;";
    let key = "Lcom/example/Scopes$Key;";
    let g = "Lcom/example/Scopes$G;";
    let g_inner = "Lcom/example/Scopes$G$Inner;";
    let adapter = "Lcom/example/Scopes$Adapter;";
    let vh = "Lcom/example/Scopes$Adapter$VH;";
    let a = "Lcom/example/Scopes$a;";
    let x_member = "Lcom/example/Scopes$X;";
    let x_local = "Lcom/example/Scopes$1X;";
    let inner = "Lcom/example/Scopes$In;";
    for (d, o, n) in [
        (holder, cls, "Holder"),
        (key, cls, "Key"),
        (g, cls, "G"),
        (g_inner, g, "Inner"),
        (adapter, cls, "Adapter"),
        (vh, adapter, "VH"),
        (a, cls, "a"),
        (x_member, cls, "X"),
        (inner, cls, "In"),
    ] {
        w.nest(d, o, n);
    }
    w.local_class(x_local, cls, "X", ClassNesting::Local);
    let scopes_t = w.t(cls);
    for n in ["Holder", "Key", "G", "Adapter", "a", "X", "In"] {
        w.env.add_member_type(scopes_t, n);
    }
    let g_t = w.t(g);
    w.env.add_member_type(g_t, "Inner");
    let adapter_t = w.t(adapter);
    w.env.add_member_type(adapter_t, "VH");
    let object = object_ty(w);
    let string = string_ty(w);

    // public class Scopes extends ArrayList<Scopes.Holder> implements Comparable<Scopes.Key>
    let mut c = w.class(cls, PUB);
    let holder_t = w.j(holder);
    let key_t = w.j(key);
    c.superclass = Some(generic(w, "Ljava/util/ArrayList;", vec![holder_t]));
    c.interfaces = vec![generic(w, "Ljava/lang/Comparable;", vec![key_t.clone()])];
    let member = |w: &mut World, desc: &str, access: AccessFlags| {
        let mut k = w.class(desc, access);
        k.superclass = Some(object_ty(w));
        k
    };

    // static { Scopes.x++; Scopes.y += 2; z = 3; } before the fields it touches.
    let clinit = w.m(cls, "<clinit>", "()V");
    let mut mb = Mb::new(clinit, MethodKind::StaticInit, STATIC, JType::VOID);
    let x_f = w.sfield(cls, "x", "I");
    let y_f = w.sfield(cls, "y", "I");
    let z_f = w.sfield(cls, "z", "I");
    mb.push(expr(inc(x_f)));
    mb.push(expr(compound(y_f, JBinOp::Add, int(2))));
    mb.push(expr(assign(z_f, int(3))));
    c.members.push(mb.done());
    let x_id = w.f(cls, "x", "I");
    let y_id = w.f(cls, "y", "I");
    let z_id = w.f(cls, "z", "I");
    c.members
        .push(field(x_id, STATIC, JType::INT, Some(int(1))));
    c.members.push(field(y_id, STATIC, JType::INT, None));
    c.members
        .push(field(z_id, acc(&[STATIC, FINAL]), JType::INT, None));

    // String a; next to the member class a, which expressions reach through a cast.
    let a_field = w.f(cls, "a", "Ljava/lang/String;");
    c.members
        .push(field(a_field, AccessFlags::NONE, string.clone(), None));
    let mut ac = member(w, a, STATIC);
    let am = w.m(a, "m", "()I");
    let mut mb = Mb::new(am, MethodKind::Static, STATIC, JType::INT);
    mb.push(ret(int(1)));
    ac.members.push(mb.done());
    let af = w.f(a, "f", "I");
    ac.members.push(field(af, STATIC, JType::INT, None));
    c.members.push(MemberAst::Class(ac.id));
    let use_a = w.m(cls, "useA", "()I");
    let mut mb = Mb::new(use_a, MethodKind::Instance, AccessFlags::NONE, JType::INT);
    let call_m = w.call(InvokeKind::Static, None, a, "m", "()I", vec![]);
    let read_f = w.sfield(a, "f", "I");
    mb.push(ret(bin(JBinOp::Add, call_m, read_f, JType::INT)));
    c.members.push(mb.done());

    // public int compareTo(Key k) { return 0; }
    let hc = member(w, holder, STATIC);
    let kc = member(w, key, STATIC);
    c.members.push(MemberAst::Class(hc.id));
    c.members.push(MemberAst::Class(kc.id));
    let cmp = w.m(cls, "compareTo", "(Lcom/example/Scopes$Key;)I");
    let mut mb = Mb::new(cmp, MethodKind::Instance, PUB, JType::INT);
    mb.param(w, key_t, "k");
    mb.push(ret(int(0)));
    c.members.push(mb.done());

    // static class G<T extends G.Inner> { static class Inner {} }
    let mut gc = member(w, g, STATIC);
    let gic = member(w, g_inner, STATIC);
    let g_inner_t = w.j(g_inner);
    gc.type_params = vec![JTypeParam {
        name: "T".into(),
        bounds: vec![g_inner_t],
    }];
    gc.members.push(MemberAst::Class(gic.id));
    c.members.push(MemberAst::Class(gc.id));

    // static class Adapter extends ArrayList<Adapter.VH> { static class VH {} }
    let mut adc = w.class(adapter, STATIC);
    let vh_t = w.j(vh);
    adc.superclass = Some(generic(w, "Ljava/util/ArrayList;", vec![vh_t]));
    let vhc = member(w, vh, STATIC);
    adc.members.push(MemberAst::Class(vhc.id));
    c.members.push(MemberAst::Class(adc.id));

    // static class X {}, shadowed by a local class X: static Object shadow() { class X {}
    // return new Scopes.X(); }
    let xc = member(w, x_member, STATIC);
    c.members.push(MemberAst::Class(xc.id));
    let xl = member(w, x_local, AccessFlags::NONE);
    let shadow = w.m(cls, "shadow", "()Ljava/lang/Object;");
    let mut mb = Mb::new(shadow, MethodKind::Static, STATIC, object.clone());
    mb.push(Stmt::LocalClass(xl.id));
    let new_x = w.new_obj(x_member, "()V", vec![]);
    mb.push(ret(new_x));
    c.members.push(mb.done());

    // class In { String s() { return Scopes.super.toString(); } }
    let mut ic = member(w, inner, AccessFlags::NONE);
    let s_m = w.m(inner, "s", "()Ljava/lang/String;");
    let mut mb = Mb::new(s_m, MethodKind::Instance, AccessFlags::NONE, string.clone());
    let outer_super = Expr::synth(ExprKind::OuterSuper(scopes_t), object.clone());
    let sup = w.call(
        InvokeKind::Super,
        Some(outer_super),
        "Ljava/util/AbstractCollection;",
        "toString",
        "()Ljava/lang/String;",
        vec![],
    );
    mb.push(ret(sup));
    ic.members.push(mb.done());
    c.members.push(MemberAst::Class(ic.id));

    // void yield(int v) {} static void yield(String s) {}
    // void callYield() { this.yield(1); Scopes.yield("s"); }
    let y1 = w.m(cls, "yield", "(I)V");
    let mut mb = Mb::new(y1, MethodKind::Instance, AccessFlags::NONE, JType::VOID);
    mb.param(w, JType::INT, "v");
    c.members.push(mb.done());
    let y2 = w.m(cls, "yield", "(Ljava/lang/String;)V");
    let mut mb = Mb::new(y2, MethodKind::Static, STATIC, JType::VOID);
    mb.param(w, string.clone(), "s");
    c.members.push(mb.done());
    let cy = w.m(cls, "callYield", "()V");
    let mut mb = Mb::new(cy, MethodKind::Instance, AccessFlags::NONE, JType::VOID);
    let this_t = w.j(cls);
    let c1 = w.call(
        InvokeKind::Virtual,
        Some(this(&this_t)),
        cls,
        "yield",
        "(I)V",
        vec![int(1)],
    );
    let lit_s = w.string("s");
    let c2 = w.call(
        InvokeKind::Static,
        None,
        cls,
        "yield",
        "(Ljava/lang/String;)V",
        vec![lit_s],
    );
    mb.push(expr(c1));
    mb.push(expr(c2));
    c.members.push(mb.done());

    // static int twice() { { int v = 1; } int v2 = 2; { int v = 3; v2 += v; } return v2; }
    // The two declarations of v are one local; the local between them, also hinted `v`,
    // must not take its name.
    let tw = w.m(cls, "twice", "()I");
    let mut mb = Mb::new(tw, MethodKind::Static, STATIC, JType::INT);
    let v = mb.var(w, JType::INT, Some("v"));
    let v2 = mb.var(w, JType::INT, Some("v"));
    mb.push(Stmt::Nested(vec![decl(v, Some(int(1)))]));
    mb.push(decl(v2, Some(int(2))));
    mb.push(Stmt::Nested(vec![
        decl(v, Some(int(3))),
        expr(compound(
            local(v2, &JType::INT),
            JBinOp::Add,
            local(v, &JType::INT),
        )),
    ]));
    mb.push(ret(local(v2, &JType::INT)));
    c.members.push(mb.done());

    UnitAst {
        top: c.id,
        classes: vec![c, ac, hc, kc, gc, gic, adc, vhc, xc, xl, ic],
        kotlin: None,
    }
}

/// `com.example.Broken`: deliberate javac errors at known provenance, after non-ASCII text.
pub struct Broken {
    pub unit: UnitAst,
    /// For each error: the member javac's diagnostic must be attributed to, and the
    /// provenance of the innermost expression at its position (`None` for a declaration
    /// error).
    pub expect: Vec<(MemberKey, Option<dexrs_ast::Provenance>)>,
}

pub fn broken(w: &mut World) -> Broken {
    let cls = "Lcom/example/Broken;";
    let object = object_ty(w);
    let string = string_ty(w);
    let mut c = w.class(cls, PUB);
    c.superclass = Some(object);
    let mut expect = Vec::new();

    // static final String F = "é😀é" + Broken.missing1();
    let clinit = w.m(cls, "<clinit>", "()V");
    let f = w.f(cls, "F", "Ljava/lang/String;");
    let missing1 = w.call(InvokeKind::Static, None, cls, "missing1", "()I", vec![]);
    let missing1 = at(missing1, clinit, 2);
    let pre = w.string("é😀é");
    let init = bin(JBinOp::Add, pre, missing1, string.clone());
    c.members.push(field(
        f,
        acc(&[STATIC, FINAL]),
        string.clone(),
        Some(at(init, clinit, 4)),
    ));
    expect.push((
        MemberKey::Method(clinit),
        Some(dexrs_ast::Provenance {
            method: clinit,
            at: dexrs_model::CodeUnit(2),
        }),
    ));

    // void a() { String s = "日本語😀" + "😀".noSuch(); }
    let a = w.m(cls, "a", "()V");
    let mut mb = Mb::new(a, MethodKind::Instance, AccessFlags::NONE, JType::VOID);
    let s = mb.var(w, string.clone(), Some("s"));
    let emoji = w.string("😀");
    let no_such = w.call(
        InvokeKind::Virtual,
        Some(emoji),
        "Ljava/lang/String;",
        "noSuch",
        "()I",
        vec![],
    );
    let no_such = at(no_such, a, 5);
    let pre = w.string("日本語😀");
    mb.push(decl(
        s,
        Some(at(bin(JBinOp::Add, pre, no_such, string.clone()), a, 7)),
    ));
    c.members.push(mb.done());
    expect.push((
        MemberKey::Method(a),
        Some(dexrs_ast::Provenance {
            method: a,
            at: dexrs_model::CodeUnit(5),
        }),
    ));

    // void b() { Runnable r = () -> Broken.missing2(); }  the lambda body comes from a hidden
    // implementation method absorbed by b.
    let b = w.m(cls, "b", "()V");
    let lam_m = w.m(cls, "lambda$b$0", "()V");
    let runnable = w.j("Ljava/lang/Runnable;");
    let mut mb = Mb::new(b, MethodKind::Instance, AccessFlags::NONE, JType::VOID);
    let r = mb.var(w, runnable.clone(), Some("r"));
    let missing2 = w.call(InvokeKind::Static, None, cls, "missing2", "()V", vec![]);
    let missing2 = at(missing2, lam_m, 0);
    let lam = Expr::synth(
        ExprKind::Lambda {
            params: vec![],
            typed_params: false,
            body: LambdaBody::Expr(Box::new(missing2)),
            origin: dexrs_ast::LambdaOrigin::Impl(dexrs_model::MethodId(0)),
        },
        runnable,
    );
    mb.push(decl(r, Some(at(lam, b, 1))));
    c.members.push(mb.done());
    let mut hidden = Mb::new(lam_m, MethodKind::Static, acc(&[PRIV, STATIC]), JType::VOID);
    hidden.m.hidden = Some(HiddenReason::absorbed(
        HideKind::Lambda,
        MemberKey::Method(b),
    ));
    c.members.push(hidden.done());
    expect.push((
        MemberKey::Method(b),
        Some(dexrs_ast::Provenance {
            method: lam_m,
            at: dexrs_model::CodeUnit(0),
        }),
    ));

    // void c(NoSuchType x) {}  a declaration error.
    let cm = w.m(cls, "c", "(Lcom/example/NoSuchType;)V");
    let mut mb = Mb::new(cm, MethodKind::Instance, AccessFlags::NONE, JType::VOID);
    let nst = w.j("Lcom/example/NoSuchType;");
    mb.param(w, nst, "x");
    c.members.push(mb.done());
    expect.push((MemberKey::Method(cm), None));

    Broken {
        unit: UnitAst {
            top: c.id,
            classes: vec![c],
            kotlin: None,
        },
        expect,
    }
}

/// Every valid unit, built in one world.
/// `fx.java.java17.Records` with the record `Range(int lo, int hi)` of the `java17` fixture
/// set (`fixtures/src/java/java17/Records.java`): a canonical constructor that rejects
/// `lo > hi`, and `length()`. With `compact` the constructor is the compact one of the
/// source; without, it is the explicit canonical constructor the decompiler printed before
/// the records pass marked it (the same body followed by the component stores). Its
/// parameters have no name hints, as in a build without debug information: the printer
/// names them after the components.
pub fn records(w: &mut World, compact: bool) -> UnitAst {
    let top = "Lfx/java/java17/Records;";
    let range = "Lfx/java/java17/Records$Range;";
    let i = JType::INT;
    let string = string_ty(w);
    w.nest(range, top, "Range");
    let mut c = w.class(top, acc(&[PUB, FINAL]));
    let mut rc = w.class(range, acc(&[PUB, STATIC, FINAL]));
    rc.kind = JClassKind::Record;
    rc.superclass = Some(w.j("Ljava/lang/Record;"));
    let lo_f = w.f(range, "lo", "I");
    let hi_f = w.f(range, "hi", "I");
    for f in [lo_f, hi_f] {
        rc.record_components.push(JRecordComponent {
            field: f,
            ty: i.clone(),
            varargs: false,
            annotations: vec![],
        });
        let mut fa = dexrs_ast::FieldAst::new(f, acc(&[PRIV, FINAL]), i.clone());
        fa.hidden = Some(HiddenReason::new(HideKind::RecordSupport));
        rc.members.push(MemberAst::Field(fa));
    }
    let ctor = w.m(range, "<init>", "(II)V");
    let mut mb = Mb::new(ctor, MethodKind::Constructor, PUB, JType::VOID);
    let mut params = Vec::new();
    for _ in 0..2 {
        let l = mb.m.body.add_local(LocalDecl::param(i.clone())).unwrap();
        mb.m.params.push(dexrs_ast::JParam {
            local: l,
            annotations: vec![],
        });
        params.push(l);
    }
    let (lo, hi) = (params[0], params[1]);
    let record_init = w.m("Ljava/lang/Record;", "<init>", "()V");
    mb.push(Stmt::CtorCall {
        kind: CtorKind::Super,
        outer: None,
        ctor: Some(record_init),
        args: vec![],
        implicit: true,
    });
    let msg = [
        w.string("lo > hi: "),
        local(lo, &i),
        w.string(" > "),
        local(hi, &i),
    ]
    .into_iter()
    .reduce(|a, b| bin(JBinOp::Add, a, b, string.clone()))
    .unwrap();
    let iae = w.new_obj(
        "Ljava/lang/IllegalArgumentException;",
        "(Ljava/lang/String;)V",
        vec![msg],
    );
    mb.push(if_(
        bin(JBinOp::Gt, local(lo, &i), local(hi, &i), JType::BOOLEAN),
        vec![Stmt::Throw(iae)],
        vec![],
    ));
    if compact {
        mb.m.compact = true;
    } else {
        let range_ty = w.j(range);
        for (f, p) in [("lo", lo), ("hi", hi)] {
            let target = w.ifield(this(&range_ty), range, f, "I");
            mb.push(expr(assign(target, local(p, &i))));
        }
    }
    rc.members.push(mb.done());
    let len = w.m(range, "length", "()I");
    let mut mb = Mb::new(len, MethodKind::Instance, PUB, i.clone());
    let range_ty = w.j(range);
    let read_hi = w.ifield(this(&range_ty), range, "hi", "I");
    let read_lo = w.ifield(this(&range_ty), range, "lo", "I");
    mb.push(ret(bin(JBinOp::Sub, read_hi, read_lo, i)));
    rc.members.push(mb.done());
    c.members.push(MemberAst::Class(rc.id));
    UnitAst {
        top: c.id,
        classes: vec![c, rc],
        kotlin: None,
    }
}

/// `record R(List<String> a, int... xs)` of package `fx.rec`, whose explicit canonical
/// constructor has the parameter types the descriptor gives, `List` and `int[]`, and is not
/// marked variable-arity: a constructor that lost its `Signature` beside fields that kept
/// theirs. Java requires the components' types and arity on its parameters.
pub fn generic_record(w: &mut World) -> UnitAst {
    let r = "Lfx/rec/R;";
    let string = string_ty(w);
    let list_of_string = generic(w, "Ljava/util/List;", vec![string]);
    let raw_list = w.j("Ljava/util/List;");
    let ints = JType::INT.array_of();
    let mut rc = w.class(r, acc(&[PUB, FINAL]));
    rc.kind = JClassKind::Record;
    rc.superclass = Some(w.j("Ljava/lang/Record;"));
    let a_f = w.f(r, "a", "Ljava/util/List;");
    let xs_f = w.f(r, "xs", "[I");
    for (f, ty, varargs) in [(a_f, &list_of_string, false), (xs_f, &ints, true)] {
        rc.record_components.push(JRecordComponent {
            field: f,
            ty: ty.clone(),
            varargs,
            annotations: vec![],
        });
        let mut fa = dexrs_ast::FieldAst::new(f, acc(&[PRIV, FINAL]), ty.clone());
        fa.hidden = Some(HiddenReason::new(HideKind::RecordSupport));
        rc.members.push(MemberAst::Field(fa));
    }
    let ctor = w.m(r, "<init>", "(Ljava/util/List;[I)V");
    let mut mb = Mb::new(ctor, MethodKind::Constructor, PUB, JType::VOID);
    let mut params = Vec::new();
    for ty in [&raw_list, &ints] {
        let l = mb.m.body.add_local(LocalDecl::param(ty.clone())).unwrap();
        mb.m.params.push(dexrs_ast::JParam {
            local: l,
            annotations: vec![],
        });
        params.push((l, ty.clone()));
    }
    let record_init = w.m("Ljava/lang/Record;", "<init>", "()V");
    mb.push(Stmt::CtorCall {
        kind: CtorKind::Super,
        outer: None,
        ctor: Some(record_init),
        args: vec![],
        implicit: true,
    });
    let r_ty = w.j(r);
    for ((f, desc), (l, ty)) in [("a", "Ljava/util/List;"), ("xs", "[I")]
        .into_iter()
        .zip(params)
    {
        let target = w.ifield(this(&r_ty), r, f, desc);
        mb.push(expr(assign(target, local(l, &ty))));
    }
    rc.members.push(mb.done());
    UnitAst {
        top: rc.id,
        classes: vec![rc],
        kotlin: None,
    }
}

pub fn all(w: &mut World) -> Vec<(&'static str, UnitAst)> {
    vec![
        ("Basics", basics(w)),
        ("Shapes", shapes(w)),
        ("Kinds", kinds(w)),
        ("Names", names(w)),
        ("Scopes", scopes(w)),
    ]
}

#[allow(dead_code)]
fn unused_imports(_: MethodId, _: InvokeTarget) {}
