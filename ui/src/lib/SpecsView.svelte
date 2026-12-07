<script lang="ts">
  import { untrack } from "svelte";
  import { backend, type ObjectBase, type ObjectData, type ObjectPatch } from "./api";
  import Icon from "./Icon.svelte";
  import { objectMenu, openMenu } from "./menu.svelte";
  import { saveObject, trash } from "./saves.svelte";
  import SpecDetail from "./SpecDetail.svelte";
  import { SPEC_CATEGORIES, category, items, searchText } from "./specs";
  import { follow, replaceSaved, upsert } from "./text";
  import { compareText, errorText, t, tn } from "./i18n.svelte";
  import BackBar from "./BackBar.svelte";
  import { layout, onBack } from "./layout.svelte";

  let {
    project,
    region,
    version,
    focus = null,
  }: {
    project: string;
    region: string;
    version: number;
    focus?: { path: string; n: number } | null;
  } = $props();

  let specs = $state<ObjectData[]>([]);
  let loaded = $state(false);
  let error = $state<string | null>(null);
  let query = $state("");
  let filter = $state<string>("all");
  let selectedPath = $state<string | null>(null);
  // Na telefonie szczegóły zajmują cały ekran, a „wstecz” je zamyka.
  $effect(() => {
    if (layout.narrow && selectedPath) return onBack(() => (selectedPath = null));
  });
  let focusNew = $state(false);
  let expanded = $state(localStorage.getItem("specs.expanded") === "1");
  let copied = $state<string | null>(null);
  let copiedTimer: ReturnType<typeof setTimeout> | undefined;
  let pendingFocus: string | null = null;

  const selected = $derived(specs.find((s) => s.path === selectedPath) ?? null);
  const visible = $derived(
    specs
      .filter((s) => filter === "all" || category(s).key === filter)
      .filter((s) => !query.trim() || searchText(s).includes(query.trim().toLowerCase())),
  );
  /** Karty pogrupowane w kolejności kategorii. */
  const groups = $derived(
    SPEC_CATEGORIES.map((c) => ({
      ...c,
      items: visible
        .filter((s) => category(s).key === c.key)
        .sort((a, b) => compareText(a.title, b.title)),
    })).filter((g) => g.items.length > 0),
  );
  const counts = $derived(
    Object.fromEntries(SPEC_CATEGORIES.map((c) => [c.key, specs.filter((s) => category(s).key === c.key).length])),
  );

  $effect(() => {
    localStorage.setItem("specs.expanded", expanded ? "1" : "0");
  });

  let lastRegion = "";
  $effect(() => {
    const key = `${project}/${region}`;
    if (key !== lastRegion) {
      lastRegion = key;
      selectedPath = null;
      loaded = false;
      filter = "all";
      query = "";
    }
  });

  $effect(() => {
    void version;
    load(project, region);
  });

  $effect(() => {
    if (focus) {
      pendingFocus = focus.path;
      // Tylko nowa prośba: zmiana listy nie może znów otworzyć tamtego obiektu.
      untrack(applyFocus);
    }
  });

  function applyFocus() {
    if (pendingFocus && specs.some((s) => s.path === pendingFocus)) {
      focusNew = false;
      selectedPath = pendingFocus;
      filter = "all";
      query = "";
      pendingFocus = null;
    }
  }

  async function load(p: string, r: string) {
    try {
      const list = await backend.list(p, r, "spec");
      if (p !== project || r !== region) return;
      selectedPath = follow(specs, list, selectedPath);
      specs = list;
      loaded = true;
      applyFocus();
    } catch (e) {
      error = errorText(e);
    }
  }

  async function run<T>(fn: () => Promise<T>): Promise<T | undefined> {
    error = null;
    try {
      return await fn();
    } catch (e) {
      error = errorText(e);
    }
  }

  async function create() {
    const cat = filter === "all" ? "moment" : filter;
    const created = await run(async () => {
      const s = await backend.create(project, region, "spec", t("Nowa specyfikacja"));
      return backend.update(s.path, { fields: { category: cat } });
    });
    if (!created) return;
    specs = upsert(specs, created);
    query = "";
    selectedPath = created.path;
    focusNew = true;
  }

  async function save(path: string, patch: ObjectPatch, base: ObjectBase) {
    const s = await saveObject(path, patch, base);
    if (!s) return;
    const next = replaceSaved(specs, path, s);
    selectedPath = follow(specs, next, selectedPath);
    specs = next;
  }

  async function remove(path: string, id: string) {
    // Po błędzie obiekt nadal istnieje, więc zostaje na liście.
    if (!(await run(() => trash(path, id).then(() => true)))) return;
    specs = specs.filter((x) => x.id !== id);
    if (selectedPath === path) selectedPath = null;
  }

  function open(s: ObjectData) {
    focusNew = false;
    selectedPath = s.path;
  }

  async function copy(text: string, e: Event) {
    e.stopPropagation();
    try {
      await navigator.clipboard.writeText(text);
      copied = text;
      clearTimeout(copiedTimer);
      copiedTimer = setTimeout(() => (copied = null), 1500);
    } catch {
      // Brak dostępu do schowka: po prostu nic nie robimy.
    }
  }
