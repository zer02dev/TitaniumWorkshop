//! Narzędzia MCP. Widzą tylko obiekty i tablice w `projects/` jednego vaulta.
//! Nie usuwają plików i nie zakładają projektów ani regionów.

use crate::access::AccessFile;
use crate::budget::{limit, Totals};
use crate::canvas;
use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;
use titanium_core::fsutil::{create_vault_lock, lock_vault};
use titanium_core::links::{extract_links, object_links};
use titanium_core::vault::{AGENTS_MD, DEFAULT_TASK_STATUSES};
use titanium_core::{frontmatter, Object, ObjectBase, ObjectPatch, ObjectType, Vault};

/// Błąd trafia do AI, więc mówi też, co zrobić dalej.
pub type ToolResult = Result<Value, String>;

const OFF: &str = "Dostęp AI do tego vaulta jest wyłączony. Użytkownik może go włączyć w TitaniumWorkshop: \
Ustawienia > AI (MCP). Nie trzeba ponownie łączyć serwera MCP.";
const READ_ONLY: &str = "AI może tylko czytać ten vault. Użytkownik może pozwolić na zapis w TitaniumWorkshop: \
Ustawienia > AI (MCP).";

pub const MAX_TEXT: usize = 1024 * 1024;
const MAX_TITLE: usize = 200;

const NUMBERS: [&str; 6] = ["price", "quantity", "amount", "budget", "hours", "cost_estimate"];
const DATES: [&str; 3] = ["date", "due", "ordered"];
/// Tymi polami zarządza aplikacja. `archived` ukrywa cały projekt lub region.
const PROTECTED: [&str; 3] = ["created", "updated", "archived"];

pub struct Tools {
    root: PathBuf,
    access: AccessFile,
}

impl Tools {
    pub fn new(root: PathBuf, access: AccessFile) -> Self {
        Self { root, access }
    }

    /// `None`, gdy nie ma takiego narzędzia.
    pub fn call(&self, name: &str, args: Value) -> Option<ToolResult> {
        Some(match name {
            "vault_overview" => self.read(args, |v, _: NoArgs| overview(v)),
            "vault_guide" => self.read(args, |v, _: NoArgs| Ok(json!(guide(v)))),
            "list_objects" => self.read(args, list_objects),
            "search" => self.read(args, search),
            "read_object" => self.read(args, |v, a: ReadArgs| read_object(v, &a.path)),
            "budget_summary" => self.read(args, budget_summary),
            "find_code" => self.read(args, find_code),
            "create_object" => self.write(args, create_object),
            "update_object" => self.write(args, update_object),
            "edit_text" => self.write(args, edit_text),
            "list_canvases" => self.read(args, canvas::list),
            "read_canvas" => self.read(args, |v, a: ReadArgs| canvas::read(v, &a.path)),
            "create_canvas" => self.write(args, canvas::create),
            "update_canvas" => self.write(args, canvas::update),
            _ => return None,
        })
    }

    /// Otwiera vault przy każdym wywołaniu, więc zmiana zgody działa od razu.
    fn open(&self) -> Result<Vault, String> {
        let vault = Vault::open(&self.root).map_err(|_| OFF.to_string())?;
        if !self.access.get(&vault).enabled {
            return Err(OFF.into());
        }
        no_links(&vault, "projects")?;
        Ok(vault)
    }

    fn read<A: DeserializeOwned>(&self, args: Value, tool: impl Fn(&Vault, A) -> ToolResult) -> ToolResult {
        let vault = self.open()?;
        tool(&vault, parse(args)?)
    }

    fn write<A: DeserializeOwned>(&self, args: Value, tool: impl Fn(&Vault, A) -> ToolResult) -> ToolResult {
        let vault = self.open()?;
        let check = || match self.access.get(&vault) {
            a if !a.enabled => Err(OFF.to_string()),
            a if !a.write => Err(READ_ONLY.to_string()),
            _ => Ok(()),
        };
        check()?;
        let args = parse(args)?;
        no_links(&vault, ".titanium/write.lock")?;
        create_vault_lock(vault.root()).map_err(text)?;
        let _lock = lock_vault(vault.root())
            .map_err(text)?
            .ok_or("Nie można zablokować vaulta, więc nic nie zapisano")?;
        // Użytkownik mógł cofnąć zgodę, gdy czekaliśmy na blokadę.
        check()?;
        tool(&vault, args)
    }
}

pub fn text(e: impl ToString) -> String {
    e.to_string()
}

fn parse<A: DeserializeOwned>(args: Value) -> Result<A, String> {
    serde_json::from_value(args).map_err(|e| format!("Niepoprawne argumenty: {e}"))
}

