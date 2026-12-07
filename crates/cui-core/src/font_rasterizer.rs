//! Optional TrueType/OpenType glyph rasterization backed by `fontdue`.
//!
//! This module deliberately stops at monochrome coverage bitmaps. Complex
//! script shaping and bidi remain the responsibility of [`crate::text::TextShaper`].

use crate::glyph_atlas::{GlyphKey, GlyphPlacement};
use crate::glyph_bitmap::{GlyphBitmapAtlas, GlyphBitmapError};
use fontdue::{Font, FontSettings};
use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FontLineMetrics {
    pub ascent: f32,
    pub descent: f32,
    pub line_gap: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlyphRasterMetrics {
    pub xmin: i32,
    pub ymin: i32,
    pub width: u32,
    pub height: u32,
    pub advance_width: f32,
    pub advance_height: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RasterizedGlyph {
    pub glyph_id: u32,
    pub metrics: GlyphRasterMetrics,
    /// One byte per pixel, where 0 is transparent and 255 is fully covered.
    pub coverage: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontRasterizerError {
    InvalidFont,
    InvalidPixelSize,
    GlyphIdOutOfRange,
    Bitmap(GlyphBitmapError),
}

impl From<GlyphBitmapError> for FontRasterizerError {
    fn from(value: GlyphBitmapError) -> Self { Self::Bitmap(value) }
}

impl fmt::Display for FontRasterizerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidFont => f.write_str("font data could not be parsed"),
            Self::InvalidPixelSize => f.write_str("font pixel size must be finite, positive and representable"),
            Self::GlyphIdOutOfRange => f.write_str("glyph id exceeds the rasterizer's supported index range"),
            Self::Bitmap(error) => write!(f, "glyph bitmap atlas: {error}"),
        }
    }
}
impl std::error::Error for FontRasterizerError {}

/// A parsed font that can rasterize glyph indices emitted by a shaper.
/// `font_id` must be stable and unique for the lifetime of the consuming atlas.
pub struct FontRasterizer {
    font: Font,
    font_id: u64,
}

impl fmt::Debug for FontRasterizer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FontRasterizer").field("font_id", &self.font_id).finish_non_exhaustive()
    }
}

impl FontRasterizer {
    pub fn from_bytes(font_id: u64, bytes: &[u8]) -> Result<Self, FontRasterizerError> {
        let font = Font::from_bytes(bytes, FontSettings::default()).map_err(|_| FontRasterizerError::InvalidFont)?;
        Ok(Self { font, font_id })
    }

    pub fn font_id(&self) -> u64 { self.font_id }

    /// Looks up a single Unicode scalar in the font cmap. This convenience
    /// lookup is not a substitute for shaping (it does not form ligatures or
    /// reorder complex scripts).
    pub fn glyph_index(&self, character: char) -> u16 {
        self.font.lookup_glyph_index(character)
    }

    pub fn line_metrics(&self, pixel_size: f32) -> Result<Option<FontLineMetrics>, FontRasterizerError> {
        validate_pixel_size(pixel_size)?;
        Ok(self.font.horizontal_line_metrics(pixel_size).map(|metrics| FontLineMetrics {
            ascent: metrics.ascent,
            descent: metrics.descent,
            line_gap: metrics.line_gap,
        }))
    }

    /// Rasterizes a glyph index. The glyph index should come from the same
    /// font face used by the shaping engine; this method does not map Unicode.
    pub fn rasterize(&self, glyph_id: u32, pixel_size: f32) -> Result<RasterizedGlyph, FontRasterizerError> {
        validate_pixel_size(pixel_size)?;
        let index = u16::try_from(glyph_id).map_err(|_| FontRasterizerError::GlyphIdOutOfRange)?;
        let (metrics, coverage) = self.font.rasterize_indexed(index, pixel_size);
        Ok(RasterizedGlyph {
            glyph_id,
            metrics: GlyphRasterMetrics {
                xmin: metrics.xmin,
                ymin: metrics.ymin,
                width: u32::try_from(metrics.width).map_err(|_| FontRasterizerError::InvalidPixelSize)?,
                height: u32::try_from(metrics.height).map_err(|_| FontRasterizerError::InvalidPixelSize)?,
                advance_width: metrics.advance_width,
                advance_height: metrics.advance_height,
            },
            coverage,
        })
    }

    /// Rasterizes and inserts a glyph into the bounded R8 atlas. Whitespace
    /// glyphs with no bitmap return `Ok(None)` but remain measurable via their
    /// shaped advance. Existing atlas entries are updated in place.
    pub fn rasterize_into(
        &self,
        atlas: &mut GlyphBitmapAtlas,
        glyph_id: u32,
        pixel_size: f32,
    ) -> Result<Option<(GlyphPlacement, GlyphRasterMetrics)>, FontRasterizerError> {
        let glyph = self.rasterize(glyph_id, pixel_size)?;
        if glyph.metrics.width == 0 || glyph.metrics.height == 0 { return Ok(None); }
        let pixel_size_64 = (pixel_size * 64.0).round() as u32;
        let key = GlyphKey { font_id: self.font_id, glyph_id, pixel_size_64 };
        let placement = atlas.insert(key, glyph.metrics.width, glyph.metrics.height, &glyph.coverage)?;
        Ok(Some((placement, glyph.metrics)))
    }
}

fn validate_pixel_size(pixel_size: f32) -> Result<(), FontRasterizerError> {
    if !pixel_size.is_finite() || pixel_size <= 0.0 || pixel_size * 64.0 > u32::MAX as f32 {
        Err(FontRasterizerError::InvalidPixelSize)
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_invalid_font_data_without_panicking() {
        assert!(matches!(FontRasterizer::from_bytes(1, b"not a font"), Err(FontRasterizerError::InvalidFont)));
    }

    #[test]
    fn error_types_are_send_sync() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<FontRasterizerError>();
    }
}
