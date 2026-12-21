//! Where the targets of the links of a document are written, so they can be
//! changed when a file is renamed or moved.
//!
//! [`targets`] lists every Markdown link, image, link reference definition,
//! wikilink and embed with the place of its path as written: without
//! anchor, query, alias, title and angle brackets. Reference links
//! (`[text][label]`) have no path of their own; their definition has.

use comrak::Arena;
use comrak::nodes::NodeValue;

use crate::links::{decode, is_external};
use crate::model::LinkKind;
use crate::parse::{parse, too_many_marks, tree};
use crate::position::{LineIndex, Pos};

/// What kind of link a [`Target`] belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TargetKind {
    /// `[text](path)`.
    Link,
    /// `![alt](path)`.
    Image,
    /// `[label]: path`.
    Definition,
    /// `[[name]]`.
    WikiLink,
    /// `![[name]]`.
    Embed,
}

impl TargetKind {
    /// `true` for wikilinks and embeds, which name a file instead of a path.
    #[must_use]
    pub fn is_wiki(self) -> bool {
        matches!(self, Self::WikiLink | Self::Embed)
    }
}

/// The target of one link, as written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    pub kind: TargetKind,
    /// The whole link; for a definition from `[` to the end of the path.
    pub link: Pos,
    /// The path as written: for a Markdown target without `#…`, `?…`,
    /// title and `<>`, for a wikilink the name without `#…` and `|…`,
    /// without blanks at its edges.
    pub path: Pos,
    /// The text at `path`.
    pub raw: String,
    /// The Markdown target is written in `<>`.
    pub angle: bool,
    /// Markdown targets: the path with backslash escapes removed and
    /// percent-decoded; `None` for wikilinks, an empty path or a link
    /// with a scheme (`https:`) or starting with `//`.
    pub decoded: Option<String>,
}

/// The targets of `text` in document order. A link whose path cannot be
/// told apart safely (e.g. written with HTML entities) is left out. None above
/// [`crate::MAX_MARKS`], where the text is plain text.
#[must_use]
pub fn targets(text: &str) -> Vec<Target> {
    let (body, has_bom) = match text.strip_prefix('\u{feff}') {
        Some(rest) => (rest, true),
        None => (text, false),
    };
    if too_many_marks(text).is_some() {
        return Vec::new();
    }
    let index = LineIndex::new(body, has_bom);
    let base = index.byte_base();
    let mut out = Vec::new();
    for link in parse(text).links {
        let start = link.pos.bytes.start.saturating_sub(base);
        let end = link.pos.bytes.end.saturating_sub(base);
        let Some(source) = body.get(start..end) else {
            continue;
        };
        let found = match link.kind {
            LinkKind::Link | LinkKind::Image => {
                inline_path(source, link.title.is_some(), &link.target)
            }
            LinkKind::WikiLink | LinkKind::Embed => wiki_path(source, &link.target),
        };
        let Some((from, to, angle)) = found else {
            continue;
        };
        let kind = match link.kind {
            LinkKind::Link => TargetKind::Link,
            LinkKind::Image => TargetKind::Image,
            LinkKind::WikiLink => TargetKind::WikiLink,
            LinkKind::Embed => TargetKind::Embed,
        };
        out.push(target(
            &index,
            kind,
            (start, end),
            (start + from, start + to),
            angle,
        ));
    }
    definitions(body, &index, &mut out);
    out.sort_by_key(|t| t.link.bytes.start);
    out
}

/// Builds a [`Target`] from byte ranges in the body.
fn target(
    index: &LineIndex<'_>,
    kind: TargetKind,
    link: (usize, usize),
    path: (usize, usize),
    angle: bool,
) -> Target {
    let raw = index.body()[path.0..path.1].to_owned();
    let decoded = if kind.is_wiki() {
        None
    } else {
        // A scheme counts as written: `a%3Ab.md` is a file, not `a:`.
        let unescaped = unescape(&raw);
        Some(decode(&unescaped)).filter(|p| !p.is_empty() && !is_external(&unescaped))
    };
    Target {
        kind,
        link: index.pos(link.0, link.1),
        path: index.pos(path.0, path.1),
        raw,
        angle,
        decoded,
    }
}

