/** Version der Brücke zwischen Editor-Fläche und Hülle. */
export const PROTOCOL_VERSION = 9;

/** Zulässige Werte der Typografie-Regeln einer Reihe. */
export const ANFUEHRUNGSZEICHEN = ["aus", "deutsch", "franzoesisch", "schweizerisch"] as const;
export const GEDANKENSTRICH = ["aus", "halbgeviert", "geviert"] as const;

/** Wie getippte Anführungszeichen, Apostrophe und Striche umgewandelt werden. */
export type Typografie = {
  anfuehrungszeichen: (typeof ANFUEHRUNGSZEICHEN)[number];
  gedankenstrich: (typeof GEDANKENSTRICH)[number];
};

/** Standard, solange die Reihe nichts festlegt: Es wird nichts umgewandelt. */
export const TYPOGRAFIE_AUS: Typografie = Object.freeze({ anfuehrungszeichen: "aus", gedankenstrich: "aus" });

/** Stufen des Fokusmodus: was um den Cursor hervorgehoben bleibt. */
export const FOKUS = ["aus", "absatz", "satz"] as const;

/** Schreibmodi: Sie ändern nur die Darstellung, nie den Text. */
export type Schreibmodus = {
  /** Nimmt alles außer dem Absatz oder Satz mit dem Cursor zurück. */
  fokus: (typeof FOKUS)[number];
  /** Hält die Zeile mit dem Cursor in der Mitte des Fensters. */
  schreibmaschine: boolean;
};

/** Standard, solange die Hülle nichts festlegt: beide Modi aus. */
export const SCHREIBMODUS_AUS: Schreibmodus = Object.freeze({ fokus: "aus", schreibmaschine: false });

/** Ein Fund einer Prüfung an einer Zeile des Textes. */
export type Fund = {
  /** Zeile ab 1 im ganzen Text, samt Front Matter. */
  zeile: number;
  /** Was gefunden wurde; erscheint als Hinweis an der Zeile. */
  text: string;
  /** Die Fläche merkt sich die Stelle, zeichnet die Zeile aber nicht aus (erledigter Fund). */
  verborgen?: boolean;
};

/** Mehr Funde nimmt die Fläche in einer Nachricht nicht an. */
export const MAX_FUNDE = 1000;

/** So lang darf die Stelle einer Marke höchstens sein, in UTF-16-Einheiten. */
export const MAX_STELLE = 1000;

/** Eine Stelle im Text, die einen Eintrag des Almanachs nennt. */
export type NamenMarke = {
  /** Anfang in UTF-16-Einheiten des Textes, zu dem die Nachricht gehört. */
  von: number;
  /** Ende in UTF-16-Einheiten, ausschließlich. */
  bis: number;
  /** Schlüssel `<art>:<id>` der Einträge, die gemeint sein können, mindestens einer. */
  eintraege: string[];
  /** Genau ein Eintrag ist gemeint; sonst ein Vorschlag. */
  sicher: boolean;
  /**
   * Die Stelle, wie die Entscheidungen des Autors sie wiedererkennen, an einem Vorschlag und an
   * einer bestätigten Stelle; die Fläche gibt sie nur mit `cursorNames` zurück.
   */
  stelle?: string;
  /** Der Autor hat den Eintrag dieser Stelle bestätigt. */
  bestaetigt?: boolean;
  /** Index in `daten` der Nachricht: das Datum der Szene, in der die Marke steht; fehlt ohne lesbares Datum. */
  datum?: number;
};

/** Ein Wert aus dem Verlauf eines Eintrags, der zum Datum gilt. */
export type KartenWert = {
  aussage: string;
  wert: string;
  /** Der Wert gilt zum Datum vielleicht noch nicht oder nicht mehr. */
  unsicher?: boolean;
};

/** Was die Karteikarte eines Eintrags zu einem Datum zeigt. */
export type KartenStand = {
  /** Index in `daten` der Nachricht. */
  datum: number;
  /** Das Alter einer Figur als ganze Zeile, etwa „Alter 31“ oder „verstorben“. */
  alter?: string;
  werte: KartenWert[];
};

