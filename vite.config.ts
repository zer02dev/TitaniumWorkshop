import { defineConfig } from "vite";
import { svelte, vitePreprocess } from "@sveltejs/vite-plugin-svelte";

// Tauri oczekuje stałego portu i nie lubi czyszczenia ekranu (gubi logi Rusta).
export default defineConfig({
  root: "ui",
  plugins: [svelte({ configFile: false, preprocess: vitePreprocess() })],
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
  },
});
