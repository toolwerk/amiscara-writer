//! Requests from outside the app: the command `amiscara-writer` and the URL
//! scheme `amiscara-writer://` (open, new, append).
//!
//! A request travels as `amiscara-writer://<action>?path=<absolute path>`,
//! for `append` with `&text=<text>`. Values are percent-encoded (a space
//! as `%20`, `+` and `&` encoded as well); when reading, `+` also counts
//! as a space, as some tools write it. Unknown parameters are ignored.

use std::fmt;
use std::path::{Path, PathBuf};

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};

/// Scheme of the URLs, without `:`.
pub const SCHEME: &str = "amiscara-writer";

/// Everything but the unreserved characters of RFC 3986 and `/` is encoded.
const VALUE: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~')
    .remove(b'/');

/// What the app is asked to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LaunchRequest {
    /// Open the file.
    Open {
        /// Absolute path.
        path: PathBuf,
    },
    /// Create the file empty and open it; an existing file is an error.
    New {
        /// Absolute path.
        path: PathBuf,
    },
    /// Open the file and append `text` at its end in the editor, unsaved.
    Append {
        /// Absolute path.
        path: PathBuf,
        /// Text to append, not empty.
        text: String,
    },
}

impl LaunchRequest {
    /// Name of the action in the URL.
    #[must_use]
    pub fn action(&self) -> &'static str {
        match self {
            Self::Open { .. } => "open",
            Self::New { .. } => "new",
            Self::Append { .. } => "append",
        }
    }

    /// Path of the file.
    #[must_use]
    pub fn path(&self) -> &Path {
        match self {
            Self::Open { path } | Self::New { path } | Self::Append { path, .. } => path,
        }
    }

    /// The request as `amiscara-writer://` URL. A path that is no valid
    /// UTF-8 is written lossily; the command rejects such paths before.
    #[must_use]
    pub fn to_url(&self) -> String {
        let path = self.path().to_string_lossy();
        let mut url = format!(
            "{SCHEME}://{}?path={}",
            self.action(),
            utf8_percent_encode(&path, VALUE)
        );
        if let Self::Append { text, .. } = self {
            url.push_str("&text=");
            url.extend(utf8_percent_encode(text, VALUE));
        }
        url
    }
}

/// A URL that is no valid request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LaunchError {
    /// The URL does not start with `amiscara-writer://`.
    WrongScheme,
    /// The action is none of `open`, `new`, `append`.
    UnknownAction(String),
    /// `path` is missing or empty.
    MissingPath,
    /// `path` is not absolute.
    RelativePath(String),
    /// `text` is missing, empty or only white space for `append`.
    MissingText,
    /// A value is no valid UTF-8 after decoding.
    InvalidEncoding,
}

impl fmt::Display for LaunchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WrongScheme => write!(f, "Die Adresse beginnt nicht mit {SCHEME}://."),
            Self::UnknownAction(action) => write!(
                f,
                "Die Aktion „{action}“ gibt es nicht, möglich sind open, new und append."
            ),
            Self::MissingPath => f.write_str("Der Parameter path fehlt."),
            Self::RelativePath(path) => {
                write!(f, "Der Pfad „{path}“ ist nicht absolut.")
            }
            Self::MissingText => f.write_str("Zum Anhängen fehlt der Parameter text."),
            Self::InvalidEncoding => f.write_str("Die Adresse enthält ungültig kodierte Zeichen."),
        }
    }
}

impl std::error::Error for LaunchError {}

/// Reads an `amiscara-writer://` URL.
///
/// # Errors
///
/// [`LaunchError`] if scheme, action or parameters do not fit.
pub fn parse_url(url: &str) -> Result<LaunchRequest, LaunchError> {
    let prefix = format!("{SCHEME}://");
    let rest = url
        .get(..prefix.len())
        .filter(|start| start.eq_ignore_ascii_case(&prefix))
        .and_then(|_| url.get(prefix.len()..))
        .ok_or(LaunchError::WrongScheme)?;
    // A raw fragment is not part of the request (`#` in values is encoded).
    let rest = rest.split_once('#').map_or(rest, |(before, _)| before);
    let (action, query) = rest.split_once('?').unwrap_or((rest, ""));
    let action = action.trim_end_matches('/');

    let mut path = None;
    let mut text = None;
    for pair in query.split('&').filter(|p| !p.is_empty()) {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        let slot = match decode(key)?.as_str() {
            "path" => &mut path,
            "text" => &mut text,
            _ => continue,
        };
        // The first occurrence counts.
        if slot.is_none() {
            *slot = Some(decode(value)?);
        }
    }

    // The action first: an unknown one is the clearer message.
    let action = action.to_ascii_lowercase();
    if !matches!(action.as_str(), "open" | "new" | "append") {
        return Err(LaunchError::UnknownAction(action));
    }
    let path = path
        .filter(|p| !p.is_empty())
        .ok_or(LaunchError::MissingPath)?;
    let path = PathBuf::from(path);
    if !path.is_absolute() {
        return Err(LaunchError::RelativePath(
            path.to_string_lossy().into_owned(),
        ));
    }
    match action.as_str() {
        "open" => Ok(LaunchRequest::Open { path }),
        "new" => Ok(LaunchRequest::New { path }),
        "append" => {
            let text = text
                .filter(|t| !t.trim().is_empty())
                .ok_or(LaunchError::MissingText)?;
            Ok(LaunchRequest::Append { path, text })
        }
        _ => Err(LaunchError::UnknownAction(action)),
    }
}

