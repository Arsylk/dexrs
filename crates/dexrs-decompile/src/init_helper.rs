//! The class-initialisation helper (`docs/STRUCTURE.md` §2 step 5).
//!
//! R8 removes a constructor call it proves always throws, or whose object nothing uses,
//! and keeps the `new-instance` for its class-initialisation effect. The structurer prints
//! such an allocation exactly, as a call of a synthesised helper with the class literal,
//! `dexrs$init(X.class)` ([`ExprKind::SynthCall`] naming the class whose code holds it),
//! and finish declares the helper in that class, once:
//!
//! ```text
//! private static void dexrs$init(Class<?> c) {
//!     try {
//!         Class.forName(c.getName(), true, c.getClassLoader());
//!     } catch (ClassNotFoundException e) {
//!         throw new NoClassDefFoundError(e.getMessage());
//!     }
//! }
//! ```
//!
//! [`declare`] runs in every finish round after the class-level fallbacks, hiding and
//! placement: it declares the helper in every class of the unit that a printed body (a
//! method, a field initialiser, an enum constant's arguments or another synthesised
//! method) names in such a call, its cause the first member holding one, and removes it
//! from every class no printed body names any more (a caller dropped to a stub), so a
//! rebuilt unit keeps or drops it the same way.
//!
//! The helper's body names `Class.forName(String, boolean, ClassLoader)`,
//! `Class.getName()`, `Class.getClassLoader()`, `getMessage()` (of `Throwable` or a
//! superclass of `ClassNotFoundException` below it), `ClassNotFoundException` and
//! `NoClassDefFoundError`. The five classes are named by their `TypeId`s in the program (a
//! program that does not intern them all cannot declare it); each of the four calls uses
//! its `MethodId` when the program interns it and falls back to [`ExprKind::ExternCall`]
//! otherwise. Neither can a class of another unit, nor an
//! annotation type (which declares no method with a body). A member whose printed code then
//! calls a helper that is not declared is returned as failing, with
//! [`UNDECLARABLE`] as the reason, and drops a tier like any other failing body.

use std::collections::BTreeMap;

use dexrs_ast::{
    CatchClause, ClassAst, Expr, ExprKind, JClassKind, JParam, JType, JTypeArg, Literal, LocalDecl,
    MemberAst, MemberKey, Stmt, SynthMethodAst, UnitAst,
};
use dexrs_idioms::{printed_classes, walk};
use dexrs_ir::{InvokeKind, InvokeTarget};
use dexrs_model::{AccessFlags, ClassId, MethodId, Symbols, TypeId};

/// The helper's name.
pub(crate) const INIT: &str = "dexrs$init";

/// The reason of a member whose code calls a helper its class cannot declare.
pub(crate) const UNDECLARABLE: &str = "no Java form: class initialisation without dexrs$init";

/// The program's ids of what the helper's body names. Each of the four standard calls uses
/// its `MethodId` when the program interns it and falls back to [`ExprKind::ExternCall`]
/// otherwise, so a program that only interns the five classes still declares the helper.
#[derive(Clone, Copy, Debug)]
struct Names {
    class: TypeId,
    string: TypeId,
    loader: TypeId,
    not_found: TypeId,
    no_def: TypeId,
    no_def_ctor: Option<MethodId>,
    for_name: Option<MethodId>,
    get_name: Option<MethodId>,
    get_loader: Option<MethodId>,
    get_message: Option<MethodId>,
}

impl Names {
    /// Looks the names up in `s`; `None` when the program does not intern one of the five
    /// required classes (the four standard method ids and `NoClassDefFoundError(String)` may
    /// be missing: missing methods print as [`ExprKind::ExternCall`]).
    fn of(s: &Symbols) -> Option<Self> {
        let get_message = [
            "Ljava/lang/ClassNotFoundException;",
            "Ljava/lang/ReflectiveOperationException;",
            "Ljava/lang/Exception;",
            "Ljava/lang/Throwable;",
        ]
        .iter()
        .find_map(|c| s.lookup_method_desc(&format!("{c}->getMessage()Ljava/lang/String;")));
        Some(Self {
            class: s.lookup_type("Ljava/lang/Class;")?,
            string: s.lookup_type("Ljava/lang/String;")?,
            loader: s.lookup_type("Ljava/lang/ClassLoader;")?,
            not_found: s.lookup_type("Ljava/lang/ClassNotFoundException;")?,
            no_def: s.lookup_type("Ljava/lang/NoClassDefFoundError;")?,
            no_def_ctor: s
                .lookup_method_desc("Ljava/lang/NoClassDefFoundError;-><init>(Ljava/lang/String;)V"),
            for_name: s.lookup_method_desc(
                "Ljava/lang/Class;->forName(Ljava/lang/String;ZLjava/lang/ClassLoader;)Ljava/lang/Class;",
            ),
            get_name: s.lookup_method_desc("Ljava/lang/Class;->getName()Ljava/lang/String;"),
            get_loader: s
                .lookup_method_desc("Ljava/lang/Class;->getClassLoader()Ljava/lang/ClassLoader;"),
            get_message,
        })
    }

