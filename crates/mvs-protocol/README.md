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
10. `fighters.rs`: the enabled fighters a lobby or queue join carries and the gameplay hashes and each player's lobby report.
11. `agreement.rs`: the stages and rules selected for a custom lobby, their checks and the exact draw.
12. `vectors.rs`: where tests find golden vectors (see "Check your change").

## Versions and compatibility
Four numbers decide who may talk, and each fails differently.

- `RELAY_WIRE_VERSION` (`relay_wire.rs`) guards the relay wire: the handshake, the frame layout, the sealing and
  the relay's own messages. Bump it by hand when a relay or a game of the old number could no longer read the other.
- `PROTOCOL` (`version.rs`) guards the host core's messages and a match's packets. Bump it by hand in every change
  to what crosses the wire.
- The compatibility id (`mvs-app` `online/glue.rs`, `compat_id`) says whether two games build the same sim and
  tables. Nobody bumps it: it hashes the store's build id, the game version, `NUMERICS_VERSION`, the importer's kind
  versions and the shipped layouts. Which stages and rules a player installs or enables stays out of that id.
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

A `PROTOCOL` bump requires rebuilding and redeploying each relay hosting rooms or queues for that version
(`docs/relay.md`). A secondary match referee can stay on an older version while its `MATCH_FORMAT` and
relay wire remain compatible. Do not bump the protocol for a change older readers survive. Fields a reader ignores
and a message an old core drops are safe: a lobby's `name` is the example in `version.rs`. When in doubt, bump and
add a line to the history.

## Queue content

Protocol 45 changes the game and the host core. Rebuild both and the relay that hosts rooms and queues.
The relay wire, the referee's `MATCH_FORMAT` and the input packets are unchanged.
The `match.record` message no longer includes the redundant `modded` flag.
In custom games `lobby.check` includes `mode: true` when a checked rule replaces scoring.
All human players must confirm this for their two-team match before the host accepts scores
above the ordinary ring-out limit.

* Each `queue.join` advertises up to 64 fighters and 64 enabled external stages. A stage row carries a map ID,
  combined revision and eligible modes in `QUEUE_MODES` order. Stage rows are sorted by unique map ID. When
  sending stages the game also sends `stock`, the four base map counts in the same mode order. The join fits
  in 64 KiB with `t` first. The game omits creator links.
* `queue.found` pins the fighters with matching IDs and gameplay hashes and the stages with matching IDs and
  revisions eligible for this mode across every human. Shared maps follow the base maps. Without a common
  count or shared stages, games use only their base maps. The same `mapPick` and `queue_rules::map_index`
  choose every round. A base draw leaves `map` empty on the wire. An external draw includes its exact
  `map` and `content` in the reveal and start.
* A player who picks a custom fighter can include a stock `backup` in `queue.join` with its own `character`,
  `skin` and optional `loadout`. If the group lacks that custom fighter, the host uses this player's backup
  and sends it as their ordinary pick in `queue.found`. When every pick is resolved, play goes straight to
  perk selection.
* An unavailable pick without a backup is cleared in `queue.found`, which sets `repick`. A `pm.begin` with
  that same match ID and no `rematch` opens selection for all. A timeout ends the match before play.
  Later rematches keep the same shared content.

## Ready votes in custom games

In protocol 48 each `lobby.state` carries a gameplay `data.revision`. Echo this number as
`revision` on `lobby.setReady`. The host accepts a positive vote only for the current revision.
A stale request gets a fresh state, and a guest can withdraw a vote at any revision.

The host accepts `physics` as one validated `mvs_mutators::Physics` object on `lobby.setOption`.
The lobby state and match setup omit this field when all its values are standard.
Include the seated account IDs in match order as `slots` when sending player overrides.
The host checks the order before applying the edit. The lobby remaps existing overrides by
account when seats move, and drops those belonging to players who leave the playing seats.

## Custom stage and rule agreement

Protocol 47 preserves two action directions, releases and re-presses in one 22-byte sample.
Protocol 46 checks the build and validates each member's enabled fighters independently.
The host sends a `lobby.mods` offer per member when someone joins or changes their list.
Each carries up to 64 enabled fighters, stages and rules per category, with names and revisions.
The game combines them for display. Only seated humans determine the playable set. An overflow
flag indicates that a display list was shortened. Gameplay checks use the actual selection.
Only shared fighters can be picked. A watcher arriving after picks lock gets only played fighters in `pm.begin`.
The host reports `data.busy` in `lobby.state` to members waiting for a match they can watch.
Between sets the leader can send `lobby.setMod` with `kind`, `id` and `enabled`. Each
`lobby.state` carries the room's exceptions in `data.disabledMods` when nonempty.
Disabling a rule or stage preserves the original preferences for when it returns.

A lobby with a package stage or selected rule uses these ordered channel 0 messages.
Ordinary stage lists can use `lobby.setMaps`. A new rotation during a Winner Stays On stop
uses a proposal so the new pair can check every stage.

| Message | Contents |
|---|---|
| Leader to host, `lobby.propose` | One complete ordered rotation of up to 64 distinct map names, and up to four rules sorted by unique ID. Each package stage, including Moonbridge, has a combined play and presentation revision. Each rule has a revision and up to eight signed integer settings. |
| Host to room, `lobby.state` | When `data.proposal` is true, a returning screen waits for the current agreement before sending saved map or weather preferences. |
| Host to room, `lobby.agreement` | Generation, proposal, match shape, player IDs and team numbers in slot order including bots. An empty proposal clears the check. |
| Member to host, `lobby.check` | Generation and an indexed status for every stage and rule. A different revision includes the installed digest. |
| Host to room, `lobby.checked` | The member's ID from the connection and the reply. A missing reply stays pending. |

The map ID reserves `map_stage_<id>` for external packages and `map_custom_moonbridge` for the included one.
Each requires a lowercase SHA-256 digest. A stock name carrying a digest or a package name without one is invalid.
The name shown for a missing package has no authority. The host never receives package files.

The host accepts a proposal atomically, with a 32 KiB limit. A check has an 8 KiB limit. The older map list and
start request have 12 and 8 KiB limits to fit long names. Like a fighter list, each long message puts `t` first.
The transport still caps a reassembled message at 64 KiB. See the size and round-trip tests in `agreement.rs`.

The start request retains the original ordered proposal. Once all seated humans have replied,
the host skips unavailable rules and sends a fresh generation for the remaining ones. In that case
`selectedRules` preserves the full preferences. Each reduction rechecks the stages and scoring.
Only shared stages enter the draw. An empty draw prevents the start.
The chosen `content` travels in a watcher's `pm.begin`, in `pm.all` at the reveal, and in `match.start`.
It includes the exact stage, weather and rules even when a mixed rotation draws a standard stage.
See [the host's agreement checks](../mvs-host/README.md#checking-a-custom-rotation).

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
