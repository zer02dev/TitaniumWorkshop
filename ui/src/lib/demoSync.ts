// Synchronizacja demo w pamięci, do podglądu okien w przeglądarce.
import type { Conflict, ConflictDetails, SyncBackend, SyncOverview, SyncStatus } from "./sync";

const VAULT = "01DEMOVAULT000000000000000";
/** Zastępczy obrazek: prawdziwy kod QR robi Rust w aplikacji. */
const DEMO_QR =
  '<svg xmlns="http://www.w3.org/2000/svg" width="240" height="240" viewBox="0 0 24 24"><rect width="24" height="24" fill="#fff"/>' +
  '<path d="M2 2h7v7H2zM15 2h7v7h-7zM2 15h7v7H2z" fill="none" stroke="#000" stroke-width="2"/>' +
  '<path d="M12 12h2v2h-2zM16 16h3v3h-3zM12 18h2v2h-2z"/></svg>';

let overview: SyncOverview = { server: null, linked: false, blocked_by: null, status: null, download: null };
let questions = 0;
const listeners = new Set<() => void>();
const changed = () => listeners.forEach((cb) => cb());

function status(root: string, patch: Partial<SyncStatus>): SyncStatus {
  return {
    root,
    vault_id: VAULT,
    phase: "synced",
    message: null,
    synced_ms: null,
    sent: 0,
    received: 0,
    question_id: questions,
    question: null,
    must_reconnect: false,
    problems: [],
    renamed: [],
    ambiguous: [],
    ...patch,
  };
}

function ask(root: string) {
  questions++;
  overview = {
    ...overview,
    linked: true,
    status: status(root, {
      phase: "waiting",
      question_id: questions,
      question: { kind: "join", join: "merge", upload: 3, download: 5, same: 12, different: 1 },
    }),
  };
  changed();
}

const text = (file: string, content: string) => ({ file, size: new Blob([content]).size, text: content });

const NOTE = "projects/e36/regions/engine/notes/choosing-a-turbo.md";
const PHOTO = "projects/e36/regions/engine/files/engine-block.jpg";
const head = "---\nid: 01DEMONOTE\ntype: note\ntitle: Choosing a turbo\n---\n";
let conflicts: ConflictDetails[] = [
  {
    id: "c1",
    info: { path: NOTE, kind: "edited", reason: "ten sam fragment zmieniono inaczej", device_id: "d2" },
    current: text(NOTE, `${head}Going with the GT2860 with a smaller A/R.\n`),
    others: [text(".titanium/conflicts/c1/other.md", `${head}Going with the G25-550, but check the space.\n`)],
    base: text(".titanium/conflicts/c1/base.md", `${head}Do wyboru.\n`),
    seen: "1",
    can_keep_both: false,
  },
  {
    id: "c2",
    info: { path: PHOTO, kind: "deleted_there", reason: "plik usunięto i zmieniono", device_id: "d1" },
    current: { file: PHOTO, size: 2_400_000, text: null },
    others: [],
    base: null,
    seen: "2",
    can_keep_both: false,
  },
];

export const demoSync: SyncBackend = {
  overview: async () => overview,
  async pair(code, name) {
    if (!code.trim().startsWith("titanium://")) throw "To nie jest kod parowania. Kod zaczyna się od titanium://";
    overview = {
      ...overview,
      server: { address: "serwer.test:8443", fingerprint: "demo", me: { device_id: "d1", name, role: "admin" } },
    };
    changed();
  },
  async forgetServer() {
    overview = { ...overview, server: null, status: null };
    changed();
  },
  vaults: async () => [{ id: VAULT, name: "Warsztat", files: 128, bytes: 48_000_000, history_bytes: 61_000_000, created_ms: Date.now() - 324_000_000 }],
  createCode: async () => ({
    code: "titanium://serwer.test:8443/#demo.demo.demo",
    expires_ms: Date.now() + 600_000,
    qr: DEMO_QR,
  }),
  link: async (root) => ask(root),
  async unlink() {
    overview = { ...overview, linked: false, status: null };
    changed();
  },
  reconnect: async (root) => ask(root),
  async answer(root, question, accept) {
    if (question !== overview.status?.question_id) throw "Sytuacja się zmieniła. Sprawdź nowe podsumowanie.";
    if (!accept) return ask(root);
    overview = { ...overview, status: status(root, { phase: "syncing", sent: 1 }) };
    changed();
    setTimeout(() => {
      overview = {
        ...overview,
        status: status(root, {
          synced_ms: Date.now(),
          problems: [["projects/e36/film.mov", "plik jest za duży"]],
          renamed: [["inbox/Olej.md", "inbox/Olej (2).md"]],
        }),
      };
      changed();
    }, 1200);
  },
  now: async () => changed(),
  download: async () => {
    throw "W wersji demo nie można pobrać vaulta.";
  },
  conflicts: async () => conflicts.map(({ id, info }): Conflict => ({ id, info })),
  async conflict(_root, id) {
    const found = conflicts.find((c) => c.id === id);
    if (!found) throw "ten konflikt jest już rozwiązany";
    return found;
  },
  async resolve(_root, id) {
    conflicts = conflicts.filter((c) => c.id !== id);
    changed();
  },
  async onChange(cb) {
    listeners.add(cb);
    return () => listeners.delete(cb);
  },
};
