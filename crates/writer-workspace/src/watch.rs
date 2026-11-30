//! Watching the folder: changes on disk are bundled and reported as
//! [`Changes`], the tree is kept up to date on the way.

use std::fmt;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use notify_debouncer_full::notify::Event;
use notify_debouncer_full::notify::event::{EventKind, ModifyKind};
use notify_debouncer_full::notify::{RecommendedWatcher, RecursiveMode};
use notify_debouncer_full::{DebounceEventResult, Debouncer, RecommendedCache, new_debouncer};

use crate::tree::is_markdown;
use crate::{Changes, EntryKind, Workspace, WorkspaceError};

/// Events within this time are reported together.
const DEBOUNCE: Duration = Duration::from_millis(200);

/// Hidden files whose change can alter what is ignored.
const IGNORE_FILES: [&str; 2] = [".gitignore", ".ignore"];

/// A running watcher. Watching ends when it is dropped: from then on
/// the tree is not changed and `listener` is not called any more. A call
/// already running when the watcher is dropped still finishes.
pub struct Watch {
    stopped: Arc<AtomicBool>,
    _debouncer: Debouncer<RecommendedWatcher, RecommendedCache>,
}

impl Drop for Watch {
    fn drop(&mut self) {
        // The debouncer's own drop only flags its thread to stop and may
        // still deliver a pending bundle; this flag holds that back.
        self.stopped.store(true, Ordering::SeqCst);
    }
}

impl fmt::Debug for Watch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Watch").finish_non_exhaustive()
    }
}

impl Workspace {
    /// Watches the folder and its subfolders. After each bundle of
    /// changes (200 ms quiet time) the tree is read anew and `listener`
    /// gets what changed, but only if something did.
    ///
    /// Changes below hidden entries (such as `.git/`) are not counted,
    /// except to `.gitignore` and `.ignore`, nor is opening or reading a
    /// file. `modified` lists Markdown files whose content was touched and
    /// that existed before and after the bundle.
    ///
    /// `listener` runs on the watcher's thread.
    ///
    /// # Errors
    ///
    /// [`WorkspaceError::Watch`] if the folder cannot be watched.
    pub fn watch(
        &self,
        listener: impl Fn(Changes) + Send + 'static,
    ) -> Result<Watch, WorkspaceError> {
        let workspace = self.clone();
        let stopped = Arc::new(AtomicBool::new(false));
        let handler_stopped = Arc::clone(&stopped);
        let mut debouncer = new_debouncer(DEBOUNCE, None, move |result: DebounceEventResult| {
            if handler_stopped.load(Ordering::SeqCst) {
                return;
            }
            let candidates = match result {
                Ok(events) => match triage(workspace.root(), events.iter().map(|e| &e.event)) {
                    Some(candidates) => candidates,
                    None => return,
                },
                // Lost events: read anew to be safe, links included.
                Err(_) => {
                    workspace.forget_link_index();
                    Vec::new()
                }
            };
            if let Some(changes) = workspace.apply(candidates)
                && !handler_stopped.load(Ordering::SeqCst)
            {
                listener(changes);
            }
        })
        .map_err(|e| WorkspaceError::Watch(e.to_string()))?;
        debouncer
            .watch(self.root(), RecursiveMode::Recursive)
            .map_err(|e| WorkspaceError::Watch(e.to_string()))?;
        Ok(Watch {
            stopped,
            _debouncer: debouncer,
        })
    }

    /// Reads the tree anew; `candidates` are Markdown paths touched by
    /// events. Returns the changes, `None` if there are none.
    fn apply(&self, mut candidates: Vec<PathBuf>) -> Option<Changes> {
        candidates.sort();
        candidates.dedup();
        let existed: Vec<PathBuf> = {
            let state = self.state();
            candidates
                .into_iter()
                .filter(|path| state.kind(path) == Some(EntryKind::Markdown))
                .collect()
        };
        // Without a readable root there is nothing to report; the last
        // reading stays.
        let mut changes = self.refresh().ok()?;
        let state = self.state();
        changes.modified = existed
            .into_iter()
            .filter(|path| state.kind(path) == Some(EntryKind::Markdown))
            .collect();
        drop(state);
        self.index_modified(&changes.modified);
        (!changes.is_empty()).then_some(changes)
    }
}

/// Decides whether a bundle of events calls for reading the tree anew.
/// `None`: nothing counts. Otherwise the Markdown paths (relative to
/// `root`) whose content may have changed.
fn triage<'a>(root: &Path, events: impl IntoIterator<Item = &'a Event>) -> Option<Vec<PathBuf>> {
    let mut counted = false;
    let mut candidates = Vec::new();
    for event in events {
        // Opening and reading (also by our own scan and search) changes
        // nothing.
        if matches!(event.kind, EventKind::Access(_)) {
            continue;
        }
        // Permissions, times and extended attributes can change the
        // tree, but not the content.
        let content = !matches!(event.kind, EventKind::Modify(ModifyKind::Metadata(_)));
        if event.need_rescan() || event.paths.is_empty() {
            counted = true;
        }
        for path in &event.paths {
            let Ok(rel) = path.strip_prefix(root) else {
                continue;
            };
            if is_hidden(rel) {
                continue;
            }
            counted = true;
            if content && is_markdown(rel) {
                candidates.push(rel.to_path_buf());
            }
        }
    }
    counted.then_some(candidates)
}

