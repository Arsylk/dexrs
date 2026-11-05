//! A protobuf wire-format reader.
//!
//! It reads the way the protobuf-lite runtime does, which the Kotlin compiler and
//! kotlin-metadata-jvm embed (shaded as `org.jetbrains.kotlin.protobuf` and
//! `kotlin.metadata.internal.protobuf`), so that dex-rs accepts and rejects the same
//! inputs as Kotlin:
//!
//! - A varint is at most ten bytes; a tenth byte with its continuation bit set is
//!   [`Error::MalformedVarint`]. A 32-bit field takes the low 32 bits of the varint, so
//!   a negative `int32` written in ten bytes reads back as itself. A 64-bit varint of
//!   ten bytes is read as the runtime's fast path reads it, which takes bit 63 from the
//!   continuation bit of the ninth byte, not from the tenth byte (see
//!   [`Reader::read_varint64`]).
//! - A tag with field number 0 is [`Error::InvalidTag`], and wire types 6 and 7 are
//!   [`Error::InvalidWireType`].
//! - A length is a 32-bit varint; negative is [`Error::NegativeLength`].
//! - A reader covers one stream, as the runtime's `CodedInputStream` does. An embedded
//!   message may declare a length that runs past the end of the stream: like the
//!   runtime, which only checks a message's length against the message that encloses
//!   it, the reader reads the message up to the end of the stream, and that is fine
//!   when the stream ends between two fields. A message that runs past the message
//!   enclosing it, a value cut off by the end of the stream, and a packed field, string
//!   or byte string that runs past either are [`Error::Truncated`].
//! - Messages nest at most [`MAX_DEPTH`] levels below the top-level message, the
//!   runtime's recursion limit, and so do skipped groups, which the runtime's
//!   `skipMessage` counts against the same limit.
//! - An end-group tag outside a group, or one that closes another field's group, is
//!   [`Error::BadGroup`].
//! - A stream larger than [`MAX_SIZE`], the runtime's size limit for one stream, is
//!   [`Error::TooLarge`].
//!
//! The reader never allocates, never panics, and reports every error with the offset of
//! the value it could not read. It also carries an allocation budget for the code that
//! builds messages from what it reads: [`charge`](Reader::charge) spends from it, and a
//! sub-reader starts with what its parent has left, which
//! [`reclaim_budget`](Reader::reclaim_budget) hands back.

use crate::error::{Error, Result};

/// How deeply messages and groups may nest below the top-level message: 64, the
/// recursion limit of the protobuf-lite runtime.
pub const MAX_DEPTH: u32 = 64;

/// The largest stream the reader accepts: 64 MiB, the size limit of the protobuf-lite
/// runtime.
pub const MAX_SIZE: usize = 64 << 20;

/// The longest varint, in bytes.
pub const MAX_VARINT_LEN: usize = 10;

/// A protobuf wire type: how a field's value is encoded.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WireType {
    /// 0: a varint (`int32`, `int64`, `uint32`, `uint64`, `sint32`, `sint64`, `bool`,
    /// `enum`).
    Varint,
    /// 1: eight little-endian bytes (`fixed64`, `sfixed64`, `double`).
    Fixed64,
    /// 2: a varint length and that many bytes (`string`, `bytes`, messages, packed
    /// repeated scalars).
    LengthDelimited,
    /// 3: the start of a group (deprecated).
    StartGroup,
    /// 4: the end of a group (deprecated).
    EndGroup,
    /// 5: four little-endian bytes (`fixed32`, `sfixed32`, `float`).
    Fixed32,
}

impl WireType {
    /// The wire type with the given three-bit code, or `None` for 6 and 7.
    #[must_use]
    pub const fn from_bits(bits: u8) -> Option<Self> {
        match bits {
            0 => Some(Self::Varint),
            1 => Some(Self::Fixed64),
            2 => Some(Self::LengthDelimited),
            3 => Some(Self::StartGroup),
            4 => Some(Self::EndGroup),
            5 => Some(Self::Fixed32),
            _ => None,
        }
    }

    /// The three-bit code of the wire type.
    #[must_use]
    pub const fn bits(self) -> u8 {
        match self {
            Self::Varint => 0,
            Self::Fixed64 => 1,
            Self::LengthDelimited => 2,
            Self::StartGroup => 3,
            Self::EndGroup => 4,
            Self::Fixed32 => 5,
        }
    }
}

/// The tag in front of every field: its number and wire type.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Tag {
    /// The field number, 1 to 2^29 - 1.
    pub field: u32,
    /// How the value is encoded.
    pub wire_type: WireType,
    /// Where the tag starts.
    pub at: usize,
}

/// Decodes a zigzag-encoded 32-bit value (`sint32`).
#[must_use]
pub const fn zigzag32(n: u32) -> i32 {
    ((n >> 1) as i32) ^ -((n & 1) as i32)
}

/// Decodes a zigzag-encoded 64-bit value (`sint64`).
#[must_use]
pub const fn zigzag64(n: u64) -> i64 {
    ((n >> 1) as i64) ^ -((n & 1) as i64)
}

