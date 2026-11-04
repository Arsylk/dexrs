//! The opcode table.
//!
//! One declarative table ([`opcodes!`](macro@opcodes) below) lists every opcode the Dalvik
//! bytecode defines with its byte value, mnemonic, format, reference kind and semantic
//! flags, and generates [`Opcode`] and its lookups from it; the six opcodes that DEX
//! versions after 035 added are named in [`Opcode::min_dex_version`]. The 32 byte values
//! the bytecode leaves undefined decode to [`Opcode::Unused`]; the three payload
//! pseudo-instructions, which are identified by a whole code unit rather than a byte, are
//! the three remaining variants.
//!
//! The unit tests check every row against a copy of ART's own opcode list, so that a
//! wrong or swapped row cannot pass unnoticed.

use crate::flags::Flags;
use crate::format::Format;

/// What the index operand of an instruction refers to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RefKind {
    /// The instruction has no index operand.
    None,
    /// An index into `string_ids`.
    String,
    /// An index into `type_ids`.
    Type,
    /// An index into `field_ids`.
    Field,
    /// An index into `method_ids`. The `45cc`/`4rcc` formats carry a prototype index too.
    Method,
    /// An index into `proto_ids`.
    Proto,
    /// An index into `call_site_ids`.
    CallSite,
    /// An index into `method_handles`.
    MethodHandle,
}

impl RefKind {
    /// The name `dexdump` uses in front of the `@index` of an operand, such as `string`
    /// in `string@0004`, or `none` when there is no index.
    pub const fn name(self) -> &'static str {
        match self {
            RefKind::None => "none",
            RefKind::String => "string",
            RefKind::Type => "type",
            RefKind::Field => "field",
            RefKind::Method => "method",
            RefKind::Proto => "proto",
            RefKind::CallSite => "call_site",
            RefKind::MethodHandle => "method_handle",
        }
    }
}

impl core::fmt::Display for RefKind {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(self.name())
    }
}

/// The first code unit of a `packed-switch-payload`.
pub const PACKED_SWITCH_IDENT: u16 = 0x0100;
/// The first code unit of a `sparse-switch-payload`.
pub const SPARSE_SWITCH_IDENT: u16 = 0x0200;
/// The first code unit of a `fill-array-data-payload`.
pub const FILL_ARRAY_DATA_IDENT: u16 = 0x0300;

/// Everything the table knows about one opcode.
#[derive(Debug, Clone, Copy)]
struct OpcodeInfo {
    name: &'static str,
    format: Format,
    ref_kind: RefKind,
    flags: Flags,
}

/// Generates [`Opcode`] and its lookups from the table of defined opcodes.
///
/// Each row is `byte Variant "mnemonic" Format RefKind [FLAGS...];`.
macro_rules! opcodes {
    ($( $byte:literal $variant:ident $name:literal $format:ident $ref:ident [$($flag:ident)*]; )*) => {
        /// A Dalvik opcode.
        ///
        /// Every byte value decodes to exactly one variant through
        /// [`from_byte`](Opcode::from_byte): the 224 defined opcodes, or
        /// [`Unused`](Opcode::Unused) carrying the byte for the 32 values the bytecode
        /// leaves undefined (`0x3e..=0x43`, `0x73`, `0x79..=0x7a`, `0xe3..=0xf9`). The
        /// three payload pseudo-instructions are identified by a whole code unit
        /// (`0x0100`, `0x0200`, `0x0300`) and come from [`from_unit`](Opcode::from_unit).
        ///
        /// The discriminant is one byte; the whole value is two bytes.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        #[repr(u8)]
        pub enum Opcode {
            $(
                #[doc = concat!("`", $name, "` (opcode `", stringify!($byte), "`).")]
                $variant,
            )*
            /// A byte value the bytecode does not define, carrying that byte. Values come
            /// from [`from_byte`](Opcode::from_byte); a `Unused` built by hand with a
            /// defined byte is not a meaningful opcode.
            Unused(u8),
            /// `packed-switch-payload`, the pseudo-instruction whose first code unit is
            /// [`PACKED_SWITCH_IDENT`].
            PackedSwitchPayload,
            /// `sparse-switch-payload`, the pseudo-instruction whose first code unit is
            /// [`SPARSE_SWITCH_IDENT`].
            SparseSwitchPayload,
            /// `fill-array-data-payload`, the pseudo-instruction whose first code unit is
            /// [`FILL_ARRAY_DATA_IDENT`].
            FillArrayDataPayload,
        }

        impl Opcode {
            /// The opcode of an instruction whose low opcode byte is `byte`.
            ///
            /// Never returns a payload pseudo-opcode: see [`from_unit`](Opcode::from_unit).
            pub const fn from_byte(byte: u8) -> Opcode {
                match byte {
                    $( $byte => Opcode::$variant, )*
                    other => Opcode::Unused(other),
                }
            }

            /// The low byte of the first code unit of an instruction with this opcode.
            ///
            /// For the payload pseudo-opcodes this is `0x00`, the `nop` byte their
            /// identifiers share.
            pub const fn byte(self) -> u8 {
                match self {
                    $( Opcode::$variant => $byte, )*
                    Opcode::Unused(byte) => byte,
                    Opcode::PackedSwitchPayload
                    | Opcode::SparseSwitchPayload
                    | Opcode::FillArrayDataPayload => 0x00,
                }
            }

            const fn info(self) -> OpcodeInfo {
                match self {
                    $(
                        Opcode::$variant => OpcodeInfo {
                            name: $name,
                            format: Format::$format,
                            ref_kind: RefKind::$ref,
                            flags: Flags::empty()$(.union(Flags::$flag))*,
                        },
                    )*
                    Opcode::Unused(byte) => OpcodeInfo {
                        name: unused_name(byte),
                        format: Format::F10x,
                        ref_kind: RefKind::None,
                        flags: Flags::ODD,
                    },
                    Opcode::PackedSwitchPayload => OpcodeInfo {
                        name: "packed-switch-payload",
                        format: Format::Payload,
                        ref_kind: RefKind::None,
                        flags: Flags::ODD,
                    },
                    Opcode::SparseSwitchPayload => OpcodeInfo {
                        name: "sparse-switch-payload",
                        format: Format::Payload,
                        ref_kind: RefKind::None,
                        flags: Flags::ODD,
                    },
                    Opcode::FillArrayDataPayload => OpcodeInfo {
                        name: "fill-array-data-payload",
                        format: Format::Payload,
                        ref_kind: RefKind::None,
                        flags: Flags::ODD,
                    },
                }
            }
        }
    };
}

