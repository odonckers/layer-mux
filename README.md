# layer-mux

A three-dimensional multiplexer canvas. Panes sit on a fixed stack of depth layers instead of a flat grid. The layer you focus is full size, and layers behind it shrink toward a vanishing point and dim. Panning moves near layers faster than far ones, so the stack reads as depth.

This is a spike. It exists to try out how layered navigation looks and feels before anything else gets built on it.

## Controls

### Moving around

| Input | Action |
| --- | --- |
| Two-finger scroll | Pan the canvas in any direction. Far layers move less than near ones. Past the outermost pane the pan stretches like a rubber band and springs back |
| Pinch out / in | Dive to the next layer back / pull out to the previous one. Layers snap with a haptic tick; a short pinch springs back |
| Click a layer in the list on the right edge | Jump to that layer |
| Double-click a pane on another layer | Switch to its layer and put it on top there |

### Arranging panes

| Input | Action |
| --- | --- |
| Drag a pane's title bar | Move it on its layer and put it on top. It floats over other panes while held; let go over one and it lands in the nearest free spot, leaving the others where they are. Clicking the body only puts it on top |
| Drag an edge or corner of a pane | Resize it. An edge stops a gap short of a neighbouring pane instead of pushing it. Panes have a minimum size |
| Drag a pane on another layer from anywhere | Move it. Panes off the current layer have no resize edges, so they are easy to grab |
| Drag a pane to the right edge | The layer list breaks out into drop boxes. Drop on a box to send the pane to that layer at the position it had before the drag. Dropping on the current layer's box puts it back |
| Two-finger click (right-click) a pane | Open a menu: bring forward, send backward, bring to front, send to back |
| Click the four-tile button at the right end of the tray | Pack the current layer's panes as tightly as they go around the center point that every layer shares. Big panes go in first, small ones fill the nooks, and each leans toward the side it came from. The view glides back to that point |

Panes on the same layer never overlap; a gap always stays between them. Otherwise a pane stays wherever it is put. Panes on different layers overlap freely.

### Making panes

A tray at the bottom center holds miniature windows. Each one is the window it makes.

| Input | Action |
| --- | --- |
| Hover an item in the tray | It lifts |
| Drag an item out of the tray | It grows into a full window as you pull it up, and a fresh copy rises into its slot. Release to place the window there |
| Drag a new window to the right edge | The layer list breaks out into drop boxes. Drop on a box to put the window on that layer, centered in view |
| Release a held item over the tray | It goes back into its slot |

### Finding off-screen panes

A pane on the current layer that leaves the view leaves a marker on the window edge: a bar along the side it went off, or a dot in a corner. Markers that would overlap merge into one. As you pan or change layers, markers slide along the edge instead of popping in and out.

| Input | Action |
| --- | --- |
| Move the cursor near a marker | The marker grows into a box with its panes minified inside |
| Click a pane in that box, or the marker | Fly to that pane |

## Build

Requires macOS and Rust. `rust-toolchain.toml` pins the toolchain that GPUI's main branch needs, so `rustup` installs it on first build.

```sh
cargo run
```

GPUI comes from Zed's main branch because trackpad pinch events are not in the crates.io release. Metal shaders compile at launch (`runtime_shaders`), so the Xcode Metal toolchain is not required.

Dependencies build optimized even in dev builds, because unoptimized GPUI cannot hold 120 fps. To measure frame rate, run `LAYER_MUX_BENCH=1 cargo run`. The camera then animates on its own and prints fps once a second. The top-right corner always shows the last second's frame rate.

## Layout

- `src/scene.rs`: the model. Panes, layers, the camera, projection, pinch snapping, hit testing, and where edge markers go and how they group. No GPUI types.
- `src/markers.rs`: edge markers as sprites that travel along the window border. No GPUI types.
- `src/main.rs`: the GPUI view. Input handling, rendering, the context menu, the layer list and dock, the bottom tray, and the marker boxes.
- `src/seed.rs`: the starting scene.
- `src/haptics.rs`: the trackpad tick on a layer snap (macOS).

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT), at your option.

Unless you explicitly state otherwise, any contribution you intentionally submit for inclusion in this work, as defined in the Apache-2.0 license, is dual licensed as above, without any additional terms or conditions.
