// Logika zadań: statusy, checklisty w treści Markdown, terminy.
import type { ObjectData } from "./api";
import { i18n, t } from "./i18n.svelte";

export const TASK_STATUSES = [
  { key: "do-zrobienia", get label() { return t("Do zrobienia"); } },
  { key: "w-trakcie", get label() { return t("W trakcie"); } },
  { key: "wstrzymane", get label() { return t("Wstrzymane"); } },
  { key: "zrobione", get label() { return t("Zrobione"); } },
] as const;

export type TaskStatus = (typeof TASK_STATUSES)[number]["key"];

const KNOWN = new Set<string>(TASK_STATUSES.map((s) => s.key));

/** Status do wyświetlenia; brak lub nieznany → "do-zrobienia". */
export function taskStatus(t: ObjectData): TaskStatus {
  return t.status && KNOWN.has(t.status) ? (t.status as TaskStatus) : "do-zrobienia";
}

export function statusLabel(key: string | null): string {
  return TASK_STATUSES.find((s) => s.key === key)?.label ?? key ?? t("Do zrobienia");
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
  if (!due || taskStatus(t) === "zrobione") return false;
  return due < new Date().toISOString().slice(0, 10);
}
