// Synchronizacja z serwerem. Typy odpowiadają strukturom z crates/client
// (agent) i crates/sync (conflicts.rs). Token nigdy nie trafia do UI.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { t, tn } from "./i18n.svelte";

export type Role = "admin" | "member";

export interface SyncServer {
  address: string;
  fingerprint: string;
  me: { device_id: string; name: string; role: Role };
}

export type SyncQuestion =
  | {
      kind: "join";
      join: "upload" | "download" | "merge";
      upload: number;
      download: number;
      same: number;
      different: number;
    }
  | { kind: "delete_here" | "delete_there"; paths: string[] }
  | { kind: "history_mismatch" };

export interface SyncStatus {
  root: string;
  vault_id: string;
  phase: "syncing" | "synced" | "offline" | "waiting" | "error";
  message: string | null;
  /** Ostatni pełny przebieg od uruchomienia aplikacji. */
  synced_ms: number | null;
  sent: number;
  received: number;
  question_id: number;
  question: SyncQuestion | null;
  /** Pomoże tylko połączenie od nowa. */
  must_reconnect: boolean;
  /** Czego nie udało się zsynchronizować: [ścieżka, powód]. */
  problems: [string, string][];
  /** Pliki z nową nazwą: [stara, nowa]. */
  renamed: [string, string][];
  /** Pliki o tej samej nazwie, do których linki są niejednoznaczne. */
  ambiguous: string[];
}

export interface SyncOverview {
  server: SyncServer | null;
  /** Otwarty vault jest połączony z serwerem. */
  linked: boolean;
  /** Usługa, przez którą otwartego vaulta nie można połączyć. */
  blocked_by: string | null;
  status: SyncStatus | null;
  /** Trwające pobieranie vaulta do nowego folderu. */
  download: SyncStatus | null;
}

export interface ServerVault {
  id: string;
  name: string;
  files: number;
  bytes: number;
  /** Z całą historią. */
  history_bytes: number;
  created_ms: number;
}

export interface ConflictInfo {
  path: string;
  kind: "edited" | "deleted_here" | "deleted_there" | "unknown";
  reason: string;
  device_id: string;
}

export interface Conflict {
  id: string;
  /** null: opisu jeszcze nie ma albo jest uszkodzony. */
  info: ConflictInfo | null;
}

export interface ConflictVersion {
  file: string;
  size: number;
  /** null: plik binarny albo za duży. */
  text: string | null;
}

export interface ConflictDetails {
  id: string;
  info: ConflictInfo;
  current: ConflictVersion | null;
  others: ConflictVersion[];
  base: ConflictVersion | null;
  /** Oznaczenie pokazanych wersji: decyzja dotyczy tylko ich. */
  seen: string;
  can_keep_both: boolean;
}

export type ConflictChoice =
  | { choice: "current" | "keep_both" | "delete" }
  | { choice: "other"; file: string }
  | { choice: "text"; text: string };

/** `root`: vault pokazany w oknie (inny otwarty = błąd). */
export interface SyncBackend {
  overview(): Promise<SyncOverview>;
  pair(code: string, name: string): Promise<void>;
  forgetServer(): Promise<void>;
  vaults(): Promise<ServerVault[]>;
  /** `qr`: ten sam kod jako obraz SVG z kodem QR. */
  createCode(role: Role, vaults: string[]): Promise<{ code: string; expires_ms: number; qr: string }>;
  link(root: string): Promise<void>;
  unlink(root: string): Promise<void>;
  reconnect(root: string): Promise<void>;
  answer(root: string, question: number, accept: boolean): Promise<void>;
  now(): Promise<void>;
  /** Pobiera vault do `<parent>/<name>` i zwraca ścieżkę do otwarcia. */
  download(vault: string, parent: string, name: string): Promise<string>;
  conflicts(root: string): Promise<Conflict[]>;
  conflict(root: string, id: string): Promise<ConflictDetails>;
  resolve(root: string, id: string, seen: string, choice: ConflictChoice): Promise<void>;
  onChange(cb: () => void): Promise<() => void>;
}

export const tauriSync: SyncBackend = {
  overview: () => invoke("sync_overview"),
  pair: (code, name) => invoke("sync_pair", { code, name }),
  forgetServer: () => invoke("sync_forget_server"),
  vaults: () => invoke("sync_vaults"),
  createCode: (role, vaults) => invoke("sync_create_code", { role, vaults }),
  link: (root) => invoke("sync_link", { root }),
  unlink: (root) => invoke("sync_unlink", { root }),
  reconnect: (root) => invoke("sync_reconnect", { root }),
  answer: (root, question, accept) => invoke("sync_answer", { root, question, accept }),
  now: () => invoke("sync_now"),
  download: (vault, parent, name) => invoke("sync_download", { vault, parent, name }),
  conflicts: (root) => invoke("list_conflicts", { root }),
  conflict: (root, id) => invoke("read_conflict", { root, id }),
  resolve: (root, id, seen, choice) => invoke("resolve_conflict", { root, id, seen, choice }),
  onChange: (cb) => listen("sync-changed", () => cb()),
};

export const filesWord = (n: number) => tn(n, "{n} plik|{n} pliki|{n} plików");

/** Krótki opis stanu do paska bocznego. */
export function syncLabel(o: SyncOverview | null): string {
  if (!o) return t("Synchronizacja nie działa");
  if (o.download) return t("Pobieranie vaulta…");
  if (!o.server) return o.linked ? t("Sparuj ponownie") : t("Synchronizacja wyłączona");
  if (!o.linked || !o.status) return t("Vault niepołączony");
  switch (o.status.phase) {
    case "syncing":
      return t("Synchronizowanie…");
    case "synced":
      return o.status.problems.length > 0 ? t("Pominięto część plików") : t("Zsynchronizowano");
    case "offline":
      return t("Brak połączenia");
    case "waiting":
      return t("Wymaga decyzji");
    case "error":
      return t("Błąd synchronizacji");
  }
}

/** Czy stan wymaga uwagi użytkownika. */
export function needsAttention(o: SyncOverview | null): boolean {
  if (!o) return true;
  if (o.linked && !o.server) return true;
  const s = o.status;
  return !!s && (s.phase === "waiting" || s.phase === "error" || s.problems.length > 0);
}
