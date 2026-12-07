//! Deterministic, backend-neutral shelf allocator for rasterized glyph bitmaps.
//!
//! The atlas owns placement metadata only; rasterization and pixel uploads remain
//! the responsibility of a font backend / renderer. One `GlyphAtlas` describes
//! one texture page. Create another atlas when this one reports `Full`.

use std::collections::BTreeMap;
use std::fmt;

/// Stable identity for one rasterization size of a font glyph.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GlyphKey {
    pub font_id: u64,
    pub glyph_id: u32,
    /// Rasterization size in 1/64 logical-pixel units.
    pub pixel_size_64: u32,
}

/// Rectangle occupied by a glyph bitmap inside an atlas page.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlyphPlacement {
    pub page: u32,
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    /// Normalized UV bounds in left, top, right, bottom order.
    pub uv: [f32; 4],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GlyphAtlasError { InvalidDimensions, ZeroSizedGlyph, GlyphTooLarge, Full, AtlasLimit }

impl fmt::Display for GlyphAtlasError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidDimensions => "glyph atlas dimensions must be non-zero",
            Self::ZeroSizedGlyph => "glyph bitmap dimensions must be non-zero",
            Self::GlyphTooLarge => "glyph bitmap plus padding exceeds atlas dimensions",
            Self::Full => "glyph atlas page has no remaining space",
            Self::AtlasLimit => "glyph atlas set reached its configured page limit",
        })
    }
}
impl std::error::Error for GlyphAtlasError {}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GlyphAtlasStats {
    pub glyphs: usize,
    pub used_rows: u32,
    pub allocated_area: u64,
}

/// Shelf-packed glyph placements for a single texture page.
#[derive(Clone, Debug)]
pub struct GlyphAtlas {
    width: u32,
    height: u32,
    padding: u32,
    cursor_x: u32,
    cursor_y: u32,
    row_height: u32,
    allocated_area: u64,
    glyphs: BTreeMap<GlyphKey, GlyphPlacement>,
}

impl GlyphAtlas {
    pub fn new(width: u32, height: u32, padding: u32) -> Result<Self, GlyphAtlasError> {
        if width == 0 || height == 0 { return Err(GlyphAtlasError::InvalidDimensions); }
        Ok(Self { width, height, padding, cursor_x: 0, cursor_y: 0, row_height: 0, allocated_area: 0, glyphs: BTreeMap::new() })
    }

    pub fn dimensions(&self) -> (u32, u32) { (self.width, self.height) }
    pub fn get(&self, key: GlyphKey) -> Option<GlyphPlacement> { self.glyphs.get(&key).copied() }
    pub fn stats(&self) -> GlyphAtlasStats {
        GlyphAtlasStats { glyphs: self.glyphs.len(), used_rows: if self.glyphs.is_empty() { 0 } else { self.cursor_y.saturating_add(self.row_height) }, allocated_area: self.allocated_area }
    }