/// A cursor over the bytes of one message.
///
/// A reader covers the bytes from its position to the end of its message or, for a
/// message that declares more bytes than its stream holds, to the end of the stream.
/// [`read_message`](Self::read_message) and [`read_packed`](Self::read_packed) hand out
/// a reader for a length-delimited value and move this one past it. Positions are
/// offsets into the buffer the top-level reader was made over.
#[derive(Clone)]
pub struct Reader<'a> {
    /// The bytes up to the end of the stream.
    buf: &'a [u8],
    pos: usize,
    /// Where the readable bytes end: the declared end or the end of the stream,
    /// whichever comes first.
    end: usize,
    /// Where the message ends as its length declares it; `usize::MAX` for a stream's
    /// top-level message, which ends with the stream.
    limit: usize,
    depth: u32,
    /// What is left of the allocation budget.
    budget: usize,
    /// The budget the top-level reader started with, for errors.
    budget_limit: usize,
}

impl std::fmt::Debug for Reader<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Reader")
            .field("pos", &self.pos)
            .field("end", &self.end)
            .field("depth", &self.depth)
            .field("budget", &self.budget)
            .finish()
    }
}

impl<'a> Reader<'a> {
    /// A reader over the stream `buf`, whose top-level message runs to its end. Its
    /// allocation budget is unlimited until [`with_budget`](Self::with_budget) sets
    /// one.
    pub fn new(buf: &'a [u8]) -> Result<Self> {
        Self::stream(buf, 0, buf.len())
    }

    /// A reader over the stream `buf[start..end]`, whose top-level message runs to
    /// `end`. Positions, in values and errors, are offsets into `buf`. Fails with
    /// [`Error::TooLarge`] when the stream is larger than [`MAX_SIZE`], and with
    /// [`Error::Truncated`] when the range does not lie inside `buf`.
    pub fn stream(buf: &'a [u8], start: usize, end: usize) -> Result<Self> {
        let buf = buf
            .get(..end)
            .filter(|_| start <= end)
            .ok_or(Error::Truncated { at: start })?;
        let size = end - start;
        if size > MAX_SIZE {
            return Err(Error::TooLarge { size });
        }
        Ok(Self {
            buf,
            pos: start,
            end,
            limit: usize::MAX,
            depth: 0,
            budget: usize::MAX,
            budget_limit: usize::MAX,
        })
    }

    /// This reader with an allocation budget of `budget` bytes.
    #[must_use]
    pub const fn with_budget(mut self, budget: usize) -> Self {
        self.budget = budget;
        self.budget_limit = budget;
        self
    }

    /// What is left of the allocation budget.
    #[must_use]
    pub const fn budget(&self) -> usize {
        self.budget
    }

    /// Spends `bytes` of the allocation budget; fails with [`Error::BudgetExceeded`]
    /// when less is left.
    pub fn charge(&mut self, bytes: usize) -> Result<()> {
        self.budget = self
            .budget
            .checked_sub(bytes)
            .ok_or(Error::BudgetExceeded {
                limit: self.budget_limit,
            })?;
        Ok(())
    }

    /// Takes over the budget a sub-reader of this reader has left, after the code that
    /// read from it has charged what it built. A sub-reader starts with the budget
    /// its parent has left when it is handed out.
    pub fn reclaim_budget(&mut self, sub: &Reader<'_>) {
        self.budget = self.budget.min(sub.budget);
    }

    /// The offset of the next byte to read.
    #[must_use]
    pub const fn position(&self) -> usize {
        self.pos
    }

    /// The offset where this reader's bytes end: the end of its message, or the end
    /// of the stream when the message declares more bytes than the stream holds.
    #[must_use]
    pub const fn end(&self) -> usize {
        self.end
    }

    /// How many messages enclose this reader's message (0 for the top level).
    #[must_use]
    pub const fn depth(&self) -> u32 {
        self.depth
    }

    /// The number of bytes left in this reader's message.
    #[must_use]
    pub const fn remaining(&self) -> usize {
        self.end.saturating_sub(self.pos)
    }

    /// Whether the message has been read to its end.
    #[must_use]
    pub const fn is_at_end(&self) -> bool {
        self.pos >= self.end
    }

