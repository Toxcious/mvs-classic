# mvs-sim-trace

The tool that checks a change to the match code. It steps the Rust sim (`mvs-sim`) through recorded matches and
compares every field of the World with a recording, every tick. It also holds the one place where the sim's types are
mapped onto the trace record: the sim crates know nothing of the trace. `mvs-trace` holds the record and the file
format; this crate maps the World onto them.

## Comparing a package with a built-in fighter
The [package comparison](tests/package_parity.rs) needs the `package-parity` feature, the developer store and
the `m4-flow` recording in `MVS_RUST_TRACES`. Set `MVS_STORE` to the same folder as `CONTENT_STORE` when
overriding the default store. Run `cargo test --profile trace -p mvs-sim-trace --features package-parity --test all -- --ignored package_parity::`.
The test builds temporary source files from the local import and removes them after loading. It checks attack
selection, hit and miss cancels, interrupted equipment, sampled contacts, attached actor expiry and reflected
collision radii. It also compares a whole match, replays saved worlds and rejects invalid variants of the source.
Ground and air blend weights, the charge layer and feedback events are compared across rewind.
The recording is checked against the built-in fighter. Keep generated data out of the repo.

## What you can run
Everything in "A change to the match code" below works on a clone of the public repo, with your own import of the
beta (`docs/development.md`):

```powershell
cargo dev baseline        # before your change, on a clean checkout: records every match from your store
cargo dev trace --list --changed  # show which recordings the diff selects
cargo dev trace --changed         # compare those matches
cargo dev trace --all             # compare every trace in the folder
```

The recordings hold the beta's numbers, so they are never in the repo: you record your own (the baseline) and compare
with it. A change that is not meant to change how a match plays leaves every match `same`.

**The oracle.** The code and the notes mention "the oracle" and "the TS". That is an earlier TypeScript version of the
game, not published, that the Rust sim was first checked against. Its recordings (also `.trace` files, the same
format) are not available to you. These parts need them and therefore do nothing for a public contributor:
- The default folder of `--seeded` and `--stage-b` (they read `MVS_TRACES`, else `.scratch/traces`, the oracle's
  folder). Give them your own baseline: `--traces .scratch/baseline`.
- `bot-log-diff` against an oracle bot log. It compares two logs of any origin, so two logs of your own work.
- The tape tests of `mvs-math` and `mvs-vfx` (`crates/trial-tape/README.md`).

