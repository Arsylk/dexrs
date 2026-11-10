//! The value form (`docs/PLUGINS.md` §4.4): constants as they cross a JSON boundary, in
//! pipeline requests and responses, JVM helper requests and replies, and fold roots.
//!
//! A value is one JSON object whose `t` names its kind:
//!
//! | kind | form |
//! |---|---|
//! | `int`, `byte`, `short` | `{"t": "int", "v": 5}` |
//! | `char` | `{"t": "char", "v": 65}`, the UTF-16 code unit as a number |
//! | `long` | `{"t": "long", "v": "-5"}`, the number as a decimal string |
//! | `float` | `{"t": "float", "v": 1069547520}`, the bits as the JVM's signed `int` (`Float.floatToRawIntBits`) |
//! | `double` | `{"t": "double", "v": "4611686018427387904"}`, the bits as the JVM's signed `long` (`Double.doubleToRawLongBits`), as a decimal string |
//! | `boolean` | `{"t": "boolean", "v": true}` |
//! | `string` | `{"t": "string", "v": ".."}`, UTF-16 code units, lone surrogates as `\uXXXX` |
//! | `class` | `{"t": "class", "v": "Ljava/lang/String;"}`, a type descriptor (`I` for `int.class`) |
//! | `null` | `{"t": "null", "type": "Ljava/lang/String;"}`, with its reference type |
//! | `unknown` | `{"t": "unknown", "type": "I"}`, a value not proven constant, with `"receiver": true` in a fold root when the evaluation used it as a receiver |
//! | an array descriptor | `{"t": "[B", "v": [1, -2]}`: a primitive array lists bare element values written as its kind writes `v` (numbers and booleans; `long` and `double` elements as decimal strings, `{"t": "[J", "v": ["7"]}`), a reference array (`[Ljava/lang/String;`, `[[I`) lists full values, a primitive kind there standing for its box |
//! | `object` | `{"t": "object", "type": "Ljavax/crypto/Cipher;", "build": [..]}`: a JDK object of a JVM helper request, described by the calls that build it (`docs/DEOBF.md` §3.4) |
//!
//! `long` and `double` travel as strings because a JSON number beyond 2^53 does not survive a
//! reader that holds numbers as IEEE doubles (JavaScript, jq, Go decoding into `interface{}`;
//! RFC 8259 §6), and most `double` bit patterns are beyond it; every other kind fits. Such a
//! string is canonical decimal: an optional `-`, then digits without a leading zero (`"0"`,
//! never `"-0"`, `"+1"` or `"01"`), and a JSON number there is refused.
//!
//! Decoding is strict about kinds, ranges and descriptors and ignores members it does not
//! know. Descriptors follow the DEX readers' rule (`dexrs-format`'s `TypeDescriptor`): a class
//! name is not empty, has no empty segment (`La//b;`, `L/a;`) and holds no `.`, `;`, `[` or
//! control character. A member name is not empty and holds no `.`, `;`, `[`, `/`, control
//! character or DEL, and `<` and `>` only around the whole name (`<init>`), as a DEX file
//! spells member names. A reference array's elements must fit its component type as far as
//! descriptors decide: an array only where an array of its type fits (an `int[]` in an
//! `int[][]`, a `String[]` in an `Object[][]`, never a `byte[]` in an `int[][]`), a primitive
//! kind only where its box fits, a string or class literal only where `String` or `Class`
//! fits, and a `null`, `unknown` or `object` element only where its recorded type may. An
//! element whose fit depends on the class hierarchy (a `null` of one program class among
//! another's) is accepted here and left to the stage's value boundary (`docs/DEOBF.md` §6.3).
//!
//! An array's element is one level below the array and an object's build arguments two levels
//! below the object (its step, then the step's argument list), so that each level is two
//! levels of JSON text. Values nest at most [`MAX_VALUE_DEPTH`] levels: every array a
//! descriptor admits (255 dimensions) fits, and the JSON of the deepest value stays inside
//! `dexrs_json::MAX_JSON_DEPTH` with room for the frame around it. [`WireValue::check`] tells
//! whether a value's encoding decodes; a value that fails it is unrepresentable
//! (`docs/DEOBF.md` §6.3) and is neither sent nor recorded.
//!
//! A primitive array encodes as one compact scalar list (`dexrs_json::ScalarList`), and the
//! frame parsers read with `JsonValue::parse_compact`, so an array costs about the size of its
//! text either way rather than a JSON node and a heap string per element.

use std::borrow::Cow;
use std::fmt::Write as _;

use dexrs_json::{Element, ElementIter, JsonValue, ScalarList};

use crate::error::{Error, Result};

/// The deepest nesting of values that the decoders accept: a value nested deeper than this
/// many levels is refused (an array's element is one level below it, an object's build
/// argument two).
pub const MAX_VALUE_DEPTH: usize = 256;

