# Platform integration

CUI core is independent of any window system. A platform adapter owns the native surface, converts OS events into `InputEvent`, calls `Ui::dispatch`, runs `UiState::advance(delta_seconds)`, requests a new layout, and sends the resulting `DrawList` to a renderer.

## Current bootstrap stack

Peek currently uses:

- `winit` for Wayland/X11 window creation and event delivery;
- `softbuffer` for a native software-presented surface;
- `cui::software::SoftwareRenderer` for drawing the CUI `DrawList`;
- `fontdue` for glyph rasterization and the `image` crate for raster image decoding.

This stack deliberately avoids Qt, GTK, QML and a C++ bridge. The CPU renderer is a compatibility/bootstrap path, not the final performance target.

## Event mapping

| Native event | CUI event |
|---|---|
| Cursor moved | `PointerMoved` |
| Primary/secondary mouse down/up | `PointerDown` / `PointerUp` |
| Touch begin/move/end | `TouchStarted` / `TouchMoved` / `TouchEnded` |
| Keyboard press/release | `KeyDown` / `KeyUp` |
| Text commit | `TextInput` |
| Window focus lost | `FocusLost` |

Always convert physical coordinates to logical coordinates using the current scale factor before dispatching them to CUI.

## Roadmap

1. Complete input mapping and text shaping.
2. Add GPU renderer (`cui-render-wgpu`) consuming the same `DrawList`.
3. Add optional host capability interfaces for clipboard, drag-and-drop and accessibility.
4. Keep concrete window-system and compositor adapters in separately maintained host projects.
