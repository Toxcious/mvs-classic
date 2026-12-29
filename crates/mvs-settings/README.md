# mvs-settings

The player's files in the data folder: `settings.json` (folders, window, graphics, audio, interface, controls, the
profile name, the loadout, the online choices) and `stats.mvs` (match records, totals, badge counts, the arcade,
tutorial, Waves and Gauntlet records). `mvs-app` (both the game and the launcher) and `mvs-ui` read and write them.
It also says where the data folder is (`data_dir`).

## Where to start reading
- `src/lib.rs`: `Settings` and its sections (`GraphicsSettings`, `AudioSettings`, `UiSettings`, ...), each section's
  `Default`, `Settings::from_value` (the read), `Settings::load`, `save` and `save_changes`, `data_dir`.
- `src/input.rs`: the Controls screen's preferences per local player and the key bindings.
- `src/saved.rs`: the loadout (`HydraSettings`), remembered perks, Local Play, the Lab Tools' switch, the weather picks.
- `src/online.rs`: the online config: `online.json` beside the program (`read_online_config`) and the player's own
  choices over it (`OnlineSetting`, `effective_online`).
- `src/stats.rs`: `StatsFile` and its format (the file header says it).

## How it reads and writes
- A read takes each field on its own: a field that is missing, of another type or out of range takes its default
  (`take`), so an old or hand-edited file still loads.
- A write goes to `settings.json.part`, then a rename. The game and the launcher both write the file while both run,
  so each writes only the fields it changed (`save_changes`, merged with the file as it is on disk).

To add a setting: the field in its section's struct, its default in that section's `Default`, and a `take(...)` line
in `Settings::from_value`. The rest of the path (the control and the effect) is in `crates/mvs-app/README.md`
"How to add a setting end to end".

## Traps
- A field with no `take(...)` line is never kept: `save_changes` reads the merged file back through `from_value`.
  The test `every_saved_field_is_read_back` fails for such a field.
- `Settings.lab` is `#[serde(skip)]`: it lives for one Lab visit and is never saved.
- Career records and counters keep the fighter picked in each slot by ID. A variant keeps its own ID.
  Validate IDs with `mvs_protocol::profile::is_character` so records survive disabling or removing a fighter.

## Check your change
`cargo dev check -p mvs-settings --tests`.
