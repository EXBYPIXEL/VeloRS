//! Block-to-quart biome lookup, copied from Horizon's Java Edition 26.3
//! `BiomeManager` zoom and harmonized for Bedrock generation.
//!
//! This is generation-internal only: Bedrock clients receive stored biome
//! data in chunk packets, never an obfuscated seed or a zoom request, so
//! nothing here is a Bedrock wire value. Selection is independent of the
//! provider that stores or generates quart biomes.
//!
//! Bedrock status (honest surface split, not a live claim for the zoom):
//! the entries reached from the Bedrock server (`src/`) are the
//! inverse [`block_from_quart`] / [`quart_origin_at_block`], plus
//! the scalar per-axis owners
//! [`noise_quart_axis`] / [`block_from_quart_axis`] /
//! [`quart_origin_axis`] the scalar adapter calls directly, via
//! `horizon_adapter::bedrock_quart_from_block` /
//! `bedrock_block_from_quart` / `bedrock_quart_origin_axis` /
//! `bedrock_quart_origin` behind
//! `biome_params::quart_from_block` / `block_from_quart` /
//! `quart_origin` (direct [`quart_origin_axis`]) /
//! `quart_origin3` (direct [`quart_origin_at_block`], cave-biome
//! sampling in worldgen) (worldgen installed-source
//! sampling, climate/cave quart origins, End diagnostic and End chorus
//! decoration, nether biome quart key/origin in dimensions.rs, the
//! preliminary-surface quart snap in density.rs and live48/router.rs,
//! and the structure-predicate biome cache key in structures.rs
//! all route through them; the End centre gate in
//! live48/biome_source.rs and Horizon's `EndBiomeSource` centre gate
//! plus erosion sample position in horizon-world's biome_source.rs
//! call [`block_from_quart`] directly (their open-coded
//! `quart.map(|v| v.wrapping_shl(2))` duplicates were deleted);
//! cave-quart cell indices in worldgen.rs
//! (`WalkQueries::biome` material-rule query and
//! `ChunkData::cave_biome_quart`, behind `World::biome_at_y`)
//! route their local x/y/z through `quart_from_block` too, and
//! both cave-quart fill paths there route their quart
//! column/row origins through `block_from_quart`
//! ([`block_from_quart_axis`]) instead of the open-coded
//! `(qx * 4) as i32` / `lyq * 4` duplicates they carried. The
//! open-coded `div_euclid(4)`, `(x >> 2) << 2`, `wrapping_shl(2)`
//! and local `lx / 4`-style quart-index duplicates were deleted
//! in favour of those calls; remaining `/ 4` quart arithmetic in
//! `src/` is test-only oracle reconstruction).
//!
//! The zoom half — `BiomeZoom` (including `corner_jitter` /
//! `select_corner`) and `obfuscate_seed` — is VENDORED-ONLY / NOT LIVE
//! in Bedrock production. Its only consumers are the vendored
//! `horizon-world` generator/biome-chunk code
//! (`crates/horizon-world/src/worldgen/{generator,biome_chunk,
//! generator_decoration}.rs`, plus a `material_stage.rs` test) and
//! this crate's examples; the vendored
//! generator is not the Bedrock production generation path (see the
//! `live48::generator` tripwire in the server crate).
//!
//! Compile-enforced demote (integrator): the zoom half is compiled
//! only under `test`/`test-support` and is absent from production
//! builds (no `pub(crate)` dead copy: grep of `src/` + `crates/`
//! shows every zoom caller is `cfg(test)`, a dev-dependency
//! `test-support` build, or a `required-features` example, and
//! horizon-core itself has no internal zoom caller). The vendored `horizon-world` callers are gated the same
//! way: they store the obfuscated seed as a plain `i64`, construct
//! `BiomeZoom` only under `cfg(test)` (its dev-dependency enables
//! `horizon-core/test-support`), and in production builds fall back
//! to the stored noise quart (`noise_quart_axis` per axis) with the
//! surface-cell mixed cache disabled (`Lookup`). That fallback is
//! honest because the vendored generator is not the Bedrock
//! production path; the wholesale flip must re-enable the zoom
//! deliberately instead of inheriting it. This crate's zoom
//! examples likewise require the `test-support` feature. The quart
//! helpers stay `pub` for the opposite reason: real `src/`
//! production callers (above).
//!
//! Exact missing seam: the live Bedrock pipeline has no equivalent of
//! Java `BiomeManager.getBiome` — a block-level, zoom-smoothed biome
//! query over stored quart biomes. Production block-biome answers
//! (`World::biome_at` / `World::biome_at_y` in `src/server.rs`, chunk
//! payload expansion in `src/worldgen.rs`) read the stored per-column
//! surface biome and per-quart cave biome directly, and BDS Data3D
//! biome borders step in 4-block cells (see `column_with_height` in
//! `src/worldgen.rs`), so inserting the Java zoom there would deviate
//! from the BDS target rather than harmonize to it. It would also need
//! a neighbour-quart resolver that does not exist: zoom can select a
//! quart in an adjacent chunk, while `ChunkData::biome_at_y` is
//! chunk-local. The zoom becomes wireable only if the wholesale
//! vendored-generator flip lands, or BDS evidence shows a Bedrock
//! gameplay biome query that zooms (plus that neighbour resolver);
//! until then, do not fabricate a caller for it.
//!
//! `BiomeZoom::from_world_seed` had zero callers anywhere and is
//! demoted to test-only below. [`noise_quart_at_block`] is the pub
//! vector owner: `live48::generator_structures`' open-coded
//! `quart_pos` duplicate (`[block[0] >> 2, ..]`) was deleted in
//! favour of it, its `column_has_valid_biome_with` quart scan
//! routes through [`noise_quart_axis`], horizon-world climate's
//! `quart_block_position` delegates to [`block_from_quart`]
//! (its `wrapping_shl(2)` copy deleted), and horizon-gameplay
//! `/fillbiome` quantizes via [`quart_origin_axis`] (its
//! `(v >> 2) << 2` closure deleted). The former test-only
//! `noise_quart_at_position` helper is deleted: its only caller
//! was its own test, while the native-comparison fixture composes
//! the public scalar owner [`noise_quart_axis`] plus
//! `jmath::floor_i32` per axis itself — that composition stays
//! pinned by a test below without keeping a dead helper alive.
#[cfg(any(test, feature = "test-support"))]
mod seed_hash;
use crate::position::BlockPos;

/// The obfuscated biome seed derived from the world seed: SHA-256 of the
/// little-endian world seed, with the first eight digest bytes interpreted
/// as a little-endian signed long. (Java also sends this to clients; here
/// it only seeds the vendored-only [`BiomeZoom`] — no Bedrock production
/// caller, see the module header for the exact missing seam.)
#[cfg(any(test, feature = "test-support"))]
#[must_use]
#[inline]
pub fn obfuscate_seed(world_seed: i64) -> i64 {
    seed_hash::hash(world_seed)
}

/// One step of vanilla's biome-zoom mix. Single owner for the constants so
/// `quart_at_block` and `corner_jitter` cannot diverge.
#[cfg(any(test, feature = "test-support"))]
#[inline]
const fn mix(m: i64) -> i64 {
    m.wrapping_mul(
        m.wrapping_mul(6364136223846793005i64)
            .wrapping_add(1442695040888963407i64),
    )
}

/// Vanilla zoom shift (`block - 2` per axis, wrapping at the i32
/// edge). Single owner: `quart_at_block` and `select_corner`
/// previously open-coded this map twice, so a shift fix in one
/// could desync the split-corner path from the direct path.
#[cfg(any(test, feature = "test-support"))]
#[inline]
const fn shifted_block(block: BlockPos) -> [i32; 3] {
    [
        block.x.wrapping_sub(2),
        block.y.wrapping_sub(2),
        block.z.wrapping_sub(2),
    ]
}

/// Base quart cell for an already shifted (`block - 2`) position:
/// [`noise_quart_at_block`], the same single owner the Bedrock
/// production quart lookup routes through, not a per-axis copy.
#[cfg(any(test, feature = "test-support"))]
#[inline]
const fn zoom_base(shifted: [i32; 3]) -> [i32; 3] {
    noise_quart_at_block(BlockPos::new(shifted[0], shifted[1], shifted[2]))
}

/// Vanilla fiddle index `k = (mixed >> 24) & 1023` in `0..1024`.
/// Single owner: the f64 [`fiddle`] and the integer distance below
/// previously open-coded this extraction with different scalings,
/// so an extraction change in one would silently desync the
/// integer scan from the f64 tie fallback it must agree with.
#[cfg(any(test, feature = "test-support"))]
#[inline]
const fn fiddle_index(mixed: i64) -> i64 {
    (mixed >> 24) & 1023
}

/// Vanilla fiddle value for index `k` in `0..1024`:
/// `((k / 1024) - 0.5) * 0.9`, in `[-0.45, 0.45)`. Single owner
/// for [`fiddle`] and the grid check below, so the values
/// `corner_jitter` produces and the values `select_corner`
/// recognises as vanilla jitter cannot drift apart. Evaluated
/// as `(k - 512) * 0.9 / 1024` (one fewer f64 operation in
/// `corner_jitter`'s 24 fiddles): `(k / 1024) - 0.5` is exactly
/// `(k - 512) / 1024`, and scaling by the power of two `1/1024`
/// after the `0.9` multiplication instead of before it is exact
/// (a nonzero result is at least `0.9 / 1024` in magnitude, far
/// from subnormal), so the rounded product's mantissa — and
/// therefore every returned bit — is unchanged. The grid test
/// below pins that bit equality for all 1024 indices; do not
/// fold the `0.9 / 1024` into one constant, which rounds
/// differently for most indices.
#[cfg(any(test, feature = "test-support"))]
#[inline]
fn fiddle_from_index(index: i64) -> f64 {
    (index - 512) as f64 * 0.9 / 1024.
}

/// Candidate fiddle index for a jitter component already known
/// to lie in `[-0.45, 0.45)` (the caller range-checks first, so
/// the candidate lies in `[0, 1025)` and the truncating cast is
/// a floor). Inverts the fiddle formula by multiplication
/// instead of a per-component f64 division. The unbiased
/// inversion does not land exactly on the true index for every
/// vanilla value: it lands on it for most indices but
/// `2^-44` below it for the rest, so truncating it directly
/// would check a wrong neighbour first for those indices and
/// rounding it costs a round instruction per component. The
/// `1e-9` bias — far above that `2^-44` shortfall, far below
/// the unit spacing between adjacent candidate indices — makes
/// the truncation land exactly on the true index for every
/// vanilla value (pinned exhaustively by the grid test below).
/// The bias cannot admit an off-grid value: acceptance still
/// requires exact equality with [`fiddle_from_index`] at the
/// candidate or a neighbour, however the candidate rounds.
#[cfg(any(test, feature = "test-support"))]
#[inline]
fn fiddle_candidate_index(value: f64) -> i64 {
    (value * (1024. / 0.9) + (512. + 1e-9)) as i64
}

/// Whether every jitter component is exactly a vanilla fiddle
/// value, as `corner_jitter` produces. `select_corner`'s
/// normal-scale near-tie exact rescan must not run for such
/// jitter: on an exact integer-distance tie the truly closest
/// corner can differ from vanilla's f64-rounding winner (the
/// two true distances straddle one f64, or tie in f64 with the
/// later corner truly closer), and `quart_at_block` — like
/// vanilla — keeps the f64 winner, so rescanning made the
/// split `corner_jitter`/`select_corner` path select a
/// different quart than the direct zoom. Off-grid jitter keeps
/// the exact rescan. Only evaluated on the rare near-tie path.
/// Only the candidate index is checked, never its neighbours:
/// the candidate is the true index for every vanilla value
/// (see [`fiddle_candidate_index`], pinned exhaustively for
/// all 1024 indices below), so a component equal to a
/// neighbour grid value would have that neighbour as its
/// candidate — neighbour equality without candidate equality
/// is impossible, and checking neighbours only added up to
/// two wasted [`fiddle_from_index`] evaluations to the
/// first off-grid component of non-vanilla jitter.
#[cfg(any(test, feature = "test-support"))]
fn is_vanilla_fiddle_jitter(jitter: &[[f64; 3]; 8]) -> bool {
    jitter.iter().flatten().all(|&value| {
        if !(-0.45..0.45).contains(&value) {
            return false;
        }
        let index = fiddle_candidate_index(value);
        (0..1024).contains(&index) && fiddle_from_index(index) == value
    })
}

/// Vanilla zoom corner order as `[x, y, z]` offsets. `corner_jitter` and
/// `select_corner` must agree on this mapping or a jitter row would be
/// paired with the wrong stored quart biome.
#[cfg(any(test, feature = "test-support"))]
#[inline]
const fn corner_offsets(corner: usize) -> [usize; 3] {
    [(corner >> 2) & 1, (corner >> 1) & 1, corner & 1]
}

/// Position of one already shifted (`block - 2`) coordinate inside its
/// quart cell (vanilla `QuartPos.quartLocal`): two's-complement low
/// bits, so shifted -1 is local 3, never a truncating remainder.
/// Single owner for the zoom fraction/integer-distance code below.
#[cfg(any(test, feature = "test-support"))]
#[inline]
const fn quart_local_axis(shifted: i32) -> i32 {
    shifted & 3
}

/// Vanilla zoom fractions `(shifted & 3) / 4` per axis, shared by
/// `quart_at_block` and `select_corner` so the split-corner path
/// cannot drift from the direct path.
#[cfg(any(test, feature = "test-support"))]
#[inline]
fn zoom_fractions(shifted: [i32; 3]) -> [f64; 3] {
    shifted.map(|v| f64::from(quart_local_axis(v)) / 4.)
}

