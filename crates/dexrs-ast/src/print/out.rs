//! The output buffer: text, its length in UTF-16 code units, indentation and spans.

use crate::nav::{LocalNavSpan, NavKind, NavSpan, NavTarget};
use crate::source_map::{SourceSpan, SpanId};

/// Four spaces per level.
const INDENT: &str = "    ";

/// The deepest indentation written, in levels: deeper code keeps this indentation, so that
/// the text of deeply nested code grows with its size, not with the square of its depth.
const MAX_INDENT: usize = 64;

/// Snapshot of an [`Out`] buffer position and recorded span lengths, used to splice
/// unconsumed statement offset comments at a safe prior line boundary while keeping all
/// recorded UTF-16 spans exact.
#[derive(Clone, Copy, Debug)]
pub(crate) struct OutCheckpoint {
    byte_offset: usize,
    spans_len: usize,
    synth_len: usize,
    nav_len: usize,
    local_nav_len: usize,
}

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
    /// Optional identifier navigation spans; `None` when `PrintOptions::nav` is false or
    /// during a dry run.
    pub nav: Option<Vec<NavSpan>>,
    /// Optional local variable and parameter navigation spans; `None` when
    /// `PrintOptions::local_nav` is false or during a dry run.
    pub local_nav: Option<Vec<LocalNavSpan>>,
}

impl Out {
    pub(crate) fn new(emit: bool, nav: bool, local_nav: bool) -> Self {
        Self {
            buf: String::new(),
            pos: 0,
            emit,
            indent: 0,
            at_line_start: true,
            spans: Vec::new(),
            synthesised: Vec::new(),
            nav: (emit && nav).then(Vec::new),
            local_nav: (emit && local_nav).then(Vec::new),
        }
    }

    /// Whether identifier navigation spans are being collected.
    #[inline]
    pub(crate) const fn nav_enabled(&self) -> bool {
        self.nav.is_some()
    }

    /// Whether local variable and parameter navigation spans are being collected.
    #[inline]
    pub(crate) const fn local_nav_enabled(&self) -> bool {
        self.local_nav.is_some()
    }

    /// Records a local variable or parameter navigation span when `local_nav` collection
    /// is enabled and `span.start < span.end`.
    #[inline]
    pub(crate) fn push_local_nav(&mut self, span: LocalNavSpan) {
        if let Some(ref mut v) = self.local_nav {
            if span.start < span.end {
                v.push(span);
            }
        }
    }

    /// The current UTF-16 position without flushing indentation.
    #[inline]
    pub(crate) const fn pos(&self) -> u32 {
        self.pos
    }

    /// Records an identifier navigation span from `start` to the current position when
    /// navigation collection is enabled.
    #[inline]
    pub(crate) fn nav_span(&mut self, start: u32, kind: NavKind, target: NavTarget) {
        if let Some(ref mut v) = self.nav {
            if start < self.pos {
                v.push(NavSpan {
                    start,
                    end: self.pos,
                    kind,
                    target,
                });
            }
        }
    }

    /// Writes `s` and records an identifier navigation span covering it when navigation
    /// collection is enabled.
    #[inline]
    pub(crate) fn w_nav(&mut self, s: &str, kind: NavKind, target: NavTarget) {
        if self.nav.is_some() && !s.is_empty() {
            let start = self.start();
            self.w(s);
            self.nav_span(start, kind, target);
        } else {
            self.w(s);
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

    /// Captures a checkpoint at the current buffer end and span list lengths.
    pub(crate) fn checkpoint(&self) -> OutCheckpoint {
        OutCheckpoint {
            byte_offset: self.buf.len(),
            spans_len: self.spans.len(),
            synth_len: self.synthesised.len(),
            nav_len: self.nav.as_ref().map_or(0, Vec::len),
            local_nav_len: self.local_nav.as_ref().map_or(0, Vec::len),
        }
    }

    /// Returns the indentation prefix string for `indent` levels (capped at [`MAX_INDENT`]).
    pub(crate) fn indent_prefix(indent: usize) -> String {
        INDENT.repeat(indent.min(MAX_INDENT))
    }

    /// Splices `s` into `self.buf` at `cp` and shifts `self.pos` and every span recorded
    /// after `cp` by the UTF-16 code-unit length of `s`.
    pub(crate) fn insert_at(&mut self, cp: OutCheckpoint, s: &str) {
        if !self.emit || s.is_empty() || cp.byte_offset > self.buf.len() {
            return;
        }
        let units = if s.is_ascii() {
            s.len()
        } else {
            s.chars().map(char::len_utf16).sum()
        };
        let delta = u32::try_from(units).unwrap_or(u32::MAX);
        self.buf.insert_str(cp.byte_offset, s);
        self.pos = self.pos.saturating_add(delta);
        if let Some(tail) = self.spans.get_mut(cp.spans_len..) {
            for sp in tail {
                sp.start = sp.start.saturating_add(delta);
                sp.end = sp.end.saturating_add(delta);
            }
        }
        if let Some(tail) = self.synthesised.get_mut(cp.synth_len..) {
            for sp in tail {
                sp.start = sp.start.saturating_add(delta);
                sp.end = sp.end.saturating_add(delta);
            }
        }
        if let Some(tail) = self.nav.as_mut().and_then(|v| v.get_mut(cp.nav_len..)) {
            for sp in tail {
                sp.start = sp.start.saturating_add(delta);
                sp.end = sp.end.saturating_add(delta);
            }
        }
        if let Some(tail) = self
            .local_nav
            .as_mut()
            .and_then(|v| v.get_mut(cp.local_nav_len..))
        {
            for sp in tail {
                sp.start = sp.start.saturating_add(delta);
                sp.end = sp.end.saturating_add(delta);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions_count_utf16_units_after_indentation() {
        let mut o = Out::new(true, false, false);
        o.indent = 1;
        let s = o.start();
        assert_eq!(s, 4);
        o.w("\"é😀\"");
        o.span(s, SpanId::Class(dexrs_model::ClassId(0)));
        o.nl();
        assert_eq!(o.spans[0].end, 4 + 5);
        assert_eq!(o.buf, "    \"é😀\"\n");
        assert!(o.nav.is_none());
        assert!(o.local_nav.is_none());
        let mut deep = Out::new(true, false, false);
        deep.indent = 1000;
        deep.w("x");
        assert_eq!(deep.buf.len(), MAX_INDENT * INDENT.len() + 1);
        let mut dry = Out::new(false, true, true);
        dry.w("abc");
        assert_eq!(dry.start(), 0);
        assert!(dry.buf.is_empty());
        assert!(dry.nav.is_none());
        assert!(dry.local_nav.is_none());
    }

    #[test]
    fn empty_w_nav_at_line_start_does_not_flush_indent() {
        let mut off = Out::new(true, false, false);
        off.indent = 1;
        off.w_nav(
            "",
            NavKind::DeclField,
            NavTarget::Field(dexrs_model::FieldId(0)),
        );
        off.nl();

        let mut on = Out::new(true, true, false);
        on.indent = 1;
        on.w_nav(
            "",
            NavKind::DeclField,
            NavTarget::Field(dexrs_model::FieldId(0)),
        );
        on.nl();

        assert_eq!(on.buf, off.buf);
        assert_eq!(on.buf, "\n");
        assert!(on.nav.as_ref().is_some_and(Vec::is_empty));
    }
}
