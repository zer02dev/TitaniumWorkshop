<script lang="ts">
  // Edytor tablicy JSON Canvas: karty, obiekty z projektu, zdjęcia, linki,
  // grupy i strzałki. Przesuwanie tła, zoom, zaznaczanie, zmiana rozmiaru.
  import { onDestroy, tick } from "svelte";
  import { backend, type ObjectRef, type ObjectType } from "./api";
  import Icon from "./Icon.svelte";
  import { copyText, isMenuClick, openMenu, type MenuEntry } from "./menu.svelte";
  import type { IconName } from "./icons";
  import { PREVIEW, forgetFile, openLightbox, smallUrl } from "./files";
  import { getLinkContext } from "./links";
  import { registerEditor, saveWhole, unsaved } from "./saves.svelte";
  import { TYPE_LABELS, fold } from "./wikilink";
  import {
    PRESET_COLORS,
    anchor,
    colorValue,
    edgeMiddle,
    edgePath,
    edgeSides,
    isImagePath,
    nearestSide,
    newId,
    parseCanvas,
    renderCardText,
    serializeCanvas,
    type CanvasDoc,
    type CanvasNode,
    type Side,
  } from "./canvas";
  import { errorText, t } from "./i18n.svelte";
  import { statusLabel } from "./tasks";
  import { partStatusLabel } from "./parts";
  import { planStatusLabel } from "./plans";

  /** Status obiektu na karcie: etykieta zamiast klucza z pliku. */
  function refStatus(ref: ObjectRef): string {
    const s = ref.status ?? null;
    if (ref.object_type === "task") return statusLabel(s);
    if (ref.object_type === "part") return partStatusLabel(s);
    if (ref.object_type === "plan") return planStatusLabel(s);
    return s ?? "";
  }

  let {
    path,
    project,
    region,
    version,
  }: {
    path: string;
    project: string;
    region: string;
    version: number;
  } = $props();

  const links = getLinkContext();

  let doc = $state<CanvasDoc | null>(null);
  let error = $state<string | null>(null);
  let view = $state({ x: 80, y: 80, z: 1 });
  let selected = $state<string[]>([]);
  let selectedEdge = $state<string | null>(null);
  let editing = $state<string | null>(null);
  /** Edytowany podpis strzałki. `original` przywraca Esc. */
  let labelEdit = $state<{ id: string; value: string; original: string } | null>(null);
  let connecting = $state<{ from: string; side: Side; x: number; y: number } | null>(null);
  let picker = $state<{ kind: "object" | "link"; q: string } | null>(null);
  let refs = $state<ObjectRef[]>([]);
  let imageUrls = $state<Record<string, string>>({});
  let saving = $state(false);
  let board: HTMLDivElement | undefined = $state();
  let imageInput: HTMLInputElement | undefined = $state();

  /** Treść pliku, od której zaczęto edycję (po zapisie: zapisana). */
  let lastSaved = "";
  /** Zmiany, których jeszcze nie ma w pliku. */
  let dirty = false;
  let saveTimer: ReturnType<typeof setTimeout> | undefined;
  let loadedPath = "";
  /** Vault, z którego wczytano tablicę. */
  let root = "";
  /** Niezapisana zmiana tej tablicy w `unsaved`. */
  let draftId = $state<string | null>(null);
  let running: Promise<void> | null = null;
  /** Plik zmienił się w trakcie edycji: wczytamy go, gdy nic się nie dzieje. */
  let needsReload = false;

  type Drag =
    | { kind: "pan"; sx: number; sy: number; vx: number; vy: number }
    | { kind: "move"; sx: number; sy: number; orig: Map<string, { x: number; y: number }>; moved: boolean }
    | { kind: "resize"; id: string; sx: number; sy: number; w: number; h: number };
  let drag: Drag | null = null;

  const TYPE_ICONS: Partial<Record<ObjectType, IconName>> = {
    task: "task",
    note: "note",
    plan: "plan",
    part: "part",
    log: "log",
    spec: "spec",
    expense: "expense",
    storage: "storage",
    assumption: "assumption",
    file: "file",
  };

  // --- Wczytywanie i zapis ---

  // Tablica jest osobna dla każdej ścieżki ({#key} w CanvasView).
  $effect(() => {
    void version;
    const p = path;
    if (!loadedPath) {
      loadedPath = p;
      root = unsaved.root;
      load(true);
    } else {
      load(false);
    }
  });

  // Po wyborze wersji w oknie niezapisanych zmian wczytujemy plik od nowa.
  $effect(() => {
    if (draftId && !unsaved.list.some((d) => d.id === draftId)) {
      if (running) return;
      draftId = null;
      clearTimeout(saveTimer);
      dirty = false;
      editing = null;
      labelEdit = null;
      load(false);
    }
  });

  /** Trwa edycja albo zapis: treść z pliku nie może teraz zastąpić tablicy. */
  const busy = () =>
    dirty ||
    running !== null ||
    editing !== null ||
    labelEdit !== null ||
    connecting !== null ||
    (drag !== null && drag.kind !== "pan");

  function reloadIfNeeded() {
    if (needsReload && !busy()) load(false);
  }

  $effect(() => {
    void version;
    backend.projectObjects(project).then((r) => (refs = r)).catch(() => {});
  });

  async function load(fit: boolean) {
    if (busy()) {
      needsReload = true;
      return;
    }
    needsReload = false;
    const before = lastSaved;
    try {
      const text = await backend.readCanvas(loadedPath);
      // W czasie odczytu mogła zacząć się edycja albo skończyć zapis.
      if (busy() || lastSaved !== before) {
        needsReload = true;
        reloadIfNeeded();
        return;
      }
      if (doc && text.trimEnd() === lastSaved.trimEnd()) return;
      doc = parseCanvas(text);
      lastSaved = text;
      error = null;
      loadImages();
      if (fit) {
        await tick();
        fitView();
      }
    } catch (e) {
      error = errorText(e);
    }
  }

  function schedule() {
    dirty = true;
    clearTimeout(saveTimer);
    saveTimer = setTimeout(flush, 500);
  }

  /** Zapisuje zmiany. „Zapisane” są dopiero po udanym zapisie. */
  function flush(): Promise<void> {
    clearTimeout(saveTimer);
    if (!running) {
      running = write().finally(() => {
        running = null;
        saving = false;
        if (dirty && !draftId) flush();
        else reloadIfNeeded();
      });
    }
    return running;
  }

  async function write() {
    // Zmiany zrobione w trakcie zapisu zapisujemy zaraz po nim.
    while (dirty && doc) {
      const text = serializeCanvas($state.snapshot(doc) as CanvasDoc);
      dirty = false;
      if (text.trimEnd() === lastSaved.trimEnd() && !draftId) return;
      saving = true;
      const failed = await saveWhole("canvas", root, loadedPath, text, lastSaved, draftId);
      draftId = failed;
      if (failed) {
        // Zmiany zrobione w trakcie próby też muszą trafić do zachowanej wersji.
        const changed = dirty;
        dirty = true;
        if (changed) continue;
        return;
      }
      lastSaved = text;
    }
  }

  const unregister = registerEditor(flush);

  onDestroy(() => {
    unregister();
    // WebKit nie zgłasza utraty fokusu, gdy pole karty znika razem z tablicą.
    if (editing) commitEdit();
    flush();
  });

  function loadImages() {
    for (const n of doc?.nodes ?? []) {
      const f = n.file;
      if (n.type === "file" && f && isImagePath(f) && !imageUrls[f]) {
        smallUrl(f, PREVIEW).then((u) => (imageUrls[f] = u)).catch(() => {});
      }
    }
  }

  // --- Widok: współrzędne, przesuwanie, zoom ---

  function toWorld(clientX: number, clientY: number) {
    const r = board!.getBoundingClientRect();
    return { x: (clientX - r.left - view.x) / view.z, y: (clientY - r.top - view.y) / view.z };
  }

  function viewportCenter() {
    const r = board!.getBoundingClientRect();
    return toWorld(r.left + r.width / 2, r.top + r.height / 2);
  }

  function zoomAt(clientX: number, clientY: number, factor: number) {
    const r = board!.getBoundingClientRect();
    const z = Math.min(2.5, Math.max(0.2, view.z * factor));
    const px = clientX - r.left;
    const py = clientY - r.top;
    view.x = px - ((px - view.x) / view.z) * z;
    view.y = py - ((py - view.y) / view.z) * z;
    view.z = z;
  }

  function zoomBy(factor: number) {
    const r = board!.getBoundingClientRect();
    zoomAt(r.left + r.width / 2, r.top + r.height / 2, factor);
  }

  function fitView() {
    if (!board || !doc || doc.nodes.length === 0) {
      view = { x: 80, y: 80, z: 1 };
      return;
    }
    const xs = doc.nodes.flatMap((n) => [n.x, n.x + n.width]);
    const ys = doc.nodes.flatMap((n) => [n.y, n.y + n.height]);
    const minX = Math.min(...xs);
    const minY = Math.min(...ys);
    const w = Math.max(...xs) - minX;
    const h = Math.max(...ys) - minY;
    const r = board.getBoundingClientRect();
    const z = Math.min(1.2, Math.max(0.2, Math.min((r.width - 80) / w, (r.height - 80) / h)));
    view = { z, x: (r.width - w * z) / 2 - minX * z, y: (r.height - h * z) / 2 - minY * z };
  }

  function onwheel(e: WheelEvent) {
    e.preventDefault();
    if (e.ctrlKey || e.metaKey) zoomAt(e.clientX, e.clientY, Math.exp(-e.deltaY * 0.01));
    else {
      view.x -= e.deltaX;
      view.y -= e.deltaY;
    }
  }

  // --- Mysz: tło, węzły, uchwyty ---

  function onBoardDown(e: PointerEvent) {
    if (e.button !== 0 || isMenuClick(e)) return;
    if (editing) commitEdit();
    picker = null;
    if (!e.shiftKey) {
      selected = [];
      selectedEdge = null;
    }
    drag = { kind: "pan", sx: e.clientX, sy: e.clientY, vx: view.x, vy: view.y };
  }

  function onNodeDown(e: PointerEvent, n: CanvasNode) {
    if (e.button !== 0 || isMenuClick(e) || editing === n.id) return;
    e.stopPropagation();
    if (editing) commitEdit();
    picker = null;
    selectedEdge = null;
    if (e.shiftKey) {
      selected = selected.includes(n.id) ? selected.filter((id) => id !== n.id) : [...selected, n.id];
    } else if (!selected.includes(n.id)) {
      selected = [n.id];
    }
    // Przesuwamy zaznaczone; grupa zabiera też węzły, które w całości w niej leżą.
    const ids = new Set(selected);
    for (const g of doc!.nodes.filter((x) => x.type === "group" && ids.has(x.id))) {
      for (const m of doc!.nodes) {
        if (m.x >= g.x && m.y >= g.y && m.x + m.width <= g.x + g.width && m.y + m.height <= g.y + g.height) ids.add(m.id);
      }
    }
    const orig = new Map<string, { x: number; y: number }>();
    for (const m of doc!.nodes) if (ids.has(m.id)) orig.set(m.id, { x: m.x, y: m.y });
    drag = { kind: "move", sx: e.clientX, sy: e.clientY, orig, moved: false };
  }

  function onResizeDown(e: PointerEvent, n: CanvasNode) {
    if (isMenuClick(e)) return;
    e.stopPropagation();
    drag = { kind: "resize", id: n.id, sx: e.clientX, sy: e.clientY, w: n.width, h: n.height };
  }

  function onSideDown(e: PointerEvent, n: CanvasNode, side: Side) {
    if (isMenuClick(e)) return;
    e.stopPropagation();
    const p = toWorld(e.clientX, e.clientY);
    connecting = { from: n.id, side, x: p.x, y: p.y };
  }

  function onMove(e: PointerEvent) {
    if (connecting) {
      const p = toWorld(e.clientX, e.clientY);
      connecting.x = p.x;
      connecting.y = p.y;
      return;
    }
    if (!drag || !doc) return;
    if (drag.kind === "pan") {
      view.x = drag.vx + (e.clientX - drag.sx);
      view.y = drag.vy + (e.clientY - drag.sy);
    } else if (drag.kind === "move") {
      const dx = (e.clientX - drag.sx) / view.z;
      const dy = (e.clientY - drag.sy) / view.z;
      if (Math.abs(dx) + Math.abs(dy) > 1) drag.moved = true;
      for (const n of doc.nodes) {
        const o = drag.orig.get(n.id);
        if (o) {
          n.x = Math.round(o.x + dx);
          n.y = Math.round(o.y + dy);
        }
      }
    } else if (drag.kind === "resize") {
      const id = drag.id;
      const n = doc.nodes.find((x) => x.id === id);
      if (n) {
        n.width = Math.max(60, Math.round(drag.w + (e.clientX - drag.sx) / view.z));
        n.height = Math.max(40, Math.round(drag.h + (e.clientY - drag.sy) / view.z));
      }
    }
  }

  function onUp(e: PointerEvent) {
    if (connecting && doc) {
      const p = toWorld(e.clientX, e.clientY);
      const from = doc.nodes.find((n) => n.id === connecting!.from);
      // Węzeł pod kursorem (najpierw zwykłe, potem grupy).
      const hit = [...doc.nodes]
        .reverse()
        .sort((a, b) => Number(a.type === "group") - Number(b.type === "group"))
        .find((n) => n.id !== connecting!.from && p.x >= n.x && p.x <= n.x + n.width && p.y >= n.y && p.y <= n.y + n.height);
      if (from) {
        let target = hit;
        if (!target) {
          // Puszczenie na pustym miejscu: nowa karta połączona strzałką (jak w Obsidianie).
          target = { id: newId(), type: "text", text: "", x: Math.round(p.x - 110), y: Math.round(p.y - 40), width: 220, height: 80 };
          doc.nodes.push(target);
          selected = [target.id];
          editing = target.id;
        }
        doc.edges.push({
          id: newId(),
          fromNode: from.id,
          fromSide: connecting.side,
          toNode: target.id,
          toSide: nearestSide(target, anchor(from, connecting.side)),
          toEnd: "arrow",
        });
        schedule();
      }
      connecting = null;
      return;
    }
    if (drag && (drag.kind === "resize" || (drag.kind === "move" && drag.moved))) schedule();
    drag = null;
    reloadIfNeeded();
  }

  // --- Edycja i dodawanie ---

  function onNodeDouble(n: CanvasNode) {
    if (n.type === "text" || n.type === "group") {
      editing = n.id;
      tick().then(() => {
        const el = board?.querySelector<HTMLTextAreaElement | HTMLInputElement>(".editing-field");
        el?.focus();
        el?.select();
      });
    } else if (n.type === "file" && n.file) {
      if (isImagePath(n.file)) openLightbox(n.file);
      else {
        const ref = refs.find((r) => r.path === n.file);
        if (ref) links?.openRef(ref);
      }
    } else if (n.type === "link" && n.url && /^https?:\/\//i.test(n.url)) {
      // Adres mógł wpisać inny program lub AI, a `file:` otwierałby pliki z dysku.
      window.open(n.url, "_blank");
    }
  }

  function onBoardDouble(e: MouseEvent) {
    if (e.target !== board && !(e.target as Element).classList?.contains("world")) return;
    const p = toWorld(e.clientX, e.clientY);
    addNode({ type: "text", text: "", x: Math.round(p.x - 110), y: Math.round(p.y - 40), width: 220, height: 80 }, true);
  }

  function addNode(partial: Omit<CanvasNode, "id">, edit = false) {
    if (!doc) return;
    const n = { id: newId(), ...partial } as CanvasNode;
    if (n.type === "group") doc.nodes.unshift(n);
    else doc.nodes.push(n);
    selected = [n.id];
    selectedEdge = null;
    schedule();
    if (edit) onNodeDouble(n);
    return n;
  }

  function atCenter(w: number, h: number) {
    if (menuSpot) {
      const { x, y } = menuSpot;
      menuSpot = null;
      return { x: Math.round(x - w / 2), y: Math.round(y - h / 2), width: w, height: h };
    }
    const c = viewportCenter();
    // Kolejne nowe karty lekko przesunięte, żeby nie lądowały jedna na drugiej.
    const offset = ((doc?.nodes.length ?? 0) % 5) * 24;
    return { x: Math.round(c.x - w / 2 + offset), y: Math.round(c.y - h / 2 + offset), width: w, height: h };
  }

  function addText() {
    addNode({ type: "text", text: "", ...atCenter(220, 90) }, true);
  }

  function addGroup() {
    if (!doc) return;
    const inSel = doc.nodes.filter((n) => selected.includes(n.id) && n.type !== "group");
    if (inSel.length > 0) {
      const pad = 30;
      const x = Math.min(...inSel.map((n) => n.x)) - pad;
      const y = Math.min(...inSel.map((n) => n.y)) - pad - 20;
      const w = Math.max(...inSel.map((n) => n.x + n.width)) - x + pad;
      const h = Math.max(...inSel.map((n) => n.y + n.height)) - y + pad;
      addNode({ type: "group", label: t("Grupa"), x, y, width: w, height: h }, true);
    } else {
      addNode({ type: "group", label: t("Grupa"), ...atCenter(420, 280) }, true);
    }
  }

  function addObject(ref: ObjectRef) {
    picker = null;
    addNode({ type: "file", file: ref.path, ...atCenter(260, 72) });
  }

  function addLink(url: string) {
    picker = null;
    const u = /^https?:\/\//.test(url) ? url : `https://${url}`;
    addNode({ type: "link", url: u, ...atCenter(260, 72) });
  }

  async function addImages(files: File[]) {
    for (const file of files) {
      try {
        const p = await backend.saveAttachment(project, region, file);
        forgetFile(p);
        const url = await smallUrl(p, PREVIEW);
        imageUrls[p] = url;
        const size = await new Promise<{ w: number; h: number }>((resolve) => {
          const img = new Image();
          img.onload = () => resolve({ w: img.naturalWidth || 400, h: img.naturalHeight || 300 });
          img.onerror = () => resolve({ w: 400, h: 300 });
          img.src = url;
        });
        const w = 300;
        const h = Math.round((size.h / size.w) * w) || 220;
        addNode({ type: "file", file: p, ...atCenter(w, h) });
      } catch (e) {
        error = t("Nie udało się dodać zdjęcia: {error}", { error: errorText(e) });
      }
    }
  }

  // --- Menu kontekstowe ---

  /** Miejsce kliknięte prawym przyciskiem: tam trafi element dodany z menu. */
  let menuSpot: { x: number; y: number } | null = null;

  function addMenu(e: MouseEvent): MenuEntry[] {
    const spot = toWorld(e.clientX, e.clientY);
    const at = (add: () => void) => () => {
      menuSpot = spot;
      add();
    };
    return [
      { label: t("Nowa karta"), icon: "note", run: at(addText) },
      { label: t("Obiekt z projektu…"), icon: "link", run: at(() => (picker = { kind: "object", q: "" })) },
      { label: t("Zdjęcie…"), icon: "image", run: at(() => imageInput?.click()) },
      { label: t("Link do strony…"), icon: "search", run: at(() => (picker = { kind: "link", q: "" })) },
      {
        label: t("Nowa grupa"),
        icon: "panel",
        run: at(() => {
          selected = [];
          addGroup();
        }),
      },
      "separator",
      { label: t("Dopasuj do ekranu"), icon: "expand", run: fitView },
    ];
  }

  function onBoardMenu(e: MouseEvent) {
    if (doc) openMenu(e, addMenu(e));
  }

  function onNodeMenu(e: MouseEvent, n: CanvasNode) {
    if (editing === n.id) return;
    if (!selected.includes(n.id)) selected = [n.id];
    selectedEdge = null;
    const many = selected.length > 1;
    const entries: MenuEntry[] = [];
    if (!many) {
      const label = n.type === "text" ? t("Edytuj tekst") : n.type === "group" ? t("Zmień nazwę") : t("Otwórz");
      const icon = n.type === "text" || n.type === "group" ? "pencil" : "enter";
      entries.push({ label, icon, run: () => onNodeDouble(n) });
      const text = n.type === "text" ? n.text : n.type === "link" ? n.url : "";
      if (text) {
        const what = n.type === "link" ? t("Kopiuj adres") : t("Kopiuj tekst");
        entries.push({ label: what, icon: "copy", run: () => copyText(text) });
      }
    }
    if (n.type !== "group" || many) entries.push({ label: t("Obejmij grupą"), icon: "panel", run: () => ((menuSpot = null), addGroup()) });
    const question = many
      ? t("Usunąć zaznaczone elementy ({n}) z tablicy?", { n: selected.length })
      : n.type === "group"
        ? t("Usunąć grupę z tablicy? Karty w środku zostaną.")
        : t("Usunąć kartę z tablicy?");
    entries.push("separator", {
      label: many ? t("Usuń zaznaczone") : t("Usuń"),
      icon: "trash",
      danger: true,
      confirm: question,
      run: removeSelected,
    });
    openMenu(e, entries);
  }

  function onEdgeMenu(e: MouseEvent, id: string) {
    selected = [];
    selectedEdge = id;
    const labelled = !!doc?.edges.find((x) => x.id === id)?.label;
    openMenu(e, [
      { label: labelled ? t("Zmień podpis") : t("Dodaj podpis"), icon: "text", run: () => editLabel(id) },
      "separator",
      { label: t("Usuń"), icon: "trash", danger: true, confirm: t("Usunąć strzałkę z tablicy?"), run: removeSelected },
    ]);
  }

  function commitEdit() {
    editing = null;
    schedule();
  }

  function onEdgeDown(e: PointerEvent, id: string) {
    e.stopPropagation();
    if (editing) commitEdit();
    selected = [];
    selectedEdge = id;
  }

  function editLabel(id: string) {
    const edge = doc?.edges.find((x) => x.id === id);
    if (!edge) return;
    const original = edge.label ?? "";
    labelEdit = { id, value: original, original };
    tick().then(() => {
      const el = board?.querySelector<HTMLInputElement>(".edge-input");
      el?.focus();
      el?.select();
    });
  }

  /** Podpis trafia na tablicę już w trakcie pisania, więc zamknięcie aplikacji go nie zgubi. */
  function setLabel(id: string, label: string) {
    const edge = doc?.edges.find((x) => x.id === id);
    if (!edge || (edge.label ?? "") === label) return;
    if (label) edge.label = label;
    else delete edge.label;
    schedule();
  }

  function finishLabel(restore = false) {
    if (!labelEdit) return;
    const { id, original } = labelEdit;
    labelEdit = null;
    if (restore) setLabel(id, original);
    reloadIfNeeded();
  }

  function onLabelKey(e: KeyboardEvent) {
    e.stopPropagation();
    if (e.isComposing || (e.key !== "Enter" && e.key !== "Escape")) return;
    e.preventDefault();
    finishLabel(e.key === "Escape");
  }

  function setColor(color: string | null) {
    if (!doc) return;
    for (const n of doc.nodes) {
      if (selected.includes(n.id)) {
        if (color) n.color = color;
        else delete n.color;
      }
    }
    const edge = doc.edges.find((x) => x.id === selectedEdge);
    if (edge) {
      if (color) edge.color = color;
      else delete edge.color;
    }
    schedule();
  }

  function removeSelected() {
    if (!doc) return;
    labelEdit = null;
    if (selectedEdge) {
      doc.edges = doc.edges.filter((x) => x.id !== selectedEdge);
      selectedEdge = null;
    }
    if (selected.length > 0) {
      const ids = new Set(selected);
      doc.nodes = doc.nodes.filter((n) => !ids.has(n.id));
      doc.edges = doc.edges.filter((x) => !ids.has(x.fromNode) && !ids.has(x.toNode));
      selected = [];
    }
    schedule();
  }

  function onKey(e: KeyboardEvent) {
    const t = e.target as Element | null;
    if (t?.closest?.("input, textarea, select, .ProseMirror, .palette, .dialog, .drawer")) return;
    if (!doc) return;
    if ((e.key === "Delete" || e.key === "Backspace") && (selected.length > 0 || selectedEdge)) {
      e.preventDefault();
      removeSelected();
    } else if (e.key === "Escape") {
      selected = [];
      selectedEdge = null;
      picker = null;
    }
  }

  // --- Pochodne do rysowania ---

  const ordered = $derived(
    doc ? [...doc.nodes.filter((n) => n.type === "group"), ...doc.nodes.filter((n) => n.type !== "group")] : [],
  );
  const nodeById = $derived(new Map((doc?.nodes ?? []).map((n) => [n.id, n])));
  const edges = $derived(
    (doc?.edges ?? []).flatMap((e) => {
      const from = nodeById.get(e.fromNode);
      const to = nodeById.get(e.toNode);
      if (!from || !to) return [];
      const { fromSide, toSide } = edgeSides(e, from, to);
      const a = anchor(from, fromSide);
      const b = anchor(to, toSide);
      return [{ e, d: edgePath(a, fromSide, b, toSide), mid: edgeMiddle(a, fromSide, b, toSide) }];
    }),
  );
  const labelSpot = $derived(labelEdit && edges.find((x) => x.e.id === labelEdit?.id)?.mid);
  const tempEdge = $derived.by(() => {
    if (!connecting) return null;
    const from = nodeById.get(connecting.from);
    if (!from) return null;
    return edgePath(anchor(from, connecting.side), connecting.side, { x: connecting.x, y: connecting.y }, null);
  });
  const pickerItems = $derived.by(() => {
    if (picker?.kind !== "object") return [];
    const q = fold(picker.q.trim());
    return refs
      .filter((r) => r.object_type !== "project" && r.object_type !== "region")
      .filter((r) => !q || fold(r.title).includes(q))
      .slice(0, 12);
  });
  const hasSelection = $derived(selected.length > 0 || !!selectedEdge);

  function refFor(file: string | undefined) {
    return refs.find((r) => r.path === file) ?? null;
  }

  function fileLabel(file: string | undefined) {
    return (file ?? "").split("/").pop()?.replace(/\.md$/, "") ?? "";
  }
