//! Sets the settings a series keeps in its `reihe.yml`: the typography rules
//! (`typografie`) and the calendar file (`kalender`).
//!
//! Only the lines of the changed fields change; everything else stays as it was,
//! character by character. Every change is read back: if anything but the setting would
//! read differently, the text is left alone and [`SettingError::NotKept`] says so. The
//! text uses `\n` as line ending; nothing here reads or writes files.

use std::fmt;

use crate::diagnostic::{Diagnostic, Read, Severity};
use crate::goal::{after_key, split_comment};
use crate::series::{Dash, Quotes, Series, Typography, read_series};

/// `typografie`, the key of the typography rules.
pub const TYPOGRAPHY_KEY: &str = "typografie";
/// `kalender`, the key of the calendar file.
pub const CALENDAR_KEY: &str = "kalender";

const QUOTES_KEY: &str = "anfuehrungszeichen";
const DASH_KEY: &str = "gedankenstrich";

/// Why a setting was not set. The text stays unchanged then.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingError {
    /// The YAML of the file cannot be read at all.
    Unreadable,
    /// The file reads as YAML but not as a series, e.g. without `titel`.
    Incomplete,
    /// The field is written in a way this module does not change, e.g. twice or in
    /// braces.
    Unusual(&'static str),
    /// The path of the calendar does not stay in the series folder.
    CalendarOutside,
    /// The change would have changed more than the setting, or not given it the wanted
    /// value.
    NotKept,
}

impl fmt::Display for SettingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreadable => f.write_str(
                "Die Datei ist kein lesbares YAML. Writer ändert sie nicht; bitte zuerst von Hand in Ordnung bringen.",
            ),
            Self::Incomplete => f.write_str(
                "Die Datei hat Fehler, zum Beispiel fehlt der Titel. Writer ändert sie nicht; bitte zuerst die Meldungen im Fenster der Reihe beheben.",
            ),
            Self::Unusual(key) => write!(
                f,
                "Das Feld `{key}` ist so geschrieben, dass Writer es nicht ändern kann. Bitte den Wert von Hand in der Datei eintragen."
            ),
            Self::CalendarOutside => f.write_str(
                "Der Kalender muss im Reihenordner liegen. Erlaubt ist ein Pfad relativ zum Reihenordner wie `almanach/zeit/kalender.md`.",
            ),
            Self::NotKept => f.write_str(
                "Die Änderung ließe sich nicht so speichern, dass die übrige Datei gleich bleibt. Bitte den Wert von Hand in der Datei eintragen.",
            ),
        }
    }
}

impl std::error::Error for SettingError {}

/// Sets both rules of `typografie` in the text of a `reihe.yml`, see
/// [`set_typography_rules`].
///
/// # Errors
///
/// See [`SettingError`].
pub fn set_typography(text: &str, typography: Typography) -> Result<String, SettingError> {
    set_typography_rules(text, Some(typography.quotes), Some(typography.dash))
}

/// Sets rules of `typografie` in the text of a `reihe.yml`; a rule given as `None` keeps
/// its line as it is, whatever it says. Returns the new text; with the values the file
/// already has, `text` unchanged.
///
/// A rule whose value changes gets its new value on its line, also `aus`; a rule that
/// keeps its value keeps its line character by character, unless the line has a message
/// (an unknown value). A rule the file does not name gets a line only if it is not `aus`.
///
/// # Errors
///
/// See [`SettingError`].
pub fn set_typography_rules(
    text: &str,
    quotes: Option<Quotes>,
    dash: Option<Dash>,
) -> Result<String, SettingError> {
    let before = read_series(text);
    let series = readable(&before)?;
    let typography = Typography {
        quotes: quotes.unwrap_or(series.typography.quotes),
        dash: dash.unwrap_or(series.typography.dash),
    };
    // A rule keeps its line as written unless it is set and its value changes or the
    // line has a message.
    let quotes_stay = quotes.is_none()
        || (series.typography.quotes == typography.quotes
            && !about_rule(QUOTES_KEY, &before.diagnostics));
    let dash_stays = dash.is_none()
        || (series.typography.dash == typography.dash
            && !about_rule(DASH_KEY, &before.diagnostics));
    if quotes_stay && dash_stays {
        return Ok(text.to_owned());
    }
    let changed = write_typography(text, typography, quotes_stay, dash_stays)?;
    let mut wanted = series.clone();
    wanted.typography = typography;
    // Messages about a rule that was set have to go, all others have to stay.
    let own = |d: &Diagnostic| {
        (!quotes_stay && is_rule(QUOTES_KEY, d)) || (!dash_stays && is_rule(DASH_KEY, d))
    };
    kept(&own, &before, &read_series(&changed), &wanted)?;
    Ok(changed)
}

