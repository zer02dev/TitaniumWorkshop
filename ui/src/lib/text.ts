/** Polska odmiana liczebnika: 1 zadanie, 2–4 zadania, 5+ zadań (ale 22–24 zadania). */
export function plural(n: number, one: string, few: string, many: string): string {
  if (n === 1) return one;
  const d = n % 10;
  const t = n % 100;
  return d >= 2 && d <= 4 && (t < 12 || t > 14) ? few : many;
}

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
