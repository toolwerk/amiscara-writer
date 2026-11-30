//! Das feste Formular: Eintragstypen, Figurenfelder, Datumsangaben und die
//! Ausgabe als Markdown mit Front Matter.

use std::collections::BTreeSet;

use crate::quellen::{self, FigurRoh, Kopf, Zeile};

/// Die acht Eintragstypen aus dem Umsetzungsplan.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Typ {
    Figur,
    Ort,
    Gegenstand,
    Gruppe,
    Begriff,
    Ereignis,
    Regel,
    Strang,
}

impl Typ {
    pub const ALLE: [Typ; 8] = [
        Typ::Figur,
        Typ::Ort,
        Typ::Gegenstand,
        Typ::Gruppe,
        Typ::Begriff,
        Typ::Ereignis,
        Typ::Regel,
        Typ::Strang,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Typ::Figur => "Figur",
            Typ::Ort => "Ort",
            Typ::Gegenstand => "Gegenstand",
            Typ::Gruppe => "Gruppe",
            Typ::Begriff => "Begriff",
            Typ::Ereignis => "Ereignis",
            Typ::Regel => "Regel",
            Typ::Strang => "Strang",
        }
    }

    pub fn ordner(self) -> &'static str {
        match self {
            Typ::Figur => "figuren",
            Typ::Ort => "orte",
            Typ::Gegenstand => "gegenstaende",
            Typ::Gruppe => "gruppen",
            Typ::Begriff => "begriffe",
            Typ::Ereignis => "ereignisse",
            Typ::Regel => "regeln",
            Typ::Strang => "straenge",
        }
    }
}

/// Ein Eintrag des Almanachs.
#[derive(Debug)]
pub struct Eintrag {
    pub typ: Typ,
    pub name: String,
    pub aliase: Vec<String>,
    /// Formularfelder in der Reihenfolge ihres Eintrags.
    pub felder: Vec<(&'static str, String)>,
    pub quellen: Vec<String>,
    pub entwurf: bool,
    pub typ_pruefen: bool,
    pub kalender: bool,
    pub freitext: String,
    pub verlauf: Vec<String>,
}

impl Eintrag {
    pub fn neu(typ: Typ, name: &str, quelle: String) -> Self {
        Self {
            typ,
            name: name.to_string(),
            aliase: Vec::new(),
            felder: Vec::new(),
            quellen: vec![quelle],
            entwurf: false,
            typ_pruefen: false,
            kalender: false,
            freitext: String::new(),
            verlauf: Vec::new(),
        }
    }

    pub fn feld(&self, name: &str) -> Option<&str> {
        self.felder
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, w)| w.as_str())
    }

    /// Setzt ein leeres Feld. Ein vorhandener Wert wird nie überschrieben,
    /// dann kommt `false` zurück.
    pub fn setze(&mut self, name: &'static str, wert: &str) -> bool {
        if wert.is_empty() || self.feld(name).is_some() {
            return false;
        }
        self.felder.push((name, wert.to_string()));
        true
    }

    pub fn als_markdown(&self) -> String {
        let mut aus = String::from("---\n");
        let mut zeile = |name: &str, wert: String| {
            aus.push_str(&format!("{name}: {wert}\n"));
        };
        zeile("typ", self.typ.name().to_lowercase());
        zeile("name", yaml(&self.name));
        zeile("aliase", yaml_liste(&self.aliase));
        for (name, wert) in &self.felder {
            zeile(name, yaml(wert));
        }
        zeile("quelle", yaml_liste(&self.quellen));
        if self.typ_pruefen {
            zeile("typ_pruefen", "true".into());
        }
        if self.kalender {
            zeile("kalender", "true".into());
        }
        zeile(
            "stand",
            if self.entwurf {
                "entwurf"
            } else {
                "importiert"
            }
            .into(),
        );
        aus.push_str("---\n");
        if !self.freitext.is_empty() {
            aus.push('\n');
            aus.push_str(&self.freitext);
            aus.push('\n');
        }
        if !self.verlauf.is_empty() {
            aus.push_str("\n## Verlauf\n\n");
            for z in &self.verlauf {
                aus.push_str(z);
                aus.push('\n');
            }
        }
        aus
    }
}

