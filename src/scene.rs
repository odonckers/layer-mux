//! The canvas model: panes living on discrete depth layers, viewed by a camera
//! that pans freely in x/y and snaps between layers in z.
//!
//! Everything here is plain math with no GPUI types, so an agent (or a test)
//! can drive the scene without a window.

pub const LAYER_COUNT: usize = 5;
/// World height of a pane's title bar, the strip that moves the pane. A taller
/// bar is an easier grab; the body below stays free for selecting text.
pub const TITLE_BAR: f32 = 26.0;
/// Smallest a pane can be resized to, in world units.
pub const MIN_PANE: Vec2 = Vec2::new(180.0, 100.0);
/// Size of a pane spawned from the toolbar, in world units.
pub const NEW_PANE: Vec2 = Vec2::new(420.0, 240.0);
/// Screen px either side of a pane border that grabs it for resizing. Wider
/// feels forgiving; narrower lets the title bar's corners stay grabbable.
const RESIZE_GRIP: f32 = 6.0;
/// Screen px along each edge from a corner that grabs the corner.
const CORNER_GRIP: f32 = 14.0;
/// World-space distance between two adjacent layers.
const LAYER_GAP: f32 = 700.0;
/// Distance from the eye to the projection plane. Smaller means stronger perspective.
const FOCAL: f32 = 900.0;
/// Pinch distance (GPUI zoom delta) that commits one layer step.
const PINCH_STEP: f32 = 0.28;
/// Below this, a released pinch springs back instead of stepping.
const PINCH_COMMIT: f32 = PINCH_STEP * 0.7;
/// Pinch that moves nothing at all, so a stray pinch never nudges the stack.
const PINCH_DEADZONE: f32 = 0.04;
/// How far the camera leans toward the next layer just before it commits, in layers.
/// The lean grows with the square of pinch progress: stiff at first, then giving.
const PINCH_MAX_LEAN: f32 = 0.2;
/// Ease rates (1/s). The camera snaps faster than panes slide between layers.
const CAMERA_EASE: f32 = 26.0;
const PANE_EASE: f32 = 14.0;
/// Pan glide when flying to a pane; slower than the layer snap so the trip reads.
const FLY_EASE: f32 = 9.0;
/// World units kept clear between panes on one layer. Bigger reads as an
/// airier cluster; smaller packs panes into a tight mosaic.
pub const PANE_GAP: f32 = 24.0;
/// The one world point that gathering centers a layer's cluster on, so
/// gathered layers line up down the stack.
pub const LAYER_ANCHOR: Vec2 = Vec2::new(0.0, 0.0);
/// How much farther from the middle, in world units, a gathered pane will
/// sit to be snug against one more neighbour. Higher fills nooks between
/// windows first; zero packs purely by closeness to the middle.
const NOOK_PULL: f32 = 120.0;
/// How strongly a gathered pane leans toward the side it came from, against
/// its pull to the middle (which counts 1). Higher keeps the old arrangement;
/// zero lets every pane take whatever spot is nearest the middle.
const SIDE_PULL: f32 = 0.3;
/// A gathered pane already against the cluster keeps its spot unless another
/// is better by more than this many world units, so gathering a gathered
/// layer again does not shuffle near-equal spots.
const STAY_PULL: f32 = 40.0;
/// How far, in world units, the view center may pan past the outermost pane
/// on the camera's layer before the rubber band starts to resist.
const PAN_MARGIN: f32 = 80.0;
/// Overscroll at which panning moves at half speed. Smaller is a stiffer band
/// that stops sooner; larger lets the view stretch further past the edge.
const RUBBER_BAND: f32 = 90.0;
/// How fast an over-panned view springs back inside the edge (1/s). It pulls
/// even mid-swipe, so it also caps how far a hard flick can stretch.
const BOUNCE_EASE: f32 = 9.0;
/// Overlap smaller than this is float noise from panes that only touch.
const TOUCH_EPS: f32 = 0.01;
/// Gap error below which two panes count as resting against each other.
const TOUCH_SLACK: f32 = 0.5;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec2 {
    pub x: f32,
    pub y: f32,
}

impl Vec2 {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}

impl std::ops::Add for Vec2 {
    type Output = Vec2;
    fn add(self, o: Vec2) -> Vec2 {
        Vec2::new(self.x + o.x, self.y + o.y)
    }
}

impl std::ops::Sub for Vec2 {
    type Output = Vec2;
    fn sub(self, o: Vec2) -> Vec2 {
        Vec2::new(self.x - o.x, self.y - o.y)
    }
}

impl std::ops::Mul<f32> for Vec2 {
    type Output = Vec2;
    fn mul(self, s: f32) -> Vec2 {
        Vec2::new(self.x * s, self.y * s)
    }
}

/// Which end of an axis: left/top is `Min`, right/bottom is `Max`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Min,
    Max,
}

/// The border sides a resize drags. Never both `None`; corners have both.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResizeEdge {
    pub x: Option<Side>,
    pub y: Option<Side>,
}

/// The part of a pane under the cursor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grip {
    /// A press here moves the pane: its title bar, or anywhere on a pane off the camera layer.
    Move,
    Body,
    Resize(ResizeEdge),
}

/// New origin and size after dragging `edge` by a world `delta`. Only the
/// grabbed sides move, and the opposite side stays put when the minimum size
/// stops the drag.
pub fn resized(origin: Vec2, size: Vec2, edge: ResizeEdge, delta: Vec2) -> (Vec2, Vec2) {
    let axis = |o: f32, len: f32, side: Option<Side>, d: f32, min: f32| match side {
        None => (o, len),
        Some(Side::Min) => {
            let start = (o + d).min(o + len - min);
            (start, o + len - start)
        }
        Some(Side::Max) => (o, (len + d).max(min)),
    };
    let (x, w) = axis(origin.x, size.x, edge.x, delta.x, MIN_PANE.x);
    let (y, h) = axis(origin.y, size.y, edge.y, delta.y, MIN_PANE.y);
    (Vec2::new(x, y), Vec2::new(w, h))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Plain,
    Dim,
    Green,
    Cyan,
    Amber,
    Red,
}

/// What a toolbar tool makes: the pane's title (with `{id}` standing for the
/// pane's id), its starting lines, and its size in world units.
#[derive(Clone, Debug)]
pub struct NewPane {
    pub title: String,
    pub lines: Vec<(Tone, String)>,
    pub size: Vec2,
}

impl NewPane {
    /// The title of the pane that will get `id`.
    pub fn titled(&self, id: usize) -> String {
        self.title.replace("{id}", &id.to_string())
    }
}

#[derive(Clone, Debug)]
pub struct Pane {
    pub id: usize,
    pub title: String,
    pub lines: Vec<(Tone, String)>,
    /// Top-left corner in world units, on the pane's own layer.
    pub origin: Vec2,
    pub size: Vec2,
    /// The layer the pane belongs to.
    pub layer: usize,
    /// Rendered depth in layers; eases toward `layer` so moves animate.
    pub z: f32,
    /// Rendered origin; eases toward `origin` so a dropped pane glides into place.
    pub shown: Vec2,
    /// Extra rendered scale; eases toward 1 so a pane shrunk for a drop regrows.
    pub shown_scale: f32,
}

impl Pane {
    fn rect(&self) -> Rect {
        Rect {
            min: self.origin,
            max: self.origin + self.size,
        }
    }

    /// The part of the pane at world point `w`, `reach` screen px beyond its
    /// border included, for a plane drawn at `scale`.
    /// A `background` pane (off the camera's layer) never resizes and moves
    /// from anywhere inside its border, so it is an easy target.
    fn grip_at(&self, w: Vec2, scale: f32, reach: f32, background: bool) -> Option<Grip> {
        let reach = if background { 0.0 } else { reach };
        let g = reach / scale;
        let (l, t) = (self.origin.x, self.origin.y);
        let (r, b) = (l + self.size.x, t + self.size.y);
        if w.x < l - g || w.x > r + g || w.y < t - g || w.y > b + g {
            return None;
        }
        if background {
            return Some(Grip::Move);
        }
        // The side of an axis whose border `w` is within `within` of.
        let near = |p: f32, lo: f32, hi: f32, within: f32| {
            let (dl, dh) = ((p - lo).abs(), (p - hi).abs());
            match (dl <= within, dh <= within) {
                (true, true) => Some(if dl <= dh { Side::Min } else { Side::Max }),
                (true, false) => Some(Side::Min),
                (false, true) => Some(Side::Max),
                _ => None,
            }
        };
        let corner = CORNER_GRIP / scale;
        let (ex, ey) = (near(w.x, l, r, g), near(w.y, t, b, g));
        let edge = match (ex, ey) {
            (Some(x), Some(y)) => Some((Some(x), Some(y))),
            (Some(x), None) => Some((Some(x), near(w.y, t, b, corner))),
            (None, Some(y)) => Some((near(w.x, l, r, corner), Some(y))),
            (None, None) => None,
        };
        if let Some((x, y)) = edge {
            return Some(Grip::Resize(ResizeEdge { x, y }));
        }
        Some(if w.y <= t + TITLE_BAR {
            Grip::Move
        } else {
            Grip::Body
        })
    }
}

