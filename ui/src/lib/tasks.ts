// Logika zadań: statusy, checklisty w treści Markdown, terminy.
import type { ObjectData, TaskStatusDef } from "./api";
import { i18n, t } from "./i18n.svelte";
import { settings } from "./settings.svelte";

/** Wbudowane kolumny: nazwy w bieżącym języku. Klucze są w plikach i się nie zmieniają. */
const BUILTIN: Record<string, () => string> = {
  "do-zrobienia": () => t("Do zrobienia"),
  "w-trakcie": () => t("W trakcie"),
  wstrzymane: () => t("Wstrzymane"),
  zrobione: () => t("Zrobione"),
};

export const isBuiltinColumn = (key: string) => key in BUILTIN;

/** Klucz statusu zadania (wbudowany albo z własnej kolumny). */
export type TaskStatus = string;

export interface TaskColumn {
  key: TaskStatus;
  /** Nazwa do wyświetlenia. */
  label: string;
  /** Zadania w tej kolumnie są ukończone. */
  done: boolean;
}

/** Nazwa kolumny: własna albo, przy wbudowanej, domyślna w bieżącym języku. */
export function columnLabel(c: TaskStatusDef): string {
  return c.name || BUILTIN[c.key]?.() || c.key;
}

/** Kolumny tablicy zadań z ustawień vaulta, w kolejności. */
export function taskColumns(): TaskColumn[] {
  return settings.taskStatuses.map((c) => ({ key: c.key, label: columnLabel(c), done: c.done }));
}

/** Status do wyświetlenia; brak lub nieznany → pierwsza kolumna. */
export function taskStatus(t: ObjectData): TaskStatus {
  const cols = settings.taskStatuses;
  return t.status && cols.some((c) => c.key === t.status) ? t.status : (cols[0]?.key ?? "do-zrobienia");
}

/** Status nowego zadania: pierwsza kolumna. */
export function firstTaskStatus(): TaskStatus {
  return settings.taskStatuses[0]?.key ?? "do-zrobienia";
}

/** Czy zadanie jest w kolumnie oznaczonej jako „ukończone”. */
export function isDone(t: ObjectData): boolean {
  const st = taskStatus(t);
  return settings.taskStatuses.some((c) => c.key === st && c.done);
}

export function statusLabel(key: string | null): string {
  const c = settings.taskStatuses.find((s) => s.key === key);
  return c ? columnLabel(c) : (key ?? columnLabel(settings.taskStatuses[0] ?? { key: "do-zrobienia", name: "", done: false }));
}

/** Klasa kropki statusu: kolor wbudowanej kolumny, zielony dla ukończonych. */
export function dotClass(key: string): string {
  if (isBuiltinColumn(key)) return key;
  return settings.taskStatuses.some((c) => c.key === key && c.done) ? "done" : "";
}

// Checklisty: linie "- [ ] tekst" / "- [x] tekst" (także "*").
const CHECK_RE = /^(\s*[-*]\s+\[)([ xX])(\]\s?)(.*)$/;

export interface CheckItem {
  /** Numer linii w treści. */
  line: number;
  done: boolean;
  text: string;
}

export function parseChecklist(body: string): CheckItem[] {
  const items: CheckItem[] = [];
  body.split("\n").forEach((l, line) => {
    const m = CHECK_RE.exec(l);
    if (m) items.push({ line, done: m[2] !== " ", text: m[4] });
  });
  return items;
}

export function toggleChecklistLine(body: string, line: number): string {
  const lines = body.split("\n");
  const m = CHECK_RE.exec(lines[line] ?? "");
  if (!m) return body;
  lines[line] = `${m[1]}${m[2] === " " ? "x" : " "}${m[3]}${m[4]}`;
  return lines.join("\n");
}

/** Linia punktu. Gdy lista się przesunęła, szukamy go po treści. */
function findItem(body: string, item: CheckItem): number | undefined {
  const same = parseChecklist(body).filter((i) => i.text === item.text);
  return (same.find((i) => i.line === item.line) ?? same[0])?.line;
}

/** Zmienia treść punktu. Jeśli już go nie ma, dodaje nowy, żeby tekst nie zginął. */
export function editChecklistItem(body: string, item: CheckItem, text: string): string {
  const line = findItem(body, item);
  if (line === undefined) return addChecklistItem(body, text);
  const lines = body.split("\n");
  lines[line] = lines[line].replace(CHECK_RE, (_all, start, mark) => `${start}${mark}] ${text}`);
  return lines.join("\n");
}

export function removeChecklistItem(body: string, item: CheckItem): string {
  const line = findItem(body, item);
  return line === undefined ? body : body.split("\n").filter((_, i) => i !== line).join("\n");
}

/** Dodaje punkt pod ostatnim punktem checklisty albo (pierwszy) na początku treści. */
export function addChecklistItem(body: string, text: string): string {
  const lines = body.split("\n");
  const items = parseChecklist(body);
  const newLine = `- [ ] ${text.trim()}`;
  if (items.length > 0) {
    lines.splice(items[items.length - 1].line + 1, 0, newLine);
    return lines.join("\n");
  }
  const note = body.trim();
  return note ? `\n${newLine}\n\n${note}\n` : `\n${newLine}\n`;
}

// Treść zadania w pliku to: checklista (linie "- [ ]"), pusta linia, notatka.
// W apce edytujemy je osobno, a przy zapisie składamy z powrotem.

/** Notatka: cała treść bez linii checklisty. */
export function taskNote(body: string): string {
  return body
    .split("\n")
    .filter((l) => !CHECK_RE.test(l))
    .join("\n")
    .replace(/\n{3,}/g, "\n\n")
    .trim();
}

/** Składa treść z linii checklisty (z obecnej treści) i nowej notatki. */
export function withNote(body: string, note: string): string {
  const checklist = body.split("\n").filter((l) => CHECK_RE.test(l));
  const parts: string[] = [];
  if (checklist.length > 0) parts.push(checklist.join("\n"));
  if (note.trim()) parts.push(note.trim());
  return parts.length > 0 ? `\n${parts.join("\n\n")}\n` : "\n";
}

export function progress(t: ObjectData): { done: number; total: number } {
  const items = parseChecklist(t.body);
  return { done: items.filter((i) => i.done).length, total: items.length };
}

export function dueDate(t: ObjectData): string | null {
  const d = t.fields.due;
  return typeof d === "string" && /^\d{4}-\d{2}-\d{2}/.test(d) ? d.slice(0, 10) : null;
}

const MONTHS_EN = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

export function formatDue(iso: string): string {
  const [y, m, d] = iso.split("-");
  return i18n.lang === "en" ? `${Number(d)} ${MONTHS_EN[Number(m) - 1]} ${y}` : `${d}.${m}.${y}`;
}

export function isOverdue(t: ObjectData): boolean {
  const due = dueDate(t);
  if (!due || isDone(t)) return false;
  return due < new Date().toISOString().slice(0, 10);
}
