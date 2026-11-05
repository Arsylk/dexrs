//! Generic signatures: the complete grammar of JVMS §4.7.9.1.
//!
//! A `Signature` attribute (in DEX, a `dalvik.annotation.Signature` annotation whose
//! parts the declarations view joins) holds one of three kinds of signature:
//!
//! - a class signature ([`parse_class`]): the type parameters, the generic superclass and
//!   the generic superinterfaces, `<T:Ljava/lang/Object;>Ljava/lang/Object;Ljava/lang/Comparable<TT;>;`;
//! - a method signature ([`parse_method`]): type parameters, parameter types, the result
//!   and the thrown types, `<T:Ljava/lang/Object;>(Ljava/util/List<TT;>;)TT;^TX;`;
//! - a field signature ([`parse_field`]): one reference type, `Ljava/util/Map<TK;TV;>;`,
//!   which is also the form of a local variable's signature in the debug info.
//!
//! The parser builds a syntax tree that names classes and type variables by their text;
//! [`UnitSignatures`](crate::UnitSignatures) resolves it against a program. It accepts
//! exactly the grammar: an identifier is a non-empty run of characters other than `.`,
//! `;`, `[`, `/`, `<`, `>` and `:`, every list the grammar requires to be non-empty is,
//! and nothing may follow the signature. Malformed input is an
//! [`Error::Signature`] with the byte position where the grammar was broken. Nesting of
//! type arguments is bounded by [`MAX_NESTING`] and array dimensions by 255 (JVMS §4.4.1),
//! so hostile input cannot exhaust the stack.
//!
//! Every tree prints back as the canonical signature text through `Display`: parsing a
//! well-formed signature and printing it gives the same text.

use core::fmt;

use dexrs_model::Prim;

use crate::error::{Error, Result};

/// The deepest nesting of type arguments a signature may have: a type argument list
/// inside a type argument list counts one level, and so does a bound inside a type
/// parameter.
pub const MAX_NESTING: usize = 64;

/// A type as a signature spells it: JVMS `JavaTypeSignature`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum SigType {
    /// A primitive type: `B C D F I J S Z`.
    Base(Prim),
    /// A class or interface type, possibly parameterized: `Ljava/util/List<TE;>;`.
    Class(SigClass),
    /// A type variable: `TT;`.
    TypeVar(Box<str>),
    /// An array type: `[I`, `[[TT;`.
    Array {
        /// The number of dimensions, at least 1.
        dims: u8,
        /// The element type, never itself an array.
        elem: Box<SigType>,
    },
}

/// A class type signature: a package and the chain of simple class types from the
/// outermost class to the named one, each with its own type arguments
/// (`Ljava/util/Map<TK;TV;>.Entry<TK;TV;>;` names `java/util/Map$Entry`).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SigClass {
    /// The package in internal form, `java/util`; empty for the unnamed package.
    pub package: Box<str>,
    /// The simple class types, outermost first; never empty.
    pub parts: Vec<SigClassPart>,
}

/// One simple class type of a [`SigClass`]: a name and its type arguments.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SigClassPart {
    /// The simple name (for a nested class, the part after the enclosing class's `$`).
    pub name: Box<str>,
    /// The type arguments; empty when the type is not parameterized.
    pub args: Vec<SigTypeArg>,
}

/// A type argument: JVMS `TypeArgument`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum SigTypeArg {
    /// The unbounded wildcard `*` (`?` in Java).
    Any,
    /// A reference type.
    Exact(SigType),
    /// `+T`: `? extends T`.
    Extends(SigType),
    /// `-T`: `? super T`.
    Super(SigType),
}

/// A type parameter: a name, an optional class bound and the interface bounds.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SigTypeParam {
    /// The name.
    pub name: Box<str>,
    /// The class bound; `None` when the signature leaves it empty (`T::Ljava/lang/Comparable;`).
    pub class_bound: Option<SigType>,
    /// The interface bounds, in order.
    pub interface_bounds: Vec<SigType>,
}

