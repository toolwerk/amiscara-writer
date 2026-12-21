//! Names in a chapter that the almanac does not know yet.
//!
//! German writes every noun in upper case, and there is no dictionary on the Mac. A word
//! in upper case therefore counts as a new name only if the series never uses it as an
//! ordinary word: never in lower case and never behind an article or another word that
//! goes with a noun ("der", "ein", "sein", "diese", "zwei", "im"), also with up to three
//! words in lower case between ("die alte graue Flutmarke"). The rules are described for
//! authors in `docs/format.md`, section "Erwähnungen", paragraph "Neue Namen".

use std::collections::HashSet;
use std::ops::Range;

use writer_markdown::relink::{TargetKind, targets};
use writer_model::name_forms::MAX_LETTERS;
use writer_model::prose::{MASK, manuscript_spans};
use writer_model::{MentionRules, word_key, words_at};

use crate::Mention;
use crate::names::WordLists;
use crate::recognize::is_joined;

/// Most ordinary words a [`Vocabulary`] keeps; far more than a series has.
pub const MAX_VOCABULARY: usize = 1_000_000;

/// Most words of one new name: "Hanne Quastenfels" is one, a sentence of names is not.
pub const MAX_NAME_WORDS: usize = 4;

/// Most characters of one new name; a longer one is left out.
pub const MAX_NAME_CHARS: usize = 200;

/// Most words in lower case between a word that goes with a noun and the noun.
const MAX_BETWEEN: usize = 3;

/// Articles, which always go with a noun.
const ARTICLES: &[&str] = &[
    "der", "die", "das", "den", "dem", "des", "ein", "eine", "einer", "eines", "einen", "einem",
];

/// Stems of words that go with a noun, each with one of [`STEM_ENDINGS`]: "kein", "seine",
/// "dieser", "jedem", "alle", "beiden".
const STEMS: &[&str] = &[
    "kein", "mein", "dein", "sein", "ihr", "unser", "euer", "eur", "dies", "jen", "jed", "manch",
    "solch", "welch", "all", "viel", "wenig", "einig", "mehrer", "beid", "etlich",
];

const STEM_ENDINGS: &[&str] = &["", "e", "er", "es", "en", "em"];

/// Numbers and prepositions joined with an article, which go with a noun as well.
const OTHERS: &[&str] = &[
    "zwei", "drei", "vier", "fünf", "sechs", "sieben", "acht", "neun", "zehn", "elf", "zwölf",
    "hundert", "tausend", "im", "am", "zum", "zur", "vom", "beim", "ins", "ans", "aufs", "ums",
    "übers", "fürs",
];

/// Words behind which a name is rather a place than a figure.
const PLACE_WORDS: &[&str] = &["in", "nach", "aus"];

/// Marks of a quote that may stand before the first word of a sentence.
const QUOTES: &[char] = &['"', '\'', '„', '“', '”', '‚', '‘', '’', '»', '«', '›', '‹'];

/// A name in a chapter that the almanac does not know.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownName {
    /// Where it stands in the file: from its first to its last word.
    pub bytes: Range<usize>,
    /// The name as an entry would have it: one blank between its words, a single word
    /// without the `s` of the genitive if the text has it without.
    pub name: String,
    /// Somewhere in the text it stands right behind "in", "nach" or "aus".
    pub place: bool,
}

/// The words a series uses as ordinary words, in the form of [`word_key`].
#[derive(Debug, Default, Clone)]
pub struct Vocabulary {
    ordinary: HashSet<String>,
}

impl Vocabulary {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Takes the ordinary words of the manuscript text of the chapter `markdown`.
    pub fn add(&mut self, markdown: &str) {
        let (text, spans) = manuscript_spans(markdown);
        for (from, to) in spans {
            self.add_span(&text[from..to]);
        }
    }

    /// Takes the ordinary words of `other`, as far as there is room.
    pub fn merge(&mut self, other: Self) {
        if self.ordinary.is_empty() && other.ordinary.len() <= MAX_VOCABULARY {
            self.ordinary = other.ordinary;
            return;
        }
        for key in other.ordinary {
            if self.ordinary.len() >= MAX_VOCABULARY {
                break;
            }
            self.ordinary.insert(key);
        }
    }

