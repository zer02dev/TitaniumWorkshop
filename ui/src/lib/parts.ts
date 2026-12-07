// Logika części (BOM): statusy, pola, kwoty.
//
// Część w pliku (frontmatter):
//   status: zamowiona
//   manufacturer: Garrett
//   part_number: 836026-5001S
//   shop: Turbo-Tec
//   link: https://...
//   price: 9000        # cena za sztukę, zł
//   quantity: 1
//   ordered: 2026-11-20
//   location: '[[pudlo-tloki]]'   # gdzie leży (miejsce w magazynie)
// Treść pliku to notatka.
import type { ObjectData } from "./api";
import { toNumber } from "./plans";
import { t } from "./i18n.svelte";

export const PART_STATUSES = [
  { key: "planowana", get label() { return t("Planowana"); } },
  { key: "zamowiona", get label() { return t("Zamówiona"); } },
  { key: "dostarczona", get label() { return t("Dostarczona"); } },
  { key: "zamontowana", get label() { return t("Zamontowana"); } },
  { key: "zdemontowana", get label() { return t("Zdemontowana"); } },
  { key: "zwrot", get label() { return t("Zwrot"); } },
  { key: "do-sprzedazy", get label() { return t("Do sprzedaży"); } },
] as const;

export type PartStatus = (typeof PART_STATUSES)[number]["key"];

const KNOWN = new Set<string>(PART_STATUSES.map((s) => s.key));

export function partStatus(p: ObjectData): PartStatus {
  return p.status && KNOWN.has(p.status) ? (p.status as PartStatus) : "planowana";
}

export function partStatusLabel(key: string | null): string {
  return PART_STATUSES.find((s) => s.key === key)?.label ?? key ?? t("Planowana");
}

/** Statusy, przy których pieniądze są już wydane. */
export const SPENT: ReadonlySet<PartStatus> = new Set(["zamowiona", "dostarczona", "zamontowana"]);
/** Statusy poza budżetem budowy (zwrócone, na sprzedaż, zdjęte z auta i odłożone). */
export const OUT: ReadonlySet<PartStatus> = new Set(["zwrot", "do-sprzedazy", "zdemontowana"]);
/** Części, które odchodzą z projektu: na liście są przekreślone. Zdemontowana
 *  część nadal jest nasza (leży w magazynie), więc nie jest przekreślona. */
export const GONE: ReadonlySet<PartStatus> = new Set(["zwrot", "do-sprzedazy"]);

const str = (v: unknown) => (typeof v === "string" ? v : typeof v === "number" ? String(v) : "");

export const fieldStr = (p: ObjectData, key: string) => str(p.fields[key]);

export function unitPrice(p: ObjectData): number | null {
  return toNumber(p.fields.price);
}

export function quantity(p: ObjectData): number {
  const q = toNumber(p.fields.quantity);
  return q !== null && q > 0 ? q : 1;
}

/** Cena × ilość (null, gdy brak ceny). */
export function total(p: ObjectData): number | null {
  const price = unitPrice(p);
  return price === null ? null : price * quantity(p);
}

export interface PartTotals {
  /** Wszystko poza zwrotami i częściami na sprzedaż. */
  all: number;
  spent: number;
  toBuy: number;
  /** Ile części nie ma ceny (sumy są wtedy niepełne). */
  missingPrice: number;
}

export function totals(parts: ObjectData[]): PartTotals {
  const t: PartTotals = { all: 0, spent: 0, toBuy: 0, missingPrice: 0 };
  for (const p of parts) {
    const s = partStatus(p);
    if (OUT.has(s)) continue;
    const v = total(p);
    if (v === null) {
      t.missingPrice++;
      continue;
    }
    t.all += v;
    if (SPENT.has(s)) t.spent += v;
    else t.toBuy += v;
  }
  return t;
}
