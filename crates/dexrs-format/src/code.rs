//! `code_item`: a method body with its tries and catch handlers.

use std::fmt;

use crate::bytes::{Cursor, array, off, slice, uleb128};
use crate::error::{Error, Result};
use crate::ids::{CodeUnit, Offset, TypeIdx};

/// Size of the fixed part of a `code_item`.
pub const CODE_HEADER_SIZE: usize = 16;
/// Size of one `try_item`.
pub const TRY_ITEM_SIZE: usize = 8;
/// The most typed catches one `encoded_catch_handler` may hold; ART's
/// verifier rejects a larger `size`.
pub const MAX_CATCHES: u32 = 0x1_0000;

/// A `code_item`.
///
/// `insns` is exactly `2 * insns_size` bytes of little-endian code units; it
/// is not 2-byte aligned, so it is a byte slice, never a `&[u16]`.
#[derive(Clone, Copy)]
pub struct Code<'a> {
    /// Number of registers the method uses.
    pub registers_size: u16,
    /// Number of registers holding incoming arguments.
    pub ins_size: u16,
    /// Number of registers needed for outgoing arguments.
    pub outs_size: u16,
    /// Offset of the `debug_info_item`, or `None`.
    pub debug_info_off: Option<Offset>,
    /// The instructions: `2 * insns_size` bytes of code units.
    pub insns: &'a [u8],
    tries: &'a [u8],
    tries_at: Offset,
    handlers: CatchHandlerList<'a>,
    at: Offset,
}

impl<'a> Code<'a> {
    /// Parses the code item at `at` in `file`.
    pub fn parse(file: &'a [u8], at: Offset) -> Result<Self> {
        let h = array::<CODE_HEADER_SIZE>(file, at.as_usize())?;
        let registers_size = u16::from_le_bytes([h[0], h[1]]);
        let ins_size = u16::from_le_bytes([h[2], h[3]]);
        let outs_size = u16::from_le_bytes([h[4], h[5]]);
        let tries_size = u16::from_le_bytes([h[6], h[7]]);
        let debug_info_off = Offset(u32::from_le_bytes([h[8], h[9], h[10], h[11]])).non_zero();
        let insns_size = u32::from_le_bytes([h[12], h[13], h[14], h[15]]);
        let insns_len = (insns_size as usize)
            .checked_mul(2)
            .ok_or(Error::Malformed {
                at,
                what: "insns_size overflows",
            })?;
        let insns_at = at.as_usize() + CODE_HEADER_SIZE;
        let insns = slice(file, insns_at, insns_len)?;
        let mut pos = insns_at + insns_len;
        let (tries, tries_at, handlers) = if tries_size == 0 {
            (&[][..], Offset(0), CatchHandlerList::empty())
        } else {
            if insns_size % 2 == 1 {
                // Padding that aligns the tries to four bytes.
                pos += 2;
            }
            let tries = slice(file, pos, tries_size as usize * TRY_ITEM_SIZE)?;
            let tries_at = off(pos);
            pos += tries.len();
            let handlers = CatchHandlerList::parse(file, off(pos))?;
            (tries, tries_at, handlers)
        };
        Ok(Self {
            registers_size,
            ins_size,
            outs_size,
            debug_info_off,
            insns,
            tries,
            tries_at,
            handlers,
            at,
        })
    }

    /// Where the item starts.
    #[must_use]
    pub const fn offset(&self) -> Offset {
        self.at
    }

    /// `insns_size`: the number of 16-bit code units.
    #[must_use]
    pub fn insns_size(&self) -> u32 {
        u32::try_from(self.insns.len() / 2).unwrap_or(u32::MAX)
    }

    /// `tries_size`.
    #[must_use]
    pub fn tries_size(&self) -> u16 {
        u16::try_from(self.tries.len() / TRY_ITEM_SIZE).unwrap_or(u16::MAX)
    }

    /// Where the `tries` start, or zero when there are none.
    #[must_use]
    pub const fn tries_offset(&self) -> Offset {
        self.tries_at
    }

