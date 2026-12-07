# Changelog

All notable changes between the `1.42.1-peek` snapshot and this repaired
release (`1.42.1`).

## Fixed

- Workspace resolution: `cui-core` carried a prerelease version
  (`1.42.1-peek`) that no `version = "…"` requirement on its path
  dependencies could satisfy, so `cargo build` failed at the facade and
  `cui-render-wgpu` had to live outside the workspace. Versions are unified
  to `1.42.1` and the `exclude` list is gone — one `cargo build` covers the
  whole workspace.
- Stale `Cargo.lock` (referenced crates and versions no longer in the tree)
  removed; it regenerates on first build.
- `cui-render-wgpu` depended on `cui-core` `1.24.0`; path dependency now
  tracks the workspace crate directly.
- `scripts/check.sh` validated only part of the tree; it now runs
  fmt/check/clippy/test across the whole workspace.

## Added

- `examples/render_png.rs`: a runnable, dependency-light demo that renders a
  UI to `out.png` with the CPU software renderer — no window server or GPU
  needed. Requires the `image` dev-dependency.
- Default feature `software-renderer` on the facade so examples work with a
  plain `cargo run --example …`.
- Documentation: book under `docs/` (quickstart, architecture, widgets,
  applications, rendering, ColibryShell), curated reference notes under
  `docs/reference/`, fresh README.
- rustdoc coverage for all previously undocumented public items in
  `cui-core` and the software renderer.

## Fixed (follow-up)

- `component.rs`: added the elided lifetime on `element_at_path`.
- `document.rs`: recursive `lower` calls now pass the source map through.
- `bundle.rs`: `diagnostic` ties the returned `SourceDiagnostic` lifetime to
  `path` as well as `self`/`error`.
- `style.rs`: `Widget::Selection` participates in style matching via the
  universal `Any` selector kind.

## Unchanged

- Public API of `cui-core` and the facade — no breaking renames in this
  release.
