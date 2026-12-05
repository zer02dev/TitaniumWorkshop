// Aktualizacje aplikacji z GitHub Releases (wtyczka updater Tauri).
// Pobieramy dopiero po zgodzie użytkownika, a przed instalacją aplikacja
// zapisuje otwarte edytory, bo instalacja kończy program.
import type { Update } from "@tauri-apps/plugin-updater";
import { inTauri } from "./api";
import { errorText } from "./i18n.svelte";

export type UpdateStatus = "idle" | "checking" | "none" | "available" | "downloading" | "installing" | "error";

export const updates = $state({
  status: "idle" as UpdateStatus,
  /** Nowa wersja, gdy jest dostępna. */
  version: null as string | null,
  current: null as string | null,
  notes: null as string | null,
  /** Postęp pobierania 0..1, gdy znany rozmiar. */
  progress: null as number | null,
  error: null as string | null,
  /** Okno zamknięte przyciskiem „Później”; wraca przy następnym uruchomieniu. */
  dismissed: false,
});

let found: Update | null = null;

/** Sprawdza, czy jest nowa wersja. Przy automatycznym sprawdzeniu błędy są ciche. */
export async function checkForUpdate(manual = false): Promise<void> {
  if (!inTauri() || ["checking", "downloading", "installing"].includes(updates.status)) return;
  updates.status = "checking";
  updates.error = null;
  try {
    const { check } = await import("@tauri-apps/plugin-updater");
    const next = await check();
    await found?.close().catch(() => {});
    found = next;
    if (next) {
      updates.status = "available";
      updates.version = next.version;
      updates.current = next.currentVersion;
      updates.notes = next.body?.trim() || null;
      if (manual) updates.dismissed = false;
    } else {
      updates.status = "none";
    }
  } catch (e) {
    // Bez sieci albo bez wydania: przy starcie nie przeszkadzamy.
    updates.status = manual ? "error" : "idle";
    updates.error = manual ? errorText(e) : null;
  }
}

/**
 * Pobiera, instaluje i uruchamia ponownie. `prepare` zapisuje zmiany;
 * gdy zwróci false, nic nie instalujemy i można spróbować ponownie.
 */
export async function installUpdate(prepare: () => Promise<boolean>): Promise<void> {
  if (!found || updates.status === "downloading" || updates.status === "installing") return;
  const update = found;
  updates.error = null;
  updates.status = "downloading";
  updates.progress = null;
  try {
    let total = 0;
    let done = 0;
    await update.download((event) => {
      if (event.event === "Started") total = event.data.contentLength ?? 0;
      else if (event.event === "Progress") {
        done += event.data.chunkLength;
        if (total > 0) updates.progress = Math.min(done / total, 1);
      }
    });
    if (!(await prepare())) {
      updates.status = "available";
      return;
    }
    updates.status = "installing";
    // Na Windowsie instalator sam kończy aplikację w tym miejscu.
    await update.install();
    const { relaunch } = await import("@tauri-apps/plugin-process");
    await relaunch();
  } catch (e) {
    updates.status = "available";
    updates.error = errorText(e);
  }
}
