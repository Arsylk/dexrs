//! The result of inference: [`TypeTable`] (`docs/TYPES.md` §5).

use core::fmt;

use dexrs_ir::{BlockId, InstId, LocalRangeId, ValueId};
use dexrs_model::{CodeUnit, Prim};

use crate::lattice::{Candidates, Nullability, Type};

/// Where a value is used: an instruction or a block's terminator.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum UseAt {
    /// An instruction (a phi included).
    Inst(InstId),
    /// The terminator of a block.
    Term(BlockId),
}

/// One operand position: the user and the operand's index in it.
///
/// For an instruction the index counts its operands in the order
/// [`MethodIr::uses_of`](dexrs_ir::MethodIr::uses_of) gives them (the fixed operands,
/// then the pool operands: a phi's arguments in predecessor order, an invoke's
/// arguments); for a terminator, `If`'s `lhs` is 0 and `rhs` 1, and the one operand of
/// `Switch`, `Return` and `Throw` is 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct UseSite {
    /// The user.
    pub at: UseAt,
    /// The operand's index (an operand pool, a phi's arguments among them, is not limited
    /// to 65,535 entries).
    pub slot: u32,
}

impl fmt::Display for UseSite {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.at {
            UseAt::Inst(i) => write!(f, "{i}#{}", self.slot),
            UseAt::Term(b) => write!(f, "{b}.term#{}", self.slot),
        }
    }
}

/// The marks a value can carry; they appear in the method report (`docs/TYPES.md` §4).
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Marks(u8);

impl Marks {
    /// No mark.
    pub const NONE: Self = Self(0);
    /// Several types fitted and a default chose one (an int-family value became `int`).
    pub const DEFAULTED: Self = Self(1);
    /// A reference type widened to `java.lang.Object` because the real bound could not
    /// be computed (an unknown hierarchy, or no class at all).
    pub const WIDENED: Self = Self(1 << 1);
    /// The type is a hole.
    pub const HOLE: Self = Self(1 << 2);
    /// A repair applies to the value: a cast or conversion at one of its uses, a split
    /// at a phi, or a retyped erasure cast.
    pub const REPAIRED: Self = Self(1 << 3);
    /// A declared type from the debug info conflicted with what the bytecode proves and
    /// lost.
    pub const DECLARED_CONFLICT: Self = Self(1 << 4);
    /// The type is `Bottom`.
    pub const BOTTOM: Self = Self(1 << 5);

    /// Whether every mark of `other` is set.
    #[must_use]
    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    /// Both sets of marks.
    #[must_use]
    pub const fn with(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// Whether no mark is set.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }
}

impl fmt::Debug for Marks {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        const NAMES: [(Marks, &str); 6] = [
            (Marks::DEFAULTED, "defaulted"),
            (Marks::WIDENED, "widened"),
            (Marks::HOLE, "hole"),
            (Marks::REPAIRED, "repaired"),
            (Marks::DECLARED_CONFLICT, "declared-conflict"),
            (Marks::BOTTOM, "bottom"),
        ];
        let mut first = true;
        f.write_str("[")?;
        for (m, name) in NAMES {
            if self.contains(m) {
                if !first {
                    f.write_str(",")?;
                }
                first = false;
                f.write_str(name)?;
            }
        }
        f.write_str("]")
    }
}

/// The repairs of `docs/TYPES.md` §4, by number.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum RepairKind {
    /// 1: an erasure cast retyped to the generic type (see [`ErasureCast`]).
    ErasureCast,
    /// 2: an explicit cast of a reference at a use whose declared type it does not
    /// meet.
    RefCast,
    /// 3: a boolean used where an `int` is required (`(x ? 1 : 0)`), or an int-family
    /// value used where a `boolean` is required (`x != 0`).
    Boolean,
    /// 4: a phi operand that conflicts with the phi's type, converted at the merge.
    PhiSplit,
    /// 5: an int-family value used where a `byte`, `short` or `char` is required gets a
    /// narrowing cast.
    Narrowing,
}

/// What a repair prints at its use.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Conversion {
    /// A cast to this type: `(T) x`.
    Cast(Type),
    /// `(x ? 1 : 0)`.
    BoolToInt,
    /// A boolean where a `byte`, `short` or `char` is required: `(byte) (x ? 1 : 0)`,
    /// since `(x ? 1 : 0)` is an `int`.
    BoolToNarrow(Prim),
    /// `x != 0`.
    IntToBool,
    /// A narrowing cast to this primitive: `(byte) x`.
    Narrow(Prim),
}

/// A repair at one use.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Repair {
    /// Where it applies. For a phi split it is the phi operand; for an erasure cast the
    /// cast's operand.
    pub site: UseSite,
    /// Which rule.
    pub kind: RepairKind,
    /// What the printer writes there.
    pub conversion: Conversion,
}