/// A constant in the value form.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum WireValue {
    /// An `int`.
    Int(i32),
    /// A `long`.
    Long(i64),
    /// A `float`, by its bits.
    Float(u32),
    /// A `double`, by its bits.
    Double(u64),
    /// A `boolean`.
    Boolean(bool),
    /// A `char`, a UTF-16 code unit.
    Char(u16),
    /// A `byte`.
    Byte(i8),
    /// A `short`.
    Short(i16),
    /// A `String`, as UTF-16 code units.
    String(Box<[u16]>),
    /// A class literal, by its type descriptor.
    Class(Box<str>),
    /// `null`, with its reference type's descriptor.
    Null(Box<str>),
    /// A value the stage did not prove constant, with its type's descriptor.
    Unknown {
        /// The type descriptor.
        ty: Box<str>,
        /// Whether the evaluation used it as a receiver (fold roots, `docs/DEOBF.md` §12.2).
        receiver: bool,
    },
    /// An array.
    Array(WireArray),
    /// A JDK object, described by the calls that build it (JVM helper requests only).
    Object {
        /// The object's class, a descriptor.
        ty: Box<str>,
        /// The calls that build it, in order: the first creates it (a constructor, a static
        /// factory or a static field read), each later one is called on it.
        build: Vec<BuildStep>,
    },
}

/// An array in the value form.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum WireArray {
    /// `boolean[]`.
    Boolean(Vec<bool>),
    /// `byte[]`.
    Byte(Vec<i8>),
    /// `char[]`.
    Char(Vec<u16>),
    /// `short[]`.
    Short(Vec<i16>),
    /// `int[]`.
    Int(Vec<i32>),
    /// `long[]`.
    Long(Vec<i64>),
    /// `float[]`, by the elements' bits.
    Float(Vec<u32>),
    /// `double[]`, by the elements' bits.
    Double(Vec<u64>),
    /// An array of references.
    Ref {
        /// The array's descriptor (`[Ljava/lang/String;`, `[[I`).
        ty: Box<str>,
        /// The elements; a primitive-kind element stands for its box.
        items: Vec<WireValue>,
    },
}

/// A class member named by text: the class's descriptor, the member's name and its
/// descriptor (a method descriptor for a method, a type descriptor for a field).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MemberRef {
    /// The declaring or receiving class, a type descriptor (`Ljava/lang/String;`).
    pub class: Box<str>,
    /// The member's name.
    pub name: Box<str>,
    /// The member's descriptor.
    pub descriptor: Box<str>,
}

/// One call (or static field read) of the recipe that builds a [`WireValue::Object`].
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct BuildStep {
    /// The member: a constructor (`<init>`), a method, or a static field (a type descriptor).
    pub member: MemberRef,
    /// The arguments, in declaration order.
    pub args: Vec<WireValue>,
}

impl WireValue {
    /// A string value from Rust text.
    #[must_use]
    pub fn string(s: &str) -> Self {
        Self::String(s.encode_utf16().collect())
    }

