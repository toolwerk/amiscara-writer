//! Spellings close to the names of the almanac.
//!
//! The check knows only the names and aliases of the entries. It reports a word of the
//! prose that is one letter away from such a name and rarer than it, and a wiki-link that
//! leads to no entry but is close to a name, an alias or an id. A name the almanac does
//! not know at all is not found.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::rc::Rc;

use writer_model::text::line_starts;
use writer_model::{
    BOOKS, Entry, EntryKind, LinkSource, MANUSCRIPT, Resolution, SeriesFolder, one_line, shown,
    word_key, words, words_at,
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

/// Endings of an adjective, which change with its case: "Goldener Hirsch" is "Goldenen
/// Hirsch" as well.
const CASE_ENDINGS: [&str; 5] = ["e", "en", "er", "es", "em"];

/// Words behind which an adjective stands as a name: "Fafnir der Unversicherte".
const ARTICLES: [&str; 6] = ["der", "die", "das", "den", "dem", "des"];

/// Words of names others are compared with at most, and spellings close to one that a run
/// keeps; far more than a series needs, but a made-up one cannot fill the memory.
const MAX_NAMES: usize = 20_000;
const MAX_SPELLINGS: usize = 100_000;

/// Words of names that are never a misspelling, and names a link is compared with, that a
/// run keeps.
const MAX_KNOWN: usize = 200_000;

/// Other cases of words of names a run keeps, about as many as [`MAX_NAMES`] words have.
const MAX_CASES: usize = 5 * MAX_NAMES;

/// Names one spelling is compared with at most for each trace, the most frequent first;
/// only a made-up almanac has more names that differ in the same letter.
const MAX_NEAR: usize = 50;

/// Steps of comparing words or links in one run, about one for each letter; far more
/// than a series needs.
const MAX_STEPS: usize = 500_000_000;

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
    /// Other cases of the words of `all` ([`cases`]), each with where those words stand in
    /// `compared`: "Goldenen" may be "Goldener Hirsch" and "Goldene Aue".
    cases: HashMap<String, Vec<usize>>,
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
            cases: HashMap::new(),
            compared: Vec::new(),
            positions: HashMap::new(),
            near: HashMap::new(),
        };
        for entry in entries {
            for (word, adjective) in names_of(entry).flat_map(|name| parts(name, entry.kind)) {
                // Longer words of the text are passed over too.
                if word.len() > 4 * MAX_LETTERS {
                    continue;
                }
                let key = word_key(word);
                let letters: Vec<char> = key.chars().collect();
                // "der" and "vom" in "Orden vom heiligen Stuhl" are no names.
                if word.starts_with(char::is_uppercase)
                    && (MIN_LETTERS..=MAX_LETTERS).contains(&letters.len())
                    && names.compared.len() < MAX_NAMES
                    && !names.positions.contains_key(&key)
                {
                    let at = names.compared.len();
                    for trace in traces(&letters) {
                        names.near.entry(trace).or_default().push(at);
                    }
                    names.compared.push((letters, entry));
                    names.positions.insert(key.clone(), at);
                }
                // For every entry with the word, and for shorter words too: "Goldener" may
                // be the first name of a figure and an adjective in a later place.
                // An adjective may be written in lower case: "Gasthaus zur alten Post".
                if (adjective || word.starts_with(char::is_uppercase))
                    && names.cases.len() < MAX_CASES
                {
                    let at = names.positions.get(&key).copied();
                    for case in cases(&key, entry.kind, adjective) {
                        let of = names.cases.entry(case).or_default();
                        of.extend(at.filter(|at| !of.contains(at)));
                    }
                }
                if names.all.len() < MAX_KNOWN {
                    names.all.insert(key);
                }
            }
        }
        names
    }

    /// Whether `key` is a word of a name, as it stands or in another case: where the words
    /// it counts for stand in `compared`, none if they are too short; `None` if it is not.
    fn name(&self, key: &str) -> Option<Vec<usize>> {
        let position = |name: &str| self.positions.get(name).copied();
        if self.all.contains(key) {
            return Some(position(key).into_iter().collect());
        }
        // "Goldenen" is "Goldene" with an ending and "Goldener" in another case.
        let base = ENDINGS
            .iter()
            .filter_map(|ending| key.strip_suffix(ending))
            .find(|base| self.all.contains(*base));
        let case = self.cases.get(key);
        if base.is_none() && case.is_none() {
            return None;
        }
        let mut of = case.cloned().unwrap_or_default();
        of.extend(base.and_then(position).filter(|at| !of.contains(at)));
        Some(of)
    }

    /// Whether `letters` may be close to a word of `compared`.
    fn may_be_near(&self, letters: &[char]) -> bool {
        traces(letters).any(|trace| self.near.contains_key(&trace))
    }

    /// The entry of a word of `compared` one letter away from `letters` that occurs more
    /// than `count` times; of several the first of the almanac, so that the finding stays
    /// the same when another name becomes more frequent. `near` has the most frequent
    /// first. Counts what it costs in `steps`.
    fn nearest(
        &self,
        letters: &[char],
        count: usize,
        counts: &[usize],
        steps: &mut usize,
    ) -> Option<&'a Entry> {
        traces(letters)
            .filter_map(|trace| self.near.get(&trace))
            .flat_map(|near| {
                near.iter()
                    .copied()
                    .take(MAX_NEAR)
                    .take_while(|&at| counts[at] > count)
            })
            .filter(|&at| {
                *steps += letters.len();
                let (name, _) = &self.compared[at];
                name[0] == letters[0] && one_apart(name, letters)
            })
            .min()
            .map(|at| self.compared[at].1)
    }
}

