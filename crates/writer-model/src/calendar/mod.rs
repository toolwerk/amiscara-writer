//! The calendar of a series: months, extra days, leap rule, week and holidays as the front
//! matter of a calendar file describes them, and the arithmetic of days in it.
//!
//! Every day has a day number, the days since the first day of the first year of the count.
//! A date that is not exact (a year, a month, `um`) is a span of day numbers, see
//! [`DateSpan`]. Years run from the first year of the count to [`LAST_YEAR`]; years before
//! the count and the conversion between counts are not covered. The form of the file is
//! described for authors in `docs/format.md`, section "Kalender".

mod date;

pub use date::{Anchors, DateSpan, Precision};

use std::fmt;

use crate::diagnostic::{Diagnostic, Read, push};
use crate::yaml::{self, Fields, Value, shown};

/// The last year Writer computes with.
pub const LAST_YEAR: i64 = 1_000_000;
/// Most months, and most blocks of extra days.
const MAX_SECTIONS: usize = 1_000;
/// Most days of a month or block of extra days.
const MAX_DAYS: u64 = 100_000;
/// Largest least common multiple of the divisors of the leap rule.
const MAX_CYCLE: i64 = 10_000;
/// Most days of a holiday.
const MAX_HOLIDAY_DAYS: u64 = 366;
/// Highest `nummer` of a weekday in a month.
const MAX_WEEK_NUMBER: u32 = 5;

const KEYS: &[&str] = &[
    "name",
    "zaehlung",
    "monate",
    "zusatztage",
    "schaltregel",
    "woche",
    "feiertage",
];
const HOLIDAY_KEYS: &[&str] = &[
    "name",
    "monat",
    "tag",
    "dauer",
    "wochentag",
    "nummer",
    "daten",
];
const LAST: &str = "letzter";

/// Why a date cannot be read or computed, in German for the author.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DateError(pub String);

impl fmt::Display for DateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for DateError {}

pub(crate) fn fail<T>(reason: impl Into<String>) -> Result<T, DateError> {
    Err(DateError(reason.into()))
}

/// A part of the year: a month or a block of extra days.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    pub name: String,
    /// Days outside leap years.
    pub days: u32,
    /// 1-based number of the month; `None` for extra days.
    pub month: Option<usize>,
    /// The name as dates are compared with it, see [`name_key`].
    key: String,
}

/// A name of a section with single blanks and in lower case.
fn name_key(name: &str) -> String {
    let words: Vec<&str> = name.split_whitespace().collect();
    words.join(" ").to_lowercase()
}

/// An exact day in its parts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Day {
    pub year: i64,
    /// Index into [`Calendar::sections`].
    pub section: usize,
    /// 1-based day in the section.
    pub day: u32,
}

