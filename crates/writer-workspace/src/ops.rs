//! Changing the tree: new files and folders, renaming, moving to the
//! trash. Paths are relative to the root; after each change the tree is
//! read anew, so the next call to `children` already shows it.

use std::fs::{self, OpenOptions};
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

use crate::{Workspace, WorkspaceError};

/// Name of a new file; taken names get a number (`Unbenannt 2.md`).
const NEW_FILE: (&str, &str) = ("Unbenannt", ".md");
/// Name of a new folder; taken names get a number (`Neuer Ordner 2`).
const NEW_FOLDER: (&str, &str) = ("Neuer Ordner", "");

/// Numbers tried before giving up on a free name.
const MAX_NUMBER: u32 = 10_000;

impl Workspace {
    /// Creates an empty Markdown file `Unbenannt.md` in `folder` (root =
    /// empty path). If the name is taken, `Unbenannt 2.md`, `Unbenannt
    /// 3.md` and so on. Returns the path of the new file.
    ///
    /// # Errors
    ///
    /// [`WorkspaceError::InvalidName`] if `folder` leaves the workspace or
    /// is hidden, [`WorkspaceError::NotAFolder`] if it is no folder,
    /// [`WorkspaceError::Write`] if the file cannot be created.
    pub fn new_file(&self, folder: &Path) -> Result<PathBuf, WorkspaceError> {
        self.create_numbered(folder, NEW_FILE, |path| {
            OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(path)
                .map(drop)
        })
    }

    /// Creates the Markdown file `path` (relative to the root) with
    /// `text`, missing folders above it too. Only Markdown, because the
    /// editor edits nothing else. Never replaces an entry. Returns `path`.
    ///
    /// # Errors
    ///
    /// [`WorkspaceError::InvalidName`] if `path` is the root, leaves the
    /// workspace, is hidden or does not end in `.md` or `.markdown`;
    /// [`WorkspaceError::Exists`] if the path is taken;
    /// [`WorkspaceError::Write`] if a folder or the file cannot be
    /// created.
    pub fn create_file(&self, path: &Path, text: &str) -> Result<PathBuf, WorkspaceError> {
        check_path(path, false)?;
        let markdown = path
            .extension()
            .map(|ext| ext.to_string_lossy().to_lowercase())
            .is_some_and(|ext| ext == "md" || ext == "markdown");
        if !markdown {
            return Err(WorkspaceError::InvalidName);
        }
        let full = self.root().join(path);
        if let Some(parent) = full.parent() {
            fs::create_dir_all(parent).map_err(|e| WorkspaceError::Write(e.to_string()))?;
        }
        let mut file = match OpenOptions::new().write(true).create_new(true).open(&full) {
            Ok(file) => file,
            Err(e) if e.kind() == ErrorKind::AlreadyExists => return Err(WorkspaceError::Exists),
            Err(e) => return Err(WorkspaceError::Write(e.to_string())),
        };
        let written = std::io::Write::write_all(&mut file, text.as_bytes());
        drop(file);
        if let Err(e) = written {
            // An empty or half written file would look like the agent's text.
            let _ = fs::remove_file(&full);
            return Err(WorkspaceError::Write(e.to_string()));
        }
        self.refresh_after_change();
        Ok(path.to_path_buf())
    }

    /// Creates a folder `Neuer Ordner` in `folder` (root = empty path).
    /// If the name is taken, `Neuer Ordner 2` and so on. Returns the path
    /// of the new folder.
    ///
    /// # Errors
    ///
    /// Like [`Workspace::new_file`].
    pub fn new_folder(&self, folder: &Path) -> Result<PathBuf, WorkspaceError> {
        self.create_numbered(folder, NEW_FOLDER, |path| fs::create_dir(path))
    }

