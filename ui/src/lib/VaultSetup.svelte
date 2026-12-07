<script lang="ts">
  // Kreator vaulta: nazwa + lokalizacja nowego vaulta albo otwarcie istniejącego folderu.
  // mode "first": cały ekran przy pierwszym uruchomieniu (brak vaulta),
  // mode "add": okno nad aplikacją (z przełącznika vaultów).
  import { onMount, tick } from "svelte";
  import { backend, isMobile, type KnownVault, type VaultSummary } from "./api";
  import Icon from "./Icon.svelte";
  import { settle } from "./saves.svelte";
  import { inICloud, joinPath, prettyPath, vaultError } from "./vaults";
  import { t } from "./i18n.svelte";

  let {
    mode,
    known = [],
    notice = null,
    onopen,
    oncancel,
    onforget,
    onsync,
  }: {
    mode: "first" | "add";
    known?: KnownVault[];
    notice?: string | null;
    onopen: (summary: VaultSummary) => void;
    oncancel?: () => void;
    onforget?: (path: string) => void;
    /** Otwiera okno synchronizacji, np. żeby pobrać vault z serwera. */
    onsync?: () => void;
  } = $props();

  let name = $state(t("Warsztat"));
  let parent = $state<string | null>(null);
  let busy = $state(false);
  let error = $state<string | null>(null);
  let nameInput: HTMLInputElement | undefined = $state();

  const trimmed = $derived(name.trim());
  const target = $derived(parent && trimmed ? joinPath(parent, trimmed) : null);
  const canCreate = $derived(!!target && !busy);

  onMount(async () => {
    parent = await backend.defaultVaultLocation();
    await tick();
    nameInput?.select();
  });

  async function run(fn: () => Promise<VaultSummary | null>) {
    if (busy) return;
    busy = true;
    error = null;
    try {
      const summary = await fn();
      if (summary) onopen(summary);
    } catch (e) {
      error = vaultError(e);
    } finally {
      busy = false;
    }
  }

  async function chooseLocation() {
    const picked = await backend.pickFolder(t("Gdzie utworzyć vault?"));
    if (picked) parent = picked;
  }

  function create() {
    if (!canCreate || !parent) return;
    const p = parent;
    run(async () => {
      await settle();
      return backend.createVault(p, trimmed);
    });
  }

  function openExisting() {
    run(async () => {
      const picked = await backend.pickFolder(t("Wybierz folder vaulta"));
      if (!picked) return null;
      await settle();
      return backend.openVault(picked);
    });
  }

  function openKnown(v: KnownVault) {
    run(() => backend.openVault(v.path));
  }
</script>

