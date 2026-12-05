// Panel „Serwer”. Typy odpowiadają crates/sync/src/api.rs. Uprawnienia
// sprawdza serwer, więc ukrycie przycisku nie jest zabezpieczeniem.
import { invoke } from "@tauri-apps/api/core";
import type { Role } from "./sync";
import { locale, t, tn } from "./i18n.svelte";

export interface DiskSpace {
  free: number;
  total: number;
}

/** Wynik skryptu systemowego. `null` zawsze znaczy „nieznane”. */
export interface HostStatus {
  time_ms: number;
  /** Starszy skrypt nie podaje procesora ani pamięci. */
  cpu?: {
    /** Średnie użycie z ostatnich `average_ms`. */
    percent: number | null;
    average_ms: number | null;
    load_15: number | null;
    threads: number | null;
  };
  memory?: { total: number | null; available: number | null };
  disks?: {
    name: string;
    healthy: boolean | null;
    temperature_c: number | null;
    power_on_hours: number | null;
    reallocated: number | null;
    pending: number | null;
    uncorrectable: number | null;
  }[];
  btrfs?: {
    path: string;
    errors: number | null;
    scrub_started_ms: number | null;
    scrub_finished: boolean | null;
    scrub_clean: boolean | null;
  }[];
  snapshots?: Record<string, number> | null;
  services?: { name: string; finished_ms: number | null; ok: boolean | null }[];
}

export interface ServerOverview {
  version: string;
  started_ms: number;
  now_ms: number;
  data_disk: DiskSpace | null;
  state_disk: DiskSpace | null;
  /** Poniżej tylu wolnych bajtów serwer nie przyjmuje nowych treści. */
  reserve: number;
  export_ms: number | null;
  export_error: string | null;
  mirror_errors: string[];
  host: HostStatus | null;
}

export interface ServerDevice {
  id: string;
  name: string;
  role: Role;
  vaults: string[];
  created_ms: number;
  last_seen_ms: number | null;
  revoked_ms: number | null;
}

export interface DeviceChange {
  name?: string;
  role?: Role;
  vaults?: string[];
}

export interface ServerEvent {
  id: number;
  time_ms: number;
  kind: string;
  device_id: string | null;
  device_name: string | null;
  detail: string;
}

export interface FileVersion {
  seq: number;
  chain: string;
}

export interface HistoryItem {
  entry: {
    /** `blob` = null: plik usunięto. */
    op: { path: string; blob: { hash: string; size: number } | null };
    device_id: string;
    time_ms: number;
    version: FileVersion;
  };
  device_name: string | null;
}

export interface VersionPreview {
  size: number;
  /** null: plik binarny albo za duży. */
  text: string | null;
}

/** Tyle pozycji ma pełna strona historii i zdarzeń. */
export const PAGE = 500;

export interface ServerBackend {
  overview(): Promise<ServerOverview>;
  devices(): Promise<ServerDevice[]>;
  updateDevice(id: string, change: DeviceChange): Promise<ServerDevice>;
  revokeDevice(id: string): Promise<void>;
  /** Od najnowszych; `before`: tylko starsze niż ten numer. */
  events(before?: number): Promise<ServerEvent[]>;
  history(vault: string, query: { path?: string; before?: number }): Promise<HistoryItem[]>;
  preview(vault: string, path: string, seq: number): Promise<VersionPreview>;
  /** `parent`: bieżąca wersja, którą widzi użytkownik. Nowsza zatrzyma przywracanie. */
  restore(vault: string, path: string, seq: number, parent: FileVersion): Promise<void>;
}

export const tauriServer: ServerBackend = {
  overview: () => invoke("server_overview"),
  devices: () => invoke("server_devices"),
  updateDevice: (id, change) => invoke("update_device", { id, change }),
  revokeDevice: (id) => invoke("revoke_device", { id }),
  events: (before) => invoke("server_events", { before: before ?? null }),
  history: (vault, query) => invoke("server_history", { vault, query }),
  preview: (vault, path, seq) => invoke("preview_version", { vault, path, seq }),
  restore: (vault, path, seq, parent) => invoke("restore_version", { vault, path, seq, parent }),
};

const EXPORT_LATE = 3 * 60 * 60 * 1000;

const unhealthy = (d: NonNullable<HostStatus["disks"]>[number]) =>
  d.healthy === false || [d.reallocated, d.pending, d.uncorrectable].some((n) => (n ?? 0) > 0);

