//! Ages and lifetimes of figures.
//!
//! Writer reports only certain contradictions: a date that falls into the vagueness of
//! a birth or death, such as `1939` or `2024-07`, gives no finding. A chapter counts as
//! an appearance of a figure if it links it with `[[Name]]`; its date is the story time
//! of the chapter, without one that of the book.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use writer_model::{
    ALMANAC, Anchors, BOOKS, BookFolder, Calendar, ChapterFile, DateError, DateSpan, Entry,
    EntryDetails, EntryKind, HISTORY_SECTION, HistoryKind, HistoryLine, LinkSource, MANUSCRIPT,
    Precision, Resolution, SeriesFolder, StoryTime, one_line, read_history, shown,
};

use crate::finding::{Finding, FindingKind};

/// The statement of a history line that holds an age.
const AGE: &str = "alter";

/// Most findings one check returns, so that a hostile series cannot fill the memory
/// with them; the check stops once it has found that many.
pub const MAX_FINDINGS: usize = 1000;

/// Checks the ages and lifetimes of the figures of `folder`.
///
/// Without a readable calendar there are no findings. The findings are sorted by path,
/// then by line, findings about a file as a whole first; there are at most
/// [`MAX_FINDINGS`].
#[must_use]
pub fn check_consistency(folder: &SeriesFolder) -> Vec<Finding> {
    let Some(calendar) = &folder.calendar else {
        return Vec::new();
    };
    let dates = Dates::new(folder, calendar);
    let mut findings = Vec::new();
    let mut lives = HashMap::new();
    for entry in &folder.entries {
        if findings.len() >= MAX_FINDINGS {
            break;
        }
        let EntryDetails::Figure(figure) = &entry.details else {
            continue;
        };
        let path = entry_path(EntryKind::Figure, &entry.id);
        let birth = lifetime_date(
            &dates,
            "geburt",
            figure.birth.as_deref(),
            &path,
            &mut findings,
        );
        let mut death = lifetime_date(&dates, "tod", figure.death.as_deref(), &path, &mut findings);
        let mut checked = true;
        if let (Some(b), Some(d)) = (&birth, &death)
            && b.span.first > d.span.last
        {
            findings.push(Finding {
                kind: FindingKind::Lifetime,
                path: path.clone(),
                line: None,
                message: "Der Tod liegt vor der Geburt.".to_owned(),
            });
            death = None;
            checked = false;
        }
        let life = Life {
            name: shown(&entry.name),
            birth,
            death,
        };
        ages(&dates, entry, &life, &path, &mut findings);
        if checked {
            lives.insert(entry.id.as_str(), life);
        }
    }
    chapters(folder, &dates, &lives, &mut findings);
    events(folder, &lives, &mut findings);
    findings.truncate(MAX_FINDINGS);
    findings.sort_by(|a, b| a.path.cmp(&b.path).then(a.line.cmp(&b.line)));
    findings
}

/// Dates in the calendar of the series, with the story times of the books worked out
/// once rather than for every date.
struct Dates<'a> {
    calendar: &'a Calendar,
    anchors: Anchors,
}

impl<'a> Dates<'a> {
    fn new(folder: &SeriesFolder, calendar: &'a Calendar) -> Self {
        // Like `SeriesFolder::date`: the books that have a `band`.
        let anchors = Anchors::new(folder.books.iter().filter_map(|b| {
            let book = b.book.as_ref()?;
            Some((book.number.clone()?, book.story_time.clone()))
        }));
        Self { calendar, anchors }
    }

    /// Like [`SeriesFolder::date`].
    fn date(&self, text: &str) -> Result<DateSpan, DateError> {
        self.calendar.parse_date(text, &self.anchors)
    }

    /// Like [`SeriesFolder::history`].
    fn history(&self, entry: &Entry) -> Vec<HistoryLine> {
        entry
            .sections
            .iter()
            .find(|s| s.title == HISTORY_SECTION)
            .and_then(|s| read_history(s, self.calendar, &self.anchors).value)
            .unwrap_or_default()
    }
}

/// A date of birth or death, read and as written ([`shown`]).
struct LifeDate {
    span: DateSpan,
    text: String,
}

/// What Writer knows about the life of a figure.
struct Life {
    /// The name as shown in a message.
    name: String,
    birth: Option<LifeDate>,
    death: Option<LifeDate>,
}

impl Life {
    /// Whether `span` lies wholly before the birth.
    fn before_birth(&self, span: &DateSpan) -> bool {
        self.birth
            .as_ref()
            .is_some_and(|b| !b.span.same_anchor(span) && span.last < b.span.first)
    }

    /// Whether `span` lies wholly after the death.
    fn after_death(&self, span: &DateSpan) -> bool {
        self.death
            .as_ref()
            .is_some_and(|d| !d.span.same_anchor(span) && span.first > d.span.last)
    }