/// A class signature: JVMS `ClassSignature`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ClassSignature {
    /// The type parameters, empty for a class that declares none.
    pub type_params: Vec<SigTypeParam>,
    /// The generic superclass.
    pub superclass: SigClass,
    /// The generic superinterfaces, in order.
    pub interfaces: Vec<SigClass>,
}

/// A method signature: JVMS `MethodSignature`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct MethodSignature {
    /// The type parameters, empty for a method that declares none.
    pub type_params: Vec<SigTypeParam>,
    /// The parameter types, in order.
    pub params: Vec<SigType>,
    /// The result type; `None` for `void`.
    pub ret: Option<SigType>,
    /// The thrown types: class types or type variables.
    pub throws: Vec<SigType>,
}

/// Parses a class signature.
pub fn parse_class(text: &str) -> Result<ClassSignature> {
    let mut p = Parser::new(text);
    let type_params = p.type_params()?;
    let superclass = p.class_type(0)?;
    let mut interfaces = Vec::new();
    while !p.at_end() {
        interfaces.push(p.class_type(0)?);
    }
    Ok(ClassSignature {
        type_params,
        superclass,
        interfaces,
    })
}

/// Parses a method signature.
pub fn parse_method(text: &str) -> Result<MethodSignature> {
    let mut p = Parser::new(text);
    let type_params = p.type_params()?;
    p.expect(b'(', "expected '(' before the parameter types")?;
    let mut params = Vec::new();
    while p.peek() != Some(b')') {
        if p.at_end() {
            return Err(p.error("unterminated parameter list"));
        }
        params.push(p.java_type(0)?);
    }
    p.expect(b')', "expected ')'")?;
    let ret = if p.peek() == Some(b'V') {
        p.bump();
        None
    } else {
        Some(p.java_type(0)?)
    };
    let mut throws = Vec::new();
    while !p.at_end() {
        p.expect(b'^', "expected '^' before a thrown type")?;
        match p.peek() {
            Some(b'L') => throws.push(SigType::Class(p.class_type(0)?)),
            Some(b'T') => throws.push(p.type_var()?),
            _ => return Err(p.error("a thrown type must be a class type or a type variable")),
        }
    }
    Ok(MethodSignature {
        type_params,
        params,
        ret,
        throws,
    })
}

/// Parses a field signature: one reference type (JVMS `FieldSignature`). The signature
/// of a local variable in the debug info has the same form.
pub fn parse_field(text: &str) -> Result<SigType> {
    let mut p = Parser::new(text);
    let ty = p.reference_type(0)?;
    p.finish()?;
    Ok(ty)
}

/// Parses one type of any kind, primitive included (JVMS `JavaTypeSignature`).
pub fn parse_type(text: &str) -> Result<SigType> {
    let mut p = Parser::new(text);
    let ty = p.java_type(0)?;
    p.finish()?;
    Ok(ty)
}

struct Parser<'t> {
    text: &'t str,
    bytes: &'t [u8],
    at: usize,
}

impl<'t> Parser<'t> {
    fn new(text: &'t str) -> Self {
        Self {
            text,
            bytes: text.as_bytes(),
            at: 0,
        }
    }

