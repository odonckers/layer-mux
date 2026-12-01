mod haptics;
mod scene;
mod seed;

use std::time::Instant;

use gpui::{
    App, Bounds, Context, Hsla, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    PinchEvent, Pixels, Point, ScrollEvent, TitlebarOptions, TouchPhase, Window, WindowBounds,
    WindowOptions, canvas, div, fill, point, prelude::*, px, rgb, size,
};
use scene::{LAYER_COUNT, LayerMove, Scene, Tone, Vec2};

const MONO: &str = "Menlo";
const MENU_WIDTH: f32 = 200.0;
const MENU_ITEM_HEIGHT: f32 = 26.0;

struct Drag {
    pane: usize,
    /// Grab point relative to the pane origin, in world units.
    grab: Vec2,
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
    scene: Scene,
    drag: Option<Drag>,
    menu: Option<ContextMenu>,
    meter: FrameMeter,
    /// `LAYER_MUX_BENCH=1`: animate continuously and log frame rate to stderr.
    bench: bool,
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
        let Some(id) = self.scene.hit(screen) else {
            return;
        };
        self.scene.raise(id);
        let pane = self.scene.panes.iter().find(|p| p.id == id).unwrap();
        let scale = self.scene.camera.project(pane.z).map_or(1.0, |p| p.scale);
        let grab = self.scene.camera.to_world(screen, scale) - pane.origin;
        self.drag = Some(Drag { pane: id, grab });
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
        let Some(drag) = &self.drag else { return };
        if ev.pressed_button != Some(MouseButton::Left) {
            self.drag = None;
            return;
        }
        let screen = v(ev.position) - Self::center(window);
        let camera = self.scene.camera.clone();
        if let Some(pane) = self.scene.pane_mut(drag.pane) {
            let scale = camera.project(pane.z).map_or(1.0, |p| p.scale);
            pane.origin = camera.to_world(screen, scale) - drag.grab;
            cx.notify();
        }
    }

    fn on_scroll(&mut self, ev: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        let d = v(ev.delta.pixel_delta(px(16.0)));
        // Pan is measured on the camera's own layer, where scale is 1.
        self.scene.camera.pan = self.scene.camera.pan - d;
        self.menu = None;
        cx.notify();
    }

    fn on_pinch(&mut self, ev: &PinchEvent, _: &mut Window, cx: &mut Context<Self>) {
        let cam = &mut self.scene.camera;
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
        self.menu = None;
        cx.notify();
    }

    fn render_pane(
        &self,
        pane: &scene::Pane,
        proj: scene::Projection,
        c: Vec2,
    ) -> impl IntoElement {
        let s = proj.scale;
        let a = proj.alpha;
        let pos = c + self.scene.camera.to_screen(pane.origin, s);
        let dragging = self.drag.as_ref().is_some_and(|d| d.pane == pane.id);
        let menu_target = self.menu.as_ref().is_some_and(|m| m.pane == pane.id);
        let border = if dragging || menu_target {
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
        if moving || self.bench {
            window.request_animation_frame();
        }

        let c = Self::center(window);
        let camera = self.scene.camera.clone();

        div()
            .size_full()
            .relative()
            .overflow_hidden()
            .bg(rgb(0x000000))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_left_down))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::on_right_down))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _: &MouseUpEvent, _, cx| {
                if this.drag.take().is_some() {
                    cx.notify();
                }
            }))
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
            .children(self.scene.visible().into_iter().map(|(pane, proj)| self.render_pane(pane, proj, c)))
            .child(self.render_depth_gauge(cx))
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
