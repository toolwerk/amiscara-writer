import { createBridge } from "./bridge";
import { createEditor } from "./editor";
import { type EditorMessage, PROTOCOL_VERSION } from "./protocol";

/** Von der Hülle bereitgestellt: nimmt Nachrichten der Editor-Fläche entgegen. */
export interface AmiscaraHost {
  postMessage(message: EditorMessage): void;
}

/** Von der Editor-Fläche bereitgestellt: nimmt Nachrichten der Hülle entgegen. */
export interface AmiscaraEditorApi {
  receive(raw: unknown): void;
}

export type EditorWindow = Window & {
  amiscaraHost?: AmiscaraHost;
  amiscaraEditor?: AmiscaraEditorApi;
};

export function start(win: EditorWindow): AmiscaraEditorApi {
  const parent = win.document.getElementById("editor");
  if (!parent) throw new Error("Element #editor fehlt");

  const post = (message: EditorMessage) => {
    const host = win.amiscaraHost;
    if (host) host.postMessage(message);
    // Ohne Hülle (Entwicklung im Browser) sind die Nachrichten in der Konsole zu sehen.
    else console.debug("amiscara-writer", message);
  };

  const bridge = createBridge(createEditor(parent), post);
  const api: AmiscaraEditorApi = { receive: (raw) => bridge.receive(raw) };
  win.amiscaraEditor = api;
  post({ type: "ready", protocol: PROTOCOL_VERSION });
  return api;
}
