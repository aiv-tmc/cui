# CUI and application project boundary

CUI is an independently buildable Rust library. It is not a submodule of Peek
and it must never import Peek code or depend on Peek's file/media features.
The `CUI/` directory is a complete standalone project: it owns its
`Cargo.toml`, `Cargo.lock`, Apache-2.0 license, Nix flake, NixOS module,
examples, scripts and documentation.

The current source archive keeps CUI and Peek next to each other only to make
cross-project development reproducible. Peek's `path = "../CUI"` dependency
is a local development link, not an architectural dependency on the Peek
repository. When the projects are checked out separately, applications should
consume the published CUI crate or the canonical CUI Git repository:

```toml
[dependencies]
cui = { git = "https://github.com/aiv-tmc/cui", features = ["software-renderer"] }
```

The CPU renderer is optional. Applications may choose the software backend,
the separate WGPU backend, or another host-provided renderer. CUI does not
select or integrate a particular shell or compositor.

## Dependency direction

```text
Application / platform host
          |                 \
          v                  v
   Host integration      CUI renderer
          \                  /
           v                v
              CUI core
                 ^
                 |
       Peek / Settings / Files / ...
```

The diagram represents the API boundary: apps build a `cui::Element` tree and
consume semantic actions; the host owns windows, surfaces, frame scheduling,
clipboard, file dialogs, permissions and OS services. Renderer and platform
adapter crates depend on CUI. CUI core must not depend on either adapter.

## What CUI replaces

CUI replaces the *application UI toolkit* role normally filled by Qt Widgets,
Qt Quick or GTK: common controls, layout, input semantics, themes, accessibility
metadata and rendering contracts. It is not itself a compositor, display
server, window manager or desktop shell. A desktop shell or compositor owns those system-level responsibilities; its
integration with CUI is deliberately outside this project scope.

## Adding a new Colibry application

1. Add `cui` as a dependency; do not copy CUI source into the app.
2. Keep domain logic and file/network/process access in the application or its
   explicitly permissioned services.
3. Build the interface from `Element`, `Widget`, `Layout`, `Style` and
   `Semantics`.
4. Normalize native events into `InputEvent` and dispatch them through `Ui`.
5. Render the returned `DrawList` through the renderer selected by the host.
6. Return side-effect requests as `AppCommand`; let the host authorize and
   execute them.

See `APP_DEVELOPMENT.md`, `API.md` and the runnable examples in `examples/`.
