<script lang="ts">
  // Moduł Canvas w regionie: lista tablic + edytor wybranej tablicy.
  import { backend, type CanvasInfo } from "./api";
  import CanvasBoard from "./CanvasBoard.svelte";
  import Icon from "./Icon.svelte";
  import { trash } from "./saves.svelte";
  import { openMenu, type MenuEntry } from "./menu.svelte";
  import { compareText, errorText, t, tn } from "./i18n.svelte";
  import BackBar from "./BackBar.svelte";
  import { layout, onBack } from "./layout.svelte";

  let {
    project,
    region,
    version,
  }: {
    project: string;
    region: string;
    version: number;
  } = $props();

  let list = $state<CanvasInfo[]>([]);
  let loaded = $state(false);
  let error = $state<string | null>(null);
  let selectedPath = $state<string | null>(null);
  // Na telefonie lista i zawartość są osobnymi ekranami, a „wstecz” wraca do listy.
  $effect(() => {
    if (layout.narrow && selectedPath) return onBack(() => (selectedPath = null));
  });
  let renaming = $state<string | null>(null);
  let renameValue = $state("");
  let confirmDelete = $state<string | null>(null);
  let wide = $state(localStorage.getItem("canvas.wide") === "1");

  const selected = $derived(list.find((c) => c.path === selectedPath) ?? null);

  $effect(() => {
    localStorage.setItem("canvas.wide", wide ? "1" : "0");
  });

  let lastRegion = "";
  $effect(() => {
    const key = `${project}/${region}`;
    if (key !== lastRegion) {
      lastRegion = key;
      selectedPath = null;
      loaded = false;
    }
  });

  $effect(() => {
    void version;
    load(project, region);
  });

  async function load(p: string, r: string) {
    try {
      const l = await backend.listCanvases(p, r);
      if (p !== project || r !== region) return;
      list = l;
      loaded = true;
      // Na telefonie zaczynamy od listy.
      if (!selectedPath || !l.some((c) => c.path === selectedPath)) selectedPath = layout.narrow ? null : (l[0]?.path ?? null);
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
    const c = await run(() => backend.createCanvas(project, region, t("Nowa tablica")));
    if (!c) return;
    list = [...list.filter((x) => x.path !== c.path), c].sort((a, b) => compareText(a.title, b.title));
    selectedPath = c.path;
    renaming = c.path;
    renameValue = c.title;
  }

  function startRename(c: CanvasInfo) {
    renaming = c.path;
    renameValue = c.title;
  }

  const menuFor = (c: CanvasInfo): MenuEntry[] => [
    { label: t("Otwórz"), icon: "enter", run: () => (selectedPath = c.path) },
    { label: t("Zmień nazwę"), icon: "pencil", run: () => startRename(c) },
    "separator",
    {
      label: t("Przenieś do kosza"),
      icon: "trash",
      danger: true,
      confirm: t("Przenieść tablicę „{title}” do kosza?", { title: c.title }),
      confirmLabel: t("Przenieś"),
      run: () => remove(c),
    },
  ];

  async function rename(c: CanvasInfo) {
    const title = renameValue.trim();
    renaming = null;
    if (!title || title === c.title) return;
    const next = await run(() => backend.renameCanvas(c.path, title));
    if (!next) return;
    list = list.map((x) => (x.path === c.path ? next : x)).sort((a, b) => compareText(a.title, b.title));
    if (selectedPath === c.path) selectedPath = next.path;
  }

  async function remove(c: CanvasInfo) {
    confirmDelete = null;
    if (!(await run(() => trash(c.path).then(() => true)))) return;
    list = list.filter((x) => x.path !== c.path);
    if (selectedPath === c.path) selectedPath = list[0]?.path ?? null;
  }
</script>

<div class="canvas-module" class:wide class:m-open={layout.narrow && selected}>
  {#if !wide}
    <aside class="card list">
      <div class="list-head">
        <span class="lh-title">{t("Tablice")}</span>
        <button class="btn primary add" title={t("Nowa tablica")} onclick={create}><Icon name="plus" size={14} /></button>
      </div>
      <div class="items">
        {#each list as c (c.path)}
          <div class="item" class:active={c.path === selectedPath}>
            {#if renaming === c.path}
              <!-- svelte-ignore a11y_autofocus -->
              <input
                class="input"
                bind:value={renameValue}
                autofocus
                onblur={() => rename(c)}
                onkeydown={(e) => {
                  if (e.key === "Enter") (e.currentTarget as HTMLInputElement).blur();
                  if (e.key === "Escape") renaming = null;
                }}
              />
            {:else if confirmDelete === c.path}
              <span class="confirm small">
                {t("Usunąć „{title}”?", { title: c.title })}
                <span class="cb">
                  <button class="btn danger" onclick={() => remove(c)}>{t("Usuń")}</button>
                  <button class="btn" onclick={() => (confirmDelete = null)}>{t("Anuluj")}</button>
                </span>
              </span>
            {:else}
              <button
                class="item-btn"
                onclick={() => (selectedPath = c.path)}
                ondblclick={() => startRename(c)}
                oncontextmenu={(e) => openMenu(e, menuFor(c))}
                title={t("Kliknij dwukrotnie, żeby zmienić nazwę")}
              >
                <span class="i-title">{c.title}</span>
                <span class="i-meta small faint">{tn(c.nodes, "{n} element|{n} elementy|{n} elementów")}</span>
              </button>
              <span class="i-actions">
                <button class="icon-btn" title={t("Zmień nazwę")} onclick={() => startRename(c)}>
                  <Icon name="pencil" size={12} />
                </button>
                <button class="icon-btn" title={t("Usuń")} onclick={() => (confirmDelete = c.path)}><Icon name="trash" size={12} /></button>
              </span>
            {/if}
          </div>
        {:else}
          {#if loaded}<p class="small muted empty">{t("Brak tablic w tym regionie.")}</p>{/if}
        {/each}
      </div>
      <p class="small faint foot">{t("Format JSON Canvas: tablice otworzysz też w Obsidianie.")}</p>
    </aside>
  {/if}

  <section class="board-area">
    {#if error}<div class="alert small"><Icon name="warning" size={14} /> {error}</div>{/if}
    {#if selected}
      {#if layout.narrow}<BackBar label={t("Canvas")} onback={() => (selectedPath = null)} />{/if}
      <div class="board-head">
        <span class="b-title">{selected.title}</span>
        {#if !layout.narrow}
          <button class="icon-btn" title={wide ? t("Pokaż listę tablic") : t("Tablica na całą szerokość")} onclick={() => (wide = !wide)}>
            <Icon name={wide ? "collapse" : "expand"} size={14} />
          </button>
        {/if}
      </div>
      <div class="board-box">
        {#key selected.path}
          <CanvasBoard path={selected.path} {project} {region} {version} />
        {/key}
      </div>
    {:else if loaded}
      <div class="card placeholder muted">
        <span class="metal-badge"><Icon name="panel" size={16} /></span>
        <div>
          <div class="ph-title">{t("Brak tablic")}</div>
          <div class="small">{t("Moodboard, schemat elektryki, plan prac: karty, zdjęcia i strzałki na jednej tablicy.")}</div>
        </div>
        <button class="btn primary" onclick={create}><Icon name="plus" size={14} /> {t("Nowa tablica")}</button>
      </div>
    {/if}
  </section>
</div>

<style>
  .canvas-module {
    display: grid;
    grid-template-columns: 230px minmax(0, 1fr);
    gap: 14px;
    /* Okno minus pasek górny (52), odstępy obszaru (20 + 32) i pasek modułów (40 + 16). */
    height: calc(100vh - 160px);
    min-height: 420px;
  }

  .canvas-module.wide {
    grid-template-columns: minmax(0, 1fr);
  }

  .list {
    display: flex;
    flex-direction: column;
    min-height: 0;
    overflow: hidden;
  }

  .list-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 8px 8px 8px 12px;
    border-bottom: 1px solid var(--line);
    background: var(--metal);
    box-shadow: var(--metal-highlight);
  }

  .lh-title {
    font-size: 12.5px;
    font-weight: 650;
    color: var(--metal-ink);
  }

  .add {
    padding: 4px 8px;
  }

  .items {
    flex: 1;
    overflow-y: auto;
    padding: 6px;
  }

  .item {
    position: relative;
    display: flex;
    align-items: center;
    border-radius: 7px;
  }

  .item:hover {
    background: var(--surface-sunken);
  }

  .item.active {
    background: var(--accent-soft);
  }

  .item .input {
    margin: 4px;
  }

  .item-btn {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    padding: 7px 9px;
    border: none;
    background: none;
    text-align: left;
  }

  .i-title {
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .i-actions {
    display: flex;
    gap: 1px;
    padding-right: 4px;
    opacity: 0;
  }

  .item:hover .i-actions {
    opacity: 1;
  }

  .icon-btn {
    display: inline-flex;
    padding: 4px;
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

  .confirm {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 8px;
    color: var(--danger);
  }

  .cb {
    display: flex;
    gap: 6px;
  }

  .cb .btn {
    padding: 3px 9px;
    font-size: 12px;
  }

  .empty {
    padding: 8px;
  }

  .foot {
    margin: 0;
    padding: 8px 12px;
    border-top: 1px solid var(--line);
  }

  .board-area {
    display: flex;
    flex-direction: column;
    gap: 8px;
    min-width: 0;
    min-height: 0;
  }

  .board-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }

  .b-title {
    font-size: 15px;
    font-weight: 650;
  }

  .board-box {
    flex: 1;
    min-height: 0;
  }

  .placeholder {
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

  /* Telefon: najpierw lista, po wyborze sama zawartość (z paskiem „wstecz”). */
  @media (max-width: 720px) {
    .canvas-module {
      grid-template-columns: minmax(0, 1fr) !important;
      height: auto;
      min-height: calc(100vh - 190px);
    }

    .canvas-module.m-open .list,
    .canvas-module:not(.m-open) .board-area {
      display: none;
    }
  }
</style>