/**
 * Was die Fläche zu einer bekannten Marke unter dem Cursor außer den Einträgen meldet: die Stelle
 * und das Datum ihrer Szene als Text (nicht als Index, der nur je Nachricht gilt).
 */
export type CursorName = Pick<NamenMarke, "stelle" | "bestaetigt"> & { datum?: string };

/** Eine Zeile einer Karteikarte: ein ausgefülltes Feld des Eintrags. */
export type KartenZeile = { label: string; wert: string };

/** Was die Karteikarte eines Eintrags zeigt. */
export type NamenKarte = {
  /** `<art>:<id>`, wie in `NamenMarke.eintraege`. */
  schluessel: string;
  name: string;
  /** Typ des Eintrags für den Autor, etwa „Figur“. */
  art: string;
  /** Der Eintrag ist ein Entwurf. */
  entwurf?: boolean;
  zeilen: KartenZeile[];
  /** Anfang des Freitexts. */
  text?: string;
  /** Was die Karte zu den Daten zeigt, an denen der Eintrag eine Marke hat. */
  staende?: KartenStand[];
};

/** Mehr Marken, Karten, Daten und Stände nimmt die Fläche in einer Nachricht nicht an. */
export const MAX_NAMEN = 20000;

/** Arten, als die ein neuer Name zuerst angeboten wird. */
export const NEUE_ARTEN = ["figure", "place"] as const;

/** So lang darf der Name einer neuen Marke höchstens sein, in Zeichen. */
export const MAX_NEUER_NAME = 200;

/** Ein Name im Text, den der Almanach noch nicht kennt. */
export type NeueMarke = {
  /** Anfang in UTF-16-Einheiten des Textes, zu dem die Nachricht gehört. */
  von: number;
  /** Ende in UTF-16-Einheiten, ausschließlich. */
  bis: number;
  /** Der Name, wie ein Eintrag ihn hätte. */
  name: string;
  /** Als was er zuerst angeboten wird: Figur oder Ort. */
  art: (typeof NEUE_ARTEN)[number];
};

/** Nachrichten der Hülle an die Editor-Fläche. */
export type HostMessage =
  /** Neuer Text mit leerem Verlauf. `cursor`: Stelle in UTF-16-Einheiten (Standard: Anfang). */
  | { type: "load"; text: string; cursor?: number }
  /** Setzt den Cursor an `cursor` (UTF-16-Einheiten) und rollt die Zeile nach oben; der Text bleibt. */
  | { type: "select"; cursor: number }
  /** Ersetzt den Text, nur wenn `version` noch die aktuelle ist. */
  | { type: "replace"; text: string; version: number }
  | { type: "getText" }
  | { type: "focus" }
  /**
   * Markiert die Zeilen mit Funden; der Text bleibt. Ohne `behalten` ersetzt die Liste die
   * bisherigen Funde, jeder steht an seiner Zeile. Mit `behalten: true` bleiben die Stellen,
   * wie sie seither gewandert sind: Von den bisherigen Funden bleibt, was die Liste mit
   * gleicher Zeile und gleichem Text nennt, mit deren `verborgen`.
   */
  | { type: "findings"; funde: Fund[]; behalten?: boolean }
  /** Setzt den Cursor an den Anfang der Zeile `zeile` (ab 1) und rollt sie nach oben; der Text bleibt. */
  | { type: "selectLine"; zeile: number }
  /**
   * Einstellungen der Reihe. Vorhandene Felder ersetzen den bisherigen Stand, fehlende bleiben.
   * `schreibgeschuetzt`: Der Text lässt sich lesen, durchsuchen und kopieren, aber nicht ändern.
   * `schreibmodus`: Fokus und Schreibmaschine, auch hier bleiben fehlende Felder.
   */
  | { type: "settings"; typografie?: Partial<Typografie>; schreibgeschuetzt?: boolean; schreibmodus?: Partial<Schreibmodus> }
  /**
   * Erkannte Namen im Text der Version `version` (aus `text` oder 0 nach `load`), dazu die
   * neuen Namen, die der Almanach nicht kennt. Ersetzt die bisherigen Marken; seither
   * getippte Änderungen verschieben sie, berührte entfallen. `daten` sind die Daten der
   * Szenen als Text, auf die `NamenMarke.datum` und `KartenStand.datum` zeigen; ohne gibt es
   * keine Stände.
   */
  | { type: "names"; version: number; marken: NamenMarke[]; karten: NamenKarte[]; neue: NeueMarke[]; daten?: string[] }
  /** Fragt nach dem Namen am Cursor; die Antwort ist `nameAtCursor` mit derselben `anfrage`. */
  | { type: "askName"; anfrage: number };

