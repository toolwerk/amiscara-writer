//! The `amiscara-writer` command of Amiscara Writer.
//!
//! [`run`] takes the arguments and writes to the given streams, so that tests need no
//! process. Every subcommand has a module of its own and ends with one of the same exit
//! codes: [`OK`], [`FAILED`] or [`USAGE`]. Rules for users: `docs/format.md`, section
//! "Befehl".

mod convert;
mod export;
mod index;
mod open;
mod usage;

use std::ffi::OsString;
use std::io::Write;

use clap::{ArgAction, CommandFactory, FromArgMatches, Parser, Subcommand};

/// Everything went well.
pub const OK: u8 = 0;
/// The series or the files have a problem; the messages say which.
pub const FAILED: u8 = 1;
/// The command was called with wrong arguments.
pub const USAGE: u8 = 2;

const HELP: &str = "Hilfe: amiscara-writer --help";
const TEMPLATE: &str = "{about-with-newline}\nAufruf: {usage}\n\n{all-args}{after-help}";

/// Werkzeug für Buchreihen von Amiscara Writer
#[derive(Debug, Parser)]
#[command(
    name = "amiscara-writer",
    bin_name = "amiscara-writer",
    version,
    override_usage = "amiscara-writer <BEFEHL>",
    after_help = "Hilfe zu einem Befehl: amiscara-writer <BEFEHL> --help",
    help_template = TEMPLATE,
    subcommand_help_heading = "Befehle",
    next_help_heading = "Optionen",
    disable_help_subcommand = true,
    disable_help_flag = true,
    disable_version_flag = true
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
    /// Zeigt diese Hilfe
    #[arg(short, long, global = true, display_order = 1000, action = ArgAction::Help)]
    help: Option<bool>,
    /// Zeigt die Version
    #[arg(short = 'V', long, display_order = 1001, action = ArgAction::Version)]
    version: Option<bool>,
}

#[derive(Debug, Subcommand)]
enum Command {
    Oeffnen(open::Args),
    Export(export::Args),
    Index(index::Args),
    Umwandeln(convert::Args),
}

/// Runs the command with `args` (the first one is the name of the program) and returns
/// its exit code. Results go to `out`, problems and errors to `err`.
pub fn run<I, T>(args: I, out: &mut dyn Write, err: &mut dyn Write) -> u8
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
{
    let parsed = Cli::command()
        .try_get_matches_from(args)
        .and_then(|matches| Cli::from_arg_matches(&matches));
    match parsed {
        Ok(cli) => match cli.command {
            Command::Oeffnen(args) => open::run(&args, out, err),
            Command::Export(args) => export::run(&args, out, err),
            Command::Index(args) => index::run(&args, out, err),
            Command::Umwandeln(args) => convert::run(&args, out, err),
        },
        Err(e) => usage::report(&e, out, err),
    }
}

/// Writes a line. Control characters, for example in the name of a folder, neither break
/// it nor reach the terminal. A closed pipe (`amiscara-writer ... | head`) is no reason to
/// fail.
fn line(to: &mut dyn Write, text: impl std::fmt::Display) {
    let _ = writeln!(to, "{}", writer_model::one_line(&text.to_string()));
}
