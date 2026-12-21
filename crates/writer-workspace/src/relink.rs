//! Renaming or moving a file or folder together with the links to it.
//!
//! First [`Workspace::preview_rename`] or [`Workspace::preview_move`]
//! lists every link that changes, with the link before and after, and
//! changes nothing. Then [`Workspace::rename_relinked`] renames or moves
//! the entry and changes the links of the preview, only in files that are
//! still as they were at the preview.
//!
//! Markdown links, images and link reference definitions follow the rules
//! of the link check: a path with `/` in front counts from the root, upper
//! and lower case must match. A link that only matches with other case is
//! left alone. Wikilinks and embeds follow [`Workspace::resolve`]: a
//! wikilink changes when it would lead elsewhere afterwards, also one to
//! another file that the new name would take over.

use std::collections::HashMap;
use std::fmt;
use std::fs;
use std::path::{Component, Path, PathBuf};

use unicode_normalization::UnicodeNormalization;
use writer_core::Document;
use writer_markdown::Span;
use writer_markdown::relink::{Target, targets};

use crate::links::{LineCursor, resolve_in};
use crate::replace::{hash, read_file};
use crate::search::in_parallel;
use crate::tree::{State, is_markdown};
use crate::{EntryMap, LinkSyntax, Workspace, WorkspaceError};

/// One link that changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelinkChange {
    /// Line of the start of the link, from 1.
    pub line: usize,
    /// The whole link as it is.
    pub before: String,
    /// The whole link as it will be.
    pub after: String,
    /// The path within the text (as [`writer_core::Document::text`] gives
    /// it, or the text given as open), in bytes.
    pub bytes: Span,
    /// The path in editor units (UTF-16 code units, a line break counts
    /// as one).
    pub editor: Span,
    /// The new path.
    pub insert: String,
}

/// The links of one file that change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelinkFile {
    /// Path before renaming, relative to the root.
    pub path: PathBuf,
    /// Path after renaming (differs when the file itself is moved).
    pub new_path: PathBuf,
    /// Hash of the file as read for the preview; the file is left alone
    /// if it no longer matches. For an open document whose text differs
    /// from the file it never matches.
    pub content_hash: u64,
    /// In the order of the text.
    pub changes: Vec<RelinkChange>,
}

/// Result of [`Workspace::preview_rename`] and [`Workspace::preview_move`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RelinkPreview {
    /// The entry before, relative to the root.
    pub from: PathBuf,
    /// The entry after.
    pub to: PathBuf,
    /// Files with links that change, sorted by path.
    pub files: Vec<RelinkFile>,
    /// Markdown files not read: unreadable, not UTF-8 or over 32 MiB.
    pub skipped: usize,
    /// Files with a wikilink that would lead elsewhere afterwards and
    /// cannot be written so it does not; it stays as it is.
    pub ambiguous: Vec<PathBuf>,
}

impl RelinkPreview {
    /// Number of links that change.
    #[must_use]
    pub fn link_count(&self) -> usize {
        self.files.iter().map(|f| f.changes.len()).sum()
    }
}

/// Why the links of a file were not changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RelinkError {
    /// The file changed since the preview; it was left alone.
    ChangedSincePreview,
    /// The file could not be read or written.
    Document(String),
}

impl fmt::Display for RelinkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ChangedSincePreview => f.write_str("seit der Vorschau geändert"),
            Self::Document(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for RelinkError {}

/// What happened to the links of one file in [`Workspace::rename_relinked`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RelinkOutcome {
    /// Path of the file after renaming, relative to the root.
    pub path: PathBuf,
    /// Number of links changed, or why the file was left alone.
    pub result: Result<usize, RelinkError>,
}

impl Workspace {
    /// Lists the links that change when the file or folder at `path`
    /// gets the name `new_name`, without changing anything. `open` is the
    /// open document (path relative to the root and its current text),
    /// read instead of the file.
    ///
    /// # Errors
    ///
    /// Like [`Workspace::rename`]: [`WorkspaceError::InvalidName`],
    /// [`WorkspaceError::Exists`] or [`WorkspaceError::Write`] if `path`
    /// does not exist.
    pub fn preview_rename(
        &self,
        path: &Path,
        new_name: &str,
        open: Option<(PathBuf, String)>,
    ) -> Result<RelinkPreview, WorkspaceError> {
        let to = self.rename_target(path, new_name)?;
        self.check_rename_free(path, &to)?;
        Ok(self.relink_preview(path, &to, open.as_ref()))
    }

    /// Like [`Workspace::preview_rename`] for moving the file or folder at
    /// `from` to `to` (relative to the root, also into another folder).
    /// The relative links in the moved files change with it.
    ///
    /// # Errors
    ///
    /// [`WorkspaceError::InvalidName`] if a path is the root, leaves the
    /// workspace or is hidden, `to` lies below `from` or its folder is no
    /// folder of the tree; [`WorkspaceError::Exists`] if `to` is taken;
    /// [`WorkspaceError::Write`] if `from` does not exist.
    pub fn preview_move(
        &self,
        from: &Path,
        to: &Path,
        open: Option<(PathBuf, String)>,
    ) -> Result<RelinkPreview, WorkspaceError> {
        self.check_move(from, to)?;
        Ok(self.relink_preview(from, to, open.as_ref()))
    }

