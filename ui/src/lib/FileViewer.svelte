<script lang="ts">
  // Jeden plik: podgląd albo edytor, a obok znaczniki i zakładki.
  import { backend, type ObjectData } from "./api";
  import { colorValue, PRESET_COLORS } from "./canvas";
  import DocxView from "./DocxView.svelte";
  import { createFileNotes, type Bookmark, type Mark, type MarkTools } from "./fileNotes.svelte";
  import { canOpen, fileKind, formatSize, type FileEntry } from "./fileList";
  import Icon from "./Icon.svelte";
  import ImageView from "./ImageView.svelte";
  import LabelInput from "./LabelInput.svelte";
  import { openMenu } from "./menu.svelte";
  import PdfView from "./PdfView.svelte";
  import PromptDialog from "./PromptDialog.svelte";
  import TextFile from "./TextFile.svelte";
  import { errorText, t } from "./i18n.svelte";

  let {
    entry,
    wide = $bindable(),
    renaming = $bindable(),
    onsaved,
    ondelete,
  }: {
    entry: FileEntry;
    wide: boolean;
    /** Okno zmiany tytułu (otwiera je też menu na liście). */
    renaming: boolean;
    onsaved: (note: ObjectData) => void;
    ondelete: () => void;
  } = $props();

  // Komponent jest osobny dla każdego pliku ({#key} w FilesView).
  // svelte-ignore state_referenced_locally
  const path = entry.path;
  const kind = fileKind(path);
  const notes = createFileNotes(path, () => entry.notes, (note) => onsaved(note));

  const title = $derived(notes.list[0]?.title ?? entry.name);
  const missing = $derived(entry.file === null);
  const marked = kind === "image" || kind === "pdf";
  /** Zmienia się razem z plikiem, więc wczytuje go od nowa. */
  const stamp = $derived(entry.file ? `${entry.file.size}:${entry.file.modified}` : "");

  let data = $state.raw<Blob | null>(null);
  let error = $state<string | null>(null);

  $effect(() => {
    if (!stamp || kind === "text" || kind === "other") return;
    let cancelled = false;
    backend
      .readFile(path)
      .then((blob) => {
        if (cancelled) return;
        data = blob;
        error = null;
      })
      .catch((e) => !cancelled && (error = errorText(e)));
    return () => {
      cancelled = true;
    };
  });

  async function run(fn: () => Promise<void>) {
    error = null;
    try {
      await fn();
    } catch (e) {
      error = errorText(e);
    }
  }

  // --- Tytuł ---

  let renameError = $state<string | null>(null);
  let renameBusy = $state(false);

  async function rename(next: string) {
    renameBusy = true;
    const ok = next === title || (await notes.rename(next));
    renameBusy = false;
    renameError = ok ? null : notes.error;
    if (ok) renaming = false;
  }

  // --- Znaczniki i zakładki ---

  let view: { show: (mark: Mark) => void; goTo?: (page: number) => void } | undefined = $state();
  let page = $state(1);
  let pdfReady = $state(false);
  let adding = $state(false);
  let color = $state("1");
  let labels = $state(true);
  let selected = $state<string | null>(null);
  /** Nowy element, którego pole z podpisem ma dostać fokus. */
  let fresh = $state<string | null>(null);
  let undo = $state.raw<{ text: string; run: () => void } | null>(null);

  const ready = $derived(!missing && data !== null && (kind === "image" || pdfReady));

  const tools: MarkTools = {
    get marks() {
      return notes.marks;
    },
    get adding() {
      return adding;
    },
    get color() {
      return color;
    },
    get labels() {
      return labels;
    },
    get selected() {
      return selected;
    },
    async add(n, x, y) {
      const key = await notes.addMark(kind === "pdf" ? n : null, x, y, color);
      if (key) selected = fresh = key;
    },
    move: (m, x, y) => void notes.moveMark(m, x, y),
    select: (m) => {
      selected = m.key;
      document.querySelector(`[data-row="${CSS.escape(m.key)}"]`)?.scrollIntoView({ block: "nearest" });
    },
    freeze: notes.freeze,
    menu(e, m) {
      selected = m.key;
      openMenu(e, [
        { header: t("Kolor") },
        ...PRESET_COLORS.map((c) => ({
          label: c.label,
          checked: c.key === m.color,
          run: () => notes.changeMark(m, { color: c.key }),
        })),
        "separator",
        { label: t("Usuń znacznik"), icon: "trash", danger: true, run: () => removeMark(m) },
      ]);
    },
  };

  async function removeMark(m: Mark) {
    const restore = await notes.remove("marks", m);
    if (restore) undo = { text: t("Usunięto znacznik"), run: restore };
  }

  async function removeBookmark(b: Bookmark) {
    const restore = await notes.remove("bookmarks", b);
    if (restore) undo = { text: t("Usunięto zakładkę"), run: restore };
  }

  async function addBookmark() {
    const key = await notes.addBookmark(page, t("Strona {n}", { n: page }));
    if (key) fresh = key;
  }

  function pick(next: string) {
    color = next;
    adding = true;
  }
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && !e.defaultPrevented && (adding = false)} />

