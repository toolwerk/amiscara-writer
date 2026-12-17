//! A book as an e-book (EPUB 3).
//!
//! [`export_epub`] reads the chapters of a book like the manuscript does
//! ([`crate::manuscript`]) and puts them into one archive: a title page, a file for each
//! chapter, the table of contents in the form of EPUB 3 and, for older readers, in the
//! form of EPUB 2. Only the manuscript text of a chapter gets in.
//!
//! Nothing a chapter or a file of the series says names a file of the archive or stands in
//! it unmasked: the names of the files are fixed or counted, every text goes through
//! [`crate::xhtml::escape`]. The same book with the same options and the same time gives
//! the same bytes.

use std::fmt;
use std::io::{Cursor, Write as _};
use std::time::{SystemTime, UNIX_EPOCH};

use sha2::{Digest as _, Sha256};
use writer_model::{MAX_SERIES_BYTES, SeriesFolder, one_line};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, DateTime, ZipWriter};

use crate::manuscript::{ExportError, LoadedBook, chapter_start, load_book};
use crate::prose::Block;
use crate::xhtml::{allowed, body, escaped, plain};

/// How large the files of an e-book may be in all before they are packed. Masking makes a
/// text up to six times as large as its chapter; an e-book beyond this is one no reader
/// opens.
const MAX_EPUB_BYTES: u64 = 512 * 1024 * 1024;

/// How many characters the name of a chapter may have in the table of contents and a
/// title or a name in the data about the book. A longer one is cut.
const MAX_LABEL_CHARS: usize = 200;

/// The language of an e-book whose series names none that a reader could take.
const DEFAULT_LANGUAGE: &str = "de";

/// The folder of the archive with everything but the two files EPUB places itself.
const CONTENT: &str = "OEBPS";

const CONTAINER: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<container version=\"1.0\" xmlns=\"urn:oasis:names:tc:opendocument:xmlns:container\">\n\
<rootfiles>\n\
<rootfile full-path=\"OEBPS/content.opf\" media-type=\"application/oebps-package+xml\"/>\n\
</rootfiles>\n\
</container>\n";

/// The look of the text. Readers lay their own choice of font and size over it.
const STYLE: &str = "body { margin: 0 5%; line-height: 1.4; }\n\
h1 { font-size: 1.5em; margin: 2em 0 1em; text-align: left; }\n\
h2, h3, h4, h5, h6 { font-size: 1.1em; margin: 1.5em 0 0.5em; text-align: left; }\n\
p { margin: 0; text-indent: 1.2em; }\n\
h1 + p, h2 + p, h3 + p, h4 + p, h5 + p, h6 + p, p.scene + p, blockquote p, li p, aside p, \
td p { text-indent: 0; }\n\
p.scene { margin: 1em 0; text-indent: 0; text-align: center; }\n\
blockquote { margin: 1em 1.5em; }\n\
pre { white-space: pre-wrap; font-size: 0.9em; margin: 1em 0; }\n\
table { border-collapse: collapse; margin: 1em 0; }\n\
th, td { border: 1px solid; padding: 0.2em 0.5em; text-align: left; vertical-align: top; }\n\
section.footnotes { margin-top: 2em; border-top: 1px solid; padding-top: 0.5em; \
font-size: 0.9em; }\n\
section.footnotes aside { margin: 0.5em 0; }\n\
sup { font-size: 0.75em; line-height: 0; }\n\
div.title { margin-top: 20%; text-align: center; }\n\
div.title h1 { text-align: center; }\n\
div.title p { text-indent: 0; margin: 1em 0; }\n\
nav ol { list-style: none; padding: 0; }\n";

/// What the caller chooses for an e-book.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EpubOptions {
    /// The name of the author for the title page and the data about the book. Empty
    /// counts as not set.
    pub author: Option<String>,
    /// When the e-book was last changed, as it says itself. Without it the time of the
    /// export.
    pub modified: Option<SystemTime>,
}

/// An exported e-book.
#[derive(Clone, PartialEq, Eq)]
pub struct Epub {
    /// A name for the file: the folder of the book and the extension `.epub`.
    pub file_name: String,
    /// The file.
    pub bytes: Vec<u8>,
}

/// Says how large the file is instead of printing it.
impl fmt::Debug for Epub {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Epub")
            .field("file_name", &self.file_name)
            .field("bytes", &self.bytes.len())
            .finish()
    }
}

