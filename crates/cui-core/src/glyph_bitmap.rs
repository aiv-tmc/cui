//! CPU-side storage for single-channel glyph coverage bitmaps.
//!
//! This layer joins atlas placement with actual pixel memory while keeping
//! rasterization, font shaping and GPU upload in the host renderer. Pages use
//! tightly packed R8 coverage; untouched padding pixels remain transparent.

use crate::glyph_atlas::{GlyphAtlasError, GlyphAtlasSet, GlyphKey, GlyphPlacement};
use std::fmt;

/// Pixel-space rectangle modified since the previous dirty-region drain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GlyphDirtyRect {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GlyphBitmapError {
    Atlas(GlyphAtlasError),
    InvalidDimensions,
    InvalidBufferLength,
    MemoryLimit,
    AllocationFailed,
    ConflictingGlyph,
}

impl From<GlyphAtlasError> for GlyphBitmapError {
    fn from(value: GlyphAtlasError) -> Self { Self::Atlas(value) }
}

impl fmt::Display for GlyphBitmapError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Atlas(error) => write!(f, "glyph atlas: {error}"),
            Self::InvalidDimensions => f.write_str("glyph bitmap dimensions overflow addressable memory"),
            Self::InvalidBufferLength => f.write_str("glyph bitmap buffer length does not match width × height"),
            Self::MemoryLimit => f.write_str("glyph bitmap atlas exceeds its configured memory budget"),
            Self::AllocationFailed => f.write_str("could not allocate glyph bitmap page"),
            Self::ConflictingGlyph => f.write_str("glyph key already exists with different bitmap dimensions"),
        }
    }
}
impl std::error::Error for GlyphBitmapError {}

/// Bounded multi-page R8 glyph bitmap storage. `max_bytes` accounts for full
/// texture pages, not just occupied glyph rectangles, making the memory bound
/// deterministic and suitable for applications with constrained devices.
#[derive(Clone, Debug)]
pub struct GlyphBitmapAtlas {
    placements: GlyphAtlasSet,
    page_bytes: usize,
    width: u32,
    height: u32,
    max_bytes: usize,
    pages: Vec<Vec<u8>>,
    dirty: Vec<Option<GlyphDirtyRect>>,
    generation: u64,
}

impl GlyphBitmapAtlas {
    pub fn new(width: u32, height: u32, padding: u32, max_pages: usize, max_bytes: usize) -> Result<Self, GlyphBitmapError> {
        let page_bytes = (width as usize).checked_mul(height as usize).ok_or(GlyphBitmapError::InvalidDimensions)?;
        if page_bytes == 0 { return Err(GlyphBitmapError::InvalidDimensions); }
        if page_bytes > max_bytes { return Err(GlyphBitmapError::MemoryLimit); }
        let placements = GlyphAtlasSet::new(width, height, padding, max_pages)?;
        Ok(Self { placements, page_bytes, width, height, max_bytes, pages: Vec::new(), dirty: Vec::new(), generation: 0 })
    }

    pub fn page_count(&self) -> usize { self.pages.len() }
    pub fn page_dimensions(&self) -> (u32, u32) { (self.width, self.height) }
    pub fn max_bytes(&self) -> usize { self.max_bytes }
    pub fn allocated_bytes(&self) -> usize { self.pages.len().saturating_mul(self.page_bytes) }
    /// Changes whenever the atlas is cleared, allowing GPU mirrors to discard stale texels.
    pub fn generation(&self) -> u64 { self.generation }
    pub fn placement(&self, key: GlyphKey) -> Option<GlyphPlacement> { self.placements.get(key) }
    pub fn page_pixels(&self, page: usize) -> Option<&[u8]> { self.pages.get(page).map(Vec::as_slice) }

    /// Returns and clears the accumulated dirty rectangle for one page.
    /// Renderers can upload only this region instead of the full texture.
    pub fn take_dirty(&mut self, page: usize) -> Option<GlyphDirtyRect> {
        self.dirty.get_mut(page).and_then(Option::take)
    }

