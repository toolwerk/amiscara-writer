//! Exports a book of a series folder as an e-book to a file, to look at the result until
//! the command `amiscara-writer` can do it.
//!
//! ```text
//! cargo run -p writer-export --example ebook -- <reihe> <band> [--autor <name>] <ziel.epub>
//! ```

use std::path::Path;
use std::process::ExitCode;
use std::{env, fs};

use writer_export::{EpubOptions, export_epub};
use writer_model::load_series;

const USAGE: &str = "Aufruf: ebook <reihe> <band> [--autor <name>] <ziel.epub>";

fn main() -> ExitCode {
    match run(env::args().skip(1).collect()) {
        Ok(target) => {
            println!("E-Book geschrieben: {target}");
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
    let mut options = EpubOptions::default();
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--autor" => options.author = Some(args.next().ok_or_else(|| USAGE.to_owned())?),
            _ if arg.starts_with("--") => return Err(USAGE.to_owned()),
            _ => plain.push(arg),
        }
    }
    let [root, book, target] = plain.as_slice() else {
        return Err(USAGE.to_owned());
    };
    let series = load_series(Path::new(root)).map_err(|e| e.to_string())?;
    let epub = export_epub(&series, book, &options).map_err(|e| e.to_string())?;
    fs::write(target, epub.bytes).map_err(|e| format!("{target}: {e}"))?;
    Ok(target.clone())
}