/// The e-book of the book in the folder `book` of `series`: a title page, then all its
/// chapters in the order of their file names, whatever their stage, each in a file of its
/// own. A chapter without manuscript text and without a title is left out.
///
/// # Errors
///
/// If there is no such book, it has no chapters, none of them has manuscript text, one
/// of them cannot be read, they are larger than `MAX_SERIES_BYTES` in all or the e-book
/// would be larger than Writer makes one.
pub fn export_epub(
    series: &SeriesFolder,
    book: &str,
    options: &EpubOptions,
) -> Result<Epub, ExportError> {
    epub_within(series, book, options, MAX_EPUB_BYTES)
}

/// [`export_epub`] with files of no more than `budget` bytes in all.
fn epub_within(
    series: &SeriesFolder,
    book: &str,
    options: &EpubOptions,
    budget: u64,
) -> Result<Epub, ExportError> {
    let loaded = load_book(series, book, MAX_SERIES_BYTES)?;
    let language = series
        .series
        .as_ref()
        .map(|s| s.language.trim())
        .filter(|l| is_language(l))
        .unwrap_or(DEFAULT_LANGUAGE);
    let meta = Meta::new(&loaded, language, options);
    let too_large = || ExportError::OutputTooLarge {
        book: book.to_owned(),
    };

    let mut files: Vec<(String, String)> = Vec::new();
    let mut entries: Vec<Entry> = Vec::new();
    let mut bytes = 0u64;
    for (chapter, prose) in loaded.chapters.iter().zip(&loaded.texts) {
        // As in the manuscript the title of the front matter is the heading of a chapter
        // that does not start with one of its own.
        let heading = match prose.blocks.first() {
            Some(Block::Heading { level: 1, text }) => Some(label(&plain(text))),
            _ => None,
        };
        let Some(above) = chapter_start(chapter.title.as_deref(), prose) else {
            continue;
        };
        let above = above.map(label);
        let title = chapter
            .title
            .as_deref()
            .map(label)
            .filter(|t| !t.is_empty());
        let number = entries.len() + 1;
        // A heading that shows no text, as one of a footnote only, names nothing.
        let label = heading
            .filter(|h| !h.is_empty())
            .or_else(|| title.clone())
            .unwrap_or_else(|| format!("Kapitel {number}"));
        let name = format!("chapter-{number:03}.xhtml");
        let text = page(&meta, &label, &body(above.as_deref(), &prose.blocks));
        bytes = bytes.saturating_add(text.len() as u64);
        if bytes > budget {
            return Err(too_large());
        }
        files.push((name.clone(), text));
        entries.push(Entry {
            id: format!("chapter-{number:03}"),
            file: name,
            label,
        });
    }

    let fixed = [
        ("content.opf", meta.package(&entries)),
        ("nav.xhtml", meta.nav(&entries)),
        ("toc.ncx", meta.ncx(&entries)),
        ("style.css", STYLE.to_owned()),
        ("title.xhtml", meta.title_page()),
    ];
    for (_, text) in &fixed {
        bytes = bytes.saturating_add(text.len() as u64);
    }
    if bytes > budget {
        return Err(too_large());
    }

    let failed = |_| ExportError::Write {
        book: book.to_owned(),
    };
    let packed = pack(&fixed, &files).map_err(failed)?;
    Ok(Epub {
        file_name: format!("{}.epub", loaded.folder),
        bytes: packed,
    })
}

/// The archive: first `mimetype`, stored as it is, then everything else compressed. No
/// entry has a time of its own, so that the same book gives the same file.
fn pack(
    fixed: &[(&str, String)],
    chapters: &[(String, String)],
) -> zip::result::ZipResult<Vec<u8>> {
    let stored = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Stored)
        .last_modified_time(DateTime::default())
        .unix_permissions(0o644);
    let deflated = stored.compression_method(CompressionMethod::Deflated);
    let mut archive = ZipWriter::new(Cursor::new(Vec::new()));
    archive.start_file("mimetype", stored)?;
    archive.write_all(b"application/epub+zip")?;
    archive.start_file("META-INF/container.xml", deflated)?;
    archive.write_all(CONTAINER.as_bytes())?;
    for (name, text) in fixed {
        archive.start_file(format!("{CONTENT}/{name}"), deflated)?;
        archive.write_all(text.as_bytes())?;
    }
    for (name, text) in chapters {
        archive.start_file(format!("{CONTENT}/{name}"), deflated)?;
        archive.write_all(text.as_bytes())?;
    }
    Ok(archive.finish()?.into_inner())
}

/// A chapter in the table of contents.
struct Entry {
    /// Its name in the list of files of the package.
    id: String,
    /// Its file, counted, never a name from the series.
    file: String,
    /// What the table of contents calls it.
    label: String,
}