    /// Gives the file or folder at `path` the name `new_name` in the same
    /// folder. Returns the new path. Never replaces an entry, also not one
    /// that appears while renaming. Changing only upper and lower case
    /// works also where the file system ignores case.
    ///
    /// # Errors
    ///
    /// [`WorkspaceError::InvalidName`] if `path` is the root, leaves the
    /// workspace or is hidden, or `new_name` is empty, `.`, `..`, starts
    /// with `.` or contains `/`; [`WorkspaceError::Exists`] if another
    /// entry has that name; [`WorkspaceError::Write`] if `path` does not
    /// exist or renaming fails.
    pub fn rename(&self, path: &Path, new_name: &str) -> Result<PathBuf, WorkspaceError> {
        let new_rel = self.rename_target(path, new_name)?;
        let source = self.root().join(path);
        if new_rel == path {
            return Ok(new_rel);
        }
        let target = self.root().join(&new_rel);
        match rename_exclusive(&source, &target) {
            Ok(()) => {}
            // Where case does not count, the "taken" target can be the
            // source itself in another case: then no entry has exactly the
            // new name. A link or a second name of the file must not be
            // replaced.
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                let old_name = path.file_name().map(|n| n.to_string_lossy().to_lowercase());
                let only_case = old_name.as_deref() == Some(new_name.to_lowercase().as_str());
                if !only_case || has_entry(source.parent(), new_name) {
                    return Err(WorkspaceError::Exists);
                }
                fs::rename(&source, &target).map_err(|e| WorkspaceError::Write(e.to_string()))?;
            }
            Err(e) => return Err(WorkspaceError::Write(e.to_string())),
        }
        self.refresh_after_change();
        Ok(new_rel)
    }

    /// The path `path` gets with the name `new_name`, checked like in
    /// [`Workspace::rename`] (without looking whether the name is taken).
    pub(crate) fn rename_target(
        &self,
        path: &Path,
        new_name: &str,
    ) -> Result<PathBuf, WorkspaceError> {
        check_path(path, false)?;
        check_name(new_name)?;
        fs::symlink_metadata(self.root().join(path))
            .map_err(|e| WorkspaceError::Write(e.to_string()))?;
        Ok(path.with_file_name(new_name))
    }

    /// [`WorkspaceError::Exists`] if renaming `path` to `new_rel` would
    /// meet another entry; changing only upper and lower case is fine.
    pub(crate) fn check_rename_free(
        &self,
        path: &Path,
        new_rel: &Path,
    ) -> Result<(), WorkspaceError> {
        let target = self.root().join(new_rel);
        if new_rel == path || fs::symlink_metadata(&target).is_err() {
            return Ok(());
        }
        let old_name = path.file_name().map(|n| n.to_string_lossy().to_lowercase());
        let new_name = new_rel
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let only_case = old_name.as_deref() == Some(new_name.to_lowercase().as_str());
        if only_case && !has_entry(target.parent(), &new_name) {
            Ok(())
        } else {
            Err(WorkspaceError::Exists)
        }
    }

    /// Checks moving the file or folder at `from` to `to` (both relative
    /// to the root) without moving it.
    ///
    /// # Errors
    ///
    /// [`WorkspaceError::InvalidName`] if a path is the root, leaves the
    /// workspace or is hidden, `to` lies below `from` or its folder is no
    /// folder of the tree; [`WorkspaceError::Exists`] if `to` is taken
    /// (also by an entry left out of the tree); [`WorkspaceError::Write`]
    /// if `from` does not exist.
    pub(crate) fn check_move(&self, from: &Path, to: &Path) -> Result<(), WorkspaceError> {
        check_path(from, false)?;
        check_path(to, false)?;
        fs::symlink_metadata(self.root().join(from))
            .map_err(|e| WorkspaceError::Write(e.to_string()))?;
        if to == from {
            return Ok(());
        }
        if to.starts_with(from) {
            return Err(WorkspaceError::InvalidName);
        }
        let parent = to.parent().unwrap_or(Path::new(""));
        if !parent.as_os_str().is_empty()
            && self.state().kind(parent) != Some(crate::EntryKind::Folder)
        {
            return Err(WorkspaceError::InvalidName);
        }
        if from.parent() == to.parent() {
            let name = to
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            return self.check_rename_free(from, &from.with_file_name(name));
        }
        if fs::symlink_metadata(self.root().join(to)).is_ok() {
            return Err(WorkspaceError::Exists);
        }
        Ok(())
    }

    /// Moves the file or folder at `from` to `to` (both relative to the
    /// root), in the same folder like [`Workspace::rename`]. Never
    /// replaces an entry. Returns `to`.
    ///
    /// # Errors
    ///
    /// Like `check_move`; [`WorkspaceError::Write`] if moving fails.
    pub(crate) fn move_entry(&self, from: &Path, to: &Path) -> Result<PathBuf, WorkspaceError> {
        self.check_move(from, to)?;
        if from.parent() == to.parent() {
            let name = to
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            return self.rename(from, &name);
        }
        match rename_exclusive(&self.root().join(from), &self.root().join(to)) {
            Ok(()) => {}
            Err(e) if e.kind() == ErrorKind::AlreadyExists => return Err(WorkspaceError::Exists),
            Err(e) => return Err(WorkspaceError::Write(e.to_string())),
        }
        self.refresh_after_change();
        Ok(to.to_path_buf())
    }

    /// Moves the file or folder at `path` to the trash of the system.
    ///
    /// # Errors
    ///
    /// [`WorkspaceError::InvalidName`] like [`Workspace::rename`],
    /// [`WorkspaceError::Write`] if `path` does not exist or cannot be
    /// moved to the trash.
    pub fn trash(&self, path: &Path) -> Result<(), WorkspaceError> {
        check_path(path, false)?;
        let full = self.root().join(path);
        fs::symlink_metadata(&full).map_err(|e| WorkspaceError::Write(e.to_string()))?;
        trash_context()
            .delete(&full)
            .map_err(|e| WorkspaceError::Write(e.to_string()))?;
        self.refresh_after_change();
        Ok(())
    }

    /// Tries `stem.ext`, `stem 2.ext`, ... in `folder` with `create`
    /// until one is free.
    fn create_numbered(
        &self,
        folder: &Path,
        (stem, ext): (&str, &str),
        create: impl Fn(&Path) -> std::io::Result<()>,
    ) -> Result<PathBuf, WorkspaceError> {
        check_path(folder, true)?;
        if !self.root().join(folder).is_dir() {
            return Err(WorkspaceError::NotAFolder);
        }
        for number in 1..=MAX_NUMBER {
            let name = if number == 1 {
                format!("{stem}{ext}")
            } else {
                format!("{stem} {number}{ext}")
            };
            let rel = folder.join(name);
            match create(&self.root().join(&rel)) {
                Ok(()) => {
                    self.refresh_after_change();
                    return Ok(rel);
                }
                Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
                Err(e) => return Err(WorkspaceError::Write(e.to_string())),
            }
        }
        Err(WorkspaceError::Exists)
    }

    /// Reads the tree anew after an own change. The change itself
    /// worked; if the root cannot be read now, the watcher or the next
    /// change brings the tree up to date.
    pub(crate) fn refresh_after_change(&self) {
        let _ = self.refresh();
    }
}

