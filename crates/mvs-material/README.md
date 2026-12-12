# mvs-material

The material data the renderer draws with, as the importer resolved it from the build: the `material` kind (a
material's cooked shaders per vertex factory and pass, its uniform buffer layout, its parameters merged down the
instance chain, its textures and draw state), the `shader` kind (one cooked shader's DXBC container and resource
table), the preshader evaluator that fills a material's uniform buffer, the draw contexts, and the `menuscene` kind
(the menus' 3D scenes). `mvs-import` writes these entries; `mvs-render` and `mvs-ui` read them. No GPU code.

## Where to start reading
1. `src/lib.rs`: `read_entry` and `read_code`, the two ways into a store's pack.
2. `src/material.rs`: `Entry`, `Material`, `ShaderSet`, `ShaderRow`; `GlobalShaders`, the build's global shaders.
3. `src/shader.rs`: `ShaderCode`, `Dxbc`, `Sha1`: a code by its hash.
4. `src/preshader.rs`: the uniform expressions run as the exe runs them.
5. `src/draw.rs`: the draw contexts and `DrawRef`, a material in a context as the game's data names it.
6. `src/hash.rs`: `hashed_name`, how the cooked shader maps name their types.

On the renderer's side, `mvs-render` `src/material.rs` binds an entry: `MaterialInstance` and its `make_pass`.

## Traps
- An entry's layout is versioned: `MATERIAL_FORMAT_VERSION` (`src/material.rs`) and `menuscene::FORMAT_VERSION`.
  A change to what the importer writes raises the version, so a store imported before the change is refused with a
  message instead of read wrong; the developer imports again (`cargo dev import`).
- The preshader's numbers go through `mvs-math`, so its rows come out as the import's did.

## Check your change
`cargo dev check -p mvs-material --tests`. `tests/store.rs` decodes every material of the dev store and creates the
shaders it names on a WARP device (Windows); without a store it says so and passes.
