// Ustawienia: vaulta (w .titanium/vault.toml, synchronizują się z danymi)
// i lokalne dla tego komputera (localStorage).
import type { RegionCategory, TaskStatusDef, VaultSettings } from "./api";
import type { IconName } from "./icons";
import { i18n, locale, t, type Lang } from "./i18n.svelte";

export interface Currency {
  code: string;
  symbol: string;
  /** Symbol przed kwotą ($ 120), a nie po niej (120 zł). */
  prefix: boolean;
  label: string;
}

export const CURRENCIES: Currency[] = [
  { code: "PLN", symbol: "zł", prefix: false, get label() { return t("Złoty polski"); } },
  { code: "EUR", symbol: "€", prefix: false, get label() { return t("Euro"); } },
  { code: "USD", symbol: "$", prefix: true, get label() { return t("Dolar amerykański"); } },
  { code: "GBP", symbol: "£", prefix: true, get label() { return t("Funt brytyjski"); } },
  { code: "CHF", symbol: "CHF", prefix: false, get label() { return t("Frank szwajcarski"); } },
  { code: "CZK", symbol: "Kč", prefix: false, get label() { return t("Korona czeska"); } },
  { code: "SEK", symbol: "kr", prefix: false, get label() { return t("Korona szwedzka"); } },
  { code: "NOK", symbol: "kr", prefix: false, get label() { return t("Korona norweska"); } },
];

/** Domyślne listy regionów po polsku i po angielsku. Lista zapisana w vaulcie,
 *  która równa się którejś z nich, to wciąż lista domyślna: pokazujemy ją
 *  w bieżącym języku (Rust zakłada w nowym vaulcie listę polską). */
const REGION_LISTS = {
  motoryzacja: {
    pl: ["Silnik", "Napęd", "Zawieszenie", "Hamulce", "Elektryka", "Nadwozie", "Wnętrze", "Ogólne"],
    en: ["Engine", "Drivetrain", "Suspension", "Brakes", "Electrics", "Body", "Interior", "General"],
  },
  podroze: {
    pl: ["Trasa", "Transport", "Noclegi", "Atrakcje", "Jedzenie", "Pakowanie", "Dokumenty", "Ogólne"],
    en: ["Route", "Transport", "Accommodation", "Sights", "Food", "Packing", "Documents", "General"],
  },
  dom: {
    pl: ["Kuchnia", "Łazienka", "Salon", "Sypialnia", "Instalacje", "Elewacja i dach", "Ogród", "Ogólne"],
    en: ["Kitchen", "Bathroom", "Living room", "Bedroom", "Utilities", "Facade and roof", "Garden", "General"],
  },
  warsztat: {
    pl: ["Projekt", "Materiały", "Narzędzia", "Konstrukcja", "Montaż", "Wykończenie", "Ogólne"],
    en: ["Design", "Materials", "Tools", "Structure", "Assembly", "Finishing", "General"],
  },
  elektronika: {
    pl: ["Schemat", "Płytka", "Zasilanie", "Czujniki", "Oprogramowanie", "Obudowa", "Testy", "Ogólne"],
    en: ["Schematic", "PCB", "Power", "Sensors", "Firmware", "Enclosure", "Testing", "General"],
  },
  aplikacje: {
    pl: ["Wymagania", "Wygląd", "Funkcje", "Dane", "Testy", "Wdrożenie", "Ogólne"],
    en: ["Requirements", "Design", "Features", "Data", "Testing", "Deployment", "General"],
  },
  wydarzenia: {
    pl: ["Miejsce", "Goście", "Program", "Jedzenie", "Dekoracje", "Transport", "Ogólne"],
    en: ["Venue", "Guests", "Schedule", "Food", "Decorations", "Transport", "General"],
  },
  nauka: {
    pl: ["Plan nauki", "Materiały", "Ćwiczenia", "Projekty", "Egzaminy", "Ogólne"],
    en: ["Study plan", "Materials", "Exercises", "Projects", "Exams", "General"],
  },
} satisfies Record<string, Record<Lang, string[]>>;

const sameList = (a: string[], b: string[]) => a.length === b.length && a.every((x, i) => x === b[i]);

/** Domyślna lista w bieżącym języku, jeśli `list` to domyślna lista kategorii. */
function localized(id: string, list: string[]): string[] {
  const lists = REGION_LISTS[id as keyof typeof REGION_LISTS];
  return lists && (sameList(list, lists.pl) || sameList(list, lists.en)) ? lists[i18n.lang] : list;
}

/** Regiony nowego projektu z ustawień vaulta (domyślna lista w bieżącym języku). */
export function newProjectRegions(): string[] {
  return localized(MAIN_CATEGORY, settings.newProjectRegions);
}

