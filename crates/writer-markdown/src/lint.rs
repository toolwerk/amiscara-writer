//! Linter with a basic set of rules for Markdown, with their default
//! options (`docs/einstellungen.md`, section `[lint]`).
//!
//! [`lint`] reads the document once and gives one [`LintHint`] per finding,
//! with a German message, its place and, where a rule can repair it, the
//! change that does. Inside code blocks, front matter and HTML blocks no rule
//! about Markdown syntax applies. The linter never changes the text itself.

use comrak::nodes::{AstNode, ListType, NodeValue, Sourcepos};
use comrak::{Arena, parse_document};
use std::collections::HashMap;

use crate::parse::{options, plain_text};
use crate::position::{LineIndex, Pos};
use crate::toc::TextEdit;

/// A rule of the linter, with an ID and a name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum LintRule {
    HeadingIncrement,
    UlStyle,
    NoTrailingSpaces,
    NoHardTabs,
    NoReversedLinks,
    NoMultipleBlanks,
    NoMissingSpaceAtx,
    NoMultipleSpaceAtx,
    BlanksAroundHeadings,
    HeadingStartLeft,
    NoDuplicateHeading,
    SingleTitle,
    NoTrailingPunctuation,
    NoMultipleSpaceBlockquote,
    BlanksAroundFences,
    BlanksAroundLists,
    NoBareUrls,
    NoSpaceInEmphasis,
    NoSpaceInCode,
    NoSpaceInLinks,
    FencedCodeLanguage,
    NoEmptyLinks,
    NoAltText,
    SingleTrailingNewline,
    BlanksAroundTables,
}

impl LintRule {
    /// All rules, ordered by ID.
    pub const ALL: [Self; 25] = [
        Self::HeadingIncrement,
        Self::UlStyle,
        Self::NoTrailingSpaces,
        Self::NoHardTabs,
        Self::NoReversedLinks,
        Self::NoMultipleBlanks,
        Self::NoMissingSpaceAtx,
        Self::NoMultipleSpaceAtx,
        Self::BlanksAroundHeadings,
        Self::HeadingStartLeft,
        Self::NoDuplicateHeading,
        Self::SingleTitle,
        Self::NoTrailingPunctuation,
        Self::NoMultipleSpaceBlockquote,
        Self::BlanksAroundFences,
        Self::BlanksAroundLists,
        Self::NoBareUrls,
        Self::NoSpaceInEmphasis,
        Self::NoSpaceInCode,
        Self::NoSpaceInLinks,
        Self::FencedCodeLanguage,
        Self::NoEmptyLinks,
        Self::NoAltText,
        Self::SingleTrailingNewline,
        Self::BlanksAroundTables,
    ];

    /// ID of the rule, e.g. `"MD009"`.
    #[must_use]
    pub fn id(self) -> &'static str {
        self.info().0
    }

    /// Name of the rule, e.g. `"no-trailing-spaces"`.
    #[must_use]
    pub fn name(self) -> &'static str {
        self.info().1
    }

    /// The rule can repair its findings ([`LintHint::fix`]).
    #[must_use]
    pub fn fixable(self) -> bool {
        self.info().2
    }

    fn info(self) -> (&'static str, &'static str, bool) {
        match self {
            Self::HeadingIncrement => ("MD001", "heading-increment", false),
            Self::UlStyle => ("MD004", "ul-style", true),
            Self::NoTrailingSpaces => ("MD009", "no-trailing-spaces", true),
            Self::NoHardTabs => ("MD010", "no-hard-tabs", true),
            Self::NoReversedLinks => ("MD011", "no-reversed-links", true),
            Self::NoMultipleBlanks => ("MD012", "no-multiple-blanks", true),
            Self::NoMissingSpaceAtx => ("MD018", "no-missing-space-atx", true),
            Self::NoMultipleSpaceAtx => ("MD019", "no-multiple-space-atx", true),
            Self::BlanksAroundHeadings => ("MD022", "blanks-around-headings", true),
            Self::HeadingStartLeft => ("MD023", "heading-start-left", true),
            Self::NoDuplicateHeading => ("MD024", "no-duplicate-heading", false),
            Self::SingleTitle => ("MD025", "single-title", false),
            Self::NoTrailingPunctuation => ("MD026", "no-trailing-punctuation", true),
            Self::NoMultipleSpaceBlockquote => ("MD027", "no-multiple-space-blockquote", true),
            Self::BlanksAroundFences => ("MD031", "blanks-around-fences", true),
            Self::BlanksAroundLists => ("MD032", "blanks-around-lists", true),
            Self::NoBareUrls => ("MD034", "no-bare-urls", true),
            Self::NoSpaceInEmphasis => ("MD037", "no-space-in-emphasis", true),
            Self::NoSpaceInCode => ("MD038", "no-space-in-code", true),
            Self::NoSpaceInLinks => ("MD039", "no-space-in-links", true),
            Self::FencedCodeLanguage => ("MD040", "fenced-code-language", false),
            Self::NoEmptyLinks => ("MD042", "no-empty-links", false),
            Self::NoAltText => ("MD045", "no-alt-text", false),
            Self::SingleTrailingNewline => ("MD047", "single-trailing-newline", true),
            Self::BlanksAroundTables => ("MD058", "blanks-around-tables", true),
        }
    }

    /// The rule with this ID or name, case ignored (`"md009"`,
    /// `"No-Trailing-Spaces"`); `None` for an unknown key.
    #[must_use]
    pub fn from_key(key: &str) -> Option<Self> {
        let key = key.trim();
        Self::ALL
            .into_iter()
            .find(|r| r.id().eq_ignore_ascii_case(key) || r.name().eq_ignore_ascii_case(key))
    }

    fn bit(self) -> u32 {
        1 << (self as u32)
    }
}

/// The rules switched on. The default has all of them on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LintRules {
    on: u32,
}

impl Default for LintRules {
    fn default() -> Self {
        let mut rules = Self::none();
        for rule in LintRule::ALL {
            rules.set(rule, true);
        }
        rules
    }
}

impl LintRules {
    /// No rule on.
    #[must_use]
    pub fn none() -> Self {
        Self { on: 0 }
    }

    pub fn set(&mut self, rule: LintRule, on: bool) {
        if on {
            self.on |= rule.bit();
        } else {
            self.on &= !rule.bit();
        }
    }

    #[must_use]
    pub fn is_on(&self, rule: LintRule) -> bool {
        self.on & rule.bit() != 0
    }

    /// The rules switched on, ordered by ID.
    pub fn active(&self) -> impl Iterator<Item = LintRule> + '_ {
        LintRule::ALL.into_iter().filter(|r| self.is_on(*r))
    }
}

/// A finding of the linter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LintHint {
    pub rule: LintRule,
    /// What is wrong, in German.
    pub message: String,
    /// The place in the text.
    pub pos: Pos,
    /// Change that repairs the finding, in editor positions; `None` if the
    /// rule cannot repair it.
    pub fix: Option<TextEdit>,
}

/// Checks `text` after the rules switched on in `rules`. Never fails; the
/// hints come ordered by position.
#[must_use]
pub fn lint(text: &str, rules: &LintRules) -> Vec<LintHint> {
    if rules.active().next().is_none() {
        return Vec::new();
    }
    let (body, has_bom) = match text.strip_prefix('\u{feff}') {
        Some(rest) => (rest, true),
        None => (text, false),
    };
    let arena = Arena::new();
    let root = parse_document(&arena, body, &options());
    let mut ctx = Ctx::new(body, has_bom, root, *rules);
    ctx.lines_rules();
    ctx.headings(root);
    ctx.lists(root);
    ctx.blocks(root);
    ctx.inlines(root);
    ctx.trailing_newline();
    let mut hints = ctx.hints;
    hints.sort_by_key(|h| (h.pos.bytes.start, h.pos.bytes.end, h.rule));
    hints
}

/// A line: start, end of its content and start of the next line.
#[derive(Clone, Copy)]
struct Line {
    start: usize,
    end: usize,
    next: usize,
}

/// What a line belongs to.
#[derive(Clone, Copy, Default)]
struct Kind {
    code: bool,
    front: bool,
    html: bool,
    quote: bool,
    /// Inside a list item within a quote: indentation belongs to the item.
    quote_item: bool,
    table: bool,
}

impl Kind {
    /// No rule about Markdown syntax applies.
    fn literal(self) -> bool {
        self.code || self.front || self.html
    }
}

