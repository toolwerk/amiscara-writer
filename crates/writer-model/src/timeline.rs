//! The timeline of a series: its chapters, scenes and events on tracks per figure and thread.
//!
//! [`crate::SeriesFolder::timeline`] gives every chapter, every scene that stands on its own
//! (a chapter whose scenes say who tells them or when they play) and every event its period in the
//! calendar of the series (story time) and its place in the order of the books and
//! chapters (order of publication). What the author wrote down counts for a track:
//! `pov`, `perspektive`, wiki-links, `beteiligte` and `quelle`. [`SeriesFolder::timeline_with`]
//! adds the certain mentions of the index of the series ([`ChapterMention`]); an item that lies
//! on a track only through them names it in [`TimelineItem::mentioned_only`]. The rules are
//! described for authors in `docs/format.md`, section "Zeitstrahl".

use std::cell::OnceCell;
use std::collections::HashMap;

use crate::calendar::{Calendar, DateSpan, Day};
use crate::entry::EntryKind;
use crate::event::{BookIndex, SourcePlace};
use crate::folder::{BookFolder, ChapterFile, SeriesFolder};
use crate::scene::Scene;
use crate::story::StorySpan;
use crate::wiki::{LinkSource, Resolution};

/// Name of the track for what belongs to no figure and no thread.
pub const REST_TRACK: &str = "Ohne Spur";

/// At most this many marks stand on the axis of the story time.
pub const MAX_TICKS: usize = 12;

/// A chapter with more scenes stays one item: they share the slot of the chapter, and more
/// would be too narrow to see and slow to draw.
pub const MAX_SCENE_ITEMS: usize = 50;

/// Characters of the name, place and date of a scene. A chapter has its texts once, its
/// scenes would repeat them.
const MAX_SCENE_TEXT: usize = 200;

/// Scenes stand at most this often on a track, over all chapters; a chapter whose scenes
/// would exceed it stays one item. A long series needs about a third.
pub const MAX_SCENE_PLACES: usize = 100_000;

/// The chapters and events of a series on tracks.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Timeline {
    /// Figures, then threads, each in the order of [`SeriesFolder::entries`], then the
    /// track for the rest; only tracks with at least one item.
    pub tracks: Vec<TimelineTrack>,
    /// The chapters or their scenes in the order of the books, then the events in the order of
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
    Scene,
    Event,
}

/// A chapter, a scene or an event on the timeline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimelineItem {
    pub kind: ItemKind,
    /// Title of the chapter, without one `Kapitel <n>` or the file name, for a
    /// scene with `, Szene <n>` behind it; name of the event.
    pub name: String,
    /// The period in the calendar. A scene without a date of its own has that of its chapter,
    /// a chapter with a single scene the date of that scene first. A chapter without story time of its own has that of its
    /// book; an event reaches from `datum` to `ende`. `None` if nothing readable is there.
    pub date: Option<DateSpan>,
    /// `date` for the author, such as `1. Mai 2026 bis 31. Mai 2026`; empty without a date.
    pub date_text: String,
    /// The chapter itself, or the book or chapter the first readable source of the event
    /// names: one with a chapter comes first, then one with a book that has chapters.
    pub place: Option<SourcePlace>,
    /// Number of the scene in its chapter ([`Scene::number`]) for [`ItemKind::Scene`].
    pub scene: Option<u32>,
    /// `place` for the author, such as `Band 1, Kapitel 2, Szene 3`; for an event its source as
    /// written. Empty if an event has no source.
    pub told_in: String,
    /// Place in the order of publication, from 0: the slot of the chapter, for a source
    /// that only names a book the slot of its first chapter.
    pub slot: Option<usize>,
    /// The part of the slot the item takes, from 0: the scenes of a chapter share its slot
    /// in equal parts. 0 for everything else.
    pub slot_part: usize,
    /// Number of parts of the slot; 1 for everything but a scene.
    pub slot_parts: usize,
    /// Indexes into [`Timeline::tracks`], ascending; never empty. What the author wrote down
    /// and the mentions together, every track once.
    pub tracks: Vec<usize>,
    /// The tracks of `tracks` the item lies on only because it mentions their entry,
    /// ascending; empty for an event.
    pub mentioned_only: Vec<usize>,
}