    /// The type descriptor of the value: its kind's for a primitive or a string, the
    /// recorded one otherwise.
    #[must_use]
    pub fn type_descriptor(&self) -> Cow<'_, str> {
        let fixed = match self {
            Self::Int(_) => "I",
            Self::Long(_) => "J",
            Self::Float(_) => "F",
            Self::Double(_) => "D",
            Self::Boolean(_) => "Z",
            Self::Char(_) => "C",
            Self::Byte(_) => "B",
            Self::Short(_) => "S",
            Self::String(_) => "Ljava/lang/String;",
            Self::Class(_) => "Ljava/lang/Class;",
            Self::Null(ty) | Self::Unknown { ty, .. } | Self::Object { ty, .. } => {
                return Cow::Borrowed(ty);
            }
            Self::Array(a) => return a.descriptor(),
        };
        Cow::Borrowed(fixed)
    }

    /// The value as JSON. A value that fails [`check`](Self::check) encodes too, but no
    /// decoder reads it back.
    #[must_use]
    pub fn to_json(&self) -> JsonValue {
        // Arrays and objects recurse; every other kind is encoded out of line, so that each
        // level of a deep value costs a small frame.
        match self {
            Self::Array(a) => kind_and("v", &a.descriptor(), a.items_json()),
            Self::Object { ty, build } => JsonValue::object([
                ("t", JsonValue::str("object")),
                ("type", JsonValue::str(ty)),
                (
                    "build",
                    JsonValue::Array(build.iter().map(BuildStep::to_json).collect()),
                ),
            ]),
            leaf => leaf.leaf_json(),
        }
    }

    /// [`to_json`](Self::to_json) of a kind that holds no value.
    #[inline(never)]
    fn leaf_json(&self) -> JsonValue {
        let tv = |t: &str, v: JsonValue| kind_and("v", t, v);
        let typed = |t: &str, ty: &str| kind_and("type", t, JsonValue::str(ty));
        match self {
            Self::Int(n) => tv("int", JsonValue::int(i64::from(*n))),
            Self::Long(n) => tv("long", JsonValue::str(&n.to_string())),
            Self::Float(bits) => tv("float", JsonValue::int(i64::from(*bits as i32))),
            Self::Double(bits) => tv("double", JsonValue::str(&(*bits as i64).to_string())),
            Self::Boolean(b) => tv("boolean", JsonValue::Bool(*b)),
            Self::Char(c) => tv("char", JsonValue::int(i64::from(*c))),
            Self::Byte(n) => tv("byte", JsonValue::int(i64::from(*n))),
            Self::Short(n) => tv("short", JsonValue::int(i64::from(*n))),
            Self::String(units) => tv("string", JsonValue::String(units.to_vec())),
            Self::Class(ty) => tv("class", JsonValue::str(ty)),
            Self::Null(ty) => typed("null", ty),
            Self::Unknown { ty, receiver } => {
                let mut v = typed("unknown", ty);
                if *receiver {
                    if let JsonValue::Object(members) = &mut v {
                        members.push(("receiver".to_owned(), JsonValue::Bool(true)));
                    }
                }
                v
            }
            Self::Array(_) | Self::Object { .. } => self.to_json(),
        }
    }

    /// Checks the value against every rule the decoders apply: descriptors, member names,
    /// the elements of reference arrays, and nesting. `Ok` exactly when
    /// [`from_json`](Self::from_json) reads the value's own encoding back.
    ///
    /// # Errors
    ///
    /// [`Error::Decode`], as decoding the value's encoding would fail.
    pub fn check(&self) -> Result<()> {
        self.check_at(0)
    }

    fn check_at(&self, depth: usize) -> Result<()> {
        depth_rule(depth)?;
        match self {
            Self::Object { ty, build } => {
                object_rule(ty)?;
                for step in build {
                    step.member.check()?;
                    for arg in &step.args {
                        arg.check_at(depth + 2)?;
                    }
                }
                Ok(())
            }
            Self::Array(WireArray::Ref { ty, items }) => {
                let component = ref_array_rule(ty)?;
                for item in items {
                    item.check_at(depth + 1)?;
                    element_rule(component, item)?;
                }
                Ok(())
            }
            leaf => leaf.check_leaf(),
        }
    }

    /// [`check`](Self::check) of a kind that holds no value.
    #[inline(never)]
    fn check_leaf(&self) -> Result<()> {
        match self {
            Self::Class(ty) => class_rule(ty),
            Self::Null(ty) => null_rule(ty),
            Self::Unknown { ty, .. } => unknown_rule(ty),
            Self::Object { .. } | Self::Array(WireArray::Ref { .. }) => self.check(),
            _ => Ok(()),
        }
    }

    /// Decodes a value.
    ///
    /// # Errors
    ///
    /// [`Error::Decode`] when `v` is not a value of a known kind, a number is out of its
    /// kind's range, a descriptor or member name is malformed, an array element does not fit
    /// its array, or values nest deeper than [`MAX_VALUE_DEPTH`].
    pub fn from_json(v: &JsonValue) -> Result<Self> {
        Self::decode(v, 0)
    }

    pub(crate) fn decode(v: &JsonValue, depth: usize) -> Result<Self> {
        const WHAT: &str = "value";
        // Arrays and objects recurse; every other kind is decoded out of line, so that each
        // level of a deep value costs a small frame.
        depth_rule(depth)?;
        if !matches!(v, JsonValue::Object(_)) {
            return Err(Error::decode(WHAT, "not an object"));
        }
        let t = text_field(v, "t", WHAT)?;
        if t.starts_with('[') {
            return WireArray::decode(&t, field(v, "v", WHAT)?, depth).map(Self::Array);
        }
        if &*t == "object" {
            return Self::decode_object(v, depth);
        }
        Self::decode_leaf(v, &t)
    }

    /// [`decode`](Self::decode) of an object, whose build arguments are two levels below it.
    fn decode_object(v: &JsonValue, depth: usize) -> Result<Self> {
        const WHAT: &str = "value";
        let ty = text_field(v, "type", WHAT)?;
        object_rule(&ty)?;
        let build = collect(list_field(v, "build", WHAT)?, |e| match e {
            Element::Compound(step) => BuildStep::decode(step, depth),
            Element::Scalar(_) => Err(Error::decode(WHAT, "a build step is not an object")),
        })?;
        Ok(Self::Object { ty, build })
    }

    /// [`decode`](Self::decode) of kind `t`, one that holds no value.
    #[inline(never)]
    fn decode_leaf(v: &JsonValue, t: &str) -> Result<Self> {
        const WHAT: &str = "value";
        let val = || field(v, "v", WHAT);
        Ok(match t {
            "int" => Self::Int(int_in(val()?, WHAT, "int")?),
            "long" => Self::Long(long_in(val()?, WHAT, "long")?),
            "float" => Self::Float(int_in::<i32>(val()?, WHAT, "float bits")? as u32),
            "double" => Self::Double(long_in(val()?, WHAT, "double bits")? as u64),
            "boolean" => Self::Boolean(
                val()?
                    .as_bool()
                    .ok_or_else(|| Error::decode(WHAT, "a boolean's `v` is not true or false"))?,
            ),
            "char" => Self::Char(int_in(val()?, WHAT, "char")?),
            "byte" => Self::Byte(int_in(val()?, WHAT, "byte")?),
            "short" => Self::Short(int_in(val()?, WHAT, "short")?),
            "string" => Self::String(
                val()?
                    .as_utf16()
                    .ok_or_else(|| Error::decode(WHAT, "a string's `v` is not a string"))?
                    .into(),
            ),
            "class" => {
                let ty = descriptor_text(val()?, WHAT)?;
                class_rule(&ty)?;
                Self::Class(ty)
            }
            "null" => {
                let ty = text_field(v, "type", WHAT)?;
                null_rule(&ty)?;
                Self::Null(ty)
            }
            "unknown" => {
                let ty = text_field(v, "type", WHAT)?;
                unknown_rule(&ty)?;
                let receiver = match v.get("receiver") {
                    None => false,
                    Some(r) => r
                        .as_bool()
                        .ok_or_else(|| Error::decode(WHAT, "`receiver` is not a boolean"))?,
                };
                Self::Unknown { ty, receiver }
            }
            other => return Err(Error::decode(WHAT, format!("unknown kind `{other}`"))),
        })
    }
}

