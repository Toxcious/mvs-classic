# mvs-net

Online play from one player's side. It holds two things: the **net service**, a thread that signs in to backends
(a relay, Epic Online Services, a LAN host) and carries a session's messages; and the **match session**, rollback
over the deterministic sim. Only inputs cross the wire. The game (`mvs-app`'s `online/` folder and the menus in
`mvs-ui`) calls this crate; this crate calls `mvs-protocol` for the shapes, `mvs-host` for the host core, `mvs-relay`
for the direct host's in-process relay core, and `mvs-sim` for the World it steps. For who talks to whom, and where
the host core and the referee run, read `crates/mvs-protocol/README.md` first.

## Where to start reading
1. `session.rs`: its module doc is the design of rollback. `Session`, `SessionConfig`, `SlotKind`, `CHECKSUM_EVERY`,
   `MAX_PREDICTION`.
2. `link.rs`: `MatchLink`, the way a session reaches its referee; `SimNet`, an in-memory network with a referee on it
   (latency, jitter, loss, a cut) that the tests use.
3. `codec.rs`: one fighter's input as 22 bytes on the wire.
4. `service.rs`: the net service's module doc, `NetService`, `spawn`; `service/api.rs` has the `NetEvent`s a page
   receives; `service/page.rs` is a page's port to the service.
5. `backend.rs`: the `Backend` trait (lobbies, links, invites, presence), `BackendKind` (`Relay`, `Epic`, `Lan`).
   `backend/memory.rs` implements it in one process for tests; `backend/eos/` is Epic's (the SDK calls, so most of
   the crate's `unsafe` is there); `link/relay/backend.rs` is the relay's.
