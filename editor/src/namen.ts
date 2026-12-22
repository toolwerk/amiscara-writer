import { ChangeSet, type EditorState, type Extension, type Range, StateEffect, StateField } from "@codemirror/state";
import { Decoration, type DecorationSet, EditorView, hoverTooltip, type Tooltip } from "@codemirror/view";
import type { CursorName, KartenStand, NamenKarte, NamenMarke, NeueMarke } from "./protocol";

/**
 * Erkannte Namen im Text: Die Hülle erkennt sie in einer Tipp-Pause im Text, den die Fläche
 * mit `text` gemeldet hat, und schickt sie mit dessen `version` zurück (Nachricht `names`).
 * Bis dahin wurde vielleicht weitergetippt. Deshalb merkt sich die Fläche zu den zuletzt
 * gemeldeten Ständen, was sich seither geändert hat, und verschiebt die Marken darüber.
 * Beim Tippen wandern die Marken nur mit; eine Marke, in oder an der getippt wird, fällt
 * weg, bis die nächste Erkennung sie wieder bringt. Die Marken sind nur Klassen, der Text
 * ändert sich nie.
 *
 * Zu jeder Marke kommt das Datum der Szene, in der sie steht, als Text; die Karte zeigt dazu
 * Alter und Verlaufswerte des Eintrags zu diesem Datum. Beim Tippen wandert das Datum mit der
 * Marke, erst die nächste Erkennung bringt ein geändertes.
 *
 * Neue Namen, die der Almanach nicht kennt, kommen mit derselben Nachricht und stehen im
 * selben Set, gestrichelt. Steht der Cursor in einem, meldet die Fläche ihn der Hülle
 * (`cursorNew`); die bietet an, ihn als Entwurf anzulegen.
 */

/** So viele gemeldete Stände merkt sich die Fläche; ältere Antworten kommen zu spät. */
const STAENDE = 4;

/** Ein an die Hülle gemeldeter Text: seine Version und was sich seither geändert hat. */
type Stand = { version: number; changes: ChangeSet };

type Namen = {
  staende: readonly Stand[];
  marken: DecorationSet;
  karten: ReadonlyMap<string, NamenKarte>;
  /** Die Daten der Szenen als Text, auf die `KartenStand.datum` zeigt. */
  daten: readonly string[];
  /** Einträge und Datum der letzten Marke unter dem Cursor als Schlüssel, leer vor der ersten. */
  amCursor: string;
  /**
   * Anfang der letzten Marke unter dem Cursor, mit dem Text verschoben; -1 vor der ersten. Steht
   * der Cursor bei einer neuen Erkennung nicht in einer Marke, gilt die Marke hier, damit etwa ein
   * geändertes Datum ihrer Szene auch an der Karte der Hülle ankommt.
   */
  amCursorBei: number;
};

/** Ein neuer Name: wie ein Eintrag ihn hätte und als was er zuerst angeboten wird. */
type NeuerName = { name: string; art: NeueMarke["art"] };

/**
 * Daten einer Marke, an der Dekoration gemerkt. Ein neuer Name hat keine Einträge. `datum` ist
 * das Datum ihrer Szene als Text, nicht als Index, damit es auch nach der nächsten Nachricht stimmt.
 */
type MarkenDaten = {
  eintraege: readonly string[];
  sicher: boolean;
  stelle?: string;
  bestaetigt?: boolean;
  datum?: string;
  neu?: NeuerName;
};

/** Merkt sich den Text als gemeldet unter `version`; die Antwort der Hülle bezieht sich darauf. */
export const merkeStand = StateEffect.define<number>();

/** Die Namen, die die Hülle im Text der Version `version` erkannt hat. */
export const setzeNamen = StateEffect.define<{
  version: number;
  marken: readonly NamenMarke[];
  karten: readonly NamenKarte[];
  neue: readonly NeueMarke[];
  daten: readonly string[];
}>();

function dekoration(marke: NamenMarke, daten: readonly string[]): Decoration {
  const namen: MarkenDaten = { eintraege: marke.eintraege, sicher: marke.sicher };
  if (marke.stelle !== undefined) namen.stelle = marke.stelle;
  if (marke.bestaetigt) namen.bestaetigt = true;
  if (marke.datum !== undefined && marke.datum < daten.length) namen.datum = daten[marke.datum];
  return Decoration.mark({ class: marke.sicher ? "cm-name" : "cm-name cm-name-vorschlag", namen });
}

