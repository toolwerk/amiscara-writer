//! Checks for Amiscara Writer.
//!
//! A check reads a loaded series ([`writer_model::SeriesFolder`]) and returns
//! [`Finding`]s: places where the text or the almanac contradicts itself. A check writes
//! nothing. [`consistency`] compares ages and lifetimes of figures with their history,
//! the chapters that link them and the events they take part in. The checks and their
//! findings are described for authors in `docs/format.md`.

pub mod consistency;
pub mod finding;

pub use consistency::{MAX_FINDINGS, check_consistency};
pub use finding::{Finding, FindingKind};
