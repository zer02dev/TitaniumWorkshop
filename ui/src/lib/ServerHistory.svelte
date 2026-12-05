<script lang="ts">
  // Historia vaulta na serwerze: ostatnie zmiany, wersje pliku i przywracanie.
  import { untrack } from "svelte";
  import { backend } from "./api";
  import Icon from "./Icon.svelte";
  import { settle } from "./saves.svelte";
  import { dateTime, PAGE, size, type HistoryItem, type VersionPreview } from "./server";
  import type { ServerVault } from "./sync";
  import { fold } from "./wikilink";
  import { errorText, t } from "./i18n.svelte";

  let { vaults, openVault }: { vaults: ServerVault[]; openVault: string | null } = $props();

  let chosen = $state<string | null>(null);
  const vault = $derived(
    chosen ?? vaults.find((v) => v.id === openVault)?.id ?? vaults[0]?.id ?? null,
  );

  let items = $state.raw<HistoryItem[]>([]);
  let more = $state(false);
  let query = $state("");
  let onlyDeleted = $state(false);

  /** Wybrany plik i jego wersje od najnowszej (`versions[0]` = bieżąca). */
  let path = $state<string | null>(null);
  let versions = $state.raw<HistoryItem[]>([]);
  let moreVersions = $state(false);
  let selected = $state<number | null>(null);
  let preview = $state.raw<VersionPreview | null>(null);
  let current = $state.raw<VersionPreview | null>(null);

  let loading = $state(false);
  let restoring = $state(false);
  let confirm = $state(false);
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);
  /** Odpowiedź dla poprzedniego widoku jest ignorowana. */
  let view = 0;
  let previewing = 0;

  /** Pliki, których najnowszy znany wpis to usunięcie. */
  const deleted = $derived.by(() => {
    const seen = new Set<string>();
    const out = new Set<number>();
    for (const { entry } of items) {
      if (seen.has(entry.op.path)) continue;
      seen.add(entry.op.path);
      if (!entry.op.blob) out.add(entry.version.seq);
    }
    return out;
  });
  const shown = $derived.by(() => {
    const q = fold(query.trim());
    return items.filter(
      ({ entry }) =>
        !entry.op.path.startsWith(".titanium/conflicts/") &&
        (!onlyDeleted || deleted.has(entry.version.seq)) &&
        (!q || fold(entry.op.path).includes(q)),
    );
  });
  const version = $derived(versions.find((v) => v.entry.version.seq === selected) ?? null);
  const newest = $derived(versions[0] ?? null);

  async function load(fn: (id: string, isCurrent: () => boolean) => Promise<void>) {
    const id = vault;
    if (!id) return;
    const mine = ++view;
    const isCurrent = () => mine === view;
    loading = true;
    error = null;
    try {
      await fn(id, isCurrent);
    } catch (e) {
      if (isCurrent()) error = errorText(e);
    } finally {
      if (isCurrent()) loading = false;
    }
  }

  function loadItems(older = false) {
    const before = older ? items.at(-1)?.entry.version.seq : undefined;
    return load(async (id, isCurrent) => {
      const found = await backend.server.history(id, { before });
      if (!isCurrent()) return;
      items = older ? [...items, ...found] : found;
      more = found.length === PAGE;
    });
  }

  function loadVersions(file: string, older = false) {
    const before = older ? versions.at(-1)?.entry.version.seq : undefined;
    return load(async (id, isCurrent) => {
      const found = await backend.server.history(id, { path: file, before });
      if (!isCurrent()) return;
      versions = older ? [...versions, ...found] : found;
      moreVersions = found.length === PAGE;
      if (older) return;
      // Od razu pokazujemy wersję, którą najpewniej ktoś chce przywrócić.
      const pick = found.slice(1).find((v) => v.entry.op.blob) ?? found[0];
      if (pick) await show(pick);
    });
  }

  $effect(() => {
    void vault;
    untrack(() => {
      items = [];
      more = false;
      back();
      loadItems();
    });
  });

  function openFile(file: string) {
    path = file;
    versions = [];
    selected = null;
    notice = null;
    loadVersions(file);
  }

  function back() {
    path = null;
    versions = [];
    selected = null;
    confirm = false;
    notice = null;
    error = null;
  }

  async function show(item: HistoryItem) {
    const id = vault;
    const head = newest;
    const mine = ++previewing;
    selected = item.entry.version.seq;
    preview = null;
    current = null;
    confirm = false;
    if (!id || !head) return;
    const read = (v: HistoryItem) =>
      v.entry.op.blob ? backend.server.preview(id, v.entry.op.path, v.entry.version.seq) : Promise.resolve(null);
    try {
      const [a, b] = await Promise.all([read(item), read(head)]);
      if (mine === previewing) [preview, current] = [a, b];
    } catch (e) {
      if (mine === previewing) error = errorText(e);
    }
  }

  async function restore() {
    const [id, file, seq, parent] = [vault, path, selected, newest?.entry.version];
    if (!id || !file || seq === null || !parent || restoring) return;
    restoring = true;
    confirm = false;
    error = null;
    let failure: string | null = null;
    try {
      // Otwarty edytor zapisuje się pierwszy, żeby jego zmiana nie zginęła.
      if (id === openVault) await settle();
      await backend.server.restore(id, file, seq, parent);
    } catch (e) {
      failure = errorText(e);
    }
    restoring = false;
    if (id !== vault || file !== path) return;
    // Po błędzie lista też mogła się zmienić.
    await loadVersions(file);
    if (failure) error = errorText(failure);
    else notice = t("Przywrócono wersję na serwerze. Trafi na urządzenia przy najbliższej synchronizacji.");
  }

  const show_ = (v: VersionPreview | null, item: HistoryItem | null) =>
    !item
      ? ""
      : !item.entry.op.blob
        ? t("(plik usunięty)")
        : !v
          ? t("Wczytywanie…")
          : (v.text ?? t("Podgląd niedostępny: plik jest za duży albo nie jest tekstem ({size})", { size: size(v.size) }));