/// Sets `kalender` in the text of a `reihe.yml` to `path`, relative to the series
/// folder; `None` or a blank path removes the field, so the Gregorian calendar applies.
/// Returns the new text; with the path the file already has, `text` unchanged.
///
/// # Errors
///
/// See [`SettingError`]; a path that could leave the series folder gives
/// [`SettingError::CalendarOutside`].
pub fn set_calendar(text: &str, path: Option<&str>) -> Result<String, SettingError> {
    let path = path.map(str::trim).filter(|p| !p.is_empty());
    let before = read_series(text);
    let series = readable(&before)?;
    let own = |d: &Diagnostic| d.field.as_deref() == Some(CALENDAR_KEY);
    if series.calendar.as_deref() == path && !before.diagnostics.iter().any(own) {
        return Ok(text.to_owned());
    }
    // A line break would start a new line of the file.
    if path.is_some_and(|p| p.contains(['\n', '\r'])) {
        return Err(SettingError::CalendarOutside);
    }
    let changed = write_scalar(text, CALENDAR_KEY, path.map(scalar).as_deref())?;
    let after = read_series(&changed);
    if after.diagnostics.iter().any(own) {
        return Err(SettingError::CalendarOutside);
    }
    let mut wanted = series.clone();
    wanted.calendar = path.map(str::to_owned);
    kept(&own, &before, &after, &wanted)?;
    Ok(changed)
}

/// The series of a file that can be changed.
fn readable(read: &Read<Series>) -> Result<&Series, SettingError> {
    if read.diagnostics.iter().any(crate::is_unreadable) {
        return Err(SettingError::Unreadable);
    }
    read.value.as_ref().ok_or(SettingError::Incomplete)
}

/// Whether a message is about the rule `rule` of the typography.
fn is_rule(rule: &str, diagnostic: &Diagnostic) -> bool {
    diagnostic
        .field
        .as_deref()
        .and_then(|field| field.strip_prefix(TYPOGRAPHY_KEY))
        .and_then(|rest| rest.strip_prefix('.'))
        == Some(rule)
}

/// Whether a message is about the rule `rule` of the typography.
fn about_rule(rule: &str, diagnostics: &[Diagnostic]) -> bool {
    diagnostics.iter().any(|d| is_rule(rule, d))
}

/// The value behind a key and the comment behind the value, both trimmed. A `#` inside
/// quotes belongs to the value. `None` if a quoted value does not end on the line or
/// something else than a comment follows it.
fn value_and_comment(rest: &str) -> Option<(&str, &str)> {
    let rest = rest.trim();
    let Some(quote) = rest.chars().next().filter(|c| matches!(c, '\'' | '"')) else {
        return Some(split_comment(rest));
    };
    let mut chars = rest.char_indices().skip(1).peekable();
    let mut end = None;
    while let Some((at, c)) = chars.next() {
        if quote == '"' && c == '\\' {
            chars.next();
        } else if c == quote {
            // Two single quotes in a row are one quote of the value.
            if quote == '\'' && chars.peek().is_some_and(|(_, next)| *next == '\'') {
                chars.next();
            } else {
                end = Some(at + c.len_utf8());
                break;
            }
        }
    }
    let end = end?;
    let after = &rest[end..];
    let comment = after.trim_start();
    if !comment.is_empty() && (comment.len() == after.len() || !comment.starts_with('#')) {
        return None;
    }
    Some((&rest[..end], comment))
}

