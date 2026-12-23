//! Model loaders native mods register (NeoForge's `ModelEvent.RegisterLoaders`): a model whose
//! `loader` names one keeps its JSON object, and the geometry its mod answers is baked with the
//! model's elements. The answer comes through [`LoaderGeometry`], which the client supplies, so
//! this crate never reaches the mod API.
use crate::model::Direction;
use serde_json::Value;
use std::{collections::BTreeSet, sync::RwLock};

#[cfg(test)]
#[path = "model_loaders_tests.rs"]
mod tests;

static TYPES: RwLock<BTreeSet<String>> = RwLock::new(BTreeSet::new());

/// Loader ids decoding answers itself before consulting the registry (see
/// `crate::model::Loader`): a mod registering one would be told it was kept yet never be
/// asked for geometry, so they are refused like any other unusable id.
const RESERVED: [&str; 4] = [
    "neoforge:composite",
    "neoforge:empty",
    "forge:empty",
    "neoforge:obj",
];

/// Keeps the loader ids native mods registered, before resources load: an id that is not
/// `<namespace>:<path>` in a namespace other than vanilla's, one decoding reserves for a
/// built-in loader, or one registered already, is logged and left out. Returns the ids kept,
/// in registration order.
pub fn register(ids: Vec<String>) -> Vec<String> {
    let ids = ids
        .into_iter()
        .filter(|id| {
            let reserved = RESERVED.contains(&id.as_str());
            if reserved {
                log::warn!("model loader {id} is a built-in loader and cannot be registered");
            }
            !reserved
        })
        .collect();
    crate::item_model::keep_mod_ids(&TYPES, "model loader", ids)
}

/// Whether a native mod registered `id` as a model loader.
pub fn is_registered(id: &str) -> bool {
    !RESERVED.contains(&id)
        && TYPES.read().unwrap_or_else(|e| e.into_inner()).contains(id)
}

/// One quad a registered loader adds, checked by the client before it gets here.
#[derive(Clone, Debug, PartialEq)]
pub struct LoaderQuad {
    /// Corners in block units, as an obj model's are.
    pub positions: [[f32; 3]; 4],
    /// Each corner's texture coordinates, 0 to 1 across the sprite.
    pub uvs: [[f32; 2]; 4],
    /// A key of the model's `textures`, without `#`.
    pub texture: String,
    /// The face whose solid neighbour hides it; `None` never culls.
    pub cull: Option<Direction>,
    pub tint_index: i32,
    pub shade: bool,
}

/// The quads a registered loader answers for a model, asked once per model each time a library
/// resolves it. `model` names the model for the log.
pub trait LoaderGeometry: Send + Sync {
    fn quads(&self, loader: &str, model: &str, config: &Value) -> Vec<LoaderQuad>;
}

#[cfg(test)]
mod reserved_tests {
    use super::*;

    #[test]
    fn built_in_loader_ids_are_not_kept_as_mod_loaders() {
        // Decoding matches these before the registry, so keeping one would promise a mod
        // geometry calls that can never happen; other ids in the same call still register.
        let kept = register(
            RESERVED
                .iter()
                .map(|id| (*id).to_owned())
                .chain(["asmtest:reserved_neighbour".to_owned()])
                .collect(),
        );
        assert_eq!(kept, ["asmtest:reserved_neighbour"]);
        for id in RESERVED {
            assert!(!is_registered(id), "{id} must not read as registered");
        }
        assert!(is_registered("asmtest:reserved_neighbour"));
    }
}
