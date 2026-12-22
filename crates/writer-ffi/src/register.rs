//! The register of the figures of a series for the Mac app: every figure with its life
//! dates and, per book, the chapters that surely name it. The rules stay in
//! `writer_model::register`; this only loads the folder, brings the index of the mentions up
//! to date and passes the values on. Writes nothing in the series folder.

use std::path::Path;

use crate::SeriesError;
use crate::timeline::{certain_mentions, count, mentions_at_once};

/// Every figure of a series with where it is mentioned, mirrors
/// `writer_model::FigureRegister`.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct FigureRegister {
    /// Every figure of the almanac, by name.
    pub figures: Vec<RegisterFigure>,
    /// Why the mentions of the index are missing, for the author; empty if they are there.
    pub mention_problem: String,
    /// The mentions are not up to date yet, [`load_figure_register`] brings them: the index
    /// is not current (only from [`load_figure_register_at_once`]) or another program is
    /// writing it, and the register comes with the mentions the index holds.
    pub mentions_pending: bool,
}

/// A figure in the register.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct RegisterFigure {
    pub id: String,
    pub name: String,
    /// `* <geburt>, † <tod>`; empty without both.
    pub life: String,
    /// Number of its certain places in all chapters.
    pub mentions: u32,
    /// The books with a chapter that names it, in the order of the outline.
    pub books: Vec<RegisterBook>,
}

/// A book in the line of a figure.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct RegisterBook {
    /// Folder under `baende/`.
    pub folder: String,
    /// `Band <n>`, without `band` the name of the folder.
    pub label: String,
    /// `titel` of `band.yml`; empty without one.
    pub title: String,
    /// The chapters that name the figure, in the order of the book.
    pub chapters: Vec<RegisterChapter>,
}

/// A chapter that names a figure.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct RegisterChapter {
    /// File name in `manuskript/`.
    pub file: String,
    /// Title of the chapter, without one `Kapitel <n>` or the file name.
    pub name: String,
    /// Number of the certain places of the figure in the chapter.
    pub mentions: u32,
}

impl From<writer_model::RegisterFigure> for RegisterFigure {
    fn from(figure: writer_model::RegisterFigure) -> Self {
        Self {
            id: figure.id,
            name: figure.name,
            life: figure.life,
            mentions: count(figure.mentions),
            books: figure
                .books
                .into_iter()
                .map(|book| RegisterBook {
                    folder: book.folder,
                    label: book.label,
                    title: book.title,
                    chapters: book
                        .chapters
                        .into_iter()
                        .map(|chapter| RegisterChapter {
                            file: chapter.file,
                            name: chapter.name,
                            mentions: count(chapter.mentions),
                        })
                        .collect(),
                })
                .collect(),
        }
    }
}

/// Loads the series folder at `path` and returns the register of its figures with the
/// certain mentions of the index in the cache folder of the user, which is brought up to
/// date first. If another program is writing the index longer than the index waits, the
/// register comes with the mentions of the last finished update and with
/// `mentions_pending`. Writes nothing in the series folder.
///
/// # Errors
///
/// If `path` is not a folder, cannot be read or has no `reihe.yml`. An index that cannot be
/// used is no error: every figure comes without books, and `mention_problem` says why.
#[uniffi::export]
pub fn load_figure_register(path: String) -> Result<FigureRegister, SeriesError> {
    load_figure_register_in(&path, writer_index::cache_dir().as_deref())
}

/// [`load_figure_register`] with the index in `cache_dir`; `None` stands for a system that
/// names no cache folder. For tests, which must not write in the cache folder of the user.
///
/// # Errors
///
/// Like [`load_figure_register`].
#[doc(hidden)]
pub fn load_figure_register_in(
    path: &str,
    cache_dir: Option<&Path>,
) -> Result<FigureRegister, SeriesError> {
    register_of(path, cache_dir, true)
}

/// Like [`load_figure_register`], but without waiting for a build of the index, like
/// [`crate::load_timeline_at_once`]: is the index not current, or is another program
/// writing it, the register comes at once with the mentions the index holds and with
/// `mentions_pending`, and [`load_figure_register`] brings the rest.
///
/// # Errors
///
/// Like [`load_figure_register`].
#[uniffi::export]
pub fn load_figure_register_at_once(path: String) -> Result<FigureRegister, SeriesError> {
    load_figure_register_at_once_in(&path, writer_index::cache_dir().as_deref())
}

/// [`load_figure_register_at_once`] with the index in `cache_dir`, like
/// [`load_figure_register_in`].
///
/// # Errors
///
/// Like [`load_figure_register`].
#[doc(hidden)]
pub fn load_figure_register_at_once_in(
    path: &str,
    cache_dir: Option<&Path>,
) -> Result<FigureRegister, SeriesError> {
    register_of(path, cache_dir, false)
}

/// The register of the series at `path`; waits for another program that writes the index
/// only with `wait`.
fn register_of(
    path: &str,
    cache_dir: Option<&Path>,
    wait: bool,
) -> Result<FigureRegister, SeriesError> {
    let folder = writer_model::load_series(Path::new(path))?;
    let found = if wait {
        certain_mentions(&folder, cache_dir, true, true)
    } else {
        mentions_at_once(&folder, cache_dir, true)
    };
    let (mentions, pending, problem) = match found {
        Ok(mentions) => (mentions.list, mentions.pending, String::new()),
        Err(problem) => (Vec::new(), false, problem),
    };
    Ok(FigureRegister {
        figures: folder
            .figure_register(&mentions)
            .figures
            .into_iter()
            .map(Into::into)
            .collect(),
        mention_problem: problem,
        mentions_pending: pending,
    })
}
