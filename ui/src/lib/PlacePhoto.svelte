<script lang="ts">
  // Zdjęcie główne miejsca w magazynie (pole `photo`): podgląd, dodanie, zmiana, usunięcie.
  // Plik trafia do `files/` regionu miejsca, tak jak zdjęcia wklejane do treści.
  import { backend, isMobile } from "./api";
  import Icon from "./Icon.svelte";
  import { PREVIEW, fileName, forgetFile, openLightbox, smallUrl } from "./files";
  import { errorText, t } from "./i18n.svelte";

  let {
    path,
    project,
    region,
    onchange,
  }: {
    /** Obecne zdjęcie (ścieżka względem vaulta) albo null. */
    path: string | null;
    project: string;
    region: string;
    /** Nowa ścieżka zdjęcia; null usuwa je z miejsca (plik zostaje w `files/`). */
    onchange: (path: string | null) => void;
  } = $props();

  let src = $state<string | null>(null);
  let failed = $state(false);
  let busy = $state(false);
  let error = $state<string | null>(null);
  let over = $state(false);
  let input: HTMLInputElement | undefined = $state();
  let camera: HTMLInputElement | undefined = $state();

  $effect(() => {
    const p = path;
    src = null;
    failed = false;
    if (!p) return;
    smallUrl(p, PREVIEW).then(
      (url) => {
        if (p === path) src = url;
      },
      () => {
        if (p === path) failed = true;
      },
    );
  });

  async function upload(file: File | undefined) {
    if (!file) return;
    if (!file.type.startsWith("image/")) {
      error = t("To nie jest zdjęcie.");
      return;
    }
    busy = true;
    error = null;
    try {
      const saved = await backend.saveAttachment(project, region, file);
      forgetFile(saved);
      onchange(saved);
    } catch (e) {
      error = errorText(e);
    } finally {
      busy = false;
    }
  }

  function drop(e: DragEvent) {
    e.preventDefault();
    over = false;
    upload(e.dataTransfer?.files[0]);
  }
</script>

<input
  bind:this={input}
  type="file"
  accept="image/*"
  hidden
  onchange={(e) => {
    const el = e.currentTarget as HTMLInputElement;
    upload(el.files?.[0]);
    el.value = "";
  }}
/>
{#if isMobile}
  <input
    bind:this={camera}
    type="file"
    accept="image/*"
    capture="environment"
    hidden
    onchange={(e) => {
      const el = e.currentTarget as HTMLInputElement;
      upload(el.files?.[0]);
      el.value = "";
    }}
  />
{/if}

{#if path}
  <div
    class="photo"
    class:over
    role="group"
    aria-label={t("Zdjęcie główne")}
    ondragover={(e) => {
      e.preventDefault();
      over = true;
    }}
    ondragleave={() => (over = false)}
    ondrop={drop}
  >
    <button class="view" onclick={() => path && openLightbox(path)} title={fileName(path)}>
      {#if src}
        <img {src} alt={fileName(path)} />
      {:else if failed}
        <span class="missing small muted"><Icon name="warning" size={14} /> {t("Brak pliku zdjęcia")}</span>
      {/if}
    </button>
    <div class="actions">
      <button class="btn small-btn" disabled={busy} onclick={() => input?.click()}>
        <Icon name="image" size={13} /> {busy ? t("Zapisywanie…") : t("Zmień")}
      </button>
      {#if isMobile}
        <button class="btn small-btn" disabled={busy} onclick={() => camera?.click()} title={t("Zrób zdjęcie aparatem")}>
          <Icon name="camera" size={13} />
        </button>
      {/if}
      <button class="btn small-btn" disabled={busy} onclick={() => onchange(null)} title={t("Usuń zdjęcie z miejsca")}>
        <Icon name="close" size={13} />
      </button>
    </div>
  </div>
{:else if isMobile}
  <!-- Na telefonie nie ma przeciągania: dwa przyciski, aparat albo galeria. -->
  <div class="empty mobile">
    <button class="btn" disabled={busy} onclick={() => camera?.click()}>
      <Icon name="camera" size={15} /> {busy ? t("Zapisywanie…") : t("Zrób zdjęcie")}
    </button>
    <button class="btn" disabled={busy} onclick={() => input?.click()}>
      <Icon name="image" size={15} /> {t("Z galerii")}
    </button>
  </div>
{:else}
  <button
    class="empty"
    class:over
    disabled={busy}
    onclick={() => input?.click()}
    ondragover={(e) => {
      e.preventDefault();
      over = true;
    }}
    ondragleave={() => (over = false)}
    ondrop={drop}
  >
    <Icon name="camera" size={18} />
    <span>{busy ? t("Zapisywanie…") : t("Dodaj zdjęcie główne")}</span>
    <span class="small faint">{t("albo upuść je tutaj")}</span>
  </button>
{/if}
{#if error}
  <span class="small problem"><Icon name="warning" size={12} /> {error}</span>
{/if}

<style>
  .photo {
    position: relative;
    overflow: hidden;
    border: 1px solid var(--line-strong);
    border-radius: 8px;
    background: var(--metal);
  }

  .photo.over,
  .empty.over {
    border-color: var(--accent);
    box-shadow: 0 0 0 3px var(--accent-soft);
  }

  .view {
    display: flex;
    align-items: center;
    justify-content: center;
    width: 100%;
    aspect-ratio: 4 / 3;
    max-height: 260px;
    padding: 0;
    border: none;
    background: none;
    cursor: zoom-in;
  }

  .view img {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: cover;
  }

  .missing {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }

  .actions {
    position: absolute;
    right: 8px;
    bottom: 8px;
    display: flex;
    gap: 4px;
  }

  .small-btn {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 3px 8px;
    background: var(--surface);
    box-shadow: var(--shadow-raised);
  }

  .empty {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 4px;
    width: 100%;
    padding: 18px 12px;
    border: 1.5px dashed var(--line-strong);
    border-radius: 8px;
    background: var(--surface);
    color: var(--muted);
  }

  .empty.mobile {
    flex-direction: row;
    justify-content: center;
    gap: 8px;
  }

  .empty.mobile .btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }

  .empty:hover:not(:disabled) {
    border-color: var(--accent);
    color: var(--text);
  }

  .problem {
    display: flex;
    align-items: center;
    gap: 5px;
    color: #a33a3a;
  }
</style>