</script>

<svelte:window onpointermove={onMove} onpointerup={onUp} onkeydown={onKey} />

<div class="canvas-wrap">
  <!-- Pasek narzędzi -->
  <div class="tools">
    <button class="tool" title={t("Karta tekstowa (albo podwójne kliknięcie w tło)")} onclick={() => ((menuSpot = null), addText())}>
      <Icon name="note" size={15} /><span>{t("Karta")}</span>
    </button>
    <button class="tool" title={t("Zadanie, część, notatka… z projektu")} onclick={() => ((menuSpot = null), (picker = { kind: "object", q: "" }))}>
      <Icon name="link" size={15} /><span>{t("Obiekt")}</span>
    </button>
    <button class="tool" title={t("Zdjęcie")} onclick={() => ((menuSpot = null), imageInput?.click())}>
      <Icon name="image" size={15} /><span>{t("Zdjęcie")}</span>
    </button>
    <button class="tool" title={t("Link do strony")} onclick={() => ((menuSpot = null), (picker = { kind: "link", q: "" }))}>
      <Icon name="search" size={15} /><span>{t("Link")}</span>
    </button>
    <button class="tool" title={t("Grupa (obejmie zaznaczone karty)")} onclick={() => ((menuSpot = null), addGroup())}>
      <Icon name="panel" size={15} /><span>{t("Grupa")}</span>
    </button>
    <input
      bind:this={imageInput}
      type="file"
      accept="image/*"
      multiple
      hidden
      onchange={(e) => {
        const input = e.currentTarget as HTMLInputElement;
        addImages([...(input.files ?? [])]);
        input.value = "";
      }}
    />

    {#if hasSelection}
      <span class="sep"></span>
      {#if selectedEdge}
        <button
          class="tool"
          title={t("Podpis strzałki (albo podwójne kliknięcie w strzałkę)")}
          onclick={() => selectedEdge && editLabel(selectedEdge)}
        >
          <Icon name="text" size={15} /><span>{t("Podpis")}</span>
        </button>
      {/if}
      <button class="swatch none" title={t("Bez koloru")} aria-label={t("Bez koloru")} onclick={() => setColor(null)}></button>
      {#each PRESET_COLORS as c (c.key)}
        <button class="swatch" title={c.label} aria-label={c.label} style:background={c.value} onclick={() => setColor(c.key)}></button>
      {/each}
      <button class="tool icon-only" title={t("Usuń zaznaczone (Delete)")} onclick={removeSelected}><Icon name="trash" size={15} /></button>
    {/if}

    {#if picker}
      <div class="picker">
        {#if picker.kind === "object"}
          <!-- svelte-ignore a11y_autofocus -->
          <input class="input" bind:value={picker.q} placeholder={t("Szukaj zadania, części, notatki…")} autofocus />
          <div class="picker-list">
            {#each pickerItems as r (r.path)}
              <button class="picker-item" onclick={() => addObject(r)}>
                <Icon name={TYPE_ICONS[r.object_type] ?? "note"} size={14} />
                <span class="pi-title">{r.title}</span>
                <span class="pi-meta">{TYPE_LABELS[r.object_type] ?? r.object_type}</span>
              </button>
            {:else}
              <span class="small muted pad">{t("Nic nie pasuje.")}</span>
            {/each}
          </div>
        {:else}
          <form
            onsubmit={(e) => {
              e.preventDefault();
              if (picker && picker.q.trim()) addLink(picker.q.trim());
            }}
          >
            <!-- svelte-ignore a11y_autofocus -->
            <input class="input" bind:value={picker.q} placeholder={t("https://… i Enter")} autofocus />
          </form>
        {/if}
      </div>
    {/if}
  </div>

  <!-- Zoom -->
  <div class="zoom">
    <button class="tool icon-only" title={t("Pomniejsz")} onclick={() => zoomBy(1 / 1.2)}>−</button>
    <button class="tool pct num" title={t("Dopasuj do ekranu")} onclick={fitView}>{Math.round(view.z * 100)}%</button>
    <button class="tool icon-only" title={t("Powiększ")} onclick={() => zoomBy(1.2)}>+</button>
  </div>

  {#if saving}<span class="saving small muted">{t("Zapisywanie…")}</span>{/if}
  {#if error}<div class="err small">{error}</div>{/if}

  <!-- Tablica -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    class="board"
    bind:this={board}
    onpointerdown={onBoardDown}
    ondblclick={onBoardDouble}
    oncontextmenu={onBoardMenu}
    {onwheel}
    style:background-position="{view.x}px {view.y}px"
    style:background-size="{24 * view.z}px {24 * view.z}px"
  >
    {#if doc}
      <div class="world" style:transform="translate({view.x}px, {view.y}px) scale({view.z})">
        <!-- Strzałki -->
        <svg class="edges" width="1" height="1">
          <defs>
            <marker id="arrow" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto-start-reverse">
              <path d="M0 0 L10 5 L0 10 z" fill="#8a949e" />
            </marker>
          </defs>
          {#each edges as { e, d, mid } (e.id)}
            {@const col = colorValue(e.color) ?? "#8a949e"}
            <!-- svelte-ignore a11y_no_static_element_interactions -->
            <path
              class="edge-hit"
              {d}
              onpointerdown={(ev) => onEdgeDown(ev, e.id)}
              ondblclick={() => editLabel(e.id)}
              oncontextmenu={(ev) => onEdgeMenu(ev, e.id)}
            />
            <path
              class="edge"
              class:sel={selectedEdge === e.id}
              {d}
              stroke={selectedEdge === e.id ? "var(--accent)" : col}
              marker-end={e.toEnd === "none" ? undefined : "url(#arrow)"}
              marker-start={e.fromEnd === "arrow" ? "url(#arrow)" : undefined}
            />
            {#if e.label && labelEdit?.id !== e.id}
              <!-- svelte-ignore a11y_no_static_element_interactions -->
              <text
                class="edge-label"
                x={mid.x}
                y={mid.y}
                onpointerdown={(ev) => onEdgeDown(ev, e.id)}
                ondblclick={() => editLabel(e.id)}
                oncontextmenu={(ev) => onEdgeMenu(ev, e.id)}>{e.label}</text
              >
            {/if}
          {/each}
          {#if tempEdge}<path class="edge temp" d={tempEdge} marker-end="url(#arrow)" />{/if}
        </svg>

        <!-- Węzły -->
        {#each ordered as n (n.id)}
          {@const col = colorValue(n.color)}
          {@const isSel = selected.includes(n.id)}
          <!-- svelte-ignore a11y_no_static_element_interactions -->
          <div
            class="node type-{n.type}"
            class:selected={isSel}
            class:colored={!!col}
            style:left="{n.x}px"
            style:top="{n.y}px"
            style:width="{n.width}px"
            style:height="{n.height}px"
            style:--c={col ?? "var(--metal-border)"}
            onpointerdown={(e) => onNodeDown(e, n)}
            oncontextmenu={(e) => onNodeMenu(e, n)}
            ondblclick={(e) => {
              e.stopPropagation();
              onNodeDouble(n);
            }}
          >
            {#if n.type === "group"}
              {#if editing === n.id}
                <input
                  class="group-label editing-field"
                  bind:value={n.label}
                  onblur={commitEdit}
                  onkeydown={(e) => e.key === "Enter" && commitEdit()}
                />
              {:else}
                <span class="group-label">{n.label || t("Grupa")}</span>
              {/if}
            {:else if n.type === "text"}
              {#if editing === n.id}
                <textarea
                  class="editing-field"
                  bind:value={n.text}
                  onblur={commitEdit}
                  onkeydown={(e) => e.key === "Escape" && commitEdit()}
                  placeholder={t("Wpisz tekst… (# nagłówek, **pogrubienie**, - lista, $wzór$)")}
                ></textarea>
              {:else}
                <div class="text">{@html renderCardText(n.text ?? "")}</div>
              {/if}
            {:else if n.type === "file" && isImagePath(n.file)}
              {#if imageUrls[n.file ?? ""]}
                <img src={imageUrls[n.file ?? ""]} alt={fileLabel(n.file)} draggable="false" />
              {:else}
                <span class="missing small muted">{fileLabel(n.file)}</span>
              {/if}
            {:else if n.type === "file"}
              {@const ref = refFor(n.file)}
              <div class="obj">
                <span class="metal-badge"><Icon name={(ref && TYPE_ICONS[ref.object_type]) || "note"} size={14} /></span>
                <span class="obj-main">
                  <span class="obj-title">{ref?.title ?? fileLabel(n.file)}</span>
                  <span class="obj-meta">
                    {ref ? (TYPE_LABELS[ref.object_type] ?? ref.object_type) : t("plik")}{#if ref?.status}&nbsp;· {refStatus(ref)}{/if}
                  </span>
                </span>
              </div>
            {:else if n.type === "link"}
              <div class="obj">
                <span class="metal-badge"><Icon name="link" size={14} /></span>
                <span class="obj-main">
                  <span class="obj-title">{(n.url ?? "").replace(/^https?:\/\//, "").split("/")[0]}</span>
                  <span class="obj-meta">{n.url}</span>
                </span>
              </div>
            {:else}
              <span class="small muted">{n.type}</span>
            {/if}

            {#if isSel && selected.length === 1 && editing !== n.id}
              {#each ["top", "right", "bottom", "left"] as const as side (side)}
                <!-- svelte-ignore a11y_no_static_element_interactions -->
                <span class="handle side-{side}" title={t("Przeciągnij, żeby połączyć")} onpointerdown={(e) => onSideDown(e, n, side)}></span>
              {/each}
              <!-- svelte-ignore a11y_no_static_element_interactions -->
              <span class="resize" title={t("Zmień rozmiar")} onpointerdown={(e) => onResizeDown(e, n)}></span>
            {/if}
          </div>
        {/each}

        {#if labelEdit && labelSpot}
          <!-- Przy oddalonym widoku pole zachowuje czytelną wielkość. -->
          <input
            class="edge-input"
            aria-label={t("Podpis strzałki")}
            placeholder={t("Podpis strzałki")}
            maxlength="200"
            style:left="{labelSpot.x}px"
            style:top="{labelSpot.y}px"
            style:transform="translate(-50%, -50%) scale({1 / Math.min(view.z, 1)})"
            bind:value={labelEdit.value}
            oninput={() => labelEdit && setLabel(labelEdit.id, labelEdit.value.trim())}
            onblur={() => finishLabel()}
            onkeydown={onLabelKey}
            onpointerdown={(e) => e.stopPropagation()}
          />
        {/if}
      </div>
      {#if doc.nodes.length === 0}
        <div class="hint muted">
          {t("Kliknij dwukrotnie w tło, żeby dodać kartę, albo użyj paska narzędzi.")}<br />
          {t("Przeciągnij z kropki na krawędzi karty, żeby narysować strzałkę.")}<br />
          {t("Kliknij dwukrotnie strzałkę, żeby dodać podpis.")}
        </div>
      {/if}
    {/if}
  </div>
</div>

<style>
  .canvas-wrap {
    position: relative;
    height: 100%;
    min-height: 420px;
    overflow: hidden;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius);
    background: var(--surface);
  }

  .board {
    position: absolute;
    inset: 0;
    overflow: hidden;
    cursor: grab;
    touch-action: none;
    background-color: #f7f8f9;
    background-image: radial-gradient(circle, #cfd5db 1px, transparent 1.2px);
  }

  .board:active {
    cursor: grabbing;
  }

  .world {
    position: absolute;
    left: 0;
    top: 0;
    transform-origin: 0 0;
  }

  /* Pasek narzędzi i zoom */

  .tools,
  .zoom {
    position: absolute;
    z-index: 5;
    display: flex;
    align-items: center;
    gap: 2px;
    padding: 3px;
    border: 1px solid var(--metal-border);
    border-radius: 8px;
    background: var(--metal);
    box-shadow: var(--metal-highlight), var(--shadow-raised);
  }

  /* W wąskim oknie pasek się zawija, zamiast wychodzić poza tablicę. */
  .tools {
    top: 10px;
    left: 10px;
    flex-wrap: wrap;
    max-width: calc(100% - 20px);
  }

  .zoom {
    right: 10px;
    bottom: 10px;
  }

  .tool {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 4px 8px;
    border: 1px solid transparent;
    border-radius: 6px;
    background: none;
    color: var(--metal-ink);
    font-size: 12.5px;
  }

  .tool:hover {
    border-color: var(--line-strong);
    background: var(--surface);
  }

  .icon-only {
    min-width: 26px;
    justify-content: center;
    font-size: 15px;
  }

  .pct {
    min-width: 52px;
    justify-content: center;
  }

  .sep {
    width: 1px;
    height: 18px;
    margin: 0 4px;
    background: var(--line-strong);
  }

  .swatch {
    width: 16px;
    height: 16px;
    margin: 0 1px;
    padding: 0;
    border: 1px solid rgba(0, 0, 0, 0.15);
    border-radius: 50%;
  }

  .swatch.none {
    background: linear-gradient(135deg, #fff 45%, #b45252 47%, #b45252 53%, #fff 55%);
  }

  .saving {
    position: absolute;
    z-index: 5;
    right: 12px;
    top: 14px;
  }

  .err {
    position: absolute;
    z-index: 5;
    left: 10px;
    bottom: 10px;
    padding: 6px 10px;
    border-radius: 6px;
    background: var(--danger-soft);
    color: var(--danger);
  }

  .picker {
    position: absolute;
    top: calc(100% + 6px);
    left: 0;
    width: 320px;
    padding: 6px;
    border: 1px solid var(--metal-border);
    border-radius: 8px;
    background: var(--surface);
    box-shadow: 0 8px 24px rgba(20, 30, 40, 0.16);
  }

  .picker-list {
    display: flex;
    flex-direction: column;
    max-height: 280px;
    overflow-y: auto;
    margin-top: 6px;
  }

  .picker-item {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 8px;
    border: none;
    border-radius: 6px;
    background: none;
    text-align: left;
  }

  .picker-item:hover {
    background: var(--accent-soft);
  }

  .pi-title {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-weight: 550;
  }

  .pi-meta {
    font-size: 11.5px;
    color: var(--muted);
  }

  .pad {
    padding: 6px 8px;
  }

  /* Strzałki: nad grupami, żeby dało się je kliknąć, ale pod kartami. */

  .edges {
    position: absolute;
    z-index: 1;
    left: 0;
    top: 0;
    overflow: visible;
    pointer-events: none;
  }

  .edge {
    fill: none;
    stroke-width: 2;
  }

  .edge.sel {
    stroke-width: 3;
  }

  .edge.temp {
    stroke: var(--accent);
    stroke-dasharray: 6 5;
  }

  .edge-hit {
    fill: none;
    stroke: transparent;
    stroke-width: 14;
    pointer-events: stroke;
    cursor: pointer;
  }

  .edge-label {
    pointer-events: auto;
    cursor: pointer;
    user-select: none;
    font-size: 12px;
    fill: var(--muted);
    text-anchor: middle;
    dominant-baseline: middle;
    paint-order: stroke;
    stroke: #f7f8f9;
    stroke-width: 5px;
  }

  .edge-input {
    position: absolute;
    z-index: 3;
    width: 180px;
    padding: 4px 8px;
    border: 1px solid var(--accent);
    border-radius: 6px;
    background: var(--surface);
    box-shadow: 0 0 0 3px var(--accent-soft);
    font-size: 12px;
    text-align: center;
    outline: none;
  }

  /* Węzły */

  .node {
    position: absolute;
    z-index: 2;
    box-sizing: border-box;
    border: 1px solid var(--line-strong);
    border-radius: 8px;
    background: var(--surface);
    box-shadow: var(--shadow);
    cursor: default;
    user-select: none;
  }

  .node.colored {
    border-color: var(--c);
    box-shadow: inset 4px 0 0 var(--c), var(--shadow);
  }

  .node.selected {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }

  .type-group {
    z-index: 0;
    border: 1.5px dashed var(--metal-border);
    background: rgba(255, 255, 255, 0.35);
    box-shadow: none;
  }

  .type-group.colored {
    border-color: var(--c);
    background: color-mix(in srgb, var(--c) 7%, transparent);
    box-shadow: none;
  }

  .group-label {
    position: absolute;
    left: 10px;
    top: -26px;
    padding: 2px 8px;
    border: 1px solid var(--metal-border);
    border-radius: 5px;
    background: var(--metal);
    font-size: 13px;
    font-weight: 650;
    color: var(--metal-ink);
  }

  input.group-label {
    font: inherit;
    font-weight: 650;
    width: 220px;
  }

  .text {
    height: 100%;
    overflow: hidden;
    padding: 9px 12px;
    font-size: 13.5px;
    line-height: 1.45;
  }

  .text :global(.ch) {
    font-size: 15px;
    font-weight: 700;
  }

  .text :global(.li)::before {
    content: "• ";
    color: var(--muted);
  }

  .text :global(.cl) {
    color: var(--accent);
    font-weight: 550;
  }

  textarea {
    width: 100%;
    height: 100%;
    padding: 9px 12px;
    border: none;
    border-radius: 8px;
    background: var(--surface);
    resize: none;
    font: inherit;
    font-size: 13.5px;
    line-height: 1.45;
  }

  textarea:focus {
    outline: none;
  }

  .type-file img {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: cover;
    border-radius: 7px;
    pointer-events: none;
  }

  .missing {
    display: block;
    padding: 10px;
  }

  .obj {
    display: flex;
    align-items: center;
    gap: 10px;
    height: 100%;
    padding: 8px 12px;
    overflow: hidden;
  }

  .obj-main {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }

  .obj-title {
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .obj-meta {
    font-size: 11.5px;
    color: var(--muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .handle {
    position: absolute;
    width: 12px;
    height: 12px;
    border: 2px solid var(--accent);
    border-radius: 50%;
    background: var(--surface);
    cursor: crosshair;
  }

  .side-top {
    left: calc(50% - 6px);
    top: -7px;
  }

  .side-bottom {
    left: calc(50% - 6px);
    bottom: -7px;
  }

  .side-left {
    left: -7px;
    top: calc(50% - 6px);
  }

  .side-right {
    right: -7px;
    top: calc(50% - 6px);
  }

  .resize {
    position: absolute;
    right: -5px;
    bottom: -5px;
    width: 12px;
    height: 12px;
    border-radius: 3px;
    background: var(--accent);
    cursor: nwse-resize;
  }

  .hint {
    position: absolute;
    left: 50%;
    top: 50%;
    transform: translate(-50%, -50%);
    text-align: center;
    line-height: 1.7;
    pointer-events: none;
  }
</style>
