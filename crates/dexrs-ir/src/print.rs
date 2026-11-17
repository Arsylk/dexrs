//! The canonical text of a method's IR (`docs/IR.md` §5).
//!
//! ```text
//! method Lcom/x/Y;->foo(I)I  regs=4 ins=2 outs=1 units=18
//! B0 @0000:
//!   v0 = param 0            ; this : Lcom/x/Y;
//!   v1 = param 1            ; I
//!   v2 = const i32 10       @0000  ; int32
//!   v3 = binary add.int v1, v2   @0002  ; int32
//!   if ge v3, v1 -> B2 else B1   @0004
//! B1 @0006  preds: B0(iffalse):
//!   ...
//! B3 @0010  preds: B1(catch Ljava/lang/Exception;) B2(catch Ljava/lang/Exception;):
//!   v9 = phi [B1: v4, B2: v6]   @0010  ; ref
//!   v10 = exception          @0010  ; Ljava/lang/Exception;
//!   ...
//! ```
//!
//! The listing is deterministic and complete:
//!
//! - The header names the method and gives `meta`'s registers, ins, outs and code units
//!   (decimal), then `entry=Bn` when the entry is not `B0`.
//! - Blocks follow in id order, each headed by its id, its start and, if it has any, its
//!   predecessors in `preds` order with the kind of each edge: `fallthrough`, `jump`,
//!   `iftrue`, `iffalse`, `case <key>`, `default`, `catch <descriptor>` or
//!   `catch <any>`.
//! - The entry block lists the parameters first (`; this : ...` for the receiver of an
//!   instance method), then each block lists its instructions, its terminator and one
//!   `catch <type> -> Bn` line per handler in priority order.
//! - An instruction line is `vN = ` (when it defines a value) and the operation, then
//!   `@` and its code unit, then `; ` and the value's type hint. The operation text is
//!   padded to 19 columns after `vN = `, or to 24 when the line defines nothing, with at
//!   least 3 spaces. A terminator carries `@` and its position when it has one.
//! - Hints print as `unknown`, `int32`, `wide`, `ref`, `null`, `prim <descriptor>` or the
//!   descriptor of an `Exact` type.
//! - After the blocks come the array payloads, the try ranges, the line table and the
//!   local variables of `meta`, one line each, each local headed by its id (`l0`, `l1`,
//!   ...); then one `bind` line per local binding, `bind l<k> <name> v<n> @<at>`, and,
//!   when a write ended local ranges early, `locals ended early: <count>`.
//!
//! An id the symbol table does not hold prints as `<type#5>`, `<method#3>` and so on, and
//! an id the method does not hold prints as itself, so any method prints, verified or not.
//! Strings print quoted with Java escapes; control, line-separator and bidirectional
//! characters print as `\uXXXX` in names and descriptors too, so every listing line is one
//! line of plain text. A [`Text`](crate::ConstValue::Text) constant prints as
//! `const text "..."` with the escapes of `dexrs_ast::JString` (lone surrogates as
//! `\uXXXX`), and an [`Extern`](crate::InvokeTarget::Extern) call names its entry as
//! `extern Lclass;->name(descriptor)`, so a cleaned IR prints as completely as a lifted one.

use core::fmt::Write as _;

use dexrs_model::{FieldId, MethodId, ProtoId, StringId, TypeId};

use crate::block::{Block, EdgeKind, Terminator};
use crate::ids::{BlockId, LocalRangeId, ValueId};
use crate::meta::VarName;
use crate::method::MethodIr;
use crate::names::SymbolNames;
use crate::op::{ConstValue, FieldTarget, Inst, InvokeKind, InvokeTarget, Op};
use crate::value::TypeHint;

/// Renders `ir` in the canonical text of `docs/IR.md` §5, naming symbols through `names`
/// (a [`dexrs_model::Symbols`] or any other [`SymbolNames`]).
#[must_use]
pub fn print<S: SymbolNames + ?Sized>(ir: &MethodIr, names: &S) -> String {
    let mut out = String::new();
    print_to(ir, names, &mut out);
    out
}

