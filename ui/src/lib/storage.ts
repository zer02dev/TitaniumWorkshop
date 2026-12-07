// Magazyn: miejsca (regał, półka, pudło) z kodem pisanym ręcznie na pudełku.
//
// Miejsce w pliku (frontmatter):
//   code: K7M                    # unikalny w całym vaulcie
//   kind: pudlo                  # regal | polka | pudlo | szuflada | inne
//   in: '[[regal-w-garazu]]'     # miejsce, w którym to stoi
//   photo: '[[projects/e36/regions/silnik/files/pudlo-k7m.jpg]]'   # zdjęcie główne
// Treść pliku opisuje zawartość (ze zdjęciami).
//
// Kody i dopasowanie odpowiadają crates/core/src/storage.rs: tę samą logikę
// ma backend demo, a później skanowanie pudełek (OCR) w aplikacji PWA.
import type { ObjectData } from "./api";
import { t } from "./i18n.svelte";

export const CODE_ALPHABET = "ACDEFHJKLMNPRTUWXY3479";
export const CODE_MIN = 3;
export const CODE_MAX = 4;

const LOOKALIKES = ["DO0Q", "JIL1T7", "3B8", "7Z2", "UVWY", "9G6", "CG6", "A4", "MNHW", "KX", "EF", "PRF", "S5"];
const LOOKALIKE_COST = 0.3;
export const MAX_DISTANCE = 1.0;

export const STORAGE_KINDS = [
  { key: "regal", get label() { return t("Regał"); } },
  { key: "polka", get label() { return t("Półka"); } },
  { key: "pudlo", get label() { return t("Pudło"); } },
  { key: "szuflada", get label() { return t("Szuflada"); } },
  { key: "inne", get label() { return t("Inne"); } },
] as const;

export function kindLabel(key: unknown): string {
  return STORAGE_KINDS.find((k) => k.key === key)?.label ?? t("Miejsce w magazynie");
}

/** Kod bez spacji i myślników, wielkimi literami. */
export function normalizeCode(input: string): string {
  return [...input].filter((c) => /[\p{L}\p{N}]/u.test(c)).join("").toUpperCase();
}

/** Błąd kodu po polsku (jak w rdzeniu) albo null, gdy kod jest poprawny. */
export function codeError(input: string): string | null {
  const code = normalizeCode(input);
  if (code.length < CODE_MIN || code.length > CODE_MAX) return `kod musi mieć od ${CODE_MIN} do ${CODE_MAX} znaków`;
  const bad = [...code].find((c) => !CODE_ALPHABET.includes(c));
  return bad ? `znak „${bad}” łatwo pomylić z innym; dozwolone znaki: ${CODE_ALPHABET}` : null;
}

const similar = (a: string, b: string) => LOOKALIKES.some((g) => g.includes(a) && g.includes(b));

/** Odległość edycyjna, w której pomylenie podobnych znaków jest tańsze. */
export function codeDistance(query: string, code: string): number {
  const a = [...query];
  const b = [...code];
  let prev = Array.from({ length: b.length + 1 }, (_, j) => j);
  for (let i = 0; i < a.length; i++) {
    const row = Array.from({ length: b.length + 1 }, () => i + 1);
    for (let j = 0; j < b.length; j++) {
      const sub = a[i] === b[j] ? 0 : similar(a[i], b[j]) ? LOOKALIKE_COST : 1;
      row[j + 1] = Math.min(prev[j] + sub, prev[j + 1] + 1, row[j] + 1);
    }
    prev = row;
  }
  return prev[b.length];
}

/** Kod miejsca z pola `code` (po normalizacji). */
export function placeCode(o: { fields: Record<string, unknown> }): string {
  const v = o.fields.code;
  return typeof v === "string" || typeof v === "number" ? normalizeCode(String(v)) : "";
}