/** Nachrichten der Editor-Fläche an die Hülle. */
export type EditorMessage =
  | { type: "ready"; protocol: number }
  | { type: "changed"; version: number }
  /** `cursor` ist der Kopf, `anchor` der Anker der Hauptauswahl, in UTF-16-Einheiten. */
  | { type: "text"; version: number; text: string; cursor: number; anchor: number }
  | { type: "error"; message: string }
  /**
   * Der Cursor steht in oder an einem erkannten Namen mit anderen Einträgen oder in einer Szene
   * mit anderem Datum als zuletzt gemeldet. `datum` ist das Datum der Szene als Text, wie in
   * `daten`; fehlt ohne lesbares Datum.
   */
  | { type: "cursorNames"; eintraege: string[]; sicher: boolean; stelle?: string; bestaetigt?: boolean; datum?: string }
  /** Der Cursor steht in oder an einem neuen Namen, einem anderen als zuletzt gemeldet. */
  | { type: "cursorNew"; name: string; art: NeueMarke["art"] }
  /**
   * Antwort auf `askName`: die Auswahl als Name (ohne Absatzwechsel, Leerraum einfach, außen
   * ohne Anführungs- und Satzzeichen), ohne Auswahl der neue Name am Cursor, sonst `null`.
   */
  | { type: "nameAtCursor"; anfrage: number; name: string | null };

export type ParseResult = { message: HostMessage } | { error: string };

/** Liest eine Nachricht der Hülle (Objekt oder JSON-String). Wirft nie. */
export function parseHostMessage(raw: unknown): ParseResult {
  let value = raw;
  if (typeof raw === "string") {
    try {
      value = JSON.parse(raw);
    } catch {
      return { error: "Nachricht ist kein gültiges JSON" };
    }
  }
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    return { error: "Nachricht ist kein Objekt" };
  }
  const {
    type,
    text,
    cursor,
    version,
    typografie,
    schreibgeschuetzt,
    schreibmodus,
    funde,
    zeile,
    behalten,
    marken,
    karten,
    neue,
    daten,
    anfrage,
  } = value as Record<string, unknown>;
  if (typeof type !== "string") {
    return { error: "Nachricht braucht das Feld type als String" };
  }
  switch (type) {
    case "load":
      if (typeof text !== "string") {
        return { error: "load braucht das Feld text als String" };
      }
      if (cursor === undefined) return { message: { type, text } };
      if (!isInteger(cursor)) {
        return { error: "load braucht cursor als ganze Zahl" };
      }
      return { message: { type, text, cursor } };
    case "select":
      if (!isInteger(cursor)) {
        return { error: "select braucht cursor als ganze Zahl" };
      }
      return { message: { type, cursor } };
    case "replace":
      if (typeof text !== "string") {
        return { error: "replace braucht das Feld text als String" };
      }
      if (!isInteger(version)) {
        return { error: "replace braucht version als ganze Zahl" };
      }
      return { message: { type, text, version } };
    case "getText":
    case "focus":
      return { message: { type } };
    case "findings": {
      const parsed = parseFunde(funde);
      if ("error" in parsed) return parsed;
      if (behalten === undefined) return { message: { type, funde: parsed.funde } };
      if (typeof behalten !== "boolean") {
        return { error: "findings braucht behalten als Boolean" };
      }
      return { message: { type, funde: parsed.funde, behalten } };
    }
    case "selectLine":
      if (!isInteger(zeile)) {
        return { error: "selectLine braucht zeile als ganze Zahl" };
      }
      return { message: { type, zeile } };
    case "settings": {
      const message: Extract<HostMessage, { type: "settings" }> = { type };
      if (typografie !== undefined) {
        const parsed = parseTypografie(typografie);
        if ("error" in parsed) return parsed;
        message.typografie = parsed.typografie;
      }
      if (schreibgeschuetzt !== undefined) {
        if (typeof schreibgeschuetzt !== "boolean") {
          return { error: "settings braucht schreibgeschuetzt als Boolean" };
        }
        message.schreibgeschuetzt = schreibgeschuetzt;
      }
      if (schreibmodus !== undefined) {
        const parsed = parseSchreibmodus(schreibmodus);
        if ("error" in parsed) return parsed;
        message.schreibmodus = parsed.schreibmodus;
      }
      return { message };
    }
    case "names": {
      if (!isInteger(version) || version < 0) {
        return { error: "names braucht version als ganze Zahl ab 0" };
      }
      if (daten !== undefined && (!isStringList(daten) || daten.length > MAX_NAMEN)) {
        return { error: `names braucht daten als Liste von höchstens ${MAX_NAMEN} Strings` };
      }
      const gelesen = parseNamen(marken, karten, daten?.length ?? 0);
      if ("error" in gelesen) return gelesen;
      const gelesenNeue = parseNeue(neue);
      if ("error" in gelesenNeue) return gelesenNeue;
      const nachricht: Extract<HostMessage, { type: "names" }> = { type, version, ...gelesen, neue: gelesenNeue.neue };
      if (daten !== undefined) nachricht.daten = [...daten];
      return { message: nachricht };
    }
    case "askName":
      if (!isInteger(anfrage) || anfrage < 0) {
        return { error: "askName braucht anfrage als ganze Zahl ab 0" };
      }
      return { message: { type, anfrage } };
    default:
      return { error: `Unbekannter Typ: ${type}` };
  }
}

