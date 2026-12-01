//! The fixed form of every kind of entry: its fields in order and the named sections of
//! its text.
//!
//! The field `typ` is not part of a form, the kind comes from the folder.

use crate::entry::{EntryKind, STAGE_NAMES};

/// The form of one kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Form {
    /// The fields in the order of the form.
    pub fields: &'static [FormField],
    /// Names of the sections `## Name` the text under the front matter may have.
    pub sections: &'static [&'static str],
}

/// A field of the front matter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FormField {
    /// Key in the front matter.
    pub key: &'static str,
    /// Label for the author, in German.
    pub label: &'static str,
    pub value: ValueKind,
    pub need: Need,
}

/// The kind of value a field holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValueKind {
    Text,
    /// A date in the calendar of the series, kept as text.
    Date,
    /// The name of another entry.
    Reference,
    /// A list of texts.
    List,
    /// A list of names of other entries.
    References,
    /// One of the given values.
    Choice(&'static [&'static str]),
    /// `true` or `false`.
    Flag,
}

/// Whether a field has to be filled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Need {
    /// Without it the entry is not loaded.
    Mandatory,
    /// A missing one is a gap.
    Recommended,
    Optional,
}

const fn field(key: &'static str, label: &'static str, value: ValueKind, need: Need) -> FormField {
    FormField {
        key,
        label,
        value,
        need,
    }
}

const fn optional(key: &'static str, label: &'static str, value: ValueKind) -> FormField {
    field(key, label, value, Need::Optional)
}

const fn recommended(key: &'static str, label: &'static str, value: ValueKind) -> FormField {
    field(key, label, value, Need::Recommended)
}

/// The fields of a kind between the fields all kinds share.
macro_rules! fields {
    ($($own:expr),* $(,)?) => {
        &[
            field("name", "Name", ValueKind::Text, Need::Mandatory),
            optional("aliase", "Aliase", ValueKind::List),
            $($own,)*
            optional("stand", "Stand", ValueKind::Choice(&STAGE_NAMES)),
            optional("quelle", "Quelle", ValueKind::List),
            optional("kategorie", "Kategorie", ValueKind::Text),
            optional("modul", "Modul", ValueKind::Text),
            optional("typ_pruefen", "Typ prüfen", ValueKind::Flag),
        ]
    };
}

const FIGURE: &[FormField] = fields![
    optional("rolle", "Rolle", ValueKind::Text),
    recommended("art", "Art", ValueKind::Text),
    recommended("beruf", "Beruf", ValueKind::Text),
    optional("wohnort", "Wohnort", ValueKind::Reference),
    optional("herkunft", "Herkunft", ValueKind::Reference),
    optional("geburtsname", "Geburtsname", ValueKind::Text),
    recommended("geburt", "Geburt", ValueKind::Date),
    optional("tod", "Tod", ValueKind::Date),
    optional("alter_angabe", "Altersangabe", ValueKind::Text),
];

const PLACE: &[FormField] = fields![
    recommended("art", "Art", ValueKind::Text),
    optional("liegt_in", "Liegt in", ValueKind::Reference),
];

const ITEM: &[FormField] = fields![recommended("art", "Art", ValueKind::Text)];

const GROUP: &[FormField] = fields![optional("sitz", "Sitz", ValueKind::Reference)];

const EVENT: &[FormField] = fields![
    recommended("datum", "Datum", ValueKind::Date),
    optional("ende", "Ende", ValueKind::Date),
    optional("ort", "Ort", ValueKind::Reference),
    optional("beteiligte", "Beteiligte", ValueKind::References),
];

const RULE: &[FormField] = fields![optional("gilt_ab", "Gilt ab", ValueKind::Date)];

/// Terms and threads have no fields of their own.
const SHARED_ONLY: &[FormField] = fields![];

const FIGURE_SECTIONS: &[&str] = &["Aussehen", "Stimme", "Eigenarten", "Verlauf"];
const SECTIONS: &[&str] = &["Verlauf"];

impl EntryKind {
    /// The form of the kind.
    #[must_use]
    pub fn form(self) -> Form {
        let (fields, sections) = match self {
            EntryKind::Figure => (FIGURE, FIGURE_SECTIONS),
            EntryKind::Place => (PLACE, SECTIONS),
            EntryKind::Item => (ITEM, SECTIONS),
            EntryKind::Group => (GROUP, SECTIONS),
            EntryKind::Event => (EVENT, SECTIONS),
            EntryKind::Rule => (RULE, SECTIONS),
            EntryKind::Term | EntryKind::Thread => (SHARED_ONLY, SECTIONS),
        };
        Form { fields, sections }
    }
}

#[cfg(test)]
mod tests {
    use super::{Need, ValueKind};
    use crate::diagnostic::Severity;
    use crate::entry::{EntryKind, read_entry};

