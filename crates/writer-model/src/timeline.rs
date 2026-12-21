//! The timeline of a series: its chapters and events on tracks per figure and thread.
//!
//! [`crate::SeriesFolder::timeline`] gives every chapter and every event its period in the
//! calendar of the series (story time) and its place in the order of the books and
//! chapters (order of publication). Only what the author wrote down counts for a track:
//! `pov`, wiki-links, `beteiligte` and `quelle`. The rules are described for authors in
//! `docs/format.md`, section "Zeitstrahl".

use std::collections::{HashMap, HashSet};

use crate::calendar::{Calendar, DateSpan, Day};
use crate::entry::EntryKind;
use crate::event::{BookIndex, SourcePlace};
use crate::folder::{BookFolder, ChapterFile, SeriesFolder};
use crate::story::StorySpan;
use crate::wiki::{LinkSource, Resolution};

/// Name of the track for what belongs to no figure and no thread.
pub const REST_TRACK: &str = "Ohne Spur";

/// At most this many marks stand on the axis of the story time.
pub const MAX_TICKS: usize = 12;

/// The chapters and events of a series on tracks.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Timeline {
    /// Figures, then threads, each in the order of [`SeriesFolder::entries`], then the
    /// track for the rest; only tracks with at least one item.
    pub tracks: Vec<TimelineTrack>,
    /// The chapters in the order of the books, then the events in the order of
    /// [`SeriesFolder::events`].
    pub items: Vec<TimelineItem>,
    /// The books with their slots, in the order of [`SeriesFolder::books`].
    pub books: Vec<TimelineBook>,
    /// Number of slots in the order of publication: one per chapter.
    pub slots: usize,
    /// Marks for the axis of the story time, by day; empty without a calendar or without
    /// an item that has a date.
    pub ticks: Vec<TimelineTick>,
}

/// What a track stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrackKind {
    Figure,
    Thread,
    /// Items that belong to no figure and no thread.
    Rest,
}

/// A row of the timeline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimelineTrack {
    pub kind: TrackKind,
    /// Id of the entry; empty for [`TrackKind::Rest`].
    pub id: String,
    /// Name of the entry; [`REST_TRACK`] for [`TrackKind::Rest`].
    pub name: String,
}

/// What an item is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemKind {
    Chapter,
    Event,
}

/// A chapter or an event on the timeline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimelineItem {
    pub kind: ItemKind,
    /// Title of the chapter, without one `Kapitel <n>` or the file name; name of the event.
    pub name: String,
    /// The period in the calendar. A chapter without story time of its own has that of its
    /// book; an event reaches from `datum` to `ende`. `None` if nothing readable is there.
    pub date: Option<DateSpan>,
    /// `date` for the author, such as `1. Mai 2026 bis 31. Mai 2026`; empty without a date.
    pub date_text: String,
    /// The chapter itself, or the book or chapter the first readable source of the event
    /// names: one with a chapter comes first, then one with a book that has chapters.
    pub place: Option<SourcePlace>,
    /// `place` for the author, such as `Band 1, Kapitel 2`; for an event its source as
    /// written. Empty if an event has no source.
    pub told_in: String,
    /// Place in the order of publication, from 0: the slot of the chapter, for a source
    /// that only names a book the slot of its first chapter.
    pub slot: Option<usize>,
    /// Indexes into [`Timeline::tracks`], ascending; never empty.
    pub tracks: Vec<usize>,
}

/// A book on the axis of the order of publication.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimelineBook {
    /// Folder under `baende/`.
    pub folder: String,
    /// `Band <n>`, without `band` the name of the folder.
    pub label: String,
    /// Slot of its first chapter; with no chapters the slot the next book starts at.
    pub first_slot: usize,
    /// Number of its chapters.
    pub slots: usize,
}

/// A mark on the axis of the story time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimelineTick {
    /// Day number in the calendar.
    pub day: i64,
    /// The year, as the calendar writes it.
    pub label: String,
}

/// An entry a track stands for.
type TrackKey = (EntryKind, String);

