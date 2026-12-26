# mvs-fighter-format

Reads a folder of custom fighter source files. See [the format](../../docs/fighter-format.md).
The picker calls author::header, the loader calls author::load. Both lower the same
header to the simulation's internal fields. bindings resolves named script memory.
Only the loader reads move files. The optional [files.toml](../../docs/fighter-format.md#organizing-files)
resolves logical names to package-relative paths through `author::Files`.

A manifest with `simulation = 1` keeps identity and menu metadata in `fighter.toml`.
Call `author::simulation` on the same manifest path after `author::load` for `simulation.json`
and `samples.bin` (up to 112 MiB). The optional [presentation](../../docs/fighter-presentation.md)
uses `author::presentation` for `presentation.json`. The app binds it after simulation compilation.

Both JSON documents support [`$include`](../../docs/fighter-format.md#split-json-files) from the fighter
root. Hash and compile the same assembled bytes. Whitespace outside strings is stripped while member
order and token spelling are preserved. Simulation allows 48 MiB of source and 12 MiB assembled.
Presentation allows 8 MiB of source and 2 MiB assembled.

Both formats accept an optional `[script]` in `fighter.toml`. Read `fighter.wasm` (up to 1 MiB)
with `author::script` and check its named bindings before compilation. In a full simulation,
the optional `script.moves` list names attack montages in guest order. The loader binds the
script after compiling the simulation. The short form binds the script first and orders its
move rows by the script's names. Keep this crate independent of the renderer and the simulation.
