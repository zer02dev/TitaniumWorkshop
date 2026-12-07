<script lang="ts">
  // Pasek z przyciskiem wstecz nad szczegółami na pełnym ekranie (telefon).
  import Icon from "./Icon.svelte";
  import { t } from "./i18n.svelte";

  let { label, onback }: { label: string; onback: () => void } = $props();
</script>

<div class="back-bar">
  <button class="back" onclick={onback} title={t("Wstecz")}>
    <Icon name="back" size={18} />
    <span>{label}</span>
  </button>
</div>

<style>
  .back-bar {
    position: sticky;
    top: 0;
    z-index: 2;
    display: flex;
    align-items: center;
    margin: 0 -14px 10px;
    padding: 6px 6px;
    border-bottom: 1px solid var(--line);
    background: var(--surface);
  }

  .back {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    min-height: 40px;
    padding: 4px 10px 4px 4px;
    border: 0;
    border-radius: 8px;
    background: none;
    color: var(--accent, var(--text));
    font-weight: 600;
  }
</style>
