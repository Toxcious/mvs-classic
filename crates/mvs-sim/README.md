# mvs-sim

The match simulation: a `World` made once from the match's bound data (`mvs_data::GameData`), a seed and the set-up
(`MatchSetup`), then stepped once per tick (60 Hz) from the players' inputs. The same inputs give the same World on
every machine, which online play's rollback (`mvs-net`) relies on. Everything a step reads or writes is plain data
in the `World`; nothing is global.

The app (`mvs-app`), online play (`mvs-net`) and the trace runner (`mvs-sim-trace`) make and step the World. The sim
reads its data through `mvs-data`, computes with `mvs-math`, and calls `mvs-anim` (montages, skeleton poses) and
`mvs-collision` (geometry queries). It draws nothing and plays nothing: what the screen and the speakers should do
comes out of a step as `events::Event`s.

## Where to start reading

1. `world/mod.rs`: `World`, its fields by group, `World::new` and `World::step` (the whole tick, in order).
2. `fighter/mod.rs`: `Fighter`, a fighter's fields by group (`body`, `moves`, `controls`, ...; `cs` its character's
   own state).
3. `registry/mod.rs`, `registry/char_hooks.rs`, `registry/entries.rs`: the class tables, keyed by the build's class
   names, and the hook types every character and class fills in.
4. `chars/mod.rs`, then `chars/lebron/`: the per-character code. LeBron is the smallest whole character and a good
   template: `mod.rs` (the key and `register`), `state.rs`, `pawn.rs`, one file per actor or subject, `perks.rs`.
5. `fighter/control.rs`: presses, picking an attack (`pick_attack`), evade, abilities and charge.
6. `combat/hits.rs` and `combat/hit/`: a hit from the overlap to the knockback.
7. `combat/buffs.rs` and `combat/buff_class.rs`: the buff (status effect) system and every buff class.
8. `setup.rs` (`MatchSetup`), `input.rs` (`InputState`), `events.rs` (`Event`): what goes in and comes out.
9. `state.rs` and `snapshot.rs`: the desync hash and the rollback ring.
10. `consts.rs`: the movement constants and the two tick lengths (see Traps).

## How a tick flows

`World::step(inputs)` in `world/mod.rs` runs one tick. In short:

1. The inputs are copied into scratch; the tick counter and `time_seconds` advance; the intro, the blast box's
   shrink and the stage's moving platforms run.
