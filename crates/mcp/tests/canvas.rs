//! Tablice przez MCP: układ nowych elementów, zachowanie starych i blokady.

use serde_json::{json, Value};
use std::fs;
use std::io::Cursor;
use std::path::PathBuf;
use titanium_core::{new_id, Vault};
use titanium_mcp::{Access, AccessFile, Server};

const DIR: &str = "projects/e36/regions/silnik/canvases";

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
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("tw-mcp-canvas-{}", new_id()));
        let vault = Vault::init(dir.join("vault")).unwrap();
        vault.create_project("E36").unwrap();
        vault.create_region("e36", "Silnik").unwrap();
        let t = Self { dir, vault };
        t.allow(true);
        t
    }

    fn access(&self) -> AccessFile {
        AccessFile::new(self.dir.join("config/mcp.json"))
    }

    fn allow(&self, write: bool) {
        self.access().set(&self.vault, Access { enabled: true, write }).unwrap();
    }

    fn call(&self, name: &str, args: Value) -> Result<Value, String> {
        let request = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {
            "name": name, "arguments": args,
            "_meta": {
                "io.modelcontextprotocol/protocolVersion": "2026-07-28",
                "io.modelcontextprotocol/clientCapabilities": {},
            },
        }});
        let mut out = Vec::new();
        let mut server = Server::new(self.vault.root().into(), self.access());
        server.serve(Cursor::new(format!("{request}\n").into_bytes()), &mut out).unwrap();
        let reply: Value = serde_json::from_slice(&out).unwrap();
        let text = reply["result"]["content"][0]["text"].as_str().unwrap_or_else(|| panic!("{reply}"));
        if reply["result"]["isError"] == true { Err(text.into()) } else { Ok(serde_json::from_str(text).unwrap()) }
    }

    /// Zapisuje gotową tablicę, jakby zrobił to inny program.
    fn board(&self, raw: &str) -> String {
        let path = format!("{DIR}/Plan.canvas");
        fs::create_dir_all(self.vault.root().join(DIR)).unwrap();
        fs::write(self.vault.root().join(&path), raw).unwrap();
        path
    }

    fn raw(&self, path: &str) -> String {
        fs::read_to_string(self.vault.root().join(path)).unwrap()
    }

    fn doc(&self, path: &str) -> Value {
        serde_json::from_str(&self.raw(path)).unwrap()
    }

    fn create(&self, nodes: Value, edges: Value) -> Result<Value, String> {
        let args = json!({ "project": "e36", "region": "silnik", "title": "Swap", "nodes": nodes, "edges": edges });
        self.call("create_canvas", args)
    }

    /// Zmiana z aktualną wersją tablicy.
    fn update(&self, path: &str, mut args: Value) -> Result<Value, String> {
        args["path"] = json!(path);
        args["version"] = self.call("read_canvas", json!({ "path": path })).unwrap()["version"].clone();
        self.call("update_canvas", args)
    }
}

fn text(id: &str) -> Value {
    json!({ "id": id, "type": "text", "content": "Karta" })
}

fn node<'a>(doc: &'a Value, id: &str) -> &'a Value {
    doc["nodes"].as_array().unwrap().iter().find(|n| n["id"] == id).unwrap_or_else(|| panic!("brak {id}"))
}

/// Lewa, górna, prawa i dolna krawędź.
fn area(doc: &Value, id: &str) -> [f64; 4] {
    let n = node(doc, id);
    let get = |key: &str| n[key].as_f64().unwrap();
    [get("x"), get("y"), get("x") + get("width"), get("y") + get("height")]
}

fn inside(a: [f64; 4], b: [f64; 4]) -> bool {
    a[0] >= b[0] && a[1] >= b[1] && a[2] <= b[2] && a[3] <= b[3]
}

fn overlap(a: [f64; 4], b: [f64; 4]) -> bool {
    a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3]
}

