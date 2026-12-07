<script lang="ts">
  // Magazyn: drzewo miejsc regionu (regał › półka › pudło) i szukanie po kodzie.
  import { untrack } from "svelte";
  import { backend, isMobile, type CodeMatch, type ObjectBase, type ObjectData, type ObjectPatch } from "./api";
  import Icon from "./Icon.svelte";
  import { getLinkContext } from "./links";
  import { copyText, objectMenu, openMenu } from "./menu.svelte";
  import { saveObject, trash } from "./saves.svelte";
  import StorageDetail from "./StorageDetail.svelte";
  import Thumb from "./Thumb.svelte";
  import { kindLabel, normalizeCode, parentSlug, placeCode, placePhoto, placeTree } from "./storage";
  import { follow, replaceSaved } from "./text";
  import { errorText, t, tn } from "./i18n.svelte";
  import BackBar from "./BackBar.svelte";
  import CodeScanner from "./CodeScanner.svelte";
  import { layout, onBack } from "./layout.svelte";

  let {
    project,
    region,
    version,
    focus = null,
    regionTitle,
  }: {
    project: string;
    region: string;
    version: number;
    focus?: { path: string; n: number } | null;
    regionTitle: (slug: string | null) => string | null;
  } = $props();

  const links = getLinkContext();

  /** Miejsca z całego projektu: rodzic może być w innym regionie. */
  let all = $state<ObjectData[]>([]);
  let loaded = $state(false);
  let error = $state<string | null>(null);
  let selectedPath = $state<string | null>(null);
  // Na telefonie szczegóły zajmują cały ekran, a „wstecz” je zamyka.
  $effect(() => {
    if (layout.narrow && selectedPath) return onBack(() => (selectedPath = null));
  });
  let focusNew = $state(false);
  let expanded = $state(localStorage.getItem("storage.expanded") === "1");
  let query = $state("");
  let matches = $state<CodeMatch[]>([]);
  // Skaner kodów z podglądem z kamery (tylko telefon).
  let scanning = $state(false);
  const searching = $derived(normalizeCode(query).length >= 2);
  let pendingFocus: string | null = null;
  let searchSeq = 0;

  const selected = $derived(all.find((p) => p.path === selectedPath) ?? null);
  const mine = $derived(all.filter((p) => p.region === region));

  /** Drzewo projektu przycięte do miejsc tego regionu i ich rodziców z innych regionów. */
  const rows = $derived.by(() => {
    const keep = new Set<string>();
    const bySlug = new Map(all.map((p) => [p.slug.toLowerCase(), p]));
    for (const p of mine) {
      keep.add(p.id);
      const seen = new Set<string>();
      for (let s = parentSlug(p); s && bySlug.has(s) && !seen.has(s); s = parentSlug(bySlug.get(s)!)) {
        seen.add(s);
        keep.add(bySlug.get(s)!.id);
      }
    }
    return placeTree(all).filter((r) => keep.has(r.place.id));
  });

  /** Miejsce na miniaturę rezerwujemy, gdy choć jedno miejsce na liście ma zdjęcie. */
  const anyPhoto = $derived(rows.some((r) => placePhoto(r.place)));

  /** Kody, które w projekcie się powtarzają (np. po edycji pliku poza aplikacją). */
  const duplicates = $derived.by(() => {
    const seen = new Map<string, number>();
    for (const p of all) {
      const c = placeCode(p);
      if (c) seen.set(c, (seen.get(c) ?? 0) + 1);
    }
    return new Set([...seen].filter(([, n]) => n > 1).map(([c]) => c));
  });

  $effect(() => {
    localStorage.setItem("storage.expanded", expanded ? "1" : "0");
  });

  let lastRegion = "";
  $effect(() => {
    const key = `${project}/${region}`;
    if (key !== lastRegion) {
      lastRegion = key;
      selectedPath = null;
      loaded = false;
      query = "";
    }
  });

  $effect(() => {
    // Miejsca są z całego projektu, ale zmiana regionu też kończy wczytywanie.
    void version;
    void region;
    load(project);
  });

  $effect(() => {
    if (focus) {
      pendingFocus = focus.path;
      untrack(applyFocus);
    }
  });

  // Szukanie kodu w całym vaulcie, z tolerancją pomyłek.
  $effect(() => {
    const q = normalizeCode(query);
    void version;
    const my = ++searchSeq;
    if (q.length < 2) {
      matches = [];
      return;
    }
    backend.findCode(q, 8).then(
      (m) => {
        if (my === searchSeq) matches = m;
      },
      () => {
        if (my === searchSeq) matches = [];
      },
    );
  });

  function applyFocus() {
    if (pendingFocus && all.some((p) => p.path === pendingFocus)) {
      focusNew = false;
      selectedPath = pendingFocus;
      pendingFocus = null;
    }
  }

  async function load(p: string) {
    try {
      const list = await backend.storagePlaces(p);
      if (p !== project) return;
      selectedPath = follow(all, list, selectedPath);
      all = list;
      loaded = true;
      applyFocus();
    } catch (e) {
      error = errorText(e);
    }
  }

  async function create(inside: ObjectData | null = null) {
    error = null;
    try {
      let p = await backend.create(project, region, "storage", t("Nowe miejsce"));
      const fields: Record<string, unknown> = { kind: inside ? "pudlo" : "regal" };
      if (inside) fields.in = `[[${inside.slug}]]`;
      p = await backend.update(p.path, { fields });
      all = [...all, p];
      selectedPath = p.path;
      focusNew = true;
      query = "";
    } catch (e) {
      error = errorText(e);
    }
  }

  async function save(path: string, patch: ObjectPatch, base: ObjectBase) {
    const p = await saveObject(path, patch, base);
    if (!p) return;
    const next = replaceSaved(all, path, p);
    selectedPath = follow(all, next, selectedPath);
    all = next;
  }

  async function remove(path: string, id: string) {
    error = null;
    try {
      await trash(path, id);
    } catch (e) {
      error = errorText(e);
      return;
    }
    all = all.filter((x) => x.id !== id);
    if (selectedPath === path) selectedPath = null;
  }

  function open(p: ObjectData) {
    focusNew = false;
    if (p.region === region) selectedPath = p.path;
    else
      links?.openRef({
        id: p.id,
        object_type: "storage",
        title: p.title,
        status: p.status,
        kind: typeof p.fields.kind === "string" ? p.fields.kind : null,
        region: p.region,
        slug: p.slug,
        path: p.path,
      });
  }

  function openMatch(m: CodeMatch) {
    const p = all.find((x) => x.id === m.object.id);
    if (p) open(p);
    else links?.openRef(m.object);
  }

  function menuFor(p: ObjectData) {
    const code = placeCode(p);
    return objectMenu(p, {
      open: () => open(p),
      remove: p.region === region ? () => remove(p.path, p.id) : undefined,
      extra: [
        { label: t("Nowe miejsce w środku"), icon: "plus" as const, run: () => create(p) },
        ...(code ? [{ label: t("Kopiuj kod"), icon: "hash" as const, run: () => copyText(code) }] : []),
      ],
    });
  }
