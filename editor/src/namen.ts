import { ChangeSet, type EditorState, type Extension, type Range, StateEffect, StateField } from "@codemirror/state";
import { Decoration, type DecorationSet, EditorView, hoverTooltip, type Tooltip } from "@codemirror/view";
import type { NamenKarte, NamenMarke } from "./protocol";

/**
 * Erkannte Namen im Text: Die Hülle erkennt sie in einer Tipp-Pause im Text, den die Fläche
 * mit `text` gemeldet hat, und schickt sie mit dessen `version` zurück (Nachricht `names`).
 * Bis dahin wurde vielleicht weitergetippt. Deshalb merkt sich die Fläche zu den zuletzt
 * gemeldeten Ständen, was sich seither geändert hat, und verschiebt die Marken darüber.
 * Beim Tippen wandern die Marken nur mit; eine Marke, in oder an der getippt wird, fällt
 * weg, bis die nächste Erkennung sie wieder bringt. Die Marken sind nur Klassen, der Text
 * ändert sich nie.
 */

/** So viele gemeldete Stände merkt sich die Fläche; ältere Antworten kommen zu spät. */
const STAENDE = 4;

/** Ein an die Hülle gemeldeter Text: seine Version und was sich seither geändert hat. */
type Stand = { version: number; changes: ChangeSet };

type Namen = {
  staende: readonly Stand[];
  marken: DecorationSet;
  karten: ReadonlyMap<string, NamenKarte>;
  /** Die Einträge der letzten Marke unter dem Cursor als Schlüssel, leer vor der ersten. */
  amCursor: string;
};

/** Daten einer Marke, an der Dekoration gemerkt. */
type MarkenDaten = { eintraege: readonly string[]; sicher: boolean };

/** Merkt sich den Text als gemeldet unter `version`; die Antwort der Hülle bezieht sich darauf. */
export const merkeStand = StateEffect.define<number>();

/** Die Namen, die die Hülle im Text der Version `version` erkannt hat. */
export const setzeNamen = StateEffect.define<{ version: number; marken: readonly NamenMarke[]; karten: readonly NamenKarte[] }>();

function dekoration(marke: NamenMarke): Decoration {
  const namen: MarkenDaten = { eintraege: marke.eintraege, sicher: marke.sicher };
  return Decoration.mark({ class: marke.sicher ? "cm-name" : "cm-name cm-name-vorschlag", namen });
}

/** Die Daten der Dekoration `deko`. */
function daten(deko: Decoration): MarkenDaten {
  return deko.spec.namen as MarkenDaten;
}

const schluesselVon = (daten: MarkenDaten) => `${daten.sicher}|${daten.eintraege.join("\n")}`;

const namenFeld = StateField.define<Namen>({
  create: () => ({ staende: [], marken: Decoration.none, karten: new Map(), amCursor: "" }),
  update(namen, tr) {
    let { staende, marken, karten, amCursor } = namen;
    if (tr.docChanged) {
      staende = staende.map((stand) => ({ version: stand.version, changes: stand.changes.compose(tr.changes) }));
      marken = marken.map(tr.changes);
      // Wo getippt wurde, stimmt der Name nicht mehr, auch direkt davor oder dahinter.
      tr.changes.iterChangedRanges((_vonA, _bisA, von, bis) => {
        marken = marken.update({
          filter: (anfang, ende) => ende < von || anfang > bis,
          filterFrom: von,
          filterTo: bis,
        });
      });
    }
    for (const effect of tr.effects) {
      if (effect.is(merkeStand)) {
        const neu = { version: effect.value, changes: ChangeSet.empty(tr.state.doc.length) };
        staende = [...staende.filter((s) => s.version !== effect.value), neu].slice(-STAENDE);
      } else if (effect.is(setzeNamen)) {
        const stand = staende.find((s) => s.version === effect.value.version);
        // Zu einem Text, den die Fläche nicht mehr kennt: verworfen.
        if (!stand) continue;
        marken = markenAus(effect.value.marken, stand.changes, tr.state.doc.length);
        karten = new Map(effect.value.karten.map((karte) => [karte.schluessel, karte]));
        // Ältere Antworten sind damit überholt; derselbe Stand darf erneut kommen.
        staende = staende.filter((s) => s.version >= stand.version);
      }
    }
    if (tr.selection || tr.docChanged || marken !== namen.marken) {
      const marke = markeIn(marken, tr.state.selection.main.head);
      // Ohne Marke unter dem Cursor bleibt die letzte stehen.
      if (marke) amCursor = schluesselVon(marke.daten);
    }
    return { staende, marken, karten, amCursor };
  },
  provide: (feld) => EditorView.decorations.from(feld, (namen) => namen.marken),
});

