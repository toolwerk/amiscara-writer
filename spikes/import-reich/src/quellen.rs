//! Liest die drei Quellen in Rohform. Hier wird nur zerlegt, nicht gedeutet.
//!
//! Jede Zeile mit Inhalt wird einer Einheit zugeordnet (Eintrag, Verweis,
//! nicht Übernommenes oder Textblock). Was übrig bleibt, steht in `offen`
//! und zeigt eine Lücke im Zerleger.

use crate::eintrag::Typ;

/// Eine Zeile der Quelle mit ihrer Nummer (ab 1).
#[derive(Clone, Debug)]
pub struct Zeile {
    pub nr: usize,
    pub text: String,
}

/// Buchführung darüber, welche Zeilen vergeben sind.
struct Abdeckung {
    vergeben: Vec<bool>,
}

impl Abdeckung {
    fn neu(anzahl: usize) -> Self {
        Self {
            vergeben: vec![false; anzahl + 1],
        }
    }

    fn vergib(&mut self, nr: usize) {
        if let Some(platz) = self.vergeben.get_mut(nr) {
            *platz = true;
        }
    }

    fn offen(&self, zeilen: &[Zeile]) -> Vec<usize> {
        zeilen
            .iter()
            .filter(|z| ist_inhalt(&z.text))
            .filter(|z| !self.vergeben.get(z.nr).copied().unwrap_or(false))
            .map(|z| z.nr)
            .collect()
    }
}

fn ist_inhalt(text: &str) -> bool {
    let t = text.trim();
    !t.is_empty() && t != "---"
}

/// Zerlegt einen Text in Zeilen und lässt das Front Matter weg.
pub fn zeilen(text: &str) -> Vec<Zeile> {
    let alle: Vec<&str> = text.trim_start_matches('\u{feff}').lines().collect();
    let mut start = 0;
    if alle.first().is_some_and(|l| l.trim_end() == "---")
        && let Some(ende) = alle.iter().skip(1).position(|l| l.trim_end() == "---")
    {
        start = ende + 2;
    }
    alle.iter()
        .enumerate()
        .skip(start)
        .map(|(i, l)| Zeile {
            nr: i + 1,
            text: (*l).to_string(),
        })
        .collect()
}

/// Überschrift der Ebene und Titel, sonst `None`.
pub fn ueberschrift(text: &str) -> Option<(usize, &str)> {
    let ebene = text.chars().take_while(|c| *c == '#').count();
    if ebene == 0 {
        return None;
    }
    text[ebene..].strip_prefix(' ').map(|t| (ebene, t.trim()))
}

/// Inhalt eines Listenpunkts, sonst `None`.
pub fn listenpunkt(text: &str) -> Option<&str> {
    let t = text.trim_start();
    t.strip_prefix("- ").or_else(|| t.strip_prefix("* "))
}

/// Angaben, die in einer Figurenüberschrift stecken.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Kopf {
    pub name: String,
    pub rolle: Option<String>,
    pub geburtsname: Option<String>,
    pub geburt: Option<String>,
    pub geburt_ungefaehr: bool,
    pub tod: Option<String>,
    pub alter: Option<String>,
}

const TRENNER: [&str; 5] = [" --- ", " \u{2014} ", " \u{2013} ", " -- ", " - "];

/// Teilt eine Überschrift in Name und Rolle und zieht Klammern mit
/// Lebensdaten oder Alter heraus.
pub fn teile_ueberschrift(titel: &str) -> Kopf {
    let mut kopf = Kopf::default();
    let rest = ziehe_klammern(titel, &mut kopf);
    let schnitt = TRENNER
        .iter()
        .filter_map(|t| rest.find(t).map(|i| (i, t.len())))
        .min();
    let (name, rolle) = match schnitt {
        Some((i, laenge)) => (&rest[..i], Some(rest[i + laenge..].trim())),
        None => (rest.as_str(), None),
    };
    let mut name = name.trim().to_string();
    if let Some((vor, nach)) = name.clone().split_once(", geb. ") {
        kopf.geburtsname = Some(nach.trim().to_string());
        name = vor.trim().to_string();
    }
    kopf.name = name;
    let rest_rolle = rolle.map(str::to_string).filter(|r| !r.is_empty());
    kopf.rolle = match (kopf.rolle.take(), rest_rolle) {
        (Some(a), Some(b)) => Some(format!("{a}, {b}")),
        (a, b) => a.or(b),
    };
    kopf
}