This crate's tests read your baseline and none needs the oracle. A test that skips prints that it did. `cargo dev
check -p mvs-sim-trace --tests` passing without a baseline or a store proves little: record a baseline first.

## Where to start reading
1. `matches.json`: the matches, one object each (see "The matches"). `src/matches.rs` steps one and writes its trace.
2. `src/bin/sim-trace.rs`: the runner. `args`, `chosen` (which matches), `one` (a match's lines), `record_all`.
3. `src/run.rs`: the three uses of a trace (`run_match`, `seeded`, `round_trip`), `baseline()`, `describe` (a
   difference line), `GAPS` (the known holes).
4. `src/lib.rs`: `frame_of` (World to frame), `load_frame` (frame to World), `world_for`, `setup_of`.
5. `src/conv.rs`: the two mapping traits `Rec` (typed record field) and `Plain` (a value of a `rest` bag) and the
   macros `rec_rows!`, `rec_struct!`, `plain_keys!`, `plain_struct!`, `opaque!`.
6. `src/fighter.rs`: the fighter's mapping, the largest. `put` / `load` hold the typed rows (`rec_rows!`),
   `rest_put` / `rest_load` the plain keys (`plain_keys!`). Other modules do one family each: `actors.rs`, `world.rs`,
   `events.rs`, `hit.rs`, `parts.rs`, and a folder per character (`finn/`, `taz/` ...) with a `state.rs`.
7. `src/owners.rs`: record path to the `mvs-sim` module that owns it.
8. The record itself is in `crates/mvs-trace/src/record.rs` (`crates/mvs-trace/README.md`).

## How a run flows
1. `matches::record` (`--record`): `header_of` makes the header from the match's definition and the store;
   `world_for` builds the World; each tick the players' inputs come from their sources (masher, combat, listed, a
   bot's think), the World steps, `frame_of` writes the frame, the writer pushes it. The header also gets the commit
   and whether `crates/` had uncommitted changes (`recorded_by`).
2. A plain run (`run::run_match`): the trace is read, `world_for` builds the World from its header, each tick steps
   with the recorded inputs, `frame_of` writes the Rust frame, and the bytes are compared with the recorded frame. On
   a difference `Filter::diffs` lists the fields and `owners::owner_in` names the module of each.
3. `--seeded` (`run::seeded`): each tick the World is loaded from the recorded frame before it (`load_frame`),
   stepped once and compared. This finds the tick and the field of a bug that a long run buries.
4. `--round-trip` (`run::round_trip`): each frame is loaded and written back. It checks the mapping, not the sim.

## The matches: `matches.json`
Each match is one object. `name` becomes the trace file's name. The keys:
- `note`: free text. `ticks`: how many ticks to record. `worldSeed`: the World's seed (a number).
- `setup`: the match set-up. Its keys are checked (`setup_of` in `src/lib.rs`): `teamStyle` (0 1v1, 1 2v2, 2 free for
  all), `players` (each `bot`, `character`, `difficulty`, `perks`, `skin`, `taunts`, `team`), `rules`
  (`knockoutsToWin`, `duration`, `stocks`), `flow`, `allowHazards`, `localPlay`, `mutators`, `mode`, `wheel`, `parry`,
  `dodge`. An unknown key is an error. `flow` goes inside `setup`, never beside it.
- `stage`: a stage key; absent, the Lab's map (`TRACE_STAGE`). `layout`: a file of `layouts/` played over its base
  stage (its boxes given by hand: the trace has no mesh bounds).
- Where each player's inputs come from, one entry per player: `combat` (seeds: a player that walks to the nearest
  foe, attacks, gets back on stage and picks up items), `listed` (the inputs tick by tick, as `{from, input}` entries
  in tick order from 0, each held until the next), else `masher` (seeds: a random button masher). A player that is a
  bot (`setup.players[i].bot`) thinks as in a match; `labBots` makes a slot a Lab bot; `botTrees` loads the behaviour
  trees for a match with no bot slot.
- `until`: stop at the first event that matches it (`{"type": "matchEnd", ...}`); `calls`: the tutorial's calls into
  the World, each before the tick it names; `gauntletFrom`: a Gauntlet match's late start.

A key the reader does not know at the top level of a match is ignored without a word: check a new key by seeing it take
effect (a different stop, a different first frame). The note a match starts from is a good place to say why it exists.

## Recipes
### Check a change to the sim
1. On a clean checkout: `cargo dev baseline`. It refuses to overwrite one: `cargo dev baseline --replace` records
   over it. Record it at a commit you trust, before your change.
2. Make the change. `cargo dev trace` (the kept set), or `cargo dev trace --all`, or `cargo dev trace --changed`
   (the matches the diff can reach; see "Coverage map").
3. Check how many matches ran. `<name>: same (<n> ticks)` reports a match. `<name>: differs at tick <n>` is
   followed by up to three difference lines. The runner exits with 1 for a difference and 2 for an error.
   A successful comparison, a list and a skip all exit with 0. Only a comparison checks the sim.
4. A change meant to change a match: read what it moved, then `cargo dev baseline --replace` at the new commit.

### Read a difference and find the code
A difference line reads:

```
fighters[0].rest.hitstun: recorded 12 | now 11 (combat::hit)
    the recorded frame: trace-show <file> --tick 840 (it counts frames from 0); recorded at commit abc123def456
