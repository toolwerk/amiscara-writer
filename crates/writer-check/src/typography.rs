//! The quotation marks and the dash of the series, checked in the text that is there.
//!
//! The editor writes the marks of `typografie` in `reihe.yml` while the author types
//! ([`writer_model::Typography`]); text from before keeps what it had. This check reads
//! the prose of the chapters ([`crate::prose`]) and reports every quotation mark and
//! every dash that is not the one of the series, each with its column and, where the
//! place leaves no doubt, with the mark to write instead. A field that is `aus` is not
//! checked. Each paragraph is read once, character by character.

use std::path::Path;

use writer_model::{
    BOOKS, Dash, MANUSCRIPT, MAX_MARKDOWN_BYTES, MAX_SERIES_BYTES, Quotes, SeriesFolder, Typography,
};

use crate::consistency::MAX_FINDINGS;
use crate::finding::{Finding, FindingKind, Suggestion};
use crate::prose::{MASK, MAX_SPAN, chapter_prose, line_starts, read};

/// The typographic apostrophe.
const APOSTROPHE: char = '’';

/// Checks the chapters of `folder` against the typography of its series.
///
/// Reads the chapter files again and writes nothing. A chapter that is no ordinary file,
/// too large or no UTF-8 is passed over; loading the series has reported it. Without a
/// readable `reihe.yml` or with both fields of `typografie` off there are no findings.
/// The findings are sorted by path, then by line, then by column; there are at most
/// [`MAX_FINDINGS`].
#[must_use]
pub fn check_typography(folder: &SeriesFolder) -> Vec<Finding> {
    let Some(series) = &folder.series else {
        return Vec::new();
    };
    let Some(marks) = Marks::of(series.typography) else {
        return Vec::new();
    };
    let mut findings = Vec::new();
    // Like loading: no more than the largest series in all.
    let mut budget = MAX_SERIES_BYTES;
    'books: for book in &folder.books {
        for chapter in &book.chapters {
            if findings.len() >= MAX_FINDINGS {
                break 'books;
            }
            let path = Path::new(BOOKS)
                .join(&book.folder)
                .join(MANUSCRIPT)
                .join(&chapter.file);
            let Some(text) = read(&folder.root.join(&path), MAX_MARKDOWN_BYTES.min(budget)) else {
                continue;
            };
            budget -= text.len() as u64;
            let limit = MAX_FINDINGS - findings.len();
            findings.extend(chapter_findings(&text, &marks, &path, limit));
        }
    }
    // Stable: the findings of a line stay in the order of their columns.
    findings.sort_by(|a, b| a.path.cmp(&b.path).then(a.line.cmp(&b.line)));
    findings
}

/// Checks the text of one chapter file against `typography`; `path` is the path of the
/// findings. The findings stand in the order of the text; there are at most
/// [`MAX_FINDINGS`].
#[must_use]
pub fn check_chapter_typography(
    markdown: &str,
    typography: Typography,
    path: &Path,
) -> Vec<Finding> {
    match Marks::of(typography) {
        Some(marks) => chapter_findings(markdown, &marks, path, MAX_FINDINGS),
        None => Vec::new(),
    }
}

/// The marks of a series.
struct Marks {
    /// Opening and closing double quotation mark; `None` if quotes are not checked.
    double: Option<(char, char)>,
    /// Opening and closing single quotation mark.
    single: Option<(char, char)>,
    /// The dash of the series and the dash it does not write; `None` if dashes are not
    /// checked.
    dash: Option<(char, char)>,
}

impl Marks {
    /// `None` if nothing is checked.
    fn of(typography: Typography) -> Option<Self> {
        let quotes = match typography.quotes {
            Quotes::Off => None,
            Quotes::German => Some((('„', '“'), ('‚', '‘'))),
            Quotes::French => Some((('»', '«'), ('›', '‹'))),
            Quotes::Swiss => Some((('«', '»'), ('‹', '›'))),
        };
        let dash = match typography.dash {
            Dash::Off => None,
            Dash::EnDash => Some(('–', '—')),
            Dash::EmDash => Some(('—', '–')),
        };
        (quotes.is_some() || dash.is_some()).then_some(Self {
            double: quotes.map(|(double, _)| double),
            single: quotes.map(|(_, single)| single),
            dash,
        })
    }
}

