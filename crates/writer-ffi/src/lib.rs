//! UniFFI wrapper of Amiscara Writer for the Mac app.
//!
//! Passes on the outline of a series folder: series, books and chapters with title,
//! number, stage, words and the time of the last change, the story time of a book, the typography rules and word goals of the series, and every message about the
//! folder as German text, and the chapter file open in the editor (`chapter`). The outline
//! logic stays in `writer-model`; `chapter` adds the steps of settling a conflict on top
//! of `writer_core::Document` (conflict copies, keeping or taking a version). `versions`
//! passes on snapshots and named versions of `writer_versions`, `reorder` the reordering
//! of chapters and scenes of `writer_model::reorder`, `timeline` the timeline of
//! `writer_model::timeline`, `course` the course of a figure through the books of
//! `writer_model::course`, `register` the register of the figures of `writer_model::register`. `almanac` passes on the forms of the entries, the entries
//! with their relations and appearances, and the file of an entry open for the changes
//! of its form. `import` passes on the import of Markdown and CSV files into the almanac
//! of `writer_model::import` and what the import sheet may offer as targets. `export` passes
//! on the manuscript (RTF) and the e-book (EPUB) of `writer_export`. `review` passes on the list of findings of `writer-check`
//! and what the author decides about a finding. `settings` passes on the settings a
//! series keeps in its `reihe.yml` (typography, calendar file). `names` passes on the
//! names of the almanac that `writer_index` finds in the text of the editor, with the
//! cards of their entries.

use std::path::Path;
use std::time::SystemTime;

mod almanac;
mod chapter;
mod course;
mod export;
mod goals;
mod import;
mod names;
mod register;
mod reorder;
mod review;
mod settings;
mod timeline;
mod versions;
mod writing_log;

pub use almanac::{
    Almanac, AlmanacEntry, EntryAppearance, EntryContent, EntryDocument, EntryFailure,
    EntryFieldValue, EntryForm, EntryFormField, EntryHistoryKind, EntryHistoryParts,
    EntryHistoryRow, EntryRef, EntryRelation, EntrySectionText, EntryType, FieldNeed, FieldType,
    FormValue, HistoryLineFailure, RelationDirection, entry_forms, history_line, history_rows,
    load_almanac,
};

pub use chapter::{
    ChapterDocument, DiskChangeKind, DiskListener, DocumentFailure, write_conflict_copy,
};
pub use versions::{
    SnapshotInfo, SnapshotScope, VersionChangeKind, VersionComparison, VersionDiffLine,
    VersionFailure, VersionFileChange, VersionLineKind, VersionLinePart, VersionRestored,
    VersionSide, compare_versions, create_snapshot, delete_snapshot, diff_version_file,
    list_snapshots, restore_snapshot,
};

pub use course::{
    CourseAppearance, CourseBook, CourseFigure, CourseLine, CourseLineKind, CourseState,
    FigureCourse, FigureCourses, load_figure_course, load_figure_course_at_once,
    load_figure_course_at_once_in, load_figure_course_in,
};
pub use export::{ExportFailure, ExportedFile, ManuscriptLayout, export_ebook, export_manuscript};
pub use goals::{GoalFailure, manuscript_word_count, set_book_word_goal, set_daily_word_goal};
pub use import::{
    ImportColumn, ImportColumnTarget, ImportConflict, ImportContent, ImportEntry, ImportFailure,
    ImportGroup, ImportKindTargets, ImportLabel, ImportLabelMapping, ImportLabelPart,
    ImportMapping, ImportOpenLink, ImportOutline, ImportPreview, ImportResult, ImportSkipped,
    ImportSource, ImportSourceSummary, ImportTarget, ImportTargetField, ImportTargets,
    import_apply, import_inspect, import_plan, import_targets,
};
pub use names::{
    CardField, CardStand, CardState, EntryCard, MAX_NAME_MARKS, NameMark, NameScanner,
    RecognizedNames, UnknownMark,
};
pub use register::{
    FigureRegister, RegisterBook, RegisterChapter, RegisterFigure, load_figure_register,
    load_figure_register_at_once, load_figure_register_at_once_in, load_figure_register_in,
};
pub use reorder::{
    ChapterMove, ChapterMoveUndone, ChapterRename, ChapterReorder, KeptSource, NumberChange,
    RenumberedChapter, ReorderFailure, ScenePlace, TextStep, move_chapter, move_scene,
    move_scene_back, move_scene_to, reorder_chapters, reorder_chapters_back, undo_move_chapter,
    undo_text_steps,
};
pub use review::{
    FindingChapter, FindingCheck, FindingMark, FindingMention, FindingScope, FindingSuggestion,
    LineAnchor, MentionCandidate, MentionPlace, ReviewFailure, ReviewFinding, SeriesReview,
    apply_finding_suggestion, decide_mention, finding_checks, forget_mention, line_of_finding,
    review_series, review_series_run, set_finding_intended,
};
pub use settings::{
    SettingFailure, add_series_mention_exception, set_series_calendar, set_series_typography,
};
pub use timeline::{
    SeriesTimeline, TimelineBook, TimelineItem, TimelineItemKind, TimelineTick, TimelineTrack,
    TimelineTrackKind, load_timeline, load_timeline_at_once, load_timeline_at_once_in,
    load_timeline_in,
};
pub use writing_log::{
    SeriesWritingLog, WritingLogFailure, book_writing, has_writing_log, read_writing_log,
};

