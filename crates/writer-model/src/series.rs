//! `reihe.yml`: title, language, calendar, typography, style rules and daily word goal of a
//! series.

use crate::diagnostic::{Diagnostic, Read, push};
use crate::mention::{MentionRules, read_mentions};
use crate::style::{StyleRules, read_style};
use crate::yaml::{self, Fields};

/// `tagesziel_woerter`, the key of the daily word goal.
pub const DAILY_GOAL_KEY: &str = "tagesziel_woerter";

/// The series as `reihe.yml` describes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Series {
    /// `titel`, mandatory.
    pub title: String,
    /// `sprache`, `de` if missing.
    pub language: String,
    /// `kalender`: path of the calendar relative to the series folder and inside it,
    /// trimmed; a path that could leave the folder (`/` or `~` first, `..`, `\`, `:`,
    /// invisible characters) is an error. Without it the Gregorian calendar applies.
    pub calendar: Option<String>,
    /// `typografie`.
    pub typography: Typography,
    /// `stil`.
    pub style: StyleRules,
    /// `erwaehnungen`.
    pub mentions: MentionRules,
    /// `tagesziel_woerter`: the words the author wants to write a day.
    pub daily_word_goal: Option<u64>,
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

const KEYS: &[&str] = &[
    "titel",
    "sprache",
    "kalender",
    "typografie",
    "stil",
    "erwaehnungen",
    DAILY_GOAL_KEY,
];
/// `anfuehrungszeichen`, the rule for quotation marks in `typografie`.
pub(crate) const QUOTES_KEY: &str = "anfuehrungszeichen";
/// `gedankenstrich`, the rule for dashes in `typografie`.
pub(crate) const DASH_KEY: &str = "gedankenstrich";
const TYPOGRAPHY_KEYS: &[&str] = &[QUOTES_KEY, DASH_KEY];

/// The values of `anfuehrungszeichen`, for reading and for writing (`setting`).
pub(crate) const QUOTES: &[(&str, Quotes)] = &[
    ("aus", Quotes::Off),
    ("deutsch", Quotes::German),
    ("franzoesisch", Quotes::French),
    ("schweizerisch", Quotes::Swiss),
];

/// The values of `gedankenstrich`, for reading and for writing (`setting`).
pub(crate) const DASHES: &[(&str, Dash)] = &[
    ("aus", Dash::Off),
    ("halbgeviert", Dash::EnDash),
    ("geviert", Dash::EmDash),
];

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
        .and_then(|path| inside_series(&f, &path, &mut d));
    let typography = f
        .table("typografie", &mut d)
        .map(|t| typography(&t, &mut d))
        .unwrap_or_default();
    let style = f
        .table("stil", &mut d)
        .map(|t| read_style(&t, &mut d))
        .unwrap_or_default();
    let mentions = f
        .table("erwaehnungen", &mut d)
        .map(|t| read_mentions(&t, &mut d))
        .unwrap_or_default();
    let daily_word_goal = f.count(DAILY_GOAL_KEY, &mut d);
    f.unknown(KEYS, &mut d);
    Read {
        value: title.map(|title| Series {
            title,
            language,
            calendar,
            typography,
            style,
            mentions,
            daily_word_goal,
        }),
        diagnostics: d,
    }
}

/// The trimmed `path` if it stays in the series folder; if not, an error and `None`.
fn inside_series(f: &Fields<'_>, path: &str, d: &mut Vec<Diagnostic>) -> Option<String> {
    let p = path.trim();
    let inside = !p.starts_with(['/', '~'])
        && !p.contains(['\\', ':'])
        && !p.chars().any(yaml::invisible)
        && !p.split('/').any(|part| part == "..");
    if inside {
        return Some(p.to_owned());
    }
    let node = f.map.get("kalender");
    push(
        d,
        Diagnostic::error(
            node.map_or(f.line, |n| n.line),
            node.map(|n| n.column),
            Some("kalender"),
            "Der Kalender muss im Reihenordner liegen. Erlaubt ist ein Pfad relativ zum \
             Reihenordner wie `almanach/zeit/kalender.md`: ohne `/` oder `~` am Anfang, \
             ohne `..`, `\\` und `:` und ohne unsichtbare Zeichen. Das Feld bleibt leer.",
        ),
    );
    None
}

