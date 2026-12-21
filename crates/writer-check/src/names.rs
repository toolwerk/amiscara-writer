//! Spellings close to the names of the almanac.
//!
//! The check knows only the names and aliases of the entries. It reports a word of the
//! prose that is one letter away from such a name and rarer than it, and a wiki-link that
//! leads to no entry but is close to a name, an alias or an id. A name the almanac does
//! not know at all is not found.

use std::cmp::Reverse;
use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};

use writer_model::text::line_starts;
use writer_model::{
    BOOKS, Entry, LinkSource, MANUSCRIPT, Resolution, SeriesFolder, one_line, shown, word_key,
    word_len, words,
};

use crate::consistency::MAX_FINDINGS;
use crate::finding::{Finding, FindingKind};
use crate::prose::{MASK, chapter_prose, chapters_findings, mask_bare_links};
use crate::review::ReviewScope;

/// Letters a word of a name needs, so that other words are compared with it: short words
/// are too often one letter away from each other.
const MIN_LETTERS: usize = 5;

/// Letters above which a word or a link is no longer compared.
const MAX_LETTERS: usize = 60;

/// Letters a link needs to be compared with the names.
const MIN_LINK_LETTERS: usize = 3;

/// Letters from which a link may be two letters away from a name instead of one.
const LONG_LINK_LETTERS: usize = 8;

/// Endings with which a name still counts as itself ("Bernadettes").
const ENDINGS: [&str; 5] = ["s", "es", "n", "en", "ns"];

/// Names one spelling is compared with at most, the most frequent first; only a made-up
/// almanac has more names that differ in the same letter.
const MAX_NEAR: usize = 50;

/// Comparisons of a link with a name in one run; far more than a series needs.
const MAX_COMPARED: usize = 20_000_000;

/// Checks the spelling of the names in the chapters and links of `folder`.
///
/// Reads the chapter files again and writes nothing. Without entries there are no
/// findings. The findings are sorted by path, then by line; there are at most
/// [`MAX_FINDINGS`].
#[must_use]
pub fn check_names(folder: &SeriesFolder) -> Vec<Finding> {
    check_names_in(folder, &ReviewScope::Series)
}

/// Like [`check_names`], but only with findings in the files of `scope`. How often a word
/// occurs is counted in the whole series all the same, so every chapter is read.
#[must_use]
pub fn check_names_in(folder: &SeriesFolder, scope: &ReviewScope) -> Vec<Finding> {
    if folder.entries.is_empty() {
        return Vec::new();
    }
    let mut findings = word_findings(folder, scope);
    findings.extend(link_findings(folder, scope));
    findings.sort_by(|a, b| a.path.cmp(&b.path).then(a.line.cmp(&b.line)));
    findings.truncate(MAX_FINDINGS);
    findings
}

/// The names and aliases of `entry`.
fn names_of(entry: &Entry) -> impl Iterator<Item = &String> {
    std::iter::once(&entry.name).chain(&entry.aliases)
}

/// The words of the names of a series.
struct NameWords<'a> {
    /// Every word of a name or alias in the form of [`word_key`]; none of them is a
    /// misspelling.
    all: HashSet<String>,
    /// The words others are compared with, each with the first entry that has it.
    compared: Vec<(Vec<char>, &'a Entry)>,
    /// Where each stands in `compared`.
    positions: HashMap<String, usize>,
    /// The words of `compared` by the [`traces`] they leave.
    near: HashMap<u64, Vec<usize>>,
}

impl<'a> NameWords<'a> {
    fn new(entries: &'a [Entry]) -> Self {
        let mut names = Self {
            all: HashSet::new(),
            compared: Vec::new(),
            positions: HashMap::new(),
            near: HashMap::new(),
        };
        for entry in entries {
            for word in names_of(entry).flat_map(|name| words(name)) {
                let key = word_key(word);
                let letters: Vec<char> = key.chars().collect();
                // "der" and "vom" in "Orden vom heiligen Stuhl" are no names.
                if word.starts_with(char::is_uppercase)
                    && (MIN_LETTERS..=MAX_LETTERS).contains(&letters.len())
                    && !names.positions.contains_key(&key)
                {
                    let at = names.compared.len();
                    for trace in traces(&letters) {
                        names.near.entry(trace).or_default().push(at);
                    }
                    names.compared.push((letters, entry));
                    names.positions.insert(key.clone(), at);
                }
                names.all.insert(key);
            }
        }
        names
    }

