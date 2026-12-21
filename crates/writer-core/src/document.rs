//! A Markdown document on disk: read, keep the path, write back, notice
//! changes from outside.
//!
//! Encoding, byte order mark and line endings are detected on opening and
//! kept when saving, so an unchanged document is written back byte for
//! byte. The text handed out always uses `\n`. Saving goes through a
//! temporary file in the same folder that replaces the file at once.

use std::borrow::Cow;
use std::fmt;
use std::fs;
use std::hash::{DefaultHasher, Hasher};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use chardetng::{EncodingDetector, Iso2022JpDetection, Utf8Detection};
use encoding_rs::{Encoding, UTF_8, UTF_16BE, UTF_16LE};
use notify_debouncer_full::notify::{RecommendedWatcher, RecursiveMode};
use notify_debouncer_full::{DebounceEventResult, Debouncer, RecommendedCache, new_debouncer};

use crate::dir::{DirEntryKind, FolderAnchor, OpenDir, ReplaceError, is_link};
use crate::open::{OpenRefusal, WriteRefusal};

/// Error while opening, saving or watching a document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DocumentError {
    /// The file could not be read (missing, no permission, ...).
    Read(String),
    /// The file is no text or in an unknown encoding.
    NotText,
    /// The file could not be written.
    Write(String),
    /// The file changed on disk since it was last read or saved.
    ChangedOnDisk,
    /// `character` does not exist in `encoding`; nothing was written.
    Unencodable {
        /// Name of the encoding, e.g. `windows-1252`.
        encoding: String,
        /// The first character that cannot be written.
        character: String,
    },
    /// The file cannot be watched for changes.
    Watch(String),
    /// The file to create exists already; nothing was written.
    Exists,
}

impl fmt::Display for DocumentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Read(message) => write!(f, "Die Datei konnte nicht gelesen werden: {message}"),
            Self::NotText => {
                f.write_str("Die Datei ist keine Textdatei oder in einer unbekannten Kodierung.")
            }
            Self::Write(message) => {
                write!(f, "Die Datei konnte nicht gesichert werden: {message}")
            }
            Self::ChangedOnDisk => f.write_str("Die Datei wurde inzwischen von außen geändert."),
            Self::Unencodable {
                encoding,
                character,
            } => write!(
                f,
                "Das Zeichen „{character}“ gibt es in der Kodierung {encoding} nicht."
            ),
            Self::Watch(message) => {
                write!(f, "Die Datei lässt sich nicht beobachten: {message}")
            }
            Self::Exists => f.write_str("Die Datei gibt es schon."),
        }
    }
}

impl std::error::Error for DocumentError {}

/// Line ending of a file. The text of a [`Document`] always uses `\n`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineEnding {
    /// `\n` (Unix, macOS).
    Lf,
    /// `\r\n` (Windows).
    Crlf,
    /// `\r` (classic Mac OS).
    Cr,
}

/// How the text is stored on disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextFormat {
    /// Encoding of the bytes.
    pub encoding: &'static Encoding,
    /// The file starts with a byte order mark.
    pub bom: bool,
    /// Line ending used when saving.
    pub line_ending: LineEnding,
}

/// A change of the file on disk, found by [`Document::check_disk`] or
/// reported by [`Document::watch`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiskChange {
    /// The content differs from the state last read or saved.
    Modified,
    /// The file is gone (deleted or moved).
    Removed,
}

/// State of the file on disk, to notice changes from outside. Only the
/// content counts: the modification time is too coarse on some file
/// systems and kept by some tools, so it is not trusted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fingerprint {
    Missing,
    Present {
        len: u64,
        hash: u64,
    },
    /// A link, a pipe, something else than a file or a file above the limit lies there
    /// (only for a document in an open folder).
    Refused,
}

impl Fingerprint {
    fn of(bytes: &[u8]) -> Self {
        Self::Present {
            len: bytes.len() as u64,
            hash: hash(bytes),
        }
    }

    fn of_disk(disk: &Disk) -> Self {
        match disk {
            Disk::Missing => Self::Missing,
            Disk::Bytes(bytes) => Self::of(bytes),
            Disk::Refused(_) => Self::Refused,
        }
    }
}

/// What lies at the place of the file.
enum Disk {
    Missing,
    Bytes(Vec<u8>),
    /// Only for a document in an open folder; see [`Fingerprint::Refused`].
    Refused(OpenRefusal),
}

/// Where a document opened with [`Document::open_in`] lies: the file `name` in the folder
/// `dir`, opened once, read up to `limit` bytes.
#[derive(Debug)]
struct Place {
    dir: OpenDir,
    name: String,
    limit: u64,
    /// Where the path of the folder led when it was first opened.
    anchor: FolderAnchor,
}

/// The message for a file that cannot be read in an open folder.
fn refused_text(refusal: &OpenRefusal, limit: u64) -> String {
    match refusal {
        OpenRefusal::Link => "Die Datei ist eine Verknüpfung, Writer folgt ihr nicht.".to_owned(),
        OpenRefusal::NotPlainFile => "Die Datei ist keine gewöhnliche Datei.".to_owned(),
        OpenRefusal::SecondName => crate::open::SECOND_NAME_MESSAGE.to_owned(),
        OpenRefusal::TooLarge => format!(
            "Die Datei ist größer als {}, Writer öffnet sie nicht.",
            shown_size(limit)
        ),
        OpenRefusal::Unreadable(e) => e.to_string(),
    }
}

/// A size as shown in a message, in MB or KB.
fn shown_size(bytes: u64) -> String {
    const KB: u64 = 1024;
    if bytes >= KB * KB {
        format!("{} MB", bytes / (KB * KB))
    } else {
        format!("{} KB", bytes / KB)
    }
}

const FOLDER_GONE: &str = "Der Ordner der Datei ist nicht mehr der, in dem sie geöffnet wurde (verschoben, ersetzt oder neu angelegt); Writer schreibt nicht an den neuen Ort.";
const FILE_GONE: &str = "Die Datei ist nicht mehr da.";
const NO_SAVE_THROUGH_LINK: &str = "Die Datei ist eine Verknüpfung, Writer schreibt nicht hinein.";

fn hash(bytes: &[u8]) -> u64 {
    let mut hasher = DefaultHasher::new();
    hasher.write(bytes);
    hasher.finish()
}

#[derive(Debug)]
struct Inner {
    path: PathBuf,
    /// Text as last read or saved, with `\n`.
    text: String,
    format: TextFormat,
    /// The file as last read or saved (or acknowledged).
    disk: Fingerprint,
    /// The state last reported by the watcher, so it is reported once.
    reported: Option<Fingerprint>,
    /// Set for a document opened with [`Document::open_in`]: every access goes through
    /// the folder opened then, never through the path.
    place: Option<Place>,
}

impl Inner {
    /// Whether the path of the document still leads to the folder opened with it. Opens
    /// the folder at the path only to compare; nothing is read or written through it.
    fn same_folder(place: &Place, path: &Path) -> Result<bool, DocumentError> {
        let folder = match path.parent() {
            Some(folder) if !folder.as_os_str().is_empty() => folder,
            _ => Path::new("."),
        };
        place
            .dir
            .is_still_at(folder, &place.anchor)
            .map_err(|e| DocumentError::Read(e.to_string()))
    }

    /// What lies at the place of the file now. In an open folder a folder moved away
    /// counts as a missing file, and nothing waits at a pipe or reads past the limit.
    fn read_disk(&self) -> Result<Disk, DocumentError> {
        let Some(place) = &self.place else {
            return match fs::read(&self.path) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Disk::Missing),
                Err(e) => Err(DocumentError::Read(e.to_string())),
                Ok(bytes) => Ok(Disk::Bytes(bytes)),
            };
        };
        if !Self::same_folder(place, &self.path)? {
            return Ok(Disk::Missing);
        }
        match place.dir.read(&place.name, place.limit) {
            Ok(bytes) => Ok(Disk::Bytes(bytes)),
            Err(OpenRefusal::Unreadable(e)) if e.kind() == io::ErrorKind::NotFound => {
                Ok(Disk::Missing)
            }
            Err(OpenRefusal::Unreadable(e)) => Err(DocumentError::Read(e.to_string())),
            Err(refusal) => Ok(Disk::Refused(refusal)),
        }
    }

    /// The bytes of the file now, for reading its text.
    fn read_bytes(&self) -> Result<Vec<u8>, DocumentError> {
        match self.read_disk()? {
            Disk::Bytes(bytes) => Ok(bytes),
            Disk::Missing => Err(DocumentError::Read(FILE_GONE.to_owned())),
            Disk::Refused(refusal) => Err(DocumentError::Read(refused_text(
                &refusal,
                self.place.as_ref().map_or(0, |p| p.limit),
            ))),
        }
    }

    /// Compares the file with `disk`.
    fn check_disk(&mut self) -> Result<Option<(DiskChange, Fingerprint)>, DocumentError> {
        let current = Fingerprint::of_disk(&self.read_disk()?);
        let change = if current == self.disk {
            None
        } else if current == Fingerprint::Missing {
            Some((DiskChange::Removed, current))
        } else {
            Some((DiskChange::Modified, current))
        };
        if change.is_none() {
            self.reported = None;
        }
        Ok(change)
    }
}

