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
  for (const size of [THUMB, PREVIEW]) smaller.delete(`${size}\n${path}`);
}

// --- Pomniejszone zdjęcia ---
// Zdjęcie z telefonu ma kilkanaście megapikseli. Przeglądarka dekoduje je przy
// każdym małym obrazku od nowa i do tego czasu pokazuje puste pole.

/** Dłuższy bok miniatury i zdjęcia w treści, w pikselach ekranu Retina. */
export const THUMB = 400;
export const PREVIEW = 1600;

/** Format pomniejszonego zdjęcia. PNG zachowuje przezroczystość. */
const SMALLER: Record<string, string> = {
  jpg: "image/jpeg",
  jpeg: "image/jpeg",
  heic: "image/jpeg",
  bmp: "image/jpeg",
  png: "image/png",
  webp: "image/png",
};

const smaller = new Map<string, Promise<string>>();

// Najwyżej dwa duże zdjęcia naraz, żeby nie zajmować pamięci.
let running = 0;
const waiting: (() => void)[] = [];

async function limited<T>(job: () => Promise<T>): Promise<T> {
  if (running >= 2) await new Promise<void>((go) => waiting.push(go));
  else running++;
  try {
    return await job();
  } finally {
    const next = waiting.shift();
    if (next) next();
    else running--;
  }
}

/** Adres zdjęcia o dłuższym boku najwyżej `size`. Plik w vaulcie się nie zmienia. */
export function smallUrl(path: string, size: number): Promise<string> {
  if (!SMALLER[extension(path)]) return fileUrl(path);
  const key = `${size}\n${path}`;
  let url = smaller.get(key);
  if (!url) {
    const made = limited(() => shrink(path, size)).then((small) => small ?? fileUrl(path));
    made.catch(() => smaller.get(key) === made && smaller.delete(key));
    smaller.set(key, (url = made));
  }
  return url;
}

/** Pomniejsza zdjęcie. `null`: zostaje oryginał (jest mały, animowany albo się nie udało). */
async function shrink(path: string, size: number): Promise<string | null> {
  const blob = await backend.readFile(path);
  const original = URL.createObjectURL(new Blob([blob], { type: mimeType(path) }));
  try {
    const head = new TextDecoder("latin1").decode(await blob.slice(0, 4096).arrayBuffer());
    // Animowany PNG albo WebP straciłby ruch.
    if (/acTL|ANIM/.test(head) && /^(png|webp)$/.test(extension(path))) return null;
    const img = new Image();
    img.src = original;
    await img.decode();
    const scale = size / Math.max(img.naturalWidth, img.naturalHeight);
    if (!(scale < 1)) return null;
    const canvas = document.createElement("canvas");
    canvas.width = Math.max(1, Math.round(img.naturalWidth * scale));
    canvas.height = Math.max(1, Math.round(img.naturalHeight * scale));
    const ctx = canvas.getContext("2d");
    if (!ctx) return null;
    ctx.imageSmoothingQuality = "high";
    ctx.drawImage(img, 0, 0, canvas.width, canvas.height);
    const small = await new Promise<Blob | null>((done) => canvas.toBlob(done, SMALLER[extension(path)], 0.85));
    return small && URL.createObjectURL(small);
  } catch {
    return null;
  } finally {
    URL.revokeObjectURL(original);
  }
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