/// Integer squared zoom distance (see `quart_at_block`): the f64
/// distance times `10240^2`, from the per-axis local bases, corner
/// offsets and the three mixed states whose fiddles apply.
/// `local_base[axis]` is `local * 2560 - 4608` for the shifted
/// coordinate's local code `local` in `0..4`: the caller hoists it
/// once per block instead of recomputing `local * 2560` for all
/// eight corners (and again on the tie fallback), and folding the
/// `-4608` in here absorbs the fiddle term's `9 * -512`, so each
/// corner axis is one multiply (`9 * k`) instead of three. Exact
/// integer arithmetic, so every delta — and therefore every
/// distance and tie — is bit-identical to the unfolded form. The
/// exact-tie f64 fallback recomputes these sums to find the tied
/// corners, so the hot scan stores nothing per corner.
#[cfg(any(test, feature = "test-support"))]
#[inline]
fn zoom_integer_distance(local_base: [i64; 3], offsets: [usize; 3], mixed: [i64; 3]) -> i64 {
    let mut distance = 0i64;
    for axis in 0..3 {
        let delta =
            local_base[axis] - offsets[axis] as i64 * 10240 + 9 * fiddle_index(mixed[axis]);
        distance += delta * delta;
    }
    distance
}

/// Quart cell of one zoom corner: `base` plus its [`corner_offsets`],
/// wrapping like vanilla's int addition at the i32 edge. Single owner
/// for the main scan and the exact-tie fallback in `quart_at_block`,
/// which previously open-coded this construction twice.
#[cfg(any(test, feature = "test-support"))]
#[inline]
const fn corner_quart(base: [i32; 3], offsets: [usize; 3]) -> [i32; 3] {
    [
        base[0].wrapping_add(offsets[0] as i32),
        base[1].wrapping_add(offsets[1] as i32),
        base[2].wrapping_add(offsets[2] as i32),
    ]
}

/// Per-axis zoom delta bases `fraction - offset` for both corner
/// offsets, hoisted out of the eight-corner scans: only six
/// distinct values exist per block, but `select_corner`'s scan
/// (and `quart_at_block`'s tie fallback) previously recomputed
/// `fraction - offset as f64` — subtraction plus `usize`-to-`f64`
/// conversion — for all 24 corner axes, the f64 counterpart of
/// the per-axis local base `zoom_integer_distance` already
/// hoists for the integer scan. Each entry is exactly the
/// subtraction the unfolded delta performed for that offset
/// (`offset as f64` is exactly `0.0` or `1.0`), so adding the
/// jitter to a base is bit-identical to
/// `fraction - offset + jitter` as `BiomeManager` associates
/// it, for every fraction and jitter value.
#[cfg(any(test, feature = "test-support"))]
#[inline]
fn zoom_delta_bases(fractions: [f64; 3]) -> [[f64; 2]; 3] {
    fractions.map(|fraction| [fraction - 0.0, fraction - 1.0])
}

/// Vanilla per-axis zoom delta for one corner from hoisted
/// [`zoom_delta_bases`] (`base + jitter`, the same association
/// as `fraction - offset + jitter`). Single owner for
/// [`zoom_f64_distance_from_bases`] and `select_corner`'s exact
/// rescan, which must compare the identical deltas the direct
/// scan squared.
#[cfg(any(test, feature = "test-support"))]
#[inline]
fn zoom_delta_from_bases(
    bases: [[f64; 2]; 3],
    offsets: [usize; 3],
    jitter: [f64; 3],
) -> [f64; 3] {
    std::array::from_fn(|axis| bases[axis][offsets[axis]] + jitter[axis])
}

/// Vanilla per-axis zoom delta for one corner
/// (`fraction - offset + jitter`, associated exactly as
/// `BiomeManager` evaluates it), for single-corner callers that
/// have no scan to hoist the bases out of.
#[cfg(any(test, feature = "test-support"))]
#[inline]
fn zoom_delta(fractions: [f64; 3], offsets: [usize; 3], jitter: [f64; 3]) -> [f64; 3] {
    zoom_delta_from_bases(zoom_delta_bases(fractions), offsets, jitter)
}

/// Vanilla f64 squared zoom distance for one corner from hoisted
/// [`zoom_delta_bases`], summed in z, y, x order exactly as
/// `BiomeManager` evaluates it (the order decides exact-tie
/// rounding). Single owner for `quart_at_block`'s tie fallback
/// and `select_corner`, which previously open-coded the same
/// delta/distance arithmetic twice.
#[cfg(any(test, feature = "test-support"))]
#[inline]
fn zoom_f64_distance_from_bases(
    bases: [[f64; 2]; 3],
    offsets: [usize; 3],
    jitter: [f64; 3],
) -> f64 {
    let delta = zoom_delta_from_bases(bases, offsets, jitter);
    delta[2] * delta[2] + delta[1] * delta[1] + delta[0] * delta[0]
}

/// Vanilla f64 squared zoom distance for one corner, summed in
/// z, y, x order exactly as `BiomeManager` evaluates it (the order
/// decides exact-tie rounding), for single-corner callers that
/// have no scan to hoist the bases out of.
#[cfg(any(test, feature = "test-support"))]
#[inline]
fn zoom_f64_distance(fractions: [f64; 3], offsets: [usize; 3], jitter: [f64; 3]) -> f64 {
    zoom_f64_distance_from_bases(zoom_delta_bases(fractions), offsets, jitter)
}

/// Exact squared distance of one corner's deltas as a little-endian
/// integer key plus the lowest and highest limb indices that can be
/// nonzero, or `None` if any delta is NaN/infinite. A finite f64
/// is `mantissa * 2^exp` with a 53-bit (normal) or shorter
/// (subnormal) integer mantissa, so each squared term is a 106-bit
/// integer times a power of two; aligning the three terms on a
/// common exponent (the smallest squared exponent, -2148, from a
/// subnormal delta) gives a sum spanning at most 4198 bits.
/// `select_corner`'s overflow/underflow rescans compare these keys
/// instead of rescaling the deltas into f64: dividing by a scale
/// and re-squaring rounds again, and two corners whose true
/// distances differ by one ulp of a delta component collapsed to
/// the same scaled f64 distance, so the earlier corner won over
/// the strictly closer later one. The limb bounds let the rescan
/// compare only the limbs either key can reach: up to the highest
/// term limb (a few limbs in the underflow regime) and down to the
/// lowest term limb, instead of scanning from the top all the way
/// to limb 0 — in the overflow regime every term sits near the
/// top, so the old scan walked dozens of always-zero low limbs per
/// comparison, and at ordinary magnitudes the limbs below the
/// smallest squared term are likewise always zero. The low bound
/// is the minimum over all three components, not the largest
/// component's limb: a far smaller component's squared term lands
/// in those low limbs and can be the whole difference between two
/// corners (see `select_corner_exact_rescan_keeps_tiny_component`),
/// so bounding by the dominant component would tie them. The
/// finite check runs before the 66-limb key is zeroed, so a
/// NaN/infinite corner costs no key construction at all.
#[cfg(any(test, feature = "test-support"))]
fn exact_squared_distance(delta: [f64; 3]) -> Option<([u64; 66], usize, usize)> {
    fn add_u64(limbs: &mut [u64; 66], index: usize, value: u64) {
        let mut carry = u128::from(value);
        let mut index = index;
        while carry != 0 {
            let sum = u128::from(limbs[index]) + carry;
            limbs[index] = sum as u64;
            carry = sum >> 64;
            index += 1;
        }
    }
    if !delta.iter().all(|component| component.is_finite()) {
        return None;
    }
    let mut limbs = [0u64; 66];
    let mut top = 0usize;
    // Lowest limb any squared term can touch; stays at the top
    // sentinel for an all-zero delta, whose key is all zero and
    // whose bound pair below then covers just the bottom limbs.
    let mut low = 65usize;
    for component in delta {
        let bits = component.to_bits();
        let exponent_field = ((bits >> 52) & 0x7ff) as i32;
        let fraction = bits & ((1u64 << 52) - 1);
        let (mantissa, exponent) = if exponent_field == 0 {
            (fraction, -1074)
        } else {
            (fraction | (1u64 << 52), exponent_field - 1075)
        };
        if mantissa == 0 {
            continue;
        }
        let squared = u128::from(mantissa) * u128::from(mantissa);
        // Bit position of this term above the -2148 floor; the
        // largest term (exponent 971, squared mantissa < 2^106)
        // ends at bit 4195, inside the 66 limbs.
        let shift = (2 * exponent + 2148) as usize;
        let (limb, offset) = (shift / 64, shift % 64);
        // The term's pieces are added at `limb` and above, never
        // below, so no limb under the smallest term limb can be
        // nonzero (a piece that shifts to zero, or a carry run
        // that zeroes the low limb, only makes the bound loose,
        // never wrong: both keys read zero there).
        low = low.min(limb);
        let (lo, hi) = (squared as u64, (squared >> 64) as u64);
        if offset == 0 {
            add_u64(&mut limbs, limb, lo);
            add_u64(&mut limbs, limb + 1, hi);
            top = top.max(limb + 1);
        } else {
            add_u64(&mut limbs, limb, lo << offset);
            add_u64(
                &mut limbs,
                limb + 1,
                (lo >> (64 - offset)) | (hi << offset),
            );
            add_u64(&mut limbs, limb + 2, hi >> (64 - offset));
            top = top.max(limb + 2);
        }
    }
    // A carry out of the highest term limb can set at most the
    // next limb (any longer carry run passes only through limbs
    // a term already reached), and the sum fits the 66 limbs.
    // The all-zero delta keeps the sentinel `low`; normalize it
    // to 0 so the bound pair always satisfies `low <= high`.
    Some((limbs, if low == 65 { 0 } else { low }, (top + 1).min(65)))
}

/// Earliest corner with all-finite deltas and the exact smallest
/// squared distance (see [`exact_squared_distance`]), or `None`
/// when no corner is all-finite. Single owner for both of
/// `select_corner`'s rescans, so the overflow and underflow paths
/// cannot drift apart. `distances` are the direct scan's f64
/// distances for the same corners: a NaN distance means a NaN
/// delta, which can never win, so its exact key is not built.
/// In the underflow rescan `prune_above` is `2 * MIN_POSITIVE`:
/// the winning f64 distance was at most `MIN_POSITIVE`, so its
/// true distance is within a few subnormal ulps of that, while a
/// corner whose f64 distance exceeds twice `MIN_POSITIVE` has a
/// true distance above that bound less a few relative ulps —
/// strictly farther, never a tie — so building its exact key
/// (the common case: ordinary-magnitude filler corners beside a
/// subnormal winner) is pure waste and it is skipped. The
/// normal-scale near-tie rescan passes `best + 32 ulps` the same
/// way (saturated at `INFINITY` within 32 ulps of `f64::MAX`,
/// where the unsaturated bit pattern is NaN and an overflowed
/// runner-up can still be truly closer): the f64 distance rounds
/// three squares and two additions, a few ulps of relative error
/// at most, so a corner farther than that bound is strictly
/// farther in true distance too.
/// The overflow rescan passes `None`: there every finite
/// corner's distance overflowed, so no f64 bound separates them.
#[cfg(any(test, feature = "test-support"))]
fn exact_min_corner(
    deltas: &[[f64; 3]; 8],
    distances: &[f64; 8],
    prune_above: Option<f64>,
) -> Option<usize> {
    let mut selected = None;
    let mut best: Option<([u64; 66], usize, usize)> = None;
    for (corner, delta) in deltas.iter().enumerate() {
        if distances[corner].is_nan()
            || prune_above.is_some_and(|limit| distances[corner] > limit)
        {
            continue;
        }
        if let Some((key, key_low, key_top)) = exact_squared_distance(*delta) {
            // Both keys are zero outside their limb bounds, so
            // comparing only the union range decides the order;
            // limbs below both low bounds cannot differ.
            let is_smaller = best.as_ref().is_none_or(|(best, best_low, best_top)| {
                (key_low.min(*best_low)..=key_top.max(*best_top))
                    .rev()
                    .find_map(|limb| match key[limb].cmp(&best[limb]) {
                        std::cmp::Ordering::Equal => None,
                        ordering => Some(ordering),
                    })
                    == Some(std::cmp::Ordering::Less)
            });
            if is_smaller {
                best = Some((key, key_low, key_top));
                selected = Some(corner);
            }
        }
    }
    selected
}

/// The three mixed states whose fiddles jitter each corner of quart
/// cell `base`, as `[m5, m6, m7]` per corner in [`corner_offsets`]
/// order. Single owner of the six-step mix chain: `quart_at_block`
/// (integer distances) and `corner_jitter` (f64 fiddles) previously
/// open-coded the same chain twice — the array form and the
/// prefix-shared form — so a step-order or salt fix in one could
/// silently desync the split-corner path from the direct path. The
/// first two steps depend only on the X and Y offsets, so those
/// shared prefixes are mixed once (two X states, then four XY
/// states) instead of eight times; each corner's quart coordinate
/// (wrapping as i32, see below) is folded into its step with one
/// addition. The chain's first state, `mix(seed)`, depends only on
/// the seed, so [`BiomeZoom::new`] precomputes it once (`root`)
/// instead of every `quart_at_block` / `corner_jitter` call
/// re-mixing it; taking the whole zoom here keeps `seed` and its
/// cached `root` from ever being paired across different seeds.
#[cfg(any(test, feature = "test-support"))]
#[inline]
fn corner_mixed(zoom: BiomeZoom, base: [i32; 3]) -> [[i64; 3]; 8] {
    // Quart coordinates wrap as i32 before widening (vanilla int
    // addition, as in `corner_quart`): at base `i32::MAX` the +1
    // corner's salt is `i64::from(i32::MIN)`, not
    // `i64::from(base) + 1`. Folding the offset into the widened
    // base salted that corner's mix 2^32 higher than vanilla and
    // changed its jitter.
    let quart: [[i64; 2]; 3] = std::array::from_fn(|axis| {
        std::array::from_fn(|offset| i64::from(base[axis].wrapping_add(offset as i32)))
    });
    let g0: [i64; 2] = std::array::from_fn(|x| mix(zoom.root.wrapping_add(quart[0][x])));
    let g1: [[i64; 2]; 2] = std::array::from_fn(|x| {
        std::array::from_fn(|y| mix(g0[x].wrapping_add(quart[1][y])))
    });
    std::array::from_fn(|corner| {
        let [xi, yi, zi] = corner_offsets(corner);
        let m2 = g1[xi][yi].wrapping_add(quart[2][zi]);
        let m3 = mix(m2).wrapping_add(quart[0][xi]);
        let m4 = mix(m3).wrapping_add(quart[1][yi]);
        let m5 = mix(m4).wrapping_add(quart[2][zi]);
        let m6 = mix(m5).wrapping_add(zoom.seed);
        let m7 = mix(m6).wrapping_add(zoom.seed);
        [m5, m6, m7]
    })
}

