<script lang="ts">
  // Okno ⌘K: szukanie w całym vaulcie, skok do projektu / regionu, polecenia.
  import { tick } from "svelte";
  import { backend, type CodeMatch, type ObjectType, type SearchHit, type VaultSummary } from "./api";
  import { kindLabel, looksLikeCode } from "./storage";
  import Icon from "./Icon.svelte";
  import { projectIcon, type IconName } from "./icons";
  import { TYPE_LABELS, fold } from "./wikilink";
  import { t } from "./i18n.svelte";

  let {
    vault,
    currentProject,
    onopenhit,
    onnavigate,
    oncommand,
    onclose,
  }: {
    vault: VaultSummary;
    currentProject: string | null;
    onopenhit: (hit: SearchHit) => void;
    onnavigate: (project: string, region: string | null) => void;
    oncommand: (key: "new-project" | "new-region") => void;
    onclose: () => void;
  } = $props();

  type Item =
    | { kind: "command"; key: "new-project" | "new-region"; label: string; icon: IconName }
    | { kind: "project"; slug: string; title: string; icon: string | null }
    | { kind: "region"; project: string; slug: string; title: string; projectTitle: string }
    | { kind: "hit"; hit: SearchHit }
    | { kind: "code"; match: CodeMatch };

  const TYPE_ICONS: Partial<Record<ObjectType, IconName>> = {
    task: "task",
    note: "note",
    plan: "plan",
    part: "part",
    log: "log",
    spec: "spec",
    expense: "expense",
    storage: "storage",
    file: "file",
    assumption: "assumption",
  };

  let query = $state("");
  let hits = $state<SearchHit[]>([]);
  /** Miejsca w magazynie o kodzie podobnym do wpisanego tekstu. */
  let codes = $state<CodeMatch[]>([]);
  let index = $state(0);
  let input: HTMLInputElement | undefined = $state();
  let list: HTMLDivElement | undefined = $state();
  let timer: ReturnType<typeof setTimeout> | undefined;
  let seq = 0;

  $effect(() => {
    if (input) tick().then(() => input?.focus());
  });

  const projectTitle = (slug: string) => vault.projects.find((p) => p.slug === slug)?.title ?? slug;
  const regionTitle = (project: string, region: string | null) =>
    region ? (vault.projects.find((p) => p.slug === project)?.regions.find((r) => r.slug === region)?.title ?? region) : null;
  const isArchived = (project: string, region: string | null) => {
    const p = vault.projects.find((x) => x.slug === project);
    return !!p && (p.archived || (!!region && !!p.regions.find((r) => r.slug === region)?.archived));
  };

  /** Szukanie w Ruście z małym opóźnieniem (nie przy każdym klawiszu). */
  $effect(() => {
    const q = query.trim();
    clearTimeout(timer);
    if (!q) {
      hits = [];
      codes = [];
      return;
    }
    const my = ++seq;
    timer = setTimeout(async () => {
      const [res, found] = await Promise.all([
        backend.search(q, 30).catch(() => [] as SearchHit[]),
        looksLikeCode(q) ? backend.findCode(q, 5).catch(() => [] as CodeMatch[]) : Promise.resolve([]),
      ]);
      if (my !== seq) return;
      hits = res;
      codes = found;
    }, 120);
  });

  const items = $derived.by((): Item[] => {
    const q = fold(query.trim());
    const out: Item[] = [];
    const active = vault.projects.filter((p) => !p.archived);

    const commands: Item[] = [
      { kind: "command", key: "new-project", get label() {
        return t("Nowy projekt");
      }, icon: "plus" },
      ...(currentProject
        ? [
            {
              kind: "command" as const,
              key: "new-region" as const,
              label: t("Nowy region w: {project}", { project: projectTitle(currentProject) }),
              icon: "plus" as IconName,
            },
          ]
        : []),
    ];

    const places: Item[] = active.flatMap((p) => [
      { kind: "project" as const, slug: p.slug, title: p.title, icon: p.icon },
      ...p.regions
        .filter((r) => !r.archived)
        .map((r) => ({ kind: "region" as const, project: p.slug, slug: r.slug, title: r.title, projectTitle: p.title })),
    ]);

    if (!q) {
      // Bez zapytania: regiony bieżącego projektu i polecenia.
      out.push(...places.filter((i) => i.kind === "region" && i.project === currentProject).slice(0, 8));
      out.push(...commands);
      return out;
    }
    // Kod z pudełka: dokładne trafienie na samej górze, podobne kody za nim.
    out.push(...codes.map((match) => ({ kind: "code" as const, match })));
    const coded = new Set(codes.map((c) => c.object.path));
    out.push(
      ...places
        .filter((i) => (i.kind === "project" || i.kind === "region") && fold(i.title).includes(q))
        .slice(0, 6),
    );
    out.push(...hits.filter((hit) => !coded.has(hit.path)).map((hit) => ({ kind: "hit" as const, hit })));
    out.push(...commands.filter((c) => c.kind === "command" && fold(c.label).includes(q)));
    return out;
  });

  $effect(() => {
    void items;
    index = 0;
  });

  function choose(item: Item | undefined) {
    if (!item) return;
    if (item.kind === "hit") onopenhit(item.hit);
    else if (item.kind === "code") onopenhit({ ...item.match.object, project: item.match.project, snippet: "" });
    else if (item.kind === "project") onnavigate(item.slug, null);
    else if (item.kind === "region") onnavigate(item.project, item.slug);
    else oncommand(item.key);
  }

  function onkey(e: KeyboardEvent) {
    if (e.key === "ArrowDown") {
      e.preventDefault();
      index = Math.min(index + 1, items.length - 1);
      scrollToActive();
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      index = Math.max(index - 1, 0);
      scrollToActive();
    } else if (e.key === "Enter") {
      e.preventDefault();
      choose(items[index]);
    } else if (e.key === "Escape") {
      e.preventDefault();
      onclose();
    }
  }

  function scrollToActive() {
    tick().then(() => list?.querySelector(".item.active")?.scrollIntoView({ block: "nearest" }));
  }
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="overlay" onclick={onclose}>
  <div class="palette" onclick={(e) => e.stopPropagation()} role="dialog" aria-label={t("Szukaj")} tabindex="-1">
    <div class="search">
      <Icon name="search" size={16} />
      <input
        bind:this={input}
        bind:value={query}
        onkeydown={onkey}
        placeholder={t("Szukaj zadań, notatek, części, specyfikacji… albo wpisz polecenie")}
      />
      <kbd>Esc</kbd>
    </div>

    <div class="results" bind:this={list}>
      {#each items as item, i (i)}
        <button
          class="item"
          class:active={i === index}
          onmouseenter={() => (index = i)}
          onclick={() => choose(item)}
        >
          {#if item.kind === "hit"}
            {@const h = item.hit}
            <span class="ic"><Icon name={TYPE_ICONS[h.object_type] ?? "note"} size={15} /></span>
            <span class="main">
              <span class="t">{h.title}</span>
              <span class="meta">
                {TYPE_LABELS[h.object_type] ?? h.object_type}
                {#if regionTitle(h.project, h.region)}· {regionTitle(h.project, h.region)}{/if}
                {#if h.project !== currentProject}· {projectTitle(h.project)}{/if}
                {#if isArchived(h.project, h.region)}<span class="tag arch">archiwum</span>{/if}
              </span>
              {#if h.snippet}<span class="snippet">{h.snippet}</span>{/if}
            </span>
          {:else if item.kind === "code"}
            {@const m = item.match}
            <span class="ic"><Icon name="storage" size={15} /></span>
            <span class="main">
              <span class="t"><span class="code" class:exact={m.exact}>{m.code}</span> {m.object.title}</span>
              <span class="meta">
                {t("Magazyn")} · {kindLabel(m.object.kind)}
                {#if regionTitle(m.project, m.object.region)}· {regionTitle(m.project, m.object.region)}{/if}
                {#if m.project !== currentProject}· {projectTitle(m.project)}{/if}
                {#if !m.exact}· {t("podobny kod")}{/if}
              </span>
            </span>
          {:else if item.kind === "project"}
            <span class="ic"><Icon name={projectIcon(item.icon)} size={15} /></span>
            <span class="main"><span class="t">{item.title}</span><span class="meta">{t("Projekt")}</span></span>
          {:else if item.kind === "region"}
            <span class="ic"><Icon name="panel" size={15} /></span>
            <span class="main">
              <span class="t">{item.title}</span>
              <span class="meta">{t("Region")} · {item.projectTitle}</span>
            </span>
          {:else}
            <span class="ic"><Icon name={item.icon} size={15} /></span>
            <span class="main"><span class="t">{item.label}</span><span class="meta">{t("Polecenie")}</span></span>
          {/if}
          {#if i === index}<span class="enter"><Icon name="enter" size={13} /></span>{/if}
        </button>
      {:else}
        <div class="empty small muted">{query.trim() ? t("Nic nie znaleziono.") : t("Zacznij pisać, żeby szukać.")}</div>
      {/each}
    </div>

    <div class="foot small faint">
      <span><kbd>↑</kbd><kbd>↓</kbd> {t("wybór")}</span>
      <span><kbd>Enter</kbd> {t("otwórz")}</span>
      <span><kbd>⌘K</kbd> {t("otwórz / zamknij")}</span>
    </div>
  </div>
</div>

<style>
  .code {
    margin-right: 4px;
    padding: 0 5px;
    border: 1.5px solid var(--line-strong);
    border-radius: 4px;
    font-family: var(--mono, ui-monospace, monospace);
    font-weight: 700;
    letter-spacing: 0.08em;
  }

  .code.exact {
    border-color: var(--accent);
    color: var(--accent);
  }

  .overlay {
    position: fixed;
    inset: 0;
    z-index: 90;
    display: flex;
    justify-content: center;
    align-items: flex-start;
    padding-top: 12vh;
    background: rgba(30, 37, 43, 0.28);
  }

  .palette {
    display: flex;
    flex-direction: column;
    width: 640px;
    max-width: calc(100vw - 32px);
    max-height: 70vh;
    overflow: hidden;
    border: 1px solid var(--metal-border);
    border-radius: 12px;
    background: var(--surface);
    box-shadow: 0 24px 64px rgba(20, 30, 40, 0.25), 0 2px 8px rgba(20, 30, 40, 0.1);
  }

  .search {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 12px 14px;
    border-bottom: 1px solid var(--line);
    background: var(--metal);
    box-shadow: var(--metal-highlight);
    color: var(--muted);
  }

  .search input {
    flex: 1;
    min-width: 0;
    border: none;
    background: none;
    font-size: 15px;
    color: var(--text);
  }

  .search input:focus {
    outline: none;
  }

  kbd {
    padding: 0 5px;
    border: 1px solid var(--line-strong);
    border-radius: 4px;
    background: var(--surface);
    font-family: inherit;
    font-size: 11px;
    color: var(--muted);
  }

  .results {
    flex: 1;
    overflow-y: auto;
    padding: 6px;
  }

  .item {
    display: flex;
    align-items: flex-start;
    gap: 10px;
    width: 100%;
    padding: 8px 10px;
    border: none;
    border-radius: 7px;
    background: none;
    text-align: left;
  }

  .item.active {
    background: var(--accent-soft);
  }

  .ic {
    display: inline-flex;
    margin-top: 1px;
    color: var(--metal-ink);
  }

  .main {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 1px;
  }

  .t {
    font-weight: 600;
  }

  .meta {
    display: flex;
    align-items: center;
    gap: 4px;
    font-size: 11.5px;
    color: var(--muted);
  }

  .arch {
    padding: 0 5px;
    font-size: 10.5px;
  }

  .snippet {
    font-size: 12px;
    color: var(--muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .enter {
    display: inline-flex;
    align-self: center;
    color: var(--accent);
  }

  .empty {
    padding: 16px 10px;
  }

  .foot {
    display: flex;
    gap: 16px;
    padding: 8px 14px;
    border-top: 1px solid var(--line);
    background: var(--surface-sunken);
  }

  .foot kbd {
    margin-right: 2px;
  }
</style>
