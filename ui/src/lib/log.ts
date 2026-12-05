// Dziennik budowy: wpisy z datą, czasem pracy, treścią i zdjęciami.
//
// Wpis w pliku (log/):
//   date: 2026-11-27     # dzień pracy
//   hours: 3.5           # czas pracy w godzinach (opcjonalnie)
// Treść: Markdown, zdjęcia jako ![[projects/.../files/zdjecie.jpg]].
import type { ObjectData } from "./api";
import { embeds, isImage } from "./files";
import { toNumber } from "./plans";
import { i18n, t } from "./i18n.svelte";

export function today(): string {
  const d = new Date();
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
}

/** Data wpisu: pole `date`, a gdy go brak, data utworzenia. */
export function entryDate(e: ObjectData): string {
  for (const key of ["date", "created"]) {
    const v = e.fields[key];
    if (typeof v === "string" && /^\d{4}-\d{2}-\d{2}/.test(v)) return v.slice(0, 10);
  }
  return "";
}

export function hours(e: ObjectData): number | null {
  const h = toNumber(e.fields.hours);
  return h !== null && h > 0 ? h : null;
}

export function photos(e: ObjectData): string[] {
  return embeds(e.body).filter(isImage);
}

/** Najnowsze najpierw; przy tej samej dacie: później utworzone wyżej. */
export function sortEntries(list: ObjectData[]): ObjectData[] {
  const created = (e: ObjectData) => (typeof e.fields.created === "string" ? e.fields.created : "");
  return [...list].sort(
    (a, b) => entryDate(b).localeCompare(entryDate(a)) || created(b).localeCompare(created(a)),
  );
}

const MONTHS = [
  "styczeń",
  "luty",
  "marzec",
  "kwiecień",
  "maj",
  "czerwiec",
  "lipiec",
  "sierpień",
  "wrzesień",
  "październik",
  "listopad",
  "grudzień",
];
const MONTHS_EN = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const MONTHS_SHORT_EN = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const WEEKDAYS_EN = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
const MONTHS_SHORT = ["sty", "lut", "mar", "kwi", "maj", "cze", "lip", "sie", "wrz", "paź", "lis", "gru"];
const WEEKDAYS = ["niedziela", "poniedziałek", "wtorek", "środa", "czwartek", "piątek", "sobota"];

export function monthLabel(iso: string): string {
  if (!iso) return t("Bez daty");
  const [y, m] = iso.split("-").map(Number);
  return `${(i18n.lang === "en" ? MONTHS_EN : MONTHS)[m - 1]} ${y}`;
}

export function dayParts(iso: string): { day: string; month: string; weekday: string } {
  if (!iso) return { day: "–", month: "", weekday: "" };
  const [y, m, d] = iso.split("-").map(Number);
  return {
    day: String(d),
    month: (i18n.lang === "en" ? MONTHS_SHORT_EN : MONTHS_SHORT)[m - 1],
    weekday: (i18n.lang === "en" ? WEEKDAYS_EN : WEEKDAYS)[new Date(y, m - 1, d).getDay()],
  };
}

export function formatHours(h: number): string {
  const s = Number.isInteger(h) ? String(h) : (i18n.lang === "en" ? h.toFixed(1) : h.toFixed(1).replace(".", ","));
  return `${s} h`;
}

/** Krótki podgląd treści bez znaczników, zdjęć i linków. */
export function snippet(body: string, max = 180): string {
  return body
    .replace(/!\[\[[^\]]*\]\]/g, " ")
    .replace(/!\[[^\]]*\]\([^)]*\)/g, " ")
    .replace(/\[\[([^\]|]+)\|([^\]]+)\]\]/g, "$2")
    .replace(/\[\[([^\]]+)\]\]/g, "$1")
    .replace(/\[![\w-]+\][+-]?/g, "")
    .replace(/^\s*\|?[-:| ]+\|?\s*$/gm, "")
    .replace(/[#>*_`|]/g, " ")
    .replace(/^\s*[-+]\s+(\[[ xX]\]\s*)?/gm, "")
    .replace(/\s+/g, " ")
    .trim()
    .slice(0, max);
}
