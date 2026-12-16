//! Messages about a file of the series and the result of reading one.

use std::fmt;

/// How bad a message is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    /// The file or a field is wrong; the field is left empty.
    Error,
    /// Something is missing or unknown; reading goes on as if it were not there.
    Hint,
}

/// A message about a place in a file, in German for the author.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    pub severity: Severity,
    /// 1-based line in the whole file (for a chapter or entry including the front matter
    /// delimiter).
    pub line: usize,
    /// 1-based column in characters, if the message points at a value or key.
    pub column: Option<usize>,
    /// Path of the field, for example `typografie.anfuehrungszeichen`.
    pub field: Option<String>,
    pub message: String,
}

impl Diagnostic {
    pub(crate) fn error(
        line: usize,
        column: Option<usize>,
        field: Option<&str>,
        message: impl Into<String>,
    ) -> Self {
        Self::new(Severity::Error, line, column, field, message)
    }

    pub(crate) fn hint(
        line: usize,
        column: Option<usize>,
        field: Option<&str>,
        message: impl Into<String>,
    ) -> Self {
        Self::new(Severity::Hint, line, column, field, message)
    }

    fn new(
        severity: Severity,
        line: usize,
        column: Option<usize>,
        field: Option<&str>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            severity,
            line,
            column,
            field: field.map(str::to_owned),
            message: message.into(),
        }
    }
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write_located(f, self.line, self.field.as_deref(), &self.message)
    }
}

/// `Zeile 3, Feld `titel`: text`, the form of every message that names a line.
pub(crate) fn write_located(
    f: &mut fmt::Formatter<'_>,
    line: usize,
    field: Option<&str>,
    message: &str,
) -> fmt::Result {
    write!(f, "Zeile {line}")?;
    if let Some(field) = field {
        write!(f, ", Feld `{field}`")?;
    }
    write!(f, ": {message}")
}

/// More messages about one file are left out, so that a hostile file cannot fill the
/// memory with them.
pub(crate) const MAX_MESSAGES: usize = 100;

/// The hint that stands for the messages left out.
pub(crate) const OMITTED: &str = "Weitere Meldungen zu dieser Datei werden ausgelassen.";

/// The error that stands for the messages left out if one of them is an error.
pub(crate) const OMITTED_ERRORS: &str =
    "Weitere Meldungen zu dieser Datei werden ausgelassen, darunter Fehler.";

/// Whether `message` stands for the messages left out.
pub(crate) fn is_omitted(message: &str) -> bool {
    message == OMITTED || message == OMITTED_ERRORS
}

/// Adds `d` to `list` unless it holds [`MAX_MESSAGES`] already; the first message too many
/// becomes a hint that the rest is left out. If an error is left out, that hint becomes an
/// error, so that no error is lost for [`Read::has_errors`].
pub(crate) fn push(list: &mut Vec<Diagnostic>, d: Diagnostic) {
    let error = d.severity == Severity::Error;
    match list.len() {
        n if n < MAX_MESSAGES => list.push(d),
        MAX_MESSAGES => list.push(Diagnostic::hint(d.line, None, None, OMITTED)),
        _ => {}
    }
    if error
        && list.len() > MAX_MESSAGES
        && let Some(last) = list.last_mut()
        && last.message == OMITTED
    {
        last.severity = Severity::Error;
        OMITTED_ERRORS.clone_into(&mut last.message);
    }
}

/// The result of reading a file: the value and every message about it.
///
/// `value` is `None` only if the YAML cannot be read, its top level is not a table or a
/// mandatory field is missing. A chapter always has a value, so that it stays open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Read<T> {
    pub value: Option<T>,
    pub diagnostics: Vec<Diagnostic>,
}

impl<T> Read<T> {
    /// Whether any message is an error.
    #[must_use]
    pub fn has_errors(&self) -> bool {
        self.diagnostics
            .iter()
            .any(|d| d.severity == Severity::Error)
    }

    /// The errors only.
    pub fn errors(&self) -> impl Iterator<Item = &Diagnostic> {
        self.diagnostics
            .iter()
            .filter(|d| d.severity == Severity::Error)
    }
}

#[cfg(test)]
mod tests {
    use super::{Diagnostic, MAX_MESSAGES, OMITTED, OMITTED_ERRORS, Read, Severity, push};

    #[test]
    fn display_with_and_without_field() {
        let d = Diagnostic::error(3, Some(1), Some("titel"), "Pflichtfeld fehlt.");
        assert_eq!(d.to_string(), "Zeile 3, Feld `titel`: Pflichtfeld fehlt.");
        let d = Diagnostic::hint(1, None, None, "Leer.");
        assert_eq!(d.severity, Severity::Hint);
        assert_eq!(d.to_string(), "Zeile 1: Leer.");
    }

    #[test]
    fn errors_are_filtered() {
        let read: Read<()> = Read {
            value: None,
            diagnostics: vec![
                Diagnostic::hint(1, None, None, "a"),
                Diagnostic::error(2, None, None, "b"),
            ],
        };
        assert!(read.has_errors());
        assert_eq!(read.errors().count(), 1);
    }

    #[test]
    fn an_error_after_the_limit_is_not_lost() {
        let mut list = Vec::new();
        for i in 0..MAX_MESSAGES {
            push(&mut list, Diagnostic::hint(i + 1, None, None, "h"));
        }
        push(&mut list, Diagnostic::hint(101, None, None, "h"));
        assert_eq!(list.len(), MAX_MESSAGES + 1);
        assert_eq!(list[MAX_MESSAGES].message, OMITTED);
        let read: Read<()> = Read {
            value: None,
            diagnostics: list.clone(),
        };
        assert!(!read.has_errors());

        push(&mut list, Diagnostic::error(102, Some(3), Some("a"), "e"));
        push(&mut list, Diagnostic::hint(103, None, None, "h"));
        assert_eq!(list.len(), MAX_MESSAGES + 1);
        let last = &list[MAX_MESSAGES];
        assert_eq!(
            (last.severity, last.line, last.column, last.field.as_deref()),
            (Severity::Error, 101, None, None)
        );
        assert_eq!(last.message, OMITTED_ERRORS);
        let read: Read<()> = Read {
            value: None,
            diagnostics: list,
        };
        assert!(read.has_errors());
    }

    #[test]
    fn the_first_message_too_many_may_be_the_error() {
        let mut list = Vec::new();
        for i in 0..MAX_MESSAGES {
            push(&mut list, Diagnostic::hint(i + 1, None, None, "h"));
        }
        push(&mut list, Diagnostic::error(101, None, None, "e"));
        assert_eq!(list.len(), MAX_MESSAGES + 1);
        assert_eq!(list[MAX_MESSAGES].severity, Severity::Error);
        assert_eq!(list[MAX_MESSAGES].message, OMITTED_ERRORS);
    }
}