/// A document with its path, the text last read or saved and the format
/// on disk. Clones share the same document.
#[derive(Debug, Clone)]
pub struct Document {
    inner: Arc<Mutex<Inner>>,
}

/// Watches the file of a [`Document`]. Watching ends when it is dropped: nothing that
/// happens to the file from then on is reported. A call already running when the watch is
/// dropped still finishes.
pub struct Watch {
    stopped: Arc<AtomicBool>,
    _debouncer: Debouncer<RecommendedWatcher, RecommendedCache>,
}

impl Drop for Watch {
    fn drop(&mut self) {
        // The debouncer's own drop only flags its thread to stop and may still deliver a
        // pending bundle; this flag holds that back.
        self.stopped.store(true, Ordering::SeqCst);
    }
}

impl fmt::Debug for Watch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Watch")
    }
}

impl Document {
    /// Reads the file at `path`, detecting encoding and line ending.
    ///
    /// # Errors
    ///
    /// [`DocumentError::Read`] if the file cannot be read,
    /// [`DocumentError::NotText`] if it is no text in a known encoding.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, DocumentError> {
        let path = path.as_ref().to_path_buf();
        let (text, format, disk) = read(&path)?;
        Ok(Self::with(path, text, format, disk))
    }

    /// Reads the file `name` of the open folder `dir`, at most `limit` bytes, and keeps
    /// the folder: every later access (save, reload, check, watch) reaches the file
    /// through it, follows no link at the file, waits at no pipe and reads no more than
    /// `limit`. A link on the way that comes after opening is never followed; if the path
    /// no longer leads to this folder (moved, renamed, swapped), the file counts as gone.
    /// The path of the document is the path of `dir` with `name`.
    ///
    /// # Errors
    ///
    /// [`DocumentError::Read`] for a link, no ordinary file, a file above `limit` or a
    /// failed read, [`DocumentError::NotText`] as with [`Document::open`].
    pub fn open_in(dir: OpenDir, name: &str, limit: u64) -> Result<Self, DocumentError> {
        let bytes = dir
            .read(name, limit)
            .map_err(|refusal| DocumentError::Read(refused_text(&refusal, limit)))?;
        let (text, format) = decode(&bytes)?;
        let document = Self::with(dir.path().join(name), text, format, Fingerprint::of(&bytes));
        let anchor = FolderAnchor::of(dir.path());
        document.lock().place = Some(Place {
            dir,
            name: name.to_owned(),
            limit,
            anchor,
        });
        Ok(document)
    }

    /// A second, separate document of the same file, read anew: in the same open folder
    /// for a document of [`Document::open_in`], else by path.
    ///
    /// # Errors
    ///
    /// As [`Document::open_in`] or [`Document::open`].
    pub fn open_again(&self) -> Result<Self, DocumentError> {
        let inner = self.lock();
        match &inner.place {
            Some(place) => {
                if !Inner::same_folder(place, &inner.path)? {
                    return Err(DocumentError::Read(FOLDER_GONE.to_owned()));
                }
                let dir = place
                    .dir
                    .try_clone()
                    .map_err(|e| DocumentError::Read(e.to_string()))?;
                let (name, limit, anchor) = (place.name.clone(), place.limit, place.anchor.clone());
                drop(inner);
                // The copy keeps where the folder led at first: a move right now does
                // not become the new place.
                let again = Self::open_in(dir, &name, limit)?;
                if let Some(place) = &mut again.lock().place {
                    place.anchor = anchor;
                }
                Ok(again)
            }
            None => {
                let path = inner.path.clone();
                drop(inner);
                Self::open(path)
            }
        }
    }

    /// Creates the file of this document again, empty, after it was gone; what lies there
    /// meanwhile stays untouched. Text and format of the document stay.
    ///
    /// # Errors
    ///
    /// [`DocumentError::Exists`] if something lies there again,
    /// [`DocumentError::Write`] if the folder is gone or the file cannot be created.
    pub fn create_again(&self) -> Result<(), DocumentError> {
        let inner = self.lock();
        let made = match &inner.place {
            Some(place) => {
                if !Inner::same_folder(place, &inner.path)? {
                    return Err(DocumentError::Write(FOLDER_GONE.to_owned()));
                }
                place.dir.create_empty(&place.name)
            }
            None => fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&inner.path)
                .map(drop),
        };
        match made {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Err(DocumentError::Exists),
            Err(e) => Err(DocumentError::Write(e.to_string())),
        }
    }

    /// Removes the file of this document if it is an empty ordinary file, e.g. after
    /// [`Document::create_again`] when saving failed. Anything else stays; errors are
    /// ignored.
    pub fn remove_if_empty(&self) {
        let inner = self.lock();
        match &inner.place {
            Some(place) => {
                let empty = place
                    .dir
                    .info(&place.name)
                    .ok()
                    .flatten()
                    .is_some_and(|info| info.kind == DirEntryKind::File && info.len == 0);
                if empty && Inner::same_folder(place, &inner.path).unwrap_or(false) {
                    let _ = place.dir.remove_file(&place.name);
                }
            }
            None => {
                if fs::symlink_metadata(&inner.path).is_ok_and(|m| m.is_file() && m.len() == 0) {
                    let _ = fs::remove_file(&inner.path);
                }
            }
        }
    }

    /// A document of the file at `path` whose bytes were read already, e.g. with
    /// [`OpenDir::read`]; detects encoding and line ending as [`Document::open`].
    ///
    /// # Errors
    ///
    /// [`DocumentError::NotText`] if `bytes` are no text in a known encoding.
    pub fn from_bytes(path: impl AsRef<Path>, bytes: &[u8]) -> Result<Self, DocumentError> {
        let (text, format) = decode(bytes)?;
        Ok(Self::with(
            path.as_ref().to_path_buf(),
            text,
            format,
            Fingerprint::of(bytes),
        ))
    }

    fn with(path: PathBuf, text: String, format: TextFormat, disk: Fingerprint) -> Self {
        Self {
            inner: Arc::new(Mutex::new(Inner {
                path,
                text,
                format,
                disk,
                reported: None,
                place: None,
            })),
        }
    }

    /// Creates the file at `path` empty (UTF-8 without byte order mark,
    /// `\n` as line ending) and opens it. An existing file stays untouched.
    ///
    /// # Errors
    ///
    /// [`DocumentError::Exists`] if there is a file (or link, folder) at
    /// `path`, [`DocumentError::Write`] if it cannot be created, e.g.
    /// because the folder is missing.
    pub fn create(path: impl AsRef<Path>) -> Result<Self, DocumentError> {
        let path = path.as_ref().to_path_buf();
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(_) => {}
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                return Err(DocumentError::Exists);
            }
            Err(e) => return Err(DocumentError::Write(e.to_string())),
        }
        Ok(Self {
            inner: Arc::new(Mutex::new(Inner {
                path,
                text: String::new(),
                format: TextFormat {
                    encoding: UTF_8,
                    bom: false,
                    line_ending: LineEnding::Lf,
                },
                disk: Fingerprint::of(&[]),
                reported: None,
                place: None,
            })),
        })
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        lock(&self.inner)
    }

    /// Text as last read or saved, with `\n` as line ending.
    #[must_use]
    pub fn text(&self) -> String {
        self.lock().text.clone()
    }

    /// Path of the file.
    #[must_use]
    pub fn path(&self) -> PathBuf {
        self.lock().path.clone()
    }

    /// How the text is stored on disk.
    #[must_use]
    pub fn format(&self) -> TextFormat {
        self.lock().format
    }

    /// Writes `text` in the format of the file and keeps it as the current
    /// text. Without `overwrite`, a file changed from outside since it was
    /// last read or saved is left alone. A symbolic link at the path is never
    /// followed, also if the document was opened through it.
    ///
    /// # Errors
    ///
    /// [`DocumentError::ChangedOnDisk`] without `overwrite` if the file
    /// changed, [`DocumentError::Unencodable`] if the encoding lacks a
    /// character, [`DocumentError::Write`] if writing fails or a link lies at
    /// the path (in an open folder without `overwrite` that counts as a
    /// change). The file and the document stay unchanged then.
    pub fn save(&self, text: &str, overwrite: bool) -> Result<(), DocumentError> {
        self.save_in(text, overwrite, None)
    }

    /// Like [`Document::save`], but writes UTF-8 without byte order mark
    /// (keeping the line ending) and keeps that format once it worked.
    ///
    /// # Errors
    ///
    /// Like [`Document::save`]; the format stays unchanged then.
    pub fn save_as_utf8(&self, text: &str, overwrite: bool) -> Result<(), DocumentError> {
        self.save_in(text, overwrite, Some(UTF_8))
    }

    fn save_in(
        &self,
        text: &str,
        overwrite: bool,
        encoding: Option<&'static Encoding>,
    ) -> Result<(), DocumentError> {
        let mut inner = self.lock();
        if inner.place.is_none() {
            // Before the comparison, which reads through the link: the author learns the
            // reason, not only that something changed.
            if is_link(&inner.path) {
                return Err(DocumentError::Write(NO_SAVE_THROUGH_LINK.to_owned()));
            }
            if !overwrite && inner.check_disk()?.is_some() {
                return Err(DocumentError::ChangedOnDisk);
            }
        }
        let mut format = inner.format;
        if let Some(encoding) = encoding {
            format.encoding = encoding;
            format.bom = false;
        }
        let text = normalize(text);
        let bytes = encode(&text, format)?;
        match &inner.place {
            Some(place) => {
                if !Inner::same_folder(place, &inner.path)? {
                    return Err(if overwrite {
                        DocumentError::Write(FOLDER_GONE.to_owned())
                    } else {
                        DocumentError::ChangedOnDisk
                    });
                }
                if overwrite {
                    place
                        .dir
                        .write(&place.name, &bytes)
                        .map_err(|refusal| write_error(&refusal))?;
                } else if inner.disk == Fingerprint::Missing {
                    // Known as gone: the file is created anew, a file back meanwhile
                    // stays untouched.
                    place
                        .dir
                        .create_file(&place.name, &bytes)
                        .map_err(|e| match e.kind() {
                            io::ErrorKind::AlreadyExists => DocumentError::ChangedOnDisk,
                            _ => DocumentError::Write(e.to_string()),
                        })?;
                } else {
                    replace_unchanged(&place.dir, &place.name, &bytes, inner.disk)?;
                }
            }
            None => write_atomic(&inner.path, &bytes)?,
        }
        inner.disk = Fingerprint::of(&bytes);
        inner.format = format;
        inner.text = text.into_owned();
        inner.reported = None;
        Ok(())
    }

    /// Like [`Document::save`] without `overwrite`, but writes to the file `name` of the
    /// open folder `dir` (see [`OpenDir::replace`]): no link is followed, neither on the
    /// way nor at the file, and a pipe put there does not block. The path of the
    /// document stays.
    ///
    /// # Errors
    ///
    /// [`DocumentError::ChangedOnDisk`] if the file changed or is gone, a link or no
    /// ordinary file now, [`DocumentError::Write`] if it is write-protected, else as
    /// [`Document::save`]. The file and the document stay
    /// unchanged then.
    pub fn save_in_dir(&self, dir: &OpenDir, name: &str, text: &str) -> Result<(), DocumentError> {
        let mut inner = self.lock();
        let format = inner.format;
        let text = normalize(text);
        let bytes = encode(&text, format)?;
        replace_unchanged(dir, name, &bytes, inner.disk)?;
        inner.disk = Fingerprint::of(&bytes);
        inner.text = text.into_owned();
        inner.reported = None;
        Ok(())
    }

    /// Reads the file again.
    ///
    /// # Errors
    ///
    /// Like [`Document::open`]; the document keeps its state then.
    pub fn reload(&self) -> Result<(), DocumentError> {
        let mut inner = self.lock();
        let bytes = inner.read_bytes()?;
        let (text, format) = decode(&bytes)?;
        let disk = Fingerprint::of(&bytes);
        inner.text = text;
        inner.format = format;
        inner.disk = disk;
        inner.reported = None;
        Ok(())
    }

    /// Takes the file on disk as the known state without reading its text,
    /// e.g. when the user keeps their version after a change from outside.
    /// The next save then needs no `overwrite`.
    ///
    /// # Errors
    ///
    /// [`DocumentError::Read`] if the file cannot be read.
    pub fn acknowledge_disk(&self) -> Result<(), DocumentError> {
        let mut inner = self.lock();
        // Take the state that was reported (and asked about), not a newer
        // one written meanwhile: that one still has to be reported.
        inner.disk = match inner.reported.take() {
            Some(reported) => reported,
            None => Fingerprint::of_disk(&inner.read_disk()?),
        };
        Ok(())
    }

    /// Moves the document to `new_path` after its file was renamed or
    /// moved there: the state on disk is taken from the file at the new
    /// path, text and format stay. A running [`Watch`] keeps watching the
    /// old path and has to be started anew. A document of [`Document::open_in`] gives
    /// up its open folder and works by path from then on.
    ///
    /// # Errors
    ///
    /// [`DocumentError::Read`] if the file at `new_path` is missing or
    /// cannot be read; the document keeps its old path then.
    pub fn relocate(&self, new_path: impl AsRef<Path>) -> Result<(), DocumentError> {
        let new_path = new_path.as_ref().to_path_buf();
        let mut inner = self.lock();
        let bytes = fs::read(&new_path).map_err(|e| DocumentError::Read(e.to_string()))?;
        inner.path = new_path;
        inner.disk = Fingerprint::of(&bytes);
        inner.reported = None;
        inner.place = None;
        Ok(())
    }

    /// Compares the file on disk with the state last read or saved.
    ///
    /// # Errors
    ///
    /// [`DocumentError::Read`] if the file exists but cannot be read.
    pub fn check_disk(&self) -> Result<Option<DiskChange>, DocumentError> {
        let mut inner = self.lock();
        let found = inner.check_disk()?;
        if let Some((_, state)) = found {
            inner.reported = Some(state);
        }
        Ok(found.map(|(change, _)| change))
    }

    /// Calls `listener` when the file changes from outside or disappears.
    /// The own saving is not reported, and the same state only once.
    /// `listener` runs on a background thread.
    ///
    /// # Errors
    ///
    /// [`DocumentError::Watch`] if the folder cannot be watched.
    pub fn watch(
        &self,
        listener: impl Fn(DiskChange) + Send + 'static,
    ) -> Result<Watch, DocumentError> {
        let path = self.path();
        // FSEvents reports resolved paths (/private/var for /var): watch the
        // folder of the resolved target and compare by file name. In an open folder the
        // file is never a link: its own name in the folder at the path.
        let target = match &self.lock().place {
            Some(place) => fs::canonicalize(place.dir.path())
                .map_or_else(|_| path.clone(), |folder| folder.join(&place.name)),
            None => fs::canonicalize(&path).unwrap_or(path),
        };
        let name = target
            .file_name()
            .map(std::ffi::OsStr::to_os_string)
            .ok_or_else(|| DocumentError::Watch("kein Dateiname".into()))?;
        let parent = target
            .parent()
            .ok_or_else(|| DocumentError::Watch("kein Ordner".into()))?;
        let dir = fs::canonicalize(parent).map_err(|e| DocumentError::Watch(e.to_string()))?;

        let weak: Weak<Mutex<Inner>> = Arc::downgrade(&self.inner);
        let stopped = Arc::new(AtomicBool::new(false));
        let handler_stopped = Arc::clone(&stopped);
        let mut debouncer = new_debouncer(
            Duration::from_millis(200),
            None,
            move |result: DebounceEventResult| {
                // On errors (lost events, rescan) check the file anyway.
                let concerns_file = result.map_or(true, |events| {
                    events.iter().any(|event| {
                        event
                            .paths
                            .iter()
                            .any(|p| p.file_name() == Some(name.as_os_str()))
                    })
                });
                if !concerns_file {
                    return;
                }
                let Some(inner) = weak.upgrade() else { return };
                let change = {
                    let mut guard = lock(&inner);
                    match guard.check_disk() {
                        // Asked after reading the file, so what was read before the end
                        // was there before it. An unreported state stays unreported.
                        _ if handler_stopped.load(Ordering::SeqCst) => None,
                        Ok(Some((change, state))) if guard.reported != Some(state) => {
                            guard.reported = Some(state);
                            Some(change)
                        }
                        _ => None,
                    }
                };
                if let Some(change) = change {
                    listener(change);
                }
            },
        )
        .map_err(|e| DocumentError::Watch(e.to_string()))?;
        debouncer
            .watch(&dir, RecursiveMode::NonRecursive)
            .map_err(|e| DocumentError::Watch(e.to_string()))?;
        Ok(Watch {
            stopped,
            _debouncer: debouncer,
        })
    }
}

