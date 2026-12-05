<script lang="ts">
  import { tick } from "svelte";
  import type { ObjectBase, ObjectData, ObjectPatch } from "./api";
  import Backlinks from "./Backlinks.svelte";
  import Icon from "./Icon.svelte";
  import RichText from "./RichText.svelte";
  import { createEdit } from "./saves.svelte";
  import { SPEC_CATEGORIES, category, isEmptyItem, itemToField, items, type SpecItem } from "./specs";
  import { t } from "./i18n.svelte";

  let {
    spec: incoming,
    autofocus = false,
    expanded = false,
    ontoggleexpand,
    onsave,
    onremove,
    onclose,
  }: {
    spec: ObjectData;
    autofocus?: boolean;
    expanded?: boolean;
    ontoggleexpand: () => void;
    onsave: (path: string, patch: ObjectPatch, base: ObjectBase) => void;
    onremove: () => void;
    onclose: () => void;
  } = $props();

  // Podczas edycji zmiany z dysku czekają (zob. createEdit).
  const edit = createEdit(
    () => incoming,
    (path, patch, base) => onsave(path, patch, base),
  );
  const spec = $derived(edit.current);
  const openedId = $derived(spec.id);

  let title = $state("");
  let source = $state("");
  let rows = $state<SpecItem[]>([]);
  let confirmDelete = $state(false);
  let titleInput: HTMLInputElement | undefined = $state();

  let syncedKey = "";
  $effect(() => {
    const key = JSON.stringify([spec.id, spec.title, spec.fields]);
    if (key === syncedKey) return;
    const same = syncedKey.startsWith(`["${spec.id}"`);
    syncedKey = key;
    title = spec.title;
    source = typeof spec.fields.source === "string" ? spec.fields.source : "";
    rows = items(spec);
    if (!same) confirmDelete = false;
  });

  $effect(() => {
    // Kolejny nowy obiekt może się otworzyć w tym samym panelu.
    void openedId;
    const input = titleInput;
    if (autofocus && input) {
      tick().then(() => {
        input.focus();
        input.select();
      });
    }
  });

  const cat = $derived(category(spec));

  function saveTitle() {
    const t = title.trim();
    if (!t) {
      title = spec.title;
      return;
    }
    if (t !== spec.title) edit.save({ title: t });
  }

  function saveSource() {
    const next = source.trim() || null;
    const before = typeof spec.fields.source === "string" ? spec.fields.source : null;
    if (next !== before) edit.save({ fields: { source: next } });
  }

  /** Zapisuje wiersze, jeśli coś się zmieniło. Stary zapis `value` zamieniamy na `items`. */
  function saveRows(next = rows) {
    const clean = next.filter((r) => !isEmptyItem(r)).map(itemToField);
    const before = items(spec)
      .filter((r) => !isEmptyItem(r))
      .map(itemToField);
    // Nic się nie zmieniło (także prosty zapis `value`): nie ruszamy pliku.
    if (JSON.stringify(clean) === JSON.stringify(before)) return;
    edit.save({ fields: { items: clean.length > 0 ? clean : null, value: null } });
  }

  function addRow() {
    rows = [...rows, { name: "", value: "", unit: "", note: "" }];
    tick().then(() => {
      const inputs = document.querySelectorAll<HTMLInputElement>(".spec-rows .r-name");
      inputs[inputs.length - 1]?.focus();
    });
  }

  function removeRow(i: number) {
    const next = rows.filter((_, j) => j !== i);
    rows = next;
    saveRows(next);
  }

  function moveRow(i: number, dir: -1 | 1) {
    const j = i + dir;
    if (j < 0 || j >= rows.length) return;
    const next = [...rows];
    [next[i], next[j]] = [next[j], next[i]];
    rows = next;
    saveRows(next);
  }
</script>