```

- `recorded` is the value in your baseline, `now` the value your code writes. The path is the record's path.
- In brackets is the owner: the `mvs-sim` module that writes that field (`combat::hit` is the file
  `hit.rs` in `crates/mvs-sim/src/combat/`, or a folder of that name). That is where to look first.
  An owner that is only a family name (`fighter`, `world`, `actors`) means the path has no owner row yet: search the sim for the field's snake_case name.
- Ticks count from 1 in `sim-trace` (`differs at tick 841`, `--from`), frames from 0 in `trace-show --tick`, and
  `trace-diff` prints `frame i (World.tick t)`. Tick 841 is frame 840. The line already prints the right number.
- `cargo dev tool trace-show <file> --tick 840 --path fighters[0]` prints that frame, one field a line. `--tick 835..845
  --changed` shows a field only where it moves. `cargo dev tool trace-diff <baseline> <new> --around 5` compares two
  files after `--out <dir>` wrote yours.
- `--match <name>` runs one match. `--seeded --traces .scratch/baseline --match <name>` finds the first tick where one
  step from the recorded state goes wrong, which is the tick where the bug is, not where it showed.
- `--owner <module>` keeps only the differences of one module's fields; `--not <path>` drops a path.
- The line `recorded at commit ...` is where the baseline came from. A baseline older than your branch point shows
  differences that are not yours: record it again.

### Add a match
1. Add an object to `matches` in `matches.json`: a new `name`, a `worldSeed`, a `setup`, `ticks`, and the inputs
   (`masher`, `combat` or `listed`, one entry per player). Copy a match like it.
2. `cargo dev baseline --replace --match <name>` records it (`--record` takes `--match` and `--jobs` only). Look at
   its last line: the ticks recorded and why it stopped.
3. A new match is not in the coverage map: it is added to every default run (a note says so) until the map is made
   again. A new layout goes in `layouts/`.
4. Check that it plays what you meant: `cargo dev tool trace-show .scratch/baseline/<name>.trace --tick 0..600
   --path world.events` lists the events.

### Make a new sim field traced
A field you add to `mvs-sim` is not in the trace until you map it. Nothing warns when you do not: the writer only
writes what it has a rule for. (The reverse is checked: a record key with no Rust field is named by the load.) Decide
which kind it is:
- A key of a fighter, actor or World that the record holds in its `rest` bag: the same line in three lists. In
  `src/fighter.rs` add the key to the `plain_keys!(put ...)` list of `rest_put`, to the `plain_keys!(load ...)` list
  of `rest_load`, and to the `plain_keys!(names ...)` list at the end of `rest_load` (it feeds `check_keys`, which
  names a recorded key the Rust side has no field for). `"name" = path` is a value that is `Plain` by itself,
  `"name" ~ path` one that goes through a `Plain` impl of its own. The World has the same in `world.rs`
  (`rest_put`, `rest_load`); the actors in `actors.rs`.
  Adding a `rest` key does not change the file format: old baselines still read, and show a difference until you
  record again.
- A typed record field: add it to the struct in `crates/mvs-trace/src/record.rs` (the order of fields is the order
  of the bytes), then map it in `rec_rows!` in `put` and again in `load` (`src/fighter.rs`, `world.rs`...), or in a
  `rec_struct!`. This changes the schema: every old baseline stops reading (below).
- A character's own state: its struct is in `src/<character>/state.rs` and its record is `<Character>Record` in
  `record.rs`; add the field to the record and to the `rec_struct!` / `rec_rows!` there.

Then add the owner row (`src/owners.rs`): `FIGHTER_ROWS` / `FIGHTER_REST` / `WORLD` for the general ones, a
`<character>_owner` function for a character's state, so a difference names the module. `cargo dev check -p
mvs-sim-trace --tests` runs `every_table_owner_is_a_module`, which checks the module you name exists. Record the
baseline again, and run `cargo dev trace --match <a match that uses the field>`: it must be `same`; then break the
field on purpose and see the line appear.

### When the schema changed and old baselines no longer read
After a typed field is added or moved, or a pull brings one, a trace run stops with `the trace's schema differs from
this reader's at leaf <n>: the file has ..., the reader ...`, and `trace-show` says the same. Nothing is wrong with
the sim. The file was written by another version of the record. Record the baseline again:
`cargo dev baseline --replace`. Do it on the commit you compare against, not on your change. If the same run says
`the header names another store`, you imported again since: same remedy.

## The runner: `sim-trace`
`cargo dev trace [options]` runs `sim-trace`; `cargo dev baseline` is `sim-trace --record <folder>`.
Behind them: `cargo run --profile trace -p mvs-sim-trace --bin sim-trace -- [mode] [options]`. `--help` prints the
options.

