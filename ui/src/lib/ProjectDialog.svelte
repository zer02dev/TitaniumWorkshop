<script lang="ts">
  // Nowy projekt albo zmiana nazwy i ikony istniejącego.
  import { tick } from "svelte";
  import type { ProjectSummary } from "./api";
  import Icon from "./Icon.svelte";
  import { PROJECT_ICONS, projectIcon, type IconName } from "./icons";
  import { MAIN_CATEGORY, regionCategories } from "./settings.svelte";
  import { t } from "./i18n.svelte";

  let {
    project = null,
    error = null,
    busy = false,
    onconfirm,
    oncancel,
  }: {
    /** Edytowany projekt; null = nowy. */
    project?: ProjectSummary | null;
    error?: string | null;
    busy?: boolean;
    /** `icon`: null = domyślna. `regions`: regiony do założenia w nowym projekcie. */
    onconfirm: (value: { title: string; icon: string | null; regions: string[] }) => void;
    oncancel: () => void;
  } = $props();

  // Wartości z chwili otwarcia: zmiana na dysku nie może podmienić wpisywanego tekstu.
  // svelte-ignore state_referenced_locally
  const start = project;
  const startIcon = projectIcon(start?.icon);

  let title = $state(start?.title ?? "");
  let icon = $state<IconName>(startIcon);
  let input: HTMLInputElement | undefined = $state();

  const categories = $derived(regionCategories());
  let categoryId = $state<string | null>(localStorage.getItem("ui.regionCategory") ?? MAIN_CATEGORY);
  const category = $derived(categories.find((c) => c.id === categoryId) ?? null);
  /** Odznaczone regiony wybranej kategorii. */
  let skipped = $state<string[]>([]);
  const regions = $derived(category?.regions.filter((r) => !skipped.includes(r)) ?? []);

  $effect(() => {
    if (input) tick().then(() => input?.select());
  });

  function pick(id: string | null) {
    categoryId = id;
    skipped = [];
  }

  function toggle(r: string) {
    skipped = skipped.includes(r) ? skipped.filter((x) => x !== r) : [...skipped, r];
  }

  function submit() {
    if (!title.trim() || busy) return;
    if (!start) localStorage.setItem("ui.regionCategory", categoryId ?? "");
    // Nieznana ikona z nowszej wersji zostaje, dopóki nie wybierzesz innej.
    const chosen = icon === startIcon ? (start?.icon ?? null) : icon === "project" ? null : icon;
    onconfirm({ title: title.trim(), icon: chosen, regions: start ? [] : regions });
  }
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="overlay" onclick={oncancel}>
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <form
    class="dialog"
    aria-label={start ? t("Edytuj projekt") : t("Nowy projekt")}
    onclick={(e) => e.stopPropagation()}
    onsubmit={(e) => {
      e.preventDefault();
      submit();
    }}
    onkeydown={(e) => e.key === "Escape" && oncancel()}
  >
    <div class="head">
      <span class="heading">{start ? t("Edytuj projekt") : t("Nowy projekt")}</span>
      <button type="button" class="icon-btn" onclick={oncancel} title={t("Zamknij")}><Icon name="close" size={14} /></button>
    </div>

    <div class="scroll">
      <label class="field">
        <span class="small muted">{t("Nazwa projektu")}</span>
        <input class="input" bind:this={input} bind:value={title} placeholder={t("np. Mazda MX-5 NA, Wyjazd do Norwegii")} />
      </label>

      <div class="field">
        <span class="small muted">{t("Ikona")}</span>
        <div class="icons">
          {#each PROJECT_ICONS as i (i.name)}
            <button
              type="button"
              class="icon"
              class:active={icon === i.name}
              title={i.label}
              aria-label={i.label}
              aria-pressed={icon === i.name}
              onclick={() => (icon = i.name)}
            >
              <Icon name={i.name} size={18} />
            </button>
          {/each}
        </div>
      </div>

      {#if !start}
        <div class="field">
          <span class="small muted">{t("Regiony")}</span>
          <div class="chips">
            <button type="button" class="chip" class:active={!category} aria-pressed={!category} onclick={() => pick(null)}>
              {t("Bez regionów")}
            </button>
            {#each categories as c (c.id)}
              <button
                type="button"
                class="chip"
                class:active={category?.id === c.id}
                aria-pressed={category?.id === c.id}
                onclick={() => pick(c.id)}
              >
                <Icon name={c.icon} size={13} />
                {c.name}
              </button>
            {/each}
          </div>
        </div>
        {#if category}
          <div class="field">
            <span class="small muted">
              {category.regions.length > 0
                ? t("Powstaną: {n} z {total}. Kliknij region, żeby go pominąć lub przywrócić.", { n: regions.length, total: category.regions.length })
                : t("Ta kategoria jest pusta. Regiony dodasz w ustawieniach vaulta.")}
            </span>
            <div class="chips">
              {#each category.regions as r (r)}
                {@const on = !skipped.includes(r)}
                <button type="button" class="chip region" class:off={!on} aria-pressed={on} onclick={() => toggle(r)}>
                  <Icon name={on ? "check" : "plus"} size={12} />
                  {r}
                </button>
              {/each}
            </div>
          </div>
        {/if}
      {/if}
    </div>

    {#if error}<div class="error small" role="alert"><Icon name="warning" size={13} /> {error}</div>{/if}
    <div class="actions">
      <button type="button" class="btn" onclick={oncancel}>{t("Anuluj")}</button>
      <button type="submit" class="btn primary" disabled={!title.trim() || busy}>{start ? t("Zapisz") : t("Utwórz")}</button>
    </div>
  </form>
</div>

<style>
  .overlay {
    position: fixed;
    inset: 0;
    z-index: 80;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 16px;
    background: rgba(30, 37, 43, 0.28);
  }

  .dialog {
    display: flex;
    flex-direction: column;
    gap: 14px;
    width: 520px;
    max-width: 100%;
    max-height: 100%;
    padding: 16px 18px;
    border: 1px solid var(--metal-border);
    border-radius: 10px;
    background: var(--surface);
    box-shadow: 0 18px 48px rgba(20, 30, 40, 0.22), 0 2px 8px rgba(20, 30, 40, 0.1);
  }

  .scroll {
    display: flex;
    flex-direction: column;
    gap: 14px;
    min-height: 0;
    margin: 0 -4px;
    padding: 0 4px 2px;
    overflow-y: auto;
  }

  .head {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }

  .heading {
    font-size: 15px;
    font-weight: 650;
  }

  .icon-btn {
    display: inline-flex;
    padding: 4px;
    border: 1px solid transparent;
    border-radius: 6px;
    background: none;
    color: var(--muted);
  }

  .icon-btn:hover {
    border-color: var(--line-strong);
    color: var(--text);
  }

  .field {
    display: flex;
    flex-direction: column;
    gap: 5px;
  }

  .icons {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(36px, 1fr));
    gap: 4px;
  }

  .icon {
    display: flex;
    align-items: center;
    justify-content: center;
    height: 34px;
    border: 1px solid transparent;
    border-radius: 7px;
    background: var(--surface-sunken);
    color: var(--metal-ink);
  }

  .icon:hover {
    border-color: var(--line-strong);
  }

  .icon.active {
    border-color: var(--accent);
    background: var(--accent-soft);
    color: var(--accent);
  }

  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: 5px;
  }

  .chip {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 3px 10px;
    border: 1px solid var(--line-strong);
    border-radius: 999px;
    background: var(--surface);
    color: var(--muted);
    font-size: 12.5px;
  }

  .chip:hover {
    color: var(--text);
  }

  .chip.active {
    border-color: var(--accent);
    background: var(--accent-soft);
    color: var(--accent);
    font-weight: 600;
  }

  .chip.region {
    background: var(--metal);
    color: var(--text);
  }

  .chip.off {
    border-style: dashed;
    background: none;
    color: var(--faint);
  }

  .error {
    color: var(--danger);
  }

  .actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }
</style>
