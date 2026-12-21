//! The e-book of the test series and of folders made for a case: the archive, its files
//! and what they say to each other.

use std::collections::BTreeMap;
use std::fs;
use std::io::{Cursor, Read as _};
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use roxmltree::{Document, ParsingOptions};
use writer_export::{EpubOptions, ExportError, export_epub};
use writer_model::load_series;
use writer_model::testdaten::reihe_pfad;
use zip::{CompressionMethod, DateTime, ZipArchive};

const BOOK: &str = "01-steuerpruefung";
const XHTML: &str = "http://www.w3.org/1999/xhtml";
const OPS: &str = "http://www.idpf.org/2007/ops";

fn at_time(author: Option<&str>) -> EpubOptions {
    EpubOptions {
        author: author.map(str::to_owned),
        modified: Some(UNIX_EPOCH + Duration::from_secs(1_797_033_600)),
    }
}

fn write(root: &Path, path: &str, text: impl AsRef<[u8]>) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().expect("parent")).expect("folder");
    fs::write(path, text).expect("file");
}

/// A series folder with the book `b` and `chapters` as its files.
fn series_with(chapters: &[(&str, &str)]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("tempdir");
    write(dir.path(), "reihe.yml", "titel: Die Reihe\n");
    write(
        dir.path(),
        "baende/b/band.yml",
        "titel: Der Band\nband: 2\n",
    );
    for (file, text) in chapters {
        write(dir.path(), &format!("baende/b/manuskript/{file}"), text);
    }
    dir
}

/// The entries of the archive in their order: name, method, content.
fn entries(bytes: &[u8]) -> Vec<(String, CompressionMethod, String)> {
    let mut archive = ZipArchive::new(Cursor::new(bytes)).expect("archive");
    (0..archive.len())
        .map(|index| {
            let mut file = archive.by_index(index).expect("entry");
            let mut text = String::new();
            file.read_to_string(&mut text).expect("UTF-8");
            let name = file.name().expect("name").into_owned();
            (name, file.compression(), text)
        })
        .collect()
}

/// The files of the e-book of the book `b` in `root` by their name.
fn files(root: &Path, options: &EpubOptions) -> BTreeMap<String, String> {
    let series = load_series(root).expect("series");
    let epub = export_epub(&series, "b", options).expect("e-book");
    entries(&epub.bytes)
        .into_iter()
        .map(|(name, _, text)| (name, text))
        .collect()
}

/// `text` as XML; fails with the text if it is not well-formed.
fn parse(text: &str) -> Document<'_> {
    let options = ParsingOptions {
        allow_dtd: true,
        ..ParsingOptions::default()
    };
    Document::parse_with_options(text, options)
        .unwrap_or_else(|e| panic!("kein wohlgeformtes XML ({e}):\n{text}"))
}

/// The values of the attribute `attribute` of all elements `tag` in `text`, in order.
fn attributes(text: &str, tag: &str, attribute: &str) -> Vec<String> {
    parse(text)
        .descendants()
        .filter(|n| n.has_tag_name(tag))
        .filter_map(|n| n.attribute(attribute))
        .map(str::to_owned)
        .collect()
}

/// The text of all elements `tag` in `text`, in order.
fn texts(text: &str, tag: &str) -> Vec<String> {
    parse(text)
        .descendants()
        .filter(|n| n.has_tag_name(tag))
        .map(|n| {
            n.descendants()
                .filter(roxmltree::Node::is_text)
                .filter_map(|t| t.text())
                .collect()
        })
        .collect()
}

