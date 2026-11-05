//! Basic blocks, the edges between them and the terminators that end them.

use dexrs_insn::CodeUnit;
use dexrs_model::TypeId;

use crate::ids::{BlockId, InstId, SwitchId, ValueId};
use crate::op::SwitchTable;

/// One basic block of a [`MethodIr`](crate::MethodIr).
///
/// A block holds its instructions in order (phis first, then the
/// [`Exception`](crate::Op::Exception) of a handler block, then the rest), ends in one
/// [`Terminator`], and lists its edges both ways. [`succs`](Self::succs) is derived from
/// the terminator and [`catches`](Self::catches) by [`derive_succs`];
/// [`preds`](Self::preds) is its transpose over all blocks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    /// The block's instructions in execution order: phis first, then the `Exception` of a
    /// handler block, then the rest.
    pub insts: Vec<InstId>,
    /// How control leaves the block.
    pub term: Terminator,
    /// The code unit of the instruction the terminator was lifted from (`goto`, `if-*`,
    /// `*-switch`, `return*`, `throw`), or `None` when the block ends by falling through
    /// to the next one without an instruction of its own.
    ///
    /// It decides the kind of a [`Goto`](Terminator::Goto) edge: [`EdgeKind::Jump`] with a
    /// position, [`EdgeKind::Fallthrough`] without one. Every other terminator of a
    /// verified method has a position.
    pub term_at: Option<CodeUnit>,
    /// The incoming edges, the transpose of every block's [`succs`](Self::succs). A phi of
    /// this block has one argument per entry, in this order. A predecessor appears once
    /// per edge, so an `if` whose two targets are this block appears twice.
    pub preds: Vec<Pred>,
    /// The outgoing edges: the terminator's successors, then one catch edge per entry of
    /// [`catches`](Self::catches), in that order (see [`derive_succs`]).
    pub succs: Vec<Succ>,
    /// The handlers that catch exceptions thrown in this block, in handler priority
    /// order. Types are distinct, and a catch-all (`ty: None`) can only come last.
    pub catches: Vec<Catch>,
    /// The first code unit the block covers, for provenance and ordering.
    ///
    /// Blocks that cover code have distinct starts. A block that covers no code of its own
    /// (no instruction other than phis and `Exception`, and no terminator position), such
    /// as an entry block the lifter adds because code unit 0 is a branch target, may share
    /// the start of the block it leads to.
    pub start: CodeUnit,
}

/// An incoming edge: the predecessor block and the kind of the edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Pred {
    /// The block the edge leaves.
    pub block: BlockId,
    /// The kind of the edge, as the predecessor's [`Succ`] lists it.
    pub edge: EdgeKind,
}

/// An outgoing edge: the successor block and the kind of the edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Succ {
    /// The block the edge enters.
    pub block: BlockId,
    /// The kind of the edge.
    pub edge: EdgeKind,
}

/// What kind of control transfer an edge is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EdgeKind {
    /// The block ends without a control instruction and execution continues in the
    /// successor: a [`Goto`](Terminator::Goto) without a terminator position.
    Fallthrough,
    /// A `goto` instruction: a [`Goto`](Terminator::Goto) with a terminator position.
    Jump,
    /// The taken edge of an [`If`](Terminator::If).
    IfTrue,
    /// The not-taken edge of an [`If`](Terminator::If).
    IfFalse,
    /// The case of a [`Switch`](Terminator::Switch) with this key.
    Switch(i32),
    /// The default edge of a [`Switch`](Terminator::Switch): no case key matched.
    SwitchDefault,
    /// An exception edge to a handler that catches this type, or every type for `None`.
    Catch(Option<TypeId>),
}

impl EdgeKind {
    /// Whether this is an exception edge.
    #[must_use]
    pub const fn is_catch(self) -> bool {
        matches!(self, Self::Catch(_))
    }
}

/// One handler of a block: the type it catches and the block it enters.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Catch {
    /// The caught type, or `None` for a catch-all.
    pub ty: Option<TypeId>,
    /// The handler block.
    pub handler: BlockId,
}

/// How control leaves a block.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Terminator {
    /// Continue in the given block, through a `goto` or by falling through
    /// (see [`Block::term_at`]).
    Goto(BlockId),
    /// Compare `lhs` with `rhs`, or with zero (or `null`) when `rhs` is `None`, and
    /// continue in `then_` when `cond` holds, in `else_` otherwise.
    If {
        /// The comparison.
        cond: Cond,
        /// The left operand.
        lhs: ValueId,
        /// The right operand, `None` to compare `lhs` with zero or `null` (`if-*z`).
        rhs: Option<ValueId>,
        /// The block entered when `cond` holds.
        then_: BlockId,
        /// The block entered otherwise, the instruction after the `if-*`.
        else_: BlockId,
    },
    /// Continue in the target of the case of [`MethodIr::switch_tables`] entry `table`
    /// whose key equals `key`, or in `default` when no case matches.
    ///
    /// [`MethodIr::switch_tables`]: crate::MethodIr::switch_tables
    Switch {
        /// The switched-on value.
        key: ValueId,
        /// The cases.
        table: SwitchId,
        /// The block entered when no case matches, the instruction after the switch.
        default: BlockId,
    },
    /// Return from the method, with a value unless the method returns `void`.
    Return(Option<ValueId>),
    /// Throw the given exception.
    Throw(ValueId),
    /// A placeholder for a terminator that was never set while building; never present
    /// in a verified method.
    Unreachable,
}

