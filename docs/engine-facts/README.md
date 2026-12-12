# Engine facts: UE 4.26 and the game's native code, as read in the beta's exe

What has been decoded of the stock Unreal Engine 4.26 runtime and of the game's own native code, so that a rule is
looked up here before it is derived again. One file a section, each a table of facts.

## How to read a row

- The binary is the depot build's shipping exe. **Addresses are Ghidra addresses with image base 0x140000000.** A
  `FUN_xxxxxxxx` name is Ghidra's auto name for the function at that address. `+0xNNN` after "vtable" is a byte
  offset into the vtable; `+0xNNN` after an object name is a struct offset. A `q###` name is a Ghidra output file
  of the project's own, which this repo does not hold.
- **A row's Status says how far to trust it.** Strongest first:
  - `exe <address>`: read in the exe with Ghidra (the address is the function or the vtable that was read).
  - `memory <capture>`: confirmed by reading the running game's memory or a trace of it.
  - `bytecode`: decoded from Blueprint bytecode (not a native fact; kept where it fixes how the engine is driven).
  - `data`: read from cooked data or ini (DefaultEngine.ini, DataTables, cooked shader maps and buffers).
  - `4.26 source, FLAG`: taken from memory of the UE 4.26 source and **not checked in the exe**.
  - `capture`: video (or screenshot) evidence only.
- When two rows disagree the later decode wins and the row says so ("corrected").
- A file name ending in `.ts` is a file of the TypeScript game the Rust one was ported from, which is not published
  (docs/development.md "Words used here"); the Rust file of the same name holds the port.
- A path under `audit/`, `extract/`, `tools/re`, `tools/capture` or `tools/data` names a capture, a dump or a script
  of the project's private tree. `extract/pseudo/...` is the pseudo-code render of a Blueprint, which
  `tools/analysis/README.md` makes from your own copy of the beta.
- Add a row when you decode a new engine or native rule, and move a row's Status up when you verify it.

## The sections

- [Tick order and tick groups](01-tick-order-and-tick-groups.md)
- [CharacterMovement (phys modes, CalcVelocity, impulses and NetImpulse, landing sweeps, terminal velocity, air control)](02-charactermovement.md)
- [Latent actions, timers, world clock and hitpause dilation](03-latent-actions-timers-world-clock.md)
- [Montages and notify dispatch (including the engine particle notifies)](04-montages-and-notify-dispatch.md)
- [Particle player (Cascade: component manager, emitter core, modules, mesh and ribbon emitters, draw order)](05-particle-player.md)
- [Collision, overlaps and hitboxes](06-collision-overlaps-and-hitboxes.md)
- [Actors, controllers and AI runtime (BehaviorTree component, Blueprint VM, possession, Lab reset)](07-actors-controllers-and-ai-runtime.md)
- [Slate, HUD and widgets](08-slate-hud-and-widgets.md)
- [Audio (Wwise runtime as reproduced in the browser)](09-audio.md)
- [Rendering misc (post process, stage lighting, camera)](10-rendering-misc.md)
- [Input and preferences](11-input-and-preferences.md)
- [Paks](12-paks.md)
- [Assets: animation decode, GPU skinning, LOD, texture quality](13-assets-animation-decode-gpu-skinning.md)
- [Math routines (float32, the CRT, FMath; phase 5)](14-math-routines.md)
- [Decode ahead](15-decode-ahead.md)
