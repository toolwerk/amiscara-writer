//! The history of an entry: the lines of its section `Verlauf` and what holds at a date.
//!
//! A line is `- ab <Datum> [bis <Datum>] | Aussage | Wert | Quelle` for a state from a date
//! on, or `- am <Datum> | Aussage | Wert | Quelle` for something said about one point in
//! time, such as an age; the source is optional. Lines that are no list item are free
//! text and stay without a message. The form is described for authors in
//! `docs/format.md`.

use std::collections::HashMap;

use crate::calendar::{Anchors, Calendar, DateSpan, Precision};
use crate::diagnostic::{Diagnostic, Read, push};
use crate::entry::{EntrySection, Hidden};
use crate::text::lines;
use crate::yaml::shown;

/// Name of the section that holds the history.
pub const HISTORY_SECTION: &str = "Verlauf";

/// More list lines of one history are not read, so that a hostile file cannot keep the
/// calendar busy for minutes.
pub const MAX_HISTORY_LINES: usize = 1000;

/// Whether a line of the history says what holds from a date on or at one date.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HistoryKind {
    /// `ab`: a state that holds from `start` on, up to `end` or the next line of the same
    /// statement.
    From,
    /// `am`: said about one point in time; it does not count for the state.
    At,
}

impl HistoryKind {
    /// The word the line begins with.
    #[must_use]
    pub fn word(self) -> &'static str {
        match self {
            HistoryKind::From => "ab",
            HistoryKind::At => "am",
        }
    }
}

/// A readable line of the history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryLine {
    pub kind: HistoryKind,
    pub start: DateSpan,
    /// The date as written behind `ab` or `am`.
    pub start_text: String,
    /// `bis`, included; only with `ab`.
    pub end: Option<DateSpan>,
    pub statement: String,
    pub value: String,
    pub source: Option<String>,
    /// 1-based line in the whole file.
    pub line: usize,
}

/// A statement that holds at a date.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateLine {
    /// As spelt in the first line of the statement.
    pub statement: String,
    pub value: String,
    /// `false` if the date falls into the vagueness of the start or end, or if the line
    /// after this one may have begun already.
    pub certain: bool,
    /// The date as written behind `ab`.
    pub start_text: String,
    pub source: Option<String>,
    /// 1-based line in the whole file.
    pub line: usize,
}

/// Reads the lines of the history `section` with the dates in `calendar`.
///
/// The value is always there. A line that cannot be read is left out with a hint; a line
/// with the same kind, statement and start as an earlier one stays and gets a hint that
/// begins with `Widerspruch:`.
#[must_use]
pub fn read_history(
    section: &EntrySection,
    calendar: &Calendar,
    anchors: &Anchors,
) -> Read<Vec<HistoryLine>> {
    let mut found: Vec<HistoryLine> = Vec::new();
    let mut starts = Starts::default();
    let mut d = Vec::new();
    for (items, (index, rest)) in list_lines(&section.text).enumerate() {
        let number = section.text_line + index;
        if items == MAX_HISTORY_LINES {
            push(
                &mut d,
                Diagnostic::hint(
                    number,
                    None,
                    None,
                    format!(
                        "Der Verlauf hat mehr als {MAX_HISTORY_LINES} Zeilen, Writer liest die übrigen nicht."
                    ),
                ),
            );
            break;
        }
        match read_line(rest, number, calendar, anchors) {
            Ok(line) => {
                if let Some(earlier) = starts.earlier(&line) {
                    push(
                        &mut d,
                        Diagnostic::hint(
                            number,
                            None,
                            None,
                            format!(
                                "Widerspruch: `{}` {} `{}` steht schon in Zeile {}.",
                                shown(&line.statement),
                                line.kind.word(),
                                shown(&line.start_text),
                                earlier
                            ),
                        ),
                    );
                }
                found.push(line);
            }
            Err(reason) => push(
                &mut d,
                Diagnostic::hint(
                    number,
                    None,
                    None,
                    format!("Die Verlauf-Zeile ist nicht lesbar und zählt nicht: {reason}"),
                ),
            ),
        }
    }
    Read {
        value: Some(found),
        diagnostics: d,
    }
}

/// The parts of a line of the history as written, before its dates are read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryParts {
    pub kind: HistoryKind,
    /// The date behind `ab` or `am`.
    pub start: String,
    /// The date behind `bis`; only with `ab`.
    pub end: Option<String>,
    pub statement: String,
    pub value: String,
    pub source: Option<String>,
}

/// What a list line of the history holds for a table: its parts, or its text if they
/// cannot be told apart.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HistoryRowContent {
    Parts(HistoryParts),
    /// A list line whose parts cannot be told apart, with the reason.
    Unreadable {
        reason: String,
    },
}

/// A list line of the history with its 0-based line in the text of the section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryRow {
    pub index: usize,
    /// The line behind its list marker, trimmed.
    pub text: String,
    pub content: HistoryRowContent,
}