fn ziehe_klammern(titel: &str, kopf: &mut Kopf) -> String {
    let mut ergebnis = String::new();
    let mut rest = titel;
    while let Some(auf) = rest.find('(') {
        let Some(zu) = rest[auf..].find(')').map(|i| auf + i) else {
            break;
        };
        let innen = rest[auf + 1..zu].trim();
        ergebnis.push_str(&rest[..auf]);
        if !werte_klammer(innen, kopf) {
            ergebnis.push_str(&rest[auf..=zu]);
        }
        rest = &rest[zu + 1..];
    }
    ergebnis.push_str(rest);
    ergebnis.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `true`, wenn die Klammer Lebensdaten oder ein Alter enthält.
fn werte_klammer(innen: &str, kopf: &mut Kopf) -> bool {
    let jahr = |s: &str| s.len() == 4 && s.chars().all(|c| c.is_ascii_digit());
    // Lebensspanne: zwei Jahreszahlen mit Strichen dazwischen.
    let teile: Vec<&str> = innen
        .split(['-', '\u{2013}', '\u{2014}'])
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .collect();
    if let [von, bis] = teile.as_slice()
        && jahr(von)
        && jahr(bis)
    {
        kopf.geburt = Some((*von).to_string());
        kopf.tod = Some((*bis).to_string());
        return true;
    }
    if let Some(nach) = innen.strip_prefix('\u{2020}')
        && jahr(nach.trim())
    {
        kopf.tod = Some(nach.trim().to_string());
        return true;
    }
    if innen.starts_with("geb")
        && let Some(geburt) = crate::eintrag::geburt_aus(innen)
    {
        kopf.geburt = Some(geburt.iso);
        kopf.geburt_ungefaehr = geburt.ungefaehr;
        // Der Text hinter dem Komma ist nur dann ein Alter, wenn sich eines
        // lesen lässt, sonst beschreibt er die Rolle.
        if let Some((_, nach)) = innen.split_once(',') {
            let nach = nach.trim();
            let ziel = if crate::eintrag::alter_aus(nach).is_empty() {
                &mut kopf.rolle
            } else {
                &mut kopf.alter
            };
            *ziel = Some(nach.to_string()).filter(|t| !t.is_empty());
        }
        return true;
    }
    let ziffern: String = innen.chars().take_while(char::is_ascii_digit).collect();
    let danach = innen[ziffern.len()..].trim_start();
    if (1..4).contains(&ziffern.len()) && (danach.is_empty() || danach.starts_with(',')) {
        kopf.alter = Some(ziffern);
        // Der Rest hinter dem Komma beschreibt die Rolle.
        kopf.rolle = danach
            .strip_prefix(',')
            .map(|r| r.trim().to_string())
            .filter(|r| !r.is_empty());
        return true;
    }
    false
}

/// Eine Zeile der Form `**Feld**: Wert`.
#[derive(Debug, PartialEq)]
pub struct Feldzeile<'a> {
    pub label: &'a str,
    /// Zusatz zwischen Feldname und Doppelpunkt (Klammer oder Kursivtitel).
    pub anmerkung: &'a str,
    pub wert: &'a str,
}

/// Erkennt Feldzeilen. Der Doppelpunkt darf im oder hinter dem Fettdruck
/// stehen, dazwischen sind nur Klammern und Kursivtitel erlaubt.
pub fn feldzeile(text: &str) -> Option<Feldzeile<'_>> {
    let nach = text.strip_prefix("**")?;
    let ende = nach.find("**")?;
    let innen = &nach[..ende];
    let rest = &nach[ende + 2..];
    if let Some(label) = innen.strip_suffix(':') {
        return Some(Feldzeile {
            label: label.trim(),
            anmerkung: "",
            wert: rest.trim(),
        });
    }
    let mut hinten = rest;
    loop {
        hinten = hinten.trim_start();
        if hinten.starts_with('(') {
            hinten = &hinten[hinten.find(')')? + 1..];
        } else if let Some(kursiv) = hinten.strip_prefix('*') {
            hinten = &kursiv[kursiv.find('*')? + 1..];
        } else {
            break;
        }
    }
    let wert = hinten.strip_prefix(':')?;
    Some(Feldzeile {
        label: innen.trim(),
        anmerkung: rest[..rest.len() - hinten.len()].trim(),
        wert: wert.trim(),
    })
}

/// Eine Figur, wie sie in der Figurendatei steht.
#[derive(Debug)]
pub struct FigurRoh {
    /// Titel der Überschrift, bei Sammelabsätzen der fette Name.
    pub titel: String,
    pub abschnitt: String,
    pub zeile: usize,
    pub rumpf: Vec<Zeile>,
    /// Aus einem Sammelabsatz ohne eigene Überschrift.
    pub entwurf: bool,
}

