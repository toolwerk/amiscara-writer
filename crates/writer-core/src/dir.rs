//! A folder opened once, without following a link, and worked in by name from then on.
//!
//! Checking a path and then using it again leaves a gap: another program can swap a
//! folder or a file for a link, a pipe or a very large file in between. An [`OpenDir`]
//! closes that gap on macOS and Linux. The folder is opened part by part with no link
//! followed, and every later step (reading, listing, replacing, renaming) names its
//! file relative to the open folder; a file is opened without following a link and
//! checked at the open file. A folder renamed or replaced meanwhile is not left: the
//! steps go on in the folder that was opened. Other systems lack the calls for that;
//! there an [`OpenDir`] keeps the path, checks each name right before it is used and
//! narrows the gap without closing it.

use std::io;
use std::path::{Path, PathBuf};

use crate::open::OpenRefusal;

/// What lies at a name in an [`OpenDir`], without following a link.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DirEntryKind {
    /// An ordinary file.
    File,
    /// A folder.
    Folder,
    /// A link, whatever it points to.
    Link,
    /// A pipe, a device or anything else.
    Other,
}

/// Why [`OpenDir::replace`] wrote nothing.
#[derive(Debug)]
pub enum ReplaceError {
    /// The file holds something else than expected.
    Changed,
    /// The file is a link, no ordinary file or cannot be opened.
    Refused(OpenRefusal),
    /// Writing failed; the file is as before.
    Write(io::Error),
}

/// A folder opened without following a link; see the module.
#[derive(Debug)]
pub struct OpenDir {
    #[cfg(any(target_vendor = "apple", target_os = "linux"))]
    fd: std::os::fd::OwnedFd,
    /// Where the folder was opened, for messages and for other systems.
    path: PathBuf,
}

/// Whether `name` is a single plain name of an entry: not empty, no `.` or `..`, no
/// separator, no NUL.
fn plain(name: &str) -> bool {
    !name.is_empty() && name != "." && name != ".." && !name.contains(['/', '\\', '\0'])
}

impl OpenDir {
    /// Opens the folder at `relative` below `root`. `root` itself may be a link;
    /// `relative` must consist of normal parts only (empty means `root`), none of them a
    /// link.
    ///
    /// # Errors
    ///
    /// [`OpenRefusal::Link`] for a link on the way, [`OpenRefusal::NotPlainFile`] for a
    /// part that is no folder or a path that leaves `root`, else
    /// [`OpenRefusal::Unreadable`].
    pub fn below(root: &Path, relative: &Path) -> Result<Self, OpenRefusal> {
        let mut parts = Vec::new();
        for part in relative.components() {
            let std::path::Component::Normal(part) = part else {
                return Err(OpenRefusal::NotPlainFile);
            };
            parts.push(part.to_str().ok_or(OpenRefusal::NotPlainFile)?);
        }
        let mut dir = Self::root(root)?;
        for part in parts {
            dir = dir.folder(part)?;
        }
        Ok(dir)
    }

    /// The path the folder was opened at, for messages. After a swap it may lead
    /// elsewhere; never use it for reading or writing.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Opens the folder `name` in this one, without following a link.
    ///
    /// # Errors
    ///
    /// As [`OpenDir::below`].
    pub fn folder(&self, name: &str) -> Result<Self, OpenRefusal> {
        if !plain(name) {
            return Err(OpenRefusal::NotPlainFile);
        }
        Self {
            #[cfg(any(target_vendor = "apple", target_os = "linux"))]
            fd: unix::open_folder(&self.fd, name)?,
            path: self.path.join(name),
        }
        .checked(false)
    }

    /// Reads the ordinary file `name` of this folder, at most `limit` bytes. A pipe is
    /// refused without waiting for someone to write into it.
    ///
    /// # Errors
    ///
    /// [`OpenRefusal::Link`] for a link, [`OpenRefusal::NotPlainFile`] for anything that
    /// is no ordinary file, [`OpenRefusal::TooLarge`] above `limit`, else
    /// [`OpenRefusal::Unreadable`].
    pub fn read(&self, name: &str, limit: u64) -> Result<Vec<u8>, OpenRefusal> {
        use std::io::Read as _;

        let file = self.open_file(name, false)?;
        let mut bytes = Vec::new();
        // One byte more than allowed, so the size cannot change between check and read.
        file.take(limit.saturating_add(1))
            .read_to_end(&mut bytes)
            .map_err(OpenRefusal::Unreadable)?;
        if bytes.len() as u64 > limit {
            return Err(OpenRefusal::TooLarge);
        }
        Ok(bytes)
    }