fn lock(inner: &Mutex<Inner>) -> MutexGuard<'_, Inner> {
    inner.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Replaces the file `name` of `dir` with `bytes` if it still holds the state `disk`.
fn replace_unchanged(
    dir: &OpenDir,
    name: &str,
    bytes: &[u8],
    disk: Fingerprint,
) -> Result<(), DocumentError> {
    let limit = match disk {
        Fingerprint::Present { len, .. } => len,
        Fingerprint::Missing | Fingerprint::Refused => 0,
    };
    dir.replace(name, bytes, limit, |current| {
        Fingerprint::of(current) == disk
    })
    .map_err(|e| match e {
        // E.g. write protection; not a change of the file.
        ReplaceError::Refused(OpenRefusal::Unreadable(e))
            if e.kind() != io::ErrorKind::NotFound =>
        {
            DocumentError::Write(e.to_string())
        }
        ReplaceError::Changed | ReplaceError::Refused(_) => DocumentError::ChangedOnDisk,
        ReplaceError::Write(e) => DocumentError::Write(e.to_string()),
    })
}

/// Text of the file at `path` as [`Document::text`] gives it (decoded,
/// with `\n`, without byte order mark).
pub(crate) fn read_text(path: &Path) -> Result<String, DocumentError> {
    read(path).map(|(text, _, _)| text)
}