opcodes! {
    0x00 Nop "nop" F10x None [CAN_CONTINUE ODD];
    0x01 Move "move" F12x None [CAN_CONTINUE SETS_REGISTER];
    0x02 MoveFrom16 "move/from16" F22x None [CAN_CONTINUE SETS_REGISTER];
    0x03 Move16 "move/16" F32x None [CAN_CONTINUE SETS_REGISTER];
    0x04 MoveWide "move-wide" F12x None [CAN_CONTINUE SETS_REGISTER SETS_WIDE];
    0x05 MoveWideFrom16 "move-wide/from16" F22x None [CAN_CONTINUE SETS_REGISTER SETS_WIDE];
    0x06 MoveWide16 "move-wide/16" F32x None [CAN_CONTINUE SETS_REGISTER SETS_WIDE];
    0x07 MoveObject "move-object" F12x None [CAN_CONTINUE SETS_REGISTER];
    0x08 MoveObjectFrom16 "move-object/from16" F22x None [CAN_CONTINUE SETS_REGISTER];
    0x09 MoveObject16 "move-object/16" F32x None [CAN_CONTINUE SETS_REGISTER];
    0x0a MoveResult "move-result" F11x None [CAN_CONTINUE SETS_REGISTER];
    0x0b MoveResultWide "move-result-wide" F11x None [CAN_CONTINUE SETS_REGISTER SETS_WIDE];
    0x0c MoveResultObject "move-result-object" F11x None [CAN_CONTINUE SETS_REGISTER];
    0x0d MoveException "move-exception" F11x None [CAN_CONTINUE SETS_REGISTER];
    0x0e ReturnVoid "return-void" F10x None [RETURN];
    0x0f Return "return" F11x None [RETURN];
    0x10 ReturnWide "return-wide" F11x None [RETURN];
    0x11 ReturnObject "return-object" F11x None [RETURN];
    0x12 Const4 "const/4" F11n None [CAN_CONTINUE SETS_REGISTER];
    0x13 Const16 "const/16" F21s None [CAN_CONTINUE SETS_REGISTER];
    0x14 Const "const" F31i None [CAN_CONTINUE SETS_REGISTER];
    0x15 ConstHigh16 "const/high16" F21h None [CAN_CONTINUE SETS_REGISTER];
    0x16 ConstWide16 "const-wide/16" F21s None [CAN_CONTINUE SETS_REGISTER SETS_WIDE];
    0x17 ConstWide32 "const-wide/32" F31i None [CAN_CONTINUE SETS_REGISTER SETS_WIDE];
    0x18 ConstWide "const-wide" F51l None [CAN_CONTINUE SETS_REGISTER SETS_WIDE];
    0x19 ConstWideHigh16 "const-wide/high16" F21h None [CAN_CONTINUE SETS_REGISTER SETS_WIDE];
    0x1a ConstString "const-string" F21c String [CAN_THROW CAN_CONTINUE SETS_REGISTER];
    0x1b ConstStringJumbo "const-string/jumbo" F31c String [CAN_THROW CAN_CONTINUE SETS_REGISTER];
    0x1c ConstClass "const-class" F21c Type [CAN_THROW CAN_CONTINUE SETS_REGISTER];
    0x1d MonitorEnter "monitor-enter" F11x None [CAN_THROW CAN_CONTINUE];
    0x1e MonitorExit "monitor-exit" F11x None [CAN_THROW CAN_CONTINUE];
    0x1f CheckCast "check-cast" F21c Type [CAN_THROW CAN_CONTINUE SETS_REGISTER];
    0x20 InstanceOf "instance-of" F22c Type [CAN_THROW CAN_CONTINUE SETS_REGISTER];
    0x21 ArrayLength "array-length" F12x None [CAN_THROW CAN_CONTINUE SETS_REGISTER];
    0x22 NewInstance "new-instance" F21c Type [CAN_THROW CAN_CONTINUE SETS_REGISTER CAN_INITIALIZE];
    0x23 NewArray "new-array" F22c Type [CAN_THROW CAN_CONTINUE SETS_REGISTER];
    0x24 FilledNewArray "filled-new-array" F35c Type [CAN_THROW CAN_CONTINUE SETS_RESULT];
    0x25 FilledNewArrayRange "filled-new-array/range" F3rc Type [CAN_THROW CAN_CONTINUE SETS_RESULT];
    0x26 FillArrayData "fill-array-data" F31t None [CAN_THROW CAN_CONTINUE];
    0x27 Throw "throw" F11x None [CAN_THROW];
    0x28 Goto "goto" F10t None [BRANCH];
    0x29 Goto16 "goto/16" F20t None [BRANCH];
    0x2a Goto32 "goto/32" F30t None [BRANCH];
    0x2b PackedSwitch "packed-switch" F31t None [CAN_CONTINUE SWITCH];
    0x2c SparseSwitch "sparse-switch" F31t None [CAN_CONTINUE SWITCH];
    0x2d CmplFloat "cmpl-float" F23x None [CAN_CONTINUE SETS_REGISTER];
    0x2e CmpgFloat "cmpg-float" F23x None [CAN_CONTINUE SETS_REGISTER];
    0x2f CmplDouble "cmpl-double" F23x None [CAN_CONTINUE SETS_REGISTER];
    0x30 CmpgDouble "cmpg-double" F23x None [CAN_CONTINUE SETS_REGISTER];
    0x31 CmpLong "cmp-long" F23x None [CAN_CONTINUE SETS_REGISTER];
    0x32 IfEq "if-eq" F22t None [CAN_CONTINUE BRANCH];
    0x33 IfNe "if-ne" F22t None [CAN_CONTINUE BRANCH];
    0x34 IfLt "if-lt" F22t None [CAN_CONTINUE BRANCH];
    0x35 IfGe "if-ge" F22t None [CAN_CONTINUE BRANCH];
    0x36 IfGt "if-gt" F22t None [CAN_CONTINUE BRANCH];
    0x37 IfLe "if-le" F22t None [CAN_CONTINUE BRANCH];
    0x38 IfEqz "if-eqz" F21t None [CAN_CONTINUE BRANCH];
    0x39 IfNez "if-nez" F21t None [CAN_CONTINUE BRANCH];
    0x3a IfLtz "if-ltz" F21t None [CAN_CONTINUE BRANCH];
    0x3b IfGez "if-gez" F21t None [CAN_CONTINUE BRANCH];
    0x3c IfGtz "if-gtz" F21t None [CAN_CONTINUE BRANCH];
    0x3d IfLez "if-lez" F21t None [CAN_CONTINUE BRANCH];
    0x44 Aget "aget" F23x None [CAN_THROW CAN_CONTINUE SETS_REGISTER];
    0x45 AgetWide "aget-wide" F23x None [CAN_THROW CAN_CONTINUE SETS_REGISTER SETS_WIDE];
    0x46 AgetObject "aget-object" F23x None [CAN_THROW CAN_CONTINUE SETS_REGISTER];
    0x47 AgetBoolean "aget-boolean" F23x None [CAN_THROW CAN_CONTINUE SETS_REGISTER];
    0x48 AgetByte "aget-byte" F23x None [CAN_THROW CAN_CONTINUE SETS_REGISTER];
    0x49 AgetChar "aget-char" F23x None [CAN_THROW CAN_CONTINUE SETS_REGISTER];
    0x4a AgetShort "aget-short" F23x None [CAN_THROW CAN_CONTINUE SETS_REGISTER];
    0x4b Aput "aput" F23x None [CAN_THROW CAN_CONTINUE];
    0x4c AputWide "aput-wide" F23x None [CAN_THROW CAN_CONTINUE];
    0x4d AputObject "aput-object" F23x None [CAN_THROW CAN_CONTINUE];
    0x4e AputBoolean "aput-boolean" F23x None [CAN_THROW CAN_CONTINUE];
    0x4f AputByte "aput-byte" F23x None [CAN_THROW CAN_CONTINUE];
    0x50 AputChar "aput-char" F23x None [CAN_THROW CAN_CONTINUE];
    0x51 AputShort "aput-short" F23x None [CAN_THROW CAN_CONTINUE];
    0x52 Iget "iget" F22c Field [CAN_THROW CAN_CONTINUE SETS_REGISTER];
    0x53 IgetWide "iget-wide" F22c Field [CAN_THROW CAN_CONTINUE SETS_REGISTER SETS_WIDE];
    0x54 IgetObject "iget-object" F22c Field [CAN_THROW CAN_CONTINUE SETS_REGISTER];
    0x55 IgetBoolean "iget-boolean" F22c Field [CAN_THROW CAN_CONTINUE SETS_REGISTER];
    0x56 IgetByte "iget-byte" F22c Field [CAN_THROW CAN_CONTINUE SETS_REGISTER];
    0x57 IgetChar "iget-char" F22c Field [CAN_THROW CAN_CONTINUE SETS_REGISTER];
    0x58 IgetShort "iget-short" F22c Field [CAN_THROW CAN_CONTINUE SETS_REGISTER];
    0x59 Iput "iput" F22c Field [CAN_THROW CAN_CONTINUE];
    0x5a IputWide "iput-wide" F22c Field [CAN_THROW CAN_CONTINUE];
    0x5b IputObject "iput-object" F22c Field [CAN_THROW CAN_CONTINUE];
    0x5c IputBoolean "iput-boolean" F22c Field [CAN_THROW CAN_CONTINUE];
    0x5d IputByte "iput-byte" F22c Field [CAN_THROW CAN_CONTINUE];
    0x5e IputChar "iput-char" F22c Field [CAN_THROW CAN_CONTINUE];
    0x5f IputShort "iput-short" F22c Field [CAN_THROW CAN_CONTINUE];
    0x60 Sget "sget" F21c Field [CAN_THROW CAN_CONTINUE SETS_REGISTER CAN_INITIALIZE];
    0x61 SgetWide "sget-wide" F21c Field [CAN_THROW CAN_CONTINUE SETS_REGISTER SETS_WIDE CAN_INITIALIZE];
    0x62 SgetObject "sget-object" F21c Field [CAN_THROW CAN_CONTINUE SETS_REGISTER CAN_INITIALIZE];
    0x63 SgetBoolean "sget-boolean" F21c Field [CAN_THROW CAN_CONTINUE SETS_REGISTER CAN_INITIALIZE];
    0x64 SgetByte "sget-byte" F21c Field [CAN_THROW CAN_CONTINUE SETS_REGISTER CAN_INITIALIZE];
    0x65 SgetChar "sget-char" F21c Field [CAN_THROW CAN_CONTINUE SETS_REGISTER CAN_INITIALIZE];
    0x66 SgetShort "sget-short" F21c Field [CAN_THROW CAN_CONTINUE SETS_REGISTER CAN_INITIALIZE];
    0x67 Sput "sput" F21c Field [CAN_THROW CAN_CONTINUE CAN_INITIALIZE];
    0x68 SputWide "sput-wide" F21c Field [CAN_THROW CAN_CONTINUE CAN_INITIALIZE];
    0x69 SputObject "sput-object" F21c Field [CAN_THROW CAN_CONTINUE CAN_INITIALIZE];
    0x6a SputBoolean "sput-boolean" F21c Field [CAN_THROW CAN_CONTINUE CAN_INITIALIZE];
    0x6b SputByte "sput-byte" F21c Field [CAN_THROW CAN_CONTINUE CAN_INITIALIZE];
    0x6c SputChar "sput-char" F21c Field [CAN_THROW CAN_CONTINUE CAN_INITIALIZE];
    0x6d SputShort "sput-short" F21c Field [CAN_THROW CAN_CONTINUE CAN_INITIALIZE];
    0x6e InvokeVirtual "invoke-virtual" F35c Method [CAN_THROW CAN_CONTINUE INVOKE SETS_RESULT];
    0x6f InvokeSuper "invoke-super" F35c Method [CAN_THROW CAN_CONTINUE INVOKE SETS_RESULT];
    0x70 InvokeDirect "invoke-direct" F35c Method [CAN_THROW CAN_CONTINUE INVOKE SETS_RESULT];
    0x71 InvokeStatic "invoke-static" F35c Method [CAN_THROW CAN_CONTINUE INVOKE SETS_RESULT CAN_INITIALIZE];
    0x72 InvokeInterface "invoke-interface" F35c Method [CAN_THROW CAN_CONTINUE INVOKE SETS_RESULT];
    0x74 InvokeVirtualRange "invoke-virtual/range" F3rc Method [CAN_THROW CAN_CONTINUE INVOKE SETS_RESULT];
    0x75 InvokeSuperRange "invoke-super/range" F3rc Method [CAN_THROW CAN_CONTINUE INVOKE SETS_RESULT];
    0x76 InvokeDirectRange "invoke-direct/range" F3rc Method [CAN_THROW CAN_CONTINUE INVOKE SETS_RESULT];
    0x77 InvokeStaticRange "invoke-static/range" F3rc Method [CAN_THROW CAN_CONTINUE INVOKE SETS_RESULT CAN_INITIALIZE];
    0x78 InvokeInterfaceRange "invoke-interface/range" F3rc Method [CAN_THROW CAN_CONTINUE INVOKE SETS_RESULT];
    0x7b NegInt "neg-int" F12x None [CAN_CONTINUE SETS_REGISTER];
    0x7c NotInt "not-int" F12x None [CAN_CONTINUE SETS_REGISTER];
    0x7d NegLong "neg-long" F12x None [CAN_CONTINUE SETS_REGISTER SETS_WIDE];
    0x7e NotLong "not-long" F12x None [CAN_CONTINUE SETS_REGISTER SETS_WIDE];
    0x7f NegFloat "neg-float" F12x None [CAN_CONTINUE SETS_REGISTER];
    0x80 NegDouble "neg-double" F12x None [CAN_CONTINUE SETS_REGISTER SETS_WIDE];
    0x81 IntToLong "int-to-long" F12x None [CAN_CONTINUE SETS_REGISTER SETS_WIDE];
    0x82 IntToFloat "int-to-float" F12x None [CAN_CONTINUE SETS_REGISTER];
    0x83 IntToDouble "int-to-double" F12x None [CAN_CONTINUE SETS_REGISTER SETS_WIDE];
    0x84 LongToInt "long-to-int" F12x None [CAN_CONTINUE SETS_REGISTER];
    0x85 LongToFloat "long-to-float" F12x None [CAN_CONTINUE SETS_REGISTER];
    0x86 LongToDouble "long-to-double" F12x None [CAN_CONTINUE SETS_REGISTER SETS_WIDE];
    0x87 FloatToInt "float-to-int" F12x None [CAN_CONTINUE SETS_REGISTER];
    0x88 FloatToLong "float-to-long" F12x None [CAN_CONTINUE SETS_REGISTER SETS_WIDE];
    0x89 FloatToDouble "float-to-double" F12x None [CAN_CONTINUE SETS_REGISTER SETS_WIDE];
    0x8a DoubleToInt "double-to-int" F12x None [CAN_CONTINUE SETS_REGISTER];
    0x8b DoubleToLong "double-to-long" F12x None [CAN_CONTINUE SETS_REGISTER SETS_WIDE];
    0x8c DoubleToFloat "double-to-float" F12x None [CAN_CONTINUE SETS_REGISTER];
    0x8d IntToByte "int-to-byte" F12x None [CAN_CONTINUE SETS_REGISTER];
    0x8e IntToChar "int-to-char" F12x None [CAN_CONTINUE SETS_REGISTER];
    0x8f IntToShort "int-to-short" F12x None [CAN_CONTINUE SETS_REGISTER];
    0x90 AddInt "add-int" F23x None [CAN_CONTINUE SETS_REGISTER];
    0x91 SubInt "sub-int" F23x None [CAN_CONTINUE SETS_REGISTER];
    0x92 MulInt "mul-int" F23x None [CAN_CONTINUE SETS_REGISTER];
    0x93 DivInt "div-int" F23x None [CAN_THROW CAN_CONTINUE SETS_REGISTER];
    0x94 RemInt "rem-int" F23x None [CAN_THROW CAN_CONTINUE SETS_REGISTER];
    0x95 AndInt "and-int" F23x None [CAN_CONTINUE SETS_REGISTER];
    0x96 OrInt "or-int" F23x None [CAN_CONTINUE SETS_REGISTER];
    0x97 XorInt "xor-int" F23x None [CAN_CONTINUE SETS_REGISTER];
    0x98 ShlInt "shl-int" F23x None [CAN_CONTINUE SETS_REGISTER];
    0x99 ShrInt "shr-int" F23x None [CAN_CONTINUE SETS_REGISTER];
    0x9a UshrInt "ushr-int" F23x None [CAN_CONTINUE SETS_REGISTER];
    0x9b AddLong "add-long" F23x None [CAN_CONTINUE SETS_REGISTER SETS_WIDE];
    0x9c SubLong "sub-long" F23x None [CAN_CONTINUE SETS_REGISTER SETS_WIDE];
    0x9d MulLong "mul-long" F23x None [CAN_CONTINUE SETS_REGISTER SETS_WIDE];
    0x9e DivLong "div-long" F23x None [CAN_THROW CAN_CONTINUE SETS_REGISTER SETS_WIDE];
    0x9f RemLong "rem-long" F23x None [CAN_THROW CAN_CONTINUE SETS_REGISTER SETS_WIDE];
    0xa0 AndLong "and-long" F23x None [CAN_CONTINUE SETS_REGISTER SETS_WIDE];
    0xa1 OrLong "or-long" F23x None [CAN_CONTINUE SETS_REGISTER SETS_WIDE];
    0xa2 XorLong "xor-long" F23x None [CAN_CONTINUE SETS_REGISTER SETS_WIDE];
    0xa3 ShlLong "shl-long" F23x None [CAN_CONTINUE SETS_REGISTER SETS_WIDE];
    0xa4 ShrLong "shr-long" F23x None [CAN_CONTINUE SETS_REGISTER SETS_WIDE];
    0xa5 UshrLong "ushr-long" F23x None [CAN_CONTINUE SETS_REGISTER SETS_WIDE];
    0xa6 AddFloat "add-float" F23x None [CAN_CONTINUE SETS_REGISTER];
    0xa7 SubFloat "sub-float" F23x None [CAN_CONTINUE SETS_REGISTER];
    0xa8 MulFloat "mul-float" F23x None [CAN_CONTINUE SETS_REGISTER];
    0xa9 DivFloat "div-float" F23x None [CAN_CONTINUE SETS_REGISTER];
    0xaa RemFloat "rem-float" F23x None [CAN_CONTINUE SETS_REGISTER];
    0xab AddDouble "add-double" F23x None [CAN_CONTINUE SETS_REGISTER SETS_WIDE];
    0xac SubDouble "sub-double" F23x None [CAN_CONTINUE SETS_REGISTER SETS_WIDE];
    0xad MulDouble "mul-double" F23x None [CAN_CONTINUE SETS_REGISTER SETS_WIDE];
    0xae DivDouble "div-double" F23x None [CAN_CONTINUE SETS_REGISTER SETS_WIDE];
    0xaf RemDouble "rem-double" F23x None [CAN_CONTINUE SETS_REGISTER SETS_WIDE];
    0xb0 AddInt2addr "add-int/2addr" F12x None [CAN_CONTINUE SETS_REGISTER];
    0xb1 SubInt2addr "sub-int/2addr" F12x None [CAN_CONTINUE SETS_REGISTER];
    0xb2 MulInt2addr "mul-int/2addr" F12x None [CAN_CONTINUE SETS_REGISTER];
    0xb3 DivInt2addr "div-int/2addr" F12x None [CAN_THROW CAN_CONTINUE SETS_REGISTER];
    0xb4 RemInt2addr "rem-int/2addr" F12x None [CAN_THROW CAN_CONTINUE SETS_REGISTER];
    0xb5 AndInt2addr "and-int/2addr" F12x None [CAN_CONTINUE SETS_REGISTER];
    0xb6 OrInt2addr "or-int/2addr" F12x None [CAN_CONTINUE SETS_REGISTER];
    0xb7 XorInt2addr "xor-int/2addr" F12x None [CAN_CONTINUE SETS_REGISTER];
    0xb8 ShlInt2addr "shl-int/2addr" F12x None [CAN_CONTINUE SETS_REGISTER];
    0xb9 ShrInt2addr "shr-int/2addr" F12x None [CAN_CONTINUE SETS_REGISTER];
    0xba UshrInt2addr "ushr-int/2addr" F12x None [CAN_CONTINUE SETS_REGISTER];
    0xbb AddLong2addr "add-long/2addr" F12x None [CAN_CONTINUE SETS_REGISTER SETS_WIDE];
    0xbc SubLong2addr "sub-long/2addr" F12x None [CAN_CONTINUE SETS_REGISTER SETS_WIDE];
    0xbd MulLong2addr "mul-long/2addr" F12x None [CAN_CONTINUE SETS_REGISTER SETS_WIDE];
    0xbe DivLong2addr "div-long/2addr" F12x None [CAN_THROW CAN_CONTINUE SETS_REGISTER SETS_WIDE];
    0xbf RemLong2addr "rem-long/2addr" F12x None [CAN_THROW CAN_CONTINUE SETS_REGISTER SETS_WIDE];
    0xc0 AndLong2addr "and-long/2addr" F12x None [CAN_CONTINUE SETS_REGISTER SETS_WIDE];
    0xc1 OrLong2addr "or-long/2addr" F12x None [CAN_CONTINUE SETS_REGISTER SETS_WIDE];
    0xc2 XorLong2addr "xor-long/2addr" F12x None [CAN_CONTINUE SETS_REGISTER SETS_WIDE];
    0xc3 ShlLong2addr "shl-long/2addr" F12x None [CAN_CONTINUE SETS_REGISTER SETS_WIDE];
    0xc4 ShrLong2addr "shr-long/2addr" F12x None [CAN_CONTINUE SETS_REGISTER SETS_WIDE];
    0xc5 UshrLong2addr "ushr-long/2addr" F12x None [CAN_CONTINUE SETS_REGISTER SETS_WIDE];
    0xc6 AddFloat2addr "add-float/2addr" F12x None [CAN_CONTINUE SETS_REGISTER];
    0xc7 SubFloat2addr "sub-float/2addr" F12x None [CAN_CONTINUE SETS_REGISTER];
    0xc8 MulFloat2addr "mul-float/2addr" F12x None [CAN_CONTINUE SETS_REGISTER];
    0xc9 DivFloat2addr "div-float/2addr" F12x None [CAN_CONTINUE SETS_REGISTER];
    0xca RemFloat2addr "rem-float/2addr" F12x None [CAN_CONTINUE SETS_REGISTER];
    0xcb AddDouble2addr "add-double/2addr" F12x None [CAN_CONTINUE SETS_REGISTER SETS_WIDE];
    0xcc SubDouble2addr "sub-double/2addr" F12x None [CAN_CONTINUE SETS_REGISTER SETS_WIDE];
    0xcd MulDouble2addr "mul-double/2addr" F12x None [CAN_CONTINUE SETS_REGISTER SETS_WIDE];
    0xce DivDouble2addr "div-double/2addr" F12x None [CAN_CONTINUE SETS_REGISTER SETS_WIDE];
    0xcf RemDouble2addr "rem-double/2addr" F12x None [CAN_CONTINUE SETS_REGISTER SETS_WIDE];
    0xd0 AddIntLit16 "add-int/lit16" F22s None [CAN_CONTINUE SETS_REGISTER];
    0xd1 RsubInt "rsub-int" F22s None [CAN_CONTINUE SETS_REGISTER];
    0xd2 MulIntLit16 "mul-int/lit16" F22s None [CAN_CONTINUE SETS_REGISTER];
    0xd3 DivIntLit16 "div-int/lit16" F22s None [CAN_THROW CAN_CONTINUE SETS_REGISTER];
    0xd4 RemIntLit16 "rem-int/lit16" F22s None [CAN_THROW CAN_CONTINUE SETS_REGISTER];
    0xd5 AndIntLit16 "and-int/lit16" F22s None [CAN_CONTINUE SETS_REGISTER];
    0xd6 OrIntLit16 "or-int/lit16" F22s None [CAN_CONTINUE SETS_REGISTER];
    0xd7 XorIntLit16 "xor-int/lit16" F22s None [CAN_CONTINUE SETS_REGISTER];
    0xd8 AddIntLit8 "add-int/lit8" F22b None [CAN_CONTINUE SETS_REGISTER];
    0xd9 RsubIntLit8 "rsub-int/lit8" F22b None [CAN_CONTINUE SETS_REGISTER];
    0xda MulIntLit8 "mul-int/lit8" F22b None [CAN_CONTINUE SETS_REGISTER];
    0xdb DivIntLit8 "div-int/lit8" F22b None [CAN_THROW CAN_CONTINUE SETS_REGISTER];
    0xdc RemIntLit8 "rem-int/lit8" F22b None [CAN_THROW CAN_CONTINUE SETS_REGISTER];
    0xdd AndIntLit8 "and-int/lit8" F22b None [CAN_CONTINUE SETS_REGISTER];
    0xde OrIntLit8 "or-int/lit8" F22b None [CAN_CONTINUE SETS_REGISTER];
    0xdf XorIntLit8 "xor-int/lit8" F22b None [CAN_CONTINUE SETS_REGISTER];
    0xe0 ShlIntLit8 "shl-int/lit8" F22b None [CAN_CONTINUE SETS_REGISTER];
    0xe1 ShrIntLit8 "shr-int/lit8" F22b None [CAN_CONTINUE SETS_REGISTER];
    0xe2 UshrIntLit8 "ushr-int/lit8" F22b None [CAN_CONTINUE SETS_REGISTER];
    0xfa InvokePolymorphic "invoke-polymorphic" F45cc Method [CAN_THROW CAN_CONTINUE INVOKE SETS_RESULT];
    0xfb InvokePolymorphicRange "invoke-polymorphic/range" F4rcc Method [CAN_THROW CAN_CONTINUE INVOKE SETS_RESULT];
    0xfc InvokeCustom "invoke-custom" F35c CallSite [CAN_THROW CAN_CONTINUE INVOKE SETS_RESULT];
    0xfd InvokeCustomRange "invoke-custom/range" F3rc CallSite [CAN_THROW CAN_CONTINUE INVOKE SETS_RESULT];
    0xfe ConstMethodHandle "const-method-handle" F21c MethodHandle [CAN_THROW CAN_CONTINUE SETS_REGISTER];
    0xff ConstMethodType "const-method-type" F21c Proto [CAN_THROW CAN_CONTINUE SETS_REGISTER];
}

