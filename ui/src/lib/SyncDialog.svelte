<script lang="ts">
  // Synchronizacja: parowanie, otwarty vault, pytania i pobieranie vaultów.
  import { backend, isMobile, type VaultSummary } from "./api";
  import Icon from "./Icon.svelte";
  import { onBack } from "./layout.svelte";
  import { settle } from "./saves.svelte";
  import { size } from "./server";
  import { filesWord, syncLabel, type ServerVault, type SyncOverview } from "./sync";
  import { inICloud, joinPath, prettyPath } from "./vaults";
  import { errorText, locale, t } from "./i18n.svelte";

  let {
    vault,
    overview,
    failure,
    conflicts = 0,
    onopen,
    onconflicts,
    onpanel,
    onclose,
  }: {
    vault: VaultSummary | null;
    overview: SyncOverview | null;
    /** Dlaczego synchronizacja nie działa. */
    failure: string | null;
    conflicts?: number;
    onopen: (summary: VaultSummary) => void;
    onconflicts?: () => void;
    onpanel: () => void;
    onclose: () => void;
  } = $props();

  const server = $derived(overview?.server ?? null);
  const status = $derived(overview?.status ?? null);
  const question = $derived(status?.question ?? null);
  const root = $derived(vault?.root ?? "");
  const isAdmin = $derived(server?.me.role === "admin");

  let busy = $state<string | null>(null);
  let error = $state<string | null>(null);
  /** Działanie, które czeka na potwierdzenie. */
  let confirm = $state<"forget" | "unlink" | "reconnect" | null>(null);

  async function run(label: string, fn: () => Promise<void>) {
    if (busy) return;
    busy = label;
    error = null;
    confirm = null;
    try {
      await fn();
    } catch (e) {
      error = errorText(e);
    } finally {
      busy = null;
    }
  }

  // --- Parowanie ---

  let code = $state("");
  let deviceName = $state(isMobile ? t("Mój telefon") : t("Mój komputer"));
  let pairing = $state(false);

  /** Kod z ekranu komputera (okno Serwer → Dodaj urządzenie). */
  const scan = () =>
    run(t("Skanowanie kodu…"), async () => {
      const scanner = await import("@tauri-apps/plugin-barcode-scanner");
      let allowed = await scanner.checkPermissions();
      if (allowed !== "granted") allowed = await scanner.requestPermissions();
      if (allowed !== "granted") throw new Error(t("Bez dostępu do aparatu nie da się zeskanować kodu. Możesz go też wkleić."));
      // Przycisk wstecz Androida zamyka skaner i wyłącza aparat (bez tego
      // chował aplikację w tle z włączoną kamerą).
      let cancelled = false;
      const release = onBack(() => {
        cancelled = true;
        scanner.cancel();
      });
      let found;
      try {
        found = await scanner.scan({ formats: [scanner.Format.QRCode] });
      } catch (e) {
        if (cancelled) return;
        throw e;
      } finally {
        release();
      }
      if (!found.content.startsWith("titanium://")) throw new Error(t("To nie jest kod parowania TitaniumWorkshop."));
      code = found.content;
    });

  const pair = () =>
    run(t("Łączenie z serwerem…"), async () => {
      await backend.sync.pair(code.trim(), deviceName);
      code = "";
      pairing = false;
    });

  // --- Odpowiedzi ---

  function answer(accept: boolean) {
    const id = status?.question_id;
    const at = root;
    if (id === undefined) return;
    run(t("Zapisywanie odpowiedzi…"), async () => {
      await settle();
      await backend.sync.answer(at, id, accept);
    });
  }

  // --- Pobieranie vaultów ---

  let vaults = $state.raw<ServerVault[] | null>(null);
  let downloading = $state(false);
  let picked = $state<string | null>(null);
  let parent = $state<string | null>(null);
  let folder = $state("");
  const target = $derived(parent && folder.trim() ? joinPath(parent, folder) : null);

  function showVaults() {
    downloading = !downloading;
    if (downloading) run(t("Wczytywanie vaultów…"), async () => void (vaults = await backend.sync.vaults()));
  }

  async function pick(v: ServerVault) {
    picked = v.id;
    folder = v.name;
    // Na telefonie vaulty są tylko w prywatnej pamięci aplikacji.
    if (isMobile) parent = await backend.defaultVaultLocation();
  }

  async function chooseParent() {
    const dir = await backend.pickFolder(t("Gdzie pobrać vault?"));
    if (dir) parent = dir;
  }

  const download = () =>
    run(t("Pobieranie vaulta…"), async () => {
      if (!picked || !parent) return;
      const path = await backend.sync.download(picked, parent, folder.trim());
      await settle();
      onopen(await backend.openVault(path));
      onclose();
    });

  const time = (ms: number) => new Date(ms).toLocaleTimeString(locale(), { hour: "2-digit", minute: "2-digit" });
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && onclose()} />

