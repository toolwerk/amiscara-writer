//! Dates as authors write them, read as spans of day numbers.

use super::{Calendar, DateError, Day, LAST_YEAR, fail, name_key};
use crate::book::StoryTime;
use crate::story::{StorySpan, read_span};
use crate::yaml::shown;

/// Characters of a date; no form comes near it. A longer one, such as 60 KB of blanks in
/// a `band.yml` that every `Band <n>` reads again, is not looked at.
pub(super) const MAX_DATE_CHARS: usize = 500;

/// How exactly a date is given.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Precision {
    Day,
    /// A month or a block of extra days.
    Month,
    Year,
    /// A span worked out, for example a birth from an age.
    Span,
}

/// A date as the days it may be, from `first` to `last` (both included).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DateSpan {
    pub first: i64,
    pub last: i64,
    pub precision: Precision,
    /// Written with `um`: widened by one unit to both sides.
    pub about: bool,
    /// `Band <n>` or `Ende Band <n>` if the date was written so. Two dates with the same
    /// anchor are the same point in time.
    pub anchor: Option<String>,
}

impl DateSpan {
    /// Whether the date is one day.
    #[must_use]
    pub fn is_exact(&self) -> bool {
        self.first == self.last
    }

    /// The span from the first day of this date to the last day of `end`; `None` if it is
    /// empty.
    #[must_use]
    pub fn through(&self, end: &DateSpan) -> Option<DateSpan> {
        (self.first <= end.last).then_some(DateSpan {
            first: self.first,
            last: end.last,
            precision: Precision::Span,
            about: self.about || end.about,
            anchor: None,
        })
    }

    /// The anchor of a date written as `Band <number>` or, with `end`, as
    /// `Ende Band <number>`.
    #[must_use]
    pub(crate) fn book_anchor(number: &str, end: bool) -> String {
        if end {
            format!("Ende Band {number}")
        } else {
            format!("Band {number}")
        }
    }

    /// Whether both dates have the same anchor.
    #[must_use]
    pub fn same_anchor(&self, other: &DateSpan) -> bool {
        matches!((&self.anchor, &other.anchor), (Some(a), Some(b)) if a == b)
    }
}

/// The story times of the books, for `Band <n>` and `Ende Band <n>`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Anchors {
    books: Vec<(String, StoryTime)>,
}

impl Anchors {
    /// Anchors from the value of `band` in `band.yml` and the story time of each book. Of
    /// two books with the same number the first counts.
    #[must_use]
    pub fn new(books: impl IntoIterator<Item = (String, StoryTime)>) -> Self {
        Self {
            books: books
                .into_iter()
                .map(|(number, time)| (number.trim().to_owned(), time))
                .collect(),
        }
    }

    fn get(&self, number: &str) -> Option<&StoryTime> {
        self.books.iter().find(|(n, _)| n == number).map(|(_, t)| t)
    }
}

impl Calendar {
    /// Reads a date: `JJJJ`, `JJJJ-MM`, `JJJJ-MM-TT`, `T. Monat JJJJ`, `Monat JJJJ`,
    /// `T. <Zusatztag> JJJJ`, each optionally with the abbreviation of the count behind the
    /// year and `um` in front; or `Band <n>` (start of the story time of the book) and
    /// `Ende Band <n>` (its end).
    ///
    /// # Errors
    ///
    /// If the date is empty, is longer than 500 characters, has an unknown form, lies outside the years of the calendar
    /// or names a day that does not exist, an unknown book or one without a readable story
    /// time.
    pub fn parse_date(&self, text: &str, anchors: &Anchors) -> Result<DateSpan, DateError> {
        if text.char_indices().nth(MAX_DATE_CHARS).is_some() {
            return fail(format!(
                "Das Datum ist länger als {MAX_DATE_CHARS} Zeichen."
            ));
        }
        let text = text.trim();
        if text.is_empty() {
            return fail("Das Datum ist leer.");
        }
        let words: Vec<&str> = text.split_whitespace().collect();
        match words.as_slice() {
            ["Ende", "Band", number @ ..] => return self.book(&number.join(" "), anchors, true),
            ["Band", number @ ..] => return self.book(&number.join(" "), anchors, false),
            _ => {}
        }
        let (about, core) = match text.strip_prefix("um ") {
            Some(rest) => (true, rest.trim()),
            None => (false, text),
        };
        if about && core.split_whitespace().next() == Some("Band")
            || core.split_whitespace().take(2).eq(["Ende", "Band"])
        {
            return fail(format!(
                "`{}`: `um` geht nicht vor einem Band.",
                shown(text)
            ));
        }
        let core = self.without_abbreviation(core);
        if core.is_empty() {
            return fail(format!("`{}`: Es fehlt das Datum.", shown(text)));
        }
        let (precision, first, last, year, section) = self.core(core, text)?;
        let mut span = DateSpan {
            first,
            last,
            precision,
            about,
            anchor: None,
        };
        if about {
            (span.first, span.last) = self.widen(&span, year, section)?;
        }
        Ok(span)
    }

