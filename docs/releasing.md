# Releasing MVS Classic

For whoever maintains the repo or a fork of it: how a release is packed and published. Building and changing the
game is `docs/development.md`; nothing here is needed for that.

The game zips include support for [custom fighters](mods.md#custom-fighters), switched off by default.
Players install fighters separately in the launcher. The [examples](../examples/lab-fighters/README.md)
and [command line checks](making-fighters.md#check-a-package) are available from the source tree.

## Pack a release on Linux
On Linux, `cargo run --release -p mvs-dist -- build --version <x.y.z>` makes the whole release: the Windows and
Linux game zips and the relay's zip. It builds the Linux game and relay in the container (`--game-linux` and
`--relay-linux` take ones built elsewhere) and the Windows programs on the host through `tools/windows-cross.sh`,
which needs:

- Rust through rustup on the host (`mvs-dist` runs there too), with the Windows target for the pinned compiler:
  `rustup target add x86_64-pc-windows-msvc --toolchain <the rust-toolchain.toml channel>`;
- LLVM's `clang-cl`, `llvm-lib` and `lld-link`;
- a splat of Microsoft's CRT and Windows SDK at `~/.cache/xwin/splat` (or `XWIN_SPLAT`), made with
  `xwin --accept-license splat`. Running that accepts Microsoft's license terms for those files, which is yours to
  do: the script never runs it.

The self check runs the Windows game under Wine, so Wine is needed too, in a prefix of its own beside the output
folder that is removed at the end; your own Wine prefix is not touched. `--eos` takes the EOS SDK's libraries from
the repo's `third_party/eos` (`MVS_EOS_DLL` and `MVS_EOS_SO` name other copies of the Windows DLL and the Linux
library) and the credentials from `MVS_EOS_CREDENTIALS`. The guard reads the paks' key from the beta's exe beside the
paks (`docs/development.md` "Point the tools at your beta"), or from `MVS_PAK_KEY`. `release-check` tests the
Windows updater and needs Windows.

The releases on the repo's Releases page are packed on GitHub instead, as "Make a release" below shows. Every push to a
branch also makes a Linux test build (no EOS files, not a release): when its tests have passed, open the push's
"test" run on the repo's Actions tab and download `mvs-classic-linux` under "Artifacts".

## Make a release
A release is packed on GitHub from the programs GitHub already built for the commit you tag; nothing is built again
for it. On every push to every branch, [`build.yml`](../.github/workflows/build.yml) builds the programs and
[`test.yml`](../.github/workflows/test.yml) runs the format check, Clippy and the tests.
[`release.yml`](../.github/workflows/release.yml) packs the release when a version tag is pushed. It waits for the
commit's build, not for its tests: you wait for both before you tag. The release's version is the version of the
small crate `mvs-version`, and every other crate stays at `0.0.0`, so setting it compiles again only what reads it
(the game and launcher, and the relay's program). The workflows' header comments say what each step does and why.

1. Commit the release's code. Then set the version in `crates/mvs-version/Cargo.toml` (`0.2.0` say) and commit it
   with `Cargo.lock` and nothing else (`cargo check -p mvs-version` writes the lock).
2. On that clean tree, make the self check's reference for that code, `self-check.json`:
   - on Windows, `powershell -NoProfile -File tools/self-check.ps1 -Version 0.2.0`;
   - on Linux, `pwsh -NoProfile -File tools/self-check.ps1 -Version 0.2.0`, with PowerShell (`pwsh`) installed and
     `tools/linux-build.sh deps` run first.

   The script refuses to run while the code has uncommitted changes, because the release checks that the code has
   not changed since the commit that holds `self-check.json`, and not in that commit either: commit the code first,
   then `self-check.json` on its own. Push the code and both commits together.
3. Once both `test.yml` and `build.yml` have passed on the last commit, tag it and push the tag:
   `git tag v0.2.0`, then `git push origin v0.2.0`. `release.yml` also waits for the commit's build if it is still
   running, but a version tag cannot be moved or deleted on this repo, so a tag on a commit whose build then fails
   costs its version number. A suffix (`v0.2.0-test1`) makes a prerelease: a test tag. For one,
   `mvs-version`'s version must be `0.2.0-test1` exactly (step 1 and `self-check.json` are made for it), and the zips
   are named by it. The updater never offers it.
   A tag that already has a release, a draft included, is refused before anything runs: delete that release (and
   the tag, if it is to move) first.
4. When `release.yml` has run, the release is a draft on the repo's Releases page: three zips (the Windows game, the
   Linux game, the relay for both), a `.sha256` beside each and `SHA256SUMS`. Check it, then publish it there
   (Edit, then "Publish release") or with `gh release edit v0.2.0 --draft=false`. The launcher's patch notes show
   the release's text with a picture its version chooses; a line `<!-- picture: festiversus -->` in the text picks
   one by name instead (the names are `NAMED` in `mvs-ui` `launcher/notes.rs`; GitHub's page does not show the line).

The game's updater offers only the newest published release that is not a prerelease, so players never see a draft
or a prerelease.

The release needs two secrets, set in the repo's Settings, then "Secrets and variables", then "Actions". Either one
missing stops the release, by name.

- `EOS_CREDENTIALS`: the text of `eos.json`, as it is. The game reads it to sign in to Epic's online services, and
  it goes into both game zips. Its client id and secret are hidden in the run's logs.
- `MVS_PAK_KEY`: the paks' key, 64 hex digits. It is never packed: the guard searches every zip for it and refuses a
  zip that holds it.

An attestation is GitHub's signed record of where a file was made and from which commit; the README's "Check a
release's programs" shows how anyone checks one (pinning the signing workflow and the ref, as
`gh attestation verify <file> --repo <owner>/<repo> --signer-workflow <owner>/<repo>/.github/workflows/release.yml
--source-ref refs/tags/v0.2.0`; for a program, `build.yml` and `refs/heads/<default branch>`). A tag on a commit
that was pushed only to another branch (a testing branch, say) still makes a release. Its zips are attested, but its
programs are not: `build.yml` attests the programs only when it builds them for a push to the default branch. The
release's notes say which.
