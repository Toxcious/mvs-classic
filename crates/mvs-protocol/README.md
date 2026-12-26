# mvs-protocol

What the parts of online play agree on. The game (`mvs-net` and the menus), the host core (`mvs-host`) and the relay
(`mvs-relay`) all depend on this crate for the shape of every message, packet and rule they exchange. It holds types,
constants and pure functions only: no sockets, no clock of its own (callers pass `now` in), no game data and no sim.

## Who talks to whom
Four crates take part in online play. Read this once; the other READMEs refer back to it.

- **The game** runs the menus and the match. Its net service (`mvs-net`) runs on a thread of its own and signs in to
  backends: a relay, Epic, or a LAN host. The match itself is `mvs-net`'s `Session`: rollback over the sim.
- **The relay** (`mvs-relay`, run by the `mvs-relay` program from `mvs-relay-server`) is a server any player may run.
  It holds lobbies, searches, invites and presence, carries packets between players, and also **runs host cores and
  referees itself**: one for its queue, one for every custom lobby made with `host`.
- **The host core** (`mvs-host`) is the rules of one session: a custom lobby, a queue lobby, the pre-match, votes,
  rematch, who leaves. It sees messages only; it never sees a match's inputs.
- **The referee** (`referee.rs` here) owns one match's clock and rules every human slot's input stream. It runs on
  the relay, or in the net thread of a human whose app was chosen as referee (`path.rs`).

Where a host core runs: on the relay for the relay's queue and relay-hosted lobbies (`mvs-relay/src/hosted.rs`); in
the hosting player's net thread for an Epic lobby (`mvs-net/src/service/hosting.rs`); inside an in-process relay core
for a LAN or direct host (`mvs-net/src/lan/direct.rs`). Every game runs its own sim under its own `Session`.

Two layers of messages:
- The **relay wire** (`relay_wire.rs`, sealed by `relay_seal.rs`): between a game's net thread and a relay. TCP
  frames for control, UDP for match packets. Channel 0 is reliable, channel 1 is not. After an X25519 key exchange
  and Ed25519 signatures, frames are sealed.
- The **host core's messages** (`messages.rs`: JSON `{ "t": "<name>", ... }`) and a match's **binary packets**
  (`match_wire.rs`). They ride the wire's channels: messages on channel 0 (cut into pieces by `p2p_frame.rs`),
  packets on channel 1.

## Where to start reading
1. `version.rs`: `PROTOCOL` and its history, one line per bump.
2. `relay_wire.rs`: the relay's module doc is the best overview of the wire; `RELAY_WIRE_VERSION`, `ClientMessage`,
   `ServerMessage`, peer handles, hosted sessions.
