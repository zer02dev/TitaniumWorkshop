<script lang="ts">
  // Jedno menu kontekstowe dla całej aplikacji (zob. menu.svelte.ts).
  import { tick } from "svelte";
  import Icon from "./Icon.svelte";
  import { menu, type MenuItem } from "./menu.svelte";
  import { errorText, t } from "./i18n.svelte";

  let { onerror }: { onerror: (message: string) => void } = $props();

  let el: HTMLDivElement | undefined = $state();
  let place = $state({ x: 0, y: 0 });
  /** Pozycja czekająca na potwierdzenie. */
  let asking = $state<MenuItem | null>(null);
  /** Dokąd wraca klawiatura po zamknięciu. */
  let before: HTMLElement | null = null;
  let shown: typeof menu.open = null;

  $effect(() => {
    const open = menu.open;
    if (open === shown) return;
    if (open && !shown) before = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    shown = open;
    asking = null;
    if (open) fit(open);
  });

  /** Ustawia menu przy kursorze tak, żeby nie wyszło poza okno. */
  async function fit(at: { x: number; y: number }) {
    await tick();
    if (!el) return;
    const gap = 6;
    place = {
      x: Math.max(gap, Math.min(at.x, innerWidth - el.offsetWidth - gap)),
      y: Math.max(gap, Math.min(at.y, innerHeight - el.offsetHeight - gap)),
    };
    el.focus({ preventScroll: true });
  }

  function close() {
    if (!menu.open) return;
    menu.open = null;
    before?.focus({ preventScroll: true });
    before = null;
  }

  async function pick(item: MenuItem, confirmed = false) {
    if (item.confirm && !confirmed) {
      asking = item;
      await tick();
      // Przypadkowy Enter nie może niczego usunąć.
      el?.querySelector<HTMLElement>(".cancel")?.focus();
      if (menu.open) place.y = Math.max(6, Math.min(place.y, innerHeight - (el?.offsetHeight ?? 0) - 6));
      return;
    }
    close();
    try {
      await item.run();
    } catch (e) {
      onerror(errorText(e));
    }
  }

  function onkeydown(e: KeyboardEvent) {
    if (!menu.open) return;
    // Skróty aplikacji i okna pod spodem nie mogą działać razem z menu.
    e.stopPropagation();
    if (e.key === "Escape") {
      e.preventDefault();
      close();
      return;
    }
    const step = { ArrowDown: 1, ArrowRight: 1, ArrowUp: -1, ArrowLeft: -1, Tab: e.shiftKey ? -1 : 1 }[e.key];
    if (!step && e.key !== "Home" && e.key !== "End") return;
    e.preventDefault();
    const items = [...(el?.querySelectorAll<HTMLElement>("button") ?? [])];
    const now = items.indexOf(document.activeElement as HTMLElement);
    let next = e.key === "Home" ? 0 : items.length - 1;
    if (step) next = now < 0 ? (step > 0 ? 0 : items.length - 1) : (now + step + items.length) % items.length;
    items[next]?.focus();
  }

  /** Prawy przycisk poza menu otwiera menu w nowym miejscu. */
  async function reopen(e: MouseEvent) {
    e.preventDefault();
    e.stopPropagation();
    const { clientX, clientY } = e;
    close();
    await tick();
    document
      .elementFromPoint(clientX, clientY)
      ?.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX, clientY, button: 2 }));
  }
</script>

<svelte:window onkeydowncapture={onkeydown} onresize={close} onblur={close} />

{#if menu.open}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div
    class="backdrop"
    onclick={(e) => !e.ctrlKey && close()}
    oncontextmenu={reopen}
    onwheel={close}
  ></div>
  <div
    class="menu"
    role="menu"
    tabindex="-1"
    bind:this={el}
    style:left="{place.x}px"
    style:top="{place.y}px"
    oncontextmenu={(e) => {
      e.preventDefault();
      e.stopPropagation();
    }}
  >
    {#if asking}
      {@const item = asking}
      <div class="question">{item.confirm}</div>
      <div class="answers">
        <button class="btn cancel" role="menuitem" onclick={close}>{t("Anuluj")}</button>
        <button class="btn danger" role="menuitem" onclick={() => pick(item, true)}>{item.confirmLabel ?? t("Usuń")}</button>
      </div>
    {:else}
      {#each menu.open.entries as entry, i (i)}
        {#if entry === "separator"}
          <div class="sep" role="separator"></div>
        {:else if "header" in entry}
          <div class="header">{entry.header}</div>
        {:else}
          <button
            class="item"
            class:danger={entry.danger}
            role={entry.checked === undefined ? "menuitem" : "menuitemradio"}
            aria-checked={entry.checked}
            onclick={() => pick(entry)}
            onpointerenter={(e) => e.currentTarget.focus({ preventScroll: true })}
          >
            <span class="ic">
              {#if entry.checked}
                <Icon name="check" size={14} />
              {:else if entry.icon}
                <Icon name={entry.icon} size={14} />
              {/if}
            </span>
            <span class="label">{entry.label}</span>
            {#if entry.keys}<span class="keys">{entry.keys}</span>{/if}
          </button>
        {/if}
      {/each}
    {/if}
  </div>
{/if}

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    z-index: 1100;
  }

  .menu {
    position: fixed;
    z-index: 1101;
    display: flex;
    flex-direction: column;
    gap: 1px;
    min-width: 200px;
    max-width: min(300px, calc(100vw - 12px));
    max-height: calc(100vh - 12px);
    padding: 5px;
    overflow-y: auto;
    border: 1px solid var(--metal-border);
    border-radius: 9px;
    background: var(--surface);
    box-shadow: 0 14px 36px rgba(20, 30, 40, 0.2), 0 2px 6px rgba(20, 30, 40, 0.08);
    outline: none;
    user-select: none;
    -webkit-user-select: none;
  }

  .item {
    display: flex;
    flex-shrink: 0;
    align-items: center;
    gap: 8px;
    width: 100%;
    padding: 5px 8px;
    border: none;
    border-radius: 6px;
    background: none;
    color: var(--text);
    text-align: left;
  }

  .item:focus {
    outline: none;
    background: var(--accent-soft);
    color: var(--accent);
  }

  .item.danger {
    color: var(--danger);
  }

  .item.danger:focus {
    background: var(--danger-soft);
  }

  .ic {
    display: inline-flex;
    flex-shrink: 0;
    width: 14px;
  }

  .label {
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
  }

  .keys {
    color: var(--faint);
    font-size: 12px;
  }

  .header {
    padding: 4px 8px 2px;
    color: var(--faint);
    font-size: 11px;
    font-weight: 600;
  }

  .sep {
    flex-shrink: 0;
    height: 1px;
    margin: 4px 2px;
    background: var(--line);
  }

  .question {
    padding: 6px 8px 8px;
    overflow-wrap: anywhere;
  }

  .answers {
    display: flex;
    justify-content: flex-end;
    gap: 6px;
    padding: 0 4px 4px;
  }
</style>
