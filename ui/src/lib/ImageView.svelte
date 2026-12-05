<script lang="ts">
  // Zdjęcie z powiększaniem i znacznikami.
  import type { Snippet } from "svelte";
  import { mimeType } from "./files";
  import type { Mark, MarkTools } from "./fileNotes.svelte";
  import Icon from "./Icon.svelte";
  import MarkLayer from "./MarkLayer.svelte";
  import { isMenuClick } from "./menu.svelte";
  import { keepPoint, middle, zoomGestures } from "./zoom";
  import { t } from "./i18n.svelte";

  let { path, data, tools, bar }: { path: string; data: Blob; tools: MarkTools; bar: Snippet } = $props();

  let url = $state("");
  let failed = $state(false);
  let natural = $state({ w: 0, h: 0 });
  let zoom = $state(1);
  let box: HTMLDivElement | undefined = $state();
  let photo: HTMLDivElement | undefined = $state();
  let boxW = $state(0);
  let boxH = $state(0);

  // Adres blob: zwalniamy po zmianie zdjęcia, żeby nie zajmowało pamięci.
  $effect(() => {
    const next = URL.createObjectURL(new Blob([data], { type: mimeType(path) }));
    url = next;
    failed = false;
    return () => URL.revokeObjectURL(next);
  });

  const fit = $derived(
    natural.w > 0 && boxW > 0 ? Math.min((boxW - 24) / natural.w, (boxH - 24) / natural.h, natural.w < 400 ? 2 : 1) : 0,
  );
  const width = $derived(Math.max(1, natural.w * fit * zoom));

  function zoomBy(factor: number, x?: number, y?: number) {
    if (!box || !photo || !fit) return;
    const [cx, cy] = middle(box);
    keepPoint(box, photo, x ?? cx, y ?? cy, () => (zoom = Math.min(8, Math.max(1, zoom * factor))));
  }

  // --- Przesuwanie powiększonego zdjęcia ---

  let pan = $state.raw<{ x: number; y: number; left: number; top: number } | null>(null);

  function down(e: PointerEvent) {
    if (!box || zoom <= 1 || tools.adding || e.button !== 0 || e.pointerType === "touch" || isMenuClick(e)) return;
    // Kliknięcie paska przewijania to nie przesuwanie.
    const r = box.getBoundingClientRect();
    if (e.clientX - r.left >= box.clientWidth || e.clientY - r.top >= box.clientHeight) return;
    box.setPointerCapture(e.pointerId);
    pan = { x: e.clientX, y: e.clientY, left: box.scrollLeft, top: box.scrollTop };
  }

  function move(e: PointerEvent) {
    if (!box || !pan) return;
    box.scrollLeft = pan.left - (e.clientX - pan.x);
    box.scrollTop = pan.top - (e.clientY - pan.y);
  }

  export function show(mark: Mark) {
    const el = box?.querySelector(`[data-mark="${CSS.escape(mark.key)}"]`);
    el?.scrollIntoView({ block: "center", inline: "center" });
  }
</script>

<div class="bar">
  {@render bar()}
  <span class="spacer"></span>
  <span class="zoom">
    <button class="btn" title={t("Pomniejsz")} disabled={zoom <= 1} onclick={() => zoomBy(1 / 1.4)}><Icon name="minus" size={13} /></button>
    <button class="btn" title={t("Dopasuj do okna")} onclick={() => zoomBy(1 / zoom)}>{Math.round(fit * zoom * 100)}%</button>
    <button class="btn" title={t("Powiększ")} disabled={zoom >= 8} onclick={() => zoomBy(1.4)}><Icon name="plus" size={13} /></button>
  </span>
</div>
<!-- Rozmiar razem z paskami przewijania, żeby ich pojawienie się nie zmieniało skali. -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  class="box"
  class:pannable={zoom > 1 && !tools.adding}
  class:panning={pan !== null}
  bind:this={box}
  bind:offsetWidth={boxW}
  bind:offsetHeight={boxH}
  use:zoomGestures={{ plainWheel: true, zoomBy }}
  onpointerdown={down}
  onpointermove={move}
  onpointerup={() => (pan = null)}
  onpointercancel={() => (pan = null)}
>
  {#if failed}
    <p class="muted">{t("Nie można wyświetlić tego zdjęcia. Spróbuj otworzyć je w innym programie.")}</p>
  {:else}
    <div class="photo" bind:this={photo} style:width="{width}px" class:hidden={!fit}>
      <img
        src={url}
        alt=""
        draggable="false"
        onload={(e) => {
          const img = e.currentTarget as HTMLImageElement;
          // SVG bez wymiarów może zgłosić 0.
          natural = { w: img.naturalWidth || 800, h: img.naturalHeight || 600 };
        }}
        onerror={() => (failed = true)}
      />
      <MarkLayer {tools} />
    </div>
  {/if}
</div>

<style>
  .box {
    flex: 1;
    min-height: 0;
    display: flex;
    padding: 12px;
    overflow: auto;
    background: var(--surface-sunken);
  }

  .pannable {
    cursor: grab;
  }

  .panning {
    cursor: grabbing;
  }

  .box > * {
    margin: auto;
  }

  .photo {
    position: relative;
    flex: none;
  }

  .hidden {
    visibility: hidden;
  }

  img {
    display: block;
    width: 100%;
    height: auto;
    user-select: none;
    -webkit-user-select: none;
  }
</style>
