// Backend demo w pamięci, do podglądu UI w przeglądarce bez Rusta.
// Odwzorowuje examples/vault i zachowuje się jak prawdziwy rdzeń.
import type {
  Backend,
  ObjectData,
  ObjectPatch,
  ObjectRef,
  ObjectType,
  ProjectSummary,
  VaultSettings,
  VaultSummary,
} from "./api";
import { demoServer } from "./demoServer";
import { demoSync } from "./demoSync";

const FOLDERS: Partial<Record<ObjectType, string>> = {
  assumption: "assumptions",
  plan: "plans",
  task: "tasks",
  note: "notes",
  part: "parts",
  spec: "specs",
  log: "log",
  expense: "expenses",
};

interface DemoProject {
  title: string;
  icon?: string;
  archived: boolean;
  regions: Record<string, { title: string; archived: boolean }>;
}

const PROJECTS: Record<string, DemoProject> = {
  e36: {
    title: "BMW E36 328i Turbo",
    archived: false,
    regions: {
      silnik: { title: "Silnik", archived: false },
      zawieszenie: { title: "Zawieszenie", archived: false },
    },
  },
};

let seq = 0;

function obj(
  type: ObjectType,
  region: string | null,
  slug: string,
  title: string,
  status: string | null,
  fields: Record<string, unknown> = {},
  body = "\n",
): ObjectData {
  const folder = FOLDERS[type];
  const path = region
    ? `projects/e36/regions/${region}/${folder}/${slug}.md`
    : `projects/e36/${folder}/${slug}.md`;
  return {
    id: `DEMO${String(++seq).padStart(4, "0")}`,
    object_type: type,
    title,
    status,
    project: "e36",
    region,
    slug,
    path,
    fields,
    body,
  };
}

