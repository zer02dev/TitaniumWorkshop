import { readdirSync, readFileSync } from "node:fs";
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

/**
 * Pliki, które PDF.js wczytuje dopiero w razie potrzeby: kodowania znaków,
 * zastępcze fonty i dekodery obrazów (bez WebAssembly, bo blokuje je CSP).
 * Trafiają do `pdfjs/`, więc PDF-y działają bez internetu.
 */
const pdfFiles: Plugin = (() => {
  const source = (dir: string) => new URL(`node_modules/pdfjs-dist/${dir}/`, import.meta.url);
  const needed = (dir: string, name: string) =>
    dir === "wasm" ? name.endsWith("_nowasm_fallback.js") || name.startsWith("LICENSE") : true;
  const list = ["cmaps", "standard_fonts", "wasm"].flatMap((dir) =>
    readdirSync(source(dir))
      .filter((name) => needed(dir, name))
      .map((name) => ({ url: `pdfjs/${dir}/${name}`, file: new URL(name, source(dir)) })),
  );
  return {
    name: "pdf-files",
    configureServer(server) {
      server.middlewares.use((req, res, next) => {
        const found = list.find((f) => `/${f.url}` === req.url?.split("?")[0]);
        if (!found) return next();
        if (found.url.endsWith(".js")) res.setHeader("Content-Type", "text/javascript");
        res.end(readFileSync(found.file));
      });
    },
    generateBundle() {
      for (const f of list) this.emitFile({ type: "asset", fileName: f.url, source: readFileSync(f.file) });
    },
  };
})();

// Tauri oczekuje stałego portu i nie lubi czyszczenia ekranu (gubi logi Rusta).
export default defineConfig({
  root: "ui",
  plugins: [katexFonts, pdfFiles, svelte({ configFile: false, preprocess: vitePreprocess() })],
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
