//! Assignment of files to a UUID (`docs/konzept.md`, section Ablage,
//! "Zuordnung der Dateien" and "Verschobene, umbenannte, kopierte und
//! gelöschte Dateien").
//!
//! Suggestions and snapshots hang on a UUID per file, not on the path.
//! `files.json` in the data folder keeps per UUID the last path, the file
//! id (device and inode, on Windows volume serial number and file index),
//! the hash of the last text and when the file was last seen. Opening a
//! file finds its UUID by path, then file id, then hash; a UUID is only
//! given out when data for the file is stored for the first time.
//!
//! Times are Unix seconds and passed in by the caller, so the rules can be
//! tested without a clock.

use std::fmt;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

/// Name of the assignment file in the data folder.
pub const FILES_FILE: &str = "files.json";
/// Folder in the data folder with the suggestions per file (`<uuid>.json`).
pub const SUGGESTIONS_DIR: &str = "suggestions";
/// After this many seconds without being found, the suggestions of a file
/// are removed by the cleanup (30 days).
pub const ORPHAN_SECS: u64 = 30 * 86_400;
/// The cleanup runs at most once in this many seconds (24 hours).
pub const CLEANUP_EVERY_SECS: u64 = 86_400;
/// Version of the format of `files.json`.
const FORMAT: u32 = 1;

/// Identity of a file on its volume: device and inode on Mac and Linux,
/// volume serial number and file index on Windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileId {
    pub volume: u64,
    pub file: u64,
}

/// One file with data.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileEntry {
    pub id: Uuid,
    /// Last known path, canonical.
    pub path: PathBuf,
    /// File id at the last path, `None` where the platform has none. A
    /// known id is kept while the file cannot be read.
    pub file_id: Option<FileId>,
    /// SHA-256 (hex) of the last known text.
    pub hash: String,
    /// When the file was last found at `path`.
    pub last_seen: u64,
}

#[derive(Serialize, Deserialize)]
struct Stored {
    format: u32,
    last_cleanup: Option<u64>,
    files: Vec<FileEntry>,
}

/// Error while reading `files.json`.
#[derive(Debug)]
pub enum FileIndexError {
    /// The file could not be read.
    Io(io::Error),
    /// The file is not valid JSON or has an unknown format. It stays in
    /// place, so nothing is lost by a later save.
    Corrupt(String),
}

impl fmt::Display for FileIndexError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "files.json konnte nicht gelesen werden: {error}"),
            Self::Corrupt(message) => write!(f, "files.json ist ungültig: {message}"),
        }
    }
}

impl std::error::Error for FileIndexError {}

/// Result of [`FileIndex::cleanup`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Cleanup {
    /// `false` if the last cleanup was less than 24 hours ago.
    pub ran: bool,
    /// Files whose suggestions were removed in this run.
    pub removed: Vec<Uuid>,
    /// Files whose suggestions could not be removed, with the error, for
    /// the log of the app.
    pub failed: Vec<(Uuid, String)>,
}

/// Result of [`FileIndex::moved`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Moved {
    /// UUID of the file that was moved.
    pub id: Uuid,
    /// Entries of files that were overwritten at the new path; they are
    /// gone from the index and their suggestions are removed.
    pub replaced: Vec<Uuid>,
    /// Overwritten files whose suggestions could not be removed, with the
    /// error, for the log of the app. Their entry is gone anyway.
    pub failed: Vec<(Uuid, String)>,
}

