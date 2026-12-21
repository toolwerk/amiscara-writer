//! The events of a series: their date or period, place, participants and the places in the
//! books that tell them.
//!
//! [`crate::SeriesFolder::events`] reads the fields of every entry under `ereignisse/` with
//! the calendar and the almanac, [`crate::SeriesFolder::source`] reads a source such as
//! `Band 2, Kapitel 1`. The form is described for authors in `docs/format.md`, section
//! "Ereignisse".

use std::collections::HashMap;
use std::path::PathBuf;

use crate::calendar::{Anchors, Calendar, DateSpan};
use crate::entry::Event;
use crate::folder::BookFolder;
use crate::wiki::Resolution;

/// An entry of the kind event with its fields read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeriesEvent {
    /// Id of the entry.
    pub id: String,
    /// File of the entry relative to the series folder, see [`crate::Entry::path`].
    pub path: PathBuf,
    /// `name`.
    pub name: String,
    /// `datum`; `None` if it is missing or cannot be read, or without a calendar.
    pub date: Option<DateSpan>,
    /// `ende`, included: the period reaches up to `end.last`. `None` without `date`, if it
    /// is missing or cannot be read, or if it lies before `date`.
    pub end: Option<DateSpan>,
    /// `ort`.
    pub place: Option<Named>,
    /// `beteiligte`.
    pub participants: Vec<Named>,
    /// `quelle`: each source as written, with the place in the books it names.
    pub sources: Vec<(String, Option<SourcePlace>)>,
}

/// A name in a field and what it leads to in the almanac.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Named {
    /// As written, without blanks at its edges.
    pub text: String,
    /// Like a wiki-link `[[text]]`.
    pub resolved: Resolution,
}

/// A book or one of its chapters, named by a source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourcePlace {
    /// Folder under `baende/`.
    pub book: String,
    /// File name in `manuskript/`; `None` if the source names the book as a whole.
    pub chapter: Option<String>,
}

/// The word a source begins with to name a book.
const BOOK: &str = "Band";

/// What follows the word `Band` at the start of `source`; `None` if it does not begin
/// with that word.
fn behind_book(source: &str) -> Option<&str> {
    let rest = source.trim_start().strip_prefix(BOOK)?;
    let ends = |c: char| c.is_whitespace() || c == ',';
    (rest.is_empty() || rest.starts_with(ends)).then_some(rest)
}

/// Whether `source` is written as a place in the books, whether there is such a place or
/// not.
pub(crate) fn names_book(source: &str) -> bool {
    behind_book(source).is_some()
}

/// The books and chapters of a series by the numbers sources name them with. Built once,
/// so that many sources do not each search all chapters.
pub(crate) struct BookIndex<'a> {
    /// By the value of `band`.
    books: HashMap<&'a str, IndexedBook<'a>>,
}

struct IndexedBook<'a> {
    folder: &'a str,
    /// File names by the value of `kapitel` in lower case.
    chapters: HashMap<String, &'a str>,
}

/// A book with its number and those of its chapters, for [`BookIndex::of`].
pub(crate) struct NumberedBook<'a> {
    pub folder: &'a str,
    /// The value of `band`.
    pub number: &'a str,
    /// The value of `kapitel` and the file name of every chapter that has one, in order.
    pub chapters: Vec<(&'a str, &'a str)>,
}

impl<'a> NumberedBook<'a> {
    /// `None` if the book has no `band`.
    pub(crate) fn of(book: &'a BookFolder) -> Option<Self> {
        Some(Self {
            folder: &book.folder,
            number: book.book.as_ref()?.number.as_deref()?,
            chapters: book
                .chapters
                .iter()
                .filter_map(|c| Some((c.chapter.number.as_deref()?, c.file.as_str())))
                .collect(),
        })
    }
}

/// `kapitel` the way sources are compared with it.
pub(crate) fn chapter_key(number: &str) -> String {
    number.trim().to_lowercase()
}

/// What `source` says behind the comma without the word `Kapitel`: the number it names a
/// chapter with. `None` if it names no chapter of a book.
pub(crate) fn chapter_part(source: &str) -> Option<&str> {
    let (_, chapter) = behind_book(source)?.split_once(',')?;
    let chapter = chapter.trim();
    Some(chapter.strip_prefix("Kapitel ").unwrap_or(chapter).trim())
}

/// `source` with the whole number it names a chapter with replaced by `number`, every
/// other character as before. `None` if it names no chapter by a whole number.
pub(crate) fn with_chapter_number(source: &str, number: &str) -> Option<String> {
    let digits = chapter_part(source)?;
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    // `digits` ends the source but for blanks.
    let end = source.trim_end().len();
    let start = end - digits.len();
    Some(format!("{}{number}{}", &source[..start], &source[end..]))
}

/// `source` with the number of its book replaced by `number`, every other character as
/// before. `None` if it names no chapter of a book.
pub(crate) fn with_book_number(source: &str, number: &str) -> Option<String> {
    let rest = behind_book(source)?;
    let (written, _) = rest.split_once(',')?;
    let old = written.trim();
    let start = source.len() - rest.len() + (written.len() - written.trim_start().len());
    let end = start + old.len();
    Some(format!("{}{number}{}", &source[..start], &source[end..]))
}

