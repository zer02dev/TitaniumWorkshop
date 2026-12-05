// Opis pliku: tytuł, znaczniki i zakładki. Zapisujemy go w obiekcie typu
// `file`, więc samo zdjęcie albo PDF się nie zmienia.
import { onDestroy } from "svelte";
import { backend, type ObjectData, type ObjectPatch } from "./api";
import { newId } from "./canvas";
import { applied, baseOf, isHeld, registerEditor, saveObject, unsaved } from "./saves.svelte";
import { errorText, t } from "./i18n.svelte";

interface Item {
  /** Unikalny na liście (także gdy plik ma kilka opisów). */
  key: string;
  id: string;
  /** Ścieżka obiektu, w którym jest zapisany. */
  note: string;
  page: number;
}

export interface Mark extends Item {
  /** Położenie od 0 do 1, licząc od lewego górnego rogu zdjęcia albo strony. */
  x: number;
  y: number;
  color: string;
  label: string;
}

export interface Bookmark extends Item {
  title: string;
}

/** To, czego potrzebuje warstwa ze znacznikami na zdjęciu albo stronie. */
export interface MarkTools {
  marks: Mark[];
  adding: boolean;
  color: string;
  labels: boolean;
  selected: string | null;
  add: (page: number, x: number, y: number) => void;
  move: (mark: Mark, x: number, y: number) => void;
  select: (mark: Mark) => void;
  menu: (e: MouseEvent, mark: Mark) => void;
  freeze: (on: boolean) => void;
}

type ListName = "marks" | "bookmarks";
type Raw = Record<string, unknown>;

const isObject = (v: unknown): v is Raw => typeof v === "object" && v !== null && !Array.isArray(v);
const num = (v: unknown, fallback: number) => (typeof v === "number" && Number.isFinite(v) ? v : fallback);
const str = (v: unknown) => (typeof v === "string" ? v : typeof v === "number" ? String(v) : "");
const clamp = (v: number) => Math.min(1, Math.max(0, v));
const round = (v: number) => Math.round(clamp(v) * 10000) / 10000;

function rawList(note: ObjectData, name: ListName): unknown[] {
  const value = note.fields[name] ?? [];
  // Nieznanego zapisu nie ruszamy, żeby niczego nie skasować.
  if (!Array.isArray(value)) throw new Error(t("Pole „{name}” w pliku {path} nie jest listą", { name, path: note.path }));
  return value;
}

/** Elementy listy z pliku. Brakujące albo powtórzone `id` zastępuje pozycja. */
function items(note: ObjectData, name: ListName): { id: string; raw: Raw }[] {
  const value = note.fields[name];
  const used = new Set<string>();
  return (Array.isArray(value) ? value : []).flatMap((raw, i) => {
    if (!isObject(raw)) return [];
    const own = str(raw.id);
    const id = own && !used.has(own) ? own : `#${i}`;
    used.add(id);
    return [{ id, raw }];
  });
}

const base = (note: ObjectData, id: string, raw: Raw): Item => ({
  key: `${note.path}:${id}`,
  id,
  note: note.path,
  page: Math.max(1, Math.round(num(raw.page, 1))),
});

