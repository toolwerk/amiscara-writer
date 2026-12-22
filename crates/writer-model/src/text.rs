//! How Writer counts lines, the same for the loader, the checks and the list of
//! findings: `\n`, `\r\n` and `\r` each break a line.

/// The lines of `text`, each with its line break (`\n`, `\r\n` or `\r`).
pub fn lines(text: &str) -> impl Iterator<Item = &str> {
    let mut rest = text;
    std::iter::from_fn(move || {
        if rest.is_empty() {
            return None;
        }
        let end = match rest.find(['\n', '\r']) {
            Some(i) if rest[i..].starts_with("\r\n") => i + 2,
            Some(i) => i + 1,
            None => rest.len(),
        };
        let (line, tail) = rest.split_at(end);
        rest = tail;
        Some(line)
    })
}

/// The number of line breaks in `text`.
pub fn breaks(text: &str) -> usize {
    lines(text).filter(|l| l.ends_with(['\n', '\r'])).count()
}

/// The byte offsets at which the lines of `text` start; `\n`, `\r\n` and `\r` break a line.
pub fn line_starts(text: &str) -> Vec<usize> {
    let bytes = text.as_bytes();
    let mut starts = vec![0];
    for (i, b) in bytes.iter().enumerate() {
        if *b == b'\n' || (*b == b'\r' && bytes.get(i + 1) != Some(&b'\n')) {
            starts.push(i + 1);
        }
    }
    starts
}

/// Fingerprint of `text`, 16 hex digits (FNV-1a with 64 bits): short, the same on every
/// device and in every version, but no protection against a purposeful collision.
#[must_use]
pub fn fingerprint(text: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")
}

/// Fingerprint of a line without blanks at its edges, as the list of findings and the
/// decisions about mentions recognize a line again: `pruefung/gewollt.yml` and
/// `pruefung/erwaehnungen.yml` keep it.
#[must_use]
pub fn line_print(line: &str) -> String {
    fingerprint(line.trim())
}

#[cfg(test)]
mod tests {
    use super::{line_starts, lines};

    #[test]
    fn lines_start_after_every_kind_of_break() {
        assert_eq!(line_starts(""), vec![0]);
        assert_eq!(line_starts("a\nb\r\nc\rd"), vec![0, 2, 5, 7]);
    }

    #[test]
    fn lines_and_line_starts_agree() {
        let text = "a\nb\r\nc\rd";
        let starts = line_starts(text);
        let found: Vec<&str> = lines(text).collect();
        assert_eq!(found, ["a\n", "b\r\n", "c\r", "d"]);
        assert_eq!(starts.len(), found.len());
        for (start, line) in starts.iter().zip(&found) {
            assert!(text[*start..].starts_with(line));
        }
    }
}
