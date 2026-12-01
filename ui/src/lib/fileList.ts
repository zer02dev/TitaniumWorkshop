// Lista plików regionu: pliki z dysku połączone z ich opisami.
import type { FileInfo, FileList, ObjectData } from "./api";
import { extension, fileName, isImage } from "./files";
import type { IconName } from "./icons";

export interface FileEntry {
  path: string;
  /** Sama nazwa pliku. */
  name: string;
  /** Folder w module (`""` = główny). */
  folder: string;
  title: string;
  /** null, gdy został sam opis (brak pliku na dysku). */
  file: FileInfo | null;
  notes: ObjectData[];
}

export type FileKind = "image" | "pdf" | "text" | "docx" | "other";

// Te same listy są w rdzeniu (crates/core/src/files.rs), który sprawdza je przy zapisie i otwieraniu.
const TEXT = ["txt", "md", "csv", "log"];
const OPENABLE = [
  ...["pdf", "jpg", "jpeg", "png", "webp", "gif", "avif", "bmp", "tif", "tiff", "heic", "heif", ...TEXT],
  ...["docx", "xlsx", "pptx", "odt", "ods", "odp", "rtf", "pages", "numbers", "key"],
];

export function fileKind(path: string): FileKind {
  const ext = extension(path);
  if (isImage(path)) return "image";
  if (ext === "pdf" || ext === "docx") return ext;
  return TEXT.includes(ext) ? "text" : "other";
}

export const canOpen = (path: string) => OPENABLE.includes(extension(path));

export const KIND_ICONS: Record<FileKind, IconName> = {
  image: "image",
  pdf: "book",
  text: "text",
  docx: "note",
  other: "file",
};

export function formatSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  const kb = bytes / 1024;
  const [value, unit] = kb < 1024 ? [kb, "KB"] : [kb / 1024, "MB"];
  return `${value.toLocaleString("pl", { maximumFractionDigits: value < 10 ? 1 : 0 })} ${unit}`;
}

/** Folder nadrzędny (`""` = główny). */
export const parentOf = (path: string) => path.slice(0, Math.max(0, path.lastIndexOf("/")));

/** Czy `path` to `folder` albo coś w nim. Wszystko jest w folderze głównym (`""`). */
export const isInside = (path: string, folder: string) =>
  !folder || path === folder || path.startsWith(`${folder}/`);

/** Najbliższy istniejący folder. */
export function existing(folder: string, folders: string[]): string {
  while (folder && !folders.includes(folder)) folder = parentOf(folder);
  return folder;
}

/** `dir` to folder modułu, np. `projects/e36/regions/silnik/documents`. */
export function fileEntries({ files, folders }: FileList, notes: ObjectData[], dir: string): FileEntry[] {
  const byPath = new Map<string, FileEntry>();
  const entry = (path: string, title: string, file: FileInfo | null): FileEntry => {
    // Opis brakującego pliku może wskazywać folder, którego już nie ma.
    const folder = existing(parentOf(path.slice(dir.length + 1)), folders);
    return { path, name: fileName(path), folder, title, file, notes: [] };
  };
  for (const file of files) byPath.set(file.path, entry(file.path, fileName(file.path), file));
  for (const note of notes) {
    const path = note.fields.file;
    // Opis załącznika albo pliku z innego regionu.
    if (typeof path !== "string" || !path.startsWith(`${dir}/`)) continue;
    const e = byPath.get(path) ?? entry(path, "", null);
    byPath.set(path, e);
    if (e.notes.length === 0) e.title = note.title;
    e.notes.push(note);
  }
  return [...byPath.values()];
}