    /// Whether the word with the key `key` is an ordinary word.
    #[must_use]
    pub fn is_ordinary(&self, key: &str) -> bool {
        self.ordinary.contains(key)
    }

    /// How many ordinary words it knows.
    #[must_use]
    pub fn len(&self) -> usize {
        self.ordinary.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.ordinary.is_empty()
    }

    fn add_span(&mut self, span: &str) {
        // The words before, at most as many as may stand between a companion and its noun.
        let mut recent: Vec<(usize, &str)> = Vec::with_capacity(MAX_BETWEEN + 2);
        let mut key = String::new();
        for (at, word) in words_at(span) {
            if word.len() > 4 * MAX_LETTERS {
                recent.clear();
                continue;
            }
            let ordinary =
                starts_lower(word) || (starts_upper(word) && behind_companion(span, &recent, at));
            if ordinary && self.ordinary.len() < MAX_VOCABULARY {
                key_into(word, &mut key);
                if !self.ordinary.contains(&key) {
                    self.ordinary.insert(key.clone());
                }
            }
            if recent.len() > MAX_BETWEEN {
                recent.remove(0);
            }
            recent.push((at, word));
        }
    }
}

/// The new names in the manuscript text of the chapter `markdown`, by their start, outside
/// of its `mentions` (by their start) and of every wiki-link. Workshop, comments, code and
/// front matter have none.
///
/// A word counts if it begins in upper case, has a letter in lower case, no digit and at
/// least two letters; stands in no word with hyphens; is no title and no exception of
/// `rules`; and is ordinary neither in `series` nor in `markdown` itself. At the start of a
/// sentence or line it counts only where the same word counts elsewhere in the text.
/// Words that count and stand one blank apart are one name, of at most
/// [`MAX_NAME_WORDS`] words.
#[must_use]
pub fn unknown_names(
    markdown: &str,
    mentions: &[Mention],
    series: &Vocabulary,
    rules: &MentionRules,
) -> Vec<UnknownName> {
    let lists = WordLists::new(rules);
    let (text, spans) = manuscript_spans(markdown);
    let mut own = Vocabulary::new();
    for &(from, to) in &spans {
        own.add_span(&text[from..to]);
    }
    let mut taken: Vec<Range<usize>> = mentions.iter().map(|m| m.bytes.clone()).collect();
    taken.extend(
        targets(markdown)
            .into_iter()
            .filter(|t| t.kind == TargetKind::WikiLink)
            .map(|t| t.link.bytes.start..t.link.bytes.end),
    );
    taken.sort_by_key(|range| range.start);

    let mut words: Vec<Candidate> = Vec::new();
    for &(from, to) in &spans {
        let mut before: Option<(usize, &str)> = None;
        // The start of the line of the word, how far the text was looked at for it and
        // where the line has more than marks: each part of the block is read once.
        let (mut line, mut seen, mut body) = (from, from, None);
        for (at, word) in words_at(&text[from..to]) {
            let (start, end) = (from + at, from + at + word.len());
            let previous = before.replace((end, word));
            if !looks_like_name(word) || overlaps(&taken, start, end) {
                continue;
            }
            if hyphen_before(&text[..start]) || is_joined(&text[end..]) {
                continue;
            }
            let key = word_key(word);
            // An exception also in the genitive: "Hannes" where "Hanne" is ignored.
            let exception = |key: &str| lists.exceptions.contains(key);
            if lists.is_title(&key)
                || exception(&key)
                || key.strip_suffix('s').is_some_and(exception)
                || series.is_ordinary(&key)
                || own.is_ordinary(&key)
            {
                continue;
            }
            let titled = previous.is_some_and(|(prev_end, prev)| {
                text[prev_end..start] == *". " && lists.leads(prev, &word_key(prev), ". ")
            });
            let place = previous.is_some_and(|(prev_end, prev)| {
                &text[prev_end..start] == " " && PLACE_WORDS.contains(&prev.to_lowercase().as_str())
            });
            if let Some(at) = text[seen..start].rfind('\n') {
                line = seen + at + 1;
                body = None;
            }
            seen = start;
            let body = *body.get_or_insert_with(|| line + line_body(&text[line..to]));
            words.push(Candidate {
                start,
                end,
                key,
                sentence_start: !titled && (body >= start || ends_sentence(&text[line..start])),
                place,
            });
        }
    }
    let counting: HashSet<&str> = words
        .iter()
        .filter(|w| !w.sentence_start)
        .map(|w| w.key.as_str())
        .collect();
    let words: Vec<&Candidate> = words
        .iter()
        .filter(|w| !w.sentence_start || counting.contains(w.key.as_str()))
        .collect();

    let mut groups: Vec<(usize, usize, bool)> = Vec::new();
    let mut i = 0;
    while i < words.len() {
        let first = i;
        while i + 1 < words.len()
            && i + 1 - first < MAX_NAME_WORDS
            && &text[words[i].end..words[i + 1].start] == " "
        {
            i += 1;
        }
        groups.push((first, i, words[first].place));
        i += 1;
    }
    let named: Vec<(Range<usize>, String, bool)> = groups
        .into_iter()
        .map(|(first, last, place)| {
            let bytes = words[first].start..words[last].end;
            let written = &text[bytes.clone()];
            let name = if first == last {
                without_genitive(written, &counting)
            } else {
                written.to_owned()
            };
            (bytes, name, place)
        })
        .collect();
    let places: HashSet<String> = named
        .iter()
        .filter(|(_, _, place)| *place)
        .map(|(_, name, _)| word_key(name))
        .collect();
    named
        .into_iter()
        .filter(|(_, name, _)| name.chars().count() <= MAX_NAME_CHARS)
        .map(|(bytes, name, _)| {
            let place = places.contains(&word_key(&name));
            UnknownName { bytes, name, place }
        })
        .collect()
}

