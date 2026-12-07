<script lang="ts">
  import { tick } from "svelte";
  import { backend, type ObjectBase, type ObjectData, type ObjectPatch, type ObjectRef } from "./api";
  import Backlinks from "./Backlinks.svelte";
  import Icon from "./Icon.svelte";
  import PlacePhoto from "./PlacePhoto.svelte";
  import Thumb from "./Thumb.svelte";
  import RichText from "./RichText.svelte";
  import { getLinkContext } from "./links";
  import { createEdit } from "./saves.svelte";
  import { partStatusLabel } from "./parts";
  import {
    STORAGE_KINDS,
    codeError,
    kindLabel,
    normalizeCode,
    parentSlug,
    placeCode,
    placePath,
    placePhoto,
  } from "./storage";
  import { errorText, t } from "./i18n.svelte";

  let {
    place: incoming,
    places,
    regionTitle,
    autofocus = false,
    expanded = false,
    ontoggleexpand,
    onopen,
    onsave,
    onremove,
    onclose,
  }: {
    place: ObjectData;
    /** Wszystkie miejsca projektu (rodzic, zawartość, ścieżka). */
    places: ObjectData[];
    regionTitle: (slug: string | null) => string | null;
    autofocus?: boolean;
    expanded?: boolean;
    ontoggleexpand: () => void;
    /** Otwiera inne miejsce. */
    onopen: (place: ObjectData) => void;
    onsave: (path: string, patch: ObjectPatch, base: ObjectBase) => void;
    onremove: () => void;
    onclose: () => void;
  } = $props();

  const edit = createEdit(
    () => incoming,
    (path, patch, base) => onsave(path, patch, base),
  );
  const place = $derived(edit.current);
  const openedId = $derived(place.id);
  const links = getLinkContext();

  let title = $state("");
  let code = $state("");
  let codeProblem = $state<string | null>(null);
  let confirmDelete = $state(false);
  let titleInput: HTMLInputElement | undefined = $state();
  let refs = $state<ObjectRef[]>([]);

  let syncedKey = "";
  $effect(() => {
    const key = JSON.stringify([place.id, place.title, place.fields]);
    if (key === syncedKey) return;
    const same = syncedKey.startsWith(`["${place.id}"`);
    syncedKey = key;
    title = place.title;
    code = placeCode(place);
    codeProblem = null;
    if (!same) confirmDelete = false;
  });

  $effect(() => {
    void openedId;
    const input = titleInput;
    if (autofocus && input) {
      tick().then(() => {
        input.focus();
        input.select();
      });
    }
  });

  // Co linkuje do miejsca: części z tej listy to jego zawartość.
  $effect(() => {
    const project = links?.project();
    void links?.version();
    const slug = place.slug;
    if (!project) return;
    backend.backlinks(project, slug).then(
      (r) => {
        if (slug === place.slug) refs = r;
      },
      () => (refs = []),
    );
  });

  const mySlug = $derived(place.slug.toLowerCase());
  const children = $derived(places.filter((p) => parentSlug(p) === mySlug && p.id !== place.id));
  const parts = $derived(refs.filter((r) => r.object_type === "part"));
  const trail = $derived(placePath(place, places).slice(0, -1));

  /** Miejsca, w których to może stać: bez niego samego i bez tego, co w nim leży. */
  const parentOptions = $derived.by(() => {
    const inside = new Set([mySlug]);
    let grew = true;
    while (grew) {
      grew = false;
      for (const p of places) {
        const s = p.slug.toLowerCase();
        const parent = parentSlug(p);
        if (!inside.has(s) && parent && inside.has(parent)) {
          inside.add(s);
          grew = true;
        }
      }
    }
    return places
      .filter((p) => !inside.has(p.slug.toLowerCase()))
      .sort((a, b) => a.title.localeCompare(b.title, "pl", { numeric: true }));
  });
  const parent = $derived(parentSlug(place));

  function saveTitle() {
    const v = title.trim();
    if (!v) {
      title = place.title;
      return;
    }
    if (v !== place.title) edit.save({ title: v });
  }

  async function saveCode() {
    const next = normalizeCode(code);
    if (next === placeCode(place)) {
      code = next;
      codeProblem = null;
      return;
    }
    const err = codeError(next);
    if (err) {
      codeProblem = errorText(err);
      return;
    }
    // Kod musi być wolny w całym vaulcie, nie tylko w tym projekcie.
    const taken = (await backend.findCode(next, 5).catch(() => [])).find((m) => m.exact && m.object.id !== place.id);
    if (taken) {
      codeProblem = errorText(`kod ${next} ma już inne miejsce w magazynie`) + ` (${taken.object.title})`;
      return;
    }
    codeProblem = null;
    code = next;
    edit.save({ fields: { code: next } });
  }

  async function newCode() {
    try {
      code = await backend.suggestCode();
      await saveCode();
    } catch (e) {
      codeProblem = errorText(e);
    }
  }

  function saveField(key: string, value: string) {
    const before = typeof place.fields[key] === "string" ? place.fields[key] : "";
    if (before !== value) edit.save({ fields: { [key]: value || null } });
  }

  const openRef = (r: ObjectRef) => links?.openRef(r);

  // Zdjęcie trafia do `files/` regionu, w którym leży plik miejsca.
  const [, projectSlug = "", , regionSlug = ""] = $derived(place.path.split("/"));

  function savePhoto(path: string | null) {
    edit.save({ fields: { photo: path ? `[[${path}]]` : null } });
  }
