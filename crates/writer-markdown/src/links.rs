//! Checking relative links and anchors of a document.
//!
//! [`check`] looks at every Markdown link and image of a document (wikilinks
//! and embeds are left out) and reports targets that are missing. Anchors in
//! the document itself are checked here; files and their anchors are asked
//! for through [`Files`], so the check itself never touches the disk. Links
//! with a scheme (`https:`, `mailto:`, ...) or starting with `//` are not
//! checked.

use comrak::nodes::NodeValue;
use comrak::{Arena, parse_document};

use crate::model::LinkKind;
use crate::parse::{options, parse};
use crate::position::{LineIndex, Pos};

/// What is wrong with a link.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkProblem {
    /// The link has no target, e.g. `[text]()`.
    Empty,
    /// `#anchor` names no anchor of the document.
    MissingAnchor,
    /// No file or folder at the path.
    MissingFile,
    /// The file exists, the anchor is not in it.
    MissingAnchorInFile,
    /// The path only matches with other upper and lower case; `actual` is
    /// the path as the link would have to say it.
    CaseMismatch { actual: String },
}

/// A broken link.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkFinding {
    pub problem: LinkProblem,
    /// Destination as written, e.g. `page.md#anchor`.
    pub target: String,
    /// What is wrong, in German.
    pub message: String,
    /// The whole link.
    pub pos: Pos,
    /// Line of the start of the link, from 1.
    pub line: usize,
    /// Start in the line, in editor units (UTF-16 code units).
    pub start: usize,
    /// End in the line, in editor units; at most the end of the line.
    pub end: usize,
}

/// What a path of a link leads to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lookup {
    /// The path cannot be checked (e.g. `/path` without a root folder).
    Unchecked,
    /// Nothing there.
    Missing,
    /// A folder.
    Folder,
    /// A file; `anchors` of a Markdown file, `None` for other or unreadable files.
    File { anchors: Option<Vec<String>> },
    /// Found only with other case; the path as the link would have to say it.
    CaseMismatch(String),
}

/// Answers where the path of a link leads.
pub trait Files {
    /// `path` is the path part of the target, percent-decoded, without
    /// query and anchor, never empty; it may start with `/`.
    fn lookup(&self, path: &str) -> Lookup;
}

/// All anchors of a document: the anchors of its headings (GFM or an
/// explicit `{#id}`) and the `id` and `name` attributes in its HTML.
#[must_use]
pub fn anchors(text: &str) -> Vec<String> {
    let mut out: Vec<String> = parse(text).headings.into_iter().map(|h| h.anchor).collect();
    html_anchors(text, &mut out);
    out
}

/// Checks the links of `text`; findings in document order.
#[must_use]
pub fn check(text: &str, files: &dyn Files) -> Vec<LinkFinding> {
    let model = parse(text);
    let mut own: Vec<String> = model.headings.iter().map(|h| h.anchor.clone()).collect();
    html_anchors(text, &mut own);

    let (body, has_bom) = match text.strip_prefix('\u{feff}') {
        Some(rest) => (rest, true),
        None => (text, false),
    };
    let index = LineIndex::new(body, has_bom);
    let base = index.byte_base();

    let mut findings = Vec::new();
    for link in &model.links {
        if !matches!(link.kind, LinkKind::Link | LinkKind::Image) {
            continue;
        }
        let Some((problem, message)) = problem(&link.target, &own, files) else {
            continue;
        };
        let (line, start, end) = index.place(
            link.pos.bytes.start.saturating_sub(base),
            link.pos.bytes.end.saturating_sub(base),
        );
        findings.push(LinkFinding {
            problem,
            target: link.target.clone(),
            message,
            pos: link.pos,
            line,
            start,
            end,
        });
    }
    findings
}

