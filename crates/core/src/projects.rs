//! Projekty i regiony: tworzenie, archiwizacja i usuwanie.
//!
//! Archiwizacja to pole `archived: <data>` w `project.md` / `region.md`:
//! pliki zostają na miejscu (widać je np. w Obsidianie), apka tylko je chowa.
//! Usunąć można wyłącznie zarchiwizowany projekt lub region; jego folder
//! trafia do `.titanium/trash/`, a nie znika z dysku.

use crate::error::{Error, Result};
use crate::model::{new_id, Meta, Object, ObjectType};
use crate::store::{check_segment, now_rfc3339, slugify};
use crate::vault::{is_archived, Vault};
use serde_yaml::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

impl Vault {
    /// Nowy projekt: `projects/<slug>/project.md`.
    pub fn create_project(&self, title: &str) -> Result<Object> {
        let title = clean_title(title)?;
        let projects = self.root().join("projects");
        fs::create_dir_all(&projects)?;
        let slug = unique_dir(&projects, &slugify(&title));
        fs::create_dir_all(projects.join(&slug))?;
        let obj = new_object(
            ObjectType::Project,
            &title,
            Some("w-trakcie".into()),
            None,
            None,
            PathBuf::from(format!("projects/{slug}/project.md")),
        );
        self.write_object(&obj)?;
        Ok(obj)
    }

    /// Nowy region w projekcie: `projects/<p>/regions/<slug>/region.md`.
    pub fn create_region(&self, project: &str, title: &str) -> Result<Object> {
        check_segment(project)?;
        if !self.root().join("projects").join(project).is_dir() {
            return Err(Error::InvalidPath(project.to_string()));
        }
        let title = clean_title(title)?;
        let regions = self.root().join("projects").join(project).join("regions");
        fs::create_dir_all(&regions)?;
        let slug = unique_dir(&regions, &slugify(&title));
        fs::create_dir_all(regions.join(&slug))?;
        let obj = new_object(
            ObjectType::Region,
            &title,
            None,
            Some(project),
            None,
            PathBuf::from(format!("projects/{project}/regions/{slug}/region.md")),
        );
        self.write_object(&obj)?;
        Ok(obj)
    }

    /// Archiwizuje albo przywraca projekt (`region` = None) lub region.
    pub fn set_archived(&self, project: &str, region: Option<&str>, archived: bool) -> Result<()> {
        let mut obj = self.container_object(project, region)?;
        if archived {
            let today = now_rfc3339().chars().take(10).collect::<String>();
            obj.meta.extra.insert("archived".into(), Value::String(today));
        } else {
            obj.meta.extra.remove("archived");
        }
        obj.meta
            .extra
            .insert("updated".into(), Value::String(now_rfc3339()));
        self.write_object(&obj)
    }

    /// Usuwa (do `.titanium/trash/`) zarchiwizowany projekt lub region.
    pub fn delete_container(&self, project: &str, region: Option<&str>) -> Result<()> {
        let obj = self.container_object(project, region)?;
        if !is_archived(&obj) {
            return Err(Error::InvalidInput(
                "można usunąć tylko zarchiwizowany projekt lub region".into(),
            ));
        }
        let dir = self.root().join(obj.path.parent().unwrap_or(Path::new("")));
        let trash = self.root().join(".titanium").join("trash");
        fs::create_dir_all(&trash)?;
        let stamp = time::OffsetDateTime::now_utc().unix_timestamp();
        let name = match region {
            Some(r) => format!("{stamp}-{project}-{r}"),
            None => format!("{stamp}-{project}"),
        };
        fs::rename(dir, trash.join(name))?;
        Ok(())
    }

    /// `project.md` / `region.md`; gdy pliku brak (folder istnieje), tworzy go.
    fn container_object(&self, project: &str, region: Option<&str>) -> Result<Object> {
        check_segment(project)?;
        let (dir, rel, object_type, title) = match region {
            Some(r) => {
                check_segment(r)?;
                (
                    self.root().join("projects").join(project).join("regions").join(r),
                    format!("projects/{project}/regions/{r}/region.md"),
                    ObjectType::Region,
                    r.to_string(),
                )
            }
            None => (
                self.root().join("projects").join(project),
                format!("projects/{project}/project.md"),
                ObjectType::Project,
                project.to_string(),
            ),
        };
        if !dir.is_dir() {
            return Err(Error::InvalidPath(rel));
        }
        if dir.join(if region.is_some() { "region.md" } else { "project.md" }).is_file() {
            return self.read_object(&rel);
        }
        Ok(new_object(
            object_type,
            &title,
            None,
            region.map(|_| project),
            None,
            PathBuf::from(rel),
        ))
    }
}

