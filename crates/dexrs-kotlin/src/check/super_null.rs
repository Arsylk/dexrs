//! The nullability a Kotlin supertype gives the slots of an override (`docs/KOTLIN.md` §5.3).
//!
//! `class C : Mapper<A, B>` overrides `fun map(p: P): R` as `fun map(p: A): B`: each parameter
//! and the return is non-null, nullable, or what the class's type argument is. The function is
//! found by its exact JVM signature in the metadata of a supertype, or as the one function of
//! kotlin's `FunctionN`.

use std::collections::BTreeSet;

use dexrs_ast::{ClassAst, JType, JTypeArg, KType, KTypeArg};
use dexrs_idioms::UnitFacts;
use dexrs_ir::Fuel;
use dexrs_model::{MethodId, Overridden, TypeId};

use crate::km::{KmClass, KmClassifier, KmType, KmTypeProjection};
use crate::metadata::KotlinMetadata;
use crate::plan::{KotlinPlanned, RuntimeRole};

/// The supertypes a search visits at most.
const MAX_SUPERS: usize = 64;

/// Whether a slot's type is nullable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SlotNull {
    NotNull,
    Nullable,
    /// Not known: a platform type, a star projection.
    Unknown,
}

/// The slots of an overridden function.
pub(super) struct Slots {
    /// The JVM parameters: the extension receiver, when there is one, first.
    pub(super) params: Vec<SlotNull>,
    pub(super) ret: SlotNull,
}

