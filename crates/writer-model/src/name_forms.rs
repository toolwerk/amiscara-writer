//! What counts as a name of the almanac in the prose: the words of the names and aliases
//! of its entries, as they stand or in another case. The checks of the names and of the
//! style and the index of mentions share this rule.

use std::collections::{HashMap, HashSet};

use crate::entry::{Entry, EntryKind};
use crate::style::{word_key, words};

/// Letters above which a word or a link is no longer compared.
pub const MAX_LETTERS: usize = 60;

/// Endings with which a name still counts as itself ("Bernadettes").
pub const ENDINGS: [&str; 5] = ["s", "es", "n", "en", "ns"];

/// Endings of an adjective, which change with its case: "Goldener Hirsch" is "Goldenen
/// Hirsch" as well.
const CASE_ENDINGS: [&str; 5] = ["e", "en", "er", "es", "em"];

/// Words behind which an adjective stands as a name: "Fafnir der Unversicherte".
pub const ARTICLES: [&str; 6] = ["der", "die", "das", "den", "dem", "des"];

/// Words of names, and names a link is compared with, that a run keeps.
pub const MAX_KNOWN: usize = 200_000;

/// Other cases of words of names a run keeps; far more than a series needs.
const MAX_CASES: usize = 100_000;

/// The names and aliases of `entry`.
pub fn names_of(entry: &Entry) -> impl Iterator<Item = &String> {
    std::iter::once(&entry.name).chain(&entry.aliases)
}

/// The words of the names and aliases of `entry`, each with whether it is an adjective
/// ([`parts`]); without those longer than any word that is compared.
pub fn name_parts(entry: &Entry) -> impl Iterator<Item = (&str, bool)> {
    names_of(entry)
        .flat_map(|name| parts(name, entry.kind))
        .filter(|(word, _)| word.len() <= 4 * MAX_LETTERS)
}

/// The words that count as a name.
#[derive(Debug, Default)]
pub struct NameForms {
    /// Every word of a name or alias in the form of [`word_key`].
    all: HashSet<String>,
    /// Other cases of the words of `all` ([`cases`]), each with the places given for those
    /// words: "Goldenen" may be "Goldener Hirsch" and "Goldene Aue".
    cases: HashMap<String, Vec<usize>>,
}

impl NameForms {
    /// The forms of the names and aliases of `entries`.
    #[must_use]
    pub fn new(entries: &[Entry]) -> Self {
        let mut forms = Self::default();
        for entry in entries {
            for (word, adjective) in name_parts(entry) {
                forms.add(word, word_key(word), entry.kind, adjective, None);
            }
        }
        forms
    }

    /// Adds `word` of the name of an entry of `kind`, with its [`word_key`] `key`. `place`
    /// comes back from [`NameForms::places`] for its other cases.
    ///
    /// To be called for every entry with the word, and for shorter words too: "Goldener"
    /// may be the first name of a figure and an adjective in a later place.
    pub fn add(
        &mut self,
        word: &str,
        key: String,
        kind: EntryKind,
        adjective: bool,
        place: Option<usize>,
    ) {
        // An adjective may be written in lower case: "Gasthaus zur alten Post".
        if (adjective || word.starts_with(char::is_uppercase)) && self.cases.len() < MAX_CASES {
            for case in cases(&key, kind, adjective) {
                let of = self.cases.entry(case).or_default();
                of.extend(place.filter(|at| !of.contains(at)));
            }
        }
        if self.all.len() < MAX_KNOWN {
            self.all.insert(key);
        }
    }

    /// Whether `key`, a word in the form of [`word_key`], is a word of a name, as it stands
    /// or in another case.
    #[must_use]
    pub fn holds(&self, key: &str) -> bool {
        self.places(key, |_| None).is_some()
    }

    /// The places of the words of names `key` counts for, with `place_of` for the place of
    /// such a word itself; `None` if `key` does not count as a name ([`NameForms::holds`]).
    #[must_use]
    pub fn places(
        &self,
        key: &str,
        place_of: impl Fn(&str) -> Option<usize>,
    ) -> Option<Vec<usize>> {
        if self.all.contains(key) {
            return Some(place_of(key).into_iter().collect());
        }
        // "Goldenen" is "Goldene" with an ending and "Goldener" in another case.
        let base = self.base(key);
        let case = self.cases.get(key);
        if base.is_none() && case.is_none() {
            return None;
        }
        let mut of = case.cloned().unwrap_or_default();
        of.extend(base.and_then(place_of).filter(|at| !of.contains(at)));
        Some(of)
    }

    /// The word of a name that `key` is with one of the [`ENDINGS`] behind it.
    fn base<'k>(&self, key: &'k str) -> Option<&'k str> {
        ENDINGS
            .iter()
            .filter_map(|ending| key.strip_suffix(ending))
            .find(|base| self.all.contains(*base))
    }
}

/// The words of `name`, the name of an entry of `kind`, each with whether it is an
/// adjective: behind an article, or before a word that begins in upper case. In the name
/// of a figure such a word is a first name ("Peter Hagen").
pub fn parts(name: &str, kind: EntryKind) -> impl Iterator<Item = (&str, bool)> {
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
#[must_use]
pub fn cases(key: &str, kind: EntryKind, adjective: bool) -> Vec<String> {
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
