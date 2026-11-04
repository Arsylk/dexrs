//! One decode test per instruction format over hand-built code units, checking every
//! operand, the `dexdump` text, and truncation of every format.
//!
//! Where a `dexdump` oracle line exists for the same code units (see
//! `fixtures/external/oracle`), the expected text is that line minus the resolved symbol.

// Tests: a failure to decode hand-built input is a test failure, so panicking is right.
#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

use dexrs_insn::{CodeUnit, Error, Flags, Format, Insn, Opcode, RefKind, decode};

/// Little-endian bytes of the given code units.
fn units(units: &[u16]) -> Vec<u8> {
    units.iter().flat_map(|u| u.to_le_bytes()).collect()
}

/// Decodes the instruction at the start of `code`.
fn one(code: &[u16]) -> Insn {
    decode(&units(code), CodeUnit(0)).unwrap()
}

/// Decodes `insn` placed after `at` spacer nops, so that `at()` is `at`.
fn at(at: u32, insn: &[u16]) -> Insn {
    let mut code = vec![0u16; usize::try_from(at).unwrap()];
    code.extend_from_slice(insn);
    decode(&units(&code), CodeUnit(at)).unwrap()
}

#[test]
fn decode_10x_return_void() {
    let i = one(&[0x000e]);
    assert_eq!(i.opcode(), Opcode::ReturnVoid);
    assert_eq!(i.raw_opcode(), 0x0e);
    assert_eq!(i.format(), Format::F10x);
    assert_eq!(i.units(), 1);
    assert_eq!(i.at(), CodeUnit(0));
    assert_eq!(i.next(), Some(CodeUnit(1)));
    assert!(i.regs().is_empty());
    assert_eq!((i.va(), i.vb(), i.vc()), (0, 0, 0));
    assert_eq!(i.literal(), 0);
    assert_eq!(i.target(), 0);
    assert_eq!(i.index(), None);
    assert_eq!(i.proto_index(), None);
    assert_eq!(i.register_range(), None);
    assert_eq!(i.branch_target(), None);
    assert_eq!(i.payload_target(), None);
    assert_eq!(i.dest_register(), None);
    assert!(!i.is_wide_dest());
    assert!(!i.is_payload());
    assert_eq!(i.flags(), Flags::RETURN);
    assert_eq!(i.to_string(), "return-void");
}

#[test]
fn decode_10x_nop_ignores_the_high_byte() {
    assert_eq!(one(&[0x0000]).to_string(), "nop // spacer");
    let i = one(&[0x0400]);
    assert_eq!(i.opcode(), Opcode::Nop);
    assert_eq!(i.units(), 1);
    assert_eq!(i.to_string(), "nop // spacer");
    assert!(i.flags().contains(Flags::CAN_CONTINUE | Flags::ODD));
}

#[test]
fn decode_10x_unused_opcodes() {
    let i = one(&[0x003e]);
    assert_eq!(i.opcode(), Opcode::Unused(0x3e));
    assert_eq!(i.raw_opcode(), 0x3e);
    assert_eq!(i.format(), Format::F10x);
    assert_eq!(i.units(), 1);
    assert_eq!(i.flags(), Flags::ODD);
    assert_eq!(i.to_string(), "unused-3e");
    assert_eq!(one(&[0x12f9]).to_string(), "unused-f9");
    assert_eq!(one(&[0x0073]).opcode(), Opcode::Unused(0x73));
    assert_eq!(one(&[0x007a]).to_string(), "unused-7a");
}

#[test]
fn decode_12x_two_nibble_registers() {
    let i = one(&[0x2101]);
    assert_eq!(i.opcode(), Opcode::Move);
    assert_eq!(i.regs(), &[1, 2]);
    assert_eq!((i.va(), i.vb()), (1, 2));
    assert_eq!(i.dest_register(), Some(1));
    assert_eq!(i.to_string(), "move v1, v2");
    let i = one(&[0xf0b0]);
    assert_eq!(i.to_string(), "add-int/2addr v0, v15");
    let i = one(&[0x1004]);
    assert_eq!(i.to_string(), "move-wide v0, v1");
    assert!(i.is_wide_dest());
    assert_eq!(one(&[0x0121]).to_string(), "array-length v1, v0");
}

#[test]
fn decode_11n_sign_extends_the_nibble() {
    // dexdump prints each code unit as its two bytes in file order, so its `12f0` is the
    // unit 0xf012: opcode 0x12, A = 0, B = 0xf.
    // dexdump: 12f0 |0004: const/4 v0, #int -1 // #ff
    let i = one(&[0xf012]);
    assert_eq!(i.opcode(), Opcode::Const4);
    assert_eq!(i.format(), Format::F11n);
    assert_eq!(i.units(), 1);
    assert_eq!(i.regs(), &[0]);
    assert_eq!(i.literal(), -1);
    assert_eq!(i.dest_register(), Some(0));
    assert!(!i.is_wide_dest());
    assert_eq!(i.to_string(), "const/4 v0, #int -1 // #ff");
    assert_eq!(one(&[0x7012]).literal(), 7);
    // dexdump: 1280 |0000: const/4 v0, #int -8 // #f8
    assert_eq!(one(&[0x8012]).literal(), -8);
    assert_eq!(one(&[0x8012]).to_string(), "const/4 v0, #int -8 // #f8");
    // dexdump: 12d7 |0074: const/4 v7, #int -3 // #fd
    assert_eq!(one(&[0xd712]).to_string(), "const/4 v7, #int -3 // #fd");
    assert_eq!(one(&[0x3112]).to_string(), "const/4 v1, #int 3 // #3");
    // dexdump: 1202 |0004: const/4 v2, #int 0 // #0
    assert_eq!(one(&[0x0212]).to_string(), "const/4 v2, #int 0 // #0");
    let i = one(&[0x0f12]);
    assert_eq!((i.va(), i.literal()), (15, 0));
}

