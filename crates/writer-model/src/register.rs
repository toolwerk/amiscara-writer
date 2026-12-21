//! The register of the figures of a series: every figure of the almanac with its life dates
//! and, per book, the chapters that surely name it.
//!
//! [`crate::SeriesFolder::figure_register`] takes the certain places of the index of the
//! mentions; the model does not read the index itself, like the timeline. Suggestions of the
//! index do not count. The rules are described for authors in `docs/format.md`, section
//! "Personenregister".

use std::collections::HashMap;

use crate::entry::{EntryDetails, EntryKind};
use crate::folder::SeriesFolder;
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

use crate::timeline::{ChapterMention, book_label, chapter_name};

/// Characters of the title of a book or chapter in the register; a longer one is cut and
/// ends with `…`.
pub const MAX_REGISTER_TITLE: usize = 200;

/// Every figure of a series with where it is mentioned.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FigureRegister {
    /// Every figure of the almanac, also one mentioned nowhere, by name (see
    /// [`register_key`]), on equal names by id.
    pub figures: Vec<RegisterFigure>,
}

/// A figure in the register.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegisterFigure {
    /// Id of the figure.
    pub id: String,
    /// Name of the figure.
    pub name: String,
    /// `* <geburt>, † <tod>` as written, a missing part left out; empty without both.
    pub life: String,
    /// Number of its certain places in all chapters.
    pub mentions: usize,
    /// The books with a chapter that names it, in the order of [`SeriesFolder::books`].
    pub books: Vec<RegisterBook>,
}

/// A book in the line of a figure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegisterBook {
    /// Folder under `baende/`.
    pub folder: String,
    /// `Band <n>`, without `band` the name of the folder.
    pub label: String,
    /// `titel` of `band.yml`, cut after [`MAX_REGISTER_TITLE`] characters; empty
    /// without a readable one.
    pub title: String,
    /// The chapters that name the figure, in the order of the book.
    pub chapters: Vec<RegisterChapter>,
}

/// A chapter that names a figure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegisterChapter {
    /// File name in `manuskript/`.
    pub file: String,
    /// Title of the chapter, without one `Kapitel <n>` or the file name, cut after
    /// [`MAX_REGISTER_TITLE`] characters.
    pub name: String,
    /// Number of the certain places of the figure in the chapter, at least 1.
    pub mentions: usize,
}

impl SeriesFolder {
    /// The register of the figures with the certain places `mentions` of the index of the
    /// mentions. Places of other kinds, of chapters the outline does not have and of ids no
    /// figure has are passed over. Never fails; without places every figure stands without
    /// books.
    #[must_use]
    pub fn figure_register(&self, mentions: &[ChapterMention]) -> FigureRegister {
        // Chapters by book folder and file, as their position in the outline.
        let mut chapter_at: HashMap<(&str, &str), (usize, usize)> = HashMap::new();
        for (b, book) in self.books.iter().enumerate() {
            for (c, chapter) in book.chapters.iter().enumerate() {
                chapter_at
                    .entry((&book.folder, &chapter.file))
                    .or_insert((b, c));
            }
        }
        // Number of places per figure and chapter.
        let mut counts: HashMap<&str, HashMap<(usize, usize), usize>> = HashMap::new();
        for mention in mentions {
            if mention.kind != EntryKind::Figure {
                continue;
            }
            let Some(&at) = chapter_at.get(&(mention.book.as_str(), mention.chapter.as_str()))
            else {
                continue;
            };
            *counts
                .entry(mention.id.as_str())
                .or_default()
                .entry(at)
                .or_default() += 1;
        }

        let mut figures: Vec<(String, RegisterFigure)> = self
            .entries
            .iter()
            .filter(|entry| entry.kind == EntryKind::Figure)
            .map(|entry| {
                let mut places: Vec<((usize, usize), usize)> = counts
                    .get(entry.id.as_str())
                    .map(|of| of.iter().map(|(&at, &n)| (at, n)).collect())
                    .unwrap_or_default();
                places.sort_unstable();
                let mut books: Vec<RegisterBook> = Vec::new();
                let mut last_book = None;
                for ((b, c), n) in &places {
                    let book = &self.books[*b];
                    if last_book != Some(*b) {
                        last_book = Some(*b);
                        books.push(RegisterBook {
                            folder: book.folder.clone(),
                            label: book_label(book),
                            title: book
                                .book
                                .as_ref()
                                .map(|b| brief(b.title.trim()))
                                .unwrap_or_default(),
                            chapters: Vec::new(),
                        });
                    }
                    let chapter = &book.chapters[*c];
                    if let Some(last) = books.last_mut() {
                        last.chapters.push(RegisterChapter {
                            file: chapter.file.clone(),
                            name: brief(&chapter_name(chapter)),
                            mentions: *n,
                        });
                    }
                }
                let figure = RegisterFigure {
                    id: entry.id.clone(),
                    name: entry.name.clone(),
                    life: match &entry.details {
                        EntryDetails::Figure(f) => life(f.birth.as_deref(), f.death.as_deref()),
                        _ => String::new(),
                    },
                    mentions: places.iter().map(|(_, n)| n).sum(),
                    books,
                };
                (register_key(&entry.name), figure)
            })
            .collect();
        figures.sort_by(|(a, fa), (b, fb)| a.cmp(b).then_with(|| fa.id.cmp(&fb.id)));
        FigureRegister {
            figures: figures.into_iter().map(|(_, figure)| figure).collect(),
        }
    }
}

/// `text` cut after [`MAX_REGISTER_TITLE`] characters, then with `…`.
fn brief(text: &str) -> String {
    match text.char_indices().nth(MAX_REGISTER_TITLE) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_owned(),
    }
}

/// `* <birth>, † <death>`, each trimmed, a missing or blank part left out.
fn life(birth: Option<&str>, death: Option<&str>) -> String {
    let parts: Vec<String> = [("*", birth), ("†", death)]
        .into_iter()
        .filter_map(|(sign, value)| {
            let value = value.map(str::trim).filter(|v| !v.is_empty())?;
            Some(format!("{sign} {value}"))
        })
        .collect();
    parts.join(", ")
}

/// The key the register sorts names by: lower case without accents, so "Ärmel" stands with
/// the A and "Émile" with the E, `ß` as `ss`.
#[must_use]
pub fn register_key(name: &str) -> String {
    let mut key = String::with_capacity(name.len());
    for c in name.trim().nfd().filter(|&c| !is_combining_mark(c)) {
        for c in c.to_lowercase() {
            if c == 'ß' {
                key.push_str("ss");
            } else {
                key.push(c);
            }
        }
    }
    key
}

#[cfg(test)]
mod tests {
    use super::{life, register_key};

    #[test]
    fn life_dates_leave_out_what_is_missing() {
        assert_eq!(life(Some("1921"), Some("2003")), "* 1921, † 2003");
        assert_eq!(life(Some(" 1991-05-07 "), None), "* 1991-05-07");
        assert_eq!(life(None, Some("2024-07")), "† 2024-07");
        assert_eq!(life(Some("  "), None), "");
        assert_eq!(life(None, None), "");
    }

    #[test]
    fn umlauts_sort_with_their_vowel() {
        assert!(register_key("Ärmel") < register_key("Arnold"));
        assert!(register_key("Arnold") < register_key("Bertha"));
        assert_eq!(register_key("Straße"), "strasse");
        assert_eq!(register_key("Öde"), register_key("ode"));
        assert!(register_key("Edda") < register_key("Émile"));
        assert!(register_key("Émile") < register_key("Eva"));
        assert_eq!(register_key("Łódź"), "łodz");
    }
}
