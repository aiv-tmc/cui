//! Compile a data-only component module into the shared CUI runtime.
use cui_core::declarative::ComponentModule;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let source = r#"<Module>
      <Component name="PrimaryAction">
        <Property name="label" type="text" default="Continue" />
        <Button on-click="continue">{{label}}</Button>
      </Component>
      <Column key="screen" gap="12">
        <Text>Welcome</Text>
        <Use component="PrimaryAction" label="Get started" />
      </Column>
    </Module>"#;

    let module = ComponentModule::parse(source)?;
    let mut runtime = module.compile_runtime()?;
    let _draw_list = runtime.layout(cui_core::Rect::new(0.0, 0.0, 640.0, 480.0));
    Ok(())
}