struct Ctx<'a> {
    body: &'a str,
    index: LineIndex<'a>,
    lines: Vec<Line>,
    kinds: Vec<Kind>,
    /// First line after the front matter (0-based).
    first: usize,
    /// Front matter with a `title`.
    front_title: bool,
    /// Byte ranges of code spans, inline HTML and math: no syntax inside.
    masks: Vec<(usize, usize)>,
    /// Byte ranges of emphasis comrak recognized.
    emphasis: Vec<(usize, usize)>,
    /// Bytes of list markers.
    markers: Vec<usize>,
    /// The document starts with a heading of level 1 (after front matter).
    starts_with_title: bool,
    rules: LintRules,
    hints: Vec<LintHint>,
}

const MAX_BLANKS: usize = 1;
const BR_SPACES: usize = 2;
const TAB_STOP: usize = 4;
const PUNCTUATION: &[char] = &['.', ',', ';', ':', '!', '。', '，', '；', '：', '！'];

impl<'a> Ctx<'a> {
    fn new(body: &'a str, has_bom: bool, root: &'a AstNode<'a>, rules: LintRules) -> Self {
        let lines = split_lines(body);
        let mut ctx = Ctx {
            body,
            index: LineIndex::new(body, has_bom),
            kinds: vec![Kind::default(); lines.len()],
            lines,
            first: 0,
            front_title: false,
            masks: Vec::new(),
            emphasis: Vec::new(),
            markers: Vec::new(),
            starts_with_title: false,
            rules,
            hints: Vec::new(),
        };
        let mut shifts = HashMap::new();
        for node in root.descendants() {
            let ast = node.data();
            let sp = ast.sourcepos;
            if sp.start.line == 0 {
                continue;
            }
            match &ast.value {
                NodeValue::CodeBlock(c) => {
                    let end = if c.fenced {
                        sp.end.line
                    } else {
                        ctx.last_text_line(sp)
                    };
                    ctx.mark(sp.start.line, end, |k| k.code = true);
                }
                NodeValue::HtmlBlock(_) => {
                    let end = ctx.last_text_line(sp);
                    ctx.mark(sp.start.line, end, |k| k.html = true);
                }
                NodeValue::FrontMatter(f) => {
                    let end = ctx.last_text_line(sp);
                    ctx.mark(sp.start.line, end, |k| k.front = true);
                    ctx.first = end;
                    ctx.front_title = f.lines().any(is_title_line);
                }
                NodeValue::BlockQuote | NodeValue::Alert(_) | NodeValue::MultilineBlockQuote(_) => {
                    let end = ctx.last_text_line(sp);
                    ctx.mark(sp.start.line, end, |k| k.quote = true);
                }
                NodeValue::Item(_) => {
                    let end = ctx.last_text_line(sp);
                    if in_quote(node) {
                        ctx.mark(sp.start.line, end, |k| k.quote_item = true);
                    }
                    let bytes = body.as_bytes();
                    let mut at = ctx.byte(sp.start.line, sp.start.column);
                    while at < bytes.len() && matches!(bytes[at], b' ' | b'\t') {
                        at += 1;
                    }
                    ctx.markers.push(at);
                }
                NodeValue::Table(_) => {
                    let end = ctx.last_text_line(sp);
                    ctx.mark(sp.start.line, end, |k| k.table = true);
                }
                NodeValue::Emph | NodeValue::Strong => {
                    let range = ctx.range(inline_pos(node, &mut shifts));
                    ctx.emphasis.push(range);
                }
                NodeValue::Code(_) | NodeValue::HtmlInline(_) | NodeValue::Math(_) => {
                    let (s, e) = ctx.range(inline_pos(node, &mut shifts));
                    ctx.masks.push((s, e));
                }
                _ => {}
            }
        }
        let mut blocks: Vec<_> = root
            .children()
            .filter(|n| {
                n.data().sourcepos.start.line > 0
                    && !matches!(n.data().value, NodeValue::FrontMatter(_))
            })
            .collect();
        blocks.sort_by_key(|n| n.data().sourcepos.start);
        // The first block (after front matter and blank
        // lines) is the title.
        ctx.starts_with_title = blocks
            .first()
            .is_some_and(|n| matches!(n.data().value, NodeValue::Heading(h) if h.level == 1));
        ctx
    }

    // Helpers

    /// Marks the 1-based lines `start..=end`.
    fn mark(&mut self, start: usize, end: usize, set: impl Fn(&mut Kind)) {
        for l in start.saturating_sub(1)..end.min(self.lines.len()) {
            set(&mut self.kinds[l]);
        }
    }

    /// Last 1-based line of a block that is not blank (comrak counts blank
    /// lines after some blocks to them).
    fn last_text_line(&self, sp: Sourcepos) -> usize {
        let mut end = sp.end.line.min(self.lines.len());
        while end > sp.start.line && self.blank(end - 1) {
            end -= 1;
        }
        end
    }

    /// Byte offset of a 1-based line and column of comrak.
    fn byte(&self, line: usize, column: usize) -> usize {
        match self.lines.get(line.saturating_sub(1)) {
            Some(l) => (l.start + column.saturating_sub(1)).min(self.body.len()),
            None => self.body.len(),
        }
    }

    /// Byte range of a node, end behind its last character.
    fn range(&self, sp: Sourcepos) -> (usize, usize) {
        let mut start = self.byte(sp.start.line, sp.start.column);
        while !self.body.is_char_boundary(start) {
            start -= 1;
        }
        let mut end = (self.byte(sp.end.line, sp.end.column) + 1).min(self.body.len());
        while !self.body.is_char_boundary(end) {
            end += 1;
        }
        (start, end.max(start))
    }

