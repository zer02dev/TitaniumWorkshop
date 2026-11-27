// Założenia projektowe: cele, ograniczenia, wymagania, poza zakresem, decyzje.
//
// Założenie w pliku (assumptions/):
//   kind: ograniczenie        # cel | ograniczenie | wymaganie | poza-zakresem | decyzja
//   status: aktywne           # aktywne | zmienione | porzucone
//   budget: 15000             # tylko dla limitu budżetu (opcjonalnie)
//   decided: 2026-11-20       # data decyzji (opcjonalnie)
//   supersedes: '[[stare]]'   # które założenie to zastępuje
// Treść: uzasadnienie / szczegóły.
import type { ObjectData } from "./api";
import { currency } from "./settings.svelte";

export const KINDS = [
  { key: "cel", label: "Cel" },
  { key: "ograniczenie", label: "Ograniczenie" },
  { key: "wymaganie", label: "Wymaganie" },
  { key: "poza-zakresem", label: "Poza zakresem" },
  { key: "decyzja", label: "Decyzja" },
] as const;

export const STATUSES = [
  { key: "aktywne", label: "Aktywne" },
  { key: "zmienione", label: "Zmienione" },
  { key: "porzucone", label: "Porzucone" },
] as const;

export const KIND_LABELS: Record<string, string> = Object.fromEntries(KINDS.map((k) => [k.key, k.label]));

export function kindOf(a: ObjectData): string {
  return typeof a.fields.kind === "string" ? a.fields.kind : "cel";
}

export function isActive(a: ObjectData): boolean {
  return !a.status || a.status === "aktywne";
}

/** Kolejność na liście: rodzaj (wg KINDS), potem tytuł. */
export function sortAssumptions(list: ObjectData[]): ObjectData[] {
  const order = (a: ObjectData) => {
    const i = KINDS.findIndex((k) => k.key === kindOf(a));
    return i < 0 ? KINDS.length : i;
  };
  return [...list].sort((a, b) => order(a) - order(b) || a.title.localeCompare(b.title, "pl"));
}

const escapeRe = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

/** Kwota w walucie vaulta z tekstu: "Budżet 30 000 zł" → 30000, "do 15k zł" → 15000, "$ 2000" → 2000. */
export function amountInText(text: string): number | null {
  const c = currency();
  const unit = [...new Set([c.symbol, c.code])].map(escapeRe).join("|");
  const num = String.raw`(\d{1,3}(?:[  .]\d{3})+|\d+)(?:,\d+)?\s*(k|tys\.?)?`;
  const m =
    new RegExp(String.raw`${num}\s*(?:${unit})(?!\p{L})`, "iu").exec(text) ??
    new RegExp(String.raw`(?<!\p{L})(?:${unit})\s*${num}`, "iu").exec(text);
  if (!m) return null;
  let n = Number(m[1].replace(/[  .]/g, ""));
  if (m[2]) n *= 1000;
  return Number.isFinite(n) && n > 0 ? n : null;
}
