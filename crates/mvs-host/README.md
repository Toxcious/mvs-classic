# mvs-host

The host core: the rules of one online session. A session is a custom lobby, a queue lobby, or the relay's open queue
(`SessionKind`). The core handles the lobby's settings and members, the pre-match (picks and perks), a queue's votes
and rematch, the start gate of a match, its end and who leaves it. It sees messages only. It tells the match's
referee when a match goes, who leaves and when it ends; it never rules or reads an input.

It holds no game data, no file and no socket. Players come in as `Connection`s, time is the `now` each call is given,
and the core's own deadlines run in `Core::pump`. That is why the same core runs in three places: on a relay, in a
hosting player's net thread, and inside a LAN host (see `crates/mvs-protocol/README.md`, "Who talks to whom").
`mvs-relay` and `mvs-net` own cores; `mvs-protocol` supplies every message shape.

Custom fighters are opt-in. A custom lobby keeps each member's enabled roster on their connection.
Only the seated humans determine the selectable fighters. Their IDs and gameplay hashes must match.
The Mods list includes the enabled fighters, stages and rules of each member. Names and
version labels are for display only. Between sets the leader can exclude a fighter,
stage or rule by kind and id. The exclusions stay with the room through leader changes.
The set freezes the shared roster before selection.

Protocol 45 pairs queue tickets by build, mode, party size and connection quality. Each party member sends their
own enabled fighters and eligible external stages. Once the slots fill, the host keeps the IDs and revisions
shared by all the players for the chosen mode. The same list governs picks and rematches. An empty intersection
plays the base game. For 10 seconds after the last party member joins, a group must support
each custom pick that the party itself can play. The one-way allowance above a measured
fallback grows from 10 to 15 ms during this window, within the ordinary latency limit.
Then the host keeps the 15 ms preference and allows backups. Each missing pick uses its
player's original backup before perks.
Only a missing pick without a backup from an older client reopens selection for everyone. See [the queue messages](../mvs-protocol/README.md#queue-content) and `tests/lobby_fighters.rs`.

History uses the actual stage and locked fighter IDs. A queue result gives lifetime credit to finishers.
In both queues and custom lobbies, only a human-only match with an agreed report contributes to finishers'
trackers.

## Where to start reading
1. `lib.rs`: `SessionKind`, `HostOptions` (how a session is made), `HostTimes`, `HostEvent`.
2. `link.rs`: `Connection` (a player's link: `send`, `close`) and `MatchReferee` (the way out to the referee).
3. `core.rs`: `Core` and its entry points: `connect`, `message`, `closed`, `gone` / `away` / `back` (a match's
   humans), `pump`, `next_due`, `take_events`. `Core::handle` is the table of message names; `HANDLERS` lists them.
4. `lobby.rs`: the custom lobby, `option_value` (a setting's key and value as a member sends it), `setup_wire`
   (the lobby's `MatchSetupWire`). `agreement.rs` checks the proposed rotation and active rules.
5. `queue.rs`, `prematch.rs`, `play.rs`: the queue, the pre-match and set, a match from start to end and chat.
6. `path.rs`: choosing who referees a match (the rule is in `mvs-protocol`'s `path.rs`); `ways.rs`: the ways in order,
   a match opened on another server, and the next way when one fails.
7. `timers.rs`, `bucket.rs`, `rand.rs`, `draws.rs`: the timer queue (steady repeats), a rate limiter, the random
   source behind `HostRand`, and a queue match's choices drawn from every human's draw.

## How it flows
1. The owner builds a `Core::new(HostOptions { .. }, now)` and calls `connect` with a `Box<dyn Connection>` per
   player. The core answers a `server` message that carries `PROTOCOL`.
2. A player's text arrives as `Core::message(key, text, now)`. The core parses the `t`, looks it up in
   `Core::handle` and runs the handler. Replies go out through the `Connection`s; the changes of a lobby go to all
   members as `lobby.state { id, ev, data }`.
3. The owner calls `pump(now)` when `next_due()` says. Timers run in time order, two due at once in the order they
   were set.
4. When a match is to start the core calls `MatchReferee::start` and tells every human where to send packets. It
   learns of a human's leaving from the referee (`gone`, `away`, `back`) and ends the match.
5. What the owner must do (a session ended, a match over) comes back as `HostEvent`s from `take_events`.

## Ready votes

Changing gameplay settings, mod switches, active rules or the available stage pool clears guest
votes and advances the [gameplay revision](../mvs-protocol/README.md#ready-votes-in-custom-games).
During a Winner Stays On break, this keeps the next pair but cancels the automatic start.
Room privacy, highlights, final KO zoom and weather preserve votes. A new stage check generation
can keep the same gameplay revision, for example when a spectator joins.

## Checking a custom rotation

Only the leader can propose stages and rules between sets. The host stamps the
[proposal](../mvs-protocol/README.md#custom-stage-and-rule-agreement) with a new generation when a member,
connection, leader, seat, bot, gameplay option, rule or stage changes. A Ready click or weather edit keeps
the current answers. Weather follows the last accepted proposal in message order. On a rapid return to the
lobby screen the host can defer a repeat snapshot. It retries after two seconds unless a newer snapshot
has already reached the client.

Before any seed or map draw, every seated human must have answered for each row, including a seated leader.
After any unshared rules drop out, a fresh generation checks stages and scoring for the remaining rules.
The host filters the ordered selection to shared stages and keeps the original proposal for the next group.
A spectator needs only the actual draw, played fighters and active rules.
Spectators with the full shared roster can follow selection. Others wait in the lobby and can join at
the reveal or through `watch_late` with a smaller roster. A watcher revoking approval leaves the pre-match.
A returning connection cannot reuse its old answers.

The proposal stays pinned across rematches. Winner Stays On waits for the next pair to answer before starting.
The host can check only the answers. Each game must verify its own files against the reveal and start.
A selected custom rule applies to the whole set. See `tests/lobby_fighters.rs` and `tests/lobby_rotation.rs`.

## How to ...
- **Add a lobby option or a message:** the full list of places is in `crates/mvs-protocol/README.md`. Here that is the
  key in `option_value` and the field in `setup_wire` (an option) or a name in `HANDLERS` and a branch in
  `Core::handle` (a message). A key or message name missing there is dropped without an error.
- **Add a rule to the queue or the pre-match:** the constants (times, counts) are in `mvs-protocol`'s
  `queue_rules.rs`, the logic in `queue.rs` / `prematch.rs`. A time the core waits is a `HostTimes` field, which tests
  shorten.
- **Test a rule:** write a test in `tests/` that uses `tests/common/mod.rs`: `MemoryPeer` links, a `ManualClock` that
  stands still until `advance(ms)`. `tests/lobby_defense.rs` is a small model.

## Traps
- A core is never called from inside one of its own calls: a `Connection::send` must not call back into the core.
  The relay queues such work in an outbox (`mvs-relay/src/hosted.rs`), and a panic in a core ends that core alone.
- `Connection::close` and `Core::closed` are two sides of one close: after `close` a `Core::closed` for the same
  link does nothing.
- Players are told only what `ServerMessage` can say. Words a player reads are codes (`mvs-protocol`'s `messages.rs`),
  worded by the menus, never here.

## Check your change
- `cargo dev check -p mvs-host --tests`
- `tests/host_tape.rs` and `tests/draws_vectors.rs` replay a tape and vectors recorded by the earlier TypeScript
  version of the game ("the oracle"). They look where `mvs-protocol`'s `vectors.rs` says (`MVS_NET_VECTORS`, else
  `.scratch/net`) and pass with a note when there is none. The `lobby_*`, `open_queue`, `path_core` and
  `pm_perk_preview` tests need nothing outside the repository.