    /// Iterates over the `try_item`s.
    #[must_use]
    pub fn tries(&self) -> Tries<'a> {
        Tries {
            chunks: self.tries.chunks_exact(TRY_ITEM_SIZE),
        }
    }

    /// `try_item` number `i`, or `None` past the end.
    #[must_use]
    pub fn try_at(&self, i: u16) -> Option<Try> {
        let start = (i as usize).checked_mul(TRY_ITEM_SIZE)?;
        self.tries
            .get(start..)?
            .first_chunk::<TRY_ITEM_SIZE>()
            .map(|c| Try::parse(*c))
    }

    /// The `encoded_catch_handler_list`; empty when there are no tries.
    #[must_use]
    pub const fn catch_handlers(&self) -> CatchHandlerList<'a> {
        self.handlers
    }
}

impl fmt::Debug for Code<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Code")
            .field("at", &self.at)
            .field("registers_size", &self.registers_size)
            .field("ins_size", &self.ins_size)
            .field("outs_size", &self.outs_size)
            .field("debug_info_off", &self.debug_info_off)
            .field("insns_size", &self.insns_size())
            .field("tries_size", &self.tries_size())
            .field("catch_handlers", &self.handlers.len())
            .finish()
    }
}

/// A `try_item`: a range of code units covered by a catch handler.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Try {
    /// First code unit covered.
    pub start: CodeUnit,
    /// Number of code units covered.
    pub insn_count: u16,
    /// Offset of the handler from the start of the
    /// `encoded_catch_handler_list`.
    pub handler_off: u16,
}

impl Try {
    fn parse(r: [u8; TRY_ITEM_SIZE]) -> Self {
        Self {
            start: CodeUnit(u32::from_le_bytes([r[0], r[1], r[2], r[3]])),
            insn_count: u16::from_le_bytes([r[4], r[5]]),
            handler_off: u16::from_le_bytes([r[6], r[7]]),
        }
    }

    /// The first code unit after the range, or `None` on overflow.
    #[must_use]
    pub const fn end(&self) -> Option<CodeUnit> {
        self.start.checked_add(self.insn_count as u32)
    }

    /// Whether `unit` lies inside the range.
    #[must_use]
    pub fn contains(&self, unit: CodeUnit) -> bool {
        unit >= self.start && self.end().is_some_and(|e| unit < e)
    }
}

/// Iterator over the `try_item`s of a [`Code`].
#[derive(Clone)]
pub struct Tries<'a> {
    chunks: std::slice::ChunksExact<'a, u8>,
}

impl Iterator for Tries<'_> {
    type Item = Try;

    fn next(&mut self) -> Option<Try> {
        self.chunks
            .next()?
            .first_chunk::<TRY_ITEM_SIZE>()
            .map(|c| Try::parse(*c))
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.chunks.size_hint()
    }
}

impl ExactSizeIterator for Tries<'_> {}

impl std::iter::FusedIterator for Tries<'_> {}

impl fmt::Debug for Tries<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.clone()).finish()
    }
}

/// An `encoded_catch_handler_list`.
#[derive(Clone, Copy)]
pub struct CatchHandlerList<'a> {
    file: &'a [u8],
    at: Offset,
    len: u32,
    first: usize,
}

impl<'a> CatchHandlerList<'a> {
    /// A list with no handlers.
    #[must_use]
    pub const fn empty() -> Self {
        Self {
            file: &[],
            at: Offset(0),
            len: 0,
            first: 0,
        }
    }

    /// Parses the list header (its ULEB128 `size`) at `at` in `file`. The
    /// handlers themselves are parsed on access.
    pub fn parse(file: &'a [u8], at: Offset) -> Result<Self> {
        let (len, n) = uleb128(file, at.as_usize())?;
        Ok(Self {
            file,
            at,
            len,
            first: at.as_usize() + n,
        })
    }

    /// Where the list starts, or zero for [`empty`](Self::empty).
    #[must_use]
    pub const fn offset(&self) -> Offset {
        self.at
    }

    /// The declared number of handlers.
    #[must_use]
    pub const fn len(&self) -> u32 {
        self.len
    }