    /// The names in this folder with what lies there, in no particular order; names that
    /// are no valid UTF-8 are left out.
    ///
    /// # Errors
    ///
    /// The error of the system if the folder cannot be listed.
    pub fn entries(&self) -> io::Result<Vec<(String, DirEntryKind)>> {
        #[cfg(any(target_vendor = "apple", target_os = "linux"))]
        {
            unix::entries(&self.fd)
        }
        #[cfg(not(any(target_vendor = "apple", target_os = "linux")))]
        {
            let mut list = Vec::new();
            for item in std::fs::read_dir(&self.path)? {
                let item = item?;
                let Ok(name) = item.file_name().into_string() else {
                    continue;
                };
                list.push((name, kind_of(item.file_type()?)));
            }
            Ok(list)
        }
    }

    /// What lies at `name` in this folder, without following a link; `None` if nothing.
    ///
    /// # Errors
    ///
    /// The error of the system, also for a name that is no plain name.
    pub fn kind(&self, name: &str) -> io::Result<Option<DirEntryKind>> {
        if !plain(name) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        #[cfg(any(target_vendor = "apple", target_os = "linux"))]
        {
            unix::kind(&self.fd, name)
        }
        #[cfg(not(any(target_vendor = "apple", target_os = "linux")))]
        {
            match std::fs::symlink_metadata(self.path.join(name)) {
                Ok(meta) => Ok(Some(kind_of(meta.file_type()))),
                Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
                Err(e) => Err(e),
            }
        }
    }

    /// Replaces the ordinary file `name` with `bytes`, if what it holds now passes
    /// `unchanged` (read up to `limit` bytes; a larger file counts as changed). The new
    /// text goes to a temporary file `.<name>.<random>.amiscara-tmp` in this folder that
    /// takes the place of the file in one step; rights, owner where allowed and extended
    /// attributes stay. A link at `name` is refused and, on macOS and Linux, its target
    /// never written. Where no file can be created in the folder, the file is written in
    /// place: not in one step, a failure midway (disk full) can cut it short.
    ///
    /// Left open: another program that writes into the file between the comparison and
    /// the replacement loses its change. On other systems a link put in place right
    /// after the check is still followed (see the module).
    ///
    /// # Errors
    ///
    /// See [`ReplaceError`]; nothing is written then.
    pub fn replace(
        &self,
        name: &str,
        bytes: &[u8],
        limit: u64,
        unchanged: impl FnOnce(&[u8]) -> bool,
    ) -> Result<(), ReplaceError> {
        use std::io::Read as _;

        // Opened for writing: a write-protected file is refused, as replacing it would
        // bypass that.
        let mut file = self.open_file(name, true).map_err(ReplaceError::Refused)?;
        let mut current = Vec::new();
        (&mut file)
            .take(limit.saturating_add(1))
            .read_to_end(&mut current)
            .map_err(|e| ReplaceError::Refused(OpenRefusal::Unreadable(e)))?;
        if current.len() as u64 > limit || !unchanged(&current) {
            return Err(ReplaceError::Changed);
        }
        #[cfg(any(target_vendor = "apple", target_os = "linux"))]
        {
            unix::replace(&self.fd, name, &file, bytes).map_err(ReplaceError::Write)
        }
        #[cfg(not(any(target_vendor = "apple", target_os = "linux")))]
        {
            drop(file);
            crate::document::write_atomic(&self.path.join(name), bytes)
                .map_err(|e| ReplaceError::Write(io::Error::other(e.to_string())))
        }
    }

