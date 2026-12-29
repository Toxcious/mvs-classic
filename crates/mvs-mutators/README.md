# mvs-mutators

The Chaos Wheel's mutators, the port's own list (`ALL`): each one's key, its tier (`Mild`, `Wild`, `Chaos`, shown
by its colour) and whether only the wheel may play it. A key is the build's `MutatorData_Map` key for one of the
beta's mutators, or `Chaos_<Name>` for one of the port's own. The sim runs them (`mvs_sim::world::wheel`), the
lobby rules and the host carry a pool of them, the HUD and the menus name and colour them. `ChaosRate` is how many
Chaos-tier mutators a round of the wheel holds.

The mutator list is in `src/lib.rs`. `src/physics.rs` holds the optional room rules. A host edits one
fighter setting with `Physics::scoped` and `with_scope`. Each field inherits from Everyone, then its
team, then its player. The match reads `resolved` with zero-based team and player numbers. The table
in `physics!` also defines the packed overrides on the wire. Keep its order and bump the protocol
when changing that format.

## Add a mutator

1. Append it to the end of `ALL`. Never insert or reorder: a lobby's left-out set (`WheelOptions::off` in
   `mvs-protocol/src/lobby_rules.rs`) is a bit per place in `ALL`, sent between players.
2. Make it act, in `mvs-sim`: a beta mutator is a buff class (`combat/mutator_buffs.rs`); a rule of the port's own
   is a `Rule` in `world/own_rules.rs` (the variant, `Rule::ALL`, `Rule::key`) checked where it counts; an event at
   a window's start is in `world/wheel_events.rs`.
3. Name it: `wheel_name` in `mvs-ui/src/menu/custom_text.rs`.
4. To offer it on a custom game's Mutators row too: append it to `LOBBY_MUTATORS` in
   `mvs-protocol/src/lobby_rules.rs` (raise `MUTATOR_CHOICES`; the set is a `u32` of bits) and its words to
   `MUTATORS` in `custom_text.rs`, in the same order.
5. A list that changed is a protocol change: raise `PROTOCOL` in `mvs-protocol/src/version.rs` and add its line to
   the list in the comment above it.

## Check your change

```
cargo dev check -p mvs-mutators --tests
cargo dev check -p mvs-sim-trace --tests    # the wheel's own tests
```