uniffi::setup_scaffolding!();

/// Whether `name`, as the app passes it, is the plain name of a file or folder: one part
/// of a path, not empty, neither `.` nor `..`, without a separator of any system.
fn is_plain_name(name: &str) -> bool {
    Path::new(name).file_name().is_some_and(|n| n == name) && !name.contains(['/', '\\', '\0'])
}

/// Why a folder cannot be loaded as a series, mirrors `writer_model::LoadError`, or why a
/// part of it cannot be checked.
///
/// Flat: in Swift every case carries `message`, the German text of the core
/// (`Display`), ready to show to the author.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Error)]
#[uniffi(flat_error)]
pub enum SeriesError {
    /// There is no folder at the path.
    NotAFolder,
    /// The folder has no `reihe.yml`.
    NoSeriesFile,
    /// The folder cannot be read.
    Read { reason: String },
    /// The book or chapter to check is not in the folder (any more).
    ScopeGone,
}

impl std::fmt::Display for SeriesError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotAFolder => writer_model::LoadError::NotAFolder.fmt(f),
            Self::NoSeriesFile => writer_model::LoadError::NoSeriesFile.fmt(f),
            Self::Read { reason } => writer_model::LoadError::Read(reason.clone()).fmt(f),
            Self::ScopeGone => f.write_str(
                "Den gewählten Band oder das gewählte Kapitel gibt es im Reihenordner nicht mehr. Bitte die Reihe neu laden und erneut prüfen.",
            ),
        }
    }
}

impl std::error::Error for SeriesError {}

impl From<writer_model::LoadError> for SeriesError {
    fn from(err: writer_model::LoadError) -> Self {
        match err {
            writer_model::LoadError::NotAFolder => Self::NotAFolder,
            writer_model::LoadError::NoSeriesFile => Self::NoSeriesFile,
            writer_model::LoadError::Read(reason) => Self::Read { reason },
        }
    }
}

/// The outline of a series folder.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SeriesOutline {
    /// `titel` from `reihe.yml`; `None` if the file has errors that keep it from loading.
    pub title: Option<String>,
    /// `typografie` from `reihe.yml`; everything off if the file does not load.
    pub typography: SeriesTypography,
    /// `tagesziel_woerter` from `reihe.yml`.
    pub daily_word_goal: Option<u64>,
    /// `kalender` from `reihe.yml`: path of the calendar file relative to the series
    /// folder; `None` means the Gregorian calendar.
    pub calendar: Option<String>,
    /// Whether `reihe.yml` has an error about `kalender`, e.g. a path out of the series
    /// folder. With it `calendar` is `None` though the field is there.
    pub calendar_refused: bool,
    /// The books under `baende/`, in the order of their folder names.
    pub books: Vec<BookOutline>,
    /// Every message about the folder, in the order of the core.
    pub messages: Vec<SeriesMessage>,
}

/// Typography rules of the series for the editor, mirrors `writer_model::Typography`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct SeriesTypography {
    /// `anfuehrungszeichen`.
    pub quotes: QuoteStyle,
    /// `gedankenstrich`.
    pub dash: DashStyle,
}

/// Which quotation marks straight quotes become, mirrors `writer_model::Quotes`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum QuoteStyle {
    Off,
    German,
    French,
    Swiss,
}

/// Which dash a hyphen between blanks becomes, mirrors `writer_model::Dash`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum DashStyle {
    Off,
    EnDash,
    EmDash,
}

