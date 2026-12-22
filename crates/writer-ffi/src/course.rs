//! The course of a figure through the books for the Mac app: the figures to choose from,
//! and for one of them its appearances per book and what holds for it there. The rules stay in `writer_model::course`; this only
//! loads the folder and passes the values on. Writes nothing.

use std::path::Path;

use crate::SeriesError;
use crate::timeline::{TimelineItemKind, certain_mentions, count, mentions_at_once};

/// The figures of a series and the course of one of them, mirrors
/// `writer_model::FigureCourses`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FigureCourses {
    /// Every figure of the almanac, in its order.
    pub figures: Vec<CourseFigure>,
    /// The course of the figure asked for; `None` only without figures.
    pub course: Option<FigureCourse>,
    /// Why the mentions of the index are missing, for the author; empty if they are there.
    pub mention_problem: String,
    /// The mentions are not up to date yet, [`load_figure_course`] brings them: the index
    /// is not current (only from [`load_figure_course_at_once`]) or another program is
    /// writing it, and the course comes with the mentions the index holds.
    pub mentions_pending: bool,
}

/// A figure to choose from.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CourseFigure {
    /// Id of the figure.
    pub id: String,
    /// Name of the figure.
    pub name: String,
    /// Number of its appearances, chapters that only mention it included.
    pub appearances: u32,
}

/// The line of one figure over all books, mirrors `writer_model::FigureCourse`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FigureCourse {
    /// Id of the figure.
    pub id: String,
    /// Name of the figure.
    pub name: String,
    /// The readable lines of the history of the figure, in the order of the file. The
    /// books refer to them by their index, so their text is passed on once.
    pub lines: Vec<CourseLine>,
    /// Every book of the series, in the order of the outline.
    pub books: Vec<CourseBook>,
    /// Events the figure takes part in whose sources name no book of the series.
    pub elsewhere: Vec<CourseAppearance>,
}

/// One book on the line of a figure.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CourseBook {
    /// Folder under `baende/`.
    pub folder: String,
    /// `Band <n>`, without `band` the name of the folder.
    pub label: String,
    /// The story time of the book for the author; empty if it cannot be read.
    pub date_text: String,
    /// The appearances of the figure in the book, in the order of the chapters.
    pub appearances: Vec<CourseAppearance>,
    /// Whether the core can say what holds in this book; if not, `states` and `within`
    /// are empty.
    pub state_known: bool,
    /// What holds for the figure at the start of the book.
    pub states: Vec<CourseState>,
    /// Indexes into `FigureCourse::lines`: the lines that fall into the book and are no
    /// state at its start.
    pub within: Vec<u32>,
}

/// A chapter the figure appears in or an event it takes part in.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CourseAppearance {
    /// A chapter or an event, never a scene.
    pub kind: TimelineItemKind,
    /// Title of the chapter or name of the event.
    pub name: String,
    /// The period in the calendar for the author; empty without a date.
    pub date_text: String,
    /// Where it is told, for the author; empty for an event without a source.
    pub told_in: String,
    /// Folder under `baende/` of the book that tells it; `None` for an event without a
    /// source that names a book of the series.
    pub book_folder: Option<String>,
    /// File name in `manuskript/` of the chapter that tells it; `None` if only the book
    /// is known.
    pub chapter_file: Option<String>,
    /// Whether the chapter only mentions the figure, without anything written down for
    /// it; always `false` for an event.
    pub mentioned_only: bool,
}

/// A statement that holds for the figure at the start of a book.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Record)]
pub struct CourseState {
    /// Index into `FigureCourse::lines` of the line that holds: value, start and source.
    pub line: u32,
    /// Index into `FigureCourse::lines` of the line whose spelling of the statement is
    /// shown.
    pub named: u32,
    /// `false` if the core cannot say for sure that it holds at the start of the book.
    pub certain: bool,
    /// Whether the book before, the last with a known state, did not have this statement
    /// with this value.
    pub changed: bool,
}

/// Whether a line of the history says what holds from a date on or at one date, mirrors
/// `writer_model::HistoryKind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum CourseLineKind {
    /// `ab`.
    From,
    /// `am`.
    At,
}

/// A readable line of the history of a figure.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct CourseLine {
    pub kind: CourseLineKind,
    pub statement: String,
    pub value: String,
    /// The date as written behind `ab` or `am`.
    pub start_text: String,
    pub source: Option<String>,
    /// 1-based line in the file of the figure.
    pub line: u32,
}

impl From<writer_model::CourseAppearance> for CourseAppearance {
    fn from(appearance: writer_model::CourseAppearance) -> Self {
        let (book_folder, chapter_file) = match appearance.place {
            Some(place) => (Some(place.book), place.chapter),
            None => (None, None),
        };
        Self {
            kind: appearance.kind.into(),
            name: appearance.name,
            date_text: appearance.date_text,
            told_in: appearance.told_in,
            book_folder,
            chapter_file,
            mentioned_only: appearance.mentioned_only,
        }
    }
}

