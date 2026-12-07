//! Magazyn: miejsca, w których leżą rzeczy (regały, półki, pudła).
//!
//! Miejsce to obiekt typu `storage` w `regions/<region>/storage/`. Ma krótki
//! kod pisany ręcznie na pudełku (pole `code`). Kod jest unikalny w całym
//! vaulcie, a jego alfabet pomija znaki łatwe do pomylenia (O/0, I/1, S/5,
//! B/8, Z/2, G/6, Q, V). Wyszukiwanie po kodzie toleruje pomyłki, bo kod
//! może przyjść z odręcznego zapisu albo z OCR zdjęcia pudełka.

use crate::error::{Error, Result};
use crate::model::{Object, ObjectRef, ObjectType};
use crate::vault::Vault;
use serde::Serialize;

/// Znaki dozwolone w kodzie, w kolejności używanej przy losowaniu.
pub const CODE_ALPHABET: &str = "ACDEFHJKLMNPRTUWXY3479";
/// Długość proponowanego kodu.
pub const CODE_LEN: usize = 3;
/// Najkrótszy i najdłuższy dozwolony kod.
pub const CODE_MIN: usize = 3;
pub const CODE_MAX: usize = 4;

/// Grupy znaków, które łatwo pomylić w piśmie odręcznym albo w OCR.
/// Zamiana znaków z jednej grupy kosztuje mniej niż zwykła pomyłka.
const LOOKALIKES: &[&str] = &[
    "DO0Q", "JIL1T7", "3B8", "7Z2", "UVWY", "9G6", "CG6", "A4", "MNHW", "KX", "EF", "PRF", "S5",
];
const LOOKALIKE_COST: f32 = 0.3;
/// Najdalsze dopasowanie, jakie jeszcze pokazujemy: jedna zwykła pomyłka
/// albo kilka pomyłek między podobnymi znakami.
const MAX_DISTANCE: f32 = 1.0;

/// Miejsce znalezione po kodzie.
#[derive(Debug, Clone, Serialize)]
pub struct CodeMatch {
    pub code: String,
    /// Kod pasuje dokładnie (po usunięciu spacji i myślników).
    pub exact: bool,
    /// Odległość od szukanego tekstu: 0 = to samo, 1 = jedna zwykła pomyłka.
    pub distance: f32,
    pub project: String,
    pub object: ObjectRef,
}

/// Tekst kodu bez spacji, myślników i kropek, wielkimi literami.
pub fn normalize_code(input: &str) -> String {
    input
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_uppercase)
        .collect()
}

/// Sprawdza kod wpisany przez użytkownika. Zwraca go w postaci do zapisu.
pub fn check_code(input: &str) -> Result<String> {
    let code = normalize_code(input);
    let len = code.chars().count();
    if !(CODE_MIN..=CODE_MAX).contains(&len) {
        return Err(Error::InvalidInput(format!("kod musi mieć od {CODE_MIN} do {CODE_MAX} znaków")));
    }
    if let Some(bad) = code.chars().find(|c| !CODE_ALPHABET.contains(*c)) {
        return Err(Error::InvalidInput(format!(
            "znak „{bad}” łatwo pomylić z innym; dozwolone znaki: {CODE_ALPHABET}"
        )));
    }
    Ok(code)
}

/// Kod miejsca z pola `code` (po normalizacji). `None`, gdy pola brak.
pub fn object_code(obj: &Object) -> Option<String> {
    let raw = match obj.meta.extra.get("code")? {
        serde_yaml::Value::String(s) => s.clone(),
        serde_yaml::Value::Number(n) => n.to_string(),
        _ => return None,
    };
    Some(normalize_code(&raw)).filter(|c| !c.is_empty())
}

fn similar(a: char, b: char) -> bool {
    LOOKALIKES.iter().any(|g| g.contains(a) && g.contains(b))
}

