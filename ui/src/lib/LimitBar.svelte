<script lang="ts">
  import { currencySymbol } from "./settings.svelte";
  // Pasek wydatków względem limitu budżetu (+ prognoza z części do kupienia).
  import Icon from "./Icon.svelte";
  import { limitState } from "./budget";
  import { formatMoney, toNumber } from "./plans";
  import { t } from "./i18n.svelte";

  let {
    spent,
    toBuy = 0,
    limit,
    label,
    onsetlimit,
  }: {
    spent: number;
    toBuy?: number;
    limit: number | null;
    label: string;
    /** Zapis nowego limitu (null = bez zmian / anulowano). */
    onsetlimit: (value: number) => void;
  } = $props();

  let editing = $state(false);
  let draft = $state("");

  const now = $derived(limit ? limitState(spent, limit) : null);
  const forecastState = $derived(limit ? limitState(spent + toBuy, limit) : null);
  const spentPct = $derived(limit ? Math.min(spent / limit, 1) * 100 : 0);
  const forecastPct = $derived(limit ? Math.min((spent + toBuy) / limit, 1) * 100 : 0);

  function start() {
    draft = limit ? String(limit) : "";
    editing = true;
  }

  function commit() {
    const v = toNumber(draft);
    editing = false;
    if (v !== null && v > 0 && v !== limit) onsetlimit(v);
  }
</script>

<div class="limit">
  <div class="limit-top">
    <span class="limit-label">{label}</span>
    {#if editing}
      <form
        class="limit-form"
        onsubmit={(e) => {
          e.preventDefault();
          commit();
        }}
      >
        <span class="money">
          <!-- svelte-ignore a11y_autofocus -->
          <input class="input num" inputmode="decimal" bind:value={draft} autofocus onblur={commit} placeholder={t("np. 15000")} />
          <span class="unit">{currencySymbol()}</span>
        </span>
      </form>
    {:else if limit}
      <button class="limit-value num" onclick={start} title={t("Zmień limit")}>{formatMoney(limit)}</button>
    {:else}
      <button class="btn set" onclick={start}><Icon name="plus" size={13} /> {t("Ustaw limit")}</button>
    {/if}
  </div>

  {#if limit && now}
    <div class="bar" title={t("Wydane / limit")}>
      <span class="forecast tone-{forecastState?.tone}" style:width="{forecastPct}%"></span>
      <span class="spent tone-{now.tone}" style:width="{spentPct}%"></span>
    </div>
    <div class="limit-foot small">
      <span class="status tone-{now.tone}">
        <Icon name={now.icon} size={13} />
        {#if now.tone === "over"}
          {t("Przekroczony o {amount}", { amount: formatMoney(spent - limit) })}
        {:else}
          {t("Zostało {amount}", { amount: formatMoney(limit - spent) })}
        {/if}
        <span class="muted">({Math.round(now.pct * 100)}%)</span>
      </span>
      {#if toBuy > 0 && forecastState}
        <span class="muted">
          {t("Z częściami do kupienia:")} <span class="num">{formatMoney(spent + toBuy)}</span>
          {#if forecastState.tone === "over"}<span class="warn-text"> · {t("ponad limit")}</span>{/if}
        </span>
      {/if}
    </div>
  {:else if !editing}
    <div class="small faint">{t("Ustaw limit, żeby widzieć, ile zostało (zapisze się w założeniach).")}</div>
  {/if}
</div>

<style>
  .limit {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .limit-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    min-height: 30px;
  }

  .limit-label {
    font-size: 11px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--faint);
  }

  .limit-value {
    padding: 2px 6px;
    border: 1px solid transparent;
    border-radius: 5px;
    background: none;
    font-size: 15px;
    font-weight: 650;
  }

  .limit-value:hover {
    border-color: var(--line-strong);
    background: var(--surface-sunken);
  }

  .set {
    padding: 3px 9px;
    font-size: 12.5px;
  }

  .money {
    position: relative;
    display: flex;
    width: 140px;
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

  .bar {
    position: relative;
    height: 10px;
    overflow: hidden;
    border: 1px solid var(--line-strong);
    border-radius: 6px;
    background: var(--surface-sunken);
  }

  .bar span {
    position: absolute;
    top: 0;
    left: 0;
    bottom: 0;
    border-radius: 5px;
  }

  .spent.tone-ok {
    background: #4c8a5f;
  }

  .spent.tone-near {
    background: #c08a2e;
  }

  .spent.tone-over {
    background: #a33a3a;
  }

  /* Prognoza (z częściami do kupienia): jaśniejsza warstwa pod spodem. */
  .forecast {
    opacity: 0.28;
  }

  .forecast.tone-ok {
    background: #4c8a5f;
  }

  .forecast.tone-near {
    background: #c08a2e;
  }

  .forecast.tone-over {
    background: #a33a3a;
  }

  .limit-foot {
    display: flex;
    flex-wrap: wrap;
    justify-content: space-between;
    gap: 4px 12px;
  }

  .status {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-weight: 600;
  }

  .status.tone-ok {
    color: #3f7550;
  }

  .status.tone-near {
    color: #8a5a14;
  }

  .status.tone-over {
    color: var(--danger);
  }

  .warn-text {
    color: var(--danger);
    font-weight: 600;
  }
</style>