/// Range of the path in an inline link `[text](dest "title")` and whether
/// it is in `<>`; `None` for reference links, autolinks and anything that
/// does not match what the parser read (`url`).
fn inline_path(source: &str, has_title: bool, url: &str) -> Option<(usize, usize, bool)> {
    let b = source.as_bytes();
    if b.last() != Some(&b')') {
        return None;
    }
    let mut end = skip_blanks_back(b, b.len() - 1);
    // A title needs a blank before it, a destination without `<>` has none.
    let mut titled = false;
    if end > 0 && matches!(b[end - 1], b'"' | b'\'' | b')') {
        let close = b[end - 1];
        let open = if close == b')' { b'(' } else { close };
        if let Some(at) = find_back(b, end - 1, open)
            && at > 0
            && is_blank(b[at - 1])
        {
            end = skip_blanks_back(b, at);
            titled = true;
        }
    }
    if has_title && !titled {
        return None;
    }
    let (start, stop, angle) = if end > 0 && b[end - 1] == b'>' {
        let open = find_back(b, end - 1, b'<')?;
        (open + 1, end - 1, true)
    } else {
        let mut i = end;
        let mut depth = 0usize;
        while i > 0 {
            let c = b[i - 1];
            if is_blank(c) {
                break;
            }
            if !escaped(b, i - 1) {
                if c == b')' {
                    depth += 1;
                } else if c == b'(' {
                    if depth == 0 {
                        break;
                    }
                    depth -= 1;
                }
            }
            i -= 1;
        }
        (i, end, false)
    };
    let opener = skip_blanks_back(b, if angle { start - 1 } else { start });
    if opener == 0 || b[opener - 1] != b'(' || opener < 2 || b[opener - 2] != b']' {
        return None;
    }
    let dest = &source[start..stop];
    if unescape(dest) != url {
        return None;
    }
    // The path ends before an anchor or a query.
    let path_end = dest.find(['#', '?']).map_or(stop, |i| start + i);
    Some((start, path_end, angle))
}

/// Range of the name in `[[name#anchor|alias]]` or `![[…]]`, without
/// blanks at its edges; `None` for an empty name (a link to the document
/// itself) or a name that differs from what the parser read (`url`).
fn wiki_path(source: &str, url: &str) -> Option<(usize, usize, bool)> {
    let start = if source.starts_with("![[") {
        3
    } else if source.starts_with("[[") {
        2
    } else {
        return None;
    };
    // In a table the parser may end the link one `]` early.
    let inner = &source[start..];
    let mut end = inner.find(['|', '#', ']']).unwrap_or(inner.len());
    // In a table the pipe is written `\|`.
    if inner[..end].ends_with('\\') {
        end -= 1;
    }
    let name = &inner[..end];
    let lead = name.len() - name.trim_start().len();
    let trimmed = name.trim();
    let wanted = url.split('#').next().unwrap_or_default().trim();
    if trimmed.is_empty() || trimmed != wanted {
        return None;
    }
    Some((start + lead, start + lead + trimmed.len(), false))
}

/// Adds the link reference definitions `[label]: path` of `body`: lines
/// starting with at most three blanks, outside code, HTML, headings and
/// tables, at the start of a paragraph or in a run of definitions. A
/// footnote (`[^label]:`) is none.
fn definitions(body: &str, index: &LineIndex<'_>, out: &mut Vec<Target>) {
    if !body.contains("]:") {
        return;
    }
    let arena = Arena::new();
    let root = tree(&arena, body);
    // Lines from 1: those of blocks that hold no definition, and the
    // paragraphs (definitions only in the run at their start).
    let mut closed: Vec<(usize, usize)> = Vec::new();
    let mut paragraphs: Vec<(usize, usize)> = Vec::new();
    for node in root.descendants() {
        let ast = node.data();
        let lines = (ast.sourcepos.start.line, ast.sourcepos.end.line);
        match ast.value {
            // A setext heading starts like a paragraph, definitions first.
            NodeValue::Paragraph => paragraphs.push(lines),
            NodeValue::Heading(ref h) if h.setext => paragraphs.push(lines),
            NodeValue::CodeBlock(_)
            | NodeValue::HtmlBlock(_)
            | NodeValue::Heading(_)
            | NodeValue::Table(_)
            | NodeValue::FrontMatter(_)
            | NodeValue::ThematicBreak => closed.push(lines),
            _ => {}
        }
    }
    let inside = |ranges: &[(usize, usize)], line: usize| {
        ranges
            .iter()
            .find(|(a, b)| *a <= line && line <= *b)
            .copied()
    };
    // Paragraph whose run of definitions ended.
    let mut ended: Option<(usize, usize)> = None;
    let mut offset = 0;
    for (number, raw) in body.split_inclusive('\n').enumerate() {
        let line_no = number + 1;
        let line = raw.trim_end_matches(['\n', '\r']);
        let start = offset;
        offset += raw.len();
        if inside(&closed, line_no).is_some() {
            continue;
        }
        let paragraph = inside(&paragraphs, line_no);
        if paragraph.is_some() && paragraph == ended {
            continue;
        }
        match definition(line) {
            Some((link_start, link_end, from, to, angle)) => out.push(target(
                index,
                TargetKind::Definition,
                (start + link_start, start + link_end),
                (start + from, start + to),
                angle,
            )),
            None => {
                if paragraph.is_some() {
                    ended = paragraph;
                }
            }
        }
    }
}