/// A word that may be a new name, before the start of a sentence is looked at.
struct Candidate {
    start: usize,
    end: usize,
    key: String,
    sentence_start: bool,
    place: bool,
}

/// `word` without a final `s`, if the text has that form as a new name too: "Hannes" is
/// "Hanne", where "Hanne" counts.
fn without_genitive(word: &str, counting: &HashSet<&str>) -> String {
    match word.strip_suffix('s') {
        Some(stem) if counting.contains(word_key(stem).as_str()) => stem.to_owned(),
        _ => word.to_owned(),
    }
}

/// The key of `word` in `out`: [`word_key`], without allocating for plain ASCII.
fn key_into(word: &str, out: &mut String) {
    out.clear();
    if word.is_ascii() {
        out.extend(word.chars().map(|c| c.to_ascii_lowercase()));
    } else {
        out.push_str(&word_key(word));
    }
}

fn starts_lower(word: &str) -> bool {
    word.chars().next().is_some_and(char::is_lowercase)
}

fn starts_upper(word: &str) -> bool {
    word.chars().next().is_some_and(char::is_uppercase)
}

/// Whether `key` is a word that goes with a noun.
fn is_companion(key: &str) -> bool {
    ARTICLES.contains(&key)
        || OTHERS.contains(&key)
        || STEMS.iter().any(|stem| {
            key.strip_prefix(stem)
                .is_some_and(|ending| STEM_ENDINGS.contains(&ending))
        })
}

/// Whether the word at `at` of `span` stands behind a companion, with at most
/// [`MAX_BETWEEN`] words in lower case and nothing but blanks and commas between.
/// `recent` are the words before it, the last one nearest.
fn behind_companion(span: &str, recent: &[(usize, &str)], at: usize) -> bool {
    let mut gap_end = at;
    let mut key = String::new();
    for (between, &(start, word)) in recent.iter().rev().enumerate() {
        let gap = &span[start + word.len()..gap_end];
        if !gap.chars().all(|c| c.is_whitespace() || c == ',') {
            return false;
        }
        key_into(word, &mut key);
        if is_companion(&key) {
            return true;
        }
        if !starts_lower(word) || between == MAX_BETWEEN {
            return false;
        }
        gap_end = start;
    }
    false
}

/// Whether `word` has the shape of a name: upper case first, a letter in lower case, no
/// digit, at least two letters.
fn looks_like_name(word: &str) -> bool {
    word.len() <= 4 * MAX_LETTERS
        && starts_upper(word)
        && word.chars().any(char::is_lowercase)
        && !word.chars().any(char::is_numeric)
        && word.chars().filter(|c| c.is_alphabetic()).count() >= 2
}

/// Whether `start..end` overlaps one of `taken`, which are sorted by their start and do
/// not overlap.
fn overlaps(taken: &[Range<usize>], start: usize, end: usize) -> bool {
    let at = taken.partition_point(|range| range.end <= start);
    taken.get(at).is_some_and(|range| range.start < end)
}

