//! Counting the words of a chapter.
//!
//! A word is a run of characters between white space with at least one letter or digit.
//! Punctuation on its own (a dash between blanks, a thematic break, the `#` of a heading)
//! is no word, a footnote marker `[^1]` neither. Counted is the manuscript text
//! ([`crate::workshop::manuscript_text`]): front matter, workshop and comments stay out.

use crate::workshop::manuscript_text;

/// The words in `text`, see the module.
#[must_use]
pub fn count_words(text: &str) -> u64 {
    text.split_whitespace().filter(|t| is_word(t)).count() as u64
}

/// The words in the manuscript text of a chapter file.
#[must_use]
pub fn manuscript_words(markdown: &str) -> u64 {
    count_words(&manuscript_text(markdown))
}

/// Whether `token` holds a letter or digit outside of footnote markers `[^…]`.
fn is_word(token: &str) -> bool {
    let mut rest = token;
    loop {
        let Some(start) = rest.find("[^") else {
            return has_letter(rest);
        };
        if has_letter(&rest[..start]) {
            return true;
        }
        let Some(end) = rest[start..].find(']') else {
            // No marker after all.
            return has_letter(&rest[start..]);
        };
        rest = &rest[start + end + 1..];
    }
}

fn has_letter(text: &str) -> bool {
    text.chars().any(char::is_alphanumeric)
}

#[cfg(test)]
mod tests {
    use super::{count_words, manuscript_words};

    #[test]
    fn nothing_has_no_words() {
        assert_eq!(count_words(""), 0);
        assert_eq!(count_words(" \n\t\n"), 0);
    }

    #[test]
    fn words_are_separated_by_white_space() {
        assert_eq!(count_words("Merle zählt die Wellen."), 4);
        assert_eq!(count_words("eins\nzwei\r\n\tdrei\u{a0}vier"), 4);
    }

    #[test]
    fn punctuation_alone_is_no_word() {
        assert_eq!(count_words("Sie wartete - lange - und ging."), 5);
        assert_eq!(count_words("Sie wartete – lange."), 3);
        assert_eq!(count_words("---\n\n***\n\n…"), 0);
        assert_eq!(count_words("# Die Flutmarke"), 2);
    }

    #[test]
    fn joined_words_and_numbers_count_once() {
        assert_eq!(count_words("Das Robben-Volk kam 1488 an."), 5);
        assert_eq!(count_words("„Nein“, sagte sie. *Niemals.*"), 4);
    }

    #[test]
    fn footnote_markers_are_no_words() {
        assert_eq!(count_words("Das Amt[^1] schweigt. [^2]"), 3);
        assert_eq!(count_words("[^1]: Gemeint ist das Finanzamt."), 4);
        assert_eq!(count_words("[^a][^b]"), 0);
        // Not closed: text like any other.
        assert_eq!(count_words("[^offen"), 1);
    }

    #[test]
    fn only_the_manuscript_text_is_counted() {
        let chapter = "---\ntitel: Die Flutmarke\nkapitel: 3\n---\n# Die Flutmarke\n\n\
                       Die erste Szene. <!-- Name prüfen -->\n\n---\n\nDie zweite Szene.\n\n\
                       ## Werkstatt\n\n- Notizen, die nicht zählen.\n";
        // "Die Flutmarke" + "Die erste Szene." + "Die zweite Szene."
        assert_eq!(manuscript_words(chapter), 8);
    }

    #[test]
    fn a_chapter_without_text_has_no_words() {
        assert_eq!(manuscript_words("---\ntitel: Leer\n---\n"), 0);
        assert_eq!(manuscript_words("\u{feff}"), 0);
    }
}