impl WireArray {
    /// The array's descriptor (`[I`, `[Ljava/lang/String;`).
    #[must_use]
    pub fn descriptor(&self) -> Cow<'_, str> {
        Cow::Borrowed(match self {
            Self::Boolean(_) => "[Z",
            Self::Byte(_) => "[B",
            Self::Char(_) => "[C",
            Self::Short(_) => "[S",
            Self::Int(_) => "[I",
            Self::Long(_) => "[J",
            Self::Float(_) => "[F",
            Self::Double(_) => "[D",
            Self::Ref { ty, .. } => ty,
        })
    }

    /// How many elements the array has.
    #[must_use]
    pub fn len(&self) -> usize {
        match self {
            Self::Boolean(v) => v.len(),
            Self::Byte(v) => v.len(),
            Self::Char(v) => v.len(),
            Self::Short(v) => v.len(),
            Self::Int(v) => v.len(),
            Self::Long(v) => v.len(),
            Self::Float(v) => v.len(),
            Self::Double(v) => v.len(),
            Self::Ref { items, .. } => items.len(),
        }
    }

    /// Whether the array has no element.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The element list: one compact scalar list for a primitive array, a value per element
    /// for a reference array.
    fn items_json(&self) -> JsonValue {
        match self {
            Self::Ref { items, .. } => {
                JsonValue::Array(items.iter().map(WireValue::to_json).collect())
            }
            primitive => primitive.primitive_items_json(),
        }
    }

    /// [`items_json`](Self::items_json) of a primitive array.
    #[inline(never)]
    fn primitive_items_json(&self) -> JsonValue {
        fn ints<T: Copy>(v: &[T], f: impl Fn(T) -> i64) -> JsonValue {
            let mut list = ScalarList::with_capacity(v.len().saturating_mul(4));
            for x in v {
                list.push_i64(f(*x));
            }
            list.into()
        }
        fn decimals(v: impl ExactSizeIterator<Item = i64>) -> JsonValue {
            let mut list = ScalarList::with_capacity(v.len().saturating_mul(12));
            let mut digits = String::new();
            for n in v {
                digits.clear();
                let _ = write!(digits, "{n}");
                list.push_str(&digits);
            }
            list.into()
        }
        match self {
            Self::Boolean(v) => {
                let mut list = ScalarList::with_capacity(v.len().saturating_mul(6));
                for b in v {
                    list.push_bool(*b);
                }
                list.into()
            }
            Self::Byte(v) => ints(v, i64::from),
            Self::Char(v) => ints(v, i64::from),
            Self::Short(v) => ints(v, i64::from),
            Self::Int(v) => ints(v, i64::from),
            Self::Float(v) => ints(v, |x| i64::from(x as i32)),
            Self::Long(v) => decimals(v.iter().copied()),
            Self::Double(v) => decimals(v.iter().map(|x| *x as i64)),
            Self::Ref { .. } => self.items_json(),
        }
    }

    fn decode(ty: &str, v: &JsonValue, depth: usize) -> Result<Self> {
        let items = v
            .elements()
            .ok_or_else(|| Error::decode("array value", "an array's `v` is not a list"))?;
        if matches!(ty, "[Z" | "[B" | "[C" | "[S" | "[I" | "[J" | "[F" | "[D") {
            return Self::decode_primitive(ty, items);
        }
        let component = ref_array_rule(ty)?;
        let items = collect(items, |e| {
            let item = element_value(e, depth + 1)?;
            element_rule(component, &item)?;
            Ok(item)
        })?;
        Ok(Self::Ref {
            ty: ty.into(),
            items,
        })
    }

    /// [`decode`](Self::decode) of a primitive array of type `ty`.
    #[inline(never)]
    fn decode_primitive(ty: &str, items: ElementIter<'_>) -> Result<Self> {
        const WHAT: &str = "array value";
        Ok(match ty {
            "[Z" => Self::Boolean(collect(items, |e| match e {
                Element::Scalar(s) => s
                    .as_bool()
                    .ok_or_else(|| Error::decode(WHAT, "a boolean[] element is not a boolean")),
                Element::Compound(_) => {
                    Err(Error::decode(WHAT, "a boolean[] element is not a boolean"))
                }
            })?),
            "[B" => Self::Byte(collect(items, |e| element_int(e, WHAT, "byte"))?),
            "[C" => Self::Char(collect(items, |e| element_int(e, WHAT, "char"))?),
            "[S" => Self::Short(collect(items, |e| element_int(e, WHAT, "short"))?),
            "[I" => Self::Int(collect(items, |e| element_int(e, WHAT, "int"))?),
            "[J" => Self::Long(collect(items, |e| element_long(e, WHAT, "long"))?),
            "[F" => Self::Float(collect(items, |e| {
                element_int::<i32>(e, WHAT, "float bits").map(|b| b as u32)
            })?),
            "[D" => Self::Double(collect(items, |e| {
                element_long(e, WHAT, "double bits").map(|b| b as u64)
            })?),
            other => return Err(Error::decode(WHAT, format!("bad array kind `{other}`"))),
        })
    }
}

