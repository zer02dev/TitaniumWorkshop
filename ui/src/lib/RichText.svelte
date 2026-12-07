<script lang="ts">
  // Edytor tekstu z formatowaniem (TipTap). Na wejściu i wyjściu jest Markdown,
  // więc w pliku zostaje czytelny tekst, a w apce widać formatowanie.
  import { onDestroy, onMount, untrack } from "svelte";
  import { Editor } from "@tiptap/core";
  import StarterKit from "@tiptap/starter-kit";
  import { Markdown } from "@tiptap/markdown";
  import { Placeholder } from "@tiptap/extensions";
  import { Slice } from "@tiptap/pm/model";
  import { TableKit } from "@tiptap/extension-table";
  import Image from "@tiptap/extension-image";
  import { backend, isMobile } from "./api";
  import { Embed } from "./embed";
  import { forgetFile } from "./files";
  import Icon from "./Icon.svelte";
  import type { IconName } from "./icons";
  import { getLinkContext } from "./links";
  import { insertMath, MathBlock, MathInline, MathKeys, prepareMath, restoreDollars } from "./math";
  import { hasMath, normalizeMath } from "./math.svelte";
  import { openEditorMenu, type MenuEntry } from "./menu.svelte";
  import { hasDraft, isHeld, registerEditor } from "./saves.svelte";
  import { WikiLink } from "./wikilink";
  import { Callout } from "./callout";
  import { errorText, t } from "./i18n.svelte";

  const links = getLinkContext();

  let {
    path,
    id,
    source,
    extract = (body) => body.trim(),
    compose = (_body, md) => `\n${md.trim()}\n`,
    placeholder = "",
    onsave,
  }: {
    /** Plik, do którego należy treść. */
    path: string;
    /** Obiekt, do którego należy treść (ścieżka może się zmienić razem z tytułem). */
    id: string;
    /** Cała treść obiektu. Edytor pamięta tę, od której zaczęto pisać. */
    source: string;
    /** Część treści pokazywana w edytorze (np. notatka bez checklisty). */
    extract?: (body: string) => string;
    /** Cała treść z nowym tekstem z edytora. */
    compose?: (body: string, markdown: string) => string;
    placeholder?: string;
    /** Wywoływane po wyjściu z edytora, tylko gdy tekst się zmienił.
     *  `base` to treść, od której zaczęto edycję. */
    onsave: (path: string, body: string, base: string, id: string) => void;
  } = $props();

  let el: HTMLDivElement;
  /** Przewijane pole z edytorem i przyciskami tabeli. */
  let box: HTMLDivElement;
  let editor = $state<Editor | null>(null);
  /** Rośnie przy każdej zmianie w edytorze: odświeża stan przycisków. */
  let revision = $state(0);
  /** Tekst pokazany w edytorze. */
  let lastValue = "";
  /** Cała treść, od której zaczęto edycję (po zapisie: ta wysłana). */
  let baseSource = "";
  /** Ostatnia treść z zewnątrz, którą edytor już uwzględnił. */
  let seen = "";
  /** Plik i obiekt z chwili otwarcia: przy zamykaniu `path` i `id` mogą już wskazywać inne.
   *  Po zmianie nazwy pliku zapis znajdzie obiekt po `id`. */
  let ownPath = "";
  let ownId = "";
  let focused = $state(false);
  /** Otwarte pole edycji wzoru. Jest poza edytorem, więc edytor traci wtedy fokus. */
  let editingMath = $state(false);
  /** Były niezapisane zmiany: po ich rozwiązaniu wczytujemy treść od nowa. */
  let hadDraft = false;
  /**
   * Markdown tuż po wczytaniu, w postaci, jaką zapisałby edytor.
   * Zapisujemy tylko, gdy treść różni się od niej, więc samo otwarcie
   * (i drobne "uporządkowanie" formatowania przez edytor) nie zmienia pliku.
   */
  let baseline = "";
  let uploading = $state(0);
  let uploadError = $state<string | null>(null);
  let fileInput: HTMLInputElement | undefined = $state();
  let cameraInput: HTMLInputElement | undefined = $state();
  const canAttach = () => !!links?.attachTarget();

  /** Zapis po chwili przerwy w pisaniu: nagłe zamknięcie nie zabierze więcej. */
  const PAUSE = 2000;
  let pauseTimer: ReturnType<typeof setTimeout> | undefined;

  /** Zapisuje treść, jeśli się zmieniła. */
  function flush() {
    clearTimeout(pauseTimer);
    if (!editor || editor.isDestroyed) return;
    const md = serialize(editor);
    if (md === baseline) return;
    const before = { baseline, lastValue, baseSource };
    const next = compose(baseSource, md);
    baseline = md;
    lastValue = extract(next);
    baseSource = next;
    try {
      // Edytor może znikać: wtedy Svelte pozwala zmieniać stan tylko w `untrack`.
      untrack(() => onsave(ownPath, next, before.baseSource, ownId));
    } catch (e) {
      // Zapis nie ruszył, więc tekst nadal jest niezapisany.
      ({ baseline, lastValue, baseSource } = before);
      throw e;
    }
  }

  /** Zapisuje pliki w vaulcie i wstawia je do treści jako ![[ścieżka]]. */
  async function attach(files: File[], pos?: number) {
    const target = links?.attachTarget();
    if (!editor || !target || files.length === 0) return;
    uploading += files.length;
    uploadError = null;
    const nodes: { type: string; attrs?: Record<string, unknown>; text?: string }[] = [];
    for (const file of files) {
      try {
        const path = await backend.saveAttachment(target.project, target.region, file);
        forgetFile(path);
        nodes.push({ type: "embed", attrs: { target: path } }, { type: "text", text: " " });
      } catch (e) {
        uploadError = t("Nie udało się zapisać {name}: {error}", { name: file.name, error: errorText(e) });
      } finally {
        uploading--;
      }
    }
    if (nodes.length > 0 && editor) {
      if (pos === undefined && !editor.isFocused) {
        // Kursor nie stoi w tekście: zdjęcia lądują na końcu, w osobnym akapicie.
        editor
          .chain()
          .insertContentAt(editor.state.doc.content.size, { type: "paragraph", content: nodes })
          .run();
      } else {
        editor
          .chain()
          .focus()
          .insertContentAt(pos ?? editor.state.selection.to, nodes)
          .run();
      }
      flush();
    }
  }

  const realFiles = (list: FileList | null | undefined) => [...(list ?? [])].filter((f) => f.size > 0);

  function onEditingMath(open: boolean) {
    untrack(() => (editingMath = open));
    if (!open) queueMicrotask(flush);
  }

  /** Wkleja tekst z wzorami jako Markdown. Zwykłe wklejenie zepsułoby LaTeX. */
  function pasteMath(data: DataTransfer | null): boolean {
    // Tekst skopiowany z edytora ma już gotowe wzory.
    if (!editor?.markdown || !data || data.getData("text/html").includes("data-pm-slice")) return false;
    if (editor.isActive("code") || editor.isActive("codeBlock")) return false;
    const text = normalizeMath(data.getData("text/plain").replace(/\r\n?/g, "\n"));
    if (!hasMath(text)) return false;
    const doc = editor.schema.nodeFromJSON(editor.markdown.parse(text));
    editor.view.dispatch(editor.state.tr.replaceSelection(Slice.maxOpen(doc.content)).scrollIntoView());
    return true;
  }

  /** Markdown z edytora, z poprawkami zgodności z Obsidianem. */
  function serialize(e: Editor): string {
    return (
      restoreDollars(e.markdown?.serialize(prepareMath(e.getJSON())) ?? "")
        // Callouty Obsidiana: edytor ucieka nawiasy w "> [!note]".
        .replace(/^((?:>\s*)+)\\\[!([\w-]+)\\\]/gm, "$1[!$2]")
        // Pojedyncza tylda (np. "~320 KM") nie wymaga ucieczki; "~~" (przekreślenie) zostaje.
        .replace(/(?<![~\\])\\~(?!~|\\~)/g, "~")
        // Puste akapity edytor zapisuje jako "&nbsp;": w pliku to zbędny śmieć.
        .replace(/^[ \t]*&nbsp;[ \t]*$/gm, "")
        .replace(/\n{3,}/g, "\n\n")
        .trim()
        // Bez nadmiarowych pustych linii (np. po tabeli).
        .replace(/\n{3,}/g, "\n\n")
    );
  }

  onMount(() => {
    ownPath = path;
    ownId = id;
    baseSource = seen = source;
    lastValue = extract(source);
    editor = new Editor({
      element: el,
      extensions: [
        StarterKit.configure({
          heading: { levels: [2, 3] },
          link: { openOnClick: false },
        }),
        Markdown,
        Placeholder.configure({ placeholder: () => placeholder }),
        TableKit.configure({ table: { resizable: false } }),
        Callout,
        Embed,
        MathInline.configure({ onEditing: onEditingMath }),
        MathBlock.configure({ onEditing: onEditingMath }),
        MathKeys,
        // Zwykłe obrazki Markdown ![opis](adres): zachowujemy je przy edycji.
        Image.configure({ inline: true }),
        WikiLink.configure({
          items: (q) => links?.items(q) ?? [],
          onOpen: (target) => links?.open(target),
        }),
      ],
      content: lastValue,
      contentType: "markdown",
      editorProps: {
        // Wklejenie zdjęcia ze schowka (np. zrzut ekranu).
        handlePaste: (_view, event) => {
          const files = realFiles(event.clipboardData?.files);
          if (files.length === 0 || !canAttach()) return pasteMath(event.clipboardData);
          attach(files);
          return true;
        },
        // Przeciągnięcie plików z Findera / pulpitu.
        handleDrop: (view, event, _slice, moved) => {
          const files = realFiles(event.dataTransfer?.files);
          if (moved || files.length === 0 || !canAttach()) return false;
          event.preventDefault();
          attach(files, view.posAtCoords({ left: event.clientX, top: event.clientY })?.pos);
          return true;
        },
      },
      onTransaction: () => {
        // Poza bieżącym przebiegiem Svelte (transakcja może przyjść w trakcie renderu).
        queueMicrotask(() => revision++);
      },
      onCreate: ({ editor }) => {
        baseline = serialize(editor);
      },
      onUpdate: ({ editor }) => {
        // Tekst może dojść już po wyjściu z edytora (np. autokorekta, dyktowanie).
        if (!focused && !editor.isFocused && !editingMath) queueMicrotask(flush);
        else {
          clearTimeout(pauseTimer);
          pauseTimer = setTimeout(flush, PAUSE);
        }
      },
      onFocus: () => {
        untrack(() => (focused = true));
      },
      onBlur: () => {
        // Nieudany zapis nie może zostawić edytora w stanie „pisze”.
        try {
          flush();
        } finally {
          untrack(() => (focused = false));
        }
      },
    });
    return registerEditor(flush);
  });

  /** Kliknięcie w tekst, gdy edytor nie ma fokusu: WebKit przy nadaniu fokusu
   *  przewija edytor do początku. Kursor ma zostać tam, gdzie kliknięto. */
  function keepScroll() {
    if (editor?.isFocused) return;
    const saved: [HTMLElement, number][] = [];
    for (let box: HTMLElement | null = el; box; box = box.parentElement) {
      if (box.scrollHeight > box.clientHeight) saved.push([box, box.scrollTop]);
    }
    const until = performance.now() + 300;
    const restore = () => {
      for (const [box, top] of saved) if (box.scrollTop !== top) box.scrollTop = top;
    };
    const watch = () => {
      restore();
      if (performance.now() < until) requestAnimationFrame(watch);
      // Później fokus może przyjść z innego powodu: wtedy przewijanie jest właściwe.
      else el.removeEventListener("focusin", restore);
    };
    el.addEventListener("focusin", restore, { once: true });
    requestAnimationFrame(watch);
    // Fokus bez przewijania, zanim przeglądarka nada go sama. Kursor ustawi kliknięcie.
    editor?.view.dom.focus({ preventScroll: true });
  }

  // --- Tabele: przyciski na krawędzi i menu pod prawym przyciskiem ---

  /** Położenie tabeli pod kursorem względem przewijanego pola. */
  let edges = $state<{ left: number; top: number; width: number; height: number; right: number; bottom: number } | null>(
    null,
  );
  let hovered: HTMLTableElement | null = null;

  function trackTable(e: MouseEvent) {
    const target = e.target as Element;
    if (target.closest?.(".edge")) return;
    const table = target.closest?.(".ProseMirror table") as HTMLTableElement | null;
    const area = box.getBoundingClientRect();
    if (!table) {
      // Kursor w drodze do paska z plusem (tuż za krawędzią tabeli).
      const x = e.clientX - area.left + box.scrollLeft;
      const y = e.clientY - area.top + box.scrollTop;
      const near = (d: number) => d >= -2 && d <= 24;
      const keep =
        edges &&
        ((near(x - edges.right) && y >= edges.top && y <= edges.bottom) ||
          (near(y - edges.bottom) && x >= edges.left && x <= edges.left + edges.width));
      if (!keep) edges = null;
      return;
    }
    hovered = table;
    const t = table.getBoundingClientRect();
    // Szeroka tabela przewija się w poziomie: plus stoi przy widocznej krawędzi.
    const shown = (table.closest(".tableWrapper") ?? table).getBoundingClientRect();
    const left = t.left - area.left + box.scrollLeft;
    const top = t.top - area.top + box.scrollTop;
    edges = {
      left,
      top,
      width: Math.min(t.width, shown.width),
      height: t.height,
      right: Math.min(t.right, shown.right) - area.left + box.scrollLeft,
      bottom: top + t.height,
    };
  }

  /** Kursor w komórce: polecenia tabeli działają na komórce z kursorem. */
  function selectCell(cell: Element) {
    if (!editor) return;
    const inner = cell.querySelector("p") ?? cell;
    editor.chain().focus().setTextSelection(editor.view.posAtDOM(inner, 0)).run();
  }

  function addAtEdge(what: "row" | "column") {
    const table = hovered;
    if (!editor || !table?.isConnected) return;
    const rows = table.rows;
    if (what === "row") {
      const last = rows[rows.length - 1];
      selectCell(last.cells[0]);
      editor.chain().focus().addRowAfter().run();
      // Kursor w pierwszej komórce nowego wiersza.
      const added = table.rows[table.rows.length - 1];
      if (added && added !== last) selectCell(added.cells[0]);
    } else {
      const first = rows[0];
      selectCell(first.cells[first.cells.length - 1]);
      editor.chain().focus().addColumnAfter().run();
    }
    flush();
    edges = null;
  }

  function tableMenu(e: MouseEvent) {
    const cell = (e.target as Element).closest?.(".ProseMirror td, .ProseMirror th");
    if (!editor || !cell) return;
    const run = (command: (e: Editor) => boolean) => () => {
      selectCell(cell);
      if (editor && command(editor)) flush();
    };
    const entries: MenuEntry[] = [
      { header: t("Tabela") },
      { label: t("Wiersz powyżej"), icon: "plus", run: run((x) => x.chain().focus().addRowBefore().run()) },
      { label: t("Wiersz poniżej"), icon: "plus", run: run((x) => x.chain().focus().addRowAfter().run()) },
      { label: t("Kolumna z lewej"), icon: "plus", run: run((x) => x.chain().focus().addColumnBefore().run()) },
      { label: t("Kolumna z prawej"), icon: "plus", run: run((x) => x.chain().focus().addColumnAfter().run()) },
      "separator",
      { label: t("Usuń wiersz"), icon: "trash", run: run((x) => x.chain().focus().deleteRow().run()) },
      { label: t("Usuń kolumnę"), icon: "trash", run: run((x) => x.chain().focus().deleteColumn().run()) },
      { label: t("Usuń tabelę"), icon: "trash", danger: true, run: run((x) => x.chain().focus().deleteTable().run()) },
    ];
    openEditorMenu(e, entries);
  }

  onDestroy(() => {
    // Np. obiekt zniknął z listy w trakcie pisania: tekst i tak trafia do zapisu.
    flush();
    editor?.destroy();
  });

  // Zmiana z zewnątrz (zmiana pliku na dysku): podmieniamy treść, ale nigdy
  // w trakcie pisania, zapisu ani gdy są niezapisane zmiany.
  $effect(() => {
    const next = source;
    const busy = focused || editingMath;
    const held = isHeld(path, id);
    const draft = hasDraft(path, id);
    if (!editor) return;
    if (draft) hadDraft = true;
    // Zmieniła się tylko inna część treści (np. checklista): tekst zostaje.
    if (next !== seen && extract(next) === extract(baseSource)) {
      seen = next;
      baseSource = next;
    }
    if (busy || held || (next === seen && !hadDraft)) return;
    seen = next;
    hadDraft = false;
    baseSource = next;
    const text = extract(next);
    if (text === lastValue) return;
    lastValue = text;
    editor.commands.setContent(text, { contentType: "markdown", emitUpdate: false });
    baseline = serialize(editor);
  });

  type Tool = {
    title: string;
    label?: string;
    icon?: IconName;
    active: (e: Editor) => boolean;
    run: (e: Editor) => void;
  };

  const TOOLS: (Tool | "sep")[] = [
    {
      get title() {
        return t("Pogrubienie (⌘B)");
      },
      label: "B",
      active: (e) => e.isActive("bold"),
      run: (e) => e.chain().focus().toggleBold().run(),
    },
    {
      get title() {
        return t("Kursywa (⌘I)");
      },
      label: "I",
      active: (e) => e.isActive("italic"),
      run: (e) => e.chain().focus().toggleItalic().run(),
    },
    {
      get title() {
        return t("Przekreślenie");
      },
      label: "S",
      active: (e) => e.isActive("strike"),
      run: (e) => e.chain().focus().toggleStrike().run(),
    },
    "sep",
    {
      get title() {
        return t("Nagłówek");
      },
      label: "H",
      active: (e) => e.isActive("heading"),
      run: (e) => e.chain().focus().toggleHeading({ level: 2 }).run(),
    },
    {
      get title() {
        return t("Lista");
      },
      icon: "list",
      active: (e) => e.isActive("bulletList"),
      run: (e) => e.chain().focus().toggleBulletList().run(),
    },
    {
      get title() {
        return t("Lista numerowana");
      },
      icon: "listOrdered",
      active: (e) => e.isActive("orderedList"),
      run: (e) => e.chain().focus().toggleOrderedList().run(),
    },
    {
      get title() {
        return t("Cytat");
      },
      icon: "quote",
      active: (e) => e.isActive("blockquote"),
      run: (e) => e.chain().focus().toggleBlockquote().run(),
    },
    {
      get title() {
        return t("Ramka (Uwaga, Wskazówka, Info…)");
      },
      icon: "callout",
      active: (e) => e.isActive("callout"),
      run: (e) => e.chain().focus().toggleCallout().run(),
    },
    {
      get title() {
        return t("Tabela");
      },
      icon: "table",
      active: (e) => e.isActive("table"),
      run: (e) => e.chain().focus().insertTable({ rows: 3, cols: 3, withHeaderRow: true }).run(),
    },
    {
      get title() {
        return t("Kod");
      },
      icon: "code",
      active: (e) => e.isActive("code"),
      run: (e) => e.chain().focus().toggleCode().run(),
    },
    {
      get title() {
        return t("Wzór LaTeX ($…$ w tekście, $$…$$ w osobnym wierszu)");
      },
      label: "∑",
      active: (e) => e.isActive("mathInline") || e.isActive("mathBlock"),
      run: insertMath,
    },
  ];
