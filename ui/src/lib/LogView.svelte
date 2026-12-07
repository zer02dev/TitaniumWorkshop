<script lang="ts">
  import { untrack } from "svelte";
  import { backend, type ObjectBase, type ObjectData, type ObjectPatch } from "./api";
  import Icon from "./Icon.svelte";
  import { objectMenu, openMenu } from "./menu.svelte";
  import { saveObject, trash } from "./saves.svelte";
  import LogDetail from "./LogDetail.svelte";
  import Thumb from "./Thumb.svelte";
  import {
    dayParts,
    entryDate,
    formatHours,
    hours,
    monthLabel,
    photos,
    snippet,
    sortEntries,
    today,
  } from "./log";
  import { follow, replaceSaved, upsert } from "./text";
  import { errorText, t, tn } from "./i18n.svelte";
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

  let entries = $state<ObjectData[]>([]);
  let loaded = $state(false);
  let error = $state<string | null>(null);
  let selectedPath = $state<string | null>(null);
  // Na telefonie szczegóły zajmują cały ekran, a „wstecz” je zamyka.
  $effect(() => {
    if (layout.narrow && selectedPath) return onBack(() => (selectedPath = null));
  });
  let focusNew = $state(false);
  // Wpis to głównie tekst i zdjęcia: domyślnie otwieramy szeroko.
  let expanded = $state(localStorage.getItem("log.expanded") !== "0");
  let newTitle = $state("");
  let newDate = $state(today());
  let pendingFocus: string | null = null;

  const selected = $derived(entries.find((e) => e.path === selectedPath) ?? null);
  const sorted = $derived(sortEntries(entries));
  /** Wpisy pogrupowane po miesiącach, z sumą godzin. */
  const months = $derived.by(() => {
    const groups: { key: string; label: string; items: ObjectData[]; hours: number }[] = [];
    for (const e of sorted) {
      const key = entryDate(e).slice(0, 7);
      let g = groups[groups.length - 1];
      if (!g || g.key !== key) {
        g = { key, label: monthLabel(entryDate(e)), items: [], hours: 0 };
        groups.push(g);
      }
      g.items.push(e);
      g.hours += hours(e) ?? 0;
    }
    return groups;
  });
  const totalHours = $derived(entries.reduce((s, e) => s + (hours(e) ?? 0), 0));

  $effect(() => {
    localStorage.setItem("log.expanded", expanded ? "1" : "0");
  });

  let lastRegion = "";
  $effect(() => {
    const key = `${project}/${region}`;
    if (key !== lastRegion) {
      lastRegion = key;
      selectedPath = null;
      loaded = false;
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
    if (pendingFocus && entries.some((e) => e.path === pendingFocus)) {
      focusNew = false;
      selectedPath = pendingFocus;
      pendingFocus = null;
    }
  }

  async function load(p: string, r: string) {
    try {
      const list = await backend.list(p, r, "log");
      if (p !== project || r !== region) return;
      selectedPath = follow(entries, list, selectedPath);
      entries = list;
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

  /** Szybki wpis: tytuł + data, potem od razu otwiera się edytor. */
  async function create() {
    const title = newTitle.trim() || t("Prace");
    const date = newDate || today();
    const created = await run(async () => {
      // Data na początku nazwy pliku: w Finderze wpisy układają się chronologicznie.
      const e = await backend.create(project, region, "log", `${date} ${title}`);
      return backend.update(e.path, { title, fields: { date } });
    });
    if (!created) return;
    entries = upsert(entries, created);
    newTitle = "";
    newDate = today();
    selectedPath = created.path;
    // Tytuł jest już wpisany: kursor ma trafić do treści, nie do tytułu.
    focusNew = false;
  }

  async function save(path: string, patch: ObjectPatch, base: ObjectBase) {
    const e = await saveObject(path, patch, base);
    if (!e) return;
    const next = replaceSaved(entries, path, e);
    selectedPath = follow(entries, next, selectedPath);
    entries = next;
  }

  async function remove(path: string, id: string) {
    // Po błędzie obiekt nadal istnieje, więc zostaje na liście.
    if (!(await run(() => trash(path, id).then(() => true)))) return;
    entries = entries.filter((x) => x.id !== id);
    if (selectedPath === path) selectedPath = null;
  }

  function open(e: ObjectData) {
    focusNew = false;
    selectedPath = e.path;
  }
</script>

<svelte:window
  onkeydown={(e) => {
    const inField = e.target instanceof Element && e.target.closest("input, select, .ProseMirror");
    if (e.key === "Escape" && expanded && selected && !inField) expanded = false;
  }}
/>

<div class="log" class:with-detail={selected} class:expanded={selected && expanded}>
  <div class="main-col">
    <!-- Szybki wpis -->
    <form
      class="card composer"
      onsubmit={(e) => {
        e.preventDefault();
        create();
      }}
    >
      <span class="metal-badge"><Icon name="log" size={16} /></span>
      <input class="input title-in" bind:value={newTitle} placeholder={t("Co dziś zrobiłeś? np. Montaż kolektora")} />
      <input class="input date-in" type="date" bind:value={newDate} />
      <button class="btn primary" type="submit"><Icon name="plus" size={14} /> {t("Dodaj wpis")}</button>
    </form>

    <div class="summary small muted">
      <span class="num">{entries.length}</span>
      {tn(entries.length, "wpis|wpisy|wpisów")}
      {#if totalHours > 0}· {t("łącznie")} <span class="num">{formatHours(totalHours)}</span> {t("pracy")}{/if}
    </div>

    {#if error}
      <div class="alert small"><Icon name="warning" size={14} /> {error}</div>
    {/if}

    {#if !loaded}
      <div class="empty muted">{t("Wczytywanie…")}</div>
    {:else if entries.length === 0}
      <div class="card empty-card muted">
        <span class="metal-badge"><Icon name="log" size={16} /></span>
        <div>
          <div class="ph-title">{t("Dziennik jest pusty")}</div>
          <div class="small">{t("Zapisuj, co zrobiłeś danego dnia: zdjęcia, problemy, ustalenia. Za rok będzie jak znalazł.")}</div>
        </div>
      </div>
    {:else}
      <div class="timeline">
        {#each months as m (m.key)}
          <section class="month">
            <header class="month-head">
              <span class="month-label">{m.label}</span>
              <span class="small faint">
                {m.items.length}
                {tn(m.items.length, "wpis|wpisy|wpisów")}{#if m.hours > 0}&nbsp;· {formatHours(m.hours)}{/if}
              </span>
            </header>
            {#each m.items as e (e.path)}
              {@const d = dayParts(entryDate(e))}
              {@const pics = photos(e)}
              {@const h = hours(e)}
              {@const text = snippet(e.body)}
              <div
                class="entry"
                class:selected={e.path === selectedPath}
                role="button"
                tabindex="0"
                onclick={() => open(e)}
                oncontextmenu={(ev) =>
                  openMenu(ev, objectMenu(e, { open: () => open(e), remove: () => remove(e.path, e.id) }))}
                onkeydown={(ev) => {
                  if (ev.key === "Enter") selectedPath = e.path;
                }}
              >
                <div class="rail">
                  <div class="date-badge" title={d.weekday}>
                    <span class="d num">{d.day}</span>
                    <span class="mo">{d.month}</span>
                  </div>
                  <span class="line"></span>
                </div>
                <div class="card entry-card">
                  <div class="entry-top">
                    <span class="entry-title">{e.title}</span>
                    {#if h}<span class="tag num">{formatHours(h)}</span>{/if}
                  </div>
                  {#if text}<p class="entry-text">{text}</p>{/if}
                  {#if pics.length > 0}
                    <div class="thumbs">
                      {#each pics.slice(0, 5) as p (p)}
                        <Thumb path={p} size={72} />
                      {/each}
                      {#if pics.length > 5}<span class="more small muted">+{pics.length - 5}</span>{/if}
                    </div>
                  {/if}
                </div>
              </div>
            {/each}
          </section>
        {/each}
      </div>
    {/if}
  </div>

  {#if selected}
    <aside class="card side">
      {#if layout.narrow}<BackBar label={t("Dziennik")} onback={() => (selectedPath = null)} />{/if}
      <LogDetail
        entry={selected}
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
  .log {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 16px;
    align-items: start;
  }

  .log.with-detail {
    grid-template-columns: minmax(0, 1fr) 380px;
  }

  .log.expanded {
    grid-template-columns: minmax(0, 1fr);
  }

  .log.expanded .main-col {
    display: none;
  }

  @media (max-width: 1080px) {
    .log.with-detail {
      grid-template-columns: minmax(0, 1fr);
    }

    .log.with-detail .main-col {
      display: none;
    }
  }

  .main-col {
    display: flex;
    flex-direction: column;
    gap: 12px;
    min-width: 0;
    max-width: 860px;
  }

  /* Szybki wpis */

  .composer {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 10px;
  }

  .title-in {
    flex: 1;
    min-width: 0;
  }

  /* Telefon: tytuł w pierwszej linii, data i przycisk pod nim. */
  @media (max-width: 720px) {
    .composer {
      flex-wrap: wrap;
    }

    .composer .metal-badge {
      display: none;
    }

    .title-in {
      flex-basis: 100%;
    }

    .date-in {
      flex: 1;
    }
  }

  .date-in {
    width: auto;
  }

  .summary {
    padding: 0 4px;
  }

  /* Oś czasu */

  .timeline {
    display: flex;
    flex-direction: column;
    gap: 18px;
  }

  .month-head {
    display: flex;
    align-items: baseline;
    gap: 10px;
    margin: 0 0 8px 4px;
  }

  .month-label {
    font-size: 13px;
    font-weight: 650;
    text-transform: capitalize;
    color: var(--metal-ink);
  }

  .entry {
    display: grid;
    grid-template-columns: 48px minmax(0, 1fr);
    gap: 12px;
    cursor: pointer;
  }

  .rail {
    display: flex;
    flex-direction: column;
    align-items: center;
  }

  .line {
    flex: 1;
    width: 2px;
    min-height: 10px;
    margin: 4px 0;
    border-radius: 1px;
    background: var(--line-strong);
  }

  .month .entry:last-child .line {
    visibility: hidden;
  }

  .date-badge {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    width: 46px;
    height: 46px;
    flex-shrink: 0;
    border: 1px solid var(--metal-border);
    border-radius: 8px;
    background: var(--metal);
    box-shadow: var(--metal-highlight);
    line-height: 1.1;
  }

  .date-badge .d {
    font-size: 17px;
    font-weight: 700;
  }

  .date-badge .mo {
    font-size: 10.5px;
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: var(--muted);
  }

  .entry-card {
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin-bottom: 10px;
    padding: 11px 14px;
    transition:
      border-color 0.12s,
      box-shadow 0.12s;
  }

  .entry:hover .entry-card {
    border-color: var(--metal-border);
    box-shadow: var(--shadow-raised);
  }

  .entry.selected .entry-card {
    border-color: var(--accent);
    box-shadow: 0 0 0 2px var(--accent-soft);
  }

  .entry-top {
    display: flex;
    align-items: center;
    gap: 10px;
  }

  .entry-title {
    flex: 1;
    min-width: 0;
    font-size: 14.5px;
    font-weight: 600;
  }

  .entry-text {
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
    margin: 0;
    color: var(--muted);
  }

  .thumbs {
    display: flex;
    align-items: center;
    gap: 6px;
    margin-top: 2px;
  }

  .more {
    padding: 0 4px;
  }

  .empty {
    padding: 40px 0;
    text-align: center;
  }

  .empty-card {
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 22px 20px;
  }

  .ph-title {
    font-weight: 600;
    color: var(--text);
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
