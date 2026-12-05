// Budżet: wydatki (inne niż części), koszty części i limity z założeń.
//
// Wydatek w pliku (expenses/):
//   amount: 350            # kwota w zł
//   date: 2026-11-20
//   category: uslugi
//   vendor: Hamownia XYZ   # komu zapłacono (opcjonalnie)
// Treść: notatka, np. zdjęcie paragonu ![[...]].
//
// Limit budżetu: założenie (rodzaj "ograniczenie") z polem `budget`, w regionie
// albo w całym projekcie, np. "Budżet całkowity 40 000 zł" + budget: 40000.
import type { ObjectData } from "./api";
import type { IconName } from "./icons";
import { OUT, SPENT, partStatus, total } from "./parts";
import { toNumber } from "./plans";
import { compareText, t } from "./i18n.svelte";

export const EXPENSE_CATEGORIES: { key: string; label: string }[] = [
  { key: "uslugi", get label() { return t("Usługi i robocizna"); } },
  { key: "narzedzia", get label() { return t("Narzędzia"); } },
  { key: "chemia", get label() { return t("Chemia i płyny"); } },
  { key: "eksploatacja", get label() { return t("Drobne i eksploatacja"); } },
  { key: "transport", get label() { return t("Transport i wysyłka"); } },
  { key: "oplaty", get label() { return t("Opłaty i dokumenty"); } },
  { key: "inne", get label() { return t("Inne"); } },
];

export const PARTS_CATEGORY = { key: "czesci", get label() { return t("Części"); } };

export function expenseCategory(e: ObjectData): { key: string; label: string } {
  const key = typeof e.fields.category === "string" ? e.fields.category : "inne";
  return EXPENSE_CATEGORIES.find((c) => c.key === key) ?? EXPENSE_CATEGORIES[EXPENSE_CATEGORIES.length - 1];
}

export function amount(e: ObjectData): number | null {
  return toNumber(e.fields.amount);
}

const dateOf = (o: ObjectData, keys: string[]) => {
  for (const k of keys) {
    const v = o.fields[k];
    if (typeof v === "string" && /^\d{4}-\d{2}-\d{2}/.test(v)) return v.slice(0, 10);
  }
  return "";
};

export interface LedgerRow {
  kind: "expense" | "part";
  obj: ObjectData;
  date: string;
  title: string;
  category: string;
  vendor: string;
  amount: number | null;
}

/** Wspólna lista: wydatki + części już opłacone (zamówione, dostarczone, zamontowane). */
export function ledger(expenses: ObjectData[], parts: ObjectData[]): LedgerRow[] {
  const rows: LedgerRow[] = [
    ...expenses.map((e) => ({
      kind: "expense" as const,
      obj: e,
      date: dateOf(e, ["date", "created"]),
      title: e.title,
      category: expenseCategory(e).label,
      vendor: typeof e.fields.vendor === "string" ? e.fields.vendor : "",
      amount: amount(e),
    })),
    ...parts
      .filter((p) => SPENT.has(partStatus(p)))
      .map((p) => ({
        kind: "part" as const,
        obj: p,
        date: dateOf(p, ["ordered", "created"]),
        title: p.title,
        category: PARTS_CATEGORY.label,
        vendor: typeof p.fields.shop === "string" ? p.fields.shop : "",
        amount: total(p),
      })),
  ];
  return rows.sort((a, b) => b.date.localeCompare(a.date) || compareText(a.title, b.title));
}

export interface BudgetTotals {
  spent: number;
  partsSpent: number;
  expenses: number;
  /** Części jeszcze do kupienia (planowane). */
  toBuy: number;
  /** Wydane + do kupienia: ile wyniesie całość. */
  forecast: number;
  byCategory: { label: string; value: number }[];
}

export function budgetTotals(expenses: ObjectData[], parts: ObjectData[]): BudgetTotals {
  let partsSpent = 0;
  let toBuy = 0;
  for (const p of parts) {
    const s = partStatus(p);
    const v = total(p);
    if (v === null || OUT.has(s)) continue;
    if (SPENT.has(s)) partsSpent += v;
    else toBuy += v;
  }
  const cats = new Map<string, number>();
  if (partsSpent > 0) cats.set(PARTS_CATEGORY.label, partsSpent);
  let exp = 0;
  for (const e of expenses) {
    const v = amount(e);
    if (v === null) continue;
    exp += v;
    const label = expenseCategory(e).label;
    cats.set(label, (cats.get(label) ?? 0) + v);
  }
  return {
    spent: partsSpent + exp,
    partsSpent,
    expenses: exp,
    toBuy,
    forecast: partsSpent + exp + toBuy,
    byCategory: [...cats.entries()].map(([label, value]) => ({ label, value })).sort((a, b) => b.value - a.value),
  };
}

/** Pierwsze aktywne założenie z polem `budget` (limit w zł). */
export function findLimit(assumptions: ObjectData[]): { obj: ObjectData; value: number } | null {
  for (const a of assumptions) {
    if (a.status && a.status !== "aktywne") continue;
    const v = toNumber(a.fields.budget);
    if (v !== null && v > 0) return { obj: a, value: v };
  }
  return null;
}

/** Stan względem limitu: ok / blisko (>85%) / przekroczony. */
export function limitState(spent: number, limit: number): { pct: number; tone: "ok" | "near" | "over"; icon: IconName } {
  const pct = limit > 0 ? spent / limit : 0;
  if (pct > 1) return { pct, tone: "over", icon: "danger" };
  if (pct > 0.85) return { pct, tone: "near", icon: "warning" };
  return { pct, tone: "ok", icon: "success" };
}
