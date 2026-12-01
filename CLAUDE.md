# layer-mux

A spike of a three-dimensional multiplexer canvas in GPUI. Panes live on five snapping depth layers drawn in perspective. The user pans with two fingers, pinches between layers, drags panes, and moves them between layers. The goal is to judge how layered navigation looks and feels, so interaction feel matters more than features.

This repository is public. Keep it to the canvas and its desktop interaction. Agent protocols, persistence, and networking belong elsewhere unless the user asks for them here.

## Commands

```sh
cargo run                         # launch the app
cargo test                        # model and layout tests
cargo clippy --all-targets        # must be warning-free
cargo fmt
LAYER_MUX_BENCH=1 cargo run       # camera animates on its own; prints fps each second
```

- `rust-toolchain.toml` pins Rust 1.100, which GPUI's main branch needs.
- GPUI is a git dependency on Zed's repository at a pinned `rev`. The crates.io release has no `PinchEvent`. Update the rev only in its own commit, then check pinch, scroll, and frame rate.
- `runtime_shaders` compiles Metal shaders at launch, so builds need no Xcode Metal toolchain.
- Dependencies build at `opt-level = 3` even in dev. Unoptimized GPUI holds only about 80 fps.
- `cargo test` and `cargo clippy` do not rebuild the app binary. Run `cargo build` before relaunching `target/debug/layer-mux`.

## Layout

- `src/scene.rs`: the model. Panes, layers, camera, projection, pinch detent, hit testing, edge-marker geometry, and marker clustering. No GPUI types.
- `src/markers.rs`: edge markers as sprites that travel along the window border. No GPUI types.
- `src/main.rs`: the GPUI view. Input, rendering, context menu, layer list and dock, peek boxes, and the frame meter.
- `src/seed.rs`: the starting scene.
- `src/haptics.rs`: the trackpad tick on a layer snap (macOS).

Keep logic that can be tested out of GPUI types and put it in `scene.rs` or `markers.rs`, then test it there. `main.rs` holds only screen layout and drawing. A layout rule that both drawing and hit testing need, such as `dock_rects` or `peek_box`, lives in one function that both call.

## Conventions

- Tuning values are named constants at the top of their file, each with a comment that says what it does to the feel. When the user asks for a feel change, change the constant and name it in the reply.
- Animated values ease toward a goal with `scene::ease` each frame, and `render` calls `request_animation_frame` while anything still moves. Panes keep both a real position (`origin`, `layer`) and a drawn one (`shown`, `shown_scale`, `z`).
- Tests assert what a user would see, for example "a short pinch springs back". Bug fixes get a regression test when the logic can be reached without GPUI.
- Commit messages follow Conventional Commits. `CONTRIBUTING.md` has the types, scopes, and rules.
- Commit and push only when the user asks. "Commit" does not mean push. When the user asks for one commit per feature and the changes are mixed in one file, split them so that each commit builds and passes its tests.

## Verifying changes

- Run `cargo fmt`, `cargo clippy --all-targets`, and `cargo test` before reporting a change.
- After a change to rendering or animation, run the benchmark for about 10 seconds. If the frame rate dropped, benchmark the last commit right after it, under the same conditions, before you blame the change. Machine load alone moves the result between about 114 and 120 fps on the 120 Hz display.
- The benchmark does not move the mouse, so it does not measure hover, drag, or dock animations.
- This environment cannot take screenshots or produce trackpad input. Launch the app, then tell the user plainly what you could not check yourself.

## Gotchas

- When fingers land on or lift off the trackpad, macOS sends scroll events with no movement, and GPUI passes them on. A two-finger click produces them. Never close UI on any scroll event. Scroll and pinch are ignored while the context menu is open.
- Text sizes go through `text_px`, which rounds to half pixels. Continuously changing text sizes miss GPUI's text caches and drop frames.
- An animating container should reveal still content, not scale it. The peek box clips previews that stay at their final positions, so no text is re-laid out mid-animation.
- rustfmt leaves very long method chains unformatted. Before you edit a chain by exact text match, read its current form.
