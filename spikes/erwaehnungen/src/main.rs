//! Spike #2: how well do names and aliases find mentions in a volume?
//!
//! Commands: `kandidaten`, `stichprobe`, `messen`, `pruefe-text`. See `README.md`.

mod erkennung;
mod text;
mod vergleich;

use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::ExitCode;

use writer_model::{EntryKind, read_entry};

use crate::erkennung::{Eintrag, Erkennung};
use crate::text::read_band;
use crate::vergleich as v;

/// File the tool puts into every output folder it creates.
const MARKE: &str = ".erwaehnungen";
const STANDARD: &str = "Library/Application Support/net.staude.amiscara.writer/spikes/erwaehnungen";

const HILFE: &str = "Aufruf:
  erwaehnungen kandidaten --almanach <ordner> --band <ordner> [--aus <ordner>] [--ersetzen]
  erwaehnungen stichprobe --almanach <ordner> --band <ordner> --seed <zahl> [--n 100] [--aus <ordner>] [--ersetzen]
  erwaehnungen messen --almanach <ordner> --band <ordner> [--vorlaeufig] [--aus <ordner>] [--ersetzen]
  erwaehnungen pruefe-text --band <ordner> [--band <ordner>]... <datei>...";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("Fehler: {e}");
            ExitCode::from(1)
        }
    }
}

#[derive(Debug, Default)]
struct Args {
    befehl: String,
    almanach: Option<PathBuf>,
    baende: Vec<PathBuf>,
    aus: Option<PathBuf>,
    ersetzen: bool,
    vorlaeufig: bool,
    n: usize,
    seed: Option<u64>,
    dateien: Vec<PathBuf>,
}

fn parse(args: &[String]) -> Result<Args, String> {
    let mut it = args.iter();
    let befehl = it.next().ok_or(HILFE)?.clone();
    let mut a = Args {
        befehl,
        n: 100,
        ..Args::default()
    };
    while let Some(arg) = it.next() {
        let mut value = |name: &str| {
            it.next()
                .cloned()
                .ok_or_else(|| format!("{name} braucht einen Wert"))
        };
        match arg.as_str() {
            "--almanach" => a.almanach = Some(value(arg)?.into()),
            "--band" => a.baende.push(value(arg)?.into()),
            "--aus" => a.aus = Some(value(arg)?.into()),
            "--ersetzen" => a.ersetzen = true,
            "--vorlaeufig" => a.vorlaeufig = true,
            "--n" => {
                a.n = value(arg)?
                    .parse()
                    .map_err(|_| "--n braucht eine Zahl".to_string())?;
            }
            "--seed" => {
                a.seed = Some(
                    value(arg)?
                        .parse()
                        .map_err(|_| "--seed braucht eine Zahl".to_string())?,
                );
            }
            s if s.starts_with("--") => return Err(format!("unbekannte Option {s}\n{HILFE}")),
            s => a.dateien.push(s.into()),
        }
    }
    Ok(a)
}

fn run(args: &[String]) -> Result<(), String> {
    let a = parse(args)?;
    match a.befehl.as_str() {
        "kandidaten" => kandidaten(&a),
        "stichprobe" => stichprobe(&a),
        "messen" => messen(&a),
        "pruefe-text" => pruefe_text(&a),
        _ => Err(HILFE.to_string()),
    }
}

/// Reads `<almanach>/<ordner>/*.md`; `begriffe` counts as the folder of terms.
fn lade_almanach(dir: &Path) -> Result<Vec<Eintrag>, String> {
    let mut folders: Vec<PathBuf> = fs::read_dir(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    folders.sort();
    let mut out = Vec::new();
    for folder in folders {
        let name = folder
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let kind = if name == "begriffe" {
            Some(EntryKind::Term)
        } else {
            EntryKind::from_folder(&name)
        };
        let Some(kind) = kind else {
            eprintln!("Ordner `{name}` ist kein Eintragstyp, übersprungen");
            continue;
        };
        let mut files: Vec<PathBuf> = fs::read_dir(&folder)
            .map_err(|e| format!("{}: {e}", folder.display()))?
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "md"))
            .collect();
        files.sort();
        for file in files {
            let id = file
                .file_stem()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let content =
                fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
            match read_entry(kind, &id, &content).value {
                Some(entry) => out.push(Eintrag::new(kind, &id, &entry.name, &entry.aliases)),
                None => eprintln!("{}: nicht lesbar, übersprungen", file.display()),
            }
        }
    }
    if out.is_empty() {
        return Err(format!("{}: keine Einträge", dir.display()));
    }
    Ok(out)
}

