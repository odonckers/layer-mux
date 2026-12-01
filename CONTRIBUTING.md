# Contributing

Thanks for your interest in layer-mux. It is an early spike, so the goal of most changes is to make the canvas look and feel better, not to add features.

## Scope

This repository holds the canvas and its desktop interaction: layers, the camera, panning, pinching, dragging, menus, and rendering. Open an issue before you start work that goes beyond that, such as persistence, networking, or a protocol for agents to draw panes.

## Setup

You need macOS with a Force Touch trackpad and `rustup`. The pinned toolchain in `rust-toolchain.toml` installs on the first build.

```sh
cargo run
```

The first build compiles GPUI from Zed's repository and takes a few minutes.

## Before you open a pull request

1. Run `cargo fmt`.
2. Run `cargo clippy` and fix every warning.
3. Run `cargo test`.
4. Run the app and use what you changed with the trackpad. Tests cannot tell you how a pinch feels.
5. If you changed rendering or animation, run `LAYER_MUX_BENCH=1 cargo run` for 10 seconds before and after your change. Put both outputs in the pull request. On a ProMotion display, steady state is 120 fps.

## Code guidelines

- Keep `src/scene.rs` free of GPUI types. Layer, camera, and pinch logic belongs there, so that it stays testable and so that something other than the UI can drive it later.
- Put tuning values in named constants at the top of `src/scene.rs`, each with a comment that says what it does to the feel.
- Write tests for what a user can observe, such as "a short pinch springs back", not for internal state.
- Keep the GPUI `rev` pinned. Update it in its own commit, and check pinch, scroll, and frame rate after the update.

## Commit messages

Use [Conventional Commits](https://www.conventionalcommits.org/en/v1.0.0/):

```
<type>(<optional scope>): <description>

<optional body>

<optional footer(s)>
```

- **Type**: `feat` for new behavior, `fix` for bugs, `perf` for speed, `refactor` for restructuring that does not change behavior, `docs`, `test`, `build` for Cargo and toolchain changes, `ci`, and `chore`.
- **Scope** (optional): the area you changed, for example `scene`, `input`, `menu`, `render`, `haptics`, or `deps`.
- **Description**: imperative mood, lowercase, no period at the end, 72 characters or fewer for the whole first line. Write "add layer list", not "Added layer list."
- **Body**: say why you made the change, and what it fixes or makes possible. The diff already shows what changed.
- **Breaking changes**: add `!` after the type or scope, and add a `BREAKING CHANGE:` footer that describes the change.
- Make one logical change per commit.

Examples:

```
feat(input): snap to the nearest layer when a pinch is released
fix(menu): close the context menu when the window loses focus
perf(render): round text sizes so glyph caches hit during zoom
build(deps): bump gpui to 1a2b3c4
```

## Pull requests

- Keep each pull request to one change.
- For an interaction change, attach a short screen recording. A reviewer can judge feel from a video faster than from the diff.
- Use a Conventional Commits title. Squash merges use it as the commit message.

## License

By contributing, you agree that your contributions are dual licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), as described in the README.
