//! Story times: the order of the chapters and scenes of a book and the time between them.
//!
//! The check compares the story time of each chapter with that of its book and with the
//! chapter before, the date of each scene with the story time of its chapter and with the
//! last date before it, and a jump in time at the start of a chapter or scene, such as
//! "Zehn Monate später", with the days since what was told right before. Like
//! [`crate::consistency`] it reports only certain contradictions. Books are not compared
//! with each other, because a series may tell a prequel later.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use writer_model::text::line_starts;
use writer_model::{
    BOOKS, Calendar, ChapterFile, DateSpan, MANUSCRIPT, Scene, SeriesFolder, StorySpan, StoryTime,
    one_line, shown, word_key, word_len,
};

use crate::consistency::MAX_FINDINGS;
use crate::finding::{Finding, FindingKind};
use crate::prose::{MASK, chapter_prose, chapters_findings};
use crate::review::ReviewScope;

/// Digits a number of a jump may have; a longer one is no jump.
const MAX_DIGITS: usize = 3;

/// Checks the story times of the chapters and scenes of `folder`.
///
/// Reads the chapter files again for the jumps in time and writes nothing. Without a
/// readable calendar there are no findings. The findings are sorted by path, then by
/// line, findings about a file as a whole first; there are at most [`MAX_FINDINGS`].
#[must_use]
pub fn check_time(folder: &SeriesFolder) -> Vec<Finding> {
    check_time_in(folder, &ReviewScope::Series)
}

/// Like [`check_time`], but only with findings in the chapters of `scope`; no other is
/// read. The story time of what comes before counts also if it lies outside.
#[must_use]
pub fn check_time_in(folder: &SeriesFolder, scope: &ReviewScope) -> Vec<Finding> {
    let Some(calendar) = &folder.calendar else {
        return Vec::new();
    };
    let anchors = folder.anchors();
    let mut findings = Vec::new();
    // The places of each chapter whose text may tell the time since the place before.
    let mut jumps: HashMap<PathBuf, Vec<Gap>> = HashMap::new();
    for book in &folder.books {
        let frame = match (&book.book, folder.book_story_span(book, &anchors)) {
            (Some(file), StorySpan::Span(span)) => Some(Frame::new(&span, &file.story_time)),
            _ => None,
        };
        // The last chapter with a story time, and the last place with a date.
        let mut last_chapter: Option<Place> = None;
        let mut last: Option<Place> = None;
        // The latest of these places: a look back leaves it, and the text returns to it.
        let mut present: Option<Place> = None;
        for chapter in &book.chapters {
            let path = Path::new(BOOKS)
                .join(&book.folder)
                .join(MANUSCRIPT)
                .join(&chapter.file);
            let wanted = scope.contains(&path);
            let mut report = |kind, line: Option<usize>, message: &dyn Fn() -> String| {
                if wanted && findings.len() < MAX_FINDINGS {
                    findings.push(Finding {
                        kind,
                        path: path.clone(),
                        line,
                        message: message(),
                        suggestion: None,
                    });
                }
            };
            let mut gaps = Vec::new();

            let own = match folder.chapter_story_span(chapter, &anchors) {
                StorySpan::Span(span) => Some(Place::new(span, chapter, None)),
                _ => None,
            };
            // Whether the chapter as a whole plays before what was told before it.
            let mut early = false;
            if let Some(own) = &own {
                if let Some(frame) = frame.as_ref().filter(|f| f.excludes(&own.span)) {
                    report(FindingKind::StoryFrame, None, &|| {
                        format!(
                            "Das Kapitel spielt außerhalb der Erzählzeit des Bandes ({}).",
                            frame.written
                        )
                    });
                }
                let before = [&last_chapter, &last].into_iter().flatten();
                if let Some(before) = before.into_iter().find(|b| own.is_before(b)) {
                    early = true;
                    report(FindingKind::Chronology, None, &|| {
                        format!("Das Kapitel spielt vor {}.", before.name(chapter))
                    });
                }
            }

            let mut scene_frame = None;
            let mut in_chapter = false;
            for (index, scene) in chapter.scenes.iter().enumerate() {
                let (Some(info), StorySpan::Span(span)) =
                    (&scene.info, folder.scene_story_span(scene, &anchors))
                else {
                    if index == 0
                        && let (Some(own), Some(before)) = (&own, &last)
                        && !early
                    {
                        gaps.extend(Gap::new(before, present.as_ref(), own, scene));
                    }
                    if let Some(last) = &mut last {
                        last.adjacent = false;
                    }
                    continue;
                };
                let place = Place::new(span, chapter, Some(scene));
                let (of, scene_frame) = scene_frame.get_or_insert_with(|| match &own {
                    Some(own) => (
                        "Kapitels",
                        Some(Frame::new(&own.span, &chapter.chapter.story_time)),
                    ),
                    None => ("Bandes", frame.clone()),
                });
                if let Some(frame) = scene_frame.as_ref().filter(|f| f.excludes(&place.span)) {
                    report(FindingKind::StoryFrame, Some(info.line), &|| {
                        format!(
                            "Die Szene spielt außerhalb der Erzählzeit des {of} ({}).",
                            frame.written
                        )
                    });
                }
                // A chapter told too early has its finding, its first date needs no other.
                if let Some(before) = last.as_ref().filter(|_| in_chapter || !early) {
                    if place.is_before(before) {
                        report(FindingKind::Chronology, Some(info.line), &|| {
                            format!("Die Szene spielt vor {}.", before.name(chapter))
                        });
                    } else {
                        gaps.extend(Gap::new(before, present.as_ref(), &place, scene));
                    }
                }
                in_chapter = true;
                if present.as_ref().is_none_or(|p| !place.is_before(p)) {
                    present = Some(place.clone());
                }
                last = Some(place);
            }

            if let Some(own) = own {
                if !in_chapter {
                    if present.as_ref().is_none_or(|p| !own.is_before(p)) {
                        present = Some(own.clone());
                    }
                    last = Some(own.clone());
                }
                last_chapter = Some(own);
            } else if chapter.scenes.is_empty()
                && let Some(last) = &mut last
            {
                last.adjacent = false;
            }
            if wanted && !gaps.is_empty() {
                jumps.insert(path, gaps);
            }
        }
    }
    if !jumps.is_empty() {
        findings.extend(chapters_findings(folder, scope, |text, path, limit| {
            jumps.get(path).map_or_else(Vec::new, |gaps| {
                jump_findings(text, path, calendar, gaps, limit)
            })
        }));
    }
    findings.sort_by(|a, b| a.path.cmp(&b.path).then(a.line.cmp(&b.line)));
    findings.truncate(MAX_FINDINGS);
    findings
}

