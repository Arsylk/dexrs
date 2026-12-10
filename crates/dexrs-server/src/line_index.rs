//! Fast `O(log lines)` UTF-16 offset <-> LSP `(line, character)` index (`docs/DAEMON.md` §4.1).
//!
//! `dexrs-ast`'s `SourceMap` and `NavSpans` record flat UTF-16 code-unit offsets from the start
//! of a printed file, while LSP 3.17 positions are 0-based `(line, utf16_character)` pairs.
//! [`LineIndex`] converts in both directions with proper `\r\n`, `\n`, `\r`, UTF-16 surrogate
//! pair, and EOL clamping semantics.

/// Zero-based line and UTF-16 character position, matching LSP 3.17 `Position`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Position {
    /// Zero-based line index.
    pub line: u32,
    /// Zero-based UTF-16 code-unit offset within the line.
    pub character: u32,
}

/// Half-open LSP range `[start, end)`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Range {
    /// Inclusive start position.
    pub start: Position,
    /// Exclusive end position.
    pub end: Position,
}

/// Line index mapping flat UTF-16 offsets, byte offsets, and LSP `(line, character)` positions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineIndex {
    /// Flat UTF-16 code-unit offset where each line begins.
    line_utf16_starts: Vec<u32>,
    /// UTF-8 byte offset where each line begins.
    line_byte_starts: Vec<u32>,
    /// Flat UTF-16 code-unit offset where each line's content ends (excluding `\r`/`\n`).
    line_utf16_ends: Vec<u32>,
    /// Total UTF-16 code units in the indexed text.
    total_utf16: u32,
    /// Total UTF-8 bytes in the indexed text.
    total_bytes: u32,
}

impl LineIndex {
    /// Builds a [`LineIndex`] over `text` in a single linear pass.
    #[must_use]
    pub fn new(text: &str) -> Self {
        let mut line_utf16_starts = vec![0u32];
        let mut line_byte_starts = vec![0u32];
        let mut line_utf16_ends = Vec::new();

        let bytes = text.as_bytes();
        let mut byte_pos: usize = 0;
        let mut utf16_pos: u32 = 0;

        let mut chars = text.chars().peekable();
        while let Some(ch) = chars.next() {
            let b_len = ch.len_utf8();
            let u_len = ch.len_utf16() as u32;
            match ch {
                '\n' => {
                    line_utf16_ends.push(utf16_pos);
                    byte_pos = byte_pos.saturating_add(b_len);
                    utf16_pos = utf16_pos.saturating_add(u_len);
                    line_byte_starts.push(u32::try_from(byte_pos).unwrap_or(u32::MAX));
                    line_utf16_starts.push(utf16_pos);
                }
                '\r' => {
                    line_utf16_ends.push(utf16_pos);
                    byte_pos = byte_pos.saturating_add(b_len);
                    utf16_pos = utf16_pos.saturating_add(u_len);
                    if chars.peek() == Some(&'\n') {
                        let _ = chars.next();
                        byte_pos = byte_pos.saturating_add(1);
                        utf16_pos = utf16_pos.saturating_add(1);
                    }
                    line_byte_starts.push(u32::try_from(byte_pos).unwrap_or(u32::MAX));
                    line_utf16_starts.push(utf16_pos);
                }
                _ => {
                    byte_pos = byte_pos.saturating_add(b_len);
                    utf16_pos = utf16_pos.saturating_add(u_len);
                }
            }
        }
        line_utf16_ends.push(utf16_pos);

        Self {
            line_utf16_starts,
            line_byte_starts,
            line_utf16_ends,
            total_utf16: utf16_pos,
            total_bytes: u32::try_from(bytes.len()).unwrap_or(u32::MAX),
        }
    }

    /// Number of lines in the indexed text (always at least 1).
    #[must_use]
    pub fn line_count(&self) -> usize {
        self.line_utf16_starts.len()
    }

    /// Total UTF-16 code units in the indexed text.
    #[must_use]
    pub const fn total_utf16(&self) -> u32 {
        self.total_utf16
    }

    /// Total UTF-8 bytes in the indexed text.
    #[must_use]
    pub const fn total_bytes(&self) -> u32 {
        self.total_bytes
    }

    /// Flat UTF-16 start offset of every line.
    #[must_use]
    pub fn line_utf16_starts(&self) -> &[u32] {
        &self.line_utf16_starts
    }

    /// UTF-8 byte start offset of every line.
    #[must_use]
    pub fn line_byte_starts(&self) -> &[u32] {
        &self.line_byte_starts
    }

