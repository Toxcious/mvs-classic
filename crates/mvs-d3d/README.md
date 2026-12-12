# mvs-d3d

The Direct3D 11, DXGI and Direct3D items the renderer, the UI and the app name, by the same paths on both platforms:
on Windows the `windows` crate's own, re-exported; on Linux bindings generated for DXVK-native (which turns Direct3D
11 into Vulkan), in `src/linux/bindings.rs`. Code writes `use mvs_d3d::Direct3D11::*;` and builds on both.

It also holds `dxbc_key`, the key that ties a committed shader blob to its HLSL source (`mvs-render` `src/shaders.rs`),
and the Linux window-system set-up DXVK-native needs (`set_linux_wsi`, `linux_wsi_ready`).

## Where to start reading
- `src/lib.rs`: the re-exports (`Foundation`, `Direct3D`, `Direct3D11`, `Dxgi`, `core`), `Wchar` and `wide_str`.
- `names.txt`: every item the Linux bindings hold.
- `tools/d3d-bindings/src/main.rs`: the generator.

## Add an item the port has not used
1. Use the item in the code through `mvs_d3d`. It builds on Windows when the `windows` crate has it among the features
   `Cargo.toml` turns on (a new namespace needs its feature added there).
2. Add its Win32 metadata name to `names.txt`, in the file's form (`Windows.Win32.Graphics.Direct3D11.D3D11_BOX`).
3. Run `cargo dev bindings`. It rewrites `src/linux/bindings.rs` on Windows or Linux alike. Commit both files.
4. `cargo dev bindings --check` only compares; the Linux check on GitHub runs it and fails while the file is stale.

## Traps
- `src/linux/bindings.rs` is generated: never edit it by hand.
- `Direct3D.Fxc` (`D3DCompile`) is Windows only: code that calls it is `#[cfg(windows)]`, and Linux loads the
  committed blobs instead.
- DXVK-native's `wchar_t` is 4 bytes: read a WCHAR array of a DXGI description with `wide_str`, not as UTF-16.