impl From<writer_model::Typography> for SeriesTypography {
    fn from(typography: writer_model::Typography) -> Self {
        Self {
            quotes: match typography.quotes {
                writer_model::Quotes::Off => QuoteStyle::Off,
                writer_model::Quotes::German => QuoteStyle::German,
                writer_model::Quotes::French => QuoteStyle::French,
                writer_model::Quotes::Swiss => QuoteStyle::Swiss,
            },
            dash: match typography.dash {
                writer_model::Dash::Off => DashStyle::Off,
                writer_model::Dash::EnDash => DashStyle::EnDash,
                writer_model::Dash::EmDash => DashStyle::EmDash,
            },
        }
    }
}

/// A book folder under `baende/`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct BookOutline {
    /// Name of the folder under `baende/`.
    pub folder: String,
    /// `band` from `band.yml`, as written; `None` without `band.yml`.
    pub number: Option<String>,
    /// `titel` from `band.yml`; `None` without `band.yml`.
    pub title: Option<String>,
    /// `status` from `band.yml`.
    pub status: Option<BookStatus>,
    /// `ziel_woerter` from `band.yml`.
    pub word_goal: Option<u64>,
    /// `erzaehlzeit.beginn` from `band.yml`, as written in the calendar of the series.
    pub story_start: Option<String>,
    /// `erzaehlzeit.ende` from `band.yml`, as written in the calendar of the series.
    pub story_end: Option<String>,
    /// The words of the manuscript text of all its chapters.
    pub words: u64,
    /// The chapters in `manuskript/`, in the order of their file names.
    pub chapters: Vec<ChapterOutline>,
}

/// A chapter file in `manuskript/`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ChapterOutline {
    /// File name with extension.
    pub file: String,
    /// `nummer` from the front matter, as written.
    pub number: Option<String>,
    /// `titel` from the front matter.
    pub title: Option<String>,
    /// `stand` from the front matter.
    pub stage: Option<ChapterStage>,
    /// The words of its manuscript text (without front matter, workshop and comments); 0
    /// if the file was not read.
    pub words: u64,
    /// When the file was last changed, as the file system says; `None` if it does not
    /// say. Filled by [`load_series`].
    pub modified: Option<SystemTime>,
    /// The scenes of the text, in order; empty if the file was not read.
    pub scenes: Vec<SceneOutline>,
}

/// A scene of a chapter.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SceneOutline {
    /// From 1.
    pub number: u32,
    /// The first words of its first paragraph, shortened with `…`.
    pub opening: String,
    /// Start of its first paragraph in editor units (UTF-16, a line break counts as one),
    /// counted in the text without a byte order mark at its start, the way the app loads
    /// the chapter into the editor. The core counts the mark as one unit; it is taken off
    /// here, so the app never needs to know.
    pub cursor: u64,
}

/// A message about a file or folder of the series.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct SeriesMessage {
    /// Relative to the series folder, parts joined with `/`. Parts that are no valid
    /// UTF-8 are converted lossily.
    pub path: String,
    pub severity: Severity,
    /// 1-based line in the file; `None` if the message is about the file as a whole.
    pub line: Option<u64>,
    /// The whole message in German, with path, line and field, as the core writes it.
    pub text: String,
}

/// How far a chapter is, mirrors `writer_model::ChapterStage`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ChapterStage {
    Sketch,
    Draft,
    Revised,
    Final,
}

impl From<writer_model::ChapterStage> for ChapterStage {
    fn from(stage: writer_model::ChapterStage) -> Self {
        match stage {
            writer_model::ChapterStage::Sketch => Self::Sketch,
            writer_model::ChapterStage::Draft => Self::Draft,
            writer_model::ChapterStage::Revised => Self::Revised,
            writer_model::ChapterStage::Final => Self::Final,
        }
    }
}

/// Where a book stands, mirrors `writer_model::BookStatus`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum BookStatus {
    Idea,
    Planning,
    Writing,
    Draft,
    Revision,
    Finished,
    /// Any other value, as written.
    Other {
        value: String,
    },
}

impl From<writer_model::BookStatus> for BookStatus {
    fn from(status: writer_model::BookStatus) -> Self {
        match status {
            writer_model::BookStatus::Idea => Self::Idea,
            writer_model::BookStatus::Planning => Self::Planning,
            writer_model::BookStatus::Writing => Self::Writing,
            writer_model::BookStatus::Draft => Self::Draft,
            writer_model::BookStatus::Revision => Self::Revision,
            writer_model::BookStatus::Finished => Self::Finished,
            writer_model::BookStatus::Other(value) => Self::Other { value },
        }
    }
}

/// How bad a message is, mirrors `writer_model::Severity`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum Severity {
    Error,
    Hint,
}