    /// Returns the content slice of 0-based `line` (excluding its trailing `\r`/`\n`), matching
    /// [`LineIndex`]'s exact `\r\n` / `\n` / `\r` splitting in `O(1)`.
    #[must_use]
    pub fn line_text<'a>(&self, text: &'a str, line: usize) -> Option<&'a str> {
        let start = *self.line_byte_starts.get(line)? as usize;
        let next = self
            .line_byte_starts
            .get(line + 1)
            .map_or(text.len(), |&b| (b as usize).min(text.len()));
        let slice = text.get(start..next)?;
        let trimmed = slice
            .strip_suffix("\r\n")
            .or_else(|| slice.strip_suffix('\n'))
            .or_else(|| slice.strip_suffix('\r'))
            .unwrap_or(slice);
        Some(trimmed)
    }

    /// Converts a flat UTF-16 code-unit offset into a 0-based [`Position`] in `O(log lines)`.
    ///
    /// Offsets landing inside an EOL sequence (`\r\n`) or past EOF are clamped to the end of
    /// that line's content.
    #[must_use]
    pub fn offset_to_position(&self, utf16_offset: u32) -> Position {
        let clamped_total = utf16_offset.min(self.total_utf16);
        let line = self
            .line_utf16_starts
            .partition_point(|&start| start <= clamped_total)
            .saturating_sub(1);
        let start = self.line_utf16_starts.get(line).copied().unwrap_or(0);
        let end = self.line_utf16_ends.get(line).copied().unwrap_or(start);
        let effective = clamped_total.min(end);
        Position {
            line: u32::try_from(line).unwrap_or(u32::MAX),
            character: effective.saturating_sub(start),
        }
    }

    /// Converts a 0-based [`Position`] into a flat UTF-16 code-unit offset in `O(1)`.
    ///
    /// Positions past the end of a line clamp to that line's EOL (before `\r`/`\n`); positions
    /// past the last line clamp to EOF.
    #[must_use]
    pub fn position_to_offset(&self, pos: Position) -> u32 {
        let line = pos.line as usize;
        let (Some(&start), Some(&end)) = (
            self.line_utf16_starts.get(line),
            self.line_utf16_ends.get(line),
        ) else {
            return self.total_utf16;
        };
        start.saturating_add(pos.character).min(end)
    }

    /// Converts a half-open flat UTF-16 range `[start, end)` into an LSP [`Range`].
    #[must_use]
    pub fn range_to_lsp(&self, start: u32, end: u32) -> Range {
        Range {
            start: self.offset_to_position(start),
            end: self.offset_to_position(end),
        }
    }

    /// Resolves a flat UTF-16 offset to a valid UTF-8 byte index in `text` in `O(log lines + col)`.
    ///
    /// If `utf16_offset` falls inside a surrogate pair, clamps backward to the start of that
    /// character so the returned index is always a valid UTF-8 character boundary.
    #[must_use]
    pub fn utf16_offset_to_byte(&self, text: &str, utf16_offset: u32) -> usize {
        if utf16_offset >= self.total_utf16 {
            return text.len();
        }
        let line = self
            .line_utf16_starts
            .partition_point(|&start| start <= utf16_offset)
            .saturating_sub(1);
        let line_u16_start = self.line_utf16_starts.get(line).copied().unwrap_or(0);
        let line_byte_start = self.line_byte_starts.get(line).copied().unwrap_or(0) as usize;
        let next_byte_start = self
            .line_byte_starts
            .get(line + 1)
            .map_or(text.len(), |&b| (b as usize).min(text.len()));

        let Some(line_slice) = text.get(line_byte_start..next_byte_start) else {
            return text.len();
        };

        let target_in_line = utf16_offset.saturating_sub(line_u16_start);
        if line_slice.is_ascii() {
            let offset = (target_in_line as usize).min(line_slice.len());
            return line_byte_start.saturating_add(offset);
        }

        let mut cur_u16 = 0u32;
        let mut cur_byte = line_byte_start;
        for ch in line_slice.chars() {
            let step = ch.len_utf16() as u32;
            if cur_u16.saturating_add(step) > target_in_line {
                break;
            }
            cur_u16 = cur_u16.saturating_add(step);
            cur_byte = cur_byte.saturating_add(ch.len_utf8());
            if cur_u16 == target_in_line {
                break;
            }
        }
        cur_byte
    }

    /// Slices `text` by the half-open flat UTF-16 range `[start, end)`.
    ///
    /// Returns `""` if `start >= end` or out of bounds, and always respects UTF-8 boundaries.
    #[must_use]
    pub fn utf16_range_to_byte_slice<'a>(&self, text: &'a str, start: u32, end: u32) -> &'a str {
        if start >= end {
            return "";
        }
        let b_start = self.utf16_offset_to_byte(text, start);
        let b_end = self.utf16_offset_to_byte(text, end);
        text.get(b_start..b_end).unwrap_or("")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_text_and_single_line() {
        let idx = LineIndex::new("");
        assert_eq!(idx.line_count(), 1);
        assert_eq!(idx.total_utf16(), 0);
        assert_eq!(
            idx.offset_to_position(0),
            Position {
                line: 0,
                character: 0
            }
        );
        assert_eq!(
            idx.offset_to_position(100),
            Position {
                line: 0,
                character: 0
            }
        );
        assert_eq!(
            idx.position_to_offset(Position {
                line: 0,
                character: 5
            }),
            0
        );
        assert_eq!(idx.utf16_range_to_byte_slice("", 0, 5), "");

        let single = "hello";
        let idx = LineIndex::new(single);
        assert_eq!(idx.line_count(), 1);
        assert_eq!(idx.utf16_range_to_byte_slice(single, 1, 4), "ell");
    }

    #[test]
    fn handles_crlf_lf_and_eol_clamping() {
        let text = "abc\r\ndef\nghi";
        // Line 0: "abc" u16 [0..3], \r\n at [3..5]
        // Line 1: "def" u16 [5..8], \n at [8..9]
        // Line 2: "ghi" u16 [9..12]
        let idx = LineIndex::new(text);
        assert_eq!(idx.line_count(), 3);
        assert_eq!(idx.line_utf16_starts(), &[0, 5, 9]);
        assert_eq!(idx.line_byte_starts(), &[0, 5, 9]);

        assert_eq!(
            idx.offset_to_position(0),
            Position {
                line: 0,
                character: 0
            }
        );
        assert_eq!(
            idx.offset_to_position(3),
            Position {
                line: 0,
                character: 3
            }
        );
        // Inside \r\n clamps to end of line 0 content.
        assert_eq!(
            idx.offset_to_position(4),
            Position {
                line: 0,
                character: 3
            }
        );
        assert_eq!(
            idx.offset_to_position(5),
            Position {
                line: 1,
                character: 0
            }
        );
        assert_eq!(
            idx.offset_to_position(9),
            Position {
                line: 2,
                character: 0
            }
        );
        assert_eq!(
            idx.offset_to_position(999),
            Position {
                line: 2,
                character: 3
            }
        );

        // Past-EOL character clamps to end of line content (before \r\n or \n).
        assert_eq!(
            idx.position_to_offset(Position {
                line: 0,
                character: 99
            }),
            3
        );
        assert_eq!(
            idx.position_to_offset(Position {
                line: 1,
                character: 99
            }),
            8
        );
        assert_eq!(
            idx.position_to_offset(Position {
                line: 99,
                character: 0
            }),
            12
        );

        assert_eq!(idx.utf16_range_to_byte_slice(text, 5, 8), "def");
        assert_eq!(idx.utf16_range_to_byte_slice(text, 9, 12), "ghi");
    }

    #[test]
    fn handles_utf16_surrogate_pairs_and_multibyte_chars() {
        // 'a' (1B, 1u16), 'é' (2B, 1u16), '😀' (4B, 2u16), 'b' (1B, 1u16)
        // Line 0 u16: a=0, é=1, 😀=2..4, b=4, \r\n=5..7
        // Line 1 u16: '🚀'=7..9, 'z'=9
        let text = "aé😀b\r\n🚀z";
        let idx = LineIndex::new(text);
        assert_eq!(idx.line_count(), 2);
        assert_eq!(idx.line_utf16_starts(), &[0, 7]);
        assert_eq!(idx.line_byte_starts(), &[0, 10]);

        assert_eq!(
            idx.offset_to_position(2),
            Position {
                line: 0,
                character: 2
            }
        );
        assert_eq!(
            idx.offset_to_position(4),
            Position {
                line: 0,
                character: 4
            }
        );
        assert_eq!(
            idx.offset_to_position(7),
            Position {
                line: 1,
                character: 0
            }
        );
        assert_eq!(
            idx.offset_to_position(9),
            Position {
                line: 1,
                character: 2
            }
        );

        assert_eq!(idx.utf16_range_to_byte_slice(text, 1, 2), "é");
        assert_eq!(idx.utf16_range_to_byte_slice(text, 2, 4), "😀");
        assert_eq!(idx.utf16_range_to_byte_slice(text, 4, 5), "b");
        assert_eq!(idx.utf16_range_to_byte_slice(text, 7, 9), "🚀");
        assert_eq!(idx.utf16_range_to_byte_slice(text, 9, 10), "z");
        // Mid-surrogate slicing never panics.
        assert_eq!(idx.utf16_range_to_byte_slice(text, 2, 3), "");
        assert_eq!(idx.utf16_range_to_byte_slice(text, 3, 5), "😀b");
    }

    #[test]
    fn trailing_newline_creates_final_empty_line() {
        let text = "line0\n";
        let idx = LineIndex::new(text);
        assert_eq!(idx.line_count(), 2);
        assert_eq!(
            idx.offset_to_position(6),
            Position {
                line: 1,
                character: 0
            }
        );
        assert_eq!(
            idx.position_to_offset(Position {
                line: 1,
                character: 0
            }),
            6
        );
    }
}
