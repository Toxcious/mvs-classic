# mvs-collision

The sim's geometry queries, in the build's float32. The beta asks PhysX (and a few Blueprint nodes) where shapes
touch; the port answers with its own geometry, written so that it gives the same bits on every machine. Each module
ports the query only: what the sim does with the answer (a landing, a bounce, a hit) stays in `mvs-sim`, and the
shapes come in as arguments.

## Where to start reading

| Module | What it answers | Called from (`mvs-sim/src/`) |
|---|---|---|
| `lib.rs` | `Ground` (a box of the play plane), the float rules below | |
| `capsule` | an upright capsule against a box | `fighter/body.rs`, `fighter/moves/physics.rs` |
| `traces` | the sweep of one body against the stage | `fighter/traces.rs`, `fighter/traces/solids.rs` |
| `solids` | a stage solid's section by the play plane, its floor, the way out | `fighter/traces/solids.rs` |
| `edges` | the edge traces' polygon queries (Comp_EdgeTrace's Blueprint nodes) | `fighter/traces/edges.rs` |
| `rotator` | FRotator / FQuat conversions for `edges` | `fighter/traces/edges.rs` |
| `boxes` | hit shapes against hurt shapes | `combat/boxes.rs` |
| `capsule_mtd` | the least move out of a box (PhysX's computePenetration) | `actors/projectile_move.rs` |
| `capsule_overlap` | a spawned actor's capsule against a fighter's | a few characters' actors |
| `rigid_sphere` | PhysX 3.4's contact step for a simulating sphere or capsule | bombs, the safe, grenades |
| `sweep` | a sphere swept against one box, for the bots' traces | `ai/sweep.rs` |

## The float rules

- The interface is `f64` (`impl Into<f64>` arguments, `f64` fields and results): the sim's float32 widens exactly.
  Each query narrows its arguments once at entry (`arg`), computes in float32 in a fixed order, and widens its
  result (`out`).
- The PhysX stand-ins run as the build's PhysX does, with denormals flushed to zero (FTZ and DAZ): `arg`, `out` and
  `ftz` in `lib.rs`. `edges` and `rotator` port Blueprint nodes and do not flush.
- `!(a < b)` is written as is, because it is true for a NaN where `a >= b` is not; a clamp is written out for the
  same reason. Clippy's suggestions to "simplify" these are turned off in `lib.rs`.
- Math goes through `mvs-math` (`f32::crt`, `f32::fmath`, `js::min` / `max`), never the platform's float functions.
  The crate's `clippy.toml` is the same file as `mvs-sim`'s; `mvs-sim/tests/state.rs` checks that they stay equal.

## Check your change

```
cargo dev check -p mvs-collision --tests
cargo dev trace --all        # the sim's traces are this crate's real test
```
