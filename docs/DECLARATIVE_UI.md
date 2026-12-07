# CUI declarative UI engine

CUI is evolving from a widget SDK into a document-driven UI engine. Both markup
and Rust-built trees compile into the same `Element` tree and use the same `Ui`
layout, input, accessibility and rendering pipeline.

## Two authoring modes

### File-based markup

A host reads a `.cui` file (or obtains its contents from a package/resource) and
passes UTF-8 text to the core parser. Core intentionally does not open files or
perform network requests.

```rust
let document = cui::declarative::UiDocument::parse(markup)?;
let mut runtime = document.into_runtime();
let draw_list = runtime.layout(viewport);
```

### Embedded Rust tree

```rust
let root = Element::new(id, Widget::Container)
    .child(Element::new(title_id, Widget::Text {
        value: "Hello".into(), size: 24.0, color: Color::WHITE,
    }));
let mut runtime = UiDocument::from_element(root).into_runtime();
```

Both modes share `DocumentRuntime`, `Ui`, `DrawList`, input dispatch and
renderer backends. A Rust application may also keep using the lower-level
`Element` and `Ui` APIs directly.

## Initial markup grammar

```xml
<Column gap="12" padding="16" background="#171B24">
  <Text size="24" color="#FFFFFF">Welcome</Text>
  <Row gap="8" align="center">
    <Button key="save" on-click="document.save">Save</Button>
    <Toggle key="enabled" checked="true" label="Enabled" />
  </Row>
</Column>
```

Supported elements: `View`, `Container`, `Column`, `Row`, `Text`, `Label`,
`Button`, `IconButton`, `Toggle`, `TextField`, `Slider`, `Progress`, `Divider`,
`Image`, `Video`, and `Spacer`.

Common attributes: `key`, `on-click`, `gap`, `padding`, `width`, `height`, `flex`, `align`,
`justify`, `background`, `foreground`, `border`, `border-width`, `radius`,
`opacity`, `accessibility-label`, and `accessibility-description`. Widget-specific
attributes include `value`, `label`, `size`, `color`, `enabled`, `checked`,
`placeholder`, `min`, `max`, `step`, `source`, and `fit`.

Colors use `#RRGGBB` or `#RRGGBBAA`. Padding accepts one, two, or four
space-separated finite numbers. `key` values must be unique. `on-click` values
are opaque handler names: CUI never executes code from markup. The application
receives runtime actions and decides what a handler is allowed to do. Unknown
attributes are rejected (rather than silently ignored), and duplicate attributes
are errors. Parser diagnostics include a one-based line and Unicode-character
column plus the original UTF-8 byte offset.

## Security and responsibility boundary

Markup is data, not executable code. It cannot access the filesystem, network,
clipboard, environment variables, process APIs or arbitrary Rust functions.
The host resolves named actions against an explicit application-owned handler
registry. External resources are descriptors; the host performs permission
checks and asynchronous loading. The parser currently enforces a 4 MiB source
limit, 128 levels of nesting and 100,000 elements to bound untrusted documents.

## Engine roadmap

The current parser is the first vertical slice, not a browser-equivalent finished
engine. Planned layers, in order:

1. **Document model:** source spans, schema/versioning, reusable components,
   parameter validation, slots and host-resolved include/import rules. The
   current 1.20 parser reports precise line/column locations; component expansion
   and source-map preservation remain upcoming work.
2. **Style engine:** standalone `.cuis` stylesheets, selectors, cascade,
   inheritance, variables, media/device queries and theme integration.
3. **Binding engine:** typed state bindings, property updates and incremental
   tree reconciliation without rebuilding the whole document.
4. **Layout engine:** intrinsic measurement, constraints, flex/grid, scrolling,
   virtualization and responsive breakpoints.
5. **Interaction engine:** declarative event bindings, keyboard navigation,
   pointer capture, gestures, focus and IME.
6. **Rendering/resources:** retained resource graph, async image/font loading,
   text shaping, GPU/CPU parity, animation and invalidation.
7. **Developer tooling:** diagnostics, live reload, inspector, accessibility
   tree viewer, document previewer and performance profiler.

Do not add JavaScript or arbitrary scripting to markup by default. Rust remains
the application logic language; declarative documents define UI structure and
presentation. A restricted expression/binding language may be considered later
only with a typed evaluator and explicit capability model.

## Source indexing

Parser spans use UTF-8 byte offsets so they can be sliced from their original source without loss. `SourceIndex` owns the immutable source snapshot, builds a compact line-start table once, and resolves offsets into one-based line and Unicode-scalar columns. Reuse the same index for multiple diagnostics:

```rust
use cui::declarative::{SourceIndex, SourceSpan};

let source = "<Text>λ</Text>";
let index = SourceIndex::new(source);
let start = source.find('λ').unwrap();
let range = index.locate_span(SourceSpan { start, end: start + 'λ'.len_utf8() }).unwrap();
assert_eq!((range.start.line, range.start.column), (1, 7));
```

For loaded bundles, `LoadedDocument::locate(path, offset)` and `locate_span(path, span)` resolve against the retained original file contents. Paths must be normalized bundle-relative paths.
