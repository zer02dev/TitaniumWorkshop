<script lang="ts">
  import { untrack } from "svelte";
  // Założenia projektu (region = null) albo regionu: lista + dodawanie i edycja.
  import { backend, type ObjectBase, type ObjectData, type ObjectPatch } from "./api";
  import AssumptionEditor from "./AssumptionEditor.svelte";
  import Icon from "./Icon.svelte";
  import { objectMenu, openMenu } from "./menu.svelte";
  import { baseOf, saveObject, settle, trash } from "./saves.svelte";
  import { STATUSES, isActive, kindLabel, kindOf, sortAssumptions } from "./assumptions";
  import { formatMoney, linkSlug, toNumber } from "./plans";
  import { follow, replaceSaved, upsert } from "./text";
  import { errorText, i18n, t } from "./i18n.svelte";

  let {
    project,
    region,
    version,
    focus = null,
  }: {
    project: string;
    region: string | null;
    version: number;
    /** Prośba o otwarcie konkretnego założenia (np. po kliknięciu linku). */
    focus?: { path: string; n: number } | null;
  } = $props();

  let items = $state<ObjectData[]>([]);
  let error = $state<string | null>(null);
  let showInactive = $state(false);
  let openPath = $state<string | null>(null);
  let focusNew = $state(false);
  let pendingFocus: string | null = null;
  /** Świeżo zapisana nowa wersja: chwilowe podświetlenie na liście. */
  let justChanged = $state<string | null>(null);

  const active = $derived(sortAssumptions(items.filter(isActive)));
  const inactive = $derived(sortAssumptions(items.filter((a) => !isActive(a))));
  const opened = $derived(items.find((a) => a.path === openPath) ?? null);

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
    if (pendingFocus && items.some((a) => a.path === pendingFocus)) {
      const a = items.find((x) => x.path === pendingFocus);
      if (a && !isActive(a)) showInactive = true;
      focusNew = false;
      openPath = pendingFocus;
      pendingFocus = null;
    }
  }

  async function load(p: string, r: string | null) {
    try {
      const list = r ? await backend.list(p, r, "assumption") : await backend.listProject(p, "assumption");
      if (p !== project || r !== region) return;
      openPath = follow(items, list, openPath);
      items = list;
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

  async function createAssumption(title: string, fields: Record<string, unknown>): Promise<ObjectData | undefined> {
    return run(async () => {
      const a = region
        ? await backend.create(project, region, "assumption", title, "aktywne")
        : await backend.createProject(project, "assumption", title, "aktywne");
      return backend.update(a.path, { fields });
    });
  }

  async function add() {
    const a = await createAssumption(t("Nowe założenie"), { kind: "cel" });
    if (!a) return;
    items = upsert(items, a);
    focusNew = true;
    openPath = a.path;
  }

  async function save(path: string, patch: ObjectPatch, base: ObjectBase) {
    const a = await saveObject(path, patch, base);
    if (!a) return;
    const next = replaceSaved(items, path, a);
    openPath = follow(items, next, openPath);
    items = next;
  }

  let superseding = false;

  /** Nowa wersja: nowe brzmienie (i limit), wskazuje na starą; stara → "zmienione".
   *  Po zapisie panel się zamyka; podwójne kliknięcie nie tworzy dwóch wersji. */
  async function supersede(
    old: ObjectData,
    changes: { title: string; budget: number | null },
    original: { title: string; budget: number | null },
  ) {
    if (superseding || !isActive(old)) return;
    superseding = true;
    try {
      // Zapis tytułu zmienia nazwę pliku, a nowa wersja musi wskazywać aktualną.
      await settle();
      const current = await run(() => backend.read(old.path, old.id));
      if (!current) return;
      old = current;
      const fields: Record<string, unknown> = { kind: kindOf(old), supersedes: `[[${old.slug}]]` };
      const budget = changes.budget ?? (old.fields.budget !== undefined ? old.fields.budget : null);
      if (budget !== null) fields.budget = budget;
      const next = await createAssumption(changes.title, fields);
      if (!next) return;
      // Stara wersja wraca do brzmienia i limitu sprzed edycji (jeśli ktoś zmienił je na górze panelu).
      const restore: ObjectPatch = { status: "zmienione" };
      if (original.title && original.title !== old.title) restore.title = original.title;
      if (original.budget !== (toNumber(old.fields.budget) ?? null)) restore.fields = { budget: original.budget };
      const prev = await saveObject(old.path, restore, baseOf(old, restore));
      items = upsert(prev ? replaceSaved(items, old.path, prev) : items, next);
      openPath = null;
      justChanged = next.path;
      setTimeout(() => (justChanged = null), 2500);
    } finally {
      superseding = false;
    }
  }

  async function remove(path: string, id: string) {
    // Po błędzie obiekt nadal istnieje, więc zostaje na liście.
    if (!(await run(() => trash(path, id).then(() => true)))) return;
    items = items.filter((x) => x.id !== id);
    if (openPath === path) openPath = null;
  }

  function open(a: ObjectData) {
    focusNew = false;
    openPath = a.path;
  }

  const menuFor = (a: ObjectData) => objectMenu(a, { open: () => open(a), remove: () => remove(a.path, a.id) });

  const budgetOf = (a: ObjectData) => toNumber(a.fields.budget);
</script>

<section class="card">
  <div class="card-header">
    <Icon name="assumption" size={14} />
    {region ? t("Założenia regionu") : t("Założenia projektu")}
    <span class="count num">{active.length}</span>
    <button class="add" onclick={add} title={t("Dodaj założenie")}><Icon name="plus" size={13} /> {t("Dodaj")}</button>
  </div>

  {#if error}<p class="error small">{error}</p>{/if}

  {#each active as a (a.path)}
    {@const b = budgetOf(a)}
    <button
      class="assumption"
      class:fresh={justChanged === a.path}
      onclick={() => open(a)}
      oncontextmenu={(e) => openMenu(e, menuFor(a))}
    >
      <span class="kind"><span class="tag">{kindLabel(kindOf(a))}</span></span>
      <span class="title">{a.title}</span>
      {#if b !== null}<span class="meta small num">{t("limit {amount}", { amount: formatMoney(b) })}</span>{/if}
      <span class="chev faint"><Icon name="chevron" size={12} /></span>
    </button>
  {:else}
    <p class="empty-row muted">{t("Brak założeń. Zapisz cele, ograniczenia i decyzje: kliknij „Dodaj”.")}</p>
  {/each}

  {#if inactive.length > 0}
    <button class="toggle small muted" onclick={() => (showInactive = !showInactive)}>
      {showInactive ? t("Ukryj nieaktywne ({n})", { n: inactive.length }) : t("Pokaż nieaktywne ({n})", { n: inactive.length })}
    </button>
    {#if showInactive}
      {#each inactive as a (a.path)}
        <button class="assumption inactive" onclick={() => open(a)} oncontextmenu={(e) => openMenu(e, menuFor(a))}>
          <span class="kind"><span class="tag">{kindLabel(kindOf(a))}</span></span>
          <span class="title">{a.title}</span>
          <span class="meta small">{STATUSES.find((s) => s.key === a.status)?.label ?? a.status}</span>
          <span class="chev faint"><Icon name="chevron" size={12} /></span>
        </button>
      {/each}
    {/if}
  {/if}
</section>

{#if opened}
  {@const sup = linkSlug(typeof opened.fields.supersedes === "string" ? opened.fields.supersedes : null)}
  <AssumptionEditor
    assumption={opened}
    supersededTitle={items.find((a) => a.slug === sup)?.title ?? null}
    autofocus={focusNew}
    onsave={save}
    onsupersede={(changes, original) => supersede(opened, changes, original)}
    onremove={() => remove(opened.path, opened.id)}
    onclose={() => (openPath = null)}
  />
{/if}

<style>
  .add {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    margin-left: 8px;
    padding: 2px 8px;
    border: 1px solid var(--line-strong);
    border-radius: 5px;
    background: var(--surface);
    color: var(--text);
    font-size: 12px;
    font-weight: 500;
  }

  .add:hover {
    border-color: var(--accent);
  }

  .assumption {
    display: grid;
    grid-template-columns: 112px 1fr auto 14px;
    align-items: center;
    gap: 12px;
    width: 100%;
    padding: 9px 14px;
    border: none;
    border-top: 1px solid var(--line);
    background: none;
    text-align: left;
  }

  .card-header + .assumption,
  .error + .assumption {
    border-top: none;
  }

  .assumption:hover {
    background: var(--surface-sunken);
  }

  .assumption.fresh {
    background: #eef6f0;
    transition: background 0.6s;
  }

  .assumption .title {
    font-weight: 500;
  }

  .assumption.inactive .title {
    color: var(--faint);
    text-decoration: line-through;
  }

  .meta {
    color: var(--muted);
  }

  .chev {
    display: inline-flex;
  }

  .toggle {
    display: block;
    width: 100%;
    padding: 6px 14px;
    border: none;
    border-top: 1px solid var(--line);
    background: none;
    text-align: left;
  }

  .toggle:hover {
    color: var(--text);
  }

  .empty-row {
    margin: 0;
    padding: 12px 14px;
  }

  .error {
    margin: 0;
    padding: 8px 14px;
    color: var(--danger);
  }
</style>
