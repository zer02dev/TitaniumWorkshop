// Most między UI a rdzeniem w Ruście. Typy odpowiadają strukturom
// z crates/core/src/vault.rs i model.rs.
import { invoke } from "@tauri-apps/api/core";

export type ObjectType =
  | "project"
  | "region"
  | "assumption"
  | "plan"
  | "task"
  | "note"
  | "part"
  | "spec"
  | "log"
  | "expense"
  | "contact";

export interface ObjectRef {
  id: string;
  object_type: ObjectType;
  title: string;
  status: string | null;
  kind: string | null;
  path: string;
}

export interface RegionSummary {
  slug: string;
  title: string;
  assumptions: ObjectRef[];
  counts: Partial<Record<ObjectType, number>>;
}

export interface ProjectSummary {
  slug: string;
  title: string;
  status: string | null;
  assumptions: ObjectRef[];
  regions: RegionSummary[];
}

export interface ScanError {
  path: string;
  message: string;
}

export interface VaultSummary {
  id: string;
  root: string;
  projects: ProjectSummary[];
  errors: ScanError[];
}

/** Czy UI działa wewnątrz aplikacji Tauri (a nie w zwykłej przeglądarce). */
export function inTauri(): boolean {
  return "__TAURI_INTERNALS__" in window;
}

export function openVault(path: string): Promise<VaultSummary> {
  return invoke<VaultSummary>("open_vault", { path });
}

/** Ścieżka do przykładowego vaulta z repo (tylko w trybie deweloperskim). */
export function exampleVaultPath(): Promise<string | null> {
  return invoke<string | null>("example_vault_path");
}