#[test]
fn decode_11x_one_byte_register() {
    let i = one(&[0xff0a]);
    assert_eq!(i.opcode(), Opcode::MoveResult);
    assert_eq!(i.regs(), &[255]);
    assert_eq!(i.dest_register(), Some(255));
    assert_eq!(i.to_string(), "move-result v255");
    let i = one(&[0x0327]);
    assert_eq!(i.to_string(), "throw v3");
    assert_eq!(i.flags(), Flags::CAN_THROW);
    assert_eq!(i.dest_register(), None);
    assert_eq!(one(&[0x0510]).to_string(), "return-wide v5");
    assert_eq!(one(&[0x010d]).dest_register(), Some(1));
}

#[test]
fn decode_10t_goto_both_signs() {
    // dexdump: 2808 |0005: goto 000d // +0008
    let i = at(5, &[0x0828]);
    assert_eq!(i.opcode(), Opcode::Goto);
    assert_eq!(i.target(), 8);
    assert_eq!(i.branch_target(), Some(CodeUnit(0xd)));
    assert_eq!(i.flags(), Flags::BRANCH);
    assert_eq!(i.to_string(), "goto 000d // +0008");
    let i = at(0xb, &[0xfe28]);
    assert_eq!(i.target(), -2);
    assert_eq!(i.branch_target(), Some(CodeUnit(9)));
    assert_eq!(i.to_string(), "goto 0009 // -0002");
    let i = one(&[0x8028]);
    assert_eq!(i.target(), -128);
    assert_eq!(
        i.branch_target(),
        None,
        "a target before the code is not a position"
    );
    assert_eq!(i.to_string(), "goto ffffff80 // -0080");
    assert_eq!(one(&[0x7f28]).target(), 127);
}

#[test]
fn decode_20t_goto16_both_signs() {
    // dexdump: 2900 7dff |0086: goto/16 0003 // -0083
    let i = at(0x86, &[0x0029, 0xff7d]);
    assert_eq!(i.opcode(), Opcode::Goto16);
    assert_eq!(i.units(), 2);
    assert_eq!(i.target(), -0x83);
    assert_eq!(i.branch_target(), Some(CodeUnit(3)));
    assert_eq!(i.to_string(), "goto/16 0003 // -0083");
    // dexdump: 2900 7202 |08b3: goto/16 0b25 // +0272
    let i = at(0x8b3, &[0x0029, 0x0272]);
    assert_eq!(i.branch_target(), Some(CodeUnit(0xb25)));
    assert_eq!(i.to_string(), "goto/16 0b25 // +0272");
    assert_eq!(one(&[0x0029, 0x8000]).target(), -32768);
}

#[test]
fn decode_30t_goto32_both_signs() {
    // dexdump: 2a00 c283 0000 |0008: goto/32 #000083c2
    let i = at(8, &[0x002a, 0x83c2, 0x0000]);
    assert_eq!(i.opcode(), Opcode::Goto32);
    assert_eq!(i.units(), 3);
    assert_eq!(i.target(), 0x83c2);
    assert_eq!(i.branch_target(), Some(CodeUnit(0x83ca)));
    assert_eq!(i.to_string(), "goto/32 #000083c2");
    // dexdump: 2a00 377c ffff |83cc: goto/32 #ffff7c37
    let i = at(0x83cc, &[0x002a, 0x7c37, 0xffff]);
    assert_eq!(i.target(), -0x83c9);
    assert_eq!(i.branch_target(), Some(CodeUnit(3)));
    assert_eq!(i.to_string(), "goto/32 #ffff7c37");
    assert_eq!(one(&[0x002a, 0x0000, 0x8000]).target(), i32::MIN);
}

#[test]
fn decode_22x_byte_and_word_registers() {
    // dexdump: 0200 1800 |0000: move/from16 v0, v24
    let i = one(&[0x0002, 0x0018]);
    assert_eq!(i.opcode(), Opcode::MoveFrom16);
    assert_eq!(i.regs(), &[0, 24]);
    assert_eq!(i.to_string(), "move/from16 v0, v24");
    let i = one(&[0x0105, 0x0100]);
    assert_eq!(i.regs(), &[1, 256]);
    assert!(i.is_wide_dest());
    assert_eq!(i.to_string(), "move-wide/from16 v1, v256");
    assert_eq!(
        one(&[0xff08, 0xffff]).to_string(),
        "move-object/from16 v255, v65535"
    );
}

#[test]
fn decode_21t_if_zero_both_signs() {
    // dexdump: 3802 0400 |0010: if-eqz v2, 0014 // +0004
    let i = at(0x10, &[0x0238, 0x0004]);
    assert_eq!(i.opcode(), Opcode::IfEqz);
    assert_eq!(i.regs(), &[2]);
    assert_eq!(i.target(), 4);
    assert_eq!(i.branch_target(), Some(CodeUnit(0x14)));
    assert!(i.flags().contains(Flags::BRANCH | Flags::CAN_CONTINUE));
    assert_eq!(i.to_string(), "if-eqz v2, 0014 // +0004");
    let i = at(0x20, &[0x0039, 0xfff0]);
    assert_eq!(i.target(), -16);
    assert_eq!(i.branch_target(), Some(CodeUnit(0x10)));
    assert_eq!(i.to_string(), "if-nez v0, 0010 // -0010");
    assert_eq!(
        one(&[0x013d, 0x7fff]).to_string(),
        "if-lez v1, 7fff // +7fff"
    );
}

