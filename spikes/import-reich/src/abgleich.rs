//! Führt die Quellen zusammen, sucht Lücken und Widersprüche und schreibt
//! Almanach und Auswertung.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::io::Write as _;
use std::path::Path;

use crate::eintrag::{self, Eintrag, Figur, Kennungen, Typ, alter_aus, geburt_aus};
use crate::quellen::{self, Csvdatei, Lexikon, Referenz};

/// Zwei Quellen sagen Verschiedenes.
#[derive(Debug, PartialEq)]
pub struct Befund {
    pub eintrag: String,
    pub feld: String,
    pub links: (String, String),
    pub rechts: (String, String),
}

/// Alles, was beim Import auffällt. Jede Zählung ist die Länge einer Liste.
#[derive(Debug, Default)]
pub struct Protokoll {
    pub widersprueche: Vec<Befund>,
    /// Abweichungen, bei denen der Zeitpunkt offen ist.
    pub pruefen: Vec<Befund>,
    pub listen: BTreeMap<&'static str, Vec<String>>,
}

impl Protokoll {
    pub fn merke(&mut self, liste: &'static str, text: impl Into<String>) {
        self.listen.entry(liste).or_default().push(text.into());
    }

    #[cfg(test)]
    pub fn anzahl(&self, liste: &str) -> usize {
        self.listen.get(liste).map_or(0, Vec::len)
    }

    fn widerspruch(
        &mut self,
        eintrag: &str,
        feld: &str,
        links: (&str, &str),
        rechts: (&str, &str),
    ) {
        self.widersprueche
            .push(befund(eintrag, feld, links, rechts));
    }

    fn abweichung(&mut self, eintrag: &str, feld: &str, links: (&str, &str), rechts: (&str, &str)) {
        let b = befund(eintrag, feld, links, rechts);
        if !self.pruefen.contains(&b) {
            self.pruefen.push(b);
        }
    }
}

fn befund(eintrag: &str, feld: &str, links: (&str, &str), rechts: (&str, &str)) -> Befund {
    Befund {
        eintrag: eintrag.into(),
        feld: feld.into(),
        links: (links.0.into(), links.1.into()),
        rechts: (rechts.0.into(), rechts.1.into()),
    }
}

/// Text für Vergleiche: klein, Striche, Anführungszeichen und Leerraum
/// vereinheitlicht, ohne Auszeichnung.
pub fn vereinheitlicht(text: &str) -> String {
    let t = text
        .to_lowercase()
        .replace("---", "-")
        .replace("--", "-")
        .replace(['\u{2014}', '\u{2013}'], "-")
        .replace(['\u{201e}', '\u{201c}', '\u{201d}'], "\"")
        .replace(['\u{2018}', '\u{2019}'], "'")
        .replace(['*', '_'], "");
    t.split_whitespace().collect::<Vec<_>>().join(" ")
}

const TITEL: [&str; 9] = [
    "Magister",
    "Magistra",
    "Magnifica",
    "Doktor",
    "Dr.",
    "Professor",
    "Professorin",
    "Inspektor",
    "Reichsformulardirektor",
];

/// Name ohne vorangestellte Titel.
pub fn ohne_titel(name: &str) -> &str {
    let mut rest = name.trim();
    while let Some((erstes, danach)) = rest.split_once(' ') {
        if !TITEL.contains(&erstes) {
            break;
        }
        rest = danach.trim_start();
    }
    rest
}

fn finde(figuren: &[Figur], name: &str) -> Option<usize> {
    let gesucht = vereinheitlicht(name);
    figuren
        .iter()
        .position(|f| vereinheitlicht(&f.eintrag.name) == gesucht)
        .or_else(|| {
            let gesucht = vereinheitlicht(ohne_titel(name));
            figuren
                .iter()
                .position(|f| vereinheitlicht(ohne_titel(&f.eintrag.name)) == gesucht)
        })
}

/// Steht jede Zeile (ersatzweise jeder Satz) des Werts in der Quelle?
fn enthalten(quelle: &str, wert: &str) -> bool {
    let quelle = vereinheitlicht(quelle);
    wert.lines()
        .map(|z| quellen::listenpunkt(z).unwrap_or(z))
        .map(vereinheitlicht)
        .filter(|z| !z.is_empty())
        .all(|z| {
            quelle.contains(&z)
                || z.split(". ")
                    .all(|s| quelle.contains(s.trim_end_matches('.')))
        })
}

fn alterswerte(figur: &Figur) -> BTreeSet<u32> {
    [
        figur.eintrag.feld("alter_angabe"),
        figur.kopf.alter.as_deref(),
    ]
    .into_iter()
    .flatten()
    .flat_map(alter_aus)
    .map(|a| a.wert)
    .collect()
}

fn jahr(iso: &str) -> &str {
    iso.split('-').next().unwrap_or(iso)
}

/// Verglichen wird, was beide Angaben nennen: zwei volle Daten ganz, sonst
/// das Jahr.
fn geburt_widerspricht(a: &str, b: &str) -> bool {
    let laenge = a.len().min(b.len());
    a.get(..laenge) != b.get(..laenge)
}

/// Steht jeder Alterswert von `andere`, samt genanntem Jahr, auch in
/// `eigene`? Ohne Alterswert in `andere` passt nur, wenn beide keinen haben.
fn alter_passt(eigene: &str, andere: &str) -> bool {
    let (eigene, andere) = (alter_aus(eigene), alter_aus(andere));
    if andere.is_empty() {
        return eigene.is_empty();
    }
    andere.iter().all(|a| {
        eigene
            .iter()
            .any(|e| e.wert == a.wert && (a.jahr.is_none() || e.jahr == a.jahr))
    })
}

/// Spalte der CSV und der Feldname, der ihr in der Figurendatei entspricht.
const TEXTSPALTEN: [(&str, &str); 4] = [
    ("Ziele_und_Motivation", "Motivation"),
    ("Eigenschaften", "Eigenarten"),
    ("Geschichte", "Hintergrund"),
    ("Entwicklung", "Entwicklung"),
];

