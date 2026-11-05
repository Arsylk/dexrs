//! The `kotlin.Metadata` annotation: its elements as a class stores them
//! ([`KotlinHeader`]) and what they decode to ([`KotlinClassMetadata`]).
//!
//! Decoding follows kotlin-metadata-jvm's `KotlinClassMetadata.readLenient`:
//!
//! - The metadata version `mv` must be present, hold at least three numbers, none
//!   negative, and be 1.1.0 or newer. Newer versions than any this crate knows are
//!   read with the schema it has, as the lenient reader does.
//! - The kind `k` (1 when absent) selects what `d1` holds: a class (1), a file facade
//!   (2) or a multi-file class part (5), each as BitEncoding-packed protobuf data that
//!   must not be empty; a synthetic class (3), which is a lambda when `d1` is not
//!   empty; the class names of the parts of a multi-file class facade (4), as plain
//!   strings. Any other kind is [`KotlinMetadata::Unknown`].
//! - `d2` is the string table of the protobuf data; `xs` is the facade class name of a
//!   multi-file class part; `xi` holds flags; `pn` is the JVM package name when it
//!   differs from the Kotlin one.
//! - Version requirements missing from their table are an error unless the version is
//!   older than 1.4, as in kotlin-metadata-jvm.

use std::fmt;

use crate::bit_encoding::decode_bytes;
use crate::error::{Error, Result};
use crate::km::{KmClass, KmLambda, KmPackage};
use crate::names::JvmNameResolver;
use crate::read::{read_class, read_lambda, read_package};
use crate::schema::{MAX_DECODED_SIZE, PbClass, PbFunction, PbPackage, parse_jvm_data_within};

/// `k` of a class.
pub const CLASS_KIND: i32 = 1;
/// `k` of a file facade, the class of a file's top-level declarations.
pub const FILE_FACADE_KIND: i32 = 2;
/// `k` of a synthetic class, such as a lambda.
pub const SYNTHETIC_CLASS_KIND: i32 = 3;
/// `k` of a multi-file class facade (`@JvmMultifileClass`).
pub const MULTI_FILE_CLASS_FACADE_KIND: i32 = 4;
/// `k` of a part of a multi-file class.
pub const MULTI_FILE_CLASS_PART_KIND: i32 = 5;

/// The most numbers a metadata version may have (`BinaryVersion.MAX_LENGTH`).
pub const MAX_VERSION_LENGTH: usize = 1024;

/// The elements of a `kotlin.Metadata` annotation as the class stores them. An element
/// that is absent is `None` (or empty, for `d1` and `d2`); the accessors apply
/// `kotlin.Metadata`'s defaults.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct KotlinHeader {
    /// `k`, the kind.
    pub kind: Option<i32>,
    /// `mv`, the metadata version.
    pub metadata_version: Option<Vec<i32>>,
    /// `d1`, each string as its UTF-16 code units.
    pub data1: Vec<Vec<u16>>,
    /// `d2`, each string as its UTF-16 code units.
    pub data2: Vec<Vec<u16>>,
    /// `xs`, the extra string.
    pub extra_string: Option<String>,
    /// `pn`, the JVM package name.
    pub package_name: Option<String>,
    /// `xi`, the extra flags.
    pub extra_int: Option<i32>,
}

impl fmt::Debug for KotlinHeader {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KotlinHeader")
            .field("kind", &self.kind)
            .field("metadata_version", &self.metadata_version)
            .field("data1", &self.data1.len())
            .field("data2", &self.data2.len())
            .field("extra_string", &self.extra_string)
            .field("package_name", &self.package_name)
            .field("extra_int", &self.extra_int)
            .finish()
    }
}

impl KotlinHeader {
    /// The kind, 1 (a class) when `k` is absent.
    #[must_use]
    pub fn kind(&self) -> i32 {
        self.kind.unwrap_or(CLASS_KIND)
    }

    /// The extra flags, 0 when `xi` is absent.
    #[must_use]
    pub fn extra_int(&self) -> i32 {
        self.extra_int.unwrap_or(0)
    }

    /// The extra string, empty when `xs` is absent.
    #[must_use]
    pub fn extra_string(&self) -> &str {
        self.extra_string.as_deref().unwrap_or("")
    }

    /// The JVM package name, empty when `pn` is absent.
    #[must_use]
    pub fn package_name(&self) -> &str {
        self.package_name.as_deref().unwrap_or("")
    }

    /// The metadata version.
    pub fn version(&self) -> Result<JvmMetadataVersion> {
        JvmMetadataVersion::from_numbers(self.metadata_version.as_deref().unwrap_or(&[]))
    }

