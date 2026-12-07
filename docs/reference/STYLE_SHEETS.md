# CUI style sheets (`.cuis`)

CUI provides a deterministic, bounded CSS-like style language. It is not browser CSS and never executes scripts. Applications parse stylesheets and apply them explicitly to an `Element` tree.

```cuis
:tokens {
  --surface: #20242D;
  --accent: #7697FF;
}

Container { background: var(--surface); radius: 12; gap: 8; padding: 12; }
Button { background: var(--accent); foreground: #FFFFFF; radius: 8; }
Button.primary { radius: 12; }
Button[variant="danger"] { opacity: 0.72; }
Button:hover { opacity: 0.86; }
Button:disabled { opacity: 0.45; }
#42 { border: #FFFFFF; border-width: 1; }
```

```rust
use cui::declarative::{ElementState, StyleContext, StyleSheet};
use cui::WidgetId;

let sheet = StyleSheet::parse(source)?;
let mut context = StyleContext::default();
context.set_classes(WidgetId(7), ["primary"]);
context.set_attribute(WidgetId(7), "variant", "danger");
sheet.apply_with_context(&mut root, ElementState { hovered: false }, &context)?;
```
Multiple class and attribute terms can be combined; all terms must match:

```cuis
Button.primary.compact[variant="danger"][role] {
    background: #B83245;
    radius: 6;
}
```

See `examples/compound-selectors.cuis` for a complete sample.

## Selectors and cascade

Supported selectors: `*`, widget type names (`Button`, `Text`, `Container`, etc.), numeric `#WidgetId`, multiple `.class` terms, multiple `[attribute]` / `[attribute="value"]` terms, and `:hover` / `:disabled`. Compound terms are conjunctive: every class and attribute must match. Comma-separated selector groups are supported. Class and attribute metadata lives in `StyleContext`, keyed by `WidgetId`; this avoids adding mandatory fields to the public `Element` struct. `UiDocument::parse_with_style_context` extracts `class` and `data-*` metadata from markup. `apply` remains available for sheets that do not use metadata selectors; `apply_with_context` enables them.

Matching rules are applied from lowest to highest specificity. The specificity tuple is `(ID, class/attribute/pseudo, type)`; each class and attribute contributes one class-level specificity point; later rules win when specificity is equal. The supported subset has no descendant or child combinators.

## Declarations

Visual declarations: `background`, `foreground`, `border`, `border-width`, `radius`, `opacity`.

Layout declarations: `gap`, `padding`, `padding-top`, `padding-right`, `padding-bottom`, `padding-left`, `align`, `justify`. Padding accepts one value (all sides), two values (vertical horizontal), or four values (top right bottom left). Alignment accepts `start`, `center`, `end`, `stretch`; justification accepts `start`, `center`, `end`, `space-between`.

Colors use `#RGB`, `#RRGGBB`, or `#RRGGBBAA`. Numeric values must be finite and non-negative; opacity is limited to 0..1. Tokens are declared in `:tokens` blocks and referenced using `var(--name)`.

## Responsive rules

`@media` blocks support explicit viewport constraints and host-provided device classes:

```cuis
Button { radius: 6; }
@media (max-width: 600px) {
  Button { radius: 12; padding: 12; }
}
@media (min-width: 900px) and (device: desktop) {
  Button { radius: 8; }
}
```

Supported features: `min-width`, `max-width`, `min-height`, `max-height` (logical pixels; the `px` suffix is optional), and `device` (`desktop`, `laptop`, `tablet`, `phone`, `television`, `watch`, `vr` / `vr-headset`). Conditions joined with `and` are conjunctive. Nested media blocks combine constraints; contradictory ranges are rejected. `:tokens` blocks must remain at the top level.

Hosts pass current dimensions and device class explicitly; CUI never queries the operating system or window server. `DocumentLoader::load_styled` loads a `.cui` bundle and companion `.cuis` as one `StyledDocument`; `apply_styles` can be called repeatedly after viewport changes and always starts from the original unstyled tree. The host still owns file watching and decides when to reload changed sources:

```rust
use cui::declarative::{ElementState, StyleContext, StyleEnvironment, StyleSheet};
use cui::DeviceClass;

sheet.apply_with_environment(
    &mut root,
    ElementState::default(),
    &StyleContext::default(),
    StyleEnvironment { width: 390.0, height: 844.0, device: DeviceClass::Phone },
)?;
```

Not yet supported: descendant combinators, typography/font declarations, theme inheritance, transitions, and automatic hot reload. Hosts own file watching and decide when to reapply a parsed stylesheet.