/// Ergänzt die Figuren aus der CSV. Gefüllt werden nur leere Felder.
pub fn csv_einarbeiten(
    figuren: &mut Vec<Figur>,
    datei: &Csvdatei,
    dateiname: &str,
    figurendatei: &str,
    prot: &mut Protokoll,
) {
    for spalte in &datei.kopf {
        let bekannt = ["Namen", "Typ", "Alter", "Konflikt", "Aussehen"].contains(&spalte.as_str())
            || TEXTSPALTEN.iter().any(|(s, _)| s == spalte);
        if !bekannt {
            prot.merke("CSV: unbekannte Spalte", spalte.clone());
        }
    }
    let mut getroffen = BTreeSet::new();
    for zeile in &datei.zeilen {
        let kopf = quellen::teile_ueberschrift(&zeile.name);
        let quelle = format!("{dateiname}#{}", zeile.nr);
        let i = match finde(figuren, &kopf.name) {
            Some(i) => {
                let name = &figuren[i].eintrag.name;
                if vereinheitlicht(name) != vereinheitlicht(&kopf.name) {
                    prot.merke(
                        "Namensabweichung zwischen CSV und Figurendatei",
                        format!("{name} / {} ({quelle})", kopf.name),
                    );
                }
                figuren[i].eintrag.quellen.push(quelle.clone());
                i
            }
            None => {
                prot.merke("CSV-Zeile ohne Figur", format!("{} ({quelle})", kopf.name));
                let mut eintrag = Eintrag::neu(Typ::Figur, &kopf.name, quelle.clone());
                eintrag.setze("geburt", kopf.geburt.as_deref().unwrap_or(""));
                eintrag.setze("tod", kopf.tod.as_deref().unwrap_or(""));
                figuren.push(Figur {
                    eintrag,
                    kopf: kopf.clone(),
                    quelltext: String::new(),
                    labels: Vec::new(),
                    ohne_platz: Vec::new(),
                    verlaufskandidaten: Vec::new(),
                    nicht_verschoben: Vec::new(),
                });
                figuren.len() - 1
            }
        };
        if !getroffen.insert(i) {
            prot.merke(
                "Mehrere CSV-Zeilen zu einer Figur",
                format!("{} ({quelle})", kopf.name),
            );
        }
        zeile_einarbeiten(&mut figuren[i], zeile, &quelle, figurendatei, prot);
    }
    for (i, figur) in figuren.iter().enumerate() {
        if !getroffen.contains(&i) {
            prot.merke("Figur ohne CSV-Zeile", figur.eintrag.name.clone());
        }
    }
}

fn zeile_einarbeiten(
    figur: &mut Figur,
    zeile: &quellen::CsvZeile,
    quelle: &str,
    figurendatei: &str,
    prot: &mut Protokoll,
) {
    let name = figur.eintrag.name.clone();
    let gefuellt = |prot: &mut Protokoll, feld: &str| {
        prot.merke(
            "Leeres Feld aus der CSV gef\u{fc}llt",
            format!("{name}: {feld}"),
        );
    };

    let art = zeile.wert("Typ");
    if !figur.eintrag.setze("art", art) {
        match figur.eintrag.feld("art") {
            Some(alt) if !art.is_empty() && vereinheitlicht(alt) != vereinheitlicht(art) => {
                prot.widerspruch(&name, "art", (figurendatei, alt), (quelle, art));
            }
            _ => {}
        }
    } else {
        gefuellt(prot, "art");
    }

    // Die erste Zeile ist die Altersangabe, weiterer Text ist angehängt.
    // Auch dort stehende Angaben zu Alter und Geburt zählen.
    let zelle = zeile.wert("Alter");
    let (erste, anhang) = zelle.split_once('\n').unwrap_or((zelle, ""));
    let (erste, anhang) = (erste.trim(), anhang.trim());
    if !anhang.is_empty() {
        prot.merke(
            "CSV: Alter-Zelle mit angeh\u{e4}ngtem Flie\u{df}text",
            format!("{name} ({quelle})"),
        );
        if !enthalten(&figur.quelltext, anhang) {
            ergaenze(figur, "Alter", anhang, prot);
        }
    }
    let weitere: Vec<&str> = anhang.lines().filter_map(altersangabe).collect();
    let angaben: Vec<&str> = std::iter::once(erste)
        .chain(weitere.iter().copied())
        .filter(|a| !a.is_empty())
        .collect();
    let alt = figur.eintrag.feld("alter_angabe").map(str::to_string);
    match alt {
        None if !angaben.is_empty() => {
            figur.eintrag.setze("alter_angabe", &angaben.join(" - "));
            gefuellt(prot, "alter_angabe");
        }
        Some(alt) if !angaben.is_empty() => {
            let abweichend: Vec<&str> = angaben
                .iter()
                .copied()
                .filter(|a| vereinheitlicht(&alt) != vereinheitlicht(a))
                // Eine Folgezeile ohne Alterswert nennt nur die Geburt.
                .filter(|a| *a == erste || !alter_aus(a).is_empty())
                .filter(|a| !alter_passt(&alt, a))
                .collect();
            if !abweichend.is_empty() {
                prot.widerspruch(
                    &name,
                    "Alter",
                    (figurendatei, &alt),
                    (quelle, &abweichend.join(" - ")),
                );
            } else if vereinheitlicht(&alt) != vereinheitlicht(erste) {
                prot.merke("CSV: Alter anders formuliert", format!("{name} ({quelle})"));
            }
        }
        _ => {}
    }
    for g in angaben.iter().filter_map(|a| geburt_aus(a)) {
        match figur.eintrag.feld("geburt") {
            None => {
                figur.eintrag.setze("geburt", &g.iso);
                gefuellt(prot, "geburt");
            }
            Some(alt) if geburt_widerspricht(alt, &g.iso) => {
                prot.widerspruch(&name, "geburt", (figurendatei, alt), (quelle, &g.iso));
            }
            Some(_) => {}
        }
    }

    // Die Spalte "Konflikt" trägt die Rolle aus der Überschrift.
    let konflikt = zeile.wert("Konflikt");
    if !konflikt.is_empty() {
        if figur.eintrag.setze("rolle", konflikt) {
            gefuellt(prot, "rolle");
        } else {
            // Lebensdaten werden wie in der Überschrift herausgezogen.
            let hier = quellen::teile_ueberschrift(&format!("x - {konflikt}")).rolle;
            let alt = figur.eintrag.feld("rolle").unwrap_or("");
            if vereinheitlicht(hier.as_deref().unwrap_or("")) != vereinheitlicht(alt) {
                prot.widerspruch(&name, "rolle", (figurendatei, alt), (quelle, konflikt));
            }
        }
    }

    for (spalte, label) in TEXTSPALTEN {
        let wert = zeile.wert(spalte);
        if wert.is_empty() {
            continue;
        }
        if enthalten(&figur.quelltext, wert) {
            prot.merke(
                "CSV-Text steht schon in der Figurendatei",
                format!("{name}: {spalte}"),
            );
            continue;
        }
        let feld = figur.labels.iter().any(|l| l.starts_with(label));
        // Für die Geschichte ist auch Fließtext ohne Feldnamen das Gegenstück.
        let prosa = spalte == "Geschichte"
            && figur
                .eintrag
                .freitext
                .lines()
                .any(|z| !z.trim().is_empty() && !z.starts_with("**"));
        if feld || prosa {
            prot.widerspruch(
                &name,
                spalte,
                (figurendatei, "anderer Wortlaut"),
                (quelle, wert),
            );
        } else {
            ergaenze(figur, spalte, wert, prot);
        }
    }
    if !zeile.wert("Aussehen").is_empty() {
        prot.merke("CSV: Spalte Aussehen gef\u{fc}llt", name.clone());
    }
}

/// Eine Folgezeile, die selbst Alter oder Geburt angibt: eine Zahl allein,
/// vor Klammer, Komma, Strich oder `Jahre`, oder eine Geburtsangabe am
/// Zeilenanfang bzw. in einer kurzen Zeile. Fließtext zählt nicht.
fn altersangabe(zeile: &str) -> Option<&str> {
    let zeile = zeile.trim().trim_start_matches(['-', '*', '(', ' ']);
    let ziffern = zeile.chars().take_while(char::is_ascii_digit).count();
    let danach = zeile[ziffern..].trim_start();
    let alter = (1..4).contains(&ziffern)
        && (danach.is_empty()
            || danach.starts_with(['(', ',', '-'])
            || danach.starts_with("Jahre"));
    let geburt =
        geburt_aus(zeile).is_some() && (zeile.starts_with("geb") || zeile.chars().count() <= 80);
    (alter || geburt).then_some(zeile)
}

