//! Sets the word goals in `reihe.yml` (`tagesziel_woerter`) and `band.yml`
//! (`ziel_woerter`).
//!
//! Only the one line of the field changes; everything else stays as it was, character by
//! character. Every change is read back: if anything but the goal would read differently,
//! the text is left alone and [`GoalError::NotKept`] says so. The text uses `\n` as line
//! ending; nothing here reads or writes files.

use std::fmt;

use crate::book::read_book;
use crate::diagnostic::{Diagnostic, Read, Severity};
use crate::series::read_series;

/// `tagesziel_woerter` in `reihe.yml`.
pub const DAILY_GOAL_KEY: &str = "tagesziel_woerter";
/// `ziel_woerter` in `band.yml`.
pub const BOOK_GOAL_KEY: &str = "ziel_woerter";

/// Why a goal was not set. The text stays unchanged then.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GoalError {
    /// The YAML of the file cannot be read at all.
    Unreadable,
    /// The field is written in a way this module does not change, e.g. twice or with a
    /// value over several lines.
    Unusual(&'static str),
    /// The change would have changed more than the goal, or not given it the wanted
    /// value.
    NotKept,
}

impl fmt::Display for GoalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreadable => f.write_str(
                "Die Datei ist kein lesbares YAML. Writer ändert sie nicht; bitte zuerst von Hand in Ordnung bringen.",
            ),
            Self::Unusual(key) => write!(
                f,
                "Das Feld `{key}` ist so geschrieben, dass Writer es nicht ändern kann. Bitte den Wert von Hand in der Datei eintragen."
            ),
            Self::NotKept => f.write_str(
                "Die Änderung ließe sich nicht so speichern, dass die übrige Datei gleich bleibt. Bitte den Wert von Hand in der Datei eintragen.",
            ),
        }
    }
}

impl std::error::Error for GoalError {}

/// Sets `tagesziel_woerter` in the text of a `reihe.yml`, or removes it with `None`.
/// Returns the new text; with the value the field already has, `text` unchanged.
///
/// # Errors
///
/// See [`GoalError`].
pub fn set_daily_word_goal(text: &str, goal: Option<u64>) -> Result<String, GoalError> {
    let before = read_series(text);
    if before.value.as_ref().map(|s| s.daily_word_goal) == Some(goal)
        && !about(DAILY_GOAL_KEY, &before.diagnostics)
    {
        return Ok(text.to_owned());
    }
    let changed = set_count(text, DAILY_GOAL_KEY, goal, &before.diagnostics)?;
    let after = read_series(&changed);
    let wanted = before.value.clone().map(|mut series| {
        series.daily_word_goal = goal;
        series
    });
    kept(DAILY_GOAL_KEY, &before, &after, wanted.as_ref())?;
    Ok(changed)
}

/// Sets `ziel_woerter` in the text of a `band.yml`, or removes it with `None`. Returns
/// the new text; with the value the field already has, `text` unchanged.
///
/// # Errors
///
/// See [`GoalError`].
pub fn set_book_word_goal(text: &str, goal: Option<u64>) -> Result<String, GoalError> {
    let before = read_book(text);
    if before.value.as_ref().map(|b| b.word_goal) == Some(goal)
        && !about(BOOK_GOAL_KEY, &before.diagnostics)
    {
        return Ok(text.to_owned());
    }
    let changed = set_count(text, BOOK_GOAL_KEY, goal, &before.diagnostics)?;
    let after = read_book(&changed);
    let wanted = before.value.clone().map(|mut book| {
        book.word_goal = goal;
        book
    });
    kept(BOOK_GOAL_KEY, &before, &after, wanted.as_ref())?;
    Ok(changed)
}

/// Whether a message is about the field `key`.
fn about(key: &str, diagnostics: &[Diagnostic]) -> bool {
    diagnostics.iter().any(|d| d.field.as_deref() == Some(key))
}

/// Whether the file reads after the change as before, but for the goal.
fn kept<T: PartialEq>(
    key: &str,
    before: &Read<T>,
    after: &Read<T>,
    wanted: Option<&T>,
) -> Result<(), GoalError> {
    // Lines move when the line of the goal goes, so they are not compared.
    let others = |read: &Read<T>| -> Vec<(Severity, Option<String>, String)> {
        read.diagnostics
            .iter()
            .filter(|d| d.field.as_deref() != Some(key))
            .map(|d| (d.severity, d.field.clone(), d.message.clone()))
            .collect()
    };
    if about(key, &after.diagnostics)
        || others(before) != others(after)
        || after.value.as_ref() != wanted
    {
        return Err(GoalError::NotKept);
    }
    Ok(())
}

