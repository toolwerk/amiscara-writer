//! A chapter file open in the editor: read, save, watch for changes from outside and
//! settle a conflict without losing either version.
//!
//! Wraps `writer_core::Document`. Every way that would replace a version on disk or in
//! the editor first puts the other one as a conflict copy under
//! `<band>/werkstatt/konflikte/`, where the author finds it.
//!
//! The folder of the chapter is opened once with the chapter (`Document::open_in`):
//! reading, saving, checking and watching reach the file through it, follow no link put
//! there later, at the file or on the way, wait at no pipe and read at most
//! [`MAX_MARKDOWN_BYTES`]. A folder moved away counts as a chapter that is gone.

use std::fs;
use std::io;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use chrono::{Local, NaiveDateTime};
use writer_core::{
    DiskChange, Document, DocumentError, FolderAnchor, OpenDir, OpenRefusal, Watch, WriteRefusal,
};
use writer_model::MAX_MARKDOWN_BYTES;

/// Folder of the chapters in a book folder.
const MANUSCRIPT: &str = "manuskript";
/// Folder of the conflict copies, relative to the book folder.
const CONFLICTS: [&str; 2] = ["werkstatt", "konflikte"];

/// How the file on disk changed, mirrors `writer_core::DiskChange`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum DiskChangeKind {
    /// The content differs from the state last read or saved.
    Modified,
    /// The file is gone (deleted or moved).
    Removed,
}

impl From<DiskChange> for DiskChangeKind {
    fn from(change: DiskChange) -> Self {
        match change {
            DiskChange::Modified => Self::Modified,
            DiskChange::Removed => Self::Removed,
        }
    }
}

/// Why reading, saving or watching a chapter failed, mirrors `writer_core::DocumentError`.
///
/// Flat: in Swift every case carries `message`, the German text of the core.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Error)]
#[uniffi(flat_error)]
pub enum DocumentFailure {
    /// The file changed on disk since it was last read or saved; nothing was written.
    ChangedOnDisk,
    /// The file cannot be read.
    Read { reason: String },
    /// The file cannot be written.
    Write { reason: String },
    /// The file is no text in a known encoding.
    NotText,
    /// A character does not exist in the encoding of the file; nothing was written.
    Unencodable { encoding: String, character: String },
    /// The file cannot be watched.
    Watch { reason: String },
}

impl DocumentFailure {
    fn to_core(&self) -> DocumentError {
        match self {
            Self::ChangedOnDisk => DocumentError::ChangedOnDisk,
            Self::Read { reason } => DocumentError::Read(reason.clone()),
            Self::Write { reason } => DocumentError::Write(reason.clone()),
            Self::NotText => DocumentError::NotText,
            Self::Unencodable {
                encoding,
                character,
            } => DocumentError::Unencodable {
                encoding: encoding.clone(),
                character: character.clone(),
            },
            Self::Watch { reason } => DocumentError::Watch(reason.clone()),
        }
    }

    fn write(e: &io::Error) -> Self {
        Self::Write {
            reason: e.to_string(),
        }
    }
}

impl std::fmt::Display for DocumentFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.to_core().fmt(f)
    }
}

impl std::error::Error for DocumentFailure {}

impl From<DocumentError> for DocumentFailure {
    fn from(err: DocumentError) -> Self {
        match err {
            DocumentError::ChangedOnDisk => Self::ChangedOnDisk,
            DocumentError::Read(reason) => Self::Read { reason },
            DocumentError::Write(reason) => Self::Write { reason },
            DocumentError::NotText => Self::NotText,
            DocumentError::Unencodable {
                encoding,
                character,
            } => Self::Unencodable {
                encoding,
                character,
            },
            DocumentError::Watch(reason) => Self::Watch { reason },
            // Only `Document::create` gives it; a file in the way is a change from outside.
            DocumentError::Exists => Self::ChangedOnDisk,
        }
    }
}

/// Told when the chapter file changes from outside or disappears. Runs on a background
/// thread.
#[uniffi::export(with_foreign)]
pub trait DiskListener: Send + Sync {
    fn changed(&self, change: DiskChangeKind);
}

/// A chapter file with the text last read or saved.
#[derive(uniffi::Object)]
pub struct ChapterDocument {
    document: Document,
    /// The folder of the band, opened with the chapter when it lies in its
    /// `manuskript` folder, and where its path led then: conflict copies go there,
    /// never through a path swapped meanwhile, and only while the band is still there.
    book: Option<(OpenDir, FolderAnchor)>,
    watch: Mutex<Option<Watch>>,
}

