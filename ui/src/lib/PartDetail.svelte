<script lang="ts">
  import { currencySymbol } from "./settings.svelte";
  import { tick } from "svelte";
  import { backend, type ObjectBase, type ObjectData, type ObjectPatch } from "./api";
  import { getLinkContext } from "./links";
  import { linkSlug, placeCode, placePath, placePhoto } from "./storage";
  import Thumb from "./Thumb.svelte";
  import Backlinks from "./Backlinks.svelte";
  import Icon from "./Icon.svelte";
  import RichText from "./RichText.svelte";
  import { createEdit } from "./saves.svelte";
  import { PART_STATUSES, fieldStr, partStatus, quantity, total, unitPrice } from "./parts";
  import { formatMoney, toNumber } from "./plans";
  import { t } from "./i18n.svelte";

  let {
    part: incoming,
    autofocus = false,
    expanded = false,
    ontoggleexpand,
    onsave,
    onremove,
    onclose,
  }: {
    part: ObjectData;
    autofocus?: boolean;
    expanded?: boolean;
    ontoggleexpand: () => void;
    onsave: (path: string, patch: ObjectPatch, base: ObjectBase) => void;
    onremove: () => void;
    onclose: () => void;
  } = $props();

  // Podczas edycji zmiany z dysku czekają (zob. createEdit).
  const edit = createEdit(
    () => incoming,
    (path, patch, base) => onsave(path, patch, base),
  );
  const part = $derived(edit.current);
  const openedId = $derived(part.id);

  // Pola tekstowe edytowane w formularzu: klucz w pliku → etykieta.
  const TEXT_FIELDS = [
    {
      key: "manufacturer",
      get label() {
        return t("Producent");
      },
      get placeholder() {
        return t("np. Garrett");
      },
    },
    {
      key: "part_number",
      get label() {
        return t("Nr katalogowy");
      },
      get placeholder() {
        return t("np. 836026-5001S");
      },
    },
    {
      key: "shop",
      get label() {
        return t("Sklep / dostawca");
      },
      get placeholder() {
        return t("np. Turbo-Tec");
      },
    },
  ] as const;

  let title = $state("");
  let text = $state<Record<string, string>>({});
  let link = $state("");
  let price = $state("");
  let qty = $state("");
  let ordered = $state("");
  let confirmDelete = $state(false);
  let titleInput: HTMLInputElement | undefined = $state();

  let syncedKey = "";
  $effect(() => {
    const key = JSON.stringify([part.id, part.title, part.fields]);
    if (key === syncedKey) return;
    const samePart = syncedKey.startsWith(`["${part.id}"`);
    syncedKey = key;
    title = part.title;
    text = Object.fromEntries(TEXT_FIELDS.map((f) => [f.key, fieldStr(part, f.key)]));
    link = fieldStr(part, "link");
    price = unitPrice(part)?.toString() ?? "";
    qty = part.fields.quantity !== undefined ? String(quantity(part)) : "";
    ordered = fieldStr(part, "ordered").slice(0, 10);
    if (!samePart) confirmDelete = false;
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

  const status = $derived(partStatus(part));

  // Gdzie leży: miejsce z modułu Magazyn (pole `location`).
  const links = getLinkContext();
  let places = $state<ObjectData[]>([]);
  $effect(() => {
    const project = part.project;
    void links?.version();
    if (!project) return;
    backend.storagePlaces(project).then(
      (list) => (places = list),
      () => (places = []),
    );
  });
  const location = $derived(linkSlug(part.fields.location));
  const locationPlace = $derived(places.find((p) => p.slug.toLowerCase() === location) ?? null);
  const placeOptions = $derived(
    places
      .map((p) => ({ p, label: placePath(p, places).map((x) => x.title).join(" › ") }))
      .sort((a, b) => a.label.localeCompare(b.label, "pl", { numeric: true })),
  );

  function openLocation() {
    const p = locationPlace;
    if (!p) return;
    links?.openRef({
      id: p.id,
      object_type: "storage",
      title: p.title,
      status: p.status,
      kind: typeof p.fields.kind === "string" ? p.fields.kind : null,
      region: p.region,
      slug: p.slug,
      path: p.path,
    });
  }
  const sum = $derived(total(part));

  function saveTitle() {
    const t = title.trim();
    if (!t) {
      title = part.title;
      return;
    }
    if (t !== part.title) edit.save({ title: t });
  }

  /** Zapisuje pole tylko, gdy wartość się zmieniła; pusta wartość usuwa pole. */
  function saveField(key: string, value: unknown) {
    const before = part.fields[key] ?? null;
    const after = value === "" || value === null ? null : value;
    if (String(before ?? "") !== String(after ?? "")) edit.save({ fields: { [key]: after } });
  }

  function saveStatus(next: string) {
    if (next === status) return;
    const patch: ObjectPatch = { status: next };
    // Pierwsze oznaczenie jako zamówiona: zapisujemy datę zamówienia.
    if (next === "zamowiona" && !fieldStr(part, "ordered")) {
      patch.fields = { ordered: new Date().toISOString().slice(0, 10) };
    }
    edit.save(patch);
  }
</script>

<div use:edit.track class="detail" class:expanded>
  <div class="head">
    <span class="tag">{t("Część")}</span>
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
        title = part.title;
        (e.currentTarget as HTMLInputElement).blur();
      }
    }}
  />

  <div class="body-area">
    <div class="meta-col">
      <div class="field">
        <span class="label">{t("Status")}</span>
        <div class="status-group">
          {#each PART_STATUSES as s (s.key)}
            <button class="status-opt" class:active={status === s.key} onclick={() => saveStatus(s.key)}>
              <span class="status-dot {s.key}"></span>
              {s.label}
            </button>
          {/each}
        </div>
      </div>

      <div class="field">
        <span class="label">{t("Cena")}</span>
        <div class="grid3">
          <label class="mini">
            <span class="small muted">{t("Za sztukę")}</span>
            <span class="money">
              <input
                class="input num"
                inputmode="decimal"
                bind:value={price}
                onblur={() => saveField("price", toNumber(price))}
                placeholder="0"
              />
              <span class="unit">{currencySymbol()}</span>
            </span>
          </label>
          <label class="mini">
            <span class="small muted">{t("Ilość")}</span>
            <input
              class="input num"
              inputmode="numeric"
              bind:value={qty}
              onblur={() => {
                const n = toNumber(qty);
                saveField("quantity", n !== null && n > 0 ? n : null);
              }}
              placeholder="1"
            />
          </label>
          <div class="mini">
            <span class="small muted">{t("Razem")}</span>
            <span class="sum num">{sum === null ? "–" : formatMoney(sum)}</span>
          </div>
        </div>
      </div>

      <div class="field">
        <span class="label">{t("Dane części")}</span>
        <div class="props">
          {#each TEXT_FIELDS as f (f.key)}
            <label class="prop">
              <span class="small muted">{f.label}</span>
              <input
                class="input"
                bind:value={text[f.key]}
                onblur={() => saveField(f.key, (text[f.key] ?? "").trim())}
                placeholder={f.placeholder}
              />
            </label>
          {/each}
          <label class="prop">
            <span class="small muted">{t("Link")}</span>
            <span class="link-row">
              <input class="input" bind:value={link} onblur={() => saveField("link", link.trim())} placeholder="https://" />
              {#if /^https?:\/\//.test(link)}
                <a class="icon-btn" href={link} target="_blank" rel="noreferrer" title={t("Otwórz w przeglądarce")}>
                  <Icon name="link" size={14} />
                </a>
              {/if}
            </span>
          </label>
          <label class="prop">
            <span class="small muted">{t("Gdzie leży")}</span>
            <span class="link-row">
              <select
                class="input"
                value={location ?? ""}
                onchange={(e) => {
                  const v = (e.currentTarget as HTMLSelectElement).value;
                  saveField("location", v ? `[[${v}]]` : "");
                }}
              >
                <option value="">{t("— nie wiadomo —")}</option>
                {#if location && !locationPlace}
                  <option value={location}>{location} ({t("brak takiego miejsca")})</option>
                {/if}
                {#each placeOptions as { p, label } (p.id)}
                  <option value={p.slug.toLowerCase()}>{placeCode(p) ? `${placeCode(p)} · ` : ""}{label}</option>
                {/each}
              </select>
              {#if locationPlace && placePhoto(locationPlace)}
                <Thumb path={placePhoto(locationPlace)!} size={30} />
              {/if}
              {#if locationPlace}
                <button class="icon-btn" onclick={openLocation} title={t("Otwórz miejsce w magazynie")}>
                  <Icon name="storage" size={14} />
                </button>
              {/if}
            </span>
          </label>
          <label class="prop">
            <span class="small muted">{t("Data zamówienia")}</span>
            <input class="input" type="date" bind:value={ordered} onchange={() => saveField("ordered", ordered)} />
          </label>
        </div>
      </div>
    </div>

    <div class="field grow">
      <span class="label">{t("Notatka")}</span>
      {#key part.id}
        <RichText
          path={part.path}
          id={part.id}
          source={part.body}
          placeholder={t("Uwagi, wymiary, zamienniki… wpisz [[ żeby podlinkować")}
          onsave={edit.saveBody}
        />
      {/key}
    </div>
  </div>

  <Backlinks slug={part.slug} />

  <div class="footer">
    <code class="path faint" title={part.path}>{part.path}</code>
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

  a.icon-btn {
    color: var(--accent);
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

  .status-group {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 4px;
  }

  .status-opt {
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 5px 8px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--surface);
    color: var(--muted);
    text-align: left;
  }

  .status-opt:hover {
    border-color: var(--line-strong);
    color: var(--text);
  }

  .status-opt.active {
    border-color: var(--metal-border);
    background: var(--metal);
    box-shadow: var(--metal-highlight);
    color: var(--text);
    font-weight: 600;
  }

  .grid3 {
    display: grid;
    grid-template-columns: 1.3fr 0.7fr 1fr;
    gap: 8px;
  }

  .mini {
    display: flex;
    flex-direction: column;
    gap: 3px;
    min-width: 0;
  }

  .money {
    position: relative;
    display: flex;
  }

  .money .input {
    padding-right: 26px;
  }

  .input.num {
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

  .sum {
    padding: 6px 0;
    font-size: 15px;
    font-weight: 650;
    text-align: right;
  }

  .props {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .prop {
    display: flex;
    flex-direction: column;
    gap: 3px;
  }

  .link-row {
    display: flex;
    align-items: center;
    gap: 4px;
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
