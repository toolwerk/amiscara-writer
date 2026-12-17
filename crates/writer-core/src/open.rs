//! Opening, replacing and creating a file or folder below a folder without following a
//! link on the way.
//!
//! On macOS and Linux every part of the path is opened from the folder before it, with
//! no link followed, and the kind is checked at the file that is already open; nothing
//! can be swapped between check and read. A pipe does not block the opening. Writing
//! goes through a temporary file in the folder that is already open, which then takes
//! the place of the file; a link put there in the meantime is replaced, never followed.
//! Other systems lack the calls for that; there each part is checked first and the file
//! opened or replaced afterwards.

use std::ffi::OsStr;
use std::fs::File;
use std::io;
use std::path::{Component, Path};

/// Why [`open_below`] gives no file.
#[derive(Debug)]
pub enum OpenRefusal {
    /// A part of the path is a link.
    Link,
    /// The path is no ordinary file: a folder, a pipe, a device, a path that leaves the
    /// folder or a part on the way that is no folder.
    NotPlainFile,
    /// The file is larger than allowed (only [`crate::OpenDir::read`] and
    /// [`crate::OpenDir::replace`]).
    TooLarge,
    /// The system refused, e.g. because nothing lies at the path.
    Unreadable(io::Error),
}

/// Why [`replace_below`] or [`create_folder_below`] wrote nothing.
#[derive(Debug)]
pub enum WriteRefusal {
    /// A part of the path is a link.
    Link,
    /// A part of the path is no folder, or the target is no ordinary file (a folder, a
    /// pipe, a device), or the path leaves the folder.
    NotPlainFile,
    /// The system refused, e.g. because the file is write-protected or the disk full.
    Failed(io::Error),
}

impl From<OpenRefusal> for WriteRefusal {
    fn from(refusal: OpenRefusal) -> Self {
        match refusal {
            OpenRefusal::Link => Self::Link,
            OpenRefusal::NotPlainFile | OpenRefusal::TooLarge => Self::NotPlainFile,
            OpenRefusal::Unreadable(e) => Self::Failed(e),
        }
    }
}

/// Opens the ordinary file at `relative` below `root` for reading.
///
/// `root` itself may be a link. `relative` must consist of normal parts only (no `..`,
/// no root, not empty); none of them may be a link. A pipe is refused without waiting
/// for someone to write into it.
///
/// # Errors
///
/// [`OpenRefusal::Link`] for a link on the way, [`OpenRefusal::NotPlainFile`] for
/// anything that is no ordinary file, else [`OpenRefusal::Unreadable`] with the error of
/// the system.
pub fn open_below(root: &Path, relative: &Path) -> Result<File, OpenRefusal> {
    let parts = normal_parts(relative).ok_or(OpenRefusal::NotPlainFile)?;
    #[cfg(any(target_vendor = "apple", target_os = "linux"))]
    {
        open_at(root, &parts)
    }
    #[cfg(not(any(target_vendor = "apple", target_os = "linux")))]
    {
        open_checked(root, &parts)
    }
}

/// The parts of `relative` if all are normal and there is at least one.
fn normal_parts(relative: &Path) -> Option<Vec<&OsStr>> {
    let mut parts = Vec::new();
    for part in relative.components() {
        let Component::Normal(part) = part else {
            return None;
        };
        parts.push(part);
    }
    (!parts.is_empty()).then_some(parts)
}

/// The folder at the end of `way` below `root`, opened part by part from the folder
/// before it without following a link.
#[cfg(any(target_vendor = "apple", target_os = "linux"))]
fn open_way(root: &Path, way: &[&OsStr]) -> Result<std::os::fd::OwnedFd, OpenRefusal> {
    use std::os::fd::OwnedFd;

    use rustix::fs::{AtFlags, FileType, Mode, OFlags, open, openat, statat};
    use rustix::io::Errno;

    let unreadable = |e: Errno| OpenRefusal::Unreadable(io::Error::from(e));
    let folder = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC;
    let mut dir: OwnedFd = open(root, folder, Mode::empty()).map_err(unreadable)?;
    for part in way {
        dir = match openat(&dir, *part, folder | OFlags::NOFOLLOW, Mode::empty()) {
            Ok(next) => next,
            Err(Errno::LOOP) => return Err(OpenRefusal::Link),
            // Linux may say this for a link, too.
            Err(Errno::NOTDIR) => {
                return Err(match statat(&dir, *part, AtFlags::SYMLINK_NOFOLLOW) {
                    Ok(stat) if FileType::from_raw_mode(stat.st_mode) == FileType::Symlink => {
                        OpenRefusal::Link
                    }
                    Ok(_) => OpenRefusal::NotPlainFile,
                    Err(e) => unreadable(e),
                });
            }
            Err(e) => return Err(unreadable(e)),
        };
    }
    Ok(dir)
}

