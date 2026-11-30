//! Prüft Wochentagsangaben der Form `Wochentag, [den] T. Monat [JJJJ]` in
//! Manuskripten gegen einen Kalender. Fundstellen nur als Datei und Zeile.
//!
//! Front Matter und Werkstatt-Abschnitte (`## Anmerkungen ...`, `## Werkstatt ...`)
//! gehören nicht zum Text; Treffer dort werden nur gezählt.

use crate::kalender::{Fehler, Kalender};
use std::path::{Path, PathBuf};

/// Eine Wochentagsangabe mit Jahr, die nicht zum Kalender passt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Abweichung {
    pub datei: String,
    pub zeile: usize,
    pub angegeben: String,
    pub berechnet: String,
}

/// Eine Angabe mit Jahr, die es im Kalender nicht gibt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ungueltig {
    pub datei: String,
    pub zeile: usize,
    pub grund: String,
}

#[derive(Debug, Clone, Default)]
pub struct Bericht {
    pub dateien: usize,
    pub mit_jahr: usize,
    pub passend: usize,
    pub abweichungen: Vec<Abweichung>,
    pub ungueltig: Vec<Ungueltig>,
    pub ohne_jahr: usize,
    pub in_werkstatt: usize,
}

/// Ein Treffer in einer Zeile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Treffer {
    pub wochentag: String,
    pub tag: u32,
    pub monat: String,
    pub jahr: Option<i64>,
}

/// Sucht alle Angaben `Wochentag, [den] T. Monat [JJJJ]` in einer Zeile.
pub fn treffer_in_zeile(zeile: &str, wochentage: &[String], monate: &[String]) -> Vec<Treffer> {
    let mut ergebnis = Vec::new();
    for wt in wochentage {
        let mut ab = 0;
        while let Some(pos) = zeile[ab..].find(wt.as_str()) {
            let start = ab + pos;
            ab = start + wt.len();
            // Wortgrenze vorne
            if zeile[..start]
                .chars()
                .next_back()
                .is_some_and(|c| c.is_alphanumeric())
            {
                continue;
            }
            let mut rest = &zeile[start + wt.len()..];
            rest = rest.strip_prefix(',').unwrap_or(rest);
            let Some(r) = rest.strip_prefix(' ') else {
                continue;
            };
            rest = r.strip_prefix("den ").unwrap_or(r);
            let ziffern: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
            if ziffern.is_empty() || ziffern.len() > 2 {
                continue;
            }
            rest = &rest[ziffern.len()..];
            let Some(r) = rest.strip_prefix(". ") else {
                continue;
            };
            rest = r;
            let Some(monat) = monate.iter().find(|m| {
                rest.starts_with(m.as_str())
                    && !rest[m.len()..]
                        .chars()
                        .next()
                        .is_some_and(|c| c.is_alphanumeric())
            }) else {
                continue;
            };
            rest = &rest[monat.len()..];
            let jahr = rest.strip_prefix(' ').and_then(|r| {
                let j: String = r.chars().take_while(|c| c.is_ascii_digit()).collect();
                (j.len() == 4).then(|| j.parse().ok()).flatten()
            });
            ergebnis.push(Treffer {
                wochentag: wt.clone(),
                tag: ziffern.parse().unwrap_or(0),
                monat: monat.clone(),
                jahr,
            });
        }
    }
    ergebnis
}

fn md_dateien(ordner: &Path, ziel: &mut Vec<PathBuf>) -> Result<(), Fehler> {
    let eintraege = std::fs::read_dir(ordner)
        .map_err(|e| Fehler(format!("{}: nicht lesbar: {e}", ordner.display())))?;
    for e in eintraege.flatten() {
        let p = e.path();
        if p.is_dir() {
            md_dateien(&p, ziel)?;
        } else if p.extension().is_some_and(|x| x == "md") {
            ziel.push(p);
        }
    }
    Ok(())
}

fn ist_werkstatt(ueberschrift: &str) -> bool {
    let t = ueberschrift.trim_start_matches('#').trim();
    t.starts_with("Anmerkungen") || t.starts_with("Werkstatt")
}

/// Prüft alle `*.md` unter den Ordnern.
pub fn pruefen(ordner: &[PathBuf], kalender: &Kalender) -> Result<Bericht, Fehler> {
    let wochentage = kalender.wochentag_woerter();
    let monate = kalender.monatsnamen();
    let mut bericht = Bericht::default();
    for o in ordner {
        let mut dateien = Vec::new();
        md_dateien(o, &mut dateien)?;
        dateien.sort();
        for pfad in dateien {
            bericht.dateien += 1;
            let text = std::fs::read_to_string(&pfad)
                .map_err(|e| Fehler(format!("{}: nicht lesbar: {e}", pfad.display())))?;
            let name = pfad.display().to_string();
            let mut im_front_matter = false;
            let mut in_werkstatt = false;
            for (i, zeile) in text.lines().enumerate() {
                let nr = i + 1;
                if i == 0 && zeile.trim_end() == "---" {
                    im_front_matter = true;
                    continue;
                }
                if im_front_matter {
                    if zeile.trim_end() == "---" {
                        im_front_matter = false;
                    }
                    continue;
                }
                if zeile.starts_with("## ") || zeile.starts_with("# ") {
                    in_werkstatt = ist_werkstatt(zeile);
                }
                for t in treffer_in_zeile(zeile, &wochentage, &monate) {
                    if in_werkstatt {
                        bericht.in_werkstatt += 1;
                        continue;
                    }
                    let Some(jahr) = t.jahr else {
                        bericht.ohne_jahr += 1;
                        continue;
                    };
                    bericht.mit_jahr += 1;
                    match kalender.datum(&format!("{}. {} {}", t.tag, t.monat, jahr)) {
                        Ok(z) => {
                            if kalender.wochentag_passt(z.von, &t.wochentag) {
                                bericht.passend += 1;
                            } else {
                                bericht.abweichungen.push(Abweichung {
                                    datei: name.clone(),
                                    zeile: nr,
                                    angegeben: t.wochentag.clone(),
                                    berechnet: kalender.wochentag(z.von).to_string(),
                                });
                            }
                        }
                        Err(e) => bericht.ungueltig.push(Ungueltig {
                            datei: name.clone(),
                            zeile: nr,
                            grund: e.0,
                        }),
                    }
                }
            }
        }
    }
    Ok(bericht)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn erkennt_formen() {
        let wt = vec!["Freitag".to_string(), "Montag".to_string()];
        let m = vec!["April".to_string(), "Mai".to_string()];
        let t = treffer_in_zeile(
            "Am Freitag, den 16. April 2027. Und Montag, 1. Mai.",
            &wt,
            &m,
        );
        assert_eq!(t.len(), 2);
        assert_eq!(t[0].jahr, Some(2027));
        assert_eq!(t[1].jahr, None);
        assert!(treffer_in_zeile("Freitag 16. April 2027", &wt, &m).len() == 1);
        assert!(treffer_in_zeile("Freitagabend, 16. April", &wt, &m).is_empty());
    }
}
