/** Dodaje albo podmienia element o tej samej ścieżce (bez duplikatów, gdy lista
 *  zdążyła się już przeładować po zmianie plików). */
export function upsert<T extends { path: string }>(list: T[], item: T): T[] {
  return list.some((x) => x.path === item.path)
    ? list.map((x) => (x.path === item.path ? item : x))
    : [...list, item];
}

/** Wstawia zapisany obiekt. Po zmianie tytułu ma on nową ścieżkę, a starą
 *  mógł już zająć inny obiekt, więc liczy się też `id`. */
export function replaceSaved<T extends { id: string; path: string }>(list: T[], path: string, saved: T): T[] {
  return list.map((x) => (x.path === saved.path || (x.path === path && x.id === saved.id) ? saved : x));
}

/** Ścieżka otwartego obiektu w nowej liście: po zmianie nazwy pliku zostaje on otwarty. */
export function follow(
  before: { id: string; path: string }[],
  after: { id: string; path: string }[],
  path: string | null,
): string | null {
  const id = before.find((x) => x.path === path)?.id;
  if (!id || after.some((x) => x.path === path && x.id === id)) return path;
  return after.find((x) => x.id === id)?.path ?? path;
}
