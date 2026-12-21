//! The file of an almanac entry: create it, read it and save every change at once.
//!
//! The folder of the entry is opened once, from the series folder on and without following
//! a link; the file is read and saved only in there. Writing goes through
//! [`writer_core::Document`], so encoding and the rights of the file stay, and so do its
//! line endings unless it mixes them: then every line gets the most frequent one. A file
//! changed or removed from outside since it was read is never overwritten.

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use unicode_normalization::UnicodeNormalization;
use writer_core::{DirEntryKind, Document, DocumentError, OpenDir, OpenRefusal};

use crate::diagnostic::Read;
use crate::entry::{Entry, EntryKind, read_entry};
use crate::entry_edit::{self, EditError, FieldValue};
use crate::folder::{ALMANAC, MAX_MARKDOWN_BYTES};

/// Longest file name of an entry without extension, in characters.
const MAX_ID_CHARS: usize = 80;

/// The file name (without extension) of an entry called `name` (composed first, NFC):
/// in small letters, `ä`, `ö`, `ü` and `ß` as `ae`, `oe`, `ue` and `ss`, every other
/// character that is no letter or digit as `-`, without `-` at the edges or twice in a
/// row, at most 80 characters. `None` if nothing is left.
#[must_use]
pub fn file_id(name: &str) -> Option<String> {
    let mut id = String::new();
    for c in name.nfc().flat_map(char::to_lowercase) {
        match c {
            'ä' => id.push_str("ae"),
            'ö' => id.push_str("oe"),
            'ü' => id.push_str("ue"),
            'ß' => id.push_str("ss"),
            c if c.is_alphanumeric() => id.push(c),
            _ => {
                if !id.is_empty() && !id.ends_with('-') {
                    id.push('-');
                }
            }
        }
    }
    let id: String = id.chars().take(MAX_ID_CHARS).collect();
    let id = id.trim_matches('-');
    (!id.is_empty()).then(|| id.to_owned())
}

/// The name a Markdown file takes for an entry: without its extension and in small
/// letters, as an entry of another case would be the same file on most Macs. `None` for
/// other files.
pub(crate) fn taken_name(file: &std::ffi::OsStr) -> Option<String> {
    let (stem, extension) = file.to_str()?.rsplit_once('.')?;
    extension
        .eq_ignore_ascii_case("md")
        .then(|| stem.to_lowercase())
}

/// Why a file of an entry was not created, read or written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EntryFileError {
    /// The name gives no file name.
    InvalidName,
    /// `almanach/` or the folder of the kind is there in another case or as a link, so
    /// the entry would not be loaded; nothing was written.
    UnusualFolder(PathBuf),
    /// An entry of the kind has this file name already, in any case; nothing was written.
    Exists(PathBuf),
    /// The file is larger than [`MAX_MARKDOWN_BYTES`].
    TooLarge,
    /// The file was changed or removed from outside since it was read; nothing was
    /// written.
    ChangedOnDisk,
    /// The change was not made, see [`EditError`].
    Edit(EditError),
    Read(String),
    Write(String),
}

impl fmt::Display for EntryFileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnusualFolder(path) => write!(
                f,
                "Der Ordner `{}` ist anders geschrieben oder eine Verknüpfung, Writer würde den Eintrag dort nicht laden.",
                path.display()
            ),
            Self::InvalidName => {
                f.write_str("Aus dem Namen lässt sich kein Dateiname bilden.")
            }
            Self::Exists(path) => write!(
                f,
                "Einen Eintrag mit dem Dateinamen `{}` gibt es schon.",
                path.file_name()
                    .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
            ),
            Self::TooLarge => write!(
                f,
                "Die Datei ist größer als {} MB.",
                MAX_MARKDOWN_BYTES / 1024 / 1024
            ),
            Self::ChangedOnDisk => f.write_str(
                "Die Datei wurde inzwischen von außen geändert oder entfernt, Writer hat nichts geschrieben.",
            ),
            Self::Edit(e) => e.fmt(f),
            Self::Read(message) => write!(f, "Die Datei konnte nicht gelesen werden: {message}"),
            Self::Write(message) => {
                write!(f, "Die Datei konnte nicht gesichert werden: {message}")
            }
        }
    }
}

impl std::error::Error for EntryFileError {}

impl From<EditError> for EntryFileError {
    fn from(e: EditError) -> Self {
        Self::Edit(e)
    }
}

impl From<DocumentError> for EntryFileError {
    fn from(e: DocumentError) -> Self {
        match e {
            DocumentError::ChangedOnDisk => Self::ChangedOnDisk,
            DocumentError::Read(message) => Self::Read(message),
            // The reason alone: the text around it is the same here.
            DocumentError::Write(message) => Self::Write(message),
            other => Self::Write(other.to_string()),
        }
    }
}

