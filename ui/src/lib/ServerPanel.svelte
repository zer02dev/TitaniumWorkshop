<script lang="ts">
  // Panel „Serwer” dla administratora.
  import { onMount } from "svelte";
  import { backend } from "./api";
  import AddDevice from "./AddDevice.svelte";
  import Icon from "./Icon.svelte";
  import type { IconName } from "./icons";
  import ServerHistory from "./ServerHistory.svelte";
  import {
    cpuLoad,
    cpuUse,
    dateTime,
    EVENTS,
    memoryUse,
    PAGE,
    roleName,
    serverWarnings,
    size,
    type DiskSpace,
    type ServerDevice,
    type ServerEvent,
    type ServerOverview,
  } from "./server";
  import { filesWord, syncLabel, type Role, type ServerVault, type SyncOverview } from "./sync";
  import { errorText, t } from "./i18n.svelte";

  let {
    sync,
    vaultId,
    onsync,
    onclose,
  }: {
    sync: SyncOverview | null;
    /** Otwarty vault. */
    vaultId: string | null;
    onsync: () => void;
    onclose: () => void;
  } = $props();

  type Tab = "overview" | "devices" | "vaults" | "history" | "disks" | "events";
  const TABS: { key: Tab; label: string; icon: IconName }[] = [
    { key: "overview", get label() {
        return t("Przegląd");
      }, icon: "panel" },
    { key: "devices", get label() {
        return t("Urządzenia");
      }, icon: "link" },
    { key: "vaults", get label() {
        return t("Vaulty");
      }, icon: "folder" },
    { key: "history", get label() {
        return t("Historia");
      }, icon: "restore" },
    { key: "disks", get label() {
        return t("Dyski i kopie");
      }, icon: "server" },
    { key: "events", get label() {
        return t("Zdarzenia");
      }, icon: "list" },
  ];
  /** Stare dane o stanie serwera nie mogą wyglądać na aktualne. */
  const REFRESH = 30_000;

  const server = $derived(sync?.server ?? null);
  const isAdmin = $derived(server?.me.role === "admin");
  const me = $derived(server?.me.device_id ?? null);

  let tab = $state<Tab>("overview");
  let overview = $state.raw<ServerOverview | null>(null);
  let devices = $state.raw<ServerDevice[] | null>(null);
  let vaults = $state.raw<ServerVault[] | null>(null);
  let events = $state.raw<ServerEvent[]>([]);
  let moreEvents = $state(false);
  let checked = $state(0);
  let failure = $state<string | null>(null);
  let error = $state<string | null>(null);
  let loading = $state(false);
  let busy = $state(false);

  const warnings = $derived(overview ? serverWarnings(overview) : []);
  const host = $derived(overview?.host ?? null);
  const vaultName = (id: string) => vaults?.find((v) => v.id === id)?.name ?? id;

  /** Liczy się tylko odpowiedź na najnowsze pytanie, np. po odłączeniu urządzenia. */
  let asked = 0;

  async function refresh() {
    if (!isAdmin) return;
    const mine = ++asked;
    loading = true;
    try {
      const found = await Promise.all([backend.server.overview(), backend.server.devices(), backend.sync.vaults()]);
      if (mine !== asked) return;
      [overview, devices, vaults] = found;
      checked = Date.now();
      failure = null;
    } catch (e) {
      if (mine !== asked) return;
      overview = null;
      failure = errorText(e);
    } finally {
      if (mine === asked) loading = false;
    }
  }

  async function act(fn: () => Promise<void>) {
    if (busy) return;
    busy = true;
    error = null;
    try {
      await fn();
    } catch (e) {
      error = errorText(e);
    } finally {
      busy = false;
    }
  }

  const loadEvents = (older = false) =>
    act(async () => {
      const found = await backend.server.events(older ? events.at(-1)?.id : undefined);
      events = older ? [...events, ...found] : found;
      moreEvents = found.length === PAGE;
    });

  function open(next: Tab) {
    tab = next;
    error = null;
    stopEditing();
    adding = false;
    if (next === "events") loadEvents();
  }

  onMount(() => {
    refresh();
    const timer = setInterval(() => !loading && refresh(), REFRESH);
    return () => clearInterval(timer);
  });

  // --- Urządzenia ---

  let adding = $state(false);
  let editing = $state<string | null>(null);
  let revoking = $state<string | null>(null);
  let name = $state("");
  let role = $state<Role>("member");
  let allowed = $state<string[]>([]);

  function stopEditing() {
    editing = null;
    revoking = null;
  }

  function edit(d: ServerDevice) {
    revoking = null;
    editing = d.id;
    name = d.name;
    role = d.role;
    allowed = [...d.vaults];
  }

  const saveDevice = (d: ServerDevice) =>
    act(async () => {
      // Uprawnień tego komputera nie zmieniamy, żeby nie stracić dostępu.
      const access = d.id === me ? {} : { role, vaults: role === "admin" ? [] : [...allowed] };
      await backend.server.updateDevice(d.id, { name: name.trim(), ...access });
      stopEditing();
      await refresh();
    });

  const revoke = (d: ServerDevice) =>
    act(async () => {
      await backend.server.revokeDevice(d.id);
      stopEditing();
      await refresh();
    });

  const space = (d: DiskSpace | null) => (d ? t("{free} wolne z {total}", { free: size(d.free), total: size(d.total) }) : t("nieznane"));
  const yesNo = (v: boolean | null | undefined, yes: string, no: string) => (v == null ? t("nieznane") : v ? yes : no);
  const known = (v: number | null | undefined, unit = "") => (v == null ? t("nieznane") : `${v}${unit}`);

  function uptime(o: ServerOverview): string {
    const minutes = Math.max(0, Math.floor((o.now_ms - o.started_ms) / 60_000));
    const [days, hours] = [Math.floor(minutes / 1440), Math.floor((minutes % 1440) / 60)];
    return days > 0 ? `${days} d ${hours} h` : hours > 0 ? `${hours} h ${minutes % 60} min` : `${minutes} min`;
  }

  const deviceName = (id: string) => devices?.find((d) => d.id === id)?.name ?? id;

  function eventDetail(e: ServerEvent): string {
    if (e.kind === "device_revoked") return deviceName(e.detail);
    if (e.kind === "vault_created") return vaultName(e.detail);
    if (e.kind === "device_updated") return deviceName(e.detail.split(" ")[0]);
    if (e.kind === "version_restored") return vaultName(e.detail.split(" ")[0]);
    if (e.detail === "admin" || e.detail === "member") return roleName(e.detail);
    return e.detail;
  }
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && onclose()} />

