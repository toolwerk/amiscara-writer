//! Spike: überführt Figurendatei, Figuren-CSV und Lexikon probeweise in
//! Almanach-Einträge und zählt Lücken, Widersprüche und Nacharbeit.
//! Die Quellen werden nur gelesen.

mod abgleich;
mod eintrag;
mod quellen;
mod zaehlung;

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};
use std::process::ExitCode;

use abgleich::{Protokoll, Quellenzahl};
use eintrag::{Eintrag, Typ};

const FIGUREN: &str = "Figuren.md";
const CSV: &str = "HFR-Figuren.csv";
const LEXIKON: &str = "Lexikon.md";
/// Liegt in jedem Ordner, den das Werkzeug selbst angelegt hat. Nur solche
/// Ordner leert `--ersetzen`.
const MARKE: &str = ".import-reich";

const HILFE: &str = "Aufruf: import-reich --quelle <Ordner> [--vergleich <Datei>]... \
[--aus <Ordner>] [--ersetzen]";

#[derive(Debug, PartialEq)]
struct Aufruf {
    quelle: PathBuf,
    vergleich: Vec<PathBuf>,
    aus: PathBuf,
    ersetzen: bool,
}

fn lies_aufruf(argumente: impl IntoIterator<Item = OsString>) -> Result<Aufruf, String> {
    let mut quelle = None;
    let mut vergleich = Vec::new();
    let mut aus = Path::new(env!("CARGO_MANIFEST_DIR")).join("ausgabe");
    let mut ersetzen = false;
    let mut rest = argumente.into_iter();
    while let Some(a) = rest.next() {
        let mut wert = || {
            rest.next()
                .map(PathBuf::from)
                .ok_or_else(|| format!("{} braucht einen Wert", a.to_string_lossy()))
        };
        match a.to_str() {
            Some("--quelle") => quelle = Some(wert()?),
            Some("--vergleich") => vergleich.push(wert()?),
            Some("--aus") => aus = wert()?,
            Some("--ersetzen") => ersetzen = true,
            _ => return Err(format!("Unbekannt: {}\n{HILFE}", a.to_string_lossy())),
        }
    }
    Ok(Aufruf {
        quelle: quelle.ok_or_else(|| format!("--quelle fehlt\n{HILFE}"))?,
        vergleich,
        aus,
        ersetzen,
    })
}

fn lies(pfad: &Path) -> Result<String, String> {
    fs::read_to_string(pfad).map_err(|e| format!("{}: {e}", pfad.display()))
}

/// Löst einen Zielpfad auf, der noch nicht ganz existieren muss.
fn aufgeloest(pfad: &Path) -> Result<PathBuf, String> {
    let absolut = std::path::absolute(pfad).map_err(|e| format!("{}: {e}", pfad.display()))?;
    if absolut.components().any(|c| c == Component::ParentDir) {
        return Err(format!(
            "{}: \"..\" ist im Zielpfad nicht erlaubt",
            pfad.display()
        ));
    }
    for vorfahr in absolut.ancestors() {
        if let Ok(echt) = vorfahr.canonicalize() {
            let rest = absolut.strip_prefix(vorfahr).map_err(|e| e.to_string())?;
            return Ok(echt.join(rest));
        }
    }
    Ok(absolut)
}

/// Liegt `pfad` in `ordner` oder ist er selbst dieser Ordner? Verglichen
/// werden Gerät und Dateinummer, nicht der Pfadtext: Ein Ordner kann über
/// mehrere Schreibweisen erreichbar sein.
fn liegt_in(pfad: &Path, ordner: &Path) -> bool {
    let nummer = |p: &Path| fs::metadata(p).ok().map(|m| (m.dev(), m.ino()));
    nummer(ordner).is_some_and(|gesucht| pfad.ancestors().any(|v| nummer(v) == Some(gesucht)))
}