    /// Renames or moves the entry of `preview` and changes its links,
    /// except in the file `skip` (path before renaming, e.g. the open
    /// document, which takes the changes in the editor).
    ///
    /// A file that changed since the preview is left alone and reported
    /// as [`RelinkError::ChangedSincePreview`].
    ///
    /// # Errors
    ///
    /// Those of renaming or moving; then nothing has changed.
    pub fn rename_relinked(
        &self,
        preview: &RelinkPreview,
        skip: Option<&Path>,
    ) -> Result<Vec<RelinkOutcome>, WorkspaceError> {
        if preview.from != preview.to {
            self.move_entry(&preview.from, &preview.to)?;
        }
        Ok(preview
            .files
            .iter()
            .filter(|file| Some(file.path.as_path()) != skip)
            .map(|file| RelinkOutcome {
                path: file.new_path.clone(),
                result: self.relink_file(file),
            })
            .collect())
    }

    fn relink_preview(
        &self,
        from: &Path,
        to: &Path,
        open: Option<&(PathBuf, String)>,
    ) -> RelinkPreview {
        let mut preview = RelinkPreview {
            from: from.to_path_buf(),
            to: to.to_path_buf(),
            ..RelinkPreview::default()
        };
        if from == to {
            return preview;
        }
        // Copies of the tree before and after: the files are read without
        // holding the lock of the tree.
        let entries = self.state().entries().clone();
        let moved: EntryMap = entries
            .iter()
            .map(|(path, kind)| (map_path(path, from, to), *kind))
            .collect();
        let before = State::new(entries);
        let after = State::new(moved);
        let trees = Trees {
            root: self.root(),
            before_keys: nfc_keys(&before),
            before,
            after,
            from,
            to,
        };
        let files = trees.before.markdown().to_vec();
        let root = self.root();
        let parts = in_parallel(&files, |chunk| {
            let mut found = Vec::new();
            let mut skipped = 0;
            for rel in chunk {
                match trees.file(root, rel, open) {
                    Some(file) => found.push(file),
                    None => skipped += 1,
                }
            }
            (found, skipped)
        });
        for (found, skipped) in parts {
            preview.skipped += skipped;
            for (file, ambiguous) in found {
                if ambiguous {
                    preview.ambiguous.push(file.path.clone());
                }
                if !file.changes.is_empty() {
                    preview.files.push(file);
                }
            }
        }
        preview.files.sort_by(|a, b| a.path.cmp(&b.path));
        preview.ambiguous.sort();
        preview
    }

    fn relink_file(&self, file: &RelinkFile) -> Result<usize, RelinkError> {
        let path = self.root().join(&file.new_path);
        let error = |e: &dyn fmt::Display| RelinkError::Document(e.to_string());
        // Open first, then compare: a change between the two makes the
        // hash differ or lets the save below notice it.
        let document = Document::open(&path).map_err(|e| error(&e))?;
        let bytes = fs::read(&path).map_err(|e| error(&e))?;
        if hash(&bytes) != file.content_hash {
            return Err(RelinkError::ChangedSincePreview);
        }
        let text = document.text();
        let new_text = apply(&text, &file.changes).ok_or(RelinkError::ChangedSincePreview)?;
        document.save(&new_text, false).map_err(|e| error(&e))?;
        Ok(file.changes.len())
    }
}

/// `text` with every change, built in one pass so that many changes take
/// linear time; `None` if a change does not fit the text.
fn apply(text: &str, changes: &[RelinkChange]) -> Option<String> {
    let mut changes: Vec<&RelinkChange> = changes.iter().collect();
    changes.sort_by_key(|c| c.bytes.start);
    let mut out = String::with_capacity(text.len());
    let mut done = 0;
    for change in changes {
        text.get(change.bytes.start..change.bytes.end)?;
        out.push_str(text.get(done..change.bytes.start)?);
        out.push_str(&change.insert);
        done = change.bytes.end;
    }
    out.push_str(&text[done..]);
    Some(out)
}

/// `path` after `from` became `to`: `to` for `from`, the rest kept for
/// paths below it, others unchanged.
fn map_path(path: &Path, from: &Path, to: &Path) -> PathBuf {
    match path.strip_prefix(from) {
        Ok(rest) if rest.as_os_str().is_empty() => to.to_path_buf(),
        Ok(rest) => to.join(rest),
        Err(_) => path.to_path_buf(),
    }
}