    /// The finding for something `what` that happens at `span`, such as "Das Kapitel
    /// spielt"; `None` if it happens during the life.
    fn outside(&self, span: &DateSpan, what: &str) -> Option<String> {
        if self.before_birth(span) {
            let birth = self.birth.as_ref().map_or("", |b| b.text.as_str());
            Some(format!(
                "{what} vor der Geburt von {} (Geburt: {birth}).",
                self.name
            ))
        } else if self.after_death(span) {
            let death = self.death.as_ref().map_or("", |d| d.text.as_str());
            Some(format!(
                "{what} nach dem Tod von {} (Tod: {death}).",
                self.name
            ))
        } else {
            None
        }
    }
}

/// `almanach/<kind>/<id>.md`.
fn entry_path(kind: EntryKind, id: &str) -> PathBuf {
    Path::new(ALMANAC)
        .join(kind.folder())
        .join(format!("{id}.md"))
}

/// The field `key` with the value `text` as a date; a date that cannot be read is a
/// finding and does not count.
fn lifetime_date(
    dates: &Dates<'_>,
    key: &str,
    text: Option<&str>,
    path: &Path,
    findings: &mut Vec<Finding>,
) -> Option<LifeDate> {
    let text = text?.trim();
    if text.is_empty() {
        return None;
    }
    match dates.date(text) {
        Ok(span) => Some(LifeDate {
            span,
            text: shown(text),
        }),
        Err(e) => {
            findings.push(Finding {
                kind: FindingKind::Lifetime,
                path: path.to_owned(),
                line: None,
                message: format!(
                    "Feld `{key}`: {} Writer prüft ohne diese Angabe.",
                    one_line(&e.0)
                ),
            });
            None
        }
    }
}

/// Checks the ages in the history of `entry` against its life, or without a birth
/// against each other.
fn ages(dates: &Dates<'_>, entry: &Entry, life: &Life, path: &Path, findings: &mut Vec<Finding>) {
    let calendar = dates.calendar;
    let history = dates.history(entry);
    let mut finding = |kind, line, message| {
        findings.push(Finding {
            kind,
            path: path.to_owned(),
            line: Some(line),
            message,
        });
    };
    // Without a birth: the births each age allows, with their lines.
    let mut births: Vec<(usize, DateSpan)> = Vec::new();
    // At most one finding for each line of the history, which has a limit of its own.
    for line in &history {
        if line.kind != HistoryKind::At || !line.statement.trim().eq_ignore_ascii_case(AGE) {
            continue;
        }
        let Ok(age) = line.value.trim().parse::<i64>() else {
            continue;
        };
        if life.before_birth(&line.start) {
            finding(
                FindingKind::Age,
                line.line,
                format!(
                    "Die Altersangabe liegt vor der Geburt (Geburt: {}).",
                    life.birth.as_ref().map_or("", |b| b.text.as_str())
                ),
            );
            continue;
        }
        if life.after_death(&line.start) {
            finding(
                FindingKind::Lifetime,
                line.line,
                format!(
                    "Die Altersangabe liegt nach dem Tod (Tod: {}).",
                    life.death.as_ref().map_or("", |d| d.text.as_str())
                ),
            );
            continue;
        }
        match &life.birth {
            Some(birth) => {
                let Ok((min, max)) = calendar.age_span(&birth.span, &line.start) else {
                    continue;
                };
                if !(min..=max).contains(&age) {
                    let expected = if min == max {
                        min.to_string()
                    } else {
                        format!("{min} bis {max}")
                    };
                    finding(
                        FindingKind::Age,
                        line.line,
                        format!(
                            "Die Altersangabe {age} passt nicht zur Geburt ({}): Writer rechnet hier mit einem Alter von {expected}.",
                            birth.text
                        ),
                    );
                }
            }
            None => {
                if let Ok(span) = calendar.birth_from_age(age, &line.start) {
                    births.push((line.line, span));
                }
            }
        }
    }
    if births.len() < 2 {
        return;
    }
    let first = births
        .iter()
        .map(|(_, s)| s.first)
        .max()
        .unwrap_or_default();
    let last = births.iter().map(|(_, s)| s.last).min().unwrap_or_default();
    if first > last {
        let lines: Vec<String> = births.iter().map(|(l, _)| l.to_string()).collect();
        finding(
            FindingKind::Age,
            births[0].0,
            format!(
                "Die Altersangaben in den Zeilen {} lassen keine gemeinsame Geburt zu.",
                enumerate(&lines)
            ),
        );
    }
}

/// `1, 2 und 3`.
fn enumerate(items: &[String]) -> String {
    match items.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} und {last}", rest.join(", ")),
        Some((last, _)) => last.clone(),
        None => String::new(),
    }
}

