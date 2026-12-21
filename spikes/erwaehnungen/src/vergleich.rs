//! Candidates, comparison list, sample and measurement.
//!
//! The comparison list (`vergleich.tsv`) holds one judgement per candidate: which entry
//! the word means, or `keine`. Words that mean an entry but are no candidate go into
//! `vergleich-zusatz.tsv`. The measurement compares every stage against both.

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::ops::Range;

use writer_model::EntryKind;

use crate::erkennung::{Art, Eintrag, Erkennung, Modus, Stufe, Treffer};
use crate::text::{Band, words};

pub const KANDIDATEN: &str = "kandidaten.tsv";
pub const GROSS: &str = "grossschreibung.tsv";
pub const VERGLEICH: &str = "vergleich.tsv";
pub const ZUSATZ: &str = "vergleich-zusatz.tsv";
pub const STICHPROBE: &str = "stichprobe.md";
pub const UEBERSEHEN: &str = "uebersehen.tsv";
pub const AUSWERTUNG: &str = "auswertung.md";

/// Kinds of judgements in the comparison list.
pub const ARTEN: [&str; 6] = [
    "name",
    "zusammensetzung",
    "ableitung",
    "alltagswort",
    "anderer-eintrag",
    "innen",
];

/// Words before and after a candidate in its surroundings.
pub const UMGEBUNG: usize = 12;

pub const KOPF_KANDIDATEN: &str =
    "id\tdatei\tzeile\tspalte\twortform\tmoegliche_eintraege\tumgebung";
pub const KOPF_VERGLEICH: &str = "id\teintrag\tart";
pub const KOPF_ZUSATZ: &str = "datei\tzeile\twortform\teintrag\tart";
pub const KOPF_UEBERSEHEN: &str = "datei\tzeile\twortform\teintrag\tkommentar";

/// All candidates: S3 without regard to case, every match at every position.
#[must_use]
pub fn kandidaten(band: &Band, erkennung: &Erkennung) -> Vec<Treffer> {
    erkennung.finde(
        &band.tokens,
        Modus {
            stufe: Stufe::S3,
            ohne_schreibweise: true,
            alle: true,
        },
    )
}

#[must_use]
pub fn id(index: usize) -> String {
    format!("K{:05}", index + 1)
}

#[must_use]
pub fn wortform(band: &Band, t: &Treffer) -> String {
    band.tokens[t.pos..t.pos + t.len]
        .iter()
        .map(|t| t.text.as_str())
        .collect::<Vec<_>>()
        .join(" ")
}

/// The words around a match in the same file, the match in `«…»`.
#[must_use]
pub fn umgebung(band: &Band, t: &Treffer) -> String {
    let file = band.tokens[t.pos].file;
    let start = t.pos.saturating_sub(UMGEBUNG);
    let end = (t.pos + t.len + UMGEBUNG).min(band.tokens.len());
    let mut out = Vec::new();
    for i in start..end {
        let token = &band.tokens[i];
        if token.file != file {
            continue;
        }
        let mut word = token.text.clone();
        if i == t.pos {
            word.insert(0, '«');
        }
        if i + 1 == t.pos + t.len {
            word.push('»');
        }
        out.push(word);
    }
    out.join(" ")
}

fn entries_text(entries: &[Eintrag], t: &Treffer) -> String {
    t.entries
        .iter()
        .map(|(e, art)| format!("{} ({})", entries[*e].key, art.label()))
        .collect::<Vec<_>>()
        .join(", ")
}

#[must_use]
pub fn kandidaten_tsv(band: &Band, entries: &[Eintrag], list: &[Treffer]) -> String {
    let mut out = format!("{KOPF_KANDIDATEN}\n");
    for (i, t) in list.iter().enumerate() {
        let token = &band.tokens[t.pos];
        let _ = writeln!(
            out,
            "{}\t{}\t{}\t{}\t{}\t{}\t{}",
            id(i),
            band.files[token.file],
            token.line,
            token.col,
            wortform(band, t),
            entries_text(entries, t),
            umgebung(band, t)
        );
    }
    out
}

/// Capitalised words that no candidate covers, by frequency (at least two).
#[must_use]
pub fn grossschreibung(band: &Band, list: &[Treffer]) -> Vec<(String, usize)> {
    let mut covered = vec![false; band.tokens.len()];
    for t in list {
        for c in covered.iter_mut().skip(t.pos).take(t.len) {
            *c = true;
        }
    }
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for (i, token) in band.tokens.iter().enumerate() {
        if covered[i] || token.in_link {
            continue;
        }
        if token.text.chars().next().is_some_and(char::is_uppercase) {
            *counts.entry(token.text.as_str()).or_default() += 1;
        }
    }
    let mut out: Vec<(String, usize)> = counts
        .into_iter()
        .filter(|(_, n)| *n >= 2)
        .map(|(w, n)| (w.to_string(), n))
        .collect();
    out.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    out
}

#[must_use]
pub fn grossschreibung_tsv(list: &[(String, usize)]) -> String {
    let mut out = String::from("wortform\tanzahl\n");
    for (w, n) in list {
        let _ = writeln!(out, "{w}\t{n}");
    }
    out
}

/// Rows of a TSV file after the header `kopf`; lines starting with `#` and empty lines
/// are passed over. Every row needs the fields of the header; a last field `kommentar`
/// may be left out.
pub fn lies_tsv(text: &str, name: &str, kopf: &str) -> Result<Vec<(usize, Vec<String>)>, String> {
    let min = kopf.split('\t').count() - usize::from(kopf.ends_with("\tkommentar"));
    let mut rows = Vec::new();
    let mut header = false;
    for (i, line) in text.lines().enumerate() {
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        if !header {
            if line.trim_end() != kopf {
                return Err(format!(
                    "{name}, Zeile {}: Kopfzeile muss `{}` sein",
                    i + 1,
                    kopf.replace('\t', " TAB ")
                ));
            }
            header = true;
            continue;
        }
        let fields: Vec<String> = line.split('\t').map(|f| f.trim().to_string()).collect();
        if fields.len() < min {
            return Err(format!(
                "{name}, Zeile {}: {} Spalten statt mindestens {min}",
                i + 1,
                fields.len()
            ));
        }
        rows.push((i + 1, fields));
    }
    Ok(rows)
}