    fn text(&self, l: usize) -> &'a str {
        let line = self.lines[l];
        &self.body[line.start..line.end]
    }

    /// Only spaces and tabs count as blank, as in Markdown.
    fn blank(&self, l: usize) -> bool {
        self.text(l).trim_matches([' ', '\t']).is_empty()
    }

    /// Line break after line `l`; the last line has none, then the one
    /// before it or `\n`.
    fn newline_after(&self, l: usize) -> &'a str {
        let mut i = l.min(self.lines.len().saturating_sub(1));
        loop {
            let Some(line) = self.lines.get(i) else {
                return "\n";
            };
            if line.next > line.end {
                return &self.body[line.end..line.next];
            }
            if i == 0 {
                return "\n";
            }
            i -= 1;
        }
    }

    /// Line `l` has a blank line or the start of the document above it.
    fn blank_above(&self, l: usize) -> bool {
        l <= self.first || self.blank(l - 1)
    }

    /// Line `l` has a blank line or the end of the document below it.
    fn blank_below(&self, l: usize) -> bool {
        l + 1 >= self.lines.len() || self.blank(l + 1)
    }

    fn on(&self, rule: LintRule) -> bool {
        self.rules.is_on(rule)
    }

    /// Adds a hint for `start..end` (bytes of the body); `fix` replaces a
    /// byte range with a text.
    fn hint(
        &mut self,
        rule: LintRule,
        (start, end): (usize, usize),
        message: String,
        fix: Option<(usize, usize, String)>,
    ) {
        let fix = fix.map(|(s, e, insert)| {
            let at = self.index.pos(s, e).editor;
            TextEdit {
                from: at.start,
                to: at.end,
                insert,
            }
        });
        self.hints.push(LintHint {
            rule,
            message,
            pos: self.index.pos(start, end),
            fix,
        });
    }

    /// Hint on the whole line `l`.
    fn line_range(&self, l: usize) -> (usize, usize) {
        (self.lines[l].start, self.lines[l].end)
    }

    /// Blank line missing above line `l` (`what` names the block).
    fn need_blank_above(&mut self, rule: LintRule, l: usize, what: &str) {
        if self.blank_above(l) {
            return;
        }
        let at = self.lines[l].start;
        let nl = self.newline_after(l - 1).to_owned();
        self.hint(
            rule,
            self.line_range(l),
            format!("Leerzeile vor {what} fehlt"),
            Some((at, at, nl)),
        );
    }

    /// Blank line missing below line `l`, `at` is the line the hint marks.
    fn need_blank_below(&mut self, rule: LintRule, l: usize, at: usize, what: &str) {
        if self.blank_below(l) {
            return;
        }
        let insert = self.lines[l + 1].start;
        let nl = self.newline_after(l).to_owned();
        self.hint(
            rule,
            self.line_range(at),
            format!("Leerzeile nach {what} fehlt"),
            Some((insert, insert, nl)),
        );
    }

    /// The line `l` with code spans, inline HTML and math replaced by `x`.
    fn masked(&self, l: usize) -> Vec<u8> {
        let line = self.lines[l];
        let mut bytes = self.body.as_bytes()[line.start..line.end].to_vec();
        for &(s, e) in &self.masks {
            let (s, e) = (s.max(line.start), e.min(line.end));
            for b in bytes
                .iter_mut()
                .take(e.saturating_sub(line.start))
                .skip(s.saturating_sub(line.start))
            {
                *b = b'x';
            }
        }
        bytes
    }

    // Rules on lines

    fn lines_rules(&mut self) {
        let mut blanks: Option<(usize, usize)> = None;
        for l in 0..self.lines.len() {
            let kind = self.kinds[l];
            if !kind.code && !kind.front {
                self.trailing_spaces(l);
            }
            if !kind.front {
                self.hard_tabs(l);
            }
            if kind.literal() {
                self.multiple_blanks(blanks.take());
                continue;
            }
            if self.blank(l) {
                blanks = Some(blanks.map_or((l, l), |(s, _)| (s, l)));
            } else {
                self.multiple_blanks(blanks.take());
            }
            self.missing_space_atx(l);
            if kind.quote {
                self.blockquote_spaces(l);
            }
            let masked = self.masked(l);
            self.reversed_links(l, &masked);
            self.emphasis_spaces(l, &masked);
        }
        self.multiple_blanks(blanks.take());
    }

    fn trailing_spaces(&mut self, l: usize) {
        if !self.on(LintRule::NoTrailingSpaces) {
            return;
        }
        let text = self.text(l);
        let kept = text.trim_end_matches([' ', '\t']).len();
        let count = text.len() - kept;
        // Exactly two spaces make a line break.
        if count == 0 || (count == BR_SPACES && text[kept..].bytes().all(|b| b == b' ')) {
            return;
        }
        let start = self.lines[l].start + kept;
        let end = self.lines[l].end;
        // More than two spaces before a line with text also make a line
        // break: keep it with exactly two.
        let breaks = text[kept..].ends_with("  ") && kept > 0 && !self.blank_below(l);
        let insert = if breaks {
            " ".repeat(BR_SPACES)
        } else {
            String::new()
        };
        self.hint(
            LintRule::NoTrailingSpaces,
            (start, end),
            format!("{count} Leerzeichen am Zeilenende, erlaubt sind keins oder {BR_SPACES} für einen Zeilenumbruch"),
            Some((start, end, insert)),
        );
    }

    fn hard_tabs(&mut self, l: usize) {
        if !self.on(LintRule::NoHardTabs) {
            return;
        }
        let base = self.lines[l].start;
        let bytes = self.text(l).as_bytes();
        let mut runs = Vec::new();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] != b'\t' {
                i += 1;
                continue;
            }
            let start = i;
            while i < bytes.len() && bytes[i] == b'\t' {
                i += 1;
            }
            runs.push((base + start, base + i));
        }
        let line = self.text(l);
        for (s, e) in runs {
            // Spaces up to the next tab stop of 4 columns, as Markdown reads
            // a tab: indentation of lists and code stays the same.
            let mut column = line[..s - base].chars().fold(0, |c, ch| {
                if ch == '\t' {
                    c + TAB_STOP - c % TAB_STOP
                } else {
                    c + 1
                }
            });
            let start = column;
            for _ in s..e {
                column += TAB_STOP - column % TAB_STOP;
            }
            self.hint(
                LintRule::NoHardTabs,
                (s, e),
                "Tabulator statt Leerzeichen".to_owned(),
                Some((s, e, " ".repeat(column - start))),
            );
        }
    }

    /// `run` holds the first and last line of blank lines in a row.
    fn multiple_blanks(&mut self, run: Option<(usize, usize)>) {
        let Some((first, last)) = run else { return };
        let count = last - first + 1;
        if count <= MAX_BLANKS || !self.on(LintRule::NoMultipleBlanks) {
            return;
        }
        let start = self.lines[first + MAX_BLANKS].start;
        let end = self.lines[last].next;
        self.hint(
            LintRule::NoMultipleBlanks,
            (start, self.lines[last].end),
            format!("{count} Leerzeilen hintereinander, erlaubt ist {MAX_BLANKS}"),
            Some((start, end, String::new())),
        );
    }

    fn missing_space_atx(&mut self, l: usize) {
        if !self.on(LintRule::NoMissingSpaceAtx) {
            return;
        }
        let text = self.text(l);
        let hashes = text.bytes().take_while(|&b| b == b'#').count();
        let rest = &text[hashes..];
        if hashes == 0
            || rest.is_empty()
            || rest.starts_with([' ', '\t', '\u{fe0f}'])
            || text.trim_end().ends_with('#')
        {
            return;
        }
        let at = self.lines[l].start + hashes;
        let start = self.lines[l].start;
        if self.masks.iter().any(|&(s, e)| s <= start && start < e) {
            return;
        }
        self.hint(
            LintRule::NoMissingSpaceAtx,
            self.line_range(l),
            "Kein Leerzeichen nach # in der Überschrift".to_owned(),
            Some((at, at, " ".to_owned())),
        );
    }

    fn blockquote_spaces(&mut self, l: usize) {
        // In a list inside the quote the spaces indent the item.
        if !self.on(LintRule::NoMultipleSpaceBlockquote) || self.kinds[l].quote_item {
            return;
        }
        let base = self.lines[l].start;
        let bytes = self.text(l).as_bytes();
        let mut i = bytes.iter().take(3).take_while(|&&b| b == b' ').count();
        while bytes.get(i) == Some(&b'>') {
            i += 1;
            let spaces = bytes[i..].iter().take_while(|&&b| b == b' ').count();
            let after = i + spaces;
            if spaces >= 2 && after < bytes.len() && bytes[after] != b'>' {
                let (s, e) = (base + i, base + after);
                self.hint(
                    LintRule::NoMultipleSpaceBlockquote,
                    (s, e),
                    "Mehr als ein Leerzeichen nach > im Zitat".to_owned(),
                    Some((s, e, " ".to_owned())),
                );
                return;
            }
            i = after;
        }
    }

    fn reversed_links(&mut self, l: usize, bytes: &[u8]) {
        if !self.on(LintRule::NoReversedLinks) {
            return;
        }
        let base = self.lines[l].start;
        let mut found = Vec::new();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] != b'(' || (i > 0 && bytes[i - 1] == b'\\') {
                i += 1;
                continue;
            }
            let Some(close) = (i + 1..bytes.len()).find(|&j| matches!(bytes[j], b'(' | b')'))
            else {
                break;
            };
            if bytes[close] == b'(' || close == i + 1 || bytes.get(close + 1) != Some(&b'[') {
                i = close.max(i + 1);
                continue;
            }
            let open = close + 1;
            let Some(end) = (open + 1..bytes.len()).find(|&j| bytes[j] == b']') else {
                break;
            };
            if end == open + 1
                || matches!(bytes[open + 1], b'^' | b'[')
                || bytes.get(end + 1) == Some(&b'(')
            {
                i = end + 1;
                continue;
            }
            found.push((i, close, open, end));
            i = end + 1;
        }
        for (start, close, open, end) in found {
            let text = &self.body[base + start + 1..base + close];
            let target = &self.body[base + open + 1..base + end];
            let (s, e) = (base + start, base + end + 1);
            self.hint(
                LintRule::NoReversedLinks,
                (s, e),
                "Link verdreht: (Text)[Ziel] statt [Text](Ziel)".to_owned(),
                Some((s, e, format!("[{text}]({target})"))),
            );
        }
    }

    fn emphasis_spaces(&mut self, l: usize, bytes: &[u8]) {
        // `*` in cells may stand alone; fixing would join cells.
        if !self.on(LintRule::NoSpaceInEmphasis) || self.kinds[l].table {
            return;
        }
        let base = self.lines[l].start;
        // Runs of `*` or `_` that are not escaped: start, end.
        let mut runs: Vec<(usize, usize)> = Vec::new();
        let mut i = 0;
        while i < bytes.len() {
            let b = bytes[i];
            if b == b'\\' {
                i += 2;
                continue;
            }
            if b != b'*' && b != b'_' {
                i += 1;
                continue;
            }
            let start = i;
            while i < bytes.len() && bytes[i] == b {
                i += 1;
            }
            // List markers and thematic breaks at the start of the line.
            let lead = bytes[..start]
                .iter()
                .all(|c| matches!(c, b' ' | b'\t' | b'>'));
            if b == b'*' && lead && bytes.get(i).is_none_or(|c| matches!(c, b' ' | b'\t')) {
                continue;
            }
            if self.markers.contains(&(base + start)) {
                continue;
            }
            if i - start <= 3 {
                runs.push((start, i));
            }
        }
        let word = |c: Option<&u8>| c.is_some_and(|c| c.is_ascii_alphanumeric() || *c >= 0x80);
        let mut found = Vec::new();
        let mut k = 0;
        while k < runs.len() {
            let (os, oe) = runs[k];
            let pair = runs[k + 1..]
                .iter()
                .position(|&(s, e)| bytes[s] == bytes[os] && e - s == oe - os)
                .map(|p| k + 1 + p);
            let Some(j) = pair else {
                k += 1;
                continue;
            };
            let (cs, ce) = runs[j];
            let inner = &bytes[oe..cs];
            let lead = inner
                .iter()
                .take_while(|c| matches!(c, b' ' | b'\t'))
                .count();
            let trail = inner
                .iter()
                .rev()
                .take_while(|c| matches!(c, b' ' | b'\t'))
                .count();
            let flanked =
                !word(os.checked_sub(1).and_then(|p| bytes.get(p))) && !word(bytes.get(ce));
            // `2 * 3 * 4` is arithmetic, not emphasis.
            let before = bytes[..os]
                .iter()
                .rev()
                .find(|c| !matches!(c, b' ' | b'\t'));
            let after = bytes[ce..].iter().find(|c| !matches!(c, b' ' | b'\t'));
            let arithmetic =
                before.is_some_and(u8::is_ascii_digit) && after.is_some_and(u8::is_ascii_digit);
            // Inside emphasis comrak recognized the markers are text or delimiters.
            let parsed = self
                .emphasis
                .iter()
                .any(|&(s, e)| s <= base + os && base + ce <= e);
            if flanked && !arithmetic && !parsed && lead < inner.len() && (lead > 0 || trail > 0) {
                found.push((os, oe, cs, ce, lead, trail));
                k = j + 1;
            } else {
                k += 1;
            }
        }
        for (os, oe, cs, ce, lead, trail) in found {
            let marker = &self.body[base + os..base + oe];
            let inner = &self.body[base + oe + lead..base + cs - trail];
            self.hint(
                LintRule::NoSpaceInEmphasis,
                (base + os, base + ce),
                "Leerzeichen innerhalb der Hervorhebung".to_owned(),
                Some((base + os, base + ce, format!("{marker}{inner}{marker}"))),
            );
        }
    }

    // Rules on blocks

    fn headings(&mut self, root: &'a AstNode<'a>) {
        let mut headings: Vec<&'a AstNode<'a>> = root
            .descendants()
            .filter(|n| {
                matches!(n.data().value, NodeValue::Heading(_)) && n.data().sourcepos.start.line > 0
            })
            .collect();
        headings.sort_by_key(|n| n.data().sourcepos.start);
        let mut previous: Option<u8> = None;
        let mut seen: Vec<String> = Vec::new();
        let mut titles = 0;
        for node in headings {
            let ast = node.data();
            let NodeValue::Heading(h) = ast.value else {
                continue;
            };
            let sp = ast.sourcepos;
            let (first, last) = (sp.start.line - 1, self.last_text_line(sp) - 1);
            let top = is_top_level(node);
            let text = plain_text(node);

            if self.on(LintRule::HeadingIncrement)
                && let Some(prev) = previous
                && h.level > prev + 1
            {
                self.hint(
                    LintRule::HeadingIncrement,
                    self.line_range(first),
                    format!(
                        "Überschrift springt von Ebene {prev} auf {}, erwartet ist höchstens {}",
                        h.level,
                        prev + 1
                    ),
                    None,
                );
            }
            previous = Some(h.level);

            if self.on(LintRule::NoDuplicateHeading) && !text.is_empty() {
                if seen.contains(&text) {
                    self.hint(
                        LintRule::NoDuplicateHeading,
                        self.line_range(first),
                        format!("Die Überschrift „{text}“ gibt es schon"),
                        None,
                    );
                } else {
                    seen.push(text.clone());
                }
            }

            if h.level == 1 && self.on(LintRule::SingleTitle) {
                if self.front_title {
                    self.hint(
                        LintRule::SingleTitle,
                        self.line_range(first),
                        "Der Titel steht schon in der Front Matter, Überschrift der Ebene 1 doppelt".to_owned(),
                        None,
                    );
                } else if titles > 0 && self.starts_with_title {
                    self.hint(
                        LintRule::SingleTitle,
                        self.line_range(first),
                        "Mehr als eine Überschrift der Ebene 1".to_owned(),
                        None,
                    );
                }
            }
            if h.level == 1 {
                titles += 1;
            }

            if !h.setext {
                self.multiple_space_atx(first, sp);
            }
            self.trailing_punctuation(
                if h.setext {
                    last.saturating_sub(1).max(first)
                } else {
                    first
                },
                h.setext,
            );
            if top {
                if self.on(LintRule::BlanksAroundHeadings) {
                    self.need_blank_above(LintRule::BlanksAroundHeadings, first, "der Überschrift");
                    self.need_blank_below(
                        LintRule::BlanksAroundHeadings,
                        last,
                        first,
                        "der Überschrift",
                    );
                }
                self.heading_start_left(first);
            }
        }
    }

    fn multiple_space_atx(&mut self, l: usize, sp: Sourcepos) {
        if !self.on(LintRule::NoMultipleSpaceAtx) {
            return;
        }
        let start = self
            .byte(sp.start.line, sp.start.column)
            .max(self.lines[l].start);
        let line = &self.body[start..self.lines[l].end];
        let indent = line.len() - line.trim_start_matches([' ', '\t']).len();
        let rest = &line[indent..];
        let hashes = rest.bytes().take_while(|&b| b == b'#').count();
        let after = &rest[hashes..];
        let spaces = after.len() - after.trim_start_matches([' ', '\t']).len();
        if hashes == 0 || spaces < 2 || after.trim_matches([' ', '\t', '#']).is_empty() {
            return;
        }
        let s = start + indent + hashes;
        self.hint(
            LintRule::NoMultipleSpaceAtx,
            self.line_range(l),
            "Mehr als ein Leerzeichen nach # in der Überschrift".to_owned(),
            Some((s, s + spaces, " ".to_owned())),
        );
    }

    fn trailing_punctuation(&mut self, l: usize, setext: bool) {
        if !self.on(LintRule::NoTrailingPunctuation) {
            return;
        }
        let line = self.text(l);
        let mut content = line.trim_end_matches([' ', '\t']);
        if !setext {
            // Closing sequence of `#`, separated by a blank.
            let without = content.trim_end_matches('#');
            if without.len() < content.len() && without.ends_with([' ', '\t']) {
                content = without.trim_end_matches([' ', '\t']);
            }
        }
        let text = content.trim_end_matches(PUNCTUATION);
        if text.len() == content.len() || text.ends_with('\\') || ends_with_entity(content) {
            return;
        }
        // A heading of only `#` and punctuation has no text.
        if text.trim_start_matches([' ', '\t', '#']).is_empty() {
            return;
        }
        let Some(mark) = content[text.len()..].chars().next() else {
            return;
        };
        let base = self.lines[l].start;
        self.hint(
            LintRule::NoTrailingPunctuation,
            self.line_range(l),
            format!("Satzzeichen „{mark}“ am Ende der Überschrift"),
            Some((base + text.len(), base + content.len(), String::new())),
        );
    }

    fn heading_start_left(&mut self, l: usize) {
        if !self.on(LintRule::HeadingStartLeft) {
            return;
        }
        let text = self.text(l);
        let indent = text.len() - text.trim_start_matches([' ', '\t']).len();
        if indent == 0 {
            return;
        }
        let s = self.lines[l].start;
        self.hint(
            LintRule::HeadingStartLeft,
            self.line_range(l),
            "Überschrift ist eingerückt".to_owned(),
            Some((s, s + indent, String::new())),
        );
    }

    fn lists(&mut self, root: &'a AstNode<'a>) {
        let mut expected: Option<u8> = None;
        let mut markers = Vec::new();
        for node in root.descendants() {
            let NodeValue::List(list) = &node.data().value else {
                continue;
            };
            let sp = node.data().sourcepos;
            if sp.start.line == 0 {
                continue;
            }
            if is_top_level(node) && self.on(LintRule::BlanksAroundLists) {
                let (first, last) = (sp.start.line - 1, self.last_text_line(sp) - 1);
                self.need_blank_above(LintRule::BlanksAroundLists, first, "der Liste");
                self.need_blank_below(LintRule::BlanksAroundLists, last, last, "der Liste");
            }
            if list.list_type != ListType::Bullet {
                continue;
            }
            let want = *expected.get_or_insert(list.bullet_char);
            if want == list.bullet_char {
                continue;
            }
            for item in node.children() {
                let isp = item.data().sourcepos;
                let mut at = self.byte(isp.start.line, isp.start.column);
                let bytes = self.body.as_bytes();
                while at < bytes.len() && matches!(bytes[at], b' ' | b'\t') {
                    at += 1;
                }
                if bytes.get(at) == Some(&list.bullet_char) {
                    markers.push((at, list.bullet_char, want));
                }
            }
        }
        if !self.on(LintRule::UlStyle) {
            return;
        }
        for (at, have, want) in markers {
            let (have, want) = (char::from(have), char::from(want));
            self.hint(
                LintRule::UlStyle,
                (at, at + 1),
                format!("Aufzählungszeichen „{have}“, im Dokument gilt „{want}“"),
                Some((at, at + 1, want.to_string())),
            );
        }
    }

    fn blocks(&mut self, root: &'a AstNode<'a>) {
        for node in root.descendants() {
            let ast = node.data();
            let sp = ast.sourcepos;
            if sp.start.line == 0 {
                continue;
            }
            match &ast.value {
                NodeValue::CodeBlock(c) if c.fenced => {
                    let first = sp.start.line - 1;
                    if self.on(LintRule::FencedCodeLanguage) && c.info.trim().is_empty() {
                        self.hint(
                            LintRule::FencedCodeLanguage,
                            self.line_range(first),
                            "Codeblock ohne Sprache".to_owned(),
                            None,
                        );
                    }
                    if !self.on(LintRule::BlanksAroundFences) || in_quote(node) {
                        continue;
                    }
                    // A fence on the line of the list marker has the marker above it.
                    let on_marker = node.parent().is_some_and(|p| {
                        matches!(p.data().value, NodeValue::Item(_))
                            && p.data().sourcepos.start.line == sp.start.line
                    });
                    if !on_marker {
                        self.need_blank_above(LintRule::BlanksAroundFences, first, "dem Codeblock");
                    }
                    if c.closed {
                        let last = sp.end.line.min(self.lines.len()) - 1;
                        self.need_blank_below(
                            LintRule::BlanksAroundFences,
                            last,
                            last,
                            "dem Codeblock",
                        );
                    }
                }
                NodeValue::Table(_)
                    if is_top_level(node) && self.on(LintRule::BlanksAroundTables) =>
                {
                    let (first, last) = (sp.start.line - 1, self.last_text_line(sp) - 1);
                    self.need_blank_above(LintRule::BlanksAroundTables, first, "der Tabelle");
                    self.need_blank_below(LintRule::BlanksAroundTables, last, last, "der Tabelle");
                }
                _ => {}
            }
        }
    }

    fn inlines(&mut self, root: &'a AstNode<'a>) {
        let mut shifts = HashMap::new();
        for node in root.descendants() {
            let ast = node.data();
            if ast.sourcepos.start.line == 0 {
                continue;
            }
            let sp = inline_pos(node, &mut shifts);
            match &ast.value {
                NodeValue::Link(link) => {
                    let (s, e) = self.range(sp);
                    let source = &self.body[s..e];
                    if source.starts_with('[') {
                        let url = link.url.trim();
                        if self.on(LintRule::NoEmptyLinks) && (url.is_empty() || url == "#") {
                            self.hint(
                                LintRule::NoEmptyLinks,
                                (s, e),
                                "Link ohne Ziel".to_owned(),
                                None,
                            );
                        }
                        self.link_spaces(s, source);
                    } else if !source.starts_with('<')
                        && !in_link(node)
                        && source == plain_text(node)
                    {
                        self.bare_url(s, e, source);
                    }
                }
                NodeValue::Image(_)
                    if self.on(LintRule::NoAltText) && plain_text(node).is_empty() =>
                {
                    let range = self.range(sp);
                    self.hint(
                        LintRule::NoAltText,
                        range,
                        "Bild ohne Alternativtext".to_owned(),
                        None,
                    );
                }
                NodeValue::Code(code) => {
                    let range = self.range(sp);
                    self.code_spaces(range, code.num_backticks);
                }
                _ => {}
            }
        }
    }

    fn bare_url(&mut self, s: usize, e: usize, source: &str) {
        let url_like = ["http://", "https://", "ftp://", "mailto:"]
            .iter()
            .any(|p| {
                source
                    .get(..p.len())
                    .is_some_and(|h| h.eq_ignore_ascii_case(p))
            })
            || is_email(source);
        // Behind a backslash `<` would be text: the fix would not help.
        let escaped = self.body[..s].ends_with('\\');
        if !url_like || escaped || !self.on(LintRule::NoBareUrls) {
            return;
        }
        self.hint(
            LintRule::NoBareUrls,
            (s, e),
            "Adresse ohne spitze Klammern".to_owned(),
            Some((s, e, format!("<{source}>"))),
        );
    }

    fn link_spaces(&mut self, s: usize, source: &str) {
        if !self.on(LintRule::NoSpaceInLinks) {
            return;
        }
        let bytes = source.as_bytes();
        let mut depth = 0usize;
        let mut close = None;
        let mut i = 0;
        while i < bytes.len() {
            match bytes[i] {
                b'\\' => i += 1,
                // A code span in the link text may hold brackets.
                b'`' => {
                    let ticks = bytes[i..].iter().take_while(|&&b| b == b'`').count();
                    // The span ends at a run of exactly as many backticks.
                    let mut j = i + ticks;
                    let mut end = None;
                    while j < bytes.len() {
                        if bytes[j] != b'`' {
                            j += 1;
                            continue;
                        }
                        let run = bytes[j..].iter().take_while(|&&b| b == b'`').count();
                        if run == ticks {
                            end = Some(j + run);
                            break;
                        }
                        j += run;
                    }
                    i = end.unwrap_or(i + ticks) - 1;
                }
                b'[' => depth += 1,
                b']' => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        close = Some(i);
                        break;
                    }
                }
                _ => {}
            }
            i += 1;
        }
        let Some(close) = close else { return };
        let inner = &source[1..close];
        let trimmed = inner.trim_matches([' ', '\t']);
        if trimmed.len() == inner.len() || trimmed.is_empty() || inner.contains(['\n', '\r']) {
            return;
        }
        self.hint(
            LintRule::NoSpaceInLinks,
            (s, s + close + 1),
            "Leerzeichen am Rand des Linktexts".to_owned(),
            Some((s + 1, s + close, trimmed.to_owned())),
        );
    }

    fn code_spaces(&mut self, (s, e): (usize, usize), ticks: usize) {
        if !self.on(LintRule::NoSpaceInCode) {
            return;
        }
        let source = &self.body[s..e];
        if ticks == 0
            || source.len() < 2 * ticks
            || !source.starts_with(&"`".repeat(ticks))
            || !source.ends_with(&"`".repeat(ticks))
        {
            return;
        }
        let inner = &source[ticks..source.len() - ticks];
        let trimmed = inner.trim_matches([' ', '\t']);
        if inner.contains(['\n', '\r']) || trimmed.is_empty() || trimmed.len() == inner.len() {
            return;
        }
        let backtick = trimmed.starts_with('`') || trimmed.ends_with('`');
        // One space on each side keeps a backtick at the edge apart.
        if backtick
            && inner.len() == trimmed.len() + 2
            && inner.starts_with(' ')
            && inner.ends_with(' ')
        {
            return;
        }
        let insert = if backtick {
            format!(" {trimmed} ")
        } else {
            trimmed.to_owned()
        };
        self.hint(
            LintRule::NoSpaceInCode,
            (s, e),
            "Leerzeichen am Rand von Code".to_owned(),
            Some((s + ticks, e - ticks, insert)),
        );
    }

    fn trailing_newline(&mut self) {
        if !self.on(LintRule::SingleTrailingNewline) || self.body.is_empty() {
            return;
        }
        if self.body.ends_with(['\n', '\r']) {
            return;
        }
        let Some(last) = self.lines.len().checked_sub(1) else {
            return;
        };
        if self.blank(last) {
            return;
        }
        let end = self.body.len();
        let nl = self.newline_after(last).to_owned();
        self.hint(
            LintRule::SingleTrailingNewline,
            self.line_range(last),
            "Zeilenende am Schluss der Datei fehlt".to_owned(),
            Some((end, end, nl)),
        );
    }
}

