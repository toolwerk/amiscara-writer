/** Version der Brücke zwischen Editor-Fläche und Hülle. */
export const PROTOCOL_VERSION = 1;

/** Nachrichten der Hülle an die Editor-Fläche. */
export type HostMessage =
  /** Neuer Text mit leerem Verlauf. `cursor`: Stelle in UTF-16-Einheiten (Standard: Anfang). */
  | { type: "load"; text: string; cursor?: number }
  /** Ersetzt den Text, nur wenn `version` noch die aktuelle ist. */
  | { type: "replace"; text: string; version: number }
  | { type: "getText" }
  | { type: "focus" };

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
  const { type, text, cursor, version } = value as Record<string, unknown>;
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
    default:
      return { error: `Unbekannter Typ: ${type}` };
  }
}

function isInteger(value: unknown): value is number {
  return Number.isInteger(value);
}
