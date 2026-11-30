//! The model of a document.

use crate::position::Pos;

/// Everything the tools in the core need to know about a document, in document order.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Model {
    pub headings: Vec<Heading>,
    pub links: Vec<Link>,
    pub footnotes: Vec<Footnote>,
    pub tables: Vec<Table>,
    pub front_matter: Option<FrontMatter>,
}

/// A heading with its section.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heading {
    /// 1 to 6.
    pub level: u8,
    /// Plain text of the heading (text, code, math; line breaks as spaces; trimmed).
    pub text: String,
    /// GFM anchor, unique among the generated anchors; an explicit `{#id}` wins and is not checked.
    pub anchor: String,
    /// The heading itself.
    pub pos: Pos,
    /// From the start of the heading to the start of the next heading of the same or a
    /// higher level (up to the start of its line), or to the end of the text.
    pub section: Pos,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkKind {
    /// `[text](target)`, reference links and autolinks.
    Link,
    /// `![alt](source)`.
    Image,
    /// `[[page]]`, `[[page|text]]`.
    WikiLink,
    /// `![[page]]`.
    Embed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    pub kind: LinkKind,
    /// Destination as written, for example `page#anchor`.
    pub target: String,
    pub title: Option<String>,
    /// Plain text of the link (alt text for images).
    pub text: String,
    pub pos: Pos,
}

/// A footnote definition with all references to it.
///
/// A definition nothing refers to is not seen by the parser and so not part of the model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Footnote {
    /// Label as the parser reports it.
    pub label: String,
    pub definition: Pos,
    pub references: Vec<Pos>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Alignment {
    None,
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Table {
    pub pos: Pos,
    pub alignments: Vec<Alignment>,
    /// Header row first. A cell is the text without blanks at its edges; an empty cell is
    /// an empty range at the start of the cell.
    pub rows: Vec<Vec<Pos>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FrontMatter {
    /// From the first `-` to the end of the closing `---`.
    pub pos: Pos,
    /// Between the delimiter lines, may be empty.
    pub content: Pos,
    pub text: String,
}