let objects: ObjectData[] = [
  obj("assumption", null, "budzet", "Budżet całkowity 40 000 zł", "aktywne", { kind: "ograniczenie", budget: 40000 }),
  obj("assumption", "silnik", "budzet-silnika", "Budżet silnika 15 000 zł", "aktywne", {
    kind: "ograniczenie",
    budget: 15000,
  }),
  obj("expense", "silnik", "hamownia-przed", "Hamownia: pomiar przed przebudową", null, {
    amount: 350,
    date: "2026-11-05",
    category: "uslugi",
    vendor: "Dyno Garage",
  }),
  obj("expense", "silnik", "klucz-dynamometryczny", "Klucz dynamometryczny 20–200 Nm", null, {
    amount: 280,
    date: "2026-11-08",
    category: "narzedzia",
    vendor: "Castorama",
  }),
  obj("expense", "silnik", "wysylka-turbo", "Wysyłka turbo", null, {
    amount: 60,
    date: "2026-11-21",
    category: "transport",
  }),
  obj("expense", "silnik", "olej-i-filtr", "Olej 5W-40 i filtr", null, {
    amount: 260,
    date: "2026-11-27",
    category: "chemia",
  }),
  obj("expense", "zawieszenie", "geometria-kol", "Geometria kół", null, {
    amount: 200,
    date: "2026-11-15",
    category: "uslugi",
    vendor: "Serwis opon",
  }),
  obj("assumption", null, "cel-moc", "300 KM na kołach", "aktywne", { kind: "cel" }),
  obj("assumption", "silnik", "turbo-zamiast-kompresora", "Turbo zamiast kompresora", "aktywne", {
    kind: "decyzja",
    plan: "[[turbo-vs-kompresor]]",
  }),
  obj(
    "plan",
    "silnik",
    "mapa-ecu",
    "Mapa ECU pod turbo",
    "research",
    {
      cost_estimate: 4000,
      time_estimate: "2 weekendy",
      variants: [
        { name: "Speeduino", cost: 1500, pros: "tani, open-source", cons: "dużo strojenia" },
        { name: "MaxxECU Mini", cost: 6500, pros: "gotowe mapy, wsparcie", cons: "drogi" },
        { name: "Przeróbka MS41", cost: 2500, pros: "oryginalna wiązka", cons: "ograniczenia przy doładowaniu" },
      ],
    },
    "\nPotrzebne: sterowanie wtryskiwaczami 440 cc, czujnik MAP 3 bar.\n\n> [!question] Do sprawdzenia\n> Czy MS41 obsłuży czujnik MAP bez dodatkowej przejściówki?\n",
  ),
  obj(
    "plan",
    "silnik",
    "turbo-vs-kompresor",
    "Doładowanie: turbo czy kompresor",
    "zaplanowane",
    {
      cost_estimate: 15000,
      time_estimate: "miesiąc",
      variants: [
        { name: "Turbo GT2860RS", cost: 9000, pros: "moc, potencjał", cons: "lag, więcej roboty" },
        { name: "Kompresor", cost: 13000, pros: "liniowa moc", cons: "drogi, mniejszy potencjał" },
      ],
      chosen: "Turbo GT2860RS",
      decision: "[[turbo-zamiast-kompresora]]",
      steps: [
        { title: "Demontaż kolektora wydechowego", task: "[[demontaz-kolektora]]" },
        { title: "Montaż turbo", task: "[[montaz-turbo]]" },
        { title: "Strojenie na hamowni" },
      ],
    },
    "\nCel: 300 KM przy budżecie silnika 15 000 zł.\n",
  ),
  obj("plan", "silnik", "lzejsze-kolo", "Lżejsze koło zamachowe", "pomysl"),
  obj(
    "task",
    "silnik",
    "demontaz-kolektora",
    "Demontaż kolektora wydechowego",
    "zrobione",
    {},
    "\n- [x] Odkręcić osłony\n- [x] Zdjąć kolektor\n",
  ),
  obj(
    "task",
    "silnik",
    "montaz-turbo",
    "Montaż turbo",
    "w-trakcie",
    { due: "2026-12-15", plan: "[[turbo-vs-kompresor]]", parts: ["[[turbo-gt2860]]"] },
    "\n## Plan\n- [x] Zdjąć stary kolektor\n- [ ] Zamontować turbo\n- [ ] Podpiąć olej i wodę\n\nSprawdzić luz na wałku przed montażem.\n",
  ),
  obj("task", "silnik", "wymiana-uszczelki", "Wymiana uszczelki pod głowicą", "wstrzymane", {
    due: "2026-11-20",
  }),
  obj(
    "note",
    "silnik",
    "pomiar-kompresji",
    "Pomiar kompresji 12.11",
    null,
    {},
    "\n| Cylinder | bar |\n|---|---|\n| 1 | 12,1 |\n| 2 | 12,0 |\n| 3 | 11,9 |\n| 4 | 12,2 |\n| 5 | 12,0 |\n| 6 | 11,8 |\n\n> [!note]\n> Wyniki równe, silnik nadaje się pod doładowanie.\n\n> [!warning] Przed montażem turbo\n> Sprawdzić luz na wałku. Dalej: [[montaz-turbo|Montaż turbo]].\n",
  ),
  obj(
    "note",
    "silnik",
    "dobor-turbo",
    "Dobór turbosprężarki",
    null,
    {},
    "\nPorównanie opcji do celu **300 KM**.\n\n- GT2860RS: szybka reakcja, wystarczy do ~320 KM\n- GT3076R: więcej mocy, większy lag\n\nWybór: [[turbo-gt2860|Turbosprężarka Garrett GT2860RS]].\n",
  ),
  obj("part", "silnik", "turbo-gt2860", "Turbosprężarka Garrett GT2860RS", "zamowiona", {
    manufacturer: "Garrett",
    part_number: "836026-5001S",
    shop: "Turbo-Tec",
    link: "https://example.com/gt2860rs",
    price: 9000,
    quantity: 1,
    ordered: "2026-11-20",
  }),
  obj("part", "silnik", "kolektor-wydechowy", "Kolektor wydechowy T25 (top mount)", "dostarczona", {
    manufacturer: "Wiseguy",
    shop: "Allegro",
    price: 1800,
    quantity: 1,
    ordered: "2026-11-10",
  }),
  obj("part", "silnik", "wtryskiwacze-440", "Wtryskiwacze 440 cc", "planowana", {
    manufacturer: "Bosch",
    part_number: "0 280 155 968",
    price: 210,
    quantity: 6,
  }),
  obj("part", "silnik", "uszczelka-mls", "Uszczelka pod głowicę MLS", "planowana", {
    manufacturer: "Cometic",
    shop: "Kuhn Motorsport",
  }),
  obj("part", "silnik", "stary-kolektor", "Oryginalny kolektor wydechowy", "do-sprzedazy", {
    price: 300,
  }),
  obj("spec", "silnik", "olej", "Olej silnikowy", null, { category: "plyny", value: "6,5 l 5W-40" }),
  obj("spec", "silnik", "momenty-kolektor-turbo", "Momenty: kolektor i turbo", null, {
    category: "moment",
    source: "TIS BMW + instrukcja Garrett",
    items: [
      { name: "Śruby kolektora do głowicy", value: "25", unit: "Nm" },
      { name: "Nakrętki turbo do kolektora", value: "30", unit: "Nm", note: "z pastą miedzianą" },
      { name: "Kolano wydechowe", value: "20", unit: "Nm" },
      { name: "Przewód zasilania olejem (banjo)", value: "18", unit: "Nm" },
    ],
  }, "\n> [!warning] Kolejność\n> Dokręcać od środka na zewnątrz, w dwóch przejściach.\n"),
  obj("spec", "silnik", "momenty-glowica", "Momenty: głowica M52", null, {
    category: "moment",
    source: "TIS BMW",
    items: [
      { name: "Etap 1", value: "40", unit: "Nm" },
      { name: "Etap 2", value: "90", unit: "°" },
      { name: "Etap 3", value: "90", unit: "°" },
    ],
  }, "\n> [!danger] Śruby jednorazowe\n> Śruby głowicy zawsze nowe.\n"),
  obj("spec", "silnik", "plyn-chlodniczy", "Płyn chłodniczy", null, {
    category: "plyny",
    items: [
      { name: "Pojemność układu", value: "10,5", unit: "l" },
      { name: "Rodzaj", value: "G48", note: "50/50 z wodą destylowaną" },
    ],
  }),
  obj("spec", "silnik", "kody-auta", "Kody auta", null, {
    category: "kody",
    items: [
      { name: "Silnik", value: "M52B28" },
      { name: "Kod lakieru", value: "309", note: "Arktissilber metallic" },
      { name: "Skrzynia", value: "ZF 5HP18" },
    ],
  }),
  obj("log", "silnik", "2026-10-30-zakup-i-ogledziny", "Zakup auta i pierwsze oględziny", null, { date: "2026-10-30", hours: 2 }, "\nAuto odebrane. Silnik pracuje równo, lekki wyciek oleju spod pokrywy zaworów.\n\n> [!warning] Do sprawdzenia\n> Luz na wahaczach przednich.\n"),
  obj("log", "silnik", "2026-11-12-demontaz-kolektora", "Demontaż kolektora", null, { date: "2026-11-12", hours: 3 }, "\nZdjęty oryginalny kolektor, dwie śruby trzeba było nawiercać. Zadanie: [[demontaz-kolektora]].\n\n![[projects/e36/regions/silnik/files/kolektor-zdjety.svg]]\n"),
  obj("log", "silnik", "2026-11-12-pomiar-kompresji", "Pomiar kompresji", null, { date: "2026-11-12", hours: 1.5 }, "\nWyniki w notatce [[pomiar-kompresji|Pomiar kompresji 12.11]]: równo, można doładowywać.\n"),
  obj("log", "silnik", "2026-11-24-przymiarka-turbo", "Przymiarka turbo", null, { date: "2026-11-24", hours: 4 }, "\nTurbo przymierzone na nowym kolektorze [[kolektor-wydechowy]]. Brakuje ok. 1 cm do podłużnicy, trzeba będzie przerobić rurę dolotową.\n\n![[projects/e36/regions/silnik/files/turbo-przymiarka.svg]] ![[projects/e36/regions/silnik/files/turbo-przymiarka-2.svg]]\n"),
  obj(
    "task",
    "zawieszenie",
    "wymiana-amortyzatorow",
    "Wymiana amortyzatorów na gwintowane",
    "do-zrobienia",
  ),
  obj("spec", "zawieszenie", "geometria", "Geometria ustawienia", null, {
    category: "wymiary",
    source: "ustawienia torowo-drogowe",
    items: [
      { name: "Zbieżność przód (suma)", value: "0°10′" },
      { name: "Pochylenie przód", value: "−1°30′" },
      { name: "Pochylenie tył", value: "−2°00′" },
    ],
  }),
  obj("part", "zawieszenie", "gwint", "Zawieszenie gwintowane", "planowana", {
    manufacturer: "BC Racing",
    part_number: "BR-RA",
    price: 4500,
    quantity: 1,
  }),
];

