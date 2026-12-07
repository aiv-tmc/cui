# Rendering

## CPU software renderer (`software-renderer` feature, on by default)

`cui::software::SoftwareRenderer` rasterizes a `DrawList` into an RGBA8 buffer:

```rust
let mut renderer = cui::software::SoftwareRenderer::with_font_bytes(font)?;
let pixels = renderer.render_rgba(Size { width: w, height: h }, &draw_list);
```

- `with_font_bytes` parses a TTF/OTF for text runs (48 KB Noto Sans subset
  works well); `without_font()` renders text as blank boxes.
- Images are registered per `DrawCommand::Image` name via `register_image`.

## GPU backend (`cui-render-wgpu`)

`cui::render_wgpu::WgpuRenderer::new(window).await` creates a wgpu-backed
renderer drawing directly to a `winit` window. It implements rounded
rectangles, grain/frosted materials and clipping; text and images are
composited by the host (ColibryShell draws text through its own glyph
atlas). Conformance notes: `docs/reference/RENDERER_CONFORMANCE.md`.

## Custom backends

A renderer only needs to walk `DrawList.commands` and handle each
`DrawCommand` variant — see `docs/reference/ARCHITECTURE.md` for the list
and coordinate conventions (y-down, logical pixels).
