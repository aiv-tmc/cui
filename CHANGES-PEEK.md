# CUI 1.42.1-peek — changes relative to CUI 1.42.0

This is the CUI 1.42.0 snapshot extended for the Peek file previewer
(see `docs/CUI-UPSTREAM.md` in the Peek repository for the upstream proposal).
All changes are additive; default behavior of 1.42.0 is unchanged.

## `crates/cui-core/src/lib.rs` (+149/-5)

- `Layout::offset: Point` — post-layout translation of a child rect, flow
  unchanged; parents still clip children (pan/zoom viewport).
- `Widget::Image` is directly activatable (`Action::Clicked`) and joins the
  Tab focus cycle (`is_focusable`), keyboard parity with buttons.
- New `Widget::Selection { rect: Option<Rect>, color: Color }` — inert
  stroked-rectangle overlay, click-through, scrolls/clips with its parent.
- Scroll containers: `Layout::scroll: bool`, `UiState::scroll_offsets`,
  `Ui::scroll_by(id, delta) -> bool` (clamped against the layout-measured
  extent), `Action::Scrolled { id, delta }` routed from wheel input to the
  hovered scroller.
- New tests: `layout_offset_translates_child_without_changing_flow`,
  `primary_click_activates_image`, `selection_draws_overlay_and_stays_inert`,
  `scroll_container_clips_and_reports_extent`,
  `scroll_by_clamps_and_reports_change`.

## `crates/cui-core/src/document.rs` (+1)

- Declarative document parser constructs the two new `Layout` fields with
  their defaults.

## Versioning

`1.42.1-peek` marks this as the Peek-flavored patch over 1.42.0; it is not an
official CUI release. When the changes land upstream, drop this suffix.