impl ChapterDocument {
    fn watch_slot(&self) -> MutexGuard<'_, Option<Watch>> {
        self.watch.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[uniffi::export]
impl ChapterDocument {
    /// Reads the chapter file at `path`, in any encoding the core knows, at most
    /// [`MAX_MARKDOWN_BYTES`], and keeps its folder open.
    ///
    /// # Errors
    ///
    /// `Read` if the file cannot be read, is a link, no ordinary file or too large,
    /// `NotText` if it is no text.
    #[uniffi::constructor]
    pub fn open(path: String) -> Result<Arc<Self>, DocumentFailure> {
        let path = Path::new(&path);
        refuse_link(path, read_link_failure)?;
        let name =
            path.file_name()
                .and_then(|n| n.to_str())
                .ok_or_else(|| DocumentFailure::Read {
                    reason: "Der Dateiname ist kein gültiger Text.".into(),
                })?;
        let folder = match path.parent() {
            Some(folder) if !folder.as_os_str().is_empty() => folder,
            _ => Path::new("."),
        };
        let refused = |refusal| match refusal {
            OpenRefusal::Unreadable(e) => DocumentFailure::Read {
                reason: e.to_string(),
            },
            _ => DocumentFailure::Read {
                reason: "Der Ordner des Kapitels ist kein Ordner.".into(),
            },
        };
        // In a band the folder of the band is held as well, and `manuskript` is opened
        // from it without following a link.
        let book_path = folder
            .parent()
            .filter(|_| folder.file_name().and_then(|n| n.to_str()) == Some(MANUSCRIPT));
        let (book, dir) = match book_path {
            Some(book_path) => {
                let book = OpenDir::below(book_path, Path::new("")).map_err(refused)?;
                let dir = book.folder(MANUSCRIPT).map_err(refused)?;
                let anchor = FolderAnchor::of(book_path);
                (Some((book, anchor)), dir)
            }
            None => (
                None,
                OpenDir::below(folder, Path::new("")).map_err(refused)?,
            ),
        };
        Ok(Arc::new(Self {
            document: Document::open_in(dir, name, MAX_MARKDOWN_BYTES)?,
            book,
            watch: Mutex::new(None),
        }))
    }

    /// Path of the file.
    #[must_use]
    pub fn path(&self) -> String {
        self.document.path().to_string_lossy().into_owned()
    }

    /// Text as last read or saved, with `\n`, without byte order mark.
    #[must_use]
    pub fn text(&self) -> String {
        self.document.text()
    }

    /// Writes `text` in the format of the file. Without `overwrite` a file changed from
    /// outside since it was last read or saved stays untouched.
    ///
    /// # Errors
    ///
    /// `ChangedOnDisk` without `overwrite` if the file changed, `Unencodable` or `Write`;
    /// the file stays unchanged then.
    pub fn save(&self, text: String, overwrite: bool) -> Result<(), DocumentFailure> {
        refuse_link(&self.document.path(), write_link_failure)?;
        Ok(self.document.save(&text, overwrite)?)
    }

    /// Compares the file with the state last read or saved.
    ///
    /// # Errors
    ///
    /// `Read` if the file exists but cannot be read.
    pub fn check_disk(&self) -> Result<Option<DiskChangeKind>, DocumentFailure> {
        Ok(self.document.check_disk()?.map(Into::into))
    }

    /// Reads the file again; the document keeps its state if that fails.
    ///
    /// # Errors
    ///
    /// Like `open`.
    pub fn reload(&self) -> Result<(), DocumentFailure> {
        refuse_link(&self.document.path(), read_link_failure)?;
        Ok(self.document.reload()?)
    }

    /// Takes the state on disk that was reported last as known, without reading it.
    ///
    /// # Errors
    ///
    /// `Read` if the file cannot be read.
    pub fn acknowledge_disk(&self) -> Result<(), DocumentFailure> {
        Ok(self.document.acknowledge_disk()?)
    }

    /// Tells `listener` about changes from outside until `stop_watching` or the end of
    /// the document; a running watch is replaced.
    ///
    /// # Errors
    ///
    /// `Watch` if the folder cannot be watched.
    pub fn watch(&self, listener: Arc<dyn DiskListener>) -> Result<(), DocumentFailure> {
        let watch = self
            .document
            .watch(move |change| listener.changed(change.into()))?;
        *self.watch_slot() = Some(watch);
        Ok(())
    }

    /// Ends watching.
    pub fn stop_watching(&self) {
        *self.watch_slot() = None;
    }

    /// Keeps `text` (the version in the editor) after a change from outside: the version
    /// on disk goes to a conflict copy first, then `text` replaces it. Returns the path
    /// of the copy.
    ///
    /// # Errors
    ///
    /// If the copy cannot be written, nothing else happens. `ChangedOnDisk` if the file
    /// changed again after it was copied; the file then keeps that newer version and
    /// the question has to be asked again.
    pub fn keep_mine(&self, text: String) -> Result<String, DocumentFailure> {
        let path = self.document.path();
        // A second document of the same file: it knows exactly the version copied, so
        // its save without `overwrite` fails if yet another one arrives meanwhile.
        refuse_link(&path, read_link_failure)?;
        let theirs = self.document.open_again()?;
        let copy = self.conflict_copy(&theirs.text(), Local::now().naive_local())?;
        theirs.save(&text, false)?;
        self.settle_on(&theirs)?;
        Ok(copy)
    }

