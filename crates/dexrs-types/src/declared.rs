//! What a method declares about itself: [`DeclaredTypes`] (`docs/TYPES.md` §5).

use dexrs_ir::{LocalBinding, MethodIr};
use dexrs_model::{FieldId, MethodId, Prim, Program};

use crate::lattice::{Nullability, Type};
use crate::sigs::{IgnoredSignature, SignedMember, UnitSignatures};

/// The facts of one method about itself, in `dexrs-types` vocabulary: its own prototype
/// taken generically, the local bindings with their declared types, and the Kotlin
/// facts `dexrs-kotlin` fills in Phase 4.
///
/// Callee, field and enclosing-class signatures are not here; they come from the unit's
/// [`UnitSignatures`].
#[derive(Clone, Debug, PartialEq)]
pub struct DeclaredTypes {
    /// The method.
    pub method: MethodId,
    /// The types of the incoming values, aligned with
    /// [`MethodIr::params`](dexrs_ir::MethodIr::params): `this` first for an instance
    /// method (its class with its own type variables as arguments), then the
    /// parameters, generic where the method's signature applies.
    pub params: Vec<Type>,
    /// The result type, `Prim(Void)` for `void`.
    pub ret: Type,
    /// The declared type of each local variable range of the debug info, indexed like
    /// `meta.locals`: generic when its signature applies, `None` when it declares none.
    pub locals: Vec<Option<Type>>,
    /// The local bindings inference uses (`docs/IR.md` §6): the method's own, or none
    /// when they are withheld (the oracle of `docs/TYPES.md` §6 withholds them).
    pub bindings: Vec<LocalBinding>,
    /// Kotlin facts: `Some` for a method of a Kotlin unit, which `dexrs-decompile` fills
    /// from the Kotlin plan; `None` for Java code, whose nullability keeps the rules it
    /// had before Phase 4 ([`of_method`](Self::of_method) leaves it `None`).
    pub kotlin: Option<KotlinDecl>,
    /// The local variable signatures that were ignored, and why.
    pub ignored: Vec<IgnoredSignature>,
}

/// Kotlin facts about one method, in `dexrs-types` vocabulary, which `dexrs-kotlin`
/// builds from its metadata (`docs/KOTLIN.md` §2.3). This crate never names a
/// `dexrs-kotlin` type.
///
/// As [`DeclaredTypes::kotlin`] it marks a method of a Kotlin unit: [`infer`](crate::infer)
/// then computes nullability by the dataflow of `docs/KOTLIN.md` §2.3. As a callee's facts
/// ([`SignaturesBuilder::kotlin_methods`](crate::SignaturesBuilder::kotlin_methods)) its
/// [`ret`](Self::ret) gives a call's result its nullability.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct KotlinDecl {
    /// One entry per incoming value, aligned with [`DeclaredTypes::params`] (and
    /// [`MethodIr::params`](dexrs_ir::MethodIr::params)): `this` first for an instance
    /// method, then the descriptor's parameters, the extension receiver among them. A
    /// missing entry is read as [`KotlinSlot::default()`].
    pub params: Vec<KotlinSlot>,
    /// The result.
    pub ret: KotlinSlot,
    /// The extension receiver, when the function is an extension (it is also the first
    /// declared parameter of the JVM method, whose entry of [`params`](Self::params) is the
    /// one inference reads).
    pub receiver: Option<KotlinSlot>,
    /// The properties' backing fields the method reads, with what Kotlin declares for
    /// them.
    pub fields: Vec<(FieldId, KotlinSlot)>,
}

/// What Kotlin declares for one value: a type, when it refines the JVM one, its
/// nullability, and whether the metadata gives it as a platform type.
///
/// A synthetic slot (a `$default` mask, a `DefaultConstructorMarker`, `$completion`, a
/// composable's `Composer` and masks) is [`KotlinSlot::default()`]: no type, `Unknown`,
/// not flexible.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct KotlinSlot {
    /// The type, `None` to keep the JVM one. Inference never reads it: Kotlin facts change
    /// no type constraint (`docs/KOTLIN.md` §2.3); the printer does.
    pub ty: Option<Type>,
    /// Whether it may be `null`.
    pub nullability: Nullability,
    /// A platform type in metadata (a flexible `KmType`, `T!`): neither nullable nor
    /// non-null for the nullability dataflow, whatever [`nullability`](Self::nullability)
    /// says.
    pub flexible: bool,
}

