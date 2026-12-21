//! Markdown model of a document: headings, links, footnotes, tables and front matter,
//! each with its position in the text, the comments `<!-- -->` ([`comments`]), the
//! definitions of reference links ([`reference_definitions`]), the
//! formatter ([`format`]), the linter ([`lint`]), the check of links and anchors
//! ([`links`]), the targets of links as written for changing them ([`relink`]) and the
//! checks of agent files ([`agents`]).
//!
//! Every position exists twice: as byte range for the tools in the core and as range
//! counted the way the editor surface counts (UTF-16 code units, a line break of any
//! kind counts as one character).
//!
//! # Provenance
//!
//! Copied from Amiscara Edit
//! (<https://github.com/toolwerk/amiscara-edit>), `crates/edit-markdown`,
//! commit `e793f83921bf6d2112e4925eb064bed02e57cc7e`. References to
//! `docs/...` and to issue numbers in this crate mean that repository.

pub mod agents;
mod blocks;
mod comments;
mod format;
mod hidden;
pub mod links;
mod lint;
mod meta;
mod model;
mod parse;
mod position;
mod references;
pub mod relink;
mod section;
pub mod toc;

pub use blocks::{Block, BlockKind, blocks, code_blocks};
pub use comments::{CommentCut, comment_cuts, comments, starts_html_block};
pub use format::{Bullet, FormatOutcome, FormatRule, FormatRules, HeadingStyle, format};
pub use hidden::{HiddenBlock, hidden_blocks};
pub use lint::{LintHint, LintRule, LintRules, lint};
pub use meta::front_matter_title;
pub use model::{Alignment, Footnote, FrontMatter, Heading, Link, LinkKind, Model, Table};
pub use parse::{
    MAX_MARKS, MAX_TABLE_CELLS, fields_start, marks, options, options_for, parse, too_many_marks,
    too_many_table_cells, trim_closing_line,
};
pub use position::{Pos, Span};
pub use references::{reference_definitions, unresolved_labels};
pub use section::section_at;
pub use toc::TextEdit;
