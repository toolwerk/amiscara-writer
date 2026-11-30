//! `reihe.yml`: title, language, calendar and typography of a series.

use crate::diagnostic::{Diagnostic, Read, push};
use crate::yaml::{self, Fields};

/// The series as `reihe.yml` describes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Series {
    /// `titel`, mandatory.
    pub title: String,
    /// `sprache`, `de` if missing.
    pub language: String,
    /// `kalender`: path of the calendar relative to the series folder and inside it
    /// (an absolute path or `..` is an error); without it the Gregorian calendar applies.
    pub calendar: Option<String>,
    /// `typografie`.
    pub typography: Typography,
}

/// Typography rules of the editor; everything is off unless set.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Typography {
    /// `anfuehrungszeichen`.
    pub quotes: Quotes,
    /// `gedankenstrich`.
    pub dash: Dash,
}

/// Which quotation marks straight quotes become.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Quotes {
    /// `aus`: quotes stay as typed.
    #[default]
    Off,
    /// `deutsch`: „…“ and ‚…‘.
    German,
    /// `franzoesisch`: »…« and ›…‹.
    French,
    /// `schweizerisch`: «…» and ‹…›.
    Swiss,
}

/// Which dash a hyphen between blanks becomes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Dash {
    /// `aus`: the hyphen stays.
    #[default]
    Off,
    /// `halbgeviert`: en dash.
    EnDash,
    /// `geviert`: em dash.
    EmDash,
}

const KEYS: &[&str] = &["titel", "sprache", "kalender", "typografie"];
const TYPOGRAPHY_KEYS: &[&str] = &["anfuehrungszeichen", "gedankenstrich"];

/// Reads the text of a `reihe.yml`.
#[must_use]
pub fn read_series(text: &str) -> Read<Series> {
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
    let title = f.text("titel", &mut d);
    if title.is_none() {
        f.missing("titel", &mut d);
    }
    let language = f.text("sprache", &mut d).unwrap_or_else(|| "de".to_owned());
    let calendar = f
        .text("kalender", &mut d)
        .filter(|path| inside_series(&f, path, &mut d));
    let typography = f
        .table("typografie", &mut d)
        .map(|t| typography(&t, &mut d))
        .unwrap_or_default();
    f.unknown(KEYS, &mut d);
    Read {
        value: title.map(|title| Series {
            title,
            language,
            calendar,
            typography,
        }),
        diagnostics: d,
    }
}

/// Whether `path` stays in the series folder; if not, an error.
fn inside_series(f: &Fields<'_>, path: &str, d: &mut Vec<Diagnostic>) -> bool {
    let p = path.trim();
    let inside = !p.starts_with('/')
        && !p.contains('\\')
        && !p.contains(':')
        && !p.split('/').any(|part| part == "..");
    if !inside {
        let node = f.map.get("kalender");
        push(
            d,
            Diagnostic::error(
                node.map_or(f.line, |n| n.line),
                node.map(|n| n.column),
                Some("kalender"),
                "Der Kalender muss im Reihenordner liegen: Pfad relativ zu ihm, ohne `..`. Das Feld bleibt leer.",
            ),
        );
    }
    inside
}

fn typography(f: &Fields<'_>, d: &mut Vec<Diagnostic>) -> Typography {
    let quotes = choice(
        f,
        "anfuehrungszeichen",
        &[
            ("aus", Quotes::Off),
            ("deutsch", Quotes::German),
            ("franzoesisch", Quotes::French),
            ("schweizerisch", Quotes::Swiss),
        ],
        d,
    );
    let dash = choice(
        f,
        "gedankenstrich",
        &[
            ("aus", Dash::Off),
            ("halbgeviert", Dash::EnDash),
            ("geviert", Dash::EmDash),
        ],
        d,
    );
    f.unknown(TYPOGRAPHY_KEYS, d);
    Typography { quotes, dash }
}

/// One of `options`; an unknown value is a hint and gives the default.
fn choice<T: Copy + Default>(
    f: &Fields<'_>,
    key: &str,
    options: &[(&str, T)],
    d: &mut Vec<Diagnostic>,
) -> T {
    let Some(value) = f.text(key, d) else {
        return T::default();
    };
    if let Some((_, v)) = options.iter().find(|(name, _)| *name == value.trim()) {
        return *v;
    }
    let node = f.map.get(key);
    let names: Vec<String> = options
        .iter()
        .map(|(name, _)| format!("`{name}`"))
        .collect();
    push(
        d,
        Diagnostic::hint(
            node.map_or(f.line, |n| n.line),
            node.map(|n| n.column),
            Some(&f.path(key)),
            format!(
                "Unbekannter Wert `{}`, erlaubt sind {}. Es gilt `aus`.",
                yaml::shown(&value),
                names.join(", ")
            ),
        ),
    );
    T::default()
}

#[cfg(test)]
mod tests {
    use super::{Dash, Quotes, Typography, read_series};
    use crate::diagnostic::Severity;

    #[test]
    fn all_fields() {
        let read = read_series(
            "titel: Die Akten von Nirgendwo\nsprache: de-AT\nkalender: almanach/zeit/kalender.md\ntypografie:\n  anfuehrungszeichen: franzoesisch\n  gedankenstrich: halbgeviert\n",
        );
        assert!(read.diagnostics.is_empty(), "{:?}", read.diagnostics);
        let s = read.value.expect("series");
        assert_eq!(s.title, "Die Akten von Nirgendwo");
        assert_eq!(s.language, "de-AT");
        assert_eq!(s.calendar.as_deref(), Some("almanach/zeit/kalender.md"));
        assert_eq!(
            s.typography,
            Typography {
                quotes: Quotes::French,
                dash: Dash::EnDash
            }
        );
    }