/// Reads and decodes the file at `path`.
fn read(path: &Path) -> Result<(String, TextFormat, Fingerprint), DocumentError> {
    let bytes = fs::read(path).map_err(|e| DocumentError::Read(e.to_string()))?;
    let (text, format) = decode(&bytes)?;
    Ok((text, format, Fingerprint::of(&bytes)))
}

/// Detects encoding, byte order mark and line ending, returns the text
/// with `\n`.
fn decode(bytes: &[u8]) -> Result<(String, TextFormat), DocumentError> {
    let (encoding, bom, raw) = if let Some((encoding, bom_len)) = Encoding::for_bom(bytes) {
        let body = bytes.get(bom_len..).unwrap_or_default();
        let (text, had_errors) = encoding.decode_without_bom_handling(body);
        if had_errors {
            return Err(DocumentError::NotText);
        }
        (encoding, true, text.into_owned())
    } else if let Ok(text) = std::str::from_utf8(bytes) {
        (UTF_8, false, text.to_owned())
    } else if bytes.contains(&0) || looks_like_damaged_utf8(bytes) {
        return Err(DocumentError::NotText);
    } else {
        let mut detector = EncodingDetector::new(Iso2022JpDetection::Deny);
        detector.feed(bytes, true);
        let encoding = detector.guess(None, Utf8Detection::Deny);
        let (text, had_errors) = encoding.decode_without_bom_handling(bytes);
        // Some legacy encodings do not give the same bytes back; such a file
        // would change on saving, so it is not opened.
        if had_errors || encoding.encode(&text).0.as_ref() != bytes {
            return Err(DocumentError::NotText);
        }
        (encoding, false, text.into_owned())
    };
    let line_ending = detect_line_ending(&raw);
    let text = normalize(&raw).into_owned();
    Ok((
        text,
        TextFormat {
            encoding,
            bom,
            line_ending,
        },
    ))
}

/// Mostly valid UTF-8 with a few broken bytes: decoding it in a legacy
/// encoding would garble every umlaut, and saving as UTF-8 later would
/// keep that garbled text for good.
fn looks_like_damaged_utf8(bytes: &[u8]) -> bool {
    let (text, _) = UTF_8.decode_without_bom_handling(bytes);
    let (mut valid, mut broken) = (0usize, 0usize);
    for c in text.chars() {
        match c {
            '\u{FFFD}' => broken += 1,
            c if !c.is_ascii() => valid += 1,
            _ => {}
        }
    }
    valid > 0 && valid >= broken
}

/// The most frequent line ending; a tie or none at all gives `Lf`.
fn detect_line_ending(text: &str) -> LineEnding {
    let (mut lf, mut crlf, mut cr) = (0usize, 0usize, 0usize);
    let mut bytes = text.bytes().peekable();
    while let Some(byte) = bytes.next() {
        match byte {
            b'\r' if bytes.peek() == Some(&b'\n') => {
                bytes.next();
                crlf += 1;
            }
            b'\r' => cr += 1,
            b'\n' => lf += 1,
            _ => {}
        }
    }
    if crlf > lf && crlf > cr {
        LineEnding::Crlf
    } else if cr > lf && cr > crlf {
        LineEnding::Cr
    } else {
        LineEnding::Lf
    }
}

/// Turns `\r\n` and `\r` into `\n`.
fn normalize(text: &str) -> Cow<'_, str> {
    if text.contains('\r') {
        Cow::Owned(text.replace("\r\n", "\n").replace('\r', "\n"))
    } else {
        Cow::Borrowed(text)
    }
}

/// Encodes `text` (with `\n`) in `format`.
fn encode(text: &str, format: TextFormat) -> Result<Vec<u8>, DocumentError> {
    let text: Cow<'_, str> = match format.line_ending {
        LineEnding::Lf => Cow::Borrowed(text),
        LineEnding::Crlf => Cow::Owned(text.replace('\n', "\r\n")),
        LineEnding::Cr => Cow::Owned(text.replace('\n', "\r")),
    };
    let encoding = format.encoding;
    // encoding_rs never encodes to UTF-16, so that is done here.
    if encoding == UTF_16LE || encoding == UTF_16BE {
        let little = encoding == UTF_16LE;
        let mut bytes = Vec::with_capacity(text.len() * 2 + 2);
        let units = format.bom.then_some(0xFEFF_u16).into_iter();
        for unit in units.chain(text.encode_utf16()) {
            if little {
                bytes.extend_from_slice(&unit.to_le_bytes());
            } else {
                bytes.extend_from_slice(&unit.to_be_bytes());
            }
        }
        return Ok(bytes);
    }
    let mut bytes = Vec::with_capacity(text.len() + 3);
    if format.bom {
        // Only UTF-8 has a byte order mark besides UTF-16.
        bytes.extend_from_slice(b"\xEF\xBB\xBF");
    }
    if encoding == UTF_8 {
        bytes.extend_from_slice(text.as_bytes());
        return Ok(bytes);
    }
    let (encoded, _, had_unmappable) = encoding.encode(&text);
    if had_unmappable {
        // encoding_rs would write `&#…;` instead; name the first culprit.
        let character = text
            .chars()
            .find(|c| encoding.encode(c.encode_utf8(&mut [0; 4])).2)
            .map(String::from)
            .unwrap_or_default();
        return Err(DocumentError::Unencodable {
            encoding: encoding.name().to_owned(),
            character,
        });
    }
    bytes.extend_from_slice(&encoded);
    Ok(bytes)
}

/// The error of a save for what [`OpenDir::write`] refused.
fn write_error(refusal: &WriteRefusal) -> DocumentError {
    DocumentError::Write(match refusal {
        WriteRefusal::Link => NO_SAVE_THROUGH_LINK.to_owned(),
        WriteRefusal::NotPlainFile => "Die Datei ist keine gewöhnliche Datei.".to_owned(),
        WriteRefusal::Failed(e) => e.to_string(),
    })
}

