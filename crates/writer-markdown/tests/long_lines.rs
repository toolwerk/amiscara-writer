//! Very many links in one line take about linear time: a position must not be
//! counted from the start of its line again.

use std::time::{Duration, Instant};

use writer_markdown::links::{self, Files, Lookup};
use writer_markdown::{LintRules, lint, parse, relink};

/// Far above what linear time needs in a debug build, far below the minutes
/// that quadratic time takes for this text.
const LIMIT: Duration = Duration::from_secs(10);

struct NoFiles;

impl Files for NoFiles {
    fn lookup(&self, _: &str) -> Lookup {
        Lookup::Missing
    }
}

#[test]
fn many_links_in_one_line() {
    // About 160 KB in one line: links, images, wikilinks and bare addresses, just below
    // the limit on marks, above which the text is plain text.
    let unit = "ä [a](b.md) ![c](d.png) [[e]] https://x.de/f ";
    let count = 160_000 / unit.len();
    let text = unit.repeat(count);
    assert_eq!(writer_markdown::too_many_marks(&text), None);

    let start = Instant::now();
    let model = parse(&text);
    let findings = links::check(&text, &NoFiles);
    let targets = relink::targets(&text);
    let hints = lint(&text, &LintRules::default());
    let took = start.elapsed();

    assert_eq!(model.links.len(), 4 * count);
    assert_eq!(findings.len(), 2 * count);
    assert_eq!(targets.len(), 3 * count);
    assert!(!hints.is_empty());
    // The last wikilink, counted in bytes and in editor units.
    let last = &targets[targets.len() - 1];
    let before = &text[..last.link.bytes.start];
    assert_eq!(&text[last.link.bytes.start..last.link.bytes.end], "[[e]]");
    assert_eq!(last.link.editor.start, before.encode_utf16().count());
    assert!(took < LIMIT, "took {took:?}");
}