// No `Eq`/`Hash`: no caller anywhere hashes or Eq-bounds a zoom
// (grep-verified); `PartialEq`/`Debug` stay for this module's tests.
#[cfg(any(test, feature = "test-support"))]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BiomeZoom {
    seed: i64,
    /// `mix(seed)`, the mix chain's seed-only first state, cached
    /// at construction so a reused zoom does not re-mix it on
    /// every call (see `corner_mixed`). Derived from `seed`
    /// alone, so derived `PartialEq` still means "same seed".
    root: i64,
}
#[cfg(any(test, feature = "test-support"))]
impl BiomeZoom {
    /// Accepts the obfuscated biome seed, not the original world seed;
    /// passing a raw world seed here silently selects different quart
    /// corners than vanilla. Callers holding a raw world seed must run it
    /// through [`obfuscate_seed`] first, exactly once.
    #[must_use]
    pub const fn new(obfuscated_seed: i64) -> Self {
        Self {
            seed: obfuscated_seed,
            root: mix(obfuscated_seed),
        }
    }
    /// Zoom seeded from the raw world seed, obfuscating it exactly once.
    /// Demoted to test-only: zero production or vendored callers (every
    /// real caller already holds an obfuscated seed); kept so the
    /// obfuscate-exactly-once contract stays pinned by the tests below.
    #[cfg(test)]
    #[must_use]
    #[inline]
    pub fn from_world_seed(world_seed: i64) -> Self {
        Self::new(obfuscate_seed(world_seed))
    }
    /// Choose the closest of eight jittered quart corners, preserving vanilla's
    /// corner order, strict tie comparison and signed coordinate wrapping.
    ///
    /// Each corner re-derives its distance from a fresh six-step mix driven by
    /// the quart coordinate (the shared chain in `corner_mixed`).
    ///
    /// Distances are compared as integers: with fraction code
    /// `c = (block - 2) & 3` and fiddle index `k = (mixed >> 24) & 1023`, an
    /// axis difference is `(2560*c - 10240*offset + 9*(k - 512)) / 10240`, so
    /// the squared numerators sum to the f64 distance times `10240^2`.
    /// Unequal integer sums differ by at least `1/10240^2` in the distance,
    /// far above the f64 rounding error of a few ulps at these magnitudes,
    /// so their order is the f64 order; corners tied on the integer minimum
    /// (rare) fall back to the f64 evaluation below, preserving vanilla's
    /// rounding-based tie break exactly.
    #[must_use]
    #[inline]
    pub fn quart_at_block(self, block: BlockPos) -> [i32; 3] {
        let shifted = shifted_block(block);
        let base = zoom_base(shifted);
        // Per-axis local base for `zoom_integer_distance`, hoisted
        // out of the eight-corner scan (see its doc).
        let local = shifted.map(|v| i64::from(quart_local_axis(v)) * 2560 - 4608);
        let mixed = corner_mixed(self, base);
        // Hot path stores nothing per corner: the exact-tie fallback
        // below (rare) recomputes the integer distances to find the
        // tied corners, and the f64 fractions are likewise only
        // built on that path. The winning corner's quart cell is
        // constructed once at the end, not on every improvement.
        let mut selected = 0;
        let mut best = i64::MAX;
        let mut tied = false;
        for (corner, mixed) in mixed.iter().enumerate() {
            let distance = zoom_integer_distance(local, corner_offsets(corner), *mixed);
            if distance < best {
                best = distance;
                tied = false;
                selected = corner;
            } else if distance == best {
                tied = true;
            }
        }
        if tied {
            // Exact integer tie at the minimum: vanilla's f64 rounding
            // picks among these corners, so evaluate them as it does.
            let bases = zoom_delta_bases(zoom_fractions(shifted));
            let mut best_f64 = f64::INFINITY;
            for (corner, mixed) in mixed.iter().enumerate() {
                let offsets = corner_offsets(corner);
                if zoom_integer_distance(local, offsets, *mixed) == best {
                    let distance =
                        zoom_f64_distance_from_bases(bases, offsets, mixed.map(fiddle));
                    if best_f64 > distance {
                        best_f64 = distance;
                        selected = corner;
                    }
                }
            }
        }
        corner_quart(base, corner_offsets(selected))
    }
    /// The jitter `quart_at_block` adds to each of the eight corners of the
    /// shifted quart cell `base`, as `[x, y, z]` per corner in its corner
    /// order (x, then y, then z offset). `base` is the *shifted* cell
    /// `((block - 2) >> 2)` per axis (wrapping), not the block's own quart
    /// cell `block >> 2`: the two differ on every axis whose block
    /// coordinate mod 4 is 0 or 1, so pairing this jitter with the
    /// unshifted cell selects a different quart. With `select_corner`
    /// this one jitter gives `quart_at_block`'s choice for every block
    /// whose shifted position lies in `base` (shifted coordinate
    /// `4 * base..=4 * base + 3` per axis), which is the reuse the
    /// vendored surface-cell cache relies on.
    #[must_use]
    #[inline]
    pub fn corner_jitter(self, base: [i32; 3]) -> [[f64; 3]; 8] {
        corner_mixed(self, base).map(|mixed| mixed.map(fiddle))
    }
    /// The corner (index into `corner_jitter`) `quart_at_block` picks for
    /// `block`, where `jitter` must be the `corner_jitter` of `block`'s
    /// shifted cell `((block - 2) >> 2)` per axis — not of the block's
    /// own quart cell `block >> 2` (see `corner_jitter`; the shifted
    /// cell is the one `quart_at_block` zooms from, and a block is
    /// generally not inside it as a quart cell).
    ///
    /// The scan replaces the incumbent only on a strict `<`, starting
    /// from `INFINITY` with corner 0 as the default — the same scan
    /// shape as the straightforward reference formulation of
    /// `quart_at_block`. Seeding `best` with corner 0's own distance
    /// instead would let a NaN corner-0 distance poison the scan
    /// (every `distance < NaN` is false), so no finite later corner
    /// could ever win. With the `INFINITY` start a NaN corner never
    /// wins, the earliest finite corner does, and if no corner has
    /// all-finite deltas the corner-0 default stands. Finite jitter
    /// large enough that every squared distance overflows to
    /// infinity, or small enough that the winning squared distance
    /// underflows to zero or a subnormal, or collapses onto
    /// `MIN_POSITIVE` (distinct true distances on either side of
    /// it round to that one f64, so the earliest corner would win
    /// regardless of closeness, even over a later exact zero), is
    /// rescanned by exact integer comparison of the
    /// squared deltas (rescaling them into f64 would round again
    /// and collapse one-ulp differences the same way), so the true
    /// minimum still wins instead of that collapsed result. The
    /// same collapse happens at ordinary magnitudes — a true
    /// distance of `1 + 2^-54` rounds to the same f64 `1.0` as an
    /// exact `1`, so the earlier, strictly farther corner kept
    /// the win — so a runner-up within 32 ulps of the winning f64
    /// distance (far above the few-ulp rounding error of the
    /// distance itself, far below any gap real jitter produces)
    /// is rescanned exactly too, including within 32 ulps of
    /// `f64::MAX`, where that bound saturates at `INFINITY`
    /// instead of wrapping into a NaN bit pattern. That
    /// normal-scale rescan is skipped when every jitter
    /// component is exactly a vanilla fiddle value, as
    /// [`corner_jitter`] produces: there the near-tie is an
    /// exact integer-distance tie whose true-distance order can
    /// differ from the f64 order, and vanilla — like
    /// `quart_at_block`'s tie fallback — keeps the f64 winner,
    /// so rescanning selected a different quart on the split
    /// path than on the direct zoom. For jitter from
    /// [`corner_jitter`] (always finite, in `[-0.45, 0.45)`)
    /// this is therefore exactly the strict-`<` min-index scan,
    /// and the overflow/underflow rescans are unreachable.
    ///
    /// [`corner_jitter`]: BiomeZoom::corner_jitter
    #[must_use]
    #[inline]
    pub fn select_corner(block: BlockPos, jitter: &[[f64; 3]; 8]) -> usize {
        // Per-axis delta bases, hoisted out of the eight-corner
        // scan (see `zoom_delta_bases`); the exact rescan below
        // reuses them so it compares the identical deltas.
        let bases = zoom_delta_bases(zoom_fractions(shifted_block(block)));
        let mut selected = 0;
        let mut best = f64::INFINITY;
        // Smallest f64 distance among the non-winning corners
        // (NaN never counts): the near-tie rescan below needs to
        // know whether any runner-up collapsed onto `best`.
        let mut runner_up = f64::INFINITY;
        for (corner, jitter) in jitter.iter().enumerate() {
            let distance =
                zoom_f64_distance_from_bases(bases, corner_offsets(corner), *jitter);
            if distance < best {
                // The old incumbent is the new runner-up
                // outright: `runner_up >= best` holds throughout
                // (both start at `INFINITY`, a non-winning
                // distance only lowers `runner_up` to a value
                // still `>= best`, and NaN distances update
                // neither), so `runner_up.min(best)` always
                // evaluated to `best` — the f64 `min` (with its
                // NaN-handling branches) was pure waste on every
                // improvement of the scan.
                runner_up = best;
                best = distance;
                selected = corner;
            } else if distance < runner_up {
                runner_up = distance;
            }
        }
        // Near-tie test at ordinary magnitudes (see the doc
        // above): `best` is never negative or NaN here (it starts
        // at `INFINITY` and only a strictly smaller distance
        // replaces it) and `runner_up >= best` (see the scan),
        // so both bit patterns order like the values and the
        // runner-up is within 32 ulps exactly when the bit
        // patterns differ by at most 32. That includes the
        // `f64::MAX` edge with no saturation arithmetic on the
        // hot path: an overflowed runner-up (`INFINITY`, one
        // ulp past `MAX`, true distance just past `MAX`) can
        // still be truly closer than a winner whose true
        // distance rounds down to near `MAX`, and its bit
        // difference from such a `best` is at most 32 exactly
        // when the saturated bound below would include it;
        // `exact_min_corner` still rejects infinite deltas.
        // The bound value itself is only materialized inside
        // the rare rescan branch, as its prune bound, from the
        // same +32-ulp definition, so trigger and prune cannot
        // disagree at the edge.
        let near_tie = best > f64::MIN_POSITIVE
            && best.is_finite()
            && runner_up.to_bits() - best.to_bits() <= 32;
        // Vanilla fiddle-grid jitter keeps the strict scan on a
        // normal-scale near-tie (see the doc above and
        // `is_vanilla_fiddle_jitter`); the grid check runs only
        // when a near-tie actually occurred.
        let rescan_near_tie = near_tie && !is_vanilla_fiddle_jitter(jitter);
        if best == f64::INFINITY || best <= f64::MIN_POSITIVE || rescan_near_tie {
            // Either no finite distance won (every corner has a
            // NaN/infinite delta, so the corner-0 default stands,
            // or finite deltas squared past f64::MAX and overflowed
            // to infinity, hiding the true minimum behind that
            // default), or the winning squared distance underflowed
            // to zero or a subnormal, or collapsed onto
            // `MIN_POSITIVE` (a true distance just above it rounds
            // down to it, a true subnormal just below it rounds up
            // to it), where distinct true distances collapse to the
            // same f64 and the scan above kept the
            // earliest corner reaching that collapsed value, even
            // over a strictly closer later corner or a later exact
            // zero — or the runner-up merely landed within the
            // near-tie bound of an ordinary-magnitude `best`,
            // where the same rounding collapse can hide which of
            // the two is truly closer. Rescan by exact integer
            // comparison of the
            // squared deltas, as documented above: NaN/infinite
            // corners never win, an exact zero is the true minimum
            // outright, and exact ties keep the earliest corner.
            // One case needs no rescan: the scan's winner is an
            // exact zero (all deltas zero). It is then the
            // earliest true zero — an earlier exact zero would
            // have won the scan instead, and a later one cannot
            // replace it — so it is already the exact minimum,
            // and building eight 66-limb keys to re-derive that
            // (every call, for e.g. zero jitter at fraction 0)
            // is pure waste. A winner that merely underflowed
            // to zero has nonzero deltas and still rescans.
            let winner_is_exact_zero = best == 0.0
                && zoom_delta_from_bases(bases, corner_offsets(selected), jitter[selected])
                    .iter()
                    .all(|delta| *delta == 0.0);
            if !winner_is_exact_zero {
                let deltas: [[f64; 3]; 8] = std::array::from_fn(|corner| {
                    zoom_delta_from_bases(bases, corner_offsets(corner), jitter[corner])
                });
                // Derived from the deltas above on this rare
                // path, so the normal scan stores no per-corner
                // distances and the rescan does not recompute
                // the deltas: the z, y, x square sum over the
                // identical deltas is bit-identical to
                // `zoom_f64_distance_from_bases` for the same
                // corner.
                let distances: [f64; 8] = deltas.map(|delta| {
                    delta[2] * delta[2] + delta[1] * delta[1] + delta[0] * delta[0]
                });
                let prune_above = if best <= f64::MIN_POSITIVE {
                    Some(2.0 * f64::MIN_POSITIVE)
                } else if best.is_finite() {
                    // Near-tie rescan: corners past the bound are
                    // strictly farther (see `exact_min_corner`).
                    // The +32-ulp bound, saturated at `INFINITY`:
                    // within 32 ulps of `f64::MAX` the unsaturated
                    // pattern is NaN, which would prune every
                    // corner (including an overflowed runner-up
                    // that can still be truly closer) instead of
                    // none. Materialized only here, on the rare
                    // rescan path (see the near-tie test above).
                    Some(f64::from_bits(
                        best.to_bits()
                            .saturating_add(32)
                            .min(f64::INFINITY.to_bits()),
                    ))
                } else {
                    None
                };
                if let Some(corner) = exact_min_corner(&deltas, &distances, prune_above) {
                    selected = corner;
                }
            }
        }
        selected
    }
}

