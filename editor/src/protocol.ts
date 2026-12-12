/** Version der Brücke zwischen Editor-Fläche und Hülle. */
export const PROTOCOL_VERSION = 6;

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
  | { type: "settings"; typografie?: Partial<Typografie>; schreibgeschuetzt?: boolean; schreibmodus?: Partial<Schreibmodus> };

/** Nachrichten der Editor-Fläche an die Hülle. */
export type EditorMessage =
  | { type: "ready"; protocol: number }
  | { type: "changed"; version: number }
  /** `cursor` ist der Kopf, `anchor` der Anker der Hauptauswahl, in UTF-16-Einheiten. */
  | { type: "text"; version: number; text: string; cursor: number; anchor: number }
  | { type: "error"; message: string };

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
  const { type, text, cursor, version, typografie, schreibgeschuetzt, schreibmodus, funde, zeile, behalten } =
    value as Record<string, unknown>;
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