/// Bereitet den Zielordner vor. Er muss im Ordner des Spikes oder im
/// temporären Ordner des Systems liegen, damit nie etwas in die Ablage der
/// Autorin oder in ein Buchprojekt gerät, und er darf sich mit keiner Quelle
/// überschneiden. Gelöscht wird nur mit `--ersetzen` und nur der Inhalt eines
/// Ordners, den das Werkzeug selbst angelegt hat.
fn bereite_ziel(aufruf: &Aufruf) -> Result<PathBuf, String> {
    let aus = aufgeloest(&aufruf.aus)?;
    let erlaubt = [
        PathBuf::from(env!("CARGO_MANIFEST_DIR")),
        std::env::temp_dir(),
    ];
    if !erlaubt.iter().any(|o| liegt_in(&aus, o)) {
        return Err(format!(
            "{}: Der Zielordner muss im Ordner des Spikes oder im tempor\u{e4}ren Ordner liegen",
            aus.display()
        ));
    }
    let echt = |p: &Path| {
        p.canonicalize()
            .map_err(|e| format!("{}: {e}", p.display()))
    };
    let quelle = echt(&aufruf.quelle)?;
    if liegt_in(&aus, &quelle) || liegt_in(&quelle, &aus) {
        return Err("Zielordner und Quellordner d\u{fc}rfen sich nicht \u{fc}berschneiden".into());
    }
    for datei in &aufruf.vergleich {
        if liegt_in(&echt(datei)?, &aus) {
            return Err("Zielordner enth\u{e4}lt eine Vergleichsdatei".into());
        }
    }
    let fehler = |e: std::io::Error| format!("{}: {e}", aus.display());
    // Die Marke bekommt nur ein Ordner, den dieses oder ein früherer Lauf
    // angelegt hat. Ein vorhandener leerer Ordner gehört nicht dem Werkzeug.
    let eigener = !aus.exists() || aus.join(MARKE).is_file();
    fs::create_dir_all(&aus).map_err(fehler)?;
    let inhalt: Vec<fs::DirEntry> = fs::read_dir(&aus)
        .map_err(fehler)?
        .collect::<Result<_, _>>()
        .map_err(fehler)?;
    if !inhalt.is_empty() {
        if !aufruf.ersetzen {
            return Err(format!(
                "{} ist nicht leer, --ersetzen leert den Ordner",
                aus.display()
            ));
        }
        if !aus.join(MARKE).is_file() {
            return Err(format!(
                "{} stammt nicht von diesem Werkzeug ({MARKE} fehlt), nichts gel\u{f6}scht",
                aus.display()
            ));
        }
        for e in inhalt {
            // `file_type` folgt keinen Verknüpfungen.
            if e.file_type().map_err(fehler)?.is_dir() {
                fs::remove_dir_all(e.path()).map_err(fehler)?;
            } else {
                fs::remove_file(e.path()).map_err(fehler)?;
            }
        }
    }
    if eigener {
        fs::write(aus.join(MARKE), "Ausgabe von import-reich\n").map_err(fehler)?;
    }
    // Die Ausgabe enthält Volltexte und darf in keinem Repo auftauchen.
    fs::write(aus.join(".gitignore"), "*\n").map_err(fehler)?;
    Ok(aus)
}

/// Namen aller Markdown-Dateien neben und unter dem Ordner über der Quelle.
/// Gelesen werden nur die Namen, Verknüpfungen werden nicht verfolgt.
fn seitennamen(quelle: &Path) -> Result<BTreeSet<String>, String> {
    let quelle = quelle
        .canonicalize()
        .map_err(|e| format!("{}: {e}", quelle.display()))?;
    let mut offen = vec![quelle.parent().unwrap_or(&quelle).to_path_buf()];
    let mut namen = BTreeSet::new();
    while let Some(ordner) = offen.pop() {
        // Nicht lesbare Ordner zählen nicht mit.
        let Ok(inhalt) = fs::read_dir(&ordner) else {
            continue;
        };
        for e in inhalt.flatten() {
            let pfad = e.path();
            let versteckt = e.file_name().to_string_lossy().starts_with('.');
            match e.file_type() {
                Ok(art) if art.is_dir() && !versteckt => offen.push(pfad),
                Ok(art) if art.is_file() && pfad.extension().is_some_and(|x| x == "md") => {
                    if let Some(name) = pfad.file_stem() {
                        namen.insert(abgleich::vereinheitlicht(&name.to_string_lossy()));
                    }
                }
                _ => {}
            }
        }
    }
    Ok(namen)
}