/// On macOS through the file manager of the system: asking the Finder
/// would need an extra permission and plays a sound.
fn trash_context() -> trash::TrashContext {
    #[allow(unused_mut)]
    let mut context = trash::TrashContext::default();
    #[cfg(target_os = "macos")]
    {
        use trash::macos::{DeleteMethod, TrashContextExtMacos};
        context.set_delete_method(DeleteMethod::NsFileManager);
    }
    context
}

/// Checks a path relative to the root: only plain, visible parts. The
/// empty path (the root) only if `root_allowed`.
fn check_path(path: &Path, root_allowed: bool) -> Result<(), WorkspaceError> {
    if path.as_os_str().is_empty() {
        return if root_allowed {
            Ok(())
        } else {
            Err(WorkspaceError::InvalidName)
        };
    }
    let plain = path.components().all(|part| match part {
        Component::Normal(name) => !name.to_string_lossy().starts_with('.'),
        _ => false,
    });
    if plain {
        Ok(())
    } else {
        Err(WorkspaceError::InvalidName)
    }
}

/// Renames `source` to `target` and never replaces an existing entry:
/// a taken `target` gives [`ErrorKind::AlreadyExists`]. On macOS and Linux
/// the system checks and renames in one step. Where the file system cannot
/// do that (e.g. SMB, exFAT) and on other systems, the target is checked
/// right before renaming; a file that appears in between is replaced there.
fn rename_exclusive(source: &Path, target: &Path) -> std::io::Result<()> {
    #[cfg(any(target_vendor = "apple", target_os = "linux"))]
    {
        use rustix::fs::{CWD, RenameFlags, renameat_with};
        use rustix::io::Errno;

        match renameat_with(CWD, source, CWD, target, RenameFlags::NOREPLACE) {
            Ok(()) => return Ok(()),
            Err(e)
                if [Errno::NOTSUP, Errno::OPNOTSUPP, Errno::INVAL, Errno::NOSYS].contains(&e) => {}
            Err(e) => return Err(std::io::Error::from(e)),
        }
    }
    rename_checked(source, target)
}

