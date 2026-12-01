// Linki [[...]] do plików i folderów z modułu Pliki. Cel to pełna ścieżka,
// a w przypadku folderu kończy się ukośnikiem:
// [[projects/e36/regions/silnik/documents/Faktury/|Faktury]]
import { backend } from "./api";
import { fileEntries, parentOf } from "./fileList";
import { fileName } from "./files";

export interface FileTarget {
  region: string;
  /** Cel linku. */
  target: string;
  title: string;
  /** Nazwa na dysku. */
  name: string;
  /** Folder nadrzędny (`""` = główny). */
  folder: string;
  isFolder: boolean;
}

/** Istniejące pliki i foldery z podanych regionów. */
export async function fileTargets(project: string, regions: string[]): Promise<FileTarget[]> {
  const lists = await Promise.all(
    regions.map(async (region): Promise<FileTarget[]> => {
      const dir = `projects/${project}/regions/${region}/documents`;
      try {
        const [disk, notes] = await Promise.all([backend.listFiles(project, region), backend.list(project, region, "file")]);
        return [
          ...disk.folders.map((f) => ({
            region,
            target: `${dir}/${f}/`,
            title: fileName(f),
            name: fileName(f),
            folder: parentOf(f),
            isFolder: true,
          })),
          ...fileEntries(disk, notes, dir)
            .filter((e) => e.file)
            .map((e) => ({ region, target: e.path, title: e.title, name: e.name, folder: e.folder, isFolder: false })),
        ];
      } catch {
        // Błąd w jednym regionie nie może zablokować pozostałych linków.
        return [];
      }
    }),
  );
  return lists.flat();
}

/** Nazwy z tymi znakami (np. nadane w Finderze) zepsułyby link. */
export const canLink = (t: FileTarget) => !/[[\]|#^\n]/.test(t.target);

const plain = (s: string) => s.normalize("NFC").toLowerCase().replace(/\/+$/, "");

/** Cel linku: pełna ścieżka albo sama nazwa pliku (Obsidian), jeśli tylko jeden ją ma. */
export function findFile(list: FileTarget[], link: string): FileTarget | null {
  const wanted = plain(link);
  const exact = list.find((t) => plain(t.target) === wanted);
  if (exact) return exact;
  const named = list.filter((t) => !t.isFolder && plain(t.name) === wanted);
  return named.length === 1 ? named[0] : null;
}
