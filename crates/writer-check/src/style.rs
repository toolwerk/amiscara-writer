//! The style rules of the series, applied to the prose of its chapters.
//!
//! Checked are the paragraphs directly below the document, up to the workshop of the
//! chapter: no headings, quotes, lists, code, comments or front matter, and inside a
//! paragraph no inline code, link target or HTML tag. A word is a run
//! of letters and digits; a hyphen or apostrophe between two of them belongs to it, and
//! so does a point or comma between two digits.
//! Every rule is off unless `stil` in `reihe.yml` sets it
//! ([`writer_model::StyleRules`]).

use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::Read as _;
use std::path::Path;

use writer_markdown::{BlockKind, blocks};
use writer_model::{
    BOOKS, MANUSCRIPT, MAX_MARKDOWN_BYTES, MAX_SERIES_BYTES, SeriesFolder, StyleRules, one_line,
    read_workshop, shown,
};

use crate::consistency::MAX_FINDINGS;
use crate::finding::{Finding, FindingKind};

/// Letters a word needs to count as a repetition; shorter words repeat all the time.
const MIN_REPEATED_LETTERS: usize = 5;

/// Bytes within which inline code, a link target, an HTML tag or the label of a footnote
/// marker must end to be passed over; no search runs to the end of a long paragraph.
const MAX_SPAN: usize = 200;

/// Stands for every byte of a chapter that is no prose. It is no blank, so that a
/// forbidden text with blanks is not found where none is written.
const MASK: u8 = 0x1f;

/// Characters of the hint of a rule that a finding shows.
const HINT_CHARS: usize = 200;

/// Checks the chapters of `folder` against the style rules of its series.
///
/// Reads the chapter files again and writes nothing. A chapter that is no ordinary file,
/// too large or no UTF-8 is passed over; loading the series has reported it. Without a
/// readable `reihe.yml` or without rules there are no findings. The findings are sorted
/// by path, then by line, findings about a file as a whole first; there are at most
/// [`MAX_FINDINGS`].
#[must_use]
pub fn check_style(folder: &SeriesFolder) -> Vec<Finding> {
    let Some(series) = &folder.series else {
        return Vec::new();
    };
    if series.style.is_empty() {
        return Vec::new();
    }
    let names = name_words(folder);
    let rules = Rules::new(&series.style, &names);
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
            findings.extend(chapter_findings(&text, &rules, &path, limit));
        }
    }
    findings.sort_by(|a, b| a.path.cmp(&b.path).then(a.line.cmp(&b.line)));
    findings
}

/// Checks the text of one chapter file against `rules`.
///
/// `names` are words that never count as a repetition, in lower case
/// ([`name_words`]); `path` is the path of the findings. The findings are sorted by line,
/// the one about the chapter as a whole first; there are at most [`MAX_FINDINGS`].
#[must_use]
pub fn check_chapter_style(
    markdown: &str,
    rules: &StyleRules,
    names: &HashSet<String>,
    path: &Path,
) -> Vec<Finding> {
    if rules.is_empty() {
        return Vec::new();
    }
    let mut findings = chapter_findings(markdown, &Rules::new(rules, names), path, MAX_FINDINGS);
    findings.sort_by_key(|f| f.line);
    findings
}

