//! `band.yml`: title, status, story time and word goal of a book in the series.

use crate::diagnostic::{Diagnostic, Read};
use crate::yaml::{self, Fields};

/// A book as its `band.yml` describes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Book {
    /// `band`: how the book is numbered for display (`1`, `Q4`), as written.
    pub number: Option<String>,
    /// `titel`, mandatory.
    pub title: String,
    /// `status`.
    pub status: Option<BookStatus>,
    /// `erzaehlzeit`.
    pub story_time: StoryTime,
    /// `ziel_woerter`.
    pub word_goal: Option<u64>,
}

/// Where a book stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BookStatus {
    /// `idee`
    Idea,
    /// `planung`
    Planning,
    /// `in-schreibung`
    Writing,
    /// `rohfassung`
    Draft,
    /// `ueberarbeitung`
    Revision,
    /// `abgeschlossen`
    Finished,
    /// Any other value, as written.
    Other(String),
}

const STATUS: &[(&str, BookStatus)] = &[
    ("idee", BookStatus::Idea),
    ("planung", BookStatus::Planning),
    ("in-schreibung", BookStatus::Writing),
    ("rohfassung", BookStatus::Draft),
    ("ueberarbeitung", BookStatus::Revision),
    ("abgeschlossen", BookStatus::Finished),
];

/// `erzaehlzeit` with `beginn` and `ende`, as written in the calendar of the series.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StoryTime {
    pub start: Option<String>,
    pub end: Option<String>,
    /// Something is written that cannot be taken: `erzaehlzeit` is no table of fields, a
    /// name of its fields is no text, or `beginn` or `ende` is a list, a table or a
    /// reference with `*`.
    pub malformed: bool,
}

/// `ziel_woerter`, the key of the word goal of a book.
pub const BOOK_GOAL_KEY: &str = "ziel_woerter";

const KEYS: &[&str] = &["band", "titel", "status", "erzaehlzeit", BOOK_GOAL_KEY];
const STORY_TIME_KEYS: &[&str] = &["beginn", "ende"];

/// Reads the text of a `band.yml`.
#[must_use]
pub fn read_book(text: &str) -> Read<Book> {
    let (map, line, mut d) = match yaml::document(text, 0) {
        Ok(doc) => doc,
        Err(diagnostics) => {
            return Read {
                value: None,
                diagnostics,
            };
        }
    };
    let f = Fields::new(&map, line);
    let number = f.text("band", &mut d);
    let title = f.text("titel", &mut d);
    if title.is_none() {
        f.missing("titel", &mut d);
    }
    let status = f
        .choice("status", STATUS, "Der Wert bleibt so erhalten.", &mut d)
        .map(|s| s.unwrap_or_else(BookStatus::Other));
    let story_time = story_time(&f, true, &mut d);
    let word_goal = f.count(BOOK_GOAL_KEY, &mut d);
    f.unknown(KEYS, &mut d);
    Read {
        value: title.map(|title| Book {
            number,
            title,
            status,
            story_time,
            word_goal,
        }),
        diagnostics: d,
    }
}

/// `erzaehlzeit` of `f`; `strict` adds hints for unknown keys.
pub(crate) fn story_time(f: &Fields<'_>, strict: bool, d: &mut Vec<Diagnostic>) -> StoryTime {
    let Some(t) = f.table("erzaehlzeit", d) else {
        return StoryTime {
            malformed: f.is_filled("erzaehlzeit"),
            ..StoryTime::default()
        };
    };
    if strict {
        t.unknown(STORY_TIME_KEYS, d);
    }
    let start = t.text("beginn", d);
    let end = t.text("ende", d);
    let malformed = t.map.unnamed || STORY_TIME_KEYS.iter().any(|key| t.is_no_text(key));
    StoryTime {
        start,
        end,
        malformed,
    }
}

#[cfg(test)]
mod tests {
    use super::{BookStatus, StoryTime, read_book};
    use crate::diagnostic::Severity;

    #[test]
    fn all_fields() {
        let read = read_book(
            "band: 2\ntitel: Das Nebelhorn\nstatus: in-schreibung\nerzaehlzeit:\n  beginn: 1488-04-01\n  ende: 1488-06\nziel_woerter: 90000\n",
        );
        assert!(read.diagnostics.is_empty(), "{:?}", read.diagnostics);
        let b = read.value.expect("book");
        assert_eq!(b.number.as_deref(), Some("2"));
        assert_eq!(b.title, "Das Nebelhorn");
        assert_eq!(b.status, Some(BookStatus::Writing));
        assert_eq!(
            b.story_time,
            StoryTime {
                start: Some("1488-04-01".into()),
                end: Some("1488-06".into()),
                malformed: false,
            }
        );
        assert_eq!(b.word_goal, Some(90000));
    }

    #[test]
    fn every_status() {
        for (text, status) in [
            ("idee", BookStatus::Idea),
            ("planung", BookStatus::Planning),
            ("in-schreibung", BookStatus::Writing),
            ("rohfassung", BookStatus::Draft),
            ("ueberarbeitung", BookStatus::Revision),
            ("abgeschlossen", BookStatus::Finished),
        ] {
            let read = read_book(&format!("titel: T\nstatus: {text}\n"));
            assert!(read.diagnostics.is_empty());
            assert_eq!(read.value.expect("book").status, Some(status));
        }
    }