#[derive(Debug, Default)]
pub struct Figurendatei {
    pub figuren: Vec<FigurRoh>,
    /// Überschriften, die nur Sammelabsätze enthalten (Zeile, Titel).
    pub sammelabschnitte: Vec<(usize, String)>,
    /// Text ohne Eintrag, zum Beispiel Vorbemerkungen.
    pub textbloecke: Vec<Zeile>,
    /// Anzahl der Zeilen mit `### ` in der Quelle (Prüfsumme).
    pub ueberschriften: usize,
    pub offen: Vec<usize>,
}

/// Zerlegt einen Sammelabsatz an den fetten Namen. Ein Name beginnt am
/// Absatzanfang oder nach `·` bzw. Komma. Die Teile sind wörtliche
/// Ausschnitte des Absatzes.
pub fn teile_sammelabsatz(absatz: &str) -> Vec<(String, String)> {
    let mut starts: Vec<(usize, String)> = Vec::new();
    let mut ab = 0;
    while let Some(i) = absatz[ab..].find("**").map(|i| ab + i) {
        let Some(ende) = absatz[i + 2..].find("**").map(|e| i + 2 + e) else {
            break;
        };
        let davor = absatz[..i].trim_end();
        if davor.is_empty() || davor.ends_with('\u{b7}') || davor.ends_with(',') {
            let name = absatz[i + 2..ende].trim_end_matches(':').trim();
            starts.push((i, name.to_string()));
        }
        ab = ende + 2;
    }
    starts
        .iter()
        .enumerate()
        .map(|(n, (i, name))| {
            let bis = starts.get(n + 1).map_or(absatz.len(), |s| s.0);
            let text = absatz[*i..bis]
                .trim_end()
                .trim_end_matches(['\u{b7}', ','])
                .trim_end();
            (name.clone(), text.to_string())
        })
        .collect()
}

pub fn lies_figuren(text: &str) -> Figurendatei {
    let alle = zeilen(text);
    let mut datei = Figurendatei::default();
    let mut abdeckung = Abdeckung::neu(alle.last().map_or(0, |z| z.nr));
    let mut abschnitt = String::new();
    let mut offen_figur: Option<usize> = None;
    let mut im_sammler = false;
    for z in &alle {
        if let Some((ebene, titel)) = ueberschrift(&z.text) {
            abdeckung.vergib(z.nr);
            if ebene <= 2 {
                abschnitt = titel.to_string();
                offen_figur = None;
                im_sammler = false;
                continue;
            }
            if ebene == 3 {
                datei.ueberschriften += 1;
                im_sammler = titel.starts_with("Nebenfiguren");
                if im_sammler {
                    datei.sammelabschnitte.push((z.nr, titel.to_string()));
                    offen_figur = None;
                } else {
                    datei.figuren.push(FigurRoh {
                        titel: titel.to_string(),
                        abschnitt: abschnitt.clone(),
                        zeile: z.nr,
                        rumpf: Vec::new(),
                        entwurf: false,
                    });
                    offen_figur = Some(datei.figuren.len() - 1);
                }
                continue;
            }
        }
        if let Some(i) = offen_figur {
            datei.figuren[i].rumpf.push(z.clone());
            abdeckung.vergib(z.nr);
            continue;
        }
        if !ist_inhalt(&z.text) {
            continue;
        }
        abdeckung.vergib(z.nr);
        let teile = if z.text.starts_with("**") {
            teile_sammelabsatz(&z.text)
        } else {
            Vec::new()
        };
        if teile.is_empty() {
            datei.textbloecke.push(z.clone());
            continue;
        }
        if !im_sammler
            && datei
                .sammelabschnitte
                .last()
                .is_none_or(|(_, t)| *t != abschnitt)
        {
            datei.sammelabschnitte.push((z.nr, abschnitt.clone()));
        }
        for (name, teil) in teile {
            datei.figuren.push(FigurRoh {
                titel: name,
                abschnitt: abschnitt.clone(),
                zeile: z.nr,
                rumpf: vec![Zeile {
                    nr: z.nr,
                    text: teil,
                }],
                entwurf: true,
            });
        }
    }
    datei.offen = abdeckung.offen(&alle);
    datei
}

/// Eine Datenzeile der Figuren-CSV.
#[derive(Debug, Default)]
pub struct CsvZeile {
    /// Nummer der Datenzeile ab 1.
    pub nr: usize,
    pub name: String,
    pub spalten: Vec<(String, String)>,
}

