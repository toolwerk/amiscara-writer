//! Checking relative links and anchors against the files on disk.
//!
//! [`check_document`] checks one document, [`check_folder`] all Markdown
//! files of a folder. A relative path starts at the folder of the document,
//! a path starting with `/` at the root folder (without one it is not
//! checked). Upper and lower case of every part of the path must match the
//! name on disk, also where the file system does not care.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::thread;

use writer_markdown::links::{self, Files, LinkFinding, Lookup};

use crate::document::read_text;

/// Endings of Markdown files, whose anchors are checked.
const MARKDOWN_EXTENSIONS: [&str; 5] = ["md", "markdown", "mdown", "mkd", "mkdn"];

/// Result of [`check_folder`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FolderCheck {
    /// Files with findings, relative to the root, sorted by path.
    pub files: Vec<(PathBuf, Vec<LinkFinding>)>,
    /// Files that could not be read.
    pub skipped_files: usize,
}

/// Checks the links of `text`, the document at `path`; `root` is the
/// folder for paths starting with `/`. A link to the document itself sees
/// the anchors of `text`. Findings in document order.
#[must_use]
pub fn check_document(path: &Path, text: &str, root: Option<&Path>) -> Vec<LinkFinding> {
    let cache = Cache::default();
    cache.set_text(path, text);
    check_with(path, text, root, &cache)
}

/// Checks the Markdown files `files` (relative to `root`). The document at
/// `open` (absolute path) is checked with the given text instead of the file,
/// and links of other files to it see the anchors of that text.
#[must_use]
pub fn check_folder(root: &Path, files: &[PathBuf], open: Option<(&Path, &str)>) -> FolderCheck {
    if files.is_empty() {
        return FolderCheck::default();
    }
    let open = open.map(|(path, text)| (canonical(path), text));
    // Links of other files to the open document see its current anchors.
    let open_file = open.as_ref().and_then(|(open_path, text)| {
        files
            .iter()
            .map(|rel| root.join(rel))
            .find(|path| canonical(path) == *open_path)
            .map(|path| (path, links::anchors(text)))
    });
    let threads = thread::available_parallelism()
        .map(usize::from)
        .unwrap_or(1)
        .min(files.len());
    let chunk_size = files.len().div_ceil(threads);

    let parts: Vec<FolderCheck> = thread::scope(|scope| {
        let handles: Vec<_> = files
            .chunks(chunk_size)
            .map(|chunk| {
                let open = open.as_ref().map(|(p, t)| (p.as_path(), *t));
                let open_file = open_file.as_ref();
                let handle = scope.spawn(move || check_files(root, chunk, open, open_file));
                (handle, chunk.len())
            })
            .collect();
        // A thread that panicked checked none of its files reliably.
        handles
            .into_iter()
            .map(|(handle, len)| {
                handle.join().unwrap_or(FolderCheck {
                    files: Vec::new(),
                    skipped_files: len,
                })
            })
            .collect()
    });

    let mut result = FolderCheck::default();
    for part in parts {
        result.files.extend(part.files);
        result.skipped_files += part.skipped_files;
    }
    result.files.sort_by(|a, b| a.0.cmp(&b.0));
    result
}

fn check_files(
    root: &Path,
    files: &[PathBuf],
    open: Option<(&Path, &str)>,
    open_file: Option<&(PathBuf, Vec<String>)>,
) -> FolderCheck {
    let cache = Cache::default();
    if let Some((path, anchors)) = open_file {
        cache.set_anchors(path, anchors.clone());
    }
    let mut result = FolderCheck::default();
    for rel in files {
        let path = root.join(rel);
        let own;
        let text = match open {
            Some((open_path, text)) if canonical(&path) == open_path => text,
            _ => match read_text(&path) {
                Ok(t) => {
                    own = t;
                    own.as_str()
                }
                Err(_) => {
                    result.skipped_files += 1;
                    continue;
                }
            },
        };
        let findings = check_with(&path, text, Some(root), &cache);
        if !findings.is_empty() {
            result.files.push((rel.clone(), findings));
        }
    }
    result
}

fn check_with(path: &Path, text: &str, root: Option<&Path>, cache: &Cache) -> Vec<LinkFinding> {
    let disk = Disk {
        folder: path.parent().unwrap_or(Path::new("")).to_path_buf(),
        root,
        cache,
    };
    links::check(text, &disk)
}

