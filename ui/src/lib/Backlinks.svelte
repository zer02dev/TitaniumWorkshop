<script lang="ts">
  // "Wspomniane w": obiekty, które linkują do bieżącego.
  import { backend, type ObjectRef } from "./api";
  import Icon from "./Icon.svelte";
  import { getLinkContext } from "./links";
  import { TYPE_LABELS } from "./wikilink";
  import { t } from "./i18n.svelte";

  let {
    slug,
    hide,
  }: {
    slug: string;
    /** Pomija obiekty pokazane już w innym miejscu (np. zawartość pudła). */
    hide?: (ref: ObjectRef) => boolean;
  } = $props();

  const links = getLinkContext();
  let all = $state<ObjectRef[]>([]);
  const refs = $derived(hide ? all.filter((r) => !hide(r)) : all);

  $effect(() => {
    const project = links?.project();
    void links?.version();
    const s = slug;
    if (!project) return;
    backend.backlinks(project, s).then(
      (r) => {
        if (s === slug) all = r;
      },
      () => {
        all = [];
      },
    );
  });
</script>

<div class="backlinks">
  <span class="label"><Icon name="link" size={12} /> {t("Wspomniane w")} <span class="num">{refs.length}</span></span>
  {#each refs as r (r.path)}
    <button class="ref" onclick={() => links?.openRef(r)}>
      <span class="ref-title">{r.title}</span>
      <span class="ref-meta">{TYPE_LABELS[r.object_type] ?? r.object_type}</span>
    </button>
  {:else}
    <span class="none small faint">{t("Nic jeszcze nie linkuje do tego miejsca.")}</span>
  {/each}
</div>

<style>
  .backlinks {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
  }

  .label {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    margin-right: 4px;
    font-size: 11px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--faint);
  }

  .ref {
    display: inline-flex;
    align-items: baseline;
    gap: 6px;
    padding: 2px 8px;
    border: 1px solid var(--line-strong);
    border-radius: 5px;
    background: var(--surface);
  }

  .ref:hover {
    border-color: var(--accent);
  }

  .ref-title {
    font-weight: 550;
    color: var(--accent);
  }

  .ref-meta {
    font-size: 11px;
    color: var(--muted);
  }
</style>
