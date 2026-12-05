// Wzory LaTeX w edytorze. Wzór jest osobnym elementem, więc edytor nie zmienia
// jego treści przy zapisie. Kliknięcie otwiera pole do edycji.
import { Extension, InputRule, Node, type Editor, type JSONContent, type NodeViewRenderer } from "@tiptap/core";
import { NodeSelection } from "@tiptap/pm/state";
import { cleanMath, hasMath, loadMath, matchMath, matchMathBlock, renderMath, repairMath } from "./math.svelte";
import { t } from "./i18n.svelte";

export interface MathOptions {
  /** Otwarcie i zamknięcie pola edycji wzoru. */
  onEditing: (open: boolean) => void;
}

const HINT = {
  get inline() {
    return t("Enter: gotowe · Esc: anuluj");
  },
  get block() {
    return t("⌘/Ctrl+Enter: gotowe · Esc: anuluj");
  },
};

function nodeView(block: boolean, onEditing: MathOptions["onEditing"]): NodeViewRenderer {
  return ({ node, getPos, editor }) => {
    let current = node;
    let close: ((restore: boolean) => void) | null = null;
    let destroyed = false;
    const dom = document.createElement(block ? "div" : "span");
    dom.contentEditable = "false";
    dom.title = t("Kliknij, żeby edytować wzór");

    const draw = () => {
      const latex: string = current.attrs.latex;
      const display = block || current.attrs.display;
      dom.className = `math${display ? " math-display" : ""}${latex.trim() ? "" : " math-empty"}`;
      if (latex.trim()) dom.innerHTML = renderMath(latex, display);
      else dom.textContent = t("Wzór");
    };

    /** Wzór zmienia się w dokumencie od razu, więc zamknięcie aplikacji go nie zgubi. */
    const setLatex = (latex: string) => {
      const pos = getPos();
      if (pos === undefined || latex === current.attrs.latex) return;
      editor.view.dispatch(editor.view.state.tr.setNodeMarkup(pos, undefined, { ...current.attrs, latex }));
    };

    const open = () => {
      if (close || !editor.isEditable) return;
      const original: string = current.attrs.latex;
      const box = document.createElement("div");
      box.className = "math-editor";
      const input = document.createElement("textarea");
      input.value = original.trim();
      input.rows = block ? 4 : 2;
      input.spellcheck = false;
      input.placeholder = "np. P = \\frac{M \\cdot n}{9549}";
      input.setAttribute("aria-label", t("Wzór LaTeX"));
      const hint = document.createElement("span");
      hint.className = "math-hint";
      hint.textContent = block ? HINT.block : HINT.inline;
      box.append(input, hint);
      document.body.appendChild(box);

      const position = () => {
        const r = dom.getBoundingClientRect();
        const below = r.bottom + 6 + box.offsetHeight <= window.innerHeight;
        box.style.left = `${Math.max(8, Math.min(r.left, window.innerWidth - box.offsetWidth - 8))}px`;
        box.style.top = `${below ? r.bottom + 6 : Math.max(8, r.top - 6 - box.offsetHeight)}px`;
      };

      close = (restore) => {
        close = null;
        box.remove();
        window.removeEventListener("resize", position);
        if (!destroyed) {
          if (restore) setLatex(original);
          const pos = getPos();
          // Pusty wzór nie ma czego zapisać, więc go usuwamy.
          if (pos !== undefined && !current.attrs.latex.trim()) {
            editor.view.dispatch(editor.view.state.tr.delete(pos, pos + current.nodeSize));
          }
        }
        onEditing(false);
      };
      const finish = (restore: boolean) => {
        const pos = getPos();
        close?.(restore);
        if (pos !== undefined && !destroyed) editor.commands.focus(pos + 1);
        else editor.commands.focus();
      };

      input.addEventListener("input", () => {
        const latex = cleanMath(input.value, block);
        setLatex(block && latex ? `\n${latex}\n` : latex);
        position();
      });
      input.addEventListener("blur", () => close?.(false));
      input.addEventListener("keydown", (e) => {
        e.stopPropagation();
        if (e.isComposing) return;
        if (e.key === "Escape" || (e.key === "Enter" && (!block || e.metaKey || e.ctrlKey))) {
          e.preventDefault();
          finish(e.key === "Escape");
        }
      });
      window.addEventListener("resize", position);
      onEditing(true);
      position();
      input.focus();
      input.select();
    };

    dom.addEventListener("click", open);
    draw();
    loadMath().then(() => !destroyed && draw(), () => {});

    return {
      dom,
      update(updated) {
        if (updated.type !== current.type) return false;
        const changed = updated.attrs.latex !== current.attrs.latex || updated.attrs.display !== current.attrs.display;
        current = updated;
        if (changed) draw();
        return true;
      },
      destroy() {
        destroyed = true;
        close?.(false);
      },
      ignoreMutation: () => true,
    };
  };
}

