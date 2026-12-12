//! The manuscript of a book or of one chapter.
//!
//! [`render`] turns chapter texts into the RTF of a manuscript; [`export_book`] and
//! [`export_chapter`] read the chapters of a loaded series folder for it. They follow no
//! link, read no file above `MAX_MARKDOWN_BYTES` and write nothing. If a chapter cannot
//! be read there is no manuscript at all, so that nobody passes on one with a gap.

use std::fmt;
use std::fs::{self, File};
use std::io::Read as _;
use std::path::{Path, PathBuf};

use writer_model::{
    BOOKS, BookFolder, MANUSCRIPT, MAX_MARKDOWN_BYTES, SeriesFolder, manuscript_text, one_line,
    read_chapter,
};

use crate::prose::{Block, read_prose};
use crate::rtf::{Layout, Writer};

/// What the caller chooses for a manuscript.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ManuscriptOptions {
    pub layout: Layout,
    /// The name of the author for the header and the title page. Empty counts as not set.
    pub author: Option<String>,
}

/// The text of a chapter file for [`render`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChapterText {
    /// The title from the front matter. It becomes the heading of the chapter if the
    /// text does not start with a heading of level 1.
    pub title: Option<String>,
    /// The whole file, with front matter, workshop and comments.
    pub markdown: String,
}

/// What [`render`] makes a manuscript of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Document {
    /// The title for the header and the title page.
    pub title: String,
    /// A line below the title on the title page, for example the series.
    pub subtitle: Option<String>,
    /// Whether the manuscript starts with a title page.
    pub title_page: bool,
    pub chapters: Vec<ChapterText>,
}

/// An exported manuscript.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Manuscript {
    /// A name for the file: the folder of the book, for one chapter with the name of its
    /// file, and the extension `.rtf`.
    pub file_name: String,
    /// The file. It is ASCII only.
    pub rtf: String,
}

/// Why there is no manuscript. `Display` is the German message for the author.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExportError {
    /// The series has no book in a folder of that name.
    UnknownBook { book: String },
    /// The book has no chapter file of that name.
    UnknownChapter { book: String, chapter: String },
    /// The book has no chapter files.
    NoChapters { book: String },
    /// A chapter cannot be read; `path` is relative to the series folder.
    Read { path: PathBuf, reason: String },
}

impl fmt::Display for ExportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownBook { book } => write!(
                f,
                "Die Reihe hat keinen Band im Ordner `{}`.",
                one_line(book)
            ),
            Self::UnknownChapter { book, chapter } => write!(
                f,
                "Der Band `{}` hat kein Kapitel `{}`.",
                one_line(book),
                one_line(chapter)
            ),
            Self::NoChapters { book } => write!(
                f,
                "Der Band `{}` hat keine Kapitel, es gibt nichts zu exportieren.",
                one_line(book)
            ),
            Self::Read { path, reason } => write!(
                f,
                "{}: {} Das Manuskript wurde nicht erzeugt.",
                one_line(&path.to_string_lossy()),
                reason
            ),
        }
    }
}

impl std::error::Error for ExportError {}

/// The RTF of the manuscript of `document`. Each chapter starts on a new page; only the
/// manuscript text of a chapter gets in.
#[must_use]
pub fn render(document: &Document, options: &ManuscriptOptions) -> String {
    let author = options
        .author
        .as_deref()
        .map(str::trim)
        .filter(|a| !a.is_empty());
    let mut writer = Writer::new(options.layout);
    if document.title_page {
        let mut lines = vec![document.title.as_str()];
        lines.extend(document.subtitle.as_deref());
        lines.extend(author);
        writer.title_page(&lines);
    }
    for (i, chapter) in document.chapters.iter().enumerate() {
        if i > 0 || document.title_page {
            writer.start_page();
        }
        let prose = read_prose(&manuscript_text(&chapter.markdown));
        let has_heading = matches!(prose.blocks.first(), Some(Block::Heading { level: 1, .. }));
        if let (false, Some(title)) = (has_heading, &chapter.title) {
            writer.chapter_heading(title);
        }
        writer.blocks(&prose.blocks);
    }
    let header = match author {
        Some(author) => format!("{author} / {}", document.title),
        None => document.title.clone(),
    };
    writer.finish(&header, document.title_page)
}