/// The words of the names and aliases of all entries of `folder`, in lower case.
#[must_use]
pub fn name_words(folder: &SeriesFolder) -> HashSet<String> {
    folder
        .entries
        .iter()
        .flat_map(|entry| std::iter::once(&entry.name).chain(&entry.aliases))
        .flat_map(|name| name.split(|c: char| !c.is_alphanumeric()))
        .filter(|part| !part.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// The text of the ordinary file at `path` if it is at most `limit` bytes of UTF-8.
fn read(path: &Path, limit: u64) -> Option<String> {
    // A link is not followed, and opening a pipe would wait for someone to write.
    if !fs::symlink_metadata(path).ok()?.file_type().is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    File::open(path)
        .ok()?
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > limit {
        return None;
    }
    String::from_utf8(bytes).ok()
}

/// A forbidden text that is searched in the prose of a chapter.
struct Scan {
    rule: usize,
    text: usize,
    /// What to find, as written; for a whole word its words in lower case, found with
    /// any white space between them.
    parts: Vec<String>,
    /// Found without regard to case and only between characters that are no letters or
    /// digits.
    whole_word: bool,
}

/// The rules in the form the check needs.
struct Rules<'a> {
    style: &'a StyleRules,
    names: &'a HashSet<String>,
    fillers: HashSet<&'a str>,
    /// Forbidden single words in lower case, with rule and text; each rule once.
    words: HashMap<String, Vec<(usize, usize)>>,
    scans: Vec<Scan>,
    /// The message of each forbidden text of each rule.
    messages: Vec<Vec<String>>,
}

impl<'a> Rules<'a> {
    fn new(style: &'a StyleRules, names: &'a HashSet<String>) -> Self {
        let mut words: HashMap<String, Vec<(usize, usize)>> = HashMap::new();
        let mut scans = Vec::new();
        let mut messages = Vec::new();
        for (rule, r) in style.rules.iter().enumerate() {
            let hint: String = r
                .hint
                .iter()
                .flat_map(|hint| std::iter::once(' ').chain(hint.chars().take(HINT_CHARS)))
                .collect();
            let hint = one_line(&hint);
            messages.push(
                r.forbidden
                    .iter()
                    .map(|text| {
                        format!(
                            "Regel „{}“: „{}“ gefunden.{hint}",
                            shown(&r.name),
                            shown(text)
                        )
                    })
                    .collect(),
            );
            for (text, forbidden) in r.forbidden.iter().enumerate() {
                if forbidden.bytes().any(|b| b == MASK) {
                    continue;
                }
                let edge = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
                let whole_word =
                    edge(forbidden.chars().next()) && edge(forbidden.chars().next_back());
                if whole_word && forbidden.chars().all(char::is_alphanumeric) {
                    let hits = words.entry(forbidden.to_lowercase()).or_default();
                    // `Halt` and `halt` of one rule are one finding.
                    if hits.iter().all(|&(other, _)| other != rule) {
                        hits.push((rule, text));
                    }
                } else if whole_word {
                    scans.push(Scan {
                        rule,
                        text,
                        parts: forbidden
                            .to_lowercase()
                            .split_whitespace()
                            .map(str::to_owned)
                            .collect(),
                        whole_word,
                    });
                } else {
                    scans.push(Scan {
                        rule,
                        text,
                        parts: vec![forbidden.clone()],
                        whole_word,
                    });
                }
            }
        }
        Self {
            style,
            names,
            fillers: style.fillers.iter().map(String::as_str).collect(),
            words,
            scans,
            messages,
        }
    }

    /// Whether `word` (in lower case) is a name: each of its parts is a word of a name,
    /// also with an `s` behind it.
    fn is_name(&self, word: &str) -> bool {
        word.split(|c: char| !c.is_alphanumeric()).all(|part| {
            self.names.contains(part)
                || part
                    .strip_suffix('s')
                    .is_some_and(|stem| self.names.contains(stem))
        })
    }
}

/// The sentence that is being read.
#[derive(Default)]
struct Sentence {
    words: usize,
    /// Byte offset of its first word in the file.
    start: Option<usize>,
}

/// The findings of one chapter, in the order found; no more than `limit`. Once there are
/// that many, the rest of the chapter is not read.
fn chapter_findings(markdown: &str, rules: &Rules<'_>, path: &Path, limit: usize) -> Vec<Finding> {
    let workshop = read_workshop(markdown);
    let end = workshop.section.map_or(markdown.len(), |s| s.bytes.start);
    let mut chapter = Chapter {
        rules,
        path,
        lines: line_starts(markdown),
        words: 0,
        spoken: 0,
        last: HashMap::new(),
        out: Vec::new(),
        limit,
    };
    // The chapter with everything but its prose masked, byte for byte.
    let mut text: Vec<u8> = markdown
        .bytes()
        .map(|b| if b == b'\n' || b == b'\r' { b } else { MASK })
        .collect();
    let mut paragraphs = Vec::new();
    for block in blocks(markdown) {
        if block.pos.bytes.start >= end {
            break;
        }
        if !matches!(block.kind, BlockKind::Paragraph { .. }) {
            continue;
        }
        let (from, to) = (block.pos.bytes.start, block.pos.bytes.end.min(end));
        let Some(raw) = markdown.get(from..to) else {
            continue;
        };
        // The comments are sorted and do not overlap.
        let first = workshop.comments.partition_point(|c| c.bytes.end <= from);
        let hidden = workshop.comments[first..]
            .iter()
            .map(|c| (c.bytes.start, c.bytes.end))
            .take_while(|&(start, _)| start < to)
            .map(|(start, stop)| (start.max(from) - from, stop.min(to) - from));
        text[from..to].copy_from_slice(&prose(raw, hidden));
        paragraphs.push((from, to));
    }
    // Whole characters were masked or copied, so this is still UTF-8.
    let text = String::from_utf8_lossy(&text);
    for (from, to) in paragraphs {
        if chapter.full() {
            break;
        }
        chapter.paragraph(&text[from..to], from);
    }
    chapter.scan(&text);
    chapter.dialogue();
    chapter.out
}

/// The end of the search for the end of a span that starts at `at`: at most [`MAX_SPAN`]
/// bytes on, at a character boundary.
fn span_end(raw: &str, at: usize) -> usize {
    let mut end = raw.len().min(at + MAX_SPAN);
    while !raw.is_char_boundary(end) {
        end -= 1;
    }
    end
}

/// The bytes of `raw` with everything that is no prose replaced by [`MASK`], byte for
/// byte, so that offsets and line breaks stay: the ranges `hidden` (comments), the target
/// of a wiki-link with a label (`[[Ziel|`), embedded files (`![[bild.png]]`), footnote
/// markers (`[^1]`), inline code, the target of a link (`](ziel)`) and HTML tags.
fn prose(raw: &str, hidden: impl Iterator<Item = (usize, usize)>) -> Vec<u8> {
    let mut bytes = raw.as_bytes().to_vec();
    let mask = |bytes: &mut Vec<u8>, from: usize, to: usize| {
        for b in &mut bytes[from..to] {
            if *b != b'\n' && *b != b'\r' {
                *b = MASK;
            }
        }
    };
    for (from, to) in hidden {
        mask(&mut bytes, from, to);
    }
    let mut at = 0;
    while let Some(open) = raw[at..].find("[[").map(|i| at + i + 2) {
        let Some(close) = raw[open..].find("]]").map(|i| open + i) else {
            break;
        };
        if raw[..open - 2].ends_with('!') {
            mask(&mut bytes, open, close);
        } else if let Some(pipe) = raw[open..close].find('|') {
            mask(&mut bytes, open, open + pipe + 1);
        }
        at = close + 2;
    }
    at = 0;
    while let Some(open) = raw[at..].find("[^").map(|i| at + i) {
        at = open + 2;
        let close = raw[at..span_end(raw, at)]
            .find(|c: char| c == ']' || c.is_whitespace())
            .map(|i| at + i)
            .filter(|&i| raw[i..].starts_with(']'));
        if let Some(close) = close {
            mask(&mut bytes, open, close + 1);
            at = close + 1;
        }
    }
    at = 0;
    while let Some(open) = raw[at..].find('`').map(|i| at + i) {
        let ticks = raw[open..].bytes().take_while(|b| *b == b'`').count();
        at = open + ticks;
        if let Some(close) = raw[at..span_end(raw, at)].find(&raw[open..at]) {
            at += close + ticks;
            mask(&mut bytes, open, at);
        }
    }
    at = 0;
    while let Some(open) = raw[at..].find("](").map(|i| at + i + 2) {
        at = open;
        if let Some(close) = raw[at..span_end(raw, at)].find(')') {
            at += close;
            mask(&mut bytes, open, at);
        }
    }
    at = 0;
    while let Some(open) = raw[at..].find('<').map(|i| at + i) {
        at = open + 1;
        if raw[at..].starts_with(|c: char| c.is_ascii_alphabetic() || c == '/')
            && let Some(close) = raw[at..span_end(raw, at)].find('>')
        {
            at += close + 1;
            mask(&mut bytes, open, at);
        }
    }
    bytes
}

/// The byte offsets at which the lines of `text` start; `\n`, `\r\n` and `\r` break a line.
fn line_starts(text: &str) -> Vec<usize> {
    let bytes = text.as_bytes();
    let mut starts = vec![0];
    for (i, b) in bytes.iter().enumerate() {
        if *b == b'\n' || (*b == b'\r' && bytes.get(i + 1) != Some(&b'\n')) {
            starts.push(i + 1);
        }
    }
    starts
}

/// The characters that close the quotation that `c` opens; `None` if `c` opens none.
fn closers_of(c: char) -> Option<&'static [char]> {
    match c {
        '„' => Some(&['“', '”', '"']),
        '»' => Some(&['«']),
        '«' => Some(&['»']),
        '“' => Some(&['”']),
        '"' => Some(&['"']),
        _ => None,
    }
}

