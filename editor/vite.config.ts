import { defineConfig } from "vitest/config";

export default defineConfig({
  // Relative Pfade: Die Hülle lädt die Seite aus einem beliebigen Ordner.
  base: "./",
  build: { outDir: "dist", emptyOutDir: true },
  test: { environment: "happy-dom" },
});
