//! Finds the entries of the almanac in the text of a chapter.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use unicode_normalization::UnicodeNormalization;
use writer_markdown::relink::{TargetKind, targets};
use writer_model::name_forms::{ARTICLES, ENDINGS, MAX_KNOWN, MAX_LETTERS, cases, parts};
use writer_model::prose::{MASK, manuscript_spans};
use writer_model::text::line_starts;
use writer_model::{Entry, EntryKind, MentionRules, Resolution, Resolver, word_key, words_at};

use crate::names::{Form, MAX_FORM_WORDS, PARTICLES, Strength, WordLists, forms};

/// Most entries a suggestion names.
pub const MAX_CANDIDATES: usize = 20;

/// Entries of the same name that are kept; with that many the name says nothing.
const MAX_SAME: usize = 200;

/// Ways to read the words so far that are followed at the same time.
const MAX_STATES: usize = 64;

/// How sure it is that a place means the entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Certainty {
    /// A wiki-link `[[…]]` to one entry.
    Link,
    /// A name or alias of one entry.
    Name,
    /// A part of a name that only one figure has.
    NamePart,
    /// A suggestion the author confirmed for one entry (`pruefung/erwaehnungen.yml`).
    Confirmed,
    /// Several entries may be meant.
    Ambiguous,
    /// A name inside a word with hyphens.
    Compound,
}

impl Certainty {
    pub const ALL: [Self; 6] = [
        Self::Link,
        Self::Name,
        Self::NamePart,
        Self::Confirmed,
        Self::Ambiguous,
        Self::Compound,
    ];

    /// Whether the place counts as an appearance; if not, it is a suggestion.
    #[must_use]
    pub fn is_certain(self) -> bool {
        matches!(
            self,
            Self::Link | Self::Name | Self::NamePart | Self::Confirmed
        )
    }
}

/// A place in a chapter that names an entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mention {
    /// Where the name stands in the file; of a wiki-link the whole link.
    pub bytes: Range<usize>,
    /// 1-based line of its start.
    pub line: usize,
    pub certainty: Certainty,
    /// The entries it may mean, as positions in the entries the [`Recognizer`] was made
    /// from; exactly one if it is certain, at most [`MAX_CANDIDATES`].
    pub entries: Vec<usize>,
}

/// A word of a form, as far as it decides which words of the text match.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct FormWord {
    key: String,
    figure: bool,
    adjective: bool,
    /// It begins in upper case, and so must the word in the text.
    upper: bool,
    /// As written, if it has nothing but capitals: "RFA" is not "Rfa".
    capitals: Option<String>,
}

impl FormWord {
    fn new(word: &str, kind: EntryKind, adjective: bool) -> Self {
        let letters = word.chars().filter(|c| c.is_alphabetic());
        let capitals = letters.clone().count() > 1 && letters.clone().all(char::is_uppercase);
        Self {
            key: word_key(word),
            figure: kind == EntryKind::Figure,
            adjective,
            upper: word.starts_with(char::is_uppercase),
            capitals: capitals.then(|| word.nfc().collect()),
        }
    }

    /// The keys of the words in the text that may be this one, itself first.
    fn accepted(&self) -> Vec<String> {
        let mut keys = vec![self.key.clone()];
        if self.capitals.is_some() {
            keys.push(format!("{}s", self.key));
        } else if ARTICLES.contains(&self.key.as_str()) {
            // "Fafnir der Unversicherte", "Fafnirs des Unversicherten".
            if self.figure {
                keys.extend(ARTICLES.iter().map(|article| (*article).to_owned()));
            }
        } else if self.upper || self.adjective {
            keys.extend(ENDINGS.iter().map(|ending| format!("{}{ending}", self.key)));
            let kind = if self.figure {
                EntryKind::Figure
            } else {
                EntryKind::Term
            };
            keys.extend(cases(&self.key, kind, self.adjective));
        }
        let mut seen = HashSet::new();
        keys.retain(|key| seen.insert(key.clone()));
        keys
    }

    /// Whether `word` in the text is written like this word, letters apart.
    fn is_written_like(&self, word: &str) -> bool {
        match &self.capitals {
            Some(capitals) => {
                let word: String = word.nfc().collect();
                word.strip_prefix(capitals.as_str())
                    .is_some_and(|rest| rest.is_empty() || rest == "s")
            }
            None => !self.upper || word.starts_with(char::is_uppercase),
        }
    }
}

