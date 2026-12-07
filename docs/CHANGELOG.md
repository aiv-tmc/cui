## 1.42.0

- Linked component modules now retain canonical source identity for every local and imported component declaration.
- Added `ComponentModule::identity()` and `component_origin()` for tooling, diagnostics and editor integrations.
- Nested imports preserve the identity of the deepest module that actually declares each component.
- Component cache entries now retain their canonical identity.
- Added tests for direct and nested imported declaration provenance.

## 1.41.0

- Added path-qualified runtime source origins: hosts can attach a canonical module identity and exact source text when creating a runtime.
- Added `DocumentRuntime::source_identity` and `source_origin`, resolving widget spans into path, line, Unicode-scalar column, and byte offsets.
- Added `ComponentModule::compile_runtime_from` for single-source component modules.
- Added a Unicode-aware regression test for runtime source origin resolution.
- Imported component templates still need per-node module provenance; linked-module compilation must not yet be treated as fully path-qualified.

## 1.40.0

- Preserve original UTF-8 byte offsets while removing leading `<Import>` declarations from the parser input. Imports are now masked with same-byte-length whitespace, so diagnostics and source spans remain aligned with the original file.
- Add regression coverage for Unicode import paths, unchanged source lengths, and parse errors following imported declarations.
- Add `LoadedDocument::locate_error` to resolve parser error offsets against the original bundle source.

## 1.39.0

- Added `SourceIndex`, a compact per-file UTF-8 line index for resolving byte offsets to one-based line and Unicode-scalar columns.
- Added safe span-to-range conversion with explicit rejection of invalid UTF-8 boundaries, reversed ranges, and out-of-range offsets.
- Added `LoadedDocument::locate` and `locate_span` helpers for original bundle source files.
- Added regression tests for Unicode, CRLF, empty lines, end-of-file offsets, and bundle source locations.

# Changelog

## 1.39.0

- Added unified `DocumentLoader::load_styled` for `.cui` bundles and companion `.cuis` stylesheets.
- Added markup `class` and `data-*` selector metadata extraction without changing `UiDocument` or `Element` public layouts.
- Added `StyledDocument` with repeatable responsive style evaluation from the original unstyled tree and runtime handoff.
- Added path confinement, aggregate size checks, stylesheet diagnostics, and integration tests.

- Added compound selectors with multiple `.class` requirements and multiple `[attribute]` / `[attribute="value"]` requirements.
- Selector matching now requires every class and attribute term in a compound selector to match the same element metadata.
- Specificity counts every class and attribute term, with bounded arithmetic.
- Added regression coverage for complete and incomplete compound selector matches.

## 1.36.0

- Added nested `@media` stylesheet blocks with min/max viewport width and height conditions.
- Added explicit device-class media conditions for desktop, laptop, tablet, phone, television, watch, and VR.
- Added `StyleEnvironment` and `apply_with_environment`; responsive evaluation is host-driven and does not query OS state.
- Added nested-condition intersection and validation for invalid features, contradictory ranges, and invalid viewport dimensions.
- Reworked stylesheet block scanning to support nested braces while ignoring braces inside comments.

## 1.35.0

- Added non-breaking external `StyleContext` metadata for class and attribute selectors (`.class`, `[attr]`, `[attr=value]`).
- Added stylesheet control of layout gap, padding, alignment, and justification.
- Added tests for selector metadata and layout declarations.

## 1.34.0

- Implemented deterministic CSS-like cascade ordering by selector specificity (ID, pseudo-class, type) and source order.
- Added regression tests for specificity precedence and equal-specificity source ordering.
- Existing `.cuis` subset and runtime-neutral style application remain compatible.

# Changelog

## 1.34.0

- Added the first `.cuis` style engine with bounded CSS-like syntax.
- Added type, numeric WidgetId, `:hover`, and `:disabled` selectors.
- Added design tokens via `:tokens` and `var(--token)` resolution.
- Added background, foreground, border, border-width, radius, and opacity declarations.
- Added strict parsing, unsupported-property rejection, finite/non-negative numeric checks, opacity bounds, and stylesheet size/rule limits.
- Style application is explicit and host-driven; CUI does not inspect OS state or install file watchers.

