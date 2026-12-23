//! `EntityGetter.getEntityCollisions`: collision shape selection over an
//! ordered entity snapshot, copied from Horizon and harmonized to Bedrock.
//! Java's entity objects become [`EntityIdentity`] plus the snapshot fields
//! the selection reads (bounds, spectator); the entity-specific
//! `canCollideWith` / `canBeCollidedWith` policies stay with the provider
//! that owns the entities.
//!
//! Wiring, honestly: the full selection (`entity_collision_shapes` and its
//! candidate/world/error types) has no production caller yet — only this
//! module's tests — so it is crate-private until a provider implements it.
//! The one exported entry point is [`preselected_entity_collision_shapes`],
//! called by horizon-client-lib's `EntityCollisions::entity_collisions`;
//! that path is currently reached only through
//! `SceneCollisions::resolve_in_border_with` (no caller outside
//! horizon-client-lib) and horizon-gameplay's `#[cfg(test)]` TNT tick, so
//! no live server movement is proven to consume these shapes yet.
use crate::entity_obstruction::EntityIdentity;
use horizon_core::geometry::{Aabb, COLLISION_EPSILON, ShapeError, Vec3, VoxelShape};
use std::collections::HashSet;
#[cfg(test)]
use std::convert::Infallible;
use std::hash::{BuildHasherDefault, Hasher};

/// Hasher for the dedup set below, whose keys are raw entity identities:
/// server-assigned integers (typically sequential), not untrusted input,
/// so the default SipHash buys no protection here and its per-key cost
/// is paid for every candidate of every large query. One rotate/xor/
/// multiply (the FxHash step) spreads sequential identities across
/// buckets; it is a bijection on a single `u64` write, so distinct
/// identities never collide in the full hash, only in bucket choice.
#[derive(Default)]
struct IdentityHasher(u64);
impl Hasher for IdentityHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.write_u64(u64::from(byte));
        }
    }
    fn write_u64(&mut self, value: u64) {
        self.0 = (self.0.rotate_left(5) ^ value).wrapping_mul(0x51_7c_c1_b7_27_22_0a_95);
    }
}
type SeenSet = HashSet<u64, BuildHasherDefault<IdentityHasher>>;

#[derive(Clone, Copy, Debug)]
pub(crate) struct CollisionCandidate {
    pub(crate) identity: EntityIdentity,
    pub(crate) bounds: Aabb,
    pub(crate) spectator: bool,
}
pub(crate) trait EntityCollisionWorld {
    type Error;
    /// Query the inflated bounds, preserving native entity iteration order.
    /// The implementation may return a broad-phase superset, including the
    /// same entity repeated (e.g. one spanning broad-phase sections); the
    /// first occurrence wins below. Snapshot entities must remain available
    /// for the following collision-policy callbacks.
    fn collision_candidates(
        &mut self,
        source: Option<EntityIdentity>,
        bounds: Aabb,
    ) -> Result<Vec<CollisionCandidate>, Self::Error>;
    /// Invoke source.canCollideWith(candidate). Vanilla's
    /// `getEntityCollisions` guard is `source == null ||
    /// source.canCollideWith(candidate)`, so this runs only when a source
    /// exists; a source-less query selects every non-spectator candidate
    /// that intersects, with no policy call. Entity-specific policies and
    /// vehicle relationships belong to the provider, and run only after filters.
    fn can_collide(
        &mut self,
        source: EntityIdentity,
        candidate: EntityIdentity,
    ) -> Result<bool, Self::Error>;
}
#[derive(Debug)]
pub(crate) enum EntityCollisionError<E> {
    World(E),
    Shape(ShapeError),
}
impl<E: std::fmt::Display> std::fmt::Display for EntityCollisionError<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::World(e) => e.fmt(f),
            Self::Shape(e) => e.fmt(f),
        }
    }
}
impl<E: std::error::Error + 'static> std::error::Error for EntityCollisionError<E> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::World(e) => Some(e),
            Self::Shape(e) => Some(e),
        }
    }
}

