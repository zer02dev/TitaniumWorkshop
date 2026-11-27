//! Odczyt i zapis plików Markdown z frontmatterem YAML.

use crate::error::{Error, Result};
use crate::model::Meta;

/// Dzieli plik na (yaml, treść). Zwraca `None`, gdy plik nie ma frontmattera.
pub fn split(src: &str) -> Option<(&str, &str)> {
    let src = src.strip_prefix('\u{feff}').unwrap_or(src);
    let rest = src
        .strip_prefix("---\n")
        .or_else(|| src.strip_prefix("---\r\n"))?;

    let mut offset = 0;
    for line in rest.split_inclusive('\n') {
        if line.trim_end_matches(['\r', '\n']) == "---" {
            return Some((&rest[..offset], &rest[offset + line.len()..]));
        }
        offset += line.len();
    }
    None
}

/// Parsuje cały plik obiektu.
pub fn parse(src: &str) -> Result<(Meta, String)> {
    let (yaml, body) = split(src).ok_or(Error::MissingFrontmatter)?;
    let meta: Meta = serde_yaml::from_str(yaml)?;
    Ok((meta, body.to_string()))
}

/// Składa plik z frontmattera i treści.
pub fn render(meta: &Meta, body: &str) -> Result<String> {
    let yaml = serde_yaml::to_string(meta)?;
    Ok(format!("---\n{yaml}---\n{body}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ObjectType;

    const TASK: &str = "---\nid: 01JDA00000000000000000T001\ntype: task\ntitle: Montaż turbo\nstatus: w-trakcie\nregion: silnik\ndue: 2026-12-15\ncustom_field: zostaje\n---\n\n## Plan\n- [ ] Zamontować turbo\n";

    #[test]
    fn parses_known_and_extra_fields() {
        let (meta, body) = parse(TASK).unwrap();
        assert_eq!(meta.object_type, ObjectType::Task);
        assert_eq!(meta.title, "Montaż turbo");
        assert_eq!(meta.status.as_deref(), Some("w-trakcie"));
        assert!(meta.extra.contains_key("due"));
        assert!(meta.extra.contains_key("custom_field"));
        assert!(body.starts_with("\n## Plan"));
    }

    #[test]
    fn roundtrip_keeps_data() {
        let (meta, body) = parse(TASK).unwrap();
        let out = render(&meta, &body).unwrap();
        let (meta2, body2) = parse(&out).unwrap();
        assert_eq!(meta, meta2);
        assert_eq!(body, body2);
    }

    #[test]
    fn crlf_is_supported() {
        let crlf = TASK.replace('\n', "\r\n");
        let (meta, _) = parse(&crlf).unwrap();
        assert_eq!(meta.title, "Montaż turbo");
    }

    #[test]
    fn missing_frontmatter_is_error() {
        assert!(matches!(parse("# Tylko tekst"), Err(Error::MissingFrontmatter)));
        assert!(matches!(parse("---\nid: x\n"), Err(Error::MissingFrontmatter)));
    }
}