impl Terminator {
    /// The values the terminator reads, in operand order.
    #[must_use]
    pub const fn uses(&self) -> [Option<ValueId>; 2] {
        match *self {
            Self::If { lhs, rhs, .. } => [Some(lhs), rhs],
            Self::Switch { key, .. } => [Some(key), None],
            Self::Return(v) => [v, None],
            Self::Throw(v) => [Some(v), None],
            Self::Goto(_) | Self::Unreachable => [None, None],
        }
    }

    /// A short name of the terminator's kind, as error messages print it.
    #[must_use]
    pub const fn name(&self) -> &'static str {
        match self {
            Self::Goto(_) => "goto",
            Self::If { .. } => "if",
            Self::Switch { .. } => "switch",
            Self::Return(_) => "return",
            Self::Throw(_) => "throw",
            Self::Unreachable => "unreachable",
        }
    }

    /// Applies `f` to every value the terminator reads, stopping at the first `None`
    /// and returning the value it was given.
    pub(crate) fn try_map_values(
        &mut self,
        mut f: impl FnMut(ValueId) -> Option<ValueId>,
    ) -> Result<(), ValueId> {
        let mut map = |v: &mut ValueId| -> Result<(), ValueId> {
            *v = f(*v).ok_or(*v)?;
            Ok(())
        };
        match self {
            Self::If { lhs, rhs, .. } => {
                map(lhs)?;
                if let Some(r) = rhs {
                    map(r)?;
                }
            }
            Self::Switch { key, .. } => map(key)?,
            Self::Return(Some(v)) | Self::Throw(v) => map(v)?,
            Self::Return(None) | Self::Goto(_) | Self::Unreachable => {}
        }
        Ok(())
    }
}

/// The comparison of an [`If`](Terminator::If): Dalvik's `if-test` and `if-testz`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Cond {
    /// Equal (`if-eq`, `if-eqz`).
    Eq,
    /// Not equal (`if-ne`, `if-nez`).
    Ne,
    /// Less than (`if-lt`, `if-ltz`).
    Lt,
    /// Greater than or equal (`if-ge`, `if-gez`).
    Ge,
    /// Greater than (`if-gt`, `if-gtz`).
    Gt,
    /// Less than or equal (`if-le`, `if-lez`).
    Le,
}

impl Cond {
    /// The Dalvik name of the comparison: `eq`, `ne`, `lt`, `ge`, `gt` or `le`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Eq => "eq",
            Self::Ne => "ne",
            Self::Lt => "lt",
            Self::Ge => "ge",
            Self::Gt => "gt",
            Self::Le => "le",
        }
    }

    /// The comparison that holds exactly when this one does not.
    #[must_use]
    pub const fn negated(self) -> Self {
        match self {
            Self::Eq => Self::Ne,
            Self::Ne => Self::Eq,
            Self::Lt => Self::Ge,
            Self::Ge => Self::Lt,
            Self::Gt => Self::Le,
            Self::Le => Self::Gt,
        }
    }

    /// The comparison that gives the same result with the operands swapped.
    #[must_use]
    pub const fn swapped(self) -> Self {
        match self {
            Self::Eq => Self::Eq,
            Self::Ne => Self::Ne,
            Self::Lt => Self::Gt,
            Self::Ge => Self::Le,
            Self::Gt => Self::Lt,
            Self::Le => Self::Ge,
        }
    }
}

