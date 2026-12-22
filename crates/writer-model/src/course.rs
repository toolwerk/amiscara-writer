//! The course of a figure through the books of a series: where it appears and what holds
//! for it in each book.
//!
//! [`crate::SeriesFolder::figure_course`] lists the figures of the almanac and gives one of
//! them its line over all books. The appearances are the chapters and events of the
//! timeline that lie on the track of the figure ([`crate::timeline`]), a chapter once however
//! many of its scenes stand there; the states come from the lines of its
//! history and [`crate::history::state_at`]. Nothing is worked out a second time here.
//! The rules are described for authors in `docs/format.md`, section "Figurenverlauf".
//!
//! Only one figure gets its line at a time, and a book names the lines of the history by
//! their place in [`FigureCourse::lines`] instead of repeating their text: so the result
//! stays small against the files read, however many figures, books and lines a series
//! has.

use std::collections::{HashMap, HashSet};

use crate::calendar::{Anchors, DateSpan};
use crate::entry::{Entry, EntryKind};
use crate::event::SourcePlace;
use crate::folder::{BookFolder, SeriesFolder};
use crate::history::{HistoryKind, HistoryLine, state_at};
use crate::story::StorySpan;
use crate::timeline::{ChapterMention, ItemKind, Timeline, TimelineItem, TrackKind};

/// The figures of a series and the course of one of them.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FigureCourses {
    /// Every figure of the almanac, in the order of [`SeriesFolder::entries`], also one
    /// that appears nowhere.
    pub figures: Vec<CourseFigure>,
    /// The course of the figure asked for; `None` only without figures.
    pub course: Option<FigureCourse>,
}

/// A figure to choose from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CourseFigure {
    /// Id of the figure.
    pub id: String,
    /// Name of the figure.
    pub name: String,
    /// Number of its appearances: the items of the timeline on its track, chapters that
    /// only mention it included.
    pub appearances: usize,
}

/// The line of one figure over all books.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FigureCourse {
    /// Id of the figure.
    pub id: String,
    /// Name of the figure.
    pub name: String,
    /// The readable lines of the history of the figure, in the order of the file; empty
    /// without a readable calendar. The books refer to them by their index.
    pub lines: Vec<CourseLine>,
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
    /// Indexes into [`FigureCourse::lines`], ascending: the lines whose date lies within
    /// the story time of the book and that are not among `states`. A date written as
    /// `Band <n>` or `Ende Band <n>` lies in that book only.
    pub within: Vec<usize>,
}

/// A chapter the figure appears in or an event it takes part in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CourseAppearance {
    /// A chapter or an event, never a scene.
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
    /// Whether the chapter lies on the track of the figure only because it surely mentions
    /// it, without `pov`, `perspektive`, link or `quelle`; always `false` for an event.
    pub mentioned_only: bool,
}

/// A statement that holds for the figure at the start of a book.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CourseState {
    /// Index into [`FigureCourse::lines`] of the line that holds: its value, start and
    /// source.
    pub line: usize,
    /// Index into [`FigureCourse::lines`] of the first line of the statement, whose
    /// spelling of the statement is shown.
    pub named: usize,
    /// `false` if Writer cannot say for sure that it holds at the start of the book.
    pub certain: bool,
    /// Whether the book before this one, the last with a known state, did not have this
    /// statement with this value. Always `false` in the first book with a known state.
    pub changed: bool,
}

/// A readable line of the history of a figure.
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
    /// `band` of the book, if it has one and `Band <n>` means this book: of two books
    /// with the same number that is the first.
    number: Option<String>,
}

impl BookTime {
    /// Whether the date `start` of a line of the history lies in this book. A date written
    /// as `Band <n>` or `Ende Band <n>` belongs to that book only, also if another book
    /// plays at the same time.
    fn holds(&self, start: &DateSpan) -> bool {
        match (&start.anchor, &self.number) {
            (Some(anchor), Some(number)) => {
                *anchor == DateSpan::book_anchor(number, false)
                    || *anchor == DateSpan::book_anchor(number, true)
            }
            (Some(_), None) => false,
            (None, _) => start.first >= self.span.first && start.last <= self.span.last,
        }
    }
}

/// The lines of a history with what the books need to refer to them.
struct Lines<'a> {
    lines: &'a [HistoryLine],
    /// Index of a line by its line in the file.
    at: HashMap<usize, usize>,
    /// Per line the index of the first line `ab` with the same statement without case;
    /// its own index for a line `am`.
    named: Vec<usize>,
}

impl<'a> Lines<'a> {
    fn new(lines: &'a [HistoryLine]) -> Self {
        let mut first: HashMap<String, usize> = HashMap::new();
        let named = lines
            .iter()
            .enumerate()
            .map(|(index, line)| match line.kind {
                HistoryKind::From => *first.entry(line.statement.to_lowercase()).or_insert(index),
                HistoryKind::At => index,
            })
            .collect();
        Self {
            lines,
            // Of two lines in one line of the file there is none; the first would count.
            at: lines
                .iter()
                .enumerate()
                .rev()
                .map(|(index, line)| (line.line, index))
                .collect(),
            named,
        }
    }
}

impl SeriesFolder {
    /// The figures of the almanac and the course of one of them: of `figure` if a figure
    /// has that id, else of the first figure with an appearance, else of the first
    /// figure. Never fails: without a readable calendar no book has a known state, a
    /// series without figures has no course.
    #[must_use]
    pub fn figure_course(&self, figure: Option<&str>) -> FigureCourses {
        self.figure_course_with(figure, &[])
    }

