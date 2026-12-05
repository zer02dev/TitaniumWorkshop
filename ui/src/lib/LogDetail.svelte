<script lang="ts">
  import { tick } from "svelte";
  import type { ObjectBase, ObjectData, ObjectPatch } from "./api";
  import Backlinks from "./Backlinks.svelte";
  import Icon from "./Icon.svelte";
  import RichText from "./RichText.svelte";
  import { createEdit } from "./saves.svelte";
  import { dayParts, entryDate, hours } from "./log";
  import { toNumber } from "./plans";
  import { t } from "./i18n.svelte";

  let {
    entry: incoming,
    autofocus = false,
    expanded = false,
    ontoggleexpand,
    onsave,
    onremove,
    onclose,
  }: {
    entry: ObjectData;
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
  const entry = $derived(edit.current);
  const openedId = $derived(entry.id);

  let title = $state("");
  let date = $state("");
  let hrs = $state("");
  let confirmDelete = $state(false);
  let titleInput: HTMLInputElement | undefined = $state();

  let syncedKey = "";
  $effect(() => {
    const key = JSON.stringify([entry.id, entry.title, entry.fields.date ?? null, entry.fields.hours ?? null]);
    if (key === syncedKey) return;
    const same = syncedKey.startsWith(`["${entry.id}"`);
    syncedKey = key;
    title = entry.title;
    date = entryDate(entry);
    hrs = hours(entry)?.toString().replace(".", ",") ?? "";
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

  const day = $derived(dayParts(date));

  function saveTitle() {
    const t = title.trim();
    if (!t) {
      title = entry.title;
      return;
    }
    if (t !== entry.title) edit.save({ title: t });
  }

  function saveDate() {
    if (date && date !== entryDate(entry)) edit.save({ fields: { date } });
  }

  function saveHours() {
    const n = toNumber(hrs);
    const next = n !== null && n > 0 ? n : null;
    if (next !== hours(entry)) edit.save({ fields: { hours: next } });
  }
</script>

<div use:edit.track class="detail" class:expanded>
  <div class="head">
    <span class="tag">{t("Wpis w dzienniku")}</span>
    <span class="head-actions">
      <button class="icon-btn" onclick={ontoggleexpand} title={expanded ? t("Zwiń panel") : t("Rozszerz panel")}>
        <Icon name={expanded ? "collapse" : "expand"} size={15} />
      </button>
      <button class="icon-btn" onclick={onclose} title={t("Zamknij")}><Icon name="close" size={15} /></button>
    </span>
  </div>

  <div class="title-row">
    <div class="date-badge" title={day.weekday}>
      <span class="d num">{day.day}</span>
      <span class="m">{day.month}</span>
    </div>
    <input
      class="title"
      bind:this={titleInput}
      bind:value={title}
      onblur={saveTitle}
      onkeydown={(e) => {
        if (e.key === "Enter") (e.currentTarget as HTMLInputElement).blur();
        if (e.key === "Escape") {
          title = entry.title;
          (e.currentTarget as HTMLInputElement).blur();
        }
      }}
    />
  </div>

  <div class="meta">
    <label class="mini">
      <span class="small muted">{t("Data")}</span>
      <input class="input" type="date" bind:value={date} onchange={saveDate} />
    </label>
    <label class="mini">
      <span class="small muted">{t("Czas pracy")}</span>
      <span class="hours">
        <input class="input num" inputmode="decimal" bind:value={hrs} onblur={saveHours} placeholder="0" />
        <span class="unit">h</span>
      </span>
    </label>
    <span class="hint small faint">
      <Icon name="image" size={13} /> {t("Zdjęcia: przycisk w pasku edytora, wklej (⌘V) albo przeciągnij")}
    </span>
  </div>

  <div class="editor">
    {#key entry.id}
      <RichText
        path={entry.path}
        id={entry.id}
        source={entry.body}
        placeholder={t("Co zostało zrobione, co wyszło, co dalej… wpisz [[ żeby podlinkować część albo zadanie")}
        onsave={edit.saveBody}
      />
    {/key}
  </div>

  <Backlinks slug={entry.slug} />

  <div class="footer">
    <code class="path faint" title={entry.path}>{entry.path}</code>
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
    height: 100%;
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

  .title-row {
    display: flex;
    align-items: center;
    gap: 12px;
  }

  .date-badge {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    width: 46px;
    height: 46px;
    flex-shrink: 0;
    border: 1px solid var(--metal-border);
    border-radius: 8px;
    background: var(--metal);
    box-shadow: var(--metal-highlight);
    line-height: 1.1;
  }

  .date-badge .d {
    font-size: 17px;
    font-weight: 700;
  }

  .date-badge .m {
    font-size: 10.5px;
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: var(--muted);
  }

  .title {
    flex: 1;
    min-width: 0;
    padding: 4px 6px;
    border: 1px solid transparent;
    border-radius: 6px;
    background: none;
    font-size: 18px;
    font-weight: 650;
  }

  .expanded .title {
    font-size: 21px;
  }

  .title:hover {
    border-color: var(--line);
  }

  .title:focus {
    outline: none;
    border-color: var(--accent);
    box-shadow: 0 0 0 3px var(--accent-soft);
  }

  .meta {
    display: flex;
    flex-wrap: wrap;
    align-items: flex-end;
    gap: 10px 14px;
  }

  .mini {
    display: flex;
    flex-direction: column;
    gap: 3px;
  }

  .hours {
    position: relative;
    display: flex;
    width: 90px;
  }

  .hours .input {
    padding-right: 22px;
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

  .hint {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding-bottom: 7px;
  }

  .editor {
    display: flex;
    min-height: 260px;
  }

  .expanded .editor {
    flex: 1;
    min-height: 0;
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