    #[test]
    fn minimal_book_and_text_number() {
        let read = read_book("band: \"X2\"\ntitel: T\n");
        assert!(read.diagnostics.is_empty());
        let b = read.value.expect("book");
        assert_eq!(b.number.as_deref(), Some("X2"));
        assert_eq!(b.status, None);
        assert_eq!(b.story_time, StoryTime::default());
        assert_eq!(b.word_goal, None);
    }

    #[test]
    fn other_status_is_kept_with_hint() {
        let read = read_book("titel: T\nstatus: Flaute\n");
        assert_eq!(
            read.value.expect("book").status,
            Some(BookStatus::Other("Flaute".into()))
        );
        assert_eq!(read.diagnostics.len(), 1);
        assert_eq!(read.diagnostics[0].severity, Severity::Hint);
        assert_eq!(read.diagnostics[0].line, 2);
        assert_eq!(read.diagnostics[0].field.as_deref(), Some("status"));
    }

    #[test]
    fn word_goal_message_shows_the_written_number() {
        for (goal, shown) in [
            ("90.000", "`90.000`"),
            ("-3", "`-3`"),
            ("90,000", "`90,000`"),
        ] {
            let read = read_book(&format!("titel: T\nziel_woerter: {goal}\n"));
            assert_eq!(read.diagnostics.len(), 1, "{goal}");
            let m = &read.diagnostics[0].message;
            assert!(m.contains("zum Beispiel `90000`"), "{m}");
            assert!(m.contains(shown), "{m}");
        }
    }

    #[test]
    fn word_goal_message_names_quotes_and_long_numbers_are_cut() {
        let read = read_book("titel: T\nziel_woerter: \"90000\"\n");
        let m = &read.diagnostics[0].message;
        assert!(m.contains("Text in Anführungszeichen `90000`"), "{m}");
        assert!(m.contains("ohne Anführungszeichen schreiben"), "{m}");
        // A quoted number that is wrong anyway gets no advice on the quotes.
        for goal in ["-3", "99999999999999999999"] {
            let read = read_book(&format!("titel: T\nziel_woerter: \"{goal}\"\n"));
            let m = &read.diagnostics[0].message;
            assert!(m.contains(&format!("gefunden `{goal}`")), "{m}");
            assert!(!m.contains("Anführungszeichen schreiben"), "{m}");
        }
        let read = read_book("titel: T\nziel_woerter: +90000\n");
        let m = &read.diagnostics[0].message;
        assert!(m.contains("gefunden `+90000`"), "{m}");
        assert!(!m.contains("Anführungszeichen"), "{m}");
        let long = "1".repeat(60);
        let read = read_book(&format!("titel: T\nziel_woerter: {long}\n"));
        let m = &read.diagnostics[0].message;
        assert!(m.contains(&format!("`{}…`", "1".repeat(40))), "{m}");
        assert!(!m.contains(&long), "{m}");
    }

    #[test]
    fn title_of_wrong_kind_is_one_error() {
        let read = read_book("titel: [a, b]\n");
        assert!(read.value.is_none());
        assert_eq!(read.diagnostics.len(), 1);
        assert!(read.diagnostics[0].message.starts_with("Text erwartet"));
    }

    #[test]
    fn word_goal_must_be_a_whole_number() {
        for goal in ["viele", "7.25", "-3", "+90000", "\"90000\"", "[1]"] {
            let read = read_book(&format!("titel: T\nziel_woerter: {goal}\n"));
            assert_eq!(read.value.as_ref().expect("book").word_goal, None);
            assert_eq!(read.diagnostics.len(), 1, "{goal}");
            let d = &read.diagnostics[0];
            assert_eq!((d.severity, d.line), (Severity::Error, 2));
            assert_eq!(d.field.as_deref(), Some("ziel_woerter"));
        }
    }

    #[test]
    fn missing_title_unknown_keys_and_story_time() {
        let read = read_book("band: 1\nreihe: x\n");
        assert!(read.value.is_none());
        let kinds: Vec<_> = read
            .diagnostics
            .iter()
            .map(|d| (d.severity, d.field.clone()))
            .collect();
        assert_eq!(
            kinds,
            vec![
                (Severity::Error, Some("titel".into())),
                (Severity::Hint, Some("reihe".into()))
            ]
        );

        let read = read_book("titel: T\nerzaehlzeit:\n  beginn: [a]\n  mitte: b\n");
        let fields: Vec<_> = read
            .diagnostics
            .iter()
            .map(|d| (d.severity, d.field.clone()))
            .collect();
        assert_eq!(
            fields,
            vec![
                (Severity::Hint, Some("erzaehlzeit.mitte".into())),
                (Severity::Error, Some("erzaehlzeit.beginn".into()))
            ]
        );
    }

    #[test]
    fn long_status_is_cut_in_message_and_kept() {
        let value = "s".repeat(60);
        let read = read_book(&format!("titel: T\nstatus: {value}\n"));
        assert_eq!(
            read.value.as_ref().expect("book").status,
            Some(BookStatus::Other(value.clone()))
        );
        let m = &read.diagnostics[0].message;
        assert!(m.contains(&format!("`{}…`", "s".repeat(40))), "{m}");
        assert!(!m.contains(&value), "{m}");
    }
}
