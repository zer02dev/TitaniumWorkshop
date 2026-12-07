//! Rozmowa z serwerem przez te same wiadomości, które wysyła program AI.

use serde_json::{json, Value};
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use titanium_core::{new_id, ObjectPatch, ObjectType, SettingsPatch, TaskStatus, Vault};
use titanium_mcp::{Access, AccessFile, Server};

const READ: Access = Access { enabled: true, write: false };
const WRITE: Access = Access { enabled: true, write: true };

struct Test {
    dir: PathBuf,
    vault: Vault,
}

impl Drop for Test {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

impl Test {
    fn new(access: Access) -> Self {
        let dir = std::env::temp_dir().join(format!("tw-mcp-{}", new_id()));
        let vault = Vault::init(dir.join("vault")).unwrap();
        vault.create_project("E36").unwrap();
        vault.create_region("e36", "Silnik").unwrap();
        let t = Self { dir, vault };
        t.access().set(&t.vault, access).unwrap();
        t
    }

    fn access(&self) -> AccessFile {
        AccessFile::new(self.dir.join("config/mcp.json"))
    }

    fn server(&self) -> Server {
        Server::new(self.vault.root().into(), self.access())
    }

    fn full(&self, rel: &str) -> PathBuf {
        self.vault.root().join(rel)
    }

    /// Wynik narzędzia albo treść błędu.
    fn call(&self, name: &str, args: Value) -> Result<Value, String> {
        let request = modern("tools/call", json!({ "name": name, "arguments": args }));
        let reply = talk(&mut self.server(), &[request]).remove(0);
        let result = &reply["result"];
        let text = result["content"][0]["text"].as_str().unwrap_or_else(|| panic!("{reply}"));
        if result["isError"] == true { Err(text.into()) } else { Ok(serde_json::from_str(text).unwrap()) }
    }

    fn task(&self, body: &str) -> (String, String) {
        let args = json!({ "project": "e36", "region": "silnik", "type": "task", "title": "Montaż turbo", "body": body });
        let saved = self.call("create_object", args).unwrap();
        (saved["path"].as_str().unwrap().into(), saved["version"].as_str().unwrap().into())
    }
}

fn modern(method: &str, mut params: Value) -> Value {
    params["_meta"] = json!({
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientCapabilities": {},
    });
    json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params })
}

fn talk_raw(server: &mut Server, input: Vec<u8>) -> Vec<Value> {
    let mut output = Vec::new();
    server.serve(Cursor::new(input), &mut output).unwrap();
    String::from_utf8(output).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect()
}

fn talk(server: &mut Server, messages: &[Value]) -> Vec<Value> {
    talk_raw(server, messages.iter().map(|m| format!("{m}\n")).collect::<String>().into_bytes())
}