/// Whether a quotation can open behind `before`: at the start of a word, not behind a
/// letter, digit or punctuation mark as in `15"` or `fort.“`.
fn opens_behind(before: Option<char>) -> bool {
    before.is_none_or(|b| {
        b.is_whitespace()
            || b == char::from(MASK)
            || matches!(
                b,
                '(' | '[' | '*' | '_' | '-' | '–' | '—' | '‚' | '›' | '‹' | '\''
            )
    })
}

fn ends_sentence(c: char) -> bool {
    matches!(c, '.' | '!' | '?' | '…')
}

/// What may stand between the end of a sentence and the blank behind it.
fn follows_end(c: char) -> bool {
    matches!(
        c,
        '“' | '”' | '"' | '«' | '»' | '‹' | '›' | '‘' | '’' | '\'' | ')' | ']' | '*' | '_'
    )
}

struct Chapter<'a> {
    rules: &'a Rules<'a>,
    path: &'a Path,
    lines: Vec<usize>,
    /// Words of the prose so far.
    words: usize,
    /// Those of them in quotation marks.
    spoken: usize,
    /// Where each word that can repeat stood last: its number and byte offset.
    last: HashMap<String, (usize, usize)>,
    out: Vec<Finding>,
    limit: usize,
}

impl Chapter<'_> {
    fn full(&self) -> bool {
        self.out.len() >= self.limit
    }

    /// 1-based line of the byte offset `at` in the file.
    fn line(&self, at: usize) -> usize {
        self.lines.partition_point(|&start| start <= at)
    }

    fn find(&mut self, kind: FindingKind, line: Option<usize>, message: String) {
        if !self.full() {
            self.out.push(Finding {
                kind,
                path: self.path.to_owned(),
                line,
                message,
            });
        }
    }

    /// Reads the paragraph `text` that starts at the byte offset `start` of the file.
    /// Stops once the findings are full.
    fn paragraph(&mut self, text: &str, start: usize) {
        let mut word: Option<usize> = None;
        let mut open: Option<&'static [char]> = None;
        let mut sentence = Sentence::default();
        // A character that ends a sentence was read, and nothing but closing marks since.
        let mut ended = false;
        let mut before = None;
        let mut chars = text.char_indices().peekable();
        while let Some((i, c)) = chars.next() {
            let next = chars.peek().map(|&(_, n)| n);
            let joins = word.is_some()
                && match c {
                    '-' | '\'' | '’' => next.is_some_and(char::is_alphanumeric),
                    // `2.5` and `1,5` are one number.
                    '.' | ',' => {
                        before.is_some_and(|b: char| b.is_ascii_digit())
                            && next.is_some_and(|n| n.is_ascii_digit())
                    }
                    _ => false,
                };
            let behind = before.replace(c);
            if c.is_alphanumeric() || joins {
                // `3.5` and `z.B.` go on.
                ended = false;
                word.get_or_insert(i);
                continue;
            }
            if let Some(from) = word.take() {
                self.word(&text[from..i], start + from, open.is_some(), &mut sentence);
                if self.full() {
                    return;
                }
            }
            if c == char::from(MASK) {
                continue;
            }
            if ended {
                if c.is_whitespace() {
                    self.end_sentence(&mut sentence);
                    ended = false;
                } else if !follows_end(c) && !ends_sentence(c) {
                    ended = false;
                }
            }
            if ends_sentence(c) {
                ended = true;
            }
            match open {
                Some(closers) if closers.contains(&c) => open = None,
                Some(_) => {}
                None if opens_behind(behind) => open = closers_of(c),
                None => {}
            }
        }
        if let Some(from) = word {
            self.word(&text[from..], start + from, open.is_some(), &mut sentence);
        }
        self.end_sentence(&mut sentence);
    }

    fn word(&mut self, word: &str, at: usize, spoken: bool, sentence: &mut Sentence) {
        self.words += 1;
        if spoken {
            self.spoken += 1;
        }
        sentence.words += 1;
        sentence.start.get_or_insert(at);
        let rules = self.rules;
        let lower = word.to_lowercase();
        if rules.fillers.contains(lower.as_str()) {
            let line = self.line(at);
            self.find(
                FindingKind::Filler,
                Some(line),
                format!("Füllwort „{}“.", shown(word)),
            );
        }
        if !rules.words.is_empty() {
            for part in lower.split(|c: char| !c.is_alphanumeric()) {
                for &(rule, text) in rules.words.get(part).into_iter().flatten() {
                    self.forbidden(rule, text, self.line(at));
                }
            }
        }
        let Some(distance) = rules.style.repetition else {
            return;
        };
        if lower.chars().filter(|c| c.is_alphabetic()).count() < MIN_REPEATED_LETTERS
            || rules.is_name(&lower)
        {
            return;
        }
        if let Some((number, before)) = self.last.insert(lower, (self.words, at))
            && self.words - number <= distance
        {
            let apart = self.words - number;
            let unit = if apart == 1 { "Wort" } else { "Wörter" };
            let message = format!(
                "„{}“ steht schon {apart} {unit} davor (Zeile {}).",
                shown(word),
                self.line(before)
            );
            self.find(FindingKind::Repetition, Some(self.line(at)), message);
        }
    }

    fn end_sentence(&mut self, sentence: &mut Sentence) {
        let done = std::mem::take(sentence);
        if let (Some(max), Some(start)) = (self.rules.style.sentence_words, done.start)
            && done.words > max
        {
            let message = format!(
                "Der Satz hat {} Wörter, das Regelwerk erlaubt höchstens {max}.",
                done.words
            );
            self.find(FindingKind::SentenceLength, Some(self.line(start)), message);
        }
    }

    /// The finding for the forbidden text `text` of the rule `rule`.
    fn forbidden(&mut self, rule: usize, text: usize, line: usize) {
        if !self.full() {
            let message = self.rules.messages[rule][text].clone();
            self.find(FindingKind::StyleRule, Some(line), message);
        }
    }

    /// Searches the forbidden texts that are no single word in `text`, the whole chapter
    /// with everything but its prose masked: once for each text, not for each paragraph.
    fn scan(&mut self, text: &str) {
        let rules = self.rules;
        if rules.scans.is_empty() || self.full() {
            return;
        }
        // Lower case never adds or removes a line break, so lines can be counted in it.
        let lower = rules
            .scans
            .iter()
            .any(|s| s.whole_word)
            .then(|| text.to_lowercase());
        for scan in &rules.scans {
            let hay = match &lower {
                Some(lower) if scan.whole_word => lower.as_str(),
                _ => text,
            };
            let Some(first) = scan.parts.first() else {
                continue;
            };
            let bytes = hay.as_bytes();
            let (mut read, mut line) = (0, 1);
            for (at, _) in hay.match_indices(first.as_str()) {
                if self.full() {
                    return;
                }
                let Some(end) = rest_of_phrase(hay, at + first.len(), &scan.parts[1..]) else {
                    continue;
                };
                if scan.whole_word {
                    let letter = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
                    if letter(hay[..at].chars().next_back()) || letter(hay[end..].chars().next()) {
                        continue;
                    }
                }
                while read < at {
                    if bytes[read] == b'\n'
                        || (bytes[read] == b'\r' && bytes.get(read + 1) != Some(&b'\n'))
                    {
                        line += 1;
                    }
                    read += 1;
                }
                self.forbidden(scan.rule, scan.text, line);
            }
        }
    }

    /// The finding about the share of dialogue, once the chapter is read.
    fn dialogue(&mut self) {
        if self.words == 0 {
            return;
        }
        let share = self.rules.style.dialogue;
        // Rounded half up.
        let percent = (200 * self.spoken + self.words) / (2 * self.words);
        let message = match (share.min, share.max) {
            (Some(min), _) if percent < usize::from(min) => format!(
                "Die Dialogquote liegt bei {percent} %, das Regelwerk verlangt mindestens {min} %."
            ),
            (_, Some(max)) if percent > usize::from(max) => format!(
                "Die Dialogquote liegt bei {percent} %, das Regelwerk erlaubt höchstens {max} %."
            ),
            _ => return,
        };
        self.find(FindingKind::DialogueShare, None, message);
    }
}

