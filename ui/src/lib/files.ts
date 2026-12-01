// Pliki z vaulta (zdjęcia, PDF-y) do wyświetlenia w UI.
// Raz wczytany plik trzymamy jako adres blob:, żeby nie czytać go ponownie.
import { backend } from "./api";

const MIME: Record<string, string> = {
  jpg: "image/jpeg",
  jpeg: "image/jpeg",
  png: "image/png",
  gif: "image/gif",
  webp: "image/webp",
  avif: "image/avif",
  heic: "image/heic",
  bmp: "image/bmp",
  svg: "image/svg+xml",
  pdf: "application/pdf",
};

export function extension(path: string): string {
  const name = path.split("/").pop() ?? path;
  const dot = name.lastIndexOf(".");
  return dot > 0 ? name.slice(dot + 1).toLowerCase() : "";
}

export function fileName(path: string): string {
  return path.split("/").pop() ?? path;
}

export function isImage(path: string): boolean {
  return (MIME[extension(path)] ?? "").startsWith("image/");
}

/** Typ MIME pliku według rozszerzenia. */
export function mimeType(path: string): string {
  return MIME[extension(path)] ?? "application/octet-stream";
}

/** Dokładna treść pliku tekstowego (razem z BOM). Błąd, gdy to nie jest UTF-8. */
export async function readText(path: string): Promise<string> {
  const bytes = await (await backend.readFile(path)).arrayBuffer();
  return new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(bytes);
}

const cache = new Map<string, Promise<string>>();

/** Adres do użycia w <img src> albo linku; wczytuje plik przy pierwszym użyciu. */
export function fileUrl(path: string): Promise<string> {
  let url = cache.get(path);
  if (!url) {
    url = backend.readFile(path).then((blob) =>
      URL.createObjectURL(new Blob([blob], { type: mimeType(path) })),
    );
    url.catch(() => cache.delete(path));
    cache.set(path, url);
  }
  return url;
}

/** Po zapisie nowego pliku: nazwę mogło mieć wcześniej inne, usunięte zdjęcie. */
export function forgetFile(path: string) {
  cache.delete(path);
}

/** Ścieżki osadzonych plików z treści Markdown: ![[ścieżka]]. */
export function embeds(markdown: string): string[] {
  return [...markdown.matchAll(/!\[\[([^\]|\n]+)(?:\|[^\]\n]*)?\]\]/g)].map((m) => m[1].trim());
}

/** Podgląd zdjęcia na cały ekran (klik lub Esc zamyka). */
export async function openLightbox(path: string) {
  const overlay = document.createElement("div");
  overlay.className = "lightbox";
  const img = document.createElement("img");
  img.alt = fileName(path);
  overlay.appendChild(img);
  const caption = document.createElement("div");
  caption.className = "lightbox-caption";
  caption.textContent = fileName(path);
  overlay.appendChild(caption);
  const close = () => {
    overlay.remove();
    window.removeEventListener("keydown", onKey, true);
  };
  const onKey = (e: KeyboardEvent) => {
    if (e.key === "Escape") {
      e.stopPropagation();
      close();
    }
  };
  overlay.addEventListener("click", close);
  window.addEventListener("keydown", onKey, true);
  document.body.appendChild(overlay);
  img.src = await fileUrl(path);
}
