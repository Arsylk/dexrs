//! Leftover static members of a Kotlin class (`docs/KOTLIN.md` §5.2).
//!
//! Kotlin declares no static member in a class. A static no pass folded (R8 merges lambda
//! classes of many units into one and leaves their bodies behind; a `private const` keeps its
//! field) prints in the class's companion object, or in a companion of its own when the class
//! has none: a method as `@JvmStatic` and a field as `const`, `private` or `@JvmField`, each of
//! which kotlinc compiles to a static member of the *outer* class with the same name and
//! descriptor. Callers in Java and in other Kotlin files (`Outer.m(..)`) bind as before.
//!
//! The members stay on their class in the AST, so nothing but the text depends on this.
//! Where no companion may stand (an inner, local or anonymous class) or a name would clash,
//! the member prints with a "no Kotlin form" marker.

use dexrs_model::{ClassId, FieldId, MethodId, TypeId};

use super::decl::{Container, KtPlace};
use crate::alias::ClassNesting;
use crate::expr::{Expr, ExprKind};
use crate::kotlin::{JavaFold, JvmAnnotation, KClassKind, KFlags, KInit};
use crate::literal::Literal;
use crate::print::{Frame, Printer};
use crate::stmt::{Body, Stmt};
use crate::ty::JType;
use crate::unit::{ClassAst, FieldAst, JClassKind, JParam, MemberAst, MethodAst, MethodKind};
use crate::verify::kotlin::stmts_have;

/// Where the leftover statics of a class print.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum StaticHome {
    /// In the class's own companion object.
    Companion(ClassId),
    /// In a `companion object` written for them.
    New,
    /// Nowhere: each prints in the class with a marker.
    Nowhere,
}

/// How a static `final` field without an initialiser gets its value.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum LateInit {
    /// No `init` block stores it: it keeps the JVM default.
    Never,
    /// Exactly one store, which every run of the `init` blocks reaches.
    Definite,
    /// A store kotlinc's definite-assignment analysis may reject.
    Unclear,
}

/// The `init` block being printed whose stores may initialise a `val` of the companion:
/// Kotlin takes `this.x = ..` as the initialisation and `Outer.x = ..` as a reassignment.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::print) struct StaticInitScope {
    /// The class whose leftover statics the companion holds.
    owner: TypeId,
    /// The frames and lambdas open at the block's own level.
    frames: usize,
    lambdas: usize,
}

/// Whether member `m` of `c` is a static member a Kotlin class cannot declare. An enum
/// constant is an entry, and a value class's static `f-impl(this, ..)` that got a Kotlin
/// declaration prints as the instance function it implements.
pub(super) fn is_leftover_static(c: &ClassAst, m: &MemberAst) -> bool {
    let value_class = || {
        c.kotlin
            .as_deref()
            .is_some_and(|d| d.modifiers.flags.contains(KFlags::VALUE))
    };
    match m {
        MemberAst::Field(f) => f.access.is_static() && !f.access.is_enum(),
        MemberAst::Method(x) => {
            x.kind == MethodKind::StaticInit
                || (x.kind == MethodKind::Static && (x.kotlin.is_none() || !value_class()))
        }
        MemberAst::Synth(x) => x.access.is_static() && !x.constructor,
        MemberAst::Class(_) => false,
    }
}

/// Whether `c` prints as an `object` or `companion object` by its declaration.
fn is_object_decl(c: &ClassAst) -> bool {
    c.kotlin.as_deref().is_some_and(|d| {
        matches!(
            d.kind,
            KClassKind::Object | KClassKind::DataObject | KClassKind::Companion(_)
        )
    })
}

