//! The style rules of the series, applied to the prose of its chapters.
//!
//! Checked are the paragraphs directly below the document, up to the workshop of the
//! chapter: no headings, quotes, lists, code, comments or front matter, and inside a
//! paragraph no inline code, link target or HTML tag. A word is a run
//! of letters, digits and combining marks that begins with a letter or digit
//! ([`writer_model::word_len`]); a hyphen or
//! apostrophe between two of them belongs to it, and so does a point or comma between two
//! digits. Words are compared in the form of [`writer_model::word_key`].
//! Every rule is off unless `stil` in `reihe.yml` sets it
//! ([`writer_model::StyleRules`]).

use std::collections::{HashMap, HashSet};
use std::path::Path;

use writer_model::text::line_starts;
use writer_model::{
    SeriesFolder, StyleRules, one_line, shown, word_char, word_key, word_len, words,
};

use crate::consistency::MAX_FINDINGS;
use crate::finding::{Finding, FindingKind};
use crate::prose::{MASK, chapter_prose, chapters_findings};
use crate::review::ReviewScope;

/// Letters a word needs to count as a repetition; shorter words repeat all the time.
const MIN_REPEATED_LETTERS: usize = 5;

/// Bytes between two words over which a forbidden phrase is still found; a forbidden text
/// is shorter (`writer_model::MAX_FORBIDDEN_CHARS`, each of at most four bytes).
const MAX_GAP: usize = 400;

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
    check_style_in(folder, &ReviewScope::Series)
}

/// Like [`check_style`], but only in the chapters of `scope`; no other is read.
#[must_use]
pub fn check_style_in(folder: &SeriesFolder, scope: &ReviewScope) -> Vec<Finding> {
    let Some(series) = &folder.series else {
        return Vec::new();
    };
    if series.style.is_empty() {
        return Vec::new();
    }
    let names = name_words(folder);
    let rules = Rules::new(&series.style, &names);
    chapters_findings(folder, scope, |text, path, limit| {
        chapter_findings(text, &rules, path, limit)
    })
}

/// Checks the text of one chapter file against `rules`.
///
/// `names` are words that never count as a repetition, in the form of
/// [`word_key`] ([`name_words`]); `path` is the path of the findings. The findings are sorted by line,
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

/// The words of the names and aliases of all entries of `folder`, in the form of
/// [`word_key`].
#[must_use]
pub fn name_words(folder: &SeriesFolder) -> HashSet<String> {
    folder
        .entries
        .iter()
        .flat_map(|entry| std::iter::once(&entry.name).chain(&entry.aliases))
        .flat_map(|name| words(name))
        .map(word_key)
        .collect()
}

/// Whether `text` begins and ends inside a word ([`word_len`]), so that it is searched
/// as whole words.
fn of_words(text: &str) -> bool {
    let mut rest = text;
    if word_len(rest) == 0 {
        return false;
    }
    while let Some(c) = rest.chars().next() {
        match word_len(rest) {
            0 => rest = &rest[c.len_utf8()..],
            len if len == rest.len() => return true,
            len => rest = &rest[len..],
        }
    }
    false
}

/// A forbidden text that is no whole word, searched as written in the prose of a chapter.
struct Scan {
    rule: usize,
    text: usize,
    needle: String,
}

/// The forbidden whole words and phrases, as a tree over their words: a text is found by
/// walking it word by word, whatever the number of forbidden texts.
#[derive(Default)]
struct Phrases {
    /// The node behind each first word, in the form of [`word_key`].
    first: HashMap<String, usize>,
    nodes: Vec<Node>,
}

#[derive(Default)]
struct Node {
    /// The node behind each further word, by [`step`].
    next: HashMap<String, usize>,
    /// Rule and text of the forbidden texts that end here; each rule once.
    ends: Vec<(usize, usize)>,
}

/// The key of the step to the word `word` behind the gap `gap`.
fn step(key: &mut String, gap: &str, word: &str) {
    key.clear();
    key.push_str(gap);
    key.push('\0');
    key.push_str(word);
}