</script>

<svelte:window
  onkeydown={(e) => {
    const inField = e.target instanceof Element && e.target.closest("input, select, .ProseMirror");
    if (e.key === "Escape" && expanded && selected && !inField) expanded = false;
  }}
/>

<div class="storage" class:with-detail={selected} class:expanded={selected && expanded}>
  <div class="main-col">
    <div class="toolbar">
      <label class="code-search">
        <Icon name="search" size={14} />
        <input
          bind:value={query}
          placeholder={t("Kod z pudełka, np. K7M")}
          aria-label={t("Szukaj po kodzie")}
          spellcheck="false"
          autocomplete="off"
          onkeydown={(e) => {
            if (e.key === "Enter" && matches[0]) openMatch(matches[0]);
            if (e.key === "Escape") query = "";
          }}
        />
        {#if query}
          <button class="clear" onclick={() => (query = "")} title={t("Wyczyść")}><Icon name="close" size={12} /></button>
        {/if}
      </label>
      {#if isMobile}
        <button
          class="btn scan"
          onclick={() => (scanning = true)}
          title={t("Zeskanuj kod z pudełka aparatem")}
          aria-label={t("Zeskanuj kod z pudełka aparatem")}
        >
          <Icon name="camera" size={15} />
        </button>
      {/if}
      <span class="muted small num">{tn(mine.length, "{n} miejsce|{n} miejsca|{n} miejsc")}</span>
      <button class="btn primary new" onclick={() => create(selected?.region === region ? selected : null)}>
        <Icon name="plus" size={14} />
        {selected?.region === region ? t("Nowe miejsce w środku") : t("Nowe miejsce")}
      </button>
    </div>

    {#if error}
      <div class="alert small"><Icon name="warning" size={14} /> {error}</div>
    {/if}

    {#if searching}
      <div class="card list">
        <div class="list-head small faint">
          {matches.some((m) => m.exact) ? t("Znaleziony kod") : t("Najbliższe kody")}
        </div>
        {#each matches as m (m.object.id)}
          <button class="row match" onclick={() => openMatch(m)}>
            <span class="code" class:exact={m.exact}>{m.code}</span>
            <span class="name">
              <span class="name-title">{m.object.title}</span>
              <span class="name-sub">
                {kindLabel(m.object.kind)}
                {#if m.project !== project}· {m.project}{:else if m.object.region !== region}· {regionTitle(m.object.region)}{/if}
              </span>
            </span>
            {#if !m.exact}<span class="small faint">{t("podobny")}</span>{/if}
          </button>
        {:else}
          <p class="empty-row muted">{t("Nie ma miejsca o takim ani podobnym kodzie.")}</p>
        {/each}
      </div>
    {:else if !loaded}
      <div class="empty muted">{t("Wczytywanie…")}</div>
    {:else}
      <div class="card list" role="tree" aria-label={t("Magazyn")}>
        {#each rows as { place: p, depth } (p.id)}
          {@const code = placeCode(p)}
          {@const other = p.region !== region}
          <div
            class="row"
            class:selected={p.path === selectedPath}
            class:other
            role="treeitem"
            aria-selected={p.path === selectedPath}
            tabindex="0"
            style:--depth={depth}
            onclick={() => open(p)}
            oncontextmenu={(e) => openMenu(e, menuFor(p))}
            onkeydown={(e) => (e.key === "Enter" || e.key === " ") && open(p)}
          >
            <span class="indent"></span>
            <span class="code" class:dup={duplicates.has(code)} title={duplicates.has(code) ? t("Ten kod ma kilka miejsc") : ""}>
              {code || "—"}
            </span>
            {#if placePhoto(p)}
              <Thumb path={placePhoto(p)!} size={36} />
            {:else if anyPhoto}
              <span class="no-photo"><Icon name="storage" size={14} /></span>
            {/if}
            <span class="name">
              <span class="name-title">{p.title}</span>
              <span class="name-sub">
                {kindLabel(p.fields.kind)}{#if other}&nbsp;· {regionTitle(p.region)}{/if}
              </span>
            </span>
            {#if duplicates.has(code)}<Icon name="warning" size={13} />{/if}
          </div>
        {:else}
          <div class="empty-state">
            <span class="metal-badge"><Icon name="storage" size={18} /></span>
            <p class="muted">
              {t("Zapisuj, gdzie leżą rzeczy: regały, półki i pudła. Każde miejsce dostaje krótki kod do napisania markerem.")}
            </p>
            <button class="btn" onclick={() => create()}><Icon name="plus" size={14} /> {t("Nowe miejsce")}</button>
          </div>
        {/each}
      </div>
    {/if}
  </div>

  {#if selected}
    <aside class="card side">
      {#if layout.narrow}<BackBar label={t("Magazyn")} onback={() => (selectedPath = null)} />{/if}
      <StorageDetail
        place={selected}
        places={all}
        {regionTitle}
        autofocus={focusNew}
        {expanded}
        ontoggleexpand={() => (expanded = !expanded)}
        onopen={open}
        onsave={save}
        onremove={() => remove(selected.path, selected.id)}
        onclose={() => (selectedPath = null)}
      />
    </aside>
  {/if}
</div>

{#if scanning}
  <CodeScanner
    onclose={() => (scanning = false)}
    onpick={(m) => {
      scanning = false;
      openMatch(m);
    }}
  />
{/if}

<style>
  .storage {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 16px;
    align-items: start;
  }

  .storage.with-detail {
    grid-template-columns: minmax(0, 1fr) 360px;
  }

  .storage.expanded {
    grid-template-columns: minmax(0, 1fr);
  }

  .storage.expanded .main-col {
    display: none;
  }

  @media (max-width: 1080px) {
    .storage.with-detail {
      grid-template-columns: minmax(0, 1fr);
    }

    .storage.with-detail .main-col {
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
    flex-wrap: wrap;
    align-items: center;
    gap: 12px;
  }

  .toolbar .new {
    margin-left: auto;
  }

  .code-search {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    flex: 0 1 260px;
    padding: 5px 9px;
    border: 1px solid var(--line-strong);
    border-radius: 8px;
    background: var(--surface);
    color: var(--faint);
  }

  .code-search:focus-within {
    border-color: var(--accent);
    box-shadow: 0 0 0 3px var(--accent-soft);
  }

  .code-search input {
    flex: 1;
    min-width: 0;
    border: none;
    background: none;
    color: var(--text);
    font-family: var(--mono, ui-monospace, monospace);
    letter-spacing: 0.06em;
    text-transform: uppercase;
  }

  .code-search input::placeholder {
    font-family: inherit;
    letter-spacing: normal;
    text-transform: none;
  }

  .code-search input:focus {
    outline: none;
  }

  .scan {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    padding: 6px 10px;
  }

  .clear {
    display: inline-flex;
    padding: 2px;
    border: none;
    border-radius: 4px;
    background: none;
    color: var(--faint);
  }

  .list {
    display: flex;
    flex-direction: column;
    padding: 4px;
  }

  .list-head {
    padding: 6px 10px 4px;
  }

  .row {
    display: flex;
    align-items: center;
    gap: 10px;
    width: 100%;
    padding: 7px 10px;
    border: 1px solid transparent;
    border-radius: 7px;
    background: none;
    color: var(--text);
    text-align: left;
    cursor: pointer;
  }

  .row:hover {
    background: var(--surface-sunken);
  }

  .row.selected {
    border-color: var(--metal-border);
    background: var(--metal);
    box-shadow: var(--metal-highlight);
  }

  .row.other {
    opacity: 0.6;
  }

  .indent {
    flex-shrink: 0;
    width: calc(var(--depth, 0) * 22px);
  }

  .code {
    flex-shrink: 0;
    min-width: 4.6ch;
    padding: 2px 6px;
    border: 1.5px solid var(--line-strong);
    border-radius: 5px;
    background: var(--surface);
    font-family: var(--mono, ui-monospace, monospace);
    font-size: 15px;
    font-weight: 700;
    letter-spacing: 0.1em;
    text-align: center;
  }

  .code.exact {
    border-color: var(--accent);
    color: var(--accent);
  }

  .code.dup {
    border-color: #c08a2e;
  }

  .no-photo {
    display: inline-flex;
    flex-shrink: 0;
    align-items: center;
    justify-content: center;
    width: 36px;
    height: 36px;
    border: 1px dashed var(--line);
    border-radius: 6px;
    color: var(--faint);
  }

  .name {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
  }

  .name-title {
    overflow: hidden;
    font-weight: 550;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .name-sub {
    color: var(--faint);
    font-size: 12px;
  }

  .empty-row {
    margin: 0;
    padding: 14px 10px;
  }

  .empty-state {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 10px;
    padding: 28px 16px;
    text-align: center;
  }

  .empty-state p {
    max-width: 44ch;
    margin: 0;
  }

  .side {
    position: sticky;
    top: 0;
    max-height: calc(100vh - 140px);
    overflow: auto;
  }

  .storage.expanded .side {
    max-height: none;
  }
</style>