/// The `dexdump` name of an unused opcode byte.
///
/// Bytes that the bytecode does define have no unused name; a hand-built `Unused` with
/// such a byte is named plain `unused`.
const fn unused_name(byte: u8) -> &'static str {
    match byte {
        0x3e => "unused-3e",
        0x3f => "unused-3f",
        0x40 => "unused-40",
        0x41 => "unused-41",
        0x42 => "unused-42",
        0x43 => "unused-43",
        0x73 => "unused-73",
        0x79 => "unused-79",
        0x7a => "unused-7a",
        0xe3 => "unused-e3",
        0xe4 => "unused-e4",
        0xe5 => "unused-e5",
        0xe6 => "unused-e6",
        0xe7 => "unused-e7",
        0xe8 => "unused-e8",
        0xe9 => "unused-e9",
        0xea => "unused-ea",
        0xeb => "unused-eb",
        0xec => "unused-ec",
        0xed => "unused-ed",
        0xee => "unused-ee",
        0xef => "unused-ef",
        0xf0 => "unused-f0",
        0xf1 => "unused-f1",
        0xf2 => "unused-f2",
        0xf3 => "unused-f3",
        0xf4 => "unused-f4",
        0xf5 => "unused-f5",
        0xf6 => "unused-f6",
        0xf7 => "unused-f7",
        0xf8 => "unused-f8",
        0xf9 => "unused-f9",
        _ => "unused",
    }
}

