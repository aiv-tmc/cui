# CUI document bundles and imports

CUI 1.22 adds a host-resolved document loader. The core does not open files, perform network requests, or infer filesystem paths. The application supplies a resolver that maps normalized bundle-relative paths to UTF-8 source strings.

## Syntax

Imports appear before the document root and are self-closing:

```xml
<Import src="components/header.cui"/>
<Import src="./components/footer.cui"/>
<Column gap="12"><Text>Page content</Text></Column>
```

Each imported file is currently parsed as an independent `.cui` document and exposed in `LoadedDocument::modules`. This release establishes safe dependency loading; it does not yet export or instantiate component symbols across files.

## Rust API

```rust,ignore
use std::collections::BTreeMap;
use cui_core::bundle::DocumentLoader;
let sources = BTreeMap::from([
    ("app/main.cui", "<Import src=\"parts/header.cui\"/><Column/>"),
    ("app/parts/header.cui", "<Text>Header</Text>"),
]);
let bundle = DocumentLoader::load("app/main.cui", |path| sources.get(path).map(|s| (*s).to_owned()))?;
```

## Safety and limits

- Relative paths are resolved against the importing file and cannot escape the bundle.
- Absolute paths, backslashes, NUL bytes, traversal and non-`.cui` files are rejected.
- Import cycles are reported with their cycle chain.
- Limits: 256 files, 16 MiB aggregate source and 32 import levels.
- The host resolver is the only source of bytes; CUI Core has no I/O capability.
- Imports must precede the root element.


## Loading a styled application (CUI 1.38)

A host can load the entry document and its companion stylesheet as one unit. The resolver still owns all I/O; the engine validates both paths and applies the same bundle size budget. The stylesheet path is resolved relative to the entry `.cui` file:

```rust,ignore
use std::collections::BTreeMap;
use cui::declarative::{DocumentLoader, ElementState, StyleEnvironment};
use cui::DeviceClass;

let files = BTreeMap::from([
    ("app/main.cui", "<Column><Button class=\"primary\" data-variant=\"danger\">Delete</Button></Column>"),
    ("app/theme.cuis", "Button.primary[variant=\"danger\"] { radius: 8; }"),
]);
let mut view = DocumentLoader::load_styled("app/main.cui", "theme.cuis", |path| {
    files.get(path).map(|source| (*source).to_owned())
})?;
view.apply_styles(ElementState::default(), StyleEnvironment {
    width: 390.0, height: 844.0, device: DeviceClass::Phone,
})?;
let runtime = view.into_runtime(ElementState::default(), StyleEnvironment {
    width: 390.0, height: 844.0, device: DeviceClass::Phone,
})?;
```

`class` attributes are split on ASCII whitespace. Custom selector attributes use the `data-*` markup form; for example `data-variant=\"danger\"` is matched by `[variant=\"danger\"]`. `StyledDocument::apply_styles` always starts from the original unstyled tree, so applying it again after a viewport resize does not retain stale responsive declarations. The host remains responsible for detecting file changes and calling the API again.
