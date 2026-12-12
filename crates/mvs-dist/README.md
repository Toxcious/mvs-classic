# mvs-dist

The maintainer's release tool, `mvs-dist`: it builds the game, the launcher and the relay for a version, lays out
the release folder, packs the zips and guards them. Players and contributors who only change the game never need
it. How and when to make a release, and what GitHub's release workflow does with this tool, is
`docs/releasing.md`; this file is only a map of the code.

## Where to start reading
- `src/bin/mvs-dist.rs`: the commands (`build`, `guard`, `serve`, `release-check`) and their flags in the header.
- `src/pack.rs`: `pack::run`, the `build` command: builds the programs with `MVS_VERSION` and `MVS_UPDATE_FEED` set,
  lays out the folder (names from `mvs-release`), runs the self check's match, zips, then guards. On a Linux host it
  cross-builds the Windows programs and runs them under Wine.
- `src/guard.rs`: the guard. No file of the beta and no pak key in a zip (the key from `MVS_PAK_KEY` or
  `content/local.json`), Epic's client credentials only in `resources/eos.json`, and only names, sizes and hashes
  in the build list the exe embeds. It never prints the key.
- `src/serve.rs`: a local update feed on 127.0.0.1, in the GitHub API's shape.
- `src/check.rs`: `release-check`: two test releases built against the local feed and walked through the guard, the
  self-test and an update (Windows only).
- `notices/`: text packed into the release beside Epic's SDK.

## Traps
- `build --eos` packs Epic's SDK and credentials (`MVS_EOS_CREDENTIALS`); without `--eos` the release has no Epic
  files, and its game runs without Epic's online services. A fork with no credentials of its own builds so.
- The guard is the last check before a zip is handed out: a change to what a release holds makes the guard allow
  it, never the other way round. A unit test and `release-check` plant forbidden files (`check::plants`) and fail
  if the guard lets one through.

Check: `cargo dev check -p mvs-dist --tests`; for a change to packing or the updater, `cargo run --release -p
mvs-dist -- release-check` on Windows.
