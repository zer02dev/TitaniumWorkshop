<script lang="ts">
  // Zmiany, których nie udało się zapisać: porównanie z plikiem i wybór wersji.
  import { isConflict, type ObjectData } from "./api";
  import Icon from "./Icon.svelte";
  import { parseCanvas } from "./canvas";
  import { plural } from "./text";
  import { applyDraft, currentDrafts, discardDraft, draftAsCopy, readDisk, unsaved, type Draft } from "./saves.svelte";

  let { version, onclose }: { version: number; onclose: () => void } = $props();

  const drafts = $derived(currentDrafts());
  let selectedId = $state<string | null>(null);
  const draft = $derived(drafts.find((d) => d.id === selectedId) ?? drafts[0] ?? null);

  let disk = $state.raw<ObjectData | string | null>(null);
  let diskFor = $state("");
  let diskError = $state<string | null>(null);
  let error = $state<string | null>(null);
  let busy = $state(false);
  let copied = $state(false);
  let confirmDiscard = $state(false);

  $effect(() => {
    void draft?.id;
    error = null;
    copied = false;
    confirmDiscard = false;
  });

  $effect(() => {
    void version;
    if (draft) loadDisk(draft);
  });

  async function loadDisk(d: Draft) {
    try {
      const next = await readDisk(d);
      if (d.id !== draft?.id) return;
      disk = next;
      diskError = null;
    } catch (e) {
      if (d.id !== draft?.id) return;
      disk = null;
      diskError = String(e);
    }
    diskFor = d.id;
  }

  const FIELD_LABELS: Record<string, string> = { title: "Tytuł", status: "Status", body: "Treść" };

  const text = (v: unknown) =>
    v === null || v === undefined || v === "" ? "(puste)" : typeof v === "string" ? v.trim() : JSON.stringify(v, null, 2);

  function canvasText(source: string): string {
    try {
      const doc = parseCanvas(source);
      const head = `${doc.nodes.length} ${plural(doc.nodes.length, "element", "elementy", "elementów")}, ${doc.edges.length} ${plural(doc.edges.length, "strzałka", "strzałki", "strzałek")}`;
      const items = doc.nodes.map((n) => `- ${(n.text || n.label || n.file || n.url || "(pusta karta)").slice(0, 200)}`);
      return [head, "", ...items].join("\n");
    } catch {
      return source;
    }
  }

  /** Porównanie: po jednym wierszu na zmienianą wartość. */
  const rows = $derived.by(() => {
    if (!draft) return [];
    const ready = disk !== null && diskFor === draft.id;
    if (draft.kind === "canvas") {
      return [
        { label: "Tablica", mine: canvasText(draft.content), file: ready && typeof disk === "string" ? canvasText(disk) : null },
      ];
    }
    if (draft.kind === "text") {
      return [{ label: "Tekst", mine: draft.content, file: ready && typeof disk === "string" ? disk : null }];
    }
    const obj = ready && typeof disk === "object" ? disk : null;
    const { patch } = draft;
    const out: { label: string; mine: string; file: string | null }[] = [];
    for (const key of ["title", "status", "body"] as const) {
      if (patch[key] !== undefined) out.push({ label: FIELD_LABELS[key], mine: text(patch[key]), file: obj && text(obj[key]) });
    }
    for (const [key, value] of Object.entries(patch.fields ?? {})) {
      out.push({ label: key, mine: text(value), file: obj && text(obj.fields[key]) });
    }
    return out;
  });

  const nameOf = (d: Draft) => d.path.split("/").pop() ?? d.path;

  async function act(fn: () => Promise<void>) {
    const current = draft;
    busy = true;
    error = null;
    try {
      await fn();
    } catch (e) {
      error = isConflict(e) ? "Plik znowu się zmienił. Porównaj wersje jeszcze raz." : String(e);
      if (current) await loadDisk(current);
    } finally {
      busy = false;
    }
  }

  async function copyMine() {
    if (!draft) return;
    const mine =
      draft.kind !== "object"
        ? draft.content
        : rows.length === 1
          ? rows[0].mine
          : rows.map((r) => `${r.label}:\n${r.mine}`).join("\n\n");
    try {
      await navigator.clipboard.writeText(mine);
      copied = true;
    } catch (e) {
      error = `Nie udało się skopiować: ${e}`;
    }
  }
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && onclose()} />

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="overlay" onclick={onclose}>
  <!-- svelte-ignore a11y_interactive_supports_focus -->
  <div class="dialog" role="dialog" aria-label="Niezapisane zmiany" onclick={(e) => e.stopPropagation()}>
    <div class="head">
      <span class="title">Niezapisane zmiany</span>
      <button class="icon-btn" onclick={onclose} title="Zamknij"><Icon name="close" size={14} /></button>
    </div>

    {#if drafts.length > 1}
      <div class="tabs">
        {#each drafts as d (d.id)}
          <button class="btn" class:active={d.id === draft?.id} onclick={() => (selectedId = d.id)}>{nameOf(d)}</button>
        {/each}
      </div>
    {/if}

    {#if draft}
      <div>
        <p>
          {draft.conflict
            ? "Ten plik zmienił się w innym miejscu podczas Twojej edycji. Wybierz, którą wersję zachować."
            : "Nie udało się zapisać tej zmiany. Możesz spróbować ponownie."}
        </p>
        <p class="small muted"><code>{draft.path}</code></p>
        {#if !draft.conflict}<p class="small muted">{draft.error}</p>{/if}
      </div>

      {#if !unsaved.persisted}
        <p class="small warn">
          <Icon name="warning" size={13} /> Ta zmiana jest tylko w pamięci aplikacji. Skopiuj ją przed zamknięciem.
        </p>
      {/if}

      <div class="compare">
        {#each rows as r (r.label)}
          <div class="version">
            <span class="small muted">{r.label}: Twoja wersja</span>
            <pre>{r.mine}</pre>
          </div>
          <div class="version">
            <span class="small muted">{r.label}: w pliku</span>
            <pre class:faint={r.file === null}>{r.file ?? (diskError ? `Nie można odczytać pliku: ${diskError}` : "Wczytywanie…")}</pre>
          </div>
        {/each}
      </div>

      {#if error}<p class="small warn"><Icon name="warning" size={13} /> {error}</p>{/if}

      <div class="actions">
        <button class="btn" onclick={copyMine}><Icon name="copy" size={13} /> {copied ? "Skopiowano" : "Kopiuj moją"}</button>
        <span class="spacer"></span>
        {#if confirmDiscard}
          <span class="small">Odrzucić Twoją wersję?</span>
          <button class="btn danger" disabled={busy} onclick={() => discardDraft(draft.id)}>Odrzuć</button>
          <button class="btn" onclick={() => (confirmDiscard = false)}>Anuluj</button>
        {:else}
          <button class="btn" disabled={busy} onclick={() => (confirmDiscard = true)}>Zostaw wersję z pliku</button>
          {#if draft.kind !== "object"}
            <button class="btn" disabled={busy} onclick={() => act(() => draftAsCopy(draft))}
              >{draft.kind === "canvas" ? "Zapisz jako nową tablicę" : "Zapisz jako nowy plik"}</button
            >
          {/if}
          <button
            class="btn primary"
            disabled={busy || disk === null || diskFor !== draft.id}
            onclick={() => {
              const shown = disk;
              if (shown !== null) act(() => applyDraft(draft, shown));
            }}>{draft.conflict ? "Zapisz moją wersję" : "Zapisz ponownie"}</button
          >
        {/if}
      </div>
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
    width: 860px;
    max-width: calc(100vw - 32px);
    max-height: calc(100vh - 48px);
    padding: 16px 18px;
    border: 1px solid var(--metal-border);
    border-radius: 10px;
    background: var(--surface);
    box-shadow: 0 18px 48px rgba(20, 30, 40, 0.22), 0 2px 8px rgba(20, 30, 40, 0.1);
  }

  .head,
  .actions,
  .tabs {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .tabs,
  .actions {
    flex-wrap: wrap;
  }

  .head {
    justify-content: space-between;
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

  .tabs .active {
    border-color: var(--accent);
  }

  .compare {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
    gap: 10px;
    min-height: 0;
    overflow: auto;
  }

  .version {
    display: flex;
    flex-direction: column;
    gap: 4px;
    min-width: 0;
  }

  pre {
    flex: 1;
    margin: 0;
    padding: 10px;
    border: 1px solid var(--line-strong);
    border-radius: 6px;
    font: inherit;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  .warn {
    display: flex;
    align-items: center;
    gap: 6px;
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
