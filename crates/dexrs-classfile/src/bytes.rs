//! A bounded big-endian reader over the bytes of a class file.
//!
//! A [`Reader`] holds the whole file and a window `pos..end` of it, so every
//! error carries an absolute position. The window of the top-level reader is
//! the whole file and running past it is [`Error::Truncated`]; the window of
//! an attribute's reader is the attribute's declared content and running
//! past it is [`Error::AttributeOverrun`].

use crate::error::{ClassOffset, Error, Result};

/// A cursor over `bytes[pos..end]`.
#[derive(Debug, Clone)]
pub(crate) struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
    end: usize,
    /// The attribute whose content this reader covers, or `None` for the
    /// whole file.
    within: Option<&'static str>,
}

impl<'a> Reader<'a> {
    /// A reader over the whole of `bytes`.
    pub(crate) const fn new(bytes: &'a [u8]) -> Self {
        Self {
            bytes,
            pos: 0,
            end: bytes.len(),
            within: None,
        }
    }

    /// A reader over `bytes[start..start + len]`, the content of the `name`
    /// attribute. The caller has checked that the range lies inside the
    /// file.
    pub(crate) const fn attribute(
        bytes: &'a [u8],
        start: usize,
        end: usize,
        name: &'static str,
    ) -> Self {
        Self {
            bytes,
            pos: start,
            end,
            within: Some(name),
        }
    }

    /// The current position.
    #[inline]
    pub(crate) const fn pos(&self) -> usize {
        self.pos
    }

    /// How many bytes are left in the window.
    #[inline]
    pub(crate) const fn remaining(&self) -> usize {
        self.end.saturating_sub(self.pos)
    }

    /// The whole file.
    #[inline]
    pub(crate) const fn file(&self) -> &'a [u8] {
        self.bytes
    }

    /// The error for a read of `need` bytes at the current position that
    /// passes the end of the window.
    fn overrun(&self, need: usize) -> Error {
        let at = ClassOffset::saturating_from(self.pos);
        match self.within {
            None => Error::Truncated { at, need },
            Some(name) => Error::AttributeOverrun {
                name,
                at,
                need,
                end: ClassOffset::saturating_from(self.end),
            },
        }
    }

    /// Requires at least `need` bytes to be left in the window, without
    /// reading them: the same error a read of `need` bytes here would give.
    #[inline]
    pub(crate) fn require(&self, need: usize) -> Result<()> {
        if need > self.remaining() {
            return Err(self.overrun(need));
        }
        Ok(())
    }

    /// The next `n` bytes.
    #[inline]
    pub(crate) fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        if n > self.remaining() {
            return Err(self.overrun(n));
        }
        let start = self.pos;
        let out = start
            .checked_add(n)
            .and_then(|end| self.bytes.get(start..end))
            .ok_or_else(|| self.overrun(n))?;
        self.pos = start + n;
        Ok(out)
    }

    /// The next `N` bytes as an array.
    #[inline]
    fn array<const N: usize>(&mut self) -> Result<[u8; N]> {
        let s = self.take(N)?;
        s.first_chunk::<N>().copied().ok_or_else(|| self.overrun(N))
    }

    /// The next byte.
    #[inline]
    pub(crate) fn u8(&mut self) -> Result<u8> {
        Ok(self.array::<1>()?[0])
    }

    /// The next big-endian `u16`.
    #[inline]
    pub(crate) fn u16(&mut self) -> Result<u16> {
        self.array::<2>().map(u16::from_be_bytes)
    }

    /// The next big-endian `u32`.
    #[inline]
    pub(crate) fn u32(&mut self) -> Result<u32> {
        self.array::<4>().map(u32::from_be_bytes)
    }

    /// Requires the window to be used up: an attribute whose content ends
    /// before its declared length is [`Error::AttributeUnderrun`], a file
    /// with bytes after its last attribute is [`Error::TrailingBytes`].
    pub(crate) fn finish(&self) -> Result<()> {
        if self.pos >= self.end {
            return Ok(());
        }
        let at = ClassOffset::saturating_from(self.pos);
        Err(match self.within {
            None => Error::TrailingBytes {
                at,
                count: self.end - self.pos,
            },
            Some(name) => Error::AttributeUnderrun {
                name,
                at,
                end: ClassOffset::saturating_from(self.end),
            },
        })
    }
}