    /// Takes the version on disk after a change from outside: `text` (the version in the
    /// editor) goes to a conflict copy first, then the file is read again. Returns the
    /// path of the copy; the new text is `text()`.
    ///
    /// # Errors
    ///
    /// If the copy cannot be written, nothing else happens. `Read` or `NotText` if the
    /// file cannot be read again; the copy stays.
    pub fn take_theirs(&self, text: String) -> Result<String, DocumentFailure> {
        let path = self.document.path();
        refuse_link(&path, read_link_failure)?;
        // Only a version on disk that can be read is taken; else no copy is made.
        self.document.open_again()?;
        let copy = self.conflict_copy(&text, Local::now().naive_local())?;
        self.document.reload()?;
        Ok(copy)
    }

    /// Writes `text` to the file again after it disappeared and watches it anew with
    /// `listener`.
    ///
    /// # Errors
    ///
    /// `ChangedOnDisk` if a file is back at the path meanwhile, which stays untouched;
    /// `Write` if writing fails.
    pub fn recreate(
        &self,
        text: String,
        listener: Arc<dyn DiskListener>,
    ) -> Result<(), DocumentFailure> {
        // Claims the place at once: a file that came back meanwhile stays untouched
        // (`Exists` becomes `ChangedOnDisk`).
        self.document.create_again()?;
        if let Err(e) = self.document.save(&text, true) {
            // Leave no empty chapter behind; the text is still in the editor.
            self.document.remove_if_empty();
            return Err(e.into());
        }
        self.watch(listener)
    }
}

/// A chapter file that is a link: the loader does not take it as a chapter, and Writer
/// neither reads nor writes through it, so text never lands outside the series.
fn refuse_link(path: &Path, failure: fn() -> DocumentFailure) -> Result<(), DocumentFailure> {
    if fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(failure());
    }
    Ok(())
}

fn read_link_failure() -> DocumentFailure {
    DocumentFailure::Read {
        reason: "Die Kapiteldatei ist eine Verknüpfung, Writer folgt ihr nicht.".into(),
    }
}

fn write_link_failure() -> DocumentFailure {
    DocumentFailure::Write {
        reason: "Die Kapiteldatei ist eine Verknüpfung, Writer schreibt nicht hinein.".into(),
    }
}

#[uniffi::export]
impl ChapterDocument {
    /// Puts `text` as a conflict copy of this chapter into `werkstatt/konflikte` of the
    /// band folder opened with it, named as with [`write_conflict_copy`]. Returns the
    /// path of the copy.
    ///
    /// # Errors
    ///
    /// `Write` if the chapter does not lie in a `manuskript` folder or the copy cannot be
    /// written.
    pub fn write_conflict_copy(&self, text: String) -> Result<String, DocumentFailure> {
        self.conflict_copy(&text, Local::now().naive_local())
    }
}

impl ChapterDocument {
    fn conflict_copy(&self, text: &str, now: NaiveDateTime) -> Result<String, DocumentFailure> {
        let (book, anchor) = self.book.as_ref().ok_or_else(not_in_book)?;
        let chapter = self.document.path();
        // A band folder moved elsewhere (e.g. to the bin) gets no copy: it would look
        // saved but lie outside the series.
        let book_path = chapter
            .parent()
            .and_then(Path::parent)
            .ok_or_else(not_in_book)?;
        let still_there = book.is_still_at(book_path, anchor).unwrap_or(false);
        if !still_there {
            return Err(book_gone());
        }
        let stem = chapter_stem(&chapter)?;
        conflict_copy_in(book, &stem, text, now)
    }

    /// After `other`, a second document of the same file, saved it: takes the file as
    /// the known state. Fails with `ChangedOnDisk` if the file no longer holds what
    /// `other` wrote, so a version written in between is not overwritten later.
    fn settle_on(&self, other: &Document) -> Result<(), DocumentFailure> {
        self.document.reload()?;
        if self.document.text() == other.text() {
            Ok(())
        } else {
            Err(DocumentFailure::ChangedOnDisk)
        }
    }
}

/// Puts `text` as a conflict copy of the chapter at `chapter_path` into
/// `<band>/werkstatt/konflikte/`, named `<stem>-<JJJJ-MM-TT-HHMMSS>.md` in local time,
/// with `-2`, `-3` … if that exists. Never overwrites a file. Returns the path of the
/// copy.
///
/// # Errors
///
/// `Write` if the chapter does not lie in a `manuskript` folder or the copy cannot be
/// written.
#[uniffi::export]
pub fn write_conflict_copy(chapter_path: String, text: String) -> Result<String, DocumentFailure> {
    write_conflict_copy_at(Path::new(&chapter_path), &text, Local::now().naive_local())
}

