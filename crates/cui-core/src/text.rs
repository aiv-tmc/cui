//! Backend-neutral text layout primitives.
//!
//! The core deliberately delegates glyph shaping and measurement to a
//! [`TextMeasurer`]. A HarfBuzz/Swash/WGPU backend can therefore provide
//! complex-script shaping without making the CUI model depend on a renderer.

use crate::{Point, Rect};
use std::ops::Range;


/// Visual direction of a shaped glyph run. The shaper is responsible for
/// Unicode bidi resolution and returns glyphs in visual painting order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextDirection {
    #[default]
    LeftToRight,
    RightToLeft,
    TopToBottom,
    BottomToTop,
}

/// One glyph emitted by a font shaper. `cluster` is a UTF-8 byte range in the
/// original input, not a glyph index; several glyphs may share one cluster.
#[derive(Clone, Debug, PartialEq)]
pub struct ShapedGlyph {
    pub glyph_id: u32,
    pub cluster: Range<usize>,
    pub advance: Point,
    pub offset: Point,
}

/// A directionally homogeneous run emitted by a shaping engine such as
/// HarfBuzz. Glyph order is visual order; advances and offsets are in logical
/// pixels at the requested font size.
#[derive(Clone, Debug, PartialEq)]
pub struct ShapedRun {
    pub source: Range<usize>,
    pub direction: TextDirection,
    pub glyphs: Vec<ShapedGlyph>,
    pub advance: Point,
    pub ascent: f32,
    pub descent: f32,
}

/// Positioned output suitable for atlas lookup and GPU quad construction.
#[derive(Clone, Debug, PartialEq)]
pub struct PositionedGlyph {
    pub glyph_id: u32,
    pub cluster: Range<usize>,
    pub position: Point,
    pub advance: Point,
    pub direction: TextDirection,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ShapedTextError {
    InvalidRunRange { run: usize },
    OverlappingRuns { run: usize },
    InvalidCluster { run: usize, glyph: usize },
    NonFiniteMetrics { run: usize, glyph: Option<usize> },
}

impl std::fmt::Display for ShapedTextError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidRunRange { run } => write!(f, "shaped run {run} has an invalid UTF-8 source range"),
            Self::OverlappingRuns { run } => write!(f, "shaped run {run} overlaps the previous run"),
            Self::InvalidCluster { run, glyph } => write!(f, "glyph {glyph} in shaped run {run} has an invalid cluster range"),
            Self::NonFiniteMetrics { run, glyph: Some(glyph) } => write!(f, "glyph {glyph} in shaped run {run} has non-finite metrics"),
            Self::NonFiniteMetrics { run, glyph: None } => write!(f, "shaped run {run} has non-finite metrics"),
        }
    }
}
impl std::error::Error for ShapedTextError {}

/// Backend-neutral result of shaping a complete UTF-8 string. Runs must be
/// supplied in visual painting order (which can differ from logical source
/// order). It validates byte ranges before exposing positioned glyphs.
#[derive(Clone, Debug, PartialEq)]
pub struct ShapedText {
    source_len: usize,
    runs: Vec<ShapedRun>,
}

impl ShapedText {
    pub fn new(text: &str, runs: Vec<ShapedRun>) -> Result<Self, ShapedTextError> {
        let mut source_ranges = Vec::with_capacity(runs.len());
        for (run_index, run) in runs.iter().enumerate() {
            if run.source.start > run.source.end || run.source.end > text.len()
                || !text.is_char_boundary(run.source.start) || !text.is_char_boundary(run.source.end) {
                return Err(ShapedTextError::InvalidRunRange { run: run_index });
            }
            source_ranges.push((run.source.start, run.source.end, run_index));
            if !run.advance.x.is_finite() || !run.advance.y.is_finite()
                || !run.ascent.is_finite() || !run.descent.is_finite() {
                return Err(ShapedTextError::NonFiniteMetrics { run: run_index, glyph: None });
            }
            for (glyph_index, glyph) in run.glyphs.iter().enumerate() {
                if glyph.cluster.start > glyph.cluster.end
                    || glyph.cluster.start < run.source.start || glyph.cluster.end > run.source.end
                    || !text.is_char_boundary(glyph.cluster.start) || !text.is_char_boundary(glyph.cluster.end) {
                    return Err(ShapedTextError::InvalidCluster { run: run_index, glyph: glyph_index });
                }
                if !glyph.advance.x.is_finite() || !glyph.advance.y.is_finite()
                    || !glyph.offset.x.is_finite() || !glyph.offset.y.is_finite() {
                    return Err(ShapedTextError::NonFiniteMetrics { run: run_index, glyph: Some(glyph_index) });
                }
            }
        }
        // Runs are stored in visual painting order, which can differ from
        // logical source order in an RTL paragraph. Validate overlap using a
        // separate sorted view without changing the supplied visual order.
        source_ranges.sort_by_key(|range| (range.0, range.1));
        for pair in source_ranges.windows(2) {
            if pair[1].0 < pair[0].1 {
                return Err(ShapedTextError::OverlappingRuns { run: pair[1].2 });
            }
        }
        Ok(Self { source_len: text.len(), runs })
    }