#[test]
fn decode_21s_sign_extends_sixteen_bits() {
    // dexdump: 1300 0800 |0000: const/16 v0, #int 8 // #8
    let i = one(&[0x0013, 0x0008]);
    assert_eq!(i.opcode(), Opcode::Const16);
    assert_eq!(i.literal(), 8);
    assert_eq!(i.to_string(), "const/16 v0, #int 8 // #8");
    // dexdump: 1600 d6ff |000e: const-wide/16 v0, #int -42 // #ffd6
    let i = one(&[0x0016, 0xffd6]);
    assert_eq!(i.opcode(), Opcode::ConstWide16);
    assert_eq!(i.literal(), -42);
    assert!(i.is_wide_dest());
    assert_eq!(i.to_string(), "const-wide/16 v0, #int -42 // #ffd6");
    assert_eq!(one(&[0x0113, 0x8000]).literal(), -32768);
    assert_eq!(one(&[0x0113, 0x7fff]).literal(), 32767);
}

#[test]
fn decode_21h_shifts_high16_by_16_or_48() {
    // dexdump: 1503 8040 |000b: const/high16 v3, #int 1082130432 // #4080
    let i = one(&[0x0315, 0x4080]);
    assert_eq!(i.opcode(), Opcode::ConstHigh16);
    assert_eq!(i.literal(), 0x4080_0000);
    assert_eq!(i.to_string(), "const/high16 v3, #int 1082130432 // #4080");
    // dexdump: 1500 0080 |0000: const/high16 v0, #int -2147483648 // #8000
    let i = one(&[0x0015, 0x8000]);
    assert_eq!(i.literal(), i64::from(i32::MIN));
    assert_eq!(i.to_string(), "const/high16 v0, #int -2147483648 // #8000");
    // dexdump: 1901 0840 |0007: const-wide/high16 v1, #long 4613937818241073152 // #4008
    let i = one(&[0x0119, 0x4008]);
    assert_eq!(i.opcode(), Opcode::ConstWideHigh16);
    assert_eq!(i.literal(), 0x4008_0000_0000_0000);
    assert!(i.is_wide_dest());
    assert_eq!(
        i.to_string(),
        "const-wide/high16 v1, #long 4613937818241073152 // #4008"
    );
    // dexdump: 1900 f0bf |0000: const-wide/high16 v0, #long -4616189618054758400 // #bff0
    let i = one(&[0x0019, 0xbff0]);
    assert_eq!(i.literal(), -4_616_189_618_054_758_400);
    assert_eq!(
        i.to_string(),
        "const-wide/high16 v0, #long -4616189618054758400 // #bff0"
    );
}

#[test]
fn decode_21c_every_reference_kind() {
    // dexdump: 1a01 0d00 |0002: const-string v1, "hello" // string@000d
    let i = one(&[0x011a, 0x000d]);
    assert_eq!(i.opcode(), Opcode::ConstString);
    assert_eq!(i.regs(), &[1]);
    assert_eq!(i.index(), Some((RefKind::String, 0xd)));
    assert_eq!(i.raw_index(), 0xd);
    assert_eq!(i.to_string(), "const-string v1, string@000d");
    // dexdump: 1c00 6900 |0009: const-class v0, Ljava/lang/String; // type@0069
    let i = one(&[0x001c, 0x0069]);
    assert_eq!(i.index(), Some((RefKind::Type, 0x69)));
    assert_eq!(i.to_string(), "const-class v0, type@0069");
    // dexdump: 1f00 7600 |0004: check-cast v0, [I // type@0076
    let i = one(&[0x001f, 0x0076]);
    assert_eq!(i.dest_register(), Some(0));
    assert_eq!(i.to_string(), "check-cast v0, type@0076");
    let i = one(&[0x0122, 0x0011]);
    assert!(i.flags().contains(Flags::CAN_INITIALIZE | Flags::CAN_THROW));
    assert_eq!(i.to_string(), "new-instance v1, type@0011");
    // dexdump: 6000 1400 |0000: sget v0, Lfixtures/Fields;.si:I // field@0014
    let i = one(&[0x0060, 0x0014]);
    assert_eq!(i.index(), Some((RefKind::Field, 0x14)));
    assert_eq!(i.to_string(), "sget v0, field@0014");
    assert_eq!(
        one(&[0x0268, 0x0001]).to_string(),
        "sput-wide v2, field@0001"
    );
    let i = one(&[0x00fe, 0x0003]);
    assert_eq!(i.index(), Some((RefKind::MethodHandle, 3)));
    assert_eq!(i.to_string(), "const-method-handle v0, method_handle@0003");
    let i = one(&[0x01ff, 0x0002]);
    assert_eq!(i.index(), Some((RefKind::Proto, 2)));
    assert_eq!(i.to_string(), "const-method-type v1, proto@0002");
}

#[test]
fn decode_23x_three_byte_registers() {
    // dexdump: 3100 0103 |0000: cmp-long v0, v1, v3
    let i = one(&[0x0031, 0x0301]);
    assert_eq!(i.opcode(), Opcode::CmpLong);
    assert_eq!(i.regs(), &[0, 1, 3]);
    assert_eq!((i.va(), i.vb(), i.vc()), (0, 1, 3));
    assert_eq!(i.to_string(), "cmp-long v0, v1, v3");
    let i = one(&[0xff90, 0xfeff]);
    assert_eq!(i.regs(), &[255, 255, 254]);
    assert_eq!(i.to_string(), "add-int v255, v255, v254");
    let i = one(&[0x0245, 0x0501]);
    assert_eq!(i.to_string(), "aget-wide v2, v1, v5");
    assert!(i.is_wide_dest());
    assert!(i.flags().contains(Flags::CAN_THROW));
    assert_eq!(one(&[0x034d, 0x0201]).dest_register(), None);
}

