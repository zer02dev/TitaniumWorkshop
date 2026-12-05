// JSON Canvas (jsoncanvas.org): ten sam format co tablice w Obsidianie.
// Węzły i krawędzie trzymamy "w całości", więc pola, których apka nie zna,
// zostają przy zapisie.

import { escapeHtml, renderMath, replaceMath } from "./math.svelte";
import { t } from "./i18n.svelte";

export type Side = "top" | "right" | "bottom" | "left";

export interface CanvasNode {
  id: string;
  type: "text" | "file" | "link" | "group" | string;
  x: number;
  y: number;
  width: number;
  height: number;
  color?: string;
  text?: string;
  file?: string;
  url?: string;
  label?: string;
  [key: string]: unknown;
}

export interface CanvasEdge {
  id: string;
  fromNode: string;
  toNode: string;
  fromSide?: Side;
  toSide?: Side;
  fromEnd?: "none" | "arrow";
  toEnd?: "none" | "arrow";
  color?: string;
  label?: string;
  [key: string]: unknown;
}

export interface CanvasDoc {
  nodes: CanvasNode[];
  edges: CanvasEdge[];
  [key: string]: unknown;
}

export function parseCanvas(text: string): CanvasDoc {
  const raw = JSON.parse(text || "{}") as Partial<CanvasDoc>;
  return {
    ...raw,
    nodes: Array.isArray(raw.nodes) ? raw.nodes : [],
    edges: Array.isArray(raw.edges) ? raw.edges : [],
  };
}

/** Zapis jak w Obsidianie: wcięcia tabulatorem. */
export function serializeCanvas(doc: CanvasDoc): string {
  return JSON.stringify(doc, null, "\t");
}

/** Kolory JSON Canvas "1"–"6" w stonowanej palecie apki; hex działa wprost. */
export const PRESET_COLORS: { key: string; label: string; value: string }[] = [
  { key: "1", get label() { return t("Czerwony"); }, value: "#b45252" },
  { key: "2", get label() { return t("Pomarańczowy"); }, value: "#c4823a" },
  { key: "3", get label() { return t("Żółty"); }, value: "#c2a43a" },
  { key: "4", get label() { return t("Zielony"); }, value: "#4c8a5f" },
  { key: "5", get label() { return t("Turkusowy"); }, value: "#3f8a93" },
  { key: "6", get label() { return t("Fioletowy"); }, value: "#7a6aa6" },
];

export function colorValue(color: string | undefined): string | null {
  if (!color) return null;
  return PRESET_COLORS.find((c) => c.key === color)?.value ?? (color.startsWith("#") ? color : null);
}

export const newId = () => Math.random().toString(16).slice(2, 10) + Math.random().toString(16).slice(2, 10);

export function anchor(n: CanvasNode, side: Side): { x: number; y: number } {
  switch (side) {
    case "top":
      return { x: n.x + n.width / 2, y: n.y };
    case "bottom":
      return { x: n.x + n.width / 2, y: n.y + n.height };
    case "left":
      return { x: n.x, y: n.y + n.height / 2 };
    case "right":
      return { x: n.x + n.width, y: n.y + n.height / 2 };
  }
}

const NORMAL: Record<Side, { x: number; y: number }> = {
  top: { x: 0, y: -1 },
  bottom: { x: 0, y: 1 },
  left: { x: -1, y: 0 },
  right: { x: 1, y: 0 },
};

/** Strona węzła najbliższa danemu punktowi. */
export function nearestSide(n: CanvasNode, p: { x: number; y: number }): Side {
  const cx = n.x + n.width / 2;
  const cy = n.y + n.height / 2;
  const dx = (p.x - cx) / (n.width / 2 || 1);
  const dy = (p.y - cy) / (n.height / 2 || 1);
  return Math.abs(dx) > Math.abs(dy) ? (dx > 0 ? "right" : "left") : dy > 0 ? "bottom" : "top";
}

/** Krzywa Béziera między dwoma punktami wychodząca prostopadle z boków. */
export function edgePath(
  a: { x: number; y: number },
  aSide: Side,
  b: { x: number; y: number },
  bSide: Side | null,
): string {
  const { c1, c2 } = edgeControls(a, aSide, b, bSide);
  return `M ${a.x} ${a.y} C ${c1.x} ${c1.y}, ${c2.x} ${c2.y}, ${b.x} ${b.y}`;
}

/** Środek strzałki, na samej linii: miejsce podpisu. */
export function edgeMiddle(a: { x: number; y: number }, aSide: Side, b: { x: number; y: number }, bSide: Side) {
  const { c1, c2 } = edgeControls(a, aSide, b, bSide);
  return { x: (a.x + 3 * c1.x + 3 * c2.x + b.x) / 8, y: (a.y + 3 * c1.y + 3 * c2.y + b.y) / 8 };
}

function edgeControls(a: { x: number; y: number }, aSide: Side, b: { x: number; y: number }, bSide: Side | null) {
  const dist = Math.hypot(b.x - a.x, b.y - a.y);
  const k = Math.max(40, Math.min(dist / 2, 160));
  const c1 = { x: a.x + NORMAL[aSide].x * k, y: a.y + NORMAL[aSide].y * k };
  const c2 = bSide ? { x: b.x + NORMAL[bSide].x * k, y: b.y + NORMAL[bSide].y * k } : b;
  return { c1, c2 };
}

/** Strony połączenia (z pliku albo dobrane po położeniu węzłów). */
export function edgeSides(e: CanvasEdge, from: CanvasNode, to: CanvasNode): { fromSide: Side; toSide: Side } {
  const fromC = { x: from.x + from.width / 2, y: from.y + from.height / 2 };
  const toC = { x: to.x + to.width / 2, y: to.y + to.height / 2 };
  return {
    fromSide: e.fromSide ?? nearestSide(from, toC),
    toSide: e.toSide ?? nearestSide(to, fromC),
  };
}

export function isImagePath(path: string | undefined): boolean {
  return !!path && /\.(png|jpe?g|gif|webp|avif|svg|heic)$/i.test(path);
}

/** Bardzo prosty podgląd Markdowna w kartach: nagłówki, pogrubienie, listy, wzory. */
export function renderCardText(text: string): string {
  // Wzory mogą mieć kilka wierszy, więc na czas formatowania zastępują je znaczniki.
  const formulas: string[] = [];
  const marked = replaceMath(text.replace(/[\uE000\uE001]/g, ""), ({ latex, display }) => {
    formulas.push(renderMath(latex, display));
    return `\uE000${formulas.length - 1}\uE001`;
  });
  return marked
    .split("\n")
    .map((line) => {
      let l = escapeHtml(line)
        .replace(/\*\*(.+?)\*\*/g, "<strong>$1</strong>")
        .replace(/\[\[([^\]|]+)\|([^\]]+)\]\]/g, '<span class="cl">$2</span>')
        .replace(/\[\[([^\]]+)\]\]/g, '<span class="cl">$1</span>');
      if (/^#{1,3}\s/.test(line)) return `<div class="ch">${l.replace(/^#{1,3}\s/, "")}</div>`;
      if (/^\s*[-*]\s/.test(line)) return `<div class="li">${l.replace(/^\s*[-*]\s/, "")}</div>`;
      return l ? `<div>${l}</div>` : "<div>&nbsp;</div>";
    })
    .join("")
    .replace(/\uE000(\d+)\uE001/g, (_, i) => formulas[Number(i)]);
}