impl MemberRef {
    /// A member named by its class descriptor, name and descriptor.
    #[must_use]
    pub fn new(class: &str, name: &str, descriptor: &str) -> Self {
        Self {
            class: class.into(),
            name: name.into(),
            descriptor: descriptor.into(),
        }
    }

    /// Whether the member is a method (its descriptor is a method descriptor).
    #[must_use]
    pub fn is_method(&self) -> bool {
        self.descriptor.starts_with('(')
    }

    /// The member as JSON: `{"class": .., "name": .., "descriptor": ..}`.
    #[must_use]
    pub fn to_json(&self) -> JsonValue {
        JsonValue::object([
            ("class", JsonValue::str(&self.class)),
            ("name", JsonValue::str(&self.name)),
            ("descriptor", JsonValue::str(&self.descriptor)),
        ])
    }

    /// Checks the member against the decoder's rules: the class is a reference type
    /// descriptor, the name a member name, the descriptor a method or field descriptor.
    ///
    /// # Errors
    ///
    /// [`Error::Decode`], as decoding the member's encoding would fail.
    pub fn check(&self) -> Result<()> {
        self.check_as("member")
    }

    fn check_as(&self, what: &'static str) -> Result<()> {
        if !is_reference_descriptor(&self.class) {
            return Err(Error::decode(
                what,
                format!("bad class descriptor `{}`", self.class),
            ));
        }
        if !is_member_name(&self.name) {
            return Err(Error::decode(
                what,
                format!("bad member name `{}`", self.name),
            ));
        }
        let good = if self.is_method() {
            is_method_descriptor(&self.descriptor)
        } else {
            is_type_descriptor(&self.descriptor, false)
        };
        if !good {
            return Err(Error::decode(
                what,
                format!("bad member descriptor `{}`", self.descriptor),
            ));
        }
        Ok(())
    }

    /// Decodes a member.
    ///
    /// # Errors
    ///
    /// [`Error::Decode`] when a key is missing or the member fails [`check`](Self::check).
    pub fn from_json(v: &JsonValue) -> Result<Self> {
        Self::read(v, "member")
    }

    /// Reads the three keys and checks them as [`check`](Self::check) does.
    pub(crate) fn read(v: &JsonValue, what: &'static str) -> Result<Self> {
        let m = Self {
            class: text_field(v, "class", what)?,
            name: text_field(v, "name", what)?,
            descriptor: text_field(v, "descriptor", what)?,
        };
        m.check_as(what)?;
        Ok(m)
    }
}

impl BuildStep {
    /// The step as JSON: the member's keys and `args`.
    #[must_use]
    pub fn to_json(&self) -> JsonValue {
        let mut v = self.member.to_json();
        if let JsonValue::Object(members) = &mut v {
            members.push((
                "args".to_owned(),
                JsonValue::Array(self.args.iter().map(WireValue::to_json).collect()),
            ));
        }
        v
    }

    /// Decodes the step of an object at `depth`: its arguments are two levels below it.
    fn decode(v: &JsonValue, depth: usize) -> Result<Self> {
        const WHAT: &str = "build step";
        let member = MemberRef::from_json(v)?;
        let args = values_field(v, "args", WHAT, depth + 2)?;
        Ok(Self { member, args })
    }
}

