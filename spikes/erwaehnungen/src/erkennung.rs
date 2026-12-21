//! Recognition of entries in the text, in four cumulative stages.
//!
//! - S0: name or alias exactly.
//! - S1: plus the endings `s`, `es`, `n`, `en`, `e` and `'` on the last word.
//! - S2: plus single parts of the names of figures (first name, family name).
//! - S3: plus compounds and derivations: a name of at least four letters at the start or
//!   the end of a longer word.
//!
//! All stages respect upper and lower case. The candidates for the comparison list use
//! S3 without regard to case and keep every match at a position, so every hit of every
//! stage is a candidate.

use std::collections::HashMap;

use writer_model::EntryKind;

use crate::text::{Token, words};

/// Endings that S1 accepts after a name.
pub const ENDINGS: [&str; 6] = ["s", "es", "n", "en", "e", "'"];

/// Shortest name, in characters, that S3 looks for inside longer words.
pub const MIN_COMPOUND: usize = 4;

const PARTICLES: [&str; 9] = ["von", "vom", "zu", "zur", "zum", "van", "de", "der", "und"];
const ARTICLES: [&str; 3] = ["Der ", "Die ", "Das "];

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Stufe {
    S0,
    S1,
    S2,
    S3,
}

impl Stufe {
    pub const ALL: [Stufe; 4] = [Stufe::S0, Stufe::S1, Stufe::S2, Stufe::S3];

    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Stufe::S0 => "S0",
            Stufe::S1 => "S1",
            Stufe::S2 => "S2",
            Stufe::S3 => "S3",
        }
    }
}

/// How a match was found; the order is the order of the stages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Art {
    Genau,
    Endung,
    Teil,
    Zusammensetzung,
}

impl Art {
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Art::Genau => "genau",
            Art::Endung => "endung",
            Art::Teil => "teil",
            Art::Zusammensetzung => "zusammensetzung",
        }
    }
}

/// An entry of the almanac as the recognition sees it.
#[derive(Debug, Clone)]
pub struct Eintrag {
    pub kind: EntryKind,
    /// `<typ>/<kennung>`, for example `figur/otto-mahl`.
    pub key: String,
    /// Name and aliases, each as words.
    pub forms: Vec<Vec<String>>,
    /// Single words of the names of figures, used from S2 on.
    pub parts: Vec<String>,
}

impl Eintrag {
    #[must_use]
    pub fn new(kind: EntryKind, id: &str, name: &str, aliases: &[String]) -> Eintrag {
        let mut forms: Vec<Vec<String>> = Vec::new();
        for raw in std::iter::once(name).chain(aliases.iter().map(String::as_str)) {
            for form in name_forms(raw) {
                if !form.is_empty() && !forms.contains(&form) {
                    forms.push(form);
                }
            }
        }
        let mut parts = Vec::new();
        if kind == EntryKind::Figure {
            for form in forms.iter().filter(|f| f.len() > 1) {
                for word in form {
                    let upper = word.chars().next().is_some_and(char::is_uppercase);
                    let particle = PARTICLES.contains(&word.to_lowercase().as_str());
                    if upper
                        && !particle
                        && word.chars().count() >= 3
                        && !parts.contains(word)
                        && !forms.iter().any(|f| f.len() == 1 && &f[0] == word)
                    {
                        parts.push(word.clone());
                    }
                }
            }
        }
        Eintrag {
            kind,
            key: format!("{}/{id}", kind.type_name()),
            forms,
            parts,
        }
    }
}

/// The forms of a name or alias as words: remarks in brackets are dropped, `/` separates
/// alternatives, a leading article is dropped.
#[must_use]
pub fn name_forms(raw: &str) -> Vec<Vec<String>> {
    let mut plain = String::new();
    let mut depth = 0usize;
    for c in raw.chars() {
        match c {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            _ if depth == 0 => plain.push(c),
            _ => {}
        }
    }
    plain
        .split(" / ")
        .map(|alt| {
            let mut alt = alt.trim();
            for article in ARTICLES {
                if let Some(rest) = alt.strip_prefix(article) {
                    alt = rest;
                }
            }
            words(alt).into_iter().map(|(_, w)| w).collect()
        })
        .collect()
}