3. `messages.rs`: `ClientMessage` (game to host core), `ServerMessage` (host core to game), `OptionWire`.
4. `lobby_rules.rs`: the custom lobby's rules: `OptionKey`, `OptionValue`, `LobbyOptions`, `LobbyRules`,
   `match_setup` (the lobby's start makes a `StartedMatch`).
5. `setup.rs`: `MatchSetupWire`, the match set-up every game builds its World from.
6. `match_wire.rs`: a match's timing constants and binary packets (`INPUT_DELAY`, `DEADLINE`, `input_header`).
7. `referee.rs`: `Referee`, driven through `receive`, `pump` and `receive_watcher`.
8. `path.rs`: `should_measure` and `choose`: who referees a match. `match_server.rs`: a match played on another server
   than its core's: the ticket, its secret, the server's signed news; `version::MATCH_FORMAT` says which servers can.
9. `queue_rules.rs`, `online.rs`, `lobby_listing.rs`, `record.rs`, `profile.rs`: queue rules, the compatibility id and
   hello shapes, the browser's listing, the match record, the career screen's data.
10. `fighters.rs`: the enabled fighters a lobby or queue join carries and the exact gameplay check for admission.
11. `vectors.rs`: where tests find golden vectors (see "Check your change").

## Versions and compatibility
Four numbers decide who may talk, and each fails differently.

- `RELAY_WIRE_VERSION` (`relay_wire.rs`) guards the relay wire: the handshake, the frame layout, the sealing and
  the relay's own messages. Bump it by hand when a relay or a game of the old number could no longer read the other.
- `PROTOCOL` (`version.rs`) guards the host core's messages and a match's packets. Bump it by hand in every change
  to what crosses the wire.
- The compatibility id (`mvs-app` `online/glue.rs`, `compat_id`) says whether two games build the same sim and
  tables. Nobody bumps it: it hashes the store's build id, the game version, `NUMERICS_VERSION`, the importer's kind
  versions and the custom maps.
- The code versions (`LOBBY_CODE_VERSION` in `mvs-net` `codes.rs`, `DIRECT_CODE_VERSION` in `mvs-net`
  `lan/direct_code.rs`) guard the layout of a pasted lobby code. Bump one by hand when its code's layout changes.

What a mismatch does:
- **Wire version:** refused at the hello. The relay answers `wire version not N`
  (`mvs-relay/src/server.rs`); the game reports that the relay speaks another version
  (`mvs-net/src/link/relay.rs`).
- **`PROTOCOL`:** the relay's welcome and the host core's first `server` message carry it, and a host core refuses a
  hello with another one. The game stays connected to such a relay but does not use its hosted lobbies or queue
  (`mvs-net` `service/relay_host.rs`, `other_protocol`); the launcher says the relay is reached but not used.
- **Compatibility id:** a join with another id is refused with a note saying which release is older
  (`online.rs`, `compat_note`).

A `PROTOCOL` bump makes every relay out of date: the relay runs host cores of the same number, so each one must be
rebuilt and redeployed (`docs/relay.md`). Do not bump it for a change older readers survive. Fields a reader ignores
and a message an old core drops are safe: a lobby's `name` is the example in `version.rs`. When in doubt, bump and
add a line to the history.

## How to ...

### Add a lobby option
A lobby option is a setting the leader changes that a custom match then plays by (Parry is the simplest: a bool).
Every place, in order. Missing the last ones fails quietly, so go through all of them.

1. `lobby_rules.rs`: a variant in `OptionKey` and in `OptionKey::ALL` (the array's length changes). A field in
   `LobbyOptions` with `#[serde(default, skip_serializing_if = ...)]` so older cores' lobbies still read; its value in
   `LobbyOptions::default`, `get` and `set` (refuse invalid values there). A new value shape (not bool, set or wheel)
   also needs a variant in `OptionValue`.
2. `lobby_rules.rs`: a field in `LobbySetup`, filled in `LobbyRules::match_setup` from the options.
3. `setup.rs`: a field in `MatchSetupWire`, left off the wire at its default.
4. `messages.rs`: only for a new value shape: a variant in `OptionWire`.
5. `version.rs`: bump `PROTOCOL` and add the history line.
6. `mvs-host` `lobby.rs`: its value's parse in `option_value` for a new shape of value, and the field copied in
   `setup_wire`. The key's name on the wire is `OptionKey::wire_name` in this crate, spelled there once for both
   sides; a test fails when a key is missing from `OptionKey::ALL`.
7. `mvs-sim` `setup.rs`: the field of `MatchSetup` the sim reads.
8. `mvs-sim-trace` `lib.rs`: an arm in `setup_of`. This is the online game's set-up reader too (through `mvs-app`
   `online/glue.rs` `setup_of_wire`). An unknown key is an error there, not a silent skip.
9. `mvs-ui` `menu/lobby/net.rs`: `NetLobby::set_option`, for a new shape of value only (the key's name comes from
   `OptionKey::wire_name`).
10. `mvs-ui` `menu/lobby/mod.rs`: copy the field in `LocalLobby::match_setup`. It names every field of `LobbySetup`,
    so the build fails until the new one is taken.
11. `mvs-ui` `menu/widgets/custom_settings.rs`: a row, and its words in `menu/custom_text.rs`.
12. If the option also belongs to the Lab or must survive a saved replay: `mvs-ui` `menu/training_config.rs` and
    `menu/screens/lab.rs`; `mvs-app` `lab_setup.rs` (`lab_setup`, `first_config`, and the restart key
    `lab_roster_skins` builds), `replay/file.rs` (`wire_of`), `run.rs` (`lab_swap_ready`'s check of what changed) and
    `match_lab.rs` (the pause's check).
13. Tests: a case in `lobby_rules.rs`'s tests and one in `mvs-host/tests/` (`lobby_defense.rs` is the model).

### Add a relay message
1. `relay_wire.rs`: a variant in `ClientMessage` or `ServerMessage` (the serde tag is `t`). Bump
   `RELAY_WIRE_VERSION` if an older relay or game would fail on it.
2. `mvs-relay/src/core.rs` (or `server.rs` for the handshake and framing): handle it.
3. `mvs-net/src/link/relay.rs`: send or read it on the client.
4. Tests: `tests/relay_messages.rs` here, `mvs-relay/tests/core.rs` or `wire.rs`.

### Add a host core message
1. `messages.rs`: a variant in `ClientMessage` or `ServerMessage`, bump `PROTOCOL`.
2. `mvs-host/src/core.rs`: add its name to `HANDLERS` and a branch in `Core::handle`; the rules go in the file of
   its topic (`lobby.rs`, `queue.rs`, `prematch.rs`, `play.rs`).
3. The sender: `mvs-ui` `menu/lobby/net.rs` (lobby messages) or `mvs-net`'s service.

## Traps
- Most message types are enums for writing only: receivers read the JSON field by field. A renamed field breaks the
  reader without a compile error. The round-trip tests are the guard.
- `PROTOCOL` and `RELAY_WIRE_VERSION` are separate. A change to a host core message does not touch the wire version.
- Several tests need golden vectors that this repository does not hold (see below). They pass with a note when the
  vectors are absent, so a green run may not have checked them.

## Check your change
- `cargo dev check -p mvs-protocol --tests`
- Tests that run without outside files: `relay_messages`, `seal_vectors`, `seal_alloc`, `referee_watchers`,
  `path_vectors` (its cases are in the file) and the unit tests inside `src/`.
- Tests that read vectors recorded by the earlier TypeScript version of the game ("the oracle"): `protocol_vectors`,
  `record_vectors`, `referee_tape`, `wire_vectors`. They look in the folder `MVS_NET_VECTORS` names,
  else `.scratch/net` of the main checkout (`vectors.rs`); with none they print a note and pass.
