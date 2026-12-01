// Przybliżanie scrollem i gestami, wspólne dla zdjęć i PDF-ów.
import { flushSync } from "svelte";

interface Options {
  /** Czy przybliża też sam scroll. Inaczej tylko z Cmd albo Ctrl. */
  plainWheel: boolean;
  zoomBy: (factor: number, x: number, y: number) => void;
}

/** Gest dwoma palcami w WebKicie (macOS). Nie ma go w standardowych typach. */
interface GestureEvent extends UIEvent {
  scale: number;
  clientX: number;
  clientY: number;
}

const LINE = 16;

/** Akcja Svelte. Gesty: `gesture*` w WebKicie, a scroll z Ctrl w Chromium. */
export function zoomGestures(node: HTMLElement, options: Options) {
  let { plainWheel, zoomBy } = options;
  let scale = 1;
  let pinching = false;

  function wheel(e: WheelEvent) {
    const modifier = e.ctrlKey || e.metaKey;
    // Scroll w poziomie dalej przesuwa zdjęcie.
    if (!modifier && (!plainWheel || Math.abs(e.deltaX) > Math.abs(e.deltaY))) return;
    e.preventDefault();
    // Ten sam gest może wysłać oba rodzaje zdarzeń.
    if (pinching) return;
    const delta = e.deltaMode === WheelEvent.DOM_DELTA_PIXEL ? e.deltaY : e.deltaY * LINE;
    // Gest wysyła małe wartości, a jeden ruch kółka myszy ok. 100.
    const power = modifier ? Math.max(-30, Math.min(30, delta)) * 0.01 : Math.max(-60, Math.min(60, delta)) * 0.005;
    if (power) zoomBy(Math.exp(-power), e.clientX, e.clientY);
  }

  function gesture(event: Event) {
    event.preventDefault();
    const e = event as GestureEvent;
    if (e.type === "gesturestart") scale = 1;
    pinching = e.type !== "gestureend";
    if (e.type === "gesturechange" && e.scale > 0) {
      zoomBy(e.scale / scale, e.clientX, e.clientY);
      scale = e.scale;
    }
  }

  const gestures = ["gesturestart", "gesturechange", "gestureend"];
  // Domyślnie przeglądarka może nie pozwolić na `preventDefault` przy scrollu.
  node.addEventListener("wheel", wheel, { passive: false });
  for (const type of gestures) node.addEventListener(type, gesture, { passive: false });
  return {
    update(next: Options) {
      ({ plainWheel, zoomBy } = next);
    },
    destroy() {
      node.removeEventListener("wheel", wheel);
      for (const type of gestures) node.removeEventListener(type, gesture);
    },
  };
}

/** Zmienia rozmiar `el` tak, żeby punkt pod kursorem został na swoim miejscu. */
export function keepPoint(box: HTMLElement, el: Element, x: number, y: number, change: () => void) {
  const before = el.getBoundingClientRect();
  const fx = (x - before.left) / before.width;
  const fy = (y - before.top) / before.height;
  flushSync(change);
  const after = el.getBoundingClientRect();
  box.scrollLeft += after.left + fx * after.width - x;
  box.scrollTop += after.top + fy * after.height - y;
}

/** Środek widocznego obszaru (dla przycisków + i −). */
export function middle(box: HTMLElement): [number, number] {
  const r = box.getBoundingClientRect();
  return [r.left + r.width / 2, r.top + r.height / 2];
}
