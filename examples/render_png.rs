//! Renders a small UI to `out.png` using the CPU software renderer.
//!
//! Run with: `cargo run --example render_png`

use cui::{
    Action, AppCommand, AppId, AppMetadata, Application, Axis, BuildContext, Element, Insets,
    Layout, Semantics, Style, Widget, WidgetId,
};

const ID_INC: WidgetId = WidgetId(1);
const ID_DEC: WidgetId = WidgetId(2);

struct Demo {
    count: i32,
    meta: AppMetadata,
}

impl Application for Demo {
    fn metadata(&self) -> AppMetadata {
        self.meta.clone()
    }

    fn view(&mut self, ctx: &mut BuildContext) -> Element {
        let theme = ctx.theme();
        Element::new(WidgetId(0), Widget::Container)
            .with_layout(Layout {
                axis: Axis::Vertical,
                gap: theme.spacing * 2.0,
                padding: Insets::all(theme.spacing * 2.0),
                ..Default::default()
            })
            .with_style(Style {
                background: theme.surface,
                ..Default::default()
            })
            .with_semantics(Semantics {
                role: cui::AccessibilityRole::Generic,
                label: "render_png demo".into(),
                ..Default::default()
            })
            .child(
                Element::new(WidgetId(10), Widget::Text {
                    value: format!("Count: {}", self.count),
                    size: 28.0,
                    color: theme.text,
                })
                .with_semantics(Semantics { role: cui::AccessibilityRole::Text, ..Default::default() }),
            )
            .child(
                Element::new(WidgetId(11), Widget::Text {
                    value: "Rendered headlessly with the CUI software renderer.".into(),
                    size: 15.0,
                    color: theme.text_muted,
                }),
            )
            .child(
                Element::new(ID_DEC, Widget::Button { label: "- Decrement".into(), enabled: true })
                    .with_style(Style {
                        background: theme.surface_elevated,
                        foreground: theme.text,
                        radius: theme.radius_medium,
                        ..Default::default()
                    }),
            )
            .child(
                Element::new(ID_INC, Widget::Button { label: "+ Increment".into(), enabled: true })
                    .with_style(Style {
                        background: theme.accent,
                        foreground: theme.text,
                        radius: theme.radius_medium,
                        ..Default::default()
                    }),
            )
    }

    fn on_action(&mut self, action: Action) -> Vec<AppCommand> {
        match action {
            Action::Clicked(id) if id == ID_INC => self.count += 1,
            Action::Clicked(id) if id == ID_DEC => self.count -= 1,
            _ => {}
        }
        vec![AppCommand::RequestRedraw]
    }
}

fn main() {
    let mut app = Demo {
        count: 0,
        meta: AppMetadata {
            id: AppId::new("cui.demo.render_png").expect("valid app id"),
            name: "render_png".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: "Headless rendering demo".into(),
        },
    };
    let mut ctx = BuildContext::new(cui::AppEnvironment::default(), cui::Theme::COLIBRY_DARK);
    let root = app.view(&mut ctx);
    let mut ui = cui::Ui::new(root);
    let list = ui.layout(cui::Rect::new(0.0, 0.0, 480.0, 320.0));
    let mut renderer = cui::software::SoftwareRenderer::without_font();
    let pixels = renderer.render_rgba(cui::Size { width: 480.0, height: 320.0 }, &list);
    image::save_buffer("out.png", &pixels, 480, 320, image::ColorType::Rgba8).expect("write out.png");
    println!("wrote out.png");
}