#[test]
fn modern_clients_need_no_handshake() {
    let t = Test::new(READ);
    let mut server = t.server();
    let mut old = modern("tools/list", json!({}));
    old["params"]["_meta"]["io.modelcontextprotocol/protocolVersion"] = json!("1900-01-01");
    let mut incomplete = modern("tools/list", json!({}));
    incomplete["params"]["_meta"].as_object_mut().unwrap().remove("io.modelcontextprotocol/clientCapabilities");
    let r = talk(&mut server, &[
        modern("server/discover", json!({})),
        modern("tools/list", json!({})),
        old,
        incomplete,
        modern("ping", json!({})),
        modern("tools/call", json!({ "name": "delete_object" })),
        json!({ "jsonrpc": "2.0", "id": "x", "method": "tools/list" }),
    ]);
    assert_eq!(r.len(), 7);
    assert_eq!(r[0]["result"]["supportedVersions"], json!(["2026-07-28"]));
    for reply in &r[..2] {
        assert_eq!(reply["result"]["resultType"], "complete");
        assert_eq!(reply["result"]["cacheScope"], "private");
        assert!(reply["result"]["ttlMs"].is_u64());
        assert_eq!(reply["result"]["_meta"]["io.modelcontextprotocol/serverInfo"]["name"], "titanium-workshop");
    }
    let tools = r[1]["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 14);
    assert!(tools.iter().all(|t| t["inputSchema"]["type"] == "object"));
    let writing: Vec<_> = tools.iter().filter(|t| t["annotations"]["readOnlyHint"] == false).map(|t| &t["name"]).collect();
    assert_eq!(writing, ["create_object", "update_object", "edit_text", "create_canvas", "update_canvas"]);
    let safe = |t: &&Value| t["annotations"]["destructiveHint"] == false && t["annotations"]["readOnlyHint"] == false;
    let adding: Vec<_> = tools.iter().filter(safe).map(|t| &t["name"]).collect();
    assert_eq!(adding, ["create_object", "create_canvas"]);
    assert_eq!(r[2]["error"]["code"], -32022);
    assert_eq!(r[2]["error"]["data"]["requested"], "1900-01-01");
    assert_eq!(r[3]["error"]["code"], -32602);
    assert_eq!(r[4]["error"]["code"], -32601);
    assert_eq!(r[5]["error"]["code"], -32602);
    assert_eq!((&r[6]["id"], &r[6]["error"]["code"]), (&json!("x"), &json!(-32602)));
}

#[test]
fn older_clients_start_with_initialize() {
    let t = Test::new(READ);
    let init = |v: &str| json!({ "jsonrpc": "2.0", "id": 0, "method": "initialize", "params": { "protocolVersion": v, "capabilities": {} } });
    let r = talk(&mut t.server(), &[
        init("2025-06-18"),
        json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
        json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }),
        json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {} }),
        json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": { "name": "vault_overview" } }),
        json!({ "jsonrpc": "2.0", "id": 4, "method": "resources/list" }),
    ]);
    assert_eq!(r.len(), 5, "powiadomienie nie ma odpowiedzi");
    assert_eq!(r[0]["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(r[1]["result"], json!({}));
    assert_eq!(r[2]["result"]["tools"].as_array().unwrap().len(), 14);
    assert!(r[2]["result"].get("resultType").is_none());
    assert_eq!(r[3]["result"]["isError"], false);
    assert_eq!(r[4]["error"]["code"], -32601);
    assert_eq!(talk(&mut t.server(), &[init("2024-11-05")])[0]["result"]["protocolVersion"], "2025-11-25");
}

#[test]
fn bad_messages_do_not_break_the_connection() {
    let t = Test::new(READ);
    let mut input = b"nie json\n\n[]\n{\"jsonrpc\":\"2.0\",\"id\":null,\"method\":\"ping\"}\n".to_vec();
    input.extend(b"{\"jsonrpc\":\"2.0\",\"id\":9,\"result\":{}}\n\xff\xfe\n");
    input.extend(vec![b'x'; 9 * 1024 * 1024]);
    input.extend(b"\n{\"jsonrpc\":\"2.0\",\"id\":5,\"method\":\"ping\"}");
    let r = talk_raw(&mut t.server(), input);
    let codes: Vec<_> = r.iter().map(|m| m["error"]["code"].as_i64().unwrap_or(0)).collect();
    assert_eq!(codes, [-32700, -32600, -32600, -32700, -32600, 0]);
    assert_eq!(r[5]["id"], 5);
}

#[test]
fn access_is_checked_before_every_call() {
    let t = Test::new(Access::default());
    let mut server = t.server();
    let mut call = |name: &str, args: Value| {
        let r = talk(&mut server, &[modern("tools/call", json!({ "name": name, "arguments": args }))]).remove(0);
        (r["result"]["isError"] == true, r["result"]["content"][0]["text"].as_str().unwrap().to_string())
    };
    let new = json!({ "project": "e36", "region": "silnik", "type": "note", "title": "Notatka" });

    for (name, args) in [("vault_overview", json!({})), ("vault_guide", json!({})), ("create_object", new.clone())] {
        let (failed, text) = call(name, args);
        assert!(failed && text.contains("wyłączony"), "{name}: {text}");
    }
    // Sam zapis bez dostępu nic nie daje.
    t.access().set(&t.vault, Access { enabled: false, write: true }).unwrap();
    assert!(call("create_object", new.clone()).0);

    t.access().set(&t.vault, READ).unwrap();
    assert!(!call("vault_overview", json!({})).0);
    let (failed, text) = call("create_object", new.clone());
    assert!(failed && text.contains("tylko czytać"), "{text}");
    assert!(!t.full("projects/e36/regions/silnik/notes").exists());

    t.access().set(&t.vault, WRITE).unwrap();
    assert!(!call("create_object", new.clone()).0);
    t.access().set(&t.vault, Access::default()).unwrap();
    assert!(call("create_object", new).0);
    assert!(call("vault_overview", json!({})).0);
    assert_eq!(fs::read_dir(t.full("projects/e36/regions/silnik/notes")).unwrap().count(), 1);
}

#[test]
fn access_fails_closed() {
    let t = Test::new(WRITE);
    fs::write(t.access().path(), "{ uszkodzone").unwrap();
    assert_eq!(t.access().get(&t.vault), Access::default());
    t.access().set(&t.vault, WRITE).unwrap();
    assert_eq!(t.access().get(&t.vault), WRITE);

    let other = Vault::init(t.dir.join("inny")).unwrap();
    assert_eq!(t.access().get(&other), Access::default());

    // Inny vault pod tą samą ścieżką nie przejmuje zgody.
    fs::rename(t.vault.root(), t.dir.join("stary")).unwrap();
    let replaced = Vault::init(t.dir.join("vault")).unwrap();
    assert_eq!(t.access().get(&replaced), Access::default());

    t.access().set(&replaced, READ).unwrap();
    t.access().forget(replaced.root()).unwrap();
    assert_eq!(t.access().get(&replaced), Access::default());
}

#[test]
fn creates_reads_and_edits_objects() {
    let t = Test::new(WRITE);
    let (path, version) = t.task("- [ ] Turbo\n- [ ] Olej");
    assert_eq!(path, "projects/e36/regions/silnik/tasks/montaz-turbo.md");

    let read = t.call("read_object", json!({ "path": path })).unwrap();
    assert_eq!(read["version"], version.as_str());
    assert_eq!(read["object"]["status"], "do-zrobienia");
    assert_eq!(read["object"]["body"], "\n- [ ] Turbo\n- [ ] Olej\n");

    let edit = json!({ "path": path, "version": version, "old_text": "- [ ] Olej", "new_text": "- [x] Olej" });
    let saved = t.call("edit_text", edit.clone()).unwrap();
    assert!(t.call("edit_text", edit).unwrap_err().contains("zmienił się"));
    let repeated = json!({ "path": path, "version": saved["version"], "old_text": "- [", "new_text": "" });
    assert!(t.call("edit_text", repeated).unwrap_err().contains("2 razy"));

    let update = json!({ "path": path, "version": saved["version"], "status": "w-trakcie", "fields": { "due": "2026-12-15" } });
    let saved = t.call("update_object", update).unwrap();
    let obj = t.vault.read_object(&path).unwrap();
    assert_eq!(obj.meta.status.as_deref(), Some("w-trakcie"));
    assert_eq!(obj.meta.extra["due"], "2026-12-15");
    assert_eq!(obj.body, "\n- [ ] Turbo\n- [x] Olej\n");
    assert!(obj.meta.extra.contains_key("created"));
    let remove = json!({ "path": path, "version": saved["version"], "fields": { "due": null } });
    t.call("update_object", remove).unwrap();
    assert!(!t.vault.read_object(&path).unwrap().meta.extra.contains_key("due"));

    let log = json!({ "project": "e36", "region": "silnik", "type": "log", "title": "Prace", "fields": { "date": "2026-11-30" }, "body": "Zob. [[montaz-turbo]]" });
    let log = t.call("create_object", log).unwrap();
    assert_eq!(log["path"], "projects/e36/regions/silnik/log/2026-11-30-prace.md");
    assert_eq!(log["title"], "Prace");
    let read = t.call("read_object", json!({ "path": path })).unwrap();
    assert_eq!(read["mentioned_in"][0]["slug"], "2026-11-30-prace");
    assert_eq!(t.call("search", json!({ "query": "MONTAZ" })).unwrap()["results"][0]["path"], path.as_str());

    // Windowsowe końce linii.
    let full = t.full(&path);
    let crlf = fs::read_to_string(&full).unwrap().replace('\n', "\r\n");
    fs::write(&full, crlf).unwrap();
    let version = &t.call("read_object", json!({ "path": path })).unwrap()["version"];
    let edit = json!({ "path": path, "version": version, "old_text": "- [ ] Turbo\n- [x] Olej", "new_text": "- [x] Turbo\n- [x] Olej" });
    t.call("edit_text", edit).unwrap();
    assert!(t.vault.read_object(&path).unwrap().body.contains("- [x] Turbo\r\n- [x] Olej"));
}

#[test]
fn renames_files_and_hides_steps_of_deleted_tasks() {
    let t = Test::new(WRITE);
    let (task, version) = t.task("Opis");
    let steps = json!([
        { "title": "Montaż", "task": "[[montaz-turbo]]" },
        { "title": "Usunięte", "task": "[[usuniete]]" },
        { "title": "Bez zadania" }
    ]);
    let plan = json!({ "project": "e36", "region": "silnik", "type": "plan", "title": "Plan", "body": "[[stare]] [[x/y.pdf]]",
                       "fields": { "steps": steps } });
    let plan = t.call("create_object", plan).unwrap();

    // Po zmianie tytułu odpowiedź ma nową ścieżkę, a link w planie działa dalej.
    let renamed = t.call("update_object", json!({ "path": task, "version": version, "title": "Nowe turbo" })).unwrap();
    assert_eq!(renamed["path"], "projects/e36/regions/silnik/tasks/nowe-turbo.md");
    assert!(t.call("read_object", json!({ "path": task })).is_err());
    let again = json!({ "path": renamed["path"], "version": renamed["version"], "status": "w-trakcie" });
    t.call("update_object", again).unwrap();

    let visible = json!([{ "title": "Montaż", "task": "[[nowe-turbo]]" }, { "title": "Bez zadania" }]);
    let read = t.call("read_object", json!({ "path": plan["path"] })).unwrap();
    assert_eq!(read["object"]["fields"]["steps"], visible);
    assert_eq!(read["missing_links"], json!(["stare"]));
    let listed = t.call("list_objects", json!({ "type": "plan" })).unwrap();
    assert_eq!(listed["objects"][0]["fields"]["steps"], visible);

    // Ukryty krok zostaje w pliku, także gdy AI zmienia listę kroków.
    let update = json!({ "path": plan["path"], "version": read["version"], "fields": { "steps": [{ "title": "Inny" }] } });
    t.call("update_object", update).unwrap();
    let saved = t.vault.read_object(plan["path"].as_str().unwrap()).unwrap();
    let saved = serde_json::to_value(&saved.meta.extra["steps"]).unwrap();
    assert_eq!(saved, json!([{ "title": "Inny" }, { "title": "Usunięte", "task": "[[usuniete]]" }]));
}

#[test]
fn lists_objects_in_pages() {
    let t = Test::new(WRITE);
    (0..5).for_each(|_| drop(t.task("")));
    let list = |offset: usize| t.call("list_objects", json!({ "type": "task", "region": "silnik", "offset": offset, "limit": 2 })).unwrap();
    assert_eq!((&list(0)["total"], &list(0)["next_offset"]), (&json!(5), &json!(2)));
    assert_eq!(list(4)["objects"].as_array().unwrap().len(), 1);
    assert_eq!(list(4)["next_offset"], Value::Null);
    assert_eq!(list(usize::MAX)["next_offset"], Value::Null);
    assert_eq!(t.call("list_objects", json!({ "status": "zrobione" })).unwrap()["total"], 0);
}

#[test]
fn invalid_changes_write_nothing() {
    let t = Test::new(WRITE);
    let (path, version) = t.task("treść");
    let before = fs::read(t.full(&path)).unwrap();
    for change in [
        json!({ "status": "gotowe" }),
        json!({ "status": "" }),
        json!({ "title": "  " }),
        json!({ "title": "a\nb" }),
        json!({ "fields": { "id": "x" } }),
        json!({ "fields": { "project": "x" } }),
        json!({ "fields": { "archived": true } }),
        json!({ "fields": { "price": "dużo" } }),
        json!({ "fields": { "amount": -1 } }),
        json!({ "fields": { "due": "2026-13-01" } }),
        json!({ "fields": { "due": "2026-1ą-1" } }),
        json!({ "nieznane": 1 }),
        json!({}),
    ] {
        let mut args = json!({ "path": path, "version": version });
        args.as_object_mut().unwrap().extend(change.as_object().unwrap().clone());
        assert!(t.call("update_object", args).is_err(), "{change}");
    }
    assert_eq!(fs::read(t.full(&path)).unwrap(), before);

    for new in [
        json!({ "project": "e36", "region": "silnik", "type": "project", "title": "X" }),
        json!({ "project": "e36", "region": "silnik", "type": "canvas", "title": "X" }),
        json!({ "project": "e36", "region": "brak", "type": "note", "title": "X" }),
        json!({ "project": "..", "region": "silnik", "type": "note", "title": "X" }),
        json!({ "project": "e36", "region": "../silnik", "type": "note", "title": "X" }),
        json!({ "project": "e36", "type": "note", "title": "X" }),
        json!({ "project": "e36", "region": "silnik", "type": "log", "title": "X" }),
        json!({ "project": "e36", "region": "silnik", "type": "part", "title": "X", "fields": { "price": "9000 zł" } }),
    ] {
        assert!(t.call("create_object", new.clone()).is_err(), "{new}");
    }
    assert_eq!(t.call("list_objects", json!({})).unwrap()["total"], 3);
}

#[test]
fn paths_outside_projects_are_refused() {
    let t = Test::new(WRITE);
    let absolute = t.full("AGENTS.md").to_string_lossy().into_owned();
    for path in [
        "AGENTS.md", ".titanium/vault.toml", "projects/../AGENTS.md", "projects/e36/../../AGENTS.md",
        "projects/.ukryty/a.md", "projects//e36/project.md", "projects/e36/./project.md",
        "projects\\e36\\project.md", "projects/e36/project.md:x.md", "projects/e36", "", &absolute,
    ] {
        assert!(t.call("read_object", json!({ "path": path })).is_err(), "{path}");
    }
}

#[cfg(unix)]
#[test]
fn links_never_lead_outside_the_vault() {
    use std::os::unix::fs::symlink;
    let t = Test::new(WRITE);
    let outside = Vault::init(t.dir.join("obcy")).unwrap();
    outside.create_project("Tajne").unwrap();
    outside.create_region("tajne", "Silnik").unwrap();
    let secret = outside.create_object("tajne", "silnik", ObjectType::Note, "Tajna notatka", None).unwrap();
    let secret = outside.root().join(&secret.path);
    let before = fs::read(&secret).unwrap();

    symlink(outside.root().join("projects/tajne"), t.full("projects/tajne")).unwrap();
    fs::create_dir_all(t.full("projects/e36/regions/silnik/tasks")).unwrap();
    symlink(&secret, t.full("projects/e36/regions/silnik/tasks/link.md")).unwrap();
    symlink(secret.parent().unwrap(), t.full("projects/e36/regions/silnik/notes")).unwrap();

    for path in [
        "projects/tajne/project.md",
        "projects/e36/regions/silnik/tasks/link.md",
        "projects/e36/regions/silnik/notes/tajna-notatka.md",
    ] {
        assert!(t.call("read_object", json!({ "path": path })).unwrap_err().contains("dowiązanie"), "{path}");
    }
    for (name, args) in [("search", json!({ "query": "tajna" })), ("list_objects", json!({})), ("vault_overview", json!({}))] {
        let text = t.call(name, args).unwrap().to_string();
        assert!(!text.to_lowercase().contains("tajn"), "{name}: {text}");
    }
    let new = |project: &str| json!({ "project": project, "region": "silnik", "type": "note", "title": "Nowa" });
    assert!(t.call("create_object", new("e36")).is_err());
    assert!(t.call("create_object", new("tajne")).is_err());
    assert!(t.call("budget_summary", json!({ "project": "tajne" })).is_err());
    assert_eq!(fs::read(&secret).unwrap(), before);
    assert_eq!(fs::read_dir(secret.parent().unwrap()).unwrap().count(), 1);
}

#[test]
fn budget_follows_the_app_rules() {
    let t = Test::new(WRITE);
    t.vault.create_region("e36", "Stare").unwrap();
    let add = |region: &str, kind, status: &str, fields: Value| {
        let new = ObjectPatch {
            title: Some("x".into()),
            status: Some(status.into()),
            fields: serde_json::from_value(fields).unwrap(),
            ..Default::default()
        };
        let region = Some(region).filter(|r| !r.is_empty());
        t.vault.create_with("e36", region, kind, None, new).unwrap();
    };
    add("silnik", ObjectType::Part, "zamowiona", json!({ "price": "1 000,50", "quantity": 2 }));
    add("silnik", ObjectType::Part, "planowana", json!({ "price": 300 }));
    add("silnik", ObjectType::Part, "", json!({}));
    add("silnik", ObjectType::Part, "zwrot", json!({ "price": 9999 }));
    add("silnik", ObjectType::Expense, "", json!({ "amount": 100, "category": "uslugi" }));
    add("silnik", ObjectType::Expense, "", json!({ "amount": 50, "category": "dziwna" }));
    add("stare", ObjectType::Expense, "", json!({ "amount": 7 }));
    add("", ObjectType::Assumption, "zmienione", json!({ "budget": 1 }));
    add("", ObjectType::Assumption, "aktywne", json!({ "budget": 5000 }));
    t.vault.set_archived("e36", Some("stare"), true).unwrap();

    let b = t.call("budget_summary", json!({ "project": "e36" })).unwrap();
    assert_eq!(b["spent"], 2151.0);
    assert_eq!((&b["parts_to_buy"], &b["forecast"]), (&json!(300.0), &json!(2451.0)));
    assert_eq!(b["by_category"], json!({ "czesci": 2001.0, "uslugi": 100.0, "inne": 50.0 }));
    assert_eq!((&b["parts_without_price"], &b["currency"]), (&json!(1), &json!("PLN")));
    assert_eq!((&b["limit"]["value"], &b["limit"]["left"]), (&json!(5000.0), &json!(2849.0)));

    let b = t.call("budget_summary", json!({ "project": "e36", "region": "stare" })).unwrap();
    assert_eq!(b["spent"], 7.0);
    assert!(b.get("limit").is_none());
}

#[test]
fn mcp_waits_for_the_app_lock() {
    let t = Test::new(WRITE);
    let (path, version) = t.task("- [ ] Olej");
    let lock = titanium_core::fsutil::lock_vault(t.vault.root()).unwrap().expect("plik blokady");
    let edit = json!({ "path": path, "version": version, "old_text": "[ ]", "new_text": "[x]" });
    std::thread::scope(|s| {
        let write = s.spawn(|| t.call("edit_text", edit.clone()));
        std::thread::sleep(std::time::Duration::from_millis(200));
        assert!(!write.is_finished());
        // Aplikacja zapisuje pod swoją blokadą, więc MCP musi zobaczyć nową wersję.
        let patch = ObjectPatch { status: Some("w-trakcie".into()), ..Default::default() };
        t.vault.update_object(&path, patch).unwrap();
        drop(lock);
        assert!(write.join().unwrap().unwrap_err().contains("zmienił się"));
    });
    let obj = t.vault.read_object(&path).unwrap();
    assert_eq!((obj.meta.status.as_deref(), obj.body.as_str()), (Some("w-trakcie"), "\n- [ ] Olej\n"));
}

#[test]
fn example_vault_is_readable() {
    let t = Test::new(READ);
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/vault");
    let vault = Vault::open(&root).unwrap();
    t.access().set(&vault, READ).unwrap();
    let mut server = Server::new(root, t.access());
    for (name, args) in [
        ("vault_overview", json!({})),
        ("list_objects", json!({ "project": "e36" })),
        ("budget_summary", json!({ "project": "e36", "region": "silnik" })),
    ] {
        let r = talk(&mut server, &[modern("tools/call", json!({ "name": name, "arguments": args }))]).remove(0);
        assert_eq!(r["result"]["isError"], false, "{name}: {r}");
    }
}

#[test]
fn custom_task_columns() {
    let t = Test::new(WRITE);
    let mut vault = Vault::open(t.vault.root()).unwrap();
    let mut list = vault.task_statuses();
    list.insert(0, TaskStatus { key: String::new(), name: "Pomysły".into(), done: false, extra: Default::default() });
    list.push(TaskStatus { key: String::new(), name: "Anulowane".into(), done: true, extra: Default::default() });
    vault.update_settings(SettingsPatch { task_statuses: Some(list), ..Default::default() }).unwrap();

    let guide = t.call("vault_guide", json!({})).unwrap();
    assert!(guide.as_str().unwrap().contains("| `anulowane` | Anulowane | tak |"));

    // Nowe zadanie trafia do pierwszej kolumny, a status z własnej kolumny jest dozwolony.
    let (path, version) = t.task("");
    assert_eq!(t.vault.read_object(&path).unwrap().meta.status.as_deref(), Some("pomysly"));
    let update = json!({ "path": path, "version": version, "status": "anulowane" });
    t.call("update_object", update).unwrap();
    let (path, version) = t.task("");
    let bad = json!({ "path": path, "version": version, "status": "nie-ma" });
    assert!(t.call("update_object", bad).unwrap_err().contains("anulowane"));

    let listed = t.call("list_objects", json!({ "type": "task" })).unwrap();
    let done: Vec<_> = listed["objects"].as_array().unwrap().iter().map(|o| (o["status"].clone(), o["done"].clone())).collect();
    assert!(done.contains(&(json!("anulowane"), json!(true))));
    assert!(done.contains(&(json!("pomysly"), json!(false))));
}

#[test]
fn storage_places_have_unique_codes() {
    let t = Test::new(WRITE);
    let place = |code: Value| {
        let mut fields = json!({ "kind": "pudlo" });
        if !code.is_null() {
            fields["code"] = code;
        }
        t.call("create_object", json!({ "project": "e36", "region": "silnik", "type": "storage", "title": "Pudło: tłoki", "fields": fields }))
    };
    let first = place(json!("k7-m")).unwrap();
    let read = t.call("read_object", json!({ "path": first["path"] })).unwrap();
    assert_eq!(read["object"]["fields"]["code"], "K7M");
    assert!(place(json!("K7M")).unwrap_err().contains("K7M"));
    assert!(place(json!("K0M")).is_err());
    // Bez kodu miejsce dostaje wolny kod.
    let auto = place(Value::Null).unwrap();
    let auto = t.call("read_object", json!({ "path": auto["path"] })).unwrap();
    assert_ne!(auto["object"]["fields"]["code"], "K7M");

    let found = t.call("find_code", json!({ "code": "k1m" })).unwrap();
    assert_eq!(found["results"][0]["code"], "K7M");
    assert_eq!(found["results"][0]["exact"], false);
    let listed = t.call("list_objects", json!({ "type": "storage" })).unwrap();
    assert_eq!(listed["total"], 2);
    let part = json!({ "project": "e36", "region": "silnik", "type": "part", "title": "Stary kolektor", "status": "zdemontowana" });
    t.call("create_object", part).unwrap();
}
