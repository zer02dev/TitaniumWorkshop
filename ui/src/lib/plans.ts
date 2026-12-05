// Logika planów: etapy, warianty do porównania, kroki zamieniane w zadania.
//
// Plan w pliku (frontmatter):
//   status: research
//   cost_estimate: 9000
//   time_estimate: 2 weekendy
//   variants:
//     - { name: GT2860RS, cost: 9000, pros: "...", cons: "...", link: "https://..." }
//   chosen: GT2860RS
//   steps:
//     - { title: Montaż turbo, task: "[[montaz-turbo]]" }
//   decision: "[[turbo-zamiast-kompresora]]"
// Treść pliku to notatka z researchu.
import type { ObjectData } from "./api";
import { formatAmount } from "./settings.svelte";
import { t } from "./i18n.svelte";

export const PLAN_STATUSES = [
  { key: "pomysl", get label() { return t("Pomysł"); } },
  { key: "research", get label() { return t("Research"); } },
  { key: "decyzja", get label() { return t("Decyzja"); } },
  { key: "zaplanowane", get label() { return t("Zaplanowane"); } },
  { key: "odrzucone", get label() { return t("Odrzucone"); } },
] as const;

export type PlanStatus = (typeof PLAN_STATUSES)[number]["key"];

const KNOWN = new Set<string>(PLAN_STATUSES.map((s) => s.key));

export function planStatus(p: ObjectData): PlanStatus {
  return p.status && KNOWN.has(p.status) ? (p.status as PlanStatus) : "pomysl";
}

export function planStatusLabel(key: string | null): string {
  return PLAN_STATUSES.find((s) => s.key === key)?.label ?? key ?? t("Pomysł");
}

export interface Variant {
  name: string;
  cost: number | null;
  pros: string;
  cons: string;
  link: string;
}

export interface Step {
  title: string;
  /** Link do utworzonego zadania: "[[slug]]". */
  task: string | null;
}

const str = (v: unknown) => (typeof v === "string" ? v : v == null ? "" : String(v));

export function toNumber(v: unknown): number | null {
  if (typeof v === "number" && Number.isFinite(v)) return v;
  if (typeof v === "string") {
    const n = Number(v.replace(/\s/g, "").replace(",", "."));
    return v.trim() && Number.isFinite(n) ? n : null;
  }
  return null;
}

export function variants(p: ObjectData): Variant[] {
  const raw = p.fields.variants;
  if (!Array.isArray(raw)) return [];
  return raw
    .filter((v) => v && typeof v === "object")
    .map((v) => {
      const o = v as Record<string, unknown>;
      return {
        name: str(o.name),
        cost: toNumber(o.cost),
        pros: str(o.pros),
        cons: str(o.cons),
        link: str(o.link),
      };
    });
}

/** Wariant do zapisu: puste pola pomijamy, żeby YAML był czytelny. */
export function variantToField(v: Variant): Record<string, unknown> {
  const out: Record<string, unknown> = { name: v.name.trim() };
  if (v.cost !== null) out.cost = v.cost;
  if (v.pros.trim()) out.pros = v.pros.trim();
  if (v.cons.trim()) out.cons = v.cons.trim();
  if (v.link.trim()) out.link = v.link.trim();
  return out;
}

export function steps(p: ObjectData): Step[] {
  const raw = p.fields.steps;
  if (!Array.isArray(raw)) return [];
  return raw
    .map((s) => {
      if (typeof s === "string") return { title: s, task: null };
      if (s && typeof s === "object") {
        const o = s as Record<string, unknown>;
        return { title: str(o.title), task: str(o.task) || null };
      }
      return null;
    })
    .filter((s): s is Step => s !== null && s.title.trim() !== "");
}

export function stepToField(s: Step): Record<string, unknown> {
  return s.task ? { title: s.title, task: s.task } : { title: s.title };
}

/** Slug z linku "[[slug]]" / "[[slug|Etykieta]]". */
export function linkSlug(link: string | null | undefined): string | null {
  const m = /^\s*\[\[([^\]|#]+)/.exec(link ?? "");
  return m ? m[1].trim() : null;
}

/**
 * Czy zadanie z kroku zniknęło (np. jest w koszu)? `slugs`: obiekty projektu.
 * Takiego kroku nie pokazujemy, ale zostaje w pliku: zadanie może jeszcze
 * wrócić z kosza albo po prostu nie zdążyło się zsynchronizować.
 */
export function isTaskGone(s: Step, slugs: Set<string>): boolean {
  const slug = linkSlug(s.task)?.toLowerCase();
  return !!slug && !slugs.has(slug);
}

export function chosen(p: ObjectData): string {
  return str(p.fields.chosen);
}

export function costEstimate(p: ObjectData): number | null {
  return toNumber(p.fields.cost_estimate);
}

/** Kwota w walucie vaulta (z ustawień); pusty tekst dla braku kwoty. */
export function formatMoney(n: number | null): string {
  return n === null ? "" : formatAmount(n);
}

/** Treść założenia typu "decyzja" na podstawie planu. */
export function decisionBody(p: ObjectData): string {
  const vs = variants(p);
  const pick = chosen(p);
  // Najpierw `\`, potem `|`, żeby `\|` w tekście nie rozbiło tabeli.
  const cell = (s: string) => s.replace(/\\/g, "\\\\").replace(/\|/g, "\\|").replace(/\n/g, " ") || "–";
  const rows = vs
    .map((v) => `| ${cell(v.name)} | ${cell(formatMoney(v.cost))} | ${cell(v.pros)} | ${cell(v.cons)} |`)
    .join("\n");
  const chosenVariant = vs.find((v) => v.name === pick);
  return [
    "",
    t("## Kontekst"),
    t("Z planu {link}.", { link: `[[${p.slug}|${p.title}]]` }),
    "",
    ...(vs.length > 0 ? [t("## Opcje"), t("| Opcja | Koszt | Plusy | Minusy |"), "|---|---|---|---|", rows, ""] : []),
    t("## Wybór"),
    `**${pick}**${chosenVariant?.pros ? `: ${chosenVariant.pros}` : ""}`,
    "",
  ].join("\n");
}
