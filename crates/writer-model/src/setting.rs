//! Sets the settings a series keeps in its `reihe.yml`: the typography rules
//! (`typografie`), the calendar file (`kalender`), the words that alone are never a
//! name (`erwaehnungen.ausnahmen`) and the words never offered as a new name
//! (`erwaehnungen.ignoriert`).
//!
//! Only the lines of the changed fields change; everything else stays as it was,
//! character by character. Every change is read back: if anything but the setting would
//! read differently, the text is left alone and [`SettingError::NotKept`] says so. The
//! text uses `\n` as line ending; nothing here reads or writes files.

use std::fmt;

use crate::diagnostic::{Diagnostic, Read};
use crate::goal::{
    after_key, continued, indent_of, line_of, read_back, set_line, split_comment, unusual_start,
    value_and_comment, with_line_end,
};
use crate::mention::{MAX_MENTION_WORDS, MentionRules};
use crate::series::{
    DASH_KEY, DASHES, Dash, QUOTES, QUOTES_KEY, Quotes, Series, Typography, read_series,
};
use crate::style::{word_key, word_len};
use crate::yaml;

/// `typografie`, the key of the typography rules.
pub const TYPOGRAPHY_KEY: &str = "typografie";
/// `kalender`, the key of the calendar file.
pub const CALENDAR_KEY: &str = "kalender";
/// `erwaehnungen`, the key of the rules for names.
pub const MENTIONS_KEY: &str = "erwaehnungen";
/// `ausnahmen` in `erwaehnungen`, the words that alone are never a name.
const EXCEPTIONS_KEY: &str = "ausnahmen";
/// `ignoriert` in `erwaehnungen`, the words never offered as a new name.
const IGNORED_KEY: &str = "ignoriert";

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
    /// A name on the path of the calendar has a character `reihe.yml` does not take
    /// there, or the path starts or ends with a blank.
    CalendarName,
    /// The change would have changed more than the setting, or not given it the wanted
    /// value.
    NotKept,
    /// What should go in a list of `erwaehnungen` is not a single word.
    NotAWord,
    /// The list of `erwaehnungen` named has as many words as are read already.
    TooManyWords(&'static str),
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
            Self::CalendarName => f.write_str(
                "Writer nimmt diesen Namen nicht als Kalender an: Datei und Ordner auf dem Weg dürfen kein „:“ und kein „\\“ enthalten und keine unsichtbaren Zeichen, der Pfad darf nicht mit „~“ beginnen und nicht mit einem Leerzeichen beginnen oder enden. Bitte die Datei umbenennen.",
            ),
            Self::NotKept => f.write_str(
                "Die Änderung ließe sich nicht so speichern, dass die übrige Datei gleich bleibt. Bitte den Wert von Hand in der Datei eintragen.",
            ),
            Self::NotAWord => f.write_str(
                "Ignorieren lässt sich nur ein einzelnes Wort aus Buchstaben und Ziffern.",
            ),
            Self::TooManyWords(key) => write!(
                f,
                "Die Liste `{key}` hat schon {MAX_MENTION_WORDS} Wörter, mehr liest Writer nicht. Bitte zuerst ein Wort daraus entfernen."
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
/// folder; `None` or a path of blanks only removes the field, so the Gregorian calendar applies.
/// Returns the new text; with the path the file already has, `text` unchanged.
///
/// # Errors
///
/// See [`SettingError`]; a path that could leave the series folder gives
/// [`SettingError::CalendarOutside`], a path the reader would refuse or read as another
/// one [`SettingError::CalendarName`].
pub fn set_calendar(text: &str, path: Option<&str>) -> Result<String, SettingError> {
    let path = path.filter(|p| !p.trim().is_empty());
    if let Some(refusal) = path.and_then(calendar_refusal) {
        return Err(refusal);
    }
    let before = read_series(text);
    let series = readable(&before)?;
    let own = |d: &Diagnostic| d.field.as_deref() == Some(CALENDAR_KEY);
    if series.calendar.as_deref() == path && !before.diagnostics.iter().any(own) {
        return Ok(text.to_owned());
    }
    let changed = set_line(text, CALENDAR_KEY, path.map(scalar).as_deref())
        .ok_or(SettingError::Unusual(CALENDAR_KEY))?;
    // A message about `kalender` after the change (the field twice, say) is `NotKept`.
    let after = read_series(&changed);
    let mut wanted = series.clone();
    wanted.calendar = path.map(str::to_owned);
    kept(&own, &before, &after, &wanted)?;
    Ok(changed)
}

/// Adds `word` to `erwaehnungen.ausnahmen` in the text of a `reihe.yml`, so that it alone
/// never counts as a name, neither of an entry nor as a new one. Returns the new text;
/// if the list has the word already (in any case), `text` unchanged.
///
/// Without `erwaehnungen` the block is appended, without `ausnahmen` the field is added to
/// it as `[wort]`. A list in brackets gets `, wort` before its `]`, a list of lines a line
/// `- wort` with the indentation of the last item, a single word becomes `[alt, wort]`.
///
/// # Errors
///
/// See [`SettingError`]; [`SettingError::NotAWord`] if `word` is not a single word.
pub fn add_mention_exception(text: &str, word: &str) -> Result<String, SettingError> {
    add_mention_word(text, word, EXCEPTIONS_KEY, |rules| &mut rules.exceptions)
}

/// Adds `word` to `erwaehnungen.ignoriert` in the text of a `reihe.yml`, so that it is
/// never offered as a new name; as a mention of an entry it still counts, and
/// `ausnahmen` stays as it is. Returns the new text; if the list has the word already
/// (in any case), `text` unchanged. "Ignorieren" at a new name.
///
/// The list is written like `ausnahmen`, see [`add_mention_exception`].
///
/// # Errors
///
/// See [`SettingError`]; [`SettingError::NotAWord`] if `word` is not a single word.
pub fn add_ignored_name(text: &str, word: &str) -> Result<String, SettingError> {
    add_mention_word(text, word, IGNORED_KEY, |rules| &mut rules.ignored)
}

/// Adds `word` to the list `field` of `erwaehnungen`; `list` is that list as read.
fn add_mention_word(
    text: &str,
    word: &str,
    field: &'static str,
    list: fn(&mut MentionRules) -> &mut Vec<String>,
) -> Result<String, SettingError> {
    let word = word.trim();
    if word.is_empty() || word_len(word) != word.len() {
        return Err(SettingError::NotAWord);
    }
    let before = read_series(text);
    let series = readable(&before)?;
    let key = word_key(word);
    let mut wanted = series.clone();
    let words = list(&mut wanted.mentions);
    if words.contains(&key) {
        return Ok(text.to_owned());
    }
    if words.len() >= MAX_MENTION_WORDS {
        return Err(SettingError::TooManyWords(field));
    }
    words.push(key);
    let changed = write_word(text, field, &plain_word(word))?;
    // Every message stays as it was, and no new one comes (more words than are read).
    kept(&|_| false, &before, &read_series(&changed), &wanted)?;
    Ok(changed)
}

/// A single word as a YAML value: in single quotes if YAML would read it as something
/// else than text.
fn plain_word(word: &str) -> String {
    let special = ["y", "n", "yes", "no", "true", "false", "on", "off", "null"];
    if special.contains(&word.to_lowercase().as_str()) || word.chars().all(|c| c.is_ascii_digit()) {
        format!("'{word}'")
    } else {
        word.to_owned()
    }
}

/// Adds the YAML value `value` to the list `field` in the block `erwaehnungen:` of `text`,
/// or adds the field or the block.
fn write_word(text: &str, field: &'static str, value: &str) -> Result<String, SettingError> {
    let unusual = SettingError::Unusual(MENTIONS_KEY);
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let mut found = lines
        .iter()
        .enumerate()
        .filter_map(|(i, line)| Some((i, after_key(line, MENTIONS_KEY)?)));
    let first = found.next();
    if found.next().is_some() {
        return Err(unusual);
    }
    let Some((head, rest)) = first else {
        let mut out = with_line_end(text);
        out.push_str(&format!("{MENTIONS_KEY}:\n  {field}: [{value}]\n"));
        return Ok(out);
    };
    // A value behind the key (braces, `~`, a text) is no block of lines.
    if !split_comment(rest).0.is_empty() {
        return Err(unusual);
    }
    let block: Vec<usize> = (head + 1..lines.len())
        .take_while(|&i| {
            let line = lines[i];
            line.trim().is_empty() || line.starts_with(' ') || line.starts_with('#')
        })
        .collect();
    let fields: Vec<usize> = block
        .iter()
        .copied()
        .filter(|&i| {
            let line = lines[i];
            line.starts_with(' ') && !line.trim().is_empty() && !line.trim_start().starts_with('#')
        })
        .collect();
    let indent = fields.first().map_or(2, |&i| indent_of(lines[i]));
    let indent_text = " ".repeat(indent);
    let mut places = fields.iter().filter_map(|&i| {
        let line = lines[i];
        (indent_of(line) == indent)
            .then(|| after_key(&line[indent..], field))
            .flatten()
            .map(|rest| (i, rest))
    });
    let place = places.next();
    if places.next().is_some() {
        return Err(unusual);
    }
    // The line to replace or the line behind which a new one goes, and the new line.
    let (at, replace, line) = match place {
        None => {
            let last = fields.last().copied().unwrap_or(head);
            (last, false, format!("{indent_text}{field}: [{value}]\n"))
        }
        Some((i, rest)) => {
            let (written, comment) = value_and_comment(rest).ok_or(unusual.clone())?;
            let line_end = lines[i].ends_with('\n');
            if written.is_empty() {
                // The items as lines below the key, at its indentation or further in.
                let items: Vec<usize> = fields
                    .iter()
                    .copied()
                    .filter(|&j| j > i)
                    .take_while(|&j| {
                        let line = lines[j];
                        indent_of(line) > indent || line[indent..].starts_with("- ")
                    })
                    .collect();
                match items.last() {
                    Some(&last) => {
                        let item = lines[last];
                        let item_indent = indent_of(item);
                        if !item[item_indent..].starts_with("- ")
                            || items
                                .iter()
                                .any(|&j| !lines[j][indent_of(lines[j])..].starts_with("- "))
                        {
                            return Err(unusual);
                        }
                        (
                            last,
                            false,
                            format!("{}- {value}\n", " ".repeat(item_indent)),
                        )
                    }
                    None => (
                        i,
                        true,
                        line_of(
                            &indent_text,
                            field,
                            &format!("[{value}]"),
                            comment,
                            line_end,
                        ),
                    ),
                }
            } else {
                if continued(&lines, i, indent) {
                    return Err(unusual);
                }
                let list = if let Some(inner) = written.strip_prefix('[') {
                    let inner = inner.strip_suffix(']').ok_or(unusual.clone())?;
                    if inner.contains(['[', ']', '{', '}']) {
                        return Err(unusual);
                    }
                    if inner.trim().is_empty() {
                        format!("[{value}]")
                    } else {
                        format!("[{}, {value}]", inner.trim_end())
                    }
                } else if matches!(written, "~" | "null" | "Null" | "NULL") {
                    // An empty value, no word.
                    format!("[{value}]")
                } else if unusual_start(written) {
                    return Err(unusual);
                } else {
                    format!("[{written}, {value}]")
                };
                (
                    i,
                    true,
                    line_of(&indent_text, field, &list, comment, line_end),
                )
            }
        }
    };
    let mut out = String::with_capacity(text.len() + 32);
    for (i, old) in lines.iter().enumerate() {
        if i == at && replace {
            out.push_str(&line);
            continue;
        }
        out.push_str(old);
        if i == at {
            if !out.ends_with('\n') {
                out.push('\n');
            }
            out.push_str(&line);
        }
    }
    Ok(out)
}

/// Why `path` cannot be the calendar, by the rules the reader applies to `kalender`
/// (`series`), which also trims the path.
fn calendar_refusal(path: &str) -> Option<SettingError> {
    if path.starts_with('/')
        || path == "~"
        || path.starts_with("~/")
        || path.split('/').any(|part| part == "..")
    {
        return Some(SettingError::CalendarOutside);
    }
    // A line break would also start a new line of the file.
    let refused = path != path.trim()
        || path.starts_with('~')
        || path.contains(['\\', ':'])
        || path.chars().any(yaml::invisible);
    refused.then_some(SettingError::CalendarName)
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

/// Whether one of the messages is about the rule `rule` of the typography.
fn about_rule(rule: &str, diagnostics: &[Diagnostic]) -> bool {
    diagnostics.iter().any(|d| is_rule(rule, d))
}

/// Whether the file reads after the change as `wanted`, without a message about what was
/// set (`own`) and with every other message from before.
fn kept(
    own: &dyn Fn(&Diagnostic) -> bool,
    before: &Read<Series>,
    after: &Read<Series>,
    wanted: &Series,
) -> Result<(), SettingError> {
    if read_back(own, before, after, Some(wanted)) {
        Ok(())
    } else {
        Err(SettingError::NotKept)
    }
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

/// The name of a value in the table the reader uses (`series`).
fn name_of<T: PartialEq>(table: &[(&'static str, T)], value: &T) -> &'static str {
    table
        .iter()
        .find(|(_, v)| v == value)
        .map_or("aus", |(name, _)| name)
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
            name_of(QUOTES, &typography.quotes),
            typography.quotes == Quotes::Off,
            quotes_stay,
        ),
        (
            DASH_KEY,
            name_of(DASHES, &typography.dash),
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
    use super::{
        SettingError, add_ignored_name, add_mention_exception, set_calendar, set_typography,
        set_typography_rules,
    };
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
        let changed = set_calendar(FULL, Some("almanach/zeit/neu.md")).expect("set");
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
            "zeit/../../kalender.md",
        ] {
            assert_eq!(
                set_calendar("titel: A\n", Some(path)),
                Err(SettingError::CalendarOutside),
                "{path}"
            );
        }
    }

    #[test]
    fn refuses_a_calendar_name_the_reader_would_not_take() {
        // The reader trims the path, refuses these characters and would read
        // " k.md" as another file than the one chosen.
        for path in [
            "a\\b.md",
            "a:b.md",
            "a\nb: c",
            "~kalender.md",
            " k.md",
            "zeit/k.md ",
            "ka\u{200b}lender.md",
            "\u{202e}dm.k.md",
            "k\u{00ad}.md",
        ] {
            assert_eq!(
                set_calendar("titel: A\n", Some(path)),
                Err(SettingError::CalendarName),
                "{path:?}"
            );
        }
        for path in ["zeit/~kalender.md", "zeit/ k.md", "zeit/Jahr 1488.md"] {
            let changed = set_calendar("titel: A\n", Some(path)).expect("set");
            let read = read_series(&changed);
            assert_eq!(read.value.expect("series").calendar.as_deref(), Some(path));
        }
    }

    #[test]
    fn refuses_a_change_that_would_not_read_back() {
        // The key in quotes is not found in its line, so the new line would be a second
        // `kalender`; text behind the end of the document is not read at all.
        for text in ["titel: A\n\"kalender\": a.md\n", "titel: A\n...\n"] {
            assert_eq!(
                set_calendar(text, Some("zeit/k.md")),
                Err(SettingError::NotKept),
                "{text:?}"
            );
        }
        for text in [
            "titel: A\n\"typografie\":\n  gedankenstrich: geviert\n",
            "titel: A\n...\n",
        ] {
            assert_eq!(
                set_typography(text, typography(Quotes::German, Dash::EnDash)),
                Err(SettingError::NotKept),
                "{text:?}"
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

    #[test]
    fn an_exception_is_added_in_every_way_the_list_is_written() {
        for (text, expected) in [
            (
                "titel: A\n",
                "titel: A\nerwaehnungen:\n  ausnahmen: [Markt]\n",
            ),
            (
                "titel: A",
                "titel: A\nerwaehnungen:\n  ausnahmen: [Markt]\n",
            ),
            (
                "titel: A\nerwaehnungen:\n    anreden: [Archivrat] # Ämter\nziel: 1\n",
                "titel: A\nerwaehnungen:\n    anreden: [Archivrat] # Ämter\n    ausnahmen: [Markt]\nziel: 1\n",
            ),
            (
                "titel: A\nerwaehnungen:\n  ausnahmen: [Stempel, Akte] # alt\n",
                "titel: A\nerwaehnungen:\n  ausnahmen: [Stempel, Akte, Markt] # alt\n",
            ),
            (
                "titel: A\nerwaehnungen:\n  ausnahmen: []\n",
                "titel: A\nerwaehnungen:\n  ausnahmen: [Markt]\n",
            ),
            (
                "titel: A\nerwaehnungen:\n  ausnahmen:\n    - Stempel\n    # zuletzt\n    - Akte\n  anreden: [Rat]\n",
                "titel: A\nerwaehnungen:\n  ausnahmen:\n    - Stempel\n    # zuletzt\n    - Akte\n    - Markt\n  anreden: [Rat]\n",
            ),
            (
                "titel: A\nerwaehnungen:\n  ausnahmen:\n  - Stempel\n",
                "titel: A\nerwaehnungen:\n  ausnahmen:\n  - Stempel\n  - Markt\n",
            ),
            (
                "titel: A\nerwaehnungen:\n  ausnahmen: Stempel\n",
                "titel: A\nerwaehnungen:\n  ausnahmen: [Stempel, Markt]\n",
            ),
            (
                "titel: A\nerwaehnungen:\n  ausnahmen:\nziel: 1\n",
                "titel: A\nerwaehnungen:\n  ausnahmen: [Markt]\nziel: 1\n",
            ),
            (
                "titel: A\nerwaehnungen:\n  ausnahmen: ~\n",
                "titel: A\nerwaehnungen:\n  ausnahmen: [Markt]\n",
            ),
            (
                "titel: A\nerwaehnungen:\n  ausnahmen: null # leer\n",
                "titel: A\nerwaehnungen:\n  ausnahmen: [Markt] # leer\n",
            ),
        ] {
            assert_eq!(
                add_mention_exception(text, "Markt").as_deref(),
                Ok(expected),
                "{text}"
            );
        }
    }

    #[test]
    fn a_full_list_of_exceptions_takes_no_more() {
        let words: Vec<String> = (0..super::MAX_MENTION_WORDS)
            .map(|n| format!("Wort{n}"))
            .collect();
        let text = format!(
            "titel: A\nerwaehnungen:\n  ausnahmen: [{}]\n",
            words.join(", ")
        );
        assert_eq!(
            add_mention_exception(&text, "Markt"),
            Err(SettingError::TooManyWords("ausnahmen"))
        );
    }

    #[test]
    fn an_ignored_name_is_added_in_every_way_the_list_is_written() {
        for (text, expected) in [
            (
                "titel: A\n",
                "titel: A\nerwaehnungen:\n  ignoriert: [Markt]\n",
            ),
            (
                "titel: A\nerwaehnungen:\n  ausnahmen: [Markt] # alt\nziel: 1\n",
                "titel: A\nerwaehnungen:\n  ausnahmen: [Markt] # alt\n  ignoriert: [Markt]\nziel: 1\n",
            ),
            (
                "titel: A\nerwaehnungen:\n  ignoriert: [Stempel, Akte] # alt\n  ausnahmen: [Rat]\n",
                "titel: A\nerwaehnungen:\n  ignoriert: [Stempel, Akte, Markt] # alt\n  ausnahmen: [Rat]\n",
            ),
            (
                "titel: A\nerwaehnungen:\n  ignoriert:\n    - Stempel\n    # zuletzt\n    - Akte\n  ausnahmen:\n    - Rat\n",
                "titel: A\nerwaehnungen:\n  ignoriert:\n    - Stempel\n    # zuletzt\n    - Akte\n    - Markt\n  ausnahmen:\n    - Rat\n",
            ),
            (
                "titel: A\nerwaehnungen:\n  ignoriert: Stempel\n",
                "titel: A\nerwaehnungen:\n  ignoriert: [Stempel, Markt]\n",
            ),
            (
                "titel: A\nerwaehnungen:\n  ignoriert: ~\n",
                "titel: A\nerwaehnungen:\n  ignoriert: [Markt]\n",
            ),
            (
                "titel: A",
                "titel: A\nerwaehnungen:\n  ignoriert: [Markt]\n",
            ),
            (
                "titel: A\nerwaehnungen:\n  ignoriert: []\n",
                "titel: A\nerwaehnungen:\n  ignoriert: [Markt]\n",
            ),
            (
                "titel: A\nerwaehnungen:\n  ignoriert:\n  - Stempel\n",
                "titel: A\nerwaehnungen:\n  ignoriert:\n  - Stempel\n  - Markt\n",
            ),
            (
                "titel: A\nerwaehnungen:\n  ignoriert:\nziel: 1\n",
                "titel: A\nerwaehnungen:\n  ignoriert: [Markt]\nziel: 1\n",
            ),
            (
                "titel: A\nerwaehnungen:\n  ignoriert: null # leer\n",
                "titel: A\nerwaehnungen:\n  ignoriert: [Markt] # leer\n",
            ),
        ] {
            assert_eq!(
                add_ignored_name(text, "Markt").as_deref(),
                Ok(expected),
                "{text}"
            );
        }
        // Twice is once, in any case.
        let text = "titel: A\nerwaehnungen:\n  ignoriert: [markt]\n";
        assert_eq!(add_ignored_name(text, "Markt").as_deref(), Ok(text));
        assert_eq!(
            add_ignored_name("titel: A\n", "zwei Worte"),
            Err(SettingError::NotAWord)
        );
    }

    #[test]
    fn a_full_list_of_ignored_names_takes_no_more() {
        let words: Vec<String> = (0..super::MAX_MENTION_WORDS)
            .map(|n| format!("Wort{n}"))
            .collect();
        let text = format!(
            "titel: A\nerwaehnungen:\n  ignoriert: [{}]\n",
            words.join(", ")
        );
        assert_eq!(
            add_ignored_name(&text, "Markt"),
            Err(SettingError::TooManyWords("ignoriert"))
        );
        assert!(
            SettingError::TooManyWords("ignoriert")
                .to_string()
                .contains("`ignoriert`")
        );
    }

    #[test]
    fn a_known_exception_leaves_the_text() {
        let text = "titel: A\nerwaehnungen:\n  ausnahmen: [markt]\n";
        assert_eq!(add_mention_exception(text, "Markt").as_deref(), Ok(text));
    }

    #[test]
    fn odd_lists_and_words_are_refused() {
        for text in [
            "titel: A\nerwaehnungen: {ausnahmen: [Stempel]}\n",
            "titel: A\nerwaehnungen:\n  ausnahmen: [Stempel,\n    Akte]\n",
            "titel: A\nerwaehnungen:\n  ausnahmen: |\n    Stempel\n",
        ] {
            assert_eq!(
                add_mention_exception(text, "Markt"),
                Err(SettingError::Unusual("erwaehnungen")),
                "{text}"
            );
        }
        assert_eq!(
            add_mention_exception("titel: A\n", "zwei Worte"),
            Err(SettingError::NotAWord)
        );
        assert_eq!(
            add_mention_exception("titel: A\n", " "),
            Err(SettingError::NotAWord)
        );
        assert_eq!(
            add_mention_exception("erwaehnungen:\n  ausnahmen: [A]\n", "Markt"),
            Err(SettingError::Incomplete)
        );
    }

    #[test]
    fn a_word_yaml_reads_otherwise_is_quoted() {
        assert_eq!(
            add_mention_exception("titel: A\n", "Yes").as_deref(),
            Ok("titel: A\nerwaehnungen:\n  ausnahmen: ['Yes']\n")
        );
    }
}
