mod haptics;
mod markers;
mod scene;
mod seed;

use std::collections::HashMap;
use std::time::Instant;

use gpui::{
    AnyElement, App, Bounds, Context, CursorStyle, Hsla, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, PinchEvent, Pixels, Point, ScrollEvent, TitlebarOptions,
    TouchPhase, Window, WindowBounds, WindowOptions, canvas, div, fill, point, prelude::*, px, rgb,
    size,
};
use markers::{Border, Sprite, Sprites, Target};
use scene::{
    EdgeMarker, Focus, Grip, LAYER_COUNT, LayerMove, Marker, NEW_PANE, NewPane, Rect, ResizeEdge,
    Scene, Side, TITLE_BAR, Tone, Vec2, cluster, ease, edge_marker, resized,
};

const MONO: &str = "Menlo";
const MENU_WIDTH: f32 = 200.0;
const MENU_ITEM_HEIGHT: f32 = 26.0;
/// A drag this close to the right edge breaks the layer gauge out into drop boxes.
const DOCK_REACH: f32 = 240.0;
const DOCK_WIDTH: f32 = 170.0;
const DOCK_GAP: f32 = 10.0;
const DOCK_EASE: f32 = 18.0;
/// Dragged pane scale near the dock, and over one of its boxes.
const DOCK_NEAR_SHRINK: f32 = 0.75;
const DOCK_SHRINK: f32 = 0.35;
/// An edge bar spans this fraction of its pane's span along the edge.
const MARKER_LENGTH: f32 = 0.7;
/// Edge marker opacity at full strength.
const MARKER_BRIGHTNESS: f32 = 1.0;
/// Edge markers share the peek box's border color, so a box reads as growing
/// out of its marker.
const MARKER_COLOR: u32 = 0x5a5a5a;
/// Lightness of the marker grey and of the open box's fill.
const MARKER_LIGHTNESS: f32 = 0x5a as f32 / 255.0;
const BOX_LIGHTNESS: f32 = 0x0c as f32 / 255.0;
/// Edge markers sit this far inside the window edge.
const MARKER_INSET: f32 = 6.0;
/// A marker opens into its peek box once the cursor is this close to it.
const PEEK_RADIUS: f32 = 80.0;
/// How fast a marker grows into its peek box and shrinks back (1/s).
const PEEK_EASE: f32 = 20.0;
/// Markers closer than this merge into one group, led by the nearest pane.
const MARKER_CLUSTER_GAP: f32 = 16.0;
/// Largest each preview in a group of two or more is drawn, and their spacing.
const PEEK_GROUP_MAX: Vec2 = Vec2::new(140.0, 90.0);
const PEEK_GROUP_GAP: f32 = 8.0;
/// Largest a peek preview is drawn.
const PEEK_MAX: Vec2 = Vec2::new(200.0, 125.0);
/// Space between an open peek box and the window edge, and inside it around
/// its previews.
const PEEK_GAP: f32 = 4.0;
const PEEK_BOX_PAD: f32 = 16.0;

/// The tray is a solid panel at the bottom center, this tall.
const TRAY_HEIGHT: f32 = 52.0;
/// Gap between the tray and the window's bottom edge.
const TRAY_MARGIN: f32 = 14.0;
const TRAY_RADIUS: f32 = 14.0;
/// The tray never gets narrower than this, so one item doesn't look lost.
const TRAY_MIN_WIDTH: f32 = 160.0;
/// Space between the tray's ends and its row of items, and between items.
const TRAY_PAD: f32 = 36.0;
const SLOT_GAP: f32 = 14.0;
/// The gather button at the tray's right end: its side, and its distance
/// from the last item.
const GATHER_SIZE: f32 = 30.0;
const GATHER_GAP: f32 = 22.0;
/// An item is a miniature of its window at this scale of the window's size.
const TILE_SCALE: f32 = 0.2;
/// A resting item sits on the tray with its bottom this far above the tray's
/// bottom edge, so it pokes a little above the tray's top. More raises it.
const TILE_RAISE: f32 = 12.0;
/// How far an item rises when hovered, in px.
const TILE_LIFT: f32 = 10.0;
/// Corner radius of an item at miniature size; it squares off as the item
/// becomes the real window, which has no rounding.
const TILE_RADIUS: f32 = 5.0;
/// How fast items rise, settle and refill (1/s).
const SLOT_EASE: f32 = 18.0;
/// The held item reaches full window size this many px above the tray.
const SPAWN_RISE: f32 = 120.0;
/// How fast the held item grows toward the cursor's height (1/s); lower is softer.
const SPAWN_EASE: f32 = 16.0;
/// How fast a cancelled item flies back into its slot (1/s).
const HOME_EASE: f32 = 14.0;
/// The miniature's bars give way to the real title and lines as the item
/// passes this fraction of full size, over `CONTENT_FADE` more of it.
const CONTENT_FROM: f32 = 0.45;
const CONTENT_FADE: f32 = 0.15;
/// Placeholder bars in a miniature, in window units: left padding, thickness,
/// first bar's gap below the title strip, and the pitch between bars.
const ART_PAD: f32 = 24.0;
const ART_BAR: f32 = 20.0;
const ART_TOP: f32 = 24.0;
const ART_PITCH: f32 = 38.0;

/// Something the toolbar can pull out. Adding one means a variant here, its
/// `size`, `template` and `art`, and an entry in `TOOLS`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tool {
    Terminal,
}

const TOOLS: [Tool; 1] = [Tool::Terminal];

impl Tool {
    fn size(self) -> Vec2 {
        match self {
            Tool::Terminal => NEW_PANE,
        }
    }

    /// What dropping this tool makes.
    fn template(self) -> NewPane {
        match self {
            Tool::Terminal => NewPane {
                title: "shell {id}".into(),
                lines: vec![(Tone::Green, "$ ".into())],
                size: self.size(),
            },
        }
    }

    /// The miniature's stand-in for text: each bar's width as a fraction of
    /// the window, and its tone.
    fn art(self) -> [(f32, Tone); 3] {
        match self {
            Tool::Terminal => [(0.5, Tone::Green), (0.75, Tone::Cyan), (0.35, Tone::Dim)],
        }
    }
}

/// One toolbar slot.
#[derive(Clone, Copy, Default)]
struct Slot {
    /// -1 hidden inside the tray, 0 resting, 1 hovered.
    lift: f32,
}

/// An item flying back into its slot after a cancelled drag.
struct Homing {
    tool: Tool,
    /// The slot it lands in, kept empty until it does.
    slot: usize,
    /// Screen center of the item.
    center: Vec2,
    scale: f32,
}

/// One pointer gesture at a time.
enum Gesture {
    Move(Drag),
    Resize {
        pane: usize,
        edge: ResizeEdge,
        start_origin: Vec2,
        start_size: Vec2,
        /// Screen position where the grab began.
        start_mouse: Vec2,
    },
    /// Dragging a new window out of the toolbar.
    Spawn {
        tool: Tool,
        /// Cursor offset from the item's center, in window units, so the grab
        /// point stays under the cursor as the item grows.
        grab: Vec2,
        /// The layer dock box under the cursor, if any, as for a moved pane.
        over: Option<usize>,
    },
}

struct Drag {
    pane: usize,
    /// Grab point relative to the pane origin, in world units.
    grab: Vec2,
    /// Where the pane was when the drag began; a dock drop puts it back here.
    start: Vec2,
    /// The dock box under the cursor, if any.
    over: Option<usize>,
}

/// Screen rects of the layer dock's boxes at breakout progress `t`: at 0 they
/// sit where the layer gauge's rows are, at 1 they are full drop targets.
fn dock_rects(viewport: Vec2, t: f32) -> [Rect; LAYER_COUNT] {
    let n = LAYER_COUNT as f32;
    let stack = |w: f32, h: f32, gap: f32, right: f32| {
        let top = viewport.y / 2.0 - (n * h + (n - 1.0) * gap) / 2.0;
        let left = viewport.x - right - w;
        move |i: usize| Vec2::new(left, top + i as f32 * (h + gap))
    };
    let (sw, sh) = (70.0, 24.0);
    let (fw, fh) = (DOCK_WIDTH, ((viewport.y - 140.0) / n - DOCK_GAP).min(96.0));
    let from = stack(sw, sh, 2.0, 8.0);
    let to = stack(fw, fh, DOCK_GAP, 16.0);
    std::array::from_fn(|i| {
        let min = from(i) + (to(i) - from(i)) * t;
        let size = Vec2::new(sw + (fw - sw) * t, sh + (fh - sh) * t);
        Rect {
            min,
            max: min + size,
        }
    })
}

