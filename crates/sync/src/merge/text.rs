//! Scalanie tekstu po liniach.

use similar::{capture_diff_slices, Algorithm, DiffOp};
use std::ops::Range;

/// Dłuższych plików nie porównujemy (czas rośnie z kwadratem liczby zmian).
const MAX_LINES: usize = 10_000;

/// Zmiana: fragment bazy zastąpiony fragmentem drugiej wersji.
struct Hunk {
    base: Range<usize>,
    side: Range<usize>,
}

/// Łączy zmiany obu stron. `None` = zmiany nachodzą na siebie albo się stykają.
///
/// Zmiany stykających się linii uznajemy za konflikt, bo często dotyczą tego
/// samego zdania lub listy. Identyczna zmiana po obu stronach wchodzi raz.
pub fn merge_lines(base: &str, local: &str, remote: &str) -> Option<String> {
    let lines = |s| str::split_inclusive(s, '\n').collect::<Vec<&str>>();
    let (b, l, r) = (lines(base), lines(local), lines(remote));
    if [&b, &l, &r].iter().any(|v| v.len() > MAX_LINES) {
        return None;
    }
    let (hl, hr) = (hunks(&b, &l), hunks(&b, &r));
    let (mut i, mut j) = (0, 0);
    let mut pos = 0;
    let mut out = String::with_capacity(local.len().max(remote.len()));

    while i < hl.len() || j < hr.len() {
        // Grupa: pierwsza zmiana i wszystkie, które się z nią stykają.
        let start = [hl.get(i), hr.get(j)].into_iter().flatten().map(|h| h.base.start).min()?;
        let (i0, j0) = (i, j);
        let mut end = start;
        loop {
            if let Some(h) = hl.get(i).filter(|h| h.base.start <= end) {
                end = end.max(h.base.end);
                i += 1;
            } else if let Some(h) = hr.get(j).filter(|h| h.base.start <= end) {
                end = end.max(h.base.end);
                j += 1;
            } else {
                break;
            }
        }
        out.extend(b[pos..start].iter().copied());
        let from_local = apply(&b, &l, start..end, &hl[i0..i]);
        let from_remote = apply(&b, &r, start..end, &hr[j0..j]);
        if j == j0 || from_local == from_remote {
            out.push_str(&from_local);
        } else if i == i0 {
            out.push_str(&from_remote);
        } else {
            return None;
        }
        pos = end;
    }
    out.extend(b[pos..].iter().copied());
    Some(out)
}

fn hunks(base: &[&str], side: &[&str]) -> Vec<Hunk> {
    let mut out: Vec<Hunk> = Vec::new();
    for op in capture_diff_slices(Algorithm::Myers, base, side) {
        if matches!(op, DiffOp::Equal { .. }) {
            continue;
        }
        let (base, side) = (op.old_range(), op.new_range());
        match out.last_mut() {
            Some(last) if last.base.end == base.start && last.side.end == side.start => {
                last.base.end = base.end;
                last.side.end = side.end;
            }
            _ => out.push(Hunk { base, side }),
        }
    }
    out
}

/// Fragment bazy `range` po zmianach jednej strony.
fn apply(base: &[&str], side: &[&str], range: Range<usize>, hunks: &[Hunk]) -> String {
    let mut out = String::new();
    let mut pos = range.start;
    for h in hunks {
        out.extend(base[pos..h.base.start].iter().copied());
        out.extend(side[h.side.clone()].iter().copied());
        pos = h.base.end;
    }
    out.extend(base[pos..range.end].iter().copied());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(b: &str, l: &str, r: &str) -> Option<String> {
        let out = merge_lines(b, l, r);
        assert_eq!(out, merge_lines(b, r, l), "wynik nie może zależeć od strony");
        out
    }

    #[test]
    fn merges_separate_changes() {
        assert_eq!(m("a\nb\nc\n", "A\nb\nc\n", "a\nb\nC\n").as_deref(), Some("A\nb\nC\n"));
        assert_eq!(m("a\nb\nc\n", "b\nc\n", "a\nb\nc\nd\n").as_deref(), Some("b\nc\nd\n"));
        assert_eq!(m("a\nb\nc\n", "a\nX\nc\n", "a\nX\nc\n").as_deref(), Some("a\nX\nc\n"));
        assert_eq!(m("", "", "x").as_deref(), Some("x"));
    }

    #[test]
    fn overlapping_and_touching_changes_conflict() {
        assert_eq!(m("a\nb\n", "a1\nb\n", "a2\nb\n"), None);
        // Sąsiednie linie.
        assert_eq!(m("a\nb\n", "A\nb\n", "a\nB\n"), None);
        // Usunięcie linii i jej zmiana.
        assert_eq!(m("a\nb\nc\n", "a\nc\n", "a\nB\nc\n"), None);
        // Różne dopiski w tym samym miejscu.
        assert_eq!(m("a\n", "a\nL\n", "a\nR\n"), None);
        // Brak końca linii też jest treścią.
        assert_eq!(m("a", "a\nL", "a\nR"), None);
    }

    /// Losowe zmiany: udane scalenie nie gubi ani jednej dodanej linii
    /// i nie przywraca żadnej usuniętej.
    #[test]
    fn random_merges_keep_every_change() {
        let mut seed = 0x2545_F491_4F6C_DD1Du64;
        let mut rnd = move |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % n as u64) as usize
        };
        let (mut merged, mut conflicts) = (0, 0);
        for round in 0..4000 {
            let base: Vec<String> = (0..rnd(14)).map(|i| format!("b{i}\n")).collect();
            let mut edit = |tag: &str| {
                let mut v = base.clone();
                for k in 0..=rnd(2) {
                    let at = rnd(v.len() + 1);
                    match rnd(3) {
                        0 => v.insert(at, format!("{tag}{round}-{k}\n")),
                        1 if at < v.len() => v[at] = format!("{tag}{round}-{k}\n"),
                        _ if at < v.len() => drop(v.remove(at)),
                        _ => {}
                    }
                }
                v
            };
            let (l, r) = (edit("l"), edit("r"));
            let Some(out) = m(&base.concat(), &l.concat(), &r.concat()) else {
                conflicts += 1;
                continue;
            };
            merged += 1;
            let out: Vec<&str> = out.split_inclusive('\n').collect();
            for line in base.iter().chain(&l).chain(&r) {
                let (in_b, in_l, in_r) = (base.contains(line), l.contains(line), r.contains(line));
                let expected = if in_b { in_l && in_r } else { true };
                let count = out.iter().filter(|o| *o == line).count();
                assert_eq!(count, usize::from(expected), "{line:?}: {base:?} {l:?} {r:?} -> {out:?}");
            }
        }
        assert!(merged > 500 && conflicts > 500, "{merged} / {conflicts}");
    }
}
