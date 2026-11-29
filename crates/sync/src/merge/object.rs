//! Scalanie obiektów: pola frontmattera osobno, treść po liniach.
//!
//! Pola przenosimy jako oryginalny tekst, żeby nie zgubić komentarzy
//! i formatowania. Na końcu sprawdzamy, czy po ponownym wczytaniu wynik
//! ma dokładnie oczekiwane wartości.

use super::{interleave, merge_lines, three_way, Result};
use serde_yaml::{Mapping, Value};
use std::collections::BTreeMap;
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;
use titanium_core::frontmatter;

const UNREADABLE: &str = "nie można bezpiecznie odczytać pól (YAML) w jednej z wersji";

pub(super) fn has_frontmatter(src: &str) -> bool {
    let src = src.strip_prefix('\u{feff}').unwrap_or(src);
    src.starts_with("---\n") || src.starts_with("---\r\n")
}

/// Pole z pliku: wartość i dokładny tekst, razem z komentarzami.
#[derive(Debug, PartialEq)]
struct Field<'a> {
    raw: &'a str,
    value: Value,
}

struct Doc<'a> {
    /// Linia `---` z oryginalnym końcem linii.
    fence: &'a str,
    /// Komentarze przed pierwszym polem.
    head: &'a str,
    order: Vec<&'a str>,
    fields: BTreeMap<&'a str, Field<'a>>,
    body: &'a str,
}

pub(super) fn merge(base: &str, local: &str, remote: &str) -> Result<String> {
    let b = read(base).ok_or(UNREADABLE)?;
    let l = read(local).ok_or(UNREADABLE)?;
    let r = read(remote).ok_or(UNREADABLE)?;

    for key in ["id", "type"] {
        let value = |d: &Doc| d.fields.get(key).map(|f| f.value.clone());
        if value(&b) != value(&l) || value(&b) != value(&r) {
            return Err(format!("wersje mają różne pole `{key}`"));
        }
    }
    let fence = three_way(b.fence, l.fence, r.fence).map_err(|()| "różne końce linii")?;
    let head = three_way(b.head, l.head, r.head).map_err(|()| "zmieniono te same komentarze nad polami")?;

    let mut picked: BTreeMap<&str, &Field> = BTreeMap::new();
    for key in b.order.iter().chain(&l.order).chain(&r.order) {
        if !picked.contains_key(key) {
            if let Some(f) = pick(key, b.fields.get(key), l.fields.get(key), r.fields.get(key))? {
                picked.insert(key, f);
            }
        }
    }
    let body = merge_lines(b.body, l.body, r.body).ok_or("w treści zmieniono te same albo sąsiednie linie")?;

    let mut out = format!("{fence}{head}");
    let mut expected = Mapping::new();
    for key in interleave(&r.order, &l.order, |k| picked.contains_key(k)) {
        let field = picked[key.as_str()];
        out.push_str(field.raw);
        expected.insert(Value::String(key), field.value.clone());
    }
    out.push_str(fence);
    out.push_str(&body);

    // Ostatnie zabezpieczenie: wynik czyta się tak samo, jak został złożony.
    let reread = read(&out).ok_or(UNREADABLE)?;
    let same = reread.body == body
        && reread.fields.len() == expected.len()
        && reread.fields.iter().all(|(k, f)| expected.get(*k) == Some(&f.value));
    if same {
        Ok(out)
    } else {
        Err("połączone pola nie dałyby poprawnego pliku".into())
    }
}

/// Wybiera wersję pola. `Ok(None)` = pole usunięte.
fn pick<'a, 'b>(
    key: &str,
    b: Option<&'b Field<'a>>,
    l: Option<&'b Field<'a>>,
    r: Option<&'b Field<'a>>,
) -> Result<Option<&'b Field<'a>>> {
    if let Ok(one) = three_way(b, l, r) {
        return Ok(one);
    }
    if key == "updated" {
        return Ok(later(l, r));
    }
    // Obie strony zmieniły tekst. Może jedna zmieniła tylko zapis (np. cudzysłowy)?
    let value = |f: Option<&'b Field<'a>>| f.map(|f| &f.value);
    let (chosen, other) = if value(l) == value(r) || value(l) == value(b) {
        (r, l)
    } else if value(r) == value(b) {
        (l, r)
    } else {
        return Err(format!("pole `{key}` zmieniono na różne wartości"));
    };
    // Nowy komentarz z drugiej strony nie może zniknąć.
    let notes = |f: Option<&'b Field<'a>>| f.map_or(Vec::new(), |f| comments(f.raw));
    let (known, kept) = (notes(b), notes(chosen));
    if notes(other).iter().any(|c| !known.contains(c) && !kept.contains(c)) {
        return Err(format!("przy polu `{key}` zmieniono wartość i komentarz"));
    }
    Ok(chosen)
}