## 1.34.0

- Added `ComponentCache`, a process-local parsed-module cache keyed by host-supplied canonical identity.
- Unchanged source returns a cloned cached module; changed source reparses and replaces the entry.
- Added explicit `invalidate`, `clear`, and hit/miss/entry statistics for integration with host file watchers.
- Added regression tests for cache hits, changed-source replacement, invalidation, and failed-parse non-caching.
- Cache intentionally does not perform filesystem I/O or claim dependency-graph incremental relinking; hosts own file watching and import resolution.


## 1.34.0

- Added a runtime source map from generated `WidgetId` values to original syntax byte spans.
- Exposed `DocumentRuntime::source_span` so hosts and developer tools can locate declarative widgets in their source.
- Preserved source offsets and line/column diagnostics during direct AST lowering; invalid widget properties now point to the originating element instead of byte zero.
- Kept source-map storage optional for legacy `UiDocument::parse` and programmatically constructed `Element` trees.
- Added tests for source-span propagation and line-aware lowering diagnostics.
- Imported-module provenance is not yet fully path-qualified; this release maps byte spans and is accurate for root-module declarations.


## 1.30.0

- Replaced the declarative component compiler's AST-to-markup serialization/reparse step with direct lowering from `SyntaxDocument` into the existing `Element` runtime model.
- Direct lowering preserves widget IDs, `key` lookup, and named `on-click` handlers without a second parser pass.
- Reuses the same widget/property validation path as the legacy document parser.

## 1.28.0 — component module linking

- Added `<Import src="..." as="..."/>` with explicit component namespaces.
- Added opt-in component exports using `export="true"`; non-exported declarations stay private to their source module.
- Added host-driven recursive module resolution through `ComponentModule::parse_linked` and `parse_linked_from`.
- Added nested namespace qualification and canonical-identity import-cycle detection, including cycles returning to the root when its identity is supplied.
- Kept filesystem access outside the compiler; hosts remain responsible for path resolution and confinement.
- Added tests for direct imports, nested imports, namespaced component use, and import cycles.
- Expanded AST remains a `SyntaxDocument`; runtime lowering and cross-file source provenance are still pending.

## 1.27.0 — declarative component compiler (initial)

- Added `component_language::ComponentModule` for `<Module>` documents with reusable `<Component>` declarations and one entry tree.
- Added typed `<Property>` declarations (`text`, `number`, `boolean`) with defaults and validation.
- Added `<Use>` expansion, default and named `<Slot>` insertion, and `<Fill slot="...">` content.
- Added property interpolation in text and attribute values; interpolation is data substitution only and does not execute code.
- Added recursive-component detection, expansion depth and node limits, unknown-property checks, and duplicate-slot-fill checks.
- Exposed compiler types through `cui_core::declarative`.
- Existing `UiDocument`, Rust component registry, and runtime APIs remain unchanged.
- This is the first component-language vertical slice; imported component exports, file provenance maps, and direct lowering to `Element` remain upcoming.

## 1.26.0 — source-preserving syntax tree

- Added public `syntax` module with `SyntaxDocument`, `Node`, `ElementNode`, `Attribute`, and `SourceSpan`.
- Parse markup into a lossless structural layer before semantic widget construction.
- Preserve element, attribute, text, opening-tag, and closing-tag byte spans.
- Permit unknown tag names at syntax level so later compiler passes can resolve user components.
- Validate matching tags, duplicate attributes, comments, entities, nesting, byte size, and node count.
- Decode named and numeric XML character references; reject unknown or invalid entities.
- Existing `UiDocument` parser and runtime API remain unchanged for compatibility.

## 1.25.0 — named component slots

- Added named insertion points to reusable component definitions.
- Added `ComponentRegistry::instantiate_with_slots` for independently populated slots.
- Kept `instantiate` as a compatibility API targeting the `default` slot.
- Validate slot names and paths and reject unknown slot inputs before expansion.
- Remap IDs across the expanded template and all inserted slot content.

## 1.24.0 — bundle source catalog and source-aware diagnostics

- Retain original source files in loaded bundles and expose path-aware diagnostics.