/// Quart-cell index of one block coordinate (vanilla
/// `QuartPos.fromBlock`): arithmetic shift, so block -1 is quart -1.
/// Single owner of the per-axis shift; the Bedrock scalar adapter
/// (`bedrock_quart_from_block`) calls this directly instead of
/// composing a dummy `[block, 0, 0]` position to reuse the vector form.
#[must_use]
#[inline]
pub const fn noise_quart_axis(block: i32) -> i32 {
    block >> 2
}
/// Block origin of one quart coordinate (vanilla `QuartPos.toBlock`):
/// wrapping shift, the inverse of [`noise_quart_axis`] on cell origins.
/// Quart inputs outside `[i32::MIN >> 2, i32::MAX >> 2]` wrap and
/// discard their high bits exactly like Java's `int << 2` — they do
/// not saturate (quart `1 << 29` is block `i32::MIN`, quart
/// `i32::MAX` is block `-4`); the End centre gate's chunk arithmetic
/// relies on that wrap, so do not "fix" it into a clamp. Single owner
/// of the per-axis shift for the Bedrock scalar adapter
/// (`bedrock_block_from_quart`); callers must not open-code
/// `quart << 2` / `quart * 4`.
#[must_use]
#[inline]
pub const fn block_from_quart_axis(quart: i32) -> i32 {
    quart.wrapping_shl(2)
}
/// Quart-cell origin of one block coordinate: [`block_from_quart_axis`]
/// of [`noise_quart_axis`], the scalar climate sampling point.
/// Clearing the two local bits is that composition in one operation
/// (arithmetic `>> 2` then wrapping `<< 2` restores every bit above
/// the local pair and zeroes the pair, sign included), so the
/// production climate/quart-origin callers pay one AND per axis
/// instead of a shift pair; identical at the i32 edges too
/// (`i32::MIN + 1` and `i32::MAX` both round down to their cell
/// origin, never wrap or saturate).
#[must_use]
#[inline]
pub const fn quart_origin_axis(block: i32) -> i32 {
    block & !3
}
/// Direct noise-biome lookup bypasses the eight-corner zoom: the stored
/// quart cell containing `block` (vanilla `QuartPos.fromBlock`).
/// Single vector owner (zoom base, [`quart_origin_at_block`], and
/// `live48::generator_structures` structure-start quart positions);
/// callers must not open-code `[block[0] >> 2, ..]`. Scalar callers
/// use [`noise_quart_axis`] per axis.
#[must_use]
#[inline]
pub const fn noise_quart_at_block(block: BlockPos) -> [i32; 3] {
    [
        noise_quart_axis(block.x),
        noise_quart_axis(block.y),
        noise_quart_axis(block.z),
    ]
}
/// Block origin of a quart cell (vanilla `QuartPos.toBlock`): the
/// wrapping inverse of `noise_quart_at_block` on cell origins.
/// Single owner for the shift, so production callers must not open-code
/// `quart << 2` / `quart * 4` (the adapter-local copy was deleted).
#[must_use]
#[inline]
pub const fn block_from_quart(quart: [i32; 3]) -> [i32; 3] {
    [
        block_from_quart_axis(quart[0]),
        block_from_quart_axis(quart[1]),
        block_from_quart_axis(quart[2]),
    ]
}
/// Quart-cell origin of the cell containing `block` (vanilla climate
/// sampling point `(qx<<2, qy<<2, qz<<2)`): [`quart_origin_axis`]
/// per axis (the [`block_from_quart`] of `noise_quart_at_block`
/// composition, one AND per axis instead of a shift pair).
/// Production callers must use it (via the Bedrock adapter) instead
/// of open-coding `(block >> 2) << 2` or `block.div_euclid(4) * 4`.
#[must_use]
#[inline]
pub const fn quart_origin_at_block(block: BlockPos) -> [i32; 3] {
    [
        quart_origin_axis(block.x),
        quart_origin_axis(block.y),
        quart_origin_axis(block.z),
    ]
}
#[cfg(any(test, feature = "test-support"))]
#[inline]
fn fiddle(seed: i64) -> f64 {
    fiddle_from_index(fiddle_index(seed))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The straightforward per-corner formulation, kept as the parity oracle
    /// for the prefix-shared implementation.
    fn reference(seed: i64, block: BlockPos) -> [i32; 3] {
        let shifted = [block.x, block.y, block.z].map(|v| v.wrapping_sub(2));
        let base = shifted.map(|v| v >> 2);
        let fractions = shifted.map(|v| f64::from(v & 3) / 4.);
        let mut selected = base;
        let mut best = f64::INFINITY;
        for corner in 0..8 {
            let offsets = [(corner >> 2) & 1, (corner >> 1) & 1, corner & 1];
            let quart: [i32; 3] = std::array::from_fn(|i| base[i].wrapping_add(offsets[i]));
            let delta: [f64; 3] = std::array::from_fn(|i| fractions[i] - f64::from(offsets[i]));
            let mut mixed = seed;
            for coordinate in quart.into_iter().cycle().take(6) {
                mixed = mixed
                    .wrapping_mul(
                        mixed
                            .wrapping_mul(6364136223846793005i64)
                            .wrapping_add(1442695040888963407i64),
                    )
                    .wrapping_add(i64::from(coordinate));
            }
            let x = delta[0] + fiddle(mixed);
            mixed = mixed
                .wrapping_mul(
                    mixed
                        .wrapping_mul(6364136223846793005i64)
                        .wrapping_add(1442695040888963407i64),
                )
                .wrapping_add(seed);
            let y = delta[1] + fiddle(mixed);
            mixed = mixed
                .wrapping_mul(
                    mixed
                        .wrapping_mul(6364136223846793005i64)
                        .wrapping_add(1442695040888963407i64),
                )
                .wrapping_add(seed);
            let z = delta[2] + fiddle(mixed);
            let distance = z * z + y * y + x * x;
            if best > distance {
                best = distance;
                selected = quart;
            }
        }
        selected
    }

    /// The module-private vector form behind `zoom_base` /
    /// `quart_origin_at_block` (Bedrock production calls the scalar
    /// `noise_quart_axis` via `bedrock_quart_from_block`): pin the y/z
    /// axes and the floor (not truncation) semantics for negative
    /// blocks — block -1 must be quart -1 on every axis, and each
    /// quart cell must contain its block (`4q <= block < 4q + 4`).
    #[test]
    fn noise_quart_at_block_floors_every_axis() {
        let cases = [
            (0, 0),
            (1, 0),
            (3, 0),
            (4, 1),
            (7, 1),
            (-1, -1),
            (-4, -1),
            (-5, -2),
            (i32::MAX, i32::MAX >> 2),
            (i32::MIN, i32::MIN >> 2),
        ];
        for (block, quart) in cases {
            assert_eq!(
                noise_quart_at_block(BlockPos::new(block, block, block)),
                [quart, quart, quart],
                "block {block}"
            );
        }
        // Distinct axes, so an axis permutation cannot pass unnoticed.
        assert_eq!(
            noise_quart_at_block(BlockPos::new(-1, 7, -5)),
            [-1, 1, -2]
        );
        for block in -65..65 {
            let [qx, qy, qz] = noise_quart_at_block(BlockPos::new(block, -block, block + 1));
            for (b, q) in [(block, qx), (-block, qy), (block + 1, qz)] {
                assert!(4 * q <= b && b < 4 * q + 4, "block {b} quart {q}");
            }
        }
    }

    /// The inverse pair production now routes through
    /// (`bedrock_block_from_quart` / `quart_origin`): origin is the
    /// cell's first block on every axis (negatives floor, never
    /// truncate toward zero), and `block_from_quart` wraps like
    /// vanilla's shift instead of panicking at the i32 edge.
    #[test]
    fn quart_origin_and_block_from_quart_invert_noise_quart() {
        // Const-context parity with `block_from_quart`: the whole
        // block<->quart pair must be usable in const items, not just
        // the inverse half.
        const ORIGIN: [i32; 3] = quart_origin_at_block(BlockPos::new(-1, 7, -5));
        const QUART: [i32; 3] = noise_quart_at_block(BlockPos::new(-1, 7, -5));
        assert_eq!(ORIGIN, [-4, 4, -8]);
        assert_eq!(QUART, [-1, 1, -2]);
        assert_eq!(
            quart_origin_at_block(BlockPos::new(-1, 7, -5)),
            [-4, 4, -8]
        );
        assert_eq!(block_from_quart([-1, 16, 2]), [-4, 64, 8]);
        assert_eq!(
            block_from_quart([i32::MAX >> 2, i32::MIN >> 2, 0]),
            [(i32::MAX >> 2) << 2, i32::MIN, 0]
        );
        for block in -65..65 {
            let pos = BlockPos::new(block, -block, block + 1);
            assert_eq!(
                quart_origin_at_block(pos),
                block_from_quart(noise_quart_at_block(pos)),
                "block {block}"
            );
            // Origin is inside the same quart cell as the block.
            let [ox, oy, oz] = quart_origin_at_block(pos);
            assert_eq!(
                noise_quart_at_block(BlockPos::new(ox, oy, oz)),
                noise_quart_at_block(pos),
                "block {block}"
            );
        }
    }

    /// The scalar axis helpers are the Bedrock production entry
    /// (`bedrock_quart_from_block` / `bedrock_block_from_quart` call
    /// them directly), so they must agree with the vector forms on
    /// every axis, floor negatives, wrap at the i32 edge, and stay
    /// const-usable like the vector pair.
    #[test]
    fn scalar_axis_helpers_match_vector_forms() {
        const Q: i32 = noise_quart_axis(-1);
        const B: i32 = block_from_quart_axis(-1);
        const O: i32 = quart_origin_axis(-5);
        assert_eq!((Q, B, O), (-1, -4, -8));
        for block in [
            -65,
            -5,
            -4,
            -1,
            0,
            1,
            3,
            4,
            7,
            64,
            i32::MAX,
            i32::MAX - 1,
            i32::MIN,
            i32::MIN + 1,
            i32::MIN + 3,
        ] {
            let pos = BlockPos::new(block, block, block);
            assert_eq!(noise_quart_axis(block), noise_quart_at_block(pos)[0]);
            assert_eq!(quart_origin_axis(block), quart_origin_at_block(pos)[0]);
            assert_eq!(
                block_from_quart_axis(noise_quart_axis(block)),
                quart_origin_axis(block)
            );
        }
        for quart in [-2, -1, 0, 1, 16, i32::MAX >> 2, i32::MIN >> 2] {
            assert_eq!(
                block_from_quart_axis(quart),
                block_from_quart([quart, 0, 0])[0]
            );
        }
        // Chunk-local cave-quart indices (worldgen callers above):
        // every local coordinate 0..16 lands in quart local/4.
        for local in 0..16 {
            assert_eq!(noise_quart_axis(local), local / 4, "local {local}");
        }
        // Chunk-local cave-quart fill origins (worldgen callers
        // above): quart column/row 0..4 starts at block quart*4,
        // the exact values the deleted `(qx * 4) as i32` /
        // `lyq * 4` duplicates produced.
        for quart in 0..4 {
            assert_eq!(block_from_quart_axis(quart), quart * 4, "quart {quart}");
        }
        // Zoom local code: low bits of the shifted coordinate, so
        // negatives wrap into 0..4 (shifted -1 is local 3) and the
        // origin + local reconstructs the shifted coordinate.
        for shifted in -65..65 {
            let local = quart_local_axis(shifted);
            assert!((0..4).contains(&local), "shifted {shifted}");
            assert_eq!(quart_origin_axis(shifted) + local, shifted);
        }
        assert_eq!(zoom_fractions([-1, 0, 7]), [0.75, 0.0, 0.75]);
    }

    /// The hoisted local base (`local * 2560 - 4608`) and folded
    /// fiddle term in `zoom_integer_distance` must reproduce the
    /// unfolded per-axis delta `local * 2560 - offset * 10240 +
    /// 9 * (k - 512)` exactly for every local code and corner
    /// offset, at the fiddle-index edges and centre — a sign or
    /// constant slip there would silently re-pick zoom corners.
    #[test]
    fn zoom_integer_distance_local_base_matches_unfolded_delta() {
        for local in 0..4i64 {
            for offset in 0..2usize {
                for k in [0i64, 1, 511, 512, 513, 1022, 1023] {
                    let delta = local * 2560 - offset as i64 * 10240 + 9 * (k - 512);
                    assert_eq!(
                        zoom_integer_distance(
                            [local * 2560 - 4608; 3],
                            [offset; 3],
                            [k << 24; 3]
                        ),
                        3 * delta * delta,
                        "local {local} offset {offset} k {k}"
                    );
                }
            }
        }
    }

    /// The hoisted delta bases (`fraction - offset` per axis and
    /// offset, computed once per block instead of once per
    /// corner axis in `select_corner`'s scan) must reproduce the
    /// unfolded vanilla delta `fraction - offset + jitter` and
    /// its z, y, x squared sum bit for bit — a base built as
    /// `fraction` alone for offset 0, or a reassociated
    /// `fraction + (jitter - offset)`, would change exact-tie
    /// rounding and the exact rescan's deltas. Covers every
    /// fraction code `zoom_fractions` produces, arbitrary
    /// fractions, and jitter from the fiddle edges through
    /// subnormal, overflow-scale, infinite and NaN values.
    #[test]
    fn zoom_delta_bases_match_unfolded_delta_and_distance() {
        let fractions_list = [
            [0.0, 0.25, 0.5],
            [0.75, 0.5, 0.25],
            [0.75, 0.75, 0.75],
            [-0.0, 1.5, -2.25],
            [f64::INFINITY, f64::NEG_INFINITY, 0.5],
            [f64::NAN, 0.25, 0.75],
        ];
        let jitter_list = [
            [0.0, -0.0, fiddle_from_index(0)],
            [fiddle_from_index(1023), 1.0, -1.0],
            [1.0e200, 1.0e-200, f64::from_bits(1)],
            [f64::MAX, f64::INFINITY, f64::NEG_INFINITY],
            [f64::NAN, 0.0, 0.25],
        ];
        for fractions in fractions_list {
            let bases = zoom_delta_bases(fractions);
            for axis in 0..3 {
                for offset in 0..2usize {
                    let expected = fractions[axis] - offset as f64;
                    assert!(
                        bases[axis][offset].to_bits() == expected.to_bits()
                            || (bases[axis][offset].is_nan() && expected.is_nan()),
                        "fractions {fractions:?} axis {axis} offset {offset}"
                    );
                }
            }
            for jitter in jitter_list {
                for corner in 0..8 {
                    let offsets = corner_offsets(corner);
                    let expected: [f64; 3] = std::array::from_fn(|axis| {
                        fractions[axis] - offsets[axis] as f64 + jitter[axis]
                    });
                    let expected_distance = expected[2] * expected[2]
                        + expected[1] * expected[1]
                        + expected[0] * expected[0];
                    for (label, delta, distance) in [
                        (
                            "bases",
                            zoom_delta_from_bases(bases, offsets, jitter),
                            zoom_f64_distance_from_bases(bases, offsets, jitter),
                        ),
                        (
                            "wrapper",
                            zoom_delta(fractions, offsets, jitter),
                            zoom_f64_distance(fractions, offsets, jitter),
                        ),
                    ] {
                        for axis in 0..3 {
                            assert!(
                                delta[axis].to_bits() == expected[axis].to_bits()
                                    || (delta[axis].is_nan()
                                        && expected[axis].is_nan()),
                                "{label} fractions {fractions:?} jitter \
                                 {jitter:?} corner {corner} axis {axis}"
                            );
                        }
                        assert!(
                            distance.to_bits() == expected_distance.to_bits()
                                || (distance.is_nan()
                                    && expected_distance.is_nan()),
                            "{label} fractions {fractions:?} jitter \
                             {jitter:?} corner {corner}"
                        );
                    }
                }
            }
        }
    }

    /// Continuous-position quart lookup is the fixture's composition
    /// of the two single owners (`jmath::floor_i32` then
    /// [`noise_quart_axis`] per axis), not a helper in this module:
    /// Java floors each double to a saturating int (NaN becomes
    /// zero) before shifting, so -0.5 floors to block -1 (quart -1,
    /// not 0) and out-of-range magnitudes saturate before the shift
    /// instead of wrapping.
    #[test]
    fn position_quart_composition_floors_saturates_and_zeroes_nan() {
        let quart_at_position =
            |position: [f64; 3]| position.map(|v| noise_quart_axis(crate::jmath::floor_i32(v)));
        assert_eq!(quart_at_position([0.0, 3.9, 4.0]), [0, 0, 1]);
        assert_eq!(quart_at_position([-0.5, -4.0, -4.1]), [-1, -1, -2]);
        assert_eq!(quart_at_position([f64::NAN, f64::NAN, 7.0]), [0, 0, 1]);
        assert_eq!(
            quart_at_position([f64::INFINITY, f64::NEG_INFINITY, 1e30]),
            [i32::MAX >> 2, i32::MIN >> 2, i32::MAX >> 2]
        );
    }

    /// Known-answer pin for [`obfuscate_seed`]: the only other test
    /// touching it (`from_world_seed_obfuscates_exactly_once`) is
    /// tautological and would pass with any hash/endianness, so a
    /// seed_hash regression (e.g. big-endian input or output, which
    /// silently re-seeds every vendored zoom corner) was uncaught.
    /// Expected values computed independently as SHA-256 of the
    /// little-endian seed bytes, first eight digest bytes read
    /// little-endian (vanilla `BiomeManager.obfuscateSeed`, the
    /// fixture oracle's `s` operation).
    #[test]
    fn obfuscate_seed_matches_known_answers() {
        let cases = [
            (0, 8_794_265_229_978_523_055),
            (1, -6_467_378_160_175_308_932),
            (42, -4_111_196_313_959_201_555),
            (-1, 6_759_447_113_877_070_610),
            (i64::MIN, 6_374_347_445_474_471_398),
            (i64::MAX, 7_179_146_226_492_139_882),
            (1_234_567_890_123_456_789, 7_890_956_078_138_091_352),
        ];
        for (seed, expected) in cases {
            assert_eq!(obfuscate_seed(seed), expected, "seed {seed}");
        }
    }

    /// Known-answer pin for the zoom itself: `reference` above is a
    /// second formulation of the same spec reading, so parity with
    /// it cannot catch a shared misreading (corner order, mix-chain
    /// salt order, fiddle scaling) -- the same tautology gap the
    /// `obfuscate_seed` known answers closed. Expected quart cells,
    /// corner indices and corner jitters below were computed
    /// independently from vanilla `BiomeManager.getBiome` /
    /// `getFiddle` arithmetic (shift by -2, quart floor, six-step
    /// LCG salted x/y/z/x/y/z, then seed-salted fiddles, strict-`<`
    /// corner scan in x/y/z bit order), not by running this module.
    /// The fourth seed is `obfuscate_seed(0)`'s known answer above,
    /// pinning the obfuscate-then-zoom chain end to end.
    #[test]
    fn zoom_matches_known_answers() {
        // (seed, block, selected quart, corner, jitter[0], jitter[7])
        let cases: [(i64, [i32; 3], [i32; 3], usize, [f64; 3], [f64; 3]); 5] = [
            (
                0,
                [0, 64, 0],
                [0, 16, -1],
                6,
                [0.08173828125, -0.15732421875, 0.42890625],
                [0.15556640625, -0.24345703125, 0.10986328125],
            ),
            (
                42,
                [13, 70, -7],
                [3, 17, -2],
                5,
                [-0.09755859375, 0.11777343750000001, -0.20126953125],
                [0.19248046875, 0.21181640625, -0.2232421875],
            ),
            (
                -1,
                [-100, 10, 55],
                [-25, 2, 13],
                4,
                [0.11337890625000001, -0.25576171875000003, 0.3427734375],
                [-0.18984375, -0.23466796875, -0.018457031250000002],
            ),
            (
                8_794_265_229_978_523_055,
                [1000, 64, -1000],
                [250, 15, -250],
                5,
                [0.12392578125, -0.1248046875, 0.3849609375],
                [0.07734375, 0.01318359375, -0.15380859375],
            ),
            (
                42,
                [-1, -1, -1],
                [-1, 0, -1],
                2,
                [0.34013671875, 0.44208984375, 0.0861328125],
                [-0.225, 0.04921875, 0.19599609375000002],
            ),
        ];
        for (seed, block, selected, corner, jitter0, jitter7) in cases {
            let zoom = BiomeZoom::new(seed);
            let pos = BlockPos::new(block[0], block[1], block[2]);
            assert_eq!(zoom.quart_at_block(pos), selected, "seed {seed} at {block:?}");
            let base = zoom_base(shifted_block(pos));
            let jitter = zoom.corner_jitter(base);
            assert_eq!(jitter[0], jitter0, "seed {seed} at {block:?} corner 0");
            assert_eq!(jitter[7], jitter7, "seed {seed} at {block:?} corner 7");
            assert_eq!(
                BiomeZoom::select_corner(pos, &jitter),
                corner,
                "seed {seed} at {block:?}"
            );
            assert_eq!(corner_quart(base, corner_offsets(corner)), selected);
        }
    }

    /// Exact integer tie at the minimum: the sampled parity test
    /// above is not guaranteed to ever enter `quart_at_block`'s
    /// f64 tie fallback (ties are rare — this case was found by
    /// brute-force search over seeds/blocks, then verified with
    /// independent vanilla arithmetic), so a broken fallback
    /// (e.g. `>=` keeping the later corner, or selecting by a
    /// stale `best`) would pass every other non-ignored test.
    /// Seed 136 at block [-4, 2, 0]: corners 4 and 5 tie on the
    /// integer distance 19_691_642 and on the f64 distance
    /// 0.187794132232666, so vanilla's strict `<` keeps the
    /// earlier corner 4, quart [-1, 0, -1]; the split
    /// `corner_jitter`/`select_corner` path must agree.
    #[test]
    fn zoom_exact_integer_tie_keeps_earliest_corner() {
        let seed = 136;
        let block = BlockPos::new(-4, 2, 0);
        let zoom = BiomeZoom::new(seed);
        let shifted = shifted_block(block);
        let base = zoom_base(shifted);
        assert_eq!(base, [-2, 0, -1]);
        let local = shifted.map(|v| i64::from(quart_local_axis(v)) * 2560 - 4608);
        let mixed = corner_mixed(zoom, base);
        let distances: [i64; 8] = std::array::from_fn(|corner| {
            zoom_integer_distance(local, corner_offsets(corner), mixed[corner])
        });
        assert_eq!(distances[4], 19_691_642);
        assert_eq!(distances[5], distances[4]);
        assert_eq!(distances.iter().filter(|&&d| d == distances[4]).count(), 2);
        assert!(distances.iter().all(|&d| d >= distances[4]));
        // The f64 evaluation ties too, so the earliest tied corner
        // wins on both the direct and the split path.
        let fractions = zoom_fractions(shifted);
        let f64_of = |corner: usize| {
            zoom_f64_distance(
                fractions,
                corner_offsets(corner),
                mixed[corner].map(fiddle),
            )
        };
        assert_eq!(f64_of(4), f64_of(5));
        assert_eq!(zoom.quart_at_block(block), [-1, 0, -1]);
        assert_eq!(zoom.quart_at_block(block), reference(seed, block));
        let jitter = zoom.corner_jitter(base);
        assert_eq!(BiomeZoom::select_corner(block, &jitter), 4);
    }

    /// Split/direct disagreement on an integer tie whose true
    /// order differs from the f64 order: `select_corner`'s
    /// normal-scale near-tie exact rescan picked the truly
    /// closest corner, while `quart_at_block` (and vanilla)
    /// keep the f64-rounding winner, so the cached-jitter path
    /// selected a different quart than the direct zoom. Both
    /// cases were found by brute-force search and verified with
    /// exact rational arithmetic on the f64 deltas. Seed 981 at
    /// block [286, 63, 292]: corners 2 and 3 tie on integer
    /// distance 45_023_698, corner 2's f64 distance is one ulp
    /// smaller, but corner 3's true distance is smaller.
    /// Seed 1607 at block [180, 68, 245]: corners 3 and 7 tie
    /// on integer distance 31_319_235 and on the f64 distance,
    /// but corner 7's true distance is smaller. Vanilla keeps
    /// corners 2 and 3 respectively on both paths; off-grid
    /// jitter keeps the exact rescan (pinned by
    /// `select_corner_rescans_normal_scale_rounding_collapse`).
    #[test]
    fn select_corner_vanilla_jitter_tie_matches_direct_zoom() {
        // (seed, block, base, tied corners, integer distance,
        // vanilla corner, vanilla quart)
        let cases: [(i64, [i32; 3], [i32; 3], [usize; 2], i64, usize, [i32; 3]); 2] = [
            (
                981,
                [286, 63, 292],
                [71, 15, 72],
                [2, 3],
                45_023_698,
                2,
                [71, 16, 72],
            ),
            (
                1607,
                [180, 68, 245],
                [44, 16, 60],
                [3, 7],
                31_319_235,
                3,
                [44, 17, 61],
            ),
        ];
        for (seed, block, base, tied, integer_distance, corner, quart) in cases {
            let zoom = BiomeZoom::new(seed);
            let pos = BlockPos::new(block[0], block[1], block[2]);
            let shifted = shifted_block(pos);
            assert_eq!(zoom_base(shifted), base, "seed {seed}");
            let local = shifted.map(|v| i64::from(quart_local_axis(v)) * 2560 - 4608);
            let mixed = corner_mixed(zoom, base);
            let distances: [i64; 8] = std::array::from_fn(|corner| {
                zoom_integer_distance(local, corner_offsets(corner), mixed[corner])
            });
            assert_eq!(distances[tied[0]], integer_distance, "seed {seed}");
            assert_eq!(distances[tied[1]], integer_distance, "seed {seed}");
            assert!(
                distances.iter().all(|&d| d >= integer_distance),
                "seed {seed}"
            );
            assert_eq!(
                distances.iter().filter(|&&d| d == integer_distance).count(),
                2,
                "seed {seed}"
            );
            let jitter = zoom.corner_jitter(base);
            assert!(is_vanilla_fiddle_jitter(&jitter), "seed {seed}");
            // The f64 scan winner is the vanilla corner; the
            // exact rescan used to override it with the later
            // tied corner.
            let fractions = zoom_fractions(shifted);
            let f64_of = |corner: usize| {
                zoom_f64_distance(fractions, corner_offsets(corner), jitter[corner])
            };
            assert!(f64_of(tied[0]) <= f64_of(tied[1]), "seed {seed}");
            assert_eq!(zoom.quart_at_block(pos), quart, "seed {seed}");
            assert_eq!(
                zoom.quart_at_block(pos),
                reference(seed, pos),
                "seed {seed}"
            );
            assert_eq!(
                BiomeZoom::select_corner(pos, &jitter),
                corner,
                "seed {seed}"
            );
            assert_eq!(
                corner_quart(base, corner_offsets(corner)),
                quart,
                "seed {seed}"
            );
        }
        // Grid recognition is exact: every fiddle value passes,
        // and a one-ulp perturbation of any component fails, so
        // off-grid jitter still reaches the exact rescan. The
        // same sweep pins the cheaper fiddle evaluation and the
        // multiplication-based candidate inversion above: the
        // returned bits must equal the vanilla formula's for
        // every index (folding `0.9 / 1024` into one constant
        // would break most of them), and recognition passing
        // for every index proves the candidate lands on the
        // true index (within the checked neighbours) for every
        // vanilla value.
        for index in 0..1024i64 {
            assert_eq!(
                fiddle_from_index(index).to_bits(),
                ((index as f64 / 1024. - 0.5) * 0.9).to_bits(),
                "index {index}"
            );
            let jitter = [[fiddle_from_index(index); 3]; 8];
            assert!(is_vanilla_fiddle_jitter(&jitter), "index {index}");
        }
        let mut jitter = [[fiddle_from_index(512); 3]; 8];
        jitter[7][2] = f64::from_bits(jitter[7][2].to_bits() + 1);
        assert!(!is_vanilla_fiddle_jitter(&jitter));
        jitter[7][2] = 0.45;
        assert!(!is_vanilla_fiddle_jitter(&jitter));
    }

    /// Regression for the candidate-first grid check: the edge
    /// indices 0 and 1023 (whose left/right neighbour is out of
    /// grid) and a jitter mixing every region of the grid must
    /// still be recognised as vanilla, while a one-ulp step off
    /// either edge value must still be rejected — checking the
    /// candidate before its neighbours must not change which
    /// values pass, only how many grid evaluations a pass costs.
    #[test]
    fn vanilla_fiddle_grid_check_keeps_edge_indices_exact() {
        for index in [0, 1, 511, 512, 1022, 1023] {
            let jitter = [[fiddle_from_index(index); 3]; 8];
            assert!(is_vanilla_fiddle_jitter(&jitter), "index {index}");
            let mut off_grid = jitter;
            let edge = off_grid[0][0];
            off_grid[0][0] = f64::from_bits(edge.to_bits() + 1);
            assert!(
                !is_vanilla_fiddle_jitter(&off_grid),
                "index {index} + 1 ulp"
            );
        }
        let mixed: [[f64; 3]; 8] =
            std::array::from_fn(|corner| [0, 341, 1023].map(|step| {
                fiddle_from_index(((corner * 128 + step) % 1024) as i64)
            }));
        assert!(is_vanilla_fiddle_jitter(&mixed));
    }

    /// Regression for the biased truncating candidate index: the
    /// unbiased inversion lands `2^-44` below the true index for
    /// some vanilla values, so it needed a per-component
    /// `round()`; the `1e-9` bias must make truncation land
    /// exactly on the true index for every index (the first
    /// checked candidate, so all-vanilla jitter still costs one
    /// grid evaluation per component), without admitting any
    /// off-grid value — one ulp either side of every grid value
    /// and every midpoint between adjacent grid values must
    /// still be rejected, exactly as under the rounding form.
    #[test]
    fn fiddle_candidate_index_truncates_onto_every_grid_index() {
        for index in 0..1024i64 {
            let value = fiddle_from_index(index);
            assert_eq!(
                fiddle_candidate_index(value),
                index,
                "index {index} value {value}"
            );
            assert!(
                is_vanilla_fiddle_jitter(&[[value; 3]; 8]),
                "index {index}"
            );
            let up = if value >= 0.0 {
                f64::from_bits(value.to_bits() + 1)
            } else {
                f64::from_bits(value.to_bits() - 1)
            };
            let down = if value > 0.0 {
                f64::from_bits(value.to_bits() - 1)
            } else if value < 0.0 {
                f64::from_bits(value.to_bits() + 1)
            } else {
                -f64::from_bits(1)
            };
            for off_grid in [up, down] {
                assert!(
                    !is_vanilla_fiddle_jitter(&[[off_grid; 3]; 8]),
                    "index {index} off-grid {off_grid}"
                );
            }
            if index < 1023 {
                let midpoint = (value + fiddle_from_index(index + 1)) / 2.;
                assert!(
                    !is_vanilla_fiddle_jitter(&[[midpoint; 3]; 8]),
                    "index {index} midpoint {midpoint}"
                );
            }
        }
    }

    /// Overflow-quart wrap was unpinned: the scalar/vector tests
    /// above stop at `i32::MAX >> 2`, but the production End centre
    /// gate (`live48/biome_source.rs::end_is_centre_quart`) feeds
    /// [`block_from_quart`] quart cells past that range and reads
    /// the wrapped block back (`quart[1] << 2` in its own tests:
    /// quart `1 << 29` wraps to block `i32::MIN`, quart `i32::MAX`
    /// to block `-4`). Java `QuartPos.toBlock` is a plain `int << 2`,
    /// so high bits are discarded, never saturated; a clamp here
    /// would move far-out End quarts into the centre circle.
    #[test]
    fn block_from_quart_wraps_overflow_quart_like_java() {
        const WRAPPED: i32 = block_from_quart_axis(1 << 29);
        assert_eq!(WRAPPED, i32::MIN);
        let cases = [
            (1 << 29, i32::MIN),
            ((1 << 29) - 1, i32::MAX - 3),
            (i32::MAX, -4),
            (i32::MIN, 0),
            (-(1 << 29), i32::MIN),
            ((i32::MIN >> 2) - 1, i32::MAX - 3),
        ];
        for (quart, block) in cases {
            assert_eq!(block_from_quart_axis(quart), block, "quart {quart}");
            assert_eq!(
                block_from_quart([quart, quart, quart]),
                [block, block, block],
                "quart {quart}"
            );
        }
        // The origin pair at the block extremes: origin stays in the
        // block's own cell and never wraps past the i32 edge.
        const ORIGIN_MAX: i32 = quart_origin_axis(i32::MAX);
        const ORIGIN_MIN: i32 = quart_origin_axis(i32::MIN);
        assert_eq!(ORIGIN_MAX, i32::MAX - 3);
        assert_eq!(ORIGIN_MIN, i32::MIN);
    }

    #[test]
    fn from_world_seed_obfuscates_exactly_once() {
        assert_eq!(
            BiomeZoom::from_world_seed(42),
            BiomeZoom::new(obfuscate_seed(42))
        );
    }

    /// Regression for the cached `root = mix(seed)`: a zoom reused
    /// across many cells (and interleaved with another seed's
    /// zoom) must produce bit-identical jitter and the same quart
    /// as a freshly constructed zoom and as the straightforward
    /// reference, for extreme seeds and wrapping bases too — a
    /// stale, shared, or wrong-seed root would desync every
    /// corner. Construction must also stay const-usable.
    #[test]
    fn reused_zoom_cached_root_matches_fresh_zoom_and_reference() {
        const ZOOM: BiomeZoom = BiomeZoom::new(42);
        assert_eq!(ZOOM, BiomeZoom::new(42));
        let blocks = [
            BlockPos::new(0, 0, 0),
            BlockPos::new(-4, 2, 0),
            BlockPos::new(286, 63, 292),
            BlockPos::new(i32::MIN, -1, i32::MAX),
            BlockPos::new(i32::MAX, i32::MIN + 1, -5),
        ];
        let bases = [
            [0, 0, 0],
            [-2, 0, -1],
            [i32::MAX, i32::MIN, -1],
            [i32::MIN, i32::MAX, 16],
        ];
        for seed in [0, 1, -1, 42, i64::MIN, i64::MAX, 0x0123_4567_89ab_cdef] {
            let zoom = BiomeZoom::new(seed);
            let other = BiomeZoom::new(seed.wrapping_add(1));
            for block in blocks {
                // Interleave the other seed so a shared/global
                // root cache could not pass unnoticed.
                let _ = other.quart_at_block(block);
                assert_eq!(
                    zoom.quart_at_block(block),
                    BiomeZoom::new(seed).quart_at_block(block),
                    "seed {seed} at {block:?}"
                );
                assert_eq!(
                    zoom.quart_at_block(block),
                    reference(seed, block),
                    "seed {seed} at {block:?}"
                );
            }
            for base in bases {
                let _ = other.corner_jitter(base);
                let jitter_bits = |zoom: BiomeZoom| {
                    zoom.corner_jitter(base)
                        .map(|corner| corner.map(f64::to_bits))
                };
                assert_eq!(
                    jitter_bits(zoom),
                    jitter_bits(BiomeZoom::new(seed)),
                    "seed {seed} base {base:?}"
                );
            }
        }
    }

    /// Non-ignored sampled parity: both exhaustive zoom tests below are
    /// `#[ignore = "daily"]`, so a normal TEST run never exercised the
    /// optimized integer-distance `quart_at_block` (or the
    /// `corner_jitter`/`select_corner` split its vendored callers use)
    /// against the straightforward reference. This deterministic sample
    /// (extremes plus an LCG sweep over the full i32 range, so sign,
    /// fraction-code and wrapping paths all occur) runs in every
    /// snapshot check; the daily tests remain the exhaustive proof.
    #[test]
    fn zoom_matches_reference_sampled() {
        let extremes = [
            i32::MIN,
            i32::MIN + 1,
            -5,
            -1,
            0,
            1,
            3,
            4,
            i32::MAX - 1,
            i32::MAX,
        ];
        for &seed in &[0i64, -1, i64::MIN, 0x0123_4567_89ab_cdef] {
            let zoom = BiomeZoom::new(seed);
            let mut state = seed as u64 ^ 0x9e37_79b9_7f4a_7c15;
            let mut next = move || {
                state = state
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                (state >> 32) as i32
            };
            let sampled = (0..512).map(|_| BlockPos::new(next(), next(), next()));
            let edged = extremes
                .iter()
                .flat_map(|&x| extremes.iter().map(move |&y| BlockPos::new(x, y, x ^ y)));
            for block in sampled.chain(edged) {
                let expected = reference(seed, block);
                assert_eq!(
                    zoom.quart_at_block(block),
                    expected,
                    "seed {seed} at {block:?}"
                );
                let base = zoom_base(shifted_block(block));
                let corner = BiomeZoom::select_corner(block, &zoom.corner_jitter(base));
                let quart = corner_quart(base, corner_offsets(corner));
                assert_eq!(quart, expected, "jitter seed {seed} at {block:?}");
            }
        }
    }

    /// `select_corner`'s strict tie break and the fiddle range were
    /// unpinned: at shifted fraction 0.5 on every axis with zero
    /// jitter all eight corners are equidistant, so vanilla's strict
    /// `<` keeps the earliest corner (0); and every `corner_jitter`
    /// component is `((k/1024) - 0.5) * 0.9` for k in 0..1024, i.e.
    /// in [-0.45, 0.45), never reaching +0.45.
    #[test]
    fn select_corner_tie_keeps_earliest_and_jitter_is_bounded() {
        assert_eq!(
            BiomeZoom::select_corner(BlockPos::new(4, 4, 4), &[[0.0; 3]; 8]),
            0
        );
        // The shared corner/distance owners both paths now route
        // through: corner quart wraps at the i32 edge like vanilla,
        // and the f64 distance is the plain squared delta sum.
        assert_eq!(
            corner_quart([i32::MAX, -1, 7], corner_offsets(7)),
            [i32::MIN, 0, 8]
        );
        assert_eq!(
            zoom_f64_distance([0.5, 0.25, 0.0], corner_offsets(0), [0.0; 3]),
            0.3125
        );
        // Single-owner pins: the zoom shift wraps, its base is the
        // production quart lookup, and the integer distance's fiddle
        // term is exactly `fiddle` scaled by 10240 (up to f64
        // rounding of the 0.9 factor) for every index.
        assert_eq!(
            shifted_block(BlockPos::new(i32::MIN, 2, -1)),
            [i32::MAX - 1, 0, -3]
        );
        assert_eq!(
            zoom_base([-1, 7, -5]),
            noise_quart_at_block(BlockPos::new(-1, 7, -5))
        );
        for k in 0..1024i64 {
            let mixed = k << 24;
            assert_eq!(fiddle_index(mixed), k);
            assert_eq!(fiddle_index(mixed | -1i64 << 34), k);
            let scaled = fiddle(mixed) * 10240.;
            assert!((scaled - (9 * (k - 512)) as f64).abs() < 1e-9, "k {k}");
        }
        for seed in [0i64, -1, i64::MIN, 42] {
            let jitter = BiomeZoom::new(seed).corner_jitter([-3, 16, 7]);
            for corner in jitter {
                for component in corner {
                    assert!(
                        (-0.450_000_1..0.45).contains(&component),
                        "seed {seed} jitter {component}"
                    );
                }
            }
        }
    }

    /// `select_corner` must start from `INFINITY` with corner 0 as
    /// the default (the reference formulation's scan shape), not seed
    /// `best` with corner 0's distance: the two agree for the finite
    /// bounded jitter `corner_jitter` produces, but a NaN corner-0
    /// distance seeded into `best` poisons the scan — every
    /// `distance < NaN` is false, so the earliest finite corner
    /// could never win. An infinite corner-0 distance yields to any
    /// finite corner in both scans, and when no corner has
    /// all-finite deltas the corner-0 default stands.
    #[test]
    fn select_corner_is_vanilla_min_scan_for_non_finite_jitter() {
        // Shifted fractions 0.5 on every axis; zero jitter makes all
        // eight corners equidistant, so only the scan rule decides.
        let block = BlockPos::new(4, 4, 4);
        let mut jitter = [[0.0; 3]; 8];
        jitter[0] = [f64::NAN; 3];
        assert_eq!(BiomeZoom::select_corner(block, &jitter), 1);
        assert_eq!(BiomeZoom::select_corner(block, &[[f64::NAN; 3]; 8]), 0);
        // No finite distance at all (NaN corner 0, infinite rest, or
        // every corner infinite): the corner-0 default stands.
        let mut jitter = [[f64::INFINITY, 0.0, 0.0]; 8];
        jitter[0] = [f64::NAN; 3];
        assert_eq!(BiomeZoom::select_corner(block, &jitter), 0);
        assert_eq!(
            BiomeZoom::select_corner(block, &[[f64::INFINITY, 0.0, 0.0]; 8]),
            0
        );
        // NaN in a later corner never replaces a finite best.
        let mut jitter = [[0.0; 3]; 8];
        jitter[1] = [f64::NAN; 3];
        assert_eq!(BiomeZoom::select_corner(block, &jitter), 0);
        // Infinite corner-0 distance yields to the earliest finite
        // corner (all zero-jitter corners tie, so corner 1).
        let mut jitter = [[0.0; 3]; 8];
        jitter[0] = [f64::INFINITY, 0.0, 0.0];
        assert_eq!(BiomeZoom::select_corner(block, &jitter), 1);
        // Valid jitter is unaffected: the split path still agrees
        // with the direct zoom (also sampled exhaustively above).
        let zoom = BiomeZoom::new(42);
        let base = zoom_base(shifted_block(block));
        assert_eq!(
            corner_quart(
                base,
                corner_offsets(BiomeZoom::select_corner(block, &zoom.corner_jitter(base)))
            ),
            zoom.quart_at_block(block)
        );
    }

    /// Finite jitter past the squared-distance overflow point:
    /// every direct distance is infinite, so the plain scan left
    /// the corner-0 default standing even when a later corner is
    /// strictly closest. The exact rescan must pick the true
    /// minimum, keep exact ties on the earliest finite corner, and
    /// still never let a NaN/infinite corner win over a finite one.
    #[test]
    fn select_corner_rescans_finite_jitter_past_distance_overflow() {
        // Shifted fractions 0.5 on every axis; the huge x jitter
        // dominates every corner's distance.
        let block = BlockPos::new(4, 4, 4);
        let mut jitter = [[3.0e200, 0.0, 0.0]; 8];
        jitter[0] = [2.0e200, 0.0, 0.0];
        jitter[1] = [1.0e200, 0.0, 0.0];
        // Precondition: the direct f64 distances really do overflow.
        let fractions = zoom_fractions(shifted_block(block));
        for (corner, j) in jitter.iter().enumerate() {
            assert_eq!(
                zoom_f64_distance(fractions, corner_offsets(corner), *j),
                f64::INFINITY,
                "corner {corner}"
            );
        }
        assert_eq!(BiomeZoom::select_corner(block, &jitter), 1);
        // Exact tie between the closest finite corners (identical
        // jitter, but different y/z offsets, so use a symmetric
        // pair: corners 1 and 2 differ only in y/z offset and the
        // 0.5 fractions make their distances equal): earliest wins.
        let mut jitter = [[3.0e200, 0.0, 0.0]; 8];
        jitter[0] = [f64::INFINITY, 0.0, 0.0];
        jitter[1] = [1.0e200, 0.0, 0.0];
        jitter[2] = [1.0e200, 0.0, 0.0];
        assert_eq!(BiomeZoom::select_corner(block, &jitter), 1);
        // A NaN corner with a huge finite axis must not win over
        // the finite minimum.
        jitter[0] = [1.0e308, f64::NAN, 0.0];
        assert_eq!(BiomeZoom::select_corner(block, &jitter), 1);
    }

    /// The overflow rescan must keep full precision however far
    /// apart the corners' magnitudes are: with a 1.7e308 corner
    /// present, the two competing corners below (one ulp apart,
    /// both past the squared-distance overflow point) collapsed
    /// to the same f64 distance under rescaling, so the earliest
    /// corner won over the strictly closer later one.
    /// Block `[2, 2, 2]`
    /// has shifted fractions 0, so corner 1's delta is
    /// `[1.35e154, 0, 0]` and corner 2's is one ulp smaller.
    #[test]
    fn select_corner_overflow_rescan_keeps_full_precision() {
        let block = BlockPos::new(2, 2, 2);
        let fractions = zoom_fractions(shifted_block(block));
        assert_eq!(fractions, [0.0; 3]);
        let mut jitter = [[3.0e154, 10.0, 10.0]; 8];
        jitter[0] = [1.7e308, 0.0, 0.0];
        jitter[1] = [1.35e154, 0.0, 1.0];
        jitter[2] = [1.349_999_999_999_999_7e154, 1.0, 0.0];
        assert!(jitter[2][0] < jitter[1][0]);
        for (corner, j) in jitter.iter().enumerate() {
            assert_eq!(
                zoom_f64_distance(fractions, corner_offsets(corner), *j),
                f64::INFINITY,
                "corner {corner}"
            );
        }
        assert_eq!(BiomeZoom::select_corner(block, &jitter), 2);
    }

    /// Finite jitter past the squared-distance underflow point:
    /// the doc contract promises the same exact rescan as the
    /// overflow case, but only `best == INFINITY` was rescanned,
    /// so distinct true distances collapsing to zero (or to the
    /// same subnormal) kept the earliest corner regardless of
    /// closeness, even over a later exact zero. Block `[2, 2, 2]`
    /// has shifted fractions 0, so corner 0's delta is its jitter
    /// verbatim and corner 1's is `[jx, jy, jz - 1]`.
    #[test]
    fn select_corner_rescans_finite_jitter_past_distance_underflow() {
        let block = BlockPos::new(2, 2, 2);
        let fractions = zoom_fractions(shifted_block(block));
        assert_eq!(fractions, [0.0; 3]);
        // Both squared distances underflow to zero; corner 1 is
        // strictly closer (true distances 2e-400 vs 12e-400).
        let mut jitter = [[10.0; 3]; 8];
        jitter[0] = [2.0e-200; 3];
        jitter[1] = [1.0e-200, 1.0e-200, 1.0];
        for corner in [0, 1] {
            assert_eq!(
                zoom_f64_distance(fractions, corner_offsets(corner), jitter[corner]),
                0.0,
                "corner {corner}"
            );
        }
        assert_eq!(BiomeZoom::select_corner(block, &jitter), 1);
        // A later exact zero (corner 2 offsets `[0, 1, 0]`) beats
        // every underflowed nonzero corner.
        jitter[2] = [0.0, 1.0, 0.0];
        assert_eq!(BiomeZoom::select_corner(block, &jitter), 2);
        // Subnormal collapse: 3e-162 and 2.9e-162 square to the
        // same subnormal, so the plain scan ties and keeps corner
        // 0, but corner 1's true distance is smaller.
        let mut jitter = [[10.0; 3]; 8];
        jitter[0] = [3.0e-162, 0.0, 0.0];
        jitter[1] = [2.9e-162, 0.0, 1.0];
        let collapsed =
            zoom_f64_distance(fractions, corner_offsets(0), jitter[0]);
        assert!(collapsed > 0.0 && collapsed < f64::MIN_POSITIVE);
        assert_eq!(
            zoom_f64_distance(fractions, corner_offsets(1), jitter[1]),
            collapsed
        );
        assert_eq!(BiomeZoom::select_corner(block, &jitter), 1);
        // Collapse onto `MIN_POSITIVE` itself: corner 0's delta
        // `[2^-511, 2^-538, 0]` has true squared distance
        // `MIN_POSITIVE + 2^-1076`, but the tiny square is a
        // quarter of the smallest subnormal and rounds away in
        // the f64 sum, so both corners read exactly
        // `MIN_POSITIVE` and a `best < MIN_POSITIVE` rescan
        // trigger kept the farther corner 0 over the strictly
        // closer corner 1 (delta `[2^-511, 0, 0]`).
        let mut jitter = [[10.0; 3]; 8];
        jitter[0] = [2.0f64.powi(-511), 2.0f64.powi(-538), 0.0];
        jitter[1] = [2.0f64.powi(-511), 0.0, 1.0];
        for corner in [0, 1] {
            assert_eq!(
                zoom_f64_distance(fractions, corner_offsets(corner), jitter[corner]),
                f64::MIN_POSITIVE,
                "corner {corner}"
            );
        }
        assert_eq!(BiomeZoom::select_corner(block, &jitter), 1);
    }

    /// The rescan shortcuts must not change its result: an
    /// exact-zero scan winner skips the rescan (it is already
    /// the earliest true zero), a merely underflowed-to-zero
    /// winner does not, and in the underflow rescan corners
    /// whose f64 distance exceeds `2 * MIN_POSITIVE` are pruned
    /// without building their exact key while a corner at
    /// exactly that bound is still exact-compared. Block
    /// `[2, 2, 2]` has shifted fractions 0, so each delta is
    /// jitter minus offset.
    #[test]
    fn select_corner_rescan_shortcuts_keep_exact_result() {
        let block = BlockPos::new(2, 2, 2);
        // Exact-zero winner (corner 0, zero jitter) beside
        // NaN/infinite/huge corners: corner 0 stands.
        let mut jitter = [[f64::NAN; 3]; 8];
        jitter[0] = [0.0; 3];
        jitter[1] = [f64::INFINITY, 0.0, 0.0];
        jitter[2] = [1.0e308, 0.0, 0.0];
        assert_eq!(BiomeZoom::select_corner(block, &jitter), 0);
        // Underflowed-to-zero winner (nonzero deltas) still
        // rescans, so the later exact zero (corner 2) wins.
        let mut jitter = [[10.0; 3]; 8];
        jitter[0] = [1.0e-200; 3];
        jitter[2] = [0.0, 1.0, 0.0];
        assert_eq!(BiomeZoom::select_corner(block, &jitter), 2);
        // Prune boundary: corner 1's f64 distance is exactly
        // `2 * MIN_POSITIVE` (delta `[2^-511, 2^-511, 0]`, not
        // pruned) and corner 2's is `4 * MIN_POSITIVE` (delta
        // `[2^-510, 0, 0]`, pruned); neither beats corner 0's
        // underflowed true distance, and NaN/infinite fillers
        // never win.
        let fractions = zoom_fractions(shifted_block(block));
        let mut jitter = [[f64::NAN; 3]; 8];
        jitter[0] = [1.0e-200; 3];
        jitter[1] = [2.0f64.powi(-511), 2.0f64.powi(-511), 1.0];
        jitter[2] = [2.0f64.powi(-510), 1.0, 0.0];
        jitter[3] = [f64::INFINITY, 0.0, 0.0];
        assert_eq!(
            zoom_f64_distance(fractions, corner_offsets(1), jitter[1]),
            2.0 * f64::MIN_POSITIVE
        );
        assert_eq!(
            zoom_f64_distance(fractions, corner_offsets(2), jitter[2]),
            4.0 * f64::MIN_POSITIVE
        );
        assert_eq!(BiomeZoom::select_corner(block, &jitter), 0);
    }

    /// The exact rescan must keep a difference carried by a far
    /// smaller component, not only one-ulp differences in the
    /// largest component (the full-precision test above): under
    /// the previous scaled-f64 rescan both cases below collapsed
    /// to the same scaled distance, so the earliest corner won
    /// over the strictly closer later one. Overflow: corner 1's
    /// delta is `[1e200, 1e-100, 0]`, corner 2's is
    /// `[1e200, 0, 0]` (both scaled distances were exactly 1.0).
    /// Underflow is the mirror image at `1e-200` / `1e-300`.
    /// Exact ties still keep the earliest corner. Block
    /// `[2, 2, 2]` has shifted fractions 0, so each delta is
    /// jitter minus offset.
    #[test]
    fn select_corner_exact_rescan_keeps_tiny_component() {
        let block = BlockPos::new(2, 2, 2);
        let fractions = zoom_fractions(shifted_block(block));
        assert_eq!(fractions, [0.0; 3]);
        let mut jitter = [[3.0e200, 0.0, 0.0]; 8];
        jitter[1] = [1.0e200, 1.0e-100, 1.0];
        jitter[2] = [1.0e200, 1.0, 0.0];
        for corner in [1, 2] {
            assert_eq!(
                zoom_f64_distance(fractions, corner_offsets(corner), jitter[corner]),
                f64::INFINITY,
                "corner {corner}"
            );
        }
        assert_eq!(BiomeZoom::select_corner(block, &jitter), 2);
        let mut jitter = [[10.0; 3]; 8];
        jitter[0] = [1.0e-200, 1.0e-300, 0.0];
        jitter[1] = [1.0e-200, 0.0, 1.0];
        for corner in [0, 1] {
            assert_eq!(
                zoom_f64_distance(fractions, corner_offsets(corner), jitter[corner]),
                0.0,
                "corner {corner}"
            );
        }
        assert_eq!(BiomeZoom::select_corner(block, &jitter), 1);
        // Exact tie in the rescan (identical deltas): earliest wins.
        jitter[0] = [1.0e-200, 0.0, 0.0];
        assert_eq!(BiomeZoom::select_corner(block, &jitter), 0);
    }

    /// The exact key's limb bounds: the rescan comparison used to
    /// scan from the highest reachable limb all the way to limb 0,
    /// walking dozens of always-zero limbs per comparison in the
    /// overflow and ordinary regimes. The low bound must be the
    /// smallest squared term's limb across all three components —
    /// bounding by the dominant component instead would cut off
    /// the far smaller component that decides
    /// `select_corner_exact_rescan_keeps_tiny_component` — and the
    /// all-zero delta must still produce a usable bound pair.
    /// Expected bounds are the term-limb arithmetic of
    /// `exact_squared_distance` (shift `2 * exponent + 2148` bits,
    /// 64 bits per limb, high bound one past the highest term
    /// limb for a possible carry).
    #[test]
    fn exact_squared_distance_limb_bounds_cover_only_possible_limbs() {
        let cases: [([f64; 3], usize, usize); 6] = [
            ([0.0, 0.0, 0.0], 0, 1),
            ([1.0, 0.0, 0.0], 31, 34),
            ([1.0e200, 0.0, 0.0], 52, 55),
            // The tiny component, not the dominant one, sets the
            // low bound: its squared term lands at limb 21.
            ([1.0e200, 1.0e-100, 0.0], 21, 55),
            ([1.0e-200, 0.0, 0.0], 11, 14),
            ([f64::from_bits(1), 0.0, 0.0], 0, 2),
        ];
        for (delta, expected_low, expected_high) in cases {
            let (limbs, low, high) = exact_squared_distance(delta).unwrap();
            assert_eq!((low, high), (expected_low, expected_high), "{delta:?}");
            assert!(low <= high, "{delta:?}");
            assert!(
                limbs[..low].iter().all(|&limb| limb == 0),
                "{delta:?} nonzero below low bound"
            );
            assert!(
                limbs[high + 1..].iter().all(|&limb| limb == 0),
                "{delta:?} nonzero above high bound"
            );
            if delta != [0.0; 3] {
                assert!(
                    limbs[low..=high].iter().any(|&limb| limb != 0),
                    "{delta:?} key vanished inside its bounds"
                );
            }
        }
        assert!(exact_squared_distance([f64::NAN, 0.0, 0.0]).is_none());
        assert!(exact_squared_distance([f64::INFINITY, 0.0, 0.0]).is_none());
        // The bounded comparison still decides by the tiny
        // component, in both corner orders, and an exact zero
        // (normalized low bound) beats an underflowed nonzero
        // while tying with itself on the earliest corner.
        let mut deltas = [[f64::NAN; 3]; 8];
        let mut distances = [f64::NAN; 8];
        deltas[0] = [1.0e200, 1.0e-100, 0.0];
        deltas[1] = [1.0e200, 0.0, 0.0];
        distances[0] = f64::INFINITY;
        distances[1] = f64::INFINITY;
        assert_eq!(exact_min_corner(&deltas, &distances, None), Some(1));
        deltas.swap(0, 1);
        assert_eq!(exact_min_corner(&deltas, &distances, None), Some(0));
        deltas[0] = [1.0e-200, 0.0, 0.0];
        deltas[1] = [0.0, 0.0, 0.0];
        distances[0] = 0.0;
        distances[1] = 0.0;
        assert_eq!(exact_min_corner(&deltas, &distances, None), Some(1));
        deltas[0] = [0.0, 0.0, 0.0];
        assert_eq!(exact_min_corner(&deltas, &distances, None), Some(0));
    }

    /// One-ulp precision in both rescans: corners 1 and 2 below
    /// have deltas `[a, b, 0]` and `[a, 0, b']` with `b'` one ulp
    /// below `b`, so corner 2 is strictly closer, but rescaling
    /// the deltas into f64 (the previous rescan) rounded both
    /// scaled distances to the same value and kept corner 1.
    /// The same mantissas at exponent 511 overflow every direct
    /// distance to infinity; at exponent -600 both direct
    /// distances underflow to zero. Block `[2, 2, 2]` has shifted
    /// fractions 0, so corner 1's `z` jitter 1 and corner 2's `y`
    /// jitter 1 cancel their offsets exactly.
    #[test]
    fn select_corner_rescan_keeps_one_ulp_precision() {
        let block = BlockPos::new(2, 2, 2);
        let fractions = zoom_fractions(shifted_block(block));
        assert_eq!(fractions, [0.0; 3]);
        // (a, b, b') bit patterns at exponents 511 and -600, and
        // the filler jitter for the other corners.
        let cases = [
            (
                0x5fee_4b06_cfab_e967u64,
                0x5fe6_3ca8_28dd_93a5u64,
                0x5fe6_3ca8_28dd_93a4u64,
                [3.0e154, 10.0, 10.0],
                f64::INFINITY,
            ),
            (
                0x1a7e_4b06_cfab_e967u64,
                0x1a76_3ca8_28dd_93a5u64,
                0x1a76_3ca8_28dd_93a4u64,
                [10.0, 10.0, 10.0],
                0.0,
            ),
        ];
        for (a, b, b_below, filler, collapsed) in cases {
            let (a, b, b_below) = (
                f64::from_bits(a),
                f64::from_bits(b),
                f64::from_bits(b_below),
            );
            assert!(b_below < b);
            let mut jitter = [filler; 8];
            jitter[1] = [a, b, 1.0];
            jitter[2] = [a, 1.0, b_below];
            for corner in [1, 2] {
                assert_eq!(
                    zoom_f64_distance(fractions, corner_offsets(corner), jitter[corner]),
                    collapsed,
                    "corner {corner}"
                );
            }
            assert_eq!(BiomeZoom::select_corner(block, &jitter), 2);
        }
    }

    /// `corner_jitter` at the i32 edge: the +1 corner of base
    /// `i32::MAX` is quart `i32::MIN` (vanilla int wrap, as
    /// `corner_quart` already wraps), so its mix salt must widen
    /// the wrapped quart, not `i64::from(base) + 1` (2^32 higher).
    /// No block maps to that base (`base = shifted >> 2`), so the
    /// sampled `quart_at_block` parity above cannot reach it; pin
    /// the pub split path directly against the straightforward
    /// per-corner chain over wrapped quart coordinates.
    #[test]
    fn corner_jitter_wraps_quart_salt_at_i32_edge() {
        for base in [[i32::MAX, i32::MAX, i32::MAX], [i32::MAX, 0, i32::MIN]] {
            let seed = 42i64;
            let jitter = BiomeZoom::new(seed).corner_jitter(base);
            for corner in 0..8 {
                let quart = corner_quart(base, corner_offsets(corner));
                let mut mixed = seed;
                for coordinate in quart.into_iter().cycle().take(6) {
                    mixed = mix(mixed).wrapping_add(i64::from(coordinate));
                }
                let mut expected = [0.0; 3];
                for slot in &mut expected {
                    *slot = fiddle(mixed);
                    mixed = mix(mixed).wrapping_add(seed);
                }
                assert_eq!(jitter[corner], expected, "base {base:?} corner {corner}");
            }
        }
    }

    /// The split-path pairing contract was misstated as "block inside
    /// the cell": `corner_jitter`'s `base` is the shifted cell
    /// `((block - 2) >> 2)`, not the block's own quart cell
    /// `block >> 2`, and one jitter must serve every block of that
    /// shifted cell (the vendored surface-cell cache reuses it that
    /// way; the sampled/daily parity tests above recompute the jitter
    /// per block, so neither pinned the reuse). Seed 0 at block
    /// `[0, 64, 0]`: shifted base `[-1, 15, -1]` selects quart
    /// `[0, 16, -1]` (the known answer above), while the unshifted
    /// cell `[0, 16, 0]`'s jitter selects `[1, 16, 0]` — pairing by
    /// the block's own quart cell is a different, wrong zoom.
    #[test]
    fn corner_jitter_pairs_with_shifted_cell_and_serves_whole_cell() {
        let zoom = BiomeZoom::new(0);
        let block = BlockPos::new(0, 64, 0);
        let shifted_base = zoom_base(shifted_block(block));
        assert_eq!(shifted_base, [-1, 15, -1]);
        assert_eq!(noise_quart_at_block(block), [0, 16, 0]);
        let jitter = zoom.corner_jitter(shifted_base);
        assert_eq!(
            corner_quart(
                shifted_base,
                corner_offsets(BiomeZoom::select_corner(block, &jitter))
            ),
            [0, 16, -1]
        );
        let unshifted = noise_quart_at_block(block);
        let wrong_jitter = zoom.corner_jitter(unshifted);
        assert_eq!(
            corner_quart(
                unshifted,
                corner_offsets(BiomeZoom::select_corner(block, &wrong_jitter))
            ),
            [1, 16, 0]
        );
        // One jitter for the whole shifted cell: blocks whose shifted
        // coordinates lie in `[-1, 15, -1]` are x/z in `-2..=1` and
        // y in `62..=65`; every one must agree with the direct zoom
        // through this single cached jitter.
        for x in -2..=1 {
            for y in 62..=65 {
                for z in -2..=1 {
                    let cell_block = BlockPos::new(x, y, z);
                    assert_eq!(zoom_base(shifted_block(cell_block)), shifted_base);
                    let corner = BiomeZoom::select_corner(cell_block, &jitter);
                    assert_eq!(
                        corner_quart(shifted_base, corner_offsets(corner)),
                        zoom.quart_at_block(cell_block),
                        "block {cell_block:?}"
                    );
                }
            }
        }
    }

    /// Normal-scale rounding collapse: the exact rescan used to
    /// trigger only on overflow/underflow, but at ordinary
    /// magnitudes a true distance of `1 + 2^-54` rounds to the
    /// same f64 `1.0` as an exact `1`, so the strict-`<` scan
    /// kept the earlier, strictly farther corner. Block
    /// `[2, 2, 2]` has shifted fractions 0, so corner 0's delta
    /// is its jitter verbatim and corner 1's is `[jx, jy, jz - 1]`.
    #[test]
    fn select_corner_rescans_normal_scale_rounding_collapse() {
        let block = BlockPos::new(2, 2, 2);
        let fractions = zoom_fractions(shifted_block(block));
        assert_eq!(fractions, [0.0; 3]);
        let eps = 2.0f64.powi(-27);
        // Corner 0 true distance 1 + 2^-54, corner 1 exactly 1;
        // both f64 distances collapse to 1.0.
        let mut jitter = [[10.0; 3]; 8];
        jitter[0] = [1.0, eps, 0.0];
        jitter[1] = [1.0, 0.0, 1.0];
        for corner in [0, 1] {
            assert_eq!(
                zoom_f64_distance(fractions, corner_offsets(corner), jitter[corner]),
                1.0,
                "corner {corner}"
            );
        }
        assert_eq!(BiomeZoom::select_corner(block, &jitter), 1);
        // Mirror image: the earliest corner is truly closest and
        // the collapsed tie must not flip the result.
        jitter[0] = [1.0, 0.0, 0.0];
        jitter[1] = [1.0, eps, 1.0];
        assert_eq!(BiomeZoom::select_corner(block, &jitter), 0);
        // Exact tie at the collapsed value: earliest still wins.
        jitter[0] = [1.0, eps, 0.0];
        jitter[1] = [1.0, eps, 1.0];
        assert_eq!(BiomeZoom::select_corner(block, &jitter), 0);
        // Clear margins are untouched by the near-tie rescan: a
        // plainly farther runner-up loses, a plainly closer
        // later corner wins in the scan itself.
        jitter[0] = [1.0, 0.0, 0.0];
        jitter[1] = [1.1, 0.0, 1.0];
        assert_eq!(BiomeZoom::select_corner(block, &jitter), 0);
        jitter[0] = [2.0, 0.0, 0.0];
        jitter[1] = [1.0, 0.0, 1.0];
        assert_eq!(BiomeZoom::select_corner(block, &jitter), 1);
    }

    /// Near-tie rescan at the top edge: within 32 ulps of
    /// `f64::MAX` the unsaturated bound `best.to_bits() + 32` is
    /// a NaN bit pattern, so `runner_up <= bound` was false and
    /// the exact rescan never ran there — the normal-scale
    /// rounding collapse the rescan exists for kept the earlier,
    /// strictly farther corner. Block `[2, 2, 2]` has shifted
    /// fractions 0, so corner 0's delta is its jitter verbatim
    /// and corner 1's is `[jx, jy, jz - 1]`. With
    /// `a = 1.3407807929942596e154` (`sqrt(f64::MAX)` rounded,
    /// `a * a` one ulp below `MAX`) corner 0's true distance
    /// `a^2 + 1` and corner 1's `a^2` collapse to the same f64.
    #[test]
    fn select_corner_rescans_near_tie_at_f64_max_edge() {
        let block = BlockPos::new(2, 2, 2);
        let fractions = zoom_fractions(shifted_block(block));
        assert_eq!(fractions, [0.0; 3]);
        let a = 1.340_780_792_994_259_6e154;
        assert_eq!(a * a, f64::from_bits(f64::MAX.to_bits() - 1));
        // Precondition: the old unsaturated bound really is NaN.
        assert!(f64::from_bits((a * a).to_bits() + 32).is_nan());
        let mut jitter = [[f64::NAN; 3]; 8];
        jitter[0] = [a, 1.0, 0.0];
        jitter[1] = [a, 0.0, 1.0];
        for corner in [0, 1] {
            assert_eq!(
                zoom_f64_distance(fractions, corner_offsets(corner), jitter[corner]),
                a * a,
                "corner {corner}"
            );
        }
        assert_eq!(BiomeZoom::select_corner(block, &jitter), 1);
        // Mirror image: the earliest corner is truly closest and
        // the saturated bound must not flip the result.
        jitter[0] = [a, 0.0, 0.0];
        jitter[1] = [a, 1.0, 1.0];
        assert_eq!(BiomeZoom::select_corner(block, &jitter), 0);
        // Exact tie at the edge (identical deltas): earliest wins.
        jitter[0] = [a, 1.0, 0.0];
        assert_eq!(BiomeZoom::select_corner(block, &jitter), 0);
        // An overflowed runner-up is inside the saturated bound
        // and exact-compared, but its true distance (one ulp of
        // `a` farther out, squared) is still strictly larger.
        jitter[1] = [f64::from_bits(a.to_bits() + 1), 0.0, 1.0];
        assert_eq!(
            zoom_f64_distance(fractions, corner_offsets(1), jitter[1]),
            f64::INFINITY
        );
        assert_eq!(BiomeZoom::select_corner(block, &jitter), 0);
    }

    #[test]
    #[ignore = "daily"]
    fn quart_at_block_matches_reference() {
        let seeds = [
            0i64,
            1,
            -1,
            i64::MIN,
            i64::MAX,
            0x0123_4567_89ab_cdef,
            -0x0123_4567_89ab_cdef,
        ];
        let extremes = [
            i32::MIN,
            i32::MIN + 1,
            -1,
            0,
            1,
            2,
            3,
            4,
            -2,
            i32::MAX - 1,
            i32::MAX,
        ];
        for &seed in &seeds {
            let zoom = BiomeZoom::new(seed);
            // This range still covers every `v & 3` pattern and the sign change at 0.
            for x in -9..9 {
                for y in -9..9 {
                    for z in -9..9 {
                        let block = BlockPos::new(x, y, z);
                        assert_eq!(
                            zoom.quart_at_block(block),
                            reference(seed, block),
                            "seed {seed} at {x} {y} {z}"
                        );
                    }
                }
            }
            for &x in &extremes {
                for &y in &extremes {
                    for &z in &extremes {
                        let block = BlockPos::new(x, y, z);
                        assert_eq!(
                            zoom.quart_at_block(block),
                            reference(seed, block),
                            "seed {seed} at {x} {y} {z}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    #[ignore = "daily"]
    fn corner_jitter_matches_quart_at_block() {
        for seed in [0i64, -1, i64::MIN, 0x0123_4567_89ab_cdef] {
            let zoom = BiomeZoom::new(seed);
            let check = |block: BlockPos| {
                let base = zoom_base(shifted_block(block));
                let corner = BiomeZoom::select_corner(block, &zoom.corner_jitter(base));
                let quart = corner_quart(base, corner_offsets(corner));
                assert_eq!(
                    quart,
                    zoom.quart_at_block(block),
                    "seed {seed} at {block:?}"
                );
            };
            for x in -20..20 {
                for y in -20..20 {
                    for z in -20..20 {
                        check(BlockPos::new(x, y, z));
                    }
                }
            }
            for v in [i32::MIN, i32::MIN + 1, -1, 0, i32::MAX - 1, i32::MAX] {
                check(BlockPos::new(v, v, v));
                check(BlockPos::new(v, v.wrapping_neg(), 3));
            }
        }
    }
}