/// Późniejsza poprawna data `updated`. To pole nigdy nie powoduje konfliktu.
fn later<'a, 'b>(l: Option<&'b Field<'a>>, r: Option<&'b Field<'a>>) -> Option<&'b Field<'a>> {
    let time = |f: Option<&Field>| OffsetDateTime::parse(f?.value.as_str()?, &Rfc3339).ok();
    if time(l) > time(r) {
        l
    } else {
        r.or(l)
    }
}

/// Komentarze w tekście pola. `#` w zwykłej wartości też tu trafi: wtedy
/// najwyżej zgłosimy zbędny konflikt, ale niczego nie zgubimy.
fn comments(raw: &str) -> Vec<&str> {
    raw.lines()
        .filter_map(|line| {
            let at = line.char_indices().find(|&(i, c)| {
                c == '#' && (i == 0 || line[..i].ends_with([' ', '\t']))
            })?;
            Some(line[at.0..].trim_end())
        })
        .collect()
}

/// Dzieli plik na pola. `None`, gdy nie ma pewności, że podział jest dokładny.
fn read(src: &str) -> Option<Doc<'_>> {
    if src.starts_with('\u{feff}') {
        return None;
    }
    // Obiekt musi się wczytywać także w aplikacji.
    frontmatter::parse(src).ok()?;
    let (yaml, body) = frontmatter::split(src)?;
    let fence = &src[..src.find('\n')? + 1];
    let close = &src[fence.len() + yaml.len()..src.len() - body.len()];
    if close != fence {
        return None;
    }

    let mut starts = Vec::new();
    let mut offset = 0;
    for line in yaml.split_inclusive('\n') {
        // Wcięcia, listy, komentarze i puste linie należą do pola wyżej.
        if !line.starts_with([' ', '\t', '#', '-', '\r', '\n']) {
            starts.push(offset);
        }
        offset += line.len();
    }
    let head = &yaml[..starts.first().copied()?];
    if head.lines().any(|l| !l.trim().is_empty() && !l.starts_with('#')) {
        return None;
    }

    let whole: Mapping = serde_yaml::from_str(yaml).ok()?;
    let mut order = Vec::new();
    let mut fields = BTreeMap::new();
    for (i, &start) in starts.iter().enumerate() {
        let raw = &yaml[start..starts.get(i + 1).copied().unwrap_or(yaml.len())];
        // Każdy fragment osobno musi być jednym polem o tej samej wartości co
        // w całości (odrzuca to np. kotwice i nietypowe zapisy).
        let one: Mapping = serde_yaml::from_str(raw).ok()?;
        let (key, value) = one.into_iter().next().filter(|_| raw.ends_with('\n'))?;
        if serde_yaml::from_str::<Mapping>(raw).ok()?.len() != 1 || whole.get(&key) != Some(&value) {
            return None;
        }
        let name = key.as_str()?;
        // Klucz jako fragment pliku; klucze w cudzysłowach zostawiamy do ręcznego wyboru.
        let name = raw.get(..name.len()).filter(|n| *n == name)?;
        order.push(name);
        if fields.insert(name, Field { raw, value }).is_some() {
            return None;
        }
    }
    (fields.len() == whole.len()).then_some(Doc { fence, head, order, fields, body })
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: &str = "---\nid: X1\ntype: task\ntitle: Turbo\nstatus: w-trakcie\ndue: 2026-12-01\nsteps:\n- title: A\n- title: B\nupdated: 2026-11-01T10:00:00Z\n---\n\n- [ ] jeden\n\nNotatka\n";

    fn edit(pairs: &[(&str, &str)]) -> String {
        pairs.iter().fold(BASE.to_string(), |s, (a, b)| {
            assert!(s.contains(a), "{a}");
            s.replace(a, b)
        })
    }

    fn both(l: &str, r: &str) -> Result<String> {
        let out = merge(BASE, l, r);
        assert_eq!(out.is_ok(), merge(BASE, r, l).is_ok());
        out
    }

    #[test]
    fn merges_neighbouring_fields_and_body() {
        let l = edit(&[("status: w-trakcie", "status: zrobione"), ("- [ ] jeden", "- [x] jeden")]);
        let r = edit(&[("due: 2026-12-01", "due: 2027-01-01"), ("Notatka", "Nowa notatka")]);
        let want = edit(&[
            ("status: w-trakcie", "status: zrobione"),
            ("- [ ] jeden", "- [x] jeden"),
            ("due: 2026-12-01", "due: 2027-01-01"),
            ("Notatka", "Nowa notatka"),
        ]);
        assert_eq!(both(&l, &r).unwrap(), want);
    }

    #[test]
    fn added_and_removed_fields() {
        let l = edit(&[("due: 2026-12-01\n", ""), ("title: Turbo\n", "title: Turbo\nprice: 5\n")]);
        let r = edit(&[("status: w-trakcie\n", "status: w-trakcie\nshop: ABC\n")]);
        let want = edit(&[
            ("due: 2026-12-01\n", ""),
            ("title: Turbo\n", "title: Turbo\nprice: 5\n"),
            ("status: w-trakcie\n", "status: w-trakcie\nshop: ABC\n"),
        ]);
        assert_eq!(both(&l, &r).unwrap(), want);
        // Usunięcie pola i jego zmiana.
        let r = edit(&[("due: 2026-12-01", "due: 2027-01-01")]);
        assert!(both(&l, &r).unwrap_err().contains("due"));
    }

    #[test]
    fn different_changes_conflict_as_a_whole() {
        let l = edit(&[("title: Turbo", "title: L"), ("Notatka", "Inna")]);
        assert!(both(&l, &edit(&[("title: Turbo", "title: R")])).unwrap_err().contains("title"));
        // Listy są jedną wartością.
        let l = edit(&[("- title: A", "- title: A1")]);
        assert!(both(&l, &edit(&[("- title: B", "- title: B1")])).unwrap_err().contains("steps"));
        let l = edit(&[("Notatka", "L")]);
        assert!(both(&l, &edit(&[("Notatka", "R")])).unwrap_err().contains("treści"));
        // id i type nie mogą się różnić, nawet gdy zmieniła je jedna strona.
        let l = edit(&[("id: X1", "id: X2")]);
        assert!(both(&l, &edit(&[("title: Turbo", "title: R")])).unwrap_err().contains("id"));
        let l = edit(&[("type: task", "type: note")]);
        assert!(both(&l, &edit(&[("title: Turbo", "title: R")])).is_err());
    }

    #[test]
    fn updated_takes_the_later_time() {
        let up = |v: &str, extra: (&str, &str)| edit(&[("2026-11-01T10:00:00Z", v), extra]);
        let (t, n) = (("title: Turbo", "title: L"), ("Notatka", "R"));
        // 12:30+02:00 to 10:30Z, czyli wcześniej niż 11:00Z, choć tekst jest „większy”.
        let out = both(&up("2026-11-02T12:30:00+02:00", t), &up("2026-11-02T11:00:00Z", n)).unwrap();
        assert!(out.contains("updated: 2026-11-02T11:00:00Z") && out.contains("title: L"));
        let out = both(&up("2026-11-02T09:00:00Z", t), &up("wczoraj", n)).unwrap();
        assert!(out.contains("updated: 2026-11-02T09:00:00Z"));
        assert!(both(&up("wczoraj", t), &up("dzisiaj", n)).is_ok());
    }

    #[test]
    fn formatting_and_comments_survive() {
        // Lewa strona tylko zapisała pole inaczej, prawa zmieniła wartość.
        let l = edit(&[("title: Turbo", "title: \"Turbo\""), ("Notatka", "L")]);
        let r = edit(&[("title: Turbo", "title: Turbo 2 # pilne")]);
        assert!(both(&l, &r).unwrap().contains("title: Turbo 2 # pilne\n"));
        // Nowy komentarz po jednej i nowa wartość po drugiej stronie: konflikt.
        let l = edit(&[("title: Turbo", "title: Turbo # ważne")]);
        assert!(both(&l, &edit(&[("title: Turbo", "title: Inne")])).unwrap_err().contains("komentarz"));
        // Komentarz przy innym polu przechodzi bez zmian.
        let l = edit(&[("due: 2026-12-01\n", "due: 2026-12-01\n# do ustalenia\n")]);
        let r = edit(&[("title: Turbo", "title: Inne")]);
        assert!(both(&l, &r).unwrap().contains("# do ustalenia\n"));
    }

    #[test]
    fn unsafe_yaml_is_a_conflict() {
        let r = edit(&[("title: Turbo", "title: R")]);
        for bad in [
            edit(&[("title: Turbo", "title: [")]),
            edit(&[("title: Turbo", "title: A\ntitle: B")]),
            edit(&[("title: Turbo", "title: &t Turbo\nalias: *t")]),
            edit(&[("title: Turbo", "\"title\": Turbo")]),
            edit(&[("---\n\n", "\n\n")]),
            BASE.replace("id: X1\n", ""),
            format!("\u{feff}{BASE}"),
            "Sam tekst\n".to_string(),
        ] {
            assert!(both(&bad, &r).is_err(), "{bad}");
        }
        // Wielowierszowe wartości z pustą linią w środku są w porządku.
        let l = edit(&[("due: 2026-12-01\n", "due: 2026-12-01\ndesc: |\n  a: 1\n\n  # nie komentarz\n")]);
        assert!(both(&l, &r).unwrap().contains("desc: |\n  a: 1\n\n  # nie komentarz\n"));
    }

    #[test]
    fn crlf_files_merge_when_consistent() {
        let crlf = |s: &str| s.replace('\n', "\r\n");
        let l = crlf(&edit(&[("title: Turbo", "title: L")]));
        let r = crlf(&edit(&[("Notatka", "R")]));
        let want = crlf(&edit(&[("title: Turbo", "title: L"), ("Notatka", "R")]));
        assert_eq!(merge(&crlf(BASE), &l, &r).unwrap(), want);
    }
}