/// Where a pane lands on screen for the current camera.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Projection {
    pub scale: f32,
    pub alpha: f32,
}

impl Projection {
    /// Panes the camera has flown past, or nearly so, can't be grabbed.
    pub fn interactive(&self) -> bool {
        self.alpha > 0.2 && self.scale <= 1.15
    }
}

#[derive(Clone, Debug, Default)]
pub struct Camera {
    /// World point shown at the viewport center.
    pub pan: Vec2,
    /// The layer the camera rests on.
    pub layer: usize,
    /// Rendered depth in layers; eases toward `goal()`.
    pub z: f32,
    /// Unspent pinch delta of the gesture in progress.
    pinch: f32,
    /// Where `pan` is gliding to after a fly-to; manual panning cancels it.
    pan_target: Option<Vec2>,
}

impl Camera {
    /// Manual pan by a screen delta on the camera's own layer, where scale is
    /// 1. Past `bounds` each step gives less, like a stretched rubber band.
    fn pan_within(&mut self, delta: Vec2, bounds: Rect) {
        let axis = |pan: f32, step: f32, lo: f32, hi: f32| {
            let over = (lo - pan).max(pan - hi).max(0.0);
            let outward = (step < 0.0 && pan < lo) || (step > 0.0 && pan > hi);
            if outward {
                step / (1.0 + over / RUBBER_BAND)
            } else {
                step
            }
        };
        let step = Vec2::new(
            axis(self.pan.x, -delta.x, bounds.min.x, bounds.max.x),
            axis(self.pan.y, -delta.y, bounds.min.y, bounds.max.y),
        );
        self.pan_target = None;
        self.pan = self.pan + step;
    }

    /// The depth the camera is easing toward: the resting layer, nudged by an
    /// in-progress pinch so the canvas follows the fingers before it snaps.
    pub fn goal(&self) -> f32 {
        let max = (LAYER_COUNT - 1) as f32;
        let progress =
            ((self.pinch.abs() - PINCH_DEADZONE) / (PINCH_STEP - PINCH_DEADZONE)).clamp(0.0, 1.0);
        let lean = self.pinch.signum() * PINCH_MAX_LEAN * progress * progress;
        (self.layer as f32 + lean).clamp(-PINCH_MAX_LEAN, max + PINCH_MAX_LEAN)
    }

    /// Positive delta zooms in, which dives to the next layer back.
    /// Returns whether the camera snapped to a different layer.
    pub fn pinch_moved(&mut self, delta: f32) -> bool {
        let before = self.layer;
        self.pinch += delta;
        while self.pinch >= PINCH_STEP {
            self.pinch -= PINCH_STEP;
            self.step(1);
        }
        while self.pinch <= -PINCH_STEP {
            self.pinch += PINCH_STEP;
            self.step(-1);
        }
        self.layer != before
    }

    /// Returns whether the camera snapped to a different layer.
    pub fn pinch_ended(&mut self) -> bool {
        let before = self.layer;
        if self.pinch >= PINCH_COMMIT {
            self.step(1);
        } else if self.pinch <= -PINCH_COMMIT {
            self.step(-1);
        }
        self.pinch = 0.0;
        self.layer != before
    }

    /// The system took the gesture: spring back without stepping.
    pub fn pinch_cancelled(&mut self) {
        self.pinch = 0.0;
    }

    pub fn step(&mut self, dir: i32) {
        self.layer = (self.layer as i32 + dir).clamp(0, LAYER_COUNT as i32 - 1) as usize;
    }

    /// Perspective for something at depth `z` (in layers).
    pub fn project(&self, z: f32) -> Option<Projection> {
        let dz = (z - self.z) * LAYER_GAP;
        let denom = FOCAL + dz;
        if denom < FOCAL * 0.2 {
            return None;
        }
        let scale = FOCAL / denom;
        let behind = dz.max(0.0) / LAYER_GAP;
        let in_front = (-dz).max(0.0) / LAYER_GAP;
        // Deeper layers dim; layers the camera passed fade out fast.
        let alpha = 1.0 / (1.0 + 1.3 * behind) * (1.0 - in_front * 2.2).max(0.0);
        (alpha > 0.01).then_some(Projection { scale, alpha })
    }

    /// World point on a plane with `scale` to screen offset from the viewport center.
    pub fn to_screen(&self, world: Vec2, scale: f32) -> Vec2 {
        (world - self.pan) * scale
    }

    /// Inverse of `to_screen`.
    pub fn to_world(&self, screen: Vec2, scale: f32) -> Vec2 {
        screen * (1.0 / scale) + self.pan
    }
}

