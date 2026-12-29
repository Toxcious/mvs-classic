//! Share the bounded GLB accessors with stage props, using the fighter material extension.
pub(super) use mvs_stage::scene::glb::input::{Animation, Data, Node, TextureIndex};
pub(super) type Input<'a> = mvs_stage::scene::glb::input::Input<'a, super::material::Controls>;
pub(super) type Material = mvs_stage::scene::glb::input::Material<super::material::Controls>;
