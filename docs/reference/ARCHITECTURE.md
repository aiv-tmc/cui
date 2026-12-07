# CUI architecture

CUI is a document-driven UI engine. It accepts either declarative `.cui` markup or a Rust-built element tree, normalizes both into the same retained element tree, and runs the same layout, interaction, accessibility and rendering pipeline. The markup parser is the first engine layer; stylesheets, typed bindings, incremental reconciliation and developer tooling are staged follow-ups.

## Design boundary

CUI is an application UI engine, not a window manager. The core crate must remain independent of Qt, GTK, Wayland, X11, WGPU, Vulkan, and the host operating system. Platform-specific crates may depend on CUI; the core must never depend on them.

## Layers

1. **Document frontend** — parses `.cui` markup into the canonical element tree. Embedded Rust construction enters at the same boundary. Markup is data-only and cannot execute code.
2. **Application model** — Peek and Colibry applications own domain data and application state, and implement the `Application` contract. `AppMetadata` identifies the app; `BuildContext` supplies theme/device/display data; `AppCommand` requests host-mediated side effects.
3. **CUI tree** — `Element`, `Widget`, `Layout`, `Style`, and `Semantics` describe the interface.
4. **Interaction runtime** — `Ui::dispatch` maps normalized platform events to semantic actions. Focus and hit testing are managed here.
5. **Layout runtime** — computes widget bounds in logical coordinates and emits an ordered `DrawList`.
6. **Renderer** — consumes `DrawList` and converts commands to pixels. The CPU renderer is optional; `cui-render-wgpu` is a separate optional GPU backend.
7. **Host adapter** — an application or platform host provides frame timing, display metrics, normalized input, window lifecycle, clipboard, accessibility and presentation. It is not part of CUI Core.

## Runtime flow

```text
.cui markup / embedded Rust -> canonical Element tree -> layout / input / accessibility
platform input -> InputEvent -> Ui::dispatch -> Action -> application state
application state -> Element tree -> Ui::layout -> DrawList -> Renderer -> pixels
frame clock -> UiState::advance -> animation values -> next frame
semantics -> accessibility_tree -> platform accessibility bridge
```

## Application and host contract

CUI is the shared UI SDK, not an application sandbox or service manager. The
host creates a `BuildContext`, calls `Application::view`, passes normalized
input through `Ui::dispatch`, forwards resulting `Action` values to the app,
and executes returned `AppCommand` requests only after permission checks.
Applications never receive implicit access to host filesystem, networking,
clipboard or process APIs through CUI.

The `AppEnvironment` is injected by the host and describes platform, device
class, logical display metrics, reduced-motion preference and high-contrast
preference. This allows one app layout to adapt across desktop, tablet, phone,
TV, watch and VR form factors without platform queries in the core crate.

## Threading

The CUI core is synchronous and does not spawn threads. A UI tree should be mutated on the owning application/UI thread. Background tasks should return results to the host event loop, which then updates application state and rebuilds or patches the tree.

## Coordinates and scaling

All geometry uses logical pixels. Platform adapters convert native physical coordinates to logical coordinates using display scale before dispatch. `DisplayMetrics::physical_size` is a helper for converting logical dimensions back to physical dimensions.

## Hit testing and painter order

Layout records bounds in the same order as the draw tree. Hit testing walks that order in reverse so the visually topmost child receives input first. Each node also receives an effective hit rectangle intersected with all ancestor content clips; visually clipped controls cannot receive pointer input outside their visible region. Containers can receive wheel/scroll events when no descendant covers the pointer.

## Accessibility

CUI exposes a semantic tree without assuming a particular OS accessibility API. A Linux adapter should map roles, labels, descriptions, disabled state, focus and value changes to AT-SPI; Colibry OS may expose the same tree through its own accessibility service.

## Renderer contract

`DrawList` is an ordered frame description, not a GPU command buffer. A renderer may batch compatible operations but must preserve painter order wherever commands overlap. Explicit nested clipping is part of the draw-list contract: each container brackets its descendants with `ClipPush` / `ClipPop`. Renderers must maintain a clip stack and intersect nested regions. Resource handles and typed image/video resources remain planned; current media surfaces use source strings.

## Dependency policy

The CUI facade depends on `cui-core`. The optional `software-renderer` feature adds `fontdue` and `image`; `cui-render-wgpu` is a separate package. Window, compositor, shell and operating-system dependencies stay outside CUI. Video and accessibility bridges remain host capabilities. This avoids forcing every Colibry app to ship the same renderer or media stack.


## Declarative engine

See `DECLARATIVE_UI.md` for the markup grammar, `UiDocument` API, action-name handoff, security boundary and the staged browser-like engine roadmap. CUI core does not read document files: the host loads a document and passes its UTF-8 source to the parser.