/// Chapters that link a figure before its birth or after its death; one finding for each
/// chapter and figure, at the first link.
fn chapters(
    folder: &SeriesFolder,
    dates: &Dates<'_>,
    lives: &HashMap<&str, Life>,
    findings: &mut Vec<Finding>,
) {
    let mut seen = HashSet::new();
    // Chapters whose `erzaehlzeit` loading reports as unreadable, for example a single
    // date instead of `beginn` and `ende`; they do not fall back to the book.
    let unreadable: HashSet<&Path> = folder
        .messages
        .iter()
        .filter(|m| {
            m.field
                .as_deref()
                .is_some_and(|f| f == "erzaehlzeit" || f.starts_with("erzaehlzeit."))
        })
        .map(|m| m.path.as_path())
        .collect();
    let mut spans: HashMap<(&str, &str), Option<DateSpan>> = HashMap::new();
    let files: HashMap<(&str, &str), (&BookFolder, &ChapterFile)> = folder
        .books
        .iter()
        .flat_map(|b| {
            b.chapters
                .iter()
                .map(move |c| ((b.folder.as_str(), c.file.as_str()), (b, c)))
        })
        .collect();
    for link in &folder.links {
        if findings.len() >= MAX_FINDINGS {
            return;
        }
        let LinkSource::Chapter { book, file } = &link.from else {
            continue;
        };
        let Resolution::Entry {
            kind: EntryKind::Figure,
            id,
        } = &link.resolved
        else {
            continue;
        };
        let Some(life) = lives.get(id.as_str()) else {
            continue;
        };
        if !seen.insert((book.as_str(), file.as_str(), id.as_str())) {
            continue;
        }
        let path = Path::new(BOOKS).join(book).join(MANUSCRIPT).join(file);
        let date = spans
            .entry((book.as_str(), file.as_str()))
            .or_insert_with(|| {
                if unreadable.contains(path.as_path()) {
                    return None;
                }
                let (book, chapter) = files.get(&(book.as_str(), file.as_str()))?;
                chapter_date(dates, book, chapter)
            });
        let Some(span) = date else {
            continue;
        };
        if let Some(message) = life.outside(span, "Das Kapitel spielt") {
            findings.push(Finding {
                kind: FindingKind::Lifetime,
                path,
                line: Some(link.line),
                message,
            });
        }
    }
}

/// The story time of `chapter` in `book`, without one that of the book; `None` if
/// neither has one that can be read.
fn chapter_date(dates: &Dates<'_>, book: &BookFolder, chapter: &ChapterFile) -> Option<DateSpan> {
    let time = &chapter.chapter.story_time;
    if time.start.is_some() || time.end.is_some() {
        return story_span(dates, time);
    }
    // A book must not refer to another book; loading the series reports it.
    story_span(dates, &book.book.as_ref()?.story_time).filter(|s| s.anchor.is_none())
}

/// A story time as one span from `beginn` to `ende`; if one is missing, the other stands
/// for both. `None` if a date cannot be read or the end lies before the start.
fn story_span(dates: &Dates<'_>, time: &StoryTime) -> Option<DateSpan> {
    let read = |text: &Option<String>| text.as_deref().map(|t| dates.date(t).ok());
    match (read(&time.start), read(&time.end)) {
        (Some(Some(start)), Some(Some(end))) => {
            if start == end {
                Some(start)
            } else {
                span(&start, &end)
            }
        }
        (Some(Some(one)), None) | (None, Some(Some(one))) => Some(one),
        _ => None,
    }
}

/// The span from the first day of `start` to the last day of `end`; `None` if it is empty.
fn span(start: &DateSpan, end: &DateSpan) -> Option<DateSpan> {
    (start.first <= end.last).then_some(DateSpan {
        first: start.first,
        last: end.last,
        precision: Precision::Span,
        about: start.about || end.about,
        anchor: None,
    })
}

/// Events with a figure among the participants before its birth or after its death.
fn events(folder: &SeriesFolder, lives: &HashMap<&str, Life>, findings: &mut Vec<Finding>) {
    for event in folder.events() {
        if findings.len() >= MAX_FINDINGS {
            return;
        }
        let Some(date) = &event.date else {
            continue;
        };
        let period = match &event.end {
            Some(end) => span(date, end),
            None => Some(date.clone()),
        };
        let Some(period) = period else {
            continue;
        };
        let mut seen = HashSet::new();
        for participant in &event.participants {
            if findings.len() >= MAX_FINDINGS {
                return;
            }
            let Resolution::Entry {
                kind: EntryKind::Figure,
                id,
            } = &participant.resolved
            else {
                continue;
            };
            let Some(life) = lives.get(id.as_str()) else {
                continue;
            };
            if !seen.insert(id.as_str()) {
                continue;
            }
            if let Some(message) = life.outside(&period, "Das Ereignis liegt") {
                findings.push(Finding {
                    kind: FindingKind::Lifetime,
                    path: entry_path(EntryKind::Event, &event.id),
                    line: None,
                    message,
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enumerates_with_und() {
        let items = |list: &[&str]| list.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        assert_eq!(enumerate(&items(&["4"])), "4");
        assert_eq!(enumerate(&items(&["4", "7"])), "4 und 7");
        assert_eq!(enumerate(&items(&["4", "7", "9"])), "4, 7 und 9");
    }
}
