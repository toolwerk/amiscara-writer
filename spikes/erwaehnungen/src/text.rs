//! Reads the chapter files of a volume into word tokens.
//!
//! Front matter is skipped, and so is everything from a heading `## Anmerkungen…` or
//! `## Werkstatt…` to the end of the file: those are notes of the author, not the story.
//! Words inside wiki links are marked, counted and left out of the recognition.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

/// A word in the text of a chapter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    /// Index into [`Band::files`].
    pub file: usize,
    /// Line, counted from 1 in the file.
    pub line: usize,
    /// Column of the first character, counted from 1 in characters.
    pub col: usize,
    pub text: String,
    /// The word stands inside `[[…]]`.
    pub in_link: bool,
}

/// The text of a volume as tokens.
#[derive(Debug, Default)]
pub struct Band {
    /// File names, sorted.
    pub files: Vec<String>,
    pub tokens: Vec<Token>,
    /// Lines skipped from a notes heading to the end of the file.
    pub excluded_lines: usize,
    /// Files with a notes section.
    pub files_with_notes: usize,
    /// Wiki links in the counted text.
    pub wiki_links: usize,
}

/// Markdown files of `dir`, sorted by name.
pub fn chapter_files(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let entries = fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut files: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.is_file() && p.extension().is_some_and(|x| x == "md"))
        .collect();
    files.sort();
    if files.is_empty() {
        return Err(format!("{}: keine Kapiteldateien (*.md)", dir.display()));
    }
    Ok(files)
}

/// Reads all chapter files of `dir`.
pub fn read_band(dir: &Path) -> Result<Band, String> {
    let mut band = Band::default();
    for path in chapter_files(dir)? {
        let content = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let index = band.files.len();
        band.files.push(name);
        add_chapter(&mut band, index, &content);
    }
    Ok(band)
}

/// Whether `line` starts the notes of the author.
#[must_use]
pub fn is_notes_heading(line: &str) -> bool {
    let line = line.trim_start();
    line.starts_with("## Anmerkungen") || line.starts_with("## Werkstatt")
}

/// Number of lines of the front matter at the start of `content`, 0 without one.
#[must_use]
pub fn front_matter_lines(content: &str) -> usize {
    let mut lines = content.lines();
    if lines.next().map(str::trim_end) != Some("---") {
        return 0;
    }
    for (i, line) in lines.enumerate() {
        if line.trim_end() == "---" {
            return i + 2;
        }
    }
    0
}

/// Adds the tokens of one chapter file to `band`.
pub fn add_chapter(band: &mut Band, file: usize, content: &str) {
    let skip = front_matter_lines(content);
    let lines: Vec<&str> = content.lines().collect();
    let mut in_link = false;
    for (i, line) in lines.iter().enumerate().skip(skip) {
        if is_notes_heading(line) {
            band.excluded_lines += lines.len() - i;
            band.files_with_notes += 1;
            break;
        }
        band.wiki_links += line.matches("[[").count();
        for (col, text, link) in words_with_links(line, &mut in_link) {
            band.tokens.push(Token {
                file,
                line: i + 1,
                col,
                text,
                in_link: link,
            });
        }
    }
}

fn is_apostrophe(c: char) -> bool {
    c == '\'' || c == '\u{2019}'
}

/// Words of `line` with their column (from 1, in characters).
///
/// A word is a run of letters and digits; a hyphen or apostrophe between two of them
/// belongs to the word, an apostrophe right after a word too (genitive `Hans'`).
#[must_use]
pub fn words(line: &str) -> Vec<(usize, String)> {
    let mut in_link = false;
    words_with_links(line, &mut in_link)
        .into_iter()
        .map(|(col, text, _)| (col, text))
        .collect()
}

fn words_with_links(line: &str, in_link: &mut bool) -> Vec<(usize, String, bool)> {
    let chars: Vec<char> = line.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '[' && chars.get(i + 1) == Some(&'[') {
            *in_link = true;
            i += 2;
            continue;
        }
        if chars[i] == ']' && chars.get(i + 1) == Some(&']') {
            *in_link = false;
            i += 2;
            continue;
        }
        if !chars[i].is_alphanumeric() {
            i += 1;
            continue;
        }
        let start = i;
        let mut word = String::new();
        while i < chars.len() {
            let c = chars[i];
            if c.is_alphanumeric() {
                word.push(c);
                i += 1;
            } else if (c == '-' || is_apostrophe(c))
                && chars.get(i + 1).is_some_and(|n| n.is_alphanumeric())
            {
                word.push(if is_apostrophe(c) { '\'' } else { c });
                i += 1;
            } else if is_apostrophe(c) {
                word.push('\'');
                i += 1;
                break;
            } else {
                break;
            }
        }
        out.push((start + 1, word, *in_link));
    }
    out
}

