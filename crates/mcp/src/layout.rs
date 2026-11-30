//! Rozmieszczanie nowych elementów tablicy. Istniejące zostają na miejscu.

/// Odstępy w poziomie są większe, bo mieszczą strzałki z podpisami.
pub const GAP_X: f64 = 100.0;
pub const GAP_Y: f64 = 40.0;
/// Margines wewnątrz grupy.
pub const PAD: f64 = 40.0;
/// Najmniejszy odstęp od innych elementów.
const MARGIN: f64 = 20.0;
/// Tyle najbliższych elementów sprawdzamy, szukając wolnego miejsca.
const NEAREST: usize = 40;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    pub fn right(&self) -> f64 {
        self.x + self.w
    }

    pub fn bottom(&self) -> f64 {
        self.y + self.h
    }

    pub fn contains(&self, o: &Rect) -> bool {
        o.x >= self.x && o.y >= self.y && o.right() <= self.right() && o.bottom() <= self.bottom()
    }

    pub fn overlaps(&self, o: &Rect) -> bool {
        self.x < o.right() && o.x < self.right() && self.y < o.bottom() && o.y < self.bottom()
    }

    fn grown(&self, by: f64) -> Rect {
        Rect { x: self.x - by, y: self.y - by, w: self.w + 2.0 * by, h: self.h + 2.0 * by }
    }

    fn distance(&self, o: &Rect) -> f64 {
        let dx = (self.x + self.w / 2.0) - (o.x + o.w / 2.0);
        let dy = (self.y + self.h / 2.0) - (o.y + o.h / 2.0);
        dx.abs() + dy.abs()
    }
}

/// Układa elementy o podanych wymiarach. Połączone idą w kolumnach zgodnie
/// ze strzałkami, a pozostałe tworzą siatkę pod nimi. Zwraca położenia
/// względem (0, 0) i wymiary całości.
pub fn arrange(sizes: &[(f64, f64)], edges: &[(usize, usize)]) -> (Vec<(f64, f64)>, (f64, f64)) {
    let mut pos = vec![(0.0, 0.0); sizes.len()];
    let connected = |i: usize| edges.iter().any(|&(a, b)| a == i || b == i);
    let (linked, single): (Vec<usize>, Vec<usize>) = (0..sizes.len()).partition(|&i| connected(i));
    let (mut width, mut height) = (0.0_f64, 0.0_f64);

    let layer = layers(&linked, edges, sizes.len());
    let columns: Vec<Vec<usize>> = (0..=layer.iter().copied().max().unwrap_or(0))
        .map(|l| linked.iter().copied().filter(|&i| layer[i] == l).collect())
        .filter(|column: &Vec<usize>| !column.is_empty())
        .collect();
    let tall = |column: &[usize]| column.iter().map(|&i| sizes[i].1 + GAP_Y).sum::<f64>() - GAP_Y;
    let tallest = columns.iter().map(|c| tall(c)).fold(0.0, f64::max);
    for column in &columns {
        let x = if width > 0.0 { width + GAP_X } else { 0.0 };
        let mut y = ((tallest - tall(column)) / 2.0).round();
        for &i in column {
            pos[i] = (x, y);
            y += sizes[i].1 + GAP_Y;
            width = width.max(x + sizes[i].0);
        }
    }
    height = height.max(tallest);

    let per_row = (single.len() as f64).sqrt().ceil().clamp(1.0, 5.0) as usize;
    let column_width = single.iter().map(|&i| sizes[i].0).fold(0.0, f64::max);
    for row in single.chunks(per_row) {
        let y = if height > 0.0 { height + GAP_Y } else { 0.0 };
        for (n, &i) in row.iter().enumerate() {
            pos[i] = (n as f64 * (column_width + GAP_Y), y);
            width = width.max(pos[i].0 + sizes[i].0);
            height = height.max(y + sizes[i].1);
        }
    }
    (pos, (width, height))
}

/// Numer kolumny każdego elementu. Pętlę przerywamy na jej pierwszym elemencie.
fn layers(items: &[usize], edges: &[(usize, usize)], len: usize) -> Vec<usize> {
    let mut layer = vec![0; len];
    let mut left: Vec<usize> = items.to_vec();
    while !left.is_empty() {
        let blocked = |i: usize| edges.iter().any(|&(a, b)| b == i && a != i && left.contains(&a));
        let next = left.iter().position(|&i| !blocked(i)).unwrap_or(0);
        let done = left.remove(next);
        for &(_, b) in edges.iter().filter(|&&(a, _)| a == done) {
            if left.contains(&b) {
                layer[b] = layer[b].max(layer[done] + 1);
            }
        }
    }
    layer
}