/// `path` absolute and with symbolic links resolved as far as it exists.
fn aufgeloest(path: &Path) -> Result<PathBuf, String> {
    if path.components().any(|c| c == Component::ParentDir) {
        return Err(format!("{}: `..` ist nicht erlaubt", path.display()));
    }
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map_err(|e| e.to_string())?
            .join(path)
    };
    let mut existing = abs.as_path();
    let mut rest = Vec::new();
    while !existing.exists() {
        let Some(parent) = existing.parent() else {
            break;
        };
        if let Some(name) = existing.file_name() {
            rest.push(name.to_os_string());
        }
        existing = parent;
    }
    let mut out = existing
        .canonicalize()
        .map_err(|e| format!("{}: {e}", existing.display()))?;
    for name in rest.iter().rev() {
        out.push(name);
    }
    Ok(out)
}

/// An allowed place for output; `selbst`: the folder itself may be the target.
struct Wurzel {
    pfad: PathBuf,
    selbst: bool,
}

fn wurzeln() -> Vec<Wurzel> {
    let mut out = Vec::new();
    if let Some(home) = std::env::var_os("HOME") {
        out.push(Wurzel {
            pfad: PathBuf::from(home).join(STANDARD),
            selbst: true,
        });
    }
    out.push(Wurzel {
        pfad: Path::new(env!("CARGO_MANIFEST_DIR")).join("ausgabe"),
        selbst: true,
    });
    out.push(Wurzel {
        pfad: std::env::temp_dir(),
        selbst: false,
    });
    out
}

fn standard_ausgabe() -> Result<PathBuf, String> {
    std::env::var_os("HOME")
        .map(|h| PathBuf::from(h).join(STANDARD))
        .ok_or_else(|| "HOME ist nicht gesetzt, --aus angeben".to_string())
}

/// Checks the place of the output folder and that it does not overlap the sources.
fn pruefe_ziel(ziel: &Path, wurzeln: &[Wurzel], quellen: &[PathBuf]) -> Result<PathBuf, String> {
    let z = aufgeloest(ziel)?;
    let mut erlaubt = false;
    for w in wurzeln {
        let r = aufgeloest(&w.pfad)?;
        if (z == r && w.selbst) || (z.starts_with(&r) && z != r) {
            erlaubt = true;
        }
    }
    if !erlaubt {
        let orte: Vec<String> = wurzeln
            .iter()
            .map(|w| w.pfad.display().to_string())
            .collect();
        return Err(format!(
            "{}: Zielordner nur in {} erlaubt",
            z.display(),
            orte.join(", ")
        ));
    }
    for q in quellen {
        let q = aufgeloest(q)?;
        if z.starts_with(&q) || q.starts_with(&z) {
            return Err(format!(
                "Zielordner {} überschneidet sich mit der Quelle {}",
                z.display(),
                q.display()
            ));
        }
    }
    Ok(z)
}

/// Creates the output folder or accepts one the tool created before.
fn bereite_vor(z: &Path) -> Result<(), String> {
    let err = |e: std::io::Error| format!("{}: {e}", z.display());
    if !z.exists() {
        fs::create_dir_all(z).map_err(err)?;
    } else if !z.join(MARKE).exists() {
        let empty = fs::read_dir(z).map_err(err)?.next().is_none();
        if !empty {
            return Err(format!(
                "{}: Ordner ist nicht leer und stammt nicht von diesem Werkzeug",
                z.display()
            ));
        }
    }
    keine_verknuepfung(z, &[MARKE, ".gitignore"])?;
    fs::write(z.join(MARKE), "").map_err(err)?;
    fs::write(z.join(".gitignore"), "*\n").map_err(err)?;
    Ok(())
}

/// Refuses to write through a link, which could lead to a chapter.
fn keine_verknuepfung(z: &Path, names: &[&str]) -> Result<(), String> {
    for name in names {
        let path = z.join(name);
        if fs::symlink_metadata(&path).is_ok_and(|m| m.is_symlink()) {
            return Err(format!(
                "{}: Verknüpfung, das Werkzeug schreibt nicht hindurch",
                path.display()
            ));
        }
    }
    Ok(())
}

/// Writes `files` into `z`; an existing file only with `ersetzen`.
fn schreibe(z: &Path, files: &[(&str, String)], ersetzen: bool) -> Result<(), String> {
    let names: Vec<&str> = files.iter().map(|(name, _)| *name).collect();
    keine_verknuepfung(z, &names)?;
    for (name, _) in files {
        if z.join(name).exists() && !ersetzen {
            return Err(format!(
                "{} gibt es schon; mit --ersetzen überschreiben",
                z.join(name).display()
            ));
        }
    }
    for (name, content) in files {
        fs::write(z.join(name), content).map_err(|e| format!("{}: {e}", z.join(name).display()))?;
    }
    Ok(())
}