impl<'a> BookIndex<'a> {
    /// Of two books or two chapters of a book with the same number the first counts.
    pub(crate) fn new(books: &'a [BookFolder]) -> Self {
        Self::of(books.iter().filter_map(NumberedBook::of))
    }

    /// As [`BookIndex::new`], from the numbers alone.
    pub(crate) fn of(books: impl IntoIterator<Item = NumberedBook<'a>>) -> Self {
        let mut index = HashMap::new();
        for book in books {
            index.entry(book.number.trim()).or_insert_with(|| {
                let mut chapters = HashMap::new();
                for (number, file) in book.chapters {
                    chapters.entry(chapter_key(number)).or_insert(file);
                }
                IndexedBook {
                    folder: book.folder,
                    chapters,
                }
            });
        }
        Self { books: index }
    }

    /// The place `text` names: `Band <n>`, `Band <n>, Kapitel <k>` or `Band <n>, <k>` with
    /// the values of `band` in `band.yml` and `kapitel` in the chapter. `None` for any
    /// other text and if there is no such book or chapter.
    pub(crate) fn place(&self, text: &str) -> Option<SourcePlace> {
        let rest = behind_book(text)?;
        let number = rest.split_once(',').map_or(rest, |(number, _)| number);
        let book = self.books.get(number.trim())?;
        let chapter = match chapter_part(text) {
            None => None,
            Some(chapter) => Some((*book.chapters.get(&chapter_key(chapter))?).to_owned()),
        };
        Some(SourcePlace {
            book: book.folder.to_owned(),
            chapter,
        })
    }
}

/// `datum` and `ende` of an event in `calendar`, and for what cannot be used the field and
/// the reason.
pub(crate) fn event_dates(
    event: &Event,
    calendar: &Calendar,
    anchors: &Anchors,
) -> (
    Option<DateSpan>,
    Option<DateSpan>,
    Vec<(&'static str, String)>,
) {
    let mut problems = Vec::new();
    let mut parse = |field: &'static str, text: &str| match calendar.parse_date(text, anchors) {
        Ok(span) => Some(span),
        Err(e) => {
            problems.push((field, e.0));
            None
        }
    };
    let date = event.date.as_deref().and_then(|text| parse("datum", text));
    // Without a readable date the end does not count and is not read, so that there is
    // one message only.
    let mut end = match (&date, event.end.as_deref()) {
        (Some(_), Some(text)) => parse("ende", text),
        _ => None,
    };
    if event.date.is_none() && event.end.is_some() {
        problems.push(("ende", "Ohne `datum` zählt das Ende nicht.".to_owned()));
    }
    if let (Some(date), Some(last)) = (&date, &end)
        && last.last < date.first
    {
        problems.push(("ende", "Das Ende liegt vor dem Datum.".to_owned()));
        end = None;
    }
    (date, end, problems)
}

#[cfg(test)]
mod tests {
    use super::{
        BookIndex, SourcePlace, event_dates, names_book, with_book_number, with_chapter_number,
    };
    use crate::book::{StoryTime, read_book};
    use crate::calendar::{Anchors, Calendar};
    use crate::chapter::read_chapter;
    use crate::entry::Event;
    use crate::folder::{BookFolder, ChapterFile};

    fn book(folder: &str, yml: &str, chapters: &[(&str, &str)]) -> BookFolder {
        BookFolder {
            folder: folder.to_owned(),
            book: read_book(yml).value,
            chapters: chapters
                .iter()
                .map(|(file, number)| ChapterFile {
                    file: (*file).to_owned(),
                    chapter: read_chapter(&format!("---\nkapitel: {number}\n---\n"))
                        .value
                        .expect("chapter"),
                    scenes: Vec::new(),
                    byte_order_mark: false,
                    words: 0,
                })
                .collect(),
        }
    }

    fn books() -> Vec<BookFolder> {
        vec![
            book(
                "01-flut",
                "band: 1\ntitel: Flut\n",
                &[("00.md", "Prolog"), ("01.md", "1")],
            ),
            book("02-ebbe", "band: Q4\ntitel: Ebbe\n", &[("01.md", "9.5")]),
            book("03-doppelt", "band: 1\ntitel: Doppelt\n", &[]),
            book("04-ohne", "titel: Ohne\n", &[]),
        ]
    }

    fn place(book: &str, chapter: Option<&str>) -> Option<SourcePlace> {
        Some(SourcePlace {
            book: book.to_owned(),
            chapter: chapter.map(str::to_owned),
        })
    }

    #[test]
    fn a_source_names_a_book_or_a_chapter() {
        let books = books();
        let index = BookIndex::new(&books);
        for (text, expected) in [
            ("Band 1, Kapitel 1", place("01-flut", Some("01.md"))),
            ("  Band  1 ,1 ", place("01-flut", Some("01.md"))),
            ("Band 1, Prolog", place("01-flut", Some("00.md"))),
            ("Band 1, prolog", place("01-flut", Some("00.md"))),
            ("Band 1", place("01-flut", None)),
            ("Band Q4, Kapitel 9.5", place("02-ebbe", Some("01.md"))),
        ] {
            assert_eq!(index.place(text), expected, "{text}");
        }
    }