/** Problemy do pokazania. Brak danych nie jest problemem, ale nie znaczy też „w porządku”. */
export function serverWarnings(o: ServerOverview): string[] {
  const out: string[] = [];
  if (o.data_disk && o.data_disk.free < o.reserve) {
    out.push(t("Na dysku z danymi brakuje miejsca. Serwer nie przyjmuje nowych plików."));
  } else if (o.data_disk && o.data_disk.free < o.reserve * 2) {
    out.push(t("Na dysku z danymi kończy się miejsce."));
  }
  if (o.export_error) out.push(t("Kopia bazy nie powiodła się: {error}", { error: o.export_error }));
  else if (o.export_ms === null) out.push(t("Nie ma jeszcze kopii bazy."));
  else if (o.now_ms - o.export_ms > EXPORT_LATE) out.push(t("Kopia bazy jest starsza niż 3 godziny."));
  out.push(...o.mirror_errors.map((e) => t("Czytelna kopia plików: {error}", { error: e })));
  for (const d of o.host?.disks ?? []) if (unhealthy(d)) out.push(t("Dysk {name} zgłasza problemy.", { name: d.name }));
  for (const b of o.host?.btrfs ?? []) {
    if ((b.errors ?? 0) > 0) out.push(t("Btrfs {path}: błędy ({n}).", { path: b.path, n: b.errors ?? 0 }));
    if (b.scrub_clean === false) out.push(t("Btrfs {path}: ostatnie sprawdzenie (scrub) znalazło błędy.", { path: b.path }));
  }
  for (const s of o.host?.services ?? []) if (s.ok === false) out.push(t("Zadanie {name} zakończyło się błędem.", { name: s.name }));
  return out;
}

export function size(bytes: number): string {
  const units = ["B", "kB", "MB", "GB", "TB"];
  let n = bytes;
  let i = 0;
  while (n >= 1000 && i < units.length - 1) {
    n /= 1000;
    i++;
  }
  return `${n.toLocaleString(locale(), { maximumFractionDigits: i < 2 ? 0 : 1 })} ${units[i]}`;
}

const decimal = (n: number, digits = 1) => n.toLocaleString(locale(), { maximumFractionDigits: digits });

export function cpuUse(cpu: HostStatus["cpu"]): string {
  if (cpu?.percent == null || cpu.average_ms == null) return t("nieznane");
  const minutes = Math.round(cpu.average_ms / 60_000);
  return `${decimal(cpu.percent)}% (${minutes < 1 ? t("średnio z ostatniej chwili") : t("średnio z ostatnich {n} min", { n: minutes })})`;
}

export function cpuLoad(cpu: HostStatus["cpu"]): string {
  if (cpu?.load_15 == null) return t("nieznane");
  return decimal(cpu.load_15, 2) + (cpu.threads == null ? "" : ` (${t("wątki procesora: {n}", { n: cpu.threads })})`);
}

export function memoryUse(memory: HostStatus["memory"]): string {
  if (memory?.total == null || memory.available == null) return t("nieznane");
  const gib = (bytes: number) => decimal(bytes / 1024 ** 3);
  const used = memory.total - memory.available;
  return `${t("{used} z {total} GiB", { used: gib(used), total: gib(memory.total) })} (${decimal((100 * used) / memory.total, 0)}%)`;
}

export const dateTime = (ms: number | null | undefined): string =>
  ms == null ? t("nieznane") : new Date(ms).toLocaleString(locale(), { dateStyle: "medium", timeStyle: "short" });

export const roleName = (role: Role) => (role === "admin" ? t("Administrator") : t("Zwykłe urządzenie"));

export const EVENTS: Record<string, string> = {
  get pairing_created() { return t("Utworzono kod parowania"); },
  get pairing_failed() { return t("Nieudana próba parowania"); },
  get device_paired() { return t("Sparowano urządzenie"); },
  get device_updated() { return t("Zmieniono urządzenie"); },
  get device_revoked() { return t("Odłączono urządzenie"); },
  get vault_created() { return t("Utworzono vault"); },
  get version_restored() { return t("Przywrócono wersję pliku"); },
  get server_restored() { return t("Odtworzono serwer z kopii"); },
  get mirror_set_aside() { return t("Odłożono starą czytelną kopię"); },
  get mirror_changed() { return t("Odłożono plik zmieniony poza aplikacją"); },
};
