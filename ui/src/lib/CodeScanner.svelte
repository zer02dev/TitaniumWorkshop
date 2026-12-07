<script lang="ts">
  // Skaner kodów pudełek (tylko telefon): podgląd z tylnej kamery, ramka na
  // kod i przycisk „Skanuj”. Do tego co chwilę skanuje sam i od razu otwiera
  // pudło, gdy odczyta jego kod dokładnie. Klatka z podglądu (wycięta do
  // ramki) idzie do OCR na telefonie; nic się nie zapisuje.
  import { onDestroy } from "svelte";
  import { backend, type CodeMatch, type CodeScan } from "./api";
  import Icon from "./Icon.svelte";
  import { errorText, t } from "./i18n.svelte";
  import { onBack } from "./layout.svelte";
  import { kindLabel } from "./storage";

  let {
    onclose,
    onpick,
  }: {
    onclose: () => void;
    onpick: (m: CodeMatch) => void;
  } = $props();

  /** Przerwa między skanami automatycznymi. */
  const AUTO_MS = 1200;

  let video: HTMLVideoElement | undefined = $state();
  let frame: HTMLDivElement | undefined = $state();
  let stream: MediaStream | null = null;
  let ready = $state(false);
  let busy = $state(false);
  let error = $state<string | null>(null);
  /** Wynik ostatniego skanu z przycisku albo ostatni automatyczny z wynikami. */
  let result = $state<CodeScan | null>(null);
  let closed = false;
  /** „Skanuj” naciśnięte w trakcie skanu automatycznego: pokaż jego wynik. */
  let manualPending = false;
  let timer: ReturnType<typeof setTimeout> | undefined;

  $effect(() => onBack(onclose));

  $effect(() => {
    if (video) start(video);
  });

  onDestroy(stop);

  async function start(el: HTMLVideoElement) {
    try {
      stream = await navigator.mediaDevices.getUserMedia({
        video: { facingMode: { ideal: "environment" }, width: { ideal: 1920 }, height: { ideal: 1080 } },
        audio: false,
      });
      if (closed) return stop();
      el.srcObject = stream;
      await el.play();
      ready = true;
      schedule();
    } catch (e) {
      error = t("Brak dostępu do aparatu: {error}", { error: errorText(e) });
    }
  }

  function stop() {
    closed = true;
    clearTimeout(timer);
    stream?.getTracks().forEach((track) => track.stop());
    stream = null;
  }

  function schedule() {
    clearTimeout(timer);
    if (!closed) timer = setTimeout(() => scan(true), AUTO_MS);
  }

  /** Klatka z podglądu przycięta do ramki, jako JPEG. */
  async function grab(): Promise<File | null> {
    if (!video || !frame || !video.videoWidth) return null;
    // Wideo ma `object-fit: cover`: przeliczamy ramkę z ekranu na piksele kamery.
    const box = video.getBoundingClientRect();
    const f = frame.getBoundingClientRect();
    const scale = Math.max(box.width / video.videoWidth, box.height / video.videoHeight);
    const ox = (box.width - video.videoWidth * scale) / 2;
    const oy = (box.height - video.videoHeight * scale) / 2;
    const sx = Math.max(0, (f.left - box.left - ox) / scale);
    const sy = Math.max(0, (f.top - box.top - oy) / scale);
    const sw = Math.min(video.videoWidth - sx, f.width / scale);
    const sh = Math.min(video.videoHeight - sy, f.height / scale);
    const canvas = document.createElement("canvas");
    canvas.width = Math.round(sw);
    canvas.height = Math.round(sh);
    canvas.getContext("2d")?.drawImage(video, sx, sy, sw, sh, 0, 0, canvas.width, canvas.height);
    const blob = await new Promise<Blob | null>((ok) => canvas.toBlob(ok, "image/jpeg", 0.9));
    return blob && new File([blob], "scan.jpg", { type: "image/jpeg" });
  }

  async function scan(auto: boolean) {
    if (closed || !ready) return;
    if (busy) {
      if (!auto) manualPending = true;
      return;
    }
    busy = true;
    if (!auto) clearTimeout(timer);
    try {
      const photo = await grab();
      if (!photo || closed) return;
      const found = await backend.scanCode(photo);
      if (closed) return;
      const exact = found.matches.filter((m) => m.exact);
      if (exact.length === 1) {
        navigator.vibrate?.(60);
        onpick(exact[0]);
        return;
      }
      // Automatyczny skan bez wyniku nie czyści tego, co już widać.
      if (!auto || found.matches.length > 0) result = found;
      error = null;
    } catch (e) {
      if (!auto) error = errorText(e);
    } finally {
      busy = false;
      if (manualPending) {
        manualPending = false;
        scan(false);
      } else schedule();
    }
  }
