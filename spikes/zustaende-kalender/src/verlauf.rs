//! Verlauf einer Figur: Aussagen, die ab einem Zeitpunkt gelten.
//!
//! Zwei Syntaxvarianten im Abschnitt `## Verlauf` einer Markdown-Datei:
//!
//! - Variante A, eine Zeile je Aussage:
//!   `- ab <Datum> [bis <Datum>] | Aussage | Wert [| Quelle]`
//! - Variante B, Tabelle mit Kopfzeile `| ab | bis | Aussage | Wert | Quelle |`
//!
//! Datumsformen wie im Kalender, dazu `Band <n>` (Beginn laut Reihe) und
//! `Ende Band <n>`.

use crate::kalender::{Fehler, Kalender, Zeitraum, fehler, front_matter};
use serde::Deserialize;
use std::fmt;
use std::path::Path;

/// Aussage, deren Wert ein Alter zu einem Zeitpunkt ist (keine Zustandsaussage).
pub const ALTER: &str = "Alter";
/// Aussage mit dem Geburtsdatum im `ab`.
pub const GEBOREN: &str = "geboren";

/// Meldung zu einer Stelle in einer Datei.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Meldung {
    pub datei: String,
    pub zeile: usize,
    pub grund: String,
}

impl fmt::Display for Meldung {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}: {}", self.datei, self.zeile, self.grund)
    }
}

/// Zellen einer Markdown-Tabellenzeile.
fn zellen(zeile: &str) -> Vec<String> {
    let z = zeile.trim();
    let z = z.strip_prefix('|').unwrap_or(z);
    let z = z.strip_suffix('|').unwrap_or(z);
    z.split('|').map(|s| s.trim().to_string()).collect()
}

fn ist_trennzeile(zellen: &[String]) -> bool {
    !zellen.is_empty()
        && zellen
            .iter()
            .all(|c| !c.is_empty() && c.chars().all(|ch| ch == '-' || ch == ':' || ch == ' '))
}

/// Ein Band mit Erzählzeitraum.
#[derive(Debug, Clone)]
pub struct Band {
    pub id: String,
    pub beginn: Zeitraum,
    pub ende: Option<Zeitraum>,
}

/// Erzählzeiträume der Bände einer Reihe.
#[derive(Debug, Clone, Default)]
pub struct Reihe {
    pub baende: Vec<Band>,
}

impl Reihe {
    pub fn aus_datei(pfad: &Path, kalender: &Kalender) -> Result<(Reihe, Vec<Meldung>), Fehler> {
        let text = std::fs::read_to_string(pfad)
            .map_err(|e| Fehler(format!("{}: nicht lesbar: {e}", pfad.display())))?;
        Ok(Reihe::lesen(&text, &pfad.display().to_string(), kalender))
    }

    /// Liest die Tabelle `| Band | Beginn | Ende | Quelle |`.
    pub fn lesen(text: &str, datei: &str, kalender: &Kalender) -> (Reihe, Vec<Meldung>) {
        let mut reihe = Reihe::default();
        let mut meldungen = Vec::new();
        let mut kopf: Option<Vec<String>> = None;
        for (i, zeile) in text.lines().enumerate() {
            let nr = i + 1;
            if !zeile.trim_start().starts_with('|') {
                continue;
            }
            let z = zellen(zeile);
            let Some(k) = &kopf else {
                kopf = Some(z.iter().map(|c| c.to_lowercase()).collect());
                continue;
            };
            if ist_trennzeile(&z) {
                continue;
            }
            let spalte = |name: &str| -> Option<&str> {
                k.iter()
                    .position(|c| c == name)
                    .and_then(|i| z.get(i))
                    .map(|s| s.as_str())
                    .filter(|s| !s.is_empty())
            };
            let (Some(id), Some(beginn)) = (spalte("band"), spalte("beginn")) else {
                meldungen.push(Meldung {
                    datei: datei.into(),
                    zeile: nr,
                    grund: "Band oder Beginn fehlt".into(),
                });
                continue;
            };
            let anker = format!("Band {id}");
            let beginn = match kalender.datum(beginn) {
                Ok(mut b) => {
                    b.anker = Some(anker.clone());
                    b
                }
                Err(e) => {
                    meldungen.push(Meldung {
                        datei: datei.into(),
                        zeile: nr,
                        grund: format!("Beginn: {e}"),
                    });
                    continue;
                }
            };
            let ende = match spalte("ende").map(|e| kalender.datum(e)) {
                None => None,
                Some(Ok(mut e)) => {
                    e.anker = Some(format!("Ende {anker}"));
                    Some(e)
                }
                Some(Err(e)) => {
                    meldungen.push(Meldung {
                        datei: datei.into(),
                        zeile: nr,
                        grund: format!("Ende: {e}"),
                    });
                    None
                }
            };
            reihe.baende.push(Band {
                id: id.to_string(),
                beginn,
                ende,
            });
        }
        (reihe, meldungen)
    }