/// A place in a chapter that surely names a figure or thread, as the index of the mentions
/// finds it. The model does not read the index; the caller passes its places.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChapterMention {
    /// Folder of the book under `baende/`.
    pub book: String,
    /// File of the chapter in `manuskript/`.
    pub chapter: String,
    /// 1-based line in the whole file.
    pub line: usize,
    pub kind: EntryKind,
    /// Id of the entry.
    pub id: String,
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

/// How finely the chapters stand on the timeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Detail {
    /// Every chapter is one item.
    Chapters,
    /// The scenes of a chapter are items of their own if one of them says who tells it or
    /// when it plays.
    Scenes,
}

/// What a chapter or its scenes lie on, as indexes into [`SeriesFolder::entries`].
#[derive(Default)]
struct ChapterKeys {
    /// What counts for the whole chapter.
    shared: Vec<usize>,
    /// What counts for one scene only, one per scene; empty if the chapter is one item.
    scenes: Vec<Vec<usize>>,
    /// What the chapter mentions outside of its scenes, or anywhere if it is one item.
    mentioned_shared: Vec<usize>,
    /// What one scene mentions, one per scene as in `scenes`.
    mentioned_scenes: Vec<Vec<usize>>,
}

impl ChapterKeys {
    fn sort(&mut self) {
        fn sort_lists(shared: &mut Vec<usize>, scenes: &mut [Vec<usize>]) {
            shared.sort_unstable();
            shared.dedup();
            for own in scenes {
                own.sort_unstable();
                own.dedup();
                own.retain(|key| shared.binary_search(key).is_err());
            }
        }
        sort_lists(&mut self.shared, &mut self.scenes);
        sort_lists(&mut self.mentioned_shared, &mut self.mentioned_scenes);
        // A mention of what is written down at the same place adds nothing.
        let shared = &self.shared;
        self.mentioned_shared
            .retain(|key| shared.binary_search(key).is_err());
        for (at, named) in self.mentioned_scenes.iter_mut().enumerate() {
            let own = self.scenes.get(at).map_or(&[][..], Vec::as_slice);
            named.retain(|key| {
                shared.binary_search(key).is_err() && own.binary_search(key).is_err()
            });
        }
    }

    /// How often the scenes lie on a track at most, after [`ChapterKeys::sort`].
    fn places(&self) -> usize {
        let shared = self.shared.len() + self.mentioned_shared.len();
        let mentioned = |at: usize| self.mentioned_scenes.get(at).map_or(0, Vec::len);
        let places = |(at, own): (usize, &Vec<usize>)| (own.len() + mentioned(at) + shared).max(1);
        self.scenes.iter().enumerate().map(places).sum()
    }

    /// Makes the chapter one item: what its scenes lie on counts for all of it.
    fn join_scenes(&mut self) {
        let own = std::mem::take(&mut self.scenes);
        self.shared.extend(own.into_iter().flatten());
        let mentioned = std::mem::take(&mut self.mentioned_scenes);
        self.mentioned_shared
            .extend(mentioned.into_iter().flatten());
    }
}

/// The scene of `scenes` that `line` stands in, if it stands in one.
fn scene_at(scenes: &[Scene], line: usize) -> Option<usize> {
    let scene = scenes.partition_point(|s| s.last_line < line);
    scenes
        .get(scene)
        .is_some_and(|s| s.first_line <= line)
        .then_some(scene)
}

/// Whether the scenes of `chapter` can stand on the timeline one by one: there are at least
/// two and at most [`MAX_SCENE_ITEMS`], and one of them says who tells it or when it plays.
fn has_scene_items(chapter: &ChapterFile) -> bool {
    (2..=MAX_SCENE_ITEMS).contains(&chapter.scenes.len())
        && chapter.scenes.iter().any(|scene| {
            scene.info.as_ref().is_some_and(|info| {
                let time = &info.story_time;
                info.perspective.is_some() || time.start.is_some() || time.end.is_some()
            })
        })
}

/// `text` for one of many scenes, cut after [`MAX_SCENE_TEXT`] characters.
fn brief(text: &str) -> String {
    match text.char_indices().nth(MAX_SCENE_TEXT) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_owned(),
    }
}

fn perspective(scene: &Scene) -> Option<&str> {
    scene.info.as_ref()?.perspective.as_deref()
}