/// The dock box a cursor at `p` drops onto. The whole dock column counts,
/// including the gaps between boxes and the strip out to the window edge, and
/// picks the nearest box, so the target never flickers off between boxes.
fn dock_target(viewport: Vec2, t: f32, p: Vec2) -> Option<usize> {
    let rects = dock_rects(viewport, t);
    let column = Rect {
        min: Vec2::new(rects[0].min.x, rects[0].min.y - DOCK_GAP / 2.0),
        max: Vec2::new(viewport.x, rects[LAYER_COUNT - 1].max.y + DOCK_GAP / 2.0),
    };
    if !contains(&column, p) {
        return None;
    }
    let off = |r: &Rect| (p.y - (r.min.y + r.max.y) / 2.0).abs();
    (0..LAYER_COUNT).min_by(|&a, &b| off(&rects[a]).total_cmp(&off(&rects[b])))
}

/// Screen rects of the toolbar's tray, of each slot's item, and of the gather
/// button after them, with each item `lifts[i]` up: -1 hidden in the tray, 0
/// resting, 1 hovered. The tray is drawn over the items, so their tucked-in
/// part never shows. Drawing and hit testing both use this.
fn toolbar_layout(viewport: Vec2, lifts: &[f32]) -> (Rect, Vec<Rect>, Rect) {
    let sizes: Vec<Vec2> = TOOLS.iter().map(|t| t.size() * TILE_SCALE).collect();
    let items_row = sizes.iter().map(|s| s.x).sum::<f32>() + SLOT_GAP * (sizes.len() as f32 - 1.0);
    let row = items_row + GATHER_GAP + GATHER_SIZE;
    let width = (row + 2.0 * TRAY_PAD).max(TRAY_MIN_WIDTH);
    let tray_min = Vec2::new(
        (viewport.x - width) / 2.0,
        viewport.y - TRAY_MARGIN - TRAY_HEIGHT,
    );
    let tray = Rect {
        min: tray_min,
        max: tray_min + Vec2::new(width, TRAY_HEIGHT),
    };
    let mut x = tray.min.x + (width - row) / 2.0;
    let items = sizes
        .iter()
        .zip(lifts)
        .map(|(size, lift)| {
            // Refilling (lift below 0) rises from below the tray's bottom edge,
            // where the toolbar clips it.
            let rest = tray.max.y - TILE_RAISE - size.y;
            let y = mix(rest, tray.max.y, (-lift).max(0.0)) - TILE_LIFT * lift.max(0.0);
            let min = Vec2::new(x, y);
            x += size.x + SLOT_GAP;
            Rect {
                min,
                max: min + *size,
            }
        })
        .collect();
    let gather_min = Vec2::new(
        tray.min.x + (width - row) / 2.0 + items_row + GATHER_GAP,
        tray.min.y + (TRAY_HEIGHT - GATHER_SIZE) / 2.0,
    );
    let gather = Rect {
        min: gather_min,
        max: gather_min + Vec2::new(GATHER_SIZE, GATHER_SIZE),
    };
    (tray, items, gather)
}

/// The slot whose visible item is under `p`. The tray hides what it covers.
fn item_at(viewport: Vec2, lifts: &[f32], p: Vec2) -> Option<usize> {
    let (tray, items, _) = toolbar_layout(viewport, lifts);
    // A slot is its whole column: from the item's top, or where it rests when
    // that is higher, down through the tray, widened into half the gaps.
    let (_, rest, _) = toolbar_layout(viewport, &vec![0.0; lifts.len()]);
    items.iter().zip(&rest).position(|(r, rest)| {
        let column = Rect {
            min: Vec2::new(r.min.x - SLOT_GAP / 2.0, r.min.y.min(rest.min.y)),
            max: Vec2::new(r.max.x + SLOT_GAP / 2.0, tray.max.y),
        };
        contains(&column, p)
    })
}

/// How far a held item has grown for a cursor at height `mouse_y`, 0 (item
/// sized) at the tray's top to 1 (full window) `SPAWN_RISE` above it.
fn spawn_progress(tray_top: f32, mouse_y: f32) -> f32 {
    ((tray_top - mouse_y) / SPAWN_RISE).clamp(0.0, 1.0)
}

/// Scale of the held item at growth `grow`, where `full` is the scale of a
/// window on the camera layer.
fn held_scale(grow: f32, full: f32) -> f32 {
    mix(TILE_SCALE, full, grow)
}

/// Screen center of a held item: the grab point stays under the cursor.
fn held_center(mouse: Vec2, grab: Vec2, scale: f32) -> Vec2 {
    mouse - grab * scale
}

/// How much of the real window content shows at `scale`, 0 (miniature art) to 1.
fn content_mix(scale: f32, full: f32) -> f32 {
    ((scale / full - CONTENT_FROM) / CONTENT_FADE).clamp(0.0, 1.0)
}

fn resize_cursor(edge: ResizeEdge) -> CursorStyle {
    match (edge.x, edge.y) {
        (Some(_), None) => CursorStyle::ResizeLeftRight,
        (None, _) => CursorStyle::ResizeUpDown,
        (Some(Side::Min), Some(Side::Min)) | (Some(Side::Max), Some(Side::Max)) => {
            CursorStyle::ResizeUpLeftDownRight
        }
        _ => CursorStyle::ResizeUpRightDownLeft,
    }
}

fn mix_rgb(a: u32, b: u32, t: f32) -> Hsla {
    let ch = |shift: u32| {
        mix(
            ((a >> shift) & 0xff) as f32,
            ((b >> shift) & 0xff) as f32,
            t,
        )
    };
    rgb(((ch(16).round() as u32) << 16) | ((ch(8).round() as u32) << 8) | ch(0).round() as u32)
        .into()
}

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn contains(r: &Rect, p: Vec2) -> bool {
    p.x >= r.min.x && p.y >= r.min.y && p.x <= r.max.x && p.y <= r.max.y
}

struct ContextMenu {
    /// Window position of the menu's top-left corner.
    at: Vec2,
    pane: usize,
}

/// Menu rows; `None` draws a separator.
const MENU_ITEMS: [Option<(LayerMove, &str)>; 5] = [
    Some((LayerMove::Forward, "Bring forward")),
    Some((LayerMove::Backward, "Send backward")),
    None,
    Some((LayerMove::ToFront, "Bring to front")),
    Some((LayerMove::ToBack, "Send to back")),
];

/// Render-to-render intervals, summarized once a second.
struct FrameMeter {
    last_render: Instant,
    window_start: Instant,
    intervals: Vec<f32>,
    fps: f32,
    worst_ms: f32,
}

impl FrameMeter {
    fn new() -> Self {
        let now = Instant::now();
        Self {
            last_render: now,
            window_start: now,
            intervals: Vec::new(),
            fps: 0.0,
            worst_ms: 0.0,
        }
    }

    /// Records a frame and returns seconds since the previous one.
    fn frame(&mut self, bench: bool) -> f32 {
        let now = Instant::now();
        let dt = now.duration_since(self.last_render).as_secs_f32();
        self.last_render = now;
        // Gaps longer than this are idle time, not slow frames.
        if dt < 0.1 {
            self.intervals.push(dt);
        }
        if now.duration_since(self.window_start).as_secs_f32() >= 1.0 {
            if !self.intervals.is_empty() {
                let total: f32 = self.intervals.iter().sum();
                self.fps = self.intervals.len() as f32 / total;
                self.worst_ms = self.intervals.iter().fold(0.0f32, |a, b| a.max(*b)) * 1000.0;
                if bench {
                    eprintln!(
                        "fps {:.1}  worst {:.1}ms  frames {}",
                        self.fps,
                        self.worst_ms,
                        self.intervals.len()
                    );
                }
            }
            self.intervals.clear();
            self.window_start = now;
        }
        dt
    }
}

struct LayerCanvas {
    /// Edge markers on screen, which travel between their targets.
    sprites: Sprites,
    scene: Scene,
    gesture: Option<Gesture>,
    /// The pane part under the cursor while no gesture runs, for the cursor style.
    hover: Option<Grip>,
    /// The toolbar item under the cursor at the last move.
    hover_slot: Option<usize>,
    slots: [Slot; TOOLS.len()],
    /// Growth of the held item during a spawn drag, 0 (miniature) to 1 (full).
    spawn_grow: f32,
    /// A cancelled item on its way back into its slot.
    homing: Option<Homing>,
    menu: Option<ContextMenu>,
    meter: FrameMeter,
    /// `LAYER_MUX_BENCH=1`: animate continuously and log frame rate to stderr.
    bench: bool,
    /// Bench mode's running count, which drives its pan and layer steps.
    bench_clock: f32,
    /// Peek progress (0..1] per off-screen pane id, for panes being previewed.
    peeks: HashMap<usize, f32>,
    /// Layer dock breakout progress, 0 (gauge) to 1 (drop boxes).
    dock: f32,
    /// Scale applied to the dragged pane; below 1 while over the dock.
    shrink: f32,
}