export function createFileNotes(path: string, get: () => ObjectData[], onsaved: (note: ObjectData) => void) {
  const root = unsaved.root;
  /** Ostatnia znana wersja każdego opisu, razem z trwającymi zmianami. */
  const last = new Map<string, ObjectData>();
  let created = $state.raw<ObjectData | null>(null);
  let createdSeen = false;
  let frozen = $state(0);
  let revision = $state(0);
  let error = $state<string | null>(null);
  let ensuring: Promise<ObjectData> | null = null;

  const list = $derived.by(() => {
    void revision;
    const fresh = get();
    if (created && fresh.some((n) => n.path === created!.path)) createdSeen = true;
    const all = created && !createdSeen ? [...fresh, created] : fresh;
    return all.map((n) => {
      const kept = last.get(n.path);
      // Zmiana z dysku czeka na koniec pisania, przeciągania i zapisu.
      if (kept?.id === n.id && (frozen > 0 || isHeld(n.path, n.id))) return kept;
      last.set(n.path, n);
      return n;
    });
  });

  const marks = $derived(
    list.flatMap((n) =>
      items(n, "marks").map(({ id, raw }): Mark => ({
        ...base(n, id, raw),
        x: clamp(num(raw.x, 0.5)),
        y: clamp(num(raw.y, 0.5)),
        color: str(raw.color) || "1",
        label: str(raw.label),
      })),
    ),
  );

  const bookmarks = $derived(
    list
      .flatMap((n) => items(n, "bookmarks").map(({ id, raw }): Bookmark => ({ ...base(n, id, raw), title: str(raw.title) })))
      .sort((a, b) => a.page - b.page),
  );

  function save(note: ObjectData, patch: ObjectPatch) {
    if (unsaved.root !== root) throw new Error(t("Otwarto inny vault, więc zmiana nie została zapisana"));
    saveObject(note.path, patch, baseOf(note, patch)).then((saved) => saved && onsaved(saved));
    last.set(note.path, applied(note, patch));
    revision++;
  }

  /** Zmienia opis. Gdy go jeszcze nie ma, najpierw go tworzy (zawsze tylko jeden). */
  async function run(notePath: string | null, change: (note: ObjectData) => ObjectPatch): Promise<ObjectData | null> {
    try {
      let target = notePath ?? list[0]?.path;
      if (!target) {
        ensuring ??= backend.ensureFileNote(path, root).finally(() => (ensuring = null));
        const note = await ensuring;
        if (!last.has(note.path)) {
          last.set(note.path, note);
          created = note;
        }
        target = note.path;
      }
      const note = last.get(target);
      if (!note) return null;
      error = null;
      save(note, change(note));
      return note;
    } catch (e) {
      error = errorText(e);
      return null;
    }
  }

  const edits = new Set<Promise<unknown>>();
  function edit(notePath: string | null, change: (note: ObjectData) => ObjectPatch) {
    const job = run(notePath, change);
    edits.add(job);
    job.then(() => edits.delete(job));
    return job;
  }

  const unregister = registerEditor(() => Promise.all(edits));
  onDestroy(() => {
    Promise.all(edits).then(unregister);
  });

  const add = async (name: ListName, value: Raw) => {
    const id = newId();
    const note = await edit(null, (n) => ({ fields: { [name]: [...rawList(n, name), { id, ...value }] } }));
    return note ? `${note.path}:${id}` : null;
  };

  /** Zmienia albo usuwa (null) jeden element. Pozostałe i nieznane pola zostają. */
  const change = (name: ListName, item: Item, values: Raw | null) =>
    edit(item.note, (n) => {
      const all = rawList(n, name);
      const target = items(n, name).find((i) => i.id === item.id)?.raw;
      return {
        fields: {
          [name]: all.flatMap((raw) => (raw !== target ? [raw] : values ? [{ ...target, ...values }] : [])),
        },
      };
    });

  return {
    get list() {
      return list;
    },
    get marks() {
      return marks;
    },
    get bookmarks() {
      return bookmarks;
    },
    get error() {
      return error;
    },
    freeze(on: boolean) {
      frozen += on ? 1 : -1;
    },
    rename: (title: string) => edit(null, () => ({ title })),
    /** Zwraca klucz nowego znacznika albo null po błędzie. `page` tylko dla PDF-ów. */
    addMark: (page: number | null, x: number, y: number, color: string) =>
      add("marks", { ...(page ? { page } : {}), x: round(x), y: round(y), color, label: "" }),
    moveMark: (m: Mark, x: number, y: number) => change("marks", m, { x: round(x), y: round(y) }),
    changeMark: (m: Mark, values: { color?: string; label?: string }) => change("marks", m, values),
    addBookmark: (page: number, title: string) => add("bookmarks", { page, title }),
    changeBookmark: (b: Bookmark, title: string) => change("bookmarks", b, { title }),
    /** Usuwa element i zwraca funkcję, która go przywraca. */
    async remove(name: ListName, item: Item): Promise<(() => void) | null> {
      const before = last.get(item.note);
      const raw = before && items(before, name).find((i) => i.id === item.id)?.raw;
      if (!raw || !(await change(name, item, null))) return null;
      return () => void edit(item.note, (n) => ({ fields: { [name]: [...rawList(n, name), raw] } }));
    },
  };
}

export type FileNotes = ReturnType<typeof createFileNotes>;