function neueDekoration(marke: NeueMarke): Decoration {
  const namen: MarkenDaten = { eintraege: [], sicher: false, neu: { name: marke.name, art: marke.art } };
  return Decoration.mark({ class: "cm-name cm-name-neu", namen });
}

/** Die Daten der Dekoration `deko`. */
function daten(deko: Decoration): MarkenDaten {
  return deko.spec.namen as MarkenDaten;
}

const schluesselVon = (daten: MarkenDaten) =>
  daten.neu
    ? `neu|${daten.neu.art}|${daten.neu.name}`
    : `${daten.sicher}|${daten.bestaetigt === true}|${daten.stelle ?? ""}|${daten.datum ?? ""}|${daten.eintraege.join("\n")}`;

const namenFeld = StateField.define<Namen>({
  create: () => ({ staende: [], marken: Decoration.none, karten: new Map(), daten: [], amCursor: "", amCursorBei: -1 }),
  update(namen, tr) {
    let { staende, marken, karten, daten, amCursor, amCursorBei } = namen;
    let neuErkannt = false;
    if (tr.docChanged) {
      if (amCursorBei >= 0) amCursorBei = tr.changes.mapPos(amCursorBei, 1);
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
      // Fiel die zuletzt gemeldete Marke durch Tippen weg, gibt es nichts mehr erneut zu melden.
      if (amCursorBei >= 0 && markeIn(marken, amCursorBei)?.von !== amCursorBei) amCursorBei = -1;
    }
    for (const effect of tr.effects) {
      if (effect.is(merkeStand)) {
        const neu = { version: effect.value, changes: ChangeSet.empty(tr.state.doc.length) };
        staende = [...staende.filter((s) => s.version !== effect.value), neu].slice(-STAENDE);
      } else if (effect.is(setzeNamen)) {
        const stand = staende.find((s) => s.version === effect.value.version);
        // Zu einem Text, den die Fläche nicht mehr kennt: verworfen.
        if (!stand) continue;
        daten = effect.value.daten;
        marken = markenAus(effect.value.marken, effect.value.neue, daten, stand.changes, tr.state.doc.length);
        karten = new Map(effect.value.karten.map((karte) => [karte.schluessel, karte]));
        // Ältere Antworten sind damit überholt; derselbe Stand darf erneut kommen.
        staende = staende.filter((s) => s.version >= stand.version);
        neuErkannt = true;
      }
    }
    if (tr.selection || tr.docChanged || marken !== namen.marken) {
      const marke = markeIn(marken, tr.state.selection.main.head);
      if (marke) {
        amCursor = schluesselVon(marke.daten);
        amCursorBei = marke.von;
      } else if (neuErkannt && amCursorBei >= 0) {
        // Ohne Marke unter dem Cursor bleibt die letzte stehen, mit dem, was die Erkennung jetzt zu ihr sagt.
        const zuletzt = markeIn(marken, amCursorBei);
        if (zuletzt) amCursor = schluesselVon(zuletzt.daten);
      }
    }
    return { staende, marken, karten, daten, amCursor, amCursorBei };
  },
  provide: (feld) => EditorView.decorations.from(feld, (namen) => namen.marken),
});

/**
 * Die bekannten und die neuen Marken, nach `von` gemischt und über `changes` in den heutigen
 * Text verschoben; berührte entfallen, ebenso eine, die eine vorige überlappt.
 */
