//! Reading the folder into a tree and comparing two readings.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::ffi::OsStr;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError, RwLock};

use ignore::WalkBuilder;

use crate::links::fold;
use crate::{Changes, Entry, EntryKind, EntryMap, Inner, Workspace, WorkspaceError};

/// File name endings counted as Markdown, compared without case.
const MARKDOWN_EXTENSIONS: [&str; 5] = ["md", "markdown", "mdown", "mkd", "mkdn"];

/// One reading of the folder, with lookups prepared for the tree and
/// for quick open and search.
#[derive(Debug, Default)]
pub(crate) struct State {
    entries: EntryMap,
    /// Children per folder (root = empty path), folders first, natural order.
    children: HashMap<PathBuf, Vec<Entry>>,
    /// All Markdown files, sorted by path.
    markdown: Vec<PathBuf>,
    /// Files by folded name (`links::fold`): every file under its name,
    /// Markdown files also under the name without ending.
    names: HashMap<String, Vec<PathBuf>>,
}

impl State {
    pub(crate) fn new(entries: EntryMap) -> Self {
        let mut children: HashMap<PathBuf, Vec<Entry>> = HashMap::new();
        let mut markdown = Vec::new();
        let mut names: HashMap<String, Vec<PathBuf>> = HashMap::new();
        for (path, kind) in &entries {
            if *kind != EntryKind::Folder {
                if let Some(name) = path.file_name() {
                    let name = name.to_string_lossy();
                    names.entry(fold(&name)).or_default().push(path.clone());
                }
                if *kind == EntryKind::Markdown
                    && let Some(stem) = path.file_stem()
                {
                    names
                        .entry(fold(&stem.to_string_lossy()))
                        .or_default()
                        .push(path.clone());
                }
            }
            let parent = path.parent().map(Path::to_path_buf).unwrap_or_default();
            children.entry(parent).or_default().push(Entry {
                path: path.clone(),
                kind: *kind,
            });
            if *kind == EntryKind::Markdown {
                markdown.push(path.clone());
            }
        }
        for list in children.values_mut() {
            list.sort_by(compare_entries);
        }
        markdown.sort();
        Self {
            entries,
            children,
            markdown,
            names,
        }
    }

    /// Files whose name (or, for Markdown, name without ending) is `key`
    /// after [`fold`].
    pub(crate) fn named(&self, key: &str) -> &[PathBuf] {
        self.names.get(key).map_or(&[], Vec::as_slice)
    }

    pub(crate) fn markdown(&self) -> &[PathBuf] {
        &self.markdown
    }

    pub(crate) fn kind(&self, path: &Path) -> Option<EntryKind> {
        self.entries.get(path).copied()
    }

    /// All entries, keyed by path relative to the root.
    pub(crate) fn entries(&self) -> &EntryMap {
        &self.entries
    }
}

impl Workspace {
    /// Opens the folder at `root` and reads its tree.
    ///
    /// Hidden entries, entries excluded by `.gitignore` (inside a Git
    /// repository), `.ignore` or the global Git excludes are left out.
    /// Symlinks to files are taken as files, symlinks to folders are
    /// left out. Subfolders that cannot be read are skipped.
    ///
    /// # Errors
    ///
    /// [`WorkspaceError::NotAFolder`] if `root` does not exist or is not
    /// a folder, [`WorkspaceError::Read`] if it cannot be read.
    pub fn open(root: impl AsRef<Path>) -> Result<Self, WorkspaceError> {
        // Canonical, because the watcher reports canonical paths
        // (on macOS `/private/var` instead of `/var`).
        let root = fs::canonicalize(root.as_ref()).map_err(|e| match e.kind() {
            ErrorKind::NotFound | ErrorKind::NotADirectory => WorkspaceError::NotAFolder,
            _ => WorkspaceError::Read(e.to_string()),
        })?;
        if !root.is_dir() {
            return Err(WorkspaceError::NotAFolder);
        }
        let entries = scan(&root)?;
        Ok(Self {
            inner: Arc::new(Inner {
                root,
                state: RwLock::new(State::new(entries)),
                refreshing: Mutex::new(()),
                undo: Mutex::new(HashMap::new()),
                links: Mutex::new(None),
                tree_changes: std::sync::atomic::AtomicU64::new(0),
            }),
        })
    }

    /// Children of the folder `folder` (relative, root = empty path):
    /// folders first, then files, each in natural order (digit runs by
    /// value, otherwise without case). Unknown folder: empty list.
    #[must_use]
    pub fn children(&self, folder: &Path) -> Vec<Entry> {
        self.state()
            .children
            .get(folder)
            .cloned()
            .unwrap_or_default()
    }

    /// All Markdown files, relative to the root and sorted by path.
    #[must_use]
    pub fn markdown_files(&self) -> Vec<PathBuf> {
        self.state().markdown.clone()
    }