    /// `Class<?>`.
    fn wildcard_class(&self) -> JType {
        JType::Class {
            ty: self.class,
            args: vec![JTypeArg::Any],
            outer: None,
        }
    }
}

/// A call `recv.m(args)` (static without a receiver) returning `ty`: a normal `Call` when
/// the program interns `m`, else an `ExternCall` on `(class, name, descriptor)`.
#[allow(clippy::too_many_arguments, reason = "call target + extern fallback")]
fn call(
    recv: Option<Expr>,
    m: Option<MethodId>,
    class: TypeId,
    name: &'static str,
    descriptor: &'static str,
    kind: InvokeKind,
    args: Vec<Expr>,
    ty: JType,
) -> Expr {
    let expr_kind = match m {
        Some(m) => ExprKind::Call {
            recv: recv.map(Box::new),
            target: InvokeTarget::Method(m),
            kind,
            type_args: Vec::new(),
            args,
        },
        None => ExprKind::ExternCall {
            class,
            name: name.into(),
            descriptor: descriptor.into(),
            kind,
            recv: recv.map(Box::new),
            type_args: Vec::new(),
            args,
        },
    };
    Expr::synth(expr_kind, ty)
}

/// The helper, caused by member `cause`.
fn helper(names: &Names, symbols: &Symbols, cause: MemberKey) -> SynthMethodAst {
    let mut method = SynthMethodAst::new(
        INIT.into(),
        cause,
        AccessFlags::PRIVATE.with(AccessFlags::STATIC),
        JType::VOID,
    );
    let class_q = names.wildcard_class();
    let string = JType::class(names.string);
    let not_found = JType::class(names.not_found);
    let no_def = JType::class(names.no_def);
    let mut param = LocalDecl::param(class_q.clone());
    if let Some(name) = symbols.lookup_string("c") {
        param = param.named(name);
    }
    let mut exception = LocalDecl::var(not_found.clone());
    if let Some(name) = symbols.lookup_string("e") {
        exception = exception.named(name);
    }
    let (Some(class), Some(caught)) = (
        method.body.add_local(param),
        method.body.add_local(exception),
    ) else {
        return method;
    };
    method.params.push(JParam {
        local: class,
        annotations: Vec::new(),
    });
    let c_read = || Expr::local(class, class_q.clone());
    let load = call(
        None,
        names.for_name,
        names.class,
        "forName",
        "(Ljava/lang/String;ZLjava/lang/ClassLoader;)Ljava/lang/Class;",
        InvokeKind::Static,
        vec![
            call(
                Some(c_read()),
                names.get_name,
                names.class,
                "getName",
                "()Ljava/lang/String;",
                InvokeKind::Virtual,
                Vec::new(),
                string.clone(),
            ),
            Expr::lit(Literal::Bool(true), JType::BOOLEAN),
            call(
                Some(c_read()),
                names.get_loader,
                names.class,
                "getClassLoader",
                "()Ljava/lang/ClassLoader;",
                InvokeKind::Virtual,
                Vec::new(),
                JType::class(names.loader),
            ),
        ],
        class_q.clone(),
    );
    let message = call(
        Some(Expr::local(caught, not_found.clone())),
        names.get_message,
        names.not_found,
        "getMessage",
        "()Ljava/lang/String;",
        InvokeKind::Virtual,
        Vec::new(),
        string,
    );
    let rethrow = Expr::synth(
        ExprKind::New {
            outer: None,
            ty: no_def.clone(),
            ctor: names.no_def_ctor,
            args: vec![message],
            body: None,
        },
        no_def,
    );
    method.body.stmts = vec![Stmt::Try {
        resources: Vec::new(),
        body: vec![Stmt::Expr(load)],
        catches: vec![CatchClause {
            types: vec![not_found],
            param: caught,
            body: vec![Stmt::Throw(rethrow)],
        }],
        finally: None,
    }];
    method
}

