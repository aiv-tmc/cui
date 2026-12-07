# CUI API conventions

## Application contract (0.4)

Implement `Application` for each native Colibry application. Return stable
`AppMetadata` with a reverse-domain `AppId`, build the view with a retained
`BuildContext`, and handle semantic `Action` values. The host supplies
`AppEnvironment` (platform, device class, display metrics and accessibility /
motion preferences). Return `AppCommand` values for host-mediated effects;
CUI itself never opens files, accesses the clipboard, launches processes or
sends notifications.

Keep one `BuildContext` alive across view rebuilds so IDs allocated through
`BuildContext::allocate_id()` remain stable. For complex dynamic trees, apps
should store explicit `WidgetId` values in their own state rather than relying
on allocation order.


## Core model

- `Element` is an owned node in the UI tree. Build it with `Element::new`, then use `child`, `with_layout`, `with_style`, and `with_semantics`.
- `WidgetId` is stable identity within a UI tree. Applications should allocate IDs deterministically or use `Ui::allocate_id` after constructing the root.
- `Widget` describes a control or content surface. Application-specific state remains in the application; CUI stores only control values required for interaction (e.g. slider position or text-field contents).
- `Layout` describes flow layout. Dimensions are logical pixels, not physical display pixels.
- `Style` and `Theme` carry presentation values. Renderers should honor alpha and painter order.

## Input and actions

Platform adapters normalize native input into `InputEvent`:

- Pointer: `PointerMoved`, `PointerDown`, `PointerUp`, `PointerWheel`.
- Touch: `TouchStarted`, `TouchMoved`, `TouchEnded`.
- Keyboard: `KeyDown`, `KeyUp`, `TextInput`.
- Lifecycle: `FocusLost`.

`Ui::dispatch` returns semantic `Action` values. Applications should react to `Clicked`, `ToggleChanged`, `SliderChanged`, `TextChanged`, `FocusChanged`, and `Scrolled`, rather than implementing their own hit testing.

Keyboard adapters should normalize activation keys to `Enter` and `Space`, and Tab to `Tab`. Text composition/IME support is not yet part of the core API; the adapter should send committed text using `TextInput`.

## Layout and display metrics

Use `DisplayMetrics` to preserve logical coordinates and derive a `ViewportClass` from logical width. Convert physical pointer coordinates to logical coordinates in the platform adapter before dispatching events.

Viewport classes are intentionally coarse:

- Compact: below 600 logical pixels.
- Medium: 600–899.
- Expanded: 900–1439.
- Large: 1440 and above.

Applications should still use actual available width/height for layout; the class is a convenience for switching navigation patterns and density.

## Accessibility

Use `Semantics` to override inferred roles and labels. `Ui::accessibility_tree()` exports a renderer-neutral tree. Platform adapters are responsible for exposing it through the host OS accessibility protocol and keeping it synchronized after UI updates.

## Rendering

`Ui::layout(Rect)` returns an ordered `DrawList`. `Renderer::render(Size, &DrawList)` is the backend boundary. The renderer owns GPU resources, text shaping, image decoding, video presentation, and device lifecycle. It must preserve command order for overlapping content and apply opacity/alpha correctly. `ClipPush` intersects the active clip region with its rectangle; `ClipPop` restores the previous region. Clip commands are balanced by the layout engine around each container's content box, and custom renderers must implement them as a stack.

## Animation

Use `AnimationStore::animate` to define a scalar tween and call `UiState::advance(delta_seconds)` once per frame. Frame deltas must be measured by the platform host; CUI does not create timers or threads. Respect OS reduced-motion preferences by not scheduling nonessential animations or by using short linear transitions.


## Interaction state and geometry

After calling `Ui::layout`, platform adapters can query `ui.widget_bounds(id)` for the most recent logical rectangle. `ui.is_hovered(id)`, `ui.is_focused(id)`, and `ui.is_pressed(id)` expose current interaction state without reaching into private layout storage. The default CUI layout pass also draws an accent outline around hovered or focused interactive controls; custom renderers receive this as an ordinary `DrawCommand::RoundedRect`.


## Keyboard interaction

The core maps the following normalized key names when delivered through `InputEvent::KeyDown`:

- `Tab` / `Shift+Tab`: move to the next / previous enabled focusable control.
- `Enter` / `Space`: activate the focused button or toggle.
- `ArrowLeft`, `ArrowDown`: decrease a focused slider.
- `ArrowRight`, `ArrowUp`: increase a focused slider.
- `Home` / `End`: move a focused slider to its minimum / maximum.
- `Backspace`: remove the final Unicode scalar value from an editable text field.
- `Escape`: clear keyboard focus.

Platform adapters are responsible for translating native key events and modifier state into these normalized names. Semantic disabled controls are excluded from keyboard focus traversal.


### Resource task batches (1.8)

`ResourceTaskQueue<T>::pop_batch(limit)` extracts up to `limit` pending tasks in descending priority and FIFO order within each priority. This is useful for host-managed worker pools that want to amortize queue synchronization. A zero limit is a no-op; task execution and cancellation after extraction remain host responsibilities.
