//! The import decision grows linearly with the types a unit names, also where each import
//! brings into scope the root package of the next type (the obscured-package step of
//! `docs/DECOMPILE.md` §7). Rounds over the types in order freed one link of such a chain
//! per round, quadratic in its length: 12 s for one unit of 8,000 types in a release build,
//! where one DEX file may name 65,536.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::many_single_char_names,
    clippy::print_stdout,
    reason = "a timing test on a unit it built itself"
)]

use super::common;

use std::time::{Duration, Instant};

use common::{Mb, PUB, STATIC, World};
use dexrs_ast::{JType, MethodKind, UnitAst};

/// Unit `p.k`, printed with every type qualified, whose one static method declares a local
/// of each type of the chain `k.s1`, `s_i.s_{i+1}` (`s_i = a<n - i>`): the class `k`
/// obscures the root of the first, and each import obscures the root of the next, which
/// sorts before it. With `chained` false the first type's root is a free `z`, and nothing
/// needs an import.
fn chain_unit(w: &mut World, n: usize, chained: bool) -> UnitAst {
    let s = |i: usize| format!("a{:06}", n - i);
    let mut c = w.class("Lp/k;", PUB);
    let m = w.m("Lp/k;", "m", "()V");
    let mut mb = Mb::new(m, MethodKind::Static, STATIC, JType::VOID);
    let first = if chained { "k" } else { "z" };
    let mut types = vec![format!("L{first}/{};", s(1))];
    for i in 1..n {
        types.push(format!("L{}/{};", s(i), s(i + 1)));
    }
    for (i, desc) in types.iter().enumerate() {
        let ty = w.j(desc);
        let v = mb.var(w, ty, Some(&format!("v{i}")));
        mb.push(common::decl(v, Some(common::null())));
    }
    c.members.push(mb.done());
    let u = UnitAst {
        top: c.id,
        classes: vec![c],
        kotlin: None,
    };
    w.opts.qualify_all.insert(u.top);
    u
}

/// The shortest of three prints of `u`, and the number of imports.
fn best(w: &World, u: &UnitAst) -> (Duration, usize) {
    let mut imports = 0;
    let t = (0..3)
        .map(|_| {
            let t = Instant::now();
            let out = w.print(u);
            imports = out.text.matches("\nimport ").count();
            t.elapsed()
        })
        .min()
        .unwrap();
    (t, imports)
}

#[test]
fn obscured_import_chains_print_in_linear_time() {
    const N: usize = 1_000;
    let mut w = World::new();
    let small = chain_unit(&mut w, N, true);
    let large = chain_unit(&mut w, 4 * N, true);
    let (t_small, imports_small) = best(&w, &small);
    let (t_large, imports_large) = best(&w, &large);
    assert_eq!((imports_small, imports_large), (N, 4 * N));
    let mut w2 = World::new();
    let plain = chain_unit(&mut w2, 4 * N, false);
    let (t_plain, imports_plain) = best(&w2, &plain);
    assert_eq!(imports_plain, 0);
    let ratio = t_large.as_secs_f64() / t_small.as_secs_f64().max(1e-9);
    println!(
        "chain of {N}: {t_small:?}; of {}: {t_large:?} (ratio {ratio:.1}); unchained {}: \
         {t_plain:?}",
        4 * N,
        4 * N
    );
    // Linear growth gives about 4, quadratic about 16; the machine is shared and loaded.
    // The rounds measured 21 (0.8 s and 17.4 s in a debug build), the worklist 4.6.
    assert!(ratio < 10.0, "ratio {ratio:.1}: {t_small:?} vs {t_large:?}");
    // And the chain costs about what the same unit costs without it (the rounds: 198
    // times as much at 4,000 types; the worklist 1.4).
    let chain = t_large.as_secs_f64() / t_plain.as_secs_f64().max(1e-9);
    assert!(chain < 5.0, "chained {t_large:?} vs unchained {t_plain:?}");
}
