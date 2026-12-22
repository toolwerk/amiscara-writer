//! Measures what the author waits for in the Mac app on a large generated series and
//! compares it with the limits of `docs/leistung.md`. Runs only on request, best with
//! `scripts/leistung.sh`.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread;
use std::time::Instant;

use writer_ffi::{
    NameScanner, SnapshotScope, create_snapshot, load_almanac, load_figure_course_at_once_in,
    load_figure_course_in, load_figure_register_at_once_in, load_series, load_timeline_at_once_in,
    load_timeline_in, manuscript_word_count, review_series,
};
use writer_index::MentionIndex;

const BOOKS: usize = 8;
const CHAPTERS: usize = 30;
const SCENES: usize = 3;
const CHAPTER_CHARS: usize = 20_000;
/// The largest chapter: the first one of this book. `scripts/leistung.sh` names its file.
const LARGE_BOOK: usize = 5;
const LARGE_CHAPTER_CHARS: usize = 400_000;
/// Entries of each of the three kinds (figures, places, events).
const ENTRIES: usize = 500;
const MIN_ALMANAC_CHARS: usize = 1_000_000;

const RUNS: usize = 5;
/// Loading the series and each sheet, in seconds.
const SHEET_LIMIT: f64 = 0.5;
/// The review and the snapshot of the series, which the author starts on purpose.
const RUN_LIMIT: f64 = 3.0;
/// One keystroke, for what the app computes on its main thread.
const KEY_LIMIT: f64 = 0.016;
/// Building the index of the mentions of the whole series anew, with loading it.
const INDEX_LIMIT: f64 = 3.0;
/// The names in a chapter, found in a pause of typing away from the main thread.
const NAMES_LIMIT: f64 = 0.1;

/// Invented sentences around one wiki-link; `{}` is the name of the figure.
const SENTENCES: [&str; 6] = [
    "Am Kai wartete [[{}]] auf das zweite Boot und zählte die leeren Kisten.",
    "Der Regen ließ nach, als [[{}]] die Lampe über der Werkbank löschte.",
    "Niemand widersprach, und so legte [[{}]] den Schlüssel zurück in die Schale.",
    "Hinter dem Speicher roch es nach Teer, und [[{}]] suchte den kürzeren Weg.",
    "Mit klammen Fingern faltete [[{}]] den Brief und schob ihn unter das Brett.",
    "Oben schlug eine Tür, doch [[{}]] las die letzte Zeile ein drittes Mal.",
];

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().expect("folder")).expect("make folder");
    fs::write(path, text).expect("write file");
}

/// `chars` characters of text or a little more in `scenes` scenes, one wiki-link in
/// every sentence; `seed` varies the names without chance. With `year` each scene begins
/// with a date of its own in that year.
fn prose(chars: usize, scenes: usize, seed: usize, year: Option<usize>) -> String {
    let mut text = String::new();
    let mut length = 0;
    let mut sentence = 0;
    for scene in 0..scenes {
        if scene > 0 {
            text.push_str("\n\n---\n\n");
        }
        if let Some(year) = year {
            text.push_str(&format!(
                "<!-- datum: {year}-{:02}-15 -->\n",
                1 + scene % 12
            ));
        }
        while length < chars * (scene + 1) / scenes {
            let name = format!("Figur {}", (seed * 31 + sentence * 7) % ENTRIES);
            let written = SENTENCES[sentence % SENTENCES.len()].replace("{}", &name);
            length += written.chars().count() + 1;
            text.push_str(&written);
            sentence += 1;
            text.push_str(if sentence.is_multiple_of(5) {
                "\n\n"
            } else {
                " "
            });
        }
    }
    text.push('\n');
    text
}

fn figure(n: usize) -> String {
    let mut text = format!(
        "---\nname: Figur {n}\naliase: [Alias {n}, Beiname {n}]\nart: Mensch\nberuf: Lotse\ngeburt: {}\nwohnort: Ort {}\n---\n\n\
         Figur {n} kennt [[Figur {}]] seit der Zeit in [[Ort {}]]. {}\n\n## Verlauf\n\n",
        1440 + n % 30,
        n % ENTRIES,
        (n + 1) % ENTRIES,
        (n * 3) % ENTRIES,
        filler(n),
    );
    for line in 0..8 {
        text.push_str(&format!(
            "- ab {}-{:02} | {} | Stand {line} | Band {}, Kapitel {}\n",
            1489 + line,
            1 + n % 12,
            ["Wohnort", "Beruf"][line % 2],
            1 + line % BOOKS,
            1 + n % CHAPTERS,
        ));
    }
    text
}