#[test]
fn the_archive_starts_with_its_type_and_has_every_file_it_needs() {
    let series = load_series(&reihe_pfad()).expect("Testreihe");
    let epub = export_epub(&series, BOOK, &at_time(Some("A. Autor"))).expect("e-book");
    assert_eq!(epub.file_name, "01-steuerpruefung.epub");

    // The first entry is `mimetype`, as it is and without an extra field, so that the
    // type of the file stands at a fixed place.
    let bytes = &epub.bytes;
    assert_eq!(&bytes[..4], b"PK\x03\x04");
    assert_eq!(&bytes[8..10], [0, 0], "stored");
    assert_eq!(&bytes[26..28], [8, 0], "length of the name");
    assert_eq!(&bytes[28..30], [0, 0], "no extra field");
    assert_eq!(&bytes[30..38], b"mimetype");
    assert_eq!(&bytes[38..58], b"application/epub+zip");

    let entries = entries(bytes);
    let names: Vec<&str> = entries.iter().map(|(name, _, _)| name.as_str()).collect();
    assert_eq!(
        names,
        [
            "mimetype",
            "META-INF/container.xml",
            "OEBPS/content.opf",
            "OEBPS/nav.xhtml",
            "OEBPS/toc.ncx",
            "OEBPS/style.css",
            "OEBPS/title.xhtml",
            "OEBPS/chapter-001.xhtml",
            "OEBPS/chapter-002.xhtml",
            "OEBPS/chapter-003.xhtml",
        ]
    );
    for (name, method, text) in &entries {
        if name == "mimetype" {
            assert_eq!(*method, CompressionMethod::Stored);
            assert_eq!(text, "application/epub+zip");
        } else {
            assert_eq!(*method, CompressionMethod::Deflated, "{name}");
        }
        if name.ends_with(".xml")
            || name.ends_with(".opf")
            || name.ends_with(".ncx")
            || name.ends_with(".xhtml")
        {
            parse(text);
        }
    }
    let container = &entries[1].2;
    assert_eq!(
        attributes(container, "rootfile", "full-path"),
        ["OEBPS/content.opf"]
    );
    assert_eq!(
        attributes(container, "rootfile", "media-type"),
        ["application/oebps-package+xml"]
    );
}

#[test]
fn the_package_names_the_book_its_files_and_their_order() {
    let series = load_series(&reihe_pfad()).expect("Testreihe");
    let epub = export_epub(&series, BOOK, &at_time(Some("A. Autor"))).expect("e-book");
    let entries = entries(&epub.bytes);
    let opf = &entries[2].2;
    let doc = parse(opf);
    let package = doc.root_element();
    assert_eq!(package.attribute("version"), Some("3.0"));
    assert_eq!(package.attribute("unique-identifier"), Some("pub-id"));

    assert_eq!(attributes(opf, "identifier", "id"), ["pub-id"]);
    let identifier = texts(opf, "identifier").remove(0);
    assert!(identifier.starts_with("urn:uuid:"), "{identifier}");
    assert_eq!(
        texts(opf, "title"),
        ["Eine Steuerprüfung in der Drachenhöhle"]
    );
    assert_eq!(texts(opf, "language"), ["de"]);
    assert_eq!(texts(opf, "creator"), ["A. Autor"]);
    let meta: Vec<(String, String)> = doc
        .descendants()
        .filter(|n| n.has_tag_name("meta"))
        .map(|n| {
            (
                n.attribute("property").unwrap_or("").to_owned(),
                n.text().unwrap_or("").to_owned(),
            )
        })
        .collect();
    assert_eq!(
        meta,
        [
            ("dcterms:modified", "2026-12-12T00:00:00Z"),
            ("belongs-to-collection", "Das Heilige Formularische Reich"),
            ("collection-type", "series"),
            ("group-position", "1"),
        ]
        .map(|(p, t)| (p.to_owned(), t.to_owned()))
    );

    // The list of files names every file of the content folder but the package itself,
    // each once, and nothing else.
    let mut listed = attributes(opf, "item", "href");
    listed.sort();
    let mut packed: Vec<String> = entries
        .iter()
        .filter_map(|(name, _, _)| name.strip_prefix("OEBPS/"))
        .filter(|name| *name != "content.opf")
        .map(str::to_owned)
        .collect();
    packed.sort();
    assert_eq!(listed, packed);
    assert_eq!(attributes(opf, "item", "properties"), ["nav"]);
    let ids = attributes(opf, "item", "id");
    let mut unique = ids.clone();
    unique.sort();
    unique.dedup();
    assert_eq!(unique.len(), ids.len());

    // The order of reading: the title page, then the chapters by their file names.
    assert_eq!(
        attributes(opf, "itemref", "idref"),
        ["title", "chapter-001", "chapter-002", "chapter-003"]
    );
    assert_eq!(attributes(opf, "spine", "toc"), ["ncx"]);
    // Both tables of contents know the identifier and every chapter, in that order.
    let nav = &entries[3].2;
    let ncx = &entries[4].2;
    let chapters = [
        "chapter-001.xhtml",
        "chapter-002.xhtml",
        "chapter-003.xhtml",
    ];
    let labels = ["Prolog", "Platzhalter A", "Platzhalter B"];
    assert_eq!(attributes(nav, "a", "href"), chapters);
    assert_eq!(texts(nav, "a"), labels);
    assert_eq!(attributes(ncx, "content", "src"), chapters);
    assert_eq!(texts(ncx, "navLabel"), labels);
    assert_eq!(attributes(ncx, "navPoint", "playOrder"), ["1", "2", "3"]);
    assert_eq!(attributes(ncx, "meta", "content")[0], identifier);
    let toc = parse(nav);
    let nav_element = toc
        .descendants()
        .find(|n| n.has_tag_name((XHTML, "nav")))
        .expect("nav");
    assert_eq!(nav_element.attribute((OPS, "type")), Some("toc"));

    // The title page and the chapters say what the manuscript says.
    let title = &entries[6].2;
    assert_eq!(
        texts(title, "h1"),
        ["Eine Steuerprüfung in der Drachenhöhle"]
    );
    assert_eq!(
        texts(title, "p"),
        ["Das Heilige Formularische Reich, Band 1", "A. Autor"]
    );
    assert_eq!(texts(&entries[7].2, "h1"), ["Prolog"]);
    assert_eq!(texts(&entries[8].2, "h1"), ["Platzhalter A"]);
    assert_eq!(texts(&entries[9].2, "h1"), ["Platzhalter B"]);
    for (_, _, text) in &entries[6..] {
        let doc = parse(text);
        let html = doc.root_element();
        assert!(html.has_tag_name((XHTML, "html")));
        assert_eq!(html.attribute("lang"), Some("de"));
        assert_eq!(attributes(text, "link", "href"), ["style.css"]);
    }
    let all: String = entries[7..].iter().map(|(_, _, t)| t.as_str()).collect();
    assert!(all.contains("nämlich auf Bernadettes Eintrag."), "{all}");
    assert!(!all.contains("[["), "{all}");
}

