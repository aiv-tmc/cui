//! Portable CPU renderer for CUI. It is useful for bootstrap, screenshots,
//! headless tests and platforms that do not yet have a GPU backend.
use crate::{Color, DrawCommand, DrawList, ImageFit, Material, Rect, Size};
use fontdue::{Font, FontSettings};

/// CPU renderer that turns a [`crate::DrawList`] into an RGBA pixel buffer.
pub struct SoftwareRenderer {
    font: Option<Font>,
    images: std::collections::HashMap<String, image::RgbaImage>,
}

impl std::fmt::Debug for SoftwareRenderer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SoftwareRenderer").field("font_loaded", &self.font.is_some()).finish()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
/// Error returned when font bytes cannot be parsed.
pub struct InvalidFontData;

impl std::fmt::Display for InvalidFontData {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("font data could not be parsed")
    }
}
impl std::error::Error for InvalidFontData {}

impl SoftwareRenderer {
    /// Creates a renderer without probing the host filesystem for fonts.
    pub fn without_font() -> Self {
        Self { font: None, images: std::collections::HashMap::new() }
    }

    /// Creates a renderer from application/host-provided font bytes.
    pub fn with_font_bytes(bytes: &[u8]) -> Result<Self, InvalidFontData> {
        let font = Font::from_bytes(bytes.to_vec(), FontSettings::default()).map_err(|_| InvalidFontData)?;
        Ok(Self { font: Some(font), images: std::collections::HashMap::new() })
    }

    /// Registers decoded image pixels under an opaque source key. This avoids
    /// implicit filesystem access during rendering and lets hosts own loading.
    pub fn register_image(&mut self, source: impl Into<String>, image: image::RgbaImage) {
        self.images.insert(source.into(), image);
    }

    /// Removes a cached/registered image and returns whether it existed.
    pub fn remove_image(&mut self, source: &str) -> bool {
        self.images.remove(source).is_some()
    }

    pub fn cached_image_count(&self) -> usize { self.images.len() }

    pub fn new() -> Self {
        let candidates = [
            "/run/current-system/sw/share/fonts/truetype/dejavu/DejaVuSans.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
            "/usr/share/fonts/TTF/DejaVuSans.ttf",
            "/usr/share/fonts/dejavu/DejaVuSans.ttf",
        ];
        let configured = std::env::var_os("CUI_FONT_PATH").map(std::path::PathBuf::from);
        let font = configured.into_iter().chain(candidates.iter().map(std::path::PathBuf::from))
            .find_map(|path| std::fs::read(path).ok())
            .and_then(|bytes| Font::from_bytes(bytes, FontSettings::default()).ok());
        Self { font, images: std::collections::HashMap::new() }
    }

    pub fn render_rgba(&mut self, size: Size, list: &DrawList) -> Vec<u8> {
        let width = size.width.max(1.0) as u32;
        let height = size.height.max(1.0) as u32;
        let mut pixels = vec![0u8; (width * height * 4) as usize];
        for px in pixels.chunks_exact_mut(4) { px.copy_from_slice(&[18, 20, 25, 255]); }
        let screen = Rect::new(0.0, 0.0, width as f32, height as f32);
        let mut clips = vec![screen];
        for command in &list.commands {
            let clip = *clips.last().unwrap_or(&screen);
            match command {
                DrawCommand::ClipPush { rect } => clips.push(intersect_rect(clip, *rect)),
                DrawCommand::ClipPop => { if clips.len() > 1 { clips.pop(); } },
                DrawCommand::RoundedRect { rect, radius, fill, stroke, stroke_width, opacity } => {
                    rounded_rect(&mut pixels, width, height, *rect, *radius, *fill, *stroke, *stroke_width, *opacity, clip);
                }
                DrawCommand::MaterialRect { rect, radius, material, stroke, stroke_width } => {
                    material_rect(&mut pixels, width, height, *rect, *radius, *material, *stroke, *stroke_width, clip);
                }
                DrawCommand::Text { position, value, size, color } => {
                    self.text(&mut pixels, width, height, *position, value, *size, *color, clip);
                }
                DrawCommand::TextOwned { position, value, size, color } => {
                    self.text(&mut pixels, width, height, *position, value, *size, *color, clip);
                }
                DrawCommand::Image { rect, source, fit, opacity } => {
                    self.image(&mut pixels, width, height, *rect, source, *fit, *opacity, clip);
                }
                DrawCommand::Video { rect, source, opacity } => {
                    self.image(&mut pixels, width, height, *rect, source, ImageFit::Contain, *opacity, clip);
                }
            }
        }
        pixels
    }