fn place(n: usize) -> String {
    format!(
        "---\nname: Ort {n}\naliase: [Platz {n}]\nart: Hafen\n---\n\nIn Ort {n} lebt [[Figur {}]], nebenan liegt [[Ort {}]]. {}\n",
        (n * 5) % ENTRIES,
        (n + 1) % ENTRIES,
        filler(n),
    )
}

fn event(n: usize) -> String {
    format!(
        "---\nname: Ereignis {n}\ndatum: {}-{:02}-{:02}\nort: Ort {}\n\
         beteiligte: [Figur {}, Figur {}]\nquelle: [\"Band {}, Kapitel {}\"]\n---\n\n\
         [[Figur {}]] berichtet davon in [[Ort {}]]. {}\n",
        1489 + n % BOOKS,
        1 + n % 12,
        1 + n % 28,
        n % ENTRIES,
        n % ENTRIES,
        (n + 1) % ENTRIES,
        1 + n % BOOKS,
        1 + n % CHAPTERS,
        (n + 2) % ENTRIES,
        (n + 3) % ENTRIES,
        filler(n),
    )
}

/// Text without links that brings an entry to its size.
fn filler(n: usize) -> String {
    format!("Notiz {n}: Das steht so im Hafenbuch und gilt, bis jemand es besser weiß. ").repeat(8)
}

/// Writes the series for the measurement to `root`: always the same one. The text is
/// invented; no sentence comes from a book.
fn write_series(root: &Path) {
    write(&root.join("reihe.yml"), "titel: Messreihe\n");
    for book in 1..=BOOKS {
        let folder = root.join(format!("baende/{book:02}-band"));
        let year = 1488 + book;
        write(
            &folder.join("band.yml"),
            &format!(
                "band: {book}\ntitel: Band {book}\nerzaehlzeit:\n  beginn: {year}-01\n  ende: {year}-12\n"
            ),
        );
        for chapter in 1..=CHAPTERS {
            let large = (book, chapter) == (LARGE_BOOK, 1);
            let chars = if large {
                LARGE_CHAPTER_CHARS
            } else {
                CHAPTER_CHARS
            };
            write(
                &folder.join(format!("manuskript/{chapter:02}-kapitel.md")),
                &format!(
                    "---\ntitel: Kapitel {chapter}\nkapitel: {chapter}\npov: Figur {}\n\
                     erzaehlzeit:\n  beginn: {year}-{:02}-{:02}\n---\n\n{}",
                    book * chapter,
                    1 + (chapter - 1) * 12 / CHAPTERS,
                    1 + chapter % 28,
                    prose(chars, SCENES, book * 100 + chapter, large.then_some(year)),
                ),
            );
        }
    }
    let mut almanac_chars = 0;
    for n in 0..ENTRIES {
        for (kind, text) in [
            ("figuren/figur", figure(n)),
            ("orte/ort", place(n)),
            ("ereignisse/ereignis", event(n)),
        ] {
            almanac_chars += text.chars().count();
            write(&root.join(format!("almanach/{kind}-{n}.md")), &text);
        }
    }
    assert!(
        almanac_chars > MIN_ALMANAC_CHARS,
        "almanac: {almanac_chars}"
    );
}

/// The folder of `LEISTUNG_ORDNER`, which must be missing or empty: nothing is ever
/// deleted here. Without the variable a temporary one.
fn series_folder(temp: &Path) -> PathBuf {
    let Some(folder) = std::env::var_os("LEISTUNG_ORDNER").map(PathBuf::from) else {
        return temp.to_path_buf();
    };
    if fs::read_dir(&folder).is_ok_and(|mut entries| entries.next().is_some()) {
        panic!("LEISTUNG_ORDNER ist nicht leer: {}", folder.display());
    }
    folder
}

