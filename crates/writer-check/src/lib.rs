//! Checks for Amiscara Writer.
//!
//! A check reads a loaded series ([`writer_model::SeriesFolder`]) and returns
//! [`Finding`]s: places where the text or the almanac contradicts itself. A check writes
//! nothing. [`consistency`] compares ages and lifetimes of figures with their history,
//! the chapters that link them and the events they take part in. [`review`] is the list of
//! findings for the author: every finding with its place, whether it is marked as
//! intended, and the two things that write, only on the wish of the author: remembering a
//! finding as intended and carrying out a proposal. The checks and their findings are
//! described for authors in `docs/format.md`.

pub mod consistency;
pub mod finding;
pub mod review;

pub use consistency::{MAX_FINDINGS, check_consistency};
pub use finding::{Finding, FindingKind, Origin, Suggestion};
pub use review::{
    INTENDED_FILE, IntendedMark, MAX_INTENDED, REVIEW_FOLDER, Review, ReviewError, ReviewFinding,
    all_findings, apply_suggestion, review, set_intended,
};
