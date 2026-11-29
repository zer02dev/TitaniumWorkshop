//! Scalanie `vault.toml`: każde pole osobno, `id` i `schema` są niezmienne.

use super::{merge_lines, three_way, Result};
use toml::Table;

pub(super) fn merge(base: &str, local: &str, remote: &str) -> Result<String> {
    let parse = |s: &str| s.parse::<Table>().map_err(|_| "jedna z wersji ustawień jest uszkodzona".to_string());
    let (b, l, r) = (parse(base)?, parse(local)?, parse(remote)?);

    for key in ["id", "schema"] {
        if b.get(key).is_none() || b.get(key) != l.get(key) || b.get(key) != r.get(key) {
            return Err(format!("wersje ustawień mają różne pole `{key}`"));
        }
    }
    let mut expected = Table::new();
    for key in b.keys().chain(l.keys()).chain(r.keys()) {
        let one = three_way(b.get(key), l.get(key), r.get(key))
            .map_err(|()| format!("ustawienie `{key}` zmieniono na różne wartości"))?;
        if let Some(value) = one {
            expected.insert(key.clone(), value.clone());
        }
    }

    // Najpierw po liniach: zostają komentarze i formatowanie.
    if let Some(text) = merge_lines(base, local, remote) {
        if text.parse::<Table>().is_ok_and(|t| t == expected) {
            return Ok(text);
        }
    }
    if local.contains('#') || remote.contains('#') {
        return Err("ustawień z komentarzami nie da się połączyć automatycznie".into());
    }
    let text = toml::to_string(&expected).map_err(|e| e.to_string())?;
    match text.parse::<Table>() {
        Ok(t) if t == expected => Ok(text),
        _ => Err("połączone ustawienia nie dałyby poprawnego pliku".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: &str = "id = \"V\"\nschema = 1\ncurrency = \"PLN\"\nhidden_modules = []\n";

    #[test]
    fn neighbouring_settings_merge() {
        let l = BASE.replace("PLN", "EUR");
        let r = BASE.replace("[]", "[\"canvas\"]") + "future = true\n";
        let out: Table = merge(BASE, &l, &r).unwrap().parse().unwrap();
        assert_eq!(out["currency"].as_str(), Some("EUR"));
        assert_eq!(out["hidden_modules"].as_array().map(Vec::len), Some(1));
        assert_eq!(out["future"].as_bool(), Some(true));
        assert!(merge(BASE, &l, &BASE.replace("PLN", "USD")).is_err());
    }

    #[test]
    fn identity_and_comments_are_protected() {
        let l = BASE.replace("PLN", "EUR");
        for bad in [BASE.replace("\"V\"", "\"W\""), BASE.replace("schema = 1", "schema = 2"), "x = [".into(), String::new()] {
            assert!(merge(BASE, &l, &bad).is_err() && merge(BASE, &bad, &l).is_err(), "{bad}");
        }
        // Komentarz daleko od drugiej zmiany zostaje, a blisko jest konfliktem.
        let far = format!("# mój vault\n{BASE}");
        let out = merge(BASE, &far, &BASE.replace("[]", "[\"spec\"]")).unwrap();
        assert!(out.starts_with("# mój vault\n") && out.contains("spec"));
        let near = BASE.replace("hidden_modules", "# moduły\nhidden_modules");
        assert!(merge(BASE, &near, &l).is_err());
    }
}
