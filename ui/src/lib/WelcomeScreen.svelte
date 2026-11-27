<script lang="ts">
  // Ekran powitalny: vault bez żadnego aktywnego projektu (pierwsze uruchomienie
  // albo wszystkie projekty w archiwum).
  import Icon from "./Icon.svelte";
  import type { IconName } from "./icons";
  import { plural } from "./text";

  let {
    archivedCount = 0,
    vaultName,
    onnewproject,
    onshowarchive,
  }: {
    archivedCount?: number;
    vaultName: string;
    onnewproject: () => void;
    onshowarchive: () => void;
  } = $props();

  const STEPS: { icon: IconName; title: string; text: string }[] = [
    {
      icon: "project",
      title: "Projekt, regiony, moduły",
      text: "Auto dzielisz na regiony (silnik, zawieszenie…). Każdy ma zadania, notatki, plany, części, dziennik, specyfikacje, budżet i tablice.",
    },
    {
      icon: "assumption",
      title: "Założenia na początku",
      text: "Cele, ograniczenia i decyzje z uzasadnieniem. Zmiana założenia zostawia poprzednią wersję w historii.",
    },
    {
      icon: "folder",
      title: "Twoje pliki",
      text: "Wszystko to zwykłe pliki Markdown w Twoim folderze: otworzysz je w Obsidianie, zsynchronizujesz przez iCloud i dasz dostęp swojemu AI.",
    },
  ];
</script>

<div class="welcome">
  <div class="hero">
    <img class="logo" src="/logo.svg" alt="" width="64" height="64" />
    <h1>Witaj w TitaniumWorkshop</h1>
    <p class="lead">
      Planuj, buduj i dokumentuj swój projekt w jednym miejscu: od pierwszego pomysłu po ostatnią dokręconą śrubę.
    </p>
    <div class="actions">
      <button class="btn primary big" onclick={onnewproject}>
        <Icon name="plus" size={16} /> Utwórz pierwszy projekt
      </button>
      {#if archivedCount > 0}
        <button class="btn big" onclick={onshowarchive}>
          <Icon name="archive" size={15} />
          Pokaż zarchiwizowane ({archivedCount})
        </button>
      {/if}
    </div>
    {#if archivedCount > 0}
      <p class="small muted">
        Masz {archivedCount}
        {plural(archivedCount, "zarchiwizowany projekt", "zarchiwizowane projekty", "zarchiwizowanych projektów")}:
        możesz {archivedCount === 1 ? "go" : "je"} przywrócić z sekcji „Zarchiwizowane” w pasku bocznym.
      </p>
    {/if}
  </div>

  <div class="steps">
    {#each STEPS as s, i (s.title)}
      <div class="card step">
        <div class="step-top">
          <span class="metal-badge"><Icon name={s.icon} size={16} /></span>
          <span class="num faint">0{i + 1}</span>
        </div>
        <div class="step-title">{s.title}</div>
        <p class="small muted">{s.text}</p>
      </div>
    {/each}
  </div>

  <p class="foot small faint">
    <Icon name="folder" size={12} /> Vault: {vaultName} · <kbd>⌘K</kbd> szukaj i polecenia
  </p>
</div>

<style>
  .welcome {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 28px;
    max-width: 880px;
    margin: 0 auto;
    padding: 6vh 8px 24px;
  }

  .hero {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 12px;
    text-align: center;
  }

  .logo {
    filter: drop-shadow(0 6px 14px rgba(20, 30, 40, 0.16));
  }

  h1 {
    margin: 6px 0 0;
    font-size: 26px;
    font-weight: 700;
    letter-spacing: -0.01em;
  }

  .lead {
    max-width: 520px;
    margin: 0;
    font-size: 15px;
    line-height: 1.55;
    color: var(--muted);
  }

  .actions {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: 10px;
    margin-top: 8px;
  }

  .big {
    padding: 9px 18px;
    font-size: 14px;
  }

  .steps {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 12px;
    width: 100%;
  }

  @media (max-width: 1000px) {
    .steps {
      grid-template-columns: minmax(0, 1fr);
    }
  }

  .step {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 16px;
  }

  .step-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }

  .step-top .num {
    font-size: 12px;
    font-weight: 700;
    letter-spacing: 0.02em;
  }

  .step-title {
    font-weight: 650;
  }

  .step p {
    margin: 0;
    line-height: 1.5;
  }

  .foot {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    margin: 0;
  }

  kbd {
    padding: 0 5px;
    border: 1px solid var(--line-strong);
    border-radius: 4px;
    background: var(--metal);
    font-family: inherit;
    font-size: 11px;
  }
</style>
