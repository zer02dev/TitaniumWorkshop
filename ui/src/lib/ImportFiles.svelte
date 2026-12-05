<script lang="ts">
  // Okno z plikami, które są jeszcze w załącznikach: wybór tych, które mają
  // trafić do modułu Pliki.
  import type { OldFile } from "./api";
  import { openLightbox, isImage } from "./files";
  import { fileKind, formatSize, KIND_ICONS } from "./fileList";
  import Icon from "./Icon.svelte";
  import { t } from "./i18n.svelte";

  let {
    files,
    initial,
    busy,
    error,
    onconfirm,
    oncancel,
  }: {
    files: OldFile[];
    /** Ścieżki zaznaczone na początku. */
    initial: string[];
    busy: boolean;
    error: string | null;
    onconfirm: (paths: string[]) => void;
    oncancel: () => void;
  } = $props();

  // svelte-ignore state_referenced_locally
  let picked = $state<string[]>(initial);
  const chosen = $derived(files.filter((f) => picked.includes(f.path)).map((f) => f.path));
  const all = $derived(files.length > 0 && chosen.length === files.length);
</script>

<div class="title">{t("Pliki dodane wcześniej")}</div>
<p class="small muted">
  {t("Te pliki są razem z załącznikami notatek. Zaznacz te, które mają być w module Pliki. Zostaną przeniesione razem z tytułem, znacznikami i zakładkami. Plik używany np. w notatce zostanie skopiowany, żeby nadal się w niej wyświetlał.")}
</p>
<label class="row all small">
  <input
    type="checkbox"
    checked={all}
    indeterminate={chosen.length > 0 && !all}
    disabled={busy}
    onchange={() => (picked = all ? [] : files.map((f) => f.path))}
  />
  {t("Zaznacz wszystkie")}
</label>
<div class="rows">
  {#each files as f (f.path)}
    <div class="row">
      <label>
        <input type="checkbox" value={f.path} bind:group={picked} disabled={busy} />
        <Icon name={KIND_ICONS[fileKind(f.path)]} size={15} />
        <span class="name" title={f.name}>{f.name}</span>
      </label>
      <span class="small faint">{f.used ? `${t("kopia")}, ` : ""}{formatSize(f.size)}</span>
      {#if isImage(f.path)}
        <button class="btn small" onclick={() => openLightbox(f.path)}>{t("Podgląd")}</button>
      {/if}
    </div>
  {/each}
</div>
{#if error}<p class="small danger" role="alert">{error}</p>{/if}
<div class="actions">
  <button class="btn" disabled={busy} onclick={oncancel}>{t("Anuluj")}</button>
  <button class="btn primary" disabled={busy || chosen.length === 0} onclick={() => onconfirm(chosen)}>
    {t("Dodaj do Plików")}{chosen.length > 0 ? ` (${chosen.length})` : ""}
  </button>
</div>

<style>
  .title {
    font-weight: 650;
  }

  p {
    margin: 0;
  }

  .rows {
    max-height: 40vh;
    overflow-y: auto;
  }

  .row {
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 32px;
  }

  .row label {
    display: flex;
    flex: 1;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }

  .all {
    border-bottom: 1px solid var(--line);
  }

  .name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .row .btn {
    padding: 2px 7px;
  }

  .danger {
    color: var(--danger);
  }

  .actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }
</style>
