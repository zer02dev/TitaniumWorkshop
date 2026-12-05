<script lang="ts">
  import { currencySymbol } from "./settings.svelte";
  import { tick } from "svelte";
  import type { ObjectBase, ObjectData, ObjectPatch } from "./api";
  import Backlinks from "./Backlinks.svelte";
  import Icon from "./Icon.svelte";
  import RichText from "./RichText.svelte";
  import { createEdit } from "./saves.svelte";
  import { EXPENSE_CATEGORIES, amount, expenseCategory } from "./budget";
  import { toNumber } from "./plans";
  import { t } from "./i18n.svelte";

  let {
    expense: incoming,
    autofocus = false,
    onsave,
    onremove,
    onclose,
  }: {
    expense: ObjectData;
    autofocus?: boolean;
    onsave: (path: string, patch: ObjectPatch, base: ObjectBase) => void;
    onremove: () => void;
    onclose: () => void;
  } = $props();

  // Podczas edycji zmiany z dysku czekają (zob. createEdit).
  const edit = createEdit(
    () => incoming,
    (path, patch, base) => onsave(path, patch, base),
  );
  const expense = $derived(edit.current);
  const openedId = $derived(expense.id);

  let title = $state("");
  let value = $state("");
  let date = $state("");
  let vendor = $state("");
  let confirmDelete = $state(false);
  let titleInput: HTMLInputElement | undefined = $state();

  const str = (v: unknown) => (typeof v === "string" ? v : "");

  let syncedKey = "";
  $effect(() => {
    const key = JSON.stringify([expense.id, expense.title, expense.fields]);
    if (key === syncedKey) return;
    const same = syncedKey.startsWith(`["${expense.id}"`);
    syncedKey = key;
    title = expense.title;
    value = amount(expense)?.toString() ?? "";
    date = str(expense.fields.date).slice(0, 10);
    vendor = str(expense.fields.vendor);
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

  const cat = $derived(expenseCategory(expense));

  function saveTitle() {
    const t = title.trim();
    if (!t) {
      title = expense.title;
      return;
    }
    if (t !== expense.title) edit.save({ title: t });
  }

  function saveField(key: string, next: unknown) {
    const before = expense.fields[key] ?? null;
    const after = next === "" || next === null ? null : next;
    if (String(before ?? "") !== String(after ?? "")) edit.save({ fields: { [key]: after } });
  }
</script>

<div use:edit.track class="detail">
  <div class="head">
    <span class="tag">{t("Wydatek")}</span>
    <button class="icon-btn" onclick={onclose} title={t("Zamknij")}><Icon name="close" size={15} /></button>
  </div>

  <input
    class="title"
    bind:this={titleInput}
    bind:value={title}
    onblur={saveTitle}
    onkeydown={(e) => {
      if (e.key === "Enter") (e.currentTarget as HTMLInputElement).blur();
      if (e.key === "Escape") {
        title = expense.title;
        (e.currentTarget as HTMLInputElement).blur();
      }
    }}
  />

  <div class="grid2">
    <label class="mini">
      <span class="small muted">{t("Kwota")}</span>
      <span class="money">
        <input
          class="input num big"
          inputmode="decimal"
          bind:value
          onblur={() => saveField("amount", toNumber(value))}
          placeholder="0"
        />
        <span class="unit">{currencySymbol()}</span>
      </span>
    </label>
    <label class="mini">
      <span class="small muted">{t("Data")}</span>
      <input class="input" type="date" bind:value={date} onchange={() => saveField("date", date)} />
    </label>
  </div>

  <label class="mini">
    <span class="small muted">{t("Komu / gdzie")}</span>
    <input class="input" bind:value={vendor} onblur={() => saveField("vendor", vendor.trim())} placeholder={t("np. Hamownia, Castorama")} />
  </label>

  <div class="field">
    <span class="label">{t("Kategoria")}</span>
    <div class="cats">
      {#each EXPENSE_CATEGORIES as c (c.key)}
        <button class="cat" class:active={cat.key === c.key} onclick={() => cat.key !== c.key && edit.save({ fields: { category: c.key } })}>
          {c.label}
        </button>
      {/each}
    </div>
  </div>

  <div class="field grow">
    <span class="label">{t("Notatka i paragon")}</span>
    {#key expense.id}
      <RichText
        path={expense.path}
        id={expense.id}
        source={expense.body}
        placeholder={t("Szczegóły; zdjęcie paragonu: przycisk zdjęcia w pasku, wklej albo przeciągnij")}
        onsave={edit.saveBody}
      />
    {/key}
  </div>

  <Backlinks slug={expense.slug} />

  <div class="footer">
    <code class="path faint" title={expense.path}>{expense.path}</code>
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

  .head,
  .footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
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

  .title:hover {
    border-color: var(--line);
  }

  .title:focus {
    outline: none;
    border-color: var(--accent);
    box-shadow: 0 0 0 3px var(--accent-soft);
  }

  .grid2 {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 8px;
  }

  .mini {
    display: flex;
    flex-direction: column;
    gap: 3px;
  }

  .money {
    position: relative;
    display: flex;
  }

  .money .input {
    padding-right: 26px;
    text-align: right;
  }

  .big {
    font-size: 15px;
    font-weight: 650;
  }

  .unit {
    position: absolute;
    right: 8px;
    top: 50%;
    transform: translateY(-50%);
    color: var(--faint);
    font-size: 12px;
  }

  .field {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .field.grow {
    min-height: 200px;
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
