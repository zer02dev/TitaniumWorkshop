<script lang="ts">
  // Okno ustawień (⌘,): zakładki po lewej, treść po prawej.
  // Ustawienia vaulta zapisują się od razu do .titanium/vault.toml.
  import { onMount } from "svelte";
  import { backend, type AppInfo, type McpAccess, type McpInfo, type ObjectType, type SettingsPatch, type TrashInfo, type VaultSummary } from "./api";
  import Icon from "./Icon.svelte";
  import type { IconName } from "./icons";
  import {
    CURRENCIES,
    DEFAULT_REGIONS,
    TEXT_SIZES,
    applyVaultSettings,
    formatAmount,
    settings,
    type TextSize,
  } from "./settings.svelte";
  import { plural } from "./text";
  import { inICloud, prettyPath } from "./vaults";

  let {
    vault,
    modules,
    onclose,
    ontextsize,
  }: {
    vault: VaultSummary;
    modules: { key: ObjectType; label: string; icon: IconName }[];
    onclose: () => void;
    ontextsize: (size: TextSize) => void;
  } = $props();

  type Tab = "vault" | "modules" | "budget" | "look" | "ai" | "about";
  const TABS: { key: Tab; label: string; icon: IconName }[] = [
    { key: "vault", label: "Vault", icon: "folder" },
    { key: "modules", label: "Moduły", icon: "panel" },
    { key: "budget", label: "Budżet", icon: "expense" },
    { key: "look", label: "Wygląd", icon: "text" },
    { key: "ai", label: "AI (MCP)", icon: "sparkle" },
    { key: "about", label: "O aplikacji", icon: "info" },
  ];

  const MODULE_HINTS: Partial<Record<ObjectType, string>> = {
    task: "Tablica i lista zadań",
    note: "Notatki z formatowaniem i linkami",
    plan: "Pomysły, warianty, decyzje",
    part: "Lista części z cenami i statusem",
    log: "Dziennik dni pracy",
    spec: "Momenty, płyny, wymiary, kody",
    expense: "Wydatki i limity budżetu",
    canvas: "Tablice z kartami i połączeniami",
  };

  let tab = $state<Tab>("vault");
  let error = $state<string | null>(null);
  let saving = $state(false);
  let trash = $state<TrashInfo | null>(null);
  let confirmEmpty = $state(false);
  let agentsCurrent = $state<boolean | null>(null);
  let agentsDone = $state(false);
  let mcpError = $state<string | null>(null);
  let info = $state<AppInfo | null>(null);
  let mcp = $state<McpInfo | null>(null);
  let copied = $state<"json" | "claude" | null>(null);
  let newRegion = $state("");
  let customCurrency = $state("");

  const isMac = navigator.platform.toLowerCase().includes("mac") || navigator.userAgent.includes("Mac OS");
  const finder = isMac ? "Pokaż w Finderze" : "Pokaż folder";
  const modKey = isMac ? "⌘" : "Ctrl+";
  const vaultName = $derived(vault.root.split(/[\\/]/).filter(Boolean).pop() ?? vault.root);
  const knownCurrency = $derived(CURRENCIES.some((c) => c.code === settings.currency));

  onMount(() => {
    loadTrash();
    backend.agentsMdCurrent().then((v) => (agentsCurrent = v)).catch(() => (agentsCurrent = null));
    backend.mcpInfo(vault.root).then((v) => (mcp = v)).catch((e) => (mcpError = String(e)));
    backend.appInfo().then((v) => (info = v)).catch(() => {});
    if (!CURRENCIES.some((c) => c.code === settings.currency)) customCurrency = settings.currency;
  });

  async function loadTrash() {
    trash = await backend.trashInfo().catch(() => null);
  }

  async function save(patch: SettingsPatch) {
    if (saving) return;
    saving = true;
    error = null;
    try {
      applyVaultSettings(await backend.updateVaultSettings(patch));
    } catch (e) {
      error = String(e).replace(/^niepoprawne dane: /, "");
    } finally {
      saving = false;
    }
  }

  function act(fn: () => Promise<void>) {
    error = null;
    fn().catch((e) => (error = String(e)));
  }

  // --- Regiony nowego projektu ---

  function moveRegion(i: number, d: -1 | 1) {
    const list = [...settings.newProjectRegions];
    const j = i + d;
    if (j < 0 || j >= list.length) return;
    [list[i], list[j]] = [list[j], list[i]];
    save({ new_project_regions: list });
  }

  function removeRegion(i: number) {
    save({ new_project_regions: settings.newProjectRegions.filter((_, k) => k !== i) });
  }

  function addRegion() {
    const r = newRegion.trim();
    if (!r) return;
    if (settings.newProjectRegions.some((x) => x.toLowerCase() === r.toLowerCase())) {
      error = `Region „${r}” jest już na liście`;
      return;
    }
    newRegion = "";
    save({ new_project_regions: [...settings.newProjectRegions, r] });
  }

  const regionsAreDefault = $derived(
    settings.newProjectRegions.length === DEFAULT_REGIONS.length &&
      settings.newProjectRegions.every((r, i) => r === DEFAULT_REGIONS[i]),
  );

  // --- Moduły ---

  function toggleModule(key: string, visible: boolean) {
    const hidden = visible
      ? settings.hiddenModules.filter((m) => m !== key)
      : [...settings.hiddenModules, key];
    save({ hidden_modules: hidden });
  }

  const visibleCount = $derived(modules.filter((m) => !settings.hiddenModules.includes(m.key)).length);

  // --- Kosz ---

  function formatBytes(n: number): string {
    if (n < 1024) return `${n} B`;
    if (n < 1024 * 1024) return `${(n / 1024).toFixed(0)} KB`;
    if (n < 1024 ** 3) return `${(n / 1024 / 1024).toFixed(1).replace(".", ",")} MB`;
    return `${(n / 1024 ** 3).toFixed(1).replace(".", ",")} GB`;
  }

  async function emptyTrash() {
    confirmEmpty = false;
    error = null;
    try {
      await backend.emptyTrash();
    } catch (e) {
      error = String(e);
    }
    await loadTrash();
  }

  async function refreshAgents() {
    error = null;
    try {
      await backend.refreshAgentsMd();
      agentsCurrent = true;
      agentsDone = true;
    } catch (e) {
      error = String(e);
    }
  }

  // --- MCP ---

  const isWindows = navigator.userAgent.includes("Windows");
  const mcpJson = $derived(
    mcp && JSON.stringify({ mcpServers: { [mcp.name]: { command: mcp.command, args: mcp.args } } }, null, 2),
  );
  // Apostrof w ścieżce trzeba zapisać poza cudzysłowem: '\''.
  const quote = (s: string) => `'${s.replaceAll("'", `'\\''`)}'`;
  const claudeCommand = $derived(
    mcp && `claude mcp add --scope user ${mcp.name} -- ${[mcp.command, ...mcp.args].map(quote).join(" ")}`,
  );

  async function setMcp(patch: Partial<McpAccess>) {
    if (!mcp || saving) return;
    saving = true;
    error = null;
    try {
      mcp = await backend.setMcpAccess(vault.root, { enabled: mcp.enabled, write: mcp.write, ...patch });
    } catch (e) {
      error = String(e);
      // Przełącznik ma pokazywać zapisaną zgodę, a nie kliknięcie.
      mcp = await backend.mcpInfo(vault.root).catch(() => null);
      if (!mcp) mcpError = "Nie udało się sprawdzić, czy AI ma dostęp. Otwórz ustawienia ponownie.";
    } finally {
      saving = false;
    }
  }

  async function copy(what: "json" | "claude", text: string | null) {
    error = null;
    try {
      await navigator.clipboard.writeText(text ?? "");
      copied = what;
    } catch {
      error = "Nie udało się skopiować. Zaznacz tekst i skopiuj go ręcznie.";
    }
  }

  const SHORTCUTS = [
    { keys: `${modKey}K`, label: "Szukaj i polecenia" },
    { keys: `${modKey},`, label: "Ustawienia" },
    { keys: "[[", label: "Link do innego obiektu (w edytorze)" },
    { keys: "Esc", label: "Zamknij okno lub panel" },
  ];
</script>

<svelte:window
  onkeydown={(e) => {
    if (e.key === "Escape" && !confirmEmpty) {
      e.preventDefault();
      onclose();
    } else if (e.key === "Escape") {
      confirmEmpty = false;
    }
  }}
/>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="overlay" onclick={onclose}>
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <div
    class="dialog"
    role="dialog"
    aria-label="Ustawienia"
    tabindex="-1"
    onclick={(e) => e.stopPropagation()}
  >
    <nav class="tabs">
      <div class="tabs-title">Ustawienia</div>
      {#each TABS as t (t.key)}
        <button class="tab" class:active={tab === t.key} onclick={() => ((tab = t.key), (error = null))}>
          <Icon name={t.icon} size={15} />
          {t.label}
        </button>
      {/each}
    </nav>

    <div class="body">
      <div class="body-head">
        <span class="body-title">{TABS.find((t) => t.key === tab)?.label}</span>
        <button class="icon-btn" title="Zamknij (Esc)" onclick={onclose}><Icon name="close" size={14} /></button>
      </div>

      {#if error}
        <div class="error small"><Icon name="warning" size={13} /> {error}</div>
      {/if}

      <div class="scroll">
        {#if tab === "vault"}
          <section>
            <div class="row-between">
              <div class="vault-id">
                <span class="metal-badge"><Icon name={inICloud(vault.root) ? "cloud" : "folder"} size={16} /></span>
                <div>
                  <div class="strong">{vaultName}</div>
                  <div class="small muted path" title={vault.root}>{prettyPath(vault.root)}</div>
                </div>
              </div>
              <button class="btn" onclick={() => act(() => backend.reveal("vault"))}>{finder}</button>
            </div>
            <p class="small faint">
              Ustawienia z zakładek Vault, Moduły i Budżet zapisują się w vaulcie, więc obowiązują na każdym urządzeniu.
              Vaulty przełączasz na dole paska bocznego.
            </p>
          </section>

          <section>
            <h3>Regiony nowego projektu</h3>
            <p class="small muted">
              Zakładane, gdy przy tworzeniu projektu zaznaczysz „Dodaj regiony”. Zmień je, jeśli budujesz coś innego niż
              auto.
            </p>
            <div class="list">
              {#each settings.newProjectRegions as r, i (r)}
                <div class="list-row">
                  <span class="num faint idx">{i + 1}</span>
                  <span class="grow">{r}</span>
                  <button class="icon-btn" title="W górę" disabled={i === 0 || saving} onclick={() => moveRegion(i, -1)}>
                    <Icon name="arrowUp" size={13} />
                  </button>
                  <button
                    class="icon-btn"
                    title="W dół"
                    disabled={i === settings.newProjectRegions.length - 1 || saving}
                    onclick={() => moveRegion(i, 1)}
                  >
                    <Icon name="arrowDown" size={13} />
                  </button>
                  <button class="icon-btn" title="Usuń z listy" disabled={saving} onclick={() => removeRegion(i)}>
                    <Icon name="close" size={13} />
                  </button>
                </div>
              {:else}
                <div class="list-row muted small">Brak: nowy projekt powstanie bez regionów.</div>
              {/each}
            </div>
            <form
              class="add-row"
              onsubmit={(e) => {
                e.preventDefault();
                addRegion();
              }}
            >
              <input class="input" bind:value={newRegion} placeholder="Nowy region, np. Kadłub" maxlength="60" />
              <button class="btn" type="submit" disabled={!newRegion.trim() || saving}>
                <Icon name="plus" size={13} /> Dodaj
              </button>
              {#if !regionsAreDefault}
                <button
                  class="btn ghost"
                  type="button"
                  disabled={saving}
                  onclick={() => save({ new_project_regions: [...DEFAULT_REGIONS] })}
                >
                  Przywróć regiony auta
                </button>
              {/if}
            </form>
          </section>

          <section>
            <h3>Kosz</h3>
            <p class="small muted">
              Usunięte projekty, regiony i obiekty trafiają do kosza vaulta (<code>.titanium/trash</code>), a nie
              znikają od razu.
            </p>
            <div class="row-between">
              <span class="small">
                {#if trash === null}
                  …
                {:else if trash.items === 0}
                  Kosz jest pusty
                {:else}
                  {trash.items}
                  {plural(trash.items, "element", "elementy", "elementów")} · {formatBytes(trash.bytes)}
                {/if}
              </span>
              <span class="buttons">
                <button class="btn" onclick={() => act(() => backend.reveal("trash"))}>{isMac ? "Pokaż w Finderze" : "Pokaż kosz"}</button>
                <button class="btn danger" disabled={!trash || trash.items === 0} onclick={() => (confirmEmpty = true)}>
                  Opróżnij kosz
                </button>
              </span>
            </div>
            {#if confirmEmpty && trash}
              <div class="confirm small">
                <span>
                  Trwale usunąć {trash.items}
                  {plural(trash.items, "element", "elementy", "elementów")} z kosza? Tego nie da się cofnąć.
                </span>
                <span class="buttons">
                  <button class="btn danger" onclick={emptyTrash}>Usuń trwale</button>
                  <button class="btn" onclick={() => (confirmEmpty = false)}>Anuluj</button>
                </span>
              </div>
            {/if}
          </section>
        {:else if tab === "modules"}
          <section>
            <p class="small muted">
              Ukryj moduły, których nie używasz. Dane zostają w vaulcie: po ponownym włączeniu moduł wróci ze wszystkim.
            </p>
            <div class="list">
              {#each modules as m (m.key)}
                {@const on = !settings.hiddenModules.includes(m.key)}
                <label class="list-row toggle-row">
                  <span class="metal-badge small-badge"><Icon name={m.icon} size={14} /></span>
                  <span class="grow">
                    <span class="strong">{m.label}</span>
                    <span class="small muted block">{MODULE_HINTS[m.key]}</span>
                  </span>
                  <input
                    type="checkbox"
                    class="switch"
                    checked={on}
                    disabled={saving || (on && visibleCount === 1)}
                    onchange={(e) => toggleModule(m.key, e.currentTarget.checked)}
                  />
                </label>
              {/each}
            </div>
          </section>
        {:else if tab === "budget"}
          <section>
            <h3>Waluta</h3>
            <p class="small muted">
              Waluta wszystkich kwot w tym vaulcie. Zmiana dotyczy tylko oznaczenia: kwoty nie są przeliczane.
            </p>
            <div class="list">
              {#each CURRENCIES as c (c.code)}
                <label class="list-row toggle-row">
                  <input
                    type="radio"
                    name="currency"
                    checked={settings.currency === c.code}
                    disabled={saving}
                    onchange={() => save({ currency: c.code })}
                  />
                  <span class="grow">{c.label}</span>
                  <span class="small muted num">{c.code} · {c.symbol}</span>
                </label>
              {/each}
              <label class="list-row toggle-row">
                <input
                  type="radio"
                  name="currency"
                  checked={!knownCurrency}
                  disabled={saving || !customCurrency.trim()}
                  onchange={() => save({ currency: customCurrency.trim() })}
                />
                <span class="grow">Inna</span>
                <input
                  class="input code-input"
                  bind:value={customCurrency}
                  placeholder="np. HUF"
                  maxlength="8"
                  onkeydown={(e) => {
                    if (e.key === "Enter" && customCurrency.trim()) save({ currency: customCurrency.trim() });
                  }}
                  onblur={() => {
                    if (!knownCurrency && customCurrency.trim() && customCurrency.trim() !== settings.currency) {
                      save({ currency: customCurrency.trim() });
                    }
                  }}
                />
              </label>
            </div>
            <div class="preview small">
              <span class="muted">Podgląd:</span>
              <span class="num strong">{formatAmount(12500)}</span>
            </div>
          </section>
        {:else if tab === "look"}
          <section>
            <h3>Rozmiar tekstu</h3>
            <p class="small muted">Powiększa całą aplikację. Ustawienie dotyczy tylko tego komputera.</p>
            <div class="segmented">
              {#each TEXT_SIZES as t (t.key)}
                <button class="seg" class:active={settings.textSize === t.key} onclick={() => ontextsize(t.key)}>
                  {t.label}
                </button>
              {/each}
            </div>
          </section>
          <section>
            <h3>Motyw</h3>
            <p class="small muted">Jasny, tytanowy. Ciemny motyw pojawi się w jednej z kolejnych wersji.</p>
          </section>
        {:else if tab === "ai"}
          <section>
            <h3>Dostęp AI do vaulta „{vaultName}”</h3>
            <p class="small muted">
              Przez MCP program AI na tym komputerze (np. Claude) może pracować na Twoich projektach. Każdy vault ma
              osobne ustawienia, które nie synchronizują się z innymi urządzeniami. Zmiany działają od razu.
            </p>
            {#if mcp}
              <div class="list">
                <label class="list-row toggle-row">
                  <span class="grow">
                    <span class="strong">Dostęp AI (MCP)</span>
                    <span class="small muted block">AI może czytać i przeszukiwać projekty oraz czytać tablice w tym vaulcie</span>
                  </span>
                  <input
                    type="checkbox"
                    class="switch"
                    checked={mcp.enabled}
                    disabled={saving}
                    onchange={(e) => setMcp({ enabled: e.currentTarget.checked })}
                  />
                </label>
                <label class="list-row toggle-row">
                  <span class="grow">
                    <span class="strong">Pozwól AI zapisywać zmiany</span>
                    <span class="small muted block">
                      AI może tworzyć i edytować obiekty i tablice. Nie może usuwać plików, projektów, regionów ani
                      kart z tablic, ale może usunąć tekst podczas edycji.
                    </span>
                  </span>
                  <input
                    type="checkbox"
                    class="switch"
                    checked={mcp.enabled && mcp.write}
                    disabled={saving || !mcp.enabled}
                    onchange={(e) => setMcp({ write: e.currentTarget.checked })}
                  />
                </label>
              </div>
              <p class="small faint">
                Dane odczytane przez AI trafiają do jego dostawcy, chyba że model działa lokalnie. W programie AI
                zostaw pytanie o zgodę przed każdym zapisem. Te przełączniki dotyczą tylko MCP: nie blokują programów
                AI, które same mają dostęp do plików.
              </p>
            {:else if mcpError}
              <p class="small mcp-error">{mcpError}</p>
            {/if}
          </section>
          {#if mcp?.enabled}
            <section>
              <h3>Połączenie z programem AI</h3>
              {#if mcp.temporary}
                <p class="small mcp-error">
                  Najpierw przenieś TitaniumWorkshop do folderu Programy i uruchom stamtąd. Obecna ścieżka jest
                  tymczasowa.
                </p>
              {:else}
                <p class="small muted">
                  Wystarczy zrobić to raz. Program AI sam uruchomi MCP w tle, nawet gdy okno TitaniumWorkshop jest
                  zamknięte. Po przeniesieniu aplikacji lub vaulta skopiuj konfigurację ponownie.
                </p>
                {#if !isWindows}
                  <div class="row-between">
                    <span class="small strong">Claude Code: wklej w Terminalu</span>
                    <button class="btn" onclick={() => copy("claude", claudeCommand)}>
                      <Icon name="copy" size={13} /> {copied === "claude" ? "Skopiowano" : "Kopiuj"}
                    </button>
                  </div>
                  <pre class="config">{claudeCommand}</pre>
                {/if}
                <div class="row-between">
                  <span class="small strong">Claude Desktop i inne programy: plik konfiguracji MCP</span>
                  <button class="btn" onclick={() => copy("json", mcpJson)}>
                    <Icon name="copy" size={13} /> {copied === "json" ? "Skopiowano" : "Kopiuj"}
                  </button>
                </div>
                <pre class="config">{mcpJson}</pre>
                <p class="small faint">
                  Jeśli plik ma już sekcję <code>mcpServers</code>, dopisz do niej tylko „{mcp.name}”. Potem uruchom
                  program AI ponownie.
                </p>
              {/if}
            </section>
          {/if}
          <section>
            <h3>Instrukcja dla AI (AGENTS.md)</h3>
            <p class="small muted">
              Plik <code>AGENTS.md</code> w głównym folderze vaulta opisuje asystentowi AI (np. Claude, ChatGPT, Cursor)
              strukturę plików i wszystkie pola. Dzięki niemu AI może czytać i edytować Twoje projekty bez psucia danych.
            </p>
            <div class="row-between">
              <span class="small status">
                {#if agentsCurrent === null}
                  …
                {:else if agentsCurrent}
                  <span class="dot ok"></span> Aktualny dla tej wersji aplikacji
                {:else}
                  <span class="dot warn"></span> Inny niż w tej wersji aplikacji (starszy albo edytowany ręcznie)
                {/if}
              </span>
              <button class="btn" disabled={agentsCurrent === true} onclick={refreshAgents}>Odśwież AGENTS.md</button>
            </div>
            {#if agentsDone}
              <p class="small muted">Zapisano aktualną instrukcję.</p>
            {:else if agentsCurrent === false}
              <p class="small faint">Odświeżenie nadpisze plik: Twoje własne dopiski w AGENTS.md zostaną usunięte.</p>
            {/if}
          </section>
        {:else if tab === "about"}
          <section class="about">
            <img src="/logo.svg" alt="" width="48" height="48" />
            <div>
              <div class="about-name">TitaniumWorkshop</div>
              <div class="small muted">Wersja {info?.version ?? "…"} · licencja AGPL-3.0-or-later</div>
              <div class="small muted">github.com/zer02dev/TitaniumWorkshop</div>
            </div>
          </section>
          <section>
            <h3>Skróty klawiszowe</h3>
            <div class="list">
              {#each SHORTCUTS as s (s.keys)}
                <div class="list-row">
                  <span class="grow">{s.label}</span>
                  <kbd>{s.keys}</kbd>
                </div>
              {/each}
            </div>
          </section>
          {#if info?.config_dir}
            <section>
              <h3>Dane aplikacji</h3>
              <p class="small muted">
                Twoje projekty są w vaulcie. Aplikacja trzyma osobno tylko listę vaultów:
              </p>
              <code class="small path-block">{prettyPath(info.config_dir)}</code>
            </section>
          {/if}
        {/if}
      </div>
    </div>
  </div>
</div>

<style>
  .overlay {
    position: fixed;
    inset: 0;
    z-index: 80;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 24px;
    background: rgba(30, 37, 43, 0.28);
  }

  .dialog {
    display: grid;
    grid-template-columns: 190px minmax(0, 1fr);
    width: 780px;
    max-width: 100%;
    height: min(600px, calc(100vh - 48px));
    overflow: hidden;
    border: 1px solid var(--metal-border);
    border-radius: 12px;
    background: var(--surface);
    box-shadow: 0 18px 48px rgba(20, 30, 40, 0.22), 0 2px 8px rgba(20, 30, 40, 0.1);
    outline: none;
  }

  .tabs {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 14px 10px;
    border-right: 1px solid var(--line);
    background: var(--metal-side);
  }

  .tabs-title {
    padding: 2px 8px 10px;
    font-size: 15px;
    font-weight: 650;
  }

  .tab {
    display: flex;
    align-items: center;
    gap: 9px;
    padding: 7px 9px;
    border: 1px solid transparent;
    border-radius: 7px;
    background: none;
    color: var(--muted);
    font-size: 13px;
    text-align: left;
  }

  .tab:hover {
    color: var(--text);
  }

  .tab.active {
    border-color: var(--metal-border);
    background: var(--metal);
    box-shadow: var(--metal-highlight);
    color: var(--text);
    font-weight: 600;
  }

  .body {
    display: flex;
    flex-direction: column;
    min-height: 0;
  }

  .body-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 14px 18px 10px 22px;
  }

  .body-title {
    font-size: 15px;
    font-weight: 650;
  }

  .scroll {
    display: flex;
    flex-direction: column;
    gap: 22px;
    flex: 1;
    min-height: 0;
    overflow: auto;
    padding: 4px 22px 22px;
  }

  section {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  h3 {
    margin: 0;
    font-size: 13px;
    font-weight: 650;
  }

  p {
    margin: 0;
    line-height: 1.5;
  }

  .strong {
    font-weight: 600;
  }

  .block {
    display: block;
  }

  .row-between {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
  }

  .vault-id {
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
  }

  .path {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .buttons {
    display: flex;
    gap: 6px;
  }

  .list {
    display: flex;
    flex-direction: column;
    border: 1px solid var(--line);
    border-radius: 9px;
    background: var(--surface);
    overflow: hidden;
  }

  .list-row {
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: 36px;
    padding: 5px 10px;
    border-top: 1px solid var(--line);
    font-size: 13px;
  }

  .list-row:first-child {
    border-top: none;
  }

  .toggle-row {
    cursor: pointer;
  }

  .toggle-row:hover {
    background: var(--surface-sunken);
  }

  .idx {
    width: 16px;
    font-size: 11px;
    text-align: right;
  }

  .grow {
    flex: 1;
    min-width: 0;
  }

  .small-badge {
    width: 26px;
    height: 26px;
  }

  .add-row {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }

  .add-row .input {
    flex: 1;
    min-width: 180px;
  }

  .ghost {
    border-color: transparent;
    background: none;
    box-shadow: none;
    color: var(--muted);
  }

  .confirm {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 8px 10px;
    border: 1px solid var(--danger-soft);
    border-radius: 8px;
    background: var(--danger-soft);
    color: var(--danger);
  }

  .error {
    display: flex;
    align-items: center;
    gap: 6px;
    margin: 0 22px 8px;
    color: var(--danger);
  }

  .mcp-error {
    color: var(--danger);
  }

  .config {
    margin: 0;
    padding: 8px 10px;
    border: 1px solid var(--line);
    border-radius: 8px;
    background: var(--surface-sunken);
    font-size: 11.5px;
    line-height: 1.5;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    -webkit-user-select: text;
    user-select: text;
  }

  .icon-btn {
    display: inline-flex;
    padding: 4px;
    border: 1px solid transparent;
    border-radius: 6px;
    background: none;
    color: var(--muted);
  }

  .icon-btn:hover:not(:disabled) {
    border-color: var(--line-strong);
    color: var(--text);
  }

  .icon-btn:disabled {
    opacity: 0.35;
  }

  .switch {
    width: 16px;
    height: 16px;
    accent-color: var(--accent);
  }

  input[type="radio"] {
    accent-color: var(--accent);
  }

  .code-input {
    width: 96px;
    padding: 3px 8px;
    font-size: 12.5px;
  }

  .preview {
    display: flex;
    gap: 8px;
  }

  .segmented {
    display: inline-flex;
    align-self: flex-start;
    padding: 2px;
    border: 1px solid var(--line-strong);
    border-radius: 8px;
    background: var(--surface-sunken);
  }

  .seg {
    padding: 5px 14px;
    border: 1px solid transparent;
    border-radius: 6px;
    background: none;
    color: var(--muted);
    font-size: 13px;
  }

  .seg.active {
    border-color: var(--metal-border);
    background: var(--metal);
    box-shadow: var(--metal-highlight);
    color: var(--text);
    font-weight: 600;
  }

  .status {
    display: inline-flex;
    align-items: center;
    gap: 7px;
  }

  .dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
  }

  .dot.ok {
    background: #4d8a5b;
  }

  .dot.warn {
    background: #c08a2e;
  }

  .about {
    flex-direction: row;
    align-items: center;
    gap: 14px;
  }

  .about-name {
    font-size: 16px;
    font-weight: 700;
  }

  kbd {
    padding: 1px 6px;
    border: 1px solid var(--line-strong);
    border-radius: 4px;
    background: var(--metal);
    font-family: inherit;
    font-size: 11.5px;
  }

  .path-block {
    overflow-wrap: anywhere;
  }
</style>
