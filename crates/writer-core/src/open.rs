//! Opening a file below a folder without following a link on the way.
//!
//! On macOS and Linux every part of the path is opened from the folder before it, with
//! no link followed, and the kind is checked at the file that is already open; nothing
//! can be swapped between check and read. A pipe does not block the opening. Other
//! systems lack the calls for that; there each part is checked first and the file opened
//! afterwards.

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
    /// The system refused, e.g. because nothing lies at the path.
    Unreadable(io::Error),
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

/// [`open_below`] part by part from the open folder before it.
#[cfg(any(target_vendor = "apple", target_os = "linux"))]
fn open_at(root: &Path, parts: &[&OsStr]) -> Result<File, OpenRefusal> {
    use std::os::fd::OwnedFd;

    use rustix::fs::{AtFlags, FileType, Mode, OFlags, fcntl_getfl, fcntl_setfl, fstat, open};
    use rustix::fs::{openat, statat};
    use rustix::io::Errno;

    let unreadable = |e: Errno| OpenRefusal::Unreadable(io::Error::from(e));
    let folder = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC;
    let Some((last, way)) = parts.split_last() else {
        return Err(OpenRefusal::NotPlainFile);
    };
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

        use super::super::{OpenRefusal, normal_parts, open_below, open_checked};
        use super::series;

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
    }
}
