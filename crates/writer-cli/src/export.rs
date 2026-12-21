//! `amiscara-writer export`: writes a book as a manuscript or an e-book.

use std::io::Write;
use std::path::{Path, PathBuf};

use clap::{Subcommand, ValueEnum};
use writer_core::{OpenDir, OpenRefusal, WriteRefusal};
use writer_export::{
    EpubOptions, Layout, ManuscriptOptions, export_book, export_chapter, export_epub,
};
use writer_model::folder::Message;
use writer_model::{Severity, load_series};

use crate::open::message_line;
use crate::{FAILED, OK, USAGE, line};

/// Schreibt einen Band als Manuskript oder E-Book
#[derive(Debug, clap::Args)]
#[command(
    override_usage = "amiscara-writer export <FORMAT>",
    after_help = "Hilfe zu einem Format: amiscara-writer export <FORMAT> --help",
    help_template = crate::TEMPLATE,
    subcommand_help_heading = "Formate",
    next_help_heading = "Optionen",
    disable_help_subcommand = true
)]
pub(crate) struct Args {
    #[command(subcommand)]
    format: Format,
}

#[derive(Debug, Subcommand)]
enum Format {
    Manuskript(Manuscript),
    Ebook(Ebook),
}

/// Schreibt das Manuskript eines Bandes oder Kapitels als RTF
///
/// Eine vorhandene Datei am Ziel wird ersetzt, aber erst, wenn der Export gelungen ist.
#[derive(Debug, clap::Args)]
#[command(
    override_usage = "amiscara-writer export manuskript <REIHE> <BAND> <ZIEL.rtf> [OPTIONEN]",
    help_template = crate::TEMPLATE,
    next_help_heading = "Optionen"
)]
struct Manuscript {
    #[command(flatten)]
    book: Book,
    /// Zieldatei mit der Endung `.rtf`
    #[arg(value_name = "ZIEL.rtf", help_heading = "Argumente", display_order = 3)]
    target: PathBuf,
    /// Nur dieses Kapitel: Name der Datei in `manuskript/`
    #[arg(long = "kapitel", value_name = "DATEI")]
    chapter: Option<String>,
    /// `normseite` oder `standard`, sonst `normseite`
    #[arg(
        long,
        value_name = "LAYOUT",
        default_value = "normseite",
        hide_default_value = true,
        hide_possible_values = true
    )]
    layout: LayoutName,
    /// Name des Autors für Titelblatt und Kopfzeile
    #[arg(long = "autor", value_name = "NAME")]
    author: Option<String>,
}

/// Schreibt einen Band als E-Book (EPUB 3)
///
/// Eine vorhandene Datei am Ziel wird ersetzt, aber erst, wenn der Export gelungen ist.
#[derive(Debug, clap::Args)]
#[command(
    override_usage = "amiscara-writer export ebook <REIHE> <BAND> <ZIEL.epub> [OPTIONEN]",
    help_template = crate::TEMPLATE,
    next_help_heading = "Optionen"
)]
struct Ebook {
    #[command(flatten)]
    book: Book,
    /// Zieldatei mit der Endung `.epub`
    #[arg(
        value_name = "ZIEL.epub",
        help_heading = "Argumente",
        display_order = 3
    )]
    target: PathBuf,
    /// Name des Autors für Titelseite und Angaben zum Buch
    #[arg(long = "autor", value_name = "NAME")]
    author: Option<String>,
}

