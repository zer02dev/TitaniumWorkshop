<script lang="ts">
  import { onMount, tick } from "svelte";
  import {
    backend,
    type ObjectType,
    type ProjectSummary,
    type RegionSummary,
    type VaultSummary,
  } from "./lib/api";
  import Icon from "./lib/Icon.svelte";
  import type { IconName } from "./lib/icons";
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
  import CanvasView from "./lib/CanvasView.svelte";
  import WelcomeScreen from "./lib/WelcomeScreen.svelte";
  import VaultSetup from "./lib/VaultSetup.svelte";
  import UnsavedDialog from "./lib/UnsavedDialog.svelte";
  import SyncDialog from "./lib/SyncDialog.svelte";
  import ServerPanel from "./lib/ServerPanel.svelte";
  import ConflictsDialog from "./lib/ConflictsDialog.svelte";
  import { needsAttention, syncLabel, type Conflict, type SyncOverview } from "./lib/sync";
  import { currentDrafts, setVaultRoot, settle, unsaved } from "./lib/saves.svelte";
  import SettingsDialog from "./lib/SettingsDialog.svelte";
  import { applyVaultSettings, settings, zoomFor, type TextSize } from "./lib/settings.svelte";
  import { inICloud, prettyPath, setICloudDirs, vaultError } from "./lib/vaults";
  import { plural } from "./lib/text";
  import { setLinkContext } from "./lib/links";
  import { fold, type LinkItem } from "./lib/wikilink";
  import type { KnownVault, ObjectRef, SearchHit } from "./lib/api";

  type ModuleKey = "panel" | ObjectType;

  // Kolejność modułów zgodna z docs/SPEC.md (sekcja 6).
  const MODULES: { key: ObjectType; label: string; icon: IconName }[] = [
    { key: "task", label: "Zadania", icon: "task" },
    { key: "note", label: "Notatki", icon: "note" },
    { key: "plan", label: "Planowanie", icon: "plan" },
    { key: "part", label: "Części", icon: "part" },
    { key: "log", label: "Dziennik", icon: "log" },
    { key: "spec", label: "Specyfikacje", icon: "spec" },
    { key: "expense", label: "Budżet", icon: "expense" },
    { key: "canvas", label: "Canvas", icon: "panel" },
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
  let settingsOpen = $state(false);
  let unsavedOpen = $state(false);
  const drafts = $derived(currentDrafts());

  // Okno otwiera tylko użytkownik: kolejny konflikt nie może przerwać pracy.
  $effect(() => {
    if (drafts.length === 0) unsavedOpen = false;
  });

  $effect(() => {
    if (activeModule !== "panel" && settings.hiddenModules.includes(activeModule)) activeModule = "panel";
  });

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
    vault?.root.split(/[\\/]/).filter(Boolean).pop() ?? "Brak vaulta",
  );

  function regionTotal(r: RegionSummary): number {
    return Object.values(r.counts).reduce((a, b) => a + (b ?? 0), 0);
  }

  const objectsWord = (n: number) => plural(n, "obiekt", "obiekty", "obiektów");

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

  let dialog = $state<{ kind: "project" } | { kind: "region"; project: string } | null>(null);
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
      error = String(e);
    }
  }

  async function createProject(title: string, withRegions: boolean) {
    dialog = null;
    await act(async () => {
      const p = await backend.createProjectFolder(title);
      const slug = p.project ?? p.path.split("/")[1];
      if (withRegions) {
        for (const r of settings.newProjectRegions) await backend.createRegion(slug, r);
      }
      selectedProject = slug;
      selectRegion(null);
    });
  }

  async function createRegion(project: string, title: string) {
    dialog = null;
    await act(async () => {
      const r = await backend.createRegion(project, title);
      selectedProject = project;
      selectRegion(r.path.split("/")[3] ?? null);
    });
  }

  function archive(project: string, region: string | null) {
    act(() => backend.setArchived(project, region, true));
    showNotice(region ? "Region przeniesiony do archiwum" : "Projekt przeniesiony do archiwum");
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
      syncFailure = String(e);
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

  /** Zapisuje otwarte edytory i dopiero wtedy zamyka aplikację. */
  async function closeApp() {
    if (closing) return;
    closing = true;
    try {
      const timeout = new Promise<false>((done) => setTimeout(() => done(false), 15_000));
      if (!(await Promise.race([settle().then(() => true), timeout]))) {
        error = "Zapis jeszcze trwa. Spróbuj zamknąć aplikację ponownie za chwilę.";
      } else if (currentDrafts().length > 0 && !unsaved.persisted) {
        // Te zmiany są tylko w pamięci, więc zamknięcie by je skasowało.
        unsavedOpen = true;
      } else {
        await backend.closeApp();
      }
    } catch (e) {
      error = `Nie udało się zapisać zmian przed zamknięciem: ${e}`;
    } finally {
      closing = false;
    }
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
    const picked = await backend.pickFolder("Wybierz folder vaulta");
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
        setupNotice = `Nie udało się otworzyć vaulta „${last.name}”: ${vaultError(e)}`;
      }
    } else if (last) {
      setupNotice = `Nie znaleziono vaulta „${last.name}” (${prettyPath(last.path)}). Mógł zostać przeniesiony albo iCloud jeszcze go nie pobrał.`;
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
      const withView: ObjectType[] = ["task", "note", "plan", "part", "log", "spec", "expense"];
      activeModule = withView.includes(ref.object_type) ? ref.object_type : "panel";
    } else {
      selectRegion(null);
    }
    focus = { path: ref.path, n: (focus?.n ?? 0) + 1 };
  }

  setLinkContext({
    async items(query) {
      const q = fold(query.trim());
      const refs = (await projectRefs()).filter(
        (r) => r.object_type !== "project" && r.object_type !== "region",
      );
      const matches = q
        ? refs.filter((r) => fold(r.title).includes(q) || r.slug.includes(q))
        : refs;
      return matches
        .sort((a, b) => Number(fold(b.title).startsWith(q)) - Number(fold(a.title).startsWith(q)))
        .slice(0, 8)
        .map(
          (r): LinkItem => ({
            slug: r.slug,
            title: r.title,
            type: r.object_type,
            regionTitle: regionTitle(r.region),
          }),
        );
    },
    async open(target) {
      const t = target.toLowerCase();
      const ref = (await projectRefs()).find((r) => r.slug.toLowerCase() === t);
      if (ref) openRef(ref);
      else showNotice(`Nie znaleziono obiektu „${target}”`);
    },
    openRef,
    project: () => selectedProject,
    version: () => version,
    attachTarget: () =>
      selectedProject && selectedRegion ? { project: selectedProject, region: selectedRegion } : null,
  });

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
        error = String(e);
        setup = "first";
      } finally {
        booting = false;
      }
    })();
    return () => {
      unlisten?.();
      unlistenClose?.();
      unlistenSync?.();
    };
  });