/// Exponential ease of `value` toward `goal`; returns whether it is still moving.
pub fn ease(value: &mut f32, goal: f32, dt: f32, rate: f32) -> bool {
    let t = 1.0 - (-dt * rate).exp();
    *value += (goal - *value) * t;
    if (goal - *value).abs() < 0.0005 {
        *value = goal;
        false
    } else {
        true
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayerMove {
    Forward,
    Backward,
    ToFront,
    ToBack,
}

impl LayerMove {
    pub fn target(self, layer: usize) -> usize {
        match self {
            LayerMove::Forward => layer.saturating_sub(1),
            LayerMove::Backward => (layer + 1).min(LAYER_COUNT - 1),
            LayerMove::ToFront => 0,
            LayerMove::ToBack => LAYER_COUNT - 1,
        }
    }
}

/// Which pane, if any, was just put down when a layer settles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
    /// Nothing was put down.
    Rest,
    /// Just placed: it steps clear of the panes already there, which stay.
    Released(usize),
}

pub struct Scene {
    /// Draw order within a layer: later panes are on top.
    pub panes: Vec<Pane>,
    pub camera: Camera,
}

impl Scene {
    /// Panes back to front, each with its projection, skipping invisible ones.
    pub fn visible(&self) -> Vec<(&Pane, Projection)> {
        let mut out: Vec<(&Pane, Projection)> = self
            .panes
            .iter()
            .filter_map(|p| self.camera.project(p.z).map(|proj| (p, proj)))
            .collect();
        // Stable sort keeps vector order as the tiebreak within a layer.
        out.sort_by(|a, b| b.0.z.total_cmp(&a.0.z));
        out
    }

    /// The front-most interactive pane under a point (offset from viewport center).
    pub fn hit(&self, screen: Vec2) -> Option<usize> {
        self.hit_where(screen, Projection::interactive, 0.0)
            .map(|(id, _)| id)
    }

    /// The front-most interactive pane under a point and the part of it that
    /// is grabbed. Panes count a resize grip's width beyond their border.
    pub fn grip(&self, screen: Vec2) -> Option<(usize, Grip)> {
        self.hit_where(screen, Projection::interactive, RESIZE_GRIP)
    }

    /// The front-most pane under a point on any layer still ahead of the camera,
    /// however faint. For reaching into deep layers rather than grabbing.
    pub fn hit_visible(&self, screen: Vec2) -> Option<usize> {
        self.hit_where(screen, |proj| proj.scale <= 1.15, 0.0)
            .map(|(id, _)| id)
    }

    /// `reach` is how many screen px beyond a pane's border still count.
    fn hit_where(
        &self,
        screen: Vec2,
        keep: impl Fn(&Projection) -> bool,
        reach: f32,
    ) -> Option<(usize, Grip)> {
        self.visible()
            .into_iter()
            .rev()
            .filter(|(_, proj)| keep(proj))
            .find_map(|(pane, proj)| {
                let w = self.camera.to_world(screen, proj.scale);
                pane.grip_at(w, proj.scale, reach, pane.layer != self.camera.layer)
                    .map(|g| (pane.id, g))
            })
    }

    pub fn pane_mut(&mut self, id: usize) -> Option<&mut Pane> {
        self.panes.iter_mut().find(|p| p.id == id)
    }

    /// Put a pane on top of its layer's stack.
    pub fn raise(&mut self, id: usize) {
        if let Some(i) = self.panes.iter().position(|p| p.id == id) {
            let pane = self.panes.remove(i);
            self.panes.push(pane);
        }
    }

    /// Put a pane on `layer` at `origin`, on top of that layer's stack. It
    /// animates there from where it is drawn now: `shown` origin at `shown_scale`.
    pub fn send_to_layer(
        &mut self,
        id: usize,
        layer: usize,
        origin: Vec2,
        shown: Vec2,
        shown_scale: f32,
    ) {
        if let Some(pane) = self.pane_mut(id) {
            pane.layer = layer.min(LAYER_COUNT - 1);
            pane.origin = origin;
            pane.shown = shown;
            pane.shown_scale = shown_scale;
        }
        self.raise(id);
        self.settle(Focus::Released(id));
    }

    /// The id the next spawned pane gets.
    pub fn next_id(&self) -> usize {
        self.panes.iter().map(|p| p.id).max().map_or(0, |m| m + 1)
    }

    /// Add a pane made from `new`, centered on `center`, on top of `layer`.
    /// It is drawn at `shown_scale`, still centered on `center`, and eases up
    /// to full size.
    pub fn spawn(&mut self, layer: usize, center: Vec2, shown_scale: f32, new: NewPane) -> usize {
        let id = self.next_id();
        let layer = layer.min(LAYER_COUNT - 1);
        let origin = center - new.size * 0.5;
        // Drawn from its top-left, so at `shown_scale` it sits where a window
        // of that size centered on `center` would, then grows from there.
        let shown = center - new.size * (0.5 * shown_scale);
        self.panes.push(Pane {
            id,
            title: new.titled(id),
            lines: new.lines,
            origin,
            size: new.size,
            layer,
            z: layer as f32,
            shown,
            shown_scale,
        });
        self.settle(Focus::Released(id));
        id
    }

    pub fn move_layer(&mut self, id: usize, mv: LayerMove) {
        if let Some(pane) = self.pane_mut(id) {
            pane.layer = mv.target(pane.layer);
        }
        self.raise(id);
        self.settle(Focus::Released(id));
    }

    /// Keep panes on each layer from overlapping, with `PANE_GAP` between
    /// them, while leaving them wherever they were put. A `Released` pane
    /// takes the free spot nearest where it was dropped; the panes already
    /// there never move for it. Only `origin` changes; `shown` glides after it.
    pub fn settle(&mut self, focus: Focus) {
        let rank = |p: &Pane| u8::from(focus == Focus::Released(p.id));
        for layer in 0..LAYER_COUNT {
            let mut order: Vec<usize> = (0..self.panes.len())
                .filter(|&i| self.panes[i].layer == layer)
                .collect();
            order.sort_by_key(|&i| rank(&self.panes[i]));
            let mut placed: Vec<Rect> = Vec::with_capacity(order.len());
            for i in order {
                let pane = &mut self.panes[i];
                pane.origin = nearest_free(pane.origin, pane.size, &placed);
                placed.push(pane.rect());
            }
        }
    }

    /// Resize pane `id` from its size at the start of the drag by dragging
    /// `edge` a world `delta`, as far as it goes before an edge comes within
    /// `PANE_GAP` of another pane on its layer. Blocked on one axis, the edge
    /// still slides along the other, so neighbours never get pushed.
    pub fn resize(&mut self, id: usize, start: (Vec2, Vec2), edge: ResizeEdge, delta: Vec2) {
        let Some(layer) = self.panes.iter().find(|p| p.id == id).map(|p| p.layer) else {
            return;
        };
        let others: Vec<Rect> = self
            .panes
            .iter()
            .filter(|p| p.layer == layer && p.id != id)
            .map(Pane::rect)
            .collect();
        let fits = |d: Vec2| {
            let (o, s) = resized(start.0, start.1, edge, d);
            is_free(o, s, &others)
        };
        // The furthest fraction of `step` beyond `base` that still fits. Growth
        // only ever adds overlap, so the fitting fractions form one range.
        let reach = |base: Vec2, step: Vec2| -> Vec2 {
            if fits(base + step) {
                return base + step;
            }
            let (mut lo, mut hi) = (0.0f32, 1.0f32);
            for _ in 0..24 {
                let mid = (lo + hi) / 2.0;
                if fits(base + step * mid) {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            base + step * lo
        };
        let x = reach(Vec2::default(), Vec2::new(delta.x, 0.0));
        let d = reach(x, Vec2::new(0.0, delta.y));
        if let Some(pane) = self.pane_mut(id) {
            (pane.origin, pane.size) = resized(start.0, start.1, edge, d);
            pane.shown = pane.origin;
        }
    }

    /// Pull the panes on `layer` as tightly as they go into one cluster
    /// centered on `LAYER_ANCHOR`. Biggest first, each pane takes the free
    /// spot against the cluster nearest its middle, preferring nooks between
    /// two panes and, among close calls, the side it came from. The camera
    /// glides along when it is on that layer.
    pub fn gather(&mut self, layer: usize) {
        let mut order: Vec<usize> = (0..self.panes.len())
            .filter(|&i| self.panes[i].layer == layer)
            .collect();
        if order.is_empty() {
            return;
        }
        // Order and sides depend only on sizes and directions, not distances.
        let area = |p: &Pane| p.size.x * p.size.y;
        order.sort_by(|&a, &b| {
            let (a, b) = (&self.panes[a], &self.panes[b]);
            area(b).total_cmp(&area(a)).then(a.id.cmp(&b.id))
        });
        let mut cluster: Vec<Rect> = Vec::with_capacity(order.len());
        for &i in &order {
            let pane = &mut self.panes[i];
            // The side is measured from the point the pane packs toward, so a
            // pane already packed lies straight along its own side and keeps
            // its spot when gather runs again.
            if let Some(b) = bounds(&cluster) {
                let toward = (b.min + b.max) * 0.5;
                let d = pane.origin + pane.size * 0.5 - toward;
                let len = d.x.hypot(d.y);
                let side = if len > 0.0 { d * (1.0 / len) } else { d };
                pane.origin = nestle(pane.origin, pane.size, side, &cluster, toward);
            }
            cluster.push(pane.rect());
        }
        if let Some(b) = bounds(&cluster) {
            let shift = LAYER_ANCHOR - (b.min + b.max) * 0.5;
            for &i in &order {
                self.panes[i].origin = self.panes[i].origin + shift;
            }
        }
        if layer == self.camera.layer {
            self.camera.pan_target = Some(LAYER_ANCHOR);
        }
    }

    /// Advance animations by `dt` seconds; returns whether anything still moves.
    /// Fly the camera to a pane: its layer, centered in view.
    pub fn fly_to(&mut self, id: usize) {
        let Some(pane) = self.panes.iter().find(|p| p.id == id) else {
            return;
        };
        self.camera.layer = pane.layer;
        self.camera.pan_target = Some(pane.origin + pane.size * 0.5);
        self.raise(id);
    }

    /// Where the view center may rest on the camera's layer: the box around
    /// its panes, `PAN_MARGIN` wider each way.
    pub fn pan_bounds(&self) -> Rect {
        let rects: Vec<Rect> = self
            .panes
            .iter()
            .filter(|p| p.layer == self.camera.layer)
            .map(Pane::rect)
            .collect();
        let b = bounds(&rects).unwrap_or(Rect {
            min: LAYER_ANCHOR,
            max: LAYER_ANCHOR,
        });
        let m = Vec2::new(PAN_MARGIN, PAN_MARGIN);
        Rect {
            min: b.min - m,
            max: b.max + m,
        }
    }

    /// Manual pan by a screen delta. Past the edge of the camera layer's
    /// panes it stretches like a rubber band, and `tick` springs it back.
    pub fn pan_by(&mut self, delta: Vec2) {
        let bounds = self.pan_bounds();
        self.camera.pan_within(delta, bounds);
    }

    pub fn tick(&mut self, dt: f32) -> bool {
        let goal = self.camera.goal();
        let mut moving = ease(&mut self.camera.z, goal, dt, CAMERA_EASE);
        if let Some(target) = self.camera.pan_target {
            let cam = &mut self.camera;
            let gliding = ease(&mut cam.pan.x, target.x, dt, FLY_EASE)
                | ease(&mut cam.pan.y, target.y, dt, FLY_EASE);
            if !gliding {
                cam.pan_target = None;
            }
            moving |= gliding;
        } else {
            let b = self.pan_bounds();
            let cam = &mut self.camera;
            let home = Vec2::new(
                cam.pan.x.clamp(b.min.x, b.max.x),
                cam.pan.y.clamp(b.min.y, b.max.y),
            );
            moving |= ease(&mut cam.pan.x, home.x, dt, BOUNCE_EASE)
                | ease(&mut cam.pan.y, home.y, dt, BOUNCE_EASE);
        }
        for pane in &mut self.panes {
            moving |= ease(&mut pane.z, pane.layer as f32, dt, PANE_EASE);
            moving |= ease(&mut pane.shown.x, pane.origin.x, dt, PANE_EASE);
            moving |= ease(&mut pane.shown.y, pane.origin.y, dt, PANE_EASE);
            moving |= ease(&mut pane.shown_scale, 1.0, dt, PANE_EASE);
        }
        moving
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub min: Vec2,
    pub max: Vec2,
}

/// The box around every rect, if there are any.
fn bounds(rects: &[Rect]) -> Option<Rect> {
    rects.iter().copied().reduce(|b, r| Rect {
        min: Vec2::new(b.min.x.min(r.min.x), b.min.y.min(r.min.y)),
        max: Vec2::new(b.max.x.max(r.max.x), b.max.y.max(r.max.y)),
    })
}

/// The region a pane's origin must stay out of to keep `PANE_GAP` from `r`.
fn keep_out(r: &Rect, size: Vec2) -> Rect {
    let gap = Vec2::new(PANE_GAP, PANE_GAP);
    Rect {
        min: r.min - size - gap + Vec2::new(TOUCH_EPS, TOUCH_EPS),
        max: r.max + gap - Vec2::new(TOUCH_EPS, TOUCH_EPS),
    }
}

fn is_free(origin: Vec2, size: Vec2, placed: &[Rect]) -> bool {
    placed.iter().map(|r| keep_out(r, size)).all(|k| {
        origin.x <= k.min.x || origin.x >= k.max.x || origin.y <= k.min.y || origin.y >= k.max.y
    })
}

/// The origin nearest `want` where a pane of `size` clears every placed rect
/// by `PANE_GAP`. Candidates sit flush against each rect's sides, so the pane
/// slides out the shortest way, around corners included.
fn nearest_free(want: Vec2, size: Vec2, placed: &[Rect]) -> Vec2 {
    let xs: Vec<f32> = std::iter::once(want.x)
        .chain(
            placed
                .iter()
                .flat_map(|r| [r.min.x - size.x - PANE_GAP, r.max.x + PANE_GAP]),
        )
        .collect();
    let ys: Vec<f32> = std::iter::once(want.y)
        .chain(
            placed
                .iter()
                .flat_map(|r| [r.min.y - size.y - PANE_GAP, r.max.y + PANE_GAP]),
        )
        .collect();
    let dist = |p: Vec2| {
        let d = p - want;
        d.x * d.x + d.y * d.y
    };
    xs.iter()
        .flat_map(|&x| ys.iter().map(move |&y| Vec2::new(x, y)))
        .filter(|&p| is_free(p, size, placed))
        .min_by(|a, b| dist(*a).total_cmp(&dist(*b)))
        .unwrap_or(want)
}

/// Whether two panes rest against each other: `PANE_GAP` apart on one axis
/// and side by side along the other, not just meeting at a corner.
fn touches(a: &Rect, b: &Rect) -> bool {
    let gap = |lo: f32, hi: f32, olo: f32, ohi: f32| (olo - hi).max(lo - ohi);
    let beside = |lo: f32, hi: f32, olo: f32, ohi: f32| lo < ohi && olo < hi;
    let snug = |g: f32| (g - PANE_GAP).abs() <= TOUCH_SLACK;
    (snug(gap(a.min.x, a.max.x, b.min.x, b.max.x)) && beside(a.min.y, a.max.y, b.min.y, b.max.y))
        || (snug(gap(a.min.y, a.max.y, b.min.y, b.max.y))
            && beside(a.min.x, a.max.x, b.min.x, b.max.x))
}

/// Where a pane of `size` comes to rest against the `cluster`, as close to
/// the cluster's middle `toward` as it fits. Every free spot flush against a
/// cluster pane is a candidate, lined up with its edges or centered on
/// `toward`. Spots snug against more panes win nooks, `side`, the unit
/// direction the pane came from, breaks close calls toward that side, and the
/// spot it is already `at` wins any near tie.
fn nestle(at: Vec2, size: Vec2, side: Vec2, cluster: &[Rect], toward: Vec2) -> Vec2 {
    let centered = toward - size * 0.5;
    let axis = |c: f32, len: f32, lo: fn(&Rect) -> f32, hi: fn(&Rect) -> f32| {
        let mut v = vec![c];
        for r in cluster {
            v.extend([lo(r) - len - PANE_GAP, hi(r) + PANE_GAP, lo(r), hi(r) - len]);
        }
        v
    };
    let xs = axis(centered.x, size.x, |r| r.min.x, |r| r.max.x);
    let ys = axis(centered.y, size.y, |r| r.min.y, |r| r.max.y);
    let length = |v: Vec2| v.x.hypot(v.y);
    let cost = |p: Vec2| {
        let rect = Rect {
            min: p,
            max: p + size,
        };
        let snug = cluster.iter().filter(|r| touches(&rect, r)).count();
        (snug > 0).then(|| {
            let offset = p + size * 0.5 - toward;
            let along = offset.x * side.x + offset.y * side.y;
            let stay = if p == at { STAY_PULL } else { 0.0 };
            length(offset) - SIDE_PULL * along - NOOK_PULL * (snug - 1) as f32 - stay
        })
    };
    xs.iter()
        .flat_map(|&x| ys.iter().map(move |&y| Vec2::new(x, y)))
        .chain([at])
        .filter(|&p| is_free(p, size, cluster))
        .filter_map(|p| cost(p).map(|c| (p, c)))
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map_or_else(|| nearest_free(centered, size, cluster), |(p, _)| p)
}

/// A marker starts fading in while this much of its pane is still on screen...
const MARKER_FADE_START: f32 = 40.0;
/// ...and is fully shown once the pane is this far past the edge.
const MARKER_FADE_END: f32 = 40.0;

/// Where an off-screen pane shows on the viewport edge. `dir` points outward,
/// toward the pane: each component is -1, 0 or 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EdgeMarker {
    /// The pane is off one side: its span, clamped to that edge.
    Bar { from: Vec2, to: Vec2, dir: Vec2 },
    /// The pane is off a corner.
    Dot { at: Vec2, dir: Vec2 },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Marker {
    pub shape: EdgeMarker,
    /// 0 while the pane is still on screen, 1 once it is clear of the edge.
    pub fade: f32,
}

impl EdgeMarker {
    pub fn dir(&self) -> Vec2 {
        match *self {
            EdgeMarker::Bar { dir, .. } | EdgeMarker::Dot { dir, .. } => dir,
        }
    }

    /// Distance from `p` to the marker.
    pub fn distance(&self, p: Vec2) -> f32 {
        let (a, b) = match *self {
            EdgeMarker::Bar { from, to, .. } => (from, to),
            EdgeMarker::Dot { at, .. } => (at, at),
        };
        let ab = b - a;
        let len2 = ab.x * ab.x + ab.y * ab.y;
        let t = if len2 == 0.0 {
            0.0
        } else {
            (((p.x - a.x) * ab.x + (p.y - a.y) * ab.y) / len2).clamp(0.0, 1.0)
        };
        let d = p - (a + ab * t);
        d.x.hypot(d.y)
    }

    fn ends(&self) -> (Vec2, Vec2) {
        match *self {
            EdgeMarker::Bar { from, to, .. } => (from, to),
            EdgeMarker::Dot { at, .. } => (at, at),
        }
    }

    /// Shortest distance between two markers. Markers lie on the window edge,
    /// so they never cross, and the nearest points include an endpoint.
    pub fn gap(&self, other: &EdgeMarker) -> f32 {
        let (a, b) = self.ends();
        let (c, d) = other.ends();
        [
            self.distance(c),
            self.distance(d),
            other.distance(a),
            other.distance(b),
        ]
        .into_iter()
        .fold(f32::INFINITY, f32::min)
    }

    pub fn midpoint(&self) -> Vec2 {
        match *self {
            EdgeMarker::Bar { from, to, .. } => (from + to) * 0.5,
            EdgeMarker::Dot { at, .. } => at,
        }
    }
}

/// Group markers that overlap or sit within `gap` of each other, directly or
/// through a chain of neighbors. `markers` comes in priority order; each group
/// lists its members in that order, so a group's first member leads it.
pub fn cluster(markers: &[EdgeMarker], gap: f32) -> Vec<Vec<usize>> {
    let mut group_of: Vec<Option<usize>> = vec![None; markers.len()];
    let mut groups = Vec::new();
    for start in 0..markers.len() {
        if group_of[start].is_some() {
            continue;
        }
        let id = groups.len();
        group_of[start] = Some(id);
        let mut members = vec![start];
        let mut i = 0;
        while i < members.len() {
            let m = members[i];
            for (j, slot) in group_of.iter_mut().enumerate() {
                if slot.is_none() && markers[m].gap(&markers[j]) <= gap {
                    *slot = Some(id);
                    members.push(j);
                }
            }
            i += 1;
        }
        members.sort_unstable();
        groups.push(members);
    }
    groups
}

/// How far a pane extends past each side of `view` along one axis: positive
/// when it is off that side by that much, negative while it still overlaps.
fn gaps(pane_min: f32, pane_max: f32, view_min: f32, view_max: f32) -> (f32, f32) {
    (view_min - pane_max, pane_min - view_max)
}

/// Marker for `pane` (screen rect) against `view` (the inset edge rect), or
/// `None` while the pane is comfortably on screen.
pub fn edge_marker(pane: Rect, view: Rect) -> Option<Marker> {
    // The side the pane is leaving through on one axis, with its gap.
    let side = |(low, high): (f32, f32)| {
        if low > -MARKER_FADE_START {
            Some((-1.0, low))
        } else if high > -MARKER_FADE_START {
            Some((1.0, high))
        } else {
            None
        }
    };
    let x = side(gaps(pane.min.x, pane.max.x, view.min.x, view.max.x));
    let y = side(gaps(pane.min.y, pane.max.y, view.min.y, view.max.y));
    let edge = |sign: f32, min: f32, max: f32| if sign < 0.0 { min } else { max };
    let span_x = (pane.min.x.max(view.min.x), pane.max.x.min(view.max.x));
    let span_y = (pane.min.y.max(view.min.y), pane.max.y.min(view.max.y));
    let fade = |gap: f32| {
        let t = ((gap + MARKER_FADE_START) / (MARKER_FADE_START + MARKER_FADE_END)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    let x_bar = |sx: f32, gx: f32| {
        let at = edge(sx, view.min.x, view.max.x);
        let (from, to) = (Vec2::new(at, span_y.0), Vec2::new(at, span_y.1));
        (
            EdgeMarker::Bar {
                from,
                to,
                dir: Vec2::new(sx, 0.0),
            },
            gx,
        )
    };
    let y_bar = |sy: f32, gy: f32| {
        let at = edge(sy, view.min.y, view.max.y);
        let (from, to) = (Vec2::new(span_x.0, at), Vec2::new(span_x.1, at));
        (
            EdgeMarker::Bar {
                from,
                to,
                dir: Vec2::new(0.0, sy),
            },
            gy,
        )
    };
    let (shape, gap) = match (x, y) {
        (None, None) => return None,
        (Some((sx, gx)), Some((sy, gy))) if gx > 0.0 && gy > 0.0 => (
            EdgeMarker::Dot {
                at: Vec2::new(
                    edge(sx, view.min.x, view.max.x),
                    edge(sy, view.min.y, view.max.y),
                ),
                dir: Vec2::new(sx, sy),
            },
            gx.max(gy),
        ),
        (Some((sx, gx)), Some((_, gy))) if gx >= gy => x_bar(sx, gx),
        (Some((sx, gx)), None) => x_bar(sx, gx),
        (_, Some((sy, gy))) => y_bar(sy, gy),
    };
    Some(Marker {
        shape,
        fade: fade(gap),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIEW: Rect = Rect {
        min: Vec2::new(0.0, 0.0),
        max: Vec2::new(1000.0, 800.0),
    };

    fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect {
            min: Vec2::new(x, y),
            max: Vec2::new(x + w, y + h),
        }
    }

    #[test]
    fn a_pane_on_screen_has_no_marker() {
        assert_eq!(edge_marker(rect(100.0, 100.0, 100.0, 100.0), VIEW), None);
    }

    #[test]
    fn a_pane_off_one_side_shows_its_span_on_that_edge() {
        let m = edge_marker(rect(1200.0, 700.0, 300.0, 400.0), VIEW).unwrap();
        assert_eq!(
            m.shape,
            EdgeMarker::Bar {
                from: Vec2::new(1000.0, 700.0),
                to: Vec2::new(1000.0, 800.0),
                dir: Vec2::new(1.0, 0.0),
            }
        );
        assert_eq!(m.fade, 1.0);
        let m = edge_marker(rect(100.0, -500.0, 200.0, 100.0), VIEW).unwrap();
        assert_eq!(
            m.shape,
            EdgeMarker::Bar {
                from: Vec2::new(100.0, 0.0),
                to: Vec2::new(300.0, 0.0),
                dir: Vec2::new(0.0, -1.0),
            }
        );
    }

    #[test]
    fn a_pane_off_a_corner_shows_a_dot_in_that_corner() {
        let m = edge_marker(rect(-900.0, 900.0, 100.0, 100.0), VIEW).unwrap();
        assert_eq!(
            m.shape,
            EdgeMarker::Dot {
                at: Vec2::new(0.0, 800.0),
                dir: Vec2::new(-1.0, 1.0)
            }
        );
    }

    #[test]
    fn a_marker_fades_in_as_its_pane_leaves() {
        let fade_at =
            |left: f32| edge_marker(rect(left, 300.0, 200.0, 100.0), VIEW).map(|m| m.fade);
        assert_eq!(fade_at(900.0), None, "100px still on screen");
        let leaving = fade_at(980.0).unwrap();
        let just_off = fade_at(1001.0).unwrap();
        assert!(leaving < just_off && just_off < 1.0);
        assert_eq!(fade_at(1100.0), Some(1.0));
    }

    #[test]
    fn close_markers_group_behind_the_first_and_far_ones_stay_apart() {
        let bar = |y0: f32, y1: f32| EdgeMarker::Bar {
            from: Vec2::new(1000.0, y0),
            to: Vec2::new(1000.0, y1),
            dir: Vec2::new(1.0, 0.0),
        };
        // 0 and 2 touch only through 1; 3 is far down the edge.
        let markers = [
            bar(100.0, 200.0),
            bar(205.0, 300.0),
            bar(310.0, 400.0),
            bar(700.0, 800.0),
        ];
        assert_eq!(cluster(&markers, 16.0), vec![vec![0, 1, 2], vec![3]]);
        assert_eq!(
            cluster(&markers, 4.0),
            vec![vec![0], vec![1], vec![2], vec![3]]
        );
    }

    #[test]
    fn marker_distance_measures_to_the_nearest_point_of_the_bar() {
        let bar = EdgeMarker::Bar {
            from: Vec2::new(1000.0, 100.0),
            to: Vec2::new(1000.0, 300.0),
            dir: Vec2::new(1.0, 0.0),
        };
        assert_eq!(bar.distance(Vec2::new(940.0, 200.0)), 60.0);
        assert_eq!(bar.distance(Vec2::new(1000.0, 340.0)), 40.0);
    }

    #[test]
    fn a_faint_deep_pane_is_reachable_but_not_grabbable() {
        let deep = Pane {
            id: 7,
            title: String::new(),
            lines: vec![],
            origin: Vec2::new(-50.0, -50.0),
            size: Vec2::new(100.0, 100.0),
            layer: LAYER_COUNT - 1,
            z: (LAYER_COUNT - 1) as f32,
            shown: Vec2::new(-50.0, -50.0),
            shown_scale: 1.0,
        };
        let scene = Scene {
            panes: vec![deep],
            camera: Camera::default(),
        };
        assert_eq!(scene.hit(Vec2::default()), None);
        assert_eq!(scene.hit_visible(Vec2::default()), Some(7));
    }

    #[test]
    fn sending_a_pane_to_a_layer_places_it_on_top_there() {
        let mut scene = crate::seed::scene();
        let id = scene.panes[0].id;
        scene.send_to_layer(id, 3, Vec2::new(12.0, 34.0), Vec2::new(500.0, 0.0), 0.35);
        let last = scene.panes.last().unwrap();
        assert_eq!((last.id, last.layer), (id, 3));
        assert_no_overlap(&scene);
    }

    #[test]
    fn a_dropped_pane_glides_from_where_it_was_dropped() {
        let mut scene = crate::seed::scene();
        let id = scene.panes[0].id;
        let from = Vec2::new(500.0, 0.0);
        scene.send_to_layer(id, 3, Vec2::new(12.0, 34.0), from, 0.35);
        let to = scene.panes.last().unwrap().origin;
        scene.tick(1.0 / 120.0);
        let pane = scene.panes.iter().find(|p| p.id == id).unwrap();
        assert!(
            pane.shown.x > 400.0 && pane.shown_scale < 0.5,
            "starts at the drop"
        );
        for _ in 0..240 {
            scene.tick(1.0 / 120.0);
        }
        let pane = scene.panes.iter().find(|p| p.id == id).unwrap();
        assert_eq!((pane.shown, pane.shown_scale, pane.z), (to, 1.0, 3.0));
    }

    #[test]
    fn flying_to_a_pane_lands_on_its_layer_centered() {
        let mut scene = crate::seed::scene();
        let id = scene.panes.iter().find(|p| p.layer == 2).unwrap().id;
        scene.fly_to(id);
        for _ in 0..240 {
            scene.tick(1.0 / 120.0);
        }
        let pane = scene.panes.iter().find(|p| p.id == id).unwrap();
        assert_eq!(scene.camera.layer, 2);
        assert_eq!(scene.camera.pan, pane.origin + pane.size * 0.5);
    }

    #[test]
    fn camera_layer_is_unscaled_and_deeper_layers_shrink_and_dim() {
        let cam = Camera::default();
        let here = cam.project(0.0).unwrap();
        let back = cam.project(1.0).unwrap();
        assert_eq!(here.scale, 1.0);
        assert_eq!(here.alpha, 1.0);
        assert!(back.scale < 1.0 && back.alpha < 1.0);
    }

    #[test]
    fn layers_behind_the_camera_disappear() {
        let cam = Camera {
            layer: 2,
            z: 2.0,
            ..Default::default()
        };
        assert!(cam.project(1.0).is_none());
    }

    #[test]
    fn a_small_pinch_springs_back_and_a_committed_one_steps_one_layer() {
        let mut cam = Camera::default();
        cam.pinch_moved(PINCH_STEP * 0.6);
        cam.pinch_ended();
        assert_eq!(cam.layer, 0);

        cam.pinch_moved(PINCH_STEP * 0.8);
        cam.pinch_ended();
        assert_eq!(cam.layer, 1);
    }

    #[test]
    fn the_camera_resists_the_start_of_a_pinch() {
        let mut cam = Camera::default();
        cam.pinch_moved(PINCH_DEADZONE);
        assert_eq!(cam.goal(), 0.0);
        cam.pinch_moved(PINCH_STEP * 0.5 - PINCH_DEADZONE);
        let halfway = cam.goal();
        cam.pinch_moved(PINCH_STEP * 0.45);
        let nearly = cam.goal();
        assert!(
            halfway < PINCH_MAX_LEAN * 0.25,
            "halfway leans only {halfway}"
        );
        assert!(nearly > halfway * 2.5, "lean accelerates toward the commit");
    }

    #[test]
    fn a_long_pinch_walks_several_layers_and_stops_at_the_ends() {
        let mut cam = Camera::default();
        cam.pinch_moved(PINCH_STEP * 10.0);
        cam.pinch_ended();
        assert_eq!(cam.layer, LAYER_COUNT - 1);
        cam.pinch_moved(-PINCH_STEP * 2.0);
        cam.pinch_ended();
        assert_eq!(cam.layer, LAYER_COUNT - 3);
    }

    #[test]
    fn snaps_report_a_layer_change_but_not_a_clamp_at_the_end() {
        let mut cam = Camera::default();
        assert!(!cam.pinch_moved(PINCH_STEP * 0.5));
        assert!(cam.pinch_moved(PINCH_STEP * 0.6));
        assert!(!cam.pinch_ended());
        assert!(!cam.pinch_moved(-PINCH_COMMIT * 0.5));
        assert!(cam.pinch_moved(-PINCH_STEP));
        assert!(!cam.pinch_moved(-PINCH_STEP), "already on layer 0");
    }

    #[test]
    fn hit_prefers_the_front_pane_and_skips_passed_layers() {
        let pane = |id, layer: usize| Pane {
            id,
            title: String::new(),
            lines: vec![],
            origin: Vec2::new(-50.0, -50.0),
            size: Vec2::new(100.0, 100.0),
            layer,
            z: layer as f32,
            shown: Vec2::new(-50.0, -50.0),
            shown_scale: 1.0,
        };
        let mut scene = Scene {
            panes: vec![pane(0, 0), pane(1, 1)],
            camera: Camera::default(),
        };
        assert_eq!(scene.hit(Vec2::default()), Some(0));

        scene.camera.layer = 1;
        scene.camera.z = 1.0;
        assert_eq!(scene.hit(Vec2::default()), Some(1));
    }

    fn test_scene() -> Scene {
        Scene {
            panes: vec![Pane {
                id: 3,
                title: "t".into(),
                lines: vec![],
                origin: Vec2::new(-100.0, -50.0),
                size: Vec2::new(200.0, 100.0),
                layer: 0,
                z: 0.0,
                shown: Vec2::new(-100.0, -50.0),
                shown_scale: 1.0,
            }],
            camera: Camera::default(),
        }
    }

    fn grip_at(x: f32, y: f32) -> Option<Grip> {
        test_scene().grip(Vec2::new(x, y)).map(|(_, g)| g)
    }

    fn edge(x: Option<Side>, y: Option<Side>) -> Grip {
        Grip::Resize(ResizeEdge { x, y })
    }

    #[test]
    fn the_top_strip_of_a_pane_moves_it_and_the_middle_is_body() {
        assert_eq!(grip_at(0.0, -50.0 + TITLE_BAR - 2.0), Some(Grip::Move));
        assert_eq!(grip_at(0.0, 30.0), Some(Grip::Body));
        assert_eq!(grip_at(500.0, 0.0), None);
    }

    #[test]
    fn a_background_pane_moves_from_anywhere_and_never_resizes() {
        let mut scene = test_scene();
        scene.panes[0].layer = 1;
        scene.panes[0].z = 1.0;
        let proj = scene.visible()[0].1;
        let at = |x: f32, y: f32| {
            let p = scene.camera.to_screen(Vec2::new(x, y), proj.scale);
            scene.grip(p).map(|(_, g)| g)
        };
        assert_eq!(at(0.0, 0.0), Some(Grip::Move));
        assert_eq!(at(100.0 - 1.0, 0.0), Some(Grip::Move));
        assert_eq!(at(0.0, 50.0 - 1.0), Some(Grip::Move));
        assert_eq!(at(100.0 + 2.0, 0.0), None);
    }

    #[test]
    fn a_point_just_outside_the_right_border_grabs_the_right_edge() {
        assert_eq!(
            grip_at(100.0 + RESIZE_GRIP - 1.0, 0.0),
            Some(edge(Some(Side::Max), None))
        );
        assert_eq!(
            grip_at(-100.0 + 2.0, 0.0),
            Some(edge(Some(Side::Min), None))
        );
        assert_eq!(grip_at(100.0 + RESIZE_GRIP + 2.0, 0.0), None);
    }

    #[test]
    fn near_a_corner_grabs_the_corner_on_both_sides() {
        assert_eq!(
            grip_at(100.0 + 2.0, -50.0 + 8.0),
            Some(edge(Some(Side::Max), Some(Side::Min)))
        );
        assert_eq!(
            grip_at(-100.0 + 8.0, 50.0 + 2.0),
            Some(edge(Some(Side::Min), Some(Side::Max)))
        );
    }

    #[test]
    fn resizing_from_the_left_keeps_the_right_edge_fixed() {
        let left = ResizeEdge {
            x: Some(Side::Min),
            y: None,
        };
        let (o, s) = resized(
            Vec2::new(0.0, 0.0),
            Vec2::new(300.0, 200.0),
            left,
            Vec2::new(-40.0, 25.0),
        );
        assert_eq!((o, s), (Vec2::new(-40.0, 0.0), Vec2::new(340.0, 200.0)));
    }

    #[test]
    fn shrinking_past_the_minimum_stops_without_moving_the_opposite_side() {
        let left = ResizeEdge {
            x: Some(Side::Min),
            y: None,
        };
        let (o, s) = resized(
            Vec2::new(0.0, 0.0),
            Vec2::new(300.0, 200.0),
            left,
            Vec2::new(500.0, 0.0),
        );
        assert_eq!(o.x + s.x, 300.0);
        assert_eq!(s.x, MIN_PANE.x);
        let bottom_right = ResizeEdge {
            x: Some(Side::Max),
            y: Some(Side::Max),
        };
        let (o, s) = resized(
            Vec2::new(0.0, 0.0),
            Vec2::new(300.0, 200.0),
            bottom_right,
            Vec2::new(-900.0, -900.0),
        );
        assert_eq!((o, s), (Vec2::new(0.0, 0.0), MIN_PANE));
    }

    #[test]
    fn a_spawned_pane_is_unique_and_on_top_of_its_layer() {
        let mut scene = test_scene();
        let new = || NewPane {
            title: "shell {id}".into(),
            lines: vec![(Tone::Green, "$ ".into())],
            size: NEW_PANE,
        };
        let id = scene.spawn(2, Vec2::new(300.0, 100.0), 0.5, new());
        assert_ne!(id, 3);
        let pane = scene.panes.last().unwrap();
        assert_eq!((pane.id, pane.layer, pane.z), (id, 2, 2.0));
        assert_eq!(pane.origin + pane.size * 0.5, Vec2::new(300.0, 100.0));
        assert_eq!(pane.shown_scale, 0.5);
        assert_eq!(pane.shown + pane.size * 0.25, Vec2::new(300.0, 100.0));
        assert_eq!(pane.title, format!("shell {id}"));
        assert_eq!(pane.size, NEW_PANE);
        assert_ne!(scene.spawn(2, Vec2::default(), 1.0, new()), id);
    }

    fn boxed(id: usize, layer: usize, x: f32, y: f32, w: f32, h: f32) -> Pane {
        Pane {
            id,
            title: String::new(),
            lines: vec![],
            origin: Vec2::new(x, y),
            size: Vec2::new(w, h),
            layer,
            z: layer as f32,
            shown: Vec2::new(x, y),
            shown_scale: 1.0,
        }
    }

    fn scene_of(panes: Vec<Pane>) -> Scene {
        Scene {
            panes,
            camera: Camera::default(),
        }
    }

    fn by_id(scene: &Scene, id: usize) -> &Pane {
        scene.panes.iter().find(|p| p.id == id).unwrap()
    }

    /// Clear space between two panes: negative when they overlap.
    fn clearance(a: &Pane, b: &Pane) -> f32 {
        let dx = (b.origin.x - (a.origin.x + a.size.x)).max(a.origin.x - (b.origin.x + b.size.x));
        let dy = (b.origin.y - (a.origin.y + a.size.y)).max(a.origin.y - (b.origin.y + b.size.y));
        dx.max(dy)
    }

    /// No two panes on the same layer come closer than the gap.
    fn assert_no_overlap(scene: &Scene) {
        for a in &scene.panes {
            for b in scene
                .panes
                .iter()
                .filter(|b| b.id > a.id && b.layer == a.layer)
            {
                let gap = clearance(a, b);
                assert!(
                    gap >= PANE_GAP - 0.1,
                    "panes {} and {} on layer {} are {gap} apart",
                    a.id,
                    b.id,
                    a.layer
                );
            }
        }
    }

    /// Every pane on `layer` rests against another, and the box around them
    /// is centered on the anchor.
    fn assert_gathered(scene: &Scene, layer: usize) {
        let on: Vec<&Pane> = scene.panes.iter().filter(|p| p.layer == layer).collect();
        for a in &on {
            let nearest = on
                .iter()
                .filter(|b| b.id != a.id)
                .map(|b| clearance(a, b))
                .fold(f32::INFINITY, f32::min);
            assert!(
                on.len() == 1 || nearest <= PANE_GAP + 0.1,
                "pane {} sits {nearest} from the cluster",
                a.id
            );
        }
        let lo = |f: fn(&Pane) -> f32| on.iter().map(|p| f(p)).fold(f32::INFINITY, f32::min);
        let hi = |f: fn(&Pane) -> f32| on.iter().map(|p| f(p)).fold(f32::NEG_INFINITY, f32::max);
        let middle = Vec2::new(
            (lo(|p| p.origin.x) + hi(|p| p.origin.x + p.size.x)) * 0.5,
            (lo(|p| p.origin.y) + hi(|p| p.origin.y + p.size.y)) * 0.5,
        ) - LAYER_ANCHOR;
        assert!(
            middle.x.abs() < 0.1 && middle.y.abs() < 0.1,
            "off center by {middle:?}"
        );
    }

    fn origins(scene: &Scene) -> Vec<Vec2> {
        scene.panes.iter().map(|p| p.origin).collect()
    }

    #[test]
    fn the_starting_scene_has_no_overlaps() {
        assert_no_overlap(&crate::seed::scene());
    }

    #[test]
    fn a_pane_dropped_far_away_stays_where_it_was_dropped() {
        let mut scene = crate::seed::scene();
        let id = scene.panes.iter().find(|p| p.layer == 0).unwrap().id;
        let far = Vec2::new(3000.0, 2500.0);
        scene.pane_mut(id).unwrap().origin = far;
        scene.settle(Focus::Released(id));
        assert_eq!(by_id(&scene, id).origin, far);
    }

    #[test]
    fn a_pane_dropped_on_another_steps_clear_by_the_gap_and_the_other_stays() {
        let mut scene = scene_of(vec![
            boxed(0, 0, -150.0, -100.0, 300.0, 200.0),
            boxed(1, 0, 100.0, -90.0, 300.0, 200.0),
        ]);
        scene.settle(Focus::Released(1));
        assert_eq!(by_id(&scene, 0).origin, Vec2::new(-150.0, -100.0));
        let gap = clearance(by_id(&scene, 0), by_id(&scene, 1));
        assert!((gap - PANE_GAP).abs() < 0.1, "{gap}");
    }

    #[test]
    fn a_pane_dropped_across_several_lands_clear_of_all_and_none_of_them_move() {
        let mut scene = scene_of(vec![
            boxed(0, 0, -400.0, -100.0, 300.0, 200.0),
            boxed(1, 0, 0.0, -100.0, 300.0, 200.0),
            boxed(2, 0, -250.0, -50.0, 300.0, 200.0),
        ]);
        scene.settle(Focus::Released(2));
        assert_eq!(by_id(&scene, 0).origin, Vec2::new(-400.0, -100.0));
        assert_eq!(by_id(&scene, 1).origin, Vec2::new(0.0, -100.0));
        assert_no_overlap(&scene);
    }

    fn right(scene: &mut Scene, id: usize, dx: f32, dy: f32) {
        let p = by_id(scene, id);
        let start = (p.origin, p.size);
        let edge = ResizeEdge {
            x: Some(Side::Max),
            y: Some(Side::Max),
        };
        scene.resize(id, start, edge, Vec2::new(dx, dy));
    }

    #[test]
    fn a_resized_edge_stops_a_gap_short_of_a_neighbour_without_pushing_it() {
        let mut scene = scene_of(vec![
            boxed(0, 0, 0.0, 0.0, 300.0, 200.0),
            boxed(1, 0, 400.0, 0.0, 300.0, 200.0),
        ]);
        right(&mut scene, 0, 500.0, 0.0);
        let (grown, neighbour) = (by_id(&scene, 0), by_id(&scene, 1));
        assert_eq!(neighbour.origin, Vec2::new(400.0, 0.0));
        let gap = clearance(grown, neighbour);
        assert!((gap - PANE_GAP).abs() < 0.1, "{gap}");
    }

    #[test]
    fn a_blocked_corner_still_slides_along_the_free_axis() {
        let mut scene = scene_of(vec![
            boxed(0, 0, 0.0, 0.0, 300.0, 200.0),
            boxed(1, 0, 400.0, 0.0, 300.0, 200.0),
        ]);
        right(&mut scene, 0, 500.0, 150.0);
        let grown = by_id(&scene, 0);
        assert_eq!(grown.size.y, 350.0);
        assert!(grown.size.x < 400.0 - PANE_GAP + 0.1);
        assert_no_overlap(&scene);
    }

    #[test]
    fn panes_clear_of_each_other_are_left_where_they_are() {
        let mut scene = crate::seed::scene();
        let before = origins(&scene);
        scene.settle(Focus::Rest);
        assert_eq!(origins(&scene), before);
    }

    #[test]
    fn gathering_pulls_a_scattered_layer_into_one_centered_cluster() {
        let mut scene = scene_of(vec![
            boxed(0, 0, -2000.0, -900.0, 300.0, 200.0),
            boxed(1, 0, 1500.0, 40.0, 420.0, 240.0),
            boxed(2, 0, 200.0, 1800.0, 250.0, 300.0),
            boxed(3, 0, 600.0, -1200.0, 500.0, 160.0),
            boxed(4, 0, -300.0, 300.0, 200.0, 200.0),
        ]);
        scene.gather(0);
        assert_no_overlap(&scene);
        assert_gathered(&scene, 0);
    }

    #[test]
    fn gathering_keeps_panes_on_the_side_they_came_from() {
        let mut scene = scene_of(vec![
            boxed(0, 0, -1500.0, 0.0, 300.0, 200.0),
            boxed(1, 0, 0.0, 0.0, 300.0, 200.0),
            boxed(2, 0, 1500.0, 0.0, 300.0, 200.0),
        ]);
        scene.gather(0);
        let x = |id| by_id(&scene, id).origin.x;
        assert!(
            x(0) < x(2),
            "the pane from the left stays left of the one from the right"
        );
    }

    #[test]
    fn a_gathered_pane_beside_two_windows_floats_into_the_nook_between_them() {
        // A tall window on the left, a wide one along the bottom to its right.
        let mut scene = scene_of(vec![
            boxed(0, 0, 0.0, 0.0, 300.0, 400.0),
            boxed(1, 0, 324.0, 324.0, 400.0, 200.0),
            boxed(2, 0, 500.0, -200.0, 300.0, 200.0),
        ]);
        scene.gather(0);
        let (left, bottom, loose) = (by_id(&scene, 0), by_id(&scene, 1), by_id(&scene, 2));
        let left_gap = loose.origin.x - (left.origin.x + left.size.x);
        let bottom_gap = bottom.origin.y - (loose.origin.y + loose.size.y);
        assert!((left_gap - PANE_GAP).abs() < 0.1, "left gap {left_gap}");
        assert!(
            (bottom_gap - PANE_GAP).abs() < 0.1,
            "bottom gap {bottom_gap}"
        );
    }

    #[test]
    fn gathering_packs_panes_tighter_than_a_row() {
        let mut scene = scene_of(
            (0..4)
                .map(|i| boxed(i, 0, i as f32 * 1500.0, 0.0, 300.0, 200.0))
                .collect(),
        );
        scene.gather(0);
        let reach = scene
            .panes
            .iter()
            .map(|p| {
                let c = p.origin + p.size * 0.5 - LAYER_ANCHOR;
                c.x.hypot(c.y)
            })
            .fold(0.0f32, f32::max);
        // In a row, the outer two would sit 1.5 widths plus gaps out (486).
        assert!(reach < 400.0, "farthest pane center is {reach} out");
        assert_gathered(&scene, 0);
    }

    #[test]
    fn a_lone_pane_gathers_onto_the_center_point() {
        let mut scene = scene_of(vec![boxed(0, 1, 900.0, -700.0, 300.0, 200.0)]);
        scene.gather(1);
        let p = by_id(&scene, 0);
        assert_eq!(p.origin + p.size * 0.5, LAYER_ANCHOR);
    }

    #[test]
    fn gathering_one_layer_leaves_the_others_alone_and_brings_the_view_home() {
        let mut scene = crate::seed::scene();
        let elsewhere = |s: &Scene| -> Vec<Vec2> {
            s.panes
                .iter()
                .filter(|p| p.layer != 0)
                .map(|p| p.origin)
                .collect()
        };
        let before = elsewhere(&scene);
        scene.camera.pan = Vec2::new(400.0, 200.0);
        scene.gather(0);
        assert_eq!(elsewhere(&scene), before);
        assert_gathered(&scene, 0);
        for _ in 0..240 {
            scene.tick(1.0 / 120.0);
        }
        assert_eq!(scene.camera.pan, LAYER_ANCHOR);
    }

    #[test]
    fn gathering_twice_moves_nothing_the_second_time() {
        let mut scene = crate::seed::scene();
        for layer in 0..LAYER_COUNT {
            scene.gather(layer);
            let before = origins(&scene);
            scene.gather(layer);
            for (p, b) in scene.panes.iter().zip(before) {
                let d = p.origin - b;
                assert!(
                    d.x.abs() < 0.1 && d.y.abs() < 0.1,
                    "pane {} crept {d:?}",
                    p.id
                );
            }
        }
    }

    #[test]
    fn panning_inside_the_layer_moves_one_to_one() {
        let mut scene = crate::seed::scene();
        scene.pan_by(Vec2::new(30.0, -20.0));
        assert_eq!(scene.camera.pan, Vec2::new(-30.0, 20.0));
    }

    #[test]
    fn panning_past_the_edge_stretches_less_the_further_it_goes() {
        let mut scene = crate::seed::scene();
        let edge = scene.pan_bounds().max.x;
        let mut steps = Vec::new();
        for _ in 0..40 {
            let before = scene.camera.pan.x;
            scene.pan_by(Vec2::new(-50.0, 0.0));
            steps.push(scene.camera.pan.x - before);
        }
        let over = scene.camera.pan.x - edge;
        assert!(over > 0.0, "it does stretch past the edge");
        assert!(over < 1000.0, "but far less than the 2000 swiped: {over}");
        assert!(steps.last() < steps.first(), "each step gives less");
    }

    #[test]
    fn an_over_panned_view_bounces_back_inside_the_edge() {
        let mut scene = crate::seed::scene();
        for _ in 0..20 {
            scene.pan_by(Vec2::new(-80.0, 80.0));
        }
        let b = scene.pan_bounds();
        assert!(scene.camera.pan.x > b.max.x && scene.camera.pan.y < b.min.y);
        for _ in 0..240 {
            scene.tick(1.0 / 120.0);
        }
        assert_eq!(scene.camera.pan, Vec2::new(b.max.x, b.min.y));
    }

    #[test]
    fn panes_on_different_layers_may_overlap() {
        let mut scene = scene_of(vec![
            boxed(0, 0, -150.0, -100.0, 300.0, 200.0),
            boxed(1, 1, -150.0, -100.0, 300.0, 200.0),
        ]);
        scene.settle(Focus::Rest);
        assert_eq!(by_id(&scene, 0).origin, by_id(&scene, 1).origin);
    }

    #[test]
    fn moving_a_pane_between_layers_leaves_neither_overlapping() {
        let mut scene = crate::seed::scene();
        let id = scene.panes.iter().find(|p| p.layer == 1).unwrap().id;
        scene.move_layer(id, LayerMove::Forward);
        assert_eq!(by_id(&scene, id).layer, 0);
        assert_no_overlap(&scene);
    }

    #[test]
    fn settled_panes_glide_to_their_new_spots() {
        let mut scene = scene_of(vec![
            boxed(0, 0, -150.0, -100.0, 300.0, 200.0),
            boxed(1, 0, -140.0, -90.0, 300.0, 200.0),
        ]);
        scene.settle(Focus::Rest);
        let moved = scene.panes.iter().find(|p| p.shown != p.origin).unwrap().id;
        scene.tick(1.0 / 120.0);
        let p = by_id(&scene, moved);
        assert_ne!(p.shown, p.origin, "it slides rather than jumps");
    }
}
