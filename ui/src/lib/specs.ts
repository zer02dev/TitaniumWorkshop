// Specyfikacje: ściąga do warsztatu (momenty, płyny, wymiary, kody).
//
// Specyfikacja w pliku (specs/):
//   category: moment
//   source: TIS BMW            # skąd dane (opcjonalnie)
//   items:
//     - { name: Śruby kolektora, value: "25", unit: Nm }
//     - { name: Nakrętki turbo, value: "30", unit: Nm, note: "z pastą miedzianą" }
// Starszy, prosty zapis `value: 6,5 l 5W-40` też jest czytany (jako jeden wiersz).
import type { ObjectData } from "./api";
import type { IconName } from "./icons";
import { t } from "./i18n.svelte";

export const SPEC_CATEGORIES: { key: string; label: string; icon: IconName }[] = [
  { key: "moment", get label() { return t("Momenty dokręcania"); }, icon: "wrench" },
  { key: "plyny", get label() { return t("Płyny i pojemności"); }, icon: "droplet" },
  { key: "wymiary", get label() { return t("Wymiary i luzy"); }, icon: "ruler" },
  { key: "elektryka", get label() { return t("Elektryka"); }, icon: "zap" },
  { key: "kody", get label() { return t("Kody i numery"); }, icon: "hash" },
  { key: "inne", get label() { return t("Inne"); }, icon: "spec" },
];

export function category(s: ObjectData): (typeof SPEC_CATEGORIES)[number] {
  const key = typeof s.fields.category === "string" ? s.fields.category : "inne";
  return SPEC_CATEGORIES.find((c) => c.key === key) ?? SPEC_CATEGORIES[SPEC_CATEGORIES.length - 1];
}

export interface SpecItem {
  name: string;
  value: string;
  unit: string;
  note: string;
}

const str = (v: unknown) => (typeof v === "string" ? v : typeof v === "number" ? String(v) : "");

export function items(s: ObjectData): SpecItem[] {
  const raw = s.fields.items;
  if (Array.isArray(raw)) {
    return raw
      .filter((r) => r && typeof r === "object")
      .map((r) => {
        const o = r as Record<string, unknown>;
        return { name: str(o.name), value: str(o.value), unit: str(o.unit), note: str(o.note) };
      });
  }
  // Prosty zapis: jedno pole `value`.
  const single = str(s.fields.value);
  return single ? [{ name: "", value: single, unit: "", note: "" }] : [];
}

/** Wiersz do zapisu: puste pola pomijamy, żeby YAML był czytelny. */
export function itemToField(i: SpecItem): Record<string, unknown> {
  const out: Record<string, unknown> = {};
  if (i.name.trim()) out.name = i.name.trim();
  out.value = i.value.trim();
  if (i.unit.trim()) out.unit = i.unit.trim();
  if (i.note.trim()) out.note = i.note.trim();
  return out;
}

export const isEmptyItem = (i: SpecItem) => !i.name.trim() && !i.value.trim() && !i.unit.trim() && !i.note.trim();

/** Tekst do wyszukiwania (bez wielkości liter). */
export function searchText(s: ObjectData): string {
  return [s.title, category(s).label, ...items(s).flatMap((i) => [i.name, i.value, i.unit, i.note])]
    .join(" ")
    .toLowerCase();
}