/// Sets the line `key: value` at the left edge of `text`, removes it with `None`, or
/// appends it if there is none.
fn set_count(
    text: &str,
    key: &'static str,
    value: Option<u64>,
    diagnostics: &[Diagnostic],
) -> Result<String, GoalError> {
    if diagnostics.iter().any(crate::is_unreadable) {
        return Err(GoalError::Unreadable);
    }
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let mut found = lines
        .iter()
        .enumerate()
        .filter_map(|(i, line)| Some((i, after_key(line, key)?)));
    let first = found.next();
    if found.next().is_some() {
        return Err(GoalError::Unusual(key));
    }
    let Some((index, rest)) = first else {
        let Some(value) = value else {
            return Ok(text.to_owned());
        };
        let mut out = text.to_owned();
        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
        out.push_str(&format!("{key}: {value}\n"));
        return Ok(out);
    };
    let (written, comment) = split_comment(rest);
    let continued = lines
        .get(index + 1)
        .is_some_and(|next| next.starts_with([' ', '\t']) && !next.trim().is_empty());
    if continued || written.starts_with(['|', '>', '[', '{', '&', '*', '!']) {
        return Err(GoalError::Unusual(key));
    }
    let mut out = String::with_capacity(text.len() + 24);
    lines[..index].iter().for_each(|line| out.push_str(line));
    if let Some(value) = value {
        out.push_str(&format!("{key}: {value}"));
        if !comment.is_empty() {
            out.push(' ');
            out.push_str(comment);
        }
        if lines[index].ends_with('\n') {
            out.push('\n');
        }
    }
    lines[index + 1..]
        .iter()
        .for_each(|line| out.push_str(line));
    Ok(out)
}

/// What follows `key:` if `line` is the line of that key at the left edge.
fn after_key<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let rest = line.strip_prefix(key)?.trim_start_matches([' ', '\t']);
    let rest = rest.strip_prefix(':')?;
    (rest.is_empty() || rest.starts_with([' ', '\t', '\n', '\r'])).then_some(rest)
}

/// The value and the comment behind it, both trimmed; the comment starts with `#`.
fn split_comment(rest: &str) -> (&str, &str) {
    let rest = rest.trim();
    if rest.starts_with('#') {
        return ("", rest);
    }
    let cut = [" #", "\t#"]
        .iter()
        .filter_map(|mark| rest.find(mark))
        .min();
    match cut {
        Some(at) => (rest[..at].trim_end(), rest[at..].trim_start()),
        None => (rest, ""),
    }
}

#[cfg(test)]
mod tests {
    use super::{GoalError, set_book_word_goal, set_daily_word_goal};
    use crate::book::read_book;
    use crate::series::read_series;

    const BOOK: &str = "band: 2\ntitel: Das Nebelhorn\n# Umfang wie Band 1\nziel_woerter: 90000 # grob\nstatus: in-schreibung\n";

    #[test]
    fn the_goal_changes_in_its_line_only() {
        let changed = set_book_word_goal(BOOK, Some(120_000)).expect("set");
        assert_eq!(
            changed,
            "band: 2\ntitel: Das Nebelhorn\n# Umfang wie Band 1\nziel_woerter: 120000 # grob\nstatus: in-schreibung\n"
        );
        assert_eq!(
            read_book(&changed).value.expect("book").word_goal,
            Some(120_000)
        );
    }

    #[test]
    fn the_same_goal_changes_nothing() {
        assert_eq!(set_book_word_goal(BOOK, Some(90_000)).as_deref(), Ok(BOOK));
        let without = "titel: T\n";
        assert_eq!(set_book_word_goal(without, None).as_deref(), Ok(without));
    }

