// Podgląd DOCX. Biblioteka wczytuje się dopiero przy pierwszym dokumencie.

const TAGS = new Set(
  "P H1 H2 H3 H4 H5 H6 UL OL LI TABLE THEAD TBODY TR TD TH STRONG EM B I U S SUP SUB BR BLOCKQUOTE PRE A IMG".split(" "),
);
/** Tych elementów nie pokazujemy w ogóle, nawet jako tekst. */
const DROPPED = new Set("SCRIPT STYLE TEMPLATE IFRAME OBJECT EMBED NOSCRIPT SVG MATH".split(" "));
const IMAGE = /^data:image\/(png|jpeg|gif|webp|bmp);base64,/i;

/** Przepisuje tylko znane elementy, bez atrybutów (więc też bez działających linków). */
export function safeHtml(html: string): string {
  const source = new DOMParser().parseFromString(html, "text/html");
  const out = document.implementation.createHTMLDocument("");
  const copy = (from: Node, to: Node) => {
    for (const node of from.childNodes) {
      if (node.nodeType === Node.TEXT_NODE) {
        to.appendChild(out.createTextNode(node.textContent ?? ""));
      } else if (node instanceof Element || node.nodeType === Node.ELEMENT_NODE) {
        const el = node as Element;
        const tag = el.tagName.toUpperCase();
        if (DROPPED.has(tag)) continue;
        if (!TAGS.has(tag)) {
          copy(el, to);
          continue;
        }
        const next = out.createElement(tag === "A" ? "span" : tag);
        if (tag === "IMG") {
          const src = el.getAttribute("src") ?? "";
          if (!IMAGE.test(src)) continue;
          next.setAttribute("src", src);
          next.setAttribute("alt", el.getAttribute("alt") ?? "");
        }
        for (const span of tag === "TD" || tag === "TH" ? ["colspan", "rowspan"] : []) {
          const n = Number(el.getAttribute(span));
          if (Number.isInteger(n) && n > 1 && n <= 100) next.setAttribute(span, String(n));
        }
        copy(el, next);
        to.appendChild(next);
      }
    }
  };
  copy(source.body, out.body);
  return out.body.innerHTML;
}

export async function docxToHtml(file: Blob): Promise<string> {
  const { default: mammoth } = await import("mammoth/mammoth.browser.min.js");
  const { value } = await mammoth.convertToHtml({ arrayBuffer: await file.arrayBuffer() });
  return safeHtml(value);
}
