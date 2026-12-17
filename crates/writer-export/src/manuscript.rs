//! The manuscript of a book or of one chapter.
//!
//! [`render`] turns chapter texts into the RTF of a manuscript; [`export_book`] and
//! [`export_chapter`] read the chapters of a loaded series folder for it. They follow no
//! link, read only regular files, none above `MAX_MARKDOWN_BYTES` and no more than
//! `MAX_SERIES_BYTES` for a book, and write nothing. If a chapter cannot be read there is
//! no manuscript at all, so that nobody passes on one with a gap. The e-book
//! ([`crate::epub`]) reads a book the same way and reports the same errors.

use std::fmt;
use std::fs::{self, File};
use std::io::Read as _;
use std::path::{Path, PathBuf};

use writer_model::{
    BOOKS, BookFolder, MANUSCRIPT, MAX_MARKDOWN_BYTES, MAX_SERIES_BYTES, SeriesFolder,
    manuscript_text, one_line, read_chapter,
};

use crate::prose::{Block, Prose, read_prose};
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
    /// The chapter, or every chapter of the book, has no manuscript text.
    NoText {
        book: String,
        chapter: Option<String>,
    },
    /// The chapters of the book are larger in all than Writer reads.
    TooLarge { book: String },
    /// A chapter cannot be read; `path` is relative to the series folder.
    Read { path: PathBuf, reason: String },
    /// The file of the book would be larger than Writer makes one.
    OutputTooLarge { book: String },
    /// The file of the book cannot be put together.
    Write { book: String },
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
            Self::NoText {
                book,
                chapter: Some(chapter),
            } => write!(
                f,
                "Das Kapitel `{}` im Band `{}` hat keinen Manuskripttext, es gibt nichts zu \
                 exportieren.",
                one_line(chapter),
                one_line(book)
            ),
            Self::NoText {
                book,
                chapter: None,
            } => write!(
                f,
                "Die Kapitel im Band `{}` haben keinen Manuskripttext, es gibt nichts zu \
                 exportieren.",
                one_line(book)
            ),
            Self::TooLarge { book } => write!(
                f,
                "Die Kapitel im Band `{}` sind zusammen zu groß, Writer liest sie nicht. Es \
                 wurde nichts exportiert.",
                one_line(book)
            ),
            Self::OutputTooLarge { book } => write!(
                f,
                "Die Datei zum Band `{}` würde zu groß. Es wurde nichts exportiert.",
                one_line(book)
            ),
            Self::Write { book } => write!(
                f,
                "Die Datei zum Band `{}` ließ sich nicht schreiben. Es wurde nichts exportiert.",
                one_line(book)
            ),
            Self::Read { path, reason } => write!(
                f,
                "{}: {} Es wurde nichts exportiert.",
                one_line(&path.to_string_lossy()),
                reason
            ),
        }
    }
}

impl std::error::Error for ExportError {}

/// The RTF of the manuscript of `document`. Each chapter starts on a new page; only the
/// manuscript text of a chapter gets in. A chapter without manuscript text and without a
/// title is left out.
#[must_use]
pub fn render(document: &Document, options: &ManuscriptOptions) -> String {
    let chapters: Vec<Prose> = document.chapters.iter().map(prose).collect();
    write(document, &chapters, options)
}

/// The manuscript text of `chapter` as prose.
fn prose(chapter: &ChapterText) -> Prose {
    read_prose(&manuscript_text(&chapter.markdown))
}

