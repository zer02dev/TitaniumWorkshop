<script lang="ts">
  // Krótki podpis zapisywany po chwili przerwy w pisaniu i po wyjściu z pola.
  import { onDestroy } from "svelte";
  import { registerEditor } from "./saves.svelte";

  let {
    value,
    placeholder,
    autofocus = false,
    onsave,
    onfreeze,
    onfocus,
  }: {
    value: string;
    placeholder: string;
    autofocus?: boolean;
    onsave: (value: string) => void;
    /** W trakcie pisania zmiany z dysku nie mogą podmienić opisu. */
    onfreeze: (on: boolean) => void;
    onfocus?: () => void;
  } = $props();

  // svelte-ignore state_referenced_locally
  let text = $state(value);
  let input: HTMLInputElement | undefined = $state();
  let dirty = false;
  let frozen = false;
  let timer: ReturnType<typeof setTimeout> | undefined;

  $effect(() => {
    const next = value;
    if (!dirty) text = next;
  });

  // Pole może się pojawić chwilę wcześniej, niż dostanie `autofocus`.
  $effect(() => {
    if (!autofocus) return;
    input?.focus();
    input?.select();
  });

  function commit() {
    clearTimeout(timer);
    if (!dirty) return;
    dirty = false;
    onsave(text);
  }

  function freeze(on: boolean) {
    if (frozen === on) return;
    frozen = on;
    onfreeze(on);
  }

  /** Znikające pole też traci fokus, a Svelte nie pozwala wtedy nic zapisać. */
  function left() {
    setTimeout(() => {
      if (document.activeElement === input) return;
      commit();
      freeze(false);
    });
  }

  const unregister = registerEditor(commit);
  onDestroy(() => {
    unregister();
    commit();
    freeze(false);
  });
</script>

<input
  class="label"
  bind:this={input}
  bind:value={text}
  {placeholder}
  aria-label={placeholder}
  oninput={() => {
    dirty = true;
    clearTimeout(timer);
    timer = setTimeout(commit, 700);
  }}
  onfocus={() => {
    freeze(true);
    onfocus?.();
  }}
  onblur={left}
  onkeydown={(e) => {
    if (e.key === "Enter" || e.key === "Escape") {
      e.stopPropagation();
      e.currentTarget.blur();
    }
  }}
/>

<style>
  .label {
    flex: 1;
    min-width: 0;
    padding: 3px 6px;
    border: 1px solid transparent;
    border-radius: 5px;
    background: none;
    color: var(--text);
    font: inherit;
  }

  .label:hover {
    border-color: var(--line);
  }

  .label:focus {
    border-color: var(--accent);
    background: var(--surface);
    outline: none;
  }
</style>