/// Runs `measured` [`RUNS`] times, prints the median as a row of the table and notes it
/// in `over` if it is over `limit`. The fastest run beside it tells a busy machine from
/// slow code. All in seconds.
fn measure(over: &mut Vec<String>, name: &str, limit: f64, mut measured: impl FnMut()) {
    let mut times: Vec<f64> = (0..RUNS)
        .map(|_| {
            let began = Instant::now();
            measured();
            began.elapsed().as_secs_f64()
        })
        .collect();
    report(over, name, limit, &mut times);
}

/// Prints the median of `times` as a row of the table, see [`measure`].
fn report(over: &mut Vec<String>, name: &str, limit: f64, times: &mut [f64]) {
    times.sort_by(f64::total_cmp);
    let median = times[RUNS / 2];
    let verdict = if median <= limit { "ok" } else { "über" };
    println!(
        "| {name} | {median:.4} | {:.4} | {limit} | {verdict} |",
        times[0]
    );
    if median > limit {
        over.push(format!("{name}: {median:.4} s, Grenze {limit} s"));
    }
}

/// The index of the mentions: built anew for the whole series, as `amiscara-writer index`
/// does with loading it, and brought up to date after the largest chapter was saved. Each
/// in a cache folder of its own; the chapter has its old text again afterwards.
fn measure_index(over: &mut Vec<String>, root: &Path, large_path: &Path, large: &str) {
    let cache = tempfile::tempdir().expect("cache folder");
    measure(over, "Erwähnungsindex neu aufbauen", INDEX_LIMIT, || {
        let folder = writer_model::load_series(root).expect("series");
        let mut index = MentionIndex::open(cache.path(), root).expect("index");
        index.rebuild(&folder).expect("rebuild");
    });

    let folder = writer_model::load_series(root).expect("series");
    let mut index = MentionIndex::open(cache.path(), root).expect("index");
    index.update(&folder).expect("update");
    let _restore = Restore {
        path: large_path,
        text: large,
    };
    // Only `update` counts; every run first saves the chapter with a change, as typing
    // and saving would.
    let mut times: Vec<f64> = (1..=RUNS)
        .map(|run| {
            let changed = large.replacen("Am Kai", &format!("Am Kai {run}"), 1);
            assert_ne!(changed, large);
            fs::write(large_path, changed).expect("save chapter");
            let began = Instant::now();
            index.update(&folder).expect("update");
            began.elapsed().as_secs_f64()
        })
        .collect();
    report(
        over,
        "Erwähnungsindex nach dem Sichern eines Kapitels",
        SHEET_LIMIT,
        &mut times,
    );
}

/// Writes the old text of a chapter back when dropped, also when a measurement fails.
struct Restore<'a> {
    path: &'a Path,
    text: &'a str,
}

impl Drop for Restore<'_> {
    fn drop(&mut self) {
        // Nothing more to do if this fails too; the series is written anew for every run.
        let _ = fs::write(self.path, self.text);
    }
}

/// Removes a file when dropped, also when a measurement fails.
struct RemoveOnDrop<'a>(&'a Path);

impl Drop for RemoveOnDrop<'_> {
    fn drop(&mut self) {
        // Nothing more to do if this fails too; the series is written anew for every run.
        let _ = fs::remove_file(self.0);
    }
}

/// Tells the thread beside the measurement to stop when dropped.
struct StopOnDrop<'a>(&'a AtomicBool);