/// [`render`] with the prose of the chapters of `document`, in their order.
fn write(document: &Document, chapters: &[Prose], options: &ManuscriptOptions) -> String {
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
    for (chapter, prose) in document.chapters.iter().zip(chapters) {
        let Some(title) = chapter_start(chapter.title.as_deref(), prose) else {
            continue;
        };
        writer.start_page();
        if let Some(title) = title {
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

/// How a chapter starts in every export: `None` if it is left out, because it has no
/// manuscript text and no title, else `Some` with the `titel` to stand above its text as
/// its heading. That is only a `titel` that shows text, and only if the text does not
/// start with a heading of the first level of its own.
pub(crate) fn chapter_start<'a>(title: Option<&'a str>, prose: &Prose) -> Option<Option<&'a str>> {
    let has_heading = matches!(prose.blocks.first(), Some(Block::Heading { level: 1, .. }));
    let above = title.filter(|t| !has_heading && shows_text(t));
    if prose.blocks.is_empty() && above.is_none() {
        return None;
    }
    Some(above)
}

/// Whether `text` has a character a reader sees: one that is not blank, not invisible and
/// not a control character.
fn shows_text(text: &str) -> bool {
    one_line(text)
        .chars()
        .any(|c| !c.is_whitespace() && crate::xhtml::allowed(c))
}

/// The manuscript of the book in the folder `book` of `series`: a title page, then all
/// its chapters in the order of their file names, whatever their stage.
///
/// # Errors
///
/// If there is no such book, it has no chapters, none of them has manuscript text, one
/// of them cannot be read or they are larger than `MAX_SERIES_BYTES` in all.
pub fn export_book(
    series: &SeriesFolder,
    book: &str,
    options: &ManuscriptOptions,
) -> Result<Manuscript, ExportError> {
    book_within(series, book, options, MAX_SERIES_BYTES)
}

/// [`export_book`], reading no more than `budget` bytes in all.
fn book_within(
    series: &SeriesFolder,
    book: &str,
    options: &ManuscriptOptions,
    budget: u64,
) -> Result<Manuscript, ExportError> {
    let loaded = load_book(series, book, budget)?;
    let document = Document {
        title: loaded.title,
        subtitle: loaded.subtitle,
        title_page: true,
        chapters: loaded.chapters,
    };
    Ok(Manuscript {
        file_name: format!("{}.rtf", loaded.folder),
        rtf: write(&document, &loaded.texts, options),
    })
}

/// A book read for an export: what every format makes its file of.
pub(crate) struct LoadedBook {
    /// The name of its folder under `baende/`, as the loaded series has it.
    pub folder: String,
    /// The title of the book, without `band.yml` the name of its folder.
    pub title: String,
    /// The title of the series, if `reihe.yml` can be loaded.
    pub series: Option<String>,
    /// The number of the book as written in `band.yml`.
    pub number: Option<String>,
    /// The series and the number of the book in one line, as far as they are known.
    pub subtitle: Option<String>,
    /// The chapters in the order of their file names.
    pub chapters: Vec<ChapterText>,
    /// The manuscript text of each chapter as prose, in the same order.
    pub texts: Vec<Prose>,
}

/// Reads the chapters of the book in the folder `book` of `series`, no more than `budget`
/// bytes in all.
///
/// # Errors
///
/// If there is no such book, it has no chapters, none of them has manuscript text, one
/// of them cannot be read or they are larger than `budget` in all.
pub(crate) fn load_book(
    series: &SeriesFolder,
    book: &str,
    budget: u64,
) -> Result<LoadedBook, ExportError> {
    let folder = find_book(series, book)?;
    if folder.chapters.is_empty() {
        return Err(ExportError::NoChapters {
            book: book.to_owned(),
        });
    }
    let mut chapters = Vec::with_capacity(folder.chapters.len());
    let mut bytes = 0u64;
    for chapter in &folder.chapters {
        let text = read(series, &folder.folder, &chapter.file)?;
        bytes = bytes.saturating_add(text.markdown.len() as u64);
        if bytes > budget {
            return Err(ExportError::TooLarge {
                book: book.to_owned(),
            });
        }
        chapters.push(text);
    }
    let texts: Vec<Prose> = chapters.iter().map(prose).collect();
    if texts.iter().all(|p| p.blocks.is_empty()) {
        return Err(ExportError::NoText {
            book: book.to_owned(),
            chapter: None,
        });
    }
    let (title, number) = match &folder.book {
        Some(b) => (b.title.clone(), b.number.clone()),
        None => (folder.folder.clone(), None),
    };
    let series_title = series.series.as_ref().map(|s| s.title.clone());
    let subtitle = match (&series_title, &number) {
        (Some(series), Some(number)) => Some(format!("{series}, Band {number}")),
        (Some(series), None) => Some(series.clone()),
        (None, Some(number)) => Some(format!("Band {number}")),
        (None, None) => None,
    };
    Ok(LoadedBook {
        folder: folder.folder.clone(),
        title,
        series: series_title,
        number,
        subtitle,
        chapters,
        texts,
    })
}

/// The manuscript of the chapter file `chapter` of the book in the folder `book`,
/// without a title page.
///
/// # Errors
///
/// If there is no such book or chapter, the chapter has no manuscript text or cannot be
/// read.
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
    let texts = [prose(&text)];
    if texts[0].blocks.is_empty() {
        return Err(ExportError::NoText {
            book: book.to_owned(),
            chapter: Some(chapter.to_owned()),
        });
    }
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
        rtf: write(&document, &texts, options),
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
    // No part of the path below the series folder may be a link, and the chapter must be
    // a regular file: opening a pipe would wait for someone to write into it.
    let mut path = series.root.clone();
    let mut regular = false;
    for part in &relative {
        path.push(part);
        match fs::symlink_metadata(&path) {
            Ok(meta) if meta.file_type().is_symlink() => {
                return Err(refused("Verknüpfung, Writer folgt ihr nicht."));
            }
            Ok(meta) => regular = meta.file_type().is_file(),
            Err(_) => return Err(refused("Die Datei ist nicht lesbar.")),
        }
    }
    if !regular {
        return Err(refused("Keine gewöhnliche Datei, Writer liest sie nicht."));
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

#[cfg(test)]
mod tests {
    use std::fs;

    use writer_model::load_series;

    use super::{ExportError, ManuscriptOptions, book_within};

    #[test]
    fn a_book_larger_than_the_budget_gives_no_manuscript() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path();
        fs::create_dir_all(root.join("baende/b/manuskript")).expect("folder");
        fs::write(root.join("reihe.yml"), "titel: R\n").expect("file");
        fs::write(root.join("baende/b/manuskript/01.md"), "Eins.\n").expect("file");
        fs::write(root.join("baende/b/manuskript/02.md"), "Zwei.\n").expect("file");
        let series = load_series(root).expect("series");
        let o = ManuscriptOptions::default();
        assert!(book_within(&series, "b", &o, 12).is_ok());
        let e = book_within(&series, "b", &o, 11).expect_err("too large");
        assert_eq!(
            e,
            ExportError::TooLarge {
                book: "b".to_owned()
            }
        );
        assert_eq!(
            e.to_string(),
            "Die Kapitel im Band `b` sind zusammen zu groß, Writer liest sie nicht. Es \
             wurde nichts exportiert."
        );
    }
}