/// A pane that is leaving or out of view, and its edge marker.
#[derive(Clone, Copy)]
struct OffscreenPane {
    id: usize,
    marker: Marker,
    proj: scene::Projection,
    /// Screen distance from the viewport center to the pane's center.
    distance: f32,
}

fn v(p: Point<Pixels>) -> Vec2 {
    Vec2::new(f32::from(p.x), f32::from(p.y))
}

/// Text sizes snap to half pixels so GPUI's text layout and glyph caches hit
/// across animation frames instead of re-shaping every line at a new size.
fn text_px(size: f32) -> Pixels {
    px((size * 2.0).round() / 2.0)
}

fn tone(t: Tone) -> Hsla {
    rgb(match t {
        Tone::Plain => 0xd4d4d4,
        Tone::Dim => 0x6e6e6e,
        Tone::Green => 0x7bd88f,
        Tone::Cyan => 0x6cc6d9,
        Tone::Amber => 0xe6b450,
        Tone::Red => 0xf07178,
    })
    .into()
}

impl LayerCanvas {
    fn center(window: &Window) -> Vec2 {
        let s = window.viewport_size();
        Vec2::new(f32::from(s.width) / 2.0, f32::from(s.height) / 2.0)
    }

    fn dragging(&self) -> Option<&Drag> {
        match &self.gesture {
            Some(Gesture::Move(d)) => Some(d),
            _ => None,
        }
    }

    /// Whether a window is being carried, moved or new, so the layer dock
    /// breaks out to take it.
    fn carrying(&self) -> bool {
        matches!(self.gesture, Some(Gesture::Move(_) | Gesture::Spawn { .. }))
    }

    /// The layer dock box a carried window would drop onto.
    fn dock_over(&self) -> Option<usize> {
        match &self.gesture {
            Some(Gesture::Move(d)) => d.over,
            Some(Gesture::Spawn { over, .. }) => *over,
            _ => None,
        }
    }

    /// The pane being moved or resized.
    fn active_pane(&self) -> Option<usize> {
        match &self.gesture {
            Some(Gesture::Move(d)) => Some(d.pane),
            Some(Gesture::Resize { pane, .. }) => Some(*pane),
            _ => None,
        }
    }

    /// Scale of a window on the camera layer: the size a held item grows to.
    fn full_scale(&self) -> f32 {
        self.scene
            .camera
            .project(self.scene.camera.layer as f32)
            .map_or(1.0, |p| p.scale)
    }

    fn lifts(&self) -> [f32; TOOLS.len()] {
        std::array::from_fn(|i| self.slots[i].lift)
    }

    fn on_left_down(&mut self, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // Menu items stop propagation, so reaching here with a menu open is an outside click.
        if self.menu.take().is_some() {
            cx.notify();
            return;
        }
        let screen = v(ev.position) - Self::center(window);
        // Double-clicking a pane on another layer moves to that layer, without
        // panning, and puts the pane on top of its layer.
        if ev.click_count >= 2
            && let Some(id) = self.scene.hit_visible(screen)
            && let Some(layer) = self
                .scene
                .panes
                .iter()
                .find(|p| p.id == id)
                .map(|p| p.layer)
            && layer != self.scene.camera.layer
        {
            self.gesture = None;
            self.scene.camera.layer = layer;
            self.scene.raise(id);
            cx.notify();
            return;
        }
        let viewport = Self::center(window) * 2.0;
        let (mouse, lifts) = (v(ev.position), self.lifts());
        if let Some(i) = item_at(viewport, &lifts, mouse) {
            let item = toolbar_layout(viewport, &lifts).1[i];
            let grab = (mouse - (item.min + item.max) * 0.5) * (1.0 / TILE_SCALE);
            self.gesture = Some(Gesture::Spawn {
                tool: TOOLS[i],
                grab,
                over: None,
            });
            // A fresh copy rises out of the tray, as the next one in a stack.
            self.slots[i].lift = -1.0;
            self.spawn_grow = 0.0;
            cx.notify();
            return;
        }
        // The tray covers whatever pane lies under it.
        if contains(&toolbar_layout(viewport, &lifts).0, mouse) {
            return;
        }
        let Some((id, grip)) = self.scene.grip(screen) else {
            return;
        };
        self.scene.raise(id);
        let pane = self.scene.panes.iter().find(|p| p.id == id).unwrap();
        let scale = self.scene.camera.project(pane.z).map_or(1.0, |p| p.scale);
        self.gesture = match grip {
            Grip::Move => Some(Gesture::Move(Drag {
                pane: id,
                grab: self.scene.camera.to_world(screen, scale) - pane.origin,
                start: pane.origin,
                over: None,
            })),
            Grip::Resize(edge) => Some(Gesture::Resize {
                pane: id,
                edge,
                start_origin: pane.origin,
                start_size: pane.size,
                start_mouse: screen,
            }),
            Grip::Body => None,
        };
        cx.notify();
    }

    fn on_right_down(&mut self, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let at = v(ev.position);
        self.gesture = None;
        self.menu = self.scene.hit(at - Self::center(window)).map(|pane| {
            self.scene.raise(pane);
            let vp = window.viewport_size();
            let height = MENU_ITEMS.len() as f32 * MENU_ITEM_HEIGHT + 12.0;
            ContextMenu {
                at: Vec2::new(
                    at.x.min(f32::from(vp.width) - MENU_WIDTH - 4.0),
                    at.y.min(f32::from(vp.height) - height - 4.0),
                ),
                pane,
            }
        });
        cx.notify();
    }

    fn on_move(&mut self, ev: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        // Near an edge the cursor drives the peek previews, so redraw.
        let at = v(ev.position);
        let max = Self::center(window) * 2.0;
        let edge = at.x.min(at.y).min(max.x - at.x).min(max.y - at.y);
        if edge < PEEK_RADIUS + MARKER_INSET || !self.peeks.is_empty() {
            cx.notify();
        }
        let c = Self::center(window);
        let screen = at - c;
        let Some(gesture) = &mut self.gesture else {
            let lifts = self.lifts();
            let slot = item_at(c * 2.0, &lifts, at);
            let on_tray = contains(&toolbar_layout(c * 2.0, &lifts).0, at);
            let hover = if slot.is_some() || on_tray {
                None
            } else {
                self.scene.grip(screen).map(|(_, g)| g)
            };
            if hover != self.hover || slot != self.hover_slot {
                self.hover = hover;
                self.hover_slot = slot;
                cx.notify();
            }
            return;
        };
        if ev.pressed_button != Some(MouseButton::Left) {
            let focus = match &self.gesture {
                Some(Gesture::Move(drag)) => Focus::Released(drag.pane),
                _ => Focus::Rest,
            };
            self.gesture = None;
            self.scene.settle(focus);
            cx.notify();
            return;
        }
        let dock_box = (self.dock > 0.5)
            .then(|| dock_target(c * 2.0, self.dock, at))
            .flatten();
        match gesture {
            Gesture::Move(drag) => {
                drag.over = dock_box;
                let camera = self.scene.camera.clone();
                if let Some(pane) = self.scene.pane_mut(drag.pane) {
                    let scale = camera.project(pane.z).map_or(1.0, |p| p.scale);
                    pane.origin = camera.to_world(screen, scale) - drag.grab;
                    pane.shown = pane.origin;
                }
            }
            Gesture::Resize {
                pane,
                edge,
                start_origin,
                start_size,
                start_mouse,
            } => {
                let camera = self.scene.camera.clone();
                if let Some(pane) = self.scene.pane_mut(*pane) {
                    let scale = camera.project(pane.z).map_or(1.0, |p| p.scale);
                    let delta = (screen - *start_mouse) * (1.0 / scale);
                    (pane.origin, pane.size) = resized(*start_origin, *start_size, *edge, delta);
                    pane.shown = pane.origin;
                }
            }
            Gesture::Spawn { over, .. } => *over = dock_box,
        }
        if let Some(held) = self.active_pane() {
            self.scene.settle(Focus::Held(held));
        }
        cx.notify();
    }

    /// Dropping on the dock sends the pane to that layer at its pre-drag spot.
    /// It glides there from exactly what was on screen at the drop: shrunk,
    /// under the cursor, at the depth of the layer it left.
    fn on_left_up(&mut self, ev: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(gesture) = self.gesture.take() else {
            return;
        };
        let drag = match gesture {
            Gesture::Move(drag) => drag,
            Gesture::Resize { .. } => {
                self.scene.settle(Focus::Rest);
                cx.notify();
                return;
            }
            Gesture::Spawn { tool, grab, over } => {
                self.finish_spawn(tool, grab, over, v(ev.position), Self::center(window));
                cx.notify();
                return;
            }
        };
        let shrink = std::mem::replace(&mut self.shrink, 1.0);
        let Some(layer) = drag.over else {
            self.scene.settle(Focus::Released(drag.pane));
            cx.notify();
            return;
        };
        let Some(pane) = self.scene.panes.iter().find(|p| p.id == drag.pane) else {
            return;
        };
        let camera = &self.scene.camera;
        let scale = camera.project(pane.z).map_or(1.0, |p| p.scale);
        let c = Self::center(window);
        let mouse = v(ev.position);
        let drawn = c + camera.to_screen(pane.origin, scale);
        let dropped = mouse + (drawn - mouse) * shrink;
        let shown = camera.to_world(dropped - c, scale);
        self.scene
            .send_to_layer(drag.pane, layer, drag.start, shown, shrink);
        cx.notify();
    }