    fn text(&self, pixels: &mut [u8], width: u32, height: u32, at: crate::Point, value: &str, size: f32, color: Color, clip: Rect) {
        let Some(font) = &self.font else { return; };
        let mut x = at.x;
        let mut baseline = at.y;
        for ch in value.chars() {
            if ch == '\n' { x = at.x; baseline += size.max(6.0) * 1.35; continue; }
            let (metrics, bitmap) = font.rasterize(ch, size.max(6.0));
            let left = x.floor() as i32 + metrics.xmin;
            let top = baseline.floor() as i32 - metrics.height as i32 - metrics.ymin;
            for by in 0..metrics.height { for bx in 0..metrics.width {
                let alpha = bitmap[by * metrics.width + bx];
                if alpha == 0 { continue; }
                blend(pixels, width, height, left + bx as i32, top + by as i32, color, alpha as f32 / 255.0, clip);
            }}
            x += metrics.advance_width;
        }
    }

    fn image(&mut self, pixels: &mut [u8], width: u32, height: u32, rect: Rect, source: &str, fit: ImageFit, opacity: f32, clip: Rect) {
        let image = self.images.entry(source.to_owned()).or_insert_with(|| {
            image::open(source).map(|img| img.to_rgba8()).unwrap_or_default()
        });
        let (iw, ih) = image.dimensions();
        if iw == 0 || ih == 0 || rect.width <= 0.0 || rect.height <= 0.0 { return; }
        let sx = rect.width / iw as f32;
        let sy = rect.height / ih as f32;
        let scale = match fit { ImageFit::Contain => sx.min(sy), ImageFit::Cover => sx.max(sy), ImageFit::Fill => 0.0 };
        let dw = if scale == 0.0 { rect.width } else { iw as f32 * scale };
        let dh = if scale == 0.0 { rect.height } else { ih as f32 * scale };
        let ox = rect.x + (rect.width - dw) * 0.5;
        let oy = rect.y + (rect.height - dh) * 0.5;
        let x0 = ox.max(rect.x).max(clip.x).max(0.0) as u32;
        let y0 = oy.max(rect.y).max(clip.y).max(0.0) as u32;
        let x1 = (ox + dw).min(rect.x + rect.width).min(clip.x + clip.width).min(width as f32).max(0.0) as u32;
        let y1 = (oy + dh).min(rect.y + rect.height).min(clip.y + clip.height).min(height as f32).max(0.0) as u32;
        for y in y0..y1 { for x in x0..x1 {
            let u = ((x as f32 + 0.5 - ox) / dw).clamp(0.0, 1.0);
            let v = ((y as f32 + 0.5 - oy) / dh).clamp(0.0, 1.0);
            let ix = (u * iw as f32).min((iw - 1) as f32) as u32;
            let iy = (v * ih as f32).min((ih - 1) as f32) as u32;
            let p = image.get_pixel(ix, iy);
            blend(pixels, width, height, x as i32, y as i32, Color::rgba(p[0], p[1], p[2], p[3]), opacity, clip);
        }}
    }
}

fn intersect_rect(a: Rect, b: Rect) -> Rect {
    let x = a.x.max(b.x);
    let y = a.y.max(b.y);
    let right = (a.x + a.width).min(b.x + b.width);
    let bottom = (a.y + a.height).min(b.y + b.height);
    Rect::new(x, y, (right - x).max(0.0), (bottom - y).max(0.0))
}

fn blend(dst: &mut [u8], width: u32, height: u32, x: i32, y: i32, c: Color, opacity: f32, clip: Rect) {
    if x < 0 || y < 0 || x >= width as i32 || y >= height as i32
        || (x as f32 + 0.5) < clip.x || (y as f32 + 0.5) < clip.y
        || (x as f32 + 0.5) >= clip.x + clip.width
        || (y as f32 + 0.5) >= clip.y + clip.height { return; }
    let i = ((y as u32 * width + x as u32) * 4) as usize;
    let a = (c.a as f32 / 255.0 * opacity.clamp(0.0, 1.0)).clamp(0.0, 1.0);
    for (k, src) in [c.r, c.g, c.b].iter().enumerate() {
        dst[i + k] = (*src as f32 * a + dst[i + k] as f32 * (1.0 - a)) as u8;
    }
    dst[i + 3] = 255;
}

