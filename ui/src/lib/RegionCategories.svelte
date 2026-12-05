<script lang="ts">
  // Ustawienia > Vault > Regiony: kategorie i listy regionów do nowych projektów.
  import type { SettingsPatch } from "./api";
  import Icon from "./Icon.svelte";
  import { BUILTIN_CATEGORIES, MAIN_CATEGORY, regionCategories, type CategoryView } from "./settings.svelte";
  import { t } from "./i18n.svelte";

  let {
    saving,
    onsave,
    onerror,
  }: {
    saving: boolean;
    /** Zapisuje zmianę; false, gdy się nie udało. */
    onsave: (patch: SettingsPatch) => Promise<boolean>;
    onerror: (message: string | null) => void;
  } = $props();

  let selectedId = $state(MAIN_CATEGORY);
  let newRegion = $state("");
  let picking = $state(false);
  let confirmRemove = $state(false);
  /** Pole z nazwą: nowa kategoria albo zmiana nazwy wybranej. */
  let naming = $state<{ kind: "new" | "rename"; value: string } | null>(null);

  const categories = $derived(regionCategories());
  const selected = $derived(categories.find((c) => c.id === selectedId) ?? categories[0]);

  const same = (a: string, b: string) => a.trim().toLowerCase() === b.trim().toLowerCase();
  const has = (r: string) => selected.regions.some((x) => same(x, r));

  function select(id: string) {
    selectedId = id;
    newRegion = "";
    picking = false;
    confirmRemove = false;
    naming = null;
    onerror(null);
  }

  function saveRegions(c: CategoryView, regions: string[]) {
    return onsave(
      c.id === MAIN_CATEGORY
        ? { new_project_regions: regions }
        : { save_region_category: { id: c.id, name: c.name, regions } },
    );
  }

  function move(i: number, d: -1 | 1) {
    const list = [...selected.regions];
    const j = i + d;
    if (j < 0 || j >= list.length) return;
    [list[i], list[j]] = [list[j], list[i]];
    saveRegions(selected, list);
  }

  async function add() {
    const r = newRegion.trim();
    if (!r) return;
    if (has(r)) return onerror(t("Region „{name}” jest już w tej kategorii", { name: r }));
    if (await saveRegions(selected, [...selected.regions, r])) newRegion = "";
  }

  function toggle(r: string) {
    saveRegions(selected, has(r) ? selected.regions.filter((x) => !same(x, r)) : [...selected.regions, r]);
  }

  async function saveName() {
    const name = naming?.value.trim();
    if (!naming || !name) return;
    const id = naming.kind === "new" ? crypto.randomUUID() : selected.id;
    if (categories.some((c) => c.id !== id && same(c.name, name))) return onerror(t("Kategoria „{name}” już istnieje", { name }));
    const isNew = naming.kind === "new";
    const regions = isNew ? [] : [...selected.regions];
    if (!(await onsave({ save_region_category: { id, name, regions } }))) return;
    select(id);
    // Pusta kategoria: od razu pokazujemy gotowe regiony do wyboru.
    if (isNew) picking = true;
  }

  function restore() {
    const defaults = BUILTIN_CATEGORIES.find((c) => c.id === selected.id)?.regions ?? [];
    onsave(
      selected.id === MAIN_CATEGORY ? { new_project_regions: [...defaults] } : { remove_region_category: selected.id },
    );
  }

  async function remove() {
    if (await onsave({ remove_region_category: selected.id })) select(MAIN_CATEGORY);
  }
</script>

