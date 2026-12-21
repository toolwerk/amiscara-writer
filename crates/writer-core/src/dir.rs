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
use std::time::SystemTime;

use crate::open::{OpenRefusal, WriteRefusal};

/// What lies at a name in an [`OpenDir`], without following a link.
/// Where a folder path led when the folder was opened, for [`OpenDir::is_still_at`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderAnchor {
    via_link: bool,
    resolved: Option<PathBuf>,
}

impl FolderAnchor {
    /// Takes where `path` leads now: whether it is a link and its path with links
    /// resolved.
    #[must_use]
    pub fn of(path: &Path) -> Self {
        Self {
            via_link: is_link(path),
            resolved: std::fs::canonicalize(path).ok(),
        }
    }
}

pub(crate) fn is_link(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink())
}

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

/// What lies at a name in an [`OpenDir`], without following a link.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EntryInfo {
    /// What lies there.
    pub kind: DirEntryKind,
    /// Size in bytes; for a link the length of what it points to as text.
    pub len: u64,
    /// When it last changed, if the system says.
    pub modified: Option<SystemTime>,
}

/// How [`OpenDir`] opens a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Access {
    Read,
    ReadWrite,
    /// Only for writing: a file without the right to read it can still be replaced.
    Write,
}

/// Longest way down [`OpenDir::remove_tree`] goes before it gives up.
const MAX_REMOVE_DEPTH: usize = 256;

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
/// separator, no NUL. A backslash separates only on Windows; elsewhere it may stand in a
/// name.
fn plain(name: &str) -> bool {
    let separators: &[char] = if cfg!(windows) {
        &['/', '\\', '\0']
    } else {
        &['/', '\0']
    };
    !name.is_empty() && name != "." && name != ".." && !name.contains(separators)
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
        Self::root(root)?.folder_below(relative)
    }

    /// Opens the folder at `relative` below this one, part by part, without following a
    /// link; empty means this folder again. The same rules as with [`OpenDir::below`].
    ///
    /// # Errors
    ///
    /// As [`OpenDir::below`].
    pub fn folder_below(&self, relative: &Path) -> Result<Self, OpenRefusal> {
        let mut parts = Vec::new();
        for part in relative.components() {
            let std::path::Component::Normal(part) = part else {
                return Err(OpenRefusal::NotPlainFile);
            };
            parts.push(part.to_str().ok_or(OpenRefusal::NotPlainFile)?);
        }
        let mut dir: Option<Self> = None;
        for part in parts {
            dir = Some(dir.as_ref().unwrap_or(self).folder(part)?);
        }
        match dir {
            Some(dir) => Ok(dir),
            None => self.try_clone().map_err(OpenRefusal::Unreadable),
        }
    }

    /// A second handle on the same open folder.
    ///
    /// # Errors
    ///
    /// The error of the system.
    pub fn try_clone(&self) -> io::Result<Self> {
        Ok(Self {
            #[cfg(any(target_vendor = "apple", target_os = "linux"))]
            fd: self.fd.try_clone()?,
            path: self.path.clone(),
        })
    }

    /// Whether `other` is the same folder as this one: on macOS and Linux the same
    /// device and inode, so a folder moved elsewhere and another one put at its path are
    /// told apart; on other systems the same path after resolving links.
    ///
    /// # Errors
    ///
    /// The error of the system.
    pub fn is_same_folder(&self, other: &OpenDir) -> io::Result<bool> {
        #[cfg(any(target_vendor = "apple", target_os = "linux"))]
        {
            let (a, b) = (rustix::fs::fstat(&self.fd)?, rustix::fs::fstat(&other.fd)?);
            Ok(a.st_dev == b.st_dev && a.st_ino == b.st_ino)
        }
        #[cfg(not(any(target_vendor = "apple", target_os = "linux")))]
        {
            Ok(std::fs::canonicalize(&self.path)? == std::fs::canonicalize(&other.path)?)
        }
    }

    /// Whether the folder path `path` still leads to this folder the way it did when
    /// `anchor` was taken: to the same folder, through the same resolved path, and not
    /// through a link put at its place later. A folder moved away, also one further up
    /// with a link back in its place, is no longer there. Nothing is read or written
    /// through the path.
    ///
    /// # Errors
    ///
    /// The error of the system if the folder at the path exists but cannot be opened.
    pub fn is_still_at(&self, path: &Path, anchor: &FolderAnchor) -> io::Result<bool> {
        if is_link(path) && !anchor.via_link {
            return Ok(false);
        }
        match OpenDir::below(path, Path::new("")) {
            Ok(now) => {
                Ok(self.is_same_folder(&now)?
                    && std::fs::canonicalize(path).ok() == anchor.resolved)
            }
            Err(OpenRefusal::Unreadable(e))
                if !matches!(
                    e.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
                ) =>
            {
                Err(e)
            }
            Err(_) => Ok(false),
        }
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
    /// refused without waiting for someone to write into it, and a file with a second
    /// name (a hard link) is not read: that name may lie outside the folder.
    ///
    /// # Errors
    ///
    /// [`OpenRefusal::Link`] for a link, [`OpenRefusal::NotPlainFile`] for anything that
    /// is no ordinary file, [`OpenRefusal::SecondName`] for a file with a second name,
    /// [`OpenRefusal::TooLarge`] above `limit`, else [`OpenRefusal::Unreadable`].
    pub fn read(&self, name: &str, limit: u64) -> Result<Vec<u8>, OpenRefusal> {
        use std::io::Read as _;

        let file = self.open_file(name, Access::Read)?;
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

    /// Opens the ordinary file `name` of this folder for reading, without following a
    /// link; the kind and the number of names are checked at the open file, and a pipe
    /// is refused without waiting.
    ///
    /// # Errors
    ///
    /// As [`OpenDir::read`], without [`OpenRefusal::TooLarge`].
    pub fn open(&self, name: &str) -> Result<std::fs::File, OpenRefusal> {
        self.open_file(name, Access::Read)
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

    /// What lies at `name` in this folder, its size and when it changed, without
    /// following a link; `None` if nothing.
    ///
    /// # Errors
    ///
    /// The error of the system, also for a name that is no plain name.
    pub fn info(&self, name: &str) -> io::Result<Option<EntryInfo>> {
        if !plain(name) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        #[cfg(any(target_vendor = "apple", target_os = "linux"))]
        {
            unix::info(&self.fd, name)
        }
        #[cfg(not(any(target_vendor = "apple", target_os = "linux")))]
        {
            match std::fs::symlink_metadata(self.path.join(name)) {
                Ok(meta) => Ok(Some(EntryInfo {
                    kind: kind_of(meta.file_type()),
                    len: meta.len(),
                    modified: meta.modified().ok(),
                })),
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
        let mut file = self
            .open_file(name, Access::ReadWrite)
            .map_err(ReplaceError::Refused)?;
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
            unix::put(&self.fd, name, Some(&file), bytes).map_err(ReplaceError::Write)
        }
        #[cfg(not(any(target_vendor = "apple", target_os = "linux")))]
        {
            drop(file);
            put_by_path(&self.path.join(name), bytes).map_err(ReplaceError::Write)
        }
    }

    /// Replaces the ordinary file `name` with `bytes`, or creates it. The new content
    /// goes into a temporary file `.<name>.<random>.amiscara-tmp` in this folder that
    /// then takes the place of the file in one step, so a reader never sees half of it.
    /// Group, owner (where allowed), rights (without setuid, setgid and sticky bit) and
    /// extended attributes of an existing file are kept; a new file gets `rw-r--r--`. A
    /// write-protected file is not replaced. Without the right to create files in the
    /// folder an existing file is written in place: not in one step, a failure midway
    /// (disk full) can cut it short.
    ///
    /// # Errors
    ///
    /// [`WriteRefusal::Link`] for a link at `name`, [`WriteRefusal::NotPlainFile`] for
    /// anything that is no ordinary file or a name that is no plain name, else
    /// [`WriteRefusal::Failed`] with the error of the system. Nothing is written then.
    pub fn write(&self, name: &str, bytes: &[u8]) -> Result<(), WriteRefusal> {
        let existing = match self.kind(name) {
            Err(_) if !plain(name) => return Err(WriteRefusal::NotPlainFile),
            Err(e) => return Err(WriteRefusal::Failed(e)),
            Ok(None) => None,
            Ok(Some(DirEntryKind::Link)) => return Err(WriteRefusal::Link),
            Ok(Some(DirEntryKind::File)) => {
                // Opened for writing: a write-protected file is refused, as replacing it
                // would bypass that.
                Some(self.open_file(name, Access::Write)?)
            }
            Ok(Some(_)) => return Err(WriteRefusal::NotPlainFile),
        };
        #[cfg(any(target_vendor = "apple", target_os = "linux"))]
        {
            unix::put(&self.fd, name, existing.as_ref(), bytes).map_err(WriteRefusal::Failed)
        }
        #[cfg(not(any(target_vendor = "apple", target_os = "linux")))]
        {
            drop(existing);
            put_by_path(&self.path.join(name), bytes).map_err(WriteRefusal::Failed)
        }
    }

    /// Creates the folder `name` in this folder and opens it. Without `exclusive` a
    /// folder already there is opened as well; with it that gives
    /// [`WriteRefusal::Failed`] with [`io::ErrorKind::AlreadyExists`].
    ///
    /// # Errors
    ///
    /// [`WriteRefusal::Link`] if a link lies at `name`, [`WriteRefusal::NotPlainFile`]
    /// for anything else that is no folder or a name that is no plain name, else
    /// [`WriteRefusal::Failed`].
    pub fn create_folder(&self, name: &str, exclusive: bool) -> Result<Self, WriteRefusal> {
        if !plain(name) {
            return Err(WriteRefusal::NotPlainFile);
        }
        #[cfg(any(target_vendor = "apple", target_os = "linux"))]
        let made = rustix::fs::mkdirat(&self.fd, name, rustix::fs::Mode::from_raw_mode(0o755))
            .map_err(io::Error::from);
        #[cfg(not(any(target_vendor = "apple", target_os = "linux")))]
        let made = std::fs::create_dir(self.path.join(name));
        match made {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists && !exclusive => {}
            Err(e) => return Err(WriteRefusal::Failed(e)),
        }
        // What lies there now must be a folder, no link.
        Ok(self.folder(name)?)
    }

    /// Creates the file `name` in this folder with `bytes` and writes it to disk; an
    /// entry already there gives [`io::ErrorKind::AlreadyExists`] and stays. If writing
    /// fails, the new file is removed again.
    ///
    /// # Errors
    ///
    /// The error of the system.
    pub fn create_file(&self, name: &str, bytes: &[u8]) -> io::Result<()> {
        self.create_file_with(name, bytes, std::fs::File::sync_all)
    }

    /// Like [`OpenDir::create_file`], but on macOS and iOS only hands the file over to
    /// the disk (`fsync`), which may still hold it in its cache when the power fails.
    /// The next file on the same volume written with [`OpenDir::create_file`]
    /// (`F_FULLFSYNC`) empties that cache, with every file handed over before. So a group
    /// of files is on disk after one slow step instead of one for each file. Elsewhere
    /// the same as [`OpenDir::create_file`].
    ///
    /// # Errors
    ///
    /// As [`OpenDir::create_file`].
    pub fn create_file_in_group(&self, name: &str, bytes: &[u8]) -> io::Result<()> {
        self.create_file_with(name, bytes, |file| {
            #[cfg(target_vendor = "apple")]
            {
                Ok(rustix::io::retry_on_intr(|| rustix::fs::fsync(file))?)
            }
            #[cfg(not(target_vendor = "apple"))]
            {
                file.sync_all()
            }
        })
    }

    /// Creates the file `name` with `bytes` and secures it with `sync`; see
    /// [`OpenDir::create_file`].
    fn create_file_with(
        &self,
        name: &str,
        bytes: &[u8],
        sync: impl FnOnce(&std::fs::File) -> io::Result<()>,
    ) -> io::Result<()> {
        use std::io::Write as _;

        if !plain(name) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        #[cfg(any(target_vendor = "apple", target_os = "linux"))]
        let mut file = std::fs::File::from(unix::create_new(
            &self.fd,
            name,
            rustix::fs::Mode::from_bits_truncate(0o644),
        )?);
        #[cfg(not(any(target_vendor = "apple", target_os = "linux")))]
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(self.path.join(name))?;
        let written = file.write_all(bytes).and_then(|()| sync(&file));
        if written.is_err() {
            drop(file);
            let _ = self.remove_file(name);
        }
        written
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

    /// Removes the empty folder `name` from this folder.
    ///
    /// # Errors
    ///
    /// The error of the system, also if the folder is not empty or `name` is a link.
    pub fn remove_folder(&self, name: &str) -> io::Result<()> {
        if !plain(name) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        #[cfg(any(target_vendor = "apple", target_os = "linux"))]
        {
            rustix::fs::unlinkat(&self.fd, name, rustix::fs::AtFlags::REMOVEDIR).map_err(Into::into)
        }
        #[cfg(not(any(target_vendor = "apple", target_os = "linux")))]
        {
            if self.kind(name)? != Some(DirEntryKind::Folder) {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            std::fs::remove_dir(self.path.join(name))
        }
    }

    /// Removes the folder `name` of this folder with everything in it. A link inside is
    /// removed itself, never followed; nothing outside the folder is touched. Names that
    /// are no valid UTF-8 cannot be removed and make it fail.
    ///
    /// # Errors
    ///
    /// [`io::ErrorKind::InvalidInput`] if `name` is no folder (also a link) or no plain
    /// name, an error if the folders go deeper than 256 levels, else the error of the
    /// system. What was removed until then stays removed.
    pub fn remove_tree(&self, name: &str) -> io::Result<()> {
        self.remove_tree_at(name, 0)
    }

    fn remove_tree_at(&self, name: &str, depth: usize) -> io::Result<()> {
        if self.kind(name)? != Some(DirEntryKind::Folder) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        if depth >= MAX_REMOVE_DEPTH {
            return Err(io::Error::other("the folders go too deep"));
        }
        #[cfg(any(target_vendor = "apple", target_os = "linux"))]
        {
            let folder = self.folder(name).map_err(|refusal| match refusal {
                OpenRefusal::Unreadable(e) => e,
                _ => io::ErrorKind::InvalidInput.into(),
            })?;
            for (entry, kind) in folder.entries()? {
                if kind == DirEntryKind::Folder {
                    folder.remove_tree_at(&entry, depth + 1)?;
                } else {
                    folder.remove_file(&entry)?;
                }
            }
            drop(folder);
            self.remove_folder(name)
        }
        #[cfg(not(any(target_vendor = "apple", target_os = "linux")))]
        {
            // Removes links themselves, never what they point to.
            std::fs::remove_dir_all(self.path.join(name))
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

    /// Opens the ordinary file `name` as `access` says.
    fn open_file(&self, name: &str, access: Access) -> Result<std::fs::File, OpenRefusal> {
        if !plain(name) {
            return Err(OpenRefusal::NotPlainFile);
        }
        #[cfg(any(target_vendor = "apple", target_os = "linux"))]
        {
            unix::open_file(&self.fd, name, access)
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
                .read(access != Access::Write)
                .write(access != Access::Read)
                .open(&path)
                .map_err(OpenRefusal::Unreadable)?;
            let meta = file.metadata().map_err(OpenRefusal::Unreadable)?;
            if !meta.is_file() {
                return Err(OpenRefusal::NotPlainFile);
            }
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt as _;
                // A second name may lie outside the folder; its text is not read.
                if access == Access::Read && meta.nlink() > 1 {
                    return Err(OpenRefusal::SecondName);
                }
            }
            Ok(file)
        }
    }
}

/// Puts `bytes` in the place of the file at `target`, or creates it, on systems that
/// cannot work in an open folder; the caller has checked the way. The same rules as
/// [`OpenDir::write`]: a temporary file in the same folder takes the place of the file,
/// rights (without setuid, setgid and sticky bit), group, owner where allowed and
/// extended attributes stay, a new file gets `rw-r--r--`, a write-protected file is
/// refused, and without the right to create files the file is written in place. A link
/// at `target` is followed.
#[cfg(any(test, not(any(target_vendor = "apple", target_os = "linux"))))]
pub(crate) fn put_by_path(target: &Path, bytes: &[u8]) -> io::Result<()> {
    use std::io::Write as _;

    let existing = std::fs::metadata(target).ok();
    if existing.is_some() {
        // Respect a write-protected file: replacing it would bypass that.
        std::fs::OpenOptions::new().append(true).open(target)?;
    }
    let folder = match target.parent() {
        Some(folder) if !folder.as_os_str().is_empty() => folder,
        _ => Path::new("."),
    };
    let name = target
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let temp = tempfile::Builder::new()
        .prefix(&format!(".{name}."))
        .suffix(".amiscara-tmp")
        .tempfile_in(folder);
    let mut temp = match temp {
        Ok(temp) => temp,
        // No right to create files in the folder: write in place. Not in one step.
        Err(e) if e.kind() == io::ErrorKind::PermissionDenied && existing.is_some() => {
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt as _;
                // A file with more than one name is not written in place: another name
                // may lie outside the folder.
                if existing.as_ref().is_some_and(|meta| meta.nlink() > 1) {
                    return Err(e);
                }
            }
            std::fs::write(target, bytes)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt as _;
                // Without setuid, setgid and sticky bit, as with a replaced file.
                if let Ok(meta) = std::fs::metadata(target)
                    && meta.permissions().mode() & 0o7000 != 0
                {
                    let mode = meta.permissions().mode() & 0o777;
                    let _ = std::fs::set_permissions(target, std::fs::Permissions::from_mode(mode));
                }
            }
            return Ok(());
        }
        Err(e) => return Err(e),
    };
    temp.write_all(bytes)?;
    temp.as_file().sync_all()?;
    match &existing {
        Some(meta) => {
            #[allow(unused_mut, reason = "changed on Unix only")]
            let mut rights = meta.permissions();
            #[cfg(unix)]
            {
                use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};
                // Group and owner where allowed (owner only works as root); before the
                // mode, since changing them may clear setuid bits.
                let _ = std::os::unix::fs::chown(temp.path(), None, Some(meta.gid()));
                let _ = std::os::unix::fs::chown(temp.path(), Some(meta.uid()), None);
                // Without setuid, setgid and sticky bit: the new file belongs to whoever
                // writes it.
                rights.set_mode(rights.mode() & 0o777);
                if let Ok(names) = xattr::list(target) {
                    for attribute in names {
                        if let Ok(Some(value)) = xattr::get(target, &attribute) {
                            let _ = xattr::set(temp.path(), &attribute, &value);
                        }
                    }
                }
            }
            std::fs::set_permissions(temp.path(), rights)?;
        }
        None => {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt as _;
                // tempfile creates 0o600; a new file gets the usual rights.
                std::fs::set_permissions(temp.path(), std::fs::Permissions::from_mode(0o644))?;
            }
        }
    }
    temp.persist(target).map_err(|e| e.error)?;
    Ok(())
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

/// Gives `path` the rights `rw-r-----` with setuid, setgid and, where the system allows
/// it on a file, the sticky bit; whether one of the three stuck. For tests only.
#[cfg(all(test, unix))]
pub(crate) fn mark_special(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt as _;
    let marked = [0o7640, 0o6640, 0o4640]
        .into_iter()
        .any(|mode| std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).is_ok());
    marked && std::fs::metadata(path).is_ok_and(|meta| meta.permissions().mode() & 0o7000 != 0)
}

/// The calls of macOS and Linux behind [`OpenDir`], shared with [`crate::open_below`].
#[cfg(any(target_vendor = "apple", target_os = "linux"))]
pub(crate) mod unix {
    use std::fs::File;
    use std::io::{self, Write as _};
    use std::os::fd::{AsFd, OwnedFd};
    use std::path::Path;

    use std::time::{Duration, SystemTime};

    use rustix::fs::{
        AtFlags, FileType, Gid, Mode, OFlags, RenameFlags, Uid, fchmod, fchown, fcntl_getfl,
        fcntl_setfl, fstat, ftruncate, open, openat, renameat, renameat_with, statat, unlinkat,
    };
    use rustix::io::Errno;
    use rustix::path::Arg;

    use super::{Access, DirEntryKind, EntryInfo};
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
        access: Access,
    ) -> Result<File, OpenRefusal> {
        let access = match access {
            Access::Read => OFlags::RDONLY,
            Access::ReadWrite => OFlags::RDWR,
            Access::Write => OFlags::WRONLY,
        };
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
        // A second name (a hard link) may lie outside the folder; its text is not read.
        // Replacing and writing go on: they put a new file in the place of this name and
        // leave the other one alone.
        if access == OFlags::RDONLY && stat.st_nlink > 1 {
            return Err(OpenRefusal::SecondName);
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

    pub(crate) fn info(dir: impl AsFd, name: &str) -> io::Result<Option<EntryInfo>> {
        match statat(dir, name, AtFlags::SYMLINK_NOFOLLOW) {
            Ok(stat) => {
                let seconds = u64::try_from(stat.st_mtime).ok();
                let nanos = u32::try_from(stat.st_mtime_nsec).unwrap_or(0);
                Ok(Some(EntryInfo {
                    kind: kind_of(FileType::from_raw_mode(stat.st_mode)),
                    len: u64::try_from(stat.st_size).unwrap_or(0),
                    modified: seconds
                        .and_then(|s| SystemTime::UNIX_EPOCH.checked_add(Duration::new(s, nanos))),
                }))
            }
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
    /// open file is `old` if there is one; see [`super::OpenDir::write`].
    pub(crate) fn put(
        dir: &OwnedFd,
        name: &str,
        old: Option<&File>,
        bytes: &[u8],
    ) -> io::Result<()> {
        let stat = old.map(fstat).transpose()?;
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
                // A file with more than one name is not written in place: another name
                // may lie outside the folder.
                Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {
                    return match (old, &stat) {
                        (Some(old), Some(stat)) if stat.st_nlink <= 1 => in_place(old, bytes),
                        _ => Err(e),
                    };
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
            match (old, &stat) {
                (Some(old), Some(stat)) => {
                    // Keep group and owner where allowed (owner only works as root);
                    // before the mode, since chown may clear setuid bits.
                    let _ = fchown(&temp, None, Some(Gid::from_raw(stat.st_gid)));
                    let _ = fchown(&temp, Some(Uid::from_raw(stat.st_uid)), None);
                    // Without setuid, setgid and sticky bit: the new file belongs to
                    // whoever writes it.
                    fchmod(&temp, Mode::from_raw_mode(stat.st_mode & 0o777))?;
                    copy_xattrs(old, &temp);
                }
                _ => fchmod(&temp, Mode::from_raw_mode(0o644))?,
            }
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
        file.sync_all()?;
        // As with a replaced file: without setuid, setgid and sticky bit. May fail for a
        // file of somebody else; the system clears setuid and setgid on writing then.
        let mode = fstat(old)?.st_mode;
        if mode & 0o7000 != 0 {
            let _ = fchmod(old, Mode::from_raw_mode(mode & 0o777));
        }
        Ok(())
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
    use crate::open::{OpenRefusal, WriteRefusal};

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

    #[test]
    fn a_file_is_written_whole_once_and_a_folder_made_once() {
        let (dir, open) = folder();
        open.create_file("neu.md", b"Neu.\n").expect("create");
        assert_eq!(
            open.create_file("neu.md", b"X").expect_err("exists").kind(),
            io::ErrorKind::AlreadyExists
        );
        assert_eq!(
            fs::read(dir.path().join("a/b/neu.md")).expect("read"),
            b"Neu.\n"
        );
        open.create_file_in_group("gruppe.md", b"Gruppe.\n")
            .expect("create");
        assert_eq!(
            open.create_file_in_group("gruppe.md", b"X")
                .expect_err("exists")
                .kind(),
            io::ErrorKind::AlreadyExists
        );
        assert_eq!(
            fs::read(dir.path().join("a/b/gruppe.md")).expect("read"),
            b"Gruppe.\n"
        );
        let made = open.create_folder("c", false).expect("folder");
        made.create_file("d.md", b"D").expect("file");
        assert!(dir.path().join("a/b/c/d.md").is_file());
        open.create_folder("c", false).expect("there already");
        assert!(matches!(
            open.create_folder("c", true),
            Err(WriteRefusal::Failed(e)) if e.kind() == io::ErrorKind::AlreadyExists
        ));
        assert!(matches!(
            open.create_folder("eins.md", false),
            Err(WriteRefusal::NotPlainFile)
        ));
        let info = open.info("neu.md").expect("info").expect("there");
        assert_eq!(info.kind, DirEntryKind::File);
        assert_eq!(info.len, 5);
        assert!(info.modified.is_some());
        assert_eq!(open.info("fehlt").expect("info"), None);
    }

    #[test]
    fn write_replaces_or_creates() {
        let (dir, open) = folder();
        open.write("eins.md", b"Anders.\n").expect("replace");
        open.write("zwei.md", b"Zwei.\n").expect("create");
        assert_eq!(
            fs::read(dir.path().join("a/b/eins.md")).expect("read"),
            b"Anders.\n"
        );
        assert_eq!(
            fs::read(dir.path().join("a/b/zwei.md")).expect("read"),
            b"Zwei.\n"
        );
        assert!(leftovers(&dir.path().join("a/b")).is_empty());
        open.create_folder("ordner", false).expect("folder");
        assert!(matches!(
            open.write("ordner", b"X"),
            Err(WriteRefusal::NotPlainFile)
        ));
        assert!(matches!(
            open.write("..", b"X"),
            Err(WriteRefusal::NotPlainFile)
        ));
    }

    #[test]
    fn a_tree_is_removed_and_an_empty_folder_only_when_empty() {
        let (dir, open) = folder();
        let tree = open.create_folder("baum", false).expect("folder");
        tree.create_folder("ast", false)
            .and_then(|ast| ast.create_folder("zweig", false))
            .expect("folders");
        tree.create_file("blatt.md", b"x").expect("file");
        assert!(open.remove_folder("baum").is_err());
        drop(tree);
        open.remove_tree("baum").expect("removed");
        assert!(!dir.path().join("a/b/baum").exists());
        assert_eq!(
            open.remove_tree("eins.md").expect_err("no folder").kind(),
            io::ErrorKind::InvalidInput
        );
        open.create_folder("leer", false).expect("folder");
        open.remove_folder("leer").expect("removed");
        assert!(!dir.path().join("a/b/leer").exists());
    }

    #[test]
    fn the_same_folder_is_told_from_another_at_its_path() {
        let (dir, _) = folder();
        let first = OpenDir::below(dir.path(), Path::new("a")).expect("open");
        let again = OpenDir::below(dir.path(), Path::new("a")).expect("open");
        assert!(first.is_same_folder(&again).expect("compare"));
        std::fs::rename(dir.path().join("a"), dir.path().join("weg")).expect("rename");
        std::fs::create_dir(dir.path().join("a")).expect("folder");
        let other = OpenDir::below(dir.path(), Path::new("a")).expect("open");
        assert!(!first.is_same_folder(&other).expect("compare"));
    }

    #[test]
    fn a_handle_opens_folders_below_it_and_itself_again() {
        let (dir, _) = folder();
        let root = OpenDir::below(dir.path(), Path::new("")).expect("open");
        let inner = root.folder_below(Path::new("a/b")).expect("below");
        assert_eq!(inner.read("eins.md", 100).expect("read"), b"Eins.\n");
        let again = inner.folder_below(Path::new("")).expect("itself");
        assert_eq!(again.read("eins.md", 100).expect("read"), b"Eins.\n");
        assert!(matches!(
            root.folder_below(Path::new("a/../a")),
            Err(OpenRefusal::NotPlainFile)
        ));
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
        use crate::open::{OpenRefusal, WriteRefusal};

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
        fn a_folder_swapped_for_a_link_keeps_new_files_and_folders_in_the_open_one() {
            let (dir, open) = folder();
            let outside = tempfile::tempdir().expect("tempdir");
            fs::rename(dir.path().join("a/b"), dir.path().join("a/weg")).expect("move");
            symlink(outside.path(), dir.path().join("a/b")).expect("link");
            open.create_folder("neu", false)
                .and_then(|neu| {
                    neu.create_file("datei.md", b"x")
                        .map_err(WriteRefusal::Failed)
                })
                .expect("made");
            open.write("zwei.md", b"Zwei.\n").expect("written");
            assert!(dir.path().join("a/weg/neu/datei.md").is_file());
            assert!(dir.path().join("a/weg/zwei.md").is_file());
            assert_eq!(
                fs::read_dir(outside.path()).expect("read").count(),
                0,
                "nothing lands outside"
            );
        }

        #[test]
        fn links_are_refused_as_folders_to_make_and_removed_without_following() {
            let (dir, open) = folder();
            let outside = tempfile::tempdir().expect("tempdir");
            fs::write(outside.path().join("fremd.md"), "Fremd.\n").expect("file");
            symlink(outside.path(), dir.path().join("a/b/hinaus")).expect("link");
            assert!(matches!(
                open.create_folder("hinaus", false),
                Err(WriteRefusal::Link)
            ));
            assert!(matches!(
                open.write("hinaus", b"X"),
                Err(WriteRefusal::Link)
            ));
            assert_eq!(
                open.remove_tree("hinaus").expect_err("a link").kind(),
                std::io::ErrorKind::InvalidInput
            );
            let tree = open.create_folder("baum", false).expect("folder");
            symlink(outside.path(), dir.path().join("a/b/baum/verweis")).expect("link");
            symlink(
                outside.path().join("fremd.md"),
                dir.path().join("a/b/baum/datei.md"),
            )
            .expect("link");
            drop(tree);
            open.remove_tree("baum").expect("removed");
            assert!(!dir.path().join("a/b/baum").exists());
            assert_eq!(
                fs::read(outside.path().join("fremd.md")).expect("read"),
                b"Fremd.\n"
            );
        }

        #[test]
        fn a_file_with_a_second_name_is_not_written_in_place() {
            let (dir, open) = folder();
            let outside = tempfile::tempdir().expect("tempdir");
            let other = outside.path().join("fremd.md");
            fs::write(&other, "Fremd.\n").expect("file");
            fs::remove_file(dir.path().join("a/b/eins.md")).expect("remove");
            if fs::hard_link(&other, dir.path().join("a/b/eins.md")).is_err() {
                // Another volume; nothing to test.
                return;
            }
            let folder = dir.path().join("a/b");
            fs::set_permissions(&folder, fs::Permissions::from_mode(0o555)).expect("chmod");
            let written = open.write("eins.md", b"Neu.\n");
            fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).expect("chmod");
            // Refused; as root a temporary file can be made anyway and only the name in
            // the folder is replaced. Either way the other name keeps its text.
            drop(written);
            assert_eq!(fs::read(&other).expect("read"), b"Fremd.\n");
        }

        /// Puts a second name of a file outside in place of `a/b/eins.md`; `None` if the
        /// system cannot link across the two folders.
        fn second_name(dir: &Path) -> Option<(tempfile::TempDir, std::path::PathBuf)> {
            let outside = tempfile::tempdir().expect("tempdir");
            let other = outside.path().join("privat.md");
            fs::write(&other, "Privat.\n").expect("file");
            fs::remove_file(dir.join("a/b/eins.md")).expect("remove");
            fs::hard_link(&other, dir.join("a/b/eins.md")).ok()?;
            Some((outside, other))
        }

        #[test]
        fn a_file_with_a_second_name_is_not_read() {
            let (dir, open) = folder();
            let Some((_outside, _other)) = second_name(dir.path()) else {
                // Another volume; nothing to test.
                return;
            };
            assert!(matches!(
                open.read("eins.md", 100),
                Err(OpenRefusal::SecondName)
            ));
            assert!(matches!(open.open("eins.md"), Err(OpenRefusal::SecondName)));
        }

        #[test]
        fn a_file_with_a_second_name_is_replaced_without_touching_the_other() {
            let (dir, open) = folder();
            let Some((_outside, other)) = second_name(dir.path()) else {
                return;
            };
            open.write("eins.md", b"Neu.\n").expect("written");
            assert_eq!(
                fs::read(dir.path().join("a/b/eins.md")).expect("read"),
                b"Neu.\n"
            );
            assert_eq!(fs::read(&other).expect("read"), b"Privat.\n");
            // Now the file has one name again and is read.
            assert_eq!(open.read("eins.md", 100).expect("read"), b"Neu.\n");
        }

        /// Saving compares with what the file holds, also with a second name, and then
        /// puts a new file in place of the name; the other name keeps its text.
        #[test]
        fn a_file_with_a_second_name_is_saved_over_without_touching_the_other() {
            let (dir, open) = folder();
            let Some((_outside, other)) = second_name(dir.path()) else {
                return;
            };
            open.replace("eins.md", b"Neu.\n", 100, |current| current == b"Privat.\n")
                .expect("replaced");
            assert_eq!(
                fs::read(dir.path().join("a/b/eins.md")).expect("read"),
                b"Neu.\n"
            );
            assert_eq!(fs::read(&other).expect("read"), b"Privat.\n");
        }

        #[test]
        fn a_file_without_the_right_to_read_it_is_still_written() {
            let (dir, open) = folder();
            let path = dir.path().join("a/b/eins.md");
            fs::set_permissions(&path, fs::Permissions::from_mode(0o200)).expect("chmod");
            let written = open.write("eins.md", b"Neu.\n");
            fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).expect("chmod");
            written.expect("written");
            assert_eq!(fs::read(&path).expect("read"), b"Neu.\n");
        }

        #[test]
        fn setuid_setgid_and_sticky_bit_are_dropped_on_replace() {
            let (dir, open) = folder();
            let path = dir.path().join("a/b/eins.md");
            if !crate::dir::mark_special(&path) {
                // The system refused the bits; nothing to test.
                return;
            }
            open.replace("eins.md", b"Neu.\n", 100, |_| true)
                .expect("replace");
            let mode = fs::metadata(&path).expect("meta").permissions().mode();
            assert_eq!(mode & 0o7777, 0o640);
        }

        #[test]
        fn without_the_right_to_create_files_the_file_is_written_in_place() {
            let (dir, open) = folder();
            let folder = dir.path().join("a/b");
            fs::write(folder.join("eins.md"), "Ein längerer Text.\n").expect("file");
            let special = crate::dir::mark_special(&folder.join("eins.md"));
            fs::set_permissions(&folder, fs::Permissions::from_mode(0o555)).expect("chmod");
            let replaced = open.replace("eins.md", b"Kurz.\n", 100, |_| true);
            fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).expect("chmod");
            replaced.expect("replace in place");
            assert_eq!(fs::read(folder.join("eins.md")).expect("read"), b"Kurz.\n");
            if special {
                let mode = fs::metadata(folder.join("eins.md"))
                    .expect("meta")
                    .permissions()
                    .mode();
                assert_eq!(mode & 0o7777, 0o640);
            }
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
