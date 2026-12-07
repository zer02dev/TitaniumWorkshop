// Most między UI a rdzeniem w Ruście. Typy odpowiadają strukturom
// z crates/core (model.rs, vault.rs).
//
// W aplikacji (Tauri) wywołania idą do Rusta. W zwykłej przeglądarce
// (`npm run dev`) działa backend demo w pamięci: do podglądu UI.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { demoBackend } from "./demoBackend";
import { tauriServer, type ServerBackend } from "./server";
import { tauriSync, type SyncBackend } from "./sync";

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
  | "storage"
  | "contact"
  | "canvas"
  | "file";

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
  /** Wartości, od których zaczęto edycję: inne na dysku = konflikt. */
  base?: ObjectBase;
}

/** Punkt wyjścia edycji, tylko dla zmienianych wartości. */
export interface ObjectBase {
  /** Edytowany obiekt. Po zmianie nazwy pod starą ścieżką może być inny. */
  id?: string;
  title?: string;
  /** Pusty tekst = brak statusu. */
  status?: string;
  body?: string;
  /** `null` = pola nie było. */
  fields?: Record<string, unknown>;
}

export interface Misnamed {
  title: string;
  path: string;
  /** Nowa nazwa pliku. */
  name: string;
}

/** Czy zapis odrzucono, bo plik zmienił się w innym miejscu (`Error::Conflict`). */
export function isConflict(e: unknown): boolean {
  return String(e).replace(/^Error: /, "").startsWith("konflikt zapisu");
}

export interface RegionSummary {
  slug: string;
  title: string;
  archived: boolean;
  assumptions: ObjectRef[];
  counts: Partial<Record<ObjectType, number>>;
}

export interface ProjectSummary {
  slug: string;
  title: string;
  /** Nazwa ikony z `project.md`; null = domyślna. */
  icon: string | null;
  status: string | null;
  archived: boolean;
  assumptions: ObjectRef[];
  regions: RegionSummary[];
}

export interface SearchHit extends ObjectRef {
  project: string;
  /** Fragment treści wokół trafienia (pusty, gdy pasował tytuł). */
  snippet: string;
}

/** Miejsce w magazynie znalezione po kodzie (`CodeMatch` w storage.rs). */
export interface CodeMatch {
  code: string;
  /** Kod pasuje dokładnie. */
  exact: boolean;
  /** 0 = to samo, 1 = jedna zwykła pomyłka; podobne znaki kosztują mniej. */
  distance: number;
  project: string;
  object: ObjectRef;
}

/** Wynik skanowania kodu pudełka: tekst odczytany ze zdjęcia i najbliższe miejsca. */
export interface CodeScan {
  lines: string[];
  matches: CodeMatch[];
}

/** Plik z modułu Pliki (`documents/`) albo z załączników (`files/`). */
export interface FileInfo {
  /** Nazwa pliku (z podfolderem, jeśli w nim leży). */
  name: string;
  path: string;
  size: number;
  /** Data zmiany (ms). */
  modified: number;
}

export interface FileList {
  files: FileInfo[];
  /** Wszystkie foldery (także puste), np. `Faktury/2026`. */
  folders: string[];
}

/** Plik z załączników, który można przenieść do modułu Pliki. */
export interface OldFile extends FileInfo {
  /** Coś go używa: zostanie skopiowany, a nie przeniesiony. */
  used: boolean;
}

/** Miejsce, w którym plik jest używany. */
export interface FileUse {
  title: string;
  path: string;
}

