<script lang="ts">
  import { untrack } from "svelte";
  import { backend, type ObjectBase, type ObjectData, type ObjectPatch } from "./api";
  import Icon from "./Icon.svelte";
  import { objectMenu, openMenu } from "./menu.svelte";
  import { baseOf, saveObject, settle, trash } from "./saves.svelte";
  import PlanDetail from "./PlanDetail.svelte";
  import {
    PLAN_STATUSES,
    chosen,
    costEstimate,
    decisionBody,
    formatMoney,
    isTaskGone,
    linkSlug,
    planStatus,
    stepToField,
    steps,
    variants,
    type PlanStatus,
    type Step,
  } from "./plans";
  import { firstTaskStatus, isDone } from "./tasks";
  import { follow, replaceSaved, upsert } from "./text";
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

  let plans = $state<ObjectData[]>([]);
  let tasks = $state<ObjectData[]>([]);
  /** Nazwy obiektów z całego projektu: zadanie mogło trafić do innego regionu. */
  let slugs = $state.raw(new Set<string>());
  let loaded = $state(false);
  let error = $state<string | null>(null);
  let busy = $state(false);
  let selectedPath = $state<string | null>(null);
  // Na telefonie szczegóły zajmują cały ekran, a „wstecz” je zamyka.
  $effect(() => {
    if (layout.narrow && selectedPath) return onBack(() => (selectedPath = null));
  });
  let focusNew = $state(false);
  // Plan ma dużo treści, więc domyślnie otwiera się szeroko.
  let expanded = $state(localStorage.getItem("plans.expanded") !== "0");
  let showRejected = $state(false);
  let dragging = $state<string | null>(null);
  let dropTarget = $state<PlanStatus | null>(null);
  let pendingFocus: string | null = null;

  const selected = $derived(plans.find((p) => p.path === selectedPath) ?? null);
  const rejected = $derived(plans.filter((p) => planStatus(p) === "odrzucone"));
  const columns = $derived(PLAN_STATUSES.filter((s) => s.key !== "odrzucone" || showRejected));
  const taskBySlug = $derived(new Map(tasks.map((t) => [t.slug.toLowerCase(), t])));

  $effect(() => {
    localStorage.setItem("plans.expanded", expanded ? "1" : "0");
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
    if (pendingFocus && plans.some((p) => p.path === pendingFocus)) {
      focusNew = false;
      selectedPath = pendingFocus;
      const p = plans.find((x) => x.path === pendingFocus);
      if (p && planStatus(p) === "odrzucone") showRejected = true;
      pendingFocus = null;
    }
  }

  async function load(p: string, r: string) {
    try {
      const [pl, tk, refs] = await Promise.all([
        backend.list(p, r, "plan"),
        backend.list(p, r, "task"),
        backend.projectObjects(p),
      ]);
      if (p !== project || r !== region) return;
      selectedPath = follow(plans, pl, selectedPath);
      plans = pl;
      tasks = tk;
      slugs = new Set(refs.map((o) => o.slug.toLowerCase()));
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

  async function create(status: PlanStatus = "pomysl") {
    const p = await run(() => backend.create(project, region, "plan", t("Nowy plan"), status));
    if (!p) return;
    plans = upsert(plans, p);
    selectedPath = p.path;
    focusNew = true;
  }

  async function save(path: string, patch: ObjectPatch, base: ObjectBase) {
    const p = await saveObject(path, patch, base);
    if (!p) return;
    const next = replaceSaved(plans, path, p);
    selectedPath = follow(plans, next, selectedPath);
    plans = next;
  }

  async function remove(path: string, id: string) {
    // Po błędzie obiekt nadal istnieje, więc zostaje na liście.
    if (!(await run(() => trash(path, id).then(() => true)))) return;
    plans = plans.filter((x) => x.id !== id);
    if (selectedPath === path) selectedPath = null;
  }

  /** Każdy krok bez zadania → nowe zadanie z linkiem do planu. */
  async function createTasks(plan: ObjectData) {
    busy = true;
    await run(async () => {
      // Zapis tytułu zmienia nazwę pliku, a linki muszą wskazywać aktualną.
      await settle();
      plan = await backend.read(plan.path, plan.id);
      const old = steps(plan);
      const next: Step[] = [];
      const created: ObjectData[] = [];
      for (const s of old) {
        if (s.task) {
          next.push(s);
          continue;
        }
        const t = await backend.create(project, region, "task", s.title, firstTaskStatus());
        const linked = await backend.update(t.path, { fields: { plan: `[[${plan.slug}]]` } });
        created.push(linked);
        next.push({ ...s, task: `[[${t.slug}]]` });
      }
      // Nowe zadanie może dostać nazwę usuniętego: stary krok nie może teraz na nie wskazywać.
      const fresh = new Set(created.map((t) => t.slug.toLowerCase()));
      const keep = next.filter((s, i) => !old[i].task || !fresh.has(linkSlug(s.task)?.toLowerCase() ?? ""));
      // Etap zmienia tylko użytkownik: zadania nie oznaczają, że plan jest gotowy.
      const patch: ObjectPatch = { fields: { steps: keep.map(stepToField) } };
      const updated = await saveObject(plan.path, patch, baseOf(plan, patch));
      if (updated) plans = replaceSaved(plans, plan.path, updated);
      tasks = created.reduce((acc, t) => upsert(acc, t), tasks);
      slugs = new Set([...slugs, ...fresh]);
    });
    busy = false;
  }

  /** Wybrany wariant → założenie "decyzja" w regionie, połączone z planem. */
  async function recordDecision(plan: ObjectData) {
    const pick = chosen(plan);
    if (!pick) return;
    busy = true;
    await run(async () => {
      // Zapis tytułu zmienia nazwę pliku, a linki muszą wskazywać aktualną.
      await settle();
      plan = await backend.read(plan.path, plan.id);
      const a = await backend.create(project, region, "assumption", pick, "aktywne");
      await backend.update(a.path, {
        body: decisionBody(plan),
        fields: {
          kind: "decyzja",
          plan: `[[${plan.slug}]]`,
          decided: new Date().toISOString().slice(0, 10),
        },
      });
      const patch: ObjectPatch = { fields: { decision: `[[${a.slug}]]` } };
      if (planStatus(plan) === "pomysl" || planStatus(plan) === "research") patch.status = "decyzja";
      const updated = await saveObject(plan.path, patch, baseOf(plan, patch));
      if (updated) plans = replaceSaved(plans, plan.path, updated);
    });
    busy = false;
  }

  function drop(status: PlanStatus) {
    const path = dragging;
    dragging = null;
    dropTarget = null;
    const p = plans.find((x) => x.path === path);
    if (p && planStatus(p) !== status) setStatus(p, status);
  }

  function setStatus(p: ObjectData, status: PlanStatus) {
    plans = plans.map((x) => (x.path === p.path ? { ...x, status } : x));
    save(p.path, { status }, baseOf(p, { status }));
  }

  function open(p: ObjectData) {
    focusNew = false;
    selectedPath = p.path;
  }

  const menuFor = (p: ObjectData) =>
    objectMenu(p, {
      open: () => open(p),
      remove: () => remove(p.path, p.id),
      status: { list: PLAN_STATUSES, current: planStatus(p), set: (s) => setStatus(p, s) },
    });

  function stepProgress(p: ObjectData): { done: number; total: number } {
    const linked = steps(p).filter((s) => s.task && !isTaskGone(s, slugs));
    const done = linked.filter((s) => {
      const t = taskBySlug.get(linkSlug(s.task)?.toLowerCase() ?? "");
      return t && isDone(t);
    }).length;
    return { done, total: linked.length };
  }
</script>

<svelte:window
  onkeydown={(e) => {
    const inField = e.target instanceof Element && e.target.closest("input, select, .ProseMirror");
    if (e.key === "Escape" && expanded && selected && !inField) expanded = false;
  }}
/>

<div class="plans" class:with-detail={selected} class:expanded={selected && expanded}>
  <div class="main-col">
    <div class="toolbar">
      <span class="muted small num">{tn(plans.length, "{n} plan|{n} plany|{n} planów")}</span>
      {#if rejected.length > 0}
        <button class="link-btn small" onclick={() => (showRejected = !showRejected)}>
          {showRejected ? t("Ukryj odrzucone ({n})", { n: rejected.length }) : t("Pokaż odrzucone ({n})", { n: rejected.length })}
        </button>
      {/if}
      <button class="btn primary new" onclick={() => create()}>
        <Icon name="plus" size={14} /> {t("Nowy plan")}
      </button>
    </div>

    {#if error}
      <div class="alert small"><Icon name="warning" size={14} /> {error}</div>
    {/if}

    {#if !loaded}
      <div class="empty muted">{t("Wczytywanie…")}</div>
    {:else}
      <div class="board" style:--cols={columns.length}>
        {#each columns as s (s.key)}
          {@const col = plans
            .filter((p) => planStatus(p) === s.key)
            .sort((a, b) => compareText(a.title, b.title))}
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
              {#if s.key !== "odrzucone"}
                <button class="col-add" title={t("Dodaj plan")} onclick={() => create(s.key)}>
                  <Icon name="plus" size={13} />
                </button>
              {/if}
            </header>
            <div class="cards">
              {#each col as p (p.path)}
                {@const cost = costEstimate(p)}
                {@const vcount = variants(p).length}
                {@const pick = chosen(p)}
                {@const prog = stepProgress(p)}
                <div
                  class="plan-card"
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
                    <span class="plan-title" class:rejected={s.key === "odrzucone"}>{p.title}</span>
                    {#if pick}
                      <span class="pick-line"><Icon name="check" size={11} /> {pick}</span>
                    {/if}
                    <span class="plan-meta">
                      {#if cost !== null}<span class="num">{formatMoney(cost)}</span>{/if}
                      {#if vcount > 0 && !pick}
                        <span>{tn(vcount, "{n} wariant|{n} warianty|{n} wariantów")}</span>
                      {/if}
                      {#if prog.total > 0}
                        <span class="progress" title={t("Zadania z planu")}>
                          <span class="bar"><span style:width="{(prog.done / prog.total) * 100}%"></span></span>
                          <span class="num">{prog.done}/{prog.total}</span>
                        </span>
                      {/if}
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
      {#if layout.narrow}<BackBar label={t("Planowanie")} onback={() => (selectedPath = null)} />{/if}
      <PlanDetail
        plan={selected}
        {tasks}
        {slugs}
        {busy}
        autofocus={focusNew}
        {expanded}
        ontoggleexpand={() => (expanded = !expanded)}
        onsave={save}
        onremove={() => remove(selected.path, selected.id)}
        onclose={() => (selectedPath = null)}
        oncreatetasks={() => createTasks(selected)}
        onrecorddecision={() => recordDecision(selected)}
      />
    </aside>
  {/if}
</div>

<style>
  .plans {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 16px;
    align-items: start;
  }

  .plans.with-detail {
    grid-template-columns: minmax(0, 1fr) 360px;
  }

  .plans.expanded {
    grid-template-columns: minmax(0, 1fr);
  }

  .plans.expanded .main-col {
    display: none;
  }

  /* Małe okno: panel szczegółów zajmuje cały obszar zamiast ściskać listę obok. */
  @media (max-width: 1080px) {
    .plans.with-detail {
      grid-template-columns: minmax(0, 1fr);
    }

    .plans.with-detail .main-col {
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
    min-height: 32px;
  }

  .toolbar .new {
    margin-left: auto;
  }

  .link-btn {
    border: none;
    background: none;
    padding: 0;
    color: var(--accent);
  }

  .board {
    display: grid;
    grid-template-columns: repeat(var(--cols), minmax(150px, 1fr));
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

  .plan-card {
    border: 1px solid var(--line);
    border-radius: 7px;
    background: var(--surface);
    box-shadow: var(--shadow);
    transition:
      border-color 0.12s,
      box-shadow 0.12s;
  }

  .plan-card:hover {
    border-color: var(--metal-border);
    box-shadow: var(--shadow-raised);
  }

  .plan-card.selected {
    border-color: var(--accent);
    box-shadow: 0 0 0 2px var(--accent-soft);
  }

  .plan-card.dragging {
    opacity: 0.45;
  }

  .card-btn {
    display: flex;
    flex-direction: column;
    gap: 6px;
    width: 100%;
    padding: 9px 10px;
    border: none;
    background: none;
    text-align: left;
    cursor: grab;
  }

  .plan-title {
    font-weight: 550;
  }

  .plan-title.rejected {
    color: var(--faint);
    text-decoration: line-through;
  }

  .pick-line {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    align-self: flex-start;
    padding: 1px 6px;
    border-radius: 4px;
    background: #eef6f0;
    color: #3f7550;
    font-size: 11.5px;
    font-weight: 600;
  }

  .plan-meta {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px 10px;
    color: var(--muted);
    font-size: 11.5px;
  }

  .plan-meta:empty {
    display: none;
  }

  .progress {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }

  .bar {
    width: 40px;
    height: 4px;
    border-radius: 2px;
    background: var(--line);
    overflow: hidden;
  }

  .bar span {
    display: block;
    height: 100%;
    background: #4c8a5f;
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