#[test]
fn decode_22b_sign_extends_the_byte_literal() {
    // dexdump: d800 0264 |0000: add-int/lit8 v0, v2, #int 100 // #64
    let i = one(&[0x00d8, 0x6402]);
    assert_eq!(i.opcode(), Opcode::AddIntLit8);
    assert_eq!(i.regs(), &[0, 2]);
    assert_eq!(i.literal(), 100);
    assert_eq!(i.to_string(), "add-int/lit8 v0, v2, #int 100 // #64");
    let i = one(&[0x01db, 0xff01]);
    assert_eq!(i.literal(), -1);
    assert!(i.flags().contains(Flags::CAN_THROW));
    assert_eq!(i.to_string(), "div-int/lit8 v1, v1, #int -1 // #ff");
    let i = one(&[0x00e0, 0x8001]);
    assert_eq!(i.literal(), -128);
    assert_eq!(i.to_string(), "shl-int/lit8 v0, v1, #int -128 // #80");
    assert_eq!(one(&[0x00d9, 0x7f00]).literal(), 127);
}

#[test]
fn decode_22t_if_both_signs() {
    // dexdump: 3221 0700 |0008: if-eq v1, v2, 000f // +0007
    let i = at(8, &[0x2132, 0x0007]);
    assert_eq!(i.opcode(), Opcode::IfEq);
    assert_eq!(i.regs(), &[1, 2]);
    assert_eq!(i.target(), 7);
    assert_eq!(i.branch_target(), Some(CodeUnit(0xf)));
    assert_eq!(i.to_string(), "if-eq v1, v2, 000f // +0007");
    let i = at(0x30, &[0x1033, 0xfff9]);
    assert_eq!(i.target(), -7);
    assert_eq!(i.branch_target(), Some(CodeUnit(0x29)));
    assert_eq!(i.to_string(), "if-ne v0, v1, 0029 // -0007");
    assert_eq!(
        one(&[0xf037, 0x8000]).to_string(),
        "if-le v0, v15, ffff8000 // -8000"
    );
}

#[test]
fn decode_22s_sign_extends_the_word_literal() {
    // dexdump: d100 2c01 |000e: rsub-int v0, v0, #int 300 // #012c
    let i = one(&[0x00d1, 0x012c]);
    assert_eq!(i.opcode(), Opcode::RsubInt);
    assert_eq!(i.regs(), &[0, 0]);
    assert_eq!(i.literal(), 300);
    assert_eq!(i.to_string(), "rsub-int v0, v0, #int 300 // #012c");
    // dexdump: d010 2c01 |0000: add-int/lit16 v0, v1, #int 300 // #012c
    assert_eq!(
        one(&[0x10d0, 0x012c]).to_string(),
        "add-int/lit16 v0, v1, #int 300 // #012c"
    );
    let i = one(&[0x21d3, 0x8000]);
    assert_eq!(i.regs(), &[1, 2]);
    assert_eq!(i.literal(), -32768);
    assert!(i.flags().contains(Flags::CAN_THROW));
    assert_eq!(i.to_string(), "div-int/lit16 v1, v2, #int -32768 // #8000");
    assert_eq!(
        one(&[0x00d5, 0xffff]).to_string(),
        "and-int/lit16 v0, v0, #int -1 // #ffff"
    );
}

#[test]
fn decode_22c_field_and_type_references() {
    // dexdump: 5221 0300 |0003: iget v1, v2, Lfixtures/Exceptions;.counter:I // field@0003
    let i = one(&[0x2152, 0x0003]);
    assert_eq!(i.opcode(), Opcode::Iget);
    assert_eq!(i.regs(), &[1, 2]);
    assert_eq!(i.index(), Some((RefKind::Field, 3)));
    assert_eq!(i.dest_register(), Some(1));
    assert_eq!(i.to_string(), "iget v1, v2, field@0003");
    // dexdump: 2040 5e00 |0000: instance-of v0, v4, Ljava/lang/Integer; // type@005e
    let i = one(&[0x4020, 0x005e]);
    assert_eq!(i.index(), Some((RefKind::Type, 0x5e)));
    assert_eq!(i.to_string(), "instance-of v0, v4, type@005e");
    // dexdump: 2300 8f00 |0002: new-array v0, v0, [I // type@008f
    assert_eq!(
        one(&[0x0023, 0x008f]).to_string(),
        "new-array v0, v0, type@008f"
    );
    let i = one(&[0xf25b, 0xffff]);
    assert_eq!(i.regs(), &[2, 15]);
    assert_eq!(i.dest_register(), None);
    assert_eq!(i.to_string(), "iput-object v2, v15, field@ffff");
}

#[test]
fn decode_32x_two_word_registers() {
    // dexdump: 0300 0001 0f00 |02fe: move/16 v256, v15
    let i = one(&[0x0003, 0x0100, 0x000f]);
    assert_eq!(i.opcode(), Opcode::Move16);
    assert_eq!(i.units(), 3);
    assert_eq!(i.regs(), &[256, 15]);
    assert_eq!(i.to_string(), "move/16 v256, v15");
    // dexdump: 0600 9601 0d00 |006a: move-wide/16 v406, v13
    let i = one(&[0x0006, 0x0196, 0x000d]);
    assert_eq!(i.regs(), &[406, 13]);
    assert!(i.is_wide_dest());
    assert_eq!(i.to_string(), "move-wide/16 v406, v13");
    assert_eq!(
        one(&[0x0009, 0xffff, 0x0000]).to_string(),
        "move-object/16 v65535, v0"
    );
}