/// The `getEntityCollisions` query geometry: a box whose average size is
/// under 1e-7 collides with nothing (`None`); otherwise the query is the
/// box inflated by 1e-7 on every side. A NaN average size (NaN bounds)
/// also collides with nothing: every `intersects` against a NaN query is
/// false in vanilla too, so the empty result is the same, but the NaN
/// box must not reach the provider as a query it may reject or mishandle.
fn inflated_query(bounds: Aabb) -> Option<Aabb> {
    if !(bounds.average_size() >= COLLISION_EPSILON) {
        return None;
    }
    Some(bounds.inflate(Vec3::new(
        COLLISION_EPSILON,
        COLLISION_EPSILON,
        COLLISION_EPSILON,
    )))
}

/// `EntityGetter.getEntityCollisions(source, bounds)`: every candidate in
/// iteration order that is not the source, intersects the inflated query
/// and is not a spectator contributes
/// `Shapes.create(candidate.getBoundingBox())`, provided the source's
/// `canCollideWith` policy passes — or unconditionally when there is no
/// source, matching vanilla's `source == null ||` short-circuit.
pub(crate) fn entity_collision_shapes<W: EntityCollisionWorld>(
    world: &mut W,
    source: Option<EntityIdentity>,
    bounds: Aabb,
) -> Result<Vec<VoxelShape>, EntityCollisionError<W::Error>> {
    let Some(query) = inflated_query(bounds) else {
        return Ok(Vec::new());
    };
    let candidates = world
        .collision_candidates(source, query)
        .map_err(EntityCollisionError::World)?;
    // Shapes are built in place during selection: no intermediate
    // `Vec<Aabb>` allocation or second pass over the selected bounds.
    // Capacity is capped at the inline dedup size below — the common
    // query selects a handful, and a broad-phase superset repeating
    // many entities must not presize for every repeat; growth past the
    // cap stays amortized.
    const SEEN_INLINE: usize = 16;
    let mut selected: Vec<VoxelShape> = Vec::with_capacity(candidates.len().min(SEEN_INLINE));
    // Java's entity storage yields each entity once, so a repeated
    // candidate identity contributes no second shape and does not re-run
    // the policy callback; its first occurrence is canonical even if a
    // repeat disagrees on bounds or spectator. Membership starts as a
    // stack array scanned linearly — the common query sees a handful of
    // candidates, and a hash set allocated on every such query — and
    // promotes to a hash set keyed by the raw identity once
    // unique candidates outgrow it, since a broad-phase superset can
    // repeat many entities and a purely linear scan made selection
    // quadratic in the candidate count. Promotion happens only for the
    // (SEEN_INLINE + 1)th *unique* identity: repeats of the inline set
    // are answered by the scan, so a superset repeating at most
    // SEEN_INLINE entities never allocates the set at all. The set is
    // sized by the unique identities seen so far, never by
    // `candidates.len()`: a superset repeating one entity per
    // broad-phase section must not allocate a table for every repeat.
    let mut seen_inline = [0u64; SEEN_INLINE];
    let mut seen_inline_len = 0usize;
    let mut seen: Option<SeenSet> = None;
    for candidate in candidates {
        // The source can never be selected, and every repeat of it is
        // excluded by this same identity check, so it needs no dedup
        // slot: recording it would let source + SEEN_INLINE other
        // entities promote to the hash set (and allocate) where the
        // inline array alone suffices, and broad-phase repeats of the
        // source would each pay a dedup lookup instead of one compare.
        if source == Some(candidate.identity) {
            continue;
        }
        let identity = candidate.identity.0;
        let duplicate = match &mut seen {
            Some(seen) => !seen.insert(identity),
            None if seen_inline[..seen_inline_len].contains(&identity) => true,
            None if seen_inline_len < SEEN_INLINE => {
                seen_inline[seen_inline_len] = identity;
                seen_inline_len += 1;
                false
            }
            None => {
                // The scan above proved this identity is new, so the
                // insert cannot report a duplicate.
                let mut promoted: SeenSet =
                    seen_inline[..seen_inline_len].iter().copied().collect();
                promoted.insert(identity);
                seen = Some(promoted);
                false
            }
        };
        if duplicate {
            continue;
        }
        // Cheap flag check before the six float compares of
        // `intersects`; both are pure, so order changes nothing else.
        if candidate.spectator || !candidate.bounds.intersects(query) {
            continue;
        }
        // Vanilla: `source == null || source.canCollideWith(candidate)` —
        // no source means no policy gate at all, not
        // `candidate.canBeCollidedWith(null)`.
        let passes_policy = match source {
            None => true,
            Some(source) => world
                .can_collide(source, candidate.identity)
                .map_err(EntityCollisionError::World)?,
        };
        if passes_policy {
            // Intersecting bounds are never NaN and are either
            // degenerate on some axis (the empty shape) or min < max on
            // every axis, so `from_box` cannot fail here; the `?` only
            // carries its type. Building now therefore cannot skip a
            // later candidate's policy call the way a deferred
            // conversion error could.
            selected.push(
                VoxelShape::from_box(candidate.bounds).map_err(EntityCollisionError::Shape)?,
            );
        }
    }
    Ok(selected)
}

