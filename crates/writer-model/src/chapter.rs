//! Front matter of a chapter file.
//!
//! All fields are optional. Fields Writer does not know (`buch`, `status`, `date`, `tags`,
//! `typ`, `wortzahl` and the author's own) are passed over without a message, so that
//! existing chapters open unchanged.

use crate::book::{StoryTime, story_time};
use crate::diagnostic::{Diagnostic, Read, push};
use crate::yaml::{self, Fields};

/// What the front matter of a chapter says.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Chapter {
    /// `titel`.
    pub title: Option<String>,
    /// `kapitel`: number for display, as written (`4`, `4.5`, `Epilog`).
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
            return Read {
                value: Some(Chapter::default()),
                diagnostics,
            };
        }
    };
    let f = Fields::new(&map, line);
    let chapter = Chapter {
        title: f.text("titel", &mut d),
        number: f.text("kapitel", &mut d),
        stage: f.text("stand", &mut d).and_then(|s| stage(&f, &s, &mut d)),
        pov: f.text("pov", &mut d),
        story_time: story_time(&f, false, &mut d),
    };
    Read {
        value: Some(chapter),
        diagnostics: d,
    }
}

fn stage(f: &Fields<'_>, value: &str, d: &mut Vec<Diagnostic>) -> Option<ChapterStage> {
    if let Some((_, s)) = STAGES.iter().find(|(name, _)| *name == value.trim()) {
        return Some(*s);
    }
    let node = f.map.get("stand");
    let names: Vec<String> = STAGES.iter().map(|(name, _)| format!("`{name}`")).collect();
    push(
        d,
        Diagnostic::hint(
            node.map_or(f.line, |n| n.line),
            node.map(|n| n.column),
            Some("stand"),
            format!(
                "Unbekannter Stand `{}`, bekannt sind {}.",
                yaml::shown(value),
                names.join(", ")
            ),
        ),
    );
    None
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
            "---\ntitel: Die Wartenummer\nkapitel: 3\nstand: ueberarbeitet\npov: Ida Siegel\nerzaehlzeit:\n  beginn: 1203-04-02\n  ende: 1203-04-03\n---\n# Die Wartenummer\n",
        );
        assert!(read.diagnostics.is_empty(), "{:?}", read.diagnostics);
        assert_eq!(
            read.value,
            Some(Chapter {
                title: Some("Die Wartenummer".into()),
                number: Some("3".into()),
                stage: Some(ChapterStage::Revised),
                pov: Some("Ida Siegel".into()),
                story_time: StoryTime {
                    start: Some("1203-04-02".into()),
                    end: Some("1203-04-03".into())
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
    fn existing_style_reads_without_error() {
        let read = read_chapter(
            "---\ntags: [alpha, beta]\nstatus: aktiv\ndate: 2026-01-02\ntyp: vollständiges-kapitel\nbuch: V9\nkapitel: 4.5\nwortzahl: ca. 5.500\npov: Ida Siegel und Bruno Falz\nhinweis: \"Notiz: mit Doppelpunkt\"\n---\nText.\n",
        );
        assert!(read.diagnostics.is_empty(), "{:?}", read.diagnostics);
        let c = read.value.expect("chapter");
        assert_eq!(c.number.as_deref(), Some("4.5"));
        assert_eq!(c.pov.as_deref(), Some("Ida Siegel und Bruno Falz"));
        assert_eq!(c.stage, None);

        let read = read_chapter("---\nstatus: aktiv\nbuch: 1\nwortzahl: 4050\n---\nProlog.\n");
        assert!(read.diagnostics.is_empty());
        assert_eq!(read.value.expect("chapter").number, None);
    }

    #[test]
    fn unreadable_front_matter_keeps_chapter_open() {
        let read =
            read_chapter("---\nbuch: 1\nhinweis: Notiz: ohne Anführungszeichen\n---\nText.\n");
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
}