fn material_rect(dst: &mut [u8], w: u32, h: u32, r: Rect, radius: f32, material: Material, stroke: Color, sw: f32, clip: Rect) {
    let (tint, opacity, grain, noise_scale, blur, seed) = match material {
        Material::Solid => (Color::TRANSPARENT, 0.0, 0.0, 1.0, 0.0, 0),
        Material::Grain { amount, scale, seed } => (Color::rgb(128, 128, 128), 0.0, amount.clamp(0.0, 1.0), scale.max(0.25), 0.0, seed),
        Material::FrostedGlass { tint, opacity, grain, blur_radius, seed } => (tint, opacity.clamp(0.0, 1.0), grain.clamp(0.0, 1.0), 1.0, blur_radius.clamp(0.0, 16.0), seed),
    };
    let background = if blur > 0.0 { Some(dst.to_vec()) } else { None };
    let x0 = r.x.max(clip.x).max(0.0) as i32; let y0 = r.y.max(clip.y).max(0.0) as i32;
    let x1 = (r.x + r.width).min(clip.x + clip.width).min(w as f32) as i32;
    let y1 = (r.y + r.height).min(clip.y + clip.height).min(h as f32) as i32;
    let rad = radius.max(0.0).min(r.width.min(r.height) * 0.5);
    for y in y0..y1 { for x in x0..x1 {
        let px = x as f32 + 0.5; let py = y as f32 + 0.5;
        let cx = px.clamp(r.x + rad, r.x + r.width - rad);
        let cy = py.clamp(r.y + rad, r.y + r.height - rad);
        if (px-cx).powi(2) + (py-cy).powi(2) > rad*rad { continue; }
        let idx = ((y as u32 * w + x as u32) * 4) as usize;
        if let Some(ref source) = background {
            let radius = blur.round() as i32; let mut sum = [0u32; 3]; let mut count = 0u32;
            for by in (y-radius).max(0)..=(y+radius).min(h as i32-1) { for bx in (x-radius).max(0)..=(x+radius).min(w as i32-1) {
                let i = ((by as u32 * w + bx as u32) * 4) as usize;
                for c in 0..3 { sum[c] += source[i+c] as u32; } count += 1;
            }}
            if count > 0 { for c in 0..3 { dst[idx+c] = (sum[c] / count) as u8; } }
        }
        if opacity > 0.0 {
            let a = opacity;
            for (c, channel) in [tint.r, tint.g, tint.b].iter().enumerate() { dst[idx+c] = (*channel as f32 * a + dst[idx+c] as f32 * (1.0-a)) as u8; }
        }
        if grain > 0.0 {
            let noise = material_noise((x as f32 / noise_scale) as i32, (y as f32 / noise_scale) as i32, seed) * grain * 30.0;
            for c in 0..3 { dst[idx+c] = (dst[idx+c] as f32 + noise).clamp(0.0, 255.0) as u8; }
        }
        let edge = px-r.x < sw || r.x+r.width-px < sw || py-r.y < sw || r.y+r.height-py < sw;
        if edge && sw > 0.0 { blend(dst, w, h, x, y, stroke, 1.0, clip); }
    }}
}

fn material_noise(x: i32, y: i32, seed: u32) -> f32 {
    let mut value = (x as u32).wrapping_mul(0x9E37_79B9) ^ (y as u32).wrapping_mul(0x85EB_CA6B) ^ seed;
    value ^= value >> 16; value = value.wrapping_mul(0x7FEB_352D); value ^= value >> 15;
    (value as f32 / u32::MAX as f32) * 2.0 - 1.0
}