/// A match at a position of the text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Treffer {
    /// Index of the first token.
    pub pos: usize,
    /// Number of tokens.
    pub len: usize,
    /// Indices into the entries, each with how it was found; sorted, without duplicates.
    pub entries: Vec<(usize, Art)>,
}

#[cfg(test)]
impl Treffer {
    /// The earliest way any entry was found.
    fn art(&self) -> Art {
        self.entries
            .iter()
            .map(|(_, a)| *a)
            .min()
            .unwrap_or(Art::Genau)
    }
}

/// How to search.
#[derive(Debug, Clone, Copy)]
pub struct Modus {
    pub stufe: Stufe,
    /// Compare without regard to upper and lower case.
    pub ohne_schreibweise: bool,
    /// Keep every match at a position instead of the longest, and do not skip the
    /// tokens a longer match covers.
    pub alle: bool,
}

/// Indexes the entries for fast lookup.
pub struct Erkennung<'a> {
    pub entries: &'a [Eintrag],
    by_first: HashMap<String, Vec<(usize, usize)>>,
    by_part: HashMap<String, Vec<usize>>,
    compounds: Vec<(String, usize)>,
}

fn lower_first(word: &str) -> String {
    let mut chars = word.chars();
    match chars.next() {
        Some(c) => c.to_lowercase().chain(chars).collect(),
        None => String::new(),
    }
}

