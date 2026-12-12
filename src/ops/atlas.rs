//! Atlas tools: rectangle packing (MaxRects, best short side fit), snapping and collision.

use crate::doc::IRect;

/// Packs `sizes` into a `bin_w` x `bin_h` area around the `fixed` rectangles (locked layers,
/// which stay where they are). Returns the top-left position of each item (same order as
/// `sizes`), or `None` if they do not fit.
pub fn pack(sizes: &[(u32, u32)], bin_w: u32, bin_h: u32, padding: u32, fixed: &[IRect]) -> Option<Vec<(i32, i32)>> {
    let mut order: Vec<usize> = (0..sizes.len()).collect();
    // Big items first gives much tighter results.
    order.sort_by_key(|&i| std::cmp::Reverse((sizes[i].0.max(sizes[i].1), sizes[i].0 * sizes[i].1)));

    // Padding is added to the right/bottom of every item; the bin grows by the same amount so
    // items can touch the far edges.
    let mut free = vec![IRect::new(0, 0, (bin_w + padding) as i32, (bin_h + padding) as i32)];
    for f in fixed {
        split_free(&mut free, &IRect::new(f.x, f.y, f.w + padding as i32, f.h + padding as i32));
    }
    let mut out = vec![(0, 0); sizes.len()];
    for i in order {
        let w = (sizes[i].0 + padding) as i32;
        let h = (sizes[i].1 + padding) as i32;
        let mut best: Option<(i32, i32, IRect)> = None;
        for f in &free {
            if f.w >= w && f.h >= h {
                let short = (f.w - w).min(f.h - h);
                let long = (f.w - w).max(f.h - h);
                if best.is_none_or(|(s, l, _)| (short, long) < (s, l)) {
                    best = Some((short, long, *f));
                }
            }
        }
        let (_, _, f) = best?;
        let placed = IRect::new(f.x, f.y, w, h);
        out[i] = (f.x, f.y);
        split_free(&mut free, &placed);
    }
    Some(out)
}

fn split_free(free: &mut Vec<IRect>, used: &IRect) {
    let mut next = Vec::with_capacity(free.len() + 4);
    for f in free.drain(..) {
        if !f.intersects(used) {
            next.push(f);
            continue;
        }
        if used.x > f.x {
            next.push(IRect::new(f.x, f.y, used.x - f.x, f.h));
        }
        if used.right() < f.right() {
            next.push(IRect::new(used.right(), f.y, f.right() - used.right(), f.h));
        }
        if used.y > f.y {
            next.push(IRect::new(f.x, f.y, f.w, used.y - f.y));
        }
        if used.bottom() < f.bottom() {
            next.push(IRect::new(f.x, used.bottom(), f.w, f.bottom() - used.bottom()));
        }
    }
    // Drop rectangles fully contained in another one.
    let contains = |a: &IRect, b: &IRect| a.x <= b.x && a.y <= b.y && a.right() >= b.right() && a.bottom() >= b.bottom();
    let mut keep = vec![true; next.len()];
    for i in 0..next.len() {
        for j in 0..next.len() {
            if i != j && keep[j] && contains(&next[j], &next[i]) && (next[i] != next[j] || i > j) {
                keep[i] = false;
                break;
            }
        }
    }
    *free = next.into_iter().zip(keep).filter_map(|(r, k)| k.then_some(r)).collect();
}

/// Packs into the smallest bin that fits, starting from `min_w` x `min_h`.
/// Returns (width, height, positions).
pub fn pack_auto(sizes: &[(u32, u32)], padding: u32, min_w: u32, min_h: u32, power_of_two: bool, fixed: &[IRect]) -> (u32, u32, Vec<(i32, i32)>) {
    let round = |v: u32| if power_of_two { v.max(1).next_power_of_two() } else { v.max(1) };
    let area: u64 = sizes.iter().map(|&(w, h)| (w + padding) as u64 * (h + padding) as u64).sum();
    let max_w = sizes.iter().map(|s| s.0).max().unwrap_or(1);
    let max_h = sizes.iter().map(|s| s.1).max().unwrap_or(1);
    let side = (area as f64).sqrt().ceil() as u32;
    let mut w = round(min_w.max(max_w).max(side.min(max_w.max(side))));
    let mut h = round(min_h.max(max_h));
    for step in 0..64 {
        if let Some(pos) = pack(sizes, w, h, padding, fixed) {
            return (w, h, pos);
        }
        // Grow the smaller side so the atlas stays close to square.
        let grow = |v: u32| if power_of_two { v * 2 } else { v + (v / 8).max(16) };
        if h < w || (h == w && step % 2 == 1) {
            h = grow(h);
        } else {
            w = grow(w);
        }
    }
    // Fallback: a single row (below the fixed ones).
    let y0 = fixed.iter().map(|f| f.bottom() + padding as i32).max().unwrap_or(0).max(0);
    let mut x = 0;
    let pos = sizes.iter().map(|s| { let p = (x, y0); x += (s.0 + padding) as i32; p }).collect();
    let right = fixed.iter().map(|f| f.right()).max().unwrap_or(0).max(x) as u32;
    (right, max_h + y0 as u32, pos)
}

/// A snap guide line to show while dragging.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Guide {
    /// Vertical line at x = `pos`, otherwise horizontal at y = `pos`.
    pub vertical: bool,
    pub pos: i32,
    /// Extent along the line.
    pub from: i32,
    pub to: i32,
}

