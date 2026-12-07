<script lang="ts">
  import { untrack } from "svelte";
  import { backend, type ObjectBase, type ObjectData, type ObjectPatch } from "./api";
  import Icon from "./Icon.svelte";
  import { copyText, objectMenu, openMenu } from "./menu.svelte";
  import { baseOf, saveObject, trash } from "./saves.svelte";
  import PartDetail from "./PartDetail.svelte";
  import {
    GONE,
    PART_STATUSES,
    fieldStr,
    partStatus,
    partStatusLabel,
    quantity,
    total,
    totals,
    unitPrice,
    type PartStatus,
  } from "./parts";
  import { formatMoney } from "./plans";
  import { follow, replaceSaved, upsert } from "./text";
  import { linkSlug, placeCode } from "./storage";
  import { compareText, errorText, t, tn } from "./i18n.svelte";
  import BackBar from "./BackBar.svelte";
  import { layout, onBack } from "./layout.svelte";

  let {
    project,
    region,
    version,
    focus = null,
  }: {
    project: string;
    region: string;
    version: number;
    focus?: { path: string; n: number } | null;
  } = $props();

  type ViewMode = "table" | "board";

  let parts = $state<ObjectData[]>([]);
  let loaded = $state(false);
  let error = $state<string | null>(null);
  let view = $state<ViewMode>((localStorage.getItem("parts.view") as ViewMode) ?? "table");
  let filter = $state<PartStatus | "all">("all");
  /** Ukrywa części zdjęte z auta i odłożone (status `zdemontowana`). Ustawienie tego komputera. */
  let hideRemoved = $state(localStorage.getItem("parts.hideRemoved") === "1");
  let selectedPath = $state<string | null>(null);
  // Na telefonie szczegóły zajmują cały ekran, a „wstecz” je zamyka.
  $effect(() => {
    if (layout.narrow && selectedPath) return onBack(() => (selectedPath = null));
  });
  let focusNew = $state(false);
  let expanded = $state(localStorage.getItem("parts.expanded") === "1");
  let dragging = $state<string | null>(null);
  let dropTarget = $state<PartStatus | null>(null);
  let pendingFocus: string | null = null;
  /** Kody miejsc z magazynu (slug → kod), do kolumny „gdzie leży”. */
  let placeCodes = $state<Map<string, string>>(new Map());

  const selected = $derived(parts.find((p) => p.path === selectedPath) ?? null);
  const order = (s: PartStatus) => PART_STATUSES.findIndex((x) => x.key === s);
  const sorted = $derived(
    [...parts].sort(
      (a, b) => order(partStatus(a)) - order(partStatus(b)) || compareText(a.title, b.title),
    ),
  );
  const shown = $derived(hideRemoved ? sorted.filter((p) => partStatus(p) !== "zdemontowana") : sorted);
  const visible = $derived(filter === "all" ? shown : shown.filter((p) => partStatus(p) === filter));
  const statuses = $derived(hideRemoved ? PART_STATUSES.filter((s) => s.key !== "zdemontowana") : PART_STATUSES);
  const sums = $derived(totals(parts));
  const counts = $derived(
    Object.fromEntries(PART_STATUSES.map((s) => [s.key, parts.filter((p) => partStatus(p) === s.key).length])),
  );

  $effect(() => {
    localStorage.setItem("parts.view", view);
  });

  $effect(() => {
    localStorage.setItem("parts.expanded", expanded ? "1" : "0");
  });

  $effect(() => {
    localStorage.setItem("parts.hideRemoved", hideRemoved ? "1" : "0");
    if (hideRemoved && filter === "zdemontowana") untrack(() => (filter = "all"));
  });

  let lastRegion = "";
  $effect(() => {
    const key = `${project}/${region}`;
    if (key !== lastRegion) {
      lastRegion = key;
      selectedPath = null;
      loaded = false;
      filter = "all";
    }
  });

  $effect(() => {
    void version;
    load(project, region);
  });

  $effect(() => {
    if (focus) {
      pendingFocus = focus.path;
      // Tylko nowa prośba: zmiana listy nie może znów otworzyć tamtego obiektu.
      untrack(applyFocus);
    }
  });

  function applyFocus() {
    if (pendingFocus && parts.some((p) => p.path === pendingFocus)) {
      focusNew = false;
      selectedPath = pendingFocus;
      filter = "all";
      pendingFocus = null;
    }
  }

  async function load(p: string, r: string) {
    try {
      const [list, places] = await Promise.all([
        backend.list(p, r, "part"),
        backend.storagePlaces(p).catch(() => [] as ObjectData[]),
      ]);
      if (p !== project || r !== region) return;
      placeCodes = new Map(places.map((x) => [x.slug.toLowerCase(), placeCode(x)]));
      selectedPath = follow(parts, list, selectedPath);
      parts = list;
      loaded = true;
      applyFocus();
    } catch (e) {
      error = errorText(e);
    }
  }

  async function run<T>(fn: () => Promise<T>): Promise<T | undefined> {
    error = null;
    try {
      return await fn();
    } catch (e) {
      error = errorText(e);
    }
  }

  async function create(status: PartStatus = "planowana") {
    const p = await run(() => backend.create(project, region, "part", t("Nowa część"), status));
    if (!p) return;
    parts = upsert(parts, p);
    if (filter !== "all" && filter !== status) filter = "all";
    selectedPath = p.path;
    focusNew = true;
  }

  async function save(path: string, patch: ObjectPatch, base: ObjectBase) {
    const p = await saveObject(path, patch, base);
    if (!p) return;
    const next = replaceSaved(parts, path, p);
    selectedPath = follow(parts, next, selectedPath);
    parts = next;
  }

  async function remove(path: string, id: string) {
    // Po błędzie obiekt nadal istnieje, więc zostaje na liście.
    if (!(await run(() => trash(path, id).then(() => true)))) return;
    parts = parts.filter((x) => x.id !== id);
    if (selectedPath === path) selectedPath = null;
  }

  function open(p: ObjectData) {
    focusNew = false;
    selectedPath = p.path;
  }

  function drop(status: PartStatus) {
    const path = dragging;
    dragging = null;
    dropTarget = null;
    const p = parts.find((x) => x.path === path);
    if (p && partStatus(p) !== status) setStatus(p, status);
  }

  function setStatus(p: ObjectData, status: PartStatus) {
    const patch: ObjectPatch = { status };
    if (status === "zamowiona" && !fieldStr(p, "ordered")) {
      patch.fields = { ordered: new Date().toISOString().slice(0, 10) };
    }
    parts = parts.map((x) => (x.path === p.path ? { ...x, status } : x));
    save(p.path, patch, baseOf(p, patch));
  }

  function menuFor(p: ObjectData) {
    const url = linkOf(p);
    const number = fieldStr(p, "part_number");
    return objectMenu(p, {
      open: () => open(p),
      remove: () => remove(p.path, p.id),
      status: { list: PART_STATUSES, current: partStatus(p), set: (s) => setStatus(p, s) },
      extra: [
        ...(url ? [{ label: t("Otwórz stronę sklepu"), icon: "link" as const, run: () => window.open(url, "_blank") }] : []),
        ...(number ? [{ label: t("Kopiuj numer części"), icon: "hash" as const, run: () => copyText(number) }] : []),
      ],
    });
  }

  /** Druga linia w tabeli: producent i numer katalogowy. */
  function subtitle(p: ObjectData): string {
    return [fieldStr(p, "manufacturer"), fieldStr(p, "part_number")].filter(Boolean).join(" · ");
  }

  const linkOf = (p: ObjectData) => {
    const l = fieldStr(p, "link");
    return /^https?:\/\//.test(l) ? l : null;
  };