    #[test]
    fn defaults() {
        let read = read_series("titel: Reihe\n");
        assert!(read.diagnostics.is_empty());
        let s = read.value.expect("series");
        assert_eq!(s.language, "de");
        assert_eq!(s.calendar, None);
        assert_eq!(s.typography, Typography::default());
        assert_eq!(s.typography.quotes, Quotes::Off);
        assert_eq!(s.typography.dash, Dash::Off);

        let s = read_series("titel: Reihe\ntypografie:\n  anfuehrungszeichen: deutsch\n")
            .value
            .expect("series");
        assert_eq!(s.typography.quotes, Quotes::German);
        assert_eq!(s.typography.dash, Dash::Off);
        let s = read_series("titel: Reihe\ntypografie:\n  anfuehrungszeichen: schweizerisch\n  gedankenstrich: geviert\n")
            .value
            .expect("series");
        assert_eq!(s.typography.quotes, Quotes::Swiss);
        assert_eq!(s.typography.dash, Dash::EmDash);
        let s = read_series(
            "titel: Reihe\ntypografie:\n  anfuehrungszeichen: aus\n  gedankenstrich: aus\n",
        )
        .value
        .expect("series");
        assert_eq!(s.typography, Typography::default());
    }

    #[test]
    fn unknown_typography_value_is_a_hint_and_off() {
        let read = read_series(
            "titel: Reihe\ntypografie:\n  anfuehrungszeichen: schweiz\n  gedankenstrich: lang\n",
        );
        let s = read.value.as_ref().expect("series");
        assert_eq!(s.typography, Typography::default());
        assert_eq!(read.diagnostics.len(), 2);
        let d = &read.diagnostics[0];
        assert_eq!(d.severity, Severity::Hint);
        assert_eq!(d.line, 3);
        assert_eq!(d.field.as_deref(), Some("typografie.anfuehrungszeichen"));
        assert!(d.message.contains("`schweizerisch`"), "{}", d.message);
        assert_eq!(
            read.diagnostics[1].field.as_deref(),
            Some("typografie.gedankenstrich")
        );
    }

    #[test]
    fn missing_title_is_an_error() {
        let read = read_series("sprache: de\n");
        assert!(read.value.is_none());
        assert_eq!(read.diagnostics.len(), 1);
        let d = &read.diagnostics[0];
        assert_eq!(d.severity, Severity::Error);
        assert_eq!(d.line, 1);
        assert_eq!(
            d.to_string(),
            "Zeile 1, Feld `titel`: Pflichtfeld fehlt oder ist leer."
        );
        assert!(read_series("").value.is_none());
    }

    #[test]
    fn wrong_types_and_unknown_keys() {
        let read =
            read_series("titel: Reihe\nsprache: [de, en]\ntypografie: deutsch\nstil: knapp\n");
        let s = read.value.as_ref().expect("series");
        assert_eq!(s.language, "de");
        assert_eq!(s.typography, Typography::default());
        let lines: Vec<_> = read
            .diagnostics
            .iter()
            .map(|d| (d.severity, d.line))
            .collect();
        assert_eq!(
            lines,
            vec![
                (Severity::Error, 2),
                (Severity::Error, 3),
                (Severity::Hint, 4)
            ]
        );

        let read = read_series("titel: Reihe\ntypografie:\n  farbe: rot\n");
        assert_eq!(read.diagnostics.len(), 1);
        assert_eq!(read.diagnostics[0].severity, Severity::Hint);
        assert_eq!(
            read.diagnostics[0].field.as_deref(),
            Some("typografie.farbe")
        );
    }

    #[test]
    fn calendar_must_stay_in_the_series() {
        for path in [
            "/etc/kalender.md",
            "../andere/kalender.md",
            "zeit/../../k.md",
            "C:/k.md",
            "zeit\\k.md",
        ] {
            let read = read_series(&format!("titel: Reihe\nkalender: '{path}'\n"));
            assert_eq!(
                read.value.as_ref().expect("series").calendar,
                None,
                "{path}"
            );
            assert_eq!(read.diagnostics.len(), 1, "{path}");
            let d = &read.diagnostics[0];
            assert_eq!(
                (d.severity, d.line, d.field.as_deref()),
                (Severity::Error, 2, Some("kalender"))
            );
        }
        let read = read_series("titel: Reihe\nkalender: almanach/zeit/kalender.md\n");
        assert!(read.diagnostics.is_empty());
    }

    #[test]
    fn messages_are_limited_per_file() {
        let mut text = String::from("titel: Reihe\n");
        for i in 0..300 {
            text.push_str(&format!("feld{i}: x\n"));
        }
        text.push_str("sprache: [");
        text.push_str(&vec!["[x]"; 300].join(", "));
        text.push_str("]\n");
        let read = read_series(&text);
        assert!(read.value.is_some());
        assert_eq!(read.diagnostics.len(), 101);
        assert_eq!(read.diagnostics[100].severity, Severity::Hint);
        assert!(read.diagnostics[100].message.contains("ausgelassen"));
        assert_eq!(read.diagnostics[100].field, None);
    }

    #[test]
    fn unreadable_yaml() {
        let read = read_series("titel: Reihe\nsprache: de: at\n");
        assert!(read.value.is_none());
        assert_eq!(read.diagnostics.len(), 1);
        assert_eq!(read.diagnostics[0].line, 2);
    }
}
