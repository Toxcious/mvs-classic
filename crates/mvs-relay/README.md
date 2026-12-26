# mvs-relay

The relay as a library: the server that holds players' lobbies, searches, invites and presence, carries the packets
between two players, runs host cores for its queue and for custom lobbies made with `host`, and referees those cores'
matches. The program anyone runs is `mvs-relay-server` (it adds a config file, a key file and a log). The game also
uses this crate: a LAN or direct host is an in-process relay core with a listener (`mvs-net` `lan/direct.rs`).
For who talks to whom, read `crates/mvs-protocol/README.md` first.

It splits in two: `core.rs` holds the rules, synchronous and on one owner; `server.rs` holds the sockets around it, on
a current-thread tokio runtime. A bug in a rule is a `core.rs` test; a bug in framing or the handshake is a
`server.rs` test.

## Where to start reading
1. `core.rs`: `Core` (the rules), `CorePlayer` (what the server hands each connection), `Session`, `Taken`. Its
   module doc lists what it holds.
2. `hosted.rs`: the host cores the relay runs (`HostedOptions`): one queue core and one per hosted lobby. A player
   links to a core as to a peer, on channel 0, by the `p2p_frame` rules; the core's referee runs in `core.rs`.
   `core/tickets.rs`: the matches it referees for another server's core, by ticket.
3. `server.rs`: `Options`, `start_relay`, `Relay` (`id`, `port`, `close`), the handshake (hello, challenge, prove,
   welcome), keepalive, per-connection limits, peer handles, UDP.
4. `limits.rs`: `RelayLimits` and `DEFAULT_LIMITS` (every count and rate a player can push on has a bound) and
   `TokenBucket`.

## How it flows
1. `start_relay(Options)` binds TCP and UDP on one port and loads the relay's key (its id is `r` plus a hash of the
   public key; players pin releases to it).
2. A connection sends `hello`; the server checks `RELAY_WIRE_VERSION`, answers `challenge` with its signature, takes
   the client's `prove`, answers `welcome`. From then on frames are sealed (`mvs-protocol` `relay_seal.rs`).
3. A signed-in connection becomes a player of the `Core`. Control messages (`relay_wire::ClientMessage`) are JSON
   frames; the core answers with `ServerMessage`s, a request's answer carrying the request's id.
4. A player links to another by sending a packet to a peer handle. Channel 0 packets go on TCP; channel 1 goes by UDP
   once the client's probe has told the relay its address, else on TCP.
5. A packet to a host core's id goes to `hosted.rs`, which feeds the core and carries out what the core's links and
   referee did, after the call returns.

## How to ...
- **Add a relay message:** `crates/mvs-protocol/README.md`, "Add a relay message". The relay's half is a branch in
  `Core` (rules) or in `server.rs` (handshake and framing). Tests: `tests/core.rs` (a rule, with players in process
  and a clock the test moves), `tests/wire.rs` (over sockets on 127.0.0.1, with the client in `tests/client/`).
- **Add a limit:** a field in `RelayLimits`, in `DEFAULT_LIMITS` and in `RelayLimits::fields_mut` (`limits.rs`; the
  array's length changes), and the check where the count or rate grows. `fields_mut` is also what makes it a key of
  `mvs-relay.json`. `docs/relay.md` lists what an operator can set.
- **Change what a hosted lobby does:** that is `mvs-host`, not here. This crate only carries its messages.

## Traps
- A host core is never called from inside one of its own calls. What its links and referee do during a call is
  queued in an `Outbox` and carried out in order after the call returns. A panic in a core's call ends that core
  alone, not the relay.
- The core is sans-IO: the clock is passed in. Keep the wall clock out of `core.rs`.
- A player passing a limit gets `refuse { why }`, and the core has already let it go.
- Everything on the server runs on one thread. A call that blocks stalls every player.

## Check your change
- `cargo dev check -p mvs-relay --tests`
- `tests/core.rs`, `tests/wire.rs` and `tests/hosted.rs` need nothing outside the repository.
- `tests/hosted_tape.rs` replays a tape recorded by the earlier TypeScript version of the game ("the oracle") against
  hosted cores; with no tape (see `MVS_NET_VECTORS` in `crates/mvs-protocol/README.md`) it passes with a note.
- `tests/cross.rs` is ignored unless `MVS_RELAY_PORT` and `MVS_RELAY_ID` name a running relay of that earlier version.
- Whole-system check: run a relay and two games on one PC, as in `crates/mvs-relay-server/README.md`.
