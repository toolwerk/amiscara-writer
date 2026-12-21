import { defineConfig } from "vitest/config";

export default defineConfig({
  // Relative Pfade: Die Hülle lädt die Seite aus einem beliebigen Ordner.
  base: "./",
  build: { outDir: "dist", emptyOutDir: true },
  test: {
    environment: "happy-dom",
    setupFiles: ["./src/testuhr.ts"],
    // Fängt nur, was hängt: Auf einem ausgelasteten Rechner dauert auch ein kurzer Test Sekunden.
    testTimeout: 120_000,
  },
});
