# Glyph atlas allocation

`cui_core::glyph_atlas` contains backend-neutral placement metadata for rasterized font glyphs. It deliberately does not depend on a font engine, image crate, WGPU, or a window system.

## Single page

`GlyphAtlas` packs glyph rectangles into one page using deterministic shelf packing. `GlyphKey` identifies a rasterization by font ID, glyph ID, and size in 1/64 logical-pixel units. `GlyphPlacement` contains pixel coordinates and normalized UV bounds.

An insertion is transactional: if a glyph does not fit, the allocator state is unchanged. This matters when a caller tries a large glyph and then retries with a smaller rasterization or chooses another page.

## Multiple pages

`GlyphAtlasSet` manages a fixed-size collection of pages:

```rust
use cui_core::glyph_atlas::{GlyphAtlasSet, GlyphKey};

let mut atlases = GlyphAtlasSet::new(1024, 1024, 1, 8)?;
let placement = atlases.insert(
    GlyphKey { font_id: 1, glyph_id: 42, pixel_size_64: 18 * 64 },
    20,
    24,
)?;

// `placement.page` selects the renderer-owned texture page.
// `placement.uv` selects the glyph bitmap within that texture.
# Ok::<(), cui_core::glyph_atlas::GlyphAtlasError>(())
```

The set searches existing pages in ascending page order before allocating a new page. It never moves a live glyph, so placements remain stable until `clear` is called. `max_pages` is an explicit upper bound; once reached, insertion returns `GlyphAtlasError::AtlasLimit`.

## Renderer responsibilities

A renderer maps page indices to its own texture resources, rasterizes glyphs, uploads bitmap pixels, handles texture format and filtering, and rebuilds GPU resources after device loss. CUI core only allocates rectangles and computes UV coordinates. Unicode shaping, bidi processing, font fallback, and glyph rasterization are separate stages and are not provided by this allocator.
