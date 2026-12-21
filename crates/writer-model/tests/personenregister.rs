//! The register of the figures: every figure with its life dates and the chapters that
//! surely name it, per book.

use std::fs;
use std::path::Path;

use tempfile::TempDir;
use writer_model::testdaten::reihe_pfad;
use writer_model::{ChapterMention, EntryKind, FigureRegister, RegisterFigure, load_series};

fn write(root: &Path, path: &str, content: &str) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().expect("parent")).expect("folder");
    fs::write(path, content).expect("file");
}

fn small_series() -> TempDir {
    let dir = TempDir::new().expect("temp folder");
    let root = dir.path();
    write(root, "reihe.yml", "titel: R\n");
    write(root, "baende/01-eins/band.yml", "band: 1\ntitel: Eins\n");
    write(
        root,
        "baende/01-eins/manuskript/01.md",
        "---\ntitel: Anfang\nkapitel: 1\n---\nText.\n",
    );
    write(
        root,
        "baende/01-eins/manuskript/02.md",
        "---\nkapitel: 2\n---\nText.\n",
    );
    write(root, "baende/02-zwei/band.yml", "band: 2\ntitel: Zwei\n");
    write(
        root,
        "baende/02-zwei/manuskript/01.md",
        "---\ntitel: Wiedersehen\nkapitel: 1\n---\nText.\n",
    );
    write(
        root,
        "almanach/figuren/ada.md",
        "---\nname: Ada\ngeburt: 1921\ntod: 2003\n---\n",
    );
    write(
        root,
        "almanach/figuren/oede.md",
        "---\nname: Öde\ngeburt: 1991-05-07\n---\n",
    );
    write(
        root,
        "almanach/figuren/bo.md",
        "---\nname: Bo\ntod: 2024-07\n---\n",
    );
    write(root, "almanach/figuren/zora.md", "---\nname: Zora\n---\n");
    write(
        root,
        "almanach/straenge/flucht.md",
        "---\nname: Flucht\n---\n",
    );
    dir
}

fn mention(book: &str, chapter: &str, line: usize, kind: EntryKind, id: &str) -> ChapterMention {
    ChapterMention {
        book: book.to_owned(),
        chapter: chapter.to_owned(),
        line,
        kind,
        id: id.to_owned(),
    }
}

fn figure<'a>(register: &'a FigureRegister, id: &str) -> &'a RegisterFigure {
    register
        .figures
        .iter()
        .find(|f| f.id == id)
        .unwrap_or_else(|| panic!("keine Figur {id}"))
}

/// Label, title and the chapters with their numbers of a book.
type BookLine = (String, String, Vec<(String, usize)>);

/// The [`BookLine`] of every book of `figure`.
fn lines(figure: &RegisterFigure) -> Vec<BookLine> {
    figure
        .books
        .iter()
        .map(|b| {
            (
                b.label.clone(),
                b.title.clone(),
                b.chapters
                    .iter()
                    .map(|c| (c.name.clone(), c.mentions))
                    .collect(),
            )
        })
        .collect()
}

#[test]
fn every_figure_stands_by_name_with_its_life_dates() {
    let dir = small_series();
    let series = load_series(dir.path()).expect("series");
    let register = series.figure_register(&[]);
    let names: Vec<_> = register.figures.iter().map(|f| f.name.as_str()).collect();
    // Strands are no figures; "Öde" sorts with the O.
    assert_eq!(names, ["Ada", "Bo", "Öde", "Zora"]);
    assert_eq!(figure(&register, "ada").life, "* 1921, † 2003");
    assert_eq!(figure(&register, "oede").life, "* 1991-05-07");
    assert_eq!(figure(&register, "bo").life, "† 2024-07");
    assert_eq!(figure(&register, "zora").life, "");
    assert!(
        register
            .figures
            .iter()
            .all(|f| f.books.is_empty() && f.mentions == 0)
    );
}