    /// Returns all currently dirty page regions in stable page order and clears them.
    pub fn take_all_dirty(&mut self) -> Vec<(usize, GlyphDirtyRect)> {
        self.dirty.iter_mut().enumerate().filter_map(|(index, rect)| rect.take().map(|rect| (index, rect))).collect()
    }

    /// Inserts tightly packed 8-bit coverage data. Re-inserting an identical
    /// key is idempotent only when its dimensions match; pixel contents update.
    pub fn insert(&mut self, key: GlyphKey, width: u32, height: u32, pixels: &[u8]) -> Result<GlyphPlacement, GlyphBitmapError> {
        let expected = (width as usize).checked_mul(height as usize).ok_or(GlyphBitmapError::InvalidDimensions)?;
        if expected == 0 { return Err(GlyphBitmapError::InvalidDimensions); }
        if pixels.len() != expected { return Err(GlyphBitmapError::InvalidBufferLength); }
        if let Some(existing) = self.placements.get(key) {
            if existing.width != width || existing.height != height { return Err(GlyphBitmapError::ConflictingGlyph); }
            self.copy_pixels(existing, pixels);
            return Ok(existing);
        }

        // Plan against a clone first. This keeps both placement metadata and
        // pixel pages unchanged if the memory budget or allocation fails.
        let mut next_placements = self.placements.clone();
        let placement = next_placements.insert(key, width, height)?;
        let page_index = placement.page as usize;
        let mut candidate_page = None;
        if page_index == self.pages.len() {
            let next_bytes = self.allocated_bytes().checked_add(self.page_bytes).ok_or(GlyphBitmapError::InvalidDimensions)?;
            if next_bytes > self.max_bytes { return Err(GlyphBitmapError::MemoryLimit); }
            let mut page = Vec::new();
            page.try_reserve_exact(self.page_bytes).map_err(|_| GlyphBitmapError::AllocationFailed)?;
            page.resize(self.page_bytes, 0);
            candidate_page = Some(page);
        } else if page_index > self.pages.len() {
            return Err(GlyphBitmapError::InvalidDimensions);
        }
        self.placements = next_placements;
        if let Some(page) = candidate_page { self.pages.push(page); self.dirty.push(None); }
        self.copy_pixels(placement, pixels);
        Ok(placement)
    }

    fn copy_pixels(&mut self, placement: GlyphPlacement, pixels: &[u8]) {
        let atlas_width = self.width as usize;
        let page = &mut self.pages[placement.page as usize];
        for row in 0..placement.height as usize {
            let source_start = row * placement.width as usize;
            let target_start = (placement.y as usize + row) * atlas_width + placement.x as usize;
            let count = placement.width as usize;
            page[target_start..target_start + count].copy_from_slice(&pixels[source_start..source_start + count]);
        }
        let page_index = placement.page as usize;
        let next = GlyphDirtyRect { x: placement.x, y: placement.y, width: placement.width, height: placement.height };
        if let Some(current) = self.dirty[page_index].as_mut() {
            let left = current.x.min(next.x);
            let top = current.y.min(next.y);
            let right = current.x.saturating_add(current.width).max(next.x.saturating_add(next.width));
            let bottom = current.y.saturating_add(current.height).max(next.y.saturating_add(next.height));
            *current = GlyphDirtyRect { x: left, y: top, width: right - left, height: bottom - top };
        } else {
            self.dirty[page_index] = Some(next);
        }
    }