/// Whether the file reads after the change as `wanted`, without a message about what was
/// set (`own`) and with every other message from before.
fn kept(
    own: &dyn Fn(&Diagnostic) -> bool,
    before: &Read<Series>,
    after: &Read<Series>,
    wanted: &Series,
) -> Result<(), SettingError> {
    // Lines move when a line comes or goes, so they are not compared.
    let others = |read: &Read<Series>| -> Vec<(Severity, Option<String>, String)> {
        read.diagnostics
            .iter()
            .filter(|d| !own(d))
            .map(|d| (d.severity, d.field.clone(), d.message.clone()))
            .collect()
    };
    if after.diagnostics.iter().any(own)
        || others(before) != others(after)
        || after.value.as_ref() != Some(wanted)
    {
        return Err(SettingError::NotKept);
    }
    Ok(())
}

/// A path as a YAML value: plain where that reads as the same text, else in single
/// quotes.
fn scalar(path: &str) -> String {
    let plain = path
        .chars()
        .all(|c| c.is_alphanumeric() || matches!(c, '/' | '.' | '_' | '-' | ' '))
        && path.chars().next().is_some_and(char::is_alphanumeric)
        && path.chars().any(char::is_alphabetic)
        && path.contains(['/', '.']);
    if plain {
        path.to_owned()
    } else {
        format!("'{}'", path.replace('\'', "''"))
    }
}

/// Whether a value starts in a way that goes on over lines or is no plain scalar.
fn unusual_start(written: &str) -> bool {
    written.starts_with(['|', '>', '[', '{', '&', '*', '!'])
}

/// Whether the line after `index` continues the value of the line at `index`, which is
/// indented by `indent` characters.
fn continued(lines: &[&str], index: usize, indent: usize) -> bool {
    lines.get(index + 1).is_some_and(|next| {
        !next.trim().is_empty() && !next.trim_start().starts_with('#') && indent_of(next) > indent
    })
}

/// How many blanks a line starts with.
fn indent_of(line: &str) -> usize {
    line.len() - line.trim_start_matches(' ').len()
}

/// Sets the line `key: value` at the left edge of `text`, removes it with `None`, or
/// appends it if there is none.
fn write_scalar(
    text: &str,
    key: &'static str,
    value: Option<&str>,
) -> Result<String, SettingError> {
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let mut found = lines
        .iter()
        .enumerate()
        .filter_map(|(i, line)| Some((i, after_key(line, key)?)));
    let first = found.next();
    if found.next().is_some() {
        return Err(SettingError::Unusual(key));
    }
    let Some((index, rest)) = first else {
        let Some(value) = value else {
            return Ok(text.to_owned());
        };
        let mut out = with_line_end(text);
        out.push_str(&format!("{key}: {value}\n"));
        return Ok(out);
    };
    let Some((written, comment)) = value_and_comment(rest) else {
        return Err(SettingError::Unusual(key));
    };
    if continued(&lines, index, 0) || unusual_start(written) {
        return Err(SettingError::Unusual(key));
    }
    let mut out = String::with_capacity(text.len() + 64);
    lines[..index].iter().for_each(|line| out.push_str(line));
    if let Some(value) = value {
        out.push_str(&line_of(
            "",
            key,
            value,
            comment,
            lines[index].ends_with('\n'),
        ));
    }
    lines[index + 1..]
        .iter()
        .for_each(|line| out.push_str(line));
    Ok(out)
}

/// `text` with a line end after its last line.
fn with_line_end(text: &str) -> String {
    let mut out = text.to_owned();
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    out
}