#[test]
fn front_matter_workshop_and_comments_stay_out() {
    let series = load_series(&reihe_pfad()).expect("Testreihe");
    let epub = export_epub(&series, BOOK, &at_time(None)).expect("e-book");
    let all: String = entries(&epub.bytes)
        .into_iter()
        .map(|(_, _, text)| text)
        .collect();
    for left_out in [
        "Werkstatt",
        "Amt der Ämter",
        "nicht in den Druck",
        "titel:",
        "stand:",
        "pov:",
        "rohfassung",
        "creator",
    ] {
        assert!(!all.contains(left_out), "{left_out} in:\n{all}");
    }
    assert!(all.contains("Platzhalter für eine Fußnote der Testreihe."));

    let dir = series_with(&[(
        "01.md",
        "---\ntitel: Geheim\npov: Niemand\n---\n\n# Offen\n\n\
         <!-- perspektive: Szenenfigur; ort: Szenenort; datum: 1488-04-02 -->\nEins <!-- Randnotiz --> zwei.\n\n\
         <!--\nBlocknotiz\n-->\n\nDrei.\n\n## Anmerkungen zum Kapitel\n\nLektorat.\n",
    )]);
    let files = files(dir.path(), &at_time(None));
    let all: String = files.values().map(String::as_str).collect();
    for left_out in [
        "Randnotiz",
        "Blocknotiz",
        "Szenenfigur",
        "Szenenort",
        "1488",
        "Anmerkungen",
        "Lektorat",
        "Geheim",
        "Niemand",
    ] {
        assert!(!all.contains(left_out), "{left_out} in:\n{all}");
    }
    assert_eq!(
        texts(&files["OEBPS/chapter-001.xhtml"], "p"),
        ["Eins  zwei.", "Drei."]
    );
}

