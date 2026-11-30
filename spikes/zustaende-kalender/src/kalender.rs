//! Frei definierter Weltkalender: Monate, Zusatztage, Schaltregel, Woche, Feiertage.
//!
//! Ein Kalender steht im Front Matter einer Markdown-Datei. Jeder Tag hat eine
//! Tageszahl (Tage seit dem ersten Tag des ersten Jahres). Ungenaue Daten
//! (nur Jahr, nur Monat, Vorsatz "um") sind ein Zeitraum aus zwei Tageszahlen.

use serde::Deserialize;
use std::fmt;
use std::path::Path;

/// Fehler mit Grund, nie ein Absturz.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fehler(pub String);

impl fmt::Display for Fehler {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Fehler {}

/// Größtes Jahr, das der Spike rechnet; schützt vor endlosen Jahresschleifen.
pub const LETZTES_JAHR: i64 = 100_000;
/// Größte Länge eines Monats oder Zusatztage-Blocks.
const MAX_TAGE: u32 = 100_000;
/// Größte Zahl an Monaten und an Zusatztage-Blöcken.
const MAX_ABSCHNITTE: usize = 1_000;

pub(crate) fn fehler<T>(grund: impl Into<String>) -> Result<T, Fehler> {
    Err(Fehler(grund.into()))
}

/// Trennt das Front Matter (`---` ... `---`) vom Rest.
/// Gibt den YAML-Text und die Zeilennummer (1-basiert) der ersten Zeile danach zurück.
pub fn front_matter(text: &str) -> Option<(String, usize)> {
    let mut zeilen = text.lines();
    if zeilen.next()?.trim_end() != "---" {
        return None;
    }
    let mut yaml = String::new();
    for (i, zeile) in zeilen.enumerate() {
        if zeile.trim_end() == "---" {
            return Some((yaml, i + 3));
        }
        yaml.push_str(zeile);
        yaml.push('\n');
    }
    None
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Definition {
    name: String,
    zaehlung: ZaehlungDef,
    monate: Vec<MonatDef>,
    #[serde(default)]
    zusatztage: Vec<ZusatzDef>,
    #[serde(default)]
    schaltregel: Option<SchaltDef>,
    woche: WocheDef,
    #[serde(default)]
    feiertage: Vec<FeiertagDef>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ZaehlungDef {
    kuerzel: String,
    erstes_jahr: i64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct MonatDef {
    name: String,
    tage: u32,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ZusatzDef {
    name: String,
    nach_monat: usize,
    anzahl: u32,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SchaltDef {
    teilbar: Vec<TeilbarDef>,
    tag_am_ende_von_monat: usize,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct TeilbarDef {
    durch: i64,
    schalt: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct WocheDef {
    tage: Vec<WochentagDef>,
    anker: AnkerDef,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct WochentagDef {
    name: String,
    #[serde(default)]
    auch: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AnkerDef {
    datum: String,
    tag: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct FeiertagDef {
    name: String,
    monat: usize,
    tag: TagRegel,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
enum TagRegel {
    Nummer(u32),
    Wort(String),
}

/// Ein Abschnitt des Jahres: ein Monat oder ein Block Zusatztage.
#[derive(Debug, Clone)]
pub struct Abschnitt {
    pub name: String,
    pub tage: u32,
    /// Monatsnummer (1-basiert), `None` bei Zusatztagen.
    pub monat: Option<usize>,
}

#[derive(Debug, Clone)]
struct Feiertag {
    name: String,
    abschnitt: usize,
    tag: Option<u32>, // None = letzter Tag
}

/// Wie genau ein Datum angegeben ist.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Genauigkeit {
    Tag,
    Monat,
    Jahr,
    /// Abgeleitete Spanne, etwa ein Geburtsdatum aus einer Altersangabe.
    Spanne,
}

/// Ein Datum als Intervall von Tageszahlen (beide Grenzen eingeschlossen).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Zeitraum {
    pub von: i64,
    pub bis: i64,
    pub genauigkeit: Genauigkeit,
    /// Vorsatz "um": um eine Einheit nach beiden Seiten erweitert.
    pub um: bool,
    /// Symbolischer Anker wie "Band 2". Zwei Zeiträume mit demselben Anker
    /// gelten als derselbe Zeitpunkt.
    pub anker: Option<String>,
}

impl Zeitraum {
    pub fn ist_genau(&self) -> bool {
        self.von == self.bis
    }

    pub fn gleicher_anker(&self, anderer: &Zeitraum) -> bool {
        matches!((&self.anker, &anderer.anker), (Some(a), Some(b)) if a == b)
    }
}

/// Ein genauer Tag in Teilen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tag {
    pub jahr: i64,
    /// Index in `abschnitte` (0-basiert).
    pub abschnitt: usize,
    /// Tag im Abschnitt (1-basiert).
    pub tag: u32,
}

#[derive(Debug, Clone)]
pub struct Kalender {
    pub name: String,
    pub kuerzel: String,
    erstes_jahr: i64,
    abschnitte: Vec<Abschnitt>,
    schalt: Option<(Vec<(i64, bool)>, usize)>,
    wochentage: Vec<WochentagDef>,
    anker_tageszahl: i64,
    anker_index: usize,
    feiertage: Vec<Feiertag>,
}

impl Kalender {
    pub fn aus_datei(pfad: &Path) -> Result<Kalender, Fehler> {
        let text = std::fs::read_to_string(pfad)
            .map_err(|e| Fehler(format!("{}: nicht lesbar: {e}", pfad.display())))?;
        Kalender::aus_text(&text).map_err(|e| Fehler(format!("{}: {e}", pfad.display())))
    }

    pub fn aus_text(text: &str) -> Result<Kalender, Fehler> {
        let Some((yaml, _)) = front_matter(text) else {
            return fehler("kein Front Matter mit Kalenderdefinition");
        };
        let def: Definition = serde_yaml_ng::from_str(&yaml)
            .map_err(|e| Fehler(format!("Kalenderdefinition: {e}")))?;
        Kalender::aus_definition(def)
    }

    fn aus_definition(def: Definition) -> Result<Kalender, Fehler> {
        if def.monate.is_empty() {
            return fehler("Kalender ohne Monate");
        }
        if def.monate.len() > MAX_ABSCHNITTE || def.zusatztage.len() > MAX_ABSCHNITTE {
            return fehler(format!(
                "höchstens {MAX_ABSCHNITTE} Monate und {MAX_ABSCHNITTE} Zusatztage-Blöcke"
            ));
        }
        let namen = def
            .monate
            .iter()
            .map(|m| &m.name)
            .chain(def.zusatztage.iter().map(|z| &z.name))
            .chain(def.woche.tage.iter().map(|w| &w.name))
            .chain(def.woche.tage.iter().flat_map(|w| w.auch.iter()));
        for name in namen {
            if name.trim().is_empty() {
                return fehler("leerer Name für Monat, Zusatztage oder Wochentag");
            }
        }
        if def.zaehlung.erstes_jahr < 1 {
            return fehler("erstes_jahr muss mindestens 1 sein");
        }
        let anzahl_monate = def.monate.len();
        let mut abschnitte = Vec::new();
        let mut monat_index = vec![0usize; anzahl_monate + 1];
        for (i, monat) in def.monate.iter().enumerate() {
            if monat.tage == 0 || monat.tage > MAX_TAGE {
                return fehler(format!(
                    "Monat {}: Tage zwischen 1 und {MAX_TAGE}",
                    monat.name
                ));
            }
            monat_index[i + 1] = abschnitte.len();
            abschnitte.push(Abschnitt {
                name: monat.name.clone(),
                tage: monat.tage,
                monat: Some(i + 1),
            });
            for zusatz in def.zusatztage.iter().filter(|z| z.nach_monat == i + 1) {
                if zusatz.anzahl == 0 || zusatz.anzahl > MAX_TAGE {
                    return fehler(format!(
                        "Zusatztage {}: Anzahl zwischen 1 und {MAX_TAGE}",
                        zusatz.name
                    ));
                }
                abschnitte.push(Abschnitt {
                    name: zusatz.name.clone(),
                    tage: zusatz.anzahl,
                    monat: None,
                });
            }
        }
        for zusatz in &def.zusatztage {
            if zusatz.nach_monat == 0 || zusatz.nach_monat > anzahl_monate {
                return fehler(format!(
                    "Zusatztage {}: nach_monat {} gibt es nicht",
                    zusatz.name, zusatz.nach_monat
                ));
            }
        }
        let schalt = match def.schaltregel {
            None => None,
            Some(regel) => {
                let m = regel.tag_am_ende_von_monat;
                if m == 0 || m > anzahl_monate {
                    return fehler(format!("Schaltregel: Monat {m} gibt es nicht"));
                }
                if regel.teilbar.iter().any(|t| t.durch <= 0) {
                    return fehler("Schaltregel: Teiler muss größer als 0 sein");
                }
                Some((
                    regel.teilbar.iter().map(|t| (t.durch, t.schalt)).collect(),
                    monat_index[m],
                ))
            }
        };
        if def.woche.tage.is_empty() {
            return fehler("Woche ohne Tage");
        }
        let mut feiertage = Vec::new();
        for f in &def.feiertage {
            if f.monat == 0 || f.monat > anzahl_monate {
                return fehler(format!(
                    "Feiertag {}: Monat {} gibt es nicht",
                    f.name, f.monat
                ));
            }
            let tag = match &f.tag {
                TagRegel::Nummer(n) => Some(*n),
                TagRegel::Wort(w) if w == "letzter" => None,
                TagRegel::Wort(w) => {
                    return fehler(format!(
                        "Feiertag {}: Tag \"{w}\" unbekannt (Zahl oder \"letzter\")",
                        f.name
                    ));
                }
            };
            feiertage.push(Feiertag {
                name: f.name.clone(),
                abschnitt: monat_index[f.monat],
                tag,
            });
        }
        let mut kalender = Kalender {
            name: def.name,
            kuerzel: def.zaehlung.kuerzel,
            erstes_jahr: def.zaehlung.erstes_jahr,
            abschnitte,
            schalt,
            wochentage: def.woche.tage,
            anker_tageszahl: 0,
            anker_index: 0,
            feiertage,
        };
        let anker = kalender.datum(&def.woche.anker.datum)?;
        if !anker.ist_genau() {
            return fehler("Wochenanker muss ein genauer Tag sein");
        }
        let Some(index) = kalender
            .wochentage
            .iter()
            .position(|w| w.name == def.woche.anker.tag)
        else {
            return fehler(format!(
                "Wochenanker: Tag {} gibt es nicht",
                def.woche.anker.tag
            ));
        };
        kalender.anker_tageszahl = anker.von;
        kalender.anker_index = index;
        // Feiertage einmal prüfen, damit ein Tag außerhalb des Monats früh auffällt.
        for f in &kalender.feiertage {
            if let Some(t) = f.tag
                && (t == 0 || t > kalender.abschnitte[f.abschnitt].tage)
            {
                return fehler(format!(
                    "Feiertag {}: Tag {t} liegt außerhalb des Monats",
                    f.name
                ));
            }
        }
        Ok(kalender)
    }

    pub fn abschnitte(&self) -> &[Abschnitt] {
        &self.abschnitte
    }

    pub fn ist_schaltjahr(&self, jahr: i64) -> bool {
        match &self.schalt {
            None => false,
            Some((regeln, _)) => regeln
                .iter()
                .rfind(|(durch, _)| jahr.rem_euclid(*durch) == 0)
                .is_some_and(|(_, schalt)| *schalt),
        }
    }

    pub fn abschnitt_laenge(&self, jahr: i64, abschnitt: usize) -> u32 {
        let basis = self.abschnitte[abschnitt].tage;
        match &self.schalt {
            Some((_, a)) if *a == abschnitt && self.ist_schaltjahr(jahr) => basis + 1,
            _ => basis,
        }
    }

    pub fn jahres_laenge(&self, jahr: i64) -> i64 {
        (0..self.abschnitte.len())
            .map(|a| i64::from(self.abschnitt_laenge(jahr, a)))
            .sum()
    }

    fn jahr_pruefen(&self, jahr: i64) -> Result<(), Fehler> {
        if jahr < self.erstes_jahr {
            return fehler(format!(
                "Jahr {jahr} liegt vor dem ersten Jahr {} {}",
                self.erstes_jahr, self.kuerzel
            ));
        }
        if jahr > LETZTES_JAHR {
            return fehler(format!("Jahr {jahr} liegt nach {LETZTES_JAHR}"));
        }
        Ok(())
    }

    /// Tageszahl eines genauen Tages, mit Prüfung.
    pub fn tageszahl(&self, t: Tag) -> Result<i64, Fehler> {
        self.jahr_pruefen(t.jahr)?;
        if t.abschnitt >= self.abschnitte.len() {
            return fehler("Abschnitt gibt es nicht");
        }
        let laenge = self.abschnitt_laenge(t.jahr, t.abschnitt);
        if t.tag == 0 || t.tag > laenge {
            return fehler(format!(
                "{}. {} {} gibt es nicht ({} hat {laenge} Tage)",
                t.tag, self.abschnitte[t.abschnitt].name, t.jahr, self.abschnitte[t.abschnitt].name
            ));
        }
        let mut tage: i64 = (self.erstes_jahr..t.jahr)
            .map(|j| self.jahres_laenge(j))
            .sum();
        tage += (0..t.abschnitt)
            .map(|a| i64::from(self.abschnitt_laenge(t.jahr, a)))
            .sum::<i64>();
        Ok(tage + i64::from(t.tag) - 1)
    }

    /// Genauer Tag zu einer Tageszahl.
    pub fn tag_aus_tageszahl(&self, tageszahl: i64) -> Result<Tag, Fehler> {
        if tageszahl < 0 {
            return fehler(format!(
                "liegt vor dem ersten Jahr {} {}",
                self.erstes_jahr, self.kuerzel
            ));
        }
        let mut rest = tageszahl;
        let mut jahr = self.erstes_jahr;
        loop {
            self.jahr_pruefen(jahr)?;
            let laenge = self.jahres_laenge(jahr);
            if rest < laenge {
                break;
            }
            rest -= laenge;
            jahr += 1;
        }
        for abschnitt in 0..self.abschnitte.len() {
            let laenge = i64::from(self.abschnitt_laenge(jahr, abschnitt));
            if rest < laenge {
                return Ok(Tag {
                    jahr,
                    abschnitt,
                    tag: (rest + 1) as u32,
                });
            }
            rest -= laenge;
        }
        unreachable!("Rest kleiner als Jahreslänge")
    }

    fn jahr_als_zeitraum(&self, jahr: i64) -> Result<(i64, i64), Fehler> {
        let von = self.tageszahl(Tag {
            jahr,
            abschnitt: 0,
            tag: 1,
        })?;
        Ok((von, von + self.jahres_laenge(jahr) - 1))
    }

    fn abschnitt_als_zeitraum(&self, jahr: i64, abschnitt: usize) -> Result<(i64, i64), Fehler> {
        let von = self.tageszahl(Tag {
            jahr,
            abschnitt,
            tag: 1,
        })?;
        Ok((
            von,
            von + i64::from(self.abschnitt_laenge(jahr, abschnitt)) - 1,
        ))
    }

    fn abschnitt_nach_name(&self, name: &str) -> Option<usize> {
        self.abschnitte
            .iter()
            .position(|a| a.name.eq_ignore_ascii_case(name))
    }

    fn abschnitt_nach_monat(&self, monat: usize) -> Result<usize, Fehler> {
        self.abschnitte
            .iter()
            .position(|a| a.monat == Some(monat))
            .ok_or_else(|| Fehler(format!("Monat {monat} gibt es nicht")))
    }

    /// Liest ein Datum: `JJJJ`, `JJJJ-MM`, `JJJJ-MM-TT`, `T. Monat JJJJ`,
    /// `Monat JJJJ`, jeweils optional mit Vorsatz `um`.
    pub fn datum(&self, text: &str) -> Result<Zeitraum, Fehler> {
        let text = text.trim();
        let (um, kern) = match text.strip_prefix("um ") {
            Some(rest) => (true, rest.trim()),
            None => (false, text),
        };
        if kern.is_empty() {
            return fehler("leeres Datum");
        }
        let (genauigkeit, von, bis, jahr, abschnitt) = self.datum_kern(kern)?;
        let mut z = Zeitraum {
            von,
            bis,
            genauigkeit,
            um,
            anker: None,
        };
        if um {
            match genauigkeit {
                Genauigkeit::Jahr => {
                    let vorher = if jahr > self.erstes_jahr {
                        jahr - 1
                    } else {
                        jahr
                    };
                    z.von = self.jahr_als_zeitraum(vorher)?.0;
                    z.bis = self.jahr_als_zeitraum(jahr + 1)?.1;
                }
                Genauigkeit::Monat => {
                    // Eine Einheit ist ein Monat: Zusatztage dazwischen zählen mit,
                    // der Rand ist der benachbarte Monat. Abschnittsweise gehen,
                    // ohne Jahressummen neu zu rechnen.
                    let n = self.abschnitte.len();
                    let (mut j, mut a) = (jahr, abschnitt);
                    let mut von = z.von;
                    loop {
                        if a == 0 {
                            if j <= self.erstes_jahr {
                                break;
                            }
                            j -= 1;
                            a = n - 1;
                        } else {
                            a -= 1;
                        }
                        von -= i64::from(self.abschnitt_laenge(j, a));
                        if self.abschnitte[a].monat.is_some() {
                            break;
                        }
                    }
                    let (mut j, mut a) = (jahr, abschnitt);
                    let mut bis = z.bis;
                    loop {
                        if a + 1 == n {
                            j += 1;
                            self.jahr_pruefen(j)?;
                            a = 0;
                        } else {
                            a += 1;
                        }
                        bis += i64::from(self.abschnitt_laenge(j, a));
                        if self.abschnitte[a].monat.is_some() {
                            break;
                        }
                    }
                    z.von = von;
                    z.bis = bis;
                }
                Genauigkeit::Tag => {
                    z.von = (z.von - 1).max(0);
                    z.bis += 1;
                }
                Genauigkeit::Spanne => {}
            }
        }
        Ok(z)
    }

    #[allow(clippy::type_complexity)]
    fn datum_kern(&self, kern: &str) -> Result<(Genauigkeit, i64, i64, i64, usize), Fehler> {
        let zahl = |s: &str, was: &str| -> Result<i64, Fehler> {
            if s.is_empty() || !s.chars().all(|c| c.is_ascii_digit()) {
                return fehler(format!("\"{kern}\": {was} ist keine Zahl"));
            }
            s.parse::<i64>()
                .map_err(|_| Fehler(format!("\"{kern}\": {was} zu groß")))
        };
        // Zahlenformen JJJJ, JJJJ-MM, JJJJ-MM-TT
        if kern.chars().all(|c| c.is_ascii_digit() || c == '-') {
            let teile: Vec<&str> = kern.split('-').collect();
            let jahr = zahl(teile[0], "Jahr")?;
            self.jahr_pruefen(jahr)?;
            return match teile.len() {
                1 => {
                    let (von, bis) = self.jahr_als_zeitraum(jahr)?;
                    Ok((Genauigkeit::Jahr, von, bis, jahr, 0))
                }
                2 => {
                    let m = usize::try_from(zahl(teile[1], "Monat")?)
                        .map_err(|_| Fehler(format!("\"{kern}\": Monat zu groß")))?;
                    let a = self.abschnitt_nach_monat(m)?;
                    let (von, bis) = self.abschnitt_als_zeitraum(jahr, a)?;
                    Ok((Genauigkeit::Monat, von, bis, jahr, a))
                }
                3 => {
                    let m = usize::try_from(zahl(teile[1], "Monat")?)
                        .map_err(|_| Fehler(format!("\"{kern}\": Monat zu groß")))?;
                    let a = self.abschnitt_nach_monat(m)?;
                    let t = u32::try_from(zahl(teile[2], "Tag")?)
                        .map_err(|_| Fehler(format!("\"{kern}\": Tag zu groß")))?;
                    let tz = self.tageszahl(Tag {
                        jahr,
                        abschnitt: a,
                        tag: t,
                    })?;
                    Ok((Genauigkeit::Tag, tz, tz, jahr, a))
                }
                _ => fehler(format!("\"{kern}\": unbekannte Datumsform")),
            };
        }
        // Namensformen "7. Mai 1991" und "Mai 1991"
        let woerter: Vec<&str> = kern.split_whitespace().collect();
        let Some((jahr_text, vorne)) = woerter.split_last() else {
            return fehler(format!("\"{kern}\": unbekannte Datumsform"));
        };
        let jahr = zahl(jahr_text, "Jahr")?;
        self.jahr_pruefen(jahr)?;
        let (tag, name_woerter) = match vorne.first() {
            Some(w) if w.ends_with('.') && w.len() > 1 => {
                let t = u32::try_from(zahl(&w[..w.len() - 1], "Tag")?)
                    .map_err(|_| Fehler(format!("\"{kern}\": Tag zu groß")))?;
                (Some(t), &vorne[1..])
            }
            _ => (None, vorne),
        };
        let name = name_woerter.join(" ");
        let Some(a) = self.abschnitt_nach_name(&name) else {
            return fehler(format!("\"{kern}\": Monat \"{name}\" gibt es nicht"));
        };
        match tag {
            Some(t) => {
                let tz = self.tageszahl(Tag {
                    jahr,
                    abschnitt: a,
                    tag: t,
                })?;
                Ok((Genauigkeit::Tag, tz, tz, jahr, a))
            }
            None => {
                let (von, bis) = self.abschnitt_als_zeitraum(jahr, a)?;
                Ok((Genauigkeit::Monat, von, bis, jahr, a))
            }
        }
    }

    /// Name des Wochentags.
    pub fn wochentag(&self, tageszahl: i64) -> &str {
        let n = self.wochentage.len() as i64;
        let i = (tageszahl - self.anker_tageszahl + self.anker_index as i64).rem_euclid(n);
        &self.wochentage[i as usize].name
    }

    /// Passt ein Wochentagsname aus dem Text (Name oder Entsprechung) zum Tag?
    pub fn wochentag_passt(&self, tageszahl: i64, name: &str) -> bool {
        let n = self.wochentage.len() as i64;
        let i = (tageszahl - self.anker_tageszahl + self.anker_index as i64).rem_euclid(n);
        let w = &self.wochentage[i as usize];
        w.name == name || w.auch.iter().any(|a| a == name)
    }

    /// Alle Wochentagsnamen samt Entsprechungen, für die Suche im Text.
    pub fn wochentag_woerter(&self) -> Vec<String> {
        let mut v: Vec<String> = Vec::new();
        for w in &self.wochentage {
            v.push(w.name.clone());
            v.extend(w.auch.iter().cloned());
        }
        v
    }

    /// Namen aller Monate (ohne Zusatztage).
    pub fn monatsnamen(&self) -> Vec<String> {
        self.abschnitte
            .iter()
            .filter(|a| a.monat.is_some())
            .map(|a| a.name.clone())
            .collect()
    }

    /// Ein Tag als Text, z.B. "7. Mai 1991".
    pub fn formatiere(&self, tageszahl: i64) -> String {
        match self.tag_aus_tageszahl(tageszahl) {
            Ok(t) => format!(
                "{}. {} {}",
                t.tag, self.abschnitte[t.abschnitt].name, t.jahr
            ),
            Err(e) => e.0,
        }
    }

    /// Ein Zeitraum als Text.
    pub fn beschreibe(&self, z: &Zeitraum) -> String {
        if z.ist_genau() {
            self.formatiere(z.von)
        } else {
            format!("{} bis {}", self.formatiere(z.von), self.formatiere(z.bis))
        }
    }

    /// Geburtstag im Jahr `jahr`: derselbe Tag; ein Schalttag zählt im
    /// Nichtschaltjahr am Folgetag.
    fn jahrestag(&self, geburt: Tag, jahr: i64) -> (usize, u32) {
        if geburt.tag > self.abschnitt_laenge(jahr, geburt.abschnitt) {
            if geburt.abschnitt + 1 < self.abschnitte.len() {
                (geburt.abschnitt + 1, 1)
            } else {
                (geburt.abschnitt, geburt.tag)
            }
        } else {
            (geburt.abschnitt, geburt.tag)
        }
    }

    /// Alter in vollen Jahren; steigt am Jahrestag.
    pub fn alter(&self, geburt: i64, stichtag: i64) -> Result<i64, Fehler> {
        if stichtag < geburt {
            return fehler(format!(
                "Stichtag {} liegt vor der Geburt {}",
                self.formatiere(stichtag),
                self.formatiere(geburt)
            ));
        }
        let g = self.tag_aus_tageszahl(geburt)?;
        let s = self.tag_aus_tageszahl(stichtag)?;
        let mut jahre = s.jahr - g.jahr;
        if (s.abschnitt, s.tag) < self.jahrestag(g, s.jahr) {
            jahre -= 1;
        }
        Ok(jahre)
    }

    /// Kleinstes und größtes mögliches Alter bei ungenauer Geburt oder ungenauem Stichtag.
    pub fn alter_spanne(
        &self,
        geburt: &Zeitraum,
        stichtag: &Zeitraum,
    ) -> Result<(i64, i64), Fehler> {
        // Überlappen Geburt und Stichtag, ist das kleinste Alter 0.
        let min = if stichtag.von < geburt.bis {
            0
        } else {
            self.alter(geburt.bis, stichtag.von)?
        };
        let max = self.alter(geburt.von, stichtag.bis)?;
        Ok((min, max))
    }

    /// Derselbe Tag `jahre` Jahre früher, im kürzeren Monat auf den letzten Tag gekürzt.
    fn jahre_zurueck(&self, tageszahl: i64, jahre: i64) -> Result<i64, Fehler> {
        let t = self.tag_aus_tageszahl(tageszahl)?;
        let jahr = t.jahr - jahre;
        self.jahr_pruefen(jahr)?;
        let tag = t.tag.min(self.abschnitt_laenge(jahr, t.abschnitt));
        self.tageszahl(Tag {
            jahr,
            abschnitt: t.abschnitt,
            tag,
        })
    }

    /// Mögliche Geburtstage, wenn jemand im Zeitraum `bezug` `alter` Jahre alt ist.
    pub fn geburt_aus_alter(&self, alter: i64, bezug: &Zeitraum) -> Result<Zeitraum, Fehler> {
        if !(0..LETZTES_JAHR).contains(&alter) {
            return fehler(format!("Alter {alter} außerhalb von 0 bis {LETZTES_JAHR}"));
        }
        let von = self.jahre_zurueck(bezug.von, alter + 1)? + 1;
        let bis = self.jahre_zurueck(bezug.bis, alter)?;
        Ok(Zeitraum {
            von,
            bis,
            genauigkeit: Genauigkeit::Spanne,
            um: false,
            anker: None,
        })
    }

    /// Abstand in Tagen von `a` nach `b`, als kleinster und größter Wert.
    pub fn abstand(&self, a: &Zeitraum, b: &Zeitraum) -> (i64, i64) {
        if a.gleicher_anker(b) {
            return (0, 0);
        }
        (b.von - a.bis, b.bis - a.von)
    }

    /// Feiertage eines Jahres als (Name, Tageszahl).
    pub fn feiertage(&self, jahr: i64) -> Result<Vec<(String, i64)>, Fehler> {
        self.feiertage
            .iter()
            .map(|f| {
                let tag = f
                    .tag
                    .unwrap_or_else(|| self.abschnitt_laenge(jahr, f.abschnitt));
                Ok((
                    f.name.clone(),
                    self.tageszahl(Tag {
                        jahr,
                        abschnitt: f.abschnitt,
                        tag,
                    })?,
                ))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GREG: &str = "---
name: Test gregorianisch
zaehlung: { kuerzel: n.A., erstes_jahr: 1 }
monate:
  - { name: Januar, tage: 31 }
  - { name: Februar, tage: 28 }
  - { name: März, tage: 31 }
  - { name: April, tage: 30 }
  - { name: Mai, tage: 31 }
  - { name: Juni, tage: 30 }
  - { name: Juli, tage: 31 }
  - { name: August, tage: 31 }
  - { name: September, tage: 30 }
  - { name: Oktober, tage: 31 }
  - { name: November, tage: 30 }
  - { name: Dezember, tage: 31 }
schaltregel:
  teilbar: [ { durch: 4, schalt: true }, { durch: 100, schalt: false }, { durch: 400, schalt: true } ]
  tag_am_ende_von_monat: 2
woche:
  tage: [ {name: Montag}, {name: Dienstag}, {name: Mittwoch}, {name: Donnerstag}, {name: Freitag}, {name: Samstag}, {name: Sonntag} ]
  anker: { datum: 2026-01-01, tag: Donnerstag }
feiertage:
  - { name: Steuertag, monat: 2, tag: letzter }
---
";

    fn greg() -> Kalender {
        Kalender::aus_text(GREG).unwrap()
    }

    #[test]
    fn schaltjahre() {
        let k = greg();
        assert!(k.ist_schaltjahr(2028));
        assert!(!k.ist_schaltjahr(1900));
        assert!(k.ist_schaltjahr(2000));
        assert!(!k.ist_schaltjahr(2027));
    }

    #[test]
    fn wochentage_bekannter_tage() {
        let k = greg();
        let tz = |s: &str| k.datum(s).unwrap().von;
        assert_eq!(k.wochentag(tz("2026-01-01")), "Donnerstag");
        assert_eq!(k.wochentag(tz("2000-02-29")), "Dienstag");
        assert_eq!(k.wochentag(tz("1991-05-07")), "Dienstag");
        assert_eq!(k.wochentag(tz("1. Juli 2028")), "Samstag");
    }

    #[test]
    fn schalttag_geburtstag_am_folgetag() {
        let k = greg();
        let g = k.datum("2000-02-29").unwrap().von;
        assert_eq!(k.alter(g, k.datum("2001-02-28").unwrap().von).unwrap(), 0);
        assert_eq!(k.alter(g, k.datum("2001-03-01").unwrap().von).unwrap(), 1);
        assert_eq!(k.alter(g, k.datum("2004-02-29").unwrap().von).unwrap(), 4);
    }

    #[test]
    fn ungueltige_daten_geben_fehler() {
        let k = greg();
        assert!(k.datum("2027-02-29").is_err());
        assert!(k.datum("31. April 2027").is_err());
        assert!(k.datum("0").is_err());
        assert!(k.datum("Brumaire 2027").is_err());
        assert!(k.datum("").is_err());
        assert!(k.datum("2027-13").is_err());
    }

    #[test]
    fn ungenaue_daten_sind_intervalle() {
        let k = greg();
        let jahr = k.datum("1989").unwrap();
        assert_eq!(k.beschreibe(&jahr), "1. Januar 1989 bis 31. Dezember 1989");
        let um = k.datum("um 1984").unwrap();
        assert_eq!(k.beschreibe(&um), "1. Januar 1983 bis 31. Dezember 1985");
        let monat = k.datum("um 2026-08").unwrap();
        assert_eq!(k.beschreibe(&monat), "1. Juli 2026 bis 30. September 2026");
    }

    #[test]
    fn grenzen_geben_fehler_statt_absturz() {
        let k = greg();
        assert!(k.datum("2026-01-4294967297").is_err());
        assert!(k.datum("4294967297. Mai 2026").is_err());
        assert!(k.datum("9999999999").is_err());
        assert!(k.tag_aus_tageszahl(i64::MAX).is_err());
        let bezug = k.datum("2026").unwrap();
        assert!(k.geburt_aus_alter(i64::MAX, &bezug).is_err());
    }

    #[test]
    fn alter_im_geburtszeitraum_beginnt_bei_null() {
        let k = greg();
        let g = k.datum("1989").unwrap();
        assert_eq!(
            k.alter_spanne(&g, &k.datum("1989").unwrap()).unwrap(),
            (0, 0)
        );
        assert_eq!(
            k.alter_spanne(&g, &k.datum("1990").unwrap()).unwrap(),
            (0, 1)
        );
        assert!(k.alter_spanne(&g, &k.datum("1988").unwrap()).is_err());
    }

    #[test]
    fn feiertag_letzter_tag() {
        let k = greg();
        let f = k.feiertage(2028).unwrap();
        assert_eq!(k.formatiere(f[0].1), "29. Februar 2028");
    }

    #[test]
    fn geburt_aus_alter_ist_spanne() {
        let k = greg();
        let bezug = k.datum("April 2027").unwrap();
        let g = k.geburt_aus_alter(24, &bezug).unwrap();
        assert_eq!(k.beschreibe(&g), "2. April 2002 bis 30. April 2003");
    }
}
