// Pomocnicze funkcje do vaultów (folderów z danymi).

import type { ICloudDir } from "./api";
import { errorText, t } from "./i18n.svelte";

const HOME = /^\/Users\/[^/]+/;

/** Foldery w iCloud Drive, w tym Biurko i Dokumenty, gdy macOS je synchronizuje. */
let icloud: ICloudDir[] = [];

export function setICloudDirs(dirs: ICloudDir[]) {
  // Najdłuższe najpierw, żeby dopasować najbardziej szczegółowy folder.
  icloud = [...dirs].sort((a, b) => b.path.length - a.path.length);
}

function icloudMatch(path: string): { dir: ICloudDir; rest: string } | null {
  for (const dir of icloud) {
    if (path === dir.path || path.startsWith(dir.path + "/")) return { dir, rest: path.slice(dir.path.length) };
  }
  return null;
}

/** Czytelna ścieżka: „iCloud Drive/…” dla folderów w iCloud, ~ zamiast folderu domowego. */
export function prettyPath(path: string): string {
  const m = icloudMatch(path);
  if (m) return ["iCloud Drive", m.dir.name].filter(Boolean).join("/") + m.rest;
  return path.replace(HOME, "~");
}

/** Czy folder leży w iCloud Drive (synchronizuje się między urządzeniami). */
export function inICloud(path: string): boolean {
  return icloudMatch(path) !== null;
}

/** Łączy folder nadrzędny z nazwą nowego vaulta. */
export function joinPath(parent: string, name: string): string {
  const sep = parent.includes("\\") && !parent.includes("/") ? "\\" : "/";
  return parent.replace(/[\\/]+$/, "") + sep + name.trim();
}

/** Komunikat błędu z rdzenia w języku dla użytkownika. */
export function vaultError(e: unknown): string {
  const msg = String(e);
  if (msg.includes("nie jest vault")) {
    return t("Ten folder nie jest vaultem TitaniumWorkshop. Wybierz folder z vaultem albo utwórz nowy.");
  }
  return errorText(e);
}