#[test]
fn every_footnote_mark_leads_to_its_note_in_the_same_chapter_and_back() {
    let dir = series_with(&[
        (
            "01.md",
            "# Eins\n\nA[^a] B[^b] wieder[^a].\n\n[^a]: Erste *Note*.\n\n[^b]: Zweite.\n\n    Mit Absatz.\n",
        ),
        ("02.md", "# Zwei\n\nOhne Fußnote.\n"),
        ("03.md", "# Drei\n\nC[^a].\n\n[^a]: Eigene Note.\n"),
    ]);
    let files = files(dir.path(), &at_time(None));
    let notes_of = |file: &str| -> Vec<(String, String, String)> {
        let text = &files[file];
        let doc = parse(text);
        let marks: Vec<_> = doc
            .descendants()
            .filter(|n| n.attribute((OPS, "type")) == Some("noteref"))
            .collect();
        let notes: Vec<_> = doc
            .descendants()
            .filter(|n| n.attribute((OPS, "type")) == Some("footnote"))
            .collect();
        assert_eq!(marks.len(), notes.len(), "{text}");
        // Every id of the file is there once.
        let mut ids: Vec<&str> = doc
            .descendants()
            .filter_map(|n| n.attribute("id"))
            .collect();
        let count = ids.len();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), count, "{text}");
        marks
            .iter()
            .zip(&notes)
            .map(|(mark, note)| {
                assert!(note.has_tag_name((XHTML, "aside")));
                let mark_id = mark.attribute("id").expect("id of the mark");
                let note_id = note.attribute("id").expect("id of the note");
                // The mark leads to the note, the first link of the note back.
                assert_eq!(mark.attribute("href"), Some(format!("#{note_id}").as_str()));
                let back = note
                    .descendants()
                    .find(|n| n.has_tag_name((XHTML, "a")))
                    .expect("link back");
                assert_eq!(back.attribute("href"), Some(format!("#{mark_id}").as_str()));
                assert_eq!(mark.text(), back.text());
                let section = note.parent_element().expect("section");
                assert_eq!(section.attribute((OPS, "type")), Some("footnotes"));
                let said: String = note
                    .descendants()
                    .filter(roxmltree::Node::is_text)
                    .filter_map(|t| t.text())
                    .collect();
                (
                    mark.text().unwrap_or("").to_owned(),
                    note_id.to_owned(),
                    said.split_whitespace().collect::<Vec<_>>().join(" "),
                )
            })
            .collect()
    };
    let note = |n: &str, id: &str, said: &str| (n.to_owned(), id.to_owned(), said.to_owned());
    assert_eq!(
        notes_of("OEBPS/chapter-001.xhtml"),
        [
            note("1", "fn-1", "1 Erste Note."),
            note("2", "fn-2", "2 Zweite. Mit Absatz."),
        ]
    );
    assert_eq!(notes_of("OEBPS/chapter-002.xhtml"), []);
    assert!(!files["OEBPS/chapter-002.xhtml"].contains("footnotes"));
    // Each chapter counts its footnotes from 1.
    assert_eq!(
        notes_of("OEBPS/chapter-003.xhtml"),
        [note("1", "fn-1", "1 Eigene Note.")]
    );
    // The notes follow the text of their chapter.
    let first = &files["OEBPS/chapter-001.xhtml"];
    assert!(first.find("wieder.").expect("text") < first.find("<section").expect("notes"));
}