/// The list lines of the history `text` (the text of the section) as rows of a table,
/// in the order of the text. The dates are not read; whether a date fits the calendar
/// is told by [`read_history`]. Lines that are no list item or lie in a comment or code
/// block are free text and give no row. At most [`MAX_HISTORY_LINES`] rows.
#[must_use]
pub fn history_rows(text: &str) -> Vec<HistoryRow> {
    list_lines(text)
        .take(MAX_HISTORY_LINES)
        .map(|(index, rest)| HistoryRow {
            index,
            text: rest.to_owned(),
            content: match split_line(rest) {
                Ok(parts) => HistoryRowContent::Parts(parts),
                Err(reason) => HistoryRowContent::Unreadable { reason },
            },
        })
        .collect()
}

/// The list lines of the history `text` that count, for [`read_history`] and
/// [`history_rows`] alike: the 0-based line in `text` and the line behind its marker
/// (`- ` or `* `), trimmed. Lines in a comment or code block and lines that are no list
/// item are left out.
fn list_lines(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let hidden = Hidden::new(text);
    lines(text)
        .enumerate()
        .filter(move |(index, _)| !hidden.holds(*index))
        .filter_map(|(index, line)| {
            let line = line.trim();
            let rest = line
                .strip_prefix("- ")
                .or_else(|| line.strip_prefix("* "))?;
            Some((index, rest.trim()))
        })
}

/// The line of the history that holds `parts`, with its list marker and without a line
/// break: `- ab <start>[ bis <end>] | <statement> | <value>[ | <source>]`. The parts are
/// trimmed; an empty source or end is left out.
///
/// # Errors
///
/// A message in German if the date, the statement or the value is empty, if `am` has an
/// end, or if a part holds `|` or a line break, since the line would then not read back
/// as these parts.
pub fn history_line(parts: &HistoryParts) -> Result<String, String> {
    let start = parts.start.trim();
    let end = parts
        .end
        .as_deref()
        .map(str::trim)
        .filter(|e| !e.is_empty());
    let statement = parts.statement.trim();
    let value = parts.value.trim();
    let source = parts
        .source
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    for (part, name) in [
        (Some(start), "Datum"),
        (end, "Bis"),
        (Some(statement), "Aussage"),
        (Some(value), "Wert"),
        (source, "Quelle"),
    ] {
        if let Some(part) = part
            && part.contains(['|', '\n', '\r'])
        {
            return Err(format!(
                "{name} darf weder `|` noch einen Zeilenumbruch enthalten."
            ));
        }
    }
    if start.contains(" bis ") || start.ends_with(" bis") {
        return Err(
            "Das Datum darf weder ` bis ` enthalten noch auf ` bis` enden, dafür gibt es das Feld Bis.".to_owned(),
        );
    }
    for (part, name) in [
        (start, "das Datum"),
        (statement, "die Aussage"),
        (value, "der Wert"),
    ] {
        if part.is_empty() {
            return Err(format!("Es fehlt {name}."));
        }
    }
    let mut line = format!("- {} {start}", parts.kind.word());
    if let Some(end) = end {
        if parts.kind == HistoryKind::At {
            return Err("Nach `am` steht kein `bis`.".to_owned());
        }
        line.push_str(" bis ");
        line.push_str(end);
    }
    line.push_str(" | ");
    line.push_str(statement);
    line.push_str(" | ");
    line.push_str(value);
    if let Some(source) = source {
        line.push_str(" | ");
        line.push_str(source);
    }
    Ok(line)
}

/// The parts of `rest`, a line of the history behind its list marker, without reading
/// its dates.
fn split_line(rest: &str) -> Result<HistoryParts, String> {
    let (word, behind) = rest.split_once([' ', '\t']).unwrap_or((rest, ""));
    let kind = match word {
        "ab" => HistoryKind::From,
        "am" => HistoryKind::At,
        _ => return Err("Sie beginnt nicht mit `ab` oder `am`.".to_owned()),
    };
    let parts: Vec<&str> = behind.split('|').map(str::trim).collect();
    let (date, statement, value, source) = match parts.as_slice() {
        [date, statement, value] => (*date, *statement, *value, ""),
        [date, statement, value, source] => (*date, *statement, *value, *source),
        _ => {
            return Err(
                "Erwartet sind Datum, Aussage und Wert, getrennt durch `|`, und optional eine Quelle."
                    .to_owned(),
            );
        }
    };
    for (part, name) in [
        (date, "das Datum"),
        (statement, "die Aussage"),
        (value, "der Wert"),
    ] {
        if part.is_empty() {
            return Err(format!("Es fehlt {name}."));
        }
    }
    let (start, end) = match date.split_once(" bis ") {
        Some(_) if kind == HistoryKind::At => {
            return Err("Nach `am` steht kein `bis`.".to_owned());
        }
        Some((start, end)) => (start.trim(), Some(end.trim().to_owned())),
        None => (date, None),
    };
    Ok(HistoryParts {
        kind,
        start: start.to_owned(),
        end,
        statement: statement.to_owned(),
        value: value.to_owned(),
        source: (!source.is_empty()).then(|| source.to_owned()),
    })
}

