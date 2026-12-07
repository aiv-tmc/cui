# Declarative components (1.32.0)

The component compiler is a data-only AST pass. It does not evaluate code, access the filesystem, or create runtime widgets. A host parses a module and expands its component uses before passing the resulting syntax tree to the widget-lowering stage.

## Module shape

An application module contains component declarations and exactly one entry element. A component library may contain declarations and imports without an entry element:

```xml
<Module>
  <Component name="ActionCard">
    <Property name="title" type="text" default="Continue" />
    <Property name="enabled" type="boolean" default="true" />
    <Column gap="8">
      <Text>{{title}}</Text>
      <Slot name="actions" />
    </Column>
  </Component>

  <View>
    <Use component="ActionCard" title="Save" enabled="true">
      <Fill slot="actions">
        <Button on-click="save">Save</Button>
      </Fill>
    </Use>
  </View>
</Module>
```

Supported property types are `text`, `number`, and `boolean`. A property without a default is required. Numbers must parse to finite `f64` values; booleans are exactly `true` or `false`. Property interpolation uses `{{propertyName}}` in text and attribute values. It is plain string substitution, not an expression language.

`<Slot />` is the default slot. `<Slot name="toolbar" />` declares a named slot. A `<Use>` may supply direct child nodes to the default slot or use `<Fill slot="toolbar">...</Fill>` for named slots. Each declared slot must be supplied in this initial version. Multiple nodes in one fill are wrapped in a `Column` during expansion.

## Module imports and exports

A component library exports only declarations marked `export="true"`. Imports always use an explicit namespace, preventing accidental collisions with local components:

```xml
<Module>
  <Import src="components/buttons.cui" as="buttons" />
  <View>
    <Use component="buttons::PrimaryButton" label="Continue" />
  </View>
</Module>
```

The host resolves paths and supplies source text; the compiler itself does not access the filesystem. The resolver receives both the importing module identity and requested path, then returns a canonical identity plus source text. This lets the host resolve nested relative imports correctly. Imported library modules may omit an application entry element. Nested imports retain their namespace (`controls::buttons::PrimaryButton`). Non-exported declarations are not addressable through the public namespace; they are retained under a private namespace only so exported components can use internal helpers.

```rust
use cui_core::declarative::ComponentModule;

let module = ComponentModule::parse_linked_from(
    "/app/main.cui",
    app_source,
    |importer_identity, requested_path| {
        // Resolve relative to importer_identity, enforce allowed roots,
        // then return (canonical_identity, UTF-8 source).
        load_cui_module(importer_identity, requested_path)
    },
)?;
let expanded_syntax = module.expand()?;
```

`parse_linked` is a convenience variant when the caller does not have a root identity (it uses the synthetic identity `<entry>`). `parse_linked_from` is preferred because it also detects cycles that return to the root module. The linker limits a graph to 256 modules, 16 MiB of combined source, and 32 nested import levels. Non-exported declarations are retained under an internal `alias::__private::Name` namespace so exported components can use private helpers; they are not part of the library's documented public surface. Resolver errors are reported at the corresponding `<Import>` span.

## Compiling into the shared runtime

The component compiler can now continue past AST expansion and use the existing widget parser and runtime model:

```rust
let module = ComponentModule::parse_linked_from(
    "/app/main.cui", app_source,
    |importer, requested| load_cui_module(importer, requested),
)?;
let document = module.compile_document()?;
let mut runtime = document.into_runtime();

// Or construct the interactive runtime directly:
let mut runtime = module.compile_runtime()?;
```

`compile_document()` serializes the expanded syntax tree using escaped markup and passes it through the canonical `UiDocument::parse` implementation. This ensures the same widget/property validation, key registration, and event-handler mapping as ordinary declarative documents. `compile_runtime()` is a convenience wrapper around `compile_document()?.into_runtime()`. Unsupported widget tags and invalid widget attributes are rejected by the canonical parser.

The compiler now reaches the shared runtime; a direct AST-to-`Element` lowering pass and precise cross-file source-map remapping remain future work. Runtime parser diagnostics currently identify offsets in the generated expanded markup, not original template source spans.

## Limits and safety

Expansion is limited to 64 nested component expansions and 100,000 visited/expanded nodes. Module imports are limited to 32 nested import levels. Import cycles are rejected using canonical identities supplied by the host resolver. Recursive component references are rejected with a component chain. Unknown component names, unknown properties, missing required properties, invalid typed values, unknown slots, and duplicate slot fills are errors. Markup cannot execute code; event handler attributes remain opaque names for the host application to resolve.


## Runtime source mapping

`ComponentModule::compile_runtime()` produces a `DocumentRuntime` that retains a source map. Call `runtime.source_span(widget_id)` to retrieve the syntax byte range associated with a generated widget. The same mapping is available on `UiDocument::source_map` before conversion to runtime.

At this release, byte spans and line/column diagnostics are reliable for nodes originating in the root module. Imported declarations retain their original byte offsets, but canonical module paths are not yet carried into each expanded node; cross-file source identity is scheduled for 1.32.x. Legacy `UiDocument::parse` and `UiDocument::from_element` do not synthesize syntax spans.


## Parsed module cache

Hosts that repeatedly compile a declarative module can use `ComponentCache`. It is intentionally filesystem-agnostic:

```rust
use cui::declarative::ComponentCache;

let mut cache = ComponentCache::default();
let module = cache.parse("/app/main.cui", source)?;
let runtime = module.compile_runtime()?;
let stats = cache.stats();
println!("{} cache hits", stats.hits);
```

Use a canonical, normalized identity. When a file watcher reports a change, call `invalidate(identity)`; call `clear()` when application configuration invalidates the whole cache. A changed source string is also detected automatically on the next `parse`. This cache covers module parsing, not yet transitive dependency relinking or runtime diff application.


## Canonical component source identities (1.42.0)

When a host links a module graph, it should use `ComponentModule::parse_linked_from` and provide canonical identities from its resolver. `ComponentModule::identity()` returns the root identity, while `component_origin(name)` returns the canonical identity of the file that declared that component. For nested imports, the deepest declaring module is retained. These APIs expose declaration-level provenance; per-expanded-node and slot provenance is planned for a later release.