/// Bytes of the markers of block quotes and list items at the start of
/// `line` (`> `, `- `, `1. `), each after at most three blanks.
fn container_prefix(line: &str) -> usize {
    let b = line.as_bytes();
    let mut i = 0;
    loop {
        let mut j = i;
        while j < b.len() && j - i < 3 && b[j] == b' ' {
            j += 1;
        }
        let marker_end = match b.get(j) {
            Some(b'>') => j + 1,
            Some(b'-' | b'*' | b'+') if b.get(j + 1).is_some_and(|&c| c == b' ' || c == b'\t') => {
                j + 1
            }
            Some(c) if c.is_ascii_digit() => {
                let digits = b[j..].iter().take_while(|c| c.is_ascii_digit()).count();
                let after = j + digits;
                if digits <= 9
                    && matches!(b.get(after), Some(b'.' | b')'))
                    && b.get(after + 1).is_some_and(|&c| c == b' ' || c == b'\t')
                {
                    after + 1
                } else {
                    return i;
                }
            }
            _ => return i,
        };
        i = marker_end;
        // One blank belongs to the marker.
        if matches!(b.get(i), Some(b' ' | b'\t')) {
            i += 1;
        }
    }
}

/// A definition in `line`: start of the link, end of the destination,
/// range of the path and whether it is in `<>`; `None` if the line is no
/// definition, the destination or a title goes on in the next line, or
/// other text follows.
fn definition(line: &str) -> Option<(usize, usize, usize, usize, bool)> {
    let prefix = container_prefix(line);
    let indent = prefix + line[prefix..].len() - line[prefix..].trim_start_matches(' ').len();
    if indent - prefix > 3 {
        return None;
    }
    let b = line.as_bytes();
    if b.get(indent) != Some(&b'[') || b.get(indent + 1) == Some(&b'^') {
        return None;
    }
    let mut i = indent + 1;
    while i < b.len() {
        match b[i] {
            b'\\' => i += 1,
            b'[' => return None,
            b']' => break,
            _ => {}
        }
        i += 1;
    }
    // A label needs a character other than a blank.
    if i >= b.len() || b.get(i + 1) != Some(&b':') || line[indent + 1..i].trim().is_empty() {
        return None;
    }
    let mut start = i + 2;
    while start < b.len() && is_blank(b[start]) {
        start += 1;
    }
    if start >= b.len() {
        return None;
    }
    let (from, to, end, angle) = if b[start] == b'<' {
        let close = (start + 1..b.len()).find(|&j| b[j] == b'>' && !escaped(b, j))?;
        (start + 1, close, close + 1, true)
    } else {
        let end = (start..b.len())
            .find(|&j| is_blank(b[j]))
            .unwrap_or(b.len());
        (start, end, end, false)
    };
    if !angle && !balanced(&b[from..to]) {
        return None;
    }
    if !title_only(&b[end..]) {
        return None;
    }
    let dest = &line[from..to];
    let path_end = dest.find(['#', '?']).map_or(to, |k| from + k);
    Some((indent, end, from, path_end, angle))
}

/// `true` if `rest` (after a destination) holds only blanks, or blanks
/// and a whole title in `"…"`, `'…'` or `(…)` followed by blanks.
fn title_only(rest: &[u8]) -> bool {
    let start = rest.iter().take_while(|&&c| is_blank(c)).count();
    if start == rest.len() {
        return true;
    }
    if start == 0 {
        return false;
    }
    let close = match rest[start] {
        b'"' => b'"',
        b'\'' => b'\'',
        b'(' => b')',
        _ => return false,
    };
    let Some(end) = (start + 1..rest.len()).find(|&j| rest[j] == close && !escaped(rest, j)) else {
        return false;
    };
    // In a title in parentheses an unescaped `(` is not allowed.
    if close == b')' && (start + 1..end).any(|j| rest[j] == b'(' && !escaped(rest, j)) {
        return false;
    }
    rest[end + 1..].iter().all(|&c| is_blank(c))
}