impl Opcode {
    /// The opcode of an instruction whose first code unit is `unit`.
    ///
    /// This is [`from_byte`](Opcode::from_byte) of the low byte, except that the three
    /// payload identifiers map to their pseudo-opcodes. A `nop` whose high byte is any
    /// other value stays a plain `nop`, as it does for `dexdump` and the runtime.
    pub const fn from_unit(unit: u16) -> Opcode {
        match unit {
            PACKED_SWITCH_IDENT => Opcode::PackedSwitchPayload,
            SPARSE_SWITCH_IDENT => Opcode::SparseSwitchPayload,
            FILL_ARRAY_DATA_IDENT => Opcode::FillArrayDataPayload,
            other => Opcode::from_byte((other & 0xff) as u8),
        }
    }

    /// The mnemonic as `dexdump` and `smali` spell it, such as `move-wide/from16`;
    /// `unused-3e` for an unused byte; `packed-switch-payload`, `sparse-switch-payload`
    /// and `fill-array-data-payload` for the pseudo-opcodes.
    pub const fn name(self) -> &'static str {
        self.info().name
    }

    /// The instruction format of this opcode.
    pub const fn format(self) -> Format {
        self.info().format
    }

    /// What the index operand refers to, or [`RefKind::None`] when there is none.
    pub const fn ref_kind(self) -> RefKind {
        self.info().ref_kind
    }

    /// The semantic flags of this opcode. [`Flags`] documents which opcodes carry each
    /// flag.
    pub const fn flags(self) -> Flags {
        self.info().flags
    }

    /// The first DEX format version whose code may contain this opcode, as the number in
    /// the magic (`35` for `dex\n035`), following the Dalvik bytecode reference:
    ///
    /// - 38 for `invoke-polymorphic`, `invoke-polymorphic/range`, `invoke-custom` and
    ///   `invoke-custom/range`, "present in Dex files from version 038 onwards";
    /// - 39 for `const-method-handle` and `const-method-type`, from version 039;
    /// - 35 for the rest of the instruction set and the three payload pseudo-opcodes;
    /// - `None` for an [unused](Opcode::is_unused) byte, which no version defines.
    ///
    /// As far as versions go, an opcode may appear in a file of version `v` exactly when
    /// this is `Some(m)` with `m <= v`. The decoder does not check it, as neither `dexdump`
    /// nor ART's verifier does: decoding needs no version, and the file reader or the
    /// lifter, which know it, compare it with this.
    pub const fn min_dex_version(self) -> Option<u16> {
        match self {
            Opcode::Unused(_) => None,
            Opcode::InvokePolymorphic
            | Opcode::InvokePolymorphicRange
            | Opcode::InvokeCustom
            | Opcode::InvokeCustomRange => Some(38),
            Opcode::ConstMethodHandle | Opcode::ConstMethodType => Some(39),
            _ => Some(35),
        }
    }

    /// Whether this is one of the three payload pseudo-opcodes.
    pub const fn is_payload(self) -> bool {
        matches!(
            self,
            Opcode::PackedSwitchPayload
                | Opcode::SparseSwitchPayload
                | Opcode::FillArrayDataPayload
        )
    }

    /// Whether this is a byte value the bytecode does not define.
    pub const fn is_unused(self) -> bool {
        matches!(self, Opcode::Unused(_))
    }

    /// The identifying first code unit of a payload pseudo-opcode, `None` otherwise.
    pub const fn payload_ident(self) -> Option<u16> {
        match self {
            Opcode::PackedSwitchPayload => Some(PACKED_SWITCH_IDENT),
            Opcode::SparseSwitchPayload => Some(SPARSE_SWITCH_IDENT),
            Opcode::FillArrayDataPayload => Some(FILL_ARRAY_DATA_IDENT),
            _ => None,
        }
    }
}