/// The object `{"t": t, key: v}`.
fn kind_and(key: &str, t: &str, v: JsonValue) -> JsonValue {
    JsonValue::object([("t", JsonValue::str(t)), (key, v)])
}

/// Refuses a value at `depth` levels or deeper than [`MAX_VALUE_DEPTH`] allows.
fn depth_rule(depth: usize) -> Result<()> {
    if depth >= MAX_VALUE_DEPTH {
        return Err(Error::decode("value", "values nest too deep"));
    }
    Ok(())
}

fn class_rule(ty: &str) -> Result<()> {
    if is_type_descriptor(ty, true) {
        Ok(())
    } else {
        Err(Error::decode(
            "value",
            format!("bad class descriptor `{ty}`"),
        ))
    }
}

fn null_rule(ty: &str) -> Result<()> {
    if is_reference_descriptor(ty) {
        Ok(())
    } else {
        Err(Error::decode(
            "value",
            format!("`null` of a type that is not a reference: `{ty}`"),
        ))
    }
}

fn unknown_rule(ty: &str) -> Result<()> {
    if is_type_descriptor(ty, false) {
        Ok(())
    } else {
        Err(Error::decode(
            "value",
            format!("bad type descriptor `{ty}`"),
        ))
    }
}

fn object_rule(ty: &str) -> Result<()> {
    if is_reference_descriptor(ty) {
        Ok(())
    } else {
        Err(Error::decode("value", format!("bad object type `{ty}`")))
    }
}

/// The component type of reference array type `ty`, refused when `ty` is not one.
fn ref_array_rule(ty: &str) -> Result<&str> {
    match ty.strip_prefix('[') {
        Some(component) if is_reference_descriptor(component) => Ok(component),
        _ => Err(Error::decode(
            "array value",
            format!("bad array kind `{ty}`"),
        )),
    }
}

/// Refuses an element that cannot be stored in an array whose component type is `component`.
fn element_rule(component: &str, item: &WireValue) -> Result<()> {
    let ty = element_type(item);
    if may_fit(&ty, component) {
        Ok(())
    } else {
        Err(Error::decode(
            "array value",
            format!("an element of type `{ty}` in an array of `{component}`"),
        ))
    }
}

const OBJECT: &str = "Ljava/lang/Object;";
const CLONEABLE: &str = "Ljava/lang/Cloneable;";
const SERIALIZABLE: &str = "Ljava/io/Serializable;";
const COMPARABLE: &str = "Ljava/lang/Comparable;";
const CONSTABLE: &str = "Ljava/lang/constant/Constable;";
const CONSTANT_DESC: &str = "Ljava/lang/constant/ConstantDesc;";

/// The box of primitive descriptor `prim`.
fn box_of(prim: &str) -> Option<&'static str> {
    Some(match prim {
        "Z" => "Ljava/lang/Boolean;",
        "B" => "Ljava/lang/Byte;",
        "C" => "Ljava/lang/Character;",
        "S" => "Ljava/lang/Short;",
        "I" => "Ljava/lang/Integer;",
        "J" => "Ljava/lang/Long;",
        "F" => "Ljava/lang/Float;",
        "D" => "Ljava/lang/Double;",
        _ => return None,
    })
}

/// The type a value has as an element of a reference array: its descriptor, a primitive's
/// box.
fn element_type(v: &WireValue) -> Cow<'_, str> {
    let ty = v.type_descriptor();
    match box_of(&ty) {
        Some(b) => Cow::Borrowed(b),
        None => ty,
    }
}

/// The supertypes, other than `Object`, of the final classes the value form names by kind
/// (the boxes, `String`, `Class`): every one that the JDK or Android declares, so that an
/// element is refused only where it fits on no platform.
fn final_supertypes(class: &str) -> Option<&'static [&'static str]> {
    const NUMBER: &[&str] = &[
        "Ljava/lang/Number;",
        SERIALIZABLE,
        COMPARABLE,
        CONSTABLE,
        CONSTANT_DESC,
    ];
    const BOX: &[&str] = &[SERIALIZABLE, COMPARABLE, CONSTABLE];
    const STRING: &[&str] = &[
        SERIALIZABLE,
        COMPARABLE,
        "Ljava/lang/CharSequence;",
        CONSTABLE,
        CONSTANT_DESC,
    ];
    const CLASS: &[&str] = &[
        SERIALIZABLE,
        "Ljava/lang/reflect/GenericDeclaration;",
        "Ljava/lang/reflect/Type;",
        "Ljava/lang/reflect/AnnotatedElement;",
        "Ljava/lang/invoke/TypeDescriptor;",
        "Ljava/lang/invoke/TypeDescriptor$OfField;",
        CONSTABLE,
    ];
    Some(match class {
        "Ljava/lang/Byte;"
        | "Ljava/lang/Short;"
        | "Ljava/lang/Integer;"
        | "Ljava/lang/Long;"
        | "Ljava/lang/Float;"
        | "Ljava/lang/Double;" => NUMBER,
        "Ljava/lang/Boolean;" | "Ljava/lang/Character;" => BOX,
        "Ljava/lang/String;" => STRING,
        "Ljava/lang/Class;" => CLASS,
        _ => return None,
    })
}