/// The problem of one target with its message, `None` if it is fine or
/// not checked.
fn problem(target: &str, own: &[String], files: &dyn Files) -> Option<(LinkProblem, String)> {
    if target.trim().is_empty() {
        return Some((LinkProblem::Empty, "Link ohne Ziel".to_owned()));
    }
    if is_external(target) {
        return None;
    }
    let (path, fragment) = match target.split_once('#') {
        Some((p, f)) => (p, Some(decode(f))),
        None => (target, None),
    };
    let path = decode(path.split_once('?').map_or(path, |(p, _)| p));
    let fragment = fragment.filter(|f| !f.is_empty());

    if path.is_empty() {
        let anchor = fragment?;
        return (!own.contains(&anchor)).then(|| {
            (
                LinkProblem::MissingAnchor,
                format!("Anker nicht gefunden: #{anchor}"),
            )
        });
    }
    match files.lookup(&path) {
        Lookup::Unchecked | Lookup::Folder => None,
        Lookup::Missing => Some((
            LinkProblem::MissingFile,
            format!("Datei nicht gefunden: {path}"),
        )),
        Lookup::CaseMismatch(actual) => Some((
            LinkProblem::CaseMismatch {
                actual: actual.clone(),
            },
            format!("Schreibweise weicht ab: {actual}"),
        )),
        Lookup::File { anchors } => {
            let (anchor, anchors) = (fragment?, anchors?);
            (!anchors.contains(&anchor)).then(|| {
                (
                    LinkProblem::MissingAnchorInFile,
                    format!("Anker in {path} nicht gefunden: #{anchor}"),
                )
            })
        }
    }
}

/// A scheme like `https:` or `mailto:`, or a link starting with `//`.
#[must_use]
pub fn is_external(target: &str) -> bool {
    if target.starts_with("//") {
        return true;
    }
    let mut chars = target.chars();
    if !chars.next().is_some_and(|c| c.is_ascii_alphabetic()) {
        return false;
    }
    for c in chars {
        match c {
            ':' => return true,
            c if c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-') => {}
            _ => return false,
        }
    }
    false
}

/// Percent-decodes `text`; a result that is no UTF-8 gives `text` back.
#[must_use]
pub fn decode(text: &str) -> String {
    if !text.contains('%') {
        return text.to_owned();
    }
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = bytes
            .get(i + 1..i + 3)
            .and_then(|h| std::str::from_utf8(h).ok())
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        match (bytes[i], hex) {
            (b'%', Some(byte)) => {
                out.push(byte);
                i += 3;
            }
            (b, _) => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| text.to_owned())
}

/// Adds the `id` and `name` attributes of the HTML in `text`.
fn html_anchors(text: &str, out: &mut Vec<String>) {
    let body = text.strip_prefix('\u{feff}').unwrap_or(text);
    let arena = Arena::new();
    let root = parse_document(&arena, body, &options());
    for node in root.descendants() {
        match &node.data().value {
            NodeValue::HtmlInline(html) => attributes(html, out),
            NodeValue::HtmlBlock(block) => attributes(&block.literal, out),
            _ => {}
        }
    }
}