    pub fn runs(&self) -> &[ShapedRun] { &self.runs }
    pub fn source_len(&self) -> usize { self.source_len }

    /// Places glyph origins in visual run order. The shaping engine determines
    /// direction and glyph order; this method only applies advances and offsets.
    pub fn positioned_glyphs(&self, origin: Point) -> Vec<PositionedGlyph> {
        let mut run_origin = origin;
        let mut output = Vec::new();
        for run in &self.runs {
            let mut pen = run_origin;
            for glyph in &run.glyphs {
                output.push(PositionedGlyph {
                    glyph_id: glyph.glyph_id,
                    cluster: glyph.cluster.clone(),
                    position: Point { x: pen.x + glyph.offset.x, y: pen.y + glyph.offset.y },
                    advance: glyph.advance,
                    direction: run.direction,
                });
                pen.x += glyph.advance.x;
                pen.y += glyph.advance.y;
            }
            run_origin.x += run.advance.x;
            run_origin.y += run.advance.y;
        }
        output
    }
}

/// Pluggable shaping boundary. Implementations may use HarfBuzz, CoreText,
/// DirectWrite, or another shaping engine without adding that dependency to
/// `cui-core`.
pub trait TextShaper {
    type Error;
    fn shape(&self, text: &str, font_size: f32) -> Result<Vec<ShapedRun>, Self::Error>;
}

/// Supplies advance widths for text fragments. Implementations should shape
/// complete runs where possible; the default helper is suitable for simple
/// fallback/test measurers only.
pub trait TextMeasurer {
    fn measure(&self, text: &str, font_size: f32) -> f32;
    fn line_height(&self, font_size: f32) -> f32 { font_size.max(1.0) * 1.35 }
}

/// Deterministic approximation useful for headless tests and bootstrap UI.
/// Production renderers should use real font shaping and metrics.
#[derive(Clone, Copy, Debug, Default)]
pub struct ApproximateMeasurer;