/// A scene with a date, or a chapter with a story time.
#[derive(Clone)]
struct Place<'a> {
    span: DateSpan,
    chapter: &'a ChapterFile,
    /// `None` for the chapter as a whole.
    scene: Option<&'a Scene>,
    /// Whether nothing without a date was told since.
    adjacent: bool,
}

impl<'a> Place<'a> {
    fn new(span: DateSpan, chapter: &'a ChapterFile, scene: Option<&'a Scene>) -> Self {
        Self {
            span,
            chapter,
            scene,
            adjacent: true,
        }
    }

    /// Whether this certainly plays before `other`.
    fn is_before(&self, other: &Place) -> bool {
        self.span.last < other.span.first && !self.span.same_anchor(&other.span)
    }

    /// The place for a message about `chapter`, behind "vor". It has no number of a scene:
    /// a finding the author wants would come back with every scene put in before.
    fn name(&self, chapter: &ChapterFile) -> String {
        let file = one_line(&self.chapter.file);
        match self.scene.and_then(|scene| scene.info.as_ref()) {
            Some(info) => {
                let date = period(&info.story_time);
                if self.chapter.file == chapter.file {
                    format!("der vorigen Szene mit Datum ({date})")
                } else {
                    format!("der vorigen Szene mit Datum in {file} ({date})")
                }
            }
            None => format!(
                "dem vorigen Kapitel {file} ({})",
                period(&self.chapter.chapter.story_time)
            ),
        }
    }
}

/// The start of a scene whose text may tell the time since the place right before.
struct Gap {
    /// The first byte of the first paragraph of the scene.
    from: usize,
    /// The end of the scene.
    to: usize,
    earlier: DateSpan,
    /// The latest date before, if `earlier` is told as a look back from it.
    present: Option<DateSpan>,
    later: DateSpan,
    /// The two places for the message.
    between: &'static str,
}

