//! Story times: the order of the chapters of a book and the time between them.
//!
//! The check compares the story time of each chapter with that of its book and with the
//! chapter before, and a jump in time at the start of its text, such as "Zehn Monate
//! später", with the days between the two chapters. Like [`crate::consistency`] it
//! reports only certain contradictions. Books are not compared with each other, because a
//! series may tell a prequel later; the dates of scenes are not checked yet.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use writer_model::text::line_starts;
use writer_model::{
    BOOKS, Calendar, DateSpan, MANUSCRIPT, SeriesFolder, StorySpan, StoryTime, one_line, shown,
    word_key, word_len,
};

use crate::consistency::MAX_FINDINGS;
use crate::finding::{Finding, FindingKind};
use crate::prose::{MASK, chapter_prose, chapters_findings};
use crate::review::ReviewScope;

/// Digits a number of a jump may have; a longer one is no jump.
const MAX_DIGITS: usize = 3;

/// Checks the story times of the chapters of `folder`.
///
/// Reads the chapter files again for the jumps in time and writes nothing. Without a
/// readable calendar there are no findings. The findings are sorted by path, then by
/// line, findings about a file as a whole first; there are at most [`MAX_FINDINGS`].
#[must_use]
pub fn check_time(folder: &SeriesFolder) -> Vec<Finding> {
    check_time_in(folder, &ReviewScope::Series)
}

/// Like [`check_time`], but only with findings in the chapters of `scope`; no other is
/// read. The story time of the chapter before counts also if it lies outside.
#[must_use]
pub fn check_time_in(folder: &SeriesFolder, scope: &ReviewScope) -> Vec<Finding> {
    let Some(calendar) = &folder.calendar else {
        return Vec::new();
    };
    let anchors = folder.anchors();
    let mut findings = Vec::new();
    // The chapters whose text may tell the time since the chapter before.
    let mut pairs: HashMap<PathBuf, (DateSpan, DateSpan)> = HashMap::new();
    for book in &folder.books {
        let frame = match (&book.book, folder.book_story_span(book, &anchors)) {
            (Some(file), StorySpan::Span(span)) => Some(Frame::new(span, &file.story_time)),
            _ => None,
        };
        // The last chapter with a story time, and whether it is the one right before.
        let mut before: Option<(DateSpan, String, bool)> = None;
        for chapter in &book.chapters {
            let StorySpan::Span(span) = folder.chapter_story_span(chapter, &anchors) else {
                if let Some((_, _, adjacent)) = &mut before {
                    *adjacent = false;
                }
                continue;
            };
            let path = Path::new(BOOKS)
                .join(&book.folder)
                .join(MANUSCRIPT)
                .join(&chapter.file);
            let wanted = scope.contains(&path);
            let mut finding = |kind, message| {
                if wanted && findings.len() < MAX_FINDINGS {
                    findings.push(Finding {
                        kind,
                        path: path.clone(),
                        line: None,
                        message,
                        suggestion: None,
                    });
                }
            };
            if let Some(frame) = &frame
                && frame.excludes(&span)
            {
                finding(
                    FindingKind::StoryFrame,
                    format!(
                        "Das Kapitel spielt außerhalb der Erzählzeit des Bandes ({}).",
                        frame.written
                    ),
                );
            }
            if let Some((earlier, name, adjacent)) = &before
                && !earlier.same_anchor(&span)
            {
                if span.last < earlier.first {
                    finding(
                        FindingKind::Chronology,
                        format!("Das Kapitel spielt vor dem vorigen Kapitel {name}."),
                    );
                } else if *adjacent && wanted {
                    pairs.insert(path, (earlier.clone(), span.clone()));
                }
            }
            let name = format!(
                "{} ({})",
                one_line(&chapter.file),
                period(&chapter.chapter.story_time)
            );
            before = Some((span, name, true));
        }
    }
    if !pairs.is_empty() {
        findings.extend(chapters_findings(folder, scope, |text, path, _| {
            pairs
                .get(path)
                .and_then(|(earlier, span)| jump_finding(text, path, calendar, earlier, span))
                .into_iter()
                .collect()
        }));
    }
    findings.sort_by(|a, b| a.path.cmp(&b.path).then(a.line.cmp(&b.line)));
    findings.truncate(MAX_FINDINGS);
    findings
}

