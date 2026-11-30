//! Documents open in the editor, each with its suggestion layer
//! (`docs/konzept.md`, sections MCP-Server and Vorschlagsschicht).
//!
//! The shell reports opening, every new text, own saves, changes on disk,
//! moving and closing; agents read the text the human sees (also unsaved)
//! and put suggestions over it.
//!
//! With a data folder ([`OpenDocuments::with_data`]) the open suggestions
//! are kept in `suggestions/<uuid>.json` there, the UUID of the file from
//! `files.json` (`writer_core::FileIndex`, `docs/konzept.md`, section
//! Ablage). Opening loads them, every finished change of the suggestions
//! saves them (the first one gives out the UUID), closing leaves them on
//! disk. The Markdown file itself is never touched.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use uuid::Uuid;
use writer_core::{Cleanup, FileIndex, FileIndexError};
use writer_suggest::{
    BlockId, BlockState, BlockView, Origin, SuggestError, SuggestionId, Suggestions,
};

use crate::rights::normalize;

/// Called after the suggestions of a document changed (an agent added one,
/// an answer came in, a block was accepted or rejected), with the path of
/// the document (as the key of [`OpenDocuments`]). Runs on the thread that
/// made the change, outside the lock.
pub type Observer = Arc<dyn Fn(&Path) + Send + Sync>;

/// Called when the suggestions of a document (or `files.json`) could not be
/// loaded or saved, with the path of the document and the German message.
/// The suggestions stay in memory. Runs outside the lock.
pub type ErrorObserver = Arc<dyn Fn(&Path, &str) + Send + Sync>;

/// Suggestions over one document as the status bar shows them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Summary {
    /// Number of suggestions with at least one block.
    pub count: usize,
    /// Names of the agents behind them, sorted, each once.
    pub agents: Vec<String>,
}

/// Why [`OpenDocuments::suggest`] failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SuggestFailure {
    /// The document is not open in the editor.
    NotOpen,
    /// The text to replace is empty.
    EmptyOld,
    /// The new text is the same as the old one.
    Unchanged,
    /// The text to replace is found this many times instead of once: 0, or
    /// 2 for two or more.
    NotUnique(usize),
    /// The suggestion layer refused it, e.g. an overlap with another one.
    Layer(SuggestError),
}

impl fmt::Display for SuggestFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotOpen => f.write_str(
                "Das Dokument ist nicht im Editor offen. Vorschläge gibt es nur für offene Dokumente.",
            ),
            Self::EmptyOld => f.write_str("Der zu ersetzende Text ist leer."),
            Self::Unchanged => f.write_str("Der neue Text ist derselbe wie der alte."),
            Self::NotUnique(0) => f.write_str("Der zu ersetzende Text kommt im Dokument nicht vor."),
            Self::NotUnique(_) => f.write_str(
                "Der zu ersetzende Text kommt mehrmals vor, er muss genau einmal vorkommen. Mehr Text drumherum macht ihn eindeutig.",
            ),
            Self::Layer(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for SuggestFailure {}

#[derive(Default)]
struct Inner {
    docs: HashMap<PathBuf, Suggestions>,
    /// Key of each document under the path the shell gave. Fixed when it
    /// is opened or moved: on disk the path may later resolve differently
    /// (a rename only in case, a symbolic link gone).
    aliases: HashMap<PathBuf, PathBuf>,
    /// The text of a document before its last accept and the blocks it
    /// accepted, for [`OpenDocuments::revert_accept`].
    before_accept: HashMap<PathBuf, Accepted>,
    /// Serial of each open document, new at every open: a [`Stream`] finds
    /// its document after a move and not after it was read again.
    serials: HashMap<PathBuf, u64>,
    next_serial: u64,
    observer: Option<Observer>,
    error_observer: Option<ErrorObserver>,
    /// Assignment of files to UUIDs; `None` keeps everything in memory.
    index: Option<FileIndex>,
    /// UUID of each open document that has one.
    ids: HashMap<PathBuf, Uuid>,
    /// Open documents whose stored suggestions could not be read: they are
    /// not saved over, so nothing on disk is lost.
    locked: HashSet<PathBuf>,
}

/// Errors to report after the lock is released: path and message.
type Failures = Vec<(PathBuf, String)>;

/// Now in Unix seconds.
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// What [`OpenDocuments::accept`] changed.
struct Accepted {
    text: String,
    blocks: Vec<BlockView>,
}

/// A suggestion of the shell whose answer is still coming in, from
/// [`OpenDocuments::begin`]. It follows its document when it moves and is
/// gone when the document is closed or read again, even under the same path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stream {
    serial: u64,
    id: SuggestionId,
}

impl Inner {
    /// The key for `path`: remembered for a path of the shell, else
    /// normalized. Only for calls of the shell: lookups for agents use
    /// [`key`] alone, so the document they get is the one the rights were
    /// checked for (a remembered path may now resolve elsewhere).
    fn key(&self, path: &Path) -> PathBuf {
        self.aliases.get(path).cloned().unwrap_or_else(|| key(path))
    }

    fn forget(&mut self, key: &Path) {
        self.aliases.retain(|_, k| k != key);
        self.before_accept.remove(key);
        self.serials.remove(key);
        self.ids.remove(key);
        self.locked.remove(key);
    }

    /// Saves the suggestions of the open document `key`. Without a data
    /// folder, for a locked document or without UUID and without a finished
    /// block nothing happens; the first finished block gives out the UUID.
    /// Takes that the UUID of a missing file (same file id or hash) that
    /// still has stored suggestions, they are not written over: the
    /// document is locked and an error comes back. A list without
    /// suggestions removes the file, the entry stays.
    fn persist(&mut self, key: &Path) -> Result<(), String> {
        let Some(index) = self.index.as_mut() else {
            return Ok(());
        };
        if self.locked.contains(key) {
            return Ok(());
        }
        let Some(doc) = self.docs.get(key) else {
            return Ok(());
        };
        let id = match self.ids.get(key) {
            Some(id) => *id,
            None => {
                let finished = doc
                    .blocks()
                    .iter()
                    .any(|b| b.state != BlockState::Streaming);
                if !finished {
                    return Ok(());
                }
                let known = index.entries().len();
                let id = index.assign(key, doc.text(), now());
                index.save().map_err(|e| index_error(&e))?;
                self.ids.insert(key.to_path_buf(), id);
                let taken_over = index.entries().len() == known;
                let path = index
                    .suggestions_path(id)
                    .map_err(|e| SuggestError::Io(e.to_string()).to_string())?;
                // Only a file that is missing for sure may be written; one that
                // cannot be checked counts as there.
                let missing = std::fs::symlink_metadata(&path)
                    .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound);
                if taken_over && !missing {
                    self.locked.insert(key.to_path_buf());
                    return Err(
                        "Für die Datei liegen schon gesicherte Vorschläge vor. Sie bleiben unverändert, die neuen werden bis zum nächsten Öffnen nicht gesichert."
                            .to_owned(),
                    );
                }
                id
            }
        };
        let path = index
            .suggestions_path(id)
            .map_err(|e| SuggestError::Io(e.to_string()).to_string())?;
        doc.save(&path).map_err(|e| e.to_string())
    }

    /// [`Self::persist`] with the error collected for the error observer.
    fn persist_into(&mut self, key: &Path, failures: &mut Failures) {
        if let Err(message) = self.persist(key) {
            failures.push((key.to_path_buf(), message));
        }
    }

    /// Saves `files.json` with the error collected for `key`.
    fn save_index(&mut self, key: &Path, failures: &mut Failures) {
        if let Some(index) = self.index.as_mut()
            && let Err(e) = index.save()
        {
            failures.push((key.to_path_buf(), index_error(&e)));
        }
    }

    /// The key of the document with `serial`, if it is still open.
    fn key_of(&self, serial: u64) -> Option<PathBuf> {
        self.serials
            .iter()
            .find(|(_, s)| **s == serial)
            .map(|(k, _)| k.clone())
    }
}