impl From<writer_model::Severity> for Severity {
    fn from(severity: writer_model::Severity) -> Self {
        match severity {
            writer_model::Severity::Error => Self::Error,
            writer_model::Severity::Hint => Self::Hint,
        }
    }
}

impl From<writer_model::SeriesFolder> for SeriesOutline {
    fn from(folder: writer_model::SeriesFolder) -> Self {
        let typography = folder
            .series
            .as_ref()
            .map(|series| series.typography)
            .unwrap_or_default()
            .into();
        let calendar_refused = folder.messages.iter().any(|m| {
            m.path == Path::new(writer_model::SERIES_FILE)
                && m.severity == writer_model::Severity::Error
                && m.field.as_deref() == Some(writer_model::CALENDAR_KEY)
        });
        Self {
            calendar_refused,
            calendar: folder
                .series
                .as_ref()
                .and_then(|series| series.calendar.clone()),
            daily_word_goal: folder
                .series
                .as_ref()
                .and_then(|series| series.daily_word_goal),
            title: folder.series.map(|series| series.title),
            typography,
            books: folder.books.into_iter().map(BookOutline::from).collect(),
            messages: folder.messages.iter().map(SeriesMessage::from).collect(),
        }
    }
}

impl From<writer_model::BookFolder> for BookOutline {
    fn from(folder: writer_model::BookFolder) -> Self {
        let words = folder.words();
        let (number, title, status, word_goal, story_time) = match folder.book {
            Some(book) => (
                book.number,
                Some(book.title),
                book.status.map(Into::into),
                book.word_goal,
                book.story_time,
            ),
            None => (None, None, None, None, writer_model::StoryTime::default()),
        };
        Self {
            folder: folder.folder,
            number,
            title,
            status,
            word_goal,
            story_start: story_time.start,
            story_end: story_time.end,
            words,
            chapters: folder
                .chapters
                .into_iter()
                .map(ChapterOutline::from)
                .collect(),
        }
    }
}

impl From<writer_model::ChapterFile> for ChapterOutline {
    fn from(file: writer_model::ChapterFile) -> Self {
        Self {
            file: file.file,
            number: file.chapter.number,
            title: file.chapter.title,
            stage: file.chapter.stage.map(Into::into),
            words: file.words,
            modified: None,
            scenes: file
                .scenes
                .into_iter()
                .map(|scene| SceneOutline::new(scene, file.byte_order_mark))
                .collect(),
        }
    }
}

impl SceneOutline {
    /// `byte_order_mark`: whether the chapter file begins with one.
    fn new(scene: writer_model::Scene, byte_order_mark: bool) -> Self {
        let mark = usize::from(byte_order_mark);
        Self {
            number: scene.number,
            opening: scene.opening_text,
            cursor: scene.opening.editor.start.saturating_sub(mark) as u64,
        }
    }
}

impl From<&writer_model::Message> for SeriesMessage {
    fn from(message: &writer_model::Message) -> Self {
        let path = message
            .path
            .components()
            .map(|c| c.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/");
        Self {
            path,
            severity: message.severity.into(),
            line: message.line.map(|line| line as u64),
            text: message.to_string(),
        }
    }
}

/// Loads the series folder at `path` and returns its outline, every chapter with the time
/// its file was last changed. Writes nothing.
///
/// # Errors
///
/// If `path` is not a folder, cannot be read or has no `reihe.yml`.
#[uniffi::export]
pub fn load_series(path: String) -> Result<SeriesOutline, SeriesError> {
    let folder = writer_model::load_series(Path::new(&path))?;
    let books = folder.root.join(writer_model::BOOKS);
    let mut outline = SeriesOutline::from(folder);
    for book in &mut outline.books {
        let manuscript = books.join(&book.folder).join(writer_model::MANUSCRIPT);
        for chapter in &mut book.chapters {
            // A file gone since the folder was read simply has no time; a link is not followed.
            chapter.modified = std::fs::symlink_metadata(manuscript.join(&chapter.file))
                .and_then(|data| data.modified())
                .ok();
        }
    }
    Ok(outline)
}

#[cfg(test)]
mod tests {
    use super::is_plain_name;

    #[test]
    fn a_plain_name_is_one_part_of_a_path() {
        for name in ["01-band", "mole.md", ".versteckt", "Übergabe am Kai", "..."] {
            assert!(is_plain_name(name), "{name}");
        }
        for name in [
            "", ".", "..", "/", "a/b", "a/", "/a", "a/.", "../a", "a\\b", "a\0",
        ] {
            assert!(!is_plain_name(name), "{name:?}");
        }
    }
}