/// The folder `name` in `parent`, created if missing. A folder of the name in another
/// case or a link is refused, the series loader would not read it.
pub(crate) fn folder_in(parent: &Path, name: &str) -> Result<PathBuf, EntryFileError> {
    let path = parent.join(name);
    if let Ok(children) = fs::read_dir(parent) {
        for child in children.flatten() {
            let file = child.file_name();
            let Some(found) = file.to_str() else {
                continue;
            };
            if found.eq_ignore_ascii_case(name)
                && (found != name || child.file_type().is_ok_and(|t| !t.is_dir()))
            {
                return Err(EntryFileError::UnusualFolder(child.path()));
            }
        }
    }
    fs::create_dir_all(&path).map_err(|e| EntryFileError::Write(e.to_string()))?;
    Ok(path)
}

/// Opens the folder of `kind` in the series folder `root` without following a link below
/// `root`: the series loader passes over links, so no entry is read or changed through one.
fn open_folder(root: &Path, kind: EntryKind) -> Result<OpenDir, EntryFileError> {
    let mut dir =
        OpenDir::below(root, Path::new("")).map_err(|refusal| no_folder(root, &refusal))?;
    for part in [ALMANAC, kind.folder()] {
        dir = dir
            .folder(part)
            .map_err(|refusal| no_folder(&dir.path().join(part), &refusal))?;
    }
    Ok(dir)
}

/// Why the folder `path` was not opened.
fn no_folder(path: &Path, refusal: &OpenRefusal) -> EntryFileError {
    EntryFileError::Read(match refusal {
        OpenRefusal::Unreadable(e) if e.kind() != io::ErrorKind::NotFound => e.to_string(),
        _ => format!(
            "Der Ordner `{}` fehlt oder ist eine Verknüpfung, Writer ändert dort nichts.",
            path.display()
        ),
    })
}

/// The file of an entry, open for changes. Every change reads the text and saves it in
/// turn; use one `EntryFile` per file at a time.
#[derive(Debug)]
pub struct EntryFile {
    kind: EntryKind,
    document: Document,
}

impl EntryFile {
    /// Creates the entry `name` of `kind` as a draft in the series folder `root`:
    /// `almanach/<folder of the kind>/<file_id>.md` with the fields `name`, `aliases` and
    /// `stand: entwurf`. The folder is created if it is missing.
    ///
    /// # Errors
    ///
    /// [`EntryFileError::InvalidName`] if the name gives no file name,
    /// [`EntryFileError::UnusualFolder`] if `almanach/` or the folder of the kind is there
    /// in another case or as a link, [`EntryFileError::Exists`] if a Markdown file of the
    /// same name (in any case) is there, [`EntryFileError::Read`] if the folder cannot be
    /// opened or listed, [`EntryFileError::Write`] if the folder or file cannot be created
    /// or written. Then no file stays behind. [`EntryFileError::Read`] also if something
    /// else takes the new file away or changes it before it is read back; the draft may
    /// stay then.
    pub fn create(root: &Path, kind: EntryKind, name: &str) -> Result<Self, EntryFileError> {
        let name = name.trim();
        let id = file_id(name).ok_or(EntryFileError::InvalidName)?;
        folder_in(&folder_in(root, ALMANAC)?, kind.folder())?;
        let dir = open_folder(root, kind)?;
        let entries = dir
            .entries()
            .map_err(|e| EntryFileError::Read(e.to_string()))?;
        for (taken, _) in entries {
            if taken_name(taken.as_ref()).is_some_and(|taken| taken == id) {
                return Err(EntryFileError::Exists(dir.path().join(taken)));
            }
        }
        let file = format!("{id}.md");
        let text = format!(
            "---\nname: {}\nstand: entwurf\n---\n",
            entry_edit::name_value(name)
        );
        let text = entry_edit::with_aliases(kind, None, &text);
        dir.create_file(&file, text.as_bytes())
            .map_err(|e| match e.kind() {
                io::ErrorKind::AlreadyExists => EntryFileError::Exists(dir.path().join(&file)),
                _ => EntryFileError::Write(e.to_string()),
            })?;
        Self::open_in(dir, kind, &file)
    }

    /// Opens the file `file` (name with extension) of an entry of `kind` in the series
    /// folder `root`.
    ///
    /// # Errors
    ///
    /// [`EntryFileError::TooLarge`] above [`MAX_MARKDOWN_BYTES`],
    /// [`EntryFileError::Read`] if `almanach/` or the folder of the kind is missing or a
    /// link, or if the file is a link, no ordinary file, has a second name (a hard link)
    /// or cannot be read as text.
    pub fn open(root: &Path, kind: EntryKind, file: &str) -> Result<Self, EntryFileError> {
        Self::open_in(open_folder(root, kind)?, kind, file)
    }