</script>

<svelte:window
  onkeydown={(e) => {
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

{#if paletteOpen && vault}
  <CommandPalette
    {vault}
    currentProject={selectedProject}
    onopenhit={openHit}
    onnavigate={navigate}
    oncommand={(key) => {
      paletteOpen = false;
      dialog = key === "new-project" ? { kind: "project" } : selectedProject ? { kind: "region", project: selectedProject } : null;
    }}
    onclose={() => (paletteOpen = false)}
  />
{/if}

{#if dialog?.kind === "project"}
  <PromptDialog
    title="Nowy projekt"
    label="Nazwa projektu"
    placeholder="np. Mazda MX-5 NA, Remont garażu"
    checkbox={settings.newProjectRegions.length > 0
      ? { label: "Dodaj regiony", hint: settings.newProjectRegions.join(", "), checked: true }
      : null}
    onconfirm={(title, withRegions) => createProject(title, withRegions)}
    oncancel={() => (dialog = null)}
  />
{:else if dialog?.kind === "region"}
  {@const target = dialog.project}
  <PromptDialog
    title="Nowy region"
    label={`Nazwa regionu w: ${vault?.projects.find((p) => p.slug === target)?.title ?? target}`}
    placeholder="np. Układ wydechowy, Klatka bezpieczeństwa"
    onconfirm={(title) => createRegion(target, title)}
    oncancel={() => (dialog = null)}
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
    <span>Niezapisane zmiany: {drafts.length}. Są zachowane w aplikacji, ale nie ma ich jeszcze w pliku.</span>
    <button class="btn" onclick={() => (unsavedOpen = true)}>Sprawdź</button>
  </div>
{/if}
{#if unsavedOpen && drafts.length > 0}
  <UnsavedDialog {version} onclose={() => (unsavedOpen = false)} />
{/if}
{#if setup === "add"}
  <VaultSetup mode="add" onopen={entered} oncancel={() => (setup = null)} />
{/if}
<div class="shell">
  <!-- Pasek boczny -->
  <aside class="sidebar">
    <div class="brand">
      <img src="/logo.svg" alt="" width="22" height="22" />
      <span>TitaniumWorkshop</span>
    </div>

    <button class="search" type="button" title="Szukaj (⌘K)" onclick={() => (paletteOpen = true)}>
      <Icon name="search" size={14} />
      <span>Szukaj</span>
      <kbd>⌘K</kbd>
    </button>

    <div class="section-label with-action">
      <span>Projekty</span>
      {#if vault}
        <button class="mini-add" title="Nowy projekt" onclick={() => (dialog = { kind: "project" })}>
          <Icon name="plus" size={13} />
        </button>
      {/if}
    </div>
    <nav class="tree">
      {#if vault}
        {#each activeProjects as p (p.slug)}
          {@const open = selectedProject === p.slug}
          <div class="row-wrap">
            <button
              class="row project"
              class:active={open && selectedRegion === null}
              onclick={() => {
                selectedProject = p.slug;
                selectRegion(null);
              }}
            >
              <span class="chev" class:open><Icon name="chevron" size={12} /></span>
              <Icon name="project" size={15} />
              <span class="label">{p.title}</span>
            </button>
            <button class="row-action" title="Archiwizuj projekt" onclick={() => archive(p.slug, null)}>
              <Icon name="archive" size={13} />
            </button>
          </div>
          {#if open}
            {#each p.regions.filter((r) => !r.archived) as r (r.slug)}
              <div class="row-wrap">
                <button
                  class="row region"
                  class:active={selectedRegion === r.slug}
                  onclick={() => selectRegion(r.slug)}
                >
                  <span class="dot"></span>
                  <span class="label">{r.title}</span>
                  <span class="num faint count">{regionTotal(r)}</span>
                </button>
                <button class="row-action" title="Archiwizuj region" onclick={() => archive(p.slug, r.slug)}>
                  <Icon name="archive" size={13} />
                </button>
              </div>
            {/each}
            <button class="row region add-region" onclick={() => (dialog = { kind: "region", project: p.slug })}>
              <Icon name="plus" size={12} />
              <span class="label">Nowy region</span>
            </button>
          {/if}
        {:else}
          <div class="pad">
            <p class="muted small">Brak aktywnych projektów.</p>
          </div>
        {/each}
      {/if}
    </nav>

    {#if archivedItems.length > 0}
      <div class="archive">
        <button class="archive-toggle" onclick={() => (archiveOpen = !archiveOpen)}>
          <span class="chev" class:open={archiveOpen}><Icon name="chevron" size={12} /></span>
          <Icon name="archive" size={13} />
          <span>Zarchiwizowane</span>
          <span class="num faint">{archivedItems.length}</span>
        </button>
        {#if archiveOpen}
          <div class="archive-list">
            {#each archivedItems as a (keyOf(a.project, a.region))}
              {@const k = keyOf(a.project, a.region)}
              <div class="archived">
                <span class="a-title">
                  {a.title}
                  {#if a.context}<span class="a-ctx">region · {a.context}</span>{:else}<span class="a-ctx">projekt</span>{/if}
                </span>
                {#if confirmDelete === k}
                  <span class="a-confirm small">
                    Usunąć? Trafi do kosza vaulta.
                    <span class="a-buttons">
                      <button class="btn danger" onclick={() => deleteArchived(a.project, a.region)}>Usuń</button>
                      <button class="btn" onclick={() => (confirmDelete = null)}>Anuluj</button>
                    </span>
                  </span>
                {:else}
                  <span class="a-actions">
                    <button class="icon-btn" title="Przywróć" onclick={() => restore(a.project, a.region)}>
                      <Icon name="restore" size={13} />
                    </button>
                    <button class="icon-btn" title="Usuń" onclick={() => (confirmDelete = k)}>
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
          <div class="switcher-label">Vaulty</div>
          {#each knownVaults as v (v.path)}
            {@const current = v.path === vault?.root}
            <div class="sw-row">
              <button
                class="sw-item"
                class:current
                role="menuitem"
                disabled={!v.available}
                title={v.available ? v.path : "Folder niedostępny"}
                onclick={() => switchVault(v.path)}
              >
                <Icon name={inICloud(v.path) ? "cloud" : "folder"} size={14} />
                <span class="sw-text">
                  <span class="sw-name">{v.name}</span>
                  <span class="sw-path">{v.available ? prettyPath(v.path) : "Folder niedostępny"}</span>
                </span>
                {#if current}<Icon name="check" size={14} />{/if}
              </button>
              {#if !current}
                <button class="icon-btn sw-forget" title="Usuń z listy (pliki zostają)" onclick={() => forgetVault(v.path)}>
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
            <Icon name="plus" size={14} /> <span class="sw-name">Nowy vault…</span>
          </button>
          <button class="sw-item" role="menuitem" onclick={openFolder}>
            <Icon name="folder" size={14} /> <span class="sw-name">Otwórz istniejący vault…</span>
          </button>
        </div>
      {/if}
      {#if syncReady}
        <button
          class="vault-row"
          class:attention={syncWarning}
          title="Synchronizacja"
          onclick={() => (conflicts.length > 0 && !needsAttention(sync) ? (conflictsOpen = true) : (syncOpen = true))}
        >
          <Icon name={syncWarning ? "warning" : "sync"} size={14} />
          <span class="vault-name">
            {conflicts.length > 0 && !needsAttention(sync) ? `Konflikty: ${conflicts.length}` : syncLabel(sync)}
          </span>
        </button>
      {/if}
      <div class="vault-bar">
      <button
        class="vault-row"
        title={vault ? `${vault.root}\nKliknij, aby przełączyć vault` : "Wybierz vault"}
        onclick={() => {
          switcherOpen = !switcherOpen;
          if (switcherOpen) loadVaultList();
        }}
      >
        <Icon name={vault && inICloud(vault.root) ? "cloud" : "folder"} size={14} />
        <span class="vault-name">{vaultName}</span>
        <Icon name="selector" size={13} />
      </button>
      <button class="gear" title="Serwer" onclick={() => (serverOpen = true)}>
        <Icon name="server" size={15} />
      </button>
      <button class="gear" title="Ustawienia (⌘,)" disabled={!vault} onclick={() => (settingsOpen = true)}>
        <Icon name="settings" size={15} />
      </button>
      </div>
    </div>
  </aside>

  <!-- Główny obszar -->
  <main class="main">
    <header class="topbar">
      {#if project}
        <div class="crumbs">
          <button class="crumb" onclick={() => selectRegion(null)}>{project.title}</button>
          {#if region}
            <span class="faint"><Icon name="chevron" size={12} /></span>
            <span class="crumb current">{region.title}</span>
          {/if}
        </div>
      {/if}
      {#if notice}
        <span class="notice small">{notice}</span>
      {:else if demo}
        <span class="tag">Podgląd w przeglądarce · dane demo</span>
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
        {#if region}
          <div class="segmented" role="tablist">
            <button
              class="seg"
              class:active={activeModule === "panel"}
              role="tab"
              aria-selected={activeModule === "panel"}
              onclick={() => (activeModule = "panel")}
            >
              <Icon name="panel" size={14} /> Panel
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

        {#if region && activeModule === "task"}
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
        {:else if region && activeModule === "expense"}
          <BudgetView project={project.slug} region={region.slug} regionTitle={region.title} {version} {focus} />
        {:else if region && activeModule !== "panel"}
          {@const m = MODULES.find((x) => x.key === activeModule)}
          <div class="card placeholder">
            <span class="metal-badge"><Icon name={m?.icon ?? "panel"} size={16} /></span>
            <div>
              <div class="placeholder-title">{m?.label}</div>
              <div class="muted small">Ten moduł jest w budowie: pojawi się w kolejnych wersjach.</div>
            </div>
          </div>
        {:else}

        <!-- Założenia (z edycją) -->
        {#key `${vault?.root}/${project.slug}/${region?.slug ?? ""}`}
          <AssumptionsCard project={project.slug} region={region?.slug ?? null} {version} {focus} />
        {/key}

        <!-- Moduły -->
        <section class="card modules">
          {#each visibleModules as m (m.key)}
            {@const count = region ? (region.counts[m.key] ?? 0) : projectTotal(project, m.key)}
            <button
              class="module"
              disabled={!region}
              title={region ? `Otwórz: ${m.label}` : "Wybierz region, żeby otworzyć moduł"}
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
              Regiony
              <span class="count num">{project.regions.filter((r) => !r.archived).length}</span>
            </div>
            <div class="region-grid">
              {#each project.regions.filter((r) => !r.archived) as r (r.slug)}
                {@const filled = visibleModules.filter((m) => (r.counts[m.key] ?? 0) > 0)}
                <button class="card region-tile" onclick={() => selectRegion(r.slug)}>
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
                      <span class="small faint">Pusty region</span>
                    {/each}
                  </div>
                </button>
              {/each}
              <!-- Kafelek dodawania regionu (zawsze na końcu, przy braku regionów jedyny) -->
              <button class="card region-tile add-tile" onclick={() => (dialog = { kind: "region", project: project.slug })}>
                <span class="add-icon"><Icon name="plus" size={18} /></span>
                <span class="region-title">{project.regions.some((r) => !r.archived) ? "Nowy region" : "Dodaj pierwszy region"}</span>
                <span class="small muted">np. Silnik, Elektryka, Wnętrze</span>
              </button>
            </div>
          </section>
        {/if}

        {#if vault && vault.errors.length > 0}
          <section class="card">
            <div class="card-header">
              <Icon name="warning" size={14} />
              Pliki z błędami
              <span class="count num">{vault.errors.length}</span>
            </div>
            {#each vault.errors as e (e.path)}
              <div class="error-row small"><code>{e.path}</code><span class="muted">{e.message}</span></div>
            {/each}
          </section>
        {/if}
        {/if}
      {:else if vault && activeProjects.length === 0}
        <WelcomeScreen
          archivedCount={vault.projects.filter((p) => p.archived).length}
          {vaultName}
          onnewproject={() => (dialog = { kind: "project" })}
          onshowarchive={() => (archiveOpen = true)}
        />
      {:else if !error}
        <div class="empty muted">Otwórz vault, żeby zobaczyć projekty.</div>
      {/if}
    </div>
  </main>
</div>
{/if}

<style>
  .shell {
    display: grid;
    grid-template-columns: 248px 1fr;
    height: 100vh;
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
    height: 100vh;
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
    font-size: 16px;
    font-weight: 650;
  }

  .crumb {
    border: none;
    background: none;
    padding: 0;
    font-weight: inherit;
    color: var(--muted);
  }

  .crumb:hover {
    color: var(--text);
  }

  .crumbs .crumb:only-child,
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

  .modules {
    display: grid;
    grid-template-columns: repeat(8, minmax(0, 1fr));
    overflow: hidden;
  }

  /* 8 modułów w jednym rzędzie dopiero na szerokim ekranie; węziej 2 rzędy po 4. */
  @media (max-width: 1440px) {
    .modules {
      grid-template-columns: repeat(4, minmax(0, 1fr));
    }

    .module:nth-child(4n) {
      border-right: none;
    }

    .module:nth-child(-n + 4) {
      border-bottom: 1px solid var(--line);
    }
  }

  .module {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 12px 12px 14px;
    border: none;
    border-right: 1px solid var(--line);
    background: none;
    text-align: left;
    transition: background 0.15s;
  }

  .module:last-child {
    border-right: none;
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
</style>
