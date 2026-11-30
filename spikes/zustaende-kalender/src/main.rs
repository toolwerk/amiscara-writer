//! Kommandozeile des Spikes. Textausgabe, Exit 1 bei Fehlern.

use std::path::PathBuf;
use std::process::ExitCode;
use zustaende_kalender::kalender::{Fehler, Kalender};
use zustaende_kalender::verlauf::{self, Aufloeser, Figur, GeburtQuelle, Reihe, figuren_lesen};
use zustaende_kalender::wochentage;

const HILFE: &str = "\
Aufruf:
  zustaende-kalender stand <figur> <datum|Band n> [Optionen]
  zustaende-kalender alter <figur> <datum|Band n> [Optionen]
  zustaende-kalender abstand <datum|Band n> <datum|Band n> [Optionen]
  zustaende-kalender wochentage <ordner>... [--kalender <datei>]
  zustaende-kalender pruefen [Optionen]

Datum: JJJJ, JJJJ-MM, JJJJ-MM-TT, \"7. Mai 1991\", \"Mai 1991\", Vorsatz \"um\",
       \"Band <n>\" (Beginn laut Reihe), \"Ende Band <n>\". Mit Leerzeichen in Anführungszeichen.

Optionen:
  --kalender <datei>  Kalenderdefinition (Standard daten/kalender-gregorianisch.md)
  --figuren <ordner>  Verlaufsdateien (Standard daten/figuren/a)
  --reihe <datei>     Erzählzeiträume der Bände (Standard daten/reihe.md)
";

struct Optionen {
    positionen: Vec<String>,
    kalender: PathBuf,
    figuren: PathBuf,
    reihe: PathBuf,
}

fn optionen(args: &[String]) -> Result<Optionen, Fehler> {
    let mut o = Optionen {
        positionen: Vec::new(),
        kalender: PathBuf::from("daten/kalender-gregorianisch.md"),
        figuren: PathBuf::from("daten/figuren/a"),
        reihe: PathBuf::from("daten/reihe.md"),
    };
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        let ziel = match a.as_str() {
            "--kalender" => Some(&mut o.kalender),
            "--figuren" => Some(&mut o.figuren),
            "--reihe" => Some(&mut o.reihe),
            _ => None,
        };
        match ziel {
            Some(z) => {
                let Some(wert) = args.get(i + 1) else {
                    return Err(Fehler(format!("{a} braucht einen Wert")));
                };
                *z = PathBuf::from(wert);
                i += 2;
            }
            None if a.starts_with("--") => return Err(Fehler(format!("unbekannte Option {a}"))),
            None => {
                o.positionen.push(a.clone());
                i += 1;
            }
        }
    }
    Ok(o)
}

/// Lädt Kalender und Reihe; Meldungen der Reihe gehen nach stderr.
fn laden(o: &Optionen) -> Result<(Kalender, Reihe, bool), Fehler> {
    let kalender = Kalender::aus_datei(&o.kalender)?;
    let (reihe, meldungen) = Reihe::aus_datei(&o.reihe, &kalender)?;
    for m in &meldungen {
        eprintln!("{m}");
    }
    Ok((kalender, reihe, !meldungen.is_empty()))
}

fn figur_laden(o: &Optionen, id: &str, aufl: &Aufloeser) -> Result<(Figur, bool), Fehler> {
    let pfad = o.figuren.join(format!("{id}.md"));
    if !pfad.exists() {
        return Err(Fehler(format!(
            "Figur {id} nicht gefunden ({})",
            pfad.display()
        )));
    }
    let figur = Figur::aus_datei(&pfad, aufl)?;
    for m in figur.meldungen.iter().chain(&figur.widersprueche) {
        eprintln!("{m}");
    }
    let fehlerhaft = !figur.meldungen.is_empty();
    Ok((figur, fehlerhaft))
}

fn spanne(s: (i64, i64)) -> String {
    if s.0 == s.1 {
        s.0.to_string()
    } else {
        format!("{} bis {}", s.0, s.1)
    }
}

