<script lang="ts">
  import { onMount, tick } from "svelte";
  import {
    backend,
    isConflict,
    isMobile,
    type ObjectPatch,
    type ObjectType,
    type ProjectSummary,
    type RegionSummary,
    type VaultSummary,
  } from "./lib/api";
  import Icon from "./lib/Icon.svelte";
  import { projectIcon, type IconName } from "./lib/icons";
  import ContextMenu from "./lib/ContextMenu.svelte";
  import ProjectDialog from "./lib/ProjectDialog.svelte";
  import { openMenu, usesSystemMenu, type MenuEntry } from "./lib/menu.svelte";
  import TasksView from "./lib/TasksView.svelte";
  import NotesView from "./lib/NotesView.svelte";
  import PlansView from "./lib/PlansView.svelte";
  import PartsView from "./lib/PartsView.svelte";
  import LogView from "./lib/LogView.svelte";
  import SpecsView from "./lib/SpecsView.svelte";
  import BudgetView from "./lib/BudgetView.svelte";
  import ProjectBudget from "./lib/ProjectBudget.svelte";
  import CommandPalette from "./lib/CommandPalette.svelte";
  import PromptDialog from "./lib/PromptDialog.svelte";
  import AssumptionsCard from "./lib/AssumptionsCard.svelte";
  import FilesView from "./lib/FilesView.svelte";
  import CanvasView from "./lib/CanvasView.svelte";
  import WelcomeScreen from "./lib/WelcomeScreen.svelte";
  import VaultSetup from "./lib/VaultSetup.svelte";
  import UnsavedDialog from "./lib/UnsavedDialog.svelte";
  import SyncDialog from "./lib/SyncDialog.svelte";
  import ServerPanel from "./lib/ServerPanel.svelte";
  import ConflictsDialog from "./lib/ConflictsDialog.svelte";
  import UpdateDialog from "./lib/UpdateDialog.svelte";
  import { checkForUpdate, updates } from "./lib/updates.svelte";
  import { needsAttention, syncLabel, type Conflict, type SyncOverview } from "./lib/sync";
  import { currentDrafts, setVaultRoot, settle, unsaved } from "./lib/saves.svelte";
  import StorageView from "./lib/StorageView.svelte";
  import SettingsDialog from "./lib/SettingsDialog.svelte";
  import { applyVaultSettings, settings, settingsRequest, zoomFor, type TextSize } from "./lib/settings.svelte";
  import { inICloud, prettyPath, setICloudDirs, vaultError } from "./lib/vaults";
  import { setLinkContext } from "./lib/links";
  import { canLink, fileTargets, findFile, type FileTarget } from "./lib/fileLinks";
  import { fold, TYPE_LABELS, type LinkItem } from "./lib/wikilink";
  import type { KnownVault, ObjectRef, SearchHit } from "./lib/api";
  import { errorText, t, tn } from "./lib/i18n.svelte";
  import { layout, onBack } from "./lib/layout.svelte";

  type ModuleKey = "panel" | ObjectType;

  // Kolejność modułów zgodna z docs/SPEC.md (sekcja 6).
  const MODULES: { key: ObjectType; label: string; icon: IconName }[] = [
    { key: "task", get label() { return t("Zadania"); }, icon: "task" },
    { key: "note", get label() { return t("Notatki"); }, icon: "note" },
    { key: "plan", get label() { return t("Planowanie"); }, icon: "plan" },
    { key: "part", get label() { return t("Części"); }, icon: "part" },
    { key: "log", get label() { return t("Dziennik"); }, icon: "log" },
    { key: "spec", get label() { return t("Specyfikacje"); }, icon: "spec" },
    { key: "expense", get label() { return t("Budżet"); }, icon: "expense" },
    { key: "storage", get label() { return t("Magazyn"); }, icon: "storage" },
    { key: "canvas", get label() { return t("Canvas"); }, icon: "panel" },
    { key: "file", get label() { return t("Pliki"); }, icon: "file" },
  ];


  let vault = $state<VaultSummary | null>(null);
  let error = $state<string | null>(null);
  let demo = $state(false);
  /** Zapamiętane vaulty (przełącznik w pasku bocznym). */
  let knownVaults = $state<KnownVault[]>([]);
  /** Kreator vaulta: "first" na cały ekran (brak vaulta), "add" jako okno. */
  let setup = $state<"first" | "add" | null>(null);
  let setupNotice = $state<string | null>(null);
  let switcherOpen = $state(false);
  /** Start: zanim wiadomo, czy jest vault do otwarcia. */
  let booting = $state(true);
  let selectedProject = $state<string | null>(null);
  let selectedRegion = $state<string | null>(null);
  let activeModule = $state<ModuleKey>("panel");
  /** Licznik zmian w vaulcie: moduły przeładowują dane, gdy rośnie. */
  let version = $state(0);

  /** Moduły bez tych, które użytkownik ukrył w ustawieniach. */
  const visibleModules = $derived(MODULES.filter((m) => !settings.hiddenModules.includes(m.key)));

  // --- Telefon (wąskie okno) ---

  /** Moduły w dolnym pasku; reszta jest w „Więcej”. */
  const BOTTOM: ObjectType[] = ["task", "part", "log", "note", "storage"];
  const bottomModules = $derived(BOTTOM.flatMap((k) => visibleModules.filter((m) => m.key === k)));
  const moreModules = $derived(visibleModules.filter((m) => !BOTTOM.includes(m.key)));
  /** Wysuwane menu z projektami, regionami i vaultem (panel boczny). */
  let drawerOpen = $state(false);
  let moreOpen = $state(false);

  $effect(() => {
    if (!layout.narrow) drawerOpen = moreOpen = false;
  });

  function openModule(key: ModuleKey) {
    moreOpen = false;
    activeModule = key;
  }

  /** Systemowe „wstecz” zamyka to, co jest otwarte (zob. layout.svelte.ts). */
  function backFor(open: () => boolean, close: () => void) {
    $effect(() => {
      if (layout.narrow && open()) return onBack(close);
    });
  }
  let settingsOpen = $state(false);
  // Inny widok (np. tablica zadań) prosi o ustawienia.
  $effect(() => {
    if (settingsRequest.section) settingsOpen = true;
  });
  let unsavedOpen = $state(false);
  const drafts = $derived(currentDrafts());

  // Okno otwiera tylko użytkownik: kolejny konflikt nie może przerwać pracy.
  $effect(() => {
    if (drafts.length === 0) unsavedOpen = false;
  });

  $effect(() => {
    if (activeModule !== "panel" && settings.hiddenModules.includes(activeModule)) activeModule = "panel";
  });

  /** Zwinięty panel boczny: same ikony. Ustawienie tego komputera. */
  let compactPref = $state(localStorage.getItem("ui.sidebar") === "compact");
  /** Na telefonie panel boczny jest wysuwanym menu, zawsze pełnym. */
  const compact = $derived(compactPref && !layout.narrow);
  const modKey = navigator.userAgent.includes("Mac OS") ? "⌘" : "Ctrl+";
  const compactLabel = $derived(compact ? t("Rozwiń panel boczny") : t("Zwiń panel boczny"));

  function setCompact(value: boolean) {
    compactPref = value;
    switcherOpen = false;
    localStorage.setItem("ui.sidebar", value ? "compact" : "full");
  }

  function showArchive() {
    setCompact(false);
    archiveOpen = true;
  }

  async function loadSettings() {
    try {
      applyVaultSettings(await backend.vaultSettings());
    } catch {
      // Brak vaulta albo chwilowy błąd odczytu: zostają poprzednie ustawienia.
    }
  }

  function setTextSize(size: TextSize) {
    settings.textSize = size;
    localStorage.setItem("ui.textSize", size);
    backend.setZoom(zoomFor(size)).catch(() => {});
  }

  const project = $derived(vault?.projects.find((p) => p.slug === selectedProject) ?? null);
  const region = $derived(project?.regions.find((r) => r.slug === selectedRegion) ?? null);
  const vaultName = $derived(
    vault?.root.split(/[\\/]/).filter(Boolean).pop() ?? t("Brak vaulta"),
  );

  function regionTotal(r: RegionSummary): number {
    return Object.values(r.counts).reduce((a, b) => a + (b ?? 0), 0);
  }

  const objectsWord = (n: number) => tn(n, "obiekt|obiekty|obiektów");

  function projectTotal(p: ProjectSummary, key: ObjectType): number {
    return p.regions.reduce((sum, r) => sum + (r.counts[key] ?? 0), 0);
  }

  function show(v: VaultSummary) {
    vault = v;
    const current = v.projects.find((p) => p.slug === selectedProject);
    if (!current || current.archived) {
      selectedProject = v.projects.find((p) => !p.archived)?.slug ?? null;
      selectRegion(null);
    } else if (selectedRegion && current.regions.find((r) => r.slug === selectedRegion)?.archived) {
      selectRegion(null);
    }
  }

  const activeProjects = $derived(vault?.projects.filter((p) => !p.archived) ?? []);
  /** Zarchiwizowane projekty i regiony (regiony tylko z aktywnych projektów). */
  const archivedItems = $derived.by(() => {
    if (!vault) return [];
    const items: { project: string; region: string | null; title: string; context: string | null }[] = [];
    for (const p of vault.projects) {
      if (p.archived) {
        items.push({ project: p.slug, region: null, title: p.title, context: null });
        continue;
      }
      for (const r of p.regions) {
        if (r.archived) items.push({ project: p.slug, region: r.slug, title: r.title, context: p.title });
      }
    }
    return items;
  });

  // --- Projekty i regiony: tworzenie, archiwum, usuwanie ---

  type Dialog =
    | { kind: "project" }
    | { kind: "region"; project: string }
    // Edycja zaczyna się od wartości i vaulta z chwili otwarcia okna.
    | { kind: "edit-project"; root: string; project: ProjectSummary }
    | { kind: "rename-region"; root: string; project: string; region: RegionSummary };
  let dialog = $state.raw<Dialog | null>(null);
  let dialogError = $state<string | null>(null);
  let dialogBusy = $state(false);

  function openDialog(next: Dialog | null) {
    dialogError = null;
    dialog = next;
  }
  let paletteOpen = $state(false);
  let archiveOpen = $state(false);
  /** Klucz elementu archiwum czekającego na potwierdzenie usunięcia. */
  let confirmDelete = $state<string | null>(null);

  const keyOf = (project: string, region: string | null) => `${project}/${region ?? ""}`;

  async function act(fn: () => Promise<void>) {
    error = null;
    try {
      await fn();
      await refresh();
    } catch (e) {
      error = errorText(e);
    }
  }

  async function createProject(title: string, icon: string | null, regions: string[]) {
    const root = vault?.root;
    if (!root) return;
    openDialog(null);
    await act(async () => {
      const p = await backend.createProjectFolder(title);
      const slug = p.project ?? p.path.split("/")[1];
      if (icon) await backend.updateContainer(slug, null, { fields: { icon } }, root);
      for (const r of regions) await backend.createRegion(slug, r);
      selectedProject = slug;
      selectRegion(null);
    });
  }

  /** Zapisuje zmianę z okna. Po błędzie okno zostaje otwarte z wpisanym tekstem. */
  async function saveContainer(root: string, project: string, region: string | null, patch: ObjectPatch) {
    if (dialogBusy) return;
    dialogBusy = true;
    dialogError = null;
    try {
      await backend.updateContainer(project, region, patch, root);
      dialog = null;
      await refresh();
    } catch (e) {
      dialogError = isConflict(e)
        ? t("Ktoś zmienił to w innym miejscu. Zamknij okno i otwórz je ponownie, żeby zobaczyć nową wersję.")
        : errorText(e);
    } finally {
      dialogBusy = false;
    }
  }

  function editProject(root: string, p: ProjectSummary, title: string, icon: string | null) {
    const patch: ObjectPatch = { base: {} };
    if (title !== p.title) {
      patch.title = title;
      patch.base!.title = p.title;
    }
    if (icon !== p.icon) {
      patch.fields = { icon };
      patch.base!.fields = { icon: p.icon };
    }
    if (patch.title === undefined && !patch.fields) openDialog(null);
    else saveContainer(root, p.slug, null, patch);
  }

  function renameRegion(root: string, project: string, r: RegionSummary, title: string) {
    if (title === r.title) openDialog(null);
    else saveContainer(root, project, r.slug, { title, base: { title: r.title } });
  }

  // --- Menu kontekstowe ---

  function projectMenu(p: ProjectSummary): MenuEntry[] {
    const root = vault?.root ?? "";
    return [
      { label: t("Otwórz"), icon: "enter", run: () => navigate(p.slug, null) },
      { label: t("Zmień nazwę i ikonę…"), icon: "pencil", run: () => openDialog({ kind: "edit-project", root, project: p }) },
      { label: t("Nowy region…"), icon: "plus", run: () => openDialog({ kind: "region", project: p.slug }) },
      "separator",
      { label: t("Archiwizuj projekt"), icon: "archive", run: () => archive(p.slug, null) },
    ];
  }

  function regionMenu(project: string, r: RegionSummary): MenuEntry[] {
    const root = vault?.root ?? "";
    return [
      { label: t("Otwórz"), icon: "enter", run: () => navigate(project, r.slug) },
      {
        label: t("Zmień nazwę…"),
        icon: "pencil",
        run: () => openDialog({ kind: "rename-region", root, project, region: r }),
      },
      "separator",
      { label: t("Archiwizuj region"), icon: "archive", run: () => archive(project, r.slug) },
    ];
  }

  function archivedMenu(a: { project: string; region: string | null; title: string }): MenuEntry[] {
    return [
      { label: t("Przywróć"), icon: "restore", run: () => restore(a.project, a.region) },
      "separator",
      {
        label: t("Usuń"),
        icon: "trash",
        danger: true,
        confirm: t("Usunąć „{title}”? Trafi do kosza vaulta.", { title: a.title }),
        run: () => deleteArchived(a.project, a.region),
      },
    ];
  }

  function appMenu(): MenuEntry[] {
    const p = project;
    const panel: MenuEntry = {
      label: compactLabel,
      icon: "sidebar",
      keys: `${modKey}\\`,
      run: () => setCompact(!compact),
    };
    if (!vault) return [panel];
    const add: MenuEntry[] = [{ label: t("Nowy projekt…"), icon: "plus", run: () => openDialog({ kind: "project" }) }];
    if (p) add.push({ label: t("Nowy region…"), icon: "plus", run: () => openDialog({ kind: "region", project: p.slug }) });
    return [
      { label: t("Szukaj"), icon: "search", keys: `${modKey}K`, run: () => (paletteOpen = true) },
      ...add,
      "separator",
      panel,
      { label: t("Ustawienia"), icon: "settings", keys: `${modKey},`, run: () => (settingsOpen = true) },
    ];
  }

  /** Miejsca bez własnego menu. Systemowe ma tu m.in. „Odśwież”, które przeładowałoby aplikację. */
  function onContextMenu(e: MouseEvent) {
    if (e.defaultPrevented || usesSystemMenu(e)) return;
    const target = e.target instanceof Element ? e.target : null;
    if (target?.closest(".shell")) openMenu(e, appMenu());
    else e.preventDefault();
  }

  async function createRegion(project: string, title: string) {
    openDialog(null);
    await act(async () => {
      const r = await backend.createRegion(project, title);
      selectedProject = project;
      selectRegion(r.path.split("/")[3] ?? null);
    });
  }

  function archive(project: string, region: string | null) {
    act(() => backend.setArchived(project, region, true));
    showNotice(region ? t("Region przeniesiony do archiwum") : t("Projekt przeniesiony do archiwum"));
  }

  function restore(project: string, region: string | null) {
    act(() => backend.setArchived(project, region, false));
  }

  function deleteArchived(project: string, region: string | null) {
    confirmDelete = null;
    act(() => backend.deleteArchived(project, region));
  }

  function navigate(projectSlug: string, regionSlug: string | null) {
    paletteOpen = false;
    selectedProject = projectSlug;
    selectRegion(regionSlug);
  }

  function openHit(hit: SearchHit) {
    paletteOpen = false;
    selectedProject = hit.project;
    openRef(hit);
  }

  /** Pokazuje świeżo otwarty vault (z kreatora, przełącznika albo przy starcie). */
  async function entered(v: VaultSummary) {
    if (vault?.root !== v.root) {
      selectedProject = null;
      selectRegion(null);
      archiveOpen = false;
      conflicts = [];
      conflictsOpen = false;
    }
    error = null;
    setup = null;
    setupNotice = null;
    switcherOpen = false;
    show(v);
    version++;
    // Dopiero gdy edytory poprzedniego vaulta się zamkną: ich spóźniony zapis
    // nie może trafić do nowego vaulta.
    await tick();
    setVaultRoot(v.root);
    await Promise.all([loadVaultList(), loadSettings(), loadSync(), loadConflicts()]);
  }

  // --- Synchronizacja ---

  let sync = $state.raw<SyncOverview | null>(null);
  let syncFailure = $state<string | null>(null);
  let syncReady = $state(false);
  let syncOpen = $state(false);
  let serverOpen = $state(false);
  let conflicts = $state.raw<Conflict[]>([]);
  let conflictsOpen = $state(false);
  const syncText = $derived(
    conflicts.length > 0 && !needsAttention(sync) ? t("Konflikty: {n}", { n: conflicts.length }) : syncLabel(sync),
  );
  const syncWarning = $derived(syncReady && (needsAttention(sync) || conflicts.length > 0));

  /** Jedno wywołanie naraz. Zmiana w trakcie = jeszcze jedno na końcu. */
  function coalesced(fn: () => Promise<void>): () => Promise<void> {
    let running: Promise<void> | null = null;
    let again = false;
    return () => {
      if (running) {
        again = true;
        return running;
      }
      running = (async () => {
        do {
          again = false;
          await fn();
        } while (again);
      })().finally(() => (running = null));
      return running;
    };
  }

  const loadSync = coalesced(async () => {
    try {
      sync = await backend.sync.overview();
      syncFailure = null;
    } catch (e) {
      sync = null;
      syncFailure = errorText(e);
    }
    syncReady = true;
  });

  const loadConflicts = coalesced(async () => {
    const root = vault?.root;
    if (!root) return;
    try {
      const found = await backend.sync.conflicts(root);
      if (root === vault?.root) conflicts = found;
    } catch {
      // Chwilowy błąd odczytu: zostaje poprzednia lista, a kolejna zmiana odświeży.
    }
  });

  let closing = false;

  /**
   * Zapisuje otwarte edytory przed końcem programu (zamknięcie albo aktualizacja).
   * Zwraca false, gdy program nie może się jeszcze zakończyć; powód widać w oknie.
   */
  async function saveBeforeExit(): Promise<boolean> {
    try {
      const timeout = new Promise<false>((done) => setTimeout(() => done(false), 15_000));
      if (!(await Promise.race([settle().then(() => true), timeout]))) {
        error = t("Zapis jeszcze trwa. Spróbuj ponownie za chwilę.");
        return false;
      }
      if (currentDrafts().length > 0 && !unsaved.persisted) {
        // Te zmiany są tylko w pamięci, więc zakończenie programu by je skasowało.
        unsavedOpen = true;
        return false;
      }
      return true;
    } catch (e) {
      error = t("Nie udało się zapisać zmian: {error}", { error: errorText(e) });
      return false;
    }
  }

  /** Zapisuje otwarte edytory i dopiero wtedy zamyka aplikację. */
  async function closeApp() {
    if (closing) return;
    closing = true;
    try {
      if (await saveBeforeExit()) await backend.closeApp();
    } catch (e) {
      error = t("Nie udało się zamknąć aplikacji: {error}", { error: errorText(e) });
    } finally {
      closing = false;
    }
  }

  /** Przed instalacją aktualizacji: okno aktualizacji ustępuje oknu niezapisanych zmian. */
  async function prepareUpdate(): Promise<boolean> {
    const ready = await saveBeforeExit();
    if (!ready) updates.dismissed = true;
    return ready;
  }

  async function loadVaultList() {
    try {
      knownVaults = (await backend.vaultList()).vaults;
    } catch {
      knownVaults = [];
    }
  }

  async function switchVault(path: string) {
    switcherOpen = false;
    if (path === vault?.root) return;
    try {
      await settle();
      await entered(await backend.openVault(path));
    } catch (e) {
      error = vaultError(e);
    }
  }

  async function openFolder() {
    switcherOpen = false;
    const picked = await backend.pickFolder(t("Wybierz folder vaulta"));
    if (!picked) return;
    await switchVault(picked);
  }

  async function forgetVault(path: string) {
    await backend.forgetVault(path);
    await loadVaultList();
  }

  /** Przy starcie: ostatni vault albo kreator. */
  async function boot() {
    setICloudDirs(await backend.icloudDirs().catch(() => []));
    const list = await backend.vaultList();
    knownVaults = list.vaults;
    const last = list.vaults.find((v) => v.path === list.last);
    if (last?.available) {
      try {
        await entered(await backend.openVault(last.path));
        return;
      } catch (e) {
        setupNotice = t("Nie udało się otworzyć vaulta „{name}”: {error}", { name: last.name, error: vaultError(e) });
      }
    } else if (last) {
      setupNotice = t("Nie znaleziono vaulta „{name}” ({path}). Mógł zostać przeniesiony albo iCloud jeszcze go nie pobrał.", { name: last.name, path: prettyPath(last.path) });
    }
    setup = "first";
  }

  async function refresh() {
    if (!vault) return;
    try {
      show(await backend.summary());
    } catch {
      // Chwilowy błąd (np. plik w trakcie zapisu): kolejna zmiana i tak odświeży.
    }
  }

  function selectRegion(slug: string | null) {
    selectedRegion = slug;
    if (slug === null) activeModule = "panel";
  }

  // --- Linki [[...]] i nawigacja między obiektami ---

  /** Prośba do modułu o otwarcie konkretnego obiektu. */
  let focus = $state<{ path: string; n: number } | null>(null);
  let notice = $state<string | null>(null);
  let noticeTimer: ReturnType<typeof setTimeout> | undefined;
  let objectsCache: { project: string; version: number; refs: ObjectRef[] } | null = null;

  async function projectRefs(): Promise<ObjectRef[]> {
    const p = selectedProject;
    if (!p) return [];
    if (!objectsCache || objectsCache.project !== p || objectsCache.version !== version) {
      objectsCache = { project: p, version, refs: await backend.projectObjects(p) };
    }
    return objectsCache.refs;
  }

  let filesCache: { key: string; list: Promise<FileTarget[]> } | null = null;

  /** Pliki i foldery ze wszystkich regionów projektu. */
  function projectFiles(slug: string | null): Promise<FileTarget[]> {
    const p = vault?.projects.find((x) => x.slug === slug);
    if (!p) return Promise.resolve([]);
    const regions = p.regions.map((r) => r.slug);
    const key = JSON.stringify([vault?.root, version, p.slug, regions]);
    if (filesCache?.key !== key) filesCache = { key, list: fileTargets(p.slug, regions) };
    return filesCache.list;
  }

  function openFileTarget(slug: string, file: FileTarget) {
    selectedProject = slug;
    selectedRegion = file.region;
    activeModule = "file";
    focus = { path: file.target, n: (focus?.n ?? 0) + 1 };
  }

  function regionTitle(slug: string | null): string | null {
    if (!slug) return null;
    return project?.regions.find((r) => r.slug === slug)?.title ?? slug;
  }

  function showNotice(text: string) {
    notice = text;
    clearTimeout(noticeTimer);
    noticeTimer = setTimeout(() => (notice = null), 4000);
  }

  function openRef(ref: ObjectRef) {
    if (ref.region) {
      selectedRegion = ref.region;
      const withView: ObjectType[] = ["task", "note", "plan", "part", "log", "spec", "expense", "storage", "file"];
      activeModule = withView.includes(ref.object_type) ? ref.object_type : "panel";
    } else {
      selectRegion(null);
    }
    focus = { path: ref.path, n: (focus?.n ?? 0) + 1 };
  }

  setLinkContext({
    async items(query) {
      const q = fold(query.trim());
      const [refs, files] = await Promise.all([projectRefs(), projectFiles(selectedProject)]);
      const rank = (title: string) => Number(fold(title).startsWith(q));
      // Opisy plików pomijamy: na liście są same pliki.
      const objects = refs
        .filter((r) => !["project", "region", "file"].includes(r.object_type))
        .filter((r) => fold(r.title).includes(q) || r.slug.includes(q))
        .sort((a, b) => rank(b.title) - rank(a.title))
        .slice(0, 8)
        .map(
          (r): LinkItem => ({
            target: r.slug,
            title: r.title,
            meta: [TYPE_LABELS[r.object_type], regionTitle(r.region)].filter(Boolean).join(" · "),
          }),
        );
      const fromFiles = files
        .filter((f) => canLink(f) && (fold(f.title).includes(q) || fold(f.name).includes(q)))
        .sort((a, b) => rank(b.title) - rank(a.title))
        .slice(0, 8)
        .map(
          (f): LinkItem => ({
            target: f.target,
            title: f.title,
            meta: [f.isFolder ? t("Folder") : t("Plik"), f.folder, regionTitle(f.region)].filter(Boolean).join(" · "),
          }),
        );
      return [...objects, ...fromFiles].sort((a, b) => rank(b.title) - rank(a.title));
    },
    async open(target) {
      const lower = target.toLowerCase();
      const ref = (await projectRefs()).find((r) => r.slug.toLowerCase() === lower);
      if (ref) return openRef(ref);
      // Link ze ścieżką może prowadzić także do innego projektu.
      const slug = /^projects\/([^/]+)\//.exec(target)?.[1] ?? selectedProject;
      const file = findFile(await projectFiles(slug), target);
      if (slug && file) openFileTarget(slug, file);
      else showNotice(t("Nie znaleziono „{name}”", { name: target }));
    },
    openRef,
    project: () => selectedProject,
    version: () => version,
    attachTarget: () =>
      selectedProject && selectedRegion ? { project: selectedProject, region: selectedRegion } : null,
  });

  backFor(() => selectedRegion !== null, () => selectRegion(null));
  backFor(() => activeModule !== "panel", () => (activeModule = "panel"));
  backFor(() => drawerOpen, () => (drawerOpen = false));
  backFor(() => moreOpen, () => (moreOpen = false));
  backFor(() => settingsOpen, () => (settingsOpen = false));
  backFor(() => paletteOpen, () => (paletteOpen = false));
  backFor(() => syncOpen, () => (syncOpen = false));
  backFor(() => serverOpen, () => (serverOpen = false));
  backFor(() => conflictsOpen, () => (conflictsOpen = false));

  onMount(() => {
    let unlisten: (() => void) | undefined;
    let unlistenClose: (() => void) | undefined;
    let unlistenSync: (() => void) | undefined;
    (async () => {
      unlistenClose = await backend.onClose(closeApp);
      unlisten = await backend.onChange(() => {
        version++;
        refresh();
        loadSettings();
        loadConflicts();
      });
      unlistenSync = await backend.sync.onChange(() => {
        loadSync();
        loadConflicts();
      });
      loadSync();
      if (settings.textSize !== "normal") backend.setZoom(zoomFor(settings.textSize)).catch(() => {});
      demo = backend.demo;
      try {
        await boot();
      } catch (e) {
        error = errorText(e);
        setup = "first";
      } finally {
        booting = false;
      }
      // Po starcie, żeby nie spowalniać otwierania vaulta.
      if (!isMobile) setTimeout(() => checkForUpdate(), 5_000);
    })();
    // Telefon nie pyta aplikacji przed zamknięciem: system może ją zakończyć
    // w tle. Dlatego zapisujemy otwarte edytory, gdy tylko zniknie z ekranu.
    const hidden = () => {
      if (document.visibilityState === "hidden") settle().catch(() => {});
    };
    if (isMobile) document.addEventListener("visibilitychange", hidden);
    return () => {
      unlisten?.();
      unlistenClose?.();
      unlistenSync?.();
      document.removeEventListener("visibilitychange", hidden);
    };
  });
