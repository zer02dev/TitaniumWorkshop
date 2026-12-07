// Linki [[...]] w edytorze, zgodne z Obsidianem.
//
// W pliku:   [[montaz-turbo]]  albo  [[montaz-turbo|Montaż turbo]]
// W edytorze: "chip" z tytułem; kliknięcie otwiera obiekt, plik albo folder.
// Wpisanie "[[" pokazuje listę do wyboru z całego projektu.
import { Node, mergeAttributes } from "@tiptap/core";
import { Plugin, PluginKey } from "@tiptap/pm/state";
import Suggestion, { type SuggestionKeyDownProps, type SuggestionProps } from "@tiptap/suggestion";
import type { ObjectType } from "./api";
import { t } from "./i18n.svelte";

export interface LinkItem {
  /** Nazwa obiektu albo ścieżka pliku lub folderu. */
  target: string;
  title: string;
  /** Rodzaj i miejsce. */
  meta: string;
}

export interface WikiLinkOptions {
  /** Podpowiedzi dla wpisanego tekstu. */
  items: (query: string) => LinkItem[] | Promise<LinkItem[]>;
  /** Otwarcie obiektu po kliknięciu linku. */
  onOpen: (target: string) => void;
}

const LINK_RE = /^\[\[([^\]|\n]+?)(?:\|([^\]\n]+?))?\]\]/;

export const TYPE_LABELS: Partial<Record<ObjectType, string>> = {
  get project() { return t("Projekt"); },
  get region() { return t("Region"); },
  get assumption() { return t("Założenie"); },
  get plan() { return t("Plan"); },
  get task() { return t("Zadanie"); },
  get note() { return t("Notatka"); },
  get part() { return t("Część"); },
  get spec() { return t("Specyfikacja"); },
  get log() { return t("Dziennik"); },
  get expense() { return t("Wydatek"); },
  get storage() { return t("Miejsce w magazynie"); },
  get contact() { return t("Kontakt"); },
  get file() { return t("Plik"); },
};

export const WikiLink = Node.create<WikiLinkOptions>({
  name: "wikiLink",
  group: "inline",
  inline: true,
  atom: true,
  selectable: true,

  addOptions() {
    return { items: () => [], onOpen: () => {} };
  },

  addAttributes() {
    // Atrybuty renderujemy sami jako data-* (bez surowych target/label w HTML).
    return {
      target: { default: "", renderHTML: () => ({}) },
      label: { default: null, renderHTML: () => ({}) },
    };
  },

  parseHTML() {
    return [
      {
        tag: "span[data-wikilink]",
        getAttrs: (el) => ({
          target: (el as HTMLElement).dataset.target ?? "",
          label: (el as HTMLElement).dataset.label ?? null,
        }),
      },
    ];
  },

  renderHTML({ node, HTMLAttributes }) {
    return [
      "span",
      mergeAttributes(HTMLAttributes, {
        "data-wikilink": "",
        "data-target": node.attrs.target,
        "data-label": node.attrs.label ?? undefined,
        class: "wikilink",
        title: t("Otwórz: {name}", { name: node.attrs.target }),
      }),
      node.attrs.label || node.attrs.target,
    ];
  },

  renderText({ node }) {
    return `[[${node.attrs.target}${node.attrs.label ? `|${node.attrs.label}` : ""}]]`;
  },

  // Markdown: własna składnia [[...]]
  markdownTokenName: "wikiLink",
  markdownTokenizer: {
    name: "wikiLink",
    level: "inline",
    start: (src: string) => src.indexOf("[["),
    tokenize(src: string) {
      const m = LINK_RE.exec(src);
      if (!m) return undefined;
      return { type: "wikiLink", raw: m[0], target: m[1].trim(), label: m[2]?.trim() ?? null };
    },
  },
  parseMarkdown(token) {
    return { type: "wikiLink", attrs: { target: token.target, label: token.label } };
  },
  renderMarkdown(node) {
    const a = node.attrs ?? {};
    return `[[${a.target}${a.label ? `|${a.label}` : ""}]]`;
  },

  addProseMirrorPlugins() {
    const options = this.options;
    return [
      new Plugin({
        key: new PluginKey("wikiLinkClick"),
        props: {
          handleClickOn(_view, _pos, node) {
            if (node.type.name !== "wikiLink") return false;
            options.onOpen(node.attrs.target);
            return true;
          },
        },
      }),
      Suggestion<LinkItem, LinkItem>({
        editor: this.editor,
        pluginKey: new PluginKey("wikiLinkSuggestion"),
        char: "[[",
        allowSpaces: true,
        allowedPrefixes: null,
        items: ({ query }) => options.items(query),
        command: ({ editor, range, props }) => {
          editor
            .chain()
            .focus()
            .insertContentAt(range, [
              { type: "wikiLink", attrs: { target: props.target, label: safeLabel(props.title) } },
              { type: "text", text: " " },
            ])
            .run();
        },
        render: popup,
      }),
    ];
  },
});

