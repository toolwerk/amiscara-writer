//! The story time of a book, chapter or scene, read in the calendar of the series.

use crate::book::StoryTime;
use crate::calendar::{Anchors, Calendar, DateError, DateSpan};
use crate::folder::{BookFolder, ChapterFile, SeriesFolder};
use crate::scene::Scene;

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
