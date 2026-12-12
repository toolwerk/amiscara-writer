//! Checks for Amiscara Writer.
//!
//! A check reads a loaded series ([`writer_model::SeriesFolder`]) and returns
//! [`Finding`]s: places where the text or the almanac contradicts itself or breaks the
//! rules of the series. A check writes nothing. [`consistency`] compares ages and
//! lifetimes of figures with their history, the chapters that link them and the events
//! they take part in. [`style`] applies the style rules of the series to the prose of its
//! chapters: repeated words, filler words, long sentences, the share of dialogue and the
//! rules of the author. The checks and their findings are described for authors in
//! `docs/format.md`.

pub mod consistency;
pub mod finding;
pub mod style;

pub use consistency::{MAX_FINDINGS, check_consistency};
pub use finding::{Finding, FindingKind};
pub use style::{check_chapter_style, check_style, name_words};