/** Tytuł bez znaków, które zakończyłyby link przed czasem. */
const safeLabel = (title: string) => title.replace(/[[\]|\s]+/g, " ").trim() || null;

const MAX_HEIGHT = 300;
/** Odstęp od kursora i od brzegu okna. */
const GAP = 6;
const MARGIN = 8;

/** Prosta lista podpowiedzi przy kursorze (bez dodatkowych bibliotek). */
function popup() {
  let el: HTMLDivElement | null = null;
  let items: LinkItem[] = [];
  let index = 0;
  let pick: (item: LinkItem) => void = () => {};
  let loading = false;
  let cursor: SuggestionProps<LinkItem, LinkItem>["clientRect"];

  const draw = () => {
    if (!el) return;
    el.replaceChildren();
    if (items.length === 0) {
      const empty = document.createElement("div");
      empty.className = "wl-empty";
      empty.textContent = loading ? t("Szukam…") : t("Brak wyników");
      el.appendChild(empty);
      return;
    }
    items.forEach((item, i) => {
      const row = document.createElement("button");
      row.type = "button";
      row.className = `wl-item${i === index ? " active" : ""}`;
      const title = document.createElement("span");
      title.className = "wl-title";
      title.textContent = item.title;
      const meta = document.createElement("span");
      meta.className = "wl-meta";
      meta.textContent = item.meta;
      row.append(title, meta);
      row.addEventListener("mousedown", (e) => {
        e.preventDefault();
        if (!loading) pick(item);
      });
      el!.appendChild(row);
    });
  };

  const showActive = () => el?.querySelector(".active")?.scrollIntoView({ block: "nearest" });

  /** Lista zawsze mieści się w oknie: pod kursorem albo, gdy jest tam więcej miejsca, nad nim. */
  const place = () => {
    const rect = cursor?.();
    if (!el || !rect) return;
    const { clientWidth: width, clientHeight: height } = document.documentElement;
    const full = Math.min(MAX_HEIGHT, el.scrollHeight + el.offsetHeight - el.clientHeight);
    const below = height - rect.bottom - GAP - MARGIN;
    const above = rect.top - GAP - MARGIN;
    const up = full > below && above > below;
    // Po przewinięciu kursor może być poza oknem, więc liczy się też jego wysokość.
    const space = Math.min(Math.max(up ? above : below, 60), height - 2 * MARGIN);
    el.style.maxHeight = `${Math.min(MAX_HEIGHT, space)}px`;
    const size = el.offsetHeight;
    const top = up ? rect.top - GAP - size : rect.bottom + GAP;
    el.style.top = `${Math.max(MARGIN, Math.min(top, height - size - MARGIN))}px`;
    el.style.left = `${Math.max(MARGIN, Math.min(rect.left, width - el.offsetWidth - MARGIN))}px`;
  };

  const moved = (e: Event) => {
    // Przewijanie samej listy jej nie przesuwa.
    if (e.target !== el) place();
  };

  const close = () => {
    el?.remove();
    el = null;
    removeEventListener("resize", moved);
    removeEventListener("scroll", moved, true);
  };

  const update = (props: SuggestionProps<LinkItem, LinkItem>) => {
    cursor = props.clientRect;
    loading = props.loading;
    // W trakcie szukania zostają poprzednie wyniki, żeby lista nie migała.
    if (!loading || items.length === 0) {
      items = props.items;
      index = 0;
      pick = props.command;
      draw();
    }
    place();
    showActive();
  };

  return {
    onStart(props: SuggestionProps<LinkItem, LinkItem>) {
      close();
      items = [];
      el = document.createElement("div");
      el.className = "wl-popup";
      document.body.appendChild(el);
      addEventListener("resize", moved);
      addEventListener("scroll", moved, true);
      update(props);
    },
    onUpdate: update,
    onKeyDown({ event }: SuggestionKeyDownProps) {
      if (!el) return false;
      if (event.key === "ArrowDown" && items.length) {
        index = (index + 1) % items.length;
        draw();
        showActive();
        return true;
      }
      if (event.key === "ArrowUp" && items.length) {
        index = (index - 1 + items.length) % items.length;
        draw();
        showActive();
        return true;
      }
      if ((event.key === "Enter" || event.key === "Tab") && items[index]) {
        // Poprzednie wyniki mogą już nie pasować do wpisanego tekstu.
        if (!loading) pick(items[index]);
        return true;
      }
      if (event.key === "Escape") {
        close();
        return true;
      }
      return false;
    },
    onExit: close,
  };
}

/** Porównanie bez wielkości liter i polskich znaków. */
export function fold(s: string): string {
  return s
    .toLowerCase()
    .normalize("NFD")
    .replace(/[̀-ͯ]/g, "")
    .replace(/ł/g, "l");
}
