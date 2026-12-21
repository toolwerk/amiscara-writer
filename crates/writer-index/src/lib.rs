//! Mentions of the almanac in the chapters of a series, and their SQLite cache.
//!
//! [`Recognizer`] finds the entries in a text: wiki-links, names and aliases, parts of the
//! names of figures. [`MentionIndex`] keeps what it found in all chapters, so that a series
//! answers at once who appears where, first and last. The index is derived: it can be
//! deleted at any time, lies outside of the series folder and holds no text of the author.
//! The rules are described for authors in `docs/format.md`, section "Erwähnungen".

mod names;
mod recognize;
mod store;

pub use recognize::{Certainty, MAX_CANDIDATES, Mention, Recognizer};
pub use store::{
    Appearances, BookMentions, ChapterAppearance, EntryRef, IndexError, IndexedMention,
    MentionIndex, Place, cache_dir,
};