impl<'a> Erkennung<'a> {
    #[must_use]
    pub fn new(entries: &'a [Eintrag]) -> Erkennung<'a> {
        let mut by_first: HashMap<String, Vec<(usize, usize)>> = HashMap::new();
        let mut by_part: HashMap<String, Vec<usize>> = HashMap::new();
        let mut compounds = Vec::new();
        for (e, entry) in entries.iter().enumerate() {
            for (f, form) in entry.forms.iter().enumerate() {
                by_first
                    .entry(form[0].to_lowercase())
                    .or_default()
                    .push((e, f));
                if form.len() == 1 && form[0].chars().count() >= MIN_COMPOUND {
                    compounds.push((form[0].clone(), e));
                }
            }
            for part in &entry.parts {
                by_part.entry(part.to_lowercase()).or_default().push(e);
                if part.chars().count() >= MIN_COMPOUND {
                    compounds.push((part.clone(), e));
                }
            }
        }
        Erkennung {
            entries,
            by_first,
            by_part,
            compounds,
        }
    }

    /// Matches in `tokens`.
    #[must_use]
    pub fn finde(&self, tokens: &[Token], modus: Modus) -> Vec<Treffer> {
        let mut out = Vec::new();
        let mut pos = 0;
        while pos < tokens.len() {
            if tokens[pos].in_link {
                pos += 1;
                continue;
            }
            let found = self.matches_at(tokens, pos, modus);
            if found.is_empty() {
                pos += 1;
                continue;
            }
            let longest = found.iter().map(|(_, _, l)| *l).max().unwrap_or(1);
            let mut entries: Vec<(usize, Art)> = Vec::new();
            for (e, art, len) in found {
                if !modus.alle && len != longest {
                    continue;
                }
                match entries.iter_mut().find(|(x, _)| *x == e) {
                    Some(slot) => slot.1 = slot.1.min(art),
                    None => entries.push((e, art)),
                }
            }
            entries.sort_unstable();
            out.push(Treffer {
                pos,
                len: longest,
                entries,
            });
            pos += if modus.alle { 1 } else { longest };
        }
        out
    }

    fn matches_at(&self, tokens: &[Token], pos: usize, modus: Modus) -> Vec<(usize, Art, usize)> {
        let eq = |a: &str, b: &str| {
            if modus.ohne_schreibweise {
                a.to_lowercase() == b.to_lowercase()
            } else {
                a == b
            }
        };
        let with_ending =
            |token: &str, word: &str| ENDINGS.iter().any(|end| eq(token, &format!("{word}{end}")));
        let token = tokens[pos].text.as_str();
        let lower = token.to_lowercase();
        let mut keys = vec![lower.clone()];
        if modus.stufe >= Stufe::S1 {
            for end in ENDINGS {
                if let Some(stem) = lower.strip_suffix(end)
                    && !stem.is_empty()
                    && !keys.iter().any(|k| k == stem)
                {
                    keys.push(stem.to_string());
                }
            }
        }
        let mut found = Vec::new();
        for key in &keys {
            for &(e, f) in self.by_first.get(key).into_iter().flatten() {
                let form = &self.entries[e].forms[f];
                let len = form.len();
                let Some(span) = tokens.get(pos..pos + len) else {
                    continue;
                };
                if span.iter().any(|t| t.in_link || t.file != tokens[pos].file) {
                    continue;
                }
                let head_ok = span[..len - 1]
                    .iter()
                    .zip(form)
                    .all(|(t, w)| eq(&t.text, w));
                if !head_ok {
                    continue;
                }
                let last = &span[len - 1].text;
                if eq(last, &form[len - 1]) {
                    found.push((e, Art::Genau, len));
                } else if modus.stufe >= Stufe::S1 && with_ending(last, &form[len - 1]) {
                    found.push((e, Art::Endung, len));
                }
            }
            if modus.stufe >= Stufe::S2 {
                for &e in self.by_part.get(key).into_iter().flatten() {
                    let hit = self.entries[e]
                        .parts
                        .iter()
                        .any(|p| eq(token, p) || with_ending(token, p));
                    if hit {
                        found.push((e, Art::Teil, 1));
                    }
                }
            }
        }
        if modus.stufe >= Stufe::S3 {
            for (word, e) in &self.compounds {
                if found.iter().any(|(x, _, _)| x == e) {
                    continue;
                }
                if is_compound(token, word, modus.ohne_schreibweise) {
                    found.push((*e, Art::Zusammensetzung, 1));
                }
            }
        }
        found
    }
}

/// Whether `token` holds `word` at its start or end and is longer.
#[must_use]
pub fn is_compound(token: &str, word: &str, ohne_schreibweise: bool) -> bool {
    if token.chars().count() <= word.chars().count() {
        return false;
    }
    if ohne_schreibweise {
        let t = token.to_lowercase();
        let w = word.to_lowercase();
        return t.starts_with(&w) || t.ends_with(&w);
    }
    let low = lower_first(word);
    token.starts_with(word)
        || token.starts_with(&low)
        || token.ends_with(&low)
        || token.ends_with(&format!("-{word}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::{Band, add_chapter};

    fn band(text: &str) -> Band {
        let mut band = Band::default();
        add_chapter(&mut band, 0, text);
        band
    }

    fn entries() -> Vec<Eintrag> {
        vec![
            Eintrag::new(EntryKind::Figure, "otto-mahl", "Otto von Mahl", &[]),
            Eintrag::new(EntryKind::Place, "mahl", "Mahl", &[]),
            Eintrag::new(EntryKind::Term, "kelle", "Kelle (Werkzeug)", &[]),
            Eintrag::new(EntryKind::Group, "gilde", "Die Gilde", &["GdK".to_string()]),
        ]
    }

    fn found(text: &str, stufe: Stufe) -> Vec<(String, Vec<String>, Art)> {
        let entries = entries();
        let erkennung = Erkennung::new(&entries);
        let b = band(text);
        erkennung
            .finde(
                &b.tokens,
                Modus {
                    stufe,
                    ohne_schreibweise: false,
                    alle: false,
                },
            )
            .into_iter()
            .map(|t| {
                let keys = t
                    .entries
                    .iter()
                    .map(|(e, _)| entries[e.to_owned()].key.clone())
                    .collect();
                (b.tokens[t.pos].text.clone(), keys, t.art())
            })
            .collect()
    }

    #[test]
    fn forms_drop_brackets_and_articles() {
        let e = entries();
        assert_eq!(e[2].forms, [["Kelle"]]);
        assert_eq!(e[3].forms, vec![vec!["Gilde"], vec!["GdK"]]);
        assert_eq!(e[0].parts, ["Otto", "Mahl"]);
        assert!(e[1].parts.is_empty());
    }

    #[test]
    fn s0_finds_exact_names_only() {
        let hits = found("Otto von Mahl sah die Kelle. Ottos Kellen.", Stufe::S0);
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].0, "Otto");
        assert_eq!(hits[0].1, ["figur/otto-mahl"]);
        assert_eq!(hits[1].1, ["begriff/kelle"]);
    }

    #[test]
    fn s1_accepts_endings() {
        let hits = found("Otto von Mahls Hut, zwei Kellen, die Gildes.", Stufe::S1);
        let arts: Vec<Art> = hits.iter().map(|h| h.2).collect();
        assert_eq!(arts, [Art::Endung, Art::Endung, Art::Endung]);
        assert_eq!(hits[0].1, ["figur/otto-mahl"]);
    }

    #[test]
    fn s1_accepts_apostrophe_genitive() {
        let hits = found("Mahl' Tor", Stufe::S1);
        assert_eq!(hits[0].1, ["ort/mahl"]);
    }

    #[test]
    fn s2_marks_ambiguity_between_entries() {
        let hits = found("Dann kam Mahl. Otto lachte.", Stufe::S2);
        assert_eq!(hits[0].1, ["figur/otto-mahl", "ort/mahl"]);
        assert_eq!(hits[1].1, ["figur/otto-mahl"]);
        assert_eq!(hits[1].2, Art::Teil);
    }

    #[test]
    fn full_name_covers_its_parts() {
        let hits = found("Otto von Mahl kam.", Stufe::S2);
        assert_eq!(hits.len(), 1);
    }

    #[test]
    fn s3_finds_compounds_and_derivations() {
        let hits = found(
            "Der Kellenstiel, die Gildenhalle, die Brotkelle.",
            Stufe::S3,
        );
        let words: Vec<&str> = hits.iter().map(|h| h.0.as_str()).collect();
        assert_eq!(words, ["Kellenstiel", "Gildenhalle", "Brotkelle"]);
        assert!(hits.iter().all(|h| h.2 == Art::Zusammensetzung));
        assert!(found("Der Kellenstiel.", Stufe::S2).is_empty());
    }

    #[test]
    fn case_matters_except_for_candidates() {
        assert!(found("die kelle", Stufe::S1).is_empty());
        let entries = entries();
        let erkennung = Erkennung::new(&entries);
        let b = band("die kelle");
        let all = erkennung.finde(
            &b.tokens,
            Modus {
                stufe: Stufe::S3,
                ohne_schreibweise: true,
                alle: true,
            },
        );
        assert_eq!(all.len(), 1);
    }

    #[test]
    fn candidates_keep_inner_positions() {
        let entries = entries();
        let erkennung = Erkennung::new(&entries);
        let b = band("Otto von Mahl");
        let all = erkennung.finde(
            &b.tokens,
            Modus {
                stufe: Stufe::S3,
                ohne_schreibweise: true,
                alle: true,
            },
        );
        let positions: Vec<usize> = all.iter().map(|t| t.pos).collect();
        assert_eq!(positions, [0, 2]);
        assert_eq!(all[0].len, 3);
    }

    #[test]
    fn s3_finds_the_name_after_a_hyphen() {
        let hits = found("Die Silber-Kelle und die Silber-Kellerei.", Stufe::S3);
        let words: Vec<&str> = hits.iter().map(|h| h.0.as_str()).collect();
        assert_eq!(words, ["Silber-Kelle"]);
    }

    #[test]
    fn words_in_wiki_links_are_left_out() {
        let hits = found("Siehe [[Kelle]], dann die Kelle.", Stufe::S3);
        assert_eq!(hits.len(), 1);
        assert!(found("Otto von [[Mahl]]", Stufe::S0).is_empty());
    }
}