/// `true` if a part of `rel` is hidden, apart from a final `.gitignore`
/// or `.ignore`.
fn is_hidden(rel: &Path) -> bool {
    let parts: Vec<_> = rel.components().collect();
    parts.iter().enumerate().any(|(index, part)| {
        let Component::Normal(name) = part else {
            return false;
        };
        let name = name.to_string_lossy();
        if !name.starts_with('.') {
            return false;
        }
        let last = index + 1 == parts.len();
        !(last && IGNORE_FILES.contains(&name.as_ref()))
    })
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::mpsc;
    use std::time::Instant;

    use super::*;
    use crate::test_support::TempDir;

    const WAIT: Duration = Duration::from_secs(5);

    /// Collects changes until `done` holds for all received so far.
    fn wait_for(receiver: &mpsc::Receiver<Changes>, done: impl Fn(&Changes) -> bool) -> Changes {
        let deadline = Instant::now() + WAIT;
        let mut all = Changes::default();
        while !done(&all) {
            let left = deadline.saturating_duration_since(Instant::now());
            let Ok(changes) = receiver.recv_timeout(left) else {
                panic!("no matching changes within {WAIT:?}, got {all:?}");
            };
            all.added.extend(changes.added);
            all.removed.extend(changes.removed);
            all.modified.extend(changes.modified);
        }
        all
    }

    fn start(dir: &TempDir) -> (Workspace, Watch, mpsc::Receiver<Changes>) {
        let ws = Workspace::open(dir.path()).expect("open");
        let (sender, receiver) = mpsc::channel();
        let watch = ws
            .watch(move |changes| {
                let _ = sender.send(changes);
            })
            .expect("watch");
        // Let the watcher settle before changing files.
        std::thread::sleep(Duration::from_millis(300));
        (ws, watch, receiver)
    }

    #[test]
    fn reports_new_file() {
        let dir = TempDir::new("watch-new");
        dir.write("da.md", "");
        let (ws, _watch, receiver) = start(&dir);
        dir.write("neu.md", "# Neu\n");
        wait_for(&receiver, |c| c.added.contains(&PathBuf::from("neu.md")));
        assert!(ws.markdown_files().contains(&PathBuf::from("neu.md")));
    }

    #[test]
    fn reports_removed_file() {
        let dir = TempDir::new("watch-removed");
        dir.write("weg.md", "");
        let (ws, _watch, receiver) = start(&dir);
        fs::remove_file(dir.path().join("weg.md")).expect("remove");
        wait_for(&receiver, |c| c.removed.contains(&PathBuf::from("weg.md")));
        assert!(ws.markdown_files().is_empty());
    }

    #[test]
    fn reports_rename_as_removed_and_added() {
        let dir = TempDir::new("watch-rename");
        dir.write("alt.md", "");
        let (_ws, _watch, receiver) = start(&dir);
        fs::rename(dir.path().join("alt.md"), dir.path().join("neu.md")).expect("rename");
        wait_for(&receiver, |c| {
            c.removed.contains(&PathBuf::from("alt.md"))
                && c.added.contains(&PathBuf::from("neu.md"))
        });
    }

    #[test]
    fn reports_modified_markdown() {
        let dir = TempDir::new("watch-modified");
        dir.write("text.md", "alt\n");
        let (_ws, _watch, receiver) = start(&dir);
        dir.write("text.md", "neu und länger\n");
        wait_for(&receiver, |c| {
            c.modified.contains(&PathBuf::from("text.md"))
        });
    }

    #[test]
    fn no_reports_after_drop() {
        let dir = TempDir::new("watch-drop");
        let (ws, watch, receiver) = start(&dir);
        drop(watch);
        dir.write("spaeter.md", "");
        assert!(receiver.recv_timeout(Duration::from_secs(1)).is_err());
        assert!(ws.markdown_files().is_empty());
    }

    #[test]
    fn triage_skips_access_and_metadata_only_for_content() {
        use notify_debouncer_full::notify::event::{AccessKind, DataChange, MetadataKind};
        let root = Path::new("/w");
        let event = |kind, path: &str| Event::new(kind).add_path(PathBuf::from(path));

        let access = event(EventKind::Access(AccessKind::Any), "/w/a.md");
        assert_eq!(triage(root, [&access]), None);

        let metadata = event(
            EventKind::Modify(ModifyKind::Metadata(MetadataKind::Any)),
            "/w/a.md",
        );
        assert_eq!(triage(root, [&metadata]), Some(Vec::new()));

        let data = event(
            EventKind::Modify(ModifyKind::Data(DataChange::Any)),
            "/w/a.md",
        );
        assert_eq!(triage(root, [&data]), Some(vec![PathBuf::from("a.md")]));

        let hidden = event(EventKind::Modify(ModifyKind::Any), "/w/.git/index");
        assert_eq!(triage(root, [&hidden]), None);

        let ignore = event(EventKind::Modify(ModifyKind::Any), "/w/.gitignore");
        assert_eq!(triage(root, [&ignore]), Some(Vec::new()));
    }

    #[test]
    fn gitignore_change_is_read_anew() {
        let dir = TempDir::new("watch-gitignore");
        fs::create_dir_all(dir.path().join(".git")).expect("git dir");
        dir.write(".gitignore", "");
        dir.write("entwurf.md", "");
        let (ws, _watch, receiver) = start(&dir);
        dir.write(".gitignore", "entwurf.md\n");
        wait_for(&receiver, |c| {
            c.removed.contains(&PathBuf::from("entwurf.md"))
        });
        assert!(ws.markdown_files().is_empty());
    }

    #[test]
    fn hidden_parts_do_not_count_except_ignore_files() {
        assert!(is_hidden(Path::new(".git/index")));
        assert!(is_hidden(Path::new("a/.versteckt.md")));
        assert!(!is_hidden(Path::new(".gitignore")));
        assert!(!is_hidden(Path::new("a/.ignore")));
        assert!(is_hidden(Path::new(".git/.gitignore")));
        assert!(!is_hidden(Path::new("a/b.md")));
    }
}
