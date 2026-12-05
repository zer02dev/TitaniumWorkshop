// Menu kontekstowe: prawy przycisk myszy, dwa palce na gładziku albo Ctrl+klik na Macu.
// Pola tekstowe, edytor i zaznaczony tekst mają menu systemowe (kopiuj, wklej, pisownia).
import type { ObjectData } from "./api";
import type { IconName } from "./icons";
import { t } from "./i18n.svelte";

export interface MenuItem {
  label: string;
  icon?: IconName;
  danger?: boolean;
  /** Zaznaczona pozycja (np. obecny status); false = jedna z opcji do wyboru. */
  checked?: boolean;
  /** Skrót klawiszowy do pokazania. */
  keys?: string;
  /** Pytanie przed wykonaniem. */
  confirm?: string;
  /** Przycisk przy pytaniu (domyślnie „Usuń”). */
  confirmLabel?: string;
  run: () => unknown;
}

export type MenuEntry = MenuItem | { header: string } | "separator";

export const menu = $state<{ open: { x: number; y: number; entries: MenuEntry[] } | null }>({ open: null });

const isMac = navigator.userAgent.includes("Mac OS");

/** Kliknięcie otwierające menu kontekstowe (na Macu także Ctrl+klik). */
export const isMenuClick = (e: MouseEvent) => e.button === 2 || (isMac && e.ctrlKey);

/** Czy kliknięto tekst zaznaczony już wcześniej. WebKit przy prawym
 *  przycisku sam zaznacza słowo, więc sprawdzamy to przed menu. */
let onSelection = false;

function selectionAt(target: EventTarget | null): boolean {
  const s = getSelection();
  return !!s && !s.isCollapsed && target instanceof Node && s.containsNode(target, true);
}

addEventListener("pointerdown", (e) => (onSelection = selectionAt(e.target)), true);

/** Czy w tym miejscu ma się pokazać menu systemowe. */
export function usesSystemMenu(e: MouseEvent): boolean {
  if (onSelection) return true;
  return e.target instanceof Element && !!e.target.closest('input, textarea, select, [contenteditable="true"]');
}

export function openMenu(e: MouseEvent, entries: MenuEntry[]) {
  if (e.defaultPrevented || usesSystemMenu(e)) return;
  e.preventDefault();
  e.stopPropagation();
  // Słowo zaznaczone przez samo kliknięcie.
  if (selectionAt(e.target)) getSelection()?.removeAllRanges();
  menu.open = { x: e.clientX, y: e.clientY, entries };
}

/** Własne menu w edytorze (np. w tabeli). Zaznaczony tekst nadal ma menu systemowe. */
export function openEditorMenu(e: MouseEvent, entries: MenuEntry[]) {
  if (e.defaultPrevented || onSelection) return;
  e.preventDefault();
  e.stopPropagation();
  menu.open = { x: e.clientX, y: e.clientY, entries };
}

export function copyText(text: string): Promise<void> {
  return navigator.clipboard.writeText(text);
}

/** Menu obiektu z listy albo tablicy. */
export function objectMenu<S extends string>(
  obj: ObjectData,
  actions: {
    open: () => void;
    remove?: () => unknown;
    status?: { list: readonly { key: S; label: string }[]; current: S; set: (status: S) => void };
    /** Dodatkowe pozycje pod „Otwórz”. */
    extra?: MenuEntry[];
  },
): MenuEntry[] {
  const { status, remove } = actions;
  const entries: MenuEntry[] = [
    { label: t("Otwórz"), icon: "enter", run: actions.open },
    ...(actions.extra ?? []),
    { label: t("Kopiuj tytuł"), icon: "copy", run: () => copyText(obj.title) },
    { label: t("Kopiuj link do obiektu"), icon: "link", run: () => copyText(`[[${obj.slug}]]`) },
  ];
  if (status) {
    entries.push(
      "separator",
      { header: t("Status") },
      ...status.list.map((s) => ({
        label: s.label,
        checked: s.key === status.current,
        run: () => s.key !== status.current && status.set(s.key),
      })),
    );
  }
  if (remove) {
    entries.push("separator", {
      label: t("Przenieś do kosza"),
      icon: "trash",
      danger: true,
      confirm: t("Przenieść „{title}” do kosza?", { title: obj.title }),
      confirmLabel: t("Przenieś"),
      run: remove,
    });
  }
  return entries;
}