/// Checks that `kandidaten.tsv` belongs to the candidates computed now, including the
/// possible entries: a changed almanac makes the judgements stale.
pub fn pruefe_kandidaten(
    text: &str,
    band: &Band,
    entries: &[Eintrag],
    list: &[Treffer],
) -> Result<(), String> {
    let rows = lies_tsv(text, KANDIDATEN, KOPF_KANDIDATEN)?;
    if rows.len() != list.len() {
        return Err(format!(
            "{KANDIDATEN} hat {} Zeilen, die Erkennung ergibt jetzt {} Kandidaten; erst `kandidaten --ersetzen` laufen lassen",
            rows.len(),
            list.len()
        ));
    }
    for ((line, f), (i, t)) in rows.iter().zip(list.iter().enumerate()) {
        let token = &band.tokens[t.pos];
        let expected = [
            id(i),
            band.files[token.file].clone(),
            token.line.to_string(),
            token.col.to_string(),
            wortform(band, t),
            entries_text(entries, t),
        ];
        if f[..6] != expected {
            return Err(format!(
                "{KANDIDATEN}, Zeile {line}: passt nicht zu Text oder Almanach; erst `kandidaten --ersetzen` laufen lassen und die Vergleichsliste nachziehen"
            ));
        }
    }
    Ok(())
}

/// A judgement of the comparison list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Urteil {
    /// Index of the entry, `None` for `keine`.
    pub eintrag: Option<usize>,
    pub art: String,
}

fn entry_index(entries: &[Eintrag]) -> HashMap<&str, usize> {
    entries
        .iter()
        .enumerate()
        .map(|(i, e)| (e.key.as_str(), i))
        .collect()
}

fn lies_eintrag(
    keys: &HashMap<&str, usize>,
    value: &str,
    name: &str,
    line: usize,
) -> Result<Option<usize>, String> {
    if value == "keine" {
        return Ok(None);
    }
    keys.get(value)
        .copied()
        .map(Some)
        .ok_or_else(|| format!("{name}, Zeile {line}: unbekannter Eintrag `{value}`"))
}

fn lies_art(value: &str, name: &str, line: usize) -> Result<String, String> {
    if ARTEN.contains(&value) {
        Ok(value.to_string())
    } else {
        Err(format!(
            "{name}, Zeile {line}: Art `{value}` unbekannt, erlaubt: {}",
            ARTEN.join(", ")
        ))
    }
}

/// Reads `vergleich.tsv`; every candidate needs exactly one judgement.
pub fn lies_vergleich(
    text: &str,
    entries: &[Eintrag],
    count: usize,
) -> Result<Vec<Urteil>, String> {
    let keys = entry_index(entries);
    let mut out: Vec<Option<Urteil>> = vec![None; count];
    for (line, f) in lies_tsv(text, VERGLEICH, KOPF_VERGLEICH)? {
        let index = f[0]
            .strip_prefix('K')
            .and_then(|n| n.parse::<usize>().ok())
            .filter(|n| (1..=count).contains(n))
            .ok_or_else(|| format!("{VERGLEICH}, Zeile {line}: unbekannte id `{}`", f[0]))?
            - 1;
        if out[index].is_some() {
            return Err(format!("{VERGLEICH}, Zeile {line}: {} doppelt", f[0]));
        }
        let eintrag = lies_eintrag(&keys, &f[1], VERGLEICH, line)?;
        let art = lies_art(&f[2], VERGLEICH, line)?;
        if art == "innen" && eintrag.is_none() {
            return Err(format!(
                "{VERGLEICH}, Zeile {line}: `innen` braucht den Eintrag der längeren Erwähnung"
            ));
        }
        out[index] = Some(Urteil { eintrag, art });
    }
    let open = out.iter().filter(|u| u.is_none()).count();
    if let Some(first) = out.iter().position(Option::is_none) {
        return Err(format!(
            "{VERGLEICH}: {open} Kandidaten ohne Urteil, zuerst {}",
            id(first)
        ));
    }
    Ok(out.into_iter().flatten().collect())
}

/// A mention without candidate, from `vergleich-zusatz.tsv`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Zusatz {
    pub datei: String,
    pub zeile: usize,
    pub wortform: String,
    pub eintrag: usize,
    pub art: String,
}

pub fn lies_zusatz(text: &str, entries: &[Eintrag]) -> Result<Vec<Zusatz>, String> {
    let keys = entry_index(entries);
    let mut out = Vec::new();
    for (line, f) in lies_tsv(text, ZUSATZ, KOPF_ZUSATZ)? {
        let zeile = f[1]
            .parse()
            .map_err(|_| format!("{ZUSATZ}, Zeile {line}: Zeile `{}` ist keine Zahl", f[1]))?;
        let eintrag = lies_eintrag(&keys, &f[3], ZUSATZ, line)?
            .ok_or_else(|| format!("{ZUSATZ}, Zeile {line}: `keine` ist hier nicht erlaubt"))?;
        out.push(Zusatz {
            datei: f[0].clone(),
            zeile,
            wortform: f[2].clone(),
            eintrag,
            art: lies_art(&f[4], ZUSATZ, line)?,
        });
    }
    Ok(out)
}

/// Small random generator (xorshift64*), enough for a reproducible sample.
pub struct Zufall(u64);

impl Zufall {
    #[must_use]
    pub fn new(seed: u64) -> Zufall {
        Zufall((seed ^ 0x9E37_79B9_7F4A_7C15) | 1)
    }

