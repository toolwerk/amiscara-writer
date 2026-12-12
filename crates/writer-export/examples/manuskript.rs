//! Exports the manuscript of a book or of one chapter of a series folder to a file, to
//! look at the result until the command `amiscara-writer` can do it.
//!
//! ```text
//! cargo run -p writer-export --example manuskript -- <reihe> <band> \
//!     [--kapitel <datei>] [--layout normseite|standard] [--autor <name>] <ziel.rtf>
//! ```

use std::path::Path;
use std::process::ExitCode;
use std::{env, fs};

use writer_export::{Layout, ManuscriptOptions, export_book, export_chapter};
use writer_model::load_series;

const USAGE: &str = "Aufruf: manuskript <reihe> <band> [--kapitel <datei>] \
                     [--layout normseite|standard] [--autor <name>] <ziel.rtf>";

fn main() -> ExitCode {
    match run(env::args().skip(1).collect()) {
        Ok(target) => {
            println!("Manuskript geschrieben: {target}");
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: Vec<String>) -> Result<String, String> {
    let mut plain = Vec::new();
    let mut chapter = None;
    let mut options = ManuscriptOptions::default();
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or_else(|| USAGE.to_owned());
        match arg.as_str() {
            "--kapitel" => chapter = Some(value()?),
            "--autor" => options.author = Some(value()?),
            "--layout" => {
                options.layout = match value()?.as_str() {
                    "normseite" => Layout::NormPage,
                    "standard" => Layout::Standard,
                    _ => return Err(USAGE.to_owned()),
                }
            }
            _ if arg.starts_with("--") => return Err(USAGE.to_owned()),
            _ => plain.push(arg),
        }
    }
    let [root, book, target] = plain.as_slice() else {
        return Err(USAGE.to_owned());
    };
    let series = load_series(Path::new(root)).map_err(|e| e.to_string())?;
    let manuscript = match &chapter {
        Some(chapter) => export_chapter(&series, book, chapter, &options),
        None => export_book(&series, book, &options),
    }
    .map_err(|e| e.to_string())?;
    fs::write(target, manuscript.rtf).map_err(|e| format!("{target}: {e}"))?;
    Ok(target.clone())
}