function parseFunde(value: unknown): { funde: Fund[] } | { error: string } {
  if (!Array.isArray(value)) {
    return { error: "findings braucht das Feld funde als Liste" };
  }
  if (value.length > MAX_FUNDE) {
    return { error: `findings nimmt höchstens ${MAX_FUNDE} Funde` };
  }
  const funde: Fund[] = [];
  for (const eintrag of value as unknown[]) {
    if (typeof eintrag !== "object" || eintrag === null || Array.isArray(eintrag)) {
      return { error: "findings braucht jeden Fund als Objekt" };
    }
    const { zeile, text, verborgen } = eintrag as Record<string, unknown>;
    if (!isInteger(zeile) || zeile < 1) {
      return { error: "findings braucht zeile als ganze Zahl ab 1" };
    }
    if (typeof text !== "string") {
      return { error: "findings braucht text als String" };
    }
    if (verborgen === undefined) {
      funde.push({ zeile, text });
      continue;
    }
    if (typeof verborgen !== "boolean") {
      return { error: "findings braucht verborgen als Boolean" };
    }
    funde.push({ zeile, text, verborgen });
  }
  return { funde };
}

function isObject(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null && !Array.isArray(value);
}

function isStringList(value: unknown): value is string[] {
  return Array.isArray(value) && value.every((eintrag) => typeof eintrag === "string");
}

/** Ein Index in `daten` mit `anzahl` Einträgen. */
const istDatum = (value: unknown, anzahl: number): value is number =>
  isInteger(value) && value >= 0 && value < anzahl;