/// Values of the `id` and `name` attributes after a blank: any case of
/// the name, blanks around `=`, the value in `"`, `'` or without quotes.
fn attributes(html: &str, out: &mut Vec<String>) {
    let bytes = html.as_bytes();
    for (i, _) in html.char_indices() {
        if i == 0 || !bytes[i - 1].is_ascii_whitespace() {
            continue;
        }
        let rest = &html[i..];
        let name_len = ["id", "name"].into_iter().find_map(|name| {
            let head = rest.get(..name.len())?;
            head.eq_ignore_ascii_case(name).then_some(name.len())
        });
        let Some(name_len) = name_len else { continue };
        let Some(value) = rest[name_len..].trim_start().strip_prefix('=') else {
            continue;
        };
        let value = value.trim_start();
        let found = match value.chars().next() {
            Some(quote @ ('"' | '\'')) => value[1..].find(quote).map(|end| &value[1..=end]),
            Some(_) => {
                let end = value
                    .find(|c: char| c.is_ascii_whitespace() || matches!(c, '>' | '/'))
                    .unwrap_or(value.len());
                Some(&value[..end])
            }
            None => None,
        };
        if let Some(found) = found.filter(|v| !v.is_empty()) {
            out.push(found.to_owned());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Files, LinkProblem, Lookup, anchors, check, decode, is_external};
    use std::collections::HashMap;

    struct Fake(HashMap<&'static str, Lookup>);

    impl Files for Fake {
        fn lookup(&self, path: &str) -> Lookup {
            self.0.get(path).cloned().unwrap_or(Lookup::Missing)
        }
    }

    fn files() -> Fake {
        Fake(HashMap::from([
            (
                "other.md",
                Lookup::File {
                    anchors: Some(vec!["teil".to_owned()]),
                },
            ),
            ("my file.md", Lookup::File { anchors: None }),
            ("bild.png", Lookup::File { anchors: None }),
            ("ordner", Lookup::Folder),
            ("/abs.md", Lookup::Unchecked),
            ("B.md", Lookup::CaseMismatch("b.md".to_owned())),
        ]))
    }

    fn problems(text: &str) -> Vec<LinkProblem> {
        check(text, &files())
            .into_iter()
            .map(|f| f.problem)
            .collect()
    }

    #[test]
    fn anchors_in_the_document() {
        let text = "# Erster Teil\n\n## Zwei {#eigen}\n\n[a](#erster-teil) [b](#eigen) [c](#fehlt) [d](#)\n";
        let found = check(text, &files());
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].problem, LinkProblem::MissingAnchor);
        assert_eq!(found[0].target, "#fehlt");
        assert_eq!(found[0].message, "Anker nicht gefunden: #fehlt");
    }

    #[test]
    fn html_ids_and_names_are_anchors() {
        let text = "<a name=\"oben\"></a>\n\nText <span id='mitte'></span> und <b data-id=\"x\">.\n\n<a ID = \"gross\"></a> <a id=frei>\n\n[a](#oben) [b](#mitte) [c](#x) [d](#gross) [e](#frei)\n";
        assert_eq!(problems(text), [LinkProblem::MissingAnchor]);
        assert!(anchors(text).contains(&"oben".to_owned()));
    }

    #[test]
    fn files_and_their_anchors() {
        let text = "[a](other.md) [b](other.md#teil) [c](other.md#fehlt) [d](weg.md) ![e](bild.png) [f](ordner#x) [g](my%20file.md#egal)\n";
        let found = check(text, &files());
        let kinds: Vec<_> = found.iter().map(|f| f.problem.clone()).collect();
        assert_eq!(
            kinds,
            [LinkProblem::MissingAnchorInFile, LinkProblem::MissingFile]
        );
        assert_eq!(found[0].message, "Anker in other.md nicht gefunden: #fehlt");
        assert_eq!(found[1].message, "Datei nicht gefunden: weg.md");
    }

    #[test]
    fn query_is_cut_and_percent_decoded() {
        assert!(problems("[a](other.md?x=1#teil) [b](<my file.md>)\n").is_empty());
        assert_eq!(decode("a%20b%C3%BC"), "a bü");
        assert_eq!(decode("100%"), "100%");
        assert_eq!(decode("%FF"), "%FF");
    }

    #[test]
    fn external_and_unchecked_links_are_left_out() {
        let text = "[a](https://example.com/x) [b](mailto:a@b.de) <https://x.de> [c](//cdn/x) [d](/abs.md)\n";
        assert!(problems(text).is_empty());
        assert!(is_external("file:///x"));
        assert!(!is_external("a.md"));
        assert!(!is_external("a b:c"));
    }

    #[test]
    fn wikilinks_are_left_out() {
        assert!(problems("[[Fehlt]] ![[fehlt.png]]\n").is_empty());
    }

    #[test]
    fn empty_target_and_case() {
        assert_eq!(
            problems("[a]() [b](B.md)\n"),
            [
                LinkProblem::Empty,
                LinkProblem::CaseMismatch {
                    actual: "b.md".to_owned()
                }
            ]
        );
    }

    #[test]
    fn place_in_the_line() {
        let text = "# T\n\nÄü [x](weg.md) und [lang\nzeile](weg2.md)\n";
        let found = check(text, &files());
        assert_eq!((found[0].line, found[0].start, found[0].end), (3, 3, 14));
        // A link over two lines ends at the end of its first line.
        assert_eq!((found[1].line, found[1].start, found[1].end), (3, 19, 24));
    }

    #[test]
    fn byte_order_mark_counts_on_the_first_line() {
        let found = check("\u{feff}[x](weg.md)\n", &files());
        assert_eq!((found[0].line, found[0].start, found[0].end), (1, 1, 12));
        assert_eq!(found[0].pos.editor.start, 1);
    }
}