/// `true` if the unescaped parentheses of a destination without `<>` are
/// balanced, as the parser requires.
fn balanced(dest: &[u8]) -> bool {
    let mut depth = 0usize;
    for (i, &c) in dest.iter().enumerate() {
        if escaped(dest, i) {
            continue;
        }
        match c {
            b'(' => depth += 1,
            b')' => match depth.checked_sub(1) {
                Some(d) => depth = d,
                None => return false,
            },
            _ => {}
        }
    }
    depth == 0
}

/// Backslash escapes of ASCII punctuation removed.
fn unescape(text: &str) -> String {
    if !text.contains('\\') {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\'
            && let Some(&next) = chars.peek()
            && next.is_ascii_punctuation()
        {
            out.push(next);
            chars.next();
        } else {
            out.push(c);
        }
    }
    out
}

fn is_blank(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | b'\r')
}

/// First byte before `end` that is no blank, as an end (exclusive).
fn skip_blanks_back(b: &[u8], mut end: usize) -> usize {
    while end > 0 && is_blank(b[end - 1]) {
        end -= 1;
    }
    end
}

/// `true` if the byte at `at` follows an odd number of backslashes.
fn escaped(b: &[u8], at: usize) -> bool {
    let mut count = 0;
    let mut i = at;
    while i > 0 && b[i - 1] == b'\\' {
        count += 1;
        i -= 1;
    }
    count % 2 == 1
}

/// Last unescaped `wanted` before `end`.
fn find_back(b: &[u8], end: usize, wanted: u8) -> Option<usize> {
    (0..end).rev().find(|&i| b[i] == wanted && !escaped(b, i))
}

#[cfg(test)]
mod tests {
    use super::{TargetKind, targets};

    /// Kind, raw path and decoded path of each target.
    fn found(text: &str) -> Vec<(TargetKind, String, Option<String>)> {
        targets(text)
            .into_iter()
            .map(|t| (t.kind, t.raw, t.decoded))
            .collect()
    }

    fn raw(text: &str) -> Vec<String> {
        targets(text).into_iter().map(|t| t.raw).collect()
    }

    #[test]
    fn inline_links_and_images() {
        let text = "[a](Kapitel%202.md#Ende) ![b](bild.png \"Titel\") [c](<my file.md> 'x') [d](a\\(b\\).md?x=1)\n";
        assert_eq!(
            found(text),
            [
                (
                    TargetKind::Link,
                    "Kapitel%202.md".to_owned(),
                    Some("Kapitel 2.md".to_owned())
                ),
                (
                    TargetKind::Image,
                    "bild.png".to_owned(),
                    Some("bild.png".to_owned())
                ),
                (
                    TargetKind::Link,
                    "my file.md".to_owned(),
                    Some("my file.md".to_owned())
                ),
                (
                    TargetKind::Link,
                    "a\\(b\\).md".to_owned(),
                    Some("a(b).md".to_owned())
                ),
            ]
        );
        assert!(targets(text)[2].angle);
    }

    #[test]
    fn positions_point_at_the_path() {
        let text = "Ä [a](x/b.md#t)\n";
        let t = &targets(text)[0];
        assert_eq!(&text[t.path.bytes.start..t.path.bytes.end], "x/b.md");
        assert_eq!(&text[t.link.bytes.start..t.link.bytes.end], "[a](x/b.md#t)");
        assert_eq!((t.path.editor.start, t.path.editor.end), (6, 12));
    }

    #[test]
    fn balanced_parentheses_and_titles_in_parentheses() {
        assert_eq!(raw("[a](f(1).md) [b](g.md (Titel))\n"), ["f(1).md", "g.md"]);
        assert_eq!(raw("[a](x.md \"\")\n"), ["x.md"]);
    }

    #[test]
    fn image_inside_a_link() {
        let text = "[![bild](a.png)](b.md)\n";
        let mut paths = raw(text);
        paths.sort();
        assert_eq!(paths, ["a.png", "b.md"]);
    }