/// Composed form (NFC) of a path with `/` between the parts, the key for
/// comparing Markdown paths.
fn nfc_key(path: &Path) -> String {
    let parts: Vec<String> = path
        .components()
        .map(|part| part.as_os_str().to_string_lossy().nfc().collect())
        .collect();
    parts.join("/")
}

/// The tree before and after renaming.
struct Trees<'a> {
    root: &'a Path,
    before: State,
    after: State,
    before_keys: HashMap<String, PathBuf>,
    from: &'a Path,
    to: &'a Path,
}

/// A link that would lead elsewhere and cannot be written so it does not.
struct Ambiguous;

impl Trees<'_> {
    /// `path` with its start spelled like `from` if it lies inside `from`
    /// when compared in NFC; `None` otherwise.
    fn in_from(&self, path: &Path) -> Option<PathBuf> {
        let from: Vec<_> = self.from.components().collect();
        let parts: Vec<_> = path.components().collect();
        let same = parts.len() >= from.len()
            && from.iter().zip(&parts).all(|(a, b)| {
                nfc_key(Path::new(a.as_os_str())) == nfc_key(Path::new(b.as_os_str()))
            });
        same.then(|| {
            let mut out = self.from.to_path_buf();
            out.extend(&parts[from.len()..]);
            out
        })
    }

    fn map(&self, path: &Path) -> PathBuf {
        map_path(path, self.from, self.to)
    }

    /// The changes of the Markdown file `rel` and whether it has an
    /// ambiguous wikilink; `None` if it cannot be read.
    fn file(
        &self,
        root: &Path,
        rel: &Path,
        open: Option<&(PathBuf, String)>,
    ) -> Option<(RelinkFile, bool)> {
        let disk = read_file(&root.join(rel));
        let (content_hash, text) = match open {
            Some((path, text)) if path == rel => {
                // Matches only if the file holds the open text.
                let hash = disk
                    .filter(|(_, disk)| disk == text)
                    .map_or(0, |(hash, _)| hash);
                (hash, text.clone())
            }
            _ => disk?,
        };
        let new_rel = self.map(rel);
        let mut ambiguous = false;
        let mut changes = Vec::new();
        // Targets are in document order, as the cursor needs them.
        let mut cursor = LineCursor::new(&text);
        for target in targets(&text) {
            let start = target.link.bytes.start;
            let line = cursor.place(start, start).0.line;
            let insert = if target.kind.is_wiki() {
                self.wiki(rel, &new_rel, &target)
            } else {
                Ok(self.markdown(rel, &new_rel, &target))
            };
            match insert {
                Ok(Some(insert)) => changes.push(change(&text, &target, line, insert)),
                Ok(None) => {}
                Err(Ambiguous) => ambiguous = true,
            }
        }
        Some((
            RelinkFile {
                path: rel.to_path_buf(),
                new_path: new_rel,
                content_hash,
                changes,
            },
            ambiguous,
        ))
    }

    /// New path of a Markdown target in `rel`; `None` if it stays.
    fn markdown(&self, rel: &Path, new_rel: &Path, target: &Target) -> Option<String> {
        let written = target.decoded.as_deref()?;
        let joined = join_link(rel, written)?;
        let old = match exact(&self.before_keys, &joined) {
            Some(old) => old,
            // Not in the tree (hidden, ignored, outside the root): only if
            // the renaming moves it or the file, and only if it is on disk
            // with exactly these names.
            None => {
                // The part inside the renamed entry spelled as in the tree.
                let joined = self.in_from(&joined).unwrap_or(joined);
                let affected = new_rel != rel || joined.starts_with(self.from);
                if !affected || !on_disk(self.root, &joined) {
                    return None;
                }
                joined
            }
        };
        let new = self.map(&old);
        // Still right from the new place of the file (e.g. both moved).
        if join_link(new_rel, written).is_some_and(|path| nfc_key(&path) == nfc_key(&new)) {
            return None;
        }
        let mut path = if written.starts_with('/') {
            format!("/{}", slash_path(&new))
        } else {
            relative(new_rel.parent().unwrap_or(Path::new("")), &new)
        };
        if written.ends_with('/') && !path.ends_with('/') {
            path.push('/');
        }
        Some(encode(
            &path,
            target.angle,
            has_encoded_non_ascii(&target.raw),
        ))
    }

    /// New name of a wikilink or embed in `rel`; `None` if it stays.
    fn wiki(
        &self,
        rel: &Path,
        new_rel: &Path,
        target: &Target,
    ) -> Result<Option<String>, Ambiguous> {
        let name = target.raw.as_str();
        let Some((old, _)) = resolve_in(&self.before, rel, name, LinkSyntax::Wiki) else {
            return Ok(None);
        };
        let new = self.map(&old);
        let leads_to = |written: &str| {
            resolve_in(&self.after, new_rel, written, LinkSyntax::Wiki).map(|(path, _)| path)
        };
        if leads_to(name).as_ref() == Some(&new) {
            return Ok(None);
        }
        // Ending as written; files other than Markdown always with ending.
        let with_ending = !is_markdown(&new) || written_ending(name, &old);
        let short = file_name(&new, with_ending);
        let mut long = slash_path(new.parent().unwrap_or(Path::new("")));
        if !long.is_empty() {
            long.push('/');
        }
        long.push_str(&short);
        // A name written with its folder keeps the folder if it can.
        let candidates = if name.contains('/') {
            [long, short]
        } else {
            [short, long]
        };
        candidates
            .into_iter()
            .find(|c| !c.contains(['|', '#', '[', ']']) && leads_to(c).as_ref() == Some(&new))
            .map(Some)
            .ok_or(Ambiguous)
    }
}

