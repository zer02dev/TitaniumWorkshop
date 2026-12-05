// Osadzone pliki (zdjęcia) w składni Obsidiana: ![[ścieżka/do/pliku.jpg]]
// W edytorze: miniatura zdjęcia (klik = podgląd na cały ekran),
// dla innych plików (np. PDF): mały "chip" z nazwą.
import { Node } from "@tiptap/core";
import { iconSvg } from "./icons";
import { PREVIEW, fileName, fileUrl, isImage, openLightbox, smallUrl } from "./files";
import { t } from "./i18n.svelte";

const EMBED_RE = /^!\[\[([^\]|\n]+?)(?:\|([^\]\n]+?))?\]\]/;

export const Embed = Node.create({
  name: "embed",
  group: "inline",
  inline: true,
  atom: true,
  selectable: true,
  draggable: true,

  addAttributes() {
    return {
      target: { default: "", renderHTML: () => ({}) },
      /** Część po "|" (w Obsidianie np. szerokość: ![[x.jpg|300]]). */
      alias: { default: null, renderHTML: () => ({}) },
    };
  },

  parseHTML() {
    return [
      {
        tag: "span[data-embed]",
        getAttrs: (el) => ({
          target: (el as HTMLElement).dataset.embed ?? "",
          alias: (el as HTMLElement).dataset.alias ?? null,
        }),
      },
    ];
  },

  renderHTML({ node }) {
    return ["span", { "data-embed": node.attrs.target, "data-alias": node.attrs.alias ?? undefined }, fileName(node.attrs.target)];
  },

  renderText({ node }) {
    return `![[${node.attrs.target}${node.attrs.alias ? `|${node.attrs.alias}` : ""}]]`;
  },

  markdownTokenName: "embed",
  markdownTokenizer: {
    name: "embed",
    level: "inline",
    start: (src: string) => src.indexOf("![["),
    tokenize(src: string) {
      const m = EMBED_RE.exec(src);
      if (!m) return undefined;
      return { type: "embed", raw: m[0], target: m[1].trim(), alias: m[2]?.trim() ?? null };
    },
  },
  parseMarkdown(token) {
    return { type: "embed", attrs: { target: token.target, alias: token.alias } };
  },
  renderMarkdown(node) {
    const a = node.attrs ?? {};
    return `![[${a.target}${a.alias ? `|${a.alias}` : ""}]]`;
  },

  addNodeView() {
    return ({ node }) => {
      const target: string = node.attrs.target;
      const dom = document.createElement("span");
      dom.contentEditable = "false";

      if (isImage(target)) {
        dom.className = "embed embed-image";
        const img = document.createElement("img");
        img.alt = fileName(target);
        img.title = `${fileName(target)} · ${t("kliknij, żeby powiększyć")}`;
        img.draggable = false;
        img.decoding = "sync";
        const width = Number(node.attrs.alias);
        if (Number.isFinite(width) && width > 0) img.style.width = `${Math.min(width, 2000)}px`;
        dom.appendChild(img);
        smallUrl(target, PREVIEW).then(
          (url) => (img.src = url),
          () => {
            dom.classList.add("missing");
            dom.textContent = t("Brak pliku: {name}", { name: fileName(target) });
          },
        );
        img.addEventListener("click", () => openLightbox(target));
      } else {
        dom.className = "embed embed-file";
        dom.innerHTML = iconSvg("note", 13);
        const label = document.createElement("span");
        label.textContent = fileName(target);
        dom.appendChild(label);
        dom.title = t("Otwórz plik");
        dom.addEventListener("click", async () => {
          try {
            window.open(await fileUrl(target), "_blank");
          } catch {
            dom.classList.add("missing");
          }
        });
      }

      return {
        dom,
        // Atrybuty się nie zmieniają; nowa wartość = nowy widok.
        update: (updated) => updated.type.name === "embed" && updated.attrs.target === target,
      };
    };
  },
});
