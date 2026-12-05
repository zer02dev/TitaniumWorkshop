<script lang="ts">
  // Karta budżetu na panelu projektu: wydatki ze wszystkich regionów vs limit projektu.
  import { backend, type ObjectData } from "./api";
  import Icon from "./Icon.svelte";
  import LimitBar from "./LimitBar.svelte";
  import { budgetTotals, findLimit, type BudgetTotals } from "./budget";
  import { formatMoney } from "./plans";
  import { baseOf, saveObject } from "./saves.svelte";
  import { errorText, t } from "./i18n.svelte";

  let {
    project,
    regions,
    version,
    onopenregion,
  }: {
    project: string;
    regions: { slug: string; title: string }[];
    version: number;
    onopenregion: (slug: string) => void;
  } = $props();

  let perRegion = $state<{ slug: string; title: string; totals: BudgetTotals }[]>([]);
  let assumptions = $state<ObjectData[]>([]);
  let error = $state<string | null>(null);

  const all = $derived(
    perRegion.reduce(
      (acc, r) => ({ spent: acc.spent + r.totals.spent, toBuy: acc.toBuy + r.totals.toBuy }),
      { spent: 0, toBuy: 0 },
    ),
  );
  const limit = $derived(findLimit(assumptions));
  const maxSpent = $derived(Math.max(1, ...perRegion.map((r) => r.totals.spent + r.totals.toBuy)));

  $effect(() => {
    void version;
    load(project, regions);
  });

  async function load(p: string, rs: { slug: string; title: string }[]) {
    try {
      const results = await Promise.all(
        rs.map(async (r) => {
          const [ex, pa] = await Promise.all([backend.list(p, r.slug, "expense"), backend.list(p, r.slug, "part")]);
          return { slug: r.slug, title: r.title, totals: budgetTotals(ex, pa) };
        }),
      );
      const as = await backend.listProject(p, "assumption");
      if (p !== project) return;
      perRegion = results;
      assumptions = as;
    } catch (e) {
      error = errorText(e);
    }
  }

  async function setLimit(value: number) {
    const title = t("Budżet całkowity {amount}", { amount: formatMoney(value) });
    try {
      if (limit) {
        const renamed = /^(Budżet|Total budget)\b/.test(limit.obj.title) ? title : undefined;
        const patch = { title: renamed, fields: { budget: value } };
        await saveObject(limit.obj.path, patch, baseOf(limit.obj, patch));
      } else {
        const a = await backend.createProject(project, "assumption", title, "aktywne");
        await backend.update(a.path, { fields: { kind: "ograniczenie", budget: value } });
      }
      await load(project, regions);
    } catch (e) {
      error = errorText(e);
    }
  }
</script>

<section class="card budget">
  <div class="card-header">
    <Icon name="expense" size={14} /> {t("Budżet projektu")}
    <span class="count num">{t("{amount} wydane", { amount: formatMoney(all.spent) || formatMoney(0) })}</span>
  </div>
  <div class="body">
    <LimitBar spent={all.spent} toBuy={all.toBuy} limit={limit?.value ?? null} label={t("Limit projektu")} onsetlimit={setLimit} />
    {#if error}<p class="small error">{error}</p>{/if}
    {#if perRegion.some((r) => r.totals.forecast > 0)}
      <div class="regions">
        {#each perRegion.filter((r) => r.totals.forecast > 0) as r (r.slug)}
          <button class="region" onclick={() => onopenregion(r.slug)}>
            <span class="r-title">{r.title}</span>
            <span class="r-bar">
              <span class="spent" style:width="{(r.totals.spent / maxSpent) * 100}%"></span>
              <span class="planned" style:width="{(r.totals.toBuy / maxSpent) * 100}%"></span>
            </span>
            <span class="r-val num">{formatMoney(r.totals.spent) || formatMoney(0)}</span>
          </button>
        {/each}
      </div>
      <div class="legend small muted">
        <span><span class="dot spent"></span> {t("wydane")}</span>
        <span><span class="dot planned"></span> {t("części do kupienia")}</span>
      </div>
    {/if}
  </div>
</section>

<style>
  .body {
    display: flex;
    flex-direction: column;
    gap: 14px;
    padding: 12px 14px 14px;
  }

  .regions {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .region {
    display: grid;
    grid-template-columns: 130px minmax(0, 1fr) 100px;
    align-items: center;
    gap: 10px;
    padding: 4px 6px;
    border: 1px solid transparent;
    border-radius: 6px;
    background: none;
    text-align: left;
  }

  .region:hover {
    border-color: var(--line-strong);
    background: var(--surface-sunken);
  }

  .r-title {
    font-weight: 550;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .r-bar {
    display: flex;
    height: 8px;
    border-radius: 4px;
    background: var(--surface-sunken);
    overflow: hidden;
  }

  .r-val {
    text-align: right;
    font-weight: 650;
  }

  .spent {
    background: #5f6b76;
  }

  .planned {
    background: #c3cad1;
  }

  .legend {
    display: flex;
    gap: 14px;
  }

  .dot {
    display: inline-block;
    width: 8px;
    height: 8px;
    border-radius: 2px;
    margin-right: 4px;
  }

  .error {
    margin: 0;
    color: var(--danger);
  }
</style>