/// The change of `target`, in line `line` of `text`, to the path `insert`.
fn change(text: &str, target: &Target, line: usize, insert: String) -> RelinkChange {
    let link = target.link.bytes;
    let path = target.path.bytes;
    let before = text
        .get(link.start..link.end)
        .unwrap_or_default()
        .to_owned();
    let mut after = before.clone();
    if let Some(range) = path
        .start
        .checked_sub(link.start)
        .map(|start| start..path.end - link.start)
        && after.get(range.clone()).is_some()
    {
        after.replace_range(range, &insert);
    }
    RelinkChange {
        line,
        before,
        after,
        bytes: path,
        editor: target.path.editor,
        insert,
    }
}

/// Path of a Markdown link `written` (decoded) in the file `rel`:
/// from the root with `/` in front, otherwise from the folder of `rel`.
/// A relative path may lead out of the root (`..` in front); `None` for
/// a path from the root that does, and for the root itself.
fn join_link(rel: &Path, written: &str) -> Option<PathBuf> {
    let rooted = written.starts_with('/');
    let mut joined = if rooted {
        PathBuf::new()
    } else {
        rel.parent().map(Path::to_path_buf).unwrap_or_default()
    };
    for part in written.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                let inside = matches!(joined.components().next_back(), Some(Component::Normal(_)));
                if inside {
                    joined.pop();
                } else if rooted {
                    return None;
                } else {
                    joined.push("..");
                }
            }
            part => joined.push(part),
        }
    }
    (!joined.as_os_str().is_empty()).then_some(joined)
}

/// `true` if `path` (relative to `root`, maybe with `..` in front) is on
/// disk with exactly these names, compared in NFC.
fn on_disk(root: &Path, path: &Path) -> bool {
    let mut current = root.to_path_buf();
    for part in path.components() {
        match part {
            Component::ParentDir => {
                current.pop();
            }
            Component::Normal(name) => {
                let wanted: String = name.to_string_lossy().nfc().collect();
                let Ok(entries) = fs::read_dir(&current) else {
                    return false;
                };
                let found = entries
                    .flatten()
                    .map(|e| e.file_name())
                    .find(|n| n.to_string_lossy().nfc().collect::<String>() == wanted);
                match found {
                    Some(actual) => current.push(actual),
                    None => return false,
                }
            }
            _ => return false,
        }
    }
    true
}

/// Entries of a tree by the composed form of their path ([`nfc_key`]):
/// names on disk may come decomposed, links are mostly composed.
fn nfc_keys(tree: &State) -> HashMap<String, PathBuf> {
    tree.entries()
        .keys()
        .map(|path| (nfc_key(path), path.clone()))
        .collect()
}

/// The entry with exactly the parts of `path`, compared in NFC.
fn exact(keys: &HashMap<String, PathBuf>, path: &Path) -> Option<PathBuf> {
    keys.get(&nfc_key(path)).cloned()
}

