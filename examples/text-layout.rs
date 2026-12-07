use cui::text::{ApproximateMeasurer, TextAlign, TextLayout, TextLayoutOptions, TextWrap};
use cui::Point;

fn main() {
    let content = "A shared interface foundation for Colibry OS applications.";
    let measurer = ApproximateMeasurer;
    let layout = TextLayout::new(
        content,
        TextLayoutOptions {
            font_size: 16.0,
            max_width: 240.0,
            wrap: TextWrap::Word,
            align: TextAlign::Start,
            ..TextLayoutOptions::default()
        },
        &measurer,
    );

    let caret_byte = layout.hit_test(content, Point { x: 48.0, y: 2.0 }, 16.0, &measurer);
    let caret = layout.caret_rect(content, caret_byte, 16.0, &measurer);
    println!("{} lines; caret at ({:.1}, {:.1})", layout.line_count(), caret.x, caret.y);
}