/// One of `options`; missing or unknown gives the default (`aus`).
fn choose<T: Clone + Default>(
    f: &Fields<'_>,
    key: &str,
    options: &[(&str, T)],
    d: &mut Vec<Diagnostic>,
) -> T {
    f.choice(key, options, "Es gilt `aus`.", d)
        .and_then(Result::ok)
        .unwrap_or_default()
}

fn typography(f: &Fields<'_>, d: &mut Vec<Diagnostic>) -> Typography {
    let quotes = choose(f, QUOTES_KEY, QUOTES, d);
    let dash = choose(f, DASH_KEY, DASHES, d);
    f.unknown(TYPOGRAPHY_KEYS, d);
    Typography { quotes, dash }
}

#[cfg(test)]
mod tests {
    use super::{Dash, Quotes, Typography, read_series};
    use crate::diagnostic::Severity;

    #[test]
    fn all_fields() {
        let read = read_series(
            "titel: Die Chroniken von Muschelhafen\nsprache: de-AT\nkalender: almanach/zeit/kalender.md\ntypografie:\n  anfuehrungszeichen: franzoesisch\n  gedankenstrich: halbgeviert\n",
        );
        assert!(read.diagnostics.is_empty(), "{:?}", read.diagnostics);
        let s = read.value.expect("series");
        assert_eq!(s.title, "Die Chroniken von Muschelhafen");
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
        assert!(s.style.is_empty());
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
                (Severity::Error, 4)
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
            "~/kalender.md",
            "zeit/kal\\0ender.md",
            "zeit/\\u202Edm.kalender",
            "zeit/kal\\u200Bender.md",
            "/etc/kalender.md",
            "../andere/kalender.md",
            "zeit/../../k.md",
            "C:/k.md",
            "zeit\\\\k.md",
        ] {
            // Written as a double-quoted YAML value, with YAML escapes.
            let read = read_series(&format!("titel: Reihe\nkalender: \"{path}\"\n"));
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
        let read = read_series("titel: Reihe\nkalender: \"  almanach/zeit/kalender.md \"\n");
        assert!(read.diagnostics.is_empty());
        assert_eq!(
            read.value.expect("series").calendar.as_deref(),
            Some("almanach/zeit/kalender.md")
        );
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

    #[test]
    fn long_values_are_cut_in_messages() {
        let value = "w".repeat(60);
        let read = read_series(&format!(
            "titel: Reihe\ntypografie:\n  gedankenstrich: {value}\n"
        ));
        let m = &read.diagnostics[0].message;
        assert!(m.contains(&format!("`{}…`", "w".repeat(40))), "{m}");
        assert!(!m.contains(&value), "{m}");
    }

    #[test]
    fn long_keys_are_cut_in_field_paths() {
        let key = "k".repeat(60);
        let cut = format!("{}…", "k".repeat(40));
        let read = read_series(&format!(
            "titel: Reihe\n{key}: 1\ntypografie:\n  {key}: 1\n  {key}: 2\n"
        ));
        let fields: Vec<_> = read
            .diagnostics
            .iter()
            .map(|d| (d.severity, d.line, d.field.clone().unwrap_or_default()))
            .collect();
        assert_eq!(
            fields,
            vec![
                (Severity::Error, 5, format!("typografie.{cut}")),
                (Severity::Hint, 4, format!("typografie.{cut}")),
                (Severity::Hint, 2, cut.clone()),
            ]
        );
        assert!(read.diagnostics.iter().all(|d| !d.message.contains(&key)));
    }
}