/// Hängt Text, der nur in der CSV steht, an den Freitext an.
fn ergaenze(figur: &mut Figur, spalte: &str, wert: &str, prot: &mut Protokoll) {
    let text = &mut figur.eintrag.freitext;
    if !text.is_empty() {
        text.push_str("\n\n");
    }
    let _ = write!(text, "**{spalte}** (aus der CSV): {wert}");
    prot.merke(
        "CSV-Text in den Freitext erg\u{e4}nzt",
        format!("{}: {spalte}", figur.eintrag.name),
    );
}

/// Prüft jede Figur für sich: Altersangaben, fehlende Felder, Sonderfälle.
pub fn figuren_pruefen(figuren: &[Figur], figurendatei: &str, prot: &mut Protokoll) {
    for figur in figuren {
        let e = &figur.eintrag;
        let name = e.name.clone();
        let angabe = e.feld("alter_angabe");
        let geburt = e.feld("geburt");
        let werte = angabe.map(alter_aus).unwrap_or_default();
        let kategorie = match geburt {
            Some(g) if g.len() == 10 => "Alter: Geburtsdatum mit Tag",
            Some(_) => "Alter: nur Geburtsjahr",
            None if werte.iter().any(|a| a.jahr.is_some()) => {
                "Alter: ohne Geburtsdatum, mit Bezugsjahr"
            }
            None if angabe.is_some() => "Alter: ohne Geburtsdatum und ohne Bezugsjahr",
            None => "Alter: keine Angabe",
        };
        prot.merke(
            kategorie,
            match angabe {
                Some(a) => format!("{name}: {a}"),
                None => name.clone(),
            },
        );
        if let (Some(kopf), Some(angabe)) = (e.feld("alter_ueberschrift"), angabe)
            && !alter_passt(angabe, kopf)
        {
            prot.widerspruch(
                &name,
                "Alter",
                ("\u{dc}berschrift", kopf),
                ("Feld Alter", angabe),
            );
        }
        if let (Some(g), Some(angabe)) = (geburt, angabe) {
            if let Some(feld) = geburt_aus(angabe)
                && geburt_widerspricht(g, &feld.iso)
            {
                prot.widerspruch(
                    &name,
                    "geburt",
                    ("\u{dc}berschrift", g),
                    ("Feld Alter", &feld.iso),
                );
            }
            if let Ok(g) = jahr(g).parse::<i64>() {
                for a in &werte {
                    // Je nach Geburtstag ist das Alter die Differenz oder
                    // eins weniger.
                    if let Some(j) = a.jahr
                        && !(0..=1).contains(&(i64::from(j) - g - i64::from(a.wert)))
                    {
                        prot.widerspruch(
                            &name,
                            "Alter und Geburtsjahr",
                            (figurendatei, &format!("geboren {g}")),
                            (figurendatei, &format!("{} im Jahr {j}", a.wert)),
                        );
                    }
                }
            }
        }
        for feld in ["art", "beruf", "wohnort", "herkunft"] {
            if e.feld(feld).is_none() {
                prot.merke(
                    match feld {
                        "art" => "Figur ohne art",
                        "beruf" => "Figur ohne beruf",
                        "wohnort" => "Figur ohne wohnort",
                        _ => "Figur ohne herkunft",
                    },
                    name.clone(),
                );
            }
        }
        if e.entwurf {
            prot.merke("Figur aus Sammelabsatz (Entwurf)", name.clone());
            if ["die ", "der ", "das "].iter().any(|a| name.starts_with(a)) {
                prot.merke("Figur ohne Eigennamen", name.clone());
            }
        }
        if mehrere_figuren(&name) {
            prot.merke("Mehrere Figuren in einem Eintrag", name.clone());
        }
        for label in &figur.ohne_platz {
            prot.merke("Feld ohne Formularplatz", label.clone());
        }
        for label in &figur.nicht_verschoben {
            prot.merke(
                "Feld blieb im Freitext (Folgezeilen, Zusatz oder doppelt)",
                format!("{name}: {label}"),
            );
        }
        for feld in &figur.verlaufskandidaten {
            prot.merke(
                "Verlaufskandidat",
                format!("{name}: {feld}: {}", e.feld(feld).unwrap_or("")),
            );
        }
        for zeile in &e.verlauf {
            prot.merke("Verlaufszeile", format!("{name}: {zeile}"));
            if zeile.matches('|').count() > 2 {
                prot.merke(
                    "Verlaufszeile mit weiterem Trennzeichen im Wert",
                    format!("{name}: {zeile}"),
                );
            }
        }
    }
}

/// Wandelt die Lexikoneinträge um und zählt, was der Fließtext hergibt.
pub fn lexikon_eintraege(lex: &Lexikon, datei: &str, prot: &mut Protokoll) -> Vec<Eintrag> {
    let mut aus = Vec::new();
    for roh in &lex.eintraege {
        let (name, aliase) = quellen::name_und_aliase(&roh.titel);
        let mut e = Eintrag::neu(roh.typ, &name, format!("{datei}#L{}", roh.zeile));
        e.aliase = aliase;
        e.setze("kategorie", &roh.kategorie);
        e.typ_pruefen = roh.pruefen;
        e.kalender = roh.kalender;
        // Die eigene Überschrift steht nicht im Rumpf, ein fetter Name schon.
        e.freitext = eintrag::freitext(roh.rumpf.iter().map(|z| z.text.as_str()));
        if e.freitext.is_empty() {
            prot.merke("Eintrag ohne Text", name.clone());
        }
        if e.typ_pruefen {
            prot.merke("Typ pr\u{fc}fen", format!("{name} ({})", roh.kategorie));
        }
        if roh.typ == Typ::Gruppe
            && (e.freitext.contains("Sitz:") || e.freitext.contains("Sitz in"))
        {
            prot.merke("Gruppe: Flie\u{df}text nennt einen Sitz", name.clone());
        }
        if matches!(roh.typ, Typ::Regel | Typ::Ereignis) {
            let mit_jahr = format!("{} {}", roh.titel, e.freitext)
                .split(|c: char| !c.is_ascii_digit())
                .any(|w| w.len() == 4 && (w.starts_with('1') || w.starts_with('2')));
            if mit_jahr {
                prot.merke(
                    match roh.typ {
                        Typ::Regel => "Regel: Text nennt eine Jahreszahl",
                        _ => "Ereignis: Text nennt eine Jahreszahl",
                    },
                    name.clone(),
                );
            }
        }
        // Datumsangaben im Weltkalender stehen in der Überschrift.
        if roh.typ == Typ::Ereignis && roh.titel.contains("Monats") {
            prot.merke(
                "Ereignis: \u{dc}berschrift nennt Tag und Monat",
                name.clone(),
            );
        }
        if name.contains(" - ") || name.contains(" --- ") {
            prot.merke(
                "Lexikon: Zusatz der \u{dc}berschrift bleibt im Namen",
                format!("{} / {name}", roh.typ.name()),
            );
        }
        aus.push(e);
    }
    for u in &lex.nicht_uebernommen {
        prot.merke(
            "Nicht \u{fc}bernommen (Lexikon)",
            format!(
                "{datei}#L{} [{}] {}: {}",
                u.zeile, u.kategorie, u.grund, u.text
            ),
        );
    }
    for k in &lex.unbekannte_kategorien {
        prot.merke("Unbekannte Kategorie", k.clone());
    }
    aus
}