impl Drop for StopOnDrop<'_> {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// Loading, the sheets and counting words once more, while another thread builds an index
/// of the series anew, again and again. The same limits hold.
fn measure_beside_index(over: &mut Vec<String>, root: &Path, path: &str, large: &str) {
    let stop = AtomicBool::new(false);
    let built = AtomicUsize::new(0);
    thread::scope(|scope| {
        // Also when a measurement fails, else the scope waited for the thread forever.
        let _stop = StopOnDrop(&stop);
        scope.spawn(|| {
            let cache = tempfile::tempdir().expect("cache folder");
            let folder = writer_model::load_series(root).expect("series");
            let mut index = MentionIndex::open(cache.path(), root).expect("index");
            while !stop.load(Ordering::Relaxed) {
                index.rebuild(&folder).expect("rebuild");
                built.fetch_add(1, Ordering::Relaxed);
            }
        });
        let beside = " (Index im Hintergrund)";
        // The timeline has its own index, up to date before the clock starts.
        let cache = tempfile::tempdir().expect("cache folder");
        load_timeline_in(path, Some(cache.path())).expect("timeline");
        let before = built.load(Ordering::Relaxed);
        measure(over, &format!("Reihe laden{beside}"), SHEET_LIMIT, || {
            load_series(path.to_owned()).expect("series");
        });
        measure(over, &format!("Almanach{beside}"), SHEET_LIMIT, || {
            load_almanac(path.to_owned()).expect("almanac");
        });
        measure(over, &format!("Zeitstrahl{beside}"), SHEET_LIMIT, || {
            load_timeline_at_once_in(path, Some(cache.path())).expect("timeline");
        });
        measure(
            over,
            &format!("Figurenverlauf{beside}"),
            SHEET_LIMIT,
            || {
                load_figure_course_in(path, Some("figur-0"), Some(cache.path())).expect("course");
            },
        );
        measure(
            over,
            &format!("Wörter im größten Kapitel{beside}"),
            KEY_LIMIT,
            || assert!(manuscript_word_count(large.to_owned()) > 0),
        );
        // Otherwise nothing was built beside the measurement.
        assert!(
            built.load(Ordering::Relaxed) > before,
            "kein Index neben der Messung fertig"
        );
    });
}

