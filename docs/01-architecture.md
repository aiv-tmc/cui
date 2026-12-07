# Architecture

```
crates/
  cui-core          The engine: element tree, layout, input dispatch,
                    accessibility tree, retained draw commands, themes,
                    the CPU software renderer (feature `software-renderer`).
  cui-render-wgpu   Optional GPU backend that rasterizes draw commands with
                    wgpu (rounded rectangles, grain materials, clipping).
src/lib.rs          The `cui` facade crate: re-exports everything from
                    `cui-core` so applications depend on a single name.
examples/           Runnable, dependency-free demonstrations. Start with
                    `render_png` for visual output, `application` for the
                    interactive (headless input) application loop.
```

## Frame pipeline

1. The application builds an [`Element`] tree in `Application::view`.
2. `Ui::layout` performs flex-like layout and emits a `DrawList` — an ordered
   list of `DrawCommand`s (rects, text runs, borders) in final coordinates.
3. A renderer turns the `DrawList` into pixels (software rasterizer or the
   wgpu backend) or the host consumes it directly (ColibryShell composites
   application windows on the GPU).
4. Input flows the other way: the host feeds `InputEvent`s into
   `Ui::dispatch`, which routes them by hit-testing and returns `Action`s the
   application reacts to in `Application::on_action`.

Design invariants live in `docs/reference/ARCHITECTURE.md`; supported
platform matrix in `docs/reference/PLATFORM.md`.