/// Text als YAML-Zeichenkette in doppelten Anführungszeichen.
pub fn yaml(text: &str) -> String {
    let mut aus = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => aus.push_str("\\\""),
            '\\' => aus.push_str("\\\\"),
            '\n' => aus.push_str("\\n"),
            '\r' => aus.push_str("\\r"),
            '\t' => aus.push_str("\\t"),
            c if c.is_control() => aus.push_str(&format!("\\u{:04x}", u32::from(c))),
            c => aus.push(c),
        }
    }
    aus.push('"');
    aus
}

fn yaml_liste(werte: &[String]) -> String {
    let teile: Vec<String> = werte.iter().map(|w| yaml(w)).collect();
    format!("[{}]", teile.join(", "))
}

/// Dateiname eines Eintrags ohne Endung: klein, Umlaute aufgelöst, nur
/// `a-z`, `0-9` und `-`.
pub fn kennung(name: &str) -> String {
    let mut aus = String::new();
    for c in name.to_lowercase().chars() {
        match c {
            '\u{e4}' => aus.push_str("ae"),
            '\u{f6}' => aus.push_str("oe"),
            '\u{fc}' => aus.push_str("ue"),
            '\u{df}' => aus.push_str("ss"),
            'a'..='z' | '0'..='9' => aus.push(c),
            _ if !aus.is_empty() && !aus.ends_with('-') => aus.push('-'),
            _ => {}
        }
    }
    aus.truncate(120);
    let aus = aus.trim_end_matches('-');
    if aus.is_empty() {
        "eintrag".to_string()
    } else {
        aus.to_string()
    }
}

/// Vergibt Kennungen je Typ ohne Doppelung.
#[derive(Default)]
pub struct Kennungen(BTreeSet<(Typ, String)>);

impl Kennungen {
    /// Liefert die Kennung und `true`, wenn sie wegen einer Doppelung eine
    /// Nummer bekommen hat.
    pub fn vergib(&mut self, typ: Typ, name: &str) -> (String, bool) {
        let basis = kennung(name);
        let mut wahl = basis.clone();
        let mut nr = 1;
        while !self.0.insert((typ, wahl.clone())) {
            nr += 1;
            wahl = format!("{basis}-{nr}");
        }
        (wahl, nr > 1)
    }
}

#[derive(Debug, PartialEq)]
pub struct Geburt {
    /// `JJJJ-MM-TT`, ohne Tag nur `JJJJ`.
    pub iso: String,
    pub ungefaehr: bool,
}

const MONATE: [&str; 12] = [
    "Januar",
    "Februar",
    "M\u{e4}rz",
    "April",
    "Mai",
    "Juni",
    "Juli",
    "August",
    "September",
    "Oktober",
    "November",
    "Dezember",
];

fn woerter(text: &str) -> Vec<&str> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect()
}

fn jahreszahl(wort: &str) -> Option<u32> {
    (wort.len() == 4 && wort.chars().all(|c| c.is_ascii_digit()))
        .then(|| wort.parse().ok())
        .flatten()
        .filter(|j| (1000..3000).contains(j))
}