2. The fighters' own ticks: `tick::begin_frame` (presses), the combo reset and wall bounces, `tick::controller_tick`,
   `tick::cmc_tick` (movement against the stage), `tick::pawn_tick` (the pawn's own graph, its montages and notifies),
   `tick::mesh_tick`.
3. The owners' requests: each character's world tick (`CharHooks`), items picked up and dropped, respawns, and the
   spawn requests served (`spawning::serve_requests`).
4. The actors' passes: projectiles, the characters' own actor lists, items, then the hits they deal
   (`phases::detect_projectile_hits` and the passes after it) and the dodges.
5. The timers: the fighters' latent actions and charge timers, the match flow's, the items' and the stage's, then
   rescue and the blast box check.
6. The tail: dead actors end, the match's flow ticks (`flow::match_tick`), the events are flushed.

A fighter's melee hits are found inside its ticks: each time a fighter's shapes move (a turn, the movement, a
montage's hit box, the mesh's new pose) `combat::phases::overlaps` tests them, and a hit lands through
`combat::hits::apply_hit`.

## The module tree

| Module | What |
|---|---|
| `world` | `World` (every field, grouped), `World::new`, `World::step` |
| `world::flow` | the match's flow, the game mode's timers (`TimerCmd`), mutators, the tutorial bus |
| `world::blast` | the blast box, the shrink, rescue and ring-outs |
| `world::spawning` | the owners' spawn requests, the actor families' passes and ends |
| `world::items` | the item pool, reach, pick-ups, the items' pass, the random items |
| `world::pawns` | minions and mode pawns, their controllers |
| `world::stage` | the stage's own state, timers and solids; the stage tables |
| `world::rotation` | turns a player stage's solid box, carries riders and checks clearance before committing motion |
| `fighter` | `Fighter`: every field, in groups by subject |
| `fighter::{body, moves, anim, control, match_side}` | the fighter's groups |
| `fighter::tick` | the fighter's calls of the step, the frame's flags |
| `fighter::traces` | the fighter's shape traces against the stage: edges, solids, standing edges |
| `combat` | hit, react, attackers, decay, armor, rage, buffs, holds, shapes |
| `combat::phases` | the combat calls of the step (combo reset, overlaps, the hit passes, dodge) |
| `combat::buff_class` | `BuffClass`: every buff class the build registers |
| `actors` | the actor families: `Projectile`, `Item`, `WorldActor`, the characters' own lists; `ActorRef` |
| `actors::classes` | `ProjectileClass`, `ItemClass`, `WorldActorClass`, `StageActorClass` |
| `ai` | the bots: the behaviour tree runner, its nodes, blackboard and pad; `ai::expert` the Expert look-ahead |
| `ai::support` | live walkable spans for regular and Expert recovery on player stages |
| `chars` | `CharState` (a variant per character), each character's module and `register` |
| `modes` | the game modes that run their own code in the World: the tutorials |
| `registry` | the hook tables, `CharHooks`, the entries, the signal enums; `BindError`, `RegistryError` |
| `events` | `Event`: what a step tells the presentation (sounds, effects, HUD) |
| `input`, `setup` | `InputState`, `MatchSetup` and its parts |
| `ids`, `names` | `Id<T>` / `Arena<T>` (generation-checked), `Name` / `Names` (interned strings) |
| `state`, `snapshot` | the derived state walk and hash, the rollback ring |
| `rng` | the random streams (mulberry32) |

`mvs-sim-derive` holds `#[derive(State)]`.

## Offline Lab experiments

[Lab Tools](../../docs/lab-sandbox.md) runs only on a detached world. `sandbox/types.rs` defines
the commands and editable settings. `sandbox/validate.rs` rejects invalid values before dispatch.
`sandbox/mod.rs` resolves target groups and applies individual overrides. The pre-step hooks run before
the fighter lists are taken. At the end of the tick the crowd retires defeated bots. Use a full `sandbox::fork` for a checkpoint. Rollback's `clone_from` and the online hash skip the
Sandbox session. Filter the sim and sim-trace tests on `sandbox::` for coverage outside ordinary traces.

## The roster

A fighter is named by its key everywhere in the program (`mvs_protocol::roster::CHARACTERS`, in roster order). Its
code is `chars::<folder>`, whose `mod.rs` holds `KEY` and `register`. The build names some characters by a code
(`C015`) in its folders, classes and assets, and others by name. EFighter is the build's fighter enum, as
`combat::disguise` names its entries. The last column is the character's folder under the build's
`/Game/Panda_Main/Characters/`.

| Fighter | Key | `chars::` | Pawn class | Code | EFighter | Build folder |
|---|---|---|---|---|---|---|
| Shaggy | `shaggy` | `shaggy` | `Pawn_Shaggy` | | `Shaggy` | `Shaggy` |
| Morty | `morty` | `morty` | `Pawn_C019` | C019 | `C019` | `C019` |
| Iron Giant | `irongiant` | `iron_giant` | `Pawn_C017` | C017 | `C017` | `C017` |
| Wonder Woman | `wonderwoman` | `wonder_woman` | `Pawn_WonderWomanV3` | | `WonderWoman` | `WonderWomanV2` |
| Harley Quinn | `harley` | `harley` | `Pawn_Harley` | | `HarleyQuinn` | `HarleyQuinn` |
| Superman | `superman` | `superman` | `Pawn_SuperMan` | | `Superman` | `Superman` |
| LeBron | `lebron` | `lebron` | `Pawn_c016` | C016 | `C016` | `c016` |
| Arya | `arya` | `arya` | `Pawn_Arya` | C006 | `Arya` | `Arya` |
| Batman | `batman` | `batman` | `Pawn_BatmanV2` | C004 | `Batman` | `Batman` |
| Reindog | `creature` | `creature` | `Pawn_Reindog` | C009 | `ReinDog` | `Creature` |
| Black Adam | `blackadam` | `black_adam` | `Pawn_C021` | C021 | `C021` | `C021` |
| Bugs Bunny | `bugs` | `bugs` | `Pawn_BugsBunny` | | `BugsBunny` | `BugsBunnyV2` |
| Rick | `rick` | `rick` | `Pawn_C020` | C020 | `C020` | `C020` |
| Taz | `taz` | `taz` | `Pawn_C015` | C015 | `C015` | `C015` |
| Steven Universe | `steven` | `steven` | `Pawn_StevenUniverse` | | `StevenUniverse` | `Steven` |
| Garnet | `garnet` | `garnet` | `Pawn_Garnet` | | `Garnet` | `Garnet` |
| Finn | `finn` | `finn` | `Pawn_Finn` | | `Finn` | `Finn` |
| Jake | `jake` | `jake` | `Pawn_Jake` | | `Jake` | `Jake` |
| Tom and Jerry | `tomandjerry` | `tom_and_jerry` | `Pawn_TomAndJerry` | | `TomAndJerry` | `TomAndJerry` |
| Velma | `velma` | `velma` | `Pawn_Velma` | | `Velma` | `Velma` |
| Marvin | `marvin` | `marvin` | `Pawn_C018` | C018 | `C018` | `C018` |
| Stripe | `stripe` | `stripe` | `Pawn_C023B` | C023B | `C023B` | `C023B` |
| Gizmo | `gizmo` | `gizmo` | `Pawn_C023A` | C023A | `C023A` | `C023A` |

Velma's police minion is a character of its own that no player picks: key `velmapolice`, entered by
`chars/velma/police.rs`, pawn `Pawn_VelmaAIBotPolice`. `chars::shared` holds the notifies Gizmo and Stripe share.

## Where a move lives

A move is mostly data, read from the player's own copy of the beta; only the logic of its classes is code.

- **Which move a press plays**: the pawn's attack tables (`AttacksNormalGround`, `AttacksNormalAir`,
  `AttacksSpecialGround`, `AttacksSpecialAir`) give each button and direction a montage and its conditions, one
  `mvs_data::fighter::AttackEntry` per row. `fighter::control::pick_attack` takes the first row whose conditions pass.
