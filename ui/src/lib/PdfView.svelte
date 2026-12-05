<script lang="ts">
  // Podgląd PDF-a: strony jedna pod drugą, powiększanie i wyszukiwanie.
  import type { PDFDocumentLoadingTask, PDFDocumentProxy } from "pdfjs-dist";
  import type { Snippet } from "svelte";
  import type { Mark, MarkTools } from "./fileNotes.svelte";
  import Icon from "./Icon.svelte";
  import {
    findHits,
    loadPdfjs,
    normalizeQuery,
    openPdf,
    pdfError,
    readPageText,
    type Hit,
    type PageText,
    type Pdfjs,
  } from "./pdf";
  import PdfPage from "./PdfPage.svelte";
  import { keepPoint, middle, zoomGestures } from "./zoom";
  import { errorText, t } from "./i18n.svelte";

  let {
    data,
    tools,
    bar,
    page = $bindable(1),
    ready = $bindable(false),
  }: { data: Blob; tools: MarkTools; bar: Snippet; page?: number; ready?: boolean } = $props();

  const GAP = 12;
  const PAD = 12;
  /** Odległość od widocznego miejsca, w której strony są już narysowane. */
  const AHEAD = 700;
  const MAX_HITS = 2000;

  let doc = $state.raw<{ lib: Pdfjs; pdf: PDFDocumentProxy; sizes: { w: number; h: number }[] } | null>(null);
  let error = $state<string | null>(null);
  let zoom = $state(1);
  let box: HTMLDivElement | undefined = $state();
  let boxW = $state(0);
  let boxH = $state(0);
  let scrollTop = $state(0);
  let pageInput = $state("1");

  $effect(() => {
    const blob = data;
    let cancelled = false;
    let task: PDFDocumentLoadingTask | undefined;
    error = null;
    (async () => {
      const [lib, bytes] = await Promise.all([loadPdfjs(), blob.arrayBuffer()]);
      if (cancelled) return;
      task = openPdf(lib, bytes);
      const pdf = await task.promise;
      const sizes: { w: number; h: number }[] = [];
      for (let n = 1; n <= pdf.numPages && !cancelled; n++) {
        const view = (await pdf.getPage(n)).getViewport({ scale: 1 });
        sizes.push({ w: view.width, h: view.height });
      }
      if (cancelled) return;
      doc = { lib, pdf, sizes };
      ready = true;
    })().catch((e) => {
      if (!cancelled) error = pdfError(e);
    });
    return () => {
      cancelled = true;
      doc = null;
      ready = false;
      task?.destroy().catch(() => {});
    };
  });

  const widest = $derived(Math.max(1, ...(doc?.sizes.map((s) => s.w) ?? [])));
  const scale = $derived(Math.max(0.1, Math.min(2, (boxW - 2 * PAD) / widest)) * zoom);
  /** Góra każdej strony w przewijanym obszarze. */
  const tops = $derived.by(() => {
    let y = PAD;
    return (doc?.sizes ?? []).map((s) => {
      const top = y;
      y += s.h * scale + GAP;
      return top;
    });
  });

  const isVisible = (i: number) =>
    boxH > 0 &&
    tops[i] + doc!.sizes[i].h * scale > scrollTop - AHEAD &&
    tops[i] < scrollTop + boxH + AHEAD;

  $effect(() => {
    if (tops.length === 0) return;
    const middle = scrollTop + boxH / 2;
    const next = tops.findIndex((top, i) => top <= middle && (i + 1 === tops.length || tops[i + 1] > middle));
    page = Math.max(0, next) + 1;
  });

  $effect(() => {
    pageInput = String(page);
  });

  function zoomBy(factor: number, x?: number, y?: number) {
    if (!box || tops.length === 0) return;
    const [cx, cy] = middle(box);
    const at = (y ?? cy) - box.getBoundingClientRect().top + box.scrollTop;
    const i = Math.max(0, tops.filter((top) => top <= at).length - 1);
    const el = box.querySelectorAll(":scope > .page")[i];
    if (!el) return;
    keepPoint(box, el, x ?? cx, y ?? cy, () => (zoom = Math.min(5, Math.max(0.5, zoom * factor))));
    scrollTop = box.scrollTop;
  }

  export function goTo(n: number) {
    if (!box || tops.length === 0) return;
    box.scrollTop = tops[Math.min(tops.length, Math.max(1, n)) - 1] - PAD;
  }

  export function show(mark: Mark) {
    const i = mark.page - 1;
    if (!box || !doc?.sizes[i]) return;
    const el = box.querySelector(`[data-mark="${CSS.escape(mark.key)}"]`);
    if (el) el.scrollIntoView({ block: "center", inline: "center" });
    else box.scrollTop = tops[i] + doc.sizes[i].h * scale * mark.y - boxH / 2;
  }

  function submitPage() {
    const n = Number(pageInput);
    if (Number.isInteger(n) && n >= 1) goTo(n);
    pageInput = String(page);
  }

  // --- Wyszukiwanie ---

  let query = $state("");
  let searchInput: HTMLInputElement | undefined = $state();
  let hits = $state.raw<Hit[]>([]);
  let index = $state(0);
  let searching = $state(false);
  let searched = $state(false);
  let noText = $state(false);
  let searchError = $state<string | null>(null);
  let texts: PageText[] = [];
  const current = $derived(hits[index] ?? null);
  const hitsByPage = $derived(group(hits));
  const NONE: Hit[] = [];
  /** Bez tego powrót na stronę z wynikiem sam przewijałby dokument. */
  const target: { hit: Hit | null } = { hit: null };

  function group(list: Hit[]) {
    const out = new Map<number, Hit[]>();
    for (const h of list) out.set(h.page, [...(out.get(h.page) ?? []), h]);
    return out;
  }

  // Tekst stron należy do jednego dokumentu.
  $effect(() => {
    void doc;
    texts = [];
  });

  $effect(() => {
    const q = normalizeQuery(query);
    const pdf = doc?.pdf;
    hits = [];
    index = 0;
    searched = false;
    noText = false;
    searchError = null;
    searching = false;
    if (!q || !pdf) return;
    let cancelled = false;
    const timer = setTimeout(async () => {
      searching = true;
      try {
        const cache = texts;
        const found: Hit[] = [];
        let empty = true;
        for (let n = 1; n <= pdf.numPages && found.length < MAX_HITS; n++) {
          cache[n - 1] ??= await readPageText(pdf, n);
          if (cancelled) return;
          if (cache[n - 1].text.trim()) empty = false;
          found.push(...findHits(n, cache[n - 1], q));
        }
        hits = found.slice(0, MAX_HITS);
        noText = empty;
        searched = true;
        // Zaczynamy od wyniku najbliżej oglądanej strony.
        const near = hits.findIndex((h) => h.page >= page);
        jump(Math.max(0, near));
      } catch (e) {
        if (!cancelled) searchError = errorText(e);
      } finally {
        if (!cancelled) searching = false;
      }
    }, 250);
    return () => {
      cancelled = true;
      clearTimeout(timer);
    };
  });

  function jump(to: number) {
    if (hits.length === 0) return;
    index = (to + hits.length) % hits.length;
    target.hit = hits[index];
    const n = hits[index].page;
    // Dokładne miejsce ustawia strona, gdy podświetli wynik. Musi być narysowana.
    if (!isVisible(n - 1)) goTo(n);
  }

  const status = $derived(
    searchError
      ? t("Błąd wyszukiwania")
      : searching
        ? t("Szukam…")
        : !searched
          ? ""
          : hits.length > 0
            ? t("{n} z {total}", { n: index + 1, total: `${hits.length}${hits.length === MAX_HITS ? "+" : ""}` })
            : noText
              ? t("Brak tekstu (skan?)")
              : t("Brak wyników"),
  );