    pub fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// A number below `n`; `n` must not be 0.
    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

/// The sample of judgements to check by hand and the chapter to read.
pub struct Stichprobe {
    pub markdown: String,
    pub uebersehen: String,
    pub kapitel: String,
}

#[must_use]
pub fn stichprobe(
    band: &Band,
    entries: &[Eintrag],
    list: &[Treffer],
    urteile: &[Urteil],
    n: usize,
    seed: u64,
) -> Stichprobe {
    let mut rng = Zufall::new(seed);
    let mut pool: Vec<usize> = (0..list.len())
        .filter(|&i| urteile[i].art != "innen")
        .collect();
    let take = n.min(pool.len());
    for i in 0..take {
        let j = i + rng.below(pool.len() - i);
        pool.swap(i, j);
    }
    let mut chosen = pool[..take].to_vec();
    chosen.sort_unstable();
    let kapitel = band.files[rng.below(band.files.len())].clone();

    let mut md = String::from("# Stichprobe der Vergleichsliste\n\n");
    let _ = writeln!(md, "Seed: {seed}, Urteile: {take}\n");
    let _ = writeln!(md, "Kapitel zum Lesen: `{kapitel}`\n");
    md.push_str(
        "Bei jedem Punkt hinter `Stimmt:` `ja` oder `nein` eintragen. Bei `nein` hinter \
         `Kommentar:` kurz, was richtig wäre (Eintrag oder `keine`). Die Datei enthält Text \
         aus dem Band und bleibt außerhalb des Repos.\n",
    );
    for (nr, &i) in chosen.iter().enumerate() {
        let t = &list[i];
        let token = &band.tokens[t.pos];
        let u = &urteile[i];
        let eintrag = u
            .eintrag
            .map_or("keine".to_string(), |e| format!("`{}`", entries[e].key));
        let _ = write!(
            md,
            "\n## {} · {}\n\n- Datei: `{}`, Zeile {}\n- Umgebung: {}\n- Mögliche Einträge: {}\n- Urteil: {}, Art `{}`\n\nStimmt: \nKommentar: \n",
            nr + 1,
            id(i),
            band.files[token.file],
            token.line,
            umgebung(band, t),
            entries_text(entries, t),
            eintrag,
            u.art
        );
    }
    let uebersehen = format!(
        "# Kapitel: {kapitel}\n# Je übersehene Erwähnung eine Zeile; eintrag als <typ>/<kennung> oder frei.\n{KOPF_UEBERSEHEN}\n"
    );
    Stichprobe {
        markdown: md,
        uebersehen,
        kapitel,
    }
}

/// The checked sample: chapter to read, per id whether the judgement is right, and
/// how many judgements are still without an answer.
#[derive(Debug, Clone, Default)]
pub struct Probe {
    pub kapitel: String,
    pub urteile: Vec<(String, bool)>,
    pub offen: usize,
}

/// Reads `stichprobe.md`. Without `vorlaeufig` every judgement needs `ja` or `nein`;
/// with it, open judgements are counted and the measurement says it is preliminary.
pub fn lies_stichprobe(text: &str, vorlaeufig: bool) -> Result<Probe, String> {
    let mut kapitel = None;
    let mut out = Vec::new();
    let mut current: Option<String> = None;
    let mut open = Vec::new();
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("Kapitel zum Lesen:") {
            kapitel = Some(rest.trim().trim_matches('`').to_string());
        } else if let Some(rest) = line.strip_prefix("## ") {
            // A judgement without a line `Stimmt:` is open.
            open.extend(current.take());
            current = rest.split(" · ").nth(1).map(|s| s.trim().to_string());
        } else if let Some(rest) = line.strip_prefix("Stimmt:") {
            let Some(id) = current.take() else {
                continue;
            };
            match rest.trim().to_lowercase().as_str() {
                "ja" | "j" => out.push((id, true)),
                "nein" | "n" => out.push((id, false)),
                _ => open.push(id),
            }
        }
    }
    open.extend(current);
    if !open.is_empty() && !vorlaeufig {
        return Err(format!(
            "{STICHPROBE}: {} Urteile ohne ja oder nein, zuerst {} (vorläufige Zahlen mit --vorlaeufig)",
            open.len(),
            open[0]
        ));
    }
    let kapitel =
        kapitel.ok_or_else(|| format!("{STICHPROBE}: Zeile `Kapitel zum Lesen:` fehlt"))?;
    Ok(Probe {
        kapitel,
        urteile: out,
        offen: open.len(),
    })
}

/// A mention the reader found missing in the chapter.
#[derive(Debug, Clone)]
pub struct Uebersehen {
    pub datei: String,
    pub zeile: usize,
    pub wortform: String,
    pub eintrag: String,
}

/// Reads `uebersehen.tsv`; every line must name the chapter that was read and a word form.
pub fn lies_uebersehen(text: &str, kapitel: &str) -> Result<Vec<Uebersehen>, String> {
    let mut out = Vec::new();
    for (line, f) in lies_tsv(text, UEBERSEHEN, KOPF_UEBERSEHEN)? {
        if f[0] != kapitel {
            return Err(format!(
                "{UEBERSEHEN}, Zeile {line}: Datei `{}` ist nicht das gelesene Kapitel `{kapitel}`",
                f[0]
            ));
        }
        if f[2].is_empty() {
            return Err(format!("{UEBERSEHEN}, Zeile {line}: Wortform fehlt"));
        }
        out.push(Uebersehen {
            datei: f[0].clone(),
            zeile: f[1].parse().map_err(|_| {
                format!(
                    "{UEBERSEHEN}, Zeile {line}: Zeile `{}` ist keine Zahl",
                    f[1]
                )
            })?,
            wortform: f[2].clone(),
            eintrag: f[3].clone(),
        });
    }
    Ok(out)
}

#[derive(Debug, Default, Clone, Copy)]
pub struct Zahlen {
    pub treffer: usize,
    pub fehlalarme: usize,
    pub uebersehen: usize,
}

fn pct(a: usize, b: usize) -> String {
    if b == 0 {
        "-".to_string()
    } else {
        format!("{:.1} %", a as f64 * 100.0 / b as f64).replace('.', ",")
    }
}

