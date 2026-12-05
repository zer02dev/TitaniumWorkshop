<script lang="ts">
  // Edytor plików tekstowych. Zapis działa tak samo jak na tablicach:
  // sam po chwili, z kontrolą, czy plik nie zmienił się w innym miejscu.
  import { onDestroy } from "svelte";
  import { backend } from "./api";
  import Icon from "./Icon.svelte";
  import { registerEditor, saveWhole, unsaved } from "./saves.svelte";
  import { errorText, t } from "./i18n.svelte";

  let { path, stamp }: { path: string; stamp: string } = $props();

  const MAX = 2 * 1024 * 1024;
  // Komponent jest osobny dla każdej ścieżki ({#key} w FilesView).
  // svelte-ignore state_referenced_locally
  const file = path;
  const root = unsaved.root;

  let text = $state("");
  let loaded = $state(false);
  let readOnly = $state<string | null>(null);
  let error = $state<string | null>(null);
  let saving = $state(false);
  let draftId = $state<string | null>(null);

  /** Dokładna treść pliku, od której zaczęto edycję. */
  let saved = "";
  /** BOM i końce linii z pliku: zostają takie same. */
  let bom = "";
  let eol = "\n";
  let dirty = $state(false);
  let running: Promise<void> | null = null;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let needsReload = false;

  $effect(() => {
    void stamp;
    load();
  });

  // Po wyborze wersji w oknie niezapisanych zmian wczytujemy plik od nowa.
  $effect(() => {
    if (draftId && !unsaved.list.some((d) => d.id === draftId)) {
      if (running) return;
      draftId = null;
      clearTimeout(timer);
      dirty = false;
      load();
    }
  });

  const busy = () => dirty || running !== null;

  function accept(raw: string) {
    saved = raw;
    bom = raw.startsWith("﻿") ? "﻿" : "";
    const crlf = raw.split("\r\n").length - 1;
    eol = crlf > 0 && crlf >= raw.split("\n").length - 1 - crlf ? "\r\n" : "\n";
    text = raw.slice(bom.length).replace(/\r\n?/g, "\n");
  }

  async function load() {
    if (busy()) {
      needsReload = true;
      return;
    }
    needsReload = false;
    const before = saved;
    try {
      const bytes = await (await backend.readFile(file)).arrayBuffer();
      // W czasie odczytu mogła zacząć się edycja albo skończyć zapis.
      if (busy() || saved !== before) {
        needsReload = true;
        if (!busy()) load();
        return;
      }
      error = null;
      if (bytes.byteLength > MAX) {
        readOnly = t("Ten plik jest za duży, żeby edytować go tutaj (limit to 2 MB). Widać tylko jego początek.");
        text = new TextDecoder().decode(bytes.slice(0, 200_000));
      } else {
        try {
          const raw = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(bytes);
          readOnly = null;
          if (!loaded || raw !== saved) accept(raw);
        } catch {
          readOnly = t("Ten plik nie jest zapisany w UTF-8, więc można go tylko czytać.");
          const start = new Uint8Array(bytes.slice(0, 2));
          const utf16 = start[0] === 0xff && start[1] === 0xfe ? "utf-16le" : start[0] === 0xfe && start[1] === 0xff ? "utf-16be" : null;
          text = new TextDecoder(utf16 ?? "windows-1250").decode(bytes);
        }
      }
      loaded = true;
    } catch (e) {
      error = errorText(e);
    }
  }

  function flush(): Promise<void> {
    clearTimeout(timer);
    if (!running) {
      running = write().finally(() => {
        running = null;
        saving = false;
        if (dirty && !draftId) flush();
        else if (needsReload && !busy()) load();
      });
    }
    return running;
  }

  async function write() {
    // Zmiany zrobione w trakcie zapisu zapisujemy zaraz po nim.
    while (dirty) {
      const content = bom + text.replace(/\n/g, eol);
      dirty = false;
      if (content === saved && !draftId) return;
      saving = true;
      const failed = await saveWhole("text", root, file, content, saved, draftId);
      draftId = failed;
      if (failed) {
        // Zmiany zrobione w trakcie próby też muszą trafić do zachowanej wersji.
        const changed = dirty;
        dirty = true;
        if (changed) continue;
        return;
      }
      saved = content;
    }
  }

  const unregister = registerEditor(flush);
  onDestroy(() => {
    unregister();
    flush();
  });
</script>

<div class="bar small muted">
  {#if error}
    <span class="danger"><Icon name="warning" size={13} /> {error}</span>
  {:else if readOnly}
    <Icon name="warning" size={13} /> {readOnly}
  {:else if loaded}
    {draftId ? t("Nie zapisano zmian") : saving || dirty ? t("Zapisywanie…") : t("Zapisano")}
  {:else}
    {t("Wczytywanie…")}
  {/if}
</div>
<textarea
  bind:value={text}
  aria-label={t("Treść pliku")}
  readonly={!loaded || readOnly !== null}
  oninput={() => {
    dirty = true;
    clearTimeout(timer);
    timer = setTimeout(flush, 700);
  }}
></textarea>

<style>
  textarea {
    flex: 1;
    min-height: 0;
    padding: 16px 18px;
    border: none;
    outline: none;
    background: var(--surface);
    color: var(--text);
    font-family: ui-monospace, "SF Mono", Menlo, Consolas, monospace;
    font-size: 13px;
    line-height: 1.6;
    resize: none;
  }

  .danger {
    color: var(--danger);
  }
</style>