</script>

<svelte:window
  onkeydown={(e) => {
    if ((e.metaKey || e.ctrlKey) && !e.shiftKey && !e.altKey && e.key.toLowerCase() === "f" && doc) {
      e.preventDefault();
      searchInput?.focus();
      searchInput?.select();
    }
  }}
/>

<div class="bar">
  {@render bar()}
  <span class="spacer"></span>
  {#if doc}
    <form
      class="search"
      onsubmit={(e) => {
        e.preventDefault();
        jump(index + 1);
      }}
    >
      <Icon name="search" size={13} />
      <input
        bind:this={searchInput}
        bind:value={query}
        placeholder={t("Szukaj w PDF-ie")}
        aria-label={t("Szukaj w PDF-ie")}
        onkeydown={(e) => {
          if (e.key === "Enter" && e.shiftKey) {
            e.preventDefault();
            jump(index - 1);
          } else if (e.key === "Escape") {
            e.stopPropagation();
            query = "";
          }
        }}
      />
      {#if status}<span class="status small muted" role="status" title={searchError}>{status}</span>{/if}
      {#if hits.length > 1}
        <button type="button" class="step up" title={t("Poprzedni wynik (Shift+Enter)")} onclick={() => jump(index - 1)}>
          <Icon name="chevron" size={13} />
        </button>
        <button type="submit" class="step down" title={t("Następny wynik (Enter)")}><Icon name="chevron" size={13} /></button>
      {/if}
    </form>
    <span class="pages small muted">
      <input
        class="input"
        bind:value={pageInput}
        aria-label={t("Strona")}
        inputmode="numeric"
        onchange={submitPage}
        onkeydown={(e) => e.key === "Enter" && submitPage()}
      />
      {t("z {total}", { total: doc.sizes.length })}
    </span>
    <span class="zoom">
      <button class="btn" title={t("Pomniejsz")} disabled={zoom <= 0.5} onclick={() => zoomBy(1 / 1.25)}><Icon name="minus" size={13} /></button>
      <button class="btn" title={t("Dopasuj do szerokości")} onclick={() => zoomBy(1 / zoom)}>{Math.round(scale * 100)}%</button>
      <button class="btn" title={t("Powiększ")} disabled={zoom >= 5} onclick={() => zoomBy(1.25)}><Icon name="plus" size={13} /></button>
    </span>
  {/if}
</div>
<div
  class="box"
  bind:this={box}
  bind:clientWidth={boxW}
  bind:clientHeight={boxH}
  use:zoomGestures={{ plainWheel: false, zoomBy }}
  onscroll={(e) => (scrollTop = e.currentTarget.scrollTop)}
>
  {#if error}
    <p class="muted message">{error}</p>
  {:else if !doc}
    <p class="muted message">{t("Wczytywanie PDF-a…")}</p>
  {:else}
    {#each doc.sizes as s, i (i)}
      <PdfPage
        lib={doc.lib}
        pdf={doc.pdf}
        number={i + 1}
        width={s.w * scale}
        height={s.h * scale}
        {scale}
        visible={isVisible(i)}
        hits={hitsByPage.get(i + 1) ?? NONE}
        {current}
        {target}
        {tools}
      />
    {/each}
  {/if}
</div>

<style>
  .box {
    position: relative;
    flex: 1;
    min-height: 0;
    padding: 12px;
    overflow: auto;
    /* Inaczej pojawiający się pasek przewijania zmieniałby szerokość stron. */
    scrollbar-gutter: stable;
    background: var(--surface-sunken);
  }

  .message {
    margin: 40px auto;
    text-align: center;
  }

  .search {
    display: flex;
    align-items: center;
    gap: 5px;
    padding: 0 7px;
    border: 1px solid var(--line-strong);
    border-radius: 6px;
    background: var(--surface);
    color: var(--muted);
  }

  .search:focus-within {
    border-color: var(--accent);
  }

  .search input {
    width: 120px;
    padding: 5px 0;
    border: none;
    outline: none;
    background: none;
    color: var(--text);
    font: inherit;
  }

  .status {
    white-space: nowrap;
  }

  .step {
    display: inline-flex;
    padding: 3px;
    border: none;
    background: none;
    color: var(--muted);
  }

  .step:hover {
    color: var(--text);
  }

  .up {
    transform: rotate(-90deg);
  }

  .down {
    transform: rotate(90deg);
  }

  .pages {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    white-space: nowrap;
  }

  .pages .input {
    width: 44px;
    padding: 4px 6px;
    text-align: center;
  }
</style>
