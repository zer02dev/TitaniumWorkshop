//! Scalanie tablic JSON Canvas: karty i strzałki osobno, według `id`.

use super::{interleave, three_way, Result};
use serde::Serialize;
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};

/// Elementy listy `nodes` albo `edges` w kolejności z pliku.
struct Items<'a> {
    order: Vec<&'a str>,
    by_id: BTreeMap<&'a str, &'a Value>,
}

pub(super) fn merge(base: &str, local: &str, remote: &str) -> Result<String> {
    let (b, l, r) = (parse(base)?, parse(local)?, parse(remote)?);

    let nodes = merge_items(&items(&b, "nodes")?, &items(&l, "nodes")?, &items(&r, "nodes")?)?;
    let edges = merge_items(&items(&b, "edges")?, &items(&l, "edges")?, &items(&r, "edges")?)?;

    let ids: BTreeSet<&str> = nodes.iter().filter_map(id).collect();
    for edge in &edges {
        for end in ["fromNode", "toNode"] {
            if !edge.get(end).and_then(Value::as_str).is_some_and(|n| ids.contains(n)) {
                return Err("strzałka prowadzi do usuniętej karty".into());
            }
        }
    }

    let keys = |m: &Map<String, Value>| m.keys().cloned().collect::<Vec<_>>();
    let (bk, lk, rk) = (keys(&b), keys(&l), keys(&r));
    let mut values: BTreeMap<&str, Value> = BTreeMap::new();
    for key in bk.iter().chain(&lk).chain(&rk) {
        match key.as_str() {
            "nodes" => drop(values.insert("nodes", Value::Array(nodes.clone()))),
            "edges" => drop(values.insert("edges", Value::Array(edges.clone()))),
            k => {
                let one = three_way(b.get(k), l.get(k), r.get(k))
                    .map_err(|()| format!("pole `{k}` tablicy zmieniono na różne wartości"))?;
                if let Some(v) = one {
                    values.insert(k, v.clone());
                }
            }
        }
    }
    let refs = |v: &[String]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let (rk, lk) = (refs(&rk), refs(&lk));
    let order = interleave(
        &rk.iter().map(String::as_str).collect::<Vec<_>>(),
        &lk.iter().map(String::as_str).collect::<Vec<_>>(),
        |k| values.contains_key(k),
    );
    let mut out = Map::new();
    for key in order {
        if let Some(v) = values.remove(key.as_str()) {
            out.insert(key, v);
        }
    }
    // `nodes` i `edges` mogły zniknąć po jednej stronie razem z pustą listą.
    for (key, v) in values {
        out.insert(key.to_string(), v);
    }
    render(&Value::Object(out))
}

fn parse(src: &str) -> Result<Map<String, Value>> {
    match serde_json::from_str(src) {
        Ok(Value::Object(map)) => Ok(map),
        _ => Err("jedna z wersji nie jest poprawną tablicą".into()),
    }
}

fn id(item: &Value) -> Option<&str> {
    item.get("id")?.as_str()
}

fn items<'a>(doc: &'a Map<String, Value>, key: &str) -> Result<Items<'a>> {
    let mut out = Items { order: Vec::new(), by_id: BTreeMap::new() };
    let list = match doc.get(key) {
        None => return Ok(out),
        Some(Value::Array(list)) => list,
        Some(_) => return Err(format!("pole `{key}` tablicy nie jest listą")),
    };
    for item in list {
        let id = id(item).ok_or("element tablicy nie ma `id`")?;
        if out.by_id.insert(id, item).is_some() {
            return Err("na tablicy powtarza się `id`".into());
        }
        out.order.push(id);
    }
    Ok(out)
}

fn merge_items(b: &Items, l: &Items, r: &Items) -> Result<Vec<Value>> {
    let mut picked: BTreeMap<&str, &Value> = BTreeMap::new();
    for id in b.order.iter().chain(&l.order).chain(&r.order) {
        let get = |i: &Items<'_>| i.by_id.get(id).map(|v| (*v).clone());
        three_way(get(b), get(l), get(r))
            .map_err(|()| "ten sam element tablicy zmieniono na dwa sposoby".to_string())?;
        // Reguła wybiera wartość jednej ze stron: bierzemy ją bez kopiowania.
        let (bv, lv, rv) = (b.by_id.get(id), l.by_id.get(id), r.by_id.get(id));
        if let Ok(Some(v)) = three_way(bv, lv, rv) {
            picked.insert(id, v);
        }
    }

    // Kolejność to warstwy na tablicy. Porównujemy ją dla wspólnych elementów.
    let common = |i: &Items| -> Vec<String> {
        i.order
            .iter()
            .filter(|id| [b, l, r].iter().all(|x| x.by_id.contains_key(**id)))
            .map(|id| id.to_string())
            .collect()
    };
    let (cb, cl, cr) = (common(b), common(l), common(r));
    let (primary, secondary) = if cl == cr || cl == cb {
        (r, l)
    } else if cr == cb {
        (l, r)
    } else {
        return Err("kolejność elementów tablicy zmieniono na dwa sposoby".into());
    };
    Ok(interleave(&primary.order, &secondary.order, |id| picked.contains_key(id))
        .iter()
        .map(|id| picked[id.as_str()].clone())
        .collect())
}

