//! Stichproben aus dem Bericht `docs/spikes/zustaende-kalender.md`.
//! Die Erwartungswerte stehen dort zuerst von Hand, die Tests rechnen nach.

use std::path::{Path, PathBuf};
use zustaende_kalender::kalender::Kalender;
use zustaende_kalender::verlauf::{self, Aufloeser, Figur, Reihe, Variante, figuren_lesen};
use zustaende_kalender::wochentage;

fn daten(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("daten")
        .join(name)
}

struct Welt {
    kalender: Kalender,
    reihe: Reihe,
}

impl Welt {
    fn laden(kalender: &str) -> Welt {
        let kalender = Kalender::aus_datei(&daten(kalender)).expect("Kalender");
        let (reihe, meldungen) = Reihe::aus_datei(&daten("reihe.md"), &kalender).expect("Reihe");
        assert!(meldungen.is_empty(), "Reihe: {meldungen:?}");
        Welt { kalender, reihe }
    }

    fn greg() -> Welt {
        Welt::laden("kalender-gregorianisch.md")
    }

    fn reich() -> Welt {
        Welt::laden("kalender-reich.md")
    }

    fn aufl(&self) -> Aufloeser<'_> {
        Aufloeser {
            kalender: &self.kalender,
            reihe: Some(&self.reihe),
        }
    }

    fn figur(&self, id: &str) -> Figur {
        let f =
            Figur::aus_datei(&daten("figuren/a").join(format!("{id}.md")), &self.aufl()).unwrap();
        assert!(f.meldungen.is_empty(), "{id}: {:?}", f.meldungen);
        f
    }

    fn alter(&self, id: &str, datum: &str) -> Option<(i64, i64)> {
        let d = self.aufl().datum(datum).unwrap();
        verlauf::alter(&self.figur(id), &d, &self.kalender)
            .unwrap()
            .alter
    }

    /// Stand als "Aussage=Wert" mit Zusatz "?" für unsicher.
    fn stand(&self, id: &str, datum: &str) -> Vec<String> {
        let d = self.aufl().datum(datum).unwrap();
        verlauf::stand(&self.figur(id), &d)
            .into_iter()
            .map(|z| {
                format!(
                    "{}={}{}",
                    z.aussage,
                    z.wert,
                    if z.sicher { "" } else { "?" }
                )
            })
            .collect()
    }

    fn abstand(&self, a: &str, b: &str) -> (i64, i64) {
        let aufl = self.aufl();
        self.kalender
            .abstand(&aufl.datum(a).unwrap(), &aufl.datum(b).unwrap())
    }
}

// Kriterium 1: mindestens sechs Figuren, beide Varianten, beide Kalender, ohne Meldung.

#[test]
fn beide_varianten_ohne_meldung_und_gleich() {
    for welt in [Welt::greg(), Welt::reich()] {
        let a = figuren_lesen(&daten("figuren/a"), &welt.aufl()).unwrap();
        let b = figuren_lesen(&daten("figuren/b"), &welt.aufl()).unwrap();
        assert!(a.len() >= 6, "nur {} Figuren", a.len());
        assert_eq!(a.len(), b.len());
        for (fa, fb) in a.iter().zip(&b) {
            assert_eq!(fa.id, fb.id);
            assert!(fa.meldungen.is_empty(), "{}: {:?}", fa.id, fa.meldungen);
            assert!(fb.meldungen.is_empty(), "{}: {:?}", fb.id, fb.meldungen);
            assert!(fa.widersprueche.is_empty() && fb.widersprueche.is_empty());
            assert!(fa.eintraege.iter().all(|e| e.variante == Variante::A));
            assert!(fb.eintraege.iter().all(|e| e.variante == Variante::B));
            assert_eq!(fa.eintraege.len(), fb.eintraege.len(), "{}", fa.id);
            for (ea, eb) in fa.eintraege.iter().zip(&fb.eintraege) {
                assert_eq!(
                    (&ea.aussage, &ea.wert, &ea.ab, &ea.bis),
                    (&eb.aussage, &eb.wert, &eb.ab, &eb.bis)
                );
            }
        }
    }
}