fn split_lines(body: &str) -> Vec<Line> {
    let bytes = body.as_bytes();
    let mut lines = Vec::new();
    let mut start = 0;
    let mut i = 0;
    while i < bytes.len() {
        let len = match bytes[i] {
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
            end: i,
            next: i + len,
        });
        i += len;
        start = i;
    }
    // Behind the last line break there is no further line.
    if start < bytes.len() {
        lines.push(Line {
            start,
            end: bytes.len(),
            next: bytes.len(),
        });
    }
    lines
}

/// Position of an inline node. comrak counts the lines of inlines in a
/// paragraph that starts with link reference definitions as if those lines
/// were not there: shift them by the missing lines.
fn inline_pos<'a>(node: &'a AstNode<'a>, shifts: &mut HashMap<(usize, usize), usize>) -> Sourcepos {
    let mut sp = node.data().sourcepos;
    let Some(paragraph) = node
        .ancestors()
        .skip(1)
        .find(|a| matches!(a.data().value, NodeValue::Paragraph))
    else {
        return sp;
    };
    let psp = paragraph.data().sourcepos;
    let shift = *shifts
        .entry((psp.start.line, psp.start.column))
        .or_insert_with(|| {
            let last = paragraph
                .descendants()
                .skip(1)
                .map(|d| d.data().sourcepos.end.line)
                .max()
                .unwrap_or(psp.end.line);
            psp.end.line.saturating_sub(last)
        });
    sp.start.line += shift;
    sp.end.line += shift;
    sp
}

