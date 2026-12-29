# mvs-dev

`cargo dev`, the developer's one command. The alias in `.cargo/config.toml` runs this crate's binary in the `trace`
profile. Each command runs the cargo command a developer would otherwise type, with the profile, package and
folders it needs, and prints that command first. `cargo dev` alone lists the commands; `docs/development.md` is the
guide that uses them.

## Where to start reading
- `src/main.rs`: `USAGE` (the list `cargo dev` prints), `dispatch` (one arm per command) and a small function per
  command (`setup`, `import`, `play`, `check`, `trace`, `baseline`). `cargo` runs and prints a command;
  `with_args` puts the developer's arguments after `--`.
- `src/fighters.rs` builds the custom fighter test targets together, then runs the binaries Cargo reported.
  The focused checks use `test_run.rs` to reject passes that lacked their inputs.
- `src/test_run.rs` splits Cargo and test arguments, discovers tests, runs the programs and counts
  missing inputs from their output. Discovery and execution each use the assigned thread budget.
  A single selected test can use the whole budget for its own workers. Named tests and `--strict` require every
  reported input. For each kind of missing input the runner names up to five tests to rerun.
- `src/output.rs` finds the main checkout and checks import and recording destinations before a write.
- `src/preview.rs` saves one offline view and repeats it in a fresh folder. Add a preset to
  `src/preview/scene.rs` with its arguments and expected frame. `src/preview/compare.html.txt` is the
  template for comparing the two PNGs.
- `src/doctor.rs`: `cargo dev doctor`, one line per thing the machine needs and the next command to run.

## How to add a command
1. A function in `src/main.rs` that builds the cargo arguments and calls `cargo(...)`.
2. Its arm in `dispatch` and its lines in `USAGE`, in the right group.
3. Where the guide tells developers to type the plain cargo command, point it at the new one.

## Traps
- The repo's root is fixed when the tool is built (`root`, from `CARGO_MANIFEST_DIR`): commands run there whatever
  the current folder is.
- The baseline folder is `MVS_RUST_TRACES`, else `.scratch/baseline` of the main worktree (`baseline_dir`), so all
  worktrees of a clone share one baseline by default. A linked checkout must choose a separate
  destination to record or import. Check new write options before passing them to a child program.
- Keep this crate small and its dependencies few: every `cargo dev` call compiles it first.

Check: `cargo dev check -p mvs-dev`, then run the command you changed.