/// Length of the word sequences `pruefe-text` looks for.
pub const FOLGE: usize = 6;

fn lowered_words(content: &str) -> Vec<(usize, String)> {
    content
        .lines()
        .enumerate()
        .flat_map(|(i, line)| {
            words(line)
                .into_iter()
                .map(move |(_, w)| (i + 1, w.to_lowercase()))
        })
        .collect()
}

/// Every sequence of [`FOLGE`] words in `content`, lower case, across lines.
#[must_use]
pub fn folgen(content: &str) -> HashSet<String> {
    let w = lowered_words(content);
    w.windows(FOLGE)
        .map(|win| {
            win.iter()
                .map(|(_, t)| t.as_str())
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect()
}

/// Lines of `content` where a sequence of `bekannt` starts, without repeats.
#[must_use]
pub fn funde(content: &str, bekannt: &HashSet<String>) -> Vec<usize> {
    let w = lowered_words(content);
    let mut lines: Vec<usize> = w
        .windows(FOLGE)
        .filter(|win| {
            let key = win
                .iter()
                .map(|(_, t)| t.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            bekannt.contains(&key)
        })
        .map(|win| win[0].0)
        .collect();
    lines.dedup();
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_keep_hyphen_and_genitive_apostrophe() {
        let w: Vec<String> = words("Die Mühl-Akte, Hans' Hut und geht's.")
            .into_iter()
            .map(|(_, t)| t)
            .collect();
        assert_eq!(w, ["Die", "Mühl-Akte", "Hans'", "Hut", "und", "geht's"]);
    }

    #[test]
    fn columns_count_characters() {
        let w = words("Öl über Äcker");
        assert_eq!(w[1], (4, "über".to_string()));
        assert_eq!(w[2], (9, "Äcker".to_string()));
    }

    #[test]
    fn notes_section_and_front_matter_are_skipped() {
        let text = "---\ntitel: x\n---\n\n# Kapitel\n\nOtto kommt.\n\n## Werkstatt-Anmerkungen\n\nOtto geht.\n";
        let mut band = Band::default();
        add_chapter(&mut band, 0, text);
        let w: Vec<&str> = band.tokens.iter().map(|t| t.text.as_str()).collect();
        assert_eq!(w, ["Kapitel", "Otto", "kommt"]);
        assert_eq!(band.tokens[1].line, 7);
        assert_eq!(band.excluded_lines, 3);
        assert_eq!(band.files_with_notes, 1);
    }

    #[test]
    fn anmerkungen_heading_ends_the_text() {
        let text = "Otto.\n## Anmerkungen zum Kapitel\nOtto.\n";
        let mut band = Band::default();
        add_chapter(&mut band, 0, text);
        assert_eq!(band.tokens.len(), 1);
    }

    #[test]
    fn wiki_links_are_marked_and_counted() {
        let mut band = Band::default();
        add_chapter(&mut band, 0, "Siehe [[Otto Mahl|Otto]] und Grete.");
        let marked: Vec<(&str, bool)> = band
            .tokens
            .iter()
            .map(|t| (t.text.as_str(), t.in_link))
            .collect();
        assert_eq!(
            marked,
            [
                ("Siehe", false),
                ("Otto", true),
                ("Mahl", true),
                ("Otto", true),
                ("und", false),
                ("Grete", false)
            ]
        );
        assert_eq!(band.wiki_links, 1);
    }

    #[test]
    fn word_sequences_are_found_across_lines_and_case() {
        let band = folgen("Eins zwei drei\nvier fünf sechs sieben.");
        assert_eq!(funde("x\nEINS zwei drei vier fünf sechs", &band), [2]);
        assert!(funde("eins zwei drei vier fünf acht", &band).is_empty());
    }
}