    /// Reads the folder anew and reports what was added and removed
    /// since the last reading. `modified` stays empty here.
    ///
    /// # Errors
    ///
    /// [`WorkspaceError::Read`] if the root cannot be read any more; the
    /// last reading stays in place then.
    pub fn refresh(&self) -> Result<Changes, WorkspaceError> {
        // One refresh at a time: otherwise an older scan finishing last
        // could replace a newer reading.
        let _refreshing = self
            .inner
            .refreshing
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let entries = scan(self.root())?;
        let new = State::new(entries);
        let mut state = self.state_mut();
        let mut changes = Changes {
            added: new
                .entries
                .keys()
                .filter(|path| !state.entries.contains_key(*path))
                .cloned()
                .collect(),
            removed: state
                .entries
                .keys()
                .filter(|path| !new.entries.contains_key(*path))
                .cloned()
                .collect(),
            modified: Vec::new(),
        };
        changes.added.sort();
        changes.removed.sort();
        *state = new;
        drop(state);
        self.index_tree_changes(&changes);
        Ok(changes)
    }
}

/// Reads all visible, not ignored entries below `root`.
fn scan(root: &Path) -> Result<EntryMap, WorkspaceError> {
    fs::read_dir(root).map_err(|e| WorkspaceError::Read(e.to_string()))?;
    let mut entries = EntryMap::new();
    let walker = WalkBuilder::new(root).follow_links(false).build();
    // Entries that cannot be read (e.g. a subfolder without permission)
    // come as errors and are skipped.
    for entry in walker.flatten() {
        if entry.depth() == 0 {
            continue;
        }
        let Some(file_type) = entry.file_type() else {
            continue;
        };
        let Ok(rel) = entry.path().strip_prefix(root) else {
            continue;
        };
        let kind = if file_type.is_dir() {
            // The walker yields the folder before failing to read it.
            if fs::read_dir(entry.path()).is_err() {
                continue;
            }
            EntryKind::Folder
        } else if file_type.is_symlink() {
            // Follow only to decide: a file is taken, a folder or a
            // broken link is left out.
            match fs::metadata(entry.path()) {
                Ok(meta) if meta.is_file() => file_kind(rel),
                _ => continue,
            }
        } else {
            file_kind(rel)
        };
        entries.insert(rel.to_path_buf(), kind);
    }
    Ok(entries)
}

fn file_kind(path: &Path) -> EntryKind {
    if is_markdown(path) {
        EntryKind::Markdown
    } else {
        EntryKind::Other
    }
}

/// `true` if the file name ends in one of the Markdown endings.
pub(crate) fn is_markdown(path: &Path) -> bool {
    path.extension().and_then(OsStr::to_str).is_some_and(|ext| {
        MARKDOWN_EXTENSIONS
            .iter()
            .any(|known| ext.eq_ignore_ascii_case(known))
    })
}

fn compare_entries(a: &Entry, b: &Entry) -> Ordering {
    let folder_first = (b.kind == EntryKind::Folder).cmp(&(a.kind == EntryKind::Folder));
    folder_first
        .then_with(|| natural_cmp(&file_name(&a.path), &file_name(&b.path)))
        .then_with(|| a.path.cmp(&b.path))
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Natural order: digit runs compare by value, everything else without case.
pub(crate) fn natural_cmp(a: &str, b: &str) -> Ordering {
    let mut a_chars = a.chars().peekable();
    let mut b_chars = b.chars().peekable();
    loop {
        match (a_chars.peek().copied(), b_chars.peek().copied()) {
            (None, None) => return a.cmp(b),
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let left = take_digits(&mut a_chars);
                let right = take_digits(&mut b_chars);
                let left_trimmed = left.trim_start_matches('0');
                let right_trimmed = right.trim_start_matches('0');
                let order = left_trimmed
                    .len()
                    .cmp(&right_trimmed.len())
                    .then_with(|| left_trimmed.cmp(right_trimmed));
                if order != Ordering::Equal {
                    return order;
                }
            }
            (Some(x), Some(y)) => {
                a_chars.next();
                b_chars.next();
                let order = x.to_lowercase().cmp(y.to_lowercase());
                if order != Ordering::Equal {
                    return order;
                }
            }
        }
    }
}