fn lies(z: &Path, name: &str) -> Result<String, String> {
    let path = z.join(name);
    fs::read_to_string(&path)
        .map_err(|e| format!("{} fehlt oder ist nicht lesbar: {e}", path.display()))
}

/// Sources, output folder and the loaded data of a run.
struct Lauf {
    ziel: PathBuf,
    band: text::Band,
    entries: Vec<Eintrag>,
}

fn lauf(a: &Args) -> Result<Lauf, String> {
    let almanach = a.almanach.clone().ok_or("--almanach fehlt")?;
    let [band_dir] = a.baende.as_slice() else {
        return Err("genau ein --band angeben".to_string());
    };
    let ziel = match &a.aus {
        Some(p) => p.clone(),
        None => standard_ausgabe()?,
    };
    let ziel = pruefe_ziel(&ziel, &wurzeln(), &[almanach.clone(), band_dir.clone()])?;
    let entries = lade_almanach(&almanach)?;
    let band = read_band(band_dir)?;
    bereite_vor(&ziel)?;
    Ok(Lauf {
        ziel,
        band,
        entries,
    })
}

fn kandidaten(a: &Args) -> Result<(), String> {
    let l = lauf(a)?;
    let erkennung = Erkennung::new(&l.entries);
    let list = v::kandidaten(&l.band, &erkennung);
    let gross = v::grossschreibung(&l.band, &list);
    schreibe(
        &l.ziel,
        &[
            (v::KANDIDATEN, v::kandidaten_tsv(&l.band, &l.entries, &list)),
            (v::GROSS, v::grossschreibung_tsv(&gross)),
        ],
        a.ersetzen,
    )?;
    // The judges fill this file; it is created once and never replaced.
    if !l.ziel.join(v::ZUSATZ).exists() {
        schreibe(
            &l.ziel,
            &[(v::ZUSATZ, format!("{}\n", v::KOPF_ZUSATZ))],
            false,
        )?;
    }
    println!(
        "Einträge: {}, Dateien: {}, Wörter: {}, Kandidaten: {}\nAusgabe: {}",
        l.entries.len(),
        l.band.files.len(),
        l.band.tokens.len(),
        list.len(),
        l.ziel.display()
    );
    Ok(())
}

fn stichprobe(a: &Args) -> Result<(), String> {
    let seed = a.seed.ok_or("--seed fehlt")?;
    let l = lauf(a)?;
    let erkennung = Erkennung::new(&l.entries);
    let list = v::kandidaten(&l.band, &erkennung);
    v::pruefe_kandidaten(&lies(&l.ziel, v::KANDIDATEN)?, &l.band, &l.entries, &list)?;
    let urteile = v::lies_vergleich(&lies(&l.ziel, v::VERGLEICH)?, &l.entries, list.len())?;
    let s = v::stichprobe(&l.band, &l.entries, &list, &urteile, a.n, seed);
    schreibe(
        &l.ziel,
        &[(v::STICHPROBE, s.markdown), (v::UEBERSEHEN, s.uebersehen)],
        a.ersetzen,
    )?;
    println!(
        "Stichprobe: {}\nKapitel zum Lesen: {}\nÜbersehene eintragen in: {}",
        l.ziel.join(v::STICHPROBE).display(),
        s.kapitel,
        l.ziel.join(v::UEBERSEHEN).display()
    );
    Ok(())
}

fn messen(a: &Args) -> Result<(), String> {
    let l = lauf(a)?;
    let erkennung = Erkennung::new(&l.entries);
    let list = v::kandidaten(&l.band, &erkennung);
    v::pruefe_kandidaten(&lies(&l.ziel, v::KANDIDATEN)?, &l.band, &l.entries, &list)?;
    let urteile = v::lies_vergleich(&lies(&l.ziel, v::VERGLEICH)?, &l.entries, list.len())?;
    let zusatz = v::lies_zusatz(&lies(&l.ziel, v::ZUSATZ)?, &l.entries)?;
    let probe = v::lies_stichprobe(&lies(&l.ziel, v::STICHPROBE)?, a.vorlaeufig)?;
    let uebersehen = v::lies_uebersehen(&lies(&l.ziel, v::UEBERSEHEN)?, &probe.kapitel)?;
    let gross = v::grossschreibung(&l.band, &list);
    let md = v::auswertung(&v::Eingaben {
        band: &l.band,
        entries: &l.entries,
        list: &list,
        urteile: &urteile,
        zusatz: &zusatz,
        stichprobe: &probe,
        uebersehen: &uebersehen,
        gross: &gross,
    })?;
    schreibe(&l.ziel, &[(v::AUSWERTUNG, md)], a.ersetzen)?;
    println!("Auswertung: {}", l.ziel.join(v::AUSWERTUNG).display());
    Ok(())
}