/// SHA-256 (hex) of a text, the same as `writer_suggest::text_hash`. Callers
/// pass the normalised text of the document (`Document::text`).
#[must_use]
pub fn text_hash(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// File id of `path`, `None` if it cannot be read or the platform has none.
#[must_use]
pub fn file_id(path: &Path) -> Option<FileId> {
    platform_file_id(path)
}

#[cfg(unix)]
fn platform_file_id(path: &Path) -> Option<FileId> {
    use std::os::unix::fs::MetadataExt;
    let meta = fs::metadata(path).ok()?;
    Some(FileId {
        volume: meta.dev(),
        file: meta.ino(),
    })
}

#[cfg(windows)]
fn platform_file_id(path: &Path) -> Option<FileId> {
    let handle = winapi_util::Handle::from_path_any(path).ok()?;
    let info = winapi_util::file::information(&handle).ok()?;
    Some(FileId {
        volume: info.volume_serial_number(),
        file: info.file_index(),
    })
}

#[cfg(not(any(unix, windows)))]
fn platform_file_id(_path: &Path) -> Option<FileId> {
    None
}

/// Canonical form of a path: resolved with `fs::canonicalize`; for a path
/// that no longer exists its folder is resolved and the name appended;
/// unchanged if neither works.
fn normalize(path: &Path) -> PathBuf {
    if let Ok(canonical) = fs::canonicalize(path) {
        return canonical;
    }
    if let (Some(parent), Some(name)) = (path.parent(), path.file_name())
        && let Ok(parent) = fs::canonicalize(parent)
    {
        return parent.join(name);
    }
    path.to_path_buf()
}

/// Text of a path for comparing without the file system: lower case and
/// Unicode normal form C, so spellings that differ only in case or in
/// NFC/NFD (umlauts on APFS) fold together.
fn fold(path: &Path) -> String {
    use unicode_normalization::UnicodeNormalization;
    path.to_string_lossy().to_lowercase().nfc().collect()
}

/// `true` if the path can be read, for checking folders.
fn exists(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

/// `true` only if the path is missing for sure (`NotFound`); a file that
/// cannot be read (no permission, I/O error) does not count as missing.
fn missing(path: &Path) -> bool {
    fs::symlink_metadata(path).is_err_and(|error| error.kind() == io::ErrorKind::NotFound)
}

/// The assignment of files to UUIDs in the data folder.
#[derive(Debug)]
pub struct FileIndex {
    data_dir: PathBuf,
    last_cleanup: Option<u64>,
    files: Vec<FileEntry>,
    changed: bool,
}

impl FileIndex {
    /// Reads `files.json` from `data_dir`; a missing file gives an empty
    /// index.
    ///
    /// # Errors
    ///
    /// [`FileIndexError::Corrupt`] for invalid JSON or an unknown format
    /// (the file stays in place), [`FileIndexError::Io`] if it cannot be
    /// read.
    pub fn load(data_dir: &Path) -> Result<Self, FileIndexError> {
        let mut index = Self {
            data_dir: data_dir.to_path_buf(),
            last_cleanup: None,
            files: Vec::new(),
            changed: false,
        };
        let text = match fs::read_to_string(data_dir.join(FILES_FILE)) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(index),
            Err(error) => return Err(FileIndexError::Io(error)),
        };
        let stored: Stored = serde_json::from_str(&text)
            .map_err(|error| FileIndexError::Corrupt(error.to_string()))?;
        if stored.format != FORMAT {
            return Err(FileIndexError::Corrupt(format!(
                "unbekanntes Format {}",
                stored.format
            )));
        }
        index.last_cleanup = stored.last_cleanup;
        index.files = stored.files;
        Ok(index)
    }

    /// Writes `files.json` atomically, only if something changed since
    /// loading or the last save. Creates the data folder if needed.
    ///
    /// # Errors
    ///
    /// If the folder or the file cannot be written.
    pub fn save(&mut self) -> io::Result<()> {
        if !self.changed {
            return Ok(());
        }
        fs::create_dir_all(&self.data_dir)?;
        let stored = Stored {
            format: FORMAT,
            last_cleanup: self.last_cleanup,
            // serde_json stores only UTF-8 paths; an entry with another
            // path (possible on Linux) is left out instead of blocking
            // every save, the file counts as new after a restart.
            files: self
                .files
                .iter()
                .filter(|entry| entry.path.to_str().is_some())
                .cloned()
                .collect(),
        };
        let text = serde_json::to_string_pretty(&stored).map_err(io::Error::other)?;
        let mut temp = tempfile::Builder::new()
            .prefix(".files.")
            .suffix(".amiscara-tmp")
            .tempfile_in(&self.data_dir)?;
        temp.write_all(text.as_bytes())?;
        temp.write_all(b"\n")?;
        temp.as_file().sync_all()?;
        temp.persist(self.data_dir.join(FILES_FILE))
            .map_err(|e| e.error)?;
        self.changed = false;
        Ok(())
    }

    /// All entries, in the order of `files.json`.
    #[must_use]
    pub fn entries(&self) -> &[FileEntry] {
        &self.files
    }

    /// Finds the UUID of the file at `path` with `text` without giving out
    /// a new one (opening a file). Order: same path (the most recently
    /// seen entry if there are several); otherwise among the entries whose
    /// path no longer exists exactly one with the same file id; otherwise
    /// among those exactly one with the same hash. On a hit the entry gets
    /// path, file id, hash and `last_seen = now`.
    pub fn find(&mut self, path: &Path, text: &str, now: u64) -> Option<Uuid> {
        let path = normalize(path);
        let id = file_id(&path);
        let hash = text_hash(text);
        let index = self.match_entry(&path, id, &hash)?;
        let entry = &mut self.files[index];
        entry.path = path;
        if id.is_some() {
            entry.file_id = id;
        }
        entry.hash = hash;
        entry.last_seen = now;
        self.changed = true;
        Some(entry.id)
    }

    fn match_entry(&self, path: &Path, id: Option<FileId>, hash: &str) -> Option<usize> {
        if let Some(index) = self.newest_at(path) {
            return Some(index);
        }
        // Only entries with the same file id or hash are checked on disk,
        // so opening a file does not touch every known path.
        let orphan = |index: &usize| missing(&self.files[*index].path);
        if let Some(id) = id {
            let same_id: Vec<usize> = (0..self.files.len())
                .filter(|&index| self.files[index].file_id == Some(id))
                .filter(orphan)
                .collect();
            if let [index] = same_id[..] {
                return Some(index);
            }
        }
        let same_hash: Vec<usize> = (0..self.files.len())
            .filter(|&index| self.files[index].hash == hash)
            .filter(orphan)
            .collect();
        match same_hash[..] {
            [index] => Some(index),
            _ => None,
        }
    }

    /// Indices of the entries with exactly this path. Only if none matches
    /// byte for byte, entries whose path differs just in upper and lower
    /// case or in the Unicode normal form (NFC/NFD) are resolved again, so
    /// a rename of the case or of the normal form on a volume that ignores
    /// it still matches.
    fn at(&self, path: &Path) -> Vec<usize> {
        let exact: Vec<usize> = (0..self.files.len())
            .filter(|&index| self.files[index].path == path)
            .collect();
        if !exact.is_empty() {
            return exact;
        }
        let folded = fold(path);
        (0..self.files.len())
            .filter(|&index| {
                let stored = &self.files[index].path;
                fold(stored) == folded && normalize(stored) == path
            })
            .collect()
    }

    /// Index of the most recently seen entry at this path, see [`Self::at`].
    fn newest_at(&self, path: &Path) -> Option<usize> {
        self.at(path)
            .into_iter()
            .max_by_key(|&index| self.files[index].last_seen)
    }

    /// UUID of the file at `path` with `text`, as [`Self::find`], or a new
    /// one (first time data is stored for the file).
    pub fn assign(&mut self, path: &Path, text: &str, now: u64) -> Uuid {
        if let Some(id) = self.find(path, text, now) {
            return id;
        }
        let path = normalize(path);
        let id = Uuid::new_v4();
        self.files.push(FileEntry {
            id,
            file_id: file_id(&path),
            path,
            hash: text_hash(text),
            last_seen: now,
        });
        self.changed = true;
        id
    }

    /// Updates file id, hash and `last_seen` of the entry at `path` after
    /// an own save or a change seen by the watcher. Gives out no UUID and
    /// does not look at file id or hash; `None` if `path` has no entry.
    pub fn seen(&mut self, path: &Path, text: &str, now: u64) -> Option<Uuid> {
        let path = normalize(path);
        let index = self.newest_at(&path)?;
        let entry = &mut self.files[index];
        if let Some(id) = file_id(&path) {
            entry.file_id = Some(id);
        }
        entry.hash = text_hash(text);
        entry.last_seen = now;
        self.changed = true;
        Some(entry.id)
    }

    /// The file at `old` was moved or renamed to `new` by the app (also
    /// over MCP or seen by the watcher): path, file id and `last_seen`
    /// follow. A file that was overwritten at `new` loses its entry and its
    /// suggestions (see [`Moved`]). An unknown `old` is ignored (`None`)
    /// and removes nothing.
    pub fn moved(&mut self, old: &Path, new: &Path, now: u64) -> Option<Moved> {
        let old = normalize(old);
        let index = self.newest_at(&old)?;
        let new = normalize(new);
        let id = self.files[index].id;
        let mut replaced = Vec::new();
        let mut failed = Vec::new();
        let same_path = normalize(&old) == new;
        for other in self.at(&new) {
            if same_path {
                break;
            }
            let other_id = self.files[other].id;
            if other_id == id {
                continue;
            }
            match fs::remove_file(
                self.data_dir
                    .join(SUGGESTIONS_DIR)
                    .join(format!("{other_id}.json")),
            ) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => failed.push((other_id, error.to_string())),
            }
            replaced.push(other_id);
        }
        self.files.retain(|entry| !replaced.contains(&entry.id));
        let entry = self.files.iter_mut().find(|entry| entry.id == id)?;
        if let Some(file_id) = file_id(&new) {
            entry.file_id = Some(file_id);
        }
        entry.path = new;
        entry.last_seen = now;
        self.changed = true;
        Some(Moved {
            id,
            replaced,
            failed,
        })
    }

    /// Path of the suggestions of file `id` (`suggestions/<uuid>.json` in
    /// the data folder); creates the folder `suggestions/`.
    ///
    /// # Errors
    ///
    /// If the folder cannot be created.
    pub fn suggestions_path(&self, id: Uuid) -> io::Result<PathBuf> {
        let dir = self.data_dir.join(SUGGESTIONS_DIR);
        fs::create_dir_all(&dir)?;
        Ok(dir.join(format!("{id}.json")))
    }

    /// Cleanup at the start of the app, at most once in 24 hours. Files
    /// found at their path get `last_seen = now`. For files not found for
    /// 30 days the suggestions are removed; entry and snapshots stay. A
    /// file on a volume that is not mounted is skipped. Errors land in
    /// [`Cleanup::failed`], the entry is skipped; so does a file that
    /// cannot be read (no permission), it does not count as missing. Call [`Self::save`]
    /// afterwards.
    pub fn cleanup(&mut self, now: u64) -> Cleanup {
        if let Some(last) = self.last_cleanup
            && now.saturating_sub(last) < CLEANUP_EVERY_SECS
        {
            return Cleanup::default();
        }
        let mut result = Cleanup {
            ran: true,
            ..Cleanup::default()
        };
        let suggestions = self.data_dir.join(SUGGESTIONS_DIR);
        for entry in &mut self.files {
            match fs::symlink_metadata(&entry.path) {
                Ok(_) => {
                    entry.last_seen = now;
                    continue;
                }
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => {
                    result.failed.push((entry.id, error.to_string()));
                    continue;
                }
            }
            if !reachable(entry) || now.saturating_sub(entry.last_seen) < ORPHAN_SECS {
                continue;
            }
            match fs::remove_file(suggestions.join(format!("{}.json", entry.id))) {
                Ok(()) => result.removed.push(entry.id),
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => result.failed.push((entry.id, error.to_string())),
            }
        }
        self.last_cleanup = Some(now);
        self.changed = true;
        result
    }
}

