//! Snippets and document templates: Markdown files in `snippets/` and
//! `templates/` inside the configuration folder (see `docs/vorlagen.md`).
//! A snippet is inserted at the cursor, a template becomes a new document.
//!
//! Placeholders in both:
//!
//! - `{document}`: name of the document without extension
//! - `{date}`: local date as `2026-11-10`
//! - `{time}`: local time as `14:32`
//! - `{cursor}`: where the cursor lands (the first one counts, further
//!   ones are removed)
//!
//! Unknown placeholders stay as they are. Values are inserted as they are
//! and not replaced again.

use std::fmt;
use std::fs;
use std::path::Path;

use chrono::{Local, NaiveDateTime};

use crate::document::write_atomic;

/// Folder of the snippets inside the configuration folder.
pub const SNIPPETS_DIR: &str = "snippets";
/// Folder of the document templates inside the configuration folder.
pub const TEMPLATES_DIR: &str = "templates";
/// Largest snippet or template read, in bytes.
pub const MAX_BYTES: u64 = 1024 * 1024;

/// Which folder a file comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Text inserted at the cursor (`snippets/`).
    Snippet,
    /// Start of a new document (`templates/`).
    Template,
}

impl Kind {
    fn dir(self) -> &'static str {
        match self {
            Self::Snippet => SNIPPETS_DIR,
            Self::Template => TEMPLATES_DIR,
        }
    }
}

/// A snippet or template to choose from. `id` is the file name (with
/// `.md`), `name` is shown to the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnippetInfo {
    pub id: String,
    pub name: String,
}

/// Error while reading a snippet or creating a document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SnippetError {
    /// The ID is not a plain `.md` file name.
    InvalidId(String),
    /// The file could not be read.
    Read(String),
    /// The file is not UTF-8.
    NotText,
    /// Larger than [`MAX_BYTES`].
    TooLarge,
    /// The document could not be written.
    Write(String),
}

impl fmt::Display for SnippetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidId(id) => write!(f, "„{id}“ ist keine Markdown-Datei im Ordner."),
            Self::Read(message) => write!(f, "Die Datei konnte nicht gelesen werden: {message}"),
            Self::NotText => f.write_str("Die Datei ist nicht in UTF-8 kodiert."),
            Self::TooLarge => write!(
                f,
                "Die Datei ist größer als {} MB.",
                MAX_BYTES / (1024 * 1024)
            ),
            Self::Write(message) => {
                write!(f, "Das Dokument konnte nicht angelegt werden: {message}")
            }
        }
    }
}

impl std::error::Error for SnippetError {}

/// Text with the placeholders replaced and the cursor position in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Expanded {
    pub text: String,
    /// Cursor in UTF-16 code units of `text` (editor positions); the
    /// length of `text` without `{cursor}`.
    pub cursor: u32,
}

fn has_md_extension(name: &str) -> bool {
    Path::new(name)
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("md"))
}

/// A plain `.md` file name: not hidden, no `/`, `\`, `:` or `..`.
/// Listing and reading use the same rule.
fn is_valid_id(id: &str) -> bool {
    !id.starts_with('.')
        && !id.contains(['/', '\\', ':'])
        && !id.contains("..")
        && has_md_extension(id)
}

/// The regular `*.md` files of the folder (extension in any case, hidden
/// files left out, not recursive), sorted by name without regard to case.
/// A missing or unreadable folder gives an empty list.
#[must_use]
pub fn list(config_dir: &Path, kind: Kind) -> Vec<SnippetInfo> {
    let mut found: Vec<SnippetInfo> = fs::read_dir(config_dir.join(kind.dir()))
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                // Follows symlinks, so linked files count as files.
                .filter(|entry| fs::metadata(entry.path()).is_ok_and(|m| m.is_file()))
                .filter_map(|entry| entry.file_name().into_string().ok())
                .filter(|file| is_valid_id(file))
                .filter_map(|file| {
                    let name = Path::new(&file).file_stem()?.to_str()?.to_owned();
                    Some(SnippetInfo { id: file, name })
                })
                .collect()
        })
        .unwrap_or_default();
    found.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.id.cmp(&b.id))
    });
    found
}