impl SeriesFolder {
    /// The timeline of the series. Never fails: without a readable calendar no item has a
    /// date, a series without chapters and events has no items and no tracks.
    #[must_use]
    pub fn timeline(&self) -> Timeline {
        let anchors = self.anchors();
        let index = BookIndex::new(&self.books);

        // Chapters by book folder and file, with their item index (also their slot).
        let mut chapter_at: HashMap<(&str, &str), usize> = HashMap::new();
        let mut first_slot_of: HashMap<&str, usize> = HashMap::new();
        let mut books = Vec::with_capacity(self.books.len());
        let mut chapters: Vec<(&BookFolder, &ChapterFile)> = Vec::new();
        for book in &self.books {
            let first_slot = chapters.len();
            if !book.chapters.is_empty() {
                first_slot_of.entry(&book.folder).or_insert(first_slot);
            }
            for chapter in &book.chapters {
                chapter_at
                    .entry((&book.folder, &chapter.file))
                    .or_insert(chapters.len());
                chapters.push((book, chapter));
            }
            books.push(TimelineBook {
                folder: book.folder.clone(),
                label: book_label(book),
                first_slot,
                slots: book.chapters.len(),
            });
        }

        // What every item lies on, as entries; the tracks follow from it.
        let mut keys: Vec<Vec<TrackKey>> = vec![Vec::new(); chapters.len()];

        // `pov` of a chapter; each name is resolved once.
        let resolver = self.resolver();
        let mut povs: HashMap<&str, Option<String>> = HashMap::new();
        for (at, (_, chapter)) in chapters.iter().enumerate() {
            let Some(pov) = chapter.chapter.pov.as_deref() else {
                continue;
            };
            let figure = povs
                .entry(pov)
                .or_insert_with(|| match resolver.resolve(pov) {
                    Resolution::Entry {
                        kind: EntryKind::Figure,
                        id,
                    } => Some(id),
                    _ => None,
                });
            if let Some(id) = figure {
                keys[at].push((EntryKind::Figure, id.clone()));
            }
        }

        // Wiki-links: chapter to figure or thread, event to thread, thread to event.
        let mut threads_of_event: HashMap<&str, Vec<&str>> = HashMap::new();
        for link in &self.links {
            let Resolution::Entry { kind, id } = &link.resolved else {
                continue;
            };
            match (&link.from, kind) {
                (LinkSource::Chapter { book, file }, EntryKind::Figure | EntryKind::Thread) => {
                    if let Some(&at) = chapter_at.get(&(book.as_str(), file.as_str())) {
                        keys[at].push((*kind, id.clone()));
                    }
                }
                (
                    LinkSource::Entry {
                        kind: EntryKind::Event,
                        id: event,
                    },
                    EntryKind::Thread,
                ) => threads_of_event.entry(event).or_default().push(id),
                (
                    LinkSource::Entry {
                        kind: EntryKind::Thread,
                        id: thread,
                    },
                    EntryKind::Event,
                ) => threads_of_event.entry(id).or_default().push(thread),
                _ => {}
            }
        }

        // `quelle` of a figure or thread that names a chapter.
        for entry in &self.entries {
            if !matches!(entry.kind, EntryKind::Figure | EntryKind::Thread) {
                continue;
            }
            for source in &entry.sources {
                let Some(SourcePlace {
                    book,
                    chapter: Some(file),
                }) = index.place(source)
                else {
                    continue;
                };
                if let Some(&at) = chapter_at.get(&(book.as_str(), file.as_str())) {
                    keys[at].push((entry.kind, entry.id.clone()));
                }
            }
        }

        let mut items: Vec<TimelineItem> = chapters
            .iter()
            .enumerate()
            .map(|(slot, (book, chapter))| {
                let mut span = self.chapter_story_span(chapter, &anchors);
                if span == StorySpan::Missing {
                    span = self.book_story_span(book, &anchors);
                }
                let date = match span {
                    StorySpan::Span(span) => Some(span),
                    StorySpan::Missing | StorySpan::Unreadable => None,
                };
                TimelineItem {
                    kind: ItemKind::Chapter,
                    name: chapter_name(chapter),
                    date_text: self.date_text(date.as_ref()),
                    date,
                    place: Some(SourcePlace {
                        book: book.folder.clone(),
                        chapter: Some(chapter.file.clone()),
                    }),
                    told_in: format!("{}, {}", book_label(book), chapter_label(chapter)),
                    slot: Some(slot),
                    tracks: Vec::new(),
                }
            })
            .collect();

        for event in self.events() {
            let date = match (event.date, event.end) {
                (Some(date), Some(end)) => date.through(&end).or(Some(date)),
                (date, _) => date,
            };
            // A source with a chapter says more than one with a book only, and a book
            // with chapters more than one without: only that one has a slot.
            let told = event
                .sources
                .iter()
                .find(|(_, place)| matches!(place, Some(p) if p.chapter.is_some()))
                .or_else(|| {
                    event.sources.iter().find(|(_, place)| {
                        matches!(place, Some(p) if first_slot_of.contains_key(p.book.as_str()))
                    })
                })
                .or_else(|| event.sources.iter().find(|(_, place)| place.is_some()))
                .or_else(|| event.sources.first());
            let (told_in, place) = told.cloned().unwrap_or_default();
            let slot = place.as_ref().and_then(|place| match &place.chapter {
                Some(file) => chapter_at
                    .get(&(place.book.as_str(), file.as_str()))
                    .copied(),
                None => first_slot_of.get(place.book.as_str()).copied(),
            });
            let mut on: Vec<TrackKey> = event
                .participants
                .iter()
                .filter_map(|named| match &named.resolved {
                    Resolution::Entry {
                        kind: EntryKind::Figure,
                        id,
                    } => Some((EntryKind::Figure, id.clone())),
                    _ => None,
                })
                .collect();
            if let Some(threads) = threads_of_event.get(event.id.as_str()) {
                on.extend(
                    threads
                        .iter()
                        .map(|id| (EntryKind::Thread, (*id).to_owned())),
                );
            }
            keys.push(on);
            items.push(TimelineItem {
                kind: ItemKind::Event,
                name: event.name,
                date_text: self.date_text(date.as_ref()),
                date,
                place,
                told_in,
                slot,
                tracks: Vec::new(),
            });
        }

        let tracks = self.tracks(&keys, &mut items);
        let ticks = self
            .calendar
            .as_ref()
            .map(|calendar| ticks(calendar, &items))
            .unwrap_or_default();
        Timeline {
            tracks,
            items,
            books,
            slots: chapters.len(),
            ticks,
        }
    }