/// Whether a hyphen joins the word that ends `before` to the word behind it.
fn hyphen_before(before: &str) -> bool {
    let hyphen = |c| matches!(c, '-' | '\u{2010}' | '\u{2011}');
    let before = before.trim_end_matches(['*', '_', '\u{ad}']);
    let mut chars = before.chars().rev();
    chars.next().is_some_and(hyphen) && !chars.next().is_some_and(hyphen)
}

/// Blanks, quotes and marks of emphasis, which may stand between the end of a sentence
/// and the next word.
fn is_mark(c: char) -> bool {
    c.is_whitespace() || QUOTES.contains(&c) || matches!(c, '*' | '_') || c == char::from(MASK)
}

/// Where `line` has more than marks, also those of a list, a quote or a heading: a word
/// there or before starts a sentence.
fn line_body(line: &str) -> usize {
    line.find(|c: char| !is_mark(c) && !matches!(c, '>' | '#' | '-' | '+'))
        .unwrap_or(line.len())
}

/// Whether a word behind `before`, the text of its line up to it, stands behind `.`, `!`,
/// `?`, `:` or `…`, with nothing but marks between. A word at the start of the line is
/// taken care of with [`line_body`], so the sign is looked for in the line only.
fn ends_sentence(before: &str) -> bool {
    before
        .trim_end_matches(is_mark)
        .ends_with(['.', '!', '?', ':', '…'])
}

#[cfg(test)]
mod tests {
    use writer_model::MentionRules;

    use super::{Vocabulary, is_companion, unknown_names};

    fn found(series: &[&str], text: &str) -> Vec<(String, bool)> {
        found_with(series, text, &MentionRules::default())
    }

    fn found_with(series: &[&str], text: &str, rules: &MentionRules) -> Vec<(String, bool)> {
        let mut vocabulary = Vocabulary::new();
        for chapter in series {
            vocabulary.add(chapter);
        }
        unknown_names(text, &[], &vocabulary, rules)
            .into_iter()
            .map(|name| (name.name, name.place))
            .collect()
    }

    fn names(list: &[&str]) -> Vec<(String, bool)> {
        list.iter().map(|n| ((*n).to_owned(), false)).collect()
    }

    #[test]
    fn a_new_name_in_a_sentence_counts() {
        assert_eq!(
            found(&[], "Gestern traf Merle Quastenfels am Markt."),
            names(&["Merle Quastenfels"])
        );
    }

    #[test]
    fn a_noun_with_an_article_in_the_series_is_ordinary() {
        let series = ["Der Markt war leer, und die alte, graue Flutmarke stand hoch."];
        assert_eq!(
            found(&series, "Sie kam vom Hafen zu Markt und Flutmarke."),
            names(&[])
        );
        // Behind a companion in the text itself as well.
        assert_eq!(
            found(&[], "Sie sah den Tisch. Am Ende stand Tisch."),
            names(&[])
        );
        assert_eq!(
            found(&[], "Er rief seinem Bruder Tisch zu."),
            names(&["Tisch"])
        );
        assert_eq!(found(&["Es war ein tisch."], "Er sah Tisch."), names(&[]));
        // Not with more than three words between or anything but blanks and commas.
        assert_eq!(
            found(&[], "Der sehr alte und graue Kasten. Dann Kasten."),
            names(&["Kasten", "Kasten"])
        );
        assert_eq!(
            found(&[], "Die (alte) Kiste. Dann Kiste."),
            names(&["Kiste", "Kiste"])
        );
    }

    #[test]
    fn companions_have_endings_numbers_and_joined_articles() {
        for key in [
            "der", "einem", "kein", "seinen", "diese", "jedem", "alle", "beiden", "zwölf", "im",
            "fürs", "eure",
        ] {
            assert!(is_companion(key), "{key}");
        }
        for key in ["in", "und", "keinesfalls", "seither", "merle"] {
            assert!(!is_companion(key), "{key}");
        }
    }