    pub fn band(&self, id: &str) -> Option<&Band> {
        self.baende.iter().find(|b| b.id == id)
    }
}

/// Löst Datumsangaben auf, auch `Band <n>` und `Ende Band <n>`.
pub struct Aufloeser<'a> {
    pub kalender: &'a Kalender,
    pub reihe: Option<&'a Reihe>,
}

impl Aufloeser<'_> {
    pub fn datum(&self, text: &str) -> Result<Zeitraum, Fehler> {
        let t = text.trim();
        let (ende, rest) = match t.strip_prefix("Ende ") {
            Some(r) => (true, r.trim()),
            None => (false, t),
        };
        if let Some(id) = rest.strip_prefix("Band ") {
            let Some(reihe) = self.reihe else {
                return fehler(format!("\"{t}\": keine Reihe geladen"));
            };
            let Some(band) = reihe.band(id.trim()) else {
                return fehler(format!(
                    "\"{t}\": Band {} steht nicht in der Reihe",
                    id.trim()
                ));
            };
            return if ende {
                band.ende
                    .clone()
                    .ok_or_else(|| Fehler(format!("\"{t}\": Ende von Band {} unbekannt", band.id)))
            } else {
                Ok(band.beginn.clone())
            };
        }
        if ende {
            return fehler(format!("\"{t}\": \"Ende\" nur vor \"Band <n>\""));
        }
        self.kalender.datum(t)
    }
}

/// Syntaxvariante einer Zeile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Variante {
    A,
    B,
}

/// Eine Aussage im Verlauf.
#[derive(Debug, Clone)]
pub struct Eintrag {
    pub ab: Zeitraum,
    pub ab_text: String,
    pub bis: Option<Zeitraum>,
    pub aussage: String,
    pub wert: String,
    pub quelle: Option<String>,
    pub zeile: usize,
    pub variante: Variante,
}

#[derive(Debug, Default, Deserialize)]
struct FigurKopf {
    #[serde(default)]
    name: Option<String>,
}

/// Eine Figur mit ihrem Verlauf.
#[derive(Debug, Clone)]
pub struct Figur {
    pub id: String,
    pub name: String,
    pub eintraege: Vec<Eintrag>,
    /// Unlesbare Zeilen und andere Fehler.
    pub meldungen: Vec<Meldung>,
    /// Gleiche Aussage mit gleichem `ab`.
    pub widersprueche: Vec<Meldung>,
}

impl Figur {
    pub fn aus_datei(pfad: &Path, aufloeser: &Aufloeser) -> Result<Figur, Fehler> {
        let text = std::fs::read_to_string(pfad)
            .map_err(|e| Fehler(format!("{}: nicht lesbar: {e}", pfad.display())))?;
        let id = pfad
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        Ok(Figur::lesen(
            &text,
            &pfad.display().to_string(),
            &id,
            aufloeser,
        ))
    }