/// Geburtsdatum aus einer Angabe mit `geboren` oder `geb.`.
pub fn geburt_aus(text: &str) -> Option<Geburt> {
    let w = woerter(text);
    for (i, wort) in w.iter().enumerate() {
        if *wort != "geboren" && *wort != "geb" {
            continue;
        }
        let mut rest = &w[i + 1..];
        let mut ungefaehr = false;
        while let Some(erstes) = rest.first()
            && ["am", "im", "ca", "um"].contains(erstes)
        {
            ungefaehr |= *erstes == "ca" || *erstes == "um";
            rest = &rest[1..];
        }
        if let [tag, monat, jahr, ..] = rest
            && let Ok(tag) = tag.parse::<u32>()
            && (1..=31).contains(&tag)
            && let Some(m) = MONATE.iter().position(|n| n == monat)
            && let Some(jahr) = jahreszahl(jahr)
        {
            return Some(Geburt {
                iso: format!("{jahr}-{:02}-{tag:02}", m + 1),
                ungefaehr,
            });
        }
        // Ohne vollen Tag zählt nur das Jahr, auch nach einem Monatsnamen.
        let jahr = match rest {
            [monat, jahr, ..] if MONATE.contains(monat) => jahreszahl(jahr),
            [jahr, ..] => jahreszahl(jahr),
            [] => None,
        };
        if let Some(jahr) = jahr {
            return Some(Geburt {
                iso: jahr.to_string(),
                ungefaehr,
            });
        }
    }
    None
}

/// Eine Altersangabe, gegebenenfalls mit dem Jahr, in dem sie gilt.
#[derive(Debug, PartialEq)]
pub struct Alter {
    pub wert: u32,
    pub jahr: Option<u32>,
}

/// Alle Alterswerte einer Angabe wie `21 (Band 1, 1500) - 25 (1504)`.
pub fn alter_aus(text: &str) -> Vec<Alter> {
    let vereinheitlicht = text
        .replace("---", "\u{1}")
        .replace(" -- ", "\u{1}")
        .replace(" - ", "\u{1}")
        .replace([' ', '\u{a0}'], " ")
        .replace(['\u{2014}', '\u{2013}', ';'], "\u{1}");
    let mut aus = Vec::new();
    for teil in vereinheitlicht.split('\u{1}') {
        let teil = teil.trim();
        let ziffern: String = teil.chars().take_while(char::is_ascii_digit).collect();
        let danach = teil[ziffern.len()..].chars().next();
        if (1..4).contains(&ziffern.len())
            && danach.is_none_or(|c| c == ' ' || c == ',' || c == '(')
            && let Ok(wert) = ziffern.parse()
        {
            // Das Bezugsjahr steht in derselben Teilangabe, nicht im
            // Geburtsdatum.
            let vor_geburt = teil.split("geboren").next().unwrap_or(teil);
            let jahr = woerter(vor_geburt).into_iter().find_map(jahreszahl);
            aus.push(Alter { wert, jahr });
        }
    }
    aus
}

/// Hinweis, dass ein Wert nur für eine bestimmte Zeit gilt.
pub fn hat_zeitangabe(text: &str) -> bool {
    let klein = text.to_lowercase();
    if klein.contains("a. d.")
        || klein.contains("a.d.")
        || klein.contains("i. r.")
        || klein.contains("i.r.")
    {
        return true;
    }
    woerter(&klein).into_iter().any(|w| {
        ["seit", "seither", "ab", "bis"].contains(&w)
            || w.starts_with("ehemal")
            || jahreszahl(w).is_some()
    })
}

/// Zeitpunkt und Zusatz einer Feldzeile `Rolle in Buch N` bzw. `in VN`.
pub fn rolle_in_buch(label: &str) -> Option<(String, &str)> {
    let rest = label.strip_prefix("Rolle in ")?;
    let rest = rest.strip_prefix("Buch ").unwrap_or(rest);
    let (band, zusatz) = rest.split_once(' ').unwrap_or((rest, ""));
    let nummer = band.strip_prefix(['V', 'G', 'R']).unwrap_or(band);
    if nummer.is_empty() || !nummer.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    if !zusatz.is_empty() && !zusatz.starts_with("Kap") {
        return None;
    }
    Some((format!("Buch {band}"), zusatz))
}