/// Reads the file `id` from the folder of `kind`: UTF-8 (a byte order mark
/// falls away), line endings become `\n`. A snippet loses one final line
/// break, because editors append it; a template keeps it.
///
/// # Errors
///
/// [`SnippetError::InvalidId`], [`SnippetError::TooLarge`],
/// [`SnippetError::Read`] and [`SnippetError::NotText`].
pub fn read(config_dir: &Path, kind: Kind, id: &str) -> Result<String, SnippetError> {
    if !is_valid_id(id) {
        return Err(SnippetError::InvalidId(id.to_owned()));
    }
    let path = config_dir.join(kind.dir()).join(id);
    let read_error = |e: std::io::Error| SnippetError::Read(format!("„{id}“: {e}"));
    let metadata = fs::metadata(&path).map_err(read_error)?;
    if metadata.len() > MAX_BYTES {
        return Err(SnippetError::TooLarge);
    }
    let bytes = fs::read(&path).map_err(read_error)?;
    let text = String::from_utf8(bytes).map_err(|_| SnippetError::NotText)?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    let mut text = text.replace("\r\n", "\n").replace('\r', "\n");
    if kind == Kind::Snippet && text.ends_with('\n') {
        text.pop();
    }
    Ok(text)
}

/// Values for the placeholders.
struct Placeholders {
    document: String,
    date: String,
    time: String,
}

impl Placeholders {
    fn new(document_path: &Path, now: NaiveDateTime) -> Self {
        Self {
            document: document_path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default(),
            date: now.format("%Y-%m-%d").to_string(),
            time: now.format("%H:%M").to_string(),
        }
    }

    fn expand(&self, text: &str) -> Expanded {
        let mut out = String::with_capacity(text.len());
        let mut cursor: Option<usize> = None;
        let mut rest = text;
        while let Some(start) = rest.find('{') {
            out.push_str(&rest[..start]);
            rest = &rest[start..];
            if let Some(tail) = rest.strip_prefix("{document}") {
                out.push_str(&self.document);
                rest = tail;
            } else if let Some(tail) = rest.strip_prefix("{date}") {
                out.push_str(&self.date);
                rest = tail;
            } else if let Some(tail) = rest.strip_prefix("{time}") {
                out.push_str(&self.time);
                rest = tail;
            } else if let Some(tail) = rest.strip_prefix("{cursor}") {
                if cursor.is_none() {
                    cursor = Some(out.encode_utf16().count());
                }
                rest = tail;
            } else {
                out.push('{');
                rest = &rest[1..];
            }
        }
        out.push_str(rest);
        let cursor = cursor.unwrap_or_else(|| out.encode_utf16().count());
        Expanded {
            text: out,
            cursor: u32::try_from(cursor).unwrap_or(u32::MAX),
        }
    }
}

/// Replaces the placeholders in `text`; `document_path` gives `{document}`.
#[must_use]
pub fn expand(text: &str, document_path: &Path, now: NaiveDateTime) -> Expanded {
    Placeholders::new(document_path, now).expand(text)
}

/// Reads the snippet `id` and replaces its placeholders.
///
/// # Errors
///
/// As [`read`].
pub fn expand_snippet(
    config_dir: &Path,
    id: &str,
    document_path: &Path,
    now: NaiveDateTime,
) -> Result<Expanded, SnippetError> {
    let text = read(config_dir, Kind::Snippet, id)?;
    Ok(expand(&text, document_path, now))
}

/// [`expand_snippet`] with the current local time.
///
/// # Errors
///
/// As [`read`].
pub fn expand_snippet_now(
    config_dir: &Path,
    id: &str,
    document_path: &Path,
) -> Result<Expanded, SnippetError> {
    expand_snippet(config_dir, id, document_path, Local::now().naive_local())
}

/// Writes `text` as UTF-8 to `path` and replaces a file that is there (the
/// save dialog asked already).
///
/// # Errors
///
/// [`SnippetError::Write`], also if a symbolic link lies at `path`: nothing is written
/// through it.
pub fn create_document(path: &Path, text: &str) -> Result<(), SnippetError> {
    write_atomic(path, text.as_bytes()).map_err(|e| SnippetError::Write(e.to_string()))
}