/** Wstawia pusty wzór i od razu otwiera pole edycji. */
export function insertMath(editor: Editor) {
  const { $from, empty } = editor.state.selection;
  const block =
    empty && $from.parent.type.name === "paragraph" && $from.parent.content.size === 0 && !editor.isActive("table");
  const { schema, tr } = editor.state;
  const node = schema.nodes[block ? "mathBlock" : "mathInline"].create();
  // Nowy akapit pod wzorem, żeby było gdzie pisać dalej.
  if (block) tr.replaceWith($from.before(), $from.after(), [node, schema.nodes.paragraph.create()]);
  else tr.replaceSelectionWith(node, false);
  editor.view.dispatch(tr);
  openAt(editor, block ? $from.before() : $from.pos);
}

function openAt(editor: Editor, pos: number) {
  const dom = editor.view.nodeDOM(pos);
  if (dom instanceof HTMLElement && dom.classList.contains("math")) dom.click();
}

export const MathInline = Node.create<MathOptions>({
  name: "mathInline",
  group: "inline",
  inline: true,
  atom: true,
  selectable: true,

  addOptions() {
    return { onEditing: () => {} };
  },

  addAttributes() {
    return {
      latex: { default: "", renderHTML: () => ({}) },
      /** Wzór w `$$…$$` wpisany w środku akapitu. */
      display: { default: false, renderHTML: () => ({}) },
    };
  },

  parseHTML() {
    return [
      {
        tag: "span[data-math]",
        getAttrs: (el) => ({
          latex: (el as HTMLElement).dataset.math ?? "",
          display: (el as HTMLElement).dataset.display === "true",
        }),
      },
    ];
  },

  renderHTML({ node }) {
    return ["span", { "data-math": node.attrs.latex, "data-display": String(node.attrs.display) }, node.attrs.latex];
  },

  renderText({ node }) {
    return node.attrs.display ? `$$${node.attrs.latex}$$` : `$${node.attrs.latex}$`;
  },

  markdownTokenName: "mathInline",
  markdownTokenizer: {
    name: "mathInline",
    level: "inline",
    start: (src: string) => src.indexOf("$"),
    tokenize(src: string) {
      const m = matchMath(src);
      return m ? { type: "mathInline", ...m } : undefined;
    },
  },
  parseMarkdown(token) {
    return { type: "mathInline", attrs: { latex: repairMath(token.latex), display: token.display } };
  },
  renderMarkdown(node) {
    const { latex = "", display } = node.attrs ?? {};
    if (!latex.trim()) return "";
    return display ? `$$${latex}$$` : `$${latex}$`;
  },

  addInputRules() {
    const type = this.type;
    return [
      new InputRule({
        // Bez litery lub cyfry przed $, żeby nie zamieniać cen, np. 100$/200$.
        find: /(?:^|[^$\\\p{L}\p{N}])(\$([^\s$](?:[^$]*[^\s$\\])?)\$)$/u,
        handler: ({ state, range, match }) => {
          const start = range.from + match[0].length - match[1].length;
          state.tr.replaceWith(start, range.to, type.create({ latex: match[2] }));
        },
      }),
      new InputRule({
        find: /\$\$([^$]*[^\s$\\][^$]*)\$\$$/,
        handler: ({ state, range, match }) => {
          state.tr.replaceWith(range.from, range.to, type.create({ latex: match[1], display: true }));
        },
      }),
    ];
  },

  addNodeView() {
    return nodeView(false, this.options.onEditing);
  },
});