    /// The tracks that `keys` use, in their order, and for every item its tracks.
    fn tracks(&self, keys: &[Vec<TrackKey>], items: &mut [TimelineItem]) -> Vec<TimelineTrack> {
        let used: HashSet<&TrackKey> = keys.iter().flatten().collect();
        let mut tracks = Vec::new();
        let mut number: HashMap<TrackKey, usize> = HashMap::new();
        for (kind, track) in [
            (EntryKind::Figure, TrackKind::Figure),
            (EntryKind::Thread, TrackKind::Thread),
        ] {
            for entry in self.entries.iter().filter(|e| e.kind == kind) {
                let key = (kind, entry.id.clone());
                if used.contains(&key) {
                    number.insert(key, tracks.len());
                    tracks.push(TimelineTrack {
                        kind: track,
                        id: entry.id.clone(),
                        name: entry.name.clone(),
                    });
                }
            }
        }
        let rest = tracks.len();
        let mut rest_used = false;
        for (item, keys) in items.iter_mut().zip(keys) {
            let mut on: Vec<usize> = keys.iter().filter_map(|k| number.get(k).copied()).collect();
            on.sort_unstable();
            on.dedup();
            if on.is_empty() {
                on.push(rest);
                rest_used = true;
            }
            item.tracks = on;
        }
        if rest_used {
            tracks.push(TimelineTrack {
                kind: TrackKind::Rest,
                id: String::new(),
                name: REST_TRACK.to_owned(),
            });
        }
        tracks
    }

    fn date_text(&self, date: Option<&DateSpan>) -> String {
        match (&self.calendar, date) {
            (Some(calendar), Some(date)) if date.first == date.last => calendar.format(date.first),
            (Some(calendar), Some(date)) => format!(
                "{} bis {}",
                calendar.format(date.first),
                calendar.format(date.last)
            ),
            _ => String::new(),
        }
    }
}

/// `Band <n>`, without `band` the name of the folder.
fn book_label(book: &BookFolder) -> String {
    book.book
        .as_ref()
        .and_then(|b| b.number.as_deref())
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map_or_else(|| book.folder.clone(), |n| format!("Band {n}"))
}

/// `kapitel` of the chapter without blanks at its edges, if it has one.
fn chapter_number(chapter: &ChapterFile) -> Option<&str> {
    chapter
        .chapter
        .number
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
}

/// `Kapitel <n>` for a number, the value itself for a word such as `Prolog`, without
/// `kapitel` the file name.
fn chapter_label(chapter: &ChapterFile) -> String {
    match chapter_number(chapter) {
        Some(n) if n.starts_with(|c: char| c.is_ascii_digit()) => format!("Kapitel {n}"),
        Some(n) => n.to_owned(),
        None => chapter.file.clone(),
    }
}

/// The title of the chapter, without one its [`chapter_label`].
fn chapter_name(chapter: &ChapterFile) -> String {
    chapter
        .chapter
        .title
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map_or_else(|| chapter_label(chapter), str::to_owned)
}

/// Marks at the starts of the years the dated items reach over, at most [`MAX_TICKS`]:
/// with more years only every n-th. The first mark stands at the first day of the items
/// if their first year starts before it.
fn ticks(calendar: &Calendar, items: &[TimelineItem]) -> Vec<TimelineTick> {
    let dates = || items.iter().filter_map(|item| item.date.as_ref());
    let (Some(first), Some(last)) = (
        dates().map(|d| d.first).min(),
        dates().map(|d| d.last).max(),
    ) else {
        return Vec::new();
    };
    let (Ok(from), Ok(to)) = (calendar.day(first), calendar.day(last)) else {
        return Vec::new();
    };
    let years = to.year.saturating_sub(from.year).saturating_add(1);
    let max = MAX_TICKS as i64;
    let step = (years.saturating_add(max - 1) / max).max(1);
    let mut ticks = Vec::new();
    let mut year = from.year;
    while year <= to.year {
        let start = calendar.day_number(Day {
            year,
            section: 0,
            day: 1,
        });
        if let Ok(start) = start {
            let day = start.max(first);
            if day <= last {
                ticks.push(TimelineTick {
                    day,
                    label: calendar.year_label(year),
                });
            }
        }
        let Some(next) = year.checked_add(step) else {
            break;
        };
        year = next;
    }
    ticks
}