/// Appends the text [`print()`] renders to `out`.
///
/// Every part of a line is written straight into `out`, so printing allocates nothing
/// beyond `out`'s own growth: a caller that prints many methods into one buffer, or
/// clears and reuses one, allocates only while the buffer grows.
pub fn print_to<S: SymbolNames + ?Sized>(ir: &MethodIr, names: &S, out: &mut String) {
    Printer { ir, names }.method(out);
}

struct Printer<'a, S: ?Sized> {
    ir: &'a MethodIr,
    names: &'a S,
}

/// Whether `c` is written as an escape wherever a name, descriptor or string is printed:
/// the control characters (C0, `DEL` and C1), which drive a terminal and include the line
/// ends, the format characters of Unicode category Cf (bidirectional embeddings,
/// overrides, isolates and marks, which reorder a line on screen, and the zero-width
/// characters and byte order mark, which hide text), and the line and paragraph
/// separators U+2028 and U+2029.
///
/// This is the set the CLI's `needs_escape` escapes (`crates/dexrs/src/commands/render.rs`),
/// so the IR listing and the dumps are safe in the same way.
fn needs_escape(c: char) -> bool {
    c.is_control() || is_format_or_separator(c)
}

/// Unicode general category Cf (as of Unicode 16.0), and the categories Zl and Zp, which
/// hold U+2028 and U+2029 only.
fn is_format_or_separator(c: char) -> bool {
    matches!(
        u32::from(c),
        0x00AD
            | 0x0600..=0x0605
            | 0x061C
            | 0x06DD
            | 0x070F
            | 0x0890..=0x0891
            | 0x08E2
            | 0x180E
            | 0x200B..=0x200F
            | 0x2028..=0x202E
            | 0x2060..=0x2064
            | 0x2066..=0x206F
            | 0xFEFF
            | 0xFFF9..=0xFFFB
            | 0x110BD
            | 0x110CD
            | 0x13430..=0x1343F
            | 0x1BCA0..=0x1BCA3
            | 0x1D173..=0x1D17A
            | 0xE0001
            | 0xE0020..=0xE007F
    )
}

/// Appends `c` as `\uXXXX`, one escape per UTF-16 code unit as Java writes it.
fn push_escape(out: &mut String, c: char) {
    let mut units = [0u16; 2];
    for unit in c.encode_utf16(&mut units) {
        let _ = write!(out, "\\u{unit:04x}");
    }
}

/// Appends `s`, with the characters [`needs_escape`] names as `\uXXXX`.
fn push_safe(out: &mut String, s: &str) {
    for c in s.chars() {
        if needs_escape(c) {
            push_escape(out, c);
        } else {
            out.push(c);
        }
    }
}

/// Appends `s` as a quoted string literal with Java escapes.
fn push_quoted(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if needs_escape(c) => push_escape(out, c),
            c => out.push(c),
        }
    }
    out.push('"');
}

/// Appends the UTF-16 string `units` as a quoted Java string literal, with the escapes
/// `dexrs_ast::JString` prints: `\b \t \n \f \r \" \\` by name, a surrogate pair as
/// its character when that is printable, and every other unit that is not printable as
/// Java writes it (a lone surrogate, a control or invisible character, a private-use or
/// noncharacter code point) as `\uXXXX`. A character [`needs_escape`] names is escaped too,
/// so the line stays one line of plain text.
fn push_text(out: &mut String, units: &[u16]) {
    out.push('"');
    let mut i = 0;
    while let Some(&u) = units.get(i) {
        if (0xD800..0xDC00).contains(&u) {
            if let Some(&lo) = units.get(i + 1) {
                if (0xDC00..0xE000).contains(&lo) {
                    let c = 0x10000 + ((u32::from(u) - 0xD800) << 10) + (u32::from(lo) - 0xDC00);
                    match char::from_u32(c) {
                        Some(ch) if is_printable(ch) && !needs_escape(ch) => out.push(ch),
                        _ => {
                            let _ = write!(out, "\\u{u:04x}\\u{lo:04x}");
                        }
                    }
                    i += 2;
                    continue;
                }
            }
        }
        match u {
            0x08 => out.push_str("\\b"),
            0x09 => out.push_str("\\t"),
            0x0A => out.push_str("\\n"),
            0x0C => out.push_str("\\f"),
            0x0D => out.push_str("\\r"),
            0x22 => out.push_str("\\\""),
            0x5C => out.push_str("\\\\"),
            _ => match char::from_u32(u32::from(u)) {
                Some(c) if is_printable(c) && !needs_escape(c) => out.push(c),
                _ => {
                    let _ = write!(out, "\\u{u:04x}");
                }
            },
        }
        i += 1;
    }
    out.push('"');
}