struct Lauf {
    quellen: Vec<Quellenzahl>,
    figuren: Vec<eintrag::Figur>,
    lexikon: Vec<Eintrag>,
    protokoll: Protokoll,
}

/// Stellt je Quelle die unabhängig gezählten Einträge dem gegenüber, was
/// umgewandelt oder ausdrücklich ausgelassen wurde. Die Texte stehen in der
/// Reihenfolge Figurendatei, CSV, Lexikon.
fn quellenzahlen(
    [figurentext, csvtext, lexikontext]: [&str; 3],
    figurendatei: &quellen::Figurendatei,
    csv: &quellen::Csvdatei,
    lex: &quellen::Lexikon,
    figuren: &[eintrag::Figur],
    lexikon: &[Eintrag],
) -> Vec<Quellenzahl> {
    let herkunft = |datei: &'static str| {
        figuren
            .iter()
            .flat_map(|f| &f.eintrag.quellen)
            .filter(move |q| q.starts_with(datei))
            .count()
    };
    let nicht_lex = lex.referenzen.len() + lex.nicht_uebernommen.len();
    vec![
        Quellenzahl {
            name: FIGUREN.into(),
            gesamt: zaehlung::figuren(figurentext),
            umgewandelt: herkunft(FIGUREN),
            nicht: 0,
            textbloecke: figurendatei.textbloecke.len(),
            offene_zeilen: figurendatei.offen.clone(),
        },
        Quellenzahl {
            name: CSV.into(),
            gesamt: zaehlung::csv(csvtext),
            umgewandelt: herkunft(CSV),
            nicht: csv.ohne_namen.len(),
            textbloecke: 0,
            offene_zeilen: Vec::new(),
        },
        Quellenzahl {
            name: LEXIKON.into(),
            gesamt: zaehlung::lexikon(lexikontext),
            umgewandelt: lexikon.len(),
            nicht: nicht_lex,
            textbloecke: lex.textbloecke.len(),
            offene_zeilen: lex.offen.clone(),
        },
    ]
}

/// Liest alle Dateien und wertet sie aus, ohne etwas zu schreiben.
fn werte_aus(aufruf: &Aufruf) -> Result<Lauf, String> {
    let figurentext = lies(&aufruf.quelle.join(FIGUREN))?;
    let csvtext = lies(&aufruf.quelle.join(CSV))?;
    let lexikontext = lies(&aufruf.quelle.join(LEXIKON))?;
    let mut vergleiche = Vec::new();
    for pfad in &aufruf.vergleich {
        let name = pfad
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        vergleiche.push((name, lies(pfad)?));
    }

    let mut prot = Protokoll::default();
    let figurendatei = quellen::lies_figuren(&figurentext);
    let csv = quellen::lies_csv(&csvtext)?;
    let lex = quellen::lies_lexikon(&lexikontext);

    let mut figuren: Vec<eintrag::Figur> = figurendatei
        .figuren
        .iter()
        .map(|r| eintrag::figur_aus(r, FIGUREN))
        .collect();
    abgleich::csv_einarbeiten(&mut figuren, &csv, CSV, FIGUREN, &mut prot);
    abgleich::figuren_pruefen(&figuren, FIGUREN, &mut prot);
    let lexikon = abgleich::lexikon_eintraege(&lex, LEXIKON, &mut prot);
    abgleich::referenzen_pruefen(&figuren, &lex.referenzen, LEXIKON, FIGUREN, &mut prot);
    for (name, text) in &vergleiche {
        abgleich::vergleich_pruefen(&figuren, name, text, FIGUREN, &mut prot);
    }
    abgleich::doppelte_namen(&figuren, &lexikon, &mut prot);
    let ueberschriften: Vec<&str> = figurendatei
        .figuren
        .iter()
        .map(|f| f.titel.as_str())
        .chain(lex.eintraege.iter().map(|e| e.titel.as_str()))
        .collect();
    abgleich::wikilinks(
        &[
            (FIGUREN, &figurentext),
            (CSV, &csvtext),
            (LEXIKON, &lexikontext),
        ],
        &["Figuren", "HFR-Figuren", "Lexikon"],
        &figuren,
        &lexikon,
        &ueberschriften,
        &seitennamen(&aufruf.quelle)?,
        &mut prot,
    );
    for z in &figurendatei.textbloecke {
        prot.merke("Textblock ohne Eintrag", format!("{FIGUREN}#L{}", z.nr));
    }
    for z in &lex.textbloecke {
        prot.merke("Textblock ohne Eintrag", format!("{LEXIKON}#L{}", z.nr));
    }
    for (zeile, titel) in &figurendatei.sammelabschnitte {
        prot.merke("Sammelabschnitt", format!("{FIGUREN}#L{zeile}: {titel}"));
    }

    let quellen = quellenzahlen(
        [&figurentext, &csvtext, &lexikontext],
        &figurendatei,
        &csv,
        &lex,
        &figuren,
        &lexikon,
    );
    Ok(Lauf {
        quellen,
        figuren,
        lexikon,
        protokoll: prot,
    })
}