/// Where a quotation mark stands.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    /// At the start of a word.
    Opening,
    /// At the end of a word.
    Closing,
    /// Between blanks, between a blank and punctuation or at the edge of the paragraph: it
    /// may be either.
    Unclear,
}

fn is_double(c: char) -> bool {
    matches!(c, '"' | '„' | '“' | '”' | '»' | '«')
}

/// A single quotation mark other than the two that are also apostrophes.
fn is_single(c: char) -> bool {
    matches!(c, '‚' | '‘' | '›' | '‹')
}

fn is_dash(c: char) -> bool {
    matches!(c, '-' | '–' | '—')
}

/// Punctuation that stands behind a word, never at the start of one.
fn ends_phrase(c: char) -> bool {
    matches!(c, ',' | '.' | ';' | ':' | '!' | '?' | '…' | ')' | ']' | '}')
}

/// German words that are written with an apostrophe for their dropped start.
const ELIDED: &[&str] = &[
    "s", "n", "ne", "nen", "nem", "ner", "nes", "rum", "ran", "rauf", "raus", "rein", "runter",
    "rüber",
];

/// Whether `rest`, the text behind an apostrophe, starts with a whole word of [`ELIDED`].
fn elided(rest: &str) -> bool {
    ELIDED.iter().any(|word| {
        rest.strip_prefix(word)
            .is_some_and(|behind| !behind.starts_with(|c: char| c.is_alphanumeric()))
    })
}

/// Whether `c` (`None` at the edge of the paragraph) is white space or the edge.
fn blank(c: Option<char>) -> bool {
    c.is_none_or(char::is_whitespace)
}

/// The findings of one chapter, in the order of the text; no more than `limit`. Once
/// there are that many, the rest of the chapter is not read.
fn chapter_findings(markdown: &str, marks: &Marks, path: &Path, limit: usize) -> Vec<Finding> {
    let (text, paragraphs) = chapter_prose(markdown);
    let text = mask_bare_links(markdown, text, &paragraphs);
    let lines = line_starts(markdown);
    let mut out = Vec::new();
    for (from, to) in paragraphs {
        if out.len() >= limit {
            break;
        }
        // The line of the paragraph and the column before its first character.
        let line = lines.partition_point(|&start| start <= from);
        // A byte order mark is no character of the first line: columns count the way an
        // editor shows them and the way [`writer_core::Document`] reads the file.
        let line_start = match lines[line - 1] {
            0 if markdown.starts_with('\u{feff}') => '\u{feff}'.len_utf8().min(from),
            start => start,
        };
        let column = markdown[line_start..from].chars().count();
        Paragraph {
            marks,
            path,
            markdown,
            text: &text[from..to],
            start: from,
            line,
            column,
            counted: from,
            out: &mut out,
            limit,
        }
        .read();
    }
    out
}