/// Whether the place of a missing file can be checked: the nearest
/// existing folder above its path lies on the volume the file was on. If
/// it lies on another one, the volume of the file is not mounted. Without
/// a file id every place counts as reachable.
fn reachable(entry: &FileEntry) -> bool {
    let Some(id) = entry.file_id else {
        return true;
    };
    entry
        .path
        .ancestors()
        .skip(1)
        .find(|folder| !folder.as_os_str().is_empty() && exists(folder))
        .and_then(file_id)
        .is_some_and(|folder| folder.volume == id.volume)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::{TempDir, tempdir};

    const DAY: u64 = 86_400;
    const NOW: u64 = 1_800_000_000;

    struct Setup {
        _dir: TempDir,
        data: PathBuf,
        docs: PathBuf,
    }

    fn setup() -> Setup {
        let dir = tempdir().expect("tempdir");
        let data = dir.path().join("data");
        let docs = dir.path().join("docs");
        fs::create_dir_all(&docs).expect("docs");
        Setup {
            _dir: dir,
            data,
            docs,
        }
    }

    fn write(path: &Path, text: &str) {
        fs::write(path, text).expect("write");
    }

    fn index(setup: &Setup) -> FileIndex {
        FileIndex::load(&setup.data).expect("load")
    }

    /// Replaces the file the way atomic saving does: a new file with a new
    /// file id is renamed over the old one.
    fn replace_atomically(path: &Path, text: &str) {
        let temp = path.with_extension("tmp");
        write(&temp, text);
        fs::rename(&temp, path).expect("rename");
    }

    #[test]
    fn text_hash_matches_writer_suggest() {
        assert_eq!(
            text_hash(""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }

    // T1: a UUID is given out on the first save of data, not on opening.
    #[test]
    fn opening_alone_gives_no_uuid_and_writes_nothing() {
        let s = setup();
        let file = s.docs.join("a.md");
        write(&file, "Text");
        let mut files = index(&s);
        assert_eq!(files.find(&file, "Text", NOW), None);
        files.save().expect("save");
        assert!(!s.data.join(FILES_FILE).exists());
        assert!(files.entries().is_empty());
    }

    #[test]
    fn assign_gives_a_uuid_that_survives_reloading() {
        let s = setup();
        let file = s.docs.join("a.md");
        write(&file, "Text");
        let mut files = index(&s);
        let id = files.assign(&file, "Text", NOW);
        assert_eq!(files.assign(&file, "Text", NOW), id);
        files.save().expect("save");

        let mut again = index(&s);
        assert_eq!(again.find(&file, "Text", NOW + 1), Some(id));
        let entry = &again.entries()[0];
        assert_eq!(entry.path, fs::canonicalize(&file).expect("canonical"));
        assert_eq!(entry.file_id, file_id(&file));
        assert_eq!(entry.hash, text_hash("Text"));
        assert_eq!(entry.last_seen, NOW + 1);
    }

    #[test]
    fn same_path_wins_even_with_other_text() {
        let s = setup();
        let file = s.docs.join("a.md");
        write(&file, "alt");
        let mut files = index(&s);
        let id = files.assign(&file, "alt", NOW);
        replace_atomically(&file, "neu");
        assert_eq!(files.find(&file, "neu", NOW), Some(id));
    }

    // T2: renamed or moved on the same volume, found by the file id.
    #[test]
    fn rename_is_found_by_file_id() {
        let s = setup();
        let old = s.docs.join("a.md");
        write(&old, "Text");
        let mut files = index(&s);
        let id = files.assign(&old, "Text", NOW);
        files.save().expect("save");

        let sub = s.docs.join("sub");
        fs::create_dir_all(&sub).expect("sub");
        let new = sub.join("b.md");
        fs::rename(&old, &new).expect("rename");
        let mut files = index(&s);
        // Changed text: only the file id can find it.
        assert_eq!(files.find(&new, "anders", NOW + 1), Some(id));
        assert_eq!(
            files.entries()[0].path,
            fs::canonicalize(&new).expect("canonical")
        );
    }

    // T2: moved to another volume with the same text, found by the hash.
    #[test]
    fn move_to_other_volume_is_found_by_hash() {
        let s = setup();
        let old = s.docs.join("a.md");
        write(&old, "Text");
        let mut files = index(&s);
        let id = files.assign(&old, "Text", NOW);

        // A copy elsewhere first, then delete: a new file id like on
        // another volume, without reuse of the old inode.
        let new = s.docs.join("b.md");
        write(&new, "Text");
        fs::remove_file(&old).expect("remove");
        assert_ne!(file_id(&new), files.entries()[0].file_id);
        assert_eq!(files.find(&new, "Text", NOW + 1), Some(id));
    }

    #[test]
    fn move_to_other_volume_with_changed_text_is_new() {
        let s = setup();
        let old = s.docs.join("a.md");
        write(&old, "Text");
        let mut files = index(&s);
        files.assign(&old, "Text", NOW);

        let new = s.docs.join("b.md");
        write(&new, "Text, geändert");
        fs::remove_file(&old).expect("remove");
        assert_eq!(files.find(&new, "Text, geändert", NOW + 1), None);
    }

    // T2: a copy gets no data, the original keeps its UUID.
    #[test]
    fn copy_gets_no_uuid() {
        let s = setup();
        let original = s.docs.join("a.md");
        write(&original, "Text");
        let mut files = index(&s);
        let id = files.assign(&original, "Text", NOW);

        let copy = s.docs.join("kopie.md");
        fs::copy(&original, &copy).expect("copy");
        assert_eq!(files.find(&copy, "Text", NOW + 1), None);
        assert_eq!(files.find(&original, "Text", NOW + 1), Some(id));
        assert_eq!(files.entries().len(), 1);
    }

    // T2: after atomic saving `seen` updates the file id, so a later move
    // is still found by it.
    #[test]
    fn seen_after_atomic_save_keeps_the_file_id_current() {
        let s = setup();
        let old = s.docs.join("a.md");
        write(&old, "eins");
        let mut files = index(&s);
        let id = files.assign(&old, "eins", NOW);

        replace_atomically(&old, "zwei");
        assert_ne!(file_id(&old), files.entries()[0].file_id);
        assert_eq!(files.seen(&old, "zwei", NOW + 1), Some(id));
        assert_eq!(files.entries()[0].file_id, file_id(&old));

        let new = s.docs.join("b.md");
        fs::rename(&old, &new).expect("rename");
        assert_eq!(files.find(&new, "drei", NOW + 2), Some(id));
    }

    #[test]
    fn seen_gives_out_no_uuid() {
        let s = setup();
        let file = s.docs.join("a.md");
        write(&file, "Text");
        let mut files = index(&s);
        assert_eq!(files.seen(&file, "Text", NOW), None);
        assert!(files.entries().is_empty());
    }

    // T2: moved in the app, the path follows at once.
    #[test]
    fn moved_updates_path_and_ignores_unknown_files() {
        let s = setup();
        let old = s.docs.join("a.md");
        write(&old, "Text");
        let mut files = index(&s);
        let id = files.assign(&old, "Text", NOW);

        let new = s.docs.join("b.md");
        fs::rename(&old, &new).expect("rename");
        let moved = files.moved(&old, &new, NOW + 1).expect("known file");
        assert_eq!(moved.id, id);
        assert!(moved.replaced.is_empty() && moved.failed.is_empty());
        let entry = &files.entries()[0];
        assert_eq!(entry.path, fs::canonicalize(&new).expect("canonical"));
        assert_eq!(entry.file_id, file_id(&new));
        assert_eq!(entry.last_seen, NOW + 1);

        let unknown = s.docs.join("x.md");
        assert_eq!(files.moved(&unknown, &new, NOW + 2), None);
        assert_eq!(files.entries().len(), 1);
    }

    // Moving onto a known path (overwriting): only the moved entry stays,
    // the suggestions of the overwritten one go.
    #[test]
    fn moved_onto_a_known_path_replaces_its_entry() {
        let s = setup();
        let (a, b) = (s.docs.join("a.md"), s.docs.join("b.md"));
        write(&a, "Eins");
        write(&b, "Zwei");
        let mut files = index(&s);
        let id_a = files.assign(&a, "Eins", NOW);
        let id_b = files.assign(&b, "Zwei", NOW);
        let stale = files.suggestions_path(id_b).expect("path");
        write(&stale, "{}");

        fs::rename(&a, &b).expect("rename");
        let moved = files.moved(&a, &b, NOW + 1).expect("known file");
        assert_eq!(moved.id, id_a);
        assert_eq!(moved.replaced, vec![id_b]);
        assert!(moved.failed.is_empty());
        assert_eq!(files.entries().len(), 1);
        assert_eq!(files.entries()[0].id, id_a);
        assert!(!stale.exists());
        assert_eq!(files.find(&b, "Eins", NOW + 2), Some(id_a));
    }

    // A suggestions path that cannot be removed lands in `failed`, the
    // entry of the overwritten file goes anyway.
    #[test]
    fn moved_reports_suggestions_that_cannot_be_removed() {
        let s = setup();
        let (a, b) = (s.docs.join("a.md"), s.docs.join("b.md"));
        write(&a, "Eins");
        write(&b, "Zwei");
        let mut files = index(&s);
        files.assign(&a, "Eins", NOW);
        let id_b = files.assign(&b, "Zwei", NOW);
        // A non-empty folder in place of the file cannot be removed with
        // `remove_file`.
        let blocked = files.suggestions_path(id_b).expect("path");
        fs::create_dir_all(&blocked).expect("dir");
        write(&blocked.join("x"), "");

        fs::rename(&a, &b).expect("rename");
        let moved = files.moved(&a, &b, NOW + 1).expect("known file");
        assert_eq!(moved.replaced, vec![id_b]);
        assert_eq!(moved.failed.len(), 1);
        assert_eq!(moved.failed[0].0, id_b);
        assert_eq!(files.entries().len(), 1);
    }

    // T3: an ambiguous hash match counts as a new file.
    #[test]
    fn ambiguous_hash_match_is_new() {
        let s = setup();
        let a = s.docs.join("a.md");
        let b = s.docs.join("b.md");
        write(&a, "");
        write(&b, "");
        let mut files = index(&s);
        files.assign(&a, "", NOW);
        files.assign(&b, "", NOW);
        assert_eq!(files.entries().len(), 2);
        fs::remove_file(&a).expect("remove");
        fs::remove_file(&b).expect("remove");

        let c = s.docs.join("c.md");
        write(&c, "");
        assert_eq!(files.find(&c, "", NOW + 1), None);
    }

    // T4: suggestions of files not found for 30 days are removed, at most
    // once a day; existing files and unmounted volumes stay untouched.
    #[test]
    fn cleanup_removes_suggestions_after_thirty_days() {
        let s = setup();
        let gone = s.docs.join("weg.md");
        let kept = s.docs.join("da.md");
        write(&gone, "weg");
        write(&kept, "da");
        let mut files = index(&s);
        let gone_id = files.assign(&gone, "weg", NOW);
        let kept_id = files.assign(&kept, "da", NOW);
        let gone_suggestions = files.suggestions_path(gone_id).expect("path");
        let kept_suggestions = files.suggestions_path(kept_id).expect("path");
        write(&gone_suggestions, "{}");
        write(&kept_suggestions, "{}");
        fs::remove_file(&gone).expect("remove");

        // 29 days: too early.
        let result = files.cleanup(NOW + 29 * DAY);
        assert!(result.ran);
        assert!(result.removed.is_empty());
        assert!(gone_suggestions.exists());

        // The next run within 24 hours does nothing.
        let result = files.cleanup(NOW + 29 * DAY + DAY / 2);
        assert!(!result.ran);
        assert!(gone_suggestions.exists());

        // 30 days after the last sighting and a day after the last run.
        let result = files.cleanup(NOW + 30 * DAY);
        assert!(result.ran);
        assert_eq!(result.removed, [gone_id]);
        assert!(result.failed.is_empty());
        assert!(!gone_suggestions.exists());
        assert!(kept_suggestions.exists());
        // Entries stay (snapshots: #64), existing files are seen again.
        assert_eq!(files.entries().len(), 2);
        let kept_entry = files
            .entries()
            .iter()
            .find(|entry| entry.id == kept_id)
            .expect("kept");
        assert_eq!(kept_entry.last_seen, NOW + 30 * DAY);

        files.save().expect("save");
        let mut again = index(&s);
        assert!(!again.cleanup(NOW + 30 * DAY + DAY / 2).ran);
    }

    #[test]
    fn existing_files_keep_their_suggestions_regardless_of_age() {
        let s = setup();
        let file = s.docs.join("a.md");
        write(&file, "Text");
        let mut files = index(&s);
        let id = files.assign(&file, "Text", NOW);
        let suggestions = files.suggestions_path(id).expect("path");
        write(&suggestions, "{}");
        let result = files.cleanup(NOW + 365 * DAY);
        assert!(result.ran);
        assert!(result.removed.is_empty());
        assert!(suggestions.exists());
    }

    #[test]
    fn cleanup_skips_files_on_unmounted_volumes() {
        let s = setup();
        let docs = fs::canonicalize(&s.docs).expect("canonical");
        let volume = file_id(&docs).expect("file id").volume;
        let unmounted = Uuid::new_v4();
        let reachable = Uuid::new_v4();
        let entry = |id: Uuid, name: &str, volume: u64| FileEntry {
            id,
            path: docs.join("fehlt").join(name),
            file_id: Some(FileId { volume, file: 7 }),
            hash: text_hash(""),
            last_seen: 0,
        };
        let stored = Stored {
            format: FORMAT,
            last_cleanup: None,
            files: vec![
                entry(unmounted, "a.md", volume.wrapping_add(1)),
                entry(reachable, "b.md", volume),
            ],
        };
        fs::create_dir_all(&s.data).expect("data");
        write(
            &s.data.join(FILES_FILE),
            &serde_json::to_string(&stored).expect("json"),
        );
        let mut files = index(&s);
        let unmounted_suggestions = files.suggestions_path(unmounted).expect("path");
        let reachable_suggestions = files.suggestions_path(reachable).expect("path");
        write(&unmounted_suggestions, "{}");
        write(&reachable_suggestions, "{}");

        let result = files.cleanup(NOW);
        assert_eq!(result.removed, [reachable]);
        assert!(unmounted_suggestions.exists());
        assert!(!reachable_suggestions.exists());
    }

    // T2: renamed only in upper and lower case on a case-insensitive
    // volume (default on the Mac), in the app and from outside.
    #[test]
    fn rename_in_case_only_keeps_the_uuid() {
        let s = setup();
        let old = s.docs.join("a.md");
        write(&old, "Text");
        let new = s.docs.join("A.md");
        if !new.exists() {
            return; // case-sensitive volume, nothing to check
        }
        let mut files = index(&s);
        let id = files.assign(&old, "Text", NOW);
        let temp = s.docs.join("zwischen.md");
        fs::rename(&old, &temp).expect("rename");
        fs::rename(&temp, &new).expect("rename");

        assert_eq!(files.find(&new, "Text", NOW + 1), Some(id));
        assert_eq!(files.assign(&new, "Text", NOW + 1), id);
        assert_eq!(files.entries().len(), 1);

        let lower = s.docs.join("b.md");
        let upper = s.docs.join("B.md");
        fs::rename(&new, &lower).expect("rename");
        assert_eq!(files.moved(&new, &lower, NOW + 2).map(|m| m.id), Some(id));
        fs::rename(&lower, &temp).expect("rename");
        fs::rename(&temp, &upper).expect("rename");
        assert_eq!(files.moved(&lower, &upper, NOW + 3).map(|m| m.id), Some(id));
        assert_eq!(
            files.entries()[0].path,
            fs::canonicalize(&upper).expect("canonical")
        );
    }

    #[test]
    fn fold_ignores_case_and_normal_form() {
        let composed = fold(Path::new("/d/\u{c4}rger.md"));
        assert_eq!(composed, fold(Path::new("/d/A\u{308}rger.md")));
        assert_eq!(composed, fold(Path::new("/d/\u{e4}rger.md")));
        assert_ne!(fold(Path::new("/d/a.md")), fold(Path::new("/d/b.md")));
    }

    // Renamed only in the Unicode normal form (NFC to NFD) on a volume
    // that treats both as one name (APFS).
    #[test]
    fn rename_in_normal_form_only_keeps_the_uuid() {
        let s = setup();
        let old = s.docs.join("\u{c4}.md");
        write(&old, "Text");
        let new = s.docs.join("A\u{308}.md");
        if !new.exists() {
            return; // volume tells the forms apart, nothing to check
        }
        let mut files = index(&s);
        let id = files.assign(&old, "Text", NOW);
        let temp = s.docs.join("zwischen.md");
        fs::rename(&old, &temp).expect("rename");
        fs::rename(&temp, &new).expect("rename");

        assert_ne!(
            files.entries()[0].path,
            fs::canonicalize(&new).expect("canonical")
        );
        assert_eq!(files.find(&new, "Text", NOW + 1), Some(id));
        assert_eq!(files.assign(&new, "Text", NOW + 1), id);
        assert_eq!(files.entries().len(), 1);
        assert_eq!(
            files.entries()[0].path,
            fs::canonicalize(&new).expect("canonical")
        );
        assert_eq!(files.seen(&new, "Neu", NOW + 2), Some(id));
    }

    // A file that cannot be read is not missing: no hash match for a
    // copy, and the cleanup reports it instead of removing suggestions.
    #[cfg(unix)]
    #[test]
    fn unreadable_files_are_not_missing() {
        use std::os::unix::fs::PermissionsExt;
        let s = setup();
        let locked = s.docs.join("gesperrt");
        fs::create_dir_all(&locked).expect("dir");
        let file = locked.join("a.md");
        write(&file, "Text");
        let mut files = index(&s);
        let id = files.assign(&file, "Text", NOW);
        let suggestions = files.suggestions_path(id).expect("path");
        write(&suggestions, "{}");

        fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).expect("chmod");
        let blocked = fs::symlink_metadata(&file).is_err();
        let copy = s.docs.join("kopie.md");
        write(&copy, "Text");
        let found = files.find(&copy, "Text", NOW + 1);
        let result = files.cleanup(NOW + 60 * DAY);
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).expect("chmod");
        if !blocked {
            return; // running as root, permissions do not apply
        }

        assert_eq!(found, None);
        assert!(result.removed.is_empty());
        assert_eq!(result.failed.len(), 1);
        assert_eq!(result.failed[0].0, id);
        assert!(suggestions.exists());
    }

    #[test]
    fn broken_files_json_is_corrupt_and_stays() {
        let s = setup();
        fs::create_dir_all(&s.data).expect("data");
        let path = s.data.join(FILES_FILE);
        write(&path, "kaputt");
        assert!(matches!(
            FileIndex::load(&s.data),
            Err(FileIndexError::Corrupt(_))
        ));
        write(&path, r#"{"format": 2, "last_cleanup": null, "files": []}"#);
        assert!(matches!(
            FileIndex::load(&s.data),
            Err(FileIndexError::Corrupt(_))
        ));
        assert!(path.exists());
    }
}
