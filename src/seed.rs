//! A hand-written starting scene. Later this is what an agent draws.

use crate::scene::{self, Camera, Pane, Scene, Tone, Vec2};

fn pane(
    id: usize,
    layer: usize,
    [x, y, w, h]: [f32; 4],
    title: &str,
    lines: &[(Tone, &str)],
) -> Pane {
    Pane {
        id,
        title: title.into(),
        lines: lines.iter().map(|(t, s)| (*t, s.to_string())).collect(),
        origin: Vec2::new(x, y),
        size: Vec2::new(w, h),
        layer,
        z: layer as f32,
        shown: Vec2::new(x, y),
        shown_scale: 1.0,
    }
}

pub fn scene() -> Scene {
    use Tone::*;
    let panes = vec![
        // Layer 0: what the agent wants you looking at right now.
        pane(
            0,
            0,
            [-560.0, -170.0, 470.0, 260.0],
            "agent · plan",
            &[
                (Cyan, "goal  wire pinch-to-layer on the canvas"),
                (Dim, "────────────────────────────────────"),
                (Green, "✓ read gpui PinchEvent"),
                (Green, "✓ model panes on discrete layers"),
                (Amber, "▸ radial menu for z-order"),
                (Dim, "  persist scene to disk"),
                (Dim, "  agent draw protocol"),
                (Plain, ""),
                (Plain, "next: verify the drag feels right"),
            ],
        ),
        pane(
            1,
            0,
            [120.0, -330.0, 420.0, 300.0],
            "htop",
            &[
                (Plain, "CPU [|||||||||||        41.2%]"),
                (Plain, "MEM [||||||||||||||| 9.81G/16G]"),
                (Dim, "  PID USER   CPU%  MEM%  CMD"),
                (Green, " 4421 owen   38.0   4.1  layer-mux"),
                (Plain, " 1180 owen    6.2   2.3  zed"),
                (Plain, "  903 root    2.1   0.4  WindowServer"),
                (Plain, " 3312 owen    0.8   1.0  cargo"),
                (Plain, "  227 root    0.3   0.1  launchd"),
                (Dim, "Load: 2.14 1.88 1.70   Up: 3d 4h"),
            ],
        ),
        // Layer 1: supporting work, one pinch away.
        pane(
            2,
            1,
            [-420.0, 120.0, 520.0, 240.0],
            "tail -f agent.log",
            &[
                (Dim, "12:20:56 INFO  session started"),
                (Plain, "12:20:57 INFO  tool=read path=src/scene.rs"),
                (Plain, "12:20:58 INFO  tool=edit path=src/main.rs"),
                (Amber, "12:21:03 WARN  pinch delta clamped"),
                (Red, "12:21:03 ERROR layer 7 out of range"),
                (Plain, "12:21:04 INFO  tool=bash cargo build"),
                (Green, "12:21:31 INFO  build ok (27.1s)"),
                (Plain, "12:21:32 INFO  layer 1 → 0 pane=3"),
            ],
        ),
        pane(
            3,
            1,
            [200.0, 60.0, 380.0, 220.0],
            "cargo build",
            &[
                (Green, "   Compiling gpui v0.2.2"),
                (Green, "   Compiling layer-mux v0.1.0"),
                (Amber, "warning: unused variable `dt`"),
                (Dim, "  --> src/main.rs:212:13"),
                (Green, "    Finished dev in 27.1s"),
            ],
        ),
        pane(
            4,
            1,
            [-100.0, -420.0, 300.0, 150.0],
            "note",
            &[
                (Plain, "Layers are attention, not tabs."),
                (Dim, "Front = now. Back = context."),
            ],
        ),
        // Layer 2: reference material.
        pane(
            5,
            2,
            [-700.0, -300.0, 560.0, 380.0],
            "src/scene.rs",
            &[
                (Cyan, "pub struct Camera {"),
                (Plain, "    pub pan: Vec2,"),
                (Plain, "    pub layer: usize,"),
                (Plain, "    pub z: f32,"),
                (Plain, "    pinch: f32,"),
                (Cyan, "}"),
                (Plain, ""),
                (Cyan, "impl Camera {"),
                (Plain, "    pub fn project(&self, z: f32)"),
                (Plain, "        -> Option<Projection>"),
                (Cyan, "}"),
            ],
        ),
        pane(
            6,
            2,
            [160.0, -180.0, 480.0, 300.0],
            "git log --oneline",
            &[
                (Amber, "9a11282 gpui: pinch on macOS"),
                (Amber, "4c07e1d radial menu sketch"),
                (Amber, "b19a3f0 depth gauge"),
                (Amber, "77d2e20 initial canvas"),
            ],
        ),
        pane(
            7,
            2,
            [-200.0, 260.0, 420.0, 200.0],
            "ssh sandbox",
            &[
                (Green, "[spindle@sandbox ~]$ ls"),
                (Plain, "repo  tarpd.log"),
                (Green, "[spindle@sandbox ~]$ tail -f tarpd.log"),
                (Plain, "INFO client connected id=390"),
                (Plain, "INFO client disconnected id=390"),
            ],
        ),
        // Layers 3-4: deep background.
        pane(
            8,
            3,
            [-600.0, -200.0, 700.0, 500.0],
            "docs · gpui",
            &[
                (Plain, "PinchEvent { position, delta, phase }"),
                (Dim, "delta > 0 zooms in"),
            ],
        ),
        pane(
            9,
            3,
            [300.0, -100.0, 500.0, 420.0],
            "metrics",
            &[
                (Green, "frames  120/s"),
                (Plain, "panes   12"),
                (Plain, "layers  5"),
            ],
        ),
        pane(
            10,
            4,
            [-400.0, -500.0, 900.0, 600.0],
            "archive",
            &[(Dim, "older sessions live back here")],
        ),
        pane(
            11,
            4,
            [600.0, 200.0, 500.0, 400.0],
            "scratch",
            &[(Dim, "…")],
        ),
    ];
    let mut scene = Scene {
        panes,
        camera: Camera::default(),
    };
    scene.settle(scene::Focus::Rest);
    scene
}