/// Fallback of [`rename_exclusive`]: check, then rename.
fn rename_checked(source: &Path, target: &Path) -> std::io::Result<()> {
    if fs::symlink_metadata(target).is_ok() {
        return Err(ErrorKind::AlreadyExists.into());
    }
    fs::rename(source, target)
}

/// `true` if `folder` holds an entry named exactly `name` (also where the
/// file system ignores case), or if the folder cannot be read.
fn has_entry(folder: Option<&Path>, name: &str) -> bool {
    let Some(folder) = folder else { return true };
    match fs::read_dir(folder) {
        Ok(entries) => entries
            .flatten()
            .any(|entry| entry.file_name().to_string_lossy() == name),
        Err(_) => true,
    }
}

/// Checks a new name for a file or folder.
fn check_name(name: &str) -> Result<(), WorkspaceError> {
    let invalid = name.trim().is_empty()
        || name.starts_with('.')
        || name.contains('/')
        || name.contains('\0');
    if invalid {
        Err(WorkspaceError::InvalidName)
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::EntryKind;
    use crate::test_support::TempDir;

    fn open(dir: &TempDir) -> Workspace {
        Workspace::open(dir.path()).expect("open")
    }

    #[test]
    fn new_file_is_empty_and_numbered_when_taken() {
        let dir = TempDir::new("ops-new-file");
        dir.write("Unbenannt.md", "da");
        let ws = open(&dir);
        let first = ws.new_file(Path::new("")).expect("new");
        assert_eq!(first, Path::new("Unbenannt 2.md"));
        let second = ws.new_file(Path::new("")).expect("new");
        assert_eq!(second, Path::new("Unbenannt 3.md"));
        assert_eq!(fs::read(dir.path().join(&first)).expect("read"), b"");
        // The tree knows the file already.
        assert!(ws.markdown_files().contains(&first));
    }

    #[test]
    fn create_file_writes_text_and_missing_folders() {
        let dir = TempDir::new("ops-create-file");
        dir.write("a.md", "da");
        let ws = open(&dir);
        let path = ws
            .create_file(Path::new("Notizen/Plan/Plan.MD"), "# Plan\n")
            .expect("create");
        assert_eq!(path, Path::new("Notizen/Plan/Plan.MD"));
        assert_eq!(
            fs::read_to_string(dir.path().join(&path)).expect("read"),
            "# Plan\n"
        );
        assert!(ws.markdown_files().contains(&path));
        assert_eq!(
            ws.create_file(Path::new("b.markdown"), ""),
            Ok(PathBuf::from("b.markdown"))
        );
    }

    #[test]
    fn create_file_refuses_taken_hidden_and_other_names() {
        let dir = TempDir::new("ops-create-refused");
        dir.write("a.md", "da");
        let ws = open(&dir);
        assert_eq!(
            ws.create_file(Path::new("a.md"), "neu"),
            Err(WorkspaceError::Exists)
        );
        assert_eq!(
            fs::read_to_string(dir.path().join("a.md")).expect("read"),
            "da"
        );
        for bad in ["", "b.txt", "b", ".versteckt/b.md", "../b.md", "/b.md"] {
            assert_eq!(
                ws.create_file(Path::new(bad), "x"),
                Err(WorkspaceError::InvalidName),
                "{bad}"
            );
        }
    }

    #[test]
    fn new_file_in_subfolder() {
        let dir = TempDir::new("ops-new-sub");
        dir.write("Notizen/a.md", "");
        let ws = open(&dir);
        let path = ws.new_file(Path::new("Notizen")).expect("new");
        assert_eq!(path, Path::new("Notizen/Unbenannt.md"));
        assert_eq!(
            ws.new_file(Path::new("fehlt")),
            Err(WorkspaceError::NotAFolder)
        );
        assert_eq!(
            ws.new_file(Path::new("Notizen/a.md")),
            Err(WorkspaceError::NotAFolder)
        );
    }

    #[test]
    fn new_folder_is_numbered_when_taken() {
        let dir = TempDir::new("ops-new-folder");
        let ws = open(&dir);
        assert_eq!(
            ws.new_folder(Path::new("")).expect("new"),
            Path::new("Neuer Ordner")
        );
        assert_eq!(
            ws.new_folder(Path::new("")).expect("new"),
            Path::new("Neuer Ordner 2")
        );
        let root = ws.children(Path::new(""));
        assert!(root.iter().all(|e| e.kind == EntryKind::Folder));
        assert_eq!(root.len(), 2);
    }

    #[test]
    fn rename_in_same_folder() {
        let dir = TempDir::new("ops-rename");
        dir.write("Notizen/alt.md", "Text");
        let ws = open(&dir);
        let new = ws
            .rename(Path::new("Notizen/alt.md"), "neu.md")
            .expect("rename");
        assert_eq!(new, Path::new("Notizen/neu.md"));
        assert_eq!(
            fs::read_to_string(dir.path().join("Notizen/neu.md")).expect("read"),
            "Text"
        );
        assert!(!dir.path().join("Notizen/alt.md").exists());
        assert_eq!(ws.markdown_files(), [PathBuf::from("Notizen/neu.md")]);
    }

    #[test]
    fn rename_folder() {
        let dir = TempDir::new("ops-rename-folder");
        dir.write("alt/a.md", "");
        let ws = open(&dir);
        assert_eq!(
            ws.rename(Path::new("alt"), "neu").expect("rename"),
            Path::new("neu")
        );
        assert_eq!(ws.markdown_files(), [PathBuf::from("neu/a.md")]);
    }

    #[test]
    fn rename_onto_existing_entry_fails() {
        let dir = TempDir::new("ops-rename-exists");
        dir.write("a.md", "a");
        dir.write("b.md", "b");
        let ws = open(&dir);
        assert_eq!(
            ws.rename(Path::new("a.md"), "b.md"),
            Err(WorkspaceError::Exists)
        );
        assert_eq!(
            fs::read_to_string(dir.path().join("b.md")).expect("read"),
            "b"
        );
    }

    #[test]
    fn rename_exclusive_never_replaces() {
        let dir = TempDir::new("ops-rename-exclusive");
        dir.write("a.md", "a");
        dir.write("b.md", "b");
        let err = rename_exclusive(&dir.path().join("a.md"), &dir.path().join("b.md"))
            .expect_err("target is taken");
        assert_eq!(err.kind(), ErrorKind::AlreadyExists);
        assert_eq!(
            fs::read_to_string(dir.path().join("a.md")).expect("read"),
            "a"
        );
        assert_eq!(
            fs::read_to_string(dir.path().join("b.md")).expect("read"),
            "b"
        );
        let err = rename_checked(&dir.path().join("a.md"), &dir.path().join("b.md"))
            .expect_err("target is taken");
        assert_eq!(err.kind(), ErrorKind::AlreadyExists);
        assert_eq!(
            fs::read_to_string(dir.path().join("b.md")).expect("read"),
            "b"
        );
    }

    #[test]
    fn rename_folder_onto_empty_folder_fails() {
        let dir = TempDir::new("ops-rename-folder-exists");
        dir.write("alt/a.md", "");
        fs::create_dir(dir.path().join("neu")).expect("dir");
        let ws = open(&dir);
        assert_eq!(
            ws.rename(Path::new("alt"), "neu"),
            Err(WorkspaceError::Exists)
        );
        assert!(dir.path().join("alt/a.md").exists());
    }

    #[test]
    fn rename_only_case() {
        let dir = TempDir::new("ops-rename-case");
        dir.write("kapitel.md", "x");
        let ws = open(&dir);
        assert_eq!(
            ws.rename(Path::new("kapitel.md"), "Kapitel.md")
                .expect("rename"),
            Path::new("Kapitel.md")
        );
        assert_eq!(ws.markdown_files(), [PathBuf::from("Kapitel.md")]);
    }

    #[cfg(unix)]
    #[test]
    fn rename_onto_link_or_second_name_fails() {
        let dir = TempDir::new("ops-rename-link");
        dir.write("README.md", "echt");
        std::os::unix::fs::symlink("README.md", dir.path().join("index.md")).expect("symlink");
        fs::hard_link(dir.path().join("README.md"), dir.path().join("zweit.md"))
            .expect("hard link");
        let ws = open(&dir);
        assert_eq!(
            ws.rename(Path::new("index.md"), "README.md"),
            Err(WorkspaceError::Exists)
        );
        assert_eq!(
            ws.rename(Path::new("zweit.md"), "README.md"),
            Err(WorkspaceError::Exists)
        );
        assert_eq!(
            fs::read_to_string(dir.path().join("README.md")).expect("read"),
            "echt"
        );
        assert!(
            !fs::symlink_metadata(dir.path().join("README.md"))
                .expect("meta")
                .is_symlink()
        );
    }

    #[test]
    fn rename_to_same_name_changes_nothing() {
        let dir = TempDir::new("ops-rename-same");
        dir.write("a.md", "x");
        let ws = open(&dir);
        assert_eq!(
            ws.rename(Path::new("a.md"), "a.md").expect("rename"),
            Path::new("a.md")
        );
    }

    #[test]
    fn rename_missing_entry_fails() {
        let dir = TempDir::new("ops-rename-missing");
        let ws = open(&dir);
        assert!(matches!(
            ws.rename(Path::new("fehlt.md"), "b.md"),
            Err(WorkspaceError::Write(_))
        ));
    }

    #[test]
    fn invalid_names_and_paths_are_refused() {
        let dir = TempDir::new("ops-invalid");
        dir.write("a.md", "");
        let ws = open(&dir);
        for name in ["", " ", ".", "..", ".versteckt.md", "x/y.md"] {
            assert_eq!(
                ws.rename(Path::new("a.md"), name),
                Err(WorkspaceError::InvalidName),
                "{name:?}"
            );
        }
        for path in ["", ".", "..", "../a.md", "/a.md", ".git/a.md", "x/../a.md"] {
            assert_eq!(
                ws.rename(Path::new(path), "b.md"),
                Err(WorkspaceError::InvalidName),
                "{path:?}"
            );
            assert_eq!(
                ws.trash(Path::new(path)),
                Err(WorkspaceError::InvalidName),
                "{path:?}"
            );
        }
        for folder in ["..", "/tmp", ".git"] {
            assert_eq!(
                ws.new_file(Path::new(folder)),
                Err(WorkspaceError::InvalidName),
                "{folder:?}"
            );
            assert_eq!(
                ws.new_folder(Path::new(folder)),
                Err(WorkspaceError::InvalidName),
                "{folder:?}"
            );
        }
        assert!(dir.path().join("a.md").exists());
    }

    #[test]
    fn trash_missing_entry_fails() {
        let dir = TempDir::new("ops-trash-missing");
        let ws = open(&dir);
        assert!(matches!(
            ws.trash(Path::new("fehlt.md")),
            Err(WorkspaceError::Write(_))
        ));
    }

    /// Moves a real file to the trash of the system, so not run by default.
    #[test]
    #[ignore = "legt eine Datei in den Papierkorb des Systems"]
    fn trash_moves_file_away() {
        let dir = TempDir::new("ops-trash");
        dir.write("weg.md", "");
        let ws = open(&dir);
        ws.trash(Path::new("weg.md")).expect("trash");
        assert!(!dir.path().join("weg.md").exists());
        assert!(ws.markdown_files().is_empty());
    }
}
