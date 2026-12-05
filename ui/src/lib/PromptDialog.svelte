<script lang="ts">
  // Proste okno z jednym polem (np. nazwa nowego regionu) i opcjonalnym checkboxem.
  import { tick } from "svelte";
  import Icon from "./Icon.svelte";
  import { t } from "./i18n.svelte";

  let {
    title,
    label,
    placeholder = "",
    confirmLabel = t("Utwórz"),
    checkbox = null,
    initial = "",
    error = null,
    busy = false,
    onconfirm,
    oncancel,
  }: {
    title: string;
    label: string;
    placeholder?: string;
    confirmLabel?: string;
    checkbox?: { label: string; hint?: string; checked: boolean } | null;
    /** Wartość na początku (np. obecna nazwa). */
    initial?: string;
    error?: string | null;
    busy?: boolean;
    onconfirm: (value: string, checked: boolean) => void;
    oncancel: () => void;
  } = $props();

  // svelte-ignore state_referenced_locally
  let value = $state(initial);
  let checked = $state(false);
  let input: HTMLInputElement | undefined = $state();

  $effect(() => {
    checked = checkbox?.checked ?? false;
  });

  $effect(() => {
    if (input) tick().then(() => input?.select());
  });

  function submit() {
    if (value.trim() && !busy) onconfirm(value.trim(), checked);
  }
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="overlay" onclick={oncancel}>
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <form
    class="dialog"
    onclick={(e) => e.stopPropagation()}
    onsubmit={(e) => {
      e.preventDefault();
      submit();
    }}
    onkeydown={(e) => e.key === "Escape" && oncancel()}
  >
    <div class="head">
      <span class="title">{title}</span>
      <button type="button" class="icon-btn" onclick={oncancel} title={t("Zamknij")}><Icon name="close" size={14} /></button>
    </div>
    <label class="field">
      <span class="small muted">{label}</span>
      <input class="input" bind:this={input} bind:value {placeholder} />
    </label>
    {#if checkbox}
      <label class="check">
        <input type="checkbox" bind:checked />
        <span>
          {checkbox.label}
          {#if checkbox.hint}<span class="hint small muted">{checkbox.hint}</span>{/if}
        </span>
      </label>
    {/if}
    {#if error}<div class="error small" role="alert"><Icon name="warning" size={13} /> {error}</div>{/if}
    <div class="actions">
      <button type="button" class="btn" onclick={oncancel}>{t("Anuluj")}</button>
      <button type="submit" class="btn primary" disabled={!value.trim() || busy}>{confirmLabel}</button>
    </div>
  </form>
</div>

<style>
  .overlay {
    position: fixed;
    inset: 0;
    z-index: 80;
    display: flex;
    align-items: flex-start;
    justify-content: center;
    padding-top: 14vh;
    background: rgba(30, 37, 43, 0.28);
  }

  .dialog {
    display: flex;
    flex-direction: column;
    gap: 14px;
    width: 440px;
    max-width: calc(100vw - 32px);
    padding: 16px 18px;
    border: 1px solid var(--metal-border);
    border-radius: 10px;
    background: var(--surface);
    box-shadow: 0 18px 48px rgba(20, 30, 40, 0.22), 0 2px 8px rgba(20, 30, 40, 0.1);
  }

  .head {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }

  .title {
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
    gap: 4px;
  }

  .check {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    cursor: pointer;
  }

  .check input {
    margin-top: 3px;
    accent-color: var(--accent);
  }

  .hint {
    display: block;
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
