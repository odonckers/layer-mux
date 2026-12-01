//! Edge markers as persistent sprites that travel along the window border.
//!
//! Each frame produces a set of marker targets. Sprites are matched to them,
//! first by the pane they lead, then by nearest position, and ease toward
//! their match along the border, wrapping around corners. A sprite with no
//! match slides into a nearby marker and fades, so markers merge, split and
//! move between layers instead of popping in and out.

use crate::scene::{Rect, Vec2, ease};

/// Markers travel and fade at this rate (1/s).
const MARKER_EASE: f32 = 12.0;
/// A new marker splits out of an existing one this close along the border,
/// and a retiring one merges into a marker this close. Farther, they fade in
/// or out in place.
const MERGE_REACH: f32 = 160.0;

/// The marker rectangle's border, measured clockwise from its top-left corner.
pub struct Border {
    min: Vec2,
    w: f32,
    h: f32,
}

impl Border {
    pub fn new(view: Rect) -> Self {
        Self {
            min: view.min,
            w: view.max.x - view.min.x,
            h: view.max.y - view.min.y,
        }
    }

    fn len(&self) -> f32 {
        2.0 * (self.w + self.h)
    }

    /// The border point at distance `s`.
    pub fn point(&self, s: f32) -> Vec2 {
        let (w, h) = (self.w, self.h);
        let s = s.rem_euclid(self.len());
        let offset = if s < w {
            Vec2::new(s, 0.0)
        } else if s < w + h {
            Vec2::new(w, s - w)
        } else if s < 2.0 * w + h {
            Vec2::new(w - (s - w - h), h)
        } else {
            Vec2::new(0.0, h - (s - 2.0 * w - h))
        };
        self.min + offset
    }

    /// Distance along the border to the point nearest `p`.
    pub fn param(&self, p: Vec2) -> f32 {
        let (w, h) = (self.w, self.h);
        let d = p - self.min;
        let edges = [
            (d.y.abs(), d.x.clamp(0.0, w)),
            ((d.x - w).abs(), w + d.y.clamp(0.0, h)),
            ((d.y - h).abs(), w + h + (w - d.x).clamp(0.0, w)),
            (d.x.abs(), 2.0 * w + h + (h - d.y).clamp(0.0, h)),
        ];
        edges
            .into_iter()
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map_or(0.0, |e| e.1)
    }

    /// Signed shortest distance along the border from `a` to `b`.
    fn delta(&self, a: f32, b: f32) -> f32 {
        let len = self.len();
        let d = (b - a).rem_euclid(len);
        if d > len / 2.0 { d - len } else { d }
    }

    /// The straight pieces of the border span `center ± half`, split at corners.
    pub fn pieces(&self, center: f32, half: f32) -> Vec<(Vec2, Vec2)> {
        let (w, h, len) = (self.w, self.h, self.len());
        let a = (center - half).rem_euclid(len);
        let b = a + 2.0 * half;
        let corners = [0.0, w, w + h, 2.0 * w + h]
            .into_iter()
            .flat_map(|c| [c, c + len]);
        let mut cuts: Vec<f32> = corners.filter(|&c| c > a && c < b).collect();
        cuts.sort_by(f32::total_cmp);
        let mut pieces = Vec::new();
        let mut from = a;
        for cut in cuts.into_iter().chain([b]) {
            // Map the piece's middle onto an edge, then its ends onto that same edge.
            let edge_point = |s: f32| self.point(s.min(cut - 1e-3).max(from + 1e-3));
            pieces.push((edge_point(from), edge_point(cut)));
            from = cut;
        }
        pieces
    }
}

/// Where one marker should be this frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Target {
    /// The pane whose marker this is; clicking flies there.
    pub lead: usize,
    /// Center, as distance along the border.
    pub s: f32,
    /// Half the length along the border; 0 for a corner dot.
    pub half: f32,
    pub thick: f32,
    pub alpha: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Sprite {
    /// The pane of the target it is following; `None` while retiring.
    pub lead: Option<usize>,
    pub s: f32,
    pub half: f32,
    pub thick: f32,
    pub alpha: f32,
}

#[derive(Default)]
pub struct Sprites {
    pub list: Vec<Sprite>,
}