/// Feldname der Quelle und Formularfeld der Figur.
pub const FIGURFELDER: [(&str, &str); 4] = [
    ("Rasse", "art"),
    ("Beruf", "beruf"),
    ("Wohnort", "wohnort"),
    ("Herkunft", "herkunft"),
];

/// Eine umgewandelte Figur mit dem, was der Abgleich noch braucht.
#[derive(Debug)]
pub struct Figur {
    pub eintrag: Eintrag,
    pub kopf: Kopf,
    /// Überschrift und Text der Quelle, für den Vergleich mit der CSV.
    pub quelltext: String,
    /// Alle Feldnamen der Quelle.
    pub labels: Vec<String>,
    /// Feldnamen ohne Platz im Formular.
    pub ohne_platz: Vec<String>,
    /// Zugeordnete Felder, deren Wert eine Zeitangabe trägt.
    pub verlaufskandidaten: Vec<&'static str>,
    /// Feldzeilen mit Folgezeilen, leerem Wert oder doppelt, die im
    /// Freitext bleiben mussten.
    pub nicht_verschoben: Vec<String>,
}

fn feldende(naechste: Option<&Zeile>) -> bool {
    naechste.is_none_or(|z| {
        let t = z.text.trim();
        t.is_empty() || t == "---" || quellen::feldzeile(&z.text).is_some()
    })
}

/// Fügt Zeilen zum Freitext zusammen. Leerzeilen und Trennstriche am Rand
/// fallen weg, mehrfache Leerzeilen werden zu einer.
pub fn freitext<'a>(zeilen: impl IntoIterator<Item = &'a str>) -> String {
    let mut aus: Vec<&str> = Vec::new();
    for z in zeilen {
        if z.trim().is_empty() && aus.last().is_none_or(|v| v.trim().is_empty()) {
            continue;
        }
        aus.push(z);
    }
    let rand = |z: &&str| z.trim().is_empty() || z.trim() == "---";
    while aus.last().is_some_and(rand) {
        aus.pop();
    }
    let anfang = aus.iter().position(|z| !rand(z)).unwrap_or(aus.len());
    aus[anfang..].join("\n")
}