</script>

<div class="scanner" role="dialog" aria-label={t("Skanowanie kodu pudełka")}>
  <div class="view">
    <!-- svelte-ignore a11y_media_has_caption -->
    <video bind:this={video} playsinline muted></video>
    <div class="frame" bind:this={frame}></div>
    <button class="close" onclick={onclose} aria-label={t("Zamknij")}><Icon name="close" size={18} /></button>
    {#if ready || !error}
      <p class="hint small">
        {ready ? t("Wyceluj ramką w kod. Skanuję sam, możesz też nacisnąć Skanuj.") : t("Włączanie aparatu…")}
      </p>
    {/if}
  </div>

  <div class="panel">
    {#if error}
      <p class="small problem"><Icon name="warning" size={12} /> {error}</p>
    {/if}
    {#if result}
      <p class="small faint read">
        {result.lines.length ? t("Odczytano: {text}", { text: result.lines.join(" · ") }) : t("Na zdjęciu nie widać tekstu.")}
      </p>
      {#each result.matches as m (m.object.id)}
        <button class="row" onclick={() => onpick(m)}>
          <span class="code" class:exact={m.exact}>{m.code}</span>
          <span class="name">
            <span class="title">{m.object.title}</span>
            <span class="small faint">{kindLabel(m.object.kind)}</span>
          </span>
          {#if !m.exact}<span class="small faint">{t("podobny")}</span>{/if}
        </button>
      {:else}
        {#if result.lines.length}<p class="small muted">{t("Nie ma miejsca o takim ani podobnym kodzie.")}</p>{/if}
      {/each}
    {/if}
    <button class="btn primary shoot" disabled={!ready || busy} onclick={() => scan(false)}>
      <Icon name="search" size={15} />
      {busy ? t("Skanowanie…") : t("Skanuj")}
    </button>
  </div>
</div>

<style>
  .scanner {
    position: fixed;
    inset: 0;
    z-index: 60;
    display: flex;
    flex-direction: column;
    background: #000;
    padding-top: env(safe-area-inset-top);
  }

  .view {
    position: relative;
    flex: 1;
    min-height: 0;
    overflow: hidden;
  }

  video {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }

  .frame {
    position: absolute;
    top: 50%;
    left: 50%;
    width: 72%;
    aspect-ratio: 2 / 1;
    transform: translate(-50%, -50%);
    border: 2px solid #fff;
    border-radius: 12px;
    box-shadow: 0 0 0 100vmax rgb(0 0 0 / 0.45);
  }

  .close {
    position: absolute;
    top: 12px;
    right: 12px;
    display: inline-flex;
    padding: 8px;
    border: none;
    border-radius: 50%;
    background: rgb(0 0 0 / 0.5);
    color: #fff;
  }

  .hint {
    position: absolute;
    left: 16px;
    right: 16px;
    bottom: 12px;
    margin: 0;
    text-align: center;
    color: #fff;
    text-shadow: 0 1px 2px #000;
  }

  .panel {
    display: flex;
    flex-direction: column;
    gap: 6px;
    max-height: 45%;
    overflow-y: auto;
    padding: 12px 14px calc(12px + env(safe-area-inset-bottom));
    background: var(--surface);
  }

  .panel p {
    margin: 0;
  }

  .read {
    overflow-wrap: anywhere;
  }

  .row {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px;
    border: 1px solid var(--line);
    border-radius: 8px;
    background: var(--surface);
    text-align: left;
  }

  .code {
    padding: 2px 6px;
    border: 1px solid var(--line-strong);
    border-radius: 4px;
    font-family: var(--mono, monospace);
    font-weight: 700;
  }

  .code.exact {
    border-color: var(--accent);
  }

  .name {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
  }

  .title {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .shoot {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    padding: 10px;
    font-size: 1rem;
  }

  .problem {
    display: flex;
    align-items: center;
    gap: 5px;
    color: #a33a3a;
  }
</style>