/// Percent-decodes `value`, `+` counts as a space.
fn decode(value: &str) -> Result<String, LaunchError> {
    let spaced = value.replace('+', " ");
    percent_decode_str(&spaced)
        .decode_utf8()
        .map(std::borrow::Cow::into_owned)
        .map_err(|_| LaunchError::InvalidEncoding)
}

/// `existing` with `addition` at its end, on a line of its own: a missing
/// line break at the end of `existing` is added first, and the result ends
/// with one. An empty `existing` gives only `addition`. Line breaks in
/// `addition` become `\n`, like in the text of a document.
#[must_use]
pub fn append_text(existing: &str, addition: &str) -> String {
    let addition = addition.replace("\r\n", "\n").replace('\r', "\n");
    let mut text = String::with_capacity(existing.len() + addition.len() + 2);
    text.push_str(existing);
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(&addition);
    if !text.ends_with('\n') {
        text.push('\n');
    }
    text
}

#[cfg(test)]
mod tests {
    use super::{LaunchError, LaunchRequest, append_text, parse_url};
    use std::path::PathBuf;

    #[test]
    fn round_trip_with_special_characters() {
        let requests = [
            LaunchRequest::Open {
                path: PathBuf::from("/Users/a/Notizen/Ideen & Pläne #1.md"),
            },
            LaunchRequest::New {
                path: PathBuf::from("/tmp/a+b=c?.md"),
            },
            LaunchRequest::Append {
                path: PathBuf::from("/tmp/Übersicht.md"),
                text: "- Punkt & mehr + 50 % #tag\nzweite Zeile ?x=1".into(),
            },
        ];
        for request in requests {
            let url = request.to_url();
            assert!(!url.contains(' '), "{url}");
            assert_eq!(
                url.matches('&').count(),
                usize::from(request.action() == "append")
            );
            assert_eq!(parse_url(&url), Ok(request), "{url}");
        }
    }

    #[test]
    fn writes_spaces_as_percent_20() {
        let url = LaunchRequest::Open {
            path: PathBuf::from("/a b/c.md"),
        }
        .to_url();
        assert_eq!(url, "amiscara-writer://open?path=/a%20b/c.md");
    }

    #[test]
    fn reads_plus_as_space_and_ignores_unknown_parameters() {
        assert_eq!(
            parse_url("AMISCARA-WRITER://Append/?x=1&path=/a+b.md&text=hallo+welt&path=/c.md"),
            Ok(LaunchRequest::Append {
                path: PathBuf::from("/a b.md"),
                text: "hallo welt".into(),
            })
        );
        assert_eq!(
            parse_url("amiscara-writer://open?path=%2Fa%2Bb.md#ende"),
            Ok(LaunchRequest::Open {
                path: PathBuf::from("/a+b.md"),
            })
        );
    }

    #[test]
    fn rejects_invalid_urls() {
        assert_eq!(
            parse_url("https://open?path=/a.md"),
            Err(LaunchError::WrongScheme)
        );
        assert_eq!(parse_url("amiscara-writer"), Err(LaunchError::WrongScheme));
        assert_eq!(
            parse_url("amiscara-writer://delete?path=/a.md"),
            Err(LaunchError::UnknownAction("delete".into()))
        );
        assert_eq!(
            parse_url("amiscara-writer://opn?path=a.md"),
            Err(LaunchError::UnknownAction("opn".into()))
        );
        assert_eq!(
            parse_url("amiscara-writer://open"),
            Err(LaunchError::MissingPath)
        );
        assert_eq!(
            parse_url("amiscara-writer://open?path="),
            Err(LaunchError::MissingPath)
        );
        assert_eq!(
            parse_url("amiscara-writer://new?path=notiz.md"),
            Err(LaunchError::RelativePath("notiz.md".into()))
        );
        assert_eq!(
            parse_url("amiscara-writer://append?path=/a.md"),
            Err(LaunchError::MissingText)
        );
        assert_eq!(
            parse_url("amiscara-writer://append?path=/a.md&text="),
            Err(LaunchError::MissingText)
        );
        assert_eq!(
            parse_url("amiscara-writer://append?path=/a.md&text=%20%0A+"),
            Err(LaunchError::MissingText)
        );
        assert_eq!(
            parse_url("amiscara-writer://open?path=/%FF.md"),
            Err(LaunchError::InvalidEncoding)
        );
        for error in [
            LaunchError::WrongScheme,
            LaunchError::UnknownAction("x".into()),
            LaunchError::MissingPath,
            LaunchError::RelativePath("x".into()),
            LaunchError::MissingText,
            LaunchError::InvalidEncoding,
        ] {
            assert!(error.to_string().ends_with('.'), "{error}");
        }
    }

    #[test]
    fn appends_on_a_line_of_its_own() {
        assert_eq!(append_text("", "neu"), "neu\n");
        assert_eq!(append_text("", "neu\n"), "neu\n");
        assert_eq!(append_text("alt", "neu"), "alt\nneu\n");
        assert_eq!(append_text("alt\n", "neu"), "alt\nneu\n");
        assert_eq!(
            append_text("alt\n\n", "- a\r\n- b\r\n"),
            "alt\n\n- a\n- b\n"
        );
    }
}