// --- Ścieżki ---

/// Odrzuca dowiązania, bo mogą prowadzić poza vault. Końcówka ścieżki może
/// jeszcze nie istnieć.
pub fn no_links(vault: &Vault, rel: &str) -> Result<(), String> {
    let mut full = vault.root().to_path_buf();
    for part in rel.split('/') {
        full.push(part);
        match fs::symlink_metadata(&full) {
            Ok(meta) if meta.is_symlink() => return Err(format!("Ścieżka zawiera dowiązanie: {rel}")),
            Ok(_) => {}
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e.to_string()),
        }
    }
    Ok(())
}

pub fn check_part(part: &str) -> Result<(), String> {
    let bad = |c: char| matches!(c, '/' | '\\' | ':') || c.is_control();
    if part.is_empty() || part.starts_with('.') || part.contains(bad) {
        return Err(format!("Niedozwolona nazwa: {part}"));
    }
    Ok(())
}

fn check_path(vault: &Vault, rel: &str) -> Result<(), String> {
    if !rel.starts_with("projects/") || !rel.ends_with(".md") {
        return Err("Ścieżka musi prowadzić do pliku .md w projects/ (zob. list_objects)".into());
    }
    rel.split('/').try_for_each(check_part)?;
    no_links(vault, rel)
}

pub fn check_dir(vault: &Vault, rel: &str) -> Result<(), String> {
    no_links(vault, rel)?;
    if !vault.root().join(rel).is_dir() {
        return Err(format!("Nie ma folderu {rel} (zob. vault_overview)"));
    }
    Ok(())
}

fn rel_path(obj: &Object) -> String {
    obj.path.to_string_lossy().replace('\\', "/")
}

/// Projekt z położenia pliku: `projects/<projekt>/...`.
fn project_of(rel: &str) -> &str {
    rel.split('/').nth(1).unwrap_or_default()
}

/// Wszystkie obiekty po kolei. Skan pomija dowiązania i ukryte foldery.
fn objects(vault: &Vault) -> Result<Vec<Object>, String> {
    let mut objects = vault.scan().map_err(text)?.objects;
    objects.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(objects)
}

/// Nazwy (slugi) wszystkich obiektów projektu. Plik z błędem też istnieje.
fn slugs(vault: &Vault, project: &str) -> Result<HashSet<String>, String> {
    let report = vault.scan().map_err(text)?;
    let paths = report.objects.iter().map(rel_path).chain(report.errors.into_iter().map(|e| e.path));
    let slug = |path: String| Some(path.rsplit('/').next()?.strip_suffix(".md")?.to_lowercase());
    Ok(paths.filter(|p| project_of(p) == project).filter_map(slug).collect())
}

/// Krok planu, którego zadania już nie ma (np. jest w koszu). Aplikacja też
/// go nie pokazuje, ale zostawia w pliku, bo zadanie może jeszcze wrócić.
fn is_gone(step: &serde_yaml::Value, slugs: &HashSet<String>) -> bool {
    let links = step.get("task").and_then(|t| t.as_str()).map(extract_links).unwrap_or_default();
    links.first().is_some_and(|slug| !slugs.contains(slug))
}

/// Usuwa z odpowiedzi kroki nieistniejących zadań.
fn hide_gone_steps(obj: &mut Object, slugs: &HashSet<String>) {
    if let (ObjectType::Plan, Some(serde_yaml::Value::Sequence(steps))) =
        (obj.meta.object_type, obj.meta.extra.get_mut("steps"))
    {
        steps.retain(|s| !is_gone(s, slugs));
    }
}

pub fn version(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().take(16).map(|b| format!("{b:02x}")).collect()
}

/// Wczytuje obiekt razem z wersją dokładnie tej samej treści pliku.
pub fn load(vault: &Vault, rel: &str) -> Result<(Object, String), String> {
    check_path(vault, rel)?;
    let full = vault.resolve(rel).map_err(text)?;
    let src = fs::read_to_string(full).map_err(|e| match e.kind() {
        ErrorKind::NotFound => format!("Nie ma pliku {rel}. Mógł zostać usunięty albo dostać nową nazwę (zob. list_objects lub search)"),
        _ => e.to_string(),
    })?;
    let (meta, body) = frontmatter::parse(&src).map_err(text)?;
    Ok((Object { meta, body, path: rel.into() }, version(src.as_bytes())))
}

