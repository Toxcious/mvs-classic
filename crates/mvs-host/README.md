# mvs-host

The host core: the rules of one online session. A session is a custom lobby, a queue lobby, or the relay's open queue
(`SessionKind`). The core handles the lobby's settings and members, the pre-match (picks and perks), a queue's votes
and rematch, the start gate of a match, its end and who leaves it. It sees messages only. It tells the match's
referee when a match goes, who leaves and when it ends; it never rules or reads an input.

It holds no game data, no file and no socket. Players come in as `Connection`s, time is the `now` each call is given,
and the core's own deadlines run in `Core::pump`. That is why the same core runs in three places: on a relay, in a
hosting player's net thread, and inside a LAN host (see `crates/mvs-protocol/README.md`, "Who talks to whom").
`mvs-relay` and `mvs-net` own cores; `mvs-protocol` supplies every message shape.

Custom fighters are opt-in. The host freezes the full list of enabled fighter ids and gameplay hashes at lobby
creation or the first join of each queue ticket. A returning member, spectator or party member must match it.
The open queue keeps separate pools by build and this list. Names, links and version labels are for display only.
The same list governs picks and rematches. Even if everyone picks a beta fighter, a nonempty list marks the match
record as modded and excludes it from career progress. See `tests/lobby_fighters.rs`.

## Where to start reading
1. `lib.rs`: `SessionKind`, `HostOptions` (how a session is made), `HostTimes`, `HostEvent`.
2. `link.rs`: `Connection` (a player's link: `send`, `close`) and `MatchReferee` (the way out to the referee).
3. `core.rs`: `Core` and its entry points: `connect`, `message`, `closed`, `gone` / `away` / `back` (a match's
   humans), `pump`, `next_due`, `take_events`. `Core::handle` is the table of message names; `HANDLERS` lists them.
4. `lobby.rs`: the custom lobby: every `lobby.*` message, `option_value` (a setting's key and value as a member sends
   it), `setup_wire` (the lobby's `MatchSetupWire`).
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
