# mvs-vfx

The Cascade particle player on the CPU: systems read from the store's particles
kind (`data`, `template`), spawned and ticked (`player`, `system`, `emitter`, `distribution`, `math`), and each
emitter handed to the renderer as an `EmitterDraw` in the build's particle vertex layout (`draw`). No GPU code.

`mvs-render` drives it: its effects (`fx.rs` `Fx`) and the stage's scenery spawn, move and end systems on one `Player`
after each sim step, and `Renderer::draw` asks it for the frame's draws.

The player's random draws come from one shared stream, so recorded pixels cannot match: the player is
checked by a recorded particle tape of its draws.

## Where to start reading
1. `src/player.rs`: `Player`, its calls (`spawn`, `spawn_attached`, `kill`, `deactivate`, `set_param`, `tick`,
   `draws`) and `SystemId`.
   `src/player/burst.rs` builds one sprite emitter per custom burst. Registration borrows a sprite material
   from the local import and binds both the package event name and the full revision path for the match.
2. `src/system.rs`: a spawned UParticleSystemComponent, its emitters, activation and completion.
3. `src/template.rs`: an emitter's template; `module_of` reads each module of the store's entry into a `Module`.
4. `src/emitter.rs`: FParticleEmitterInstance: `tick`, the modules' spawn (`spawn_module`) and update
   (`update_all`), beams and ribbons.
5. `src/fill.rs` and `src/draw.rs`: the particles as vertex data, `EmitterDraw`.

[Package sprite bursts](src/player/burst.rs) resolve local names before a match and
use the usual particle player. A reused player clears these names between matches.

## How a tick flows
1. `Player::spawn` (or `spawn_attached`) finds the system in the store and makes its emitters from their templates.
2. `Player::tick(dt)` ticks every system once per sim step: each emitter spawns by rate and bursts, runs its spawn
   and update modules, kills what ran out, and a finished system ends.
3. Each drawn frame, `Player::draws(view_origin, alpha, &mut out)` fills one `EmitterDraw` per emitter that shows,
   sorted as the build sorts them.

## Add a module type
1. A variant in `Module` and a case in `module_of` (`src/template.rs`) that reads its properties. A type with no case
   becomes `Module::None` and does nothing.
2. Its spawn case in `EmitterInstance::spawn_module`, its update case in `update_all` (`src/emitter.rs`).

## Traps
- The crate holds the sim crates' `clippy.toml`: the standard library's float routines (`sin`, `powf`, `min` ...)
  and `HashMap` are refused; use `mvs-math` and `IndexMap`, as the sim does, so a replay gives the same particles.
- Every draw of a random number comes from the player's one stream in a fixed order: a new draw in a module moves
  every draw after it.

## Check your change
- `cargo dev check -p mvs-vfx --tests`. `tests/store.rs` plays the systems of the dev store (it skips without one).
- `tests/tape.rs` replays a particle tape the oracle recorded (an earlier TypeScript version of the game, not
  published) bit for bit; without the tape it passes with a note. A change meant to move nothing, such as moving code,
  is then checked by reading the diff (`git diff --color-moved`).
