<script lang="ts">
  // Znaczniki X na zdjęciu albo stronie PDF. Położenie to ułamek szerokości
  // i wysokości, więc nie zależy od powiększenia.
  import { onDestroy } from "svelte";
  import { colorValue } from "./canvas";
  import type { Mark, MarkTools } from "./fileNotes.svelte";
  import { isMenuClick } from "./menu.svelte";
  import { t } from "./i18n.svelte";

  let { tools, page = 1 }: { tools: MarkTools; page?: number } = $props();

  let layer: HTMLDivElement | undefined = $state();
  let drag = $state.raw<{ key: string; x: number; y: number; moved: boolean } | null>(null);
  let start = { x: 0, y: 0 };

  const marks = $derived(tools.marks.filter((m) => m.page === page));

  function point(e: MouseEvent) {
    const r = layer!.getBoundingClientRect();
    const part = (v: number, size: number) => Math.min(1, Math.max(0, v / size));
    return { x: part(e.clientX - r.left, r.width), y: part(e.clientY - r.top, r.height) };
  }

  function down(e: PointerEvent, m: Mark) {
    if (e.button !== 0 || isMenuClick(e)) return;
    e.stopPropagation();
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    start = { x: e.clientX, y: e.clientY };
    drag = { key: m.key, x: m.x, y: m.y, moved: false };
    tools.freeze(true);
  }

  function move(e: PointerEvent) {
    if (!drag) return;
    const moved = drag.moved || Math.hypot(e.clientX - start.x, e.clientY - start.y) > 3;
    if (moved) drag = { ...drag, ...point(e), moved };
  }

  function end(m: Mark, save: boolean) {
    const d = drag;
    if (!d) return;
    if (save && d.moved) tools.move(m, d.x, d.y);
    drag = null;
    tools.freeze(false);
  }

  onDestroy(() => {
    if (drag) tools.freeze(false);
  });
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div
  class="layer"
  class:adding={tools.adding}
  bind:this={layer}
  onclick={(e) => {
    if (!tools.adding || e.target !== layer || isMenuClick(e)) return;
    const p = point(e);
    tools.add(page, p.x, p.y);
  }}
>
  {#each marks as m (m.key)}
    {@const pos = drag?.key === m.key ? drag : m}
    <button
      class="mark"
      class:selected={tools.selected === m.key}
      style:left="{pos.x * 100}%"
      style:top="{pos.y * 100}%"
      style:--c={colorValue(m.color) ?? "#b45252"}
      data-mark={m.key}
      aria-label={m.label || t("Znacznik bez podpisu")}
      title={tools.labels ? undefined : m.label}
      onpointerdown={(e) => down(e, m)}
      onpointermove={move}
      onpointerup={() => end(m, true)}
      onpointercancel={() => end(m, false)}
      onclick={() => tools.select(m)}
      oncontextmenu={(e) => tools.menu(e, m)}
    >
      <svg viewBox="0 0 24 24" width="22" height="22" aria-hidden="true">
        <path class="edge" d="M5 5l14 14M19 5 5 19" />
        <path class="cross" d="M5 5l14 14M19 5 5 19" />
      </svg>
      {#if tools.labels && m.label}<span class="caption" class:left={pos.x > 0.7}>{m.label}</span>{/if}
    </button>
  {/each}
</div>

<style>
  .layer {
    position: absolute;
    inset: 0;
    z-index: 2;
    pointer-events: none;
  }

  .layer.adding {
    pointer-events: auto;
    cursor: crosshair;
  }

  .mark {
    position: absolute;
    display: flex;
    width: 22px;
    height: 22px;
    margin: -11px 0 0 -11px;
    padding: 0;
    border: none;
    border-radius: 50%;
    background: none;
    cursor: grab;
    pointer-events: auto;
    touch-action: none;
    user-select: none;
    -webkit-user-select: none;
  }

  .mark:active {
    cursor: grabbing;
  }

  .mark.selected {
    box-shadow: 0 0 0 2px var(--surface), 0 0 0 4px var(--c);
  }

  path {
    fill: none;
    stroke-linecap: round;
  }

  .edge {
    stroke: #fff;
    stroke-width: 7;
  }

  .cross {
    stroke: var(--c);
    stroke-width: 4;
  }

  .caption {
    position: absolute;
    top: 50%;
    left: 27px;
    width: max-content;
    max-width: 190px;
    padding: 1px 7px;
    border: 1px solid var(--c);
    border-radius: 6px;
    background: rgba(255, 255, 255, 0.93);
    color: #1e252b;
    font-size: 12px;
    line-height: 1.4;
    text-align: left;
    overflow-wrap: anywhere;
    transform: translateY(-50%);
  }

  .caption.left {
    right: 27px;
    left: auto;
  }
</style>
