# CUI — Colibry User Interface

A small, document-driven UI engine written in Rust. Applications describe
their interface as a tree of [`Element`]s; CUI lays it out, routes input,
maintains widget state and emits a retained list of draw commands that any
renderer — CPU software, wgpu, or an external compositor — can turn into
pixels.

## Quickstart

```sh
cargo build                       # workspace: cui facade + cui-core + wgpu backend
cargo run --example render_png    # renders a demo UI to out.png (no GPU needed)
```

Everything else is a dependency-free `cargo run --example <name>`:

| Example | Shows |
| --- | --- |
| `render_png` | Headless rendering to a PNG file |
| `minimal` | The smallest possible CUI program |
| `application` | `Application` trait, actions, metadata |
| `keyboard` | Focus and key handling |
| `text-layout` | Text measurement and shaping hooks |
| `resources` | Images and resource loading |
| `declarative`, `declarative_runtime` | Declarative view macros |

## Repository layout

```
src/lib.rs                the `cui` facade crate (what apps depend on)
crates/cui-core/          engine: layout, input, a11y, draw lists, themes,
                          CPU software renderer (feature `software-renderer`)
crates/cui-render-wgpu/   wgpu backend for draw-command rasterization
examples/                 runnable demonstrations
docs/                     the CUI book (start at docs/00-quickstart.md)
docs/reference/           deep-dive technical notes
scripts/check.sh          fmt + check + clippy + test over the whole workspace
```

## Feature flags

| Feature | Effect |
| --- | --- |
| `software-renderer` (default) | CPU rasterizer + fontdue text shaping |
| `font-rasterizer` | Standalone glyph rasterization helpers |

## Documentation

The book lives in [`docs/`](docs/00-quickstart.md):

0. [Quickstart](docs/00-quickstart.md)
1. [Architecture](docs/01-architecture.md)
2. [Widgets, layout, styling](docs/02-widgets-and-layout.md)
3. [Writing an application](docs/03-application.md)
4. [Rendering](docs/04-rendering.md)
5. [Running inside ColibryShell](docs/05-colibryshell.md)

Reference notes: [architecture](docs/reference/ARCHITECTURE.md),
[platform support](docs/reference/PLATFORM.md),
[renderer conformance](docs/reference/RENDERER_CONFORMANCE.md),
[text & glyphs](docs/reference/FONT_RASTERIZATION.md),
[resources](docs/reference/RESOURCE_SYSTEM.md),
[style sheets](docs/reference/STYLE_SHEETS.md).

## Requirements

- Rust 1.78+ (workspace `rust-version`).
- The wgpu backend needs a Vulkan/Metal/DX12/GL-capable system; the software
  renderer needs nothing.

## License

Apache-2.0.