    /// Adds a glyph or returns its existing placement. Padding separates glyphs
    /// to reduce texture-filter bleeding at atlas boundaries.
    pub fn insert(&mut self, key: GlyphKey, width: u32, height: u32) -> Result<GlyphPlacement, GlyphAtlasError> {
        if let Some(existing) = self.glyphs.get(&key) { return Ok(*existing); }
        if width == 0 || height == 0 { return Err(GlyphAtlasError::ZeroSizedGlyph); }
        let padded_width = width.checked_add(self.padding.saturating_mul(2)).ok_or(GlyphAtlasError::GlyphTooLarge)?;
        let padded_height = height.checked_add(self.padding.saturating_mul(2)).ok_or(GlyphAtlasError::GlyphTooLarge)?;
        if padded_width > self.width || padded_height > self.height { return Err(GlyphAtlasError::GlyphTooLarge); }

        // Compute the candidate shelf locally. A failed insertion must be
        // transactional: callers may retry with a different glyph size.
        let (candidate_x, candidate_y, candidate_row_height) =
            if self.cursor_x.checked_add(padded_width).map_or(true, |right| right > self.width) {
                (0, self.cursor_y.checked_add(self.row_height).ok_or(GlyphAtlasError::Full)?, 0)
            } else {
                (self.cursor_x, self.cursor_y, self.row_height)
            };
        let bottom = candidate_y.checked_add(padded_height).ok_or(GlyphAtlasError::Full)?;
        if bottom > self.height { return Err(GlyphAtlasError::Full); }

        let x = candidate_x + self.padding;
        let y = candidate_y + self.padding;
        let placement = GlyphPlacement {
            page: 0, x, y, width, height,
            uv: [x as f32 / self.width as f32, y as f32 / self.height as f32,
                 (x + width) as f32 / self.width as f32, (y + height) as f32 / self.height as f32],
        };
        self.cursor_x = candidate_x + padded_width;
        self.cursor_y = candidate_y;
        self.row_height = candidate_row_height.max(padded_height);
        self.allocated_area = self.allocated_area.saturating_add(u64::from(width) * u64::from(height));
        self.glyphs.insert(key, placement);
        Ok(placement)
    }

    /// Clears all placements; previously returned coordinates become invalid.
    pub fn clear(&mut self) {
        self.cursor_x = 0; self.cursor_y = 0; self.row_height = 0;
        self.allocated_area = 0; self.glyphs.clear();
    }
}

/// Bounded collection of glyph atlas pages. The set is backend-neutral: it
/// manages page allocation and stable page indices, while a renderer owns the
/// corresponding GPU textures and uploads bitmap pixels.
#[derive(Clone, Debug)]
pub struct GlyphAtlasSet {
    width: u32,
    height: u32,
    padding: u32,
    max_pages: usize,
    pages: Vec<GlyphAtlas>,
}

impl GlyphAtlasSet {
    pub fn new(width: u32, height: u32, padding: u32, max_pages: usize) -> Result<Self, GlyphAtlasError> {
        if max_pages == 0 { return Err(GlyphAtlasError::AtlasLimit); }
        // Validate dimensions eagerly, even before the first page is needed.
        GlyphAtlas::new(width, height, padding)?;
        Ok(Self { width, height, padding, max_pages, pages: Vec::new() })
    }

    pub fn page_count(&self) -> usize { self.pages.len() }
    pub fn max_pages(&self) -> usize { self.max_pages }
    pub fn page(&self, index: usize) -> Option<&GlyphAtlas> { self.pages.get(index) }

    pub fn get(&self, key: GlyphKey) -> Option<GlyphPlacement> {
        self.pages.iter().enumerate().find_map(|(index, page)| {
            page.get(key).map(|mut placement| { placement.page = index as u32; placement })
        })
    }

    /// Inserts into the first page with capacity, allocating a new page only
    /// when necessary. Existing keys always resolve to their original page.
    pub fn insert(&mut self, key: GlyphKey, width: u32, height: u32) -> Result<GlyphPlacement, GlyphAtlasError> {
        if let Some(existing) = self.get(key) { return Ok(existing); }
        for (index, page) in self.pages.iter_mut().enumerate() {
            match page.insert(key, width, height) {
                Ok(mut placement) => { placement.page = index as u32; return Ok(placement); }
                Err(GlyphAtlasError::Full) => continue,
                Err(error) => return Err(error),
            }
        }
        if self.pages.len() >= self.max_pages { return Err(GlyphAtlasError::AtlasLimit); }
        let mut page = GlyphAtlas::new(self.width, self.height, self.padding)?;
        let mut placement = page.insert(key, width, height)?;
        placement.page = self.pages.len() as u32;
        self.pages.push(page);
        Ok(placement)
    }

    pub fn clear(&mut self) { self.pages.clear(); }

    pub fn glyph_count(&self) -> usize { self.pages.iter().map(|page| page.stats().glyphs).sum() }

