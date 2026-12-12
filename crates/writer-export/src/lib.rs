//! Export for Amiscara Writer.
//!
//! [`manuscript`] writes the manuscript of a book or of one chapter for publishers and
//! editors: an RTF file in one of two layouts ([`Layout`]), the German standard page of
//! 30 lines of 60 characters or the double-spaced standard manuscript. It takes only the
//! manuscript text of a chapter (`writer_model::manuscript_text`): front matter, workshop
//! and comments never get into an export. [`prose`] reads that text into the tree the
//! writers of this crate work on, [`rtf`] writes the tree.
//!
//! [`epub`] writes a book as an e-book (EPUB 3) from the same tree: a title page, a file
//! for each chapter, a table of contents and the footnotes at the end of their chapter.
//! [`xhtml`] writes the tree for it.
//!
//! The crate reads chapter files and writes nothing; the caller saves the result.
//! Identifiers are English, messages German.

pub mod epub;
pub mod manuscript;
pub mod prose;
pub mod rtf;
pub mod xhtml;

pub use epub::{Epub, EpubOptions, export_epub};

pub use manuscript::{
    ChapterText, Document, ExportError, Manuscript, ManuscriptOptions, export_book, export_chapter,
    render,
};
pub use rtf::Layout;