fn write_conflict_copy_at(
    chapter: &Path,
    text: &str,
    now: NaiveDateTime,
) -> Result<String, DocumentFailure> {
    let manuscript = chapter.parent().ok_or_else(not_in_book)?;
    if manuscript.file_name().and_then(|n| n.to_str()) != Some(MANUSCRIPT) {
        return Err(not_in_book());
    }
    let book = manuscript.parent().ok_or_else(not_in_book)?;
    let stem = chapter_stem(chapter)?;
    // A book folder gone elsewhere is not brought back by a copy. The book folder is
    // opened once; `werkstatt/konflikte` and the copy are reached from it without
    // following a link, also if a folder is swapped meanwhile.
    let book = OpenDir::below(book, Path::new("")).map_err(|refusal| match refusal {
        OpenRefusal::Unreadable(e) if e.kind() != io::ErrorKind::NotFound => {
            DocumentFailure::write(&e)
        }
        _ => book_gone(),
    })?;
    conflict_copy_in(&book, &stem, text, now)
}

fn book_gone() -> DocumentFailure {
    DocumentFailure::Write {
        reason: "Der Ordner des Bandes ist nicht mehr da.".into(),
    }
}

fn not_in_book() -> DocumentFailure {
    DocumentFailure::Write {
        reason: "Das Kapitel liegt in keinem Ordner „manuskript“ eines Bandes.".into(),
    }
}

fn chapter_stem(chapter: &Path) -> Result<String, DocumentFailure> {
    chapter
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .ok_or_else(not_in_book)
}

/// Puts `text` as a conflict copy named after `stem` into `werkstatt/konflikte` below
/// the open band folder `book`, without following a link and never over a file.
fn conflict_copy_in(
    book: &OpenDir,
    stem: &str,
    text: &str,
    now: NaiveDateTime,
) -> Result<String, DocumentFailure> {
    let mut folder = book.try_clone().map_err(|e| DocumentFailure::write(&e))?;
    for part in CONFLICTS {
        folder = folder
            .create_folder(part, false)
            .map_err(|refusal| match refusal {
                // Never follow a link out of the series, as the loader does not either.
                WriteRefusal::Link => DocumentFailure::Write {
                    reason: format!("„{part}“ ist eine Verknüpfung, Writer legt dort nichts ab."),
                },
                WriteRefusal::NotPlainFile => DocumentFailure::Write {
                    reason: format!("„{part}“ ist kein Ordner, Writer legt dort nichts ab."),
                },
                WriteRefusal::Failed(e) => DocumentFailure::write(&e),
            })?;
    }
    let base = format!("{stem}-{}", now.format("%Y-%m-%d-%H%M%S"));
    for n in 1u32.. {
        let name = if n == 1 {
            format!("{base}.md")
        } else {
            format!("{base}-{n}.md")
        };
        match folder.create_file(&name, text.as_bytes()) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            // A cut-off copy is removed again: it would look like a whole version; the
            // text is still in the caller's hands.
            Err(e) => return Err(DocumentFailure::write(&e)),
        }
        return Ok(folder.path().join(name).to_string_lossy().into_owned());
    }
    unreachable!("u32 names run out")
}

#[cfg(test)]
mod tests {
    use super::{
        ChapterDocument, DiskChangeKind, DiskListener, DocumentFailure, write_conflict_copy_at,
    };
    use chrono::NaiveDate;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::{Arc, mpsc};
    use std::time::Duration;
    use tempfile::TempDir;

