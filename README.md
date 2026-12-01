# layer-mux

A three-dimensional multiplexer canvas. Panes sit on a fixed stack of depth layers instead of a flat grid. The layer you focus is full size, and layers behind it shrink toward a vanishing point and dim. Panning moves near layers faster than far ones, so the stack reads as depth.

This is a spike. It exists to try out how layered navigation looks and feels before anything else gets built on it.

## Controls

| Input | Action |
| --- | --- |
| Two-finger scroll | Pan the canvas in any direction |
| Pinch out / in | Dive to the next layer back / pull out to the previous one. Layers snap with a haptic tick; a small pinch springs back |
| Click a layer on the right edge | Jump to that layer |
| Click and drag a pane | Move it on its layer |
| Two-finger click (right-click) a pane | Open a menu: bring forward, send backward, bring to front, send to back |

## Build

Requires macOS and Rust. `rust-toolchain.toml` pins the toolchain that GPUI's main branch needs, so `rustup` installs it on first build.

```sh
cargo run
```

GPUI comes from Zed's main branch because trackpad pinch events are not in the crates.io release. Metal shaders compile at launch (`runtime_shaders`), so the Xcode Metal toolchain is not required.

Dependencies build optimized even in dev builds, because unoptimized GPUI cannot hold 120 fps. To measure frame rate, run `LAYER_MUX_BENCH=1 cargo run`. The camera then animates on its own and prints fps once a second. The bottom-right corner always shows the last second's frame rate.

## Layout

- `src/scene.rs`: the model. Panes, layers, the camera, projection, pinch snapping, and hit testing. No GPUI types.
- `src/main.rs`: the GPUI view. Input handling, rendering, the context menu, and the layer list.
- `src/seed.rs`: the starting scene.
- `src/haptics.rs`: the trackpad tick on a layer snap (macOS).

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT), at your option.

Unless you explicitly state otherwise, any contribution you intentionally submit for inclusion in this work, as defined in the Apache-2.0 license, is dual licensed as above, without any additional terms or conditions.
