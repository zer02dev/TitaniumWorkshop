// Logika zadań: statusy, checklisty w treści Markdown, terminy.
import type { ObjectData } from "./api";

export const TASK_STATUSES = [
  { key: "do-zrobienia", label: "Do zrobienia" },
  { key: "w-trakcie", label: "W trakcie" },
  { key: "wstrzymane", label: "Wstrzymane" },
  { key: "zrobione", label: "Zrobione" },
] as const;

export type TaskStatus = (typeof TASK_STATUSES)[number]["key"];

const KNOWN = new Set<string>(TASK_STATUSES.map((s) => s.key));

/** Status do wyświetlenia; brak lub nieznany → "do-zrobienia". */
export function taskStatus(t: ObjectData): TaskStatus {
  return t.status && KNOWN.has(t.status) ? (t.status as TaskStatus) : "do-zrobienia";
}

export function statusLabel(key: string | null): string {
  return TASK_STATUSES.find((s) => s.key === key)?.label ?? key ?? "Do zrobienia";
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

/** Dodaje punkt pod ostatnim punktem checklisty albo na końcu treści. */
export function addChecklistItem(body: string, text: string): string {
  const lines = body.split("\n");
  const items = parseChecklist(body);
  const newLine = `- [ ] ${text.trim()}`;
  if (items.length > 0) {
    lines.splice(items[items.length - 1].line + 1, 0, newLine);
    return lines.join("\n");
  }
  const trimmed = body.replace(/\s+$/, "");
  return `${trimmed ? `${trimmed}\n\n` : "\n"}${newLine}\n`;
}

export function progress(t: ObjectData): { done: number; total: number } {
  const items = parseChecklist(t.body);
  return { done: items.filter((i) => i.done).length, total: items.length };
}

export function dueDate(t: ObjectData): string | null {
  const d = t.fields.due;
  return typeof d === "string" && /^\d{4}-\d{2}-\d{2}/.test(d) ? d.slice(0, 10) : null;
}

export function formatDue(iso: string): string {
  const [y, m, d] = iso.split("-");
  return `${d}.${m}.${y}`;
}

export function isOverdue(t: ObjectData): boolean {
  const due = dueDate(t);
  if (!due || taskStatus(t) === "zrobione") return false;
  return due < new Date().toISOString().slice(0, 10);
}