    /// The word of `all` that `key` is, as it stands or without an ending.
    fn name<'k>(&self, key: &'k str) -> Option<&'k str> {
        if self.all.contains(key) {
            return Some(key);
        }
        ENDINGS
            .iter()
            .filter_map(|ending| key.strip_suffix(ending))
            .find(|base| self.all.contains(*base))
    }

    /// Whether `letters` may be close to a word of `compared`.
    fn may_be_near(&self, letters: &[char]) -> bool {
        traces(letters).any(|trace| self.near.contains_key(&trace))
    }

    /// The most frequent word of `compared` one letter away from `letters` that occurs
    /// more than `count` times, with its entry; `near` has the most frequent first.
    fn nearest(&self, letters: &[char], count: usize, counts: &[usize]) -> Option<&'a Entry> {
        let mut best: Option<usize> = None;
        for trace in traces(letters) {
            let found = self
                .near
                .get(&trace)
                .into_iter()
                .flatten()
                .take(MAX_NEAR)
                .copied()
                .take_while(|&at| counts[at] > count)
                .find(|&at| {
                    let (name, _) = &self.compared[at];
                    name[0] == letters[0] && distance(name, letters, 1) == Some(1)
                });
            if let Some(at) = found
                && best.is_none_or(|b| (Reverse(counts[at]), at) < (Reverse(counts[b]), b))
            {
                best = Some(at);
            }
        }
        best.map(|at| self.compared[at].1)
    }
}

/// `letters` and what is left of them without one letter behind the first, as hashes: two
/// words with the same first letter that are one letter away from each other share one.
fn traces(letters: &[char]) -> impl Iterator<Item = u64> {
    std::iter::once(letters.len())
        .chain(1..letters.len())
        .map(|left_out| {
            let mut hasher = DefaultHasher::new();
            for (at, letter) in letters.iter().enumerate() {
                if at != left_out {
                    letter.hash(&mut hasher);
                }
            }
            hasher.finish()
        })
}

/// A word of a chapter that may be a misspelled name, where it stands first.
struct Spelling {
    path: PathBuf,
    line: usize,
    word: String,
    key: String,
}

/// Words of the prose one letter away from a name.
fn word_findings(folder: &SeriesFolder, scope: &ReviewScope) -> Vec<Finding> {
    let mut names = NameWords::new(&folder.entries);
    if names.compared.is_empty() {
        return Vec::new();
    }
    // How often each word of `compared` and each word that may be close to one occurs.
    let mut counts = vec![0; names.compared.len()];
    let mut others: HashMap<String, usize> = HashMap::new();
    let mut spellings: Vec<Spelling> = Vec::new();
    // Returns no findings, so that every chapter is read.
    chapters_findings(folder, &ReviewScope::Series, |markdown, path, _| {
        let (prose, paragraphs) = chapter_prose(markdown);
        // A link without a label is checked as a link.
        let outside = mask_bare_links(markdown, prose.clone(), &paragraphs);
        let starts = line_starts(markdown);
        let wanted = scope.contains(path);
        let mut seen = HashSet::new();
        for (at, word) in paragraphs
            .iter()
            .flat_map(|&(from, to)| words_at(&prose, from, to))
        {
            // No word has more letters than bytes, nor fewer than a quarter of them.
            if word.len() < MIN_LETTERS - 1 || word.len() > 4 * MAX_LETTERS {
                continue;
            }
            let key = word_key(word);
            if let Some(name) = names.name(&key) {
                if let Some(&at) = names.positions.get(name) {
                    counts[at] += 1;
                }
                continue;
            }
            if outside.as_bytes()[at] == MASK {
                continue;
            }
            if let Some(count) = others.get_mut(&key) {
                *count += 1;
            } else {
                let letters: Vec<char> = key.chars().take(MAX_LETTERS + 2).collect();
                if letters.len() > MAX_LETTERS + 1 || !names.may_be_near(&letters) {
                    continue;
                }
                others.insert(key.clone(), 1);
            }
            if wanted && word.starts_with(char::is_uppercase) && seen.insert(key.clone()) {
                spellings.push(Spelling {
                    path: path.to_owned(),
                    line: starts.partition_point(|&start| start <= at),
                    word: word.to_owned(),
                    key,
                });
            }
        }
        Vec::new()
    });
    for near in names.near.values_mut() {
        near.sort_by_key(|&at| (Reverse(counts[at]), at));
    }
    let mut entries: HashMap<&str, Option<&Entry>> = HashMap::new();
    spellings
        .iter()
        .filter_map(|spelling| {
            let entry = (*entries.entry(&spelling.key).or_insert_with(|| {
                let letters: Vec<char> = spelling.key.chars().collect();
                names.nearest(&letters, others[&spelling.key], &counts)
            }))?;
            Some(Finding {
                kind: FindingKind::NameVariant,
                path: spelling.path.clone(),
                line: Some(spelling.line),
                message: format!(
                    "„{}“ ist fast ein Name aus dem Almanach: {}.",
                    shown(&spelling.word),
                    named(entry)
                ),
                suggestion: None,
            })
        })
        .take(MAX_FINDINGS)
        .collect()
}