</script>

<div class="rich">
  <div class="toolbar" role="toolbar" aria-label={t("Formatowanie")}>
    {#each TOOLS as tool, i (i)}
      {#if tool === "sep"}
        <span class="sep"></span>
      {:else}
        <button
          type="button"
          class="tool"
          class:active={revision >= 0 && editor !== null && tool.active(editor)}
          title={tool.title}
          onmousedown={(e) => e.preventDefault()}
          onclick={() => editor && tool.run(editor)}
        >
          {#if tool.icon}
            <Icon name={tool.icon} size={14} />
          {:else}
            <span class="glyph {tool.label}">{tool.label}</span>
          {/if}
        </button>
      {/if}
    {/each}
    {#if canAttach()}
      <span class="sep"></span>
      <button
        type="button"
        class="tool"
        title={t("Dodaj zdjęcie lub plik (możesz też wkleić ⌘V albo przeciągnąć)")}
        onmousedown={(e) => e.preventDefault()}
        onclick={() => fileInput?.click()}
      >
        <Icon name="image" size={14} />
      </button>
      <input
        bind:this={fileInput}
        type="file"
        multiple
        accept="image/*,application/pdf"
        hidden
        onchange={(e) => {
          const input = e.currentTarget as HTMLInputElement;
          attach(realFiles(input.files));
          input.value = "";
        }}
      />
      {#if isMobile}
        <!-- Na telefonie `capture` otwiera od razu aparat (WebView Tauri obsługuje go przez ACTION_IMAGE_CAPTURE). -->
        <button
          type="button"
          class="tool"
          title={t("Zrób zdjęcie aparatem")}
          onmousedown={(e) => e.preventDefault()}
          onclick={() => cameraInput?.click()}
        >
          <Icon name="camera" size={14} />
        </button>
        <input
          bind:this={cameraInput}
          type="file"
          accept="image/*"
          capture="environment"
          hidden
          onchange={(e) => {
            const input = e.currentTarget as HTMLInputElement;
            attach(realFiles(input.files));
            input.value = "";
          }}
        />
      {/if}
    {/if}
    {#if uploading > 0}
      <span class="upload small muted">{t("Zapisywanie zdjęć…")}</span>
    {:else if uploadError}
      <span class="upload small error" title={uploadError}>{uploadError}</span>
    {/if}
  </div>
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    class="content"
    bind:this={box}
    onmousedowncapture={keepScroll}
    onmousemove={trackTable}
    onmouseleave={() => (edges = null)}
    oncontextmenu={tableMenu}
  >
    <div class="doc" bind:this={el}></div>
    {#if edges}
      <button
        type="button"
        class="edge edge-col"
        title={t("Dodaj kolumnę")}
        style:left="{edges.right}px"
        style:top="{edges.top}px"
        style:height="{edges.height}px"
        onmousedown={(e) => e.preventDefault()}
        onclick={() => addAtEdge("column")}
      >
        <Icon name="plus" size={11} />
      </button>
      <button
        type="button"
        class="edge edge-row"
        title={t("Dodaj wiersz")}
        style:left="{edges.left}px"
        style:top="{edges.bottom}px"
        style:width="{edges.width}px"
        onmousedown={(e) => e.preventDefault()}
        onclick={() => addAtEdge("row")}
      >
        <Icon name="plus" size={11} />
      </button>
    {/if}
  </div>
</div>

<style>
  .rich {
    display: flex;
    flex-direction: column;
    flex: 1;
    min-width: 0;
    min-height: 0;
    border: 1px solid var(--line-strong);
    border-radius: 6px;
    background: var(--surface);
  }

  .rich:focus-within {
    border-color: var(--accent);
    box-shadow: 0 0 0 3px var(--accent-soft);
  }

  .toolbar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 1px;
    padding: 3px;
    border-bottom: 1px solid var(--line);
    background: var(--metal);
    border-radius: 6px 6px 0 0;
    box-shadow: var(--metal-highlight);
  }

  .tool {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 26px;
    height: 24px;
    border: 1px solid transparent;
    border-radius: 5px;
    background: none;
    color: var(--metal-ink);
  }

  .tool:hover {
    background: rgba(255, 255, 255, 0.8);
    border-color: var(--line-strong);
  }

  .tool.active {
    background: var(--surface);
    border-color: var(--metal-border);
    box-shadow: var(--shadow);
    color: var(--accent);
  }

  .glyph {
    font-size: 13px;
    font-weight: 600;
    line-height: 1;
  }

  .glyph.B {
    font-weight: 800;
  }

  .glyph.I {
    font-style: italic;
    font-family: Georgia, serif;
  }

  .glyph.S {
    text-decoration: line-through;
  }

  .upload {
    margin-left: auto;
    padding: 0 6px;
  }

  .upload.error {
    color: var(--danger);
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .sep {
    width: 1px;
    height: 16px;
    margin: 0 4px;
    background: var(--line-strong);
  }

  .content {
    position: relative;
    display: flex;
    flex-direction: column;
    flex: 1;
    overflow-y: auto;
    padding: 8px 10px;
    cursor: text;
  }

  .doc {
    display: flex;
    flex-direction: column;
    flex: 1 0 auto;
  }

  /* Pasek z plusem przy prawej i dolnej krawędzi tabeli. */
  .edge {
    position: absolute;
    z-index: 2;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 0;
    border: 1px solid var(--metal-border);
    border-radius: 4px;
    background: var(--metal);
    color: var(--metal-ink);
    opacity: 0.55;
    cursor: pointer;
    animation: edge-in 0.12s ease-out;
  }

  .edge:hover {
    border-color: var(--accent);
    background: var(--accent-soft);
    color: var(--accent);
    opacity: 1;
  }

  .edge-col {
    width: 14px;
    margin-left: 3px;
  }

  .edge-row {
    height: 14px;
    margin-top: 3px;
  }

  @keyframes edge-in {
    from {
      opacity: 0;
    }
  }

  .content :global(.ProseMirror) {
    flex: 1;
    outline: none;
    line-height: 1.55;
  }

  .content :global(.ProseMirror > * + *) {
    margin-top: 0.5em;
  }

  .content :global(p) {
    margin: 0;
  }

  .content :global(h2) {
    margin: 0.6em 0 0.2em;
    font-size: 15px;
    font-weight: 650;
  }

  .content :global(h3) {
    margin: 0.5em 0 0.2em;
    font-size: 14px;
    font-weight: 650;
  }

  .content :global(ul),
  .content :global(ol) {
    margin: 0;
    padding-left: 1.3em;
  }

  .content :global(blockquote) {
    margin: 0;
    padding: 2px 0 2px 10px;
    border-left: 3px solid var(--metal-border);
    color: var(--muted);
  }

  .content :global(code) {
    padding: 1px 4px;
    border-radius: 4px;
    background: var(--surface-sunken);
    border: 1px solid var(--line);
    font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
    font-size: 0.88em;
  }

  .content :global(pre) {
    padding: 8px 10px;
    border-radius: 6px;
    background: var(--surface-sunken);
    border: 1px solid var(--line);
  }

  .content :global(pre code) {
    padding: 0;
    border: none;
  }

  .content :global(a) {
    color: var(--accent);
  }

  /* Szeroka tabela przewija się w poziomie, zamiast rozpychać edytor. */
  .content :global(.tableWrapper) {
    overflow-x: auto;
  }

  .content :global(table) {
    border-collapse: collapse;
    margin: 0.4em 0;
    font-size: 13px;
  }

  .content :global(th),
  .content :global(td) {
    min-width: 60px;
    padding: 4px 10px;
    border: 1px solid var(--line-strong);
    text-align: left;
    vertical-align: top;
  }

  .content :global(th) {
    background: var(--metal);
    font-weight: 600;
  }

  .content :global(td p),
  .content :global(th p) {
    margin: 0;
  }

  .content :global(.selectedCell) {
    background: var(--accent-soft);
  }

  .content :global(p.is-editor-empty:first-child::before) {
    content: attr(data-placeholder);
    float: left;
    height: 0;
    color: var(--faint);
    pointer-events: none;
  }
</style>