impl core::fmt::Display for Opcode {
    /// The mnemonic.
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(self.name())
    }
}

#[cfg(test)]
mod tests {
    // Tests: a malformed reference row or a disagreement is a test failure, so panicking
    // and indexing the reference are right.
    #![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

    use super::*;
    use std::string::ToString;
    use std::vec::Vec;

    /// ART's opcode list, the `DEX_INSTRUCTION_LIST` of
    /// `art/libdexfile/dex/dex_instruction_list.h` (AOSP, last changed in commit
    /// `d5e2f776`), one row per byte value: the opcode, the mnemonic, the format, the
    /// index kind and the flags, with ART's `instruction_code`, `extended_flags` and
    /// `verifier_flags` columns dropped and the flags joined by `|` without spaces.
    ///
    /// It is copied from the runtime, not from the `opcodes!` table, so that
    /// [`opcode_table_matches_art`] is a check against an independent reference: a row
    /// with a wrong mnemonic, format, index kind or control-flow flag, or two swapped
    /// rows, fails it.
    const ART_INSTRUCTION_LIST: &str = "
0x00 nop k10x kIndexNone kContinue
0x01 move k12x kIndexNone kContinue
0x02 move/from16 k22x kIndexNone kContinue
0x03 move/16 k32x kIndexNone kContinue
0x04 move-wide k12x kIndexNone kContinue
0x05 move-wide/from16 k22x kIndexNone kContinue
0x06 move-wide/16 k32x kIndexNone kContinue
0x07 move-object k12x kIndexNone kContinue
0x08 move-object/from16 k22x kIndexNone kContinue
0x09 move-object/16 k32x kIndexNone kContinue
0x0A move-result k11x kIndexNone kContinue
0x0B move-result-wide k11x kIndexNone kContinue
0x0C move-result-object k11x kIndexNone kContinue
0x0D move-exception k11x kIndexNone kContinue
0x0E return-void k10x kIndexNone kReturn
0x0F return k11x kIndexNone kReturn
0x10 return-wide k11x kIndexNone kReturn
0x11 return-object k11x kIndexNone kReturn
0x12 const/4 k11n kIndexNone kContinue
0x13 const/16 k21s kIndexNone kContinue
0x14 const k31i kIndexNone kContinue
0x15 const/high16 k21h kIndexNone kContinue
0x16 const-wide/16 k21s kIndexNone kContinue
0x17 const-wide/32 k31i kIndexNone kContinue
0x18 const-wide k51l kIndexNone kContinue
0x19 const-wide/high16 k21h kIndexNone kContinue
0x1A const-string k21c kIndexStringRef kContinue|kThrow
0x1B const-string/jumbo k31c kIndexStringRef kContinue|kThrow
0x1C const-class k21c kIndexTypeRef kContinue|kThrow
0x1D monitor-enter k11x kIndexNone kContinue|kThrow
0x1E monitor-exit k11x kIndexNone kContinue|kThrow
0x1F check-cast k21c kIndexTypeRef kContinue|kThrow
0x20 instance-of k22c kIndexTypeRef kContinue|kThrow
0x21 array-length k12x kIndexNone kContinue|kThrow
0x22 new-instance k21c kIndexTypeRef kContinue|kThrow
0x23 new-array k22c kIndexTypeRef kContinue|kThrow
0x24 filled-new-array k35c kIndexTypeRef kContinue|kThrow
0x25 filled-new-array/range k3rc kIndexTypeRef kContinue|kThrow
0x26 fill-array-data k31t kIndexNone kContinue|kThrow
0x27 throw k11x kIndexNone kThrow
0x28 goto k10t kIndexNone kBranch|kUnconditional
0x29 goto/16 k20t kIndexNone kBranch|kUnconditional
0x2A goto/32 k30t kIndexNone kBranch|kUnconditional
0x2B packed-switch k31t kIndexNone kContinue|kSwitch
0x2C sparse-switch k31t kIndexNone kContinue|kSwitch
0x2D cmpl-float k23x kIndexNone kContinue
0x2E cmpg-float k23x kIndexNone kContinue
0x2F cmpl-double k23x kIndexNone kContinue
0x30 cmpg-double k23x kIndexNone kContinue
0x31 cmp-long k23x kIndexNone kContinue
0x32 if-eq k22t kIndexNone kContinue|kBranch
0x33 if-ne k22t kIndexNone kContinue|kBranch
0x34 if-lt k22t kIndexNone kContinue|kBranch
0x35 if-ge k22t kIndexNone kContinue|kBranch
0x36 if-gt k22t kIndexNone kContinue|kBranch
0x37 if-le k22t kIndexNone kContinue|kBranch
0x38 if-eqz k21t kIndexNone kContinue|kBranch
0x39 if-nez k21t kIndexNone kContinue|kBranch
0x3A if-ltz k21t kIndexNone kContinue|kBranch
0x3B if-gez k21t kIndexNone kContinue|kBranch
0x3C if-gtz k21t kIndexNone kContinue|kBranch
0x3D if-lez k21t kIndexNone kContinue|kBranch
0x3E unused-3e k10x kIndexUnknown 0
0x3F unused-3f k10x kIndexUnknown 0
0x40 unused-40 k10x kIndexUnknown 0
0x41 unused-41 k10x kIndexUnknown 0
0x42 unused-42 k10x kIndexUnknown 0
0x43 unused-43 k10x kIndexUnknown 0
0x44 aget k23x kIndexNone kContinue|kThrow
0x45 aget-wide k23x kIndexNone kContinue|kThrow
0x46 aget-object k23x kIndexNone kContinue|kThrow
0x47 aget-boolean k23x kIndexNone kContinue|kThrow
0x48 aget-byte k23x kIndexNone kContinue|kThrow
0x49 aget-char k23x kIndexNone kContinue|kThrow
0x4A aget-short k23x kIndexNone kContinue|kThrow
0x4B aput k23x kIndexNone kContinue|kThrow
0x4C aput-wide k23x kIndexNone kContinue|kThrow
0x4D aput-object k23x kIndexNone kContinue|kThrow
0x4E aput-boolean k23x kIndexNone kContinue|kThrow
0x4F aput-byte k23x kIndexNone kContinue|kThrow
0x50 aput-char k23x kIndexNone kContinue|kThrow
0x51 aput-short k23x kIndexNone kContinue|kThrow
0x52 iget k22c kIndexFieldRef kContinue|kThrow
0x53 iget-wide k22c kIndexFieldRef kContinue|kThrow
0x54 iget-object k22c kIndexFieldRef kContinue|kThrow
0x55 iget-boolean k22c kIndexFieldRef kContinue|kThrow
0x56 iget-byte k22c kIndexFieldRef kContinue|kThrow
0x57 iget-char k22c kIndexFieldRef kContinue|kThrow
0x58 iget-short k22c kIndexFieldRef kContinue|kThrow
0x59 iput k22c kIndexFieldRef kContinue|kThrow
0x5A iput-wide k22c kIndexFieldRef kContinue|kThrow
0x5B iput-object k22c kIndexFieldRef kContinue|kThrow
0x5C iput-boolean k22c kIndexFieldRef kContinue|kThrow
0x5D iput-byte k22c kIndexFieldRef kContinue|kThrow
0x5E iput-char k22c kIndexFieldRef kContinue|kThrow
0x5F iput-short k22c kIndexFieldRef kContinue|kThrow
0x60 sget k21c kIndexFieldRef kContinue|kThrow
0x61 sget-wide k21c kIndexFieldRef kContinue|kThrow
0x62 sget-object k21c kIndexFieldRef kContinue|kThrow
0x63 sget-boolean k21c kIndexFieldRef kContinue|kThrow
0x64 sget-byte k21c kIndexFieldRef kContinue|kThrow
0x65 sget-char k21c kIndexFieldRef kContinue|kThrow
0x66 sget-short k21c kIndexFieldRef kContinue|kThrow
0x67 sput k21c kIndexFieldRef kContinue|kThrow
0x68 sput-wide k21c kIndexFieldRef kContinue|kThrow
0x69 sput-object k21c kIndexFieldRef kContinue|kThrow
0x6A sput-boolean k21c kIndexFieldRef kContinue|kThrow
0x6B sput-byte k21c kIndexFieldRef kContinue|kThrow
0x6C sput-char k21c kIndexFieldRef kContinue|kThrow
0x6D sput-short k21c kIndexFieldRef kContinue|kThrow
0x6E invoke-virtual k35c kIndexMethodRef kContinue|kThrow|kInvoke
0x6F invoke-super k35c kIndexMethodRef kContinue|kThrow|kInvoke
0x70 invoke-direct k35c kIndexMethodRef kContinue|kThrow|kInvoke
0x71 invoke-static k35c kIndexMethodRef kContinue|kThrow|kInvoke
0x72 invoke-interface k35c kIndexMethodRef kContinue|kThrow|kInvoke
0x73 unused-73 k10x kIndexUnknown 0
0x74 invoke-virtual/range k3rc kIndexMethodRef kContinue|kThrow|kInvoke
0x75 invoke-super/range k3rc kIndexMethodRef kContinue|kThrow|kInvoke
0x76 invoke-direct/range k3rc kIndexMethodRef kContinue|kThrow|kInvoke
0x77 invoke-static/range k3rc kIndexMethodRef kContinue|kThrow|kInvoke
0x78 invoke-interface/range k3rc kIndexMethodRef kContinue|kThrow|kInvoke
0x79 unused-79 k10x kIndexUnknown 0
0x7A unused-7a k10x kIndexUnknown 0
0x7B neg-int k12x kIndexNone kContinue
0x7C not-int k12x kIndexNone kContinue
0x7D neg-long k12x kIndexNone kContinue
0x7E not-long k12x kIndexNone kContinue
0x7F neg-float k12x kIndexNone kContinue
0x80 neg-double k12x kIndexNone kContinue
0x81 int-to-long k12x kIndexNone kContinue
0x82 int-to-float k12x kIndexNone kContinue
0x83 int-to-double k12x kIndexNone kContinue
0x84 long-to-int k12x kIndexNone kContinue
0x85 long-to-float k12x kIndexNone kContinue
0x86 long-to-double k12x kIndexNone kContinue
0x87 float-to-int k12x kIndexNone kContinue
0x88 float-to-long k12x kIndexNone kContinue
0x89 float-to-double k12x kIndexNone kContinue
0x8A double-to-int k12x kIndexNone kContinue
0x8B double-to-long k12x kIndexNone kContinue
0x8C double-to-float k12x kIndexNone kContinue
0x8D int-to-byte k12x kIndexNone kContinue
0x8E int-to-char k12x kIndexNone kContinue
0x8F int-to-short k12x kIndexNone kContinue
0x90 add-int k23x kIndexNone kContinue
0x91 sub-int k23x kIndexNone kContinue
0x92 mul-int k23x kIndexNone kContinue
0x93 div-int k23x kIndexNone kContinue|kThrow
0x94 rem-int k23x kIndexNone kContinue|kThrow
0x95 and-int k23x kIndexNone kContinue
0x96 or-int k23x kIndexNone kContinue
0x97 xor-int k23x kIndexNone kContinue
0x98 shl-int k23x kIndexNone kContinue
0x99 shr-int k23x kIndexNone kContinue
0x9A ushr-int k23x kIndexNone kContinue
0x9B add-long k23x kIndexNone kContinue
0x9C sub-long k23x kIndexNone kContinue
0x9D mul-long k23x kIndexNone kContinue
0x9E div-long k23x kIndexNone kContinue|kThrow
0x9F rem-long k23x kIndexNone kContinue|kThrow
0xA0 and-long k23x kIndexNone kContinue
0xA1 or-long k23x kIndexNone kContinue
0xA2 xor-long k23x kIndexNone kContinue
0xA3 shl-long k23x kIndexNone kContinue
0xA4 shr-long k23x kIndexNone kContinue
0xA5 ushr-long k23x kIndexNone kContinue
0xA6 add-float k23x kIndexNone kContinue
0xA7 sub-float k23x kIndexNone kContinue
0xA8 mul-float k23x kIndexNone kContinue
0xA9 div-float k23x kIndexNone kContinue
0xAA rem-float k23x kIndexNone kContinue
0xAB add-double k23x kIndexNone kContinue
0xAC sub-double k23x kIndexNone kContinue
0xAD mul-double k23x kIndexNone kContinue
0xAE div-double k23x kIndexNone kContinue
0xAF rem-double k23x kIndexNone kContinue
0xB0 add-int/2addr k12x kIndexNone kContinue
0xB1 sub-int/2addr k12x kIndexNone kContinue
0xB2 mul-int/2addr k12x kIndexNone kContinue
0xB3 div-int/2addr k12x kIndexNone kContinue|kThrow
0xB4 rem-int/2addr k12x kIndexNone kContinue|kThrow
0xB5 and-int/2addr k12x kIndexNone kContinue
0xB6 or-int/2addr k12x kIndexNone kContinue
0xB7 xor-int/2addr k12x kIndexNone kContinue
0xB8 shl-int/2addr k12x kIndexNone kContinue
0xB9 shr-int/2addr k12x kIndexNone kContinue
0xBA ushr-int/2addr k12x kIndexNone kContinue
0xBB add-long/2addr k12x kIndexNone kContinue
0xBC sub-long/2addr k12x kIndexNone kContinue
0xBD mul-long/2addr k12x kIndexNone kContinue
0xBE div-long/2addr k12x kIndexNone kContinue|kThrow
0xBF rem-long/2addr k12x kIndexNone kContinue|kThrow
0xC0 and-long/2addr k12x kIndexNone kContinue
0xC1 or-long/2addr k12x kIndexNone kContinue
0xC2 xor-long/2addr k12x kIndexNone kContinue
0xC3 shl-long/2addr k12x kIndexNone kContinue
0xC4 shr-long/2addr k12x kIndexNone kContinue
0xC5 ushr-long/2addr k12x kIndexNone kContinue
0xC6 add-float/2addr k12x kIndexNone kContinue
0xC7 sub-float/2addr k12x kIndexNone kContinue
0xC8 mul-float/2addr k12x kIndexNone kContinue
0xC9 div-float/2addr k12x kIndexNone kContinue
0xCA rem-float/2addr k12x kIndexNone kContinue
0xCB add-double/2addr k12x kIndexNone kContinue
0xCC sub-double/2addr k12x kIndexNone kContinue
0xCD mul-double/2addr k12x kIndexNone kContinue
0xCE div-double/2addr k12x kIndexNone kContinue
0xCF rem-double/2addr k12x kIndexNone kContinue
0xD0 add-int/lit16 k22s kIndexNone kContinue
0xD1 rsub-int k22s kIndexNone kContinue
0xD2 mul-int/lit16 k22s kIndexNone kContinue
0xD3 div-int/lit16 k22s kIndexNone kContinue|kThrow
0xD4 rem-int/lit16 k22s kIndexNone kContinue|kThrow
0xD5 and-int/lit16 k22s kIndexNone kContinue
0xD6 or-int/lit16 k22s kIndexNone kContinue
0xD7 xor-int/lit16 k22s kIndexNone kContinue
0xD8 add-int/lit8 k22b kIndexNone kContinue
0xD9 rsub-int/lit8 k22b kIndexNone kContinue
0xDA mul-int/lit8 k22b kIndexNone kContinue
0xDB div-int/lit8 k22b kIndexNone kContinue|kThrow
0xDC rem-int/lit8 k22b kIndexNone kContinue|kThrow
0xDD and-int/lit8 k22b kIndexNone kContinue
0xDE or-int/lit8 k22b kIndexNone kContinue
0xDF xor-int/lit8 k22b kIndexNone kContinue
0xE0 shl-int/lit8 k22b kIndexNone kContinue
0xE1 shr-int/lit8 k22b kIndexNone kContinue
0xE2 ushr-int/lit8 k22b kIndexNone kContinue
0xE3 unused-e3 k10x kIndexUnknown 0
0xE4 unused-e4 k10x kIndexUnknown 0
0xE5 unused-e5 k10x kIndexUnknown 0
0xE6 unused-e6 k10x kIndexUnknown 0
0xE7 unused-e7 k10x kIndexUnknown 0
0xE8 unused-e8 k10x kIndexUnknown 0
0xE9 unused-e9 k10x kIndexUnknown 0
0xEA unused-ea k10x kIndexUnknown 0
0xEB unused-eb k10x kIndexUnknown 0
0xEC unused-ec k10x kIndexUnknown 0
0xED unused-ed k10x kIndexUnknown 0
0xEE unused-ee k10x kIndexUnknown 0
0xEF unused-ef k10x kIndexUnknown 0
0xF0 unused-f0 k10x kIndexUnknown 0
0xF1 unused-f1 k10x kIndexUnknown 0
0xF2 unused-f2 k10x kIndexUnknown 0
0xF3 unused-f3 k10x kIndexUnknown 0
0xF4 unused-f4 k10x kIndexUnknown 0
0xF5 unused-f5 k10x kIndexUnknown 0
0xF6 unused-f6 k10x kIndexUnknown 0
0xF7 unused-f7 k10x kIndexUnknown 0
0xF8 unused-f8 k10x kIndexUnknown 0
0xF9 unused-f9 k10x kIndexUnknown 0
0xFA invoke-polymorphic k45cc kIndexMethodAndProtoRef kContinue|kThrow|kInvoke
0xFB invoke-polymorphic/range k4rcc kIndexMethodAndProtoRef kContinue|kThrow|kInvoke
0xFC invoke-custom k35c kIndexCallSiteRef kContinue|kThrow
0xFD invoke-custom/range k3rc kIndexCallSiteRef kContinue|kThrow
0xFE const-method-handle k21c kIndexMethodHandleRef kContinue|kThrow
0xFF const-method-type k21c kIndexProtoRef kContinue|kThrow
";