    fn now() -> chrono::NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 12, 7)
            .and_then(|d| d.and_hms_opt(9, 5, 3))
            .expect("date")
    }

    /// A book folder with one chapter, returns the folder and the chapter path.
    fn chapter(text: &[u8]) -> (TempDir, PathBuf) {
        let dir = TempDir::new().expect("temp");
        let manuscript = dir.path().join("baende/01-eins/manuskript");
        fs::create_dir_all(&manuscript).expect("folder");
        let path = manuscript.join("03-markt.md");
        fs::write(&path, text).expect("chapter");
        (dir, path)
    }

    fn conflicts(dir: &TempDir) -> PathBuf {
        dir.path().join("baende/01-eins/werkstatt/konflikte")
    }

    fn names(folder: &Path) -> Vec<String> {
        let mut names: Vec<_> = fs::read_dir(folder)
            .map(|entries| {
                entries
                    .filter_map(Result::ok)
                    .map(|e| e.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        names
    }

    fn open(path: &Path) -> Arc<ChapterDocument> {
        ChapterDocument::open(path.to_string_lossy().into_owned()).expect("open")
    }

    struct Channel(mpsc::Sender<DiskChangeKind>);

    impl DiskListener for Channel {
        fn changed(&self, change: DiskChangeKind) {
            let _ = self.0.send(change);
        }
    }

    #[test]
    fn conflict_copy_goes_to_the_workshop_of_the_book() {
        let (dir, path) = chapter(b"Kapitel\n");
        let copy = write_conflict_copy_at(&path, "Fassung „A“\r\nZeile\n", now()).expect("copy");
        let expected = conflicts(&dir).join("03-markt-2026-12-07-090503.md");
        assert_eq!(copy, expected.to_string_lossy());
        assert_eq!(
            fs::read_to_string(&expected).expect("read"),
            "Fassung „A“\r\nZeile\n"
        );
        assert_eq!(fs::read(&path).expect("chapter"), b"Kapitel\n");
    }

    #[test]
    fn conflict_copy_never_overwrites() {
        let (dir, path) = chapter(b"x\n");
        let first = write_conflict_copy_at(&path, "eins", now()).expect("first");
        let second = write_conflict_copy_at(&path, "zwei", now()).expect("second");
        let third = write_conflict_copy_at(&path, "drei", now()).expect("third");
        assert_ne!(first, second);
        assert_eq!(
            names(&conflicts(&dir)),
            vec![
                "03-markt-2026-12-07-090503-2.md",
                "03-markt-2026-12-07-090503-3.md",
                "03-markt-2026-12-07-090503.md",
            ]
        );
        assert_eq!(fs::read_to_string(&first).expect("1"), "eins");
        assert_eq!(fs::read_to_string(&second).expect("2"), "zwei");
        assert_eq!(fs::read_to_string(&third).expect("3"), "drei");
    }

    #[test]
    fn conflict_copy_needs_a_manuscript_folder() {
        let dir = TempDir::new().expect("temp");
        let path = dir.path().join("lose.md");
        fs::write(&path, b"x").expect("write");
        assert!(matches!(
            write_conflict_copy_at(&path, "x", now()),
            Err(DocumentFailure::Write { .. })
        ));
        assert_eq!(names(dir.path()), vec!["lose.md"]);
    }

    #[cfg(unix)]
    #[test]
    fn failed_conflict_copy_reports_write() {
        use std::os::unix::fs::PermissionsExt as _;
        let (dir, path) = chapter(b"x\n");
        let workshop = dir.path().join("baende/01-eins/werkstatt");
        fs::create_dir_all(&workshop).expect("workshop");
        fs::set_permissions(&workshop, fs::Permissions::from_mode(0o555)).expect("chmod");
        let result = write_conflict_copy_at(&path, "x", now());
        fs::set_permissions(&workshop, fs::Permissions::from_mode(0o755)).expect("chmod back");
        assert!(
            matches!(result, Err(DocumentFailure::Write { .. })),
            "{result:?}"
        );
    }

    #[test]
    fn conflict_copy_does_not_bring_back_a_book_folder() {
        let (dir, path) = chapter(b"x\n");
        fs::remove_dir_all(dir.path().join("baende/01-eins")).expect("remove book");
        assert!(matches!(
            write_conflict_copy_at(&path, "x", now()),
            Err(DocumentFailure::Write { .. })
        ));
        assert!(!dir.path().join("baende/01-eins").exists());
    }

    #[cfg(unix)]
    #[test]
    fn conflict_copy_does_not_follow_a_link() {
        let (dir, path) = chapter(b"x\n");
        let elsewhere = TempDir::new().expect("elsewhere");
        std::os::unix::fs::symlink(
            elsewhere.path(),
            dir.path().join("baende/01-eins/werkstatt"),
        )
        .expect("link");
        assert!(matches!(
            write_conflict_copy_at(&path, "x", now()),
            Err(DocumentFailure::Write { .. })
        ));
        assert!(names(elsewhere.path()).is_empty());

        // Also as the second folder on the way.
        fs::remove_file(dir.path().join("baende/01-eins/werkstatt")).expect("unlink");
        fs::create_dir(dir.path().join("baende/01-eins/werkstatt")).expect("workshop");
        std::os::unix::fs::symlink(elsewhere.path(), conflicts(&dir)).expect("link");
        let result = write_conflict_copy_at(&path, "x", now());
        assert!(
            matches!(&result, Err(DocumentFailure::Write { reason }) if reason.contains("„konflikte“ ist eine Verknüpfung")),
            "{result:?}"
        );
        assert!(names(elsewhere.path()).is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn a_chapter_that_turned_into_a_link_is_neither_read_nor_written() {
        let (dir, path) = chapter(b"alt\n");
        let doc = open(&path);
        let outside = dir.path().join("fremd.txt");
        fs::write(&outside, b"fremd\n").expect("outside");
        fs::remove_file(&path).expect("remove");
        std::os::unix::fs::symlink(&outside, &path).expect("link");
        assert!(matches!(
            doc.save("meins\n".into(), true),
            Err(DocumentFailure::Write { .. })
        ));
        assert!(matches!(doc.reload(), Err(DocumentFailure::Read { .. })));
        assert!(matches!(
            doc.keep_mine("meins\n".into()),
            Err(DocumentFailure::Read { .. })
        ));
        assert!(matches!(
            doc.take_theirs("meins\n".into()),
            Err(DocumentFailure::Read { .. })
        ));
        assert!(ChapterDocument::open(path.to_string_lossy().into_owned()).is_err());
        assert_eq!(fs::read(&outside).expect("outside"), b"fremd\n");
        assert_eq!(doc.text(), "alt\n");
        assert!(names(&conflicts(&dir)).is_empty());
    }

    #[test]
    fn a_chapter_above_the_limit_is_not_opened() {
        let (_dir, path) = chapter(b"");
        let size = writer_model::MAX_MARKDOWN_BYTES + 1;
        fs::File::options()
            .write(true)
            .open(&path)
            .and_then(|f| f.set_len(size))
            .expect("grow");
        assert!(matches!(
            ChapterDocument::open(path.to_string_lossy().into_owned()),
            Err(DocumentFailure::Read { .. })
        ));
    }

    #[test]
    fn a_folder_swapped_for_a_link_gets_nothing_written() {
        let (dir, path) = chapter(b"alt\n");
        let doc = open(&path);
        let manuscript = path.parent().expect("folder").to_path_buf();
        let outside = dir.path().join("fremd");
        fs::create_dir(&outside).expect("outside");
        fs::write(outside.join("03-markt.md"), b"fremd\n").expect("their file");
        fs::rename(&manuscript, dir.path().join("weg")).expect("move");
        std::os::unix::fs::symlink(&outside, &manuscript).expect("link");

        assert_eq!(doc.check_disk(), Ok(Some(DiskChangeKind::Removed)));
        let (tx, _rx) = mpsc::channel();
        assert!(
            doc.recreate("meins\n".into(), Arc::new(Channel(tx)))
                .is_err()
        );
        assert!(doc.keep_mine("meins\n".into()).is_err());
        assert!(doc.save("meins\n".into(), true).is_err());
        assert_eq!(names(&outside), vec!["03-markt.md".to_string()]);
        assert_eq!(
            fs::read(outside.join("03-markt.md")).expect("their"),
            b"fremd\n"
        );
        assert_eq!(
            fs::read(dir.path().join("weg/03-markt.md")).expect("moved"),
            b"alt\n"
        );
    }

    #[test]
    fn conflict_copies_go_only_to_the_band_folder_opened_with_the_chapter() {
        let (dir, path) = chapter(b"alt\n");
        let doc = open(&path);
        let band = dir.path().join("baende/01-eins");
        let outside = dir.path().join("fremd");
        fs::create_dir_all(outside.join("manuskript")).expect("outside");
        fs::write(&path, b"von aussen\n").expect("write");
        fs::rename(&band, dir.path().join("weg")).expect("move");
        std::os::unix::fs::symlink(&outside, &band).expect("link");

        assert!(doc.take_theirs("meins\n".into()).is_err());
        assert!(matches!(
            doc.write_conflict_copy("meins\n".into()),
            Err(DocumentFailure::Write { .. })
        ));
        assert!(!outside.join("werkstatt").exists());
        assert!(!dir.path().join("weg/werkstatt").exists());

        // Moved without a link: no copy in the moved band either.
        fs::remove_file(&band).expect("unlink");
        assert!(doc.write_conflict_copy("meins\n".into()).is_err());
        assert!(!dir.path().join("weg/werkstatt").exists());

        // Back in place: the copy goes to the band.
        fs::rename(dir.path().join("weg"), &band).expect("back");
        let copy = doc.write_conflict_copy("meins\n".into()).expect("copy");
        assert_eq!(fs::read_to_string(&copy).expect("copy"), "meins\n");
        assert_eq!(names(&conflicts(&dir)).len(), 1);
    }

    #[test]
    fn no_conflict_copy_when_a_folder_above_the_band_moved_behind_a_link() {
        let (dir, path) = chapter(b"alt\n");
        let doc = open(&path);
        let books = dir.path().join("baende");
        let away = dir.path().join("weg");
        fs::rename(&books, &away).expect("move");
        std::os::unix::fs::symlink(&away, &books).expect("link back");
        assert!(matches!(
            doc.write_conflict_copy("meins\n".into()),
            Err(DocumentFailure::Write { .. })
        ));
        assert!(!away.join("01-eins/werkstatt").exists());
    }

    #[test]
    fn take_theirs_of_an_unreadable_file_makes_no_copy() {
        let (dir, path) = chapter(b"alt\n");
        let doc = open(&path);
        fs::remove_file(&path).expect("remove");
        assert!(doc.take_theirs("meins\n".into()).is_err());
        assert!(names(&conflicts(&dir)).is_empty());
    }

    #[test]
    fn a_pipe_at_the_chapter_does_not_block_opening() {
        let (_dir, path) = chapter(b"");
        fs::remove_file(&path).expect("remove");
        let made = std::process::Command::new("mkfifo")
            .arg(&path)
            .status()
            .expect("mkfifo");
        assert!(made.success());
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let opened = ChapterDocument::open(path.to_string_lossy().into_owned());
            let _ = tx.send(matches!(opened, Err(DocumentFailure::Read { .. })));
        });
        assert!(rx.recv_timeout(Duration::from_secs(5)).expect("in time"));
    }

    #[test]
    fn settling_finds_a_version_written_after_the_own_save() {
        let (_dir, path) = chapter(b"alt\n");
        let doc = open(&path);
        let theirs = writer_core::Document::open(&path).expect("second document");
        theirs.save("meins\n", false).expect("save");
        // A third version lands between the own save and settling.
        fs::write(&path, b"dritte\n").expect("third");
        assert_eq!(doc.settle_on(&theirs), Err(DocumentFailure::ChangedOnDisk));
        assert_eq!(fs::read(&path).expect("read"), b"dritte\n");
        // The document knows the third version now: nothing overwrites it silently.
        assert_eq!(doc.text(), "dritte\n");
    }

    #[test]
    fn failed_recreate_leaves_no_empty_chapter() {
        let (_dir, path) = chapter(b"Gr\xfc\xdfe\n");
        let doc = open(&path);
        let (tx, _rx) = mpsc::channel();
        fs::remove_file(&path).expect("remove");
        // windows-1252 has no emoji: the save after claiming the path fails.
        assert!(matches!(
            doc.recreate("Grüße 😀\n".into(), Arc::new(Channel(tx))),
            Err(DocumentFailure::Unencodable { .. })
        ));
        assert!(!path.exists());
    }

    #[test]
    fn save_refuses_a_file_changed_from_outside() {
        let (_dir, path) = chapter(b"alt\n");
        let doc = open(&path);
        fs::write(&path, b"von aussen\n").expect("write");
        assert_eq!(doc.check_disk(), Ok(Some(DiskChangeKind::Modified)));
        assert_eq!(
            doc.save("meins\n".into(), false),
            Err(DocumentFailure::ChangedOnDisk)
        );
        assert_eq!(fs::read(&path).expect("read"), b"von aussen\n");
        assert_eq!(
            DocumentFailure::ChangedOnDisk.to_string(),
            "Die Datei wurde inzwischen von außen geändert."
        );
    }

    #[test]
    fn save_keeps_format_of_the_file() {
        let (_dir, path) = chapter(b"\xEF\xBB\xBFalt\r\n");
        let doc = open(&path);
        assert_eq!(doc.text(), "alt\n");
        doc.save("neu\nzwei\n".into(), false).expect("save");
        assert_eq!(
            fs::read(&path).expect("read"),
            b"\xEF\xBB\xBFneu\r\nzwei\r\n"
        );
        assert_eq!(doc.check_disk(), Ok(None));
    }

    #[test]
    fn keep_mine_copies_theirs_then_writes_mine() {
        let (dir, path) = chapter(b"alt\n");
        let doc = open(&path);
        fs::write(&path, b"von aussen\n").expect("write");
        assert_eq!(doc.check_disk(), Ok(Some(DiskChangeKind::Modified)));
        let copy = doc.keep_mine("meins\n".into()).expect("keep");
        assert_eq!(fs::read_to_string(&copy).expect("copy"), "von aussen\n");
        assert_eq!(fs::read(&path).expect("chapter"), b"meins\n");
        assert_eq!(names(&conflicts(&dir)).len(), 1);
        // Settled: the next save needs no overwrite.
        assert_eq!(doc.check_disk(), Ok(None));
        doc.save("meins, weiter\n".into(), false).expect("save");
    }

    #[test]
    fn keep_mine_without_copy_changes_nothing() {
        let (dir, path) = chapter(b"alt\n");
        let doc = open(&path);
        fs::write(&path, b"von aussen\n").expect("write");
        // The copy cannot be written: a file stands where the folder would be.
        fs::write(dir.path().join("baende/01-eins/werkstatt"), b"").expect("block");
        assert!(matches!(
            doc.keep_mine("meins\n".into()),
            Err(DocumentFailure::Write { .. })
        ));
        assert_eq!(fs::read(&path).expect("chapter"), b"von aussen\n");
        assert_eq!(
            doc.save("meins\n".into(), false),
            Err(DocumentFailure::ChangedOnDisk)
        );
    }

    #[test]
    fn keep_mine_of_a_missing_file_writes_nothing() {
        let (dir, path) = chapter(b"alt\n");
        let doc = open(&path);
        fs::remove_file(&path).expect("remove");
        assert!(matches!(
            doc.keep_mine("meins\n".into()),
            Err(DocumentFailure::Read { .. })
        ));
        assert!(!path.exists());
        assert!(names(&conflicts(&dir)).is_empty());
    }

    /// Someone puts a second name of a private file outside in place of the chapter:
    /// Writer neither opens it nor copies its text into `werkstatt/konflikte`, and the
    /// private file stays as it was.
    #[cfg(unix)]
    #[test]
    fn a_chapter_with_a_second_name_is_neither_read_nor_copied() {
        let (dir, path) = chapter(b"alt\n");
        let doc = open(&path);
        let outside = TempDir::new().expect("temp");
        let private = outside.path().join("privat.md");
        fs::write(&private, b"privat\n").expect("file");
        fs::remove_file(&path).expect("remove");
        if fs::hard_link(&private, &path).is_err() {
            // Another volume; nothing to test.
            return;
        }
        let reason =
            "Die Datei hat einen zweiten Namen (eine harte Verknüpfung), Writer liest sie nicht.";
        match ChapterDocument::open(path.to_string_lossy().into_owned()) {
            Err(DocumentFailure::Read { reason: got }) => assert_eq!(got, reason),
            other => panic!("{:?}", other.map(|_| ())),
        }
        assert_eq!(doc.check_disk(), Ok(Some(DiskChangeKind::Modified)));
        assert_eq!(
            doc.keep_mine("meins\n".into()),
            Err(DocumentFailure::Read {
                reason: reason.into()
            })
        );
        assert!(matches!(
            doc.take_theirs("meins\n".into()),
            Err(DocumentFailure::Read { .. })
        ));
        assert!(names(&conflicts(&dir)).is_empty());
        assert_eq!(fs::read(&private).expect("private"), b"privat\n");
    }

    #[test]
    fn take_theirs_copies_mine_then_reads_theirs() {
        let (dir, path) = chapter(b"alt\n");
        let doc = open(&path);
        fs::write(&path, b"von aussen\n").expect("write");
        let copy = doc.take_theirs("meins\n".into()).expect("take");
        assert_eq!(fs::read_to_string(&copy).expect("copy"), "meins\n");
        assert_eq!(doc.text(), "von aussen\n");
        assert_eq!(fs::read(&path).expect("chapter"), b"von aussen\n");
        assert_eq!(names(&conflicts(&dir)).len(), 1);
        assert_eq!(doc.check_disk(), Ok(None));
    }

    #[test]
    fn take_theirs_without_copy_keeps_the_document() {
        let (dir, path) = chapter(b"alt\n");
        let doc = open(&path);
        fs::write(&path, b"von aussen\n").expect("write");
        fs::write(dir.path().join("baende/01-eins/werkstatt"), b"").expect("block");
        assert!(matches!(
            doc.take_theirs("meins\n".into()),
            Err(DocumentFailure::Write { .. })
        ));
        assert_eq!(doc.text(), "alt\n");
        assert_eq!(doc.check_disk(), Ok(Some(DiskChangeKind::Modified)));
    }

    #[test]
    fn recreate_writes_a_missing_file_only() {
        let (_dir, path) = chapter(b"alt\n");
        let doc = open(&path);
        let (tx, _rx) = mpsc::channel();
        fs::remove_file(&path).expect("remove");
        assert_eq!(doc.check_disk(), Ok(Some(DiskChangeKind::Removed)));
        doc.recreate("meins\n".into(), Arc::new(Channel(tx.clone())))
            .expect("recreate");
        assert_eq!(fs::read(&path).expect("read"), b"meins\n");
        assert_eq!(doc.check_disk(), Ok(None));

        // Back from elsewhere meanwhile: stays untouched.
        fs::remove_file(&path).expect("remove");
        fs::write(&path, b"zurueck\n").expect("back");
        assert_eq!(
            doc.recreate("meins\n".into(), Arc::new(Channel(tx))),
            Err(DocumentFailure::ChangedOnDisk)
        );
        assert_eq!(fs::read(&path).expect("read"), b"zurueck\n");
    }

    #[test]
    fn watch_reports_changes_from_outside_until_stopped() {
        let (_dir, path) = chapter(b"alt\n");
        let doc = open(&path);
        let (tx, rx) = mpsc::channel();
        doc.watch(Arc::new(Channel(tx))).expect("watch");
        std::thread::sleep(Duration::from_millis(300));
        doc.save("eigenes\n".into(), false).expect("save");
        assert!(rx.recv_timeout(Duration::from_millis(800)).is_err());
        // At once, like most programs save: `fs::write` empties the file first, and on a
        // busy machine the watcher would see and report that as well.
        let new = path.with_extension("neu");
        fs::write(&new, b"von aussen\n").expect("write");
        fs::rename(&new, &path).expect("rename");
        // How long the system takes to tell of a change is its own affair.
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(60)),
            Ok(DiskChangeKind::Modified)
        );
        doc.stop_watching();
        fs::remove_file(&path).expect("remove");
        assert!(rx.recv_timeout(Duration::from_millis(800)).is_err());
    }
}