/// A `CheckCast` whose target is an erasure (`docs/TYPES.md` §3.2): its result takes
/// the generic type.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ErasureCast {
    /// The `CheckCast` instruction.
    pub inst: InstId,
    /// The generic type the result takes.
    pub ty: Type,
    /// Whether the cast prints (`(T) expr`); `false` when the operand's own generic type
    /// already is `ty`.
    pub printed: bool,
}

/// A local variable that holds a value another local owns (`docs/TYPES.md` §3.1a): it
/// becomes a copy of the value at `at`, typed by its own declared type.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct LocalCopy {
    /// The local variable range.
    pub local: LocalRangeId,
    /// The value it copies.
    pub value: ValueId,
    /// Where it acquires the value.
    pub at: CodeUnit,
    /// Its declared type; `None` when it declares none that applies.
    pub ty: Option<Type>,
}

/// Counts over a table, for method and application reports.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct TypeCounts {
    /// Values typed `Bottom`.
    pub bottom: u32,
    /// Values typed as holes.
    pub holes: u32,
    /// Values marked widened.
    pub widened: u32,
    /// Values marked defaulted.
    pub defaulted: u32,
    /// Values marked repaired.
    pub repaired: u32,
    /// Repairs recorded.
    pub repairs: u32,
    /// Values whose declared type lost to the bytecode.
    pub declared_conflicts: u32,
    /// Constant uses typed as holes (a literal that can be an `int` or a `float` with
    /// nothing to decide between them).
    pub const_holes: u32,
}

impl core::ops::AddAssign for TypeCounts {
    fn add_assign(&mut self, o: Self) {
        self.bottom += o.bottom;
        self.holes += o.holes;
        self.widened += o.widened;
        self.defaulted += o.defaulted;
        self.repaired += o.repaired;
        self.repairs += o.repairs;
        self.declared_conflicts += o.declared_conflicts;
        self.const_holes += o.const_holes;
    }
}

/// The types inference assigns to one method: a type, a nullability and marks per
/// value, a type per use of a constant, the repairs the printer applies, the erasure
/// casts, the owner of each value bound by debug locals and the copies the other locals
/// become.
///
/// The accessors answer `None` (or [`Type::Bottom`]) for an id the method does not
/// hold. The table is deterministic: the same inputs give the same table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypeTable {
    pub(crate) values: Vec<Type>,
    pub(crate) nullability: Vec<Nullability>,
    /// The use sites whose operand's nullability differs from the value's own, sorted by
    /// site: filled by the dataflow of a Kotlin method only.
    pub(crate) nullability_sites: Vec<(UseSite, Nullability)>,
    pub(crate) marks: Vec<Marks>,
    pub(crate) const_uses: Vec<(UseSite, Type)>,
    pub(crate) repairs: Vec<Repair>,
    pub(crate) erasure_casts: Vec<ErasureCast>,
    pub(crate) owners: Vec<Option<LocalRangeId>>,
    pub(crate) copies: Vec<LocalCopy>,
    pub(crate) budget_exhausted: bool,
    /// The nullability dataflow of a Kotlin method ran out of budget: the table holds
    /// only the definitions' facts (phis and casts `Unknown`, no use-site facts).
    pub(crate) nullability_exhausted: bool,
}

/// The type an unknown id answers.
static BOTTOM: Type = Type::Bottom;

impl TypeTable {
    /// A table of `n` values, all holes over every candidate, with no marks.
    pub(crate) fn with_values(n: usize) -> Self {
        Self {
            values: vec![Type::Hole(Candidates::ALL); n],
            nullability: vec![Nullability::Unknown; n],
            nullability_sites: Vec::new(),
            marks: vec![Marks::NONE; n],
            const_uses: Vec::new(),
            repairs: Vec::new(),
            erasure_casts: Vec::new(),
            owners: vec![None; n],
            copies: Vec::new(),
            budget_exhausted: false,
            nullability_exhausted: false,
        }
    }

    /// The number of values typed.
    #[must_use]
    pub fn len(&self) -> usize {
        self.values.len()
    }

    /// Whether the table types no value.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    /// The type of value `v`; `Bottom` for an id the method does not hold.
    #[must_use]
    pub fn value(&self, v: ValueId) -> &Type {
        self.values.get(v.index()).unwrap_or(&BOTTOM)
    }

    /// The types of all values, indexed by `ValueId`.
    #[must_use]
    pub fn values(&self) -> &[Type] {
        &self.values
    }

    /// The nullability of value `v` at its definition (`docs/KOTLIN.md` §2.3): for a phi,
    /// the join of its operands on their incoming edges. `Unknown` for an id the method
    /// does not hold.
    #[must_use]
    pub fn nullability(&self, v: ValueId) -> Nullability {
        self.nullability.get(v.index()).copied().unwrap_or_default()
    }