/// Whether `dexrs_ast::JString` writes `c` as itself inside a literal (`dexrs_ast`'s
/// `is_printable`, which this crate cannot name): not the C0 and C1 controls and DEL, the
/// invisible and format characters, the private-use areas or the noncharacters.
fn is_printable(c: char) -> bool {
    let u = u32::from(c);
    if u < 0x20 || (0x7F..=0x9F).contains(&u) {
        return false;
    }
    if u < 0xA0 {
        return true;
    }
    if u & 0xFFFE == 0xFFFE || (0xFDD0..=0xFDEF).contains(&u) {
        return false;
    }
    !matches!(
        u,
        0xA0 | 0xAD
            | 0x34F
            | 0x61C
            | 0x115F
            | 0x1160
            | 0x17B4
            | 0x17B5
            | 0x180B..=0x180F
            | 0x2000..=0x200F
            | 0x2028..=0x202F
            | 0x205F..=0x206F
            | 0x3000
            | 0x3164
            | 0xE000..=0xF8FF
            | 0xFE00..=0xFE0F
            | 0xFEFF
            | 0xFFA0
            | 0xFFF0..=0xFFFF
            | 0x1_D173..=0x1_D17A
            | 0xE_0000..=0xE_0FFF
            | 0xF_0000..=0x0010_FFFF
    )
}

/// Appends `values` separated by `, `.
fn push_list(out: &mut String, values: &[ValueId]) {
    for (k, v) in values.iter().enumerate() {
        if k > 0 {
            out.push_str(", ");
        }
        let _ = write!(out, "{v}");
    }
}

/// Starts a line of the listing: the indent, then `vN = ` when the line defines `dst`.
/// Returns where the operation text starts in `out`.
fn begin_line(out: &mut String, dst: Option<ValueId>) -> usize {
    out.push_str("  ");
    if let Some(d) = dst {
        let _ = write!(out, "{d} = ");
    }
    out.len()
}

/// Pads the operation text written since `text_start` to 19 columns on a line that
/// defines a value, or to 24 on one that does not, with at least 3 spaces, so that the
/// annotation written next lines up.
fn pad(out: &mut String, text_start: usize, defines: bool) {
    let width: usize = if defines { 19 } else { 24 };
    let len = out.get(text_start..).map_or(0, |t| t.chars().count());
    let gap = width.saturating_sub(len).max(3);
    out.extend(core::iter::repeat_n(' ', gap));
}

const fn invoke_kind_name(kind: InvokeKind) -> &'static str {
    match kind {
        InvokeKind::Virtual => "virtual",
        InvokeKind::Super => "super",
        InvokeKind::Direct => "direct",
        InvokeKind::Static => "static",
        InvokeKind::Interface => "interface",
        InvokeKind::Polymorphic => "polymorphic",
        InvokeKind::Custom => "custom",
    }
}