/// The story time of a book. If `beginn` or `ende` is missing, that side is open: the
/// author may not know yet how long the book goes on.
struct Frame {
    from: Option<i64>,
    to: Option<i64>,
    /// The story time as the author wrote it.
    written: String,
}

impl Frame {
    fn new(span: DateSpan, time: &StoryTime) -> Self {
        let (start, end) = (written(time.start.as_ref()), written(time.end.as_ref()));
        Self {
            from: start.is_some().then_some(span.first),
            to: end.is_some().then_some(span.last),
            written: match (&start, &end) {
                (Some(start), None) => format!("ab {start}"),
                (None, Some(end)) => format!("bis {end}"),
                _ => period(time),
            },
        }
    }

    /// Whether `span` lies wholly outside.
    fn excludes(&self, span: &DateSpan) -> bool {
        self.from.is_some_and(|from| span.last < from) || self.to.is_some_and(|to| span.first > to)
    }
}

/// A date of a front matter for a message; `None` if there is none.
fn written(date: Option<&String>) -> Option<String> {
    date.map(|date| date.trim())
        .filter(|date| !date.is_empty())
        .map(shown)
}

/// A story time as written: `<beginn> bis <ende>`, or the one of the two that is there.
fn period(time: &StoryTime) -> String {
    match (written(time.start.as_ref()), written(time.end.as_ref())) {
        (Some(start), Some(end)) if start != end => format!("{start} bis {end}"),
        (Some(date), _) | (None, Some(date)) => date,
        (None, None) => String::new(),
    }
}