/// Odległość edycyjna, w której pomylenie podobnych znaków jest tańsze.
pub fn code_distance(query: &str, code: &str) -> f32 {
    let a: Vec<char> = query.chars().collect();
    let b: Vec<char> = code.chars().collect();
    let mut prev: Vec<f32> = (0..=b.len()).map(|j| j as f32).collect();
    for (i, &ca) in a.iter().enumerate() {
        let mut row = vec![(i + 1) as f32; b.len() + 1];
        for (j, &cb) in b.iter().enumerate() {
            let sub = if ca == cb {
                0.0
            } else if similar(ca, cb) {
                LOOKALIKE_COST
            } else {
                1.0
            };
            row[j + 1] = (prev[j] + sub).min(prev[j + 1] + 1.0).min(row[j] + 1.0);
        }
        prev = row;
    }
    prev[b.len()]
}

/// Fragmenty odczytanego tekstu, które mogą być kodem: całe linie, słowa
/// i sąsiednie słowa razem (gdy OCR rozdzieli „K7 M”). Tylko te o długości
/// bliskiej kodowi; dłuższe napisy na pudełku nic by nie dopasowały.
fn code_candidates(lines: &[String]) -> Vec<String> {
    let fits = |c: &String| (CODE_MIN - 1..=CODE_MAX + 1).contains(&c.chars().count());
    let mut out: Vec<String> = Vec::new();
    let mut push = |c: String| {
        if fits(&c) && !out.contains(&c) {
            out.push(c);
        }
    };
    for line in lines {
        push(normalize_code(line));
        let words: Vec<String> = line.split_whitespace().map(normalize_code).filter(|w| !w.is_empty()).collect();
        for (i, word) in words.iter().enumerate() {
            push(word.clone());
            let mut joined = word.clone();
            for next in &words[i + 1..] {
                joined.push_str(next);
                if joined.chars().count() > CODE_MAX + 1 {
                    break;
                }
                push(joined.clone());
            }
        }
    }
    out
}

/// Prosty generator liczb z losowej części ULID (bez dodatkowej zależności).
fn random_u64() -> u64 {
    (ulid::Ulid::new().random() & u64::MAX as u128) as u64
}

impl Vault {
    /// Wszystkie miejsca magazynu w vaulcie.
    pub fn storage_places(&self) -> Result<Vec<Object>> {
        Ok(self
            .scan()?
            .objects
            .into_iter()
            .filter(|o| o.meta.object_type == ObjectType::Storage)
            .collect())
    }

    /// Miejsca dopasowane do kodu, od najbliższego. Pusta lista, gdy nic nie
    /// jest dość blisko.
    pub fn find_code(&self, query: &str, limit: usize) -> Result<Vec<CodeMatch>> {
        let query = normalize_code(query);
        if query.chars().count() < 2 {
            return Ok(Vec::new());
        }
        self.match_codes(&[query], limit)
    }

    /// Miejsca, których kody widać w tekście odczytanym ze zdjęcia (OCR).
    /// Na pudełku obok kodu bywa inny napis, a OCR rozbija albo skleja znaki,
    /// więc sprawdzamy każdą linię, każde słowo i sąsiednie słowa razem.
    pub fn find_code_in_text(&self, lines: &[String], limit: usize) -> Result<Vec<CodeMatch>> {
        self.match_codes(&code_candidates(lines), limit)
    }

    /// Dla każdego miejsca najbliższy z kandydatów, od najbliższego miejsca.
    fn match_codes(&self, candidates: &[String], limit: usize) -> Result<Vec<CodeMatch>> {
        if candidates.is_empty() {
            return Ok(Vec::new());
        }
        let mut out: Vec<CodeMatch> = self
            .storage_places()?
            .into_iter()
            .filter_map(|obj| {
                let code = object_code(&obj)?;
                let (distance, exact) = candidates
                    .iter()
                    .map(|c| (code_distance(c, &code), *c == code))
                    .min_by(|a, b| a.0.total_cmp(&b.0))?;
                (distance <= MAX_DISTANCE).then(|| {
                    let r = obj.to_ref();
                    CodeMatch {
                        exact,
                        distance,
                        project: r.path.split('/').nth(1).unwrap_or_default().to_string(),
                        code,
                        object: r,
                    }
                })
            })
            .collect();
        out.sort_by(|a, b| a.distance.total_cmp(&b.distance).then_with(|| a.code.cmp(&b.code)));
        out.truncate(limit.max(1));
        Ok(out)
    }