fn clean_title(title: &str) -> Result<String> {
    let t = title.trim();
    if t.is_empty() {
        return Err(Error::InvalidInput("nazwa nie może być pusta".into()));
    }
    Ok(t.to_string())
}

fn unique_dir(parent: &Path, slug: &str) -> String {
    let mut n = 1;
    loop {
        let name = if n == 1 { slug.to_string() } else { format!("{slug}-{n}") };
        if !parent.join(&name).exists() {
            return name;
        }
        n += 1;
    }
}

fn new_object(
    object_type: ObjectType,
    title: &str,
    status: Option<String>,
    project: Option<&str>,
    region: Option<&str>,
    path: PathBuf,
) -> Object {
    let now = now_rfc3339();
    let mut extra = BTreeMap::new();
    extra.insert("created".to_string(), Value::String(now.clone()));
    extra.insert("updated".to_string(), Value::String(now));
    Object {
        meta: Meta {
            id: new_id(),
            object_type,
            title: title.to_string(),
            status,
            project: project.map(str::to_string),
            region: region.map(str::to_string),
            regions: Vec::new(),
            extra,
        },
        body: "\n".to_string(),
        path,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_vault() -> (Vault, PathBuf) {
        let dir = std::env::temp_dir().join(format!("titanium-proj-{}", new_id()));
        (Vault::init(&dir).unwrap(), dir)
    }

    #[test]
    fn create_project_and_regions_show_in_summary() {
        let (v, dir) = temp_vault();
        let p = v.create_project("Miata NA").unwrap();
        assert_eq!(p.path, PathBuf::from("projects/miata-na/project.md"));
        let p2 = v.create_project("Miata NA").unwrap();
        assert_eq!(p2.path, PathBuf::from("projects/miata-na-2/project.md"));

        let r = v.create_region("miata-na", "Układ hamulcowy").unwrap();
        assert_eq!(r.path, PathBuf::from("projects/miata-na/regions/uklad-hamulcowy/region.md"));
        assert!(v.create_region("nie-ma", "X").is_err());
        assert!(v.create_region("miata-na", "  ").is_err());

        let s = v.summary().unwrap();
        let miata = s.projects.iter().find(|p| p.slug == "miata-na").unwrap();
        assert_eq!(miata.title, "Miata NA");
        assert!(!miata.archived);
        assert_eq!(miata.regions[0].title, "Układ hamulcowy");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn archive_restore_and_delete() {
        let (v, dir) = temp_vault();
        v.create_project("Projekt A").unwrap();
        v.create_region("projekt-a", "Silnik").unwrap();

        // Usunąć można dopiero po archiwizacji.
        assert!(v.delete_container("projekt-a", Some("silnik")).is_err());

        v.set_archived("projekt-a", Some("silnik"), true).unwrap();
        let s = v.summary().unwrap();
        assert!(s.projects[0].regions[0].archived);

        v.set_archived("projekt-a", Some("silnik"), false).unwrap();
        assert!(!v.summary().unwrap().projects[0].regions[0].archived);

        v.set_archived("projekt-a", Some("silnik"), true).unwrap();
        v.delete_container("projekt-a", Some("silnik")).unwrap();
        assert!(!dir.join("projects/projekt-a/regions/silnik").exists());

        v.set_archived("projekt-a", None, true).unwrap();
        assert!(v.summary().unwrap().projects[0].archived);
        v.delete_container("projekt-a", None).unwrap();
        assert!(!dir.join("projects/projekt-a").exists());
        // Foldery trafiły do kosza, a nie zniknęły.
        assert_eq!(fs::read_dir(dir.join(".titanium/trash")).unwrap().count(), 2);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn archiving_a_region_without_region_md_creates_it() {
        let (v, dir) = temp_vault();
        v.create_project("P").unwrap();
        fs::create_dir_all(dir.join("projects/p/regions/bez-pliku/tasks")).unwrap();
        v.set_archived("p", Some("bez-pliku"), true).unwrap();
        assert!(dir.join("projects/p/regions/bez-pliku/region.md").is_file());
        assert!(v.set_archived("p", Some(".."), true).is_err());
        fs::remove_dir_all(dir).unwrap();
    }
}
