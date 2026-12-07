# Widgets, layout and styling

Every node is an [`Element`]:

```rust
Element::new(WidgetId(42), Widget::Button { label: "Save".into(), enabled: true })
    .with_layout(Layout { padding: Insets::all(8.0), ..Default::default() })
    .with_style(Style { background: theme.accent, radius: theme.radius_medium, ..Default::default() })
    .child(Element::new(WidgetId(43), Widget::Text { value: "inner".into(), size: 14.0, color: theme.text }))
```

## Widgets

| Widget | Purpose |
| --- | --- |
| `Container` | Groups children, applies layout/style, no own visuals |
| `Text { value, size, color }` | Label, heading or paragraph |
| `Button { label, enabled }` | Clickable action |
| `TextField { value, placeholder, editable }` | Single-line text input |
| `Toggle { checked, label }` | On/off switch |
| `Slider { value, min, max, step }` | Numeric input |
| `Progress { value }` | Determinate progress bar |
| `Divider` | Visual separator |
| `Image { source, fit }` | Raster image, scaled per `ImageFit` |
| `Spacer` | Empty layout filler |

`WidgetId` values are stable per widget across frames; actions are routed
back through them (see `03-application.md`).

## Layout

`Layout` controls flex-like arrangement: `axis` (vertical/horizontal),
`gap`, `padding` (`Insets`), `align`, `justify`, sizing (`width`, `height`,
`flex`), `scroll` for scrollable regions and `offset` for manual shifts.

## Styling

`Style` carries `background`, `foreground`, `radius`, `border`, `border_width`,
`opacity` and shadow fields. Colors are best taken from [`Theme`]
(`surface`, `text`, `text_muted`, `accent`, `danger`, `radius_*`, `spacing`)
so light/dark themes swap cleanly via `Theme::COLIBRY_DARK` /
`Theme::COLIBRY_LIGHT`.