fn take_digits(chars: &mut std::iter::Peekable<std::str::Chars<'_>>) -> String {
    let mut digits = String::new();
    while let Some(c) = chars.peek().copied() {
        if !c.is_ascii_digit() {
            break;
        }
        digits.push(c);
        chars.next();
    }
    digits
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempDir;

    fn names(entries: &[Entry]) -> Vec<String> {
        entries.iter().map(|e| file_name(&e.path)).collect()
    }

    #[test]
    fn natural_order_by_value_and_without_case() {
        assert_eq!(natural_cmp("Kapitel 2", "Kapitel 10"), Ordering::Less);
        assert_eq!(natural_cmp("kapitel 10", "Kapitel 9"), Ordering::Greater);
        assert_eq!(natural_cmp("a", "B"), Ordering::Less);
        assert_ne!(natural_cmp("x007", "x7"), Ordering::Equal);
    }

    #[test]
    fn children_folders_first_in_natural_order() {
        let dir = TempDir::new("children");
        dir.write("Kapitel 10.md", "");
        dir.write("Kapitel 2.md", "");
        dir.write("bild.png", "");
        dir.write("Zeta/notiz.md", "");
        dir.write("alpha/notiz.md", "");

        let ws = Workspace::open(dir.path()).expect("open");
        let root = ws.children(Path::new(""));
        assert_eq!(
            names(&root),
            ["alpha", "Zeta", "bild.png", "Kapitel 2.md", "Kapitel 10.md"]
        );
        assert_eq!(root[0].kind, EntryKind::Folder);
        assert_eq!(root[2].kind, EntryKind::Other);
        assert_eq!(root[3].kind, EntryKind::Markdown);

        let alpha = ws.children(Path::new("alpha"));
        assert_eq!(alpha.len(), 1);
        assert_eq!(alpha[0].path, Path::new("alpha/notiz.md"));
        assert!(ws.children(Path::new("fehlt")).is_empty());
    }

    #[test]
    fn hidden_and_gitignored_entries_are_left_out() {
        let dir = TempDir::new("ignored");
        // .gitignore only applies inside a Git repository.
        fs::create_dir_all(dir.path().join(".git")).expect("git dir");
        dir.write(".gitignore", "build/\n*.tmp.md\n");
        dir.write(".versteckt/geheim.md", "");
        dir.write(".notiz.md", "");
        dir.write("build/ausgabe.md", "");
        dir.write("entwurf.tmp.md", "");
        dir.write("sichtbar.md", "");

        let ws = Workspace::open(dir.path()).expect("open");
        assert_eq!(ws.markdown_files(), [PathBuf::from("sichtbar.md")]);
        assert_eq!(names(&ws.children(Path::new(""))), ["sichtbar.md"]);
    }

    #[test]
    fn markdown_endings_without_case() {
        for name in ["a.md", "b.MD", "c.markdown", "d.mdown", "e.Mkd", "f.mkdn"] {
            assert!(is_markdown(Path::new(name)), "{name}");
        }
        for name in ["a.txt", "md", "a.md.bak"] {
            assert!(!is_markdown(Path::new(name)), "{name}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn symlink_to_folder_is_left_out_symlink_to_file_kept() {
        use std::os::unix::fs::symlink;
        let dir = TempDir::new("symlinks");
        dir.write("echt/notiz.md", "");
        symlink(dir.path().join("echt"), dir.path().join("verweis")).expect("dir link");
        symlink(dir.path().join("echt/notiz.md"), dir.path().join("kurz.md")).expect("file link");
        symlink(dir.path().join("fehlt.md"), dir.path().join("kaputt.md")).expect("broken");

        let ws = Workspace::open(dir.path()).expect("open");
        assert_eq!(names(&ws.children(Path::new(""))), ["echt", "kurz.md"]);
        assert_eq!(
            ws.markdown_files(),
            [PathBuf::from("echt/notiz.md"), PathBuf::from("kurz.md")]
        );
    }

    #[cfg(unix)]
    #[test]
    fn unreadable_subfolder_is_skipped() {
        use std::os::unix::fs::PermissionsExt;
        let dir = TempDir::new("unreadable");
        dir.write("privat/geheim.md", "");
        dir.write("offen.md", "");
        let privat = dir.path().join("privat");
        fs::set_permissions(&privat, fs::Permissions::from_mode(0o000)).expect("chmod");
        let readable = fs::read_dir(&privat).is_ok();
        let ws = Workspace::open(dir.path()).expect("open");
        fs::set_permissions(&privat, fs::Permissions::from_mode(0o755)).expect("chmod back");
        if readable {
            // Running with rights that ignore permissions (root).
            return;
        }
        assert_eq!(names(&ws.children(Path::new(""))), ["offen.md"]);
    }

    #[test]
    fn open_rejects_file_and_missing_path() {
        let dir = TempDir::new("not-folder");
        let file = dir.write("datei.md", "");
        assert_eq!(
            Workspace::open(&file).expect_err("file"),
            WorkspaceError::NotAFolder
        );
        assert_eq!(
            Workspace::open(dir.path().join("fehlt")).expect_err("missing"),
            WorkspaceError::NotAFolder
        );
    }

    #[test]
    fn root_is_canonical() {
        let dir = TempDir::new("canonical");
        let ws = Workspace::open(dir.path()).expect("open");
        assert_eq!(ws.root(), fs::canonicalize(dir.path()).expect("canonical"));
    }

    #[test]
    fn refresh_reports_added_and_removed() {
        let dir = TempDir::new("refresh");
        dir.write("alt.md", "");
        dir.write("bleibt.md", "");
        let ws = Workspace::open(dir.path()).expect("open");

        fs::rename(dir.path().join("alt.md"), dir.path().join("neu.md")).expect("rename");
        dir.write("ordner/drin.md", "");
        let changes = ws.refresh().expect("refresh");
        assert_eq!(
            changes.added,
            [
                PathBuf::from("neu.md"),
                PathBuf::from("ordner"),
                PathBuf::from("ordner/drin.md")
            ]
        );
        assert_eq!(changes.removed, [PathBuf::from("alt.md")]);
        assert!(changes.modified.is_empty());

        assert!(ws.refresh().expect("again").is_empty());
    }
}