    /// ART's control-flow flags and the flag of this crate that each one is.
    /// `kUnconditional` has no counterpart: it marks a `BRANCH` without `CAN_CONTINUE`.
    const ART_FLAGS: [(&str, Flags); 6] = [
        ("kContinue", Flags::CAN_CONTINUE),
        ("kThrow", Flags::CAN_THROW),
        ("kBranch", Flags::BRANCH),
        ("kSwitch", Flags::SWITCH),
        ("kReturn", Flags::RETURN),
        ("kInvoke", Flags::INVOKE),
    ];

    /// The reference kind of ART's index kind. The unused bytes have `kIndexUnknown`;
    /// `kIndexMethodAndProtoRef` is a method index with a prototype index after it.
    fn ref_kind_of_art_index(index: &str) -> RefKind {
        match index {
            "kIndexNone" | "kIndexUnknown" => RefKind::None,
            "kIndexStringRef" => RefKind::String,
            "kIndexTypeRef" => RefKind::Type,
            "kIndexFieldRef" => RefKind::Field,
            "kIndexMethodRef" | "kIndexMethodAndProtoRef" => RefKind::Method,
            "kIndexProtoRef" => RefKind::Proto,
            "kIndexCallSiteRef" => RefKind::CallSite,
            "kIndexMethodHandleRef" => RefKind::MethodHandle,
            other => panic!("unknown ART index kind {other}"),
        }
    }