#[test]
fn unlesbare_zeile_und_widerspruch_werden_gemeldet() {
    let welt = Welt::greg();
    let text = "## Verlauf\n\n- ab 2026 | Beruf | Prüferin\nfrei formulierter Satz\n- ab 31. Februar 2026 | Beruf | x\n- ab 2026 | Beruf | Beamtin\n";
    let f = Figur::lesen(text, "test.md", "test", &welt.aufl());
    assert_eq!(f.eintraege.len(), 2);
    assert_eq!(f.meldungen.len(), 2);
    assert_eq!(f.meldungen[0].zeile, 4);
    assert_eq!(f.meldungen[1].zeile, 5);
    assert_eq!(f.widersprueche.len(), 1);
    assert_eq!(f.widersprueche[0].zeile, 6);

    // Gleiches Datum in anderer Schreibweise ist derselbe Beginn.
    let text = "## Verlauf\n\n- ab 2026-05-07 | Beruf | X\n- ab 7. Mai 2026 | Beruf | Y\n";
    let f = Figur::lesen(text, "test.md", "test", &welt.aufl());
    assert_eq!(f.widersprueche.len(), 1);

    // Verschiedene Anker im selben Monat sind kein Widerspruch (Band 2
    // beginnt und endet im April 2027).
    let text = "## Verlauf\n\n- ab Band 2 | Beruf | X\n- ab Ende Band 2 | Beruf | Y\n";
    let f = Figur::lesen(text, "test.md", "test", &welt.aufl());
    assert!(f.widersprueche.is_empty());

    // Bandbezug und Datum mit demselben Zeitraum ebenso.
    let text = "## Verlauf\n\n- ab Band 2 | Beruf | X\n- ab April 2027 | Beruf | Y\n";
    let f = Figur::lesen(text, "test.md", "test", &welt.aufl());
    assert_eq!(f.widersprueche.len(), 1);
}

#[test]
fn altersangabe_vor_geburt_ist_widerspruch() {
    let w = Welt::greg();
    let text = "## Verlauf\n\n- ab 1974 | geboren | x\n- ab 1973 | Alter | 2\n";
    let f = Figur::lesen(text, "test.md", "test", &w.aufl());
    let d = w.aufl().datum("2000").unwrap();
    let e = verlauf::alter(&f, &d, &w.kalender).unwrap();
    assert!(e.widerspruch);
    assert!(!e.angaben[0].passt);
    assert_eq!(e.alter, Some((25, 26)));
}

#[test]
fn um_monat_ueberspringt_zusatztage() {
    let k = Welt::reich().kalender;
    let z = k.datum("um 2026-12").unwrap();
    assert_eq!(k.beschreibe(&z), "1. November 2026 bis 30. Januar 2027");
    let z = k.datum("um 2027-01").unwrap();
    assert_eq!(k.beschreibe(&z), "1. Dezember 2026 bis 30. Februar 2027");
}

#[test]
fn leere_namen_im_kalender_sind_fehler() {
    let text = std::fs::read_to_string(daten("kalender-gregorianisch.md")).unwrap();
    let kaputt = text.replace("{ name: Sonntag }", "{ name: Sonntag, auch: [\"\"] }");
    assert_ne!(text, kaputt);
    assert!(Kalender::aus_text(&kaputt).is_err());
}

#[test]
fn alter_im_geburtsjahr_scheitert_nicht() {
    let w = Welt::greg();
    assert_eq!(w.alter("zinnober", "1989"), Some((0, 0)));
    assert_eq!(w.alter("bernadette", "Mai 1991"), Some((0, 0)));
}

// Kriterium 2: beide Kalender in derselben Form, Alter, Abstände, Wochentage.

