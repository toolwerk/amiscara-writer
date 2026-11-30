//! Images dropped or pasted into a document: copy them into the folder
//! from the settings (`[images]`, see `docs/einstellungen.md`) under a
//! name from the pattern and build a relative Markdown link to them.
//!
//! Placeholders in `folder` and `name`:
//!
//! - `{document}`: name of the Markdown file without extension
//! - `{original}`: name of the image file without extension (empty for a
//!   pasted screenshot)
//! - `{date}`: local date as `2026-11-10`
//! - `{time}`: local time as `143205`
//!
//! Unknown placeholders stay as they are. An existing file is never
//! overwritten: the name gets `-2`, `-3`, ... up to `-999`.

use std::fmt;
use std::fs;
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};

use chrono::{Local, NaiveDateTime};

use crate::settings::ImageSettings;

/// Largest image accepted, in bytes.
pub const MAX_IMAGE_BYTES: usize = 50 * 1024 * 1024;

/// Name used when the pattern leaves nothing over.
const FALLBACK_NAME: &str = "bild";

/// Highest number appended to a name that is taken.
const MAX_SUFFIX: u32 = 999;

/// Extensions served from the folder of a document, lower case and without
/// the dot. Only images: HTML in a document could otherwise reach the text
/// files next to it.
const IMAGE_EXTENSIONS: [&str; 11] = [
    "png", "jpg", "jpeg", "gif", "webp", "svg", "avif", "heic", "tif", "tiff", "bmp",
];

/// `true` if `path` ends in one of the image endings served to the editor
/// surface ([`IMAGE_EXTENSIONS`], case ignored).
#[must_use]
pub fn is_image(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| IMAGE_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()))
}

/// The image that `relative` names, seen from the document at `document`,
/// as a canonical path ready to be read.
///
/// `None` if `relative` is empty, anchored at a root or has no extension
/// from [`IMAGE_EXTENSIONS`]; if nothing is there or it is a folder; or if
/// it lies outside the folder of the document. A symbolic link leading out
/// of that folder counts as outside, so nothing above the document is
/// served. Also `None` if `document` names no folder (a bare file name):
/// the boundary would be the working folder of the process, which the
/// caller does not state.
#[must_use]
pub fn document_image(document: &Path, relative: &str) -> Option<PathBuf> {
    if relative.is_empty() {
        return None;
    }
    let candidate = Path::new(relative);
    if candidate.has_root() || candidate.is_absolute() {
        return None;
    }
    if !is_image(candidate) {
        return None;
    }
    let folder = document
        .parent()
        .filter(|dir| !dir.as_os_str().is_empty())?;
    // Both sides canonical: a link out of the folder then lies outside it.
    let folder = fs::canonicalize(folder).ok()?;
    let file = fs::canonicalize(folder.join(candidate)).ok()?;
    if !file.starts_with(&folder) || !file.is_file() {
        return None;
    }
    Some(file)
}

/// An image saved next to a document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredImage {
    /// Where the file was written.
    pub path: PathBuf,
    /// Link relative to the document's folder, ready for `![alt](link)`.
    pub link: String,
}

/// Error while saving an image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImageError {
    /// Neither MIME type nor file name name a known image format.
    UnsupportedType(String),
    /// Larger than [`MAX_IMAGE_BYTES`].
    TooLarge,
    /// No data.
    Empty,
    /// Folder or file could not be written.
    Write(String),
    /// The image lies where no relative link reaches (other drive).
    NoRelativeLink,
}

impl fmt::Display for ImageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedType(kind) => {
                write!(f, "Das Bildformat wird nicht unterstützt ({kind}).")
            }
            Self::TooLarge => write!(
                f,
                "Das Bild ist größer als {} MB.",
                MAX_IMAGE_BYTES / (1024 * 1024)
            ),
            Self::Empty => write!(f, "Das Bild ist leer."),
            Self::Write(message) => {
                write!(f, "Das Bild konnte nicht gespeichert werden: {message}")
            }
            Self::NoRelativeLink => write!(
                f,
                "Zum Bildordner gibt es keinen relativen Link vom Dokument aus."
            ),
        }
    }
}

impl std::error::Error for ImageError {}