fn is_top_level(node: &AstNode<'_>) -> bool {
    node.parent()
        .is_some_and(|p| matches!(p.data().value, NodeValue::Document))
}

fn in_quote<'a>(node: &'a AstNode<'a>) -> bool {
    node.ancestors().skip(1).any(|a| {
        matches!(
            a.data().value,
            NodeValue::BlockQuote | NodeValue::Alert(_) | NodeValue::MultilineBlockQuote(_)
        )
    })
}

fn in_link<'a>(node: &'a AstNode<'a>) -> bool {
    node.ancestors()
        .skip(1)
        .any(|a| matches!(a.data().value, NodeValue::Link(_) | NodeValue::Image(_)))
}

/// An e-mail address that `<…>` turns into a link (CommonMark rules).
fn is_email(text: &str) -> bool {
    let Some((local, domain)) = text.split_once('@') else {
        return false;
    };
    let local_ok = !local.is_empty()
        && local
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || ".!#$%&'*+/=?^_`{|}~-".contains(c));
    let domain_ok = !domain.is_empty()
        && domain.split('.').all(|part| {
            !part.is_empty()
                && !part.starts_with('-')
                && !part.ends_with('-')
                && part.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        });
    local_ok && domain_ok
}

/// A line of front matter that sets the title (`title:` or `title =`).
fn is_title_line(line: &str) -> bool {
    let rest = line.trim_start();
    let rest = rest.strip_prefix('"').unwrap_or(rest);
    let Some(rest) = rest.strip_prefix("title") else {
        return false;
    };
    let rest = rest.strip_prefix('"').unwrap_or(rest);
    rest.trim_start().starts_with([':', '='])
}

