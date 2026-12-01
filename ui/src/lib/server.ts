// Panel „Serwer”. Typy odpowiadają crates/sync/src/api.rs. Uprawnienia
// sprawdza serwer, więc ukrycie przycisku nie jest zabezpieczeniem.
import { invoke } from "@tauri-apps/api/core";
import type { Role } from "./sync";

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
    out.push("Na dysku z danymi brakuje miejsca. Serwer nie przyjmuje nowych plików.");
  } else if (o.data_disk && o.data_disk.free < o.reserve * 2) {
    out.push("Na dysku z danymi kończy się miejsce.");
  }
  if (o.export_error) out.push(`Kopia bazy nie powiodła się: ${o.export_error}`);
  else if (o.export_ms === null) out.push("Nie ma jeszcze kopii bazy.");
  else if (o.now_ms - o.export_ms > EXPORT_LATE) out.push("Kopia bazy jest starsza niż 3 godziny.");
  out.push(...o.mirror_errors.map((e) => `Czytelna kopia plików: ${e}`));
  for (const d of o.host?.disks ?? []) if (unhealthy(d)) out.push(`Dysk ${d.name} zgłasza problemy.`);
  for (const b of o.host?.btrfs ?? []) {
    if ((b.errors ?? 0) > 0) out.push(`Btrfs ${b.path}: błędy (${b.errors}).`);
    if (b.scrub_clean === false) out.push(`Btrfs ${b.path}: ostatnie sprawdzenie (scrub) znalazło błędy.`);
  }
  for (const s of o.host?.services ?? []) if (s.ok === false) out.push(`Zadanie ${s.name} zakończyło się błędem.`);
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
  return `${n.toLocaleString("pl-PL", { maximumFractionDigits: i < 2 ? 0 : 1 })} ${units[i]}`;
}

const decimal = (n: number, digits = 1) => n.toLocaleString("pl-PL", { maximumFractionDigits: digits });

export function cpuUse(cpu: HostStatus["cpu"]): string {
  if (cpu?.percent == null || cpu.average_ms == null) return "nieznane";
  const minutes = Math.round(cpu.average_ms / 60_000);
  return `${decimal(cpu.percent)}% (średnio z ${minutes < 1 ? "ostatniej chwili" : `ostatnich ${minutes} min`})`;
}

export function cpuLoad(cpu: HostStatus["cpu"]): string {
  if (cpu?.load_15 == null) return "nieznane";
  return decimal(cpu.load_15, 2) + (cpu.threads == null ? "" : ` (wątki procesora: ${cpu.threads})`);
}

export function memoryUse(memory: HostStatus["memory"]): string {
  if (memory?.total == null || memory.available == null) return "nieznane";
  const gib = (bytes: number) => decimal(bytes / 1024 ** 3);
  const used = memory.total - memory.available;
  return `${gib(used)} z ${gib(memory.total)} GiB (${decimal((100 * used) / memory.total, 0)}%)`;
}

export const dateTime = (ms: number | null | undefined): string =>
  ms == null ? "nieznane" : new Date(ms).toLocaleString("pl-PL", { dateStyle: "medium", timeStyle: "short" });

export const roleName = (role: Role) => (role === "admin" ? "Administrator" : "Zwykłe urządzenie");

export const EVENTS: Record<string, string> = {
  pairing_created: "Utworzono kod parowania",
  pairing_failed: "Nieudana próba parowania",
  device_paired: "Sparowano urządzenie",
  device_updated: "Zmieniono urządzenie",
  device_revoked: "Odłączono urządzenie",
  vault_created: "Utworzono vault",
  version_restored: "Przywrócono wersję pliku",
  server_restored: "Odtworzono serwer z kopii",
  mirror_set_aside: "Odłożono starą czytelną kopię",
  mirror_changed: "Odłożono plik zmieniony poza aplikacją",
};