/// The manuscript of the book in the folder `book` of `series`: a title page, then all
/// its chapters in the order of their file names, whatever their stage.
///
/// # Errors
///
/// If there is no such book, it has no chapters or one of them cannot be read.
pub fn export_book(
    series: &SeriesFolder,
    book: &str,
    options: &ManuscriptOptions,
) -> Result<Manuscript, ExportError> {
    let folder = find_book(series, book)?;
    if folder.chapters.is_empty() {
        return Err(ExportError::NoChapters {
            book: book.to_owned(),
        });
    }
    let chapters = folder
        .chapters
        .iter()
        .map(|c| read(series, &folder.folder, &c.file))
        .collect::<Result<_, _>>()?;
    let (title, number) = match &folder.book {
        Some(b) => (b.title.clone(), b.number.clone()),
        None => (folder.folder.clone(), None),
    };
    let series_title = series.series.as_ref().map(|s| s.title.clone());
    let subtitle = match (series_title, number) {
        (Some(series), Some(number)) => Some(format!("{series}, Band {number}")),
        (Some(series), None) => Some(series),
        (None, Some(number)) => Some(format!("Band {number}")),
        (None, None) => None,
    };
    let document = Document {
        title,
        subtitle,
        title_page: true,
        chapters,
    };
    Ok(Manuscript {
        file_name: format!("{}.rtf", folder.folder),
        rtf: render(&document, options),
    })
}

/// The manuscript of the chapter file `chapter` of the book in the folder `book`,
/// without a title page.
///
/// # Errors
///
/// If there is no such book or chapter or the chapter cannot be read.
pub fn export_chapter(
    series: &SeriesFolder,
    book: &str,
    chapter: &str,
    options: &ManuscriptOptions,
) -> Result<Manuscript, ExportError> {
    let folder = find_book(series, book)?;
    let file = folder
        .chapters
        .iter()
        .find(|c| c.file == chapter)
        .ok_or_else(|| ExportError::UnknownChapter {
            book: book.to_owned(),
            chapter: chapter.to_owned(),
        })?;
    let text = read(series, &folder.folder, &file.file)?;
    let stem = Path::new(&file.file)
        .file_stem()
        .map_or_else(|| file.file.clone(), |s| s.to_string_lossy().into_owned());
    let document = Document {
        title: text.title.clone().unwrap_or_else(|| stem.clone()),
        subtitle: None,
        title_page: false,
        chapters: vec![text],
    };
    Ok(Manuscript {
        file_name: format!("{}-{stem}.rtf", folder.folder),
        rtf: render(&document, options),
    })
}

fn find_book<'a>(series: &'a SeriesFolder, book: &str) -> Result<&'a BookFolder, ExportError> {
    series
        .books
        .iter()
        .find(|b| b.folder == book)
        .ok_or_else(|| ExportError::UnknownBook {
            book: book.to_owned(),
        })
}

/// Reads the chapter `file` of the book in `folder`. Both names come from the loaded
/// series, not from the caller.
fn read(series: &SeriesFolder, folder: &str, file: &str) -> Result<ChapterText, ExportError> {
    let relative: PathBuf = [BOOKS, folder, MANUSCRIPT, file].iter().collect();
    let refused = |reason: &str| ExportError::Read {
        path: relative.clone(),
        reason: reason.to_owned(),
    };
    // No part of the path below the series folder may be a link.
    let mut path = series.root.clone();
    for part in &relative {
        path.push(part);
        match fs::symlink_metadata(&path) {
            Ok(meta) if meta.file_type().is_symlink() => {
                return Err(refused("Verknüpfung, Writer folgt ihr nicht."));
            }
            Ok(_) => {}
            Err(_) => return Err(refused("Die Datei ist nicht lesbar.")),
        }
    }
    let mut bytes = Vec::new();
    // One byte more than allowed, so that the size cannot change between check and read.
    File::open(&path)
        .and_then(|f| f.take(MAX_MARKDOWN_BYTES + 1).read_to_end(&mut bytes))
        .map_err(|_| refused("Die Datei ist nicht lesbar."))?;
    if bytes.len() as u64 > MAX_MARKDOWN_BYTES {
        return Err(refused("Die Datei ist zu groß, Writer liest sie nicht."));
    }
    let markdown = String::from_utf8(bytes)
        .map_err(|_| refused("Die Datei ist kein gültiges UTF-8, Writer liest sie nicht."))?;
    let title = read_chapter(&markdown).value.and_then(|c| c.title);
    Ok(ChapterText { title, markdown })
}