/// The documents open in the editor. Cheap to clone; all clones share the
/// same state. Paths are keys after [`normalize`], so a symbolic link and
/// its target are the same document.
#[derive(Clone, Default)]
pub struct OpenDocuments {
    inner: Arc<Mutex<Inner>>,
}

impl fmt::Debug for OpenDocuments {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OpenDocuments")
            .field("docs", &self.list())
            .finish_non_exhaustive()
    }
}

/// `path` as key: normalized if possible, else as given.
fn key(path: &Path) -> PathBuf {
    normalize(path).unwrap_or_else(|| path.to_path_buf())
}

fn index_error(error: &std::io::Error) -> String {
    format!("files.json ließ sich nicht sichern: {error}")
}

impl OpenDocuments {
    /// Documents whose suggestions live only in memory.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Documents whose suggestions are kept in `data_dir`. If `files.json`
    /// cannot be read, they live only in memory (as with [`Self::new`]) and
    /// the error comes back; the file is left as it is.
    #[must_use]
    pub fn with_data(data_dir: &Path) -> (Self, Option<FileIndexError>) {
        let docs = Self::new();
        match FileIndex::load(data_dir) {
            Ok(index) => {
                docs.lock().index = Some(index);
                (docs, None)
            }
            Err(error) => (docs, Some(error)),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Calls `observer` after every change of the suggestions.
    pub fn set_observer(&self, observer: Observer) {
        self.lock().observer = Some(observer);
    }

    /// Calls `observer` when suggestions could not be loaded or saved.
    pub fn set_error_observer(&self, observer: ErrorObserver) {
        self.lock().error_observer = Some(observer);
    }

    /// Hands `failures` to the error observer; call it outside the lock.
    fn report(&self, failures: Failures) {
        if failures.is_empty() {
            return;
        }
        let observer = self.lock().error_observer.clone();
        if let Some(observer) = observer {
            for (path, message) in failures {
                observer(&path, &message);
            }
        }
    }

    /// `path` was opened (or read again from disk) with `text`. The
    /// suggestions in memory are saved first, then the stored ones are
    /// loaded over `text`: kept where the text is the same, searched again
    /// where it changed, stale where they no longer fit. Stored suggestions
    /// that cannot be read stay on disk untouched; the document starts
    /// without suggestions and they are not saved over.
    pub fn opened(&self, path: &Path, text: impl Into<String>) {
        let text = text.into();
        let mut failures = Failures::new();
        {
            let mut inner = self.lock();
            let key = key(path);
            if let Some(old) = inner.aliases.get(path).cloned()
                && old != key
            {
                inner.persist_into(&old, &mut failures);
            }
            inner.persist_into(&key, &mut failures);
            inner.forget(&key);
            if let Some(old) = inner.aliases.remove(path) {
                inner.docs.remove(&old);
                inner.forget(&old);
            }
            inner.aliases.insert(path.to_path_buf(), key.clone());
            inner.next_serial += 1;
            let serial = inner.next_serial;
            inner.serials.insert(key.clone(), serial);
            let mut doc = None;
            if let Some(index) = inner.index.as_mut()
                && let Some(id) = index.find(&key, &text, now())
            {
                let loaded = index
                    .suggestions_path(id)
                    .map_err(|e| SuggestError::Io(e.to_string()))
                    .and_then(|file| Suggestions::load(&file, text.clone()));
                match loaded {
                    Ok(stored) => doc = Some(stored),
                    Err(error) => {
                        failures.push((key.clone(), error.to_string()));
                        inner.locked.insert(key.clone());
                    }
                }
                inner.ids.insert(key.clone(), id);
            }
            inner.save_index(&key, &mut failures);
            inner
                .docs
                .insert(key, doc.unwrap_or_else(|| Suggestions::new(text)));
        }
        self.report(failures);
    }

    /// The editor has a new text for `path`; suggestions move along. An
    /// unknown path is ignored.
    pub fn text_changed(&self, path: &Path, text: impl Into<String>) {
        let mut inner = self.lock();
        let key = inner.key(path);
        if let Some(doc) = inner.docs.get_mut(&key) {
            doc.update_text(text);
        }
    }

    /// `path` was closed; its suggestions are saved and leave memory.
    pub fn closed(&self, path: &Path) {
        let mut failures = Failures::new();
        {
            let mut inner = self.lock();
            let key = inner.key(path);
            inner.persist_into(&key, &mut failures);
            inner.docs.remove(&key);
            inner.forget(&key);
        }
        self.report(failures);
    }

    /// The file or folder at `old` was renamed or moved to `new` by the
    /// app; `is_folder` says which. The stored suggestions follow, also for
    /// files that are not open: for a file its own entry only, for a folder
    /// those of every file below it (an entry on the folder's own path stays,
    /// it belongs to a file that is gone). An open document goes along with
    /// its suggestions in memory.
    pub fn moved(&self, old: &Path, new: &Path, is_folder: bool) {
        let mut failures = Failures::new();
        {
            let mut inner = self.lock();
            let old_key = inner.key(old);
            let new_key = key(new);
            if let Some(index) = inner.index.as_mut() {
                let now = now();
                let mut overwritten = |target: &Path, moved: writer_core::Moved| {
                    for (_, message) in moved.failed {
                        failures.push((
                            target.to_path_buf(),
                            format!(
                                "Vorschläge der überschriebenen Datei nicht gelöscht: {message}"
                            ),
                        ));
                    }
                };
                if is_folder {
                    // Every known file below the folder follows.
                    let below: Vec<PathBuf> = index
                        .entries()
                        .iter()
                        .filter_map(|e| e.path.strip_prefix(&old_key).ok())
                        .filter(|rest| !rest.as_os_str().is_empty())
                        .map(Path::to_path_buf)
                        .collect();
                    for rest in below {
                        let target = new_key.join(&rest);
                        if let Some(moved) = index.moved(&old_key.join(&rest), &target, now) {
                            overwritten(&target, moved);
                        }
                    }
                } else if let Some(moved) = index.moved(&old_key, &new_key, now) {
                    overwritten(&new_key, moved);
                }
            }
            inner.save_index(&new_key, &mut failures);
            let serial = inner.serials.get(&old_key).copied();
            let kept = inner.before_accept.remove(&old_key);
            let id = inner.ids.get(&old_key).copied();
            let locked = inner.locked.contains(&old_key);
            inner.forget(&old_key);
            if new_key != old_key && inner.docs.remove(&new_key).is_some() {
                // An open file was overwritten: its suggestions are gone and
                // must not be saved again when it is closed.
                inner.forget(&new_key);
            }
            if let Some(doc) = inner.docs.remove(&old_key) {
                inner.aliases.insert(new.to_path_buf(), new_key.clone());
                if let Some(serial) = serial {
                    inner.serials.insert(new_key.clone(), serial);
                }
                if let Some(kept) = kept {
                    inner.before_accept.insert(new_key.clone(), kept);
                }
                if let Some(id) = id {
                    inner.ids.insert(new_key.clone(), id);
                }
                if locked {
                    inner.locked.insert(new_key.clone());
                }
                inner.docs.insert(new_key, doc);
            }
        }
        self.report(failures);
    }

    /// The app saved `path` with `text` itself: the suggestions take the
    /// text, file id and hash in `files.json` follow, and the suggestions
    /// are saved against the new text.
    pub fn saved(&self, path: &Path, text: impl Into<String>) {
        let text = text.into();
        let mut failures = Failures::new();
        {
            let mut inner = self.lock();
            let key = inner.key(path);
            if let Some(index) = inner.index.as_mut() {
                index.seen(&key, &text, now());
            }
            inner.save_index(&key, &mut failures);
            if let Some(doc) = inner.docs.get_mut(&key) {
                doc.update_text(text);
                inner.persist_into(&key, &mut failures);
            }
        }
        self.report(failures);
    }

    /// The watcher saw `path` change on disk: file id and hash in
    /// `files.json` follow the text there. A file that cannot be read is
    /// passed over.
    pub fn changed_on_disk(&self, path: &Path) {
        let key = {
            let inner = self.lock();
            if inner.index.is_none() {
                return;
            }
            inner.key(path)
        };
        // Read outside the lock: a large file must not hold up the agents.
        let Ok(document) = writer_core::Document::open(&key) else {
            return;
        };
        let text = document.text();
        let mut failures = Failures::new();
        {
            let mut inner = self.lock();
            if let Some(index) = inner.index.as_mut()
                && index.seen(&key, &text, now()).is_some()
            {
                inner.save_index(&key, &mut failures);
            }
        }
        self.report(failures);
    }

    /// Cleanup at the start of the app (`FileIndex::cleanup`): removes the
    /// suggestions of files not found for 30 days, at most once in 24
    /// hours. Without a data folder nothing runs.
    #[must_use]
    pub fn cleanup(&self) -> Cleanup {
        let mut failures = Failures::new();
        let result = {
            let mut inner = self.lock();
            let Some(index) = inner.index.as_mut() else {
                return Cleanup::default();
            };
            let result = index.cleanup(now());
            if let Err(e) = index.save() {
                failures.push((
                    PathBuf::from(writer_core::files::FILES_FILE),
                    index_error(&e),
                ));
            }
            result
        };
        self.report(failures);
        result
    }

    /// Paths of the open documents, sorted.
    #[must_use]
    pub fn list(&self) -> Vec<PathBuf> {
        let mut paths: Vec<PathBuf> = self.lock().docs.keys().cloned().collect();
        paths.sort();
        paths
    }

    /// Whether `path` is open. Like [`Self::text`] and [`Self::suggest`]
    /// (calls of agents), `path` is resolved on disk now, as the rights do.
    #[must_use]
    pub fn is_open(&self, path: &Path) -> bool {
        let inner = self.lock();
        inner.docs.contains_key(&key(path))
    }

    /// The text of `path` as the editor last reported it, `None` if it is
    /// not open.
    #[must_use]
    pub fn text(&self, path: &Path) -> Option<String> {
        let inner = self.lock();
        inner.docs.get(&key(path)).map(|doc| doc.text().to_owned())
    }

    /// The suggestions over `path`; empty if it is not open.
    #[must_use]
    pub fn summary(&self, path: &Path) -> Summary {
        let inner = self.lock();
        let Some(doc) = inner.docs.get(&inner.key(path)) else {
            return Summary::default();
        };
        let blocks = doc.blocks();
        let count = blocks
            .iter()
            .map(|b| b.suggestion)
            .collect::<BTreeSet<_>>()
            .len();
        let agents = blocks
            .into_iter()
            .filter_map(|b| match b.origin {
                Origin::Agent { name } => Some(name),
                _ => None,
            })
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        Summary { count, agents }
    }

    /// Suggests replacing `old` by `new` in `path` on behalf of `agent`.
    /// `old` must occur exactly once in the current text. The observer is
    /// called afterwards.
    ///
    /// # Errors
    ///
    /// See [`SuggestFailure`].
    pub fn suggest(
        &self,
        path: &Path,
        old: &str,
        new: &str,
        agent: &str,
    ) -> Result<SuggestionId, SuggestFailure> {
        if old.is_empty() {
            return Err(SuggestFailure::EmptyOld);
        }
        if old == new {
            return Err(SuggestFailure::Unchanged);
        }
        let (key, id, observer, failures) = {
            let mut inner = self.lock();
            let key = key(path);
            let doc = inner.docs.get_mut(&key).ok_or(SuggestFailure::NotOpen)?;
            let text = doc.text();
            let found = occurrences(text, old);
            let [start] = found.as_slice() else {
                return Err(SuggestFailure::NotUnique(found.len()));
            };
            let from = utf16_len(&text[..*start]);
            let range = from..from + utf16_len(old);
            let id = doc
                .add(
                    range,
                    new,
                    Origin::Agent {
                        name: agent.to_owned(),
                    },
                )
                .map_err(SuggestFailure::Layer)?;
            let mut failures = Failures::new();
            inner.persist_into(&key, &mut failures);
            (key, id, inner.observer.clone(), failures)
        };
        // Outside the lock: the shell may read the summary right away.
        if let Some(observer) = observer {
            observer(&key);
        }
        self.report(failures);
        Ok(id)
    }

    /// Runs `change` on the suggestions of the open document `path` (a path
    /// of the shell) and calls the observer afterwards, outside the lock, if
    /// `change` succeeded. With `persist` the suggestions are saved after a
    /// successful change.
    fn change<T>(
        &self,
        path: &Path,
        persist: bool,
        change: impl FnOnce(
            &mut Suggestions,
            &mut HashMap<PathBuf, Accepted>,
            &Path,
        ) -> Result<T, SuggestError>,
    ) -> Result<T, SuggestFailure> {
        self.change_at(|inner| Some(inner.key(path)), persist, change)
    }

    /// Like [`Self::change`] for the document of `stream`.
    fn change_stream<T>(
        &self,
        stream: &Stream,
        persist: bool,
        change: impl FnOnce(&mut Suggestions) -> Result<T, SuggestError>,
    ) -> Result<T, SuggestFailure> {
        self.change_at(
            |inner| inner.key_of(stream.serial),
            persist,
            |doc, _, _| change(doc),
        )
    }

    fn change_at<T>(
        &self,
        find: impl FnOnce(&Inner) -> Option<PathBuf>,
        persist: bool,
        change: impl FnOnce(
            &mut Suggestions,
            &mut HashMap<PathBuf, Accepted>,
            &Path,
        ) -> Result<T, SuggestError>,
    ) -> Result<T, SuggestFailure> {
        let (key, value, observer, failures) = {
            let mut guard = self.lock();
            let inner = &mut *guard;
            let key = find(inner).ok_or(SuggestFailure::NotOpen)?;
            let doc = inner.docs.get_mut(&key).ok_or(SuggestFailure::NotOpen)?;
            let value =
                change(doc, &mut inner.before_accept, &key).map_err(SuggestFailure::Layer)?;
            let mut failures = Failures::new();
            if persist {
                inner.persist_into(&key, &mut failures);
            }
            (key, value, inner.observer.clone(), failures)
        };
        if let Some(observer) = observer {
            observer(&key);
        }
        self.report(failures);
        Ok(value)
    }

    /// Starts a suggestion of the shell over `range` (UTF-16) of `path`
    /// whose new text comes in by [`Self::append`].
    ///
    /// # Errors
    ///
    /// [`SuggestFailure::NotOpen`], or [`SuggestFailure::Layer`] with
    /// [`SuggestError::InvalidRange`] or [`SuggestError::Overlap`].
    pub fn begin(
        &self,
        path: &Path,
        range: std::ops::Range<usize>,
        origin: Origin,
    ) -> Result<Stream, SuggestFailure> {
        let serial = {
            let inner = self.lock();
            let key = inner.key(path);
            *inner.serials.get(&key).ok_or(SuggestFailure::NotOpen)?
        };
        let id = self.change(path, false, |doc, _, _| doc.begin(range, origin))?;
        Ok(Stream { serial, id })
    }

    /// The old text under `stream`, `None` once it is gone.
    #[must_use]
    pub fn streamed_old(&self, stream: &Stream) -> Option<String> {
        let inner = self.lock();
        let key = inner.key_of(stream.serial)?;
        inner
            .docs
            .get(&key)?
            .blocks()
            .into_iter()
            .find(|b| b.suggestion == stream.id)
            .map(|b| b.old)
    }

    /// Adds `chunk` to the answer of `stream`.
    ///
    /// # Errors
    ///
    /// [`SuggestFailure::NotOpen`] once its document is closed or read again,
    /// [`SuggestFailure::Layer`] with [`SuggestError::UnknownId`] once the
    /// suggestion was rejected.
    pub fn append(&self, stream: &Stream, chunk: &str) -> Result<(), SuggestFailure> {
        self.change_stream(stream, false, |doc| doc.append(stream.id, chunk))
    }

    /// Replaces the answer of `stream` so far by `text`.
    ///
    /// # Errors
    ///
    /// As [`Self::append`].
    pub fn replace_streamed(&self, stream: &Stream, text: &str) -> Result<(), SuggestFailure> {
        self.change_stream(stream, false, |doc| doc.replace_streamed(stream.id, text))
    }

    /// Ends `stream`; the suggestion splits into its blocks.
    ///
    /// # Errors
    ///
    /// As [`Self::append`].
    pub fn finish(&self, stream: &Stream) -> Result<(), SuggestFailure> {
        self.change_stream(stream, true, |doc| doc.finish(stream.id))
    }

    /// Removes the suggestion of `stream`, also while it streams.
    ///
    /// # Errors
    ///
    /// As [`Self::append`].
    pub fn reject_stream(&self, stream: &Stream) -> Result<(), SuggestFailure> {
        self.change_stream(stream, true, |doc| doc.reject_suggestion(stream.id))
    }

    /// The blocks over `path` in the order of the text; none if it is not
    /// open.
    #[must_use]
    pub fn blocks(&self, path: &Path) -> Vec<BlockView> {
        let inner = self.lock();
        inner
            .docs
            .get(&inner.key(path))
            .map(Suggestions::blocks)
            .unwrap_or_default()
    }

    /// Takes `text` from the editor, then accepts `block` (without one:
    /// every open block) and returns the new text for the editor. The state
    /// before is kept for [`Self::revert_accept`].
    ///
    /// # Errors
    ///
    /// [`SuggestFailure::NotOpen`], or [`SuggestFailure::Layer`] if the
    /// block is unknown, stale or still streaming.
    pub fn accept(
        &self,
        path: &Path,
        text: impl Into<String>,
        block: Option<BlockId>,
    ) -> Result<String, SuggestFailure> {
        let text = text.into();
        self.change(path, true, move |doc, before, key| {
            doc.update_text(text);
            let blocks = doc
                .blocks()
                .into_iter()
                .filter(|b| b.state == BlockState::Open && block.is_none_or(|id| id == b.id))
                .collect();
            let kept = doc.text().to_owned();
            let applied = match block {
                Some(id) => doc.accept_block(id)?,
                None => doc.accept_all(),
            };
            before.insert(key.to_path_buf(), Accepted { text: kept, blocks });
            Ok(applied.text)
        })
    }

    /// Takes back the last [`Self::accept`] of `path`, when the editor did
    /// not take the new text: the text before it comes back and the accepted
    /// blocks with it, as new suggestions of the same origin. Everything that
    /// happened since (answers coming in or ending, suggestions of agents)
    /// stays. Nothing happens without an accept.
    pub fn revert_accept(&self, path: &Path) {
        let _ = self.change(path, true, |doc, before, key| {
            if let Some(accepted) = before.remove(key) {
                doc.update_text(accepted.text);
                for block in accepted.blocks {
                    // Taken in the meantime by a new suggestion: that one stays.
                    let _ = doc.add(block.range, &block.new, block.origin);
                }
            }
            Ok(())
        });
    }

    /// Takes `text` from the editor, then rejects `block` (without one: all
    /// blocks).
    ///
    /// # Errors
    ///
    /// [`SuggestFailure::NotOpen`], or [`SuggestFailure::Layer`] with
    /// [`SuggestError::UnknownId`].
    pub fn reject(
        &self,
        path: &Path,
        text: impl Into<String>,
        block: Option<BlockId>,
    ) -> Result<(), SuggestFailure> {
        let text = text.into();
        self.change(path, true, move |doc, _, _| {
            doc.update_text(text);
            match block {
                Some(id) => doc.reject_block(id),
                None => {
                    doc.reject_all();
                    Ok(())
                }
            }
        })
    }
}

/// Start of every place of `needle` in `text`, also overlapping ones
/// (`"aa"` is twice in `"aaa"`), stopping after the second.
fn occurrences(text: &str, needle: &str) -> Vec<usize> {
    let mut found = Vec::new();
    let mut from = 0;
    while found.len() < 2 {
        let Some(at) = text[from..].find(needle).map(|at| from + at) else {
            break;
        };
        found.push(at);
        // On to the next character after the start.
        from = at + text[at..].chars().next().map_or(1, char::len_utf8);
    }
    found
}

fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

#[cfg(test)]
mod tests {
    use super::{OpenDocuments, SuggestFailure, Summary};
    use std::path::{Path, PathBuf};
    use std::sync::{Arc, Mutex};
    use writer_suggest::{BlockState, Origin, SuggestError};

    fn path(name: &str) -> PathBuf {
        // Below a folder that does not exist: normalize keeps the path.
        PathBuf::from("/amiscara-writer-test-fehlt").join(name)
    }

    #[test]
    fn suggest_needs_the_old_text_exactly_once() {
        let docs = OpenDocuments::new();
        let a = path("a.md");
        docs.opened(&a, "Eins zwei drei zwei\n");
        assert_eq!(
            docs.suggest(&a, "vier", "fünf", "claude"),
            Err(SuggestFailure::NotUnique(0))
        );
        assert_eq!(
            docs.suggest(&a, "zwei", "2", "claude"),
            Err(SuggestFailure::NotUnique(2))
        );
        assert_eq!(
            docs.suggest(&a, "", "x", "claude"),
            Err(SuggestFailure::EmptyOld)
        );
        assert_eq!(
            docs.suggest(&a, "drei", "drei", "claude"),
            Err(SuggestFailure::Unchanged)
        );
        assert!(docs.suggest(&a, "drei", "3", "claude").is_ok());
        assert_eq!(
            docs.summary(&a),
            Summary {
                count: 1,
                agents: vec!["claude".to_owned()]
            }
        );
        // The text itself stays as it was.
        assert_eq!(docs.text(&a).as_deref(), Some("Eins zwei drei zwei\n"));
    }

    #[test]
    fn suggest_counts_in_utf16_and_refuses_overlaps() {
        let docs = OpenDocuments::new();
        let a = path("a.md");
        docs.opened(&a, "Grüße 👋 an alle\nZweite Zeile\n");
        docs.suggest(&a, "an alle", "an euch", "codex")
            .expect("suggest");
        assert_eq!(
            docs.suggest(&a, "👋 an", "x", "claude"),
            Err(SuggestFailure::Layer(SuggestError::Overlap))
        );
        docs.suggest(&a, "Zweite", "2.", "claude").expect("second");
        assert_eq!(
            docs.summary(&a),
            Summary {
                count: 2,
                agents: vec!["claude".to_owned(), "codex".to_owned()]
            }
        );
    }

    #[test]
    fn unknown_and_closed_documents_take_no_suggestion() {
        let docs = OpenDocuments::new();
        let a = path("a.md");
        assert_eq!(
            docs.suggest(&a, "x", "y", "claude"),
            Err(SuggestFailure::NotOpen)
        );
        docs.opened(&a, "x\n");
        docs.suggest(&a, "x", "y", "claude").expect("suggest");
        docs.closed(&a);
        assert!(!docs.is_open(&a));
        assert_eq!(docs.summary(&a), Summary::default());
        assert_eq!(docs.text(&a), None);
        // Opening again starts without suggestions.
        docs.opened(&a, "x\n");
        assert_eq!(docs.summary(&a).count, 0);
    }

    #[test]
    fn suggestions_follow_text_and_moves() {
        let docs = OpenDocuments::new();
        let (a, b) = (path("a.md"), path("b.md"));
        docs.opened(&a, "Erste\nZweite\n");
        docs.suggest(&a, "Zweite", "2.", "claude").expect("suggest");
        docs.text_changed(&a, "Neu\nErste\nZweite\n");
        assert_eq!(docs.text(&a).as_deref(), Some("Neu\nErste\nZweite\n"));
        // The text in front moved the block; the same old text elsewhere is
        // now the only free place.
        assert_eq!(docs.summary(&a).count, 1);
        docs.moved(&a, &b, false);
        assert_eq!(docs.list(), vec![b.clone()]);
        assert_eq!(docs.summary(&b).count, 1);
        assert_eq!(docs.summary(&a).count, 0);
        // A text for an unknown path does nothing.
        docs.text_changed(&a, "egal");
        assert_eq!(docs.list(), vec![b]);
    }

    #[test]
    fn overlapping_places_count_as_more_than_one() {
        let docs = OpenDocuments::new();
        let a = path("a.md");
        docs.opened(&a, "ababab aaa\n");
        assert!(matches!(
            docs.suggest(&a, "abab", "x", "claude"),
            Err(SuggestFailure::NotUnique(n)) if n > 1
        ));
        assert!(matches!(
            docs.suggest(&a, "aa", "x", "claude"),
            Err(SuggestFailure::NotUnique(n)) if n > 1
        ));
        assert!(docs.suggest(&a, "b aaa", "b a", "claude").is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn a_document_keeps_its_key_when_the_disk_resolves_differently() {
        let dir = tempfile::tempdir().expect("temp dir");
        let root = std::fs::canonicalize(dir.path()).expect("canonical");
        let real = root.join("echt.md");
        std::fs::write(&real, "Text\n").expect("write");
        let link = root.join("link.md");
        std::os::unix::fs::symlink(&real, &link).expect("link");
        let docs = OpenDocuments::new();
        docs.opened(&link, "Text\n");
        assert_eq!(docs.list(), vec![real.clone()]);
        // The link goes away: the path of the shell still finds the document.
        std::fs::remove_file(&link).expect("remove");
        docs.text_changed(&link, "Neu\n");
        assert_eq!(docs.text(&real).as_deref(), Some("Neu\n"));
        // An agent asking for the dead link does not get the document the
        // link pointed to.
        assert_eq!(docs.text(&link), None);
        assert!(!docs.is_open(&link));
        assert_eq!(
            docs.suggest(&link, "Neu", "Alt", "claude"),
            Err(SuggestFailure::NotOpen)
        );
        let moved = root.join("weiter.md");
        docs.moved(&link, &moved, false);
        assert_eq!(docs.list(), vec![moved.clone()]);
        docs.closed(&moved);
        assert!(docs.list().is_empty());
    }

    #[test]
    fn the_observer_hears_every_suggestion() {
        let docs = OpenDocuments::new();
        let heard: Arc<Mutex<Vec<PathBuf>>> = Arc::default();
        let sink = Arc::clone(&heard);
        docs.set_observer(Arc::new(move |p: &Path| {
            sink.lock().expect("lock").push(p.to_path_buf());
        }));
        let a = path("a.md");
        docs.opened(&a, "a b\n");
        docs.suggest(&a, "a", "A", "claude").expect("suggest");
        let _ = docs.suggest(&a, "c", "C", "claude");
        assert_eq!(*heard.lock().expect("lock"), vec![a]);
    }

    fn prompt(instruction: &str) -> Origin {
        Origin::Prompt {
            instruction: instruction.to_owned(),
        }
    }

    #[test]
    fn a_streamed_suggestion_grows_and_ends() {
        let docs = OpenDocuments::new();
        let heard: Arc<Mutex<usize>> = Arc::default();
        let sink = Arc::clone(&heard);
        docs.set_observer(Arc::new(move |_: &Path| {
            *sink.lock().expect("lock") += 1;
        }));
        let a = path("a.md");
        assert_eq!(
            docs.begin(&a, 0..4, prompt("x")),
            Err(SuggestFailure::NotOpen)
        );
        docs.opened(&a, "Eins\nZwei\n");
        let id = docs.begin(&a, 0..5, prompt("kürzer")).expect("begin");
        assert_eq!(
            docs.begin(&a, 2..7, prompt("anders")),
            Err(SuggestFailure::Layer(SuggestError::Overlap))
        );
        docs.append(&id, "Ei").expect("append");
        docs.append(&id, "ns!\n").expect("append");
        let blocks = docs.blocks(&a);
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].state, BlockState::Streaming);
        assert_eq!(blocks[0].new, "Eins!\n");
        docs.finish(&id).expect("finish");
        let blocks = docs.blocks(&a);
        assert_eq!(blocks[0].state, BlockState::Open);
        assert_eq!(blocks[0].origin, prompt("kürzer"));
        // begin, two appends, finish; the refused begin does not count.
        assert_eq!(*heard.lock().expect("lock"), 4);
    }

    #[test]
    fn rejecting_while_it_streams_stops_the_answer() {
        let docs = OpenDocuments::new();
        let a = path("a.md");
        docs.opened(&a, "Eins\n");
        let id = docs.begin(&a, 0..4, prompt("x")).expect("begin");
        docs.append(&id, "Ei").expect("append");
        let block = docs.blocks(&a)[0].id;
        docs.reject(&a, "Eins\n", Some(block)).expect("reject");
        assert!(docs.blocks(&a).is_empty());
        assert_eq!(
            docs.append(&id, "ns"),
            Err(SuggestFailure::Layer(SuggestError::UnknownId))
        );
        // Rejecting a suggestion that is gone changes nothing.
        let _ = docs.reject_stream(&id);
        assert!(docs.blocks(&a).is_empty());
    }

    #[test]
    fn accept_takes_the_text_of_the_editor_and_can_be_reverted() {
        let docs = OpenDocuments::new();
        let a = path("a.md");
        docs.opened(&a, "Eins\nZwei\n");
        docs.suggest(&a, "Zwei", "2", "claude").expect("suggest");
        // Typed in front of the block since the last text.
        let new = docs.accept(&a, "Null\nEins\nZwei\n", None).expect("accept");
        assert_eq!(new, "Null\nEins\n2\n");
        assert!(docs.blocks(&a).is_empty());
        assert_eq!(docs.text(&a).as_deref(), Some("Null\nEins\n2\n"));
        // The editor did not take it: the block is back over the old text.
        docs.revert_accept(&a);
        assert_eq!(docs.text(&a).as_deref(), Some("Null\nEins\nZwei\n"));
        let blocks = docs.blocks(&a);
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].new, "2");
        // Accepting one block by its ID; an unknown one is refused.
        let block = blocks[0].id;
        assert_eq!(
            docs.accept(&a, "Null\nEins\nZwei\n", Some(writer_suggest::BlockId(999))),
            Err(SuggestFailure::Layer(SuggestError::UnknownId))
        );
        assert_eq!(
            docs.accept(&a, "Null\nEins\nZwei\n", Some(block))
                .as_deref(),
            Ok("Null\nEins\n2\n")
        );
    }

