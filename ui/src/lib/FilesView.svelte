<script lang="ts">
  // Moduł Pliki w regionie: foldery ze zdjęciami i dokumentami + podgląd wybranego pliku.
  import { tick, untrack } from "svelte";
  import { backend, type FileList, type FileUse, type ObjectData, type OldFile } from "./api";
  import {
    canOpen,
    existing,
    fileEntries,
    fileKind,
    formatSize,
    isInside,
    KIND_ICONS,
    parentOf,
    type FileEntry,
    type FileKind,
  } from "./fileList";
  import { fileName } from "./files";
  import FileViewer from "./FileViewer.svelte";
  import Icon from "./Icon.svelte";
  import ImportFiles from "./ImportFiles.svelte";
  import { openMenu, type MenuEntry } from "./menu.svelte";
  import PromptDialog from "./PromptDialog.svelte";
  import { currentDrafts, settle, unsaved } from "./saves.svelte";
  import { upsert } from "./text";
  import { fold } from "./wikilink";
  import { compareText, errorText, locale, t, tn } from "./i18n.svelte";
  import BackBar from "./BackBar.svelte";
  import { layout, onBack } from "./layout.svelte";

  let {
    project,
    region,
    version,
    focus = null,
  }: {
    project: string;
    region: string;
    version: number;
    focus?: { path: string; n: number } | null;
  } = $props();

  /** Większych plików nie przyjmuje synchronizacja. */
  const MAX_SIZE = 200 * 1024 * 1024;

  const FILTERS: { key: "all" | "image" | "doc"; label: string }[] = [
    { key: "all", get label() {
        return t("Wszystkie");
      } },
    { key: "image", get label() {
        return t("Zdjęcia");
      } },
    { key: "doc", get label() {
        return t("Dokumenty");
      } },
  ];

  const EMPTY: FileList = { files: [], folders: [] };
  /** Własny typ, żeby nie pomylić pliku z listy z innym przeciąganym elementem. */
  const DRAG_TYPE = "application/x-titanium-file";

  let disk = $state.raw<FileList>(EMPTY);
  let notes = $state.raw<ObjectData[]>([]);
  let loaded = $state(false);
  let error = $state<string | null>(null);
  let query = $state("");
  let filter = $state<"all" | "image" | "doc">("all");
  /** Otwarty folder (`""` = główny). */
  let folder = $state("");
  let selectedPath = $state<string | null>(null);
  // Na telefonie lista i zawartość są osobnymi ekranami, a „wstecz” wraca do listy.
  $effect(() => {
    if (layout.narrow && selectedPath) return onBack(() => (selectedPath = null));
  });
  let wide = $state(localStorage.getItem("files.wide") === "1");
  let renaming = $state(false);
  let adding = $state<string | null>(null);
  /** Folder, do którego trafi przeciągany plik. */
  let dropTarget = $state<string | null>(null);
  let dropping = $state(false);
  /** Trwa przenoszenie, zmiana nazwy albo usuwanie. */
  let busy = $state(false);
  let picker: HTMLInputElement | undefined = $state();

  const dir = $derived(`projects/${project}/regions/${region}/documents`);
  const entries = $derived(
    fileEntries(disk, notes, dir).sort((a, b) => compareText(a.title, b.title, true)),
  );
  const selected = $derived(entries.find((e) => e.path === selectedPath) ?? null);
  const matches = (kind: FileKind) => filter === "all" || (filter === "image") === (kind === "image");
  const shown = $derived.by(() => {
    const q = fold(query.trim());
    return entries.filter(
      (e) => matches(fileKind(e.path)) && (q ? fold(`${e.title} ${e.name}`).includes(q) : e.folder === folder),
    );
  });
  /** Wyszukiwanie obejmuje wszystkie foldery. */
  const shownFolders = $derived.by(() => {
    const q = fold(query.trim());
    return disk.folders.filter((f) => (q ? fold(fileName(f)).includes(q) : parentOf(f) === folder));
  });
  const crumbs = $derived(folder ? folder.split("/").map((_, i, parts) => parts.slice(0, i + 1).join("/")) : []);
  const countIn = (f: string) => entries.filter((e) => isInside(e.folder, f)).length;

  $effect(() => {
    localStorage.setItem("files.wide", wide ? "1" : "0");
  });

  let lastRegion = "";
  $effect(() => {
    const key = `${project}/${region}`;
    if (key === lastRegion) return;
    lastRegion = key;
    disk = EMPTY;
    notes = [];
    old = [];
    folder = "";
    query = "";
    selectedPath = null;
    loaded = false;
    error = null;
    toDelete = null;
    renaming = false;
    naming = null;
    moving = null;
    importing = null;
    loadOld(project, region);
  });

  $effect(() => {
    void version;
    load(project, region);
  });

  let pendingFocus: string | null = null;
  $effect(() => {
    const path = focus?.path;
    void focus?.n;
    // Tylko po nowym kliknięciu, a nie po każdej zmianie listy.
    untrack(() => {
      // Ostatni link mógł prowadzić do innego modułu albo regionu.
      const here = path && ["documents", "file-notes"].some((d) => path.startsWith(`${parentOf(dir)}/${d}/`));
      pendingFocus = here ? path : null;
      applyFocus();
    });
  });

  function applyFocus() {
    // Cel linku do folderu kończy się ukośnikiem.
    const linked = pendingFocus?.endsWith("/") ? pendingFocus.slice(dir.length + 1, -1) : null;
    if (linked !== null) {
      if (!disk.folders.includes(linked)) return;
      pendingFocus = null;
      filter = "all";
      // Folder widać tylko na liście.
      wide = false;
      enter(linked);
      selectFirst();
      return;
    }
    const target = pendingFocus && entries.find((e) => e.path === pendingFocus || e.notes.some((n) => n.path === pendingFocus));
    if (!target) {
      // Opis może dotyczyć pliku, który jest jeszcze w załącznikach.
      const path = notes.find((n) => n.path === pendingFocus)?.fields.file;
      if (typeof path === "string" && old.some((f) => f.path === path)) {
        pendingFocus = null;
        importing = [path];
      }
      return;
    }
    pendingFocus = null;
    query = "";
    filter = "all";
    open(target);
  }

  let loads = 0;
  async function load(p: string, r: string) {
    const n = ++loads;
    try {
      const [f, o] = await Promise.all([backend.listFiles(p, r), backend.list(p, r, "file")]);
      // Spóźniona, starsza odpowiedź nie może cofnąć nowszej.
      if (n !== loads) return;
      disk = f;
      notes = o;
      loaded = true;
      folder = existing(folder, f.folders);
      applyFocus();
      // Na telefonie zaczynamy od listy.
      if (!selected && !pendingFocus && !busy && !layout.narrow) selectFirst();
    } catch (e) {
      if (n === loads) error = errorText(e);
    }
  }

  function selectFirst() {
    selectedPath = entries.find((e) => e.folder === folder)?.path ?? null;
  }

  function open(entry: FileEntry) {
    if (entry.path !== selectedPath) renaming = false;
    selectedPath = entry.path;
    folder = entry.folder;
  }

  function enter(target: string) {
    folder = target;
    query = "";
  }

  async function run(fn: () => Promise<unknown>) {
    error = null;
    try {
      await fn();
    } catch (e) {
      error = errorText(e);
    }
  }

  // --- Dodawanie ---

  async function addFiles(list: File[], target = folder) {
    if (list.length === 0 || adding || busy) return;
    const [p, r, root] = [project, region, unsaved.root];
    const problems: string[] = [];
    let last: string | null = null;
    error = null;
    for (const [i, file] of list.entries()) {
      // Po zmianie vaulta reszta plików nie może trafić do nowego.
      if (unsaved.root !== root) break;
      adding = list.length > 1 ? t("Dodawanie {n} z {total}…", { n: i + 1, total: list.length }) : t("Dodawanie…");
      if (file.size > MAX_SIZE) {
        problems.push(`${file.name}: ${t("plik jest większy niż 200 MB")}`);
        continue;
      }
      try {
        last = await backend.saveFile(p, r, target, file, root);
      } catch (e) {
        // Tak kończy się też upuszczenie folderu.
        problems.push(`${file.name}: ${e instanceof DOMException ? "nie można odczytać (folderów nie da się dodać)" : e}`);
      }
    }
    adding = null;
    if (problems.length > 0) error = t("Nie dodano: {list}", { list: problems.join("; ") });
    if (p !== project || r !== region || unsaved.root !== root) return;
    if (last) {
      query = "";
      filter = "all";
      folder = target;
      selectedPath = last;
    }
    await load(p, r);
  }

  let newText = $state(false);
  let newTextError = $state<string | null>(null);

  async function createText(name: string) {
    newTextError = null;
    try {
      const base = name.replace(/\.txt$/i, "");
      selectedPath = await backend.saveFile(project, region, folder, new File([], `${base}.txt`), unsaved.root);
      newText = false;
      query = "";
      filter = "all";
      await load(project, region);
    } catch (e) {
      newTextError = errorText(e);
    }
  }

  const hasFiles = (e: DragEvent) => !!e.dataTransfer?.types.includes("Files");
  const hasEntry = (e: DragEvent) => !!e.dataTransfer?.types.includes(DRAG_TYPE);

  /** Upuszczanie plików z dysku i z listy na folder. */
  const dropOn = (target: string) => ({
    ondragover(e: DragEvent) {
      if (!hasFiles(e) && !hasEntry(e)) return;
      e.preventDefault();
      e.stopPropagation();
      dropping = false;
      dropTarget = target;
    },
    ondragleave() {
      if (dropTarget === target) dropTarget = null;
    },
    ondrop(e: DragEvent) {
      if (!hasFiles(e) && !hasEntry(e)) return;
      e.preventDefault();
      e.stopPropagation();
      dropTarget = null;
      dropping = false;
      const path = e.dataTransfer?.getData(DRAG_TYPE);
      const entry = path && entries.find((x) => x.path === path);
      if (entry) run(() => moveTo(entry, target));
      else addFiles([...(e.dataTransfer?.files ?? [])], target);
    },
  });

  // --- Foldery i przenoszenie ---

  /**
   * Zmienia położenie plików. Najpierw kończy zapisy, bo niezapisany tekst
   * zostałby ze starą ścieżką. `done` działa tylko w tym samym regionie.
   */
  async function change<T>(paths: string[], action: (root: string) => Promise<T>, done: (result: T) => void) {
    if (busy || adding) throw t("Poczekaj na koniec poprzedniej operacji");
    const [p, r, root] = [project, region, unsaved.root];
    const same = () => p === project && r === region && root === unsaved.root;
    busy = true;
    try {
      await settle();
      if (!same()) return;
      const draft = currentDrafts().find((d) => paths.some((path) => isInside(d.path, path)));
      if (draft) throw t("Najpierw zapisz albo odrzuć niezapisane zmiany w pliku {name}", { name: fileName(draft.path) });
      const result = await action(root);
      if (same()) done(result);
    } finally {
      if (same()) await load(p, r);
      busy = false;
    }
  }

  /** Okno z nazwą: nowego folderu (`null`) albo zmienianego. */
  let naming = $state.raw<{ rename: string | null } | null>(null);
  let dialogError = $state<string | null>(null);

  function openNaming(rename: string | null) {
    dialogError = null;
    naming = { rename };
  }

  async function saveName(value: string) {
    const [p, r, target] = [project, region, naming];
    if (!target || busy) return;
    const name = value.normalize("NFC");
    const from = target.rename;
    dialogError = null;
    try {
      if (from === null) {
        const parent = folder;
        await change([], (root) => backend.createFolder(p, r, parent, name, root), enter);
      } else {
        await change(
          [`${dir}/${from}`],
          (root) => backend.renameFolder(p, r, from, name, root),
          (to) => {
            if (isInside(folder, from)) folder = to + folder.slice(from.length);
            const [old, next] = [`${dir}/${from}`, `${dir}/${to}`];
            if (selectedPath && isInside(selectedPath, old)) selectedPath = next + selectedPath.slice(old.length);
            disk = { ...disk, folders: disk.folders.map((f) => (isInside(f, from) ? to + f.slice(from.length) : f)) };
          },
        );
      }
      naming = null;
    } catch (e) {
      dialogError = errorText(e);
    }
  }

  let moving = $state.raw<FileEntry | null>(null);

  async function moveTo(entry: FileEntry, target: string) {
    if (!entry.file || entry.folder === target) return;
    const wasSelected = selectedPath === entry.path;
    await change([entry.path], (root) => backend.moveFile(entry.path, target, root), (path) => {
      if (wasSelected) selectedPath = path;
    });
  }

  async function confirmMove(target: string) {
    if (!moving || busy) return;
    dialogError = null;
    try {
      await moveTo(moving, target);
      moving = null;
    } catch (e) {
      dialogError = errorText(e);
    }
  }

  // --- Pliki, które są jeszcze w załącznikach ---

  let old = $state.raw<OldFile[]>([]);
  /** Ścieżki zaznaczone po otwarciu okna (null = zamknięte). */
  let importing = $state.raw<string[] | null>(null);

  async function loadOld(p: string, r: string) {
    try {
      const found = await backend.oldFiles(p, r);
      if (p !== project || r !== region) return;
      old = found;
      applyFocus();
    } catch (e) {
      if (p === project && r === region) error = errorText(e);
    }
  }

  async function openImport() {
    dialogError = null;
    await loadOld(project, region);
    // Opis powstaje tylko w module Pliki, więc te pliki na pewno dodano w nim.
    if (old.length > 0) importing = old.map((f) => f.path).filter((path) => notes.some((n) => n.fields.file === path));
  }

  async function confirmImport(paths: string[]) {
    const problems: string[] = [];
    dialogError = null;
    try {
      await change(
        paths,
        async (root) => {
          let last: string | null = null;
          for (const path of paths) {
            try {
              last = await backend.importFile(path, root);
            } catch (e) {
              problems.push(`${fileName(path)}: ${errorText(e)}`);
            }
          }
          return last;
        },
        (last) => {
          if (!last) return;
          enter("");
          filter = "all";
          selectedPath = last;
        },
      );
      if (problems.length > 0) dialogError = t("Nie dodano: {list}", { list: problems.join("; ") });
      else importing = null;
    } catch (e) {
      dialogError = errorText(e);
    }
    await loadOld(project, region);
  }

  // --- Usuwanie ---

  /** Plik albo folder do usunięcia. */
  interface Doomed {
    path: string;
    title: string;
    entry: FileEntry | null;
    /** Ścieżka folderu w module i liczba plików w nim. */
    folder: string;
    count: number;
  }

  let toDelete = $state.raw<Doomed | null>(null);
  let uses = $state.raw<FileUse[] | null>(null);
  let deleteError = $state<string | null>(null);
  let cancelButton: HTMLButtonElement | undefined = $state();

  const askDelete = (entry: FileEntry) => ask({ path: entry.path, title: entry.title, entry, folder: "", count: 1 });
  const askDeleteFolder = (f: string) =>
    ask({ path: `${dir}/${f}`, title: fileName(f), entry: null, folder: f, count: countIn(f) });

  async function ask(target: Doomed) {
    toDelete = target;
    uses = null;
    deleteError = null;
    tick().then(() => cancelButton?.focus());
    try {
      const found = await backend.fileUses(target.path);
      if (toDelete === target) uses = found;
    } catch (e) {
      if (toDelete === target) deleteError = t("Nie udało się sprawdzić, gdzie są używane te pliki: {error}", { error: errorText(e) });
    }
  }

  async function confirmDelete() {
    const [p, r, target] = [project, region, toDelete];
    if (!target || busy) return;
    deleteError = null;
    try {
      // Pisany tekst i podpisy są najpierw zapisywane, więc też trafią do kosza.
      await change(
        // Niezapisany tekst z jednego pliku można potem zapisać jako nowy plik.
        target.entry ? [] : [target.path],
        (root) =>
          target.entry ? backend.deleteFile(target.path, root) : backend.deleteFolder(p, r, target.folder, root),
        () => {
          // Z listy znika dopiero po udanym usunięciu.
          const left = (path: unknown) => typeof path !== "string" || !isInside(path, target.path);
          disk = {
            files: disk.files.filter((f) => left(f.path)),
            folders: disk.folders.filter((f) => left(`${dir}/${f}`)),
          };
          notes = notes.filter((n) => left(n.fields.file));
          folder = existing(folder, disk.folders);
          if (!selected) selectFirst();
        },
      );
      toDelete = null;
    } catch (e) {
      deleteError = errorText(e);
    }
  }

  const folderMenu = (f: string): MenuEntry[] => [
    { label: t("Otwórz"), icon: "enter", run: () => enter(f) },
    { label: t("Zmień nazwę"), icon: "pencil", run: () => openNaming(f) },
    "separator",
    { label: t("Przenieś do kosza…"), icon: "trash", danger: true, run: () => askDeleteFolder(f) },
  ];

  const menuFor = (e: FileEntry): MenuEntry[] => [
    { label: t("Otwórz"), icon: "enter", run: () => open(e) },
    {
      get label() {
        return t("Zmień tytuł");
      },
      icon: "pencil",
      run: () => {
        open(e);
        renaming = true;
      },
    },
    ...(e.file
      ? [
          {
            label: t("Przenieś do folderu…"),
            icon: "folder" as const,
            run: () => {
              dialogError = null;
              moving = e;
            },
          },
          "separator" as const,
          ...(canOpen(e.path)
            ? [{ label: t("Otwórz w programie"), icon: "file" as const, run: () => run(() => backend.openFile(e.path)) }]
            : []),
          { label: t("Pokaż w folderze"), icon: "folder" as const, run: () => run(() => backend.revealFile(e.path)) },
        ]
      : []),
    "separator",
    { label: t("Przenieś do kosza…"), icon: "trash", danger: true, run: () => askDelete(e) },
  ];

  function closeDialog() {
    if (busy) return;
    toDelete = null;
    moving = null;
    importing = null;
  }

  const date = (ms: number) => new Date(ms).toLocaleDateString(locale(), { day: "numeric", month: "short", year: "numeric" });
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && closeDialog()} />

