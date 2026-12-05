// PDF.js: wczytywany dopiero przy pierwszym PDF-ie. Wszystko, czego
// potrzebuje, jest w aplikacji (zob. `pdfFiles` w vite.config.ts).
import type { PDFDocumentProxy, PDFDocumentLoadingTask } from "pdfjs-dist";
import { fold } from "./wikilink";
import { t } from "./i18n.svelte";

export type Pdfjs = typeof import("pdfjs-dist/legacy/build/pdf.mjs");

let loading: Promise<Pdfjs> | null = null;

export function loadPdfjs(): Promise<Pdfjs> {
  loading ??= Promise.all([
    import("pdfjs-dist/legacy/build/pdf.mjs"),
    import("pdfjs-dist/legacy/build/pdf.worker.min.mjs?url"),
  ]).then(([lib, worker]) => {
    lib.GlobalWorkerOptions.workerSrc = worker.default;
    return lib;
  });
  loading.catch(() => (loading = null));
  return loading;
}

export function openPdf(lib: Pdfjs, data: ArrayBuffer): PDFDocumentLoadingTask {
  const dir = (name: string) => new URL(`/pdfjs/${name}/`, location.href).href;
  return lib.getDocument({
    data: new Uint8Array(data),
    cMapUrl: dir("cmaps"),
    standardFontDataUrl: dir("standard_fonts"),
    wasmUrl: dir("wasm"),
    // CSP nie pozwala na WebAssembly, więc używamy dekoderów w JavaScripcie.
    useWasm: false,
    useWorkerFetch: false,
    enableXfa: false,
    disableWorkerRendering: true,
    verbosity: 0,
  });
}

export function pdfError(e: unknown): string {
  const name = e instanceof Error ? e.name : "";
  if (name === "PasswordException") return t("Ten PDF jest chroniony hasłem. Otwórz go w innym programie.");
  if (name === "InvalidPDFException") return t("Nie można odczytać tego PDF-a: plik jest uszkodzony albo niepełny.");
  return t("Nie udało się wyświetlić PDF-a: {error}", { error: e instanceof Error ? e.message : String(e) });
}

// --- Wyszukiwanie ---

/** Fragment jednego kawałka tekstu strony (zakres znaków od `start` do `end`). */
export interface HitPart {
  item: number;
  start: number;
  end: number;
}

export interface Hit {
  page: number;
  parts: HitPart[];
}

/** Tekst strony bez wielkości liter i polskich znaków. Każdy znak pamięta swoje miejsce. */
export interface PageText {
  text: string;
  at: ({ item: number; start: number; end: number } | null)[];
}

export function pageText(items: { str: string; hasEOL: boolean }[]): PageText {
  let text = "";
  const at: PageText["at"] = [];
  const push = (chars: string, place: PageText["at"][number]) => {
    for (const c of chars.split("")) {
      const space = /\s/.test(c);
      // Kilka spacji albo koniec linii to dla wyszukiwania jedna spacja.
      if (space && (text === "" || text.endsWith(" "))) continue;
      text += space ? " " : c;
      at.push(place);
    }
  };
  items.forEach(({ str, hasEOL }, item) => {
    let start = 0;
    for (const char of str) {
      const end = start + char.length;
      push(fold(char), { item, start, end });
      start = end;
    }
    if (hasEOL) push(" ", null);
  });
  return { text, at };
}

export function normalizeQuery(query: string): string {
  return fold(query).replace(/\s+/g, " ").trim();
}

export function findHits(page: number, { text, at }: PageText, query: string): Hit[] {
  const hits: Hit[] = [];
  for (let i = text.indexOf(query); query && i >= 0; i = text.indexOf(query, i + query.length)) {
    const parts: HitPart[] = [];
    for (const place of at.slice(i, i + query.length)) {
      if (!place) continue;
      const open = parts[parts.length - 1];
      if (open?.item === place.item) open.end = place.end;
      else parts.push({ ...place });
    }
    hits.push({ page, parts });
  }
  return hits;
}

/** Kawałki tekstu w tej samej kolejności co elementy warstwy tekstu. */
export async function readPageText(pdf: PDFDocumentProxy, number: number): Promise<PageText> {
  const page = await pdf.getPage(number);
  const content = await page.getTextContent();
  return pageText(content.items.flatMap((i) => ("str" in i ? [i] : [])));
}
