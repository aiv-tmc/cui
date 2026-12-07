# Building Colibry applications with CUI

CUI is the shared UI toolkit for Colibry OS applications. Applications should
use CUI for their widget tree, layout, input semantics, theme tokens,
accessibility metadata and animation state. They should keep product logic,
files, networking, persistence and process management in their own crates.

## Application contract

Implement `cui::Application`. The host should retain one `BuildContext` for
the application lifetime (or otherwise preserve widget IDs) and pass it to
each `view()` rebuild:

- `metadata()` returns a reverse-domain application ID, display name and version.
- `view()` builds the current `Element` tree using a `BuildContext` supplied by
  the host. The context exposes the current device class, display metrics,
  viewport class and theme.
- `on_action()` receives semantic actions such as clicks, text changes and
  slider changes. Return `AppCommand` values for operations that belong to the
  host (opening a URI, clipboard access, notifications, window title changes,
  redraw requests or exit).
- `on_event()` receives lifecycle and environment changes.

CUI deliberately does not execute `AppCommand`. The Colibry application host
must validate and perform each request according to its permissions policy.
This keeps the UI library deterministic and prevents UI code from gaining
implicit filesystem, network, clipboard or process privileges.

## Device adaptation

Use `BuildContext::viewport()` for broad layout decisions and
`BuildContext::environment()` for device-specific behavior. Prefer responsive
layouts over separate desktop/mobile interfaces. The host supplies logical
pixel dimensions and scale factor; applications must not query display globals
from CUI.

`DeviceClass` currently distinguishes desktop, laptop, tablet, phone,
television, watch and VR headset. `ViewportClass` is based on logical width.
Treat these as hints: a resizable window can change class while an app is open.

## Rendering and platform boundary

Applications build CUI elements and consume semantic actions. The host owns
window lifecycle, input normalization, renderer selection, clipboard,
notifications, file dialogs, accessibility bridges and permission checks.
The same application model can therefore run with the software renderer in a
headless test, a standalone Linux window, or any host-provided presentation surface.

## Example

Run the API example from the CUI directory:

```sh
cargo run --example application
```

## Compatibility policy

CUI's public API is versioned independently from Peek and other applications.
Applications should depend on the CUI crate, not copy its internal modules.
Breaking API changes are reserved for a major version; additive API changes
may be introduced in minor releases. CUI 1.x follows semantic versioning; applications should depend on a compatible major version and review optional backend features.
