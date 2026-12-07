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
use crate::entry::EntrySection;
use crate::yaml::{lines, shown};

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
    let mut aside = Aside::default();
    let mut items = 0;
    for (number, text) in (section.text_line..).zip(lines(&section.text)) {
        let text = text.trim();
        if aside.holds(text) {
            continue;
        }
        let Some(rest) = text.strip_prefix("- ").or_else(|| text.strip_prefix("* ")) else {
            continue;
        };
        items += 1;
        if items > MAX_HISTORY_LINES {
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
        match read_line(rest.trim(), number, calendar, anchors) {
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

/// Comments `<!-- ... -->` and code fences over several lines, followed line by line.
#[derive(Default)]
struct Aside {
    comment: bool,
    /// Mark and length of the open code fence.
    fence: Option<(char, usize)>,
}

impl Aside {
    /// Whether the trimmed line `text` opens, closes or lies in a comment or code fence.
    fn holds(&mut self, text: &str) -> bool {
        if self.comment {
            self.comment = !text.contains("-->");
            return true;
        }
        let run = |mark: char| text.len() - text.trim_start_matches(mark).len();
        if let Some((mark, length)) = self.fence {
            if run(mark) >= length && text.trim_start_matches(mark).trim().is_empty() {
                self.fence = None;
            }
            return true;
        }
        if let Some(rest) = text.strip_prefix("<!--") {
            self.comment = !rest.contains("-->");
            return true;
        }
        for mark in ['`', '~'] {
            if run(mark) >= 3 {
                self.fence = Some((mark, run(mark)));
                return true;
            }
        }
        false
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