    /// Whether there are no handlers.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// The handler that a `try_item.handler_off` names.
    pub fn handler(&self, handler_off: u16) -> Result<CatchHandler<'a>> {
        CatchHandler::parse(self.file, off(self.at.as_usize() + handler_off as usize))
    }

    /// Iterates over the handlers in file order.
    #[must_use]
    pub fn iter(&self) -> CatchHandlers<'a> {
        CatchHandlers {
            file: self.file,
            pos: self.first,
            remaining: self.len,
        }
    }
}

impl fmt::Debug for CatchHandlerList<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CatchHandlerList")
            .field("at", &self.at)
            .field("len", &self.len)
            .finish()
    }
}

impl<'a> IntoIterator for &CatchHandlerList<'a> {
    type Item = Result<CatchHandler<'a>>;
    type IntoIter = CatchHandlers<'a>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

/// Iterator over the handlers of a [`CatchHandlerList`].
#[derive(Clone)]
pub struct CatchHandlers<'a> {
    file: &'a [u8],
    pos: usize,
    remaining: u32,
}

impl<'a> Iterator for CatchHandlers<'a> {
    type Item = Result<CatchHandler<'a>>;

    fn next(&mut self) -> Option<Result<CatchHandler<'a>>> {
        if self.remaining == 0 {
            return None;
        }
        let item = CatchHandler::parse(self.file, off(self.pos));
        match &item {
            Ok(h) => {
                self.pos = h.end;
                self.remaining -= 1;
            }
            Err(_) => self.remaining = 0,
        }
        Some(item)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        (0, Some(self.remaining as usize))
    }
}

impl std::iter::FusedIterator for CatchHandlers<'_> {}

impl fmt::Debug for CatchHandlers<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CatchHandlers")
            .field("at", &off(self.pos))
            .field("remaining", &self.remaining)
            .finish()
    }
}

/// An `encoded_catch_handler`: typed catches and an optional catch-all.
#[derive(Clone, Copy)]
pub struct CatchHandler<'a> {
    file: &'a [u8],
    at: Offset,
    catches_at: usize,
    catch_count: u32,
    catch_all: Option<CodeUnit>,
    end: usize,
}

impl<'a> CatchHandler<'a> {
    /// Parses and validates the handler at `at` in `file`. More than
    /// [`MAX_CATCHES`] typed catches is [`Error::Malformed`], checked before
    /// any catch is read, as ART's verifier checks it.
    pub fn parse(file: &'a [u8], at: Offset) -> Result<Self> {
        let mut c = Cursor::new(file, at.as_usize());
        let size = c.sleb128()?;
        let catch_count = size.unsigned_abs();
        if catch_count > MAX_CATCHES {
            return Err(Error::Malformed {
                at,
                what: "catch handler with more than 65536 catches",
            });
        }
        let catches_at = c.pos();
        for _ in 0..catch_count {
            c.uleb128()?;
            c.uleb128()?;
        }
        let catch_all = if size <= 0 {
            Some(CodeUnit(c.uleb128()?))
        } else {
            None
        };
        Ok(Self {
            file,
            at,
            catches_at,
            catch_count,
            catch_all,
            end: c.pos(),
        })
    }

    /// Where the handler starts.
    #[must_use]
    pub const fn offset(&self) -> Offset {
        self.at
    }

    /// Size of the handler in bytes.
    #[must_use]
    pub const fn byte_len(&self) -> usize {
        self.end - self.at.as_usize()
    }

    /// Number of typed catches.
    #[must_use]
    pub const fn len(&self) -> u32 {
        self.catch_count
    }

    /// Whether there are no typed catches.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.catch_count == 0
    }

    /// The catch-all handler address, if any.
    #[must_use]
    pub const fn catch_all(&self) -> Option<CodeUnit> {
        self.catch_all
    }

    /// The typed catches as `(exception type, handler address)`, in order.
    #[must_use]
    pub fn catches(&self) -> Catches<'a> {
        Catches {
            file: self.file,
            pos: self.catches_at,
            remaining: self.catch_count,
        }
    }
}

impl fmt::Debug for CatchHandler<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CatchHandler")
            .field("at", &self.at)
            .field("catches", &self.catches())
            .field("catch_all", &self.catch_all)
            .finish()
    }
}

