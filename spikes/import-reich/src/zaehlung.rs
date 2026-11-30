//! Zählt die Einträge jeder Quelle ein zweites Mal direkt aus den Rohzeilen.
//!
//! Dieses Modul benutzt bewusst nichts aus dem Zerleger (`quellen`): Verliert
//! der Zerleger eine Zeile, einen Namen oder eine Einheit, weichen die Zahlen
//! voneinander ab und die Prüfsumme meldet den Fehler.

/// Zeilen ohne BOM und Front Matter.
fn rumpf(text: &str) -> impl Iterator<Item = &str> {
    let text = text.trim_start_matches('\u{feff}');
    let kopf = match text.lines().next() {
        Some(erste) if erste.trim_end() == "---" => text
            .lines()
            .skip(1)
            .position(|z| z.trim_end() == "---")
            .map_or(0, |ende| ende + 2),
        _ => 0,
    };
    text.lines().skip(kopf)
}

/// Fette Namen eines Sammelabsatzes: am Anfang oder nach `·` bzw. Komma.
fn fette_namen(zeile: &str) -> usize {
    let teile: Vec<&str> = zeile.split("**").collect();
    (1..teile.len().saturating_sub(1))
        .step_by(2)
        .filter(|&i| {
            let davor = teile[i - 1].trim_end();
            if i == 1 {
                davor.is_empty()
            } else {
                davor.ends_with(['\u{b7}', ','])
            }
        })
        .count()
}

/// Figurendatei: jede `###`-Überschrift außer den Sammlern, dazu jeder fette
/// Name in einem Absatz außerhalb einer Figur.
pub fn figuren(text: &str) -> usize {
    let mut anzahl = 0;
    let mut in_figur = false;
    for zeile in rumpf(text) {
        if zeile.starts_with("# ") || zeile.starts_with("## ") {
            in_figur = false;
        } else if let Some(titel) = zeile.strip_prefix("### ") {
            in_figur = !titel.trim().starts_with("Nebenfiguren");
            anzahl += usize::from(in_figur);
        } else if !in_figur && zeile.starts_with("**") {
            anzahl += fette_namen(zeile);
        }
    }
    anzahl
}

/// CSV: Datensätze ohne die Kopfzeile. Ein Zeilenumbruch zwischen
/// Anführungszeichen beendet keinen Datensatz, Leerzeilen zählen nicht.
pub fn csv(text: &str) -> usize {
    let mut saetze: usize = 0;
    let mut in_zeichenkette = false;
    let mut belegt = false;
    for c in text.trim_start_matches('\u{feff}').chars() {
        match c {
            '\n' | '\r' if !in_zeichenkette => {
                saetze += usize::from(belegt);
                belegt = false;
            }
            _ => {
                in_zeichenkette ^= c == '"';
                belegt = true;
            }
        }
    }
    (saetze + usize::from(belegt)).saturating_sub(1)
}

#[derive(Clone, Copy, PartialEq)]
enum Abschnitt {
    Eintraege,
    Verweise,
    Ausgelassen,
}

/// Lexikon: Einträge, Verweise und nicht übernommene Punkte.
pub fn lexikon(text: &str) -> usize {
    let mut anzahl = 0;
    let mut abschnitt = Abschnitt::Ausgelassen;
    // Gehören Listenpunkte zu einer laufenden Einheit?
    let mut in_einheit = false;
    let mut sammler = false;
    for zeile in rumpf(text) {
        let ebene = zeile.chars().take_while(|&c| c == '#').count();
        let titel = zeile[ebene..].strip_prefix(' ').map(str::trim);
        let punkt = zeile.trim_start().starts_with("- ") || zeile.trim_start().starts_with("* ");
        match titel.filter(|_| ebene > 0) {
            Some(titel) if ebene <= 2 => {
                let titel = match titel.split_once(". ") {
                    Some((nr, rest)) if nr.starts_with(|c: char| c.is_ascii_digit()) => rest,
                    _ => titel,
                };
                abschnitt = if ebene == 1 || titel.starts_with("Offene Punkte") {
                    Abschnitt::Ausgelassen
                } else if titel.starts_with("Figuren") {
                    Abschnitt::Verweise
                } else {
                    Abschnitt::Eintraege
                };
                in_einheit = false;
                sammler = false;
            }
            Some(titel) if abschnitt == Abschnitt::Eintraege && ebene == 3 => {
                sammler = titel.starts_with("Nachtr\u{e4}ge");
                in_einheit = !sammler;
                anzahl += usize::from(in_einheit);
            }
            Some(_) if abschnitt == Abschnitt::Verweise && ebene <= 4 => {
                in_einheit = ebene == 4;
                anzahl += usize::from(in_einheit);
            }
            Some(_) if abschnitt == Abschnitt::Ausgelassen => anzahl += 1,
            _ if sammler
                && zeile
                    .strip_prefix("**")
                    .and_then(|r| r.split_once("**"))
                    .is_some_and(|(name, _)| !name.trim_end_matches(':').trim().is_empty()) =>
            {
                in_einheit = true;
                anzahl += 1;
            }
            _ if punkt && !in_einheit => anzahl += 1,
            _ => {}
        }
    }
    anzahl
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn figuren_mit_sammelabsatz() {
        let text = "---\n### nicht\n---\n## A\n\n### Mia\n\n**Beruf**: x\n\n## B\n\n\
                    **Ada** (**kein Name**) \u{b7} **Bo**, **Cy**\n\nText\n\n\
                    ### Nebenfiguren X\n\n**Di** \u{b7} **Ed**\n";
        assert_eq!(figuren(text), 6);
    }

    #[test]
    fn csv_mit_umbruch_im_feld() {
        assert_eq!(csv("a,b\r\n\"1\n2\",\"\"\"\nx\"\r\n\r\n3,4"), 2);
        assert_eq!(csv("a,b\n"), 0);
    }

    #[test]
    fn lexikon_zaehlt_einheiten() {
        let text = "# L\n\n## 1. Magie\n- lose\n### Eins\n- im Eintrag\n#### Unter\n\
                    ## 2. Figuren - Kurz\n### Gruppe\n- Mia\n#### Neu\n- im Verweis\n\
                    ## Sammlung\n### Nachtr\u{e4}ge A\n**Zwei:** x\n- dabei\n\
                    ## 3. Offene Punkte\n- offen\n### Mehr\n";
        // lose, Eins, Mia, Neu, Zwei, offen, Mehr
        assert_eq!(lexikon(text), 7);
    }
}
