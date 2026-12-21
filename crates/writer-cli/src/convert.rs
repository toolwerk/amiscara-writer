//! `amiscara-writer umwandeln`: turns a book repository into a series folder.

use std::io::Write;
use std::path::PathBuf;

use writer_model::convert::{ConvertError, ConvertStep, Source, apply, plan};
use writer_model::{Severity, load_series};

use crate::{FAILED, OK, line};

/// What the command leaves to the author. An ignore rule with an old name no longer holds:
/// files kept out on purpose would go into the next commit.
const OLD_NAMES: &str = "Hinweis: Regeln in der `.gitignore`, Skripte und Doku mit den alten Namen ändert der Befehl nicht. Vor dem nächsten `git add` anpassen, sonst nimmt Git bisher ausgeschlossene Dateien auf.";

/// Wandelt ein vorhandenes Buch-Repo in einen Reihenordner um
///
/// Ohne --ausfuehren zeigt der Befehl nur, was er ändern würde. Geändert werden Ordner-
/// und Dateinamen und Kopfdaten, die Writer nicht lesen kann, nie der Text der Kapitel.
#[derive(Debug, clap::Args)]
#[command(
    override_usage = "amiscara-writer umwandeln <ORDNER> [OPTIONEN]",
    help_template = crate::TEMPLATE,
    next_help_heading = "Optionen"
)]
pub(crate) struct Args {
    /// Ordner des Buch-Repos
    #[arg(value_name = "ORDNER", help_heading = "Argumente")]
    folder: PathBuf,
    /// Titel der Reihe für die neue `reihe.yml`
    #[arg(long = "titel", value_name = "TITEL")]
    title: Option<String>,
    /// Ordner mit den Bänden, sonst `buecher`
    #[arg(
        long = "baende-ordner",
        value_name = "NAME",
        default_value = "buecher",
        hide_default_value = true
    )]
    books: String,
    /// Datei mit den Angaben eines Bandes, sonst `buch.yml`
    #[arg(
        long = "band-datei",
        value_name = "NAME",
        default_value = "buch.yml",
        hide_default_value = true
    )]
    book_file: String,
    /// Führt die Änderungen aus
    #[arg(long = "ausfuehren")]
    apply: bool,
}

pub(crate) fn run(args: &Args, out: &mut dyn Write, err: &mut dyn Write) -> u8 {
    let source = Source {
        // The shell completes a folder with `/`, and many write `./` in front.
        books: args
            .books
            .trim_start_matches("./")
            .trim_end_matches('/')
            .to_owned(),
        book_file: args.book_file.clone(),
    };
    let title = args.title.as_deref();
    let failed = |err: &mut dyn Write, e: &ConvertError| {
        line(err, format_args!("{}: {e}", args.folder.display()));
        FAILED
    };
    let planned = match plan(&args.folder, &source, title) {
        Ok(planned) => planned,
        Err(e) => return failed(err, &e),
    };
    if !args.apply || !planned.problems.is_empty() {
        steps(out, &planned.steps);
        for note in &planned.notes {
            line(err, format_args!("Hinweis: {note}"));
        }
        for problem in &planned.problems {
            line(err, format_args!("Problem: {problem}"));
        }
        if !planned.problems.is_empty() {
            line(
                err,
                "Nichts geändert. Erst wenn diese Probleme behoben sind, lässt sich der Ordner umwandeln.",
            );
            return FAILED;
        }
    }
    if planned.steps.is_empty() {
        line(out, "Nichts umzuwandeln.");
        return OK;
    }
    let renames = planned.steps.iter().any(|step| {
        matches!(
            step,
            ConvertStep::RenameBooks { .. } | ConvertStep::RenameBookFile { .. }
        )
    });
    if !args.apply {
        if renames {
            line(err, OLD_NAMES);
        }
        line(
            out,
            "Vorschau, nichts geändert. Mit --ausfuehren umwandeln.",
        );
        return OK;
    }
    match apply(&args.folder, &source, title, &planned) {
        Ok(done) => steps(out, &done),
        Err(e) => {
            if let ConvertError::Stopped { done, .. } = &e {
                steps(out, done);
            }
            return failed(err, &e);
        }
    }
    if renames {
        line(err, OLD_NAMES);
    }
    let series = match load_series(&args.folder) {
        Ok(series) => series,
        Err(e) => {
            line(err, format_args!("{}: {e}", args.folder.display()));
            return FAILED;
        }
    };
    let errors: Vec<_> = series
        .messages
        .iter()
        .filter(|m| m.severity == Severity::Error)
        .collect();
    for message in &errors {
        line(err, format_args!("Fehler: {message}"));
    }
    line(
        out,
        format_args!(
            "Umgewandelt. Die Reihe lädt mit {} Bänden, {} Fehlern und {} Hinweisen.",
            series.books.len(),
            errors.len(),
            series.messages.len() - errors.len()
        ),
    );
    if errors.is_empty() { OK } else { FAILED }
}

fn steps(out: &mut dyn Write, steps: &[ConvertStep]) {
    for step in steps {
        line(out, step);
    }
}