/// An entry a place may mean.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Candidate {
    entry: usize,
    strength: Strength,
    /// The text has the name in another case.
    inflected: bool,
}

/// A word of the chapter.
struct Token<'t> {
    start: usize,
    end: usize,
    text: &'t str,
    key: String,
    /// What stands between the word before and this one ([`separator`]); `None` if no
    /// name reaches across.
    before: Option<String>,
}

/// Knows all names of an almanac and finds them in a text.
///
/// Make it once for a series and use it for every chapter; it holds no text.
pub struct Recognizer<'e> {
    entries: &'e [Entry],
    resolver: Resolver<'e>,
    /// The position of each entry by kind and id.
    places: HashMap<(EntryKind, &'e str), usize>,
    lists: WordLists,
    words: Vec<FormWord>,
    /// The words a key of the text may be, each with whether in another case.
    accepted: HashMap<String, Vec<(usize, bool)>>,
    /// From a step of a form with the separator and the word behind it to the next step.
    steps: HashMap<(usize, String, usize), usize>,
    /// The forms that end at a step.
    ends: Vec<Vec<(usize, Strength)>>,
}

impl<'e> Recognizer<'e> {
    /// Takes the names and aliases of `entries` with the rules of the series.
    #[must_use]
    pub fn new(entries: &'e [Entry], rules: &MentionRules) -> Self {
        let mut recognizer = Self {
            entries,
            resolver: Resolver::new(entries),
            places: (entries.iter().enumerate())
                .map(|(at, entry)| ((entry.kind, entry.id.as_str()), at))
                .collect(),
            lists: WordLists::new(rules),
            words: Vec::new(),
            accepted: HashMap::new(),
            steps: HashMap::new(),
            ends: vec![Vec::new()],
        };
        let mut ids = HashMap::new();
        let mut known = 0;
        for (at, entry) in entries.iter().enumerate() {
            for form in forms(entry, &recognizer.lists) {
                // Far more than a series has; keeps a broken almanac from filling the memory.
                if known < MAX_KNOWN {
                    known += recognizer.add(at, entry.kind, &form, &mut ids);
                }
            }
        }
        recognizer
    }

    /// Adds a form of the entry `at` and returns its words.
    fn add(
        &mut self,
        at: usize,
        kind: EntryKind,
        Form {
            text: form,
            behind_article,
            strength,
        }: &Form,
        ids: &mut HashMap<FormWord, usize>,
    ) -> usize {
        let words: Vec<_> = words_at(form).zip(parts(form, kind)).collect();
        let letters = |word: &str| word.chars().filter(|c| c.is_alphabetic()).count();
        if words.len() > MAX_FORM_WORDS
            || words.iter().any(|((_, w), _)| w.len() > 4 * MAX_LETTERS)
            || words.iter().map(|((_, w), _)| letters(w)).sum::<usize>() < 2
        {
            return 0;
        }
        let mut step = 0;
        let mut end = 0;
        for (i, ((start, word), (_, adjective))) in words.iter().enumerate() {
            let before = if i == 0 {
                Some(String::new())
            } else {
                separator(&form[end..*start])
            };
            let Some(before) = before else { return 0 };
            end = start + word.len();
            let word = FormWord::new(word, kind, *adjective || (i == 0 && *behind_article));
            let id = match ids.get(&word) {
                Some(id) => *id,
                None => {
                    let id = self.words.len();
                    for (n, key) in word.accepted().into_iter().enumerate() {
                        self.accepted.entry(key).or_default().push((id, n > 0));
                    }
                    ids.insert(word.clone(), id);
                    self.words.push(word);
                    id
                }
            };
            let next = self.ends.len();
            step = *self.steps.entry((step, before, id)).or_insert(next);
            if step == next {
                self.ends.push(Vec::new());
            }
        }
        let ends = &mut self.ends[step];
        if step > 0 && ends.len() < MAX_SAME && !ends.contains(&(at, *strength)) {
            ends.push((at, *strength));
        }
        words.len()
    }