#[derive(Debug, clap::Args)]
struct Book {
    /// Ordner der Reihe (mit `reihe.yml`)
    #[arg(value_name = "REIHE", help_heading = "Argumente", display_order = 1)]
    series: PathBuf,
    /// Name des Bandordners unter `baende/`
    #[arg(value_name = "BAND", help_heading = "Argumente", display_order = 2)]
    folder: String,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum LayoutName {
    Normseite,
    Standard,
}

pub(crate) fn run(args: &Args, out: &mut dyn Write, err: &mut dyn Write) -> u8 {
    let (book, target, extension) = match &args.format {
        Format::Manuskript(m) => (&m.book, &m.target, "rtf"),
        Format::Ebook(e) => (&e.book, &e.target, "epub"),
    };
    // The target is replaced: with another extension it is likely a mix-up of the
    // arguments, at worst a chapter of the series.
    if !target
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(extension))
    {
        line(
            err,
            format_args!(
                "Fehler: Das Ziel `{}` endet nicht auf `.{extension}`.",
                target.display()
            ),
        );
        line(err, crate::HELP);
        return USAGE;
    }
    let series = match load_series(&book.series) {
        Ok(series) => series,
        Err(e) => {
            line(err, format_args!("{}: {e}", book.series.display()));
            return FAILED;
        }
    };
    let exported = match &args.format {
        Format::Manuskript(m) => {
            let options = ManuscriptOptions {
                layout: match m.layout {
                    LayoutName::Normseite => Layout::NormPage,
                    LayoutName::Standard => Layout::Standard,
                },
                author: m.author.clone(),
            };
            match &m.chapter {
                Some(chapter) => export_chapter(&series, &book.folder, chapter, &options),
                None => export_book(&series, &book.folder, &options),
            }
            .map(|manuscript| ("Manuskript", manuscript.rtf.into_bytes()))
        }
        Format::Ebook(e) => {
            let options = EpubOptions {
                author: e.author.clone(),
                ..EpubOptions::default()
            };
            export_epub(&series, &book.folder, &options).map(|epub| ("E-Book", epub.bytes))
        }
    };
    let (kind, bytes) = match exported {
        Ok(exported) => exported,
        Err(e) => {
            line(err, format_args!("{}: {e}", book.series.display()));
            return FAILED;
        }
    };
    let chapter = match &args.format {
        Format::Manuskript(m) => m.chapter.as_deref(),
        Format::Ebook(_) => None,
    };
    for message in &series.messages {
        if changes_export(message, &book.folder, chapter) {
            line(err, message_line(message));
        }
    }
    if let Err(reason) = save(target, &bytes) {
        line(err, format_args!("{}: {reason}", target.display()));
        return FAILED;
    }
    line(
        out,
        format_args!("{kind} geschrieben: {}", target.display()),
    );
    OK
}

/// Whether the message says that something is missing in the export of the book: an error
/// in `reihe.yml` or in the book, or a file passed over as a whole, for example a link in
/// place of a chapter. With `chapter` only this one counts among the chapters.
fn changes_export(message: &Message, book: &str, chapter: Option<&str>) -> bool {
    if message.severity != Severity::Error && message.line.is_some() {
        return false;
    }
    let parts: Vec<_> = message.path.iter().filter_map(|p| p.to_str()).collect();
    match parts.as_slice() {
        ["reihe.yml" | "baende"] => true,
        ["baende", folder, rest @ ..] if *folder == book => match (rest, chapter) {
            (["manuskript", file], Some(chapter)) => *file == chapter,
            _ => true,
        },
        _ => false,
    }
}

/// Writes the file in one step: if that fails, an older one stays whole. Only in a folder
/// where no file can be created an older one is written in place (see [`OpenDir::write`]).
fn save(target: &Path, bytes: &[u8]) -> Result<(), String> {
    let folder = match target.parent() {
        Some(folder) if !folder.as_os_str().is_empty() => folder,
        _ => Path::new("."),
    };
    let name = target
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or("Der Dateiname ist kein gültiger Text.")?;
    OpenDir::below(folder, Path::new(""))
        .map_err(|e| match e {
            OpenRefusal::Unreadable(e) => format!("Der Ordner ist nicht zu öffnen: {e}."),
            _ => "Der Ordner der Datei ist kein Ordner.".into(),
        })?
        .write(name, bytes)
        .map_err(|e| match e {
            WriteRefusal::Link => "Verknüpfung, Writer schreibt dort nicht.".into(),
            WriteRefusal::NotPlainFile => "Hier liegt keine gewöhnliche Datei.".into(),
            WriteRefusal::Failed(e) => format!("Nicht zu schreiben: {e}."),
        })
}
