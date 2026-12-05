// Tłumaczenia interfejsu. Kluczem jest polski tekst (tak jak w kodzie),
// a słownik `en` podaje jego angielską wersję. `t()` przyjmuje tylko klucze
// ze słownika, więc svelte-check wyłapie tekst bez tłumaczenia.
//
// Formy liczby mnogiej rozdziela „|”: po polsku 1|2–4|5+ („plik|pliki|plików”),
// po angielsku 1|reszta („file|files”). Zmienne: „{name}”.
import { en } from "./i18n/en";
import { translateError } from "./i18n/errors";

export type Lang = "pl" | "en";
export type Key = keyof typeof en;

export const LANGUAGES: { key: Lang; label: string }[] = [
  { key: "en", label: "English" },
  { key: "pl", label: "Polski" },
];

const STORAGE_KEY = "ui.lang";

/** Zapisany wybór albo język systemu: polski dla polskiego, angielski dla reszty. */
function initialLang(): Lang {
  try {
    const saved = localStorage.getItem(STORAGE_KEY);
    if (saved === "pl" || saved === "en") return saved;
  } catch {
    // Brak localStorage: zostaje język systemu.
  }
  const langs = typeof navigator === "undefined" ? [] : (navigator.languages ?? [navigator.language]);
  return langs[0]?.toLowerCase().startsWith("pl") ? "pl" : "en";
}

export const i18n = $state({ lang: initialLang() });

export function setLang(lang: Lang) {
  i18n.lang = lang;
  try {
    localStorage.setItem(STORAGE_KEY, lang);
  } catch {
    // Bez zapisu: wybór działa do zamknięcia aplikacji.
  }
  document.documentElement.lang = lang;
}

if (typeof document !== "undefined") document.documentElement.lang = i18n.lang;

type Vars = Record<string, string | number>;

function fill(text: string, vars?: Vars): string {
  if (!vars) return text;
  return text.replace(/\{(\w+)\}/g, (all, name: string) => (name in vars ? String(vars[name]) : all));
}

/** Tekst w bieżącym języku. W szablonach jest reaktywny (czyta `i18n.lang`). */
export function t(key: Key, vars?: Vars): string {
  return fill(i18n.lang === "en" ? en[key] : key, vars);
}

/** Polska odmiana liczebnika: 1 zadanie, 2–4 zadania, 5+ zadań (ale 22–24 zadania). */
function polishForm(n: number): 0 | 1 | 2 {
  if (n === 1) return 0;
  const d = n % 10;
  const h = n % 100;
  return d >= 2 && d <= 4 && (h < 12 || h > 14) ? 1 : 2;
}

/** Tekst z liczbą: `tn(3, "{n} plik|{n} pliki|{n} plików")`. `{n}` to liczba. */
export function tn(n: number, key: Key, vars?: Vars): string {
  const en_ = i18n.lang === "en";
  const forms = (en_ ? en[key] : key).split("|");
  const i = en_ ? (n === 1 ? 0 : 1) : polishForm(n);
  return fill(forms[Math.min(i, forms.length - 1)], { n, ...vars });
}

/** Locale do dat i liczb. */
export function locale(): string {
  return i18n.lang === "en" ? "en-GB" : "pl-PL";
}

/** Porównanie nazw do sortowania list. */
export function compareText(a: string, b: string, numeric = false): number {
  return a.localeCompare(b, i18n.lang, numeric ? { numeric: true } : undefined);
}

/** Komunikat błędu do pokazania. Błędy z Rusta są po polsku: po angielsku
 *  tłumaczymy znane komunikaty, a nieznane pokazujemy bez zmian. */
export function errorText(e: unknown): string {
  const text = (e instanceof Error ? e.message : String(e)).replace(/^Error: /, "");
  return i18n.lang === "en" ? translateError(text) : text;
}