/// Where the phrase ends whose first word ends at `at` in `hay` and whose further words
/// are `parts`: each follows the one before after white space with at most one line
/// break, so that a phrase may be wrapped but does not reach into the next paragraph.
/// `None` if the words do not follow.
fn rest_of_phrase(hay: &str, mut at: usize, parts: &[String]) -> Option<usize> {
    for part in parts {
        let rest = &hay[at..];
        let gap = rest.len() - rest.trim_start().len();
        let breaks = rest[..gap]
            .replace("\r\n", "\n")
            .bytes()
            .filter(|b| *b == b'\n' || *b == b'\r')
            .count();
        if gap == 0 || breaks > 1 || !rest[gap..].starts_with(part.as_str()) {
            return None;
        }
        at += gap + part.len();
    }
    Some(at)
}

#[cfg(test)]
mod tests {
    use super::{MASK, line_starts, prose, rest_of_phrase};

    /// The prose of `raw` with a `~` for each masked byte.
    fn masked(raw: &str, hidden: Option<(usize, usize)>) -> String {
        let bytes = prose(raw, hidden.into_iter());
        assert_eq!(bytes.len(), raw.len());
        String::from_utf8(bytes)
            .expect("UTF-8")
            .replace(char::from(MASK), "~")
    }

    #[test]
    fn lines_start_after_every_kind_of_break() {
        assert_eq!(line_starts(""), vec![0]);
        assert_eq!(line_starts("a\nb\r\nc\rd"), vec![0, 2, 5, 7]);
    }

