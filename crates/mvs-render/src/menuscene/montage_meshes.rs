//! The montage meshes a BP_CharacterPreview puts on its fighter's view, shared by the pre-match and main menu
//! previews and the podium's fighters: AnimNotify_SubMeshSpawn (NotifyBegin @921 BPI_AddMonatgeMesh -> the
//! preview's AddMontageMesh: the component attached to the socket @604, its animation played @4591; NotifyEnd
//! @1474-1520 the component destroyed) and AnimNotify_SubMeshAnimChange (NotifyBegin @1878 PlayAnimation on the
//! mesh).

use mvs_data::Props;
use mvs_view::PreviewView;

use crate::fx::warn_once;

/// A montage mesh on the view: its mesh, whether its animation loops, and seconds since the animation began.
#[derive(Debug)]
struct On {
    mesh: String,
    looped: bool,
    age: f64,
}

/// A preview actor's montage meshes (MontageMeshComps). Made with the fighter's view, let go with it.
#[derive(Debug, Default)]
pub struct MontageMeshes {
    on: Vec<On>,
}

/// The notify classes [`MontageMeshes::notify`] runs.
pub const MESH_NOTIFIES: [&str; 2] = ["AnimNotify_SubMeshSpawn", "AnimNotify_SubMeshAnimChange"];

impl MontageMeshes {
    /// A notify state's begin (`begin`) or end of one of [`MESH_NOTIFIES`] (`class`, `_C` dropped) on `view`, its
    /// properties `p` (its Mesh and Animation a name, or a package below Content/ as a scene entry's), the view
    /// facing `left`; `scene` names the caller in a warning.
    /// SubMeshSpawn's begin puts the mesh on, its animation from the start; its end takes it off. A mesh the
    /// character's entry has no actor row or clip of is skipped (`PreviewView::add_mesh`'s false), as the build would
    /// draw it but the store cannot. SubMeshAnimChange's begin plays its Animation on the mesh from the start; its end
    /// does nothing (Received_NotifyEnd @0 returns).
    // Deviation: one component per mesh: a second SubMeshSpawn of a mesh already on adds nothing (AddMontageMesh's
    // Array_Add @344 makes another component), so SubMeshAnimChange's MeshIndex (the nth component of the mesh,
    // @1742-1868) and NotifyEnd's first match (@1474) both find that one.
    // Unverified: the notifies' SkinMesdhOverride / SkinOverride maps (the mesh by the owner's AppliedSkin, @112-841)
    // are not read: no preview or podium montage is known to fill them (the characters' preview montages set neither).
    #[allow(clippy::too_many_arguments)]
    pub fn notify(
        &mut self,
        view: &mut PreviewView,
        store: &mvs_store::Store,
        class: &str,
        p: &Props,
        begin: bool,
        left: bool,
        scene: &str,
    ) {
        let Some(mesh) = p.get("Mesh").and_then(|v| v.as_str()).filter(|m| !m.is_empty()) else { return };
        let mesh = object_name(mesh);
        let looped = p.get("LoopAnimation").is_some_and(truthy);
        // (the view's readers take the names)
        let mut named = p.clone();
        for k in ["Mesh", "Animation"] {
            if let Some(v) = named.get_mut(k)
                && let Some(s) = v.as_str()
            {
                *v = mvs_data::Value::Str(object_name(s).to_owned());
            }
        }
        let p = &named;
        match (class, begin) {
            ("AnimNotify_SubMeshSpawn", true) => {
                if self.on.iter().any(|e| e.mesh == mesh) {
                    return;
                }
                match view.add_mesh(store, p, left) {
                    Ok(true) => self.on.push(On { mesh: mesh.to_owned(), looped, age: 0.0 }),
                    Ok(false) => {}
                    Err(e) => warn_once(format!("{scene}: montage mesh {mesh}: {e}")),
                }
            }
            ("AnimNotify_SubMeshSpawn", false) => {
                if let Some(at) = self.on.iter().position(|e| e.mesh == mesh) {
                    view.remove_mesh(mesh);
                    self.on.remove(at);
                }
            }
            ("AnimNotify_SubMeshAnimChange", true) => {
                if let Some(e) = self.on.iter_mut().find(|e| e.mesh == mesh) {
                    // Deviation: the animation is resolved as a montage's too where it is no clip (mesh_clip's
                    // fallback).
                    view.mesh_anim(mesh, p.get("Animation").and_then(|v| v.as_str()));
                    e.looped = looped;
                    e.age = 0.0;
                }
            }
            _ => {}
        }
    }

    /// The meshes' animations advance by `dt` seconds (before the frame's notifies).
    pub fn advance(&mut self, dt: f64) {
        for e in &mut self.on {
            e.age += dt;
        }
    }

    /// The meshes posed at their animations' ages (after the view's own pose of the frame).
    pub fn pose(&self, view: &mut PreviewView) {
        for e in &self.on {
            view.pose_mesh(&e.mesh, e.age, e.looped);
        }
    }

    /// The meshes on the view.
    #[cfg(test)]
    pub fn meshes(&self) -> Vec<&str> {
        self.on.iter().map(|e| e.mesh.as_str()).collect()
    }
}

/// A reference's object name (a package below Content/, or an object path): its last segment, before a '.'.
fn object_name(r: &str) -> &str {
    let last = r.rsplit('/').next().unwrap_or(r);
    last.split('.').next().unwrap_or(last)
}

/// JavaScript's truthiness of a property.
pub fn truthy(v: &mvs_data::Value) -> bool {
    use mvs_data::Value;
    match v {
        Value::Bool(b) => *b,
        Value::Str(s) => !s.is_empty(),
        v => v.as_f64().is_none_or(|x| x != 0.0 && !x.is_nan()),
    }
}