{#snippet bar()}
  <button
    class="btn"
    class:primary={adding}
    aria-pressed={adding}
    disabled={!ready}
    title={t("Kliknij, a potem wskaż miejsce. Esc kończy dodawanie.")}
    onclick={() => (adding = !adding)}><Icon name="close" size={13} /> {adding ? t("Wskaż miejsce") : t("Dodaj X")}</button
  >
  <span class="colors">
    {#each PRESET_COLORS as c (c.key)}
      <button
        class="color"
        class:on={color === c.key}
        style:--c={c.value}
        title={c.label}
        aria-label={c.label}
        aria-pressed={color === c.key}
        disabled={!ready}
        onclick={() => pick(c.key)}
      ></button>
    {/each}
  </span>
  <label class="toggle small"><input type="checkbox" bind:checked={labels} /> {t("Podpisy")}</label>
{/snippet}

<section class="card viewer">
  <header class="card-header">
    <span class="names">
      <span class="title">{title}</span>
      {#if title !== entry.name}<span class="small faint">{entry.name}</span>{/if}
    </span>
    <button class="icon-btn" title={t("Zmień tytuł")} onclick={() => (renaming = true)}><Icon name="pencil" size={13} /></button>
    <span class="spacer"></span>
    {#if entry.file}
      <span class="small faint">{formatSize(entry.file.size)}</span>
      {#if canOpen(path)}
        <button class="btn" onclick={() => run(() => backend.openFile(path))}>{t("Otwórz w programie")}</button>
      {/if}
      <button class="icon-btn" title={t("Pokaż w folderze")} onclick={() => run(() => backend.revealFile(path))}>
        <Icon name="folder" size={14} />
      </button>
    {/if}
    <button class="icon-btn" title={t("Usuń")} onclick={ondelete}><Icon name="trash" size={14} /></button>
    <button class="icon-btn" title={wide ? t("Pokaż listę plików") : t("Plik na całą szerokość")} onclick={() => (wide = !wide)}>
      <Icon name={wide ? "collapse" : "expand"} size={14} />
    </button>
  </header>

  {#if error || notes.error}
    <div class="problem small"><Icon name="warning" size={13} /> {error ?? notes.error}</div>
  {/if}

  <div class="body">
    <div class="content">
      {#if missing}
        <div class="message muted">
          <p>{t("Brak tego pliku w vaulcie. Mógł się jeszcze nie zsynchronizować albo zmieniono jego nazwę poza aplikacją.")}</p>
          <p class="small">{t("Znaczniki i zakładki są zachowane.")}</p>
        </div>
      {:else if kind === "text"}
        <TextFile {path} {stamp} />
      {:else if kind === "other"}
        <div class="message muted">
          <p>{t("Nie ma podglądu dla tego typu pliku.")}</p>
          <p class="small">{canOpen(path) ? t("Możesz otworzyć go w innym programie.") : t("Możesz pokazać go w folderze.")}</p>
        </div>
      {:else if !data}
        {#if !error}<p class="message muted">{t("Wczytywanie…")}</p>{/if}
      {:else if kind === "image"}
        <ImageView bind:this={view} {path} {data} {tools} {bar} />
      {:else if kind === "pdf"}
        <PdfView bind:this={view} {data} {tools} {bar} bind:page bind:ready={pdfReady} />
      {:else}
        <DocxView {data} />
      {/if}
    </div>

    {#if marked}
      <aside class="side">
        {#if undo}
          <div class="undo small">
            {undo.text}
            <button
              class="link"
              onclick={() => {
                undo?.run();
                undo = null;
              }}>{t("Cofnij")}</button
            >
          </div>
        {/if}

        {#if kind === "pdf"}
          <div class="side-head">
            <span>{t("Zakładki")}</span>
            <button class="btn" disabled={!ready} title={t("Dodaj zakładkę do strony {n}", { n: page })} onclick={addBookmark}>
              <Icon name="bookmark" size={13} /> {t("Dodaj")}
            </button>
          </div>
          {#each notes.bookmarks as b (b.key)}
            <div class="row" class:here={ready && b.page === page}>
              <button class="jump small" title={t("Przejdź do strony {n}", { n: b.page })} disabled={!ready} onclick={() => view?.goTo?.(b.page)}>
                s. {b.page}
              </button>
              <LabelInput
                value={b.title}
                placeholder={t("Nazwa zakładki")}
                autofocus={fresh === b.key}
                onsave={(v) => notes.changeBookmark(b, v)}
                onfreeze={notes.freeze}
              />
              <button class="icon-btn" title={t("Usuń zakładkę")} onclick={() => removeBookmark(b)}><Icon name="trash" size={12} /></button>
            </div>
          {:else}
            <p class="small muted hint">{t("Zakładka prowadzi do wybranej strony.")}</p>
          {/each}
        {/if}

        <div class="side-head"><span>{t("Znaczniki")}</span></div>
        {#each notes.marks as m (m.key)}
          <div class="item" class:selected={selected === m.key} data-row={m.key}>
            <div class="row">
              <button
                class="x"
                style:--c={colorValue(m.color) ?? "#b45252"}
                title={t("Pokaż znacznik")}
                disabled={!ready}
                onclick={() => {
                  selected = m.key;
                  view?.show(m);
                }}><Icon name="close" size={16} /></button
              >
              <LabelInput
                value={m.label}
                placeholder={t("Podpis")}
                autofocus={fresh === m.key}
                onsave={(v) => notes.changeMark(m, { label: v })}
                onfreeze={notes.freeze}
                onfocus={() => (selected = m.key)}
              />
              {#if kind === "pdf"}<span class="small faint">s. {m.page}</span>{/if}
              <button class="icon-btn" title={t("Usuń znacznik")} onclick={() => removeMark(m)}><Icon name="trash" size={12} /></button>
            </div>
            {#if selected === m.key}
              <div class="colors">
                {#each PRESET_COLORS as c (c.key)}
                  <button
                    class="color"
                    class:on={m.color === c.key}
                    style:--c={c.value}
                    title={c.label}
                    aria-label={c.label}
                    onclick={() => notes.changeMark(m, { color: c.key })}
                  ></button>
                {/each}
              </div>
            {/if}
          </div>
        {:else}
          <p class="small muted hint">{t("Kliknij „Dodaj X” i wskaż miejsce. Znacznik możesz potem przeciągnąć.")}</p>
        {/each}
      </aside>
    {/if}
  </div>
</section>

{#if renaming}
  <PromptDialog
    title={t("Zmień tytuł")}
    label={t("Tytuł w aplikacji (nazwa pliku na dysku się nie zmieni)")}
    confirmLabel={t("Zapisz")}
    initial={title}
    error={renameError}
    busy={renameBusy}
    onconfirm={rename}
    oncancel={() => {
      renaming = false;
      renameError = null;
    }}
  />
{/if}

<style>
  .viewer {
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    overflow: hidden;
  }

  .names {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }

  .names > span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .names .small {
    font-weight: 400;
  }

  .title {
    color: var(--text);
    font-size: 14px;
  }

  header .small,
  header .btn {
    flex: none;
    white-space: nowrap;
  }

  .viewer :global(.spacer) {
    flex: 1;
  }

  .viewer :global(.bar) {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    padding: 7px 10px;
    border-bottom: 1px solid var(--line);
  }

  .viewer :global(.zoom) {
    display: inline-flex;
    gap: 4px;
  }

  .body {
    flex: 1;
    display: flex;
    min-height: 0;
  }

  .content {
    flex: 1;
    display: flex;
    flex-direction: column;
    min-width: 0;
  }

  .message {
    max-width: 420px;
    margin: auto;
    padding: 20px;
    text-align: center;
  }

  .problem {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 7px 12px;
    background: var(--danger-soft);
    color: var(--danger);
  }

  .side {
    flex: none;
    width: 250px;
    padding: 4px 8px 12px;
    border-left: 1px solid var(--line);
    overflow-y: auto;
  }

  .side-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    min-height: 40px;
    padding: 0 4px;
    color: var(--metal-ink);
    font-size: 12.5px;
    font-weight: 650;
  }

  .side-head .btn {
    padding: 3px 8px;
    font-size: 12px;
  }

  .hint {
    margin: 0 4px 10px;
  }

  .row {
    display: flex;
    align-items: center;
    gap: 4px;
  }

  .item {
    border-radius: 7px;
  }

  .item.selected,
  .row.here {
    border-radius: 7px;
    background: var(--accent-soft);
  }

  .item .colors {
    padding: 2px 8px 8px 32px;
  }

  .x,
  .jump,
  .icon-btn {
    display: inline-flex;
    flex: none;
    padding: 5px;
    border: none;
    border-radius: 5px;
    background: none;
    color: var(--muted);
  }

  .x {
    color: var(--c);
  }

  .x :global(svg) {
    stroke-width: 3.5;
  }

  .jump {
    color: var(--accent);
    white-space: nowrap;
  }

  .icon-btn:hover,
  .x:hover:enabled,
  .jump:hover:enabled {
    background: var(--surface-sunken);
    color: var(--text);
  }

  .x:hover:enabled {
    color: var(--c);
  }

  .colors {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }

  .color {
    width: 18px;
    height: 18px;
    padding: 0;
    border: 2px solid var(--surface);
    border-radius: 50%;
    background: var(--c);
    box-shadow: 0 0 0 1px var(--line-strong);
  }

  .color.on {
    box-shadow: 0 0 0 2px var(--c);
  }

  .color:disabled {
    opacity: 0.45;
  }

  .toggle {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    cursor: pointer;
  }

  .toggle input {
    accent-color: var(--accent);
  }

  .undo {
    display: flex;
    justify-content: space-between;
    margin: 6px 0;
    padding: 6px 9px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--surface-sunken);
  }

  .link {
    padding: 0;
    border: none;
    background: none;
    color: var(--accent);
    font-weight: 600;
  }
</style>
