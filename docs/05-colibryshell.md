# Running inside ColibryShell

ColibryShell (the sibling `colibry-shell` repository) is a compositing window
manager built on CUI. Applications are separate processes:

1. Connect to the socket named by the `COLIBRY_SHELL_SOCKET` environment
   variable (`shell_ipc::AppClient::connect` does this for you).
2. Send `Hello` with the desired initial size; the shell answers `Welcome`
   with a shared-memory path.
3. Render each frame with the software renderer into the shared buffer and
   send `Present`; the shell textures and composites it with shadows,
   materials and elastic cloth deformation.
4. Input arrives as `InputEvent` messages; window resizes arrive as
   `Reshmem` with a fresh buffer.

Minimal app:

```rust,no_run
let mut client = shell_ipc::AppClient::connect(&shell_ipc::AppInfo {
    name: "my-app".into(), title: "My App".into(),
    width: 480, height: 360, min_width: 240, min_height: 200,
})?;
client.run(&mut my_application)?;   // handles the whole loop
```

The wire protocol is length-prefixed little-endian binary over a Unix
socket; see `crates/shell-ipc/src/protocol.rs` in the ColibryShell
repository for the authoritative definition.
