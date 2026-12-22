//! Types and front matter schema of Amiscara Writer.
//!
//! Reads the text of `reihe.yml`, `band.yml`, chapters and almanac entries into typed
//! values with messages that name line and field. An entry also has its prose and the
//! named sections of its text; [`form`] describes the fixed form of every kind of entry.
//! [`calendar`] reads the calendar of a series and computes with dates in it;
//! [`history`] reads the section `Verlauf` of an entry with it and says what holds at a
//! date.
//! [`event`] reads the events of a series with date or period, place, participants and
//! sources.
//! [`scene`] reads the scenes of a chapter, [`workshop`] its workshop and comments and
//! the manuscript text without them.
//! [`stats`] counts the words of that text, [`goal`] sets the word goals in `reihe.yml`
//! and `band.yml`, [`setting`] the typography and the calendar file in `reihe.yml`.
//! [`story`] says which period the story time of a book or chapter stands for.
//! [`style`] reads the style rules of a series from `reihe.yml`, [`mention`] the rules for
//! the names that are found in the chapters. [`prose`] says what of a chapter is text to be
//! read, [`name_forms`] in which cases a name of the almanac may stand there.
//! [`timeline`] puts the chapters and events of a series on tracks per figure and thread.
//! [`course`] follows a figure through the books: its appearances and what holds for it.
//! [`text`] counts lines the same way for every reader, [`yaml_quoted`] writes a text into
//! YAML the same way for every writer.
//! [`folder`] loads a whole series folder; [`wiki`] resolves its wiki-links `[[Name]]` to
//! entries, so that every entry knows the places that refer to it. [`entry_edit`] changes the text of an entry
//! field by field, [`entry_file`] creates entry files and saves those changes. [`reorder`]
//! puts the chapters of a book and the scenes of a chapter into another order.
//! [`writing_log`] keeps the words written per day, one file for each device. These three,
//! [`import`], which creates entries from Markdown and CSV files an author already has, and
//! [`convert`], which turns an existing book repository into a series folder, are the only
//! modules that write files. Layout and fields are described for authors in
//! `docs/format.md`.
//!
//! Identifiers are English, YAML keys and messages German.

pub mod book;
pub mod calendar;
pub mod card;
pub mod chapter;
pub mod convert;
pub mod course;
pub mod diagnostic;
pub mod entry;
pub mod entry_edit;
pub mod entry_file;
pub mod event;
pub mod folder;
pub mod form;
pub mod goal;
pub mod history;
pub mod import;
pub mod mention;
pub mod name_forms;
pub mod prose;
pub mod register;
pub mod reorder;
pub mod scene;
pub mod series;
pub mod setting;
pub mod stats;
pub mod story;
pub mod style;
pub mod testdaten;
pub mod text;
pub mod timeline;
pub mod wiki;
pub mod workshop;
pub mod writing_log;
mod yaml;

pub use yaml::quoted as yaml_quoted;

pub use book::{Book, BookStatus, StoryTime, read_book};
pub use calendar::{
    Anchors, Calendar, DateError, DateSpan, Day, Holiday, LAST_YEAR, Precision, Section,
    read_calendar,
};
pub use card::{CardAt, card_at};
pub use chapter::{Chapter, ChapterStage, read_chapter};
pub use course::{
    CourseAppearance, CourseBook, CourseFigure, CourseLine, CourseState, FigureCourse,
    FigureCourses,
};
pub use diagnostic::{Diagnostic, Read, Severity};
pub use entry::{Entry, EntryDetails, EntryKind, EntrySection, EntryStage, read_entry};
pub use entry_edit::{EditError, FieldValue, set_field, set_prose, set_section};
pub use entry_file::{EntryFile, EntryFileError, file_id};
pub use event::{Named, SeriesEvent, SourcePlace};
pub use folder::{
    ALMANAC, BOOK_FILE, BOOKS, BookFolder, ChapterFile, LoadError, MANUSCRIPT, MAX_MARKDOWN_BYTES,
    MAX_SERIES_BYTES, Message, ReadRefused, SERIES_FILE, SeriesFolder, load_series, read_text,
};
pub use form::{Form, FormField, Need, ValueKind};
pub use goal::{GoalError, set_book_word_goal, set_daily_word_goal};
pub use history::{
    HISTORY_SECTION, HistoryKind, HistoryLine, HistoryParts, HistoryRow, HistoryRowContent,
    MAX_HISTORY_LINES, StateLine, history_line, history_rows, read_history, state_at,
};
pub use mention::{MAX_MENTION_WORDS, MentionRules, STANDARD_TITLES};
pub use register::{
    FigureRegister, MAX_REGISTER_TITLE, RegisterBook, RegisterChapter, RegisterFigure, register_key,
};
pub use reorder::{
    ChapterMove, ExpectedChapter, KeptSource, MoveUndone, NumberChange, Renumbered, ReorderError,
    Reordered, SceneAt, Stage, TextStep, move_chapter, move_chapter_with, move_scene,
    move_scene_out, move_scene_to, move_scene_to_with, move_scene_with, reorder_chapters,
    reorder_chapters_back, reorder_chapters_with, take_back_texts, undo_move_chapter,
    undo_move_chapter_with,
};
pub use scene::{Scene, SceneInfo, read_scenes};
pub use series::{Dash, Quotes, Series, Typography, read_series};
pub use setting::{
    CALENDAR_KEY, MENTIONS_KEY, SettingError, add_ignored_name, add_mention_exception,
    set_calendar, set_typography, set_typography_rules,
};
pub use stats::{count_words, manuscript_words};
pub use story::{StorySpan, TextDates};
pub use style::{
    DialogueShare, MAX_FILLERS, MAX_FORBIDDEN, MAX_FORBIDDEN_CHARS, MAX_FORBIDDEN_WORDS,
    MAX_STYLE_RULES, MAX_STYLE_WORDS, STANDARD_FILLERS, StyleRule, StyleRules, word_char, word_key,
    word_len, words, words_at,
};
pub use timeline::{
    ChapterMention, ItemKind, MAX_SCENE_ITEMS, MAX_SCENE_PLACES, MAX_TICKS, REST_TRACK, Timeline,
    TimelineBook, TimelineItem, TimelineTick, TimelineTrack, TrackKind,
};
pub use wiki::{LinkSource, Resolution, Resolver, WikiLink};
pub use workshop::{Workshop, manuscript_text, read_workshop};
pub use writing_log::{
    LogDays, LogError, WritingLog, book_writing, has_writing_log, is_log_id, read_writing_log,
};
pub use yaml::MAX_YAML_BYTES;

/// A value of a file as Writer shows it in a message: control characters, line breaks and
/// characters that change the direction of text become blanks, and it is cut after 40
/// characters.
#[must_use]
pub fn shown(value: &str) -> String {
    yaml::shown(value)
}

/// `text` on one line for a message: control characters, line breaks and characters that
/// change the direction of text become blanks. Unlike [`shown`] it is not cut.
#[must_use]
pub fn one_line(text: &str) -> String {
    text.chars()
        .map(|c| if yaml::invisible(c) { ' ' } else { c })
        .collect()
}

/// Whether `diagnostic` says that the YAML of the file cannot be read at all.
#[must_use]
pub fn is_unreadable(diagnostic: &Diagnostic) -> bool {
    diagnostic.severity == Severity::Error && diagnostic.message.starts_with(yaml::UNREADABLE)
}
