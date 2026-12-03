<script lang="ts">
  // Miniatura zdjęcia z vaulta (wczytywana leniwie, klik = podgląd).
  import { THUMB, fileName, openLightbox, smallUrl } from "./files";

  let { path, size = 64 }: { path: string; size?: number } = $props();

  let src = $state<string | null>(null);
  let failed = $state(false);

  $effect(() => {
    const p = path;
    src = null;
    failed = false;
    smallUrl(p, THUMB).then(
      (url) => {
        if (p === path) src = url;
      },
      () => {
        if (p === path) failed = true;
      },
    );
  });
</script>

<button
  class="thumb"
  style:width="{size}px"
  style:height="{size}px"
  title={fileName(path)}
  onclick={(e) => {
    e.stopPropagation();
    openLightbox(path);
  }}
>
  {#if src}
    <!-- Mały obrazek: dekodowanie od razu, bez chwili pustego pola. -->
    <img {src} alt={fileName(path)} decoding="sync" />
  {:else if failed}
    <span class="missing">brak</span>
  {/if}
</button>

<style>
  .thumb {
    flex-shrink: 0;
    padding: 0;
    overflow: hidden;
    border: 1px solid var(--line-strong);
    border-radius: 6px;
    background: var(--metal);
    cursor: zoom-in;
  }

  .thumb:hover {
    border-color: var(--accent);
  }

  img {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: cover;
  }

  .missing {
    font-size: 10px;
    color: var(--faint);
  }
</style>