    fn error(&self, what: &'static str) -> Error {
        Error::Signature { at: self.at, what }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.at).copied()
    }

    fn at_end(&self) -> bool {
        self.at >= self.bytes.len()
    }

    fn bump(&mut self) {
        self.at += 1;
    }

    fn expect(&mut self, b: u8, what: &'static str) -> Result<()> {
        if self.peek() == Some(b) {
            self.bump();
            Ok(())
        } else {
            Err(self.error(what))
        }
    }

    fn finish(&self) -> Result<()> {
        if self.at_end() {
            Ok(())
        } else {
            Err(self.error("text after the end of the signature"))
        }
    }

    fn nest(&self, depth: usize) -> Result<usize> {
        if depth >= MAX_NESTING {
            Err(self.error("type arguments nest too deeply"))
        } else {
            Ok(depth + 1)
        }
    }

    /// An identifier: a non-empty run of characters other than `. ; [ / < > :`.
    fn identifier(&mut self) -> Result<Box<str>> {
        let start = self.at;
        while let Some(b) = self.peek() {
            if matches!(b, b'.' | b';' | b'[' | b'/' | b'<' | b'>' | b':') {
                break;
            }
            self.bump();
        }
        if self.at == start {
            return Err(self.error("expected an identifier"));
        }
        // Identifiers end at ASCII bytes, so both ends are character boundaries.
        self.text
            .get(start..self.at)
            .map(Into::into)
            .ok_or_else(|| self.error("expected an identifier"))
    }

    /// `[TypeParameters]`.
    fn type_params(&mut self) -> Result<Vec<SigTypeParam>> {
        let mut out = Vec::new();
        if self.peek() != Some(b'<') {
            return Ok(out);
        }
        self.bump();
        loop {
            let name = self.identifier()?;
            self.expect(b':', "expected ':' before a class bound")?;
            let class_bound = match self.peek() {
                Some(b'L' | b'T' | b'[') => Some(self.reference_type(1)?),
                _ => None,
            };
            let mut interface_bounds = Vec::new();
            while self.peek() == Some(b':') {
                self.bump();
                interface_bounds.push(self.reference_type(1)?);
            }
            out.push(SigTypeParam {
                name,
                class_bound,
                interface_bounds,
            });
            if self.peek() == Some(b'>') {
                self.bump();
                return Ok(out);
            }
            if self.at_end() {
                return Err(self.error("unterminated type parameter list"));
            }
        }
    }

    /// `JavaTypeSignature`.
    fn java_type(&mut self, depth: usize) -> Result<SigType> {
        let prim = match self.peek() {
            Some(b'B') => Prim::Byte,
            Some(b'C') => Prim::Char,
            Some(b'D') => Prim::Double,
            Some(b'F') => Prim::Float,
            Some(b'I') => Prim::Int,
            Some(b'J') => Prim::Long,
            Some(b'S') => Prim::Short,
            Some(b'Z') => Prim::Boolean,
            _ => return self.reference_type(depth),
        };
        self.bump();
        Ok(SigType::Base(prim))
    }

    /// `ReferenceTypeSignature`.
    fn reference_type(&mut self, depth: usize) -> Result<SigType> {
        match self.peek() {
            Some(b'L') => Ok(SigType::Class(self.class_type(depth)?)),
            Some(b'T') => self.type_var(),
            Some(b'[') => {
                let mut dims: u8 = 0;
                while self.peek() == Some(b'[') {
                    dims = dims
                        .checked_add(1)
                        .ok_or_else(|| self.error("an array type has more than 255 dimensions"))?;
                    self.bump();
                }
                let elem = self.java_type(depth)?;
                Ok(SigType::Array {
                    dims,
                    elem: Box::new(elem),
                })
            }
            None => Err(self.error("unexpected end of the signature")),
            _ => Err(self.error("expected a reference type")),
        }
    }

    /// `TypeVariableSignature`.
    fn type_var(&mut self) -> Result<SigType> {
        self.expect(b'T', "expected 'T' before a type variable")?;
        let name = self.identifier()?;
        self.expect(b';', "expected ';' after a type variable")?;
        Ok(SigType::TypeVar(name))
    }

    /// `ClassTypeSignature`.
    fn class_type(&mut self, depth: usize) -> Result<SigClass> {
        self.expect(b'L', "expected 'L' before a class type")?;
        // The package specifier: identifiers each followed by '/'.
        let mut package = String::new();
        let mut name = self.identifier()?;
        while self.peek() == Some(b'/') {
            self.bump();
            if !package.is_empty() {
                package.push('/');
            }
            package.push_str(&name);
            name = self.identifier()?;
        }
        let mut parts = Vec::new();
        loop {
            let args = self.type_args(depth)?;
            parts.push(SigClassPart { name, args });
            match self.peek() {
                Some(b'.') => {
                    self.bump();
                    name = self.identifier()?;
                }
                Some(b';') => {
                    self.bump();
                    return Ok(SigClass {
                        package: package.into(),
                        parts,
                    });
                }
                None => return Err(self.error("unterminated class type")),
                _ => return Err(self.error("expected '.', '<' or ';' in a class type")),
            }
        }
    }

    /// `[TypeArguments]`.
    fn type_args(&mut self, depth: usize) -> Result<Vec<SigTypeArg>> {
        let mut out = Vec::new();
        if self.peek() != Some(b'<') {
            return Ok(out);
        }
        let inner = self.nest(depth)?;
        self.bump();
        loop {
            let arg = match self.peek() {
                Some(b'*') => {
                    self.bump();
                    SigTypeArg::Any
                }
                Some(b'+') => {
                    self.bump();
                    SigTypeArg::Extends(self.reference_type(inner)?)
                }
                Some(b'-') => {
                    self.bump();
                    SigTypeArg::Super(self.reference_type(inner)?)
                }
                _ => SigTypeArg::Exact(self.reference_type(inner)?),
            };
            out.push(arg);
            if self.peek() == Some(b'>') {
                self.bump();
                return Ok(out);
            }
            if self.at_end() {
                return Err(self.error("unterminated type argument list"));
            }
        }
    }
}