impl<S: SymbolNames + ?Sized> Printer<'_, S> {
    // ---- symbols ----

    fn ty(&self, out: &mut String, t: TypeId) {
        match self.names.type_desc(t) {
            Some(d) => push_safe(out, d),
            None => {
                let _ = write!(out, "<type#{}>", t.0);
            }
        }
    }

    fn name(&self, out: &mut String, s: StringId) {
        match self.names.string(s) {
            Some(n) => push_safe(out, n),
            None => {
                let _ = write!(out, "<string#{}>", s.0);
            }
        }
    }

    fn quoted(&self, out: &mut String, s: StringId) {
        match self.names.string(s) {
            Some(n) => push_quoted(out, n),
            None => {
                let _ = write!(out, "<string#{}>", s.0);
            }
        }
    }

    fn proto(&self, out: &mut String, p: ProtoId) {
        match self.names.proto(p) {
            Some((ret, params)) => {
                out.push('(');
                for &t in params {
                    self.ty(out, t);
                }
                out.push(')');
                self.ty(out, ret);
            }
            None => {
                let _ = write!(out, "<proto#{}>", p.0);
            }
        }
    }

    fn field(&self, out: &mut String, f: FieldId) {
        match self.names.field(f) {
            Some(sym) => {
                self.ty(out, sym.class);
                out.push_str("->");
                self.name(out, sym.name);
                out.push(':');
                self.ty(out, sym.ty);
            }
            None => {
                let _ = write!(out, "<field#{}>", f.0);
            }
        }
    }

    fn method_ref(&self, out: &mut String, m: MethodId) {
        match self.names.method(m) {
            Some(sym) => {
                self.ty(out, sym.class);
                out.push_str("->");
                self.name(out, sym.name);
                self.proto(out, sym.proto);
            }
            None => {
                let _ = write!(out, "<method#{}>", m.0);
            }
        }
    }

    fn hint(&self, out: &mut String, h: TypeHint) {
        match h {
            TypeHint::Unknown => out.push_str("unknown"),
            TypeHint::Int32 => out.push_str("int32"),
            TypeHint::Wide => out.push_str("wide"),
            TypeHint::Ref => out.push_str("ref"),
            TypeHint::Null => out.push_str("null"),
            TypeHint::Prim(p) => {
                out.push_str("prim ");
                out.push(char::from(p.descriptor()));
            }
            TypeHint::Exact(t) => self.ty(out, t),
        }
    }

    fn value_hint(&self, out: &mut String, v: ValueId) {
        match self.ir.value(v) {
            Some(value) => self.hint(out, value.hint),
            None => out.push_str("<no value>"),
        }
    }

    // ---- lines ----

    fn method(&self, out: &mut String) {
        let ir = self.ir;
        out.push_str("method ");
        self.method_ref(out, ir.method);
        let m = &ir.meta;
        let _ = write!(
            out,
            "  regs={} ins={} outs={} units={}",
            m.registers, m.ins, m.outs, m.units
        );
        if ir.entry != BlockId(0) {
            let _ = write!(out, "  entry={}", ir.entry);
        }
        out.push('\n');
        if ir.block(ir.entry).is_none() {
            self.params(out);
        }
        for (b, blk) in ir.blocks.iter().enumerate() {
            self.block(out, BlockId(b as u32), blk);
        }
        self.trailer(out);
    }

    fn params(&self, out: &mut String) {
        let ir = self.ir;
        let has_this = self
            .names
            .method(ir.method)
            .and_then(|sym| self.names.proto(sym.proto))
            .is_some_and(|(_, params)| Some(ir.params.len()) == params.len().checked_add(1));
        for (k, &v) in ir.params.iter().enumerate() {
            let text = begin_line(out, Some(v));
            let _ = write!(out, "param {k}");
            pad(out, text, true);
            out.push_str("; ");
            if has_this && k == 0 {
                out.push_str("this : ");
            }
            self.value_hint(out, v);
            out.push('\n');
        }
    }

    fn block(&self, out: &mut String, b: BlockId, blk: &Block) {
        let ir = self.ir;
        let _ = write!(out, "{b} @{}", blk.start);
        if !blk.preds.is_empty() {
            out.push_str("  preds:");
            for p in &blk.preds {
                let _ = write!(out, " {}(", p.block);
                self.edge(out, p.edge);
                out.push(')');
            }
        }
        out.push_str(":\n");
        if b == ir.entry {
            self.params(out);
        }
        for &i in &blk.insts {
            match ir.inst(i) {
                Some(inst) => self.inst(out, blk, inst),
                None => {
                    let _ = writeln!(out, "  <missing {i}>");
                }
            }
        }
        self.terminator(out, blk);
        for c in &blk.catches {
            out.push_str("  catch ");
            match c.ty {
                Some(t) => self.ty(out, t),
                None => out.push_str("<any>"),
            }
            let _ = writeln!(out, " -> {}", c.handler);
        }
    }

    fn edge(&self, out: &mut String, e: EdgeKind) {
        match e {
            EdgeKind::Fallthrough => out.push_str("fallthrough"),
            EdgeKind::Jump => out.push_str("jump"),
            EdgeKind::IfTrue => out.push_str("iftrue"),
            EdgeKind::IfFalse => out.push_str("iffalse"),
            EdgeKind::Switch(k) => {
                let _ = write!(out, "case {k}");
            }
            EdgeKind::SwitchDefault => out.push_str("default"),
            EdgeKind::Catch(Some(t)) => {
                out.push_str("catch ");
                self.ty(out, t);
            }
            EdgeKind::Catch(None) => out.push_str("catch <any>"),
        }
    }

    fn inst(&self, out: &mut String, blk: &Block, inst: &Inst) {
        let dst = inst.op.dst();
        let text = begin_line(out, dst);
        self.op(out, blk, inst);
        pad(out, text, dst.is_some());
        let _ = write!(out, "@{}", inst.at);
        if let Some(d) = dst {
            out.push_str("  ; ");
            self.value_hint(out, d);
        }
        out.push('\n');
    }

    /// The operation text of `inst`.
    fn op(&self, t: &mut String, blk: &Block, inst: &Inst) {
        let ir = self.ir;
        match inst.op {
            Op::Const { value, .. } => match value {
                ConstValue::I32(n) => {
                    let _ = write!(t, "const i32 {n}");
                }
                ConstValue::I64(n) => {
                    let _ = write!(t, "const i64 {n}");
                }
                ConstValue::String(s) => {
                    t.push_str("const string ");
                    self.quoted(t, s);
                }
                ConstValue::Text(x) => {
                    t.push_str("const text ");
                    match ir.text(x) {
                        Some(units) => push_text(t, units),
                        None => {
                            let _ = write!(t, "<{x}>");
                        }
                    }
                }
                ConstValue::Class(ty) => {
                    t.push_str("const class ");
                    self.ty(t, ty);
                }
                ConstValue::MethodHandle(h) => {
                    let _ = write!(t, "const method-handle {h}");
                }
                ConstValue::MethodType(p) => {
                    t.push_str("const method-type ");
                    self.proto(t, p);
                }
            },
            Op::Phi { args, .. } => {
                t.push_str("phi [");
                for (k, &v) in ir.operands_of(args).iter().enumerate() {
                    if k > 0 {
                        t.push_str(", ");
                    }
                    match blk.preds.get(k) {
                        Some(p) => {
                            let _ = write!(t, "{}: {v}", p.block);
                        }
                        None => {
                            let _ = write!(t, "?: {v}");
                        }
                    }
                }
                t.push(']');
            }
            Op::Exception { .. } => t.push_str("exception"),
            Op::Unary { op, src, .. } => {
                let _ = write!(t, "unary {} {src}", op.name());
            }
            Op::Binary {
                op, kind, lhs, rhs, ..
            } => {
                let _ = write!(t, "binary {}.{} {lhs}, {rhs}", op.name(), kind.name());
            }
            Op::Compare { op, lhs, rhs, .. } => {
                let _ = write!(t, "compare {} {lhs}, {rhs}", op.name());
            }
            Op::InstanceOf { obj, ty, .. } | Op::CheckCast { obj, ty, .. } => {
                let _ = write!(t, "{} {obj}, ", inst.op.name());
                self.ty(t, ty);
            }
            Op::ArrayLength { array, .. } => {
                let _ = write!(t, "array-length {array}");
            }
            Op::NewInstance { ty, .. } => {
                t.push_str("new-instance ");
                self.ty(t, ty);
            }
            Op::NewArray { ty, len, .. } => {
                let _ = write!(t, "new-array {len}, ");
                self.ty(t, ty);
            }
            Op::FilledNewArray { ty, elems, .. } => {
                t.push_str("filled-new-array ");
                self.ty(t, ty);
                t.push_str(" {");
                push_list(t, ir.operands_of(elems));
                t.push('}');
            }
            Op::FillArrayData { array, data } => {
                let _ = write!(t, "fill-array-data {array}, {data}");
            }
            Op::ArrayGet {
                kind, array, index, ..
            } => {
                let _ = write!(t, "aget.{} {array}, {index}", kind.name());
            }
            Op::ArrayPut {
                kind,
                array,
                index,
                value,
            } => {
                let _ = write!(t, "aput.{} {array}, {index}, {value}", kind.name());
            }
            Op::InstanceGet {
                kind, obj, field, ..
            } => {
                let _ = write!(t, "iget.{} {obj}, ", kind.name());
                self.field(t, field);
            }
            Op::InstancePut {
                kind,
                obj,
                field,
                value,
            } => {
                let _ = write!(t, "iput.{} {obj}, ", kind.name());
                self.field(t, field);
                let _ = write!(t, ", {value}");
            }
            Op::StaticGet { kind, field, .. } => {
                let _ = write!(t, "sget.{} ", kind.name());
                match field {
                    FieldTarget::Field(f) => self.field(t, f),
                    FieldTarget::Extern(x) => {
                        t.push_str("extern ");
                        match ir.extern_field(x) {
                            Some(e) => {
                                self.ty(t, e.class);
                                t.push_str("->");
                                push_safe(t, &e.name);
                                t.push(':');
                                push_safe(t, &e.descriptor);
                            }
                            None => {
                                let _ = write!(t, "<{x}>");
                            }
                        }
                    }
                }
            }
            Op::StaticPut { kind, field, value } => {
                let _ = write!(t, "sput.{} ", kind.name());
                self.field(t, field);
                let _ = write!(t, ", {value}");
            }
            Op::Invoke {
                kind, target, args, ..
            } => {
                let _ = write!(t, "invoke.{} ", invoke_kind_name(kind));
                match target {
                    InvokeTarget::Method(m) => self.method_ref(t, m),
                    InvokeTarget::Polymorphic { method, proto } => {
                        self.method_ref(t, method);
                        t.push_str(", ");
                        self.proto(t, proto);
                    }
                    InvokeTarget::CallSite(cs) => {
                        let _ = write!(t, "{cs}");
                    }
                    InvokeTarget::Extern(x) => {
                        t.push_str("extern ");
                        match ir.extern_method(x) {
                            Some(e) => {
                                self.ty(t, e.class);
                                t.push_str("->");
                                push_safe(t, &e.name);
                                push_safe(t, &e.descriptor);
                            }
                            None => {
                                let _ = write!(t, "<{x}>");
                            }
                        }
                    }
                }
                t.push_str(" {");
                push_list(t, ir.operands_of(args));
                t.push('}');
            }
            Op::MonitorEnter { obj } | Op::MonitorExit { obj } => {
                let _ = write!(t, "{} {obj}", inst.op.name());
            }
        }
    }

    fn terminator(&self, out: &mut String, blk: &Block) {
        let text = begin_line(out, None);
        match blk.term {
            Terminator::Goto(b) => {
                let _ = write!(out, "goto {b}");
            }
            Terminator::If {
                cond,
                lhs,
                rhs: Some(rhs),
                then_,
                else_,
            } => {
                let _ = write!(
                    out,
                    "if {} {lhs}, {rhs} -> {then_} else {else_}",
                    cond.name()
                );
            }
            Terminator::If {
                cond,
                lhs,
                rhs: None,
                then_,
                else_,
            } => {
                let _ = write!(out, "if {}z {lhs} -> {then_} else {else_}", cond.name());
            }
            Terminator::Switch {
                key,
                table,
                default,
            } => {
                let _ = write!(out, "switch {key} {table} [");
                match self.ir.switch_table(table) {
                    Some(tab) => {
                        for (k, c) in tab.cases.iter().enumerate() {
                            if k > 0 {
                                out.push_str(", ");
                            }
                            let _ = write!(out, "{}: {}", c.key, c.target);
                        }
                    }
                    None => out.push_str("<missing>"),
                }
                let _ = write!(out, "] default {default}");
            }
            Terminator::Return(None) => out.push_str("return"),
            Terminator::Return(Some(v)) => {
                let _ = write!(out, "return {v}");
            }
            Terminator::Throw(v) => {
                let _ = write!(out, "throw {v}");
            }
            Terminator::Unreachable => out.push_str("unreachable"),
        }
        if let Some(at) = blk.term_at {
            pad(out, text, false);
            let _ = write!(out, "@{at}");
        }
        out.push('\n');
    }

    fn trailer(&self, out: &mut String) {
        let ir = self.ir;
        for (d, data) in ir.array_data.iter().enumerate() {
            let _ = write!(
                out,
                "data ad{d} width={} count={}:",
                data.element_width,
                data.len()
            );
            let digits = usize::from(data.element_width).saturating_mul(2);
            for k in 0..data.len() {
                match data.value(k) {
                    Some(x) => {
                        let _ = write!(out, " 0x{x:0digits$x}");
                    }
                    None => out.push_str(" ?"),
                }
            }
            out.push('\n');
        }
        for r in &ir.meta.tries {
            let _ = write!(out, "try @{}..@{}:", r.start, r.end);
            for (k, h) in r.handlers.iter().enumerate() {
                out.push_str(if k == 0 { " " } else { ", " });
                match h.ty {
                    Some(t) => self.ty(out, t),
                    None => out.push_str("<any>"),
                }
                let _ = write!(out, " @{}", h.at);
            }
            out.push('\n');
        }
        for l in &ir.meta.lines {
            let _ = writeln!(out, "line @{} {}", l.at, l.line);
        }
        for (k, l) in ir.meta.locals.iter().enumerate() {
            let _ = write!(
                out,
                "local {} r{} @{}..@{} ",
                LocalRangeId(k as u32),
                l.reg,
                l.start,
                l.end
            );
            self.var_name(out, l.name);
            out.push(' ');
            match l.ty {
                Some(t) => self.ty(out, t),
                None => out.push('-'),
            }
            if let Some(sig) = l.signature {
                out.push_str(" sig ");
                self.quoted(out, sig);
            }
            out.push('\n');
        }
        for b in &ir.local_bindings {
            let _ = write!(out, "bind {} ", b.local);
            match ir.local(b.local) {
                Some(l) => self.var_name(out, l.name),
                None => out.push('?'),
            }
            let _ = writeln!(out, " {} @{}", b.value, b.at);
        }
        if ir.locals_ended > 0 {
            let _ = writeln!(out, "locals ended early: {}", ir.locals_ended);
        }
    }

    fn var_name(&self, out: &mut String, name: VarName) {
        match name {
            VarName::This => out.push_str("this"),
            VarName::Anonymous => out.push_str("<anonymous>"),
            VarName::Named(s) => self.quoted(out, s),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strings_and_names_print_on_one_line() {
        let mut out = String::new();
        push_quoted(&mut out, "a\"b\\c\nd\te\u{1b}f\u{202e}g\u{e9}");
        assert_eq!(out, r#""a\"b\\c\nd\te\u001bf\u202egé""#);
        out.clear();
        push_safe(&mut out, "Lp/A B;\u{2028}");
        assert_eq!(out, "Lp/A B;\\u2028");
    }

    #[test]
    fn every_format_character_is_escaped_as_the_cli_escapes_it() {
        // U+061C ARABIC LETTER MARK is a bidirectional control; U+2060 WORD JOINER and
        // U+00AD SOFT HYPHEN hide text; U+206A..U+206F are deprecated format controls.
        for c in [
            '\u{61c}', '\u{2060}', '\u{2064}', '\u{206a}', '\u{206f}', '\u{ad}', '\u{feff}',
        ] {
            assert!(needs_escape(c), "U+{:04X}", u32::from(c));
        }
        for c in ['a', ' ', '$', '\u{e9}', '\u{202f}', '\u{2065}', '\u{fff8}'] {
            assert!(!needs_escape(c), "U+{:04X}", u32::from(c));
        }
        let mut out = String::new();
        push_quoted(&mut out, "a\u{61c}b\u{2060}\u{206a}\u{ad}");
        assert_eq!(out, r#""a\u061cb\u2060\u206a\u00ad""#);
        out.clear();
        push_safe(&mut out, "Lp/B\u{61c}C;\u{e0041}");
        assert_eq!(
            out, "Lp/B\\u061cC;\\udb40\\udc41",
            "a character outside the BMP is escaped as its two UTF-16 units"
        );
    }
}