/// [`open_below`] part by part from the open folder before it.
#[cfg(any(target_vendor = "apple", target_os = "linux"))]
fn open_at(root: &Path, parts: &[&OsStr]) -> Result<File, OpenRefusal> {
    use rustix::fs::{FileType, Mode, OFlags, fcntl_getfl, fcntl_setfl, fstat, openat};
    use rustix::io::Errno;

    let unreadable = |e: Errno| OpenRefusal::Unreadable(io::Error::from(e));
    let Some((last, way)) = parts.split_last() else {
        return Err(OpenRefusal::NotPlainFile);
    };
    let dir = open_way(root, way)?;
    // Without `NONBLOCK` opening a pipe would wait for someone to write into it.
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
    let file = match openat(&dir, *last, flags, Mode::empty()) {
        Ok(file) => file,
        Err(Errno::LOOP) => return Err(OpenRefusal::Link),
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

/// [`open_below`] where the system cannot open part by part: check each part, then open.
#[cfg(any(test, not(any(target_vendor = "apple", target_os = "linux"))))]
fn open_checked(root: &Path, parts: &[&OsStr]) -> Result<File, OpenRefusal> {
    let mut path = root.to_path_buf();
    for part in parts {
        path.push(part);
        let meta = std::fs::symlink_metadata(&path).map_err(OpenRefusal::Unreadable)?;
        if meta.file_type().is_symlink() {
            return Err(OpenRefusal::Link);
        }
    }
    if !std::fs::symlink_metadata(&path)
        .map_err(OpenRefusal::Unreadable)?
        .is_file()
    {
        return Err(OpenRefusal::NotPlainFile);
    }
    let file = File::open(&path).map_err(OpenRefusal::Unreadable)?;
    if !file.metadata().map_err(OpenRefusal::Unreadable)?.is_file() {
        return Err(OpenRefusal::NotPlainFile);
    }
    Ok(file)
}

/// Replaces the ordinary file at `relative` below `root` with `bytes`, or creates it.
///
/// `root` itself may be a link; no part of `relative` may be one, and `relative` must
/// consist of normal parts only. The new content goes into a temporary file in the same
/// folder, which then takes the place of the file, so a reader never sees half of it.
/// Group, owner (where allowed), rights (without setuid, setgid and sticky bit) and
/// extended attributes of an existing file are kept; a new file gets the rights
/// `rw-r--r--`. A write-protected file is not replaced. Without the right to create files
/// in the folder an existing file is written in place.
///
/// # Errors
///
/// [`WriteRefusal::Link`] for a link on the way or at the file, [`WriteRefusal::NotPlainFile`]
/// for anything that is no ordinary file, else [`WriteRefusal::Failed`] with the error of
/// the system. Nothing is written then.
pub fn replace_below(root: &Path, relative: &Path, bytes: &[u8]) -> Result<(), WriteRefusal> {
    let parts = normal_parts(relative).ok_or(WriteRefusal::NotPlainFile)?;
    #[cfg(any(target_vendor = "apple", target_os = "linux"))]
    {
        replace_at(root, &parts, bytes)
    }
    #[cfg(not(any(target_vendor = "apple", target_os = "linux")))]
    {
        replace_checked(root, &parts, bytes)
    }
}

/// Creates the folder at `relative` below `root` unless it is there.
///
/// The same rules for the path as with [`replace_below`]; the folders on the way must be
/// there.
///
/// # Errors
///
/// [`WriteRefusal::Link`] if a part of the path is a link, [`WriteRefusal::NotPlainFile`]
/// if one is no folder, else [`WriteRefusal::Failed`] with the error of the system.
pub fn create_folder_below(root: &Path, relative: &Path) -> Result<(), WriteRefusal> {
    let parts = normal_parts(relative).ok_or(WriteRefusal::NotPlainFile)?;
    #[cfg(any(target_vendor = "apple", target_os = "linux"))]
    {
        create_folder_at(root, &parts)
    }
    #[cfg(not(any(target_vendor = "apple", target_os = "linux")))]
    {
        create_folder_checked(root, &parts)
    }
}

/// Longest tries to find a free name for the temporary file.
const TEMPORARY_TRIES: u32 = 16;

/// The name of the temporary file for `name`, try `n`.
fn temporary_name(name: &OsStr, n: u32) -> std::ffi::OsString {
    let mut temporary = std::ffi::OsString::from(".");
    temporary.push(name);
    temporary.push(format!(".{}.{n}.amiscara-tmp", std::process::id()));
    temporary
}

/// [`replace_below`] in the folder opened part by part.
#[cfg(any(target_vendor = "apple", target_os = "linux"))]
fn replace_at(root: &Path, parts: &[&OsStr], bytes: &[u8]) -> Result<(), WriteRefusal> {
    use std::io::Write as _;
    use std::os::unix::fs::PermissionsExt as _;

    use rustix::fs::{AtFlags, FileType, Mode, OFlags, fstat, openat, renameat, statat, unlinkat};
    use rustix::io::Errno;

    let failed = |e: Errno| WriteRefusal::Failed(io::Error::from(e));
    let Some((last, way)) = parts.split_last() else {
        return Err(WriteRefusal::NotPlainFile);
    };
    let dir = open_way(root, way)?;
    let existing = match statat(&dir, *last, AtFlags::SYMLINK_NOFOLLOW) {
        Ok(stat) => match FileType::from_raw_mode(stat.st_mode) {
            FileType::Symlink => return Err(WriteRefusal::Link),
            FileType::RegularFile => {
                // Respect a write-protected file: replacing it would bypass that.
                // `NONBLOCK`: a pipe put there since does not make this wait.
                let flags = OFlags::WRONLY
                    | OFlags::APPEND
                    | OFlags::NOFOLLOW
                    | OFlags::NONBLOCK
                    | OFlags::CLOEXEC;
                let target = match openat(&dir, *last, flags, Mode::empty()) {
                    Ok(target) => target,
                    Err(Errno::LOOP) => return Err(WriteRefusal::Link),
                    Err(e) => return Err(failed(e)),
                };
                let stat = fstat(&target).map_err(failed)?;
                if FileType::from_raw_mode(stat.st_mode) != FileType::RegularFile {
                    return Err(WriteRefusal::NotPlainFile);
                }
                Some((File::from(target), stat))
            }
            _ => return Err(WriteRefusal::NotPlainFile),
        },
        Err(Errno::NOENT) => None,
        Err(e) => return Err(failed(e)),
    };
    let create =
        OFlags::CREATE | OFlags::EXCL | OFlags::WRONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let mut made = None;
    for n in 0..TEMPORARY_TRIES {
        let name = temporary_name(last, n);
        match openat(&dir, &name, create, Mode::from_raw_mode(0o600)) {
            Ok(file) => {
                made = Some((File::from(file), name));
                break;
            }
            Err(Errno::EXIST) => {}
            // No right to create files in the folder: write in place. Not atomic, a
            // failure midway (disk full) can cut the file short.
            Err(e @ (Errno::ACCESS | Errno::PERM)) => {
                let Some((mut target, _)) = existing else {
                    return Err(failed(e));
                };
                return target
                    .set_len(0)
                    .and_then(|()| target.write_all(bytes))
                    .and_then(|()| target.sync_all())
                    .map_err(WriteRefusal::Failed);
            }
            Err(e) => return Err(failed(e)),
        }
    }
    let Some((mut temporary, name)) = made else {
        return Err(WriteRefusal::Failed(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "no free name for a temporary file",
        )));
    };
    let written = (|| {
        temporary.write_all(bytes)?;
        temporary.sync_all()?;
        let mode = match &existing {
            Some((target, stat)) => {
                // Keep group and owner where allowed (owner only works as root); before
                // the mode, since changing them may clear setuid bits.
                let _ = std::os::unix::fs::fchown(&temporary, None, Some(stat.st_gid));
                let _ = std::os::unix::fs::fchown(&temporary, Some(stat.st_uid), None);
                copy_xattrs(target, &temporary);
                // Without setuid, setgid and sticky bit: the new file belongs to whoever
                // writes it.
                u32::from(stat.st_mode) & 0o777
            }
            None => 0o644,
        };
        temporary.set_permissions(std::fs::Permissions::from_mode(mode))?;
        renameat(&dir, &name, &dir, *last).map_err(io::Error::from)
    })();
    if let Err(e) = written {
        let _ = unlinkat(&dir, &name, AtFlags::empty());
        return Err(WriteRefusal::Failed(e));
    }
    Ok(())
}

/// Copies the extended attributes (Finder tags, ...) of `from` to `to`; failures are
/// ignored.
#[cfg(any(target_vendor = "apple", target_os = "linux"))]
fn copy_xattrs(from: &File, to: &File) {
    use xattr::FileExt as _;

    let Ok(names) = from.list_xattr() else { return };
    for name in names {
        if let Ok(Some(value)) = from.get_xattr(&name) {
            let _ = to.set_xattr(&name, &value);
        }
    }
}

/// [`create_folder_below`] in the folder opened part by part.
#[cfg(any(target_vendor = "apple", target_os = "linux"))]
fn create_folder_at(root: &Path, parts: &[&OsStr]) -> Result<(), WriteRefusal> {
    use rustix::fs::{Mode, mkdirat};
    use rustix::io::Errno;

    let Some((last, way)) = parts.split_last() else {
        return Err(WriteRefusal::NotPlainFile);
    };
    let dir = open_way(root, way)?;
    match mkdirat(&dir, *last, Mode::from_raw_mode(0o755)) {
        Ok(()) | Err(Errno::EXIST) => {}
        Err(e) => return Err(WriteRefusal::Failed(io::Error::from(e))),
    }
    // What lies there now must be a folder, no link.
    open_way(root, parts)?;
    Ok(())
}

/// [`replace_below`] where the system cannot open part by part: check each part, then
/// replace.
#[cfg(any(test, not(any(target_vendor = "apple", target_os = "linux"))))]
fn replace_checked(root: &Path, parts: &[&OsStr], bytes: &[u8]) -> Result<(), WriteRefusal> {
    use std::io::Write as _;

    let Some((last, way)) = parts.split_last() else {
        return Err(WriteRefusal::NotPlainFile);
    };
    let dir = checked_way(root, way)?;
    let target = dir.join(last);
    let existing = match std::fs::symlink_metadata(&target) {
        Ok(meta) if meta.file_type().is_symlink() => return Err(WriteRefusal::Link),
        Ok(meta) if !meta.is_file() => return Err(WriteRefusal::NotPlainFile),
        Ok(meta) => {
            // Respect a write-protected file: replacing it would bypass that.
            std::fs::OpenOptions::new()
                .append(true)
                .open(&target)
                .map_err(WriteRefusal::Failed)?;
            Some(meta)
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(WriteRefusal::Failed(e)),
    };
    let mut made = None;
    for n in 0..TEMPORARY_TRIES {
        let path = dir.join(temporary_name(last, n));
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(file) => {
                made = Some((file, path));
                break;
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied && existing.is_some() => {
                return std::fs::write(&target, bytes).map_err(WriteRefusal::Failed);
            }
            Err(e) => return Err(WriteRefusal::Failed(e)),
        }
    }
    let Some((mut temporary, path)) = made else {
        return Err(WriteRefusal::Failed(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "no free name for a temporary file",
        )));
    };
    let written = (|| {
        temporary.write_all(bytes)?;
        temporary.sync_all()?;
        if let Some(meta) = &existing {
            #[allow(unused_mut, reason = "changed on Unix only")]
            let mut rights = meta.permissions();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt as _;
                // Without setuid, setgid and sticky bit, as on macOS and Linux.
                rights.set_mode(rights.mode() & 0o777);
            }
            temporary.set_permissions(rights)?;
        }
        drop(temporary);
        std::fs::rename(&path, &target)
    })();
    if let Err(e) = written {
        let _ = std::fs::remove_file(&path);
        return Err(WriteRefusal::Failed(e));
    }
    Ok(())
}