function parseNamen(
  marken: unknown,
  karten: unknown,
  daten: number,
): { marken: NamenMarke[]; karten: NamenKarte[] } | { error: string } {
  if (!Array.isArray(marken) || !Array.isArray(karten)) {
    return { error: "names braucht marken und karten als Liste" };
  }
  if (marken.length > MAX_NAMEN || karten.length > MAX_NAMEN) {
    return { error: `names nimmt höchstens ${MAX_NAMEN} Marken und Karten` };
  }
  const gelesen: NamenMarke[] = [];
  for (const marke of marken as unknown[]) {
    if (!isObject(marke)) return { error: "names braucht jede Marke als Objekt" };
    const { von, bis, eintraege, sicher, stelle, bestaetigt, datum } = marke;
    if (!isInteger(von) || !isInteger(bis) || von < 0 || bis <= von) {
      return { error: "names braucht von und bis als ganze Zahlen mit 0 ≤ von < bis" };
    }
    if (!isStringList(eintraege) || eintraege.length === 0) {
      return { error: "names braucht eintraege als nicht leere Liste von Strings" };
    }
    if (typeof sicher !== "boolean") return { error: "names braucht sicher als Boolean" };
    if (stelle !== undefined && (typeof stelle !== "string" || stelle.length > MAX_STELLE)) {
      return { error: `names braucht stelle als String bis ${MAX_STELLE} Zeichen` };
    }
    if (bestaetigt !== undefined && typeof bestaetigt !== "boolean") {
      return { error: "names braucht bestaetigt als Boolean" };
    }
    if (datum !== undefined && !istDatum(datum, daten)) {
      return { error: "names braucht datum einer Marke als Index in daten" };
    }
    const gelesene: NamenMarke = { von, bis, eintraege: [...eintraege], sicher };
    if (stelle !== undefined) gelesene.stelle = stelle;
    if (bestaetigt) gelesene.bestaetigt = true;
    if (datum !== undefined) gelesene.datum = datum;
    gelesen.push(gelesene);
  }
  const gelesenKarten: NamenKarte[] = [];
  let staendeGesamt = 0;
  for (const karte of karten as unknown[]) {
    if (!isObject(karte)) return { error: "names braucht jede Karte als Objekt" };
    const { schluessel, name, art, entwurf, zeilen, text, staende } = karte;
    if (typeof schluessel !== "string" || typeof name !== "string" || typeof art !== "string") {
      return { error: "names braucht schluessel, name und art einer Karte als String" };
    }
    if (entwurf !== undefined && typeof entwurf !== "boolean") {
      return { error: "names braucht entwurf als Boolean" };
    }
    if (text !== undefined && typeof text !== "string") return { error: "names braucht text als String" };
    if (!Array.isArray(zeilen)) return { error: "names braucht zeilen als Liste" };
    const gelesenZeilen: KartenZeile[] = [];
    for (const zeile of zeilen as unknown[]) {
      if (!isObject(zeile) || typeof zeile.label !== "string" || typeof zeile.wert !== "string") {
        return { error: "names braucht jede Zeile mit label und wert als String" };
      }
      gelesenZeilen.push({ label: zeile.label, wert: zeile.wert });
    }
    const gelesenKarte: NamenKarte = { schluessel, name, art, zeilen: gelesenZeilen };
    if (entwurf !== undefined) gelesenKarte.entwurf = entwurf;
    if (text !== undefined) gelesenKarte.text = text;
    if (staende !== undefined) {
      if (!Array.isArray(staende)) return { error: "names braucht staende als Liste" };
      staendeGesamt += staende.length;
      if (staendeGesamt > MAX_NAMEN) return { error: `names nimmt höchstens ${MAX_NAMEN} Stände` };
      const gelesenStaende = parseStaende(staende, daten);
      if ("error" in gelesenStaende) return gelesenStaende;
      gelesenKarte.staende = gelesenStaende.staende;
    }
    gelesenKarten.push(gelesenKarte);
  }
  return { marken: gelesen, karten: gelesenKarten };
}

function parseStaende(staende: unknown[], daten: number): { staende: KartenStand[] } | { error: string } {
  const gelesen: KartenStand[] = [];
  for (const stand of staende) {
    if (!isObject(stand)) return { error: "names braucht jeden Stand als Objekt" };
    const { datum, alter, werte } = stand;
    if (!istDatum(datum, daten)) return { error: "names braucht datum eines Stands als Index in daten" };
    if (alter !== undefined && typeof alter !== "string") return { error: "names braucht alter als String" };
    if (!Array.isArray(werte)) return { error: "names braucht werte eines Stands als Liste" };
    const gelesenWerte: KartenWert[] = [];
    for (const wert of werte as unknown[]) {
      if (!isObject(wert) || typeof wert.aussage !== "string" || typeof wert.wert !== "string") {
        return { error: "names braucht jeden Wert mit aussage und wert als String" };
      }
      if (wert.unsicher !== undefined && typeof wert.unsicher !== "boolean") {
        return { error: "names braucht unsicher als Boolean" };
      }
      const gelesenWert: KartenWert = { aussage: wert.aussage, wert: wert.wert };
      if (wert.unsicher !== undefined) gelesenWert.unsicher = wert.unsicher;
      gelesenWerte.push(gelesenWert);
    }
    const gelesenStand: KartenStand = { datum, werte: gelesenWerte };
    if (alter !== undefined) gelesenStand.alter = alter;
    gelesen.push(gelesenStand);
  }
  return { staende: gelesen };
}

