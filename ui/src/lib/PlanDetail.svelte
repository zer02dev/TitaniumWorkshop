<script lang="ts">
  import { currencySymbol } from "./settings.svelte";
  import { tick } from "svelte";
  import type { ObjectBase, ObjectData, ObjectPatch } from "./api";
  import Backlinks from "./Backlinks.svelte";
  import Icon from "./Icon.svelte";
  import RichText from "./RichText.svelte";
  import { createEdit } from "./saves.svelte";
  import { getLinkContext } from "./links";
  import {
    PLAN_STATUSES,
    chosen,
    costEstimate,
    formatMoney,
    isTaskGone,
    linkSlug,
    planStatus,
    stepToField,
    steps,
    toNumber,
    variantToField,
    variants,
    type Step,
    type Variant,
  } from "./plans";
  import { statusLabel, taskStatus } from "./tasks";
  import { t } from "./i18n.svelte";

  let {
    plan: incoming,
    tasks,
    slugs,
    busy = false,
    autofocus = false,
    expanded = false,
    ontoggleexpand,
    onsave,
    onremove,
    onclose,
    oncreatetasks,
    onrecorddecision,
  }: {
    plan: ObjectData;
    /** Zadania regionu: do pokazania stanu kroków. */
    tasks: ObjectData[];
    /** Nazwy obiektów z całego projektu: po nich widać, że zadanie usunięto. */
    slugs: Set<string>;
    busy?: boolean;
    autofocus?: boolean;
    expanded?: boolean;
    ontoggleexpand: () => void;
    onsave: (path: string, patch: ObjectPatch, base: ObjectBase) => void;
    onremove: () => void;
    onclose: () => void;
    oncreatetasks: () => void;
    onrecorddecision: () => void;
  } = $props();

  // Podczas edycji zmiany z dysku czekają (zob. createEdit).
  const edit = createEdit(
    () => incoming,
    (path, patch, base) => onsave(path, patch, base),
  );
  const plan = $derived(edit.current);
  const openedId = $derived(plan.id);

  const links = getLinkContext();

  let title = $state("");
  let cost = $state("");
  let time = $state("");
  let vs = $state<Variant[]>([]);
  let st = $state<Step[]>([]);
  let newStep = $state("");
  let confirmDelete = $state(false);
  let titleInput: HTMLInputElement | undefined = $state();

  // Synchronizacja pól tylko przy realnej zmianie planu (nie kasujemy pisanego tekstu).
  let syncedKey = "";
  $effect(() => {
    const key = JSON.stringify([plan.id, plan.title, plan.fields]);
    if (key === syncedKey) return;
    const samePlan = syncedKey.startsWith(`["${plan.id}"`);
    syncedKey = key;
    title = plan.title;
    cost = costEstimate(plan)?.toString() ?? "";
    time = typeof plan.fields.time_estimate === "string" ? plan.fields.time_estimate : "";
    vs = variants(plan);
    st = steps(plan);
    if (!samePlan) {
      confirmDelete = false;
      newStep = "";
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

  const status = $derived(planStatus(plan));
  const pick = $derived(chosen(plan));
  const decision = $derived(linkSlug(typeof plan.fields.decision === "string" ? plan.fields.decision : null));
  const pendingSteps = $derived(st.filter((s) => !s.task).length);
  const taskBySlug = $derived(new Map(tasks.map((t) => [t.slug.toLowerCase(), t])));
  const linkedSteps = $derived(st.filter((s) => s.task && !isTaskGone(s, slugs)).length);
  const doneSteps = $derived(
    st.filter((s) => {
      const t = taskBySlug.get(linkSlug(s.task)?.toLowerCase() ?? "");
      return t && taskStatus(t) === "zrobione";
    }).length,
  );

  function saveTitle() {
    const t = title.trim();
    if (!t) {
      title = plan.title;
      return;
    }
    if (t !== plan.title) edit.save({ title: t });
  }

  function saveEstimates() {
    const n = toNumber(cost);
    const fields: Record<string, unknown> = {};
    if (n !== costEstimate(plan)) fields.cost_estimate = n;
    const t = time.trim() || null;
    if (t !== (typeof plan.fields.time_estimate === "string" ? plan.fields.time_estimate : null)) {
      fields.time_estimate = t;
    }
    if (Object.keys(fields).length > 0) edit.save({ fields });
  }

  function saveVariants() {
    const clean = vs.filter((v) => v.name.trim()).map(variantToField);
    if (JSON.stringify(clean) !== JSON.stringify(variants(plan).map(variantToField))) {
      edit.save({ fields: { variants: clean.length > 0 ? clean : null } });
    }
  }

  function addVariant() {
    vs = [...vs, { name: "", cost: null, pros: "", cons: "", link: "" }];
    tick().then(() => {
      const inputs = document.querySelectorAll<HTMLTextAreaElement>(".variants .v-name");
      inputs[inputs.length - 1]?.focus();
    });
  }

  /** Enter kończy edycję. Nową linię (Shift+Enter) mogą mieć tylko plusy i minusy. */
  function onCellKey(e: KeyboardEvent, multiline: boolean) {
    if (e.key !== "Enter" || e.isComposing || (multiline && e.shiftKey)) return;
    e.preventDefault();
    (e.currentTarget as HTMLElement).blur();
  }

  function removeVariant(i: number) {
    const removed = vs[i];
    vs = vs.filter((_, j) => j !== i);
    const clean = vs.filter((v) => v.name.trim()).map(variantToField);
    // Pusty, niezapisany wiersz: nic nie zmienia się w pliku, więc nie zapisujemy.
    if (JSON.stringify(clean) === JSON.stringify(variants(plan).map(variantToField))) return;
    const fields: Record<string, unknown> = { variants: clean.length > 0 ? clean : null };
    if (removed.name && removed.name === pick) fields.chosen = null;
    edit.save({ fields });
  }

  function choose(name: string) {
    if (!name.trim()) return;
    edit.save({ fields: { chosen: name === pick ? null : name } });
  }

  function saveSteps(next: Step[]) {
    st = next;
    edit.save({ fields: { steps: next.length > 0 ? next.map(stepToField) : null } });
  }

  function addStep() {
    if (!newStep.trim()) return;
    saveSteps([...st, { title: newStep.trim(), task: null }]);
    newStep = "";
  }

  function openTask(link: string | null) {
    const slug = linkSlug(link);
    if (slug) links?.open(slug);
  }
</script>

<!-- Pole, które zawija tekst i rośnie razem z nim (wysokość daje ukryta kopia tekstu). -->
{#snippet textCell(v: Variant, key: "name" | "pros" | "cons", label: string, placeholder: string)}
  <span class="v-cell text-cell" data-text={v[key] || placeholder}>
    <textarea
      class="cell"
      class:v-name={key === "name"}
      rows="1"
      aria-label={label}
      {placeholder}
      bind:value={
        () => v[key],
        (text) => (v[key] = key === "name" ? text.replace(/\s*\n\s*/g, " ") : text)
      }
      onkeydown={(e) => onCellKey(e, key !== "name")}
      onblur={saveVariants}
    ></textarea>
  </span>
{/snippet}

<div use:edit.track class="detail" class:expanded>
  <div class="head">
    <span class="tag">{t("Plan")}</span>
    <span class="head-actions">
      <button class="icon-btn" onclick={ontoggleexpand} title={expanded ? t("Zwiń panel") : t("Rozszerz panel")}>
        <Icon name={expanded ? "collapse" : "expand"} size={15} />
      </button>
      <button class="icon-btn" onclick={onclose} title={t("Zamknij")}><Icon name="close" size={15} /></button>
    </span>
  </div>

  <input
    class="title"
    bind:this={titleInput}
    bind:value={title}
    onblur={saveTitle}
    onkeydown={(e) => {
      if (e.key === "Enter") (e.currentTarget as HTMLInputElement).blur();
      if (e.key === "Escape") {
        title = plan.title;
        (e.currentTarget as HTMLInputElement).blur();
      }
    }}
  />

  <!-- Etap -->
  <div class="stages">
    {#each PLAN_STATUSES as s, i (s.key)}
      {#if s.key === "odrzucone"}<span class="stage-gap"></span>{:else if i > 0}<span class="stage-arrow">›</span>{/if}
      <button
        class="stage"
        class:active={status === s.key}
        class:rejected={s.key === "odrzucone"}
        onclick={() => status !== s.key && edit.save({ status: s.key })}
      >
        <span class="status-dot {s.key}"></span>
        {s.label}
      </button>
    {/each}
  </div>

  <div class="body-area">
    <div class="meta-col">
      <!-- Szacunek -->
      <div class="field">
        <span class="label">{t("Szacunek")}</span>
        <div class="estimates">
          <label class="est">
            <span class="small muted">{t("Koszt")}</span>
            <span class="money">
              <input
                class="input num"
                inputmode="decimal"
                bind:value={cost}
                onblur={saveEstimates}
                placeholder="0"
              />
              <span class="unit">{currencySymbol()}</span>
            </span>
          </label>
          <label class="est">
            <span class="small muted">{t("Czas")}</span>
            <input class="input" bind:value={time} onblur={saveEstimates} placeholder={t("np. 2 weekendy")} />
          </label>
        </div>
      </div>

      <!-- Kroki → zadania -->
      <div class="field">
        <span class="label">
          {t("Kroki do wykonania")}
          {#if linkedSteps > 0}<span class="num muted">{t("{done}/{total} zrobione", { done: doneSteps, total: linkedSteps })}</span>{/if}
        </span>
        <div class="steps">
          {#each st as s, i (i)}
            {#if !isTaskGone(s, slugs)}
              {@const linked = taskBySlug.get(linkSlug(s.task)?.toLowerCase() ?? "")}
              <div class="step">
                {#if s.task}
                  <button class="step-link" onclick={() => openTask(s.task)} title={t("Otwórz zadanie")}>
                    <span class="status-dot {linked ? taskStatus(linked) : ''}"></span>
                    <span class="step-title" class:done={linked && taskStatus(linked) === "zrobione"}>{s.title}</span>
                    <span class="small muted">{linked ? statusLabel(taskStatus(linked)) : t("zadanie")}</span>
                  </button>
                {:else}
                  <span class="step-plain">
                    <span class="bullet"></span>
                    <span class="step-title">{s.title}</span>
                  </span>
                  <button class="icon-btn small-btn" title={t("Usuń krok")} onclick={() => saveSteps(st.filter((_, j) => j !== i))}>
                    <Icon name="close" size={12} />
                  </button>
                {/if}
              </div>
            {/if}
          {/each}
          <form
            class="add-step"
            onsubmit={(e) => {
              e.preventDefault();
              addStep();
            }}
          >
            <Icon name="plus" size={13} />
            <input bind:value={newStep} placeholder={t("Dodaj krok")} />
          </form>
        </div>
        {#if pendingSteps > 0}
          <button class="btn" disabled={busy} onclick={oncreatetasks}>
            <Icon name="task" size={14} />
            {t("Utwórz zadania ({n})", { n: pendingSteps })}
          </button>
        {/if}
      </div>

      <!-- Decyzja -->
      <div class="field">
        <span class="label">{t("Decyzja")}</span>
        {#if decision}
          <button class="decision-link" onclick={() => links?.open(decision)}>
            <Icon name="assumption" size={13} />
            {t("Zapisana w założeniach regionu")}
          </button>
        {:else if pick}
          <div class="small muted">{t("Wybrany wariant:")} <strong class="chosen-name">{pick}</strong></div>
          <button class="btn" disabled={busy} onclick={onrecorddecision}>
            <Icon name="assumption" size={14} />
            {t("Zapisz decyzję w założeniach")}
          </button>
        {:else}
          <span class="small faint">{t("Wybierz wariant w tabeli, żeby zapisać decyzję.")}</span>
        {/if}
      </div>
    </div>

    <div class="main-col">
      <!-- Warianty -->
      <div class="field">
        <span class="label">{t("Warianty do porównania")}</span>
        <div class="variants">
          {#if vs.length > 0}
            <div class="v-row v-head">
              <span></span><span>{t("Wariant")}</span><span>{t("Koszt")}</span><span>{t("Plusy")}</span><span>{t("Minusy")}</span><span>{t("Link")}</span><span></span>
            </div>
          {/if}
          {#each vs as v, i (i)}
            <div class="v-row" class:picked={v.name && v.name === pick}>
              <button
                class="pick"
                class:on={v.name && v.name === pick}
                title={v.name === pick ? t("Odznacz wybór") : t("Wybierz ten wariant")}
                onclick={() => choose(v.name)}
              >
                {#if v.name && v.name === pick}<Icon name="check" size={12} />{/if}
              </button>
              {@render textCell(v, "name", t("Wariant"), t("Nazwa"))}
              <label class="v-cell">
                <input
                  class="cell num"
                  inputmode="decimal"
                  aria-label={t("Koszt")}
                  value={v.cost ?? ""}
                  onchange={(e) => {
                    v.cost = toNumber((e.currentTarget as HTMLInputElement).value);
                    saveVariants();
                  }}
                  placeholder={currencySymbol()}
                />
              </label>
              {@render textCell(v, "pros", t("Plusy"), "+")}
              {@render textCell(v, "cons", t("Minusy"), "–")}
              <span class="v-cell link-cell">
                <input class="cell" bind:value={v.link} onblur={saveVariants} placeholder="https://" />
                {#if /^https?:\/\//.test(v.link)}
                  <a href={v.link} target="_blank" rel="noreferrer" title={t("Otwórz link")}><Icon name="link" size={13} /></a>
                {/if}
              </span>
              <button class="icon-btn small-btn" title={t("Usuń wariant")} onclick={() => removeVariant(i)}>
                <Icon name="close" size={12} />
              </button>
            </div>
          {/each}
          <button class="add-variant" onclick={addVariant}>
            <Icon name="plus" size={13} /> {t("Dodaj wariant")}
          </button>
        </div>
      </div>

      <!-- Research -->
      <div class="field grow">
        <span class="label">{t("Notatka / research")}</span>
        {#key plan.id}
          <RichText
            path={plan.path}
            id={plan.id}
            source={plan.body}
            placeholder={t("Cel, ustalenia, linki z forów… wpisz [[ żeby podlinkować")}
            onsave={edit.saveBody}
          />
        {/key}
      </div>
    </div>
  </div>

  <Backlinks slug={plan.slug} />

  <div class="footer">
    <code class="path faint" title={plan.path}>{plan.path}</code>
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
</div>

<style>
  .detail {
    display: flex;
    flex-direction: column;
    gap: 14px;
    height: 100%;
    padding: 14px 16px;
  }

  .expanded {
    padding: 18px 24px;
  }

  .head,
  .footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
  }

  .head-actions {
    display: flex;
    gap: 2px;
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
    flex-shrink: 0;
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

  .small-btn {
    width: 22px;
    height: 22px;
  }

  .title {
    width: 100%;
    padding: 4px 6px;
    margin: -4px -6px;
    border: 1px solid transparent;
    border-radius: 6px;
    background: none;
    font-size: 17px;
    font-weight: 650;
  }

  .expanded .title {
    font-size: 20px;
  }

  .title:hover {
    border-color: var(--line);
  }

  .title:focus {
    outline: none;
    border-color: var(--accent);
    box-shadow: 0 0 0 3px var(--accent-soft);
  }

  /* Etapy */

  .stages {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px;
  }

  .stage {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 4px 9px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--surface);
    color: var(--muted);
  }

  .stage:hover {
    border-color: var(--line-strong);
    color: var(--text);
  }

  .stage.active {
    border-color: var(--metal-border);
    background: var(--metal);
    box-shadow: var(--metal-highlight);
    color: var(--text);
    font-weight: 600;
  }

  .stage.rejected:not(.active) {
    border-style: dashed;
  }

  .stage-arrow {
    color: var(--faint);
  }

  .stage-gap {
    flex: 1;
  }

  /* Układ */

  .body-area,
  .meta-col,
  .main-col {
    display: flex;
    flex-direction: column;
    gap: 16px;
  }

  .body-area {
    flex: 1;
    min-height: 0;
  }

  .main-col {
    flex: 1;
    min-height: 0;
  }

  .expanded .body-area {
    display: grid;
    grid-template-columns: 290px minmax(0, 1fr);
    gap: 28px;
  }

  /* Wysoka tabela wydłuża panel, a długa notatka przewija się w swoim polu. */
  .detail.expanded {
    height: auto;
    min-height: 100%;
  }

  .expanded .body-area,
  .expanded .main-col {
    min-height: auto;
  }

  .expanded .field.grow {
    flex: 1 0 200px;
    min-height: 0;
  }

  .expanded .meta-col {
    padding-right: 28px;
    border-right: 1px solid var(--line);
  }

  /* W wąskim panelu: najpierw warianty i notatka, potem reszta,
     a całość przewija się w panelu (bez ściskania do jego wysokości). */
  .detail:not(.expanded) {
    height: auto;
  }

  .detail:not(.expanded) .body-area,
  .detail:not(.expanded) .main-col {
    flex: none;
  }

  .detail:not(.expanded) .main-col {
    order: -1;
  }

  .field {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .field.grow {
    flex: 1;
    min-height: 200px;
  }

  .label {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 11px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--faint);
  }

  .label .num {
    text-transform: none;
    letter-spacing: 0;
    font-weight: 500;
  }

  /* Szacunek */

  .estimates {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 8px;
  }

  .est {
    display: flex;
    flex-direction: column;
    gap: 3px;
  }

  .money {
    position: relative;
    display: flex;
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

  /* Kroki */

  .steps {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .step {
    display: flex;
    align-items: center;
    gap: 6px;
    min-height: 26px;
  }

  .step-link,
  .step-plain {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 3px 4px;
    border: 1px solid transparent;
    border-radius: 5px;
    background: none;
    text-align: left;
  }

  .step-link:hover {
    border-color: var(--line-strong);
    background: var(--surface-sunken);
  }

  .step-title {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .step-title.done {
    color: var(--faint);
    text-decoration: line-through;
  }

  .bullet {
    width: 8px;
    height: 8px;
    border: 1.5px dashed var(--faint);
    border-radius: 50%;
    flex-shrink: 0;
  }

  .add-step {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 3px 4px;
    color: var(--faint);
  }

  .add-step input {
    flex: 1;
    border: none;
    background: none;
    padding: 2px 0;
  }

  .add-step input:focus {
    outline: none;
  }

  .field > .btn {
    align-self: flex-start;
  }

  .decision-link {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    align-self: flex-start;
    padding: 3px 8px;
    border: 1px solid var(--metal-border);
    border-radius: 6px;
    background: var(--metal);
    box-shadow: var(--metal-highlight);
    color: var(--accent);
    font-weight: 550;
  }

  .chosen-name {
    color: var(--text);
  }

  /* Warianty */

  .variants {
    display: flex;
    flex-direction: column;
    border: 1px solid var(--line-strong);
    border-radius: 7px;
    overflow-x: auto;
  }

  .v-row {
    min-width: 520px;
    display: grid;
    grid-template-columns: 30px minmax(110px, 1.3fr) 90px minmax(90px, 1.4fr) minmax(90px, 1.4fr) minmax(70px, 1fr) 30px;
    align-items: stretch;
    border-bottom: 1px solid var(--line);
    background: var(--surface);
  }

  .v-head {
    background: var(--metal);
    box-shadow: var(--metal-highlight);
    font-size: 11.5px;
    font-weight: 600;
    color: var(--metal-ink);
  }

  .v-head span {
    padding: 5px 6px;
  }

  .v-row.picked {
    background: #eef6f0;
  }

  /* W wysokim wierszu przyciski zostają przy pierwszej linii tekstu. */
  .v-row > .pick {
    margin-top: 8px;
  }

  .v-row > .small-btn {
    margin-top: 5px;
  }

  .pick {
    justify-self: center;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 16px;
    height: 16px;
    padding: 0;
    border: 1.5px solid var(--metal-border);
    border-radius: 50%;
    background: var(--surface);
    color: #fff;
  }

  .pick:hover {
    border-color: #4c8a5f;
  }

  .pick.on {
    border-color: #4c8a5f;
    background: #4c8a5f;
  }

  .v-cell {
    min-width: 0;
    border-left: 1px solid var(--line);
  }

  .v-cell:has(.cell:focus) {
    background: var(--surface);
    box-shadow: inset 0 0 0 2px var(--accent-soft);
  }

  .cell {
    width: 100%;
    min-width: 0;
    padding: 6px;
    border: none;
    background: transparent;
  }

  .cell:focus {
    outline: none;
  }

  .text-cell {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
  }

  .text-cell::after {
    content: attr(data-text) " ";
    visibility: hidden;
  }

  .text-cell > textarea {
    resize: none;
    overflow: hidden;
  }

  .text-cell::after,
  .text-cell > textarea {
    grid-area: 1 / 1;
    padding: 6px;
    font: inherit;
    color: inherit;
    letter-spacing: inherit;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }

  .cell.num {
    text-align: right;
  }

  .link-cell {
    display: flex;
    align-items: flex-start;
  }

  .link-cell a {
    display: inline-flex;
    padding: 9px 6px 0;
    color: var(--accent);
  }

  .add-variant {
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 7px 10px;
    border: none;
    background: var(--surface);
    color: var(--muted);
    text-align: left;
  }

  .add-variant:hover {
    color: var(--text);
    background: var(--surface-sunken);
  }

  .path {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 11px;
  }

  .confirm {
    display: flex;
    gap: 6px;
    flex-shrink: 0;
  }
</style>
