# mvs-stage

A stage combines a playing layout with optional scenery, sound and logic. It can start
blank or reuse scenery from the player's import.
This crate checks the package, composes the map and supplies the same checked files to
the game and creator tools. See [Making stages](../../docs/making-stages.md) for a walkthrough.

## Stage packages

Put each stage directly in its own folder under `data/mods`. A playable first stage
needs two files, `stage.toml` and `layout.json`. The generated trial is optional.
In PowerShell, from the folder containing the launcher, run the following to make and check a stage.

```powershell
& '.\game\MVS Classic.exe' stage new Landing | Out-Host
& '.\game\MVS Classic.exe' stage check Landing | Out-Host
```

```toml
format = 1
id = "landing"
name = "Landing"
version = "1.0.0"
layout = "layout.json"
```

Each field occupies one line. Write strings in quotes. The reader rejects unknown fields.
Use the [manifest schema](stage.schema.json) in a TOML editor to check the shape of an external
package. The game also checks byte limits, reserved paths, included documents and asset references.

| Field | Required | Meaning |
|---|---|---|
| `format` | Yes | Integer `1` |
| `id` | Yes | A stable ID, 1–64 lowercase ASCII letters, digits, hyphens or underscores. Built-in names, Windows device names and the `map_`, `stage_` and `custom_` prefixes are reserved |
| `name` | Yes | Short title, up to 96 UTF-8 bytes |
| `version` | Yes | Release label, up to 64 bytes |
| `author` | No | Credit, up to 96 bytes |
| `page` | No | HTTPS project address, up to 512 bytes |
| `layout` | Yes | JSON file with the play space, `base` or `blank`, and scenery edits |
| `scene` | No | JSON file for models, materials, lights, particles, effects, animation, weather and the menu camera |
| `audio` | No | JSON file for music, ambient layers and timed or triggered sounds |
| `logic` | No | JSON file for named objects, paths, hit zones, switches and actions |
| `[script]` | No | Requires `logic`. Put the table last, with `api = 1` and `module = "stage.wasm"` |

Add the optional file paths above `[script]`. Declare only the files you use. This example
uses every entry point in a single stage.

```toml
format = 1
id = "yard_switchyard"
name = "Switchyard"
version = "1.0.0"
author = "Yard"
layout = "layout.json"
scene = "scene.json"
audio = "audio.json"
logic = "logic.json"

[script]
api = 1
module = "stage.wasm"
```

### Paths and limits

Paths are relative to `stage.toml` and case-sensitive. Use forward slashes and ASCII letters,
digits, spaces, periods, hyphens or underscores. Keep paths within 220 bytes and 12 folders.
Avoid leading dots, trailing dots or spaces, links and names that differ only by case.
Place a different mod in a separate folder. If two folders claim the same stage ID, neither is available.

| Files | Limit |
|---|---|
| Whole folder | 512 files, 2 GiB |
| `stage.toml` | 16 KiB |
| Each `.json` document | 12 MiB including repeated uses of referenced JSON |
| `.wasm` | 1 MiB |
| `.wav` | 48 kHz mono or stereo PCM16, 16 MiB per layer or cue, 64 MiB total across all uses including music |
| `.glb`, `.png`, `.json.zst` | 512 MiB per file, with further limits on decoded data |
| `.txt`, `.md` or `.wat` | 1 MiB per file, kept out of the published package |

In layout, scene, audio or logic JSON, replace a single value with
`{"$include":"parts/spawns.json"}` to take that value from another file. For example, put
the complete array of starts in `parts/spawns.json` and write
`"spawns": {"$include":"parts/spawns.json"}` in the layout. Paths always start at the stage
folder, including inside another file. Each include object has one key. A chain can follow
12 includes. The assembled document allows up to 1,024 includes, 48 levels of nesting,
32,768 entries in a single array or object and 262,144 collection entries in total.

### Layout and dependencies

Use `stage new MyStage --example blank` for an editable floor, deck and sky.
The layout sets `"blank": true` and omits `base`, `blocks` and `hide`. The loader
supplies `BLANK_BASE` for match, camera and fighter lighting defaults. A blank
stage draws only explicit placements and has no inherited ambience or music.

Use the [layout fields](src/layout.rs) to edit the base, starts, respawns, blast bounds, waypoints,
floor, solids, platforms and scenery. Coordinates are in centimetres, with X into the scene,
Y across it and Z up. The manifest determines the key. Only the built-in Large maps can set
`variant`. Keep a start and respawn for every supported team style. A stage can have up to
32 platforms, 512 solids and 2,048 scenery pieces. Run the check with the local import to
verify asset references and collision boxes tied to meshes.

- [Scene](src/scene.rs) uses `"version": 1` in JSON. A node has one mesh or a box given by
  `half`. Reference an earlier parent by ID. Assign `object` to follow a named logic object.
  The [scene guide](../../docs/stage-scenes.md) covers `pbr` materials, GLB textures and
  animation, and `particles`. The [included example](layouts/moonbridge/scene.json)
  also defines its [preview camera](src/camera.rs).
- [Audio](src/audio.rs) lists allowed event names. Use up to eight layers and sixteen cues.
  Local samples and imported event names are alternative sources for each emitter.
  Choose one [music track](../../docs/making-stages.md#add-music-and-sound) with
  `music.sample` and optional loop points, or an imported `music_map`.
- [Logic](src/logic.rs) indexes solids and platforms from zero, in layout order. Object names
  connect the scene and audio to the match. The [example script](src/logic/switchyard.wat)
  uses the versioned stage interface. The package supplies compiled Wasm to the game.

## Runtime

`package::scan` owns discovery and `package::load` checks one folder. The included stage
uses the same reader and retains its historic map and simulation names. External stages use
`map_stage_<id>` and `Custom_stage_<id>`. The launcher and game use `package::scan_indexed`.
Stream referenced binary files into the revision hashes. Reuse material names only
for a validated copy at the same path and revision. Check approval before compiling
scripts at game startup. The active catalog retains metadata and gameplay inputs.
Use `Package::acquire` for preview or match assets. Concurrent loads share the checked
copy until the last owner releases it.
Use `package::find` for admission and `package::lookup` for a resolved layout. The latter also
supports older recordings on a hidden included map.

The recorder saves a private copy of the active stage's referenced files from memory. Edits
made during the match stay out of that copy. For playback, `package::replay` checks the
recorded map, base and digest against the copy before compiling the script. It attaches that
version to the recording's layout without enabling it in the catalog. Use `package::for_layout`
or `package::for_stage` during the match so rendering, audio and gameplay use the same revision.

Each stage exposes four SHA-256 values. `revision` covers the exact names and bytes of referenced
files for launcher approval. `gameplay` covers the playing layout, pieces used to derive collision,
logic and compiled module bytes. `presentation` covers appearance, menu camera, sound and assets.
`digest` combines play and presentation for online agreement and recorded matches. A change to
the author credit requires local approval and leaves the online digest unchanged.

[Composition](src/compose.rs) applies the layout to a clean base. Add new layout fields to
[validation](src/package/validate.rs) and their matching [revision](src/package/revisions.rs).
Use [the package tests](src/package/tests.rs) to check which identities should change.