fn rounded_rect(dst: &mut [u8], w: u32, h: u32, r: Rect, radius: f32, fill: Color, stroke: Color, sw: f32, opacity: f32, clip: Rect) {
    let x0 = r.x.max(clip.x).max(0.0) as i32; let y0 = r.y.max(clip.y).max(0.0) as i32;
    let x1 = (r.x + r.width).min(clip.x + clip.width).min(w as f32) as i32;
    let y1 = (r.y + r.height).min(clip.y + clip.height).min(h as f32) as i32;
    let rad = radius.max(0.0).min(r.width.min(r.height) * 0.5);
    for y in y0..y1 { for x in x0..x1 {
        let px = x as f32 + 0.5; let py = y as f32 + 0.5;
        let cx = px.clamp(r.x + rad, r.x + r.width - rad);
        let cy = py.clamp(r.y + rad, r.y + r.height - rad);
        if (px-cx).powi(2) + (py-cy).powi(2) > rad*rad { continue; }
        let edge = px-r.x < sw || r.x+r.width-px < sw || py-r.y < sw || r.y+r.height-py < sw;
        blend(dst, w, h, x, y, if edge && sw > 0.0 { stroke } else { fill }, opacity, clip);
    }}
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DrawCommand;

    #[test]
    fn renderer_respects_nested_clip_regions() {
        let mut renderer = SoftwareRenderer::new();
        let mut list = DrawList::default();
        list.push(DrawCommand::ClipPush { rect: Rect::new(2.0, 2.0, 8.0, 8.0) });
        list.push(DrawCommand::ClipPush { rect: Rect::new(4.0, 4.0, 2.0, 2.0) });
        list.push(DrawCommand::RoundedRect {
            rect: Rect::new(0.0, 0.0, 12.0, 12.0), radius: 0.0,
            fill: Color::rgb(200, 10, 20), stroke: Color::TRANSPARENT,
            stroke_width: 0.0, opacity: 1.0,
        });
        list.push(DrawCommand::ClipPop);
        list.push(DrawCommand::RoundedRect {
            rect: Rect::new(2.0, 2.0, 2.0, 8.0), radius: 0.0,
            fill: Color::rgb(10, 200, 20), stroke: Color::TRANSPARENT,
            stroke_width: 0.0, opacity: 1.0,
        });
        list.push(DrawCommand::ClipPop);
        let frame = renderer.render_rgba(Size { width: 12.0, height: 12.0 }, &list);
        let nested = ((5 * 12 + 5) * 4) as usize;
        let outer_only = ((3 * 12 + 3) * 4) as usize;
        let outside = ((1 * 12 + 1) * 4) as usize;
        assert_eq!(&frame[nested..nested + 3], &[200, 10, 20]);
        assert_eq!(&frame[outer_only..outer_only + 3], &[10, 200, 20]);
        assert_eq!(&frame[outside..outside + 3], &[18, 20, 25]);
    }

    #[test]
    fn registered_image_is_rendered_without_filesystem_lookup() {
        let mut renderer = SoftwareRenderer::without_font();
        let image = image::RgbaImage::from_pixel(2, 2, image::Rgba([240, 20, 10, 255]));
        renderer.register_image("memory://red", image);
        assert_eq!(renderer.cached_image_count(), 1);
        let mut list = DrawList::default();
        list.push(DrawCommand::Image {
            rect: Rect::new(0.0, 0.0, 2.0, 2.0),
            source: "memory://red".into(),
            fit: crate::ImageFit::Fill,
            opacity: 1.0,
        });
        let frame = renderer.render_rgba(Size { width: 2.0, height: 2.0 }, &list);
        assert_eq!(&frame[0..3], &[240, 20, 10]);
        assert!(renderer.remove_image("memory://red"));
        assert_eq!(renderer.cached_image_count(), 0);
    }

    #[test]
    fn renderer_produces_opaque_frame_and_draws_surface() {
        let mut renderer = SoftwareRenderer::new();
        let mut list = DrawList::default();
        list.push(DrawCommand::RoundedRect {
            rect: Rect::new(2.0, 2.0, 8.0, 8.0), radius: 0.0,
            fill: Color::rgb(200, 10, 20), stroke: Color::TRANSPARENT,
            stroke_width: 0.0, opacity: 1.0,
        });
        let frame = renderer.render_rgba(Size { width: 12.0, height: 12.0 }, &list);
        assert_eq!(frame.len(), 12 * 12 * 4);
        let pixel = ((5 * 12 + 5) * 4) as usize;
        assert_eq!(&frame[pixel..pixel + 3], &[200, 10, 20]);
        assert_eq!(frame[pixel + 3], 255);
    }
    #[test]
    fn grain_material_adds_deterministic_surface_texture() {
        let mut renderer = SoftwareRenderer::without_font();
        let mut list = DrawList::default();
        list.push(DrawCommand::MaterialRect {
            rect: Rect::new(0.0, 0.0, 24.0, 24.0), radius: 0.0,
            material: Material::Grain { amount: 0.8, scale: 1.0, seed: 77 },
            stroke: Color::TRANSPARENT, stroke_width: 0.0,
        });
        let first = renderer.render_rgba(Size { width: 24.0, height: 24.0 }, &list);
        let second = renderer.render_rgba(Size { width: 24.0, height: 24.0 }, &list);
        assert_eq!(first, second, "a fixed seed must make material grain deterministic");
        assert!(first.chunks_exact(4).any(|pixel| pixel[0] != 18 || pixel[1] != 20 || pixel[2] != 25));
    }

}
