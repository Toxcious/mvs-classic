# mvs-fighter-format

Reads a folder of custom fighter source files. See [the format](../../docs/fighter-format.md).
The picker calls author::header, the loader calls author::load. Both lower the same
header to the simulation's internal fields. bindings resolves named script memory.
The optional [presentation](../../docs/fighter-presentation.md) uses `author::presentation`
to read a regular JSON file of up to 2 MiB. The optional [files.toml](../../docs/fighter-format.md#organizing-files)
resolves logical names to package-relative paths through `author::Files`. The app binds it after simulation compilation.
Only the loader reads move files. A manifest with `simulation = 1` keeps identity and menu
metadata in `fighter.toml` and puts its movement, attacks and rules in `simulation.json` (up to 12 MiB)
and `samples.bin` (up to 112 MiB). Use `author::simulation` on the same manifest path after
`author::load` to get the exact bytes for hashing and compilation.

Both formats accept an optional `[script]` in `fighter.toml`. Read `fighter.wasm` (up to 1 MiB)
with `author::script` and check its named bindings before compilation. In a full simulation,
the optional `script.moves` list names attack montages in guest order. The loader binds the
script after compiling the simulation. The short form binds the script first and orders its
move rows by the script's names. Keep this crate independent of the renderer and the simulation.
