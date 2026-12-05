<script lang="ts">
  // Podgląd dokumentu DOCX (tylko do czytania).
  import { docxToHtml } from "./docx";
  import { t } from "./i18n.svelte";

  let { data }: { data: Blob } = $props();

  const MAX = 50 * 1024 * 1024;
  let html = $state<string | null>(null);
  let error = $state<string | null>(null);

  $effect(() => {
    const blob = data;
    let cancelled = false;
    error = null;
    if (blob.size > MAX) {
      error = t("Ten dokument jest za duży na podgląd (limit to 50 MB). Otwórz go w innym programie.");
      return;
    }
    docxToHtml(blob)
      .then((h) => !cancelled && (html = h))
      .catch(() => !cancelled && (error = t("Nie udało się odczytać dokumentu. Otwórz go w innym programie.")));
    return () => {
      cancelled = true;
    };
  });
</script>

<div class="bar small muted">{t("Uproszczony podgląd. Dokument możesz edytować w innym programie, a zmiany same się tu pojawią.")}</div>
<div class="box">
  {#if error}
    <p class="muted message">{error}</p>
  {:else if html === null}
    <p class="muted message">{t("Wczytywanie dokumentu…")}</p>
  {:else}
    <!-- `safeHtml` zostawia tylko znane elementy, bez skryptów i linków. -->
    <article>{@html html || "<p>Dokument jest pusty.</p>"}</article>
  {/if}
</div>

<style>
  .box {
    flex: 1;
    min-height: 0;
    padding: 16px;
    overflow: auto;
    background: var(--surface-sunken);
  }

  .message {
    margin: 40px auto;
    text-align: center;
  }

  article {
    max-width: 780px;
    margin: 0 auto;
    padding: 36px 44px;
    background: #fff;
    box-shadow: var(--shadow-raised);
    line-height: 1.6;
    overflow-wrap: anywhere;
    user-select: text;
    -webkit-user-select: text;
  }

  article :global(img) {
    max-width: 100%;
    height: auto;
  }

  article :global(table) {
    border-collapse: collapse;
  }

  article :global(:is(td, th)) {
    padding: 4px 8px;
    border: 1px solid var(--line-strong);
    vertical-align: top;
  }
</style>
