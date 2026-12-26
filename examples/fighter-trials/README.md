# Script a fighter trial

Run a fighter from an installed Lab folder against a second human slot.
Both players follow a script. No window, GPU or audio device is needed.
Start with [Squall](squall.json), which exercises a miss, a hit with hit pause,
a temporary form and projectile, an air attack and an interruption.

From the workspace root with an imported store, run

```powershell
cargo build --profile trace -p mvs-app --bin fighter-trial
& .\target\trace\fighter-trial.exe .\content\.store .\examples\lab-fighters .\examples\fighter-trials\squall.json --trace .\squall.jsonl
```

Omit `--trace` or choose a fresh filename for another run. The optional JSONL
file has one row per forward tick with `case`, `tick`, hexadecimal state
`hash` and `state`. Look at the state at a transition, then assert the
fields that should stay stable. Keep trial suites and logs outside the package. Fighter manifests use `fighter.toml`.

For a signature perk add `--perk <id>` with the exact ID from the fighter's
manifest. It applies to the first player in every case. The trial rejects
an undeclared ID. The report includes the selection.

The fields `x`, `y`, `vx` and `vy` give the first fighter's position and
velocity. `montage` and `time` give the active montage and its time in
seconds, or null between montages. Append `2` for the other fighter.

## Suite format

```json
{
  "schema": 1,
  "fighter": "mod.example.squall",
  "require_all_moves": false,
  "cases": [{
    "name": "First strike",
    "ticks": 120,
    "inputs": [{"tick": 111, "attack": true}],
    "expect": [{"tick": 115, "move": "Sweep", "windows": ["strike"]}]
  }]
}
```

- Supply the exact installed fighter ID. Optionally pin its `revision` to
  the 12 lowercase hex digits printed by [fighter-check](../../docs/making-fighters.md#check-a-package).
  The report lists every loaded revision. All cases share this catalog.
- By default every declared move must be active on at least one sampled
  tick across the suite. For work in progress, set `require_all_moves` to
  false and inspect `unreached`. A move can be reached without landing.
  Add explicit checks for branches, contact and recovery.
- Use up to 1 MiB of UTF-8 JSON, 1 to 128 distinct named cases and at most
  36,000 total ticks. Every case starts fresh on the trace stage with seed
  7. The optional `opponent` defaults to `shaggy`.
- Each input sets a complete state starting at `tick` (first step is 1).
  Optional `player` (1 or 2) and `duration` both default to 1. Set axes
  `x` and `y` from -1 to 1 and buttons `attack`, `special`, `jump`, `dodge`
  and `item` as booleans. Gaps and omitted controls are neutral. Spans for
  the same player cannot overlap.
- Give each case at least one expectation. Group checks for the same tick
  in one object. Only named fields are checked after stepping. Arrays and
  objects must match in full. An unavailable field fails even against null.

## Fields you can check

Player one is the subject unless indicated otherwise.

| Group | Fields |
| --- | --- |
| Move | `move`, zero-based `frame`, `section`, active `windows`, `slots`, `guards` |
| Combat | `damage`, `hitstun`, `hit_pause`, `dead` and their `opponent_` equivalents, plus `grounded`, `facing` |
| Defense | `dodge` (active dodge clip key or null even on rigs without custom clips), `evading`, `invulnerable`, `air_dodges_used` |
| Guest | `form`, `form_remaining`, `meter`, `words`, `fuel`, `calls`, `strikes`, `disabled`, `notice` |
| Actors | live `actors` charged to the trial fighter, all live `projectiles`, active runtime `solids`, `dropped` events this step |
| With a rig | selected `clip`, `clip_frame`, `visible_meshes`, `visible_triangles`, active `offset_bones`, new cue bits in `sound_mask` |

For full simulations, `actors` includes owned projectiles, placed actors and
live drops from this fighter. Reflection transfers the projectile count.
A short move counts its authored shots and any reflected package shots it owns.

The runner compares direct and headless preparation hashes at startup and
after each tick. It restores a world and cue history every 30 ticks and
replays the same inputs, comparing every hash and observation. It also
checks that sampling a sound twice on one tick yields no duplicate cue.
These checks cover repeatability offline. They do not measure network
corrections, rendered pixels or audible output.

Read the JSON summary on stdout. Exit 0 means success, 1 means a failed
suite or load error and 2 means incorrect command usage. Guest strikes or
disablement fail the case. Each case lists the first 12 failures, total
failure count, first observed tick per move, cue count and resource peaks.
Use explicit checks for dropped spawns or refused commands. Resource
counts describe the observed run, with no wall-clock performance claim.