/// Appends to `out` the successors that `term`, its position `term_at` and `catches`
/// imply, in the canonical order of [`Block::succs`].
///
/// The terminator's successors come first: a [`Goto`](Terminator::Goto) gives its target
/// ([`Jump`](EdgeKind::Jump) with a position, [`Fallthrough`](EdgeKind::Fallthrough)
/// without one), an [`If`](Terminator::If) gives `then_` ([`IfTrue`](EdgeKind::IfTrue))
/// and then `else_` ([`IfFalse`](EdgeKind::IfFalse)), a [`Switch`](Terminator::Switch)
/// gives each case of its table in table order ([`Switch(key)`](EdgeKind::Switch)) and
/// then `default` ([`SwitchDefault`](EdgeKind::SwitchDefault)); returns, throws and the
/// placeholder give none. One [`Catch`](EdgeKind::Catch) edge per entry of `catches`
/// follows, in order.
///
/// Returns `Err(table)` when a switch names a table that `tables` does not hold; `out`
/// then holds the edges before the switch's.
pub fn derive_succs(
    term: &Terminator,
    term_at: Option<CodeUnit>,
    catches: &[Catch],
    tables: &[SwitchTable],
    out: &mut Vec<Succ>,
) -> Result<(), SwitchId> {
    match *term {
        Terminator::Goto(block) => {
            let edge = if term_at.is_some() {
                EdgeKind::Jump
            } else {
                EdgeKind::Fallthrough
            };
            out.push(Succ { block, edge });
        }
        Terminator::If { then_, else_, .. } => {
            out.push(Succ {
                block: then_,
                edge: EdgeKind::IfTrue,
            });
            out.push(Succ {
                block: else_,
                edge: EdgeKind::IfFalse,
            });
        }
        Terminator::Switch { table, default, .. } => {
            let cases = tables.get(table.index()).ok_or(table)?;
            out.extend(cases.cases.iter().map(|c| Succ {
                block: c.target,
                edge: EdgeKind::Switch(c.key),
            }));
            out.push(Succ {
                block: default,
                edge: EdgeKind::SwitchDefault,
            });
        }
        Terminator::Return(_) | Terminator::Throw(_) | Terminator::Unreachable => {}
    }
    out.extend(catches.iter().map(|c| Succ {
        block: c.handler,
        edge: EdgeKind::Catch(c.ty),
    }));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::op::SwitchCase;

    #[test]
    fn conditions_negate_and_swap() {
        for c in [Cond::Eq, Cond::Ne, Cond::Lt, Cond::Ge, Cond::Gt, Cond::Le] {
            assert_eq!(c.negated().negated(), c);
            assert_eq!(c.swapped().swapped(), c);
            assert_ne!(c.negated(), c);
        }
        assert_eq!(Cond::Lt.negated(), Cond::Ge);
        assert_eq!(Cond::Lt.swapped(), Cond::Gt);
        assert_eq!(Cond::Le.name(), "le");
    }

    #[test]
    fn successors_follow_the_terminator_then_the_catches() {
        let tables = vec![SwitchTable {
            cases: vec![
                SwitchCase {
                    key: -1,
                    target: BlockId(2),
                },
                SwitchCase {
                    key: 7,
                    target: BlockId(2),
                },
            ],
        }];
        let catches = [
            Catch {
                ty: Some(TypeId(4)),
                handler: BlockId(5),
            },
            Catch {
                ty: None,
                handler: BlockId(6),
            },
        ];
        let mut out = Vec::new();
        let switch = Terminator::Switch {
            key: ValueId(0),
            table: SwitchId(0),
            default: BlockId(3),
        };
        derive_succs(&switch, Some(CodeUnit(4)), &catches, &tables, &mut out).unwrap();
        let edges: Vec<_> = out.iter().map(|s| (s.block.0, s.edge)).collect();
        assert_eq!(
            edges,
            [
                (2, EdgeKind::Switch(-1)),
                (2, EdgeKind::Switch(7)),
                (3, EdgeKind::SwitchDefault),
                (5, EdgeKind::Catch(Some(TypeId(4)))),
                (6, EdgeKind::Catch(None)),
            ]
        );

        out.clear();
        derive_succs(&Terminator::Goto(BlockId(1)), None, &[], &tables, &mut out).unwrap();
        assert_eq!(
            out,
            [Succ {
                block: BlockId(1),
                edge: EdgeKind::Fallthrough
            }]
        );
        out.clear();
        derive_succs(
            &Terminator::Goto(BlockId(1)),
            Some(CodeUnit(0)),
            &[],
            &tables,
            &mut out,
        )
        .unwrap();
        assert_eq!(
            out,
            [Succ {
                block: BlockId(1),
                edge: EdgeKind::Jump
            }]
        );

        out.clear();
        let missing = Terminator::Switch {
            key: ValueId(0),
            table: SwitchId(9),
            default: BlockId(0),
        };
        assert_eq!(
            derive_succs(&missing, Some(CodeUnit(0)), &[], &tables, &mut out),
            Err(SwitchId(9))
        );
    }

    #[test]
    fn terminators_report_their_uses() {
        let t = Terminator::If {
            cond: Cond::Eq,
            lhs: ValueId(1),
            rhs: None,
            then_: BlockId(0),
            else_: BlockId(1),
        };
        assert_eq!(t.uses(), [Some(ValueId(1)), None]);
        assert_eq!(Terminator::Return(None).uses(), [None, None]);
        assert_eq!(
            Terminator::Throw(ValueId(3)).uses(),
            [Some(ValueId(3)), None]
        );
        let mut r = Terminator::Return(Some(ValueId(2)));
        assert_eq!(r.try_map_values(|v| Some(ValueId(v.0 + 10))), Ok(()));
        assert_eq!(r, Terminator::Return(Some(ValueId(12))));
        assert_eq!(r.try_map_values(|_| None), Err(ValueId(12)));
    }
}
