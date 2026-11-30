// Ustawienia: vaulta (w .titanium/vault.toml, synchronizują się z danymi)
// i lokalne dla tego komputera (localStorage).
import type { RegionCategory, VaultSettings } from "./api";
import type { IconName } from "./icons";

export interface Currency {
  code: string;
  symbol: string;
  /** Symbol przed kwotą ($ 120), a nie po niej (120 zł). */
  prefix: boolean;
  label: string;
}

export const CURRENCIES: Currency[] = [
  { code: "PLN", symbol: "zł", prefix: false, label: "Złoty polski" },
  { code: "EUR", symbol: "€", prefix: false, label: "Euro" },
  { code: "USD", symbol: "$", prefix: true, label: "Dolar amerykański" },
  { code: "GBP", symbol: "£", prefix: true, label: "Funt brytyjski" },
  { code: "CHF", symbol: "CHF", prefix: false, label: "Frank szwajcarski" },
  { code: "CZK", symbol: "Kč", prefix: false, label: "Korona czeska" },
  { code: "SEK", symbol: "kr", prefix: false, label: "Korona szwedzka" },
  { code: "NOK", symbol: "kr", prefix: false, label: "Korona norweska" },
];

export const DEFAULT_REGIONS = ["Silnik", "Napęd", "Zawieszenie", "Hamulce", "Elektryka", "Nadwozie", "Wnętrze", "Ogólne"];

/** Lista tej kategorii jest w `new_project_regions` (znają ją też starsze wersje). */
export const MAIN_CATEGORY = "motoryzacja";

export const BUILTIN_CATEGORIES: (RegionCategory & { icon: IconName })[] = [
  { id: MAIN_CATEGORY, name: "Motoryzacja", icon: "car", regions: DEFAULT_REGIONS },
  {
    id: "podroze",
    name: "Podróże",
    icon: "compass",
    regions: ["Trasa", "Transport", "Noclegi", "Atrakcje", "Jedzenie", "Pakowanie", "Dokumenty", "Ogólne"],
  },
  {
    id: "dom",
    name: "Dom i remont",
    icon: "home",
    regions: ["Kuchnia", "Łazienka", "Salon", "Sypialnia", "Instalacje", "Elewacja i dach", "Ogród", "Ogólne"],
  },
  {
    id: "warsztat",
    name: "Warsztat i meble",
    icon: "hammer",
    regions: ["Projekt", "Materiały", "Narzędzia", "Konstrukcja", "Montaż", "Wykończenie", "Ogólne"],
  },
  {
    id: "elektronika",
    name: "Elektronika",
    icon: "chip",
    regions: ["Schemat", "Płytka", "Zasilanie", "Czujniki", "Oprogramowanie", "Obudowa", "Testy", "Ogólne"],
  },
  {
    id: "aplikacje",
    name: "Aplikacje i strony",
    icon: "monitor",
    regions: ["Wymagania", "Wygląd", "Funkcje", "Dane", "Testy", "Wdrożenie", "Ogólne"],
  },
  {
    id: "wydarzenia",
    name: "Wydarzenia",
    icon: "calendar",
    regions: ["Miejsce", "Goście", "Program", "Jedzenie", "Dekoracje", "Transport", "Ogólne"],
  },
  {
    id: "nauka",
    name: "Nauka",
    icon: "book",
    regions: ["Plan nauki", "Materiały", "Ćwiczenia", "Projekty", "Egzaminy", "Ogólne"],
  },
];

export interface CategoryView extends RegionCategory {
  icon: IconName;
  builtin: boolean;
  /** Wbudowana kategoria z inną listą niż domyślna. */
  changed: boolean;
}

/** Wszystkie kategorie: wbudowane (z Twoimi zmianami), a po nich własne. */
export function regionCategories(): CategoryView[] {
  const saved = settings.regionCategories;
  const builtin = BUILTIN_CATEGORIES.map((c) => {
    const regions =
      c.id === MAIN_CATEGORY ? settings.newProjectRegions : (saved.find((s) => s.id === c.id)?.regions ?? c.regions);
    const changed = regions.length !== c.regions.length || regions.some((r, i) => r !== c.regions[i]);
    return { ...c, regions, builtin: true, changed };
  });
  const own = saved
    .filter((s) => !BUILTIN_CATEGORIES.some((c) => c.id === s.id))
    .map((s): CategoryView => ({ ...s, icon: "folder", builtin: false, changed: false }));
  return [...builtin, ...own];
}

export type TextSize = "small" | "normal" | "large";
export const TEXT_SIZES: { key: TextSize; label: string; zoom: number }[] = [
  { key: "small", label: "Mały", zoom: 0.9 },
  { key: "normal", label: "Normalny", zoom: 1 },
  { key: "large", label: "Duży", zoom: 1.12 },
];

export const settings = $state({
  currency: "PLN",
  newProjectRegions: [...DEFAULT_REGIONS],
  hiddenModules: [] as string[],
  regionCategories: [] as RegionCategory[],
  textSize: (localStorage.getItem("ui.textSize") as TextSize | null) ?? "normal",
});

export function applyVaultSettings(s: VaultSettings) {
  settings.currency = s.currency;
  settings.newProjectRegions = s.new_project_regions;
  settings.hiddenModules = s.hidden_modules;
  settings.regionCategories = s.region_categories;
}

export function currency(): Currency {
  const code = settings.currency;
  return CURRENCIES.find((c) => c.code === code) ?? { code, symbol: code, prefix: false, label: code };
}

/** Symbol waluty do etykiet pól z kwotą. */
export function currencySymbol(): string {
  return currency().symbol;
}

const money = new Intl.NumberFormat("pl-PL", { maximumFractionDigits: 0 });

/** Kwota z walutą vaulta: „12 500 zł”, „$ 12 500”. */
export function formatAmount(n: number): string {
  const c = currency();
  return c.prefix ? `${c.symbol} ${money.format(n)}` : `${money.format(n)} ${c.symbol}`;
}

export function zoomFor(size: TextSize): number {
  return TEXT_SIZES.find((t) => t.key === size)?.zoom ?? 1;
}