/** Czy tekst wygląda jak kod pudełka (do palety poleceń). */
export function looksLikeCode(input: string): boolean {
  const s = input.trim();
  return s.length >= 2 && s.length <= 6 && !/\s/.test(s) && normalizeCode(s).length >= 2;
}

/** Slug z linku `[[slug]]` / `[[slug|Etykieta]]` w polu (np. `in`, `location`). */
export function linkSlug(v: unknown): string | null {
  if (typeof v !== "string") return null;
  const m = /\[\[([^\]|#]+)/.exec(v);
  return m ? m[1].trim().toLowerCase() : null;
}

/** Zdjęcie główne miejsca: ścieżka z pola `photo: '[[projects/…/files/x.jpg]]'`. */
export function placePhoto(o: { fields: Record<string, unknown> }): string | null {
  const v = o.fields.photo;
  if (typeof v !== "string") return null;
  const m = /\[\[([^\]|]+)/.exec(v);
  const path = (m ? m[1] : v).trim();
  return path || null;
}

/** Miejsce, w którym coś stoi (pole `in`). */
export const parentSlug = (o: ObjectData) => linkSlug(o.fields.in);

/** Drzewo miejsc: kolejność do wyświetlenia z głębokością. Pętle i braki rodzica = korzeń. */
export function placeTree(places: ObjectData[]): { place: ObjectData; depth: number }[] {
  const bySlug = new Map(places.map((p) => [p.slug.toLowerCase(), p]));
  const children = new Map<string, ObjectData[]>();
  const roots: ObjectData[] = [];
  const hasLoop = (p: ObjectData) => {
    const seen = new Set<string>([p.slug.toLowerCase()]);
    for (let s = parentSlug(p); s; s = parentSlug(bySlug.get(s)!)) {
      if (seen.has(s)) return true;
      if (!bySlug.has(s)) return false;
      seen.add(s);
    }
    return false;
  };
  for (const p of places) {
    const parent = parentSlug(p);
    if (parent && bySlug.has(parent) && !hasLoop(p)) {
      const list = children.get(parent) ?? [];
      list.push(p);
      children.set(parent, list);
    } else roots.push(p);
  }
  const byTitle = (a: ObjectData, b: ObjectData) => a.title.localeCompare(b.title, "pl", { numeric: true });
  const out: { place: ObjectData; depth: number }[] = [];
  const walk = (list: ObjectData[], depth: number) => {
    for (const p of [...list].sort(byTitle)) {
      out.push({ place: p, depth });
      walk(children.get(p.slug.toLowerCase()) ?? [], depth + 1);
    }
  };
  walk(roots, 0);
  return out;
}

/** Ścieżka miejsca od korzenia, np. „Regał › Półka 2 › Pudło”. */
export function placePath(place: ObjectData, places: ObjectData[]): ObjectData[] {
  const bySlug = new Map(places.map((p) => [p.slug.toLowerCase(), p]));
  const out = [place];
  const seen = new Set([place.slug.toLowerCase()]);
  for (let s = parentSlug(place); s && bySlug.has(s) && !seen.has(s); s = parentSlug(bySlug.get(s)!)) {
    seen.add(s);
    out.unshift(bySlug.get(s)!);
  }
  return out;
}

/** Losowy kod spoza zajętych; unika też kodów bardzo podobnych do zajętych. */
export function randomCode(taken: string[]): string {
  const draw = (len: number) =>
    Array.from({ length: len }, () => CODE_ALPHABET[Math.floor(Math.random() * CODE_ALPHABET.length)]).join("");
  for (let len = CODE_MIN; len <= CODE_MAX; len++) {
    for (const strict of [true, false]) {
      for (let i = 0; i < 200; i++) {
        const code = draw(len);
        if (!taken.some((tk) => (strict ? codeDistance(code, tk) <= MAX_DISTANCE : tk === code))) return code;
      }
    }
  }
  throw new Error("niepoprawne dane: brak wolnych kodów");
}