The baseline folder: `--traces <dir>`, else `MVS_RUST_TRACES`, else `.scratch/baseline` of the main tree (the parent of
`git rev-parse --git-common-dir`, so a worktree uses the main tree's). When `MVS_TRACES` is set and `MVS_RUST_TRACES`
is not, a plain run reads the oracle's folder and counts only the stage-B class (below). `--seeded` and `--stage-b`
default to `MVS_TRACES`, else `.scratch/traces`: give them `--traces .scratch/baseline`.

| Mode | What it does | A line per match |
|---|---|---|
| (none) | each match stepped from its header with the recorded inputs, each frame compared with the recorded one | `same`, or the first differing tick, field, both values and the owner |
| `--seeded` | each tick t loaded from recorded frame t - 1, stepped once with frame t's inputs and compared with frame t | the matching ticks counted, the first few mismatches, the paths differing most |
| `--round-trip` | each frame loaded and written back | the byte-equal frames counted, the paths that differ, what the loads could not set and what the writer could not write |
| `--bot-log <dir>` | each match stepped as a plain run steps it, nothing compared; its bots' log written to `<dir>/<name>.botlog` | the frames stepped and the thinks logged |
| `--record <dir>` | each match of `matches.json` (or those `--match` names) stepped from its definition on the store's data and written to `<dir>/<name>.trace` | the ticks recorded and why it stopped |

The runner reports whether the build supports custom fighters, why it selected the matches and how many it
checked. A recording can use only built-in fighters even when support is enabled. Check the count against the
expected set, especially with a partial baseline. The runner reports missing mapped matches and uses the
available ones. An empty selection or a comparison that checks no ticks fails.

- `--list` prints one selected name per line without reading trace contents or opening the store. It needs the
  trace folder and works with any replay selector. It cannot be used with `--record`.
- Use one selector. Repeat `--match <name>` for specific matches. A missing name is an error. `--all` checks
  every trace in the folder. The default checks the kept set plus recordings absent from the coverage map.
- `--changed [<rev>]` uses the working tree diff against the revision, including untracked files. The revision
  defaults to HEAD's merge base with `main`. On clean main, supply the revision before your change.
  An unrelated diff skips replay and says why. For relevant changes the runner adds recordings absent from the
  map. If no recording covers your change, use a focused test.
- `--jobs <n>` sets the matches run at once. The default is half the available threads. A positive `MVS_MAX_THREADS`
  from the launcher replaces that default, up to the available threads. The default falls further if the jobs' peak
  memory (`machine::JOB_BYTES` each) would pass a quarter of physical memory. In a build slot the result also caps
  explicit job counts. The round-trip test uses the same default, capped by `RUST_TEST_THREADS`. On Windows the
  runner uses below-normal priority in a slot and idle otherwise. The largest traces start first. Output stays in
  name order and the last line on stderr gives the matches, jobs, time and peak memory. A plain run holds the Rust
  trace's frames only with `--out`.
- `--until <n>` stops a match after n ticks. A run that matched up to there is `same`.
- `--out <dir>` writes the Rust traces of this run there; `trace-diff <baseline> <dir>` reads them.
- `--traces <dir>` sets where the recorded traces are read from (see above).
- `--fields <n>` sets how many differences or paths are printed (3).
- `--owner <module prefix or source file>` keeps only the differences of the fields that module owns (`fighter::body`,
  `combat`); repeated, those any of them owns. A buff entry's extension is owned by its class's module too
  (`owners.rs` `BUFF_EXT`, else combat::perks for a perk class), besides combat::buffs. A source file under
  `crates/mvs-sim/src` (`chars/creature/tether.rs`, `/` or `\`) names its module (`chars::creature::tether`; a
  `mod.rs` its folder's); a file that does not exist is refused, and a file need not own a record field. The count is
  then of the ticks where those fields match. The unwritten values name no field, so they are printed but not
  counted. A prefix that no owner starts with and that is no module of the sim's source tree is refused (owners are
  module paths with `::`), and so is `--owner` with `--round-trip`, which compares whole frames. In a seeded run a
  tick whose step panicked at a place outside the owner's module is counted apart as blocked, not as a mismatch: the
  summary reads `n of m ticks match (a mismatched, b blocked)`, and each distinct place prints once at the end as
  `blocked by <file:line> <message>: n ticks`. A panic inside the owner stays a mismatch. Blocked ticks do not fail
  the exit code. A plain run still ends at its first panic.
- `--not <record path prefix>` (repeatable, run and seeded) drops the differences whose path starts with it
  (`fighters[0].rest.buffs`, with or without the `world.`), counted as `--owner` counts. `--not '*.<key>'` drops a key
  at any depth (`*.pitch`); after `*.` comes one key, never a path. It is refused with `--round-trip`.
- `--stage-b` (run and seeded) counts only the differences of the stage-B class (`mvs_trace::stable::STABLE`: a
  table of record path patterns and rules): the events (kinds, order, which fighter or actor, their integers; not
  their floats), every string and flag, the numbers that are counts, ids, ticks and enums, the inputs, a list's length
  or a value on one side only, and the damage as the HUD's integer. Every other number is a float and is not
  compared. It is for comparing with the oracle's recordings, whose floats the float32 sim does not reproduce. Not
  with `--round-trip`.
- `--from <tick>` (seeded) starts at that tick (counted from 1), loaded from the frame before it; `--show <n>`
  (seeded) prints the first n mismatching ticks (3 by default).
- `--all-paths` counts the known gaps too. By default the paths of `run::GAPS` (the table below), the misses they
  make and the unwritten queued taunt are left out of the count and the print.
- `--ignore-header` runs a trace whose header names another store. By default such a trace is not run: its build id
  or a kind's version differs from the store's, and the line names which.

A frame's inputs are written back as the trace recorded them: they are what the step took, not what it made.

A tick matches when its bytes do, or when its differences are all filtered out, and nothing was left unwritten:
the writer writes a value with no rule (one of the `opaque!` types, a stale reference) as null or a stand-in, so
such a frame is not the recorded one even when the bytes agree. A mismatching tick prints, in order: the panic, what
the load before it could not set (a bad load, not the step's fault), what the writer could not write, then the
differences.

Exit 0 when every match is the same, 1 on a difference, 2 on an error (no store, no traces, an unreadable file). A
step that panics (an `unported!` call reached) is caught and printed with its message and place. A run stops there. A
seeded run counts the tick as a mismatch (blocked with an `--owner` the panic is outside of), puts the World back to
its state before that step, and goes on.

### The bot log
A difference in a bot's input (an `inputs[i].*` line) is placed by the bot log: per frame, each controller's think
(`think p<slot>`, or `m<j>` for the j-th pawn), the tasks it executed (`exec <node id>`) and aborted, the tree's
loop (`tree finished`), each decorator's condition check with its result (`dec <id> <0|1>`) and each service's
schedule in ticks (`svc <id> <ticks>`), each line led by its frame. The sim makes the lines (`mvs_sim::ai::log`,
off unless a tool starts it on its thread; it only reads). `bot-log-diff <a> <b> [--lines <n>]` (a bin of this crate)
compares two logs or two folders of them: the first line that differs, its frame and whose think, the think's lines
before it. Make the two logs with `--bot-log <dir>` on two checkouts. Both sides step their own sim from the same
header and recorded inputs, so a difference may come from the World drifting before the think: the first frame the
trace differs at says which.

### The other programs
Each has a `//!` header with its options. They run headless on the dev store and make no comparison:
- `bot-arena --a <fighter|all> --b <fighter|all>`: many bot-vs-bot matches (1v1, to `--kos` ring-outs, `--level-a` /
  `--level-b` 0..3 the beta's levels and 4 Expert, `--stage`, `--games`, `--jobs`, `--seed`); per pairing the wins,
  the games that ran out of time or crashed, and the mean and p99 microseconds of the World's step and the bots'
  thinks. A crash finder: the first panic is named with its seed.
- `gauntlet-arena`, `waves-arena`: runs of the port's own Gauntlet and Waves modes with a bot in the player's seat.
- `expert-cost`: what Expert bots cost a 60 Hz frame. `expert-data`: samples for training the Expert bot's network.

### What the seeded run cannot see
- A difference that builds up over ticks: each tick starts from the recorded state, so a drift too small to show in
  one step never adds up. The plain run is the check that a match plays the same.
- State the record does not hold: Rust-only fields and the timers' payloads (below) come from the Rust World's own
  last step, not from the recording. A bug there shows only when it reaches a recorded field.
- What a load cannot set (below): such a field stays at the Rust World's value from its last step.
- The order things happen in within a tick. The record holds the state at the tick's end, and its events in order.

## Coverage map
`coverage/map.txt` maps each trace match to the sim code it runs: each function of the sim's crates
(`coverage::SIM_CRATES`) with its first and last line at the map's `commit` and the set of matches that run it.
`coverage/kept.txt` is the default set: a greedy cover over the code regions the matches run, so each kept match
runs a region no other kept match runs. Both are line numbers and match names only.

The map comes from an instrumented run with a script outside the public repo. `--changed` uses each changed line's
innermost mapped function. Lines between functions count for every function in the file. Hunks with only blank
lines or `//` comments in mapped source files are ignored. If a file changed between an older map and the chosen
revision, the selector compares both sides against the map. This can widen the selection.

A source file absent from the map, a change the selector cannot place, or a change to the record, trace tools,
sim data, proc macros or build selects every available trace and reports why. This includes runtime dependencies
such as `mvs-mutators`, `mvs-stage`, `mvs-protocol` and `mvs-script` when the map predates their coverage.
Running every recording still leaves branches that none of them exercise.

## What a load leaves
- **Events.** A frame's events are the step's output. The loaded ones are returned, not put in the World.
- **Timers.** A timer is loaded by its kind, its key and its due tick. The command's payload (the fighter, step,
  winner or team it closes over) is not in the record. The World's own timer with the same kind, key and tick is
  kept. Else the command is made: `removeCameraFocus` takes its fighter from the key; the others get a stand-in
  payload, and the load names it.
- **Rust-only state.** It is never in the record and stays as it was: the stage's run, the item spawn area, the bot
  trees, the caches. The writer lists the World-level ones as unrecorded (`Wx::unrecorded`); they do not fail a tick.
- **The families with no Rust list yet.** These are Morty's spawned actors (marker, ship, mortar, aim punch,
  accelerator). A reference to one is written as `spawned` -1 and named. The tutorial UI event is named the same
  way, and a pop's parameters are written but not loaded.
- **Fields the record cannot hold.** The load and the writer name each one. Today they are:

| Record field | What is missing |
|---|---|
| `fighters[].rageInput` past its main slot | the record holds the main instance only (`run::GAPS`) |
| an active hit's own packet | the record names the notify only (`run::GAP_UNMAPPED`) |
| a timer's payload | the record holds its kind, key and due tick (`run::GAP_MISSES`; "Timers" above) |

The `Book` passed to `frame_of` remembers the id of every actor it has seen live or in the World's gone lists (`cx.rs`
`*_seqs`; a projectile spawned and removed within one step is only in `Actors::gone_motion`). A writer that starts on
a World already mid-match writes -1 for a reference to an actor gone before its first frame. Prime the book first:
write the straight run's frames before the start into it, as `crates/mvs-net/tests/trace_session.rs` does.