#[test]
fn reichskalender_zusatztage_und_gueltigkeit() {
    let k = Welt::reich().kalender;
    assert_eq!(k.jahres_laenge(2026), 365);
    assert_eq!(k.jahres_laenge(2028), 365);
    assert!(k.datum("31. Mai 2026").is_err());
    assert!(k.datum("6. Reichsabschluss-Tag 2026").is_err());
    let letzter = k.datum("30. Dezember 2026").unwrap().von;
    assert_eq!(k.formatiere(letzter + 1), "1. Reichsabschluss-Tag 2026");
    assert_eq!(k.formatiere(letzter + 6), "1. Januar 2027");
    assert_eq!(
        k.wochentag(k.datum("2026-01-01").unwrap().von),
        "Bescheidstag"
    );
    let n = k.datum("2026-01-01").unwrap().von;
    assert_eq!(k.wochentag(n + 1), "Ablagetag");
    assert_eq!(k.wochentag(n + 2), "Ruhetag");
    assert_eq!(k.wochentag(n + 3), "Stempeltag");
    assert_eq!(k.wochentag(n - 1), "Vermerktag");
    assert_eq!(k.wochentag(n + 6), "Bescheidstag");
    // Entsprechungen aus dem Text
    assert!(k.wochentag_passt(n + 1, "Freitag"));
    assert!(!k.wochentag_passt(n + 1, "Donnerstag"));
    assert!(k.wochentag_passt(n + 2, "Samstag"));
    assert!(k.wochentag_passt(n + 2, "Sonntag"));
    assert!(!k.wochentag_passt(n + 2, "Montag"));
    assert!(k.wochentag_passt(n + 2, "Ruhetag"));
}

#[test]
fn feiertage_in_beiden_kalendern() {
    let g = Welt::greg().kalender;
    let r = Welt::reich().kalender;
    let steuertag = |k: &Kalender, j| {
        let f = k.feiertage(j).unwrap();
        k.formatiere(f.iter().find(|(n, _)| n == "Steuertag").unwrap().1)
    };
    assert_eq!(steuertag(&g, 2028), "29. Februar 2028");
    assert_eq!(steuertag(&g, 2027), "28. Februar 2027");
    assert_eq!(steuertag(&r, 2028), "30. Februar 2028");
    let stempelfest = g
        .feiertage(2026)
        .unwrap()
        .into_iter()
        .find(|(n, _)| n == "Stempelfest")
        .unwrap();
    assert_eq!(g.wochentag(stempelfest.1), "Samstag");
}

// Kriterium 3: Stichproben Alter (A1 bis A9) und Stand (S1 bis S10).

#[test]
fn stichproben_alter_gregorianisch() {
    let w = Welt::greg();
    assert_eq!(w.alter("bernadette", "Band 1"), Some((34, 35)), "A1");
    assert_eq!(w.alter("bernadette", "2026-06-01"), Some((35, 35)), "A2");
    assert_eq!(w.alter("bernadette", "Band 4"), Some((37, 37)), "A3");
    assert_eq!(w.alter("bernadette", "Band 6"), Some((38, 39)), "A4");
    assert_eq!(w.alter("zinnober", "Band 2"), Some((37, 38)), "A5");
    assert_eq!(w.alter("hildegunde", "2024-07"), Some((84, 85)), "A6");
    assert_eq!(w.alter("finn", "Band 3"), Some((24, 25)), "A7");
    assert_eq!(w.alter("fafnir", "Band 6"), Some((803, 805)), "A8");
    assert_eq!(w.alter("adalbert", "Band 3"), Some((89, 90)), "A9");
}

#[test]
fn stichproben_alter_reichskalender() {
    let w = Welt::reich();
    assert_eq!(w.alter("bernadette", "Band 1"), Some((34, 35)), "A1");
    assert_eq!(w.alter("bernadette", "Band 4"), Some((37, 37)), "A3");
    assert_eq!(w.alter("fafnir", "Band 6"), Some((803, 805)), "A8");
}