/// Replaces the file at `path` with `bytes` through a temporary file in the same folder; a
/// symbolic link at `path` is refused. On macOS and Linux the folder is opened once and the
/// file written there with [`OpenDir::write`]; elsewhere the same rules apply by path.
/// Rights lose setuid, setgid and sticky bit.
pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), DocumentError> {
    #[cfg(any(target_vendor = "apple", target_os = "linux"))]
    {
        let failed = |reason: String| DocumentError::Write(reason);
        let folder = match path.parent() {
            Some(folder) if !folder.as_os_str().is_empty() => folder,
            _ => Path::new("."),
        };
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| failed("Der Dateiname ist kein gültiger Text.".to_owned()))?;
        let dir = OpenDir::below(folder, Path::new("")).map_err(|refusal| match refusal {
            OpenRefusal::Unreadable(e) => failed(e.to_string()),
            _ => failed("Der Ordner der Datei ist kein Ordner.".to_owned()),
        })?;
        dir.write(name, bytes)
            .map_err(|refusal| write_error(&refusal))
    }
    #[cfg(not(any(target_vendor = "apple", target_os = "linux")))]
    {
        if is_link(path) {
            return Err(write_error(&WriteRefusal::Link));
        }
        crate::dir::put_by_path(path, bytes).map_err(|e| DocumentError::Write(e.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::{DiskChange, Document, DocumentError, LineEnding};
    use encoding_rs::{UTF_8, UTF_16BE, UTF_16LE, WINDOWS_1252};
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::mpsc;
    use std::time::Duration;

    /// Fresh directory under the system temp dir, removed on drop.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "amiscara-writer-core-{name}-{}",
                std::process::id()
            ));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).expect("temp dir");
            Self(dir)
        }

        fn file(&self, name: &str, bytes: &[u8]) -> PathBuf {
            let path = self.0.join(name);
            fs::write(&path, bytes).expect("write");
            path
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn leftovers(dir: &Path) -> Vec<String> {
        fs::read_dir(dir)
            .expect("read dir")
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".amiscara-tmp"))
            .collect()
    }

    #[test]
    fn create_makes_an_empty_utf8_file() {
        let dir = TempDir::new("create");
        let path = dir.0.join("neu.md");
        let doc = Document::create(&path).expect("create");
        assert_eq!(doc.text(), "");
        assert_eq!(fs::read(&path).expect("read"), b"");
        let format = doc.format();
        assert_eq!(format.encoding, UTF_8);
        assert!(!format.bom);
        assert_eq!(format.line_ending, LineEnding::Lf);
        assert_eq!(doc.check_disk(), Ok(None));
        doc.save("# Neu\n", false).expect("save");
        assert_eq!(fs::read_to_string(&path).expect("read"), "# Neu\n");
    }

    #[test]
    fn create_leaves_an_existing_file_alone() {
        let dir = TempDir::new("create-exists");
        let path = dir.file("da.md", b"bleibt\n");
        assert!(matches!(
            Document::create(&path),
            Err(DocumentError::Exists)
        ));
        assert_eq!(fs::read(&path).expect("read"), b"bleibt\n");
        assert_eq!(
            DocumentError::Exists.to_string(),
            "Die Datei gibt es schon."
        );
    }

    #[test]
    fn create_in_a_missing_folder_fails_to_write() {
        let dir = TempDir::new("create-missing");
        let path = dir.0.join("fehlt").join("neu.md");
        assert!(matches!(
            Document::create(&path),
            Err(DocumentError::Write(_))
        ));
    }

    #[test]
    fn open_edit_save_round_trip() {
        let dir = TempDir::new("round-trip");
        let path = dir.file("notiz.md", "# Überschrift\n".as_bytes());

        let doc = Document::open(&path).expect("open");
        assert_eq!(doc.text(), "# Überschrift\n");
        assert_eq!(doc.path(), path);

        doc.save("# Neu\n\nText mit **fett**\n", false)
            .expect("save");
        assert_eq!(doc.text(), "# Neu\n\nText mit **fett**\n");
        assert_eq!(fs::read_to_string(&path).expect("read"), doc.text());

        let reopened = Document::open(&path).expect("reopen");
        assert_eq!(reopened.text(), doc.text());
        assert!(leftovers(&dir.0).is_empty());
    }

    #[test]
    fn unchanged_save_keeps_bytes() {
        let dir = TempDir::new("bytes");
        let mut utf16le = vec![0xFF, 0xFE];
        let mut utf16be = vec![0xFE, 0xFF];
        for unit in "Grüße 😀\r\nZeile\r\n".encode_utf16() {
            utf16le.extend_from_slice(&unit.to_le_bytes());
            utf16be.extend_from_slice(&unit.to_be_bytes());
        }
        let cases: Vec<(
            &str,
            Vec<u8>,
            &'static encoding_rs::Encoding,
            bool,
            LineEnding,
        )> = vec![
            (
                "utf8.md",
                "Grüße\nZeile\n".into(),
                UTF_8,
                false,
                LineEnding::Lf,
            ),
            (
                "utf8-bom.md",
                b"\xEF\xBB\xBFGr\xC3\xBC\xC3\x9Fe\r\n".to_vec(),
                UTF_8,
                true,
                LineEnding::Crlf,
            ),
            ("utf16le.md", utf16le, UTF_16LE, true, LineEnding::Crlf),
            ("utf16be.md", utf16be, UTF_16BE, true, LineEnding::Crlf),
            (
                "cp1252.md",
                b"Gr\xfc\xdfe \x80\r\nZeile\r\n".to_vec(),
                WINDOWS_1252,
                false,
                LineEnding::Crlf,
            ),
            (
                "crlf.md",
                b"a\r\nb\r\n".to_vec(),
                UTF_8,
                false,
                LineEnding::Crlf,
            ),
            ("cr.md", b"a\rb\r".to_vec(), UTF_8, false, LineEnding::Cr),
            ("leer.md", Vec::new(), UTF_8, false, LineEnding::Lf),
        ];
        for (name, bytes, encoding, bom, line_ending) in cases {
            let path = dir.file(name, &bytes);
            let doc = Document::open(&path).unwrap_or_else(|e| panic!("{name}: {e}"));
            let format = doc.format();
            assert_eq!(format.encoding, encoding, "{name}");
            assert_eq!(format.bom, bom, "{name}");
            assert_eq!(format.line_ending, line_ending, "{name}");
            assert!(!doc.text().contains('\r'), "{name}");
            assert!(!doc.text().starts_with('\u{FEFF}'), "{name}");
            doc.save(&doc.text(), false)
                .unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(fs::read(&path).expect("read"), bytes, "{name}");
        }
    }

    #[test]
    fn latin1_is_decoded() {
        let dir = TempDir::new("latin1");
        let path = dir.file("alt.md", b"Gr\xfc\xdfe\r\n");
        let doc = Document::open(&path).expect("open");
        assert_eq!(doc.text(), "Grüße\n");
        doc.save("Grüße!\n", false).expect("save");
        assert_eq!(fs::read(&path).expect("read"), b"Gr\xfc\xdfe!\r\n");
    }

    #[test]
    fn mixed_line_endings_become_uniform() {
        let dir = TempDir::new("mixed");
        let path = dir.file("mixed.md", b"a\r\nb\r\nc\nd\re");
        let doc = Document::open(&path).expect("open");
        assert_eq!(doc.text(), "a\nb\nc\nd\ne");
        assert_eq!(doc.format().line_ending, LineEnding::Crlf);
        doc.save(&doc.text(), false).expect("save");
        assert_eq!(fs::read(&path).expect("read"), b"a\r\nb\r\nc\r\nd\r\ne");

        // A tie falls back to `\n`.
        let tie = dir.file("tie.md", b"a\r\nb\n");
        assert_eq!(
            Document::open(&tie).expect("open").format().line_ending,
            LineEnding::Lf
        );
    }

    #[test]
    fn binary_is_rejected() {
        let dir = TempDir::new("binary");
        let path = dir.file("bild.md", &[0x89, b'P', b'N', b'G', 0x00, 0x00, 0xFF]);
        assert!(matches!(Document::open(&path), Err(DocumentError::NotText)));
    }

    #[test]
    fn damaged_utf8_is_rejected() {
        let dir = TempDir::new("damaged");
        // Valid UTF-8 umlauts with one stray Latin-1 byte.
        let path = dir.file("kaputt.md", "Grüße, schöne Äpfel ".as_bytes());
        let mut bytes = fs::read(&path).expect("read");
        bytes.push(0xFC);
        fs::write(&path, &bytes).expect("write");
        assert!(matches!(Document::open(&path), Err(DocumentError::NotText)));
    }

    #[cfg(unix)]
    #[test]
    fn save_keeps_group() {
        use std::os::unix::fs::MetadataExt as _;

        let dir = TempDir::new("group");
        let path = dir.file("notiz.md", b"alt\n");
        let before = fs::metadata(&path).expect("meta");
        let doc = Document::open(&path).expect("open");
        doc.save("neu\n", false).expect("save");
        let after = fs::metadata(&path).expect("meta");
        assert_eq!((after.uid(), after.gid()), (before.uid(), before.gid()));
    }

    #[test]
    fn missing_file_is_read_error() {
        let dir = TempDir::new("missing");
        let err = Document::open(dir.0.join("fehlt.md")).expect_err("must fail");
        assert!(matches!(err, DocumentError::Read(_)), "{err:?}");
    }

    #[test]
    fn unencodable_character_keeps_file() {
        let dir = TempDir::new("unencodable");
        let original = b"Gr\xfc\xdfe\n";
        let path = dir.file("alt.md", original);
        let doc = Document::open(&path).expect("open");
        assert_eq!(doc.format().encoding, WINDOWS_1252);

        let err = doc.save("Grüße 😀\n", false).expect_err("must fail");
        assert_eq!(
            err,
            DocumentError::Unencodable {
                encoding: "windows-1252".into(),
                character: "😀".into(),
            }
        );
        assert_eq!(fs::read(&path).expect("read"), original);
        assert_eq!(doc.text(), "Grüße\n");

        doc.save_as_utf8("Grüße 😀\n", false)
            .expect("save as UTF-8");
        assert_eq!(fs::read_to_string(&path).expect("read"), "Grüße 😀\n");
        assert_eq!(doc.format().encoding, UTF_8);
        assert!(!doc.format().bom);
    }

    #[test]
    fn failed_save_keeps_text() {
        let dir = TempDir::new("save-fails");
        let path = dir.file("notiz.md", b"alt");
        let doc = Document::open(&path).expect("open");
        fs::remove_dir_all(&dir.0).expect("remove dir");

        let err = doc.save("neu", true).expect_err("must fail");
        assert!(matches!(err, DocumentError::Write(_)), "{err:?}");
        assert_eq!(doc.text(), "alt");
    }

    #[test]
    fn save_in_dir_writes_by_name_in_the_format_of_the_file() {
        let dir = TempDir::new("save-in-dir");
        let bytes = b"\xEF\xBB\xBFeins\r\nzwei\r\n";
        dir.file("a.md", bytes);
        let open = crate::OpenDir::below(&dir.0, Path::new("")).expect("open");
        let read = open.read("a.md", 100).expect("read");
        let doc = Document::from_bytes(dir.0.join("a.md"), &read).expect("doc");
        assert_eq!(doc.text(), "eins\nzwei\n");
        doc.save_in_dir(&open, "a.md", "eins\ndrei\n")
            .expect("save");
        assert_eq!(
            fs::read(dir.0.join("a.md")).expect("read"),
            b"\xEF\xBB\xBFeins\r\ndrei\r\n"
        );
        assert_eq!(doc.text(), "eins\ndrei\n");
        assert!(leftovers(&dir.0).is_empty());

        // A change from outside, also one that makes the file larger, is not overwritten.
        fs::write(dir.0.join("a.md"), "von außen, länger als vorher\n").expect("write");
        assert_eq!(
            doc.save_in_dir(&open, "a.md", "mein\n"),
            Err(DocumentError::ChangedOnDisk)
        );
        fs::remove_file(dir.0.join("a.md")).expect("remove");
        assert_eq!(
            doc.save_in_dir(&open, "a.md", "mein\n"),
            Err(DocumentError::ChangedOnDisk)
        );
        assert!(!dir.0.join("a.md").exists());
    }

    #[cfg(unix)]
    #[test]
    fn save_keeps_permissions() {
        use std::os::unix::fs::PermissionsExt as _;

        let dir = TempDir::new("permissions");
        let path = dir.file("notiz.md", b"alt\n");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).expect("chmod");
        let doc = Document::open(&path).expect("open");
        doc.save("neu\n", false).expect("save");
        let mode = fs::metadata(&path).expect("meta").permissions().mode();
        assert_eq!(mode & 0o777, 0o640);
        assert!(leftovers(&dir.0).is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn save_drops_setuid_setgid_and_sticky_bit() {
        use std::os::unix::fs::PermissionsExt as _;

        let dir = TempDir::new("setuid");
        let path = dir.file("notiz.md", b"alt\n");
        if !crate::dir::mark_special(&path) {
            // The system refused the bits; nothing to test.
            return;
        }
        let doc = Document::open(&path).expect("open");
        doc.save("neu\n", false).expect("save");
        let mode = fs::metadata(&path).expect("meta").permissions().mode();
        assert_eq!(mode & 0o7777, 0o640);
    }

    #[cfg(unix)]
    #[test]
    fn saving_refuses_a_link_put_in_place_of_the_file() {
        use std::os::unix::fs::symlink;

        // The target reads like the file, differs from it or is missing.
        for target in [Some("alt\n"), Some("fremd\n"), None] {
            let dir = TempDir::new("link-instead");
            let outside = TempDir::new("link-target");
            let path = dir.file("notiz.md", b"alt\n");
            let away = outside.0.join("privat.md");
            let doc = Document::open(&path).expect("open");
            if let Some(text) = target {
                fs::write(&away, text).expect("write");
            }
            fs::remove_file(&path).expect("remove");
            symlink(&away, &path).expect("symlink");

            let refused = Err(DocumentError::Write(super::NO_SAVE_THROUGH_LINK.to_owned()));
            for overwrite in [false, true] {
                assert_eq!(doc.save("neu\n", overwrite), refused, "{target:?}");
                assert_eq!(doc.save_as_utf8("neu\n", overwrite), refused, "{target:?}");
            }
            // Also right after the state on disk was taken as known.
            doc.acknowledge_disk().expect("acknowledge");
            assert_eq!(doc.save("neu\n", false), refused, "{target:?}");
            // The way behind the first check refuses the link as well.
            assert_eq!(super::write_atomic(&path, b"neu\n"), refused, "{target:?}");

            assert_eq!(fs::read_to_string(&away).ok().as_deref(), target);
            assert!(super::is_link(&path));
            assert_eq!(doc.text(), "alt\n");
            assert!(leftovers(&dir.0).is_empty() && leftovers(&outside.0).is_empty());

            // With an ordinary file back in place it saves again.
            fs::remove_file(&path).expect("remove link");
            fs::write(&path, "alt\n").expect("write");
            doc.save("neu\n", true).expect("save");
            assert_eq!(fs::read(&path).expect("read"), b"neu\n");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_document_opened_through_a_link_is_read_but_not_saved() {
        use std::os::unix::fs::symlink;

        let dir = TempDir::new("open-link");
        let path = dir.file("ziel.md", b"alt\n");
        let link = dir.0.join("link.md");
        symlink("ziel.md", &link).expect("symlink");
        let doc = Document::open(&link).expect("open link");
        assert_eq!(doc.text(), "alt\n");
        assert!(matches!(
            doc.save("neu\n", true),
            Err(DocumentError::Write(_))
        ));
        assert_eq!(fs::read(&path).expect("read"), b"alt\n");
    }

    #[cfg(unix)]
    #[test]
    fn failed_utf8_save_keeps_encoding() {
        use std::os::unix::fs::PermissionsExt as _;

        let dir = TempDir::new("utf8-fails");
        let path = dir.file("alt.md", b"Gr\xfc\xdfe\n");
        let doc = Document::open(&path).expect("open");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o444)).expect("chmod");
        let err = doc
            .save_as_utf8("Grüße 😀\n", false)
            .expect_err("must fail");
        assert!(matches!(err, DocumentError::Write(_)), "{err:?}");
        assert_eq!(doc.format().encoding, WINDOWS_1252);
    }

    #[cfg(unix)]
    #[test]
    fn write_protected_file_is_not_replaced() {
        use std::os::unix::fs::PermissionsExt as _;

        let dir = TempDir::new("readonly");
        let path = dir.file("notiz.md", b"alt\n");
        let doc = Document::open(&path).expect("open");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o444)).expect("chmod");
        let err = doc.save("neu\n", false).expect_err("must fail");
        assert!(matches!(err, DocumentError::Write(_)), "{err:?}");
        assert_eq!(fs::read(&path).expect("read"), b"alt\n");

        // Also through an open folder: no change from outside, but a refusal to write.
        fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).expect("chmod");
        let open = crate::OpenDir::below(&dir.0, Path::new("")).expect("open");
        let doc = Document::open(&path).expect("open");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o444)).expect("chmod");
        let err = doc
            .save_in_dir(&open, "notiz.md", "neu\n")
            .expect_err("must fail");
        assert!(matches!(err, DocumentError::Write(_)), "{err:?}");
        assert_eq!(fs::read(&path).expect("read"), b"alt\n");
    }

    #[test]
    fn changed_on_disk_needs_overwrite() {
        let dir = TempDir::new("changed");
        let path = dir.file("notiz.md", b"alt\n");
        let doc = Document::open(&path).expect("open");
        fs::write(&path, b"von aussen, laenger\n").expect("write");
        assert_eq!(doc.check_disk(), Ok(Some(DiskChange::Modified)));

        assert_eq!(
            doc.save("meins\n", false),
            Err(DocumentError::ChangedOnDisk)
        );
        assert_eq!(fs::read(&path).expect("read"), b"von aussen, laenger\n");
        doc.save("meins\n", true).expect("overwrite");
        assert_eq!(fs::read(&path).expect("read"), b"meins\n");
        assert_eq!(doc.check_disk(), Ok(None));

        // Keeping the own version after a change: no question when saving.
        fs::write(&path, b"wieder von aussen\n").expect("write");
        doc.acknowledge_disk().expect("acknowledge");
        assert_eq!(doc.check_disk(), Ok(None));
        doc.save("meins\n", false).expect("save");

        // Reload takes the text from disk.
        fs::write(&path, b"neu von aussen\r\n").expect("write");
        doc.reload().expect("reload");
        assert_eq!(doc.text(), "neu von aussen\n");
        assert_eq!(doc.format().line_ending, LineEnding::Crlf);
        assert_eq!(doc.check_disk(), Ok(None));
    }

    #[test]
    fn keeping_acknowledges_the_reported_state_only() {
        let dir = TempDir::new("ack-reported");
        let path = dir.file("notiz.md", b"alt\n");
        let doc = Document::open(&path).expect("open");
        fs::write(&path, b"Stand A\n").expect("write A");
        assert_eq!(doc.check_disk(), Ok(Some(DiskChange::Modified)));
        // B arrives while the question about A is open.
        fs::write(&path, b"Stand B, laenger\n").expect("write B");
        doc.acknowledge_disk().expect("keep");
        assert_eq!(doc.check_disk(), Ok(Some(DiskChange::Modified)));
        assert_eq!(
            doc.save("meins\n", false),
            Err(DocumentError::ChangedOnDisk)
        );
    }

    #[test]
    fn change_of_same_length_is_found() {
        let dir = TempDir::new("same-length");
        let path = dir.file("notiz.md", b"aaaa\n");
        let doc = Document::open(&path).expect("open");
        fs::write(&path, b"bbbb\n").expect("write");
        assert_eq!(doc.check_disk(), Ok(Some(DiskChange::Modified)));
    }

    #[test]
    fn same_content_with_new_time_is_unchanged() {
        let dir = TempDir::new("touch");
        let path = dir.file("notiz.md", b"gleich\n");
        let doc = Document::open(&path).expect("open");
        std::thread::sleep(Duration::from_millis(20));
        fs::write(&path, b"gleich\n").expect("write");
        assert_eq!(doc.check_disk(), Ok(None));
    }

    #[test]
    fn removed_file_is_reported_and_saving_recreates_it() {
        let dir = TempDir::new("removed");
        let path = dir.file("notiz.md", b"alt\n");
        let doc = Document::open(&path).expect("open");
        fs::remove_file(&path).expect("remove");
        assert_eq!(doc.check_disk(), Ok(Some(DiskChange::Removed)));

        doc.acknowledge_disk().expect("acknowledge");
        doc.save("wieder da\n", false).expect("save");
        assert_eq!(fs::read(&path).expect("read"), b"wieder da\n");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = fs::metadata(&path).expect("meta").permissions().mode();
            assert_eq!(mode & 0o777, 0o644);
        }
    }

    /// How long a test waits for a change it expects: how soon the system tells of one is
    /// its own affair, on a busy machine it takes seconds.
    const TOLD_WITHIN: Duration = Duration::from_secs(60);

    /// Puts `bytes` at `path` at once, like most programs save: `fs::write` empties the
    /// file first, and on a busy machine a watcher sees and reports that as well.
    fn write_at_once(path: &Path, bytes: &[u8]) {
        let new = path.with_extension("neu");
        fs::write(&new, bytes).expect("write");
        fs::rename(&new, path).expect("rename");
    }

    #[test]
    fn watcher_reports_changes_from_outside_only() {
        let dir = TempDir::new("watch");
        let path = dir.file("notiz.md", b"alt\n");
        let other = dir.file("andere.md", b"x\n");
        let doc = Document::open(&path).expect("open");
        let (tx, rx) = mpsc::channel();
        let _watch = doc
            .watch(move |change| {
                let _ = tx.send(change);
            })
            .expect("watch");
        // Let the watcher start before touching files.
        std::thread::sleep(Duration::from_millis(300));

        // Own saving and other files stay quiet.
        doc.save("eigenes Sichern\n", false).expect("save");
        fs::write(&other, b"y\n").expect("write other");
        assert!(rx.recv_timeout(Duration::from_secs(1)).is_err());

        write_at_once(&path, b"von aussen\n");
        assert_eq!(rx.recv_timeout(TOLD_WITHIN), Ok(DiskChange::Modified));
        // The same state is reported once.
        write_at_once(&path, b"von aussen\n");
        assert!(rx.recv_timeout(Duration::from_secs(1)).is_err());

        fs::remove_file(&path).expect("remove");
        assert_eq!(rx.recv_timeout(TOLD_WITHIN), Ok(DiskChange::Removed));
    }

    #[test]
    fn nothing_that_happens_after_dropping_the_watch_is_reported() {
        // A bundle already on its way when the watch is dropped is the delicate one. When
        // it is, nobody can tell from outside, so several watches are dropped at
        // different times after the change.
        let watches: Vec<_> = (0..24)
            .map(|step| {
                std::thread::spawn(move || {
                    let dir = TempDir::new(&format!("watch-dropped-{step}"));
                    let path = dir.file("notiz.md", b"alt\n");
                    let doc = Document::open(&path).expect("open");
                    let (tx, rx) = mpsc::channel();
                    let watch = doc
                        .watch(move |change| {
                            let _ = tx.send(change);
                        })
                        .expect("watch");
                    std::thread::sleep(Duration::from_millis(300));
                    fs::write(&path, b"von aussen\n").expect("write");
                    std::thread::sleep(Duration::from_millis(100 + 10 * step));
                    drop(watch);
                    fs::remove_file(&path).expect("remove");
                    std::thread::sleep(Duration::from_millis(500));
                    rx.try_iter().any(|change| change == DiskChange::Removed)
                })
            })
            .collect();
        for (step, watch) in watches.into_iter().enumerate() {
            assert!(!watch.join().expect("no panic"), "watch {step}");
        }
    }

    #[test]
    fn relocate_follows_a_rename() {
        let dir = TempDir::new("relocate");
        let old = dir.file("alt.md", b"Inhalt\r\n");
        let doc = Document::open(&old).expect("open");
        let new = dir.0.join("neu.md");
        fs::rename(&old, &new).expect("rename");
        assert_eq!(doc.check_disk(), Ok(Some(DiskChange::Removed)));

        doc.relocate(&new).expect("relocate");
        assert_eq!(doc.path(), new);
        assert_eq!(doc.check_disk(), Ok(None));
        assert_eq!(doc.text(), "Inhalt\n");
        assert_eq!(doc.format().line_ending, LineEnding::Crlf);

        doc.save("Neu\n", false).expect("save");
        assert_eq!(fs::read(&new).expect("read"), b"Neu\r\n");
        assert!(!old.exists());
    }

    #[test]
    fn relocate_to_missing_file_keeps_path() {
        let dir = TempDir::new("relocate-missing");
        let path = dir.file("da.md", b"x\n");
        let doc = Document::open(&path).expect("open");
        assert!(matches!(
            doc.relocate(dir.0.join("fehlt.md")),
            Err(DocumentError::Read(_))
        ));
        assert_eq!(doc.path(), path);
        assert_eq!(doc.check_disk(), Ok(None));
    }

    #[test]
    fn errors_have_german_messages() {
        assert_eq!(
            DocumentError::NotText.to_string(),
            "Die Datei ist keine Textdatei oder in einer unbekannten Kodierung."
        );
        assert!(
            DocumentError::Read("x".into())
                .to_string()
                .contains("gelesen")
        );
        assert!(
            DocumentError::Write("x".into())
                .to_string()
                .contains("gesichert")
        );
        assert_eq!(
            DocumentError::Unencodable {
                encoding: "windows-1252".into(),
                character: "😀".into()
            }
            .to_string(),
            "Das Zeichen „😀“ gibt es in der Kodierung windows-1252 nicht."
        );
        assert!(DocumentError::ChangedOnDisk.to_string().contains("außen"));
    }

    /// A document of [`Document::open_in`] whose file or folder is swapped after opening
    /// (#251). Only in temporary folders.
    #[cfg(unix)]
    mod in_open_folder {
        use std::fs;
        use std::os::unix::fs::symlink;
        use std::path::Path;
        use std::sync::mpsc;
        use std::thread;
        use std::time::Duration;

        use super::super::{DiskChange, Document, DocumentError};
        use crate::dir::OpenDir;

        const LIMIT: u64 = 1024;

        /// A folder `manuskript` with `01.md` and a folder `fremd` outside with `01.md`.
        fn setup() -> (tempfile::TempDir, tempfile::TempDir) {
            let dir = tempfile::tempdir().expect("tempdir");
            fs::create_dir(dir.path().join("manuskript")).expect("folder");
            fs::write(dir.path().join("manuskript/01.md"), "Eins.\n").expect("file");
            let outside = tempfile::tempdir().expect("tempdir");
            fs::write(outside.path().join("01.md"), "Fremd.\n").expect("file");
            (dir, outside)
        }

        fn open(root: &Path) -> Document {
            let dir = OpenDir::below(root, Path::new("manuskript")).expect("folder");
            Document::open_in(dir, "01.md", LIMIT).expect("open")
        }

        fn is_write(result: Result<(), DocumentError>) -> bool {
            matches!(result, Err(DocumentError::Write(_)))
        }

        #[test]
        fn works_like_a_document_by_path() {
            let (dir, _) = setup();
            let file = dir.path().join("manuskript/01.md");
            let doc = open(dir.path());
            assert_eq!(doc.path(), file);
            assert_eq!(doc.text(), "Eins.\n");
            doc.save("Zwei.\n", false).expect("save");
            assert_eq!(fs::read_to_string(&file).expect("read"), "Zwei.\n");
            fs::write(&file, "Drei.\n").expect("outside");
            assert_eq!(doc.check_disk(), Ok(Some(DiskChange::Modified)));
            assert_eq!(
                doc.save("Vier.\n", false),
                Err(DocumentError::ChangedOnDisk)
            );
            doc.reload().expect("reload");
            assert_eq!(doc.text(), "Drei.\n");
            let again = doc.open_again().expect("again");
            assert_eq!(again.text(), "Drei.\n");
            fs::remove_file(&file).expect("remove");
            assert_eq!(doc.check_disk(), Ok(Some(DiskChange::Removed)));
            doc.create_again().expect("create");
            assert_eq!(doc.create_again(), Err(DocumentError::Exists));
            doc.save("Fünf.\n", true).expect("save");
            assert_eq!(fs::read_to_string(&file).expect("read"), "Fünf.\n");
            // Known as gone: saving creates the file, unless one is back meanwhile.
            fs::remove_file(&file).expect("remove");
            doc.acknowledge_disk().expect("acknowledge");
            doc.save("Sechs.\n", false).expect("save");
            assert_eq!(fs::read_to_string(&file).expect("read"), "Sechs.\n");
            fs::remove_file(&file).expect("remove");
            doc.acknowledge_disk().expect("acknowledge");
            fs::write(&file, "Zurück.\n").expect("back");
            assert_eq!(
                doc.save("Sieben.\n", false),
                Err(DocumentError::ChangedOnDisk)
            );
            assert_eq!(fs::read_to_string(&file).expect("read"), "Zurück.\n");
        }

        #[test]
        fn a_link_put_at_the_file_is_neither_read_nor_written() {
            let (dir, outside) = setup();
            let file = dir.path().join("manuskript/01.md");
            let doc = open(dir.path());
            fs::remove_file(&file).expect("remove");
            symlink(outside.path().join("01.md"), &file).expect("link");
            assert_eq!(doc.check_disk(), Ok(Some(DiskChange::Modified)));
            assert!(matches!(doc.reload(), Err(DocumentError::Read(_))));
            assert!(matches!(doc.open_again(), Err(DocumentError::Read(_))));
            assert_eq!(
                doc.save("Mein.\n", false),
                Err(DocumentError::ChangedOnDisk)
            );
            assert!(is_write(doc.save("Mein.\n", true)));
            assert_eq!(doc.create_again(), Err(DocumentError::Exists));
            doc.remove_if_empty();
            assert_eq!(
                fs::read_to_string(outside.path().join("01.md")).expect("read"),
                "Fremd.\n"
            );
            assert!(fs::symlink_metadata(&file).expect("link").is_symlink());
            assert_eq!(doc.text(), "Eins.\n");
        }

        #[test]
        fn a_folder_swapped_for_a_link_counts_as_gone() {
            let (dir, outside) = setup();
            let doc = open(dir.path());
            fs::rename(dir.path().join("manuskript"), dir.path().join("alt")).expect("move");
            symlink(outside.path(), dir.path().join("manuskript")).expect("link");
            assert_eq!(doc.check_disk(), Ok(Some(DiskChange::Removed)));
            assert!(matches!(doc.reload(), Err(DocumentError::Read(_))));
            assert!(matches!(doc.open_again(), Err(DocumentError::Read(_))));
            assert_eq!(
                doc.save("Mein.\n", false),
                Err(DocumentError::ChangedOnDisk)
            );
            assert!(is_write(doc.save("Mein.\n", true)));
            assert!(is_write(doc.create_again()));
            assert_eq!(
                fs::read_to_string(outside.path().join("01.md")).expect("read"),
                "Fremd.\n"
            );
            assert_eq!(
                fs::read_to_string(dir.path().join("alt/01.md")).expect("read"),
                "Eins.\n"
            );
            assert_eq!(fs::read_dir(outside.path()).expect("list").count(), 1);
        }

        #[test]
        fn a_moved_folder_counts_as_gone() {
            let (dir, _) = setup();
            let doc = open(dir.path());
            fs::rename(dir.path().join("manuskript"), dir.path().join("alt")).expect("move");
            assert_eq!(doc.check_disk(), Ok(Some(DiskChange::Removed)));
            fs::rename(dir.path().join("alt"), dir.path().join("manuskript")).expect("back");
            assert_eq!(doc.check_disk(), Ok(None));
            // Moved with a link left behind that leads to it: still gone.
            fs::rename(dir.path().join("manuskript"), dir.path().join("alt")).expect("move");
            std::os::unix::fs::symlink(dir.path().join("alt"), dir.path().join("manuskript"))
                .expect("link");
            assert_eq!(doc.check_disk(), Ok(Some(DiskChange::Removed)));
            assert!(doc.save("Mein.\n", true).is_err());
            assert_eq!(
                fs::read_to_string(dir.path().join("alt/01.md")).expect("moved"),
                "Eins.\n"
            );
        }

        #[test]
        fn a_folder_above_moved_behind_a_link_counts_as_gone() {
            let (dir, _) = setup();
            let band = dir.path().join("band");
            fs::create_dir(&band).expect("band");
            fs::rename(dir.path().join("manuskript"), band.join("manuskript")).expect("in band");
            let doc = Document::open_in(
                OpenDir::below(&band, Path::new("manuskript")).expect("folder"),
                "01.md",
                LIMIT,
            )
            .expect("open");
            let away = dir.path().join("weg");
            fs::rename(&band, &away).expect("move");
            symlink(&away, &band).expect("link");
            assert_eq!(doc.check_disk(), Ok(Some(DiskChange::Removed)));
            assert!(doc.save("Mein.\n", true).is_err());
            assert_eq!(
                fs::read_to_string(away.join("manuskript/01.md")).expect("moved"),
                "Eins.\n"
            );
        }

        #[test]
        fn watching_a_pipe_put_at_the_file_blocks_nothing() {
            let (dir, _) = setup();
            let file = dir.path().join("manuskript/01.md");
            let doc = open(dir.path());
            let (tx, rx) = mpsc::channel();
            let _watch = doc
                .watch(move |change| {
                    let _ = tx.send(change);
                })
                .expect("watch");
            thread::sleep(Duration::from_millis(300));
            fs::remove_file(&file).expect("remove");
            let made = std::process::Command::new("mkfifo")
                .arg(&file)
                .status()
                .expect("mkfifo");
            assert!(made.success());
            // Removed may come first; the pipe is reported as a change in time.
            let mut seen = Vec::new();
            while let Ok(change) = rx.recv_timeout(Duration::from_secs(5)) {
                seen.push(change);
                if change == DiskChange::Modified {
                    break;
                }
            }
            assert_eq!(seen.last(), Some(&DiskChange::Modified));
        }

        #[test]
        fn a_pipe_put_at_the_file_blocks_nothing() {
            let (dir, _) = setup();
            let file = dir.path().join("manuskript/01.md");
            let doc = open(dir.path());
            fs::remove_file(&file).expect("remove");
            let made = std::process::Command::new("mkfifo")
                .arg(&file)
                .status()
                .expect("mkfifo");
            assert!(made.success());
            let (send, receive) = mpsc::channel();
            thread::spawn(move || {
                let results = (
                    doc.check_disk(),
                    matches!(doc.reload(), Err(DocumentError::Read(_))),
                    doc.save("Mein.\n", false),
                    matches!(doc.save("Mein.\n", true), Err(DocumentError::Write(_))),
                    matches!(doc.open_again(), Err(DocumentError::Read(_))),
                );
                let _ = send.send(results);
            });
            let results = receive
                .recv_timeout(Duration::from_secs(5))
                .expect("a pipe must not block");
            assert_eq!(
                results,
                (
                    Ok(Some(DiskChange::Modified)),
                    true,
                    Err(DocumentError::ChangedOnDisk),
                    true,
                    true
                )
            );
        }

        #[test]
        fn a_file_above_the_limit_is_not_read() {
            let (dir, _) = setup();
            let file = dir.path().join("manuskript/01.md");
            let doc = open(dir.path());
            fs::write(&file, vec![b'x'; 2 * LIMIT as usize]).expect("large");
            assert_eq!(doc.check_disk(), Ok(Some(DiskChange::Modified)));
            match doc.reload() {
                Err(DocumentError::Read(reason)) => assert!(reason.contains("1 KB"), "{reason}"),
                other => panic!("{other:?}"),
            }
            assert_eq!(
                doc.save("Mein.\n", false),
                Err(DocumentError::ChangedOnDisk)
            );
            assert_eq!(fs::metadata(&file).expect("meta").len(), 2 * LIMIT);
            let folder = OpenDir::below(dir.path(), Path::new("manuskript")).expect("folder");
            assert!(matches!(
                Document::open_in(folder, "01.md", LIMIT),
                Err(DocumentError::Read(_))
            ));
        }
    }
}
