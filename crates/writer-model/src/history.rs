//! The history of an entry: the lines of its section `Verlauf` and what holds at a date.
//!
//! A line is `- ab <Datum> [bis <Datum>] | Aussage | Wert | Quelle` for a state from a date
//! on, or `- am <Datum> | Aussage | Wert | Quelle` for something said about one point in
//! time, such as an age; the source is optional. Lines that are no list item are free
//! text and stay without a message. The form is described for authors in
//! `docs/format.md`.

use crate::calendar::{Anchors, Calendar, DateSpan};
use crate::diagnostic::{Diagnostic, Read, push};
use crate::entry::EntrySection;
use crate::yaml::{lines, shown};

/// Name of the section that holds the history.
pub const HISTORY_SECTION: &str = "Verlauf";

/// Whether a line of the history says what holds from a date on or at one date.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
    let mut d = Vec::new();
    for (number, text) in (section.text_line..).zip(lines(&section.text)) {
        let text = text.trim();
        let Some(rest) = text.strip_prefix("- ").or_else(|| text.strip_prefix("* ")) else {
            continue;
        };
        match read_line(rest.trim(), number, calendar, anchors) {
            Ok(line) => {
                if let Some(earlier) = found.iter().find(|e| same_start(e, &line)) {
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
                                earlier.line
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

/// Reads `rest`, a line of the history behind its list marker.
fn read_line(
    rest: &str,
    number: usize,
    calendar: &Calendar,
    anchors: &Anchors,
) -> Result<HistoryLine, String> {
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
    let (start_text, end_text) = match date.split_once(" bis ") {
        Some(_) if kind == HistoryKind::At => {
            return Err("Nach `am` steht kein `bis`.".to_owned());
        }
        Some((start, end)) => (start.trim(), Some(end.trim())),
        None => (date, None),
    };
    let parse = |text: &str, word: &str| {
        calendar
            .parse_date(text, anchors)
            .map_err(|e| format!("`{word}`: {e}"))
    };
    let start = parse(start_text, kind.word())?;
    let end = end_text.map(|text| parse(text, "bis")).transpose()?;
    if let Some(end) = &end
        && end.last < start.first
    {
        return Err("Das Ende nach `bis` liegt vor dem Beginn.".to_owned());
    }
    Ok(HistoryLine {
        kind,
        start,
        start_text: start_text.to_owned(),
        end,
        statement: statement.to_owned(),
        value: value.to_owned(),
        source: (!source.is_empty()).then(|| source.to_owned()),
        line: number,
    })
}

/// Whether `a` and `b` say the same kind of thing about the same statement from the same
/// date on. Different books are never the same date; otherwise the read dates count, so
/// `Band 2` is the same as the month its story time begins in.
fn same_start(a: &HistoryLine, b: &HistoryLine) -> bool {
    let (x, y) = (&a.start, &b.start);
    let other_books = x.anchor.is_some() && y.anchor.is_some() && x.anchor != y.anchor;
    a.kind == b.kind
        && same_statement(&a.statement, &b.statement)
        && !other_books
        && (x.first, x.last, x.precision, x.about) == (y.first, y.last, y.precision, y.about)
}

fn same_statement(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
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
    let states: Vec<&HistoryLine> = lines
        .iter()
        .filter(|l| l.kind == HistoryKind::From)
        .collect();
    let mut statements: Vec<&str> = Vec::new();
    for line in &states {
        if !statements
            .iter()
            .any(|s| same_statement(s, &line.statement))
        {
            statements.push(&line.statement);
        }
    }
    let mut result = Vec::new();
    for statement in statements {
        let mut candidates: Vec<&HistoryLine> = states
            .iter()
            .copied()
            .filter(|l| same_statement(&l.statement, statement))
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
            result.push(state(before, false));
        }
        result.push(state(latest, begun && lasts));
    }
    result
}

/// Whether `line` has surely ended before `on`.
fn ends_before(line: &HistoryLine, on: &DateSpan) -> bool {
    line.end
        .as_ref()
        .is_some_and(|end| !end.same_anchor(on) && end.last < on.first)
}

fn state(line: &HistoryLine, certain: bool) -> StateLine {
    StateLine {
        statement: line.statement.clone(),
        value: line.value.clone(),
        certain,
        start_text: line.start_text.clone(),
        source: line.source.clone(),
        line: line.line,
    }
}
