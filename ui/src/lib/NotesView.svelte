<script lang="ts">
  import { tick, untrack } from "svelte";
  import { backend, type ObjectBase, type ObjectData, type ObjectPatch } from "./api";
  import Backlinks from "./Backlinks.svelte";
  import Icon from "./Icon.svelte";
  import { objectMenu, openMenu } from "./menu.svelte";
  import { createEdit, saveObject, trash } from "./saves.svelte";
  import RichText from "./RichText.svelte";
  import { follow, replaceSaved, upsert } from "./text";
  import { fold } from "./wikilink";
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
    /** Prośba o otwarcie konkretnej notatki (np. po kliknięciu linku). */
    focus?: { path: string; n: number } | null;
  } = $props();

  let notes = $state<ObjectData[]>([]);
  let loaded = $state(false);
  let error = $state<string | null>(null);
  let query = $state("");
  let selectedPath = $state<string | null>(null);
  // Na telefonie lista i zawartość są osobnymi ekranami, a „wstecz” wraca do listy.
  $effect(() => {
    if (layout.narrow && selectedPath) return onBack(() => (selectedPath = null));
  });
  let title = $state("");
  let confirmDelete = $state(false);
  let titleInput: HTMLInputElement | undefined = $state();
  let pendingFocus: string | null = null;

  // Podczas edycji zmiany z dysku czekają (zob. createEdit).
  const edit = createEdit(() => notes.find((n) => n.path === selectedPath) ?? null, save);
  const selected = $derived(edit.current);
  const updated = (n: ObjectData) => (typeof n.fields.updated === "string" ? n.fields.updated : "");
  const visible = $derived(
    [...notes]
      .filter((n) => !query.trim() || fold(`${n.title} ${n.body}`).includes(fold(query.trim())))
      .sort((a, b) => updated(b).localeCompare(updated(a)) || compareText(a.title, b.title)),
  );

  // Zmiana regionu: czyścimy wybór.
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

  // Tytuł w polu = tytuł wybranej notatki (po zmianie notatki lub zapisie).
  let syncedTitle = "";
  $effect(() => {
    const key = selected ? `${selected.id}:${selected.title}` : "";
    if (key !== syncedTitle) {
      syncedTitle = key;
      title = selected?.title ?? "";
      confirmDelete = false;
    }
  });

  function applyFocus() {
    if (pendingFocus && notes.some((n) => n.path === pendingFocus)) {
      selectedPath = pendingFocus;
      pendingFocus = null;
    }
  }

  async function load(p: string, r: string) {
    try {
      const list = await backend.list(p, r, "note");
      if (p !== project || r !== region) return;
      selectedPath = follow(notes, list, selectedPath);
      notes = list;
      loaded = true;
      applyFocus();
      // Na telefonie zaczynamy od listy.
      if (!selectedPath && list.length > 0 && !pendingFocus && !layout.narrow) {
        selectedPath = [...list].sort((a, b) => updated(b).localeCompare(updated(a)))[0].path;
      }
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
    const n = await run(() => backend.create(project, region, "note", t("Nowa notatka")));
    if (!n) return;
    notes = upsert(notes, n);
    query = "";
    selectedPath = n.path;
    await tick();
    titleInput?.focus();
    titleInput?.select();
  }

  async function save(path: string, patch: ObjectPatch, base: ObjectBase) {
    const n = await saveObject(path, patch, base);
    if (!n) return;
    const next = replaceSaved(notes, path, n);
    selectedPath = follow(notes, next, selectedPath);
    notes = next;
  }

  async function remove(path: string, id: string) {
    // Po błędzie obiekt nadal istnieje, więc zostaje na liście.
    if (!(await run(() => trash(path, id).then(() => true)))) return;
    notes = notes.filter((x) => x.id !== id);
    if (selectedPath === path) selectedPath = null;
  }

  /** Notatka, której tytuł jest edytowany. */
  let titled: ObjectData | null = null;

  function saveTitle() {
    const t = title.trim();
    if (!selected) {
      // Notatka zniknęła w trakcie pisania (np. inny region albo usunięcie z zewnątrz).
      if (titled && t && t !== titled.title) save(titled.path, { title: t }, { id: titled.id, title: titled.title });
      titled = null;
      return;
    }
    if (!t) {
      title = selected.title;
      return;
    }
    if (t !== selected.title) edit.save({ title: t });
  }

  /** Krótki podgląd treści bez znaczników Markdown. */
  function snippet(body: string): string {
    return body
      .replace(/\[\[([^\]|]+)\|([^\]]+)\]\]/g, "$2")
      .replace(/\[\[([^\]]+)\]\]/g, "$1")
      .replace(/\[![\w-]+\][+-]?/g, "")
      .replace(/^\s*\|?[-:| ]+\|?\s*$/gm, "")
      .replace(/[#>*_`|]/g, " ")
      .replace(/^\s*[-+]\s+(\[[ xX]\]\s*)?/gm, "")
      .replace(/\s+/g, " ")
      .trim()
      .slice(0, 110);
  }

  function shortDate(iso: string): string {
    if (!iso) return "";
    const [y, m, d] = iso.slice(0, 10).split("-");
    return `${d}.${m}.${y}`;
  }
</script>

<div class="notes" class:m-open={layout.narrow && selected}>
  <aside class="card list">
    <div class="list-head">
      <div class="search">
        <Icon name="search" size={13} />
        <input bind:value={query} placeholder={t("Szukaj w notatkach")} />
      </div>
      <button class="btn primary add" title={t("Nowa notatka")} onclick={create}>
        <Icon name="plus" size={14} />
      </button>
    </div>
    <div class="list-count small muted">
      <span class="num">{visible.length}</span>
      {tn(visible.length, "notatka|notatki|notatek")}
    </div>
    <div class="items">
      {#each visible as n (n.path)}
        <button
          class="item"
          class:active={n.path === selectedPath}
          onclick={() => (selectedPath = n.path)}
          oncontextmenu={(e) =>
            openMenu(e, objectMenu(n, { open: () => (selectedPath = n.path), remove: () => remove(n.path, n.id) }))}
        >
          <span class="item-top">
            <span class="item-title">{n.title}</span>
            <span class="item-date num">{shortDate(updated(n))}</span>
          </span>
          {#if snippet(n.body)}
            <span class="item-snippet">{snippet(n.body)}</span>
          {/if}
        </button>
      {:else}
        {#if loaded}
          <p class="empty small muted">
            {query ? t("Nic nie pasuje do wyszukiwania.") : t("Brak notatek w tym regionie.")}
          </p>
        {/if}
      {/each}
    </div>
  </aside>

  <section class="card page">
    {#if error}
      <div class="alert small"><Icon name="warning" size={14} /> {error}</div>
    {/if}
    {#if selected}
      {#if layout.narrow}<BackBar label={t("Notatki")} onback={() => (selectedPath = null)} />{/if}
      <!-- Znika razem z notatką, więc pole tytułu zdąży zapisać zmianę (zob. createEdit). -->
      <div class="form" use:edit.track>
        <div class="page-head">
          <span class="tag">{t("Notatka")}</span>
          <span class="page-meta small faint">
            {#if updated(selected)}{t("Zmieniona {date}", { date: shortDate(updated(selected)) })} ·{/if}
            <code title={selected.path}>{selected.path}</code>
          </span>
          {#if confirmDelete}
            <span class="confirm">
              <button class="btn danger" onclick={() => remove(selected.path, selected.id)}>{t("Usuń")}</button>
              <button class="btn" onclick={() => (confirmDelete = false)}>{t("Anuluj")}</button>
            </span>
          {:else}
            <button class="icon-btn" title={t("Przenieś do kosza")} onclick={() => (confirmDelete = true)}>
              <Icon name="trash" size={15} />
            </button>
          {/if}
        </div>

        <input
          class="title"
          bind:this={titleInput}
          bind:value={title}
          onfocus={() => (titled = selected)}
          onblur={saveTitle}
          onkeydown={(e) => {
            if (e.key === "Enter") (e.currentTarget as HTMLInputElement).blur();
            if (e.key === "Escape") {
              title = selected.title;
              (e.currentTarget as HTMLInputElement).blur();
            }
          }}
        />

        <div class="editor">
          {#key selected.id}
            <RichText
              path={selected.path}
              id={selected.id}
              source={selected.body}
              placeholder={t("Pisz… wpisz [[ żeby podlinkować zadanie, część albo inną notatkę")}
              onsave={edit.saveBody}
            />
          {/key}
        </div>

        <div class="page-foot">
          <Backlinks slug={selected.slug} />
        </div>
      </div>
    {:else}
      <div class="placeholder muted">
        <span class="metal-badge"><Icon name="note" size={16} /></span>
        {#if loaded && notes.length === 0}
          <div>
            <div class="ph-title">{t("Brak notatek")}</div>
            <div class="small">{t("Zapisuj tu pomiary, ustalenia i wiedzę o tym regionie.")}</div>
          </div>
          <button class="btn primary" onclick={create}><Icon name="plus" size={14} /> {t("Nowa notatka")}</button>
        {:else}
          <div class="small">{t("Wybierz notatkę z listy.")}</div>
        {/if}
      </div>
    {/if}
  </section>
</div>

<style>
  .notes {
    display: grid;
    grid-template-columns: 270px minmax(0, 1fr);
    gap: 14px;
    height: calc(100vh - 52px - 40px - 60px);
    min-height: 460px;
  }

  /* Lista */

  .list {
    display: flex;
    flex-direction: column;
    min-height: 0;
    overflow: hidden;
  }

  .list-head {
    display: flex;
    gap: 6px;
    padding: 8px;
    border-bottom: 1px solid var(--line);
    background: var(--metal);
    box-shadow: var(--metal-highlight);
  }

  .search {
    flex: 1;
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 0 8px;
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
    padding: 5px 0;
    border: none;
    background: none;
    color: var(--text);
  }

  .search input:focus {
    outline: none;
  }

  .add {
    padding: 5px 8px;
  }

  .list-count {
    padding: 6px 12px 4px;
  }

  .items {
    flex: 1;
    overflow-y: auto;
    padding: 0 6px 6px;
  }

  .item {
    display: flex;
    flex-direction: column;
    gap: 3px;
    width: 100%;
    padding: 8px 9px;
    border: 1px solid transparent;
    border-radius: 7px;
    background: none;
    text-align: left;
  }

  .item:hover {
    background: var(--surface-sunken);
  }

  .item.active {
    background: var(--accent-soft);
    border-color: #cdd8e6;
  }

  .item-top {
    display: flex;
    align-items: baseline;
    gap: 8px;
  }

  .item-title {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-weight: 600;
  }

  .item-date {
    font-size: 11px;
    color: var(--faint);
  }

  .item-snippet {
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
    font-size: 12px;
    color: var(--muted);
  }

  .empty {
    margin: 0;
    padding: 10px 8px;
  }

  /* Strona notatki */

  .page {
    display: flex;
    flex-direction: column;
    gap: 12px;
    min-height: 0;
    padding: 16px 24px 14px;
  }

  .form {
    display: contents;
  }

  .page-head {
    display: flex;
    align-items: center;
    gap: 10px;
  }

  .page-meta {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .page-meta code {
    font-size: 11px;
  }

  .confirm {
    display: flex;
    gap: 6px;
  }

  .icon-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 26px;
    height: 26px;
    border: 1px solid transparent;
    border-radius: 6px;
    background: none;
    color: var(--muted);
  }

  .icon-btn:hover {
    border-color: var(--line-strong);
    background: var(--surface-sunken);
    color: var(--text);
  }

  .title {
    width: 100%;
    padding: 2px 6px;
    margin: 0 -6px;
    border: 1px solid transparent;
    border-radius: 6px;
    background: none;
    font-size: 22px;
    font-weight: 650;
  }

  .title:hover {
    border-color: var(--line);
  }

  .title:focus {
    outline: none;
    border-color: var(--accent);
    box-shadow: 0 0 0 3px var(--accent-soft);
  }

  .editor {
    flex: 1;
    display: flex;
    min-height: 0;
  }

  .page-foot {
    padding-top: 10px;
    border-top: 1px solid var(--line);
  }

  .placeholder {
    display: flex;
    align-items: center;
    gap: 14px;
    margin: auto;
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
    .page {
      padding: 0 14px 14px;
    }

    .notes {
      grid-template-columns: minmax(0, 1fr) !important;
      height: auto;
      min-height: calc(100vh - 190px);
    }

    .notes.m-open .list,
    .notes:not(.m-open) .page {
      display: none;
    }
  }
</style>