    /// Released over the tray the spawn is cancelled and the item flies back
    /// to its slot. Anywhere else the new pane appears exactly where the item
    /// was drawn, at that size, and keeps growing. Dropped on a layer dock box,
    /// it then glides to that layer, centered in view there, as a moved pane
    /// dropped on the dock does.
    fn finish_spawn(&mut self, tool: Tool, grab: Vec2, over: Option<usize>, mouse: Vec2, c: Vec2) {
        let full = self.full_scale();
        let shrink = std::mem::replace(&mut self.shrink, 1.0);
        let scale = held_scale(self.spawn_grow, full) * shrink;
        let center = held_center(mouse, grab, scale);
        self.spawn_grow = 0.0;
        let (tray, _, _) = toolbar_layout(c * 2.0, &self.lifts());
        if contains(&tray, mouse)
            && let Some(slot) = TOOLS.iter().position(|t| *t == tool)
        {
            self.homing = Some(Homing {
                tool,
                slot,
                center,
                scale,
            });
            return;
        }
        let layer = self.scene.camera.layer;
        let world = self.scene.camera.to_world(center - c, full);
        let id = self
            .scene
            .spawn(layer, world, scale / full, tool.template());
        self.scene.raise(id);
        if let Some(target) = over
            && let Some(pane) = self.scene.panes.iter().find(|p| p.id == id)
        {
            let origin = self.scene.camera.pan - pane.size * 0.5;
            let (shown, shown_scale) = (pane.shown, pane.shown_scale);
            self.scene
                .send_to_layer(id, target, origin, shown, shown_scale);
        }
    }

    /// The canvas holds still while the context menu is open, like a native
    /// menu. macOS sends zero-delta scroll events as two fingers land on and
    /// lift off the trackpad, which a two-finger click does, so closing the
    /// menu on scroll closed it right after it opened.
    fn on_scroll(&mut self, ev: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.menu.is_some() {
            return;
        }
        let d = v(ev.delta.pixel_delta(px(16.0)));
        self.scene.pan_by(d);
        cx.notify();
    }

    fn on_pinch(&mut self, ev: &PinchEvent, _: &mut Window, cx: &mut Context<Self>) {
        let cam = &mut self.scene.camera;
        if self.menu.is_some() {
            cam.pinch_cancelled();
            return;
        }
        let snapped = match ev.phase {
            TouchPhase::Started | TouchPhase::Moved => cam.pinch_moved(ev.delta),
            TouchPhase::Ended => cam.pinch_ended(),
            TouchPhase::Cancelled => {
                cam.pinch_cancelled();
                false
            }
        };
        if snapped {
            haptics::snap();
        }
        cx.notify();
    }

    /// A pane drawn at `pos` with the given scale and opacity. `pos` is relative
    /// to the parent, which is the window for canvas panes.
    fn render_pane(
        &self,
        pane: &scene::Pane,
        pos: Vec2,
        s: f32,
        a: f32,
        highlight: bool,
    ) -> impl IntoElement {
        let dragging = self.active_pane() == Some(pane.id);
        let menu_target = self.menu.as_ref().is_some_and(|m| m.pane == pane.id);
        let border = if highlight || dragging || menu_target {
            rgb(0xb8b8b8)
        } else {
            rgb(0x4a4a4a)
        };

        div()
            .absolute()
            .left(px(pos.x))
            .top(px(pos.y))
            .w(px(pane.size.x * s))
            .h(px(pane.size.y * s))
            .overflow_hidden()
            .bg(Hsla::from(rgb(0x0a0a0a)).opacity(a.clamp(0.0, 1.0).powf(0.35)))
            .border(px(1.0))
            .border_color(Hsla::from(border).opacity(a))
            .font_family(MONO)
            .child(
                div()
                    .h(px(TITLE_BAR * s))
                    .flex()
                    .items_center()
                    .px(px(6.0 * s))
                    .bg(Hsla::from(rgb(0x141414)).opacity(a.clamp(0.0, 1.0).powf(0.35)))
                    .text_size(text_px(10.0 * s))
                    .text_color(tone(Tone::Dim).opacity(a))
                    .whitespace_nowrap()
                    .border_b(px(1.0))
                    .border_color(Hsla::from(rgb(0x2a2a2a)).opacity(a))
                    .child(format!("{}  · L{}", pane.title, pane.layer)),
            )
            .child(
                div()
                    .px(px(6.0 * s))
                    .py(px(4.0 * s))
                    .text_size(text_px(11.0 * s))
                    .line_height(text_px(15.0 * s))
                    .children(pane.lines.iter().map(|(t, line)| {
                        div()
                            .whitespace_nowrap()
                            .text_color(tone(*t).opacity(a))
                            .child(line.clone())
                    })),
            )
    }

    /// Markers for every pane on the current layer that is leaving or out of view.
    /// Markers for the panes on the current layer that are leaving or out of
    /// view, grouped where they would overlap. Each group is nearest-first, so
    /// its first pane is the one whose marker is drawn.
    fn marker_groups(&self, c: Vec2) -> Vec<Vec<OffscreenPane>> {
        let view = Rect {
            min: Vec2::new(MARKER_INSET, MARKER_INSET),
            max: c * 2.0 - Vec2::new(MARKER_INSET, MARKER_INSET),
        };
        let mut offscreen: Vec<OffscreenPane> = self
            .scene
            .visible()
            .into_iter()
            .filter(|(pane, _)| pane.layer == self.scene.camera.layer)
            .filter_map(|(pane, proj)| {
                let min = c + self.scene.camera.to_screen(pane.shown, proj.scale);
                let screen = Rect {
                    min,
                    max: min + pane.size * proj.scale,
                };
                let marker = edge_marker(screen, view)?;
                let center = (screen.min + screen.max) * 0.5 - c;
                Some(OffscreenPane {
                    id: pane.id,
                    marker,
                    proj,
                    distance: center.x.hypot(center.y),
                })
            })
            .collect();
        offscreen.sort_by(|a, b| a.distance.total_cmp(&b.distance));
        let shapes: Vec<EdgeMarker> = offscreen.iter().map(|m| m.marker.shape).collect();
        cluster(&shapes, MARKER_CLUSTER_GAP)
            .into_iter()
            .map(|group| group.into_iter().map(|i| offscreen[i]).collect())
            .collect()
    }

    /// The open peek box of a group, and where each of its previews sits:
    /// lined up along the marker's edge, in the order they lie along it.
    fn peek_box(&self, group: &[OffscreenPane], c: Vec2) -> (Rect, Vec<(usize, Vec2, f32)>) {
        let lead = &group[0];
        let dir = lead.marker.shape.dir();
        let view_max = c * 2.0 - Vec2::new(MARKER_INSET, MARKER_INSET);
        let max = if group.len() == 1 {
            PEEK_MAX
        } else {
            PEEK_GROUP_MAX
        };
        // Left and right edges (and corners) stack previews downward; top and
        // bottom edges line them up across.
        let vertical = dir.x != 0.0;
        let along = |p: Vec2| if vertical { p.y } else { p.x };
        let mut items: Vec<(usize, Vec2, f32, f32)> = group
            .iter()
            .filter_map(|m| {
                let pane = self.scene.panes.iter().find(|p| p.id == m.id)?;
                let scale = m
                    .proj
                    .scale
                    .min(max.x / pane.size.x)
                    .min(max.y / pane.size.y);
                Some((
                    m.id,
                    pane.size * scale,
                    scale,
                    along(m.marker.shape.midpoint()),
                ))
            })
            .collect();
        items.sort_by(|a, b| a.3.total_cmp(&b.3));
        let total = items.iter().map(|i| along(i.1)).sum::<f32>()
            + PEEK_GROUP_GAP * items.len().saturating_sub(1) as f32;
        let thickness = items
            .iter()
            .map(|i| if vertical { i.1.x } else { i.1.y })
            .fold(0.0, f32::max);
        let inset = MARKER_INSET + PEEK_GAP + PEEK_BOX_PAD;
        let lo = along(lead.marker.shape.midpoint()) - total / 2.0;
        let start = lo.clamp(
            inset,
            (along(view_max) - PEEK_GAP - PEEK_BOX_PAD - total).max(inset),
        );
        // The content strip's near side hugs the marker's edge.
        let cross = |dir: f32, max: f32| {
            if dir > 0.0 {
                max - PEEK_GAP - PEEK_BOX_PAD - thickness
            } else {
                inset
            }
        };
        let content_min = if vertical {
            Vec2::new(cross(dir.x, view_max.x), start)
        } else {
            Vec2::new(start, cross(dir.y, view_max.y))
        };
        let mut at = start;
        let placed = items
            .into_iter()
            .map(|(id, size, scale, _)| {
                let pos = if vertical {
                    Vec2::new(content_min.x + (thickness - size.x) / 2.0, at)
                } else {
                    Vec2::new(at, content_min.y + (thickness - size.y) / 2.0)
                };
                at += along(size) + PEEK_GROUP_GAP;
                (id, pos, scale)
            })
            .collect();
        let content = if vertical {
            Vec2::new(thickness, total)
        } else {
            Vec2::new(total, thickness)
        };
        let pad = Vec2::new(PEEK_BOX_PAD, PEEK_BOX_PAD);
        (
            Rect {
                min: content_min - pad,
                max: content_min + content + pad,
            },
            placed,
        )
    }