6. `link/relay.rs`: the relay client: TCP for control, UDP for match packets, the sealed handshake. `link/relay/` holds
   `key.rs` (the player's key), `resume.rs` (a dropped connection taking its seat back) and `faults.rs` (test faults).
7. `service/custom.rs`, `queue.rs`, `relay_host.rs`, `hosting.rs`, `refereed.rs`, `path.rs`: the session kinds.
   `service/match_servers.rs`: the other servers a match may be played on: their round trips, the places held there.
8. `lan/`: LAN and direct play: `direct.rs` (a lobby served by the app itself), `direct_code.rs`, `announce.rs`.
9. `events.rs`: showing each sim event once under rollback. `codes.rs`: the lobby codes players paste.

## How a match runs
Queue discovery uses the mode and base game compatibility ID. Each player's join advertises their enabled
fighters and eligible external stages. Epic peers replay the complete join when changing host. Relay clients
append their round trip while preserving the leading message tag, which admits joins over 4096 bytes.
The host intersects compatible revisions for the set and sends the shared lists in `queue.found`.
A missing fighter uses the player's chosen original backup before perks. Only a missing fighter
without a backup still opens `pm.begin` to choose again in the same session.
Custom lobbies, including direct LAN games, admit different libraries. Protocol 46 shares
fighters and selected stages among the seated players and checks the active rules.

1. The pre-match ends and the host core tells the referee to start. The game builds its World from the `MatchSetupWire`
   it was sent, and a `Session::new(&world, config, now)`.
2. Each frame the game calls `Session::advance(world, bots, device_input, now)`. It sends its own input to the
   referee, takes the ruled inputs of every slot that came back, and steps the World.
3. Ticks the referee has ruled for every human slot are *confirmed*. The session keeps a snapshot at the end of the
   confirmed line (a `SnapshotRing` from `mvs-sim`) and shows a predicted line beyond it.
4. When rulings arrive that differ from a guess, the World goes back to the snapshot, the confirmed line moves on, a
   new snapshot is taken and the predicted ticks run again. When the guesses held, the predicted ticks are kept
   (`holds`).
5. Bots think only on the confirmed line, so every peer gets the same bot inputs.
6. Every `CHECKSUM_EVERY` (30) confirmed ticks the session hashes the state and compares it with the other peers'
   hashes. A difference is a desync (`Session::on_checksum` hook).
7. `Session::packets` drains what the session wants sent; the caller hands it to its `MatchLink`. A spectator's session
   goes through `advance_watch` instead.

## How to ...

### Add a lobby option
The recipe is in `crates/mvs-protocol/README.md`. The net crate has no step of its own unless the option changes a
match packet: then see `match_wire.rs` there and `codec.rs` here.

### Add a backend call
1. `backend.rs`: the method on `Backend`, and a `BackendEvent` if its answer is an event. A call that waits returns
   an `Ask` and its answer arrives from `poll` as `BackendEvent::Answered`.
2. Implement it in `backend/memory.rs`, `link/relay/backend.rs`, `lan/` and `backend/eos.rs` (or refuse it there).
3. Use it from the session kind in `service/` that needs it.
4. A test over the memory backend (`tests/sessions.rs` and `tests/netproc_custom.rs` show how).

### Add a relay message on the client side
See "Add a relay message" in `crates/mvs-protocol/README.md`; the client half is in `link/relay.rs`.

### Change how Epic is set up
Epic needs the SDK's DLL and a credentials JSON, which this repository does not hold. The file's shape is
`{ productId, sandboxId, deploymentId, clientId, clientSecret }` (`backend/eos.rs`). The game looks for both beside the
exe, or at the paths `MVS_EOS_DLL` and `MVS_EOS_CREDENTIALS` name (`mvs-app` `online/glue.rs`, `eos_files`). With
neither, Epic is `NotSetUp` and online play over the relay and LAN still works. `MVS_EOS_FRESH_DEVICE` gives a run a
Device ID of its own, for a second player on one PC.

## How rollback is tested
- `tests/sessions.rs`: many peers, each its own World and session, over `SimNet` with latency, jitter, loss and cuts.
  `tests/common/mod.rs` has the checks: every peer's confirmed line equals a reference World stepped on the ruled
  streams, with the deepest rollback bounded. `big_match.rs` (six and eight slots), `watch.rs` (spectators) and
  `kept.rs` (the confirmed line's kept states) build on the same harness.
- `tests/rollback_fuzz.rs`: takes the sim's recorded matches, saves a World now and then, runs 1 to 12 predicted steps
  on other inputs, loads it back, and requires the same hashes and events as a World that never left.
- `tests/trace_session.rs`: a recorded match played through sessions; every confirmed frame must equal the sim's
  baseline frame.
- These need the developer's store (`cargo dev import`) and the recorded traces; without a store they print
  `no store ... nothing checked` and pass. By default they play a sample of matches, each its first 6000 ticks;
  `MVS_ROLLBACK_ALL=1` plays all of them whole.
- A desync in a real match: a menu match writes a report to `<data folder>/desyncs/` (`mvs-app`
  `online/desync_report.rs`: the set-up, the ruled inputs and both hashes). A dev run with `--relay` (`online/dev.rs`)
  writes `desync-slot<N>-<tick>.trace`, one confirmed frame: compare two peers' files with
  `cargo dev tool trace-diff <a> <b>`. `--online-desync-at <tick>` makes one side's hash wrong on purpose, to see the
  report. Running two real games on one PC is in `crates/mvs-relay-server/README.md`.

## Test switches
All are environment variables read by tests; none is needed to run the game.
- `MVS_NET_VECTORS`: the folder of golden vectors recorded by the earlier TypeScript version of the game ("the
  oracle"). Tests that read them (`codes_vectors`, `encode_input`, `lan_vectors`, `netproc_custom`, `netproc_queue`)
  pass with a note when there are none.
- `MVS_ROLLBACK_ALL`: see above. `MVS_NET_INLINE`: keep the Expert bot's thinking on the test's thread.
  `MVS_NET_THROTTLE=<k>`: slow each advance k times, as the game's `--throttle` does. `MVS_NET_REAL_PACE`: run the
  simulated clock at the real one.
- `MVS_TAPE_LATE`, `MVS_TAPE_DUMP=<world>.<service>`: print more when `netproc_*` replays a recorded tape
  (`tests/common/tape.rs`).
- `MVS_TEST_RELAY=127.0.0.1:<port>`: `relay_client.rs` runs against a relay you started. `MVS_RELAY_AT=host:port`:
  `relay_queue.rs` runs against a deployed relay.
- `MVS_TEST_MATCH_42_PORT=<port>` lets `path_referee.rs` run both `format_two_secondary` tests
  with a 0.5.0 relay you started on 127.0.0.1 as the match server. It checks protocol 42 and match format 2.
  Without the switch both servers run the current code on loopback.
- `MVS_EOS_DLL`, `MVS_EOS_CREDENTIALS`, `MVS_EOS_PAIR_ROLE`: the Epic tests (`eos_pair.rs`, `eos_path.rs`) contact
  Epic's servers and run only with the first two set. The guest's fresh Device ID replaces the Windows user's.

## Traps
- `service.rs` is large. The thread loop is at the end (`spawn`); the sign-ins are in `service/signin.rs`.
- The service and the host core are sans-IO: the caller passes `now` and runs `pump(now)` at `next_due()`. Do not read
  the wall clock inside them.
- A backend call never waits on the service thread: waiting work goes through `pending.rs`.
- Under rollback a tick's events are produced again. Anything a player sees or hears once must be keyed in `events.rs`.
- A guest in a relay-hosted lobby has no host core of its own: `relay_host.rs` links it to the core on the relay.

## Check your change
- `cargo dev check -p mvs-net --tests`
- For queue discovery, `netproc_queue::peer_discovery_ignores_mods_and_replays_both_catalogs`
  uses two memory peers and needs no SDK or store. The full catalog and mixed party cases in
  `relay_queue.rs` and the direct admission case in `direct_checks.rs` use loopback sockets.
- `cargo test --release -p mvs-net --test all -- sessions:: rollback_fuzz::` (needs the store) for rollback
  after a change to `session.rs`.
- A change to the sim that is meant to leave matches alone: `cargo dev trace` (see `crates/mvs-sim-trace/README.md`).