/// `text` with what stands between the brackets of a wiki-link without a label
/// (`[[Ziel]]`, `[[Ziel#Abschnitt]]`) masked, if the link ends within [`MAX_SPAN`]: the
/// target is written as the entry is named, and another mark there would lead the link
/// nowhere. The prose of the style check keeps it, it is the text shown. `markdown` is the
/// chapter as written, with the same offsets as `text`; a link ends in its paragraph.
fn mask_bare_links(markdown: &str, text: String, paragraphs: &[(usize, usize)]) -> String {
    let mut bytes = text.into_bytes();
    for &(from, to) in paragraphs {
        mask_bare_links_in(markdown, &mut bytes, from, to);
    }
    // Whole characters were masked, so this is still UTF-8.
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Masks the wiki-links without a label in the paragraph `from..to` of `markdown`.
fn mask_bare_links_in(markdown: &str, bytes: &mut [u8], from: usize, to: usize) {
    let mut at = from;
    while let Some(open) = markdown[at..to].find("[[").map(|i| at + i + 2) {
        at = open;
        // A link that does not stand in the prose was masked as a whole.
        if bytes[open - 2] != b'[' {
            continue;
        }
        let mut end = to.min(open + MAX_SPAN);
        while !markdown.is_char_boundary(end) {
            end -= 1;
        }
        let Some(close) = markdown[open..end].find("]]").map(|i| open + i) else {
            continue;
        };
        if !markdown[open..close].contains('|') {
            for b in &mut bytes[open..close] {
                if *b != b'\n' && *b != b'\r' {
                    *b = MASK;
                }
            }
        }
        at = close + 2;
    }
}

/// A paragraph being read.
struct Paragraph<'a> {
    marks: &'a Marks,
    path: &'a Path,
    /// The whole chapter as written.
    markdown: &'a str,
    /// The paragraph with everything but its prose masked.
    text: &'a str,
    /// Byte offset of the paragraph in the chapter.
    start: usize,
    /// 1-based line of the character being read.
    line: usize,
    /// Characters of that line before the byte offset `counted` of the chapter.
    column: usize,
    counted: usize,
    out: &'a mut Vec<Finding>,
    limit: usize,
}

/// What the characters read so far leave behind for the next one.
#[derive(Default)]
struct State {
    /// The character before.
    prev: Option<char>,
    /// The character before is a backslash that takes the meaning from this one.
    escaped: bool,
    /// The character before, passing over the marks of emphasis `*` and `_`.
    before: Option<char>,
    /// `before` is a quotation mark that opens.
    before_opens: bool,
    /// A double quotation is open in this paragraph.
    double_open: bool,
    /// A single quotation is open in this paragraph.
    single_open: bool,
    /// The line holds text before this character: more than indentation, `>` and hyphens.
    text_on_line: bool,
    /// Bytes of the run of characters without white space that this character goes on.
    word: usize,
    /// That run reads like an address (`https://…`, `www.…`, `mailto:…`) or is too long to
    /// be a word.
    address: bool,
    /// Hyphens of the run being read that are still to come.
    hyphens: usize,
}