    #[test]
    fn other_sources_lead_nowhere() {
        let books = books();
        let index = BookIndex::new(&books);
        for text in [
            "Band 3",
            "Band 1, Kapitel 7",
            "Band 1, Kapitel 1, Absatz 2",
            "Band 1,",
            "Band 1 Kapitel 1",
            "Band1",
            "Band",
            "Band, Kapitel 1",
            "Bandit, Kapitel 1",
            "Hafenbuch, Blatt 3",
            "",
        ] {
            assert_eq!(index.place(text), None, "{text}");
        }
        for text in [" Band 3", "Band", "Band, Kapitel 1", "Band,1"] {
            assert!(names_book(text), "{text}");
        }
        assert!(!names_book("Band1"));
        assert!(!names_book("Bandit"));
        assert!(!names_book("Brief aus Band 1"));
    }

    #[test]
    fn only_the_digits_of_the_chapter_change() {
        for (source, expected) in [
            ("Band 3, Kapitel 3", Some("Band 3, Kapitel 12")),
            ("Band 3, 3", Some("Band 3, 12")),
            ("  Band  3 ,3 ", Some("  Band  3 ,12 ")),
            ("Band 3, Kapitel  03", Some("Band 3, Kapitel  12")),
            ("Band 3", None),
            ("Band 3,", None),
            ("Band 3, Prolog", None),
            ("Band 3, Kapitel 9.5", None),
            ("Band 3, Kapitel 1, Absatz 2", None),
            ("Hafenbuch, Blatt 3", None),
        ] {
            assert_eq!(
                with_chapter_number(source, "12").as_deref(),
                expected,
                "{source}"
            );
        }
    }

    #[test]
    fn the_number_of_the_book_alone_is_replaced() {
        for (source, expected) in [
            ("Band 1, Kapitel 3", Some("Band 12, Kapitel 3")),
            (" Band  1 ,3 ", Some(" Band  12 ,3 ")),
            ("Band Eins, Prolog", Some("Band 12, Prolog")),
            ("Band 1", None),
            ("Hafenbuch, Blatt 3", None),
        ] {
            assert_eq!(
                with_book_number(source, "12").as_deref(),
                expected,
                "{source}"
            );
        }
    }

    /// First and last day of date and end, and the fields with a problem.
    type Dates = (Option<(i64, i64)>, Option<(i64, i64)>, Vec<&'static str>);

    fn dates(date: Option<&str>, end: Option<&str>) -> Dates {
        let anchors = Anchors::new([(
            "2".to_owned(),
            StoryTime {
                start: Some("1488-04".into()),
                end: Some("1488-06".into()),
                ..StoryTime::default()
            },
        )]);
        let event = Event {
            date: date.map(str::to_owned),
            end: end.map(str::to_owned),
            ..Event::default()
        };
        let (date, end, problems) = event_dates(&event, &Calendar::gregorian(), &anchors);
        (
            date.map(|d| (d.first, d.last)),
            end.map(|d| (d.first, d.last)),
            problems.into_iter().map(|(field, _)| field).collect(),
        )
    }

    /// First and last day of `text`.
    fn span(text: &str) -> (i64, i64) {
        let span = Calendar::gregorian()
            .parse_date(text, &Anchors::default())
            .expect("date");
        (span.first, span.last)
    }

    #[test]
    fn an_event_has_a_date_or_a_period() {
        let day = span("1488-04-02");
        assert_eq!(
            dates(Some("1488-04-02"), None),
            (Some(day), None, Vec::new())
        );
        assert_eq!(
            dates(Some("1488-04-02"), Some("1488-04-02")),
            (Some(day), Some(day), Vec::new())
        );
        assert_eq!(
            dates(Some("um 1488-04-02"), Some("Ende Band 2")),
            (
                Some((day.0 - 1, day.1 + 1)),
                Some(span("1488-06")),
                Vec::new()
            )
        );
        assert_eq!(
            dates(Some("Band 2"), Some("1488-04-02")),
            (Some(span("1488-04")), Some(day), Vec::new())
        );
        assert_eq!(dates(None, None), (None, None, Vec::new()));
    }

    #[test]
    fn unusable_dates_are_left_out_with_a_reason() {
        let day = span("1488-04-02");
        assert_eq!(
            dates(Some("1488-04-02"), Some("1488-04-01")),
            (Some(day), None, vec!["ende"])
        );
        assert_eq!(dates(None, Some("1488-04-01")), (None, None, vec!["ende"]));
        assert_eq!(
            dates(Some("irgendwann"), Some("1488-04-01")),
            (None, None, vec!["datum"])
        );
        assert_eq!(
            dates(Some("1488-04-02"), Some("Band 7")),
            (Some(day), None, vec!["ende"])
        );
        assert_eq!(dates(Some("x"), Some("y")), (None, None, vec!["datum"]));
        assert_eq!(dates(None, Some("y")), (None, None, vec!["ende"]));
    }
}
