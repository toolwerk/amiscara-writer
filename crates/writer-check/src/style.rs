//! The style rules of the series, applied to the prose of its chapters.
//!
//! Checked are the paragraphs directly below the document, up to the workshop of the
//! chapter: no headings, quotes, lists, code, comments or front matter. A word is a run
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

/// Characters of the label of a footnote marker `[^label]` that is passed over.
const MAX_LABEL_CHARS: usize = 100;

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

/// A forbidden text that is searched in the text of a paragraph.
struct Scan {
    rule: usize,
    text: usize,
    /// What to find; in lower case if `whole_word`.
    needle: String,
    /// Found without regard to case and only between characters that are no letters or
    /// digits.
    whole_word: bool,
}

/// The rules in the form the check needs.
struct Rules<'a> {
    style: &'a StyleRules,
    names: &'a HashSet<String>,
    fillers: HashSet<&'a str>,
    /// Forbidden single words in lower case, with rule and text.
    words: HashMap<String, Vec<(usize, usize)>>,
    scans: Vec<Scan>,
}

impl<'a> Rules<'a> {
    fn new(style: &'a StyleRules, names: &'a HashSet<String>) -> Self {
        let mut words: HashMap<String, Vec<(usize, usize)>> = HashMap::new();
        let mut scans = Vec::new();
        for (rule, r) in style.rules.iter().enumerate() {
            for (text, forbidden) in r.forbidden.iter().enumerate() {
                let edge = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
                let whole_word =
                    edge(forbidden.chars().next()) && edge(forbidden.chars().next_back());
                if whole_word && forbidden.chars().all(char::is_alphanumeric) {
                    words
                        .entry(forbidden.to_lowercase())
                        .or_default()
                        .push((rule, text));
                } else {
                    scans.push(Scan {
                        rule,
                        text,
                        needle: if whole_word {
                            forbidden.to_lowercase()
                        } else {
                            forbidden.clone()
                        },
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

/// The findings of one chapter, in the order found; no more than `limit`.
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
    for block in blocks(markdown) {
        if chapter.full() || block.pos.bytes.start >= end {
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
        let text = prose(raw, hidden);
        chapter.paragraph(&text, from);
    }
    chapter.dialogue();
    chapter.out
}

/// `raw` with everything that is no prose turned into blanks, byte for byte, so that
/// offsets and line breaks stay: the ranges `hidden` (comments), the target of a
/// wiki-link with a label (`[[Ziel|`) and footnote markers (`[^1]`).
fn prose(raw: &str, hidden: impl Iterator<Item = (usize, usize)>) -> String {
    let mut bytes = raw.as_bytes().to_vec();
    let blank = |bytes: &mut Vec<u8>, from: usize, to: usize| {
        for b in &mut bytes[from..to] {
            if *b != b'\n' && *b != b'\r' {
                *b = b' ';
            }
        }
    };
    for (from, to) in hidden {
        blank(&mut bytes, from, to);
    }
    let mut at = 0;
    while let Some(open) = raw[at..].find("[[").map(|i| at + i + 2) {
        let Some(close) = raw[open..].find("]]").map(|i| open + i) else {
            break;
        };
        if let Some(pipe) = raw[open..close].find('|') {
            blank(&mut bytes, open, open + pipe + 1);
        }
        at = close + 2;
    }
    at = 0;
    while let Some(open) = raw[at..].find("[^").map(|i| at + i) {
        at = open + 2;
        // A label is short and has no blank; no search to the end of a long paragraph.
        let close = raw[at..]
            .char_indices()
            .take(MAX_LABEL_CHARS)
            .take_while(|(_, c)| !c.is_whitespace())
            .find(|&(_, c)| c == ']')
            .map(|(i, _)| at + i);
        if let Some(close) = close {
            blank(&mut bytes, open, close + 1);
            at = close + 1;
        }
    }
    // Whole characters became blanks, so this is still UTF-8.
    String::from_utf8_lossy(&bytes).into_owned()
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
            before = Some(c);
            if c.is_alphanumeric() || joins {
                // `3.5` and `z.B.` go on.
                ended = false;
                word.get_or_insert(i);
                continue;
            }
            if let Some(from) = word.take() {
                self.word(&text[from..i], start + from, open.is_some(), &mut sentence);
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
                None => open = closers_of(c),
            }
        }
        if let Some(from) = word {
            self.word(&text[from..], start + from, open.is_some(), &mut sentence);
        }
        self.end_sentence(&mut sentence);
        self.scan(text, start);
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
        let r = &self.rules.style.rules[rule];
        let mut message = format!(
            "Regel „{}“: „{}“ gefunden.",
            shown(&r.name),
            shown(&r.forbidden[text])
        );
        if let Some(hint) = &r.hint {
            message.push(' ');
            message.extend(one_line(hint).chars().take(HINT_CHARS));
        }
        self.find(FindingKind::StyleRule, Some(line), message);
    }

    /// Searches the forbidden texts that are no single word in the paragraph `text`.
    fn scan(&mut self, text: &str, start: usize) {
        let rules = self.rules;
        if rules.scans.is_empty() {
            return;
        }
        // Lower case never adds or removes a line break, so lines can be counted in it.
        let lower = rules
            .scans
            .iter()
            .any(|s| s.whole_word)
            .then(|| text.to_lowercase());
        let first = self.line(start);
        for scan in &rules.scans {
            let hay = match &lower {
                Some(lower) if scan.whole_word => lower.as_str(),
                _ => text,
            };
            let (mut read, mut line) = (0, first);
            for (at, found) in hay.match_indices(scan.needle.as_str()) {
                if self.full() {
                    return;
                }
                if scan.whole_word {
                    let letter = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
                    if letter(hay[..at].chars().next_back())
                        || letter(hay[at + found.len()..].chars().next())
                    {
                        continue;
                    }
                }
                let bytes = hay.as_bytes();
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

#[cfg(test)]
mod tests {
    use super::{line_starts, prose};

    #[test]
    fn lines_start_after_every_kind_of_break() {
        assert_eq!(line_starts(""), vec![0]);
        assert_eq!(line_starts("a\nb\r\nc\rd"), vec![0, 2, 5, 7]);
    }

    #[test]
    fn what_is_no_prose_becomes_blanks_of_the_same_length() {
        let raw = "Bei [[figuren/merle|Merle]] und [[Jost]].[^1] Ende <!-- x\ny --> hier [^ offen]";
        let hidden = raw.find("<!--").expect("comment");
        let stop = raw.find("-->").expect("end") + 3;
        let text = prose(raw, std::iter::once((hidden, stop)));
        assert_eq!(text.len(), raw.len());
        assert_eq!(
            text,
            "Bei [[              Merle]] und [[Jost]].     Ende       \n      hier [^ offen]"
        );
    }

    #[test]
    fn characters_of_several_bytes_become_blanks_byte_for_byte() {
        let raw = "[[Übergröße|Tür]] <!--ä-->";
        let text = prose(raw, std::iter::once((raw.len() - 9, raw.len())));
        assert_eq!(text.len(), raw.len());
        assert!(text.starts_with("[[             Tür]]"), "{text:?}");
        assert!(text.trim_end().ends_with("]]"));
    }
}