/// Iterator over the typed catches of a [`CatchHandler`].
#[derive(Clone)]
pub struct Catches<'a> {
    file: &'a [u8],
    pos: usize,
    remaining: u32,
}

impl Iterator for Catches<'_> {
    type Item = (TypeIdx, CodeUnit);

    fn next(&mut self) -> Option<(TypeIdx, CodeUnit)> {
        if self.remaining == 0 {
            return None;
        }
        // The handler was validated when parsed, so these reads succeed.
        let (type_idx, n) = uleb128(self.file, self.pos).ok()?;
        let (addr, m) = uleb128(self.file, self.pos + n).ok()?;
        self.pos += n + m;
        self.remaining -= 1;
        Some((TypeIdx(type_idx), CodeUnit(addr)))
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        (self.remaining as usize, Some(self.remaining as usize))
    }
}

impl ExactSizeIterator for Catches<'_> {}

impl std::iter::FusedIterator for Catches<'_> {}

impl fmt::Debug for Catches<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.clone()).finish()
    }
}

/// Builds a `code_item` for tests.
#[cfg(test)]
pub(crate) struct CodeBuilder {
    pub registers: u16,
    pub ins: u16,
    pub outs: u16,
    pub debug_info_off: u32,
    pub insns: Vec<u16>,
    /// `(start, count, handler_off)`.
    pub tries: Vec<(u32, u16, u16)>,
    /// Raw `encoded_catch_handler_list` bytes.
    pub handlers: Vec<u8>,
}

#[cfg(test)]
impl CodeBuilder {
    pub(crate) fn bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend(self.registers.to_le_bytes());
        out.extend(self.ins.to_le_bytes());
        out.extend(self.outs.to_le_bytes());
        out.extend((self.tries.len() as u16).to_le_bytes());
        out.extend(self.debug_info_off.to_le_bytes());
        out.extend((self.insns.len() as u32).to_le_bytes());
        for u in &self.insns {
            out.extend(u.to_le_bytes());
        }
        if !self.tries.is_empty() {
            if self.insns.len() % 2 == 1 {
                out.extend([0, 0]);
            }
            for &(start, count, off) in &self.tries {
                out.extend(start.to_le_bytes());
                out.extend(count.to_le_bytes());
                out.extend(off.to_le_bytes());
            }
            out.extend(&self.handlers);
        }
        out
    }
}

