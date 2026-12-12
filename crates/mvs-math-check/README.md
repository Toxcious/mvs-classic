# mvs-math-check

Long checks of `mvs-math`'s float32 module (`mvs_math::f32`), run on request: they take seconds to minutes on all
threads. The sim must produce the beta's own float32 results, so these programs prove that the ports of the C runtime
functions and of the engine's math routines give the same bits. Nothing else depends on this crate, and `cargo dev
check` of the workspace builds it but does not run the programs.

## The programs
Run them with `cargo dev tool <program> [arguments]`. Every one exits 1 on a mismatch.

- `crt-exhaustive [name...] [--slow] [--pairs <n>]`: the correctly rounded `crt` functions (`sinf cosf tanf asinf
  acosf atanf expf logf` on every float input; `atan2f`, `powf`, `fmodf` on edge grids and random pairs) against an
  arbitrary-precision reference. Needs nothing from the beta.
- `zen4-tables`: every float input of `rsqrtss`, `rsqrtps`, `rcpss`, `rcpps` on this CPU against
  `mvs_math::f32::estimate`. `zen4-tables --write <file>` writes the tables off this CPU as Rust instead (the
  generated `estimate_tables` module of `mvs-math`). Needs an x86 CPU.
- `exe-fmath [name...] [--exe <path>] [--samples <n>]`: the `fmath` and `estimate` ports against the beta's own
  routines, called by address in a mapped copy of its exe. Needs Windows and your copy of the beta's exe.

`--slow` also runs each function's double-double path on 2^24 samples; `--pairs` and `--samples` set the random
samples (default 2^26). The names are the functions' own (`sinf`, `atan2f`) for `crt-exhaustive`, and check names
(`atan2`, `vector`, `rotator`, `quaternion`, `random`, `invsqrt` ...) for `exe-fmath`; with none, all run.

`exe-fmath` reads the exe from `--exe`, else from a fixed path of the default Steam depot folder
(`mvs_math_check::exe::EXE`); it does not read `content/local.json`. Give `--exe` with the path of your copy of the
beta's `MultiVersus-Win64-Shipping.exe`. On another system than Windows it prints that it cannot run. The exe is
mapped into the process without being started, and only leaf math routines are called. A flag with no value panics,
and a name that is not a check is not reported: a misspelt name runs nothing.

## Where to start reading
1. `src/lib.rs`: the shared helpers: `same` (equal bits, or both NaN), `next` (xorshift64), `any_float`, `float_in`.
2. `src/reference.rs`: the arbitrary-precision reference (`astro-float`) the C runtime ports are judged by, and its
   own tests.
3. `src/par.rs`: `run`, a range of inputs over every hardware thread in chunks; `Tally` counts mismatches.
4. `src/hardware.rs`: the CPU's own instructions (`rsqrtss` and friends) for `zen4-tables`.
5. `src/exe.rs` (Windows): `Image::load` maps the exe, binds the C runtime imports to the system's, and traps every
   other import; addresses are the exe's own (preferred base 0x140000000). `check_globals` confirms the constants a
   check reads.
6. `src/bin/*.rs`: one `//!` header each says what it takes.

## How to add a check to `exe-fmath`
1. Find the routine's address in the exe and its signature (the port's doc comment in `mvs-math` names the build's
   function).
2. In `src/bin/exe-fmath.rs` add a `wanted("<name>")` block beside the others: fix the other arguments, run one
   argument over every float with `par::run`, add random tuples of `--samples`, call the exe's routine through the
   `Image` and the port, compare with `same`.
3. Run `cargo dev tool exe-fmath <name> --exe <path>`. A new check that cannot fail proves nothing: break the port
   on purpose once and see it report.

## Check your change
- `cargo dev check -p mvs-math-check --tests` runs the quick tests: the reference's own, and a sample of each
  function. They need nothing from the beta.
- The programs above for a change to `mvs-math`'s `f32` module (`crt-exhaustive` first: it needs nothing).
