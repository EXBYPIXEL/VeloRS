//! Requests and results of the generator's queries (`/place jigsaw`, `/locate biome`) and
//! the search orders they walk, moved out of `generator.rs` unchanged.
//!
//! Bedrock boundary (prepared, not yet wired): [`bedrock_query_name`] and
//! [`BiomeSearch::bedrock`] canonicalise/validate bare or `minecraft:`-prefixed
//! query names through the one identifier owner, keeping foreign namespaces
//! verbatim, never guessed vanilla — but neither has a production caller yet:
//! `generator.rs` does not re-export them and no `/locate biome` or
//! `/place jigsaw` command path builds these queries (integrator-owned wiring
//! owed). What is consumed today is internal: the generator pipeline's
//! `find_closest_biome`/`jigsaw_pieces` walk [`spiral_around`]/
//! [`out_from_origin`], and [`DecorateStats`] is returned by the FEATURES
//! decoration pass. Honest limit: that pipeline is not yet the Bedrock
//! production generator (wholesale flip owed), so this module is not
//! completely fully live yet.
use std::{collections::BTreeSet, sync::Arc};

/// A `JigsawPlacement.generateJigsaw` request (`/place jigsaw`).
pub struct JigsawQuery<'a> {
    pub pool: &'a str,
    pub target: &'a str,
    pub max_depth: i32,
    pub position: [i32; 3],
}
/// The assembled pieces of a jigsaw and the templates they place.
pub struct JigsawPieces {
    pub pieces: Vec<super::super::structure::jigsaw::PoolPiece>,
    pub resources: Arc<super::super::structure::StructureResources>,
}

/// A `findClosestBiome3d` query.
pub struct BiomeSearch<'a> {
    pub allowed: &'a dyn Fn(&str) -> bool,
    pub origin: [i32; 3],
    pub radius: i32,
    pub horizontal: i32,
    pub vertical: i32,
    /// `level.getMinY()` and `level.getMaxY()`.
    pub min_y: i32,
    pub max_y: i32,
}

/// `Mth.outFromOrigin(origin, lower, upper, step)`.
pub fn out_from_origin(origin: i32, lower: i32, upper: i32, step: i32) -> Vec<i32> {
    assert!(lower <= upper, "outFromOrigin requires ordered bounds");
    assert!(step > 0, "outFromOrigin requires a positive step");
    // Public generator callers may supply any positive i32 step. Intermediates can
    // exceed the coordinate range even though every emitted height stays within it.
    let (lower, upper, step) = (i64::from(lower), i64::from(upper), i64::from(step));
    let center = i64::from(origin).clamp(lower, upper);
    let mut out = Vec::new();
    let mut cursor = center;
    loop {
        let distance = (center - cursor).abs();
        if !(center - distance >= lower || center + distance <= upper) {
            return out;
        }
        out.push(cursor as i32);
        let negative = cursor <= center;
        let can_move_positive = center + distance + step <= upper;
        let mut next = center + distance + step;
        if !negative || !can_move_positive {
            let attempt = center - distance - if negative { step } else { 0 };
            if attempt >= lower {
                next = attempt;
            }
        }
        cursor = next;
    }
}

/// `BlockPos.spiralAround(ZERO, radius, EAST, SOUTH)` as (x, z) offsets.
pub fn spiral_around(radius: i32) -> impl Iterator<Item = [i32; 2]> {
    const DIRS: [[i32; 2]; 4] = [[1, 0], [0, 1], [-1, 0], [0, -1]];
    // i64 legs: a caller-supplied radius near i32::MAX must not overflow.
    let legs = 4 * i64::from(radius);
    let (mut leg, mut leg_size, mut leg_index) = (-1i64, 0i64, 0i64);
    let mut last = [0, 1];
    std::iter::from_fn(move || {
        let d = DIRS[((leg + 4) % 4) as usize];
        let cursor = [last[0] + d[0], last[1] + d[1]];
        last = cursor;
        if leg_index >= leg_size {
            if leg >= legs {
                return None;
            }
            leg += 1;
            leg_index = 0;
            leg_size = leg / 2 + 1;
        }
        leg_index += 1;
        Some(cursor)
    })
}

