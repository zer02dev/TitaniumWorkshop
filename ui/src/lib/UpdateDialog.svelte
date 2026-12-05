<script lang="ts">
  // Nowa wersja aplikacji: pytanie, pobieranie i ponowne uruchomienie.
  import Icon from "./Icon.svelte";
  import { installUpdate, updates } from "./updates.svelte";
  import { t } from "./i18n.svelte";

  let { prepare }: { prepare: () => Promise<boolean> } = $props();

  const busy = $derived(updates.status === "downloading" || updates.status === "installing");

  function later() {
    if (!busy) updates.dismissed = true;
  }
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="overlay" onclick={later}>
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <div
    class="dialog"
    role="dialog"
    aria-label={t("Nowa wersja")}
    tabindex="-1"
    onclick={(e) => e.stopPropagation()}
    onkeydown={(e) => e.key === "Escape" && later()}
  >
    <div class="head">
      <span class="title">{t("Nowa wersja {version}", { version: updates.version ?? "" })}</span>
      <button type="button" class="icon-btn" onclick={later} disabled={busy} title={t("Zamknij")}>
        <Icon name="close" size={14} />
      </button>
    </div>
    <p class="small muted">
      {t("Masz wersję {version}. Przed instalacją aplikacja zapisze otwarte zmiany i uruchomi się ponownie.", { version: updates.current ?? "" })}
    </p>
    {#if updates.notes}
      <div class="notes small">{updates.notes}</div>
    {/if}
    {#if updates.status === "downloading"}
      <div class="progress" role="progressbar" aria-valuemin="0" aria-valuemax="100" aria-valuenow={Math.round((updates.progress ?? 0) * 100)}>
        <div class="bar" class:unknown={updates.progress === null} style:width={`${Math.round((updates.progress ?? 0.3) * 100)}%`}></div>
      </div>
      <p class="small muted">{t("Pobieranie…")}</p>
    {:else if updates.status === "installing"}
      <p class="small muted">{t("Instalowanie…")}</p>
    {/if}
    {#if updates.error}<div class="error small" role="alert"><Icon name="warning" size={13} /> {updates.error}</div>{/if}
    <div class="actions">
      <button type="button" class="btn" onclick={later} disabled={busy}>{t("Później")}</button>
      <button type="button" class="btn primary" onclick={() => installUpdate(prepare)} disabled={busy}>
        {t("Zainstaluj i uruchom ponownie")}
      </button>
    </div>
  </div>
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
    gap: 12px;
    width: 460px;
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

  .icon-btn:hover:not(:disabled) {
    border-color: var(--line-strong);
    color: var(--text);
  }

  p {
    margin: 0;
  }

  .notes {
    max-height: 200px;
    overflow: auto;
    padding: 8px 10px;
    border: 1px solid var(--line-strong);
    border-radius: 6px;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  .progress {
    height: 6px;
    overflow: hidden;
    border-radius: 3px;
    background: var(--line-strong);
  }

  .bar {
    height: 100%;
    border-radius: 3px;
    background: var(--accent);
    transition: width 0.2s;
  }

  .bar.unknown {
    animation: pulse 1.2s ease-in-out infinite alternate;
  }

  @keyframes pulse {
    from {
      opacity: 0.4;
    }
    to {
      opacity: 1;
    }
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