/// Erstes Wikilink-Ziel einer Zeile mit dem Rest dahinter.
fn erster_link(text: &str) -> Option<(&str, &str, &str)> {
    let auf = text.find("[[")?;
    let zu = auf + text[auf..].find("]]")?;
    let innen = &text[auf + 2..zu];
    let (ziel, titel) = innen.split_once('|').unwrap_or((innen, innen));
    Some((ziel.trim_end_matches('\\'), titel, &text[zu + 2..]))
}

/// Altersangaben einer Beschreibung: ganze Kommateile wie `40` oder `40 Jahre`.
fn alter_in_beschreibung(text: &str) -> Vec<u32> {
    text.split(',')
        .filter_map(|teil| {
            let teil = teil.trim();
            let teil = teil.strip_suffix(" Jahre").unwrap_or(teil);
            teil.parse().ok()
        })
        .collect()
}

/// Vergleicht Alterswerte der Schnellreferenz mit der Figur. Kennt die Figur
/// selbst kein Alter, wird die Angabe gemeldet, statt wegzufallen.
fn alter_der_referenz(
    figur: &Figur,
    alter: &[u32],
    angabe: &str,
    quelle: &str,
    figurendatei: &str,
    prot: &mut Protokoll,
) {
    if alter.is_empty() {
        return;
    }
    let name = &figur.eintrag.name;
    let bekannt = alterswerte(figur);
    if bekannt.is_empty() {
        prot.merke(
            "Angabe nur in anderer Quelle",
            format!("{name}: {angabe} ({quelle})"),
        );
    } else if alter.iter().any(|a| !bekannt.contains(a)) {
        let hier = figur.eintrag.feld("alter_angabe").unwrap_or("");
        prot.abweichung(name, "Alter", (figurendatei, hier), (quelle, angabe));
    }
}

/// Meint der Name mehrere Figuren? Erkannt werden "und", "Ehepaar" und
/// Gruppen wie "die beiden" oder "die drei".
fn mehrere_figuren(name: &str) -> bool {
    name.contains(" und ")
        || name.contains("Ehepaar")
        || ["die beiden ", "die zwei ", "die drei "]
            .iter()
            .any(|a| name.starts_with(a))
}

/// Gleicht die Schnellreferenz des Lexikons mit den Figuren ab.
pub fn referenzen_pruefen(
    figuren: &[Figur],
    referenzen: &[Referenz],
    datei: &str,
    figurendatei: &str,
    prot: &mut Protokoll,
) {
    for r in referenzen {
        let quelle = format!("{datei}#L{}", r.zeile);
        let mut text = format!("{quelle}: {}", r.text);
        for z in &r.rumpf {
            text.push(' ');
            text.push_str(&z.text);
        }
        prot.merke(
            "Nicht \u{fc}bernommen (Schnellreferenz, nur Abgleich)",
            text,
        );
        for z in &r.rumpf {
            for (i, angabe) in nennungen(figuren, &z.text) {
                let figur = &figuren[i];
                let alter: Vec<u32> = alter_aus(&angabe).iter().map(|a| a.wert).collect();
                let quelle = format!("{datei}#L{}", z.nr);
                alter_der_referenz(figur, &alter, &angabe, &quelle, figurendatei, prot);
            }
        }
        let (anker, titel, rest) = match erster_link(&r.text) {
            Some((ziel, titel, rest)) if !r.ueberschrift => {
                (ziel.split_once('#').map(|(_, a)| a), titel, rest)
            }
            _ => (None, r.text.as_str(), ""),
        };
        let nach_anker = anker.and_then(|a| {
            figuren
                .iter()
                .position(|f| f.quelltext.lines().next() == Some(a))
        });
        if anker.is_some() && nach_anker.is_none() {
            prot.merke(
                "Schnellreferenz: Verweis passt zu keiner \u{dc}berschrift",
                format!("{quelle}: {titel}"),
            );
        }
        let gefunden = nach_anker.or_else(|| finde(figuren, titel)).or_else(|| {
            let anfang = format!("{} ", vereinheitlicht(titel));
            figuren
                .iter()
                .position(|f| vereinheitlicht(&f.eintrag.name).starts_with(&anfang))
        });
        let Some(i) = gefunden else {
            prot.merke(
                "Schnellreferenz-Eintrag ohne Figur",
                format!("{quelle}: {titel}"),
            );
            continue;
        };
        for alter in alter_in_beschreibung(rest.trim_start_matches([' ', '-'])) {
            alter_der_referenz(
                &figuren[i],
                &[alter],
                &alter.to_string(),
                &quelle,
                figurendatei,
                prot,
            );
        }
    }
}

/// Namen, unter denen eine Figur in anderen Dateien gesucht wird.
fn suchnamen(name: &str) -> BTreeSet<&str> {
    [name, ohne_titel(name)]
        .into_iter()
        .filter(|n| {
            n.starts_with(char::is_uppercase) && (n.contains(' ') || n.chars().count() >= 6)
        })
        .collect()
}

/// Alter und Geburtsangabe direkt hinter einem Namen.
fn angabe_hinter(rest: &str) -> Option<&str> {
    let rest = rest.trim_start_matches('*').trim_start();
    if let Some(innen) = rest.strip_prefix('(') {
        return Some(&innen[..innen.find(')').unwrap_or(innen.len())]);
    }
    let nach = rest.strip_prefix(", ")?;
    let ziffern = nach.chars().take_while(char::is_ascii_digit).count();
    let danach = &nach[ziffern..];
    ((1..4).contains(&ziffern) && (danach.starts_with(" Jahre alt") || danach.starts_with(',')))
        .then(|| &nach[..ziffern])
}

/// Figuren, hinter deren Namen in der Zeile eine Angabe steht.
fn nennungen(figuren: &[Figur], zeile: &str) -> Vec<(usize, String)> {
    let mut aus = Vec::new();
    for (i, figur) in figuren.iter().enumerate() {
        for name in suchnamen(&figur.eintrag.name) {
            for (ab, _) in zeile.match_indices(name) {
                let davor = zeile[..ab].chars().next_back();
                if davor.is_some_and(char::is_alphanumeric) {
                    continue;
                }
                if let Some(a) = angabe_hinter(&zeile[ab + name.len()..]) {
                    aus.push((i, a.to_string()));
                }
            }
        }
    }
    aus
}

