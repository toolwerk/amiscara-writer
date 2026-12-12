//! The course of a figure through the books of a series: where it appears and what holds
//! for it in each book.
//!
//! [`crate::SeriesFolder::figure_courses`] gives every figure of the almanac one line over
//! all books. The appearances are the items of the timeline that lie on the track of the
//! figure ([`crate::timeline`]); the states come from the lines of its history and
//! [`crate::history::state_at`]. Nothing is worked out a second time here. The rules are
//! described for authors in `docs/format.md`, section "Figurenverlauf".

use std::collections::{HashMap, HashSet};

use crate::calendar::{Anchors, DateSpan};
use crate::entry::{Entry, EntryKind};
use crate::event::SourcePlace;
use crate::folder::{BookFolder, SeriesFolder};
use crate::history::{HistoryKind, HistoryLine, state_at};
use crate::story::StorySpan;
use crate::timeline::{ItemKind, Timeline, TimelineItem, TrackKind};

/// The line of one figure over all books.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FigureCourse {
    /// Id of the figure.
    pub id: String,
    /// Name of the figure.
    pub name: String,
    /// Every book of the series, in the order of [`SeriesFolder::books`], also one the
    /// figure does not appear in.
    pub books: Vec<CourseBook>,
    /// Events the figure takes part in whose sources name no book of the series, in the
    /// order of the timeline.
    pub elsewhere: Vec<CourseAppearance>,
}

/// One book on the line of a figure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CourseBook {
    /// Folder under `baende/`.
    pub folder: String,
    /// `Band <n>`, without `band` the name of the folder.
    pub label: String,
    /// The story time of the book for the author, such as
    /// `1. Mai 2026 bis 30. Juni 2026`; empty if it cannot be read.
    pub date_text: String,
    /// The chapters of the book the figure appears in and the events it takes part in that
    /// are told in the book, in the order of the chapters; an event stands behind the
    /// chapter that tells it, one without a place among the chapters at the end.
    pub appearances: Vec<CourseAppearance>,
    /// Whether Writer can say what holds in this book: the series has a readable calendar
    /// and the book a readable story time. If not, `states` and `within` are empty.
    pub state_known: bool,
    /// What holds for the figure at the start of the book, after the lines `ab` of its
    /// history ([`state_at`]).
    pub states: Vec<CourseState>,
    /// The lines of the history whose date lies within the story time of the book and
    /// that are not among `states`, in the order of the file. A date written as
    /// `Band <n>` or `Ende Band <n>` lies in that book only.
    pub within: Vec<CourseLine>,
}

/// A chapter the figure appears in or an event it takes part in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CourseAppearance {
    pub kind: ItemKind,
    /// Title of the chapter or name of the event, as on the timeline.
    pub name: String,
    /// The period in the calendar for the author; empty without a date.
    pub date_text: String,
    /// Where it is told, such as `Band 1, Kapitel 2`; empty for an event without a source.
    pub told_in: String,
    /// The chapter itself, or the book or chapter the source of the event names.
    pub place: Option<SourcePlace>,
    /// Place in the order of publication, from 0.
    pub slot: Option<usize>,
}

/// A statement that holds for the figure at the start of a book.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CourseState {
    pub statement: String,
    pub value: String,
    /// `false` if Writer cannot say for sure that it holds at the start of the book.
    pub certain: bool,
    /// Whether the book before this one, the last with a known state, did not have this
    /// statement with this value. Always `false` in the first book with a known state.
    pub changed: bool,
    /// The date as written behind `ab`.
    pub start_text: String,
    pub source: Option<String>,
    /// 1-based line in the file of the figure.
    pub line: usize,
}

/// A line of the history that falls into a book.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CourseLine {
    pub kind: HistoryKind,
    pub statement: String,
    pub value: String,
    /// The date as written behind `ab` or `am`.
    pub start_text: String,
    pub source: Option<String>,
    /// 1-based line in the file of the figure.
    pub line: usize,
}

/// What Writer knows about the time of a book.
struct BookTime {
    /// The whole story time.
    span: DateSpan,
    /// The start of the book, as `Band <n>` if the book has a number.
    on: DateSpan,
    /// `band` of the book, if it has one.
    number: Option<String>,
}

impl BookTime {
    /// Whether the date `start` of a line of the history lies in this book. A date written
    /// as `Band <n>` or `Ende Band <n>` belongs to that book only, also if another book
    /// plays at the same time.
    fn holds(&self, start: &DateSpan) -> bool {
        match (&start.anchor, &self.number) {
            (Some(anchor), Some(number)) => {
                *anchor == format!("Band {number}") || *anchor == format!("Ende Band {number}")
            }
            (Some(_), None) => false,
            (None, _) => start.first >= self.span.first && start.last <= self.span.last,
        }
    }
}

impl SeriesFolder {
    /// The course of every figure of the almanac, in the order of
    /// [`SeriesFolder::entries`], also of a figure that appears nowhere. Never fails:
    /// without a readable calendar no book has a known state, a series without figures
    /// has no courses.
    #[must_use]
    pub fn figure_courses(&self) -> Vec<FigureCourse> {
        let timeline = self.timeline();
        let anchors = self.anchors();
        let times: Vec<Option<BookTime>> = self
            .books
            .iter()
            .map(|book| self.book_time(book, &anchors))
            .collect();
        let track_of: HashMap<&str, usize> = timeline
            .tracks
            .iter()
            .enumerate()
            .filter(|(_, track)| track.kind == TrackKind::Figure)
            .map(|(at, track)| (track.id.as_str(), at))
            .collect();
        self.entries
            .iter()
            .filter(|entry| entry.kind == EntryKind::Figure)
            .map(|figure| {
                let track = track_of.get(figure.id.as_str()).copied();
                self.figure_course(figure, track, &timeline, &times, &anchors)
            })
            .collect()
    }