/** Die Marken, über `changes` in den heutigen Text verschoben; berührte entfallen. */
function markenAus(liste: readonly NamenMarke[], changes: ChangeSet, laenge: number): DecorationSet {
  const ranges: Range<Decoration>[] = [];
  const alteLaenge = changes.length;
  let vorher = -1;
  for (const marke of liste) {
    // Nur sortierte Marken ohne Überlappung im Text, zu dem sie kamen.
    if (marke.von < vorher || marke.bis > alteLaenge) continue;
    vorher = marke.bis;
    if (!changes.empty && changes.touchesRange(marke.von, marke.bis)) continue;
    const von = changes.mapPos(marke.von, 1);
    const bis = changes.mapPos(marke.bis, -1);
    if (von >= bis || bis > laenge) continue;
    ranges.push(dekoration(marke).range(von, bis));
  }
  return Decoration.set(ranges);
}

type Gefunden = { von: number; bis: number; daten: MarkenDaten };

/** Die Marke, in oder an der `pos` steht, mit ihren Grenzen; `null` ohne. */
function markeIn(marken: DecorationSet, pos: number): Gefunden | null {
  let gefunden: Gefunden | null = null;
  marken.between(pos, pos, (von, bis, deko) => {
    gefunden = { von, bis, daten: daten(deko) };
    return false;
  });
  return gefunden;
}

/** Die Karteikarten zu einer Marke als DOM, nur mit `textContent`; `null` ohne bekannte Karte. */
export function karteDom(daten: MarkenDaten, karten: ReadonlyMap<string, NamenKarte>): HTMLElement | null {
  const bekannte = daten.eintraege.map((s) => karten.get(s)).filter((k): k is NamenKarte => k !== undefined);
  if (bekannte.length === 0) return null;
  const huelle = document.createElement("div");
  huelle.className = "cm-namenkarte";
  if (!daten.sicher) {
    const hinweis = document.createElement("div");
    hinweis.className = "cm-namenkarte-vorschlag";
    hinweis.textContent =
      bekannte.length > 1 ? `Vorschlag: ${bekannte.length} mögliche Einträge` : "Vorschlag";
    huelle.append(hinweis);
  }
  for (const karte of bekannte) {
    const teil = document.createElement("section");
    teil.className = "cm-namenkarte-eintrag";
    const kopf = document.createElement("div");
    kopf.className = "cm-namenkarte-kopf";
    const name = document.createElement("strong");
    name.textContent = karte.name;
    const art = document.createElement("span");
    art.className = "cm-namenkarte-art";
    art.textContent = karte.art;
    kopf.append(name, art);
    teil.append(kopf);
    if (karte.entwurf) {
      const entwurf = document.createElement("div");
      entwurf.className = "cm-namenkarte-entwurf";
      entwurf.textContent = "Entwurf";
      teil.append(entwurf);
    }
    if (karte.zeilen.length > 0) {
      const liste = document.createElement("dl");
      for (const zeile of karte.zeilen) {
        const label = document.createElement("dt");
        label.textContent = zeile.label;
        const wert = document.createElement("dd");
        wert.textContent = zeile.wert;
        liste.append(label, wert);
      }
      teil.append(liste);
    }
    if (karte.text) {
      const text = document.createElement("p");
      text.textContent = karte.text;
      teil.append(text);
    }
    huelle.append(teil);
  }
  return huelle;
}

const karteImHover = hoverTooltip((view, pos): Tooltip | null => {
  const marke = markeIn(view.state.field(namenFeld).marken, pos);
  if (!marke) return null;
  const dom = karteDom(marke.daten, view.state.field(namenFeld).karten);
  if (!dom) return null;
  return { pos: marke.von, end: marke.bis, above: true, create: () => ({ dom }) };
});

/**
 * Markierung der erkannten Namen mit Karteikarte beim Darüberfahren. `melde` bekommt die
 * Einträge der Marke unter dem Cursor, sobald es andere sind als zuletzt gemeldet; ohne
 * Marke unter dem Cursor bleibt es still, die Karte der Hülle bleibt dann stehen. Ein neuer
 * Text (`load`) beginnt ohne gemeldete Marke.
 */
export function namen(melde: (eintraege: readonly string[], sicher: boolean) => void): Extension {
  return [
    namenFeld,
    karteImHover,
    EditorView.updateListener.of((update) => {
      const vorher = update.startState.field(namenFeld).amCursor;
      const jetzt = update.state.field(namenFeld);
      if (jetzt.amCursor === vorher || jetzt.amCursor === "") return;
      const marke = markeIn(jetzt.marken, update.state.selection.main.head);
      if (marke) melde(marke.daten.eintraege, marke.daten.sicher);
    }),
  ];
}

/** Alle Marken in der Reihenfolge des Textes (für Tests). */
export function markenIn(state: EditorState): { von: number; bis: number; eintraege: readonly string[]; sicher: boolean }[] {
  const liste: { von: number; bis: number; eintraege: readonly string[]; sicher: boolean }[] = [];
  state.field(namenFeld).marken.between(0, state.doc.length, (von, bis, deko) => {
    liste.push({ von, bis, ...daten(deko) });
  });
  return liste;
}