    /// Ease each group's peek: out while the cursor is near any of its markers,
    /// or over its open previews. Keyed by the group's lead pane. Returns
    /// whether any peek is still moving.
    fn update_peeks(
        &mut self,
        groups: &[Vec<OffscreenPane>],
        c: Vec2,
        mouse: Vec2,
        dt: f32,
    ) -> bool {
        let mut moving = false;
        let mut next = HashMap::new();
        for group in groups {
            let lead = group[0].id;
            let mut peek = self.peeks.get(&lead).copied().unwrap_or(0.0);
            let near_marker = group[0].marker.fade > 0.5
                && group
                    .iter()
                    .any(|m| m.marker.shape.distance(mouse) < PEEK_RADIUS);
            let over_previews = peek > 0.5 && contains(&self.peek_box(group, c).0, mouse);
            let goal = if near_marker || over_previews {
                1.0
            } else {
                0.0
            };
            moving |= ease(&mut peek, goal, dt, PEEK_EASE);
            if peek > 0.0 {
                next.insert(lead, peek);
            }
        }
        self.peeks = next;
        moving
    }

    /// The marker each group should show this frame, as a span of the border.
    fn marker_targets(&self, groups: &[Vec<OffscreenPane>], border: &Border) -> Vec<Target> {
        groups
            .iter()
            .map(|group| {
                let m = &group[0];
                let alpha = (MARKER_BRIGHTNESS
                    * m.proj.alpha.max(0.3)
                    * (1.2 - m.distance / 3000.0).clamp(0.35, 1.0)
                    * m.marker.fade)
                    .min(1.0);
                let half = match m.marker.shape {
                    EdgeMarker::Bar { from, to, .. } => {
                        let d = to - from;
                        d.x.hypot(d.y) * MARKER_LENGTH / 2.0
                    }
                    EdgeMarker::Dot { .. } => 0.0,
                };
                Target {
                    lead: m.id,
                    s: border.param(m.marker.shape.midpoint()),
                    half,
                    thick: (4.0 * m.proj.scale).clamp(2.0, 4.0),
                    alpha,
                }
            })
            .collect()
    }