/// Überführt eine Figur der Quelle in das Formular.
pub fn figur_aus(roh: &FigurRoh, datei: &str) -> Figur {
    let kopf = if roh.entwurf {
        Kopf {
            name: roh.titel.clone(),
            ..Kopf::default()
        }
    } else {
        quellen::teile_ueberschrift(&roh.titel)
    };
    let mut eintrag = Eintrag::neu(Typ::Figur, &kopf.name, format!("{datei}#L{}", roh.zeile));
    eintrag.entwurf = roh.entwurf;
    let mut figur_labels = Vec::new();
    let mut ohne_platz = Vec::new();
    let mut kandidaten = Vec::new();
    let mut nicht_verschoben = Vec::new();
    let mut alter_feld: Option<String> = None;
    let mut bleibt: Vec<&str> = Vec::new();
    eintrag.setze("rolle", kopf.rolle.as_deref().unwrap_or(""));
    for (i, z) in roh.rumpf.iter().enumerate() {
        let Some(feld) = quellen::feldzeile(&z.text) else {
            bleibt.push(&z.text);
            continue;
        };
        figur_labels.push(feld.label.to_string());
        let einzeilig = !feld.wert.is_empty() && feldende(roh.rumpf.get(i + 1));
        let ziel = FIGURFELDER
            .iter()
            .find(|(quelle, _)| *quelle == feld.label)
            .map(|(_, ziel)| *ziel);
        let buch = rolle_in_buch(feld.label);
        if ziel.is_none() && buch.is_none() && feld.label != "Alter" {
            ohne_platz.push(feld.label.to_string());
            bleibt.push(&z.text);
            continue;
        }
        let verschoben = einzeilig
            && if let Some((zeitpunkt, kapitel)) = buch {
                let mut wert = String::new();
                if !kapitel.is_empty() {
                    wert.push_str(kapitel);
                    wert.push_str(": ");
                }
                if !feld.anmerkung.is_empty() {
                    wert.push_str(feld.anmerkung);
                    wert.push_str(": ");
                }
                wert.push_str(feld.wert);
                eintrag
                    .verlauf
                    .push(format!("ab {zeitpunkt} | Rolle | {wert}"));
                true
            } else if !feld.anmerkung.is_empty() {
                false
            } else if let Some(ziel) = ziel {
                let neu = eintrag.setze(ziel, feld.wert);
                if neu && hat_zeitangabe(feld.wert) {
                    kandidaten.push(ziel);
                }
                neu
            } else if alter_feld.is_none() {
                alter_feld = Some(feld.wert.to_string());
                true
            } else {
                false
            };
        if !verschoben {
            nicht_verschoben.push(feld.label.to_string());
            bleibt.push(&z.text);
        }
    }
    let geburt = alter_feld.as_deref().and_then(geburt_aus);
    // Lebensdaten aus der Überschrift gehen vor, ein volles Datum aus dem
    // Feld ergänzt sie.
    let (iso, ungefaehr) = match (&kopf.geburt, geburt) {
        (Some(k), Some(g)) if g.iso.starts_with(k.as_str()) => (g.iso, g.ungefaehr),
        (Some(k), _) => (k.clone(), kopf.geburt_ungefaehr),
        (None, Some(g)) => (g.iso, g.ungefaehr),
        (None, None) => (String::new(), false),
    };
    eintrag.setze("geburt", &iso);
    if ungefaehr {
        eintrag.setze("geburt_ungefaehr", "ja");
    }
    eintrag.setze("tod", kopf.tod.as_deref().unwrap_or(""));
    // Steht ein Alter in Überschrift und Feld, bleiben beide erhalten.
    if alter_feld.is_some() {
        eintrag.setze("alter_ueberschrift", kopf.alter.as_deref().unwrap_or(""));
    }
    let alter = alter_feld
        .or_else(|| kopf.alter.clone())
        .unwrap_or_default();
    eintrag.setze("alter_angabe", &alter);
    eintrag.setze("quelle_abschnitt", &roh.abschnitt);
    if let Some(geburtsname) = &kopf.geburtsname {
        eintrag.setze("geburtsname", geburtsname);
    }
    eintrag.freitext = freitext(bleibt);
    let mut quelltext = roh.titel.clone();
    for z in &roh.rumpf {
        quelltext.push('\n');
        quelltext.push_str(&z.text);
    }
    Figur {
        eintrag,
        kopf,
        quelltext,
        labels: figur_labels,
        ohne_platz,
        verlaufskandidaten: kandidaten,
        nicht_verschoben,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn roh(titel: &str, text: &str) -> FigurRoh {
        FigurRoh {
            titel: titel.to_string(),
            abschnitt: "Probe".to_string(),
            zeile: 1,
            rumpf: text
                .lines()
                .enumerate()
                .map(|(i, l)| Zeile {
                    nr: i + 2,
                    text: l.to_string(),
                })
                .collect(),
            entwurf: false,
        }
    }

    #[test]
    fn felder_kommen_ins_formular_der_rest_bleibt_wortgleich() {
        let text = "\n**Alter**: 30 (2000) - geboren 21. Februar 1970\n**Rasse**: Mensch\n\
                    **Beruf**: Imkerin seit 1999\n\n**Eigenart**: summt  \u{2014}  leise.\n\n\
                    Prosa mit *Betonung*.\n\n**Rolle in Buch 2 Kap 3**: Gast\n\n\
                    **Rolle in Buch 3**:\n- Liste\n\n---\n";
        let figur = figur_aus(&roh("Mia Probe - Imkerin", text), "F.md");
        let e = &figur.eintrag;
        assert_eq!(e.feld("art"), Some("Mensch"));
        assert_eq!(e.feld("beruf"), Some("Imkerin seit 1999"));
        assert_eq!(e.feld("geburt"), Some("1970-02-21"));
        assert_eq!(
            e.feld("alter_angabe"),
            Some("30 (2000) - geboren 21. Februar 1970")
        );
        assert_eq!(e.verlauf, ["ab Buch 2 | Rolle | Kap 3: Gast"]);
        assert_eq!(
            e.freitext,
            "**Eigenart**: summt  \u{2014}  leise.\n\nProsa mit *Betonung*.\n\n\
             **Rolle in Buch 3**:\n- Liste"
        );
        assert_eq!(figur.verlaufskandidaten, ["beruf"]);
        assert_eq!(figur.ohne_platz, ["Eigenart"]);
        assert_eq!(figur.nicht_verschoben, ["Rolle in Buch 3"]);
    }

    #[test]
    fn ein_gesetztes_feld_wird_nicht_ueberschrieben() {
        let mut e = Eintrag::neu(Typ::Figur, "Mia", "q".into());
        assert!(e.setze("art", "Mensch"));
        assert!(!e.setze("art", "Zwerg"));
        assert_eq!(e.feld("art"), Some("Mensch"));
    }

    #[test]
    fn geburt_und_alter() {
        let g = geburt_aus("geboren 1970 in Ort").expect("Jahr");
        assert_eq!(g.iso, "1970");
        assert_eq!(
            geburt_aus("geboren im Februar 1970").expect("Jahr").iso,
            "1970"
        );
        assert!(geburt_aus("geb. ca. 1600").expect("Jahr").ungefaehr);
        assert_eq!(geburt_aus("40 Jahre"), None);
        assert_eq!(
            alter_aus("21 (Band 1, 1500) - 25 (Band 2, 1504) - geboren 1479"),
            [
                Alter {
                    wert: 21,
                    jahr: Some(1500)
                },
                Alter {
                    wert: 25,
                    jahr: Some(1504)
                }
            ]
        );
        assert_eq!(
            alter_aus("40 (geboren 1970)"),
            [Alter {
                wert: 40,
                jahr: None
            }]
        );
        assert!(alter_aus("unbekannt").is_empty());
    }

    #[test]
    fn zeitangaben_und_buchrollen() {
        assert!(hat_zeitangabe("Wirt a. D."));
        assert!(hat_zeitangabe("Wirt (1990)"));
        assert!(hat_zeitangabe("ehemalige Wirtin"));
        assert!(!hat_zeitangabe("Abt in Bistum"));
        assert_eq!(rolle_in_buch("Rolle in V4"), Some(("Buch V4".into(), "")));
        assert_eq!(rolle_in_buch("Rolle in der Reihe"), None);
    }

    #[test]
    fn kennungen_ohne_doppelung() {
        assert_eq!(
            kennung("\u{c4}mil O'Gro\u{df} (Test)"),
            "aemil-o-gross-test"
        );
        assert_eq!(kennung("..."), "eintrag");
        let mut k = Kennungen::default();
        assert_eq!(k.vergib(Typ::Ort, "Au"), ("au".into(), false));
        assert_eq!(k.vergib(Typ::Ort, "AU!"), ("au-2".into(), true));
        assert_eq!(k.vergib(Typ::Ort, "au"), ("au-3".into(), true));
        assert_eq!(k.vergib(Typ::Regel, "Au"), ("au".into(), false));
    }

    #[test]
    fn front_matter_wird_geschuetzt() {
        let mut e = Eintrag::neu(Typ::Ort, "A \"B\": #c\nd", "q".into());
        e.freitext = "Text".into();
        let md = e.als_markdown();
        assert!(md.contains("name: \"A \\\"B\\\": #c\\nd\"\n"));
        assert!(md.ends_with("stand: importiert\n---\n\nText\n"));
    }
}