/// Exit 1 with file and line when a sequence of six words of a volume appears in a file.
fn pruefe_text(a: &Args) -> Result<(), String> {
    if a.baende.is_empty() || a.dateien.is_empty() {
        return Err(HILFE.to_string());
    }
    let mut bekannt = std::collections::HashSet::new();
    for dir in &a.baende {
        for file in text::chapter_files(dir)? {
            let content =
                fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
            bekannt.extend(text::folgen(&content));
        }
    }
    let mut funde = Vec::new();
    for file in &a.dateien {
        let content = fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?;
        for line in text::funde(&content, &bekannt) {
            funde.push(format!("{}:{line}", file.display()));
        }
    }
    if funde.is_empty() {
        println!(
            "Keine Folge von {} Wörtern aus dem Band gefunden.",
            text::FOLGE
        );
        Ok(())
    } else {
        Err(format!(
            "Folgen von {} Wörtern aus dem Band in:\n{}",
            text::FOLGE,
            funde.join("\n")
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root(dir: &Path) -> Vec<Wurzel> {
        vec![Wurzel {
            pfad: dir.to_path_buf(),
            selbst: false,
        }]
    }

    #[test]
    fn target_must_lie_below_an_allowed_place() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let allowed = tmp.path().join("erlaubt");
        fs::create_dir(&allowed).expect("mkdir");
        let w = root(&allowed);
        assert!(pruefe_ziel(&allowed.join("a"), &w, &[]).is_ok());
        assert!(pruefe_ziel(&allowed, &w, &[]).is_err());
        assert!(pruefe_ziel(&tmp.path().join("anders"), &w, &[]).is_err());
        assert!(pruefe_ziel(&allowed.join("a/../b"), &w, &[]).is_err());
    }

    #[test]
    fn target_must_not_overlap_a_source() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let w = root(tmp.path());
        let source = tmp.path().join("quelle");
        fs::create_dir(&source).expect("mkdir");
        assert!(pruefe_ziel(&source.join("aus"), &w, std::slice::from_ref(&source)).is_err());
        assert!(pruefe_ziel(tmp.path().join("aus").as_path(), &w, &[source]).is_ok());
    }

    #[test]
    fn allowed_place_itself_and_target_around_a_source() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let own = tmp.path().join("eigen");
        let w = vec![Wurzel {
            pfad: own.clone(),
            selbst: true,
        }];
        assert!(pruefe_ziel(&own, &w, &[]).is_ok());
        // The target holds the source.
        assert!(pruefe_ziel(&own, &w, &[own.join("quelle")]).is_err());
    }

    #[test]
    fn foreign_folder_and_existing_files_are_kept() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let foreign = tmp.path().join("fremd");
        fs::create_dir(&foreign).expect("mkdir");
        fs::write(foreign.join("x.txt"), "x").expect("write");
        assert!(bereite_vor(&foreign).is_err());

        let own = tmp.path().join("eigen");
        bereite_vor(&own).expect("anlegen");
        assert_eq!(
            fs::read_to_string(own.join(".gitignore")).expect("lesen"),
            "*\n"
        );
        schreibe(&own, &[("a.tsv", "1".into())], false).expect("schreiben");
        assert!(schreibe(&own, &[("a.tsv", "2".into())], false).is_err());
        schreibe(&own, &[("a.tsv", "2".into())], true).expect("ersetzen");
        assert!(bereite_vor(&own).is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn nothing_is_written_through_a_link() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let chapter = tmp.path().join("kapitel.md");
        fs::write(&chapter, "Text").expect("write");
        let own = tmp.path().join("eigen");
        bereite_vor(&own).expect("anlegen");
        std::os::unix::fs::symlink(&chapter, own.join("a.tsv")).expect("link");
        assert!(schreibe(&own, &[("a.tsv", "2".into())], true).is_err());
        fs::remove_file(own.join(".gitignore")).expect("remove");
        std::os::unix::fs::symlink(&chapter, own.join(".gitignore")).expect("link");
        assert!(bereite_vor(&own).is_err());
        assert_eq!(fs::read_to_string(&chapter).expect("lesen"), "Text");
    }
}
