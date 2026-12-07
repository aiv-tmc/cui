# Glyph bitmap storage

`cui_core::glyph_bitmap::GlyphBitmapAtlas` combines glyph placement with tightly packed, single-channel R8 coverage pages. It is intentionally backend-neutral: a font backend rasterizes glyphs, inserts their coverage bytes, and a renderer may upload `page_pixels()` to its own texture.

```rust
use cui_core::glyph_bitmap::GlyphBitmapAtlas;
use cui_core::glyph_atlas::GlyphKey;

let mut atlas = GlyphBitmapAtlas::new(1024, 1024, 1, 4, 4 * 1024 * 1024)?;
let key = GlyphKey { font_id: 1, glyph_id: 42, pixel_size_64: 16 * 64 };
let coverage = vec![255u8; 8 * 12];
let placement = atlas.insert(key, 8, 12, &coverage)?;
let page = atlas.page_pixels(placement.page as usize).unwrap();
# Ok::<(), Box<dyn std::error::Error>>(())
```

The final `max_bytes` argument limits the total allocated page storage, not just occupied glyph pixels. Pages are allocated lazily. Pixel rows are tightly packed in atlas width; unused pixels, including inter-glyph padding, remain zero. Re-inserting the same key and dimensions updates its pixels without changing placement. Reusing a key with different dimensions is rejected.

This API does not rasterize fonts, shape Unicode text, upload GPU textures, or draw glyphs. Those responsibilities remain in optional renderer/font integrations.


## Incremental uploads

After inserting or updating glyphs, call `take_dirty(page)` or `take_all_dirty()`.
Each returned `GlyphDirtyRect` is a pixel-space rectangle for that page. Upload
only the corresponding rectangle from `page_pixels(page)` to the backend texture.
Multiple writes before draining are coalesced into one bounding rectangle per page.
The drain operation clears the pending marker; later writes mark the page dirty again.
