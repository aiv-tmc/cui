//! Minimal application using the CUI application contract.
use cui::{
    AccessibilityRole, AppCommand, AppEnvironment, AppId, AppMetadata, Application,
    BuildContext, Color, Element, Layout, Semantics, Style, Theme, Ui, Widget,
};

struct HelloColibry {
    clicks: u32,
}

impl Application for HelloColibry {
    fn metadata(&self) -> AppMetadata {
        AppMetadata::new(
            AppId::new("org.colibry.hello").expect("valid application ID"),
            "Hello Colibry",
            env!("CARGO_PKG_VERSION"),
        )
        .with_description("A minimal native CUI application")
    }

    fn view(&mut self, context: &mut BuildContext) -> Element {
        let title = Element::new(
            context.allocate_id(),
            Widget::Text {
                value: format!("Hello, Colibry! ({})", self.clicks),
                size: 26.0,
                color: context.theme().text,
            },
        )
        .with_semantics(Semantics {
            role: AccessibilityRole::Text,
            label: "Hello Colibry".into(),
            ..Semantics::default()
        });

        let button = Element::new(
            context.allocate_id(),
            Widget::Button { label: "Open Colibry website".into(), enabled: true },
        )
        .with_layout(Layout { width: Some(220.0), height: Some(48.0), ..Layout::default() })
        .with_style(Style {
            background: context.theme().accent,
            foreground: Color::WHITE,
            radius: context.theme().radius_medium,
            ..Style::default()
        });

        Element::new(context.allocate_id(), Widget::Container)
            .with_layout(Layout {
                gap: context.theme().spacing * 2.0,
                padding: cui::Insets::all(24.0),
                ..Layout::default()
            })
            .child(title)
            .child(button)
    }

    fn on_action(&mut self, action: cui::Action) -> Vec<AppCommand> {
        if matches!(action, cui::Action::Clicked(_)) {
            self.clicks += 1;
            vec![AppCommand::OpenUri("https://colibry.org".into()), AppCommand::RequestRedraw]
        } else {
            Vec::new()
        }
    }
}

fn main() {
    let mut app = HelloColibry { clicks: 0 };
    let metadata = app.metadata();
    let mut context = BuildContext::new(AppEnvironment::default(), Theme::COLIBRY_DARK);
    let root = app.view(&mut context);
    let mut ui = Ui::new(root);
    let draw_list = ui.layout(cui::Rect::new(0.0, 0.0, 960.0, 640.0));
    println!("{} {} — {} draw commands", metadata.name, metadata.version, draw_list.commands.len());
}
