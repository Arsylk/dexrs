//! Linear sweep over the instructions of a code item.

use crate::error::{Error, Result};
use crate::insn::{CodeUnit, Insn, decode};

/// An iterator over the instructions of a code item from its first code unit, see
/// [`insns`].
#[derive(Debug, Clone)]
pub struct Insns<'a> {
    code: &'a [u8],
    at: CodeUnit,
    done: bool,
}

impl<'a> Insns<'a> {
    /// The position of the next instruction to be yielded.
    pub const fn position(&self) -> CodeUnit {
        self.at
    }

    /// The code being iterated.
    pub const fn code(&self) -> &'a [u8] {
        self.code
    }
}

impl Iterator for Insns<'_> {
    type Item = Result<Insn>;

    fn next(&mut self) -> Option<Result<Insn>> {
        if self.done {
            return None;
        }
        let Some(off) = self.at.byte_offset() else {
            self.done = true;
            return None;
        };
        if off.checked_add(2).is_none_or(|end| end > self.code.len()) {
            self.done = true;
            // A lone trailing byte is not a code unit and must not go unnoticed. It is the
            // first byte of code unit `self.at`, which is `len / 2`.
            return (off < self.code.len()).then_some(Err(Error::OddLength {
                at: self.at,
                bytes: self.code.len(),
            }));
        }
        match decode(self.code, self.at) {
            Ok(insn) => {
                match insn.next() {
                    Some(next) => self.at = next,
                    None => self.done = true,
                }
                Some(Ok(insn))
            }
            Err(e) => {
                self.done = true;
                Some(Err(e))
            }
        }
    }
}

impl core::iter::FusedIterator for Insns<'_> {}

/// Walks the instructions of `code` from its first code unit to its end, payload
/// pseudo-instructions included so that callers see where they are.
///
/// Decoding stops at the first error, which is yielded as the last item. The sweep is
/// linear: it follows instruction sizes, not control flow, so it also walks through
/// unreachable code.
pub fn insns(code: &[u8]) -> Insns<'_> {
    Insns {
        code,
        at: CodeUnit(0),
        done: false,
    }
}

/// Like [`insns`] but skips the payload pseudo-instructions, yielding real instructions
/// only. Errors are still yielded.
pub fn real_insns(code: &[u8]) -> impl Iterator<Item = Result<Insn>> + '_ {
    insns(code).filter(|item| !matches!(item, Ok(insn) if insn.is_payload()))
}

#[cfg(test)]
mod tests {
    // Tests: a failure to decode hand-built input is a test failure, so panicking is right.
    #![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

    use super::*;
    use crate::opcode::Opcode;
    use std::vec::Vec;

    #[test]
    fn empty_code_yields_nothing() {
        assert_eq!(insns(&[]).count(), 0);
        assert_eq!(real_insns(&[]).count(), 0);
    }

    #[test]
    fn odd_trailing_byte_is_reported_once() {
        let code = [0x0e, 0x00, 0x12];
        let items: Vec<_> = insns(&code).collect();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].as_ref().unwrap().opcode(), Opcode::ReturnVoid);
        assert_eq!(
            items[1],
            Err(Error::OddLength {
                at: CodeUnit(1),
                bytes: 3
            })
        );
        assert_eq!(items[1].unwrap_err().at(), Some(CodeUnit(1)));
        assert_eq!(
            insns(&[0x12]).collect::<Vec<_>>(),
            [Err(Error::OddLength {
                at: CodeUnit(0),
                bytes: 1
            })]
        );
        // After a two-unit instruction the stray byte is the start of code unit 2.
        let code = [0x13, 0x00, 0x05, 0x00, 0xff];
        let items: Vec<_> = insns(&code).collect();
        assert_eq!(items.len(), 2);
        assert_eq!(
            items[1],
            Err(Error::OddLength {
                at: CodeUnit(2),
                bytes: 5
            })
        );
    }

    #[test]
    fn stops_after_the_first_error() {
        // return-void, then a truncated const/16
        let code = [0x0e, 0x00, 0x13, 0x00];
        let items: Vec<_> = insns(&code).collect();
        assert_eq!(items.len(), 2);
        assert_eq!(
            items[1],
            Err(Error::Truncated {
                at: CodeUnit(1),
                need: 2,
                have: 1
            })
        );
        let mut it = insns(&code);
        assert_eq!(it.position(), CodeUnit(0));
        it.next();
        assert_eq!(it.position(), CodeUnit(1));
        it.next();
        assert!(it.next().is_none());
        assert!(it.next().is_none());
        assert_eq!(it.code(), &code);
    }
}
