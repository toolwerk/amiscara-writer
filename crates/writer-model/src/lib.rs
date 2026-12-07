//! Types and front matter schema of Amiscara Writer.
//!
//! Reads the text of `reihe.yml`, `band.yml`, chapters and almanac entries into typed
//! values with messages that name line and field. An entry also has its prose and the
//! named sections of its text; [`form`] describes the fixed form of every kind of entry.
//! [`calendar`] reads the calendar of a series and computes with dates in it.
//! [`folder`] loads a whole series folder and is the only module that reads files; none
//! writes them. Layout and fields are described for authors in `docs/format.md`.
//!
//! Identifiers are English, YAML keys and messages German.

pub mod book;
pub mod calendar;
pub mod chapter;
pub mod diagnostic;
pub mod entry;
pub mod folder;
pub mod form;
pub mod series;
pub mod testdaten;
mod yaml;

pub use book::{Book, BookStatus, StoryTime, read_book};
pub use calendar::{
    Anchors, Calendar, DateError, DateSpan, Day, Holiday, LAST_YEAR, Precision, Section,
    read_calendar,
};
pub use chapter::{Chapter, ChapterStage, read_chapter};
pub use diagnostic::{Diagnostic, Read, Severity};
pub use entry::{Entry, EntryDetails, EntryKind, EntrySection, EntryStage, read_entry};
pub use folder::{
    BookFolder, ChapterFile, LoadError, MAX_MARKDOWN_BYTES, Message, SeriesFolder, load_series,
};
pub use form::{Form, FormField, Need, ValueKind};
pub use series::{Dash, Quotes, Series, Typography, read_series};
pub use yaml::MAX_YAML_BYTES;

/// Whether `diagnostic` says that the YAML of the file cannot be read at all.
#[must_use]
pub fn is_unreadable(diagnostic: &Diagnostic) -> bool {
    diagnostic.severity == Severity::Error && diagnostic.message.starts_with(yaml::UNREADABLE)
}