    /// The mentions in the manuscript text of the chapter `markdown`, by their start. No two
    /// overlap. Workshop, comments, code and front matter have none.
    #[must_use]
    pub fn mentions(&self, markdown: &str) -> Vec<Mention> {
        let (text, spans) = manuscript_spans(markdown);
        let starts = line_starts(markdown);
        let mut found = self.links(markdown, &text);
        let links: Vec<Range<usize>> = found.iter().map(|m| m.bytes.clone()).collect();
        for (from, to) in spans {
            let tokens = tokens(&text, from, to, &links);
            let mut i = 0;
            while i < tokens.len() {
                match self.mention_at(&text, &tokens, i) {
                    Some((mention, next)) => {
                        found.push(mention);
                        i = next;
                    }
                    None => i += 1,
                }
            }
        }
        found.sort_by_key(|m| m.bytes.start);
        for mention in &mut found {
            mention.line = starts.partition_point(|start| *start <= mention.bytes.start);
        }
        found
    }

    /// The wiki-links of the manuscript text that lead to entries, in the order of the text.
    fn links(&self, markdown: &str, text: &str) -> Vec<Mention> {
        let mut found = Vec::new();
        // A name may stand in many links and lead to many entries.
        let mut known: HashMap<String, Option<(Certainty, Vec<usize>)>> = HashMap::new();
        for target in targets(markdown) {
            let mut bytes = target.link.bytes.start..target.link.bytes.end;
            if target.kind != TargetKind::WikiLink
                || target.raw.is_empty()
                || text.as_bytes().get(bytes.start).is_none_or(|b| *b == MASK)
            {
                continue;
            }
            let named = known
                .entry(target.raw)
                .or_insert_with_key(|name| self.linked(name));
            let Some((certainty, entries)) = named.clone() else {
                continue;
            };
            // In a table the backslash before a `|` is not counted.
            if !markdown[bytes.clone()].ends_with("]]") && markdown[bytes.end..].starts_with(']') {
                bytes.end += 1;
            }
            found.push(Mention {
                bytes,
                line: 0,
                certainty,
                entries,
            });
        }
        found
    }

    /// The mention that starts at the word `i`, with the word behind it.
    fn mention_at(&self, text: &str, tokens: &[Token], i: usize) -> Option<(Mention, usize)> {
        let (mut candidates, end) = self.longest(tokens, i)?;
        self.prefer(&mut candidates);
        let title = i > 0
            && tokens[i].before.as_deref().is_some_and(|behind| {
                let word = &tokens[i - 1];
                self.lists.leads(word.text, &word.key, behind)
            });
        self.by_context(&mut candidates, title, tokens, i);
        let named = title && self.kind(candidates[0]) == EntryKind::Figure;
        if end == i + 1 && !named && self.is_exception(&tokens[i]) {
            return None;
        }
        let bytes = tokens[i].start..tokens[end - 1].end;
        let hyphen_before = tokens[i].before.as_deref() == Some("-");
        let certainty = if hyphen_before || is_joined(&text[bytes.end..]) {
            Certainty::Compound
        } else if candidates.len() > 1 {
            Certainty::Ambiguous
        } else if candidates[0].strength == Strength::Part {
            Certainty::NamePart
        } else {
            Certainty::Name
        };
        candidates.truncate(MAX_CANDIDATES);
        let mention = Mention {
            bytes,
            line: 0,
            certainty,
            entries: candidates.iter().map(|c| c.entry).collect(),
        };
        Some((mention, end))
    }

    /// The entries a link to `name` leads to; `None` if to none.
    fn linked(&self, name: &str) -> Option<(Certainty, Vec<usize>)> {
        let at = |kind: EntryKind, id: &str| self.places.get(&(kind, id)).copied();
        match self.resolver.resolve(name) {
            Resolution::Entry { kind, id } => Some((Certainty::Link, vec![at(kind, &id)?])),
            Resolution::Ambiguous(named) => Some((
                Certainty::Ambiguous,
                named
                    .iter()
                    .filter_map(|(kind, id)| at(*kind, id))
                    .take(MAX_CANDIDATES)
                    .collect(),
            )),
            Resolution::Missing => None,
        }
    }

    fn kind(&self, candidate: Candidate) -> EntryKind {
        self.entries[candidate.entry].kind
    }