    pub fn clear(&mut self) {
        self.placements.clear();
        self.pages.clear();
        self.dirty.clear();
        self.generation = self.generation.wrapping_add(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(id: u32) -> GlyphKey { GlyphKey { font_id: 7, glyph_id: id, pixel_size_64: 12 * 64 } }

    #[test]
    fn inserts_bitmap_at_placement_and_keeps_padding_clear() {
        let mut atlas = GlyphBitmapAtlas::new(8, 8, 1, 2, 128).unwrap();
        let pixels = [10, 20, 30, 40, 50, 60];
        let placement = atlas.insert(key(1), 3, 2, &pixels).unwrap();
        let page = atlas.page_pixels(0).unwrap();
        assert_eq!(&page[placement.y as usize * 8 + placement.x as usize..][..3], &[10, 20, 30]);
        assert_eq!(&page[(placement.y as usize + 1) * 8 + placement.x as usize..][..3], &[40, 50, 60]);
        assert_eq!(page[0], 0);
    }

    #[test]
    fn dirty_regions_accumulate_and_are_drained_per_page() {
        let mut atlas = GlyphBitmapAtlas::new(16, 16, 0, 2, 512).unwrap();
        let first = atlas.insert(key(1), 2, 2, &[1; 4]).unwrap();
        assert_eq!(atlas.take_dirty(0), Some(GlyphDirtyRect { x: first.x, y: first.y, width: 2, height: 2 }));
        assert_eq!(atlas.take_dirty(0), None);
        let a = atlas.insert(key(2), 2, 2, &[2; 4]).unwrap();
        let b = atlas.insert(key(3), 2, 2, &[3; 4]).unwrap();
        let dirty = atlas.take_all_dirty();
        assert_eq!(dirty.len(), 1);
        let (_, rect) = dirty[0];
        assert_eq!(rect.x, a.x.min(b.x));
        assert_eq!(rect.y, a.y.min(b.y));
        assert!(rect.width >= 2 && rect.height >= 2);
        assert!(atlas.take_all_dirty().is_empty());
    }

    #[test]
    fn rejects_bad_buffers_without_allocating_or_placing() {
        let mut atlas = GlyphBitmapAtlas::new(8, 8, 1, 2, 128).unwrap();
        assert_eq!(atlas.insert(key(1), 2, 2, &[1, 2, 3]), Err(GlyphBitmapError::InvalidBufferLength));
        assert_eq!(atlas.page_count(), 0);
        assert!(atlas.placement(key(1)).is_none());
    }

    #[test]
    fn duplicate_key_updates_pixels_but_not_placement() {
        let mut atlas = GlyphBitmapAtlas::new(8, 8, 0, 1, 64).unwrap();
        let first = atlas.insert(key(1), 2, 2, &[1, 2, 3, 4]).unwrap();
        let again = atlas.insert(key(1), 2, 2, &[5, 6, 7, 8]).unwrap();
        assert_eq!(first, again);
        let page = atlas.page_pixels(0).unwrap();
        assert_eq!(&page[..2], &[5, 6]);
        assert_eq!(&page[8..10], &[7, 8]);
        assert_eq!(atlas.allocated_bytes(), 64);
    }

    #[test]
    fn clear_advances_generation_and_resets_page_storage() {
        let mut atlas = GlyphBitmapAtlas::new(8, 8, 0, 2, 128).unwrap();
        let generation = atlas.generation();
        atlas.insert(key(1), 2, 2, &[1; 4]).unwrap();
        atlas.clear();
        assert_ne!(atlas.generation(), generation);
        assert_eq!(atlas.page_count(), 0);
        assert!(atlas.take_all_dirty().is_empty());
    }

    #[test]
    fn enforces_page_memory_budget_transactionally() {
        let mut atlas = GlyphBitmapAtlas::new(8, 8, 0, 4, 64).unwrap();
        atlas.insert(key(1), 8, 8, &[1; 64]).unwrap();
        assert_eq!(atlas.insert(key(2), 8, 8, &[2; 64]), Err(GlyphBitmapError::MemoryLimit));
        assert_eq!(atlas.page_count(), 1);
        assert!(atlas.placement(key(2)).is_none());
        assert_eq!(atlas.allocated_bytes(), 64);
    }

    #[test]
    fn rejects_a_budget_smaller_than_one_page() {
        assert_eq!(GlyphBitmapAtlas::new(16, 16, 0, 2, 128).unwrap_err(), GlyphBitmapError::MemoryLimit);
    }
}
