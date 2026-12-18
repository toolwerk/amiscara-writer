//! The export of a book or of one chapter for the Mac app: the manuscript as RTF and the
//! book as an e-book (EPUB). The rules stay in `writer_export`; this loads the folder,
//! passes the choice of the author on and returns the file with the name the core
//! suggests. Writes nothing; the app saves the file where the author wants it.

use std::path::Path;

use writer_export::{EpubOptions, Layout, ManuscriptOptions};

/// The layout of a manuscript, mirrors `writer_export::Layout`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum ManuscriptLayout {
    /// The standard page: 30 lines of at most 60 characters.
    NormPage,
    /// The double-spaced standard manuscript.
    Standard,
}

impl From<ManuscriptLayout> for Layout {
    fn from(layout: ManuscriptLayout) -> Self {
        match layout {
            ManuscriptLayout::NormPage => Self::NormPage,
            ManuscriptLayout::Standard => Self::Standard,
        }
    }
}

/// An exported file, not saved yet.
#[derive(Clone, PartialEq, Eq, uniffi::Record)]
pub struct ExportedFile {
    /// The name the core suggests, with the extension `.rtf` or `.epub`.
    pub file_name: String,
    /// The file.
    pub bytes: Vec<u8>,
}

/// Says how large the file is instead of printing it.
impl std::fmt::Debug for ExportedFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ExportedFile")
            .field("file_name", &self.file_name)
            .field("bytes", &self.bytes.len())
            .finish()
    }
}

/// Why there is no file. Nothing was written.
///
/// Flat: in Swift every case carries `message`, the German text for the author.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Error)]
#[uniffi(flat_error)]
pub enum ExportFailure {
    /// The series folder cannot be loaded; `reason` is the text of the core.
    Series { reason: String },
    /// The core refuses the export (unknown book or chapter, no chapters, no text, a
    /// chapter that cannot be read, too large); `reason` is its text.
    Refused { reason: String },
}

impl std::fmt::Display for ExportFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Series { reason } | Self::Refused { reason } => f.write_str(reason),
        }
    }
}

impl std::error::Error for ExportFailure {}

impl From<writer_model::LoadError> for ExportFailure {
    fn from(err: writer_model::LoadError) -> Self {
        Self::Series {
            reason: err.to_string(),
        }
    }
}

impl From<writer_export::ExportError> for ExportFailure {
    fn from(err: writer_export::ExportError) -> Self {
        Self::Refused {
            reason: err.to_string(),
        }
    }
}

/// The manuscript of the book in `baende/<book_folder>` of the series folder at
/// `series_path`, or with `chapter_file` only of that chapter file in its `manuskript/`.
/// An empty `author` counts as not set.
///
/// # Errors
///
/// See [`ExportFailure`]; there is no file then.
#[uniffi::export]
pub fn export_manuscript(
    series_path: String,
    book_folder: String,
    chapter_file: Option<String>,
    layout: ManuscriptLayout,
    author: Option<String>,
) -> Result<ExportedFile, ExportFailure> {
    let series = writer_model::load_series(Path::new(&series_path))?;
    let options = ManuscriptOptions {
        layout: layout.into(),
        author,
    };
    let manuscript = match chapter_file {
        Some(chapter) => writer_export::export_chapter(&series, &book_folder, &chapter, &options),
        None => writer_export::export_book(&series, &book_folder, &options),
    }?;
    Ok(ExportedFile {
        file_name: manuscript.file_name,
        bytes: manuscript.rtf.into_bytes(),
    })
}

/// The e-book of the book in `baende/<book_folder>` of the series folder at
/// `series_path`, changed now as it says itself. An empty `author` counts as not set.
///
/// # Errors
///
/// See [`ExportFailure`]; there is no file then.
#[uniffi::export]
pub fn export_ebook(
    series_path: String,
    book_folder: String,
    author: Option<String>,
) -> Result<ExportedFile, ExportFailure> {
    let series = writer_model::load_series(Path::new(&series_path))?;
    let options = EpubOptions {
        author,
        modified: None,
    };
    let epub = writer_export::export_epub(&series, &book_folder, &options)?;
    Ok(ExportedFile {
        file_name: epub.file_name,
        bytes: epub.bytes,
    })
}