impl Zahlen {
    fn zeile(&self) -> String {
        format!(
            "{} | {} | {} | {} | {}",
            self.treffer,
            self.fehlalarme,
            self.uebersehen,
            pct(self.treffer, self.treffer + self.uebersehen),
            pct(self.treffer, self.treffer + self.fehlalarme)
        )
    }
}

const TYPEN: [EntryKind; 8] = EntryKind::ALL;

/// Counts of one stage against the comparison list.
#[derive(Debug, Default)]
pub struct Stufenergebnis {
    pub je_typ: BTreeMap<&'static str, Zahlen>,
    pub gesamt: Zahlen,
    /// Hits and false alarms found only by a compound or derivation.
    pub zusammensetzung: Zahlen,
    /// Matches that name more than one entry.
    pub mehrdeutig: usize,
    /// Those of them that name the meant entry, also inside a longer mention.
    pub mehrdeutig_richtig: usize,
    pub mehrdeutig_formen: BTreeMap<String, usize>,
    /// Positions with at least one false alarm, and false alarms per word form.
    pub stellen_mit_fehlalarm: usize,
    pub fehlalarm_formen: BTreeMap<String, usize>,
}

/// Measures one stage.
pub fn miss_stufe(
    band: &Band,
    entries: &[Eintrag],
    erkennung: &Erkennung,
    list: &[Treffer],
    urteile: &[Urteil],
    zusatz: &[Zusatz],
    stufe: Stufe,
) -> Result<Stufenergebnis, String> {
    let preds = erkennung.finde(
        &band.tokens,
        Modus {
            stufe,
            ohne_schreibweise: false,
            alle: false,
        },
    );
    let candidate_at: HashMap<usize, usize> =
        list.iter().enumerate().map(|(i, t)| (t.pos, i)).collect();
    let mut by_pos: HashMap<usize, &Treffer> = HashMap::new();
    for p in &preds {
        if !candidate_at.contains_key(&p.pos) {
            return Err(format!(
                "{}: Treffer ohne Kandidat in {}, Zeile {}",
                stufe.label(),
                band.files[band.tokens[p.pos].file],
                band.tokens[p.pos].line
            ));
        }
        by_pos.insert(p.pos, p);
    }
    let mut r = Stufenergebnis::default();
    let kind = |e: usize| entries[e].kind.type_name();
    for p in &preds {
        if p.entries.len() > 1 {
            r.mehrdeutig += 1;
            *r.mehrdeutig_formen
                .entry(wortform(band, p).to_lowercase())
                .or_default() += 1;
        }
    }
    for (i, t) in list.iter().enumerate() {
        let u = &urteile[i];
        let pred = by_pos.get(&t.pos).copied();
        // Every predicted entry other than the meant one is a false alarm: it would be a
        // wrong line in the index.
        if let Some(p) = pred {
            if p.entries.len() > 1 && p.entries.iter().any(|&(e, _)| u.eintrag == Some(e)) {
                r.mehrdeutig_richtig += 1;
            }
            if p.entries.iter().any(|&(e, _)| u.eintrag != Some(e)) {
                r.stellen_mit_fehlalarm += 1;
            }
            for &(e, art) in &p.entries {
                if u.eintrag == Some(e) {
                    continue;
                }
                *r.fehlalarm_formen
                    .entry(wortform(band, p).to_lowercase())
                    .or_default() += 1;
                r.je_typ.entry(kind(e)).or_default().fehlalarme += 1;
                r.gesamt.fehlalarme += 1;
                if art == Art::Zusammensetzung {
                    r.zusammensetzung.fehlalarme += 1;
                }
            }
        }
        if u.art == "innen" {
            continue;
        }
        let Some(e) = u.eintrag else {
            continue;
        };
        match pred.and_then(|p| p.entries.iter().find(|(x, _)| *x == e)) {
            Some(&(_, art)) => {
                r.je_typ.entry(kind(e)).or_default().treffer += 1;
                r.gesamt.treffer += 1;
                if art == Art::Zusammensetzung {
                    r.zusammensetzung.treffer += 1;
                }
            }
            None => {
                r.je_typ.entry(kind(e)).or_default().uebersehen += 1;
                r.gesamt.uebersehen += 1;
            }
        }
    }
    for z in zusatz {
        r.je_typ.entry(kind(z.eintrag)).or_default().uebersehen += 1;
        r.gesamt.uebersehen += 1;
    }
    Ok(r)
}

/// Everything the measurement needs.
pub struct Eingaben<'a> {
    pub band: &'a Band,
    pub entries: &'a [Eintrag],
    pub list: &'a [Treffer],
    pub urteile: &'a [Urteil],
    pub zusatz: &'a [Zusatz],
    pub stichprobe: &'a Probe,
    pub uebersehen: &'a [Uebersehen],
    pub gross: &'a [(String, usize)],
}

fn top(map: &BTreeMap<String, usize>, n: usize) -> Vec<(String, usize)> {
    let mut v: Vec<(String, usize)> = map.iter().map(|(k, v)| (k.clone(), *v)).collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    v.truncate(n);
    v
}

/// Token positions where the words of `form` stand in a line, without regard to case.
fn stellen(band: &Band, file: usize, line: usize, form: &str) -> Vec<Range<usize>> {
    let form: Vec<String> = words(form)
        .into_iter()
        .map(|(_, w)| w.to_lowercase())
        .collect();
    if form.is_empty() {
        return Vec::new();
    }
    (0..band.tokens.len())
        .filter(|&pos| {
            band.tokens.get(pos..pos + form.len()).is_some_and(|span| {
                span.iter()
                    .zip(&form)
                    .all(|(t, w)| t.file == file && t.line == line && t.text.to_lowercase() == *w)
            })
        })
        .map(|pos| pos..pos + form.len())
        .collect()
}