impl SigClass {
    /// The binary name in internal form: `java/util/Map$Entry`.
    #[must_use]
    pub fn binary_name(&self) -> String {
        let mut out = String::with_capacity(self.package.len() + 16);
        out.push_str(&self.package);
        if !self.package.is_empty() {
            out.push('/');
        }
        for (i, part) in self.parts.iter().enumerate() {
            if i > 0 {
                out.push('$');
            }
            out.push_str(&part.name);
        }
        out
    }

    /// The descriptor of the class: `Ljava/util/Map$Entry;`.
    #[must_use]
    pub fn descriptor(&self) -> String {
        format!("L{};", self.binary_name())
    }

    /// The type arguments of the named (innermost) class.
    #[must_use]
    pub fn args(&self) -> &[SigTypeArg] {
        self.parts.last().map_or(&[], |p| p.args.as_slice())
    }
}

impl SigType {
    /// Whether this is a reference type (anything but a primitive).
    #[must_use]
    pub const fn is_reference(&self) -> bool {
        !matches!(self, Self::Base(_))
    }
}

impl fmt::Display for SigType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Base(p) => f.write_str(prim_desc(*p)),
            Self::Class(c) => fmt::Display::fmt(c, f),
            Self::TypeVar(name) => write!(f, "T{name};"),
            Self::Array { dims, elem } => {
                for _ in 0..*dims {
                    f.write_str("[")?;
                }
                fmt::Display::fmt(elem, f)
            }
        }
    }
}

/// The descriptor character of primitive `p` (`V` for `void`).
pub(crate) const fn prim_desc(p: Prim) -> &'static str {
    match p {
        Prim::Boolean => "Z",
        Prim::Byte => "B",
        Prim::Short => "S",
        Prim::Char => "C",
        Prim::Int => "I",
        Prim::Long => "J",
        Prim::Float => "F",
        Prim::Double => "D",
        Prim::Void => "V",
    }
}

impl fmt::Display for SigClass {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("L")?;
        if !self.package.is_empty() {
            write!(f, "{}/", self.package)?;
        }
        for (i, part) in self.parts.iter().enumerate() {
            if i > 0 {
                f.write_str(".")?;
            }
            f.write_str(&part.name)?;
            write_args(f, &part.args)?;
        }
        f.write_str(";")
    }
}

fn write_args(f: &mut fmt::Formatter<'_>, args: &[SigTypeArg]) -> fmt::Result {
    if args.is_empty() {
        return Ok(());
    }
    f.write_str("<")?;
    for a in args {
        fmt::Display::fmt(a, f)?;
    }
    f.write_str(">")
}

impl fmt::Display for SigTypeArg {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Any => f.write_str("*"),
            Self::Exact(t) => fmt::Display::fmt(t, f),
            Self::Extends(t) => write!(f, "+{t}"),
            Self::Super(t) => write!(f, "-{t}"),
        }
    }
}