    fn figure_course(
        &self,
        figure: &Entry,
        track: Option<usize>,
        timeline: &Timeline,
        times: &[Option<BookTime>],
        anchors: &Anchors,
    ) -> FigureCourse {
        // The items on the track of the figure, in the order of the timeline.
        let on_track: Vec<&TimelineItem> = track.map_or_else(Vec::new, |track| {
            timeline
                .items
                .iter()
                .filter(|item| item.tracks.contains(&track))
                .collect()
        });
        let lines = self.history_with(figure, anchors).unwrap_or_default();

        // The states of the last book before with a known state.
        let mut before: Option<HashSet<(String, String)>> = None;
        let books = timeline
            .books
            .iter()
            .zip(times)
            .map(|(book, time)| {
                let mut appearances: Vec<CourseAppearance> = on_track
                    .iter()
                    .filter(|item| {
                        item.place
                            .as_ref()
                            .is_some_and(|place| place.book == book.folder)
                    })
                    .map(|item| appearance(item))
                    .collect();
                // Stable: an event stands behind the chapter with its slot.
                appearances.sort_by_key(|a| (a.slot.is_none(), a.slot, a.kind == ItemKind::Event));

                let (states, within) = match time {
                    Some(time) => book_states(&lines, time, &mut before),
                    None => (Vec::new(), Vec::new()),
                };
                CourseBook {
                    folder: book.folder.clone(),
                    label: book.label.clone(),
                    date_text: time
                        .as_ref()
                        .map(|time| self.span_text(&time.span))
                        .unwrap_or_default(),
                    appearances,
                    state_known: time.is_some(),
                    states,
                    within,
                }
            })
            .collect();
        FigureCourse {
            id: figure.id.clone(),
            name: figure.name.clone(),
            books,
            elsewhere: on_track
                .iter()
                .filter(|item| {
                    // A place in a folder that is no book of the series cannot be, but
                    // nothing may get lost if it were.
                    item.place.as_ref().is_none_or(|place| {
                        !timeline.books.iter().any(|book| book.folder == place.book)
                    })
                })
                .map(|item| appearance(item))
                .collect(),
        }
    }

    /// The story time of `book` and its start; `None` without a readable calendar or a
    /// readable story time.
    fn book_time(&self, book: &BookFolder, anchors: &Anchors) -> Option<BookTime> {
        let StorySpan::Span(span) = self.book_story_span(book, anchors) else {
            return None;
        };
        // `Band <n>` is the same point in time as a line written with `ab Band <n>`.
        let number = book
            .book
            .as_ref()
            .and_then(|b| b.number.as_deref())
            .map(str::trim)
            .filter(|number| !number.is_empty())
            .map(str::to_owned);
        let on = number
            .as_deref()
            .and_then(|number| self.date_with(&format!("Band {number}"), anchors).ok())
            .unwrap_or_else(|| span.clone());
        Some(BookTime { span, on, number })
    }

    /// `span` for the author.
    fn span_text(&self, span: &DateSpan) -> String {
        match &self.calendar {
            Some(calendar) if span.first == span.last => calendar.format(span.first),
            Some(calendar) => format!(
                "{} bis {}",
                calendar.format(span.first),
                calendar.format(span.last)
            ),
            None => String::new(),
        }
    }
}

fn appearance(item: &TimelineItem) -> CourseAppearance {
    CourseAppearance {
        kind: item.kind,
        name: item.name.clone(),
        date_text: item.date_text.clone(),
        told_in: item.told_in.clone(),
        place: item.place.clone(),
        slot: item.slot,
    }
}

/// What holds at the start of a book and which lines fall into it. `before` holds the
/// states of the last book with a known state and is replaced by those of this one.
fn book_states(
    lines: &[HistoryLine],
    time: &BookTime,
    before: &mut Option<HashSet<(String, String)>>,
) -> (Vec<CourseState>, Vec<CourseLine>) {
    let held = state_at(lines, &time.on);
    let now: HashSet<(String, String)> = held
        .iter()
        .map(|state| (state.statement.to_lowercase(), state.value.clone()))
        .collect();
    let states: Vec<CourseState> = held
        .into_iter()
        .map(|state| CourseState {
            changed: before.as_ref().is_some_and(|before| {
                !before.contains(&(state.statement.to_lowercase(), state.value.clone()))
            }),
            statement: state.statement,
            value: state.value,
            certain: state.certain,
            start_text: state.start_text,
            source: state.source,
            line: state.line,
        })
        .collect();
    *before = Some(now);

    let shown: HashSet<usize> = states.iter().map(|state| state.line).collect();
    let within = lines
        .iter()
        .filter(|line| !shown.contains(&line.line))
        .filter(|line| time.holds(&line.start))
        .map(|line| CourseLine {
            kind: line.kind,
            statement: line.statement.clone(),
            value: line.value.clone(),
            start_text: line.start_text.clone(),
            source: line.source.clone(),
            line: line.line,
        })
        .collect();
    (states, within)
}
