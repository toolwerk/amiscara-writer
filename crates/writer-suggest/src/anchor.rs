//! Keeping blocks in place while the text changes under them.
//!
//! A change of the text is narrowed to the part between the common start and
//! the common end of the old and the new text. Blocks in front of that part
//! move by the difference in length, blocks behind it stay. A block the
//! change touches is searched again: first with the text around it, then by
//! its old text alone. Found exactly once, it sits there; otherwise it is
//! stale.

use std::ops::Range;

/// How many chars of the text around a block are kept as context.
pub(crate) const CONTEXT_CHARS: usize = 32;

/// The changed part of a text, in bytes: `start..old_end` in the old text
/// became `start..new_end` in the new one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Change {
    pub start: usize,
    pub old_end: usize,
    pub new_end: usize,
}

impl Change {
    /// The changed part between `old` and `new`, `None` if both are equal.
    pub(crate) fn between(old: &str, new: &str) -> Option<Self> {
        if old == new {
            return None;
        }
        let start: usize = old
            .chars()
            .zip(new.chars())
            .take_while(|(a, b)| a == b)
            .map(|(a, _)| a.len_utf8())
            .sum();
        let room = old.len().min(new.len()) - start;
        let mut end = 0;
        for (a, b) in old[start..].chars().rev().zip(new[start..].chars().rev()) {
            if a != b || end + a.len_utf8() > room {
                break;
            }
            end += a.len_utf8();
        }
        Some(Self {
            start,
            old_end: old.len() - end,
            new_end: new.len() - end,
        })
    }

    /// Where the position `pos` of the old text lies in the new text. A
    /// position inside the changed part goes to its start, or to its end with
    /// `to_end`.
    pub(crate) fn map(&self, pos: usize, to_end: bool) -> usize {
        if pos <= self.start {
            pos
        } else if pos >= self.old_end {
            pos - self.old_end + self.new_end
        } else if to_end {
            self.new_end
        } else {
            self.start
        }
    }

    /// The range `range` of the old text in the new text, as [`Change::map`]
    /// moves its ends.
    pub(crate) fn map_range(&self, range: &Range<usize>) -> Range<usize> {
        let start = self.map(range.start, false);
        start..self.map(range.end, true).max(start)
    }
}

/// Up to [`CONTEXT_CHARS`] chars in front of `at`.
pub(crate) fn before(text: &str, at: usize) -> String {
    let head = &text[..at];
    let from = head
        .char_indices()
        .rev()
        .nth(CONTEXT_CHARS - 1)
        .map_or(0, |(i, _)| i);
    head[from..].to_owned()
}

/// Up to [`CONTEXT_CHARS`] chars behind `at`.
pub(crate) fn after(text: &str, at: usize) -> String {
    let tail = &text[at..];
    let to = tail
        .char_indices()
        .nth(CONTEXT_CHARS)
        .map_or(tail.len(), |(i, _)| i);
    tail[..to].to_owned()
}

/// Every start of `needle` in `text`, overlapping occurrences included.
pub(crate) fn occurrences(text: &str, needle: &str) -> Vec<usize> {
    if needle.is_empty() {
        return Vec::new();
    }
    let mut starts = Vec::new();
    let mut from = 0;
    while let Some(at) = text[from..].find(needle) {
        starts.push(from + at);
        from += at + text[from + at..].chars().next().map_or(1, char::len_utf8);
    }
    starts
}

/// Where a block may be found again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Fallback {
    /// Anywhere in the text.
    Anywhere,
    /// Only at or next to this range, where the block was last.
    At(Range<usize>),
}

/// Where the block with the old text `old` and the context `before` and
/// `after` sits in `text`, `None` if it is not there exactly once. Without
/// the context, the old text alone is enough as `fallback` allows.
pub(crate) fn find(
    text: &str,
    before: &str,
    old: &str,
    after: &str,
    fallback: &Fallback,
) -> Option<Range<usize>> {
    let len = old.len();
    let pick = |starts: Vec<usize>| -> Option<Range<usize>> {
        let mut found =
            starts
                .into_iter()
                .map(|start| start..start + len)
                .filter(|r| match fallback {
                    Fallback::Anywhere => true,
                    Fallback::At(last) => r.start <= last.end && last.start <= r.end,
                });
        let first = found.next()?;
        found.next().is_none().then_some(first)
    };
    let with_context: Vec<usize> = occurrences(text, &format!("{before}{old}{after}"))
        .into_iter()
        .map(|at| at + before.len())
        .collect();
    if !with_context.is_empty() {
        // The context names the place; where it fits several times, the
        // old text alone cannot do better.
        return pick(with_context);
    }
    pick(occurrences(text, old))
}