{#snippet fact(label: string, value: string)}
  <div class="fact"><span class="muted">{label}</span><span>{value}</span></div>
{/snippet}

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="overlay" onclick={onclose}>
  <!-- svelte-ignore a11y_interactive_supports_focus -->
  <div class="dialog" role="dialog" aria-label={t("Serwer")} onclick={(e) => e.stopPropagation()}>
    <nav class="tabs">
      <div class="title">{t("Serwer")}</div>
      {#if isAdmin}
        {#each TABS as t (t.key)}
          <button class="tab" class:active={tab === t.key} onclick={() => open(t.key)}>
            <Icon name={t.icon} size={15} />
            {t.label}
          </button>
        {/each}
      {/if}
    </nav>

    <div class="content">
      <div class="row">
        <span class="title">{isAdmin ? TABS.find((x) => x.key === tab)?.label : t("Połączenie")}</span>
        <span class="spacer"></span>
        <button class="icon-btn" onclick={onclose} title={t("Zamknij")}><Icon name="close" size={14} /></button>
      </div>

      {#if !server}
        <p class="muted">{t("To urządzenie nie jest połączone z serwerem.")}</p>
        <div><button class="btn primary" onclick={onsync}>{t("Połącz z serwerem…")}</button></div>
      {:else if !isAdmin}
        {@render fact(t("Serwer"), server.address)}
        {@render fact(t("To urządzenie"), server.me.name)}
        {@render fact(t("Synchronizacja"), syncLabel(sync))}
        <p class="small muted">{t("Pełny panel jest dostępny tylko na urządzeniu administratora.")}</p>
        <div><button class="btn" onclick={onsync}>{t("Synchronizacja…")}</button></div>
      {:else}
        {#if failure}
          <p class="warn"><Icon name="warning" size={14} /> {failure}</p>
          <p class="small muted">{t("Aktualny stan serwera jest nieznany. Listy mogą być nieaktualne.")}</p>
          <div><button class="btn" disabled={loading} onclick={refresh}>{t("Spróbuj ponownie")}</button></div>
        {/if}
        {#if error}<p class="warn"><Icon name="warning" size={14} /> {error}</p>{/if}

        {#if tab === "overview"}
          {#if overview}
            {#each warnings as w, i (i)}
              <p class="warn"><Icon name="warning" size={14} /> {w}</p>
            {:else}
              <p>{t("Serwer odpowiada i nie zgłasza problemów.")}</p>
            {/each}
            {#if !host}
              <p class="small muted">
                {t("Stan serwera (procesor, pamięć i dyski) jest nieznany, bo nie ma aktualnych danych.")}
              </p>
            {/if}
            {@render fact(t("Sprawdzono"), dateTime(checked))}
            {@render fact(t("Adres"), server.address)}
            {@render fact(t("Wersja"), overview.version)}
            {@render fact(t("Działa od"), uptime(overview))}
            {@render fact(t("To urządzenie"), server.me.name)}
            {@render fact(t("Synchronizacja"), syncLabel(sync))}
            {@render fact(t("Ostatnia od uruchomienia aplikacji"), sync?.status?.synced_ms ? dateTime(sync.status.synced_ms) : t("brak"))}
            {@render fact(t("Miejsce na dane"), space(overview.data_disk))}
            {@render fact(t("Kopia bazy"), dateTime(overview.export_ms))}
            {#if host}
              <h3>{t("Serwer")}</h3>
              <p class="small muted">{t("Dane z {time}, odświeżane co 15 minut", { time: dateTime(host.time_ms) })}</p>
              {@render fact(t("Użycie procesora"), cpuUse(host.cpu))}
              {@render fact(t("Obciążenie (15 min)"), cpuLoad(host.cpu))}
              {@render fact(t("Zajęta pamięć RAM"), memoryUse(host.memory))}
            {/if}
          {:else if !failure}
            <p class="muted">{t("Wczytywanie…")}</p>
          {/if}
          <div><button class="btn" onclick={onsync}>{t("Synchronizacja…")}</button></div>
        {:else if tab === "devices"}
          {#each devices ?? [] as d (d.id)}
            <div class="entry">
              <div class="row">
                <strong>{d.name}</strong>
                {#if d.id === me}<span class="tag">{t("to urządzenie")}</span>{/if}
                <span class="spacer"></span>
                {#if d.revoked_ms === null && editing !== d.id && revoking !== d.id}
                  <button class="btn" disabled={busy} onclick={() => edit(d)}>{t("Zmień…")}</button>
                  {#if d.id !== me}
                    <button class="btn" disabled={busy} onclick={() => ((editing = null), (revoking = d.id))}>{t("Odłącz…")}</button>
                  {/if}
                {/if}
              </div>
              <span class="small muted">
                {#if d.revoked_ms !== null}
                  {t("Odłączone {time}", { time: dateTime(d.revoked_ms) })}
                {:else}
                  {roleName(d.role)}{d.role === "member" ? `: ${d.vaults.map(vaultName).join(", ") || t("brak vaultów")}` : ""}.
                  {t("Ostatnie połączenie: {time}", { time: dateTime(d.last_seen_ms) })}
                {/if}
              </span>
              {#if editing === d.id}
                <input class="input" bind:value={name} maxlength="60" aria-label={t("Nazwa urządzenia")} />
                {#if d.id !== me}
                  <label class="row"><input type="radio" value="member" bind:group={role} /> {t("Zwykłe urządzenie")}</label>
                  {#if role === "member"}
                    {#each vaults ?? [] as v (v.id)}
                      <label class="row nested"><input type="checkbox" value={v.id} bind:group={allowed} /> {v.name}</label>
                    {/each}
                  {/if}
                  <label class="row"><input type="radio" value="admin" bind:group={role} /> {t("Administrator")}</label>
                {/if}
                <div class="row">
                  <button class="btn primary" disabled={busy || !name.trim()} onclick={() => saveDevice(d)}>{t("Zapisz")}</button>
                  <button class="btn" onclick={stopEditing}>{t("Anuluj")}</button>
                </div>
              {:else if revoking === d.id}
                <p class="small">
                  {t("Urządzenie od razu straci dostęp do serwera. Pliki, które już pobrało, na nim zostaną. Żeby je przywrócić, trzeba je sparować od nowa.")}
                </p>
                <div class="row">
                  <button class="btn danger" disabled={busy} onclick={() => revoke(d)}>{t("Odłącz")}</button>
                  <button class="btn" onclick={stopEditing}>{t("Anuluj")}</button>
                </div>
              {/if}
            </div>
          {:else}
            {#if !failure}<p class="muted">{t("Wczytywanie…")}</p>{/if}
          {/each}
          {#if adding}
            <AddDevice vaults={vaults ?? []} />
          {:else if devices}
            <div><button class="btn" onclick={() => (adding = true)}><Icon name="plus" size={13} /> {t("Dodaj urządzenie…")}</button></div>
          {/if}
        {:else if tab === "vaults"}
          {#each vaults ?? [] as v (v.id)}
            <div class="entry">
              <div class="row">
                <strong>{v.name}</strong>
                {#if v.id === vaultId}
                  <span class="tag">{sync?.linked ? t("otwarty i połączony") : t("otwarty, niepołączony")}</span>
                {/if}
              </div>
              <span class="small muted">
                {t("{files}, {size}. Z całą historią: {history}. Utworzono {time}.", { files: filesWord(v.files), size: size(v.bytes), history: size(v.history_bytes), time: dateTime(v.created_ms) })}
              </span>
            </div>
          {:else}
            <p class="muted">{vaults ? t("Na serwerze nie ma jeszcze vaultów.") : failure ? "" : t("Wczytywanie…")}</p>
          {/each}
          <p class="small muted">{t("Otwarty vault dodasz na serwer w oknie synchronizacji. Tam też pobierzesz vault na to urządzenie.")}</p>
          <div><button class="btn" onclick={onsync}>{t("Synchronizacja…")}</button></div>
        {:else if tab === "history"}
          {#if vaults}
            <ServerHistory {vaults} openVault={vaultId} />
          {:else if !failure}
            <p class="muted">{t("Wczytywanie…")}</p>
          {/if}
        {:else if tab === "disks"}
          {#if overview}
            <h3>{t("Miejsce")}</h3>
            {@render fact(t("Dysk z danymi"), space(overview.data_disk))}
            {@render fact(t("Dysk z bazą"), space(overview.state_disk))}
            {@render fact(t("Rezerwa, której serwer nie zajmie"), size(overview.reserve))}
            <h3>{t("Kopia bazy")}</h3>
            {@render fact(t("Ostatnia udana"), dateTime(overview.export_ms))}
            {#if overview.export_error}<p class="warn">{overview.export_error}</p>{/if}
            <p class="small muted">{t("To kopia samej bazy na dysk z danymi. Nie zastępuje kopii plików na osobnym urządzeniu.")}</p>
            <h3>{t("Stan dysków")}</h3>
            {#if host}
              <p class="small muted">{t("Dane z {time}", { time: dateTime(host.time_ms) })}</p>
              {#each host.disks ?? [] as d (d.name)}
                {@render fact(`${d.name}: SMART`, yesNo(d.healthy, t("bez błędu"), t("błąd")))}
                {@render fact(`${d.name}: ${t("temperatura")}`, known(d.temperature_c, "°C"))}
                {@render fact(`${d.name}: ${t("czas pracy")}`, known(d.power_on_hours, " h"))}
                {@render fact(
                  `${d.name}: ${t("sektory przeniesione / oczekujące / nienaprawialne")}`,
                  `${known(d.reallocated)} / ${known(d.pending)} / ${known(d.uncorrectable)}`,
                )}
              {/each}
              {#each host.btrfs ?? [] as b (b.path)}
                {@render fact(`Btrfs ${b.path}: ${t("błędy")}`, known(b.errors))}
                {@render fact(`Btrfs ${b.path}: scrub`, dateTime(b.scrub_started_ms))}
                {@render fact(
                  `Btrfs ${b.path}: ${t("wynik scrub")}`,
                  b.scrub_finished === false ? t("niezakończony") : yesNo(b.scrub_clean, t("bez błędów"), t("błędy")),
                )}
              {/each}
              {#if host.snapshots}
                {#each Object.entries(host.snapshots) as [id, time] (id)}
                  {@render fact(t("Migawka {id}", { id }), dateTime(time))}
                {/each}
              {:else}
                {@render fact(t("Migawki"), t("nieznane"))}
              {/if}
              {#each host.services ?? [] as s (s.name)}
                {@render fact(t("Zadanie {name}", { name: s.name }), `${yesNo(s.ok, t("udane"), t("błąd"))}, ${dateTime(s.finished_ms)}`)}
              {/each}
            {:else}
              <p>{t("Nieznany")}</p>
              <p class="small muted">
                {t("SMART, Btrfs, migawki i kopię SSD (a w Przeglądzie procesor i pamięć) pokazuje opcjonalny skrypt na serwerze. Nie jest zainstalowany albo jego dane mają ponad 30 minut. Twoje powiadomienia o dyskach działają niezależnie od tego panelu.")}
              </p>
            {/if}
          {:else if !failure}
            <p class="muted">{t("Wczytywanie…")}</p>
          {/if}
        {:else}
          {#each events as e (e.id)}
            <div class="entry">
              <span>{EVENTS[e.kind] ?? e.kind}{e.detail ? `: ${eventDetail(e)}` : ""}</span>
              <span class="small muted">{dateTime(e.time_ms)}{e.device_name ? `, ${e.device_name}` : ""}</span>
            </div>
          {:else}
            <p class="muted">{busy ? t("Wczytywanie…") : t("Brak zdarzeń.")}</p>
          {/each}
          {#if moreEvents}
            <div><button class="btn" disabled={busy} onclick={() => loadEvents(true)}>{t("Wczytaj starsze")}</button></div>
          {/if}
        {/if}
      {/if}
    </div>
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
    display: grid;
    grid-template-columns: 180px minmax(0, 1fr);
    width: 900px;
    max-width: calc(100vw - 32px);
    height: 640px;
    max-height: calc(100vh - 48px);
    overflow: hidden;
    border: 1px solid var(--metal-border);
    border-radius: 10px;
    background: var(--surface);
    box-shadow: 0 18px 48px rgba(20, 30, 40, 0.22), 0 2px 8px rgba(20, 30, 40, 0.1);
  }

  .tabs {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 14px 10px;
    overflow: auto;
    border-right: 1px solid var(--line);
    background: var(--metal);
  }

  .tabs .title {
    padding: 0 8px 8px;
  }

  .tab {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 7px 8px;
    border: 1px solid transparent;
    border-radius: 7px;
    background: none;
    color: var(--muted);
    text-align: left;
  }

  .tab:hover {
    color: var(--text);
  }

  .tab.active {
    border-color: var(--line-strong);
    background: var(--surface);
    color: var(--text);
    font-weight: 600;
  }

  .content {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 14px 18px;
    overflow: auto;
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

  .nested {
    padding-left: 22px;
  }

  p {
    margin: 0;
  }

  h3 {
    margin: 8px 0 0;
    font-size: 13px;
  }

  .fact {
    display: flex;
    flex-wrap: wrap;
    justify-content: space-between;
    gap: 4px 16px;
    padding-bottom: 6px;
    border-bottom: 1px solid var(--line);
  }

  .fact span {
    overflow-wrap: anywhere;
  }

  .entry {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding-bottom: 10px;
    border-bottom: 1px solid var(--line);
    overflow-wrap: anywhere;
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

  @media (max-width: 720px) {
    .dialog {
      grid-template-columns: 140px minmax(0, 1fr);
    }
  }

  /* Telefon: okno na cały ekran, zakładki w przewijanym pasku u góry. */
  @media (max-width: 720px) {
    .dialog {
      grid-template-columns: minmax(0, 1fr);
      grid-template-rows: auto minmax(0, 1fr);
      width: 100%;
      max-width: none;
      height: 100%;
      max-height: none;
      padding-top: env(safe-area-inset-top);
      padding-bottom: env(safe-area-inset-bottom);
      border: 0;
      border-radius: 0;
    }

    .tabs {
      flex-direction: row;
      align-items: center;
      padding: 8px;
      overflow-x: auto;
      border-right: 0;
      border-bottom: 1px solid var(--line);
    }

    .tabs > .title,
    .tabs:not(:has(.tab)) {
      display: none;
    }

    .tab {
      flex: none;
      white-space: nowrap;
    }

    .content {
      padding: 12px 16px;
    }
  }
</style>
