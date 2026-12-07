// Układ na telefon: wąskie okno (także w przeglądarce, np. `npm run dev`)
// dostaje dolną nawigację i szczegóły na pełnym ekranie. Próg musi być taki
// sam jak w `@media (max-width: 720px)` w CSS.

const NARROW = "(max-width: 720px)";

const query = typeof window === "undefined" ? null : window.matchMedia(NARROW);

export const layout = $state({ narrow: query?.matches ?? false });

query?.addEventListener("change", (e) => (layout.narrow = e.matches));

// --- Przycisk „wstecz” ---
//
// Systemowy przycisk wstecz na Androidzie cofa historię WebView, a gdy nie ma
// czego cofać, zamyka aplikację. Każdy otwarty widok (szczegóły, moduł, menu)
// dopisuje więc wpis do historii, a cofnięcie go zamyka. Zamknięcie w
// aplikacji (np. przyciskiem) zdejmuje swój wpis, żeby kolejne „wstecz” nie
// trafiało w pustkę.

interface Entry {
  close: () => void;
  done: boolean;
}

const stack: Entry[] = [];
/** Wpisy historii zdjęte przez nas, których `popstate` trzeba pominąć. */
let skip = 0;
/** Nasze wpisy, które są teraz w historii przeglądarki. */
let pushed = 0;

function sync() {
  // Po bieżącym kroku: zamknięcie i otwarcie w jednym kroku (np. inne
  // zadanie) nie rusza historii.
  queueMicrotask(() => {
    const live = stack.filter((e) => !e.done).length;
    while (pushed < live) {
      history.pushState({ titanium: true }, "");
      pushed++;
    }
    if (pushed > live) {
      const extra = pushed - live;
      // Jedno cofnięcie o kilka wpisów to jedno zdarzenie `popstate`.
      skip++;
      pushed = live;
      history.go(-extra);
    }
  });
}

if (typeof window !== "undefined") {
  window.addEventListener("popstate", () => {
    if (skip > 0) {
      skip--;
      return;
    }
    if (pushed > 0) pushed--;
    for (let i = stack.length - 1; i >= 0; i--) {
      const entry = stack[i];
      if (entry.done) continue;
      entry.done = true;
      stack.splice(i, 1);
      entry.close();
      return;
    }
  });
}

/**
 * Rejestruje widok, który „wstecz” ma zamknąć. Zwraca funkcję do wywołania,
 * gdy widok zamknie się sam: pasuje jako wynik `$effect`.
 */
export function onBack(close: () => void): () => void {
  const entry: Entry = { close, done: false };
  stack.push(entry);
  sync();
  return () => {
    if (entry.done) return;
    entry.done = true;
    const i = stack.indexOf(entry);
    if (i >= 0) stack.splice(i, 1);
    sync();
  };
}