    /// One marker sprite: a bar along the border, bent around a corner while
    /// it travels past one, or a dot when it has no length.
    fn render_sprite(
        &self,
        sprite: &Sprite,
        border: &Border,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        const HIT: f32 = 6.0;
        let lead = sprite.lead;
        // While its group peeks, the marker is drawn as the growing box instead.
        if lead.is_some_and(|id| self.peeks.contains_key(&id)) {
            return Vec::new();
        }
        let pad = if sprite.half < 0.5 {
            sprite.thick * 0.75
        } else {
            sprite.thick / 2.0
        };
        let color = Hsla::from(rgb(MARKER_COLOR)).opacity(sprite.alpha);
        border
            .pieces(sprite.s, sprite.half)
            .into_iter()
            .map(|(a, b)| {
                let min = Vec2::new(a.x.min(b.x), a.y.min(b.y));
                let max = Vec2::new(a.x.max(b.x), a.y.max(b.y));
                div()
                    .absolute()
                    .left(px(min.x - pad - HIT))
                    .top(px(min.y - pad - HIT))
                    .w(px(max.x - min.x + 2.0 * (pad + HIT)))
                    .h(px(max.y - min.y + 2.0 * (pad + HIT)))
                    .p(px(HIT))
                    .when_some(lead, |d, id| {
                        d.cursor_pointer().on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                this.menu = None;
                                this.scene.fly_to(id);
                                cx.notify();
                            }),
                        )
                    })
                    .child(div().size_full().rounded_full().bg(color))
                    .into_any_element()
            })
            .collect()
    }

    /// The marker's current rect on screen, so its peek box can grow out of it.
    fn marker_rect(&self, m: &OffscreenPane, border: &Border) -> Rect {
        let sprite = self.sprites.list.iter().find(|sp| sp.lead == Some(m.id));
        let (pieces, pad) = match sprite {
            Some(sp) => (border.pieces(sp.s, sp.half), sp.thick / 2.0),
            None => {
                let mid = m.marker.shape.midpoint();
                (vec![(mid, mid)], 2.0)
            }
        };
        let (mut min, mut max) = (pieces[0].0, pieces[0].0);
        for (a, b) in pieces {
            for p in [a, b] {
                min = Vec2::new(min.x.min(p.x), min.y.min(p.y));
                max = Vec2::new(max.x.max(p.x), max.y.max(p.y));
            }
        }
        Rect {
            min: min - Vec2::new(pad, pad),
            max: max + Vec2::new(pad, pad),
        }
    }

    /// A group's marker grown into a box, like a layer dock box, with its
    /// panes minified inside. The box grows out of the marker as the group
    /// peeks and shrinks back into it. Its panes sit still at their open
    /// positions and the growing box reveals them, so nothing re-lays out
    /// text while it animates. Clicking a preview flies to that pane.
    fn render_peeks(
        &self,
        group: &[OffscreenPane],
        c: Vec2,
        border: &Border,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let lead = group[0].id;
        let t = self.peeks.get(&lead).copied()?;
        let (open, items) = self.peek_box(group, c);
        let from = self.marker_rect(&group[0], border);
        let rect = Rect {
            min: from.min + (open.min - from.min) * t,
            max: from.max + (open.max - from.max) * t,
        };
        let size = rect.max - rect.min;
        let thick = (from.max.x - from.min.x).min(from.max.y - from.min.y);
        let content_alpha = ((t - 0.2) / 0.6).clamp(0.0, 1.0);
        // One object: the marker's grey outline stays throughout, and the fill
        // is the box's dark from the moment it opens until it has shrunk back
        // to the marker's own thickness. Only that last sliver turns grey.
        let marker_alpha = self
            .sprites
            .list
            .iter()
            .find(|sp| sp.lead == Some(lead))
            .map_or(MARKER_BRIGHTNESS, |sp| sp.alpha);
        let edge_alpha = marker_alpha + (1.0 - marker_alpha) * t;
        let darken = (t / 0.06).min(1.0);
        let fill = gpui::hsla(
            0.0,
            0.0,
            mix(MARKER_LIGHTNESS, BOX_LIGHTNESS, darken),
            mix(marker_alpha, 0.94, darken),
        );
        let previews = items.into_iter().filter_map(|(id, pos, scale)| {
            let pane = self.scene.panes.iter().find(|p| p.id == id)?;
            let at = pos - rect.min;
            let size = pane.size * scale;
            Some(
                div()
                    .id(("peek", id))
                    .absolute()
                    .left(px(at.x))
                    .top(px(at.y))
                    .w(px(size.x))
                    .h(px(size.y))
                    .cursor_pointer()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            this.menu = None;
                            this.scene.fly_to(id);
                            cx.notify();
                        }),
                    )
                    .child(self.render_pane(pane, Vec2::default(), scale, content_alpha, false)),
            )
        });
        Some(
            div()
                .id(("peek-box", lead))
                .absolute()
                .left(px(rect.min.x))
                .top(px(rect.min.y))
                .w(px(size.x))
                .h(px(size.y))
                .overflow_hidden()
                .rounded(px(thick / 2.0 + (8.0 - thick / 2.0) * t))
                .border(px(1.0))
                .border_color(Hsla::from(rgb(MARKER_COLOR)).opacity(edge_alpha))
                .bg(fill)
                .cursor_pointer()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        this.menu = None;
                        this.scene.fly_to(lead);
                        cx.notify();
                    }),
                )
                .when(content_alpha > 0.0, |d| d.children(previews))
                .into_any_element(),
        )
    }

    /// The layer gauge broken out into one drop box per layer.
    fn render_dock(&self, viewport: Vec2) -> impl IntoElement {
        let over = self.dock_over();
        let current = self.scene.camera.layer;
        let t = self.dock;
        div()
            .absolute()
            .size_full()
            .opacity(t)
            .font_family(MONO)
            .children(
                dock_rects(viewport, t)
                    .into_iter()
                    .enumerate()
                    .map(|(layer, r)| {
                        let hot = over == Some(layer);
                        let count = self.scene.panes.iter().filter(|p| p.layer == layer).count();
                        div()
                            .absolute()
                            .left(px(r.min.x))
                            .top(px(r.min.y))
                            .w(px(r.max.x - r.min.x))
                            .h(px(r.max.y - r.min.y))
                            .p(px(10.0 * t))
                            .flex()
                            .flex_col()
                            .justify_between()
                            .rounded(px(8.0))
                            .border(px(1.0))
                            .when(!hot, |d| d.border_dashed())
                            .border_color(if hot { rgb(0xe8e8e8) } else { rgb(0x4a4a4a) })
                            .bg(Hsla::from(rgb(if hot { 0x1f1f1f } else { 0x0c0c0c }))
                                .opacity(0.92))
                            .text_color(if hot { rgb(0xffffff) } else { rgb(0xa0a0a0) })
                            .child(
                                div()
                                    .text_size(px(16.0 * t.max(0.5)))
                                    .child(format!("L{layer}")),
                            )
                            .child(div().text_size(px(10.0)).text_color(rgb(0x6e6e6e)).child(
                                if layer == current {
                                    format!("current · {count}")
                                } else {
                                    format!("{count} panes")
                                },
                            ))
                    }),
            )
    }

    /// Clickable layer list on the right edge.
    fn render_depth_gauge(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let cam = &self.scene.camera;
        div()
            .absolute()
            .right(px(8.0))
            .top_0()
            .bottom_0()
            .flex()
            .flex_col()
            .justify_center()
            .gap(px(2.0))
            .font_family(MONO)
            .text_size(px(10.0))
            .children((0..LAYER_COUNT).map(|layer| {
                let closeness = 1.0 - (cam.z - layer as f32).abs().min(1.0);
                let count = self.scene.panes.iter().filter(|p| p.layer == layer).count();
                div()
                    .id(("layer", layer))
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(8.0))
                    .px(px(10.0))
                    .py(px(6.0))
                    .rounded(px(4.0))
                    .cursor_pointer()
                    .hover(|s| s.bg(Hsla::from(rgb(0xffffff)).opacity(0.06)))
                    .text_color(Hsla::from(rgb(0xffffff)).opacity(0.3 + 0.6 * closeness))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            this.menu = None;
                            this.scene.camera.layer = layer;
                            cx.notify();
                        }),
                    )
                    .child(format!("L{layer} ·{count}"))
                    .child(
                        div()
                            .h(px(2.0))
                            .w(px(14.0 + 22.0 * closeness))
                            .bg(Hsla::from(rgb(0xffffff)).opacity(0.2 + 0.7 * closeness)),
                    )
            }))
    }

    fn render_menu(&self, menu: &ContextMenu, cx: &mut Context<Self>) -> impl IntoElement {
        let pane_id = menu.pane;
        let layer = self
            .scene
            .panes
            .iter()
            .find(|p| p.id == pane_id)
            .map_or(0, |p| p.layer);
        div()
            .absolute()
            .left(px(menu.at.x))
            .top(px(menu.at.y))
            .w(px(MENU_WIDTH))
            .p(px(6.0))
            .rounded(px(8.0))
            .bg(rgb(0x1c1c1c))
            .border(px(1.0))
            .border_color(rgb(0x3a3a3a))
            .shadow_lg()
            .text_size(px(13.0))
            // Clicks on the menu's padding must not fall through to the canvas.
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .children(MENU_ITEMS.iter().enumerate().map(|(i, item)| {
                match *item {
                    None => div()
                        .my(px(4.0))
                        .h(px(1.0))
                        .bg(rgb(0x333333))
                        .into_any_element(),
                    Some((mv, label)) => {
                        let target = mv.target(layer);
                        let enabled = target != layer;
                        div()
                            .id(("menu", i))
                            .h(px(MENU_ITEM_HEIGHT))
                            .px(px(8.0))
                            .flex()
                            .items_center()
                            .justify_between()
                            .rounded(px(4.0))
                            .text_color(if enabled {
                                rgb(0xe6e6e6)
                            } else {
                                rgb(0x5a5a5a)
                            })
                            .when(enabled, |d| {
                                d.hover(|s| s.bg(rgb(0x2f6fe0)).text_color(rgb(0xffffff)))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                                            cx.stop_propagation();
                                            this.scene.move_layer(pane_id, mv);
                                            this.menu = None;
                                            cx.notify();
                                        }),
                                    )
                            })
                            .child(label)
                            .child(
                                div()
                                    .font_family(MONO)
                                    .text_size(px(10.0))
                                    .opacity(0.6)
                                    .child(format!("L{target}")),
                            )
                            .into_any_element()
                    }
                }
            }))
    }

    /// The bottom toolbar: items sitting on a solid tray, poking a little above
    /// it. Items are clipped at the tray's bottom edge, so a refilling item
    /// rises up out of the tray. One flying home is not clipped: it is set back
    /// down on the tray, into a slot whose copy has sunk away.
    fn render_toolbar(
        &self,
        tray: Rect,
        items: &[Rect],
        gather: Rect,
        homing: Option<impl IntoElement>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .absolute()
            .size_full()
            .child(
                div()
                    .absolute()
                    .left(px(tray.min.x))
                    .top(px(tray.min.y))
                    .w(px(tray.max.x - tray.min.x))
                    .h(px(tray.max.y - tray.min.y))
                    .rounded(px(TRAY_RADIUS))
                    .bg(rgb(0x161616))
                    .border(px(1.0))
                    .border_color(rgb(0x2e2e2e))
                    .shadow_lg(),
            )
            .child(self.render_gather(gather, cx))
            .child(
                div()
                    .absolute()
                    .left_0()
                    .top_0()
                    .w_full()
                    .h(px(tray.max.y))
                    .overflow_hidden()
                    .children(
                        items
                            .iter()
                            .zip(TOOLS)
                            .zip(self.slots)
                            .map(|((r, tool), slot)| {
                                self.render_item(tool, r.min, TILE_SCALE, 1.0, slot.lift.max(0.0))
                            }),
                    ),
            )
            .children(homing)
    }

    /// The tray's gather button: four tiles packed in a square. A click pulls
    /// the panes on the current layer into a cluster on the center point.
    fn render_gather(&self, at: Rect, cx: &mut Context<Self>) -> impl IntoElement {
        let tile = || {
            div()
                .size(px(7.0))
                .rounded(px(1.5))
                .bg(Hsla::from(rgb(0xffffff)).opacity(0.55))
        };
        let row = || div().flex().gap(px(3.0)).child(tile()).child(tile());
        div()
            .id("gather")
            .absolute()
            .left(px(at.min.x))
            .top(px(at.min.y))
            .size(px(at.max.x - at.min.x))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(3.0))
            .rounded(px(7.0))
            .cursor_pointer()
            .hover(|s| s.bg(Hsla::from(rgb(0xffffff)).opacity(0.08)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.menu = None;
                    let layer = this.scene.camera.layer;
                    this.scene.gather(layer);
                    cx.notify();
                }),
            )
            .child(row())
            .child(row())
    }

    /// A tool's window at any size, from the miniature in the tray to the real
    /// pane: one element that the bars of the miniature fade out of and the
    /// real title and lines fade into. `s` is its screen scale, `full` the
    /// scale of a finished window, and `hot` how bright its border is.
    fn render_item(&self, tool: Tool, pos: Vec2, s: f32, full: f32, hot: f32) -> impl IntoElement {
        let new = tool.template();
        let content = content_mix(s, full);
        let art = 1.0 - content;
        let strip = mix_rgb(0x222222, 0x141414, content);
        let title = new.titled(self.scene.next_id());
        let layer = self.scene.camera.layer;
        div()
            .absolute()
            .left(px(pos.x))
            .top(px(pos.y))
            .w(px(new.size.x * s))
            .h(px(new.size.y * s))
            .overflow_hidden()
            .rounded(px(TILE_RADIUS * art))
            .bg(mix_rgb(0x0e0e0e, 0x0a0a0a, content))
            .border(px(1.0))
            .border_color(mix_rgb(0x3a3a3a, 0xb8b8b8, hot))
            .font_family(MONO)
            .child(
                div()
                    .h(px(TITLE_BAR * s))
                    .flex()
                    .items_center()
                    .px(px(6.0 * s))
                    .bg(strip)
                    .text_size(text_px(10.0 * s))
                    .text_color(tone(Tone::Dim).opacity(content))
                    .whitespace_nowrap()
                    .border_b(px(1.0))
                    .border_color(mix_rgb(0x222222, 0x2a2a2a, content))
                    .when(content > 0.0, |d| d.child(format!("{title}  · L{layer}"))),
            )
            .when(content > 0.0, |d| {
                d.child(
                    div()
                        .px(px(6.0 * s))
                        .py(px(4.0 * s))
                        .text_size(text_px(11.0 * s))
                        .line_height(text_px(15.0 * s))
                        .children(new.lines.iter().map(|(t, line)| {
                            div()
                                .whitespace_nowrap()
                                .text_color(tone(*t).opacity(content))
                                .child(line.clone())
                        })),
                )
            })
            .when(art > 0.0, |d| {
                d.children(tool.art().into_iter().enumerate().map(|(i, (frac, t))| {
                    let top = TITLE_BAR + ART_TOP + ART_PITCH * i as f32;
                    div()
                        .absolute()
                        .left(px(ART_PAD * s))
                        .top(px(top * s))
                        .w(px((new.size.x - 2.0 * ART_PAD) * frac * s))
                        .h(px(ART_BAR * s))
                        .rounded(px(ART_BAR * s / 2.0))
                        .bg(tone(t).opacity(art * 0.8))
                }))
            })
    }

    /// Bench mode: pan steadily and bounce the camera through every layer.
    /// The pan sweeps side to side inside the layer's edges, since the rubber
    /// band would hold a steady drift at the edge.
    fn drive_bench(&mut self, settled: bool) {
        self.bench_clock += 1.5;
        let b = self.scene.pan_bounds();
        let sweep = (self.bench_clock / 400.0).sin() * 0.5 + 0.5;
        self.scene.camera.pan.x = b.min.x + (b.max.x - b.min.x) * sweep;
        if settled {
            let cam = &mut self.scene.camera;
            let dir = if (self.bench_clock as i64 / 600) % 2 == 0 {
                1
            } else {
                -1
            };
            cam.step(dir);
            if cam.z == cam.layer as f32 {
                cam.step(-dir);
            }
        }
    }
}