    #[test]
    fn opcode_table_matches_art() {
        let compared = ART_FLAGS
            .iter()
            .fold(Flags::empty(), |all, &(_, flag)| all | flag);
        let mut seen = [false; 256];
        for line in ART_INSTRUCTION_LIST.lines().filter(|l| !l.is_empty()) {
            let fields: Vec<&str> = line.split(' ').collect();
            let &[byte, name, format, index, flags] = fields.as_slice() else {
                panic!("malformed reference row `{line}`");
            };
            let byte = u8::from_str_radix(byte.strip_prefix("0x").unwrap(), 16).unwrap();
            assert!(!seen[usize::from(byte)], "{byte:#04x} is listed twice");
            seen[usize::from(byte)] = true;
            let op = Opcode::from_byte(byte);
            let here = std::format!("{byte:#04x} (ART: {name})");
            assert_eq!(op.name(), name, "{here}: mnemonic");
            assert_eq!(
                format.strip_prefix('k'),
                Some(op.format().id()),
                "{here}: format"
            );
            assert_eq!(op.ref_kind(), ref_kind_of_art_index(index), "{here}: index");
            assert_eq!(
                matches!(op.format(), Format::F45cc | Format::F4rcc),
                index == "kIndexMethodAndProtoRef",
                "{here}: a prototype index exactly where ART has one"
            );
            assert_eq!(op.is_unused(), index == "kIndexUnknown", "{here}: unused");
            let mut expected = Flags::empty();
            let mut unconditional = false;
            for flag in flags.split('|').filter(|&f| f != "0") {
                if flag == "kUnconditional" {
                    unconditional = true;
                    continue;
                }
                let &(_, ours) = ART_FLAGS
                    .iter()
                    .find(|&&(art, _)| art == flag)
                    .unwrap_or_else(|| panic!("{here}: unknown ART flag {flag}"));
                expected |= ours;
            }
            // The one deliberate difference, documented on `Flags`: ART's list leaves
            // kInvoke off invoke-custom and invoke-custom/range, which call the target
            // method of a call site and can be followed by a move-result.
            if matches!(byte, 0xfc | 0xfd) {
                assert!(!expected.contains(Flags::INVOKE), "{here}: ART changed");
                expected |= Flags::INVOKE;
            }
            assert_eq!(op.flags() & compared, expected, "{here}: flags");
            assert_eq!(
                unconditional,
                op.flags().contains(Flags::BRANCH) && !op.flags().contains(Flags::CAN_CONTINUE),
                "{here}: kUnconditional"
            );
        }
        let missing: Vec<usize> = (0..256).filter(|&b| !seen[b]).collect();
        assert!(missing.is_empty(), "rows missing for {missing:02x?}");
    }

    #[test]
    fn opcodes_added_after_version_035_name_their_version() {
        // The Dalvik bytecode reference: 0xfa..0xfd are "present in Dex files from
        // version 038 onwards", 0xfe and 0xff from version 039.
        for byte in 0..=u8::MAX {
            let expected = match byte {
                _ if UNUSED.contains(&byte) => None,
                0xfa..=0xfd => Some(38),
                0xfe | 0xff => Some(39),
                _ => Some(35),
            };
            let op = Opcode::from_byte(byte);
            assert_eq!(op.min_dex_version(), expected, "{byte:#04x} {op}");
        }
        for op in [
            Opcode::PackedSwitchPayload,
            Opcode::SparseSwitchPayload,
            Opcode::FillArrayDataPayload,
        ] {
            assert_eq!(op.min_dex_version(), Some(35), "{op}");
        }
        assert_eq!(Opcode::InvokeCustom.min_dex_version(), Some(38));
        assert_eq!(Opcode::ConstMethodType.min_dex_version(), Some(39));
        assert_eq!(Opcode::Unused(0x73).min_dex_version(), None);
    }

    const UNUSED: [u8; 32] = [
        0x3e, 0x3f, 0x40, 0x41, 0x42, 0x43, 0x73, 0x79, 0x7a, 0xe3, 0xe4, 0xe5, 0xe6, 0xe7, 0xe8,
        0xe9, 0xea, 0xeb, 0xec, 0xed, 0xee, 0xef, 0xf0, 0xf1, 0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7,
        0xf8, 0xf9,
    ];

    #[test]
    fn every_byte_round_trips_and_is_consistent() {
        let mut defined = 0;
        for byte in 0..=u8::MAX {
            let op = Opcode::from_byte(byte);
            assert_eq!(op.byte(), byte, "{op:?}");
            assert_eq!(Opcode::from_unit(u16::from(byte)), op);
            assert_eq!(op.to_string(), op.name());
            assert!(!op.is_payload());
            assert_eq!(op.payload_ident(), None);
            let name = op.name();
            let format = op.format();
            let flags = op.flags();
            if UNUSED.contains(&byte) {
                assert_eq!(op, Opcode::Unused(byte));
                assert!(op.is_unused());
                assert_eq!(name, std::format!("unused-{byte:02x}"));
                assert_eq!(format, Format::F10x);
                assert_eq!(flags, Flags::ODD);
                continue;
            }
            defined += 1;
            assert!(!op.is_unused());
            assert!(!name.starts_with("unused"), "{byte:#04x} is {name}");
            assert!(!format.is_suggested_only(), "{name} uses {format}");
            assert_ne!(format, Format::Payload);

            // Mnemonic suffixes and prefixes pin the format.
            if name.ends_with("/range") {
                assert!(
                    matches!(format, Format::F3rc | Format::F4rcc),
                    "{name}: {format}"
                );
            }
            if name.ends_with("/from16") {
                assert_eq!(format, Format::F22x, "{name}");
            }
            if name.starts_with("move") && name.ends_with("/16") {
                assert_eq!(format, Format::F32x, "{name}");
            }
            if name.ends_with("/high16") {
                assert_eq!(format, Format::F21h, "{name}");
            }
            if name.ends_with("/jumbo") {
                assert_eq!(format, Format::F31c, "{name}");
            }
            if name.ends_with("/lit8") {
                assert_eq!(format, Format::F22b, "{name}");
            }
            if name.ends_with("/lit16") || name == "rsub-int" {
                assert_eq!(format, Format::F22s, "{name}");
            }
            if name.ends_with("/2addr") {
                assert_eq!(format, Format::F12x, "{name}");
            }
            if name.ends_with("/4") {
                assert_eq!(format, Format::F11n, "{name}");
            }
            if name.starts_with("const") && name.ends_with("/16") {
                assert_eq!(format, Format::F21s, "{name}");
            }
            if name.starts_with("invoke-") {
                assert!(flags.contains(Flags::INVOKE | Flags::SETS_RESULT | Flags::CAN_THROW));
                assert!(
                    format.is_register_list() || format.is_register_range(),
                    "{name}"
                );
            } else {
                assert!(!flags.contains(Flags::INVOKE), "{name}");
            }
            if name.starts_with("if-") || name.starts_with("goto") {
                assert!(flags.contains(Flags::BRANCH), "{name}");
                assert!(format.has_target(), "{name}");
            } else {
                assert!(!flags.contains(Flags::BRANCH), "{name}");
            }
            if name.ends_with("-switch") {
                assert!(
                    flags.contains(Flags::SWITCH | Flags::CAN_CONTINUE),
                    "{name}"
                );
                assert_eq!(format, Format::F31t);
            } else {
                assert!(!flags.contains(Flags::SWITCH), "{name}");
            }
            assert_eq!(
                flags.contains(Flags::RETURN),
                name.starts_with("return"),
                "{name}"
            );
            if name.starts_with("return") || name == "throw" || name.starts_with("goto") {
                assert!(!flags.contains(Flags::CAN_CONTINUE), "{name}");
            } else {
                assert!(flags.contains(Flags::CAN_CONTINUE), "{name}");
            }
            // Exactly one of continue / unconditional branch / return / throw-only.
            let terminal = flags.contains(Flags::RETURN)
                || (flags.contains(Flags::BRANCH) && !flags.contains(Flags::CAN_CONTINUE))
                || name == "throw";
            assert_ne!(terminal, flags.contains(Flags::CAN_CONTINUE), "{name}");
            if flags.contains(Flags::SETS_WIDE) {
                assert!(flags.contains(Flags::SETS_REGISTER), "{name}");
                assert!(
                    name.contains("wide")
                        || name.contains("long")
                        || name.contains("double")
                        || name.ends_with("-to-long")
                        || name.ends_with("-to-double"),
                    "{name}"
                );
            }
            if flags.contains(Flags::SETS_RESULT) {
                assert!(
                    flags.contains(Flags::INVOKE) || name.starts_with("filled-new-array"),
                    "{name}"
                );
                assert!(!flags.contains(Flags::SETS_REGISTER), "{name}");
            }
            assert_eq!(flags.contains(Flags::ODD), name == "nop", "{name}");
            // Index-carrying formats have a reference kind and nothing else does.
            let indexed = matches!(
                format,
                Format::F21c
                    | Format::F22c
                    | Format::F31c
                    | Format::F35c
                    | Format::F3rc
                    | Format::F45cc
                    | Format::F4rcc
            );
            assert_eq!(op.ref_kind() != RefKind::None, indexed, "{name}: {format}");
            if matches!(format, Format::F45cc | Format::F4rcc) {
                assert_eq!(op.ref_kind(), RefKind::Method, "{name}");
            }
            if format == Format::F31c {
                assert_eq!(op.ref_kind(), RefKind::String, "{name}");
            }
        }
        assert_eq!(defined, 224);
    }

