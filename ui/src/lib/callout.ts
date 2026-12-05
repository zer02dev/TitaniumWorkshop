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
import { t } from "./i18n.svelte";

export interface CalloutKind {
  type: string;
  label: string;
  icon: IconName;
  /** Kolor ramki: grupa kolorystyczna z app.css. */
  tone: "blue" | "green" | "amber" | "red";
}

/** Typy do wyboru w edytorze (kolejność menu). */
export const CALLOUT_KINDS: CalloutKind[] = [
  { type: "warning", get label() { return t("Uwaga"); }, icon: "warning", tone: "amber" },
  { type: "danger", get label() { return t("Niebezpieczeństwo"); }, icon: "danger", tone: "red" },
  { type: "tip", get label() { return t("Wskazówka"); }, icon: "tip", tone: "green" },
  { type: "info", get label() { return t("Info"); }, icon: "info", tone: "blue" },
  { type: "question", get label() { return t("Do sprawdzenia"); }, icon: "question", tone: "amber" },
  { type: "success", get label() { return t("Zrobione"); }, icon: "success", tone: "green" },
  { type: "note", get label() { return t("Notatka"); }, icon: "note", tone: "blue" },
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

  // Widok w edytorze, jak w Obsidianie: nagłówek pokazuje nazwę typu,
  // a jeśli ramka ma tytuł, to tytuł zamiast nazwy typu. Typ zmienia się
  // z małego menu pod ikoną, tytuł dodaje się opcją "+ tytuł".
  addNodeView() {
    return ({ node, getPos, editor }) => {
      let current: PMNode = node;
      let editing = false;
      let menuOpen = false;

      const el = <K extends keyof HTMLElementTagNameMap>(tag: K, cls: string) => {
        const e = document.createElement(tag);
        e.className = cls;
        return e;
      };

      const dom = el("div", "callout");
      const head = el("div", "callout-head");
      head.contentEditable = "false";

      // Przycisk typu: ikona (+ nazwa typu, gdy brak tytułu) + strzałka.
      const typeBtn = el("button", "callout-typebtn");
      typeBtn.type = "button";
      typeBtn.title = t("Zmień rodzaj ramki");
      const icon = el("span", "callout-icon");
      const typeLabel = el("span", "callout-typelabel");
      const chevron = el("span", "callout-chevron");
      chevron.innerHTML = iconSvg("chevron", 11);
      typeBtn.append(icon, typeLabel, chevron);

      const titleText = el("span", "callout-titletext");
      titleText.title = t("Kliknij, żeby zmienić tytuł");
      const titleInput = el("input", "callout-titleinput");
      titleInput.placeholder = t("Tytuł ramki");
      const addTitle = el("button", "callout-addtitle");
      addTitle.type = "button";
      addTitle.textContent = t("+ tytuł");

      const menu = el("div", "callout-menu");

      const body = el("div", "callout-body");
      head.append(typeBtn, titleText, titleInput, addTitle, menu);
      dom.append(head, body);

      const setAttrs = (attrs: Record<string, unknown>) => {
        const pos = typeof getPos === "function" ? getPos() : undefined;
        if (pos === undefined) return;
        editor.view.dispatch(
          editor.view.state.tr.setNodeMarkup(pos, undefined, { ...current.attrs, ...attrs }),
        );
      };

      const focusBody = () => {
        const pos = typeof getPos === "function" ? getPos() : undefined;
        if (pos !== undefined) editor.chain().focus(pos + 2).run();
      };

      const render = () => {
        const kind = calloutKind(current.attrs.type);
        const title = (current.attrs.title ?? "").trim();
        // Zmieniamy atrybuty ramki tylko, gdy naprawdę się różnią.
        const cls = `callout tone-${kind.tone}`;
        if (dom.className !== cls) dom.className = cls;
        if (dom.dataset.callout !== current.attrs.type) dom.dataset.callout = current.attrs.type;
        icon.innerHTML = iconSvg(kind.icon, 15);
        typeLabel.textContent = kind.label;
        // Z tytułem: tytuł zastępuje nazwę typu (typ widać po kolorze i ikonie).
        typeLabel.hidden = !!title;
        titleText.textContent = title;
        titleText.hidden = !title || editing;
        titleInput.hidden = !editing;
        addTitle.hidden = !!title || editing;
        menu.hidden = !menuOpen;
      };

      // --- Menu typu ---
      const closeMenu = () => {
        menuOpen = false;
        document.removeEventListener("mousedown", onOutside, true);
        window.removeEventListener("scroll", closeMenu, true);
        render();
      };
      const onOutside = (e: MouseEvent) => {
        if (!head.contains(e.target as globalThis.Node)) closeMenu();
      };
      const openMenu = () => {
        const kinds = CALLOUT_KINDS.some((k) => k.type === current.attrs.type)
          ? CALLOUT_KINDS
          : [{ ...calloutKind(current.attrs.type), type: current.attrs.type }, ...CALLOUT_KINDS];
        menu.replaceChildren(
          ...kinds.map((k) => {
            const item = el("button", `callout-menuitem tone-${k.tone}`);
            item.type = "button";
            if (k.type === current.attrs.type) item.classList.add("active");
            const ic = el("span", "callout-icon");
            ic.innerHTML = iconSvg(k.icon, 14);
            const label = el("span", "");
            label.textContent = k.label;
            item.append(ic, label);
            item.addEventListener("click", () => {
              closeMenu();
              if (k.type !== current.attrs.type) setAttrs({ type: k.type });
              focusBody();
            });
            return item;
          }),
        );
        menuOpen = true;
        document.addEventListener("mousedown", onOutside, true);
        window.addEventListener("scroll", closeMenu, true);
        render();
        // Menu przypięte do okna, żeby nie ucinała go krawędź edytora.
        const r = typeBtn.getBoundingClientRect();
        const h = menu.offsetHeight;
        const below = r.bottom + 4 + h <= window.innerHeight;
        menu.style.left = `${r.left}px`;
        menu.style.top = `${below ? r.bottom + 4 : Math.max(8, r.top - 4 - h)}px`;
      };
      typeBtn.addEventListener("click", () => (menuOpen ? closeMenu() : openMenu()));

      // --- Tytuł ---
      const startEditing = () => {
        editing = true;
        titleInput.value = current.attrs.title ?? "";
        render();
        titleInput.focus();
        titleInput.select();
      };
      const finishEditing = (save: boolean) => {
        if (!editing) return;
        editing = false;
        const value = titleInput.value.trim();
        if (save && value !== (current.attrs.title ?? "")) setAttrs({ title: value });
        render();
      };
      addTitle.addEventListener("click", startEditing);
      titleText.addEventListener("click", startEditing);
      titleInput.addEventListener("blur", () => finishEditing(true));
      titleInput.addEventListener("keydown", (e) => {
        if (e.key === "Enter") {
          e.preventDefault();
          finishEditing(true);
          focusBody();
        } else if (e.key === "Escape") {
          e.preventDefault();
          finishEditing(false);
          focusBody();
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
        destroy() {
          document.removeEventListener("mousedown", onOutside, true);
          window.removeEventListener("scroll", closeMenu, true);
        },
        // Zdarzenia w nagłówku obsługujemy sami (menu, tytuł).
        stopEvent: (event) => head.contains(event.target as globalThis.Node),
        // Zmiany w nagłówku i w atrybutach samej ramki robimy my, nie użytkownik:
        // ProseMirror ma ich nie traktować jak edycji (inaczej przerysuje ramkę).
        ignoreMutation: (mutation) =>
          mutation.type !== "selection" &&
          (head.contains(mutation.target) || (mutation.type === "attributes" && mutation.target === dom)),
      };
    };
  },
});
