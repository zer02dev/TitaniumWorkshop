<script lang="ts">
  // Konflikty synchronizacji: porównanie wersji i wybór, co zostaje.
  import { untrack } from "svelte";
  import { backend } from "./api";
  import Icon from "./Icon.svelte";
  import { settle } from "./saves.svelte";
  import type { Conflict, ConflictChoice, ConflictDetails, ConflictVersion } from "./sync";

  let {
    root,
    conflicts,
    version,
    onchange,
    onclose,
  }: {
    root: string;
    conflicts: Conflict[];
    version: number;
    onchange: () => Promise<void>;
    onclose: () => void;
  } = $props();

  let selectedId = $state<string | null>(null);
  const selected = $derived(conflicts.find((c) => c.id === selectedId) ?? conflicts[0] ?? null);
  const currentId = $derived(selected?.id ?? null);

  let details = $state.raw<ConflictDetails | null>(null);
  let loadError = $state<string | null>(null);
  let error = $state<string | null>(null);
  let busy = $state(false);
  let otherIndex = $state(0);
  /** Ręcznie łączona treść. Póki trwa edycja, pokazane wersje się nie zmieniają. */
  let merged = $state<string | null>(null);
  let confirmDelete = $state(false);

  const other = $derived(details?.others[otherIndex] ?? details?.others[0] ?? null);
  const deletion = $derived(details?.info.kind === "deleted_here" || details?.info.kind === "deleted_there");
  const ready = $derived(!busy && details !== null && (deletion || details.others.length > 0));
  const editable = $derived(details?.current?.text ?? other?.text ?? null);

  async function load(id: string) {
    try {
      const next = await backend.sync.conflict(root, id);
      if (id !== currentId) return;
      details = next;
      loadError = null;
    } catch (e) {
      if (id !== currentId) return;
      details = null;
      loadError = String(e);
    }
  }

  $effect(() => {
    const id = currentId;
    untrack(() => {
      details = null;
      loadError = null;
      error = null;
      merged = null;
      otherIndex = 0;
      confirmDelete = false;
      if (id) load(id);
    });
  });

  $effect(() => {
    void version;
    untrack(() => {
      if (currentId && merged === null && !busy) load(currentId);
    });
  });

  async function resolve(choice: ConflictChoice) {
    const shown = details;
    if (!shown || busy) return;
    busy = true;
    error = null;
    confirmDelete = false;
    try {
      // Otwarty edytor mógł mieć nowszą treść tego pliku.
      await settle();
      await backend.sync.resolve(root, shown.id, shown.seen, choice);
      merged = null;
      await onchange();
    } catch (e) {
      error = String(e);
      // Ręcznie połączona treść zostaje, zmieniają się tylko pokazane wersje.
      await load(shown.id);
    } finally {
      busy = false;
    }
  }

  const KINDS = {
    edited: "Plik zmieniono na dwóch urządzeniach i nie udało się połączyć zmian.",
    deleted_here: "Na jednym urządzeniu plik usunięto, a na innym zmieniono. Zmieniona wersja została zachowana.",
    deleted_there: "Na jednym urządzeniu plik usunięto, a na innym zmieniono. Zmieniona wersja została zachowana.",
    unknown: "Ten konflikt zapisała nowsza wersja aplikacji.",
  };

  const nameOf = (c: Conflict) => c.info?.path.split("/").pop() ?? "Nieznany plik";
  const show = (v: ConflictVersion | null) =>
    !v
      ? "(pliku nie ma)"
      : (v.text ?? `Podgląd niedostępny: plik jest za duży albo nie jest tekstem (${Math.ceil(v.size / 1000)} kB)`);
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && merged === null && onclose()} />

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="overlay" onclick={() => merged === null && onclose()}>
  <!-- svelte-ignore a11y_interactive_supports_focus -->
  <div class="dialog" role="dialog" aria-label="Konflikty" onclick={(e) => e.stopPropagation()}>
    <div class="row">
      <span class="title">Konflikty</span>
      <span class="spacer"></span>
      <button class="icon-btn" onclick={onclose} title="Zamknij"><Icon name="close" size={14} /></button>
    </div>

    {#if conflicts.length > 1}
      <div class="row">
        {#each conflicts as c (c.id)}
          <button
            class="btn"
            class:active={c.id === currentId}
            disabled={busy || (merged !== null && c.id !== currentId)}
            title={c.info?.path}
            onclick={() => (selectedId = c.id)}>{nameOf(c)}</button
          >
        {/each}
      </div>
    {/if}

    {#if !selected}
      <p>Wszystkie konflikty są rozwiązane.</p>
    {:else if loadError}
      <p class="warn"><Icon name="warning" size={13} /> {loadError}</p>
    {:else if !details}
      <p class="muted">Wczytywanie…</p>
    {:else}
      <div>
        <p>{KINDS[details.info.kind]}</p>
        <p class="small muted"><code>{details.info.path}</code></p>
        {#if details.info.reason}<p class="small muted">Powód: {details.info.reason}</p>{/if}
      </div>

      {#if !deletion && details.others.length === 0}
        <p class="small muted">Druga wersja jeszcze się pobiera.</p>
      {/if}
      {#if details.others.length > 1}
        <div class="row">
          {#each details.others as o, i (o.file)}
            <button class="btn" class:active={o === other} onclick={() => (otherIndex = i)}>Wersja {i + 1}</button>
          {/each}
        </div>
      {/if}

      <div class="compare" class:single={!other}>
        <div class="version">
          <span class="small muted">Obecny plik</span>
          <pre class:faint={!details.current}>{show(details.current)}</pre>
        </div>
        {#if other}
          <div class="version">
            <span class="small muted">Druga wersja</span>
            <pre>{show(other)}</pre>
          </div>
        {/if}
      </div>
      {#if details.base?.text}
        <details>
          <summary class="small">Wersja sprzed zmian</summary>
          <pre class="base">{details.base.text}</pre>
        </details>
      {/if}

      {#if merged !== null}
        <label class="version">
          <span class="small muted">Połączona treść. Zastąpi obecny plik, a pola id i type muszą zostać bez zmian.</span>
          <textarea class="input" rows="10" spellcheck="false" bind:value={merged} disabled={busy}></textarea>
        </label>
      {/if}

      {#if error}<p class="warn"><Icon name="warning" size={13} /> {error}</p>{/if}

      <div class="row">
        {#if merged !== null}
          <span class="spacer"></span>
          <button class="btn" disabled={busy} onclick={() => ((merged = null), load(selected.id))}>Anuluj edycję</button>
          <button
            class="btn primary"
            disabled={!ready}
            onclick={() => merged !== null && resolve({ choice: "text", text: merged })}>Zapisz połączoną</button
          >
        {:else if confirmDelete}
          <span>{details.current ? "Usunąć ten plik? Trafi do kosza vaulta." : "Zakończyć konflikt bez przywracania pliku?"}</span>
          <button class="btn danger" disabled={!ready} onclick={() => resolve({ choice: "delete" })}>Usuń</button>
          <button class="btn" onclick={() => (confirmDelete = false)}>Anuluj</button>
        {:else}
          {#if deletion}
            <button class="btn" disabled={!ready} onclick={() => (confirmDelete = true)}>Usuń plik…</button>
          {/if}
          <span class="spacer"></span>
          {#if editable !== null && other}
            <button class="btn" disabled={!ready} onclick={() => (merged = editable)}>Połącz ręcznie…</button>
          {/if}
          {#if details.can_keep_both}
            <button class="btn" disabled={!ready} onclick={() => resolve({ choice: "keep_both" })}>Zachowaj obie</button>
          {/if}
          {#if other}
            <button class="btn" disabled={!ready} onclick={() => resolve({ choice: "other", file: other.file })}>
              Użyj drugiej wersji
            </button>
          {/if}
          {#if details.current}
            <button class="btn primary" disabled={!ready} onclick={() => resolve({ choice: "current" })}>
              Zostaw obecny plik
            </button>
          {/if}
        {/if}
      </div>
      <p class="small faint">Niewybrane wersje trafią do kosza vaulta. Decyzja zsynchronizuje się z innymi urządzeniami.</p>
    {/if}
  </div>
</div>

<style>
  .overlay {
    position: fixed;
    inset: 0;
    z-index: 90;
    display: flex;
    align-items: center;
    justify-content: center;
    background: rgba(30, 37, 43, 0.28);
  }

  .dialog {
    display: flex;
    flex-direction: column;
    gap: 12px;
    width: 900px;
    max-width: calc(100vw - 32px);
    max-height: calc(100vh - 48px);
    padding: 16px 18px;
    overflow: auto;
    border: 1px solid var(--metal-border);
    border-radius: 10px;
    background: var(--surface);
    box-shadow: 0 18px 48px rgba(20, 30, 40, 0.22), 0 2px 8px rgba(20, 30, 40, 0.1);
  }

  .row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
  }

  .title {
    font-size: 15px;
    font-weight: 650;
  }

  .spacer {
    flex: 1;
  }

  p {
    margin: 0 0 4px;
  }

  .active {
    border-color: var(--accent);
  }

  .compare {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
    gap: 10px;
  }

  .compare.single {
    grid-template-columns: minmax(0, 1fr);
  }

  .version {
    display: flex;
    flex-direction: column;
    gap: 4px;
    min-width: 0;
  }

  pre {
    flex: 1;
    max-height: 38vh;
    margin: 0;
    padding: 10px;
    overflow: auto;
    border: 1px solid var(--line-strong);
    border-radius: 6px;
    font: inherit;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  .base {
    margin-top: 6px;
  }

  textarea {
    font: inherit;
    resize: vertical;
  }

  summary {
    cursor: pointer;
  }

  .warn {
    display: flex;
    align-items: flex-start;
    gap: 6px;
    color: var(--danger);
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
</style>
