// Most między UI a rdzeniem w Ruście. Typy odpowiadają strukturom
// z crates/core (model.rs, vault.rs).
//
// W aplikacji (Tauri) wywołania idą do Rusta. W zwykłej przeglądarce
// (`npm run dev`) działa backend demo w pamięci: do podglądu UI.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { demoBackend } from "./demoBackend";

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
  /** Region z położenia pliku (null dla rzeczy całego projektu). */
  region: string | null;
  /** Nazwa pliku bez .md: na nią wskazują linki [[...]]. */
  slug: string;
  path: string;
}

export interface ObjectData {
  id: string;
  object_type: ObjectType;
  title: string;
  status: string | null;
  project: string | null;
  region: string | null;
  slug: string;
  path: string;
  fields: Record<string, unknown>;
  body: string;
}

export interface ObjectPatch {
  title?: string;
  /** Pusty tekst usuwa status. */
  status?: string;
  body?: string;
  /** `null` usuwa pole. */
  fields?: Record<string, unknown>;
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

export interface Backend {
  readonly demo: boolean;
  exampleVaultPath(): Promise<string | null>;
  openVault(path: string): Promise<VaultSummary>;
  summary(): Promise<VaultSummary>;
  list(project: string, region: string, objectType: ObjectType): Promise<ObjectData[]>;
  create(
    project: string,
    region: string,
    objectType: ObjectType,
    title: string,
    status?: string,
  ): Promise<ObjectData>;
  update(path: string, patch: ObjectPatch): Promise<ObjectData>;
  remove(path: string): Promise<void>;
  /** Obiekty na poziomie projektu (poza regionami), np. założenia projektu. */
  listProject(project: string, objectType: ObjectType): Promise<ObjectData[]>;
  createProject(project: string, objectType: ObjectType, title: string, status?: string): Promise<ObjectData>;
  /** Wszystkie obiekty projektu (do linków i nawigacji). */
  projectObjects(project: string): Promise<ObjectRef[]>;
  /** Obiekty linkujące do `slug`. */
  backlinks(project: string, slug: string): Promise<ObjectRef[]>;
  /** Zapisuje plik (np. zdjęcie) w `files/` regionu; zwraca ścieżkę względem vaulta. */
  saveAttachment(project: string, region: string, file: File): Promise<string>;
  /** Czyta plik z vaulta. */
  readFile(path: string): Promise<Blob>;
  /** Wywołuje `cb` po każdej zmianie plików w vaulcie. Zwraca funkcję wyłączającą. */
  onChange(cb: () => void): Promise<() => void>;
}

const tauriBackend: Backend = {
  demo: false,
  exampleVaultPath: () => invoke("example_vault_path"),
  openVault: (path) => invoke("open_vault", { path }),
  summary: () => invoke("vault_summary"),
  list: (project, region, objectType) => invoke("list_objects", { project, region, objectType }),
  create: (project, region, objectType, title, status) =>
    invoke("create_object", { project, region, objectType, title, status: status ?? null }),
  update: (path, patch) => invoke("update_object", { path, patch }),
  remove: (path) => invoke("delete_object", { path }),
  projectObjects: (project) => invoke("project_objects", { project }),
  listProject: (project, objectType) => invoke("list_project_level", { project, objectType }),
  createProject: (project, objectType, title, status) =>
    invoke("create_project_level", { project, objectType, title, status: status ?? null }),
  backlinks: (project, slug) => invoke("backlinks", { project, slug }),
  saveAttachment: async (project, region, file) =>
    invoke<string>("save_attachment", new Uint8Array(await file.arrayBuffer()), {
      headers: {
        "x-project": encodeURIComponent(project),
        "x-region": encodeURIComponent(region),
        "x-name": encodeURIComponent(file.name || "plik"),
      },
    }),
  readFile: async (path) => new Blob([await invoke<ArrayBuffer>("read_file", { path })]),
  onChange: (cb) => listen("vault-changed", () => cb()),
};

/** Czy UI działa wewnątrz aplikacji Tauri (a nie w zwykłej przeglądarce). */
export function inTauri(): boolean {
  return "__TAURI_INTERNALS__" in window;
}

export const backend: Backend = inTauri() ? tauriBackend : demoBackend;