/// [`create_folder_below`] where the system cannot open part by part.
#[cfg(any(test, not(any(target_vendor = "apple", target_os = "linux"))))]
fn create_folder_checked(root: &Path, parts: &[&OsStr]) -> Result<(), WriteRefusal> {
    let Some((last, way)) = parts.split_last() else {
        return Err(WriteRefusal::NotPlainFile);
    };
    let folder = checked_way(root, way)?.join(last);
    match std::fs::create_dir(&folder) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(WriteRefusal::Failed(e)),
    }
    checked_way(root, parts).map(drop)
}

/// The folder at the end of `way` below `root`, each part checked to be a folder and no
/// link.
#[cfg(any(test, not(any(target_vendor = "apple", target_os = "linux"))))]
fn checked_way(root: &Path, way: &[&OsStr]) -> Result<std::path::PathBuf, WriteRefusal> {
    let mut path = root.to_path_buf();
    for part in way {
        path.push(part);
        let meta = std::fs::symlink_metadata(&path).map_err(WriteRefusal::Failed)?;
        if meta.file_type().is_symlink() {
            return Err(WriteRefusal::Link);
        }
        if !meta.is_dir() {
            return Err(WriteRefusal::NotPlainFile);
        }
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::io::Read as _;
    use std::path::Path;

    use super::{OpenRefusal, normal_parts, open_below, open_checked};

    fn series() -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("tempdir");
        fs::create_dir_all(dir.path().join("baende/b/manuskript")).expect("folder");
        fs::write(dir.path().join("baende/b/manuskript/01.md"), "Eins.\n").expect("file");
        dir
    }

    fn text(result: Result<std::fs::File, OpenRefusal>) -> String {
        let mut text = String::new();
        result
            .expect("opened")
            .read_to_string(&mut text)
            .expect("read");
        text
    }

    #[test]
    fn an_ordinary_file_is_opened() {
        let dir = series();
        let path = Path::new("baende/b/manuskript/01.md");
        assert_eq!(text(open_below(dir.path(), path)), "Eins.\n");
        let parts = normal_parts(path).expect("parts");
        assert_eq!(text(open_checked(dir.path(), &parts)), "Eins.\n");
    }

    #[test]
    fn a_path_that_leaves_the_folder_or_is_empty_is_refused() {
        let dir = series();
        for path in [
            "baende/../baende/b/manuskript/01.md",
            "",
            "/etc/hosts",
            "./x",
        ] {
            assert!(
                matches!(
                    open_below(dir.path(), Path::new(path)),
                    Err(OpenRefusal::NotPlainFile)
                ),
                "{path}"
            );
        }
    }

    #[test]
    fn a_folder_is_no_plain_file() {
        let dir = series();
        assert!(matches!(
            open_below(dir.path(), Path::new("baende/b")),
            Err(OpenRefusal::NotPlainFile)
        ));
    }

    #[test]
    fn nothing_at_the_path_is_unreadable() {
        let dir = series();
        for path in ["baende/b/manuskript/02.md", "baende/c/manuskript/01.md"] {
            match open_below(dir.path(), Path::new(path)) {
                Err(OpenRefusal::Unreadable(e)) => {
                    assert_eq!(e.kind(), std::io::ErrorKind::NotFound, "{path}");
                }
                other => panic!("{path}: {other:?}"),
            }
        }
    }

    #[cfg(unix)]
    mod unix {
        use std::fs;
        use std::os::unix::fs::symlink;
        use std::path::Path;
        use std::sync::mpsc;
        use std::thread;
        use std::time::Duration;

        use std::os::unix::fs::PermissionsExt as _;

        use super::super::{
            OpenRefusal, WriteRefusal, create_folder_below, create_folder_checked, normal_parts,
            open_below, open_checked, replace_below, replace_checked,
        };
        use super::series;

        /// Names of temporary files left in `dir`.
        fn leftovers(dir: &Path) -> Vec<String> {
            fs::read_dir(dir)
                .expect("read dir")
                .filter_map(Result::ok)
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| n.ends_with(".amiscara-tmp"))
                .collect()
        }

        fn mode(path: &Path) -> u32 {
            fs::metadata(path).expect("metadata").permissions().mode() & 0o7777
        }

        #[test]
        fn a_link_as_the_file_is_not_followed() {
            let dir = series();
            let outside = tempfile::tempdir().expect("tempdir");
            fs::write(outside.path().join("fremd.md"), "Fremd.\n").expect("file");
            symlink(
                outside.path().join("fremd.md"),
                dir.path().join("baende/b/manuskript/02.md"),
            )
            .expect("link");
            let path = Path::new("baende/b/manuskript/02.md");
            assert!(matches!(
                open_below(dir.path(), path),
                Err(OpenRefusal::Link)
            ));
            let parts = normal_parts(path).expect("parts");
            assert!(matches!(
                open_checked(dir.path(), &parts),
                Err(OpenRefusal::Link)
            ));
        }

        #[test]
        fn a_link_as_a_folder_on_the_way_is_not_followed() {
            let dir = series();
            let outside = tempfile::tempdir().expect("tempdir");
            fs::create_dir(outside.path().join("manuskript")).expect("folder");
            fs::write(outside.path().join("manuskript/01.md"), "Fremd.\n").expect("file");
            fs::remove_dir_all(dir.path().join("baende/b/manuskript")).expect("remove");
            symlink(
                outside.path().join("manuskript"),
                dir.path().join("baende/b/manuskript"),
            )
            .expect("link");
            let path = Path::new("baende/b/manuskript/01.md");
            assert!(matches!(
                open_below(dir.path(), path),
                Err(OpenRefusal::Link)
            ));
            let parts = normal_parts(path).expect("parts");
            assert!(matches!(
                open_checked(dir.path(), &parts),
                Err(OpenRefusal::Link)
            ));
        }

        #[test]
        fn the_root_may_be_a_link() {
            let dir = series();
            let other = tempfile::tempdir().expect("tempdir");
            let root = other.path().join("reihe");
            symlink(dir.path(), &root).expect("link");
            let file = open_below(&root, Path::new("baende/b/manuskript/01.md"));
            assert_eq!(super::text(file), "Eins.\n");
        }

        #[test]
        fn a_pipe_is_refused_without_waiting() {
            let dir = series();
            let pipe = dir.path().join("baende/b/manuskript/02.md");
            let made = std::process::Command::new("mkfifo")
                .arg(&pipe)
                .status()
                .expect("mkfifo");
            assert!(made.success());
            let root = dir.path().to_path_buf();
            let (send, receive) = mpsc::channel();
            thread::spawn(move || {
                let refused = matches!(
                    open_below(&root, Path::new("baende/b/manuskript/02.md")),
                    Err(OpenRefusal::NotPlainFile)
                );
                let _ = send.send(refused);
            });
            let refused = receive
                .recv_timeout(Duration::from_secs(5))
                .expect("opening a pipe must not block");
            assert!(refused);
        }

        #[test]
        fn a_file_is_replaced_and_keeps_its_rights() {
            let dir = series();
            let file = dir.path().join("baende/b/manuskript/01.md");
            fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).expect("mode");
            let path = Path::new("baende/b/manuskript/01.md");
            replace_below(dir.path(), path, b"Zwei.\n").expect("replaced");
            assert_eq!(fs::read_to_string(&file).expect("read"), "Zwei.\n");
            assert_eq!(mode(&file), 0o600);
            let parts = normal_parts(path).expect("parts");
            replace_checked(dir.path(), &parts, b"Drei.\n").expect("replaced");
            assert_eq!(fs::read_to_string(&file).expect("read"), "Drei.\n");
            assert_eq!(mode(&file), 0o600);
            assert!(leftovers(&dir.path().join("baende/b/manuskript")).is_empty());
        }

        #[test]
        fn a_missing_file_is_created_with_the_usual_rights() {
            let dir = series();
            replace_below(
                dir.path(),
                Path::new("baende/b/manuskript/02.md"),
                b"Neu.\n",
            )
            .expect("created");
            let file = dir.path().join("baende/b/manuskript/02.md");
            assert_eq!(fs::read_to_string(&file).expect("read"), "Neu.\n");
            assert_eq!(mode(&file), 0o644);
            let parts = normal_parts(Path::new("baende/b/manuskript/03.md")).expect("parts");
            replace_checked(dir.path(), &parts, b"Neu.\n").expect("created");
            assert!(dir.path().join("baende/b/manuskript/03.md").is_file());
        }

        #[test]
        fn a_write_protected_file_is_not_replaced() {
            let dir = series();
            let file = dir.path().join("baende/b/manuskript/01.md");
            fs::set_permissions(&file, fs::Permissions::from_mode(0o400)).expect("mode");
            // Root may write anyway.
            if fs::OpenOptions::new().append(true).open(&file).is_ok() {
                return;
            }
            assert!(matches!(
                replace_below(dir.path(), Path::new("baende/b/manuskript/01.md"), b"X"),
                Err(WriteRefusal::Failed(_))
            ));
            assert_eq!(fs::read_to_string(&file).expect("read"), "Eins.\n");
        }

        #[test]
        fn nothing_is_written_through_a_link_as_the_file() {
            let dir = series();
            let outside = tempfile::tempdir().expect("tempdir");
            fs::write(outside.path().join("fremd.md"), "Fremd.\n").expect("file");
            symlink(
                outside.path().join("fremd.md"),
                dir.path().join("baende/b/manuskript/02.md"),
            )
            .expect("link");
            let path = Path::new("baende/b/manuskript/02.md");
            assert!(matches!(
                replace_below(dir.path(), path, b"X"),
                Err(WriteRefusal::Link)
            ));
            let parts = normal_parts(path).expect("parts");
            assert!(matches!(
                replace_checked(dir.path(), &parts, b"X"),
                Err(WriteRefusal::Link)
            ));
            assert_eq!(
                fs::read_to_string(outside.path().join("fremd.md")).expect("read"),
                "Fremd.\n"
            );
            assert!(leftovers(&dir.path().join("baende/b/manuskript")).is_empty());
        }

        #[test]
        fn nothing_is_written_through_a_link_as_a_folder_on_the_way() {
            let dir = series();
            let outside = tempfile::tempdir().expect("tempdir");
            fs::create_dir(outside.path().join("manuskript")).expect("folder");
            fs::write(outside.path().join("manuskript/01.md"), "Fremd.\n").expect("file");
            fs::remove_dir_all(dir.path().join("baende/b/manuskript")).expect("remove");
            symlink(
                outside.path().join("manuskript"),
                dir.path().join("baende/b/manuskript"),
            )
            .expect("link");
            let path = Path::new("baende/b/manuskript/01.md");
            assert!(matches!(
                replace_below(dir.path(), path, b"X"),
                Err(WriteRefusal::Link)
            ));
            let parts = normal_parts(path).expect("parts");
            assert!(matches!(
                replace_checked(dir.path(), &parts, b"X"),
                Err(WriteRefusal::Link)
            ));
            assert_eq!(
                fs::read_to_string(outside.path().join("manuskript/01.md")).expect("read"),
                "Fremd.\n"
            );
            assert!(leftovers(&outside.path().join("manuskript")).is_empty());
        }

        #[test]
        fn a_folder_or_a_path_out_is_no_plain_file_to_replace() {
            let dir = series();
            for path in ["baende/b", "baende/b/manuskript/01.md/x", "../x", ""] {
                assert!(
                    matches!(
                        replace_below(dir.path(), Path::new(path), b"X"),
                        Err(WriteRefusal::NotPlainFile)
                    ),
                    "{path}"
                );
            }
        }

        #[test]
        fn a_pipe_is_not_replaced_and_does_not_block() {
            let dir = series();
            let pipe = dir.path().join("baende/b/manuskript/02.md");
            let made = std::process::Command::new("mkfifo")
                .arg(&pipe)
                .status()
                .expect("mkfifo");
            assert!(made.success());
            let root = dir.path().to_path_buf();
            let (send, receive) = mpsc::channel();
            thread::spawn(move || {
                let refused = matches!(
                    replace_below(&root, Path::new("baende/b/manuskript/02.md"), b"X"),
                    Err(WriteRefusal::NotPlainFile)
                );
                let _ = send.send(refused);
            });
            let refused = receive
                .recv_timeout(Duration::from_secs(5))
                .expect("replacing a pipe must not block");
            assert!(refused);
            assert!(leftovers(&dir.path().join("baende/b/manuskript")).is_empty());
        }

        #[test]
        fn a_folder_is_created_once_and_never_through_a_link() {
            let dir = series();
            let path = Path::new("baende/b/notizen");
            create_folder_below(dir.path(), path).expect("created");
            create_folder_below(dir.path(), path).expect("there already");
            assert_eq!(mode(&dir.path().join("baende/b/notizen")) & 0o700, 0o700);
            let parts = normal_parts(Path::new("baende/b/mehr")).expect("parts");
            create_folder_checked(dir.path(), &parts).expect("created");
            assert!(dir.path().join("baende/b/mehr").is_dir());

            let outside = tempfile::tempdir().expect("tempdir");
            symlink(outside.path(), dir.path().join("pruefung")).expect("link");
            assert!(matches!(
                create_folder_below(dir.path(), Path::new("pruefung")),
                Err(WriteRefusal::Link)
            ));
            let parts = normal_parts(Path::new("pruefung")).expect("parts");
            assert!(matches!(
                create_folder_checked(dir.path(), &parts),
                Err(WriteRefusal::Link)
            ));
            fs::write(dir.path().join("datei"), "x").expect("file");
            assert!(matches!(
                create_folder_below(dir.path(), Path::new("datei")),
                Err(WriteRefusal::NotPlainFile)
            ));
        }

        #[test]
        fn setuid_setgid_and_sticky_bit_are_dropped() {
            let dir = series();
            let file = dir.path().join("baende/b/manuskript/01.md");
            let path = Path::new("baende/b/manuskript/01.md");
            let parts = normal_parts(path).expect("parts");
            for replace in [
                |root: &Path, parts: &[&std::ffi::OsStr]| {
                    replace_below(root, &parts.iter().collect::<std::path::PathBuf>(), b"X")
                },
                |root: &Path, parts: &[&std::ffi::OsStr]| replace_checked(root, parts, b"X"),
            ] {
                fs::set_permissions(&file, fs::Permissions::from_mode(0o4640)).expect("mode");
                if mode(&file) != 0o4640 {
                    // The system refused the bit; nothing to test.
                    return;
                }
                replace(dir.path(), &parts).expect("replaced");
                assert_eq!(mode(&file), 0o640);
            }
        }

        #[test]
        fn group_and_extended_attributes_are_kept() {
            use std::os::unix::fs::MetadataExt as _;

            let dir = series();
            let file = dir.path().join("baende/b/manuskript/01.md");
            let gid = fs::metadata(&file).expect("metadata").gid();
            // Not every file system keeps extended attributes.
            let tagged = xattr::set(&file, "user.amiscara.test", b"rot").is_ok();
            replace_below(dir.path(), Path::new("baende/b/manuskript/01.md"), b"X")
                .expect("replaced");
            assert_eq!(fs::metadata(&file).expect("metadata").gid(), gid);
            if tagged {
                assert_eq!(
                    xattr::get(&file, "user.amiscara.test").expect("read"),
                    Some(b"rot".to_vec())
                );
            }
        }

        #[test]
        fn without_the_right_to_create_files_the_file_is_written_in_place() {
            let dir = series();
            let folder = dir.path().join("baende/b/manuskript");
            fs::set_permissions(&folder, fs::Permissions::from_mode(0o555)).expect("mode");
            // Root may create files anyway.
            let probe = folder.join("probe");
            if fs::write(&probe, "").is_ok() {
                let _ = fs::remove_file(&probe);
                fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).expect("mode");
                return;
            }
            let path = Path::new("baende/b/manuskript/01.md");
            let written = replace_below(dir.path(), path, b"Zwei.\n");
            let parts = normal_parts(path).expect("parts");
            let checked = replace_checked(dir.path(), &parts, b"Drei.\n");
            let text = fs::read_to_string(folder.join("01.md")).expect("read");
            let new = replace_below(dir.path(), Path::new("baende/b/manuskript/02.md"), b"X");
            fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).expect("mode");
            written.expect("written in place");
            checked.expect("written in place");
            assert_eq!(text, "Drei.\n");
            assert!(matches!(new, Err(WriteRefusal::Failed(_))));
            assert!(leftovers(&folder).is_empty());
        }
    }
}
