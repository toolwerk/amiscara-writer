//! The manuscript export of the test series and of folders made for a case.

use std::fs;
use std::path::Path;

use writer_export::{
    ChapterText, Document, ExportError, Layout, ManuscriptOptions, export_book, export_chapter,
    render,
};
use writer_model::load_series;
use writer_model::testdaten::reihe_pfad;

const BOOK: &str = "01-steuerpruefung";

fn options(layout: Layout, author: Option<&str>) -> ManuscriptOptions {
    ManuscriptOptions {
        layout,
        author: author.map(str::to_owned),
    }
}

/// The position of `needle` in `text`; fails with the text if it is missing.
fn at(text: &str, needle: &str) -> usize {
    text.find(needle)
        .unwrap_or_else(|| panic!("`{needle}` fehlt in:\n{text}"))
}

fn write(root: &Path, path: &str, text: impl AsRef<[u8]>) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().expect("parent")).expect("folder");
    fs::write(path, text).expect("file");
}

#[test]
fn a_book_has_all_its_chapters_in_order_each_on_a_new_page() {
    let series = load_series(&reihe_pfad()).expect("Testreihe");
    let m = export_book(&series, BOOK, &options(Layout::NormPage, Some("A. Autor")))
        .expect("manuscript");
    assert_eq!(m.file_name, "01-steuerpruefung.rtf");
    assert!(m.rtf.is_ascii());
    let rtf = &m.rtf;
    // Title page: book, series with number, author.
    let title = at(
        rtf,
        "\\b Eine Steuerpr\\u252?fung in der Drachenh\\u246?hle\\par",
    );
    let series_line = at(rtf, "Das Heilige Formularische Reich, Band 1\\par");
    // Each chapter follows a page break that ends the paragraph before it.
    let prolog = at(
        rtf,
        "A. Autor\\page\\par\n\\pard\\plain\\f0\\fs24\\sl-360\\slmult0\\nowidctlpar\\ql\\sb1440\\sa360\\b Prolog\\par",
    );
    let a = at(
        rtf,
        "Bernadettes Eintrag.\\page\\par\n\\pard\\plain\\f0\\fs24\\sl-360\\slmult0\\nowidctlpar\\ql\\sb1440\\sa360\\b Platzhalter A\\par",
    );
    let b = at(
        rtf,
        "zum Reichsfinanzamt.\\page\\par\n\\pard\\plain\\f0\\fs24\\sl-360\\slmult0\\nowidctlpar\\ql\\sb1440\\sa360\\b Platzhalter B\\par",
    );
    assert!(title < series_line && series_line < prolog && prolog < a && a < b);
    assert_eq!(rtf.matches("\\page\\par").count(), 3);
    assert!(rtf.contains("\\titlepg"));
    assert!(
        rtf.contains(
            "\\qr A. Autor / Eine Steuerpr\\u252?fung in der Drachenh\\u246?hle / {\\field"
        )
    );
    // Text of the first and the last chapter, wiki-links as their text.
    at(
        rtf,
        "und einer mit eigenem Anzeigetext, n\\u228?mlich auf Bernadettes Eintrag.",
    );
    at(rtf, "verweist auf den Eintrag dazu.");
    assert!(!rtf.contains("[["), "{rtf}");
}

