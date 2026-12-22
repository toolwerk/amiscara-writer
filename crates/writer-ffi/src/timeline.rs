//! The timeline of a series for the Mac app: chapters, scenes and events on tracks per
//! figure and thread, with their days in the calendar and their slots in the order of
//! publication. The rules stay in `writer_model::timeline`; this only loads the folder,
//! brings the index of the mentions up to date and passes the values on. Writes nothing in
//! the series folder.

use std::path::Path;

use writer_index::{IndexError, MentionIndex};
use writer_model::{ChapterMention, SeriesFolder};

use crate::SeriesError;

/// The chapters, scenes and events of a series on tracks, mirrors `writer_model::Timeline`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SeriesTimeline {
    /// Figures, then threads, then the track for the rest; only tracks with items.
    pub tracks: Vec<TimelineTrack>,
    /// The chapters or their scenes in the order of the books, then the events.
    pub items: Vec<TimelineItem>,
    /// The books with their slots, in the order of the outline.
    pub books: Vec<TimelineBook>,
    /// Number of slots in the order of publication: one per chapter.
    pub slots: u32,
    /// Marks for the axis of the story time, by day.
    pub ticks: Vec<TimelineTick>,
    /// Why the mentions of the index are missing, for the author; empty if they are there.
    pub mention_problem: String,
    /// The mentions are not up to date yet, [`load_timeline`] brings them: the index is not
    /// current, as on the first opening or after a change of the almanac or of a decision,
    /// and the timeline comes with what it holds so as not to wait for every chapter to be
    /// read (only from [`load_timeline_at_once`]), or another program is writing the index,
    /// and the timeline comes with the mentions of the last finished update.
    pub mentions_pending: bool,
}

/// What a track stands for, mirrors `writer_model::TrackKind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum TimelineTrackKind {
    Figure,
    Thread,
    /// Items that belong to no figure and no thread.
    Rest,
}

/// A row of the timeline.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct TimelineTrack {
    pub kind: TimelineTrackKind,
    /// Id of the entry; empty for the rest.
    pub id: String,
    /// Name of the entry; for the rest the German name of that track.
    pub name: String,
}

/// What an item is, mirrors `writer_model::ItemKind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum TimelineItemKind {
    Chapter,
    /// A scene of a chapter whose scenes say who tells them or when they play.
    Scene,
    Event,
}

/// A chapter, a scene or an event on the timeline.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct TimelineItem {
    pub kind: TimelineItemKind,
    /// Title of the chapter, for a scene with its number, or name of the event.
    pub name: String,
    /// First day of its period in the calendar; `None` without a readable date.
    pub first_day: Option<i64>,
    /// Last day of its period (included); `None` exactly when `first_day` is.
    pub last_day: Option<i64>,
    /// The period for the author; empty without a date.
    pub date_text: String,
    /// Folder under `baende/` of the book that tells it; `None` for an event without a
    /// source that names a book of the series.
    pub book_folder: Option<String>,
    /// File name in `manuskript/` of the chapter that tells it; `None` if only the book
    /// is known.
    pub chapter_file: Option<String>,
    /// Number of the scene in its chapter, only for a scene.
    pub scene: Option<u32>,
    /// Where it is told, for the author; empty for an event without a source.
    pub told_in: String,
    /// Place in the order of publication, from 0.
    pub slot: Option<u32>,
    /// The part of the slot it takes, from 0: the scenes of a chapter share its slot.
    pub slot_part: u32,
    /// Number of parts of the slot; 1 for everything but a scene.
    pub slot_parts: u32,
    /// Indexes into `SeriesTimeline::tracks`, ascending; never empty.
    pub tracks: Vec<u32>,
    /// The tracks of `tracks` it lies on only because it mentions their entry, ascending.
    pub mentioned_only: Vec<u32>,
}

/// A book on the axis of the order of publication.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct TimelineBook {
    /// Folder under `baende/`.
    pub folder: String,
    /// `Band <n>`, without `band` the name of the folder.
    pub label: String,
    /// Slot of its first chapter.
    pub first_slot: u32,
    /// Number of its chapters.
    pub slots: u32,
}

/// A mark on the axis of the story time.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct TimelineTick {
    /// Day number in the calendar.
    pub day: i64,
    /// The year, as the calendar writes it.
    pub label: String,
}