{#snippet paths(list: string[])}
  <ul class="paths">
    {#each list as path (path)}<li>{path}</li>{/each}
  </ul>
{/snippet}

{#snippet confirmRow(text: string, label: string, action: () => void)}
  <div class="confirm">
    <p class="small">{text}</p>
    <div class="row">
      <button class="btn danger" disabled={!!busy} onclick={action}>{label}</button>
      <button class="btn" onclick={() => (confirm = null)}>{t("Anuluj")}</button>
    </div>
  </div>
{/snippet}

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="overlay" onclick={onclose}>
  <!-- svelte-ignore a11y_interactive_supports_focus -->
  <div class="dialog" role="dialog" aria-label={t("Synchronizacja")} onclick={(e) => e.stopPropagation()}>
    <div class="row">
      <span class="title">{t("Synchronizacja")}</span>
      <span class="spacer"></span>
      <button class="icon-btn" onclick={onclose} title={t("Zamknij")}><Icon name="close" size={14} /></button>
    </div>

    {#if failure}
      <p class="warn"><Icon name="warning" size={14} /> {errorText(failure)}</p>
      <p class="small muted">{t("Reszta aplikacji działa normalnie, a zmiany zapisują się w vaulcie.")}</p>
    {/if}
    {#if error}<p class="warn"><Icon name="warning" size={14} /> {error}</p>{/if}
    {#if busy}
      <p class="small muted">
        {busy}
        {#if overview?.download}{t("Pobrano: {files}", { files: filesWord(overview.download.received) })}{/if}
      </p>
    {/if}

    {#if overview}
      {#if vault && server}
        <section class="card">
          <div class="card-header">{t("Vault „{name}”", { name: vault.root.split(/[\\/]/).pop() ?? "" })}</div>
          <div class="body">
            {#if overview.blocked_by}
              <p class="warn">
                <Icon name="warning" size={14} /> {t("Ten folder synchronizuje już {app}. Dwie synchronizacje jednego folderu mogłyby zepsuć pliki, dlatego nie można go tu włączyć.", { app: overview.blocked_by })}
              </p>
            {/if}
            {#if !overview.linked}
              <p class="small muted">
                {t("Ten vault nie jest połączony z serwerem. Najpierw zobaczysz podsumowanie. Bez Twojej zgody nie zmieni się żaden plik.")}
              </p>
              <div class="row">
                <button
                  class="btn primary"
                  disabled={!!busy || !!overview.blocked_by}
                  onclick={() => run(t("Łączenie vaulta…"), () => backend.sync.link(root))}>{t("Połącz ten vault")}</button
                >
              </div>
            {:else}
              <div class="row">
                <strong>{syncLabel({ ...overview, download: null })}</strong>
                {#if status?.synced_ms}<span class="small muted">{t("ostatnio o {time}", { time: time(status.synced_ms) })}</span>{/if}
                {#if status?.phase === "syncing" && status.sent + status.received > 0}
                  <span class="small muted">{t("wysłano {sent}, pobrano {received}", { sent: status.sent, received: status.received })}</span>
                {/if}
              </div>
              {#if status?.message}<p class="small">{errorText(status.message)}</p>{/if}
              {#if status?.phase === "offline"}
                <p class="small muted">{t("Możesz pracować dalej. Zmiany zostaną wysłane po powrocie połączenia.")}</p>
              {/if}

              {#if question}
                <div class="question">
                  {#if question.kind === "join"}
                    <p>
                      <strong>
                        {question.join === "upload"
                          ? t("Wysłać ten vault na serwer?")
                          : question.join === "download"
                            ? t("Pobrać ten vault z serwera?")
                            : t("Połączyć ten vault z wersją na serwerze?")}
                      </strong>
                    </p>
                    <ul class="summary small">
                      <li>{t("Do wysłania: {n}", { n: question.upload })}</li>
                      <li>{t("Do pobrania: {n}", { n: question.download })}</li>
                      <li>{t("Takie same: {n}", { n: question.same })}</li>
                      <li>{t("Różne: {n}", { n: question.different })}</li>
                    </ul>
                    <p class="small muted">
                      {t("Pierwsze połączenie niczego nie usuwa.")}
                      {#if question.different > 0}
                        {t("Różne pliki zostaną połączone, a jeśli to niemożliwe, zachowamy obie wersje jako konflikt.")}
                      {/if}
                    </p>
                    <div class="row">
                      <button class="btn primary" disabled={!!busy} onclick={() => answer(true)}>{t("Zgadzam się")}</button>
                    </div>
                  {:else if question.kind === "history_mismatch"}
                    <p><strong>{t("Serwer ma inną historię niż to urządzenie")}</strong></p>
                    <p class="small muted">
                      {t("Mógł zostać odtworzony z kopii. Połączenie od nowa niczego nie usuwa i zaczyna się od podsumowania. Wcześniej usunięte pliki mogą wrócić.")}
                    </p>
                    <div class="row">
                      <button class="btn primary" disabled={!!busy} onclick={() => answer(true)}>{t("Połącz od nowa")}</button>
                    </div>
                  {:else}
                    {@const here = question.kind === "delete_here"}
                    <p>
                      <strong>
                        {here
                          ? t("Usunąć też tutaj {files}?", { files: filesWord(question.paths.length) })
                          : t("Usunąć też na serwerze {files}?", { files: filesWord(question.paths.length) })}
                      </strong>
                    </p>
                    <p class="small muted">
                      {here
                        ? t("Usunięto je na innym urządzeniu. Po zgodzie trafią do kosza tego vaulta.")
                        : t("Nie ma ich już na tym urządzeniu. Po zgodzie znikną też na innych urządzeniach.")}
                      {t("W ciągu godziny usunięto dużo plików, dlatego pytamy także wtedy, gdy ta lista jest krótka.")}
                    </p>
                    {@render paths(question.paths)}
                    <p class="small muted">
                      {t("Jeśli zachowasz pliki, vault połączy się od nowa i pokaże podsumowanie. Po Twojej zgodzie pliki z tej listy wrócą. Te usunięte wcześniej, jeszcze przed pytaniem, nie wrócą automatycznie.")}
                    </p>
                    <div class="row">
                      <button class="btn primary" disabled={!!busy} onclick={() => answer(false)}>{t("Zachowaj pliki")}</button>
                      <button class="btn danger" disabled={!!busy} onclick={() => answer(true)}>
                        {t("Usuń {files}", { files: filesWord(question.paths.length) })}
                      </button>
                    </div>
                  {/if}
                </div>
              {/if}

              {#if conflicts > 0 && onconflicts}
                <div class="row">
                  <span>{t("Konflikty: {n}", { n: conflicts })}</span>
                  <button class="btn" onclick={onconflicts}>{t("Rozwiąż")}</button>
                </div>
              {/if}
              {#if status && status.problems.length > 0}
                <details open>
                  <summary>{t("Pominięte pliki: {n}", { n: status.problems.length })}</summary>
                  <ul class="paths">
                    {#each status.problems as [path, reason], i (i)}<li>{path}<br /><span class="muted">{errorText(reason)}</span></li>{/each}
                  </ul>
                </details>
              {/if}
              {#if status && status.renamed.length > 0}
                <details>
                  <summary>{t("Zmienione nazwy: {n}", { n: status.renamed.length })}</summary>
                  <p class="small muted">{t("Dwa różne pliki miały tę samą nazwę, więc jeden dostał nową.")}</p>
                  <ul class="paths">
                    {#each status.renamed as [from, to], i (i)}<li>{from}<br />{t("nowa nazwa: {name}", { name: to })}</li>{/each}
                  </ul>
                </details>
              {/if}
              {#if status && status.ambiguous.length > 0}
                <details>
                  <summary>{t("Niejednoznaczne linki: {n}", { n: status.ambiguous.length })}</summary>
                  <p class="small muted">{t("Te pliki mają takie same nazwy, więc link [[...]] może prowadzić do innego z nich.")}</p>
                  {@render paths(status.ambiguous)}
                </details>
              {/if}

              {#if confirm === "reconnect"}
                {@render confirmRow(
                  t("Aplikacja zapomni wspólną historię i pokaże nowe podsumowanie. Niczego to nie usuwa, ale wcześniej usunięte pliki mogą wrócić."),
                  t("Połącz od nowa"),
                  () => run(t("Łączenie od nowa…"), () => backend.sync.reconnect(root)),
                )}
              {:else if confirm === "unlink"}
                {@render confirmRow(
                  t("Pliki zostaną na tym urządzeniu i na serwerze, ale kolejne zmiany nie będą wysyłane ani pobierane."),
                  t("Przestań synchronizować"),
                  () => run(t("Odłączanie vaulta…"), () => backend.sync.unlink(root)),
                )}
              {:else}
                <div class="row">
                  <button class="btn" disabled={!!busy} onclick={() => run(t("Synchronizowanie…"), () => backend.sync.now())}>
                    <Icon name="sync" size={13} /> {t("Synchronizuj teraz")}
                  </button>
                  <button
                    class="btn"
                    class:primary={status?.must_reconnect}
                    disabled={!!busy || !!overview.blocked_by}
                    onclick={() => (confirm = "reconnect")}>{t("Połącz od nowa…")}</button
                  >
                  <button class="btn" disabled={!!busy} onclick={() => (confirm = "unlink")}>{t("Przestań synchronizować…")}</button>
                </div>
              {/if}
            {/if}
          </div>
        </section>
      {/if}

      <section class="card">
        <div class="card-header">{t("Serwer")}</div>
        <div class="body">
          {#if server}
            <p>{server.address}</p>
            <p class="small muted">
              {t("To urządzenie: {name}", { name: server.me.name })} ({isAdmin ? t("administrator") : t("zwykłe urządzenie")})
            </p>
          {:else}
            <p class="small muted">
              {overview.linked
                ? t("Ten vault był połączony, ale urządzenie nie ma już dostępu do serwera. Sparuj je ponownie.")
                : t("Połącz aplikację ze swoim serwerem. Jednorazowy kod utworzysz na serwerze albo na urządzeniu administratora. Działa 10 minut.")}
            </p>
          {/if}

          {#if !server || pairing}
            <form
              class="form"
              onsubmit={(e) => {
                e.preventDefault();
                pair();
              }}
            >
              <label>
                <span class="small muted">{t("Kod parowania")}</span>
                <input class="input" type="password" autocomplete="off" bind:value={code} placeholder="titanium://…" />
              </label>
              {#if isMobile}
                <button type="button" class="btn" disabled={!!busy} onclick={scan}>
                  <Icon name="camera" size={14} /> {t("Zeskanuj kod QR")}
                </button>
              {/if}
              <label>
                <span class="small muted">{t("Nazwa tego urządzenia")}</span>
                <input class="input" bind:value={deviceName} maxlength="60" />
              </label>
              <p class="small faint">
                {t("Po błędzie połączenia możesz użyć tego samego kodu ponownie. Klucz dostępu trafia tylko do systemowego magazynu haseł.")}
              </p>
              <div class="row">
                <button class="btn primary" disabled={!!busy || !code.trim() || !deviceName.trim()}>{t("Połącz z serwerem")}</button>
                {#if server}<button type="button" class="btn" onclick={() => (pairing = false)}>{t("Anuluj")}</button>{/if}
              </div>
            </form>
          {:else if confirm === "forget"}
            {@render confirmRow(
              t("Aplikacja usunie klucz dostępu z tego urządzenia. Pliki zostaną. Na serwerze urządzenie będzie nadal na liście, dopóki nie odłączy go administrator."),
              t("Zapomnij serwer"),
              () => run(t("Usuwanie klucza…"), () => backend.sync.forgetServer()),
            )}
          {:else}
            <div class="row">
              <button class="btn" class:active={downloading} disabled={!!busy} onclick={showVaults}>
                {t("Pobierz vault…")}
              </button>
              <button class="btn" onclick={onpanel}><Icon name="server" size={13} /> {t("Panel serwera…")}</button>
              <button class="btn" disabled={!!busy} onclick={() => (pairing = true)}>{t("Sparuj ponownie…")}</button>
              <button class="btn" disabled={!!busy} onclick={() => (confirm = "forget")}>{t("Zapomnij serwer…")}</button>
            </div>
          {/if}

          {#if server && vaults && downloading}
            <div class="form">
              {#each vaults as v (v.id)}
                <label class="option">
                  <input type="radio" name="vault" checked={picked === v.id} disabled={!!busy} onchange={() => pick(v)} />
                  {v.name} <span class="small muted">{filesWord(v.files)}, {size(v.bytes)}</span>
                </label>
              {:else}
                <p class="small muted">{t("Na serwerze nie ma vaultów dostępnych dla tego urządzenia.")}</p>
              {/each}
              {#if picked}
                <label>
                  <span class="small muted">{t("Nazwa folderu")}</span>
                  <input class="input" bind:value={folder} maxlength="120" disabled={!!busy} />
                </label>
                {#if !isMobile}
                  <div class="row">
                    <button class="btn" disabled={!!busy} onclick={chooseParent}>{t("Wybierz lokalizację…")}</button>
                    {#if target}<code class="small">{prettyPath(target)}</code>{/if}
                  </div>
                {/if}
                {#if parent && inICloud(parent)}
                  <p class="warn"><Icon name="warning" size={14} /> {t("To miejsce synchronizuje iCloud. Wybierz folder poza iCloud.")}</p>
                {/if}
                <p class="small faint">{t("Folder musi być nowy albo pusty. Przerwane pobieranie dokończysz, wybierając ten sam folder.")}</p>
                <div class="row">
                  <button
                    class="btn primary"
                    disabled={!!busy || !target || (!!parent && inICloud(parent))}
                    onclick={download}>{t("Pobierz i otwórz")}</button
                  >
                </div>
              {/if}
            </div>
          {/if}

        </div>
      </section>
    {/if}
  </div>
</div>

<style>
  .overlay {
    position: fixed;
    inset: 0;
    z-index: 85;
    display: flex;
    align-items: center;
    justify-content: center;
    background: rgba(30, 37, 43, 0.28);
  }

  .dialog {
    display: flex;
    flex-direction: column;
    gap: 12px;
    width: 600px;
    max-width: calc(100vw - 32px);
    max-height: calc(100vh - 48px);
    padding: 16px 18px;
    overflow: auto;
    border: 1px solid var(--metal-border);
    border-radius: 10px;
    background: var(--surface);
    box-shadow: 0 18px 48px rgba(20, 30, 40, 0.22), 0 2px 8px rgba(20, 30, 40, 0.1);
  }

  .title {
    font-size: 15px;
    font-weight: 650;
  }

  .row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
  }

  .spacer {
    flex: 1;
  }

  .body,
  .form,
  .question,
  .confirm {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .body {
    padding: 12px 14px;
  }

  .form label:not(.option) {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .option {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .question,
  .confirm {
    padding: 10px 12px;
    border: 1px solid var(--metal-border);
    border-radius: 8px;
    background: var(--metal);
  }

  p,
  ul {
    margin: 0;
  }

  .summary {
    padding-left: 18px;
  }

  .paths {
    max-height: 160px;
    padding: 6px 10px;
    overflow: auto;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--surface);
    font-size: 12px;
    list-style: none;
    overflow-wrap: anywhere;
  }

  .paths li {
    padding: 2px 0;
  }

  summary {
    cursor: pointer;
  }

  details[open] summary {
    margin-bottom: 6px;
  }

  code {
    overflow-wrap: anywhere;
  }

  .active {
    border-color: var(--accent);
  }

  .warn {
    display: flex;
    align-items: flex-start;
    gap: 6px;
    color: var(--danger);
  }

  .icon-btn {
    display: inline-flex;
    padding: 4px;
    border: 1px solid transparent;
    border-radius: 6px;
    background: none;
    color: var(--muted);
  }

  .icon-btn:hover {
    border-color: var(--line-strong);
    color: var(--text);
  }
</style>