/// Szuka wolnego miejsca jak najbliżej `anchor`, najchętniej po prawej lub niżej.
/// W grupie (`inside`) zwraca `None`, gdy brakuje w niej miejsca.
pub fn place(size: (f64, f64), taken: &[Rect], inside: Option<Rect>, anchor: Rect) -> Option<(f64, f64)> {
    let (w, h) = size;
    let gap_x = if inside.is_some() { MARGIN } else { GAP_X };
    let gap_y = if inside.is_some() { MARGIN } else { GAP_Y };
    let mut near: Vec<&Rect> = taken.iter().collect();
    near.sort_by(|a, b| a.distance(&anchor).total_cmp(&b.distance(&anchor)));
    near.truncate(NEAREST);
    near.push(&anchor);

    let (mut xs, mut ys) = (Vec::new(), Vec::new());
    for r in near {
        xs.extend([r.right() + gap_x, r.x, r.x - w - gap_x]);
        ys.extend([r.y, r.bottom() + gap_y, r.y - h - gap_y]);
    }
    let mut best: Option<(f64, (f64, f64))> = None;
    for &x in &xs {
        for &y in &ys {
            let spot = Rect { x, y, w, h };
            let back = if x < anchor.x || y < anchor.y { 200.0 } else { 0.0 };
            let cost = spot.distance(&anchor) + back;
            if best.is_some_and(|(c, _)| c <= cost)
                || inside.is_some_and(|r| !r.contains(&spot))
                || taken.iter().any(|r| r.overlaps(&spot.grown(MARGIN)))
            {
                continue;
            }
            best = Some((cost, (x, y)));
        }
    }
    match best {
        Some((_, spot)) => Some(spot),
        None if inside.is_some() => None,
        // Na prawo od wszystkiego zawsze jest wolne miejsce.
        None => Some((taken.iter().map(Rect::right).fold(anchor.right(), f64::max) + GAP_X, anchor.y)),
    }
}

/// Przybliżona wysokość karty, na której zmieści się cały tekst.
pub fn text_height(text: &str, width: f64) -> f64 {
    let per_line = ((width - 26.0) / 8.0).max(4.0);
    let lines = text.split('\n').map(|line| {
        let heading = line.starts_with('#');
        let chars = line.chars().count() as f64 * if heading { 1.2 } else { 1.0 };
        (chars / per_line).ceil().max(1.0) * if heading { 22.0 } else { 20.0 }
    });
    (lines.sum::<f64>() + 22.0).ceil()
}

#[cfg(test)]
mod tests {
    use super::*;

    const CARD: (f64, f64) = (260.0, 80.0);

    fn rects(pos: &[(f64, f64)]) -> Vec<Rect> {
        pos.iter().map(|&(x, y)| Rect { x, y, w: CARD.0, h: CARD.1 }).collect()
    }

    fn no_overlaps(rects: &[Rect]) -> bool {
        rects.iter().enumerate().all(|(i, a)| rects[i + 1..].iter().all(|b| !a.overlaps(b)))
    }

    #[test]
    fn arrows_go_right_and_nothing_overlaps() {
        let (pos, size) = arrange(&[CARD; 7], &[(0, 1), (0, 2), (1, 3), (2, 3)]);
        assert!(pos[0].0 < pos[1].0 && pos[1].0 == pos[2].0 && pos[2].0 < pos[3].0);
        assert!(pos[4..].iter().all(|p| p.1 > pos[1].1 && p.1 > pos[2].1));
        let all = rects(&pos);
        assert!(no_overlaps(&all));
        assert!(all.iter().all(|r| Rect { x: 0.0, y: 0.0, w: size.0, h: size.1 }.contains(r)));
    }

    #[test]
    fn loops_and_empty_boards_are_fine() {
        let (pos, _) = arrange(&[CARD; 3], &[(0, 1), (1, 2), (2, 0), (1, 1)]);
        assert!(pos[0].0 < pos[1].0 && pos[1].0 < pos[2].0);
        assert_eq!(arrange(&[], &[]), (vec![], (0.0, 0.0)));
    }

    #[test]
    fn finds_free_space_near_the_anchor() {
        let anchor = Rect { x: 0.0, y: 0.0, w: 260.0, h: 80.0 };
        let mut taken = vec![anchor];
        for _ in 0..60 {
            let (x, y) = place(CARD, &taken, None, anchor).unwrap();
            taken.push(Rect { x, y, w: CARD.0, h: CARD.1 });
        }
        assert!(no_overlaps(&taken));
        assert!(taken.iter().all(|r| r.distance(&anchor) < 3000.0));

        let group = Rect { x: 0.0, y: 0.0, w: 320.0, h: 200.0 };
        let corner = Rect { w: 0.0, h: 0.0, ..group };
        let first = place((280.0, 80.0), &[], Some(group), corner).unwrap();
        let first = Rect { x: first.0, y: first.1, w: 280.0, h: 80.0 };
        assert!(group.contains(&first));
        assert!(place((280.0, 180.0), &[first], Some(group), corner).is_none());
    }
}