/// Compares the mentions the reader found with the comparison list: the number of
/// mentions the list has in the chapter, and the rows of the reader it misses.
///
/// Every row stands for one place in the text. It is missing from the list when the word
/// form stands at a place of its line that no mention of the same entry covers; an entry
/// in free words compares with every entry. Longer words never count as the word form.
pub fn gleiche_ab<'a>(x: &Eingaben<'a>) -> Result<(usize, Vec<&'a Uebersehen>), String> {
    let kapitel = &x.stichprobe.kapitel;
    let file = x
        .band
        .files
        .iter()
        .position(|f| f == kapitel)
        .ok_or_else(|| format!("{STICHPROBE}: Kapitel `{kapitel}` gibt es im Band nicht"))?;
    let mut gold: Vec<(Range<usize>, usize)> = x
        .list
        .iter()
        .zip(x.urteile)
        .filter(|(t, u)| x.band.tokens[t.pos].file == file && u.art != "innen")
        .filter_map(|(t, u)| u.eintrag.map(|e| (t.pos..t.pos + t.len, e)))
        .collect();
    for z in x.zusatz.iter().filter(|z| z.datei == *kapitel) {
        let place = stellen(x.band, file, z.zeile, &z.wortform)
            .into_iter()
            .find(|s| !gold.iter().any(|(g, _)| g == s))
            .ok_or_else(|| {
                format!(
                    "{ZUSATZ}: `{}` steht nicht (so oft) in {kapitel}, Zeile {}",
                    z.wortform, z.zeile
                )
            })?;
        gold.push((place, z.eintrag));
    }

    let keys = entry_index(x.entries);
    let mut taken: Vec<Range<usize>> = Vec::new();
    let mut missed = Vec::new();
    for u in x.uebersehen {
        let eintrag = keys.get(u.eintrag.as_str()).copied();
        if eintrag.is_none() && u.eintrag.contains('/') {
            return Err(format!(
                "{UEBERSEHEN}: unbekannter Eintrag `{}` in {kapitel}, Zeile {}",
                u.eintrag, u.zeile
            ));
        }
        let covered = |s: &Range<usize>| {
            gold.iter().any(|(g, e)| {
                g.start <= s.start && s.end <= g.end && eintrag.is_none_or(|x| x == *e)
            })
        };
        let free: Vec<Range<usize>> = stellen(x.band, file, u.zeile, &u.wortform)
            .into_iter()
            .filter(|s| !taken.contains(s))
            .collect();
        let place = free
            .iter()
            .find(|s| !covered(s))
            .or(free.first())
            .ok_or_else(|| {
                format!(
                    "{UEBERSEHEN}: `{}` steht nicht (so oft) in {kapitel}, Zeile {}",
                    u.wortform, u.zeile
                )
            })?;
        if !covered(place) {
            missed.push(u);
        }
        taken.push(place.clone());
    }
    Ok((gold.len(), missed))
}