    #[test]
    fn reject_all_keeps_the_text() {
        let docs = OpenDocuments::new();
        let a = path("a.md");
        docs.opened(&a, "a b c\n");
        docs.suggest(&a, "a", "A", "claude").expect("suggest");
        docs.suggest(&a, "c", "C", "codex").expect("suggest");
        docs.reject(&a, "a b c\n", None).expect("reject");
        assert!(docs.blocks(&a).is_empty());
        assert_eq!(docs.text(&a).as_deref(), Some("a b c\n"));
        assert_eq!(
            docs.reject(&path("b.md"), "x", None),
            Err(SuggestFailure::NotOpen)
        );
    }

    #[test]
    fn a_stream_follows_a_move_and_ends_with_a_reload() {
        let docs = OpenDocuments::new();
        let (a, b) = (path("a.md"), path("b.md"));
        docs.opened(&a, "Eins\n");
        let stream = docs.begin(&a, 0..4, prompt("x")).expect("begin");
        assert_eq!(docs.streamed_old(&stream).as_deref(), Some("Eins"));
        docs.moved(&a, &b, false);
        docs.append(&stream, "Neu").expect("append after move");
        docs.replace_streamed(&stream, "Ganz neu").expect("replace");
        assert_eq!(docs.blocks(&b)[0].new, "Ganz neu");
        // Read again under the same path: the old stream is gone, and it does
        // not touch a suggestion that got the same ID.
        docs.opened(&b, "Eins\n");
        docs.suggest(&b, "Eins", "1", "claude").expect("agent");
        assert_eq!(docs.append(&stream, "x"), Err(SuggestFailure::NotOpen));
        assert_eq!(docs.reject_stream(&stream), Err(SuggestFailure::NotOpen));
        assert_eq!(docs.blocks(&b).len(), 1);
        assert_eq!(docs.streamed_old(&stream), None);
    }

