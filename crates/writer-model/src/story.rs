//! The story time of a book, chapter or scene, read in the calendar of the series.

use std::path::Path;

use crate::book::StoryTime;
use crate::calendar::{Anchors, Calendar, DateError, DateSpan};
use crate::chapter::read_chapter;
use crate::folder::{BOOKS, BookFolder, ChapterFile, SeriesFolder};
use crate::scene::{SCENE_DATE, SCENE_END, Scene, read_scenes};

/// The story time of a book, chapter or scene as far as Writer can read it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StorySpan {
    /// There is no `erzaehlzeit`, or it has neither `beginn` nor `ende`; for a scene, there
    /// is neither `datum` nor `ende`.
    Missing,
    /// Something is written that Writer cannot read as a period.
    Unreadable,
    /// From `beginn` (`datum` of a scene) to `ende`; if one is missing, the other stands for both.
    Span(DateSpan),
}

impl SeriesFolder {
    /// The story time in the `band.yml` of `book`, with the anchors of
    /// [`SeriesFolder::anchors`]. Without a `band.yml` that gives a book it is missing. A
    /// book must not refer to a book, so `Band <n>` is unreadable here.
    #[must_use]
    pub fn book_story_span(&self, book: &BookFolder, anchors: &Anchors) -> StorySpan {
        book.book.as_ref().map_or(StorySpan::Missing, |b| {
            self.story_span(&b.story_time, anchors, true)
        })
    }

    /// The story time of `chapter` itself, without that of its book, with the anchors of
    /// [`SeriesFolder::anchors`]. If the whole front matter cannot be read, the story time
    /// is unreadable if the YAML error lies in its line, else missing.
    #[must_use]
    pub fn chapter_story_span(&self, chapter: &ChapterFile, anchors: &Anchors) -> StorySpan {
        self.story_span(&chapter.chapter.story_time, anchors, false)
    }

    /// The story time of `scene` itself, without that of its chapter, with the anchors of
    /// [`SeriesFolder::anchors`].
    #[must_use]
    pub fn scene_story_span(&self, scene: &Scene, anchors: &Anchors) -> StorySpan {
        scene.info.as_ref().map_or(StorySpan::Missing, |info| {
            self.story_span(&info.story_time, anchors, false)
        })
    }

    fn story_span(&self, time: &StoryTime, anchors: &Anchors, of_book: bool) -> StorySpan {
        match &self.calendar {
            Some(calendar) => read_span(calendar, time, anchors, of_book),
            None if *time == StoryTime::default() => StorySpan::Missing,
            None => StorySpan::Unreadable,
        }
    }
}

/// The start or end of a story time as a date.
pub(crate) fn story_date(
    calendar: &Calendar,
    text: &str,
    anchors: &Anchors,
    of_book: bool,
) -> Result<DateSpan, DateError> {
    let span = calendar.parse_date(text, anchors)?;
    // A book must not refer to another book; a chapter or scene may.
    if of_book && span.anchor.is_some() {
        return Err(DateError(
            "In der Erzählzeit eines Bandes ist kein `Band <n>` erlaubt.".to_owned(),
        ));
    }
    Ok(span)
}

/// `time` as a period in `calendar`; also decides whether `Band <n>` may refer to it.
pub(crate) fn read_span(
    calendar: &Calendar,
    time: &StoryTime,
    anchors: &Anchors,
    of_book: bool,
) -> StorySpan {
    if time.malformed {
        return StorySpan::Unreadable;
    }
    let read = |text: &Option<String>| {
        text.as_deref()
            .map(|t| story_date(calendar, t, anchors, of_book))
            .transpose()
    };
    let span = match (read(&time.start), read(&time.end)) {
        (Ok(None), Ok(None)) => return StorySpan::Missing,
        (Ok(Some(start)), Ok(Some(end))) if start != end => start.through(&end),
        (Ok(Some(one)), Ok(_)) | (Ok(None), Ok(Some(one))) => Some(one),
        _ => None,
    };
    span.map_or(StorySpan::Unreadable, StorySpan::Span)
}

/// The story times of a chapter text as the editor shows it: that of the chapter and that
/// of each scene. See [`SeriesFolder::text_scene_dates`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextDates {
    /// The story time of the chapter in the text; if it has none, that of its book.
    pub chapter: StorySpan,
    /// Each scene with a date of its own or an unreadable one, as bytes of the text, by
    /// their start; a scene without a date is left out and gets `chapter`.
    pub scenes: Vec<(std::ops::Range<usize>, StorySpan)>,
}

impl TextDates {
    /// The story time at the byte `byte` of the text: in a scene with a date of its own its
    /// date, elsewhere that of the chapter.
    #[must_use]
    pub fn at(&self, byte: usize) -> &StorySpan {
        let after = self
            .scenes
            .partition_point(|(bytes, _)| bytes.start <= byte);
        match after.checked_sub(1).map(|at| &self.scenes[at]) {
            Some((bytes, span)) if byte < bytes.end => span,
            _ => &self.chapter,
        }
    }
}

impl SeriesFolder {
    /// The story times in `text`, the chapter at `chapter` (relative to the series folder,
    /// `baende/<band>/manuskript/<datei>`) as the editor shows it, also unsaved: the story
    /// time of its front matter, without one that of its book, and the date of each scene.
    /// A scene with an unreadable date stays unreadable and does not fall back to the
    /// chapter. A book the series does not know has no story time.
    #[must_use]
    pub fn text_scene_dates(&self, chapter: &Path, text: &str, anchors: &Anchors) -> TextDates {
        let book = chapter
            .strip_prefix(BOOKS)
            .ok()
            .and_then(|rest| rest.components().next())
            .and_then(|folder| {
                self.books
                    .iter()
                    .find(|book| std::ffi::OsStr::new(&book.folder) == folder.as_os_str())
            });
        let own = read_chapter(text).value.map_or(StorySpan::Missing, |c| {
            self.story_span(&c.story_time, anchors, false)
        });
        let chapter = match own {
            StorySpan::Missing => book.map_or(StorySpan::Missing, |book| {
                self.book_story_span(book, anchors)
            }),
            span => span,
        };
        // Most chapters have no dates of scenes; their text is not read a second time.
        let may_have_dates =
            text.contains("<!--") && (text.contains(SCENE_DATE) || text.contains(SCENE_END));
        let scenes = if may_have_dates {
            read_scenes(text)
                .iter()
                .filter_map(|scene| match self.scene_story_span(scene, anchors) {
                    StorySpan::Missing => None,
                    span => Some((scene.pos.bytes.start..scene.pos.bytes.end, span)),
                })
                .collect()
        } else {
            Vec::new()
        };
        TextDates { chapter, scenes }
    }
}