#[test]
fn nothing_from_the_series_is_markup_or_a_name_in_the_archive() {
    let hostile = "</title><script>alert(1)</script>&amp; \"x\" ]]>";
    // What Markdown makes of it outside of code: HTML is left out, `&amp;` is `&`.
    let shown = "alert(1)& \"x\" ]]>";
    let dir = tempfile::tempdir().expect("tempdir");
    write(
        dir.path(),
        "reihe.yml",
        "titel: 'R <b>&</b> \"r\"'\nsprache: 'de\" onload=\"x'\n",
    );
    write(
        dir.path(),
        "baende/b/band.yml",
        format!("titel: '{hostile}'\nband: '1<2'\n"),
    );
    write(
        dir.path(),
        "baende/b/manuskript/a&b <c>\"d\".md",
        format!(
            "---\ntitel: '{hostile}'\n---\n\nText {hostile} \u{1}\u{8}\u{1b} <!-- x --> \
             und `{hostile}`.\n\n<script>alert(2)</script>\n\n```\n{hostile}\n```\n\n\
             | {hostile} |\n|---|\n| <td> |\n"
        ),
    );
    write(
        dir.path(),
        "baende/b/manuskript/zwei.md",
        format!("# {hostile}\n\nEnde[^1].\n\n[^1]: Note {hostile}\n"),
    );
    let series = load_series(dir.path()).expect("series");
    let options = EpubOptions {
        author: Some(format!(" {hostile}\nZweite Zeile\u{0} ")),
        ..at_time(None)
    };
    let epub = export_epub(&series, "b", &options).expect("e-book");
    let entries = entries(&epub.bytes);
    let names: Vec<&str> = entries.iter().map(|(name, _, _)| name.as_str()).collect();
    assert_eq!(
        &names[6..],
        [
            "OEBPS/title.xhtml",
            "OEBPS/chapter-001.xhtml",
            "OEBPS/chapter-002.xhtml"
        ]
    );
    for (name, _, text) in &entries[1..] {
        if name.ends_with(".css") {
            continue;
        }
        // Well-formed, no element a chapter brought along, no control character.
        let doc = parse(text);
        for node in doc.descendants().filter(roxmltree::Node::is_element) {
            let tag = node.tag_name().name();
            assert!(tag != "script" && tag != "b", "{tag} in {name}:\n{text}");
            assert!(node.attribute("onload").is_none(), "{name}:\n{text}");
        }
        assert!(
            !text.chars().any(|c| c.is_control() && c != '\n'),
            "{name}:\n{text}"
        );
        assert!(!text.contains("a&b"), "{name}:\n{text}");
    }
    // The language is not one a reader can take, so it is the default.
    let opf = &entries[2].2;
    assert_eq!(texts(opf, "language"), ["de"]);
    assert_eq!(
        parse(opf)
            .root_element()
            .attribute(("http://www.w3.org/XML/1998/namespace", "lang")),
        Some("de")
    );
    // The texts arrive as they were written.
    assert_eq!(texts(opf, "title"), [hostile]);
    assert_eq!(texts(opf, "creator"), [format!("{hostile} Zweite Zeile")]);
    // `1<2` is no position in a series.
    assert!(!opf.contains("group-position"), "{opf}");
    let nav = &entries[3].2;
    assert_eq!(texts(nav, "a"), [hostile, shown]);
    assert_eq!(texts(&entries[4].2, "navLabel"), [hostile, shown]);
    let first = &entries[7].2;
    assert_eq!(texts(first, "h1"), [hostile]);
    assert_eq!(texts(first, "title"), [hostile]);
    assert_eq!(texts(first, "code"), [hostile, hostile]);
    assert_eq!(texts(first, "th"), [shown]);
    assert_eq!(texts(first, "td"), [""]);
    assert_eq!(
        texts(first, "p")[0],
        format!("Text {shown}   und {hostile}.")
    );
    let second = &entries[8].2;
    assert_eq!(texts(second, "aside"), [format!("\n1 Note {shown}\n")]);
}