const toRef = (o: ObjectData): ObjectRef => ({
  id: o.id,
  object_type: o.object_type,
  title: o.title,
  status: o.status,
  kind: typeof o.fields.kind === "string" ? o.fields.kind : null,
  region: o.region,
  slug: o.slug,
  path: o.path,
});

/** Cele linków [[...]] w treści i polach (małymi literami). */
function linksOf(o: ObjectData): string[] {
  const text = [o.body, ...Object.values(o.fields).map((v) => JSON.stringify(v))].join("\n");
  return [...text.matchAll(/\[\[([^\]|\n#]+)[^\]\n]*\]\]/g)].map((m) => m[1].trim().toLowerCase());
}

function summary(): VaultSummary {
  const projects: ProjectSummary[] = Object.entries(PROJECTS).map(([slug, p]) => ({
    slug,
    title: p.title,
    icon: p.icon ?? null,
    status: "w-trakcie",
    archived: p.archived,
    assumptions: objects
      .filter((o) => o.project === slug && o.region === null && o.object_type === "assumption")
      .map(toRef),
    regions: Object.entries(p.regions).map(([rslug, r]) => {
      const inRegion = objects.filter((o) => o.project === slug && o.region === rslug);
      const counts: Partial<Record<ObjectType, number>> = {};
      for (const o of inRegion) {
        if (o.object_type !== "assumption") counts[o.object_type] = (counts[o.object_type] ?? 0) + 1;
      }
      const nCanvas = [...canvases.keys()].filter((k) => k.startsWith(`projects/${slug}/regions/${rslug}/canvases/`)).length;
      if (nCanvas > 0) counts.canvas = nCanvas;
      return {
        slug: rslug,
        title: r.title,
        archived: r.archived,
        assumptions: inRegion.filter((o) => o.object_type === "assumption").map(toRef),
        counts,
      };
    }),
  }));
  if (currentVault !== DEMO_ROOT) return { id: currentVault, root: currentVault, projects: [], errors: [] };
  return { id: "demo", root: DEMO_ROOT, projects, errors: [] };
}

function slugify(title: string): string {
  const map: Record<string, string> = { ą: "a", ć: "c", ę: "e", ł: "l", ń: "n", ó: "o", ś: "s", ź: "z", ż: "z" };
  const s = title
    .toLowerCase()
    .replace(/[ąćęłńóśźż]/g, (c) => map[c] ?? c)
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "")
    .slice(0, 60)
    .replace(/-+$/, "");
  return s || "bez-tytulu";
}

const clone = <T>(v: T): T => structuredClone(v);

/** Tablice demo (JSON Canvas) w pamięci: ścieżka → treść. */
const canvases = new Map<string, string>();
const CANVAS_DIR = "projects/e36/regions/silnik/canvases";
canvases.set(
  `${CANVAS_DIR}/Plan doładowania.canvas`,
  JSON.stringify(
    {
      nodes: [
        { id: "g1", type: "group", x: -40, y: -60, width: 760, height: 360, label: "Doładowanie" },
        { id: "n1", type: "text", x: 0, y: 0, width: 220, height: 100, color: "4", text: "# Cel\n300 KM na kołach\nbudżet silnika 15 000 zł" },
        { id: "n2", type: "file", x: 300, y: -10, width: 240, height: 70, file: "projects/e36/regions/silnik/parts/turbo-gt2860.md" },
        { id: "n3", type: "file", x: 300, y: 110, width: 240, height: 70, file: "projects/e36/regions/silnik/tasks/montaz-turbo.md" },
        { id: "n4", type: "file", x: 0, y: 140, width: 220, height: 140, file: "projects/e36/regions/silnik/files/turbo-przymiarka.svg" },
        { id: "n5", type: "text", x: 570, y: 40, width: 120, height: 80, color: "2", text: "Brakuje 1 cm do podłużnicy" },
        { id: "n6", type: "link", x: 800, y: 0, width: 220, height: 70, url: "https://www.garrettmotion.com" },
      ],
      edges: [
        { id: "e1", fromNode: "n1", fromSide: "right", toNode: "n2", toSide: "left", toEnd: "arrow" },
        { id: "e2", fromNode: "n2", fromSide: "bottom", toNode: "n3", toSide: "top", toEnd: "arrow", label: "montaż" },
        { id: "e3", fromNode: "n3", fromSide: "right", toNode: "n5", toSide: "bottom", toEnd: "arrow" },
      ],
    },
    null,
    "\t",
  ),
);

/** Pliki demo (zdjęcia) w pamięci. */
const files = new Map<string, Blob>();

/** Zastępcze "zdjęcie" (SVG), takie jak w examples/vault. */
function demoPhoto(title: string, hue: number): Blob {
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="800" height="600" viewBox="0 0 800 600"><defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="hsl(${hue} 12% 62%)"/><stop offset="1" stop-color="hsl(${hue} 14% 28%)"/></linearGradient></defs><rect width="800" height="600" fill="url(#g)"/><g fill="none" stroke="#eef1f4" stroke-width="10" stroke-linejoin="round" opacity="0.85"><rect x="250" y="210" width="300" height="180" rx="22"/><circle cx="400" cy="300" r="52"/><path d="M330 210v-40h140v40"/></g><text x="400" y="480" fill="#eef1f4" font-family="Helvetica, Arial, sans-serif" font-size="34" text-anchor="middle">${title}</text><text x="400" y="520" fill="#eef1f4" opacity="0.7" font-family="Helvetica, Arial, sans-serif" font-size="20" text-anchor="middle">zdjęcie przykładowe</text></svg>`;
  return new Blob([svg], { type: "image/svg+xml" });
}

const FILES_DIR = "projects/e36/regions/silnik/files";
files.set(`${FILES_DIR}/kolektor-zdjety.svg`, demoPhoto("Kolektor zdjęty", 210));
files.set(`${FILES_DIR}/turbo-przymiarka.svg`, demoPhoto("Przymiarka turbo", 30));
files.set(`${FILES_DIR}/turbo-przymiarka-2.svg`, demoPhoto("Przymiarka turbo: od dołu", 190));
// Vaulty w demo: przykładowe dane + puste vaulty z kreatora (tylko do podglądu
// kreatora; projekty tworzone w pustym vaulcie demo trafiają do danych przykładowych).
// `?setup` w adresie udaje pierwsze uruchomienie (brak zapamiętanych vaultów).
const DEMO_ROOT = "/Users/demo/Dokumenty/Przykładowy warsztat";
const firstRun = new URLSearchParams(location.search).has("setup");
const demoVaults: string[] = firstRun ? [] : [DEMO_ROOT];
let currentVault = DEMO_ROOT;
let lastVault: string | null = firstRun ? null : DEMO_ROOT;
const nameOf = (p: string) => p.split("/").filter(Boolean).pop() ?? p;

function remember(path: string) {
  if (!demoVaults.includes(path)) demoVaults.push(path);
  currentVault = path;
  lastVault = path;
}

let demoSettings: VaultSettings = {
  currency: "PLN",
  new_project_regions: ["Silnik", "Napęd", "Zawieszenie", "Hamulce", "Elektryka", "Nadwozie", "Wnętrze", "Ogólne"],
  hidden_modules: [],
  region_categories: [],
};
let demoTrash = { items: 3, bytes: 48_213 };
let demoMcp = { enabled: false, write: false };
let demoAgentsCurrent = false;

const listeners = new Set<() => void>();
const changed = () => listeners.forEach((cb) => cb());

/** Jak `check_base` w rdzeniu: zmieniane wartości muszą być takie jak na początku edycji. */
function checkBase(o: ObjectData, patch: ObjectPatch) {
  const base = patch.base;
  if (!base) return;
  const norm = (v: unknown) => (typeof v === "string" ? v.trim() : JSON.stringify(v ?? null));
  const check = (what: string, now: unknown, old: unknown, next: unknown) => {
    if (norm(now) !== norm(old) && norm(now) !== norm(next)) {
      throw new Error(`konflikt zapisu: ${what} zmieniono w innym miejscu`);
    }
  };
  if (patch.title !== undefined && base.title !== undefined) check("tytuł", o.title, base.title, patch.title);
  if (patch.status !== undefined && base.status !== undefined) check("status", o.status ?? "", base.status, patch.status);
  if (patch.body !== undefined && base.body !== undefined) check("treść", o.body, base.body, patch.body);
  for (const [k, v] of Object.entries(patch.fields ?? {})) {
    if (base.fields && k in base.fields) check(`pole \`${k}\``, o.fields[k], base.fields[k], v);
  }
}

export const demoBackend: Backend = {
  demo: true,
  async vaultList() {
    return {
      vaults: demoVaults
        .map((path) => ({ path, name: nameOf(path), available: true }))
        .sort((a, b) => a.name.localeCompare(b.name, "pl")),
      last: lastVault,
    };
  },
  async openVault(path) {
    if (!demoVaults.includes(path) && path !== DEMO_ROOT) {
      throw `to nie jest vault TitaniumWorkshop (brak .titanium/vault.toml): ${path}`;
    }
    remember(path);
    return summary();
  },
  async createVault(parent, name) {
    const n = name.trim();
    if (!n) throw "Podaj nazwę vaulta";
    if (/[\\/:*?"<>|]/.test(n) || n.startsWith(".")) throw "Nazwa nie może zawierać znaków / \\ : * ? \" < > |";
    const path = `${parent.replace(/\/+$/, "")}/${n}`;
    if (demoVaults.includes(path)) {
      throw `Folder „${n}” już istnieje w tej lokalizacji. Wybierz inną nazwę albo otwórz go jako istniejący vault.`;
    }
    remember(path);
    return summary();
  },
  async forgetVault(path) {
    const i = demoVaults.indexOf(path);
    if (i >= 0) demoVaults.splice(i, 1);
    if (lastVault === path) lastVault = null;
  },
  async defaultVaultLocation() {
    return "/Users/demo/Library/Mobile Documents/com~apple~CloudDocs";
  },
  async icloudDirs() {
    return [
      { path: "/Users/demo/Library/Mobile Documents/com~apple~CloudDocs", name: "" },
      { path: "/Users/demo/Documents", name: "Documents" },
    ];
  },
  async vaultSettings() {
    return clone(demoSettings);
  },
  async updateVaultSettings(patch) {
    const { save_region_category: saved, remove_region_category: removed, ...rest } = patch;
    const next = clone({ ...demoSettings, ...rest });
    if (saved) {
      const old = next.region_categories.findIndex((c) => c.id === saved.id);
      if (old >= 0) next.region_categories[old] = saved;
      else next.region_categories.push(saved);
    }
    if (removed) next.region_categories = next.region_categories.filter((c) => c.id !== removed);
    if (next.hidden_modules.length >= 8) throw "niepoprawne dane: zostaw włączony co najmniej jeden moduł";
    if (!next.currency.trim()) throw "niepoprawne dane: waluta: od 1 do 8 znaków";
    demoSettings = clone(next);
    changed();
    return clone(demoSettings);
  },
  async trashInfo() {
    return { ...demoTrash };
  },
  async emptyTrash() {
    demoTrash = { items: 0, bytes: 0 };
  },
  async agentsMdCurrent() {
    return demoAgentsCurrent;
  },
  async refreshAgentsMd() {
    demoAgentsCurrent = true;
  },
  async reveal() {
    // W przeglądarce nie ma Findera.
  },
  async appInfo() {
    return { version: "0.1.0", config_dir: "/Users/demo/Library/Application Support/app.titaniumworkshop.desktop" };
  },
  async mcpInfo(root) {
    return {
      ...demoMcp,
      name: "titanium-warsztat",
      command: "/Applications/TitaniumWorkshop.app/Contents/MacOS/titanium-workshop",
      args: [
        "mcp",
        "--vault",
        root,
        "--settings",
        "/Users/demo/Library/Application Support/app.titaniumworkshop.desktop/mcp.json",
      ],
      temporary: false,
    };
  },
  async setMcpAccess(root, access) {
    demoMcp = { ...access };
    return this.mcpInfo(root);
  },
  async setZoom(zoom) {
    document.documentElement.style.setProperty("zoom", String(zoom));
  },
  async pickFolder(title) {
    return window.prompt(title, "/Users/demo/Dokumenty");
  },
  async summary() {
    return summary();
  },
  async list(project, region, objectType) {
    return clone(
      objects
        .filter((o) => o.project === project && o.region === region && o.object_type === objectType)
        .sort((a, b) => a.path.localeCompare(b.path)),
    );
  },
  async create(project, region, objectType, title, status) {
    const t = title.trim() || "Bez tytułu";
    const base = slugify(t);
    let slug = base;
    for (let n = 2; objects.some((o) => o.project === project && o.slug === slug); n++) {
      slug = `${base}-${n}`;
    }
    const now = new Date().toISOString().slice(0, 19) + "Z";
    const o = obj(objectType, region, slug, t, status ?? null, { created: now, updated: now });
    o.project = project;
    o.path = o.path.replace("projects/e36/", `projects/${project}/`);
    objects.push(o);
    changed();
    return clone(o);
  },
  async read(path) {
    const o = objects.find((x) => x.path === path);
    if (!o) throw new Error(`Nie znaleziono: ${path}`);
    return clone(o);
  },
  async update(path, patch: ObjectPatch) {
    const o = objects.find((x) => x.path === path);
    if (!o) throw new Error(`Nie znaleziono: ${path}`);
    checkBase(o, patch);
    if (patch.title !== undefined) {
      if (!patch.title.trim()) throw new Error("tytuł nie może być pusty");
      o.title = patch.title.trim();
    }
    if (patch.status !== undefined) o.status = patch.status || null;
    if (patch.body !== undefined) o.body = patch.body;
    for (const [k, v] of Object.entries(patch.fields ?? {})) {
      if (v === null) delete o.fields[k];
      else o.fields[k] = v;
    }
    o.fields.updated = new Date().toISOString().slice(0, 19) + "Z";
    changed();
    return clone(o);
  },
  async remove(path) {
    objects = objects.filter((o) => o.path !== path);
    changed();
  },
  async listProject(project, objectType) {
    return clone(
      objects
        .filter((o) => o.project === project && o.region === null && o.object_type === objectType)
        .sort((a, b) => a.path.localeCompare(b.path)),
    );
  },
  async createProject(project, objectType, title, status) {
    const t = title.trim() || "Bez tytułu";
    const base = slugify(t);
    let slug = base;
    for (let n = 2; objects.some((o) => o.project === project && o.slug === slug); n++) slug = `${base}-${n}`;
    const now = new Date().toISOString().slice(0, 19) + "Z";
    const o = obj(objectType, null, slug, t, status ?? null, { created: now, updated: now });
    o.project = project;
    o.path = o.path.replace("projects/e36/", `projects/${project}/`);
    objects.push(o);
    changed();
    return clone(o);
  },
  async listCanvases(project, region) {
    const dir = `projects/${project}/regions/${region}/canvases/`;
    return [...canvases.entries()]
      .filter(([path]) => path.startsWith(dir))
      .map(([path, content]) => {
        let nodes = 0;
        try {
          nodes = (JSON.parse(content).nodes ?? []).length;
        } catch {
          // zła zawartość: 0
        }
        return { title: path.slice(dir.length, -".canvas".length), path, nodes };
      })
      .sort((a, b) => a.title.localeCompare(b.title, "pl"));
  },
  async createCanvas(project, region, title) {
    const base = title.replace(/[\\/:*?"<>|#^[\]]/g, " ").replace(/\s+/g, " ").trim();
    if (!base) throw new Error("nazwa tablicy nie może być pusta");
    const dir = `projects/${project}/regions/${region}/canvases`;
    let name = base;
    for (let n = 2; canvases.has(`${dir}/${name}.canvas`); n++) name = `${base} ${n}`;
    const path = `${dir}/${name}.canvas`;
    canvases.set(path, JSON.stringify({ nodes: [], edges: [] }, null, "\t"));
    changed();
    return { title: name, path, nodes: 0 };
  },
  async readCanvas(path) {
    const c = canvases.get(path);
    if (c === undefined) throw new Error(`Brak tablicy: ${path}`);
    return c;
  },
  async writeCanvas(path, content, base) {
    const now = canvases.get(path);
    if (now === undefined) throw new Error(`Brak tablicy: ${path}`);
    JSON.parse(content);
    if (base !== undefined && now.trim() !== base.trim() && now.trim() !== content.trim()) {
      throw new Error("konflikt zapisu: tablicę zmieniono w innym miejscu");
    }
    canvases.set(path, content);
    changed();
  },
  async renameCanvas(path, title) {
    const content = canvases.get(path);
    if (content === undefined) throw new Error(`Brak tablicy: ${path}`);
    const dir = path.slice(0, path.lastIndexOf("/"));
    const base = title.replace(/[\\/:*?"<>|#^[\]]/g, " ").replace(/\s+/g, " ").trim();
    if (!base) throw new Error("nazwa tablicy nie może być pusta");
    let name = base;
    for (let n = 2; canvases.has(`${dir}/${name}.canvas`) && `${dir}/${name}.canvas` !== path; n++) name = `${base} ${n}`;
    const next = `${dir}/${name}.canvas`;
    canvases.delete(path);
    canvases.set(next, content);
    changed();
    return { title: name, path: next, nodes: (JSON.parse(content).nodes ?? []).length };
  },
  async deleteCanvas(path) {
    canvases.delete(path);
    changed();
  },
  async search(query, limit = 30) {
    const fold = (s: string) =>
      s.toLowerCase().normalize("NFD").replace(/[\u0300-\u036f]/g, "").replace(/ł/g, "l");
    const q = fold(query.trim());
    const terms = q.split(/\s+/).filter(Boolean);
    if (terms.length === 0) return [];
    const plain = (b: string) =>
      b
        .replace(/!\[\[[^\]]*\]\]/g, " ")
        .replace(/\[\[([^\]|]+)\|([^\]]+)\]\]/g, "$2")
        .replace(/\[\[([^\]]+)\]\]/g, "$1")
        .replace(/[#*_`>|]/g, " ")
        .replace(/\s+/g, " ")
        .trim();
    const hits = objects
      .filter((o) => o.object_type !== "project" && o.object_type !== "region")
      .flatMap((o) => {
        const title = fold(o.title);
        const text = plain(o.body);
        const folded = fold(text);
        if (!terms.every((t) => title.includes(t) || folded.includes(t) || o.slug.includes(t))) return [];
        const inTitle = terms.every((t) => title.includes(t));
        const score = title.startsWith(q) ? 100 : title.includes(q) ? 80 : inTitle ? 60 : 20;
        let snippet = "";
        if (!inTitle) {
          const t = terms.find((x) => !title.includes(x)) ?? terms[0];
          const at = folded.indexOf(t);
          if (at >= 0) {
            const start = Math.max(0, at - 40);
            const end = Math.min(text.length, at + t.length + 80);
            snippet = `${start > 0 ? "…" : ""}${text.slice(start, end)}${end < text.length ? "…" : ""}`;
          }
        }
        return [{ hit: { ...toRef(o), project: o.project ?? "e36", snippet }, score }];
      })
      .sort((a, b) => b.score - a.score || a.hit.title.length - b.hit.title.length);
    return clone(hits.slice(0, limit).map((h) => h.hit));
  },
  async createProjectFolder(title) {
    const t = title.trim();
    if (!t) throw new Error("nazwa nie może być pusta");
    let slug = slugify(t);
    for (let n = 2; PROJECTS[slug]; n++) slug = `${slugify(t)}-${n}`;
    PROJECTS[slug] = { title: t, archived: false, regions: {} };
    changed();
    const o = obj("project", null, "project", t, "w-trakcie");
    o.project = slug;
    o.path = `projects/${slug}/project.md`;
    return clone(o);
  },
  async createRegion(project, title) {
    const p = PROJECTS[project];
    const t = title.trim();
    if (!p) throw new Error(`Brak projektu: ${project}`);
    if (!t) throw new Error("nazwa nie może być pusta");
    let slug = slugify(t);
    for (let n = 2; p.regions[slug]; n++) slug = `${slugify(t)}-${n}`;
    p.regions[slug] = { title: t, archived: false };
    changed();
    const o = obj("region", slug, "region", t, null);
    o.project = project;
    o.path = `projects/${project}/regions/${slug}/region.md`;
    return clone(o);
  },
  async updateContainer(project, region, patch) {
    const p = PROJECTS[project];
    const target = region ? p?.regions[region] : p;
    if (!target) throw new Error(`Brak: ${region ?? project}`);
    const title = patch.title?.trim();
    if (title === "") throw new Error("tytuł nie może być pusty");
    const base = patch.base?.title;
    if (title && base !== undefined && target.title !== base && target.title !== title) {
      throw new Error("konflikt zapisu: tytuł zmieniono w innym miejscu");
    }
    if (title) target.title = title;
    if (!region && patch.fields && "icon" in patch.fields) {
      p.icon = typeof patch.fields.icon === "string" ? patch.fields.icon : undefined;
    }
    changed();
  },
  async setArchived(project, region, archived) {
    const p = PROJECTS[project];
    if (!p) throw new Error(`Brak projektu: ${project}`);
    if (region) {
      if (!p.regions[region]) throw new Error(`Brak regionu: ${region}`);
      p.regions[region].archived = archived;
    } else {
      p.archived = archived;
    }
    changed();
  },
  async deleteArchived(project, region) {
    const p = PROJECTS[project];
    if (!p) throw new Error(`Brak projektu: ${project}`);
    if (region) {
      if (!p.regions[region]?.archived) throw new Error("można usunąć tylko zarchiwizowany region");
      delete p.regions[region];
      objects = objects.filter((o) => !(o.project === project && o.region === region));
    } else {
      if (!p.archived) throw new Error("można usunąć tylko zarchiwizowany projekt");
      delete PROJECTS[project];
      objects = objects.filter((o) => o.project !== project);
    }
    changed();
  },
  async projectObjects(project) {
    return objects.filter((o) => o.project === project).map(toRef);
  },
  async backlinks(project, slug) {
    const target = slug.toLowerCase();
    return objects
      .filter((o) => o.project === project && o.slug.toLowerCase() !== target && linksOf(o).includes(target))
      .map(toRef);
  },
  async saveAttachment(project, region, file) {
    const dot = file.name.lastIndexOf(".");
    const ext = dot > 0 ? file.name.slice(dot + 1).toLowerCase() : "bin";
    const base = slugify(dot > 0 ? file.name.slice(0, dot) : file.name) || "plik";
    const dir = `projects/${project}/regions/${region}/files`;
    let path = `${dir}/${base}.${ext}`;
    for (let n = 2; files.has(path); n++) path = `${dir}/${base}-${n}.${ext}`;
    files.set(path, file);
    return path;
  },
  async readFile(path) {
    const f = files.get(path);
    if (!f) throw new Error(`Brak pliku: ${path}`);
    return f;
  },
  async onChange(cb) {
    listeners.add(cb);
    return () => listeners.delete(cb);
  },
  // W przeglądarce kartę zamyka przeglądarka.
  onClose: async () => () => {},
  closeApp: async () => {},
  sync: demoSync,
  server: demoServer,
};
