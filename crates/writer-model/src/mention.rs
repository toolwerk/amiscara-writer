//! `erwaehnungen` in `reihe.yml`: the rules for the names of the almanac that are found in
//! the chapters. The recognition itself lives in the crate `writer-index`; the fields are
//! described for authors in `docs/format.md`.

use std::collections::HashSet;

use crate::diagnostic::{Diagnostic, push};
use crate::style::{word_key, word_len};
use crate::yaml::{Fields, shown};

/// Most words `anreden`, `ausnahmen` and `ignoriert` have each.
pub const MAX_MENTION_WORDS: usize = 500;

/// The titles and forms of address every series has, in the form of [`word_key`]; an
/// abbreviation has its full stop.
pub const STANDARD_TITLES: &[&str] = &[
    "herr",
    "frau",
    "fräulein",
    "doktor",
    "doktorin",
    "dr.",
    "professor",
    "professorin",
    "prof.",
    "magister",
    "magistra",
    "mag.",
    "meister",
    "meisterin",
    "direktor",
    "direktorin",
    "kommissar",
    "kommissarin",
    "inspektor",
    "inspektorin",
    "hauptmann",
    "leutnant",
    "major",
    "oberst",
    "general",
    "kapitän",
    "pater",
    "bruder",
    "schwester",
    "pfarrer",
    "pfarrerin",
    "bischof",
    "tante",
    "onkel",
    "könig",
    "königin",
    "kaiser",
    "kaiserin",
    "prinz",
    "prinzessin",
    "fürst",
    "fürstin",
    "herzog",
    "herzogin",
    "graf",
    "gräfin",
    "baron",
    "baronin",
    "freiherr",
    "freifrau",
    "ritter",
    "sir",
    "lady",
    "lord",
];

/// The rules of a series for names in its chapters.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MentionRules {
    /// `anreden`: titles beyond [`STANDARD_TITLES`], in the same form.
    pub titles: Vec<String>,
    /// `ausnahmen`: words that alone never count, in the form of [`word_key`].
    pub exceptions: Vec<String>,
    /// `ignoriert`: words that are never offered as a new name, in the form of
    /// [`word_key`]. Unlike `ausnahmen` they still count as mentions of an entry.
    pub ignored: Vec<String>,
}

const KEYS: &[&str] = &["anreden", "ausnahmen", "ignoriert"];

/// Reads the fields of `erwaehnungen`.
pub(crate) fn read_mentions(f: &Fields<'_>, d: &mut Vec<Diagnostic>) -> MentionRules {
    let rules = MentionRules {
        titles: single_words(f, "anreden", true, d),
        exceptions: single_words(f, "ausnahmen", false, d),
        ignored: single_words(f, "ignoriert", false, d),
    };
    f.unknown(KEYS, d);
    rules
}

/// The single words listed in `key`, without doubles; a hint for what is none and for more
/// than [`MAX_MENTION_WORDS`]. A full stop behind a word stays with `keep_stop`.
fn single_words(
    f: &Fields<'_>,
    key: &str,
    keep_stop: bool,
    d: &mut Vec<Diagnostic>,
) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let (mut not_a_word, mut too_many) = (None, false);
    for entry in f.list(key, d) {
        // "Dr." is how the title is written.
        let written = entry.trim();
        let word = written.strip_suffix('.').unwrap_or(written);
        if word.is_empty() {
            continue;
        }
        if word_len(word) != word.len() {
            not_a_word.get_or_insert(entry);
            continue;
        }
        let word = word_key(if keep_stop { written } else { word });
        if seen.contains(&word) {
            continue;
        }
        if out.len() == MAX_MENTION_WORDS {
            too_many = true;
            break;
        }
        seen.insert(word.clone());
        out.push(word);
    }
    let mut hint = |message: String| {
        let node = f.map.get(key);
        push(
            d,
            Diagnostic::hint(
                node.map_or(f.line, |n| n.line),
                node.map(|n| n.column),
                Some(&f.path(key)),
                message,
            ),
        );
    };
    if let Some(entry) = not_a_word {
        hint(format!(
            "Hier stehen einzelne Wörter aus Buchstaben und Ziffern; `{}` zählt nicht.",
            shown(&entry)
        ));
    }
    if too_many {
        hint(format!(
            "Mehr als {MAX_MENTION_WORDS} Wörter, Writer nimmt die ersten {MAX_MENTION_WORDS}."
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{MAX_MENTION_WORDS, MentionRules, STANDARD_TITLES};
    use crate::diagnostic::Severity;
    use crate::series::read_series;
    use crate::style::word_key;

    #[test]
    fn the_lists_hold_single_words() {
        let read = read_series(
            "titel: Reihe\nerwaehnungen:\n  anreden: [Archivrat, Dr., archivrat]\n  ausnahmen: Stempel\n  ignoriert: [Quastenfels, quastenfels, Hanne.]\n",
        );
        assert!(read.diagnostics.is_empty(), "{:?}", read.diagnostics);
        let rules = read.value.expect("series").mentions;
        assert_eq!(rules.titles, ["archivrat", "dr."]);
        assert_eq!(rules.exceptions, ["stempel"]);
        assert_eq!(rules.ignored, ["quastenfels", "hanne"]);
        let without = read_series("titel: Reihe\n").value.expect("series");
        assert_eq!(without.mentions, MentionRules::default());
    }

    #[test]
    fn what_is_no_word_or_too_much_is_a_hint() {
        let many: Vec<_> = (0..=MAX_MENTION_WORDS).map(|n| format!("w{n}")).collect();
        let read = read_series(&format!(
            "titel: Reihe\nerwaehnungen:\n  anreden: [Hoher Rat, Rat]\n  ausnahmen: [{0}]\n  namen: x\n  ignoriert: [Zwei Worte, {0}]\n",
            many.join(", ")
        ));
        let found: Vec<_> = read
            .diagnostics
            .iter()
            .map(|d| (d.severity, d.line, d.field.as_deref().unwrap_or("")))
            .collect();
        assert_eq!(
            found,
            [
                (Severity::Hint, 3, "erwaehnungen.anreden"),
                (Severity::Hint, 4, "erwaehnungen.ausnahmen"),
                (Severity::Hint, 6, "erwaehnungen.ignoriert"),
                (Severity::Hint, 6, "erwaehnungen.ignoriert"),
                (Severity::Hint, 5, "erwaehnungen.namen"),
            ]
        );
        let rules = read.value.expect("series").mentions;
        assert_eq!(rules.titles, ["rat"]);
        assert_eq!(rules.exceptions.len(), MAX_MENTION_WORDS);
        assert_eq!(rules.ignored.len(), MAX_MENTION_WORDS);
    }

    #[test]
    fn the_standard_titles_are_keys() {
        for title in STANDARD_TITLES {
            assert_eq!(word_key(title), *title);
        }
    }
}