/// `LEISTUNG_ORDNER=<folder>` keeps the series in that folder, to open it in the app.
#[test]
#[ignore = "measurement, runs only on request"]
fn misst_grosse_reihe() {
    let temp = tempfile::tempdir().expect("temp folder");
    let root = series_folder(temp.path());
    write_series(&root);
    let path = root.to_str().expect("UTF-8 path").to_owned();

    // The measurement counts only if Writer reads the whole series.
    let outline = load_series(path.clone()).expect("series");
    assert_eq!(outline.books.len(), BOOKS);
    assert!(outline.books.iter().all(|b| b.chapters.len() == CHAPTERS));
    let core = writer_model::load_series(&root).expect("core");
    assert_eq!(core.entries.len(), 3 * ENTRIES);
    assert_eq!(core.messages, []);
    assert!(
        core.links
            .iter()
            .all(|l| matches!(l.resolved, writer_model::Resolution::Entry { .. }))
    );

    let large_path = root.join(format!(
        "baende/{LARGE_BOOK:02}-band/manuskript/01-kapitel.md"
    ));
    let large = fs::read_to_string(&large_path).expect("largest chapter");

    println!(
        "\n| Messpunkt | Median s | Schnellster s | Grenze s | Ergebnis |\n|---|---|---|---|---|"
    );
    let mut over = Vec::new();
    measure(&mut over, "Reihe laden (einmal)", SHEET_LIMIT, || {
        load_series(path.clone()).expect("series");
    });
    measure(&mut over, "Almanach", SHEET_LIMIT, || {
        load_almanac(path.clone()).expect("almanac");
    });
    // The index of the mentions in a folder of its own, not in the cache of the user.
    let cache = tempfile::tempdir().expect("cache folder");
    // As the sheet loads it: at once, with the index already filled.
    load_timeline_in(&path, Some(cache.path())).expect("timeline");
    measure(&mut over, "Zeitstrahl", SHEET_LIMIT, || {
        let timeline = load_timeline_at_once_in(&path, Some(cache.path())).expect("timeline");
        assert!(!timeline.mentions_pending);
    });
    // The first time, or after a new version of the recognition: the index is empty, the
    // sheet shows the timeline at once without mentions and then waits for the index.
    measure(
        &mut over,
        "Zeitstrahl beim ersten Öffnen",
        SHEET_LIMIT,
        || {
            let empty = tempfile::tempdir().expect("cache folder");
            let timeline = load_timeline_at_once_in(&path, Some(empty.path())).expect("timeline");
            assert!(timeline.mentions_pending);
        },
    );
    measure(
        &mut over,
        "Zeitstrahl beim ersten Öffnen mit Erwähnungen",
        INDEX_LIMIT,
        || {
            let empty = tempfile::tempdir().expect("cache folder");
            let timeline = load_timeline_in(&path, Some(empty.path())).expect("timeline");
            assert_eq!(timeline.mention_problem, "");
        },
    );
    measure(&mut over, "Figurenverlauf", SHEET_LIMIT, || {
        let courses =
            load_figure_course_in(&path, Some("figur-0"), Some(cache.path())).expect("course");
        assert_eq!(courses.mention_problem, "");
        assert_eq!(courses.course.expect("figure").lines.len(), 8);
    });
    // With an empty index the course waits for it, as the register does.
    measure(
        &mut over,
        "Figurenverlauf beim ersten Öffnen mit Erwähnungen",
        INDEX_LIMIT,
        || {
            let empty = tempfile::tempdir().expect("cache folder");
            let courses =
                load_figure_course_in(&path, Some("figur-0"), Some(empty.path())).expect("course");
            assert_eq!(courses.mention_problem, "");
        },
    );
    // After a change of the almanac the index is not current: the sheets come at once with
    // what it holds and wait for the build afterwards (#382). The new figure goes again
    // when dropped, also when a measurement fails.
    {
        let added = root.join("almanach/figuren/zz-neu.md");
        fs::write(&added, "---\nname: Zacharias Neu\n---\n").expect("new figure");
        let _gone = RemoveOnDrop(&added);
        measure(
            &mut over,
            "Zeitstrahl nach einer Änderung im Almanach",
            SHEET_LIMIT,
            || {
                let timeline =
                    load_timeline_at_once_in(&path, Some(cache.path())).expect("timeline");
                assert!(timeline.mentions_pending);
            },
        );
        measure(
            &mut over,
            "Figurenverlauf nach einer Änderung im Almanach",
            SHEET_LIMIT,
            || {
                let courses =
                    load_figure_course_at_once_in(&path, Some("figur-0"), Some(cache.path()))
                        .expect("course");
                assert!(courses.mentions_pending);
            },
        );
        measure(
            &mut over,
            "Personenregister nach einer Änderung im Almanach",
            SHEET_LIMIT,
            || {
                let register =
                    load_figure_register_at_once_in(&path, Some(cache.path())).expect("register");
                assert!(register.mentions_pending);
            },
        );
    }
    measure(&mut over, "Prüflauf", RUN_LIMIT, || {
        review_series(path.clone()).expect("review");
    });
    measure(&mut over, "Wörter im größten Kapitel", KEY_LIMIT, || {
        assert!(manuscript_word_count(large.clone()) > 0);
    });
    // Almanac and the ordinary words of all chapters, in the background after opening
    // the series and after every change of the almanac.
    measure(&mut over, "Namen-Erkenner öffnen", SHEET_LIMIT, || {
        NameScanner::open(path.clone()).expect("scanner");
    });
    // With the date of each scene and the cards at it, as the app asks.
    let chapter = format!("baende/{LARGE_BOOK:02}-band/manuskript/01-kapitel.md");
    let scan = |scanner: &NameScanner| {
        let names = scanner.scan(large.clone(), Some(chapter.clone()));
        assert!(!names.marks.is_empty());
        assert_eq!(names.dates.len(), SCENES);
        assert!(names.cards.iter().any(|card| !card.stands.is_empty()));
    };
    // The first scan after opening also reads the histories of the entries.
    let mut times: Vec<f64> = (0..RUNS)
        .map(|_| {
            let scanner = NameScanner::open(path.clone()).expect("scanner");
            let began = Instant::now();
            scan(&scanner);
            began.elapsed().as_secs_f64()
        })
        .collect();
    report(
        &mut over,
        "Namen im größten Kapitel erkennen, erster Lauf",
        NAMES_LIMIT,
        &mut times,
    );
    let scanner = NameScanner::open(path.clone()).expect("scanner");
    measure(
        &mut over,
        "Namen im größten Kapitel erkennen",
        NAMES_LIMIT,
        || scan(&scanner),
    );
    measure_index(&mut over, &root, &large_path, &large);
    measure_beside_index(&mut over, &root, &path, &large);
    // Last, as it adds to the series.
    measure(&mut over, "Schnappschuss der Reihe", RUN_LIMIT, || {
        create_snapshot(path.clone(), SnapshotScope::Series, None).expect("snapshot");
    });
    println!("\nMessreihe: {}", root.display());

    assert!(over.is_empty(), "Über der Grenze: {}", over.join("; "));
}