function markenAus(
  liste: readonly NamenMarke[],
  neue: readonly NeueMarke[],
  daten: readonly string[],
  changes: ChangeSet,
  laenge: number,
): DecorationSet {
  const ranges: Range<Decoration>[] = [];
  const alteLaenge = changes.length;
  let vorher = -1;
  let i = 0;
  let j = 0;
  while (i < liste.length || j < neue.length) {
    const bekannt = i < liste.length && (j >= neue.length || liste[i].von <= neue[j].von);
    const marke = bekannt ? liste[i++] : neue[j++];
    // Nur sortierte Marken ohne Überlappung im Text, zu dem sie kamen.
    if (marke.von < vorher || marke.bis > alteLaenge) continue;
    vorher = marke.bis;
    if (!changes.empty && changes.touchesRange(marke.von, marke.bis)) continue;
    const von = changes.mapPos(marke.von, 1);
    const bis = changes.mapPos(marke.bis, -1);
    if (von >= bis || bis > laenge) continue;
    const deko = bekannt ? dekoration(marke as NamenMarke, daten) : neueDekoration(marke as NeueMarke);
    ranges.push(deko.range(von, bis));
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

/** Kürzel, mit denen die Hülle einen neuen Name anlegt (Menü Bearbeiten). */
const KUERZEL_FIGUR = "⌃⌘N";
const KUERZEL_ORT = "⌃⌥⌘N";

/** Der Hinweis zu einem neuen Namen als DOM, nur mit `textContent`. */
function neuDom(neu: NeuerName): HTMLElement {
  const huelle = document.createElement("div");
  huelle.className = "cm-namenkarte cm-namenkarte-neu";
  const kopf = document.createElement("div");
  kopf.className = "cm-namenkarte-kopf";
  const art = document.createElement("span");
  art.className = "cm-namenkarte-art";
  art.textContent = "Neuer Name";
  const name = document.createElement("strong");
  name.textContent = neu.name;
  kopf.append(art, name);
  const kuerzel = document.createElement("div");
  kuerzel.className = "cm-namenkarte-kuerzel";
  kuerzel.textContent = `${KUERZEL_FIGUR} Figur, ${KUERZEL_ORT} Ort anlegen`;
  huelle.append(kopf, kuerzel);
  return huelle;
}

/** Der Stand von `karte` am Datum `datum` (Text), mit `liste` als den Daten der Nachricht. */
function standAm(karte: NamenKarte, datum: string | undefined, liste: readonly string[]): KartenStand | undefined {
  if (datum === undefined) return undefined;
  return karte.staende?.find((stand) => liste[stand.datum] === datum);
}

/** „Stand am …“, das Alter und die Werte zum Datum als DOM, nur mit `textContent`. */
function standDom(datum: string, stand: KartenStand): HTMLElement {
  const teil = document.createElement("div");
  teil.className = "cm-namenkarte-stand";
  const kopf = document.createElement("div");
  kopf.className = "cm-namenkarte-datum";
  kopf.textContent = `Stand am ${datum}`;
  teil.append(kopf);
  if (stand.alter) {
    const alter = document.createElement("div");
    alter.className = "cm-namenkarte-alter";
    alter.textContent = stand.alter;
    teil.append(alter);
  }
  if (stand.werte.length > 0) {
    const liste = document.createElement("dl");
    for (const wert of stand.werte) {
      const label = document.createElement("dt");
      label.textContent = wert.aussage;
      const inhalt = document.createElement("dd");
      inhalt.textContent = wert.unsicher ? `${wert.wert} (unsicher)` : wert.wert;
      liste.append(label, inhalt);
    }
    teil.append(liste);
  }
  return teil;
}

/**
 * Die Karteikarten zu einer Marke als DOM, nur mit `textContent`; zu einem neuen Namen der
 * Hinweis mit den Kürzeln. `null` ohne bekannte Karte. Mit `liste`, den Daten der Nachricht,
 * zeigt jede Karte ihren Stand am Datum der Marke, wenn sie dort einen hat.
 */
export function karteDom(
  daten: MarkenDaten,
  karten: ReadonlyMap<string, NamenKarte>,
  liste: readonly string[] = [],
): HTMLElement | null {
  if (daten.neu) return neuDom(daten.neu);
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
    const stand = standAm(karte, daten.datum, liste);
    if (stand && daten.datum !== undefined) teil.append(standDom(daten.datum, stand));
    if (karte.zeilen.length > 0) {
      const felder = document.createElement("dl");
      for (const zeile of karte.zeilen) {
        const label = document.createElement("dt");
        label.textContent = zeile.label;
        const wert = document.createElement("dd");
        wert.textContent = zeile.wert;
        felder.append(label, wert);
      }
      teil.append(felder);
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
  const feld = view.state.field(namenFeld);
  const dom = karteDom(marke.daten, feld.karten, feld.daten);
  if (!dom) return null;
  return { pos: marke.von, end: marke.bis, above: true, create: () => ({ dom }) };
});

/**
 * Markierung der erkannten Namen mit Karteikarte beim Darüberfahren. `melde` bekommt die
 * Einträge und das Datum der Marke unter dem Cursor, sobald es andere sind als zuletzt gemeldet, `meldeNeu`
 * ebenso einen neuen Namen; ohne Marke unter dem Cursor bleibt es still, die Karte der Hülle
 * bleibt dann stehen. Sagt eine neue Erkennung zur zuletzt gemeldeten Marke etwas anderes, etwa
 * ein geändertes Datum ihrer Szene, meldet die Fläche sie erneut, auch wenn der Cursor woanders steht. Ein neuer Text (`load`) beginnt ohne gemeldete Marke.
 */
export function namen(
  melde: (eintraege: readonly string[], sicher: boolean, stelle: CursorName) => void,
  meldeNeu: (name: string, art: NeueMarke["art"]) => void = () => {},
): Extension {
  return [
    namenFeld,
    karteImHover,
    EditorView.updateListener.of((update) => {
      const vorher = update.startState.field(namenFeld).amCursor;
      const jetzt = update.state.field(namenFeld);
      if (jetzt.amCursor === vorher || jetzt.amCursor === "") return;
      const marke =
        markeIn(jetzt.marken, update.state.selection.main.head) ??
        (jetzt.amCursorBei >= 0 ? markeIn(jetzt.marken, jetzt.amCursorBei) : null);
      if (!marke) return;
      if (marke.daten.neu) meldeNeu(marke.daten.neu.name, marke.daten.neu.art);
      else {
        const stelle: CursorName = {};
        if (marke.daten.stelle !== undefined) stelle.stelle = marke.daten.stelle;
        if (marke.daten.bestaetigt) stelle.bestaetigt = true;
        if (marke.daten.datum !== undefined) stelle.datum = marke.daten.datum;
        melde(marke.daten.eintraege, marke.daten.sicher, stelle);
      }
    }),
  ];
}

/** So lang darf ein Name höchstens sein, den die Fläche als Auswahl nennt, in Zeichen. */
export const MAX_NAME_AM_CURSOR = 120;

/** Was außen an einer Auswahl nicht zum Namen gehört: Leerraum, Anführungs- und Satzzeichen. */
const RAND = /^[\s"'„“”‚‘’»«›‹.,;:!?()[\]{}*_…-]+|[\s"'„“”‚‘’»«›‹.,;:!?()[\]{}*_…-]+$/gu;

/**
 * Der Name am Cursor, für das Anlegen mit einem Tastendruck: die Auswahl ohne Absatzwechsel,
 * mit einfachem Leerraum und außen ohne Anführungs- und Satzzeichen (1 bis
 * `MAX_NAME_AM_CURSOR` Zeichen); ohne Auswahl der neue Name, in oder an dem der Cursor
 * steht; sonst `null`.
 */
export function nameAmCursor(state: EditorState): string | null {
  const { from, to, head } = state.selection.main;
  if (from < to) {
    const text = state.sliceDoc(from, to);
    if (/\n[^\S\n]*\n/.test(text)) return null;
    const name = text.replace(/\s+/gu, " ").replace(RAND, "");
    const zeichen = [...name].length;
    return zeichen >= 1 && zeichen <= MAX_NAME_AM_CURSOR ? name : null;
  }
  const marke = markeIn(state.field(namenFeld).marken, head);
  return marke?.daten.neu?.name ?? null;
}

/** Alle Marken in der Reihenfolge des Textes (für Tests). */
export function markenIn(
  state: EditorState,
): ({ von: number; bis: number } & MarkenDaten)[] {
  const liste: ({ von: number; bis: number } & MarkenDaten)[] = [];
  state.field(namenFeld).marken.between(0, state.doc.length, (von, bis, deko) => {
    liste.push({ von, bis, ...daten(deko) });
  });
  return liste;
}