    /// Renames `from` to `to` in this folder and never replaces what lies at `to`: a
    /// taken `to` gives [`io::ErrorKind::AlreadyExists`]. Where the file system cannot
    /// rename exclusively in one step (e.g. SMB, exFAT) and on other systems, `to` is
    /// checked right before.
    ///
    /// # Errors
    ///
    /// [`io::ErrorKind::AlreadyExists`] if `to` is taken, else the error of the system.
    pub fn rename_exclusive(&self, from: &str, to: &str) -> io::Result<()> {
        self.rename_exclusive_into(from, self, to)
    }

    /// Like [`OpenDir::rename_exclusive`], but moves `from` of this folder to `to` in the
    /// open folder `other` (on the same volume).
    ///
    /// # Errors
    ///
    /// As [`OpenDir::rename_exclusive`].
    pub fn rename_exclusive_into(&self, from: &str, other: &OpenDir, to: &str) -> io::Result<()> {
        if !plain(from) || !plain(to) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        #[cfg(any(target_vendor = "apple", target_os = "linux"))]
        {
            unix::rename_exclusive(&self.fd, from, &other.fd, to)
        }
        #[cfg(not(any(target_vendor = "apple", target_os = "linux")))]
        {
            crate::rename::rename_exclusive(&self.path.join(from), &other.path.join(to))
        }
    }

    /// Creates the empty file `name` in this folder; an existing entry gives
    /// [`io::ErrorKind::AlreadyExists`] and stays.
    ///
    /// # Errors
    ///
    /// The error of the system.
    pub fn create_empty(&self, name: &str) -> io::Result<()> {
        if !plain(name) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        #[cfg(any(target_vendor = "apple", target_os = "linux"))]
        {
            unix::create_new(&self.fd, name, rustix::fs::Mode::from_bits_truncate(0o644)).map(drop)
        }
        #[cfg(not(any(target_vendor = "apple", target_os = "linux")))]
        {
            std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(self.path.join(name))
                .map(drop)
        }
    }

    /// Removes the file (or link) `name` from this folder; never a folder.
    ///
    /// # Errors
    ///
    /// The error of the system.
    pub fn remove_file(&self, name: &str) -> io::Result<()> {
        if !plain(name) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        #[cfg(any(target_vendor = "apple", target_os = "linux"))]
        {
            rustix::fs::unlinkat(&self.fd, name, rustix::fs::AtFlags::empty()).map_err(Into::into)
        }
        #[cfg(not(any(target_vendor = "apple", target_os = "linux")))]
        {
            std::fs::remove_file(self.path.join(name))
        }
    }

    fn root(root: &Path) -> Result<Self, OpenRefusal> {
        Self {
            #[cfg(any(target_vendor = "apple", target_os = "linux"))]
            fd: unix::open_root(root)?,
            path: root.to_path_buf(),
        }
        .checked(true)
    }

    /// On other systems: the path must be a folder now, and no link unless it is the
    /// root. On macOS and Linux opening did that already.
    #[allow(clippy::unnecessary_wraps, unused_variables)]
    fn checked(self, may_be_link: bool) -> Result<Self, OpenRefusal> {
        #[cfg(not(any(target_vendor = "apple", target_os = "linux")))]
        {
            let meta = std::fs::symlink_metadata(&self.path).map_err(OpenRefusal::Unreadable)?;
            if meta.file_type().is_symlink() && !may_be_link {
                return Err(OpenRefusal::Link);
            }
            if !std::fs::metadata(&self.path)
                .map_err(OpenRefusal::Unreadable)?
                .is_dir()
            {
                return Err(OpenRefusal::NotPlainFile);
            }
        }
        Ok(self)
    }

