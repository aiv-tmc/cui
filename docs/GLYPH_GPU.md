# GPU glyph atlas

CUI 1.13 introduced `cui_render_wgpu::GpuGlyphAtlas`, a GPU mirror for the CPU-side `cui_core::glyph_bitmap::GlyphBitmapAtlas`. It creates one `R8Unorm` texture per CPU page and uploads only dirty rectangles after the first full-page upload.

CUI 1.14 adds the standard texture/sampler binding interface:

```rust,ignore
let layout = GpuGlyphAtlas::create_bind_group_layout(device);
let mut gpu_atlas = GpuGlyphAtlas::new(1024, 1024)?;
gpu_atlas.sync_from_cpu(device, queue, &mut cpu_atlas)?;
let page_zero = gpu_atlas.create_bind_group(device, &layout, 0);
```

The bind group uses binding 0 for a filterable 2D R8 coverage texture and binding 1 for a linear clamp-to-edge sampler. A fragment shader can sample the red channel as glyph coverage and multiply it by the text color alpha. Atlas UVs are normalized by the host using the page dimensions returned by its own atlas configuration.

The first sync uploads complete pages so unused texels are transparent. Later syncs drain CPU dirty rectangles and upload only those regions. Clearing the CPU atlas changes its generation; the next sync discards old GPU pages and recreates them, preventing stale glyph pixels from surviving a reset.

This API does not yet perform font discovery, glyph rasterization, Unicode shaping, bidi processing, glyph-quad generation, or text draw-list expansion. It supplies the GPU resource binding primitives for an application-owned text pipeline; it is not a complete GPU text renderer.

Minimal WGSL sampling declaration:

```wgsl
@group(0) @binding(0) var glyph_coverage: texture_2d<f32>;
@group(0) @binding(1) var glyph_sampler: sampler;

fn sample_glyph(uv: vec2<f32>) -> f32 {
    return textureSample(glyph_coverage, glyph_sampler, uv).r;
}
```


## Shaped text handoff (1.16.0)

Use `cui_core::text::TextShaper` as the boundary to a platform shaping engine. The shaper returns `ShapedRun` values in visual painting order (which may differ from logical source order); glyphs inside each run must also be in visual painting order. Each glyph carries a UTF-8 byte `cluster`, `advance`, and `offset`. `ShapedText::new` validates source and cluster boundaries and rejects non-finite metrics. `positioned_glyphs(origin)` applies advances and offsets without reordering glyphs.

For mixed-direction paragraphs, resolve paragraph bidi and split the text into directionally homogeneous runs before constructing `ShapedText`. Core deliberately does not guess bidi order or perform fallback shaping.


## Font rasterization (1.17.0)

The optional `cui-core/software-renderer` feature exposes `font_rasterizer::FontRasterizer`. It rasterizes font glyph indices into R8 coverage and can insert them directly into `GlyphBitmapAtlas`. See [FONT_RASTERIZATION.md](FONT_RASTERIZATION.md). This does not implement shaping or bidi; glyph IDs and visual order still come from a matching `TextShaper`.


## Font rasterizer feature (1.18.0)

The `font_rasterizer` module is now gated by the dedicated `font-rasterizer` feature rather than `software-renderer`. GPU applications can enable glyph rasterization without enabling the software renderer or its image-decoding dependency. The software renderer continues to enable this feature transitively.