    pub fn lesen(text: &str, datei: &str, id: &str, aufloeser: &Aufloeser) -> Figur {
        let mut meldungen = Vec::new();
        let melde = |m: &mut Vec<Meldung>, zeile: usize, grund: String| {
            m.push(Meldung {
                datei: datei.to_string(),
                zeile,
                grund,
            })
        };
        let mut start = 0;
        let mut name = id.to_string();
        if let Some((yaml, erste)) = front_matter(text) {
            start = erste - 1;
            match serde_yaml_ng::from_str::<Option<FigurKopf>>(&yaml) {
                Ok(Some(kopf)) => {
                    if let Some(n) = kopf.name {
                        name = n;
                    }
                }
                Ok(None) => {}
                Err(e) => melde(&mut meldungen, 1, format!("Front Matter: {e}")),
            }
        }
        let zeilen: Vec<&str> = text.lines().collect();
        let mut eintraege = Vec::new();
        let mut im_verlauf = false;
        let mut gefunden = false;
        let mut kopf: Option<Vec<String>> = None;
        for (i, roh) in zeilen.iter().enumerate().skip(start) {
            let nr = i + 1;
            let zeile = roh.trim();
            if zeile.starts_with('#') {
                im_verlauf = zeile == "## Verlauf";
                gefunden |= im_verlauf;
                kopf = None;
                continue;
            }
            if !im_verlauf || zeile.is_empty() || zeile.starts_with("<!--") {
                continue;
            }
            if zeile.starts_with('|') {
                let z = zellen(zeile);
                let Some(k) = &kopf else {
                    let k: Vec<String> = z.iter().map(|c| c.to_lowercase()).collect();
                    if !(k.contains(&"ab".to_string())
                        && k.contains(&"aussage".to_string())
                        && k.contains(&"wert".to_string()))
                    {
                        melde(
                            &mut meldungen,
                            nr,
                            "Tabellenkopf braucht die Spalten ab, Aussage und Wert".into(),
                        );
                    }
                    kopf = Some(k);
                    continue;
                };
                if ist_trennzeile(&z) {
                    continue;
                }
                let spalte = |n: &str| -> Option<String> {
                    k.iter()
                        .position(|c| c == n)
                        .and_then(|i| z.get(i))
                        .filter(|s| !s.is_empty())
                        .cloned()
                };
                match eintrag(
                    spalte("ab"),
                    spalte("bis"),
                    spalte("aussage"),
                    spalte("wert"),
                    spalte("quelle"),
                    nr,
                    Variante::B,
                    aufloeser,
                ) {
                    Ok(e) => eintraege.push(e),
                    Err(e) => melde(&mut meldungen, nr, e.0),
                }
                continue;
            }
            kopf = None;
            let ohne_punkt = zeile
                .strip_prefix("- ")
                .or_else(|| zeile.strip_prefix("* "))
                .unwrap_or(zeile)
                .trim();
            let Some(rest) = ohne_punkt.strip_prefix("ab ") else {
                melde(
                    &mut meldungen,
                    nr,
                    "unlesbare Zeile (erwartet \"ab <Datum> | Aussage | Wert\")".into(),
                );
                continue;
            };
            let teile: Vec<String> = rest.split('|').map(|s| s.trim().to_string()).collect();
            if !(3..=4).contains(&teile.len()) {
                melde(
                    &mut meldungen,
                    nr,
                    format!("unlesbare Zeile ({} statt 3 oder 4 Teilen)", teile.len()),
                );
                continue;
            }
            let (ab, bis) = match teile[0].split_once(" bis ") {
                Some((a, b)) => (a.trim().to_string(), Some(b.trim().to_string())),
                None => (teile[0].clone(), None),
            };
            let leer = |s: &String| if s.is_empty() { None } else { Some(s.clone()) };
            match eintrag(
                leer(&ab),
                bis,
                leer(&teile[1]),
                leer(&teile[2]),
                teile.get(3).and_then(leer),
                nr,
                Variante::A,
                aufloeser,
            ) {
                Ok(e) => eintraege.push(e),
                Err(e) => melde(&mut meldungen, nr, e.0),
            }
        }
        if !gefunden {
            melde(&mut meldungen, 1, "kein Abschnitt \"## Verlauf\"".into());
        }
        let mut widersprueche = Vec::new();
        for (i, e) in eintraege.iter().enumerate() {
            // Gleiches ab heißt: gleicher aufgelöster Zeitraum, egal in welcher
            // Schreibweise, auch "Band 2" gegen "April 2027".
            // Zwei verschiedene Anker ("Band 2", "Ende Band 2") bleiben verschieden,
            // auch wenn sie auf denselben Monat fallen.
            let gleich = |a: &Zeitraum, b: &Zeitraum| {
                let anker_verschieden =
                    matches!((&a.anker, &b.anker), (Some(x), Some(y)) if x != y);
                !anker_verschieden
                    && (a.von, a.bis, a.genauigkeit, a.um) == (b.von, b.bis, b.genauigkeit, b.um)
            };
            if let Some(frueher) = eintraege[..i].iter().find(|f| {
                f.aussage.to_lowercase() == e.aussage.to_lowercase() && gleich(&f.ab, &e.ab)
            }) {
                widersprueche.push(Meldung {
                    datei: datei.to_string(),
                    zeile: e.zeile,
                    grund: format!(
                        "Widerspruch: \"{}\" ab {} steht schon in Zeile {}",
                        e.aussage, e.ab_text, frueher.zeile
                    ),
                });
            }
        }
        Figur {
            id: id.to_string(),
            name,
            eintraege,
            meldungen,
            widersprueche,
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn eintrag(
    ab: Option<String>,
    bis: Option<String>,
    aussage: Option<String>,
    wert: Option<String>,
    quelle: Option<String>,
    zeile: usize,
    variante: Variante,
    aufloeser: &Aufloeser,
) -> Result<Eintrag, Fehler> {
    let Some(ab_text) = ab else {
        return fehler("ab fehlt");
    };
    let Some(aussage) = aussage else {
        return fehler("Aussage fehlt");
    };
    let Some(wert) = wert else {
        return fehler("Wert fehlt");
    };
    let ab = aufloeser
        .datum(&ab_text)
        .map_err(|e| Fehler(format!("ab: {e}")))?;
    let bis = match bis {
        None => None,
        Some(b) => Some(
            aufloeser
                .datum(&b)
                .map_err(|e| Fehler(format!("bis: {e}")))?,
        ),
    };
    if let Some(b) = &bis
        && b.bis < ab.von
    {
        return fehler("bis liegt vor ab");
    }
    if aussage.eq_ignore_ascii_case(ALTER) && wert.parse::<i64>().is_err() {
        return fehler(format!("Alter \"{wert}\" ist keine Zahl"));
    }
    Ok(Eintrag {
        ab,
        ab_text,
        bis,
        aussage,
        wert,
        quelle,
        zeile,
        variante,
    })
}

/// Liest alle Figuren (`*.md`) eines Ordners, sortiert nach Dateiname.
pub fn figuren_lesen(ordner: &Path, aufloeser: &Aufloeser) -> Result<Vec<Figur>, Fehler> {
    let mut pfade: Vec<_> = std::fs::read_dir(ordner)
        .map_err(|e| Fehler(format!("{}: nicht lesbar: {e}", ordner.display())))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "md"))
        .collect();
    pfade.sort();
    pfade
        .iter()
        .map(|p| Figur::aus_datei(p, aufloeser))
        .collect()
}

/// Eine gültige Aussage zu einem Zeitpunkt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StandZeile {
    pub aussage: String,
    pub wert: String,
    /// `false`, wenn Beginn oder Ende ungenau sind und der Zeitpunkt in die Unschärfe fällt.
    pub sicher: bool,
    pub ab_text: String,
    pub quelle: Option<String>,
}