/// A `dexrs$init` call in printed code: the class it names, the member holding it (the
/// helper's cause) and the method whose code it stands for (the one that drops a tier
/// when the helper cannot be declared).
struct Site {
    class: TypeId,
    cause: MemberKey,
    method: Option<MethodId>,
}

/// The `dexrs$init` calls of an expression tree or statement list, appended to `out`.
fn sites_in_expr(e: &Expr, holder: MemberKey, method: Option<MethodId>, out: &mut Vec<Site>) {
    walk::for_each_expr_in(e, &mut |x| push_site(x, holder, method, out));
}

fn push_site(x: &Expr, holder: MemberKey, method: Option<MethodId>, out: &mut Vec<Site>) {
    if let ExprKind::SynthCall { class, name, .. } = &x.kind {
        if &**name == INIT {
            out.push(Site {
                class: *class,
                cause: holder,
                method: method.or_else(|| x.prov.map(|p| p.method)),
            });
        }
    }
}

/// Every `dexrs$init` call the printed parts of `ast` hold, in print order of the printed
/// classes (by id) and their members.
fn sites(ast: &UnitAst) -> Vec<Site> {
    let by_id: BTreeMap<ClassId, &ClassAst> = ast.classes.iter().map(|c| (c.id, c)).collect();
    let mut out = Vec::new();
    for id in printed_classes(ast) {
        let Some(c) = by_id.get(&id) else {
            continue;
        };
        for m in &c.members {
            match m {
                MemberAst::Method(x) if x.hidden.is_none() && !x.has_no_body() => {
                    let key = MemberKey::Method(x.id);
                    walk::for_each_expr(&x.body.stmts, &mut |e| {
                        push_site(e, key, Some(x.id), &mut out);
                    });
                }
                MemberAst::Field(f) if f.hidden.is_none() => {
                    if let Some(init) = &f.init {
                        sites_in_expr(init, MemberKey::Field(f.id), None, &mut out);
                    }
                }
                MemberAst::Synth(sm) if &*sm.name != INIT => {
                    let method = match sm.cause {
                        MemberKey::Method(m) => Some(m),
                        _ => None,
                    };
                    walk::for_each_expr(&sm.body.stmts, &mut |e| {
                        push_site(e, sm.cause, method, &mut out);
                    });
                }
                MemberAst::Method(_)
                | MemberAst::Field(_)
                | MemberAst::Synth(_)
                | MemberAst::Class(_) => {}
            }
        }
        for k in c.enum_constants_in_order() {
            let owner = k.field().map_or(MemberKey::Class(c.id), MemberKey::Field);
            for a in k.args() {
                sites_in_expr(a, owner, None, &mut out);
            }
        }
    }
    out
}

/// Declares the helper in every class of `ast` that printed code names in a `dexrs$init`
/// call and removes it from every other class (see the module documentation); returns the
/// methods whose code calls a helper that cannot be declared, in order without repeats.
pub(crate) fn declare(s: &Symbols, ast: &mut UnitAst) -> Vec<MethodId> {
    let found = sites(ast);
    // The first site of each class named: the helper's cause.
    let mut needed: BTreeMap<TypeId, MemberKey> = BTreeMap::new();
    for site in &found {
        needed.entry(site.class).or_insert(site.cause);
    }
    let names = if needed.is_empty() {
        None
    } else {
        Names::of(s)
    };
    let mut declared: Vec<TypeId> = Vec::new();
    for c in &mut ast.classes {
        let cause = needed
            .get(&c.ty)
            .copied()
            .filter(|_| c.kind != JClassKind::Annotation);
        match (cause, names.as_ref()) {
            (Some(cause), Some(n)) => {
                if let Some(h) = c.synth_method_mut(INIT) {
                    h.cause = cause;
                } else {
                    c.members.push(MemberAst::Synth(helper(n, s, cause)));
                }
                declared.push(c.ty);
            }
            _ => c
                .members
                .retain(|m| !matches!(m, MemberAst::Synth(sm) if &*sm.name == INIT)),
        }
    }
    let mut failing: Vec<MethodId> = Vec::new();
    for site in found {
        if declared.contains(&site.class) {
            continue;
        }
        if let Some(m) = site.method {
            if !failing.contains(&m) {
                failing.push(m);
            }
        }
    }
    failing
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::print_stdout,
    reason = "test failures and output are the test's"
)]
mod tests {
    use std::path::PathBuf;
    use std::process::Command;

