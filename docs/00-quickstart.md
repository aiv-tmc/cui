# Quickstart

CUI is a small, document-driven UI engine: you build a tree of [`Element`]s,
CUI lays it out, dispatches input to it and produces a retained list of
draw commands that any renderer can consume.

## Build and run in two commands

```sh
cargo build                          # builds the whole workspace
cargo run --example render_png       # renders a demo UI to out.png
```

No window server, GPU or system packages are required for the demo — it uses
the built-in CPU software renderer. See `04-rendering.md` for the wgpu
backend and `05-colibryshell.md` for running applications inside the
ColibryShell window manager.

## The smallest program

```rust,no_run
use cui::*;

let mut ctx = BuildContext::new(AppEnvironment::default(), Theme::COLIBRY_DARK);
let root = Element::new(WidgetId(0), Widget::Container)
    .child(Element::new(WidgetId(1), Widget::Text {
        value: "Hello, CUI".into(),
        size: 24.0,
        color: Color::WHITE,
    }));
let mut ui = Ui::new(root);
let draw_list = ui.layout(Rect::new(0.0, 0.0, 640.0, 480.0));

let mut renderer = cui::software::SoftwareRenderer::without_font();
let pixels = renderer.render_rgba(Size { width: 640.0, height: 480.0 }, &draw_list);
```

Continue with `02-widgets-and-layout.md` for the full widget set.
