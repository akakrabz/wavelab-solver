//! Places for texts in a drawing where they cover nothing.

use egui::{pos2, vec2, Align2, Pos2, Rect, Vec2};

/// Texts and marks that later texts keep clear of.
#[derive(Clone, Debug, Default)]
pub struct Labels {
    taken: Vec<Rect>,
    dots: Vec<(Pos2, f32)>,
    lines: Vec<Vec<Pos2>>,
}

/// So many of the places tried first are near the mark.
const NEAR: usize = 16;

/// Room for the patch behind a text.
const PATCH: Vec2 = vec2(3.0, 1.0);

impl Labels {
    /// Nothing may cover this.
    pub fn keep(&mut self, r: Rect) {
        self.taken.push(r);
    }

    /// A round mark.
    pub fn keep_dot(&mut self, at: Pos2, radius: f32) {
        self.dots.push((at, radius));
    }

    /// A curve that texts should not cover if they need not.
    pub fn avoid(&mut self, line: Vec<Pos2>) {
        self.lines.push(line);
    }

    /// The first of `tries` that is free, moved inside `area` if it sticks out.
    ///
    /// None if every one covers a text or a mark.
    pub fn place(
        &mut self,
        area: Rect,
        size: Vec2,
        tries: impl IntoIterator<Item = (Pos2, Align2)>,
    ) -> Option<Rect> {
        let inside = |r: Rect| {
            let room = area.shrink2(PATCH);
            let low = (room.min - r.min).max(Vec2::ZERO);
            let high = (r.max - room.max).max(Vec2::ZERO);
            // the start of a text that is too long stays in sight
            r.translate(low - high * vec2(f32::from(low.x == 0.0), f32::from(low.y == 0.0)))
        };
        let rects = tries
            .into_iter()
            .map(|(at, a)| inside(a.anchor_size(at, size)));
        let (mut near, mut free) = (Vec::new(), Vec::new());
        for (i, r) in rects.enumerate().filter(|(_, r)| !self.covers(*r)) {
            if i < NEAR { &mut near } else { &mut free }.push(r);
        }
        // better over a curve than far from what it names
        let clear = near.iter().find(|r| !self.crosses(r.expand2(PATCH)));
        let r = *clear.or(near.first()).or(free.first())?;
        self.keep(r.expand2(PATCH));
        Some(r)
    }

    /// Would a text there cover another or a mark?
    pub fn covers(&self, r: Rect) -> bool {
        let r = r.expand2(PATCH);
        let hit = |d: &(Pos2, f32)| r.distance_to_pos(d.0) < d.1;
        self.taken.iter().any(|t| overlap(*t, r)) || self.dots.iter().any(hit)
    }

    fn crosses(&self, r: Rect) -> bool {
        self.lines.iter().any(|line| {
            let near = |w: &[Pos2]| Rect::from_two_pos(w[0], w[1]).intersects(r);
            line.windows(2).any(near)
        })
    }
}

/// Touching is no overlap.
fn overlap(a: Rect, b: Rect) -> bool {
    a.min.x < b.max.x && b.min.x < a.max.x && a.min.y < b.max.y && b.min.y < a.max.y
}

/// Places round a mark, near ones first: above, below, beside, then the corners.
pub fn around(at: Pos2, gap: f32) -> impl Iterator<Item = (Pos2, Align2)> {
    (1..=5).flat_map(move |n| {
        let d = gap * n as f32;
        [
            (pos2(at.x, at.y - d), Align2::CENTER_BOTTOM),
            (pos2(at.x, at.y + d), Align2::CENTER_TOP),
            (pos2(at.x + d, at.y), Align2::LEFT_CENTER),
            (pos2(at.x - d, at.y), Align2::RIGHT_CENTER),
            (pos2(at.x + d, at.y - d), Align2::LEFT_BOTTOM),
            (pos2(at.x - d, at.y - d), Align2::RIGHT_BOTTOM),
            (pos2(at.x + d, at.y + d), Align2::LEFT_TOP),
            (pos2(at.x - d, at.y + d), Align2::RIGHT_TOP),
        ]
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_keep_clear_of_each_other() {
        let area = Rect::from_min_size(Pos2::ZERO, vec2(300.0, 200.0));
        let mut l = Labels::default();
        let at = pos2(150.0, 100.0);
        l.keep_dot(at, 5.0);
        let size = vec2(80.0, 26.0);
        let mut all = Vec::new();
        while let Some(r) = l.place(area, size, around(at, 9.0)) {
            assert!(area.contains_rect(r), "{r:?}");
            assert!(!overlap(r, Rect::from_center_size(at, Vec2::splat(10.0))));
            all.push(r);
        }
        assert!((3..12).contains(&all.len()), "{all:?}");
        for (i, a) in all.iter().enumerate() {
            assert!(all[..i].iter().all(|b| !overlap(*a, *b)));
        }
        // the first try is taken as it is
        assert_eq!(all[0].center_bottom(), pos2(150.0, 91.0));
    }

    #[test]
    fn a_text_at_the_edge_moves_in_but_not_over_its_mark() {
        let area = Rect::from_min_size(Pos2::ZERO, vec2(300.0, 200.0));
        let mut l = Labels::default();
        let at = pos2(290.0, 8.0);
        l.keep_dot(at, 5.0);
        let r = l.place(area, vec2(80.0, 14.0), around(at, 6.0)).unwrap();
        assert!(area.contains_rect(r) && !r.contains(at) && r.top() > 13.0);
        // curves only where there is a choice
        let mut l = Labels::default();
        l.avoid(vec![pos2(0.0, 90.0), pos2(300.0, 90.0)]);
        let r = l.place(area, vec2(40.0, 14.0), around(pos2(150.0, 98.0), 4.0));
        assert!(r.unwrap().top() > 91.0);
        for y in 0..20 {
            l.avoid(vec![
                pos2(0.0, 10.0 * y as f32),
                pos2(300.0, 10.0 * y as f32),
            ]);
        }
        assert!(l
            .place(area, vec2(40.0, 14.0), around(pos2(150.0, 50.0), 4.0))
            .is_some());
    }
}
