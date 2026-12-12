# mvs-anim

Animation as the match needs it: the montage player (an attack's timing, sections and notifies), the skeleton poses
the collision shapes ride, and the clip decoder that samples the store's animations. The sim (`mvs-sim`) runs the
montage player and the skeleton poses every tick; the view (`mvs-view`) and the importer use the clip sampler and the
blend space shapes. It reads montage records from `mvs-data` and computes with `mvs-math`.

## Where to start reading

1. `montage.rs`: `MontageState` (one montage instance's state, kept by its owner), `MontagePlayer` (the state and
   the data's `mvs_data::fighter::Montage` paired for one call), `MontagePlayer::advance`, and the `NotifySink` trait
   the owner implements to receive the notifies' begin, end and instant calls. The header names the engine functions
   it follows.
2. `skel_pose.rs`: `Skel`, `SkelPose`, `sample_clip` and the blend kernels (additive, layered, modify bone) the
   characters' animation graphs put together, then the shapes placed on the pose.
3. `clip.rs`, `curve.rs`, `format.rs`: one compressed clip of the store's `animation` kind, decoded and sampled as
   `UAnimSequence::GetBonePose` does.
4. `pose.rs`, `blend_space.rs`: the plain shapes the view reads.

In the sim, `fighter/anim/` drives this crate: `montages.rs` plays a fighter's montage slots and `notify_sink.rs`
is its `NotifySink`.

## Traps

- **Float32 inside, f64 at the edge.** A time or weight comes in as `impl Into<f64>` and a result is an `f64`, but
  the montage player and the skeleton compute in float32 as the build does. `clip` and
  `montage::alpha_to_blend_option` are the view's and stay in double.
- **The state is the owner's.** Nothing here keeps a copy of a montage record; `MontageState` is plain data so a
  rollback save copies it with the fighter.
- **`!(a > b)` and written-out clamps** are kept on purpose (a NaN takes the build's branch); `lib.rs` turns off the
  Clippy lints that would rewrite them. The crate's `clippy.toml` must stay equal to `mvs-sim`'s
  (`mvs-sim/tests/state.rs`).

## Check your change

```
cargo dev check -p mvs-anim --tests
cargo dev trace --all        # the montage player and poses are checked through the sim's traces
```