/// Durchsucht eine Vergleichsdatei nach Alter und Geburt der Figuren: Felder
/// `Alter` unter einer passenden Überschrift und Angaben hinter dem Namen.
pub fn vergleich_pruefen(
    figuren: &[Figur],
    dateiname: &str,
    text: &str,
    figurendatei: &str,
    prot: &mut Protokoll,
) {
    let mut unter: Option<usize> = None;
    let mut gesehen = BTreeSet::new();
    // Ein leeres Feld `Alter`, dessen Wert in einer Folgezeile steht.
    let mut wartet = false;
    for z in quellen::zeilen(text) {
        let mut angaben: Vec<(usize, String)> = Vec::new();
        if let Some((_, titel)) = quellen::ueberschrift(&z.text) {
            unter = finde(figuren, &quellen::teile_ueberschrift(titel).name);
            wartet = false;
        }
        if let Some(i) = unter {
            match quellen::feldzeile(&z.text) {
                Some(feld) => {
                    wartet = feld.label == "Alter" && feld.wert.is_empty();
                    if feld.label == "Alter" && !wartet {
                        angaben.push((i, feld.wert.to_string()));
                    }
                }
                None if wartet && !z.text.trim().is_empty() => {
                    angaben.push((i, z.text.trim().to_string()));
                    wartet = false;
                }
                None => {}
            }
        }
        angaben.extend(nennungen(figuren, &z.text));
        for (i, angabe) in angaben {
            let geburt = geburt_aus(&angabe);
            let alter: Vec<u32> = alter_aus(&angabe).iter().map(|a| a.wert).collect();
            if (geburt.is_none() && alter.is_empty()) || !gesehen.insert((i, z.nr, angabe.clone()))
            {
                continue;
            }
            let figur = &figuren[i];
            let name = &figur.eintrag.name;
            let quelle = format!("{dateiname}#L{}", z.nr);
            prot.merke(
                "Vergleich: Angabe gepr\u{fc}ft",
                format!("{name} ({quelle})"),
            );
            let bekannt = alterswerte(figur);
            let eigene = figur.eintrag.feld("geburt");
            let hier = figur.eintrag.feld("alter_angabe").unwrap_or("");
            match (&geburt, eigene) {
                (Some(g), Some(e)) if geburt_widerspricht(e, &g.iso) => {
                    prot.widerspruch(
                        name,
                        "geburt",
                        (figurendatei, &format!("{e} (Alter: {hier})")),
                        (&quelle, &angabe),
                    );
                    continue;
                }
                (Some(_), None) => {
                    prot.merke(
                        "Angabe nur in anderer Quelle",
                        format!("{name}: {angabe} ({quelle})"),
                    );
                }
                _ => {}
            }
            if !alter.is_empty() {
                if bekannt.is_empty() {
                    prot.merke(
                        "Angabe nur in anderer Quelle",
                        format!("{name}: {angabe} ({quelle})"),
                    );
                } else if alter.iter().any(|a| !bekannt.contains(a)) {
                    prot.abweichung(name, "Alter", (figurendatei, hier), (&quelle, &angabe));
                }
            }
        }
    }
}

/// Namen, die mehrfach vorkommen: im Lexikon oder als Figur und Lexikon.
pub fn doppelte_namen(figuren: &[Figur], lexikon: &[Eintrag], prot: &mut Protokoll) {
    let mut nach_name: BTreeMap<String, BTreeSet<usize>> = BTreeMap::new();
    for (i, e) in lexikon.iter().enumerate() {
        for name in std::iter::once(&e.name).chain(&e.aliase) {
            nach_name
                .entry(vereinheitlicht(name))
                .or_default()
                .insert(i);
        }
    }
    for (name, treffer) in &nach_name {
        if treffer.len() > 1 {
            let orte: Vec<String> = treffer
                .iter()
                .map(|i| format!("{} {}", lexikon[*i].typ.name(), lexikon[*i].quellen[0]))
                .collect();
            prot.merke(
                "Namensgleiche Lexikoneintr\u{e4}ge",
                format!("{name}: {}", orte.join(", ")),
            );
        }
    }
    for e in lexikon {
        if figuren
            .iter()
            .any(|f| gleiche_figur(&f.eintrag.name, &e.name))
        {
            prot.merke(
                "Figur auch als Lexikoneintrag",
                format!("{} ({} {})", e.name, e.typ.name(), e.quellen[0]),
            );
        }
    }
}

/// Kern eines Namens: ohne Klammerzusatz, Titel und Artikel.
fn namenskern(name: &str) -> String {
    let name = name.split(" (").next().unwrap_or(name);
    let kern = vereinheitlicht(ohne_titel(name));
    ["der ", "die ", "das "]
        .iter()
        .find_map(|a| kern.strip_prefix(a))
        .map_or_else(|| kern.clone(), str::to_string)
}

/// Meint der Lexikonname die Figur? Auch eine Kurzform vom Anfang des
/// Figurennamens zählt, wenn sie lang genug ist.
fn gleiche_figur(figur: &str, lexikon: &str) -> bool {
    let (figur, lexikon) = (namenskern(figur), namenskern(lexikon));
    figur == lexikon || (lexikon.chars().count() >= 12 && figur.starts_with(&format!("{lexikon} ")))
}

/// Alle Wikilink-Ziele eines Textes.
fn linkziele(text: &str) -> Vec<&str> {
    let mut aus = Vec::new();
    let mut rest = text;
    while let Some((ziel, _, danach)) = erster_link(rest) {
        aus.push(ziel.trim());
        rest = danach;
    }
    aus
}

/// Zählt Wiki-Links und prüft, ob ihr Ziel ein umgewandelter Eintrag ist.
pub fn wikilinks(
    texte: &[(&str, &str)],
    importiert: &[&str],
    figuren: &[Figur],
    lexikon: &[Eintrag],
    ueberschriften: &[&str],
    seiten: &BTreeSet<String>,
    prot: &mut Protokoll,
) {
    let mut namen: BTreeSet<String> = ueberschriften.iter().map(|u| vereinheitlicht(u)).collect();
    for e in figuren.iter().map(|f| &f.eintrag).chain(lexikon) {
        namen.extend(
            std::iter::once(&e.name)
                .chain(&e.aliase)
                .map(|n| vereinheitlicht(n)),
        );
    }
    for (datei, text) in texte {
        for ziel in linkziele(text) {
            let (seite, anker) = ziel.split_once('#').unwrap_or((ziel, ""));
            let gesucht = if anker.is_empty() { seite } else { anker };
            let eintrag = format!("{datei}: {ziel}");
            let intern = seite.is_empty() || importiert.contains(&seite);
            let liste = if (intern || anker.is_empty()) && namen.contains(&vereinheitlicht(gesucht))
            {
                "Wiki-Link mit passendem Eintrag"
            } else if !intern
                && seiten.contains(&vereinheitlicht(seite.rsplit('/').next().unwrap_or(seite)))
            {
                "Wiki-Link auf eine nicht importierte Datei"
            } else {
                "Wiki-Link ohne passenden Eintrag"
            };
            prot.merke(liste, eintrag);
        }
    }
}

/// Zahlen einer Quelle. `gesamt` ist unabhängig vom Zerleger aus den
/// Rohzeilen gezählt und muss `umgewandelt + nicht` ergeben, und keine Zeile
/// darf ohne Zuordnung sein.
#[derive(Debug)]
pub struct Quellenzahl {
    pub name: String,
    pub gesamt: usize,
    pub umgewandelt: usize,
    pub nicht: usize,
    pub textbloecke: usize,
    pub offene_zeilen: Vec<usize>,
}