</script>

<div use:edit.track class="detail" class:expanded>
  <div class="head">
    <span class="tag">{kindLabel(place.fields.kind)}</span>
    <span class="head-actions">
      <button class="icon-btn" onclick={ontoggleexpand} title={expanded ? t("Zwiń panel") : t("Rozszerz panel")}>
        <Icon name={expanded ? "collapse" : "expand"} size={15} />
      </button>
      <button class="icon-btn" onclick={onclose} title={t("Zamknij")}><Icon name="close" size={15} /></button>
    </span>
  </div>

  {#if trail.length > 0}
    <nav class="trail small" aria-label={t("Gdzie stoi")}>
      {#each trail as p (p.id)}
        <button class="crumb" onclick={() => onopen(p)}>{p.title}</button>
        <Icon name="chevron" size={11} />
      {/each}
    </nav>
  {/if}

  <input
    class="title"
    bind:this={titleInput}
    bind:value={title}
    onblur={saveTitle}
    onkeydown={(e) => {
      if (e.key === "Enter") (e.currentTarget as HTMLInputElement).blur();
      if (e.key === "Escape") {
        title = place.title;
        (e.currentTarget as HTMLInputElement).blur();
      }
    }}
  />

  <div class="body-area">
    <div class="meta-col">
      <div class="field">
        <PlacePhoto path={placePhoto(place)} project={projectSlug} region={regionSlug} onchange={savePhoto} />
      </div>

      <div class="field">
        <span class="label">{t("Kod na pudełku")}</span>
        <div class="code-row">
          <input
            class="code-input"
            class:bad={codeProblem}
            bind:value={code}
            maxlength="6"
            spellcheck="false"
            autocomplete="off"
            aria-label={t("Kod na pudełku")}
            onblur={saveCode}
            onkeydown={(e) => {
              if (e.key === "Enter") (e.currentTarget as HTMLInputElement).blur();
              if (e.key === "Escape") {
                code = placeCode(place);
                codeProblem = null;
                (e.currentTarget as HTMLInputElement).blur();
              }
            }}
          />
          <button class="btn" onclick={newCode} title={t("Wylosuj inny wolny kod")}>
            <Icon name="sync" size={13} /> {t("Inny")}
          </button>
        </div>
        {#if codeProblem}
          <span class="small problem"><Icon name="warning" size={12} /> {codeProblem}</span>
        {:else}
          <span class="small faint">{t("Napisz go markerem na pudełku. Kod jest unikalny w całym vaulcie.")}</span>
        {/if}
      </div>

      <div class="field">
        <span class="label">{t("Rodzaj")}</span>
        <div class="kinds">
          {#each STORAGE_KINDS as k (k.key)}
            <button class="kind-opt" class:active={place.fields.kind === k.key} onclick={() => saveField("kind", k.key)}>
              {k.label}
            </button>
          {/each}
        </div>
      </div>

      <label class="field">
        <span class="label">{t("Stoi w")}</span>
        <select
          class="input"
          value={parent ?? ""}
          onchange={(e) => {
            const v = (e.currentTarget as HTMLSelectElement).value;
            saveField("in", v ? `[[${v}]]` : "");
          }}
        >
          <option value="">{t("— nigdzie (miejsce główne) —")}</option>
          {#if parent && !places.some((p) => p.slug.toLowerCase() === parent)}
            <option value={parent}>{parent} ({t("brak takiego miejsca")})</option>
          {/if}
          {#each parentOptions as p (p.id)}
            {@const r = p.region !== place.region ? regionTitle(p.region) : null}
            <option value={p.slug.toLowerCase()}>
              {placeCode(p) ? `${placeCode(p)} · ` : ""}{p.title}{r ? ` (${r})` : ""}
            </option>
          {/each}
        </select>
      </label>

      <div class="field">
        <span class="label">{t("W środku")} <span class="num">{children.length + parts.length}</span></span>
        {#if children.length + parts.length === 0}
          <span class="small faint">{t("Pusto. Ustaw tu „Gdzie leży” w części albo „Stoi w” w innym miejscu.")}</span>
        {:else}
          <ul class="contents">
            {#each children as c (c.id)}
              <li>
                <button class="content-row" onclick={() => onopen(c)}>
                  {#if placePhoto(c)}<Thumb path={placePhoto(c)!} size={28} />{/if}
                  <span class="code-chip">{placeCode(c) || "—"}</span>
                  <span class="content-title">{c.title}</span>
                  <span class="faint small">{kindLabel(c.fields.kind)}</span>
                </button>
              </li>
            {/each}
            {#each parts as r (r.path)}
              <li>
                <button class="content-row" onclick={() => openRef(r)}>
                  <Icon name="part" size={13} />
                  <span class="content-title">{r.title}</span>
                  <span class="status-small faint small">
                    <span class="status-dot {r.status ?? 'planowana'}"></span>{partStatusLabel(r.status)}
                  </span>
                </button>
              </li>
            {/each}
          </ul>
        {/if}
      </div>
    </div>

    <div class="field grow">
      <span class="label">{t("Opis zawartości")}</span>
      {#key place.id}
        <RichText
          path={place.path}
          id={place.id}
          source={place.body}
          placeholder={t("Co jest w środku? Wklej zdjęcie zawartości, wpisz [[ żeby podlinkować")}
          onsave={edit.saveBody}
        />
      {/key}
    </div>
  </div>

  <Backlinks slug={place.slug} hide={(r) => r.object_type === "part" || r.object_type === "storage"} />

  <div class="footer">
    <code class="path faint" title={place.path}>{place.path}</code>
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
    padding: 14px 16px;
  }

  .detail.expanded {
    height: 100%;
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

  .trail {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 2px;
    margin-bottom: -8px;
    color: var(--faint);
  }

  .crumb {
    padding: 1px 4px;
    border: none;
    border-radius: 4px;
    background: none;
    color: var(--muted);
  }

  .crumb:hover {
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

  .body-area,
  .meta-col {
    display: flex;
    flex-direction: column;
    gap: 16px;
  }

  .expanded .body-area {
    flex: 1;
    min-height: 0;
    display: grid;
    grid-template-columns: 320px minmax(0, 1fr);
    gap: 28px;
  }

  .expanded .meta-col {
    padding-right: 28px;
    border-right: 1px solid var(--line);
  }

  .field {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .field.grow {
    min-height: 180px;
  }

  .expanded .field.grow {
    min-height: 0;
  }

  .label {
    font-size: 11px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--faint);
  }

  .code-row {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .code-input {
    width: 7.5ch;
    padding: 4px 10px;
    border: 2px solid var(--line-strong);
    border-radius: 6px;
    background: var(--surface);
    font-family: var(--mono, ui-monospace, monospace);
    font-size: 24px;
    font-weight: 700;
    letter-spacing: 0.12em;
    text-transform: uppercase;
    text-align: center;
  }

  .code-input:focus {
    outline: none;
    border-color: var(--accent);
    box-shadow: 0 0 0 3px var(--accent-soft);
  }

  .code-input.bad {
    border-color: #a33a3a;
  }

  .problem {
    display: flex;
    align-items: center;
    gap: 5px;
    color: #a33a3a;
  }

  .kinds {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
  }

  .kind-opt {
    padding: 4px 9px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--surface);
    color: var(--muted);
  }

  .kind-opt:hover {
    border-color: var(--line-strong);
    color: var(--text);
  }

  .kind-opt.active {
    border-color: var(--metal-border);
    background: var(--metal);
    box-shadow: var(--metal-highlight);
    color: var(--text);
    font-weight: 600;
  }

  .contents {
    display: flex;
    flex-direction: column;
    gap: 2px;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .content-row {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    padding: 5px 6px;
    border: 1px solid transparent;
    border-radius: 6px;
    background: none;
    color: var(--muted);
    text-align: left;
  }

  .content-row:hover {
    border-color: var(--line);
    background: var(--surface-sunken);
    color: var(--text);
  }

  .content-title {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    color: var(--text);
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .status-small {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    white-space: nowrap;
  }

  .code-chip {
    padding: 0 5px;
    border: 1px solid var(--line-strong);
    border-radius: 4px;
    font-family: var(--mono, ui-monospace, monospace);
    font-size: 11px;
    font-weight: 700;
    letter-spacing: 0.06em;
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
