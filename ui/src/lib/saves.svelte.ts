// Zapisy z kontrolą wersji i niezapisane zmiany.
//
// Każdy zapis mówi, od jakich wartości zaczęto edycję (`base`). Gdy plik
// zmienił się w międzyczasie albo zapis się nie udał, zmiana nie przepada:
// trafia do `unsaved` (także do localStorage, więc przetrwa restart),
// a użytkownik wybiera, co zachować.
import { untrack } from "svelte";
import { SvelteMap } from "svelte/reactivity";
import { readText } from "./files";
import { backend, isConflict, type ObjectBase, type ObjectData, type ObjectPatch } from "./api";
import { t } from "./i18n.svelte";

interface DraftInfo {
  id: string;
  /** Vault, w którym zaczęto edycję. */
  root: string;
  path: string;
  error: string;
  /** Plik zmienił się w innym miejscu (a nie zwykły błąd zapisu). */
  conflict: boolean;
  at: string;
}

export interface ObjectDraft extends DraftInfo {
  kind: "object";
  patch: ObjectPatch;
  base: ObjectBase;
}

export interface CanvasDraft extends DraftInfo {
  kind: "canvas";
  content: string;
  base: string;
}

export interface TextDraft extends DraftInfo {
  kind: "text";
  content: string;
  base: string;
}

export type Draft = ObjectDraft | CanvasDraft | TextDraft;

const STORAGE_KEY = "unsaved.changes";

function restore(): Draft[] {
  try {
    const list = JSON.parse(localStorage.getItem(STORAGE_KEY) ?? "[]");
    return Array.isArray(list) ? list : [];
  } catch {
    return [];
  }
}

export const unsaved = $state({
  list: restore(),
  root: "",
  /** Czy zmiany udało się zachować także na wypadek zamknięcia aplikacji. */
  persisted: true,
});

function setDrafts(list: Draft[]) {
  unsaved.list = list;
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(list));
    unsaved.persisted = true;
  } catch {
    unsaved.persisted = false;
  }
}

/** Niezapisane zmiany z otwartego vaulta. */
export function currentDrafts(): Draft[] {
  return unsaved.list.filter((d) => d.root === unsaved.root);
}

export function setVaultRoot(root: string) {
  unsaved.root = root;
}

export function discardDraft(id: string) {
  setDrafts(unsaved.list.filter((d) => d.id !== id));
}

/** Dopisuje niezapisaną zmianę albo zastępuje jej wcześniejszą wersję. */
function keepDraft(draft: Draft, previous?: string) {
  const i = unsaved.list.findIndex((d) => d.id === previous);
  setDrafts(i >= 0 ? unsaved.list.map((d, j) => (j === i ? draft : d)) : [...unsaved.list, draft]);
}

const draftInfo = (root: string, path: string, error: unknown, id?: string): DraftInfo => ({
  id: id ?? crypto.randomUUID(),
  root,
  path,
  error: String(error),
  conflict: isConflict(error),
  at: new Date().toISOString(),
});

// --- Kolejka: zapisy jednego pliku idą po kolei ---

const queues = new Map<string, Promise<unknown>>();
/** Liczba trwających zapisów pliku. */
const pending = new SvelteMap<string, number>();

/** `target` to `id` obiektu (nie zmienia się razem z nazwą pliku) albo ścieżka. */
function enqueue<T>(root: string, target: string, job: () => Promise<T>): Promise<T> {
  const key = `${root}\n${target}`;
  // Zapis może ruszyć w trakcie usuwania widoku (znikające pole traci fokus).
  // Bez `untrack` Svelte rzuca wtedy błąd, zanim zmiana trafi do kolejki.
  untrack(() => pending.set(key, (pending.get(key) ?? 0) + 1));
  const result = (queues.get(key) ?? Promise.resolve()).then(job, job);
  const tail = result
    .catch(() => {})
    .then(() => {
      if (queues.get(key) === tail) queues.delete(key);
      // Po tym, jak widok przyjmie wynik zapisu: inaczej mignęłaby stara wartość.
      setTimeout(() => {
        const left = (pending.get(key) ?? 1) - 1;
        if (left > 0) pending.set(key, left);
        else pending.delete(key);
      });
    });
  queues.set(key, tail);
  return result;
}

/** Plik ma trwający zapis albo niezapisane zmiany: nie podmieniamy go w edytorze. */
export function isHeld(path: string, id: string): boolean {
  return pending.has(`${unsaved.root}\n${id}`) || hasDraft(path, id);
}