</script>

<svelte:window
  onkeydown={(e) => {
    const inField = e.target instanceof Element && e.target.closest("input, select, .ProseMirror");
    if (e.key === "Escape" && expanded && selected && !inField) expanded = false;
  }}
/>

<div class="parts" class:with-detail={selected} class:expanded={selected && expanded}>
  <div class="main-col">
    <div class="toolbar">
      <div class="segmented">
        <button class="seg" class:active={view === "table"} onclick={() => (view = "table")}>
          <Icon name="list" size={14} /> {t("Tabela")}
        </button>
        <button class="seg" class:active={view === "board"} onclick={() => (view = "board")}>
          <Icon name="kanban" size={14} /> {t("Tablica")}
        </button>
      </div>
      <span class="muted small num">{tn(parts.length, "{n} część|{n} części|{n} części")}</span>
      {#if counts.zdemontowana > 0 || hideRemoved}
        <label class="toggle small muted">
          <input type="checkbox" bind:checked={hideRemoved} />
          {t("Ukryj zdemontowane")} <span class="num faint">{counts.zdemontowana}</span>
        </label>
      {/if}
      <button class="btn primary new" onclick={() => create()}>
        <Icon name="plus" size={14} /> {t("Nowa część")}
      </button>
    </div>

    <!-- Podsumowanie kosztów -->
    <div class="card sums">
      <div class="sum">
        <span class="sum-label">{t("Razem")}</span>
        <span class="sum-value num">{formatMoney(sums.all) || formatMoney(0)}</span>
      </div>
      <div class="sum">
        <span class="sum-label"><span class="status-dot zamowiona"></span> {t("Wydane")}</span>
        <span class="sum-value num">{formatMoney(sums.spent) || formatMoney(0)}</span>
      </div>
      <div class="sum">
        <span class="sum-label"><span class="status-dot planowana"></span> {t("Do kupienia")}</span>
        <span class="sum-value num">{formatMoney(sums.toBuy) || formatMoney(0)}</span>
      </div>
      {#if sums.missingPrice > 0}
        <div class="sum warn small">
          <Icon name="warning" size={13} />
          {tn(sums.missingPrice, "{n} część bez ceny|{n} części bez ceny|{n} części bez ceny")}
        </div>
      {/if}
    </div>

    {#if error}
      <div class="alert small"><Icon name="warning" size={14} /> {error}</div>
    {/if}

    {#if !loaded}
      <div class="empty muted">{t("Wczytywanie…")}</div>
    {:else if view === "table"}
      <div class="filters">
        <button class="chip" class:active={filter === "all"} onclick={() => (filter = "all")}>
          {t("Wszystkie")} <span class="num">{shown.length}</span>
        </button>
        {#each statuses as s (s.key)}
          {#if counts[s.key] > 0 || filter === s.key}
            <button class="chip" class:active={filter === s.key} onclick={() => (filter = s.key)}>
              <span class="status-dot {s.key}"></span>
              {s.label} <span class="num">{counts[s.key]}</span>
            </button>
          {/if}
        {/each}
      </div>

      <div class="card table">
        <div class="row head">
          <span>{t("Część")}</span>
          <span>{t("Status")}</span>
          <span class="r c-qty">{t("Ilość")}</span>
          <span class="r c-price">{t("Cena")}</span>
          <span class="r">{t("Razem")}</span>
          <span class="c-shop">{t("Sklep")}</span>
        </div>
        {#each visible as p (p.path)}
          {@const st = partStatus(p)}
          {@const sum = total(p)}
          {@const sub = subtitle(p)}
          {@const url = linkOf(p)}
          {@const where = placeCodes.get(linkSlug(p.fields.location) ?? "")}
          <div
            class="row"
            class:selected={p.path === selectedPath}
            class:out={GONE.has(st)}
            role="button"
            tabindex="0"
            onclick={() => open(p)}
            oncontextmenu={(e) => openMenu(e, menuFor(p))}
            onkeydown={(e) => (e.key === "Enter" || e.key === " ") && open(p)}
          >
            <span class="name">
              <span class="name-title">{p.title}</span>
              {#if sub || where}
                <span class="name-sub">
                  {#if where}<span class="where" title={t("Gdzie leży")}><Icon name="storage" size={11} /> {where}</span>{/if}
                  {sub}
                </span>
              {/if}
            </span>
            <span class="status" title={partStatusLabel(st)}>
              <span class="status-dot {st}"></span><span class="status-label">{partStatusLabel(st)}</span>
            </span>
            <span class="r num c-qty">{quantity(p)}</span>
            <span class="r num muted c-price">{unitPrice(p) === null ? "–" : formatMoney(unitPrice(p))}</span>
            <span class="r num strong">{sum === null ? "–" : formatMoney(sum)}</span>
            <span class="shop c-shop">
              <span class="shop-name">{fieldStr(p, "shop") || ""}</span>
              {#if url}
                <a
                  href={url}
                  target="_blank"
                  rel="noreferrer"
                  title={t("Otwórz link")}
                  onclick={(e) => e.stopPropagation()}><Icon name="link" size={13} /></a
                >
              {/if}
            </span>
          </div>
        {:else}
          <p class="empty-row muted">
            {parts.length === 0 ? t("Brak części w tym regionie.") : t("Brak części z tym statusem.")}
          </p>
        {/each}
      </div>
    {:else}
      <div class="board" style:--cols={statuses.length}>
        {#each statuses as s (s.key)}
          {@const col = sorted.filter((p) => partStatus(p) === s.key)}
          <section
            class="column"
            class:drop={dropTarget === s.key && dragging}
            role="list"
            aria-label={s.label}
            ondragover={(e) => {
              e.preventDefault();
              dropTarget = s.key;
            }}
            ondragleave={(e) => {
              if (!(e.currentTarget as HTMLElement).contains(e.relatedTarget as Node)) dropTarget = null;
            }}
            ondrop={(e) => {
              e.preventDefault();
              drop(s.key);
            }}
          >
            <header class="col-head">
              <span class="status-dot {s.key}"></span>
              <span class="col-title">{s.label}</span>
              <span class="num faint">{col.length}</span>
            </header>
            <div class="cards">
              {#each col as p (p.path)}
                {@const sum = total(p)}
                <div
                  class="part-card"
                  class:selected={p.path === selectedPath}
                  class:dragging={dragging === p.path}
                  role="listitem"
                  draggable="true"
                  ondragstart={(e) => {
                    dragging = p.path;
                    e.dataTransfer?.setData("text/plain", p.path);
                  }}
                  ondragend={() => {
                    dragging = null;
                    dropTarget = null;
                  }}
                >
                  <button class="card-btn" onclick={() => open(p)} oncontextmenu={(e) => openMenu(e, menuFor(p))}>
                    <span class="name-title">{p.title}</span>
                    <span class="card-meta">
                      {#if sum !== null}<span class="num">{formatMoney(sum)}</span>{/if}
                      {#if quantity(p) > 1}<span class="num">× {quantity(p)}</span>{/if}
                      {#if fieldStr(p, "shop")}<span>{fieldStr(p, "shop")}</span>{/if}
                    </span>
                  </button>
                </div>
              {/each}
            </div>
          </section>
        {/each}
      </div>
    {/if}
  </div>

  {#if selected}
    <aside class="card side">
      {#if layout.narrow}<BackBar label={t("Części")} onback={() => (selectedPath = null)} />{/if}
      <PartDetail
        part={selected}
        autofocus={focusNew}
        {expanded}
        ontoggleexpand={() => (expanded = !expanded)}
        onsave={save}
        onremove={() => remove(selected.path, selected.id)}
        onclose={() => (selectedPath = null)}
      />
    </aside>
  {/if}
</div>

<style>
  .parts {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 16px;
    align-items: start;
  }

  .parts.with-detail {
    grid-template-columns: minmax(0, 1fr) 340px;
  }

  .parts.expanded {
    grid-template-columns: minmax(0, 1fr);
  }

  .parts.expanded .main-col {
    display: none;
  }

  /* Małe okno: panel szczegółów zajmuje cały obszar zamiast ściskać listę obok. */
  @media (max-width: 1080px) {
    .parts.with-detail {
      grid-template-columns: minmax(0, 1fr);
    }

    .parts.with-detail .main-col {
      display: none;
    }
  }

  .where {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    margin-right: 6px;
    font-family: var(--mono, ui-monospace, monospace);
    font-weight: 700;
    letter-spacing: 0.06em;
  }

  .main-col {
    display: flex;
    flex-direction: column;
    gap: 12px;
    min-width: 0;
  }

  .toolbar {
    display: flex;
    align-items: center;
    gap: 12px;
  }

  .toolbar .new {
    margin-left: auto;
  }

  .segmented {
    display: flex;
    gap: 2px;
    padding: 3px;
    border: 1px solid var(--metal-border);
    border-radius: 8px;
    background: var(--metal);
    box-shadow: var(--metal-highlight);
  }

  .seg {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 4px 10px;
    border: 1px solid transparent;
    border-radius: 6px;
    background: none;
    color: var(--muted);
  }

  .seg.active {
    background: var(--surface);
    border-color: var(--line-strong);
    box-shadow: var(--shadow-raised);
    color: var(--text);
    font-weight: 600;
  }

  /* Podsumowanie */

  .sums {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
  }

  .sum {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 10px 18px;
    border-right: 1px solid var(--line);
  }

  .sum-label {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 11px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--faint);
  }

  .sum-value {
    font-size: 18px;
    font-weight: 650;
  }

  .sum.warn {
    flex-direction: row;
    align-items: center;
    gap: 6px;
    border-right: none;
    color: #8a5a14;
  }

  .toggle {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    cursor: pointer;
    user-select: none;
  }

  /* Filtry */

  .filters {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .chip {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 3px 10px;
    border: 1px solid var(--line-strong);
    border-radius: 999px;
    background: var(--surface);
    color: var(--muted);
    font-size: 12.5px;
  }

  .chip .num {
    color: var(--faint);
  }

  .chip:hover {
    color: var(--text);
  }

  .chip.active {
    border-color: var(--metal-border);
    background: var(--metal);
    box-shadow: var(--metal-highlight);
    color: var(--text);
    font-weight: 600;
  }

  /* Tabela */

  /* Tabela dopasowuje się do szerokości (bez przewijania w poziomie):
     przy mniejszej szerokości chowamy mniej ważne kolumny. */
  .table {
    container-type: inline-size;
    overflow: hidden;
  }

  .row {
    display: grid;
    grid-template-columns: minmax(0, 2.4fr) 118px 48px 96px 104px minmax(0, 1fr);
    align-items: center;
    gap: 10px;
    padding: 8px 14px;
    border-bottom: 1px solid var(--line);
  }

  @container (max-width: 720px) {
    .row {
      grid-template-columns: minmax(0, 1fr) 112px 40px 96px;
    }

    .c-price,
    .c-shop {
      display: none !important;
    }
  }

  @container (max-width: 440px) {
    .row {
      grid-template-columns: minmax(0, 1fr) 14px 84px;
    }

    .c-qty,
    .status-label,
    .row.head > span:nth-child(2) {
      display: none !important;
    }

    .row.head {
      grid-template-columns: minmax(0, 1fr) 84px;
    }
  }

  .row:last-child {
    border-bottom: none;
  }

  .row.head {
    padding: 7px 14px;
    background: var(--metal);
    box-shadow: var(--metal-highlight);
    font-size: 11.5px;
    font-weight: 600;
    color: var(--metal-ink);
  }

  .row:not(.head) {
    cursor: pointer;
  }

  .row:not(.head):hover {
    background: var(--surface-sunken);
  }

  .row.selected {
    background: var(--accent-soft);
  }

  .row.out .name-title {
    color: var(--faint);
    text-decoration: line-through;
  }

  .r {
    text-align: right;
  }

  .strong {
    font-weight: 650;
  }

  .name {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }

  .name-title {
    font-weight: 550;
    overflow-wrap: anywhere;
  }

  .name-sub {
    font-size: 11.5px;
    color: var(--muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .status {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    font-size: 12.5px;
  }

  .shop {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    color: var(--muted);
  }

  .shop-name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .shop a {
    display: inline-flex;
    color: var(--accent);
  }

  .empty-row {
    margin: 0;
    padding: 14px;
  }

  /* Tablica */

  .board {
    display: grid;
    grid-template-columns: repeat(var(--cols, 6), minmax(150px, 1fr));
    gap: 10px;
    overflow-x: auto;
    padding-bottom: 4px;
  }

  .column {
    display: flex;
    flex-direction: column;
    min-height: 200px;
    border: 1px solid var(--line);
    border-radius: var(--radius);
    background: rgba(255, 255, 255, 0.45);
  }

  .column.drop {
    border-color: var(--accent);
    background: var(--accent-soft);
  }

  .col-head {
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 8px 10px;
    border-bottom: 1px solid var(--line);
    background: var(--metal);
    box-shadow: var(--metal-highlight);
    border-radius: var(--radius) var(--radius) 0 0;
    font-size: 12.5px;
  }

  .col-title {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-weight: 600;
    color: var(--metal-ink);
  }

  .cards {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 8px;
  }

  .part-card {
    border: 1px solid var(--line);
    border-radius: 7px;
    background: var(--surface);
    box-shadow: var(--shadow);
  }

  .part-card:hover {
    border-color: var(--metal-border);
    box-shadow: var(--shadow-raised);
  }

  .part-card.selected {
    border-color: var(--accent);
    box-shadow: 0 0 0 2px var(--accent-soft);
  }

  .part-card.dragging {
    opacity: 0.45;
  }

  .card-btn {
    display: flex;
    flex-direction: column;
    gap: 5px;
    width: 100%;
    padding: 9px 10px;
    border: none;
    background: none;
    text-align: left;
    cursor: grab;
  }

  .card-meta {
    display: flex;
    flex-wrap: wrap;
    gap: 4px 10px;
    color: var(--muted);
    font-size: 11.5px;
  }

  .card-meta:empty {
    display: none;
  }

  .empty {
    padding: 40px 0;
    text-align: center;
  }

  .alert {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 12px;
    border: 1px solid #e7c6c6;
    border-radius: var(--radius);
    background: var(--danger-soft);
    color: var(--danger);
  }

  .side {
    position: sticky;
    top: 0;
    height: calc(100vh - 52px - 40px - 60px);
    min-height: 460px;
    overflow-y: auto;
  }
</style>
