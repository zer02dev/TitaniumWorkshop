/** Polska odmiana liczebnika: 1 zadanie, 2–4 zadania, 5+ zadań (ale 22–24 zadania). */
export function plural(n: number, one: string, few: string, many: string): string {
  if (n === 1) return one;
  const d = n % 10;
  const t = n % 100;
  return d >= 2 && d <= 4 && (t < 12 || t > 14) ? few : many;
}
