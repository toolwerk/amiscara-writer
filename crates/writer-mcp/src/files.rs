//! Changes of agents to files of the open folder: creating a Markdown file
//! and renaming or moving a file or folder (`docs/mcp.md`). The server puts
//! them here, the app carries them out: a suggestion waits in a list for
//! the human, a change of a client allowed to manage files ("Dateien
//! verwalten") is carried out by the app at once, and the server waits for
//! its result. Kept in memory only; closing the folder drops them.

use std::collections::HashMap;
use std::fmt;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError};

/// Called after every change of the list, on the thread that made it.
pub type FileObserver = Arc<dyn Fn() + Send + Sync>;

/// Answer to a waiting client: `Ok` with a summary for the agent, `Err`
/// with the reason, both in German.
pub type FileResult = Result<String, String>;

/// Answer of a waiting client when the folder is closed.
pub const FOLDER_CLOSED: &str = "Der Ordner wurde geschlossen.";

/// Answer of a waiting client whose change the human rejected.
pub const REJECTED: &str = "Die Änderung wurde abgelehnt.";

/// What an agent wants to change. Paths are absolute.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileChangeKind {
    /// Create the Markdown file `path` with `text`.
    Create { path: PathBuf, text: String },
    /// Rename or move `from` to `to`; `links` links in `files` files
    /// change with it.
    Rename {
        from: PathBuf,
        to: PathBuf,
        links: usize,
        files: usize,
    },
}

/// A change of an agent to the files of the open folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileChange {
    /// From 1, unique while the app runs.
    pub id: u64,
    /// Name of the client (of its token).
    pub client: String,
    pub kind: FileChangeKind,
    /// Carried out at once, without the list ("Dateien verwalten").
    pub direct: bool,
}

#[derive(Default)]
struct Inner {
    next: u64,
    open: Vec<FileChange>,
    /// Clients waiting for the result of a direct change, by id.
    waiting: HashMap<u64, Sender<FileResult>>,
    observer: Option<FileObserver>,
}

/// The changes of agents waiting for the app, shared between the server
/// and the shell.
#[derive(Clone, Default)]
pub struct FileChanges {
    inner: Arc<Mutex<Inner>>,
}

impl fmt::Debug for FileChanges {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FileChanges")
            .field("open", &self.list())
            .finish_non_exhaustive()
    }
}

impl FileChanges {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Hears every change of the list, replacing an earlier observer.
    pub fn set_observer(&self, observer: FileObserver) {
        self.lock().observer = Some(observer);
    }

    /// Puts a change of `client` into the list and returns its id. For a
    /// `direct` change also the receiver of its result.
    #[must_use]
    pub fn propose(
        &self,
        client: &str,
        kind: FileChangeKind,
        direct: bool,
    ) -> (u64, Option<Receiver<FileResult>>) {
        let mut inner = self.lock();
        inner.next += 1;
        let id = inner.next;
        inner.open.push(FileChange {
            id,
            client: client.to_owned(),
            kind,
            direct,
        });
        let receiver = direct.then(|| {
            let (sender, receiver) = mpsc::channel();
            inner.waiting.insert(id, sender);
            receiver
        });
        Self::notify(inner);
        (id, receiver)
    }

    /// The open changes, oldest first.
    #[must_use]
    pub fn list(&self) -> Vec<FileChange> {
        self.lock().open.clone()
    }

    /// Takes the change `id` out of the list to carry it out; `None` if it
    /// is gone. Only one caller gets it.
    #[must_use]
    pub fn take(&self, id: u64) -> Option<FileChange> {
        let mut inner = self.lock();
        let index = inner.open.iter().position(|change| change.id == id)?;
        let change = inner.open.remove(index);
        Self::notify(inner);
        Some(change)
    }

    /// Hands the result of the change `id` to the client waiting for it;
    /// nothing if none waits (a suggestion, or its time ran out).
    pub fn finish(&self, id: u64, result: FileResult) {
        let sender = self.lock().waiting.remove(&id);
        if let Some(sender) = sender {
            // The client may have given up meanwhile.
            let _ = sender.send(result);
        }
    }

    /// Drops the change `id` without carrying it out; a waiting client
    /// learns [`REJECTED`]. `false` if it is gone.
    pub fn reject(&self, id: u64) -> bool {
        let mut inner = self.lock();
        let Some(index) = inner.open.iter().position(|change| change.id == id) else {
            return false;
        };
        inner.open.remove(index);
        if let Some(sender) = inner.waiting.remove(&id) {
            let _ = sender.send(Err(REJECTED.to_owned()));
        }
        Self::notify(inner);
        true
    }