/// Counters from one FEATURES pass.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DecorateStats {
    /// Placed-feature roots executed (including those that placed nothing).
    pub placed: usize,
    /// Roots skipped because their algorithm or bindings are not implemented.
    pub unsupported: usize,
    /// Roots that started but failed on an unavailable world query or error.
    /// Their partial writes are kept, as each root reseeds its own random.
    pub failed: usize,
    /// Identifiers of skipped or failed roots, for diagnostics.
    pub skipped: BTreeSet<String>,
}

/// Canonicalise a Bedrock query name (biome, jigsaw pool/target): bare and
/// empty-namespace spellings resolve to `minecraft:…` through the one
/// identifier owner; a foreign namespace is kept as-is. `None` for a name
/// that is not a valid identifier at all (refused, never guessed).
// pub(crate) + allow: no production caller yet (see module header); the
// integrator re-exports/wires it with the command paths, then both go.
#[allow(dead_code)]
pub(crate) fn bedrock_query_name(name: &str) -> Option<String> {
    horizon_core::identifier::Identifier::try_parse(name).map(|id| id.to_string())
}

impl<'a> BiomeSearch<'a> {
    /// Bedrock `/locate biome` boundary: Horizon's `findClosestBiome3d`
    /// parameters with the degenerate cases refused up front instead of
    /// panicking/diverging inside the search — non-positive horizontal or
    /// vertical step (the caller divides by `horizontal`), negative radius,
    /// or an inverted build-height range.
    #[allow(dead_code)] // unwired, see module header
    pub(crate) fn bedrock(
        allowed: &'a dyn Fn(&str) -> bool,
        origin: [i32; 3],
        radius: i32,
        horizontal: i32,
        vertical: i32,
        min_y: i32,
        max_y: i32,
    ) -> Option<Self> {
        if radius < 0 || horizontal <= 0 || vertical <= 0 || min_y > max_y {
            return None;
        }
        Some(Self { allowed, origin, radius, horizontal, vertical, min_y, max_y })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bedrock_names_canonicalise_bare_and_keep_foreign() {
        assert_eq!(bedrock_query_name("plains").as_deref(), Some("minecraft:plains"));
        assert_eq!(bedrock_query_name(":plains").as_deref(), Some("minecraft:plains"));
        assert_eq!(
            bedrock_query_name("custom:plains").as_deref(),
            Some("custom:plains")
        );
        assert_eq!(bedrock_query_name("not a name!"), None);
    }

    #[test]
    fn bedrock_search_refuses_degenerate_parameters() {
        let allowed = |_: &str| true;
        // Bedrock overworld build height.
        assert!(BiomeSearch::bedrock(&allowed, [0, 64, 0], 6400, 32, 64, -64, 319).is_some());
        assert!(BiomeSearch::bedrock(&allowed, [0, 64, 0], -1, 32, 64, -64, 319).is_none());
        assert!(BiomeSearch::bedrock(&allowed, [0, 64, 0], 6400, 0, 64, -64, 319).is_none());
        assert!(BiomeSearch::bedrock(&allowed, [0, 64, 0], 6400, 32, 0, -64, 319).is_none());
        assert!(BiomeSearch::bedrock(&allowed, [0, 64, 0], 6400, 32, 64, 319, -64).is_none());
    }

    #[test]
    fn spiral_walks_outward_and_refuses_negative_radius() {
        assert_eq!(spiral_around(-1).count(), 0);
        let cells: Vec<_> = spiral_around(1).collect();
        assert_eq!(cells[0], [0, 0]);
        // Radius 1 covers the 3x3 square exactly once.
        let mut sorted = cells.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(sorted.len(), 9);
        assert_eq!(cells.len(), 9);
    }
}