## Traps
- A new sim field is untraced until you map it (the recipe above). A typed record field is also a schema change.
- A field's mapping is listed separately for writing (`put`) and loading (`load`), and a `rest` key a third time as
  a name. A field missing from the load list makes a round trip or a seeded run fail, not a plain run.
- A frame the writer could not fully write (`not written ...`) does not match even when the bytes agree.
- Baselines are tied to the store and the record: record again after an import, a schema change, or a change that
  is meant to move a match. A mismatch from a stale baseline looks like your bug.
- Do not read the oracle's numbers as the truth for floats: its float64 sim differs from the Rust float32 sim, which is
  why `--stage-b` exists.

## Check your change
- `cargo dev check -p mvs-sim-trace --tests` covers formatting, Clippy and the suite. The tests need a store.
  The path tests (`tests/*_paths.rs` and the others that call `harness::at_baseline` or `at_baseline_where`)
  also need a baseline. They print a note and pass if an input is missing.
- `tests/trace_files.rs` checks the file format of `mvs-trace` on the baseline's traces.
  `trace_files::finds_a_change_in_a_recorded_trace` checks the bytes of every rewritten frame
  as well as the tick and field of an intentional one-bit change.
- `tests/round_trip.rs` checks every frame of every baseline trace (a few minutes in the trace profile). A trace
  whose header names another store runs all the same, with a note. It fails on a differing path, a miss or an
  unwritten value outside `run::GAPS`, `run::GAP_MISSES` and `run::GAP_UNMAPPED`; no match is left out.
  `sim-trace --round-trip` prints the same counts.
- `harness` is a World for a test of a path no trace runs: `harness::at_baseline(match, frame)` loads a baseline frame
  (`fresh(setup, seed)` makes a new one), the test changes it where the path starts and steps it (`step_recorded`
  with the trace's inputs, `step` with its own). A test that needs something live (a hit, an actor, an item) takes
  `at_baseline_where(match, from, holds)`, the first frame from `from` on whose World `holds` is true: a fixed frame
  number moves when the baseline is recorded again. A state that is not there fails the test, it is not skipped with a
  note. `record` writes it as the writer would and `diffs` compares it with the trace's frame. `tests/harness.rs`
  checks that a loaded World steps as the trace. Harnesses in one test process share the store's decoded
  entries. Restart the tests after an import. Each case builds its own World.