    /// The bytes `d1` encodes (`BitEncoding`), for the kinds that store protobuf data.
    #[must_use]
    pub fn data_bytes(&self) -> Vec<u8> {
        decode_bytes(&self.data1)
    }

    /// Decodes the metadata, building at most
    /// [`MAX_DECODED_SIZE`](crate::schema::MAX_DECODED_SIZE) bytes.
    pub fn decode(&self) -> Result<KotlinClassMetadata> {
        let version = self.version()?;
        let ignore = version < JvmMetadataVersion::new(1, 4, 0);
        let metadata = match self.kind() {
            CLASS_KIND => {
                let (bytes, mut budget) = self.required_data()?;
                let (strings, class) = parse_jvm_data_within::<PbClass>(&bytes, &mut budget)?;
                let names = JvmNameResolver::new(&strings, &self.data2);
                KotlinMetadata::Class(Box::new(read_class(&class, &names, ignore, budget)?))
            }
            FILE_FACADE_KIND => KotlinMetadata::FileFacade(self.package(ignore)?),
            SYNTHETIC_CLASS_KIND => {
                if self.data1.is_empty() {
                    KotlinMetadata::SyntheticClass(None)
                } else {
                    let (bytes, mut budget) = self.required_data()?;
                    let (strings, function) =
                        parse_jvm_data_within::<PbFunction>(&bytes, &mut budget)?;
                    let names = JvmNameResolver::new(&strings, &self.data2);
                    let lambda = read_lambda(&function, &names, ignore, budget)?;
                    KotlinMetadata::SyntheticClass(Some(Box::new(lambda)))
                }
            }
            MULTI_FILE_CLASS_FACADE_KIND => KotlinMetadata::MultiFileClassFacade(
                self.data1
                    .iter()
                    .enumerate()
                    .map(|(index, units)| {
                        String::from_utf16(units).map_err(|_| Error::BadString {
                            element: "d1",
                            index,
                            at: None,
                        })
                    })
                    .collect::<Result<_>>()?,
            ),
            MULTI_FILE_CLASS_PART_KIND => KotlinMetadata::MultiFileClassPart {
                package: self.package(ignore)?,
                facade_class_name: self.extra_string().to_owned(),
            },
            _ => KotlinMetadata::Unknown,
        };
        Ok(KotlinClassMetadata {
            version,
            flags: self.extra_int(),
            metadata,
        })
    }

    /// The bytes of `d1` and what is left of the decoding budget once they are built.
    fn required_data(&self) -> Result<(Vec<u8>, usize)> {
        if self.data1.is_empty() {
            return Err(Error::MissingData);
        }
        let bytes = self.data_bytes();
        let budget = MAX_DECODED_SIZE
            .checked_sub(bytes.len())
            .ok_or(Error::BudgetExceeded {
                limit: MAX_DECODED_SIZE,
            })?;
        Ok((bytes, budget))
    }

    fn package(&self, ignore: bool) -> Result<KmPackage> {
        let (bytes, mut budget) = self.required_data()?;
        let (strings, package) = parse_jvm_data_within::<PbPackage>(&bytes, &mut budget)?;
        let names = JvmNameResolver::new(&strings, &self.data2);
        read_package(&package, &names, ignore, budget)
    }
}

/// The version of the metadata format a class was compiled with (`mv`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct JvmMetadataVersion {
    /// The major version.
    pub major: i32,
    /// The minor version.
    pub minor: i32,
    /// The patch version.
    pub patch: i32,
}

impl JvmMetadataVersion {
    /// The version `major.minor.patch`.
    #[must_use]
    pub const fn new(major: i32, minor: i32, patch: i32) -> Self {
        Self {
            major,
            minor,
            patch,
        }
    }

    /// The version `mv` holds: its first three numbers. Fails when there are none, fewer
    /// than three, more than [`MAX_VERSION_LENGTH`], a negative one among the three, or
    /// when the version is older than 1.1.0 (pre-release Kotlin).
    pub fn from_numbers(mv: &[i32]) -> Result<Self> {
        let [major, minor, patch, ..] = *mv else {
            return Err(if mv.is_empty() {
                Error::MissingVersion
            } else {
                Error::BadVersion { len: mv.len() }
            });
        };
        if mv.len() > MAX_VERSION_LENGTH || major < 0 || minor < 0 || patch < 0 {
            return Err(Error::BadVersion { len: mv.len() });
        }
        let version = Self::new(major, minor, patch);
        if version < Self::new(1, 1, 0) {
            return Err(Error::UnsupportedVersion {
                major,
                minor,
                patch,
            });
        }
        Ok(version)
    }
}