#[cfg(test)]
#[allow(clippy::single_range_in_vec_init, clippy::reversed_empty_ranges)]
mod tests {
    use super::*;

    fn change(old: &str, new: &str) -> Change {
        Change::between(old, new).expect("texts differ")
    }

    #[test]
    fn equal_texts_have_no_change() {
        assert_eq!(Change::between("abc", "abc"), None);
    }

    #[test]
    fn change_is_narrowed_to_the_middle() {
        assert_eq!(
            change("Hallo Welt", "Hallo schöne Welt"),
            Change {
                start: 6,
                old_end: 6,
                new_end: 14
            }
        );
        assert_eq!(
            change("abcdef", "abXYef"),
            Change {
                start: 2,
                old_end: 4,
                new_end: 4
            }
        );
    }

    #[test]
    fn start_and_end_do_not_overlap_on_repeats() {
        let c = change("aa", "aaa");
        assert!(c.start <= c.old_end && c.old_end <= 2);
        assert_eq!(c.new_end - c.start, 1 + c.old_end - c.start);
    }

    #[test]
    fn change_stays_on_char_boundaries() {
        // ä and ö share their first byte in UTF-8.
        let c = change("xä", "xö");
        assert_eq!(c.start, 1);
        assert_eq!(c.old_end, 3);
    }

    #[test]
    fn map_moves_positions_behind_the_change() {
        let c = change("abcdef", "abXXXcdef");
        assert_eq!(c.map(1, false), 1);
        assert_eq!(c.map(2, false), 2);
        assert_eq!(c.map(4, false), 7);
    }

    #[test]
    fn map_range_covers_the_changed_part() {
        let c = change("abcdef", "abXYZef");
        assert_eq!(c.map_range(&(3..5)), 2..6);
    }

    #[test]
    fn context_takes_up_to_32_chars() {
        let text = format!("{}ä|{}", "a".repeat(40), "b".repeat(40));
        let at = text.find('|').expect("bar");
        let before = before(&text, at);
        assert_eq!(before.chars().count(), 32);
        assert!(before.ends_with('ä'));
        assert_eq!(after(&text, at).chars().count(), 32);
        assert_eq!(super::before("ab", 1), "a");
        assert_eq!(super::after("ab", 1), "b");
    }

    #[test]
    fn occurrences_overlap() {
        assert_eq!(occurrences("xaay", "aa"), [1]);
        assert_eq!(occurrences("aaa", "aa"), [0, 1]);
        assert!(occurrences("abc", "").is_empty());
        assert!(occurrences("abc", "d").is_empty());
        assert_eq!(occurrences("äää", "ää"), [0, 2]);
    }

    #[test]
    fn find_uses_the_context_first() {
        let text = "eins zwei. drei zwei.";
        assert_eq!(
            find(text, "drei ", "zwei", ".", &Fallback::Anywhere),
            Some(16..20)
        );
    }

    #[test]
    fn find_falls_back_to_the_old_text() {
        let text = "ganz anders: zwei";
        assert_eq!(
            find(text, "drei ", "zwei", ".", &Fallback::Anywhere),
            Some(13..17)
        );
        assert_eq!(find(text, "drei ", "zwei", ".", &Fallback::At(0..5)), None);
        assert_eq!(
            find(text, "drei ", "zwei", ".", &Fallback::At(12..13)),
            Some(13..17)
        );
    }

    #[test]
    fn find_gives_up_on_several_or_no_matches() {
        assert_eq!(
            find("zwei zwei", "x", "zwei", "y", &Fallback::Anywhere),
            None
        );
        assert_eq!(find("eins", "", "zwei", "", &Fallback::Anywhere), None);
    }
}
