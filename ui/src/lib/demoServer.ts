// Panel serwera demo w pamięci, do podglądu w przeglądarce.
import type { HistoryItem, ServerBackend, ServerDevice, ServerEvent } from "./server";

const VAULT = "01DEMOVAULT000000000000000";
const HOUR = 3_600_000;
const start = Date.now();

let devices: ServerDevice[] = [
  { id: "d1", name: "My computer", role: "admin", vaults: [], created_ms: start - 90 * HOUR, last_seen_ms: start, revoked_ms: null },
  { id: "d2", name: "Garage laptop", role: "member", vaults: [VAULT], created_ms: start - 50 * HOUR, last_seen_ms: start - 5 * HOUR, revoked_ms: null },
  { id: "d3", name: "Stary laptop", role: "member", vaults: [], created_ms: start - 80 * HOUR, last_seen_ms: start - 60 * HOUR, revoked_ms: start - 55 * HOUR },
];

const texts = new Map<number, string>();
const items: HistoryItem[] = [];
function add(path: string, text: string | null, hoursAgo: number, device = devices[0]) {
  const seq = items.length + 1;
  if (text !== null) texts.set(seq, text);
  items.push({
    entry: {
      op: { path, blob: text === null ? null : { hash: `h${seq}`, size: new Blob([text]).size } },
      device_id: device.id,
      time_ms: start - hoursAgo * HOUR,
      version: { seq, chain: `c${seq}` },
    },
    device_name: device.name,
  });
}
const note = "projects/e36/regions/engine/notes/choosing-a-turbo.md";
add(note, "Do wyboru.\n", 30);
add("inbox/shopping-list.md", "Oil, filter, spark plugs.\n", 26);
add(note, "Going with the G25-550, but check the space.\n", 8, devices[1]);
add("inbox/shopping-list.md", null, 5, devices[1]);
add(note, "Going with the GT2860 with a smaller A/R.\n", 1);

const events: ServerEvent[] = [
  { id: 4, time_ms: start - 5 * HOUR, kind: "pairing_failed", device_id: null, device_name: null, detail: "zły sekret" },
  { id: 3, time_ms: start - 50 * HOUR, kind: "device_paired", device_id: "d2", device_name: "Garage laptop", detail: "member" },
  { id: 2, time_ms: start - 55 * HOUR, kind: "device_revoked", device_id: "d1", device_name: "My computer", detail: "d3" },
  { id: 1, time_ms: start - 90 * HOUR, kind: "vault_created", device_id: "d1", device_name: "My computer", detail: VAULT },
];

export const demoServer: ServerBackend = {
  overview: async () => ({
    version: "0.1.0",
    started_ms: start - 40 * HOUR,
    now_ms: Date.now(),
    data_disk: { free: 464e9, total: 500e9 },
    state_disk: { free: 217e9, total: 240e9 },
    reserve: 5e9,
    export_ms: Date.now() - HOUR / 2,
    export_error: null,
    mirror_errors: [],
    host: null,
  }),
  devices: async () => devices,
  async updateDevice(id, change) {
    devices = devices.map((d) => (d.id === id ? { ...d, ...change } : d));
    const found = devices.find((d) => d.id === id);
    if (!found) throw "nie znaleziono";
    return found;
  },
  async revokeDevice(id) {
    devices = devices.map((d) => (d.id === id ? { ...d, revoked_ms: Date.now() } : d));
  },
  events: async (before) => events.filter((e) => before === undefined || e.id < before),
  history: async (_vault, { path, before }) =>
    items
      .filter((i) => (!path || i.entry.op.path === path) && (before === undefined || i.entry.version.seq < before))
      .reverse(),
  async preview(_vault, _path, seq) {
    const text = texts.get(seq);
    if (text === undefined) throw "W tej wersji plik jest usunięty";
    return { size: new Blob([text]).size, text };
  },
  async restore(_vault, path, seq, parent) {
    const current = items.filter((i) => i.entry.op.path === path).at(-1);
    if (current?.entry.version.seq !== parent.seq) throw "Ten plik ma już nowszą wersję. Sprawdź historię jeszcze raz.";
    add(path, texts.get(seq) ?? null, 0);
  },
};