    #[test]
    fn revert_keeps_what_an_answer_brought_meanwhile() {
        let docs = OpenDocuments::new();
        let a = path("a.md");
        docs.opened(&a, "Eins\nZwei\n");
        docs.suggest(&a, "Zwei", "2", "claude").expect("suggest");
        let stream = docs.begin(&a, 0..4, prompt("x")).expect("begin");
        docs.append(&stream, "Ei").expect("append");
        docs.accept(&a, "Eins\nZwei\n", Some(docs.blocks(&a)[1].id))
            .expect("accept");
        docs.append(&stream, "ns!").expect("append");
        docs.revert_accept(&a);
        let blocks = docs.blocks(&a);
        assert_eq!(blocks.len(), 2);
        assert_eq!(blocks[0].new, "Eins!");
        assert_eq!(blocks[0].state, BlockState::Streaming);
        assert_eq!(blocks[1].new, "2");
        assert_eq!(docs.text(&a).as_deref(), Some("Eins\nZwei\n"));
        // The answer ends inside the window of a second accept.
        docs.accept(&a, "Eins\nZwei\n", Some(blocks[1].id))
            .expect("accept");
        docs.finish(&stream).expect("finish");
        docs.suggest(&a, "Eins", "1", "claude")
            .expect_err("overlaps the answer");
        docs.revert_accept(&a);
        let blocks = docs.blocks(&a);
        assert_eq!(blocks.len(), 2);
        assert_eq!(blocks[0].state, BlockState::Open);
        assert_eq!(blocks[0].new, "Eins!");
        assert_eq!(blocks[1].new, "2");
    }