/// A supertype and whether its type arguments are nullable.
pub(super) struct Super {
    class: SuperClass,
    args: Vec<SlotNull>,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum SuperClass {
    Class(TypeId),
    /// kotlin's function type of this many parameters.
    Function(usize),
}

/// The supertypes `c` prints with.
pub(super) fn supertypes(c: &ClassAst) -> Vec<Super> {
    if let Some(k) = c.kotlin.as_deref() {
        return k.supertypes.iter().filter_map(of_ktype).collect();
    }
    c.superclass
        .iter()
        .chain(&c.interfaces)
        .filter_map(|t| match t {
            JType::Class { ty, args, .. } => Some(Super {
                class: SuperClass::Class(*ty),
                args: args.iter().map(of_jarg).collect(),
            }),
            _ => None,
        })
        .collect()
}

fn of_ktype(t: &KType) -> Option<Super> {
    if let Some(f) = t.fun_type.as_deref() {
        if f.suspend || f.composable {
            return None;
        }
        let params = f.receiver.iter().chain(&f.params);
        let args: Vec<SlotNull> = params.chain([&f.ret]).map(null_of).collect();
        return Some(Super {
            class: SuperClass::Function(args.len() - 1),
            args,
        });
    }
    let JType::Class { ty, args, .. } = &t.ty else {
        return None;
    };
    Some(Super {
        class: SuperClass::Class(*ty),
        args: if t.args.is_empty() {
            args.iter().map(of_jarg).collect()
        } else {
            t.args
                .iter()
                .map(|a| match a {
                    KTypeArg::Star => SlotNull::Unknown,
                    KTypeArg::In(t) | KTypeArg::Out(t) | KTypeArg::Type(t) => null_of(t),
                })
                .collect()
        },
    })
}

const fn null_of(t: &KType) -> SlotNull {
    if t.flexible {
        SlotNull::Unknown
    } else if t.nullable {
        SlotNull::Nullable
    } else {
        SlotNull::NotNull
    }
}

/// A Java type argument prints without `?` (`KType::args`).
fn of_jarg(a: &JTypeArg) -> SlotNull {
    match a {
        JTypeArg::Any => SlotNull::Unknown,
        JTypeArg::Type(JType::Wildcard(_)) => SlotNull::Nullable,
        JTypeArg::Type(_) | JTypeArg::Extends(_) | JTypeArg::Super(_) => SlotNull::NotNull,
    }
}

/// The slots of the Kotlin function method `m` overrides in one of `supers` or their
/// supertypes, or of the Java method it overrides; `None` when neither is known, or the fuel ran
/// out.
pub(super) fn overridden(
    facts: &UnitFacts<'_>,
    planned: &KotlinPlanned,
    supers: &[Super],
    m: MethodId,
    fuel: &mut Fuel,
) -> Option<Slots> {
    let s = facts.program.symbols();
    let sym = s.get_method(m)?;
    let name = s.get_string(sym.name)?;
    let arity = s.get_proto(sym.proto)?.params.len();
    let descriptor = s.proto_descriptor(sym.proto);
    let mut seen: BTreeSet<SuperClass> = BTreeSet::new();
    let mut open: Vec<Super> = supers
        .iter()
        .rev()
        .map(|x| Super {
            class: x.class,
            args: x.args.clone(),
        })
        .collect();
    // A Java supertype says nothing about `null`.
    let java = || {
        let kotlin = |t: TypeId| {
            facts
                .program
                .class_id(t)
                .is_some_and(|c| planned.program.is_kotlin_class(c))
                || planned.program.library().declares_class(t)
        };
        let over = facts.program.overridden_by(m);
        let declared_in_java = !over.is_empty()
            && over.iter().all(|o| match o {
                Overridden::Method(id) => !kotlin(s.method(*id).class),
                Overridden::Framework { ty, .. } => {
                    !kotlin(*ty) && !s.type_desc(*ty).starts_with("Lkotlin/")
                }
            });
        declared_in_java.then(|| Slots {
            params: vec![SlotNull::Unknown; arity],
            ret: SlotNull::Unknown,
        })
    };
    while let Some(sup) = open.pop() {
        fuel.consume(1).ok()?;
        if !seen.insert(sup.class) || seen.len() > MAX_SUPERS {
            continue;
        }
        let class = match sup.class {
            SuperClass::Function(n) => {
                if n == arity && is_function_invoke(facts, planned, m, None) {
                    return function_slots(&sup.args);
                }
                continue;
            }
            SuperClass::Class(ty) => {
                if sup.args.len() == arity + 1 && is_function_invoke(facts, planned, m, Some(ty)) {
                    return function_slots(&sup.args);
                }
                let Some(class) = metadata(facts, planned, ty) else {
                    continue;
                };
                class
            }
        };
        let slot = |t: &KmType| slot_of(t, class, &sup.args);
        let declared = class.functions.iter().find(|f| {
            f.signature
                .as_ref()
                .is_some_and(|x| x.name == name && x.descriptor == descriptor)
        });
        if let Some(f) = declared {
            if f.flags.is_suspend() || !f.context_parameters.is_empty() {
                return None;
            }
            let values = f.value_parameters.iter().map(|p| &p.type_);
            return Some(Slots {
                params: f
                    .receiver_parameter_type
                    .iter()
                    .chain(values)
                    .map(slot)
                    .collect(),
                ret: slot(&f.return_type),
            });
        }
        for t in class.supertypes.iter().rev() {
            let KmClassifier::Class(n) = &t.classifier else {
                continue;
            };
            let args: Vec<SlotNull> = t
                .arguments
                .iter()
                .map(|a| match a {
                    KmTypeProjection::Star => SlotNull::Unknown,
                    KmTypeProjection::Type { type_, .. } => slot(type_),
                })
                .collect();
            let function = n
                .strip_prefix("kotlin/Function")
                .and_then(|r| r.parse::<usize>().ok());
            let class = if let Some(n) = function {
                SuperClass::Function(n)
            } else {
                let (desc, _) = crate::pass::metadata::km_ast::kotlin_class_to_jvm(n);
                match s.lookup_type(&desc) {
                    Some(ty) => SuperClass::Class(ty),
                    None => continue,
                }
            };
            open.push(Super { class, args });
        }
    }
    java()
}

fn function_slots(args: &[SlotNull]) -> Option<Slots> {
    let (&ret, params) = args.split_last()?;
    Some(Slots {
        params: params.to_vec(),
        ret,
    })
}

/// Whether `m` has the name and descriptor of the function of kotlin's `FunctionN` interface
/// `ty` (of any, without `ty`).
fn is_function_invoke(
    facts: &UnitFacts<'_>,
    planned: &KotlinPlanned,
    m: MethodId,
    ty: Option<TypeId>,
) -> bool {
    let s = facts.program.symbols();
    let sym = s.method(m);
    let family = planned.program.runtime().types(RuntimeRole::FunctionFamily);
    family
        .iter()
        .filter(|&&t| ty.is_none_or(|x| x == t))
        .any(|&t| match facts.program.class(t) {
            Some(c) => c.methods.iter().any(|d| {
                let x = s.method(d.id);
                d.access.is_abstract() && x.name == sym.name && x.proto == sym.proto
            }),
            None => s.get_string(sym.name) == Some("invoke"),
        })
}

fn metadata<'k>(
    facts: &UnitFacts<'_>,
    planned: &'k KotlinPlanned,
    ty: TypeId,
) -> Option<&'k KmClass> {
    let program = &planned.program;
    let class = facts
        .program
        .class_id(ty)
        .and_then(|c| program.metadata(c))
        .or_else(|| program.library().metadata(ty))?;
    match &class.metadata {
        KotlinMetadata::Class(c) => Some(c),
        _ => None,
    }
}

/// What `t`, written in a member of `class`, is where the class's type arguments are `args`.
fn slot_of(t: &KmType, class: &KmClass, args: &[SlotNull]) -> SlotNull {
    if t.flexible_type_upper_bound.is_some() {
        return SlotNull::Unknown;
    }
    let KmClassifier::TypeParameter(id) = t.classifier else {
        return if t.is_nullable() {
            SlotNull::Nullable
        } else {
            SlotNull::NotNull
        };
    };
    if t.flags.is_definitely_non_null() {
        return SlotNull::NotNull;
    }
    if t.is_nullable() {
        return SlotNull::Nullable;
    }
    class
        .type_parameters
        .iter()
        .position(|p| p.id == id)
        .and_then(|i| args.get(i))
        .copied()
        .unwrap_or(SlotNull::Unknown)
}