fn zusammenfassung(lauf: &Lauf, eintraege: &[&Eintrag], geschrieben: usize) -> String {
    let mut z = String::new();
    for q in &lauf.quellen {
        z.push_str(&format!(
            "{}: {} Eintr\u{e4}ge, {} umgewandelt, {} nicht \u{fc}bernommen, Pr\u{fc}fsumme {}\n",
            q.name,
            q.gesamt,
            q.umgewandelt,
            q.nicht,
            if q.ok() { "ok" } else { "FEHLER" }
        ));
    }
    let grade = abgleich::fuellgrad(eintraege);
    let typen: Vec<String> = Typ::ALLE
        .iter()
        .map(|t| format!("{} {}", t.name(), grade.get(t).map_or(0, |g| g.0)))
        .collect();
    z.push_str(&format!("Dateien: {geschrieben} ({})\n", typen.join(", ")));
    z.push_str(&format!(
        "Widerspr\u{fc}che: {}, Abweichungen mit offenem Zeitpunkt: {}\n",
        lauf.protokoll.widersprueche.len(),
        lauf.protokoll.pruefen.len()
    ));
    z
}

fn laufe(aufruf: &Aufruf) -> Result<bool, String> {
    let mut lauf = werte_aus(aufruf)?;
    let aus = bereite_ziel(aufruf)?;
    let mut protokoll = std::mem::take(&mut lauf.protokoll);
    let eintraege: Vec<&Eintrag> = lauf
        .figuren
        .iter()
        .map(|f| &f.eintrag)
        .chain(&lauf.lexikon)
        .collect();
    let geschrieben = abgleich::schreibe(&aus, eintraege.iter().copied(), &mut protokoll)?;
    let bericht = aus.join("auswertung.md");
    fs::write(
        &bericht,
        abgleich::auswertung(&lauf.quellen, &eintraege, &protokoll),
    )
    .map_err(|e| format!("{}: {e}", bericht.display()))?;
    lauf.protokoll = protokoll;
    print!("{}", zusammenfassung(&lauf, &eintraege, geschrieben));
    println!("Auswertung: {}", bericht.display());
    Ok(lauf.quellen.iter().all(Quellenzahl::ok))
}

