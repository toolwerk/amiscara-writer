//! `stil` in `reihe.yml`: the style rules of a series.
//!
//! Every rule is off unless the author sets it. The check that applies the rules to the
//! chapters lives in the crate `writer-check`; the fields are described for authors in
//! `docs/format.md`.

use std::collections::HashSet;

use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

use crate::diagnostic::{Diagnostic, push};
use crate::yaml::{Fields, invisible, shown};

/// Largest distance in words for `wortwiederholung` and largest length for `satzlaenge`.
pub const MAX_STYLE_WORDS: usize = 1000;

/// Most filler words a series has, the built-in ones included.
pub const MAX_FILLERS: usize = 500;

/// Most rules of its own a series has.
pub const MAX_STYLE_RULES: usize = 20;

/// Most forbidden texts one rule has.
pub const MAX_FORBIDDEN: usize = 10;

/// Most characters a forbidden text has.
pub const MAX_FORBIDDEN_CHARS: usize = 100;

/// Most words (runs of [word characters](word_char)) a forbidden text has.
pub const MAX_FORBIDDEN_WORDS: usize = 8;

/// The filler words that the entry `standard` in `fuellwoerter` stands for.
pub const STANDARD_FILLERS: &[&str] = &[
    "eigentlich",
    "irgendwie",
    "irgendwo",
    "sozusagen",
    "quasi",
    "gewissermaßen",
    "ziemlich",
    "einigermaßen",
    "durchaus",
    "regelrecht",
    "geradezu",
    "förmlich",
    "letztlich",
    "letztendlich",
    "schlichtweg",
    "nämlich",
    "übrigens",
    "überhaupt",
    "bekanntlich",
    "offenbar",
    "offensichtlich",
    "selbstverständlich",
    "natürlich",
    "sicherlich",
    "wohl",
    "halt",
    "einfach",
    "wirklich",
    "tatsächlich",
    "relativ",
    "vergleichsweise",
    "ungefähr",
    "womöglich",
    "grundsätzlich",
];

/// The entry in `fuellwoerter` that stands for [`STANDARD_FILLERS`].
const STANDARD: &str = "standard";

/// Whether `c` belongs to a word that has begun: a letter, a digit or a combining mark,
/// so that a letter written as base letter plus mark (`u` and U+0308 for `ü`) stays one
/// word. A word begins only with a letter or digit ([`word_len`]).
#[must_use]
pub fn word_char(c: char) -> bool {
    c.is_alphanumeric() || is_combining_mark(c)
}

/// Bytes of the word at the start of `text`: a letter or digit and the [word
/// characters](word_char) behind it; 0 if `text` does not start with a word. A combining
/// mark that stands in no word, as behind an emoji, is no word of its own.
#[must_use]
pub fn word_len(text: &str) -> usize {
    let mut chars = text.char_indices();
    if !chars.next().is_some_and(|(_, c)| c.is_alphanumeric()) {
        return 0;
    }
    chars
        .find(|&(_, c)| !word_char(c))
        .map_or(text.len(), |(at, _)| at)
}

/// The words of `text` as [`word_len`] finds them; what stands between them is skipped.
pub fn words(text: &str) -> impl Iterator<Item = &str> {
    words_at(text).map(|(_, word)| word)
}

/// Like [`words`], each with its byte offset in `text`.
pub fn words_at(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let mut at = 0;
    std::iter::from_fn(move || {
        while let Some(c) = text[at..].chars().next() {
            let len = word_len(&text[at..]);
            if len > 0 {
                let found = (at, &text[at..at + len]);
                at += len;
                return Some(found);
            }
            at += c.len_utf8();
        }
        None
    })
}

/// The form in which the style check compares a word: composed (NFC), in lower case
/// without the rules of a language, and with the final sigma `ς` as `σ`.
///
/// `İ` becomes `i` plus U+0307 and stays so; it does not compare equal to `i`.
#[must_use]
pub fn word_key(word: &str) -> String {
    word.nfc()
        .collect::<String>()
        .to_lowercase()
        .replace('ς', "σ")
}

