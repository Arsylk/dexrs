//! The output buffer: text, its length in UTF-16 code units, indentation and spans.

use crate::source_map::{SourceSpan, SpanId};

/// Four spaces per level.
const INDENT: &str = "    ";

/// The deepest indentation written, in levels: deeper code keeps this indentation, so that
/// the text of deeply nested code grows with its size, not with the square of its depth.
const MAX_INDENT: usize = 64;

/// The text being printed. In a dry run (`emit` false) nothing is stored.
pub(crate) struct Out {
    pub buf: String,
    /// The number of UTF-16 code units in `buf`.
    pos: u32,
    pub emit: bool,
    pub indent: usize,
    at_line_start: bool,
    pub spans: Vec<SourceSpan>,
    /// The spans of synthesised members the source map marks
    /// ([`SourceMap::synthesised`](crate::SourceMap)).
    pub synthesised: Vec<SourceSpan>,
}

impl Out {
    pub(crate) fn new(emit: bool) -> Self {
        Self {
            buf: String::new(),
            pos: 0,
            emit,
            indent: 0,
            at_line_start: true,
            spans: Vec::new(),
            synthesised: Vec::new(),
        }
    }

    fn push_raw(&mut self, s: &str) {
        let units = if s.is_ascii() {
            s.len()
        } else {
            s.chars().map(char::len_utf16).sum()
        };
        self.pos = self
            .pos
            .saturating_add(u32::try_from(units).unwrap_or(u32::MAX));
        self.buf.push_str(s);
    }

    fn flush_indent(&mut self) {
        if self.at_line_start {
            self.at_line_start = false;
            for _ in 0..self.indent.min(MAX_INDENT) {
                self.push_raw(INDENT);
            }
        }
    }

    /// Writes `s`, which holds no line break, indenting first at the start of a line.
    pub(crate) fn w(&mut self, s: &str) {
        if !self.emit || s.is_empty() {
            return;
        }
        self.flush_indent();
        self.push_raw(s);
    }

    /// Ends the line.
    pub(crate) fn nl(&mut self) {
        if !self.emit {
            return;
        }
        self.push_raw("\n");
        self.at_line_start = true;
    }

    /// Ends the line unless it is empty.
    pub(crate) fn end_line(&mut self) {
        if !self.at_line_start {
            self.nl();
        }
    }

    /// The position where the next character will be written (after any indentation).
    pub(crate) fn start(&mut self) -> u32 {
        if self.emit {
            self.flush_indent();
        }
        self.pos
    }

    /// Records a span from `start` to the current position.
    pub(crate) fn span(&mut self, start: u32, id: SpanId) {
        if self.emit {
            self.spans.push(SourceSpan {
                start,
                end: self.pos,
                id,
            });
        }
    }

    /// Marks the range from `start` to the current position, the span of a synthesised
    /// member carrying `id`, as synthesised.
    pub(crate) fn mark_synthesised(&mut self, start: u32, id: SpanId) {
        if self.emit {
            self.synthesised.push(SourceSpan {
                start,
                end: self.pos,
                id,
            });
        }
    }

    /// Removes a line break just written, so that the line continues.
    pub(crate) fn reopen_line(&mut self) {
        if self.emit && self.buf.ends_with('\n') {
            self.buf.pop();
            self.pos = self.pos.saturating_sub(1);
            self.at_line_start = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions_count_utf16_units_after_indentation() {
        let mut o = Out::new(true);
        o.indent = 1;
        let s = o.start();
        assert_eq!(s, 4);
        o.w("\"é😀\"");
        o.span(s, SpanId::Class(dexrs_model::ClassId(0)));
        o.nl();
        assert_eq!(o.spans[0].end, 4 + 5);
        assert_eq!(o.buf, "    \"é😀\"\n");
        let mut deep = Out::new(true);
        deep.indent = 1000;
        deep.w("x");
        assert_eq!(deep.buf.len(), MAX_INDENT * INDENT.len() + 1);
        let mut dry = Out::new(false);
        dry.w("abc");
        assert_eq!(dry.start(), 0);
        assert!(dry.buf.is_empty());
    }
}
