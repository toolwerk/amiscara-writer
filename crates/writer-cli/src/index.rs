//! `amiscara-writer index`: builds the index of mentions of a series anew.

use std::io::Write;
use std::path::PathBuf;

use writer_index::{IndexError, MentionIndex, cache_dir};
use writer_model::{Severity, load_series};

use crate::open::message_line;
use crate::{FAILED, OK, line};

/// Baut den Index der Erwähnungen neu auf
///
/// Liest alle Kapitel und merkt sich, wo Einträge des Almanachs vorkommen. Zeigt je Band
/// die Erwähnungen und die Vorschläge, bei denen unklar ist, ob oder welcher Eintrag
/// gemeint ist. Der Index liegt außerhalb des Reihenordners, an der Reihe ändert sich
/// nichts.
#[derive(Debug, clap::Args)]
#[command(
    override_usage = "amiscara-writer index [OPTIONEN] <REIHE>",
    help_template = crate::TEMPLATE,
    next_help_heading = "Optionen"
)]
pub(crate) struct Args {
    /// Ordner der Reihe (mit `reihe.yml`)
    #[arg(value_name = "REIHE", help_heading = "Argumente")]
    series: PathBuf,
    /// Ordner für den Index, sonst der Cache-Ordner des Benutzers
    #[arg(long, value_name = "ORDNER")]
    ablage: Option<PathBuf>,
}

pub(crate) fn run(args: &Args, out: &mut dyn Write, err: &mut dyn Write) -> u8 {
    let folder = match load_series(&args.series) {
        Ok(folder) => folder,
        Err(e) => {
            line(err, format_args!("{}: {e}", args.series.display()));
            return FAILED;
        }
    };
    // What cannot be read is missing in the index.
    for message in &folder.messages {
        if message.severity == Severity::Error {
            line(err, message_line(message));
        }
    }
    let Some(place) = args.ablage.clone().or_else(cache_dir) else {
        line(
            err,
            "Kein Cache-Ordner gefunden. Mit --ablage einen Ordner nennen.",
        );
        return FAILED;
    };
    let built = MentionIndex::open(&place, &folder.root).and_then(|mut index| {
        index.rebuild(&folder)?;
        let books = index.books()?;
        Ok::<_, IndexError>((index, books))
    });
    let (index, books) = match built {
        Ok(built) => built,
        Err(e) => {
            line(err, e);
            return FAILED;
        }
    };
    for book in &books {
        line(
            out,
            format_args!(
                "{}  {} Kapitel  {} Erwähnungen  {} Vorschläge",
                book.book, book.chapters, book.certain, book.suggested
            ),
        );
    }
    line(
        out,
        format_args!(
            "{} Erwähnungen, {} Vorschläge",
            books.iter().map(|b| b.certain).sum::<usize>(),
            books.iter().map(|b| b.suggested).sum::<usize>()
        ),
    );
    line(out, format_args!("Index: {}", index.path().display()));
    OK
}
