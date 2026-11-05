//! JVM class-file declarations reader: constant pool, members, signatures,
//! attributes.
//!
//! [`ClassFile::parse`] reads the declarations of one class file from its
//! bytes, as `docs/DECOMPILE.md` §3 asks of framework knowledge: the
//! constant pool with every tag of JVMS §4.4 (`Dynamic`, `Module` and
//! `Package` included), the access flags, this class, its superclass and
//! interfaces, the fields (name, descriptor, access, `Signature`,
//! `ConstantValue`), the methods (name, descriptor, access, `Signature`,
//! `Exceptions`, `MethodParameters`, `AnnotationDefault`), runtime-visible
//! and invisible annotations and parameter annotations with their element
//! values in full (JVMS §4.7.16), and the class attributes `Signature`,
//! `InnerClasses`, `EnclosingMethod`, `NestHost`, `NestMembers`, `Record`
//! and `PermittedSubclasses`. Every other attribute, `Code` included, is
//! checked to lie within the file and kept as raw bytes
//! ([`CfAttribute`]).
//!
//! A leaf crate with the rules of `dexrs-format`: zero copy (strings
//! borrow the input as [`CpUtf8`], decoded from modified UTF-8 only when
//! asked), no dependencies, every offset checked, errors with byte
//! positions ([`ClassOffset`]). Counts read from the file never reserve
//! more records than the remaining bytes can hold. Inside an element value
//! the bytes still owed to the enclosing arrays and annotations are not
//! counted as remaining, so nested containers together reserve no more
//! than one could. JARs, `.jmod` files
//! (after their 4-byte `JM` header) and `lib/ct.sym` are ZIP archives; their
//! callers open them with `dexrs-container` and pass each `.class` or
//! `.sig` entry here.
//!
//! # Checks
//!
//! Parsing follows the format checks of JVMS §4.8 that concern this
//! structure: every constant pool reference names an entry of the kind it
//! requires (index 0 only where the format allows "none"), `Long` and
//! `Double` take two slots, a `MethodHandle` names a member reference of
//! its kind's family, each decoded attribute's content fills exactly its
//! `attribute_length`, a decoded attribute appears at most once per
//! table, element values nest at most [`MAX_ELEMENT_DEPTH`] deep, and no
//! byte follows the last attribute. Descriptors and signatures are kept as
//! text and not parsed; no version is refused, and attributes are
//! recognised by name in every version, as javap does.
//!
//! # Equality
//!
//! Types that refer to the constant pool ([`CpUtf8`], [`CpClass`],
//! [`CpValue`], [`CfElementValue`], ...) compare what they denote, not
//! where the pool or the file holds it, so the same declaration read from
//! two class files compares equal even when their pools differ. The
//! indices and positions stay available as fields for tools that need
//! them.
//!
//! - [`CfField`], [`CfMethod`] and [`CfRecordComponent`] compare their
//!   declaration: access, name, descriptor and every decoded attribute.
//!   They leave out `offset` and the raw `attributes`, since `Code` and the
//!   other undecoded attributes differ between an original and a recompiled
//!   class file that declare the same member.
//! - [`CfAnnotation`] compares its type and its element values matched by
//!   name, in any order, as `Annotation.equals` does: d8 sorts the pairs by
//!   name where javac keeps source order.
//! - Annotation lists inside those structs compare in any order, matched by
//!   type, because d8 also sorts annotations by type. A list on its own (a
//!   field such as [`CfField::visible_annotations`], or
//!   [`ClassFile::visible_annotations`]) is a `Vec` or slice whose `==`
//!   compares position by position; compare such lists with
//!   [`same_annotations`].
//! - [`CfAttribute`] compares its name and raw content, which holds pool
//!   indices as they are.
//!
//! Floating-point constants compare by bits: `NaN` equals itself and `0.0`
//! differs from `-0.0`.
//!
//! # Example
//!
//! ```no_run
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! let bytes = std::fs::read("Example.class")?;
//! let class = dexrs_classfile::ClassFile::parse(&bytes)?;
//! println!("{} extends {:?}", class.name(), class.super_class().map(|c| c.name.to_string()));
//! for method in class.methods() {
//!     println!("  {}{} {}", method.name, method.descriptor, method.access);
//! }
//! # Ok(()) }
//! ```

#![forbid(unsafe_code)]
// Tests assert on inputs they built themselves, so unwrap, indexing and panic are the intended
// failure mode there. The lints stay on for the library build, which --all-targets also runs.
#![cfg_attr(
    test,
    allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::indexing_slicing,
        clippy::panic
    )
)]

pub mod access;
pub mod annotations;
mod bytes;
pub mod class;
pub mod error;
pub mod mutf8;
pub mod pool;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod testutil;

pub use access::JvmAccess;
pub use annotations::{
    CfAnnotation, CfConstTag, CfElementPair, CfElementValue, MAX_ELEMENT_DEPTH, same_annotations,
};
pub use class::{
    CLASS_MAGIC, CfAttribute, CfConstant, CfEnclosingMethod, CfField, CfInnerClass, CfMethod,
    CfMethodParameter, CfRecordComponent, ClassFile,
};
pub use error::{ClassOffset, Error, Mutf8Defect, Result};
pub use mutf8::{CpUtf8, Mutf8Units, encode_mutf8, push_mutf8_unit};
pub use pool::{
    ConstantPool, CpClass, CpEntries, CpEntry, CpHandleKind, CpIndex, CpNameAndType, CpTag, CpValue,
};