    /// Opens the ordinary file `name`, for reading or for reading and writing.
    fn open_file(&self, name: &str, write: bool) -> Result<std::fs::File, OpenRefusal> {
        if !plain(name) {
            return Err(OpenRefusal::NotPlainFile);
        }
        #[cfg(any(target_vendor = "apple", target_os = "linux"))]
        {
            unix::open_file(&self.fd, name, write)
        }
        #[cfg(not(any(target_vendor = "apple", target_os = "linux")))]
        {
            let path = self.path.join(name);
            let meta = std::fs::symlink_metadata(&path).map_err(OpenRefusal::Unreadable)?;
            if meta.file_type().is_symlink() {
                return Err(OpenRefusal::Link);
            }
            if !meta.is_file() {
                return Err(OpenRefusal::NotPlainFile);
            }
            let file = std::fs::OpenOptions::new()
                .read(true)
                .write(write)
                .open(&path)
                .map_err(OpenRefusal::Unreadable)?;
            if !file.metadata().map_err(OpenRefusal::Unreadable)?.is_file() {
                return Err(OpenRefusal::NotPlainFile);
            }
            Ok(file)
        }
    }
}

#[cfg(not(any(target_vendor = "apple", target_os = "linux")))]
fn kind_of(kind: std::fs::FileType) -> DirEntryKind {
    if kind.is_symlink() {
        DirEntryKind::Link
    } else if kind.is_dir() {
        DirEntryKind::Folder
    } else if kind.is_file() {
        DirEntryKind::File
    } else {
        DirEntryKind::Other
    }
}

/// The calls of macOS and Linux behind [`OpenDir`], shared with [`crate::open_below`].
#[cfg(any(target_vendor = "apple", target_os = "linux"))]
pub(crate) mod unix {
    use std::fs::File;
    use std::io::{self, Write as _};
    use std::os::fd::{AsFd, OwnedFd};
    use std::path::Path;

    use rustix::fs::{
        AtFlags, FileType, Gid, Mode, OFlags, RenameFlags, Uid, fchmod, fchown, fcntl_getfl,
        fcntl_setfl, fstat, ftruncate, open, openat, renameat, renameat_with, statat, unlinkat,
    };
    use rustix::io::Errno;
    use rustix::path::Arg;

    use super::DirEntryKind;
    use crate::open::OpenRefusal;

    fn unreadable(e: Errno) -> OpenRefusal {
        OpenRefusal::Unreadable(io::Error::from(e))
    }

    const FOLDER: OFlags = OFlags::RDONLY
        .union(OFlags::DIRECTORY)
        .union(OFlags::CLOEXEC);

    /// Opens `root` as a folder; a link there is followed.
    pub(crate) fn open_root(root: &Path) -> Result<OwnedFd, OpenRefusal> {
        match open(root, FOLDER, Mode::empty()) {
            Ok(fd) => Ok(fd),
            Err(Errno::NOTDIR) => Err(OpenRefusal::NotPlainFile),
            Err(e) => Err(unreadable(e)),
        }
    }

    /// Opens the folder `name` in `dir` without following a link.
    pub(crate) fn open_folder(
        dir: impl AsFd,
        name: impl Arg + Copy,
    ) -> Result<OwnedFd, OpenRefusal> {
        let dir = dir.as_fd();
        match openat(dir, name, FOLDER | OFlags::NOFOLLOW, Mode::empty()) {
            Ok(next) => Ok(next),
            Err(Errno::LOOP) => Err(OpenRefusal::Link),
            // Linux may say this for a link, too.
            Err(Errno::NOTDIR) => Err(match statat(dir, name, AtFlags::SYMLINK_NOFOLLOW) {
                Ok(stat) if FileType::from_raw_mode(stat.st_mode) == FileType::Symlink => {
                    OpenRefusal::Link
                }
                Ok(_) => OpenRefusal::NotPlainFile,
                Err(e) => unreadable(e),
            }),
            Err(e) => Err(unreadable(e)),
        }
    }

    /// Opens the ordinary file `name` in `dir` without following a link; a pipe does
    /// not block, and the kind is checked at the open file.
    pub(crate) fn open_file(
        dir: impl AsFd,
        name: impl Arg,
        write: bool,
    ) -> Result<File, OpenRefusal> {
        let access = if write { OFlags::RDWR } else { OFlags::RDONLY };
        // Without `NONBLOCK` opening a pipe would wait for someone to write into it.
        let flags = access | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
        let file = match openat(dir, name, flags, Mode::empty()) {
            Ok(file) => file,
            Err(Errno::LOOP) => return Err(OpenRefusal::Link),
            // A folder opened for writing.
            Err(Errno::ISDIR) => return Err(OpenRefusal::NotPlainFile),
            Err(e) => return Err(unreadable(e)),
        };
        let stat = fstat(&file).map_err(unreadable)?;
        if FileType::from_raw_mode(stat.st_mode) != FileType::RegularFile {
            return Err(OpenRefusal::NotPlainFile);
        }
        let flags = fcntl_getfl(&file).map_err(unreadable)?;
        fcntl_setfl(&file, flags - OFlags::NONBLOCK).map_err(unreadable)?;
        Ok(File::from(file))
    }