export interface CanvasInfo {
  /** Tytuł = nazwa pliku bez .canvas. */
  title: string;
  path: string;
  nodes: number;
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

export interface KnownVault {
  path: string;
  name: string;
  /** Folder istnieje i jest vaultem. */
  available: boolean;
}

export interface VaultList {
  vaults: KnownVault[];
  /** Ostatnio otwarty vault. */
  last: string | null;
}

/** Nazwana lista regionów do wyboru w nowym projekcie. */
export interface RegionCategory {
  id: string;
  name: string;
  regions: string[];
}

/** Kolumna tablicy zadań (`task_statuses` w vault.toml). */
export interface TaskStatusDef {
  /** Klucz w polu `status`. Pusty przy nowej kolumnie: powstaje z nazwy. */
  key: string;
  /** Pusta przy wbudowanej kolumnie z nazwą domyślną. */
  name: string;
  /** Zadania w tej kolumnie są ukończone. */
  done: boolean;
}

export interface VaultSettings {
  /** Kod waluty, np. "PLN". */
  currency: string;
  /** Regiony zakładane w nowym projekcie. */
  new_project_regions: string[];
  /** Ukryte moduły (task, note, plan, part, log, spec, expense, storage, canvas, file). */
  hidden_modules: string[];
  /** Kategorie regionów: własne i zmienione wbudowane. */
  region_categories: RegionCategory[];
  /** Kolumny zadań w kolejności tablicy. */
  task_statuses: TaskStatusDef[];
}

export interface SettingsPatch {
  currency?: string;
  new_project_regions?: string[];
  hidden_modules?: string[];
  /** Dodaje kategorię albo zmienia tę o takim samym `id`. */
  save_region_category?: RegionCategory;
  /** Usuwa kategorię o tym `id`. */
  remove_region_category?: string;
  /** Nowa lista kolumn zadań. */
  task_statuses?: TaskStatusDef[];
  /** Przenosi zadania z usuniętych kolumn: stary klucz → nowy klucz. */
  move_tasks?: Record<string, string>;
}

export interface TrashInfo {
  items: number;
  bytes: number;
}

export interface AppInfo {
  version: string;
  config_dir: string;
}

/** Zgoda na dostęp AI do vaulta. `write` działa tylko razem z `enabled`. */
export interface McpAccess {
  enabled: boolean;
  write: boolean;
}

/** Zgoda i polecenie, którym program AI uruchamia serwer MCP. */
export interface McpInfo extends McpAccess {
  name: string;
  command: string;
  args: string[];
  /** Aplikacja działa z tymczasowego miejsca, więc polecenie przestanie działać. */
  temporary: boolean;
}

/** Folder w iCloud Drive; `name` to jego nazwa w iCloud Drive (pusta dla samego iCloud Drive). */
export interface ICloudDir {
  path: string;
  name: string;
}

export interface Backend {
  readonly demo: boolean;
  /** Vaulty zapamiętane przez aplikację i ostatnio otwarty. */
  vaultList(): Promise<VaultList>;
  /** Otwiera istniejący vault i dopisuje go do listy. */
  openVault(path: string): Promise<VaultSummary>;
  /** Tworzy nowy vault w folderze `<parent>/<name>` i go otwiera. */
  createVault(parent: string, name: string): Promise<VaultSummary>;
  /** Usuwa vault z listy w aplikacji (folder zostaje). */
  forgetVault(path: string): Promise<void>;
  /** Proponowane miejsce na nowy vault (iCloud Drive albo Dokumenty). */
  defaultVaultLocation(): Promise<string | null>;
  /** Foldery synchronizowane przez iCloud Drive. */
  icloudDirs(): Promise<ICloudDir[]>;
  vaultSettings(): Promise<VaultSettings>;
  updateVaultSettings(patch: SettingsPatch): Promise<VaultSettings>;
  trashInfo(): Promise<TrashInfo>;
  /** Trwale usuwa zawartość kosza vaulta. */
  emptyTrash(): Promise<void>;
  /** Obiekty, których plik nazywa się inaczej niż wynika z tytułu. */
  misnamed(): Promise<Misnamed[]>;
  /** Poprawia nazwy plików i linki do nich. Zwraca listę błędów. */
  fixNames(paths: string[], root: string): Promise<string[]>;
  /** Czy AGENTS.md w vaulcie odpowiada instrukcji z tej wersji aplikacji. */
  agentsMdCurrent(): Promise<boolean>;
  refreshAgentsMd(): Promise<void>;
  /** Pokazuje folder vaulta albo jego kosz w Finderze / Eksploratorze. */
  reveal(target: "vault" | "trash"): Promise<void>;
  appInfo(): Promise<AppInfo>;
  mcpInfo(root: string): Promise<McpInfo>;
  setMcpAccess(root: string, access: McpAccess): Promise<McpInfo>;
  /** Ustawia powiększenie widoku (rozmiar tekstu). */
  setZoom(zoom: number): Promise<void>;
  /** Systemowe okno wyboru folderu; null, gdy anulowano. */
  pickFolder(title: string): Promise<string | null>;
  summary(): Promise<VaultSummary>;
  list(project: string, region: string, objectType: ObjectType): Promise<ObjectData[]>;
  create(
    project: string,
    region: string,
    objectType: ObjectType,
    title: string,
    status?: string,
  ): Promise<ObjectData>;
  read(path: string, id?: string): Promise<ObjectData>;
  /** `root`: vault, w którym zaczęto edycję (inny otwarty = błąd). Edytory używają `saveObject`. */
  update(path: string, patch: ObjectPatch, root?: string): Promise<ObjectData>;
  /**
   * Przenosi do kosza razem ze zdjęciami, których nic innego nie używa.
   * Zdjęcia z niezapisanych zmian (`drafts`) zostają. Zob. `trash` w saves.
   */
  remove(path: string, id: string, root: string, drafts: string): Promise<void>;
  /** Obiekty na poziomie projektu (poza regionami), np. założenia projektu. */
  listProject(project: string, objectType: ObjectType): Promise<ObjectData[]>;
  createProject(project: string, objectType: ObjectType, title: string, status?: string): Promise<ObjectData>;
  search(query: string, limit?: number): Promise<SearchHit[]>;
  listCanvases(project: string, region: string): Promise<CanvasInfo[]>;
  createCanvas(project: string, region: string, title: string): Promise<CanvasInfo>;
  readCanvas(path: string): Promise<string>;
  /** `base`: treść, od której zaczęto edycję; `root` jak w `update`. */
  writeCanvas(path: string, content: string, base?: string, root?: string): Promise<void>;
  renameCanvas(path: string, title: string): Promise<CanvasInfo>;
  /** Tak samo jak `remove`. */
  deleteCanvas(path: string, root: string, drafts: string): Promise<void>;
  createProjectFolder(title: string): Promise<ObjectData>;
  createRegion(project: string, title: string): Promise<ObjectData>;
  /** Zmienia nazwę albo pola projektu (region = null) lub regionu. Folder zostaje. */
  updateContainer(project: string, region: string | null, patch: ObjectPatch, root: string): Promise<void>;
  /** Archiwizuje / przywraca projekt (region = null) albo region. */
  setArchived(project: string, region: string | null, archived: boolean): Promise<void>;
  /** Usuwa do kosza vaulta zarchiwizowany projekt (region = null) albo region. */
  deleteArchived(project: string, region: string | null): Promise<void>;
  /** Wszystkie obiekty projektu (do linków i nawigacji). */
  projectObjects(project: string): Promise<ObjectRef[]>;
  /** Obiekty linkujące do `slug`. */
  backlinks(project: string, slug: string): Promise<ObjectRef[]>;
  /** Miejsca magazynu z całego projektu (wszystkie regiony). */
  storagePlaces(project: string): Promise<ObjectData[]>;
  /** Miejsca o kodzie najbliższym podanemu, z tolerancją pomyłek odczytu (cały vault). */
  findCode(query: string, limit?: number): Promise<CodeMatch[]>;
  /** Kod pudełka ze zdjęcia (OCR na telefonie). */
  scanCode(photo: File): Promise<CodeScan>;
  /** Losowy wolny kod dla nowego miejsca. */
  suggestCode(): Promise<string>;
  /** Zapisuje plik (np. zdjęcie) w `files/` regionu; zwraca ścieżkę względem vaulta. */
  saveAttachment(project: string, region: string, file: File): Promise<string>;
  /** Czyta plik z vaulta. */
  readFile(path: string): Promise<Blob>;
  /** Pliki i foldery modułu Pliki (`documents/`). */
  listFiles(project: string, region: string): Promise<FileList>;
  /** Dodaje plik do folderu modułu Pliki (`""` = główny); zwraca jego ścieżkę. */
  saveFile(project: string, region: string, folder: string, file: File, root: string): Promise<string>;
  /** Zwraca ścieżkę nowego folderu w module. */
  createFolder(project: string, region: string, parent: string, name: string, root: string): Promise<string>;
  /** Zwraca nową ścieżkę folderu w module. */
  renameFolder(project: string, region: string, folder: string, name: string, root: string): Promise<string>;
  /** Przenosi do kosza folder razem z plikami i ich opisami. */
  deleteFolder(project: string, region: string, folder: string, root: string): Promise<void>;
  /** Przenosi plik do folderu; zwraca jego nową ścieżkę. */
  moveFile(path: string, folder: string, root: string): Promise<string>;
  /** Nieużywane albo opisane pliki z załączników. */
  oldFiles(project: string, region: string): Promise<OldFile[]>;
  /** Przenosi (albo kopiuje, gdy jest używany) plik z załączników do modułu. */
  importFile(path: string, root: string): Promise<string>;
  /** Obiekt z opisem pliku (znaczniki, zakładki); tworzy pusty, jeśli go nie ma. */
  ensureFileNote(path: string, root: string): Promise<ObjectData>;
  /** `base`: treść, od której zaczęto edycję; `root` jak w `update`. */
  writeTextFile(path: string, content: string, base: string, root: string): Promise<void>;
  /** Obiekty i tablice, które używają pliku. */
  fileUses(path: string): Promise<FileUse[]>;
  /** Przenosi do kosza plik razem z opisem. */
  deleteFile(path: string, root: string): Promise<void>;
  /** Otwiera plik w domyślnym programie (tylko dokumenty i zdjęcia). */
  openFile(path: string): Promise<void>;
  /** Pokazuje plik w Finderze / Eksploratorze. */
  revealFile(path: string): Promise<void>;
  /** Wywołuje `cb` po każdej zmianie plików w vaulcie. Zwraca funkcję wyłączającą. */
  onChange(cb: () => void): Promise<() => void>;
  /** Użytkownik zamyka aplikację: `cb` zapisuje zmiany i woła `closeApp`. */
  onClose(cb: () => void): Promise<() => void>;
  closeApp(): Promise<void>;
  readonly sync: SyncBackend;
  readonly server: ServerBackend;
}

const tauriBackend: Backend = {
  demo: false,
  vaultList: () => invoke("vault_list"),
  openVault: (path) => invoke("open_vault", { path }),
  createVault: (parent, name) => invoke("create_vault", { parent, name }),
  forgetVault: (path) => invoke("forget_vault", { path }),
  defaultVaultLocation: () => invoke("default_vault_location"),
  icloudDirs: () => invoke("icloud_dirs"),
  vaultSettings: () => invoke("vault_settings"),
  updateVaultSettings: (patch) => invoke("update_vault_settings", { patch }),
  trashInfo: () => invoke("trash_info"),
  emptyTrash: () => invoke("empty_trash"),
  misnamed: () => invoke("misnamed_objects"),
  fixNames: (paths, root) => invoke("fix_names", { paths, root }),
  agentsMdCurrent: () => invoke("agents_md_current"),
  refreshAgentsMd: () => invoke("refresh_agents_md"),
  reveal: (target) => invoke("reveal", { target }),
  appInfo: () => invoke("app_info"),
  mcpInfo: (root) => invoke("mcp_info", { root }),
  setMcpAccess: (root, access) => invoke("set_mcp_access", { root, access }),
  setZoom: (zoom) => getCurrentWebview().setZoom(zoom),
  pickFolder: async (title) => {
    const picked = await openDialog({ directory: true, multiple: false, title });
    return typeof picked === "string" ? picked : null;
  },
  summary: () => invoke("vault_summary"),
  list: (project, region, objectType) => invoke("list_objects", { project, region, objectType }),
  create: (project, region, objectType, title, status) =>
    invoke("create_object", { project, region, objectType, title, status: status ?? null }),
  read: (path, id) => invoke("read_object", { path, id: id ?? null }),
  update: (path, patch, root) => invoke("update_object", { path, patch, root: root ?? null }),
  remove: (path, id, root, drafts) => invoke("delete_object", { path, id, root, drafts }),
  projectObjects: (project) => invoke("project_objects", { project }),
  search: (query, limit) => invoke("search", { query, limit: limit ?? null }),
  listCanvases: (project, region) => invoke("list_canvases", { project, region }),
  createCanvas: (project, region, title) => invoke("create_canvas", { project, region, title }),
  readCanvas: (path) => invoke("read_canvas", { path }),
  writeCanvas: (path, content, base, root) =>
    invoke("write_canvas", { path, content, base: base ?? null, root: root ?? null }),
  renameCanvas: (path, title) => invoke("rename_canvas", { path, title }),
  deleteCanvas: (path, root, drafts) => invoke("delete_canvas", { path, root, drafts }),
  createProjectFolder: (title) => invoke("create_project", { title }),
  createRegion: (project, title) => invoke("create_region", { project, title }),
  updateContainer: (project, region, patch, root) => invoke("update_container", { project, region, patch, root }),
  setArchived: (project, region, archived) => invoke("set_archived", { project, region, archived }),
  deleteArchived: (project, region) => invoke("delete_container", { project, region }),
  listProject: (project, objectType) => invoke("list_project_level", { project, objectType }),
  createProject: (project, objectType, title, status) =>
    invoke("create_project_level", { project, objectType, title, status: status ?? null }),
  backlinks: (project, slug) => invoke("backlinks", { project, slug }),
  storagePlaces: (project) => invoke("storage_places", { project }),
  findCode: (query, limit) => invoke("find_storage_code", { query, limit: limit ?? null }),
  scanCode: async (photo) => invoke("scan_storage_code", new Uint8Array(await photo.arrayBuffer())),
  suggestCode: () => invoke("suggest_storage_code"),
  saveAttachment: async (project, region, file) =>
    invoke<string>("save_attachment", new Uint8Array(await file.arrayBuffer()), {
      headers: {
        "x-project": encodeURIComponent(project),
        "x-region": encodeURIComponent(region),
        "x-name": encodeURIComponent(file.name || "plik"),
      },
    }),
  readFile: async (path) => {
    // Na zapasowej drodze Tauri zamiast bufora przychodzi lista liczb.
    const data = await invoke<ArrayBuffer | number[]>("read_file", { path });
    return new Blob([Array.isArray(data) ? new Uint8Array(data) : data]);
  },
  listFiles: (project, region) => invoke("list_files", { project, region }),
  saveFile: async (project, region, folder, file, root) =>
    invoke<string>("save_file", new Uint8Array(await file.arrayBuffer()), {
      headers: {
        "x-project": encodeURIComponent(project),
        "x-region": encodeURIComponent(region),
        "x-folder": encodeURIComponent(folder),
        "x-root": encodeURIComponent(root),
        "x-name": encodeURIComponent(file.name || "plik"),
      },
    }),
  createFolder: (project, region, parent, name, root) => invoke("create_folder", { project, region, parent, name, root }),
  renameFolder: (project, region, folder, name, root) => invoke("rename_folder", { project, region, folder, name, root }),
  deleteFolder: (project, region, folder, root) => invoke("delete_folder", { project, region, folder, root }),
  moveFile: (path, folder, root) => invoke("move_file", { path, folder, root }),
  oldFiles: (project, region) => invoke("old_files", { project, region }),
  importFile: (path, root) => invoke("import_file", { path, root }),
  ensureFileNote: (path, root) => invoke("ensure_file_note", { path, root }),
  writeTextFile: (path, content, base, root) => invoke("write_text_file", { path, content, base, root }),
  fileUses: (path) => invoke("file_uses", { path }),
  deleteFile: (path, root) => invoke("delete_file", { path, root }),
  openFile: (path) => invoke("open_file", { path }),
  revealFile: (path) => invoke("reveal_file", { path }),
  onChange: (cb) => listen("vault-changed", () => cb()),
  onClose: (cb) =>
    listen("close-requested", () => {
      // Bez tej odpowiedzi aplikacja zamknęłaby się sama po kilku sekundach.
      invoke("close_started");
      cb();
    }),
  closeApp: () => invoke("close_app"),
  sync: tauriSync,
  server: tauriServer,
};

/** Czy UI działa wewnątrz aplikacji Tauri (a nie w zwykłej przeglądarce). */
export function inTauri(): boolean {
  return "__TAURI_INTERNALS__" in window;
}

/**
 * Aplikacja na telefonie: vaulty tylko w prywatnej pamięci aplikacji, bez
 * aktualizacji przez updater, bez MCP i bez otwierania folderów. W trybie
 * demo włącza ją adres z `?mobile`.
 */
export const isMobile: boolean = inTauri()
  ? /Android|iPhone|iPad/i.test(navigator.userAgent)
  : new URLSearchParams(location.search).has("mobile");

export const backend: Backend = inTauri() ? tauriBackend : demoBackend;