/** Czy obiekt ma niezapisane zmiany. */
export function hasDraft(path: string, id: string): boolean {
  return unsaved.list.some((d) => d.kind === "object" && isDraftOf(d, unsaved.root, path, id));
}

/** Starą ścieżkę mógł zająć inny obiekt, a starsze wersje nie zapisywały `id`. */
const isDraftOf = (d: ObjectDraft, root: string, path: string, id: string | undefined) =>
  d.root === root && d.path === path && (!d.base.id || !id || d.base.id === id);

/** Zmiany nazw plików zrobione przez zapis tytułu: vault, stara i nowa ścieżka, `id`. */
const renames = new Set<string>();
const renameKey = (root: string, from: string, to: string, id: string) => [root, from, to, id].join("\n");

/** Po zmianie nazwy pliku niezapisane zmiany też wskazują nową ścieżkę. */
function onRenamed(root: string, from: string, saved: ObjectData) {
  if (saved.path === from) return;
  renames.add(renameKey(root, from, saved.path, saved.id));
  const moved = (d: Draft) => d.kind === "object" && d.base.id === saved.id && isDraftOf(d, root, from, saved.id);
  if (unsaved.list.some(moved)) setDrafts(unsaved.list.map((d) => (moved(d) ? { ...d, path: saved.path } : d)));
}

// --- Otwarte edytory ---

const editors = new Set<() => unknown>();

/** Rejestruje edytor, który ma coś do zapisania. Zwraca funkcję wyrejestrowującą. */
export function registerEditor(flush: () => unknown): () => void {
  editors.add(flush);
  return () => editors.delete(flush);
}

/** Zapisuje otwarte edytory i czeka na zapisy (przed zmianą vaulta). */
export async function settle() {
  if (document.activeElement instanceof HTMLElement) document.activeElement.blur();
  await Promise.all([...editors].map((flush) => flush()));
  while (queues.size > 0) await Promise.all(queues.values());
}

/** Przenosi do kosza obiekt albo tablicę razem z ich nieużywanymi zdjęciami. */
export async function trash(path: string, id?: string) {
  const root = unsaved.root;
  // Zdjęcie mogło właśnie trafić do innej notatki, która nie jest jeszcze zapisana.
  await settle();
  const drafts = JSON.stringify(unsaved.list.filter((d) => d.root === root));
  if (id) await backend.remove(path, id, root, drafts);
  else await backend.deleteCanvas(path, root, drafts);
}

// --- Obiekty ---

const same = (a: unknown, b: unknown) => JSON.stringify(a ?? null) === JSON.stringify(b ?? null);

/** Wartości obiektu, które zmienia `patch`: punkt wyjścia do zapisu. */
export function baseOf(obj: ObjectData, patch: ObjectPatch): ObjectBase {
  const base: ObjectBase = { id: obj.id };
  if (patch.title !== undefined) base.title = obj.title;
  if (patch.status !== undefined) base.status = obj.status ?? "";
  if (patch.body !== undefined) base.body = obj.body;
  if (patch.fields) {
    base.fields = Object.fromEntries(Object.keys(patch.fields).map((k) => [k, obj.fields[k] ?? null]));
  }
  return base;
}

/** Obiekt po nałożeniu zmian (tak, jak zapisze go rdzeń). */
export function applied(obj: ObjectData, patch: ObjectPatch): ObjectData {
  const fields = { ...obj.fields };
  for (const [k, v] of Object.entries(patch.fields ?? {})) {
    if (v === null) delete fields[k];
    else fields[k] = v;
  }
  return {
    ...obj,
    title: patch.title ?? obj.title,
    status: patch.status !== undefined ? patch.status || null : obj.status,
    body: patch.body ?? obj.body,
    fields,
  };
}

/**
 * Nowsza edycja tego samego miejsca: zaczyna się od wartości, których nie
 * udało się zapisać. Zwraca punkt wyjścia całej edycji albo null.
 */
function continued(draft: ObjectDraft, patch: ObjectPatch, base: ObjectBase): ObjectBase | null {
  const next: ObjectBase = { ...base, fields: { ...base.fields } };
  for (const key of ["title", "status", "body"] as const) {
    if (draft.patch[key] === undefined) continue;
    if (patch[key] === undefined || !same(base[key], draft.patch[key])) return null;
    next[key] = draft.base[key];
  }
  for (const [key, value] of Object.entries(draft.patch.fields ?? {})) {
    if (!patch.fields || !(key in patch.fields) || !same(base.fields?.[key], value)) return null;
    next.fields![key] = draft.base.fields?.[key] ?? null;
  }
  return next;
}