    /// The nullability of the operand used at `site`, at that point of the method: in a
    /// Kotlin method a value is `NotNull` past a null check of it on every path to the use
    /// (a null-check call, a dereference, the branch of a null test that excludes `null`)
    /// and `Nullable` on the branch of a null test that includes it; elsewhere, and in a
    /// Java method, it is the value's own [`nullability`](Self::nullability). `v` is the
    /// value used there, which the caller reads from the IR.
    #[must_use]
    pub fn nullability_at(&self, site: UseSite, v: ValueId) -> Nullability {
        self.nullability_sites
            .binary_search_by(|(s, _)| s.cmp(&site))
            .ok()
            .and_then(|i| self.nullability_sites.get(i))
            .map_or_else(|| self.nullability(v), |&(_, n)| n)
    }

    /// The use sites whose operand's nullability differs from that value's own, with that
    /// nullability, sorted by site (empty for a Java method).
    #[must_use]
    pub fn nullability_sites(&self) -> &[(UseSite, Nullability)] {
        &self.nullability_sites
    }

    /// The marks of value `v`.
    #[must_use]
    pub fn marks(&self, v: ValueId) -> Marks {
        self.marks.get(v.index()).copied().unwrap_or_default()
    }

    /// The type of the constant used at `site`, when the operand there is a `Const`.
    #[must_use]
    pub fn const_use(&self, site: UseSite) -> Option<&Type> {
        self.const_uses
            .binary_search_by(|(s, _)| s.cmp(&site))
            .ok()
            .and_then(|i| self.const_uses.get(i))
            .map(|(_, t)| t)
    }

    /// Every constant use with its type, sorted by site.
    #[must_use]
    pub fn const_uses(&self) -> &[(UseSite, Type)] {
        &self.const_uses
    }

    /// Every repair, sorted by site.
    #[must_use]
    pub fn repairs(&self) -> &[Repair] {
        &self.repairs
    }

    /// The repair at `site`, if any.
    #[must_use]
    pub fn repair_at(&self, site: UseSite) -> Option<&Repair> {
        self.repairs
            .binary_search_by(|r| r.site.cmp(&site))
            .ok()
            .and_then(|i| self.repairs.get(i))
    }

    /// Every erasure cast, sorted by instruction.
    #[must_use]
    pub fn erasure_casts(&self) -> &[ErasureCast] {
        &self.erasure_casts
    }

    /// The erasure cast `inst` is, if it is one.
    #[must_use]
    pub fn erasure_cast(&self, inst: InstId) -> Option<&ErasureCast> {
        self.erasure_casts
            .binary_search_by(|c| c.inst.cmp(&inst))
            .ok()
            .and_then(|i| self.erasure_casts.get(i))
    }

    /// The local that owns value `v` (`docs/TYPES.md` §3.1a): of the locals bound to
    /// it, the one that acquires it first.
    #[must_use]
    pub fn owner(&self, v: ValueId) -> Option<LocalRangeId> {
        self.owners.get(v.index()).copied().flatten()
    }

    /// The locals that become copies of values other locals own, sorted by position and
    /// local.
    #[must_use]
    pub fn copies(&self) -> &[LocalCopy] {
        &self.copies
    }

    /// Whether the budget ran out before the solver finished: the reason `budget` of
    /// `docs/DECOMPILE.md` §11. What it had not decided is a hole.
    #[must_use]
    pub fn budget_exhausted(&self) -> bool {
        self.budget_exhausted
    }

    /// Whether the nullability dataflow of a Kotlin method (`docs/KOTLIN.md` §2.3) ran
    /// out of budget: the facts of the definitions are kept, phis and casts are `Unknown`
    /// and no use site has a fact of its own. Unlike
    /// [`budget_exhausted`](Self::budget_exhausted) it changes no type and no tier:
    /// nullability decides only printing. Always `false` for a Java method.
    #[must_use]
    pub fn nullability_exhausted(&self) -> bool {
        self.nullability_exhausted
    }

    /// Whether some value is `Bottom`: the method drops to a fallback tier.
    #[must_use]
    pub fn has_bottom(&self) -> bool {
        self.values.iter().any(|t| matches!(t, Type::Bottom))
    }

    /// The counts for the method report.
    #[must_use]
    pub fn counts(&self) -> TypeCounts {
        let mut c = TypeCounts::default();
        for (t, m) in self.values.iter().zip(&self.marks) {
            c.bottom += u32::from(matches!(t, Type::Bottom));
            c.holes += u32::from(t.is_hole());
            c.widened += u32::from(m.contains(Marks::WIDENED));
            c.defaulted += u32::from(m.contains(Marks::DEFAULTED));
            c.repaired += u32::from(m.contains(Marks::REPAIRED));
            c.declared_conflicts += u32::from(m.contains(Marks::DECLARED_CONFLICT));
        }
        c.repairs = u32::try_from(self.repairs.len()).unwrap_or(u32::MAX);
        let const_holes = self.const_uses.iter().filter(|(_, t)| t.is_hole()).count();
        c.const_holes = u32::try_from(const_holes).unwrap_or(u32::MAX);
        c
    }
}