/// The capacity to reserve for `count` records of at least `min_size` bytes
/// each that must fit in `remaining` bytes: never more records than the
/// bytes can hold, so a hostile count allocates no more than the input
/// justifies.
#[inline]
pub(crate) fn bounded_capacity(count: usize, remaining: usize, min_size: usize) -> usize {
    count.min(remaining / min_size.max(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_big_endian_and_tracks_position() {
        let bytes = [0xCA, 0xFE, 0xBA, 0xBE, 0x00, 0x01, 0x7F];
        let mut r = Reader::new(&bytes);
        assert_eq!(r.u32().unwrap(), 0xCAFE_BABE);
        assert_eq!(r.u16().unwrap(), 1);
        assert_eq!(r.pos(), 6);
        assert_eq!(r.u8().unwrap(), 0x7F);
        assert_eq!(r.remaining(), 0);
        r.finish().unwrap();
    }

    #[test]
    fn running_past_the_file_is_truncated() {
        let bytes = [1, 2, 3];
        let mut r = Reader::new(&bytes);
        r.u8().unwrap();
        assert_eq!(
            r.u32(),
            Err(Error::Truncated {
                at: ClassOffset(1),
                need: 4
            })
        );
        // A failed read does not move the cursor.
        assert_eq!(r.u16().unwrap(), 0x0203);
        assert_eq!(
            r.take(usize::MAX),
            Err(Error::Truncated {
                at: ClassOffset(3),
                need: usize::MAX
            })
        );
    }

    #[test]
    fn running_past_an_attribute_is_an_overrun() {
        let bytes = [0, 0, 0, 0, 0, 0];
        let mut r = Reader::attribute(&bytes, 2, 3, "Signature");
        assert_eq!(
            r.u16(),
            Err(Error::AttributeOverrun {
                name: "Signature",
                at: ClassOffset(2),
                need: 2,
                end: ClassOffset(3)
            })
        );
        assert_eq!(
            r.finish(),
            Err(Error::AttributeUnderrun {
                name: "Signature",
                at: ClassOffset(2),
                end: ClassOffset(3)
            })
        );
        r.u8().unwrap();
        r.finish().unwrap();
    }

    #[test]
    fn require_checks_without_reading() {
        let bytes = [0, 0, 0, 0, 0, 0];
        let r = Reader::attribute(&bytes, 1, 4, "Record");
        r.require(3).unwrap();
        assert_eq!(r.pos(), 1);
        assert_eq!(
            r.require(4),
            Err(Error::AttributeOverrun {
                name: "Record",
                at: ClassOffset(1),
                need: 4,
                end: ClassOffset(4)
            })
        );
        assert_eq!(
            Reader::new(&bytes).require(usize::MAX),
            Err(Error::Truncated {
                at: ClassOffset(0),
                need: usize::MAX
            })
        );
    }

    #[test]
    fn trailing_bytes_are_reported() {
        let bytes = [0, 0, 9];
        let mut r = Reader::new(&bytes);
        r.u16().unwrap();
        assert_eq!(
            r.finish(),
            Err(Error::TrailingBytes {
                at: ClassOffset(2),
                count: 1
            })
        );
    }

    #[test]
    fn capacity_never_exceeds_what_the_bytes_hold() {
        assert_eq!(bounded_capacity(65_535, 16, 8), 2);
        assert_eq!(bounded_capacity(3, 1000, 8), 3);
        assert_eq!(bounded_capacity(10, 10, 0), 10);
        assert_eq!(bounded_capacity(10, 0, 3), 0);
    }
}