/// The words of `text` between the bytes `from` and `to`, each with its byte offset.
fn words_at(text: &str, from: usize, to: usize) -> impl Iterator<Item = (usize, &str)> {
    let mut at = from;
    std::iter::from_fn(move || {
        while at < to {
            let rest = &text[at..to];
            let len = word_len(rest);
            if len > 0 {
                let found = (at, &rest[..len]);
                at += len;
                return Some(found);
            }
            at += rest.chars().next()?.len_utf8();
        }
        None
    })
}

/// An entry for a message: its name and where it is.
fn named(entry: &Entry) -> String {
    format!(
        "{} ({}/{})",
        shown(&entry.name),
        entry.kind.folder(),
        one_line(&entry.id)
    )
}

/// A name, alias or id a link is compared with.
struct Named<'a> {
    letters: Vec<char>,
    marks: u64,
    entry: &'a Entry,
}

/// Links without an entry that are close to a name, an alias or an id.
fn link_findings(folder: &SeriesFolder, scope: &ReviewScope) -> Vec<Finding> {
    let paths: HashMap<_, _> = folder
        .entries
        .iter()
        .map(|entry| ((entry.kind, entry.id.as_str()), entry.path()))
        .collect();
    // A link to a chapter leads somewhere, though to no entry.
    let chapters: HashSet<String> = folder
        .books
        .iter()
        .flat_map(|book| &book.chapters)
        .filter_map(|chapter| Path::new(&chapter.file).file_stem()?.to_str())
        .map(word_key)
        .collect();
    let mut known: Option<Vec<Named<'_>>> = None;
    let mut found: HashMap<String, Option<&Entry>> = HashMap::new();
    let mut compared = 0;
    let mut findings = Vec::new();
    for link in &folder.links {
        if findings.len() >= MAX_FINDINGS {
            break;
        }
        if link.resolved != Resolution::Missing || link.target.contains('/') {
            continue;
        }
        let path = match &link.from {
            LinkSource::Chapter { book, file } => {
                Path::new(BOOKS).join(book).join(MANUSCRIPT).join(file)
            }
            LinkSource::Entry { kind, id } => match paths.get(&(*kind, id.as_str())) {
                Some(path) => path.clone(),
                None => continue,
            },
        };
        if !scope.contains(&path) {
            continue;
        }
        let key = word_key(&link.target);
        let key = key.strip_suffix(".md").unwrap_or(&key);
        let entry = if let Some(entry) = found.get(key) {
            *entry
        } else {
            let known = known.get_or_insert_with(|| known_names(&folder.entries));
            let entry = if chapters.contains(key) || compared >= MAX_COMPARED {
                None
            } else {
                compared += known.len();
                nearest_name(known, key)
            };
            found.insert(key.to_owned(), entry);
            entry
        };
        let Some(entry) = entry else {
            continue;
        };
        findings.push(Finding {
            kind: FindingKind::LinkVariant,
            path,
            line: Some(link.line),
            message: format!(
                "Der Verweis „{}“ führt zu keinem Eintrag. Ähnlich heißt {}.",
                shown(&link.target),
                named(entry)
            ),
            suggestion: None,
        });
    }
    findings
}

