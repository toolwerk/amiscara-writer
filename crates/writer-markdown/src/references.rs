//! Reference links and their definitions `[label]: target "title"`, as the parser reads
//! them.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use comrak::nodes::NodeValue;
use comrak::options::{BrokenLinkCallback, BrokenLinkReference};
use comrak::{Arena, ResolvedReference, parse_document};

use crate::parse::{options_for, too_many_marks};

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
/// text in brackets that only might be a reference counts. Footnotes do not count. None
/// above [`crate::MAX_MARKS`], where the text is plain text. Never fails.
#[must_use]
pub fn unresolved_labels(text: &str) -> Vec<String> {
    let body = text.strip_prefix('\u{feff}').unwrap_or(text);
    // Above the limit the text is plain text, without references.
    if !body.contains('[') || too_many_marks(body).is_some() {
        return Vec::new();
    }
    let missing = Arc::new(Missing::default());
    let trimmed = crate::parse::trim_closing_line(body);
    let mut o = options_for(&trimmed);
    o.parse.broken_link_callback = Some(missing.clone());
    let arena = Arena::new();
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
/// `labels`, each written anew as `[label]: <target> "title"` with the label as given,
/// `\n` for line breaks in label and title and `\` before `&`, `<`, `>` and `"`.
/// The parser decides what a definition is, so a definition on several lines, in a quote
/// or list counts, and text that only looks like one does not; of several definitions
/// of a label the first counts. A label without a definition is left out. None above
/// [`crate::MAX_MARKS`], where the text is plain text. Never fails.
#[must_use]
pub fn reference_definitions(text: &str, labels: &[String]) -> Vec<String> {
    let body = text.strip_prefix('\u{feff}').unwrap_or(text);
    if labels.is_empty() || too_many_marks(body).is_some() {
        return Vec::new();
    }
    // Each label as a reference of its own in front of the text: definitions count for
    // the whole document, wherever they stand. A label is found by the line its paragraph
    // starts on; one that the parser reads as more than a paragraph is left out.
    let mut probe = String::new();
    let mut starts: HashMap<usize, usize> = HashMap::with_capacity(labels.len());
    let mut line = 1;
    for (i, label) in labels.iter().enumerate() {
        starts.insert(line, i);
        line += breaks(label) + 2;
        probe.push('[');
        probe.push_str(label);
        probe.push_str("]\n\n");
    }
    probe.push_str(body);
    let mut o = options_for(&probe);
    o.extension.front_matter_delimiter = None;
    let arena = Arena::new();
    let root = parse_document(&arena, &probe, &o);
    let mut out = Vec::new();
    for block in root.children() {
        let data = block.data();
        if data.sourcepos.start.line >= line {
            break;
        }
        let Some(&i) = starts.get(&data.sourcepos.start.line) else {
            continue;
        };
        if !matches!(data.value, NodeValue::Paragraph) {
            continue;
        }
        let Some(link) = block.first_child() else {
            continue;
        };
        if let NodeValue::Link(l) = &link.data().value {
            let label = one_break(&labels[i]);
            let url = escape(&l.url, &['\\', '<', '>', '&']);
            let mut entry = format!("[{label}]: <{url}>");
            if !l.title.is_empty() {
                let title = escape(&one_break(&l.title), &['\\', '"', '&']);
                entry.push_str(&format!(" \"{title}\""));
            }
            out.push(entry);
        }
    }
    out
}

/// Line breaks of any kind in `text`.
fn breaks(text: &str) -> usize {
    one_break(text).matches('\n').count()
}

/// `text` with `\n` for every line break.
fn one_break(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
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
    fn line_breaks_in_labels_become_one_kind_and_ampersands_stay_literal() {
        let text = "[von\r\nSalzburg]: /&amp;copy; \"A &amp;amp; B\"\r\n";
        assert_eq!(
            reference_definitions(text, &labels(&["von\r\nSalzburg"])),
            ["[von\nSalzburg]: </\\&copy;> \"A \\&amp; B\""]
        );
    }

    #[test]
    fn a_label_the_parser_reads_as_more_than_a_paragraph_is_left_out() {
        let text = "[x]: http://x\n[y]: http://y\n";
        assert_eq!(
            reference_definitions(text, &labels(&["a\n===\nb", "x", "y"])),
            ["[x]: <http://x>", "[y]: <http://y>"]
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
