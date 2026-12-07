use cui::declarative::{SourceIndex, SourceSpan};

fn main() {
    let source = "<Column>\n  <Text>Привет</Text>\n</Column>";
    let index = SourceIndex::new(source);
    let start = source.find("Привет").expect("text node");
    let span = SourceSpan { start, end: start + "Привет".len() };
    let range = index.locate_span(span).expect("valid UTF-8 span");
    println!("{}:{}-{}:{}", range.start.line, range.start.column, range.end.line, range.end.column);
}