fn beginnt_sicher(ab: &Zeitraum, d: &Zeitraum) -> bool {
    ab.gleicher_anker(d) || ab.bis <= d.von
}

fn beginnt_moeglich(ab: &Zeitraum, d: &Zeitraum) -> bool {
    ab.gleicher_anker(d) || ab.von <= d.bis
}

fn endet_sicher_vorher(bis: &Zeitraum, d: &Zeitraum) -> bool {
    !bis.gleicher_anker(d) && bis.bis < d.von
}

fn laeuft_sicher_bis(bis: &Zeitraum, d: &Zeitraum) -> bool {
    bis.gleicher_anker(d) || bis.von >= d.bis
}

/// Stand einer Figur zu einem Zeitpunkt: je Aussage der jüngste Eintrag,
/// der begonnen und nicht geendet hat. Altersangaben zählen nicht.
pub fn stand(figur: &Figur, d: &Zeitraum) -> Vec<StandZeile> {
    let mut namen: Vec<String> = Vec::new();
    for e in &figur.eintraege {
        if !e.aussage.eq_ignore_ascii_case(ALTER)
            && !namen.iter().any(|n| n.eq_ignore_ascii_case(&e.aussage))
        {
            namen.push(e.aussage.clone());
        }
    }
    let mut ergebnis = Vec::new();
    for name in namen {
        let mut kandidaten: Vec<&Eintrag> = figur
            .eintraege
            .iter()
            .filter(|e| e.aussage.eq_ignore_ascii_case(&name) && beginnt_moeglich(&e.ab, d))
            .collect();
        kandidaten.sort_by_key(|e| (e.ab.von, e.zeile));
        let Some(letzter) = kandidaten.last() else {
            continue;
        };
        if let Some(bis) = &letzter.bis
            && endet_sicher_vorher(bis, d)
        {
            continue;
        }
        let begonnen = beginnt_sicher(&letzter.ab, d);
        let sicher = begonnen && letzter.bis.as_ref().is_none_or(|b| laeuft_sicher_bis(b, d));
        // Hat der jüngste Eintrag vielleicht noch nicht begonnen, kann der
        // vorige noch gelten; beide erscheinen als unsicher.
        if !begonnen
            && kandidaten.len() > 1
            && let Some(vorher) = kandidaten.get(kandidaten.len() - 2)
            && !vorher
                .bis
                .as_ref()
                .is_some_and(|b| endet_sicher_vorher(b, d))
        {
            ergebnis.push(StandZeile {
                aussage: vorher.aussage.clone(),
                wert: vorher.wert.clone(),
                sicher: false,
                ab_text: vorher.ab_text.clone(),
                quelle: vorher.quelle.clone(),
            });
        }
        ergebnis.push(StandZeile {
            aussage: letzter.aussage.clone(),
            wert: letzter.wert.clone(),
            sicher,
            ab_text: letzter.ab_text.clone(),
            quelle: letzter.quelle.clone(),
        });
    }
    ergebnis
}

