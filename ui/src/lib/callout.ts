// Ramki (callouty) zgodne z Obsidianem.
//
// W pliku:
//   > [!warning] Uwaga przy montażu
//   > Sprawdzić luz na wałku.
//
// W edytorze: ramka z kolorowym paskiem, piktogramem, wyborem typu i tytułem.
// Nieznane typy (np. [!todo]) są zachowywane bez zmian.
import { Node } from "@tiptap/core";
import type { Node as PMNode } from "@tiptap/pm/model";
import { iconSvg, type IconName } from "./icons";

export interface CalloutKind {
  type: string;
  label: string;
  icon: IconName;
  /** Kolor ramki: grupa kolorystyczna z app.css. */
  tone: "blue" | "green" | "amber" | "red";
}

/** Typy do wyboru w edytorze (kolejność menu). */
export const CALLOUT_KINDS: CalloutKind[] = [
  { type: "warning", label: "Uwaga", icon: "warning", tone: "amber" },
  { type: "danger", label: "Niebezpieczeństwo", icon: "danger", tone: "red" },
  { type: "tip", label: "Wskazówka", icon: "tip", tone: "green" },
  { type: "info", label: "Info", icon: "info", tone: "blue" },
  { type: "question", label: "Do sprawdzenia", icon: "question", tone: "amber" },
  { type: "success", label: "Zrobione", icon: "success", tone: "green" },
  { type: "note", label: "Notatka", icon: "note", tone: "blue" },
];

/** Aliasy z Obsidiana: rysujemy je jak typ bazowy, ale zapisujemy oryginał. */
const ALIASES: Record<string, string> = {
  caution: "warning",
  attention: "warning",
  error: "danger",
  bug: "danger",
  failure: "danger",
  fail: "danger",
  missing: "danger",
  hint: "tip",
  important: "tip",
  check: "success",
  done: "success",
  help: "question",
  faq: "question",
  todo: "info",
  abstract: "note",
  summary: "note",
  tldr: "note",
  example: "note",
  quote: "note",
  cite: "note",
};

export function calloutKind(type: string): CalloutKind {
  const t = type.toLowerCase();
  const base = ALIASES[t] ?? t;
  return (
    CALLOUT_KINDS.find((k) => k.type === base) ?? {
      type: t,
      label: type,
      icon: "note",
      tone: "blue",
    }
  );
}

const HEAD_RE = /^ {0,3}>[ \t]?\[!([\w-]+)\]([+-]?)[ \t]*(.*)$/;

declare module "@tiptap/core" {
  interface Commands<ReturnType> {
    callout: {
      /** Wstawia ramkę albo zdejmuje ją, gdy kursor jest już w ramce. */
      toggleCallout: (type?: string) => ReturnType;
    };
  }
}

