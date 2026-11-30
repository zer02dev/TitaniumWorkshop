// Wzory LaTeX: rozpoznawanie składni (jak w Obsidianie) i wyświetlanie przez KaTeX.
//
// W tekście:         $P = M \cdot \omega$
// W osobnym wierszu: $$P = M \cdot \omega$$ (także w kilku wierszach)
import type { KatexOptions } from "katex";

type Render = (latex: string, options: KatexOptions) => string;

/** Dłuższy tekst pokazujemy bez formatowania, żeby nie zawiesić okna. */
const MAX_LENGTH = 10_000;

// KaTeX wczytuje się przy pierwszym wzorze, więc nie spowalnia startu aplikacji.
let katex = $state.raw<Render | null>(null);
let loading: Promise<void> | null = null;

export function loadMath(): Promise<void> {
  loading ??= Promise.all([import("katex"), import("katex/dist/katex.min.css")]).then(([module]) => {
    katex = module.default.renderToString;
  });
  return loading;
}

export const escapeHtml = (s: string) =>
  s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;").replace(/"/g, "&quot;");

/** Bezpieczny HTML wzoru. Błędny wzór i wzór sprzed wczytania KaTeX to zwykły tekst. */
export function renderMath(latex: string, display: boolean): string {
  const source = escapeHtml(latex.trim());
  if (!katex) {
    loadMath().catch(() => {});
    return `<span class="math-source">${source}</span>`;
  }
  if (latex.length > MAX_LENGTH) return `<span class="math-source">${source}</span>`;
  try {
    return katex(latex, {
      displayMode: display,
      throwOnError: true,
      // Bez linków, obrazków i własnego HTML we wzorach.
      trust: false,
      // Polskie litery we wzorze to nie błąd.
      strict: "ignore",
      maxSize: 50,
      maxExpand: 500,
    });
  } catch (e) {
    const message = e instanceof Error ? e.message : String(e);
    return `<span class="math-error" title="${escapeHtml(message)}">${source}</span>`;
  }
}

const DISPLAY = String.raw`\$\$((?:\\[\s\S]|[^\\$])+)\$\$`;
// Bez spacji przy znakach $ i bez cyfry po wzorze, więc "5 $ i 10 $" to zwykły tekst.
const INLINE = String.raw`\$((?:\\[^\n]|[^\\$\s])(?:\\[^\n]|[^\\$\n])*)\$(?!\d)`;
const DISPLAY_RE = new RegExp(`^${DISPLAY}`);
const INLINE_RE = new RegExp(`^${INLINE}`);
const BLOCK_RE = /^ {0,3}\$\$((?:\\[\s\S]|\$(?!\$)|[^\\$])+)\$\$[ \t]*(?:\n+|$)/;

export interface MathMatch {
  raw: string;
  latex: string;
  display: boolean;
}

/** Wzór na początku tekstu. */
export function matchMath(src: string): MathMatch | null {
  const block = DISPLAY_RE.exec(src);
  if (block?.[1].trim()) return { raw: block[0], latex: block[1], display: true };
  const inline = INLINE_RE.exec(src);
  if (inline && !/\s$/.test(inline[1])) return { raw: inline[0], latex: inline[1], display: false };
  return null;
}

/** Wzór w osobnym wierszu lub wierszach, na początku tekstu. */
export function matchMathBlock(src: string): MathMatch | null {
  const m = BLOCK_RE.exec(src);
  return m?.[1].trim() ? { raw: m[0], latex: m[1], display: true } : null;
}

/** Zamienia wzory w tekście. `\$` to zwykły znak dolara. */
export function replaceMath(text: string, replace: (math: MathMatch) => string): string {
  let out = "";
  for (let i = 0; i < text.length; ) {
    const math = text[i] === "$" ? matchMath(text.slice(i)) : null;
    if (math) {
      out += replace(math);
      i += math.raw.length;
    } else {
      const step = text[i] === "\\" || text.startsWith("$$", i) ? 2 : 1;
      out += text.slice(i, i + step);
      i += step;
    }
  }
  return out;
}

export function hasMath(text: string): boolean {
  let found = false;
  replaceMath(text, (m) => {
    found = true;
    return m.raw;
  });
  return found;
}

/**
 * Starsze wersje aplikacji traktowały wzory jak zwykły tekst i przy zapisie
 * zmieniały np. `\frac{a}{b_1}` na `\\frac{a}{b\_1}`. Cofamy to tylko wtedy,
 * gdy zmieniony jest cały wzór. Poprawny LaTeX zostaje bez zmian.
 */
export function repairMath(latex: string): string {
  const changed = /\\\\[A-Za-z]|\\_|&(?:lt|gt|amp);/.test(latex);
  const rest = latex.replace(/\\[\\`*_[\]~]/g, "");
  if (!changed || /[\\`*_[\]]/.test(rest)) return latex;
  return latex
    .replace(/\\([\\`*_[\]~])/g, "$1")
    .replace(/&lt;/g, "<")
    .replace(/&gt;/g, ">")
    .replace(/&amp;/g, "&");
}

/** Wzór wpisany przez użytkownika, w postaci, którą da się zapisać między znakami $. */
export function cleanMath(value: string, block: boolean): string {
  let latex = value.trim();
  // Ktoś mógł wkleić wzór razem ze znacznikami.
  const wrapped = /^(?:\$\$([\s\S]+)\$\$|\\\[([\s\S]+)\\\]|\\\(([\s\S]+)\\\)|\$([^$]+)\$)$/.exec(latex);
  if (wrapped) latex = (wrapped[1] ?? wrapped[2] ?? wrapped[3] ?? wrapped[4]).trim();
  if (block) return latex.replace(/\${2,}/g, "$").replace(/^\$|\$$/g, "");
  latex = latex.replace(/\s*\n\s*/g, " ").replace(/\\[\s\S]|\$/g, (m) => (m === "$" ? "\\$" : m));
  // Ukośnik na końcu "zjadłby" zamykający znak $.
  while (/(?:^|[^\\])(?:\\\\)*\\$/.test(latex)) latex = latex.slice(0, -1).trimEnd();
  return latex;
}

/** Zamienia `\(…\)` i `\[…\]` (np. z ChatGPT) na zapis z `$`. Kod zostaje bez zmian. */
export function normalizeMath(text: string): string {
  return text.replace(
    /(```[\s\S]*?```|`[^`\n]*`)|\\\[([\s\S]+?)\\\]|\\\(([^\n]+?)\\\)/g,
    (all, code?: string, block?: string, inline?: string) => {
      const latex = block ?? inline;
      // `\[tekst\]` w Markdownie to też zwykły nawias.
      if (code || !latex || !/[\\^_=]/.test(latex)) return all;
      return block ? `$$${latex}$$` : `$${latex.trim()}$`;
    },
  );
}