</script>

<div class="row">
  {#if path}
    <button class="btn" disabled={restoring} onclick={() => (back(), loadItems())}>{t("Wróć do listy")}</button>
    <code class="path">{path}</code>
  {:else}
    {#if vaults.length > 1}
      <select class="input vault" value={vault} onchange={(e) => (chosen = e.currentTarget.value)}>
        {#each vaults as v (v.id)}<option value={v.id}>{v.name}</option>{/each}
      </select>
    {/if}
    <input class="input search" bind:value={query} placeholder={t("Szukaj pliku")} />
    <label class="row"><input type="checkbox" bind:checked={onlyDeleted} /> {t("Tylko usunięte")}</label>
  {/if}
  <span class="spacer"></span>
  <button class="btn" disabled={loading || restoring} onclick={() => (path ? loadVersions(path) : loadItems())}>{t("Odśwież")}</button>
</div>

{#if error}<p class="warn"><Icon name="warning" size={14} /> {error}</p>{/if}
{#if notice}<p class="small">{notice}</p>{/if}

{#if !vault}
  <p class="muted">{t("Na serwerze nie ma jeszcze vaultów.")}</p>
{:else if !path}
  <div class="list">
    {#each shown as item (item.entry.version.seq)}
      <button class="item" onclick={() => openFile(item.entry.op.path)}>
        <span class="path">{item.entry.op.path}</span>
        <span class="small muted">
          {item.entry.op.blob ? t("Zapisano") : t("Usunięto")}, {dateTime(item.entry.time_ms)}, {item.device_name ?? t("nieznane urządzenie")}
        </span>
      </button>
    {:else}
      <p class="muted">{loading ? t("Wczytywanie…") : t("Nie znaleziono zmian w wczytanej części historii.")}</p>
    {/each}
  </div>
  {#if more}
    <div><button class="btn" disabled={loading} onclick={() => loadItems(true)}>{t("Wczytaj starsze")}</button></div>
  {/if}
{:else}
  <div class="file">
    <div class="list versions">
      {#each versions as item, i (item.entry.version.seq)}
        <button
          class="item"
          class:active={item.entry.version.seq === selected}
          disabled={restoring}
          onclick={() => show(item)}
        >
          <span>{dateTime(item.entry.time_ms)}{i === 0 ? ` (${t("bieżąca")})` : ""}</span>
          <span class="small muted">
            {item.entry.op.blob ? size(item.entry.op.blob.size) : t("usunięto")}, {item.device_name ?? t("nieznane urządzenie")}
          </span>
        </button>
      {/each}
      {#if moreVersions && path}
        <button class="btn" disabled={loading} onclick={() => path && loadVersions(path, true)}>{t("Wczytaj starsze")}</button>
      {/if}
    </div>
    <div class="previews">
      {#if version && version !== newest}
        <span class="small muted">{t("Wybrana wersja")}</span>
        <pre>{show_(preview, version)}</pre>
      {/if}
      <span class="small muted">{t("Bieżąca wersja")}</span>
      <pre>{show_(current, newest)}</pre>
      {#if version && version !== newest && version.entry.op.blob}
        {#if confirm}
          <p class="small">
            {t("Wybrana wersja stanie się bieżącą na wszystkich urządzeniach. Obecna zostanie w historii, więc możesz do niej wrócić.")}
          </p>
          <div class="row">
            <button class="btn primary" disabled={restoring || loading} onclick={restore}>{t("Przywróć")}</button>
            <button class="btn" onclick={() => (confirm = false)}>{t("Anuluj")}</button>
          </div>
        {:else}
          <div class="row">
            <button class="btn primary" disabled={restoring || loading} onclick={() => (confirm = true)}>
              <Icon name="restore" size={13} /> {t("Przywróć tę wersję…")}
            </button>
          </div>
        {/if}
      {/if}
    </div>
  </div>
{/if}

<style>
  .row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
  }

  .spacer {
    flex: 1;
  }

  .vault {
    width: 170px;
  }

  .search {
    width: 190px;
  }

  p {
    margin: 0;
  }

  .path {
    overflow-wrap: anywhere;
  }

  .list {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .item {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 7px 10px;
    border: 1px solid transparent;
    border-radius: 7px;
    background: none;
    color: var(--text);
    text-align: left;
  }

  .item:hover {
    border-color: var(--line);
    background: var(--metal);
  }

  .item.active {
    border-color: var(--accent);
    background: var(--metal);
  }

  .file {
    display: grid;
    grid-template-columns: 210px minmax(0, 1fr);
    gap: 12px;
  }

  .previews {
    display: flex;
    flex-direction: column;
    gap: 6px;
    min-width: 0;
  }

  pre {
    max-height: 26vh;
    margin: 0;
    padding: 10px;
    overflow: auto;
    border: 1px solid var(--line-strong);
    border-radius: 6px;
    font: inherit;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  .warn {
    display: flex;
    align-items: flex-start;
    gap: 6px;
    color: var(--danger);
  }

  @media (max-width: 720px) {
    .file {
      grid-template-columns: minmax(0, 1fr);
    }
  }
</style>