impl SeriesFolder {
    /// The timeline of the series. Never fails: without a readable calendar no item has a
    /// date, a series without chapters and events has no items and no tracks.
    #[must_use]
    pub fn timeline(&self) -> Timeline {
        self.timeline_with(&[])
    }

    /// The timeline with the certain `mentions` of figures and threads: a chapter, or the
    /// scene a mention stands in, lies on the track of the entry as well. Mentions of other
    /// kinds, of chapters or entries the series does not have, change nothing.
    #[must_use]
    pub fn timeline_with(&self, mentions: &[ChapterMention]) -> Timeline {
        self.timeline_in(Detail::Scenes, mentions)
    }

    /// The timeline with every chapter as one item and the certain `mentions`; it lies also
    /// on the tracks of the perspectives its scenes name.
    pub(crate) fn chapter_timeline_with(&self, mentions: &[ChapterMention]) -> Timeline {
        self.timeline_in(Detail::Chapters, mentions)
    }

    fn timeline_in(&self, detail: Detail, mentions: &[ChapterMention]) -> Timeline {
        let anchors = self.anchors();
        let index = BookIndex::new(&self.books);

        // Chapters by book folder and file, with their slot.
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

        // The figures and threads by kind and id, with their index in `self.entries`.
        let mut entry_at: HashMap<(EntryKind, &str), usize> = HashMap::new();
        for (at, entry) in self.entries.iter().enumerate() {
            if matches!(entry.kind, EntryKind::Figure | EntryKind::Thread) {
                entry_at.entry((entry.kind, &entry.id)).or_insert(at);
            }
        }

        let (of_chapters, threads_of_event) =
            self.chapter_keys(&chapters, &chapter_at, &entry_at, &index, detail, mentions);

        // What every item lies on, written down and mentioned; the tracks follow from it.
        let mut keys: Vec<Vec<usize>> = Vec::new();
        let mut mentioned: Vec<Vec<usize>> = Vec::new();
        let mut items: Vec<TimelineItem> = Vec::new();
        for (slot, ((book, chapter), on)) in chapters.iter().zip(of_chapters).enumerate() {
            let place = SourcePlace {
                book: book.folder.clone(),
                chapter: Some(chapter.file.clone()),
            };
            let name = chapter_name(chapter);
            let told_in = format!("{}, {}", book_label(book), chapter_label(chapter));
            // Read once for all scenes, and only if one needs it.
            let span = OnceCell::new();
            let of_chapter = || {
                let read = || match self.chapter_story_span(chapter, &anchors) {
                    StorySpan::Missing => self.book_story_span(book, &anchors),
                    span => span,
                };
                span.get_or_init(read).clone()
            };
            let of_scene = |scene: &Scene| match self.scene_story_span(scene, &anchors) {
                StorySpan::Missing => of_chapter(),
                span => span,
            };
            let item = |scene: Option<(usize, &Scene)>, span: StorySpan| {
                let date = match span {
                    StorySpan::Span(span) => Some(span),
                    StorySpan::Missing | StorySpan::Unreadable => None,
                };
                let number = scene.map(|(_, scene)| scene.number);
                let with_scene = |text: &str| match number {
                    Some(number) => format!("{}, Szene {number}", brief(text)),
                    None => text.to_owned(),
                };
                let date_text = self.date_text(date.as_ref());
                TimelineItem {
                    kind: match number {
                        Some(_) => ItemKind::Scene,
                        None => ItemKind::Chapter,
                    },
                    name: with_scene(&name),
                    date_text: match number {
                        Some(_) => brief(&date_text),
                        None => date_text,
                    },
                    date,
                    place: Some(place.clone()),
                    scene: number,
                    told_in: with_scene(&told_in),
                    slot: Some(slot),
                    slot_part: scene.map_or(0, |(part, _)| part),
                    slot_parts: scene.map_or(1, |_| chapter.scenes.len()),
                    tracks: Vec::new(),
                    mentioned_only: Vec::new(),
                }
            };
            if on.scenes.is_empty() {
                items.push(match chapter.scenes.as_slice() {
                    [only] => item(None, of_scene(only)),
                    _ => item(None, of_chapter()),
                });
                keys.push(on.shared);
                mentioned.push(on.mentioned_shared);
            } else {
                let mut named = on.mentioned_scenes.into_iter();
                for ((part, scene), mut own) in chapter.scenes.iter().enumerate().zip(on.scenes) {
                    items.push(item(Some((part, scene)), of_scene(scene)));
                    own.extend(&on.shared);
                    keys.push(own);
                    let mut own = named.next().unwrap_or_default();
                    own.extend(&on.mentioned_shared);
                    mentioned.push(own);
                }
            }
        }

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
            let mut on: Vec<usize> = event
                .participants
                .iter()
                .filter_map(|named| match &named.resolved {
                    Resolution::Entry {
                        kind: EntryKind::Figure,
                        id,
                    } => entry_at.get(&(EntryKind::Figure, id.as_str())).copied(),
                    _ => None,
                })
                .collect();
            if let Some(threads) = threads_of_event.get(event.id.as_str()) {
                on.extend(threads);
            }
            keys.push(on);
            mentioned.push(Vec::new());
            items.push(TimelineItem {
                kind: ItemKind::Event,
                name: event.name,
                date_text: self.date_text(date.as_ref()),
                date,
                place,
                scene: None,
                told_in,
                slot,
                slot_part: 0,
                slot_parts: 1,
                tracks: Vec::new(),
                mentioned_only: Vec::new(),
            });
        }