/// Saves `data` for the document at `document_path` with the current local
/// time; see [`store_image`].
///
/// # Errors
///
/// As [`store_image`].
pub fn store_image_now(
    document_path: &Path,
    settings: &ImageSettings,
    data: &[u8],
    original_name: &str,
    mime: &str,
) -> Result<StoredImage, ImageError> {
    let now = Local::now().naive_local();
    store_image(document_path, settings, data, original_name, mime, now)
}

/// Saves `data` into the image folder of the document at `document_path`
/// and returns the path and the relative link.
///
/// The extension comes from `mime`, else from `original_name`.
///
/// # Errors
///
/// [`ImageError::Empty`], [`ImageError::TooLarge`],
/// [`ImageError::UnsupportedType`] before anything is written;
/// [`ImageError::NoRelativeLink`] if the folder cannot be linked;
/// [`ImageError::Write`] if folder or file cannot be written or all
/// numbered names are taken.
pub fn store_image(
    document_path: &Path,
    settings: &ImageSettings,
    data: &[u8],
    original_name: &str,
    mime: &str,
    now: NaiveDateTime,
) -> Result<StoredImage, ImageError> {
    if data.is_empty() {
        return Err(ImageError::Empty);
    }
    if data.len() > MAX_IMAGE_BYTES {
        return Err(ImageError::TooLarge);
    }
    let extension = extension(mime, original_name).ok_or_else(|| {
        ImageError::UnsupportedType(if mime.is_empty() {
            original_name.to_owned()
        } else {
            mime.to_owned()
        })
    })?;

    let values = Placeholders {
        document: stem(
            document_path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(""),
        ),
        original: stem(
            Path::new(original_name)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(""),
        ),
        date: now.format("%Y-%m-%d").to_string(),
        time: now.format("%H%M%S").to_string(),
    };

    let document_dir = match document_path.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir.to_path_buf(),
        _ => PathBuf::from("."),
    };
    let folder = values.fill(settings.folder.trim(), true);
    let folder = if folder.is_empty() {
        document_dir.clone()
    } else {
        document_dir.join(folder)
    };
    let folder = normalize(&folder);

    // Check the link before writing, so nothing is left behind.
    let probe = folder.join("x");
    relative_link(&normalize(&document_dir), &probe)?;

    let base = match sanitize(&values.fill(&settings.name, false)) {
        name if name.is_empty() => FALLBACK_NAME.to_owned(),
        name => name,
    };

    fs::create_dir_all(&folder).map_err(|e| ImageError::Write(e.to_string()))?;
    let path = write_new(&folder, &base, extension, data)?;
    let link = relative_link(&normalize(&document_dir), &path)?;
    Ok(StoredImage { path, link })
}

/// Writes `data` as `<base>.<ext>`, or `<base>-2.<ext>` ... if taken.
fn write_new(folder: &Path, base: &str, ext: &str, data: &[u8]) -> Result<PathBuf, ImageError> {
    for n in 1..=MAX_SUFFIX {
        let name = if n == 1 {
            format!("{base}.{ext}")
        } else {
            format!("{base}-{n}.{ext}")
        };
        let path = folder.join(name);
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(mut file) => {
                if let Err(e) = file.write_all(data).and_then(|()| file.sync_all()) {
                    drop(file);
                    let _ = fs::remove_file(&path);
                    return Err(ImageError::Write(e.to_string()));
                }
                return Ok(path);
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(ImageError::Write(e.to_string())),
        }
    }
    Err(ImageError::Write(format!(
        "alle Namen bis {base}-{MAX_SUFFIX}.{ext} sind vergeben"
    )))
}

/// Extension for the MIME type, else for the file name.
fn extension(mime: &str, original_name: &str) -> Option<&'static str> {
    let mime = mime
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let from_mime = match mime.as_str() {
        "image/png" => Some("png"),
        "image/jpeg" | "image/jpg" => Some("jpg"),
        "image/gif" => Some("gif"),
        "image/webp" => Some("webp"),
        "image/svg+xml" => Some("svg"),
        "image/avif" => Some("avif"),
        "image/heic" => Some("heic"),
        "image/tiff" => Some("tiff"),
        "image/bmp" => Some("bmp"),
        _ => None,
    };
    from_mime.or_else(|| {
        let ext = Path::new(original_name)
            .extension()?
            .to_str()?
            .to_ascii_lowercase();
        match ext.as_str() {
            "png" => Some("png"),
            "jpg" | "jpeg" => Some("jpg"),
            "gif" => Some("gif"),
            "webp" => Some("webp"),
            "svg" => Some("svg"),
            "avif" => Some("avif"),
            "heic" => Some("heic"),
            "tif" | "tiff" => Some("tiff"),
            "bmp" => Some("bmp"),
            _ => None,
        }
    })
}