/// Writes `auswertung.md`.
pub fn auswertung(x: &Eingaben) -> Result<String, String> {
    let erkennung = Erkennung::new(x.entries);
    let mut md = String::from("# Auswertung Erwähnungs-Erkennung\n\n");
    md.push_str("Enthält Wortformen aus dem Band. Bleibt außerhalb des Repos.\n\n## Text\n\n");
    let _ = writeln!(
        md,
        "- Dateien: {}, Wörter gezählt: {}, Wiki-Links: {}\n- Dateien mit Anmerkungen am Ende: {}, ausgeschlossene Zeilen: {}\n- Einträge: {}, Kandidaten: {}, Zusatz ohne Kandidat: {}",
        x.band.files.len(),
        x.band.tokens.len(),
        x.band.wiki_links,
        x.band.files_with_notes,
        x.band.excluded_lines,
        x.entries.len(),
        x.list.len(),
        x.zusatz.len()
    );

    md.push_str("\n## Stufen gesamt\n\n| Stufe | Treffer | Fehlalarme | Übersehen | Trefferquote | Genauigkeit |\n|---|---|---|---|---|---|\n");
    let mut results = Vec::new();
    for stufe in Stufe::ALL {
        let r = miss_stufe(
            x.band, x.entries, &erkennung, x.list, x.urteile, x.zusatz, stufe,
        )?;
        let _ = writeln!(md, "| {} | {} |", stufe.label(), r.gesamt.zeile());
        results.push((stufe, r));
    }

    md.push_str("\n## Stufen je Typ\n\n| Stufe | Typ | Treffer | Fehlalarme | Übersehen | Trefferquote | Genauigkeit |\n|---|---|---|---|---|---|---|\n");
    for (stufe, r) in &results {
        for kind in TYPEN {
            if let Some(z) = r.je_typ.get(kind.type_name()) {
                let _ = writeln!(
                    md,
                    "| {} | {} | {} |",
                    stufe.label(),
                    kind.type_name(),
                    z.zeile()
                );
            }
        }
    }

    md.push_str("\n## Fehlalarme nach Stelle und Wortform\n\nEin Fehlalarm ist eine falsche Zeile im Index: Nennt ein Treffer mehrere Einträge, zählt jeder nicht gemeinte einzeln.\n\n| Stufe | Fehlalarme | Stellen mit Fehlalarm |\n|---|---|---|\n");
    for (stufe, r) in &results {
        let _ = writeln!(
            md,
            "| {} | {} | {} |",
            stufe.label(),
            r.gesamt.fehlalarme,
            r.stellen_mit_fehlalarm
        );
    }
    for (stufe, r) in results.iter().filter(|(s, _)| *s >= Stufe::S2) {
        let _ = writeln!(md, "\nHäufigste Fehlalarme in {}:\n", stufe.label());
        for (form, n) in top(&r.fehlalarm_formen, 15) {
            let _ = writeln!(md, "- {form}: {n}");
        }
    }

    md.push_str("\n## Nur durch Zusammensetzung oder Ableitung (S3)\n\n");
    if let Some((_, r)) = results.iter().find(|(s, _)| *s == Stufe::S3) {
        let _ = writeln!(
            md,
            "- Treffer: {}, Fehlalarme: {}",
            r.zusammensetzung.treffer, r.zusammensetzung.fehlalarme
        );
    }

    md.push_str("\n## Mehrdeutige Treffer (mehrere Einträge)\n\n| Stufe | Treffer mit mehreren Einträgen | davon gemeinter dabei |\n|---|---|---|\n");
    for (stufe, r) in &results {
        let _ = writeln!(
            md,
            "| {} | {} | {} |",
            stufe.label(),
            r.mehrdeutig,
            r.mehrdeutig_richtig
        );
    }
    if let Some((_, r)) = results.iter().find(|(s, _)| *s == Stufe::S2) {
        md.push_str("\nHäufigste Formen in S2:\n\n");
        for (form, n) in top(&r.mehrdeutig_formen, 20) {
            let _ = writeln!(md, "- {form}: {n}");
        }
    }

    md.push_str("\n## Urteile je Art\n\n| Art | mit Eintrag | keine |\n|---|---|---|\n");
    for art in ARTEN {
        let with = x
            .urteile
            .iter()
            .filter(|u| u.art == art && u.eintrag.is_some())
            .count();
        let without = x
            .urteile
            .iter()
            .filter(|u| u.art == art && u.eintrag.is_none())
            .count();
        let _ = writeln!(md, "| {art} | {with} | {without} |");
    }

    for art in [
        "alltagswort",
        "anderer-eintrag",
        "zusammensetzung",
        "ableitung",
    ] {
        let mut forms: BTreeMap<String, usize> = BTreeMap::new();
        for (i, u) in x.urteile.iter().enumerate() {
            if u.art == art {
                let t = &x.list[i];
                let key = format!(
                    "{} → {} [{}]",
                    wortform(x.band, t).to_lowercase(),
                    u.eintrag.map_or("keine", |e| x.entries[e].key.as_str()),
                    entries_text(x.entries, t)
                );
                *forms.entry(key).or_default() += 1;
            }
        }
        let _ = writeln!(md, "\n### Häufigste Formen: {art}\n");
        for (form, n) in top(&forms, 25) {
            let _ = writeln!(md, "- {form}: {n}");
        }
    }

    md.push_str("\n## Gleiche Form in mehreren Einträgen\n\n");
    let mut same: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    for e in x.entries {
        for f in &e.forms {
            same.entry(f.join(" ")).or_default().push(&e.key);
        }
        for p in &e.parts {
            same.entry(p.clone()).or_default().push(&e.key);
        }
    }
    for (form, keys) in same.iter().filter(|(_, k)| k.len() > 1) {
        let _ = writeln!(md, "- {form}: {}", keys.join(", "));
    }

    md.push_str("\n## Stichprobe\n\n");
    if x.stichprobe.offen > 0 {
        let _ = writeln!(
            md,
            "**Vorläufig:** {} Urteile noch ohne Antwort. Zahlen zur Stichprobe und zum gelesenen Kapitel sind erst nach dem Abhaken gültig.\n",
            x.stichprobe.offen
        );
    }
    let nein: Vec<&str> = x
        .stichprobe
        .urteile
        .iter()
        .filter(|(_, ok)| !ok)
        .map(|(id, _)| id.as_str())
        .collect();
    let _ = writeln!(
        md,
        "- Urteile geprüft: {}, richtig: {}, falsch: {} ({})\n- Falsch: {}",
        x.stichprobe.urteile.len(),
        x.stichprobe.urteile.len() - nein.len(),
        nein.len(),
        pct(nein.len(), x.stichprobe.urteile.len()),
        if nein.is_empty() {
            "-".to_string()
        } else {
            nein.join(", ")
        }
    );

    md.push_str("\n## Gelesenes Kapitel\n\n");
    let (gold_in_chapter, missed) = gleiche_ab(x)?;
    let _ = writeln!(
        md,
        "- Kapitel: `{}`\n- Erwähnungen in der Vergleichsliste: {}\n- Vom Leser nachgetragen: {}, davon nicht in der Vergleichsliste: {}\n- Anteil, den die Vergleichsliste übersah: {}",
        x.stichprobe.kapitel,
        gold_in_chapter,
        x.uebersehen.len(),
        missed.len(),
        pct(missed.len(), gold_in_chapter + missed.len())
    );
    for u in &missed {
        let _ = writeln!(
            md,
            "  - {}:{} {} → {}",
            u.datei, u.zeile, u.wortform, u.eintrag
        );
    }

    md.push_str("\n## Häufigste großgeschriebene Wörter ohne Kandidat\n\n");
    for (w, n) in x.gross.iter().take(40) {
        let _ = writeln!(md, "- {w}: {n}");
    }
    Ok(md)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::add_chapter;

    fn setup(text: &str) -> (Band, Vec<Eintrag>) {
        let mut band = Band::default();
        band.files.push("01.md".to_string());
        add_chapter(&mut band, 0, text);
        let entries = vec![
            Eintrag::new(EntryKind::Figure, "otto-mahl", "Otto Mahl", &[]),
            Eintrag::new(EntryKind::Place, "mahl", "Mahl", &[]),
            Eintrag::new(EntryKind::Term, "kelle", "Kelle", &[]),
        ];
        (band, entries)
    }

    #[test]
    fn measurement_counts_hits_false_alarms_and_misses() {
        let (band, entries) = setup("Otto kam nach Mahl. Die Kelle lag da, die kelle auch.");
        let erkennung = Erkennung::new(&entries);
        let list = kandidaten(&band, &erkennung);
        let words: Vec<String> = list.iter().map(|t| wortform(&band, t)).collect();
        assert_eq!(words, ["Otto", "Mahl", "Kelle", "kelle"]);
        let urteile = vec![
            Urteil {
                eintrag: Some(0),
                art: "name".into(),
            },
            Urteil {
                eintrag: Some(1),
                art: "anderer-eintrag".into(),
            },
            Urteil {
                eintrag: None,
                art: "alltagswort".into(),
            },
            Urteil {
                eintrag: Some(2),
                art: "name".into(),
            },
        ];
        let s0 = miss_stufe(&band, &entries, &erkennung, &list, &urteile, &[], Stufe::S0)
            .expect("messen");
        // S0: Mahl (place) right, Kelle false alarm, Otto and kelle missed.
        assert_eq!(s0.gesamt.treffer, 1);
        assert_eq!(s0.gesamt.fehlalarme, 1);
        assert_eq!(s0.gesamt.uebersehen, 2);
        assert_eq!(s0.stellen_mit_fehlalarm, 1);
        assert_eq!(s0.fehlalarm_formen["kelle"], 1);
        let s2 = miss_stufe(&band, &entries, &erkennung, &list, &urteile, &[], Stufe::S2)
            .expect("messen");
        assert_eq!(s2.gesamt.treffer, 2);
        // Mahl also names the figure: a second, wrong line in the index.
        assert_eq!(s2.gesamt.fehlalarme, 2);
        assert_eq!(s2.je_typ["figur"].fehlalarme, 1);
        assert_eq!(s2.mehrdeutig, 1);
        assert_eq!(s2.mehrdeutig_richtig, 1);
        assert_eq!(s2.stellen_mit_fehlalarm, 2);
        assert_eq!(s2.fehlalarm_formen["mahl"], 1);
    }

    #[test]
    fn comparison_list_must_be_complete_and_known() {
        let (_, entries) = setup("");
        let text = format!("{KOPF_VERGLEICH}\nK00001\tort/mahl\tname\n");
        assert!(lies_vergleich(&text, &entries, 2).is_err());
        let bad = format!("{KOPF_VERGLEICH}\nK00001\tort/x\tname\n");
        assert!(lies_vergleich(&bad, &entries, 1).is_err());
        let ok = format!("{KOPF_VERGLEICH}\nK00001\tkeine\talltagswort\n");
        assert_eq!(
            lies_vergleich(&ok, &entries, 1).expect("lesen")[0].eintrag,
            None
        );
    }

    #[test]
    fn sample_is_reproducible_and_needs_answers() {
        let (band, entries) = setup("Otto kam nach Mahl. Die Kelle lag da.");
        let erkennung = Erkennung::new(&entries);
        let list = kandidaten(&band, &erkennung);
        let urteile = vec![
            Urteil {
                eintrag: None,
                art: "alltagswort".into()
            };
            list.len()
        ];
        let a = stichprobe(&band, &entries, &list, &urteile, 2, 7);
        let b = stichprobe(&band, &entries, &list, &urteile, 2, 7);
        assert_eq!(a.markdown, b.markdown);
        assert!(lies_stichprobe(&a.markdown, false).is_err());
        let vorlaeufig = lies_stichprobe(&a.markdown, true).expect("vorläufig");
        assert_eq!((vorlaeufig.urteile.len(), vorlaeufig.offen), (0, 2));
        let filled = a.markdown.replace("Stimmt: \n", "Stimmt: ja\n");
        let probe = lies_stichprobe(&filled, false).expect("lesen");
        assert_eq!(probe.kapitel, "01.md");
        assert_eq!((probe.urteile.len(), probe.offen), (2, 0));
    }

    #[test]
    fn candidate_list_must_match_text_and_almanac() {
        let (band, entries) = setup("Otto kam nach Mahl. Die Kelle lag da.");
        let list = kandidaten(&band, &Erkennung::new(&entries));
        let tsv = kandidaten_tsv(&band, &entries, &list);
        assert!(pruefe_kandidaten(&tsv, &band, &entries, &list).is_ok());
        // A new entry with the same name changes the possible entries, not the positions.
        let mut more = entries.clone();
        more.push(Eintrag::new(EntryKind::Group, "kelle", "Kelle", &[]));
        let list2 = kandidaten(&band, &Erkennung::new(&more));
        assert_eq!(list.len(), list2.len());
        assert!(pruefe_kandidaten(&tsv, &band, &more, &list2).is_err());
    }

    #[test]
    fn missed_mentions_must_name_the_chapter_and_a_word() {
        let kopf = format!("{KOPF_UEBERSEHEN}\n");
        let ok = format!("{kopf}01.md\t3\tOtto\tfigur/otto-mahl\n");
        assert_eq!(lies_uebersehen(&ok, "01.md").expect("lesen").len(), 1);
        let other = format!("{kopf}01\t3\tOtto\tfigur/otto-mahl\n");
        assert!(lies_uebersehen(&other, "01.md").is_err());
        let empty = format!("{kopf}01.md\t3\t\tfigur/otto-mahl\n");
        assert!(lies_uebersehen(&empty, "01.md").is_err());
    }

    fn urteil(eintrag: Option<usize>, art: &str) -> Urteil {
        Urteil {
            eintrag,
            art: art.into(),
        }
    }

    /// Rows of the reader that the comparison list misses, as (word form, entry), and
    /// the number of mentions in the list.
    fn abgleich(
        text: &str,
        urteile: &[Urteil],
        zusatz: &str,
        leser: &str,
    ) -> Result<(usize, Vec<(String, String)>), String> {
        let (band, entries) = setup(text);
        let list = kandidaten(&band, &Erkennung::new(&entries));
        assert_eq!(list.len(), urteile.len());
        let zusatz = lies_zusatz(&format!("{KOPF_ZUSATZ}\n{zusatz}"), &entries)?;
        let uebersehen = lies_uebersehen(&format!("{KOPF_UEBERSEHEN}\n{leser}"), "01.md")?;
        let stichprobe = Probe {
            kapitel: "01.md".into(),
            ..Probe::default()
        };
        let x = Eingaben {
            band: &band,
            entries: &entries,
            list: &list,
            urteile,
            zusatz: &zusatz,
            stichprobe: &stichprobe,
            uebersehen: &uebersehen,
            gross: &[],
        };
        let (gold, missed) = gleiche_ab(&x)?;
        let md = auswertung(&x)?;
        assert!(md.contains(&format!(
            "davon nicht in der Vergleichsliste: {}",
            missed.len()
        )));
        let rows = missed
            .iter()
            .map(|u| (u.wortform.clone(), u.eintrag.clone()))
            .collect();
        Ok((gold, rows))
    }

    #[test]
    fn second_mention_in_a_line_counts_as_missed() {
        let text = "Die Kelle lag neben der Kelle.";
        let row = "01.md\t1\tKelle\tbegriff/kelle\n";
        let one = [urteil(Some(2), "name"), urteil(None, "alltagswort")];
        let (gold, missed) = abgleich(text, &one, "", row).expect("abgleich");
        assert_eq!((gold, missed.len()), (1, 1));
        // Both in the list: the row of the reader is no new mention.
        let both = [urteil(Some(2), "name"), urteil(Some(2), "name")];
        let (gold, missed) = abgleich(text, &both, "", row).expect("abgleich");
        assert_eq!((gold, missed.len()), (2, 0));
        // More rows than places in the line.
        assert!(abgleich(text, &one, "", &row.repeat(3)).is_err());
    }

    #[test]
    fn word_inside_a_longer_word_is_not_the_mention() {
        let text = "Die Kellenhalle und eine Kelle.";
        let urteile = [urteil(Some(2), "zusammensetzung"), urteil(None, "name")];
        let row = "01.md\t1\tkelle\tbegriff/kelle\n";
        let (gold, missed) = abgleich(text, &urteile, "", row).expect("abgleich");
        assert_eq!((gold, missed.len()), (1, 1));
        assert!(abgleich("Halle.", &[], "", row).is_err());
    }

    #[test]
    fn missed_mention_compares_the_entry() {
        let text = "Dann kam Mahl.";
        let urteile = [urteil(Some(0), "name")];
        let place = abgleich(text, &urteile, "", "01.md\t1\tMahl\tort/mahl\n");
        assert_eq!(place.expect("abgleich").1.len(), 1);
        for same in ["figur/otto-mahl", "der Mann"] {
            let row = format!("01.md\t1\tMahl\t{same}\n");
            assert!(abgleich(text, &urteile, "", &row).expect("ok").1.is_empty());
        }
        assert!(abgleich(text, &urteile, "", "01.md\t1\tMahl\tort/mal\n").is_err());
    }

    #[test]
    fn part_of_a_longer_mention_and_extra_rows_are_known() {
        // The full name covers its last word; `Leute` stands in the extra list.
        let text = "Otto Mahl traf die Leute von dort.";
        let urteile = [urteil(Some(0), "name"), urteil(Some(0), "innen")];
        let zusatz = "01.md\t1\tLeute\tort/mahl\tname\n";
        let rows = "01.md\t1\tMahl\tfigur/otto-mahl\n01.md\t1\tLeute\tort/mahl\n";
        let (gold, missed) = abgleich(text, &urteile, zusatz, rows).expect("abgleich");
        assert_eq!((gold, missed.len()), (2, 0));
        let wrong = "01.md\t1\tFremde\tort/mahl\tname\n";
        assert!(abgleich(text, &urteile, wrong, "").is_err());
    }

    #[test]
    fn extra_list_needs_line_entry_and_known_kind() {
        let (_, entries) = setup("");
        let read = |row: &str| lies_zusatz(&format!("{KOPF_ZUSATZ}\n{row}\n"), &entries);
        let ok = read("01.md\t4\tMahler\tort/mahl\tableitung").expect("lesen");
        assert_eq!((ok[0].zeile, ok[0].eintrag), (4, 1));
        assert!(read("01.md\tvier\tMahler\tort/mahl\tableitung").is_err());
        assert!(read("01.md\t4\tMahler\tkeine\tableitung").is_err());
        assert!(read("01.md\t4\tMahler\tort/mahl\tsonst").is_err());
    }

    #[test]
    fn measurement_knows_inner_words_extra_rows_and_compounds() {
        // The first `Mahl` belongs to the longer mention, both are figure or place; the
        // compound counts from S3 on.
        let (band, entries) = setup("Otto von Mahl kam. Mahl ging. Die Kellenhalle.");
        let erkennung = Erkennung::new(&entries);
        let list = kandidaten(&band, &erkennung);
        let words: Vec<String> = list.iter().map(|t| wortform(&band, t)).collect();
        assert_eq!(words, ["Otto", "Mahl", "Mahl", "Kellenhalle"]);
        let urteile = [
            urteil(Some(0), "name"),
            urteil(Some(0), "innen"),
            urteil(Some(1), "name"),
            urteil(Some(2), "zusammensetzung"),
        ];
        let zusatz = lies_zusatz(
            &format!("{KOPF_ZUSATZ}\n01.md\t1\tHalle\tort/mahl\tname\n"),
            &entries,
        )
        .expect("lesen");
        let miss = |stufe| {
            miss_stufe(&band, &entries, &erkennung, &list, &urteile, &zusatz, stufe)
                .expect("messen")
        };
        let s2 = miss(Stufe::S2);
        // The inner word is no hit and no miss, the extra row is always missed.
        assert_eq!((s2.gesamt.treffer, s2.gesamt.uebersehen), (2, 2));
        assert_eq!(s2.zusammensetzung.treffer, 0);
        // It counts on both sides of the ambiguous matches.
        assert_eq!((s2.mehrdeutig, s2.mehrdeutig_richtig), (2, 2));
        let s3 = miss(Stufe::S3);
        assert_eq!((s3.gesamt.treffer, s3.gesamt.uebersehen), (3, 1));
        assert_eq!(s3.zusammensetzung.treffer, 1);
    }

    #[test]
    fn sample_leaves_out_words_inside_a_longer_mention() {
        let (band, entries) = setup("Otto Mahl kam.");
        let list = kandidaten(&band, &Erkennung::new(&entries));
        let urteile = [urteil(Some(0), "name"), urteil(Some(0), "innen")];
        let s = stichprobe(&band, &entries, &list, &urteile, 10, 7);
        assert!(s.markdown.contains("K00001"));
        assert!(!s.markdown.contains("K00002"));
    }
}