/// A holiday in one year, from its first to its last day (both included).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Holiday {
    pub name: String,
    pub first: i64,
    pub last: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Weekday {
    name: String,
    also: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Week {
    days: Vec<Weekday>,
    /// Day number of the anchor and index of its weekday.
    anchor: i64,
    anchor_index: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Leap {
    /// `durch` and `schalt` in the order of the file; the last rule whose divisor divides
    /// the year decides.
    rules: Vec<(i64, bool)>,
    /// The section that gets the leap day at its end.
    section: usize,
    /// Least common multiple of the divisors: leap years repeat after it.
    cycle: i64,
    /// `prefix[k]`: leap years among `0..k` of a cycle.
    prefix: Vec<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Nth {
    Number(u32),
    Last,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Rule {
    /// `monat` and `tag`, `dauer` days long.
    Fixed { section: usize, day: Nth, days: u32 },
    /// `monat`, `wochentag` and `nummer`.
    Weekday {
        section: usize,
        weekday: usize,
        nth: Nth,
    },
    /// `daten`: day numbers.
    Dates(Vec<i64>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct HolidayRule {
    name: String,
    rule: Rule,
}

/// A calendar read by [`read_calendar`] or [`Calendar::gregorian`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Calendar {
    /// `name`.
    pub name: String,
    /// `zaehlung.kuerzel`, for example `n.A.`; empty if there is none.
    pub abbreviation: String,
    first_year: i64,
    sections: Vec<Section>,
    /// Length of a year that is no leap year.
    year_days: i64,
    leap: Option<Leap>,
    week: Option<Week>,
    holidays: Vec<HolidayRule>,
}

/// Reads the front matter of a calendar file.
///
/// `value` is `None` if the definition has an error; hints, for example about unknown
/// fields, keep it.
#[must_use]
pub fn read_calendar(markdown: &str) -> Read<Calendar> {
    let front = yaml::front_matter(markdown);
    if front.is_none()
        && let Some(reason) = yaml::no_front_matter_reason(markdown)
    {
        return Read {
            value: None,
            diagnostics: vec![Diagnostic::error(
                1,
                None,
                None,
                format!("Writer erkennt kein Front Matter mit dem Kalender. {reason}"),
            )],
        };
    }
    let (text, offset) = front.unwrap_or_default();
    let (map, line, mut d) = match yaml::document(&text, offset) {
        Ok(doc) => doc,
        Err(diagnostics) => {
            return Read {
                value: None,
                diagnostics,
            };
        }
    };
    let f = Fields::new(&map, line);
    let calendar = definition(&f, &mut d);
    let errors = d.iter().any(|x| x.severity == crate::Severity::Error);
    Read {
        value: calendar.filter(|_| !errors),
        diagnostics: d,
    }
}

fn error(f: &Fields<'_>, key: &str, message: impl Into<String>, d: &mut Vec<Diagnostic>) {
    let (line, column) = f.key_position(key);
    push(
        d,
        Diagnostic::error(line, column, Some(&f.path(key)), message),
    );
}

/// A mandatory whole number from `min` to `max`.
fn number(f: &Fields<'_>, key: &str, min: u64, max: u64, d: &mut Vec<Diagnostic>) -> Option<u64> {
    let Some(n) = f.count(key, d) else {
        f.missing(key, d);
        return None;
    };
    if (min..=max).contains(&n) {
        Some(n)
    } else {
        error(
            f,
            key,
            format!("Eine Zahl von {min} bis {max} erwartet, gefunden {n}."),
            d,
        );
        None
    }
}

/// A mandatory text, trimmed.
fn required_text(f: &Fields<'_>, key: &str, d: &mut Vec<Diagnostic>) -> Option<String> {
    let text = f.text(key, d).map(|t| t.trim().to_owned());
    if text.is_none() {
        f.missing(key, d);
    }
    text
}

/// A number from 1 to `max` or `letzter`.
fn nth(f: &Fields<'_>, key: &str, max: u32, d: &mut Vec<Diagnostic>) -> Option<Nth> {
    let Some(text) = f.text(key, d) else {
        f.missing(key, d);
        return None;
    };
    let text = text.trim();
    if text == LAST {
        return Some(Nth::Last);
    }
    match text.parse::<u32>() {
        Ok(n) if (1..=max).contains(&n) && text.bytes().all(|b| b.is_ascii_digit()) => {
            Some(Nth::Number(n))
        }
        _ => {
            error(
                f,
                key,
                format!(
                    "Eine Zahl von 1 bis {max} oder `{LAST}` erwartet, gefunden `{}`.",
                    shown(text)
                ),
                d,
            );
            None
        }
    }
}

/// Whether `key` is a list without elements.
fn empty_list(f: &Fields<'_>, key: &str) -> bool {
    matches!(f.map.get(key).map(|n| &n.value), Some(Value::List(l)) if l.is_empty())
}

fn gcd(a: i64, b: i64) -> i64 {
    if b == 0 { a } else { gcd(b, a % b) }
}

#[allow(clippy::too_many_lines)]
fn definition(f: &Fields<'_>, d: &mut Vec<Diagnostic>) -> Option<Calendar> {
    f.unknown(KEYS, d);
    let name = required_text(f, "name", d);

    let (abbreviation, first_year) = match f.table("zaehlung", d) {
        Some(z) => {
            z.unknown(&["kuerzel", "erstes_jahr"], d);
            let abbreviation = z
                .text("kuerzel", d)
                .map(|t| t.trim().to_owned())
                .unwrap_or_default();
            let first = if z.absent("erstes_jahr") {
                Some(1)
            } else {
                number(&z, "erstes_jahr", 1, LAST_YEAR as u64, d)
            };
            (abbreviation, first)
        }
        None => (String::new(), Some(1)),
    };

    let months = f.tables("monate", d);
    if f.absent("monate") {
        f.missing("monate", d);
    } else if empty_list(f, "monate") {
        error(f, "monate", "Mindestens ein Monat erwartet.", d);
    }
    if months.len() > MAX_SECTIONS {
        error(
            f,
            "monate",
            format!("Höchstens {MAX_SECTIONS} Monate erwartet."),
            d,
        );
        return None;
    }
    let months: Vec<_> = months
        .iter()
        .map(|m| {
            m.unknown(&["name", "tage"], d);
            let name = required_text(m, "name", d);
            let days = number(m, "tage", 1, MAX_DAYS, d);
            name.zip(days)
        })
        .collect();

    let extras = f.tables("zusatztage", d);
    if extras.len() > MAX_SECTIONS {
        error(
            f,
            "zusatztage",
            format!("Höchstens {MAX_SECTIONS} Blöcke mit Zusatztagen erwartet."),
            d,
        );
        return None;
    }
    let month_count = months.len().max(1) as u64;
    let extras: Vec<_> = extras
        .iter()
        .map(|x| {
            x.unknown(&["name", "nach_monat", "anzahl"], d);
            let name = required_text(x, "name", d);
            let after = number(x, "nach_monat", 1, month_count, d);
            let days = number(x, "anzahl", 1, MAX_DAYS, d);
            Some((name?, after?, days?))
        })
        .collect();

    let mut sections = Vec::new();
    let mut month_section = Vec::new();
    for (i, month) in months.iter().enumerate() {
        month_section.push(sections.len());
        if let Some((name, days)) = month {
            sections.push(Section {
                name: name.clone(),
                days: u32::try_from(*days).ok()?,
                month: Some(i + 1),
                key: name_key(name),
            });
        }
        for (name, _, days) in extras
            .iter()
            .flatten()
            .filter(|(_, after, _)| usize::try_from(*after).ok() == Some(i + 1))
        {
            sections.push(Section {
                name: name.clone(),
                days: u32::try_from(*days).ok()?,
                month: None,
                key: name_key(name),
            });
        }
    }

    let leap = leap_rule(f, months.len(), &month_section, d);

    if months.is_empty() || months.iter().any(Option::is_none) || extras.iter().any(Option::is_none)
    {
        return None;
    }
    let year_days = sections.iter().map(|s| i64::from(s.days)).sum();
    let mut calendar = Calendar {
        name: name.unwrap_or_default(),
        abbreviation,
        first_year: i64::try_from(first_year?).ok()?,
        sections,
        year_days,
        leap: leap?,
        week: None,
        holidays: Vec::new(),
    };
    calendar.week = week(f, &calendar, d);
    calendar.holidays = holidays(f, &calendar, &month_section, d);
    Some(calendar)
}

/// `schaltregel`; `Some(None)` without one, `None` on an error.
fn leap_rule(
    f: &Fields<'_>,
    months: usize,
    month_section: &[usize],
    d: &mut Vec<Diagnostic>,
) -> Option<Option<Leap>> {
    let Some(s) = f.table("schaltregel", d) else {
        return Some(None);
    };
    s.unknown(&["teilbar", "tag_am_ende_von_monat"], d);
    let month = number(&s, "tag_am_ende_von_monat", 1, months.max(1) as u64, d);
    let mut rules = Vec::new();
    let mut cycle: i64 = 1;
    let mut ok = true;
    for r in s.tables("teilbar", d) {
        r.unknown(&["durch", "schalt"], d);
        let by = number(&r, "durch", 1, MAX_CYCLE as u64, d);
        let leap = r.boolean("schalt", d);
        if leap.is_none() {
            r.missing("schalt", d);
        }
        let (Some(by), Some(leap)) = (by, leap) else {
            ok = false;
            continue;
        };
        let by = i64::try_from(by).ok()?;
        rules.push((by, leap));
        cycle = cycle / gcd(cycle, by) * by;
        if cycle > MAX_CYCLE {
            error(
                &s,
                "teilbar",
                format!("Das kleinste gemeinsame Vielfache der Teiler ist größer als {MAX_CYCLE}."),
                d,
            );
            return None;
        }
    }
    let section = *month_section.get(usize::try_from(month?).ok()? - 1)?;
    if !ok {
        return None;
    }
    let mut leap = Leap {
        rules,
        section,
        cycle,
        prefix: Vec::new(),
    };
    let mut count = 0;
    leap.prefix.push(0);
    for year in 0..cycle {
        count += i64::from(leap.decides(year));
        leap.prefix.push(count);
    }
    Some(Some(leap))
}

impl Leap {
    fn decides(&self, year: i64) -> bool {
        self.rules
            .iter()
            .rfind(|(by, _)| year.rem_euclid(*by) == 0)
            .is_some_and(|(_, leap)| *leap)
    }

    /// Leap years among `0..year`, `year` not below 0.
    fn before(&self, year: i64) -> i64 {
        let whole = year.div_euclid(self.cycle);
        let rest = usize::try_from(year.rem_euclid(self.cycle)).unwrap_or_default();
        whole * self.prefix.last().copied().unwrap_or_default()
            + self.prefix.get(rest).copied().unwrap_or_default()
    }
}

/// `woche`; `None` without one or on an error.
fn week(f: &Fields<'_>, calendar: &Calendar, d: &mut Vec<Diagnostic>) -> Option<Week> {
    let w = f.table("woche", d)?;
    w.unknown(&["tage", "anker"], d);
    let tables = w.tables("tage", d);
    if w.absent("tage") {
        w.missing("tage", d);
    } else if empty_list(&w, "tage") {
        error(&w, "tage", "Mindestens einen Wochentag erwartet.", d);
    } else if tables.len() > MAX_SECTIONS {
        error(
            &w,
            "tage",
            format!("Höchstens {MAX_SECTIONS} Wochentage erwartet."),
            d,
        );
        return None;
    }
    let days: Vec<_> = tables
        .iter()
        .map(|t| {
            t.unknown(&["name", "auch"], d);
            let name = required_text(t, "name", d)?;
            let also = t
                .list("auch", d)
                .into_iter()
                .map(|a| a.trim().to_owned())
                .collect();
            Some(Weekday { name, also })
        })
        .collect();
    let anchor = w.table("anker", d);
    if anchor.is_none() {
        w.missing("anker", d);
    }
    let anchor = anchor?;
    anchor.unknown(&["datum", "tag"], d);
    let date = required_text(&anchor, "datum", d);
    let day = required_text(&anchor, "tag", d);
    let days: Vec<Weekday> = days.into_iter().collect::<Option<_>>()?;
    if days.is_empty() {
        return None;
    }
    let (date, day) = (date?, day?);
    let anchor_day = match calendar.parse_date(&date, &Anchors::default()) {
        Ok(span) if span.precision == Precision::Day && !span.about => span.first,
        Ok(_) => {
            error(
                &anchor,
                "datum",
                "Ein genauer Tag erwartet, zum Beispiel `2026-01-01`.",
                d,
            );
            return None;
        }
        Err(e) => {
            error(&anchor, "datum", e.0, d);
            return None;
        }
    };
    let anchor_index = weekday_index(&days, &anchor, "tag", &day, d)?;
    Some(Week {
        days,
        anchor: anchor_day,
        anchor_index,
    })
}

/// The index of the weekday `name` (its `name` or one from `auch`) in `days`; else an
/// error at `key` of `f`.
fn weekday_index(
    days: &[Weekday],
    f: &Fields<'_>,
    key: &str,
    name: &str,
    d: &mut Vec<Diagnostic>,
) -> Option<usize> {
    let index = days
        .iter()
        .position(|w| w.name == name || w.also.iter().any(|a| a == name));
    if index.is_none() {
        error(
            f,
            key,
            format!(
                "Den Wochentag `{}` gibt es in `woche.tage` nicht.",
                shown(name)
            ),
            d,
        );
    }
    index
}

/// `feiertage`; those with an error are left out.
fn holidays(
    f: &Fields<'_>,
    calendar: &Calendar,
    month_section: &[usize],
    d: &mut Vec<Diagnostic>,
) -> Vec<HolidayRule> {
    let mut found = Vec::new();
    for h in f.tables("feiertage", d) {
        h.unknown(HOLIDAY_KEYS, d);
        let name = required_text(&h, "name", d);
        let rule = holiday_rule(&h, calendar, month_section, d);
        if let (Some(name), Some(rule)) = (name, rule) {
            found.push(HolidayRule { name, rule });
        }
    }
    found
}

fn holiday_rule(
    h: &Fields<'_>,
    calendar: &Calendar,
    month_section: &[usize],
    d: &mut Vec<Diagnostic>,
) -> Option<Rule> {
    let has = |key: &str| !h.absent(key);
    let surplus = |keys: &[&str], d: &mut Vec<Diagnostic>| {
        let extra: Vec<&str> = keys.iter().copied().filter(|k| has(k)).collect();
        for key in &extra {
            error(
                h,
                key,
                "Ein Feiertag hat genau eine Form: `monat` und `tag`, `monat`, `wochentag` und `nummer`, oder `daten`. Dieses Feld passt nicht dazu.",
                d,
            );
        }
        extra.is_empty()
    };
    if has("daten") {
        if !surplus(&["monat", "tag", "dauer", "wochentag", "nummer"], d) {
            return None;
        }
        let mut days = Vec::new();
        let mut ok = true;
        for text in h.list("daten", d) {
            match calendar.parse_date(&text, &Anchors::default()) {
                Ok(span) if span.precision == Precision::Day && !span.about => {
                    days.push(span.first);
                }
                Ok(_) => {
                    error(
                        h,
                        "daten",
                        format!(
                            "`{}` ist kein genauer Tag, erwartet etwa `2026-04-05`.",
                            shown(&text)
                        ),
                        d,
                    );
                    ok = false;
                }
                Err(e) => {
                    error(h, "daten", e.0, d);
                    ok = false;
                }
            }
        }
        return ok.then_some(Rule::Dates(days));
    }
    let month = number(h, "monat", 1, month_section.len().max(1) as u64, d);
    let section = month
        .and_then(|m| usize::try_from(m).ok())
        .and_then(|m| month_section.get(m - 1).copied());
    if has("wochentag") {
        if !surplus(&["tag", "dauer"], d) {
            return None;
        }
        let nth = nth(h, "nummer", MAX_WEEK_NUMBER, d);
        let weekday = required_text(h, "wochentag", d)?;
        let Some(week) = &calendar.week else {
            error(
                h,
                "wochentag",
                "Ein Feiertag nach Wochentag braucht eine Woche unter `woche`.",
                d,
            );
            return None;
        };
        let index = weekday_index(&week.days, h, "wochentag", &weekday, d)?;
        return Some(Rule::Weekday {
            section: section?,
            weekday: index,
            nth: nth?,
        });
    }
    if !surplus(&["nummer"], d) {
        return None;
    }
    let section = section?;
    let longest = calendar.sections[section].days
        + u32::from(calendar.leap.as_ref().is_some_and(|l| l.section == section));
    let day = nth(h, "tag", longest, d);
    let days = if has("dauer") {
        number(h, "dauer", 1, MAX_HOLIDAY_DAYS, d)
    } else {
        Some(1)
    };
    Some(Rule::Fixed {
        section,
        day: day?,
        days: u32::try_from(days?).ok()?,
    })
}

impl Calendar {
    /// The Gregorian calendar, used if `reihe.yml` names no calendar.
    ///
    /// # Panics
    ///
    /// Never: the definition is part of the crate and tested.
    #[must_use]
    pub fn gregorian() -> Calendar {
        read_calendar(include_str!("gregorian.md"))
            .value
            .unwrap_or_else(|| panic!("the Gregorian calendar of the crate is valid"))
    }

    /// The months and blocks of extra days in the order of the year.
    #[must_use]
    pub fn sections(&self) -> &[Section] {
        &self.sections
    }

    /// `zaehlung.erstes_jahr`.
    #[must_use]
    pub fn first_year(&self) -> i64 {
        self.first_year
    }

    #[must_use]
    pub fn is_leap_year(&self, year: i64) -> bool {
        self.leap.as_ref().is_some_and(|l| l.decides(year))
    }

    #[must_use]
    pub fn year_length(&self, year: i64) -> i64 {
        self.year_days + i64::from(self.is_leap_year(year))
    }

    /// The section that gets the leap day; `None` without a leap rule.
    #[must_use]
    pub fn leap_section(&self) -> Option<&Section> {
        self.sections.get(self.leap.as_ref()?.section)
    }

    /// Days of `section` in `year`.
    fn section_length(&self, year: i64, section: usize) -> u32 {
        let base = self.sections.get(section).map_or(0, |s| s.days);
        match &self.leap {
            Some(l) if l.section == section && l.decides(year) => base + 1,
            _ => base,
        }
    }

    /// Days before the first day of `year`, for a year from the first year on.
    fn days_before(&self, year: i64) -> i64 {
        let years = year - self.first_year;
        let leaps = self
            .leap
            .as_ref()
            .map_or(0, |l| l.before(year) - l.before(self.first_year));
        years * self.year_days + leaps
    }

    /// The day number of the last day of [`LAST_YEAR`].
    fn last_day(&self) -> i64 {
        self.days_before(LAST_YEAR + 1) - 1
    }

    pub(crate) fn check_year(&self, year: i64) -> Result<(), DateError> {
        if year < self.first_year {
            return fail(format!(
                "Das Jahr {year} liegt vor dem ersten Jahr der Zählung, {}.",
                self.year_text(self.first_year)
            ));
        }
        if year > LAST_YEAR {
            return fail(format!(
                "Das Jahr {year} liegt nach {LAST_YEAR}, so weit rechnet Writer nicht."
            ));
        }
        Ok(())
    }

    /// A year as text, with the abbreviation of the count if the calendar has one.
    #[must_use]
    pub fn year_label(&self, year: i64) -> String {
        self.year_text(year)
    }

    fn year_text(&self, year: i64) -> String {
        if self.abbreviation.is_empty() {
            year.to_string()
        } else {
            format!("{year} {}", self.abbreviation)
        }
    }

    /// The day number of `day`.
    ///
    /// # Errors
    ///
    /// If the year is out of range or the day is not in the section.
    pub fn day_number(&self, day: Day) -> Result<i64, DateError> {
        self.check_year(day.year)?;
        let Some(section) = self.sections.get(day.section) else {
            return fail("Diesen Monat gibt es nicht.");
        };
        let length = self.section_length(day.year, day.section);
        if day.day == 0 || day.day > length {
            return fail(format!(
                "Den {}. {} {} gibt es nicht, {} hat in diesem Jahr {length} Tage.",
                day.day,
                section.name,
                self.year_text(day.year),
                section.name
            ));
        }
        let before: i64 = (0..day.section)
            .map(|s| i64::from(self.section_length(day.year, s)))
            .sum();
        Ok(self.days_before(day.year) + before + i64::from(day.day) - 1)
    }

    /// The day of a day number.
    ///
    /// # Errors
    ///
    /// If the day number lies before the first or after the last year.
    pub fn day(&self, number: i64) -> Result<Day, DateError> {
        if number < 0 || number > self.last_day() {
            return fail(format!(
                "Der Tag {number} liegt außerhalb der Jahre {} bis {LAST_YEAR}.",
                self.first_year
            ));
        }
        // The last year whose first day is not after `number`.
        let (mut low, mut high) = (self.first_year, LAST_YEAR);
        while low < high {
            let middle = low + (high - low + 1) / 2;
            if self.days_before(middle) <= number {
                low = middle;
            } else {
                high = middle - 1;
            }
        }
        let mut rest = number - self.days_before(low);
        for section in 0..self.sections.len() {
            let length = i64::from(self.section_length(low, section));
            if rest < length {
                return Ok(Day {
                    year: low,
                    section,
                    day: u32::try_from(rest + 1).unwrap_or_default(),
                });
            }
            rest -= length;
        }
        fail(format!("Der Tag {number} liegt außerhalb des Kalenders."))
    }

    /// First and last day number of `year`.
    pub(crate) fn year_span(&self, year: i64) -> Result<(i64, i64), DateError> {
        self.check_year(year)?;
        let first = self.days_before(year);
        Ok((first, first + self.year_length(year) - 1))
    }

    /// First and last day number of `section` in `year`.
    pub(crate) fn section_span(&self, year: i64, section: usize) -> Result<(i64, i64), DateError> {
        let first = self.day_number(Day {
            year,
            section,
            day: 1,
        })?;
        Ok((
            first,
            first + i64::from(self.section_length(year, section)) - 1,
        ))
    }

    /// The name of the weekday; `None` without a week or outside the calendar.
    #[must_use]
    pub fn weekday(&self, number: i64) -> Option<&str> {
        let week = self.week.as_ref()?;
        if number < 0 || number > self.last_day() {
            return None;
        }
        let index = self.weekday_index(week, number);
        week.days.get(index).map(|w| w.name.as_str())
    }

    /// The number of days of a week; `None` without a week.
    #[must_use]
    pub fn week_length(&self) -> Option<i64> {
        let week = self.week.as_ref()?;
        i64::try_from(week.days.len()).ok()
    }

    fn weekday_index(&self, week: &Week, number: i64) -> usize {
        let n = week.days.len() as i64;
        let index = (number - week.anchor + week.anchor_index as i64).rem_euclid(n);
        usize::try_from(index).unwrap_or_default()
    }

    /// The holidays of `year` in the order of the file. A holiday by weekday whose day
    /// does not exist in the year is left out, as is a day of `daten` in another year.
    ///
    /// # Errors
    ///
    /// If the year is out of range.
    pub fn holidays(&self, year: i64) -> Result<Vec<Holiday>, DateError> {
        self.check_year(year)?;
        let mut found = Vec::new();
        for h in &self.holidays {
            let mut add = |first: i64, last: i64| {
                found.push(Holiday {
                    name: h.name.clone(),
                    first,
                    last,
                });
            };
            match &h.rule {
                Rule::Fixed { section, day, days } => {
                    let length = self.section_length(year, *section);
                    let day = match *day {
                        Nth::Last => length,
                        Nth::Number(n) if n <= length => n,
                        // A leap day in another year.
                        Nth::Number(_) => continue,
                    };
                    let first = self.day_number(Day {
                        year,
                        section: *section,
                        day,
                    })?;
                    // A holiday past the last day of the calendar ends on it.
                    add(first, (first + i64::from(*days) - 1).min(self.last_day()));
                }
                Rule::Weekday {
                    section,
                    weekday,
                    nth,
                } => {
                    let Some(week) = &self.week else { continue };
                    let (start, end) = self.section_span(year, *section)?;
                    let n = week.days.len() as i64;
                    let day = match nth {
                        Nth::Number(k) => {
                            let to = (*weekday as i64 - self.weekday_index(week, start) as i64)
                                .rem_euclid(n);
                            start + to + (i64::from(*k) - 1) * n
                        }
                        Nth::Last => {
                            let back = (self.weekday_index(week, end) as i64 - *weekday as i64)
                                .rem_euclid(n);
                            end - back
                        }
                    };
                    if (start..=end).contains(&day) {
                        add(day, day);
                    }
                }
                Rule::Dates(days) => {
                    let (start, end) = self.year_span(year)?;
                    for &day in days.iter().filter(|&&day| (start..=end).contains(&day)) {
                        add(day, day);
                    }
                }
            }
        }
        Ok(found)
    }

    /// The birthday of someone born on `birth` in `year`: the same day; a leap day counts
    /// on the day after it outside leap years.
    fn anniversary(&self, birth: Day, year: i64) -> (usize, u32) {
        if birth.day > self.section_length(year, birth.section) {
            (birth.section + 1, 1)
        } else {
            (birth.section, birth.day)
        }
    }

    /// Age in whole years on the day `on` of someone born on the day `birth`; it rises on
    /// the birthday.
    ///
    /// # Errors
    ///
    /// If `on` lies before `birth` or a day is outside the calendar.
    pub fn age(&self, birth: i64, on: i64) -> Result<i64, DateError> {
        if on < birth {
            return fail(format!(
                "Der Stichtag {} liegt vor der Geburt am {}.",
                self.format(on),
                self.format(birth)
            ));
        }
        let b = self.day(birth)?;
        let o = self.day(on)?;
        let mut years = o.year - b.year;
        if (o.section, o.day) < self.anniversary(b, o.year) {
            years -= 1;
        }
        Ok(years)
    }

    /// Smallest and largest age at `on` of someone born in `birth`. If both overlap, the
    /// smallest age is 0.
    ///
    /// # Errors
    ///
    /// If `on` lies wholly before `birth`.
    pub fn age_span(&self, birth: &DateSpan, on: &DateSpan) -> Result<(i64, i64), DateError> {
        let max = self.age(birth.first, on.last)?;
        let min = if on.first < birth.last {
            0
        } else {
            self.age(birth.last, on.first)?
        };
        Ok((min, max))
    }

    /// The same day `years` years earlier, cut to the last day of a shorter section.
    fn years_back(&self, number: i64, years: i64) -> Result<i64, DateError> {
        let day = self.day(number)?;
        let year = day.year - years;
        self.check_year(year)?;
        self.day_number(Day {
            year,
            day: day.day.min(self.section_length(year, day.section)),
            ..day
        })
    }

    /// The days on which someone may be born who is `age` years old in `on`, from the first
    /// day of the calendar on.
    ///
    /// # Errors
    ///
    /// If the age is out of range or every possible birth lies before the first year.
    pub fn birth_from_age(&self, age: i64, on: &DateSpan) -> Result<DateSpan, DateError> {
        if !(0..=LAST_YEAR).contains(&age) {
            return fail(format!("Ein Alter von 0 bis {LAST_YEAR} erwartet."));
        }
        let last = self.years_back(on.last, age)?;
        // The earliest birth may lie before the first year, the latest does not.
        let first = self.years_back(on.first, age + 1).map_or(0, |n| n + 1);
        Ok(DateSpan {
            first,
            last,
            precision: Precision::Span,
            about: false,
            anchor: None,
        })
    }

    /// Days from `a` to `b` as smallest and largest value; `(0, 0)` for the same anchor.
    #[must_use]
    pub fn distance(&self, a: &DateSpan, b: &DateSpan) -> (i64, i64) {
        if a.same_anchor(b) {
            return (0, 0);
        }
        (b.first - a.last, b.last - a.first)
    }

    /// A day as text, for example `7. Mai 1991`; outside the calendar the reason.
    #[must_use]
    pub fn format(&self, number: i64) -> String {
        match self.day(number) {
            Ok(day) => format!(
                "{}. {} {}",
                day.day,
                self.sections[day.section].name,
                self.year_text(day.year)
            ),
            Err(e) => e.0,
        }
    }
}

#[cfg(test)]
mod tests;