    #[test]
    fn external_and_empty_paths_are_not_decoded() {
        let t = targets("[a](https://x.de/a.md) [b](#anker) <https://y.de>\n");
        assert_eq!(t.len(), 2);
        assert!(t.iter().all(|t| t.decoded.is_none()));
    }

    #[test]
    fn reference_links_have_their_path_at_the_definition() {
        let text =
            "[a][k] [k]\n\n[k]: Notizen/Kapitel%202.md \"T\"\n [l]: <a b.md#x>\n[^1]: Fußnote\n";
        assert_eq!(
            found(text),
            [
                (
                    TargetKind::Definition,
                    "Notizen/Kapitel%202.md".to_owned(),
                    Some("Notizen/Kapitel 2.md".to_owned())
                ),
                (
                    TargetKind::Definition,
                    "a b.md".to_owned(),
                    Some("a b.md".to_owned())
                ),
            ]
        );
    }

    #[test]
    fn definitions_only_where_the_parser_sees_them() {
        let text = "Text\n[x]: inside.md\n\n```\n[y]: code.md\n```\n\n    [z]: indented.md\n\n[v]: start.md\nText [w]: no.md\n";
        assert_eq!(raw(text), ["start.md"]);
    }

    #[test]
    fn definitions_in_quotes_lists_and_before_a_setext_heading() {
        let text = "> [k]: zitat.md\n\n- [a]: liste.md\n\n1. [b]: <num mer.md>\n\n[s]: setext.md\nText\n===\n";
        assert_eq!(
            raw(text),
            ["zitat.md", "liste.md", "num mer.md", "setext.md"]
        );
        let t = &targets(text)[0];
        assert_eq!(&text[t.link.bytes.start..t.link.bytes.end], "[k]: zitat.md");
    }

    #[test]
    fn text_after_the_destination_is_no_definition() {
        let text =
            "[k]: alt.md bar\n\n[l]: alt.md \"T\" ok\n\n[m]: m.md 'T'\n\n[n]: n.md \"lang\n\n";
        assert_eq!(raw(text), ["m.md"]);
    }

    #[test]
    fn what_the_parser_does_not_read_as_definition_stays() {
        let text = "[ ]: x.md\n[a]: y.md\n\n[b]: x(.md\n\n[c]: x.md (a(b)\n\n[d]: f(1).md (T)\n";
        assert_eq!(raw(text), ["f(1).md"]);
    }

    #[test]
    fn an_encoded_colon_is_a_file() {
        let t = targets("[a](a%3Ab.md) [b](mailto:x@y.de)\n");
        assert_eq!(t[0].decoded.as_deref(), Some("a:b.md"));
        assert_eq!(t[1].decoded, None);
    }

    #[test]
    fn definitions_at_the_start_of_a_paragraph() {
        let text = "[a]: a.md\n[b]: b.md\nText\n[c]: c.md\n";
        assert_eq!(raw(text), ["a.md", "b.md"]);
    }

    #[test]
    fn wikilinks_and_embeds() {
        let text = "[[Kapitel 2#Ende|Schluss]] ![[ Bild.png ]] [[#Nur Anker]] [[Ordner/Name|A]]\n";
        assert_eq!(
            found(text),
            [
                (TargetKind::WikiLink, "Kapitel 2".to_owned(), None),
                (TargetKind::Embed, "Bild.png".to_owned(), None),
                (TargetKind::WikiLink, "Ordner/Name".to_owned(), None),
            ]
        );
    }

    #[test]
    fn wikilink_in_a_table() {
        let text = "| a | b |\n|---|---|\n| [[Seite\\|Alias]] | x |\n";
        assert_eq!(raw(text), ["Seite"]);
    }

    #[test]
    fn byte_order_mark_and_crlf() {
        let text = "\u{feff}[a](b.md)\r\n[[C]]\r\n";
        let t = targets(text);
        assert_eq!(&text[t[0].path.bytes.start..t[0].path.bytes.end], "b.md");
        assert_eq!(&text[t[1].path.bytes.start..t[1].path.bytes.end], "C");
        assert_eq!(t[1].path.editor.start, 13);
    }

    #[test]
    fn beyond_the_limit_on_marks_there_are_none() {
        let text = format!("[a](b.md)\n\n[c]: d.md\n\n{}", "x\n".repeat(99_000));
        assert_eq!(raw(&text), ["b.md", "d.md"]);
        assert!(targets(&text.repeat(2)).is_empty());
    }
}