/// Creates the document at `path` from the template `id` with the
/// placeholders replaced and returns the cursor position (UTF-16).
///
/// # Errors
///
/// As [`read`] and [`create_document`]; nothing is written if the template
/// cannot be read.
pub fn create_from_template(
    config_dir: &Path,
    id: &str,
    path: &Path,
    now: NaiveDateTime,
) -> Result<u32, SnippetError> {
    let text = read(config_dir, Kind::Template, id)?;
    let expanded = expand(&text, path, now);
    create_document(path, &expanded.text)?;
    Ok(expanded.cursor)
}

/// [`create_from_template`] with the current local time.
///
/// # Errors
///
/// As [`create_from_template`].
pub fn create_from_template_now(
    config_dir: &Path,
    id: &str,
    path: &Path,
) -> Result<u32, SnippetError> {
    create_from_template(config_dir, id, path, Local::now().naive_local())
}

#[cfg(test)]
mod tests {
    use super::{
        Kind, SnippetError, create_document, create_from_template, expand, expand_snippet, list,
        read,
    };
    use crate::settings::tests::TempDir;
    use chrono::{NaiveDate, NaiveDateTime};
    use std::fs;
    use std::path::Path;

    fn now() -> NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 11, 10)
            .and_then(|d| d.and_hms_opt(14, 32, 5))
            .expect("date")
    }

    fn ids(list: &[super::SnippetInfo]) -> Vec<&str> {
        list.iter().map(|s| s.id.as_str()).collect()
    }

    #[cfg(unix)]
    #[test]
    fn no_document_is_created_through_a_link() {
        let dir = TempDir::new("snip-link");
        fs::create_dir_all(&dir.0).expect("folder");
        let (target, link) = (dir.0.join("privat.md"), dir.0.join("neu.md"));
        std::os::unix::fs::symlink(&target, &link).expect("link");
        assert!(matches!(
            create_document(&link, "x"),
            Err(SnippetError::Write(_))
        ));
        assert!(!target.exists());
        fs::write(&target, "alt").expect("target");
        assert!(create_document(&link, "x").is_err());
        assert_eq!(fs::read_to_string(&target).expect("target"), "alt");
    }

    #[test]
    fn missing_folder_gives_empty_list() {
        let dir = TempDir::new("snip-missing");
        assert!(list(&dir.0, Kind::Snippet).is_empty());
        assert!(list(&dir.0, Kind::Template).is_empty());
    }

    #[test]
    fn list_is_sorted_and_filtered() {
        let dir = TempDir::new("snip-list");
        let folder = dir.0.join("snippets");
        fs::create_dir_all(folder.join("ordner.md")).expect("dir");
        for file in ["zebra.md", "Apfel.MD", "birne.md", ".versteckt.md", "x.txt"] {
            fs::write(folder.join(file), "x").expect("write");
        }
        fs::create_dir_all(folder.join("sub")).expect("dir");
        fs::write(folder.join("sub/tief.md"), "x").expect("write");
        let found = list(&dir.0, Kind::Snippet);
        assert_eq!(ids(&found), ["Apfel.MD", "birne.md", "zebra.md"]);
        assert_eq!(found[0].name, "Apfel");
        // The other kind has its own folder.
        assert!(list(&dir.0, Kind::Template).is_empty());
    }

    #[test]
    fn read_normalizes_and_trims_snippet_only() {
        let dir = TempDir::new("snip-read");
        for kind in ["snippets", "templates"] {
            fs::create_dir_all(dir.0.join(kind)).expect("dir");
            fs::write(dir.0.join(kind).join("a.md"), "\u{feff}a\r\nb\rc\n").expect("write");
        }
        assert_eq!(
            read(&dir.0, Kind::Snippet, "a.md").as_deref(),
            Ok("a\nb\nc")
        );
        assert_eq!(
            read(&dir.0, Kind::Template, "a.md").as_deref(),
            Ok("a\nb\nc\n")
        );
    }

    #[test]
    fn read_rejects_bad_files() {
        let dir = TempDir::new("snip-bad");
        let folder = dir.0.join("snippets");
        fs::create_dir_all(&folder).expect("dir");
        fs::write(dir.0.join("geheim.md"), "g").expect("write");
        fs::write(folder.join("kaputt.md"), [0xFF, 0xFE, 0x00]).expect("write");
        fs::write(
            folder.join("gross.md"),
            vec![b'a'; usize::try_from(super::MAX_BYTES).expect("fits") + 1],
        )
        .expect("write");
        for id in [
            "../geheim.md",
            "a/b.md",
            "a\\b.md",
            "c:d.md",
            ".h.md",
            "a.txt",
            "",
        ] {
            assert!(
                matches!(
                    read(&dir.0, Kind::Snippet, id),
                    Err(SnippetError::InvalidId(_))
                ),
                "{id}"
            );
        }
        assert_eq!(
            read(&dir.0, Kind::Snippet, "kaputt.md"),
            Err(SnippetError::NotText)
        );
        assert_eq!(
            read(&dir.0, Kind::Snippet, "gross.md"),
            Err(SnippetError::TooLarge)
        );
        assert!(matches!(
            read(&dir.0, Kind::Snippet, "fehlt.md"),
            Err(SnippetError::Read(_))
        ));
    }

    #[test]
    fn placeholders_are_replaced() {
        let out = expand(
            "{document} am {date} um {time}: {unbekannt} {",
            Path::new("/x/Notiz.md"),
            now(),
        );
        assert_eq!(out.text, "Notiz am 2026-11-10 um 14:32: {unbekannt} {");
        // No `{cursor}`: the cursor lands at the end.
        assert_eq!(out.cursor, 43);
    }

    #[test]
    fn first_cursor_counts_in_utf16_units() {
        let out = expand("😀é{cursor}a{cursor}b", Path::new("n.md"), now());
        assert_eq!(out.text, "😀éab");
        // The emoji is two UTF-16 units, é one.
        assert_eq!(out.cursor, 3);
    }

    #[test]
    fn values_are_not_replaced_again() {
        let out = expand("{document}|{cursor}", Path::new("{date}.md"), now());
        assert_eq!(out.text, "{date}|");
        assert_eq!(out.cursor, 7);
    }

    #[test]
    fn snippet_is_read_and_expanded() {
        let dir = TempDir::new("snip-expand");
        let folder = dir.0.join("snippets");
        fs::create_dir_all(&folder).expect("dir");
        fs::write(
            folder.join("Signatur.md"),
            "Gruß, {document} am {date}{cursor}\n",
        )
        .expect("write");
        let out =
            expand_snippet(&dir.0, "Signatur.md", Path::new("/x/Brief.md"), now()).expect("expand");
        assert_eq!(out.text, "Gruß, Brief am 2026-11-10");
        assert_eq!(out.cursor, 25);
    }

    #[test]
    fn template_creates_document_and_returns_cursor() {
        let dir = TempDir::new("snip-template");
        let folder = dir.0.join("templates");
        fs::create_dir_all(&folder).expect("dir");
        fs::write(
            folder.join("Tag.md"),
            "---\ndate: {date}\n---\n# {document}\n\n{cursor}\n",
        )
        .expect("write");
        let target = dir.0.join("test.md");
        fs::write(&target, "alt").expect("write");
        let cursor = create_from_template(&dir.0, "Tag.md", &target, now()).expect("create");
        let text = fs::read_to_string(&target).expect("read");
        assert_eq!(text, "---\ndate: 2026-11-10\n---\n# test\n\n\n");
        assert_eq!(cursor, 33);

        let missing = dir.0.join("neu.md");
        assert!(create_from_template(&dir.0, "fehlt.md", &missing, now()).is_err());
        assert!(!missing.exists());
    }

    #[test]
    fn empty_document_is_an_empty_file() {
        let dir = TempDir::new("snip-empty");
        let target = dir.0.join("leer.md");
        create_document(&target, "").expect("create");
        assert_eq!(fs::read(&target).expect("read"), b"");
    }
}