impl Render for LayerCanvas {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let dt = self.meter.frame(self.bench).min(1.0 / 20.0);
        let moving = self.scene.tick(dt);
        if self.bench {
            self.drive_bench(!moving);
        }
        let c = Self::center(window);
        let dragged = self.dragging().map(|d| d.pane);
        let groups = self.marker_groups(c);
        let mouse = v(window.mouse_position());
        let peeking = self.update_peeks(&groups, c, mouse, dt);
        let border = Border::new(Rect {
            min: Vec2::new(MARKER_INSET, MARKER_INSET),
            max: c * 2.0 - Vec2::new(MARKER_INSET, MARKER_INSET),
        });
        let targets = self.marker_targets(&groups, &border);
        let gliding = self.sprites.update(&targets, &border, dt);
        let near_dock = self.carrying() && mouse.x > c.x * 2.0 - DOCK_REACH;
        let mut docking = ease(
            &mut self.dock,
            if near_dock { 1.0 } else { 0.0 },
            dt,
            DOCK_EASE,
        );
        let over_box = self.dock_over().is_some();
        let shrink_goal = if over_box {
            DOCK_SHRINK
        } else {
            1.0 - (1.0 - DOCK_NEAR_SHRINK) * self.dock
        };
        docking |= ease(&mut self.shrink, shrink_goal, dt, DOCK_EASE);
        let viewport = c * 2.0;
        let full = self.full_scale();
        let held = match self.gesture {
            Some(Gesture::Spawn { tool, grab, .. }) => Some((tool, grab)),
            _ => None,
        };
        let over_slot = if self.gesture.is_none() {
            item_at(viewport, &self.lifts(), mouse)
        } else {
            None
        };
        let mut toolbar = false;
        // A slot stays empty for its item while that item is held over the
        // tray, about to be put back, or flying home: the fresh copy sinks.
        let tray_now = toolbar_layout(viewport, &self.lifts()).0;
        let putting_back = held
            .filter(|_| contains(&tray_now, mouse))
            .and_then(|(tool, _)| TOOLS.iter().position(|t| *t == tool));
        let homing_slot = self.homing.as_ref().map(|h| h.slot);
        for (i, slot) in self.slots.iter_mut().enumerate() {
            let goal = if homing_slot == Some(i) || putting_back == Some(i) {
                -1.0
            } else if over_slot == Some(i) {
                1.0
            } else {
                0.0
            };
            toolbar |= ease(&mut slot.lift, goal, dt, SLOT_EASE);
        }
        let (tray, items, gather) = toolbar_layout(viewport, &self.lifts());
        let grow_goal = if held.is_some() {
            spawn_progress(tray.min.y, mouse.y)
        } else {
            0.0
        };
        toolbar |= ease(&mut self.spawn_grow, grow_goal, dt, SPAWN_EASE);
        if let Some(h) = &mut self.homing {
            let rest = toolbar_layout(viewport, &[0.0; TOOLS.len()]).1[h.slot];
            let goal = (rest.min + rest.max) * 0.5;
            let moved = [
                ease(&mut h.center.x, goal.x, dt, HOME_EASE),
                ease(&mut h.center.y, goal.y, dt, HOME_EASE),
                ease(&mut h.scale, TILE_SCALE, dt, HOME_EASE),
            ];
            if moved.contains(&true) {
                toolbar = true;
            } else {
                // Landed exactly at rest: the slot takes over drawing it.
                self.slots[h.slot].lift = 0.0;
                self.homing = None;
                toolbar = true;
            }
        }
        if moving || peeking || docking || gliding || toolbar || self.bench {
            window.request_animation_frame();
        }

        let camera = self.scene.camera.clone();
        let cursor = match &self.gesture {
            Some(Gesture::Resize { edge, .. }) => resize_cursor(*edge),
            Some(_) => CursorStyle::Arrow,
            None => match self.hover {
                Some(Grip::Resize(edge)) if self.menu.is_none() => resize_cursor(edge),
                _ => CursorStyle::Arrow,
            },
        };
        let item_top_left =
            |tool: Tool, center: Vec2, scale: f32| center - tool.size() * (0.5 * scale);
        // Near the layer dock the held window shrinks toward the cursor like a
        // moved pane, keeping its content: it is a window, not a tray item.
        let held_item = held.map(|(tool, grab)| {
            let scale = held_scale(self.spawn_grow, full) * self.shrink;
            let pos = item_top_left(tool, held_center(mouse, grab, scale), scale);
            self.render_item(tool, pos, scale, full * self.shrink, 1.0)
        });
        let homing_item = self.homing.as_ref().map(|h| {
            let pos = item_top_left(h.tool, h.center, h.scale);
            self.render_item(h.tool, pos, h.scale, full, 1.0)
        });

        div()
            .size_full()
            .cursor(cursor)
            .relative()
            .overflow_hidden()
            .bg(rgb(0x000000))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_left_down))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::on_right_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_left_up))
            .on_mouse_move(cx.listener(Self::on_move))
            .on_scroll(cx.listener(Self::on_scroll))
            .on_pinch(cx.listener(Self::on_pinch))
            .child(
                canvas(|_, _, _| {}, move |bounds: Bounds<Pixels>, _, window, _| {
                    paint_dot_grids(&camera, bounds, window)
                })
                .absolute()
                .size_full(),
            )
            .children(
                self.scene
                    .visible()
                    .into_iter()
                    .filter(|(pane, _)| Some(pane.id) != dragged)
                    .map(|(pane, proj)| {
                        let pos = c + self.scene.camera.to_screen(pane.shown, proj.scale);
                        self.render_pane(pane, pos, proj.scale * pane.shown_scale, proj.alpha, false)
                    }),
            )
            .children(self.sprites.list.iter().flat_map(|sp| self.render_sprite(sp, &border, cx)))
            .children(groups.iter().filter_map(|g| self.render_peeks(g, c, &border, cx)))
            .child(
                div()
                    .absolute()
                    .size_full()
                    .opacity(1.0 - self.dock)
                    .child(self.render_depth_gauge(cx)),
            )
            .children((self.dock > 0.01).then(|| self.render_dock(c * 2.0)))
            // The dragged pane draws above everything, shrinking toward the
            // cursor while it is over the dock.
            .children(self.scene.visible().into_iter().find(|(pane, _)| Some(pane.id) == dragged).map(
                |(pane, proj)| {
                    let pos = c + self.scene.camera.to_screen(pane.shown, proj.scale);
                    let pos = mouse + (pos - mouse) * self.shrink;
                    self.render_pane(pane, pos, proj.scale * self.shrink, proj.alpha, false)
                },
            ))
            .child(self.render_toolbar(tray, &items, gather, homing_item, cx))
            .children(held_item)
            .child(
                div()
                    .absolute()
                    .left(px(16.0))
                    .right(px(16.0))
                    .top(px(12.0))
                    .flex()
                    .justify_between()
                    .font_family(MONO)
                    .text_size(px(10.0))
                    .text_color(rgb(0x5a5a5a))
                    .child("two-finger scroll  pan   ·   pinch  change layer   ·   drag title  move   ·   drag edge  resize   ·   drag from the tray  new window   ·   right-click  layer menu")
                    .child(format!("{:.0} fps  worst {:.1}ms", self.meter.fps, self.meter.worst_ms)),
            )
            .children(self.menu.as_ref().map(|m| self.render_menu(m, cx)))
    }
}