export const MathBlock = Node.create<MathOptions>({
  name: "mathBlock",
  group: "block",
  atom: true,
  selectable: true,

  addOptions() {
    return { onEditing: () => {} };
  },

  addAttributes() {
    return { latex: { default: "", renderHTML: () => ({}) } };
  },

  parseHTML() {
    return [{ tag: "div[data-math]", getAttrs: (el) => ({ latex: (el as HTMLElement).dataset.math ?? "" }) }];
  },

  renderHTML({ node }) {
    return ["div", { "data-math": node.attrs.latex }, node.attrs.latex];
  },

  renderText({ node }) {
    return `$$${node.attrs.latex}$$`;
  },

  markdownTokenName: "mathBlock",
  markdownTokenizer: {
    name: "mathBlock",
    level: "block",
    start: (src: string) => /^ {0,3}\$\$/m.exec(src)?.index ?? -1,
    tokenize(src: string) {
      const m = matchMathBlock(src);
      return m ? { type: "mathBlock", ...m } : undefined;
    },
  },
  parseMarkdown(token) {
    return { type: "mathBlock", attrs: { latex: repairMath(token.latex) } };
  },
  renderMarkdown(node) {
    const latex: string = node.attrs?.latex ?? "";
    return latex.trim() ? `$$${latex}$$` : "";
  },

  addNodeView() {
    return nodeView(true, this.options.onEditing);
  },
});

/** Enter na zaznaczonym wzorze otwiera pole edycji. */
export const MathKeys = Extension.create({
  name: "mathKeys",
  priority: 1000,
  addKeyboardShortcuts() {
    return {
      Enter: ({ editor }) => {
        const { selection } = editor.state;
        if (!(selection instanceof NodeSelection) || !selection.node.type.name.startsWith("math")) return false;
        openAt(editor, selection.from);
        return true;
      },
    };
  },
});

/** Zastępuje `\$` do czasu, aż edytor skończy dodawać własne ukośniki. */
const DOLLAR = "\uE000";
export const restoreDollars = (markdown: string) => markdown.replaceAll(DOLLAR, "\\$");

/**
 * Przygotowuje dokument do zapisu. Zwykły tekst w rodzaju "$5$" dostaje `\$`,
 * żeby po ponownym otwarciu nie stał się wzorem. Komórka tabeli mieści jeden
 * wiersz, więc wzory w tabelach też zapisujemy w jednym wierszu.
 */
export function prepareMath(node: JSONContent, inCell = false): JSONContent {
  if (node.type === "codeBlock") return node;
  if (node.type === "text") {
    const code = node.marks?.some((m) => m.type === "code");
    return !code && node.text && hasMath(node.text) ? { ...node, text: node.text.replaceAll("$", DOLLAR) } : node;
  }
  if (inCell && (node.type === "mathInline" || node.type === "mathBlock")) {
    const latex = String(node.attrs?.latex ?? "").replace(/\s*\n\s*/g, " ").trim();
    if (node.type === "mathInline") return { ...node, attrs: { ...node.attrs, latex } };
    return { type: "paragraph", content: [{ type: "mathInline", attrs: { latex, display: true } }] };
  }
  if (!node.content) return node;
  const cell = inCell || node.type === "tableCell" || node.type === "tableHeader";
  return { ...node, content: node.content.map((child) => prepareMath(child, cell)) };
}
