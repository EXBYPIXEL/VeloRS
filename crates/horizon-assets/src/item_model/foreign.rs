//! Properties of other namespaces (a mod's, NeoForge's) that no mod registered decode to the
//! closest vanilla behaviour. A node type no mod registered fails to decode instead
//! (`ItemModelNode::decode`).
use super::{ItemModelNode, Result, ident, identifier};
use crate::{json::error as err, math::Mat4};
use serde_json::{Map, Value};

pub fn is_foreign(id: &str) -> bool {
    // Judge the parsed identifier, not the spelling: a missing or empty
    // namespace defaults to `minecraft` (`stone` and `:stone` are both
    // `minecraft:stone`), so a prefix test would call vanilla's own ids
    // foreign. Text that is not an identifier at all is not vanilla's.
    identifier(id).map_or(true, |parsed| !parsed.starts_with("minecraft:"))
}

/// A composite carries the transformation a collapsed node had.
pub fn wrap(node: ItemModelNode, transformation: Option<Mat4>) -> ItemModelNode {
    match transformation {
        None => node,
        Some(_) => ItemModelNode::Composite {
            models: vec![node],
            transformation,
        },
    }
}

pub fn property_is_foreign(m: &Map<String, Value>) -> Result<bool> {
    let property = m
        .get("property")
        .ok_or_else(|| err("missing property"))
        .and_then(ident)?;
    Ok(is_foreign(&property))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_defaulted_namespace_is_vanillas_not_foreign() {
        // `Identifier.parse` defaults a missing or empty namespace to
        // `minecraft`, so these spellings name vanilla ids.
        assert!(!is_foreign("stone"));
        assert!(!is_foreign(":stone"));
        assert!(!is_foreign("minecraft:stone"));
        assert!(is_foreign("mod:stone"));
        assert!(is_foreign("minecraft_evil:stone"));
        // Not an identifier (a trailing `:` is refused): not vanilla's.
        assert!(is_foreign("minecraft:"));
    }
}