</script>

<svelte:window
  oncontextmenu={onContextMenu}
  onkeydown={(e) => {
    if ((e.metaKey || e.ctrlKey) && !e.altKey && e.key === "\\") {
      e.preventDefault();
      setCompact(!compact);
    }
    if ((e.metaKey || e.ctrlKey) && e.key === ",") {
      e.preventDefault();
      if (vault) settingsOpen = !settingsOpen;
    }
    if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "k") {
      e.preventDefault();
      if (vault) paletteOpen = !paletteOpen;
    }
  }}
/>

<ContextMenu onerror={(message) => (error = message)} />

{#if paletteOpen && vault}
  <CommandPalette
    {vault}
    currentProject={selectedProject}
    onopenhit={openHit}
    onnavigate={navigate}
    oncommand={(key) => {
      paletteOpen = false;
      openDialog(
        key === "new-project"
          ? { kind: "project" }
          : selectedProject
            ? { kind: "region", project: selectedProject }
            : null,
      );
    }}
    onclose={() => (paletteOpen = false)}
  />
{/if}

{#if dialog?.kind === "project"}
  <ProjectDialog
    onconfirm={({ title, icon, regions }) => createProject(title, icon, regions)}
    oncancel={() => openDialog(null)}
  />
{:else if dialog?.kind === "edit-project"}
  {@const { root, project: edited } = dialog}
  <ProjectDialog
    project={edited}
    error={dialogError}
    busy={dialogBusy}
    onconfirm={({ title, icon }) => editProject(root, edited, title, icon)}
    oncancel={() => openDialog(null)}
  />
{:else if dialog?.kind === "rename-region"}
  {@const { root, project: parent, region: edited } = dialog}
  <PromptDialog
    title={t("Zmień nazwę regionu")}
    label={t("Nazwa regionu")}
    initial={edited.title}
    confirmLabel={t("Zapisz")}
    error={dialogError}
    busy={dialogBusy}
    onconfirm={(title) => renameRegion(root, parent, edited, title)}
    oncancel={() => openDialog(null)}
  />
{:else if dialog?.kind === "region"}
  {@const target = dialog.project}
  <PromptDialog
    title={t("Nowy region")}
    label={t("Nazwa regionu w: {project}", { project: vault?.projects.find((p) => p.slug === target)?.title ?? target })}
    placeholder={t("np. Układ wydechowy, Klatka bezpieczeństwa")}
    onconfirm={(title) => createRegion(target, title)}
    oncancel={() => openDialog(null)}
  />
{/if}

{#if syncOpen}
  <SyncDialog
    {vault}
    overview={sync}
    failure={syncFailure}
    conflicts={conflicts.length}
    onopen={entered}
    onconflicts={() => {
      syncOpen = false;
      conflictsOpen = true;
    }}
    onpanel={() => {
      syncOpen = false;
      serverOpen = true;
    }}
    onclose={() => (syncOpen = false)}
  />
{/if}
{#if serverOpen}
  <ServerPanel
    {sync}
    vaultId={vault?.id ?? null}
    onsync={() => {
      serverOpen = false;
      syncOpen = true;
    }}
    onclose={() => (serverOpen = false)}
  />
{/if}
{#if conflictsOpen && vault}
  <ConflictsDialog
    root={vault.root}
    {conflicts}
    {version}
    onchange={loadConflicts}
    onclose={() => (conflictsOpen = false)}
  />
{/if}

{#if setup === "first"}
  <div class="setup-page">
    <VaultSetup
      mode="first"
      known={knownVaults}
      notice={setupNotice}
      onopen={entered}
      onforget={forgetVault}
      onsync={() => (syncOpen = true)}
    />
  </div>
{:else if !booting}
{#if settingsOpen && vault}
  <SettingsDialog {vault} modules={MODULES} onclose={() => (settingsOpen = false)} ontextsize={setTextSize} />
{/if}
{#if drafts.length > 0}
  <!-- Poza układem strony: pojawia się po wyjściu z edytora, więc nie może przesunąć klikanego elementu. -->
  <div class="alert unsaved" role="status">
    <Icon name="warning" size={15} />
    <span>{t("Niezapisane zmiany: {n}. Są zachowane w aplikacji, ale nie ma ich jeszcze w pliku.", { n: drafts.length })}</span>
    <button class="btn" onclick={() => (unsavedOpen = true)}>{t("Sprawdź")}</button>
  </div>
{/if}
{#if unsavedOpen && drafts.length > 0}
  <UnsavedDialog {version} onclose={() => (unsavedOpen = false)} />
{:else if ["available", "downloading", "installing"].includes(updates.status) && !updates.dismissed}
  <UpdateDialog prepare={prepareUpdate} />
{/if}
{#if setup === "add"}
  <VaultSetup mode="add" onopen={entered} oncancel={() => (setup = null)} />
{/if}
<div class="shell" class:compact class:narrow={layout.narrow} class:drawer-open={drawerOpen}>
  {#if layout.narrow && drawerOpen}
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
    <div class="drawer-backdrop" onclick={() => (drawerOpen = false)}></div>
  {/if}
  <!-- Pasek boczny -->
  <aside class="sidebar">
    <div class="brand">
      <img src="/logo.svg" alt="" width="22" height="22" />
      <span class="brand-name">TitaniumWorkshop</span>
      <button
        class="gear"
        title={`${compactLabel} (${modKey}\\)`}
        aria-expanded={!compact}
        onclick={() => setCompact(!compact)}
      >
        <Icon name="sidebar" size={15} />
      </button>
    </div>

    <button class="search" type="button" title={`${t("Szukaj")} (${modKey}K)`} onclick={() => (paletteOpen = true)}>
      <Icon name="search" size={14} />
      <span>{t("Szukaj")}</span>
      <kbd>{modKey}K</kbd>
    </button>

    <div class="section-label with-action">
      <span>{t("Projekty")}</span>
      {#if vault}
        <button class="mini-add" title={t("Nowy projekt")} onclick={() => openDialog({ kind: "project" })}>
          <Icon name="plus" size={13} />
        </button>
      {/if}
    </div>
    <!-- Na telefonie wybór projektu albo regionu zamyka menu. -->
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
    <nav class="tree" onclick={(e) => (e.target as Element).closest("button") && (drawerOpen = false)}>
      {#if vault}
        {#each activeProjects as p (p.slug)}
          {@const open = selectedProject === p.slug}
          <!-- svelte-ignore a11y_no_static_element_interactions -->
          <div class="row-wrap" oncontextmenu={(e) => openMenu(e, projectMenu(p))}>
            <button
              class="row project"
              class:active={open && (compact || selectedRegion === null)}
              title={p.title}
              onclick={() => {
                selectedProject = p.slug;
                selectRegion(null);
              }}
            >
              <span class="chev" class:open><Icon name="chevron" size={12} /></span>
              <Icon name={projectIcon(p.icon)} size={compact ? 18 : 15} />
              <span class="label">{p.title}</span>
            </button>
            <button class="row-action" title={t("Archiwizuj projekt")} onclick={() => archive(p.slug, null)}>
              <Icon name="archive" size={13} />
            </button>
          </div>
          {#if open && !compact}
            {#each p.regions.filter((r) => !r.archived) as r (r.slug)}
              <!-- svelte-ignore a11y_no_static_element_interactions -->
              <div class="row-wrap" oncontextmenu={(e) => openMenu(e, regionMenu(p.slug, r))}>
                <button
                  class="row region"
                  class:active={selectedRegion === r.slug}
                  onclick={() => selectRegion(r.slug)}
                >
                  <span class="dot"></span>
                  <span class="label">{r.title}</span>
                  <span class="num faint count">{regionTotal(r)}</span>
                </button>
                <button class="row-action" title={t("Archiwizuj region")} onclick={() => archive(p.slug, r.slug)}>
                  <Icon name="archive" size={13} />
                </button>
              </div>
            {/each}
            <button class="row region add-region" onclick={() => openDialog({ kind: "region", project: p.slug })}>
              <Icon name="plus" size={12} />
              <span class="label">{t("Nowy region")}</span>
            </button>
          {/if}
        {:else}
          <div class="pad" class:hidden={compact}>
            <p class="muted small">{t("Brak aktywnych projektów.")}</p>
          </div>
        {/each}
      {/if}
    </nav>

    {#if archivedItems.length > 0}
      <div class="archive">
        <button
          class="archive-toggle"
          title={t("Zarchiwizowane: {n}", { n: archivedItems.length })}
          onclick={() => (compact ? showArchive() : (archiveOpen = !archiveOpen))}
        >
          <span class="chev" class:open={archiveOpen}><Icon name="chevron" size={12} /></span>
          <Icon name="archive" size={13} />
          <span>{t("Zarchiwizowane")}</span>
          <span class="num faint">{archivedItems.length}</span>
        </button>
        {#if archiveOpen && !compact}
          <div class="archive-list">
            {#each archivedItems as a (keyOf(a.project, a.region))}
              {@const k = keyOf(a.project, a.region)}
              <!-- svelte-ignore a11y_no_static_element_interactions -->
              <div class="archived" oncontextmenu={(e) => openMenu(e, archivedMenu(a))}>
                <span class="a-title">
                  {a.title}
                  {#if a.context}<span class="a-ctx">{t("region")} · {a.context}</span>{:else}<span class="a-ctx">{t("projekt")}</span>{/if}
                </span>
                {#if confirmDelete === k}
                  <span class="a-confirm small">
                    {t("Usunąć? Trafi do kosza vaulta.")}
                    <span class="a-buttons">
                      <button class="btn danger" onclick={() => deleteArchived(a.project, a.region)}>{t("Usuń")}</button>
                      <button class="btn" onclick={() => (confirmDelete = null)}>{t("Anuluj")}</button>
                    </span>
                  </span>
                {:else}
                  <span class="a-actions">
                    <button class="icon-btn" title={t("Przywróć")} onclick={() => restore(a.project, a.region)}>
                      <Icon name="restore" size={13} />
                    </button>
                    <button class="icon-btn" title={t("Usuń")} onclick={() => (confirmDelete = k)}>
                      <Icon name="trash" size={13} />
                    </button>
                  </span>
                {/if}
              </div>
            {/each}
          </div>
        {/if}
      </div>
    {/if}

    <div class="vault">
      {#if switcherOpen}
        <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
        <div class="switcher-backdrop" onclick={() => (switcherOpen = false)}></div>
        <div class="switcher" role="menu">
          <div class="switcher-label">{t("Vaulty")}</div>
          {#each knownVaults as v (v.path)}
            {@const current = v.path === vault?.root}
            <div class="sw-row">
              <button
                class="sw-item"
                class:current
                role="menuitem"
                disabled={!v.available}
                title={v.available ? v.path : t("Folder niedostępny")}
                onclick={() => switchVault(v.path)}
              >
                <Icon name={inICloud(v.path) ? "cloud" : "folder"} size={14} />
                <span class="sw-text">
                  <span class="sw-name">{v.name}</span>
                  <span class="sw-path">{v.available ? prettyPath(v.path) : t("Folder niedostępny")}</span>
                </span>
                {#if current}<Icon name="check" size={14} />{/if}
              </button>
              {#if !current}
                <button class="icon-btn sw-forget" title={t("Usuń z listy (pliki zostają)")} onclick={() => forgetVault(v.path)}>
                  <Icon name="close" size={12} />
                </button>
              {/if}
            </div>
          {/each}
          <div class="sw-sep"></div>
          <button
            class="sw-item"
            role="menuitem"
            onclick={() => {
              switcherOpen = false;
              setup = "add";
            }}
          >
            <Icon name="plus" size={14} /> <span class="sw-name">{t("Nowy vault…")}</span>
          </button>
          <button class="sw-item" role="menuitem" onclick={openFolder}>
            <Icon name="folder" size={14} /> <span class="sw-name">{t("Otwórz istniejący vault…")}</span>
          </button>
        </div>
      {/if}
      {#if syncReady}
        <button
          class="vault-row"
          class:attention={syncWarning}
          title={`${t("Synchronizacja")}: ${syncText}`}
          onclick={() => (conflicts.length > 0 && !needsAttention(sync) ? (conflictsOpen = true) : (syncOpen = true))}
        >
          <Icon name={syncWarning ? "warning" : "sync"} size={14} />
          <span class="vault-name">
            {syncText}
          </span>
        </button>
      {/if}
      <div class="vault-bar">
      <button
        class="vault-row"
        title={vault ? `${vault.root}\n${t("Kliknij, aby przełączyć vault")}` : t("Wybierz vault")}
        onclick={() => {
          switcherOpen = !switcherOpen;
          if (switcherOpen) loadVaultList();
        }}
      >
        <Icon name={vault && inICloud(vault.root) ? "cloud" : "folder"} size={14} />
        <span class="vault-name">{vaultName}</span>
        <Icon name="selector" size={13} />
      </button>
      <button class="gear" title={t("Serwer")} onclick={() => (serverOpen = true)}>
        <Icon name="server" size={15} />
      </button>
      <button class="gear" title={`${t("Ustawienia")} (${modKey},)`} disabled={!vault} onclick={() => (settingsOpen = true)}>
        <Icon name="settings" size={15} />
      </button>
      </div>
    </div>
  </aside>

  <!-- Główny obszar -->
  <main class="main">
    <header class="topbar">
      {#if layout.narrow}
        <button class="gear m-btn" title={t("Menu")} onclick={() => (drawerOpen = true)}>
          <Icon name="menu" size={19} />
        </button>
        <button class="m-title" onclick={() => (drawerOpen = true)}>
          {#if project}<Icon name={projectIcon(project.icon)} size={16} />{/if}
          <span class="m-title-text">{region?.title ?? project?.title ?? vaultName}</span>
        </button>
        {#if vault}
          <button class="gear m-btn" title={t("Szukaj")} onclick={() => (paletteOpen = true)}>
            <Icon name="search" size={18} />
          </button>
        {/if}
        {#if syncReady}
          <button
            class="gear m-btn"
            class:attention={syncWarning}
            title={`${t("Synchronizacja")}: ${syncText}`}
            onclick={() => (conflicts.length > 0 && !needsAttention(sync) ? (conflictsOpen = true) : (syncOpen = true))}
          >
            <Icon name={syncWarning ? "warning" : "sync"} size={18} />
          </button>
        {/if}
      {:else if project}
        <div class="crumbs">
          <button
            class="gear"
            title={t("Zmień ikonę projektu")}
            onclick={() => vault && openDialog({ kind: "edit-project", root: vault.root, project })}
          >
            <Icon name={projectIcon(project.icon)} size={17} />
          </button>
          <button
            class="crumb"
            class:current={!region}
            title={project.title}
            onclick={() => selectRegion(null)}
            oncontextmenu={(e) => openMenu(e, projectMenu(project))}>{project.title}</button
          >
          {#if region}
            <span class="faint"><Icon name="chevron" size={12} /></span>
            <!-- svelte-ignore a11y_no_static_element_interactions -->
            <span class="crumb current" oncontextmenu={(e) => openMenu(e, regionMenu(project.slug, region))}
              >{region.title}</span
            >
          {/if}
          <button
            class="gear"
            title={region ? t("Zmień nazwę regionu") : t("Zmień nazwę projektu")}
            onclick={() => {
              if (!vault) return;
              const { root } = vault;
              openDialog(
                region
                  ? { kind: "rename-region", root, project: project.slug, region }
                  : { kind: "edit-project", root, project },
              );
            }}
          >
            <Icon name="pencil" size={14} />
          </button>
        </div>
      {/if}
      {#if notice}
        <span class="notice small">{notice}</span>
      {:else if demo && !layout.narrow}
        <span class="tag">{t("Podgląd w przeglądarce · dane demo")}</span>
      {/if}
    </header>

    <div class="content">
      {#if error}
        <div class="alert">
          <Icon name="warning" size={15} />
          <span>{error}</span>
        </div>
      {/if}

      {#if project}
        {#if region && !layout.narrow}
          <div class="segmented" role="tablist">
            <button
              class="seg"
              class:active={activeModule === "panel"}
              role="tab"
              aria-selected={activeModule === "panel"}
              onclick={() => (activeModule = "panel")}
            >
              <Icon name="panel" size={14} /> {t("Panel")}
            </button>
            {#each visibleModules as m (m.key)}
              <button
                class="seg"
                class:active={activeModule === m.key}
                role="tab"
                aria-selected={activeModule === m.key}
                onclick={() => (activeModule = m.key)}
              >
                <Icon name={m.icon} size={14} />
                {m.label}
              </button>
            {/each}
          </div>
        {/if}

        {#if layout.narrow && !region && activeModule !== "panel"}
          {@const m = MODULES.find((x) => x.key === activeModule)}
          <section class="pick-region">
            <div class="section-head">
              <Icon name={m?.icon ?? "panel"} size={14} />
              {t("{module}: wybierz region", { module: m?.label ?? "" })}
            </div>
            {#each project.regions.filter((r) => !r.archived) as r (r.slug)}
              {@const n = r.counts[activeModule as ObjectType] ?? 0}
              <button class="card pick-row" onclick={() => (selectedRegion = r.slug)}>
                <span class="region-title">{r.title}</span>
                <span class="num muted">{n}</span>
                <span class="faint"><Icon name="chevron" size={14} /></span>
              </button>
            {:else}
              <p class="muted small">{t("Ten projekt nie ma jeszcze regionów.")}</p>
            {/each}
          </section>
        {:else if region && activeModule === "task"}
          <TasksView project={project.slug} region={region.slug} {version} {focus} />
        {:else if region && activeModule === "note"}
          <NotesView project={project.slug} region={region.slug} {version} {focus} />
        {:else if region && activeModule === "plan"}
          <PlansView project={project.slug} region={region.slug} {version} {focus} />
        {:else if region && activeModule === "part"}
          <PartsView project={project.slug} region={region.slug} {version} {focus} />
        {:else if region && activeModule === "log"}
          <LogView project={project.slug} region={region.slug} {version} {focus} />
        {:else if region && activeModule === "spec"}
          <SpecsView project={project.slug} region={region.slug} {version} {focus} />
        {:else if region && activeModule === "canvas"}
          <CanvasView project={project.slug} region={region.slug} {version} />
        {:else if region && activeModule === "file"}
          <FilesView project={project.slug} region={region.slug} {version} {focus} />
        {:else if region && activeModule === "storage"}
          <StorageView project={project.slug} region={region.slug} {version} {focus} {regionTitle} />
        {:else if region && activeModule === "expense"}
          <BudgetView project={project.slug} region={region.slug} regionTitle={region.title} {version} {focus} />
        {:else if region && activeModule !== "panel"}
          {@const m = MODULES.find((x) => x.key === activeModule)}
          <div class="card placeholder">
            <span class="metal-badge"><Icon name={m?.icon ?? "panel"} size={16} /></span>
            <div>
              <div class="placeholder-title">{m?.label}</div>
              <div class="muted small">{t("Ten moduł jest w budowie: pojawi się w kolejnych wersjach.")}</div>
            </div>
          </div>
        {:else}

        <!-- Założenia (z edycją) -->
        {#key `${vault?.root}/${project.slug}/${region?.slug ?? ""}`}
          <AssumptionsCard project={project.slug} region={region?.slug ?? null} {version} {focus} />
        {/key}

        <!-- Moduły -->
        <section
          class="card modules"
          style:--wide={visibleModules.length}
          style:--narrow={visibleModules.length > 4 ? Math.ceil(visibleModules.length / 2) : visibleModules.length}
        >
          {#each visibleModules as m (m.key)}
            {@const count = region ? (region.counts[m.key] ?? 0) : projectTotal(project, m.key)}
            <button
              class="module"
              disabled={!region}
              title={region ? t("Otwórz: {name}", { name: m.label }) : t("Wybierz region, żeby otworzyć moduł")}
              onclick={() => (activeModule = m.key)}
            >
              <span class="module-head">
                <span class="metal-badge"><Icon name={m.icon} size={15} /></span>
                <span class="module-label">{m.label}</span>
              </span>
              <span class="module-count num" class:zero={count === 0}>{count}</span>
            </button>
          {/each}
        </section>

        <!-- Budżet całego projektu (tylko na panelu projektu) -->
        {#if !region}
          <ProjectBudget
            project={project.slug}
            regions={project.regions.filter((r) => !r.archived).map((r) => ({ slug: r.slug, title: r.title }))}
            {version}
            onopenregion={(slug) => {
              selectRegion(slug);
              activeModule = "expense";
            }}
          />
        {/if}

        <!-- Regiony (tylko na panelu projektu) -->
        {#if !region}
          <section>
            <div class="section-head">
              <Icon name="panel" size={14} />
              {t("Regiony")}
              <span class="count num">{project.regions.filter((r) => !r.archived).length}</span>
            </div>
            <div class="region-grid">
              {#each project.regions.filter((r) => !r.archived) as r (r.slug)}
                {@const filled = visibleModules.filter((m) => (r.counts[m.key] ?? 0) > 0)}
                <button
                  class="card region-tile"
                  onclick={() => selectRegion(r.slug)}
                  oncontextmenu={(e) => openMenu(e, regionMenu(project.slug, r))}
                >
                  <div class="region-top">
                    <span class="region-title">{r.title}</span>
                    <span class="faint"><Icon name="chevron" size={14} /></span>
                  </div>
                  <div class="region-meta small muted">
                    <span class="num">{regionTotal(r)}</span> {objectsWord(regionTotal(r))}
                    {#if r.assumptions.length > 0}
                      <span class="sep">·</span>
                      <Icon name="assumption" size={12} />
                      <span class="num">{r.assumptions.length}</span>
                    {/if}
                  </div>
                  <div class="region-stats">
                    {#each filled as m (m.key)}
                      <span class="stat" title={m.label}>
                        <Icon name={m.icon} size={13} />
                        <span class="num">{r.counts[m.key]}</span>
                      </span>
                    {:else}
                      <span class="small faint">{t("Pusty region")}</span>
                    {/each}
                  </div>
                </button>
              {/each}
              <!-- Kafelek dodawania regionu (zawsze na końcu, przy braku regionów jedyny) -->
              <button class="card region-tile add-tile" onclick={() => openDialog({ kind: "region", project: project.slug })}>
                <span class="add-icon"><Icon name="plus" size={18} /></span>
                <span class="region-title">{project.regions.some((r) => !r.archived) ? t("Nowy region") : t("Dodaj pierwszy region")}</span>
                <span class="small muted">{t("np. Silnik, Trasa, Kuchnia")}</span>
              </button>
            </div>
          </section>
        {/if}

        {#if vault && vault.errors.length > 0}
          <section class="card">
            <div class="card-header">
              <Icon name="warning" size={14} />
              {t("Pliki z błędami")}
              <span class="count num">{vault.errors.length}</span>
            </div>
            {#each vault.errors as e (e.path)}
              <div class="error-row small"><code>{e.path}</code><span class="muted">{errorText(e.message)}</span></div>
            {/each}
          </section>
        {/if}
        {/if}
      {:else if vault && activeProjects.length === 0}
        <WelcomeScreen
          archivedCount={vault.projects.filter((p) => p.archived).length}
          {vaultName}
          onnewproject={() => openDialog({ kind: "project" })}
          onshowarchive={showArchive}
        />
      {:else if !error}
        <div class="empty muted">{t("Otwórz vault, żeby zobaczyć projekty.")}</div>
      {/if}
    </div>

    {#if layout.narrow && project}
      {#if moreOpen}
        <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
        <div class="more-backdrop" onclick={() => (moreOpen = false)}></div>
        <div class="more-sheet card" role="menu">
          <button class="more-item" class:active={activeModule === "panel"} role="menuitem" onclick={() => openModule("panel")}>
            <Icon name="panel" size={18} /> {region ? t("Przegląd regionu") : t("Przegląd projektu")}
          </button>
          {#each moreModules as m (m.key)}
            <button class="more-item" class:active={activeModule === m.key} role="menuitem" onclick={() => openModule(m.key)}>
              <Icon name={m.icon} size={18} /> {m.label}
            </button>
          {/each}
          <div class="more-sep"></div>
          <button class="more-item" role="menuitem" onclick={() => ((moreOpen = false), (paletteOpen = true))}>
            <Icon name="search" size={18} /> {t("Szukaj")}
          </button>
          <button class="more-item" role="menuitem" onclick={() => ((moreOpen = false), (syncOpen = true))}>
            <Icon name="sync" size={18} /> {t("Synchronizacja")}
          </button>
          <button class="more-item" role="menuitem" onclick={() => ((moreOpen = false), (serverOpen = true))}>
            <Icon name="server" size={18} /> {t("Serwer")}
          </button>
          <button class="more-item" role="menuitem" onclick={() => ((moreOpen = false), (settingsOpen = true))}>
            <Icon name="settings" size={18} /> {t("Ustawienia")}
          </button>
        </div>
      {/if}
      <nav class="bottom-nav" aria-label={t("Moduły")}>
        {#each bottomModules as m (m.key)}
          <button
            class="bottom-item"
            class:active={activeModule === m.key && !moreOpen}
            aria-current={activeModule === m.key ? "page" : undefined}
            onclick={() => openModule(m.key)}
          >
            <Icon name={m.icon} size={20} />
            <span>{m.label}</span>
          </button>
        {/each}
        <button
          class="bottom-item"
          class:active={moreOpen || (activeModule !== "panel" && !BOTTOM.includes(activeModule as ObjectType))}
          aria-expanded={moreOpen}
          onclick={() => (moreOpen = !moreOpen)}
        >
          <Icon name="more" size={20} />
          <span>{t("Więcej")}</span>
        </button>
      </nav>
    {/if}
  </main>
</div>
{/if}

<style>
  .shell {
    display: grid;
    grid-template-columns: 248px 1fr;
    height: 100%;
  }

  /* Pasek boczny */

  .sidebar {
    display: flex;
    flex-direction: column;
    background: var(--metal-side);
    border-right: 1px solid var(--line-strong);
    box-shadow: inset -1px 0 0 rgba(255, 255, 255, 0.7);
    padding: 14px 10px 10px;
    min-height: 0;
  }

  .brand {
    display: flex;
    align-items: center;
    gap: 9px;
    padding: 2px 6px 14px;
    font-weight: 650;
    letter-spacing: 0.01em;
  }

  .brand-name {
    flex: 1;
  }

  .hidden {
    display: none;
  }

  /* Zwinięty pasek: same ikony, nazwy w podpowiedziach */

  .shell.compact {
    grid-template-columns: 56px 1fr;
  }

  .compact .brand,
  .compact .vault-bar {
    flex-direction: column;
  }

  .compact .brand {
    padding: 2px 0 10px;
  }

  .compact :is(.brand-name, .search span, kbd, .section-label span, .row .label, .chev, .row-action, .vault-name),
  .compact .archive-toggle span:nth-child(n + 3),
  .compact .vault-bar .vault-row > :global(:last-child) {
    display: none;
  }

  .compact :is(.search, .row, .archive-toggle, .vault-row, .section-label) {
    justify-content: center;
    padding-left: 0;
    padding-right: 0;
  }

  .compact .search {
    padding: 8px 0;
  }

  .compact .row-wrap .row.project {
    padding-right: 0;
  }

  .compact .section-label.with-action {
    justify-content: center;
  }

  .compact .row {
    min-height: 34px;
  }

  .compact .switcher {
    right: auto;
    width: 260px;
  }

  .search {
    display: flex;
    align-items: center;
    gap: 7px;
    width: 100%;
    padding: 5px 8px;
    margin-bottom: 16px;
    border: 1px solid var(--line-strong);
    border-radius: 6px;
    background: var(--surface);
    color: var(--muted);
    box-shadow: inset 0 1px 2px rgba(20, 30, 40, 0.04);
    text-align: left;
  }

  .search span {
    flex: 1;
  }

  kbd {
    font-family: inherit;
    font-size: 11px;
    padding: 0 5px;
    border: 1px solid var(--line-strong);
    border-radius: 4px;
    background: var(--metal);
    color: var(--muted);
  }

  .section-label {
    font-size: 11px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.07em;
    color: var(--faint);
    padding: 0 8px 6px;
  }

  .tree {
    flex: 1;
    overflow-y: auto;
  }

  .row {
    display: flex;
    align-items: center;
    gap: 7px;
    width: 100%;
    padding: 5px 8px;
    border: 1px solid transparent;
    border-radius: 6px;
    background: none;
    text-align: left;
    color: var(--text);
  }

  .row:hover {
    background: rgba(255, 255, 255, 0.6);
  }

  .row.active {
    background: var(--surface);
    border-color: var(--line-strong);
    box-shadow: var(--shadow);
    font-weight: 600;
  }

  .row .label {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .row.project {
    font-weight: 600;
    color: var(--metal-ink);
  }

  .row.region {
    padding-left: 34px;
  }

  .chev {
    display: inline-flex;
    color: var(--faint);
    transition: transform 0.15s;
  }

  .chev.open {
    transform: rotate(90deg);
  }

  .dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: #b9c0c7;
    flex-shrink: 0;
  }

  .row.active .dot {
    background: var(--accent);
  }

  .pad {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 8px;
    padding: 0 8px;
  }

  .section-label.with-action {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }

  .mini-add {
    display: inline-flex;
    padding: 2px;
    border: 1px solid transparent;
    border-radius: 5px;
    background: none;
    color: var(--muted);
  }

  .mini-add:hover {
    border-color: var(--line-strong);
    background: var(--surface);
    color: var(--text);
  }

  /* Wiersz drzewa + akcja (archiwizacja) widoczna po najechaniu */
  .row-wrap {
    position: relative;
  }

  .row-action {
    position: absolute;
    top: 50%;
    right: 4px;
    transform: translateY(-50%);
    display: inline-flex;
    padding: 3px;
    border: 1px solid transparent;
    border-radius: 5px;
    background: none;
    color: var(--muted);
    opacity: 0;
    transition: opacity 0.12s;
  }

  .row-wrap:hover .row-action,
  .row-action:focus-visible {
    opacity: 1;
  }

  .row-action:hover {
    border-color: var(--line-strong);
    background: var(--surface);
    color: var(--text);
  }

  .row-wrap:hover .count {
    visibility: hidden;
  }

  .row-wrap .row.project {
    padding-right: 28px;
  }

  .add-region {
    color: var(--faint);
    font-weight: 400;
  }

  .add-region:hover {
    color: var(--text);
  }

  /* Archiwum */
  .archive {
    border-top: 1px solid var(--line-strong);
    padding: 8px 0 6px;
  }

  .archive-toggle {
    display: flex;
    align-items: center;
    gap: 7px;
    width: 100%;
    padding: 4px 8px;
    border: none;
    border-radius: 6px;
    background: none;
    color: var(--muted);
    font-size: 12.5px;
    text-align: left;
  }

  .archive-toggle span:nth-child(3) {
    flex: 1;
  }

  .archive-toggle:hover {
    background: rgba(255, 255, 255, 0.6);
    color: var(--text);
  }

  .archive-list {
    display: flex;
    flex-direction: column;
    gap: 2px;
    max-height: 220px;
    overflow-y: auto;
    padding: 4px 0 0 8px;
  }

  .archived {
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 5px 6px;
    border-radius: 6px;
  }

  .archived:hover {
    background: rgba(255, 255, 255, 0.6);
  }

  .archived:has(.a-actions) {
    flex-direction: row;
    align-items: center;
  }

  .a-title {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    font-size: 12.5px;
    color: var(--muted);
  }

  .a-ctx {
    font-size: 11px;
    color: var(--faint);
  }

  .a-actions {
    display: flex;
    gap: 2px;
  }

  .icon-btn {
    display: inline-flex;
    padding: 3px;
    border: 1px solid transparent;
    border-radius: 5px;
    background: none;
    color: var(--muted);
  }

  .icon-btn:hover {
    border-color: var(--line-strong);
    background: var(--surface);
    color: var(--text);
  }

  .a-confirm {
    display: flex;
    flex-direction: column;
    gap: 6px;
    color: var(--danger);
  }

  .a-buttons {
    display: flex;
    gap: 6px;
  }

  .a-buttons .btn {
    padding: 3px 9px;
    font-size: 12px;
  }

  .setup-page {
    height: 100%;
    overflow: auto;
  }

  .vault {
    position: relative;
    border-top: 1px solid var(--line-strong);
    padding: 8px 0 0;
  }

  .vault-bar {
    display: flex;
    align-items: center;
    gap: 4px;
  }

  .gear {
    display: inline-flex;
    flex-shrink: 0;
    padding: 6px;
    border: 1px solid transparent;
    border-radius: 7px;
    background: none;
    color: var(--muted);
  }

  .gear:hover:not(:disabled) {
    border-color: var(--line-strong);
    background: var(--surface);
    color: var(--text);
  }

  .vault-row {
    display: flex;
    flex: 1;
    min-width: 0;
    align-items: center;
    gap: 7px;
    width: 100%;
    padding: 6px 8px;
    border: 1px solid transparent;
    border-radius: 7px;
    background: none;
    color: var(--muted);
    font-size: 12.5px;
    text-align: left;
  }

  .vault-row:hover {
    border-color: var(--line-strong);
    background: var(--surface);
    color: var(--text);
  }

  .vault-row.attention {
    color: var(--danger);
  }

  .vault-name {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-weight: 600;
  }

  .switcher-backdrop {
    position: fixed;
    inset: 0;
    z-index: 40;
  }

  .switcher {
    position: absolute;
    left: 0;
    right: -40px;
    bottom: calc(100% + 4px);
    z-index: 41;
    display: flex;
    flex-direction: column;
    gap: 1px;
    max-height: 60vh;
    overflow: auto;
    padding: 6px;
    border: 1px solid var(--metal-border);
    border-radius: 9px;
    background: var(--surface);
    box-shadow: 0 14px 36px rgba(20, 30, 40, 0.2), 0 2px 6px rgba(20, 30, 40, 0.08);
  }

  .switcher-label {
    padding: 4px 8px 6px;
    font-size: 11px;
    font-weight: 650;
    letter-spacing: 0.04em;
    text-transform: uppercase;
    color: var(--faint);
  }

  .sw-row {
    display: flex;
    align-items: center;
  }

  .sw-item {
    display: flex;
    flex: 1;
    align-items: center;
    gap: 8px;
    min-width: 0;
    padding: 6px 8px;
    border: none;
    border-radius: 6px;
    background: none;
    color: var(--text);
    font-size: 13px;
    text-align: left;
  }

  .sw-item:hover:not(:disabled) {
    background: var(--metal);
  }

  .sw-item:disabled {
    opacity: 0.5;
  }

  .sw-item.current {
    color: var(--accent);
  }

  .sw-text {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
  }

  .sw-name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .sw-text .sw-name {
    font-weight: 600;
  }

  .sw-path {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 11px;
    color: var(--faint);
  }

  .sw-forget {
    opacity: 0;
  }

  .sw-row:hover .sw-forget {
    opacity: 1;
  }

  .sw-sep {
    height: 1px;
    margin: 4px 2px;
    background: var(--line);
  }

  /* Główny obszar */

  .main {
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
  }

  .topbar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    height: 52px;
    padding: 0 28px;
    background: var(--surface);
    border-bottom: 1px solid var(--line);
    flex-shrink: 0;
  }

  .crumbs {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    font-size: 16px;
    font-weight: 650;
  }

  .crumb {
    border: none;
    background: none;
    padding: 0;
    font-weight: inherit;
    color: var(--muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .crumb:hover {
    color: var(--text);
  }

  .crumb.current {
    color: var(--text);
  }

  .content {
    flex: 1;
    overflow-y: auto;
    padding: 20px 28px 32px;
    display: flex;
    flex-direction: column;
    gap: 16px;
  }

  /* Elementy obszaru głównego nie mogą się kurczyć przy długiej treści
     (wtedy pasek modułów się "zgniatał"); całość ma się przewijać. */
  .content > :global(*) {
    flex-shrink: 0;
  }

  /* Przełącznik modułów */

  .segmented {
    display: flex;
    gap: 2px;
    padding: 3px;
    width: fit-content;
    max-width: 100%;
    overflow-x: auto;
    border: 1px solid var(--metal-border);
    border-radius: 8px;
    background: var(--metal);
    box-shadow: var(--metal-highlight);
  }

  .seg {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 5px 11px;
    border: 1px solid transparent;
    border-radius: 6px;
    background: none;
    color: var(--muted);
    white-space: nowrap;
  }

  .seg:hover {
    color: var(--text);
  }

  .seg.active {
    background: var(--surface);
    border-color: var(--line-strong);
    box-shadow: var(--shadow-raised);
    color: var(--text);
    font-weight: 600;
  }

  /* Moduły */

  /* Każdy kafelek rysuje linię w 1-pikselowym odstępie, a karta ucina linie
     na brzegach. Działa to przy każdej liczbie modułów (część można ukryć). */
  .modules {
    display: grid;
    grid-template-columns: repeat(var(--wide), minmax(0, 1fr));
    gap: 1px;
    overflow: hidden;
  }

  /* Wszystkie moduły w jednym rzędzie tylko na szerokim ekranie, węziej w dwóch. */
  @media (max-width: 1440px) {
    .modules {
      grid-template-columns: repeat(var(--narrow), minmax(0, 1fr));
    }
  }

  @media (max-width: 720px) {
    .modules {
      grid-template-columns: repeat(3, minmax(0, 1fr));
    }
  }

  .module {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 12px 12px 14px;
    border: none;
    background: none;
    box-shadow: 0 0 0 1px var(--line);
    text-align: left;
    transition: background 0.15s;
  }

  .module:hover:not(:disabled) {
    background: var(--surface-sunken);
  }

  .module:disabled {
    cursor: default;
    color: inherit;
  }

  .notice {
    padding: 4px 10px;
    border: 1px solid #e7d3b0;
    border-radius: 6px;
    background: #fbf3e4;
    color: #8a5a14;
  }

  .placeholder {
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 22px 20px;
  }

  .placeholder-title {
    font-weight: 600;
    margin-bottom: 2px;
  }

  .module-head {
    display: flex;
    align-items: center;
    gap: 7px;
    min-width: 0;
  }

  .module-head .metal-badge {
    width: 24px;
    height: 24px;
    flex-shrink: 0;
  }

  .module-label {
    font-weight: 550;
    color: var(--muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .module-count {
    font-size: 22px;
    font-weight: 650;
    line-height: 1;
  }

  .module-count.zero {
    color: var(--faint);
  }

  /* Kafelki regionów */

  .section-head {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 4px 2px 10px;
    color: var(--metal-ink);
    font-weight: 600;
    font-size: 12.5px;
  }

  .section-head .count {
    color: var(--muted);
    font-weight: 500;
  }

  .region-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(220px, 1fr));
    gap: 12px;
  }

  .region-tile {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 14px 14px 12px;
    text-align: left;
    border-top: 3px solid #c3cad1;
    transition:
      border-color 0.15s,
      box-shadow 0.15s;
  }

  .add-tile {
    align-items: center;
    justify-content: center;
    gap: 4px;
    min-height: 110px;
    border-style: dashed;
    border-top: 1px dashed var(--line-strong);
    background: transparent;
    box-shadow: none;
    text-align: center;
  }

  .add-icon {
    display: inline-flex;
    color: var(--muted);
  }

  .region-tile:hover {
    border-color: var(--metal-border);
    border-top-color: var(--accent);
    box-shadow: var(--shadow-raised);
  }

  .region-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }

  .region-title {
    font-size: 15px;
    font-weight: 650;
  }

  .region-meta {
    display: flex;
    align-items: center;
    gap: 4px;
  }

  .region-meta .sep {
    margin: 0 2px;
  }

  .region-stats {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    margin-top: 6px;
    padding-top: 10px;
    border-top: 1px solid var(--line);
  }

  .stat {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 2px 7px;
    border: 1px solid var(--metal-border);
    border-radius: 5px;
    background: var(--metal);
    box-shadow: var(--metal-highlight);
    color: var(--metal-ink);
    font-size: 12px;
    font-weight: 600;
  }

  /* Komunikaty */

  .alert {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 9px 12px;
    border: 1px solid #e7c6c6;
    border-radius: var(--radius);
    background: var(--danger-soft);
    color: var(--danger);
  }

  .alert.unsaved {
    position: fixed;
    right: 20px;
    bottom: 20px;
    z-index: 70;
    max-width: calc(100vw - 40px);
    margin: 0;
    box-shadow: 0 8px 24px rgba(20, 30, 40, 0.18);
  }

  .error-row {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 8px 14px;
  }

  .error-row + .error-row {
    border-top: 1px solid var(--line);
  }

  .empty {
    padding: 80px 0;
    text-align: center;
  }
  /* --- Telefon (wąskie okno): ten sam próg co w layout.svelte.ts --- */

  .drawer-backdrop,
  .more-backdrop {
    position: fixed;
    inset: 0;
    z-index: 40;
    background: rgba(30, 37, 43, 0.32);
  }

  .shell.narrow {
    grid-template-columns: minmax(0, 1fr);
  }

  .shell.narrow .sidebar {
    position: fixed;
    top: 0;
    bottom: 0;
    left: 0;
    z-index: 45;
    width: min(300px, 86vw);
    padding-top: calc(14px + env(safe-area-inset-top));
    padding-bottom: calc(10px + env(safe-area-inset-bottom));
    overflow-y: auto;
    transform: translateX(-105%);
    transition: transform 0.18s ease;
    box-shadow: 0 0 32px rgba(20, 30, 40, 0.25);
  }

  .shell.narrow.drawer-open .sidebar {
    transform: none;
  }

  /* W menu na telefonie nie ma zwijania panelu ani skrótów klawiszowych. */
  .shell.narrow .brand .gear,
  .shell.narrow .search kbd {
    display: none;
  }

  .shell.narrow .topbar {
    justify-content: flex-start;
    gap: 2px;
    height: 52px;
    padding: 0 6px;
  }

  .m-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 42px;
    height: 42px;
    flex: none;
  }

  .m-btn.attention {
    color: var(--danger);
  }

  .m-title {
    display: flex;
    flex: 1;
    align-items: center;
    gap: 7px;
    min-width: 0;
    height: 42px;
    padding: 0 6px;
    border: 0;
    background: none;
    color: var(--text);
    font-size: 16px;
    font-weight: 650;
    text-align: left;
  }

  .m-title-text {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .shell.narrow .content {
    padding: 12px 12px 20px;
    gap: 12px;
  }

  .pick-region {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .pick-row {
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: 52px;
    padding: 10px 14px;
    color: var(--text);
    text-align: left;
  }

  .pick-row .region-title {
    flex: 1;
  }

  .bottom-nav {
    display: flex;
    flex-shrink: 0;
    /* Odstęp od paska systemu daje już body (app.css). */
    padding: 2px;
    border-top: 1px solid var(--line-strong);
    background: var(--surface);
  }

  .bottom-item {
    display: flex;
    flex: 1;
    flex-direction: column;
    align-items: center;
    gap: 2px;
    min-width: 0;
    padding: 7px 2px 6px;
    border: 0;
    background: none;
    color: var(--muted);
    font-size: 11px;
  }

  .bottom-item span {
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .bottom-item.active {
    color: var(--accent);
    font-weight: 650;
  }

  .more-sheet {
    position: fixed;
    right: 8px;
    bottom: calc(64px + env(safe-area-inset-bottom));
    left: 8px;
    z-index: 41;
    display: flex;
    flex-direction: column;
    max-height: 70vh;
    padding: 6px;
    overflow-y: auto;
    box-shadow: 0 12px 40px rgba(20, 30, 40, 0.25);
  }

  .more-item {
    display: flex;
    align-items: center;
    gap: 12px;
    min-height: 46px;
    padding: 8px 12px;
    border: 0;
    border-radius: 8px;
    background: none;
    color: var(--text);
    font-size: 15px;
    text-align: left;
  }

  .more-item.active {
    background: var(--accent-soft);
    color: var(--accent);
  }

  .more-sep {
    height: 1px;
    margin: 4px 8px;
    background: var(--line);
  }
</style>