export const DEFAULT_REGIONS = REGION_LISTS.motoryzacja.pl;

/** Lista tej kategorii jest w `new_project_regions` (znają ją też starsze wersje). */
export const MAIN_CATEGORY = "motoryzacja";

const CATEGORY_INFO: { id: keyof typeof REGION_LISTS; name: string; icon: IconName }[] = [
  { id: "motoryzacja", get name() { return t("Motoryzacja"); }, icon: "car" },
  { id: "podroze", get name() { return t("Podróże"); }, icon: "compass" },
  { id: "dom", get name() { return t("Dom i remont"); }, icon: "home" },
  { id: "warsztat", get name() { return t("Warsztat i meble"); }, icon: "hammer" },
  { id: "elektronika", get name() { return t("Elektronika"); }, icon: "chip" },
  { id: "aplikacje", get name() { return t("Aplikacje i strony"); }, icon: "monitor" },
  { id: "wydarzenia", get name() { return t("Wydarzenia"); }, icon: "calendar" },
  { id: "nauka", get name() { return t("Nauka"); }, icon: "book" },
];

/** Wbudowane kategorie: nazwa i regiony w bieżącym języku. */
export const BUILTIN_CATEGORIES: (RegionCategory & { icon: IconName })[] = CATEGORY_INFO.map((c) => ({
  id: c.id,
  icon: c.icon,
  get name() {
    return c.name;
  },
  get regions() {
    return REGION_LISTS[c.id][i18n.lang];
  },
}));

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
    const own = c.id === MAIN_CATEGORY ? settings.newProjectRegions : saved.find((s) => s.id === c.id)?.regions;
    const regions = own ? localized(c.id, own) : c.regions;
    const changed = !sameList(regions, c.regions);
    return { ...c, regions, builtin: true, changed };
  });
  const own = saved
    .filter((s) => !BUILTIN_CATEGORIES.some((c) => c.id === s.id))
    .map((s): CategoryView => ({ ...s, icon: "folder", builtin: false, changed: false }));
  return [...builtin, ...own];
}

export type TextSize = "small" | "normal" | "large";
export const TEXT_SIZES: { key: TextSize; label: string; zoom: number }[] = [
  { key: "small", get label() { return t("Mały"); }, zoom: 0.9 },
  { key: "normal", get label() { return t("Normalny"); }, zoom: 1 },
  { key: "large", get label() { return t("Duży"); }, zoom: 1.12 },
];

/** Wbudowane kolumny zadań, jak `DEFAULT_TASK_STATUSES` w Ruście. */
export const DEFAULT_TASK_STATUSES: TaskStatusDef[] = [
  { key: "do-zrobienia", name: "", done: false },
  { key: "w-trakcie", name: "", done: false },
  { key: "wstrzymane", name: "", done: false },
  { key: "zrobione", name: "", done: true },
];

export const settings = $state({
  currency: "PLN",
  newProjectRegions: [...DEFAULT_REGIONS],
  hiddenModules: [] as string[],
  regionCategories: [] as RegionCategory[],
  taskStatuses: DEFAULT_TASK_STATUSES.map((c) => ({ ...c })),
  textSize: (localStorage.getItem("ui.textSize") as TextSize | null) ?? "normal",
});

/** Prośba z innego widoku o otwarcie ustawień, np. kolumn zadań z tablicy. */
export const settingsRequest = $state<{ section: "taskColumns" | null }>({ section: null });

export function applyVaultSettings(s: VaultSettings) {
  settings.currency = s.currency;
  settings.newProjectRegions = s.new_project_regions;
  settings.hiddenModules = s.hidden_modules;
  settings.regionCategories = s.region_categories;
  // Starszy backend (np. demo) może nie mieć tego pola.
  settings.taskStatuses = s.task_statuses?.length ? s.task_statuses : DEFAULT_TASK_STATUSES.map((c) => ({ ...c }));
}

export function currency(): Currency {
  const code = settings.currency;
  return CURRENCIES.find((c) => c.code === code) ?? { code, symbol: code, prefix: false, label: code };
}

/** Symbol waluty do etykiet pól z kwotą. */
export function currencySymbol(): string {
  return currency().symbol;
}


/** Kwota z walutą vaulta: „12 500 zł”, „$ 12 500”. */
const money = (n: number) => n.toLocaleString(locale(), { maximumFractionDigits: 0 });

export function formatAmount(n: number): string {
  const c = currency();
  return c.prefix ? `${c.symbol} ${money(n)}` : `${money(n)} ${c.symbol}`;
}

export function zoomFor(size: TextSize): number {
  return TEXT_SIZES.find((t) => t.key === size)?.zoom ?? 1;
}