    /// `core` without the abbreviation of the count at its end.
    fn without_abbreviation<'t>(&self, core: &'t str) -> &'t str {
        if self.abbreviation.is_empty() {
            return core;
        }
        match core.strip_suffix(self.abbreviation.as_str()) {
            Some(rest) if rest.ends_with(char::is_whitespace) => rest.trim_end(),
            _ => core,
        }
    }

    fn book(&self, number: &str, anchors: &Anchors, end: bool) -> Result<DateSpan, DateError> {
        let name = DateSpan::book_anchor(number, end);
        if number.is_empty() {
            return fail(format!("`{name}`: Es fehlt die Nummer des Bandes."));
        }
        let Some(time) = anchors.get(number) else {
            return fail(format!(
                "`{}`: Einen Band mit `band: {}` gibt es nicht.",
                shown(&name),
                shown(number)
            ));
        };
        // A story time that is no period as a whole dates nothing, not even with the half
        // that can be read. Without anchors a `Band <n>` in it cannot be read, so this
        // does not recurse.
        let unreadable = read_span(self, time, &Anchors::default(), true) == StorySpan::Unreadable;
        let (field, value) = if end {
            ("ende", time.end.as_deref())
        } else {
            ("beginn", time.start.as_deref())
        };
        let whole = || {
            format!(
                "`{}`: Die `erzaehlzeit` des Bandes ist nicht lesbar.",
                shown(&name)
            )
        };
        let Some(value) = value else {
            if unreadable {
                return fail(whole());
            }
            return fail(format!(
                "`{}`: Der Band hat keine `erzaehlzeit.{field}`.",
                shown(&name)
            ));
        };
        let mut span = self.parse_date(value, &Anchors::default()).map_err(|e| {
            DateError(format!(
                "`{}`: Die `erzaehlzeit.{field}` des Bandes ist nicht lesbar. {}",
                shown(&name),
                e.0
            ))
        })?;
        if unreadable {
            return fail(whole());
        }
        span.anchor = Some(name);
        Ok(span)
    }

    /// Precision, first and last day number, year and section of `core`.
    fn core(&self, core: &str, text: &str) -> Result<(Precision, i64, i64, i64, usize), DateError> {
        let unknown = || {
            DateError(format!(
                "`{}`: Unbekannte Form, erwartet etwa `1991`, `1991-05`, `1991-05-07`, `7. Mai 1991` oder `Mai 1991`.",
                shown(text)
            ))
        };
        let number = |s: &str, what: &str| -> Result<i64, DateError> {
            if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
                return Err(unknown());
            }
            match s.trim_start_matches('0') {
                long if long.len() > 9 => fail(format!("`{}`: {what} ist zu groß.", shown(text))),
                n => Ok(n.parse().unwrap_or(0)),
            }
        };
        if core.bytes().all(|b| b.is_ascii_digit() || b == b'-') {
            let parts: Vec<&str> = core.split('-').collect();
            let year = number(parts[0], "Das Jahr")?;
            self.check_year(year)?;
            let month = |s: &str| -> Result<usize, DateError> {
                let m = number(s, "Der Monat")?;
                self.sections
                    .iter()
                    .position(|x| x.month.is_some_and(|n| n as i64 == m))
                    .ok_or_else(|| {
                        DateError(format!(
                            "`{}`: Einen Monat {m} gibt es nicht, der Kalender hat {}.",
                            shown(text),
                            self.sections.iter().filter(|x| x.month.is_some()).count()
                        ))
                    })
            };
            return match parts.as_slice() {
                [_] => {
                    let (first, last) = self.year_span(year)?;
                    Ok((Precision::Year, first, last, year, 0))
                }
                [_, m] => {
                    let section = month(m)?;
                    let (first, last) = self.section_span(year, section)?;
                    Ok((Precision::Month, first, last, year, section))
                }
                [_, m, d] => {
                    let section = month(m)?;
                    let day = u32::try_from(number(d, "Der Tag")?).map_err(|_| unknown())?;
                    let n = self.day_number(Day { year, section, day })?;
                    Ok((Precision::Day, n, n, year, section))
                }
                _ => Err(unknown()),
            };
        }
        let words: Vec<&str> = core.split_whitespace().collect();
        let Some((year, front)) = words.split_last() else {
            return Err(unknown());
        };
        let year = number(year, "Das Jahr")?;
        let (day, name) = match front.first() {
            Some(w) if w.len() > 1 && w.ends_with('.') => {
                let day = number(&w[..w.len() - 1], "Der Tag")?;
                (Some(day), &front[1..])
            }
            _ => (None, front),
        };
        if name.is_empty() {
            return Err(unknown());
        }
        let name = name.join(" ");
        let wanted = name_key(&name);
        let Some(section) = self.sections.iter().position(|s| s.key == wanted) else {
            return fail(format!(
                "`{}`: Einen Monat oder Zusatztag `{}` gibt es nicht.",
                shown(text),
                shown(&name)
            ));
        };
        self.check_year(year)?;
        match day {
            Some(day) => {
                let day = u32::try_from(day).map_err(|_| unknown())?;
                let n = self.day_number(Day { year, section, day })?;
                Ok((Precision::Day, n, n, year, section))
            }
            None => {
                let (first, last) = self.section_span(year, section)?;
                Ok((Precision::Month, first, last, year, section))
            }
        }
    }

    /// `span` widened by one unit to both sides, within the years of the calendar. A unit
    /// of a month reaches to the neighbouring month, extra days between count with it.
    fn widen(&self, span: &DateSpan, year: i64, section: usize) -> Result<(i64, i64), DateError> {
        let last_day = self.year_span(LAST_YEAR)?.1;
        Ok(match span.precision {
            Precision::Year => {
                let before = (year - 1).max(self.first_year);
                let after = (year + 1).min(LAST_YEAR);
                (self.year_span(before)?.0, self.year_span(after)?.1)
            }
            Precision::Month => {
                let count = self.sections.len();
                let (mut first, mut y, mut s) = (span.first, year, section);
                loop {
                    if s == 0 {
                        if y <= self.first_year {
                            break;
                        }
                        y -= 1;
                        s = count - 1;
                    } else {
                        s -= 1;
                    }
                    first -= i64::from(self.section_length(y, s));
                    if self.sections[s].month.is_some() {
                        break;
                    }
                }
                let (mut last, mut y, mut s) = (span.last, year, section);
                loop {
                    if s + 1 == count {
                        if y >= LAST_YEAR {
                            break;
                        }
                        y += 1;
                        s = 0;
                    } else {
                        s += 1;
                    }
                    last += i64::from(self.section_length(y, s));
                    if self.sections[s].month.is_some() {
                        break;
                    }
                }
                (first, last)
            }
            Precision::Day => ((span.first - 1).max(0), (span.last + 1).min(last_day)),
            Precision::Span => (span.first, span.last),
        })
    }
}