/// The style rules of a series; everything is off unless set.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StyleRules {
    /// `wortwiederholung`: the same word within this many words is a finding.
    pub repetition: Option<usize>,
    /// `fuellwoerter`: in the form of [`word_key`], without doubles.
    pub fillers: Vec<String>,
    /// `satzlaenge`: most words of a sentence.
    pub sentence_words: Option<usize>,
    /// `dialogquote`.
    pub dialogue: DialogueShare,
    /// `regeln`: the rules of the author.
    pub rules: Vec<StyleRule>,
}

impl StyleRules {
    /// Whether no rule is set, so that there is nothing to check.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.repetition.is_none()
            && self.fillers.is_empty()
            && self.sentence_words.is_none()
            && self.dialogue == DialogueShare::default()
            && self.rules.is_empty()
    }
}

/// The share of the words of a chapter that stand in quotation marks, in percent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DialogueShare {
    /// `min`: at least this much.
    pub min: Option<u8>,
    /// `max`: at most this much.
    pub max: Option<u8>,
}

/// A rule of the author: texts that must not stand in the manuscript.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StyleRule {
    /// `name`, mandatory.
    pub name: String,
    /// `verboten`, at least one; as written, not trimmed.
    pub forbidden: Vec<String>,
    /// `hinweis`: what to write instead.
    pub hint: Option<String>,
}

const KEYS: &[&str] = &[
    "wortwiederholung",
    "fuellwoerter",
    "satzlaenge",
    "dialogquote",
    "regeln",
];
const DIALOGUE_KEYS: &[&str] = &["min", "max"];
const RULE_KEYS: &[&str] = &["name", "verboten", "hinweis"];

/// Reads the fields of `stil`.
pub(crate) fn read_style(f: &Fields<'_>, d: &mut Vec<Diagnostic>) -> StyleRules {
    let repetition = limited(f, "wortwiederholung", MAX_STYLE_WORDS, d);
    let fillers = fillers(f, d);
    let sentence_words = limited(f, "satzlaenge", MAX_STYLE_WORDS, d);
    let dialogue = f
        .table("dialogquote", d)
        .map(|t| dialogue(&t, d))
        .unwrap_or_default();
    let rules = rules(f, d);
    f.unknown(KEYS, d);
    StyleRules {
        repetition,
        fillers,
        sentence_words,
        dialogue,
        rules,
    }
}

/// An error or hint at the value of `key`, or at the table without it.
fn report(f: &Fields<'_>, key: &str, error: bool, message: String, d: &mut Vec<Diagnostic>) {
    let node = f.map.get(key);
    let line = node.map_or(f.line, |n| n.line);
    let column = node.map(|n| n.column);
    let path = f.path(key);
    push(
        d,
        if error {
            Diagnostic::error(line, column, Some(&path), message)
        } else {
            Diagnostic::hint(line, column, Some(&path), message)
        },
    );
}

/// A count from 1 to `max`; 0 and a missing field are off, more is an error and off.
fn limited(f: &Fields<'_>, key: &str, max: usize, d: &mut Vec<Diagnostic>) -> Option<usize> {
    let n = f.count(key, d)?;
    match usize::try_from(n) {
        Ok(0) => None,
        Ok(n) if n <= max => Some(n),
        _ => {
            report(
                f,
                key,
                true,
                format!("Höchstens {max} erlaubt, gefunden {n}. Das Feld bleibt leer."),
                d,
            );
            None
        }
    }
}