/// `entity_collision_shapes` for boxes a Bedrock-side caller already
/// selected with the full `getEntityCollisions` policy (source excluded,
/// spectators and `canCollideWith`/`canBeCollidedWith` applied upstream),
/// handed over as bare [`Aabb`]s without identities: the live entry point
/// for movement worlds that hold already-selected entity boxes. Only the
/// query geometry is re-applied here — the tiny-box early-out and the 1e-7
/// inflated intersection, in the caller's order — scanning the slice
/// directly, with no fabricated identities or candidate list. Identical
/// boxes are kept: without identities they may be distinct entities.
/// Never feed unselected entity boxes through this.
pub fn preselected_entity_collision_shapes(
    boxes: &[Aabb],
    bounds: Aabb,
) -> Result<Vec<VoxelShape>, ShapeError> {
    let Some(query) = inflated_query(bounds) else {
        return Ok(Vec::new());
    };
    // Preselected boxes mostly intersect, so presize instead of letting
    // an iterator `collect` (whose lower size hint is 0 through the
    // filter) grow the vector by repeated reallocation and copying of
    // every shape built so far. The cap bounds the waste when a caller
    // hands over many boxes that turn out not to intersect; growth
    // past it stays amortized.
    let mut selected = Vec::with_capacity(boxes.len().min(64));
    for &candidate in boxes {
        if candidate.intersects(query) {
            selected.push(VoxelShape::from_box(candidate)?);
        }
    }
    Ok(selected)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn box_at(x: f64) -> Aabb {
        Aabb::new(Vec3::new(x, 0.0, 0.0), Vec3::new(x + 1.0, 1.0, 1.0))
    }
    fn bounds_of(shapes: &[VoxelShape]) -> Vec<Aabb> {
        shapes.iter().map(|shape| shape.bounds().unwrap()).collect()
    }

    struct Snapshot {
        candidates: Vec<CollisionCandidate>,
        collidable: Vec<EntityIdentity>,
        policy_calls: Vec<EntityIdentity>,
    }
    impl EntityCollisionWorld for Snapshot {
        type Error = Infallible;
        fn collision_candidates(
            &mut self,
            _source: Option<EntityIdentity>,
            _bounds: Aabb,
        ) -> Result<Vec<CollisionCandidate>, Infallible> {
            Ok(self.candidates.clone())
        }
        fn can_collide(
            &mut self,
            _source: EntityIdentity,
            candidate: EntityIdentity,
        ) -> Result<bool, Infallible> {
            self.policy_calls.push(candidate);
            Ok(self.collidable.contains(&candidate))
        }
    }
    fn candidate(id: u64, x: f64, spectator: bool) -> CollisionCandidate {
        CollisionCandidate {
            identity: EntityIdentity(id),
            bounds: box_at(x),
            spectator,
        }
    }

    #[test]
    fn selection_excludes_source_spectator_far_and_policy_rejected_in_order() {
        let mut world = Snapshot {
            candidates: vec![
                candidate(1, 0.0, false), // the source itself
                candidate(2, 0.0, true),  // spectator
                candidate(3, 5.0, false), // outside the inflated query
                candidate(4, 0.5, false), // policy rejects
                candidate(5, -0.5, false),
                candidate(6, 0.25, false),
            ],
            collidable: vec![EntityIdentity(5), EntityIdentity(6)],
            policy_calls: Vec::new(),
        };
        let shapes =
            entity_collision_shapes(&mut world, Some(EntityIdentity(1)), box_at(0.0)).unwrap();
        assert_eq!(bounds_of(&shapes), vec![box_at(-0.5), box_at(0.25)]);
        // The policy runs only for candidates surviving the earlier filters.
        assert_eq!(
            world.policy_calls,
            vec![EntityIdentity(4), EntityIdentity(5), EntityIdentity(6)]
        );
    }

    #[test]
    fn sourceless_query_selects_every_non_spectator_without_policy() {
        // Vanilla guard is `source == null || source.canCollideWith(..)`:
        // with no source, even candidates the policy would reject (empty
        // `collidable`, e.g. an ordinary mob whose canBeCollidedWith is
        // false) contribute shapes, and the policy never runs. Spectator
        // and non-intersecting candidates are still excluded.
        let mut world = Snapshot {
            candidates: vec![
                candidate(2, 0.0, true),  // spectator
                candidate(3, 5.0, false), // outside the inflated query
                candidate(4, 0.5, false),
                candidate(5, -0.5, false),
            ],
            collidable: Vec::new(),
            policy_calls: Vec::new(),
        };
        let shapes = entity_collision_shapes(&mut world, None, box_at(0.0)).unwrap();
        assert_eq!(bounds_of(&shapes), vec![box_at(0.5), box_at(-0.5)]);
        assert!(world.policy_calls.is_empty());
    }

    #[test]
    fn duplicate_candidate_identity_contributes_once_and_policies_once() {
        let mut world = Snapshot {
            candidates: vec![
                candidate(5, -0.5, false),
                candidate(6, 0.25, false),
                candidate(5, -0.5, false), // broad-phase repeat
                candidate(6, 0.25, true),  // a repeat cannot flip spectator
                candidate(7, 5.0, false),  // first occurrence is far away
                candidate(7, 0.0, false),  // its repeat cannot move it near
            ],
            collidable: vec![EntityIdentity(5), EntityIdentity(6), EntityIdentity(7)],
            policy_calls: Vec::new(),
        };
        let shapes =
            entity_collision_shapes(&mut world, Some(EntityIdentity(1)), box_at(0.0)).unwrap();
        assert_eq!(bounds_of(&shapes), vec![box_at(-0.5), box_at(0.25)]);
        assert_eq!(
            world.policy_calls,
            vec![EntityIdentity(5), EntityIdentity(6)]
        );
    }

    #[test]
    fn tiny_query_collides_with_nothing_and_never_queries() {
        let mut world = Snapshot {
            candidates: vec![candidate(1, 0.0, false)],
            collidable: vec![EntityIdentity(1)],
            policy_calls: Vec::new(),
        };
        // Average size 5e-8 < 1e-7, inside the candidate's box.
        let tiny = Aabb::new(
            Vec3::new(0.5, 0.5, 0.5),
            Vec3::new(0.5 + 5.0e-8, 0.5 + 5.0e-8, 0.5 + 5.0e-8),
        );
        assert!(entity_collision_shapes(&mut world, None, tiny)
            .unwrap()
            .is_empty());
        assert!(world.policy_calls.is_empty());
    }

    #[test]
    fn preselected_boxes_reapply_only_the_inflated_query_geometry() {
        let boxes = [box_at(1.0), box_at(3.0), box_at(-1.0)];
        // Touching faces count once the query inflates by 1e-7; order is kept.
        let shapes = preselected_entity_collision_shapes(&boxes, box_at(0.0)).unwrap();
        assert_eq!(bounds_of(&shapes), vec![box_at(1.0), box_at(-1.0)]);
        // The tiny-box early-out applies to preselected boxes too.
        let tiny = Aabb::new(Vec3::ZERO, Vec3::new(5.0e-8, 5.0e-8, 5.0e-8));
        assert!(preselected_entity_collision_shapes(&boxes, tiny)
            .unwrap()
            .is_empty());
        // A NaN box never intersects, so it is skipped, not an error; a
        // degenerate intersecting box contributes the empty shape
        // `Shapes.create` returns for it, in place.
        let nan = Aabb::new(Vec3::new(f64::NAN, 0.0, 0.0), Vec3::new(1.0, 1.0, 1.0));
        let flat = Aabb::new(Vec3::new(0.25, 0.0, 0.0), Vec3::new(0.25, 1.0, 1.0));
        let shapes = preselected_entity_collision_shapes(&[nan, flat, box_at(0.0)], box_at(0.0))
            .unwrap();
        assert_eq!(shapes.len(), 2);
        assert!(shapes[0].is_empty());
        assert_eq!(bounds_of(&shapes[1..]), vec![box_at(0.0)]);
    }

    #[test]
    fn nan_query_collides_with_nothing_and_never_queries() {
        // NaN bounds make the average size NaN, which is not `< 1e-7`, so
        // a plain tiny-box check lets the NaN box through to the provider
        // even though no candidate can intersect it. It must take the
        // same early-out as a tiny box instead.
        struct NeverQueried;
        impl EntityCollisionWorld for NeverQueried {
            type Error = Infallible;
            fn collision_candidates(
                &mut self,
                _source: Option<EntityIdentity>,
                _bounds: Aabb,
            ) -> Result<Vec<CollisionCandidate>, Infallible> {
                panic!("NaN query must not reach the provider")
            }
            fn can_collide(
                &mut self,
                _source: EntityIdentity,
                _candidate: EntityIdentity,
            ) -> Result<bool, Infallible> {
                panic!("NaN query must not reach the policy")
            }
        }
        let nan = Aabb::new(Vec3::new(f64::NAN, 0.0, 0.0), Vec3::new(1.0, 1.0, 1.0));
        assert!(entity_collision_shapes(&mut NeverQueried, None, nan)
            .unwrap()
            .is_empty());
        assert!(preselected_entity_collision_shapes(&[box_at(0.0)], nan)
            .unwrap()
            .is_empty());
        // The boundary itself is unchanged: an average size of exactly
        // 1e-7 is not tiny and still queries.
        let mut world = Snapshot {
            candidates: vec![candidate(5, 0.0, false)],
            collidable: Vec::new(),
            policy_calls: Vec::new(),
        };
        let exact = Aabb::new(
            Vec3::ZERO,
            Vec3::new(COLLISION_EPSILON, COLLISION_EPSILON, COLLISION_EPSILON),
        );
        assert_eq!(
            bounds_of(&entity_collision_shapes(&mut world, None, exact).unwrap()),
            vec![box_at(0.0)]
        );
    }

    #[test]
    fn error_source_chain_keeps_the_inner_error() {
        use std::error::Error as _;
        let world = EntityCollisionError::World(std::io::Error::other("provider down"));
        assert_eq!(world.source().unwrap().to_string(), "provider down");
        let shape = EntityCollisionError::<Infallible>::Shape(ShapeError::InvalidBounds);
        assert!(shape
            .source()
            .unwrap()
            .downcast_ref::<ShapeError>()
            .is_some());
    }

    #[test]
    fn many_duplicate_candidates_stay_once_in_order_and_policy_once() {
        // Broad-phase supersets can repeat hundreds of entities; dedup
        // must keep first-occurrence order and run the policy exactly
        // once per identity however many repeats follow.
        let ids: Vec<u64> = (1000..1512).collect();
        let mut candidates: Vec<CollisionCandidate> =
            ids.iter().map(|&id| candidate(id, 0.0, false)).collect();
        candidates.extend(ids.iter().rev().map(|&id| candidate(id, 0.0, true)));
        let mut world = Snapshot {
            candidates,
            collidable: ids.iter().map(|&id| EntityIdentity(id)).collect(),
            policy_calls: Vec::new(),
        };
        let shapes =
            entity_collision_shapes(&mut world, Some(EntityIdentity(1)), box_at(0.0)).unwrap();
        assert_eq!(shapes.len(), ids.len());
        assert!(bounds_of(&shapes).iter().all(|&b| b == box_at(0.0)));
        assert_eq!(
            world.policy_calls,
            ids.iter().map(|&id| EntityIdentity(id)).collect::<Vec<_>>()
        );
    }

    #[test]
    fn duplicates_crossing_the_inline_dedup_limit_stay_once_in_order() {
        // Dedup starts in a 16-entry stack array and promotes to a hash
        // set for the 17th unique identity; repeats from both eras (and
        // of the promoting identity itself) must still contribute once,
        // in first-occurrence order, with one policy call each.
        let ids: Vec<u64> = (2000..2020).collect();
        let mut candidates: Vec<CollisionCandidate> =
            ids.iter().map(|&id| candidate(id, 0.0, false)).collect();
        // Repeat an inline-era identity, the promoting (17th) identity,
        // and the last identity, each now claiming to be a spectator.
        candidates.push(candidate(ids[0], 0.0, true));
        candidates.push(candidate(ids[16], 0.0, true));
        candidates.push(candidate(ids[19], 0.0, true));
        let mut world = Snapshot {
            candidates,
            collidable: ids.iter().map(|&id| EntityIdentity(id)).collect(),
            policy_calls: Vec::new(),
        };
        let shapes =
            entity_collision_shapes(&mut world, Some(EntityIdentity(1)), box_at(0.0)).unwrap();
        assert_eq!(shapes.len(), ids.len());
        assert_eq!(
            world.policy_calls,
            ids.iter().map(|&id| EntityIdentity(id)).collect::<Vec<_>>()
        );
    }

    #[test]
    fn repeats_of_a_full_inline_dedup_set_stay_once_in_order() {
        // Exactly SEEN_INLINE (16) unique identities fill the stack
        // array; every later candidate is a repeat of one of them.
        // Those repeats are answered by the inline scan — promotion to
        // the hash set is reserved for a 17th unique identity — and
        // must still contribute once, in first-occurrence order, with
        // one policy call each, however often they recur.
        let ids: Vec<u64> = (3000..3016).collect();
        let mut candidates: Vec<CollisionCandidate> =
            ids.iter().map(|&id| candidate(id, 0.0, false)).collect();
        for _ in 0..8 {
            candidates.extend(ids.iter().rev().map(|&id| candidate(id, 0.0, true)));
        }
        let mut world = Snapshot {
            candidates,
            collidable: ids.iter().map(|&id| EntityIdentity(id)).collect(),
            policy_calls: Vec::new(),
        };
        let shapes =
            entity_collision_shapes(&mut world, Some(EntityIdentity(1)), box_at(0.0)).unwrap();
        assert_eq!(shapes.len(), ids.len());
        assert_eq!(
            world.policy_calls,
            ids.iter().map(|&id| EntityIdentity(id)).collect::<Vec<_>>()
        );
    }

    #[test]
    fn source_and_its_repeats_never_select_or_run_policy() {
        // The source is excluded before dedup, so source plus exactly
        // SEEN_INLINE (16) other entities stays on the inline dedup
        // path; wherever the source or its broad-phase repeats appear,
        // they contribute no shape and no policy call, and the other
        // entities still contribute once each, in order.
        let ids: Vec<u64> = (4000..4016).collect();
        let mut candidates = vec![candidate(1, 0.0, false)]; // the source
        candidates.extend(ids.iter().map(|&id| candidate(id, 0.0, false)));
        candidates.push(candidate(1, 0.0, false)); // source repeat
        candidates.push(candidate(ids[0], 0.0, true)); // repeat stays once
        candidates.push(candidate(1, 0.0, false)); // source repeat again
        let mut world = Snapshot {
            candidates,
            collidable: ids.iter().map(|&id| EntityIdentity(id)).collect(),
            policy_calls: Vec::new(),
        };
        let shapes =
            entity_collision_shapes(&mut world, Some(EntityIdentity(1)), box_at(0.0)).unwrap();
        assert_eq!(shapes.len(), ids.len());
        assert!(bounds_of(&shapes).iter().all(|&b| b == box_at(0.0)));
        assert_eq!(
            world.policy_calls,
            ids.iter().map(|&id| EntityIdentity(id)).collect::<Vec<_>>()
        );
    }

    #[test]
    fn preselected_many_boxes_keep_order_and_identical_boxes() {
        // More boxes than the presize cap, cycling through three
        // intersecting positions so identical boxes recur: without
        // identities they may be distinct entities and must all be
        // kept, in caller order, with the far box at the end excluded.
        let mut boxes: Vec<Aabb> = (0..100).map(|i| box_at((i % 3) as f64 * 0.25)).collect();
        boxes.push(box_at(5.0));
        let shapes = preselected_entity_collision_shapes(&boxes, box_at(0.0)).unwrap();
        assert_eq!(bounds_of(&shapes), boxes[..100].to_vec());
    }

    #[test]
    fn degenerate_candidate_contributes_empty_shape_and_selection_continues() {
        // Shapes are built during selection now; a flat candidate box
        // must contribute the empty shape in place without aborting
        // selection or the next candidate's policy call.
        let flat = CollisionCandidate {
            identity: EntityIdentity(5),
            bounds: Aabb::new(Vec3::new(0.25, 0.0, 0.0), Vec3::new(0.25, 1.0, 1.0)),
            spectator: false,
        };
        let mut world = Snapshot {
            candidates: vec![flat, candidate(6, 0.0, false)],
            collidable: vec![EntityIdentity(5), EntityIdentity(6)],
            policy_calls: Vec::new(),
        };
        let shapes =
            entity_collision_shapes(&mut world, Some(EntityIdentity(1)), box_at(0.0)).unwrap();
        assert_eq!(shapes.len(), 2);
        assert!(shapes[0].is_empty());
        assert_eq!(bounds_of(&shapes[1..]), vec![box_at(0.0)]);
        assert_eq!(
            world.policy_calls,
            vec![EntityIdentity(5), EntityIdentity(6)]
        );
    }

    #[test]
    fn identity_hasher_spreads_sequential_identities() {
        // The promoted dedup set is keyed by server-assigned, typically
        // sequential identities: their hashes must be distinct and must
        // not cluster into a few low-bit buckets (the bucket index masks
        // the hash), or large queries degrade toward a linear scan.
        let hashes: Vec<u64> = (0..1024u64)
            .map(|identity| {
                let mut hasher = IdentityHasher::default();
                hasher.write_u64(identity);
                hasher.finish()
            })
            .collect();
        let distinct: HashSet<u64> = hashes.iter().copied().collect();
        assert_eq!(distinct.len(), hashes.len());
        let buckets: HashSet<u64> = hashes.iter().map(|hash| hash & 1023).collect();
        assert_eq!(buckets.len(), hashes.len());
    }
}