#[test]
fn chapters_follow_the_outline_and_count_the_places() {
    let dir = small_series();
    let series = load_series(dir.path()).expect("series");
    let figure_at = |book, chapter, line, id| mention(book, chapter, line, EntryKind::Figure, id);
    let mentions = [
        figure_at("02-zwei", "01.md", 4, "ada"),
        figure_at("01-eins", "02.md", 5, "ada"),
        figure_at("01-eins", "01.md", 5, "ada"),
        figure_at("01-eins", "02.md", 9, "ada"),
        figure_at("01-eins", "02.md", 5, "bo"),
        // A chapter the outline does not have, an id no figure has, and a strand.
        figure_at("01-eins", "99.md", 5, "ada"),
        figure_at("01-eins", "01.md", 5, "niemand"),
        // Ids are unique only within a kind: a strand `zora` is not the figure.
        mention("01-eins", "01.md", 5, EntryKind::Thread, "zora"),
    ];
    let register = series.figure_register(&mentions);

    let ada = figure(&register, "ada");
    assert_eq!(ada.mentions, 4);
    assert_eq!(
        lines(ada),
        [
            (
                "Band 1".to_owned(),
                "Eins".to_owned(),
                vec![("Anfang".to_owned(), 1), ("Kapitel 2".to_owned(), 2)]
            ),
            (
                "Band 2".to_owned(),
                "Zwei".to_owned(),
                vec![("Wiedersehen".to_owned(), 1)]
            ),
        ]
    );
    assert_eq!(ada.books[0].folder, "01-eins");
    assert_eq!(ada.books[0].chapters[1].file, "02.md");

    // A book without a place of the figure is left out.
    let bo = figure(&register, "bo");
    assert_eq!(bo.mentions, 1);
    assert_eq!(
        lines(bo),
        [(
            "Band 1".to_owned(),
            "Eins".to_owned(),
            vec![("Kapitel 2".to_owned(), 1)]
        )]
    );
    assert!(figure(&register, "zora").books.is_empty());
}

#[test]
fn the_test_series_has_every_figure_in_the_register() {
    let series = load_series(&reihe_pfad()).expect("series");
    let register = series.figure_register(&[]);
    let figures = series
        .entries
        .iter()
        .filter(|e| e.kind == EntryKind::Figure)
        .count();
    assert!(figures > 0);
    assert_eq!(register.figures.len(), figures);
    assert_eq!(figure(&register, "bernadette").life, "* 1991-05-07");
}

#[test]
fn equal_names_follow_the_file_and_a_book_without_band_yml_its_folder() {
    let dir = TempDir::new().expect("temp folder");
    let root = dir.path();
    write(root, "reihe.yml", "titel: R\n");
    let long = "Lang".repeat(100);
    write(root, "baende/zweiter/band.yml", &format!("titel: {long}\n"));
    write(root, "baende/zweiter/manuskript/01.md", "Text.\n");
    write(
        root,
        "baende/ohne/manuskript/01.md",
        &format!("---\ntitel: {long}\n---\nText.\n"),
    );
    write(root, "almanach/figuren/zweite.md", "---\nname: Anna\n---\n");
    write(root, "almanach/figuren/erste.md", "---\nname: anna\n---\n");
    write(root, "almanach/figuren/emile.md", "---\nname: Émile\n---\n");
    write(root, "almanach/figuren/eva.md", "---\nname: Eva\n---\n");
    let series = load_series(root).expect("series");
    let register = series.figure_register(&[
        mention("ohne", "01.md", 5, EntryKind::Figure, "erste"),
        mention("zweiter", "01.md", 1, EntryKind::Figure, "erste"),
    ]);
    let ids: Vec<_> = register.figures.iter().map(|f| f.id.as_str()).collect();
    assert_eq!(ids, ["erste", "zweite", "emile", "eva"]);

    let book = &figure(&register, "erste").books[0];
    assert_eq!((book.label.as_str(), book.title.as_str()), ("ohne", ""));
    let name = &book.chapters[0].name;
    assert_eq!(name.chars().count(), 201);
    assert!(name.ends_with('…'));
    let title = &figure(&register, "erste").books[1].title;
    assert_eq!(title.chars().count(), 201);
    assert!(title.ends_with('…'));
}
