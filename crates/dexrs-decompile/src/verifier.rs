//! The finish call into `dexrs-verify` (`docs/VERIFY.md` §7): the verifier runs over a
//! unit as a finish round prints it (`Enforce`) or once over the settled unit (`Report`),
//! never under `Off`, so that a Java run at its default is unchanged.

use std::collections::BTreeMap;

use dexrs_ast::{MemberAst, UnitAst};
use dexrs_ir::{Fuel, MethodIr};
use dexrs_model::MethodId;
use dexrs_verify::{
    Checked, KotlinVerifyInput, UnitVerdicts, Verdict, VerifyInput, VerifyMode, verify_unit,
};

use crate::driver::Cx;
use crate::kotlin_plan;

/// The prefix of the marker comment an unverified method prints under `Enforce`
/// (`docs/VERIFY.md` §7: `dex-rs: not verified: <reason>`).
pub(crate) const NOT_VERIFIED: &str = "dex-rs: not verified: ";

/// Runs the verifier over `ast`, the unit as it prints; `passes` are the passes that
/// changed each method. The reference IR of a method is its `ir_of` (`docs/KOTLIN.md`
/// §3.1), never `kir_of`.
pub(crate) fn run(
    cx: &Cx<'_, '_>,
    ast: &UnitAst,
    passes: &BTreeMap<MethodId, Vec<&'static str>>,
) -> UnitVerdicts {
    let program = cx.program;
    let irs = cx.irs;
    let lift = cx.opts.budgets.lift;
    let reference = move |m: MethodId| -> Option<MethodIr> {
        irs.ir(program, m, &mut Fuel::new(lift))
            .map(std::borrow::Cow::into_owned)
    };
    let stage_added_refs = cx.plan.stage().map(dexrs_idioms::StagePlan::added_refs);
    let kotlin = kotlin_plan::of(cx.plan).map(|kp| KotlinVerifyInput {
        program: &kp.program,
        inversions: &cx.inversions,
        stage_added_refs,
    });
    verify_unit(&VerifyInput {
        program,
        unit: ast,
        target: cx.target,
        reference: &reference,
        passes,
        budget: cx.opts.budgets.verify,
        kotlin,
        aliases: Some(cx.plan.aliases()),
    })
}

/// The rejected printed methods of `v` with the fallback reason each drops a tier for
/// (`relower: <kind>`, `docs/VERIFY.md` §7).
pub(crate) fn rejections(v: &UnitVerdicts) -> impl Iterator<Item = (MethodId, String)> + '_ {
    v.methods
        .iter()
        .filter_map(|mv| match (&mv.checked, &mv.verdict) {
            (Checked::Printed(_), Verdict::Rejected(r)) => {
                Some((mv.method, format!("relower: {}", r.kind)))
            }
            _ => None,
        })
}

/// The verdicts of the unit as it is about to print, by the run's mode: none under `Off`;
/// under `Report` the verifier's run over `ast`; under `Enforce` the round's verdicts
/// (`enforced`, or a run over `ast` when the round made none), with the marker comment
/// added to every unverified method printed with a body (`docs/VERIFY.md` §7).
pub(crate) fn settle(
    cx: &Cx<'_, '_>,
    ast: &mut UnitAst,
    passes: &BTreeMap<MethodId, Vec<&'static str>>,
    enforced: Option<UnitVerdicts>,
) -> Option<UnitVerdicts> {
    match cx.verify {
        VerifyMode::Off => None,
        VerifyMode::Report => Some(run(cx, ast, passes)),
        VerifyMode::Enforce => {
            let v = enforced.unwrap_or_else(|| run(cx, ast, passes));
            mark_unverified(ast, &v);
            Some(v)
        }
    }
}

/// Adds `dex-rs: not verified: <reason>` to the comments of every printed method `v`
/// leaves unverified, once.
fn mark_unverified(ast: &mut UnitAst, v: &UnitVerdicts) {
    for class in &mut ast.classes {
        for member in &mut class.members {
            let MemberAst::Method(m) = member else {
                continue;
            };
            if m.hidden.is_some() {
                continue;
            }
            let Some(mv) = v.get(m.id) else {
                continue;
            };
            let (Checked::Printed(_), Verdict::Unverified(why)) = (&mv.checked, &mv.verdict) else {
                continue;
            };
            let marker: Box<str> = format!("{NOT_VERIFIED}{why}").into();
            if !m.comments.contains(&marker) {
                m.comments.push(marker);
            }
        }
    }
}
