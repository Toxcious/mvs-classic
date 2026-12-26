# Conditional slots and alternate motion

Both settings are optional in a [full simulation package](../fighter-format.md#full-simulation-packages).
Use `graph.slots` to choose between tracks in a montage. Use `motion.alternate`
to change the locomotion clips when a part of the fighter is hidden. You can
use either setting on its own.

## Blend two montage tracks

This excerpt from `graph` selects `Stride` while moving and `Rest` while still.
Give the montage one track in each slot to cover both cases. A slot without
a track passes through its source. Omit `layers.ground_air_blend` when using
`graph.slots`.

```json
{
  "hold_stages": [["Stride", "Rest"]],
  "slots": {
    "inputs": {"walking":"moving"},
    "nodes": [
      {"node":"Walk","slot":"Stride","always":false},
      {"node":"Stand","slot":"Rest","always":false}
    ],
    "graph": {
      "root": 0,
      "nodes": [
        {"k":"bool","node":"Choose","in":"walking","value":false,"blend":[0.1,0.1],"poses":[1,2]},
        {"k":"slot","node":"Walk","slot":"Stride","src":3},
        {"k":"slot","node":"Stand","slot":"Rest","src":3},
        {"k":"src","node":"Base","kind":"AnimNode_LinkedAnimLayer"}
      ]
    },
    "layer": {
      "Movement":            {"reinit":true, "skipFirst":true, "entry":"Ground"},
      "MovementAndHitReact": {"reinit":true, "skipFirst":false,"entry":"Movement"},
      "Ground":              {"reinit":true, "skipFirst":true, "entry":"ProxyEntryState"},
      "IdleSubState":        {"reinit":true, "skipFirst":true, "entry":"CrouchCheck"},
      "RunSubState":         {"reinit":true, "skipFirst":true, "entry":"CrouchCheck"},
      "Wall":                {"reinit":true, "skipFirst":true, "entry":"Wall Enter"},
      "AirState":            {"reinit":false,"skipFirst":true, "entry":"Fall"},
      "HitBackIntro":        {"reinit":true, "skipFirst":true, "entry":"HitIntro"},
      "HitForwardIntro":     {"reinit":true, "skipFirst":true, "entry":"HitIntro"}
    }
  }
}
```

Keep all nine `layer` entries. Only `AirState.reinit` and
`MovementAndHitReact.skipFirst` can change. List each slot node once in
`slots.nodes` and cover every slot that supplies a pose. Set `always` to keep updating
its source even at full weight. In `hold_stages`, list each minimal group
of slots that can together stop all paths to locomotion. A slot with
`always` set cannot block a path. Additive tracks never hold a source.

Use zero-based indices into `slots.graph.nodes`. Give each node a unique
name. A `bool` selects the first pose for a nonzero input and the second
for zero. The two blend times are in seconds, from 0 to 60. For a continuous
blend, replace the first node with this `two` node and replace `slots.inputs`
with `{"lift":"axis_y"}`.
The weight of pose `b` is the input clamped to 0 through 1.

```json
{"k":"two","node":"Choose","in":"lift","type":"Float","alpha":0,"a":1,"b":2}
```

Bind each `in` name once in `slots.inputs`. Omit `in` to use the node's
`value` or `alpha` directly. All [selectors](../../crates/mvs-sim/src/package/full/slot_inputs.rs)
are strings.

| Selector | Value |
|---|---|
| `moving` | 1 for nonzero horizontal velocity, otherwise 0 |
| `falling` | 1 in falling mode, including ascent. Flight and knockback give 0 |
| `axis_x`, `axis_y` | Current horizontal or vertical control input |
| `mirror_x`, `mirror_y` | The corresponding input with its sign reversed |
| `visible:pack` | 1 when the declared submesh `pack` is visible, otherwise 0 |
| `word:0` | Signed integer from the attached script's first word. Use a declared index from 0 to 1023 |
| `true`, `false` | Constant 1 or 0 |

The [compiler](../../crates/mvs-sim/src/package/full/graph/slots.rs) accepts
up to 128 nodes, 32 levels and 1024 visits including repeated branches.
Every node must be reachable and cycles are errors. Cached poses, independent
sequence players and custom state machines are unsupported. The slot walk
takes only the base of additive and per-bone layers. A montage with
non-additive pose tracks needs at least one of them on the base path.

## Run a timeline over locomotion

For a track that plays sounds or other notifies while locomotion continues,
add `"passthrough":["Footstep"]` inside `graph.slots` and name the montage
track `Footstep`. Its sequence notifies run without a slot weight test.
The track contributes no pose and cannot freeze locomotion. A montage
can mix these tracks with regular pose tracks. List each such slot once,
up to 128 names, and use each in a montage. Leave these names out of the
slot nodes and hold stages.

## Mask two tracks over the base

To pose collision shapes on selected bones, add a top-level setting in
`simulation.json`. This setting affects the simulation only.

```json
{"overlay":{"node":"Grip","mask":"hands"}}
```

Use an `other` node of kind `AnimNode_LayeredBoneBlend` at the root of
the slot tree. Set its `poses` to the base index followed by the index of
a `bool` node named `Grip` with a variable input. Give it two unshared slot
nodes with distinct slots and the same base index as their `src`. The two
tracks blend on the `bool` node's times. The result replaces the local
transforms of the bones in `geometry.skel.masks.hands`.

Any montage using either slot needs both non-additive tracks. Include
local samples in `geometry.skel.clips` for every non-additive clip in that
montage. If a branch can reach locomotion, include those clips from both
sets too. Only the hidden set's `altEnter` and `altLoop` may lack local
samples. List those missing clip names in `overlay.fallback_idle` to use
ordinary shape tracks whenever one of them enters the mix.

## Switch locomotion when a part is hidden

Declare a lowercase tag such as `pack` in `motion.sub_meshes`. Keep the main
`anim` and `timing` entries. Add `anim_sets.light` and `timings.light` in
the same formats, each with a complete set of values. Add these two
settings to `motion`.

```json
{
  "alternate": {"visible_tag":"pack","hidden_set":"light"},
  "blend": {
    "onTrue":"base","onFalse":"light",
    "blendTime":{"base":0.1,"light":0.1},
    "blendType":"Linear","resetChildOnActivation":false
  }
}
```

The [motion player](../../crates/mvs-sim/src/package/full/motion.rs) checks
visibility before advancing montages. A `visible:pack` selector sees the
same sample. A notify that hides the pack changes the choice on the next
update. Only one hidden set is supported. Keep `nav_sets` empty. Without
`alternate`, omit `anim_sets`, `timings` and `blend`.