function parseNeue(neue: unknown): { neue: NeueMarke[] } | { error: string } {
  if (!Array.isArray(neue)) return { error: "names braucht neue als Liste" };
  if (neue.length > MAX_NAMEN) return { error: `names nimmt höchstens ${MAX_NAMEN} neue Namen` };
  const gelesen: NeueMarke[] = [];
  for (const marke of neue as unknown[]) {
    if (!isObject(marke)) return { error: "names braucht jeden neuen Namen als Objekt" };
    const { von, bis, name, art } = marke;
    if (!isInteger(von) || !isInteger(bis) || von < 0 || bis <= von) {
      return { error: "names braucht von und bis eines neuen Namens als ganze Zahlen mit 0 ≤ von < bis" };
    }
    if (typeof name !== "string" || name.length === 0 || [...name].length > MAX_NEUER_NAME) {
      return { error: `names braucht name eines neuen Namens als String mit 1 bis ${MAX_NEUER_NAME} Zeichen` };
    }
    if (!isOneOf(art, NEUE_ARTEN)) {
      return { error: `names braucht art eines neuen Namens als einen dieser Werte: ${NEUE_ARTEN.join(", ")}` };
    }
    gelesen.push({ von, bis, name, art });
  }
  return { neue: gelesen };
}

function parseTypografie(value: unknown): { typografie: Partial<Typografie> } | { error: string } {
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    return { error: "settings braucht typografie als Objekt" };
  }
  const { anfuehrungszeichen, gedankenstrich } = value as Record<string, unknown>;
  const typografie: Partial<Typografie> = {};
  if (anfuehrungszeichen !== undefined) {
    if (!isOneOf(anfuehrungszeichen, ANFUEHRUNGSZEICHEN)) {
      return { error: `typografie.anfuehrungszeichen muss einer dieser Werte sein: ${ANFUEHRUNGSZEICHEN.join(", ")}` };
    }
    typografie.anfuehrungszeichen = anfuehrungszeichen;
  }
  if (gedankenstrich !== undefined) {
    if (!isOneOf(gedankenstrich, GEDANKENSTRICH)) {
      return { error: `typografie.gedankenstrich muss einer dieser Werte sein: ${GEDANKENSTRICH.join(", ")}` };
    }
    typografie.gedankenstrich = gedankenstrich;
  }
  return { typografie };
}

function parseSchreibmodus(value: unknown): { schreibmodus: Partial<Schreibmodus> } | { error: string } {
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    return { error: "settings braucht schreibmodus als Objekt" };
  }
  const { fokus, schreibmaschine } = value as Record<string, unknown>;
  const schreibmodus: Partial<Schreibmodus> = {};
  if (fokus !== undefined) {
    if (!isOneOf(fokus, FOKUS)) {
      return { error: `schreibmodus.fokus muss einer dieser Werte sein: ${FOKUS.join(", ")}` };
    }
    schreibmodus.fokus = fokus;
  }
  if (schreibmaschine !== undefined) {
    if (typeof schreibmaschine !== "boolean") {
      return { error: "schreibmodus.schreibmaschine muss ein Boolean sein" };
    }
    schreibmodus.schreibmaschine = schreibmaschine;
  }
  return { schreibmodus };
}

function isOneOf<T extends string>(value: unknown, allowed: readonly T[]): value is T {
  return typeof value === "string" && (allowed as readonly string[]).includes(value);
}

function isInteger(value: unknown): value is number {
  return Number.isInteger(value);
}