/// Zapis jak w aplikacji i w Obsidianie: wcięcia tabulatorem.
fn render(value: &Value) -> Result<String> {
    let mut out = Vec::new();
    let format = serde_json::ser::PrettyFormatter::with_indent(b"\t");
    value
        .serialize(&mut serde_json::Serializer::with_formatter(&mut out, format))
        .map_err(|e| e.to_string())?;
    out.push(b'\n');
    String::from_utf8(out).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn node(id: &str, x: i32) -> Value {
        json!({"type": "text", "id": id, "x": x, "custom": 1.5})
    }

    fn edge(id: &str, from: &str, to: &str) -> Value {
        json!({"id": id, "fromNode": from, "toNode": to})
    }

    fn doc(nodes: Vec<Value>, edges: Vec<Value>) -> String {
        json!({"nodes": nodes, "edges": edges}).to_string()
    }

    fn both(b: &str, l: &str, r: &str) -> Result<Value> {
        let out = merge(b, l, r);
        assert_eq!(out.is_ok(), merge(b, r, l).is_ok());
        out.map(|s| serde_json::from_str(&s).unwrap())
    }

    fn ids(v: &Value) -> Vec<&str> {
        v["nodes"].as_array().unwrap().iter().filter_map(id).collect()
    }

    #[test]
    fn different_cards_merge() {
        let b = doc(vec![node("a", 0), node("b", 0)], vec![edge("e", "a", "b")]);
        let l = doc(vec![node("a", 5), node("b", 0), node("l", 0)], vec![edge("e", "a", "b")]);
        let r = doc(vec![node("r", 0), node("a", 0), node("b", 7)], vec![edge("e", "a", "b"), edge("f", "r", "b")]);
        let out = both(&b, &l, &r).unwrap();
        assert_eq!(ids(&out), ["r", "a", "b", "l"]);
        assert_eq!(out["nodes"][1], node("a", 5));
        assert_eq!(out["nodes"][2], node("b", 7));
        assert_eq!(out["edges"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn conflicting_changes() {
        let b = doc(vec![node("a", 0), node("b", 0)], vec![]);
        let moved = |x| doc(vec![node("a", x), node("b", 0)], vec![]);
        assert!(both(&b, &moved(1), &moved(2)).is_err());
        // Usunięcie karty i jej przesunięcie.
        assert!(both(&b, &doc(vec![node("b", 0)], vec![]), &moved(1)).is_err());
        // Usunięcie karty i nowa strzałka do niej.
        let with_edge = doc(vec![node("a", 0), node("b", 0)], vec![edge("e", "a", "b")]);
        assert!(both(&b, &doc(vec![node("b", 0)], vec![]), &with_edge).unwrap_err().contains("strzałka"));
        // Powtórzone id, brak id, zły JSON.
        for bad in [doc(vec![node("a", 0), node("a", 1)], vec![]), r#"{"nodes":[{}]}"#.into(), "[]".into(), "{".into()] {
            assert!(both(&b, &bad, &moved(1)).is_err(), "{bad}");
        }
    }

    #[test]
    fn layer_order_changes_are_kept() {
        let of = |ids: &[&str]| doc(ids.iter().map(|i| node(i, 0)).collect(), vec![]);
        let b = of(&["a", "b", "c"]);
        let out = both(&b, &of(&["c", "a", "b"]), &of(&["a", "b", "c", "d"])).unwrap();
        assert_eq!(ids(&out), ["c", "d", "a", "b"]);
        assert!(both(&b, &of(&["c", "a", "b"]), &of(&["b", "a", "c"])).is_err());
    }

    #[test]
    fn unknown_fields_and_key_order_stay() {
        let b = r#"{"edges":[],"nodes":[],"meta":1}"#;
        let l = r#"{"edges":[],"nodes":[],"meta":2}"#;
        let r = r#"{"zoom":3,"edges":[],"nodes":[{"z":1,"id":"a","b":2}],"meta":1}"#;
        let out = merge(b, l, r).unwrap();
        let at = |s: &str| out.find(s).unwrap_or_else(|| panic!("{s}: {out}"));
        assert!(at("\"zoom\": 3") < at("\"edges\"") && at("\"edges\"") < at("\"nodes\""));
        assert!(at("\"z\": 1") < at("\"id\": \"a\"") && at("\"id\"") < at("\"b\": 2"));
        assert!(out.contains("\"meta\": 2") && out.ends_with("}\n") && out.contains("\n\t\"edges\""));
        assert!(merge(b, l, &r.replace("\"meta\":1", "\"meta\":9")).is_err());
    }
}
