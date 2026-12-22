//! The check "Erwähnungen": the places the recognition of names only suggests, so that the
//! author decides which entry is meant, and the decisions that no longer find their place.
//!
//! The decisions in `pruefung/erwaehnungen.yml` are applied first: a decided place is no
//! finding. Writing a decision is [`crate::review::decide_mention`]. The rules are
//! described for authors in `docs/format.md`, section "Erwähnungen".

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use writer_index::{
    Certainty, DECISIONS_FILE, DECISIONS_FOLDER, Decisions, EntryRef, MentionDecision, Places,
    Recognizer, read_decisions,
};
use writer_model::{
    BOOKS, MANUSCRIPT, MAX_MARKDOWN_BYTES, MAX_SERIES_BYTES, MentionRules, SeriesFolder, read_text,
    shown,
};

use crate::consistency::MAX_FINDINGS;
use crate::finding::{Finding, FindingKind, MentionFinding};
use crate::review::ReviewScope;

/// The findings of the check on the chapters of `folder` in `scope`, by path and line; at
/// most [`MAX_FINDINGS`]. On the whole series also the decisions that took effect nowhere,
/// and why `pruefung/erwaehnungen.yml` cannot be read, at that file.
#[must_use]
pub fn check_mentions_in(folder: &SeriesFolder, scope: &ReviewScope) -> Vec<Finding> {
    let (list, unreadable) = match read_decisions(&folder.root) {
        Ok(list) => (list, None),
        Err(reason) => (Vec::new(), Some(reason)),
    };
    let mut findings = Vec::new();
    let decisions_path = Path::new(DECISIONS_FOLDER).join(DECISIONS_FILE);
    if let (Some(reason), ReviewScope::Series) = (unreadable, scope) {
        findings.push(Finding {
            kind: FindingKind::MentionOrphan,
            path: decisions_path.clone(),
            line: None,
            message: format!("Die Entscheidungen sind nicht lesbar und zählen nicht: {reason}"),
            suggestion: None,
            mention: None,
        });
    }
    if folder.entries.is_empty() {
        return findings;
    }
    let decisions = Decisions::new(&list);
    let default = MentionRules::default();
    let rules = folder.series.as_ref().map_or(&default, |s| &s.mentions);
    let recognizer = Recognizer::new(&folder.entries, rules);
    let mut hits = HashSet::new();
    let mut all_read = true;
    // Like loading: no more than the largest series in all.
    let mut budget = MAX_SERIES_BYTES;
    for book in &folder.books {
        for chapter in &book.chapters {
            let path = Path::new(BOOKS)
                .join(&book.folder)
                .join(MANUSCRIPT)
                .join(&chapter.file);
            let inside = scope.contains(&path);
            // Outside the scope a chapter is read only to know which decisions hit.
            if !inside && (decisions.is_empty() || *scope != ReviewScope::Series) {
                continue;
            }
            let Ok(text) = read_text(&folder.root, &path, MAX_MARKDOWN_BYTES.min(budget)) else {
                all_read = false;
                continue;
            };
            budget -= text.len() as u64;
            let decided = decisions.apply(&text, recognizer.mentions(&text), &folder.entries);
            hits.extend(decided.hits);
            if !inside {
                continue;
            }
            let places = Places::new(&text);
            for mention in decided.mentions {
                if mention.certainty.is_certain() || findings.len() >= MAX_FINDINGS {
                    continue;
                }
                let word = &text[mention.bytes.clone()];
                let names: Vec<String> = mention
                    .entries
                    .iter()
                    .map(|&at| shown(&folder.entries[at].name))
                    .collect();
                let message = if mention.certainty == Certainty::Compound {
                    format!(
                        "„{}“ in einem Wort mit Bindestrich meint vielleicht {}.",
                        shown(word),
                        names.join(" oder ")
                    )
                } else {
                    format!(
                        "„{}“ kann mehrere Einträge meinen: {}.",
                        shown(word),
                        names.join(", ")
                    )
                };
                findings.push(Finding {
                    kind: FindingKind::Mention,
                    path: path.clone(),
                    line: Some(mention.line),
                    message,
                    suggestion: None,
                    mention: Some(MentionFinding {
                        place: places.at(&mention.bytes),
                        candidates: mention
                            .entries
                            .iter()
                            .map(|&at| EntryRef {
                                kind: folder.entries[at].kind,
                                id: folder.entries[at].id.clone(),
                            })
                            .collect(),
                    }),
                });
            }
        }
    }
    // Only the whole series tells which decisions took effect nowhere.
    if *scope == ReviewScope::Series && all_read {
        let mut seen = HashSet::new();
        for decision in &list {
            if hits.contains(&decision.place) || !seen.insert(&decision.place) {
                continue;
            }
            if findings.len() >= MAX_FINDINGS {
                break;
            }
            findings.push(orphan(decision, &decisions_path));
        }
    }
    findings.sort_by(|a, b| a.path.cmp(&b.path).then(a.line.cmp(&b.line)));
    findings
}

/// Whether the chapter `file` of the series in `root` has `place` as a suggestion, as it
/// is saved now, and `entry` among its candidates if one is given.
pub(crate) fn suggested_in(
    root: &Path,
    file: &Path,
    place: &writer_index::MentionPlace,
    entry: Option<&EntryRef>,
) -> bool {
    let Ok(folder) = writer_model::load_series(root) else {
        return false;
    };
    let Ok(text) = read_text(root, file, MAX_MARKDOWN_BYTES) else {
        return false;
    };
    let default = MentionRules::default();
    let rules = folder.series.as_ref().map_or(&default, |s| &s.mentions);
    let places = Places::new(&text);
    Recognizer::new(&folder.entries, rules)
        .mentions(&text)
        .into_iter()
        .filter(|m| !m.certainty.is_certain() && places.at(&m.bytes) == *place)
        .any(|m| {
            entry.is_none_or(|entry| {
                m.entries.iter().any(|&at| {
                    folder.entries[at].kind == entry.kind && folder.entries[at].id == entry.id
                })
            })
        })
}

fn orphan(decision: &MentionDecision, path: &Path) -> Finding {
    let hint = if decision.file.is_empty() {
        String::new()
    } else {
        format!(" (zuletzt in {})", shown(&decision.file))
    };
    Finding {
        kind: FindingKind::MentionOrphan,
        path: PathBuf::from(path),
        line: None,
        message: format!(
            "Die Entscheidung zu „{}“{hint} passt zu keiner Stelle mehr und zählt nicht.",
            shown(&decision.place.word)
        ),
        suggestion: None,
        mention: Some(MentionFinding {
            place: decision.place.clone(),
            candidates: Vec::new(),
        }),
    }
}
