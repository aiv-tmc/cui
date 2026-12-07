//! Run a declarative interface through the same runtime used by embedded trees.
use cui::{declarative::UiDocument, Rect};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // In a real app, the host reads `examples/counter.cui` and passes its text
    // to CUI. Keeping file I/O in the host makes the core sandbox-friendly.
    let source = include_str!("counter.cui");
    let mut runtime = UiDocument::parse(source)?.into_runtime();
    let draw_list = runtime.layout(Rect::new(0.0, 0.0, 640.0, 480.0));
    println!("{} draw commands", draw_list.commands.len());
    if let Some(button) = runtime.widget_id("increment") {
        println!("increment button id: {}", button.0);
    }
    Ok(())
}
