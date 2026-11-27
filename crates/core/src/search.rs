//! Wyszukiwanie w całym vaulcie (tytuły i treść), bez wielkości liter
//! i polskich znaków: "zebatka" znajdzie "Zębatka".

use crate::error::Result;
use crate::model::{ObjectRef, ObjectType};
use crate::vault::Vault;
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct SearchHit {
    #[serde(flatten)]
    pub object: ObjectRef,
    pub project: String,
    /// Fragment treści wokół trafienia (pusty, gdy pasował tylko tytuł).
    pub snippet: String,
    #[serde(skip)]
    score: u32,
}

/// Jedna litera bez wielkości i znaków diakrytycznych (1 znak → 1 znak,
/// żeby pozycje w tekście złożonym i oryginalnym się pokrywały).
fn fold_char(c: char) -> char {
    let c = c.to_lowercase().next().unwrap_or(c);
    match c {
        'ą' | 'ä' | 'á' | 'à' | 'â' => 'a',
        'ć' | 'č' | 'ç' => 'c',
        'ę' | 'é' | 'è' | 'ě' | 'ë' => 'e',
        'í' | 'ì' | 'î' => 'i',
        'ł' => 'l',
        'ń' | 'ň' => 'n',
        'ó' | 'ö' | 'ô' | 'ò' => 'o',
        'ř' => 'r',
        'ś' | 'š' => 's',
        'ú' | 'ü' | 'ů' | 'ù' => 'u',
        'ý' => 'y',
        'ź' | 'ż' | 'ž' => 'z',
        other => other,
    }
}

pub fn fold(s: &str) -> String {
    s.chars().map(fold_char).collect()
}

/// Treść bez znaczników Markdown, do szukania i podglądu.
fn plain(body: &str) -> String {
    let mut out = String::with_capacity(body.len());
    let mut rest = body;
    while let Some(start) = rest.find("[[") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        match after.find("]]") {
            Some(end) => {
                let inner = &after[..end];
                // [[cel|Etykieta]] → Etykieta, [[cel]] → cel; osadzenia ![[...]] pomijamy.
                if !out.ends_with('!') {
                    out.push_str(inner.rsplit('|').next().unwrap_or(inner));
                } else {
                    out.pop();
                }
                rest = &after[end + 2..];
            }
            None => {
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out.chars()
        .map(|c| if matches!(c, '#' | '*' | '_' | '`' | '>' | '|') { ' ' } else { c })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn snippet_around(text: &str, folded: &str, term: &str) -> String {
    let Some(byte) = folded.find(term) else { return String::new() };
    let at = folded[..byte].chars().count();
    let chars: Vec<char> = text.chars().collect();
    let start = at.saturating_sub(40);
    let end = (at + term.chars().count() + 80).min(chars.len());
    let mut s: String = chars[start..end].iter().collect();
    if start > 0 {
        s = format!("…{s}");
    }
    if end < chars.len() {
        s.push('…');
    }
    s
}

impl Vault {
    /// Szuka we wszystkich projektach. Każde słowo zapytania musi wystąpić
    /// w tytule albo treści; trafienia w tytule są wyżej.
    pub fn search(&self, query: &str, limit: usize) -> Result<Vec<SearchHit>> {
        let q = fold(query.trim());
        let terms: Vec<&str> = q.split_whitespace().collect();
        if terms.is_empty() {
            return Ok(Vec::new());
        }

        let mut hits = Vec::new();
        let projects_dir = self.root().join("projects");
        let Ok(entries) = std::fs::read_dir(&projects_dir) else {
            return Ok(hits);
        };
        for entry in entries.filter_map(|e| e.ok()) {
            let project = entry.file_name().to_string_lossy().into_owned();
            if project.starts_with('.') || !entry.path().is_dir() {
                continue;
            }
            for obj in self.project_objects(&project)? {
                if matches!(obj.meta.object_type, ObjectType::Project | ObjectType::Region) {
                    continue;
                }
                let title = fold(&obj.meta.title);
                let text = plain(&obj.body);
                let folded = fold(&text);
                let slug = obj.slug();

                if !terms
                    .iter()
                    .all(|t| title.contains(t) || folded.contains(t) || slug.contains(t))
                {
                    continue;
                }

                let in_title = terms.iter().all(|t| title.contains(t));
                let score = if title.starts_with(&q) {
                    100
                } else if title.contains(&q) {
                    80
                } else if in_title {
                    60
                } else {
                    20
                };
                let snippet = if in_title {
                    String::new()
                } else {
                    let t = terms.iter().find(|t| !title.contains(**t)).unwrap_or(&terms[0]);
                    snippet_around(&text, &folded, t)
                };
                hits.push(SearchHit {
                    object: obj.to_ref(),
                    project: project.clone(),
                    snippet,
                    score,
                });
            }
        }
        hits.sort_by(|a, b| {
            b.score
                .cmp(&a.score)
                .then_with(|| a.object.title.len().cmp(&b.object.title.len()))
                .then_with(|| a.object.title.cmp(&b.object.title))
        });
        hits.truncate(limit);
        Ok(hits)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn example() -> Vault {
        Vault::open(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/vault")).unwrap()
    }

    #[test]
    fn folding_ignores_case_and_polish_letters() {
        assert_eq!(fold("Zębatka ŁOŻYSKO"), "zebatka lozysko");
        assert_eq!(fold("Zębatka").chars().count(), "Zębatka".chars().count());
    }

    #[test]
    fn plain_text_strips_markdown_and_links() {
        assert_eq!(
            plain("## Plan\n**Moment:** 25 Nm, patrz [[olej|Olej silnikowy]] ![[files/x.jpg]] koniec"),
            "Plan Moment: 25 Nm, patrz Olej silnikowy koniec"
        );
    }

    #[test]
    fn finds_titles_and_body_text() {
        let v = example();
        // Bez polskich znaków i wielkości liter.
        let hits = v.search("montaz TURBO", 10).unwrap();
        assert_eq!(hits[0].object.slug, "montaz-turbo");
        assert!(hits[0].snippet.is_empty());

        // Trafienie w treści: z fragmentem tekstu.
        let hits = v.search("podluznicy", 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert!(hits[0].snippet.to_lowercase().contains("podłużnicy"), "{}", hits[0].snippet);
        assert_eq!(hits[0].project, "e36");

        assert!(v.search("   ", 10).unwrap().is_empty());
        assert!(v.search("xyz-nie-ma-takiego", 10).unwrap().is_empty());
        assert!(v.search("turbo", 2).unwrap().len() <= 2);
    }
}
