mod haptics;
mod markers;
mod scene;
mod seed;

use std::collections::HashMap;
use std::time::Instant;

use gpui::{
    AnyElement, App, Bounds, Context, Hsla, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, PinchEvent, Pixels, Point, ScrollEvent, TitlebarOptions, TouchPhase, Window,
    WindowBounds, WindowOptions, canvas, div, fill, point, prelude::*, px, rgb, size,
};
use markers::{Border, Sprite, Sprites, Target};
use scene::{
    EdgeMarker, LAYER_COUNT, LayerMove, Marker, Rect, Scene, Tone, Vec2, cluster, ease, edge_marker,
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
    drag: Option<Drag>,
    menu: Option<ContextMenu>,
    meter: FrameMeter,
    /// `LAYER_MUX_BENCH=1`: animate continuously and log frame rate to stderr.
    bench: bool,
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
            self.drag = None;
            self.scene.camera.layer = layer;
            self.scene.raise(id);
            cx.notify();
            return;
        }
        let Some(id) = self.scene.hit(screen) else {
            return;
        };
        self.scene.raise(id);
        let pane = self.scene.panes.iter().find(|p| p.id == id).unwrap();
        let scale = self.scene.camera.project(pane.z).map_or(1.0, |p| p.scale);
        let grab = self.scene.camera.to_world(screen, scale) - pane.origin;
        self.drag = Some(Drag {
            pane: id,
            grab,
            start: pane.origin,
            over: None,
        });
        cx.notify();
    }

    fn on_right_down(&mut self, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let at = v(ev.position);
        self.drag = None;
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
        let Some(drag) = &mut self.drag else { return };
        if ev.pressed_button != Some(MouseButton::Left) {
            self.drag = None;
            return;
        }
        let c = Self::center(window);
        let screen = at - c;
        drag.over = (self.dock > 0.5)
            .then(|| dock_target(c * 2.0, self.dock, at))
            .flatten();
        let camera = self.scene.camera.clone();
        if let Some(pane) = self.scene.pane_mut(drag.pane) {
            let scale = camera.project(pane.z).map_or(1.0, |p| p.scale);
            pane.origin = camera.to_world(screen, scale) - drag.grab;
            pane.shown = pane.origin;
            cx.notify();
        }
    }

    /// Dropping on the dock sends the pane to that layer at its pre-drag spot.
    /// It glides there from exactly what was on screen at the drop: shrunk,
    /// under the cursor, at the depth of the layer it left.
    fn on_left_up(&mut self, ev: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(drag) = self.drag.take() else { return };
        let shrink = std::mem::replace(&mut self.shrink, 1.0);
        let Some(layer) = drag.over else {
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

    /// The canvas holds still while the context menu is open, like a native
    /// menu. macOS sends zero-delta scroll events as two fingers land on and
    /// lift off the trackpad, which a two-finger click does, so closing the
    /// menu on scroll closed it right after it opened.
    fn on_scroll(&mut self, ev: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.menu.is_some() {
            return;
        }
        let d = v(ev.delta.pixel_delta(px(16.0)));
        self.scene.camera.pan_by(d);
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
        let dragging = self.drag.as_ref().is_some_and(|d| d.pane == pane.id);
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
                    .px(px(6.0 * s))
                    .py(px(3.0 * s))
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
        let over = self.drag.as_ref().and_then(|d| d.over);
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

    /// Bench mode: pan steadily and bounce the camera through every layer.
    fn drive_bench(&mut self, settled: bool) {
        self.scene.camera.pan.x += 1.5;
        if settled {
            let cam = &mut self.scene.camera;
            let dir = if (cam.pan.x as i64 / 600) % 2 == 0 {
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
        let dragged = self.drag.as_ref().map(|d| d.pane);
        let groups = self.marker_groups(c);
        let mouse = v(window.mouse_position());
        let peeking = self.update_peeks(&groups, c, mouse, dt);
        let border = Border::new(Rect {
            min: Vec2::new(MARKER_INSET, MARKER_INSET),
            max: c * 2.0 - Vec2::new(MARKER_INSET, MARKER_INSET),
        });
        let targets = self.marker_targets(&groups, &border);
        let gliding = self.sprites.update(&targets, &border, dt);
        let near_dock = self.drag.is_some() && mouse.x > c.x * 2.0 - DOCK_REACH;
        let mut docking = ease(
            &mut self.dock,
            if near_dock { 1.0 } else { 0.0 },
            dt,
            DOCK_EASE,
        );
        let over_box = self.drag.as_ref().is_some_and(|d| d.over.is_some());
        let shrink_goal = if over_box {
            DOCK_SHRINK
        } else {
            1.0 - (1.0 - DOCK_NEAR_SHRINK) * self.dock
        };
        docking |= ease(&mut self.shrink, shrink_goal, dt, DOCK_EASE);
        if moving || peeking || docking || gliding || self.bench {
            window.request_animation_frame();
        }

        let camera = self.scene.camera.clone();

        div()
            .size_full()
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
            .child(
                div()
                    .absolute()
                    .left(px(16.0))
                    .right(px(16.0))
                    .bottom(px(12.0))
                    .flex()
                    .justify_between()
                    .font_family(MONO)
                    .text_size(px(10.0))
                    .text_color(rgb(0x5a5a5a))
                    .child("two-finger scroll  pan   ·   pinch  change layer   ·   drag  move   ·   right-click  layer menu")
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
                    drag: None,
                    menu: None,
                    meter: FrameMeter::new(),
                    bench,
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
