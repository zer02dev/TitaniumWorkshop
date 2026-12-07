<script lang="ts">
  import { untrack } from "svelte";
  import { backend, type ObjectBase, type ObjectData, type ObjectPatch } from "./api";
  import Icon from "./Icon.svelte";
  import { objectMenu, openMenu } from "./menu.svelte";
  import { baseOf, saveObject, trash } from "./saves.svelte";
  import TaskDetail from "./TaskDetail.svelte";
  import { follow, replaceSaved, upsert } from "./text";
  import {
    dotClass,
    dueDate,
    firstTaskStatus,
    formatDue,
    isDone,
    isOverdue,
    progress,
    statusLabel,
    taskColumns,
    taskStatus,
    type TaskStatus,
  } from "./tasks";
  import { compareText, errorText, t, tn } from "./i18n.svelte";
  import BackBar from "./BackBar.svelte";
  import { layout, onBack } from "./layout.svelte";
  import { settingsRequest } from "./settings.svelte";

  let {
    project,
    region,
    version,
    focus = null,
  }: {
    project: string;
    region: string;
    /** Rośnie przy każdej zmianie plików w vaulcie: wtedy przeładowujemy listę. */
    version: number;
    /** Prośba o otwarcie konkretnego zadania (np. po kliknięciu linku). */
    focus?: { path: string; n: number } | null;
  } = $props();

  let pendingFocus: string | null = null;

  function applyFocus() {
    if (pendingFocus && tasks.some((t) => t.path === pendingFocus)) {
      focusNew = false;
      selectedPath = pendingFocus;
      pendingFocus = null;
    }
  }

  $effect(() => {
    if (focus) {
      pendingFocus = focus.path;
      // Tylko nowa prośba: zmiana listy nie może znów otworzyć tamtego obiektu.
      untrack(applyFocus);
    }
  });

  type ViewMode = "kanban" | "list";

  let tasks = $state<ObjectData[]>([]);
  let loaded = $state(false);
  let error = $state<string | null>(null);
  let view = $state<ViewMode>((localStorage.getItem("tasks.view") as ViewMode) ?? "kanban");
  let selectedPath = $state<string | null>(null);
  // Na telefonie szczegóły zajmują cały ekran, a „wstecz” je zamyka.
  $effect(() => {
    if (layout.narrow && selectedPath) return onBack(() => (selectedPath = null));
  });
  let expanded = $state(localStorage.getItem("tasks.expanded") === "1");
  let focusNew = $state(false);
  let dragging = $state<string | null>(null);
  let dropTarget = $state<TaskStatus | null>(null);

  const selected = $derived(tasks.find((t) => t.path === selectedPath) ?? null);
  const columns = $derived(taskColumns());
  const order = (s: TaskStatus) => columns.findIndex((x) => x.key === s);
  const sorted = $derived(
    [...tasks].sort(
      (a, b) => order(taskStatus(a)) - order(taskStatus(b)) || compareText(a.title, b.title),
    ),
  );

  $effect(() => {
    localStorage.setItem("tasks.view", view);
  });

  $effect(() => {
    localStorage.setItem("tasks.expanded", expanded ? "1" : "0");
  });

  // Przeładowanie przy zmianie regionu albo plików w vaulcie.
  $effect(() => {
    void version;
    load(project, region);
  });

  // Zmiana regionu zamyka panel szczegółów.
  let lastRegion = "";
  $effect(() => {
    const key = `${project}/${region}`;
    if (key !== lastRegion) {
      lastRegion = key;
      selectedPath = null;
      loaded = false;
    }
  });

  async function load(p: string, r: string) {
    try {
      const list = await backend.list(p, r, "task");
      if (p === project && r === region) {
        selectedPath = follow(tasks, list, selectedPath);
        tasks = list;
        loaded = true;
        applyFocus();
      }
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

  async function create(status: TaskStatus = firstTaskStatus()) {
    const task = await run(() => backend.create(project, region, "task", t("Nowe zadanie"), status));
    if (!task) return;
    tasks = upsert(tasks, task);
    selectedPath = task.path;
    focusNew = true;
  }

  async function save(path: string, patch: ObjectPatch, base: ObjectBase) {
    const t = await saveObject(path, patch, base);
    if (!t) return;
    const next = replaceSaved(tasks, path, t);
    selectedPath = follow(tasks, next, selectedPath);
    tasks = next;
  }

  async function remove(path: string, id: string) {
    // Po błędzie obiekt nadal istnieje, więc zostaje na liście.
    if (!(await run(() => trash(path, id).then(() => true)))) return;
    tasks = tasks.filter((x) => x.id !== id);
    if (selectedPath === path) selectedPath = null;
  }

  function open(t: ObjectData) {
    focusNew = false;
    selectedPath = t.path;
  }

  function drop(status: TaskStatus) {
    const path = dragging;
    dragging = null;
    dropTarget = null;
    const t = tasks.find((x) => x.path === path);
    if (t && taskStatus(t) !== status) setStatus(t, status);
  }

  function setStatus(t: ObjectData, status: TaskStatus) {
    // Od razu przesuwamy kartę, zapis leci w tle.
    tasks = tasks.map((x) => (x.path === t.path ? { ...x, status } : x));
    save(t.path, { status }, baseOf(t, { status }));
  }

  const menuFor = (t: ObjectData) =>
    objectMenu(t, {
      open: () => open(t),
      remove: () => remove(t.path, t.id),
      status: { list: columns, current: taskStatus(t), set: (s) => setStatus(t, s) },
    });
</script>

{#snippet meta(task: ObjectData)}
  {@const p = progress(task)}
  {@const due = dueDate(task)}
  {#if p.total > 0}
    <span class="progress" title={t("Checklista")}>
      <span class="bar"><span style:width="{(p.done / p.total) * 100}%"></span></span>
      <span class="num">{p.done}/{p.total}</span>
    </span>
  {/if}
  {#if due}
    <span class="due" class:overdue={isOverdue(task)} title={t("Termin")}>
      <Icon name="calendar" size={12} />
      <span class="num">{formatDue(due)}</span>
    </span>
  {/if}
{/snippet}

<svelte:window
  onkeydown={(e) => {
    // Esc zwija szeroki panel (ale nie gdy Esc obsługuje pole tekstowe).
    const inField = e.target instanceof Element && e.target.closest("input, .ProseMirror");
    if (e.key === "Escape" && expanded && selected && !inField) {
      expanded = false;
    }
  }}
/>

<div class="tasks" class:with-detail={selected} class:expanded={selected && expanded}>
  <div class="main-col">
    <div class="toolbar">
      <div class="segmented">
        <button class="seg" class:active={view === "kanban"} onclick={() => (view = "kanban")}>
          <Icon name="kanban" size={14} /> {t("Tablica")}
        </button>
        <button class="seg" class:active={view === "list"} onclick={() => (view = "list")}>
          <Icon name="list" size={14} /> {t("Lista")}
        </button>
      </div>
      <span class="muted small num">{tn(tasks.length, "{n} zadanie|{n} zadania|{n} zadań")}</span>
      {#if view === "kanban"}
        <button class="btn columns-btn" title={t("Dodaj, zmień lub usuń kolumny tablicy")} onclick={() => (settingsRequest.section = "taskColumns")}>
          <Icon name="settings" size={14} /> {t("Kolumny")}
        </button>
      {/if}
      <button class="btn primary new" onclick={() => create()}>
        <Icon name="plus" size={14} /> {t("Nowe zadanie")}
      </button>
    </div>

    {#if error}
      <div class="alert small"><Icon name="warning" size={14} /> {error}</div>
    {/if}

    {#if !loaded}
      <div class="empty muted">{t("Wczytywanie…")}</div>
    {:else if view === "kanban"}
      <div class="board" style:--cols={columns.length}>
        {#each columns as s (s.key)}
          {@const col = sorted.filter((t) => taskStatus(t) === s.key)}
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
              <span class="status-dot {dotClass(s.key)}"></span>
              <span class="col-title">{s.label}</span>
              <span class="num faint">{col.length}</span>
              <button class="col-add" title={t("Dodaj zadanie")} onclick={() => create(s.key)}>
                <Icon name="plus" size={13} />
              </button>
            </header>
            <div class="cards">
              {#each col as t (t.path)}
                <div
                  class="task-card"
                  class:selected={t.path === selectedPath}
                  class:dragging={dragging === t.path}
                  role="listitem"
                  draggable="true"
                  ondragstart={(e) => {
                    dragging = t.path;
                    e.dataTransfer?.setData("text/plain", t.path);
                  }}
                  ondragend={() => {
                    dragging = null;
                    dropTarget = null;
                  }}
                >
                  <button class="card-btn" onclick={() => open(t)} oncontextmenu={(e) => openMenu(e, menuFor(t))}>
                    <span class="task-title" class:done={s.done}>{t.title}</span>
                    <span class="task-meta">{@render meta(t)}</span>
                  </button>
                </div>
              {/each}
            </div>
          </section>
        {/each}
      </div>
    {:else}
      <div class="card list">
        {#each sorted as t (t.path)}
          {@const st = taskStatus(t)}
          <button
            class="row"
            class:selected={t.path === selectedPath}
            onclick={() => open(t)}
            oncontextmenu={(e) => openMenu(e, menuFor(t))}
          >
            <span class="status-dot {dotClass(st)}"></span>
            <span class="task-title" class:done={isDone(t)}>{t.title}</span>
            <span class="task-meta">{@render meta(t)}</span>
            <span class="tag">{statusLabel(st)}</span>
          </button>
        {:else}
          <p class="empty-row muted">{t("Brak zadań w tym regionie.")}</p>
        {/each}
      </div>
    {/if}
  </div>

  {#if selected}
    <aside class="card side">
      {#if layout.narrow}<BackBar label={t("Zadania")} onback={() => (selectedPath = null)} />{/if}
      <TaskDetail
        task={selected}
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
  .tasks {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 16px;
    align-items: start;
  }

  .tasks.with-detail {
    grid-template-columns: minmax(0, 1fr) 320px;
  }

  .tasks.with-detail .board {
    grid-template-columns: repeat(var(--cols, 4), minmax(140px, 1fr));
  }

  /* Szeroki panel: zajmuje całą szerokość, tablica chowa się na ten czas. */
  .tasks.expanded {
    grid-template-columns: minmax(0, 1fr);
  }

  .tasks.expanded .main-col {
    display: none;
  }

  /* Małe okno: panel szczegółów zajmuje cały obszar zamiast ściskać listę obok. */
  @media (max-width: 1080px) {
    .tasks.with-detail {
      grid-template-columns: minmax(0, 1fr);
    }

    .tasks.with-detail .main-col {
      display: none;
    }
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

  .toolbar .new,
  .toolbar .columns-btn {
    margin-left: auto;
  }

  .toolbar .columns-btn + .new {
    margin-left: 0;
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

  /* Tablica */

  .board {
    display: grid;
    grid-template-columns: repeat(var(--cols, 4), minmax(190px, 1fr));
    gap: 10px;
    overflow-x: auto;
    padding-bottom: 4px;
  }

  .column {
    display: flex;
    flex-direction: column;
    min-height: 220px;
    border: 1px solid var(--line);
    border-radius: var(--radius);
    background: rgba(255, 255, 255, 0.45);
    transition:
      border-color 0.12s,
      background 0.12s;
  }

  .column.drop {
    border-color: var(--accent);
    background: var(--accent-soft);
  }

  .col-head {
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 8px 8px 8px 12px;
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

  .col-add {
    display: inline-flex;
    padding: 3px;
    border: 1px solid transparent;
    border-radius: 5px;
    background: none;
    color: var(--muted);
  }

  .col-add:hover {
    border-color: var(--line-strong);
    background: var(--surface);
    color: var(--text);
  }

  .cards {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 8px;
  }

  .task-card {
    border: 1px solid var(--line);
    border-radius: 7px;
    background: var(--surface);
    box-shadow: var(--shadow);
    transition:
      border-color 0.12s,
      box-shadow 0.12s;
  }

  .task-card:hover {
    border-color: var(--metal-border);
    box-shadow: var(--shadow-raised);
  }

  .task-card.selected {
    border-color: var(--accent);
    box-shadow: 0 0 0 2px var(--accent-soft);
  }

  .task-card.dragging {
    opacity: 0.45;
  }

  .card-btn {
    display: flex;
    flex-direction: column;
    gap: 7px;
    width: 100%;
    padding: 9px 10px;
    border: none;
    background: none;
    text-align: left;
    cursor: grab;
  }

  .task-title {
    font-weight: 550;
  }

  .task-title.done {
    color: var(--faint);
    text-decoration: line-through;
  }

  .task-meta {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px 10px;
    color: var(--muted);
    font-size: 11.5px;
  }

  .task-meta:empty {
    display: none;
  }

  .progress {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }

  .bar {
    width: 44px;
    height: 4px;
    border-radius: 2px;
    background: var(--line);
    overflow: hidden;
  }

  .bar span {
    display: block;
    height: 100%;
    background: var(--accent);
  }

  .due {
    display: inline-flex;
    align-items: center;
    gap: 4px;
  }

  .due.overdue {
    color: var(--danger);
    font-weight: 600;
  }

  /* Lista */

  .list .row {
    display: grid;
    grid-template-columns: auto 1fr auto 110px;
    align-items: center;
    gap: 12px;
    width: 100%;
    padding: 9px 14px;
    border: none;
    border-bottom: 1px solid var(--line);
    background: none;
    text-align: left;
  }

  .list .row:last-child {
    border-bottom: none;
  }

  .list .row:hover {
    background: var(--surface-sunken);
  }

  .list .row.selected {
    background: var(--accent-soft);
  }

  .list .tag {
    justify-self: start;
  }

  .empty-row {
    margin: 0;
    padding: 14px;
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

  /* Panel szczegółów */

  .side {
    position: sticky;
    top: 0;
    height: calc(100vh - 52px - 40px - 60px);
    min-height: 420px;
    overflow-y: auto;
  }
</style>