<div use:edit.track class="detail" class:expanded>
  <div class="head">
    <span class="tag">{t("Specyfikacja")}</span>
    <span class="head-actions">
      <button class="icon-btn" onclick={ontoggleexpand} title={expanded ? t("Zwiń panel") : t("Rozszerz panel")}>
        <Icon name={expanded ? "collapse" : "expand"} size={15} />
      </button>
      <button class="icon-btn" onclick={onclose} title={t("Zamknij")}><Icon name="close" size={15} /></button>
    </span>
  </div>

  <input
    class="title"
    bind:this={titleInput}
    bind:value={title}
    onblur={saveTitle}
    onkeydown={(e) => {
      if (e.key === "Enter") (e.currentTarget as HTMLInputElement).blur();
      if (e.key === "Escape") {
        title = spec.title;
        (e.currentTarget as HTMLInputElement).blur();
      }
    }}
  />

  <div class="field">
    <span class="label">{t("Kategoria")}</span>
    <div class="cats">
      {#each SPEC_CATEGORIES as c (c.key)}
        <button
          class="cat"
          class:active={cat.key === c.key}
          onclick={() => cat.key !== c.key && edit.save({ fields: { category: c.key } })}
        >
          <Icon name={c.icon} size={13} />
          {c.label}
        </button>
      {/each}
    </div>
  </div>

  <div class="field">
    <span class="label">{t("Wartości")}</span>
    <div class="spec-rows">
      {#if rows.length > 0}
        <div class="r head-row">
          <span>{t("Nazwa")}</span><span>{t("Wartość")}</span><span>{t("Jedn.")}</span><span>{t("Uwagi")}</span><span></span>
        </div>
      {/if}
      {#each rows as row, i (i)}
        <div class="r">
          <input class="cell r-name" bind:value={row.name} onblur={() => saveRows()} placeholder={t("np. Śruby kolektora")} />
          <input class="cell r-value" bind:value={row.value} onblur={() => saveRows()} placeholder="25" />
          <input class="cell r-unit" bind:value={row.unit} onblur={() => saveRows()} placeholder="Nm" />
          <input class="cell r-note" bind:value={row.note} onblur={() => saveRows()} placeholder={t("uwagi")} />
          <span class="r-actions">
            <button class="mini-btn" title={t("W górę")} disabled={i === 0} onclick={() => moveRow(i, -1)}>
              <span class="up"><Icon name="chevron" size={11} /></span>
            </button>
            <button class="mini-btn" title={t("W dół")} disabled={i === rows.length - 1} onclick={() => moveRow(i, 1)}>
              <span class="down"><Icon name="chevron" size={11} /></span>
            </button>
            <button class="mini-btn" title={t("Usuń wiersz")} onclick={() => removeRow(i)}>
              <Icon name="close" size={11} />
            </button>
          </span>
        </div>
      {/each}
      <button class="add-row" onclick={addRow}><Icon name="plus" size={13} /> {t("Dodaj wartość")}</button>
    </div>
  </div>

  <div class="field">
    <span class="label">{t("Źródło")}</span>
    <input class="input" bind:value={source} onblur={saveSource} placeholder={t("np. TIS BMW, instrukcja Bentley, forum")} />
  </div>

  <div class="field grow">
    <span class="label">{t("Notatka")}</span>
    {#key spec.id}
      <RichText
        path={spec.path}
        id={spec.id}
        source={spec.body}
        placeholder={t("Kolejność dokręcania, uwagi, zdjęcia… wpisz [[ żeby podlinkować")}
        onsave={edit.saveBody}
      />
    {/key}
  </div>

  <Backlinks slug={spec.slug} />

  <div class="footer">
    <code class="path faint" title={spec.path}>{spec.path}</code>
    {#if confirmDelete}
      <span class="confirm">
        <button class="btn danger" onclick={onremove}>{t("Usuń")}</button>
        <button class="btn" onclick={() => (confirmDelete = false)}>{t("Anuluj")}</button>
      </span>
    {:else}
      <button class="icon-btn" title={t("Przenieś do kosza")} onclick={() => (confirmDelete = true)}>
        <Icon name="trash" size={15} />
      </button>
    {/if}
  </div>
</div>

<style>
  .detail {
    display: flex;
    flex-direction: column;
    gap: 14px;
    padding: 14px 16px;
  }

  .detail.expanded {
    padding: 18px 24px;
  }

  .head,
  .footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
  }

  .head-actions {
    display: flex;
    gap: 2px;
  }

  .footer {
    padding-top: 10px;
    border-top: 1px solid var(--line);
  }

  .icon-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 26px;
    height: 26px;
    flex-shrink: 0;
    border: 1px solid transparent;
    border-radius: 6px;
    background: none;
    color: var(--muted);
  }

  .icon-btn:hover {
    border-color: var(--line-strong);
    background: var(--surface-sunken);
    color: var(--text);
  }

  .title {
    width: 100%;
    padding: 4px 6px;
    margin: -4px -6px;
    border: 1px solid transparent;
    border-radius: 6px;
    background: none;
    font-size: 17px;
    font-weight: 650;
  }

  .expanded .title {
    font-size: 20px;
  }

  .title:hover {
    border-color: var(--line);
  }

  .title:focus {
    outline: none;
    border-color: var(--accent);
    box-shadow: 0 0 0 3px var(--accent-soft);
  }

  .field {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .field.grow {
    min-height: 180px;
  }

  .label {
    font-size: 11px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--faint);
  }

  .cats {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
  }

  .cat {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 4px 9px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--surface);
    color: var(--muted);
    font-size: 12.5px;
  }

  .cat:hover {
    border-color: var(--line-strong);
    color: var(--text);
  }

  .cat.active {
    border-color: var(--metal-border);
    background: var(--metal);
    box-shadow: var(--metal-highlight);
    color: var(--text);
    font-weight: 600;
  }

  /* Wiersze */

  .spec-rows {
    container-type: inline-size;
    display: flex;
    flex-direction: column;
    border: 1px solid var(--line-strong);
    border-radius: 7px;
    overflow: hidden;
  }

  /* Wąski panel: wiersz w dwóch liniach (nazwa u góry, wartość pod spodem). */
  @container (max-width: 520px) {
    .head-row {
      display: none !important;
    }

    .r {
      grid-template-columns: minmax(0, 1.3fr) 64px minmax(0, 1fr);
      grid-template-areas:
        "name name actions"
        "value unit note";
    }

    .r-name {
      grid-area: name;
      border-bottom: 1px dashed var(--line);
      font-weight: 550;
    }

    .r-value {
      grid-area: value;
      text-align: left !important;
    }

    .r-unit {
      grid-area: unit;
    }

    .r-note {
      grid-area: note;
      border-right: none !important;
    }

    .r-actions {
      grid-area: actions;
      justify-content: flex-end !important;
      padding-right: 4px;
      border-bottom: 1px dashed var(--line);
      align-self: stretch;
      align-items: center;
    }
  }

  .r {
    display: grid;
    grid-template-columns: minmax(0, 1.6fr) minmax(0, 0.8fr) minmax(0, 0.5fr) minmax(0, 1fr) 74px;
    align-items: center;
    border-bottom: 1px solid var(--line);
    background: var(--surface);
  }

  .head-row {
    background: var(--metal);
    box-shadow: var(--metal-highlight);
    font-size: 11.5px;
    font-weight: 600;
    color: var(--metal-ink);
  }

  .head-row span {
    padding: 5px 7px;
  }

  .cell {
    width: 100%;
    min-width: 0;
    padding: 6px 7px;
    border: none;
    border-right: 1px solid var(--line);
    background: transparent;
  }

  .cell:focus {
    outline: none;
    box-shadow: inset 0 0 0 2px var(--accent-soft);
  }

  .r-value {
    font-weight: 650;
    text-align: right;
    font-variant-numeric: tabular-nums;
  }

  .r-actions {
    display: flex;
    justify-content: center;
    gap: 1px;
  }

  .mini-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 22px;
    height: 22px;
    border: 1px solid transparent;
    border-radius: 4px;
    background: none;
    color: var(--muted);
  }

  .mini-btn:hover:not(:disabled) {
    border-color: var(--line-strong);
    color: var(--text);
  }

  .mini-btn:disabled {
    opacity: 0.3;
  }

  .up {
    display: inline-flex;
    transform: rotate(-90deg);
  }

  .down {
    display: inline-flex;
    transform: rotate(90deg);
  }

  .add-row {
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 7px 10px;
    border: none;
    background: var(--surface);
    color: var(--muted);
    text-align: left;
  }

  .add-row:hover {
    color: var(--text);
    background: var(--surface-sunken);
  }

  .path {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 11px;
  }

  .confirm {
    display: flex;
    gap: 6px;
    flex-shrink: 0;
  }
</style>