</script>

<svelte:window
  onkeydown={(e) => {
    const inField = e.target instanceof Element && e.target.closest("input, select, .ProseMirror");
    if (e.key === "Escape" && expanded && selected && !inField) expanded = false;
  }}
/>

<div class="specs" class:with-detail={selected} class:expanded={selected && expanded}>
  <div class="main-col">
    <div class="toolbar">
      <div class="search">
        <Icon name="search" size={13} />
        <input bind:value={query} placeholder={t("Szukaj: np. kolektor, olej, VIN")} />
      </div>
      <span class="muted small num">{specs.length} {tn(specs.length, "karta|karty|kart")}</span>
      {#if copied}<span class="copied small">{t("Skopiowano: {value}", { value: copied })}</span>{/if}
      <button class="btn primary new" onclick={create}><Icon name="plus" size={14} /> {t("Nowa karta")}</button>
    </div>

    <div class="filters">
      <button class="chip" class:active={filter === "all"} onclick={() => (filter = "all")}>
        {t("Wszystkie")} <span class="num">{specs.length}</span>
      </button>
      {#each SPEC_CATEGORIES as c (c.key)}
        {#if counts[c.key] > 0 || filter === c.key}
          <button class="chip" class:active={filter === c.key} onclick={() => (filter = c.key)}>
            <Icon name={c.icon} size={12} />
            {c.label} <span class="num">{counts[c.key]}</span>
          </button>
        {/if}
      {/each}
    </div>

    {#if error}
      <div class="alert small"><Icon name="warning" size={14} /> {error}</div>
    {/if}

    {#if !loaded}
      <div class="empty muted">{t("Wczytywanie…")}</div>
    {:else if specs.length === 0}
      <div class="card empty-card muted">
        <span class="metal-badge"><Icon name="spec" size={16} /></span>
        <div>
          <div class="ph-title">{t("Brak specyfikacji")}</div>
          <div class="small">{t("Momenty dokręcania, płyny, luzy, kody lakieru: wszystko, czego szukasz z brudnymi rękami.")}</div>
        </div>
      </div>
    {:else if groups.length === 0}
      <p class="muted">{t("Nic nie pasuje do wyszukiwania.")}</p>
    {:else}
      {#each groups as g (g.key)}
        <section class="group">
          <header class="group-head"><Icon name={g.icon} size={14} /> {g.label}</header>
          <div class="grid">
            {#each g.items as s (s.path)}
              {@const rows = items(s)}
              <div
                class="card spec-card"
                class:selected={s.path === selectedPath}
                role="button"
                tabindex="0"
                onclick={() => open(s)}
                oncontextmenu={(e) =>
                  openMenu(e, objectMenu(s, { open: () => open(s), remove: () => remove(s.path, s.id) }))}
                onkeydown={(e) => e.key === "Enter" && (selectedPath = s.path)}
              >
                <div class="spec-title">{s.title}</div>
                {#if rows.length === 0}
                  <div class="small faint">{t("Brak wartości: kliknij, żeby dodać.")}</div>
                {:else}
                  <div class="rows">
                    {#each rows as r, i (i)}
                      <div class="row">
                        <span class="r-name">
                          {r.name}
                          {#if r.note}<span class="r-note">{r.note}</span>{/if}
                        </span>
                        <button
                          class="r-value num"
                          title={t("Kliknij, żeby skopiować")}
                          onclick={(e) => copy(`${r.value}${r.unit ? ` ${r.unit}` : ""}`, e)}
                        >
                          {r.value}{#if r.unit}<span class="r-unit">{r.unit}</span>{/if}
                        </button>
                      </div>
                    {/each}
                  </div>
                {/if}
                {#if typeof s.fields.source === "string" && s.fields.source}
                  <div class="source small faint">{t("Źródło: {source}", { source: String(s.fields.source) })}</div>
                {/if}
              </div>
            {/each}
          </div>
        </section>
      {/each}
    {/if}
  </div>

  {#if selected}
    <aside class="card side">
      {#if layout.narrow}<BackBar label={t("Specyfikacje")} onback={() => (selectedPath = null)} />{/if}
      <SpecDetail
        spec={selected}
        autofocus={focusNew}
        {expanded}
        ontoggleexpand={() => (expanded = !expanded)}
        onsave={save}
        onremove={() => remove(selected.path, selected.id)}
        onclose={() => (selectedPath = null)}
      />
    </aside>
  {/if}
</div>

<style>
  .specs {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 16px;
    align-items: start;
  }

  .specs.with-detail {
    grid-template-columns: minmax(0, 1fr) 400px;
  }

  .specs.expanded {
    grid-template-columns: minmax(0, 1fr);
  }

  .specs.expanded .main-col {
    display: none;
  }

  @media (max-width: 1080px) {
    .specs.with-detail {
      grid-template-columns: minmax(0, 1fr);
    }

    .specs.with-detail .main-col {
      display: none;
    }
  }

  .main-col {
    display: flex;
    flex-direction: column;
    gap: 12px;
    min-width: 0;
  }

  .toolbar {
    display: flex;
    align-items: center;
    gap: 12px;
  }

  .toolbar .new {
    margin-left: auto;
  }

  .search {
    display: flex;
    align-items: center;
    gap: 6px;
    width: 300px;
    max-width: 50%;
    padding: 0 9px;
    border: 1px solid var(--line-strong);
    border-radius: 6px;
    background: var(--surface);
    color: var(--faint);
  }

  .search:focus-within {
    border-color: var(--accent);
  }

  .search input {
    flex: 1;
    min-width: 0;
    padding: 6px 0;
    border: none;
    background: none;
    color: var(--text);
  }

  .search input:focus {
    outline: none;
  }

  .copied {
    padding: 2px 8px;
    border-radius: 5px;
    background: #eef6f0;
    color: #3f7550;
  }

  .filters {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .chip {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 3px 10px;
    border: 1px solid var(--line-strong);
    border-radius: 999px;
    background: var(--surface);
    color: var(--muted);
    font-size: 12.5px;
  }

  .chip .num {
    color: var(--faint);
  }

  .chip:hover {
    color: var(--text);
  }

  .chip.active {
    border-color: var(--metal-border);
    background: var(--metal);
    box-shadow: var(--metal-highlight);
    color: var(--text);
    font-weight: 600;
  }

  /* Grupy i karty */

  .group {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .group-head {
    display: flex;
    align-items: center;
    gap: 7px;
    margin: 6px 2px 0;
    font-size: 12.5px;
    font-weight: 650;
    color: var(--metal-ink);
  }

  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(280px, 1fr));
    gap: 12px;
    align-items: start;
  }

  .spec-card {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 12px 14px;
    cursor: pointer;
    transition:
      border-color 0.12s,
      box-shadow 0.12s;
  }

  .spec-card:hover {
    border-color: var(--metal-border);
    box-shadow: var(--shadow-raised);
  }

  .spec-card.selected {
    border-color: var(--accent);
    box-shadow: 0 0 0 2px var(--accent-soft);
  }

  .spec-title {
    font-size: 14px;
    font-weight: 650;
  }

  .rows {
    display: flex;
    flex-direction: column;
  }

  .row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 6px 0;
    border-top: 1px solid var(--line);
  }

  .r-name {
    display: flex;
    flex-direction: column;
    min-width: 0;
    color: var(--muted);
  }

  .r-note {
    font-size: 11.5px;
    color: var(--faint);
  }

  /* Duże, czytelne wartości: do odczytu z odległości przy aucie. */
  .r-value {
    display: inline-flex;
    align-items: baseline;
    gap: 4px;
    flex-shrink: 0;
    padding: 2px 6px;
    margin-right: -6px;
    border: 1px solid transparent;
    border-radius: 5px;
    background: none;
    font-size: 19px;
    font-weight: 700;
    color: var(--text);
    cursor: copy;
  }

  .r-value:hover {
    border-color: var(--line-strong);
    background: var(--surface-sunken);
  }

  .r-unit {
    font-size: 13px;
    font-weight: 600;
    color: var(--muted);
  }

  .source {
    padding-top: 2px;
  }

  .empty {
    padding: 40px 0;
    text-align: center;
  }

  .empty-card {
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 22px 20px;
  }

  .ph-title {
    font-weight: 600;
    color: var(--text);
  }

  .alert {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 12px;
    border: 1px solid #e7c6c6;
    border-radius: var(--radius);
    background: var(--danger-soft);
    color: var(--danger);
  }

  .side {
    position: sticky;
    top: 0;
    height: calc(100vh - 52px - 40px - 60px);
    min-height: 460px;
    overflow-y: auto;
  }
</style>