    /// Kody zajęte w vaulcie (z wyjątkiem obiektu `except_id`).
    fn taken_codes(&self, except_id: Option<&str>) -> Result<Vec<String>> {
        Ok(self
            .storage_places()?
            .iter()
            .filter(|o| except_id != Some(o.meta.id.as_str()))
            .filter_map(object_code)
            .collect())
    }

    /// Sprawdza kod i to, czy nie ma go już inne miejsce w vaulcie.
    pub fn check_free_code(&self, input: &str, except_id: Option<&str>) -> Result<String> {
        let code = check_code(input)?;
        if self.taken_codes(except_id)?.contains(&code) {
            return Err(Error::InvalidInput(format!("kod {code} ma już inne miejsce w magazynie")));
        }
        Ok(code)
    }

    /// Losowy wolny kod. Unika też kodów bardzo podobnych do zajętych, żeby
    /// pomyłka przy odczycie nie wskazała innego pudełka.
    pub fn suggest_code(&self) -> Result<String> {
        let taken = self.taken_codes(None)?;
        let alphabet: Vec<char> = CODE_ALPHABET.chars().collect();
        let draw = |len: usize| -> String {
            let mut n = random_u64();
            (0..len)
                .map(|_| {
                    let c = alphabet[(n % alphabet.len() as u64) as usize];
                    n /= alphabet.len() as u64;
                    c
                })
                .collect()
        };
        for len in CODE_LEN..=CODE_MAX {
            for strict in [true, false] {
                for _ in 0..200 {
                    let code = draw(len);
                    let clash = |t: &String| if strict { code_distance(&code, t) <= MAX_DISTANCE } else { *t == code };
                    if !taken.iter().any(clash) {
                        return Ok(code);
                    }
                }
            }
        }
        Err(Error::InvalidInput("brak wolnych kodów".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ObjectPatch;
    use std::path::Path;

    fn example() -> Vault {
        Vault::open(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/vault")).unwrap()
    }

    #[test]
    fn alphabet_has_no_confusing_characters() {
        for c in "O0I1S5B8Z2G6QV".chars() {
            assert!(!CODE_ALPHABET.contains(c), "{c}");
        }
    }

    #[test]
    fn checks_and_normalizes_codes() {
        assert_eq!(check_code(" k7-m ").unwrap(), "K7M");
        assert_eq!(check_code("ACD3").unwrap(), "ACD3");
        assert!(check_code("K0M").is_err());
        assert!(check_code("KM").is_err());
        assert!(check_code("KMNPR").is_err());
    }

    #[test]
    fn lookalikes_are_cheaper_than_other_mistakes() {
        assert_eq!(code_distance("K7M", "K7M"), 0.0);
        assert!(code_distance("K1M", "K7M") < 1.0);
        assert!(code_distance("D0A", "D0D") <= 1.0);
        assert!(code_distance("0J3", "DJ3") < code_distance("XJ3", "DJ3"));
        assert_eq!(code_distance("K7", "K7M"), 1.0);
    }

    #[test]
    fn finds_codes_with_reading_mistakes() {
        let vault = example();
        let exact = vault.find_code("k7m", 5).unwrap();
        assert!(exact[0].exact && exact[0].code == "K7M", "{exact:?}");
        assert_eq!(exact[0].project, "e36");
        // OCR odczytało 7 jako 1, a cyfrę 0 zamiast litery D.
        assert_eq!(vault.find_code("K1M", 5).unwrap()[0].code, "K7M");
        assert_eq!(vault.find_code("R0-3", 5).unwrap()[0].code, "RD3");
        assert!(vault.find_code("XXXX", 5).unwrap().is_empty());
        assert!(vault.find_code("K", 5).unwrap().is_empty());
    }

    #[test]
    fn finds_codes_in_scanned_text() {
        let vault = example();
        let lines = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        // Kod obok innego napisu, rozbity spacją i z pomyłką OCR.
        let found = vault.find_code_in_text(&lines(&["Śruby M8 ocynk", "K1 M"]), 5).unwrap();
        assert_eq!(found[0].code, "K7M", "{found:?}");
        assert!(!found[0].exact);
        let found = vault.find_code_in_text(&lines(&["rd3"]), 5).unwrap();
        assert!(found[0].exact && found[0].code == "RD3", "{found:?}");
        assert!(vault.find_code_in_text(&lines(&["Pudełko na drobiazgi"]), 5).unwrap().is_empty());
        assert!(vault.find_code_in_text(&[], 5).unwrap().is_empty());
    }

    #[test]
    fn candidates_are_lines_words_and_joined_words() {
        let c = code_candidates(&["K7 M".to_string(), "uszczelki do drzwi".to_string()]);
        assert!(c.contains(&"K7M".to_string()) && c.contains(&"K7".to_string()));
        assert!(c.contains(&"DO".to_string()));
        assert!(!c.iter().any(|w| w.contains("USZCZELKI")));
    }

    #[test]
    fn codes_are_unique_in_the_vault() {
        let dir = std::env::temp_dir().join(format!("tw-storage-{}", crate::new_id()));
        let vault = Vault::init(&dir).unwrap();
        vault.create_project("Auto").unwrap();
        vault.create_region("auto", "Silnik").unwrap();
        let mut fields = std::collections::BTreeMap::new();
        fields.insert("code".to_string(), serde_yaml::Value::String("k7m".into()));
        let new = || ObjectPatch { title: Some("Pudło".into()), fields: fields.clone(), ..Default::default() };
        let first = vault.create_with("auto", Some("silnik"), ObjectType::Storage, None, new()).unwrap();
        assert_eq!(object_code(&first).as_deref(), Some("K7M"));
        assert_eq!(first.meta.extra["code"], serde_yaml::Value::String("K7M".into()));
        assert!(vault.create_with("auto", Some("silnik"), ObjectType::Storage, None, new()).is_err());
        // Zapis tego samego kodu w tym samym miejscu jest w porządku.
        let rel = first.path.to_string_lossy().into_owned();
        vault.update_object(&rel, ObjectPatch { fields: fields.clone(), ..Default::default() }).unwrap();
        let mut bad = fields.clone();
        bad.insert("code".to_string(), serde_yaml::Value::String("K0M".into()));
        assert!(vault.update_object(&rel, ObjectPatch { fields: bad, ..Default::default() }).is_err());

        let code = vault.suggest_code().unwrap();
        assert!(check_code(&code).is_ok() && code != "K7M");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn main_photo_goes_to_trash_with_the_place() {
        let dir = std::env::temp_dir().join(format!("tw-storage-{}", crate::new_id()));
        let vault = Vault::init(&dir).unwrap();
        vault.create_project("Auto").unwrap();
        vault.create_region("auto", "Silnik").unwrap();
        let photo = vault.save_attachment("auto", "silnik", "pudlo.jpg", b"jpg").unwrap();
        let kept = vault.save_attachment("auto", "silnik", "regal.jpg", b"jpg").unwrap();
        let place = |title: &str, path: &str| {
            let mut fields = std::collections::BTreeMap::new();
            fields.insert("photo".to_string(), serde_yaml::Value::String(format!("[[{path}]]")));
            let new = ObjectPatch { title: Some(title.into()), fields, ..Default::default() };
            vault.create_with("auto", Some("silnik"), ObjectType::Storage, None, new).unwrap()
        };
        let box_ = place("Pudło", &photo);
        place("Regał", &kept);
        let shelf2 = place("Półka", &kept);
        vault.delete_with_attachments(&box_.path.to_string_lossy(), "").unwrap();
        assert!(!dir.join(&photo).exists(), "zdjęcie tylko tego miejsca trafia do kosza");
        vault.delete_with_attachments(&shelf2.path.to_string_lossy(), "").unwrap();
        assert!(dir.join(&kept).exists(), "zdjęcie używane przez inne miejsce zostaje");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