    #[test]
    fn what_is_no_prose_is_masked_byte_for_byte() {
        let raw = "Bei [[figuren/merle|Merle]] und [[Jost]].[^1] Ende <!-- x\ny --> hier [^ offen]";
        let hidden = raw.find("<!--").expect("comment");
        let stop = raw.find("-->").expect("end") + 3;
        assert_eq!(
            masked(raw, Some((hidden, stop))),
            "Bei [[~~~~~~~~~~~~~~Merle]] und [[Jost]].~~~~ Ende ~~~~~~\n~~~~~ hier [^ offen]"
        );
    }

    #[test]
    fn characters_of_several_bytes_are_masked_byte_for_byte() {
        let raw = "[[Übergröße|Tür]] <!--ä-->";
        let text = masked(raw, Some((raw.len() - 9, raw.len())));
        assert_eq!(text, "[[~~~~~~~~~~~~~Tür]] ~~~~~~~~~");
    }

    #[test]
    fn code_link_targets_tags_and_embedded_files_are_no_prose() {
        assert_eq!(
            masked("Mit `a b` und ``c ` d`` und ` offen.", None),
            "Mit ~~~~~ und ~~~~~~~~~ und ` offen."
        );
        assert_eq!(
            masked(
                "Ein [Wort](http://x.de/y) und ![[bild.png]] hier ](offen",
                None
            ),
            "Ein [Wort](~~~~~~~~~~~~~) und ![[~~~~~~~~]] hier ](offen"
        );
        assert_eq!(
            masked("Ein <span class=\"x\">Wort</span>, 3 < 4 und <offen", None),
            "Ein ~~~~~~~~~~~~~~~~Wort~~~~~~~, 3 < 4 und <offen"
        );
        // Not found within the span: it stays text.
        let long = format!("`{}`", "ä".repeat(200));
        assert_eq!(masked(&long, None), long);
    }

    #[test]
    fn the_words_of_a_phrase_follow_after_white_space_with_one_line_break_at_most() {
        let parts = ["einmal".to_owned()];
        assert_eq!(rest_of_phrase("auf einmal", 3, &parts), Some(10));
        assert_eq!(rest_of_phrase("auf \r\n  einmal", 3, &parts), Some(14));
        assert_eq!(rest_of_phrase("auf\n\neinmal", 3, &parts), None);
        assert_eq!(rest_of_phrase("aufeinmal", 3, &parts), None);
        assert_eq!(rest_of_phrase("auf zweimal", 3, &parts), None);
        assert_eq!(rest_of_phrase("auf", 3, &[]), Some(3));
    }
}
