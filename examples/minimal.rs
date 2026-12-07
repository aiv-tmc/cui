use cui::{
    AccessibilityRole, Axis, Color, Element, Insets, Layout, Rect, Semantics, Style,
    Ui, Widget, WidgetId,
};

fn main() {
    let root = Element::new(WidgetId(0), Widget::Container)
        .with_layout(Layout {
            axis: Axis::Vertical,
            gap: 12.0,
            padding: Insets::all(20.0),
            ..Layout::default()
        })
        .with_style(Style {
            background: Color::rgb(18, 20, 25),
            radius: 18.0,
            ..Style::default()
        })
        .child(
            Element::new(WidgetId(1), Widget::Text {
                value: "Welcome to CUI".into(),
                size: 24.0,
                color: Color::WHITE,
            })
            .with_semantics(Semantics {
                role: AccessibilityRole::Text,
                label: "Welcome to Colibry User Interface".into(),
                ..Semantics::default()
            }),
        )
        .child(
            Element::new(
                WidgetId(2),
                Widget::Button {
                    label: "Continue".into(),
                    enabled: true,
                },
            )
            .with_layout(Layout {
                width: Some(180.0),
                height: Some(48.0),
                ..Layout::default()
            })
            .with_style(Style {
                background: Color::rgb(70, 105, 220),
                foreground: Color::WHITE,
                radius: 12.0,
                ..Style::default()
            }),
        );

    let mut ui = Ui::new(root);
    let frame = ui.layout(Rect::new(0.0, 0.0, 800.0, 600.0));
    println!("CUI {} generated {} draw commands", cui::VERSION, frame.commands.len());
    println!("Accessibility root role: {:?}", ui.accessibility_tree().role);
}