impl Paragraph<'_> {
    fn full(&self) -> bool {
        self.out.len() >= self.limit
    }

    /// 1-based column of the byte offset `at` of the paragraph, which lies in the line
    /// being read at or behind the last offset asked for.
    fn column_of(&mut self, at: usize) -> usize {
        let at = self.start + at;
        self.column += self.markdown[self.counted..at].chars().count();
        self.counted = at;
        self.column + 1
    }

    /// The finding `kind` about the text `old` at the byte offset `at` of the paragraph;
    /// `new` is what to write instead, if Writer proposes something.
    fn find(&mut self, kind: FindingKind, at: usize, old: &str, new: Option<char>) {
        if self.full() {
            return;
        }
        let column = self.column_of(at);
        let message = match (kind, new) {
            (FindingKind::Dash, Some(new)) => {
                format!("Spalte {column}: {old} statt Gedankenstrich {new}.")
            }
            (FindingKind::Dash, None) => {
                format!("Spalte {column}: Strich {old} passt nicht zur Einstellung der Reihe.")
            }
            (_, Some(APOSTROPHE)) => {
                format!("Spalte {column}: Gerader Apostroph {old} statt {APOSTROPHE}.")
            }
            (_, Some(new)) => format!("Spalte {column}: Anführungszeichen {old} statt {new}."),
            (_, None) => format!(
                "Spalte {column}: Anführungszeichen {old} passt nicht zur Einstellung der Reihe."
            ),
        };
        self.out.push(Finding {
            kind,
            path: self.path.to_owned(),
            line: Some(self.line),
            message,
            suggestion: new.map(|new| Suggestion {
                line: self.line,
                column: Some(column),
                old: old.to_owned(),
                new: new.to_string(),
            }),
        });
    }

    /// Reads the paragraph. Stops once the findings are full.
    fn read(mut self) {
        let text = self.text;
        let mut state = State::default();
        let mut chars = text.char_indices().peekable();
        while let Some((at, c)) = chars.next() {
            if self.full() {
                return;
            }
            let next = chars.peek().map(|&(_, n)| n);
            let mut opens = false;
            if c == '\n' || c == '\r' {
                if c == '\n' || next != Some('\n') {
                    self.line += 1;
                    self.column = 0;
                    self.counted = self.start + at + 1;
                    state.text_on_line = false;
                }
                state.word = 0;
                state.address = false;
            } else {
                word(&mut state, &text[at..], c);
                // A backslash takes the meaning from the character behind it.
                if !state.escaped {
                    if self.marks.double.is_some() {
                        opens = self.quote(&mut state, at, c, next);
                    }
                    if self.marks.dash.is_some() {
                        self.dash(&mut state, at, c, next);
                    }
                }
                if !c.is_whitespace() && !matches!(c, '-' | '>') {
                    state.text_on_line = true;
                }
            }
            state.prev = Some(c);
            // `\\"`: the second backslash is the escaped one and escapes nothing.
            state.escaped = c == '\\' && !state.escaped;
            if c != '*' && c != '_' {
                state.before = Some(c);
                state.before_opens = opens;
            }
        }
    }

    /// Where a quotation mark stands that is followed by `next`.
    fn role(state: &State, next: Option<char>) -> Role {
        let mask = char::from(MASK);
        let at_start = state.before_opens
            || state.before.is_none_or(|b| {
                b.is_whitespace() || b == mask || matches!(b, '(' | '[' | '{' | '/') || is_dash(b)
            });
        if !at_start {
            Role::Closing
        } else if !blank(next) && !next.is_some_and(ends_phrase) {
            Role::Opening
        } else if state.before == Some(mask) {
            // Behind code or a tag and before a blank.
            Role::Closing
        } else {
            Role::Unclear
        }
    }

    /// Reads `c` at the byte offset `at` of the paragraph as a quotation mark, if it is
    /// one. `true` if it opens a quotation.
    fn quote(&mut self, state: &mut State, at: usize, c: char, next: Option<char>) -> bool {
        let (Some((double_open, double_close)), Some((single_open, single_close))) =
            (self.marks.double, self.marks.single)
        else {
            return false;
        };
        let mut old = [0; 4];
        let old: &str = c.encode_utf8(&mut old);
        if is_double(c) {
            let role = Self::role(state, next);
            let expected = match role {
                Role::Opening => {
                    state.double_open = true;
                    Some(double_open)
                }
                Role::Closing => {
                    // `15"`: inches, unless a quotation is waiting for its end.
                    if c == '"'
                        && !state.double_open
                        && state.prev.is_some_and(|p| p.is_ascii_digit())
                    {
                        return false;
                    }
                    state.double_open = false;
                    Some(double_close)
                }
                Role::Unclear => None,
            };
            match expected {
                Some(expected) if expected != c => {
                    self.find(FindingKind::Quotes, at, old, Some(expected));
                }
                None if c != double_open && c != double_close => {
                    self.find(FindingKind::Quotes, at, old, None);
                }
                _ => {}
            }
            return role == Role::Opening;
        }
        if is_single(c) {
            let role = Self::role(state, next);
            let expected = match role {
                Role::Opening => {
                    state.single_open = true;
                    Some(single_open)
                }
                Role::Closing => {
                    state.single_open = false;
                    Some(single_close)
                }
                Role::Unclear => None,
            };
            match expected {
                Some(expected) if expected != c => {
                    self.find(FindingKind::Quotes, at, old, Some(expected));
                }
                None if c != single_open && c != single_close => {
                    self.find(FindingKind::Quotes, at, old, None);
                }
                _ => {}
            }
            return role == Role::Opening;
        }
        let letter_before = state.prev.is_some_and(char::is_alphanumeric);
        let letter_behind = next.is_some_and(char::is_alphanumeric);
        if c == APOSTROPHE {
            // An apostrophe, unless it ends a single quotation: `‚So’`. Behind a sibilant
            // it is the apostrophe of a genitive, `‚Hans’ Haus‘`.
            let genitive = state
                .prev
                .is_some_and(|p| matches!(p, 's' | 'ß' | 'x' | 'z' | 'S' | 'X' | 'Z'));
            if !letter_behind
                && !genitive
                && state.single_open
                && Self::role(state, next) == Role::Closing
            {
                state.single_open = false;
                self.find(FindingKind::Quotes, at, old, Some(single_close));
            }
            return false;
        }
        if c != '\'' || state.address {
            return false;
        }
        match Self::role(state, next) {
            // `'ne Menge`, `'s ist spät`: a word that lost its start.
            Role::Opening if elided(&self.text[at + 1..]) => {
                self.find(FindingKind::Quotes, at, old, Some(APOSTROPHE));
                false
            }
            Role::Opening => {
                state.single_open = true;
                self.find(FindingKind::Quotes, at, old, Some(single_open));
                true
            }
            // `geht's`, also inside a quotation.
            Role::Closing if letter_before && letter_behind => {
                self.find(FindingKind::Quotes, at, old, Some(APOSTROPHE));
                false
            }
            Role::Closing if state.single_open => {
                state.single_open = false;
                self.find(FindingKind::Quotes, at, old, Some(single_close));
                false
            }
            // `Hans' Haus`.
            Role::Closing if letter_before => {
                self.find(FindingKind::Quotes, at, old, Some(APOSTROPHE));
                false
            }
            Role::Closing | Role::Unclear => {
                self.find(FindingKind::Quotes, at, old, None);
                false
            }
        }
    }

    /// Reads `c` at the byte offset `at` of the paragraph as a dash, if it is one.
    fn dash(&mut self, state: &mut State, at: usize, c: char, next: Option<char>) {
        let Some((dash, other)) = self.marks.dash else {
            return;
        };
        if c == '-' {
            if state.hyphens > 0 {
                // Inside a run that was read at its first hyphen.
                state.hyphens -= 1;
                return;
            }
            let run = self.text.as_bytes()[at..]
                .iter()
                .take_while(|b| **b == b'-')
                .count();
            state.hyphens = run - 1;
            // A hyphen at the start of a line is a list mark or a rule, never a dash.
            if !state.text_on_line {
                return;
            }
            match run {
                // ` - `: a hyphen between blanks.
                1 if matches!(state.prev, Some(' ' | '\t')) && blank(next) => {
                    self.find(FindingKind::Dash, at, "-", Some(dash));
                }
                2 if !state.address => self.find(FindingKind::Dash, at, "--", Some(dash)),
                _ => {}
            }
            return;
        }
        if c != other {
            return;
        }
        let mut old = [0; 4];
        let old: &str = c.encode_utf8(&mut old);
        let apart = blank(state.prev) && blank(next);
        if apart {
            self.find(FindingKind::Dash, at, old, Some(dash));
        } else if other == '—' && !state.address {
            // An em dash without blanks: whether blanks belong there decides the author.
            // An en dash without blanks is the dash of `10–12` and stays.
            self.find(FindingKind::Dash, at, old, None);
        }
    }
}

/// Keeps track of the run of characters without white space that `c`, the first
/// character of `rest`, goes on or begins: whether it reads like an address.
fn word(state: &mut State, rest: &str, c: char) {
    if c.is_whitespace() || c == char::from(MASK) {
        state.word = 0;
        state.address = false;
        return;
    }
    if state.word == 0 {
        let rest = rest.strip_prefix('<').unwrap_or(rest).as_bytes();
        let starts = |prefix: &[u8]| {
            rest.get(..prefix.len())
                .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
        };
        state.address = starts(b"www.") || starts(b"mailto:");
    }
    state.word += c.len_utf8();
    if rest.starts_with("://") || state.word > MAX_SPAN {
        state.address = true;
    }
}