#[test]
fn stichproben_altersangaben_gegen_geburt() {
    let w = Welt::greg();
    let d = w.aufl().datum("Band 4").unwrap();
    let e = verlauf::alter(&w.figur("bernadette"), &d, &w.kalender).unwrap();
    let passt: Vec<(i64, bool)> = e.angaben.iter().map(|a| (a.wert, a.passt)).collect();
    assert_eq!(passt, vec![(35, true), (38, false), (35, false)], "A10");
    assert!(e.widerspruch);

    let d = w.aufl().datum("Band 6").unwrap();
    let e = verlauf::alter(&w.figur("brunhilde"), &d, &w.kalender).unwrap();
    assert!(e.widerspruch, "A11");
    assert_eq!(e.alter, None, "A11");
}

#[test]
fn stichproben_stand() {
    let w = Welt::greg();
    assert_eq!(
        w.stand("hildegunde", "2024-06"),
        [
            "geboren=unbekannt",
            "Familienstand=geschieden",
            "Status=pensioniert"
        ],
        "S1"
    );
    assert_eq!(
        w.stand("hildegunde", "2024-07"),
        [
            "geboren=unbekannt",
            "Familienstand=geschieden",
            "Status=pensioniert?",
            "Status=verstorben?"
        ],
        "S2"
    );
    assert!(
        w.stand("hildegunde", "2024-08-01")
            .contains(&"Status=verstorben".to_string()),
        "S3"
    );
    assert!(
        w.stand("brunhilde", "2024-06-15")
            .contains(&"pflegt=Mutter Hildegunde".to_string()),
        "S4"
    );
    assert!(
        w.stand("brunhilde", "2024-07-15")
            .contains(&"pflegt=Mutter Hildegunde?".to_string()),
        "S5"
    );
    assert!(
        !w.stand("brunhilde", "2025-01-01")
            .iter()
            .any(|z| z.starts_with("pflegt")),
        "S6"
    );
    assert_eq!(
        w.stand("bernadette", "Band 1"),
        [
            "geboren=Aktenberg",
            "Magielizenz=Klasse A",
            "Beruf=Reichsfinanzprüferin im Außendienst-Probedienst"
        ],
        "S7"
    );
    assert!(
        w.stand("bernadette", "Band 2")
            .contains(&"Beruf=Reichsfinanzamt, fest angestellt".to_string()),
        "S8"
    );
    assert_eq!(
        w.stand("finn", "2026-12"),
        ["Antrag Schreiber-Geselle=gestellt"],
        "S9"
    );
    assert_eq!(
        w.stand("finn", "2026-08-15"),
        ["Antrag Schreiber-Geselle=gestellt?"],
        "S10"
    );
    assert_eq!(
        w.stand("zinnober", "2015"),
        [
            "geboren=unbekannt",
            "Ausbildung=Lehrling Reichshexenakademie Aktenberg"
        ],
        "S11"
    );
    assert_eq!(
        w.stand("zinnober", "2018"),
        [
            "geboren=unbekannt",
            "Ausbildung=Lehrling Reichshexenakademie Aktenberg?",
            "Magielizenz=Klasse F?"
        ],
        "S12"
    );
    assert_eq!(w.stand("adalbert", "1990"), ["Aufstehzeit=5:30 Uhr"], "S13");
    assert!(
        w.stand("fafnir", "Band 1")
            .contains(&"Versicherung=keine".to_string()),
        "S14"
    );
}

// Kriterium 4: mindestens drei Abstände zwischen Bänden, in beiden Kalendern.

#[test]
fn abstaende_zwischen_baenden() {
    let g = Welt::greg();
    assert_eq!(g.abstand("Ende Band 1", "Band 2"), (275, 333), "B1");
    assert_eq!(g.abstand("Ende Band 2", "Band 3"), (154, 213), "B2");
    assert_eq!(g.abstand("Ende Band 3", "Band 4"), (154, 214), "B3");
    assert_eq!(g.abstand("Band 1", "Band 6"), (1431, 1491), "B4");
    let r = Welt::reich();
    assert_eq!(r.abstand("Ende Band 1", "Band 2"), (276, 334), "B1 Reich");
    assert_eq!(r.abstand("Ende Band 2", "Band 3"), (151, 209), "B2 Reich");
    assert_eq!(r.abstand("Ende Band 3", "Band 4"), (156, 214), "B3 Reich");
    assert_eq!(r.abstand("Band 1", "Band 6"), (1431, 1489), "B4 Reich");
}