fn fillers(f: &Fields<'_>, d: &mut Vec<Diagnostic>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut seen = HashSet::new();
    let mut too_many = false;
    let mut add = |word: &str, out: &mut Vec<String>| {
        if seen.contains(word) {
        } else if out.len() == MAX_FILLERS {
            too_many = true;
        } else {
            seen.insert(word.to_owned());
            out.push(word.to_owned());
        }
    };
    let mut not_a_word = None;
    for entry in f.list("fuellwoerter", d) {
        let trimmed = entry.trim();
        if trimmed.is_empty() {
            continue;
        }
        let word = word_key(trimmed);
        if word == STANDARD {
            for standard in STANDARD_FILLERS {
                add(standard, &mut out);
            }
        } else if word_len(trimmed) == trimmed.len() {
            add(&word, &mut out);
        } else if not_a_word.is_none() {
            not_a_word = Some(entry);
        }
    }
    if let Some(entry) = not_a_word {
        report(
            f,
            "fuellwoerter",
            false,
            format!(
                "Ein Füllwort ist ein einzelnes Wort aus Buchstaben und Ziffern, auch mit \
                 Kombinationszeichen wie zerlegten Umlauten; `{}` zählt nicht. Mehrere Wörter und Zeichen gehören in eine Regel unter `regeln`.",
                shown(&entry)
            ),
            d,
        );
    }
    if too_many {
        report(
            f,
            "fuellwoerter",
            false,
            format!("Mehr als {MAX_FILLERS} Füllwörter, Writer nimmt die ersten {MAX_FILLERS}."),
            d,
        );
    }
    out
}

/// A share in percent from 0 to 100; more is an error and off.
fn percent(f: &Fields<'_>, key: &str, d: &mut Vec<Diagnostic>) -> Option<u8> {
    let n = f.count(key, d)?;
    match u8::try_from(n) {
        Ok(p) if p <= 100 => Some(p),
        _ => {
            report(
                f,
                key,
                true,
                format!(
                    "Ein Anteil in Prozent von 0 bis 100 erwartet, gefunden {n}. Das Feld \
                     bleibt leer."
                ),
                d,
            );
            None
        }
    }
}

fn dialogue(f: &Fields<'_>, d: &mut Vec<Diagnostic>) -> DialogueShare {
    let min = percent(f, "min", d);
    let max = percent(f, "max", d);
    f.unknown(DIALOGUE_KEYS, d);
    if let (Some(low), Some(high)) = (min, max)
        && low > high
    {
        report(
            f,
            "min",
            true,
            format!("`min` ({low}) liegt über `max` ({high}). Writer prüft die Dialogquote nicht."),
            d,
        );
        return DialogueShare::default();
    }
    DialogueShare { min, max }
}