#[test]
fn decode_31i_const_and_wide32() {
    // dexdump: 1400 ffff 0000 |0000: const v0, #float 9.18341e-41 // #0000ffff
    let i = one(&[0x0014, 0xffff, 0x0000]);
    assert_eq!(i.opcode(), Opcode::Const);
    assert_eq!(i.units(), 3);
    assert_eq!(i.literal(), 0xffff);
    assert_eq!(i.to_string(), "const v0, #float 9.18341e-41 // #0000ffff");
    // dexdump: 1400 eb32 a4f8 |0000: const v0, #float -2.66428e+34 // #f8a432eb
    let i = one(&[0x0014, 0x32eb, 0xf8a4]);
    assert_eq!(i.literal(), i64::from(0xf8a4_32eb_u32 as i32));
    assert_eq!(i.to_string(), "const v0, #float -2.66428e+34 // #f8a432eb");
    // dexdump: 1702 6079 feff |0004: const-wide/32 v2, #float -nan // #fffe7960
    let i = one(&[0x0217, 0x7960, 0xfffe]);
    assert_eq!(i.opcode(), Opcode::ConstWide32);
    assert_eq!(i.literal(), -100_000, "sign-extended to 64 bits");
    assert!(i.is_wide_dest());
    assert_eq!(i.to_string(), "const-wide/32 v2, #float -nan // #fffe7960");
    // dexdump: 1702 a086 0100 |000e: const-wide/32 v2, #float 1.4013e-40 // #000186a0
    assert_eq!(
        one(&[0x0217, 0x86a0, 0x0001]).to_string(),
        "const-wide/32 v2, #float 1.4013e-40 // #000186a0"
    );
    assert_eq!(
        one(&[0x0014, 0x0000, 0x8000]).literal(),
        i64::from(i32::MIN)
    );
}

#[test]
fn decode_31t_payload_offsets_both_signs() {
    // dexdump: 2b00 1000 0000 |0000: packed-switch v0, 00000010 // +00000010
    let i = one(&[0x002b, 0x0010, 0x0000]);
    assert_eq!(i.opcode(), Opcode::PackedSwitch);
    assert_eq!(i.regs(), &[0]);
    assert_eq!(i.target(), 0x10);
    assert_eq!(i.payload_target(), Some(CodeUnit(0x10)));
    assert_eq!(i.branch_target(), None, "a switch is not a branch");
    assert!(i.flags().contains(Flags::SWITCH | Flags::CAN_CONTINUE));
    assert_eq!(i.to_string(), "packed-switch v0, 00000010 // +00000010");
    // dexdump: 2c00 5100 0000 |000d: sparse-switch v0, 0000005e // +00000051
    let i = at(0xd, &[0x002c, 0x0051, 0x0000]);
    assert_eq!(i.payload_target(), Some(CodeUnit(0x5e)));
    assert_eq!(i.to_string(), "sparse-switch v0, 0000005e // +00000051");
    // dexdump: 2600 2200 0000 |0004: fill-array-data v0, 00000026 // +00000022
    let i = at(4, &[0x0026, 0x0022, 0x0000]);
    assert_eq!(i.opcode(), Opcode::FillArrayData);
    assert_eq!(i.payload_target(), Some(CodeUnit(0x26)));
    assert!(i.flags().contains(Flags::CAN_THROW));
    assert_eq!(i.to_string(), "fill-array-data v0, 00000026 // +00000022");
    let i = at(8, &[0x012b, 0xfffc, 0xffff]);
    assert_eq!(i.target(), -4);
    assert_eq!(i.payload_target(), Some(CodeUnit(4)));
    assert_eq!(i.to_string(), "packed-switch v1, 00000004 // +fffffffc");
    assert_eq!(one(&[0x002b, 0xfff0, 0xffff]).payload_target(), None);
}

#[test]
fn decode_31c_jumbo_string_index() {
    let i = one(&[0x011b, 0x5678, 0x0001]);
    assert_eq!(i.opcode(), Opcode::ConstStringJumbo);
    assert_eq!(i.units(), 3);
    assert_eq!(i.regs(), &[1]);
    assert_eq!(i.index(), Some((RefKind::String, 0x15678)));
    assert_eq!(i.to_string(), "const-string/jumbo v1, string@00015678");
    assert_eq!(
        one(&[0x001b, 0xffff, 0xffff]).index(),
        Some((RefKind::String, u32::MAX))
    );
}

#[test]
fn decode_35c_with_zero_to_five_registers() {
    // Registers C..G are 1..5: F|E|D|C = 0x4321, G in the high nibble of unit 0.
    let expected: [&[u16]; 6] = [
        &[],
        &[1],
        &[1, 2],
        &[1, 2, 3],
        &[1, 2, 3, 4],
        &[1, 2, 3, 4, 5],
    ];
    for (count, regs) in expected.iter().enumerate() {
        let a = u16::try_from(count).unwrap();
        let i = one(&[(a << 12) | 0x0500 | 0x71, 0x0001, 0x4321]);
        assert_eq!(i.opcode(), Opcode::InvokeStatic);
        assert_eq!(i.units(), 3);
        assert_eq!(i.regs(), *regs, "count {count}");
        assert_eq!(i.arg_regs().collect::<Vec<_>>(), *regs);
        assert_eq!(i.register_range(), None);
        assert_eq!(i.index(), Some((RefKind::Method, 1)));
        assert!(
            i.flags()
                .contains(Flags::INVOKE | Flags::SETS_RESULT | Flags::CAN_INITIALIZE)
        );
        assert_eq!(i.dest_register(), None);
    }
    assert_eq!(
        one(&[0x0071, 0x0001, 0x4321]).to_string(),
        "invoke-static {}, method@0001"
    );
    assert_eq!(
        one(&[0x2071, 0x0001, 0x4321]).to_string(),
        "invoke-static {v1, v2}, method@0001"
    );
    // dexdump: fc55 0100 2143 |0000: invoke-custom {v1, v2, v3, v4, v5}, call_site@0001
    let i = one(&[0x55fc, 0x0001, 0x4321]);
    assert_eq!(i.index(), Some((RefKind::CallSite, 1)));
    assert_eq!(
        i.to_string(),
        "invoke-custom {v1, v2, v3, v4, v5}, call_site@0001"
    );
    // dexdump: fc50 0000 2143 |0004: invoke-custom {v1, v2, v3, v4, v0}, call_site@0000
    // The fifth register lives in the high nibble of the first unit, not after vF.
    let i = one(&[0x50fc, 0x0000, 0x4321]);
    assert_eq!(i.regs(), &[1, 2, 3, 4, 0]);
    assert_eq!(
        i.to_string(),
        "invoke-custom {v1, v2, v3, v4, v0}, call_site@0000"
    );
    // dexdump: 2430 8f00 2103 |0000: filled-new-array {v1, v2, v3}, [I // type@008f
    let i = one(&[0x3024, 0x008f, 0x0321]);
    assert_eq!(i.opcode(), Opcode::FilledNewArray);
    assert_eq!(i.index(), Some((RefKind::Type, 0x8f)));
    assert!(i.flags().contains(Flags::SETS_RESULT));
    assert_eq!(i.to_string(), "filled-new-array {v1, v2, v3}, type@008f");
    // dexdump: 6e20 0200 1000 |0004: invoke-virtual {v0, v1}, ... // method@0002
    assert_eq!(
        one(&[0x206e, 0x0002, 0x0010]).to_string(),
        "invoke-virtual {v0, v1}, method@0002"
    );
    for count in 6..=15u16 {
        assert_eq!(
            decode(&units(&[(count << 12) | 0x6e, 0x0002, 0x0010]), CodeUnit(0)),
            Err(Error::RegisterCount {
                at: CodeUnit(0),
                count: u8::try_from(count).unwrap()
            })
        );
    }
}

