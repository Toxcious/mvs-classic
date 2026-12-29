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
- CMake, Ninja and LLVM's `clang-cl`, `llvm-lib`, `llvm-rc`, `llvm-mt` and `lld-link` for the Windows build including SDL3;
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
Each branch push starts [`build.yml`](../.github/workflows/build.yml) for the programs and
[`test.yml`](../.github/workflows/test.yml) for formatting, Clippy and tests. A version tag starts
[`release.yml`](../.github/workflows/release.yml), which reuses that commit's build. It waits only for
the build, so check both runs before tagging. Only `mvs-version` carries the release version.

1. Commit the release's code. Then set the version in `crates/mvs-version/Cargo.toml` (`0.2.0` say) and commit it
   with `Cargo.lock` and nothing else (`cargo check -p mvs-version` writes the lock).
2. On that clean tree, make the self check's reference for that code, `self-check.json`:
   - on Windows, `powershell -NoProfile -File tools/self-check.ps1 -Version 0.2.0`;
   - on Linux, `pwsh -NoProfile -File tools/self-check.ps1 -Version 0.2.0`, with PowerShell (`pwsh`) installed and
     `tools/linux-build.sh deps` run first.

   Commit `self-check.json` on its own. The packer refuses code changes in that commit or later.
   If the code changes, commit the change and generate a fresh reference.
3. Push the commits together. Once both workflows pass on the final commit, tag that exact commit
   with `git tag v0.2.0 <commit>` and push the tag with `git push origin v0.2.0`. Version tags are permanent.
   For a prerelease such as `v0.2.0-test1`, use `0.2.0-test1` throughout steps 1 and 2.
4. The release workflow creates a draft on the Releases page. An existing release for that tag, including
   a draft, blocks another run. Check the existing draft before continuing. Fix a published release
   with a new version.
5. Verify the three zips (Windows game, Linux game and relay), their `.sha256` files, `SHA256SUMS`,
   attestations and release notes. Publish the checked draft on the Releases page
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