impl KotlinSlot {
    /// A slot of this nullability, with no type and not flexible.
    #[must_use]
    pub const fn new(nullability: Nullability) -> Self {
        Self {
            ty: None,
            nullability,
            flexible: false,
        }
    }

    /// A platform type: `Unknown` and flexible, with no type.
    #[must_use]
    pub const fn platform() -> Self {
        Self {
            ty: None,
            nullability: Nullability::Unknown,
            flexible: true,
        }
    }

    /// What the nullability dataflow takes from the slot: its nullability, `Unknown` when
    /// it is flexible.
    #[must_use]
    pub const fn flow_nullability(&self) -> Nullability {
        if self.flexible {
            Nullability::Unknown
        } else {
            self.nullability
        }
    }
}

impl DeclaredTypes {
    /// The declarations of method `ir`, generic where `sigs` (which should hold the
    /// method through [`SignaturesBuilder::add_ir`](crate::SignaturesBuilder::add_ir) or
    /// [`add_method`](crate::SignaturesBuilder::add_method)) describes it, with the
    /// method's local bindings.
    #[must_use]
    pub fn of_method(ir: &MethodIr, program: &Program<'_>, sigs: &UnitSignatures) -> Self {
        let symbols = program.symbols();
        let sym = symbols.get_method(ir.method).copied();
        let proto = sym.and_then(|s| symbols.get_proto(s.proto));
        let generic = sigs.method(ir.method);
        let mut params = Vec::with_capacity(ir.params.len());
        let declared = proto.map_or(0, |p| p.params.len());
        if ir.params.len() > declared {
            if let Some(s) = sym {
                params.push(if sigs.class(s.class).is_some() {
                    sigs.this_type(s.class)
                } else {
                    Type::class(s.class)
                });
            }
        }
        if let Some(p) = proto {
            for (i, &t) in p.params.iter().enumerate() {
                let ty = generic
                    .and_then(|g| g.params.get(i).cloned())
                    .or_else(|| Type::of_descriptor(symbols, t))
                    .unwrap_or(Type::Bottom);
                params.push(ty);
            }
        }
        let ret = match (generic, proto) {
            (Some(g), _) => g.ret.clone(),
            (None, Some(p)) if symbols.prim(p.ret) == Some(Prim::Void) => Type::Prim(Prim::Void),
            (None, Some(p)) => Type::of_descriptor(symbols, p.ret).unwrap_or(Type::Bottom),
            (None, None) => Type::Bottom,
        };
        let mut ignored = Vec::new();
        let locals = ir
            .meta
            .locals
            .iter()
            .enumerate()
            .map(|(i, local)| {
                let erased = local.ty.and_then(|t| Type::of_descriptor(symbols, t));
                match sigs.local_type(program, ir.method, local) {
                    Ok(Some(t)) => Some(t),
                    Ok(None) => erased,
                    Err(reason) => {
                        ignored.push(IgnoredSignature {
                            member: SignedMember::Local {
                                method: ir.method,
                                local: u32::try_from(i).unwrap_or(u32::MAX),
                            },
                            reason,
                        });
                        erased
                    }
                }
            })
            .collect();
        Self {
            method: ir.method,
            params,
            ret,
            locals,
            bindings: ir.local_bindings.clone(),
            kotlin: None,
            ignored,
        }
    }

    /// The declarations of method `ir` by erasure alone: no signatures.
    #[must_use]
    pub fn erased(ir: &MethodIr, program: &Program<'_>) -> Self {
        Self::of_method(ir, program, &UnitSignatures::new())
    }

    /// The same declarations with the local bindings withheld.
    #[must_use]
    pub fn without_bindings(mut self) -> Self {
        self.bindings.clear();
        self
    }
}