    fn open_in(dir: OpenDir, kind: EntryKind, file: &str) -> Result<Self, EntryFileError> {
        // Only to name a missing or too large file; reading checks for itself.
        match dir.info(file) {
            Ok(None) => {
                return Err(EntryFileError::Read("Die Datei gibt es nicht mehr.".into()));
            }
            Ok(Some(info)) if info.kind == DirEntryKind::File && info.len > MAX_MARKDOWN_BYTES => {
                return Err(EntryFileError::TooLarge);
            }
            _ => {}
        }
        let document = Document::open_in(dir, file, MAX_MARKDOWN_BYTES).map_err(|e| match e {
            DocumentError::Read(message) => EntryFileError::Read(message),
            other => EntryFileError::Read(other.to_string()),
        })?;
        Ok(Self { kind, document })
    }

    /// Path of the file.
    #[must_use]
    pub fn path(&self) -> PathBuf {
        self.document.path()
    }

    #[must_use]
    pub fn kind(&self) -> EntryKind {
        self.kind
    }

    /// The text as last read or saved, with `\n`.
    #[must_use]
    pub fn text(&self) -> String {
        self.document.text()
    }

    /// The entry as last read or saved; its id is the file name without extension.
    #[must_use]
    pub fn entry(&self) -> Read<Entry> {
        let path = self.path();
        let id = path
            .file_stem()
            .map_or_else(String::new, |s| s.to_string_lossy().into_owned());
        read_entry(self.kind, &id, &self.text())
    }

    /// Sets a field and saves, see [`entry_edit::set_field`].
    ///
    /// # Errors
    ///
    /// [`EntryFileError::Edit`] if the change is refused, [`EntryFileError::ChangedOnDisk`]
    /// if the file changed since it was read, [`EntryFileError::Write`] if saving fails.
    /// Nothing is written then.
    pub fn set_field(&self, key: &str, value: FieldValue) -> Result<(), EntryFileError> {
        let text = self.text();
        let changed = entry_edit::set_field(self.kind, &text, key, value)?;
        self.save(&text, &changed)
    }

    /// Sets the prose and saves, see [`entry_edit::set_prose`].
    ///
    /// # Errors
    ///
    /// As [`EntryFile::set_field`].
    pub fn set_prose(&self, prose: &str) -> Result<(), EntryFileError> {
        let text = self.text();
        let changed = entry_edit::set_prose(self.kind, &text, prose)?;
        self.save(&text, &changed)
    }

    /// Sets a section and saves, see [`entry_edit::set_section`].
    ///
    /// # Errors
    ///
    /// As [`EntryFile::set_field`].
    pub fn set_section(&self, title: &str, section_text: &str) -> Result<(), EntryFileError> {
        let text = self.text();
        let changed = entry_edit::set_section(self.kind, &text, title, section_text)?;
        self.save(&text, &changed)
    }

    /// Writes `changed` with its names in `aliases` (see [`entry_edit::with_aliases`])
    /// unless it equals `text`, never over a change from outside. If the encoding of the
    /// file lacks a character of a name (written there as an escape), only `changed` is
    /// written.
    fn save(&self, text: &str, changed: &str) -> Result<(), EntryFileError> {
        if changed == text {
            return Ok(());
        }
        let named = entry_edit::with_aliases(self.kind, Some(text), changed);
        match self.document.save(&named, false) {
            Err(DocumentError::Unencodable { .. }) if named != changed => {
                Ok(self.document.save(changed, false)?)
            }
            saved => Ok(saved?),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{EntryFileError, file_id};
    use crate::entry_edit::EditError;

    #[test]
    fn file_names_from_names() {
        for (name, id) in [
            ("Formular A38", Some("formular-a38")),
            ("Reichszinnstraße", Some("reichszinnstrasse")),
            (
                "Ölmühle an der Übergabe",
                Some("oelmuehle-an-der-uebergabe"),
            ),
            ("  Die -- Mole!  ", Some("die-mole")),
            ("Café Nr. 7", Some("café-nr-7")),
            ("A\u{308}rger", Some("aerger")),
            ("???", None),
            ("", None),
        ] {
            assert_eq!(file_id(name).as_deref(), id, "{name}");
        }
        let long = file_id(&format!("{} b", "a".repeat(79))).expect("id");
        assert_eq!(long, "a".repeat(79));
        assert_eq!(file_id(&"x".repeat(200)).expect("id").chars().count(), 80);
    }

    #[test]
    fn messages_are_german() {
        assert!(
            EntryFileError::ChangedOnDisk
                .to_string()
                .contains("nichts geschrieben")
        );
        assert_eq!(
            EntryFileError::Edit(EditError::NameRequired).to_string(),
            "Der Name darf nicht leer sein."
        );
    }
}