/// The finding for a jump in time at the start of the chapter `markdown` at `path` that
/// does not fit the days from `earlier` to `span`.
fn jump_finding(
    markdown: &str,
    path: &Path,
    calendar: &Calendar,
    earlier: &DateSpan,
    span: &DateSpan,
) -> Option<Finding> {
    let (prose, paragraphs) = chapter_prose(markdown);
    // A paragraph that is nothing but a comment is none to the reader.
    let (from, text) = paragraphs.iter().find_map(|&(from, to)| {
        let raw = prose.get(from..to)?;
        let text = raw.trim_start_matches(|c: char| c.is_whitespace() || c == char::from(MASK));
        (!text.is_empty()).then(|| (from + raw.len() - text.len(), text))
    })?;
    let jump = Jump::read(text)?;
    let (least, most) = jump.days(calendar)?;
    let (min, max) = calendar.distance(earlier, span);
    if max >= least && min <= most {
        return None;
    }
    // Dates that overlap: the chapters may lie on the same day.
    let min = min.max(0);
    let between = match (min, max) {
        (1, 1) => "liegt 1 Tag".to_owned(),
        _ if min == max => format!("liegen {min} Tage"),
        _ => format!("liegen {min} bis {max} Tage"),
    };
    let line = line_starts(markdown).partition_point(|&start| start <= from);
    Some(Finding {
        kind: FindingKind::TimeJump,
        path: path.to_owned(),
        line: Some(line),
        message: format!(
            "Der Text sagt „{}“, zwischen dem vorigen Kapitel und diesem {between}.",
            jump.text
        ),
        suggestion: None,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Unit {
    Day,
    Week,
    Month,
    Year,
}

/// A jump in time as the text tells it: `<Anzahl> <Einheit> später` or `danach`.
#[derive(Debug, PartialEq, Eq)]
struct Jump {
    count: i64,
    unit: Unit,
    /// The three words of the text with one blank between them, short enough for a message.
    text: String,
}

impl Jump {
    /// The jump at the start of `text`, behind marks of emphasis; "zwei Tage später als"
    /// compares and is none.
    fn read(text: &str) -> Option<Self> {
        let text = text.trim_start_matches(['*', '_']);
        let (number, rest) = word(text)?;
        let (unit_word, rest) = word(rest)?;
        let (after, rest) = word(rest)?;
        let count = count(number)?;
        let unit = match word_key(unit_word).as_str() {
            "tag" | "tage" => Unit::Day,
            "woche" | "wochen" => Unit::Week,
            "monat" | "monate" => Unit::Month,
            "jahr" | "jahre" => Unit::Year,
            _ => return None,
        };
        if !matches!(word_key(after).as_str(), "später" | "danach")
            || word(rest).is_some_and(|(next, _)| word_key(next) == "als")
        {
            return None;
        }
        Some(Self {
            count,
            unit,
            text: shown(&format!("{number} {unit_word} {after}")),
        })
    }

    /// The days the jump may mean, with one unit of room to both sides; `None` if the
    /// calendar knows no such unit.
    fn days(&self, calendar: &Calendar) -> Option<(i64, i64)> {
        let (fewer, more) = (self.count - 1, self.count + 1);
        match self.unit {
            Unit::Day => Some((fewer, more)),
            Unit::Week => {
                let week = calendar.week_length().unwrap_or(7);
                Some((fewer * week, more * week))
            }
            Unit::Month => {
                let sections = calendar.sections();
                let months = || sections.iter().filter(|s| s.month.is_some());
                let shortest = months().map(|s| i64::from(s.days)).min()?;
                let longest = months().map(|s| i64::from(s.days)).max()?;
                // Days of a year beyond its months: those of no month, and a leap day that
                // makes its month longer than the longest.
                let mut extra: i64 = sections
                    .iter()
                    .filter(|s| s.month.is_none())
                    .map(|s| i64::from(s.days))
                    .sum();
                if calendar
                    .leap_section()
                    .is_some_and(|s| s.month.is_none() || i64::from(s.days) == longest)
                {
                    extra += 1;
                }
                // So often at most the same day of the year lies within the months.
                let years = more / i64::try_from(months().count()).ok()? + 1;
                Some((fewer * shortest, more * longest + years * extra))
            }
            Unit::Year => {
                let year: i64 = calendar.sections().iter().map(|s| i64::from(s.days)).sum();
                let leap = i64::from(calendar.leap_section().is_some());
                Some((fewer * year, more * (year + leap)))
            }
        }
    }
}

/// The word at the start of `text`, behind blanks, and what follows it.
fn word(text: &str) -> Option<(&str, &str)> {
    let text = text.trim_start();
    let len = word_len(text);
    (len > 0).then(|| text.split_at(len))
}

/// The number `word` stands for, in digits or as one of the words Writer knows.
fn count(word: &str) -> Option<i64> {
    if word.len() <= MAX_DIGITS && word.bytes().all(|b| b.is_ascii_digit()) {
        return word.parse().ok().filter(|&count| count > 0);
    }
    Some(match word_key(word).as_str() {
        "ein" | "eine" | "einen" => 1,
        "zwei" => 2,
        "drei" => 3,
        "vier" => 4,
        "fünf" => 5,
        "sechs" => 6,
        "sieben" => 7,
        "acht" => 8,
        "neun" => 9,
        "zehn" => 10,
        "elf" => 11,
        "zwölf" => 12,
        "zwanzig" => 20,
        "dreißig" | "dreissig" => 30,
        "hundert" => 100,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Option<(i64, Unit, String)> {
        Jump::read(text).map(|jump| (jump.count, jump.unit, jump.text))
    }

    #[test]
    fn reads_a_jump_only_at_the_start() {
        assert_eq!(
            read("Zehn Monate später stand sie da."),
            Some((10, Unit::Month, "Zehn Monate später".to_owned()))
        );
        assert_eq!(
            read("*3 Tage\ndanach*, am Kai"),
            Some((3, Unit::Day, "3 Tage danach".to_owned()))
        );
        assert_eq!(
            read("Ein Jahr später."),
            Some((1, Unit::Year, "Ein Jahr später".to_owned()))
        );
        assert_eq!(
            read("EINE WOCHE DANACH"),
            Some((1, Unit::Week, "EINE WOCHE DANACH".to_owned()))
        );
        for text in [
            "Es war zwei Jahre später.",
            "„Zwei Jahre später“, sagte er.",
            "Zwei Tage später als geplant kam er.",
            "Zwei Tage spätere Züge",
            "Viele Jahre später",
            "0 Tage später",
            "1.000 Jahre später",
            "1000 Jahre später",
            "Zwei, Tage später",
            "Zwei Stunden später",
            "Zwei Jahre",
            "",
        ] {
            assert_eq!(read(text), None, "{text}");
        }
    }

    #[test]
    fn a_jump_has_one_unit_of_room() {
        let calendar = Calendar::gregorian();
        let days = |text: &str| Jump::read(text).expect("jump").days(&calendar);
        assert_eq!(days("Drei Tage später"), Some((2, 4)));
        assert_eq!(days("Drei Wochen später"), Some((14, 28)));
        assert_eq!(days("Zehn Monate später"), Some((252, 341)));
        assert_eq!(days("Zwei Jahre später"), Some((365, 1098)));
        assert_eq!(days("Ein Jahr später"), Some((0, 732)));
    }
}