impl Quellenzahl {
    pub fn ok(&self) -> bool {
        self.gesamt == self.umgewandelt + self.nicht && self.offene_zeilen.is_empty()
    }
}

/// Schreibt je Eintrag eine Datei unter `almanach/<typ>/<kennung>.md`.
/// Vorhandene Dateien werden nie überschrieben.
pub fn schreibe<'a>(
    ordner: &Path,
    eintraege: impl IntoIterator<Item = &'a Eintrag>,
    prot: &mut Protokoll,
) -> Result<usize, String> {
    let almanach = ordner.join("almanach");
    let mut kennungen = Kennungen::default();
    let mut anzahl = 0;
    for typ in Typ::ALLE {
        let pfad = almanach.join(typ.ordner());
        fs::create_dir_all(&pfad).map_err(|e| format!("{}: {e}", pfad.display()))?;
    }
    for e in eintraege {
        let (kennung, doppelt) = kennungen.vergib(e.typ, &e.name);
        if doppelt {
            prot.merke(
                "Kennungskollision",
                format!("{}/{kennung} ({})", e.typ.ordner(), e.quellen[0]),
            );
        }
        let pfad = almanach.join(e.typ.ordner()).join(format!("{kennung}.md"));
        fs::File::create_new(&pfad)
            .and_then(|mut f| f.write_all(e.als_markdown().as_bytes()))
            .map_err(|e| format!("{}: {e}", pfad.display()))?;
        anzahl += 1;
    }
    Ok(anzahl)
}

fn kurz(text: &str) -> String {
    let t = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match t.char_indices().nth(200) {
        Some((i, _)) => format!("{} [gek\u{fc}rzt]", &t[..i]),
        None => t,
    }
}