/// A count of the core as the app takes it. A series never has more chapters or tracks
/// than fit; if it did, the largest value stands for it.
pub(crate) fn count(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

impl From<writer_model::Timeline> for SeriesTimeline {
    fn from(timeline: writer_model::Timeline) -> Self {
        Self {
            tracks: timeline
                .tracks
                .into_iter()
                .map(|track| TimelineTrack {
                    kind: match track.kind {
                        writer_model::TrackKind::Figure => TimelineTrackKind::Figure,
                        writer_model::TrackKind::Thread => TimelineTrackKind::Thread,
                        writer_model::TrackKind::Rest => TimelineTrackKind::Rest,
                    },
                    id: track.id,
                    name: track.name,
                })
                .collect(),
            items: timeline.items.into_iter().map(Into::into).collect(),
            books: timeline
                .books
                .into_iter()
                .map(|book| TimelineBook {
                    folder: book.folder,
                    label: book.label,
                    first_slot: count(book.first_slot),
                    slots: count(book.slots),
                })
                .collect(),
            slots: count(timeline.slots),
            ticks: timeline
                .ticks
                .into_iter()
                .map(|tick| TimelineTick {
                    day: tick.day,
                    label: tick.label,
                })
                .collect(),
            mention_problem: String::new(),
            mentions_pending: false,
        }
    }
}

impl From<writer_model::ItemKind> for TimelineItemKind {
    fn from(kind: writer_model::ItemKind) -> Self {
        match kind {
            writer_model::ItemKind::Chapter => Self::Chapter,
            writer_model::ItemKind::Scene => Self::Scene,
            writer_model::ItemKind::Event => Self::Event,
        }
    }
}

impl From<writer_model::TimelineItem> for TimelineItem {
    fn from(item: writer_model::TimelineItem) -> Self {
        let (book_folder, chapter_file) = match item.place {
            Some(place) => (Some(place.book), place.chapter),
            None => (None, None),
        };
        Self {
            kind: item.kind.into(),
            name: item.name,
            first_day: item.date.as_ref().map(|date| date.first),
            last_day: item.date.as_ref().map(|date| date.last),
            date_text: item.date_text,
            book_folder,
            chapter_file,
            scene: item.scene,
            told_in: item.told_in,
            slot: item.slot.map(count),
            slot_part: count(item.slot_part),
            slot_parts: count(item.slot_parts),
            tracks: item.tracks.into_iter().map(count).collect(),
            mentioned_only: item.mentioned_only.into_iter().map(count).collect(),
        }
    }
}

/// Loads the series folder at `path` and returns its timeline with the certain mentions of
/// the index in the cache folder of the user, which is brought up to date first. If another
/// program is writing the index longer than the index waits, the timeline comes with the
/// mentions of the last finished update and with `mentions_pending`. Writes nothing in the
/// series folder.
///
/// # Errors
///
/// If `path` is not a folder, cannot be read or has no `reihe.yml`. An index that cannot be
/// used is no error: the timeline comes without mentions and says why in `mention_problem`.
#[uniffi::export]
pub fn load_timeline(path: String) -> Result<SeriesTimeline, SeriesError> {
    load_timeline_in(&path, writer_index::cache_dir().as_deref())
}

/// [`load_timeline`] with the index in `cache_dir`; `None` stands for a system that names no
/// cache folder. For tests, which must not write in the cache folder of the user.
///
/// # Errors
///
/// Like [`load_timeline`].
#[doc(hidden)]
pub fn load_timeline_in(
    path: &str,
    cache_dir: Option<&Path>,
) -> Result<SeriesTimeline, SeriesError> {
    let folder = writer_model::load_series(Path::new(path))?;
    Ok(timeline_of(&folder, cache_dir))
}

/// Like [`load_timeline`], but without waiting for a build of the index: is it not current,
/// as on the first opening of a series (then empty) or after a change of the almanac or of
/// a decision, and has the series chapters, the timeline comes at once with the mentions
/// the index holds and with `mentions_pending`, and [`load_timeline`] brings the rest.
/// Neither does it wait for another program that writes the index: then the timeline comes
/// with the mentions of the last finished update and with `mentions_pending`. Otherwise it
/// is [`load_timeline`].
///
/// # Errors
///
/// Like [`load_timeline`].
#[uniffi::export]
pub fn load_timeline_at_once(path: String) -> Result<SeriesTimeline, SeriesError> {
    load_timeline_at_once_in(&path, writer_index::cache_dir().as_deref())
}

/// [`load_timeline_at_once`] with the index in `cache_dir`, like [`load_timeline_in`].
///
/// # Errors
///
/// Like [`load_timeline`].
#[doc(hidden)]
pub fn load_timeline_at_once_in(
    path: &str,
    cache_dir: Option<&Path>,
) -> Result<SeriesTimeline, SeriesError> {
    let folder = writer_model::load_series(Path::new(path))?;
    Ok(match mentions_at_once(&folder, cache_dir, false) {
        Ok(mentions) => timeline_with_mentions(&folder, &mentions),
        Err(problem) => timeline_with_problem(&folder, problem),
    })
}

/// The certain mentions of the series without waiting for a build of its index: is the
/// index not current ([`MentionIndex::is_current`]), as on the first opening or after a
/// change of the almanac or of a decision, and has the series chapters, they are those the
/// index holds now, without reading a chapter, and pending; [`certain_mentions`] with
/// waiting brings the rest. Else the index is brought up to date first, which reads only
/// changed chapters, unless another program is writing it. Wiki-links only `with_links`.
pub(crate) fn mentions_at_once(
    folder: &SeriesFolder,
    cache_dir: Option<&Path>,
    with_links: bool,
) -> Result<Mentions, String> {
    let cache_dir =
        cache_dir.ok_or_else(|| "Das System nennt keinen Ordner für den Index.".to_owned())?;
    // An index that cannot be opened is not pending: the caller says why it is missing.
    let Some(mut index) = open_index(cache_dir, folder)? else {
        return Ok(Mentions::later());
    };
    let has_chapters = folder.books.iter().any(|book| !book.chapters.is_empty());
    // An index that cannot be read counts as current; updating it says why.
    if has_chapters && !index.is_current(folder).unwrap_or(true) {
        return Ok(match read(&index, with_links) {
            Ok(list) => Mentions {
                list,
                pending: true,
            },
            Err(e) if e.is_busy() => Mentions::later(),
            Err(e) => return Err(e.to_string()),
        });
    }
    mentions_of(&mut index, folder, with_links, false)
}

/// The certain mentions `index` holds now; wiki-links only `with_links`.
fn read(index: &MentionIndex, with_links: bool) -> Result<Vec<ChapterMention>, IndexError> {
    if with_links {
        index.certain_places()
    } else {
        index.certain_names()
    }
}

/// The timeline of `folder` with `mentions`, pending if they are not up to date yet.
fn timeline_with_mentions(folder: &SeriesFolder, mentions: &Mentions) -> SeriesTimeline {
    let mut timeline: SeriesTimeline = folder.timeline_with(&mentions.list).into();
    timeline.mentions_pending = mentions.pending;
    timeline
}

/// The timeline of `folder` without mentions, with the reason why they are missing.
fn timeline_with_problem(folder: &SeriesFolder, problem: String) -> SeriesTimeline {
    let mut timeline: SeriesTimeline = folder.timeline_with(&[]).into();
    timeline.mention_problem = problem;
    timeline
}

/// The timeline of `folder` with the certain mentions of the index in `cache_dir`, brought
/// up to date first, or with the reason why they are missing.
fn timeline_of(folder: &SeriesFolder, cache_dir: Option<&Path>) -> SeriesTimeline {
    match certain_mentions(folder, cache_dir, false, true) {
        Ok(mentions) => timeline_with_mentions(folder, &mentions),
        Err(problem) => timeline_with_problem(folder, problem),
    }
}

/// The certain mentions of a series as the index holds them.
pub(crate) struct Mentions {
    pub(crate) list: Vec<ChapterMention>,
    /// The mentions are not up to date: the index is not current and was not rebuilt for
    /// this load, or another program is writing it, as a build started for an earlier load
    /// or `amiscara-writer index` may be. `list` is the state of the last finished update,
    /// and a later load brings the rest.
    pub(crate) pending: bool,
}

impl Mentions {
    /// None yet: the index could not even be read while another program writes it.
    fn later() -> Self {
        Self {
            list: Vec::new(),
            pending: true,
        }
    }
}

/// The certain mentions of the series after updating its index, or why there are none;
/// wiki-links only `with_links`. Waits for another program that writes the index only
/// with `wait`, and then no longer than the index waits.
pub(crate) fn certain_mentions(
    folder: &SeriesFolder,
    cache_dir: Option<&Path>,
    with_links: bool,
    wait: bool,
) -> Result<Mentions, String> {
    let cache_dir =
        cache_dir.ok_or_else(|| "Das System nennt keinen Ordner für den Index.".to_owned())?;
    match open_index(cache_dir, folder)? {
        Some(mut index) => mentions_of(&mut index, folder, with_links, wait),
        None => Ok(Mentions::later()),
    }
}

/// The index of `folder` in `cache_dir`; `None` if another program holds an index from
/// before the write-ahead log alone while it builds it, so that it cannot even be read.
/// Else why it cannot be opened.
fn open_index(cache_dir: &Path, folder: &SeriesFolder) -> Result<Option<MentionIndex>, String> {
    match MentionIndex::open(cache_dir, &folder.root) {
        Ok(index) => Ok(Some(index)),
        Err(e) if e.is_busy() => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

/// The certain mentions of `index` after updating it; wiki-links only `with_links`. If
/// another program is writing the index, they are those of the last finished update and
/// pending; with `wait` only after the time the index waits for that program.
fn mentions_of(
    index: &mut MentionIndex,
    folder: &SeriesFolder,
    with_links: bool,
    wait: bool,
) -> Result<Mentions, String> {
    let updated = if wait {
        match index.update(folder) {
            Ok(()) => Ok(true),
            Err(e) if e.is_busy() => Ok(false),
            Err(e) => Err(e),
        }
    } else {
        index.try_update(folder)
    }
    .map_err(|e| e.to_string())?;
    let list = match read(index, with_links) {
        Ok(list) => list,
        // An index from before the write-ahead log, which another program holds alone.
        Err(e) if e.is_busy() => return Ok(Mentions::later()),
        Err(e) => return Err(e.to_string()),
    };
    Ok(Mentions {
        list,
        pending: !updated,
    })
}