#[test]
fn chapters_are_named_by_heading_title_or_number_and_empty_ones_are_left_out() {
    let dir = series_with(&[
        ("01.md", "---\ntitel: Aus dem Kopf\n---\n\nText.\n"),
        ("02.md", "<!-- nur eine Notiz -->\n"),
        ("03.md", "Ohne alles.\n\n## Nur eine Zwischenüberschrift\n"),
        ("04.md", "---\ntitel: Nur ein Titel\n---\n"),
        (
            "05.md",
            "---\ntitel: Übergangen\n---\n\n# Die *eigene* Überschrift[^1]\n\nText.\n\n[^1]: Note.\n",
        ),
        // A heading of a footnote only names nothing: the title does, or the number.
        (
            "06.md",
            "---\ntitel: Statt der Marke\n---\n\n# [^1]\n\nText.\n\n[^1]: Note.\n",
        ),
        ("07.md", "# [^1]\n\nText.\n\n[^1]: Note.\n"),
        // Only the first block of a chapter is its heading.
        ("08.md", "Motto.\n\n# Später\n"),
        ("09.md", "---\ntitel: \"\\uFFFE\"\n---\n\nText.\n"),
        // A title that shows no text is none, as in the manuscript: the chapter is empty.
        ("10.md", "---\ntitel: \" \\t \\u202E\"\n---\n"),
    ]);
    let files = files(dir.path(), &at_time(None));
    let labels = [
        "Aus dem Kopf",
        "Kapitel 2",
        "Nur ein Titel",
        "Die eigene Überschrift",
        "Statt der Marke",
        "Kapitel 6",
        "Kapitel 7",
        "Kapitel 8",
    ];
    let chapters = [
        "chapter-001.xhtml",
        "chapter-002.xhtml",
        "chapter-003.xhtml",
        "chapter-004.xhtml",
        "chapter-005.xhtml",
        "chapter-006.xhtml",
        "chapter-007.xhtml",
        "chapter-008.xhtml",
    ];
    assert_eq!(texts(&files["OEBPS/nav.xhtml"], "a"), labels);
    assert_eq!(attributes(&files["OEBPS/nav.xhtml"], "a", "href"), chapters);
    assert_eq!(texts(&files["OEBPS/toc.ncx"], "navLabel"), labels);
    assert!(!files.contains_key("OEBPS/chapter-009.xhtml"));
    // The title is not set above a heading, even one that shows only its mark.
    assert_eq!(texts(&files["OEBPS/chapter-005.xhtml"], "h1"), ["1"]);
    assert_eq!(
        texts(&files["OEBPS/chapter-005.xhtml"], "title"),
        ["Statt der Marke"]
    );
    assert_eq!(texts(&files["OEBPS/chapter-007.xhtml"], "h1"), ["Später"]);
    assert_eq!(texts(&files["OEBPS/chapter-008.xhtml"], "h1"), [""; 0]);
    // The title of the front matter is the heading only if the text has none.
    assert_eq!(
        texts(&files["OEBPS/chapter-001.xhtml"], "h1"),
        ["Aus dem Kopf"]
    );
    assert_eq!(texts(&files["OEBPS/chapter-002.xhtml"], "h1"), [""; 0]);
    assert_eq!(
        texts(&files["OEBPS/chapter-002.xhtml"], "title"),
        ["Kapitel 2"]
    );
    assert_eq!(
        texts(&files["OEBPS/chapter-003.xhtml"], "h1"),
        ["Nur ein Titel"]
    );
    assert_eq!(
        texts(&files["OEBPS/chapter-004.xhtml"], "h1"),
        ["Die eigene Überschrift1"]
    );
    assert!(!files["OEBPS/chapter-004.xhtml"].contains("Übergangen"));
    assert_eq!(
        texts(&files["OEBPS/content.opf"], "meta"),
        ["2026-12-12T00:00:00Z", "Die Reihe", "series", "2"]
    );
}

#[test]
fn the_same_book_at_the_same_time_gives_the_same_file() {
    let dir = series_with(&[("01.md", "# Eins\n\nText.\n")]);
    let series = load_series(dir.path()).expect("series");
    let first = export_epub(&series, "b", &at_time(Some("A"))).expect("e-book");
    let second = export_epub(&series, "b", &at_time(Some("A"))).expect("e-book");
    assert_eq!(first, second);
    // No entry carries the time of the export: ZIP keeps a time to two seconds only, so
    // that two exports in a row would be equal even with one.
    let mut archive = ZipArchive::new(Cursor::new(&first.bytes)).expect("archive");
    for index in 0..archive.len() {
        let file = archive.by_index(index).expect("entry");
        assert_eq!(file.last_modified(), Some(DateTime::default()), "{index}");
    }
    // The time and date of the first entry in its own header: 1980-01-01, 00:00:00.
    assert_eq!(first.bytes[10..14], [0, 0, 0x21, 0]);
    // Another time is another file with the same identifier.
    let later = EpubOptions {
        author: Some("A".to_owned()),
        modified: Some(UNIX_EPOCH + Duration::from_secs(1_797_033_601)),
    };
    let third = export_epub(&series, "b", &later).expect("e-book");
    assert_ne!(first.bytes, third.bytes);
    let identifier = |bytes: &[u8]| texts(&entries(bytes)[2].2, "identifier");
    assert_eq!(identifier(&first.bytes), identifier(&third.bytes));
    // Without a time it is the time of the export.
    let now = export_epub(&series, "b", &EpubOptions::default()).expect("e-book");
    let modified = texts(&entries(&now.bytes)[2].2, "meta").remove(0);
    let year: u64 = modified[..4].parse().expect("year");
    let this_year = 1970
        + SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("time")
            .as_secs()
            / 31_556_952;
    assert!(year.abs_diff(this_year) <= 1, "{modified}");
    assert_eq!(modified.len(), 20);
}