impl fmt::Display for SigTypeParam {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:", self.name)?;
        if let Some(b) = &self.class_bound {
            fmt::Display::fmt(b, f)?;
        }
        for b in &self.interface_bounds {
            write!(f, ":{b}")?;
        }
        Ok(())
    }
}

fn write_params(f: &mut fmt::Formatter<'_>, params: &[SigTypeParam]) -> fmt::Result {
    if params.is_empty() {
        return Ok(());
    }
    f.write_str("<")?;
    for p in params {
        fmt::Display::fmt(p, f)?;
    }
    f.write_str(">")
}

impl fmt::Display for ClassSignature {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write_params(f, &self.type_params)?;
        fmt::Display::fmt(&self.superclass, f)?;
        for i in &self.interfaces {
            fmt::Display::fmt(i, f)?;
        }
        Ok(())
    }
}

impl fmt::Display for MethodSignature {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write_params(f, &self.type_params)?;
        f.write_str("(")?;
        for p in &self.params {
            fmt::Display::fmt(p, f)?;
        }
        f.write_str(")")?;
        match &self.ret {
            Some(r) => fmt::Display::fmt(r, f)?,
            None => f.write_str("V")?,
        }
        for t in &self.throws {
            write!(f, "^{t}")?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip_class(s: &str) {
        let sig = parse_class(s).unwrap_or_else(|e| panic!("{s}: {e}"));
        assert_eq!(sig.to_string(), s);
    }

    fn round_trip_method(s: &str) {
        let sig = parse_method(s).unwrap_or_else(|e| panic!("{s}: {e}"));
        assert_eq!(sig.to_string(), s);
    }

    fn round_trip_field(s: &str) {
        let sig = parse_field(s).unwrap_or_else(|e| panic!("{s}: {e}"));
        assert_eq!(sig.to_string(), s);
    }

    #[test]
    fn class_signatures_parse_and_print_back() {
        round_trip_class("Ljava/lang/Object;");
        round_trip_class("<T:Ljava/lang/Object;>Ljava/lang/Object;");
        round_trip_class(
            "<K:Ljava/lang/Object;V:Ljava/lang/Object;>Ljava/util/AbstractMap<TK;TV;>;Ljava/util/Map<TK;TV;>;Ljava/lang/Cloneable;",
        );
        round_trip_class("<E:Ljava/lang/Enum<TE;>;>Ljava/lang/Object;Ljava/lang/Comparable<TE;>;");
        // An empty class bound with an interface bound.
        round_trip_class("<T::Ljava/lang/Comparable<-TT;>;>Ljava/lang/Object;");
        // Several interface bounds and an array bound.
        round_trip_class("<T:[I:LA;:LB;>LC;");
        // The unnamed package.
        round_trip_class("LTop<TT;>;");
    }

    #[test]
    fn method_signatures_parse_and_print_back() {
        round_trip_method("()V");
        round_trip_method("(IJ[[Ljava/lang/String;)Z");
        round_trip_method("<T:Ljava/lang/Object;>(Ljava/util/List<+TT;>;)TT;");
        round_trip_method(
            "<T::Ljava/lang/Comparable<-TT;>;>(Ljava/util/Collection<*>;)[TT;^Ljava/io/IOException;^TX;",
        );
        round_trip_method("(Ljava/util/Map<TK;TV;>.Entry<TK;TV;>;)V");
    }

    #[test]
    fn field_signatures_parse_and_print_back() {
        round_trip_field("Ljava/util/Map<Ljava/lang/String;Ljava/util/List<[I>;>;");
        round_trip_field("TT;");
        round_trip_field("[[TT;");
        round_trip_field("Lp/Outer<TT;>.Inner.Deeper<*>;");
    }

    #[test]
    fn inner_class_names_join_with_dollars() {
        let SigType::Class(c) = parse_field("Ljava/util/Map<TK;TV;>.Entry<TK;TV;>;").unwrap()
        else {
            panic!("not a class");
        };
        assert_eq!(c.binary_name(), "java/util/Map$Entry");
        assert_eq!(c.descriptor(), "Ljava/util/Map$Entry;");
        assert_eq!(c.args().len(), 2);
        let SigType::Class(top) = parse_field("LTop;").unwrap() else {
            panic!("not a class");
        };
        assert_eq!(top.binary_name(), "Top");
    }

    #[test]
    fn primitive_types_parse_only_where_the_grammar_allows_them() {
        assert_eq!(parse_type("I").unwrap(), SigType::Base(Prim::Int));
        assert!(
            parse_field("I").is_err(),
            "a field signature is a reference type"
        );
        assert!(
            parse_field("Ljava/util/List<I>;").is_err(),
            "type arguments are reference types"
        );
        assert!(parse_method("(V)V").is_err(), "void is no parameter type");
    }

    fn err_at(r: Result<impl fmt::Debug>) -> usize {
        match r {
            Err(Error::Signature { at, .. }) => at,
            other => panic!("expected an error, got {other:?}"),
        }
    }

    #[test]
    fn malformed_signatures_are_rejected_with_positions() {
        assert_eq!(err_at(parse_field("")), 0);
        assert_eq!(err_at(parse_field("Ljava/lang/String")), 17);
        assert_eq!(err_at(parse_field("Ljava/lang/String;X")), 18);
        assert_eq!(err_at(parse_field("L;")), 1, "empty identifier");
        assert_eq!(err_at(parse_field("Ljava//String;")), 6);
        assert_eq!(err_at(parse_field("Ljava/util/List<>;")), 16);
        assert_eq!(err_at(parse_field("Ljava/util/List<TT;")), 19);
        assert_eq!(err_at(parse_field("TT")), 2);
        assert_eq!(err_at(parse_field("T;")), 1);
        assert_eq!(err_at(parse_field("Q")), 0);
        assert_eq!(err_at(parse_class("<>Ljava/lang/Object;")), 1);
        assert_eq!(err_at(parse_class("<T>Ljava/lang/Object;")), 2);
        assert_eq!(err_at(parse_class("<T:Ljava/lang/Object;")), 21);
        assert_eq!(
            err_at(parse_class("")),
            0,
            "a class signature needs a superclass"
        );
        assert_eq!(err_at(parse_class("Ljava/lang/Object;I")), 18);
        assert_eq!(err_at(parse_method("V")), 0);
        assert_eq!(err_at(parse_method("(I")), 2);
        assert_eq!(err_at(parse_method("(I)")), 3);
        assert_eq!(err_at(parse_method("()V^I")), 4);
        assert_eq!(err_at(parse_method("()VX")), 3);
        assert_eq!(err_at(parse_method("()V^")), 4);
        assert_eq!(err_at(parse_field("Lp/A<TT;>.;")), 10);
        assert_eq!(err_at(parse_field("Lp/A<TT;>/B;")), 9);
    }

    #[test]
    fn hostile_nesting_and_dimensions_are_bounded() {
        let deep = format!(
            "{}Ljava/lang/Object;{}",
            "Ljava/util/List<".repeat(MAX_NESTING + 1),
            ">;".repeat(MAX_NESTING + 1)
        );
        assert!(matches!(parse_field(&deep), Err(Error::Signature { .. })));
        let ok = format!(
            "{}Ljava/lang/Object;{}",
            "Ljava/util/List<".repeat(MAX_NESTING - 1),
            ">;".repeat(MAX_NESTING - 1)
        );
        assert_eq!(parse_field(&ok).unwrap().to_string(), ok);
        let dims = format!("{}I", "[".repeat(255));
        assert!(parse_field(&dims).is_ok());
        let too_many = format!("{}I", "[".repeat(256));
        assert_eq!(err_at(parse_field(&too_many)), 255);
        // A million unterminated arguments fail without recursion.
        let wide = format!("Ljava/util/List<{}", "TT;".repeat(1_000_000));
        assert!(parse_field(&wide).is_err());
    }

    #[test]
    fn non_ascii_identifiers_are_kept_whole() {
        round_trip_field("Lpkg/Größe<TÄ;>;");
        let SigType::TypeVar(name) = parse_field("Tπ;").unwrap() else {
            panic!("not a type variable");
        };
        assert_eq!(&*name, "π");
    }
}
