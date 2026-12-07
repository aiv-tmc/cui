# Font rasterization

CUI's optional `font_rasterizer` module converts a glyph index into an 8-bit
coverage bitmap using `fontdue`. It is enabled by the `software-renderer`
feature; the default `cui-core` build does not pull in a font implementation.

```toml
[dependencies]
cui-core = { version = "1.17", features = ["software-renderer"] }
```

```rust
use cui_core::{font_rasterizer::FontRasterizer, glyph_bitmap::GlyphBitmapAtlas};

let font = FontRasterizer::from_bytes(42, include_bytes!("DejaVuSans.ttf"))?;
let mut atlas = GlyphBitmapAtlas::new(1024, 1024, 1, 4, 4 * 1024 * 1024)?;
let (placement, metrics) = font.rasterize_into(&mut atlas, 36, 18.0)?
    .expect("the glyph has a visible bitmap");
println!("glyph at {},{}; advance {}", placement.x, placement.y, metrics.advance_width);
# Ok::<(), Box<dyn std::error::Error>>(())
```

The `glyph_id` is a font glyph index, not a Unicode scalar. `glyph_index` offers
a cmap lookup for simple one-character cases, but production text should use a
shaping engine and pass its glyph IDs from the same font face. `fontdue` performs rasterization
only; it does not provide HarfBuzz-grade shaping, bidi resolution, script
reordering, ligatures, kerning policy, or fallback-font selection. Supply
visual-order glyph IDs through `TextShaper` / `ShapedText` and use the returned
advances and offsets for placement.

Whitespace glyphs commonly have a zero-area bitmap. `rasterize_into` returns
`Ok(None)` for those glyphs; their advance still comes from the shaped run and
must not be discarded. For visible glyphs, the atlas insertion updates its dirty
rectangle, which can then be uploaded to the WGPU mirror.


## Feature selection in 1.18.0

Font rasterization is independent from the software renderer. Enable `cui-core/font-rasterizer` (or the facade feature `cui/font-rasterizer`) when an application needs `FontRasterizer` without CPU image rendering. The `software-renderer` feature continues to enable rasterization automatically for compatibility. The separate `cui-render-wgpu/font-rasterizer` feature forwards to `cui-core/font-rasterizer`; it is opt-in and does not change the backend's default dependency footprint.