    /// Like [`SeriesFolder::figure_course`], with the certain `mentions` of the index as on
    /// the timeline ([`SeriesFolder::timeline_with`]): a chapter that only mentions the
    /// figure is an appearance too, marked [`CourseAppearance::mentioned_only`].
    #[must_use]
    pub fn figure_course_with(
        &self,
        figure: Option<&str>,
        mentions: &[ChapterMention],
    ) -> FigureCourses {
        let timeline = self.chapter_timeline_with(mentions);
        let track_of: HashMap<&str, usize> = timeline
            .tracks
            .iter()
            .enumerate()
            .filter(|(_, track)| track.kind == TrackKind::Figure)
            .map(|(at, track)| (track.id.as_str(), at))
            .collect();
        let mut on_track = vec![0_usize; timeline.tracks.len()];
        for item in &timeline.items {
            for &track in &item.tracks {
                on_track[track] += 1;
            }
        }
        let entries: Vec<&Entry> = self
            .entries
            .iter()
            .filter(|entry| entry.kind == EntryKind::Figure)
            .collect();
        let figures: Vec<CourseFigure> = entries
            .iter()
            .map(|entry| CourseFigure {
                id: entry.id.clone(),
                name: entry.name.clone(),
                appearances: track_of
                    .get(entry.id.as_str())
                    .map_or(0, |&track| on_track[track]),
            })
            .collect();
        let chosen = figure
            .and_then(|id| figures.iter().position(|f| f.id == id))
            .or_else(|| figures.iter().position(|f| f.appearances > 0))
            .or(if figures.is_empty() { None } else { Some(0) });
        let course = chosen.map(|at| {
            let entry = entries[at];
            let track = track_of.get(entry.id.as_str()).copied();
            self.course_of(entry, track, &timeline)
        });
        FigureCourses { figures, course }
    }

    fn course_of(&self, figure: &Entry, track: Option<usize>, timeline: &Timeline) -> FigureCourse {
        let anchors = self.anchors();
        // `Band <n>` means the first book with that number, so only that one owns it.
        let mut numbers: HashSet<&str> = HashSet::new();
        let times: Vec<Option<BookTime>> = self
            .books
            .iter()
            .map(|book| {
                let number = book_number(book).filter(|number| numbers.insert(number));
                self.book_time(book, number, &anchors)
            })
            .collect();
        // The items on the track of the figure, in the order of the timeline.
        let on_track: Vec<&TimelineItem> = track.map_or_else(Vec::new, |track| {
            timeline
                .items
                .iter()
                .filter(|item| item.tracks.contains(&track))
                .collect()
        });
        let history = self.history_with(figure, &anchors).unwrap_or_default();
        let lines = Lines::new(&history);

        // The states of the last book before with a known state: statement and value.
        let mut before: Option<HashSet<(usize, &str)>> = None;
        let books = timeline
            .books
            .iter()
            .zip(&times)
            .map(|(book, time)| {
                let mut appearances: Vec<CourseAppearance> = on_track
                    .iter()
                    .filter(|item| {
                        item.place
                            .as_ref()
                            .is_some_and(|place| place.book == book.folder)
                    })
                    .map(|item| appearance(item, track))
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
                .map(|item| appearance(item, track))
                .collect(),
            lines: history
                .iter()
                .map(|line| CourseLine {
                    kind: line.kind,
                    statement: line.statement.clone(),
                    value: line.value.clone(),
                    start_text: line.start_text.clone(),
                    source: line.source.clone(),
                    line: line.line,
                })
                .collect(),
        }
    }

    /// The story time of `book` and its start; `None` without a readable calendar or a
    /// readable story time. `number` is its `band` if `Band <n>` means this book.
    fn book_time(
        &self,
        book: &BookFolder,
        number: Option<&str>,
        anchors: &Anchors,
    ) -> Option<BookTime> {
        let StorySpan::Span(span) = self.book_story_span(book, anchors) else {
            return None;
        };
        // `Band <n>` is the same point in time as a line written with `ab Band <n>`.
        let on = number
            .and_then(|number| {
                self.date_with(&DateSpan::book_anchor(number, false), anchors)
                    .ok()
            })
            .unwrap_or_else(|| span.clone());
        Some(BookTime {
            span,
            on,
            number: number.map(str::to_owned),
        })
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

/// `band` of the book without blanks at its edges, if it has one.
fn book_number(book: &BookFolder) -> Option<&str> {
    book.book
        .as_ref()
        .and_then(|b| b.number.as_deref())
        .map(str::trim)
        .filter(|number| !number.is_empty())
}

/// The appearance of `item` on the line of the figure with `track`.
fn appearance(item: &TimelineItem, track: Option<usize>) -> CourseAppearance {
    CourseAppearance {
        mentioned_only: track.is_some_and(|track| item.mentioned_only.contains(&track)),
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
fn book_states<'a>(
    lines: &Lines<'a>,
    time: &BookTime,
    before: &mut Option<HashSet<(usize, &'a str)>>,
) -> (Vec<CourseState>, Vec<usize>) {
    let mut now: HashSet<(usize, &'a str)> = HashSet::new();
    let states: Vec<CourseState> = state_at(lines.lines, &time.on)
        .into_iter()
        // Every state is a line of `lines`, so its line in the file is known.
        .filter_map(|state| Some((*lines.at.get(&state.line)?, state.certain)))
        .map(|(line, certain)| {
            let named = lines.named[line];
            let key = (named, lines.lines[line].value.as_str());
            now.insert(key);
            CourseState {
                line,
                named,
                certain,
                changed: before.as_ref().is_some_and(|before| !before.contains(&key)),
            }
        })
        .collect();
    *before = Some(now);

    let shown: HashSet<usize> = states.iter().map(|state| state.line).collect();
    let within = lines
        .lines
        .iter()
        .enumerate()
        .filter(|(index, line)| !shown.contains(index) && time.holds(&line.start))
        .map(|(index, _)| index)
        .collect();
    (states, within)
}