export const Callout = Node.create({
  name: "callout",
  group: "block",
  content: "block+",
  defining: true,

  addAttributes() {
    return {
      type: { default: "warning" },
      title: { default: "" },
      /** "+" lub "-" (zwijanie w Obsidianie) albo "". */
      fold: { default: "" },
    };
  },

  parseHTML() {
    return [
      {
        tag: "div[data-callout]",
        contentElement: ".callout-body",
        getAttrs: (el) => ({
          type: (el as HTMLElement).dataset.callout ?? "note",
          title: (el as HTMLElement).dataset.title ?? "",
          fold: (el as HTMLElement).dataset.fold ?? "",
        }),
      },
    ];
  },

  renderHTML({ node }) {
    return [
      "div",
      {
        "data-callout": node.attrs.type,
        "data-title": node.attrs.title,
        "data-fold": node.attrs.fold,
        class: `callout tone-${calloutKind(node.attrs.type).tone}`,
      },
      ["div", { class: "callout-body" }, 0],
    ];
  },

  // --- Markdown ---
  markdownTokenName: "callout",
  markdownTokenizer: {
    name: "callout",
    level: "block",
    start: (src: string) => {
      const m = /^ {0,3}>[ \t]?\[!/m.exec(src);
      return m ? m.index : -1;
    },
    tokenize(src, _tokens, lexer) {
      const lines = src.split("\n");
      const head = HEAD_RE.exec(lines[0] ?? "");
      if (!head) return undefined;
      let count = 1;
      while (count < lines.length && /^ {0,3}>/.test(lines[count])) count++;
      const raw = lines.slice(0, count).join("\n") + (count < lines.length ? "\n" : "");
      const inner = lines
        .slice(1, count)
        .map((l) => l.replace(/^ {0,3}>[ \t]?/, ""))
        .join("\n");
      return {
        type: "callout",
        raw,
        calloutType: head[1],
        fold: head[2],
        title: head[3].trim(),
        tokens: inner.trim() ? lexer.blockTokens(inner) : [],
      };
    },
  },
  parseMarkdown(token, helpers) {
    const children = helpers.parseChildren(token.tokens ?? []);
    return {
      type: "callout",
      attrs: { type: token.calloutType, title: token.title, fold: token.fold },
      content: children.length > 0 ? children : [{ type: "paragraph" }],
    };
  },
  renderMarkdown(node, h) {
    const a = node.attrs ?? {};
    const head = `> [!${a.type}]${a.fold ?? ""}${a.title ? ` ${a.title}` : ""}`;
    const body = (node.content ?? [])
      .map((child, i) => {
        const text = h.renderChild?.(child, i) ?? h.renderChildren([child]);
        return text
          .split("\n")
          .map((line) => (line.trim() === "" ? ">" : `> ${line}`))
          .join("\n");
      })
      // Pusty akapit = pusta ramka: nie zapisujemy pustych linii.
      .filter((block) => block.replace(/[>\s]/g, "") !== "")
      .join("\n>\n");
    return body ? `${head}\n${body}` : head;
  },

  addCommands() {
    return {
      toggleCallout:
        (type = "warning") =>
        ({ commands, editor }) =>
          editor.isActive("callout") ? commands.lift("callout") : commands.wrapIn("callout", { type }),
    };
  },

  // Widok w edytorze: nagłówek (typ + tytuł) poza treścią edytowaną przez ProseMirror.
  addNodeView() {
    return ({ node, getPos, editor }) => {
      let current: PMNode = node;

      const dom = document.createElement("div");
      const head = document.createElement("div");
      head.className = "callout-head";
      head.contentEditable = "false";

      const icon = document.createElement("span");
      icon.className = "callout-icon";

      const select = document.createElement("select");
      select.className = "callout-type";
      select.title = "Rodzaj ramki";

      const title = document.createElement("input");
      title.className = "callout-title";
      title.placeholder = "Tytuł (opcjonalnie)";

      const body = document.createElement("div");
      body.className = "callout-body";

      head.append(icon, select, title);
      dom.append(head, body);

      const setAttrs = (attrs: Record<string, unknown>) => {
        const pos = typeof getPos === "function" ? getPos() : undefined;
        if (pos === undefined) return;
        editor.view.dispatch(
          editor.view.state.tr.setNodeMarkup(pos, undefined, { ...current.attrs, ...attrs }),
        );
      };

      const render = () => {
        const kind = calloutKind(current.attrs.type);
        dom.className = `callout tone-${kind.tone}`;
        dom.dataset.callout = current.attrs.type;
        icon.innerHTML = iconSvg(kind.icon, 15);
        // Lista typów + ewentualny nieznany typ z pliku (żeby go nie zgubić).
        const options = CALLOUT_KINDS.some((k) => k.type === current.attrs.type)
          ? CALLOUT_KINDS
          : [{ ...kind, label: `${kind.label} (${current.attrs.type})`, type: current.attrs.type }, ...CALLOUT_KINDS];
        select.replaceChildren(
          ...options.map((k) => {
            const o = document.createElement("option");
            o.value = k.type;
            o.textContent = k.label;
            return o;
          }),
        );
        select.value = current.attrs.type;
        if (document.activeElement !== title) title.value = current.attrs.title ?? "";
      };

      select.addEventListener("change", () => setAttrs({ type: select.value }));
      title.addEventListener("change", () => setAttrs({ title: title.value.trim() }));
      title.addEventListener("keydown", (e) => {
        if (e.key === "Enter") {
          e.preventDefault();
          setAttrs({ title: title.value.trim() });
          const pos = typeof getPos === "function" ? getPos() : undefined;
          if (pos !== undefined) editor.chain().focus(pos + 2).run();
        }
      });

      render();

      return {
        dom,
        contentDOM: body,
        update(updated) {
          if (updated.type.name !== "callout") return false;
          current = updated;
          render();
          return true;
        },
        // Zdarzenia w nagłówku obsługujemy sami (select, input).
        stopEvent: (event) => head.contains(event.target as globalThis.Node),
        ignoreMutation: (mutation) => head.contains(mutation.target),
      };
    };
  },
});