#[test]
fn front_matter_workshop_and_comments_stay_out_footnotes_get_in() {
    let series = load_series(&reihe_pfad()).expect("Testreihe");
    for layout in [Layout::NormPage, Layout::Standard] {
        let rtf = export_book(&series, BOOK, &options(layout, None))
            .expect("manuscript")
            .rtf;
        for left_out in [
            "Werkstatt",
            "Amt der \\u196?mter",
            "nicht in den Druck",
            "titel:",
            "stand:",
            "pov:",
            "rohfassung",
        ] {
            assert!(!rtf.contains(left_out), "{left_out} in:\n{rtf}");
        }
        at(&rtf, "eine Fu\\u223?note.{\\super\\chftn}{\\footnote ");
        at(
            &rtf,
            "{\\super\\chftn} Platzhalter f\\u252?r eine Fu\\u223?note der Testreihe.}",
        );
    }

    let dir = tempfile::tempdir().expect("tempdir");
    write(dir.path(), "reihe.yml", "titel: R\n");
    write(dir.path(), "baende/b/band.yml", "titel: B\n");
    write(
        dir.path(),
        "baende/b/manuskript/01.md",
        "---\ntitel: Geheim\n---\n\nEins <!-- Randnotiz --> zwei.\n\n<!--\nBlocknotiz\n-->\n\n\
         ---\n\n<!-- perspektive: Szenenfigur; ort: Szenenort; datum: 1488-04-02 -->\n\
         Drei.\n\n## Anmerkungen zum Kapitel\n\nLektorat.\n",
    );
    let series = load_series(dir.path()).expect("series");
    let rtf = export_chapter(&series, "b", "01.md", &options(Layout::NormPage, None))
        .expect("manuscript")
        .rtf;
    at(&rtf, "Eins");
    at(&rtf, "zwei.");
    at(&rtf, "Drei.");
    for left_out in [
        "Randnotiz",
        "Blocknotiz",
        "Szenenfigur",
        "Szenenort",
        "1488",
        "Anmerkungen",
        "Lektorat",
        "titel:",
    ] {
        assert!(!rtf.contains(left_out), "{left_out} in:\n{rtf}");
    }
}

#[test]
fn a_chapter_export_has_only_that_chapter() {
    let series = load_series(&reihe_pfad()).expect("Testreihe");
    let m = export_chapter(
        &series,
        BOOK,
        "01-kapitel.md",
        &options(Layout::Standard, None),
    )
    .expect("manuscript");
    assert_eq!(m.file_name, "01-steuerpruefung-01-kapitel.rtf");
    let rtf = &m.rtf;
    at(rtf, "\\b Platzhalter A\\par");
    at(rtf, "Nach dem Szenenwechsel");
    at(rtf, "\\qc #\\par");
    assert!(!rtf.contains("Prolog"));
    assert!(!rtf.contains("Platzhalter B"));
    // No title page, no page break, the header names the chapter.
    assert!(!rtf.contains("\\titlepg"));
    assert!(!rtf.contains("\\page"));
    at(rtf, "\\qr Platzhalter A / {\\field");
}

#[test]
fn the_layouts_differ_in_line_spacing_and_margins() {
    let series = load_series(&reihe_pfad()).expect("Testreihe");
    let norm = export_book(&series, BOOK, &options(Layout::NormPage, None))
        .expect("manuscript")
        .rtf;
    let standard = export_book(&series, BOOK, &options(Layout::Standard, None))
        .expect("manuscript")
        .rtf;
    at(
        &norm,
        "\\paperw11906\\paperh16838\\margl1701\\margr1545\\margt2835\\margb3103",
    );
    at(
        &standard,
        "\\paperw11906\\paperh16838\\margl1440\\margr1440\\margt1440\\margb1440",
    );
    assert!(norm.contains("\\fs24\\sl-360\\slmult0") && !norm.contains("\\sl-480"));
    assert!(standard.contains("\\fs24\\sl-480\\slmult0") && !standard.contains("\\sl-360"));
    for rtf in [&norm, &standard] {
        at(rtf, "\\fmodern\\fprq1");
        at(rtf, "\\hyphauto0");
    }
}

#[test]
fn special_characters_arrive_and_cannot_break_the_file() {
    let document = Document {
        title: "T {x} \\par".to_owned(),
        subtitle: None,
        title_page: false,
        chapters: vec![ChapterText {
            title: Some("Kapitel \\page {1}".to_owned()),
            markdown: "„Größe“ – so \\\\par {\\b nicht}; 😀 …\n".to_owned(),
        }],
    };
    let rtf = render(&document, &options(Layout::NormPage, Some(" {A} \\b ")));
    assert!(rtf.is_ascii());
    at(&rtf, "\\b Kapitel \\\\page \\{1\\}\\par");
    at(
        &rtf,
        "\\u8222?Gr\\u246?\\u223?e\\u8220? \\u8211? so \\\\par \\{\\\\b nicht\\}; \\u-10179?\\u-8704? \\u8230?\\par",
    );
    at(&rtf, "\\qr \\{A\\} \\\\b / T \\{x\\} \\\\par / {\\field");
}