impl<'a> Printer<'a> {
    fn kt_leftovers<'b>(&'b self, c: &'b ClassAst) -> impl Iterator<Item = &'b MemberAst> + 'b {
        c.members
            .iter()
            .filter(|m| is_leftover_static(c, m) && self.member_visible_decl(m))
    }

    /// Whether `c`, printed from its JVM declaration, only holds statics: no constructor
    /// (so no instance and no subclass exists), no supertype and no instance member. Such a
    /// class (a `$WhenMappings` table some use of which stayed) is a Kotlin `object`.
    pub(super) fn kt_is_static_holder(&self, c: &ClassAst, place: KtPlace) -> bool {
        place != KtPlace::Local
            && c.kotlin.is_none()
            && c.kind == JClassKind::Class
            && (place == KtPlace::Top || !self.kt_in_inner_class())
            && c.type_params.is_empty()
            && c.interfaces.is_empty()
            && c.superclass
                .as_ref()
                .is_none_or(|s| self.is_java_lang(Some(s), "Object"))
            && c.members.iter().all(|m| is_leftover_static(c, m))
            && self.kt_leftovers(c).next().is_some()
    }

    /// Whether a class being printed is `inner`: it can hold no `object`.
    fn kt_in_inner_class(&self) -> bool {
        self.frames.iter().any(|f| match f {
            Frame::Class(c) => c
                .kotlin
                .as_deref()
                .is_some_and(|d| d.modifiers.flags.contains(KFlags::INNER)),
            Frame::Code(_) => false,
        })
    }

    /// Where the leftover statics of `c` print; `None` when it has none. `place` is `None`
    /// for the body of an anonymous object.
    pub(super) fn kt_static_home(
        &self,
        c: &ClassAst,
        place: Option<KtPlace>,
    ) -> Option<StaticHome> {
        self.kt_leftovers(c).next()?;
        let inner = match c.kotlin.as_deref() {
            Some(d) => d.modifiers.flags.contains(KFlags::INNER),
            None => {
                place == Some(KtPlace::Member)
                    && c.kind == JClassKind::Class
                    && !c.access.is_static()
            }
        };
        if inner || matches!(place, None | Some(KtPlace::Local)) || self.kt_in_inner_class() {
            return Some(StaticHome::Nowhere);
        }
        if let Some(id) = c.kotlin.as_deref().and_then(|d| d.companion) {
            let prints = c
                .members
                .iter()
                .any(|m| matches!(m, MemberAst::Class(x) if *x == id))
                && self
                    .classes
                    .get(&id)
                    .is_some_and(|k| k.hidden.is_none() && is_object_decl(k));
            return Some(if prints {
                StaticHome::Companion(id)
            } else {
                StaticHome::Nowhere
            });
        }
        // A new companion declares the class and the static field `Companion`.
        let taken = c.members.iter().any(|m| match m {
            MemberAst::Class(id) => self
                .classes
                .get(id)
                .is_some_and(|k| k.hidden.is_none() && self.simple_name(k.ty) == "Companion"),
            MemberAst::Field(f) => {
                f.hidden.is_none() && self.aliases.field_name(self.symbols, f.id) == "Companion"
            }
            MemberAst::Method(_) | MemberAst::Synth(_) => false,
        });
        Some(if taken {
            StaticHome::Nowhere
        } else {
            StaticHome::New
        })
    }

    /// The class whose leftover statics print in companion `c`, being printed inside it.
    pub(super) fn kt_statics_owner(&self, c: &ClassAst) -> Option<&'a ClassAst> {
        let mut classes = self.frames.iter().rev().filter_map(|f| match f {
            Frame::Class(x) => Some(*x),
            Frame::Code(_) => None,
        });
        classes.find(|x| x.id == c.id)?;
        let outer = classes.next()?;
        (outer.kotlin.as_deref()?.companion == Some(c.id)
            && self.kt_leftovers(outer).next().is_some())
        .then_some(outer)
    }

    /// Whether `c` is an `inner`, local or anonymous class, which holds no companion: its
    /// statics stay in its body, and a bare name reaches them there.
    fn kt_is_homeless(&self, c: &ClassAst) -> bool {
        let nesting = self.aliases.class_name(self.symbols, c.ty).nesting;
        if matches!(nesting, ClassNesting::Local | ClassNesting::Anonymous) {
            return true;
        }
        match c.kotlin.as_deref() {
            Some(d) => d.modifiers.flags.contains(KFlags::INNER),
            None => {
                nesting == ClassNesting::Member
                    && c.kind == JClassKind::Class
                    && !c.access.is_static()
                    && c.methods().any(|m| m.kind == MethodKind::Constructor)
            }
        }
    }

    /// Records the classes of the unit whose leftover statics print outside the class body,
    /// so references to them name the class: a bare name binds to an instance member of the
    /// same name first.
    pub(super) fn kt_collect_static_owners(&mut self) {
        let facade = self
            .unit
            .kotlin
            .as_ref()
            .is_some_and(|k| k.facade.is_some())
            .then_some(self.unit.top);
        let owners = self
            .unit
            .classes
            .iter()
            .filter(|c| c.hidden.is_none() && !is_object_decl(c) && Some(c.id) != facade)
            .filter(|c| !self.kt_is_homeless(c))
            .filter(|c| self.kt_leftovers(c).next().is_some())
            .map(|c| c.ty)
            .collect();
        self.ktp.static_owners = owners;
    }

    /// Whether a static member of `owner` is written `Owner.member` here.
    pub(super) fn kt_static_qualified(&self, owner: TypeId) -> bool {
        !self.is_current(owner) || self.ktp.static_owners.contains(&owner)
    }

    /// Writes `Owner.Companion` before the `::` of a reference to leftover static `m` of the
    /// unit (`Owner::m` names an instance member) and returns true; false, having written
    /// nothing, for every other method.
    pub(super) fn kt_static_ref_owner(&mut self, m: MethodId) -> bool {
        let Some(owner) = self.symbols.get_method(m).map(|s| s.class) else {
            return false;
        };
        if !self.ktp.static_owners.contains(&owner) {
            return false;
        }
        let Some(c) = self.unit.classes.iter().find(|c| c.ty == owner) else {
            return false;
        };
        let leftover = self
            .kt_leftovers(c)
            .any(|x| matches!(x, MemberAst::Method(x) if x.id == m));
        if !leftover {
            return false;
        }
        let name = self
            .kt_printed_companion(c)
            .and_then(|k| match &k.kotlin.as_deref()?.kind {
                KClassKind::Companion(Some(n)) => Some(n.clone()),
                _ => None,
            })
            .unwrap_or_else(|| "Companion".into());
        self.kt_class_ref(owner);
        self.out.w(".");
        self.kt_ident(&name);
        true
    }

    /// Whether a store to a static field of `owner` here initialises the companion's own
    /// property ([`StaticInitScope`]).
    pub(super) fn kt_initialises_static(&self, owner: TypeId) -> bool {
        self.ktp.static_init
            == Some(StaticInitScope {
                owner,
                frames: self.frames.len(),
                lambdas: self.ktp.lambdas.len(),
            })
    }

    /// Enters an `init` block of the companion holding `owner`'s statics; the caller puts
    /// the returned scope back.
    pub(super) fn kt_enter_static_init(&mut self, owner: TypeId) -> Option<StaticInitScope> {
        let scope = StaticInitScope {
            owner,
            frames: self.frames.len(),
            lambdas: self.ktp.lambdas.len(),
        };
        self.ktp.static_init.replace(scope)
    }

    /// Prints `companion object { .. }` holding the leftover statics of `c`.
    pub(super) fn kt_static_companion(&mut self, c: &'a ClassAst, first: &mut bool) {
        if !*first {
            self.out.nl();
        }
        *first = false;
        self.out.w("companion object {");
        self.out.nl();
        self.out.indent += 1;
        let mut inner_first = true;
        self.kt_static_fields(c, &mut inner_first);
        self.kt_static_code(c, &mut inner_first);
        self.out.indent -= 1;
        self.out.w("}");
        self.out.nl();
    }

    /// Prints the leftover static fields of `c`: before every `init` block and property of
    /// the companion, so that a store finds its property declared.
    pub(super) fn kt_static_fields(&mut self, c: &'a ClassAst, first: &mut bool) {
        for m in &c.members {
            if let MemberAst::Field(f) = m {
                if is_leftover_static(c, m) && self.member_visible_decl(m) {
                    *first = false;
                    self.kt_field_decl(c, f, Container::Statics);
                }
            }
        }
    }

    /// Prints the leftover static initialiser of `c`, then its static methods.
    pub(super) fn kt_static_code(&mut self, c: &'a ClassAst, first: &mut bool) {
        let is_init =
            |m: &MemberAst| matches!(m, MemberAst::Method(x) if x.kind == MethodKind::StaticInit);
        for init in [true, false] {
            for m in &c.members {
                if !is_leftover_static(c, m) || !self.member_visible_decl(m) || is_init(m) != init {
                    continue;
                }
                if matches!(m, MemberAst::Field(_)) {
                    continue;
                }
                if !*first {
                    self.out.nl();
                }
                *first = false;
                match m {
                    MemberAst::Method(x) => self.kt_method_decl(c, x, Container::Statics),
                    MemberAst::Synth(x) => self.kt_synth_method_decl(c, x, Container::Statics),
                    MemberAst::Field(_) | MemberAst::Class(_) => {}
                }
            }
        }
    }

    /// The printed companion of `c`, when it is a class of its own.
    fn kt_printed_companion(&self, c: &ClassAst) -> Option<&'a ClassAst> {
        let id = c.kotlin.as_deref()?.companion?;
        self.classes.get(&id).copied()
    }

    /// Whether no value but `null` has both JVM types: different primitives, or two classes
    /// neither of which extends the other, as far as the supertypes recorded tell.
    fn kt_disjoint(&self, a: &JType, b: &JType) -> bool {
        if a == b {
            return false;
        }
        if a.is_primitive() && b.is_primitive() {
            return true;
        }
        let (Some(x), Some(y)) = (a.class_id(), b.class_id()) else {
            return false;
        };
        let class = |t| !self.env.supertypes(t).is_empty() && !self.env.is_interface(t);
        class(x)
            && class(y)
            && !self.env.any_in_walk(x, |t| t == y)
            && !self.env.any_in_walk(y, |t| t == x)
    }

    /// Writes `@JvmStatic ` before leftover static method `name` of `c`, or the marker of a
    /// method that cannot join the companion.
    pub(super) fn kt_jvm_static(
        &mut self,
        c: &ClassAst,
        name: &str,
        (params, body): (&[JParam], &Body),
        public: bool,
        native: bool,
    ) {
        // The companion's own functions share the overload set, and their JVM signatures: a
        // call must not be able to take either.
        let overlap = |m: &MethodAst| {
            m.params.len() == params.len()
                && m.params.iter().zip(params).all(|(x, y)| {
                    let (x, y) = (m.body.local(x.local), body.local(y.local));
                    !matches!((x, y), (Some(x), Some(y)) if self.kt_disjoint(&x.ty, &y.ty))
                })
        };
        let clash = self.kt_printed_companion(c).is_some_and(|k| {
            k.methods().any(|m| {
                m.hidden.is_none()
                    && overlap(m)
                    && (self.aliases.method_name(self.symbols, m.id) == name
                        || m.kotlin.as_deref().is_some_and(|f| {
                            &*f.name == name
                                || f.modifiers
                                    .jvm
                                    .iter()
                                    .any(|j| matches!(j, JvmAnnotation::Name(n) if &**n == name))
                        }))
            })
        });
        if clash {
            self.kt_decl_no_form("static method clashing with a companion member");
            return;
        }
        if c.kind.is_interface() {
            // `@JvmStatic` in an interface's companion must be public and have a body. A
            // private static is called from the unit only, so it needs no static twin.
            if native {
                self.kt_decl_no_form("native static method in an interface");
                return;
            }
            if !public {
                return;
            }
        }
        self.out.w("@JvmStatic ");
    }

    /// The marker of leftover static field `f` of `c` that cannot join the companion.
    pub(super) fn kt_static_field_refusal(
        &self,
        c: &ClassAst,
        f: &FieldAst,
    ) -> Option<&'static str> {
        let companion = self.kt_printed_companion(c);
        let name = self.aliases.field_name(self.symbols, f.id);
        if let Some(d) = companion.and_then(|k| k.kotlin.as_deref()) {
            let own = match &d.kind {
                KClassKind::Companion(Some(n)) => &**n,
                _ => "Companion",
            };
            // `Outer.name` would name the companion itself, or its property.
            if own == name || d.properties.iter().any(|p| &*p.name == name) {
                return Some("static field clashing with a companion member");
            }
            // Both had their initialiser taken from the same `<clinit>`; printed apart, the
            // field would no longer run in its place among the companion's properties.
            let folded = |id: FieldId| {
                c.folds
                    .iter()
                    .any(|x| matches!(x, JavaFold::FieldInit { field, .. } if *field == id))
            };
            if f.init.is_some()
                && folded(f.id)
                && d.properties.iter().any(|p| {
                    p.field.is_some_and(folded)
                        && p.init
                            .as_ref()
                            .is_some_and(|e| !matches!(e.kind, ExprKind::Lit(_)))
                })
            {
                return Some("static field initialised among the companion's properties");
            }
        }
        // kotlinc wants every property of an interface's companion public, final and
        // `@JvmField` as soon as one is.
        if c.kind.is_interface()
            && !self.kt_interface_consts(c)
            && (companion.is_some()
                || c.fields()
                    .any(|x| x.hidden.is_none() && !(x.access.is_public() && x.access.is_final())))
        {
            return Some("static field in an interface");
        }
        None
    }

    /// Whether every leftover static field of interface `c` is a `const`.
    fn kt_interface_consts(&self, c: &ClassAst) -> bool {
        c.fields()
            .filter(|f| f.hidden.is_none())
            .all(|f| self.kt_is_const_field(f))
    }

    /// Whether leftover static field `f` of `c` prints as `const`.
    pub(super) fn kt_static_is_const(&self, c: &ClassAst, f: &FieldAst) -> bool {
        self.kt_is_const_field(f) && (!c.kind.is_interface() || self.kt_interface_consts(c))
    }

    /// Whether static field `f` is a compile-time constant: `final`, of a primitive type or
    /// `String`, with a literal value.
    pub(super) fn kt_is_const_field(&self, f: &FieldAst) -> bool {
        let a = f.access;
        a.is_static()
            && a.is_final()
            && !a.is_transient()
            && !a.is_volatile()
            && matches!(
                f.init.as_ref().map(|e| &e.kind),
                Some(ExprKind::Lit(l)) if !matches!(l, Literal::Null)
            )
            && (f.ty.is_primitive() || self.is_java_lang(Some(&f.ty), "String"))
    }

    /// The code of the `init` blocks printed after the leftover static fields of `c`, block by
    /// block.
    fn kt_static_init_blocks<'b>(&'b self, c: &'b ClassAst) -> impl Iterator<Item = &'b [Stmt]> {
        let own = self
            .kt_printed_companion(c)
            .and_then(|k| k.kotlin.as_deref())
            .into_iter()
            .flat_map(|d| &d.init_order)
            .filter_map(|i| match i {
                KInit::Block(b) => Some(b.as_slice()),
                KInit::Property(_) => None,
            });
        let clinit = c
            .methods()
            .filter(|m| m.kind == MethodKind::StaticInit && m.hidden.is_none())
            .map(|m| m.body.stmts.as_slice());
        own.chain(clinit)
    }

    /// Whether `final` static field `f` of `c` only ever holds a fresh object or array (a
    /// function-reference class's own instance, a `$WhenMappings` table): it prints with a
    /// non-null type, which the checker's platform type for it fits.
    pub(super) fn kt_static_is_fresh(&self, c: &ClassAst, f: &FieldAst) -> bool {
        if !f.access.is_final() {
            return false;
        }
        if let Some(init) = &f.init {
            return is_fresh(init);
        }
        if self.kt_static_late_init(c, f.id) != LateInit::Definite {
            return false;
        }
        self.kt_static_init_blocks(c).any(|block| {
            let Some(value) = block.iter().find_map(|s| stored_static(s, f.id)) else {
                return false;
            };
            let ExprKind::Local(l) = value.kind else {
                return is_fresh(value);
            };
            // `val arr = IntArray(n); ..; f = arr`
            block.iter().any(|s| {
                matches!(s, Stmt::Declare { local, init: Some(e) } if *local == l && is_fresh(e))
            }) && !stmts_have(block, &|e| {
                matches!(&e.kind, ExprKind::Assign { target, .. }
                    if matches!(target.kind, ExprKind::Local(x) if x == l))
            })
        })
    }

    /// How the `init` blocks printed after leftover static field `f` of `c` initialise it.
    pub(super) fn kt_static_late_init(&self, c: &ClassAst, f: FieldId) -> LateInit {
        let mut definite = 0usize;
        let mut other = false;
        for s in self.kt_static_init_blocks(c).flatten() {
            if stored_static(s, f).is_some() {
                definite += 1;
            } else if stmts_have(std::slice::from_ref(s), &|e| {
                matches!(&e.kind, ExprKind::Assign { target, .. }
                    if matches!(target.kind, ExprKind::Field { obj: None, field } if field == f))
            }) {
                other = true;
            }
        }
        match (definite, other) {
            (0, false) => LateInit::Never,
            (1, false) => LateInit::Definite,
            _ => LateInit::Unclear,
        }
    }
}

/// The value statement `s` stores when it is `f = <value>` for static field `f`.
fn stored_static(s: &Stmt, f: FieldId) -> Option<&Expr> {
    let Stmt::Expr(e) = s else {
        return None;
    };
    match &e.kind {
        ExprKind::Assign {
            target,
            op: None,
            value,
        } if matches!(target.kind, ExprKind::Field { obj: None, field } if field == f) => {
            Some(value)
        }
        _ => None,
    }
}

/// Whether `e` creates an object or array.
fn is_fresh(e: &Expr) -> bool {
    matches!(
        e.kind,
        ExprKind::New { .. }
            | ExprKind::KNew(_)
            | ExprKind::NewArray { .. }
            | ExprKind::ArrayLit(_)
    )
}

/// Whether `stmts` hold a `return`, which no `init` block may.
pub(super) fn has_return(stmts: &[Stmt]) -> bool {
    fn list(stmts: &[Stmt], depth: usize) -> bool {
        depth > crate::MAX_DEPTH
            || stmts.iter().any(|s| {
                matches!(s, Stmt::Return(_)) || s.child_lists().any(|l| list(l, depth + 1))
            })
    }
    list(stmts, 0)
}
