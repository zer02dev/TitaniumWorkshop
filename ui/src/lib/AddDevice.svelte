<script lang="ts">
  // Jednorazowy kod dla nowego urządzenia.
  import { backend } from "./api";
  import Icon from "./Icon.svelte";
  import type { Role, ServerVault } from "./sync";
  import { errorText, locale, t } from "./i18n.svelte";

  let { vaults }: { vaults: ServerVault[] } = $props();

  let role = $state<Role>("member");
  let allowed = $state<string[]>([]);
  let code = $state.raw<{ code: string; expires_ms: number; qr: string } | null>(null);
  let copied = $state(false);
  let busy = $state(false);
  let error = $state<string | null>(null);

  async function create() {
    busy = true;
    error = null;
    copied = false;
    code = null;
    try {
      code = await backend.sync.createCode(role, role === "admin" ? [] : [...allowed]);
    } catch (e) {
      error = errorText(e);
    } finally {
      busy = false;
    }
  }

  async function copy() {
    if (!code) return;
    try {
      await navigator.clipboard.writeText(code.code);
      copied = true;
    } catch (e) {
      error = t("Nie udało się skopiować: {error}", { error: errorText(e) });
    }
  }

  const time = (ms: number) => new Date(ms).toLocaleTimeString(locale(), { hour: "2-digit", minute: "2-digit" });
</script>

<div class="form">
  <label class="option">
    <input type="radio" value="member" bind:group={role} /> {t("Zwykłe urządzenie: tylko wybrane vaulty")}
  </label>
  {#if role === "member"}
    {#each vaults as v (v.id)}
      <label class="option nested"><input type="checkbox" value={v.id} bind:group={allowed} /> {v.name}</label>
    {:else}
      <p class="small muted nested">{t("Na serwerze nie ma jeszcze vaultów.")}</p>
    {/each}
  {/if}
  <label class="option">
    <input type="radio" value="admin" bind:group={role} /> {t("Administrator: wszystkie vaulty i zarządzanie serwerem")}
  </label>
  <div>
    <button class="btn primary" disabled={busy || (role === "member" && allowed.length === 0)} onclick={create}>
      {t("Utwórz kod")}
    </button>
  </div>
  {#if error}<p class="small error">{error}</p>{/if}
  {#if code}
    <div class="qr-row">
      <!-- SVG z Rusta (crate qrcode), bez treści od użytkownika. -->
      <div class="qr" aria-label={t("Kod QR z kodem parowania")}>{@html code.qr}</div>
      <p class="small muted">
        {t("Na telefonie otwórz Synchronizacja → Zeskanuj kod QR i skieruj aparat na ten ekran. Kod pokazuje się tylko tutaj: nie drukuj go i nie rób mu zdjęcia.")}
      </p>
    </div>
    <code>{code.code}</code>
    <div class="option">
      <button class="btn" onclick={copy}><Icon name="copy" size={13} /> {copied ? t("Skopiowano") : t("Kopiuj kod")}</button>
      <span class="small muted">{t("Ważny do {time}, tylko raz. Wklej go wyłącznie na nowym urządzeniu.", { time: time(code.expires_ms) })}</span>
    </div>
  {/if}
</div>

<style>
  .form {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .option {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .nested {
    padding-left: 22px;
  }

  p {
    margin: 0;
  }

  .error {
    color: var(--danger);
  }

  .qr-row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 14px;
  }

  .qr {
    flex: none;
    width: 200px;
    height: 200px;
    padding: 6px;
    border-radius: 8px;
    /* Kod QR czyta się tylko jako ciemne na jasnym, także w ciemnym motywie. */
    background: #fff;
  }

  .qr :global(svg) {
    display: block;
    width: 100%;
    height: 100%;
  }

  .qr-row p {
    flex: 1;
    min-width: 180px;
  }

  code {
    padding: 8px 10px;
    border: 1px solid var(--line-strong);
    border-radius: 6px;
    font-size: 12px;
    overflow-wrap: anywhere;
    user-select: all;
  }
</style>
