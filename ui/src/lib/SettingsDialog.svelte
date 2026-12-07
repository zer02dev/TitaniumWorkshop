<script lang="ts">
  // Okno ustawień (⌘,): zakładki po lewej, treść po prawej.
  // Ustawienia vaulta zapisują się od razu do .titanium/vault.toml.
  import { onMount } from "svelte";
  import { checkForUpdate, updates } from "./updates.svelte";
  import { backend, inTauri, isMobile, type AppInfo, type McpAccess, type McpInfo, type Misnamed, type ObjectType, type SettingsPatch, type TrashInfo, type VaultSummary } from "./api";
  import Icon from "./Icon.svelte";
  import RegionCategories from "./RegionCategories.svelte";
  import TaskColumns from "./TaskColumns.svelte";
  import type { IconName } from "./icons";
  import {
    CURRENCIES,
    TEXT_SIZES,
    applyVaultSettings,
    formatAmount,
    settings,
    settingsRequest,
    type TextSize,
  } from "./settings.svelte";
  import { currentDrafts, settle } from "./saves.svelte";
  import { inICloud, prettyPath } from "./vaults";
  import { LANGUAGES, errorText, i18n, locale, setLang, t, tn } from "./i18n.svelte";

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
    { key: "vault", get label() {
        return t("Vault");
      }, icon: "folder" },
    { key: "modules", get label() {
        return t("Moduły");
      }, icon: "panel" },
    { key: "budget", get label() {
        return t("Budżet");
      }, icon: "expense" },
    { key: "look", get label() {
        return t("Wygląd i język");
      }, icon: "text" },
    { key: "ai", get label() {
        return t("AI (MCP)");
      }, icon: "sparkle" },
    { key: "about", get label() {
        return t("O aplikacji");
      }, icon: "info" },
  ];

  const MODULE_HINTS: Partial<Record<ObjectType, string>> = {
    get task() {
      return t("Tablica i lista zadań");
    },
    get note() {
      return t("Notatki z formatowaniem i linkami");
    },
    get plan() {
      return t("Pomysły, warianty, decyzje");
    },
    get part() {
      return t("Lista części z cenami i statusem");
    },
    get log() {
      return t("Dziennik dni pracy");
    },
    get spec() {
      return t("Momenty, płyny, wymiary, kody");
    },
    get expense() {
      return t("Wydatki i limity budżetu");
    },
    get storage() {
      return t("Regały, półki i pudła z kodami");
    },
    get canvas() {
      return t("Tablice z kartami i połączeniami");
    },
    get file() {
      return t("Zdjęcia, PDF-y i dokumenty ze znacznikami");
    },
  };

  // Prośba z tablicy zadań: od razu zakładka z kolumnami.
  const requested = settingsRequest.section;
  settingsRequest.section = null;
  let tab = $state<Tab>(requested === "taskColumns" ? "modules" : "vault");
  let columnsSection = $state<HTMLElement | null>(null);
  let error = $state<string | null>(null);
  let saving = $state(false);
  let trash = $state<TrashInfo | null>(null);
  let confirmEmpty = $state(false);
  let misnamed = $state<Misnamed[] | null>(null);
  let renaming = $state(false);
  let agentsCurrent = $state<boolean | null>(null);
  let agentsDone = $state(false);
  let mcpError = $state<string | null>(null);
  let info = $state<AppInfo | null>(null);
  let mcp = $state<McpInfo | null>(null);
  let copied = $state<"json" | "claude" | null>(null);
  let customCurrency = $state("");

  const isMac = navigator.platform.toLowerCase().includes("mac") || navigator.userAgent.includes("Mac OS");
  const finder = $derived(isMac ? t("Pokaż w Finderze") : t("Pokaż folder"));
  const modKey = isMac ? "⌘" : "Ctrl+";
  const vaultName = $derived(vault.root.split(/[\\/]/).filter(Boolean).pop() ?? vault.root);
  const knownCurrency = $derived(CURRENCIES.some((c) => c.code === settings.currency));

  onMount(() => {
    loadTrash();
    loadMisnamed();
    backend.agentsMdCurrent().then((v) => (agentsCurrent = v)).catch(() => (agentsCurrent = null));
    if (!isMobile) backend.mcpInfo(vault.root).then((v) => (mcp = v)).catch((e) => (mcpError = errorText(e)));
    backend.appInfo().then((v) => (info = v)).catch(() => {});
    if (!CURRENCIES.some((c) => c.code === settings.currency)) customCurrency = settings.currency;
    if (requested === "taskColumns") columnsSection?.scrollIntoView({ block: "start" });
  });

  async function loadTrash() {
    trash = await backend.trashInfo().catch(() => null);
  }

  async function save(patch: SettingsPatch): Promise<boolean> {
    if (saving) return false;
    saving = true;
    error = null;
    try {
      applyVaultSettings(await backend.updateVaultSettings(patch));
      return true;
    } catch (e) {
      error = errorText(errorText(e).replace(/^(Error: )?niepoprawne dane: /, ""));
      return false;
    } finally {
      saving = false;
    }
  }

  function act(fn: () => Promise<void>) {
    error = null;
    fn().catch((e) => (error = errorText(e)));
  }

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
    const decimal = (x: number) => x.toLocaleString(locale(), { minimumFractionDigits: 1, maximumFractionDigits: 1 });
    if (n < 1024 ** 3) return `${decimal(n / 1024 / 1024)} MB`;
    return `${decimal(n / 1024 ** 3)} GB`;
  }

  async function emptyTrash() {
    confirmEmpty = false;
    error = null;
    try {
      await backend.emptyTrash();
    } catch (e) {
      error = errorText(e);
    }
    await loadTrash();
  }

  // --- Nazwy plików ---

  async function loadMisnamed() {
    misnamed = await backend.misnamed().catch(() => null);
  }

  async function fixNames() {
    if (renaming || !misnamed) return;
    renaming = true;
    error = null;
    try {
      await settle();
      if (currentDrafts().length > 0) throw t("Najpierw zapisz albo odrzuć niezapisane zmiany.");
      const errors = await backend.fixNames(misnamed.map((m) => m.path), vault.root);
      if (errors.length > 0) error = t("Nie udało się zmienić wszystkich nazw. {list}", { list: errors.map(errorText).join("; ") });
    } catch (e) {
      error = errorText(e);
    }
    await loadMisnamed();
    renaming = false;
  }

  async function refreshAgents() {
    error = null;
    try {
      await backend.refreshAgentsMd();
      agentsCurrent = true;
      agentsDone = true;
    } catch (e) {
      error = errorText(e);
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
      error = errorText(e);
      // Przełącznik ma pokazywać zapisaną zgodę, a nie kliknięcie.
      mcp = await backend.mcpInfo(vault.root).catch(() => null);
      if (!mcp) mcpError = t("Nie udało się sprawdzić, czy AI ma dostęp. Otwórz ustawienia ponownie.");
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
      error = t("Nie udało się skopiować. Zaznacz tekst i skopiuj go ręcznie.");
    }
  }

  const SHORTCUTS = [
    { keys: `${modKey}K`, get label() {
        return t("Szukaj i polecenia");
      } },
    { keys: `${modKey},`, get label() {
        return t("Ustawienia");
      } },
    { keys: `${modKey}\\`, get label() {
        return t("Zwiń lub rozwiń panel boczny");
      } },
    { keys: "[[", get label() {
        return t("Link do innego obiektu (w edytorze)");
      } },
    { keys: "Esc", get label() {
        return t("Zamknij okno lub panel");
      } },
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
    aria-label={t("Ustawienia")}
    tabindex="-1"
    onclick={(e) => e.stopPropagation()}
  >
    <nav class="tabs">
      <div class="tabs-title">{t("Ustawienia")}</div>
      {#each TABS as item (item.key)}
        <button class="tab" class:active={tab === item.key} onclick={() => ((tab = item.key), (error = null))}>
          <Icon name={item.icon} size={15} />
          {item.label}
        </button>
      {/each}
    </nav>

    <div class="body">
      <div class="body-head">
        <span class="body-title">{TABS.find((x) => x.key === tab)?.label}</span>
        <button class="icon-btn" title={t("Zamknij (Esc)")} onclick={onclose}><Icon name="close" size={14} /></button>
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
              {#if !isMobile}
                <button class="btn" onclick={() => act(() => backend.reveal("vault"))}>{finder}</button>
              {/if}
            </div>
            <p class="small faint">
              {t("Ustawienia z zakładek Vault, Moduły i Budżet zapisują się w vaulcie, więc obowiązują na każdym urządzeniu. Vaulty przełączasz na dole paska bocznego.")}
            </p>
          </section>

          <section>
            <h3>{t("Regiony")}</h3>
            <p class="small muted">
              {t("Tworząc projekt, wybierasz kategorię i jej regiony. Zmiany tutaj nie ruszają istniejących projektów.")}
            </p>
            <RegionCategories {saving} onsave={save} onerror={(message) => (error = message)} />
          </section>

          {#if misnamed && misnamed.length > 0}
            <section>
              <h3>{t("Nazwy plików")}</h3>
              <p class="small muted">
                {t("Te pliki nazywają się inaczej niż obiekty, które zawierają. Poprawienie nazw zmieni też linki do nich w projekcie. Najpierw zrób kopię vaulta, a jeśli go synchronizujesz, poczekaj na koniec synchronizacji.")}
              </p>
              <div class="list names">
                {#each misnamed as m (m.path)}
                  <div class="list-row small" title={m.path}>
                    <span class="grow">
                      <span class="strong">{m.title}</span>
                      <span class="muted block">{m.path.split("/").pop()} → {m.name}</span>
                    </span>
                  </div>
                {/each}
              </div>
              <div class="row-between">
                <span class="small">
                  {tn(misnamed.length, "{n} plik|{n} pliki|{n} plików")}
                </span>
                <button class="btn" disabled={renaming} onclick={fixNames}>
                  {renaming ? t("Zmieniam nazwy…") : t("Popraw nazwy")}
                </button>
              </div>
            </section>
          {/if}

          <section>
            <h3>{t("Kosz")}</h3>
            <p class="small muted">
              {t("Usunięte projekty, regiony i obiekty trafiają do kosza vaulta")} (<code>.titanium/trash</code>){t(
                ", a nie znikają od razu.",
              )}
            </p>
            <div class="row-between">
              <span class="small">
                {#if trash === null}
                  …
                {:else if trash.items === 0}
                  {t("Kosz jest pusty")}
                {:else}
                  {tn(trash.items, "{n} element|{n} elementy|{n} elementów")} · {formatBytes(trash.bytes)}
                {/if}
              </span>
              <span class="buttons">
                {#if !isMobile}
                  <button class="btn" onclick={() => act(() => backend.reveal("trash"))}>{isMac ? t("Pokaż w Finderze") : t("Pokaż kosz")}</button>
                {/if}
                <button class="btn danger" disabled={!trash || trash.items === 0} onclick={() => (confirmEmpty = true)}>
                  {t("Opróżnij kosz")}
                </button>
              </span>
            </div>
            {#if confirmEmpty && trash}
              <div class="confirm small">
                <span>
                  {tn(
                    trash.items,
                    "Trwale usunąć {n} element z kosza? Tego nie da się cofnąć.|Trwale usunąć {n} elementy z kosza? Tego nie da się cofnąć.|Trwale usunąć {n} elementów z kosza? Tego nie da się cofnąć.",
                  )}
                </span>
                <span class="buttons">
                  <button class="btn danger" onclick={emptyTrash}>{t("Usuń trwale")}</button>
                  <button class="btn" onclick={() => (confirmEmpty = false)}>{t("Anuluj")}</button>
                </span>
              </div>
            {/if}
          </section>
        {:else if tab === "modules"}
          <section>
            <p class="small muted">
              {t("Ukryj moduły, których nie używasz. Dane zostają w vaulcie: po ponownym włączeniu moduł wróci ze wszystkim.")}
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

          <section bind:this={columnsSection}>
            <h3>{t("Kolumny zadań")}</h3>
            <p class="small muted">
              {t("Kolumny tablicy zadań w każdym projekcie. Zadania w kolumnach oznaczonych jako ukończone nie mają przekroczonego terminu i liczą się do postępu planów. Zmiana nazwy nie zmienia plików.")}
            </p>
            <TaskColumns {saving} onsave={save} onerror={(message) => (error = message)} />
          </section>
        {:else if tab === "budget"}
          <section>
            <h3>{t("Waluta")}</h3>
            <p class="small muted">
              {t("Waluta wszystkich kwot w tym vaulcie. Zmiana dotyczy tylko oznaczenia: kwoty nie są przeliczane.")}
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
                <span class="grow">{t("Inna")}</span>
                <input
                  class="input code-input"
                  bind:value={customCurrency}
                  placeholder={t("np. HUF")}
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
              <span class="muted">{t("Podgląd:")}</span>
              <span class="num strong">{formatAmount(12500)}</span>
            </div>
          </section>
        {:else if tab === "look"}
          <section>
            <h3>{t("Język")}</h3>
            <p class="small muted">{t("Język interfejsu. Ustawienie dotyczy tylko tego komputera.")}</p>
            <div class="segmented">
              {#each LANGUAGES as l (l.key)}
                <button class="seg" class:active={i18n.lang === l.key} lang={l.key} onclick={() => setLang(l.key)}>
                  {l.label}
                </button>
              {/each}
            </div>
          </section>
          <section>
            <h3>{t("Rozmiar tekstu")}</h3>
            <p class="small muted">{t("Powiększa całą aplikację. Ustawienie dotyczy tylko tego komputera.")}</p>
            <div class="segmented">
              {#each TEXT_SIZES as size (size.key)}
                <button class="seg" class:active={settings.textSize === size.key} onclick={() => ontextsize(size.key)}>
                  {size.label}
                </button>
              {/each}
            </div>
          </section>
          <section>
            <h3>{t("Motyw")}</h3>
            <p class="small muted">{t("Jasny, tytanowy. Ciemny motyw pojawi się w jednej z kolejnych wersji.")}</p>
          </section>
        {:else if tab === "ai"}
          {#if isMobile}
            <section>
              <h3>{t("Dostęp AI (MCP)")}</h3>
              <p class="small muted">{t("Program AI łączy się z vaultem przez MCP tylko na komputerze. Zmiany zrobione przez AI trafią na telefon przez synchronizację.")}</p>
            </section>
          {:else}
          <section>
            <h3>{t("Dostęp AI do vaulta „{name}”", { name: vaultName })}</h3>
            <p class="small muted">
              {t("Przez MCP program AI na tym komputerze (np. Claude) może pracować na Twoich projektach. Każdy vault ma osobne ustawienia, które nie synchronizują się z innymi urządzeniami. Zmiany działają od razu.")}
            </p>
            {#if mcp}
              <div class="list">
                <label class="list-row toggle-row">
                  <span class="grow">
                    <span class="strong">{t("Dostęp AI (MCP)")}</span>
                    <span class="small muted block">{t("AI może czytać i przeszukiwać projekty oraz czytać tablice w tym vaulcie")}</span>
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
                    <span class="strong">{t("Pozwól AI zapisywać zmiany")}</span>
                    <span class="small muted block">
                      {t("AI może tworzyć i edytować obiekty i tablice. Nie może usuwać plików, projektów, regionów ani kart z tablic, ale może usunąć tekst podczas edycji.")}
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
                {t("Dane odczytane przez AI trafiają do jego dostawcy, chyba że model działa lokalnie. W programie AI zostaw pytanie o zgodę przed każdym zapisem. Te przełączniki dotyczą tylko MCP: nie blokują programów AI, które same mają dostęp do plików.")}
              </p>
            {:else if mcpError}
              <p class="small mcp-error">{mcpError}</p>
            {/if}
          </section>
          {#if mcp?.enabled}
            <section>
              <h3>{t("Połączenie z programem AI")}</h3>
              {#if mcp.temporary}
                <p class="small mcp-error">
                  {t("Najpierw przenieś TitaniumWorkshop do folderu Programy i uruchom stamtąd. Obecna ścieżka jest tymczasowa.")}
                </p>
              {:else}
                <p class="small muted">
                  {t("Wystarczy zrobić to raz. Program AI sam uruchomi MCP w tle, nawet gdy okno TitaniumWorkshop jest zamknięte. Po przeniesieniu aplikacji lub vaulta skopiuj konfigurację ponownie.")}
                </p>
                {#if !isWindows}
                  <div class="row-between">
                    <span class="small strong">{t("Claude Code: wklej w Terminalu")}</span>
                    <button class="btn" onclick={() => copy("claude", claudeCommand)}>
                      <Icon name="copy" size={13} /> {copied === "claude" ? t("Skopiowano") : t("Kopiuj")}
                    </button>
                  </div>
                  <pre class="config">{claudeCommand}</pre>
                {/if}
                <div class="row-between">
                  <span class="small strong">{t("Claude Desktop i inne programy: plik konfiguracji MCP")}</span>
                  <button class="btn" onclick={() => copy("json", mcpJson)}>
                    <Icon name="copy" size={13} /> {copied === "json" ? t("Skopiowano") : t("Kopiuj")}
                  </button>
                </div>
                <pre class="config">{mcpJson}</pre>
                <p class="small faint">
                  {t("Jeśli plik ma już sekcję")} <code>mcpServers</code>{t(", dopisz do niej tylko „{name}”. Potem uruchom program AI ponownie.", { name: mcp.name })}
                </p>
              {/if}
            </section>
          {/if}
          {/if}
          <section>
            <h3>{t("Instrukcja dla AI (AGENTS.md)")}</h3>
            <p class="small muted">
              <code>AGENTS.md</code>
              {t(
                "w głównym folderze vaulta opisuje asystentowi AI (np. Claude, ChatGPT, Cursor) strukturę plików i wszystkie pola. Dzięki niemu AI może czytać i edytować Twoje projekty bez psucia danych.",
              )}
            </p>
            <div class="row-between">
              <span class="small status">
                {#if agentsCurrent === null}
                  …
                {:else if agentsCurrent}
                  <span class="dot ok"></span> {t("Aktualny dla tej wersji aplikacji")}
                {:else}
                  <span class="dot warn"></span> {t("Inny niż w tej wersji aplikacji (starszy albo edytowany ręcznie)")}
                {/if}
              </span>
              <button class="btn" disabled={agentsCurrent === true} onclick={refreshAgents}>{t("Odśwież AGENTS.md")}</button>
            </div>
            {#if agentsDone}
              <p class="small muted">{t("Zapisano aktualną instrukcję.")}</p>
            {:else if agentsCurrent === false}
              <p class="small faint">{t("Odświeżenie nadpisze plik: Twoje własne dopiski w AGENTS.md zostaną usunięte.")}</p>
            {/if}
          </section>
        {:else if tab === "about"}
          <section class="about">
            <img src="/logo.svg" alt="" width="48" height="48" />
            <div>
              <div class="about-name">TitaniumWorkshop</div>
              <div class="small muted">{t("Wersja {version} · licencja AGPL-3.0-or-later", { version: info?.version ?? "…" })}</div>
              <div class="small muted">github.com/zer02dev/TitaniumWorkshop</div>
            </div>
          </section>
          {#if isMobile}
            <section>
              <h3>{t("Aktualizacje")}</h3>
              <p class="small muted">{t("Na telefonie aktualizacje instaluje aplikacja Obtainium z wydań na GitHubie.")}</p>
            </section>
          {:else if inTauri()}
            <section>
              <h3>{t("Aktualizacje")}</h3>
              <div class="row-between">
                <span class="small muted grow" role="status">
                  {#if updates.status === "checking"}
                    {t("Sprawdzanie…")}
                  {:else if updates.status === "none"}
                    {t("Masz najnowszą wersję.")}
                  {:else if updates.version && ["available", "downloading", "installing"].includes(updates.status)}
                    {t("Dostępna jest wersja {version}.", { version: updates.version })}
                  {:else if updates.status === "error"}
                    {t("Nie udało się sprawdzić: {error}", { error: errorText(updates.error ?? "") })}
                  {:else}
                    {t("Aplikacja sprawdza aktualizacje przy każdym uruchomieniu.")}
                  {/if}
                </span>
                {#if updates.version && updates.status === "available"}
                  <button class="btn primary" onclick={() => (updates.dismissed = false)}>{t("Zainstaluj…")}</button>
                {:else}
                  <button class="btn" disabled={updates.status === "checking"} onclick={() => checkForUpdate(true)}>
                    {t("Sprawdź aktualizacje")}
                  </button>
                {/if}
              </div>
            </section>
          {/if}
          <section>
            <h3>{t("Skróty klawiszowe")}</h3>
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
              <h3>{t("Dane aplikacji")}</h3>
              <p class="small muted">
                {t("Twoje projekty są w vaulcie. Aplikacja trzyma osobno tylko listę vaultów:")}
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

  .names {
    max-height: 220px;
    margin-bottom: 10px;
    overflow-y: auto;
  }

  .names .list-row {
    flex-shrink: 0;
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

  .grow {
    flex: 1;
    min-width: 0;
  }

  .small-badge {
    width: 26px;
    height: 26px;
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

  /* Telefon: okno na cały ekran, zakładki w przewijanym pasku u góry. */
  @media (max-width: 720px) {
    .overlay {
      padding: 0;
    }

    .dialog {
      grid-template-columns: minmax(0, 1fr);
      grid-template-rows: auto minmax(0, 1fr);
      width: 100%;
      height: 100%;
      padding-top: env(safe-area-inset-top);
      padding-bottom: env(safe-area-inset-bottom);
      border: 0;
      border-radius: 0;
    }

    .tabs {
      flex-direction: row;
      padding: 8px;
      overflow-x: auto;
      border-right: 0;
      border-bottom: 1px solid var(--line);
    }

    .tabs-title {
      display: none;
    }

    .tab {
      flex: none;
      white-space: nowrap;
    }

    .body-head {
      padding: 10px 12px 6px 16px;
    }

    .scroll {
      padding: 4px 16px 20px;
    }
  }
</style>