fn rules(f: &Fields<'_>, d: &mut Vec<Diagnostic>) -> Vec<StyleRule> {
    let mut out = Vec::new();
    let mut left_out = false;
    for t in f.tables("regeln", d) {
        if out.len() == MAX_STYLE_RULES {
            left_out = true;
            break;
        }
        let name = t.text("name", d).map(|name| name.trim().to_owned());
        if name.is_none() {
            t.missing("name", d);
        }
        let mut forbidden: Vec<String> = Vec::new();
        let (mut too_many, mut too_long) = (false, None);
        for text in t.list("verboten", d) {
            if text.chars().all(|c| c.is_whitespace() || invisible(c)) || forbidden.contains(&text)
            {
                continue;
            }
            let words = words(&text).count();
            if text.chars().nth(MAX_FORBIDDEN_CHARS).is_some()
                || words > MAX_FORBIDDEN_WORDS
                || text.chars().any(char::is_control)
            {
                too_long.get_or_insert(text);
            } else if forbidden.len() == MAX_FORBIDDEN {
                too_many = true;
                break;
            } else {
                forbidden.push(text);
            }
        }
        if let Some(text) = too_long {
            report(
                &t,
                "verboten",
                false,
                format!(
                    "Ein Eintrag hat höchstens {MAX_FORBIDDEN_CHARS} Zeichen und \
                     {MAX_FORBIDDEN_WORDS} Wörter und keine Steuerzeichen wie Tabulator oder \
                     Zeilenumbruch; `{}` zählt nicht.",
                    shown(&text)
                ),
                d,
            );
        }
        if forbidden.is_empty() {
            report(
                &t,
                "verboten",
                true,
                "Pflichtfeld fehlt oder ist leer. Writer wendet die Regel nicht an.".to_owned(),
                d,
            );
        }
        if too_many {
            report(
                &t,
                "verboten",
                false,
                format!(
                    "Mehr als {MAX_FORBIDDEN} Einträge, Writer nimmt die ersten {MAX_FORBIDDEN}."
                ),
                d,
            );
        }
        let hint = t.text("hinweis", d).map(|hint| hint.trim().to_owned());
        t.unknown(RULE_KEYS, d);
        if let Some(name) = name
            && !forbidden.is_empty()
        {
            out.push(StyleRule {
                name,
                forbidden,
                hint,
            });
        }
    }
    if left_out {
        report(
            f,
            "regeln",
            false,
            format!(
                "Mehr als {MAX_STYLE_RULES} Regeln, Writer nimmt die ersten {MAX_STYLE_RULES}."
            ),
            d,
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{
        DialogueShare, MAX_FILLERS, MAX_FORBIDDEN, MAX_STYLE_RULES, STANDARD_FILLERS, StyleRule,
        StyleRules, word_char, word_key, word_len, words,
    };
    use crate::diagnostic::{Diagnostic, Severity};
    use crate::series::read_series;

    fn read(style: &str) -> (StyleRules, Vec<Diagnostic>) {
        let read = read_series(&format!("titel: Reihe\nstil:\n{style}"));
        (read.value.expect("series").style, read.diagnostics)
    }

    /// Severity, line and field of each message.
    fn places(d: &[Diagnostic]) -> Vec<(Severity, usize, &str)> {
        d.iter()
            .map(|d| (d.severity, d.line, d.field.as_deref().unwrap_or("")))
            .collect()
    }

    #[test]
    fn without_the_field_everything_is_off() {
        let read = read_series("titel: Reihe\n");
        assert!(read.diagnostics.is_empty());
        let style = read.value.expect("series").style;
        assert_eq!(style, StyleRules::default());
        assert!(style.is_empty());

        let read = read_series("titel: Reihe\nstil:\n");
        assert!(read.diagnostics.is_empty());
        assert!(read.value.expect("series").style.is_empty());
    }

    #[test]
    fn all_fields() {
        let (style, d) = read(
            "  wortwiederholung: 30\n  fuellwoerter: [Quasi, eigentlich, quasi]\n  satzlaenge: 40\n  dialogquote:\n    min: 10\n    max: 60\n  regeln:\n    - name: Keine Gedankenstriche\n      verboten: [\"\\u2014\", \" \\u2013 \"]\n      hinweis: Bindestrich schreiben.\n    - name: Kein Amtsdeutsch\n      verboten: diesbezüglich\n",
        );
        assert!(d.is_empty(), "{d:?}");
        assert!(!style.is_empty());
        assert_eq!(style.repetition, Some(30));
        assert_eq!(style.fillers, vec!["quasi", "eigentlich"]);
        assert_eq!(style.sentence_words, Some(40));
        assert_eq!(
            style.dialogue,
            DialogueShare {
                min: Some(10),
                max: Some(60)
            }
        );
        assert_eq!(
            style.rules,
            vec![
                StyleRule {
                    name: "Keine Gedankenstriche".to_owned(),
                    forbidden: vec!["\u{2014}".to_owned(), " \u{2013} ".to_owned()],
                    hint: Some("Bindestrich schreiben.".to_owned()),
                },
                StyleRule {
                    name: "Kein Amtsdeutsch".to_owned(),
                    forbidden: vec!["diesbezüglich".to_owned()],
                    hint: None,
                },
            ]
        );
    }

    #[test]
    fn zero_is_off_and_too_much_is_an_error() {
        let (style, d) = read("  wortwiederholung: 0\n  satzlaenge: 0\n");
        assert!(d.is_empty(), "{d:?}");
        assert!(style.is_empty());

        let (style, d) = read("  wortwiederholung: 1000\n  satzlaenge: 1\n");
        assert!(d.is_empty(), "{d:?}");
        assert_eq!(
            (style.repetition, style.sentence_words),
            (Some(1000), Some(1))
        );

        let (style, d) = read("  wortwiederholung: 1001\n  satzlaenge: viele\n");
        assert!(style.is_empty());
        assert_eq!(
            places(&d),
            vec![
                (Severity::Error, 3, "stil.wortwiederholung"),
                (Severity::Error, 4, "stil.satzlaenge"),
            ]
        );
        assert!(d[0].message.contains("Höchstens 1000"), "{}", d[0].message);
    }

    #[test]
    fn standard_stands_for_the_built_in_fillers() {
        let (style, d) = read("  fuellwoerter: [quasi, standard, eigentlich]\n");
        assert!(d.is_empty(), "{d:?}");
        assert_eq!(style.fillers.len(), STANDARD_FILLERS.len());
        assert_eq!(style.fillers[0], "quasi");
        assert_eq!(style.fillers[1], "eigentlich");

        let (style, _) = read("  fuellwoerter: standard\n");
        assert_eq!(style.fillers, STANDARD_FILLERS);
    }

    #[test]
    fn a_filler_is_one_word() {
        let (style, d) = read("  fuellwoerter: [ein bisschen, halt, \"...\"]\n");
        assert_eq!(style.fillers, vec!["halt"]);
        assert_eq!(places(&d), vec![(Severity::Hint, 3, "stil.fuellwoerter")]);
        assert!(d[0].message.contains("`ein bisschen`"), "{}", d[0].message);
    }

    #[test]
    fn fillers_are_limited() {
        let words: Vec<String> = (0..=MAX_FILLERS).map(|i| format!("w{i}")).collect();
        let (style, d) = read(&format!("  fuellwoerter: [{}]\n", words.join(", ")));
        assert_eq!(style.fillers.len(), MAX_FILLERS);
        assert_eq!(places(&d), vec![(Severity::Hint, 3, "stil.fuellwoerter")]);
    }

    #[test]
    fn the_dialogue_share_is_a_percentage() {
        let (style, d) = read("  dialogquote:\n    max: 100\n");
        assert!(d.is_empty(), "{d:?}");
        assert_eq!(
            style.dialogue,
            DialogueShare {
                min: None,
                max: Some(100)
            }
        );

        let (style, d) = read("  dialogquote:\n    min: 101\n    max: 300\n    mitte: 5\n");
        assert_eq!(style.dialogue, DialogueShare::default());
        assert_eq!(
            places(&d),
            vec![
                (Severity::Error, 4, "stil.dialogquote.min"),
                (Severity::Error, 5, "stil.dialogquote.max"),
                (Severity::Hint, 6, "stil.dialogquote.mitte"),
            ]
        );

        let (style, d) = read("  dialogquote:\n    min: 70\n    max: 30\n");
        assert!(style.is_empty());
        assert_eq!(
            places(&d),
            vec![(Severity::Error, 4, "stil.dialogquote.min")]
        );

        let (style, d) = read("  dialogquote: 50\n");
        assert!(style.is_empty());
        assert_eq!(places(&d), vec![(Severity::Error, 3, "stil.dialogquote")]);
    }

    #[test]
    fn a_rule_needs_a_name_and_something_forbidden() {
        let (style, d) = read(
            "  regeln:\n    - verboten: [x]\n    - name: Leer\n      verboten: [\"\", \"  \", \"\\u200B\"]\n    - name: Ohne\n    - name: Gut\n      verboten: [a, a, b]\n      farbe: rot\n    - nur Text\n",
        );
        assert_eq!(
            style.rules,
            vec![StyleRule {
                name: "Gut".to_owned(),
                forbidden: vec!["a".to_owned(), "b".to_owned()],
                hint: None,
            }]
        );
        assert_eq!(
            places(&d),
            vec![
                (Severity::Error, 11, "stil.regeln[4]"),
                (Severity::Error, 4, "stil.regeln[0].name"),
                (Severity::Error, 6, "stil.regeln[1].verboten"),
                (Severity::Error, 7, "stil.regeln[2].verboten"),
                (Severity::Hint, 10, "stil.regeln[3].farbe"),
            ]
        );
    }

    #[test]
    fn rules_and_forbidden_texts_are_limited() {
        let texts: Vec<String> = (0..=MAX_FORBIDDEN).map(|i| format!("t{i}")).collect();
        let mut text = format!(
            "  regeln:\n    - name: Viele\n      verboten: [{}]\n",
            texts.join(", ")
        );
        for i in 0..MAX_STYLE_RULES {
            text.push_str(&format!("    - name: R{i}\n      verboten: x\n"));
        }
        let (style, d) = read(&text);
        assert_eq!(style.rules.len(), MAX_STYLE_RULES);
        assert_eq!(style.rules[0].forbidden.len(), MAX_FORBIDDEN);
        assert_eq!(
            places(&d),
            vec![
                (Severity::Hint, 5, "stil.regeln[0].verboten"),
                // A list in block form is at the line of its first element.
                (Severity::Hint, 4, "stil.regeln"),
            ]
        );
    }

    #[test]
    fn a_long_forbidden_text_does_not_count() {
        let long = "x".repeat(101);
        let (style, d) = read(&format!(
            "  regeln:\n    - name: Lang\n      verboten: [{long}, {}]\n",
            "y".repeat(100)
        ));
        assert_eq!(style.rules.len(), 1);
        assert_eq!(style.rules[0].forbidden, vec!["y".repeat(100)]);
        assert_eq!(
            places(&d),
            vec![(Severity::Hint, 5, "stil.regeln[0].verboten")]
        );
        assert!(d[0].message.contains("höchstens 100 Zeichen"));

        let (style, d) = read(
            "  regeln:\n    - name: Lang\n      verboten: [a b c d e f g h i, \"a\\tb\", \"\\x1F-\", a b c d e f g h]\n",
        );
        assert_eq!(style.rules[0].forbidden, vec!["a b c d e f g h"]);
        assert_eq!(
            places(&d),
            vec![(Severity::Hint, 5, "stil.regeln[0].verboten")]
        );
        assert!(
            d[0].message.contains("`a b c d e f g h i`"),
            "{}",
            d[0].message
        );
    }

    #[test]
    fn unknown_keys_are_hints() {
        let (style, d) = read("  lesbarkeit: 3\n");
        assert!(style.is_empty());
        assert_eq!(places(&d), vec![(Severity::Hint, 3, "stil.lesbarkeit")]);
    }

    #[test]
    fn word_key_compares_composed_in_lower_case() {
        assert_eq!(word_key("Fu\u{308}r"), "für");
        assert_eq!(word_key("FÜR"), "für");
        assert_eq!(word_key("İ"), "i\u{307}");
        assert_ne!(word_key("İ"), word_key("i"));
        assert_eq!(word_key("ΟΔΟΣ"), "οδοσ");
        assert_eq!(word_key("οδος"), "οδοσ");
    }

    #[test]
    fn a_combining_mark_belongs_to_the_word() {
        assert!(word_char('u'));
        assert!(word_char('7'));
        assert!(word_char('\u{308}'));
        assert!(word_char('\u{307}'));
        assert!(!word_char('-'));
        assert!(!word_char(' '));
    }

    #[test]
    fn a_word_begins_with_a_letter_or_digit() {
        assert_eq!(word_len("fu\u{308}r dich"), "fu\u{308}r".len());
        assert_eq!(word_len("\u{308}u"), 0);
        assert_eq!(word_len("-a"), 0);
        assert_eq!(
            words("Ich \u{2764}\u{fe0f} dich, <\u{338}a").collect::<Vec<_>>(),
            ["Ich", "dich", "a"]
        );
    }

    #[test]
    fn a_filler_may_be_written_decomposed() {
        let (style, d) = read("  fuellwoerter: [\"fu\\u0308r\", \"Für\", \"İ\"]\n");
        assert!(d.is_empty(), "{d:?}");
        assert_eq!(style.fillers, vec!["für", "i\u{307}"]);
    }

    #[test]
    fn a_decomposed_letter_counts_as_one_word_in_a_forbidden_text() {
        let text = ["x"; 7].join(" ");
        let (style, d) = read(&format!(
            "  regeln:\n    - name: Lang\n      verboten: [\"{text} fu\\u0308r\"]\n"
        ));
        assert!(d.is_empty(), "{d:?}");
        assert_eq!(style.rules[0].forbidden.len(), 1);
    }
}