    /// A data folder and a folder with documents, both resolved.
    struct Disk {
        _dir: tempfile::TempDir,
        data: PathBuf,
        notes: PathBuf,
    }

    fn disk() -> Disk {
        let dir = tempfile::tempdir().expect("temp dir");
        let root = std::fs::canonicalize(dir.path()).expect("canonical");
        let (data, notes) = (root.join("data"), root.join("notizen"));
        std::fs::create_dir_all(&notes).expect("notes");
        Disk {
            _dir: dir,
            data,
            notes,
        }
    }

    fn stored(disk: &Disk) -> Vec<PathBuf> {
        std::fs::read_dir(disk.data.join("suggestions"))
            .map(|dir| dir.map(|e| e.expect("entry").path()).collect())
            .unwrap_or_default()
    }

    fn with_data(disk: &Disk) -> OpenDocuments {
        let (docs, error) = OpenDocuments::with_data(&disk.data);
        assert!(error.is_none(), "{error:?}");
        docs
    }

    #[test]
    fn a_suggestion_survives_closing_and_a_restart() {
        let disk = disk();
        let a = disk.notes.join("a.md");
        std::fs::write(&a, "Eins\nZwei\n").expect("write");
        let docs = with_data(&disk);
        docs.opened(&a, "Eins\nZwei\n");
        // Opening alone gives out no UUID.
        assert!(!disk.data.join("files.json").exists());
        docs.suggest(&a, "Zwei", "2", "claude").expect("suggest");
        assert!(disk.data.join("files.json").exists());
        assert_eq!(stored(&disk).len(), 1);
        docs.closed(&a);
        assert_eq!(stored(&disk).len(), 1);
        // A new start of the app.
        let docs = with_data(&disk);
        docs.opened(&a, "Eins\nZwei\n");
        let blocks = docs.blocks(&a);
        assert_eq!(blocks.len(), 1);
        assert_eq!(
            (blocks[0].old.as_str(), blocks[0].new.as_str()),
            ("Zwei", "2")
        );
        assert_eq!(docs.summary(&a).agents, vec!["claude".to_owned()]);
        // Rejecting the last one removes the file, the entry stays.
        docs.reject(&a, "Eins\nZwei\n", None).expect("reject");
        assert!(stored(&disk).is_empty());
        assert!(disk.data.join("files.json").exists());
    }