impl Sprites {
    /// Match sprites to this frame's targets and ease them along. Returns
    /// whether any sprite is still moving.
    pub fn update(&mut self, targets: &[Target], border: &Border, dt: f32) -> bool {
        let mut goal: Vec<Option<usize>> = vec![None; self.list.len()];
        let mut taken = vec![false; targets.len()];

        // A sprite keeps following its pane while that pane still has a marker.
        for (i, sprite) in self.list.iter().enumerate() {
            let found = targets.iter().position(|t| Some(t.lead) == sprite.lead);
            if let Some(t) = found.filter(|&t| !taken[t]) {
                goal[i] = Some(t);
                taken[t] = true;
            }
        }

        // Leftover sprites move to the nearest leftover targets: this is how
        // markers travel to the next layer's markers.
        let mut pairs: Vec<(f32, usize, usize)> = Vec::new();
        for (i, sprite) in self
            .list
            .iter()
            .enumerate()
            .filter(|(i, _)| goal[*i].is_none())
        {
            for (t, target) in targets.iter().enumerate().filter(|(t, _)| !taken[*t]) {
                pairs.push((border.delta(sprite.s, target.s).abs(), i, t));
            }
        }
        pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (_, i, t) in pairs {
            if goal[i].is_none() && !taken[t] {
                goal[i] = Some(t);
                taken[t] = true;
            }
        }

        // Targets still without a sprite split out of a nearby sprite, or fade in.
        for (t, target) in targets.iter().enumerate().filter(|(t, _)| !taken[*t]) {
            let near = self
                .list
                .iter()
                .map(|s| (border.delta(s.s, target.s).abs(), *s))
                .filter(|(d, _)| *d <= MERGE_REACH)
                .min_by(|a, b| a.0.total_cmp(&b.0));
            let sprite = match near {
                Some((_, from)) => Sprite { lead: None, ..from },
                None => Sprite {
                    lead: None,
                    alpha: 0.0,
                    ..sprite_at(target)
                },
            };
            self.list.push(sprite);
            goal.push(Some(t));
        }

        let mut moving = false;
        for (sprite, goal) in self.list.iter_mut().zip(&goal) {
            let (to, alpha) = match goal {
                Some(t) => {
                    sprite.lead = Some(targets[*t].lead);
                    (Some(targets[*t]), targets[*t].alpha)
                }
                None => {
                    // Retire: merge into the nearest marker if one is close.
                    sprite.lead = None;
                    let near = targets
                        .iter()
                        .map(|t| (border.delta(sprite.s, t.s).abs(), *t))
                        .filter(|(d, _)| *d <= MERGE_REACH)
                        .min_by(|a, b| a.0.total_cmp(&b.0))
                        .map(|(_, t)| t);
                    (near, 0.0)
                }
            };
            if let Some(to) = to {
                let mut off = border.delta(to.s, sprite.s);
                moving |= ease(&mut off, 0.0, dt, MARKER_EASE);
                sprite.s = to.s + off;
                moving |= ease(&mut sprite.half, to.half, dt, MARKER_EASE);
                moving |= ease(&mut sprite.thick, to.thick, dt, MARKER_EASE);
            }
            moving |= ease(&mut sprite.alpha, alpha, dt, MARKER_EASE);
        }
        self.list.retain(|s| s.lead.is_some() || s.alpha > 0.01);
        moving
    }
}

fn sprite_at(t: &Target) -> Sprite {
    Sprite {
        lead: Some(t.lead),
        s: t.s,
        half: t.half,
        thick: t.thick,
        alpha: t.alpha,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn border() -> Border {
        Border::new(Rect {
            min: Vec2::new(0.0, 0.0),
            max: Vec2::new(100.0, 50.0),
        })
    }

    fn target(lead: usize, s: f32) -> Target {
        Target {
            lead,
            s,
            half: 5.0,
            thick: 3.0,
            alpha: 1.0,
        }
    }

    fn settle(sprites: &mut Sprites, targets: &[Target]) {
        for _ in 0..600 {
            sprites.update(targets, &border(), 1.0 / 120.0);
        }
    }

    #[test]
    fn border_points_and_params_round_trip_around_every_edge() {
        let b = border();
        for s in [0.0, 30.0, 100.0, 120.0, 170.0, 220.0, 299.0] {
            assert!((b.param(b.point(s)) - s).abs() < 1e-3, "s = {s}");
        }
        assert_eq!(b.point(120.0), Vec2::new(100.0, 20.0));
    }

    #[test]
    fn a_span_across_a_corner_splits_into_two_pieces() {
        let pieces = border().pieces(100.0, 10.0);
        assert_eq!(pieces.len(), 2);
        let (first, second) = (pieces[0], pieces[1]);
        assert!((first.0 - Vec2::new(90.0, 0.0)).x.abs() < 0.01);
        assert!((second.1 - Vec2::new(100.0, 10.0)).y.abs() < 0.01);
    }

    #[test]
    fn switching_layers_moves_markers_instead_of_replacing_them() {
        let mut sprites = Sprites::default();
        settle(&mut sprites, &[target(1, 20.0)]);
        // The next layer's only marker belongs to another pane, around a corner.
        sprites.update(&[target(9, 130.0)], &border(), 1.0 / 120.0);
        assert_eq!(sprites.list.len(), 1, "the same sprite travels");
        let first = sprites.list[0];
        assert!(
            first.alpha > 0.9 && first.s > 20.0 && first.s < 40.0,
            "it starts from where it was"
        );
        settle(&mut sprites, &[target(9, 130.0)]);
        assert_eq!((sprites.list[0].lead, sprites.list[0].s), (Some(9), 130.0));
    }

    #[test]
    fn merging_markers_slide_together_and_the_extra_one_fades() {
        let mut sprites = Sprites::default();
        settle(&mut sprites, &[target(1, 20.0), target(2, 40.0)]);
        sprites.update(&[target(1, 25.0)], &border(), 1.0 / 120.0);
        assert_eq!(sprites.list.len(), 2, "the merging marker is still visible");
        settle(&mut sprites, &[target(1, 25.0)]);
        assert_eq!(sprites.list.len(), 1);
        assert_eq!(sprites.list[0].lead, Some(1));
    }

    #[test]
    fn a_split_slides_out_of_the_marker_it_leaves() {
        let mut sprites = Sprites::default();
        settle(&mut sprites, &[target(1, 20.0)]);
        sprites.update(&[target(1, 20.0), target(2, 60.0)], &border(), 1.0 / 120.0);
        let new = sprites.list.iter().find(|s| s.lead == Some(2)).unwrap();
        assert!(
            new.s < 30.0 && new.alpha > 0.9,
            "starts at the marker it split from"
        );
    }

    #[test]
    fn a_marker_with_no_neighbor_fades_in_where_it_is() {
        let mut sprites = Sprites::default();
        sprites.update(&[target(1, 20.0)], &border(), 1.0 / 120.0);
        let s = sprites.list[0];
        assert_eq!(s.s, 20.0);
        assert!(s.alpha < 0.2);
    }
}
