//! Positions in UTF-16 code units, as the editor counts them, and in bytes,
//! as the core keeps them.
//!
//! The text has `\n` as line end (as the editor and `Document::text` hand
//! it out), so a line end counts one in both.

use std::ops::Range;

/// Byte offset of the UTF-16 position `pos` in `text`.
///
/// `None` for a position behind the text or in the middle of a surrogate
/// pair.
pub(crate) fn to_byte(text: &str, pos: usize) -> Option<usize> {
    let mut units = 0;
    for (byte, c) in text.char_indices() {
        if units == pos {
            return Some(byte);
        }
        if units > pos {
            return None;
        }
        units += c.len_utf16();
    }
    (units == pos).then_some(text.len())
}

/// UTF-16 position of the byte offset `byte`, which lies on a char boundary
/// of `text`.
pub(crate) fn to_utf16(text: &str, byte: usize) -> usize {
    text.get(..byte)
        .map_or(0, |head| head.encode_utf16().count())
}

/// Byte range of the UTF-16 range `range` in `text`.
pub(crate) fn range_to_bytes(text: &str, range: &Range<usize>) -> Option<Range<usize>> {
    if range.start > range.end {
        return None;
    }
    let start = to_byte(text, range.start)?;
    let end = to_byte(text, range.end)?;
    Some(start..end)
}

/// UTF-16 range of the byte range `range` in `text`.
pub(crate) fn range_to_utf16(text: &str, range: &Range<usize>) -> Range<usize> {
    let start = to_utf16(text, range.start);
    let len = text
        .get(range.start..range.end)
        .map_or(0, |part| part.encode_utf16().count());
    start..start + len
}

#[cfg(test)]
#[allow(clippy::single_range_in_vec_init, clippy::reversed_empty_ranges)]
mod tests {
    use super::*;

    #[test]
    fn ascii_counts_the_same() {
        assert_eq!(to_byte("abc", 0), Some(0));
        assert_eq!(to_byte("abc", 2), Some(2));
        assert_eq!(to_byte("abc", 3), Some(3));
        assert_eq!(to_utf16("abc", 2), 2);
    }

    #[test]
    fn behind_the_text_is_none() {
        assert_eq!(to_byte("abc", 4), None);
        assert_eq!(to_byte("", 1), None);
    }

    #[test]
    fn umlauts_are_one_unit_and_two_bytes() {
        let text = "für";
        assert_eq!(to_byte(text, 2), Some(3));
        assert_eq!(to_utf16(text, 3), 2);
    }

    #[test]
    fn emoji_are_two_units_and_four_bytes() {
        let text = "a😀b";
        assert_eq!(to_byte(text, 1), Some(1));
        assert_eq!(to_byte(text, 3), Some(5));
        assert_eq!(to_byte(text, 4), Some(6));
        assert_eq!(to_utf16(text, 5), 3);
        assert_eq!(range_to_bytes(text, &(1..3)), Some(1..5));
        assert_eq!(range_to_utf16(text, &(1..5)), 1..3);
    }

    #[test]
    fn middle_of_a_surrogate_pair_is_none() {
        assert_eq!(to_byte("a😀b", 2), None);
        assert_eq!(range_to_bytes("a😀b", &(2..3)), None);
    }

    #[test]
    fn reversed_range_is_none() {
        assert_eq!(range_to_bytes("abc", &(2..1)), None);
    }

    #[test]
    fn line_end_counts_one() {
        let text = "a\nb";
        assert_eq!(to_byte(text, 2), Some(2));
        assert_eq!(to_utf16(text, 3), 3);
    }
}