#[test]
fn the_title_of_the_front_matter_is_the_heading_if_the_text_has_none() {
    let chapter = |markdown: &str| Document {
        title: "T".to_owned(),
        subtitle: None,
        title_page: false,
        chapters: vec![ChapterText {
            title: Some("Aus dem Kopf".to_owned()),
            markdown: markdown.to_owned(),
        }],
    };
    let o = options(Layout::NormPage, None);
    let rtf = render(&chapter("---\ntitel: Aus dem Kopf\n---\nNur Text.\n"), &o);
    assert!(at(&rtf, "\\b Aus dem Kopf\\par") < at(&rtf, "Nur Text."));
    let rtf = render(&chapter("# Im Text\n\nNur Text.\n"), &o);
    assert!(!rtf.contains("\\b Aus dem Kopf"));
    at(&rtf, "\\b Im Text\\par");
    // A title that shows no text is none: no empty heading above the text.
    let mut blank = chapter("Nur Text.\n");
    blank.chapters[0].title = Some(" \t\u{202e} ".to_owned());
    let rtf = render(&blank, &o);
    assert!(!rtf.contains("\\b "), "{rtf}");
    // An author of blanks only counts as none.
    let rtf = render(&chapter("Text.\n"), &options(Layout::NormPage, Some("  ")));
    at(&rtf, "\\qr T / {\\field");
}

#[test]
fn unknown_book_unknown_chapter_and_a_book_without_chapters_are_messages() {
    let dir = tempfile::tempdir().expect("tempdir");
    write(dir.path(), "reihe.yml", "titel: R\n");
    write(dir.path(), "baende/leer/band.yml", "titel: Leer\n");
    write(dir.path(), "baende/b/band.yml", "titel: B\n");
    write(dir.path(), "baende/b/manuskript/01.md", "Text.\n");
    let series = load_series(dir.path()).expect("series");
    let o = options(Layout::NormPage, None);

    let e = export_book(&series, "fehlt", &o).expect_err("unknown book");
    assert_eq!(
        e,
        ExportError::UnknownBook {
            book: "fehlt".to_owned()
        }
    );
    assert_eq!(
        e.to_string(),
        "Die Reihe hat keinen Band im Ordner `fehlt`."
    );

    let e = export_chapter(&series, "b", "../../reihe.yml", &o).expect_err("unknown chapter");
    assert_eq!(
        e.to_string(),
        "Der Band `b` hat kein Kapitel `../../reihe.yml`."
    );
    let e = export_chapter(&series, "fehlt", "01.md", &o).expect_err("unknown book");
    assert!(matches!(e, ExportError::UnknownBook { .. }));

    let e = export_book(&series, "leer", &o).expect_err("no chapters");
    assert_eq!(
        e.to_string(),
        "Der Band `leer` hat keine Kapitel, es gibt nichts zu exportieren."
    );
}