#[test]
fn creates_a_full_board_in_one_save() {
    let t = Test::new();
    let task = json!({ "project": "e36", "region": "silnik", "type": "task", "title": "Wyjąć silnik", "status": "do-zrobienia" });
    let task = t.call("create_object", task).unwrap()["path"].clone();
    fs::create_dir_all(t.vault.root().join("projects/e36/regions/silnik/files")).unwrap();
    fs::write(t.vault.root().join("projects/e36/regions/silnik/files/komora.JPG"), "x").unwrap();

    let saved = t.create(
        json!([
            { "id": "a", "type": "text", "content": "Start", "color": "4" },
            { "id": "b", "type": "file", "content": task, "group": "g" },
            { "id": "c", "type": "link", "content": "https://example.com/m50", "group": "g" },
            { "id": "photo", "type": "file", "content": "projects/e36/regions/silnik/files/komora.JPG" },
            { "id": "g", "type": "group", "content": "Demontaż", "color": "#4C8a5f" },
            { "id": "empty", "type": "group", "content": "Później" }
        ]),
        json!([
            { "from": "a", "to": "b", "label": "najpierw" },
            { "from": "b", "to": "c", "direction": "both", "color": "1" },
            { "from": "c", "to": "photo", "direction": "none" }
        ]),
    ).unwrap();
    let path = saved["path"].as_str().unwrap();
    assert_eq!(path, format!("{DIR}/Swap.canvas"));

    let doc = t.doc(path);
    assert!(t.raw(path).starts_with("{\n\t\"nodes\": [\n\t\t{"));
    let ids: Vec<_> = doc["nodes"].as_array().unwrap().iter().map(|n| n["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["g", "empty", "a", "b", "c", "photo"], "grupy są pod kartami");
    let pos = |id| area(&doc, id);
    assert!(inside(pos("b"), pos("g")) && inside(pos("c"), pos("g")));
    assert!(pos("a")[2] < pos("g")[0] && pos("g")[2] < pos("photo")[0] && pos("b")[2] < pos("c")[0]);
    let top = ["a", "g", "photo", "empty"];
    for (i, a) in top.iter().enumerate() {
        assert!(top[i + 1..].iter().all(|b| !overlap(pos(a), pos(b))));
    }
    assert!(node(&doc, "a")["x"].is_i64());
    assert_eq!((&node(&doc, "a")["color"], &node(&doc, "g")["label"]), (&json!("4"), &json!("Demontaż")));
    let e = &doc["edges"];
    assert_eq!((&e[0]["label"], &e[0]["fromEnd"], &e[0]["toEnd"]), (&json!("najpierw"), &json!("none"), &json!("arrow")));
    assert_eq!((&e[1]["fromEnd"], &e[1]["toEnd"]), (&json!("arrow"), &json!("arrow")));
    assert_eq!(e[2]["toEnd"], "none");
    assert!(e[0].get("fromSide").is_none() && e[0]["id"] != e[1]["id"]);

    let read = t.call("read_canvas", json!({ "path": path })).unwrap();
    assert_eq!(read["version"], saved["version"], "wersja z zapisu wystarcza do kolejnej zmiany");
    assert_eq!(read["title"], "Swap");
    assert_eq!(read["linked_objects"][task.as_str().unwrap()], json!({ "type": "task", "title": "Wyjąć silnik", "status": "do-zrobienia" }));
    let list = t.call("list_canvases", json!({ "project": "e36" })).unwrap();
    assert_eq!((&list["canvases"][0]["path"], &list["canvases"][0]["nodes"]), (&json!(path), &json!(6)));
    assert_eq!(t.call("list_canvases", json!({ "project": "inny" })).unwrap()["canvases"], json!([]));

    // Taki sam tytuł nie nadpisuje tablicy.
    let before = t.raw(path);
    assert_ne!(t.create(json!([]), json!([])).unwrap()["path"], path);
    assert_eq!(t.raw(path), before);
}

/// Tablica z polami, których aplikacja nie zna.
const FOREIGN: &str = r##"{
	"zeta": {"b": 1, "a": 2},
	"edges": [
		{"toNode": "two", "id": "e", "fromNode": "one", "fromSide": "right", "styl": "gruby", "label": "stary"}
	],
	"nodes": [
		{"y": 0.1, "id": "one", "x": -12.345678901234567, "type": "text", "text": "Jeden", "width": 250, "height": 80, "extra": [3, 1]},
		{"id": "two", "type": "text", "text": "Dwa", "x": 600, "y": 0, "width": 250, "height": 80, "color": "2"},
		{"id": "box", "type": "group", "x": 0, "y": 400, "width": 420, "height": 280},
		{"id": "odd", "type": "nowy-typ", "dane": true}
	],
	"alfa": 1.10
}"##;

#[test]
fn keeps_everything_it_does_not_change() {
    let t = Test::new();
    let path = t.board(FOREIGN);
    t.update(&path, json!({
        "add_nodes": [text("new"), { "id": "in", "type": "text", "content": "W grupie", "group": "box" }],
        "add_edges": [{ "from": "two", "to": "new" }],
        "update_nodes": [{ "id": "two", "content": "Nowy tekst", "color": "" }, { "id": "box", "content": "Części" }],
        "update_edges": [{ "id": "e", "label": "", "direction": "both" }]
    })).unwrap();

    // Oczekiwany wynik budujemy z oryginału. Nowe elementy są na końcu list.
    let mut doc = t.doc(&path);
    let pos = |id| area(&doc, id);
    assert!(inside(pos("in"), pos("box")));
    for old in ["one", "two", "box"] {
        assert!(!overlap(pos("new"), pos(old)), "{old}");
    }
    let (new, two) = (pos("new"), pos("two"));
    let near = new[0] >= two[0] && new[0] <= two[2] + 100.0 && new[1] >= two[1] && new[1] <= two[3] + 100.0;
    assert!(near, "obok połączonej karty: {new:?}");
    doc["nodes"].as_array_mut().unwrap().truncate(4);
    doc["edges"].as_array_mut().unwrap().truncate(1);
    let mut expected: Value = serde_json::from_str(FOREIGN).unwrap();
    expected["nodes"][1]["text"] = json!("Nowy tekst");
    expected["nodes"][1].as_object_mut().unwrap().shift_remove("color");
    expected["nodes"][2]["label"] = json!("Części");
    expected["edges"][0].as_object_mut().unwrap().shift_remove("label");
    expected["edges"][0]["fromEnd"] = json!("arrow");
    expected["edges"][0]["toEnd"] = json!("arrow");
    // Porównujemy tekst, bo porównanie Value pomija kolejność pól.
    assert_eq!(doc.to_string(), expected.to_string());
    assert!(t.raw(&path).contains("-12.345678901234567"));
}

#[test]
fn longer_text_never_covers_other_cards() {
    let t = Test::new();
    let path = t.board(&json!({ "nodes": [
        { "id": "free", "type": "text", "text": "a", "x": 0, "y": 0, "width": 260, "height": 80 },
        { "id": "tight", "type": "text", "text": "a", "x": 400, "y": 0, "width": 260, "height": 80 },
        { "id": "below", "type": "text", "text": "a", "x": 400, "y": 100, "width": 260, "height": 80 },
        { "id": "box", "type": "group", "label": "G", "x": 800, "y": 0, "width": 300, "height": 120 },
        { "id": "member", "type": "text", "text": "a", "x": 820, "y": 20, "width": 260, "height": 80 }
    ], "edges": [] }).to_string());
    let long = "Długi opis do karty. ".repeat(20);
    let change = |id: &str| json!({ "id": id, "content": long });
    let saved = t.update(&path, json!({ "update_nodes": [change("free"), change("tight"), change("member")] })).unwrap();
    assert_eq!(saved["text_may_be_cut_off"], json!(["tight", "member"]));
    let doc = t.doc(&path);
    assert!(area(&doc, "free")[3] > 200.0);
    assert_eq!(area(&doc, "tight")[3], 80.0);
    assert_eq!(area(&doc, "member")[3], 100.0);
    assert_eq!(area(&doc, "below"), [400.0, 100.0, 660.0, 180.0]);

    let add = json!({ "add_nodes": [{ "id": "x", "type": "text", "content": "b", "group": "box" }] });
    assert!(t.update(&path, add).unwrap_err().contains("nie ma miejsca"));
    assert_eq!(t.doc(&path), doc);
}

#[test]
fn needs_the_current_version_and_write_access() {
    let t = Test::new();
    let path = t.board(FOREIGN);
    let version = t.call("read_canvas", json!({ "path": path })).unwrap()["version"].clone();
    let change = json!({ "path": path, "version": version, "add_nodes": [text("new")] });

    t.allow(false);
    assert!(t.call("update_canvas", change.clone()).unwrap_err().contains("tylko czytać"));
    assert!(t.create(json!([]), json!([])).unwrap_err().contains("tylko czytać"));
    assert!(t.call("list_canvases", json!({})).is_ok());
    t.access().set(&t.vault, Access::default()).unwrap();
    for (name, args) in [("list_canvases", json!({})), ("read_canvas", json!({ "path": path }))] {
        assert!(t.call(name, args).unwrap_err().contains("wyłączony"), "{name}");
    }
    assert_eq!(t.raw(&path), FOREIGN);

    t.allow(true);
    let moved = FOREIGN.replace("600", "700");
    t.board(&moved);
    assert!(t.call("update_canvas", change).unwrap_err().contains("zmieniła się"));
    assert_eq!(t.raw(&path), moved);
    assert_eq!(fs::read_dir(t.vault.root().join(DIR)).unwrap().count(), 1);
}

#[test]
fn invalid_changes_write_nothing() {
    let t = Test::new();
    let path = t.board(FOREIGN);
    let add = |n: Value| json!({ "add_nodes": [text("ok"), n] });
    let card = |kind: &str, content: &str| add(json!({ "id": "x", "type": kind, "content": content }));
    let mut bad = vec![
        json!({}),
        add(text("ok")),
        add(text("one")),
        add(text("e")),
        add(text("")),
        add(text("ą b")),
        add(json!({ "id": "x", "type": "text", "content": "a", "x": 5 })),
        add(json!({ "id": "x", "type": "text", "content": "a", "color": "7" })),
        add(json!({ "id": "x", "type": "text", "content": "a", "color": "red;}" })),
        add(json!({ "id": "x", "type": "text", "content": "a", "group": "brak" })),
        add(json!({ "id": "x", "type": "text", "content": "a", "group": "one" })),
        add(json!({ "id": "x", "type": "text", "content": "a", "group": "ok" })),
        add(json!({ "id": "x", "type": "group", "content": "a", "group": "box" })),
        json!({ "add_nodes": (0..201).map(|i| text(&format!("n{i}"))).collect::<Vec<_>>() }),
        json!({ "add_edges": [{ "from": "one", "to": "brak" }] }),
        json!({ "add_edges": [{ "from": "one", "to": "one" }] }),
        json!({ "add_edges": [{ "from": "one", "to": "two", "label": "a\nb" }] }),
        json!({ "add_edges": [{ "from": "one", "to": "two", "direction": "back" }] }),
        json!({ "update_nodes": [{ "id": "brak", "content": "a" }] }),
        json!({ "update_nodes": [{ "id": "one" }] }),
        json!({ "update_nodes": [{ "id": "one", "content": " " }] }),
        json!({ "update_nodes": [{ "id": "one", "content": "a", "x": 1 }] }),
        json!({ "update_nodes": [{ "id": "odd", "content": "a" }] }),
        json!({ "update_nodes": [{ "id": "one", "content": "Zmiana" }, { "id": "two", "color": "zły" }] }),
        json!({ "update_edges": [{ "id": "one", "label": "a" }] }),
        json!({ "update_edges": [{ "id": "e" }] }),
        json!({ "delete_nodes": ["one"] }),
        card("text", "  "),
        card("group", "a\nb"),
        card("audio", "a"),
    ];
    for url in ["file:///etc/passwd", "javascript:alert(1)", "https://", "http:///x", "https://a b", "https://a\n", "example.com"] {
        bad.push(card("link", url));
    }
    for file in [
        "projects/e36/brak.md", "../poza.md", "/etc/passwd", ".titanium/vault.json", "projects/../x.md",
        "projects/.ukryty/a.md", "projects/e36/regions/silnik/files/brak.png", "projects/e36/regions/silnik", &path,
    ] {
        bad.push(card("file", file));
    }
    for change in bad {
        assert!(t.update(&path, change.clone()).is_err(), "{change}");
        assert_eq!(t.raw(&path), FOREIGN, "{change}");
    }

    assert!(t.create(json!([text("a"), text("a")]), json!([])).is_err());
    let bad_region = json!({ "project": "e36", "region": "brak", "title": "X" });
    assert!(t.call("create_canvas", bad_region).is_err());
    let bad_title = json!({ "project": "e36", "region": "silnik", "title": "../X" });
    if let Ok(saved) = t.call("create_canvas", bad_title) {
        let saved = saved["path"].as_str().unwrap();
        assert!(saved.starts_with(DIR) && saved.matches('/').count() == 5, "{saved}");
    }
    assert!(!t.vault.root().join("projects/e36/regions/brak").exists());
}

#[test]
fn handles_empty_and_broken_files() {
    let t = Test::new();
    let path = t.board("");
    assert_eq!(t.call("read_canvas", json!({ "path": path })).unwrap()["canvas"], json!({}));
    t.update(&path, json!({ "add_nodes": [text("a")] })).unwrap();
    assert_eq!(t.doc(&path)["nodes"][0]["id"], "a");

    for raw in ["{ uszkodzone", "[]"] {
        t.board(raw);
        assert!(t.call("read_canvas", json!({ "path": path })).is_err(), "{raw}");
    }
    let duplicate = json!({ "nodes": [
        { "id": "a", "type": "text", "text": "1", "x": 1e300, "y": 0, "width": 1, "height": 1 },
        { "id": "a", "type": "text", "text": "2", "x": "zły" }
    ] }).to_string();
    for raw in [r#"{"nodes": {}}"#, r#"{"nodes": [1]}"#, r#"{"nodes": null}"#, &duplicate] {
        t.board(raw);
        assert!(t.update(&path, json!({ "update_nodes": [{ "id": "a", "content": "x" }] })).is_err(), "{raw}");
        assert_eq!(t.raw(&path), *raw);
    }
    // Złe położenia starych elementów nie psują układu nowych.
    t.update(&path, json!({ "add_nodes": [text("new")] })).unwrap();
    assert_eq!(area(&t.doc(&path), "new")[0], 0.0);
}

#[test]
fn only_board_paths_are_accepted() {
    let t = Test::new();
    let path = t.board(FOREIGN);
    fs::write(t.vault.root().join("projects/e36/luzem.canvas"), "{}").unwrap();
    for bad in [
        "projects/e36/luzem.canvas", "projects/e36/project.md", "../x.canvas", "/etc/passwd", "",
        "projects/e36/regions/silnik/canvases/../canvases/Plan.canvas",
        "projects/e36/regions/silnik/canvases/.ukryta.canvas", "projects/e36/regions/silnik/notes/a.canvas",
    ] {
        assert!(t.call("read_canvas", json!({ "path": bad })).is_err(), "{bad}");
    }
    assert!(t.call("read_canvas", json!({ "path": path })).is_ok());
}

#[cfg(unix)]
#[test]
fn links_never_lead_outside_the_vault() {
    use std::os::unix::fs::symlink;
    let t = Test::new();
    let path = t.board(FOREIGN);
    let outside = t.dir.join("poza");
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("Tajna.canvas"), FOREIGN).unwrap();
    fs::write(outside.join("tajne.png"), "x").unwrap();
    let region = t.vault.root().join("projects/e36/regions/silnik");

    symlink(outside.join("Tajna.canvas"), region.join("canvases/Tajna.canvas")).unwrap();
    fs::create_dir_all(region.join("files")).unwrap();
    symlink(outside.join("tajne.png"), region.join("files/tajne.png")).unwrap();
    let linked = format!("{DIR}/Tajna.canvas");
    assert!(t.call("read_canvas", json!({ "path": linked })).is_err());
    assert!(t.call("update_canvas", json!({ "path": linked, "version": "x", "add_nodes": [text("a")] })).is_err());
    let photo = json!({ "id": "x", "type": "file", "content": "projects/e36/regions/silnik/files/tajne.png" });
    assert!(t.update(&path, json!({ "add_nodes": [photo] })).is_err());
    let list = t.call("list_canvases", json!({})).unwrap();
    assert_eq!(list["canvases"].as_array().unwrap().len(), 1);

    // Cały katalog tablic jako link.
    fs::remove_dir_all(region.join("canvases")).unwrap();
    symlink(&outside, region.join("canvases")).unwrap();
    assert_eq!(t.call("list_canvases", json!({})).unwrap()["canvases"], json!([]));
    assert!(t.create(json!([]), json!([])).is_err());
    assert_eq!(fs::read_dir(&outside).unwrap().count(), 2);
    assert_eq!(fs::read_to_string(outside.join("Tajna.canvas")).unwrap(), FOREIGN);
}

#[test]
fn large_boards_are_laid_out_quickly() {
    let t = Test::new();
    let nodes: Vec<_> = (0..200).map(|i| text(&format!("n{i}"))).collect();
    let edges: Vec<_> = (1..200).map(|i| json!({ "from": format!("n{}", i / 3), "to": format!("n{i}") })).collect();
    let start = std::time::Instant::now();
    let path = t.create(json!(nodes), json!(edges)).unwrap()["path"].as_str().unwrap().to_string();
    assert!(start.elapsed().as_secs() < 5);
    let doc = t.doc(&path);
    let all: Vec<_> = (0..200).map(|i| area(&doc, &format!("n{i}"))).collect();
    assert!(all.iter().enumerate().all(|(i, a)| all[i + 1..].iter().all(|b| !overlap(*a, *b))));
}