    #[test]
    fn the_start_of_a_sentence_counts_only_where_the_word_counts_elsewhere() {
        assert_eq!(found(&[], "Quastenfels lachte."), names(&[]));
        assert_eq!(found(&[], "Er lachte. „Quastenfels!“"), names(&[]));
        assert_eq!(found(&[], "- Quastenfels\n"), names(&[]));
        assert_eq!(
            found(&[], "Quastenfels lachte. Dann kam Quastenfels."),
            names(&["Quastenfels", "Quastenfels"])
        );
        // Behind the abbreviation of a title the sentence goes on.
        assert_eq!(
            found(&[], "Da kam Dr. Quastenfels."),
            names(&["Quastenfels"])
        );
    }

    #[test]
    fn titles_exceptions_and_odd_words_do_not_count() {
        let rules = MentionRules {
            titles: vec!["archivrat".to_owned()],
            exceptions: vec!["stempel".to_owned()],
        };
        assert_eq!(
            found_with(
                &[],
                "Da kam Archivrat Kunz mit Stempel, RFA, B2 und X.",
                &rules
            ),
            names(&["Kunz"])
        );
        // A name longer than the surface takes is left out.
        let long = format!("Q{}", "u".repeat(super::MAX_NAME_CHARS));
        assert_eq!(
            found_with(&[], &format!("Da kam {long} mit Kunz."), &rules),
            names(&["Kunz"])
        );
        // An exception counts in the genitive as well.
        assert_eq!(
            found_with(&[], "Er sah Stempels Griff.", &rules),
            names(&["Griff"])
        );
    }

    #[test]
    fn words_with_hyphens_links_and_the_workshop_do_not_count() {
        assert_eq!(
            found(
                &[],
                "Er ging nach Ost-Quastenfels und [[Tannfurt]] mit Kunz-Rode."
            ),
            names(&[])
        );
        assert_eq!(
            found(
                &[],
                "Er sah Kunz.\n\n## Werkstatt\n\nDort war Quastenfels.\n"
            ),
            names(&["Kunz"])
        );
        assert_eq!(
            found(&[], "---\ntitel: Quastenfels\n---\n\nEr sah Kunz.\n"),
            names(&["Kunz"])
        );
        // A dash is no hyphen.
        assert_eq!(found(&[], "Er sah -- Kunz."), names(&["Kunz"]));
    }

    #[test]
    fn neighbours_are_one_name_of_at_most_four_words() {
        assert_eq!(
            found(&[], "Da kamen Anna Berta Clara Doris Emma."),
            names(&["Anna Berta Clara Doris", "Emma"])
        );
        assert_eq!(
            found(&[], "Da kamen Anna  Berta."),
            names(&["Anna", "Berta"])
        );
        assert_eq!(
            found(&[], "Da kamen Anna, Berta."),
            names(&["Anna", "Berta"])
        );
    }

    #[test]
    fn a_genitive_loses_its_s_where_the_text_has_the_name_without() {
        assert_eq!(
            found(
                &["Das ist ein hut."],
                "Er sah Hanne und Hannes Hut, dazu Quastenfels Hut."
            ),
            names(&["Hanne", "Hanne", "Quastenfels"])
        );
    }

    #[test]
    fn a_name_behind_in_nach_aus_is_a_place() {
        assert_eq!(
            found(
                &[],
                "Er kam aus Quastenfels. Dort traf er Kunz. Wieder in Quastenfels."
            ),
            vec![
                ("Quastenfels".to_owned(), true),
                ("Kunz".to_owned(), false),
                ("Quastenfels".to_owned(), true),
            ]
        );
        assert_eq!(found(&[], "Da war Quastenfels."), names(&["Quastenfels"]));
    }

    #[test]
    fn the_vocabulary_keeps_ordinary_words() {
        let mut vocabulary = Vocabulary::new();
        vocabulary.add("Der Hafen lag still, die See auch. Kunz kam.");
        // "Der" at the start of the block is no ordinary word, only the words behind it.
        for key in ["hafen", "lag", "die", "see"] {
            assert!(vocabulary.is_ordinary(key), "{key}");
        }
        assert!(!vocabulary.is_ordinary("kunz") && !vocabulary.is_ordinary("der"));
        assert_eq!(vocabulary.len(), 7);
        let mut more = Vocabulary::new();
        more.add("Es war kalt.");
        let mut all = Vocabulary::new();
        all.merge(vocabulary);
        all.merge(more);
        assert_eq!(all.len(), 9);
        assert!(all.is_ordinary("kalt") && all.is_ordinary("hafen"));
    }
}