/// What the files of an e-book say about the book. Every text is masked already.
struct Meta {
    title: String,
    subtitle: Option<String>,
    author: Option<String>,
    series: Option<String>,
    /// The number of the book in its series, if it is a number.
    position: Option<String>,
    /// The language as a tag that [`is_language`] takes, so that it needs no masking.
    language: String,
    identifier: String,
    modified: String,
}

impl Meta {
    fn new(book: &LoadedBook, language: &str, options: &EpubOptions) -> Self {
        let text = |t: &str| Some(label(t)).filter(|t| !t.is_empty());
        let title = text(&book.title).unwrap_or_else(|| label(&book.folder));
        let series = book.series.as_deref().and_then(text);
        Self {
            identifier: identifier(book.series.as_deref().unwrap_or(""), &book.folder),
            title: escaped(&title),
            subtitle: book.subtitle.as_deref().and_then(text).map(|t| escaped(&t)),
            author: options
                .author
                .as_deref()
                .and_then(text)
                .map(|t| escaped(&t)),
            series: series.map(|t| escaped(&t)),
            position: book
                .number
                .as_deref()
                .map(str::trim)
                .filter(|n| is_position(n))
                .map(str::to_owned),
            language: language.to_owned(),
            modified: timestamp(options.modified.unwrap_or_else(SystemTime::now)),
        }
    }

    /// The package: what the book is, which files it has and in which order they are read.
    fn package(&self, entries: &[Entry]) -> String {
        let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
        out.push_str(&format!(
            "<package xmlns=\"http://www.idpf.org/2007/opf\" version=\"3.0\" \
             unique-identifier=\"pub-id\" xml:lang=\"{}\">\n\
             <metadata xmlns:dc=\"http://purl.org/dc/elements/1.1/\">\n\
             <dc:identifier id=\"pub-id\">{}</dc:identifier>\n\
             <dc:title>{}</dc:title>\n\
             <dc:language>{}</dc:language>\n",
            self.language, self.identifier, self.title, self.language
        ));
        if let Some(author) = &self.author {
            out.push_str(&format!("<dc:creator>{author}</dc:creator>\n"));
        }
        out.push_str(&format!(
            "<meta property=\"dcterms:modified\">{}</meta>\n",
            self.modified
        ));
        if let Some(series) = &self.series {
            out.push_str(&format!(
                "<meta property=\"belongs-to-collection\" id=\"series\">{series}</meta>\n\
                 <meta refines=\"#series\" property=\"collection-type\">series</meta>\n"
            ));
            if let Some(position) = &self.position {
                out.push_str(&format!(
                    "<meta refines=\"#series\" property=\"group-position\">{position}</meta>\n"
                ));
            }
        }
        out.push_str(
            "</metadata>\n\
             <manifest>\n\
             <item id=\"nav\" href=\"nav.xhtml\" media-type=\"application/xhtml+xml\" \
             properties=\"nav\"/>\n\
             <item id=\"ncx\" href=\"toc.ncx\" media-type=\"application/x-dtbncx+xml\"/>\n\
             <item id=\"style\" href=\"style.css\" media-type=\"text/css\"/>\n\
             <item id=\"title\" href=\"title.xhtml\" media-type=\"application/xhtml+xml\"/>\n",
        );
        for entry in entries {
            out.push_str(&format!(
                "<item id=\"{}\" href=\"{}\" media-type=\"application/xhtml+xml\"/>\n",
                entry.id, entry.file
            ));
        }
        out.push_str("</manifest>\n<spine toc=\"ncx\">\n<itemref idref=\"title\"/>\n");
        for entry in entries {
            out.push_str(&format!("<itemref idref=\"{}\"/>\n", entry.id));
        }
        out.push_str("</spine>\n</package>\n");
        out
    }

    /// The table of contents of EPUB 3: one entry for each chapter.
    fn nav(&self, entries: &[Entry]) -> String {
        let mut inner = String::from("<nav epub:type=\"toc\" id=\"toc\">\n<h1>Inhalt</h1>\n<ol>\n");
        for entry in entries {
            inner.push_str(&format!(
                "<li><a href=\"{}\">{}</a></li>\n",
                entry.file,
                escaped(&entry.label)
            ));
        }
        inner.push_str("</ol>\n</nav>\n");
        page(self, "Inhalt", &inner)
    }