impl CsvZeile {
    pub fn wert(&self, spalte: &str) -> &str {
        self.spalten
            .iter()
            .find(|(s, _)| s == spalte)
            .map_or("", |(_, w)| w.trim())
    }
}

#[derive(Debug, Default)]
pub struct Csvdatei {
    pub kopf: Vec<String>,
    pub zeilen: Vec<CsvZeile>,
    /// Datenzeilen ohne Namen.
    pub ohne_namen: Vec<usize>,
}

pub fn lies_csv(text: &str) -> Result<Csvdatei, String> {
    let mut leser = csv::ReaderBuilder::new()
        .flexible(false)
        .from_reader(text.trim_start_matches('\u{feff}').as_bytes());
    let kopf: Vec<String> = leser
        .headers()
        .map_err(|e| format!("CSV-Kopfzeile: {e}"))?
        .iter()
        .map(str::to_string)
        .collect();
    let namensspalte = kopf
        .iter()
        .position(|s| s == "Namen")
        .ok_or("CSV ohne Spalte \"Namen\"")?;
    let mut datei = Csvdatei {
        kopf: kopf.clone(),
        ..Csvdatei::default()
    };
    for (i, satz) in leser.records().enumerate() {
        let satz = satz.map_err(|e| format!("CSV-Datenzeile {}: {e}", i + 1))?;
        let name = satz.get(namensspalte).unwrap_or("").trim().to_string();
        if name.is_empty() {
            datei.ohne_namen.push(i + 1);
            continue;
        }
        datei.zeilen.push(CsvZeile {
            nr: i + 1,
            name,
            spalten: kopf
                .iter()
                .cloned()
                .zip(satz.iter().map(str::to_string))
                .collect(),
        });
    }
    Ok(datei)
}

/// Wie eine Kategorie des Lexikons behandelt wird.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Behandlung {
    Eintraege {
        typ: Typ,
        pruefen: bool,
        kalender: bool,
    },
    /// Nur gegen die Figuren abgleichen.
    Abgleich,
    NichtUebernehmen,
}

/// Feste Zuordnung Kategorie zu Typ. Der zweite Wert sagt, ob die Kategorie
/// bekannt ist.
pub fn behandlung(kategorie: &str) -> (Behandlung, bool) {
    let titel = ohne_nummer(kategorie);
    let ein = |typ, pruefen, kalender| Behandlung::Eintraege {
        typ,
        pruefen,
        kalender,
    };
    let b = match titel {
        "\u{c4}mter und Beh\u{f6}rden" | "Religion und Kulte" => ein(Typ::Gruppe, false, false),
        "Formulare und Aktenzeichen"
        | "V\u{f6}lker und Wesen"
        | "Wirtschaft"
        | "Begriffe und Fachsprache"
        | "Kultur und Volks\u{fc}berlieferung"
        | "Reichsenergiewesen" => ein(Typ::Begriff, false, false),
        "Gesetze und Verordnungen" | "Magie" => ein(Typ::Regel, false, false),
        "Orte und Geografie" => ein(Typ::Ort, false, false),
        "Reichsfeiertage und Termine" => ein(Typ::Ereignis, false, true),
        t if t.starts_with("Figuren") => Behandlung::Abgleich,
        t if t.starts_with("Offene Punkte") => Behandlung::NichtUebernehmen,
        t if t.starts_with("Buch-") || t.contains("Nachtr\u{e4}ge") => {
            ein(Typ::Begriff, true, false)
        }
        _ => return (ein(Typ::Begriff, true, false), false),
    };
    (b, true)
}

/// Entfernt eine führende Gliederungsnummer wie `10a. `.
pub fn ohne_nummer(titel: &str) -> &str {
    match titel.split_once(". ") {
        Some((nr, rest)) if nr.starts_with(|c: char| c.is_ascii_digit()) && nr.len() <= 4 => rest,
        _ => titel,
    }
}

fn ist_kuerzel(s: &str) -> bool {
    let grossbuchstaben = s.chars().filter(|c| c.is_uppercase()).count();
    let ziffern = s.chars().filter(char::is_ascii_digit).count();
    let klein = s.chars().filter(|c| c.is_lowercase()).count();
    grossbuchstaben >= 1
        && grossbuchstaben + ziffern >= 2
        && klein <= 2
        && !s.contains(' ')
        && s.chars().count() <= 20
}

