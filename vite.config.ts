import { defineConfig, type Plugin } from "vite";
import { svelte, vitePreprocess } from "@sveltejs/vite-plugin-svelte";

/** Wszystkie obsługiwane systemy czytają WOFF2, więc starsze wersje fontów KaTeX są zbędne. */
const katexFonts: Plugin = {
  name: "katex-fonts",
  enforce: "pre",
  transform(code, id) {
    if (!id.includes("katex.min.css")) return;
    return { code: code.replace(/,url\([^)]+\.(?:woff|ttf)\) format\("[^"]+"\)/g, ""), map: null };
  },
};

// Tauri oczekuje stałego portu i nie lubi czyszczenia ekranu (gubi logi Rusta).
export default defineConfig({
  root: "ui",
  plugins: [katexFonts, svelte({ configFile: false, preprocess: vitePreprocess() })],
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    watch: { ignored: ["**/app/**", "**/crates/**", "**/target/**"] },
  },
  envPrefix: ["VITE_", "TAURI_ENV_"],
  build: {
    outDir: "../dist",
    emptyOutDir: true,
    target: "safari15",
    // CSP nie pozwala na fonty wpisane w CSS, więc zostają osobnymi plikami.
    assetsInlineLimit: (file) => (file.endsWith(".woff2") ? false : undefined),
  },
});
