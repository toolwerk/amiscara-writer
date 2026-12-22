//! Checks for Amiscara Writer.
//!
//! A check reads a loaded series ([`writer_model::SeriesFolder`]) and returns
//! [`Finding`]s: places where the text or the almanac contradicts itself or breaks the
//! rules of the series. A check writes nothing. [`consistency`] compares ages and
//! lifetimes of figures with their history, the chapters that link them and the events
//! they take part in. [`time`] compares the story times of the chapters and the dates of
//! their scenes with each other, with that of their book or chapter and with the jumps in
//! time the text tells. [`names`] finds
//! spellings close to the names of the almanac. [`style`] applies the style rules of the
//! series to the prose of its chapters: repeated words, filler words, long sentences, the
//! share of dialogue and the
//! rules of the author. [`typography`] finds the quotation marks and dashes in the prose
//! that are not those of the series. [`mentions`] lists the places the recognition of names
//! only suggests, for the author to decide which entry is meant. [`review`] is the list of findings for the author: every finding
//! of every check with its place, whether it is marked as intended, and the two things
//! that write, only on the wish of the author: remembering a finding as intended and
//! carrying out a proposal. A run may be bound to a book or a chapter and to some of the
//! checks ([`review_run`]). The checks and their findings are described for authors in
//! `docs/format.md`.

pub mod consistency;
pub mod finding;
pub mod mentions;
pub mod names;
mod prose;
pub mod review;
pub mod style;
pub mod time;
pub mod typography;

pub use consistency::{MAX_FINDINGS, check_consistency};
pub use finding::{Finding, FindingKind, MentionFinding, Origin, Suggestion};
pub use mentions::check_mentions_in;
pub use names::{check_names, check_names_in};
pub use review::{
    INTENDED_FILE, IntendedMark, LineAnchor, MAX_INTENDED, REVIEW_FOLDER, Review, ReviewError,
    ReviewFinding, ReviewRun, ReviewScope, all_findings, apply_suggestion, decide_mention,
    forget_mention, review, review_run, run_findings, set_intended,
};
pub use style::{check_chapter_style, check_style, check_style_in, name_words};
pub use time::{check_time, check_time_in};
pub use typography::{check_chapter_typography, check_typography, check_typography_in};
pub use writer_model::name_forms::NameForms;