/**
 * Zapisuje zmianę obiektu. Gdy się nie uda, zachowuje ją w `unsaved`
 * i zwraca undefined (nie rzuca błędu).
 */
export function saveObject(
  path: string,
  patchIn: ObjectPatch,
  baseIn: ObjectBase,
): Promise<ObjectData | undefined> {
  const root = unsaved.root;
  const patch = $state.snapshot(patchIn) as ObjectPatch;
  const startedFrom = $state.snapshot(baseIn) as ObjectBase;
  return enqueue(root, startedFrom.id ?? path, async () => {
    let base = startedFrom;
    let previous: string | undefined;
    for (const d of unsaved.list) {
      if (d.kind !== "object" || !isDraftOf(d, root, path, startedFrom.id)) continue;
      const merged = continued(d, patch, startedFrom);
      if (merged) {
        base = merged;
        previous = d.id;
        break;
      }
    }
    try {
      const saved = await backend.update(path, { ...patch, base }, root);
      if (previous) discardDraft(previous);
      onRenamed(root, path, saved);
      return saved;
    } catch (e) {
      keepDraft({ ...draftInfo(root, path, e, previous), kind: "object", patch, base }, previous);
      return undefined;
    }
  });
}

/**
 * Stan edycji obiektu w formularzu.
 *
 * Dopóki użytkownik pisze, trwa zapis albo są niezapisane zmiany, `current`
 * nie przyjmuje zmian z dysku. Dzięki temu odświeżenie nie kasuje pisanego
 * tekstu, a zapis zna wartości, od których naprawdę zaczęto edycję.
 */
export function createEdit<T extends ObjectData | null>(
  get: () => T,
  onsave: (path: string, patch: ObjectPatch, base: ObjectBase) => void,
) {
  let last: ObjectData | null = null;
  let typing = $state(false);
  let revision = $state(0);
  let node: HTMLElement | undefined;

  const isField = (el: unknown) =>
    el instanceof HTMLElement &&
    (el.isContentEditable || el.matches("textarea, select, input:not([type=checkbox], [type=button], [type=file])"));

  const current = $derived.by(() => {
    void revision;
    const next = get();
    // Pole mogło zniknąć bez zdarzenia focusout (np. usunięty wiersz).
    const busy = typing && !!node?.contains(document.activeElement);
    if (next && last?.id === next.id && (busy || isHeld(next.path, next.id))) {
      if (last.path === next.path) return last as T;
      // Zapis tytułu zmienił nazwę pliku, ale edycja tego samego obiektu trwa dalej.
      // Lista wczytana przed zapisem może na chwilę wrócić do starej ścieżki.
      const { path } = last;
      const renamed = (from: string, to: string) => renames.has(renameKey(unsaved.root, from, to, next.id));
      if (renamed(path, next.path) || renamed(next.path, path)) {
        last = { ...last, path: next.path, slug: next.slug };
        return last as T;
      }
    }
    last = next;
    return next;
  });

  function advance(id: string, patch: ObjectPatch) {
    if (last?.id !== id) return;
    last = applied(last, patch);
    untrack(() => revision++);
  }

  return {
    get current(): T {
      return current;
    },
    save(patch: ObjectPatch) {
      const obj = current;
      if (!obj) return;
      const base = baseOf(obj, patch);
      const path = obj.path;
      // Najpierw zapis (trafia do kolejki), potem nowy punkt wyjścia.
      onsave(path, patch, base);
      advance(obj.id, patch);
    },
    /** Zapis treści z edytora tekstu, który sam pilnuje punktu wyjścia. */
    saveBody(path: string, body: string, base: string, id: string) {
      onsave(path, { body }, { id, body: base });
      advance(id, { body });
    },
    /** Akcja Svelte: śledzi, czy użytkownik pisze w formularzu. */
    track(el: HTMLElement) {
      node = el;
      /** Pole, które ma fokus. */
      let field: HTMLElement | null = null;
      // Te zdarzenia przychodzą też w trakcie usuwania widoku (zob. enqueue).
      const onIn = (e: FocusEvent) => {
        field = isField(e.target) ? (e.target as HTMLElement) : null;
        untrack(() => (typing = field !== null));
      };
      const onOut = (e: FocusEvent) => {
        field = null;
        untrack(() => (typing = isField(e.relatedTarget) && el.contains(e.relatedTarget as Node)));
      };
      el.addEventListener("focusin", onIn);
      el.addEventListener("focusout", onOut);
      if (el.contains(document.activeElement)) typing = isField(document.activeElement);
      return {
        destroy() {
          el.removeEventListener("focusin", onIn);
          el.removeEventListener("focusout", onOut);
          // WebKit nie zgłasza utraty fokusu, gdy pole znika razem z formularzem, więc pole
          // nie zapisałoby zmiany. Teraz Svelte podaje jeszcze poprzednie wartości, czyli
          // właściwy obiekt. Pomijamy pole usunięte wcześniej (np. skasowany wiersz)
          // i edytor tekstu, który sam zapisuje treść przy zamykaniu.
          if (field && el.contains(field) && !field.closest(".ProseMirror")) field.dispatchEvent(new FocusEvent("blur"));
          typing = false;
        },
      };
    },
  };
}