/// The words of `name`, the name of an entry of `kind`, each with whether it is an
/// adjective: behind an article, or before a word that begins in upper case. In the name
/// of a figure such a word is a first name ("Peter Hagen").
fn parts(name: &str, kind: EntryKind) -> impl Iterator<Item = (&str, bool)> {
    let mut behind_article = false;
    let mut rest = words(name).peekable();
    std::iter::from_fn(move || {
        let word = rest.next()?;
        let before_name = kind != EntryKind::Figure
            && rest
                .peek()
                .is_some_and(|next| next.starts_with(char::is_uppercase));
        let adjective = behind_article || before_name;
        behind_article = ARTICLES.contains(&word_key(word).as_str());
        Some((word, adjective))
    })
}

/// The other cases of `key`, a word in the name of an entry of `kind`, beyond the
/// [`ENDINGS`] any name may have; some of those are among them again.
fn cases(key: &str, kind: EntryKind, adjective: bool) -> Vec<String> {
    let mut cases = Vec::new();
    if adjective {
        for stem in CASE_ENDINGS.iter().filter_map(|e| key.strip_suffix(e)) {
            cases.extend(CASE_ENDINGS.iter().map(|ending| format!("{stem}{ending}")));
        }
    }
    if kind != EntryKind::Figure {
        // "Formulare", "im Reiche"; the name of a person has no such form.
        cases.push(format!("{key}e"));
    }
    cases
}

/// A number for `letters` and for each word that is left of them without one letter behind
/// the first: two words with the same first letter that are one letter away from each other
/// share one. Different words may share one too.
fn traces(letters: &[char]) -> impl Iterator<Item = u64> {
    const BASE: u64 = 0x9e37_79b9_7f4a_7c15;
    let add = |sum: u64, letter: char| {
        sum.wrapping_mul(BASE)
            .wrapping_add(u64::from(u32::from(letter)) + 1)
    };
    // The numbers of the letters from each place on, with the power that stands before
    // them, so that leaving one out costs one step.
    let mut behind = vec![(0u64, 1u64); letters.len() + 1];
    for at in (0..letters.len()).rev() {
        let (sum, power) = behind[at + 1];
        let value = u64::from(u32::from(letters[at])) + 1;
        behind[at] = (
            value.wrapping_mul(power).wrapping_add(sum),
            power.wrapping_mul(BASE),
        );
    }
    let whole = behind[0].0;
    let mut before = letters.first().map_or(0, |&first| add(0, first));
    let mut left_out = Vec::with_capacity(letters.len());
    left_out.push(whole);
    for at in 1..letters.len() {
        // Of two equal letters in a row it does not matter which is left out.
        if at == 1 || letters[at] != letters[at - 1] {
            let (sum, power) = behind[at + 1];
            left_out.push(before.wrapping_mul(power).wrapping_add(sum));
        }
        before = add(before, letters[at]);
    }
    left_out.into_iter()
}