        let tracks = self.tracks(&keys, &mentioned, &mut items);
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

    /// What every chapter of `chapters` lies on and mentions, sorted, and the threads of every
    /// event by its id. A chapter whose scenes would exceed [`MAX_SCENE_PLACES`] is one item.
    fn chapter_keys<'a>(
        &'a self,
        chapters: &[(&'a BookFolder, &'a ChapterFile)],
        chapter_at: &HashMap<(&str, &str), usize>,
        entry_at: &HashMap<(EntryKind, &str), usize>,
        index: &BookIndex,
        detail: Detail,
        mentions: &[ChapterMention],
    ) -> (Vec<ChapterKeys>, HashMap<&'a str, Vec<usize>>) {
        let mut keys: Vec<ChapterKeys> = Vec::with_capacity(chapters.len());

        // `pov` and `perspektive`; each name is resolved once.
        let resolver = self.resolver();
        let mut figures: HashMap<&str, Option<usize>> = HashMap::new();
        let mut figure = |name: Option<&'a str>| -> Option<usize> {
            let name = name?;
            *figures
                .entry(name)
                .or_insert_with(|| match resolver.resolve(name) {
                    Resolution::Entry {
                        kind: EntryKind::Figure,
                        id,
                    } => entry_at.get(&(EntryKind::Figure, id.as_str())).copied(),
                    _ => None,
                })
        };
        for (_, chapter) in chapters {
            let pov = chapter.chapter.pov.as_deref();
            let mut on = ChapterKeys::default();
            if detail == Detail::Scenes && has_scene_items(chapter) {
                let of_scene = |scene| figure(perspective(scene).or(pov)).into_iter().collect();
                on.scenes = chapter.scenes.iter().map(of_scene).collect();
                on.mentioned_scenes = vec![Vec::new(); chapter.scenes.len()];
            } else if let [only] = chapter.scenes.as_slice() {
                on.shared.extend(figure(perspective(only).or(pov)));
            } else {
                on.shared.extend(figure(pov));
                for scene in &chapter.scenes {
                    on.shared.extend(figure(perspective(scene)));
                }
            }
            keys.push(on);
        }

        // Wiki-links: chapter to figure or thread, event to thread, thread to event.
        let mut threads_of_event: HashMap<&str, Vec<usize>> = HashMap::new();
        for link in &self.links {
            let Resolution::Entry { kind, id } = &link.resolved else {
                continue;
            };
            let entry = |id: &str, kind| entry_at.get(&(kind, id)).copied();
            match (&link.from, kind) {
                (LinkSource::Chapter { book, file }, EntryKind::Figure | EntryKind::Thread) => {
                    if let Some(&at) = chapter_at.get(&(book.as_str(), file.as_str()))
                        && let Some(entry) = entry(id, *kind)
                    {
                        let on = &mut keys[at];
                        // The scene the link stands in; the workshop belongs to none.
                        let scene = scene_at(&chapters[at].1.scenes, link.line);
                        match scene.and_then(|scene| on.scenes.get_mut(scene)) {
                            Some(own) => own.push(entry),
                            None => on.shared.push(entry),
                        }
                    }
                }
                (
                    LinkSource::Entry {
                        kind: EntryKind::Event,
                        id: event,
                    },
                    EntryKind::Thread,
                ) => threads_of_event
                    .entry(event)
                    .or_default()
                    .extend(entry(id, EntryKind::Thread)),
                (
                    LinkSource::Entry {
                        kind: EntryKind::Thread,
                        id: thread,
                    },
                    EntryKind::Event,
                ) => threads_of_event
                    .entry(id)
                    .or_default()
                    .extend(entry(thread, EntryKind::Thread)),
                _ => {}
            }
        }

        // `quelle` of a figure or thread that names a chapter.
        for (at_entry, entry) in self.entries.iter().enumerate() {
            if !matches!(entry.kind, EntryKind::Figure | EntryKind::Thread) {
                continue;
            }
            for source in &entry.sources {
                if let Some(SourcePlace {
                    book,
                    chapter: Some(file),
                }) = index.place(source)
                    && let Some(&at) = chapter_at.get(&(book.as_str(), file.as_str()))
                {
                    keys[at].shared.push(at_entry);
                }
            }
        }

        // Certain mentions in the index, like a link in the chapter.
        for mention in mentions {
            if !matches!(mention.kind, EntryKind::Figure | EntryKind::Thread) {
                continue;
            }
            let (Some(&at), Some(&entry)) = (
                chapter_at.get(&(mention.book.as_str(), mention.chapter.as_str())),
                entry_at.get(&(mention.kind, mention.id.as_str())),
            ) else {
                continue;
            };
            let on = &mut keys[at];
            let scene = scene_at(&chapters[at].1.scenes, mention.line);
            match scene.and_then(|scene| on.mentioned_scenes.get_mut(scene)) {
                Some(own) => own.push(entry),
                None => on.mentioned_shared.push(entry),
            }
        }

        let mut room = MAX_SCENE_PLACES;
        for (on, (_, chapter)) in keys.iter_mut().zip(chapters) {
            on.sort();
            let places = on.places();
            if places > room {
                on.join_scenes();
                on.shared.extend(figure(chapter.chapter.pov.as_deref()));
                on.sort();
            } else {
                room -= places;
            }
        }
        (keys, threads_of_event)
    }

    /// The tracks that `keys` and `mentioned` use, in their order, and for every item its
    /// tracks.
    fn tracks(
        &self,
        keys: &[Vec<usize>],
        mentioned: &[Vec<usize>],
        items: &mut [TimelineItem],
    ) -> Vec<TimelineTrack> {
        let mut used = vec![false; self.entries.len()];
        for &key in keys.iter().chain(mentioned).flatten() {
            used[key] = true;
        }
        let mut tracks = Vec::new();
        // The track of every entry that has one.
        let mut number = vec![0; self.entries.len()];
        for (kind, track) in [
            (EntryKind::Figure, TrackKind::Figure),
            (EntryKind::Thread, TrackKind::Thread),
        ] {
            for (at, entry) in self.entries.iter().enumerate() {
                if entry.kind == kind && used[at] {
                    number[at] = tracks.len();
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
        for ((item, keys), named) in items.iter_mut().zip(keys).zip(mentioned) {
            let mut on: Vec<usize> = keys.iter().map(|&key| number[key]).collect();
            on.sort_unstable();
            on.dedup();
            let mut only: Vec<usize> = named
                .iter()
                .map(|&key| number[key])
                .filter(|track| on.binary_search(track).is_err())
                .collect();
            only.sort_unstable();
            only.dedup();
            on.extend(&only);
            on.sort_unstable();
            if on.is_empty() {
                on.push(rest);
                rest_used = true;
            }
            item.tracks = on;
            item.mentioned_only = only;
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

    /// `date` as the author reads it: one day, or "<erster> bis <letzter>"; empty without a
    /// date or a readable calendar.
    #[must_use]
    pub fn date_text(&self, date: Option<&DateSpan>) -> String {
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
pub(crate) fn book_label(book: &BookFolder) -> String {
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
pub(crate) fn chapter_name(chapter: &ChapterFile) -> String {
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