impl Gap {
    /// The gap from `before` to `place`, which starts with `scene`; `None` if something
    /// without a date lies between, or if both are the same time.
    fn new(before: &Place, present: Option<&Place>, place: &Place, scene: &Scene) -> Option<Self> {
        if !before.adjacent || before.span.same_anchor(&place.span) {
            return None;
        }
        Some(Self {
            from: scene.opening.bytes.start,
            to: scene.pos.bytes.end,
            earlier: before.span.clone(),
            present: present
                .filter(|present| before.is_before(present))
                .map(|present| present.span.clone()),
            later: place.span.clone(),
            between: match (before.scene, place.scene) {
                (None, None) => "dem vorigen Kapitel und diesem",
                (None, Some(_)) => "dem vorigen Kapitel und dieser Szene",
                (Some(_), None) => "der vorigen Szene und diesem Kapitel",
                (Some(_), Some(_)) => "der vorigen Szene und dieser",
            },
        })
    }
}

/// The story time of a book or chapter for what is told in it. If `beginn` or `ende` is
/// missing, that side is open: the author may not know yet how long it goes on.
#[derive(Clone)]
struct Frame {
    from: Option<i64>,
    to: Option<i64>,
    /// The story time as the author wrote it.
    written: String,
}

impl Frame {
    fn new(span: &DateSpan, time: &StoryTime) -> Self {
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

/// A date of a front matter or scene for a message; `None` if there is none.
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

/// The findings for the jumps in time of the chapter `markdown` at `path` that do not fit
/// the days of their `gaps`, at most `limit`.
fn jump_findings(
    markdown: &str,
    path: &Path,
    calendar: &Calendar,
    gaps: &[Gap],
    limit: usize,
) -> Vec<Finding> {
    let (prose, paragraphs) = chapter_prose(markdown);
    let starts = line_starts(markdown);
    gaps.iter()
        .filter_map(|gap| {
            let (from, text) = start_of(&prose, &paragraphs, gap)?;
            let line = starts.partition_point(|&start| start <= from);
            Some(Finding {
                kind: FindingKind::TimeJump,
                path: path.to_owned(),
                line: Some(line),
                message: jump_message(text, calendar, gap)?,
                suggestion: None,
            })
        })
        .take(limit)
        .collect()
}

/// The first text of the scene of `gap` with its byte; `None` if no paragraph starts there
/// any more, because the file changed since loading.
fn start_of<'a>(
    prose: &'a str,
    paragraphs: &[(usize, usize)],
    gap: &Gap,
) -> Option<(usize, &'a str)> {
    let index = paragraphs
        .binary_search_by_key(&gap.from, |&(from, _)| from)
        .ok()?;
    paragraphs[index..]
        .iter()
        .take_while(|&&(from, _)| from < gap.to)
        .find_map(|&(from, to)| {
            // A paragraph that is nothing but a comment is none to the reader.
            let raw = prose.get(from..to)?;
            let text = raw.trim_start_matches(|c: char| c.is_whitespace() || c == char::from(MASK));
            (!text.is_empty()).then(|| (from + raw.len() - text.len(), text))
        })
}

/// The message about the jump in time at the start of `text` if it does not fit `gap`.
fn jump_message(text: &str, calendar: &Calendar, gap: &Gap) -> Option<String> {
    let jump = Jump::read(text)?;
    let (least, most) = jump.days(calendar)?;
    let fits = |(min, max): (i64, i64)| max >= least && min <= most;
    let (min, max) = calendar.distance(&gap.earlier, &gap.later);
    let present = gap.present.as_ref();
    if fits((min, max)) || present.is_some_and(|p| fits(calendar.distance(p, &gap.later))) {
        return None;
    }
    // Dates that overlap: both may lie on the same day.
    let min = min.max(0);
    let days = match (min, max) {
        (1, 1) => "liegt 1 Tag".to_owned(),
        _ if min == max => format!("liegen {min} Tage"),
        _ => format!("liegen {min} bis {max} Tage"),
    };
    Some(format!(
        "Der Text sagt „{}“, zwischen {} {days}.",
        jump.text, gap.between
    ))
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