    /// The entries of the longest name that starts at the word `i`, by their order in the
    /// almanac and never none, with the word behind it.
    fn longest(&self, tokens: &[Token], i: usize) -> Option<(Vec<Candidate>, usize)> {
        let (names, part) = self.walk(tokens, i);
        let names = names.map(|(c, end)| self.with_parts(tokens, c, end));
        let part = part.map(|(c, end)| self.with_parts(tokens, c, end));
        let (mut candidates, end) = match (names, part) {
            (Some(a), Some(b)) if a.1 == b.1 => ([a.0, b.0].concat(), a.1),
            (Some(a), Some(b)) => {
                if a.1 > b.1 {
                    a
                } else {
                    b
                }
            }
            (a, b) => a.or(b)?,
        };
        // An entry counts once, with its strongest name.
        candidates.sort_by_key(|c| (c.entry, std::cmp::Reverse(c.strength), c.inflected));
        candidates.dedup_by_key(|c| c.entry);
        Some((candidates, end))
    }

    /// The longest name and the longest part of a name from the word `i` on, each with its
    /// entries and the word behind it.
    #[allow(clippy::type_complexity)]
    fn walk(
        &self,
        tokens: &[Token],
        i: usize,
    ) -> (
        Option<(Vec<Candidate>, usize)>,
        Option<(Vec<Candidate>, usize)>,
    ) {
        let (mut names, mut part) = (None, None);
        let mut states = vec![(0, false)];
        for (n, token) in tokens[i..].iter().enumerate() {
            let before = if n == 0 {
                Some("")
            } else {
                token.before.as_deref()
            };
            let (Some(before), Some(words)) = (before, self.accepted.get(&token.key)) else {
                break;
            };
            let mut next: Vec<(usize, bool)> = Vec::new();
            for &(word, other_case) in words {
                if !self.words[word].is_written_like(token.text) {
                    continue;
                }
                for &(step, inflected) in &states {
                    let to = (step, before.to_owned(), word);
                    let Some(step) = self.steps.get(&to) else {
                        continue;
                    };
                    let state = (*step, inflected || other_case);
                    if next.len() < MAX_STATES && !next.contains(&state) {
                        next.push(state);
                    }
                }
            }
            if next.is_empty() {
                break;
            }
            let ends = |parts: bool| {
                let found: Vec<Candidate> = next
                    .iter()
                    .flat_map(|&(step, inflected)| {
                        self.ends[step]
                            .iter()
                            .map(move |&(entry, strength)| Candidate {
                                entry,
                                strength,
                                inflected,
                            })
                    })
                    .filter(|c| (c.strength == Strength::Part) == parts)
                    .collect();
                (!found.is_empty()).then_some((found, i + n + 1))
            };
            names = ends(false).or(names);
            part = ends(true).or(part);
            states = next;
        }
        (names, part)
    }

    /// Takes in the parts of names behind a name, as long as one of its entries has them:
    /// "Jost Tann" is the one Tann who is called Jost, "Jost von Tann" as well.
    fn with_parts(
        &self,
        tokens: &[Token],
        mut candidates: Vec<Candidate>,
        mut end: usize,
    ) -> (Vec<Candidate>, usize) {
        loop {
            let mut at = end;
            let blank = |at: usize| {
                tokens
                    .get(at)
                    .is_some_and(|t| t.before.as_deref() == Some(" "))
            };
            while blank(at)
                && at < end + 2
                && PARTICLES.contains(&tokens[at].key.as_str())
                && tokens[at].text.starts_with(char::is_lowercase)
            {
                at += 1;
            }
            if !blank(at) {
                break;
            }
            let Some((more, next)) = self.walk(tokens, at).1 else {
                break;
            };
            let more: HashSet<usize> = more.iter().map(|c| c.entry).collect();
            let both: Vec<_> = candidates
                .iter()
                .copied()
                .filter(|c| more.contains(&c.entry))
                .collect();
            if both.is_empty() {
                break;
            }
            (candidates, end) = (both, next);
        }
        (candidates, end)
    }

    /// Leaves out the entries whose name fits worse: another case where one is named
    /// exactly, a name without its addition where one is named so, and the part of the name
    /// of a figure where another figure has that name.
    fn prefer(&self, candidates: &mut Vec<Candidate>) {
        if candidates.iter().any(|c| !c.inflected) {
            candidates.retain(|c| !c.inflected);
        }
        if candidates.iter().any(|c| c.strength == Strength::Name) {
            candidates.retain(|c| c.strength != Strength::Short);
        }
        let figure = candidates
            .iter()
            .any(|c| c.strength > Strength::Part && self.kind(*c) == EntryKind::Figure);
        if figure {
            candidates.retain(|c| c.strength > Strength::Part);
        }
    }

