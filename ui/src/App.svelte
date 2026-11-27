<script lang="ts">
  import { onMount } from "svelte";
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
  import { plural } from "./lib/text";
  import { setLinkContext } from "./lib/links";
  import { fold, type LinkItem } from "./lib/wikilink";
  import type { ObjectRef } from "./lib/api";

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
  ];

  const KIND_LABELS: Record<string, string> = {
    cel: "Cel",
    ograniczenie: "Ograniczenie",
    wymaganie: "Wymaganie",
    "poza-zakresem": "Poza zakresem",
    decyzja: "Decyzja",
  };

  let path = $state("");
  let vault = $state<VaultSummary | null>(null);
  let error = $state<string | null>(null);
  let demo = $state(false);
  let editingPath = $state(false);
  let selectedProject = $state<string | null>(null);
  let selectedRegion = $state<string | null>(null);
  let activeModule = $state<ModuleKey>("panel");
  /** Licznik zmian w vaulcie: moduły przeładowują dane, gdy rośnie. */
  let version = $state(0);

  const project = $derived(vault?.projects.find((p) => p.slug === selectedProject) ?? null);
  const region = $derived(project?.regions.find((r) => r.slug === selectedRegion) ?? null);
  const vaultName = $derived(
    demo ? "Dane demo" : (vault?.root.split(/[\\/]/).filter(Boolean).pop() ?? "Brak vaulta"),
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
    if (!v.projects.some((p) => p.slug === selectedProject)) {
      selectedProject = v.projects[0]?.slug ?? null;
      selectedRegion = null;
    }
  }

  async function load() {
    error = null;
    try {
      show(await backend.openVault(path.trim()));
      editingPath = false;
      version++;
    } catch (e) {
      error = String(e);
    }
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
    (async () => {
      unlisten = await backend.onChange(() => {
        version++;
        refresh();
      });
      if (backend.demo) {
        demo = true;
        await load();
        return;
      }
      const example = await backend.exampleVaultPath();
      if (example) {
        path = example;
        await load();
      } else {
        editingPath = true;
      }
    })();
    return () => unlisten?.();
  });
</script>

<div class="shell">
  <!-- Pasek boczny -->
  <aside class="sidebar">
    <div class="brand">
      <img src="/logo.svg" alt="" width="22" height="22" />
      <span>TitaniumWorkshop</span>
    </div>

    <button class="search" type="button" title="Wkrótce">
      <Icon name="search" size={14} />
      <span>Szukaj</span>
      <kbd>⌘K</kbd>
    </button>

    <div class="section-label">Projekty</div>
    <nav class="tree">
      {#if vault}
        {#each vault.projects as p (p.slug)}
          {@const open = selectedProject === p.slug}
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
          {#if open}
            {#each p.regions as r (r.slug)}
              <button
                class="row region"
                class:active={selectedRegion === r.slug}
                onclick={() => selectRegion(r.slug)}
              >
                <span class="dot"></span>
                <span class="label">{r.title}</span>
                <span class="num faint">{regionTotal(r)}</span>
              </button>
            {/each}
          {/if}
        {:else}
          <p class="muted small pad">Brak projektów w tym vaulcie.</p>
        {/each}
      {/if}
    </nav>

    <div class="vault">
      {#if editingPath && !demo}
        <form
          class="vault-form"
          onsubmit={(e) => {
            e.preventDefault();
            load();
          }}
        >
          <input class="input" bind:value={path} placeholder="Ścieżka do vaulta" />
          <button class="btn primary" type="submit">Otwórz</button>
        </form>
      {:else}
        <div class="vault-row">
          <Icon name="folder" size={14} />
          <span class="vault-name" title={vault?.root}>{vaultName}</span>
          {#if !demo}
            <button class="link" onclick={() => (editingPath = true)}>Zmień</button>
          {/if}
        </div>
      {/if}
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
            {#each MODULES as m (m.key)}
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

        <!-- Założenia -->
        {@const assumptions = region ? region.assumptions : project.assumptions}
        <section class="card">
          <div class="card-header">
            <Icon name="assumption" size={14} />
            Założenia {region ? "regionu" : "projektu"}
            <span class="count num">{assumptions.length}</span>
          </div>
          {#each assumptions as a (a.id)}
            <div class="assumption">
              <span class="kind">
                {#if a.kind}<span class="tag">{KIND_LABELS[a.kind] ?? a.kind}</span>{/if}
              </span>
              <span class="title">{a.title}</span>
              {#if a.status}<span class="status small muted">{a.status}</span>{/if}
            </div>
          {:else}
            <p class="empty-row muted">Brak założeń. Zapisz cele, ograniczenia i decyzje.</p>
          {/each}
        </section>

        <!-- Moduły -->
        <section class="card modules">
          {#each MODULES as m (m.key)}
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
            regions={project.regions.map((r) => ({ slug: r.slug, title: r.title }))}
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
              <span class="count num">{project.regions.length}</span>
            </div>
            <div class="region-grid">
              {#each project.regions as r (r.slug)}
                {@const filled = MODULES.filter((m) => (r.counts[m.key] ?? 0) > 0)}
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
      {:else if !error}
        <div class="empty muted">Otwórz vault, żeby zobaczyć projekty.</div>
      {/if}
    </div>
  </main>
</div>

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
    padding: 0 8px;
  }

  .vault {
    border-top: 1px solid var(--line-strong);
    padding: 10px 4px 0;
  }

  .vault-row {
    display: flex;
    align-items: center;
    gap: 7px;
    color: var(--muted);
    font-size: 12px;
  }

  .vault-name {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .vault-form {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .link {
    border: none;
    background: none;
    padding: 0;
    color: var(--accent);
    font-size: 12px;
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

  /* Założenia */

  .assumption {
    display: grid;
    grid-template-columns: 112px 1fr auto;
    align-items: center;
    gap: 12px;
    padding: 9px 14px;
  }

  .assumption + .assumption {
    border-top: 1px solid var(--line);
  }

  .assumption .title {
    font-weight: 500;
  }

  .empty-row {
    margin: 0;
    padding: 12px 14px;
  }

  /* Moduły */

  .modules {
    display: grid;
    grid-template-columns: repeat(7, minmax(0, 1fr));
    overflow: hidden;
  }

  @media (max-width: 1100px) {
    .modules {
      grid-template-columns: repeat(4, minmax(0, 1fr));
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