#[test]
fn wochentage_im_text_pruefen() {
    let ordner = std::env::temp_dir().join(format!("zk-wochentage-{}", std::process::id()));
    std::fs::create_dir_all(ordner.join("unter")).unwrap();
    // Front Matter mit falscher Angabe zählt nicht; nach dem Werkstatt-Abschnitt
    // zählt der Text wieder.
    std::fs::write(
        ordner.join("01-kapitel.md"),
        "---\nnotiz: Montag, 16. April 2027\n---\n\nTermin Freitag, den 16. April 2027.\nTermin Montag, 16. April 2027.\nTermin Sonntag, 3. Mai.\n\n## Anmerkungen zum Kapitel\n\nDienstag, 16. April 2027\n## Nachtrag\nFreitag, 16. April 2027\n",
    )
    .unwrap();
    // Unterordner; Front Matter ohne schließende Zeile gilt als Text.
    std::fs::write(
        ordner.join("unter").join("02-kapitel.md"),
        "---\nTermin Samstag, 17. April 2027\n",
    )
    .unwrap();
    let k = Welt::greg().kalender;
    let b = wochentage::pruefen(std::slice::from_ref(&ordner), &k).unwrap();
    std::fs::remove_dir_all(&ordner).unwrap();
    assert_eq!(b.dateien, 2);
    assert_eq!(
        (b.mit_jahr, b.passend, b.ohne_jahr, b.in_werkstatt),
        (4, 3, 1, 1)
    );
    assert_eq!(b.abweichungen.len(), 1);
    assert_eq!(b.abweichungen[0].zeile, 6);
    assert_eq!(b.abweichungen[0].berechnet, "Freitag");
}

#[test]
fn variante_b_meldet_fehler() {
    let welt = Welt::greg();
    let text = "## Verlauf\n\n| ab | bis | Aussage | Wert | Quelle |\n|---|---|---|---|---|\n| 2026 | | Beruf | A | x |\n| 31. Februar 2026 | | Beruf | B | x |\n| 2027 | | | C | x |\n";
    let f = Figur::lesen(text, "test.md", "test", &welt.aufl());
    assert_eq!(f.eintraege.len(), 1);
    let zeilen: Vec<usize> = f.meldungen.iter().map(|m| m.zeile).collect();
    assert_eq!(zeilen, vec![6, 7]);

    let text = "## Verlauf\n\n| von | Was |\n|---|---|\n| 2026 | Beruf |\n";
    let f = Figur::lesen(text, "test.md", "test", &welt.aufl());
    assert!(f.eintraege.is_empty());
    assert_eq!(f.meldungen[0].zeile, 3);
    assert!(f.meldungen[0].grund.contains("Tabellenkopf"));
    // Datenzeilen unter einem falschen Kopf werden ebenfalls gemeldet.
    assert_eq!(f.meldungen.len(), 2);
}

#[test]
fn um_monat_ist_schnell_bei_vielen_zusatztagen() {
    let zusatz: String = (0..1000)
        .map(|i| format!("  - {{ name: Z{i}, nach_monat: 12, anzahl: 1 }}\n"))
        .collect();
    let monate: String = (1..=12)
        .map(|i| format!("  - {{ name: M{i}, tage: 30 }}\n"))
        .collect();
    let text = format!(
        "---\nname: Gross\nzaehlung: {{ kuerzel: n.A., erstes_jahr: 1 }}\nmonate:\n{monate}zusatztage:\n{zusatz}woche:\n  tage: [ {{name: A}}, {{name: B}} ]\n  anker: {{ datum: 2026-01-01, tag: A }}\n---\n"
    );
    let k = Kalender::aus_text(&text).unwrap();
    let start = std::time::Instant::now();
    let z = k.datum("um 2000-12").unwrap();
    let ohne = k.datum("2000-12").unwrap();
    assert_eq!((ohne.von - z.von, z.bis - ohne.bis), (30, 1030));
    assert!(start.elapsed().as_secs() < 5, "{:?}", start.elapsed());
}