/// Adds `c`, a character between two words, to `gap` in the form in which gaps are
/// compared: white space of any length is one blank, and the marks of emphasis, of a
/// hard line break and the brackets of a link do not count.
fn push_gap(gap: &mut String, c: char) {
    if c.is_whitespace() {
        if !gap.ends_with(' ') {
            gap.push(' ');
        }
    } else if !matches!(c, '*' | '_' | '\\' | '[' | ']') {
        gap.push(c);
    }
}

impl Phrases {
    /// Adds the forbidden text `forbidden`, which begins and ends inside a word
    /// ([`of_words`]).
    fn add(&mut self, forbidden: &str, rule: usize, text: usize) {
        let (mut node, mut gap, mut key) = (None, String::new(), String::new());
        let mut rest = forbidden;
        while !rest.is_empty() {
            let end = word_len(rest);
            if end == 0 {
                let mut chars = rest.chars();
                if let Some(c) = chars.next() {
                    push_gap(&mut gap, c);
                }
                rest = chars.as_str();
                continue;
            }
            // Each word on its own: NFC could join a mark to the character before the word.
            let word = word_key(&rest[..end]);
            let fresh = self.nodes.len();
            let reached = match node {
                None => *self.first.entry(word).or_insert(fresh),
                Some(from) => {
                    step(&mut key, &gap, &word);
                    let from: &mut Node = &mut self.nodes[from];
                    *from.next.entry(key.clone()).or_insert(fresh)
                }
            };
            if reached == fresh {
                self.nodes.push(Node::default());
            }
            node = Some(reached);
            gap.clear();
            rest = &rest[end..];
        }
        if let Some(node) = node {
            let ends = &mut self.nodes[node].ends;
            // `Halt` and `halt` of one rule are one finding.
            if ends.iter().all(|&(other, _)| other != rule) {
                ends.push((rule, text));
            }
        }
    }
}

/// The rules in the form the check needs.
struct Rules<'a> {
    style: &'a StyleRules,
    names: &'a HashSet<String>,
    fillers: HashSet<&'a str>,
    phrases: Phrases,
    scans: Vec<Scan>,
    /// The message of each forbidden text of each rule.
    messages: Vec<Vec<String>>,
}