    pub fn allocated_area(&self) -> u64 {
        self.pages.iter().map(|page| page.stats().allocated_area).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn key(id: u32) -> GlyphKey { GlyphKey { font_id: 1, glyph_id: id, pixel_size_64: 16 * 64 } }

    #[test]
    fn rejects_invalid_dimensions_and_glyphs() {
        assert_eq!(GlyphAtlas::new(0, 8, 1).unwrap_err(), GlyphAtlasError::InvalidDimensions);
        let mut atlas = GlyphAtlas::new(16, 16, 1).unwrap();
        assert_eq!(atlas.insert(key(1), 0, 4), Err(GlyphAtlasError::ZeroSizedGlyph));
        assert_eq!(atlas.insert(key(2), 15, 4), Err(GlyphAtlasError::GlyphTooLarge));
    }

    #[test]
    fn deduplicates_existing_glyphs() {
        let mut atlas = GlyphAtlas::new(32, 32, 1).unwrap();
        let first = atlas.insert(key(65), 8, 12).unwrap();
        let again = atlas.insert(key(65), 8, 12).unwrap();
        assert_eq!(first, again);
        assert_eq!(atlas.stats().glyphs, 1);
    }

    #[test]
    fn wraps_to_new_shelf_and_produces_normalized_uvs() {
        let mut atlas = GlyphAtlas::new(20, 20, 1).unwrap();
        let a = atlas.insert(key(1), 8, 8).unwrap();
        let b = atlas.insert(key(2), 8, 8).unwrap();
        let c = atlas.insert(key(3), 8, 8).unwrap();
        assert_eq!((a.x, a.y), (1, 1));
        assert_eq!((b.x, b.y), (11, 1));
        assert_eq!((c.x, c.y), (1, 11));
        assert_eq!(a.uv, [0.05, 0.05, 0.45, 0.45]);
    }

    #[test]
    fn full_atlas_does_not_corrupt_existing_placements() {
        let mut atlas = GlyphAtlas::new(10, 10, 0).unwrap();
        atlas.insert(key(1), 10, 10).unwrap();
        assert_eq!(atlas.insert(key(2), 1, 1), Err(GlyphAtlasError::Full));
        assert!(atlas.get(key(1)).is_some());
    }

    #[test]
    fn clear_releases_all_metadata_and_reuses_origin() {
        let mut atlas = GlyphAtlas::new(16, 16, 0).unwrap();
        atlas.insert(key(1), 8, 8).unwrap();
        atlas.clear();
        assert_eq!(atlas.stats(), GlyphAtlasStats::default());
        assert_eq!((atlas.insert(key(2), 8, 8).unwrap().x, atlas.get(key(2)).unwrap().y), (0, 0));
    }

    #[test]
    fn failed_shelf_wrap_does_not_mutate_allocator_state() {
        let mut atlas = GlyphAtlas::new(10, 10, 0).unwrap();
        atlas.insert(key(1), 10, 6).unwrap();
        let before = atlas.stats();
        assert_eq!(atlas.insert(key(2), 10, 6), Err(GlyphAtlasError::Full));
        assert_eq!(atlas.stats(), before);
        // A shorter glyph can still fit in the remaining height.
        let placed = atlas.insert(key(3), 10, 4).unwrap();
        assert_eq!((placed.x, placed.y), (0, 6));
    }

    #[test]
    fn atlas_set_allocates_pages_and_obeys_limit() {
        let mut set = GlyphAtlasSet::new(8, 8, 0, 2).unwrap();
        let first = set.insert(key(1), 8, 8).unwrap();
        let second = set.insert(key(2), 8, 8).unwrap();
        assert_eq!(first.page, 0);
        assert_eq!(second.page, 1);
        assert_eq!(set.page_count(), 2);
        assert_eq!(set.get(key(1)), Some(first));
        assert_eq!(set.insert(key(3), 1, 1), Err(GlyphAtlasError::AtlasLimit));
        assert_eq!(set.glyph_count(), 2);
    }

}
