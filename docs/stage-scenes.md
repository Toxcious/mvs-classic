# Stage scenes

[Make a stage](making-stages.md) · [Geometry](#geometry) · [Blender](#export-a-glb) · [Materials](#materials) · [Particles](#particles) · [Effects](#effects) · [Camera and weather](#camera-and-weather)

Add `scene = "scene.json"` above any table in `stage.toml`. A scene can be as small
as `{"version":1}`. Omit fields you don't need. The layout supplies collision,
starts, the playing camera and any scenery borrowed from the import. Changes to
the scene affect the presentation revision that players compare online. Start with
[Blank](making-stages.md#choose-a-starting-point) to supply all the scenery yourself.

## A moving light

Save this as `scene.json` in a copy of Landing. The two metal blocks move together.
A cyan light above them slowly fades and brightens.

```json
{
  "version": 1,
  "materials": {
    "trim": {
      "base": "/Game/Panda_Main/Maps/M008/Materials/M008_MetalTrim_A_01_M.M008_MetalTrim_A_01_M"
    }
  },
  "nodes": [
    {
      "id": "post",
      "half": [60, 60, 150],
      "material": "trim",
      "at": [-340, 950, 150],
      "track": [
        {"time": 0},
        {"time": 2, "offset": [0, 0, 80]},
        {"time": 4}
      ]
    },
    {
      "id": "cap",
      "parent": "post",
      "at": [0, 0, 165],
      "half": [80, 80, 15],
      "material": "trim"
    }
  ],
  "lights": [
    {"at": [-290, 950, 455], "color": [0.2, 1.8, 3.2], "radius": 460, "pulse": [4, 0.6]}
  ]
}
```

With the variables from [Make Landing](making-stages.md#make-landing), check the
folder and preview two seconds of movement.

```powershell
& $Game stage check $Map | Out-Host
& $Game stage preview $Map --view fly --tick 1 --out $Pictures | Out-Host
& $Game stage preview $Map --view fly --tick 120 --out $Pictures | Out-Host
```

## Geometry

Use centimetres and world coordinates `[X,Y,Z]`. X points toward the camera,
Y to the left of the match and Z up. A simulation point `[x,y]` lies at
`[0,-x,y]` on the stage. Use these coordinates for scene positions and half
extents. GLB files use the conventions below.

| Node field | Meaning |
| --- | --- |
| `id` | Unique name of 1–96 bytes |
| `half` or `mesh` | Exactly one. Use three positive half extents for a box, or a relative file path such as `models/arch.glb` |
| `parent` | An earlier node ID. Places this node in that node's coordinates |
| `at`, `pivot` | Place the local pivot at this location. Both default to zero |
| `scale`, `degrees` | Three factors from 0.001 to 100, followed by rotations around X, Y and Z in that order. Defaults are unit scale and no rotation |
| `animation` | Exact, case-sensitive clip name in a GLB, up to 256 bytes. The first clip plays by default |
| `track` | A loop of 2–128 keys. Start at `time` 0, increase by at least 0.001 seconds per key, end by 3600. The optional `offset` and `degrees` vectors add to the placement, interpolated linearly |
| `object` | Name in `logic.json`. Follow its displacement, turn and visible state. Put the placement at the object's starting centre. For a group, bind only its root |
| `phase` | Show only in this integer phase of stage logic. A hidden parent hides its children |
| `material` | Use one material on every batch of this placement. Omit to use the file's slots |

The renderer accepts up to 256 nodes. Across all placements, including repeated
instances, keep within 512 batches, 512,000 vertices and 1,536,000 indices.
A node or track by itself has no collision. Use an object bound to a layout
solid or platform when the moving surface must carry a fighter.

### Export a GLB

To place a prop in Blank, add this entry to the `nodes` array in `scene.json`.
Put a comma between entries. This places its origin 7 metres behind the fight.

```json
{"id": "banner", "mesh": "models/banner.glb", "at": [-700, 0, 0]}
```

1. In Blender, put the prop's pivot at the origin. Work in metres. Apply any
   mirrored scale before rigging. Keep scale positive. A metre becomes 100 cm
   and glTF's `[x,y,z]` becomes stage `[x,z,y]`.
2. Use a single UV set and a Principled BSDF material. Bake procedural art to
   PNGs. Use sRGB for base colour and emission, and non-colour data for normal,
   roughness and metallic maps. Use opaque surfaces or an alpha cutoff.
3. Export just the prop and any armature as **glTF 2.0** in **GLB** format to
   `models/banner.glb` inside your stage. Include normals and materials.
   Include UVs for textures and tangents for normal maps. Embed PNGs in the
   binary buffer. Leave out extra UV sets, vertex colours, shape keys and
   geometry compression.
4. Leave `material` off the scene node to see the file's materials. Use the
   [material rules](#materials) to change a finish. Check the stage and inspect
   a preview with the variables from [the guide](making-stages.md#choose-a-starting-point).

```powershell
$Report = & $Game stage check $Blank | ConvertFrom-Json
$Report.result.resources
& $Game stage preview $Blank --view fly --tick 30 --out $Pictures | Out-Host
& $Game stage preview $Blank --view fly --tick 75 --out $Pictures | Out-Host
```

Check `pbr_draws` for batches using your materials and `skinned_draws` for
batches using bones. `node_tracks` counts scene tracks separately. If the
check fails, read `$Report.result.error`.

The [reader](../crates/mvs-stage/src/scene/glb.rs) expects one embedded buffer,
indexed triangles and unit normals. Keep to 512 nodes, 256 meshes, 64 levels
and 4 MiB of JSON metadata per file. Use `TEXCOORD_0` for every map. Each GLB
can have up to 1,024 images and 4,096 textures. Use `OPAQUE` or `MASK` for
alpha. External images, JPEGs and alpha blending are unsupported. A file can
require `KHR_materials_unlit` and `KHR_materials_emissive_strength` only.

### Animate a prop

For simple motion add a scene `track` like [the moving light](#a-moving-light).
For a rig, export the animation with the GLB. Bake constraints to translation,
rotation and scale keys. Use `LINEAR`, `STEP` or `CUBICSPLINE` interpolation.
Move the skeleton root to move a skinned model. Limit weights to four joints
per vertex (`JOINTS_0` and `WEIGHTS_0`) and normalise them to a total of 1.
Skinned meshes require GLB or `pbr` materials.

Give each clip a unique name. Clips loop in stage time. For a seamless cycle,
match the start and end poses. Start at frame zero or enable **Set All glTF
Animation Starting at 0** in Blender to avoid holding the first pose. To play
`Sway`, use this entry in place of the previous one.

```json
{"id": "banner", "mesh": "models/banner.glb", "at": [-700, 0, 0], "animation": "Sway"}
```

Keep to 64 skins, 256 joints per skin and 256 clips per file. The selected
clip allows up to 262,144 output values including spline tangents. All rigs
and clips together have a 64 MiB decoded budget per scene.

### Indexed surfaces

A `.json` mesh is an array of batches in draw order, up to 12 MiB. A `.json.zst` mesh is
the same UTF-8 data with Zstandard compression, up to 16 MiB decoded per file
and 64 MiB across all indexed JSON assets. Use a
fresh Moonbridge copy for an editable example in `geometry.json`.

Each batch has a `material` string and five arrays. Per vertex, give three
local centimetre coordinates in `positions`, two coordinates in `uvs`, three
tangent components in `tangent_x` and three normal components plus the
binormal sign (1 or −1) in `tangent_z`. Use unit vectors for both the
tangent and the normal. The top left of an image is `[0,0]`.
Group zero-based `indices` into triangles, following the winding of the
example. Preserve the order and precision of untouched batches.

To find the main arch in an unmodified Moonbridge copy, inspect the metal,
gold and stone batches (zero-based indices 2, 3 and 4). The central spans
are at X from 295 to 380 and Z below −187. The upper gold edge includes
`[380,0,-257]`. A corner can have several vertices with different UVs or
normals. Move every copy of a corner together to keep joints closed. Check
the result from both ledges. The deck's collision stays in the layout.

## Materials

A node's `material` replaces every slot on that placement. Omit it to keep
separate finishes. A scene material with the same name as a GLB slot overrides
that slot. Otherwise the game reads the material in the file. In Blank, a
box with no material uses a plain native surface. On inherited stages an
unassigned box keeps the imported stone tile. Use up to 128
names across `materials` and `pbr` together. Keep each name unique, 1–128
bytes long, with no leading slash.

### Make a material

Use `pbr` for a surface with your own colours and images. This complete scene
uses just one file, `art/deck.png`. Remove `baseColorMap` to try it without
an image. The deck matches the floor in Blank, with its top at height zero.

```json
{
  "version": 1,
  "pbr": {
    "deck": {
      "baseColor": [0.7, 0.8, 1, 1],
      "baseColorMap": "art/deck.png",
      "metallic": 0.2,
      "roughness": 0.5,
      "uvScale": [4, 1]
    }
  },
  "nodes": [
    {"id": "floor", "half": [410, 2500, 1030], "at": [0, 0, -1030], "material": "deck"}
  ]
}
```

Factors multiply the maps in linear light. Each map in `pbr` defaults to full
strength. For example, `metallicMap` alone uses a metallic factor of 1, and
`metallicRoughnessMap` sets both factors to 1 unless you override them.
The table gives the defaults without maps. GLB materials use glTF defaults
of 1 for both metallic and roughness.

| Field | Default and use |
| --- | --- |
| `baseColor`, `baseColorMap` | White `[1,1,1,1]`. Use an sRGB image with linear alpha |
| `emission`, `emissionMap` | Black `[0,0,0]`. Use an sRGB image |
| `roughness`, `roughnessMap` | 0.6. Read the linear red channel |
| `metallic`, `metallicMap` | 0. Read the linear red channel |
| `metallicRoughnessMap` | Optional packed image instead of the two separate maps. Green is roughness and blue is metallic, both linear |
| `normalMap`, `normalScale` | Optional tangent-space normal map with +Y up, strength 1 |
| `uvScale` | `[1,1]`. Increase to tile an image |
| `alphaCutoff` | Opaque by default. Supply a threshold to cut holes using alpha |
| `doubleSided`, `unlit` | Both default to `false`. Enable to show both faces or ignore lighting |

Keep base colour, metallic, roughness and alpha cutoff between 0 and 1.
Emission can reach 64 per channel. In glTF use an emissive factor of 0–1
with strength up to 64. Use −16 to 16 for normal scale and −1024 to 1024
for each UV scale.

Use static PNGs of at most 4096 × 4096 pixels. Allow 33,554,432 pixels total
across the scene, including images embedded in GLBs. Include only art you can share.

### Use an imported material

Use an imported `/Game/…` path or a name in the scene's `materials` object.
A named material declares a `base` path and optionally overrides
`scalars` with numbers, `vectors` with four numbers each, and `textures` with
relative PNG paths. Use the exact parameter names on that material. The
imported base defines how it lights, masks, emits or blends.

```powershell
$Index = & $Game stage assets 'M008' | ConvertFrom-Json
$Index.result.materials.PSObject.Properties | Select-Object -First 10 Name,Value
```

Check against the stage's base before distributing. Some materials need a
particular lighting pass. The local index distinguishes support with volumetric
lighting and without lightmaps. A parameter must exist on the selected base
and a texture override must use a 2D slot. Allow up to 32 overrides per
material. Choose colour slots for these textures.
The renderer converts sRGB to linear light and uses linear alpha.

## Effects

Add up to 32 point `lights`. Each has an `at` position, a positive `radius`
in centimetres and linear RGB `color` multiplied by intensity. A `pulse`
pairs a period in seconds with the fraction to dim, from zero to one.

For a visible glow or glass pane use `shapes`. Each has `kind` (`glow` or
`glass`), a `center`, the half-axis vectors `u` and `v`, and RGBA `color`.
The engine draws up to 128 shapes behind nearer surfaces. Lights and shapes
can follow the displacement of an `object` or appear in a specific `phase`.

### Particles

This scene scatters sparks over the middle of the stage. They rise, shrink
and fade. Add the `particles` array to another scene to combine them with props.

```json
{
  "version": 1,
  "particles": [
    {
      "shape": "spark",
      "at": [-240, 0, 50],
      "spread": [20, 100, 5],
      "velocity": [0, 10, 120],
      "jitter": [10, 20, 20],
      "acceleration": [0, 0, -30],
      "rate": 12,
      "lifetime": 3,
      "size": [16, 2],
      "color": [1, 0.5, 0.2, 0.9],
      "endColor": [1, 0.2, 0, 0],
      "seed": 1
    }
  ]
}
```

Each emitter needs `shape`, `at`, `rate` (births per second), `lifetime` in seconds,
`size` (start and end diameters in cm) and `color` (linear RGBA). Use `glow`,
`spark` or `streak` for additive light and `smoke` for alpha blending. A streak
points along its velocity. By default the colour fades to transparent.

`spread` varies the starting position by up to the given distance in either
direction on each axis. `jitter` does the same for `velocity` in cm/s. Specify
`acceleration` in cm/s². Motion fields and the unsigned integer `seed` default to
zero. Change the seed for a different pattern. Use `object` and `phase` as for lights.

Allow up to 32 emitters. For each one, multiply `rate` (0.1–1024) by `lifetime`
(0.01–60) and round up. The sum must fit in 1,024 particles, even across
phases. Check `result.resources.max_particles` in `stage check`. This example uses 36.
Diameters range from 0 to 500 cm with at least one positive value. RGB ranges
from 0 to 16 and alpha from 0 to 1.

### A depth-dependent colour change

The following complete scene adds a cool haze behind the fighters. The first
two operations extract world X. The ramp is zero near the camera and one
beyond 9,000 cm into the background. The last four operations mix in up
to 35 percent blue. Change `-9000`, the blue RGB or the blend amount to
adjust the result.

```json
{
  "version": 1,
  "effects": {
    "graph": [
      {"op": "constant", "value": [1, 0, 0, 0]},
      {"op": "dot", "inputs": [1, 8]},
      {"op": "ramp", "inputs": [9], "value": [-1000, -9000, 0, 0]},
      {"op": "constant", "value": [0.35, 0.35, 0.35, 0.35]},
      {"op": "multiply", "inputs": [10, 11]},
      {"op": "constant", "value": [0.04, 0.14, 0.35, 1]},
      {"op": "lerp", "inputs": [0, 13, 12]}
    ]
  }
}
```

The renderer reads a graph of up to 24 operations in order. Each produces
four components. The first result is register 8, the next is 9 and so on.
Every input must refer to an earlier result or a built-in register. The
last RGB becomes the scene colour before weather and post-processing.
The pass leaves visible fighter pixels alone. The engine supplies all shader
code on both platforms.

| Register | Input |
| --- | --- |
| 0 | Scene colour and 1 |
| 1 | World position and 1 |
| 2 | Scene seconds in all components |
| 3 | Camera position and 0 |
| 4 | Surface normal and 0 |
| 5 | Screen UV, view depth in centimetres and 1 |
| 6 | Camera ray and 0 |
| 7 | Stage phase in all components |

| Operation | Inputs | Result |
| --- | --- | --- |
| `constant` | None | Four numbers from `value` |
| `object` | None | Set `object` to a logic object name. Gives world Y and Z offsets, turn in degrees and 1 while active. Returns four zeros while hidden |
| `signal` | None | Set `signal` to a logic signal number. Gives 1 this tick if the signal was emitted and 0 otherwise |
| `add`, `subtract`, `multiply` | A, B | Component-wise arithmetic |
| `dot` | A, B | Four-component dot product in all components |
| `lerp` | A, B, T | Blend A toward B by T clamped to 0–1 |
| `sine`, `absolute`, `saturate` | A | Sine in radians, absolute value or clamp to 0–1 |
| `ramp` | A | Smooth transition from `value[0]` to `value[1]`, which must differ |
| `noise` | A | Smooth noise from A's first two components |
| `image` | A | Sample `effects.image`, one PNG, using A's first two components as repeating UVs. Up to four samples |

### Sky, water and decorative layers

For an example, open the copy of Moonbridge and change
`effects.sky.twilight` to `[0.2,0.42,0.12]`. The sky uses linear RGB
`horizon`, `zenith`, `twilight` and `tint`, a `moon` with projected centre
and radius, and a world X `depth` plane.

Use `effects.falls` to place up to eight waterfalls. Each entry has a
lip position `at`, a positive `width` and `height`, and a numeric `seed`
to vary its timing. The projected horizontal coordinate is positive right.
Set `lanterns` to four world X planes, far to near, for drifting lamps.
The optional `mist` and `fireflies` switches add animated layers.

The `stone` and `valley` finishes use the original scene's architectural
proportions. Their lighting `strength` ranges from 0 to 4. The example
supplies `windows` (up to 32 centres, extents and grid counts) and
`occlusion` (192 rows of four packed unsigned words) for these finishes.
The `deck`, `facade` and `occlusionBounds` fields give minimum and maximum
world corners for each mask. The `door` has an origin and half width.
For `occlusion`, also supply `occlusionGrid` as the starting Y, negative Z
and cell width of its 128 × 48 field. Use the graph for other dimensions
or lighting designs.

## Camera and weather

`camera.live` sets the moving menu view with `origin` and `fov` in degrees.
`still` can set a separate card view. Add `drift` with three distances and
three periods in `seconds`. The optional `narrow` and `wide` adjustments
blend an `offset` and FOV change across an aspect ratio range. See the
example's camera settings for a complete set.

The optional `weather` profile defines `sky` (snow start distance, blend
length and overcast amount), `night` from zero to one, `paintedPast` (the
world X plane of a replaced sky), `lightning` depth and `hideDisc` to avoid
a second sun or moon. `precipitation` scales rain and snow from zero to one.
The player's selected weather still applies.