{#snippet nameForm()}
  {#if naming}
    <form
      class="line"
      onsubmit={(e) => {
        e.preventDefault();
        saveName();
      }}
    >
      <!-- svelte-ignore a11y_autofocus -->
      <input
        class="input"
        bind:value={naming.value}
        placeholder={t("Nazwa kategorii, np. Łodzie")}
        aria-label={t("Nazwa kategorii")}
        maxlength="60"
        autofocus
        onkeydown={(e) => {
          if (e.key !== "Escape") return;
          // Esc anuluje tylko nazwę, a nie zamyka ustawień.
          e.stopPropagation();
          naming = null;
        }}
      />
      <button class="btn primary" type="submit" disabled={!naming.value.trim() || saving}>
        {naming.kind === "new" ? t("Utwórz") : t("Zapisz")}
      </button>
      <button class="btn" type="button" onclick={() => (naming = null)}>{t("Anuluj")}</button>
    </form>
  {/if}
{/snippet}

<div class="chips">
  {#each categories as c (c.id)}
    <button class="chip" class:active={c.id === selected.id} aria-pressed={c.id === selected.id} onclick={() => select(c.id)}>
      <Icon name={c.icon} size={13} />
      {c.name}
    </button>
  {/each}
  <button class="chip new" onclick={() => (naming = { kind: "new", value: "" })}>
    <Icon name="plus" size={12} /> {t("Nowa kategoria")}
  </button>
</div>

{#if naming?.kind === "new"}{@render nameForm()}{/if}

<div class="box">
  {#if naming?.kind === "rename"}
    <div class="pad">{@render nameForm()}</div>
  {:else}
    <div class="box-head">
      <Icon name={selected.icon} size={14} />
      <span class="name">{selected.name}</span>
      {#if selected.builtin}
        {#if selected.changed}
          <button class="btn small-btn" disabled={saving} onclick={restore}>{t("Przywróć domyślne")}</button>
        {/if}
      {:else if confirmRemove}
        <span class="small muted">{t("Usunąć kategorię? Projekty się nie zmienią.")}</span>
        <button class="btn danger small-btn" disabled={saving} onclick={remove}>{t("Usuń")}</button>
        <button class="btn small-btn" onclick={() => (confirmRemove = false)}>{t("Anuluj")}</button>
      {:else}
        <button
          class="icon-btn"
          title={t("Zmień nazwę kategorii")}
          onclick={() => (naming = { kind: "rename", value: selected.name })}
        >
          <Icon name="pencil" size={13} />
        </button>
        <button class="icon-btn" title={t("Usuń kategorię")} onclick={() => (confirmRemove = true)}>
          <Icon name="trash" size={13} />
        </button>
      {/if}
    </div>
  {/if}

  {#each selected.regions as r, i (r)}
    <div class="row">
      <span class="num faint idx">{i + 1}</span>
      <span class="name">{r}</span>
      <button class="icon-btn" title={t("W górę")} disabled={i === 0 || saving} onclick={() => move(i, -1)}>
        <Icon name="arrowUp" size={13} />
      </button>
      <button
        class="icon-btn"
        title={t("W dół")}
        disabled={i === selected.regions.length - 1 || saving}
        onclick={() => move(i, 1)}
      >
        <Icon name="arrowDown" size={13} />
      </button>
      <button class="icon-btn" title={t("Usuń z listy")} disabled={saving} onclick={() => toggle(r)}>
        <Icon name="close" size={13} />
      </button>
    </div>
  {:else}
    <div class="row muted small">{t("Ta kategoria nie ma jeszcze regionów. Wpisz własny albo wybierz z gotowych.")}</div>
  {/each}
</div>

<form
  class="line"
  onsubmit={(e) => {
    e.preventDefault();
    add();
  }}
>
  <input class="input" bind:value={newRegion} placeholder={t("Własny region, np. Kadłub")} aria-label={t("Własny region")} maxlength="60" />
  <button class="btn" type="submit" disabled={!newRegion.trim() || saving}><Icon name="plus" size={13} /> {t("Dodaj")}</button>
  <button class="btn" type="button" aria-expanded={picking} onclick={() => (picking = !picking)}>
    <Icon name="list" size={13} />
    {picking ? t("Ukryj gotowe") : t("Wybierz z gotowych")}
  </button>
</form>

{#if picking}
  <div class="box ready">
    {#each BUILTIN_CATEGORIES as c (c.id)}
      <div>
        <div class="small muted group"><Icon name={c.icon} size={12} /> {c.name}</div>
        <div class="chips">
          {#each c.regions as r (r)}
            {@const on = has(r)}
            <button class="chip" class:active={on} aria-pressed={on} disabled={saving} onclick={() => toggle(r)}>
              <Icon name={on ? "check" : "plus"} size={12} />
              {r}
            </button>
          {/each}
        </div>
      </div>
    {/each}
  </div>
{/if}

<style>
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

  .chip.new {
    border-style: dashed;
  }

  .line {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }

  .line .input {
    flex: 1;
    min-width: 160px;
  }

  .box {
    border: 1px solid var(--line);
    border-radius: 8px;
    overflow: hidden;
  }

  .box-head,
  .row {
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 38px;
    padding: 5px 10px;
  }

  .box-head {
    background: var(--surface-sunken);
    font-weight: 600;
  }

  .row {
    border-top: 1px solid var(--line);
  }

  .pad {
    padding: 8px 10px;
  }

  .name {
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
  }

  .idx {
    width: 18px;
    text-align: right;
  }

  .small-btn {
    padding: 3px 9px;
    font-size: 12px;
  }

  .ready {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 10px;
  }

  .group {
    display: flex;
    align-items: center;
    gap: 5px;
    margin-bottom: 5px;
  }

  .icon-btn {
    display: inline-flex;
    padding: 4px;
    border: 1px solid transparent;
    border-radius: 6px;
    background: none;
    color: var(--muted);
  }

  .icon-btn:hover:not(:disabled) {
    border-color: var(--line-strong);
    color: var(--text);
  }

  .icon-btn:disabled {
    opacity: 0.35;
  }
</style>