    use dexrs_ast::{MethodKind, PrintContext, Tier, print_java};
    use dexrs_container::Artifact;
    use dexrs_idioms::printed_refs;
    use dexrs_model::{Program, Role};

    use super::*;
    use crate::{DecompileOptions, decompile_unit};

    /// Runs `f` on the program of `tests/data/finish.dex` with the embedded framework.
    fn with_finish_dex(f: impl FnOnce(&Program<'_>)) {
        with_dex("finish.dex", f);
    }

    /// Runs `f` on the program of `tests/data/<name>` with the embedded framework.
    fn with_dex(name: &str, f: impl FnOnce(&Program<'_>)) {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("tests/data")
            .join(name);
        let artifact = Artifact::open(&path).unwrap();
        let entries = artifact.dex_entries().unwrap();
        let set = crate::embedded_framework().unwrap();
        let mut program = Program::new();
        program.set_framework(&set).unwrap();
        for entry in &entries {
            let dex = entry.open().unwrap();
            program
                .add_dex_with(
                    &entry.to_string(),
                    dex,
                    Role::Primary,
                    entry.is_art_loadable(),
                )
                .unwrap();
        }
        program.finish().unwrap();
        program.build_xrefs();
        f(&program);
    }

    /// `dexrs$init(ty.class)` called from inside class `ty`.
    fn init_call(program: &Program<'_>, ty: TypeId, named: TypeId) -> Stmt {
        let class = program.symbols().lookup_type("Ljava/lang/Class;").unwrap();
        let lit_ty = JType::Class {
            ty: class,
            args: vec![JTypeArg::Type(JType::class(named))],
            outer: None,
        };
        Stmt::Expr(Expr::synth(
            ExprKind::SynthCall {
                class: ty,
                name: INIT.into(),
                recv: None,
                type_args: Vec::new(),
                args: vec![Expr::synth(ExprKind::ClassLit(JType::class(named)), lit_ty)],
            },
            JType::VOID,
        ))
    }

    /// The unit's Java text, printed as finish prints it.
    fn print(program: &Program<'_>, plan: &dexrs_idioms::Plan, ast: &UnitAst) -> String {
        let s = program.symbols();
        let aliases = plan.aliases();
        let refs = printed_refs(ast, s);
        let classes: Vec<TypeId> = ast.classes.iter().map(|c| c.ty).collect();
        let top = program.get_class_by_id(ast.top).unwrap().ty;
        let package = aliases.class_name(s, top).package.into_owned();
        let env = crate::plan::env::for_unit(
            program,
            aliases,
            plan.env(),
            &package,
            &classes,
            &refs.types,
        );
        let ctx = PrintContext {
            symbols: s,
            aliases,
            env: &env,
            options: &dexrs_ast::PrintOptions::default(),
        };
        print_java(ast, &ctx).text
    }

    /// Compiles `sources` (path under the source root, text) together with javac; `None`
    /// without a JDK.
    fn javac(name: &str, sources: &[(&str, &str)]) -> Option<Result<(), String>> {
        let Ok(jdk) = dexrs_testkit::jdk() else {
            println!("{name}: skipped the javac check, no JDK");
            return None;
        };
        let scratch = dexrs_testkit::ScratchDir::new(name);
        let mut files = Vec::new();
        for (path, text) in sources {
            let file = scratch.join("src").join(path);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(&file, text).unwrap();
            files.push(file);
        }
        let out = Command::new(&jdk.javac)
            .args(["--release", "17", "-nowarn", "-proc:none", "-d"])
            .arg(scratch.join("classes"))
            .args(&files)
            .output()
            .unwrap();
        Some(if out.status.success() {
            Ok(())
        } else {
            Err(format!(
                "{}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            ))
        })
    }

    /// A body holding `dexrs$init(IniT.class)` gets the helper declared once in its class,
    /// however many rounds run over it; the unit then compiles with javac, and the helper
    /// goes when the call does. The structurer prints `touch()`'s allocation without its
    /// constructor call so (`docs/STRUCTURE.md` §2 step 5), so the decompiled unit already
    /// declares the helper; the test then sets the same body by hand and runs `declare`
    /// again.
    #[test]
    fn the_helper_is_declared_once_where_printed_code_calls_it() {
        with_finish_dex(|program| {
            let opts = DecompileOptions::default();
            let plan = crate::plan(program, &opts, &crate::Hooks::none());
            let s = program.symbols();
            let ini = s.lookup_type("Lt/Ini;").unwrap();
            let init_t = s.lookup_type("Lt/IniT;").unwrap();
            let touch = s.lookup_method_desc("Lt/Ini;->touch()V").unwrap();
            let unit = plan.unit_of(program.class_id(ini).unwrap()).unwrap();
            let mut out =
                decompile_unit(program, &plan, unit, &opts, &crate::Hooks::none()).unwrap();
            assert!(declare(s, &mut out.ast).is_empty());
            let class = |ast: &UnitAst| ast.classes.iter().find(|c| c.ty == ini).unwrap().clone();
            assert!(class(&out.ast).synth_method(INIT).is_some());
            assert!(out.text.contains("dexrs$init(IniT.class);"), "{}", out.text);
            // touch() as the structurer will print it: `dexrs$init(IniT.class); throw null;`.
            let c = out.ast.classes.iter_mut().find(|c| c.ty == ini).unwrap();
            let m = c
                .members
                .iter_mut()
                .find_map(|m| match m {
                    MemberAst::Method(x) if x.id == touch => Some(x),
                    _ => None,
                })
                .unwrap();
            assert_eq!(m.kind, MethodKind::Static);
            m.tier = Tier::Expression;
            m.body.stmts = vec![
                init_call(program, ini, init_t),
                Stmt::Throw(Expr::lit(Literal::Null, JType::Null)),
            ];
            for _ in 0..2 {
                assert!(declare(s, &mut out.ast).is_empty());
            }
            let helpers = class(&out.ast)
                .members
                .iter()
                .filter(|m| matches!(m, MemberAst::Synth(sm) if &*sm.name == INIT))
                .count();
            assert_eq!(helpers, 1);
            assert_eq!(
                class(&out.ast).synth_method(INIT).unwrap().cause,
                MemberKey::Method(touch)
            );
            let text = print(program, &plan, &out.ast);
            println!("{text}");
            // The parameter and the exception print under the printer's names (the
            // program interns no `c`).
            assert!(text.contains("dexrs$init(IniT.class);"), "{text}");
            let helper = text
                .split_once("private static void dexrs$init(Class<?> cls) {")
                .unwrap_or_else(|| panic!("{text}"))
                .1;
            for part in [
                "Class.forName(cls.getName(), true, cls.getClassLoader());",
                "} catch (ClassNotFoundException e) {",
                "throw new NoClassDefFoundError(e.getMessage());",
            ] {
                assert!(helper.contains(part), "{part}: {text}");
            }
            let target = plan.unit_of(program.class_id(init_t).unwrap()).unwrap();
            let other =
                decompile_unit(program, &plan, target, &opts, &crate::Hooks::none()).unwrap();
            if let Some(r) = javac(
                "decompile-init-helper",
                &[
                    (out.path.as_str(), text.as_str()),
                    (other.path.as_str(), other.text.as_str()),
                ],
            ) {
                r.unwrap_or_else(|e| panic!("javac rejects:\n{text}\n{e}"));
            }
            // The call gone (touch() dropped to a stub), the helper goes too.
            let c = out.ast.classes.iter_mut().find(|c| c.ty == ini).unwrap();
            for m in &mut c.members {
                if let MemberAst::Method(x) = m {
                    if x.id == touch {
                        x.body.stmts.remove(0);
                    }
                }
            }
            assert!(declare(s, &mut out.ast).is_empty());
            assert!(class(&out.ast).synth_method(INIT).is_none());
        });
    }

    /// A call naming a class that cannot declare the helper (here: one outside the unit)
    /// fails its method, which then drops a tier.
    #[test]
    fn a_call_without_a_declarable_helper_fails_its_method() {
        with_finish_dex(|program| {
            let opts = DecompileOptions::default();
            let plan = crate::plan(program, &opts, &crate::Hooks::none());
            let s = program.symbols();
            let ini = s.lookup_type("Lt/Ini;").unwrap();
            let init_t = s.lookup_type("Lt/IniT;").unwrap();
            let touch = s.lookup_method_desc("Lt/Ini;->touch()V").unwrap();
            let unit = plan.unit_of(program.class_id(ini).unwrap()).unwrap();
            let mut out =
                decompile_unit(program, &plan, unit, &opts, &crate::Hooks::none()).unwrap();
            let c = out.ast.classes.iter_mut().find(|c| c.ty == ini).unwrap();
            for m in &mut c.members {
                if let MemberAst::Method(x) = m {
                    if x.id == touch {
                        x.tier = Tier::Expression;
                        x.body.stmts = vec![init_call(program, init_t, init_t)];
                    }
                }
            }
            assert_eq!(declare(s, &mut out.ast), vec![touch]);
            assert!(
                out.ast
                    .classes
                    .iter()
                    .all(|c| c.synth_method(INIT).is_none())
            );
        });
    }

    /// When a program interns the helper's classes (here via the framework set) but not its
    /// `MethodId`s (plan.dex names no `Class.forName`), `ExternCall` still declares the helper
    /// and javac accepts it; without those classes (no framework set), `Names::of` is `None`
    /// and the call fails its method.
    #[test]
    fn a_program_without_the_helper_s_names_fails_the_call() {
        // Positive: `plan.dex` + framework has the classes, not `Class.forName`, so ExternCall
        // declares the helper.
        with_dex("plan.dex", |program| {
            let opts = DecompileOptions::default();
            let plan = crate::plan(program, &opts, &crate::Hooks::none());
            let s = program.symbols();
            assert!(
                s.lookup_method_desc(
                    "Ljava/lang/Class;->forName(Ljava/lang/String;ZLjava/lang/ClassLoader;)Ljava/lang/Class;"
                )
                .is_none()
            );
            assert!(Names::of(s).is_some());
            let io = s.lookup_type("Lt/Io;").unwrap();
            let make = s.lookup_method_desc("Lt/Io;->make()Lt/Io$In;").unwrap();
            let unit = plan.unit_of(program.class_id(io).unwrap()).unwrap();
            let mut out =
                decompile_unit(program, &plan, unit, &opts, &crate::Hooks::none()).unwrap();
            let c = out.ast.classes.iter_mut().find(|c| c.ty == io).unwrap();
            for m in &mut c.members {
                if let MemberAst::Method(x) = m {
                    if x.id == make {
                        x.body.stmts.insert(0, init_call(program, io, io));
                    }
                }
            }
            assert!(declare(s, &mut out.ast).is_empty());
            let text = print(program, &plan, &out.ast);
            assert!(
                text.contains("Class.forName(c.getName(), true, c.getClassLoader());"),
                "{text}"
            );
        });
        // Negative: without the framework classes, `ClassNotFoundException` is not interned
        // and the call fails its method.
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests")
            .join("data")
            .join("plan.dex");
        let artifact = Artifact::open(&path).unwrap();
        let entries = artifact.dex_entries().unwrap();
        let mut program = Program::new();
        for entry in &entries {
            let dex = entry.open().unwrap();
            program
                .add_dex_with(
                    &entry.to_string(),
                    dex,
                    Role::Primary,
                    entry.is_art_loadable(),
                )
                .unwrap();
        }
        program.finish().unwrap();
        program.build_xrefs();
        let opts = DecompileOptions::default();
        let plan = crate::plan(&program, &opts, &crate::Hooks::none());
        let s = program.symbols();
        assert!(Names::of(s).is_none());
        let io = s.lookup_type("Lt/Io;").unwrap();
        let make = s.lookup_method_desc("Lt/Io;->make()Lt/Io$In;").unwrap();
        let unit = plan.unit_of(program.class_id(io).unwrap()).unwrap();
        let mut out = decompile_unit(&program, &plan, unit, &opts, &crate::Hooks::none()).unwrap();
        let c = out.ast.classes.iter_mut().find(|c| c.ty == io).unwrap();
        for m in &mut c.members {
            if let MemberAst::Method(x) = m {
                if x.id == make {
                    x.body.stmts.insert(
                        0,
                        Stmt::Expr(Expr::synth(
                            ExprKind::SynthCall {
                                class: io,
                                name: INIT.into(),
                                recv: None,
                                type_args: Vec::new(),
                                args: vec![Expr::lit(Literal::Null, JType::Null)],
                            },
                            JType::VOID,
                        )),
                    );
                }
            }
        }
        assert_eq!(declare(s, &mut out.ast), vec![make]);
        assert!(
            out.ast
                .classes
                .iter()
                .all(|c| c.synth_method(INIT).is_none())
        );
    }
}