#[test]
fn a_book_without_series_and_book_file_is_named_by_its_folder() {
    let dir = tempfile::tempdir().expect("tempdir");
    write(
        dir.path(),
        "reihe.yml",
        "titel: Die Reihe\nsprache: en-GB\n",
    );
    write(dir.path(), "baende/ohne/manuskript/01.md", "Text.\n");
    let series = load_series(dir.path()).expect("series");
    let epub = export_epub(&series, "ohne", &at_time(Some("  "))).expect("e-book");
    assert_eq!(epub.file_name, "ohne.epub");
    let entries = entries(&epub.bytes);
    let opf = &entries[2].2;
    assert_eq!(texts(opf, "title"), ["ohne"]);
    assert_eq!(texts(opf, "language"), ["en-GB"]);
    assert_eq!(texts(opf, "creator"), [""; 0]);
    assert!(!opf.contains("group-position"));
    assert_eq!(texts(&entries[6].2, "p"), ["Die Reihe"]);
    let html = parse(&entries[7].2);
    assert_eq!(html.root_element().attribute("lang"), Some("en-GB"));
}

#[test]
fn what_cannot_be_exported_is_a_message_and_no_file() {
    let dir = series_with(&[("01.md", "<!-- nur eine Notiz -->\n")]);
    write(dir.path(), "baende/leer/band.yml", "titel: Leer\n");
    let series = load_series(dir.path()).expect("series");
    let o = at_time(None);
    assert_eq!(
        export_epub(&series, "fehlt", &o)
            .expect_err("no e-book")
            .to_string(),
        "Die Reihe hat keinen Band im Ordner `fehlt`."
    );
    assert_eq!(
        export_epub(&series, "../b", &o).expect_err("no e-book"),
        ExportError::UnknownBook {
            book: "../b".to_owned()
        }
    );
    assert_eq!(
        export_epub(&series, "leer", &o)
            .expect_err("no e-book")
            .to_string(),
        "Der Band `leer` hat keine Kapitel, es gibt nichts zu exportieren."
    );
    assert_eq!(
        export_epub(&series, "b", &o)
            .expect_err("no e-book")
            .to_string(),
        "Die Kapitel im Band `b` haben keinen Manuskripttext, es gibt nichts zu exportieren."
    );
    assert_eq!(
        ExportError::OutputTooLarge {
            book: "b\nx".to_owned()
        }
        .to_string(),
        "Die Datei zum Band `b x` würde zu groß. Es wurde nichts exportiert."
    );
    assert_eq!(
        ExportError::Write {
            book: "b\nx".to_owned()
        }
        .to_string(),
        "Die Datei zum Band `b x` ließ sich nicht schreiben. Es wurde nichts exportiert."
    );
}

#[cfg(unix)]
#[test]
fn a_chapter_that_cannot_be_read_gives_no_e_book() {
    let dir = series_with(&[("01.md", "Eins.\n"), ("02.md", "Zwei.\n")]);
    let series = load_series(dir.path()).expect("series");
    // A link since the series was loaded: Writer does not follow it.
    let secret = dir.path().join("geheim.txt");
    fs::write(&secret, "Geheim.\n").expect("file");
    let chapter = dir.path().join("baende/b/manuskript/02.md");
    fs::remove_file(&chapter).expect("remove");
    std::os::unix::fs::symlink(&secret, &chapter).expect("link");
    let e = export_epub(&series, "b", &at_time(None)).expect_err("no e-book");
    assert_eq!(
        e.to_string(),
        "baende/b/manuskript/02.md: Verknüpfung, Writer folgt ihr nicht. Es wurde nichts \
         exportiert."
    );
    // A chapter that is gone since then.
    fs::remove_file(&chapter).expect("remove");
    let e = export_epub(&series, "b", &at_time(None)).expect_err("no e-book");
    assert!(matches!(e, ExportError::Read { .. }), "{e:?}");
}
