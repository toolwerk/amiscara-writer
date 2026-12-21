//! A folder opened as workspace: file tree, watching for changes,
//! quick open by file name, full-text search and find and replace over
//! the Markdown files and changing the tree (new file or folder, rename,
//! move to the trash).
//!
//! Hidden entries and everything a Git repository excludes via
//! `.gitignore` are left out of the tree, quick open and search.
//! The workspace reads files itself and keeps no index on disk: the
//! full-text search reads the Markdown files anew on every query.
//! Find and replace shows a preview of every place first, changes only
//! the places chosen from it and keeps the text before replacing in
//! memory, so each file can be taken back in one step.
//! Links between the files (wikilinks, embeds, Markdown links) are
//! resolved against the tree; the backlinks come from an index of the
//! links per file, kept in memory only. Renaming or moving an entry can
//! change the links to it as well, after a preview of every link.
//!
//! # Provenance
//!
//! Copied from Amiscara Edit
//! (<https://github.com/toolwerk/amiscara-edit>), `crates/edit-workspace`,
//! commit `e793f83921bf6d2112e4925eb064bed02e57cc7e`. References to
//! `docs/...` and to issue numbers in this crate mean that repository.

mod links;
mod ops;
mod quick_open;
mod relink;
mod replace;
mod search;
mod tree;
mod watch;

use std::collections::HashMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};

pub use links::{Backlink, BacklinkKind, Embed, LinkSyntax, LinkTarget, Place};
pub use quick_open::QuickOpenHit;
pub use relink::{RelinkChange, RelinkError, RelinkFile, RelinkOutcome, RelinkPreview};
pub use replace::{
    FileReplacePreview, ReplaceError, ReplaceHit, ReplaceOutcome, ReplacePreview, ReplaceQuery,
    ReplaceSelection,
};
pub use search::{SearchHit, SearchQuery, SearchResult};
pub use watch::Watch;

/// Error while opening, watching or changing a workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WorkspaceError {
    /// The path does not exist or is not a folder.
    NotAFolder,
    /// The folder could not be read (no permission, ...).
    Read(String),
    /// The folder could not be watched.
    Watch(String),
    /// A name or path that is not allowed: empty, hidden, leaving the
    /// workspace, the root itself or containing `/`.
    InvalidName,
    /// Another file or folder already has that name.
    Exists,
    /// The change could not be made on disk.
    Write(String),
}

impl fmt::Display for WorkspaceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotAFolder => f.write_str("Der Pfad ist kein Ordner."),
            Self::Read(message) => {
                write!(f, "Der Ordner konnte nicht gelesen werden: {message}")
            }
            Self::Watch(message) => {
                write!(f, "Der Ordner kann nicht beobachtet werden: {message}")
            }
            Self::InvalidName => f.write_str("Dieser Name ist nicht erlaubt."),
            Self::Exists => {
                f.write_str("Eine Datei oder ein Ordner mit diesem Namen existiert schon.")
            }
            Self::Write(message) => {
                write!(f, "Die Änderung im Ordner ist fehlgeschlagen: {message}")
            }
        }
    }
}

impl std::error::Error for WorkspaceError {}

/// Kind of an entry in the tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EntryKind {
    /// A folder.
    Folder,
    /// A Markdown file (`.md`, `.markdown`, `.mdown`, `.mkd`, `.mkdn`).
    Markdown,
    /// Any other file.
    Other,
}

/// An entry of the tree.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Entry {
    /// Path relative to the root of the workspace.
    pub path: PathBuf,
    /// Folder, Markdown or other file.
    pub kind: EntryKind,
}

/// Entries added, removed or modified since the last reading.
///
/// A rename shows up as the old path in `removed` and the new one in
/// `added`. All paths are relative to the root and sorted.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Changes {
    /// New folders and files.
    pub added: Vec<PathBuf>,
    /// Folders and files that are gone.
    pub removed: Vec<PathBuf>,
    /// Markdown files whose content changed (only reported by the watcher).
    pub modified: Vec<PathBuf>,
}

impl Changes {
    /// `true` if nothing changed.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.added.is_empty() && self.removed.is_empty() && self.modified.is_empty()
    }
}

/// A folder opened as workspace.
///
/// Cheap to clone; all clones share the same state. Safe to use from
/// several threads.
#[derive(Debug, Clone)]
pub struct Workspace {
    inner: Arc<Inner>,
}

#[derive(Debug)]
struct Inner {
    /// Canonical path of the root folder.
    root: PathBuf,
    state: RwLock<tree::State>,
    /// Held during a whole refresh, so two readings never overtake each other.
    refreshing: Mutex<()>,
    /// Text before the last replacing, per file relative to the root.
    undo: Mutex<HashMap<PathBuf, replace::UndoEntry>>,
    /// Links per Markdown file for the backlinks, built on first use.
    links: Mutex<Option<links::LinkIndex>>,
    /// Counts changes taken into the index, so a first reading running
    /// meanwhile knows it missed one.
    tree_changes: std::sync::atomic::AtomicU64,
}

impl Workspace {
    /// Canonical path of the root folder.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.inner.root
    }

    fn state(&self) -> RwLockReadGuard<'_, tree::State> {
        self.inner
            .state
            .read()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn undo(&self) -> MutexGuard<'_, HashMap<PathBuf, replace::UndoEntry>> {
        self.inner
            .undo
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn state_mut(&self) -> RwLockWriteGuard<'_, tree::State> {
        self.inner
            .state
            .write()
            .unwrap_or_else(PoisonError::into_inner)
    }
}

/// Kinds of all entries, keyed by path relative to the root.
type EntryMap = HashMap<PathBuf, EntryKind>;

#[cfg(test)]
pub(crate) mod test_support {
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant};

    /// Checks that `work` takes linear time: one input of 160 KB made by `input` may take
    /// at most 4 times as long as 8 inputs of 20 KB one after the other. Linear time takes
    /// about as long for both, quadratic time 8 times as long.
    ///
    /// The two are compared, not held against a fixed time, because a busy machine slows
    /// both down. Of each only the shortest run counts, since other work makes a run
    /// longer, never shorter, and more runs follow while the comparison fails.
    pub fn assert_linear_time<T>(input: impl Fn(usize) -> T, work: impl Fn(T)) {
        let time = |count: usize, bytes: usize| -> Duration {
            let run = || {
                let input = input(bytes);
                let began = Instant::now();
                work(input);
                began.elapsed()
            };
            (0..count).map(|_| run()).sum()
        };
        let (mut parts, mut whole) = (Duration::MAX, Duration::MAX);
        for round in 1..=10 {
            parts = parts.min(time(8, 20_000));
            whole = whole.min(time(1, 160_000));
            if round >= 3 && whole < parts * 4 {
                return;
            }
        }
        panic!("8 times 20 KB took {parts:?}, 160 KB at once {whole:?}");
    }

    /// Temporary folder that is removed on drop.
    pub struct TempDir(pub PathBuf);

    impl TempDir {
        pub fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "amiscara-writer-workspace-{name}-{}",
                std::process::id()
            ));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).expect("temp dir");
            Self(dir)
        }

        /// Writes `content` to `rel`, creating parent folders.
        pub fn write(&self, rel: &str, content: impl AsRef<[u8]>) -> PathBuf {
            let path = self.0.join(rel);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).expect("parent dir");
            }
            fs::write(&path, content).expect("write");
            path
        }

        pub fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
}