/// Snaps a moving rectangle to nearby edges of other rectangles and of the canvas.
/// Returns the adjusted top-left position.
pub fn snap(moving: IRect, targets: &[IRect], threshold: i32) -> (i32, i32) {
    let mut best_x: Option<(i32, i32)> = None; // (distance, new x)
    let mut best_y: Option<(i32, i32)> = None;
    let consider = |best: &mut Option<(i32, i32)>, cur: i32, target: i32, new_pos: i32| {
        let d = (cur - target).abs();
        if d <= threshold && best.is_none_or(|(bd, _)| d < bd) {
            *best = Some((d, new_pos));
        }
    };
    for t in targets {
        for e in [t.x, t.right()] {
            consider(&mut best_x, moving.x, e, e);
            consider(&mut best_x, moving.right(), e, e - moving.w);
        }
        for e in [t.y, t.bottom()] {
            consider(&mut best_y, moving.y, e, e);
            consider(&mut best_y, moving.bottom(), e, e - moving.h);
        }
    }
    (best_x.map_or(moving.x, |b| b.1), best_y.map_or(moving.y, |b| b.1))
}

/// Lines where `r`'s edges line up exactly with edges of `targets` (what the snap glued to).
pub fn aligned_edges(r: IRect, targets: &[IRect]) -> Vec<Guide> {
    let mut out = Vec::new();
    for t in targets {
        for e in [t.x, t.right()] {
            if r.x == e || r.right() == e {
                out.push(Guide { vertical: true, pos: e, from: r.y.min(t.y), to: r.bottom().max(t.bottom()) });
            }
        }
        for e in [t.y, t.bottom()] {
            if r.y == e || r.bottom() == e {
                out.push(Guide { vertical: false, pos: e, from: r.x.min(t.x), to: r.right().max(t.right()) });
            }
        }
    }
    out.dedup();
    out
}

/// Keeps `desired` from overlapping `others`. When it would overlap, the rectangle slides along
/// the obstacle or stops touching it; if nothing works it stays at `prev`.
/// Also returns the indices of the rectangles that blocked the move.
pub fn resolve_overlap(prev: IRect, desired: IRect, others: &[IRect]) -> (IRect, Vec<usize>) {
    let free = |r: &IRect| !others.iter().any(|o| o.intersects(r));
    if free(&desired) {
        return (desired, Vec::new());
    }
    let blockers: Vec<usize> = (0..others.len()).filter(|&i| others[i].intersects(&desired)).collect();
    let mut candidates = vec![
        IRect { x: prev.x, ..desired },
        IRect { y: prev.y, ..desired },
    ];
    for o in blockers.iter().map(|&i| &others[i]) {
        candidates.push(IRect { x: o.x - desired.w, ..desired });
        candidates.push(IRect { x: o.right(), ..desired });
        candidates.push(IRect { y: o.y - desired.h, ..desired });
        candidates.push(IRect { y: o.bottom(), ..desired });
    }
    let dist = |r: &IRect| (r.x - desired.x).pow(2) + (r.y - desired.y).pow(2);
    let r = candidates.into_iter().filter(free).min_by_key(dist).unwrap_or(prev);
    (r, blockers)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packs_without_overlap() {
        let sizes = [(64, 64), (32, 64), (64, 32), (32, 32), (16, 16), (100, 20)];
        let (w, h, pos) = pack_auto(&sizes, 2, 0, 0, true, &[]);
        let rects: Vec<IRect> = sizes.iter().zip(&pos).map(|(s, p)| IRect::new(p.0, p.1, s.0 as i32, s.1 as i32)).collect();
        for (i, a) in rects.iter().enumerate() {
            assert!(a.x >= 0 && a.y >= 0 && a.right() <= w as i32 && a.bottom() <= h as i32, "{a:?} outside {w}x{h}");
            for b in &rects[i + 1..] {
                assert!(!a.intersects(b), "{a:?} overlaps {b:?}");
            }
        }
        assert!(w.is_power_of_two() && h.is_power_of_two());
    }

    #[test]
    fn snaps_to_neighbour_edge() {
        let other = IRect::new(0, 0, 100, 100);
        let moving = IRect::new(104, 3, 50, 50);
        assert_eq!(snap(moving, &[other], 8), (100, 0));
    }

    #[test]
    fn collision_stops_at_contact() {
        let wall = IRect::new(100, 0, 50, 50);
        let prev = IRect::new(0, 0, 50, 50);
        let desired = IRect::new(70, 0, 50, 50);
        let (r, blockers) = resolve_overlap(prev, desired, &[wall]);
        assert_eq!((r.x, r.y), (50, 0));
        assert_eq!(blockers, vec![0]);
        assert!(aligned_edges(r, &[wall]).iter().any(|g| g.vertical && g.pos == 100));
    }

    #[test]
    fn packing_keeps_clear_of_fixed_rects() {
        let fixed = [IRect::new(0, 0, 64, 64)];
        let sizes = [(32, 32), (32, 32), (64, 32)];
        let pos = pack(&sizes, 128, 128, 0, &fixed).unwrap();
        for (p, s) in pos.iter().zip(sizes) {
            let r = IRect::new(p.0, p.1, s.0 as i32, s.1 as i32);
            assert!(!r.intersects(&fixed[0]), "{r:?}");
        }
    }
}