    /// Drops every change, e.g. when the folder is closed; clients waiting
    /// for one of them learn [`FOLDER_CLOSED`]. A change the app took
    /// already keeps its client, who gets the result of [`Self::finish`].
    pub fn clear(&self) {
        let mut inner = self.lock();
        let had = !inner.open.is_empty();
        let dropped: Vec<u64> = inner.open.drain(..).map(|change| change.id).collect();
        for id in dropped {
            if let Some(sender) = inner.waiting.remove(&id) {
                let _ = sender.send(Err(FOLDER_CLOSED.to_owned()));
            }
        }
        if had {
            Self::notify(inner);
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Calls the observer after letting go of the lock, so it may read the
    /// list.
    fn notify(inner: std::sync::MutexGuard<'_, Inner>) {
        let observer = inner.observer.clone();
        drop(inner);
        if let Some(observer) = observer {
            observer();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{FOLDER_CLOSED, FileChangeKind, FileChanges, REJECTED};
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn create(name: &str) -> FileChangeKind {
        FileChangeKind::Create {
            path: PathBuf::from("/notizen").join(name),
            text: "# Plan\n".to_owned(),
        }
    }

    fn counted(files: &FileChanges) -> Arc<AtomicUsize> {
        let count = Arc::new(AtomicUsize::new(0));
        let seen = Arc::clone(&count);
        let reader = files.clone();
        files.set_observer(Arc::new(move || {
            // The observer may read the list.
            let _ = reader.list();
            seen.fetch_add(1, Ordering::SeqCst);
        }));
        count
    }

    #[test]
    fn suggestions_wait_in_the_list_until_taken_or_rejected() {
        let files = FileChanges::new();
        let count = counted(&files);
        let (first, waiting) = files.propose("claude", create("a.md"), false);
        assert!(waiting.is_none());
        let (second, _) = files.propose("codex", create("b.md"), false);
        assert_eq!((first, second), (1, 2));
        let list = files.list();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].client, "claude");
        assert!(!list[0].direct);

        let taken = files.take(first).expect("there");
        assert_eq!(taken.kind, create("a.md"));
        assert!(files.take(first).is_none(), "only once");
        assert!(files.reject(second));
        assert!(!files.reject(second));
        assert!(files.list().is_empty());
        // propose, propose, take, reject
        assert_eq!(count.load(Ordering::SeqCst), 4);
        // Nobody waits for a suggestion.
        files.finish(first, Ok("angelegt".to_owned()));
    }

    #[test]
    fn a_direct_change_answers_the_waiting_client() {
        let files = FileChanges::new();
        let (id, waiting) = files.propose("claude", create("a.md"), true);
        let waiting = waiting.expect("direct");
        let app = files.clone();
        std::thread::spawn(move || {
            let change = app.take(id).expect("there");
            assert!(change.direct);
            app.finish(change.id, Ok("Angelegt.".to_owned()));
        })
        .join()
        .expect("app");
        assert_eq!(waiting.recv(), Ok(Ok("Angelegt.".to_owned())));
    }

    #[test]
    fn rejecting_or_closing_answers_waiting_clients() {
        let files = FileChanges::new();
        let (first, one) = files.propose("claude", create("a.md"), true);
        let (_, two) = files.propose("claude", create("b.md"), true);
        let count = counted(&files);
        assert!(files.reject(first));
        assert_eq!(one.expect("direct").recv(), Ok(Err(REJECTED.to_owned())));
        files.clear();
        assert_eq!(
            two.expect("direct").recv(),
            Ok(Err(FOLDER_CLOSED.to_owned()))
        );
        assert!(files.list().is_empty());
        // Closing again with an empty list says nothing.
        files.clear();
        assert_eq!(count.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn a_taken_change_gets_its_result_also_after_closing() {
        let files = FileChanges::new();
        let (id, waiting) = files.propose("claude", create("a.md"), true);
        assert!(files.take(id).is_some());
        files.clear();
        files.finish(id, Ok("Umbenannt.".to_owned()));
        assert_eq!(
            waiting.expect("direct").recv(),
            Ok(Ok("Umbenannt.".to_owned()))
        );
    }
}