/// Ends with an HTML entity such as `&copy;` or `&#169;`.
fn ends_with_entity(text: &str) -> bool {
    let Some(body) = text.strip_suffix(';') else {
        return false;
    };
    let Some(amp) = body.rfind('&') else {
        return false;
    };
    let name = &body[amp + 1..];
    let name = name.strip_prefix('#').unwrap_or(name);
    !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric())
}

#[cfg(test)]
mod tests {
    use super::{LintHint, LintRule, LintRules, lint};
    use crate::format::{FormatRules, format};

    fn only(rule: LintRule) -> LintRules {
        let mut rules = LintRules::none();
        rules.set(rule, true);
        rules
    }

    fn hints(text: &str, rule: LintRule) -> Vec<LintHint> {
        lint(text, &only(rule))
    }

    /// Text after applying the fix of the only hint of `rule`.
    fn fixed(text: &str, rule: LintRule) -> String {
        let found = hints(text, rule);
        assert_eq!(found.len(), 1, "{text:?}: {found:?}");
        let fix = found[0].fix.clone().expect("fix");
        apply(text, fix.from, fix.to, &fix.insert)
    }

    /// Applies a change in editor positions (UTF-16, a line break counts one).
    fn apply(text: &str, from: usize, to: usize, insert: &str) -> String {
        let byte = |editor: usize| {
            let mut units = 0;
            let mut chars = text.char_indices().peekable();
            while let Some((i, c)) = chars.next() {
                if units >= editor {
                    return i;
                }
                if c == '\r' && chars.peek().is_some_and(|(_, n)| *n == '\n') {
                    chars.next();
                    units += 1;
                    continue;
                }
                units += c.len_utf16();
            }
            text.len()
        };
        let (s, e) = (byte(from), byte(to));
        format!("{}{insert}{}", &text[..s], &text[e..])
    }

    fn none(text: &str, rule: LintRule) {
        let found = hints(text, rule);
        assert!(found.is_empty(), "{text:?}: {found:?}");
    }

