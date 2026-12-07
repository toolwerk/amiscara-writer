/** Version der Brücke zwischen Editor-Fläche und Hülle. */
export const PROTOCOL_VERSION = 4;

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
   * Einstellungen der Reihe. Vorhandene Felder ersetzen den bisherigen Stand, fehlende bleiben.
   * `schreibgeschuetzt`: Der Text lässt sich lesen, durchsuchen und kopieren, aber nicht ändern.
   */
  | { type: "settings"; typografie?: Partial<Typografie>; schreibgeschuetzt?: boolean };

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
  const { type, text, cursor, version, typografie, schreibgeschuetzt } = value as Record<string, unknown>;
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
      return { message };
    }
    default:
      return { error: `Unbekannter Typ: ${type}` };
  }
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

function isOneOf<T extends string>(value: unknown, allowed: readonly T[]): value is T {
  return typeof value === "string" && (allowed as readonly string[]).includes(value);
}

function isInteger(value: unknown): value is number {
  return Number.isInteger(value);
}