#[test]
fn decode_3rc_register_ranges() {
    // dexdump: 740b c700 0000 |000b: invoke-virtual/range {v0, v1, ..., v10}, ... // method@00c7
    let i = one(&[0x0b74, 0x00c7, 0x0000]);
    assert_eq!(i.opcode(), Opcode::InvokeVirtualRange);
    assert_eq!(i.units(), 3);
    assert_eq!(i.register_range(), Some((0, 11)));
    assert!(i.regs().is_empty(), "range registers are not inline");
    assert_eq!(
        i.arg_regs().collect::<Vec<_>>(),
        (0..=10).collect::<Vec<_>>()
    );
    assert_eq!(i.index(), Some((RefKind::Method, 0xc7)));
    assert_eq!(
        i.to_string(),
        "invoke-virtual/range {v0, v1, v2, v3, v4, v5, v6, v7, v8, v9, v10}, method@00c7"
    );
    // dexdump: 7401 5503 3f00 |02ad: invoke-virtual/range {v63}, ... // method@0355
    let i = one(&[0x0174, 0x0355, 0x003f]);
    assert_eq!(i.register_range(), Some((63, 1)));
    assert_eq!(i.to_string(), "invoke-virtual/range {v63}, method@0355");
    // dexdump: 2506 9700 0100 |001e: filled-new-array/range {v1, v2, v3, v4, v5, v6}, ... // type@0097
    let i = one(&[0x0625, 0x0097, 0x0001]);
    assert_eq!(i.opcode(), Opcode::FilledNewArrayRange);
    assert_eq!(i.register_range(), Some((1, 6)));
    assert_eq!(
        i.to_string(),
        "filled-new-array/range {v1, v2, v3, v4, v5, v6}, type@0097"
    );
    let i = one(&[0x0077, 0x0001, 0x0000]);
    assert_eq!(i.register_range(), Some((0, 0)));
    assert_eq!(i.arg_regs().count(), 0);
    assert_eq!(i.to_string(), "invoke-static/range {}, method@0001");
    let i = one(&[0x0174, 0x0001, 0xffff]);
    assert_eq!(i.register_range(), Some((0xffff, 1)));
    assert_eq!(i.arg_regs().collect::<Vec<_>>(), [0xffff]);
    let i = one(&[0xff78, 0x0001, 0xff01]);
    assert_eq!(i.register_range(), Some((0xff01, 255)));
    assert_eq!(i.arg_regs().last(), Some(0xffff));
    assert_eq!(
        decode(&units(&[0x0274, 0x0001, 0xffff]), CodeUnit(0)),
        Err(Error::RegisterRange {
            at: CodeUnit(0),
            first: 0xffff,
            count: 2
        })
    );
    assert_eq!(
        decode(&units(&[0xfffd, 0x0001, 0xff02]), CodeUnit(0)),
        Err(Error::RegisterRange {
            at: CodeUnit(0),
            first: 0xff02,
            count: 255
        })
    );
}

#[test]
fn decode_45cc_invoke_polymorphic() {
    let i = one(&[0x20fa, 0x0003, 0x0010, 0x0001]);
    assert_eq!(i.opcode(), Opcode::InvokePolymorphic);
    assert_eq!(i.format(), Format::F45cc);
    assert_eq!(i.units(), 4);
    assert_eq!(i.regs(), &[0, 1]);
    assert_eq!(i.index(), Some((RefKind::Method, 3)));
    assert_eq!(i.proto_index(), Some(1));
    assert!(
        i.flags()
            .contains(Flags::INVOKE | Flags::CAN_THROW | Flags::SETS_RESULT)
    );
    assert_eq!(
        i.to_string(),
        "invoke-polymorphic {v0, v1}, method@0003, proto@0001"
    );
    let i = one(&[0x5afa, 0xffff, 0x4321, 0xffff]);
    assert_eq!(i.regs(), &[1, 2, 3, 4, 10]);
    assert_eq!(i.proto_index(), Some(0xffff));
    assert_eq!(
        i.to_string(),
        "invoke-polymorphic {v1, v2, v3, v4, v10}, method@ffff, proto@ffff"
    );
    assert_eq!(
        decode(&units(&[0x60fa, 0x0003, 0x0010, 0x0001]), CodeUnit(0)),
        Err(Error::RegisterCount {
            at: CodeUnit(0),
            count: 6
        })
    );
}