/// Whether one letter is missing, too many or different between `a` and `b`, or two
/// neighbours are swapped: [`distance`] is 1. Every word of the series may be compared, so
/// this goes through both only once and without a table.
fn one_apart(a: &[char], b: &[char]) -> bool {
    let same = a.iter().zip(b).take_while(|(a, b)| a == b).count();
    let (a, b) = (&a[same..], &b[same..]);
    let same = a
        .iter()
        .rev()
        .zip(b.iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    match (&a[..a.len() - same], &b[..b.len() - same]) {
        ([_], [] | [_]) | ([], [_]) => true,
        ([a1, a2], [b1, b2]) => a1 == b2 && a2 == b1,
        _ => false,
    }
}

/// A word of a chapter that may be a misspelled name, where it stands first.
struct Spelling {
    path: Rc<Path>,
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
        let path: Rc<Path> = Rc::from(path);
        let mut seen = HashSet::new();
        for (at, word) in paragraphs
            .iter()
            .flat_map(|&(from, to)| words_at(&prose[from..to]).map(move |(at, w)| (from + at, w)))
        {
            // No word has more letters than bytes, nor fewer than a quarter of them.
            if word.len() < MIN_LETTERS - 1 || word.len() > 4 * MAX_LETTERS {
                continue;
            }
            let key = word_key(word);
            if let Some(positions) = names.name(&key) {
                // "große" says nothing about how often "Große Halle" occurs.
                if word.starts_with(char::is_uppercase) {
                    for at in positions {
                        counts[at] += 1;
                    }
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
                if letters.len() > MAX_LETTERS + 1
                    || others.len() >= MAX_SPELLINGS
                    || !names.may_be_near(&letters)
                {
                    continue;
                }
                others.insert(key.clone(), 1);
            }
            if wanted
                && word.starts_with(char::is_uppercase)
                && spellings.len() < MAX_SPELLINGS
                && seen.insert(key.clone())
            {
                spellings.push(Spelling {
                    path: Rc::clone(&path),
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
    let mut steps = 0;
    let mut entries: HashMap<&str, Option<&Entry>> = HashMap::new();
    spellings
        .iter()
        .filter_map(|spelling| {
            let entry = (*entries.entry(&spelling.key).or_insert_with(|| {
                if steps >= MAX_STEPS {
                    return None;
                }
                let letters: Vec<char> = spelling.key.chars().collect();
                names.nearest(&letters, others[&spelling.key], &counts, &mut steps)
            }))?;
            Some(Finding {
                kind: FindingKind::NameVariant,
                path: spelling.path.to_path_buf(),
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
    let mut steps = 0;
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
            let entry = if chapters.contains(key) || steps >= MAX_STEPS {
                None
            } else {
                nearest_name(known, key, &mut steps)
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
        .take(MAX_KNOWN)
        .collect()
}

/// The entry whose name is nearest to `key`, of equally near ones the first; `None` if
/// none is near enough. Counts what it costs in `steps`.
fn nearest_name<'a>(known: &[Named<'a>], key: &str, steps: &mut usize) -> Option<&'a Entry> {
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
    let mut rows = Rows::default();
    *steps += known.len();
    for name in known {
        // One changed letter changes at most two marks.
        if (name.marks ^ marks).count_ones() as usize > 2 * most {
            continue;
        }
        *steps += letters.len() * (2 * most + 1);
        if let Some(distance) = distance(&name.letters, &letters, most, &mut rows) {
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

/// The last three rows of the table of [`distance`], kept from one call to the next.
#[derive(Default)]
struct Rows {
    before_last: Vec<usize>,
    last: Vec<usize>,
    row: Vec<usize>,
}

/// How many letters are missing, too many, different or swapped with their neighbour
/// between `a` and `b`; `None` if more than `most`.
fn distance(a: &[char], b: &[char], most: usize, rows: &mut Rows) -> Option<usize> {
    if a.len().abs_diff(b.len()) > most {
        return None;
    }
    // Stands for every cell further than `most` from the diagonal.
    let far = most + 1;
    let Rows {
        before_last,
        last,
        row,
    } = rows;
    for cells in [&mut *before_last, &mut *last, &mut *row] {
        cells.clear();
        cells.resize(b.len() + 1, far);
    }
    for (j, cell) in last.iter_mut().enumerate().take(most + 1) {
        *cell = j;
    }
    for i in 1..=a.len() {
        row.fill(far);
        if i <= most {
            row[0] = i;
        }
        for j in i.saturating_sub(most).max(1)..=(i + most).min(b.len()) {
            let mut cost = (last[j] + 1)
                .min(row[j - 1] + 1)
                .min(last[j - 1] + usize::from(a[i - 1] != b[j - 1]));
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                cost = cost.min(before_last[j - 2] + 1);
            }
            row[j] = cost.min(far);
        }
        std::mem::swap(before_last, last);
        std::mem::swap(last, row);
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
            let (a, b) = (letters(a), letters(b));
            let mut rows = Rows::default();
            assert_eq!(distance(&a, &b, 2, &mut rows), Some(wanted), "{a:?} {b:?}");
            assert_eq!(distance(&b, &a, 2, &mut rows), Some(wanted), "{b:?} {a:?}");
            assert_eq!(one_apart(&a, &b), wanted == 1, "{a:?} {b:?}");
            assert_eq!(one_apart(&b, &a), wanted == 1, "{b:?} {a:?}");
        }
        let far = |a, b, most| distance(&letters(a), &letters(b), most, &mut Rows::default());
        assert_eq!(far("merle", "jost", 2), None);
        assert_eq!(far("merle", "meer", 1), None);
    }

    /// Every word of up to `length` letters `a` to `c`.
    fn all_words(length: usize) -> Vec<Vec<char>> {
        let mut words = vec![Vec::new()];
        let mut from = 0;
        for _ in 0..length {
            let to = words.len();
            for at in from..to {
                for letter in ['a', 'b', 'c'] {
                    let mut word = words[at].clone();
                    word.push(letter);
                    words.push(word);
                }
            }
            from = to;
        }
        words
    }

    /// The distance by the whole table.
    fn by_table(a: &[char], b: &[char]) -> usize {
        let mut table = vec![vec![0; b.len() + 1]; a.len() + 1];
        for i in 0..=a.len() {
            for j in 0..=b.len() {
                table[i][j] = if i == 0 || j == 0 {
                    i + j
                } else {
                    let mut cost = (table[i - 1][j] + 1)
                        .min(table[i][j - 1] + 1)
                        .min(table[i - 1][j - 1] + usize::from(a[i - 1] != b[j - 1]));
                    if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                        cost = cost.min(table[i - 2][j - 2] + 1);
                    }
                    cost
                };
            }
        }
        table[a.len()][b.len()]
    }

    #[test]
    fn the_short_ways_agree_with_the_whole_table() {
        let words = all_words(5);
        let left_out: Vec<HashSet<u64>> = words.iter().map(|w| traces(w).collect()).collect();
        let mut rows = Rows::default();
        for (a, a_traces) in words.iter().zip(&left_out) {
            for (b, b_traces) in words.iter().zip(&left_out) {
                let wanted = by_table(a, b);
                assert_eq!(one_apart(a, b), wanted == 1, "{a:?} {b:?}");
                for most in [1, 2] {
                    assert_eq!(
                        distance(a, b, most, &mut rows),
                        Some(wanted).filter(|&d| d <= most),
                        "{a:?} {b:?}"
                    );
                }
                if wanted == 1 && !a.is_empty() && a.first() == b.first() {
                    assert!(!a_traces.is_disjoint(b_traces), "{a:?} {b:?}");
                }
            }
        }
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