    #[test]
    fn names_are_unique() {
        let names: Vec<&str> = (0..=u8::MAX).map(|b| Opcode::from_byte(b).name()).collect();
        for (i, a) in names.iter().enumerate() {
            for b in names.iter().skip(i + 1) {
                assert_ne!(a, b);
            }
        }
    }

    #[test]
    fn throwing_instructions_are_flagged() {
        let must_throw = [
            "const-string",
            "const-string/jumbo",
            "const-class",
            "const-method-handle",
            "const-method-type",
            "monitor-enter",
            "monitor-exit",
            "check-cast",
            "instance-of",
            "array-length",
            "new-instance",
            "new-array",
            "filled-new-array",
            "filled-new-array/range",
            "fill-array-data",
            "throw",
            "div-int",
            "rem-int",
            "div-long",
            "rem-long",
            "div-int/2addr",
            "rem-int/2addr",
            "div-long/2addr",
            "rem-long/2addr",
            "div-int/lit16",
            "rem-int/lit16",
            "div-int/lit8",
            "rem-int/lit8",
        ];
        let never_throw = [
            "nop",
            "move",
            "move-result",
            "move-exception",
            "return-void",
            "const",
            "const-wide",
            "goto",
            "if-eq",
            "packed-switch",
            "cmp-long",
            "add-int",
            "div-float",
            "rem-float",
            "div-double",
            "rem-double",
            "div-float/2addr",
            "rem-double/2addr",
            "int-to-long",
            "neg-int",
            "shl-int/lit8",
        ];
        for byte in 0..=u8::MAX {
            let op = Opcode::from_byte(byte);
            let name = op.name();
            let throws = op.flags().contains(Flags::CAN_THROW);
            let prefix_throws = ["invoke-", "aget", "aput", "iget", "iput", "sget", "sput"]
                .iter()
                .any(|p| name.starts_with(p));
            if prefix_throws || must_throw.contains(&name) {
                assert!(throws, "{name} can throw");
            }
            if never_throw.contains(&name) {
                assert!(!throws, "{name} cannot throw");
            }
        }
    }

    #[test]
    fn class_initialisers_and_register_writers() {
        let init = ["new-instance", "invoke-static", "invoke-static/range"];
        for byte in 0..=u8::MAX {
            let op = Opcode::from_byte(byte);
            let name = op.name();
            let expected =
                init.contains(&name) || name.starts_with("sget") || name.starts_with("sput");
            assert_eq!(
                op.flags().contains(Flags::CAN_INITIALIZE),
                expected,
                "{name}"
            );
            let writes = op.flags().contains(Flags::SETS_REGISTER);
            let expected_writes = name.starts_with("move")
                || name.starts_with("const")
                || name.starts_with("aget")
                || name.starts_with("iget")
                || name.starts_with("sget")
                || name.starts_with("cmp")
                || name.starts_with("neg-")
                || name.starts_with("not-")
                || name.contains("-to-")
                || [
                    "add-", "sub-", "mul-", "div-", "rem-", "and-", "or-", "xor-", "shl-", "shr-",
                    "ushr-", "rsub-",
                ]
                .iter()
                .any(|p| name.starts_with(p))
                || matches!(
                    name,
                    "check-cast" | "instance-of" | "array-length" | "new-instance" | "new-array"
                );
            assert_eq!(writes, expected_writes, "{name}");
        }
    }

    #[test]
    fn payload_pseudo_opcodes() {
        assert_eq!(Opcode::from_unit(0x0100), Opcode::PackedSwitchPayload);
        assert_eq!(Opcode::from_unit(0x0200), Opcode::SparseSwitchPayload);
        assert_eq!(Opcode::from_unit(0x0300), Opcode::FillArrayDataPayload);
        assert_eq!(Opcode::from_unit(0x0400), Opcode::Nop);
        assert_eq!(Opcode::from_unit(0xff00), Opcode::Nop);
        assert_eq!(Opcode::from_unit(0x0001), Opcode::Move);
        // const/4 v0, #-1: dexdump prints the bytes `12f0`, which are the unit 0xf012.
        assert_eq!(Opcode::from_unit(0xf012), Opcode::Const4);
        assert_eq!(Opcode::from_unit(0x12f0), Opcode::Unused(0xf0));
        // 0x0101 is move v1, v0: only a 0x00 low byte can start a payload.
        assert_eq!(Opcode::from_unit(0x0101), Opcode::Move);
        for (op, name, ident) in [
            (
                Opcode::PackedSwitchPayload,
                "packed-switch-payload",
                PACKED_SWITCH_IDENT,
            ),
            (
                Opcode::SparseSwitchPayload,
                "sparse-switch-payload",
                SPARSE_SWITCH_IDENT,
            ),
            (
                Opcode::FillArrayDataPayload,
                "fill-array-data-payload",
                FILL_ARRAY_DATA_IDENT,
            ),
        ] {
            assert!(op.is_payload());
            assert!(!op.is_unused());
            assert_eq!(op.name(), name);
            assert_eq!(op.format(), Format::Payload);
            assert_eq!(op.format().units(), None);
            assert_eq!(op.ref_kind(), RefKind::None);
            assert_eq!(op.flags(), Flags::ODD);
            assert_eq!(op.byte(), 0x00);
            assert_eq!(op.payload_ident(), Some(ident));
        }
    }

    #[test]
    fn spot_checks_against_the_reference() {
        assert_eq!(Opcode::from_byte(0x05).name(), "move-wide/from16");
        assert_eq!(Opcode::from_byte(0x19).name(), "const-wide/high16");
        assert_eq!(Opcode::from_byte(0x74).name(), "invoke-virtual/range");
        assert_eq!(Opcode::from_byte(0xd1).name(), "rsub-int");
        assert_eq!(Opcode::from_byte(0xd9).name(), "rsub-int/lit8");
        assert_eq!(Opcode::from_byte(0xfa), Opcode::InvokePolymorphic);
        assert_eq!(Opcode::InvokePolymorphic.format(), Format::F45cc);
        assert_eq!(Opcode::InvokePolymorphicRange.format(), Format::F4rcc);
        assert_eq!(Opcode::InvokeCustom.ref_kind(), RefKind::CallSite);
        assert_eq!(Opcode::InvokeCustomRange.format(), Format::F3rc);
        assert_eq!(Opcode::ConstMethodHandle.ref_kind(), RefKind::MethodHandle);
        assert_eq!(Opcode::ConstMethodType.ref_kind(), RefKind::Proto);
        assert_eq!(Opcode::ConstStringJumbo.format(), Format::F31c);
        assert_eq!(Opcode::Goto32.format(), Format::F30t);
        assert_eq!(Opcode::Move16.format(), Format::F32x);
        assert_eq!(Opcode::ConstWide.format(), Format::F51l);
        assert_eq!(Opcode::Unused(0x3e).name(), "unused-3e");
        assert_eq!(Opcode::Unused(0xf9).name(), "unused-f9");
        assert_eq!(Opcode::Unused(0x01).name(), "unused");
        assert_eq!(core::mem::size_of::<Opcode>(), 2);
        assert_eq!(RefKind::CallSite.to_string(), "call_site");
        assert_eq!(RefKind::None.name(), "none");
    }
}