impl From<writer_model::CourseBook> for CourseBook {
    fn from(book: writer_model::CourseBook) -> Self {
        Self {
            folder: book.folder,
            label: book.label,
            date_text: book.date_text,
            appearances: book.appearances.into_iter().map(Into::into).collect(),
            state_known: book.state_known,
            states: book
                .states
                .into_iter()
                .map(|state| CourseState {
                    line: count(state.line),
                    named: count(state.named),
                    certain: state.certain,
                    changed: state.changed,
                })
                .collect(),
            within: book.within.into_iter().map(count).collect(),
        }
    }
}

impl From<writer_model::FigureCourse> for FigureCourse {
    fn from(course: writer_model::FigureCourse) -> Self {
        Self {
            id: course.id,
            name: course.name,
            lines: course
                .lines
                .into_iter()
                .map(|line| CourseLine {
                    kind: match line.kind {
                        writer_model::HistoryKind::From => CourseLineKind::From,
                        writer_model::HistoryKind::At => CourseLineKind::At,
                    },
                    statement: line.statement,
                    value: line.value,
                    start_text: line.start_text,
                    source: line.source,
                    line: count(line.line),
                })
                .collect(),
            books: course.books.into_iter().map(Into::into).collect(),
            elsewhere: course.elsewhere.into_iter().map(Into::into).collect(),
        }
    }
}

/// Loads the series folder at `path` and returns the figures of its almanac and the
/// course of one of them: of the figure with the id `figure`, without one or if it is
/// gone of the first figure with an appearance, else of the first figure. Chapters that
/// only mention a figure come from the index in the cache folder of the user, which is
/// brought up to date first. If another program is writing the index longer than the index
/// waits, the course comes with the mentions of the last finished update and with
/// `mentions_pending`. Writes nothing in the series folder.
///
/// # Errors
///
/// If `path` is not a folder, cannot be read or has no `reihe.yml`. An index that cannot be
/// used is no error: the course comes without mentions and says why in `mention_problem`.
#[uniffi::export]
pub fn load_figure_course(
    path: String,
    figure: Option<String>,
) -> Result<FigureCourses, SeriesError> {
    load_figure_course_in(
        &path,
        figure.as_deref(),
        writer_index::cache_dir().as_deref(),
    )
}

/// [`load_figure_course`] with the index in `cache_dir`; `None` stands for a system that
/// names no cache folder. For tests, which must not write in the cache folder of the user.
///
/// # Errors
///
/// Like [`load_figure_course`].
#[doc(hidden)]
pub fn load_figure_course_in(
    path: &str,
    figure: Option<&str>,
    cache_dir: Option<&Path>,
) -> Result<FigureCourses, SeriesError> {
    course_of(path, figure, cache_dir, true)
}

/// Like [`load_figure_course`], but without waiting for a build of the index, like
/// [`crate::load_timeline_at_once`]: is the index not current, or is another program
/// writing it, the course comes at once with the mentions the index holds and with
/// `mentions_pending`, and [`load_figure_course`] brings the rest.
///
/// # Errors
///
/// Like [`load_figure_course`].
#[uniffi::export]
pub fn load_figure_course_at_once(
    path: String,
    figure: Option<String>,
) -> Result<FigureCourses, SeriesError> {
    load_figure_course_at_once_in(
        &path,
        figure.as_deref(),
        writer_index::cache_dir().as_deref(),
    )
}

/// [`load_figure_course_at_once`] with the index in `cache_dir`, like
/// [`load_figure_course_in`].
///
/// # Errors
///
/// Like [`load_figure_course`].
#[doc(hidden)]
pub fn load_figure_course_at_once_in(
    path: &str,
    figure: Option<&str>,
    cache_dir: Option<&Path>,
) -> Result<FigureCourses, SeriesError> {
    course_of(path, figure, cache_dir, false)
}

/// The figures and the course of `figure` of the series at `path`; waits for a build of
/// the index only with `wait`.
fn course_of(
    path: &str,
    figure: Option<&str>,
    cache_dir: Option<&Path>,
    wait: bool,
) -> Result<FigureCourses, SeriesError> {
    let folder = writer_model::load_series(Path::new(path))?;
    // Wiki-links are on the course already, as on the timeline.
    let found = if wait {
        certain_mentions(&folder, cache_dir, false, true)
    } else {
        mentions_at_once(&folder, cache_dir, false)
    };
    let (mentions, mentions_pending, mention_problem) = match found {
        Ok(mentions) => (mentions.list, mentions.pending, String::new()),
        Err(problem) => (Vec::new(), false, problem),
    };
    let courses = folder.figure_course_with(figure, &mentions);
    Ok(FigureCourses {
        figures: courses
            .figures
            .into_iter()
            .map(|figure| CourseFigure {
                id: figure.id,
                name: figure.name,
                appearances: count(figure.appearances),
            })
            .collect(),
        course: courses.course.map(Into::into),
        mention_problem,
        mentions_pending,
    })
}
