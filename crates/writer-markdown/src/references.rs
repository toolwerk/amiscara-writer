//! Reference links and their definitions `[label]: target "title"`, as the parser reads
//! them.

use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use comrak::nodes::NodeValue;
use comrak::options::{BrokenLinkCallback, BrokenLinkReference};
use comrak::{Arena, ResolvedReference, parse_document};

use crate::parse::options;

/// Collects the labels of references without a definition.
#[derive(Default)]
struct Missing {
    labels: Mutex<(HashSet<String>, Vec<String>)>,
}

impl BrokenLinkCallback for Missing {
    fn resolve(&self, reference: BrokenLinkReference) -> Option<ResolvedReference> {
        if let Ok(mut labels) = self.labels.lock() {
            let (seen, order) = &mut *labels;
            if seen.insert(reference.normalized.to_owned()) {
                order.push(reference.original.to_owned());
            }
        }
        None
    }
}

/// The labels, as written, of the references in `text` (`[text][label]`, `[label][]`,
/// `[label]`) that `text` itself does not define, in their order and each once. Also
/// text in brackets that only might be a reference counts. Footnotes do not count. Never
/// fails.
#[must_use]
pub fn unresolved_labels(text: &str) -> Vec<String> {
    let body = text.strip_prefix('\u{feff}').unwrap_or(text);
    if !body.contains('[') {
        return Vec::new();
    }
    let missing = Arc::new(Missing::default());
    let mut o = options();
    o.parse.broken_link_callback = Some(missing.clone());
    let arena = Arena::new();
    let trimmed = crate::parse::trim_closing_line(body);
    parse_document(&arena, &trimmed, &o);
    let labels = missing
        .labels
        .lock()
        .map(|l| l.1.clone())
        .unwrap_or_default();
    labels
        .into_iter()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('^'))
        .collect()
}

/// The definitions that `text` (without front matter) gives the reference labels
/// `labels`, each written anew as `[label]: <target> "title"` with the label as given
/// and `\n` for line breaks in the title.
/// The parser decides what a definition is, so a definition on several lines, in a quote
/// or list counts, and text that only looks like one does not; of several definitions
/// of a label the first counts. A label without a definition is left out. Never fails.
#[must_use]
pub fn reference_definitions(text: &str, labels: &[String]) -> Vec<String> {
    let body = text.strip_prefix('\u{feff}').unwrap_or(text);
    if labels.is_empty() {
        return Vec::new();
    }
    // Each label as a reference of its own in front of the text: definitions count for
    // the whole document, wherever they stand.
    let mut probe = String::new();
    for label in labels {
        probe.push('[');
        probe.push_str(label);
        probe.push_str("]\n\n");
    }
    probe.push_str(body);
    let mut o = options();
    o.extension.front_matter_delimiter = None;
    let arena = Arena::new();
    let root = parse_document(&arena, &probe, &o);
    let mut out = Vec::new();
    for (label, block) in labels.iter().zip(root.children()) {
        let Some(link) = block.first_child() else {
            continue;
        };
        if let NodeValue::Link(l) = &link.data().value {
            let url = escape(&l.url, &['\\', '<', '>']);
            let mut line = format!("[{label}]: <{url}>");
            if !l.title.is_empty() {
                let title = l.title.replace("\r\n", "\n").replace('\r', "\n");
                line.push_str(&format!(" \"{}\"", escape(&title, &['\\', '"'])));
            }
            out.push(line);
        }
    }
    out
}

fn escape(text: &str, special: &[char]) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if special.contains(&c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{reference_definitions, unresolved_labels};

    fn labels(list: &[&str]) -> Vec<String> {
        list.iter().map(|&l| l.to_owned()).collect()
    }

    #[test]
    fn unresolved_labels_are_those_without_a_definition_in_the_text() {
        let text = "[Ort][a], [b][], [c], [d](x), [^1] und [e].\n\n[e]: http://e\n";
        assert_eq!(unresolved_labels(text), ["a", "b", "c"]);
        assert_eq!(
            unresolved_labels("[Das [Buch]][c] und [`]`][c]\n"),
            ["Buch", "c"]
        );
        assert!(unresolved_labels("Ohne Klammern.\n").is_empty());
    }

    #[test]
    fn definitions_come_from_the_parser() {
        let text = "Notiz:\n[a]: http://falsch\n\n```\n[b]: http://code\n```\n\n\
                    > [c]: http://zitat\n\n[d]:\n  http://folge\n  \"Titel über\n  zwei\"\n\n\
                    [b]: http://richtig\n[b]: http://zweite\n\n[STRASSE]: <a b> 'T \"x\" \\\\'\n";
        assert_eq!(
            reference_definitions(text, &labels(&["a", "b", "c", "d", "Straße", "fehlt"])),
            [
                "[b]: <http://richtig>",
                "[c]: <http://zitat>",
                "[d]: <http://folge> \"Titel über\nzwei\"",
                "[Straße]: <a b> \"T \\\"x\\\" \\\\\"",
            ]
        );
    }

    #[test]
    fn a_label_in_two_lines_and_special_targets() {
        let text = "[zwei\nZeilen]: <x\\>y> \"t\"\n";
        assert_eq!(
            reference_definitions(text, &labels(&["zwei Zeilen"])),
            ["[zwei Zeilen]: <x\\>y> \"t\""]
        );
    }
}