/// Whether a value of reference type `from` may be stored where reference type `to` is
/// expected, as far as the descriptors decide: `false` only when no class hierarchy makes it
/// fit. Both are well-formed descriptors.
fn may_fit(mut from: &str, mut to: &str) -> bool {
    loop {
        if from == to || to == OBJECT {
            return true;
        }
        match (from.strip_prefix('['), to.strip_prefix('[')) {
            (Some(f), Some(t)) => {
                // A primitive component fits only itself, which `from == to` saw.
                if f.len() == 1 || t.len() == 1 {
                    return false;
                }
                from = f;
                to = t;
            }
            (Some(_), None) => return matches!(to, CLONEABLE | SERIALIZABLE),
            (None, Some(_)) => return false,
            (None, None) => return final_supertypes(from).is_none_or(|s| s.contains(&to)),
        }
    }
}

/// The member `key` of object `v`.
pub(crate) fn field<'a>(v: &'a JsonValue, key: &str, what: &'static str) -> Result<&'a JsonValue> {
    v.get(key)
        .ok_or_else(|| Error::decode(what, format!("no `{key}`")))
}

/// The elements of list member `key` of `v`, in either of the list's forms.
pub(crate) fn list_field<'a>(
    v: &'a JsonValue,
    key: &str,
    what: &'static str,
) -> Result<ElementIter<'a>> {
    field(v, key, what)?
        .elements()
        .ok_or_else(|| Error::decode(what, format!("`{key}` is not a list")))
}

