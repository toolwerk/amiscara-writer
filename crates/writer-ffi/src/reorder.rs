//! Reordering for the Mac app: puts the chapters of a book into another order and moves
//! a scene within its chapter.
//!
//! The rules and the work on the files are in `writer_model::reorder`; here only the
//! types are passed on.

use std::path::Path;

use writer_model::{ExpectedChapter, ReorderError};

/// Why nothing was reordered, mirrors `writer_model::ReorderError`.
///
/// Flat: in Swift every case carries `message`, the German text for the author.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Error)]
#[uniffi(flat_error)]
pub enum ReorderFailure {
    /// The change is not possible or not safe the way the files are; nothing was written.
    Refused { reason: String },
    /// The outline or a file changed meanwhile; nothing was written.
    ChangedOnDisk { reason: String },
    /// A file or folder cannot be read; nothing was written.
    Read { reason: String },
    /// A file cannot be written or renamed; everything is as before.
    Write { reason: String },
    /// A step failed and not every step before it could be taken back.
    Partial { reason: String },
}

impl std::fmt::Display for ReorderFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Refused { reason }
            | Self::ChangedOnDisk { reason }
            | Self::Read { reason }
            | Self::Write { reason }
            | Self::Partial { reason } => f.write_str(reason),
        }
    }
}

impl std::error::Error for ReorderFailure {}

impl From<ReorderError> for ReorderFailure {
    fn from(err: ReorderError) -> Self {
        let reason = err.to_string();
        match err {
            ReorderError::Changed | ReorderError::ChangedOnDisk(_) => {
                Self::ChangedOnDisk { reason }
            }
            ReorderError::Read(_) => Self::Read { reason },
            ReorderError::Write(_) => Self::Write { reason },
            ReorderError::Partial { .. } => Self::Partial { reason },
            ReorderError::NoNumber(_)
            | ReorderError::Ambiguous
            | ReorderError::Taken(_)
            | ReorderError::Number(_)
            | ReorderError::Scenes
            | ReorderError::Link(_)
            | ReorderError::NoBook => Self::Refused { reason },
        }
    }
}

/// A chapter file that got another name.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct ChapterRename {
    /// File name before.
    pub from: String,
    /// File name now.
    pub to: String,
}

/// Puts the chapters of the book in `baende/<book_folder>` of the series folder at
/// `series_path` into `order`, the file names of all its chapters. The numbers at the
/// start of the file names and the whole numbers in `kapitel` follow the new order.
/// Returns the files renamed; empty if nothing had to change.
///
/// # Errors
///
/// See [`ReorderFailure`].
#[uniffi::export]
pub fn reorder_chapters(
    series_path: String,
    book_folder: String,
    order: Vec<String>,
) -> Result<Vec<ChapterRename>, ReorderFailure> {
    let renamed = writer_model::reorder_chapters(Path::new(&series_path), &book_folder, &order)?;
    Ok(renamed
        .into_iter()
        .map(|(from, to)| ChapterRename { from, to })
        .collect())
}

/// Moves scene `from` of the chapter `file` to place `to` (both from 1, `to` counted in
/// the new order) and saves the file. `openings` are the first words of all its scenes as
/// the outline shows them (`SceneOutline::opening`): if the file has other scenes by now,
/// nothing is moved. Returns the new text.
///
/// # Errors
///
/// See [`ReorderFailure`]; nothing is written then.
#[uniffi::export]
pub fn move_scene(
    series_path: String,
    book_folder: String,
    file: String,
    from: u32,
    to: u32,
    openings: Vec<String>,
) -> Result<String, ReorderFailure> {
    Ok(writer_model::move_scene(
        Path::new(&series_path),
        &book_folder,
        &file,
        from,
        to,
        ExpectedChapter::Openings(&openings),
    )?)
}

/// Takes a move of [`move_scene`] back: moves scene `from` of the chapter `file` to place
/// `to`, if the file holds exactly `expected_text` (the text that move returned).
/// Returns the new text.
///
/// # Errors
///
/// See [`ReorderFailure`]; nothing is written then.
#[uniffi::export]
pub fn move_scene_back(
    series_path: String,
    book_folder: String,
    file: String,
    from: u32,
    to: u32,
    expected_text: String,
) -> Result<String, ReorderFailure> {
    Ok(writer_model::move_scene(
        Path::new(&series_path),
        &book_folder,
        &file,
        from,
        to,
        ExpectedChapter::Text(&expected_text),
    )?)
}
