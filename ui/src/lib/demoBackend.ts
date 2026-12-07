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
import { codeDistance, codeError, MAX_DISTANCE, normalizeCode, placeCode, randomCode } from "./storage";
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
  storage: "storage",
  file: "file-notes",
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
      engine: { title: "Engine", archived: false },
      suspension: { title: "Suspension", archived: false },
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

// Dane po angielsku (zrzuty do README). Klucze statusów, rodzajów i kategorii
// zostają jak w formacie plików (np. `do-zrobienia`), interfejs je tłumaczy.
let objects: ObjectData[] = [
  obj("assumption", null, "total-budget", "Total budget 10,000 €", "aktywne", { kind: "ograniczenie", budget: 10000 }),
  obj("assumption", "engine", "engine-budget", "Engine budget 4,000 €", "aktywne", {
    kind: "ograniczenie",
    budget: 4000,
  }),
  obj("expense", "engine", "dyno-baseline", "Dyno: baseline before the build", null, {
    amount: 90,
    date: "2026-11-05",
    category: "uslugi",
    vendor: "Dyno Garage",
  }),
  obj("expense", "engine", "torque-wrench", "Torque wrench 20–200 Nm", null, {
    amount: 75,
    date: "2026-11-08",
    category: "narzedzia",
    vendor: "Tool Depot",
  }),
  obj("expense", "engine", "turbo-shipping", "Turbo shipping", null, {
    amount: 20,
    date: "2026-11-21",
    category: "transport",
  }),
  obj("expense", "engine", "oil-and-filter", "5W-40 oil and filter", null, {
    amount: 65,
    date: "2026-11-27",
    category: "chemia",
  }),
  obj("expense", "suspension", "wheel-alignment", "Wheel alignment", null, {
    amount: 60,
    date: "2026-11-15",
    category: "uslugi",
    vendor: "Tyre Service",
  }),
  obj("assumption", null, "power-goal", "300 hp at the wheels", "aktywne", { kind: "cel" }),
  obj("assumption", "engine", "turbo-not-supercharger", "Turbo instead of a supercharger", "aktywne", {
    kind: "decyzja",
    plan: "[[turbo-vs-supercharger]]",
  }),
  obj(
    "plan",
    "engine",
    "ecu-tune",
    "ECU tune for the turbo",
    "research",
    {
      cost_estimate: 1000,
      time_estimate: "2 weekends",
      variants: [
        { name: "Speeduino", cost: 400, pros: "cheap, open source", cons: "lots of tuning" },
        { name: "MaxxECU Mini", cost: 1600, pros: "base maps, support", cons: "expensive" },
        { name: "Modified MS41", cost: 650, pros: "stock wiring loom", cons: "limits with boost" },
      ],
    },
    "\nNeeded: control for 440 cc injectors and a 3 bar MAP sensor.\n\n> [!question] To check\n> Can the MS41 read a MAP sensor without an adapter?\n",
  ),
  obj(
    "plan",
    "engine",
    "turbo-vs-supercharger",
    "Forced induction: turbo or supercharger",
    "zaplanowane",
    {
      cost_estimate: 4000,
      time_estimate: "a month",
      variants: [
        { name: "Turbo GT2860RS", cost: 2300, pros: "power, headroom", cons: "lag, more work" },
        { name: "Supercharger", cost: 3300, pros: "linear power", cons: "expensive, less headroom" },
      ],
      chosen: "Turbo GT2860RS",
      decision: "[[turbo-not-supercharger]]",
      steps: [
        { title: "Remove the exhaust manifold", task: "[[remove-exhaust-manifold]]" },
        { title: "Fit the turbo", task: "[[fit-turbo]]" },
        { title: "Tune on the dyno" },
      ],
    },
    "\nGoal: 300 hp within the 4,000 € engine budget.\n",
  ),
  obj("plan", "engine", "lighter-flywheel", "Lighter flywheel", "pomysl"),
  obj(
    "task",
    "engine",
    "remove-exhaust-manifold",
    "Remove the exhaust manifold",
    "zrobione",
    {},
    "\n- [x] Remove the heat shields\n- [x] Take off the manifold\n\nThe stock manifold went to [[box-engine-ancillaries]].\n",
  ),
  obj(
    "task",
    "engine",
    "fit-turbo",
    "Fit the turbo",
    "w-trakcie",
    { due: "2026-12-15", plan: "[[turbo-vs-supercharger]]", parts: ["[[turbo-gt2860]]"] },
    "\n## Plan\n- [x] Remove the old manifold\n- [ ] Mount the turbo\n- [ ] Connect oil and coolant\n\nCheck the shaft play before fitting.\n",
  ),
  obj("task", "engine", "head-gasket", "Replace the head gasket", "wstrzymane", {
    due: "2026-11-20",
  }),
  obj(
    "task",
    "engine",
    "turbo-oil-lines",
    "Turbo oil lines",
    "do-zrobienia",
    { due: "2026-12-10" },
    "\n- [ ] Feed: AN4 braided line\n- [ ] Return: AN10 to the oil pan\n- [ ] Leak test\n",
  ),
  obj("task", "engine", "intercooler", "Fit the intercooler and piping", "do-zrobienia", {}, "\n- [ ] Test fit behind the bumper\n- [ ] Cut the pipes\n- [ ] T-bolt clamps\n"),
  obj("task", "engine", "wideband-sensor", "Wideband lambda sensor", "do-zrobienia", { due: "2026-12-20" }),
  obj("task", "engine", "fuel-pump", "Higher-flow fuel pump", "w-trakcie", {}, "\n- [x] Order a Walbro 255\n- [ ] Swap it in the tank\n"),
  obj("task", "engine", "compression-test-task", "Compression test before the build", "zrobione", {}, "\n- [x] All cylinders\n- [x] Write it in the log\n"),
  obj("task", "engine", "buy-tools", "Torque wrench and sockets", "zrobione"),
  obj(
    "note",
    "engine",
    "compression-test",
    "Compression test 12 Nov",
    null,
    {},
    "\n| Cylinder | bar |\n|---|---|\n| 1 | 12.1 |\n| 2 | 12.0 |\n| 3 | 11.9 |\n| 4 | 12.2 |\n| 5 | 12.0 |\n| 6 | 11.8 |\n\n> [!note]\n> Even results, the engine is fine for boost.\n\n> [!warning] Before fitting the turbo\n> Check the shaft play. Next: [[fit-turbo|Fit the turbo]].\n",
  ),
  obj(
    "note",
    "engine",
    "choosing-a-turbo",
    "Choosing a turbo",
    null,
    {},
    "\nOptions for the **300 hp** goal.\n\n| Turbo | Max power | Full boost | Price |\n| --- | --- | --- | --- |\n| GT2860RS | ~320 hp | from 3200 rpm | 2,300 € |\n| GT3076R | ~420 hp | from 3900 rpm | 2,900 € |\n\n> [!warning] Check before buying\n> Shaft play and whether the T25 flange fits the manifold.\n\nAirflow at 300 hp: $\\dot{m} \\approx \\frac{P}{10} = 30\\ \\text{lb/min}$.\n\nChoice: [[turbo-gt2860|Garrett GT2860RS turbo]].\n",
  ),
  obj("part", "engine", "turbo-gt2860", "Garrett GT2860RS turbo", "zamowiona", {
    manufacturer: "Garrett",
    part_number: "836026-5001S",
    shop: "Turbo-Tec",
    link: "https://example.com/gt2860rs",
    price: 2300,
    quantity: 1,
    ordered: "2026-11-20",
  }),
  obj("part", "engine", "exhaust-manifold", "T25 exhaust manifold (top mount)", "dostarczona", {
    manufacturer: "Wiseguy",
    shop: "eBay",
    price: 450,
    quantity: 1,
    ordered: "2026-11-10",
  }),
  obj("part", "engine", "injectors-440", "440 cc injectors", "planowana", {
    manufacturer: "Bosch",
    part_number: "0 280 155 968",
    price: 55,
    quantity: 6,
  }),
  obj("part", "engine", "mls-head-gasket", "MLS head gasket", "planowana", {
    manufacturer: "Cometic",
    shop: "Kuhn Motorsport",
  }),
  obj("part", "engine", "stock-manifold", "Stock exhaust manifold", "do-sprzedazy", {
    price: 80,
    location: "[[box-engine-ancillaries]]",
  }),
  obj("part", "engine", "stock-pistons", "Stock M52 pistons and rods", "zdemontowana", {
    manufacturer: "BMW",
    quantity: 6,
    location: "[[box-pistons-and-rods]]",
  }, "\nNumbered 1–6 with a marker. Kept in case the forged set is late.\n"),
  obj("part", "engine", "stock-intake", "Stock intake manifold", "zdemontowana", {
    manufacturer: "BMW",
    location: "[[box-engine-ancillaries]]",
  }),
  obj("storage", "engine", "garage-shelf", "Garage shelf", null, { code: "AH4", kind: "regal", photo: "[[projects/e36/regions/engine/files/garage-shelf.svg]]" }, "\nMetal shelf on the left wall of the garage, four levels.\n"),
  obj("storage", "engine", "shelf-2", "Shelf 2 (middle)", null, { code: "NE3", kind: "polka", in: "[[garage-shelf]]" }),
  obj("storage", "engine", "box-pistons-and-rods", "Box: pistons and rods", null, { code: "K7M", kind: "pudlo", in: "[[shelf-2]]", photo: "[[projects/e36/regions/engine/files/box-k7m.svg]]" }, "\nStock M52 pistons and rods from the teardown, numbered 1–6. Bearing shells in zip bags.\n\n- Pistons with rings\n- Rods with bolts\n- Main and rod bearing shells\n"),
  obj("storage", "engine", "box-engine-ancillaries", "Box: engine ancillaries", null, { code: "RD3", kind: "pudlo", in: "[[shelf-2]]", photo: "[[projects/e36/regions/engine/files/box-rd3.svg]]" }, "\nStock exhaust and intake manifolds, heat shields and the old manifold bolts (worn, replace).\n"),
  obj("storage", "engine", "bolt-drawer", "Bolt drawer", null, { code: "J9P", kind: "szuflada", in: "[[garage-shelf]]" }, "\nLabelled zip bags with bolts from the teardown, one bag per part.\n"),
  obj("storage", "suspension", "box-stock-shocks", "Box: stock shocks", null, { code: "WX9", kind: "pudlo", in: "[[garage-shelf]]" }, "\nStock shocks and springs. To sell once the coilovers are in.\n"),
  obj("spec", "engine", "oil", "Engine oil", null, { category: "plyny", value: "6.5 l 5W-40" }),
  obj("spec", "engine", "torque-manifold-turbo", "Torque: manifold and turbo", null, {
    category: "moment",
    source: "BMW TIS + Garrett manual",
    items: [
      { name: "Manifold to head bolts", value: "25", unit: "Nm" },
      { name: "Turbo to manifold nuts", value: "30", unit: "Nm", note: "with copper grease" },
      { name: "Downpipe elbow", value: "20", unit: "Nm" },
      { name: "Oil feed line (banjo)", value: "18", unit: "Nm" },
    ],
  }, "\n> [!warning] Order\n> Tighten from the centre outwards, in two passes.\n"),
  obj("spec", "engine", "torque-cylinder-head", "Torque: M52 cylinder head", null, {
    category: "moment",
    source: "BMW TIS",
    items: [
      { name: "Stage 1", value: "40", unit: "Nm" },
      { name: "Stage 2", value: "90", unit: "°" },
      { name: "Stage 3", value: "90", unit: "°" },
    ],
  }, "\n> [!danger] Single-use bolts\n> Always use new head bolts.\n"),
  obj("spec", "engine", "coolant", "Coolant", null, {
    category: "plyny",
    items: [
      { name: "System capacity", value: "10.5", unit: "l" },
      { name: "Type", value: "G48", note: "50/50 with distilled water" },
    ],
  }),
  obj("spec", "engine", "car-codes", "Car codes", null, {
    category: "kody",
    items: [
      { name: "Engine", value: "M52B28" },
      { name: "Paint code", value: "309", note: "Arktissilber metallic" },
      { name: "Gearbox", value: "ZF 5HP18" },
    ],
  }),
  obj("log", "engine", "2026-10-30-purchase-and-inspection", "Bought the car, first inspection", null, { date: "2026-10-30", hours: 2 }, "\nPicked up the car. The engine runs smoothly, with a small oil leak from the valve cover.\n\n> [!warning] To check\n> Play in the front control arms.\n"),
  obj("log", "engine", "2026-11-12-manifold-removed", "Manifold removed", null, { date: "2026-11-12", hours: 3 }, "\nTook off the stock manifold; two bolts had to be drilled out. Task: [[remove-exhaust-manifold]].\n\n![[projects/e36/regions/engine/files/manifold-removed.svg]]\n"),
  obj("log", "engine", "2026-11-12-compression-test", "Compression test", null, { date: "2026-11-12", hours: 1.5 }, "\nResults in the note [[compression-test|Compression test 12 Nov]]: even, ready for boost.\n"),
  obj("log", "engine", "2026-11-24-turbo-test-fit", "Turbo test fit", null, { date: "2026-11-24", hours: 4 }, "\nTest-fitted the turbo on the new [[exhaust-manifold]]. It is about 1 cm short of the chassis rail, so the intake pipe needs rework.\n\n![[projects/e36/regions/engine/files/turbo-test-fit.svg]] ![[projects/e36/regions/engine/files/turbo-test-fit-2.svg]]\n"),
  obj(
    "task",
    "suspension",
    "coilovers",
    "Swap the shocks for coilovers",
    "do-zrobienia",
  ),
  obj("spec", "suspension", "alignment", "Alignment settings", null, {
    category: "wymiary",
    source: "street and track setup",
    items: [
      { name: "Front toe (total)", value: "0°10′" },
      { name: "Front camber", value: "−1°30′" },
      { name: "Rear camber", value: "−2°00′" },
    ],
  }),
  obj("part", "suspension", "coilover-kit", "Coilover kit", "planowana", {
    manufacturer: "BC Racing",
    part_number: "BR-RA",
    price: 1150,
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
      delete counts.file;
      const nFiles = [...files.keys()].filter((k) => k.startsWith(`projects/${slug}/regions/${rslug}/documents/`)).length;
      if (nFiles > 0) counts.file = nFiles;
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
const CANVAS_DIR = "projects/e36/regions/engine/canvases";
canvases.set(
  `${CANVAS_DIR}/Boost plan.canvas`,
  JSON.stringify(
    {
      nodes: [
        { id: "g1", type: "group", x: -40, y: -60, width: 760, height: 360, label: "Forced induction" },
        { id: "n1", type: "text", x: 0, y: 0, width: 220, height: 100, color: "4", text: "# Goal\n300 hp at the wheels\nengine budget 4,000 €" },
        { id: "n2", type: "file", x: 300, y: -10, width: 240, height: 70, file: "projects/e36/regions/engine/parts/turbo-gt2860.md" },
        { id: "n3", type: "file", x: 300, y: 110, width: 240, height: 70, file: "projects/e36/regions/engine/tasks/fit-turbo.md" },
        { id: "n4", type: "file", x: 0, y: 140, width: 220, height: 140, file: "projects/e36/regions/engine/files/turbo-test-fit.svg" },
        { id: "n5", type: "text", x: 570, y: 40, width: 120, height: 80, color: "2", text: "1 cm short of the chassis rail" },
        { id: "n6", type: "link", x: 800, y: 0, width: 220, height: 70, url: "https://www.garrettmotion.com" },
      ],
      edges: [
        { id: "e1", fromNode: "n1", fromSide: "right", toNode: "n2", toSide: "left", toEnd: "arrow" },
        { id: "e2", fromNode: "n2", fromSide: "bottom", toNode: "n3", toSide: "top", toEnd: "arrow", label: "fitting" },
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
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="800" height="600" viewBox="0 0 800 600"><defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="hsl(${hue} 12% 62%)"/><stop offset="1" stop-color="hsl(${hue} 14% 28%)"/></linearGradient></defs><rect width="800" height="600" fill="url(#g)"/><g fill="none" stroke="#eef1f4" stroke-width="10" stroke-linejoin="round" opacity="0.85"><rect x="250" y="210" width="300" height="180" rx="22"/><circle cx="400" cy="300" r="52"/><path d="M330 210v-40h140v40"/></g><text x="400" y="480" fill="#eef1f4" font-family="Helvetica, Arial, sans-serif" font-size="34" text-anchor="middle">${title}</text><text x="400" y="520" fill="#eef1f4" opacity="0.7" font-family="Helvetica, Arial, sans-serif" font-size="20" text-anchor="middle">sample photo</text></svg>`;
  return new Blob([svg], { type: "image/svg+xml" });
}

const FILES_DIR = "projects/e36/regions/engine/files";
files.set(`${FILES_DIR}/manifold-removed.svg`, demoPhoto("Manifold removed", 210));
files.set(`${FILES_DIR}/turbo-test-fit.svg`, demoPhoto("Turbo test fit", 30));
files.set(`${FILES_DIR}/turbo-test-fit-2.svg`, demoPhoto("Turbo test fit: from below", 190));
files.set(`${FILES_DIR}/garage-shelf.svg`, demoPhoto("Garage shelf AH4", 120));
files.set(`${FILES_DIR}/box-k7m.svg`, demoPhoto("Box K7M: pistons", 25));
files.set(`${FILES_DIR}/box-rd3.svg`, demoPhoto("Box RD3: ancillaries", 260));
const DOCS_DIR = "projects/e36/regions/engine/documents";
files.set(`${DOCS_DIR}/engine-bay.svg`, demoPhoto("Engine bay", 30));
files.set(`${DOCS_DIR}/Lists/shopping-list.txt`, new Blob(["Manifold gasket\nM8 x 30 bolts, 12 pcs\n5W-40 oil, 6 l\n"]));
/** Foldery modułu Pliki, np. `<region>/documents/Lists` (razem z pustymi). */
let folders = new Set([`${DOCS_DIR}/Lists`, `${DOCS_DIR}/Invoices`]);
/** Daty zmiany plików. */
const fileTimes = new Map<string, number>([...files.keys()].map((k) => [k, Date.UTC(2026, 10, 24, 18)]));
objects.push(
  obj("file", "engine", "engine-bay-demo01", "Engine bay", null, {
    file: `${DOCS_DIR}/engine-bay.svg`,
    marks: [
      { id: "m1", x: 0.5, y: 0.5, color: "1", label: "1 cm short of the chassis rail" },
      { id: "m2", x: 0.33, y: 0.38, color: "4", label: "Oil line" },
    ],
  }),
);

const docsDir = (project: string, region: string) => `projects/${project}/regions/${region}/documents`;

/** Zapisuje nowy plik w folderze, bez nadpisywania. */
function addFile(dir: string, file: File): string {
  const dot = file.name.lastIndexOf(".");
  const ext = dot > 0 ? file.name.slice(dot + 1).toLowerCase() : "bin";
  const base = slugify(dot > 0 ? file.name.slice(0, dot) : file.name) || "plik";
  return putFile(`${dir}/${base}.${ext}`, file, Date.now());
}

function putFile(wanted: string, blob: Blob, time: number): string {
  let path = wanted;
  for (let n = 2; files.has(path); n++) path = wanted.replace(/(\.[^./]*)$/, `-${n}$1`);
  files.set(path, blob);
  fileTimes.set(path, time);
  return path;
}

/** Przenosi plik albo folder i aktualizuje opisy. */
function relocate(from: string, to: string) {
  const next = (p: string) => (p === from || p.startsWith(`${from}/`) ? to + p.slice(from.length) : p);
  for (const [path, blob] of [...files]) {
    if (next(path) === path) continue;
    files.set(next(path), blob);
    fileTimes.set(next(path), fileTimes.get(path) ?? 0);
    files.delete(path);
  }
  folders = new Set([...folders].map(next));
  for (const o of objects) {
    if (o.object_type === "file") o.fields.file = next(String(o.fields.file));
  }
}

function usesOf(path: string) {
  const isFolder = folders.has(path);
  const needle = isFolder ? `${path}/` : path;
  const own = (p: unknown) => typeof p === "string" && (p === path || (isFolder && p.startsWith(needle)));
  const inObjects = objects
    .filter((o) => !(o.object_type === "file" && own(o.fields.file)))
    .filter((o) => `${o.body}${JSON.stringify(o.fields)}`.includes(needle))
    .map((o) => ({ title: o.title, path: o.path }));
  const inCanvases = [...canvases.entries()]
    .filter(([, text]) => text.includes(needle))
    .map(([p]) => ({ title: p.split("/").pop()!.replace(/\.canvas$/, ""), path: p }));
  return [...inObjects, ...inCanvases];
}

/** Usuwa załączniki z regionu, o których była mowa tylko w usuniętym tekście. */
function trashUnused(text: string, owner: string, drafts: string) {
  const dir = `${owner.split("/").slice(0, 4).join("/")}/files/`;
  for (const path of [...files.keys()]) {
    if (!path.startsWith(dir) || !text.includes(path) || drafts.includes(path)) continue;
    if (usesOf(path).length === 0 && notesOf(path).length === 0) files.delete(path);
  }
}

function checkUnused(path: string) {
  const uses = usesOf(path);
  if (uses.length > 0) {
    throw `niepoprawne dane: po tej zmianie przestałyby działać linki w: ${uses.map((u) => u.title).join(", ")}`;
  }
}

function freeFolder(dir: string, nameIn: string, current?: string): string {
  const name = nameIn.trim();
  if (!name || /[\\/:*?"<>|#^[\]]/.test(name) || /^\.|\.$/.test(name)) throw "niepoprawne dane: niedozwolona nazwa folderu";
  const path = `${dir}/${name}`;
  if ([...folders].some((f) => f !== current && f.toLowerCase() === path.toLowerCase())) {
    throw `niepoprawne dane: „${name}” już istnieje w tym miejscu`;
  }
  return path;
}

/** Opisy pliku (zwykle najwyżej jeden). */
const notesOf = (path: string) => objects.filter((o) => o.object_type === "file" && o.fields.file === path);

// Vaulty w demo: przykładowe dane + puste vaulty z kreatora (tylko do podglądu
// kreatora; projekty tworzone w pustym vaulcie demo trafiają do danych przykładowych).
// `?setup` w adresie udaje pierwsze uruchomienie (brak zapamiętanych vaultów).
const DEMO_ROOT = "/Users/demo/Documents/Sample workshop";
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
  currency: "EUR",
  new_project_regions: ["Engine", "Drivetrain", "Suspension", "Brakes", "Electrics", "Body", "Interior", "General"],
  hidden_modules: [],
  region_categories: [],
  task_statuses: [
    { key: "do-zrobienia", name: "", done: false },
    { key: "w-trakcie", name: "", done: false },
    { key: "wstrzymane", name: "", done: false },
    { key: "zrobione", name: "", done: true },
  ],
};
let demoTrash = { items: 3, bytes: 48_213 };
let demoMcp = { enabled: false, write: false };
let demoAgentsCurrent = false;

const listeners = new Set<() => void>();
const changed = () => listeners.forEach((cb) => cb());

/** Jak `locate` w rdzeniu: obiekt o danym `id`, nawet gdy plik ma już inną nazwę. */
function locate(path: string, id?: string): ObjectData {
  const dir = path.slice(0, path.lastIndexOf("/") + 1);
  const at = objects.find((o) => o.path === path);
  if (at && (!id || at.id === id)) return at;
  const moved = id ? objects.find((o) => o.id === id && o.path.startsWith(dir)) : undefined;
  if (moved) return moved;
  throw new Error(at ? "konflikt zapisu: pod tą nazwą jest teraz inny obiekt" : `Nie znaleziono: ${path}`);
}

function nameSource(o: ObjectData): string {
  const date = String(o.fields.date ?? o.fields.created ?? "").slice(0, 10);
  return o.object_type === "log" && date && !o.title.startsWith(date) ? `${date} ${o.title}` : o.title;
}

/** Nowa nazwa pliku (bez `.md`) albo `null`, gdy obecna pasuje do tytułu. */
function newName(o: ObjectData): string | null {
  const wanted = slugify(nameSource(o));
  const taken = (slug: string) => objects.some((x) => x !== o && x.project === o.project && x.slug === slug);
  if (o.object_type === "file" || o.slug === wanted) return null;
  if (taken(wanted) && o.slug.startsWith(`${wanted}-`) && /^\d+$/.test(o.slug.slice(wanted.length + 1))) return null;
  let slug = wanted;
  for (let n = 2; taken(slug); n++) slug = `${wanted}-${n}`;
  return slug;
}

/** Jak `rename_to_title` w rdzeniu: nowa nazwa pliku i linki do niego. */
function renameToTitle(o: ObjectData) {
  const slug = newName(o);
  if (!slug) return;
  const [oldSlug, oldPath] = [o.slug.toLowerCase(), o.path];
  o.slug = slug;
  o.path = oldPath.replace(/[^/]+$/, `${slug}.md`);
  const relink = (text: string) =>
    text.replace(/\[\[([^\]|#\n\\]+)/g, (all, target: string) =>
      target.trim().toLowerCase() === oldSlug ? all.replace(target.trim(), slug) : all,
    );
  for (const x of objects.filter((x) => x.project === o.project)) {
    x.body = relink(x.body);
    x.fields = JSON.parse(relink(JSON.stringify(x.fields)));
  }
  for (const [key, text] of canvases) {
    canvases.set(key, relink(text).replaceAll(JSON.stringify(oldPath), JSON.stringify(o.path)));
  }
}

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

/** Kody miejsc w całym vaulcie (bez miejsca `except`). */
const allCodes = (except?: string) =>
  objects.filter((o) => o.object_type === "storage" && o.id !== except).map(placeCode).filter(Boolean);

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
    const { save_region_category: saved, remove_region_category: removed, task_statuses: columns, move_tasks, ...rest } = patch;
    const next = clone({ ...demoSettings, ...rest });
    if (columns) {
      if (columns.length === 0) throw "niepoprawne dane: zostaw co najmniej jedną kolumnę zadań";
      const list: typeof columns = [];
      for (const c of columns) {
        const name = c.name.trim();
        if (!name && !c.key) throw "niepoprawne dane: kolumna musi mieć nazwę";
        let key = c.key;
        if (!key) {
          key = slugify(name);
          for (let n = 2; list.some((o) => o.key === key) || next.task_statuses.some((o) => o.key === key); n++) key = `${slugify(name)}-${n}`;
        }
        list.push({ key, name, done: c.done });
      }
      next.task_statuses = list;
    }
    for (const [from, to] of Object.entries(move_tasks ?? {})) {
      for (const o of objects) if (o.object_type === "task" && o.status === from) o.status = to;
    }
    if (saved) {
      const old = next.region_categories.findIndex((c) => c.id === saved.id);
      if (old >= 0) next.region_categories[old] = saved;
      else next.region_categories.push(saved);
    }
    if (removed) next.region_categories = next.region_categories.filter((c) => c.id !== removed);
    if (next.hidden_modules.length >= 10) throw "niepoprawne dane: zostaw włączony co najmniej jeden moduł";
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
    const code = objectType === "storage" ? randomCode(allCodes()) : null;
    const t = title.trim() || "Bez tytułu";
    const base = slugify(t);
    let slug = base;
    for (let n = 2; objects.some((o) => o.project === project && o.slug === slug); n++) {
      slug = `${base}-${n}`;
    }
    const now = new Date().toISOString().slice(0, 19) + "Z";
    const o = obj(objectType, region, slug, t, status ?? null, { created: now, updated: now });
    if (code) o.fields.code = code;
    o.project = project;
    o.path = o.path.replace("projects/e36/", `projects/${project}/`);
    objects.push(o);
    changed();
    return clone(o);
  },
  async read(path, id) {
    return clone(locate(path, id));
  },
  async update(path, patch: ObjectPatch) {
    const o = locate(path, patch.base?.id);
    checkBase(o, patch);
    const before = nameSource(o);
    const code = patch.fields?.code;
    if (o.object_type === "storage" && code !== undefined && code !== null) {
      const err = codeError(String(code));
      if (err) throw `niepoprawne dane: ${err}`;
      const norm = normalizeCode(String(code));
      if (allCodes(o.id).includes(norm)) throw `niepoprawne dane: kod ${norm} ma już inne miejsce w magazynie`;
      patch = { ...patch, fields: { ...patch.fields, code: norm } };
    }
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
    if (nameSource(o) !== before) renameToTitle(o);
    changed();
    return clone(o);
  },
  async storagePlaces(project) {
    return clone(objects.filter((o) => o.project === project && o.object_type === "storage"));
  },
  async findCode(query, limit) {
    const q = normalizeCode(query);
    if (q.length < 2) return [];
    return objects
      .filter((o) => o.object_type === "storage" && placeCode(o))
      .map((o) => {
        const code = placeCode(o);
        return { code, exact: code === q, distance: codeDistance(q, code), project: o.project ?? "", object: toRef(o) };
      })
      .filter((m) => m.distance <= MAX_DISTANCE)
      .sort((a, b) => a.distance - b.distance || a.code.localeCompare(b.code))
      .slice(0, Math.max(1, limit ?? 10));
  },
  async scanCode(photo) {
    // W wersji demo nie ma OCR: „odczytany tekst” to nazwa pliku zdjęcia (np. K7M.jpg).
    const lines = [photo.name.replace(/\.[^.]+$/, "")];
    return { lines, matches: await this.findCode(lines[0], 8) };
  },
  async suggestCode() {
    return randomCode(allCodes());
  },
  async misnamed() {
    return objects.flatMap((o) => {
      const name = newName(o);
      return name ? [{ title: o.title, path: o.path, name: `${name}.md` }] : [];
    });
  },
  async fixNames(paths) {
    for (const path of paths) renameToTitle(locate(path));
    changed();
    return [];
  },
  async remove(path, id, _root, drafts) {
    const gone = locate(path, id);
    objects = objects.filter((o) => o !== gone);
    // Zdjęcie główne miejsca (pole `photo`) idzie do kosza razem z nim.
    trashUnused(`${gone.body}\n${JSON.stringify(gone.fields)}`, gone.path, drafts);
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
  async deleteCanvas(path, _root, drafts) {
    const gone = canvases.get(path) ?? "";
    canvases.delete(path);
    trashUnused(gone, path, drafts);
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
    const path = addFile(`projects/${project}/regions/${region}/files`, file);
    changed();
    return path;
  },
  async readFile(path) {
    const f = files.get(path);
    if (!f) throw new Error(`Brak pliku: ${path}`);
    return f;
  },
  async listFiles(project, region) {
    const dir = `${docsDir(project, region)}/`;
    return {
      files: [...files.entries()]
        .filter(([path]) => path.startsWith(dir))
        .map(([path, f]) => ({ name: path.slice(dir.length), path, size: f.size, modified: fileTimes.get(path) ?? 0 }))
        .sort((a, b) => a.name.localeCompare(b.name)),
      folders: [...folders].filter((f) => f.startsWith(dir)).map((f) => f.slice(dir.length)).sort(),
    };
  },
  async saveFile(project, region, folder, file) {
    const path = addFile([docsDir(project, region), folder].filter(Boolean).join("/"), file);
    changed();
    return path;
  },
  async createFolder(project, region, parent, name) {
    const dir = docsDir(project, region);
    const path = freeFolder([dir, parent].filter(Boolean).join("/"), name);
    folders.add(path);
    changed();
    return path.slice(dir.length + 1);
  },
  async renameFolder(project, region, folder, name) {
    const dir = docsDir(project, region);
    const from = `${dir}/${folder}`;
    const to = freeFolder(from.slice(0, from.lastIndexOf("/")), name, from);
    if (to !== from) {
      checkUnused(from);
      relocate(from, to);
      changed();
    }
    return to.slice(dir.length + 1);
  },
  async deleteFolder(project, region, folder) {
    const dir = `${docsDir(project, region)}/${folder}`;
    const inside = (p: unknown) => typeof p === "string" && (p === dir || p.startsWith(`${dir}/`));
    for (const path of [...files.keys()]) if (inside(path)) files.delete(path);
    folders = new Set([...folders].filter((f) => !inside(f)));
    objects = objects.filter((o) => !(o.object_type === "file" && inside(o.fields.file)));
    changed();
  },
  async moveFile(path, folder) {
    const [, project, , region] = path.split("/");
    const dir = [docsDir(project, region), folder].filter(Boolean).join("/");
    const name = path.split("/").pop()!;
    if (`${dir}/${name}` === path) return path;
    checkUnused(path);
    let to = `${dir}/${name}`;
    for (let n = 2; files.has(to); n++) to = `${dir}/${name.replace(/(\.[^.]*)$/, `-${n}$1`)}`;
    relocate(path, to);
    changed();
    return to;
  },
  async oldFiles(project, region) {
    const dir = `projects/${project}/regions/${region}/files/`;
    return [...files.entries()]
      .filter(([path]) => path.startsWith(dir))
      .map(([path, f]) => ({
        name: path.slice(dir.length),
        path,
        size: f.size,
        modified: fileTimes.get(path) ?? 0,
        used: usesOf(path).length > 0,
      }))
      .filter((f) => !f.used || notesOf(f.path).length > 0);
  },
  async importFile(path) {
    const [, project, , region] = path.split("/");
    const wanted = `${docsDir(project, region)}/${path.split("/").pop()}`;
    const to = putFile(wanted, files.get(path)!, fileTimes.get(path) ?? 0);
    for (const note of notesOf(path)) note.fields.file = to;
    if (usesOf(path).length === 0) files.delete(path);
    changed();
    return to;
  },
  async ensureFileNote(path) {
    const found = notesOf(path)[0];
    if (found) return clone(found);
    if (!files.has(path)) throw new Error(`Brak pliku: ${path}`);
    const [, project, , region] = path.split("/");
    const name = path.split("/").pop()!;
    const slug = `${slugify(name.replace(/\.[^.]*$/, ""))}-${Math.random().toString(36).slice(2, 8)}`;
    const now = new Date().toISOString().slice(0, 19) + "Z";
    const o = obj("file", region, slug, name, null, { file: path, created: now, updated: now });
    o.project = project;
    o.path = o.path.replace("projects/e36/", `projects/${project}/`);
    objects.push(o);
    changed();
    return clone(o);
  },
  async writeTextFile(path, content, base) {
    const f = files.get(path);
    if (!f) throw new Error(`Brak pliku: ${path}`);
    const now = new TextDecoder("utf-8", { ignoreBOM: true }).decode(await f.arrayBuffer());
    if (now === content) return;
    if (now !== base) throw new Error("konflikt zapisu: plik zmieniono w innym miejscu");
    files.set(path, new Blob([content]));
    fileTimes.set(path, Date.now());
    changed();
  },
  async fileUses(path) {
    return usesOf(path);
  },
  async deleteFile(path) {
    const notes = notesOf(path);
    if (!files.has(path) && notes.length === 0) throw new Error(`Brak pliku: ${path}`);
    files.delete(path);
    objects = objects.filter((o) => !notes.includes(o));
    changed();
  },
  async openFile() {
    throw new Error("Podgląd w przeglądarce nie otwiera plików w innych programach");
  },
  async revealFile() {
    throw new Error("Podgląd w przeglądarce nie pokazuje plików w folderze");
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