impl TextMeasurer for ApproximateMeasurer {
    fn measure(&self, text: &str, font_size: f32) -> f32 {
        let em = font_size.max(1.0);
        text.chars().map(|c| {
            if c.is_whitespace() { em * 0.33 }
            else if c.is_ascii_punctuation() { em * 0.38 }
            else if c.is_ascii() { em * 0.56 }
            else { em }
        }).sum()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextWrap { #[default] Word, Character, None }

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextAlign { #[default] Start, Center, End }

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextLayoutOptions {
    pub font_size: f32,
    pub max_width: f32,
    pub wrap: TextWrap,
    pub align: TextAlign,
    pub line_height: Option<f32>,
}

impl Default for TextLayoutOptions {
    fn default() -> Self {
        Self { font_size: 14.0, max_width: f32::INFINITY, wrap: TextWrap::Word,
            align: TextAlign::Start, line_height: None }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct TextLine {
    /// UTF-8 byte range in the original source string (excluding newline).
    pub bytes: Range<usize>,
    pub width: f32,
    pub origin: Point,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TextLayout {
    pub lines: Vec<TextLine>,
    pub size: crate::Size,
    pub line_height: f32,
    source_len: usize,
}

impl TextLayout {
    pub fn new(text: &str, options: TextLayoutOptions, measurer: &impl TextMeasurer) -> Self {
        let max_width = if options.max_width.is_finite() { options.max_width.max(0.0) } else { f32::INFINITY };
        let line_height = options.line_height.unwrap_or_else(|| measurer.line_height(options.font_size)).max(1.0);
        let mut ranges = Vec::<Range<usize>>::new();
        let mut start = 0usize;
        let mut cursor = 0usize;
        let mut last_break: Option<(usize, usize)> = None;
        let mut current = String::new();

        while cursor < text.len() {
            let ch = text[cursor..].chars().next().expect("cursor is on a char boundary");
            let next = cursor + ch.len_utf8();
            if ch == '\n' {
                ranges.push(start..cursor);
                start = next; cursor = next; current.clear(); last_break = None;
                continue;
            }
            current.push(ch);
            let measured = measurer.measure(&current, options.font_size);
            if options.wrap != TextWrap::None && measured > max_width && cursor > start {
                let split = if options.wrap == TextWrap::Word {
                    last_break.filter(|(byte, _)| *byte > start).map(|(_, after)| after).unwrap_or(cursor)
                } else { cursor };
                ranges.push(start..split);
                start = split;
                current = text[start..next].to_owned();
                last_break = None;
            }
            if ch.is_whitespace() { last_break = Some((cursor, next)); }
            cursor = next;
        }
        if start <= text.len() { ranges.push(start..text.len()); }
        // The final range also represents empty input and a trailing newline.

        let mut lines = Vec::with_capacity(ranges.len());
        let mut widest: f32 = 0.0;
        for (index, bytes) in ranges.into_iter().enumerate() {
            let width = measurer.measure(&text[bytes.clone()], options.font_size);
            widest = widest.max(width);
            let x = match options.align {
                TextAlign::Start => 0.0,
                TextAlign::Center if max_width.is_finite() => ((max_width - width) * 0.5).max(0.0),
                TextAlign::End if max_width.is_finite() => (max_width - width).max(0.0),
                _ => 0.0,
            };
            lines.push(TextLine { bytes, width, origin: Point { x, y: index as f32 * line_height } });
        }
        Self { size: crate::Size { width: widest, height: lines.len() as f32 * line_height }, lines, line_height, source_len: text.len() }
    }

    pub fn line_count(&self) -> usize { self.lines.len() }

    /// Returns the closest UTF-8 byte boundary for a point in layout-local coordinates.
    pub fn hit_test(&self, text: &str, point: Point, font_size: f32, measurer: &impl TextMeasurer) -> usize {
        let index = ((point.y.max(0.0) / self.line_height).floor() as usize).min(self.lines.len().saturating_sub(1));
        let Some(line) = self.lines.get(index) else { return 0; };
        let slice = &text[line.bytes.clone()];
        let target = (point.x - line.origin.x).max(0.0);
        let mut best = line.bytes.start;
        let mut best_distance = target;
        let mut prefix = String::new();
        for (offset, ch) in slice.char_indices() {
            let before = measurer.measure(&prefix, font_size);
            prefix.push(ch);
            let after = measurer.measure(&prefix, font_size);
            let midpoint = (before + after) * 0.5;
            let distance = (target - midpoint).abs();
            if distance < best_distance { best_distance = distance; best = line.bytes.start + offset + ch.len_utf8(); }
        }
        if target >= line.width { line.bytes.end } else { best.min(self.source_len) }
    }

    /// Rectangles covering a byte-range selection, one per affected visual line.
    pub fn selection_rects(&self, text: &str, range: Range<usize>, font_size: f32, measurer: &impl TextMeasurer) -> Vec<Rect> {
        let start = snap_boundary(text, range.start.min(self.source_len));
        let end = snap_boundary(text, range.end.min(self.source_len));
        let (start, end) = if start <= end { (start, end) } else { (end, start) };
        if start == end { return Vec::new(); }
        self.lines.iter().map(|line| {
            let a = start.max(line.bytes.start).min(line.bytes.end);
            let b = end.max(line.bytes.start).min(line.bytes.end);
            let prefix_a = &text[line.bytes.start..a];
            let prefix_b = &text[line.bytes.start..b];
            let x0 = line.origin.x + measurer.measure(prefix_a, font_size);
            let x1 = line.origin.x + measurer.measure(prefix_b, font_size);
            Rect::new(x0, line.origin.y, (x1 - x0).max(0.0), self.line_height)
        }).filter(|rect| rect.width > 0.0).collect()
    }

    /// Caret rectangle for a UTF-8 byte offset.
    pub fn caret_rect(&self, text: &str, byte: usize, font_size: f32, measurer: &impl TextMeasurer) -> Rect {
        let byte = snap_boundary(text, byte.min(self.source_len));
        let line = self.lines.iter().find(|line| byte >= line.bytes.start && byte <= line.bytes.end)
            .or_else(|| self.lines.last());
        let Some(line) = line else { return Rect::default(); };
        let prefix = &text[line.bytes.start..byte.clamp(line.bytes.start, line.bytes.end)];
        Rect::new(line.origin.x + measurer.measure(prefix, font_size), line.origin.y, 1.0, self.line_height)
    }
}

fn snap_boundary(text: &str, byte: usize) -> usize {
    let mut value = byte.min(text.len());
    while value > 0 && !text.is_char_boundary(value) { value -= 1; }
    value
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wraps_and_preserves_explicit_newlines() {
        let layout = TextLayout::new("one two\nthree", TextLayoutOptions { max_width: 30.0, font_size: 10.0, ..Default::default() }, &ApproximateMeasurer);
        assert_eq!(layout.line_count(), 3);
        assert_eq!(layout.lines[0].bytes.start, 0);
        assert!(layout.size.height >= layout.line_height * 3.0);
    }
    #[test]
    fn trailing_newline_creates_exactly_one_empty_line() {
        let layout = TextLayout::new("line\n", TextLayoutOptions::default(), &ApproximateMeasurer);
        assert_eq!(layout.line_count(), 2);
        assert_eq!(layout.lines[1].bytes, 5..5);
    }

    #[test]
    fn caret_and_selection_use_utf8_byte_boundaries() {
        let text = "AéB";
        let layout = TextLayout::new(text, TextLayoutOptions { wrap: TextWrap::None, ..Default::default() }, &ApproximateMeasurer);
        let caret = layout.caret_rect(text, 2, 14.0, &ApproximateMeasurer);
        assert!(caret.x > 0.0);
        let selection = layout.selection_rects(text, 1..3, 14.0, &ApproximateMeasurer);
        assert_eq!(selection.len(), 1);
        assert!(selection[0].width > 0.0);
    }
    #[test]
    fn hit_testing_returns_valid_utf8_boundary() {
        let text = "AéB";
        let layout = TextLayout::new(text, TextLayoutOptions { wrap: TextWrap::None, ..Default::default() }, &ApproximateMeasurer);
        let byte = layout.hit_test(text, Point { x: 100.0, y: 2.0 }, 14.0, &ApproximateMeasurer);
        assert!(text.is_char_boundary(byte));
        assert_eq!(byte, text.len());
    }

    #[test]
    fn shaped_runs_preserve_visual_order_and_apply_offsets() {
        let text = "abcאב";
        let runs = vec![
            // The bidi engine chose RTL-first visual run order although this
            // run follows the LTR text in logical source order.
            ShapedRun { source: 3..7, direction: TextDirection::RightToLeft,
                glyphs: vec![ShapedGlyph { glyph_id: 20, cluster: 5..7, advance: Point { x: 6.0, y: 0.0 }, offset: Point { x: 0.0, y: 0.0 } },
                            ShapedGlyph { glyph_id: 21, cluster: 3..5, advance: Point { x: 6.0, y: 0.0 }, offset: Point { x: 0.0, y: 0.0 } }],
                advance: Point { x: 12.0, y: 0.0 }, ascent: 9.0, descent: 3.0 },
            ShapedRun { source: 0..3, direction: TextDirection::LeftToRight,
                glyphs: vec![ShapedGlyph { glyph_id: 10, cluster: 0..1, advance: Point { x: 5.0, y: 0.0 }, offset: Point { x: 1.0, y: 2.0 } }],
                advance: Point { x: 5.0, y: 0.0 }, ascent: 9.0, descent: 3.0 },
        ];
        let shaped = ShapedText::new(text, runs).unwrap();
        let glyphs = shaped.positioned_glyphs(Point { x: 2.0, y: 4.0 });
        assert_eq!(glyphs.iter().map(|g| g.glyph_id).collect::<Vec<_>>(), vec![20, 21, 10]);
        assert_eq!(glyphs[0].position, Point { x: 2.0, y: 4.0 });
        assert_eq!(glyphs[2].position, Point { x: 15.0, y: 6.0 });
        assert_eq!(glyphs[0].direction, TextDirection::RightToLeft);
    }

    #[test]
    fn shaped_text_rejects_invalid_utf8_cluster_ranges() {
        let text = "é";
        let run = ShapedRun { source: 0..2, direction: TextDirection::LeftToRight,
            glyphs: vec![ShapedGlyph { glyph_id: 1, cluster: 1..2, advance: Point { x: 1.0, y: 0.0 }, offset: Point::default() }],
            advance: Point { x: 1.0, y: 0.0 }, ascent: 1.0, descent: 0.0 };
        assert!(matches!(ShapedText::new(text, vec![run]), Err(ShapedTextError::InvalidCluster { .. })));
    }
}