    #[test]
    fn fields_in_fixed_order() {
        let own = |kind| -> &[&str] {
            match kind {
                EntryKind::Figure => &[
                    "rolle",
                    "art",
                    "beruf",
                    "wohnort",
                    "herkunft",
                    "geburtsname",
                    "geburt",
                    "tod",
                    "alter_angabe",
                ],
                EntryKind::Place => &["art", "liegt_in"],
                EntryKind::Item => &["art"],
                EntryKind::Group => &["sitz"],
                EntryKind::Event => &["datum", "ende", "ort", "beteiligte"],
                EntryKind::Rule => &["gilt_ab"],
                EntryKind::Term | EntryKind::Thread => &[],
            }
        };
        for kind in EntryKind::ALL {
            let mut expected = vec!["name", "aliase"];
            expected.extend(own(kind));
            expected.extend(["stand", "quelle", "kategorie", "modul", "typ_pruefen"]);
            let keys: Vec<_> = kind.form().fields.iter().map(|f| f.key).collect();
            assert_eq!(keys, expected, "{kind:?}");
            assert!(
                kind.form().fields.iter().all(|f| !f.label.is_empty()),
                "{kind:?}"
            );
        }
    }

    #[test]
    fn only_the_name_is_mandatory() {
        for kind in EntryKind::ALL {
            let mandatory: Vec<_> = kind
                .form()
                .fields
                .iter()
                .filter(|f| f.need == Need::Mandatory)
                .map(|f| f.key)
                .collect();
            assert_eq!(mandatory, ["name"], "{kind:?}");
            let read = read_entry(kind, "x", "---\nname: N\n---\n");
            assert!(read.value.is_some(), "{kind:?}");
            assert!(!read.has_errors(), "{kind:?}");
        }
    }

    #[test]
    fn every_field_of_a_form_is_read() {
        for kind in EntryKind::ALL {
            let bare = read_entry(kind, "x", "---\nname: N\n---\n").value;
            for field in kind.form().fields.iter().filter(|f| f.key != "name") {
                let value = match field.value {
                    ValueKind::Text => "Wert",
                    ValueKind::Date => "1488-04-01",
                    ValueKind::Reference => "Mole",
                    ValueKind::List | ValueKind::References => "[Mole, Kai]",
                    ValueKind::Choice(options) => options[0],
                    ValueKind::Flag => "true",
                };
                let text = format!("---\nname: N\n{}: {value}\n---\n", field.key);
                let read = read_entry(kind, "x", &text);
                assert!(!read.has_errors(), "{kind:?} {}", field.key);
                assert!(read.value.is_some(), "{kind:?} {}", field.key);
                assert_ne!(read.value, bare, "{kind:?} {}", field.key);
            }
        }
    }

    #[test]
    fn choices_of_the_stage_are_all_known() {
        for kind in EntryKind::ALL {
            let stage = kind.form().fields.iter().find(|f| f.key == "stand");
            let Some(ValueKind::Choice(options)) = stage.map(|f| f.value) else {
                panic!("{kind:?}: `stand` ist keine Auswahl");
            };
            assert_eq!(options, ["entwurf", "importiert", "fertig"]);
            for option in options {
                let text = format!("---\nname: N\nstand: {option}\n---\n");
                let read = read_entry(kind, "x", &text);
                assert!(read.value.expect("entry").stage.is_some());
            }
        }
    }

    #[test]
    fn a_missing_recommended_field_is_a_gap() {
        let recommended = |kind| -> &[&str] {
            match kind {
                EntryKind::Figure => &["art", "beruf", "geburt"],
                EntryKind::Place | EntryKind::Item => &["art"],
                EntryKind::Event => &["datum"],
                EntryKind::Group | EntryKind::Term | EntryKind::Rule | EntryKind::Thread => &[],
            }
        };
        for kind in EntryKind::ALL {
            let expected = recommended(kind);
            let marked: Vec<_> = kind
                .form()
                .fields
                .iter()
                .filter(|f| f.need == Need::Recommended)
                .map(|f| f.key)
                .collect();
            assert_eq!(marked, expected, "{kind:?}");

            // Nothing there: a gap per field at the first line of the front matter.
            let read = read_entry(kind, "x", "---\nname: N\n---\n");
            let gaps: Vec<_> = read
                .diagnostics
                .iter()
                .map(|d| (d.severity, d.line, d.field.as_deref()))
                .collect();
            let wanted: Vec<_> = expected
                .iter()
                .map(|key| (Severity::Hint, 2, Some(*key)))
                .collect();
            assert_eq!(gaps, wanted, "{kind:?}");
            assert!(
                read.diagnostics
                    .iter()
                    .all(|d| d.message.starts_with("Lücke")),
                "{kind:?}"
            );

            // An empty field: the gap names its line.
            for key in expected {
                let text = format!("---\nname: N\nkategorie: K\n{key}:\n---\n");
                let read = read_entry(kind, "x", &text);
                let gap = read
                    .diagnostics
                    .iter()
                    .find(|d| d.field.as_deref() == Some(*key))
                    .expect("gap");
                assert_eq!((gap.line, gap.column), (4, Some(1)), "{kind:?} {key}");
                assert!(gap.message.starts_with("Lücke"), "{kind:?} {key}");
            }
        }
    }

    #[test]
    fn sections_of_the_kinds() {
        for kind in EntryKind::ALL {
            let expected: &[&str] = if kind == EntryKind::Figure {
                &["Aussehen", "Stimme", "Eigenarten", "Verlauf"]
            } else {
                &["Verlauf"]
            };
            assert_eq!(kind.form().sections, expected, "{kind:?}");
        }
    }
}