/// `path` with `/` between the parts.
fn slash_path(path: &Path) -> String {
    let parts: Vec<String> = path
        .components()
        .filter_map(|part| match part {
            Component::Normal(name) => Some(name.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect();
    parts.join("/")
}

/// Path of `target` relative to the folder `base`, both relative to the root.
fn relative(base: &Path, target: &Path) -> String {
    let base: Vec<_> = base.components().collect();
    let parts: Vec<_> = target.components().collect();
    let common = base.iter().zip(&parts).take_while(|(a, b)| a == b).count();
    let mut out: Vec<String> = vec!["..".to_owned(); base.len() - common];
    out.extend(
        parts[common..]
            .iter()
            .map(|part| part.as_os_str().to_string_lossy().into_owned()),
    );
    if out.is_empty() {
        ".".to_owned()
    } else {
        out.join("/")
    }
}

/// Characters written as `%XX` in a Markdown path: those that end it or
/// would be read otherwise (`:` as a scheme, `\\` as an escape). In `<>`
/// blanks and parentheses stay.
fn encode(path: &str, angle: bool, non_ascii: bool) -> String {
    let mut out = String::with_capacity(path.len());
    for c in path.chars() {
        let escape = match c {
            '%' | '<' | '>' | '#' | '?' | ':' | '\\' => true,
            ' ' | '(' | ')' => !angle,
            c => non_ascii && !c.is_ascii(),
        };
        if escape {
            let mut buf = [0; 4];
            for byte in c.encode_utf8(&mut buf).bytes() {
                out.push_str(&format!("%{byte:02X}"));
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// `true` if `raw` holds a percent-encoded byte of a character that is
/// no ASCII (such as `%C3%BC`).
fn has_encoded_non_ascii(raw: &str) -> bool {
    raw.as_bytes().windows(3).any(|w| {
        w[0] == b'%'
            && std::str::from_utf8(&w[1..])
                .ok()
                .and_then(|h| u8::from_str_radix(h, 16).ok())
                .is_some_and(|byte| byte >= 0x80)
    })
}

/// `true` if the wikilink name `written` ends with the ending of `old`.
fn written_ending(written: &str, old: &Path) -> bool {
    let Some(ending) = old.extension() else {
        return false;
    };
    let suffix = format!(".{}", ending.to_string_lossy().to_lowercase());
    written.to_lowercase().ends_with(&suffix)
}

/// File name of `path`, without ending unless `with_ending`.
fn file_name(path: &Path, with_ending: bool) -> String {
    let name = if with_ending {
        path.file_name()
    } else {
        path.file_stem()
    };
    name.map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{TempDir, assert_linear_time};

    fn open(dir: &TempDir) -> Workspace {
        Workspace::open(dir.path()).expect("open")
    }

    fn read(dir: &TempDir, rel: &str) -> String {
        fs::read_to_string(dir.path().join(rel)).expect("read")
    }

    /// Previews renaming `path` to `name` and does it.
    fn rename(ws: &Workspace, path: &str, name: &str) -> (RelinkPreview, Vec<RelinkOutcome>) {
        let preview = ws
            .preview_rename(Path::new(path), name, None)
            .expect("preview");
        let outcomes = ws.rename_relinked(&preview, None).expect("rename");
        (preview, outcomes)
    }

    #[test]
    fn renaming_with_many_links_in_one_line_takes_linear_time() {
        let dir = TempDir::new("relink-long-line");
        dir.write("Ziel.md", "");
        // About 160 KB in one line, then one link in the next line: below the limit on
        // marks, above which the text is plain text without links.
        let count = 160_000 / "[[Ziel]] ".len();
        dir.write("Von.md", "[[Ziel]] ".repeat(count) + "\n[[Ziel]]\n");
        let ws = open(&dir);
        let (preview, outcomes) = rename(&ws, "Ziel.md", "Neu.md");
        assert_eq!(preview.link_count(), count + 1);
        let changes = &preview.files[0].changes;
        assert_eq!((changes[count - 1].line, changes[count].line), (1, 2));
        assert!(outcomes.iter().all(|o| o.result.is_ok()));
        assert_eq!(
            read(&dir, "Von.md"),
            "[[Neu]] ".repeat(count) + "\n[[Neu]]\n"
        );
        assert_linear_time(
            |bytes| {
                let dir = TempDir::new("relink-linear");
                dir.write("Ziel.md", "");
                let links = "[[Ziel]] ".repeat(bytes / "[[Ziel]] ".len());
                dir.write("Von.md", links + "\n[[Ziel]]\n");
                (open(&dir), dir)
            },
            |(ws, _dir)| drop(rename(&ws, "Ziel.md", "Neu.md")),
        );
    }

    #[test]
    fn changes_apply_in_any_order_and_only_where_they_fit() {
        let change = |start, end, insert: &str| RelinkChange {
            line: 1,
            before: String::new(),
            after: String::new(),
            bytes: Span { start, end },
            editor: Span { start, end },
            insert: insert.to_owned(),
        };
        let text = "ab cd ef";
        assert_eq!(
            apply(text, &[change(6, 8, "Z"), change(0, 2, "XYZ")]).as_deref(),
            Some("XYZ cd Z")
        );
        assert_eq!(apply(text, &[]).as_deref(), Some(text));
        // Overlapping, past the end, backwards and inside a character.
        assert_eq!(apply(text, &[change(0, 4, "x"), change(3, 5, "y")]), None);
        assert_eq!(apply(text, &[change(6, 9, "x")]), None);
        assert_eq!(apply(text, &[change(5, 3, "x")]), None);
        assert_eq!(apply("ä", &[change(1, 2, "x")]), None);
    }

    #[test]
    fn renaming_a_file_changes_links_images_definitions_and_wikilinks() {
        let dir = TempDir::new("relink-file");
        dir.write(
            "Notizen/Kapitel 1.md",
            "[weiter](Kapitel%202.md#Ende)\n\n[[Kapitel 2#Ende|Schluss]] ![[Kapitel 2]]\n",
        );
        dir.write("Notizen/Kapitel 2.md", "# Ende\n");
        dir.write(
            "Übersicht.md",
            "[k2]: Notizen/Kapitel%202.md \"Titel\"\n\n[alt](/Notizen/Kapitel%202.md) [b](<Notizen/Kapitel 2.md>)\n",
        );
        let ws = open(&dir);
        let (preview, outcomes) = rename(&ws, "Notizen/Kapitel 2.md", "Einleitung.md");
        assert_eq!(preview.link_count(), 6);
        let first = &preview.files[0];
        assert_eq!(first.changes[0].line, 1);
        assert_eq!(first.changes[0].before, "[weiter](Kapitel%202.md#Ende)");
        assert_eq!(first.changes[0].after, "[weiter](Einleitung.md#Ende)");
        assert_eq!(first.changes[1].after, "[[Einleitung#Ende|Schluss]]");
        let lines: Vec<_> = first.changes.iter().map(|c| c.line).collect();
        assert_eq!(lines, [1, 3, 3]);
        assert!(outcomes.iter().all(|o| o.result.is_ok()));
        assert_eq!(
            read(&dir, "Notizen/Kapitel 1.md"),
            "[weiter](Einleitung.md#Ende)\n\n[[Einleitung#Ende|Schluss]] ![[Einleitung]]\n"
        );
        assert_eq!(
            read(&dir, "Übersicht.md"),
            "[k2]: Notizen/Einleitung.md \"Titel\"\n\n[alt](/Notizen/Einleitung.md) [b](<Notizen/Einleitung.md>)\n"
        );
        assert!(dir.path().join("Notizen/Einleitung.md").exists());
    }

    #[test]
    fn renaming_a_folder_changes_links_to_every_file_in_it() {
        let dir = TempDir::new("relink-folder");
        dir.write("alt/a.md", "[b](b.md) [[b]]\n");
        dir.write("alt/b.md", "");
        dir.write(
            "index.md",
            "[a](alt/a.md) [b](./alt/b.md) [o](alt/) [[alt/b]]\n",
        );
        let ws = open(&dir);
        let (preview, _) = rename(&ws, "alt", "neu");
        // Links within the folder still work and stay.
        assert_eq!(preview.files.len(), 1);
        assert_eq!(
            read(&dir, "index.md"),
            "[a](neu/a.md) [b](neu/b.md) [o](neu/) [[neu/b]]\n"
        );
        assert_eq!(read(&dir, "neu/a.md"), "[b](b.md) [[b]]\n");
    }

    #[test]
    fn moving_a_file_takes_its_relative_links_along() {
        let dir = TempDir::new("relink-move");
        dir.write(
            "a.md",
            "[b](sub/b.md) [c](c.md) [w](https://x.de) [s](#oben) [[c]]\n",
        );
        dir.write("c.md", "[a](a.md)\n");
        dir.write("sub/b.md", "[a](../a.md)\n");
        dir.write("ziel/x.md", "");
        let ws = open(&dir);
        let preview = ws
            .preview_move(Path::new("a.md"), Path::new("ziel/a.md"), None)
            .expect("preview");
        let outcomes = ws.rename_relinked(&preview, None).expect("move");
        assert!(outcomes.iter().all(|o| o.result.is_ok()));
        assert_eq!(
            read(&dir, "ziel/a.md"),
            "[b](../sub/b.md) [c](../c.md) [w](https://x.de) [s](#oben) [[c]]\n"
        );
        assert_eq!(read(&dir, "c.md"), "[a](ziel/a.md)\n");
        assert_eq!(read(&dir, "sub/b.md"), "[a](../ziel/a.md)\n");
        // Every link leads where it led before.
        let leads = |from: &str, target: &str| {
            ws.resolve(Path::new(from), target, LinkSyntax::Markdown)
                .map(|t| t.path)
        };
        assert_eq!(leads("ziel/a.md", "../sub/b.md"), Some("sub/b.md".into()));
        assert_eq!(leads("c.md", "ziel/a.md"), Some("ziel/a.md".into()));
    }

    #[test]
    fn moving_checks_the_target() {
        let dir = TempDir::new("relink-move-check");
        dir.write("a.md", "");
        dir.write("b.md", "");
        dir.write("dir/x.md", "");
        let ws = open(&dir);
        let try_move = |to: &str| {
            ws.preview_move(Path::new("a.md"), Path::new(to), None)
                .map(|_| ())
        };
        assert_eq!(try_move("b.md"), Err(WorkspaceError::Exists));
        assert_eq!(try_move("fehlt/a.md"), Err(WorkspaceError::InvalidName));
        assert_eq!(try_move(".x/a.md"), Err(WorkspaceError::InvalidName));
        assert_eq!(
            ws.preview_move(Path::new("dir"), Path::new("dir/sub"), None)
                .map(|_| ()),
            Err(WorkspaceError::InvalidName)
        );
        assert_eq!(
            ws.preview_rename(Path::new("a.md"), "b.md", None)
                .map(|_| ()),
            Err(WorkspaceError::Exists)
        );
        assert!(try_move("dir/a.md").is_ok());
    }

    #[test]
    fn a_wikilink_another_file_would_take_over_gets_its_folder() {
        let dir = TempDir::new("relink-take-over");
        dir.write("Notizen/Alt.md", "");
        dir.write("Notizen/Liste.md", "[[Ziel]] [[Alt]]\n");
        dir.write("Archiv/Ziel.md", "");
        let ws = open(&dir);
        let (preview, _) = rename(&ws, "Notizen/Alt.md", "Ziel.md");
        assert!(preview.ambiguous.is_empty());
        // `[[Ziel]]` led to Archiv/Ziel.md; next to the list the renamed
        // file would win.
        assert_eq!(read(&dir, "Notizen/Liste.md"), "[[Archiv/Ziel]] [[Ziel]]\n");
    }

    #[test]
    fn a_wikilink_that_cannot_be_written_stays_and_is_reported() {
        let dir = TempDir::new("relink-ambiguous");
        dir.write("a/Alt.md", "");
        dir.write("a/Liste.md", "[[Ziel]]\n");
        dir.write("a/Ziel.md", "");
        let ws = open(&dir);
        // Renaming Ziel.md to a name with `#` cannot be written as wikilink.
        let preview = ws
            .preview_rename(Path::new("a/Ziel.md"), "Ziel#1.md", None)
            .expect("preview");
        assert_eq!(preview.ambiguous, [PathBuf::from("a/Liste.md")]);
        assert!(preview.files.is_empty());
    }

    #[test]
    fn wikilink_keeps_its_ending_and_other_files_keep_theirs() {
        let dir = TempDir::new("relink-endings");
        dir.write("x.md", "[[Alt.md]] [[alt]] ![[Bild.png]]\n");
        dir.write("Alt.md", "");
        dir.write("Bild.png", "");
        let ws = open(&dir);
        rename(&ws, "Alt.md", "Neu.md");
        rename(&ws, "Bild.png", "Foto.png");
        assert_eq!(read(&dir, "x.md"), "[[Neu.md]] [[Neu]] ![[Foto.png]]\n");
    }

    #[test]
    fn percent_encoding_of_the_new_path() {
        let dir = TempDir::new("relink-percent");
        dir.write(
            "x.md",
            "[a](alt.md) [b](<alt.md>) [c](K%C3%A4se.md) [d](Käse.md)\n",
        );
        dir.write("alt.md", "");
        dir.write("Käse.md", "");
        let ws = open(&dir);
        rename(&ws, "alt.md", "Neu (1) 100%.md");
        rename(&ws, "Käse.md", "Wäre.md");
        assert_eq!(
            read(&dir, "x.md"),
            "[a](Neu%20%281%29%20100%25.md) [b](<Neu (1) 100%25.md>) [c](W%C3%A4re.md) [d](Wäre.md)\n"
        );
    }

    #[test]
    fn colon_and_backslash_in_a_new_name_are_encoded() {
        let dir = TempDir::new("relink-colon");
        dir.write("x.md", "[a](alt.md) [b](b.md)\n");
        dir.write("alt.md", "");
        dir.write("b.md", "");
        let ws = open(&dir);
        rename(&ws, "alt.md", "a:b.md");
        rename(&ws, "b.md", "c\\(d.md");
        assert_eq!(read(&dir, "x.md"), "[a](a%3Ab.md) [b](c%5C%28d.md)\n");
        assert_eq!(
            ws.resolve(Path::new("x.md"), "a%3Ab.md", LinkSyntax::Markdown)
                .map(|t| t.path),
            Some(PathBuf::from("a:b.md"))
        );
    }

    #[test]
    fn hidden_entries_in_a_renamed_folder_and_links_out_of_the_root() {
        let dir = TempDir::new("relink-hidden");
        dir.write("ws/alt/.assets/p.png", "");
        dir.write("ws/alt/a.md", "");
        dir.write(
            "ws/x.md",
            "![i](alt/.assets/p.png) [o](../aussen.md) [f](alt/.fehlt.png)\n",
        );
        dir.write("aussen.md", "");
        let ws = Workspace::open(dir.path().join("ws")).expect("open");
        let preview = ws
            .preview_rename(Path::new("alt"), "neu", None)
            .expect("preview");
        assert_eq!(preview.link_count(), 1);
        ws.rename_relinked(&preview, None).expect("rename");
        let text = |rel: &str| fs::read_to_string(dir.path().join("ws").join(rel)).expect("read");
        assert_eq!(
            text("x.md"),
            "![i](neu/.assets/p.png) [o](../aussen.md) [f](alt/.fehlt.png)\n"
        );
        // Moving the file takes the link out of the root along.
        let preview = ws
            .preview_move(Path::new("x.md"), Path::new("neu/x.md"), None)
            .expect("preview");
        ws.rename_relinked(&preview, None).expect("move");
        assert_eq!(
            text("neu/x.md"),
            "![i](.assets/p.png) [o](../../aussen.md) [f](alt/.fehlt.png)\n"
        );
    }

    #[test]
    fn hidden_entry_in_a_decomposed_folder_name() {
        let dir = TempDir::new("relink-hidden-nfd");
        dir.write("Ka\u{308}se/.assets/p.png", "");
        dir.write("Ka\u{308}se/a.md", "");
        dir.write("x.md", "![i](K\u{e4}se/.assets/p.png)\n");
        let ws = open(&dir);
        let Some(folder) = ws
            .children(Path::new(""))
            .into_iter()
            .find(|e| e.kind == crate::EntryKind::Folder)
        else {
            return;
        };
        let preview = ws
            .preview_rename(&folder.path, "Brot", None)
            .expect("preview");
        ws.rename_relinked(&preview, None).expect("rename");
        assert_eq!(read(&dir, "x.md"), "![i](Brot/.assets/p.png)\n");
    }

    #[test]
    fn other_case_and_unknown_paths_stay() {
        let dir = TempDir::new("relink-case");
        dir.write("x.md", "[a](ALT.md) [b](fehlt.md) [c](../aussen.md)\n");
        dir.write("alt.md", "");
        let ws = open(&dir);
        let preview = ws
            .preview_rename(Path::new("alt.md"), "neu.md", None)
            .expect("preview");
        assert!(preview.files.is_empty());
    }

    #[test]
    fn crlf_and_byte_order_mark_are_kept() {
        let dir = TempDir::new("relink-crlf");
        dir.write("x.md", "\u{feff}Zeile\r\n[a](alt.md) [[alt]]\r\n");
        dir.write("alt.md", "");
        let ws = open(&dir);
        rename(&ws, "alt.md", "neu.md");
        assert_eq!(
            read(&dir, "x.md"),
            "\u{feff}Zeile\r\n[a](neu.md) [[neu]]\r\n"
        );
    }

    #[test]
    fn a_file_changed_since_the_preview_is_left_alone() {
        let dir = TempDir::new("relink-changed");
        dir.write("x.md", "[a](alt.md)\n");
        dir.write("y.md", "[a](alt.md)\n");
        dir.write("alt.md", "");
        let ws = open(&dir);
        let preview = ws
            .preview_rename(Path::new("alt.md"), "neu.md", None)
            .expect("preview");
        dir.write("x.md", "[a](alt.md) neu\n");
        let outcomes = ws.rename_relinked(&preview, None).expect("rename");
        assert_eq!(outcomes[0].result, Err(RelinkError::ChangedSincePreview));
        assert_eq!(outcomes[1].result, Ok(1));
        assert_eq!(read(&dir, "x.md"), "[a](alt.md) neu\n");
        assert!(dir.path().join("neu.md").exists());
    }

    #[test]
    fn the_open_document_is_read_from_its_text_and_can_be_skipped() {
        let dir = TempDir::new("relink-open");
        dir.write("x.md", "alt\n");
        dir.write("alt.md", "");
        let ws = open(&dir);
        let text = "Ä [a](alt.md)\n".to_owned();
        let preview = ws
            .preview_rename(
                Path::new("alt.md"),
                "neu.md",
                Some((PathBuf::from("x.md"), text)),
            )
            .expect("preview");
        let change = &preview.files[0].changes[0];
        assert_eq!((change.editor.start, change.editor.end), (6, 12));
        assert_eq!(change.insert, "neu.md");
        let outcomes = ws
            .rename_relinked(&preview, Some(Path::new("x.md")))
            .expect("rename");
        assert!(outcomes.is_empty());
        assert_eq!(read(&dir, "x.md"), "alt\n");
        // Not skipped, the file does not hold the open text.
        assert_ne!(preview.files[0].content_hash, hash(b"alt\n"));
    }

    #[test]
    fn renaming_fails_before_any_link_changes() {
        let dir = TempDir::new("relink-fails");
        dir.write("x.md", "[a](alt.md)\n");
        dir.write("alt.md", "");
        let ws = open(&dir);
        let preview = ws
            .preview_rename(Path::new("alt.md"), "neu.md", None)
            .expect("preview");
        dir.write("neu.md", "da");
        assert_eq!(
            ws.rename_relinked(&preview, None),
            Err(WorkspaceError::Exists)
        );
        assert_eq!(read(&dir, "x.md"), "[a](alt.md)\n");
    }

    #[test]
    fn decomposed_names_on_disk_match_composed_links() {
        let dir = TempDir::new("relink-nfd");
        dir.write("x.md", "[a](K\u{e4}se.md)\n");
        dir.write("Ka\u{308}se.md", "");
        let ws = open(&dir);
        let Some(name) = ws
            .markdown_files()
            .into_iter()
            .find(|p| p != Path::new("x.md"))
        else {
            return;
        };
        let preview = ws.preview_rename(&name, "Brot.md", None).expect("preview");
        assert_eq!(preview.link_count(), 1);
    }
}