#[test]
fn decode_4rcc_invoke_polymorphic_range() {
    let i = one(&[0x03fb, 0x0003, 0x0004, 0x0001]);
    assert_eq!(i.opcode(), Opcode::InvokePolymorphicRange);
    assert_eq!(i.format(), Format::F4rcc);
    assert_eq!(i.units(), 4);
    assert_eq!(i.register_range(), Some((4, 3)));
    assert_eq!(i.arg_regs().collect::<Vec<_>>(), [4, 5, 6]);
    assert_eq!(i.index(), Some((RefKind::Method, 3)));
    assert_eq!(i.proto_index(), Some(1));
    assert_eq!(
        i.to_string(),
        "invoke-polymorphic/range {v4, v5, v6}, method@0003, proto@0001"
    );
    assert_eq!(
        decode(&units(&[0x02fb, 0x0003, 0xffff, 0x0001]), CodeUnit(0)),
        Err(Error::RegisterRange {
            at: CodeUnit(0),
            first: 0xffff,
            count: 2
        })
    );
}

#[test]
fn decode_51l_sixty_four_bit_literal() {
    // dexdump: 1800 efbe adde 0000 0000 |0000: const-wide v0, #double 1.84579e-314 // #00000000deadbeef
    let i = one(&[0x0018, 0xbeef, 0xdead, 0x0000, 0x0000]);
    assert_eq!(i.opcode(), Opcode::ConstWide);
    assert_eq!(i.format(), Format::F51l);
    assert_eq!(i.units(), 5);
    assert_eq!(i.literal(), 0xdead_beef);
    assert!(i.is_wide_dest());
    assert_eq!(
        i.to_string(),
        "const-wide v0, #double 1.84579e-314 // #00000000deadbeef"
    );
    // dexdump: 1800 182d 4454 fb21 0940 |0000: const-wide v0, #double 3.14159 // #400921fb54442d18
    let i = one(&[0x0018, 0x2d18, 0x5444, 0x21fb, 0x4009]);
    assert_eq!(i.literal(), 0x4009_21fb_5444_2d18);
    assert_eq!(
        i.to_string(),
        "const-wide v0, #double 3.14159 // #400921fb54442d18"
    );
    // dexdump: 1806 efcd ab89 6745 2301 |0013: const-wide v6, #double 3.5127e-303 // #0123456789abcdef
    let i = one(&[0x0618, 0xcdef, 0x89ab, 0x4567, 0x0123]);
    assert_eq!(i.regs(), &[6]);
    assert_eq!(
        i.to_string(),
        "const-wide v6, #double 3.5127e-303 // #0123456789abcdef"
    );
    let i = one(&[0x0018, 0xffff, 0xffff, 0xffff, 0xffff]);
    assert_eq!(i.literal(), -1);
    assert_eq!(
        i.to_string(),
        "const-wide v0, #double -nan // #ffffffffffffffff"
    );
    assert_eq!(one(&[0x0018, 0, 0, 0, 0x8000]).literal(), i64::MIN);
}

/// One opcode per fixed-size format, with the extra code units its full encoding needs.
fn one_instruction_per_format() -> Vec<(Format, Vec<u16>)> {
    vec![
        (Format::F10x, vec![0x000e]),
        (Format::F12x, vec![0x2101]),
        (Format::F11n, vec![0x7012]),
        (Format::F11x, vec![0x000a]),
        (Format::F10t, vec![0x0128]),
        (Format::F20t, vec![0x0029, 0x0001]),
        (Format::F22x, vec![0x0002, 0x0001]),
        (Format::F21t, vec![0x0038, 0x0001]),
        (Format::F21s, vec![0x0013, 0x0001]),
        (Format::F21h, vec![0x0015, 0x0001]),
        (Format::F21c, vec![0x001a, 0x0001]),
        (Format::F23x, vec![0x0090, 0x0201]),
        (Format::F22b, vec![0x00d8, 0x0201]),
        (Format::F22t, vec![0x1032, 0x0001]),
        (Format::F22s, vec![0x10d0, 0x0001]),
        (Format::F22c, vec![0x1052, 0x0001]),
        (Format::F30t, vec![0x002a, 0x0001, 0x0000]),
        (Format::F32x, vec![0x0003, 0x0001, 0x0002]),
        (Format::F31i, vec![0x0014, 0x0001, 0x0000]),
        (Format::F31t, vec![0x002b, 0x0004, 0x0000]),
        (Format::F31c, vec![0x001b, 0x0001, 0x0000]),
        (Format::F35c, vec![0x206e, 0x0001, 0x0010]),
        (Format::F3rc, vec![0x0274, 0x0001, 0x0000]),
        (Format::F45cc, vec![0x20fa, 0x0001, 0x0010, 0x0002]),
        (Format::F4rcc, vec![0x02fb, 0x0001, 0x0000, 0x0002]),
        (Format::F51l, vec![0x0018, 0x0001, 0x0002, 0x0003, 0x0004]),
    ]
}

