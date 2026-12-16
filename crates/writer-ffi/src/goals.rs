//! Word counts and word goals for the Mac app: counts the words of a text the way the
//! outline does and sets the daily goal in `reihe.yml` and the word goal of a book in its
//! `band.yml`.
//!
//! The rules stay in `writer_model` (`stats`, `goal`); here the file is read, changed in
//! the one line of the goal and saved, never over a change from outside and never
//! through a link.

use std::fs;
use std::path::{Path, PathBuf};

use writer_core::{Document, DocumentError};
use writer_model::{BOOK_FILE, BOOKS, GoalError, MAX_YAML_BYTES, SERIES_FILE};

/// Why a goal was not set. Nothing was written then.
///
/// Flat: in Swift every case carries `message`, the German text for the author.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Error)]
#[uniffi(flat_error)]
pub enum GoalFailure {
    /// `book_folder` is no name of a folder under `baende/`.
    NoBook,
    /// The file is missing, a link, too large or cannot be read.
    Read { reason: String },
    /// The file is written in a way Writer does not change.
    Refused { reason: String },
    /// The file changed on disk while the goal was set.
    ChangedOnDisk,
    /// The file cannot be written.
    Write { reason: String },
}

impl std::fmt::Display for GoalFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoBook => f.write_str("Der Band ist kein Ordner unter „baende“."),
            Self::Read { reason } => write!(f, "Das Ziel wurde nicht gesetzt: {reason}"),
            Self::Refused { reason } => f.write_str(reason),
            Self::ChangedOnDisk => f.write_str(
                "Die Datei wurde inzwischen von außen geändert, das Ziel wurde nicht gesetzt. Bitte noch einmal versuchen.",
            ),
            Self::Write { reason } => write!(f, "Das Ziel wurde nicht gesichert: {reason}"),
        }
    }
}

impl std::error::Error for GoalFailure {}

impl From<GoalError> for GoalFailure {
    fn from(err: GoalError) -> Self {
        Self::Refused {
            reason: err.to_string(),
        }
    }
}

/// The words of the manuscript text of a chapter, counted as in the outline
/// (`writer_model::manuscript_words`). Never fails.
#[must_use]
#[uniffi::export]
pub fn manuscript_word_count(text: String) -> u64 {
    writer_model::manuscript_words(&text)
}

/// Sets `tagesziel_woerter` in the `reihe.yml` of the series folder at `series_path`;
/// `None` removes it. Changes only that line.
///
/// # Errors
///
/// See [`GoalFailure`]; nothing is written then.
#[uniffi::export]
pub fn set_daily_word_goal(series_path: String, goal: Option<u64>) -> Result<(), GoalFailure> {
    let root = PathBuf::from(series_path);
    change_file(&root, &[SERIES_FILE], |text| {
        writer_model::set_daily_word_goal(text, goal)
    })
}

/// Sets `ziel_woerter` in the `band.yml` of the book in `baende/<book_folder>` of the
/// series folder at `series_path`; `None` removes it. Changes only that line.
///
/// # Errors
///
/// See [`GoalFailure`]; nothing is written then.
#[uniffi::export]
pub fn set_book_word_goal(
    series_path: String,
    book_folder: String,
    goal: Option<u64>,
) -> Result<(), GoalFailure> {
    let plain = !book_folder.is_empty()
        && book_folder != "."
        && book_folder != ".."
        && !book_folder.contains(['/', '\\', '\0']);
    if !plain {
        return Err(GoalFailure::NoBook);
    }
    let root = PathBuf::from(series_path);
    change_file(&root, &[BOOKS, &book_folder, BOOK_FILE], |text| {
        writer_model::set_book_word_goal(text, goal)
    })
}

/// Whether `bytes` break lines in more than one of the ways `\r\n`, `\n` and `\r`.
fn mixed_line_endings(bytes: &[u8]) -> bool {
    let (mut both, mut feeds, mut returns) = (false, false, false);
    let mut i = 0;
    while i < bytes.len() {
        match (bytes[i], bytes.get(i + 1)) {
            (b'\r', Some(b'\n')) => {
                both = true;
                i += 1;
            }
            (b'\r', _) => returns = true,
            (b'\n', _) => feeds = true,
            _ => {}
        }
        i += 1;
    }
    u8::from(both) + u8::from(feeds) + u8::from(returns) > 1
}

/// The path of the file at `parts` under `root`, if no part of it is a link and it is a
/// plain file of at most [`MAX_YAML_BYTES`].
fn plain_file(root: &Path, parts: &[&str], name: &str) -> Result<PathBuf, GoalFailure> {
    let mut path = root.to_path_buf();
    let mut last = None;
    for part in parts {
        path.push(part);
        // The loader follows no link inside the series, so nothing is changed through one.
        let metadata = fs::symlink_metadata(&path).map_err(|e| GoalFailure::Read {
            reason: format!("„{name}“ ist nicht zu lesen ({e})."),
        })?;
        if metadata.file_type().is_symlink() {
            return Err(GoalFailure::Read {
                reason: format!("„{name}“ führt über eine Verknüpfung, Writer ändert sie nicht."),
            });
        }
        last = Some(metadata);
    }
    // No pipe or device: reading one would never end.
    if !last.as_ref().is_some_and(fs::Metadata::is_file) {
        return Err(GoalFailure::Read {
            reason: format!("„{name}“ ist keine gewöhnliche Datei."),
        });
    }
    if last.is_some_and(|m| m.len() > MAX_YAML_BYTES as u64) {
        return Err(GoalFailure::Read {
            reason: format!("„{name}“ ist zu groß."),
        });
    }
    Ok(path)
}

/// Reads the YAML file at `parts` under `root`, applies `change` and saves the result:
/// the shared way to change `reihe.yml` and `band.yml`, for the goals here and for the
/// settings (`settings`). A refusal of `change` becomes [`GoalFailure::Refused`] with its
/// text.
pub(crate) fn change_file<E: std::fmt::Display>(
    root: &Path,
    parts: &[&str],
    change: impl FnOnce(&str) -> Result<String, E>,
) -> Result<(), GoalFailure> {
    let name = parts.join("/");
    let path = plain_file(root, parts, &name)?;
    // Saving writes every line with the one line ending of the file; with both kinds in
    // it, more than the line of the goal would change.
    let bytes = fs::read(&path).map_err(|e| GoalFailure::Read {
        reason: format!("„{name}“ ist nicht zu lesen ({e})."),
    })?;
    if mixed_line_endings(&bytes) {
        return Err(GoalFailure::Refused {
            reason: format!(
                "„{name}“ hat gemischte Zeilenenden, Writer ändert die Datei nicht. Bitte den Wert von Hand eintragen."
            ),
        });
    }
    let document = Document::open(&path).map_err(|e| GoalFailure::Read {
        reason: format!("„{name}“: {e}"),
    })?;
    let text = document.text();
    let changed = change(&text).map_err(|e| GoalFailure::Refused {
        reason: e.to_string(),
    })?;
    if changed == text {
        return Ok(());
    }
    // Once more: a link put in place since must not lead the save elsewhere.
    plain_file(root, parts, &name)?;
    document.save(&changed, false).map_err(|e| match e {
        DocumentError::ChangedOnDisk | DocumentError::Read(_) => GoalFailure::ChangedOnDisk,
        other => GoalFailure::Write {
            reason: other.to_string(),
        },
    })
}
