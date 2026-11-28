//! The Kotlin IR step of `docs/KOTLIN.md` §3.1: `kir_of(m)`, which is coroutine inversion's
//! new IR when the method is a recognised state machine and `ir_of(m)` otherwise, with the
//! [`Inversion`] record the verifier and the report read.

use std::borrow::Cow;

use dexrs_ir::{BlockId, EdgeKind, InstId, MethodIr, Remap};

use crate::cx::{KotlinRefusal, PlanCx};

/// What an instruction the inversion deleted was (`docs/KOTLIN.md` §4.2's deletable set).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DeletedRole {
    /// A label store `K.label = k`.
    LabelStore,
    /// A store into a spill field.
    SpillStore,
    /// A suspend lambda's store into a parameter field of the value its pre-dispatch read
    /// produced.
    ParamFieldStore,
    /// The start's `throwOnFailure` call of `$result`.
    ThrowOnFailure,
    /// The result field read of the prologue.
    ResultRead,
    /// The read of `K.label` the dispatch switches on.
    LabelRead,
    /// The sentinel's definition (`getCOROUTINE_SUSPENDED` or the constant's `sget`).
    Sentinel,
    /// An instruction of the prologue.
    Prologue,
    /// A suspension point's exit test.
    ExitTest,
    /// A `nullOutSpilledVariable` call deleted with its spill store.
    NullOutSpill,
}

/// What the inversion of one method deleted, in `ir_of`'s ids, and how `ir_of`'s values and
/// instructions map into `kir_of`'s (`docs/KOTLIN.md` §3.1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Inversion {
    /// The deleted edges, each by its source block and kind.
    pub deleted_edges: Vec<(BlockId, EdgeKind)>,
    /// The deleted blocks.
    pub deleted_blocks: Vec<BlockId>,
    /// The deleted instructions of remaining blocks, with their roles.
    pub deleted_insts: Vec<(InstId, DeletedRole)>,
    /// `ir_of`'s value and instruction ids to `kir_of`'s (`IrBuilder::finish_with_remap`).
    pub remap: Remap,
}

/// The IR a Kotlin unit's method is structured from, with the inversion that made it.
#[derive(Clone, Debug)]
pub struct KirOf<'a> {
    /// `kir_of(m)`: borrowed `ir_of(m)` when nothing was inverted.
    pub ir: Cow<'a, MethodIr>,
    /// The inversion, `None` when `ir` is `ir_of(m)`.
    pub inversion: Option<Inversion>,
    /// Whether an inversion was built and discarded because its output failed
    /// `dexrs_ir::verify_with` (counted as `kotlin-ir: verify`, a bug).
    pub verify_failed: bool,
    /// Why a state machine was left uninverted: the step's refusal, or `kotlin-ir: verify`
    /// when its output failed verification. In a Kotlin unit the plan's check of the machine
    /// held, so a refusal here is a `kotlin: plan mismatch` (`docs/KOTLIN.md` §6.2), which the
    /// AST rows of §4.2 also detect on the uninverted body and log. `None` when `ir` was
    /// inverted or is not a state machine.
    pub refusal: Option<KotlinRefusal>,
}

/// Inverts the state machine of `ir` (`ir_of(m)`): `Ok(Some(..))` with the new IR and its
/// record when `m` is a recognised state machine that the rows of `docs/KOTLIN.md` §4.2
/// invert, `Ok(None)` when `m` is not a state machine, `Err` with the step's refusal when it
/// is one that cannot be inverted. Pure and deterministic; it charges `cx`'s fuel.
///
/// # Errors
///
/// The refusal of a machine the step cannot invert (`coroutine: <refusal>` in the report).
pub fn invert(
    ir: &MethodIr,
    cx: &PlanCx<'_>,
) -> Result<Option<(MethodIr, Inversion)>, KotlinRefusal> {
    crate::coroutines::invert(ir, cx)
}

/// `kir_of(m)` for `ir` (`ir_of(m)`) in a Kotlin unit: [`invert`]'s IR when it inverted the
/// method and the result passes `dexrs_ir::verify_with`, else `ir` itself. It never fails a
/// method: a refusal or an exhausted budget leaves `ir` and is returned in
/// [`KirOf::refusal`]. The plan's checks run the same step under the final languages' read
/// units (`docs/KOTLIN.md` §1.2, §6.2), so in a Kotlin unit that refusal is a
/// `kotlin: plan mismatch`, never an expected outcome.
#[must_use]
pub fn kir_of<'a>(ir: &'a MethodIr, cx: &PlanCx<'_>) -> KirOf<'a> {
    match invert(ir, cx) {
        Ok(Some((new, inversion))) => {
            if dexrs_ir::verify_with(&new, cx.program().symbols()).is_ok() {
                KirOf {
                    ir: Cow::Owned(new),
                    inversion: Some(inversion),
                    verify_failed: false,
                    refusal: None,
                }
            } else {
                KirOf {
                    ir: Cow::Borrowed(ir),
                    inversion: None,
                    verify_failed: true,
                    refusal: Some(KotlinRefusal::new("kotlin-ir: verify")),
                }
            }
        }
        Ok(None) => KirOf {
            ir: Cow::Borrowed(ir),
            inversion: None,
            verify_failed: false,
            refusal: None,
        },
        Err(r) => KirOf {
            ir: Cow::Borrowed(ir),
            inversion: None,
            verify_failed: false,
            refusal: Some(r),
        },
    }
}