    /// The table of contents of EPUB 2, for readers that know no other.
    fn ncx(&self, entries: &[Entry]) -> String {
        let mut out = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
             <ncx xmlns=\"http://www.daisy.org/z3986/2005/ncx/\" version=\"2005-1\">\n\
             <head>\n\
             <meta name=\"dtb:uid\" content=\"{}\"/>\n\
             <meta name=\"dtb:depth\" content=\"1\"/>\n\
             <meta name=\"dtb:totalPageCount\" content=\"0\"/>\n\
             <meta name=\"dtb:maxPageNumber\" content=\"0\"/>\n\
             </head>\n\
             <docTitle><text>{}</text></docTitle>\n\
             <navMap>\n",
            self.identifier, self.title
        );
        for (index, entry) in entries.iter().enumerate() {
            let order = index + 1;
            out.push_str(&format!(
                "<navPoint id=\"nav-{order}\" playOrder=\"{order}\">\
                 <navLabel><text>{}</text></navLabel>\
                 <content src=\"{}\"/></navPoint>\n",
                escaped(&entry.label),
                entry.file
            ));
        }
        out.push_str("</navMap>\n</ncx>\n");
        out
    }

    /// The title page: the title, the series with the number of the book and the author.
    fn title_page(&self) -> String {
        let mut inner = format!("<div class=\"title\">\n<h1>{}</h1>\n", self.title);
        for line in [&self.subtitle, &self.author].into_iter().flatten() {
            inner.push_str(&format!("<p>{line}</p>\n"));
        }
        inner.push_str("</div>\n");
        page(self, "Titel", &inner)
    }
}

/// An XHTML file of the e-book with `inner` as its body. `name` is its title, unmasked.
fn page(meta: &Meta, name: &str, inner: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE html>\n\
         <html xmlns=\"http://www.w3.org/1999/xhtml\" \
         xmlns:epub=\"http://www.idpf.org/2007/ops\" xml:lang=\"{lang}\" lang=\"{lang}\">\n\
         <head>\n\
         <meta charset=\"utf-8\"/>\n\
         <title>{}</title>\n\
         <link rel=\"stylesheet\" type=\"text/css\" href=\"style.css\"/>\n\
         </head>\n\
         <body>\n{inner}</body>\n\
         </html>\n",
        escaped(name),
        lang = meta.language,
    )
}

/// `text` as a name on one line of no more than [`MAX_LABEL_CHARS`] characters, without
/// blanks around it.
fn label(text: &str) -> String {
    // What `escape` leaves out is left out here, so that a name of such characters only
    // counts as empty.
    let line: String = one_line(text).chars().filter(|c| allowed(*c)).collect();
    let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= MAX_LABEL_CHARS {
        return line;
    }
    let mut cut: String = line.chars().take(MAX_LABEL_CHARS - 1).collect();
    cut.push('…');
    cut
}

/// Whether `language` is a tag a reader can take: parts of ASCII letters and digits with
/// hyphens between them, the first part letters only, 35 characters at most.
fn is_language(language: &str) -> bool {
    let mut parts = language.split('-');
    let first = parts.next().unwrap_or("");
    language.len() <= 35
        && !first.is_empty()
        && first.chars().all(|c| c.is_ascii_alphabetic())
        && parts.all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_alphanumeric()))
}

/// Whether `number` is a position in a series: digits, at most with a fraction.
fn is_position(number: &str) -> bool {
    let (whole, fraction) = number.split_once('.').unwrap_or((number, "0"));
    let digits = |s: &str| !s.is_empty() && s.len() <= 6 && s.chars().all(|c| c.is_ascii_digit());
    digits(whole) && digits(fraction)
}