/// Eine Altersangabe aus dem Verlauf und ob sie zur Geburt passt.
#[derive(Debug, Clone)]
pub struct AlterAngabe {
    pub wert: i64,
    pub bezug: Zeitraum,
    pub bezug_text: String,
    pub zeile: usize,
    /// Geburt, die aus dieser Angabe allein folgt.
    pub geburt_daraus: Zeitraum,
    /// Alter laut Geburt zum Bezug.
    pub berechnet: Option<(i64, i64)>,
    pub passt: bool,
}

/// Woher die Geburt stammt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GeburtQuelle {
    Angegeben,
    AusAltersangaben,
}

#[derive(Debug, Clone)]
pub struct AlterErgebnis {
    /// Kleinstes und größtes Alter zum Stichtag; `None` bei Widerspruch ohne Geburtsdatum.
    pub alter: Option<(i64, i64)>,
    pub geburt: Option<Zeitraum>,
    pub geburt_quelle: GeburtQuelle,
    pub angaben: Vec<AlterAngabe>,
    /// Mindestens eine Altersangabe passt nicht.
    pub widerspruch: bool,
}

/// Alter einer Figur zum Stichtag. Ohne Aussage `geboren` wird die Geburt
/// aus allen Altersangaben als Schnitt ihrer Spannen abgeleitet.
pub fn alter(figur: &Figur, d: &Zeitraum, kalender: &Kalender) -> Result<AlterErgebnis, Fehler> {
    let geboren = figur
        .eintraege
        .iter()
        .find(|e| e.aussage.eq_ignore_ascii_case(GEBOREN))
        .map(|e| e.ab.clone());
    let mut angaben = Vec::new();
    for e in figur
        .eintraege
        .iter()
        .filter(|e| e.aussage.eq_ignore_ascii_case(ALTER))
    {
        let wert: i64 = e
            .wert
            .parse()
            .map_err(|_| Fehler(format!("Zeile {}: Alter ist keine Zahl", e.zeile)))?;
        angaben.push(AlterAngabe {
            wert,
            bezug: e.ab.clone(),
            bezug_text: e.ab_text.clone(),
            zeile: e.zeile,
            geburt_daraus: kalender.geburt_aus_alter(wert, &e.ab)?,
            berechnet: None,
            passt: true,
        });
    }
    let (geburt, quelle) = match geboren {
        Some(g) => (Some(g), GeburtQuelle::Angegeben),
        None => {
            let mut schnitt: Option<(i64, i64)> = None;
            let mut leer = angaben.is_empty();
            for a in &angaben {
                let (v, b) = schnitt.unwrap_or((a.geburt_daraus.von, a.geburt_daraus.bis));
                let neu = (v.max(a.geburt_daraus.von), b.min(a.geburt_daraus.bis));
                if neu.0 > neu.1 {
                    leer = true;
                }
                schnitt = Some(neu);
            }
            let g = if leer {
                None
            } else {
                schnitt.map(|(von, bis)| Zeitraum {
                    von,
                    bis,
                    genauigkeit: crate::kalender::Genauigkeit::Spanne,
                    um: false,
                    anker: None,
                })
            };
            (g, GeburtQuelle::AusAltersangaben)
        }
    };
    let mut widerspruch = false;
    if let Some(g) = &geburt {
        for a in &mut angaben {
            // Liegt der Bezug vor der Geburt, ist die Angabe ein Widerspruch, kein Fehler.
            match kalender.alter_spanne(g, &a.bezug) {
                Ok(s) => {
                    a.passt = s.0 <= a.wert && a.wert <= s.1;
                    a.berechnet = Some(s);
                }
                Err(_) => a.passt = false,
            }
            widerspruch |= !a.passt;
        }
    } else if !angaben.is_empty() {
        widerspruch = true;
        for a in &mut angaben {
            a.passt = false;
        }
    }
    let alter = match &geburt {
        Some(g) => Some(kalender.alter_spanne(g, d)?),
        None => None,
    };
    if geburt.is_none() && angaben.is_empty() {
        return fehler(format!(
            "{}: weder \"geboren\" noch eine Altersangabe",
            figur.name
        ));
    }
    Ok(AlterErgebnis {
        alter,
        geburt,
        geburt_quelle: quelle,
        angaben,
        widerspruch,
    })
}
