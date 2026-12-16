//! Renaming a file or folder without ever replacing what lies at the target.

use std::fs;
use std::io::ErrorKind;
use std::path::Path;

/// Renames `source` to `target` and never replaces an existing entry:
/// a taken `target` gives [`ErrorKind::AlreadyExists`]. On macOS and Linux
/// the system checks and renames in one step. Where the file system cannot
/// do that (e.g. SMB, exFAT) and on other systems, the target is checked
/// right before renaming; a file that appears in between is replaced there.
///
/// # Errors
///
/// [`ErrorKind::AlreadyExists`] if `target` is taken, else the error of the system.
pub fn rename_exclusive(source: &Path, target: &Path) -> std::io::Result<()> {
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

#[cfg(test)]
mod tests {
    use std::fs;
    use std::io::ErrorKind;

    use super::{rename_checked, rename_exclusive};

    #[test]
    fn rename_exclusive_never_replaces() {
        let dir = tempfile::tempdir().expect("temp dir");
        let (a, b) = (dir.path().join("a.md"), dir.path().join("b.md"));
        fs::write(&a, "a").expect("write");
        fs::write(&b, "b").expect("write");
        let err = rename_exclusive(&a, &b).expect_err("target is taken");
        assert_eq!(err.kind(), ErrorKind::AlreadyExists);
        assert_eq!(fs::read_to_string(&a).expect("read"), "a");
        assert_eq!(fs::read_to_string(&b).expect("read"), "b");
        let err = rename_checked(&a, &b).expect_err("target is taken");
        assert_eq!(err.kind(), ErrorKind::AlreadyExists);
        assert_eq!(fs::read_to_string(&b).expect("read"), "b");
    }

    #[test]
    fn rename_exclusive_moves_to_a_free_name() {
        let dir = tempfile::tempdir().expect("temp dir");
        let (a, b) = (dir.path().join("a.md"), dir.path().join("b.md"));
        fs::write(&a, "a").expect("write");
        rename_exclusive(&a, &b).expect("rename");
        assert!(!a.exists());
        assert_eq!(fs::read_to_string(&b).expect("read"), "a");
    }
}
