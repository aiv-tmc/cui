# CUI components

CUI 1.21 introduced reusable component templates through an explicit host-owned registry. This is the first component expansion layer; it is intentionally available through Rust while the declarative grammar is being extended. Component definitions are ordinary CUI element trees and therefore use the same layout, input, semantics, and rendering pipeline as parsed `.cui` documents.

## Define and register

```rust
use std::collections::BTreeMap;
use cui::{
    ComponentDefinition, ComponentProperty, ComponentRegistry, Element,
    PropertyValue, Widget, WidgetId, Color,
};

let template = Element::new(WidgetId(1), Widget::Container)
    .child(Element::new(
        WidgetId(2),
        Widget::Text {
            value: "Hello, {{name}}".into(),
            size: 20.0,
            color: Color::WHITE,
        },
    ));

let mut components = ComponentRegistry::new();
components.register(
    ComponentDefinition::new("Greeting", template)
        .property(ComponentProperty::required("name"))
        .property(ComponentProperty::with_default(
            "subtitle", PropertyValue::Text("Welcome".into()),
        )),
)?;

let properties = BTreeMap::from([
    ("name".into(), PropertyValue::Text("Ada".into())),
]);
let instance = components.instantiate("Greeting", &properties, vec![], WidgetId(100))?;
```

## Slots

A component can designate a child node as its content slot. The path is a sequence of child indices from the component root. Caller-supplied elements are appended to that node's children. An empty path targets the root itself. If the configured slot path does not exist, expansion fails without returning a partial tree.

```rust
let panel = ComponentDefinition::new("Panel", panel_tree)
    .slot_at(vec![0]); // first child receives caller content
```

## Property rules

- Property names use ASCII identifiers (`letter`/`_`, then letters, digits, `_`, `-`).
- Values are typed as `Text`, finite `Number`, or `Boolean`.
- Use `required_text`, `required_number`, and `required_boolean` when a required property's type must be explicit.
- `with_default` infers and enforces the default's type; `typed_default` allows an explicit type declaration.
- A mismatched default or supplied value is rejected before expansion.
- Required properties must be supplied; defaults are used otherwise.
- Unknown supplied properties are errors.
- `{{property}}` interpolation is supported in text, labels, placeholders, and media sources.
- Interpolation is plain text substitution, never code evaluation.
- Expanded nodes receive fresh sequential IDs starting at the caller-provided `WidgetId`.

## Slots

Slot paths are validated even when the caller supplies no content. This catches stale component definitions at registration/use time rather than hiding an invalid slot until a caller happens to fill it.

## Imports and declarative syntax status

The registry is deliberately independent of filesystem access. Applications may load component source files themselves and register the resulting trusted templates. CUI core does not interpret paths or access the network. Markup-level `Component`/`Use` syntax and a host-supplied import resolver are planned next; they are not part of 1.21 yet.


## Named slots (1.25.0)

A component can expose multiple insertion points. Paths are child indices relative to the component root. The default slot is created automatically at the root.

```rust
let definition = ComponentDefinition::new("Card", root)
    .named_slot("header", vec![0])
    .named_slot("body", vec![1])
    .named_slot("footer", vec![2]);
registry.register(definition)?;

let slots = BTreeMap::from([
    ("header".into(), vec![header_element]),
    ("body".into(), vec![body_element]),
    ("footer".into(), vec![footer_element]),
]);
let expanded = registry.instantiate_with_slots("Card", &properties, slots, WidgetId(1))?;
```

`instantiate` remains available and supplies children to the `default` slot. Unknown slot names and invalid paths are errors. IDs are remapped over the entire expanded tree. This API does not yet declare components in `.cui` source; declarative component syntax requires the separate AST/compiler stage on the roadmap.