#[test]
fn a_chapter_that_cannot_be_read_gives_no_manuscript() {
    let dir = tempfile::tempdir().expect("tempdir");
    write(dir.path(), "reihe.yml", "titel: R\n");
    write(dir.path(), "baende/b/band.yml", "titel: B\n");
    write(dir.path(), "baende/b/manuskript/01.md", "Eins.\n");
    write(dir.path(), "baende/b/manuskript/02.md", "Zwei.\n");
    let series = load_series(dir.path()).expect("series");
    let o = options(Layout::NormPage, None);
    assert!(export_book(&series, "b", &o).is_ok());

    // No UTF-8 since the series was loaded.
    write(dir.path(), "baende/b/manuskript/02.md", [0xff, 0xfe, 0x00]);
    let e = export_book(&series, "b", &o).expect_err("no UTF-8");
    assert_eq!(
        e.to_string(),
        "baende/b/manuskript/02.md: Die Datei ist kein gültiges UTF-8, Writer liest sie nicht. \
         Es wurde nichts exportiert."
    );

    // Larger than Writer reads since the series was loaded.
    let large = vec![b'a'; usize::try_from(writer_model::MAX_MARKDOWN_BYTES).expect("size") + 1];
    write(dir.path(), "baende/b/manuskript/02.md", &large);
    let e = export_book(&series, "b", &o).expect_err("too large");
    assert_eq!(
        e.to_string(),
        "baende/b/manuskript/02.md: Die Datei ist zu groß, Writer liest sie nicht. \
         Es wurde nichts exportiert."
    );
    write(dir.path(), "baende/b/manuskript/02.md", &large[1..]);
    assert!(export_book(&series, "b", &o).is_ok());

    // Gone since the series was loaded.
    fs::remove_file(dir.path().join("baende/b/manuskript/02.md")).expect("remove");
    let e = export_chapter(&series, "b", "02.md", &o).expect_err("missing");
    assert!(matches!(e, ExportError::Read { .. }), "{e:?}");

    // A link since the series was loaded: Writer does not follow it.
    #[cfg(unix)]
    {
        let secret = dir.path().join("geheim.txt");
        fs::write(&secret, "Geheim.\n").expect("file");
        std::os::unix::fs::symlink(&secret, dir.path().join("baende/b/manuskript/02.md"))
            .expect("link");
        let e = export_book(&series, "b", &o).expect_err("link");
        assert_eq!(
            e.to_string(),
            "baende/b/manuskript/02.md: Verknüpfung, Writer folgt ihr nicht. \
             Es wurde nichts exportiert."
        );
        // A link at a folder above the chapter: Writer does not follow it either.
        let other = tempfile::tempdir().expect("tempdir");
        write(other.path(), "manuskript/01.md", "Fremd.\n");
        fs::rename(
            dir.path().join("baende/b/manuskript"),
            dir.path().join("baende/b/alt"),
        )
        .expect("rename");
        std::os::unix::fs::symlink(
            other.path().join("manuskript"),
            dir.path().join("baende/b/manuskript"),
        )
        .expect("link");
        let e = export_chapter(&series, "b", "01.md", &o).expect_err("link above");
        assert_eq!(
            e.to_string(),
            "baende/b/manuskript/01.md: Verknüpfung, Writer folgt ihr nicht. \
             Es wurde nichts exportiert."
        );
        fs::remove_file(dir.path().join("baende/b/manuskript")).expect("remove link");
        fs::rename(
            dir.path().join("baende/b/alt"),
            dir.path().join("baende/b/manuskript"),
        )
        .expect("rename back");
        // A folder in place of the file: no regular file.
        fs::remove_file(dir.path().join("baende/b/manuskript/02.md")).expect("remove");
        fs::create_dir(dir.path().join("baende/b/manuskript/02.md")).expect("folder");
        let e = export_book(&series, "b", &o).expect_err("folder");
        assert_eq!(
            e.to_string(),
            "baende/b/manuskript/02.md: Keine gewöhnliche Datei, Writer liest sie nicht. \
             Es wurde nichts exportiert."
        );
    }
}

#[test]
fn chapters_without_manuscript_text() {
    let dir = tempfile::tempdir().expect("tempdir");
    write(dir.path(), "reihe.yml", "titel: R\n");
    write(dir.path(), "baende/b/band.yml", "titel: B\n");
    write(dir.path(), "baende/b/manuskript/01.md", "Eins.\n");
    write(
        dir.path(),
        "baende/b/manuskript/02.md",
        "<!-- nur eine Notiz -->\n",
    );
    write(
        dir.path(),
        "baende/b/manuskript/03.md",
        "---\ntitel: Geplant\n---\n",
    );
    write(dir.path(), "baende/b/manuskript/04.md", "Vier.\n");
    write(dir.path(), "baende/b/manuskript/05.md", ">\n");
    write(
        dir.path(),
        "baende/b/manuskript/06.md",
        "> ![Bild](bild.png)\n",
    );
    write(dir.path(), "baende/b/manuskript/07.md", "Sieben.\n");
    // A title that shows no text is none, as in the e-book.
    write(
        dir.path(),
        "baende/b/manuskript/08.md",
        "---\ntitel: \" \\t \\u202E\"\n---\n",
    );
    write(dir.path(), "baende/leer/manuskript/01.md", "");
    write(
        dir.path(),
        "baende/leer/manuskript/03.md",
        "> ![Bild](bild.png)\n",
    );
    write(
        dir.path(),
        "baende/leer/manuskript/02.md",
        "---\ntitel: Geplant\n---\n",
    );
    let series = load_series(dir.path()).expect("series");
    let o = options(Layout::NormPage, None);

    // In a book a chapter without text and title is left out, one with a title is a
    // page with its heading.
    let rtf = export_book(&series, "b", &o).expect("manuscript").rtf;
    assert_eq!(rtf.matches("\\page\\par").count(), 4, "{rtf}");
    // Chapters of blocks that show nothing are left out like empty ones: no empty page.
    assert!(!rtf.contains("\\page\\page"), "{rtf}");
    at(&rtf, "Vier.\\page\\par");
    at(&rtf, "Sieben.\\par");
    let e = export_chapter(&series, "b", "06.md", &o).expect_err("no text");
    assert!(matches!(e, ExportError::NoText { .. }), "{e:?}");
    assert!(at(&rtf, "Eins.\\page\\par") < at(&rtf, "\\b Geplant\\page\\par"));

    let e = export_chapter(&series, "b", "02.md", &o).expect_err("no text");
    assert_eq!(
        e.to_string(),
        "Das Kapitel `02.md` im Band `b` hat keinen Manuskripttext, es gibt nichts zu exportieren."
    );
    assert!(export_chapter(&series, "b", "03.md", &o).is_err());
    let e = export_book(&series, "leer", &o).expect_err("no text");
    assert_eq!(
        e.to_string(),
        "Die Kapitel im Band `leer` haben keinen Manuskripttext, es gibt nichts zu exportieren."
    );
}