impl fmt::Display for JvmMetadataVersion {
    /// `major.minor.patch`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// What a `kotlin.Metadata` annotation describes.
#[derive(Clone, Debug, PartialEq)]
pub enum KotlinMetadata {
    /// A class (kind 1).
    Class(Box<KmClass>),
    /// The top-level declarations of one file (kind 2).
    FileFacade(KmPackage),
    /// A synthetic class (kind 3): the function of a lambda, or `None` for other
    /// synthetic classes, such as `$WhenMappings`.
    SyntheticClass(Option<Box<KmLambda>>),
    /// A multi-file class facade (kind 4): the internal names of its parts.
    MultiFileClassFacade(Vec<String>),
    /// A part of a multi-file class (kind 5).
    MultiFileClassPart {
        /// The part's top-level declarations.
        package: KmPackage,
        /// The internal name of the facade class.
        facade_class_name: String,
    },
    /// A kind this crate does not know.
    Unknown,
}

impl KotlinMetadata {
    /// The kind's name as kotlin-metadata-jvm's class names it: `Class`, `FileFacade`,
    /// `SyntheticClass`, `MultiFileClassFacade`, `MultiFileClassPart` or `Unknown`.
    #[must_use]
    pub const fn kind_name(&self) -> &'static str {
        match self {
            Self::Class(_) => "Class",
            Self::FileFacade(_) => "FileFacade",
            Self::SyntheticClass(_) => "SyntheticClass",
            Self::MultiFileClassFacade(_) => "MultiFileClassFacade",
            Self::MultiFileClassPart { .. } => "MultiFileClassPart",
            Self::Unknown => "Unknown",
        }
    }
}

/// Decoded `kotlin.Metadata`: the version, the flags and what the annotation
/// describes.
#[derive(Clone, Debug, PartialEq)]
pub struct KotlinClassMetadata {
    /// The metadata version (`mv`).
    pub version: JvmMetadataVersion,
    /// The extra flags (`xi`): bit 0 marks multi-file class parts that inherit from
    /// each other, bit 1 pre-release code, bit 3 strict version semantics, bit 4 code
    /// from the JVM IR back end, bit 5 its stable ABI.
    pub flags: i32,
    /// The declarations.
    pub metadata: KotlinMetadata,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(kind: i32, d1: &[&[u16]]) -> KotlinHeader {
        KotlinHeader {
            kind: Some(kind),
            metadata_version: Some(vec![2, 4, 0]),
            data1: d1.iter().map(|s| s.to_vec()).collect(),
            ..KotlinHeader::default()
        }
    }

    /// `d1` in UTF-8 mode for `bytes`.
    fn utf8_mode(bytes: &[u8]) -> Vec<u16> {
        std::iter::once(0)
            .chain(bytes.iter().map(|&b| u16::from(b)))
            .collect()
    }

    #[test]
    fn versions_need_three_numbers_from_1_1_on() {
        assert_eq!(
            JvmMetadataVersion::from_numbers(&[2, 4, 0]),
            Ok(JvmMetadataVersion::new(2, 4, 0))
        );
        assert_eq!(
            JvmMetadataVersion::from_numbers(&[1, 9, 0, 7])
                .unwrap()
                .to_string(),
            "1.9.0"
        );
        assert_eq!(
            JvmMetadataVersion::from_numbers(&[]),
            Err(Error::MissingVersion)
        );
        assert_eq!(
            JvmMetadataVersion::from_numbers(&[1, 4]),
            Err(Error::BadVersion { len: 2 })
        );
        assert_eq!(
            JvmMetadataVersion::from_numbers(&[1, -1, 0]),
            Err(Error::BadVersion { len: 3 })
        );
        assert_eq!(
            JvmMetadataVersion::from_numbers(&[1; 1025]),
            Err(Error::BadVersion { len: 1025 })
        );
        assert_eq!(
            JvmMetadataVersion::from_numbers(&[1, 0, 3]),
            Err(Error::UnsupportedVersion {
                major: 1,
                minor: 0,
                patch: 3
            })
        );
        assert!(JvmMetadataVersion::from_numbers(&[1, 1, 0]).is_ok());
        // Versions newer than any known are read.
        assert!(JvmMetadataVersion::from_numbers(&[99, 0, 0]).is_ok());
        assert_eq!(
            KotlinHeader::default().version(),
            Err(Error::MissingVersion)
        );
    }