/// Applies `f` to every element, stopping at the first error.
pub(crate) fn collect<T>(
    items: ElementIter<'_>,
    mut f: impl FnMut(&Element<'_>) -> Result<T>,
) -> Result<Vec<T>> {
    let mut out = Vec::with_capacity(items.len());
    for e in items {
        out.push(f(&e)?);
    }
    Ok(out)
}

/// The text of string member `key` of `v`, refused when it holds a lone surrogate.
pub(crate) fn text_field(v: &JsonValue, key: &str, what: &'static str) -> Result<Box<str>> {
    let units = field(v, key, what)?
        .as_utf16()
        .ok_or_else(|| Error::decode(what, format!("`{key}` is not a string")))?;
    String::from_utf16(units)
        .map(String::into_boxed_str)
        .map_err(|_| Error::decode(what, format!("`{key}` holds a lone surrogate")))
}

/// The text of a string value that names a descriptor.
fn descriptor_text(v: &JsonValue, what: &'static str) -> Result<Box<str>> {
    let units = v
        .as_utf16()
        .ok_or_else(|| Error::decode(what, "a descriptor is not a string"))?;
    String::from_utf16(units)
        .map(String::into_boxed_str)
        .map_err(|_| Error::decode(what, "a descriptor holds a lone surrogate"))
}

/// A list element that must be a value, decoded at `depth`.
pub(crate) fn element_value(e: &Element<'_>, depth: usize) -> Result<WireValue> {
    match e {
        Element::Compound(v) => WireValue::decode(v, depth),
        Element::Scalar(_) => Err(Error::decode("value", "not an object")),
    }
}

/// A list of values under `key`, each at `depth`.
pub(crate) fn values_field(
    v: &JsonValue,
    key: &str,
    what: &'static str,
    depth: usize,
) -> Result<Vec<WireValue>> {
    collect(list_field(v, key, what)?, |e| element_value(e, depth))
}

/// A value or JSON `null` under `key`.
pub(crate) fn optional_value(
    v: &JsonValue,
    key: &str,
    what: &'static str,
) -> Result<Option<WireValue>> {
    match field(v, key, what)? {
        JsonValue::Null => Ok(None),
        x => WireValue::decode(x, 0).map(Some),
    }
}

/// An integer of type `T` in a JSON number.
pub(crate) fn int_in<T: TryFrom<i64>>(v: &JsonValue, what: &'static str, kind: &str) -> Result<T> {
    v.as_i64()
        .and_then(|n| T::try_from(n).ok())
        .ok_or_else(|| Error::decode(what, format!("not a {kind}: {v}")))
}

/// An integer of type `T` in a list element.
pub(crate) fn element_int<T: TryFrom<i64>>(
    e: &Element<'_>,
    what: &'static str,
    kind: &str,
) -> Result<T> {
    match e {
        Element::Scalar(s) => s
            .as_i64()
            .and_then(|n| T::try_from(n).ok())
            .ok_or_else(|| Error::decode(what, format!("not a {kind}: {s}"))),
        Element::Compound(_) => Err(Error::decode(
            what,
            format!("not a {kind}: a list or an object"),
        )),
    }
}

/// A 64-bit integer written as a canonical decimal string.
fn long_in(v: &JsonValue, what: &'static str, kind: &str) -> Result<i64> {
    v.as_utf16()
        .and_then(decimal_i64)
        .ok_or_else(|| Error::decode(what, format!("not a {kind} as a decimal string: {v}")))
}

/// A 64-bit integer written as a canonical decimal string, in a list element.
fn element_long(e: &Element<'_>, what: &'static str, kind: &str) -> Result<i64> {
    match e {
        Element::Scalar(s) => s
            .as_utf16()
            .and_then(decimal_i64)
            .ok_or_else(|| Error::decode(what, format!("not a {kind} as a decimal string: {s}"))),
        Element::Compound(_) => Err(Error::decode(
            what,
            format!("not a {kind} as a decimal string: a list or an object"),
        )),
    }
}

/// The `i64` that `units` spell in canonical decimal: an optional `-`, then digits without a
/// leading zero, `-0` excluded.
fn decimal_i64(units: &[u16]) -> Option<i64> {
    let is_digit = |u: &u16| (u16::from(b'0')..=u16::from(b'9')).contains(u);
    let digits = units.strip_prefix(&[u16::from(b'-')]).unwrap_or(units);
    let canonical = match digits {
        [] => false,
        [zero] if *zero == u16::from(b'0') => digits.len() == units.len(),
        [first, ..] => *first != u16::from(b'0'),
    };
    if !canonical || units.len() > 20 || !digits.iter().all(is_digit) {
        return None;
    }
    let mut text = [0u8; 20];
    for (b, u) in text.iter_mut().zip(units) {
        *b = *u as u8;
    }
    std::str::from_utf8(text.get(..units.len())?)
        .ok()?
        .parse()
        .ok()
}

/// Whether `name` is a field or method name as a DEX file spells one: not empty, without
/// `.`, `;`, `[`, `/`, control characters or DEL, and with `<` and `>` only around the whole
/// name (`<init>`, `<clinit>`); the rule of `dexrs-format`'s readers.
pub(crate) fn is_member_name(name: &str) -> bool {
    let inner = name
        .strip_prefix('<')
        .and_then(|rest| rest.strip_suffix('>'))
        .unwrap_or(name);
    !name.is_empty()
        && !inner
            .chars()
            .any(|c| matches!(c, '.' | ';' | '[' | '/' | '<' | '>' | '\u{7f}') || c < ' ')
}

/// The length of the type descriptor at the start of `s`, `None` when none starts there. A
/// class name follows the DEX readers' rule: not empty, no empty segment, none of `.`, `;`
/// and `[`, no control character.
fn type_len(s: &[u8], allow_void: bool) -> Option<usize> {
    let dims = s.iter().take_while(|&&b| b == b'[').count();
    if dims > 255 {
        return None;
    }
    match s.get(dims)? {
        b'Z' | b'B' | b'C' | b'S' | b'I' | b'J' | b'F' | b'D' => Some(dims + 1),
        b'V' if allow_void && dims == 0 => Some(1),
        b'L' => {
            let rest = s.get(dims + 1..)?;
            let end = rest.iter().position(|&b| b == b';')?;
            let name = rest.get(..end)?;
            let bad = |b: &u8| *b < 0x20 || matches!(b, b'.' | b'[');
            if name.is_empty()
                || name.starts_with(b"/")
                || name.ends_with(b"/")
                || name.windows(2).any(|w| w == b"//")
                || name.iter().any(bad)
            {
                return None;
            }
            Some(dims + 1 + end + 1)
        }
        _ => None,
    }
}

/// Whether `s` is one type descriptor (`I`, `Ljava/lang/String;`, `[[B`); `V` only when
/// `allow_void`.
#[must_use]
pub fn is_type_descriptor(s: &str, allow_void: bool) -> bool {
    type_len(s.as_bytes(), allow_void) == Some(s.len())
}

/// Whether `s` is a reference type descriptor: a class (`L..;`) or an array.
#[must_use]
pub fn is_reference_descriptor(s: &str) -> bool {
    (s.starts_with('L') || s.starts_with('[')) && is_type_descriptor(s, false)
}

/// Whether `s` is a method descriptor (`(ILjava/lang/String;)V`).
#[must_use]
pub fn is_method_descriptor(s: &str) -> bool {
    let b = s.as_bytes();
    if b.first() != Some(&b'(') {
        return false;
    }
    let mut i = 1;
    loop {
        match b.get(i) {
            Some(b')') => break,
            Some(_) => match b.get(i..).and_then(|r| type_len(r, false)) {
                Some(n) => i += n,
                None => return false,
            },
            None => return false,
        }
    }
    b.get(i + 1..)
        .and_then(|r| type_len(r, true))
        .is_some_and(|n| i + 1 + n == b.len())
}

#[cfg(test)]
mod tests;
