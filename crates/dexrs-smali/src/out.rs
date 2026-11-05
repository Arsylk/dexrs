//! The text sink of the printer: baksmali's `IndentingWriter`, together
//! with the commented-out blocks its `CommentingIndentingWriter` writes.
//!
//! Indentation is written lazily, when the first character of a line
//! arrives, so empty lines stay empty. Inside a commented-out block every
//! non-empty line starts with the enclosing indentation, then `# `, then
//! the block's own indentation, which [`Out::indent`] and
//! [`Out::deindent`] move while the block is open. Blocks nest: a
//! duplicate method that baksmali comments out can hold a payload that it
//! comments out again.

use std::fmt;

/// How many levels the sink tracks: the plain text and three commented-out
/// blocks. baksmali nests at most two.
const LEVELS: usize = 4;

/// Spaces written in chunks of this string.
const SPACES: &str = "                                                                ";

/// The sink every part of the printer writes to.
pub(crate) struct Out<'w> {
    w: &'w mut dyn fmt::Write,
    /// The indentation of each open level; level 0 is the plain text.
    indents: [u16; LEVELS],
    /// The innermost open level.
    depth: usize,
    /// Commented-out blocks opened beyond [`LEVELS`], which share the
    /// innermost level.
    overflow: usize,
    /// Whether nothing has been written on the current line yet.
    bol: bool,
}

impl<'w> Out<'w> {
    /// A sink over `w`, at the start of a line with no indentation.
    pub(crate) fn new(w: &'w mut dyn fmt::Write) -> Self {
        Self {
            w,
            indents: [0; LEVELS],
            depth: 0,
            overflow: 0,
            bol: true,
        }
    }

    /// Moves the indentation of the innermost level right by `n`.
    pub(crate) fn indent(&mut self, n: u16) {
        if let Some(level) = self.indents.get_mut(self.depth) {
            *level = level.saturating_add(n);
        }
    }

    /// Moves the indentation of the innermost level left by `n`, never past
    /// the start of the level.
    pub(crate) fn deindent(&mut self, n: u16) {
        if let Some(level) = self.indents.get_mut(self.depth) {
            *level = level.saturating_sub(n);
        }
    }

    /// Opens a commented-out block. It should start at the beginning of a
    /// line, as baksmali's do.
    pub(crate) fn begin_comment(&mut self) {
        if self.depth + 1 < LEVELS {
            self.depth += 1;
            if let Some(level) = self.indents.get_mut(self.depth) {
                *level = 0;
            }
        } else {
            self.overflow += 1;
        }
    }

    /// Closes the innermost commented-out block.
    pub(crate) fn end_comment(&mut self) {
        if self.overflow > 0 {
            self.overflow -= 1;
        } else if self.depth > 0 {
            self.depth -= 1;
        }
    }

    fn spaces(&mut self, n: u16) -> fmt::Result {
        let mut left = usize::from(n);
        while left > 0 {
            let take = left.min(SPACES.len());
            self.w.write_str(SPACES.get(..take).unwrap_or_default())?;
            left -= take;
        }
        Ok(())
    }

    /// Writes the start of a line: every level's indentation, with `# `
    /// between consecutive levels.
    fn line_start(&mut self) -> fmt::Result {
        for level in 0..=self.depth {
            let n = self.indents.get(level).copied().unwrap_or(0);
            if level > 0 {
                self.w.write_str("# ")?;
            }
            self.spaces(n)?;
        }
        Ok(())
    }

    /// Writes text that holds no newline.
    fn segment(&mut self, s: &str) -> fmt::Result {
        if s.is_empty() {
            return Ok(());
        }
        if self.bol {
            self.line_start()?;
            self.bol = false;
        }
        self.w.write_str(s)
    }
}

impl fmt::Write for Out<'_> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let mut rest = s;
        while let Some((line, tail)) = rest.split_once('\n') {
            self.segment(line)?;
            self.w.write_str("\n")?;
            self.bol = true;
            rest = tail;
        }
        self.segment(rest)
    }

    fn write_char(&mut self, c: char) -> fmt::Result {
        if c == '\n' {
            self.w.write_str("\n")?;
            self.bol = true;
            Ok(())
        } else {
            let mut buf = [0u8; 4];
            self.segment(c.encode_utf8(&mut buf))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fmt::Write as _;

    #[test]
    fn indentation_is_written_lazily() {
        let mut s = String::new();
        let mut out = Out::new(&mut s);
        out.write_str(".method a\n").unwrap();
        out.indent(4);
        out.write_str(".registers 1\n\nnop\n").unwrap();
        out.write_str("x").unwrap();
        out.write_str("y\n").unwrap();
        out.deindent(4);
        out.write_str(".end method\n").unwrap();
        assert_eq!(
            s,
            ".method a\n    .registers 1\n\n    nop\n    xy\n.end method\n"
        );
    }

    #[test]
    fn commented_blocks_prefix_every_line() {
        let mut s = String::new();
        let mut out = Out::new(&mut s);
        out.indent(4);
        out.begin_comment();
        out.write_str(".packed-switch 0x0").unwrap();
        out.indent(4);
        out.write_str("\n+5\n").unwrap();
        out.deindent(4);
        out.write_str(".end packed-switch").unwrap();
        out.end_comment();
        out.write_str("\n\nnop\n").unwrap();
        assert_eq!(
            s,
            "    # .packed-switch 0x0\n    #     +5\n    # .end packed-switch\n\n    nop\n"
        );
    }

    #[test]
    fn commented_blocks_nest() {
        let mut s = String::new();
        let mut out = Out::new(&mut s);
        out.begin_comment();
        out.write_str(".method a\n").unwrap();
        out.indent(4);
        out.begin_comment();
        out.write_str("x\n").unwrap();
        out.end_comment();
        out.write_str("y\n").unwrap();
        out.deindent(4);
        out.end_comment();
        out.write_char('z').unwrap();
        out.write_char('\n').unwrap();
        assert_eq!(s, "# .method a\n#     # x\n#     y\nz\n");
    }

    #[test]
    fn deep_nesting_and_large_indents_do_not_panic() {
        let mut s = String::new();
        let mut out = Out::new(&mut s);
        for _ in 0..10 {
            out.begin_comment();
        }
        out.indent(100);
        out.write_str("a\n").unwrap();
        for _ in 0..20 {
            out.end_comment();
        }
        out.deindent(500);
        out.write_str("b\n").unwrap();
        assert!(s.ends_with("a\nb\n"), "{s:?}");
        assert!(s.starts_with("# # # "), "{s:?}");
    }
}