fn main() -> ExitCode {
    match lies_aufruf(std::env::args_os().skip(1)).and_then(|a| laufe(&a)) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => {
            eprintln!("Pr\u{fc}fsumme stimmt nicht, siehe Auswertung");
            ExitCode::FAILURE
        }
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Frischer Ordner mit erfundenen Quellen.
    fn probe(name: &str) -> (PathBuf, Aufruf) {
        let wurzel =
            std::env::temp_dir().join(format!("import-reich-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&wurzel);
        let quelle = wurzel.join("quelle");
        fs::create_dir_all(&quelle).expect("Ordner");
        for (datei, text) in [
            (
                FIGUREN,
                "## A\n\n### Mia Probe\n\nProsa.\n\n### mia probe\n",
            ),
            (CSV, "Namen,Typ\nMia Probe,Mensch\n"),
            (LEXIKON, "## 4. Orte und Geografie\n\n### Au\n\nNass.\n"),
        ] {
            fs::write(quelle.join(datei), text).expect("Quelle");
        }
        let aufruf = Aufruf {
            quelle,
            vergleich: Vec::new(),
            aus: wurzel.join("aus"),
            ersetzen: false,
        };
        (wurzel, aufruf)
    }

    #[test]
    fn lauf_schreibt_eintraege_und_ersetzt_nur_auf_wunsch() {
        let (wurzel, mut aufruf) = probe("lauf");
        assert_eq!(laufe(&aufruf), Ok(true));
        let almanach = aufruf.aus.join("almanach");
        assert!(almanach.join("figuren/mia-probe.md").is_file());
        assert!(almanach.join("figuren/mia-probe-2.md").is_file());
        assert!(almanach.join("orte/au.md").is_file());
        assert!(aufruf.aus.join("auswertung.md").is_file());
        assert_eq!(
            fs::read_to_string(aufruf.aus.join(".gitignore")).expect("Datei"),
            "*\n"
        );
        assert!(laufe(&aufruf).is_err());
        aufruf.ersetzen = true;
        assert_eq!(laufe(&aufruf), Ok(true));
        let _ = fs::remove_dir_all(wurzel);
    }

    #[test]
    fn fremde_und_ueberschneidende_ordner_bleiben_unberuehrt() {
        let (wurzel, mut aufruf) = probe("schutz");
        aufruf.ersetzen = true;
        let fremd = wurzel.join("fremd");
        fs::create_dir_all(&fremd).expect("Ordner");
        fs::write(fremd.join("wichtig.md"), "bleibt").expect("Datei");
        aufruf.aus = fremd.clone();
        assert!(laufe(&aufruf).is_err());
        assert!(fremd.join("wichtig.md").is_file());
        for aus in [
            aufruf.quelle.clone(),
            aufruf.quelle.join("neu"),
            wurzel.clone(),
            wurzel.join("x/../quelle"),
        ] {
            aufruf.aus = aus.clone();
            assert!(laufe(&aufruf).is_err(), "{}", aus.display());
        }
        assert!(!aufruf.quelle.join("neu").exists());
        assert!(aufruf.quelle.join(FIGUREN).is_file());
        let _ = fs::remove_dir_all(wurzel);
    }

    #[test]
    fn vorhandener_leerer_ordner_wird_nie_geleert() {
        let (wurzel, mut aufruf) = probe("leer");
        fs::create_dir_all(&aufruf.aus).expect("Ordner");
        assert_eq!(laufe(&aufruf), Ok(true));
        assert!(!aufruf.aus.join(MARKE).exists());
        assert!(aufruf.aus.join(".gitignore").is_file());
        let eigene = aufruf.aus.join("notiz.md");
        fs::write(&eigene, "bleibt").expect("Datei");
        aufruf.ersetzen = true;
        assert!(laufe(&aufruf).is_err());
        assert!(eigene.is_file());
        let _ = fs::remove_dir_all(wurzel);
    }

    #[test]
    fn ziel_ausserhalb_der_erlaubten_ordner_wird_abgelehnt() {
        let (wurzel, mut aufruf) = probe("ort");
        let spikes = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .expect("Elternordner");
        let verboten = spikes.join(format!("import-reich-verboten-{}", std::process::id()));
        aufruf.aus = verboten.clone();
        assert!(laufe(&aufruf).is_err());
        assert!(!verboten.exists());
        let _ = fs::remove_dir_all(wurzel);
    }

    #[test]
    fn verknuepfung_in_die_quelle_wird_erkannt() {
        let (wurzel, mut aufruf) = probe("link");
        let link = wurzel.join("link");
        std::os::unix::fs::symlink(&aufruf.quelle, &link).expect("Verkn\u{fc}pfung");
        aufruf.aus = link.join("neu");
        assert!(laufe(&aufruf).is_err());
        assert!(!aufruf.quelle.join("neu").exists());
        let _ = fs::remove_dir_all(wurzel);
    }

    #[test]
    fn quellpfade_duerfen_zwei_punkte_enthalten() {
        let (wurzel, mut aufruf) = probe("punkte");
        fs::write(wurzel.join("plan.md"), "Mia Probe (3)\n").expect("Datei");
        aufruf.quelle = wurzel.join("quelle/../quelle");
        aufruf.vergleich = vec![wurzel.join("quelle/../plan.md")];
        assert_eq!(laufe(&aufruf), Ok(true));
        let _ = fs::remove_dir_all(wurzel);
    }

    #[test]
    fn pruefsumme_meldet_jeden_verlust_des_zerlegers() {
        let figurentext = "## A\n\n### Mia Probe\n\nProsa.\n\n## B\n\n**Ada** \u{b7} **Bo**\n";
        let csvtext = "Namen,Typ\nMia Probe,\"a\nb\"\nAda,x\n,ohne\n";
        let lexikontext = "## 4. Orte und Geografie\n\n### Au\n\nNass.\n\n\
                           ## 9. Figuren - Kurz\n- Mia\n\n## 12. Offene Punkte\n- offen\n";
        // `verliere` greift in das Ergebnis des Zerlegers ein, bevor
        // umgewandelt wird.
        type Verlust =
            fn(&mut quellen::Figurendatei, &mut quellen::Csvdatei, &mut quellen::Lexikon);
        let pruefe = |verliere: Verlust| {
            let mut figurendatei = quellen::lies_figuren(figurentext);
            let mut csv = quellen::lies_csv(csvtext).expect("CSV");
            let mut lex = quellen::lies_lexikon(lexikontext);
            verliere(&mut figurendatei, &mut csv, &mut lex);
            let mut prot = Protokoll::default();
            let mut figuren: Vec<eintrag::Figur> = figurendatei
                .figuren
                .iter()
                .map(|r| eintrag::figur_aus(r, FIGUREN))
                .collect();
            abgleich::csv_einarbeiten(&mut figuren, &csv, CSV, FIGUREN, &mut prot);
            let lexikon = abgleich::lexikon_eintraege(&lex, LEXIKON, &mut prot);
            quellenzahlen(
                [figurentext, csvtext, lexikontext],
                &figurendatei,
                &csv,
                &lex,
                &figuren,
                &lexikon,
            )
            .iter()
            .map(Quellenzahl::ok)
            .collect::<Vec<_>>()
        };
        assert_eq!(pruefe(|_, _, _| {}), [true, true, true]);
        // Ein verlorener Sammelname.
        let sammelname: Verlust = |f, _, _| f.figuren.retain(|r| r.titel != "Bo");
        assert_eq!(pruefe(sammelname), [false, true, true]);
        // Eine verlorene CSV-Zeile, mit und ohne Namen.
        let zeile: Verlust = |_, c, _| {
            c.zeilen.pop();
        };
        assert_eq!(pruefe(zeile), [true, false, true]);
        let namenlos: Verlust = |_, c, _| c.ohne_namen.clear();
        assert_eq!(pruefe(namenlos), [true, false, true]);
        // Verlorene Lexikoneinheiten jeder Art.
        for verlust in [
            (|_, _, l| l.eintraege.clear()) as Verlust,
            |_, _, l| l.referenzen.clear(),
            |_, _, l| l.nicht_uebernommen.clear(),
        ] {
            assert_eq!(pruefe(verlust), [true, true, false]);
        }
    }

    #[test]
    fn fehlende_quelle_schreibt_nichts() {
        let (wurzel, aufruf) = probe("fehlt");
        fs::remove_file(aufruf.quelle.join(CSV)).expect("Datei");
        assert!(laufe(&aufruf).is_err());
        assert!(!aufruf.aus.exists());
        let _ = fs::remove_dir_all(wurzel);
    }

    #[test]
    fn argumente() {
        let lies = |a: &[&str]| lies_aufruf(a.iter().map(OsString::from));
        let a = lies(&["--quelle", "q", "--vergleich", "a", "--vergleich", "b"]).expect("Aufruf");
        assert_eq!(a.vergleich.len(), 2);
        assert!(a.aus.ends_with("ausgabe") && !a.ersetzen);
        assert!(lies(&[]).is_err());
        assert!(lies(&["--quelle"]).is_err());
        assert!(lies(&["--quelle", "q", "--x"]).is_err());
    }
}