/// Füllgrad je Typ: wie viele Einträge ein Feld tragen.
pub fn fuellgrad(eintraege: &[&Eintrag]) -> BTreeMap<Typ, (usize, BTreeMap<&'static str, usize>)> {
    let mut aus: BTreeMap<Typ, (usize, BTreeMap<&'static str, usize>)> = BTreeMap::new();
    for e in eintraege {
        let (anzahl, felder) = aus.entry(e.typ).or_default();
        *anzahl += 1;
        let mut namen: Vec<&'static str> = e.felder.iter().map(|(n, _)| *n).collect();
        namen.push("name");
        for (name, gesetzt) in [
            ("aliase", !e.aliase.is_empty()),
            ("freitext", !e.freitext.is_empty()),
            ("verlauf", !e.verlauf.is_empty()),
            ("typ_pruefen", e.typ_pruefen),
            ("kalender", e.kalender),
        ] {
            if gesetzt {
                namen.push(name);
            }
        }
        for name in namen {
            *felder.entry(name).or_default() += 1;
        }
    }
    aus
}

pub fn auswertung(quellen: &[Quellenzahl], eintraege: &[&Eintrag], prot: &Protokoll) -> String {
    let mut a = String::from("# Auswertung des Imports\n\n## Quellen\n\n");
    a.push_str(
        "| Quelle | Eintr\u{e4}ge | umgewandelt | nicht \u{fc}bernommen | \
         Textbl\u{f6}cke | Zeilen ohne Zuordnung | Pr\u{fc}fsumme |\n\
         |---|---|---|---|---|---|---|\n",
    );
    for q in quellen {
        let _ = writeln!(
            a,
            "| {} | {} | {} | {} | {} | {} | {} |",
            q.name,
            q.gesamt,
            q.umgewandelt,
            q.nicht,
            q.textbloecke,
            q.offene_zeilen.len(),
            if q.ok() { "ok" } else { "FEHLER" }
        );
    }
    a.push_str("\n## Eintr\u{e4}ge und F\u{fc}llgrad je Typ\n");
    let grade = fuellgrad(eintraege);
    for typ in Typ::ALLE {
        let Some((anzahl, felder)) = grade.get(&typ) else {
            let _ = writeln!(a, "\n### {}: 0", typ.name());
            continue;
        };
        let _ = writeln!(a, "\n### {}: {anzahl}\n", typ.name());
        for (feld, n) in felder {
            let _ = writeln!(a, "- {feld}: {n} ({} %)", n * 100 / anzahl);
        }
    }
    for (titel, befunde) in [
        ("Widerspr\u{fc}che", &prot.widersprueche),
        ("Abweichungen mit offenem Zeitpunkt", &prot.pruefen),
    ] {
        let _ = writeln!(a, "\n## {titel}: {}\n", befunde.len());
        for b in befunde {
            let _ = writeln!(
                a,
                "- {} / {}: {} = {} | {} = {}",
                b.eintrag,
                b.feld,
                b.links.0,
                kurz(&b.links.1),
                b.rechts.0,
                kurz(&b.rechts.1)
            );
        }
    }
    a.push_str("\n## Listen\n");
    for (titel, eintraege) in &prot.listen {
        let _ = writeln!(a, "\n### {titel}: {}\n", eintraege.len());
        let mut gruppen: BTreeMap<&str, usize> = BTreeMap::new();
        for e in eintraege {
            *gruppen.entry(e).or_default() += 1;
        }
        for (e, n) in gruppen {
            if n > 1 {
                let _ = writeln!(a, "- {} ({n} mal)", kurz(e));
            } else {
                let _ = writeln!(a, "- {}", kurz(e));
            }
        }
    }
    a
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::quellen::{lies_csv, lies_figuren, lies_lexikon};

    fn figuren(text: &str) -> Vec<Figur> {
        lies_figuren(text)
            .figuren
            .iter()
            .map(|r| eintrag::figur_aus(r, "F"))
            .collect()
    }

    #[test]
    fn csv_meldet_widerspruch_statt_zu_ueberschreiben() {
        let mut f = figuren(
            "### Mia Probe - Gast\n\n**Alter**: 30\n**Rasse**: Mensch\n\n\
             **Eigenarten**: summt.\n\n### Bo Ohne\n",
        );
        let csv = lies_csv(
            "Namen,Typ,Alter,Eigenschaften,Konflikt,Entwicklung\n\
             Mia Probe,Zwerg,31,summt.,Gast,w\u{e4}chst.\nNeu Dazu,Elf,,,,\n",
        )
        .expect("CSV");
        let mut p = Protokoll::default();
        csv_einarbeiten(&mut f, &csv, "C", "F", &mut p);
        assert_eq!(f[0].eintrag.feld("art"), Some("Mensch"));
        assert_eq!(f[0].eintrag.feld("alter_angabe"), Some("30"));
        let felder: Vec<&str> = p.widersprueche.iter().map(|b| b.feld.as_str()).collect();
        assert_eq!(felder, ["art", "Alter"]);
        assert_eq!(p.widersprueche[0].links, ("F".into(), "Mensch".into()));
        assert_eq!(p.widersprueche[0].rechts, ("C#1".into(), "Zwerg".into()));
        assert!(
            f[0].eintrag
                .freitext
                .ends_with("**Entwicklung** (aus der CSV): w\u{e4}chst.")
        );
        assert_eq!(f.len(), 3);
        assert_eq!(p.anzahl("CSV-Zeile ohne Figur"), 1);
        assert_eq!(p.anzahl("Figur ohne CSV-Zeile"), 1);
    }

    #[test]
    fn abweichender_text_der_csv_ist_ein_widerspruch() {
        let mut f =
            figuren("### Mia Probe\n\n**Eigenarten**: summt.\n\nSie malt.\n\n### Otto Alt\n");
        let csv = lies_csv(
            "Namen,Eigenschaften,Geschichte\nMia Probe,pfeift.,Sie webt.\nOtto Alt,,Er webt.\n",
        )
        .expect("CSV");
        let vorher = f[0].eintrag.freitext.clone();
        let mut p = Protokoll::default();
        csv_einarbeiten(&mut f, &csv, "C", "F", &mut p);
        let felder: Vec<&str> = p.widersprueche.iter().map(|b| b.feld.as_str()).collect();
        assert_eq!(felder, ["Eigenschaften", "Geschichte"]);
        assert_eq!(p.widersprueche[0].rechts, ("C#1".into(), "pfeift.".into()));
        assert_eq!(f[0].eintrag.freitext, vorher);
        // Ohne Gegenstück in der Figurendatei wird der Text ergänzt.
        assert_eq!(
            f[1].eintrag.freitext,
            "**Geschichte** (aus der CSV): Er webt."
        );
        assert_eq!(p.anzahl("CSV-Text in den Freitext erg\u{e4}nzt"), 1);
        assert_eq!(p.anzahl("CSV-Text steht schon in der Figurendatei"), 0);
    }

    #[test]
    fn leere_felder_werden_aus_der_csv_gefuellt() {
        let mut f = figuren("### Mia Probe\n");
        let csv = lies_csv("Namen,Typ,Alter,Konflikt\nMia Probe,Mensch,21 - geboren 1479,Gast\n")
            .expect("CSV");
        let mut p = Protokoll::default();
        csv_einarbeiten(&mut f, &csv, "C", "F", &mut p);
        let e = &f[0].eintrag;
        assert_eq!(e.feld("art"), Some("Mensch"));
        assert_eq!(e.feld("alter_angabe"), Some("21 - geboren 1479"));
        assert_eq!(e.feld("geburt"), Some("1479"));
        assert_eq!(e.feld("rolle"), Some("Gast"));
        assert_eq!(e.quellen, ["F#L1", "C#1"]);
        assert_eq!(p.anzahl("Leeres Feld aus der CSV gef\u{fc}llt"), 4);
        assert!(p.widersprueche.is_empty());
    }

    #[test]
    fn namensabweichung_und_doppelte_zeile_werden_gemeldet() {
        let mut f = figuren("### Magistra Mia Probe\n");
        let csv = lies_csv("Namen\nMia Probe\nMagistra Mia Probe\n").expect("CSV");
        let mut p = Protokoll::default();
        csv_einarbeiten(&mut f, &csv, "C", "F", &mut p);
        assert_eq!(f.len(), 1);
        assert_eq!(
            p.anzahl("Namensabweichung zwischen CSV und Figurendatei"),
            1
        );
        assert_eq!(p.anzahl("Mehrere CSV-Zeilen zu einer Figur"), 1);
        assert_eq!(p.anzahl("CSV-Zeile ohne Figur"), 0);
        assert_eq!(p.anzahl("Figur ohne CSV-Zeile"), 0);
    }

    #[test]
    fn angehaengter_text_in_der_alterszelle_ist_kein_widerspruch() {
        let mut f = figuren("### Mia Probe\n\n**Alter**: 30\n");
        let csv = lies_csv("Namen,Alter\nMia Probe,\"30\n\nLanger Text.\"\n").expect("CSV");
        let mut p = Protokoll::default();
        csv_einarbeiten(&mut f, &csv, "C", "F", &mut p);
        assert!(p.widersprueche.is_empty());
        assert_eq!(
            p.anzahl("CSV: Alter-Zelle mit angeh\u{e4}ngtem Flie\u{df}text"),
            1
        );
        // Text, den die Figurendatei nicht kennt, geht nicht verloren.
        assert!(
            f[0].eintrag
                .freitext
                .ends_with("**Alter** (aus der CSV): Langer Text.")
        );
    }

    #[test]
    fn vergleich_findet_anderes_geburtsjahr_und_anderes_alter() {
        let f = figuren(
            "### Mia Probe\n\n**Alter**: 30 (2000) - geboren 1970\n\n### Otto Alt\n\n**Alter**: 50\n",
        );
        let mut p = Protokoll::default();
        vergleich_pruefen(
            &f,
            "V",
            "- Mia Probe (26, Wirtin, geboren 1974)\n- **Otto Alt** (51) und Otto Alt, 50 Jahre alt\n\
             ## Otto Alt\n**Alter:** 50\n",
            "F",
            &mut p,
        );
        assert_eq!(p.widersprueche.len(), 1);
        assert_eq!(p.widersprueche[0].eintrag, "Mia Probe");
        assert_eq!(p.pruefen.len(), 1);
        assert_eq!(p.pruefen[0].eintrag, "Otto Alt");
        assert_eq!(p.anzahl("Vergleich: Angabe gepr\u{fc}ft"), 4);
    }

    #[test]
    fn alter_passt_nicht_zum_geburtsjahr() {
        let f = figuren("### Mia Probe\n\n**Alter**: 30 (2000) - geboren 1960\n");
        let mut p = Protokoll::default();
        figuren_pruefen(&f, "F", &mut p);
        assert_eq!(p.widersprueche.len(), 1);
        assert_eq!(p.anzahl("Alter: nur Geburtsjahr"), 1);
    }

    #[test]
    fn volles_datum_zweites_alter_und_rolle_werden_verglichen() {
        let mut f = figuren(
            "### Mia Probe - Wirtin\n\n**Alter**: 30 - 33 - geboren 19. Februar 1970\n\nKeine Kapit\u{e4}nin.\n",
        );
        let csv = lies_csv(
            "Namen,Alter,Konflikt\nMia Probe,30 - 34 - geboren 23. Januar 1970,Kapit\u{e4}nin\n",
        )
        .expect("CSV");
        let mut p = Protokoll::default();
        csv_einarbeiten(&mut f, &csv, "C", "F", &mut p);
        let felder: Vec<&str> = p.widersprueche.iter().map(|b| b.feld.as_str()).collect();
        assert_eq!(felder, ["Alter", "geburt", "rolle"]);
        let mut p = Protokoll::default();
        vergleich_pruefen(
            &f,
            "V",
            "## Mia Probe\n**Alter:**\n\n30 - 35\n- Mia Probe (geboren 27. Februar 1970)\n",
            "F",
            &mut p,
        );
        assert_eq!(p.pruefen.len(), 1);
        assert_eq!(p.widersprueche.len(), 1);
    }

    #[test]
    fn angehaengter_text_bleibt_auch_bei_anders_formuliertem_alter() {
        let mut f = figuren("### Mia Probe\n\n**Alter**: 40\n");
        let csv = lies_csv("Namen,Alter\nMia Probe,\"40 Jahre\n\nNur hier.\"\n").expect("CSV");
        let mut p = Protokoll::default();
        csv_einarbeiten(&mut f, &csv, "C", "F", &mut p);
        assert!(p.widersprueche.is_empty());
        assert!(f[0].eintrag.freitext.ends_with("(aus der CSV): Nur hier."));
        assert_eq!(p.anzahl("CSV: Alter anders formuliert"), 1);
    }

    #[test]
    fn folgezeilen_der_alterszelle_werden_ausgewertet() {
        let mut f = figuren("### Mia Probe\n\n**Alter**: 21\n\n### Otto Alt\n");
        let csv = lies_csv(
            "Namen,Alter\nMia Probe,\"21\n\n25 (1504)\ngeboren 1479\n3 Katzen im Haus.\"\n\
             Otto Alt,\"44\n- geboren 1460\"\n",
        )
        .expect("CSV");
        let mut p = Protokoll::default();
        csv_einarbeiten(&mut f, &csv, "C", "F", &mut p);
        assert_eq!(p.widersprueche.len(), 1);
        assert_eq!(p.widersprueche[0].rechts.1, "25 (1504)");
        assert_eq!(f[0].eintrag.feld("geburt"), Some("1479"));
        assert_eq!(f[1].eintrag.feld("geburt"), Some("1460"));
        assert_eq!(f[1].eintrag.feld("alter_angabe"), Some("44 - geboren 1460"));

        // Eine abweichende Geburt in einer Folgezeile ist ein Widerspruch.
        let csv = lies_csv("Namen,Alter\nMia Probe,\"21\ngeboren 1480\"\n").expect("CSV");
        let mut p = Protokoll::default();
        csv_einarbeiten(&mut f, &csv, "C", "F", &mut p);
        let felder: Vec<&str> = p.widersprueche.iter().map(|b| b.feld.as_str()).collect();
        assert_eq!(felder, ["geburt"]);
    }

    #[test]
    fn alter_aus_ueberschrift_und_feld_wird_verglichen() {
        let f = figuren("### Mia Probe (17)\n\n**Alter**: 30\n");
        assert_eq!(f[0].eintrag.feld("alter_angabe"), Some("30"));
        assert_eq!(f[0].eintrag.feld("alter_ueberschrift"), Some("17"));
        let mut p = Protokoll::default();
        figuren_pruefen(&f, "F", &mut p);
        assert_eq!(p.widersprueche.len(), 1);
    }

    #[test]
    fn text_neben_der_geburt_ist_kein_widerspruch_zum_feld() {
        let f = figuren("### Mia Probe (geb. 1479, am Fluss)\n\n**Alter**: 21\n");
        assert_eq!(f[0].eintrag.feld("alter_ueberschrift"), None);
        assert_eq!(f[0].eintrag.feld("rolle"), Some("am Fluss"));
        let mut p = Protokoll::default();
        figuren_pruefen(&f, "F", &mut p);
        assert!(p.widersprueche.is_empty());
    }

    #[test]
    fn beschreibung_der_schnellreferenz_wird_gelistet_und_verglichen() {
        let f = figuren("### Mia Probe\n\n**Alter**: 30\n");
        let lex = lies_lexikon(
            "## 9. Figuren - Kurz\n#### Verein Probe\nKasse: Mia Probe, 21, allein.\n",
        );
        let mut p = Protokoll::default();
        referenzen_pruefen(&f, &lex.referenzen, "L", "F", &mut p);
        assert_eq!(p.pruefen.len(), 1);
        assert_eq!(p.pruefen[0].rechts, ("L#L3".into(), "21".into()));
        let liste = &p.listen["Nicht \u{fc}bernommen (Schnellreferenz, nur Abgleich)"];
        assert!(liste[0].contains("Kasse"));
    }

    #[test]
    fn alter_der_schnellreferenz_ohne_alter_der_figur_wird_gemeldet() {
        let f = figuren("### Mia Probe\n");
        let lex = lies_lexikon(
            "## 9. Figuren - Kurz\n- [[Figuren#Mia Probe|Mia]] - Gast, 21\n#### Verein Probe\n\
             Kasse: Mia Probe, 25, allein.\n",
        );
        let mut p = Protokoll::default();
        referenzen_pruefen(&f, &lex.referenzen, "L", "F", &mut p);
        assert_eq!(
            p.listen["Angabe nur in anderer Quelle"],
            ["Mia Probe: 21 (L#L2)", "Mia Probe: 25 (L#L4)"]
        );
        assert!(p.pruefen.is_empty());
    }

    #[test]
    fn paare_und_gruppen_zaehlen_als_mehrere_figuren() {
        let f = figuren(
            "## A\n\n**Imker-Ehepaar Probe** \u{b7} **die beiden Seiler** \u{b7} \
             **die drei Harfner** \u{b7} **Mia und Otto** \u{b7} **die Imkerin** \u{b7} \
             **Dreizehn**\n",
        );
        let mut p = Protokoll::default();
        figuren_pruefen(&f, "F", &mut p);
        assert_eq!(
            p.listen["Mehrere Figuren in einem Eintrag"],
            [
                "Imker-Ehepaar Probe",
                "die beiden Seiler",
                "die drei Harfner",
                "Mia und Otto"
            ]
        );
    }

    #[test]
    fn figur_im_lexikon_auch_in_kurzform() {
        assert!(gleiche_figur("der Harfner", "Der Harfner (namenlos)"));
        assert!(gleiche_figur(
            "der Wolkenschieber am Pier",
            "Wolkenschieber"
        ));
        assert!(!gleiche_figur("Mia Probe", "Mia"));
    }

    #[test]
    fn schnellreferenz_wird_nur_abgeglichen() {
        let f = figuren("### Mia Probe - Gast\n\n**Alter**: 30\n");
        let lex = lies_lexikon(
            "## 9. Figuren - Kurz\n- [[Figuren#Mia Probe - Gast|Mia]] - Gast, 29\n\
             - [[Figuren#Falsch|Mia Probe]] - Gast\n#### Nie Da\n",
        );
        let mut p = Protokoll::default();
        referenzen_pruefen(&f, &lex.referenzen, "L", "F", &mut p);
        assert_eq!(p.pruefen.len(), 1);
        assert_eq!(
            p.anzahl("Schnellreferenz: Verweis passt zu keiner \u{dc}berschrift"),
            1
        );
        assert_eq!(p.anzahl("Schnellreferenz-Eintrag ohne Figur"), 1);
        assert!(lexikon_eintraege(&lex, "L", &mut p).is_empty());
    }

    #[test]
    fn links_werden_nach_ziel_gezaehlt() {
        let lex = lies_lexikon("## 4. Orte und Geografie\n### Au\n");
        let mut p = Protokoll::default();
        let eintraege = lexikon_eintraege(&lex, "L", &mut p);
        let seiten = BTreeSet::from(["anderes".to_string()]);
        wikilinks(
            &[("L", "[[#Au]] [[#Weg|x]] [[Anderes#Au]] [[Au]] [[Niemand]]")],
            &["Lexikon"],
            &[],
            &eintraege,
            &[],
            &seiten,
            &mut p,
        );
        assert_eq!(p.anzahl("Wiki-Link mit passendem Eintrag"), 2);
        assert_eq!(p.anzahl("Wiki-Link ohne passenden Eintrag"), 2);
        assert_eq!(p.anzahl("Wiki-Link auf eine nicht importierte Datei"), 1);
    }
}
