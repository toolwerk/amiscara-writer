//! Front matter of a chapter file.
//!
//! All fields are optional. Fields Writer does not know (`buch`, `status`, `date`, `tags`,
//! `typ`, `wortzahl` and the author's own) are passed over without a message, so that
//! existing chapters open unchanged.

use crate::book::{StoryTime, story_time};
use crate::diagnostic::Read;
use crate::yaml::{self, Fields};

/// The fields of a chapter: those [`read_chapter`] reads, then those it knows from existing
/// chapters and passes over.
pub(crate) const FIELDS: [&str; 11] = [
    "titel",
    "kapitel",
    "stand",
    "pov",
    "erzaehlzeit",
    "buch",
    "status",
    "date",
    "tags",
    "typ",
    "wortzahl",
];

/// What the front matter of a chapter says.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Chapter {
    /// `titel`.
    pub title: Option<String>,
    /// `kapitel`: number for display, as written (`4`, `9.5`, `Epilog`).
    pub number: Option<String>,
    /// `stand`.
    pub stage: Option<ChapterStage>,
    /// `pov`: point of view, as written.
    pub pov: Option<String>,
    /// `erzaehlzeit`.
    pub story_time: StoryTime,
}

/// How far a chapter is. The field is `stand`, because `status` means something else in
/// existing chapters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChapterStage {
    /// `skizze`
    Sketch,
    /// `rohfassung`
    Draft,
    /// `ueberarbeitet`
    Revised,
    /// `final`
    Final,
}

const STAGES: &[(&str, ChapterStage)] = &[
    ("skizze", ChapterStage::Sketch),
    ("rohfassung", ChapterStage::Draft),
    ("ueberarbeitet", ChapterStage::Revised),
    ("final", ChapterStage::Final),
];

/// Reads the front matter of a chapter. The value is always there: without front matter
/// or with one that cannot be read it is an empty chapter, so that the chapter stays open.
#[must_use]
pub fn read_chapter(markdown: &str) -> Read<Chapter> {
    let Some((text, offset)) = yaml::front_matter(markdown) else {
        return Read {
            value: Some(Chapter::default()),
            diagnostics: Vec::new(),
        };
    };
    let (map, line, mut d) = match yaml::document(&text, offset) {
        Ok(doc) => doc,
        Err(diagnostics) => {
            // A YAML error in the line of `erzaehlzeit` names that field: there is a
            // story time, and it must not count as missing.
            let malformed = diagnostics
                .iter()
                .filter_map(|d| d.field.as_deref())
                .any(|f| f == "erzaehlzeit" || f.starts_with("erzaehlzeit."));
            return Read {
                value: Some(Chapter {
                    story_time: StoryTime {
                        malformed,
                        ..StoryTime::default()
                    },
                    ..Chapter::default()
                }),
                diagnostics,
            };
        }
    };
    let f = Fields::new(&map, line);
    let chapter = Chapter {
        title: f.text("titel", &mut d),
        number: f.text("kapitel", &mut d),
        stage: f
            .choice("stand", STAGES, "Das Feld bleibt leer.", &mut d)
            .and_then(Result::ok),
        pov: f.text("pov", &mut d),
        story_time: story_time(&f, false, &mut d),
    };
    Read {
        value: Some(chapter),
        diagnostics: d,
    }
}

#[cfg(test)]
mod tests {
    use super::{Chapter, ChapterStage, read_chapter};
    use crate::book::StoryTime;
    use crate::diagnostic::Severity;
    use crate::yaml::UNREADABLE;

    #[test]
    fn all_fields() {
        let read = read_chapter(
            "---\ntitel: Die Flutmarke\nkapitel: 3\nstand: ueberarbeitet\npov: Merle Fanholt\nerzaehlzeit:\n  beginn: 1488-04-02\n  ende: 1488-04-03\n---\n# Die Flutmarke\n",
        );
        assert!(read.diagnostics.is_empty(), "{:?}", read.diagnostics);
        assert_eq!(
            read.value,
            Some(Chapter {
                title: Some("Die Flutmarke".into()),
                number: Some("3".into()),
                stage: Some(ChapterStage::Revised),
                pov: Some("Merle Fanholt".into()),
                story_time: StoryTime {
                    start: Some("1488-04-02".into()),
                    end: Some("1488-04-03".into()),
                    malformed: false,
                },
            })
        );
    }

