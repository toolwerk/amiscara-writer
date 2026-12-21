//! Opening, replacing and creating a file or folder below a folder without following a
//! link on the way, by path. A shorthand for [`OpenDir`], which does the work: on macOS
//! and Linux every part of the path is opened from the folder before it, with no link
//! followed, and the kind is checked at the file that is already open. Other systems
//! lack the calls for that; there each part is checked right before it is used.

use std::ffi::OsStr;
use std::fs::File;
use std::io;
use std::path::{Component, Path, PathBuf};

use crate::dir::OpenDir;

/// The message for [`OpenRefusal::SecondName`], as the editor and versions word it.
pub const SECOND_NAME_MESSAGE: &str =
    "Die Datei hat einen zweiten Namen (eine harte Verknüpfung), Writer liest sie nicht.";

/// Why [`open_below`] gives no file.
#[derive(Debug)]
pub enum OpenRefusal {
    /// A part of the path is a link.
    Link,
    /// The path is no ordinary file: a folder, a pipe, a device, a path that leaves the
    /// folder or a part on the way that is no folder.
    NotPlainFile,
    /// The file is larger than allowed (only [`OpenDir::read`] and
    /// [`OpenDir::replace`]).
    TooLarge,
    /// The file has a second name (a hard link), which may lie outside the folder. Only
    /// when a file is opened for reading, and only on macOS, Linux and other Unix
    /// systems; Windows lacks the call to count the names of a file.
    SecondName,
    /// The system refused, e.g. because nothing lies at the path.
    Unreadable(io::Error),
}

/// Why [`replace_below`], [`create_folder_below`], [`OpenDir::write`] or
/// [`OpenDir::create_folder`] wrote nothing.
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
            OpenRefusal::Link | OpenRefusal::SecondName => Self::Link,
            OpenRefusal::NotPlainFile | OpenRefusal::TooLarge => Self::NotPlainFile,
            OpenRefusal::Unreadable(e) => Self::Failed(e),
        }
    }
}

/// Opens the ordinary file at `relative` below `root` for reading.
///
/// `root` itself may be a link. `relative` must consist of normal parts only (no `..`,
/// no root, not empty), each valid UTF-8; none of them may be a link. A pipe is refused
/// without waiting for someone to write into it. The folders are opened with
/// [`OpenDir`].
///
/// # Errors
///
/// [`OpenRefusal::Link`] for a link on the way, [`OpenRefusal::NotPlainFile`] for
/// anything that is no ordinary file, [`OpenRefusal::SecondName`] for a file with a
/// second name, else [`OpenRefusal::Unreadable`] with the error of the system.
pub fn open_below(root: &Path, relative: &Path) -> Result<File, OpenRefusal> {
    let (way, name) = split(relative).ok_or(OpenRefusal::NotPlainFile)?;
    OpenDir::below(root, &way)?.open(name)
}

/// The folders of `relative` and its last part, if all parts are normal, the last is
/// valid UTF-8 and there is at least one.
fn split(relative: &Path) -> Option<(PathBuf, &str)> {
    let mut parts = normal_parts(relative)?;
    let name = parts.pop()?.to_str()?;
    Some((parts.iter().collect(), name))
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

/// Replaces the ordinary file at `relative` below `root` with `bytes`, or creates it.
///
/// `root` itself may be a link; no part of `relative` may be one, and `relative` must
/// consist of normal parts only. Writes with [`OpenDir::write`] in the folder opened
/// with [`OpenDir`]: a reader never sees half of the file, rights (without setuid,
/// setgid and sticky bit), group, owner where allowed and extended attributes stay, a
/// new file gets `rw-r--r--`, a write-protected file is not replaced, and without the
/// right to create files in the folder an existing file is written in place.
///
/// # Errors
///
/// [`WriteRefusal::Link`] for a link on the way or at the file,
/// [`WriteRefusal::NotPlainFile`] for anything that is no ordinary file, else
/// [`WriteRefusal::Failed`] with the error of the system. Nothing is written then.
pub fn replace_below(root: &Path, relative: &Path, bytes: &[u8]) -> Result<(), WriteRefusal> {
    let (way, name) = split(relative).ok_or(WriteRefusal::NotPlainFile)?;
    OpenDir::below(root, &way)?.write(name, bytes)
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
    let (way, name) = split(relative).ok_or(WriteRefusal::NotPlainFile)?;
    OpenDir::below(root, &way)?
        .create_folder(name, false)
        .map(drop)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::io::Read as _;
    use std::path::Path;

    use super::{OpenRefusal, open_below};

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
            OpenRefusal, WriteRefusal, create_folder_below, open_below, replace_below,
        };
        use super::series;
        use crate::dir::put_by_path;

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
            put_by_path(&file, b"Drei.\n").expect("replaced");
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
            let other = dir.path().join("baende/b/manuskript/03.md");
            put_by_path(&other, b"Neu.\n").expect("created");
            assert_eq!(mode(&other), 0o644);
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

            let outside = tempfile::tempdir().expect("tempdir");
            symlink(outside.path(), dir.path().join("pruefung")).expect("link");
            assert!(matches!(
                create_folder_below(dir.path(), Path::new("pruefung")),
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
            for by_path in [false, true] {
                if !crate::dir::mark_special(&file) {
                    // The system refused the bits; nothing to test.
                    return;
                }
                if by_path {
                    put_by_path(&file, b"X").expect("replaced");
                } else {
                    replace_below(dir.path(), path, b"X").expect("replaced");
                }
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
            let checked = put_by_path(&folder.join("01.md"), b"Drei.\n");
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