fn ausfuehren(args: &[String]) -> Result<bool, Fehler> {
    let Some(befehl) = args.first() else {
        print!("{HILFE}");
        return Ok(false);
    };
    let o = optionen(&args[1..])?;
    match befehl.as_str() {
        "stand" | "alter" => {
            if o.positionen.len() < 2 {
                return Err(Fehler(format!("{befehl} braucht <figur> und <datum>")));
            }
            let (kalender, reihe, mut fehlerhaft) = laden(&o)?;
            let aufl = Aufloeser {
                kalender: &kalender,
                reihe: Some(&reihe),
            };
            let (figur, f) = figur_laden(&o, &o.positionen[0], &aufl)?;
            fehlerhaft |= f;
            let datum_text = o.positionen[1..].join(" ");
            let d = aufl.datum(&datum_text)?;
            println!(
                "{} zu {} ({}), Kalender {}",
                figur.name,
                datum_text,
                kalender.beschreibe(&d),
                kalender.name
            );
            if befehl == "stand" {
                let zeilen = verlauf::stand(&figur, &d);
                if zeilen.is_empty() {
                    println!("  keine gültigen Aussagen");
                }
                for z in zeilen {
                    println!(
                        "  {}: {} (ab {}){}",
                        z.aussage,
                        z.wert,
                        z.ab_text,
                        if z.sicher { "" } else { " [unsicher]" }
                    );
                }
            } else {
                let e = verlauf::alter(&figur, &d, &kalender)?;
                match e.alter {
                    Some(a) => println!("  Alter: {}", spanne(a)),
                    None => println!("  Alter: nicht bestimmbar, Altersangaben widersprechen sich"),
                }
                if let Some(g) = &e.geburt {
                    let herkunft = match e.geburt_quelle {
                        GeburtQuelle::Angegeben => "angegeben",
                        GeburtQuelle::AusAltersangaben => "aus Altersangaben",
                    };
                    println!("  Geburt ({herkunft}): {}", kalender.beschreibe(g));
                }
                for a in &e.angaben {
                    let berechnet = a
                        .berechnet
                        .map(|b| format!(", berechnet {}", spanne(b)))
                        .unwrap_or_default();
                    println!(
                        "  Angabe Zeile {}: {} zu {}{} -> {} (Geburt daraus {})",
                        a.zeile,
                        a.wert,
                        a.bezug_text,
                        berechnet,
                        if a.passt { "passt" } else { "Widerspruch" },
                        kalender.beschreibe(&a.geburt_daraus)
                    );
                }
            }
            Ok(fehlerhaft)
        }
        "abstand" => {
            if o.positionen.len() != 2 {
                return Err(Fehler("abstand braucht zwei Daten".into()));
            }
            let (kalender, reihe, fehlerhaft) = laden(&o)?;
            let aufl = Aufloeser {
                kalender: &kalender,
                reihe: Some(&reihe),
            };
            let a = aufl.datum(&o.positionen[0])?;
            let b = aufl.datum(&o.positionen[1])?;
            let s = kalender.abstand(&a, &b);
            println!(
                "Abstand {} -> {}, Kalender {}: {} Tage",
                o.positionen[0],
                o.positionen[1],
                kalender.name,
                spanne(s)
            );
            Ok(fehlerhaft)
        }
        "wochentage" => {
            if o.positionen.is_empty() {
                return Err(Fehler("wochentage braucht mindestens einen Ordner".into()));
            }
            let kalender = Kalender::aus_datei(&o.kalender)?;
            let ordner: Vec<PathBuf> = o.positionen.iter().map(PathBuf::from).collect();
            let b = wochentage::pruefen(&ordner, &kalender)?;
            println!("Kalender {}, {} Dateien", kalender.name, b.dateien);
            println!(
                "  mit Jahr: {} (passend {}, abweichend {}, ungültig {})",
                b.mit_jahr,
                b.passend,
                b.abweichungen.len(),
                b.ungueltig.len()
            );
            println!("  ohne Jahr (nur gezählt): {}", b.ohne_jahr);
            println!(
                "  in Werkstatt-Abschnitten (nur gezählt): {}",
                b.in_werkstatt
            );
            for a in &b.abweichungen {
                println!(
                    "  abweichend {}:{}: angegeben {}, berechnet {}",
                    a.datei, a.zeile, a.angegeben, a.berechnet
                );
            }
            for u in &b.ungueltig {
                println!("  ungültig {}:{}: {}", u.datei, u.zeile, u.grund);
            }
            Ok(false)
        }
        "pruefen" => {
            let (kalender, reihe, mut fehlerhaft) = laden(&o)?;
            let aufl = Aufloeser {
                kalender: &kalender,
                reihe: Some(&reihe),
            };
            let figuren = figuren_lesen(&o.figuren, &aufl)?;
            for f in &figuren {
                println!(
                    "{}: {} Einträge, {} Meldungen, {} Widersprüche",
                    f.id,
                    f.eintraege.len(),
                    f.meldungen.len(),
                    f.widersprueche.len()
                );
                for m in f.meldungen.iter().chain(&f.widersprueche) {
                    println!("  {m}");
                }
                fehlerhaft |= !f.meldungen.is_empty();
            }
            Ok(fehlerhaft)
        }
        "hilfe" | "--help" | "-h" => {
            print!("{HILFE}");
            Ok(false)
        }
        _ => Err(Fehler(format!("unbekannter Befehl {befehl}"))),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match ausfuehren(&args) {
        Ok(false) => ExitCode::SUCCESS,
        Ok(true) => ExitCode::FAILURE,
        Err(e) => {
            eprintln!("Fehler: {e}");
            ExitCode::FAILURE
        }
    }
}
