import {
  type EditorMessage,
  type Fund,
  type NamenKarte,
  type NamenMarke,
  type NeueMarke,
  parseHostMessage,
  type Schreibmodus,
  SCHREIBMODUS_AUS,
  type Typografie,
  TYPOGRAFIE_AUS,
} from "./protocol";

/** Teil des Editors, den die Brücke braucht. Stellen zählen in UTF-16-Einheiten. */
export interface BridgeEditor {
  getText(): string;
  /** Neuer Text mit leerem Verlauf; meldet keine Änderung. */
  setText(text: string): void;
  /** Ersetzt den Text als ein Schritt für Rückgängig; meldet eine Änderung, wenn sich etwas ändert. */
  replaceText(text: string): void;
  /** Hauptauswahl: `cursor` ist der Kopf, `anchor` der Anker. */
  getSelection(): { cursor: number; anchor: number };
  /** Setzt den Cursor; `position` liegt zwischen 0 und der Länge des Textes. */
  setCursor(position: number): void;
  /** Setzt den Cursor und rollt seine Zeile an den oberen Rand; `position` wie bei `setCursor`. */
  springeZu(position: number): void;
  /** Setzt den Cursor an den Anfang der Zeile `zeile` (ab 1, auf den Text begrenzt) und rollt sie wie `springeZu`. */
  springeZuZeile(zeile: number): void;
  /**
   * Markiert die Zeilen mit Funden; `setText` nimmt sie weg. Ohne `behalten` ersetzt die Liste die
   * bisherigen, mit `behalten` bleiben deren Stellen (siehe `findings`). Ändert keinen Text.
   */
  setFunde(funde: readonly Fund[], behalten: boolean): void;
  focus(): void;
  /** Setzt die Typografie-Regeln; sie gelten auch nach `setText`. */
  setTypografie(typografie: Typografie): void;
  /** Schaltet den Schreibschutz; er gilt auch nach `setText`, `setText` und `replaceText` wirken trotzdem. */
  setSchreibschutz(an: boolean): void;
  /** Setzt Fokus und Schreibmaschine; der Stand gilt auch nach `setText`. Ändert keinen Text. */
  setSchreibmodus(modus: Schreibmodus): void;
  /** Ruft `listener` nach jeder Änderung des Textes auf, außer durch `setText`. */
  onChange(listener: () => void): void;
  /** Merkt sich den Text als gemeldet unter `version`, für die Antwort `names`; `setText` vergisst alle. */
  merkeStand(version: number): void;
  /**
   * Setzt die erkannten und die neuen Namen im Text der Version `version`, verschoben über die
   * Änderungen seither. Zu einer Version, die die Fläche nicht gemerkt hat, ändert sich nichts.
   * Ändert keinen Text. Ohne `neue` gibt es keine neuen Namen, ohne `daten` keine Stände.
   */
  setNamen(
    version: number,
    marken: readonly NamenMarke[],
    karten: readonly NamenKarte[],
    neue?: readonly NeueMarke[],
    daten?: readonly string[],
  ): void;
  /**
   * Ruft `listener`, wenn der Cursor an eine Marke mit anderen Einträgen oder einem anderen
   * Datum der Szene als zuletzt kommt; `datum` als Text, ohne lesbares Datum `undefined`.
   */
  onCursorNames(listener: (eintraege: readonly string[], sicher: boolean, datum?: string) => void): void;
  /** Ruft `listener`, wenn der Cursor an einen anderen neuen Namen als zuletzt kommt. */
  onCursorNew(listener: (name: string, art: NeueMarke["art"]) => void): void;
  /** Die Auswahl als Name oder der neue Name am Cursor, sonst `null` (siehe `nameAtCursor`). */
  nameAmCursor(): string | null;
}

export interface BridgeOptions {
  /** Tipp-Pause in ms, nach der der ganze Text gemeldet wird. */
  debounceMs?: number;
}

export interface Bridge {
  /** Nimmt eine Nachricht der Hülle entgegen (Objekt oder JSON-String). */
  receive(raw: unknown): void;
}

export function createBridge(
  editor: BridgeEditor,
  post: (message: EditorMessage) => void,
  { debounceMs = 300 }: BridgeOptions = {},
): Bridge {
  let version = 0;
  let typografie: Typografie = TYPOGRAFIE_AUS;
  let schreibmodus: Schreibmodus = SCHREIBMODUS_AUS;
  let timer: ReturnType<typeof setTimeout> | undefined;

  const cancelTimer = () => {
    clearTimeout(timer);
    timer = undefined;
  };

  /** Begrenzt eine Stelle auf den Text. */
  const begrenzt = (position: number) => Math.min(Math.max(position, 0), editor.getText().length);

  /** Meldet den ganzen Text; eine ausstehende Meldung ist damit erledigt. */
  const sendText = () => {
    cancelTimer();
    const { cursor, anchor } = editor.getSelection();
    // Die Hülle erkennt in diesem Text die Namen und antwortet mit dessen Version.
    editor.merkeStand(version);
    post({ type: "text", version, text: editor.getText(), cursor, anchor });
  };

  editor.onChange(() => {
    version += 1;
    cancelTimer();
    timer = setTimeout(sendText, debounceMs);
    post({ type: "changed", version });
  });
  editor.onCursorNames((eintraege, sicher, datum) =>
    post(
      datum === undefined
        ? { type: "cursorNames", eintraege: [...eintraege], sicher }
        : { type: "cursorNames", eintraege: [...eintraege], sicher, datum },
    ),
  );
  editor.onCursorNew((name, art) => post({ type: "cursorNew", name, art }));

  return {
    receive(raw) {
      const parsed = parseHostMessage(raw);
      if ("error" in parsed) {
        post({ type: "error", message: parsed.error });
        return;
      }
      const message = parsed.message;
      switch (message.type) {
        case "load": {
          // Eine ausstehende Meldung gehört zum alten Text.
          cancelTimer();
          editor.setText(message.text);
          version = 0;
          editor.merkeStand(0);
          const position = begrenzt(message.cursor ?? 0);
          // Eine Stelle mitten im Text (z. B. eine Szene) steht oben im Fenster.
          if (position > 0) editor.springeZu(position);
          else editor.setCursor(position);
          break;
        }
        case "select":
          editor.springeZu(begrenzt(message.cursor));
          break;
        case "replace":
          // Wurde inzwischen getippt, bleibt der Text. Die Antwort zeigt der Hülle den Stand.
          if (message.version === version) editor.replaceText(message.text);
          sendText();
          break;
        case "getText":
          sendText();
          break;
        case "focus":
          editor.focus();
          break;
        case "findings":
          editor.setFunde(message.funde, message.behalten === true);
          break;
        case "names":
          editor.setNamen(message.version, message.marken, message.karten, message.neue, message.daten ?? []);
          break;
        case "askName":
          post({ type: "nameAtCursor", anfrage: message.anfrage, name: editor.nameAmCursor() });
          break;
        case "selectLine":
          editor.springeZuZeile(message.zeile);
          break;
        case "settings":
          // Fehlende Felder behalten ihren Stand, auch über `load` hinweg.
          typografie = { ...typografie, ...message.typografie };
          editor.setTypografie(typografie);
          if (message.schreibgeschuetzt !== undefined) editor.setSchreibschutz(message.schreibgeschuetzt);
          if (message.schreibmodus !== undefined) {
            schreibmodus = { ...schreibmodus, ...message.schreibmodus };
            editor.setSchreibmodus(schreibmodus);
          }
          break;
      }
    },
  };
}