    #[test]
    fn reading_again_from_disk_keeps_the_suggestions() {
        let disk = disk();
        let a = disk.notes.join("a.md");
        std::fs::write(&a, "Eins\nZwei\n").expect("write");
        let docs = with_data(&disk);
        docs.opened(&a, "Eins\nZwei\n");
        docs.suggest(&a, "Zwei", "2", "claude").expect("suggest");
        std::fs::write(&a, "Neu\nEins\nZwei\n").expect("write");
        docs.changed_on_disk(&a);
        docs.opened(&a, "Neu\nEins\nZwei\n");
        let blocks = docs.blocks(&a);
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].state, BlockState::Open);
        assert_eq!(blocks[0].old, "Zwei");
    }

    #[test]
    fn suggestions_follow_a_rename_in_the_app() {
        let disk = disk();
        let (a, b) = (disk.notes.join("a.md"), disk.notes.join("b.md"));
        std::fs::write(&a, "Eins\n").expect("write");
        let docs = with_data(&disk);
        docs.opened(&a, "Eins\n");
        docs.suggest(&a, "Eins", "1", "claude").expect("suggest");
        docs.closed(&a);
        // Renamed in the sidebar while it is not open.
        std::fs::rename(&a, &b).expect("rename");
        docs.moved(&a, &b, false);
        docs.opened(&b, "Eins\n");
        assert_eq!(docs.blocks(&b).len(), 1);
        // An open document moves with its suggestions and its UUID.
        let c = disk.notes.join("c.md");
        std::fs::rename(&b, &c).expect("rename");
        docs.moved(&b, &c, false);
        docs.suggest(&c, "Eins", "eins", "codex")
            .expect_err("overlaps the first one");
        docs.closed(&c);
        assert_eq!(stored(&disk).len(), 1);
        let docs = with_data(&disk);
        docs.opened(&c, "Eins\n");
        assert_eq!(docs.blocks(&c).len(), 1);
    }

    #[test]
    fn suggestions_of_an_overwritten_file_are_removed() {
        let disk = disk();
        let (a, b) = (disk.notes.join("a.md"), disk.notes.join("b.md"));
        std::fs::write(&a, "Eins\n").expect("write");
        std::fs::write(&b, "Zwei\n").expect("write");
        let docs = with_data(&disk);
        docs.opened(&a, "Eins\n");
        docs.suggest(&a, "Eins", "1", "claude").expect("suggest");
        docs.opened(&b, "Zwei\n");
        docs.suggest(&b, "Zwei", "2", "claude").expect("suggest");
        docs.closed(&a);
        assert_eq!(stored(&disk).len(), 2);
        // `b` stays open while `a` is moved over it.
        std::fs::rename(&a, &b).expect("rename");
        docs.moved(&a, &b, false);
        docs.closed(&b);
        assert_eq!(stored(&disk).len(), 1);
        let index = writer_core::FileIndex::load(&disk.data).expect("index");
        assert_eq!(index.entries().len(), 1);
    }

    #[test]
    fn a_folder_moved_onto_known_files_replaces_their_entries() {
        let disk = disk();
        let (alt, neu) = (disk.notes.join("alt"), disk.notes.join("neu"));
        std::fs::create_dir(&alt).expect("folder");
        std::fs::create_dir(&neu).expect("folder");
        let (a, b) = (alt.join("a.md"), neu.join("a.md"));
        std::fs::write(&a, "Eins\n").expect("write");
        std::fs::write(&b, "Zwei\n").expect("write");
        let docs = with_data(&disk);
        for (path, old, text) in [(&a, "Eins", "Eins\n"), (&b, "Zwei", "Zwei\n")] {
            docs.opened(path, text);
            docs.suggest(path, old, "x", "claude").expect("suggest");
            docs.closed(path);
        }
        assert_eq!(stored(&disk).len(), 2);
        std::fs::remove_dir_all(&neu).expect("remove");
        std::fs::rename(&alt, &neu).expect("rename");
        docs.moved(&alt, &neu, true);
        assert_eq!(stored(&disk).len(), 1);
        let index = writer_core::FileIndex::load(&disk.data).expect("index");
        assert_eq!(index.entries().len(), 1);
        assert_eq!(index.entries()[0].path, b);
    }

    #[test]
    fn suggestions_that_cannot_be_removed_are_reported_on_overwrite() {
        let disk = disk();
        let (a, b) = (disk.notes.join("a.md"), disk.notes.join("b.md"));
        std::fs::write(&a, "Eins\n").expect("write");
        std::fs::write(&b, "Zwei\n").expect("write");
        let docs = with_data(&disk);
        for (path, old, text) in [(&a, "Eins", "Eins\n"), (&b, "Zwei", "Zwei\n")] {
            docs.opened(path, text);
            docs.suggest(path, old, "x", "claude").expect("suggest");
            docs.closed(path);
        }
        // Make the file of `b` impossible to remove: a non-empty folder.
        let index = writer_core::FileIndex::load(&disk.data).expect("index");
        let id_b = index.entries().iter().find(|e| e.path == b).expect("b").id;
        let blocked = disk.data.join("suggestions").join(format!("{id_b}.json"));
        std::fs::remove_file(&blocked).expect("remove");
        std::fs::create_dir_all(&blocked).expect("dir");
        std::fs::write(blocked.join("x"), "").expect("write");

        let errors: Arc<Mutex<usize>> = Arc::default();
        let sink = Arc::clone(&errors);
        docs.set_error_observer(Arc::new(move |_: &Path, _: &str| {
            *sink.lock().expect("lock") += 1;
        }));
        std::fs::rename(&a, &b).expect("rename");
        docs.moved(&a, &b, false);
        assert_eq!(*errors.lock().expect("lock"), 1);
        let index = writer_core::FileIndex::load(&disk.data).expect("index");
        assert_eq!(index.entries().len(), 1);
    }

    #[test]
    fn suggestions_follow_a_folder_renamed_in_the_app() {
        let disk = disk();
        let folder = disk.notes.join("alt");
        std::fs::create_dir(&folder).expect("folder");
        let a = folder.join("a.md");
        std::fs::write(&a, "Eins\n").expect("write");
        let docs = with_data(&disk);
        docs.opened(&a, "Eins\n");
        docs.suggest(&a, "Eins", "1", "claude").expect("suggest");
        docs.closed(&a);
        let renamed = disk.notes.join("neu");
        std::fs::rename(&folder, &renamed).expect("rename");
        docs.moved(&folder, &renamed, true);
        let index = writer_core::FileIndex::load(&disk.data).expect("index");
        assert_eq!(index.entries()[0].path, renamed.join("a.md"));
    }

    #[test]
    fn a_file_named_like_a_vanished_folder_moves_alone() {
        let disk = disk();
        let folder = disk.notes.join("alt");
        std::fs::create_dir(&folder).expect("folder");
        let a = folder.join("a.md");
        std::fs::write(&a, "Eins\n").expect("write");
        let docs = with_data(&disk);
        docs.opened(&a, "Eins\n");
        docs.suggest(&a, "Eins", "1", "claude").expect("suggest");
        docs.closed(&a);
        // The folder is gone; a file now has its name and is renamed.
        std::fs::remove_dir_all(&folder).expect("remove");
        std::fs::write(&folder, "Zwei\n").expect("write");
        let renamed = disk.notes.join("neu");
        std::fs::rename(&folder, &renamed).expect("rename");
        docs.moved(&folder, &renamed, false);
        let index = writer_core::FileIndex::load(&disk.data).expect("index");
        assert_eq!(index.entries().len(), 1);
        assert_eq!(index.entries()[0].path, a);
    }

    #[test]
    fn a_folder_on_the_path_of_an_old_file_moves_its_files() {
        let disk = disk();
        let old = disk.notes.join("alt");
        std::fs::write(&old, "Eins\n").expect("write");
        let docs = with_data(&disk);
        docs.opened(&old, "Eins\n");
        docs.suggest(&old, "Eins", "1", "claude").expect("suggest");
        docs.closed(&old);
        // The file is gone; a folder with a file of its own takes the name.
        std::fs::remove_file(&old).expect("remove");
        std::fs::create_dir(&old).expect("folder");
        let a = old.join("a.md");
        std::fs::write(&a, "Zwei\n").expect("write");
        docs.opened(&a, "Zwei\n");
        docs.suggest(&a, "Zwei", "2", "claude").expect("suggest");
        docs.closed(&a);
        let renamed = disk.notes.join("neu");
        std::fs::rename(&old, &renamed).expect("rename");
        docs.moved(&old, &renamed, true);
        let index = writer_core::FileIndex::load(&disk.data).expect("index");
        let mut paths: Vec<PathBuf> = index.entries().iter().map(|e| e.path.clone()).collect();
        paths.sort();
        assert_eq!(paths, vec![old, renamed.join("a.md")]);
    }

    #[test]
    fn suggestions_of_a_missing_file_are_not_written_over() {
        let disk = disk();
        let a = disk.notes.join("a.md");
        std::fs::write(&a, "Entwurf\n").expect("write");
        let docs = with_data(&disk);
        docs.opened(&a, "Entwurf\n");
        docs.suggest(&a, "Entwurf", "Text", "claude")
            .expect("suggest");
        docs.closed(&a);
        let file = stored(&disk)[0].clone();
        let before = std::fs::read(&file).expect("read");
        std::fs::remove_file(&a).expect("remove");
        // A new file gets the same text, unsaved, and a suggestion.
        let b = disk.notes.join("b.md");
        std::fs::write(&b, "").expect("write");
        let errors: Arc<Mutex<usize>> = Arc::default();
        let sink = Arc::clone(&errors);
        docs.set_error_observer(Arc::new(move |_: &Path, _: &str| {
            *sink.lock().expect("lock") += 1;
        }));
        docs.opened(&b, "");
        docs.text_changed(&b, "Entwurf\n");
        docs.suggest(&b, "Entwurf", "Anders", "codex")
            .expect("suggest");
        docs.closed(&b);
        assert_eq!(std::fs::read(&file).expect("read"), before);
        assert_eq!(*errors.lock().expect("lock"), 1);
    }

    #[cfg(unix)]
    #[test]
    fn after_an_own_save_a_move_from_outside_is_found() {
        let disk = disk();
        let a = disk.notes.join("a.md");
        std::fs::write(&a, "Eins\n").expect("write");
        let docs = with_data(&disk);
        docs.opened(&a, "Eins\n");
        docs.suggest(&a, "Eins", "1", "claude").expect("suggest");
        // Saved atomically: a new file id under the same path.
        let temp = disk.notes.join(".a.md.tmp");
        std::fs::write(&temp, "Eins\nZwei\n").expect("write");
        std::fs::rename(&temp, &a).expect("replace");
        docs.saved(&a, "Eins\nZwei\n");
        docs.closed(&a);
        // Moved in the Finder to another folder, with the new text.
        let other = disk.notes.join("archiv");
        std::fs::create_dir(&other).expect("folder");
        let b = other.join("b.md");
        std::fs::rename(&a, &b).expect("move");
        let docs = with_data(&disk);
        docs.opened(&b, "Eins\nZwei\n");
        assert_eq!(docs.blocks(&b).len(), 1);
    }

    #[test]
    fn a_streaming_answer_is_not_written() {
        let disk = disk();
        let a = disk.notes.join("a.md");
        std::fs::write(&a, "Eins\n").expect("write");
        let docs = with_data(&disk);
        docs.opened(&a, "Eins\n");
        let stream = docs.begin(&a, 0..4, prompt("x")).expect("begin");
        docs.append(&stream, "Ei").expect("append");
        docs.replace_streamed(&stream, "Eins!").expect("replace");
        assert!(!disk.data.join("files.json").exists());
        assert!(stored(&disk).is_empty());
        docs.finish(&stream).expect("finish");
        assert_eq!(stored(&disk).len(), 1);
    }

    #[test]
    fn a_damaged_suggestions_file_stays_as_it_is() {
        let disk = disk();
        let a = disk.notes.join("a.md");
        std::fs::write(&a, "Eins zwei\n").expect("write");
        let docs = with_data(&disk);
        docs.opened(&a, "Eins zwei\n");
        docs.suggest(&a, "Eins", "1", "claude").expect("suggest");
        docs.closed(&a);
        let files = stored(&disk);
        assert_eq!(files.len(), 1);
        let file = files[0].clone();
        std::fs::write(&file, b"{ kaputt").expect("damage");
        let errors: Arc<Mutex<Vec<String>>> = Arc::default();
        let sink = Arc::clone(&errors);
        let docs = with_data(&disk);
        docs.set_error_observer(Arc::new(move |_: &Path, message: &str| {
            sink.lock().expect("lock").push(message.to_owned());
        }));
        docs.opened(&a, "Eins zwei\n");
        assert!(docs.blocks(&a).is_empty());
        assert_eq!(errors.lock().expect("lock").len(), 1);
        // New suggestions work in memory and do not replace the file.
        docs.suggest(&a, "zwei", "2", "claude").expect("suggest");
        docs.closed(&a);
        assert_eq!(std::fs::read(&file).expect("read"), b"{ kaputt");
    }

    #[test]
    fn a_damaged_files_json_keeps_suggestions_in_memory() {
        let disk = disk();
        std::fs::create_dir_all(&disk.data).expect("data");
        std::fs::write(disk.data.join("files.json"), "nicht json").expect("write");
        let (docs, error) = OpenDocuments::with_data(&disk.data);
        assert!(error.is_some());
        let a = disk.notes.join("a.md");
        std::fs::write(&a, "Eins\n").expect("write");
        docs.opened(&a, "Eins\n");
        docs.suggest(&a, "Eins", "1", "claude").expect("suggest");
        assert_eq!(docs.blocks(&a).len(), 1);
        assert!(stored(&disk).is_empty());
        assert_eq!(
            std::fs::read_to_string(disk.data.join("files.json")).expect("read"),
            "nicht json"
        );
        assert!(!docs.cleanup().ran);
    }
}
