// Ustawienia: vaulta (w .titanium/vault.toml, synchronizują się z danymi)
// i lokalne dla tego komputera (localStorage).
import type { VaultSettings } from "./api";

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
  textSize: (localStorage.getItem("ui.textSize") as TextSize | null) ?? "normal",
});

export function applyVaultSettings(s: VaultSettings) {
  settings.currency = s.currency;
  settings.newProjectRegions = s.new_project_regions;
  settings.hiddenModules = s.hidden_modules;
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