/// Kürzel im Kopf einer Überschrift: eines, ein Bereich wie `X-4 bis X-6`,
/// eine Reihe wie `X-4 / X-5` oder ein Kürzel mit Zusatz wie `X-4/alt`.
/// Eine Reihe ergibt je Kürzel einen Eintrag.
fn kopfkuerzel(s: &str) -> Option<Vec<String>> {
    let reihe: Vec<&str> = s.split(" / ").map(str::trim).collect();
    if reihe.len() > 1 {
        return reihe
            .iter()
            .all(|t| ist_kuerzel(t))
            .then(|| reihe.iter().map(|t| (*t).to_string()).collect());
    }
    let bereich = s
        .split_once(" bis ")
        .is_some_and(|(a, b)| ist_kuerzel(a) && ist_kuerzel(b));
    let zusatz = !s.contains(' ') && s.split_once('/').is_some_and(|(a, _)| ist_kuerzel(a));
    (ist_kuerzel(s) || bereich || zusatz).then(|| vec![s.to_string()])
}

/// Trennt Name und Kürzel einer Lexikonüberschrift.
pub fn name_und_aliase(titel: &str) -> (String, Vec<String>) {
    if let Some((kopf, rest)) = titel.split_once(" - ")
        && let Some(mut aliase) = kopfkuerzel(kopf.trim())
    {
        let (name, weitere) = name_und_aliase(rest.trim());
        aliase.extend(weitere);
        return (name, aliase);
    }
    if let Some(ohne) = titel.strip_suffix(')')
        && let Some((name, innen)) = ohne.rsplit_once(" (")
        && ist_kuerzel(innen.trim())
    {
        return (name.trim().to_string(), vec![innen.trim().to_string()]);
    }
    (titel.trim().to_string(), Vec::new())
}

#[derive(Debug)]
pub struct LexikonRoh {
    /// Überschrift bzw. fetter Name, so wie in der Quelle.
    pub titel: String,
    pub kategorie: String,
    pub typ: Typ,
    pub pruefen: bool,
    pub kalender: bool,
    pub zeile: usize,
    pub rumpf: Vec<Zeile>,
}

/// Ein Punkt der Figuren-Schnellreferenz.
#[derive(Debug)]
pub struct Referenz {
    pub zeile: usize,
    pub text: String,
    /// `true` bei einer eigenen Unterüberschrift mit Beschreibung.
    pub ueberschrift: bool,
    /// Beschreibung unter einer Unterüberschrift.
    pub rumpf: Vec<Zeile>,
}

#[derive(Debug)]
pub struct Uebersprungen {
    pub zeile: usize,
    pub kategorie: String,
    pub text: String,
    pub grund: &'static str,
}

#[derive(Debug, Default)]
pub struct Lexikon {
    pub eintraege: Vec<LexikonRoh>,
    pub referenzen: Vec<Referenz>,
    pub nicht_uebernommen: Vec<Uebersprungen>,
    pub textbloecke: Vec<Zeile>,
    pub unbekannte_kategorien: Vec<String>,
    /// Anzahl der Zeilen mit `### ` oder `#### ` in der Quelle (Prüfsumme).
    pub ueberschriften: usize,
    /// Überschriften ohne eigene Einheit: Sammler, Gruppen und
    /// Unterüberschriften innerhalb eines Eintrags.
    pub gliederung: usize,
    pub offen: Vec<usize>,
}

#[derive(Clone, Copy)]
enum Ziel {
    Nirgends,
    Eintrag(usize),
    Referenz,
}