/// A faint dot grid per layer. Each layer's grid scales and shifts with its
/// own depth, so panning shows parallax between layers.
fn paint_dot_grids(camera: &scene::Camera, bounds: Bounds<Pixels>, window: &mut Window) {
    const SPACING: f32 = 36.0;
    let origin = v(bounds.origin);
    let c = origin + Vec2::new(f32::from(bounds.size.width), f32::from(bounds.size.height)) * 0.5;
    for layer in 0..LAYER_COUNT {
        let Some(proj) = camera.project(layer as f32) else {
            continue;
        };
        if proj.scale < 0.5 {
            continue;
        }
        let step = SPACING * proj.scale;
        let zero = c + camera.to_screen(Vec2::default(), proj.scale);
        let start_x = origin.x + (zero.x - origin.x).rem_euclid(step);
        let start_y = origin.y + (zero.y - origin.y).rem_euclid(step);
        let dot = 1.6 * proj.scale;
        let color = Hsla::from(rgb(0xffffff)).opacity(0.13 * proj.alpha);
        let mut y = start_y;
        while y < origin.y + f32::from(bounds.size.height) {
            let mut x = start_x;
            while x < origin.x + f32::from(bounds.size.width) {
                window.paint_quad(fill(
                    Bounds::new(point(px(x), px(y)), size(px(dot), px(dot))),
                    color,
                ));
                x += step;
            }
            y += step;
        }
    }
}

fn main() {
    let bench = std::env::var_os("LAYER_MUX_BENCH").is_some();
    gpui_platform::application().run(move |cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(1400.0), px(900.0)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("layer-mux".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            |_, cx| {
                cx.new(|_| LayerCanvas {
                    scene: seed::scene(),
                    menu: None,
                    gesture: None,
                    hover: None,
                    hover_slot: None,
                    slots: [Slot::default(); TOOLS.len()],
                    spawn_grow: 0.0,
                    homing: None,
                    meter: FrameMeter::new(),
                    bench,
                    bench_clock: 0.0,
                    peeks: HashMap::new(),
                    sprites: Sprites::default(),
                    dock: 0.0,
                    shrink: 1.0,
                })
            },
        )
        .unwrap();
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        cx.activate(true);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIEWPORT: Vec2 = Vec2::new(1400.0, 900.0);

    fn item(lift: f32) -> (Rect, Rect) {
        let (tray, items, _) = toolbar_layout(VIEWPORT, &[lift]);
        (tray, items[0])
    }

    #[test]
    fn a_resting_item_sits_on_the_tray_raised_off_its_bottom_and_pokes_above_it() {
        let (tray, rest) = item(0.0);
        assert!(rest.min.y < tray.min.y, "the top pokes above the tray");
        assert!(rest.max.y < tray.max.y, "raised off the tray's bottom");
        assert!(rest.max.y > tray.min.y, "it sits on the tray");
        assert!(tray.max.y <= VIEWPORT.y);
        assert!(tray.max.x - tray.min.x >= TRAY_MIN_WIDTH);
    }

    #[test]
    fn a_hovered_item_sits_higher_and_a_refilling_one_is_hidden() {
        let (tray, rest) = item(0.0);
        let (_, hovered) = item(1.0);
        let (_, hidden) = item(-1.0);
        assert!(hovered.min.y < rest.min.y);
        assert_eq!(hovered.max.x - hovered.min.x, rest.max.x - rest.min.x);
        assert!(hidden.min.y >= tray.max.y, "fully below the tray's bottom");
    }

    #[test]
    fn an_item_grabs_from_its_top_down_through_the_bottom_of_the_tray() {
        let (tray, rest) = item(0.0);
        let x = (rest.min.x + rest.max.x) / 2.0;
        let at = |y: f32| item_at(VIEWPORT, &[0.0], Vec2::new(x, y));
        assert_eq!(at(rest.min.y + 1.0), Some(0), "its top");
        assert_eq!(at(tray.max.y - 1.0), Some(0), "below it, in the tray");
        assert_eq!(at(rest.min.y - 4.0), None, "above it");
        assert_eq!(
            item_at(
                VIEWPORT,
                &[0.0],
                Vec2::new(tray.min.x + 2.0, tray.max.y - 4.0)
            ),
            None,
            "the tray's empty end"
        );
    }

    #[test]
    fn a_held_item_reaches_full_size_spawn_rise_above_the_tray() {
        let top = 800.0;
        assert_eq!(spawn_progress(top, top + 10.0), 0.0);
        assert_eq!(spawn_progress(top, top - SPAWN_RISE), 1.0);
        assert_eq!(spawn_progress(top, top - SPAWN_RISE * 3.0), 1.0);
        assert_eq!(held_scale(0.0, 0.8), TILE_SCALE);
        assert!((held_scale(1.0, 0.8) - 0.8).abs() < 1e-6);
    }

    #[test]
    fn the_grab_point_stays_under_the_cursor_as_the_item_grows() {
        let mouse = Vec2::new(700.0, 500.0);
        let grab = Vec2::new(40.0, -20.0);
        for scale in [TILE_SCALE, 0.5, 1.0] {
            let center = held_center(mouse, grab, scale);
            assert_eq!(center + grab * scale, mouse);
        }
    }

    #[test]
    fn dropping_spawns_centered_where_the_item_was_drawn() {
        let mut scene = seed::scene();
        let c = VIEWPORT * 0.5;
        let full = scene
            .camera
            .project(scene.camera.layer as f32)
            .unwrap()
            .scale;
        let scale = held_scale(0.4, full);
        let center = held_center(Vec2::new(600.0, 300.0), Vec2::new(30.0, 10.0), scale);
        let world = scene.camera.to_world(center - c, full);
        let layer = scene.camera.layer;
        let id = scene.spawn(layer, world, scale / full, Tool::Terminal.template());
        let (pane, proj) = scene
            .visible()
            .into_iter()
            .find(|(p, _)| p.id == id)
            .unwrap();
        let drawn = pane.size * (proj.scale * pane.shown_scale);
        let top_left = c + scene.camera.to_screen(pane.shown, proj.scale);
        let drawn_center = top_left + drawn * 0.5;
        assert!((drawn_center.x - center.x).abs() < 0.01);
        assert!((drawn_center.y - center.y).abs() < 0.01);
        assert!((drawn.x - Tool::Terminal.size().x * scale).abs() < 0.01);
    }

    #[test]
    fn the_gather_button_sits_in_the_tray_clear_of_every_item() {
        let (tray, items, gather) = toolbar_layout(VIEWPORT, &[0.0; TOOLS.len()]);
        assert!(contains(&tray, gather.min) && contains(&tray, gather.max));
        for item in items {
            assert!(gather.min.x >= item.max.x + SLOT_GAP, "{item:?} {gather:?}");
        }
    }

    #[test]
    fn real_content_fades_in_only_once_the_item_is_well_grown() {
        assert_eq!(content_mix(TILE_SCALE, 1.0), 0.0);
        assert_eq!(content_mix(CONTENT_FROM, 1.0), 0.0);
        assert_eq!(content_mix(1.0, 1.0), 1.0);
    }

    #[test]
    fn the_gap_between_dock_boxes_still_targets_the_nearest_box() {
        let viewport = Vec2::new(1400.0, 900.0);
        let rects = dock_rects(viewport, 1.0);
        let x = (rects[1].min.x + rects[1].max.x) / 2.0;
        let gap = Vec2::new(x, rects[1].max.y + DOCK_GAP * 0.4);
        assert_eq!(dock_target(viewport, 1.0, gap), Some(1));
        let edge_strip = Vec2::new(viewport.x - 2.0, (rects[3].min.y + rects[3].max.y) / 2.0);
        assert_eq!(dock_target(viewport, 1.0, edge_strip), Some(3));
        let left_of_dock = Vec2::new(rects[2].min.x - 20.0, rects[2].min.y);
        assert_eq!(dock_target(viewport, 1.0, left_of_dock), None);
    }
}