    #[test]
    fn absent_elements_take_the_annotation_defaults() {
        let h = KotlinHeader::default();
        assert_eq!(h.kind(), CLASS_KIND);
        assert_eq!(h.extra_int(), 0);
        assert_eq!(h.extra_string(), "");
        assert_eq!(h.package_name(), "");
    }

    #[test]
    fn kinds_select_what_d1_holds() {
        // An empty package: an empty string table, then nothing.
        let empty_package = utf8_mode(&[0]);
        let m = header(FILE_FACADE_KIND, &[&empty_package])
            .decode()
            .unwrap();
        assert_eq!(m.version, JvmMetadataVersion::new(2, 4, 0));
        assert_eq!(
            m.metadata,
            KotlinMetadata::FileFacade(KmPackage {
                functions: vec![],
                properties: vec![],
                type_aliases: vec![],
                module_name: "main".into(),
                local_delegated_properties: vec![],
            })
        );
        assert_eq!(m.metadata.kind_name(), "FileFacade");
        // Class, file facade and part need data; a synthetic class without data is not
        // a lambda.
        for kind in [CLASS_KIND, FILE_FACADE_KIND, MULTI_FILE_CLASS_PART_KIND] {
            assert_eq!(header(kind, &[]).decode(), Err(Error::MissingData));
        }
        assert_eq!(
            header(SYNTHETIC_CLASS_KIND, &[]).decode().unwrap().metadata,
            KotlinMetadata::SyntheticClass(None)
        );
        // A facade lists its parts as plain strings.
        let part: Vec<u16> = "a/B__PartKt".encode_utf16().collect();
        assert_eq!(
            header(MULTI_FILE_CLASS_FACADE_KIND, &[&part])
                .decode()
                .unwrap()
                .metadata,
            KotlinMetadata::MultiFileClassFacade(vec!["a/B__PartKt".into()])
        );
        assert_eq!(
            header(MULTI_FILE_CLASS_FACADE_KIND, &[&[0xDC00]]).decode(),
            Err(Error::BadString {
                element: "d1",
                index: 0,
                at: None
            })
        );
        // A part takes its facade from xs.
        let mut h = header(MULTI_FILE_CLASS_PART_KIND, &[&empty_package]);
        h.extra_string = Some("a/B".into());
        match h.decode().unwrap().metadata {
            KotlinMetadata::MultiFileClassPart {
                facade_class_name, ..
            } => assert_eq!(facade_class_name, "a/B"),
            other => panic!("{other:?}"),
        }
        assert_eq!(
            header(6, &[]).decode().unwrap().metadata,
            KotlinMetadata::Unknown
        );
        assert_eq!(
            header(0, &[]).decode().unwrap().metadata.kind_name(),
            "Unknown"
        );
    }