pub fn lies_lexikon(text: &str) -> Lexikon {
    let alle = zeilen(text);
    let mut lex = Lexikon::default();
    let mut abdeckung = Abdeckung::neu(alle.last().map_or(0, |z| z.nr));
    let mut kategorie = String::new();
    let mut art: Option<Behandlung> = None;
    let mut ziel = Ziel::Nirgends;
    let mut sammler = false;
    for z in &alle {
        if let Some((ebene, titel)) = ueberschrift(&z.text) {
            abdeckung.vergib(z.nr);
            if ebene <= 2 {
                kategorie = ohne_nummer(titel).to_string();
                art = None;
                if ebene == 2 {
                    let (b, bekannt) = behandlung(titel);
                    art = Some(b);
                    if !bekannt {
                        lex.unbekannte_kategorien.push(kategorie.clone());
                    }
                }
                ziel = Ziel::Nirgends;
                sammler = false;
                continue;
            }
            if ebene <= 4 {
                lex.ueberschriften += 1;
            }
            match art {
                Some(Behandlung::Eintraege {
                    typ,
                    pruefen,
                    kalender,
                }) if ebene == 3 => {
                    sammler = titel.starts_with("Nachtr\u{e4}ge");
                    if sammler {
                        lex.gliederung += 1;
                        ziel = Ziel::Nirgends;
                    } else {
                        lex.eintraege.push(LexikonRoh {
                            titel: titel.to_string(),
                            kategorie: kategorie.clone(),
                            typ,
                            pruefen,
                            kalender,
                            zeile: z.nr,
                            rumpf: Vec::new(),
                        });
                        ziel = Ziel::Eintrag(lex.eintraege.len() - 1);
                    }
                    continue;
                }
                Some(Behandlung::Abgleich) if ebene == 3 => {
                    lex.gliederung += 1;
                    ziel = Ziel::Nirgends;
                    continue;
                }
                Some(Behandlung::Abgleich) if ebene == 4 => {
                    lex.referenzen.push(Referenz {
                        zeile: z.nr,
                        text: titel.to_string(),
                        ueberschrift: true,
                        rumpf: Vec::new(),
                    });
                    ziel = Ziel::Referenz;
                    continue;
                }
                Some(Behandlung::NichtUebernehmen) | None => {
                    lex.nicht_uebernommen.push(Uebersprungen {
                        zeile: z.nr,
                        kategorie: kategorie.clone(),
                        text: titel.to_string(),
                        grund: "\u{dc}berschrift in nicht \u{fc}bernommenem Abschnitt",
                    });
                    ziel = Ziel::Nirgends;
                    continue;
                }
                // Tiefere Überschriften gehören zum laufenden Eintrag.
                Some(_) => {
                    if ebene <= 4 {
                        lex.gliederung += 1;
                    }
                }
            }
        }
        // Fette Absätze in einem Sammler sind eigene Einträge.
        if sammler
            && let Some(Behandlung::Eintraege {
                typ,
                pruefen,
                kalender,
            }) = art
            && let Some(titel) = fetter_anfang(&z.text)
        {
            abdeckung.vergib(z.nr);
            lex.eintraege.push(LexikonRoh {
                titel,
                kategorie: kategorie.clone(),
                typ,
                pruefen,
                kalender,
                zeile: z.nr,
                rumpf: vec![z.clone()],
            });
            ziel = Ziel::Eintrag(lex.eintraege.len() - 1);
            continue;
        }
        let punkt = listenpunkt(&z.text);
        if art == Some(Behandlung::Abgleich)
            && let Some(punkt) = punkt
            && !matches!(ziel, Ziel::Referenz)
        {
            abdeckung.vergib(z.nr);
            lex.referenzen.push(Referenz {
                zeile: z.nr,
                text: punkt.to_string(),
                ueberschrift: false,
                rumpf: Vec::new(),
            });
            continue;
        }
        match ziel {
            Ziel::Eintrag(i) => {
                lex.eintraege[i].rumpf.push(z.clone());
                abdeckung.vergib(z.nr);
            }
            Ziel::Referenz => {
                abdeckung.vergib(z.nr);
                if let Some(r) = lex.referenzen.last_mut()
                    && ist_inhalt(&z.text)
                {
                    r.rumpf.push(z.clone());
                }
            }
            Ziel::Nirgends if !ist_inhalt(&z.text) => {}
            Ziel::Nirgends => {
                abdeckung.vergib(z.nr);
                match punkt {
                    Some(punkt) => lex.nicht_uebernommen.push(Uebersprungen {
                        zeile: z.nr,
                        kategorie: kategorie.clone(),
                        text: punkt.to_string(),
                        grund: "Listenpunkt ohne eigene \u{dc}berschrift",
                    }),
                    None => lex.textbloecke.push(z.clone()),
                }
            }
        }
    }
    lex.offen = abdeckung.offen(&alle);
    lex
}