fn canonical(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// What has been read during one check, so each file and folder is read once.
#[derive(Default)]
struct Cache {
    /// Names in a folder; `None` if it cannot be listed.
    names: RefCell<HashMap<PathBuf, Option<Vec<String>>>>,
    /// Anchors of a Markdown file; `None` if it cannot be read.
    anchors: RefCell<HashMap<PathBuf, Option<Vec<String>>>>,
}

impl Cache {
    fn names(&self, folder: &Path) -> Option<Vec<String>> {
        self.names
            .borrow_mut()
            .entry(folder.to_path_buf())
            .or_insert_with(|| {
                fs::read_dir(folder).ok().map(|entries| {
                    entries
                        .filter_map(|e| e.ok()?.file_name().into_string().ok())
                        .collect()
                })
            })
            .clone()
    }

    /// Takes `text` as the content of `file` instead of what is on disk.
    fn set_text(&self, file: &Path, text: &str) {
        self.set_anchors(file, links::anchors(text));
    }

    fn set_anchors(&self, file: &Path, anchors: Vec<String>) {
        self.anchors
            .borrow_mut()
            .insert(file.to_path_buf(), Some(anchors));
    }

    fn anchors(&self, file: &Path) -> Option<Vec<String>> {
        self.anchors
            .borrow_mut()
            .entry(file.to_path_buf())
            .or_insert_with(|| read_text(file).ok().map(|t| links::anchors(&t)))
            .clone()
    }
}

struct Disk<'a> {
    folder: PathBuf,
    root: Option<&'a Path>,
    cache: &'a Cache,
}