    #[test]
    fn a_class_needs_its_name() {
        // A string table, then a class without fq_name.
        let bytes = utf8_mode(&[0]);
        assert_eq!(
            header(CLASS_KIND, &[&bytes]).decode(),
            Err(Error::MissingField {
                message: "Class",
                field: "fq_name",
                at: 1
            })
        );
        // fq_name 0 with no string table record is out of range.
        let bytes = utf8_mode(&[0, 0x18, 0]);
        assert_eq!(
            header(CLASS_KIND, &[&bytes]).decode(),
            Err(Error::StringIndex { index: 0, len: 0 })
        );
        // With a record and d2, the class reads.
        let table = [0x0A, 0x00]; // one record with all defaults
        let mut data = vec![table.len() as u8];
        data.extend(table);
        data.extend([0x18, 0x00]); // fq_name = 0
        let mut h = header(CLASS_KIND, &[&utf8_mode(&data)]);
        h.data2 = vec!["a/B".encode_utf16().collect()];
        h.extra_int = Some(48);
        let m = h.decode().unwrap();
        assert_eq!(m.flags, 48);
        match m.metadata {
            KotlinMetadata::Class(c) => {
                assert_eq!(c.name, "a/B");
                assert_eq!(c.module_name, "main");
                assert_eq!(c.flags.bits(), 6);
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_class_decodes_with_resolved_names_types_and_signatures() {
        use crate::km::{KmClassifier, KmTypeProjection, KmVariance};
        use crate::schema::tests::w;
        use crate::schema::{
            PbClass, PbFunction, PbJvmMethodSignature, PbJvmPropertySignature, PbProperty,
            PbStringTableRecord, PbStringTableTypes, PbType, PbTypeArgument, PbTypeParameter,
            PbTypeTable,
        };
        let d2 = [
            "a/Box",                   // 0
            "T",                       // 1
            "value",                   // 2
            "get",                     // 3
            "kotlin/Any",              // 4
            "getValue",                // 5
            "()Ljava/lang/Object;",    // 6
            "kotlin/collections/List", // 7
            "mod",                     // 8
        ];
        let record = w().int(PbStringTableRecord::RANGE, d2.len() as i32).build();
        let table = w().bytes(PbStringTableTypes::RECORD, &record).build();
        let type_param = w()
            .int(PbTypeParameter::ID, 0)
            .int(PbTypeParameter::NAME_FIELD, 1)
            .int(PbTypeParameter::VARIANCE, 1)
            .build();
        // Type table: 0 = Any, 1 = T (by name), 2 = List<T> (nullable from 2 on).
        let any = w().int(PbType::CLASS_NAME, 4).build();
        let t_by_name = w().int(PbType::TYPE_PARAMETER_NAME, 1).build();
        let list_of_t = w()
            .int(PbType::CLASS_NAME, 7)
            .msg(PbType::ARGUMENT, w().int(PbTypeArgument::TYPE_ID, 1))
            .build();
        let types = w()
            .bytes(PbTypeTable::TYPE, &any)
            .bytes(PbTypeTable::TYPE, &t_by_name)
            .bytes(PbTypeTable::TYPE, &list_of_t)
            .int(PbTypeTable::FIRST_NULLABLE, 2)
            .build();
        let getter = w()
            .int(PbJvmMethodSignature::NAME_FIELD, 5)
            .int(PbJvmMethodSignature::DESC, 6)
            .build();
        let property = w()
            .int(PbProperty::NAME_FIELD, 2)
            .int(PbProperty::RETURN_TYPE_ID, 1)
            .msg(
                PbProperty::PROPERTY_SIGNATURE,
                w().bytes(PbJvmPropertySignature::GETTER, &getter),
            )
            .build();
        let function = w()
            .int(PbFunction::NAME_FIELD, 3)
            .int(PbFunction::RETURN_TYPE_ID, 2)
            .build();
        let class = w()
            .int(PbClass::FQ_NAME, 0)
            .bytes(PbClass::TYPE_PARAMETER, &type_param)
            .packed(PbClass::SUPERTYPE_ID, &[0])
            .bytes(PbClass::PROPERTY, &property)
            .bytes(PbClass::FUNCTION, &function)
            .bytes(PbClass::TYPE_TABLE, &types)
            .int(PbClass::CLASS_MODULE_NAME, 8)
            .build();
        let mut data = w().varint(table.len() as u64).build();
        data.extend(&table);
        data.extend(&class);
        let mut h = header(CLASS_KIND, &[&utf8_mode(&data)]);
        h.data2 = d2.iter().map(|s| s.encode_utf16().collect()).collect();
        let KotlinMetadata::Class(c) = h.decode().unwrap().metadata else {
            panic!("not a class");
        };
        assert_eq!(c.name, "a/Box");
        assert_eq!(c.module_name, "mod");
        assert_eq!(c.type_parameters[0].name, "T");
        assert_eq!(c.type_parameters[0].variance, KmVariance::Out);
        assert_eq!(
            c.supertypes[0].classifier,
            KmClassifier::Class("kotlin/Any".into())
        );
        let p = &c.properties[0];
        assert_eq!(p.name, "value");
        assert_eq!(p.return_type.classifier, KmClassifier::TypeParameter(0));
        assert!(!p.return_type.is_nullable());
        assert_eq!(
            p.getter_signature.as_ref().unwrap().to_string(),
            "getValue()Ljava/lang/Object;"
        );
        assert_eq!(p.field_signature, None);
        let f = &c.functions[0];
        assert_eq!(f.name, "get");
        assert!(f.return_type.is_nullable());
        let KmTypeProjection::Type { type_, .. } = &f.return_type.arguments[0] else {
            panic!("star");
        };
        assert_eq!(type_.classifier, KmClassifier::TypeParameter(0));
        // No signature in the metadata: the descriptor is computed from the classes of
        // the types, here only the return type's, List.
        assert_eq!(
            f.signature.as_ref().unwrap().to_string(),
            "get()Ljava/util/List;"
        );
    }

    #[test]
    fn debug_output_shows_counts_not_data() {
        let h = header(CLASS_KIND, &[&[0, 1, 2]]);
        let s = format!("{h:?}");
        assert!(s.contains("data1: 1"), "{s}");
    }
}