// --- Odczyt ---

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NoArgs {}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReadArgs {
    path: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ListArgs {
    project: Option<String>,
    region: Option<String>,
    #[serde(rename = "type")]
    object_type: Option<ObjectType>,
    status: Option<String>,
    #[serde(default)]
    offset: usize,
    limit: Option<usize>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SearchArgs {
    query: String,
    limit: Option<usize>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CodeArgs {
    code: String,
    limit: Option<usize>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BudgetArgs {
    project: String,
    region: Option<String>,
}

/// Instrukcja z `AGENTS.md` i kolumny zadań tego vaulta.
fn guide(vault: &Vault) -> String {
    let mut out = format!(
        "{}\n## Kolumny zadań w tym vaulcie\n\nTe statusy zadań obowiązują w tym vaulcie (w kolejności tablicy):\n\n\
         | status | kolumna | ukończone |\n|---|---|---|\n",
        AGENTS_MD.trim_end()
    );
    for s in vault.task_statuses() {
        let name = match DEFAULT_TASK_STATUSES.iter().find(|(key, ..)| *key == s.key) {
            Some((_, name, _)) if s.name.is_empty() => name.to_string(),
            _ => s.name.clone(),
        };
        out += &format!("| `{}` | {} | {} |\n", s.key, name, if s.done { "tak" } else { "nie" });
    }
    out
}

fn overview(vault: &Vault) -> ToolResult {
    let summary = vault.summary().map_err(text)?;
    Ok(json!({
        "currency": vault.config().currency,
        "projects": summary.projects,
        "unreadable_files": summary.errors,
    }))
}

fn list_objects(vault: &Vault, args: ListArgs) -> ToolResult {
    let limit = args.limit.unwrap_or(100).clamp(1, 500);
    let found: Vec<Object> = objects(vault)?
        .into_iter()
        .filter(|o| args.project.as_deref().is_none_or(|p| project_of(&rel_path(o)) == p))
        .filter(|o| args.region.is_none() || o.region_from_path() == args.region)
        .filter(|o| args.object_type.is_none_or(|t| o.meta.object_type == t))
        .filter(|o| args.status.as_deref().is_none_or(|s| o.meta.status.as_deref().unwrap_or("") == s))
        .collect();
    let mut known: BTreeMap<String, HashSet<String>> = BTreeMap::new();
    let mut shown: Vec<Object> = found.iter().skip(args.offset).take(limit).cloned().collect();
    for plan in shown.iter_mut().filter(|o| o.meta.object_type == ObjectType::Plan) {
        let project = project_of(&rel_path(plan)).to_string();
        if !known.contains_key(&project) {
            known.insert(project.clone(), slugs(vault, &project)?);
        }
        hide_gone_steps(plan, &known[&project]);
    }
    let page: Vec<Value> = shown
        .iter()
        .map(|o| {
            let path = rel_path(o);
            let mut item = json!({
                "type": o.meta.object_type,
                "title": o.meta.title,
                "status": o.meta.status,
                "project": project_of(&path),
                "region": o.region_from_path(),
                "path": path,
                "fields": serde_json::to_value(&o.meta.extra).unwrap_or(Value::Null),
            });
            if o.meta.object_type == ObjectType::Task {
                item["done"] = json!(vault.is_done_status(o.meta.status.as_deref()));
            }
            item
        })
        .collect();
    let next = args.offset.saturating_add(page.len());
    let next_offset = (!page.is_empty() && next < found.len()).then_some(next);
    Ok(json!({ "total": found.len(), "next_offset": next_offset, "objects": page }))
}

fn search(vault: &Vault, args: SearchArgs) -> ToolResult {
    let limit = args.limit.unwrap_or(20).clamp(1, 100);
    let mut hits = vault.search(&args.query, limit).map_err(text)?;
    hits.retain(|hit| check_path(vault, &hit.object.path).is_ok());
    Ok(json!({ "results": hits }))
}

/// Miejsca w magazynie o kodzie najbliższym podanemu (także z pomyłkami odczytu).
fn find_code(vault: &Vault, args: CodeArgs) -> ToolResult {
    let limit = args.limit.unwrap_or(5).clamp(1, 50);
    let mut found = vault.find_code(&args.code, limit).map_err(text)?;
    found.retain(|m| check_path(vault, &m.object.path).is_ok());
    Ok(json!({ "results": found }))
}

fn read_object(vault: &Vault, rel: &str) -> ToolResult {
    let (mut obj, version) = load(vault, rel)?;
    let slug = obj.slug().to_lowercase();
    let known = slugs(vault, project_of(rel))?;
    hide_gone_steps(&mut obj, &known);
    let mut missing: Vec<String> = object_links(&obj);
    // Linki ze ścieżką albo rozszerzeniem prowadzą do plików, a nie do obiektów.
    missing.retain(|link| !link.contains(['/', '.']) && !known.contains(link));
    missing.sort();
    missing.dedup();
    let mentioned_in: Vec<_> = objects(vault)?
        .iter()
        .filter(|o| project_of(&rel_path(o)) == project_of(rel) && o.path != obj.path)
        .filter(|o| object_links(o).contains(&slug))
        .map(Object::to_ref)
        .collect();
    let object = serde_json::to_value(obj.to_data()).map_err(text)?;
    Ok(json!({ "version": version, "object": object, "mentioned_in": mentioned_in, "missing_links": missing }))
}

fn budget_summary(vault: &Vault, args: BudgetArgs) -> ToolResult {
    check_part(&args.project)?;
    let container = match &args.region {
        Some(region) => {
            check_part(region)?;
            format!("projects/{}/regions/{region}", args.project)
        }
        None => format!("projects/{}", args.project),
    };
    check_dir(vault, &container)?;
    // Tak jak w aplikacji liczy się folder, a nie pole `type`.
    let archived: Vec<String> = vault
        .summary()
        .map_err(text)?
        .projects
        .into_iter()
        .filter(|p| p.slug == args.project)
        .flat_map(|p| p.regions)
        .filter(|r| r.archived)
        .map(|r| r.slug)
        .collect();
    let (mut totals, mut found) = (Totals::default(), None);
    for obj in objects(vault)? {
        let path = rel_path(&obj);
        match path.split('/').collect::<Vec<_>>()[..] {
            ["projects", p, "regions", region, folder, _] if p == args.project => {
                let wanted = match args.region.as_deref() {
                    Some(r) => r == region,
                    None => !archived.iter().any(|a| a == region),
                };
                match folder {
                    _ if !wanted => {}
                    "parts" => totals.add_part(&obj),
                    "expenses" => totals.add_expense(&obj),
                    "assumptions" if args.region.is_some() && found.is_none() => {
                        found = limit(&obj).map(|v| (v, path.clone()));
                    }
                    _ => {}
                }
            }
            ["projects", p, "assumptions", _] if p == args.project && args.region.is_none() && found.is_none() => {
                found = limit(&obj).map(|v| (v, path.clone()));
            }
            _ => {}
        }
    }
    let mut out = totals.summary(found);
    out["currency"] = json!(vault.config().currency);
    Ok(out)
}

// --- Zapis ---

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateArgs {
    project: String,
    region: Option<String>,
    #[serde(rename = "type")]
    object_type: ObjectType,
    title: String,
    status: Option<String>,
    body: Option<String>,
    #[serde(default)]
    fields: BTreeMap<String, Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct UpdateArgs {
    path: String,
    version: String,
    title: Option<String>,
    status: Option<String>,
    body: Option<String>,
    #[serde(default)]
    fields: BTreeMap<String, Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EditArgs {
    path: String,
    version: String,
    old_text: String,
    new_text: String,
}

fn create_object(vault: &Vault, args: CreateArgs) -> ToolResult {
    use ObjectType::*;
    let default_status = match args.object_type {
        Task => Some(vault.first_task_status()),
        Part => Some("planowana".into()),
        Plan => Some("pomysl".into()),
        Assumption => Some("aktywne".into()),
        Note | Spec | Log | Expense | Storage => None,
        Project | Region | Contact | Canvas | File => return Err("AI nie może tworzyć obiektów tego typu".into()),
    };
    check_part(&args.project)?;
    let container = match &args.region {
        Some(region) => {
            check_part(region)?;
            format!("projects/{}/regions/{region}", args.project)
        }
        None if args.object_type == Assumption => format!("projects/{}", args.project),
        None => return Err("Podaj `region`. Bez regionu można dodać tylko założenie projektu".into()),
    };
    check_dir(vault, &container)?;
    no_links(vault, &format!("{container}/{}", args.object_type.folder().unwrap_or_default()))?;

    let title = check_title(&args.title)?;
    let status = args.status.filter(|s| !s.is_empty()).or(default_status);
    check_status(vault, args.object_type, status.as_deref())?;
    let fields = check_fields(args.fields)?;
    // Data na początku nazwy pliku układa dziennik po kolei, tak jak w aplikacji.
    let name = match (args.object_type, fields.get("date").and_then(|d| d.as_str())) {
        (Log, Some(date)) => Some(format!("{date} {title}")),
        (Log, None) => return Err("Wpis dziennika wymaga pola `date` w `fields` (RRRR-MM-DD)".into()),
        _ => None,
    };
    let body = args.body.as_deref().map(check_body).transpose()?;
    let new = ObjectPatch { title: Some(title), status, body, fields, base: None };
    let obj = vault
        .create_with(&args.project, args.region.as_deref(), args.object_type, name.as_deref(), new)
        .map_err(text)?;
    saved(vault, &rel_path(&obj))
}

fn update_object(vault: &Vault, args: UpdateArgs) -> ToolResult {
    let obj = load_version(vault, &args.path, &args.version)?;
    if args.title.is_none() && args.status.is_none() && args.body.is_none() && args.fields.is_empty() {
        return Err("Podaj, co zmienić: title, status, body lub fields".into());
    }
    if let Some(status) = &args.status {
        check_status(vault, obj.meta.object_type, Some(status.as_str()).filter(|s| !s.is_empty()))?;
    }
    let mut fields = check_fields(args.fields)?;
    // AI nie widzi ukrytych kroków, więc jej zmiana nie może ich skasować.
    if let (ObjectType::Plan, Some(serde_yaml::Value::Sequence(new))) = (obj.meta.object_type, fields.get_mut("steps")) {
        let known = slugs(vault, project_of(&args.path))?;
        let old = obj.meta.extra.get("steps").and_then(|s| s.as_sequence()).into_iter().flatten();
        let hidden: Vec<_> = old.filter(|s| is_gone(s, &known) && !new.contains(s)).cloned().collect();
        new.extend(hidden);
    }
    let patch = ObjectPatch {
        title: args.title.as_deref().map(check_title).transpose()?,
        status: args.status,
        body: args.body.as_deref().map(check_body).transpose()?,
        fields,
        base: None,
    };
    apply(vault, obj, patch)
}

fn edit_text(vault: &Vault, args: EditArgs) -> ToolResult {
    let obj = load_version(vault, &args.path, &args.version)?;
    // Pliki z Windowsa mogą mieć `\r\n`, a AI zwykle wysyła `\n`.
    let crlf = obj.body.contains("\r\n");
    let ends = |s: &str| if crlf { s.replace("\r\n", "\n").replace('\n', "\r\n") } else { s.to_string() };
    let (old, new) = (ends(&args.old_text), ends(&args.new_text));
    if old.is_empty() {
        return Err("`old_text` nie może być pusty".into());
    }
    match obj.body.matches(&old).count() {
        1 => {}
        0 => return Err("Nie ma takiego tekstu w treści. Odczytaj obiekt ponownie (read_object)".into()),
        n => return Err(format!("Ten tekst występuje {n} razy. Podaj dłuższy, unikalny fragment")),
    }
    let body = obj.body.replacen(&old, &new, 1);
    if body.len() > MAX_TEXT {
        return Err("Treść jest za długa".into());
    }
    apply(vault, obj, ObjectPatch { body: Some(body), ..Default::default() })
}

/// Zapis wymaga wersji z odczytu, więc AI nie nadpisze zmian, których nie widziało.
fn load_version(vault: &Vault, rel: &str, expected: &str) -> Result<Object, String> {
    let (obj, version) = load(vault, rel)?;
    if version != expected {
        return Err("Plik zmienił się od ostatniego odczytu. Odczytaj go ponownie (read_object) i powtórz zmianę".into());
    }
    Ok(obj)
}

/// Programy, które nie używają naszej blokady, mogą zmienić plik po
/// sprawdzeniu wersji. Dlatego rdzeń porównuje jeszcze każdą zmienianą wartość.
fn apply(vault: &Vault, obj: Object, mut patch: ObjectPatch) -> ToolResult {
    let now = |key: &String| obj.meta.extra.get(key).cloned().unwrap_or(serde_yaml::Value::Null);
    let fields = patch.fields.keys().map(|key| (key.clone(), now(key))).collect();
    let rel = rel_path(&obj);
    patch.base = Some(ObjectBase {
        id: Some(obj.meta.id.clone()),
        title: Some(obj.meta.title.clone()),
        status: Some(obj.meta.status.clone().unwrap_or_default()),
        fields,
        body: Some(obj.body.clone()),
    });
    // Po zmianie tytułu plik ma nową nazwę.
    let updated = vault.update_object(&rel, patch).map_err(text)?;
    saved(vault, &rel_path(&updated))
}

/// Nowa wersja pozwala od razu wprowadzić kolejną zmianę.
fn saved(vault: &Vault, rel: &str) -> ToolResult {
    let (obj, version) = load(vault, rel)?;
    Ok(json!({ "saved": true, "path": rel, "title": obj.meta.title, "version": version }))
}

pub fn check_title(title: &str) -> Result<String, String> {
    let title = title.trim();
    if title.is_empty() || title.chars().count() > MAX_TITLE || title.chars().any(char::is_control) {
        return Err(format!("Tytuł musi mieć jeden wiersz i od 1 do {MAX_TITLE} znaków"));
    }
    Ok(title.into())
}

/// Treść zaczyna się po pustym wierszu i kończy nowym wierszem.
fn check_body(body: &str) -> Result<String, String> {
    if body.len() > MAX_TEXT {
        return Err("Treść jest za długa".into());
    }
    let body = body.trim_matches(['\r', '\n']).trim_end();
    Ok(if body.is_empty() { "\n".into() } else { format!("\n{body}\n") })
}

/// Aplikacja nie pokazałaby poprawnie obiektu z nieznanym statusem.
fn check_status(vault: &Vault, object_type: ObjectType, status: Option<&str>) -> Result<(), String> {
    let tasks: Vec<String> = vault.task_statuses().into_iter().map(|s| s.key).collect();
    let tasks: Vec<&str> = tasks.iter().map(String::as_str).collect();
    let allowed: &[&str] = match object_type {
        ObjectType::Plan => &["pomysl", "research", "decyzja", "zaplanowane", "odrzucone"],
        ObjectType::Task => &tasks,
        ObjectType::Part => &["planowana", "zamowiona", "dostarczona", "zamontowana", "zdemontowana", "zwrot", "do-sprzedazy"],
        ObjectType::Assumption => &["aktywne", "zmienione", "porzucone"],
        _ => return Ok(()),
    };
    match status {
        Some(s) if allowed.contains(&s) => Ok(()),
        _ => Err(format!("Dozwolone statusy: {}", allowed.join(", "))),
    }
}

fn check_fields(fields: BTreeMap<String, Value>) -> Result<BTreeMap<String, serde_yaml::Value>, String> {
    let mut out = BTreeMap::new();
    for (key, value) in fields {
        let name = key.as_str();
        if key.trim().is_empty() || key.chars().any(char::is_control) {
            return Err("Niepoprawna nazwa pola".into());
        }
        if PROTECTED.contains(&name) {
            return Err(format!("AI nie może zmieniać pola `{key}`"));
        }
        if !value.is_null() && NUMBERS.contains(&name) && !value.as_f64().is_some_and(|n| n >= 0.0) {
            return Err(format!("Pole `{key}` musi być liczbą, co najmniej 0"));
        }
        if !value.is_null() && DATES.contains(&name) && !value.as_str().is_some_and(is_date) {
            return Err(format!("Pole `{key}` musi być datą RRRR-MM-DD"));
        }
        out.insert(key, serde_yaml::to_value(value).map_err(text)?);
    }
    Ok(out)
}

fn is_date(s: &str) -> bool {
    let b = s.as_bytes();
    let digits = |r: std::ops::Range<usize>| b[r].iter().all(u8::is_ascii_digit);
    b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && digits(0..4)
        && digits(5..7)
        && digits(8..10)
        && ("01"..="12").contains(&&s[5..7])
        && ("01"..="31").contains(&&s[8..10])
}

// --- Lista narzędzi ---

/// Lista jest zawsze taka sama: przełączniki sprawdzamy dopiero przy
/// wywołaniu, więc po ich zmianie nie trzeba ponownie łączyć programu AI.
pub fn list() -> Value {
    let string = |description: &str| json!({ "type": "string", "description": description });
    let types = ["assumption", "plan", "task", "note", "part", "spec", "log", "expense", "storage"];
    let path = string("Ścieżka z list_objects lub search, np. projects/e36/regions/silnik/tasks/montaz-turbo.md");
    let version = string("Wartość version z ostatniego read_object lub zapisu tego pliku");
    let project = string("Nazwa folderu projektu (slug z vault_overview)");
    let region = string("Nazwa folderu regionu (slug z vault_overview)");
    let fields = json!({
        "type": "object",
        "description": "Dodatkowe pola, np. due, price, amount, date (zob. vault_guide). Kwoty to liczby, daty mają format RRRR-MM-DD. null usuwa pole."
    });

    let color = string("Od \"1\" do \"6\" (czerwony, pomarańczowy, żółty, zielony, turkusowy, fioletowy) albo np. \"#4c8a5f\". Przy zmianie pusty tekst usuwa kolor");
    let content = string("text: prosty Markdown (nagłówki, pogrubienie, listy) i wzory LaTeX w $...$ lub $$...$$; file: ścieżka do obiektu .md albo pliku z files/ lub documents/; \
                          link: adres http(s); group: nazwa grupy");
    let direction = json!({ "type": "string", "enum": ["forward", "both", "none"], "description": "Groty strzałki. Nowe połączenie domyślnie ma forward" });
    let item = |properties: Value, required: &[&str]| json!({
        "type": "array", "maxItems": 200,
        "items": { "type": "object", "properties": properties, "required": required, "additionalProperties": false }
    });
    let new_nodes = item(json!({
        "id": string("Własny, unikalny identyfikator, np. turbo. Używaj go w połączeniach i grupach"),
        "type": { "type": "string", "enum": ["text", "file", "link", "group"] },
        "content": content, "color": color,
        "group": string("id nowej lub istniejącej grupy, w której ma być karta")
    }), &["id", "type", "content"]);
    let new_edges = item(json!({
        "from": string("id elementu początkowego"), "to": string("id elementu końcowego"),
        "label": string("Krótki podpis"), "color": color, "direction": direction
    }), &["from", "to"]);

    json!([
        tool("vault_overview", "Przegląd vaulta", true,
            "Zwraca projekty, regiony, założenia, liczbę obiektów, walutę i pliki z błędami. Zacznij od tego narzędzia.",
            json!({}), &[]),
        tool("vault_guide", "Opis pól i statusów", true,
            "Opisuje typy obiektów, pola, statusy i linki. Wywołaj przed pierwszym zapisem.",
            json!({}), &[]),
        tool("list_objects", "Lista obiektów", true,
            "Wyświetla obiekty z polami, ale bez treści. Zadania mają też pole done (status z kolumny „ukończone”). Filtry można łączyć. Przydaje się np. do szukania zadań bez części \
             (brak pola parts). Jeśli next_offset nie jest null, podaj go jako offset, aby pobrać dalszą część.",
            json!({
                "project": project, "region": region,
                "type": { "type": "string", "enum": ["project", "region", "assumption", "plan", "task", "note", "part", "spec", "log", "expense", "storage", "contact", "file"] },
                "status": string("Dokładny status, np. w-trakcie. Pusty tekst = bez statusu"),
                "offset": { "type": "integer", "minimum": 0 },
                "limit": { "type": "integer", "minimum": 1, "maximum": 500, "description": "Domyślnie 100" }
            }), &[]),
        tool("search", "Szukaj", true,
            "Szuka słów w tytułach i treści obiektów, bez rozróżniania wielkości liter i polskich znaków. Nie przeszukuje pól \
             ani tablic (zob. list_canvases). Wszystkie słowa muszą wystąpić w obiekcie.",
            json!({
                "query": string("Szukane słowa"),
                "limit": { "type": "integer", "minimum": 1, "maximum": 100, "description": "Domyślnie 20" }
            }), &["query"]),
        tool("read_object", "Odczytaj obiekt", true,
            "Zwraca pola, pełną treść Markdown, obiekty z linkami do tego pliku (mentioned_in), linki do \
             nieistniejących lub usuniętych obiektów (missing_links) i version. \
             Wywołaj przed każdą zmianą pliku, chyba że masz version z jego ostatniego zapisu.",
            json!({ "path": path }), &["path"]),
        tool("budget_summary", "Podsumowanie budżetu", true,
            "Liczy budżet projektu lub regionu tak jak aplikacja: wydatki, zamówione i kupione części, planowane zakupy, \
             kategorie i limit. Podsumowanie projektu pomija zarchiwizowane regiony.",
            json!({ "project": project, "region": region }), &["project"]),
        tool("find_code", "Znajdź miejsce po kodzie", true,
            "Szuka miejsca w magazynie (type storage) po kodzie napisanym na pudełku, np. K7M. Toleruje pomyłki odczytu \
             (np. 0 zamiast D, 1 zamiast 7). Wyniki są posortowane od najbliższego; exact = kod pasuje dokładnie. \
             Zawartość miejsca: read_object (treść i mentioned_in).",
            json!({
                "code": string("Kod z pudełka, wielkość liter, spacje i myślniki nie mają znaczenia"),
                "limit": { "type": "integer", "minimum": 1, "maximum": 50, "description": "Domyślnie 5" }
            }), &["code"]),
        tool("create_object", "Utwórz obiekt", false,
            "Tworzy nowy obiekt, np. zadanie, notatkę, część, wydatek lub miejsce w magazynie (bez pola code dostaje wolny kod). Najpierw sprawdź przez search lub list_objects, \
             czy już nie istnieje. Region jest wymagany, chyba że dodajesz założenie całego projektu. Wpis dziennika wymaga \
             pola date. Nie tworzy projektów ani regionów.",
            json!({
                "project": project, "region": region,
                "type": { "type": "string", "enum": types },
                "title": string("Krótki tytuł w jednym wierszu"),
                "status": string("Status z vault_guide. Domyślnie: pierwsza kolumna zadań, planowana, pomysl lub aktywne, zależnie od typu"),
                "body": string("Treść Markdown bez frontmattera. Punkt checklisty: - [ ] tekst"),
                "fields": fields
            }), &["project", "type", "title"]),
        tool("update_object", "Zmień obiekt", false,
            "Zmienia tylko podane wartości. body zastępuje całą treść, więc do małych poprawek i checklist użyj edit_text. \
             Jeśli plik zmienił się od odczytu, niczego nie zapisuje. Wtedy odczytaj go ponownie.",
            json!({
                "path": path, "version": version,
                "title": string("Nowy tytuł. Zmienia też nazwę pliku i linki do niego, więc potem używaj path z odpowiedzi"),
                "status": string("Nowy status z vault_guide. Pusty tekst usuwa status, jeśli typ na to pozwala"),
                "body": string("Cała nowa treść Markdown bez frontmattera"),
                "fields": fields
            }), &["path", "version"]),
        tool("edit_text", "Popraw fragment treści", false,
            "Zamienia jeden fragment treści obiektu. Tak odhaczysz punkt checklisty (zamień \"- [ ] tekst\" na \"- [x] tekst\"), \
             dopiszesz tekst lub go poprawisz. old_text musi wystąpić w treści dokładnie raz. Nie zmienia pól ani tytułu.",
            json!({
                "path": path, "version": version,
                "old_text": string("Obecny fragment, dokładnie jak w body z read_object"),
                "new_text": string("Nowy fragment")
            }), &["path", "version", "old_text", "new_text"]),
        tool("list_canvases", "Lista tablic", true,
            "Wyświetla tablice (Canvas) z kartami i połączeniami. To nie jest tablica Kanban: zadania na niej to zwykłe \
             obiekty typu task.",
            json!({ "project": project, "region": region }), &[]),
        tool("read_canvas", "Odczytaj tablicę", true,
            "Zwraca version, wszystkie elementy i połączenia w formacie JSON Canvas oraz tytuły i statusy obiektów z kart \
             (linked_objects). Nie zwraca treści zdjęć. Wywołaj przed każdą zmianą tablicy, chyba że masz version z jej \
             ostatniego zapisu.",
            json!({ "path": string("Ścieżka z list_canvases") }), &["path"]),
        tool("create_canvas", "Utwórz tablicę", false,
            "Tworzy w regionie tablicę z kartami, grupami i połączeniami. Najpierw sprawdź przez list_canvases, czy już nie \
             istnieje. Zadania, części i inne istniejące obiekty dodawaj jako karty file, zamiast przepisywać je jako tekst. \
             Aplikacja sama rozmieszcza elementy: połączone karty układa od lewej do prawej, zgodnie z from i to.",
            json!({
                "project": project, "region": region,
                "title": string("Krótki tytuł. Jest też nazwą pliku"),
                "nodes": new_nodes, "edges": new_edges
            }), &["project", "region", "title"]),
        tool("update_canvas", "Zmień tablicę", false,
            "Dodaje elementy i połączenia albo zmienia podane. Pozostałych nie zmienia. Niczego nie usuwa ani nie przesuwa. \
             Nowe elementy trafiają na wolne miejsce, w miarę możliwości obok połączonych z nimi kart. Całe wywołanie to \
             jeden zapis: przy błędzie albo zmianie pliku od odczytu nic się nie zapisuje. text_may_be_cut_off zawiera id \
             kart, na których tekst może się nie mieścić. Powiedz o nich użytkownikowi.",
            json!({
                "path": string("Ścieżka z list_canvases"),
                "version": string("Wartość version z ostatniego read_canvas lub zapisu tej tablicy"),
                "add_nodes": new_nodes,
                "update_nodes": item(json!({
                    "id": string("id elementu z read_canvas"),
                    "content": string("Cała nowa treść. Typ elementu się nie zmieni. Format jak w add_nodes"),
                    "color": color
                }), &["id"]),
                "add_edges": new_edges,
                "update_edges": item(json!({
                    "id": string("id połączenia z read_canvas"),
                    "label": string("Nowy podpis. Pusty tekst go usuwa"),
                    "color": color, "direction": direction
                }), &["id"])
            }), &["path", "version"]),
    ])
}

fn tool(name: &str, title: &str, read_only: bool, description: &str, properties: Value, required: &[&str]) -> Value {
    let mut schema = json!({ "type": "object", "properties": properties, "additionalProperties": false });
    if !required.is_empty() {
        schema["required"] = json!(required);
    }
    // Nowy obiekt lub tablica niczego nie nadpisuje. Edycja może usunąć tekst.
    let destructive = !read_only && !name.starts_with("create_");
    json!({
        "name": name,
        "title": title,
        "description": description,
        "inputSchema": schema,
        "annotations": {
            "title": title,
            "readOnlyHint": read_only,
            "destructiveHint": destructive,
            "idempotentHint": read_only,
            "openWorldHint": false,
        },
    })
}