    fn kind_of(kind: FileType) -> DirEntryKind {
        match kind {
            FileType::RegularFile => DirEntryKind::File,
            FileType::Directory => DirEntryKind::Folder,
            FileType::Symlink => DirEntryKind::Link,
            _ => DirEntryKind::Other,
        }
    }

    pub(crate) fn kind(dir: impl AsFd, name: &str) -> io::Result<Option<DirEntryKind>> {
        match statat(dir, name, AtFlags::SYMLINK_NOFOLLOW) {
            Ok(stat) => Ok(Some(kind_of(FileType::from_raw_mode(stat.st_mode)))),
            Err(Errno::NOENT) => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    pub(crate) fn entries(dir: &OwnedFd) -> io::Result<Vec<(String, DirEntryKind)>> {
        let mut list = Vec::new();
        for item in rustix::fs::Dir::read_from(dir)? {
            let item = item?;
            let Ok(name) = item.file_name().to_str() else {
                continue;
            };
            if name == "." || name == ".." {
                continue;
            }
            let kind = match item.file_type() {
                // Some file systems do not say; then ask.
                FileType::Unknown => match kind(dir, name)? {
                    Some(kind) => kind,
                    None => continue,
                },
                known => kind_of(known),
            };
            list.push((name.to_owned(), kind));
        }
        Ok(list)
    }

    /// Creates the file `name` in `dir`; never follows or replaces anything there.
    pub(crate) fn create_new(dir: impl AsFd, name: &str, mode: Mode) -> io::Result<OwnedFd> {
        let flags =
            OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        Ok(openat(dir, name, flags, mode)?)
    }

    pub(crate) fn rename_exclusive(
        dir: &OwnedFd,
        from: &str,
        to_dir: &OwnedFd,
        to: &str,
    ) -> io::Result<()> {
        match renameat_with(dir, from, to_dir, to, RenameFlags::NOREPLACE) {
            Ok(()) => return Ok(()),
            Err(e)
                if [Errno::NOTSUP, Errno::OPNOTSUPP, Errno::INVAL, Errno::NOSYS].contains(&e) => {}
            Err(e) => return Err(e.into()),
        }
        if kind(to_dir, to)?.is_some() {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        Ok(renameat(dir, from, to_dir, to)?)
    }

    /// Writes `bytes` to a new file in `dir` that then takes the place of `name`, whose
    /// open file is `old`.
    pub(crate) fn replace(dir: &OwnedFd, name: &str, old: &File, bytes: &[u8]) -> io::Result<()> {
        let stat = fstat(old)?;
        let mut temp = None;
        for _ in 0..16 {
            let candidate = format!(".{name}.{}.amiscara-tmp", uuid::Uuid::new_v4().simple());
            match create_new(dir, &candidate, Mode::from_bits_truncate(0o600)) {
                Ok(fd) => {
                    temp = Some((candidate, File::from(fd)));
                    break;
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                // No right to create files in the folder: write in place, through the
                // file that is already open. Not in one step.
                Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {
                    return in_place(old, bytes);
                }
                Err(e) => return Err(e),
            }
        }
        let Some((temp_name, mut temp)) = temp else {
            return Err(io::ErrorKind::AlreadyExists.into());
        };
        let written = (|| -> io::Result<()> {
            temp.write_all(bytes)?;
            temp.sync_all()?;
            // Keep group and owner where allowed (owner only works as root); before the
            // mode, since chown may clear setuid bits.
            let _ = fchown(&temp, None, Some(Gid::from_raw(stat.st_gid)));
            let _ = fchown(&temp, Some(Uid::from_raw(stat.st_uid)), None);
            fchmod(&temp, Mode::from_raw_mode(stat.st_mode & 0o7777))?;
            copy_xattrs(old, &temp);
            renameat(dir, temp_name.as_str(), dir, name)?;
            Ok(())
        })();
        if written.is_err() {
            let _ = unlinkat(dir, temp_name.as_str(), AtFlags::empty());
        }
        written
    }

    fn in_place(old: &File, bytes: &[u8]) -> io::Result<()> {
        use std::io::{Seek as _, SeekFrom};

        let mut file = old;
        file.seek(SeekFrom::Start(0))?;
        ftruncate(old, 0)?;
        file.write_all(bytes)?;
        file.sync_all()
    }

    /// Copies extended attributes (Finder tags, ...); failures are ignored.
    fn copy_xattrs(from: &File, to: &File) {
        use xattr::FileExt as _;

        let Ok(names) = from.list_xattr() else { return };
        for name in names {
            if let Ok(Some(value)) = from.get_xattr(&name) {
                let _ = to.set_xattr(&name, &value);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::io;
    use std::path::Path;

    use super::{DirEntryKind, OpenDir, ReplaceError};
    use crate::open::OpenRefusal;

    fn folder() -> (tempfile::TempDir, OpenDir) {
        let dir = tempfile::tempdir().expect("tempdir");
        fs::create_dir_all(dir.path().join("a/b")).expect("folder");
        fs::write(dir.path().join("a/b/eins.md"), "Eins.\n").expect("file");
        let open = OpenDir::below(dir.path(), Path::new("a/b")).expect("open");
        (dir, open)
    }

    fn leftovers(dir: &Path) -> Vec<String> {
        fs::read_dir(dir)
            .expect("read dir")
            .filter_map(Result::ok)
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".amiscara-tmp"))
            .collect()
    }

    #[test]
    fn reads_lists_and_replaces_by_name() {
        let (dir, open) = folder();
        assert_eq!(open.read("eins.md", 100).expect("read"), b"Eins.\n");
        assert_eq!(
            open.entries().expect("entries"),
            vec![("eins.md".to_owned(), DirEntryKind::File)]
        );
        assert_eq!(
            open.kind("eins.md").expect("kind"),
            Some(DirEntryKind::File)
        );
        assert_eq!(open.kind("zwei.md").expect("kind"), None);
        open.replace("eins.md", b"Neu.\n", 100, |old| old == b"Eins.\n")
            .expect("replace");
        let path = dir.path().join("a/b/eins.md");
        assert_eq!(fs::read(&path).expect("read"), b"Neu.\n");
        assert!(leftovers(&dir.path().join("a/b")).is_empty());
        assert!(matches!(
            open.replace("eins.md", b"X\n", 100, |old| old == b"Eins.\n"),
            Err(ReplaceError::Changed)
        ));
        // Larger than the limit counts as changed.
        assert!(matches!(
            open.replace("eins.md", b"X\n", 2, |_| true),
            Err(ReplaceError::Changed)
        ));
        assert_eq!(fs::read(&path).expect("read"), b"Neu.\n");
    }

    #[test]
    fn the_root_itself_opens_with_an_empty_path() {
        let (dir, _) = folder();
        let open = OpenDir::below(dir.path(), Path::new("")).expect("open");
        assert_eq!(open.kind("a").expect("kind"), Some(DirEntryKind::Folder));
    }

    #[test]
    fn a_file_larger_than_the_limit_is_too_large() {
        let (_dir, open) = folder();
        assert!(matches!(
            open.read("eins.md", 5),
            Err(OpenRefusal::TooLarge)
        ));
        assert_eq!(open.read("eins.md", 6).expect("read"), b"Eins.\n");
    }

    #[test]
    fn names_that_are_no_plain_names_are_refused() {
        let (_dir, open) = folder();
        for name in ["", ".", "..", "../b/eins.md", "x/eins.md"] {
            assert!(
                matches!(open.read(name, 100), Err(OpenRefusal::NotPlainFile)),
                "{name}"
            );
            assert!(open.kind(name).is_err(), "{name}");
        }
        assert!(matches!(
            OpenDir::below(Path::new("/"), Path::new("../etc")),
            Err(OpenRefusal::NotPlainFile)
        ));
    }

    #[test]
    fn renaming_never_replaces() {
        let (dir, open) = folder();
        fs::write(dir.path().join("a/b/zwei.md"), "Zwei.\n").expect("file");
        let err = open
            .rename_exclusive("eins.md", "zwei.md")
            .expect_err("taken");
        assert_eq!(err.kind(), io::ErrorKind::AlreadyExists);
        open.rename_exclusive("eins.md", "drei.md").expect("rename");
        assert_eq!(
            fs::read(dir.path().join("a/b/drei.md")).expect("read"),
            b"Eins.\n"
        );
        // Into another open folder, again never over an entry there.
        let other = OpenDir::below(dir.path(), Path::new("a")).expect("open");
        fs::write(dir.path().join("a/drei.md"), "Da.\n").expect("file");
        let err = open
            .rename_exclusive_into("drei.md", &other, "drei.md")
            .expect_err("taken");
        assert_eq!(err.kind(), io::ErrorKind::AlreadyExists);
        open.rename_exclusive_into("drei.md", &other, "vier.md")
            .expect("move");
        assert_eq!(
            fs::read(dir.path().join("a/vier.md")).expect("read"),
            b"Eins.\n"
        );
        assert!(!dir.path().join("a/b/drei.md").exists());
    }

    #[test]
    fn an_empty_file_is_created_once_and_removed() {
        let (dir, open) = folder();
        open.create_empty("probe").expect("create");
        assert_eq!(
            open.create_empty("probe").expect_err("exists").kind(),
            io::ErrorKind::AlreadyExists
        );
        open.remove_file("probe").expect("remove");
        assert!(!dir.path().join("a/b/probe").exists());
    }

    #[cfg(unix)]
    mod unix {
        use std::fs;
        use std::os::unix::fs::{PermissionsExt as _, symlink};
        use std::path::Path;
        use std::sync::mpsc;
        use std::thread;
        use std::time::Duration;

        use super::super::{DirEntryKind, OpenDir, ReplaceError};
        use super::folder;
        use crate::open::OpenRefusal;

        fn mkfifo(path: &Path) {
            let made = std::process::Command::new("mkfifo")
                .arg(path)
                .status()
                .expect("mkfifo");
            assert!(made.success());
        }

        /// Runs `f` on a thread and fails if it does not end within five seconds.
        fn without_waiting<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
            let (send, receive) = mpsc::channel();
            thread::spawn(move || {
                let _ = send.send(f());
            });
            receive
                .recv_timeout(Duration::from_secs(5))
                .expect("must not block")
        }

        #[test]
        fn a_pipe_is_refused_without_waiting() {
            let (dir, _) = folder();
            mkfifo(&dir.path().join("a/b/pipe.md"));
            let root = dir.path().to_path_buf();
            let (read, replaced, kind) = without_waiting(move || {
                let open = OpenDir::below(&root, Path::new("a/b")).expect("open");
                (
                    matches!(open.read("pipe.md", 100), Err(OpenRefusal::NotPlainFile)),
                    matches!(
                        open.replace("pipe.md", b"x", 100, |_| true),
                        Err(ReplaceError::Refused(OpenRefusal::NotPlainFile))
                    ),
                    open.kind("pipe.md").expect("kind"),
                )
            });
            assert!(read);
            assert!(replaced);
            assert_eq!(kind, Some(DirEntryKind::Other));
        }

        #[test]
        fn a_link_is_neither_read_nor_written_through() {
            let (dir, open) = folder();
            let outside = tempfile::tempdir().expect("tempdir");
            let target = outside.path().join("fremd.md");
            fs::write(&target, "Fremd.\n").expect("file");
            fs::remove_file(dir.path().join("a/b/eins.md")).expect("remove");
            symlink(&target, dir.path().join("a/b/eins.md")).expect("link");
            assert!(matches!(open.read("eins.md", 100), Err(OpenRefusal::Link)));
            assert!(matches!(
                open.replace("eins.md", b"Neu.\n", 100, |_| true),
                Err(ReplaceError::Refused(OpenRefusal::Link))
            ));
            assert_eq!(
                open.kind("eins.md").expect("kind"),
                Some(DirEntryKind::Link)
            );
            assert_eq!(fs::read(&target).expect("read"), b"Fremd.\n");
            // Renaming moves the link itself, not its target.
            open.rename_exclusive("eins.md", "zwei.md").expect("rename");
            assert!(dir.path().join("a/b/zwei.md").is_symlink());
            assert_eq!(fs::read(&target).expect("read"), b"Fremd.\n");
        }

        #[test]
        fn a_link_on_the_way_is_not_followed_and_the_root_may_be_one() {
            let (dir, _) = folder();
            let outside = tempfile::tempdir().expect("tempdir");
            symlink(dir.path().join("a/b"), dir.path().join("a/c")).expect("link");
            assert!(matches!(
                OpenDir::below(dir.path(), Path::new("a/c")),
                Err(OpenRefusal::Link)
            ));
            let root = outside.path().join("reihe");
            symlink(dir.path(), &root).expect("link");
            let open = OpenDir::below(&root, Path::new("a/b")).expect("open");
            assert_eq!(open.read("eins.md", 100).expect("read"), b"Eins.\n");
            fs::write(dir.path().join("a/datei"), "x").expect("file");
            assert!(matches!(
                OpenDir::below(dir.path(), Path::new("a/datei")),
                Err(OpenRefusal::NotPlainFile)
            ));
        }

        #[test]
        fn a_folder_swapped_for_a_link_keeps_the_open_one() {
            let (dir, open) = folder();
            let outside = tempfile::tempdir().expect("tempdir");
            fs::write(outside.path().join("eins.md"), "Fremd.\n").expect("file");
            // Another program moves the folder away and puts a link in its place.
            fs::rename(dir.path().join("a/b"), dir.path().join("a/weg")).expect("move");
            symlink(outside.path(), dir.path().join("a/b")).expect("link");
            assert_eq!(open.read("eins.md", 100).expect("read"), b"Eins.\n");
            open.replace("eins.md", b"Neu.\n", 100, |_| true)
                .expect("replace");
            assert_eq!(
                fs::read(dir.path().join("a/weg/eins.md")).expect("read"),
                b"Neu.\n"
            );
            assert_eq!(
                fs::read(outside.path().join("eins.md")).expect("read"),
                b"Fremd.\n"
            );
        }

        #[test]
        fn without_the_right_to_create_files_the_file_is_written_in_place() {
            let (dir, open) = folder();
            let folder = dir.path().join("a/b");
            fs::write(folder.join("eins.md"), "Ein längerer Text.\n").expect("file");
            fs::set_permissions(&folder, fs::Permissions::from_mode(0o555)).expect("chmod");
            let replaced = open.replace("eins.md", b"Kurz.\n", 100, |_| true);
            fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).expect("chmod");
            replaced.expect("replace in place");
            assert_eq!(fs::read(folder.join("eins.md")).expect("read"), b"Kurz.\n");
            assert!(super::leftovers(&folder).is_empty());
        }

        #[test]
        fn replacing_keeps_the_rights_and_respects_write_protection() {
            let (dir, open) = folder();
            let path = dir.path().join("a/b/eins.md");
            fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).expect("chmod");
            open.replace("eins.md", b"Neu.\n", 100, |_| true)
                .expect("replace");
            let mode = fs::metadata(&path).expect("meta").permissions().mode();
            assert_eq!(mode & 0o777, 0o640);
            fs::set_permissions(&path, fs::Permissions::from_mode(0o440)).expect("chmod");
            let refused = open.replace("eins.md", b"X\n", 100, |_| true);
            fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).expect("chmod");
            // As root the protection does not hold; then the write may pass.
            if !matches!(refused, Ok(())) {
                assert!(matches!(
                    refused,
                    Err(ReplaceError::Refused(OpenRefusal::Unreadable(_)))
                ));
                assert_eq!(fs::read(&path).expect("read"), b"Neu.\n");
            }
        }
    }
}
