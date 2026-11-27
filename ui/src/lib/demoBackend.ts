// Backend demo w pamięci, do podglądu UI w przeglądarce bez Rusta.
// Odwzorowuje examples/vault i zachowuje się jak prawdziwy rdzeń.
import type {
  Backend,
  ObjectData,
  ObjectPatch,
  ObjectRef,
  ObjectType,
  ProjectSummary,
  VaultSummary,
} from "./api";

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

const PROJECTS: Record<string, { title: string; regions: Record<string, string> }> = {
  e36: {
    title: "BMW E36 328i Turbo",
    regions: { silnik: "Silnik", zawieszenie: "Zawieszenie" },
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
  obj("assumption", null, "budzet", "Budżet całkowity 40 000 zł", "aktywne", { kind: "ograniczenie" }),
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
  obj("spec", "silnik", "olej", "Olej silnikowy", null),
  obj(
    "task",
    "zawieszenie",
    "wymiana-amortyzatorow",
    "Wymiana amortyzatorów na gwintowane",
    "do-zrobienia",
  ),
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
    status: "w-trakcie",
    assumptions: objects
      .filter((o) => o.project === slug && o.region === null && o.object_type === "assumption")
      .map(toRef),
    regions: Object.entries(p.regions).map(([rslug, title]) => {
      const inRegion = objects.filter((o) => o.project === slug && o.region === rslug);
      const counts: Partial<Record<ObjectType, number>> = {};
      for (const o of inRegion) {
        if (o.object_type !== "assumption") counts[o.object_type] = (counts[o.object_type] ?? 0) + 1;
      }
      return {
        slug: rslug,
        title,
        assumptions: inRegion.filter((o) => o.object_type === "assumption").map(toRef),
        counts,
      };
    }),
  }));
  return { id: "demo", root: "examples/vault", projects, errors: [] };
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
const listeners = new Set<() => void>();
const changed = () => listeners.forEach((cb) => cb());

export const demoBackend: Backend = {
  demo: true,
  async exampleVaultPath() {
    return "examples/vault";
  },
  async openVault() {
    return summary();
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
    for (let n = 2; objects.some((o) => o.path.endsWith(`/${slug}.md`) && o.region === region); n++) {
      slug = `${base}-${n}`;
    }
    const now = new Date().toISOString().slice(0, 19) + "Z";
    const o = obj(objectType, region, slug, t, status ?? null, { created: now, updated: now });
    o.project = project;
    objects.push(o);
    changed();
    return clone(o);
  },
  async update(path, patch: ObjectPatch) {
    const o = objects.find((x) => x.path === path);
    if (!o) throw new Error(`Nie znaleziono: ${path}`);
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
  async projectObjects(project) {
    return objects.filter((o) => o.project === project).map(toRef);
  },
  async backlinks(project, slug) {
    const target = slug.toLowerCase();
    return objects
      .filter((o) => o.project === project && o.slug.toLowerCase() !== target && linksOf(o).includes(target))
      .map(toRef);
  },
  async onChange(cb) {
    listeners.add(cb);
    return () => listeners.delete(cb);
  },
};