// --- Tablice i pliki tekstowe ---

const write = (kind: "canvas" | "text", path: string, content: string, base: string, root: string) =>
  kind === "canvas" ? backend.writeCanvas(path, content, base, root) : backend.writeTextFile(path, content, base, root);

/**
 * Zapisuje cały plik. Po błędzie zachowuje go w `unsaved` i zwraca id
 * niezapisanej zmiany; po udanym zapisie zwraca null.
 */
export function saveWhole(
  kind: "canvas" | "text",
  root: string,
  path: string,
  content: string,
  base: string,
  previous: string | null,
): Promise<string | null> {
  return enqueue(root, path, async () => {
    try {
      await write(kind, path, content, base, root);
      if (previous) discardDraft(previous);
      return null;
    } catch (e) {
      const draft: CanvasDraft | TextDraft = {
        ...draftInfo(root, path, e, previous ?? undefined),
        kind,
        content,
        base,
      };
      keepDraft(draft, previous ?? undefined);
      return draft.id;
    }
  });
}

// --- Rozwiązywanie ---

/** Zapisuje zachowaną zmianę na wersji `disk`, którą użytkownik właśnie widzi. */
export function applyDraft(draft: Draft, disk: ObjectData | string): Promise<void> {
  const d = $state.snapshot(draft) as Draft;
  const target = d.kind === "object" ? (disk as ObjectData).id : d.path;
  return enqueue(d.root, target, async () => {
    if (d.kind === "object") {
      const saved = await backend.update(d.path, { ...d.patch, base: baseOf(disk as ObjectData, d.patch) }, d.root);
      onRenamed(d.root, d.path, saved);
    } else {
      await write(d.kind, d.path, d.content, disk as string, d.root);
    }
    discardDraft(d.id);
  });
}

/** Obecna zawartość pliku do porównania z zachowaną zmianą. */
export function readDisk(d: Draft): Promise<ObjectData | string> {
  if (d.kind === "object") return backend.read(d.path, d.base.id);
  return d.kind === "canvas" ? backend.readCanvas(d.path) : readText(d.path);
}

/** Zapisuje zachowaną tablicę albo tekst jako nowy plik, obok obecnego. */
export async function draftAsCopy(draft: CanvasDraft | TextDraft) {
  const d = $state.snapshot(draft) as CanvasDraft | TextDraft;
  // Kopia trafia do otwartego vaulta, więc musi to być ten sam vault.
  if (d.root !== unsaved.root) throw new Error(t("Otwarto inny vault"));
  const [, project, , region] = d.path.split("/");
  if (d.kind === "text") {
    const name = d.path.split("/").pop()!.replace(/(\.[^.]*)$/, ` (${t("moja wersja")})$1`);
    // Kopia trafia do tego samego folderu (plik z załączników: do głównego).
    const [, , , , top, ...rest] = d.path.split("/");
    const folder = top === "documents" ? rest.slice(0, -1).join("/") : "";
    await backend.saveFile(project, region, folder, new File([d.content], name), d.root);
    discardDraft(d.id);
    return;
  }
  const name = d.path.split("/").pop()!.replace(/\.canvas$/, "");
  const info = await backend.createCanvas(project, region, `${name} (${t("moja wersja")})`);
  await backend.writeCanvas(info.path, d.content, undefined, d.root);
  discardDraft(d.id);
}
