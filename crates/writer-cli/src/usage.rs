//! Help, version and wrong arguments, in German: the texts of `clap` are English.

use std::io::Write;

use clap::Error;
use clap::error::{ContextKind, ContextValue, ErrorKind};

use crate::{OK, USAGE, line};

/// Shows what `clap` stopped with and gives the exit code.
pub(crate) fn report(e: &Error, out: &mut dyn Write, err: &mut dyn Write) -> u8 {
    match e.kind() {
        ErrorKind::DisplayHelp | ErrorKind::DisplayVersion => {
            let _ = write!(out, "{}", e.render());
            OK
        }
        // Called without anything: the text is the help.
        ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand => {
            let _ = write!(err, "{}", e.render());
            USAGE
        }
        _ => {
            line(err, format_args!("Fehler: {}", message(e)));
            line(err, "Hilfe: amiscara-writer --help");
            USAGE
        }
    }
}

fn message(e: &Error) -> String {
    let text = |kind| match e.get(kind) {
        Some(ContextValue::String(s)) => Some(s.clone()),
        Some(ContextValue::Strings(s)) => Some(s.join(", ")),
        _ => None,
    };
    let argument = text(ContextKind::InvalidArg).unwrap_or_default();
    match e.kind() {
        ErrorKind::UnknownArgument => format!("Unbekanntes Argument `{argument}`."),
        ErrorKind::InvalidSubcommand => format!(
            "Unbekannter Befehl `{}`.",
            text(ContextKind::InvalidSubcommand).unwrap_or_default()
        ),
        ErrorKind::MissingSubcommand => "Es fehlt ein Befehl.".into(),
        ErrorKind::MissingRequiredArgument => format!("Es fehlt: {argument}."),
        ErrorKind::ArgumentConflict => {
            format!("`{argument}` passt nicht zu den übrigen Angaben oder steht doppelt.")
        }
        ErrorKind::InvalidValue | ErrorKind::ValueValidation => {
            match text(ContextKind::InvalidValue).filter(|v| !v.is_empty()) {
                Some(value) => match text(ContextKind::ValidValue) {
                    Some(valid) => {
                        format!("`{value}` passt nicht zu `{argument}`, möglich sind: {valid}.")
                    }
                    None => format!("`{value}` passt nicht zu `{argument}`."),
                },
                None => format!("Zu `{argument}` fehlt der Wert."),
            }
        }
        _ => "Die Angaben sind nicht zu verstehen.".into(),
    }
}