/// The identifier of the book `folder` of the series `series`: always the same for the
/// same book, so that a reader takes a new export for a new version of it.
fn identifier(series: &str, folder: &str) -> String {
    let mut hash = Sha256::new();
    hash.update(series.as_bytes());
    hash.update([0]);
    hash.update(folder.as_bytes());
    let hash = hash.finalize();
    let mut b = [0u8; 16];
    b.copy_from_slice(&hash[..16]);
    // A UUID of version 8 (made by its own rule) in the variant of RFC 9562.
    b[6] = (b[6] & 0x0f) | 0x80;
    b[8] = (b[8] & 0x3f) | 0x80;
    let hex: String = b.iter().map(|byte| format!("{byte:02x}")).collect();
    format!(
        "urn:uuid:{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    )
}

/// `time` in UTC as EPUB wants it: `2026-01-31T12:00:00Z`. A time before 1970 is 1970, one
/// after the year 9999 is its last second.
fn timestamp(time: SystemTime) -> String {
    const LAST: u64 = 253_402_300_799;
    let seconds = time
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs().min(LAST));
    let (days, rest) = (seconds / 86_400, seconds % 86_400);
    // The civil date of a day number, counted in eras of 400 years from 0000-03-01.
    let z = days + 719_468;
    let era = z / 146_097;
    let day_of_era = z % 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    let year = year_of_era + era * 400 + u64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rest / 3_600,
        rest % 3_600 / 60,
        rest % 60
    )
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::time::{Duration, UNIX_EPOCH};

    use writer_model::load_series;

    use super::{EpubOptions, epub_within, identifier, is_language, is_position, label, timestamp};
    use crate::manuscript::ExportError;

    #[test]
    fn a_time_is_written_in_utc() {
        let at = |seconds: u64| timestamp(UNIX_EPOCH + Duration::from_secs(seconds));
        assert_eq!(at(0), "1970-01-01T00:00:00Z");
        assert_eq!(at(951_782_399), "2000-02-28T23:59:59Z");
        assert_eq!(at(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(at(951_868_800), "2000-03-01T00:00:00Z");
        assert_eq!(at(1_797_033_600), "2026-12-12T00:00:00Z");
        assert_eq!(at(4_107_542_399), "2100-02-28T23:59:59Z");
        assert_eq!(at(4_107_542_400), "2100-03-01T00:00:00Z");
        assert_eq!(at(300_000_000_000), "9999-12-31T23:59:59Z");
        assert_eq!(
            timestamp(UNIX_EPOCH - Duration::from_secs(1)),
            "1970-01-01T00:00:00Z"
        );
    }

    #[test]
    fn the_identifier_is_a_uuid_that_stays_with_the_book() {
        let id = identifier("Reihe", "01-band");
        assert_eq!(id, identifier("Reihe", "01-band"));
        assert_ne!(id, identifier("Reihe", "02-band"));
        assert_ne!(id, identifier("Reihe0", "1-band"));
        assert_ne!(identifier("a", "b"), identifier("", "a\u{0}b"));
        let uuid = id.strip_prefix("urn:uuid:").expect("prefix");
        let parts: Vec<&str> = uuid.split('-').collect();
        assert_eq!(
            parts.iter().map(|p| p.len()).collect::<Vec<_>>(),
            [8, 4, 4, 4, 12]
        );
        assert!(uuid.chars().all(|c| c == '-' || c.is_ascii_hexdigit()));
        assert!(parts[2].starts_with('8'));
        assert!(matches!(parts[3].as_bytes()[0], b'8' | b'9' | b'a' | b'b'));
    }

    #[test]
    fn only_a_plain_tag_is_a_language_and_only_a_number_a_position() {
        for yes in ["de", "de-AT", "en-US", "zh-Hant-TW", "de-1996"] {
            assert!(is_language(yes), "{yes}");
        }
        for no in [
            "",
            "-",
            "de-",
            "-de",
            "de--AT",
            "1de",
            "de_AT",
            "de\" x=\"",
            "de AT",
            "dé",
            "abcdefgh-abcdefgh-abcdefgh-abcdefgh-a",
        ] {
            assert!(!is_language(no), "{no}");
        }
        for yes in ["1", "12", "9.5", "001"] {
            assert!(is_position(yes), "{yes}");
        }
        for no in ["", "Q4", "1.", ".5", "1.2.3", "-1", "1 ", "1234567", "١"] {
            assert!(!is_position(no), "{no}");
        }
    }

    #[test]
    fn a_label_is_one_line_and_cut() {
        assert_eq!(label("  Ein\n Titel\t hier \u{202e}"), "Ein Titel hier");
        assert_eq!(label("\u{fffe} \u{ffff}\u{1}"), "");
        let long = label(&"ä".repeat(500));
        assert_eq!(long.chars().count(), 200);
        assert!(long.ends_with('…'));
        assert_eq!(label(&"x".repeat(200)), "x".repeat(200));
    }

    #[test]
    fn an_e_book_larger_than_the_budget_is_not_made() {
        let dir = tempfile::tempdir().expect("tempdir");
        let root = dir.path();
        fs::create_dir_all(root.join("baende/b/manuskript")).expect("folder");
        fs::write(root.join("reihe.yml"), "titel: R\n").expect("file");
        fs::write(root.join("baende/b/manuskript/01.md"), "Eins.\n").expect("file");
        fs::write(root.join("baende/b/manuskript/02.md"), "Zwei.\n").expect("file");
        let series = load_series(root).expect("series");
        let o = EpubOptions::default();
        let all = epub_within(&series, "b", &o, u64::MAX).expect("e-book");
        assert_eq!(all.file_name, "b.epub");
        // Too small for the chapters, and too small for the files around them.
        for budget in [0, 400, 1_500] {
            let e = epub_within(&series, "b", &o, budget).expect_err("too large");
            assert_eq!(
                e,
                ExportError::OutputTooLarge {
                    book: "b".to_owned()
                },
                "{budget}"
            );
        }
    }
}