{#snippet form()}
  <form
    class="card setup"
    onsubmit={(e) => {
      e.preventDefault();
      create();
    }}
  >
    <div class="setup-head">
      <span class="metal-badge"><Icon name="folder" size={16} /></span>
      <div>
        <div class="setup-title">{t("Nowy vault")}</div>
        <div class="small muted">{t("Folder, w którym aplikacja trzyma projekty jako zwykłe pliki Markdown.")}</div>
      </div>
    </div>

    <label class="field">
      <span class="small muted">{t("Nazwa")}</span>
      <input class="input" bind:this={nameInput} bind:value={name} placeholder={t("np. Warsztat")} maxlength="120" />
    </label>

    {#if isMobile}
      <div class="notice small">
        <Icon name="warning" size={13} />
        {t("Vault bez serwera leży tylko w prywatnej pamięci aplikacji na tym telefonie. Odinstalowanie aplikacji usunie go, a żadna kopia zapasowa go nie obejmuje. Żeby dane były bezpieczne, połącz vault z serwerem.")}
      </div>
    {:else}
      <div class="field">
        <span class="small muted">{t("Lokalizacja")}</span>
        <div class="location">
          <span class="loc-path" title={parent ?? ""}>
            {#if parent && inICloud(parent)}<Icon name="cloud" size={14} />{:else}<Icon name="folder" size={14} />{/if}
            <span class="loc-text">{parent ? prettyPath(parent) : t("Wybierz folder")}</span>
          </span>
          <button type="button" class="btn" onclick={chooseLocation} disabled={busy}>{t("Zmień…")}</button>
        </div>
        {#if parent && inICloud(parent)}
          <span class="small faint">{t("iCloud Drive: vault będzie dostępny na Twoich innych urządzeniach.")}</span>
        {/if}
      </div>
    {/if}

    {#if target && !isMobile}
      <div class="target small">
        <span class="muted">{t("Zostanie utworzony folder")}</span>
        <code title={target}>{prettyPath(target)}</code>
      </div>
    {/if}

    {#if error}
      <div class="error small"><Icon name="warning" size={13} /> {error}</div>
    {/if}

    <div class="actions">
      {#if !isMobile}
        <button type="button" class="btn ghost" onclick={openExisting} disabled={busy}>
          <Icon name="folder" size={14} /> {t("Otwórz istniejący vault…")}
        </button>
      {/if}
      <span class="spacer"></span>
      {#if oncancel}
        <button type="button" class="btn" onclick={oncancel}>{t("Anuluj")}</button>
      {/if}
      <button type="submit" class="btn primary" disabled={!canCreate}>{t("Utwórz vault")}</button>
    </div>
  </form>
{/snippet}

{#if mode === "first"}
  <div class="first">
    <div class="hero">
      <img class="logo" src="/logo.svg" alt="" width="56" height="56" />
      <h1>{t("Witaj w TitaniumWorkshop")}</h1>
      <p class="lead muted">
        {isMobile
          ? t("Pobierz vault ze swojego serwera albo utwórz nowy na tym telefonie.")
          : t("Zacznij od vaulta: to folder na Twoim dysku. Możesz go otworzyć w Obsidianie, zsynchronizować przez iCloud i dać dostęp swojemu AI.")}
      </p>
    </div>

    {#if notice}
      <div class="notice small"><Icon name="warning" size={13} /> {notice}</div>
    {/if}

    {#if isMobile}
      <p class="small muted">
        {t("Zanim zaczniesz, zaktualizuj w Sklepie Play aplikację Android System WebView. Od niej zależy, jak działa i wygląda TitaniumWorkshop.")}
      </p>
    {/if}

    {@render form()}

    {#if onsync}
      <button class="btn" onclick={onsync}><Icon name="sync" size={14} /> {t("Pobierz vault ze swojego serwera…")}</button>
    {/if}

    {#if known.length > 0}
      <div class="card known">
        <div class="card-header">{t("Twoje vaulty")}</div>
        {#each known as v (v.path)}
          <div class="known-row">
            <button class="known-open" disabled={!v.available || busy} onclick={() => openKnown(v)}>
              <Icon name={inICloud(v.path) ? "cloud" : "folder"} size={14} />
              <span class="known-name">{v.name}</span>
              <span class="known-path small faint" title={v.path}>
                {v.available ? (isMobile ? "" : prettyPath(v.path)) : t("Folder niedostępny")}
              </span>
            </button>
            {#if onforget}
              <button class="icon-btn" title={t("Usuń z listy (pliki zostają)")} onclick={() => onforget?.(v.path)}>
                <Icon name="close" size={13} />
              </button>
            {/if}
          </div>
        {/each}
      </div>
    {/if}
  </div>
{:else}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="overlay" onclick={() => !busy && oncancel?.()} onkeydown={(e) => e.key === "Escape" && oncancel?.()}>
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div class="modal" onclick={(e) => e.stopPropagation()}>
      {@render form()}
    </div>
  </div>
{/if}

<style>
  .first {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 18px;
    width: 100%;
    max-width: 560px;
    margin: 0 auto;
    padding: 9vh 16px 32px;
  }

  .hero {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 10px;
    text-align: center;
  }

  .logo {
    filter: drop-shadow(0 6px 14px rgba(20, 30, 40, 0.16));
  }

  h1 {
    margin: 4px 0 0;
    font-size: 24px;
    font-weight: 700;
    letter-spacing: -0.01em;
  }

  .lead {
    max-width: 480px;
    margin: 0;
    font-size: 14.5px;
    line-height: 1.55;
  }

  .setup {
    display: flex;
    flex-direction: column;
    gap: 14px;
    width: 100%;
    padding: 18px 20px;
  }

  .setup-head {
    display: flex;
    align-items: center;
    gap: 12px;
  }

  .setup-title {
    font-size: 15px;
    font-weight: 650;
  }

  .field {
    display: flex;
    flex-direction: column;
    gap: 5px;
  }

  .location {
    display: flex;
    gap: 8px;
  }

  .loc-path {
    display: flex;
    flex: 1;
    align-items: center;
    gap: 7px;
    min-width: 0;
    padding: 6px 10px;
    border: 1px solid var(--line-strong);
    border-radius: 7px;
    background: var(--metal);
    color: var(--muted);
  }

  .loc-text {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--text);
  }

  .target {
    display: flex;
    flex-direction: column;
    gap: 3px;
  }

  .target code {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .error,
  .notice {
    display: flex;
    align-items: flex-start;
    gap: 6px;
    color: var(--danger);
  }

  .notice {
    width: 100%;
    padding: 8px 12px;
    border: 1px solid var(--line-strong);
    border-radius: 8px;
    background: var(--surface);
  }

  .actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    padding-top: 2px;
  }

  .spacer {
    flex: 1;
  }

  .ghost {
    border-color: transparent;
    background: none;
    box-shadow: none;
    color: var(--muted);
  }

  .ghost:hover:not(:disabled) {
    color: var(--text);
  }

  .known {
    width: 100%;
    padding-bottom: 6px;
  }

  .known-row {
    display: flex;
    align-items: center;
    gap: 4px;
    padding: 0 8px;
  }

  .known-open {
    display: flex;
    flex: 1;
    align-items: center;
    gap: 8px;
    min-width: 0;
    padding: 7px 8px;
    border: 1px solid transparent;
    border-radius: 7px;
    background: none;
    color: var(--text);
    text-align: left;
  }

  .known-open:hover:not(:disabled) {
    border-color: var(--line);
    background: var(--metal);
  }

  .known-open:disabled {
    opacity: 0.55;
  }

  .known-name {
    font-weight: 600;
  }

  .known-path {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .icon-btn {
    display: inline-flex;
    padding: 4px;
    border: 1px solid transparent;
    border-radius: 6px;
    background: none;
    color: var(--muted);
  }

  .icon-btn:hover {
    border-color: var(--line-strong);
    color: var(--text);
  }

  .overlay {
    position: fixed;
    inset: 0;
    z-index: 80;
    display: flex;
    align-items: flex-start;
    justify-content: center;
    padding-top: 12vh;
    background: rgba(30, 37, 43, 0.28);
  }

  .modal {
    width: 520px;
    max-width: calc(100vw - 32px);
  }

  .modal .setup {
    box-shadow: 0 18px 48px rgba(20, 30, 40, 0.22), 0 2px 8px rgba(20, 30, 40, 0.1);
  }
</style>
