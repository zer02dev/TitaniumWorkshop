<script lang="ts">
  // Ustawienia > Moduły > Kolumny zadań: kolumny tablicy, ich kolejność i flaga „ukończone”.
  import type { SettingsPatch, TaskStatusDef } from "./api";
  import Icon from "./Icon.svelte";
  import { settings } from "./settings.svelte";
  import { columnLabel, dotClass, isBuiltinColumn } from "./tasks";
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

  let newName = $state("");
  /** Kolumna, której nazwę zmieniamy. */
  let renaming = $state<{ key: string; value: string } | null>(null);
  /** Kolumna do usunięcia i kolumna, do której trafią jej zadania. */
  let removing = $state<{ key: string; target: string } | null>(null);

  const columns = $derived(settings.taskStatuses);
  const same = (a: string, b: string) => a.trim().toLowerCase() === b.trim().toLowerCase();
  const copy = () => columns.map((c) => ({ ...c }));

  function taken(name: string, except: string | null) {
    return columns.some((c) => c.key !== except && same(columnLabel(c), name));
  }

  function saveList(list: TaskStatusDef[], move?: Record<string, string>) {
    onerror(null);
    return onsave({ task_statuses: list, ...(move ? { move_tasks: move } : {}) });
  }

  function move(i: number, d: -1 | 1) {
    const list = copy();
    const j = i + d;
    if (j < 0 || j >= list.length) return;
    [list[i], list[j]] = [list[j], list[i]];
    saveList(list);
  }

  function setDone(key: string, done: boolean) {
    saveList(copy().map((c) => (c.key === key ? { ...c, done } : c)));
  }

  async function add() {
    const name = newName.trim();
    if (!name) return;
    if (taken(name, null)) return onerror(t("Kolumna „{name}” już istnieje", { name }));
    if (await saveList([...copy(), { key: "", name, done: false }])) newName = "";
  }

  async function saveName() {
    if (!renaming) return;
    const name = renaming.value.trim();
    const key = renaming.key;
    if (!name) return;
    if (taken(name, key)) return onerror(t("Kolumna „{name}” już istnieje", { name }));
    // Wbudowana kolumna z nazwą domyślną zostaje bez własnej nazwy: zmienia się z językiem.
    const builtinLabel = isBuiltinColumn(key) ? columnLabel({ key, name: "", done: false }) : null;
    const stored = builtinLabel !== null && name === builtinLabel ? "" : name;
    if (await saveList(copy().map((c) => (c.key === key ? { ...c, name: stored } : c)))) renaming = null;
  }

  function startRemove(key: string) {
    const others = columns.filter((c) => c.key !== key);
    renaming = null;
    removing = { key, target: (others.find((c) => !c.done) ?? others[0]).key };
  }

  async function remove() {
    if (!removing) return;
    const { key, target } = removing;
    if (await saveList(copy().filter((c) => c.key !== key), { [key]: target })) removing = null;
  }
</script>

<div class="box">
  {#each columns as c, i (c.key)}
    <div class="row">
      <span class="status-dot {dotClass(c.key)}"></span>
      {#if renaming?.key === c.key}
        <form
          class="line grow"
          onsubmit={(e) => {
            e.preventDefault();
            saveName();
          }}
        >
          <!-- svelte-ignore a11y_autofocus -->
          <input
            class="input"
            bind:value={renaming.value}
            aria-label={t("Nazwa kolumny")}
            maxlength="60"
            autofocus
            onkeydown={(e) => {
              if (e.key !== "Escape") return;
              // Esc anuluje tylko nazwę, a nie zamyka ustawień.
              e.stopPropagation();
              renaming = null;
            }}
          />
          <button class="btn primary small-btn" type="submit" disabled={!renaming.value.trim() || saving}>{t("Zapisz")}</button>
          <button class="btn small-btn" type="button" onclick={() => (renaming = null)}>{t("Anuluj")}</button>
        </form>
      {:else}
        <span class="name">{columnLabel(c)}</span>
        <label class="done-toggle small muted" title={t("Zadania w tej kolumnie liczą się jako ukończone")}>
          <input type="checkbox" checked={c.done} disabled={saving} onchange={(e) => setDone(c.key, e.currentTarget.checked)} />
          {t("Ukończone")}
        </label>
        <button class="icon-btn" title={t("W górę")} disabled={i === 0 || saving} onclick={() => move(i, -1)}>
          <Icon name="arrowUp" size={13} />
        </button>
        <button class="icon-btn" title={t("W dół")} disabled={i === columns.length - 1 || saving} onclick={() => move(i, 1)}>
          <Icon name="arrowDown" size={13} />
        </button>
        <button
          class="icon-btn"
          title={t("Zmień nazwę kolumny")}
          onclick={() => ((removing = null), (renaming = { key: c.key, value: columnLabel(c) }))}
        >
          <Icon name="pencil" size={13} />
        </button>
        <button
          class="icon-btn"
          title={t("Usuń kolumnę")}
          disabled={columns.length === 1 || saving}
          onclick={() => startRemove(c.key)}
        >
          <Icon name="trash" size={13} />
        </button>
      {/if}
    </div>
    {#if removing?.key === c.key}
      <div class="row confirm">
        <span class="small">{t("Zadania z tej kolumny przenieś do:")}</span>
        <select class="input select" bind:value={removing.target} aria-label={t("Kolumna dla zadań")}>
          {#each columns.filter((o) => o.key !== c.key) as o (o.key)}
            <option value={o.key}>{columnLabel(o)}</option>
          {/each}
        </select>
        <button class="btn danger small-btn" disabled={saving} onclick={remove}>{t("Usuń kolumnę")}</button>
        <button class="btn small-btn" onclick={() => (removing = null)}>{t("Anuluj")}</button>
      </div>
    {/if}
  {/each}
</div>

<form
  class="line"
  onsubmit={(e) => {
    e.preventDefault();
    add();
  }}
>
  <input class="input" bind:value={newName} placeholder={t("Nowa kolumna, np. Anulowane")} aria-label={t("Nowa kolumna")} maxlength="60" />
  <button class="btn" type="submit" disabled={!newName.trim() || saving}><Icon name="plus" size={13} /> {t("Dodaj")}</button>
</form>

<style>
  .line {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }

  .line .input {
    flex: 1;
    min-width: 160px;
  }

  .grow {
    flex: 1;
  }

  .box {
    border: 1px solid var(--line);
    border-radius: 8px;
    overflow: hidden;
  }

  .row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    min-height: 38px;
    padding: 5px 10px;
  }

  .row + .row {
    border-top: 1px solid var(--line);
  }

  .confirm {
    flex-wrap: wrap;
    background: var(--surface-sunken);
  }

  .select {
    width: auto;
    min-width: 140px;
  }

  .name {
    flex: 1 1 120px;
    min-width: 0;
    overflow-wrap: anywhere;
  }

  .done-toggle {
    display: inline-flex;
    white-space: nowrap;
    align-items: center;
    gap: 5px;
    margin-right: 4px;
    cursor: pointer;
  }

  .small-btn {
    padding: 3px 9px;
    font-size: 12px;
  }

  .icon-btn {
    display: inline-flex;
    flex-shrink: 0;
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