    #[test]
    fn rules_have_ids_names_and_keys() {
        assert_eq!(LintRule::ALL.len(), 25);
        assert_eq!(LintRule::ALL.iter().filter(|r| r.fixable()).count(), 19);
        assert_eq!(LintRule::NoTrailingSpaces.id(), "MD009");
        assert_eq!(LintRule::NoTrailingSpaces.name(), "no-trailing-spaces");
        assert_eq!(
            LintRule::from_key("md009"),
            Some(LintRule::NoTrailingSpaces)
        );
        assert_eq!(
            LintRule::from_key("No-Trailing-Spaces"),
            Some(LintRule::NoTrailingSpaces)
        );
        assert_eq!(LintRule::from_key("MD013"), None);
        let mut ids: Vec<_> = LintRule::ALL.iter().map(|r| r.id()).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), 25);
    }

    #[test]
    fn switched_off_rule_reports_nothing() {
        let text = "#Titel  \n";
        let mut rules = LintRules::default();
        assert!(
            lint(text, &rules)
                .iter()
                .any(|h| h.rule == LintRule::NoMissingSpaceAtx)
        );
        rules.set(LintRule::NoMissingSpaceAtx, false);
        assert!(
            !lint(text, &rules)
                .iter()
                .any(|h| h.rule == LintRule::NoMissingSpaceAtx)
        );
        assert!(lint(text, &LintRules::none()).is_empty());
    }

    #[test]
    fn clean_document_has_no_hints() {
        let text = "---\ntitle: x\n---\n\n## Einleitung\n\nText mit `code`, [Link](https://a.de) und **fett**.\n\n- a\n- b\n\n```rust\nlet a = 1;\n```\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n![Bild](b.png)\n";
        let found = lint(text, &LintRules::default());
        assert!(found.is_empty(), "{found:?}");
    }

    #[test]
    fn every_rule_reports_with_message_and_fix_where_possible() {
        let text = concat!(
            "---\ntitle: T\n---\n\n",
            "# Titel.\n\n",
            "### Tief\n\n",
            "#Ohne\n\n",
            "##   Viel\n\n",
            "  ## Eingerückt\n\n",
            "### Tief\n",
            "Text  \nZeile mit Leerzeichen \nTab\there\n\n\n",
            "(verdreht)[https://a.de] und https://b.de und ** fett ** und ` code ` und [ Link ](https://c.de) und [leer]() und ![](b.png)\n\n",
            ">  Zitat\n\n",
            "- a\n\n* b\n",
            "Text\n```\nx\n```\n\n",
            "| a |\n|---|\n| 1 |\n# Ende",
        );
        let found = lint(text, &LintRules::default());
        for rule in LintRule::ALL {
            let mine: Vec<_> = found.iter().filter(|h| h.rule == rule).collect();
            assert!(!mine.is_empty(), "{} fehlt: {found:#?}", rule.id());
            for hint in mine {
                assert!(!hint.message.is_empty());
                assert_eq!(
                    hint.fix.is_some(),
                    rule.fixable(),
                    "{}: {hint:?}",
                    rule.id()
                );
            }
        }
    }

    #[test]
    fn md001_heading_increment() {
        let found = hints("# A\n\n### B\n", LintRule::HeadingIncrement);
        assert_eq!(found.len(), 1);
        assert!(found[0].fix.is_none());
        assert!(
            found[0].message.contains("Ebene 1 auf 3"),
            "{}",
            found[0].message
        );
        none("# A\n\n## B\n\n# C\n\n## D\n", LintRule::HeadingIncrement);
        none("### Start tief\n", LintRule::HeadingIncrement);
    }

    #[test]
    fn md004_ul_style() {
        assert_eq!(fixed("- a\n\n* b\n", LintRule::UlStyle), "- a\n\n- b\n");
        assert_eq!(fixed("* a\n  - b\n", LintRule::UlStyle), "* a\n  * b\n");
        none("- a\n- b\n\n1. c\n", LintRule::UlStyle);
    }

    #[test]
    fn md009_trailing_spaces() {
        assert_eq!(fixed("a \nb\n", LintRule::NoTrailingSpaces), "a\nb\n");
        assert_eq!(fixed("a   \nb\n", LintRule::NoTrailingSpaces), "a  \nb\n");
        assert_eq!(fixed("a\t\n", LintRule::NoTrailingSpaces), "a\n");
        assert_eq!(fixed("a   \n\nb\n", LintRule::NoTrailingSpaces), "a\n\nb\n");
        assert_eq!(fixed("a\t  \nb\n", LintRule::NoTrailingSpaces), "a  \nb\n");
        none("a  \nb\n", LintRule::NoTrailingSpaces);
        none("```\ncode   \n```\n", LintRule::NoTrailingSpaces);
        none("---\nx: 1   \n---\n", LintRule::NoTrailingSpaces);
    }

    #[test]
    fn md010_hard_tabs() {
        assert_eq!(fixed("a\t\tb\n", LintRule::NoHardTabs), "a       b\n");
        assert_eq!(
            fixed("```\n\tx\n```\n", LintRule::NoHardTabs),
            "```\n    x\n```\n"
        );
        none("a  b\n", LintRule::NoHardTabs);
        // Spaces up to the next tab stop keep nesting and code.
        assert_eq!(
            fixed("- a\n\t- b\n", LintRule::NoHardTabs),
            "- a\n    - b\n"
        );
        assert_eq!(fixed("\tcode\n", LintRule::NoHardTabs), "    code\n");
        assert_eq!(fixed("ab\tc\n", LintRule::NoHardTabs), "ab  c\n");
    }

    #[test]
    fn md011_reversed_links() {
        assert_eq!(
            fixed("Siehe (hier)[https://a.de].\n", LintRule::NoReversedLinks),
            "Siehe [hier](https://a.de).\n"
        );
        none("Siehe [hier](https://a.de).\n", LintRule::NoReversedLinks);
        none("Fußnote (a)[^1]\n", LintRule::NoReversedLinks);
        none("Code `(a)[b]`\n", LintRule::NoReversedLinks);
        none("```\n(a)[b]\n```\n", LintRule::NoReversedLinks);
        none("(x)[[wiki]]\n", LintRule::NoReversedLinks);
    }

    #[test]
    fn md012_multiple_blanks() {
        assert_eq!(
            fixed("a\n\n\n\nb\n", LintRule::NoMultipleBlanks),
            "a\n\nb\n"
        );
        assert_eq!(fixed("a\n\n\n", LintRule::NoMultipleBlanks), "a\n\n");
        assert_eq!(
            fixed("a\r\n\r\n\r\nb\r\n", LintRule::NoMultipleBlanks),
            "a\r\n\r\nb\r\n"
        );
        none("a\n\nb\n", LintRule::NoMultipleBlanks);
        none("```\na\n\n\n\nb\n```\n", LintRule::NoMultipleBlanks);
    }

    #[test]
    fn md018_missing_space_atx() {
        assert_eq!(fixed("#Titel\n", LintRule::NoMissingSpaceAtx), "# Titel\n");
        assert_eq!(
            fixed("##Titel\n", LintRule::NoMissingSpaceAtx),
            "## Titel\n"
        );
        none("# Titel\n", LintRule::NoMissingSpaceAtx);
        none("#Titel#\n", LintRule::NoMissingSpaceAtx);
        none("```\n#include\n```\n", LintRule::NoMissingSpaceAtx);
        none("<div>\n#x\n</div>\n", LintRule::NoMissingSpaceAtx);
        none("#\n", LintRule::NoMissingSpaceAtx);
        none("$$\n#x\n$$\n", LintRule::NoMissingSpaceAtx);
    }

    #[test]
    fn md019_multiple_space_atx() {
        assert_eq!(
            fixed("##   Titel\n", LintRule::NoMultipleSpaceAtx),
            "## Titel\n"
        );
        none("## Titel\n", LintRule::NoMultipleSpaceAtx);
        none("Titel\n===\n", LintRule::NoMultipleSpaceAtx);
    }

    #[test]
    fn md022_blanks_around_headings() {
        let found = hints("Text\n# A\nText\n", LintRule::BlanksAroundHeadings);
        assert_eq!(found.len(), 2, "{found:?}");
        let above = found[0].fix.clone().expect("fix");
        assert_eq!(
            apply("Text\n# A\nText\n", above.from, above.to, &above.insert),
            "Text\n\n# A\nText\n"
        );
        let below = found[1].fix.clone().expect("fix");
        assert_eq!(
            apply("Text\n# A\nText\n", below.from, below.to, &below.insert),
            "Text\n# A\n\nText\n"
        );
        assert_eq!(
            fixed("# A\r\nText\r\n", LintRule::BlanksAroundHeadings),
            "# A\r\n\r\nText\r\n"
        );
        none("# A\n\nText\n", LintRule::BlanksAroundHeadings);
        none("---\nt: 1\n---\n# A\n", LintRule::BlanksAroundHeadings);
        none("A\n===\n\nText\n", LintRule::BlanksAroundHeadings);
    }

    #[test]
    fn md023_heading_start_left() {
        assert_eq!(fixed("  # A\n", LintRule::HeadingStartLeft), "# A\n");
        none("# A\n", LintRule::HeadingStartLeft);
    }

    #[test]
    fn md024_duplicate_heading() {
        let found = hints("# A\n\n## B\n\n## A\n", LintRule::NoDuplicateHeading);
        assert_eq!(found.len(), 1);
        assert!(found[0].message.contains("„A“"));
        assert_eq!(found[0].pos.bytes.start, "# A\n\n## B\n\n".len());
        none("# A\n\n## B\n", LintRule::NoDuplicateHeading);
    }

    #[test]
    fn md025_single_title() {
        assert_eq!(hints("# A\n\n# B\n", LintRule::SingleTitle).len(), 1);
        assert_eq!(
            hints("---\ntitle: X\n---\n\n# A\n", LintRule::SingleTitle).len(),
            1
        );
        none("# A\n\n## B\n", LintRule::SingleTitle);
        none("---\nautor: X\n---\n\n# A\n", LintRule::SingleTitle);
        // Only if the document starts with its title.
        none("Einleitung\n\n# A\n\n# B\n", LintRule::SingleTitle);
        assert_eq!(
            hints("---\nautor: X\n---\n\n# A\n\n# B\n", LintRule::SingleTitle).len(),
            1
        );
    }

    #[test]
    fn md026_trailing_punctuation() {
        assert_eq!(
            fixed("# Titel.\n", LintRule::NoTrailingPunctuation),
            "# Titel\n"
        );
        assert_eq!(
            fixed("## Frage: #\n", LintRule::NoTrailingPunctuation),
            "## Frage #\n"
        );
        assert_eq!(
            fixed("Titel!\n===\n", LintRule::NoTrailingPunctuation),
            "Titel\n===\n"
        );
        none("# Was nun?\n", LintRule::NoTrailingPunctuation);
        none("# Copyright &copy;\n", LintRule::NoTrailingPunctuation);
    }

    #[test]
    fn md027_multiple_space_blockquote() {
        assert_eq!(
            fixed(">  Zitat\n", LintRule::NoMultipleSpaceBlockquote),
            "> Zitat\n"
        );
        assert_eq!(
            fixed("> a\n>   b\n", LintRule::NoMultipleSpaceBlockquote),
            "> a\n> b\n"
        );
        none("> Zitat\n", LintRule::NoMultipleSpaceBlockquote);
        none(">     code\n", LintRule::NoMultipleSpaceBlockquote);
        none("> - a\n>   - b\n", LintRule::NoMultipleSpaceBlockquote);
        none("> 1. a\n>    weiter\n", LintRule::NoMultipleSpaceBlockquote);
    }

    #[test]
    fn md031_blanks_around_fences() {
        let text = "Text\n```\nx\n```\nText\n";
        let found = hints(text, LintRule::BlanksAroundFences);
        assert_eq!(found.len(), 2, "{found:?}");
        assert_eq!(
            fixed("Text\n\n```\nx\n```\nText\n", LintRule::BlanksAroundFences),
            "Text\n\n```\nx\n```\n\nText\n"
        );
        assert_eq!(
            fixed("- a\n  ```\n  x\n  ```\n", LintRule::BlanksAroundFences),
            "- a\n\n  ```\n  x\n  ```\n"
        );
        none(
            "Text\n\n```\nx\n```\n\nText\n",
            LintRule::BlanksAroundFences,
        );
        none("- ```\n  x\n  ```\n", LintRule::BlanksAroundFences);
    }

    #[test]
    fn md032_blanks_around_lists() {
        assert_eq!(
            fixed("Text\n- a\n", LintRule::BlanksAroundLists),
            "Text\n\n- a\n"
        );
        assert_eq!(
            fixed("- a\n\n- b\n# H\n", LintRule::BlanksAroundLists),
            "- a\n\n- b\n\n# H\n"
        );
        none("Text\n\n- a\n- b\n\nText\n", LintRule::BlanksAroundLists);
        none("- a\n\n\n# H\n", LintRule::BlanksAroundLists);
    }

    #[test]
    fn md034_bare_urls() {
        assert_eq!(
            fixed("Siehe https://a.de/x jetzt\n", LintRule::NoBareUrls),
            "Siehe <https://a.de/x> jetzt\n"
        );
        assert_eq!(
            fixed("Mail an a@b.de\n", LintRule::NoBareUrls),
            "Mail an <a@b.de>\n"
        );
        none("Siehe <https://a.de>\n", LintRule::NoBareUrls);
        none("Siehe [a](https://a.de)\n", LintRule::NoBareUrls);
        none("Siehe [https://a.de](https://a.de)\n", LintRule::NoBareUrls);
        none("`https://a.de`\n", LintRule::NoBareUrls);
        none("\\a@b.de\n", LintRule::NoBareUrls);
        none("a@b.de_x\n", LintRule::NoBareUrls);
        none("a@b-.de\n", LintRule::NoBareUrls);
    }

    #[test]
    fn md037_space_in_emphasis() {
        assert_eq!(
            fixed("Ein ** fetter ** Text\n", LintRule::NoSpaceInEmphasis),
            "Ein **fetter** Text\n"
        );
        assert_eq!(
            fixed("Ein *kursiv * Text\n", LintRule::NoSpaceInEmphasis),
            "Ein *kursiv* Text\n"
        );
        assert_eq!(fixed("_ a_\n", LintRule::NoSpaceInEmphasis), "_a_\n");
        none("Ein **fetter** Text\n", LintRule::NoSpaceInEmphasis);
        none("* a\n* b\n", LintRule::NoSpaceInEmphasis);
        none("snake_case und mehr_davon\n", LintRule::NoSpaceInEmphasis);
        none("Rechnung 2 * 3 * 4\n", LintRule::NoSpaceInEmphasis);
        none("*a * b*\n", LintRule::NoSpaceInEmphasis);
        none("- * x *\n", LintRule::NoSpaceInEmphasis);
        none(
            "| a | b |\n|---|---|\n| * | * |\n",
            LintRule::NoSpaceInEmphasis,
        );
        none("`** x **`\n", LintRule::NoSpaceInEmphasis);
    }

    #[test]
    fn md038_space_in_code() {
        assert_eq!(
            fixed("Ein ` code ` hier\n", LintRule::NoSpaceInCode),
            "Ein `code` hier\n"
        );
        assert_eq!(
            fixed("Ein `code ` hier\n", LintRule::NoSpaceInCode),
            "Ein `code` hier\n"
        );
        assert_eq!(
            fixed("Ein ``  `x  `` hier\n", LintRule::NoSpaceInCode),
            "Ein `` `x `` hier\n"
        );
        none("Ein `code` hier\n", LintRule::NoSpaceInCode);
        none("Ein `` `x` `` hier\n", LintRule::NoSpaceInCode);
        none("Ein ` ` hier\n", LintRule::NoSpaceInCode);
    }

    #[test]
    fn md039_space_in_links() {
        assert_eq!(
            fixed("[ Link ](https://a.de)\n", LintRule::NoSpaceInLinks),
            "[Link](https://a.de)\n"
        );
        assert_eq!(
            fixed("[Link ](https://a.de)\n", LintRule::NoSpaceInLinks),
            "[Link](https://a.de)\n"
        );
        none("[Link](https://a.de)\n", LintRule::NoSpaceInLinks);
        none("![ Bild ](b.png)\n", LintRule::NoSpaceInLinks);
        assert_eq!(
            fixed("[ `]` ](u)\n", LintRule::NoSpaceInLinks),
            "[`]`](u)\n"
        );
        assert_eq!(
            fixed("[ `a``` ]` ](u)\n", LintRule::NoSpaceInLinks),
            "[`a``` ]`](u)\n"
        );
    }

    #[test]
    fn md040_fenced_code_language() {
        let found = hints("```\nx\n```\n", LintRule::FencedCodeLanguage);
        assert_eq!(found.len(), 1);
        assert!(found[0].fix.is_none());
        none("```rust\nx\n```\n", LintRule::FencedCodeLanguage);
        none("    eingerückt\n", LintRule::FencedCodeLanguage);
    }

    #[test]
    fn md042_empty_links() {
        assert_eq!(hints("[a]()\n", LintRule::NoEmptyLinks).len(), 1);
        assert_eq!(hints("[a](#)\n", LintRule::NoEmptyLinks).len(), 1);
        none("[a](#anker)\n", LintRule::NoEmptyLinks);
    }

    #[test]
    fn md045_alt_text() {
        assert_eq!(hints("![](b.png)\n", LintRule::NoAltText).len(), 1);
        none("![Bild](b.png)\n", LintRule::NoAltText);
    }

    #[test]
    fn md047_trailing_newline() {
        assert_eq!(fixed("Text", LintRule::SingleTrailingNewline), "Text\n");
        assert_eq!(
            fixed("a\r\nb", LintRule::SingleTrailingNewline),
            "a\r\nb\r\n"
        );
        none("Text\n", LintRule::SingleTrailingNewline);
        none("", LintRule::SingleTrailingNewline);
    }

    #[test]
    fn md058_blanks_around_tables() {
        assert_eq!(
            fixed(
                "Text\n\n| a |\n|---|\n| 1 |\n# H\n",
                LintRule::BlanksAroundTables
            ),
            "Text\n\n| a |\n|---|\n| 1 |\n\n# H\n"
        );
        none("| a |\n|---|\n| 1 |\n", LintRule::BlanksAroundTables);
    }

    #[test]
    fn positions_count_bom_crlf_and_umlauts() {
        // BOM: one editor unit, three bytes.
        let found = hints("\u{feff}#Ä\n", LintRule::NoMissingSpaceAtx);
        assert_eq!(found[0].pos.bytes.start, 3);
        assert_eq!(found[0].pos.editor.start, 1);
        assert_eq!(
            fixed("\u{feff}#Ä\n", LintRule::NoMissingSpaceAtx),
            "\u{feff}# Ä\n"
        );
        // CRLF counts one, umlauts one, emoji two.
        let text = "ä😀\r\nx \r\n";
        let found = hints(text, LintRule::NoTrailingSpaces);
        assert_eq!(found[0].pos.editor.start, 5);
        assert_eq!(found[0].pos.editor.end, 6);
        assert_eq!(fixed(text, LintRule::NoTrailingSpaces), "ä😀\r\nx\r\n");
    }

    #[test]
    fn paragraph_after_reference_definition() {
        // comrak counts the inlines as if the definition line were missing.
        let found = lint(
            "[ä]: /a\na [ l ](y) ` c ` https://b.de\n",
            &LintRules::default(),
        );
        let rules: Vec<_> = found.iter().map(|h| h.rule).collect();
        assert!(rules.contains(&LintRule::NoSpaceInLinks), "{found:?}");
        assert!(rules.contains(&LintRule::NoSpaceInCode), "{found:?}");
        assert!(rules.contains(&LintRule::NoBareUrls), "{found:?}");
        assert_eq!(
            fixed("[x]: http://ref\nText [ l ](y)\n", LintRule::NoSpaceInLinks),
            "[x]: http://ref\nText [l](y)\n"
        );
        none("[x]: http://ref\nText\n", LintRule::NoBareUrls);
        for text in [
            "[ä]: /a\na [l](y)\n",
            "[ä]: /a\na `c`\n",
            "[ä]: /ä\n[ö]: /ö\nü *ä* `ö`\n",
        ] {
            let _ = lint(text, &LintRules::default());
        }
    }

    #[test]
    fn hints_are_sorted_by_position() {
        let found = lint("# A \n\n#B\n\n### C\n", &LintRules::default());
        let starts: Vec<_> = found.iter().map(|h| h.pos.bytes.start).collect();
        let mut sorted = starts.clone();
        sorted.sort_unstable();
        assert_eq!(starts, sorted);
        assert!(found.len() >= 3, "{found:?}");
    }

    #[test]
    fn formatted_document_has_no_formatter_hints() {
        let text = "Text\n# A\n* a\n* b\n## B\n+ c\n## C\n| a |\n|-|\n| 1 |\n## D\n\n\nEnde";
        let out = format(text, &FormatRules::default());
        let mut rules = LintRules::none();
        for rule in [
            LintRule::BlanksAroundHeadings,
            LintRule::BlanksAroundLists,
            LintRule::UlStyle,
            LintRule::BlanksAroundTables,
            LintRule::NoMultipleBlanks,
            LintRule::SingleTrailingNewline,
        ] {
            rules.set(rule, true);
        }
        assert!(!lint(text, &rules).is_empty());
        let found = lint(&out.text, &rules);
        assert!(found.is_empty(), "{:?}\n{found:?}", out.text);
    }
}