    /// The unread bytes of this reader's message.
    #[must_use]
    pub fn rest(&self) -> &'a [u8] {
        self.buf.get(self.pos..self.end).unwrap_or(&[])
    }

    fn byte(&mut self, start: usize) -> Result<u8> {
        if self.pos >= self.end {
            return Err(Error::Truncated { at: start });
        }
        let b = *self
            .buf
            .get(self.pos)
            .ok_or(Error::Truncated { at: start })?;
        self.pos += 1;
        Ok(b)
    }

    fn take(&mut self, n: usize, start: usize) -> Result<&'a [u8]> {
        if n > self.remaining() {
            return Err(Error::Truncated { at: start });
        }
        let s = self
            .buf
            .get(self.pos..self.pos + n)
            .ok_or(Error::Truncated { at: start })?;
        self.pos += n;
        Ok(s)
    }

    /// Reads the next tag, or `None` at the end of the message.
    pub fn read_tag(&mut self) -> Result<Option<Tag>> {
        if self.is_at_end() {
            return Ok(None);
        }
        let at = self.pos;
        let tag = self.read_varint32()?;
        let field = tag >> 3;
        if field == 0 {
            return Err(Error::InvalidTag { at });
        }
        let bits = (tag & 7) as u8;
        let wire_type = WireType::from_bits(bits).ok_or(Error::InvalidWireType {
            at,
            wire_type: bits,
        })?;
        Ok(Some(Tag {
            field,
            wire_type,
            at,
        }))
    }

    /// Reads a varint of up to ten bytes as a 64-bit value.
    ///
    /// Up to nine bytes, each contributes its seven value bits in order. A tenth byte
    /// is read as the runtime's `readRawVarint64` fast path reads it: the nine bytes
    /// before it give bits 0 to 62, bit 63 is set (the ninth byte's continuation bit
    /// lands there), and the tenth byte's value bits are ignored. Canonical encoders
    /// write a tenth byte only as `0x01`, for which this is the plain value. The
    /// runtime's slow path, which it takes when fewer than ten bytes are buffered,
    /// takes bit 63 from the tenth byte instead; that only differs for a tenth byte
    /// with bit 0 clear, which no encoder writes.
    pub fn read_varint64(&mut self) -> Result<u64> {
        let at = self.pos;
        let mut value = 0u64;
        for i in 0..MAX_VARINT_LEN {
            let b = self.byte(at)?;
            if i + 1 == MAX_VARINT_LEN {
                if b & 0x80 != 0 {
                    break;
                }
                return Ok(value | 1 << 63);
            }
            value |= u64::from(b & 0x7F) << (i * 7);
            if b & 0x80 == 0 {
                return Ok(value);
            }
        }
        Err(Error::MalformedVarint { at })
    }

    /// Reads a varint of up to ten bytes and keeps its low 32 bits, as the runtime's
    /// `readRawVarint32` does.
    pub fn read_varint32(&mut self) -> Result<u32> {
        self.read_varint64().map(|v| v as u32)
    }

    /// Reads an `int32`.
    pub fn read_int32(&mut self) -> Result<i32> {
        self.read_varint32().map(|v| v as i32)
    }

    /// Reads an `int64`.
    pub fn read_int64(&mut self) -> Result<i64> {
        self.read_varint64().map(|v| v as i64)
    }

    /// Reads a `uint32`.
    pub fn read_uint32(&mut self) -> Result<u32> {
        self.read_varint32()
    }

    /// Reads a `uint64`.
    pub fn read_uint64(&mut self) -> Result<u64> {
        self.read_varint64()
    }

    /// Reads a `sint32` (zigzag encoded).
    pub fn read_sint32(&mut self) -> Result<i32> {
        self.read_varint32().map(zigzag32)
    }

    /// Reads a `sint64` (zigzag encoded).
    pub fn read_sint64(&mut self) -> Result<i64> {
        self.read_varint64().map(zigzag64)
    }

    /// Reads a `bool`: any nonzero 64-bit varint is `true`.
    pub fn read_bool(&mut self) -> Result<bool> {
        self.read_varint64().map(|v| v != 0)
    }

    /// Reads the number of an `enum` value.
    pub fn read_enum(&mut self) -> Result<i32> {
        self.read_int32()
    }

    /// Reads a `fixed32`.
    pub fn read_fixed32(&mut self) -> Result<u32> {
        let at = self.pos;
        let b = self.take(4, at)?;
        Ok(b.iter()
            .rev()
            .fold(0u32, |acc, &x| (acc << 8) | u32::from(x)))
    }

    /// Reads a `fixed64`.
    pub fn read_fixed64(&mut self) -> Result<u64> {
        let at = self.pos;
        let b = self.take(8, at)?;
        Ok(b.iter()
            .rev()
            .fold(0u64, |acc, &x| (acc << 8) | u64::from(x)))
    }

    /// Reads an `sfixed32`.
    pub fn read_sfixed32(&mut self) -> Result<i32> {
        self.read_fixed32().map(|v| v as i32)
    }

    /// Reads an `sfixed64`.
    pub fn read_sfixed64(&mut self) -> Result<i64> {
        self.read_fixed64().map(|v| v as i64)
    }

    /// Reads a `float`, bit for bit.
    pub fn read_float(&mut self) -> Result<f32> {
        self.read_fixed32().map(f32::from_bits)
    }

    /// Reads a `double`, bit for bit.
    pub fn read_double(&mut self) -> Result<f64> {
        self.read_fixed64().map(f64::from_bits)
    }

    /// Reads a length and checks it against the readable bytes, for a value that is
    /// read whole.
    fn read_length(&mut self) -> Result<(usize, usize)> {
        let (len, at) = self.read_declared_length()?;
        if len > self.remaining() {
            return Err(Error::Truncated { at });
        }
        Ok((len, at))
    }

    /// Reads a length and checks it against the declared end of this reader's
    /// message, as the runtime's `pushLimit` does.
    fn read_declared_length(&mut self) -> Result<(usize, usize)> {
        let at = self.pos;
        let len = self.read_int32()?;
        let len = usize::try_from(len).map_err(|_| Error::NegativeLength { at })?;
        if len > self.limit.saturating_sub(self.pos) {
            return Err(Error::Truncated { at });
        }
        Ok((len, at))
    }

    /// Reads a length-delimited value (`string`, `bytes`) and returns its bytes.
    pub fn read_bytes(&mut self) -> Result<&'a [u8]> {
        let (len, at) = self.read_length()?;
        self.take(len, at)
    }

    /// Reads an embedded message and returns a reader over it, one level deeper. The
    /// message may run past the end of the stream, but not past the end of this
    /// reader's message. Fails with [`Error::TooDeep`] when this reader is already
    /// [`MAX_DEPTH`] levels deep.
    pub fn read_message(&mut self) -> Result<Reader<'a>> {
        let (len, at) = self.read_declared_length()?;
        if self.depth >= MAX_DEPTH {
            return Err(Error::TooDeep { at });
        }
        let start = self.pos;
        // No overflow: len is at most limit - pos.
        let limit = start + len;
        let end = limit.min(self.end);
        self.pos = end;
        Ok(Reader {
            buf: self.buf,
            pos: start,
            end,
            limit,
            depth: self.depth + 1,
            budget: self.budget,
            budget_limit: self.budget_limit,
        })
    }

    /// Reads the payload of a packed repeated scalar field and returns a reader over
    /// it, at the same depth: read values from it until
    /// [`is_at_end`](Self::is_at_end).
    pub fn read_packed(&mut self) -> Result<Reader<'a>> {
        let (len, _) = self.read_length()?;
        let start = self.pos;
        self.pos += len;
        Ok(Reader {
            buf: self.buf,
            pos: start,
            end: start + len,
            limit: start + len,
            depth: self.depth,
            budget: self.budget,
            budget_limit: self.budget_limit,
        })
    }

    /// Skips the value of a field whose tag was just read, groups included. An
    /// end-group tag is [`Error::BadGroup`]: groups are skipped whole from their start.
    pub fn skip_field(&mut self, tag: Tag) -> Result<()> {
        match tag.wire_type {
            WireType::Varint => self.read_varint64().map(drop),
            WireType::Fixed64 => self.read_fixed64().map(drop),
            WireType::Fixed32 => self.read_fixed32().map(drop),
            WireType::LengthDelimited => self.read_bytes().map(drop),
            WireType::StartGroup => self.skip_group(tag),
            WireType::EndGroup => Err(Error::BadGroup { at: tag.at }),
        }
    }

    /// Skips the rest of the group that `start` opened, up to and including its
    /// end-group tag. Nested groups count towards [`MAX_DEPTH`].
    fn skip_group(&mut self, start: Tag) -> Result<()> {
        // Group nesting is tracked iteratively: `open` holds the field numbers of the
        // groups entered, innermost last, bounded by the depth limit.
        let mut open = [0u32; MAX_DEPTH as usize];
        let mut n = 0usize;
        let mut field = start.field;
        let mut depth = self.depth;
        loop {
            if depth >= MAX_DEPTH {
                return Err(Error::TooDeep { at: start.at });
            }
            let Some(tag) = self.read_tag()? else {
                return Err(Error::BadGroup { at: self.pos });
            };
            match tag.wire_type {
                WireType::EndGroup => {
                    if tag.field != field {
                        return Err(Error::BadGroup { at: tag.at });
                    }
                    if n == 0 {
                        return Ok(());
                    }
                    n -= 1;
                    field = open.get(n).copied().unwrap_or(0);
                    depth -= 1;
                }
                WireType::StartGroup => {
                    let slot = open.get_mut(n).ok_or(Error::TooDeep { at: tag.at })?;
                    *slot = field;
                    n += 1;
                    field = tag.field;
                    depth += 1;
                }
                _ => self.skip_field(tag)?,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Encodes `v` as a varint.
    pub(crate) fn varint(mut v: u64) -> Vec<u8> {
        let mut out = Vec::new();
        loop {
            let b = (v & 0x7F) as u8;
            v >>= 7;
            if v == 0 {
                out.push(b);
                return out;
            }
            out.push(b | 0x80);
        }
    }

    fn tag(field: u32, wt: u8) -> Vec<u8> {
        varint(u64::from(field << 3 | u32::from(wt)))
    }

    #[test]
    fn varints_of_every_length_decode() {
        for v in [
            0u64,
            1,
            127,
            128,
            300,
            16_383,
            16_384,
            u64::from(u32::MAX),
            1 << 35,
            1 << 56,
            u64::MAX,
        ] {
            let bytes = varint(v);
            let mut r = Reader::new(&bytes).unwrap();
            assert_eq!(r.read_varint64().unwrap(), v, "{v}");
            assert!(r.is_at_end());
        }
        assert_eq!(varint(u64::MAX).len(), 10);
    }

    #[test]
    fn eleven_byte_varint_is_malformed_and_short_one_is_truncated() {
        let mut bytes = vec![0xFF; 10];
        bytes.push(0x01);
        let mut r = Reader::new(&bytes).unwrap();
        assert_eq!(r.read_varint64(), Err(Error::MalformedVarint { at: 0 }));
        let mut r = Reader::new(&bytes).unwrap();
        assert_eq!(r.read_varint32(), Err(Error::MalformedVarint { at: 0 }));
        let mut r = Reader::new(&[0x80, 0x80]).unwrap();
        assert_eq!(r.read_varint64(), Err(Error::Truncated { at: 0 }));
    }

    #[test]
    fn tenth_byte_contributes_only_bit_63() {
        // Nine continuation bytes of 0x7F and a tenth byte of 0x7F: bits beyond 63 drop.
        let mut bytes = vec![0xFF; 9];
        bytes.push(0x7F);
        let mut r = Reader::new(&bytes).unwrap();
        assert_eq!(r.read_varint64().unwrap(), u64::MAX);
    }

    #[test]
    fn a_ten_byte_varint_reads_as_the_runtime_fast_path_reads_it() {
        // The fast path of readRawVarint64 sets bit 63 for any ten-byte varint and ignores
        // the tenth byte's value bits: a non-canonical encoding of 0 reads as 2^63, so a
        // bool written that way is true, as kotlin-metadata-jvm reads it.
        let mut zero = vec![0x80; 9];
        zero.push(0x00);
        assert_eq!(
            Reader::new(&zero).unwrap().read_varint64().unwrap(),
            1 << 63
        );
        assert!(Reader::new(&zero).unwrap().read_bool().unwrap());
        let mut one = vec![0x81];
        one.extend([0x80; 8]);
        one.push(0x7E);
        assert_eq!(
            Reader::new(&one).unwrap().read_varint64().unwrap(),
            1 | 1 << 63
        );
        // The low 32 bits are those of the first five bytes either way.
        assert_eq!(Reader::new(&one).unwrap().read_int32().unwrap(), 1);
        // A canonical ten-byte varint (a tenth byte of 1) is its plain value.
        assert_eq!(
            Reader::new(&varint(1 << 63 | 5))
                .unwrap()
                .read_varint64()
                .unwrap(),
            1 << 63 | 5
        );
        // Nine bytes are read as they are.
        let nine = varint(1 << 62);
        assert_eq!(nine.len(), 9);
        assert_eq!(
            Reader::new(&nine).unwrap().read_varint64().unwrap(),
            1 << 62
        );
    }

    #[test]
    fn int32_keeps_the_low_bits_of_a_ten_byte_varint() {
        // -1 as int32 is written as a ten-byte varint (sign-extended to 64 bits).
        let bytes = varint(u64::MAX);
        let mut r = Reader::new(&bytes).unwrap();
        assert_eq!(r.read_int32().unwrap(), -1);
        let bytes = varint((-5i64) as u64);
        let mut r = Reader::new(&bytes).unwrap();
        assert_eq!(r.read_int32().unwrap(), -5);
        // A five-byte varint above 32 bits keeps its low 32 bits.
        let bytes = varint(0x1_2345_6789);
        let mut r = Reader::new(&bytes).unwrap();
        assert_eq!(r.read_uint32().unwrap(), 0x2345_6789);
        let mut r = Reader::new(&bytes).unwrap();
        assert_eq!(r.read_int64().unwrap(), 0x1_2345_6789);
        let mut r = Reader::new(&bytes).unwrap();
        assert_eq!(r.read_uint64().unwrap(), 0x1_2345_6789);
    }

    #[test]
    fn zigzag_round_trips() {
        assert_eq!(zigzag32(0), 0);
        assert_eq!(zigzag32(1), -1);
        assert_eq!(zigzag32(2), 1);
        assert_eq!(zigzag32(u32::MAX), i32::MIN);
        assert_eq!(zigzag32(u32::MAX - 1), i32::MAX);
        assert_eq!(zigzag64(3), -2);
        assert_eq!(zigzag64(u64::MAX), i64::MIN);
        let bytes = varint(3);
        assert_eq!(Reader::new(&bytes).unwrap().read_sint32().unwrap(), -2);
        assert_eq!(Reader::new(&bytes).unwrap().read_sint64().unwrap(), -2);
    }

    #[test]
    fn bools_and_enums_read_as_varints() {
        assert!(!Reader::new(&[0]).unwrap().read_bool().unwrap());
        assert!(Reader::new(&[1]).unwrap().read_bool().unwrap());
        assert!(Reader::new(&[0x80, 0x01]).unwrap().read_bool().unwrap());
        assert_eq!(Reader::new(&[3]).unwrap().read_enum().unwrap(), 3);
    }

    #[test]
    fn fixed_width_values_are_little_endian() {
        let bytes = [0x78, 0x56, 0x34, 0x12, 0xF0, 0xDE, 0xBC, 0x9A];
        assert_eq!(
            Reader::new(&bytes).unwrap().read_fixed32().unwrap(),
            0x1234_5678
        );
        assert_eq!(
            Reader::new(&bytes).unwrap().read_fixed64().unwrap(),
            0x9ABC_DEF0_1234_5678
        );
        assert_eq!(
            Reader::new(&bytes).unwrap().read_sfixed64().unwrap(),
            0x9ABC_DEF0_1234_5678u64 as i64
        );
        assert_eq!(
            Reader::new(&[0xFF; 4]).unwrap().read_sfixed32().unwrap(),
            -1
        );
        let f = 1.5f32.to_bits().to_le_bytes();
        assert_eq!(
            Reader::new(&f).unwrap().read_float().unwrap().to_bits(),
            1.5f32.to_bits()
        );
        let d = (-0.25f64).to_bits().to_le_bytes();
        assert_eq!(
            Reader::new(&d).unwrap().read_double().unwrap().to_bits(),
            (-0.25f64).to_bits()
        );
        // NaN payloads survive.
        let nan = 0x7FC0_1234u32.to_le_bytes();
        assert_eq!(
            Reader::new(&nan).unwrap().read_float().unwrap().to_bits(),
            0x7FC0_1234
        );
        assert_eq!(
            Reader::new(&bytes[..3]).unwrap().read_fixed32(),
            Err(Error::Truncated { at: 0 })
        );
        assert_eq!(
            Reader::new(&bytes[..7]).unwrap().read_fixed64(),
            Err(Error::Truncated { at: 0 })
        );
    }

    #[test]
    fn length_delimited_values_are_bounded() {
        let mut r = Reader::new(&[3, b'a', b'b', b'c', 9]).unwrap();
        assert_eq!(r.read_bytes().unwrap(), b"abc");
        assert_eq!(r.position(), 4);
        assert_eq!(r.rest(), &[9]);
        // Too long for the input.
        let mut r = Reader::new(&[4, 1, 2, 3]).unwrap();
        assert_eq!(r.read_bytes(), Err(Error::Truncated { at: 0 }));
        // Negative.
        let neg = varint((-1i64) as u64);
        let mut r = Reader::new(&neg).unwrap();
        assert_eq!(r.read_bytes(), Err(Error::NegativeLength { at: 0 }));
        // A length of 2^31 as a five-byte varint is negative as an int32.
        let big = varint(1 << 31);
        let mut r = Reader::new(&big).unwrap();
        assert_eq!(r.read_bytes(), Err(Error::NegativeLength { at: 0 }));
    }

    #[test]
    fn tags_name_field_and_wire_type() {
        let bytes = [
            tag(1, 0),
            tag(2, 1),
            tag(3, 2),
            tag(4, 3),
            tag(5, 4),
            tag(6, 5),
        ]
        .concat();
        let mut r = Reader::new(&bytes).unwrap();
        let types = [
            WireType::Varint,
            WireType::Fixed64,
            WireType::LengthDelimited,
            WireType::StartGroup,
            WireType::EndGroup,
            WireType::Fixed32,
        ];
        for (i, wt) in types.iter().enumerate() {
            let t = r.read_tag().unwrap().unwrap();
            assert_eq!(t.field, i as u32 + 1);
            assert_eq!(t.wire_type, *wt);
            assert_eq!(WireType::from_bits(wt.bits()), Some(*wt));
        }
        assert_eq!(r.read_tag().unwrap(), None);
        // The largest field number.
        let t = tag((1 << 29) - 1, 0);
        assert_eq!(
            Reader::new(&t).unwrap().read_tag().unwrap().unwrap().field,
            (1 << 29) - 1
        );
    }

    #[test]
    fn field_zero_and_wire_types_6_and_7_are_rejected() {
        assert_eq!(
            Reader::new(&[0x00]).unwrap().read_tag(),
            Err(Error::InvalidTag { at: 0 })
        );
        assert_eq!(
            Reader::new(&[0x02]).unwrap().read_tag(),
            Err(Error::InvalidTag { at: 0 })
        );
        assert_eq!(
            Reader::new(&[0x0E]).unwrap().read_tag(),
            Err(Error::InvalidWireType {
                at: 0,
                wire_type: 6
            })
        );
        assert_eq!(
            Reader::new(&[0x0F]).unwrap().read_tag(),
            Err(Error::InvalidWireType {
                at: 0,
                wire_type: 7
            })
        );
        assert_eq!(WireType::from_bits(6), None);
    }

    #[test]
    fn every_wire_type_can_be_skipped() {
        let bytes = [
            tag(1, 0),
            varint(1 << 40),
            tag(2, 1),
            vec![0; 8],
            tag(3, 2),
            vec![2, 7, 7],
            tag(4, 5),
            vec![0; 4],
            tag(5, 3),
            tag(6, 0),
            vec![1],
            tag(7, 3),
            tag(7, 4),
            tag(5, 4),
            tag(8, 0),
            vec![42],
        ]
        .concat();
        let mut r = Reader::new(&bytes).unwrap();
        for _ in 0..5 {
            let t = r.read_tag().unwrap().unwrap();
            r.skip_field(t).unwrap();
        }
        let t = r.read_tag().unwrap().unwrap();
        assert_eq!(t.field, 8);
        assert_eq!(r.read_int32().unwrap(), 42);
        assert!(r.is_at_end());
    }

    #[test]
    fn mismatched_and_unexpected_end_groups_are_errors() {
        // An end-group tag where a field is expected.
        let bytes = tag(1, 4);
        let mut r = Reader::new(&bytes).unwrap();
        let t = r.read_tag().unwrap().unwrap();
        assert_eq!(r.skip_field(t), Err(Error::BadGroup { at: 0 }));
        // A group closed by another field's end tag.
        let bytes = [tag(1, 3), tag(2, 4)].concat();
        let mut r = Reader::new(&bytes).unwrap();
        let t = r.read_tag().unwrap().unwrap();
        assert_eq!(r.skip_field(t), Err(Error::BadGroup { at: 1 }));
        // A group that the message ends inside.
        let bytes = [tag(1, 3), tag(2, 0), vec![5]].concat();
        let mut r = Reader::new(&bytes).unwrap();
        let t = r.read_tag().unwrap().unwrap();
        assert_eq!(r.skip_field(t), Err(Error::BadGroup { at: 3 }));
    }

    #[test]
    fn groups_nest_up_to_the_depth_limit() {
        let deep = |n: usize| {
            let mut b = Vec::new();
            for i in 0..n {
                b.extend(tag(i as u32 + 1, 3));
            }
            for i in (0..n).rev() {
                b.extend(tag(i as u32 + 1, 4));
            }
            b
        };
        let ok = deep(MAX_DEPTH as usize);
        let mut r = Reader::new(&ok).unwrap();
        let t = r.read_tag().unwrap().unwrap();
        r.skip_field(t).unwrap();
        assert!(r.is_at_end());
        let too_deep = deep(MAX_DEPTH as usize + 1);
        let mut r = Reader::new(&too_deep).unwrap();
        let t = r.read_tag().unwrap().unwrap();
        assert!(matches!(r.skip_field(t), Err(Error::TooDeep { .. })));
    }

    #[test]
    fn messages_nest_up_to_the_depth_limit() {
        // MAX_DEPTH nested messages under the top level are read; one more is not.
        fn nest(n: usize) -> Vec<u8> {
            let mut inner = Vec::new();
            for _ in 0..n {
                let mut outer = tag(1, 2);
                outer.extend(varint(inner.len() as u64));
                outer.extend(&inner);
                inner = outer;
            }
            inner
        }
        fn walk(r: &mut Reader<'_>) -> Result<u32> {
            let mut deepest = r.depth();
            while let Some(t) = r.read_tag()? {
                let mut sub = r.read_message()?;
                assert_eq!(t.field, 1);
                deepest = deepest.max(walk(&mut sub)?);
            }
            Ok(deepest)
        }
        let ok = nest(MAX_DEPTH as usize);
        assert_eq!(walk(&mut Reader::new(&ok).unwrap()).unwrap(), MAX_DEPTH);
        let bad = nest(MAX_DEPTH as usize + 1);
        assert!(matches!(
            walk(&mut Reader::new(&bad).unwrap()),
            Err(Error::TooDeep { .. })
        ));
    }

    #[test]
    fn sub_readers_stop_at_their_message() {
        let bytes = [tag(1, 2), vec![2], tag(2, 0), vec![7], tag(3, 0), vec![9]].concat();
        let mut r = Reader::new(&bytes).unwrap();
        r.read_tag().unwrap();
        let mut sub = r.read_message().unwrap();
        assert_eq!(sub.depth(), 1);
        assert_eq!(sub.end(), 4);
        assert_eq!(sub.read_tag().unwrap().unwrap().field, 2);
        assert_eq!(sub.read_int32().unwrap(), 7);
        assert_eq!(sub.read_tag().unwrap(), None);
        // A value inside the sub-message cannot run past its end.
        let bytes = [tag(1, 2), vec![2], tag(2, 0), vec![0x80], vec![0x01]].concat();
        let mut r = Reader::new(&bytes).unwrap();
        r.read_tag().unwrap();
        let mut sub = r.read_message().unwrap();
        sub.read_tag().unwrap();
        assert_eq!(sub.read_int32(), Err(Error::Truncated { at: 3 }));
        // The parent continues after the sub-message.
        assert_eq!(r.read_int32().unwrap(), 1);
    }

    #[test]
    fn packed_payloads_keep_the_depth() {
        let bytes = [vec![3], varint(1), varint(150)].concat();
        let mut r = Reader::new(&bytes).unwrap();
        let mut p = r.read_packed().unwrap();
        assert_eq!(p.depth(), 0);
        assert_eq!(p.read_int32().unwrap(), 1);
        assert_eq!(p.read_int32().unwrap(), 150);
        assert!(p.is_at_end());
        // An element that straddles the end of the payload is truncated.
        let bytes = [vec![1], vec![0x96, 0x01]].concat();
        let mut r = Reader::new(&bytes).unwrap();
        let mut p = r.read_packed().unwrap();
        assert_eq!(p.read_int32(), Err(Error::Truncated { at: 1 }));
    }

    #[test]
    fn a_message_may_run_past_the_end_of_its_stream() {
        // Field 1 declares a message of 0x32 bytes and the stream ends after 4: like the
        // runtime, which checks a length only against the enclosing message, the reader
        // reads the message to the end of the stream, which falls between two fields.
        let bytes = [
            tag(1, 2),
            vec![0x32],
            tag(2, 0),
            vec![7],
            tag(3, 0),
            vec![9],
        ]
        .concat();
        let mut r = Reader::new(&bytes).unwrap();
        r.read_tag().unwrap();
        let mut sub = r.read_message().unwrap();
        assert_eq!(sub.end(), bytes.len());
        assert_eq!(sub.read_tag().unwrap().unwrap().field, 2);
        assert_eq!(sub.read_int32().unwrap(), 7);
        assert_eq!(sub.read_tag().unwrap().unwrap().field, 3);
        assert_eq!(sub.read_int32().unwrap(), 9);
        assert_eq!(sub.read_tag().unwrap(), None);
        // The parent ends with the stream.
        assert!(r.is_at_end());
        assert_eq!(r.read_tag().unwrap(), None);
        // A message inside it may run as far as the message declares.
        let inner = [tag(4, 2), vec![0x20], tag(5, 0), vec![1]].concat();
        let bytes = [tag(1, 2), vec![0x30], inner].concat();
        let mut r = Reader::new(&bytes).unwrap();
        r.read_tag().unwrap();
        let mut sub = r.read_message().unwrap();
        sub.read_tag().unwrap();
        let mut inner = sub.read_message().unwrap();
        assert_eq!(inner.read_tag().unwrap().unwrap().field, 5);
        assert_eq!(inner.read_int32().unwrap(), 1);
        assert!(inner.is_at_end());
    }

    #[test]
    fn what_runs_past_its_message_or_its_data_is_truncated() {
        // A message longer than the message that encloses it, even inside the stream.
        let bytes = [tag(1, 2), vec![4], tag(2, 2), vec![5], vec![0; 8]].concat();
        let mut r = Reader::new(&bytes).unwrap();
        r.read_tag().unwrap();
        let mut sub = r.read_message().unwrap();
        sub.read_tag().unwrap();
        assert_eq!(sub.read_message().unwrap_err(), Error::Truncated { at: 3 });
        // A stream that ends inside a field of a message that runs past it.
        let bytes = [tag(1, 2), vec![0x10], tag(2, 0), vec![0x80]].concat();
        let mut r = Reader::new(&bytes).unwrap();
        r.read_tag().unwrap();
        let mut sub = r.read_message().unwrap();
        sub.read_tag().unwrap();
        assert_eq!(sub.read_int32(), Err(Error::Truncated { at: 3 }));
        // Strings, byte strings and packed fields need their bytes.
        let bytes = [tag(1, 2), vec![0x10], vec![1, 2]].concat();
        let mut r = Reader::new(&bytes).unwrap();
        r.read_tag().unwrap();
        assert_eq!(r.clone().read_bytes(), Err(Error::Truncated { at: 1 }));
        assert_eq!(r.read_packed().unwrap_err(), Error::Truncated { at: 1 });
    }

    #[test]
    fn streams_are_slices_of_a_buffer_with_its_offsets() {
        let bytes = [vec![0xAA; 3], tag(1, 0), vec![5], vec![0xBB; 2]].concat();
        let mut r = Reader::stream(&bytes, 3, 5).unwrap();
        assert_eq!(r.position(), 3);
        assert_eq!(r.end(), 5);
        assert_eq!(r.read_tag().unwrap().unwrap().at, 3);
        assert_eq!(r.read_int32().unwrap(), 5);
        assert!(r.is_at_end());
        assert_eq!(
            Reader::stream(&bytes, 4, 3).unwrap_err(),
            Error::Truncated { at: 4 }
        );
        assert_eq!(
            Reader::stream(&bytes, 0, 9).unwrap_err(),
            Error::Truncated { at: 0 }
        );
        // The size limit is per stream.
        let big = vec![0u8; MAX_SIZE + 2];
        assert!(Reader::stream(&big, 1, MAX_SIZE + 1).is_ok());
        assert_eq!(
            Reader::stream(&big, 0, MAX_SIZE + 1).unwrap_err(),
            Error::TooLarge { size: MAX_SIZE + 1 }
        );
    }

    #[test]
    fn sub_readers_spend_their_parents_budget() {
        let bytes = [tag(1, 2), vec![2], tag(2, 0), vec![7]].concat();
        let mut r = Reader::new(&bytes).unwrap().with_budget(100);
        assert_eq!(r.budget(), 100);
        r.charge(10).unwrap();
        r.read_tag().unwrap();
        let mut sub = r.read_message().unwrap();
        assert_eq!(sub.budget(), 90);
        sub.charge(50).unwrap();
        r.reclaim_budget(&sub);
        assert_eq!(r.budget(), 40);
        assert_eq!(r.charge(41), Err(Error::BudgetExceeded { limit: 100 }));
        assert_eq!(r.budget(), 40);
        r.charge(40).unwrap();
        assert_eq!(r.budget(), 0);
        // Without a budget, a reader charges nothing it cannot pay.
        assert_eq!(Reader::new(&bytes).unwrap().budget(), usize::MAX);
    }

    #[test]
    fn oversized_input_is_refused() {
        let big = vec![0u8; MAX_SIZE + 1];
        assert!(matches!(
            Reader::new(&big),
            Err(Error::TooLarge { size }) if size == MAX_SIZE + 1
        ));
        assert!(Reader::new(&big[..MAX_SIZE]).is_ok());
    }
}
