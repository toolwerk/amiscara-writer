//! `amiscara-writer oeffnen`: loads a series and says what is in it and what is wrong.

use std::io::Write;
use std::path::PathBuf;

use writer_model::folder::{BookFolder, Message};
use writer_model::{Severity, load_series};

use crate::{FAILED, OK, line};

/// Öffnet eine Reihe und meldet ihren Zustand
///
/// Zeigt den Titel, je Band Kapitel und Wörter und alle Meldungen beim Laden. Ändert
/// nichts. Hat die Reihe einen Fehler, ist der Exit-Code 1, Hinweise allein ergeben 0.
#[derive(Debug, clap::Args)]
#[command(
    override_usage = "amiscara-writer oeffnen <REIHE>",
    help_template = crate::TEMPLATE,
    next_help_heading = "Optionen"
)]
pub(crate) struct Args {
    /// Ordner der Reihe (mit `reihe.yml`)
    #[arg(value_name = "REIHE", help_heading = "Argumente")]
    series: PathBuf,
}

pub(crate) fn run(args: &Args, out: &mut dyn Write, err: &mut dyn Write) -> u8 {
    let folder = match load_series(&args.series) {
        Ok(folder) => folder,
        Err(e) => {
            line(err, format_args!("{}: {e}", args.series.display()));
            return FAILED;
        }
    };
    if let Some(series) = &folder.series {
        line(out, &series.title);
    }
    for book in &folder.books {
        line(out, book_line(book));
    }
    for message in &folder.messages {
        line(out, message_line(message));
    }
    let errors = folder
        .messages
        .iter()
        .filter(|m| m.severity == Severity::Error)
        .count();
    line(
        out,
        format_args!(
            "{errors} Fehler, {} Hinweise",
            folder.messages.len() - errors
        ),
    );
    if errors == 0 { OK } else { FAILED }
}

fn book_line(book: &BookFolder) -> String {
    format!(
        "{}  {}  {} Kapitel  {} Wörter",
        book.folder,
        book.book.as_ref().map_or("(ohne Titel)", |b| &b.title),
        book.chapters.len(),
        book.words()
    )
}

/// `path:line:column: Fehler: text (field)`, the form in which editors and scripts find a
/// place; what the message does not know is left out.
pub(crate) fn message_line(message: &Message) -> String {
    let parts: Vec<_> = message
        .path
        .components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect();
    let mut text = parts.join("/");
    if let Some(row) = message.line {
        text += &format!(":{row}");
        if let Some(column) = message.column {
            text += &format!(":{column}");
        }
    }
    text += match message.severity {
        Severity::Error => ": Fehler: ",
        Severity::Hint => ": Hinweis: ",
    };
    text += &message.message;
    if let Some(field) = &message.field {
        // Some texts name the field themselves.
        if !message.message.starts_with(&format!("Feld `{field}`")) {
            text += &format!(" (Feld `{field}`)");
        }
    }
    text
}