/// File name without its last extension.
fn stem(file_name: &str) -> String {
    match file_name.rfind('.') {
        Some(i) if i > 0 => file_name[..i].to_owned(),
        _ => file_name.to_owned(),
    }
}

struct Placeholders {
    document: String,
    original: String,
    date: String,
    time: String,
}

impl Placeholders {
    /// Replaces the known placeholders in one pass, so a value that itself
    /// looks like a placeholder stays as it is. In a folder the values are
    /// made safe as one path component each; separators of the pattern stay.
    fn fill(&self, pattern: &str, in_folder: bool) -> String {
        let mut out = String::new();
        let mut rest = pattern;
        while let Some(start) = rest.find('{') {
            out.push_str(&rest[..start]);
            let after = &rest[start..];
            let value = [
                ("{document}", &self.document),
                ("{original}", &self.original),
                ("{date}", &self.date),
                ("{time}", &self.time),
            ]
            .into_iter()
            .find(|(key, _)| after.starts_with(key));
            match value {
                Some((key, value)) => {
                    if in_folder {
                        out.push_str(&sanitize(value));
                    } else {
                        out.push_str(value);
                    }
                    rest = &after[key.len()..];
                }
                None => {
                    out.push('{');
                    rest = &after[1..];
                }
            }
        }
        out.push_str(rest);
        out
    }
}

/// Makes `name` safe as a file name on all platforms: path separators,
/// reserved and control characters become `-`, dots and spaces at the
/// ends go.
fn sanitize(name: &str) -> String {
    let replaced: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            c if c.is_control() => '-',
            c => c,
        })
        .collect();
    replaced
        .trim_matches(|c: char| c == '.' || c.is_whitespace())
        .to_owned()
}