    /// Behind a title stands a figure, behind "in" rather a place than a figure.
    fn by_context(&self, candidates: &mut Vec<Candidate>, title: bool, tokens: &[Token], i: usize) {
        let has = |candidates: &[Candidate], kind| candidates.iter().any(|c| self.kind(*c) == kind);
        if title {
            if has(candidates, EntryKind::Figure) {
                candidates.retain(|c| self.kind(*c) == EntryKind::Figure);
            }
        } else if i > 0
            && tokens[i].before.as_deref() == Some(" ")
            && tokens[i - 1].key == "in"
            && has(candidates, EntryKind::Place)
        {
            candidates.retain(|c| self.kind(*c) != EntryKind::Figure);
        }
    }

    /// Whether `token` is a word that alone never counts, also in another case.
    fn is_exception(&self, token: &Token) -> bool {
        let exceptions = &self.lists.exceptions;
        !exceptions.is_empty()
            && (exceptions.contains(&token.key)
                || self.accepted.get(&token.key).is_some_and(|words| {
                    words
                        .iter()
                        .any(|&(word, _)| exceptions.contains(&self.words[word].key))
                }))
    }
}

/// Whether a hyphen joins what stands before `rest` to it, also behind the marks of
/// emphasis; two hyphens are a dash.
pub(crate) fn is_joined(rest: &str) -> bool {
    let hyphen = |c| matches!(c, '-' | '\u{2010}' | '\u{2011}');
    let rest = rest.trim_start_matches(['*', '_', '\u{ad}']);
    let mut chars = rest.chars();
    chars.next().is_some_and(hyphen) && !chars.next().is_some_and(hyphen)
}

/// The words of `text[from..to]` outside of `links`, which are sorted.
fn tokens<'t>(text: &'t str, from: usize, to: usize, links: &[Range<usize>]) -> Vec<Token<'t>> {
    let mut tokens: Vec<Token> = Vec::new();
    for (at, word) in words_at(&text[from..to]) {
        let (start, end) = (from + at, from + at + word.len());
        let link = links.partition_point(|link| link.end <= start);
        if links.get(link).is_some_and(|link| link.start < end) {
            continue;
        }
        let before = tokens
            .last()
            .and_then(|last| separator(&text[last.end..start]));
        tokens.push(Token {
            start,
            end,
            text: word,
            key: if word.len() > 4 * MAX_LETTERS {
                String::new()
            } else {
                word_key(word)
            },
            before,
        });
    }
    tokens
}

/// What stands between two words of a name, so that the text and the almanac compare:
/// blanks and one line break as one blank, without the marks of emphasis and quotes.
/// `None` if no name reaches across it.
fn separator(between: &str) -> Option<String> {
    // Longer than anything inside a name.
    if between.len() > 40 {
        return None;
    }
    let mut out = String::new();
    let mut breaks = 0;
    let mut line_start = false;
    for c in between.replace("\r\n", "\n").chars() {
        if c == '\n' || c == '\r' {
            breaks += 1;
            line_start = true;
        }
        if breaks > 1 || c.is_alphanumeric() || c == char::from(MASK) {
            return None;
        }
        match c {
            c if c.is_whitespace() => {
                if !out.ends_with(' ') {
                    out.push(' ');
                }
                continue;
            }
            // The mark of a quote at the start of a line.
            '>' if line_start => continue,
            '*' | '_' | '\u{ad}' => {}
            '\u{2019}' => out.push('\''),
            '\u{2010}' | '\u{2011}' => out.push('-'),
            c => out.push(c),
        }
        line_start = false;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::separator;

    #[test]
    fn separators_compare_across_lines_and_emphasis() {
        for (between, expected) in [
            (" ", Some(" ")),
            ("\u{a0}", Some(" ")),
            ("* ", Some(" ")),
            ("\r\n", Some(" ")),
            ("\n> ", Some(" ")),
            (". ", Some(". ")),
            ("\u{2011}", Some("-")),
            ("\n\n", None),
            ("\n>\n> ", None),
            ("\u{1f}", None),
            ("\n- ", Some(" - ")),
        ] {
            assert_eq!(separator(between).as_deref(), expected, "{between:?}");
        }
    }
}