    #[test]
    fn every_stage() {
        for (text, stage) in [
            ("skizze", ChapterStage::Sketch),
            ("rohfassung", ChapterStage::Draft),
            ("ueberarbeitet", ChapterStage::Revised),
            ("final", ChapterStage::Final),
        ] {
            let read = read_chapter(&format!("---\nstand: {text}\n---\n"));
            assert!(read.diagnostics.is_empty());
            assert_eq!(read.value.expect("chapter").stage, Some(stage));
        }
    }

    #[test]
    fn without_front_matter_empty_and_no_message() {
        let read = read_chapter("# Kapitel\n\nText.\n");
        assert_eq!(read.value, Some(Chapter::default()));
        assert!(read.diagnostics.is_empty());
        let read = read_chapter("---\n---\nText.\n");
        assert_eq!(read.value, Some(Chapter::default()));
        assert!(read.diagnostics.is_empty());
    }

    #[test]
    fn blanks_behind_the_closing_line_change_nothing() {
        for closing in ["--- ", "---\t", "--- \t  "] {
            for end in ["\n", "\r\n"] {
                // The rule further down must not end the front matter.
                let text = [
                    "---",
                    "titel: Flut",
                    closing,
                    "Text: [",
                    "",
                    "---",
                    "Ende.",
                    "",
                ]
                .join(end);
                let read = read_chapter(&text);
                assert!(read.diagnostics.is_empty(), "{:?}", read.diagnostics);
                let title = read.value.expect("chapter").title;
                assert_eq!(title.as_deref(), Some("Flut"), "{text:?}");
            }
        }
    }

    #[test]
    fn existing_style_reads_without_error() {
        let read = read_chapter(
            "---\ntags: [gischt, brandung]\nstatus: zwischenhalt\ndate: 2031-09-14\ntyp: langes-kapitel\nbuch: Q4\nkapitel: 9.5\nwortzahl: ca. 3.750\npov: Merle Fanholt und Oskar Lindquist\nrandnotiz: \"Vermerk am Rand: mit Doppelpunkt\"\n---\nText.\n",
        );
        assert!(read.diagnostics.is_empty(), "{:?}", read.diagnostics);
        let c = read.value.expect("chapter");
        assert_eq!(c.number.as_deref(), Some("9.5"));
        assert_eq!(c.pov.as_deref(), Some("Merle Fanholt und Oskar Lindquist"));
        assert_eq!(c.stage, None);

        let read =
            read_chapter("---\nstatus: zwischenhalt\nbuch: 1\nwortzahl: 6370\n---\nFlutbeginn.\n");
        assert!(read.diagnostics.is_empty());
        assert_eq!(read.value.expect("chapter").number, None);
    }

    #[test]
    fn unreadable_front_matter_keeps_chapter_open() {
        let read = read_chapter(
            "---\nbuch: 1\nrandnotiz: Kielwasser: ohne Anführungszeichen\n---\nText.\n",
        );
        assert_eq!(read.value, Some(Chapter::default()));
        assert_eq!(read.diagnostics.len(), 1);
        let d = &read.diagnostics[0];
        assert_eq!(d.severity, Severity::Error);
        // Line 2 of the YAML is line 3 of the file.
        assert_eq!(d.line, 3);
        assert!(d.message.starts_with(UNREADABLE));

        let read = read_chapter("---\n- a\n---\n");
        assert_eq!(read.value, Some(Chapter::default()));
        assert_eq!(read.diagnostics[0].line, 2);
    }

    #[test]
    fn wrong_types_and_unknown_stage() {
        let read = read_chapter("---\ntitel: [a, b]\nstand: fertig\nkapitel: 2\n---\n");
        let c = read.value.as_ref().expect("chapter");
        assert_eq!(c.title, None);
        assert_eq!(c.stage, None);
        assert_eq!(c.number.as_deref(), Some("2"));
        let kinds: Vec<_> = read
            .diagnostics
            .iter()
            .map(|d| (d.severity, d.line, d.field.clone()))
            .collect();
        assert_eq!(
            kinds,
            vec![
                (Severity::Error, 2, Some("titel".into())),
                (Severity::Hint, 3, Some("stand".into()))
            ]
        );
    }

    #[test]
    fn long_stage_is_cut_in_message() {
        let value = "k".repeat(60);
        let read = read_chapter(&format!("---\nstand: {value}\n---\n"));
        assert_eq!(read.value.expect("chapter").stage, None);
        assert_eq!(read.diagnostics.len(), 1);
        let d = &read.diagnostics[0];
        assert_eq!((d.severity, d.line), (Severity::Hint, 2));
        assert!(
            d.message.contains(&format!("`{}…`", "k".repeat(40))),
            "{}",
            d.message
        );
    }
}
