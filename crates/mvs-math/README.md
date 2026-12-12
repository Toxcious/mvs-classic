# mvs-math

The match's math, the same bits on every machine. The sim, the collision queries and the animation call these
routines, never the platform's float functions, whose results differ by CPU, OS and compiler.

It has two parts:

- **`f32`: the beta's own float32 math.** The C runtime functions the exe imports (`crt`: `sinf`, `atan2f`, `powf`,
  ... correctly rounded), UE 4.26's FMath routines ported from the exe instruction by instruction (`fmath`), the
  vector, quaternion and rotator routines in the exe's order of operations (`vector`), and the SSE reciprocal
  estimates with the exe's Newton steps (`estimate`). This is what the sim computes with today, through
  `mvs_sim::math` (its `ue` module re-exports these).
- **The double-precision part: `js`, `libm`, `hypot`, `det`.** JavaScript's number rules (`Math.min`, `Math.round`,
  `Math.fround`, the `| 0` truncation) and ports of fdlibm and V8's `Math.hypot`. The sim's first port ran on these to
  match the oracle (the earlier TypeScript version of the game, not published) bit for bit; the sim still uses `js`
  for its `min`, `max`, `round` and integer truncations, and the importer, audio and particles use the rest.

## Where to start reading

1. `lib.rs`: the rules in one paragraph.
2. `f32/mod.rs`, then `f32/fmath.rs` and `f32/vector.rs`: the routines the sim's movement and aim math call.
3. `f32/crt.rs`: the correctly rounded C runtime functions; `f32/double_double.rs` is their slow path.
4. `js.rs`: why `min`, `max` and `round` are not `f32::min` and friends (NaN and signed zero).
5. `mvs-sim/src/math.rs`: how the sim sees all this (`narrow`, `real`, `min`, `max`, `dbl`, `ue`).

## How to add a routine of the build

1. Find the routine in the exe and port it into `f32/fmath.rs` (an FMath routine) or `f32/vector.rs` (a vector or
   rotator routine): the same float operations in the same order, each comparison taking the branch the exe takes
   on a NaN.
2. Re-export it in `mvs-sim/src/math.rs`, module `ue`.
3. Add a check in `mvs-math-check`'s `exe-fmath`, which calls the exe's own routine by address over every float of
   one argument and random tuples, and a few of its results as a test in `tests/f32_fmath.rs`.

## Traps

- **Never `mul_add`, never `f32::sin` and friends.** Plain `+ - * /` and `sqrt` give the same bits everywhere, and
  Rust never fuses or reorders them. The sim crates' `clippy.toml` refuses the others; this crate has no such file,
  so here the rule is kept by hand.
- **`estimate` is AMD Zen 4's table.** The build's `rsqrtss` result depends on the player's CPU; the port fixes one
  (the `// Deviation:` in `f32/estimate.rs`). `f32/estimate_tables.rs` is generated: do not edit it.
- **`tests/tape.rs` needs the oracle's math tape** and passes with a note without it.

## Check your change

```
cargo dev check -p mvs-math --tests
cargo dev tool exe-fmath <name>     # long; Windows; needs the beta's exe (--exe <path>)
cargo dev trace --all               # when the sim calls what you changed
```