#[test]
fn titles_fall_back_to_what_is_there() {
    let dir = tempfile::tempdir().expect("tempdir");
    write(dir.path(), "reihe.yml", "titel: Die Reihe\n");
    // No band.yml: the folder name is the title, the series alone the line below.
    write(dir.path(), "baende/ohne/manuskript/01-anfang.md", "Text.\n");
    write(
        dir.path(),
        "baende/mit/band.yml",
        "titel: Der Band\nband: 3\n",
    );
    write(dir.path(), "baende/mit/manuskript/01.md", "Text.\n");
    let series = load_series(dir.path()).expect("series");
    let o = options(Layout::NormPage, None);

    let rtf = export_book(&series, "ohne", &o).expect("manuscript").rtf;
    assert!(at(&rtf, "\\b ohne\\par") < at(&rtf, " Die Reihe\\page\\par"));
    at(&rtf, "\\qr ohne / {\\field");

    let rtf = export_book(&series, "mit", &o).expect("manuscript").rtf;
    assert!(at(&rtf, "\\b Der Band\\par") < at(&rtf, " Die Reihe, Band 3\\page\\par"));

    // A chapter without a title: the header names its file without the extension.
    let m = export_chapter(&series, "ohne", "01-anfang.md", &o).expect("manuscript");
    assert_eq!(m.file_name, "ohne-01-anfang.rtf");
    at(&m.rtf, "\\qr 01-anfang / {\\field");
}

/// A chapter file above the limit on marks is plain text as a whole, also where its
/// manuscript text alone would be below (#272): neither comments nor the workshop get in,
/// and footnote references stay as written, their definitions in the workshop being gone.
#[test]
fn a_chapter_with_too_many_marks_is_exported_as_plain_text() {
    let dir = tempfile::tempdir().expect("tempdir");
    write(dir.path(), "reihe.yml", "titel: R\n");
    write(dir.path(), "baende/b/band.yml", "titel: B\n");
    let notes = "- Notiz\n".repeat(writer_markdown::MAX_MARKS / 2);
    write(
        dir.path(),
        "baende/b/manuskript/01.md",
        format!(
            "---\ntitel: T\n---\n# Kopf\n\nEins[^1] <!-- Randnotiz --> zwei.\n\nWerkstatt\n---\n\n[^1]: Geheim.\n\n{notes}"
        ),
    );
    let series = load_series(dir.path()).expect("series");
    let rtf = export_chapter(&series, "b", "01.md", &options(Layout::NormPage, None))
        .expect("manuscript")
        .rtf;
    at(&rtf, "# Kopf Eins[^1]  zwei.");
    for left_out in ["Randnotiz", "Werkstatt", "Geheim", "Notiz", "titel:"] {
        assert!(!rtf.contains(left_out), "{left_out}: {rtf}");
    }
}