#[test]
fn truncated_instruction_in_every_format() {
    let mut covered = Vec::new();
    for (format, code) in one_instruction_per_format() {
        let need = u32::from(format.units().unwrap());
        assert_eq!(code.len(), usize::try_from(need).unwrap(), "{format}");
        let full = decode(&units(&code), CodeUnit(0)).unwrap();
        assert_eq!(full.format(), format);
        assert_eq!(full.units(), need);
        for keep in 1..code.len() {
            let have = u32::try_from(keep).unwrap();
            assert_eq!(
                decode(&units(&code[..keep]), CodeUnit(0)),
                Err(Error::Truncated {
                    at: CodeUnit(0),
                    need,
                    have
                }),
                "{format} cut to {keep} units"
            );
            // A trailing odd byte does not help.
            let mut bytes = units(&code[..keep]);
            bytes.push(0xff);
            assert_eq!(
                decode(&bytes, CodeUnit(0)),
                Err(Error::Truncated {
                    at: CodeUnit(0),
                    need,
                    have
                }),
                "{format} cut to {keep} units and a byte"
            );
        }
        // Truncation is detected at a non-zero position too.
        let mut shifted = vec![0x0000u16; 3];
        shifted.extend_from_slice(&code[..code.len() - 1]);
        if need > 1 {
            assert_eq!(
                decode(&units(&shifted), CodeUnit(3)),
                Err(Error::Truncated {
                    at: CodeUnit(3),
                    need,
                    have: need - 1
                }),
                "{format} at 3"
            );
        }
        covered.push(format);
    }
    for format in Format::ALL {
        if !format.is_suggested_only() && format != Format::Payload {
            assert!(covered.contains(&format), "{format} has no truncation test");
        }
    }
}

#[test]
fn positions_outside_the_code_are_errors() {
    assert_eq!(
        decode(&[], CodeUnit(0)),
        Err(Error::OffsetOutOfBounds {
            at: CodeUnit(0),
            len: 0
        })
    );
    assert_eq!(
        decode(&[0x0e], CodeUnit(0)),
        Err(Error::OffsetOutOfBounds {
            at: CodeUnit(0),
            len: 0
        })
    );
    let code = units(&[0x000e, 0x000e]);
    assert_eq!(
        decode(&code, CodeUnit(2)),
        Err(Error::OffsetOutOfBounds {
            at: CodeUnit(2),
            len: 2
        })
    );
    assert_eq!(
        decode(&code, CodeUnit(u32::MAX)),
        Err(Error::OffsetOutOfBounds {
            at: CodeUnit(u32::MAX),
            len: 2
        })
    );
    let mut odd = code.clone();
    odd.push(0x12);
    assert_eq!(
        decode(&odd, CodeUnit(1)).map(dexrs_insn::Insn::opcode),
        Ok(Opcode::ReturnVoid)
    );
    assert_eq!(
        decode(&odd, CodeUnit(2)),
        Err(Error::OffsetOutOfBounds {
            at: CodeUnit(2),
            len: 2
        })
    );
}

#[test]
fn decode_at_every_position_of_a_sequence() {
    // const/4 v0, #1 ; move/from16 v1, v300 ; const-wide v2, 1 ; return-void
    let code = units(&[0x1012, 0x0102, 0x012c, 0x0218, 1, 0, 0, 0, 0x000e]);
    let positions = [
        (0, Opcode::Const4, 1),
        (1, Opcode::MoveFrom16, 2),
        (3, Opcode::ConstWide, 5),
        (8, Opcode::ReturnVoid, 1),
    ];
    for (pos, opcode, size) in positions {
        let i = decode(&code, CodeUnit(pos)).unwrap();
        assert_eq!(i.at(), CodeUnit(pos));
        assert_eq!(i.opcode(), opcode);
        assert_eq!(i.units(), size);
        assert_eq!(i.next(), Some(CodeUnit(pos + size)));
    }
    assert_eq!(decode(&code, CodeUnit(3)).unwrap().literal(), 1);
    // Decoding in the middle of an instruction is still well defined: it reads whatever
    // is there as an opcode.
    assert_eq!(decode(&code, CodeUnit(4)).unwrap().opcode(), Opcode::Move);
}

#[test]
fn every_opcode_byte_decodes() {
    for byte in 0..=u8::MAX {
        let opcode = Opcode::from_byte(byte);
        // Zero operands everywhere: an empty register list, register v0, index 0.
        let mut code = vec![byte, 0x00];
        code.extend_from_slice(&[0u8; 8]);
        let i = decode(&code, CodeUnit(0)).unwrap_or_else(|e| panic!("{byte:#04x}: {e}"));
        assert_eq!(i.opcode(), opcode);
        assert_eq!(i.raw_opcode(), byte);
        assert_eq!(i.format(), opcode.format());
        assert_eq!(i.units(), u32::from(opcode.format().units().unwrap()));
        assert_eq!(i.flags(), opcode.flags());
        assert_eq!(i.name(), opcode.name());
        let text = i.to_string();
        let expected_head = if opcode == Opcode::Nop {
            "nop // spacer"
        } else {
            opcode.name()
        };
        assert!(text.starts_with(expected_head), "{byte:#04x}: {text}");
        assert_eq!(
            i.index().map(|(kind, _)| kind),
            (opcode.ref_kind() != RefKind::None).then_some(opcode.ref_kind())
        );
        assert_eq!(
            i.dest_register().is_some(),
            opcode.flags().contains(Flags::SETS_REGISTER)
        );
        if opcode.flags().contains(Flags::BRANCH) {
            assert_eq!(i.branch_target(), Some(CodeUnit(0)));
        } else {
            assert_eq!(i.branch_target(), None);
        }
        assert_eq!(
            i.payload_target().is_some(),
            opcode.format() == Format::F31t
        );
    }
}

#[test]
fn insn_values_compare_and_hash_by_content() {
    use std::collections::HashSet;
    let a = one(&[0x2101]);
    let b = decode(&units(&[0x2101]), CodeUnit(0)).unwrap();
    let c = at(1, &[0x2101]);
    assert_eq!(a, b);
    assert_ne!(a, c);
    let set: HashSet<Insn> = [a, b, c].into_iter().collect();
    assert_eq!(set.len(), 2);
    assert!(format!("{a:?}").contains("Move"));
}