/// Reads `rest`, a line of the history behind its list marker.
fn read_line(
    rest: &str,
    number: usize,
    calendar: &Calendar,
    anchors: &Anchors,
) -> Result<HistoryLine, String> {
    let parts = split_line(rest)?;
    let parse = |text: &str, word: &str| {
        calendar
            .parse_date(text, anchors)
            .map_err(|e| format!("`{word}`: {e}"))
    };
    let start = parse(&parts.start, parts.kind.word())?;
    let end = parts
        .end
        .as_deref()
        .map(|text| parse(text, "bis"))
        .transpose()?;
    if let Some(end) = &end
        && end.last < start.first
    {
        return Err("Das Ende nach `bis` liegt vor dem Beginn.".to_owned());
    }
    Ok(HistoryLine {
        kind: parts.kind,
        start,
        start_text: parts.start,
        end,
        statement: parts.statement,
        value: parts.value,
        source: parts.source,
        line: number,
    })
}

/// Kind, statement without case and the read start of a line.
type StartKey = (HistoryKind, String, i64, i64, Precision, bool);

/// The first line of every start read so far, so that each line is compared once.
///
/// Two lines have the same start if they say the same kind of thing about the same
/// statement from the same date on. Different books are never the same date; otherwise
/// the read dates count, so `Band 2` is the same as the month its story time begins in.
#[derive(Default)]
struct Starts {
    seen: HashMap<StartKey, SeenStart>,
}

#[derive(Default)]
struct SeenStart {
    /// The first line of any anchor or none.
    any: Option<usize>,
    /// The first line without an anchor.
    plain: Option<usize>,
    /// The first line per anchor.
    anchored: HashMap<String, usize>,
}

impl Starts {
    /// The first earlier line with the same start as `line`, which is noted after that.
    fn earlier(&mut self, line: &HistoryLine) -> Option<usize> {
        let s = &line.start;
        let key = (
            line.kind,
            line.statement.to_lowercase(),
            s.first,
            s.last,
            s.precision,
            s.about,
        );
        let seen = self.seen.entry(key).or_default();
        let earlier = match &s.anchor {
            None => seen.any,
            Some(anchor) => [seen.plain, seen.anchored.get(anchor).copied()]
                .into_iter()
                .flatten()
                .min(),
        };
        seen.any.get_or_insert(line.line);
        match &s.anchor {
            None => {
                seen.plain.get_or_insert(line.line);
            }
            Some(anchor) => {
                seen.anchored.entry(anchor.clone()).or_insert(line.line);
            }
        }
        earlier
    }
}

/// What holds at `on` after the lines `ab` of a history: per statement the latest line
/// that may have begun and has not surely ended, in the order and spelling of the first
/// line of each statement. Lines `am` do not count.
///
/// A line is certain if it has surely begun and surely not ended at `on`. If the latest
/// line may not have begun yet, the one before it is given too, both as not certain. Two
/// dates with the same book (`Band <n>`) are the same point in time.
#[must_use]
pub fn state_at(lines: &[HistoryLine], on: &DateSpan) -> Vec<StateLine> {
    // The lines of each statement, in the order of the first line of each.
    let mut groups: Vec<Vec<&HistoryLine>> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    for line in lines.iter().filter(|l| l.kind == HistoryKind::From) {
        let at = *index
            .entry(line.statement.to_lowercase())
            .or_insert_with(|| {
                groups.push(Vec::new());
                groups.len() - 1
            });
        groups[at].push(line);
    }
    let mut result = Vec::new();
    for group in groups {
        // Every line of the statement shows the spelling of its first line.
        let name = group[0].statement.as_str();
        let mut candidates: Vec<&HistoryLine> = group
            .into_iter()
            .filter(|l| l.start.same_anchor(on) || l.start.first <= on.last)
            .collect();
        candidates.sort_by_key(|l| (l.start.first, l.line));
        let Some(&latest) = candidates.last() else {
            continue;
        };
        if ends_before(latest, on) {
            continue;
        }
        let begun = latest.start.same_anchor(on) || latest.start.last <= on.first;
        let lasts = latest
            .end
            .as_ref()
            .is_none_or(|end| end.same_anchor(on) || end.first >= on.last);
        if !begun
            && let [.., before, _] = candidates.as_slice()
            && !ends_before(before, on)
        {
            result.push(state(name, before, false));
        }
        result.push(state(name, latest, begun && lasts));
    }
    result
}

/// Whether `line` has surely ended before `on`.
fn ends_before(line: &HistoryLine, on: &DateSpan) -> bool {
    line.end
        .as_ref()
        .is_some_and(|end| !end.same_anchor(on) && end.last < on.first)
}

fn state(statement: &str, line: &HistoryLine, certain: bool) -> StateLine {
    StateLine {
        statement: statement.to_owned(),
        value: line.value.clone(),
        certain,
        start_text: line.start_text.clone(),
        source: line.source.clone(),
        line: line.line,
    }
}