/// Drops `.` and resolves `..` without touching the file system.
fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                let last = out.components().next_back();
                match last {
                    Some(Component::Normal(_)) => {
                        out.pop();
                    }
                    // `/..` is `/`.
                    Some(Component::RootDir | Component::Prefix(_)) => {}
                    _ => out.push(".."),
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// Link from the folder `from` to the file `to`, both normalized: `/` as
/// separator, `..` to go up, characters that break a Markdown link
/// percent-encoded.
fn relative_link(from: &Path, to: &Path) -> Result<String, ImageError> {
    let from: Vec<Component<'_>> = from.components().collect();
    let to: Vec<Component<'_>> = to.components().collect();
    let anchored =
        |c: &[Component<'_>]| matches!(c.first(), Some(Component::RootDir | Component::Prefix(_)));
    if anchored(&from) != anchored(&to) {
        return Err(ImageError::NoRelativeLink);
    }
    let common = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
    // Different drives or roots share no component.
    if anchored(&from) && common == 0 {
        return Err(ImageError::NoRelativeLink);
    }
    // Going up out of a folder reached by `..` has no name to come back to.
    if from[common..]
        .iter()
        .any(|c| matches!(c, Component::ParentDir))
    {
        return Err(ImageError::NoRelativeLink);
    }
    let mut parts: Vec<String> = from[common..].iter().map(|_| "..".to_owned()).collect();
    for component in &to[common..] {
        match component {
            Component::ParentDir => parts.push("..".to_owned()),
            Component::Normal(part) => {
                let part = part.to_str().ok_or(ImageError::NoRelativeLink)?;
                parts.push(encode(part));
            }
            _ => return Err(ImageError::NoRelativeLink),
        }
    }
    Ok(parts.join("/"))
}

/// Percent-encodes what would end or confuse a link target.
fn encode(part: &str) -> String {
    let mut out = String::with_capacity(part.len());
    for c in part.chars() {
        match c {
            '%' => out.push_str("%25"),
            ' ' => out.push_str("%20"),
            '(' => out.push_str("%28"),
            ')' => out.push_str("%29"),
            '<' => out.push_str("%3C"),
            '>' => out.push_str("%3E"),
            '#' => out.push_str("%23"),
            '?' => out.push_str("%3F"),
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{
        ImageError, MAX_IMAGE_BYTES, StoredImage, document_image, normalize, relative_link,
        sanitize, store_image,
    };
    use crate::settings::ImageSettings;
    use crate::settings::tests::TempDir;
    use chrono::NaiveDate;
    use std::fs;
    use std::path::{Path, PathBuf};

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\nbild";

    fn now() -> chrono::NaiveDateTime {
        NaiveDate::from_ymd_opt(2026, 11, 10)
            .and_then(|d| d.and_hms_opt(14, 32, 5))
            .expect("date")
    }

    fn settings(folder: &str, name: &str) -> ImageSettings {
        ImageSettings {
            folder: folder.into(),
            name: name.into(),
        }
    }

    fn store(
        doc: &Path,
        settings: &ImageSettings,
        original: &str,
        mime: &str,
    ) -> Result<StoredImage, ImageError> {
        store_image(doc, settings, PNG, original, mime, now())
    }

    /// Writes `name` below `dir` as a file with `content`, folders included.
    fn file(dir: &Path, name: &str, content: &[u8]) -> PathBuf {
        let path = dir.join(name);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("dir");
        }
        fs::write(&path, content).expect("write");
        path
    }

    #[test]
    fn image_next_to_the_document_and_below_it() {
        let dir = TempDir::new("images-document-image");
        let doc = dir.0.join("Notiz.md");
        fs::write(&doc, "").expect("write");
        let here = file(&dir.0, "bild.png", PNG);
        let below = file(&dir.0, "unter/bild.jpg", PNG);

        assert_eq!(
            document_image(&doc, "bild.png"),
            Some(fs::canonicalize(&here).expect("canonical"))
        );
        assert_eq!(
            document_image(&doc, "unter/bild.jpg"),
            Some(fs::canonicalize(&below).expect("canonical"))
        );
        // A detour that stays inside counts as inside.
        assert_eq!(
            document_image(&doc, "unter/../bild.png"),
            Some(fs::canonicalize(&here).expect("canonical"))
        );
        // The extension is read without regard to case.
        let shout = file(&dir.0, "Foto.PNG", PNG);
        assert_eq!(
            document_image(&doc, "Foto.PNG"),
            Some(fs::canonicalize(&shout).expect("canonical"))
        );
    }

    #[test]
    fn nothing_above_the_document_folder() {
        let dir = TempDir::new("images-document-image-outside");
        let folder = dir.0.join("texte");
        fs::create_dir_all(&folder).expect("dir");
        let doc = folder.join("Notiz.md");
        fs::write(&doc, "").expect("write");
        let outside = file(&dir.0, "bild.png", PNG);

        assert_eq!(document_image(&doc, "../bild.png"), None);
        assert_eq!(
            document_image(&doc, &outside.to_string_lossy()),
            None,
            "absoluter Pfad"
        );
        assert_eq!(document_image(&doc, "/bild.png"), None);
        assert_eq!(document_image(&doc, ""), None);
    }

    #[test]
    fn a_document_without_a_folder_serves_nothing() {
        // Ohne Ordner wäre die Grenze das Arbeitsverzeichnis des Prozesses,
        // das der Aufrufer nicht gemeint hat.
        assert_eq!(document_image(Path::new("Notiz.md"), "bild.png"), None);
        assert_eq!(document_image(Path::new(""), "bild.png"), None);
    }

    #[test]
    #[cfg(unix)]
    fn a_link_out_of_the_folder_is_outside() {
        let dir = TempDir::new("images-document-image-link");
        let folder = dir.0.join("texte");
        fs::create_dir_all(&folder).expect("dir");
        let doc = folder.join("Notiz.md");
        fs::write(&doc, "").expect("write");
        let outside = file(&dir.0, "geheim.png", PNG);
        std::os::unix::fs::symlink(&outside, folder.join("bild.png")).expect("symlink");

        assert_eq!(document_image(&doc, "bild.png"), None);
    }

    #[test]
    fn only_image_files_and_only_files() {
        let dir = TempDir::new("images-document-image-kind");
        let doc = dir.0.join("Notiz.md");
        fs::write(&doc, "").expect("write");
        file(&dir.0, "geheim.md", b"geheim");
        file(&dir.0, "notiz.txt", b"geheim");
        fs::create_dir_all(dir.0.join("ordner.png")).expect("dir");

        assert_eq!(document_image(&doc, "geheim.md"), None);
        assert_eq!(document_image(&doc, "notiz.txt"), None);
        assert_eq!(document_image(&doc, "ohne-endung"), None);
        assert_eq!(document_image(&doc, "ordner.png"), None, "Ordner");
        assert_eq!(document_image(&doc, "fehlt.png"), None, "fehlende Datei");
    }

    #[test]
    fn every_served_extension_is_found() {
        let dir = TempDir::new("images-document-image-extensions");
        let doc = dir.0.join("Notiz.md");
        fs::write(&doc, "").expect("write");
        for ext in super::IMAGE_EXTENSIONS {
            let name = format!("bild.{ext}");
            file(&dir.0, &name, PNG);
            assert!(document_image(&doc, &name).is_some(), "{ext}");
        }
    }

    #[test]
    fn default_goes_to_assets_with_document_and_time() {
        let dir = TempDir::new("images-default");
        let doc = dir.0.join("Notiz.md");
        let stored = store(&doc, &ImageSettings::default(), "", "image/png").expect("store");
        assert_eq!(stored.link, "assets/Notiz-2026-11-10-143205.png");
        assert_eq!(
            stored.path,
            dir.0.join("assets/Notiz-2026-11-10-143205.png")
        );
        assert_eq!(fs::read(&stored.path).expect("read"), PNG);
    }

    #[test]
    fn placeholders_in_folder_and_name() {
        let dir = TempDir::new("images-placeholders");
        let doc = dir.0.join("Reise.md");
        let s = settings("bilder/{document}", "{date}_{original}_{unbekannt}");
        let stored = store(&doc, &s, "Foto vom Strand.jpeg", "image/jpeg").expect("store");
        assert_eq!(
            stored.link,
            "bilder/Reise/2026-11-10_Foto%20vom%20Strand_{unbekannt}.jpg"
        );
        assert!(stored.path.is_file());
    }

    #[test]
    fn empty_folder_is_the_document_folder() {
        let dir = TempDir::new("images-empty-folder");
        let doc = dir.0.join("a.md");
        let stored = store(&doc, &settings("", "{original}"), "x.png", "").expect("store");
        assert_eq!(stored.link, "x.png");
        assert_eq!(stored.path, dir.0.join("x.png"));
        let stored = store(&doc, &settings("  ", "{original}"), "y.png", "").expect("store");
        assert_eq!(stored.link, "y.png");
    }

    #[test]
    fn name_is_sanitized_and_never_empty() {
        assert_eq!(
            sanitize(" ../a/b\\c:d*e?f\"g<h>i|j\u{7}. "),
            "-a-b-c-d-e-f-g-h-i-j-"
        );
        let dir = TempDir::new("images-sanitize");
        let doc = dir.0.join("a.md");
        let stored = store(&doc, &settings("", "{original}"), "", "image/png").expect("store");
        assert_eq!(stored.link, "bild.png");
        let stored = store(&doc, &settings("", "{original}"), "..png", "image/png").expect("store");
        assert_eq!(stored.link, "bild-2.png");
    }

    #[test]
    fn collisions_get_numbers_and_never_overwrite() {
        let dir = TempDir::new("images-collision");
        let doc = dir.0.join("a.md");
        fs::write(dir.0.join("x.png"), "alt").expect("write");
        let s = settings("", "x");
        assert_eq!(store(&doc, &s, "", "image/png").expect("2").link, "x-2.png");
        assert_eq!(store(&doc, &s, "", "image/png").expect("3").link, "x-3.png");
        assert_eq!(fs::read(dir.0.join("x.png")).expect("read"), b"alt");
    }

    #[test]
    fn all_numbers_taken_is_a_write_error() {
        let dir = TempDir::new("images-full");
        let doc = dir.0.join("a.md");
        fs::write(dir.0.join("x.png"), "").expect("write");
        for n in 2..=999 {
            fs::write(dir.0.join(format!("x-{n}.png")), "").expect("write");
        }
        let err = store(&doc, &settings("", "x"), "", "image/png");
        assert!(matches!(err, Err(ImageError::Write(_))), "{err:?}");
    }

    #[test]
    fn folder_outside_the_document_folder() {
        let dir = TempDir::new("images-outside");
        let doc = dir.0.join("texte/2026/a.md");
        fs::create_dir_all(doc.parent().expect("parent")).expect("dir");
        let stored = store(&doc, &settings("../../Bilder", "x"), "", "image/png").expect("rel");
        assert_eq!(stored.link, "../../Bilder/x.png");
        assert_eq!(stored.path, dir.0.join("Bilder/x.png"));

        let absolute = dir.0.join("Medien (alt)");
        let s = settings(&absolute.to_string_lossy(), "x");
        let stored = store(&doc, &s, "", "image/png").expect("abs");
        assert_eq!(stored.link, "../../Medien%20%28alt%29/x.png");
    }

    #[test]
    fn link_encodes_special_characters() {
        let link =
            relative_link(Path::new("/a"), Path::new("/a/b c/100% (#1)?<x>.png")).expect("link");
        assert_eq!(link, "b%20c/100%25%20%28%231%29%3F%3Cx%3E.png");
    }

    #[test]
    fn no_relative_link_between_anchored_and_relative() {
        assert_eq!(
            relative_link(Path::new("texte"), Path::new("/bilder/x.png")),
            Err(ImageError::NoRelativeLink)
        );
        assert_eq!(
            relative_link(Path::new("../a"), Path::new("b/x.png")),
            Err(ImageError::NoRelativeLink)
        );
        assert_eq!(
            relative_link(Path::new("texte"), Path::new("bilder/x.png")).as_deref(),
            Ok("../bilder/x.png")
        );
        assert_eq!(
            relative_link(Path::new("texte"), Path::new("../bilder/x.png")).as_deref(),
            Ok("../../bilder/x.png")
        );
    }

    #[test]
    fn normalize_is_lexical() {
        assert_eq!(normalize(Path::new("/a/./b/../c")), PathBuf::from("/a/c"));
        assert_eq!(normalize(Path::new("/..")), PathBuf::from("/"));
        assert_eq!(normalize(Path::new("../a/..")), PathBuf::from(".."));
    }

    #[test]
    fn type_from_mime_then_from_name() {
        let dir = TempDir::new("images-type");
        let doc = dir.0.join("a.md");
        let s = settings("", "{original}");
        for (original, mime, link) in [
            ("a", "image/svg+xml", "a.svg"),
            ("b.PNG", "", "b.png"),
            ("c.jpeg", "application/octet-stream", "c.jpg"),
            ("d", "image/webp; q=1", "d.webp"),
        ] {
            assert_eq!(store(&doc, &s, original, mime).expect(original).link, link);
        }
        assert_eq!(
            store(&doc, &s, "e.html", "text/html"),
            Err(ImageError::UnsupportedType("text/html".into()))
        );
    }

    #[test]
    fn empty_and_large_data_are_rejected_without_writing() {
        let dir = TempDir::new("images-size");
        let doc = dir.0.join("a.md");
        let s = ImageSettings::default();
        assert_eq!(
            store_image(&doc, &s, b"", "", "image/png", now()),
            Err(ImageError::Empty)
        );
        let big = vec![0_u8; MAX_IMAGE_BYTES + 1];
        assert_eq!(
            store_image(&doc, &s, &big, "", "image/png", now()),
            Err(ImageError::TooLarge)
        );
        assert!(!dir.0.join("assets").exists());
    }

    #[test]
    fn broken_settings_store_nothing() {
        let dir = TempDir::new("images-broken-settings");
        fs::write(
            dir.0.join(crate::settings::SETTINGS_FILE),
            "[images]\nname = 3\n",
        )
        .expect("write");
        // The caller loads first; an error stops before any image is written.
        let result = crate::settings::load_images(&dir.0)
            .map_err(|e| e.to_string())
            .and_then(|s| {
                store(&dir.0.join("a.md"), &s, "", "image/png").map_err(|e| e.to_string())
            });
        assert!(result.is_err());
        assert!(!dir.0.join("assets").exists());
    }

    #[test]
    fn errors_have_german_messages() {
        assert!(ImageError::Empty.to_string().contains("leer"));
        assert!(ImageError::TooLarge.to_string().contains("50 MB"));
        assert!(
            ImageError::NoRelativeLink
                .to_string()
                .contains("relativen Link")
        );
        assert!(
            ImageError::UnsupportedType("x".into())
                .to_string()
                .contains("nicht unterstützt")
        );
        assert!(
            ImageError::Write("x".into())
                .to_string()
                .contains("gespeichert")
        );
    }
}