/// Fetter Name am Zeilenanfang, ohne abschließenden Doppelpunkt.
fn fetter_anfang(text: &str) -> Option<String> {
    let nach = text.strip_prefix("**")?;
    let ende = nach.find("**")?;
    Some(nach[..ende].trim_end_matches(':').trim().to_string()).filter(|s| !s.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ueberschrift_wird_in_name_und_rolle_geteilt() {
        for titel in [
            "Erika Beispiel - Die Probe",
            "Erika Beispiel --- Die Probe",
            "Erika Beispiel \u{2014} Die Probe",
        ] {
            let kopf = teile_ueberschrift(titel);
            assert_eq!(kopf.name, "Erika Beispiel", "{titel}");
            assert_eq!(kopf.rolle.as_deref(), Some("Die Probe"), "{titel}");
        }
        let kopf = teile_ueberschrift("Karl-Otto Muster");
        assert_eq!((kopf.name.as_str(), kopf.rolle), ("Karl-Otto Muster", None));
    }

    #[test]
    fn klammern_liefern_lebensdaten_oder_alter() {
        let kopf = teile_ueberschrift("Erika Muster, geb. Probe (1901--1980) --- Tante");
        assert_eq!(kopf.name, "Erika Muster");
        assert_eq!(kopf.geburtsname.as_deref(), Some("Probe"));
        assert_eq!(kopf.geburt.as_deref(), Some("1901"));
        assert_eq!(kopf.tod.as_deref(), Some("1980"));
        assert_eq!(kopf.rolle.as_deref(), Some("Tante"));

        let kopf = teile_ueberschrift("Otto Klein (17, nebenbei Imker)");
        assert_eq!(kopf.alter.as_deref(), Some("17"));
        assert_eq!(kopf.rolle.as_deref(), Some("nebenbei Imker"));

        let kopf = teile_ueberschrift("Ulf - Seiler (geb. um 1412, 143 Winter gez\u{e4}hlt)");
        assert_eq!(kopf.geburt.as_deref(), Some("1412"));
        assert!(kopf.geburt_ungefaehr);
        assert_eq!(kopf.alter.as_deref(), Some("143 Winter gez\u{e4}hlt"));

        let kopf = teile_ueberschrift("Ulf (geb. 1412, am Fluss)");
        assert_eq!(kopf.geburt.as_deref(), Some("1412"));
        assert_eq!(kopf.alter, None);
        assert_eq!(kopf.rolle.as_deref(), Some("am Fluss"));

        let kopf = teile_ueberschrift("Ida Alt (\u{2020} 1533)");
        assert_eq!(kopf.tod.as_deref(), Some("1533"));

        let kopf = teile_ueberschrift("Nils Neu - Bote (Nachfolger)");
        assert_eq!(kopf.rolle.as_deref(), Some("Bote (Nachfolger)"));
    }

    #[test]
    fn feldzeilen_mit_und_ohne_zusatz() {
        let f = feldzeile("**Beruf**: Imkerin").expect("Feld");
        assert_eq!((f.label, f.wert), ("Beruf", "Imkerin"));
        let f = feldzeile("**Rolle in Buch 2** *Titel* (Entwurf): Gast").expect("Feld");
        assert_eq!(f.label, "Rolle in Buch 2");
        assert_eq!(f.anmerkung, "*Titel* (Entwurf)");
        assert_eq!(f.wert, "Gast");
        let f = feldzeile("**Alter:** 40").expect("Feld");
        assert_eq!((f.label, f.wert), ("Alter", "40"));
        assert!(feldzeile("**Mia** geht fort: bald").is_none());
        assert!(feldzeile("Kein Feld: hier").is_none());
    }

    #[test]
    fn figurendatei_mit_sammelabsatz() {
        let text = "---\nx: 1\n---\n# Figuren\n\n## Haupt\n\n### Mia Probe - Gast\n\n\
                    **Alter**: 4\n\nProsa.\n\n## Nebenbei\n\n**Ada** (Katze) \u{b7} **Bo**, \
                    **Cy** (Hund)\n\n## Mehr\n\nVorbemerkung.\n\n### Nebenfiguren X\n\n\
                    **die Eule** (wacht)\n";
        let datei = lies_figuren(text);
        let namen: Vec<&str> = datei.figuren.iter().map(|f| f.titel.as_str()).collect();
        assert_eq!(namen, ["Mia Probe - Gast", "Ada", "Bo", "Cy", "die Eule"]);
        assert_eq!(datei.figuren[1].rumpf[0].text, "**Ada** (Katze)");
        assert!(datei.figuren[1].entwurf && !datei.figuren[0].entwurf);
        assert_eq!(datei.ueberschriften, 2);
        assert_eq!(datei.sammelabschnitte.len(), 2);
        assert_eq!(datei.textbloecke.len(), 1);
        assert!(datei.offen.is_empty());
    }

    #[test]
    fn csv_mit_mehrzeiligen_feldern() {
        let text = "\"Namen\",\"Typ\",\"Alter\"\n\"Mia\",\"Mensch\",\"4\n\nlang, \"\"zitiert\"\"\"\n\"\",\"x\",\"\"\n";
        let datei = lies_csv(text).expect("CSV");
        assert_eq!(datei.zeilen.len(), 1);
        assert_eq!(datei.zeilen[0].wert("Alter"), "4\n\nlang, \"zitiert\"");
        assert_eq!(datei.ohne_namen, [2]);
        assert!(lies_csv("\"Vorname\"\n\"a\"\n").is_err());
        assert!(lies_csv("\"Namen\",\"Typ\"\n\"a\"\n").is_err());
    }

    #[test]
    fn kategorie_bestimmt_den_typ() {
        let typ = |k| match behandlung(k).0 {
            Behandlung::Eintraege { typ, .. } => Some(typ),
            _ => None,
        };
        assert_eq!(typ("1. \u{c4}mter und Beh\u{f6}rden"), Some(Typ::Gruppe));
        assert_eq!(typ("3. Gesetze und Verordnungen"), Some(Typ::Regel));
        assert_eq!(typ("4. Orte und Geografie"), Some(Typ::Ort));
        assert_eq!(typ("5. V\u{f6}lker und Wesen"), Some(Typ::Begriff));
        assert_eq!(
            behandlung("11. Reichsfeiertage und Termine").0,
            Behandlung::Eintraege {
                typ: Typ::Ereignis,
                pruefen: false,
                kalender: true
            }
        );
        assert_eq!(behandlung("9. Figuren - Kurz").0, Behandlung::Abgleich);
        assert_eq!(
            behandlung("12. Offene Punkte (Probe)").0,
            Behandlung::NichtUebernehmen
        );
        let (b, bekannt) = behandlung("14b. Buch-2-Welt: Probe");
        assert!(bekannt);
        assert!(matches!(b, Behandlung::Eintraege { pruefen: true, .. }));
        assert!(!behandlung("Ganz Neues").1);
    }

    #[test]
    fn kuerzel_werden_aliase() {
        let fall = |t: &str| name_und_aliase(t);
        assert_eq!(
            fall("ABC - Amt f\u{fc}r Proben"),
            ("Amt f\u{fc}r Proben".into(), vec!["ABC".into()])
        );
        assert_eq!(
            fall("X-4 bis X-6 - Kartensatz"),
            ("Kartensatz".into(), vec!["X-4 bis X-6".into()])
        );
        assert_eq!(
            fall("Amt der Proben (ADP)"),
            ("Amt der Proben".into(), vec!["ADP".into()])
        );
        assert_eq!(
            fall("Y-4 / Y-5 - Karten").1,
            vec!["Y-4".to_string(), "Y-5".to_string()]
        );
        assert_eq!(fall("Y-9/alt - Probefall").1, vec!["Y-9/alt".to_string()]);
        assert_eq!(fall("Hafen / Kai - Ort").1, Vec::<String>::new());
        assert_eq!(fall("Musterstadt - Hafenort").1, Vec::<String>::new());
        assert_eq!(fall("Listen (Probe)").0, "Listen (Probe)");
    }

    #[test]
    fn lexikon_zaehlt_jede_einheit() {
        let text = "# Lex\n\nVorwort.\n\n## 1. Magie\n\n### Eins\nText.\n- Punkt im Eintrag\n\n\
                    ## 9. Figuren - Kurz\n\n### Gruppe\n- Mia, 4\n\n#### Neu\nBeschreibung.\n\n\
                    ## Sammlung (Nachtr\u{e4}ge)\n\n### Nachtr\u{e4}ge A\n\n**Zwei:** Text.\nFolge.\n\n\
                    **Drei (D3):** Text.\n\n## 12. Offene Punkte\n\n- offen\n";
        let lex = lies_lexikon(text);
        let namen: Vec<&str> = lex.eintraege.iter().map(|e| e.titel.as_str()).collect();
        assert_eq!(namen, ["Eins", "Zwei", "Drei (D3)"]);
        assert_eq!(lex.eintraege[0].typ, Typ::Regel);
        assert!(lex.eintraege[1].pruefen);
        assert_eq!(lex.referenzen.len(), 2);
        assert_eq!(lex.nicht_uebernommen.len(), 1);
        assert_eq!(lex.textbloecke.len(), 1);
        assert_eq!((lex.ueberschriften, lex.gliederung), (4, 2));
        assert!(lex.offen.is_empty());
        assert_eq!(lex.referenzen[1].rumpf[0].text, "Beschreibung.");
    }

    #[test]
    fn unterueberschrift_gehoert_zum_eintrag() {
        let lex = lies_lexikon("## 1. Magie\n\n### Eins\n\n#### Unterpunkt\nText.\n");
        assert_eq!(lex.eintraege.len(), 1);
        assert_eq!((lex.ueberschriften, lex.gliederung), (2, 1));
        assert!(lex.offen.is_empty());
    }
}
