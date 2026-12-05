<script lang="ts">
  // Jedna strona PDF-a. Rysuje się tylko w pobliżu widocznego miejsca.
  import type { PDFDocumentProxy, RenderTask, TextLayer } from "pdfjs-dist";
  import type { MarkTools } from "./fileNotes.svelte";
  import MarkLayer from "./MarkLayer.svelte";
  import type { Hit, Pdfjs } from "./pdf";
  import { t } from "./i18n.svelte";

  let {
    lib,
    pdf,
    number,
    width,
    height,
    scale,
    visible,
    hits,
    current,
    target,
    tools,
  }: {
    lib: Pdfjs;
    pdf: PDFDocumentProxy;
    number: number;
    width: number;
    height: number;
    scale: number;
    visible: boolean;
    hits: Hit[];
    current: Hit | null;
    /** Wynik, do którego trzeba jeszcze przewinąć (tylko raz). */
    target: { hit: Hit | null };
    tools: MarkTools;
  } = $props();

  /** Większe płótna zajmują za dużo pamięci, a WebKit ich nie rysuje. */
  const MAX_PIXELS = 14_000_000;

  let host: HTMLDivElement | undefined = $state();
  let textHost: HTMLDivElement | undefined = $state();
  let layer = $state.raw<TextLayer | null>(null);
  let failed = $state(false);

  function dropCanvas() {
    const old = host?.querySelector("canvas");
    if (!old) return;
    // Safari zwalnia pamięć płótna dopiero po zmianie jego rozmiaru.
    old.width = old.height = 0;
    old.remove();
  }

  $effect(() => {
    if (!visible || !host) return;
    const s = scale;
    const doc = pdf;
    const target = host;
    let cancelled = false;
    let task: RenderTask | undefined;
    const timer = setTimeout(
      async () => {
        try {
          const page = await doc.getPage(number);
          if (cancelled) return;
          const size = page.getViewport({ scale: s });
          const density = Math.min(devicePixelRatio || 1, Math.sqrt(MAX_PIXELS / (size.width * size.height)));
          const viewport = page.getViewport({ scale: s * density });
          const canvas = document.createElement("canvas");
          canvas.width = Math.floor(viewport.width);
          canvas.height = Math.floor(viewport.height);
          task = page.render({ canvas, viewport });
          await task.promise;
          if (cancelled) return;
          dropCanvas();
          target.appendChild(canvas);
          failed = false;
        } catch (e) {
          if (!cancelled) {
            console.error(e);
            failed = true;
          }
        }
      },
      // Podczas powiększania czekamy na ostateczny rozmiar.
      target.childElementCount ? 150 : 0,
    );
    return () => {
      cancelled = true;
      clearTimeout(timer);
      task?.cancel();
    };
  });

  $effect(() => {
    if (!visible || !textHost) return;
    const doc = pdf;
    const container = textHost;
    let cancelled = false;
    let text: TextLayer | undefined;
    (async () => {
      const page = await doc.getPage(number);
      const textContentSource = await page.getTextContent();
      if (cancelled) return;
      text = new lib.TextLayer({ textContentSource, container, viewport: page.getViewport({ scale: 1 }) });
      await text.render();
      if (!cancelled) layer = text;
    })().catch((e) => {
      if (!cancelled) console.error(e);
    });
    return () => {
      cancelled = true;
      text?.cancel();
      layer = null;
      container.replaceChildren();
      dropCanvas();
    };
  });

  // Podświetlenie wyników wyszukiwania w warstwie tekstu.
  $effect(() => {
    if (!layer) return;
    const { textDivs, textContentItemsStr: strings } = layer;
    const byItem = new Map<number, { start: number; end: number; on: boolean }[]>();
    for (const hit of hits) {
      for (const { item, start, end } of hit.parts) {
        byItem.set(item, [...(byItem.get(item) ?? []), { start, end, on: hit === current }]);
      }
    }
    for (const [item, ranges] of byItem) {
      const div = textDivs[item];
      if (!div) continue;
      const str = strings[item];
      let from = 0;
      const nodes: (Node | string)[] = [];
      for (const r of ranges) {
        const mark = document.createElement("span");
        mark.className = r.on ? "hit on" : "hit";
        mark.textContent = str.slice(r.start, r.end);
        nodes.push(str.slice(from, r.start), mark);
        from = r.end;
      }
      div.replaceChildren(...nodes, str.slice(from));
    }
    if (current && current === target.hit && hits.includes(current)) {
      target.hit = null;
      textHost?.querySelector(".hit.on")?.scrollIntoView({ block: "center", inline: "nearest" });
    }
    return () => {
      for (const item of byItem.keys()) if (textDivs[item]) textDivs[item].textContent = strings[item];
    };
  });
</script>

<div
  class="page"
  style:width="{width}px"
  style:height="{height}px"
  style:--total-scale-factor={scale}
  style:--scale-round-x="1px"
  style:--scale-round-y="1px"
>
  <div class="paper" bind:this={host}></div>
  <div class="text" bind:this={textHost}></div>
  {#if failed}<p class="failed small muted">{t("Nie udało się narysować strony {n}.", { n: number })}</p>{/if}
  {#if visible}<MarkLayer {tools} page={number} />{/if}
</div>

<style>
  .page {
    position: relative;
    flex: none;
    margin: 0 auto 12px;
    background: #fff;
    box-shadow: var(--shadow-raised);
  }

  .paper,
  .text {
    position: absolute;
    inset: 0;
  }

  .paper :global(canvas) {
    display: block;
    width: 100%;
    height: 100%;
  }

  .failed {
    position: absolute;
    top: 40%;
    width: 100%;
    text-align: center;
  }

  /* Niewidoczny tekst nad stroną: można go zaznaczyć i skopiować. */
  .text {
    overflow: clip;
    line-height: 1;
    text-align: initial;
    letter-spacing: normal;
    word-spacing: normal;
    text-size-adjust: none;
    -webkit-text-size-adjust: none;
    transform-origin: 0 0;
    --min-font-size: 1;
    --text-scale-factor: calc(var(--total-scale-factor) * var(--min-font-size));
    --min-font-size-inv: calc(1 / var(--min-font-size));
  }

  .text :global(:is(span, br)) {
    position: absolute;
    color: transparent;
    white-space: pre;
    cursor: text;
    transform-origin: 0% 0%;
    user-select: text;
    -webkit-user-select: text;
  }

  .text > :global(:not(.markedContent)),
  .text :global(.markedContent span:not(.markedContent)) {
    z-index: 1;
    --font-height: 0;
    --scale-x: 1;
    --rotate: 0deg;
    font-size: calc(var(--text-scale-factor) * var(--font-height));
    transform: rotate(var(--rotate)) scaleX(var(--scale-x)) scale(var(--min-font-size-inv));
  }

  .text :global(.markedContent) {
    display: contents;
  }

  .text :global(span.hit.hit) {
    position: static;
    font-size: inherit;
    transform: none;
    border-radius: 2px;
    background: rgba(226, 183, 64, 0.42);
  }

  .text :global(span.hit.hit.on) {
    background: rgba(224, 122, 40, 0.6);
  }
</style>