<input
  type="file"
  multiple
  hidden
  bind:this={picker}
  onchange={(e) => {
    const list = [...(e.currentTarget.files ?? [])];
    e.currentTarget.value = "";
    addFiles(list);
  }}
/>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  class="files-module"
  class:wide={wide && selected}
  class:m-open={layout.narrow && selected}
  inert={busy}
  ondragover={(e) => {
    if (!hasFiles(e)) return;
    e.preventDefault();
    dropping = true;
  }}
  ondragleave={(e) => {
    if (!(e.relatedTarget instanceof Node) || !e.currentTarget.contains(e.relatedTarget)) dropping = false;
  }}
  ondrop={(e) => {
    if (!hasFiles(e)) return;
    e.preventDefault();
    dropping = false;
    addFiles([...(e.dataTransfer?.files ?? [])]);
  }}
>
  {#if !wide || !selected}
    <aside class="card list">
      <div class="card-header">
        <span>{t("Pliki")}</span>
        <span class="spacer"></span>
        <button class="btn" title={t("Nowy folder")} onclick={() => openNaming(null)}><Icon name="folder" size={14} /></button>
        <button class="btn" title={t("Nowy plik tekstowy")} onclick={() => (newText = true)}><Icon name="text" size={14} /></button>
        <button class="btn primary" title={t("Dodaj pliki z dysku")} disabled={adding !== null} onclick={() => picker?.click()}>
          <Icon name="plus" size={14} />
        </button>
      </div>
      <div class="filters">
        <input class="input" type="search" placeholder={t("Szukaj pliku")} aria-label={t("Szukaj pliku")} bind:value={query} />
        <div class="kinds">
          {#each FILTERS as f (f.key)}
            <button class="kind small" class:on={filter === f.key} aria-pressed={filter === f.key} onclick={() => (filter = f.key)}>
              {f.label}
            </button>
          {/each}
        </div>
      </div>
      {#if folder && !query.trim()}
        <nav class="crumbs small" aria-label={t("Folder")}>
          <button class="crumb" class:target={dropTarget === ""} onclick={() => enter("")} {...dropOn("")}>{t("Pliki")}</button>
          {#each crumbs as c (c)}
            <span class="faint">/</span>
            <button
              class="crumb"
              class:target={dropTarget === c}
              aria-current={c === folder ? "location" : undefined}
              title={fileName(c)}
              onclick={() => enter(c)}
              oncontextmenu={(ev) => openMenu(ev, folderMenu(c))}
              {...dropOn(c)}>{fileName(c)}</button
            >
          {/each}
        </nav>
      {/if}
      <div class="items">
        {#each shownFolders as f (f)}
          {@const count = countIn(f)}
          <button
            class="item"
            class:target={dropTarget === f}
            title={f}
            onclick={() => enter(f)}
            oncontextmenu={(ev) => openMenu(ev, folderMenu(f))}
            {...dropOn(f)}
          >
            <Icon name="folder" size={16} />
            <span class="texts">
              <span class="i-title">{fileName(f)}</span>
              <span class="small faint">{tn(count, "{n} plik|{n} pliki|{n} plików")}</span>
            </span>
          </button>
        {/each}
        {#each shown as e (e.path)}
          <button
            class="item"
            class:active={e.path === selectedPath}
            draggable={e.file !== null}
            ondragstart={(ev) => {
              ev.dataTransfer?.setData(DRAG_TYPE, e.path);
              if (ev.dataTransfer) ev.dataTransfer.effectAllowed = "move";
            }}
            ondragend={() => (dropTarget = null)}
            onclick={() => open(e)}
            oncontextmenu={(ev) => openMenu(ev, menuFor(e))}
            title={e.folder ? `${e.folder}/${e.name}` : e.name}
          >
            <Icon name={e.file ? KIND_ICONS[fileKind(e.path)] : "warning"} size={16} />
            <span class="texts">
              <span class="i-title">{e.title}</span>
              {#if query.trim() && e.folder}<span class="small faint i-folder">{e.folder}</span>{/if}
              <span class="small faint">
                {e.file ? `${formatSize(e.file.size)} · ${date(e.file.modified)}` : "Brak pliku"}
              </span>
            </span>
          </button>
        {:else}
          {#if loaded}<p class="small muted empty">
              {query.trim() || filter !== "all"
                ? t("Brak pasujących plików.")
                : folder
                  ? t("Brak plików w tym folderze.")
                  : entries.length > 0
                    ? t("Pliki są w folderach.")
                    : t("Brak plików w tym regionie.")}
            </p>{/if}
        {/each}
      </div>
      {#if old.length > 0}
        <button class="old small" onclick={openImport}>{t("Dodane wcześniej: {n}", { n: old.length })}</button>
      {/if}
      <p class="small faint foot">{adding ?? t("Możesz też przeciągnąć tu pliki.")}</p>
    </aside>
  {/if}

  <div class="main">
    {#if layout.narrow && selected}<BackBar label={t("Pliki")} onback={() => (selectedPath = null)} />{/if}
    {#if error}
      <div class="alert small" role="alert">
        <Icon name="warning" size={14} /> <span>{error}</span>
        <button class="close" title={t("Zamknij")} onclick={() => (error = null)}><Icon name="close" size={12} /></button>
      </div>
    {/if}
    {#if selected}
      {#key `${unsaved.root}\n${selected.path}`}
        <FileViewer
          entry={selected}
          bind:wide
          bind:renaming
          onsaved={(note) => {
            if (note.project === project && note.region === region) notes = upsert(notes, note);
          }}
          ondelete={() => selected && askDelete(selected)}
        />
      {/key}
    {:else if loaded}
      <div class="card placeholder muted">
        <span class="metal-badge"><Icon name="file" size={16} /></span>
        <div>
          <div class="ph-title">{entries.length > 0 ? t("Wybierz plik z listy") : t("Brak plików")}</div>
          <div class="small">{t("Zdjęcia i PDF-y ze znacznikami, notatki TXT i dokumenty.")}</div>
        </div>
        <button class="btn primary" disabled={adding !== null} onclick={() => picker?.click()}>
          <Icon name="plus" size={14} /> {t("Dodaj pliki")}
        </button>
      </div>
    {/if}
    {#if dropping}
      <div class="drop">{folder ? t("Upuść pliki, żeby je dodać do folderu „{name}”", { name: fileName(folder) }) : t("Upuść pliki, żeby je dodać")}</div>
    {/if}
  </div>
</div>

{#if newText}
  <PromptDialog
    title={t("Nowy plik tekstowy")}
    label={t("Nazwa pliku")}
    placeholder={t("np. lista zakupów")}
    error={newTextError}
    onconfirm={createText}
    oncancel={() => {
      newText = false;
      newTextError = null;
    }}
  />
{/if}

{#if naming}
  <PromptDialog
    title={naming.rename === null ? t("Nowy folder") : t("Zmiana nazwy folderu")}
    label={naming.rename === null && folder ? t("Nazwa folderu (w „{name}”)", { name: fileName(folder) }) : t("Nazwa folderu")}
    placeholder={t("np. Faktury")}
    initial={naming.rename === null ? "" : fileName(naming.rename)}
    confirmLabel={naming.rename === null ? t("Utwórz") : t("Zapisz")}
    error={dialogError}
    {busy}
    onconfirm={saveName}
    oncancel={() => !busy && (naming = null)}
  />
{/if}

{#if moving}
  {@const entry = moving}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="overlay" onclick={closeDialog}>
    <!-- svelte-ignore a11y_interactive_supports_focus -->
    <div class="dialog" role="dialog" aria-label={t("Przenoszenie pliku")} onclick={(e) => e.stopPropagation()}>
      <div class="ph-title">{t("Przenieś „{title}” do folderu", { title: entry.title })}</div>
      <div class="targets">
        {#each ["", ...disk.folders] as f (f)}
          <button
            class="item"
            style:padding-left="{8 + (f ? f.split("/").length : 0) * 16}px"
            disabled={busy || f === entry.folder}
            onclick={() => confirmMove(f)}
          >
            <Icon name="folder" size={15} />
            <span class="i-title">{f ? fileName(f) : t("Pliki")}</span>
            {#if f === entry.folder}<span class="small faint">obecny</span>{/if}
          </button>
        {/each}
      </div>
      {#if disk.folders.length === 0}<p class="small muted">{t("Nie ma jeszcze żadnego folderu.")}</p>{/if}
      {#if dialogError}<p class="small danger" role="alert">{dialogError}</p>{/if}
      <div class="actions"><button class="btn" disabled={busy} onclick={closeDialog}>{t("Anuluj")}</button></div>
    </div>
  </div>
{/if}

{#if importing}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="overlay" onclick={closeDialog}>
    <!-- svelte-ignore a11y_interactive_supports_focus -->
    <div class="dialog" role="dialog" aria-label={t("Pliki dodane wcześniej")} onclick={(e) => e.stopPropagation()}>
      <ImportFiles files={old} initial={importing} {busy} error={dialogError} onconfirm={confirmImport} oncancel={closeDialog} />
    </div>
  </div>
{/if}

{#if toDelete}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="overlay" onclick={closeDialog}>
    <!-- svelte-ignore a11y_interactive_supports_focus -->
    <div class="dialog" role="alertdialog" aria-label={t("Usuwanie")} onclick={(e) => e.stopPropagation()}>
      <div class="ph-title">{t("Przenieść „{title}” do kosza?", { title: toDelete.title })}</div>
      <p class="small muted">
        {#if toDelete.entry}
          {!toDelete.entry.file
            ? t("Do kosza vaulta trafi opis.")
            : toDelete.entry.notes.length > 0
              ? t("Do kosza vaulta trafi plik razem z tytułem, znacznikami i zakładkami.")
              : t("Do kosza vaulta trafi plik.")}
        {:else}
          {tn(
            toDelete.count,
            "Do kosza vaulta trafi cały folder ({n} plik) razem z podfolderami, znacznikami i zakładkami.|Do kosza vaulta trafi cały folder ({n} pliki) razem z podfolderami, znacznikami i zakładkami.|Do kosza vaulta trafi cały folder ({n} plików) razem z podfolderami, znacznikami i zakładkami.",
          )}
        {/if}
      </p>
      {#if uses && uses.length > 0}
        <div class="used small">
          <p>
            <Icon name="warning" size={13} />
            {toDelete.entry
              ? tn(uses.length, "Plik jest używany w {n} miejscu.|Plik jest używany w {n} miejscach.")
              : tn(uses.length, "Pliki z tego folderu są używane w {n} miejscu.|Pliki z tego folderu są używane w {n} miejscach.")}
            {t("Po usunięciu przestanie tam działać link albo podgląd:")}
          </p>
          <ul>
            {#each uses as u (u.path)}<li title={u.path}>{u.title}</li>{/each}
          </ul>
        </div>
      {:else if !uses && !deleteError}
        <p class="small muted">{toDelete.entry ? t("Sprawdzam, gdzie plik jest używany…") : t("Sprawdzam, gdzie pliki są używane…")}</p>
      {/if}
      {#if deleteError}<p class="small danger" role="alert">{deleteError}</p>{/if}
      <div class="actions">
        <button class="btn" bind:this={cancelButton} disabled={busy} onclick={closeDialog}>{t("Anuluj")}</button>
        <button class="btn danger" disabled={busy || (!uses && !deleteError)} onclick={confirmDelete}>{t("Przenieś do kosza")}</button>
      </div>
    </div>
  </div>
{/if}

<style>
  .files-module {
    position: relative;
    display: grid;
    grid-template-columns: 230px minmax(0, 1fr);
    gap: 14px;
    /* Tak samo jak w module Canvas. */
    height: calc(100vh - 160px);
    min-height: 420px;
  }

  .files-module.wide {
    grid-template-columns: minmax(0, 1fr);
  }

  .list,
  .main {
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
  }

  .list {
    overflow: hidden;
  }

  .main {
    position: relative;
    gap: 10px;
  }

  .main > :global(.viewer) {
    flex: 1;
  }

  .spacer {
    flex: 1;
  }

  .list .btn {
    padding: 4px 8px;
  }

  .filters {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 8px;
    border-bottom: 1px solid var(--line);
  }

  .kinds {
    display: flex;
    gap: 2px;
  }

  .kind {
    padding: 2px 7px;
    border: none;
    border-radius: 5px;
    background: none;
    color: var(--muted);
  }

  .kind.on {
    background: var(--accent-soft);
    color: var(--accent);
    font-weight: 600;
  }

  .items {
    flex: 1;
    padding: 6px;
    overflow-y: auto;
  }

  .item {
    display: flex;
    align-items: center;
    gap: 9px;
    width: 100%;
    padding: 7px 8px;
    border: none;
    border-radius: 7px;
    background: none;
    color: var(--metal-ink);
    text-align: left;
  }

  .item:hover {
    background: var(--surface-sunken);
  }

  .crumbs {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 2px;
    padding: 6px 8px;
    border-bottom: 1px solid var(--line);
  }

  .crumb {
    max-width: 100%;
    padding: 2px 5px;
    overflow: hidden;
    border: none;
    border-radius: 5px;
    background: none;
    color: var(--accent);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .crumb[aria-current] {
    color: var(--text);
    font-weight: 600;
  }

  .crumb:hover {
    background: var(--surface-sunken);
  }

  .item.target,
  .crumb.target {
    outline: 2px dashed var(--accent);
    outline-offset: -2px;
    background: var(--accent-soft);
  }

  .item:disabled {
    opacity: 0.6;
  }

  .i-folder {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .targets {
    max-height: 40vh;
    overflow-y: auto;
  }

  .old {
    padding: 8px;
    border: none;
    border-top: 1px solid var(--line);
    background: none;
    color: var(--accent);
    text-align: left;
  }

  .old:hover {
    background: var(--surface-sunken);
  }

  .item.active {
    background: var(--accent-soft);
  }

  .texts {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }

  .i-title {
    overflow: hidden;
    color: var(--text);
    font-weight: 600;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .empty,
  .foot {
    margin: 0;
    padding: 8px;
  }

  .foot {
    border-top: 1px solid var(--line);
  }

  .alert {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 12px;
    border: 1px solid #e7c6c6;
    border-radius: var(--radius);
    background: var(--danger-soft);
    color: var(--danger);
  }

  .alert span {
    flex: 1;
    overflow-wrap: anywhere;
  }

  .close {
    display: inline-flex;
    padding: 4px;
    border: none;
    background: none;
    color: inherit;
  }

  .placeholder {
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 18px;
  }

  .placeholder > div {
    flex: 1;
  }

  .ph-title {
    color: var(--text);
    font-weight: 650;
  }

  .drop {
    position: absolute;
    inset: 0;
    z-index: 5;
    display: flex;
    align-items: center;
    justify-content: center;
    border: 2px dashed var(--accent);
    border-radius: var(--radius);
    background: rgba(229, 235, 243, 0.88);
    color: var(--accent);
    font-size: 15px;
    font-weight: 650;
    pointer-events: none;
  }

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
    gap: 10px;
    width: 440px;
    max-width: calc(100vw - 32px);
    max-height: 70vh;
    padding: 16px 18px;
    border: 1px solid var(--metal-border);
    border-radius: 10px;
    background: var(--surface);
    box-shadow: 0 18px 48px rgba(20, 30, 40, 0.22);
    overflow-y: auto;
  }

  .dialog p {
    margin: 0;
  }

  .used ul {
    max-height: 160px;
    margin: 6px 0 0;
    padding-left: 22px;
    overflow-y: auto;
  }

  p.danger {
    color: var(--danger);
  }

  .actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }

  /* Telefon: najpierw lista, po wyborze sama zawartość (z paskiem „wstecz”). */
  @media (max-width: 720px) {
    .files-module {
      grid-template-columns: minmax(0, 1fr) !important;
      height: auto;
      min-height: calc(100vh - 190px);
    }

    .files-module.m-open .list,
    .files-module:not(.m-open) .main {
      display: none;
    }
  }
</style>
