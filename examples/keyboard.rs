//! Keyboard interaction example for a platform adapter.
use cui::{Action, Color, Element, InputEvent, Layout, Rect, Semantics, Ui, Widget, WidgetId};

fn main() {
    let volume = Element::new(
        WidgetId(2),
        Widget::Slider { value: 0.5, min: 0.0, max: 1.0, step: 0.05 },
    )
    .with_semantics(Semantics {
        label: "Volume".into(),
        description: "Adjust output volume".into(),
        ..Semantics::default()
    });

    let root = Element::new(WidgetId(0), Widget::Container)
        .with_layout(Layout { gap: 12.0, ..Layout::default() })
        .child(Element::new(WidgetId(1), Widget::Button {
            label: "Apply".into(), enabled: true,
        }))
        .child(volume);

    let mut ui = Ui::new(root);
    let _draw_list = ui.layout(Rect::new(0.0, 0.0, 480.0, 240.0));

    for key in ["Tab", "Tab", "ArrowRight", "Shift+Tab", "Enter"] {
        let actions = ui.dispatch(InputEvent::KeyDown { key: key.into(), repeat: false });
        for action in actions {
            match action {
                Action::Clicked(id) => println!("activate widget {}", id.0),
                Action::SliderChanged { id, value } => println!("slider {} = {value:.2}", id.0),
                Action::FocusChanged(id) => println!("focus = {id:?}"),
                _ => {}
            }
        }
    }

    let _accent = Color::rgb(116, 151, 255);
}