impl Files for Disk<'_> {
    fn lookup(&self, path: &str) -> Lookup {
        let (mut current, rel, rooted) = match path.strip_prefix('/') {
            Some(rest) => match self.root {
                Some(root) => (root.to_path_buf(), rest, true),
                None => return Lookup::Unchecked,
            },
            None => (self.folder.clone(), path, false),
        };
        let mut full = current.clone();
        for part in rel.split('/') {
            match part {
                "" | "." => {}
                ".." => {
                    full.pop();
                }
                name => full.push(name),
            }
        }
        let meta = match fs::metadata(&full) {
            Ok(meta) => meta,
            // No permission: the file may well be there.
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
                return Lookup::Unchecked;
            }
            Err(_) => return Lookup::Missing,
        };
        // `file.md/` names a folder that is not there.
        if !meta.is_dir() && rel.ends_with('/') {
            return Lookup::Missing;
        }

        // Upper and lower case of each part as written against the disk.
        let mut written: Vec<String> = Vec::new();
        let mut mismatch = false;
        for part in rel.split('/') {
            match part {
                "" | "." => written.push(part.to_owned()),
                ".." => {
                    current.pop();
                    written.push(part.to_owned());
                }
                name => {
                    let actual = self.cache.names(&current).and_then(|names| {
                        if names.iter().any(|n| n == name) {
                            return None;
                        }
                        let lower = name.to_lowercase();
                        names.into_iter().find(|n| n.to_lowercase() == lower)
                    });
                    match actual {
                        Some(actual) => {
                            mismatch = true;
                            written.push(actual);
                        }
                        None => written.push(name.to_owned()),
                    }
                    current.push(name);
                }
            }
        }
        if mismatch {
            let joined = written.join("/");
            return Lookup::CaseMismatch(if rooted { format!("/{joined}") } else { joined });
        }

        if meta.is_dir() {
            return Lookup::Folder;
        }
        let markdown = full.extension().and_then(OsStr::to_str).is_some_and(|ext| {
            MARKDOWN_EXTENSIONS
                .iter()
                .any(|known| ext.eq_ignore_ascii_case(known))
        });
        Lookup::File {
            anchors: if markdown {
                self.cache.anchors(&full)
            } else {
                None
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{check_document, check_folder};
    use crate::settings::tests::TempDir;
    use std::fs;
    use std::path::{Path, PathBuf};
    use writer_markdown::links::LinkProblem;

    fn write(dir: &Path, rel: &str, text: &str) -> PathBuf {
        let path = dir.join(rel);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("folder");
        }
        fs::write(&path, text).expect("write");
        path
    }

    fn problems(path: &Path, text: &str, root: Option<&Path>) -> Vec<LinkProblem> {
        check_document(path, text, root)
            .into_iter()
            .map(|f| f.problem)
            .collect()
    }

    #[test]
    fn files_folders_and_parent_paths() {
        let dir = TempDir::new("links-files");
        write(&dir.0, "notes/other.md", "# Teil eins\n");
        write(&dir.0, "assets/bild.png", "png");
        let doc = write(&dir.0, "notes/doc.md", "");
        let text = "[a](other.md#teil-eins) [b](../assets/bild.png) [c](../assets) [d](./other.md) [e](fehlt.md) [f](other.md#fehlt)\n";
        assert_eq!(
            problems(&doc, text, None),
            [LinkProblem::MissingFile, LinkProblem::MissingAnchorInFile]
        );
    }

    #[test]
    fn paths_from_the_root() {
        let dir = TempDir::new("links-root");
        write(&dir.0, "top.md", "");
        let doc = write(&dir.0, "a/b/doc.md", "");
        let text = "[a](/top.md) [b](/weg.md)\n";
        assert!(problems(&doc, text, None).is_empty());
        assert_eq!(
            problems(&doc, text, Some(&dir.0)),
            [LinkProblem::MissingFile]
        );
    }

    #[test]
    fn anchors_in_files_in_other_encodings() {
        let dir = TempDir::new("links-encoding");
        // Windows-1252 for "Über".
        fs::write(dir.0.join("alt.md"), b"# \xdcber\n").expect("write");
        let doc = write(&dir.0, "doc.md", "");
        assert!(problems(&doc, "[a](alt.md#über)\n", None).is_empty());
    }

    #[test]
    fn upper_and_lower_case_must_match() {
        let dir = TempDir::new("links-case");
        write(&dir.0, "Notes/Read.md", "");
        let doc = write(&dir.0, "doc.md", "");
        let found = check_document(&doc, "[a](notes/READ.md) [b](Notes/Read.md)\n", None);
        let insensitive = fs::metadata(dir.0.join("NOTES/read.md")).is_ok();
        let expected = if insensitive {
            LinkProblem::CaseMismatch {
                actual: "Notes/Read.md".to_owned(),
            }
        } else {
            LinkProblem::MissingFile
        };
        assert_eq!(
            found.into_iter().map(|f| f.problem).collect::<Vec<_>>(),
            [expected]
        );
    }

    #[test]
    fn folder_with_open_text_and_unreadable_file() {
        let dir = TempDir::new("links-folder");
        write(&dir.0, "gut.md", "[a](b/zwei.md)\n");
        write(&dir.0, "b/zwei.md", "[a](../weg.md) [b](#fehlt)\n");
        let open = write(&dir.0, "offen.md", "[a](gut.md)\n");
        fs::write(dir.0.join("kaputt.md"), b"\x00\xc3\x00\xff").expect("write");
        let files: Vec<PathBuf> = ["b/zwei.md", "gut.md", "kaputt.md", "offen.md"]
            .iter()
            .map(PathBuf::from)
            .collect();
        let result = check_folder(&dir.0, &files, Some((&open, "[x](nicht-da.md)\n")));
        let paths: Vec<_> = result
            .files
            .iter()
            .map(|(p, f)| (p.clone(), f.len()))
            .collect();
        assert_eq!(
            paths,
            [
                (PathBuf::from("b/zwei.md"), 2),
                (PathBuf::from("offen.md"), 1)
            ]
        );
        assert_eq!(result.skipped_files, 1);
        assert_eq!(result.files[1].1[0].target, "nicht-da.md");
    }

    #[test]
    fn anchors_of_the_open_document_come_from_its_text() {
        let dir = TempDir::new("links-open-anchors");
        let doc = write(&dir.0, "doc.md", "# Alt\n");
        write(&dir.0, "other.md", "[a](doc.md#neu)\n");
        let text = "# Alt\n\n## Neu\n\n[a](#neu) [b](doc.md#neu)\n";
        assert!(problems(&doc, text, None).is_empty());
        let files = [PathBuf::from("doc.md"), PathBuf::from("other.md")];
        let result = check_folder(&dir.0, &files, Some((&doc, text)));
        assert!(result.files.is_empty(), "{:?}", result.files);
    }

    #[test]
    fn a_file_is_no_folder() {
        let dir = TempDir::new("links-not-folder");
        write(&dir.0, "a.md", "");
        let doc = write(&dir.0, "doc.md", "");
        assert_eq!(
            problems(&doc, "[x](a.md/b.md) [y](a.md/)\n", None),
            [LinkProblem::MissingFile, LinkProblem::MissingFile]
        );
    }

    #[cfg(unix)]
    #[test]
    fn unreadable_folder_is_not_checked() {
        use std::os::unix::fs::PermissionsExt;
        let dir = TempDir::new("links-no-permission");
        write(&dir.0, "zu/a.md", "");
        let doc = write(&dir.0, "doc.md", "");
        let locked = dir.0.join("zu");
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).expect("chmod");
        // Running as root reads the folder anyway; then there is nothing to test.
        let readable = fs::metadata(locked.join("a.md")).is_ok();
        let found = problems(&doc, "[x](zu/a.md) [y](zu/weg.md)\n", None);
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).expect("chmod");
        if !readable {
            assert!(found.is_empty(), "{found:?}");
        }
    }

    #[test]
    fn empty_folder() {
        let dir = TempDir::new("links-empty");
        let result = check_folder(&dir.0, &[], None);
        assert!(result.files.is_empty());
        assert_eq!(result.skipped_files, 0);
    }
}