/// What a link may name, in the order of the entries.
fn known_names(entries: &[Entry]) -> Vec<Named<'_>> {
    entries
        .iter()
        .flat_map(|entry| names_of(entry).chain([&entry.id]).map(move |n| (n, entry)))
        .map(|(name, entry)| {
            let letters: Vec<char> = word_key(name).chars().take(MAX_LETTERS + 3).collect();
            Named {
                marks: marks(&letters),
                letters,
                entry,
            }
        })
        .filter(|name| name.letters.len() <= MAX_LETTERS + 2)
        .collect()
}

/// The entry whose name is nearest to `key`, of equally near ones the first; `None` if
/// none is near enough.
fn nearest_name<'a>(known: &[Named<'a>], key: &str) -> Option<&'a Entry> {
    let letters: Vec<char> = key.chars().take(MAX_LETTERS + 1).collect();
    if !(MIN_LINK_LETTERS..=MAX_LETTERS).contains(&letters.len()) {
        return None;
    }
    let mut most = if letters.len() < LONG_LINK_LETTERS {
        1
    } else {
        2
    };
    let marks = marks(&letters);
    let mut nearest = None;
    for name in known {
        // One changed letter changes at most two marks.
        if (name.marks ^ marks).count_ones() as usize > 2 * most {
            continue;
        }
        if let Some(distance) = distance(&name.letters, &letters, most) {
            nearest = Some(name.entry);
            if distance <= 1 {
                return nearest;
            }
            // From here on only a nearer one counts.
            most = distance - 1;
        }
    }
    nearest
}

/// A mark for each letter that occurs in `letters`, to tell quickly that two words are far
/// from each other.
fn marks(letters: &[char]) -> u64 {
    letters
        .iter()
        .fold(0, |marks, &letter| marks | 1 << (u32::from(letter) % 64))
}

/// How many letters are missing, too many, different or swapped with their neighbour
/// between `a` and `b`; `None` if more than `most`.
fn distance(a: &[char], b: &[char], most: usize) -> Option<usize> {
    if a.len().abs_diff(b.len()) > most {
        return None;
    }
    // The last three rows of the table: two before, one before and the current one.
    let mut before_last = vec![0; b.len() + 1];
    let mut last: Vec<usize> = (0..=b.len()).collect();
    let mut row = vec![0; b.len() + 1];
    for i in 1..=a.len() {
        row[0] = i;
        let mut least = i;
        for j in 1..=b.len() {
            let mut cost = (last[j] + 1)
                .min(row[j - 1] + 1)
                .min(last[j - 1] + usize::from(a[i - 1] != b[j - 1]));
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                cost = cost.min(before_last[j - 2] + 1);
            }
            row[j] = cost;
            least = least.min(cost);
        }
        // A swap looks back two rows, but costs one more than the row before the last.
        if least > most + 1 {
            return None;
        }
        std::mem::swap(&mut before_last, &mut last);
        std::mem::swap(&mut last, &mut row);
    }
    Some(last[b.len()]).filter(|&distance| distance <= most)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn letters(text: &str) -> Vec<char> {
        text.chars().collect()
    }

    #[test]
    fn counts_the_letters_between_two_words() {
        for (a, b, wanted) in [
            ("merle", "merle", 0),
            ("merle", "mere", 1),
            ("merle", "merlle", 1),
            ("merle", "marle", 1),
            ("merle", "melre", 1),
            ("merle", "emrel", 2),
            ("größe", "grösse", 2),
            ("", "ab", 2),
        ] {
            assert_eq!(
                distance(&letters(a), &letters(b), 2),
                Some(wanted),
                "{a} {b}"
            );
            assert_eq!(
                distance(&letters(b), &letters(a), 2),
                Some(wanted),
                "{b} {a}"
            );
        }
        assert_eq!(distance(&letters("merle"), &letters("jost"), 2), None);
        assert_eq!(distance(&letters("merle"), &letters("meer"), 1), None);
    }

    #[test]
    fn words_one_letter_apart_share_a_trace() {
        let name: HashSet<u64> = traces(&letters("merle")).collect();
        for word in ["mere", "merlle", "marle", "melre", "merl", "merles"] {
            assert!(traces(&letters(word)).any(|t| name.contains(&t)), "{word}");
        }
        assert!(!traces(&letters("jostin")).any(|t| name.contains(&t)));
    }
}
