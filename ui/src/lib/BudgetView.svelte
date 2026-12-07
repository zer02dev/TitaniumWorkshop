<script lang="ts">
  import { untrack } from "svelte";
  import { currencySymbol } from "./settings.svelte";
  import { backend, type ObjectBase, type ObjectData, type ObjectPatch, type ObjectRef } from "./api";
  import ExpenseDetail from "./ExpenseDetail.svelte";
  import Icon from "./Icon.svelte";
  import { objectMenu, openMenu } from "./menu.svelte";
  import { baseOf, saveObject, trash } from "./saves.svelte";
  import LimitBar from "./LimitBar.svelte";
  import { getLinkContext } from "./links";
  import { EXPENSE_CATEGORIES, budgetTotals, findLimit, ledger } from "./budget";
  import { formatMoney, toNumber } from "./plans";
  import { today } from "./log";
  import { follow, replaceSaved, upsert } from "./text";
  import { errorText, t, tn } from "./i18n.svelte";
  import BackBar from "./BackBar.svelte";
  import { layout, onBack } from "./layout.svelte";

  let {
    project,
    region,
    regionTitle,
    version,
    focus = null,
  }: {
    project: string;
    region: string;
    regionTitle: string;
    version: number;
    focus?: { path: string; n: number } | null;
  } = $props();

  const links = getLinkContext();

  let expenses = $state<ObjectData[]>([]);
  let parts = $state<ObjectData[]>([]);
  let assumptions = $state<ObjectData[]>([]);
  let loaded = $state(false);
  let error = $state<string | null>(null);
  let selectedPath = $state<string | null>(null);
  // Na telefonie szczegóły zajmują cały ekran, a „wstecz” je zamyka.
  $effect(() => {
    if (layout.narrow && selectedPath) return onBack(() => (selectedPath = null));
  });
  let focusNew = $state(false);
  let pendingFocus: string | null = null;

  // Szybkie dodawanie wydatku
  let newTitle = $state("");
  let newAmount = $state("");
  let newCategory = $state("uslugi");
  let newDate = $state(today());

  const selected = $derived(expenses.find((e) => e.path === selectedPath) ?? null);
  const totals = $derived(budgetTotals(expenses, parts));
  const rows = $derived(ledger(expenses, parts));
  const limit = $derived(findLimit(assumptions));
  const maxCat = $derived(Math.max(1, ...totals.byCategory.map((c) => c.value)));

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
    if (pendingFocus && expenses.some((e) => e.path === pendingFocus)) {
      focusNew = false;
      selectedPath = pendingFocus;
      pendingFocus = null;
    }
  }

  async function load(p: string, r: string) {
    try {
      const [ex, pa, as] = await Promise.all([
        backend.list(p, r, "expense"),
        backend.list(p, r, "part"),
        backend.list(p, r, "assumption"),
      ]);
      if (p !== project || r !== region) return;
      selectedPath = follow(expenses, ex, selectedPath);
      expenses = ex;
      parts = pa;
      assumptions = as;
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

  async function add() {
    const title = newTitle.trim();
    if (!title) return;
    const value = toNumber(newAmount);
    const created = await run(async () => {
      const e = await backend.create(project, region, "expense", title);
      return backend.update(e.path, {
        fields: { amount: value, date: newDate || today(), category: newCategory },
      });
    });
    if (!created) return;
    expenses = upsert(expenses, created);
    newTitle = "";
    newAmount = "";
    newDate = today();
  }

  async function save(path: string, patch: ObjectPatch, base: ObjectBase) {
    const e = await saveObject(path, patch, base);
    if (!e) return;
    const next = replaceSaved(expenses, path, e);
    selectedPath = follow(expenses, next, selectedPath);
    expenses = next;
  }

  async function remove(path: string, id: string) {
    // Po błędzie obiekt nadal istnieje, więc zostaje na liście.
    if (!(await run(() => trash(path, id).then(() => true)))) return;
    expenses = expenses.filter((x) => x.id !== id);
    if (selectedPath === path) selectedPath = null;
  }

  function openRow(r: (typeof rows)[number]) {
    if (r.kind === "expense") {
      focusNew = false;
      selectedPath = r.obj.path;
    } else {
      links?.openRef(asRef(r.obj));
    }
  }

  /** Limit regionu zapisujemy jako założenie "ograniczenie" z polem budget. */
  async function setLimit(value: number) {
    const title = t("Budżet regionu {region}: {amount}", { region: regionTitle, amount: formatMoney(value) });
    await run(async () => {
      if (limit) {
        const renamed = /^(Budżet|Budget)\b|budget:/.test(limit.obj.title) ? title : undefined;
        const patch = { title: renamed, fields: { budget: value } };
        await saveObject(limit.obj.path, patch, baseOf(limit.obj, patch));
      } else {
        const a = await backend.create(project, region, "assumption", title, "aktywne");
        await backend.update(a.path, { fields: { kind: "ograniczenie", budget: value } });
      }
    });
    await load(project, region);
  }

  const asRef = (o: ObjectData): ObjectRef => ({
    id: o.id,
    object_type: o.object_type,
    title: o.title,
    status: o.status,
    kind: null,
    region: o.region ?? region,
    slug: o.slug,
    path: o.path,
  });

  function shortDate(iso: string): string {
    if (!iso) return "–";
    const [y, m, d] = iso.split("-");
    return `${d}.${m}.${y}`;
  }
</script>

<div class="budget" class:with-detail={selected}>
  <div class="main-col">
    <!-- Podsumowanie -->
    <div class="card summary">
      <div class="numbers">
        <div class="num-block">
          <span class="lbl">{t("Wydane")}</span>
          <span class="val num">{formatMoney(totals.spent) || formatMoney(0)}</span>
          <span class="sub small muted">
            {t("części {parts} · inne {other}", { parts: formatMoney(totals.partsSpent) || formatMoney(0), other: formatMoney(totals.expenses) || formatMoney(0) })}
          </span>
        </div>
        <div class="num-block">
          <span class="lbl">{t("Części do kupienia")}</span>
          <span class="val num muted">{formatMoney(totals.toBuy) || formatMoney(0)}</span>
        </div>
        <div class="num-block">
          <span class="lbl">{t("Razem z planowanymi")}</span>
          <span class="val num">{formatMoney(totals.forecast) || formatMoney(0)}</span>
        </div>
      </div>
      <div class="limit-box">
        <LimitBar
          spent={totals.spent}
          toBuy={totals.toBuy}
          limit={limit?.value ?? null}
          label={t("Limit regionu")}
          onsetlimit={setLimit}
        />
      </div>
    </div>

    <!-- Szybki wydatek -->
    <form
      class="card quick"
      onsubmit={(e) => {
        e.preventDefault();
        add();
      }}
    >
      <span class="metal-badge"><Icon name="expense" size={15} /></span>
      <input class="input q-title" bind:value={newTitle} placeholder={t("Nowy wydatek, np. Hamownia, klucz dynamometryczny")} />
      <span class="money">
        <input class="input num" inputmode="decimal" bind:value={newAmount} placeholder="0" />
        <span class="unit">{currencySymbol()}</span>
      </span>
      <select class="input q-cat" bind:value={newCategory}>
        {#each EXPENSE_CATEGORIES as c (c.key)}<option value={c.key}>{c.label}</option>{/each}
      </select>
      <input class="input q-date" type="date" bind:value={newDate} />
      <button class="btn primary" type="submit" disabled={!newTitle.trim()}><Icon name="plus" size={14} /> {t("Dodaj")}</button>
    </form>

    {#if error}
      <div class="alert small"><Icon name="warning" size={14} /> {error}</div>
    {/if}

    {#if !loaded}
      <div class="empty muted">{t("Wczytywanie…")}</div>
    {:else}
      <div class="columns">
        <!-- Lista: wydatki + opłacone części -->
        <section class="card ledger">
          <div class="card-header">
            <Icon name="list" size={14} /> {t("Historia wydatków")}
            <span class="count num">{rows.length}</span>
          </div>
          {#each rows as r (r.obj.path)}
            <div
              class="row"
              class:selected={r.obj.path === selectedPath}
              role="button"
              tabindex="0"
              onclick={() => openRow(r)}
              oncontextmenu={(e) =>
                openMenu(
                  e,
                  // Część usuwa się w module Części, a nie w budżecie.
                  objectMenu(r.obj, {
                    open: () => openRow(r),
                    remove: r.kind === "expense" ? () => remove(r.obj.path, r.obj.id) : undefined,
                  }),
                )}
              onkeydown={(e) => e.key === "Enter" && openRow(r)}
            >
              <span class="date num small muted">{shortDate(r.date)}</span>
              <span class="name">
                <span class="name-title">{r.title}</span>
                <span class="name-sub">
                  {#if r.kind === "part"}<Icon name="part" size={11} />{/if}
                  {r.category}{#if r.vendor}&nbsp;· {r.vendor}{/if}
                </span>
              </span>
              <span class="amount num">{r.amount === null ? "–" : formatMoney(r.amount)}</span>
            </div>
          {:else}
            <p class="empty-row muted">{t("Brak wydatków. Dodaj pierwszy powyżej albo oznacz części jako zamówione.")}</p>
          {/each}
        </section>

        <!-- Podział na kategorie -->
        <section class="card cats">
          <div class="card-header"><Icon name="panel" size={14} /> {t("Na co idą pieniądze")}</div>
          <div class="cat-list">
            {#each totals.byCategory as c (c.label)}
              <div class="cat">
                <div class="cat-top">
                  <span>{c.label}</span>
                  <span class="num strong">{formatMoney(c.value)}</span>
                </div>
                <div class="cat-bar"><span style:width="{(c.value / maxCat) * 100}%"></span></div>
              </div>
            {:else}
              <p class="small muted">{t("Pojawi się, gdy dodasz wydatki.")}</p>
            {/each}
          </div>
          <p class="small faint note">
            {tn(expenses.length, "{n} wydatek|{n} wydatki|{n} wydatków")} · {t("części liczone, gdy są zamówione, dostarczone albo zamontowane")}
          </p>
        </section>
      </div>
    {/if}
  </div>

  {#if selected}
    <aside class="card side">
      {#if layout.narrow}<BackBar label={t("Budżet")} onback={() => (selectedPath = null)} />{/if}
      <ExpenseDetail
        expense={selected}
        autofocus={focusNew}
        onsave={save}
        onremove={() => remove(selected.path, selected.id)}
        onclose={() => (selectedPath = null)}
      />
    </aside>
  {/if}
</div>

<style>
  .budget {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 16px;
    align-items: start;
  }

  .budget.with-detail {
    grid-template-columns: minmax(0, 1fr) 360px;
  }

  @media (max-width: 1080px) {
    .budget.with-detail {
      grid-template-columns: minmax(0, 1fr);
    }

    .budget.with-detail .main-col {
      display: none;
    }
  }

  .main-col {
    display: flex;
    flex-direction: column;
    gap: 12px;
    min-width: 0;
  }

  /* Podsumowanie */

  .summary {
    display: grid;
    grid-template-columns: minmax(0, 1.4fr) minmax(260px, 1fr);
    gap: 0;
  }

  .numbers {
    display: flex;
    flex-wrap: wrap;
  }

  .num-block {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 12px 18px;
    border-right: 1px solid var(--line);
  }

  .lbl {
    font-size: 11px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--faint);
  }

  .val {
    font-size: 20px;
    font-weight: 700;
  }

  .val.muted {
    color: var(--muted);
  }

  .limit-box {
    padding: 10px 16px;
    background: var(--surface-sunken);
    border-radius: 0 var(--radius) var(--radius) 0;
  }

  /* Szybki wydatek */

  .quick {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    padding: 10px;
  }

  .q-title {
    flex: 1;
    min-width: 200px;
  }

  .money {
    position: relative;
    display: flex;
    width: 110px;
  }

  .money .input {
    padding-right: 26px;
    text-align: right;
  }

  .unit {
    position: absolute;
    right: 8px;
    top: 50%;
    transform: translateY(-50%);
    color: var(--faint);
    font-size: 12px;
  }

  .q-cat,
  .q-date {
    width: auto;
  }

  /* Kolumny */

  .columns {
    display: grid;
    grid-template-columns: minmax(0, 1.6fr) minmax(240px, 1fr);
    gap: 12px;
    align-items: start;
  }

  @media (max-width: 1180px) {
    .columns,
    .summary {
      grid-template-columns: minmax(0, 1fr);
    }

    .limit-box {
      border-radius: 0 0 var(--radius) var(--radius);
    }
  }

  .ledger .row {
    display: grid;
    grid-template-columns: 82px minmax(0, 1fr) auto;
    align-items: center;
    gap: 10px;
    padding: 8px 14px;
    border-bottom: 1px solid var(--line);
    cursor: pointer;
  }

  .ledger .row:last-child {
    border-bottom: none;
  }

  .ledger .row:hover {
    background: var(--surface-sunken);
  }

  .ledger .row.selected {
    background: var(--accent-soft);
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
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-size: 11.5px;
    color: var(--muted);
  }

  .amount {
    font-weight: 650;
  }

  .empty-row {
    margin: 0;
    padding: 14px;
  }

  .cat-list {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 12px 14px 4px;
  }

  .cat-top {
    display: flex;
    justify-content: space-between;
    gap: 10px;
    margin-bottom: 4px;
  }

  .strong {
    font-weight: 650;
  }

  .cat-bar {
    height: 6px;
    border-radius: 3px;
    background: var(--surface-sunken);
    overflow: hidden;
  }

  .cat-bar span {
    display: block;
    height: 100%;
    border-radius: 3px;
    background: linear-gradient(90deg, #8b96a1, #5f6b76);
  }

  .note {
    margin: 0;
    padding: 6px 14px 12px;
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