/// Encodes an `encoded_catch_handler` for tests.
#[cfg(test)]
pub(crate) fn handler_bytes(catches: &[(u32, u32)], catch_all: Option<u32>) -> Vec<u8> {
    use crate::bytes::{encode_sleb128, encode_uleb128};
    let mut out = Vec::new();
    let n = catches.len() as i32;
    encode_sleb128(if catch_all.is_some() { -n } else { n }, &mut out);
    for &(t, a) in catches {
        encode_uleb128(t, &mut out);
        encode_uleb128(a, &mut out);
    }
    if let Some(a) = catch_all {
        encode_uleb128(a, &mut out);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> CodeBuilder {
        let mut handlers = vec![2u8]; // two handlers
        handlers.extend(handler_bytes(&[(3, 4)], Some(5)));
        handlers.extend(handler_bytes(&[(6, 7), (8, 9)], None));
        CodeBuilder {
            registers: 4,
            ins: 1,
            outs: 2,
            debug_info_off: 0x1234,
            insns: vec![0x0012, 0x0E00, 0x0001],
            // Handler offsets count from the list's size byte: the first
            // handler is at 1 and is 4 bytes long.
            tries: vec![(0, 2, 1), (2, 1, 5)],
            handlers,
        }
    }

    #[test]
    fn parses_a_code_item_with_padding_tries_and_handlers() {
        let mut file = vec![0u8; 8];
        file.extend(sample().bytes());
        let code = Code::parse(&file, Offset(8)).unwrap();
        assert_eq!(code.offset(), Offset(8));
        assert_eq!(code.registers_size, 4);
        assert_eq!(code.ins_size, 1);
        assert_eq!(code.outs_size, 2);
        assert_eq!(code.debug_info_off, Some(Offset(0x1234)));
        assert_eq!(code.insns, [0x12, 0x00, 0x00, 0x0E, 0x01, 0x00]);
        assert_eq!(code.insns_size(), 3);
        assert_eq!(code.tries_size(), 2);
        assert_eq!(code.tries_offset(), Offset(8 + 16 + 6 + 2));
        let tries: Vec<Try> = code.tries().collect();
        assert_eq!(
            tries[0],
            Try {
                start: CodeUnit(0),
                insn_count: 2,
                handler_off: 1
            }
        );
        assert_eq!(
            tries[1],
            Try {
                start: CodeUnit(2),
                insn_count: 1,
                handler_off: 5
            }
        );
        assert_eq!(code.try_at(1), Some(tries[1]));
        assert_eq!(code.try_at(2), None);
        assert_eq!(code.tries().len(), 2);
        assert!(tries[0].contains(CodeUnit(1)));
        assert!(!tries[0].contains(CodeUnit(2)));
        assert_eq!(tries[1].end(), Some(CodeUnit(3)));

        let list = code.catch_handlers();
        assert_eq!(list.len(), 2);
        assert!(!list.is_empty());
        assert_eq!(list.offset(), Offset(8 + 16 + 6 + 2 + 16));
        let h0 = list.handler(1).unwrap();
        assert_eq!(h0.offset(), list.offset().checked_add(1).unwrap());
        assert_eq!(h0.len(), 1);
        assert_eq!(
            h0.catches().collect::<Vec<_>>(),
            [(TypeIdx(3), CodeUnit(4))]
        );
        assert_eq!(h0.catch_all(), Some(CodeUnit(5)));
        assert_eq!(h0.byte_len(), 4);
        assert_eq!(
            format!("{h0:?}"),
            format!(
                "CatchHandler {{ at: {:?}, catches: [(TypeIdx(3), CodeUnit(0x0004))], \
                 catch_all: Some(CodeUnit(0x0005)) }}",
                h0.offset()
            )
        );
        assert_eq!(
            format!("{list:?}"),
            format!("CatchHandlerList {{ at: {:?}, len: 2 }}", list.offset())
        );
        assert!(format!("{:?}", list.iter()).starts_with("CatchHandlers { at: "));
        assert!(format!("{:?}", code.tries()).starts_with("[Try { start: CodeUnit(0x0000)"));
        let h1 = list.handler(5).unwrap();
        assert_eq!(
            h1.catches().collect::<Vec<_>>(),
            [(TypeIdx(6), CodeUnit(7)), (TypeIdx(8), CodeUnit(9))]
        );
        assert_eq!(h1.catch_all(), None);
        assert_eq!(h1.catches().len(), 2);
        let all: Vec<CatchHandler<'_>> = list.iter().map(Result::unwrap).collect();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].offset(), h0.offset());
        assert_eq!(all[1].offset(), h1.offset());
        assert!(format!("{code:?}").contains("insns_size: 3"));
    }

    #[test]
    fn code_without_tries_has_no_padding_or_handlers() {
        let b = CodeBuilder {
            registers: 1,
            ins: 0,
            outs: 0,
            debug_info_off: 0,
            insns: vec![0x000E],
            tries: vec![],
            handlers: vec![],
        };
        let bytes = b.bytes();
        assert_eq!(bytes.len(), 18);
        let code = Code::parse(&bytes, Offset(0)).unwrap();
        assert_eq!(code.debug_info_off, None);
        assert_eq!(code.tries_size(), 0);
        assert_eq!(code.tries().next(), None);
        assert_eq!(code.try_at(0), None);
        assert!(code.catch_handlers().is_empty());
        assert!(code.catch_handlers().iter().next().is_none());
        assert!(code.catch_handlers().handler(0).is_err());
        let empty = CodeBuilder { insns: vec![], ..b };
        let empty_bytes = empty.bytes();
        let code = Code::parse(&empty_bytes, Offset(0)).unwrap();
        assert_eq!(code.insns_size(), 0);
        assert!(code.insns.is_empty());
    }

    #[test]
    fn truncation_at_every_boundary_is_an_error() {
        let bytes = sample().bytes();
        // Up to and including the handler list's size byte, parsing fails.
        let handlers_start = bytes.len() - sample().handlers.len();
        for cut in 0..=handlers_start {
            let err = Code::parse(&bytes[..cut], Offset(0)).unwrap_err();
            assert!(
                matches!(err, Error::Truncated { .. }),
                "cut at {cut}: {err}"
            );
        }
        // Inside the handlers the item parses, but walking the handlers fails.
        for cut in handlers_start + 1..bytes.len() {
            let code = Code::parse(&bytes[..cut], Offset(0))
                .unwrap_or_else(|e| panic!("cut at {cut}: {e}"));
            let failed = code.catch_handlers().iter().any(|h| h.is_err());
            assert!(failed, "cut at {cut}: handlers parsed");
        }
        assert!(Code::parse(&bytes, Offset(0)).is_ok());
        // Misaligned by one byte, the header reads a huge insns_size and fails
        // at the instructions, never allocating.
        assert!(matches!(
            Code::parse(&bytes, Offset(1)),
            Err(Error::Truncated {
                at: Offset(17),
                need
            }) if need > bytes.len()
        ));
    }

    #[test]
    fn hostile_sizes_are_errors() {
        let mut bytes = sample().bytes();
        bytes[12..16].copy_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
        assert_eq!(
            Code::parse(&bytes, Offset(0)).map(|_| ()),
            Err(Error::Truncated {
                at: Offset(16),
                need: 0xFFFF_FFFF * 2
            })
        );
        let mut bytes = sample().bytes();
        bytes[6..8].copy_from_slice(&0xFFFFu16.to_le_bytes());
        assert!(matches!(
            Code::parse(&bytes, Offset(0)),
            Err(Error::Truncated { .. })
        ));
    }

    #[test]
    fn handlers_are_validated_on_access() {
        let truncated = [0x7F, 0x01];
        assert_eq!(
            CatchHandler::parse(&truncated, Offset(0)).map(|_| ()),
            Err(Error::Truncated {
                at: Offset(2),
                need: 1
            })
        );
        let only_catch_all = handler_bytes(&[], Some(9));
        let h = CatchHandler::parse(&only_catch_all, Offset(0)).unwrap();
        assert!(h.is_empty());
        assert_eq!(h.catch_all(), Some(CodeUnit(9)));
        assert_eq!(h.catches().next(), None);
        // A catch count above the bound is rejected before any catch is
        // read, so a hostile count costs nothing; one within it runs into
        // the end of the input.
        let huge = [0x80, 0x80, 0x80, 0x80, 0x78];
        assert_eq!(
            CatchHandler::parse(&huge, Offset(0)).map(|_| ()),
            Err(Error::Malformed {
                at: Offset(0),
                what: "catch handler with more than 65536 catches"
            })
        );
        for size in [-65537, 65537] {
            let mut bytes = Vec::new();
            crate::bytes::encode_sleb128(size, &mut bytes);
            assert!(
                matches!(
                    CatchHandler::parse(&bytes, Offset(0)),
                    Err(Error::Malformed { .. })
                ),
                "{size}"
            );
        }
        for size in [-65536, 65536] {
            let mut bytes = Vec::new();
            crate::bytes::encode_sleb128(size, &mut bytes);
            bytes.extend([1, 1]);
            assert!(
                matches!(
                    CatchHandler::parse(&bytes, Offset(0)),
                    Err(Error::Truncated { .. })
                ),
                "{size}"
            );
        }
        let mut list_bytes = vec![3u8];
        list_bytes.extend(handler_bytes(&[(1, 1)], None));
        list_bytes.extend([0x7F]);
        let list = CatchHandlerList::parse(&list_bytes, Offset(0)).unwrap();
        assert_eq!(list.len(), 3);
        let mut it = list.iter();
        assert!(it.next().unwrap().is_ok());
        assert!(it.next().unwrap().is_err());
        assert!(it.next().is_none(), "iteration stops after an error");
        assert_eq!(
            CatchHandlerList::parse(&[], Offset(0)).map(|_| ()),
            Err(Error::Truncated {
                at: Offset(0),
                need: 1
            })
        );
    }
}