- **What the move does over time**: its montage (`mvs_data::fighter::Montage`, in `FighterData::montages`) holds the
  sections, the timing and the notifies: hit boxes, branch windows, sounds, and the character's own notify classes.
  `mvs-anim`'s montage player plays it and fires the notifies. The damage and knockback numbers are the notifies'
  properties.
- **What a notify or a condition does**: its class's entry in the registry, `Registry::notifies` or
  `Registry::conditions`, keyed by the Blueprint class name. The shared ones are entered by `registry/notifies.rs`,
  `registry/spawner_notifies.rs` and `combat`; a character's own by the `register` of its folder.

To read a fighter's data, dump it to a text file:

```
cargo dev tool gamedata-dump --out .scratch/dump /GameData/Char/taz
```

This writes `.scratch/dump/GameData_Char_taz.txt`: the pawn's class defaults and components, the attack tables, every
montage with its notifies. Without `--out` it only checks that every entry decodes.

### Custom fighter moves

The optional `custom-fighters` feature compiles [TOML moves](src/package/moves.rs) before play.
The resulting pawn tables, montages and sampled shapes use the normal attack, branch and contact paths.
[Guard binding](src/package/guards.rs) adds per-character entries to the match's condition table.
For a [full simulation package](src/package/full.rs), validate the fields in its section, install them on the
definition and resolve store references in `lab_world`. See [the two source forms](../../docs/fighter-format.md).
Keep all parsed data and asset lookup outside the tick. See [how to check a package](../../docs/making-fighters.md#check-a-package).

For [scripted packages](../../docs/fighter-format.md#script-bindings), call `with_script` after
`with_simulation` or before `with_moves`. The [full binder](src/package/script/full.rs) resolves each
guest index to one local attack row, keeping its conditions and air or ground requirement.
The short move compiler fills the binding as it installs the moves. The app checks `mvs.names`
against the manifest before either script runs.

[Scripted actors](../../docs/fighter-format/actors.md) share registry hooks
in [entities](src/package/full/entities.rs). Keep the creator separate
from the current owner. Reflection transfers the hit and leaves the
definition, script and authored cues with the creator. Add new movement
or contact behavior as a validated [component](../../docs/fighter-format/components.md).
[Decisions](src/package/full/decisions.rs) checks the selected response
before running any operation. Keep mutable state in the rollback snapshot
and describe it in [actor traces](../mvs-sim-trace/src/actors.rs).

The offline [companion proof](../mvs-sim-trace/tests/package_companion.rs)
builds a temporary package from the developer's import. It checks attack
selection and recorded inputs with the original fighter absent from
the package match. Keep the fixture and its guest behind `package-parity`.

[Pose layers](src/package/full/layers.rs) advance with the fighter's animation clock.
Their blend weights and times belong to the simulation snapshot. Meshes, materials and
sample banks belong to the presentation and are never consulted for a hit or a move.

## Reading the build

The comments cite the beta so a reader with a copy can check the port. The kinds of citation:

- **`@n`: a Blueprint bytecode offset.** It counts bytes into one function's compiled script, the same numbers the
  bytecode's own jumps use (a CUE4Parse JSON dump of a Blueprint prints them as `StatementIndex` and `CodeOffset`).
  The function is the one named just before it (`Pawn_C015 ubergraph @1234`, `BFGetAttack @126`), or the one the
  file's header names. `ubergraph @n` and `U@n` are offsets in the class's event graph (`ExecuteUbergraph_<Class>`),
  where its events' code lives; `(@n)` after a statement is the same thing in brackets; `@a-b` is a range.
- **A hex number such as `142865260`, or `FUN_142865260`: an address in the exe**, written without `0x`. The exe is
  `MultiVersus/Binaries/Win64/MultiVersus-Win64-Shipping.exe` in the beta's depot, read at its preferred image base
  0x140000000 (subtract it for the offset in the loaded image). `FUN_<address>` is the name Ghidra gives a function
  with no symbol. Where an address follows an engine name (`FAnimMontageInstance::Advance 14284b1d0`), the name is
  UE 4.26's own function and Epic's source of that version says what it does; the address is what this build compiled.
- **`+0x5a8` after a field**: the field's byte offset in the engine's native object (`UWorld` `DeltaTimeSeconds`).
- **Build codes**: `C015` is a character (the roster above), `C004_S05` one of its skins; `Map_M008`, `M009` and
  `M010` are the Throne Room, Cromulons and The Court maps (each stage's `stages/<name>/mod.rs` header names its map).
  "EFighter 2" or "fighter byte 21" is a value of the build's fighter enum.
- **camelCase names** (`matchReset`, `pawnHooks`, `joinHooks`, `condsOk`, `pickAttack`) are functions of the oracle:
  the earlier TypeScript version of the game, not published, that the sim was ported from and checked against bit
  for bit. The Rust code that does the same job has the snake_case name or sits under the doc comment that names
  it. `Math.fround`, `Math.min` and `| 0` are JavaScript's number rules, which `mvs-math` reproduces.
- **`// Deviation:`** marks where the port does differently from the build, and says how. **`// Unverified:`** marks
  what the port assumes where the build's behaviour is not known (`docs/code-style.md`).

## How to ...

### Change a fighter's move rule

1. Dump the fighter's data (above) and find the move: its row in an attack table, its montage, the montage's
   notifies and their classes.
2. Search `src/` for the class name (`AnimNotify_C015Chew_C`): the `r.notifies.enter(...)` or
   `r.conditions.enter(...)` line names the handler. A rule every fighter shares is in `fighter/control.rs` (presses,
   attacks, evade, charge), `fighter/anim/branches.rs` (branch windows) or `combat/` (hits).
3. Change the handler. Keep the build's numbers; a rule that knowingly differs from the build gets a
   `// Deviation:` comment.
4. Check: `cargo dev check -p mvs-sim --tests`, then `cargo dev trace --all`. Only the matches that play the move
   should differ, from the tick it starts.

### Add a buff

A buff is a status effect on a fighter or an actor, a Blueprint class such as `Buff_ScoobySnack_C`. A buff that
only the data defines needs no code: it runs as `BuffClass::Data(name)`.

1. `combat/buff_class.rs`: a variant of `BuffClass` in its module's group, the same variant in `BuffClass::ALL`
   (raise the array's length), and an arm of `registered_name` with the Blueprint class name.
2. If the class keeps variables of its own: a variant of `BuffExt` in `combat/buffs.rs`.
3. In the owner's `register`: `r.buffs.enter("Buff_X_C", BuffEntry::new(BuffClass::X, hooks))` with its
   `BuffHooks` (`begin`, `on`, `status`, ...). Shaggy's `Buff_ScoobySnack_C` in `chars/shaggy/mod.rs` is a short
   example.
4. With a `BuffExt` variant: map it in `mvs-sim-trace/src/parts.rs` (`ext_put`, `ext_load`, `ext_for`), and name
   its owner module in `BUFF_EXT` of `mvs-sim-trace/src/owners.rs` when that is not `combat::buffs`.
5. Check as above.

### Add sim state

1. Add the field to the type that owns it: a `Fighter` group (`fighter/*.rs`), a character's state
   (`chars/<folder>/state.rs`), an actor, or a `World` group (`world/mod.rs`). Every such type derives `State`, so
   the field is copied by a rollback save and hashed by the desync check with no more code. A new leaf type derives
   `State` too, or implements `StateHash` by hand (`state.rs` holds the leaves).
2. What is not rollback state (scratch, fixed tables, events) is marked `#[state(skip)]`.
3. Give it its start value where its group's other fields get theirs (`Default`, the character's `new_state`, its
   reset hook).
4. Map it into the trace, or the trace run will not see it (it is still hashed): a fighter field in
   `mvs-sim-trace/src/fighter.rs` (`rec_rows!` for a typed row of `FighterRecord`, `plain_keys!` in `rest_put` /
   `rest_load` for the `rest` object), a character's field through `char_put` there (Taz has his own
   `mvs-sim-trace/src/taz/state.rs`) and its `<Char>Record` in `mvs-trace/src/record.rs`, and its owner row in
   `mvs-sim-trace/src/owners.rs`. A new typed record field changes the trace's schema, and a baseline recorded
   before it can no longer be read: record the baseline again (`cargo dev baseline --replace`) from a checkout with
   the mapping but no change of behaviour, then make the behaviour change.
5. Check as above; a field that changes no behaviour leaves every trace line the same.

## Traps

- **Two tick lengths** (`consts.rs`). `DT` is exactly 1/60: the movement component's integration. `DELTA_SECONDS`
  is the build's measured frame time as a float32: the world clock, Delays and timers. Use the one the build's code
  path uses.
- **A buff class missing from `BuffClass::ALL`** quietly stops being itself: `BuffClass::of` searches `ALL` and
  falls back to `BuffClass::Data`, so the class runs with no code and nothing fails.
- **Some characters' classes are tested by name in shared code**: `world/spawning.rs` routes several of Morty's and
  Iron Giant's actors, `actors/projectile.rs` treats a few projectile classes apart. Search all of `src/` for a class
  name before you assume its code is all in the character's folder.
- **The registry's order matters.** `Registry::build` enters the shared modules, then the characters in
  `chars::register`'s order, then the stages; a name entered twice is an error (`tests/registry.rs`).
- **`expect` states what the caller guarantees**: `.expect("a live projectile")` on an id read from its arena this
  step, `.expect("a registered class")` on a name the bind resolved. A failing `expect` is a bug in the sim, never
  bad data from the player.
- **Tests that need the store skip and pass** with a note (`no store at ...: skipped`); so do the tests that replay
  the oracle's recordings. A green run without an imported store tested less than it seems.

## Check your change

```
cargo dev check -p mvs-sim --tests    # formatting, Clippy (the rules below) and the crate's tests
cargo dev baseline                    # once, on a clean checkout, before the change
cargo dev trace --all                 # every recorded match against the baseline
```

A change not meant to change behaviour leaves every trace line the same. `mvs-sim-trace/README.md` explains the
trace run's output and how to look into a difference.

## The step

`World::step` (`world/mod.rs`) calls each phase in order, each a function of the module that owns its behaviour.
The step takes its two fighter lists once: `fs` (the pawns, else the players) ahead of the physics passes, `ps` (the
live pawns, without those still waiting for their first tick) after the owners' first ticks, both into reused
scratch lists. `each` walks a list in place and allocates nothing.

`Fighter::stats.damage` (Comp_Actor_Damage's CurrentDamage) is written by combat only: `combat::hit` for a hit, a
launch and direct damage, `combat::hit::reset_damage` for the spawn, reset and respawn, and `combat::buffs` for a
heal.

## Rules of the code

- Numbers are the build's: `Real` is `f32`, with the build's own float routines through `mvs_sim::math`
  (`mvs-math`). The
  crate's `clippy.toml` (the same file in `mvs-anim` and `mvs-collision`, checked by `tests/state.rs`) refuses the
  standard library's float routines whose results differ by platform (`sin`, `atan2`, `powf`, `min`, `max`,
  `round`, `signum`, `mul_add`, ...) and the std `HashMap` / `HashSet` (their order is random per run): a map is an
  `IndexMap`. `lib.rs` denies the lossy `as` casts: a truncation is `math::to_int32`, a bit reinterpretation
  `cast_signed` / `cast_unsigned`, a narrowing `try_from`; a cast exact by construction carries an `allow` with its
  reason.
- An object is referred to by its id: a fighter `FighterId`, an actor `ActorRef` or its family's id, a notify
  `NotifyRef`, a string `Name`.
- A class family is an enum and a `match`; the registry's entries are `fn` pointers copied out of the
  `&'static Registry` before the call (a hook takes `&mut World`).
- A deferred call kept in the state is a command enum, one per site: `world::TimerCmd` (the game mode's timers),
  `fighter::tick::OnTurn`, `fighter::match_side::FfaDamage`, `chars::shaggy::shockwave::Then`.
- The sim starts no thread of its own. The one work it runs off the calling thread, the Expert bot's decisions,
  goes to the threads a caller hands it (`ai::expert::Workers`) and is taken back at a fixed think, never at a time
  (`ai/expert/worker.rs`); without them it runs inline, with the same result.
- `#[state(skip)]` marks what is not rollback state: the events, the scratch, the set-up's fixed tables, the data,
  the registry, the game mode's hooks. A skipped field is neither copied by a save nor hashed.
- The class data an object reads (an actor's properties, its components, a projectile's boxes, the box samplers) is
  the bound data's, read through the World (`World::data`, `World::fixed`), not state.

### Calls across modules

- **The World is passed, never held.** A function that writes takes `w: &mut World`, one that only reads
  `w: &World`. A fighter's behaviour is a free function of its module taking `(w, f: FighterId, ...)`; an actor is
  passed by its id (`ActorRef`, or its family's id: `ProjectileId`, `ItemId`, `ActorId`, ...), a stage actor by its
  index (`u32`), a notify as `NotifyRef`, a buff as `BuffRef`, an actor's buff as `(ActorRef, u32)`.
- **No reference is held across a call that takes `&mut World`.** Read what you need into locals (copy an id, a
  number, a `Name`; `clone` a small struct), make the call, then look the object up again by its id: a call may
  spawn, end or move anything. A hook is copied out of its table before the call (`fn` pointers are `Copy`).
- **Results are return values or out parameters**: a struct `<Fn>Out`, or `&mut T` when the caller owns it and
  reuses it; a list filled by a call is `&mut Vec<T>`, cleared by its owner.
- **The handler types are the registry's** (`registry/entries.rs`, `registry/char_hooks.rs`), one `Option<fn>` per
  hook: a notify `fn(&mut World, FighterId, NotifyRef, i32)` (begin / end with the notify's key; the actor and
  stage forms take an `ActorRef` / a `u32` and the notify's index as a `u32`), a character hook
  `fn(&mut World, FighterId, ..)`, a buff `fn(&mut World, FighterId, BuffRef, ..)`, an actor's buff
  `fn(&mut World, ActorRef, u32, ..)`, a world actor `fn(&mut World, ActorId, ..)`, a projectile
  `fn(&mut World, ProjectileId, ..)`, an item `fn(&mut World, ItemId, ..)`, a stage actor
  `fn(&mut World, u32, ..)`, the stage `fn(&mut World, ..)`. A hook that takes a hit takes `&HitPacket`. A timer is
  a command enum entry, run by a `match` in its owner's module.

## Design

- **The state walks are derived.** `#[derive(State)]` writes `Clone` with a field-wise `clone_from` (the standard
  derive's `clone_from` is a whole clone, which allocates) and the desync hash's walk. A save into a ring slot of the
  same shape allocates nothing: `tests/snapshot_alloc.rs` counts it with a global allocator, the one `unsafe` of the
  crate's tree (a test's `unsafe impl GlobalAlloc`; the library is `#![forbid(unsafe_code)]`).
- **The desync hash is FNV-1a 64 over the fields' bits**, in declaration order, an enum's variant index first.
- **Arenas iterate in insertion order** and `retain` keeps it; a freed slot is reused with a new generation, so a
  stale id reads `None`.
- **`World::new` takes `Arc<GameData>`**: the World and every snapshot share the data without a copy. `Names` is
  built at bind from the cast's and the data's keys and is read-only after (a run-time string is a typed key,
  `events::SoundKey`).
- **A fighter's hooks are bound at `World::new`** from its character key; an unknown key is a `BindError` naming
  `MatchSetup.players[i].character`. The hooks are copied with the fighter and not hashed (they follow from its key).
- **The build's class names are enums** (projectiles, items, world actors, stage actors, buffs), with `name()`
  giving the Blueprint class.
- **Objects every fighter shares are the World's**: the combo reset, the shared voice lines, the peers and the stage
  platforms are World fields the fighter code reads through the World.
- **`mvs-anim` runs over `mvs-data`'s records.** Its `MontagePlayer { m: &Montage, s: &mut MontageState<K> }` is
  made per call from the bound data's montage and the owner's state, which keeps the montage as a key (`Name`).
  Nothing in `mvs-anim` copies a record, so the fighter, a mesh actor and a stage actor hold only state.
- **The bot trees are `World::bot_trees: Option<Arc<mvs_data::BotTrees>>`**, filled at set-up when a bot is in the
  match and shared with every snapshot; `None` for a match without bots.
- **Per-object side data is a field of that object**, or an `IndexMap` side table of the World where the key is not
  one object's (`World::actor_delegates`, `PawnControllers::ctl`). Side data keyed by the match's data is computed
  at the bind into `World::fixed`.
- **The code's own literals are `name!("...")`.** An event, class, socket or tag name written in the code is the
  `name!` macro: `build.rs` collects every use under `src/` into `CODE`, which every `Names` interns first, so the
  macro is a constant (`names::code_id`) and a literal is interned whether or not the data holds it. A run-time
  lookup by string (`Names::get`) is for strings that come from the data or the set-up.
- **`HitPacket` is typed**: the build's Struct_HitBoxDamage, every member an `Option`, the Hitframe's extras typed,
  `from` the notify it was built from.
- **A nav or anim set is a `SetRef`** (`Base` or `Named(Name)`): the fighter holds which set it plays, the data holds
  the sets.
- **The box samplers are built at the bind**, one per character of the match's data (the cast, the mode's pawns).

## The per-tick trace

`mvs-sim-trace` writes the World as `mvs-trace`'s record each tick and compares it with a baseline: the sim's own
earlier run, or the recordings of the TS oracle the sim was first checked against bit for bit. Where a field's record
value is computed rather than read (a `Name` as its string, a class enum by `name()`, the montage record from the
player over the bound montage), the crate's `frame_of` holds the mapping.
