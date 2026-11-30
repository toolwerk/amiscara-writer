//! Positions in the text, in bytes and in editor units.

/// Half-open range `start..end`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

/// A place in the text, counted two ways.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pos {
    /// UTF-8 bytes of the original text (including a byte order mark).
    pub bytes: Span,
    /// UTF-16 code units, a line break (`\n`, `\r\n` or `\r`) counts as one.
    pub editor: Span,
}

struct Line {
    start: usize,
    content_end: usize,
    editor_start: usize,
}

/// Converts line and column of the parser and byte offsets to [`Pos`].
pub(crate) struct LineIndex<'a> {
    body: &'a str,
    byte_base: usize,
    editor_base: usize,
    lines: Vec<Line>,
}

impl<'a> LineIndex<'a> {
    /// `body` is the text without byte order mark; `has_bom` tells whether one was cut off.
    pub(crate) fn new(body: &'a str, has_bom: bool) -> Self {
        let bytes = body.as_bytes();
        let mut lines = Vec::new();
        let mut start = 0;
        let mut editor_start = 0;
        let mut i = 0;
        while i < bytes.len() {
            let terminator = match bytes[i] {
                b'\n' => 1,
                b'\r' if bytes.get(i + 1) == Some(&b'\n') => 2,
                b'\r' => 1,
                _ => {
                    i += 1;
                    continue;
                }
            };
            lines.push(Line {
                start,
                content_end: i,
                editor_start,
            });
            editor_start += utf16_len(&body[start..i]) + 1;
            i += terminator;
            start = i;
        }
        lines.push(Line {
            start,
            content_end: bytes.len(),
            editor_start,
        });
        LineIndex {
            body,
            byte_base: if has_bom { '\u{feff}'.len_utf8() } else { 0 },
            editor_base: usize::from(has_bom),
            lines,
        }
    }

    /// Byte offset in `body` of a 1-based line and column (column in bytes).
    pub(crate) fn byte_at(&self, line: usize, column: usize) -> usize {
        match self.lines.get(line.saturating_sub(1)) {
            Some(l) => (l.start + column.saturating_sub(1)).min(self.body.len()),
            None => self.body.len(),
        }
    }

    /// Rounds a byte offset in `body` down to a character boundary.
    fn floor(&self, mut byte: usize) -> usize {
        byte = byte.min(self.body.len());
        while !self.body.is_char_boundary(byte) {
            byte -= 1;
        }
        byte
    }

    /// Editor offset (relative to `body`) of a byte offset in `body`.
    fn editor_at(&self, byte: usize) -> usize {
        let byte = self.floor(byte);
        let index = self.lines.partition_point(|l| l.start <= byte) - 1;
        let line = &self.lines[index];
        let inside = byte.min(line.content_end);
        line.editor_start
            + utf16_len(&self.body[line.start..inside])
            + usize::from(byte > line.content_end)
    }

    /// Position of a byte range in `body`.
    pub(crate) fn pos(&self, start: usize, end: usize) -> Pos {
        let start = self.floor(start);
        let end = self.floor(end).max(start);
        Pos {
            bytes: Span {
                start: start + self.byte_base,
                end: end + self.byte_base,
            },
            editor: Span {
                start: self.editor_at(start) + self.editor_base,
                end: self.editor_at(end) + self.editor_base,
            },
        }
    }

    /// Position from the start and the last character of a parser node.
    ///
    /// The end column points at the last character; the range ends behind it.
    pub(crate) fn pos_of(&self, start: (usize, usize), last: (usize, usize)) -> Pos {
        let start = self.byte_at(start.0, start.1);
        let mut end = (self.byte_at(last.0, last.1) + 1).min(self.body.len());
        while !self.body.is_char_boundary(end) {
            end += 1;
        }
        self.pos(start, end.max(start))
    }

    /// Line (from 1) and range within that line in editor units of the byte
    /// range `start..end` in `body`. The range stops at the end of the line
    /// it starts on; a byte order mark counts on the first line, as in [`Pos`].
    pub(crate) fn place(&self, start: usize, end: usize) -> (usize, usize, usize) {
        let start = self.floor(start);
        let index = self.lines.partition_point(|l| l.start <= start) - 1;
        let line = &self.lines[index];
        let base = if index == 0 { self.editor_base } else { 0 };
        let from = self.editor_at(start) - line.editor_start;
        let end = self.floor(end).min(line.content_end).max(start);
        let to = (self.editor_at(end) - line.editor_start).max(from);
        (index + 1, from + base, to + base)
    }

    /// Start of the line containing a byte offset in `body`.
    pub(crate) fn line_start(&self, byte: usize) -> usize {
        let byte = self.floor(byte);
        self.lines[self.lines.partition_point(|l| l.start <= byte) - 1].start
    }

    pub(crate) fn body(&self) -> &'a str {
        self.body
    }

    /// Offset in the original text of a byte offset in `body`.
    pub(crate) fn byte_base(&self) -> usize {
        self.byte_base
    }
}

fn utf16_len(text: &str) -> usize {
    text.chars().map(char::len_utf16).sum()
}