impl<'a> Rules<'a> {
    fn new(style: &'a StyleRules, names: &'a HashSet<String>) -> Self {
        let mut phrases = Phrases::default();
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
                if of_words(forbidden) {
                    phrases.add(forbidden, rule, text);
                } else if !forbidden.bytes().any(|b| b == MASK) {
                    scans.push(Scan {
                        rule,
                        text,
                        needle: forbidden.clone(),
                    });
                }
            }
        }
        Self {
            style,
            names,
            fillers: style.fillers.iter().map(String::as_str).collect(),
            phrases,
            scans,
            messages,
        }
    }

    /// Whether `word` (in the form of [`word_key`]) is a name: each of its parts is a word
    /// of a name, also with an `s` behind it.
    fn is_name(&self, word: &str) -> bool {
        words(word).all(|part| {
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
    let mut chapter = Chapter {
        rules,
        path,
        lines: line_starts(markdown),
        words: 0,
        spoken: 0,
        last: HashMap::new(),
        walk: Walk::default(),
        out: Vec::new(),
        limit,
    };
    let (text, paragraphs) = chapter_prose(markdown);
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

/// Whether a quotation can open between `before` and `next`: at the start of a word, not
/// behind a letter, digit or punctuation mark as in `15"` or `fort.“`, and not before
/// white space as in `*fort*“ Dann`.
fn opens_between(before: Option<char>, next: Option<char>) -> bool {
    next.is_some_and(|n| !n.is_whitespace())
        && before.is_none_or(|b| {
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
    /// Where each word that can repeat stood last, by [`word_key`]: its number and byte
    /// offset.
    last: HashMap<String, (usize, usize)>,
    walk: Walk,
    out: Vec<Finding>,
    limit: usize,
}

/// Where the paragraph being read stands in the forbidden phrases.
#[derive(Default)]
struct Walk {
    /// The node reached by each phrase that has begun, with the byte offset of its first
    /// word in the file. No more than the longest forbidden text has words
    /// (`writer_model::MAX_FORBIDDEN_WORDS`).
    active: Vec<(usize, usize)>,
    /// What stands between the last word and the next, as [`push_gap`] keeps it.
    gap: String,
    /// Line breaks in the gap; a phrase goes on over one, not over a blank line.
    breaks: usize,
    after_return: bool,
    /// The gap holds something no phrase reaches over: a comment or other masked text, a
    /// blank line or more than a forbidden text can hold.
    broken: bool,
    key: String,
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
                suggestion: None,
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
        self.walk.active.clear();
        self.walk.broken = false;
        let phrases = !self.rules.phrases.first.is_empty();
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
            // A combining mark goes on a word, it begins none.
            if c.is_alphanumeric() || (word.is_some() && word_char(c)) || joins {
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
            if phrases {
                self.gap(c);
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
                None if opens_between(behind, next) => open = closers_of(c),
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
        let lower = word_key(word);
        if rules.fillers.contains(lower.as_str()) {
            let line = self.line(at);
            self.find(
                FindingKind::Filler,
                Some(line),
                format!("Füllwort „{}“.", shown(word)),
            );
        }
        if !rules.phrases.first.is_empty() {
            let mut rest = word;
            while !rest.is_empty() && !self.full() {
                let end = word_len(rest);
                if end == 0 {
                    let mut chars = rest.chars();
                    if let Some(c) = chars.next() {
                        self.gap(c);
                    }
                    rest = chars.as_str();
                } else {
                    self.step(&word_key(&rest[..end]), at);
                    rest = &rest[end..];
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

    /// Reads `c`, a character between two words, for the forbidden phrases.
    fn gap(&mut self, c: char) {
        let walk = &mut self.walk;
        if walk.broken || walk.active.is_empty() {
            return;
        }
        if c == '\r' || (c == '\n' && !walk.after_return) {
            walk.breaks += 1;
        }
        walk.after_return = c == '\r';
        push_gap(&mut walk.gap, c);
        walk.broken = c == char::from(MASK) || walk.breaks > 1 || walk.gap.len() > MAX_GAP;
    }

    /// Reads `word`, a run of word characters in the form of [`word_key`] in the word at
    /// the byte offset `at` of the file, for the forbidden phrases: every phrase that has begun
    /// goes on with it or ends, and a new one may begin.
    fn step(&mut self, word: &str, at: usize) {
        let rules = self.rules;
        let mut walk = std::mem::take(&mut self.walk);
        let mut reached = Vec::new();
        if !walk.broken {
            for &(node, start) in &walk.active {
                step(&mut walk.key, &walk.gap, word);
                if let Some(&next) = rules.phrases.nodes[node].next.get(walk.key.as_str()) {
                    reached.push((next, start));
                }
            }
        }
        if let Some(&node) = rules.phrases.first.get(word) {
            reached.push((node, at));
        }
        for &(node, start) in &reached {
            for &(rule, text) in &rules.phrases.nodes[node].ends {
                self.forbidden(rule, text, self.line(start));
            }
        }
        walk.active = reached;
        walk.gap.clear();
        walk.breaks = 0;
        walk.after_return = false;
        walk.broken = false;
        self.walk = walk;
    }

    /// Searches the forbidden texts that are no whole word in `text`, the whole chapter
    /// with everything but its prose masked: once for each text, not for each paragraph.
    fn scan(&mut self, text: &str) {
        let rules = self.rules;
        let bytes = text.as_bytes();
        for scan in &rules.scans {
            let (mut read, mut line) = (0, 1);
            for (at, _) in text.match_indices(scan.needle.as_str()) {
                if self.full() {
                    return;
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
