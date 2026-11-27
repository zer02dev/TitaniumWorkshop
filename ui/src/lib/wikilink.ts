// Linki [[...]] w edytorze, zgodne z Obsidianem.
//
// W pliku:   [[montaz-turbo]]  albo  [[montaz-turbo|Montaż turbo]]
// W edytorze: "chip" z tytułem; kliknięcie otwiera obiekt.
// Wpisanie "[[" pokazuje listę obiektów projektu do wyboru.
import { Node, mergeAttributes } from "@tiptap/core";
import { Plugin, PluginKey } from "@tiptap/pm/state";
import Suggestion, { type SuggestionKeyDownProps, type SuggestionProps } from "@tiptap/suggestion";
import type { ObjectType } from "./api";

export interface LinkItem {
  slug: string;
  title: string;
  type: ObjectType;
  regionTitle: string | null;
}

export interface WikiLinkOptions {
  /** Podpowiedzi dla wpisanego tekstu. */
  items: (query: string) => LinkItem[] | Promise<LinkItem[]>;
  /** Otwarcie obiektu po kliknięciu linku. */
  onOpen: (target: string) => void;
}

const LINK_RE = /^\[\[([^\]|\n]+?)(?:\|([^\]\n]+?))?\]\]/;

export const TYPE_LABELS: Partial<Record<ObjectType, string>> = {
  project: "Projekt",
  region: "Region",
  assumption: "Założenie",
  plan: "Plan",
  task: "Zadanie",
  note: "Notatka",
  part: "Część",
  spec: "Specyfikacja",
  log: "Dziennik",
  expense: "Wydatek",
  contact: "Kontakt",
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
        title: `Otwórz: ${node.attrs.target}`,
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
              { type: "wikiLink", attrs: { target: props.slug, label: props.title } },
              { type: "text", text: " " },
            ])
            .run();
        },
        render: popup,
      }),
    ];
  },
});

/** Prosta lista podpowiedzi pod kursorem (bez dodatkowych bibliotek). */
function popup() {
  let el: HTMLDivElement | null = null;
  let items: LinkItem[] = [];
  let index = 0;
  let pick: (item: LinkItem) => void = () => {};

  const draw = () => {
    if (!el) return;
    el.replaceChildren();
    if (items.length === 0) {
      const empty = document.createElement("div");
      empty.className = "wl-empty";
      empty.textContent = "Brak pasujących obiektów";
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
      meta.textContent = [TYPE_LABELS[item.type], item.regionTitle].filter(Boolean).join(" · ");
      row.append(title, meta);
      row.addEventListener("mousedown", (e) => {
        e.preventDefault();
        pick(item);
      });
      el!.appendChild(row);
    });
  };

  const place = (props: SuggestionProps<LinkItem, LinkItem>) => {
    const rect = props.clientRect?.();
    if (!el || !rect) return;
    el.style.left = `${Math.min(rect.left, window.innerWidth - 300)}px`;
    el.style.top = `${rect.bottom + 6}px`;
  };

  const update = (props: SuggestionProps<LinkItem, LinkItem>) => {
    items = props.items;
    index = 0;
    pick = props.command;
    draw();
    place(props);
  };

  return {
    onStart(props: SuggestionProps<LinkItem, LinkItem>) {
      el = document.createElement("div");
      el.className = "wl-popup";
      document.body.appendChild(el);
      update(props);
    },
    onUpdate: update,
    onKeyDown({ event }: SuggestionKeyDownProps) {
      if (event.key === "ArrowDown" && items.length) {
        index = (index + 1) % items.length;
        draw();
        return true;
      }
      if (event.key === "ArrowUp" && items.length) {
        index = (index - 1 + items.length) % items.length;
        draw();
        return true;
      }
      if ((event.key === "Enter" || event.key === "Tab") && items[index]) {
        pick(items[index]);
        return true;
      }
      if (event.key === "Escape") {
        el?.remove();
        el = null;
        return true;
      }
      return false;
    },
    onExit() {
      el?.remove();
      el = null;
    },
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
