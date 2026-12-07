# Writing an application

Implement the `Application` trait:

```rust
use cui::*;

struct Counter { value: i32, meta: AppMetadata }

impl Application for Counter {
    fn metadata(&self) -> AppMetadata { self.meta.clone() }

    fn view(&mut self, ctx: &mut BuildContext) -> Element {
        let theme = ctx.theme();
        Element::new(WidgetId(0), Widget::Container)
            .with_layout(Layout { axis: Axis::Vertical, gap: theme.spacing, ..Default::default() })
            .child(Element::new(WidgetId(1), Widget::Text {
                value: format!("{}", self.value), size: 32.0, color: theme.text }))
            .child(Element::new(WidgetId(2), Widget::Button { label: "+1".into(), enabled: true }))
    }

    fn on_action(&mut self, action: Action) -> Vec<AppCommand> {
        if let Action::Clicked(id) = action {
            if id == WidgetId(2) { self.value += 1; }
        }
        vec![AppCommand::RequestRedraw]
    }
}
```

- `metadata()` identifies the app (`AppId::new("vendor.name")`).
- `view()` is re-run whenever state changes; keep widget ids stable.
- `on_action()` reacts to `Action::Clicked / TextChanged / SliderChanged /
  ToggleChanged / Scrolled`. Return
  `AppCommand::RequestRedraw` to schedule a new frame,
  `AppCommand::SetWindowTitle` to rename the window.

## Input model

The host feeds normalized `InputEvent`s (pointer, wheel, touch, keys, text)
to `Ui::dispatch`; CUI handles focus, hover, scrolling and text editing and
emits actions. Nothing in the engine blocks — hosts own the event loop.

## Accessibility

Set `Semantics` on elements (role, label); `Ui::accessibility_tree()`
exports a platform-agnostic tree. See `docs/reference/FONT_RASTERIZATION.md`
for text rendering and glyph caching.
