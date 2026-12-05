<script lang="ts">
  import { currencySymbol } from "./settings.svelte";
  // Panel edycji założenia (wysuwany z prawej strony).
  import { tick } from "svelte";
  import type { ObjectBase, ObjectData, ObjectPatch } from "./api";
  import Backlinks from "./Backlinks.svelte";
  import Icon from "./Icon.svelte";
  import RichText from "./RichText.svelte";
  import { createEdit } from "./saves.svelte";
  import { getLinkContext } from "./links";
  import { KINDS, STATUSES, amountInText, kindOf } from "./assumptions";
  import { formatMoney, linkSlug, toNumber } from "./plans";
  import { t } from "./i18n.svelte";

  let {
    assumption: incoming,
    supersededTitle = null,
    autofocus = false,
    onsave,
    onsupersede,
    onremove,
    onclose,
  }: {
    assumption: ObjectData;
    /** Tytuł założenia, które to zastępuje (gdy jest w tej samej liście). */
    supersededTitle?: string | null;
    autofocus?: boolean;
    onsave: (path: string, patch: ObjectPatch, base: ObjectBase) => void;
    /** Nowa wersja założenia. `original` to brzmienie i limit z chwili otwarcia panelu:
     *  stara wersja wraca do nich i dostaje status "zmienione". */
    onsupersede: (
      changes: { title: string; budget: number | null },
      original: { title: string; budget: number | null },
    ) => Promise<void>;
    onremove: () => void;
    onclose: () => void;
  } = $props();

  // Podczas edycji zmiany z dysku czekają (zob. createEdit).
  const edit = createEdit(
    () => incoming,
    (path, patch, base) => onsave(path, patch, base),
  );
  const assumption = $derived(edit.current);
  const openedId = $derived(assumption.id);

  const links = getLinkContext();

  let title = $state("");
  let budget = $state("");
  let decided = $state("");
  let confirmDelete = $state(false);
  // "Zmień założenie": formularz nowej wersji
  let revising = $state(false);
  let revTitle = $state("");
  let revBudget = $state("");
  let revSaving = $state(false);
  /** Limit w formularzu wpisany ręcznie: wtedy nie nadpisujemy go kwotą z tytułu. */
  let revBudgetTouched = $state(false);
  let titleInput: HTMLInputElement | undefined = $state();
  /** Brzmienie i limit z chwili otwarcia panelu: punkt odniesienia dla nowej wersji
   *  (gdy ktoś najpierw poprawi tytuł na górze, a potem kliknie "Zmień założenie"). */
  let original = $state<{ title: string; budget: number | null }>({ title: "", budget: null });

  let syncedKey = "";
  $effect(() => {
    const key = JSON.stringify([assumption.id, assumption.title, assumption.fields]);
    if (key === syncedKey) return;
    const same = syncedKey.startsWith(`["${assumption.id}"`);
    syncedKey = key;
    title = assumption.title;
    budget = toNumber(assumption.fields.budget)?.toString() ?? "";
    decided = typeof assumption.fields.decided === "string" ? assumption.fields.decided.slice(0, 10) : "";
    if (!same) {
      confirmDelete = false;
      revising = false;
      original = { title: assumption.title, budget: toNumber(assumption.fields.budget) };
    }
  });

  $effect(() => {
    // Kolejny nowy obiekt może się otworzyć w tym samym panelu.
    void openedId;
    const input = titleInput;
    if (autofocus && input) {
      tick().then(() => {
        input.focus();
        input.select();
      });
    }
  });

  const kind = $derived(kindOf(assumption));
  const status = $derived(assumption.status ?? "aktywne");
  const supersedes = $derived(
    linkSlug(typeof assumption.fields.supersedes === "string" ? assumption.fields.supersedes : null),
  );

  function startRevision() {
    revTitle = assumption.title;
    revBudget = toNumber(assumption.fields.budget)?.toString() ?? "";
    revBudgetTouched = false;
    revising = true;
  }

  // W formularzu nowej wersji limit podąża za kwotą w brzmieniu ("… 30 000 zł").
  $effect(() => {
    const t = revTitle;
    if (!revising || revBudgetTouched || kindOf(assumption) !== "ograniczenie") return;
    const a = amountInText(t);
    if (a !== null) revBudget = String(a);
  });

  const revBudgetValue = $derived.by(() => {
    const n = toNumber(revBudget);
    return n !== null && n > 0 ? n : null;
  });
  /** Nowa wersja ma sens tylko, gdy coś się zmieniło względem stanu z otwarcia panelu. */
  const revChanged = $derived(
    !!revTitle.trim() && (revTitle.trim() !== original.title || revBudgetValue !== original.budget),
  );
  /** Tytuł zmieniony na górze od otwarcia panelu (zapisany w tym samym założeniu). */
  const editedInPlace = $derived(
    status === "aktywne" && original.title !== "" && assumption.title !== original.title,
  );

  async function saveRevision() {
    if (!revChanged || revSaving) return;
    revSaving = true;
    try {
      await onsupersede({ title: revTitle.trim(), budget: revBudgetValue }, $state.snapshot(original));
    } finally {
      revSaving = false;
    }
  }

  function saveTitle() {
    const t = title.trim();
    if (!t) {
      title = assumption.title;
      return;
    }
    if (t === assumption.title) return;
    // Ograniczenie z kwotą w nazwie: limit w Budżecie ustawia się na tę kwotę.
    const a = kindOf(assumption) === "ograniczenie" ? amountInText(t) : null;
    if (a !== null && a !== toNumber(assumption.fields.budget)) {
      budget = String(a);
      edit.save({ title: t, fields: { budget: a } });
    } else {
      edit.save({ title: t });
    }
  }

  /** Kwota w nazwie różna od limitu: pokazujemy i pozwalamy wyrównać. */
  const mismatch = $derived.by(() => {
    if (kindOf(assumption) !== "ograniczenie") return null;
    const inTitle = amountInText(assumption.title);
    const limit = toNumber(assumption.fields.budget);
    return inTitle !== null && limit !== null && inTitle !== limit ? { inTitle, limit } : null;
  });

  function saveBudget() {
    const n = toNumber(budget);
    const next = n !== null && n > 0 ? n : null;
    if (next !== toNumber(assumption.fields.budget)) edit.save({ fields: { budget: next } });
  }

  function saveDecided() {
    const before = typeof assumption.fields.decided === "string" ? assumption.fields.decided.slice(0, 10) : "";
    if (decided !== before) edit.save({ fields: { decided: decided || null } });
  }
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && !(e.target instanceof Element && e.target.closest("input, .ProseMirror")) && onclose()} />

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="overlay" onclick={onclose}>
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <aside use:edit.track class="drawer" onclick={(e) => e.stopPropagation()}>
    <div class="head">
      <span class="tag">{t("Założenie")}</span>
      <button class="icon-btn" onclick={onclose} title={t("Zamknij")}><Icon name="close" size={15} /></button>
    </div>

    <input
      class="title"
      bind:this={titleInput}
      bind:value={title}
      onblur={saveTitle}
      onkeydown={(e) => {
        if (e.key === "Enter") (e.currentTarget as HTMLInputElement).blur();
        if (e.key === "Escape") {
          title = assumption.title;
          (e.currentTarget as HTMLInputElement).blur();
        }
      }}
    />

    {#if editedInPlace && !revising}
      <div class="inplace small">
        <Icon name="restore" size={13} />
        <span>
          {t("Zmieniłeś brzmienie z „{title}”. Jeśli to zmiana założenia, a nie poprawka literówki, zapisz ją jako nową wersję: poprzednia zostanie w historii.", { title: original.title })}
        </span>
        <button class="btn" onclick={startRevision}>{t("Zapisz jako nową wersję")}</button>
      </div>
    {/if}

    {#if revising}
      <form
        class="revision"
        onsubmit={(e) => {
          e.preventDefault();
          saveRevision();
        }}
      >
        <div class="rev-head">
          <Icon name="restore" size={14} />
          <span>{t("Nowa wersja założenia")}</span>
        </div>
        <p class="small muted">
          {t("Poprzednia wersja („{title}”) zostanie w historii ze statusem „Zmienione”, a nowa będzie na nią wskazywać.", { title: original.title })}
        </p>
        <label class="field">
          <span class="small muted">{t("Nowe brzmienie")}</span>
          <!-- svelte-ignore a11y_autofocus -->
          <input class="input" bind:value={revTitle} autofocus />
        </label>
        {#if kind === "ograniczenie"}
          <label class="field">
            <span class="small muted">{t("Limit liczony w module Budżet")}</span>
            <span class="money">
              <input
                class="input num"
                inputmode="decimal"
                bind:value={revBudget}
                oninput={() => (revBudgetTouched = true)}
                placeholder={t("np. 18000")}
              />
              <span class="unit">{currencySymbol()}</span>
            </span>
          </label>
        {/if}
        <div class="rev-actions">
          {#if !revChanged}<span class="small faint">{t("Zmień brzmienie albo limit, żeby zapisać.")}</span>{/if}
          <button type="button" class="btn" onclick={() => (revising = false)}>{t("Anuluj")}</button>
          <button type="submit" class="btn primary" disabled={!revChanged || revSaving}>
            {revSaving ? t("Zapisywanie…") : t("Zapisz nową wersję")}
          </button>
        </div>
      </form>
    {/if}

    <div class="field">
      <span class="label">{t("Rodzaj")}</span>
      <div class="chips">
        {#each KINDS as k (k.key)}
          <button class="chip" class:active={kind === k.key} onclick={() => kind !== k.key && edit.save({ fields: { kind: k.key } })}>
            {k.label}
          </button>
        {/each}
      </div>
    </div>

    <div class="field">
      <span class="label">{t("Status")}</span>
      <div class="chips">
        {#each STATUSES as s (s.key)}
          <button class="chip st-{s.key}" class:active={status === s.key} onclick={() => status !== s.key && edit.save({ status: s.key })}>
            {s.label}
          </button>
        {/each}
      </div>
    </div>

    {#if kind === "ograniczenie"}
      <label class="field">
        <span class="label">{t("Limit liczony w module Budżet")}</span>
        <span class="money">
          <input class="input num" inputmode="decimal" bind:value={budget} onblur={saveBudget} placeholder={t("np. 15000")} />
          <span class="unit">{currencySymbol()}</span>
        </span>
        <span class="small faint">
          {t("Ta liczba (nie nazwa) jest porównywana z wydatkami. Kwota wpisana w nazwę ustawia ją automatycznie.")}
        </span>
      </label>
      {#if mismatch}
        <div class="mismatch small">
          <Icon name="warning" size={13} />
          <span>
            {t("W nazwie jest {inTitle}, a limit wynosi {limit}.", { inTitle: formatMoney(mismatch.inTitle), limit: formatMoney(mismatch.limit) })}
          </span>
          <button class="btn" onclick={() => ((budget = String(mismatch.inTitle)), edit.save({ fields: { budget: mismatch.inTitle } }))}>
            {t("Ustaw limit {amount}", { amount: formatMoney(mismatch.inTitle) })}
          </button>
        </div>
      {/if}
    {/if}

    {#if kind === "decyzja"}
      <label class="field">
        <span class="label">{t("Data decyzji")}</span>
        <input class="input date" type="date" bind:value={decided} onchange={saveDecided} />
      </label>
    {/if}

    {#if supersedes}
      <div class="history small">
        <Icon name="restore" size={13} />
        {t("Zastępuje wcześniejsze założenie:")}
        <button class="link" onclick={() => links?.open(supersedes)}>{supersededTitle ?? supersedes}</button>
      </div>
    {/if}

    <div class="field grow">
      <span class="label">{t("Uzasadnienie i szczegóły")}</span>
      {#key assumption.id}
        <RichText
          path={assumption.path}
          id={assumption.id}
          source={assumption.body}
          placeholder={t("Dlaczego tak? Jakie były opcje? Co z tego wynika?")}
          onsave={edit.saveBody}
        />
      {/key}
    </div>

    <Backlinks slug={assumption.slug} />


    <div class="footer">
      {#if status === "aktywne" && !revising}
        <button class="btn" onclick={startRevision} title={t("Zapisuje nową wersję; ta zostaje w historii jako Zmienione")}>
          <Icon name="restore" size={13} /> {t("Zmień założenie")}
        </button>
      {:else}
        <span></span>
      {/if}
      {#if confirmDelete}
        <span class="confirm">
          <button class="btn danger" onclick={onremove}>{t("Usuń")}</button>
          <button class="btn" onclick={() => (confirmDelete = false)}>{t("Anuluj")}</button>
        </span>
      {:else}
        <button class="icon-btn" title={t("Przenieś do kosza")} onclick={() => (confirmDelete = true)}>
          <Icon name="trash" size={15} />
        </button>
      {/if}
    </div>
  </aside>
</div>

<style>
  .overlay {
    position: fixed;
    inset: 0;
    z-index: 70;
    display: flex;
    justify-content: flex-end;
    background: rgba(30, 37, 43, 0.22);
  }

  .drawer {
    display: flex;
    flex-direction: column;
    gap: 14px;
    width: 480px;
    max-width: 100vw;
    height: 100%;
    overflow-y: auto;
    padding: 16px 18px;
    border-left: 1px solid var(--metal-border);
    background: var(--surface);
    box-shadow: -12px 0 40px rgba(20, 30, 40, 0.18);
  }

  .head,
  .footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
  }

  .footer {
    padding-top: 10px;
    border-top: 1px solid var(--line);
  }

  .icon-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 26px;
    height: 26px;
    border: 1px solid transparent;
    border-radius: 6px;
    background: none;
    color: var(--muted);
  }

  .icon-btn:hover {
    border-color: var(--line-strong);
    background: var(--surface-sunken);
    color: var(--text);
  }

  .title {
    width: 100%;
    padding: 4px 6px;
    margin: -4px -6px;
    border: 1px solid transparent;
    border-radius: 6px;
    background: none;
    font-size: 18px;
    font-weight: 650;
  }

  .title:hover {
    border-color: var(--line);
  }

  .title:focus {
    outline: none;
    border-color: var(--accent);
    box-shadow: 0 0 0 3px var(--accent-soft);
  }

  .field {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .field.grow {
    flex: 1;
    min-height: 220px;
  }

  .label {
    font-size: 11px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--faint);
  }

  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
  }

  .chip {
    padding: 4px 10px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--surface);
    color: var(--muted);
    font-size: 12.5px;
  }

  .chip:hover {
    border-color: var(--line-strong);
    color: var(--text);
  }

  .chip.active {
    border-color: var(--metal-border);
    background: var(--metal);
    box-shadow: var(--metal-highlight);
    color: var(--text);
    font-weight: 600;
  }

  .chip.st-zmienione.active {
    color: #8a5a14;
  }

  .chip.st-porzucone.active {
    color: var(--danger);
  }

  .money {
    position: relative;
    display: flex;
    width: 180px;
  }

  .money .input {
    padding-right: 26px;
    text-align: right;
  }

  .unit {
    position: absolute;
    right: 8px;
    top: 50%;
    transform: translateY(-50%);
    color: var(--faint);
    font-size: 12px;
  }

  .date {
    width: auto;
    align-self: flex-start;
  }

  .history {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 6px 10px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--surface-sunken);
    color: var(--muted);
  }

  .link {
    border: none;
    background: none;
    padding: 0;
    color: var(--accent);
    font-weight: 550;
  }

  .confirm {
    display: flex;
    gap: 6px;
  }

  .inplace {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px 8px;
    padding: 8px 10px;
    border: 1px solid var(--metal-border);
    border-left: 3px solid var(--accent);
    border-radius: 6px;
    background: var(--surface-sunken);
    color: var(--muted);
  }

  .inplace span {
    flex: 1;
    min-width: 200px;
  }

  .inplace .btn {
    padding: 3px 9px;
    font-size: 12px;
  }

  .mismatch {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px 8px;
    padding: 8px 10px;
    border: 1px solid #e7d3b0;
    border-radius: 6px;
    background: #fbf3e4;
    color: #8a5a14;
  }

  .mismatch .btn {
    padding: 3px 9px;
    font-size: 12px;
  }

  .revision {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 12px 14px;
    border: 1px solid var(--metal-border);
    border-left: 3px solid var(--accent);
    border-radius: 8px;
    background: var(--surface-sunken);
  }

  .revision p {
    margin: 0;
  }

  .rev-head {
    display: flex;
    align-items: center;
    gap: 7px;
    font-weight: 650;
    color: var(--metal-ink);
  }

  .rev-actions {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 8px;
  }

  .rev-actions .faint {
    margin-right: auto;
  }
</style>