/// One line `key: value`, with the comment that stood behind the old value.
fn line_of(indent: &str, key: &str, value: &str, comment: &str, line_end: bool) -> String {
    let mut line = format!("{indent}{key}: {value}");
    if !comment.is_empty() {
        line.push(' ');
        line.push_str(comment);
    }
    if line_end {
        line.push('\n');
    }
    line
}

fn quotes_name(quotes: Quotes) -> &'static str {
    match quotes {
        Quotes::Off => "aus",
        Quotes::German => "deutsch",
        Quotes::French => "franzoesisch",
        Quotes::Swiss => "schweizerisch",
    }
}

fn dash_name(dash: Dash) -> &'static str {
    match dash {
        Dash::Off => "aus",
        Dash::EnDash => "halbgeviert",
        Dash::EmDash => "geviert",
    }
}

/// Sets the two rules in the block `typografie:` of `text`, or appends the block.
fn write_typography(
    text: &str,
    typography: Typography,
    quotes_stay: bool,
    dash_stays: bool,
) -> Result<String, SettingError> {
    // Key, name of the value, whether it is `aus`, whether its line stays as written.
    let rules = [
        (
            QUOTES_KEY,
            quotes_name(typography.quotes),
            typography.quotes == Quotes::Off,
            quotes_stay,
        ),
        (
            DASH_KEY,
            dash_name(typography.dash),
            typography.dash == Dash::Off,
            dash_stays,
        ),
    ];
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let mut found = lines
        .iter()
        .enumerate()
        .filter_map(|(i, line)| Some((i, after_key(line, TYPOGRAPHY_KEY)?)));
    let first = found.next();
    if found.next().is_some() {
        return Err(SettingError::Unusual(TYPOGRAPHY_KEY));
    }
    let Some((head, rest)) = first else {
        let mut out = with_line_end(text);
        out.push_str(&format!("{TYPOGRAPHY_KEY}:\n"));
        for (key, name, off, _) in rules {
            if !off {
                out.push_str(&format!("  {key}: {name}\n"));
            }
        }
        return Ok(out);
    };
    // A value behind the key (braces, `~`, a text) is no block of lines.
    if !split_comment(rest).0.is_empty() {
        return Err(SettingError::Unusual(TYPOGRAPHY_KEY));
    }
    // The lines of the block: indented ones, with blank lines and comments between.
    let fields: Vec<usize> = (head + 1..lines.len())
        .take_while(|&i| {
            let line = lines[i];
            line.trim().is_empty() || line.starts_with(' ') || line.starts_with('#')
        })
        .filter(|&i| {
            let line = lines[i];
            line.starts_with(' ') && !line.trim().is_empty() && !line.trim_start().starts_with('#')
        })
        .collect();
    let indent = fields.first().map_or(2, |&i| indent_of(lines[i]));
    let indent_text = " ".repeat(indent);
    let mut replaced: Vec<(usize, String)> = Vec::new();
    let mut added: Vec<String> = Vec::new();
    for (key, name, off, stays) in rules {
        let mut places = fields.iter().filter_map(|&i| {
            let line = lines[i];
            (indent_of(line) == indent)
                .then(|| after_key(&line[indent..], key))
                .flatten()
                .map(|rest| (i, rest))
        });
        let place = places.next();
        if places.next().is_some() {
            return Err(SettingError::Unusual(TYPOGRAPHY_KEY));
        }
        match place {
            Some(_) if stays => {}
            Some((i, rest)) => {
                let Some((written, comment)) = value_and_comment(rest) else {
                    return Err(SettingError::Unusual(TYPOGRAPHY_KEY));
                };
                if continued(&lines, i, indent) || unusual_start(written) {
                    return Err(SettingError::Unusual(TYPOGRAPHY_KEY));
                }
                replaced.push((
                    i,
                    line_of(&indent_text, key, name, comment, lines[i].ends_with('\n')),
                ));
            }
            None if !off && !stays => added.push(format!("{indent_text}{key}: {name}\n")),
            None => {}
        }
    }
    // New lines follow the last line of the block, or the key if the block is empty.
    let last = fields.last().copied().unwrap_or(head);
    let mut out = String::with_capacity(text.len() + 96);
    for (i, line) in lines.iter().enumerate() {
        match replaced.iter().find(|(at, _)| *at == i) {
            Some((_, new)) => out.push_str(new),
            None => out.push_str(line),
        }
        if i == last && !added.is_empty() {
            if !out.ends_with('\n') {
                out.push('\n');
            }
            added.iter().for_each(|line| out.push_str(line));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::{SettingError, set_calendar, set_typography, set_typography_rules};
    use crate::series::{Dash, Quotes, Typography, read_series};

    const FULL: &str = "# Reihe\ntitel: Muschelhafen\nkalender: almanach/zeit/kalender.md # eigener\ntypografie:\n  # wie im Verlag\n  anfuehrungszeichen: deutsch # Gänsefüßchen\n  gedankenstrich: halbgeviert\ntagesziel_woerter: 1000\n";

    fn typography(quotes: Quotes, dash: Dash) -> Typography {
        Typography { quotes, dash }
    }

    #[test]
    fn changes_only_the_lines_of_the_rules() {
        let changed = set_typography(FULL, typography(Quotes::French, Dash::Off)).expect("set");
        assert_eq!(
            changed,
            "# Reihe\ntitel: Muschelhafen\nkalender: almanach/zeit/kalender.md # eigener\ntypografie:\n  # wie im Verlag\n  anfuehrungszeichen: franzoesisch # Gänsefüßchen\n  gedankenstrich: aus\ntagesziel_woerter: 1000\n"
        );
    }

    #[test]
    fn same_typography_leaves_the_text() {
        let same = set_typography(FULL, typography(Quotes::German, Dash::EnDash)).expect("set");
        assert_eq!(same, FULL);
        let none = set_typography("titel: A\n", Typography::default()).expect("set");
        assert_eq!(none, "titel: A\n");
    }

    #[test]
    fn appends_the_block_without_rules_that_are_off() {
        let changed =
            set_typography("titel: A", typography(Quotes::Swiss, Dash::Off)).expect("set");
        assert_eq!(
            changed,
            "titel: A\ntypografie:\n  anfuehrungszeichen: schweizerisch\n"
        );
    }

    #[test]
    fn adds_a_missing_rule_to_the_block() {
        let text =
            "titel: A\ntypografie:\n    gedankenstrich: geviert\n\n# Ziel\ntagesziel_woerter: 5\n";
        let changed = set_typography(text, typography(Quotes::German, Dash::EmDash)).expect("set");
        assert_eq!(
            changed,
            "titel: A\ntypografie:\n    gedankenstrich: geviert\n    anfuehrungszeichen: deutsch\n\n# Ziel\ntagesziel_woerter: 5\n"
        );
    }

    #[test]
    fn fills_an_empty_block_and_one_at_the_end_without_line_end() {
        let changed = set_typography(
            "titel: A\ntypografie:\nsprache: de\n",
            typography(Quotes::German, Dash::Off),
        )
        .expect("set");
        assert_eq!(
            changed,
            "titel: A\ntypografie:\n  anfuehrungszeichen: deutsch\nsprache: de\n"
        );
        let changed = set_typography(
            "titel: A\ntypografie:\n  gedankenstrich: geviert",
            typography(Quotes::German, Dash::EmDash),
        )
        .expect("set");
        assert_eq!(
            changed,
            "titel: A\ntypografie:\n  gedankenstrich: geviert\n  anfuehrungszeichen: deutsch\n"
        );
    }

    #[test]
    fn replaces_an_unknown_value() {
        let text = "titel: A\ntypografie:\n  anfuehrungszeichen: englisch\n";
        let changed = set_typography(text, Typography::default()).expect("set");
        assert_eq!(
            changed,
            "titel: A\ntypografie:\n  anfuehrungszeichen: aus\n"
        );
        assert!(read_series(&changed).diagnostics.is_empty());
    }

    #[test]
    fn refuses_typography_it_cannot_change_line_by_line() {
        let wanted = typography(Quotes::German, Dash::EnDash);
        for text in [
            "titel: A\ntypografie: {anfuehrungszeichen: aus}\n",
            "titel: A\ntypografie: ~\n",
            "titel: A\ntypografie:\n  anfuehrungszeichen: >\n    aus\n",
        ] {
            assert_eq!(
                set_typography(text, wanted),
                Err(SettingError::Unusual("typografie")),
                "{text}"
            );
        }
    }

    #[test]
    fn refuses_a_file_that_is_no_series() {
        assert_eq!(
            set_typography("titel: [\n", Typography::default()),
            Err(SettingError::Unreadable)
        );
        assert_eq!(
            set_typography("sprache: de\n", typography(Quotes::German, Dash::Off)),
            Err(SettingError::Incomplete)
        );
        assert_eq!(
            set_calendar("sprache: de\n", Some("a/k.md")),
            Err(SettingError::Incomplete)
        );
    }

    #[test]
    fn keeps_other_messages_of_the_file() {
        let text = "titel: A\nfarbe: rot\ntypografie:\n  gedankenstrich: lang\n";
        let changed = set_typography(text, typography(Quotes::Off, Dash::EnDash)).expect("set");
        assert_eq!(
            changed,
            "titel: A\nfarbe: rot\ntypografie:\n  gedankenstrich: halbgeviert\n"
        );
    }

    #[test]
    fn a_rule_that_keeps_its_value_keeps_its_line() {
        let text = "titel: A\ntypografie:\n  anfuehrungszeichen: \"deutsch\"\n  gedankenstrich:   geviert     # lang\n";
        let changed = set_typography(text, typography(Quotes::French, Dash::EmDash)).expect("set");
        assert_eq!(
            changed,
            "titel: A\ntypografie:\n  anfuehrungszeichen: franzoesisch\n  gedankenstrich:   geviert     # lang\n"
        );
        let changed = set_typography(text, typography(Quotes::German, Dash::EnDash)).expect("set");
        assert_eq!(
            changed,
            "titel: A\ntypografie:\n  anfuehrungszeichen: \"deutsch\"\n  gedankenstrich: halbgeviert # lang\n"
        );
    }

    #[test]
    fn a_rule_that_is_not_set_keeps_its_line_whatever_it_says() {
        let text = "titel: A\ntypografie:\n  gedankenstrich: lang\n";
        let changed = set_typography_rules(text, Some(Quotes::German), None).expect("set");
        assert_eq!(
            changed,
            "titel: A\ntypografie:\n  gedankenstrich: lang\n  anfuehrungszeichen: deutsch\n"
        );
        assert_eq!(
            set_typography_rules(text, None, None).expect("nothing"),
            text
        );
        assert_eq!(
            set_typography_rules(text, Some(Quotes::Off), None).expect("same"),
            text
        );
        let changed = set_typography_rules(&changed, None, Some(Dash::EmDash)).expect("set");
        assert_eq!(
            changed,
            "titel: A\ntypografie:\n  gedankenstrich: geviert\n  anfuehrungszeichen: deutsch\n"
        );
        // Setting both replaces the unknown value, also with `aus`.
        let changed = set_typography(text, typography(Quotes::German, Dash::Off)).expect("set");
        assert_eq!(
            changed,
            "titel: A\ntypografie:\n  gedankenstrich: aus\n  anfuehrungszeichen: deutsch\n"
        );
    }

    #[test]
    fn other_fields_of_the_block_keep_their_messages() {
        let text = "titel: A\ntypografie:\n  farbe: rot\n  anfuehrungszeichen: deutsch\n";
        let changed = set_typography(text, typography(Quotes::French, Dash::Off)).expect("set");
        assert_eq!(
            changed,
            "titel: A\ntypografie:\n  farbe: rot\n  anfuehrungszeichen: franzoesisch\n"
        );
    }

    #[test]
    fn a_hash_in_quotes_is_no_comment() {
        let text = "titel: A\nkalender: 'zeit/a #b.md' # alt\n";
        let changed = set_calendar(text, Some("zeit/k.md")).expect("set");
        assert_eq!(changed, "titel: A\nkalender: zeit/k.md # alt\n");
        let text = "titel: A\nkalender: \"zeit/a \\\" #b.md\"\n";
        let changed = set_calendar(text, Some("zeit/k.md")).expect("set");
        assert_eq!(changed, "titel: A\nkalender: zeit/k.md\n");
        let text = "titel: A\ntypografie:\n  anfuehrungszeichen: 'deutsch' # so 'ne Sache\n";
        let changed = set_typography(text, typography(Quotes::Swiss, Dash::Off)).expect("set");
        assert_eq!(
            changed,
            "titel: A\ntypografie:\n  anfuehrungszeichen: schweizerisch # so 'ne Sache\n"
        );
    }

    #[test]
    fn sets_replaces_and_removes_the_calendar() {
        let changed = set_calendar(FULL, Some(" almanach/zeit/neu.md ")).expect("set");
        assert_eq!(changed, FULL.replace("kalender.md", "neu.md"));
        let removed = set_calendar(FULL, None).expect("remove");
        assert_eq!(
            removed,
            FULL.replace("kalender: almanach/zeit/kalender.md # eigener\n", "")
        );
        assert_eq!(set_calendar(FULL, Some("  ")).expect("blank"), removed);
        let added = set_calendar("titel: A", Some("almanach/zeit/kalender.md")).expect("add");
        assert_eq!(added, "titel: A\nkalender: almanach/zeit/kalender.md\n");
        assert_eq!(
            set_calendar("titel: A\n", None).expect("nothing"),
            "titel: A\n"
        );
        assert_eq!(
            set_calendar(FULL, Some("almanach/zeit/kalender.md")).expect("same"),
            FULL
        );
    }

    #[test]
    fn quotes_a_calendar_path_that_is_no_plain_text() {
        for path in [
            "zeit/Bernadette's Kalender.md",
            "1.5",
            "true",
            "zeit/a #b.md",
            "-a/b.md",
        ] {
            let changed = set_calendar("titel: A\n", Some(path)).expect(path);
            let read = read_series(&changed);
            assert!(
                read.diagnostics.is_empty(),
                "{path}: {:?}",
                read.diagnostics
            );
            assert_eq!(read.value.expect("series").calendar.as_deref(), Some(path));
        }
        assert_eq!(
            set_calendar("titel: A\n", Some("zeit/Jahr 1488.md")).expect("plain"),
            "titel: A\nkalender: zeit/Jahr 1488.md\n"
        );
    }

    #[test]
    fn refuses_a_calendar_outside_the_series() {
        for path in [
            "/etc/kalender.md",
            "../kalender.md",
            "~/kalender.md",
            "a\\b.md",
            "a\nb: c",
        ] {
            assert_eq!(
                set_calendar("titel: A\n", Some(path)),
                Err(SettingError::CalendarOutside),
                "{path}"
            );
        }
    }

    #[test]
    fn removes_a_calendar_line_the_core_refused() {
        // Such a line reads as no calendar; removing it is what the app offers.
        let changed =
            set_calendar("titel: A\nkalender: ../andere/kalender.md\n", None).expect("remove");
        assert_eq!(changed, "titel: A\n");
        assert_eq!(
            set_calendar("titel: A\n", None).expect("none"),
            "titel: A\n"
        );
    }

    #[test]
    fn refuses_a_calendar_it_cannot_change_in_one_line() {
        for text in [
            "titel: A\nkalender: a.md\nkalender: b.md\n",
            "titel: A\nkalender: >\n  a.md\n",
            "titel: A\nkalender:\n  a.md\n",
        ] {
            assert_eq!(
                set_calendar(text, Some("zeit/k.md")),
                Err(SettingError::Unusual("kalender")),
                "{text}"
            );
        }
    }
}
