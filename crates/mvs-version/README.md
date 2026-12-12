# mvs-version

The release's version: `VERSION`, and the lines `mvs --version` and `mvs-launcher --version` print
(`version_line`, `launcher_version_line`). The packaging tool may set `MVS_VERSION` when it builds; otherwise the
version is this crate's own, in its `Cargo.toml`.

The version lives in a crate of its own on purpose: every other crate stays at the workspace's fixed version, so a
new release recompiles only what reads it (`mvs-app` and `mvs-relay-server`). Keep it that way: a library
that other crates build on does not depend on this one.

Setting the version for a release is a step of `docs/releasing.md` "Make a release".