    #[test]
    fn a_missing_goal_is_appended() {
        assert_eq!(
            set_book_word_goal("titel: T\nstatus: idee\n", Some(5)).as_deref(),
            Ok("titel: T\nstatus: idee\nziel_woerter: 5\n")
        );
        // Without a line break at the end of the file.
        assert_eq!(
            set_book_word_goal("titel: T", Some(5)).as_deref(),
            Ok("titel: T\nziel_woerter: 5\n")
        );
        // Behind a table.
        assert_eq!(
            set_book_word_goal("titel: T\nerzaehlzeit:\n  beginn: 1488-04-01\n", Some(5))
                .as_deref(),
            Ok("titel: T\nerzaehlzeit:\n  beginn: 1488-04-01\nziel_woerter: 5\n")
        );
    }

    #[test]
    fn none_removes_the_line() {
        assert_eq!(
            set_book_word_goal(BOOK, None).as_deref(),
            Ok("band: 2\ntitel: Das Nebelhorn\n# Umfang wie Band 1\nstatus: in-schreibung\n")
        );
        assert_eq!(
            set_book_word_goal("titel: T\nziel_woerter: 7", None).as_deref(),
            Ok("titel: T\n")
        );
    }

    #[test]
    fn a_wrong_value_is_replaced() {
        assert_eq!(
            set_book_word_goal("titel: T\nziel_woerter: viele\n", Some(9)).as_deref(),
            Ok("titel: T\nziel_woerter: 9\n")
        );
        assert_eq!(
            set_book_word_goal("titel: T\nziel_woerter:\n", Some(9)).as_deref(),
            Ok("titel: T\nziel_woerter: 9\n")
        );
        assert_eq!(
            set_book_word_goal("titel: T\nziel_woerter: \"90000\"\n", Some(9)).as_deref(),
            Ok("titel: T\nziel_woerter: 9\n")
        );
    }

    #[test]
    fn other_messages_do_not_stand_in_the_way() {
        let text = "titel: T\nstatus: irgendwas\nfremd: 1\n";
        assert_eq!(
            set_book_word_goal(text, Some(3)).as_deref(),
            Ok("titel: T\nstatus: irgendwas\nfremd: 1\nziel_woerter: 3\n")
        );
        // Without a title there is no book, the goal is written all the same.
        assert_eq!(
            set_book_word_goal("band: 1\n", Some(3)).as_deref(),
            Ok("band: 1\nziel_woerter: 3\n")
        );
    }

    #[test]
    fn unusual_files_stay_untouched() {
        for text in [
            "titel: T\nziel_woerter: 1\nziel_woerter: 2\n",
            "titel: T\nziel_woerter:\n  - 1\n",
            "titel: T\nziel_woerter: [1]\n",
            "titel: T\nziel_woerter: >\n  5\n",
        ] {
            assert_eq!(
                set_book_word_goal(text, Some(4)),
                Err(GoalError::Unusual("ziel_woerter")),
                "{text}"
            );
        }
        for text in [
            "{titel: T, ziel_woerter: 5}\n",
            "titel: T\n\"ziel_woerter\": 5\n",
            "titel: T\n...\n",
        ] {
            assert_eq!(
                set_book_word_goal(text, Some(4)),
                Err(GoalError::NotKept),
                "{text}"
            );
        }
        assert_eq!(
            set_book_word_goal("titel: [T\n", Some(4)),
            Err(GoalError::Unreadable)
        );
    }

    #[test]
    fn the_daily_goal_is_set_and_removed() {
        let series = "titel: Reihe\ntypografie:\n  gedankenstrich: halbgeviert\n";
        let set = set_daily_word_goal(series, Some(1000)).expect("set");
        assert_eq!(
            set,
            "titel: Reihe\ntypografie:\n  gedankenstrich: halbgeviert\ntagesziel_woerter: 1000\n"
        );
        let read = read_series(&set);
        assert!(read.diagnostics.is_empty(), "{:?}", read.diagnostics);
        assert_eq!(read.value.expect("series").daily_word_goal, Some(1000));
        assert_eq!(set_daily_word_goal(&set, None).as_deref(), Ok(series));
        assert_eq!(set_daily_word_goal(&set, Some(1000)).as_deref(), Ok(&*set));
    }

    #[test]
    fn messages_are_german() {
        assert!(GoalError::Unreadable.to_string().contains("YAML"));
        assert!(
            GoalError::Unusual("ziel_woerter")
                .to_string()
                .contains("`ziel_woerter`")
        );
        assert!(GoalError::NotKept.to_string().contains("von Hand"));
    }
}
