<script lang="ts">
  import { tick } from "svelte";
  import type { ObjectBase, ObjectData, ObjectPatch } from "./api";
  import Backlinks from "./Backlinks.svelte";
  import Icon from "./Icon.svelte";
  import RichText from "./RichText.svelte";
  import { createEdit } from "./saves.svelte";
  import {
    addChecklistItem,
    dotClass,
    dueDate,
    editChecklistItem,
    parseChecklist,
    removeChecklistItem,
    taskColumns,
    taskNote,
    taskStatus,
    toggleChecklistLine,
    withNote,
    type CheckItem,
  } from "./tasks";
  import { t } from "./i18n.svelte";

  let {
    task: incoming,
    autofocus = false,
    expanded = false,
    ontoggleexpand,
    onsave,
    onremove,
    onclose,
  }: {
    task: ObjectData;
    autofocus?: boolean;
    /** Szeroki widok: dane zadania po lewej, duża notatka po prawej. */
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
  const task = $derived(edit.current);
  const openedId = $derived(task.id);

  let title = $state("");
  let due = $state("");
  let newItem = $state("");
  /** Edytowany punkt checklisty (taki jak na początku edycji). */
  let editing = $state.raw<CheckItem | null>(null);
  let itemText = $state("");
  let confirmDelete = $state(false);
  let titleInput: HTMLInputElement | undefined = $state();

  // Synchronizujemy pola tylko, gdy zadanie naprawdę się zmieniło
  // (inne zadanie albo nowa treść z dysku), żeby nie kasować pisanego tekstu.
  let syncedKey = "";
  $effect(() => {
    const key = JSON.stringify([task.id, task.title, task.fields.due ?? null]);
    if (key === syncedKey) return;
    const newTask = !syncedKey.startsWith(`["${task.id}"`);
    syncedKey = key;
    title = task.title;
    due = dueDate(task) ?? "";
    if (newTask) {
      confirmDelete = false;
      newItem = "";
      editing = null;
    }
  });

  // Nowe zadanie: zaznacz tytuł, żeby od razu go nadpisać. Czekamy na tick(),
  // bo wartość pola trafia do DOM dopiero po efektach.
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

  // Po zapisie `task` ma od razu nową treść (zob. createEdit).
  const body = $derived(task.body);
  const status = $derived(taskStatus(task));
  const checklist = $derived(parseChecklist(body));
  const note = $derived(taskNote(body));
  const done = $derived(checklist.filter((i) => i.done).length);

  function saveTitle() {
    const t = title.trim();
    if (!t) {
      title = task.title;
      return;
    }
    if (t !== task.title) edit.save({ title: t });
  }

  function saveDue() {
    if (due !== (dueDate(task) ?? "")) edit.save({ fields: { due: due || null } });
  }

  function toggle(line: number) {
    edit.save({ body: toggleChecklistLine(body, line) });
  }

  function startItem(item: CheckItem) {
    editing = item;
    itemText = item.text;
  }

  function saveItem() {
    const item = editing;
    editing = null;
    // Punkt to jedna linia pliku.
    const text = itemText.replace(/\s+/g, " ").trim();
    if (item && text && text !== item.text) edit.save({ body: editChecklistItem(body, item, text) });
  }

  /** Ustawia kursor na końcu tekstu i dopasowuje wysokość pola. */
  function itemField(node: HTMLTextAreaElement) {
    const fit = () => {
      node.style.height = "auto";
      node.style.height = `${node.scrollHeight}px`;
    };
    fit();
    node.focus();
    node.setSelectionRange(node.value.length, node.value.length);
    node.addEventListener("input", fit);
    return { destroy: () => node.removeEventListener("input", fit) };
  }

  function addItem() {
    if (!newItem.trim()) return;
    edit.save({ body: addChecklistItem(body, newItem) });
    newItem = "";
  }
</script>

<div use:edit.track class="detail" class:expanded>
  <div class="head">
    <span class="tag">{t("Zadanie")}</span>
    <span class="head-actions">
      <button
        class="icon-btn"
        onclick={ontoggleexpand}
        title={expanded ? t("Zwiń panel") : t("Rozszerz panel")}
        aria-pressed={expanded}
      >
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
        title = task.title;
        (e.currentTarget as HTMLInputElement).blur();
      }
    }}
  />

  <div class="body-area">
  <div class="meta-col">
  <div class="field">
    <span class="label">{t("Status")}</span>
    <div class="status-group">
      {#each taskColumns() as s (s.key)}
        <button
          class="status-opt"
          class:active={status === s.key}
          onclick={() => status !== s.key && edit.save({ status: s.key })}
        >
          <span class="status-dot {dotClass(s.key)}"></span>
          {s.label}
        </button>
      {/each}
    </div>
  </div>

  <div class="field">
    <span class="label">{t("Termin")}</span>
    <div class="due-row">
      <input class="input" type="date" bind:value={due} onchange={saveDue} />
      {#if due}
        <button
          class="icon-btn"
          title={t("Usuń termin")}
          onclick={() => {
            due = "";
            saveDue();
          }}><Icon name="close" size={13} /></button
        >
      {/if}
    </div>
  </div>

  <div class="field">
    <span class="label">
      {t("Checklista")}
      {#if checklist.length > 0}<span class="num muted">{done}/{checklist.length}</span>{/if}
    </span>
    <div class="checklist">
      {#each checklist as item (item.line)}
        <div class="check-item" class:done={item.done}>
          <input type="checkbox" checked={item.done} aria-label={item.text} onchange={() => toggle(item.line)} />
          {#if editing?.line === item.line}
            <textarea
              class="item-text"
              rows="1"
              aria-label={t("Treść punktu")}
              bind:value={itemText}
              use:itemField
              onblur={saveItem}
              onkeydown={(e) => {
                if (e.isComposing) return;
                if (e.key === "Enter") {
                  e.preventDefault();
                  saveItem();
                  // Pole musi stracić fokus, zanim zniknie (zob. createEdit).
                  e.currentTarget.blur();
                }
                if (e.key === "Escape") {
                  e.stopPropagation();
                  editing = null;
                  e.currentTarget.blur();
                }
              }}
            ></textarea>
          {:else}
            <button class="item-text" title={t("Edytuj punkt")} onclick={() => startItem(item)}>{item.text || t("(pusty punkt)")}</button>
          {/if}
          <button
            class="item-remove"
            title={t("Usuń punkt")}
            onclick={() => edit.save({ body: removeChecklistItem(body, item) })}><Icon name="close" size={12} /></button
          >
        </div>
      {/each}
      <form
        class="add-item"
        onsubmit={(e) => {
          e.preventDefault();
          addItem();
        }}
      >
        <Icon name="plus" size={13} />
        <input bind:value={newItem} placeholder={t("Dodaj punkt")} />
      </form>
    </div>
  </div>
  </div>

  <div class="field grow">
    <span class="label">{t("Notatka")}</span>
    {#key task.id}
      <RichText
        path={task.path}
        id={task.id}
        source={body}
        extract={taskNote}
        compose={withNote}
        placeholder={t("Opis, ustalenia, wymiary…")}
        onsave={edit.saveBody}
      />
    {/key}
  </div>
  </div>

  <Backlinks slug={task.slug} />

  <div class="footer">
    <code class="path faint" title={task.path}>{task.path}</code>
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
    gap: 16px;
    height: 100%;
    padding: 14px 16px;
  }

  /* Układ: w wąskim panelu wszystko jedno pod drugim,
     w szerokim dane zadania po lewej, notatka po prawej. */
  .body-area,
  .meta-col {
    display: flex;
    flex-direction: column;
    gap: 16px;
  }

  .body-area {
    flex: 1;
    min-height: 0;
  }

  /* Wąski panel: treść przewija się, zamiast ściskać się do wysokości panelu. */
  .detail:not(.expanded) {
    height: auto;
  }

  .detail:not(.expanded) .body-area {
    flex: none;
  }

  .expanded {
    padding: 18px 24px;
  }

  .expanded .title {
    font-size: 20px;
  }

  .expanded .body-area {
    display: grid;
    grid-template-columns: 300px minmax(0, 1fr);
    gap: 28px;
  }

  .expanded .meta-col {
    padding-right: 28px;
    border-right: 1px solid var(--line);
  }

  .expanded .field.grow {
    min-height: 0;
  }

  .head-actions {
    display: flex;
    gap: 2px;
  }

  .head {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }

  .icon-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 26px;
    height: 26px;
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

  .field {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .field.grow {
    flex: 1;
    min-height: 180px;
  }

  .label {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 11px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--faint);
  }

  .status-group {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 4px;
  }

  .status-opt {
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 5px 8px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--surface);
    color: var(--muted);
    text-align: left;
  }

  .status-opt:hover {
    border-color: var(--line-strong);
    color: var(--text);
  }

  .status-opt.active {
    border-color: var(--metal-border);
    background: var(--metal);
    box-shadow: var(--metal-highlight);
    color: var(--text);
    font-weight: 600;
  }

  .due-row {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .due-row .input {
    width: auto;
  }

  .checklist {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .check-item {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    padding: 3px 2px;
  }

  .check-item input {
    flex-shrink: 0;
    margin-top: 2px;
    accent-color: var(--accent);
  }

  .item-text {
    flex: 1;
    min-width: 0;
    padding: 0;
    overflow: hidden;
    border: none;
    background: none;
    color: inherit;
    font: inherit;
    text-align: left;
    overflow-wrap: anywhere;
    resize: none;
    cursor: text;
  }

  textarea.item-text {
    outline: none;
    box-shadow: 0 1px 0 var(--accent);
  }

  .check-item.done button.item-text {
    color: var(--faint);
    text-decoration: line-through;
  }

  .item-remove {
    display: inline-flex;
    flex-shrink: 0;
    padding: 3px;
    border: none;
    border-radius: 4px;
    background: none;
    color: var(--faint);
    opacity: 0;
  }

  .check-item:hover .item-remove,
  .check-item:focus-within .item-remove {
    opacity: 1;
  }

  .item-remove:hover {
    color: var(--danger);
  }

  .add-item {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 3px 2px;
    color: var(--faint);
  }

  .add-item input {
    flex: 1;
    border: none;
    background: none;
    padding: 2px 0;
  }

  .add-item input:focus {
    outline: none;
  }

  .footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding-top: 10px;
    border-top: 1px solid var(--line);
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
