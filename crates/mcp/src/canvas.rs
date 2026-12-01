//! Tablice (JSON Canvas). AI dodaje i zmienia elementy, ale ich nie usuwa
//! ani nie przesuwa. Pola, których nie znamy, zostają bez zmian.

use crate::layout::{arrange, place, text_height, Rect, PAD};
use crate::tools::{check_dir, check_part, check_title, load, no_links, text, version, ToolResult, MAX_TEXT};
use serde::{Deserialize, Serialize};
use serde_json::ser::{PrettyFormatter, Serializer};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use titanium_core::{new_id, Vault};

/// Tyle elementów można dodać lub zmienić jednym wywołaniem.
const MAX_CHANGES: usize = 200;
const MAX_NODES: usize = 2000;
const MAX_LABEL: usize = 200;
const MAX_URL: usize = 2048;

const TEXT_WIDTH: f64 = 260.0;
const WIDE_TEXT_WIDTH: f64 = 380.0;
const SMALL_CARD: (f64, f64) = (260.0, 72.0);
const IMAGE_CARD: (f64, f64) = (300.0, 220.0);
const EMPTY_GROUP: (f64, f64) = (420.0, 280.0);

const IMAGES: [&str; 8] = ["png", "jpg", "jpeg", "gif", "webp", "avif", "svg", "heic"];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListArgs {
    project: Option<String>,
    region: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateArgs {
    project: String,
    region: String,
    title: String,
    #[serde(default)]
    nodes: Vec<NewNode>,
    #[serde(default)]
    edges: Vec<NewEdge>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateArgs {
    path: String,
    version: String,
    #[serde(default)]
    add_nodes: Vec<NewNode>,
    #[serde(default)]
    update_nodes: Vec<NodeChange>,
    #[serde(default)]
    add_edges: Vec<NewEdge>,
    #[serde(default)]
    update_edges: Vec<EdgeChange>,
}

#[derive(Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Text,
    File,
    Link,
    Group,
}

impl Kind {
    /// Pole z treścią elementu.
    fn field(self) -> &'static str {
        match self {
            Kind::Text => "text",
            Kind::File => "file",
            Kind::Link => "url",
            Kind::Group => "label",
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewNode {
    id: String,
    #[serde(rename = "type")]
    kind: Kind,
    content: String,
    color: Option<String>,
    group: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NodeChange {
    id: String,
    content: Option<String>,
    color: Option<String>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Direction {
    Forward,
    Both,
    None,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewEdge {
    from: String,
    to: String,
    label: Option<String>,
    color: Option<String>,
    direction: Option<Direction>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EdgeChange {
    id: String,
    label: Option<String>,
    color: Option<String>,
    direction: Option<Direction>,
}

// --- Narzędzia ---

pub fn list(vault: &Vault, args: ListArgs) -> ToolResult {
    let mut found = Vec::new();
    for project in vault.summary().map_err(text)?.projects {
        if args.project.as_ref().is_some_and(|p| *p != project.slug) {
            continue;
        }
        for region in project.regions {
            if args.region.as_ref().is_some_and(|r| *r != region.slug) {
                continue;
            }
            let dir = format!("projects/{}/regions/{}/canvases", project.slug, region.slug);
            if no_links(vault, &dir).is_err() {
                continue;
            }
            for canvas in vault.list_canvases(&project.slug, &region.slug).map_err(text)? {
                if check_path(vault, &canvas.path).is_ok() {
                    found.push(json!({
                        "title": canvas.title,
                        "path": canvas.path,
                        "nodes": canvas.nodes,
                        "project": project.slug,
                        "region": region.slug,
                    }));
                }
            }
        }
    }
    Ok(json!({ "canvases": found }))
}

pub fn read(vault: &Vault, path: &str) -> ToolResult {
    let (raw, doc) = open(vault, path)?;
    // Karta pliku ma tylko ścieżkę, więc dodajemy tytuł i status obiektu.
    let mut linked = BTreeMap::new();
    for file in doc["nodes"].as_array().into_iter().flatten().filter_map(|n| n["file"].as_str()) {
        if let Ok((obj, _)) = load(vault, file) {
            let about = json!({ "type": obj.meta.object_type, "title": obj.meta.title, "status": obj.meta.status });
            linked.insert(file.to_string(), about);
        }
    }
    Ok(json!({
        "version": version(raw.as_bytes()),
        "path": path,
        "title": title_of(path),
        "canvas": doc,
        "linked_objects": linked,
    }))
}

pub fn create(vault: &Vault, args: CreateArgs) -> ToolResult {
    check_part(&args.project)?;
    check_part(&args.region)?;
    let region = format!("projects/{}/regions/{}", args.project, args.region);
    check_dir(vault, &region)?;
    no_links(vault, &format!("{region}/canvases"))?;
    let title = check_title(&args.title)?;

    let mut board = Board::new(vault, json!({ "nodes": [], "edges": [] }))?;
    board.add(args.nodes, args.edges)?;
    let content = board.finish()?;
    let info = vault.create_canvas_with(&args.project, &args.region, &title, &content).map_err(text)?;
    saved(vault, &info.path, &[])
}

pub fn update(vault: &Vault, args: UpdateArgs) -> ToolResult {
    let (raw, doc) = open(vault, &args.path)?;
    if version(raw.as_bytes()) != args.version {
        return Err("Tablica zmieniła się od ostatniego odczytu. Odczytaj ją ponownie (read_canvas) i powtórz zmianę".into());
    }
    let changes = [args.add_nodes.len(), args.update_nodes.len(), args.add_edges.len(), args.update_edges.len()];
    if changes.iter().all(|n| *n == 0) {
        return Err("Podaj, co dodać lub zmienić".into());
    }
    if changes.iter().any(|n| *n > MAX_CHANGES) {
        return Err(format!("Za dużo zmian naraz. Limit każdej listy: {MAX_CHANGES}"));
    }
    let mut board = Board::new(vault, doc)?;
    // Najpierw zmiany, bo większa karta może zająć miejsce dla nowych.
    let mut cut = Vec::new();
    for change in args.update_nodes {
        let id = change.id.clone();
        if !board.change_node(change)? && !cut.contains(&id) {
            cut.push(id);
        }
    }
    for change in args.update_edges {
        board.change_edge(change)?;
    }
    board.add(args.add_nodes, args.add_edges)?;
    let content = board.finish()?;
    // Rdzeń jeszcze raz sprawdza treść pliku tuż przed podmianą.
    vault.write_canvas(&args.path, &content, Some(&raw)).map_err(text)?;
    saved(vault, &args.path, &cut)
}

/// Nowa wersja pozwala od razu wprowadzić kolejną zmianę.
fn saved(vault: &Vault, path: &str, cut: &[String]) -> ToolResult {
    let (raw, _) = open(vault, path)?;
    let mut out =
        json!({ "saved": true, "path": path, "title": title_of(path), "version": version(raw.as_bytes()) });
    if !cut.is_empty() {
        out["text_may_be_cut_off"] = json!(cut);
    }
    Ok(out)
}

// --- Pliki ---

fn check_path(vault: &Vault, path: &str) -> Result<(), String> {
    let parts: Vec<&str> = path.split('/').collect();
    match parts[..] {
        ["projects", _, "regions", _, "canvases", name] if name.ends_with(".canvas") => {}
        _ => return Err("Ścieżka musi prowadzić do tablicy .canvas (zob. list_canvases)".into()),
    }
    parts.into_iter().try_for_each(check_part)?;
    no_links(vault, path)
}

fn open(vault: &Vault, path: &str) -> Result<(String, Value), String> {
    check_path(vault, path)?;
    let raw = vault.read_canvas(path).map_err(|_| format!("Nie można odczytać tablicy {path}"))?;
    // Obsidian zapisuje nową tablicę jako pusty plik.
    let doc = if raw.trim().is_empty() {
        json!({})
    } else {
        serde_json::from_str(&raw).map_err(|e| format!("Tablica ma niepoprawny format: {e}"))?
    };
    if !doc.is_object() {
        return Err("Tablica ma niepoprawny format".into());
    }
    Ok((raw, doc))
}

fn title_of(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path).trim_end_matches(".canvas")
}

/// Karta może wskazywać obiekt albo plik z `files/` lub `documents/`.
fn check_file(vault: &Vault, path: &str) -> Result<(), String> {
    let parts: Vec<&str> = path.split('/').collect();
    let allowed = match parts[..] {
        ["projects", _, "regions", _, "files", _] => true,
        ["projects", _, "regions", _, "documents", _, ..] => true,
        ["projects", _, ..] => path.ends_with(".md"),
        _ => false,
    };
    if !allowed {
        return Err(format!("Karta może wskazywać tylko obiekt .md albo plik z files/ lub documents/ regionu: {path}"));
    }
    parts.into_iter().try_for_each(check_part)?;
    no_links(vault, path)?;
    match fs::metadata(vault.root().join(path)) {
        Ok(meta) if meta.is_file() => Ok(()),
        _ => Err(format!("Nie ma pliku {path}")),
    }
}

/// Dwuklik karty otwiera adres, więc dopuszczamy tylko strony internetowe.
fn check_url(url: &str) -> Result<(), String> {
    let host = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"));
    let valid = host.is_some_and(|h| !h.is_empty() && !h.starts_with(['/', '?', '#']));
    if !valid || url.len() > MAX_URL || url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("Link musi być adresem http:// lub https://".into());
    }
    Ok(())
}

fn check_label(label: &str) -> Result<(), String> {
    if label.chars().count() > MAX_LABEL || label.chars().any(char::is_control) {
        return Err(format!("Podpis musi mieć jeden wiersz i najwyżej {MAX_LABEL} znaków"));
    }
    Ok(())
}

fn check_content(vault: &Vault, kind: Kind, content: &str) -> Result<(), String> {
    if content.trim().is_empty() {
        return Err("`content` nie może być pusty".into());
    }
    match kind {
        Kind::Text if content.len() > MAX_TEXT => Err("Tekst karty jest za długi".into()),
        Kind::Text => Ok(()),
        Kind::File => check_file(vault, content),
        Kind::Link => check_url(content),
        Kind::Group => check_label(content),
    }
}

/// Pusty tekst usuwa pole.
fn set_or_remove(item: &mut Map<String, Value>, key: &str, value: String) {
    if value.is_empty() {
        item.shift_remove(key);
    } else {
        item.insert(key.into(), Value::String(value));
    }
}

fn set_color(item: &mut Map<String, Value>, color: Option<String>) -> Result<(), String> {
    let Some(color) = color else { return Ok(()) };
    let preset = matches!(color.as_str(), "" | "1" | "2" | "3" | "4" | "5" | "6");
    let hex = color.len() == 7 && color.starts_with('#') && color[1..].bytes().all(|b| b.is_ascii_hexdigit());
    if !preset && !hex {
        return Err("Kolor to liczba od \"1\" do \"6\" albo np. \"#4c8a5f\"".into());
    }
    set_or_remove(item, "color", color);
    Ok(())
}

fn set_edge(
    edge: &mut Map<String, Value>,
    label: Option<String>,
    color: Option<String>,
    direction: Option<Direction>,
) -> Result<(), String> {
    if let Some(label) = label {
        check_label(&label)?;
        set_or_remove(edge, "label", label.trim().into());
    }
    set_color(edge, color)?;
    if let Some(direction) = direction {
        let (from, to) = match direction {
            Direction::Forward => ("none", "arrow"),
            Direction::Both => ("arrow", "arrow"),
            Direction::None => ("none", "none"),
        };
        edge.insert("fromEnd".into(), json!(from));
        edge.insert("toEnd".into(), json!(to));
    }
    Ok(())
}

// --- Zmiany na tablicy ---

struct Board<'a> {
    vault: &'a Vault,
    doc: Value,
    nodes: Vec<Value>,
    edges: Vec<Value>,
}

impl<'a> Board<'a> {
    fn new(vault: &'a Vault, mut doc: Value) -> Result<Self, String> {
        // Klucz zostaje na swoim miejscu, więc kolejność pól się nie zmieni.
        let mut take = |key: &str| match doc.get_mut(key).map(Value::take) {
            None => Ok(Vec::new()),
            Some(Value::Array(items)) if items.iter().all(Value::is_object) => Ok(items),
            Some(_) => Err(format!("Tablica ma niepoprawny format: `{key}`")),
        };
        let (nodes, edges) = (take("nodes")?, take("edges")?);
        Ok(Self { vault, doc, nodes, edges })
    }

    fn finish(mut self) -> Result<String, String> {
        if self.nodes.len() > MAX_NODES {
            return Err(format!("Tablica może mieć najwyżej {MAX_NODES} elementów"));
        }
        self.doc["nodes"] = Value::Array(self.nodes);
        self.doc["edges"] = Value::Array(self.edges);
        // Wcięcia tabulatorem, tak jak w aplikacji i Obsidianie.
        let mut out = Vec::new();
        let mut serializer = Serializer::with_formatter(&mut out, PrettyFormatter::with_indent(b"\t"));
        self.doc.serialize(&mut serializer).map_err(text)?;
        out.push(b'\n');
        if out.len() > 2 * MAX_TEXT {
            return Err("Tablica jest za duża".into());
        }
        String::from_utf8(out).map_err(text)
    }

    /// Zwraca `false`, gdy nowy tekst może się nie zmieścić na karcie.
    fn change_node(&mut self, change: NodeChange) -> Result<bool, String> {
        let i = find(&self.nodes, &change.id)?;
        if change.content.is_none() && change.color.is_none() {
            return Err(format!("Podaj, co zmienić w elemencie `{}`", change.id));
        }
        let mut fits = true;
        if let Some(content) = change.content {
            let kind: Kind = serde_json::from_value(self.nodes[i]["type"].clone())
                .map_err(|_| format!("Nie można zmienić treści elementu `{}`", change.id))?;
            check_content(self.vault, kind, &content)?;
            if kind == Kind::Text {
                fits = self.fit_text(i, &content);
            }
            self.nodes[i][kind.field()] = Value::String(content);
        }
        if let Some(node) = self.nodes[i].as_object_mut() {
            set_color(node, change.color)?;
        }
        Ok(fits)
    }

    /// Powiększa kartę w dół tylko wtedy, gdy nie zasłoni innych elementów
    /// i nie wyjdzie poza swoją grupę.
    fn fit_text(&mut self, i: usize, content: &str) -> bool {
        let Some(old) = rect(&self.nodes[i]) else { return false };
        let height = text_height(content, old.w);
        if height <= old.h {
            return true;
        }
        let new = Rect { h: height, ..old };
        let blocked = self.nodes.iter().enumerate().filter(|(j, _)| *j != i).any(|(_, node)| {
            rect(node).is_some_and(|r| match is_group(node) && r.contains(&old) {
                true => !r.contains(&new),
                // Elementy, które już wcześniej zachodziły na kartę, nie przeszkadzają.
                false => r.overlaps(&new) && !r.overlaps(&old),
            })
        });
        if !blocked {
            self.nodes[i]["height"] = json!(height as i64);
        }
        !blocked
    }

    fn change_edge(&mut self, change: EdgeChange) -> Result<(), String> {
        let i = find(&self.edges, &change.id)?;
        if change.label.is_none() && change.color.is_none() && change.direction.is_none() {
            return Err(format!("Podaj, co zmienić w połączeniu `{}`", change.id));
        }
        match self.edges[i].as_object_mut() {
            Some(edge) => set_edge(edge, change.label, change.color, change.direction),
            None => Ok(()),
        }
    }

    fn add(&mut self, new: Vec<NewNode>, edges: Vec<NewEdge>) -> Result<(), String> {
        if new.len() > MAX_CHANGES || edges.len() > MAX_CHANGES {
            return Err(format!("Za dużo elementów naraz. Limit każdej listy: {MAX_CHANGES}"));
        }
        let mut used: HashSet<String> =
            self.nodes.iter().chain(&self.edges).filter_map(|n| n["id"].as_str()).map(Into::into).collect();
        for node in &new {
            let valid = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
            if node.id.is_empty() || node.id.len() > 64 || !node.id.chars().all(valid) {
                return Err(format!("`id` może mieć do 64 znaków: litery bez polskich znaków, cyfry, - i _: {}", node.id));
            }
            if !used.insert(node.id.clone()) {
                return Err(format!("Element `{}` już istnieje. Wybierz inne `id`", node.id));
            }
            check_content(self.vault, node.kind, &node.content)?;
        }
        let spots = self.layout(&new, &edges)?;

        // Grupy na początku, żeby nie zasłaniały kart.
        let mut items: Vec<(NewNode, Rect)> = new.into_iter().zip(spots).collect();
        items.sort_by_key(|(node, _)| node.kind != Kind::Group);
        for (node, spot) in items {
            let mut item = Map::new();
            item.insert("id".into(), json!(node.id));
            item.insert("type".into(), json!(node.kind));
            for (key, value) in [("x", spot.x), ("y", spot.y), ("width", spot.w), ("height", spot.h)] {
                item.insert(key.into(), json!(value.round() as i64));
            }
            set_color(&mut item, node.color)?;
            item.insert(node.kind.field().into(), json!(node.content));
            self.nodes.push(Value::Object(item));
        }

        for new in edges {
            for id in [&new.from, &new.to] {
                find(&self.nodes, id)?;
            }
            if new.from == new.to {
                return Err("Połączenie musi prowadzić do innego elementu".into());
            }
            // Bez stron aplikacja sama wybiera najbliższe krawędzie, także po przesunięciu kart.
            let mut edge = Map::new();
            edge.insert("id".into(), json!(new_id().to_lowercase()));
            edge.insert("fromNode".into(), json!(new.from));
            edge.insert("toNode".into(), json!(new.to));
            set_edge(&mut edge, new.label, new.color, Some(new.direction.unwrap_or(Direction::Forward)))?;
            self.edges.push(Value::Object(edge));
        }
        Ok(())
    }

    /// Miejsca nowych elementów, w tej samej kolejności co `new`.
    fn layout(&self, new: &[NewNode], edges: &[NewEdge]) -> Result<Vec<Rect>, String> {
        let zero = Rect { x: 0.0, y: 0.0, w: 0.0, h: 0.0 };
        let mut spots: Vec<Rect> = new
            .iter()
            .map(|node| {
                let (w, h) = size(node);
                Rect { w, h, ..zero }
            })
            .collect();
        let index = |id: &str| new.iter().position(|n| n.id == id);
        let mut taken: Vec<Rect> = self.nodes.iter().filter_map(rect).collect();

        // Każda karta trafia do nowej grupy, istniejącej grupy albo na wolne miejsce.
        let mut parent: Vec<Option<usize>> = vec![None; new.len()];
        let mut placed = vec![false; new.len()];
        for (i, node) in new.iter().enumerate() {
            let Some(group) = &node.group else { continue };
            if node.kind == Kind::Group {
                return Err("Grupa nie może należeć do innej grupy".into());
            }
            if let Some(g) = index(group) {
                if new[g].kind != Kind::Group {
                    return Err(format!("`{group}` nie jest grupą"));
                }
                parent[i] = Some(g);
                continue;
            }
            let existing = &self.nodes[find(&self.nodes, group)?];
            let area = rect(existing).filter(|_| is_group(existing)).ok_or(format!("`{group}` nie jest grupą"))?;
            let inner = Rect { x: area.x + PAD / 2.0, y: area.y + PAD / 2.0, w: area.w - PAD, h: area.h - PAD };
            // Karty i mniejsze grupy w środku zajmują miejsce, ale sama grupa i większe nie.
            let obstacles: Vec<Rect> = taken.iter().filter(|r| !r.contains(&area)).copied().collect();
            let corner = Rect { w: 0.0, h: 0.0, ..inner };
            let (x, y) = place((spots[i].w, spots[i].h), &obstacles, Some(inner), corner)
                .ok_or(format!("W grupie `{group}` nie ma miejsca na `{}`. Dodaj kartę poza grupą albo w nowej grupie", node.id))?;
            (spots[i].x, spots[i].y) = (x, y);
            placed[i] = true;
            taken.push(spots[i]);
        }

        // Wnętrza nowych grup. Położenia kart są na razie względem grupy.
        for g in (0..new.len()).filter(|&g| new[g].kind == Kind::Group) {
            let members: Vec<usize> = (0..new.len()).filter(|&i| parent[i] == Some(g)).collect();
            if members.is_empty() {
                continue;
            }
            let (pos, (w, h)) = arrange_items(&members, &spots, |id| {
                let i = index(id)?;
                members.iter().position(|&m| m == i)
            }, edges);
            for (&i, (x, y)) in members.iter().zip(pos) {
                (spots[i].x, spots[i].y) = (x + PAD, y + PAD);
            }
            (spots[g].w, spots[g].h) = (w + 2.0 * PAD, h + 2.0 * PAD);
        }

        // Grupy i pozostałe karty tworzą jeden blok. Strzałka z karty w grupie liczy się jak z grupy.
        let units: Vec<usize> = (0..new.len()).filter(|&i| parent[i].is_none() && !placed[i]).collect();
        if units.is_empty() {
            return Ok(spots);
        }
        let unit = |id: &str| {
            let i = index(id)?;
            units.iter().position(|&u| u == parent[i].unwrap_or(i))
        };
        let (pos, block) = arrange_items(&units, &spots, unit, edges);
        // Blok trafia obok istniejącego elementu, z którym jest połączony.
        let old = |id: &str| self.nodes.iter().find(|n| n["id"] == id).and_then(rect);
        let neighbour = edges.iter().find_map(|e| match (unit(&e.from), unit(&e.to)) {
            (Some(_), None) => old(&e.to),
            (None, Some(_)) => old(&e.from),
            _ => None,
        });
        let (x0, y0) = match neighbour {
            Some(anchor) => place(block, &taken, None, anchor).unwrap_or_default(),
            None if taken.is_empty() => (0.0, 0.0),
            None => {
                let right = taken.iter().map(Rect::right).fold(f64::MIN, f64::max);
                let top = taken.iter().map(|r| r.y).fold(f64::MAX, f64::min);
                (right + crate::layout::GAP_X, top)
            }
        };
        for (&i, (x, y)) in units.iter().zip(pos) {
            (spots[i].x, spots[i].y) = (x0 + x, y0 + y);
        }
        for i in 0..new.len() {
            if let Some(g) = parent[i] {
                let group = spots[g];
                spots[i].x += group.x;
                spots[i].y += group.y;
            }
        }
        Ok(spots)
    }
}

/// Układa wybrane elementy. `position` zamienia `id` na numer na liście `items`.
fn arrange_items(
    items: &[usize],
    spots: &[Rect],
    position: impl Fn(&str) -> Option<usize>,
    edges: &[NewEdge],
) -> (Vec<(f64, f64)>, (f64, f64)) {
    let sizes: Vec<(f64, f64)> = items.iter().map(|&i| (spots[i].w, spots[i].h)).collect();
    let links: Vec<(usize, usize)> = edges
        .iter()
        .filter_map(|e| Some((position(&e.from)?, position(&e.to)?)))
        .filter(|(a, b)| a != b)
        .collect();
    arrange(&sizes, &links)
}

fn size(node: &NewNode) -> (f64, f64) {
    match node.kind {
        Kind::Text => {
            let height = text_height(&node.content, TEXT_WIDTH);
            let width = if height > 300.0 { WIDE_TEXT_WIDTH } else { TEXT_WIDTH };
            (width, text_height(&node.content, width).max(80.0))
        }
        Kind::File => {
            let ext = node.content.rsplit('.').next().unwrap_or_default().to_lowercase();
            if IMAGES.contains(&ext.as_str()) { IMAGE_CARD } else { SMALL_CARD }
        }
        Kind::Link => SMALL_CARD,
        Kind::Group => EMPTY_GROUP,
    }
}

/// Położenie elementu. Pomija niepełne i absurdalnie duże wartości.
fn rect(node: &Value) -> Option<Rect> {
    let get = |key: &str| node[key].as_f64().filter(|v| v.abs() < 1e7);
    let r = Rect { x: get("x")?, y: get("y")?, w: get("width")?, h: get("height")? };
    (r.w > 0.0 && r.h > 0.0).then_some(r)
}

fn is_group(node: &Value) -> bool {
    node["type"] == "group"
}

/// Numer elementu o podanym `id`. Uszkodzona tablica może mieć dwa takie same.
fn find(items: &[Value], id: &str) -> Result<usize, String> {
    let mut found = items.iter().enumerate().filter(|(_, item)| item["id"] == id).map(|(i, _)| i);
    match (found.next(), found.next()) {
        (Some(i), None) => Ok(i),
        (None, _) => Err(format!("Na tablicy nie ma elementu ani połączenia `{id}`, którego dotyczy ta zmiana (zob. read_canvas)")),
        _ => Err(format!("Kilka elementów ma to samo `id`: {id}. Użytkownik musi to poprawić")),
    }
}
