//! `minecraft:block_pile` (randomized two-layer piles:
//! vanilla `pile_melon`, `pile_hay`, `pile_snow`) via
//! Horizon's own vendored feature. Status:
//! PRODUCTION-CALLED (not six-rule complete —
//! build/tests/BDS/phone proof still owed, see end
//! of header). Caller evidence re-grepped
//! 2026-12-16 (lines drift): MELON worldgen
//! `decorate_melon` runs this module's combined
//! `horizon_melon_pile_attempt_heightmap_surface`
//! (origin draw, jungle-tag gate at the drawn
//! column, pile over the heightmap-surface reader,
//! spill kept whole and accounted in the returned
//! `PileBorderSpillReport`); the former duplicate
//! origin-then-pile logic and the non-heightmap
//! combined attempt are deleted. HAY features.rs
//! `decoration_hay_pile_attempt` in worldgen
//! `decorate_pile_hay` draws rarity + in_square +
//! biome gate, then this module's hay preset. SNOW
//! is village-only: structures' village route
//! calls `horizon_snow_pile_cells_gated` with
//! `SnowPileGate::Village`, the single snow output
//! owner. The former worldgen `SNOW_BIOMES`
//! decoration route (`decorate_pile_snow`, its
//! plan row, dispatch arm, deviation gate const
//! and invented snow rarity) is DELETED
//! (2026-12-16), as are the test-only with-rarity
//! entries, border-merge/route helpers and
//! attempt-terrain snapshot; `SnowPileGate::
//! SnowBiomesDeviation` remains only as the
//! explicitly named non-vanilla gate arm, with no
//! production caller. Stamp: `bedrock_pile_cell`
//! maps every cell to its Bedrock form, so snow
//! `layers` never reaches Bedrock verbatim.
//!
//! Rarity: hay's
//! `HAY_PILE_DEFAULT_RARITY_UNPROVEN` = 4 is
//! INVENTED — no BDS or datapack placed-feature
//! rarity for `pile_hay` is in-repo (re-grepped
//! 2026-12-16, incl. Horizon's crates and
//! tools/bds-compare packs; Horizon carries no
//! pile_hay/pile_snow placed-feature data), so it
//! is NOT vanilla density. Production draws it
//! once per dispatched chunk (1-in-4 pass), then
//! the in_square column must pass the
//! plains/sunflower biome gate, so realised hay
//! density is below 1-in-4 dispatched chunks. A
//! BDS census is owed before any hay density
//! claim; replace the constant, not the attempt
//! site, when real placed-feature data lands.
//! Melon is separate: `MELON_ITERATIONS`=1 is the
//! BDS row, not invented. Snow has no rarity:
//! village placement decides.
//!
//! Vendored body: `crates/horizon-world/src/worldgen/
//! block_pile.rs` (160 lines) `BlockPileFeature::place`:
//! refuses `origin.y < min_y + 5` before any RNG draw;
//! radii `2 + next_int_bound(2)` per axis (so 2..=3);
//! visits the `(2rx+1) x 2 x (2rz+1)` box (origin layer
//! and one above), placing where
//! `dist2 <= next_float()*10 - next_float()*6` or
//! (short-circuit, only on threshold failure) with
//! probability 0.031; a cell is written only if it is
//! air/cave_air/void_air and the cell below is sturdy
//! (`state_face_sturdy(.., Direction::Up)`), except
//! `minecraft:dirt_path` support which is a coin flip
//! (`next_boolean`); the state comes from the configured
//! `state_provider` and is written with flags 260.
//! None of that walk is reimplemented here.
//!
//! Name+state sturdy: the features.rs adapter answers
//! `state_face_sturdy` from the palette name alone and
//! a name outside its veg palette reads as `stone` —
//! sturdy. That misread every palette-absent
//! non-sturdy support (door, carpet, torch, rail,
//! ladder, bed, plain Bedrock `leaves`, ...) as a full
//! cube a pile could float on. `pile_reader_name`
//! below therefore classifies the reader answer
//! itself before the adapter sees it: a reader may
//! carry state in brackets (`snow_layer[layers=8]`,
//! Bedrock `snow_layer[height=7]`), snow (`snow` /
//! `snow_layer`, the features.rs height/survives
//! rule) is sturdy only at a full 8 layers
//! (remapped to palette `snow_block`; bare or
//! fewer-layer snow is not support),
//! slab/stairs/fence/wall/trapdoor/
//! scaffolding are never sturdy support here, known
//! non-sturdy families (mirroring features.rs
//! `is_non_sturdy`) remap to the palette's non-sturdy,
//! non-air `snow_layer` (refuse support, still block a
//! candidate cell), and a wholly unknown or malformed
//! name/state fails closed to that same sentinel —
//! never default `stone`/sturdy. Only an explicit
//! known-sturdy name (well-formed state allowed, e.g.
//! `hay_block[axis=y]`) passes through. Bare
//! `snow_layer` and bare `snow` alike carry no
//! full-layer state, so neither is sturdy.
//! `grass_path` (the Bedrock spelling) is
//! canonicalised here to `dirt_path` -- the only
//! path name Horizon binds (`minecraft:dirt_path`)
//! -- so it coin-flips exactly like `dirt_path`
//! without relying on the adapter's alias.
//!
//! Real API used (read, not guessed):
//! `crate::features::
//! horizon_configured_feature_cells_in_pile_owner`
//! (features.rs) decodes the configured-feature JSON
//! through Horizon's public dispatcher
//! `horizon_world::worldgen::feature_graph::
//! FeatureDefinition::from_json_with_blocks`, whose
//! `"minecraft:block_pile"` arm calls
//! `BlockPileFeature::decode` (feature_graph.rs:418),
//! then `FeatureDefinition::place` over the features.rs
//! veg-palette world adapter (palette carries `melon`,
//! `hay_block` with `axis`, and `dirt_path`; it has
//! `snow_layer`/`snow_block` but NOT Java `snow`, so a
//! generic `"snow"` pile decode-errors today — pinned
//! by test below. The snow preset therefore asks for
//! `snow_layer`, whose palette default state is
//! `layers=1` (first property value = default in the
//! features.rs palette builder), exactly vanilla
//! `pile_snow`'s `minecraft:snow[layers=1]`).
//! Direct `BlockPileFeature::from_json` is not used
//! because it needs `FeatureBlockBindings` with
//! `simple_blocks` bound (`with_state_providers`), which
//! only the features.rs palette builder constructs;
//! going through its owner entry is the supported
//! boundary. Ledger truth (2026-12-16): the generic
//! `horizon_configured_feature_cells_in` entry now
//! rejects a decoded `minecraft:block_pile` before
//! any RNG draw (single-owner guard, so no datapack/
//! generic route stamps a second pile beside this
//! file); the `_pile_owner` entry used below lifts
//! ONLY that arm for this module's own body, every
//! other guard (bounds/origin/placement graph,
//! block_blob rejection, spawner/loot discard) still
//! applies. Calling the generic entry from here
//! would make all three presets error at runtime;
//! pinned by `pile_owner_dispatch_tests` below.
//!
//! Bedrock boundary: `block` answers short or
//! `minecraft:`-prefixed names, `None` = air, and must
//! answer real terrain (support reads the cell below
//! every candidate), not just an overlay. Returned
//! cells carry the Java short name (`melon`,
//! `hay_block` + `axis=y`, `snow_layer` + `layers=1`);
//! the caller stamps them in order / via
//! `final_cells()` and maps
//! names to Bedrock via `bedrock_pile_cell` (`melon` ->
//! `minecraft:melon_block`, `hay_block` ->
//! `minecraft:hay_block` with `pillar_axis=y`,
//! `snow_layer` -> `minecraft:snow_layer` with
//! `covered_bit=0,height=0`). Border spill: radii
//! reach 3, so cells spill past the origin chunk;
//! production does NOT clip them to that chunk
//! (decoration bounds carry a 12-block margin,
//! `cached_decoration`, and `chunk_overlay`
//! merges the 3x3 decoration overlays filtered
//! to the centre chunk), so a border pile
//! survives whole in the neighbour — spill is
//! capped by that 12 margin, never unbounded.
//! But the biome gate is checked only at
//! the origin column (hay origin is in_square
//! inside the chunk; melon origin can itself sit
//! at offset 16 in the neighbour), spill cells
//! pass only Horizon's air/sturdy checks — for
//! melon that is the whole support rule, origin
//! and spill alike (no soil list) — and can land
//! across a biome border, and the reader beyond
//! the border is a heightfield snapshot (melon
//! snapshot radius 3: neighbour top name, air
//! elsewhere, plus captured overlay), not the
//! neighbour's real blocks — so spill support/air
//! can disagree with the neighbour's final chunk.
//! That spill blindness is integrator-owned;
//! nothing here gates or clips it. The spill
//! accounting this module owns,
//! `pile_border_spill_report`, is production-
//! called by the melon attempt above: it counts
//! in-chunk vs spill cells, spill destination
//! chunks, max overshoot and any cell beyond the
//! 12 margin (a real pile, radius <= 3 from an
//! in-chunk or offset-16 origin, can never reach
//! it). Border-merge priority is NOT production
//! behaviour: `chunk_overlay` inserts the 3x3
//! overlays in `dcx, dcz = -1..=1` order into one
//! map, so a neighbour's spill can overwrite a
//! centre-chunk cell at the same position purely
//! by loop order; no merge helper is kept here.
//! Origin is the pile's first (lower) layer: the
//! air cell directly above the supporting ground,
//! i.e. heightmap position, not the ground cell
//! itself. Nothing here stamps a chunk.
//!
//! Caller chain on disk: `src/live48/mod.rs`
//! mounts this file; worldgen `decorate_melon`
//! calls the combined melon attempt and stamps
//! via `bedrock_pile_cell`; features.rs hay
//! decoration attempt + preset wrappers; snow
//! has no features.rs/worldgen attempt —
//! structures' village route calls the gated
//! entry directly (single snow gate).
//! This file is the sole owner of the pile preset
//! bodies and the only Bedrock stamp mapping
//! (`bedrock_pile_cell`): the former name-blind
//! `bedrock_pile_properties` duplicate (zero
//! external callers, re-grepped 2026-12-16) is
//! deleted, and `bedrock_pile_block` is private.
//! The generic entries below are NOT a second
//! production route and are not zero-caller:
//! `horizon_block_pile_cells` is the one shared
//! body all three presets call (plus a features.rs
//! equality-oracle test; zero production caller
//! of its own, re-grepped 2026-12-16 second pass,
//! so it is demoted to `pub(crate)` — private
//! would break that test, which this lane may not
//! edit), `horizon_block_pile_cells_in` is
//! its sole implementation (zero external
//! callers in src+crates, re-grepped 2026-12-16,
//! so it is private, not pub), and
//! `block_pile_feature_json` is called for
//! pre-draw validation by the features.rs hay
//! attempt and worldgen's snow attempt — so
//! none is deletable without
//! duplicating the body or breaking a caller.
//! Visibility re-audited 2026-12-16: every item
//! above has only crate-internal callers
//! (features.rs preset wrappers/attempts/test
//! oracle, worldgen.rs stamp), zero external
//! callers in src+crates+tests grep, so all are
//! `pub(crate)`, none plain `pub`.
//!
//! Remaining (integrator/supervisor, not this
//! lane): cargo build + tests below, a phone
//! test (jungle melon / plains hay / village
//! snow piles in real chunks, incl. a border
//! pile), a BDS census replacing the invented
//! hay rarity 4, and a border-spill
//! gate/reader/merge decision are still owed
//! before any six-rule-complete or vanilla
//! claim. Cells/RNG: preset == generic body at
//! its state is pinned by test below.

use crate::features::{
    horizon_configured_feature_cells_in_pile_owner,
    HorizonFeatureOutcome, LegacyRandom, LegacyRandomExt,
    SEA_LEVEL,
};
use crate::worldgen::MIN_Y;

#[cfg(test)]
use horizon_core::random::RandomSource;

#[cfg(all(test, feature = "g1-tests"))]
mod top_constant_tests {
    use super::{MIN_Y, SEA_LEVEL};

    /// The presets below pass `MIN_Y`, `MIN_Y + 383` and
    /// `SEA_LEVEL` to the shared pile body, hardcoding a
    /// 384-tall overworld column starting at -64. Pin the
    /// imported constants so a drift in either source
    /// (worldgen `MIN_Y`, features `SEA_LEVEL`) fails here
    /// instead of silently shifting the pile ceiling,
    /// Horizon's `origin.y < min_y + 5` refusal floor, or
    /// the sea datum the presets hand over.
    #[test]
    fn imported_world_constants_match_preset_arithmetic() {
        assert_eq!(MIN_Y, -64);
        assert_eq!(SEA_LEVEL, 63);
        // Ceiling the presets derive as `MIN_Y + 383`.
        assert_eq!(MIN_Y + 383, 319);
        // Refusal floor stays far below the sea datum, and
        // the 384 span is a whole number of 16-block
        // sections, so a two-layer pile box always fits
        // inside the column the presets describe.
        assert!(MIN_Y + 5 < SEA_LEVEL);
        assert_eq!((MIN_Y + 383 - MIN_Y + 1) % 16, 0);
    }
}

#[cfg(all(test, feature = "g1-tests"))]
mod feature_json_name_tests {
    use super::block_pile_feature_json;

    /// Pin `valid_name`'s segment shape via the public
    /// JSON boundary: digit/underscore-led, underscore-
    /// tailed and double-underscore segments can never
    /// decode, so they must error here, while ordinary
    /// lowercase snake_case palette names pass.
    #[test]
    fn valid_name_rejects_digit_or_underscore_edge_segments() {
        for bad in [
            "123", "_", "9melon", "_melon", "melon_",
            "melon__pile", "a/_b", "a/9b",
        ] {
            assert_eq!(
                block_pile_feature_json(bad),
                Err(format!(
                    "invalid block pile state {bad:?}"
                )),
                "{bad:?} must be rejected"
            );
        }
        // Exact emitted JSON, not just Ok: a drifted
        // provider type, id prefix or hay axis must
        // fail here, at the JSON boundary itself.
        for (good, json) in [
            ("melon", concat!(
                "{\"type\":\"minecraft:block_pile\",",
                "\"state_provider\":{\"type\":",
                "\"minecraft:simple\",\"state\":{",
                "\"id\":\"minecraft:melon\"}}}")),
            ("hay_block", concat!(
                "{\"type\":\"minecraft:block_pile\",",
                "\"state_provider\":{\"type\":",
                "\"minecraft:simple\",\"state\":{",
                "\"id\":\"minecraft:hay_block\",",
                "\"properties\":{\"axis\":\"y\"}}}}")),
            ("snow_layer", concat!(
                "{\"type\":\"minecraft:block_pile\",",
                "\"state_provider\":{\"type\":",
                "\"minecraft:simple\",\"state\":{",
                "\"id\":\"minecraft:snow_layer\"}}}")),
        ] {
            assert_eq!(
                block_pile_feature_json(good).as_deref(),
                Ok(json),
                "{good:?} must be accepted verbatim"
            );
        }
    }

    /// Hay JSON axis is explicit and byte-matches
    /// the features.rs pile_hay literal
    /// (features.rs:5504): `"properties":{"axis":"y"}`
    /// is spelled in the JSON itself, never left to
    /// the veg palette default value order, and no
    /// whitespace/key-order/brace drift from the
    /// features spelling is allowed (byte equality,
    /// not parsed-JSON equality).
    #[test]
    fn hay_json_axis_explicit_byte_matches_features() {
        let json =
            block_pile_feature_json("hay_block").unwrap();
        assert_eq!(
            json.as_bytes(),
            br#"{"type":"minecraft:block_pile","state_provider":{"type":"minecraft:simple","state":{"id":"minecraft:hay_block","properties":{"axis":"y"}}}}"#.as_slice(),
            "hay JSON must byte-match features.rs"
        );
        assert!(json.contains(
            r#""properties":{"axis":"y"}"#));
    }
}

/// Short block name safe to interpolate into configured-
/// feature JSON (same rule as features.rs `veg_valid_name`:
/// no quotes/braces/namespace injection). Validated
/// before any RNG draw, so a bad name consumes no stream.
fn valid_name(name: &str) -> bool {
    // Segment-wise: "/melon", "melon/" and "a//b" used
    // to pass and only fail downstream at decode.
    // Same for digit/underscore-led or -tailed
    // segments ("123", "_", "9melon", "_melon",
    // "melon_", "melon__pile", "a/_b"): no vanilla /
    // palette block id has that shape, so refuse
    // here instead of emitting JSON for a name that
    // can never decode.
    !name.is_empty()
        // Bound the interpolated JSON: no vanilla /
        // palette block name is anywhere near this long.
        && name.len() <= 256
        && name.split('/').all(|seg| {
            seg.bytes().next()
                .is_some_and(|b| b.is_ascii_lowercase())
                && !seg.ends_with('_')
                && !seg.contains("__")
                && seg.bytes().all(|b| {
                    b.is_ascii_lowercase()
                        || b.is_ascii_digit()
                        || b == b'_'
                })
        })
}

/// Configured-feature JSON for a block pile of the short
/// block name `state` (e.g. `"melon"`, `"hay_block"`),
/// with a `minecraft:simple` state provider — the shape
/// vanilla `pile_melon` / `pile_hay` use and
/// `BlockPileFeature::decode` requires (`state_provider`
/// field). `Err` on an unsafe name, before any RNG draw.
/// `state` is a JAVA palette short name: Bedrock
/// spellings (`melon_block`, `grass_path`, `snow`)
/// are not palette blocks and decode-error with
/// Horizon's error before any RNG draw (pinned by
/// test), as does any other name outside the
/// features.rs veg palette. The `block` reader is
/// the opposite boundary: it accepts short,
/// `minecraft:`-prefixed and a few Bedrock-alias
/// names (features.rs `veg_state_id`).
/// Hay is the one pile state with a property:
/// its JSON spells `"properties":{"axis":"y"}`
/// explicitly, so the emitted bale axis never
/// depends on the veg palette's default value
/// order (`axis` y/x/z today -- a palette edit
/// reordering it must not rotate piles). The
/// generic body additionally re-stamps emitted
/// hay cells (`explicit_hay_axis_cells`).
pub(crate) fn block_pile_feature_json(state: &str) -> Result<String, String> {
    if !valid_name(state) {
        return Err(format!("invalid block pile state {state:?}"));
    }
    if state == "hay_block" {
        // Byte-identical to the features.rs
        // pile_hay literal; pinned byte-for-byte
        // by `hay_json_axis_explicit_byte_matches_features`.
        return Ok(r#"{"type":"minecraft:block_pile","state_provider":{"type":"minecraft:simple","state":{"id":"minecraft:hay_block","properties":{"axis":"y"}}}}"#.to_string());
    }
    Ok(format!(
        "{{\"type\":\"minecraft:block_pile\",\
         \"state_provider\":{{\"type\":\"minecraft:simple\",\
         \"state\":{{\"id\":\"minecraft:{state}\"}}}}}}"
    ))
}

/// Segment shape for a short block name (same
/// rule as `valid_name` segments): lowercase-led,
/// no trailing or doubled underscore. A digit- or
/// underscore-led/tailed name (`9stone`, `_stone`,
/// `stone_`, `stone__block`) can never be a palette
/// block, so it is malformed -- not a well-formed
/// unknown that palette routing (`veg_state_id`)
/// would default to sturdy `stone`.
fn pile_name_shape(s: &str) -> bool {
    s.bytes().next()
        .is_some_and(|b| b.is_ascii_lowercase())
        && !s.ends_with('_')
        && !s.contains("__")
        && s.bytes().all(|b| {
            b.is_ascii_lowercase()
                || b.is_ascii_digit() || b == b'_'
        })
}

/// State-key shape: lowercase-led, no trailing or
/// doubled underscore (`_axis`, `axis_`, `a__b`
/// are malformed, never a palette property).
/// Digits are allowed after the leading letter:
/// real palette keys carry them
/// (`slot_0_occupied`..`slot_5_occupied` on
/// `chiseled_bookshelf`, `has_bottle_0`..`_2` on
/// `brewing_stand`), and rejecting them made a
/// stated sturdy bookshelf fail closed to the
/// non-sturdy sentinel. A digit-led key (`0axis`)
/// stays malformed.
fn pile_state_key_shape(k: &str) -> bool {
    // Identical segment rule to the short name:
    // delegate so the name/key validators can
    // never drift apart (digits after the leading
    // letter are allowed by both).
    pile_name_shape(k)
}

/// State-value shape: an enum word (`y`, `top`,
/// `true`) in name shape, or a canonical integer
/// (`0`, `7`, `15`). Digit-led junk (`8x`), zero
/// padding (`08`, `00`) and underscore edges
/// (`_y`, `y_`, `_`) are malformed: no palette
/// state spells a value that way, so they fail
/// closed instead of routing a sturdy name to
/// its palette default.
fn pile_state_value_shape(v: &str) -> bool {
    if v.bytes().next()
        .is_some_and(|b| b.is_ascii_digit())
    {
        return v.bytes().all(|b| b.is_ascii_digit())
            && (v.len() == 1 || !v.starts_with('0'));
    }
    pile_name_shape(v)
}

/// Well-formed bracket state (`k=v,k=v`, lowercase
/// keys/values) — anything else is malformed and
/// the caller fails closed. Returns the value of
/// `key`, or `None` if absent/malformed; use
/// `pile_state_well_formed` to tell those apart.
fn pile_state_value<'a>(
    state: &'a str, key: &str,
) -> Option<&'a str> {
    let mut found = None;
    for pair in state.split(',') {
        let (k, v) = pair.split_once('=')?;
        if !pile_state_key_shape(k)
            || !pile_state_value_shape(v)
        {
            return None;
        }
        if k == key {
            found = Some(v);
        }
    }
    found
}

fn pile_state_well_formed(state: &str) -> bool {
    if state.is_empty() {
        return false;
    }
    let mut keys: Vec<&str> = Vec::new();
    state.split(',').all(|pair| {
        pair.split_once('=').is_some_and(|(k, v)| {
            // A repeated key (`layers=1,layers=8`)
            // is malformed, not last-wins: no
            // reader may smuggle a sturdy value
            // past a contradictory earlier one.
            let dup = keys.contains(&k);
            keys.push(k);
            !dup && pile_state_key_shape(k)
                && pile_state_value_shape(v)
        })
    })
}

/// Snow state semantics for the parser below:
/// `snow` / `snow_layer` may carry only Java
/// `layers` (1..=8), Bedrock `height` (0..=7,
/// i.e. layers-1) and Bedrock `covered_bit`
/// (0/1), and `layers`/`height` must agree when
/// both are stated. Anything else -- unknown
/// key, out-of-range or zero-padded value,
/// `layers=1,height=7` contradiction -- is
/// malformed and fails closed in every caller
/// sharing this parser (this file's pile sturdy
/// rule and features.rs height/survives alike),
/// so no arm can read full snow the other
/// refuses. Bare snow carries no state and is
/// simply not full (8 layers only).
fn pile_snow_state_well_formed(state: &str) -> bool {
    let mut layers: Option<u8> = None;
    let mut height: Option<u8> = None;
    for pair in state.split(',') {
        let Some((k, v)) = pair.split_once('=')
        else {
            return false;
        };
        let digit = |lo: u8, hi: u8| -> Option<u8> {
            match v.as_bytes() {
                [b] if b.is_ascii_digit()
                    && (lo..=hi).contains(&(b - b'0')) => {
                    Some(b - b'0')
                }
                _ => None,
            }
        };
        match k {
            "layers" => match digit(1, 8) {
                Some(n) => layers = Some(n),
                None => return false,
            },
            "height" => match digit(0, 7) {
                Some(n) => height = Some(n),
                None => return false,
            },
            "covered_bit" => {
                if digit(0, 1).is_none() {
                    return false;
                }
            }
            _ => return false,
        }
    }
    match (layers, height) {
        (Some(l), Some(h)) => l == h + 1,
        _ => true,
    }
}

/// Bracket-form reader-name parser for support
/// (sturdy) classification: splits a reader answer
/// `name[state]` (optional `minecraft:` prefix,
/// e.g. `snow_layer[layers=8]`, Bedrock
/// `snow_layer[height=7]`, `hay_block[axis=y]`)
/// into `(short name, Some(state))`; a bare name
/// gives `(short name, None)`. The state must be
/// well-formed `k=v,k=v` (`pile_state_well_formed`:
/// lowercase-led key, enum-or-canonical-integer
/// value, no underscore edges) and the short name
/// in `pile_name_shape`; anything else -- unclosed
/// or doubled brackets, trailing junk after `]`,
/// empty/malformed state, foreign namespace,
/// uppercase, digit/underscore-led or -tailed
/// name/key/value, zero-padded or digit-led-junk
/// value, an overlong (>256 byte) answer, a
/// repeated key, or (for
/// `snow`/`snow_layer`) a semantically invalid
/// snow state (`pile_snow_state_well_formed`) --
/// is malformed and returns `None`.
/// Callers must fail closed on `None` (the
/// non-sturdy `snow_layer` sentinel), never
/// default to sturdy `stone`: a malformed
/// `snow_layer[layers=8` must not become support.
/// Snow sturdiness itself stays with the caller:
/// full snow is `layers=8` / `height=7` in the
/// returned state (see `pile_reader_name`).
/// GAP (labelled, not fixed here): semantic
/// validation is snow-only. A well-formed but
/// semantically unknown state on a non-snow name
/// (`stone[foo=bar]`, `hay_block[axis=w]`) still
/// parses, and a known-sturdy name then passes
/// through as sturdy -- this parser has no
/// per-block property schema, so an unknown
/// key/value cannot be told from a real property
/// (`oak_log[axis=x]`, `note_block[note=0]`).
/// Snow above is the exception. Closing this
/// needs that schema (or adapter-side state
/// validation), not a shape tweak; current
/// behaviour is pinned by
/// `semantic_unknown_state_gap_is_labelled`.
/// features.rs `adapter_name_state_sturdy` /
/// `veg_state_id` share this parser, so its
/// fail-closed verdicts are the height/survives
/// verdicts too -- keep them in lockstep.
pub(crate) fn parse_pile_reader_name_state(
    name: &str,
) -> Option<(&str, Option<&str>)> {
    // Bound the answer like `valid_name`: the
    // longest palette name+state is far under
    // this; an overlong answer is malformed, not
    // a well-formed unknown for palette routing
    // to default to sturdy `stone`.
    if name.len() > 256 {
        return None;
    }
    let raw = name.strip_prefix("minecraft:")
        .unwrap_or(name);
    let (short, state) = match raw.split_once('[') {
        Some((short, rest)) => {
            let state = rest.strip_suffix(']')?;
            // Exactly one bracket pair, wrapping the
            // whole state: a bracket anywhere else
            // (`stone[[axis=y]]`, `stone[axis=y][x=z]`,
            // `stone][axis=y]`, a `]` smuggled into a
            // pair) is malformed by construction and
            // fails closed here, not only incidentally
            // via the name/key/value charset shapes
            // below -- loosening a shape rule must
            // never re-admit a malformed bracket form
            // as a well-formed unknown for palette
            // routing to default to sturdy `stone`.
            if short.contains(']')
                || state.contains(['[', ']'])
                || !pile_state_well_formed(state)
            {
                return None;
            }
            (short, Some(state))
        }
        None => {
            if raw.contains(']') {
                return None;
            }
            (raw, None)
        }
    };
    if !pile_name_shape(short) {
        return None;
    }
    if matches!(short, "snow" | "snow_layer") {
        if let Some(state) = state {
            if !pile_snow_state_well_formed(state) {
                return None;
            }
        }
    }
    Some((short, state))
}

/// Explicit known-sturdy full cubes. This is an
/// allowlist, not a suffix guess: `no_such_block`
/// and any other unknown name are NOT sturdy, so
/// they never reach the adapter's stone default.
/// Families are enumerated by their real members
/// (wood species, dye colours, copper oxidation),
/// so an invented `no_such_log` fails closed too.
fn pile_known_sturdy(short: &str) -> bool {
    const SPECIES: &[&str] = &[
        "oak", "spruce", "birch", "jungle", "acacia",
        "dark_oak", "mangrove", "cherry", "pale_oak",
        "bamboo", "crimson", "warped",
    ];
    const COLOURS: &[&str] = &[
        "white", "orange", "magenta", "light_blue",
        "yellow", "lime", "pink", "gray", "light_gray",
        "cyan", "purple", "blue", "brown", "green",
        "red", "black",
    ];
    // Wood: species log/wood/planks, stripped forms,
    // crimson/warped stem/hyphae, bamboo mosaic.
    // Planks exist for every species but are never
    // `stripped_*_planks`; bamboo/crimson/warped have
    // no `_log`/`_wood` (bamboo_block, stem/hyphae
    // below), so those invented names fail closed.
    for sp in SPECIES {
        if short.strip_suffix("_planks") == Some(sp) {
            return true;
        }
        if matches!(*sp, "bamboo" | "crimson" | "warped") {
            continue;
        }
        for suffix in ["_log", "_wood"] {
            if short.strip_suffix(suffix) == Some(sp)
                || short.strip_prefix("stripped_")
                    .and_then(|r| r.strip_suffix(suffix))
                    == Some(sp)
            {
                return true;
            }
        }
    }
    if matches!(short,
        "crimson_stem" | "warped_stem"
        | "crimson_hyphae" | "warped_hyphae"
        | "stripped_crimson_stem" | "stripped_warped_stem"
        | "stripped_crimson_hyphae"
        | "stripped_warped_hyphae"
        | "bamboo_mosaic" | "mushroom_stem"
        | "creaking_heart"
        | "red_mushroom_block" | "brown_mushroom_block")
    {
        return true;
    }
    // Dyed full cubes + shulker boxes.
    for colour in COLOURS {
        for suffix in [
            "_wool", "_concrete", "_concrete_powder",
            "_terracotta",
            "_glazed_terracotta", "_stained_glass",
            "_shulker_box",
        ] {
            if short.strip_suffix(suffix) == Some(colour)
            {
                return true;
            }
        }
    }
    // Copper oxidation/wax full cubes and bulbs
    // (grate/door/trapdoor are not full cubes).
    for prefix in [
        "", "exposed_", "weathered_", "oxidized_",
        "waxed_", "waxed_exposed_", "waxed_weathered_",
        "waxed_oxidized_",
    ] {
        for base in [
            "copper_block", "cut_copper", "copper_bulb",
            "chiseled_copper",
        ] {
            if short.strip_prefix(prefix) == Some(base) {
                return true;
            }
        }
    }
    if matches!(short,
        "exposed_copper" | "weathered_copper"
        | "oxidized_copper" | "waxed_copper"
        | "waxed_exposed_copper"
        | "waxed_weathered_copper"
        | "waxed_oxidized_copper")
    {
        return true;
    }
    // Coral blocks are full cubes (the coral plants
    // / fans are non-sturdy above); Bedrock carries
    // the type as state on `coral_block` /
    // `dead_coral_block`.
    if matches!(short,
        "coral_block" | "dead_coral_block"
        | "tube_coral_block" | "brain_coral_block"
        | "bubble_coral_block" | "fire_coral_block"
        | "horn_coral_block" | "dead_tube_coral_block"
        | "dead_brain_coral_block"
        | "dead_bubble_coral_block"
        | "dead_fire_coral_block"
        | "dead_horn_coral_block")
    {
        return true;
    }
    // Ores, incl. deepslate variants.
    for ore in [
        "coal", "iron", "copper", "gold", "redstone",
        "lapis", "diamond", "emerald", "nether_gold",
        "nether_quartz",
    ] {
        if short.strip_suffix("_ore") == Some(ore)
            || (!matches!(ore,
                    "nether_gold" | "nether_quartz")
                && short.strip_prefix("deepslate_")
                    .and_then(|r| r.strip_suffix("_ore"))
                    == Some(ore))
        {
            return true;
        }
    }
    matches!(short,
        // Terrain / soil / stone full cubes a pile
        // can genuinely rest on.
        "stone" | "granite" | "diorite" | "andesite"
        | "polished_granite" | "polished_diorite"
        | "polished_andesite" | "tuff" | "polished_tuff"
        | "tuff_bricks" | "chiseled_tuff"
        | "chiseled_tuff_bricks" | "deepslate"
        | "cobbled_deepslate" | "polished_deepslate"
        | "deepslate_bricks" | "deepslate_tiles"
        | "cracked_deepslate_bricks"
        | "cracked_deepslate_tiles"
        | "chiseled_deepslate" | "cobblestone"
        | "infested_stone" | "infested_cobblestone"
        | "infested_stone_bricks"
        | "infested_mossy_stone_bricks"
        | "infested_cracked_stone_bricks"
        | "infested_chiseled_stone_bricks"
        | "infested_deepslate" | "packed_mud"
        | "mossy_cobblestone" | "stone_bricks"
        | "mossy_stone_bricks" | "cracked_stone_bricks"
        | "chiseled_stone_bricks" | "smooth_stone"
        | "sandstone" | "chiseled_sandstone"
        | "cut_sandstone" | "smooth_sandstone"
        | "red_sandstone" | "chiseled_red_sandstone"
        | "cut_red_sandstone" | "smooth_red_sandstone"
        | "bricks" | "mud_bricks" | "nether_bricks"
        | "cracked_nether_bricks"
        | "chiseled_nether_bricks" | "red_nether_bricks"
        | "quartz_block" | "chiseled_quartz_block"
        | "quartz_bricks" | "quartz_pillar"
        | "smooth_quartz" | "prismarine"
        | "prismarine_bricks" | "dark_prismarine"
        | "sea_lantern" | "purpur_block"
        | "purpur_pillar" | "end_stone"
        | "end_stone_bricks" | "blackstone"
        | "gilded_blackstone" | "polished_blackstone"
        | "polished_blackstone_bricks"
        | "cracked_polished_blackstone_bricks"
        | "chiseled_polished_blackstone" | "basalt"
        | "polished_basalt" | "smooth_basalt"
        | "calcite" | "dripstone_block" | "amethyst_block"
        | "budding_amethyst" | "sculk" | "sculk_catalyst"
        | "moss_block" | "pale_moss_block" | "dirt"
        | "coarse_dirt" | "rooted_dirt"
        | "dirt_with_roots" | "grass_block"
        | "podzol" | "mycelium" | "mud"
        | "muddy_mangrove_roots" | "clay" | "gravel"
        | "sand" | "red_sand" | "suspicious_sand"
        | "suspicious_gravel" | "snow_block" | "ice"
        | "packed_ice" | "blue_ice" | "frosted_ice"
        | "magma_block" | "obsidian" | "crying_obsidian"
        | "bedrock" | "barrier" | "netherrack"
        | "crimson_nylium" | "warped_nylium"
        | "soul_sand" | "soul_soil" | "glowstone"
        | "shroomlight" | "ochre_froglight"
        | "verdant_froglight" | "pearlescent_froglight"
        | "nether_wart_block" | "warped_wart_block"
        | "terracotta" | "hardened_clay"
        | "stained_hardened_clay" | "concrete_powder"
        | "glass" | "tinted_glass"
        | "resin_block" | "resin_bricks"
        | "chiseled_resin_bricks"
        // Mineral / storage full cubes.
        | "coal_block" | "iron_block" | "gold_block"
        | "diamond_block" | "emerald_block"
        | "lapis_block" | "redstone_block"
        | "netherite_block" | "raw_iron_block"
        | "raw_copper_block" | "raw_gold_block"
        | "bone_block" | "dried_kelp_block"
        | "honeycomb_block" | "ancient_debris"
        | "heavy_core"
        | "slime_block" | "honey_block" | "bamboo_block"
        | "stripped_bamboo_block" | "melon" | "melon_block"
        | "hay_block" | "pumpkin" | "carved_pumpkin"
        | "jack_o_lantern" | "tnt" | "sponge"
        | "wet_sponge" | "shulker_box"
        // Functional full cubes (inset-top furniture
        // stays in the non-sturdy remap below).
        | "crafting_table" | "furnace" | "blast_furnace"
        | "smoker" | "barrel" | "bookshelf"
        | "chiseled_bookshelf" | "dispenser" | "dropper"
        | "observer" | "piston" | "sticky_piston"
        | "note_block" | "jukebox" | "target"
        | "smithing_table" | "fletching_table"
        | "cartography_table" | "loom" | "spawner"
        | "mob_spawner" | "trial_spawner" | "vault"
        | "crafter" | "lodestone" | "respawn_anchor"
        | "beacon" | "redstone_lamp" | "bee_nest"
        | "beehive"
        | "reinforced_deepslate" | "command_block"
        | "chain_command_block"
        | "repeating_command_block" | "structure_block"
        | "jigsaw"
        // Bedrock registry spellings (colour/species
        // carried as state, lit_* split ids): wool/
        // concrete/stained_glass, planks/log/log2/wood,
        // stonebrick/brick_block/nether_brick/
        // red_nether_brick/end_bricks, magma/slime,
        // quartz_ore, lit ore/furnace/lamp/pumpkin,
        // noteblock, undyed shulker box.
        | "wool" | "concrete" | "stained_glass"
        | "planks" | "log" | "log2" | "wood"
        | "stonebrick" | "brick_block" | "nether_brick"
        | "red_nether_brick" | "end_bricks" | "magma"
        | "slime" | "quartz_ore" | "lit_redstone_ore"
        | "lit_deepslate_redstone_ore" | "lit_furnace"
        | "lit_blast_furnace" | "lit_smoker"
        | "lit_redstone_lamp" | "lit_pumpkin"
        | "noteblock" | "undyed_shulker_box")
}

/// Name+state sturdy classification (module header):
/// known non-sturdy families the features.rs veg
/// palette does not carry would otherwise read as
/// sturdy `stone` there, so answer them as
/// `snow_layer` (palette, non-sturdy, non-air:
/// refuses support, blocks a candidate cell).
/// Mirrors features.rs `is_non_sturdy`;
/// palette-present names keep their own
/// classification either way, so remapping them too
/// is outcome-identical. Slab/stairs/fence/wall/
/// trapdoor/scaffolding are categorically non-sturdy
/// here whatever their state. Snow (`snow` /
/// `snow_layer`) is sturdy only with explicit
/// full 8-layer state (`layers=8` / Bedrock
/// `height=7`, answered as palette
/// `snow_block`) -- the same rule features.rs
/// height/survives applies, so a pile, a
/// heightmap hit and a survives check never
/// disagree on snow support. Bare or
/// fewer-layer snow is not sturdy. Unknown names and
/// malformed state fail closed to the sentinel,
/// never default stone:
/// only `pile_known_sturdy` names pass through.
/// `dirt_path`/`grass_path` coin-flip support is
/// canonicalised to `dirt_path` (the only path
/// name Horizon binds); air/water/lava pass
/// through unchanged. Melon
/// audit:
/// `melon_stem` alone is remapped because the stem
/// is a non-sturdy crop; `melon_block` is
/// deliberately absent — it is the full-cube fruit,
/// and the adapter aliases it to palette `melon`
/// (sturdy), so a pile may stand on an existing
/// melon exactly as on grass (pinned by test).
/// Adding `melon_block` here would wrongly refuse
/// that support and block the upper pile layer.
fn pile_reader_name(name: &'static str) -> &'static str {
    // Name+state: `snow_layer[layers=8]`, split by
    // `parse_pile_reader_name_state`. Malformed
    // bracket form is unknown — fail closed to
    // the sentinel, never stone.
    let Some((short, state)) =
        parse_pile_reader_name_state(name)
    else {
        return "snow_layer";
    };
    // Snow, 8 layers only: `snow` and
    // `snow_layer` alike are sturdy only at a
    // full 8 layers (Java `layers=8`, Bedrock
    // `height=7`); bare/fewer-layer snow is not
    // support, matching features.rs
    // height/survives. Full snow is answered as
    // palette `snow_block`, the sturdy full
    // cube, so the adapter cannot re-read it as
    // the layer. Invalid/contradictory snow
    // state never reaches here: the parser
    // already failed it closed above.
    if matches!(short, "snow" | "snow_layer") {
        let full = state.is_some_and(|state| {
            pile_state_value(state, "layers") == Some("8")
                || pile_state_value(state, "height")
                    == Some("7")
        });
        return if full { "snow_block" } else { "snow_layer" };
    }
    // Coin-flip path: Horizon binds only
    // `minecraft:dirt_path` (vendored
    // block_pile.rs), so canonicalise both
    // spellings (Bedrock `grass_path`, prefixed
    // or not) to `dirt_path` here instead of
    // relying on the adapter alias; fluids/air
    // pass through. A stated variant is not a
    // known spelling.
    if state.is_none()
        && matches!(short, "dirt_path" | "grass_path")
    {
        return "dirt_path";
    }
    if state.is_none()
        && matches!(short,
            "air" | "cave_air" | "void_air" | "water"
            | "lava" | "flowing_water"
            | "flowing_lava")
    {
        return name;
    }
    let non_sturdy = matches!(short,
        // Plain Bedrock spellings + palette-absent
        // exact names from `is_non_sturdy`.
        "leaves" | "leaves2" | "carpet" | "sapling"
        | "button" | "pressure_plate" | "candle"
        | "coral" | "coral_fan" | "coral_wall_fan"
        | "standing_sign" | "wall_sign" | "hanging_sign"
        | "glass_pane" | "fence_gate" | "skull"
        | "torch" | "soul_torch" | "redstone_torch"
        | "unlit_redstone_torch" | "lantern"
        | "soul_lantern" | "lever" | "tripwire"
        | "trip_wire" | "tripwire_hook" | "cobweb"
        | "web" | "frame" | "glow_frame" | "ladder"
        | "chain" | "end_rod" | "lightning_rod"
        | "bell" | "bed" | "banner" | "standing_banner"
        | "wall_banner" | "flower_pot" | "cake"
        | "candle_cake" | "campfire" | "soul_campfire"
        | "calibrated_sculk_sensor" | "frogspawn"
        | "nether_portal" | "portal" | "end_portal"
        | "end_gateway" | "light_block" | "structure_void"
        | "brewing_stand" | "conduit" | "iron_bars"
        | "dragon_egg" | "turtle_egg" | "sniffer_egg"
        | "sea_pickle" | "rail" | "powered_rail"
        | "golden_rail" | "detector_rail"
        | "activator_rail" | "wheat" | "carrots"
        | "potatoes" | "beetroot" | "melon_stem"
        | "pumpkin_stem" | "torchflower_crop"
        | "pitcher_crop" | "powered_repeater"
        | "unpowered_repeater" | "powered_comparator"
        | "unpowered_comparator" | "daylight_detector"
        | "daylight_detector_inverted" | "redstone_wire"
        // Furniture with no sturdy up face, same
        // class as `cake` / `brewing_stand` /
        // `conduit` / `bell` / `bed` above but
        // missing here and from `is_non_sturdy`:
        // chest shapes are inset from the cell
        // walls, cauldron/composter are open
        // vessels, and grindstone/lectern/hopper
        // tops are not full faces. None is in the
        // veg palette (`chest` is, but the adapter
        // classifies it sturdy), so a pile could
        // float on a village chest or composter.
        // Full-cube furniture (`barrel`,
        // `shulker_box`, smithing/fletching/
        // cartography tables, `loom`) stays
        // sturdy and is deliberately absent.
        | "chest" | "trapped_chest" | "ender_chest"
        | "cauldron" | "composter" | "grindstone"
        | "lectern" | "hopper"
        // Same inset-top class, also palette-absent
        // and absent from `is_non_sturdy`: anvil
        // variants (top plate inset from the cell
        // walls), the enchanting table (inset top
        // slab) and the decorated pot (inset vessel,
        // like `flower_pot` above) have no sturdy
        // up face, so a pile floated on them.
        | "anvil" | "chipped_anvil" | "damaged_anvil"
        | "deprecated_anvil" | "enchanting_table"
        | "decorated_pot"
        // Thin/inset blocks with no sturdy up face
        // (top below the cell ceiling and/or inset
        // from the walls, like `daylight_detector`
        // / `cake` above) that were in neither this
        // remap nor, for the palette-absent ones,
        // any adapter classification, so they read
        // as sturdy `stone` and a pile floated on
        // them: crystal/sensor/stonecutter/dripstone
        // furniture, ground-cover and face-attached
        // plants, thin stalks/vines (exact `bamboo`
        // only — `bamboo_block` is a full cube and
        // stays sturdy), and fire. Full-cube
        // neighbours (`amethyst_block`, `sculk`,
        // `sculk_catalyst`, `bamboo_block`) are
        // deliberately absent.
        | "amethyst_cluster" | "sculk_sensor"
        | "stonecutter" | "pointed_dripstone"
        | "pink_petals" | "leaf_litter"
        | "wildflowers" | "glow_lichen"
        | "sculk_vein" | "hanging_roots"
        | "spore_blossom" | "lily_pad" | "waterlily"
        | "chorus_plant" | "chorus_flower"
        | "fire" | "soul_fire" | "sugar_cane"
        | "reeds" | "bamboo" | "cactus" | "vine"
        | "twisting_vines" | "twisting_vines_plant"
        | "weeping_vines" | "weeping_vines_plant"
        | "kelp" | "kelp_plant" | "seagrass"
        | "tall_seagrass" | "nether_wart"
        | "sweet_berry_bush"
        // Palette-present plants whose palette name
        // is not the spelling `is_non_sturdy`
        // checks, so the adapter classified them
        // sturdy and a pile floated on them:
        // palette `dead_bush` vs checked `deadbush`
        // (the Bedrock reader name, aliased to the
        // palette row), palette `small_dripleaf`
        // vs checked `small_dripleaf_block` (also
        // aliased in), and `big_dripleaf_stem` /
        // `cave_vines_plant` (incl. the Bedrock
        // body-with-berries alias target), which
        // `is_non_sturdy` never names at all —
        // only `big_dripleaf` / `cave_vines` are
        // listed there. All are thin plants with
        // no sturdy up face.
        | "dead_bush" | "deadbush"
        | "small_dripleaf" | "small_dripleaf_block"
        | "big_dripleaf_stem" | "cave_vines_plant"
        | "cave_vines_body_with_berries")
        // Doors have no sturdy face; trapdoors are
        // categorically non-sturdy below.
        || (short.ends_with("_door")
            && !short.ends_with("_trapdoor"))
        || short.ends_with("_carpet")
        || short.ends_with("_button")
        || short.ends_with("_pressure_plate")
        || short.ends_with("_candle")
        || short.ends_with("_candle_cake")
        || short.ends_with("_coral")
        || short.ends_with("_coral_fan")
        || short.ends_with("_coral_wall_fan")
        || short.ends_with("_standing_sign")
        || short.ends_with("_wall_sign")
        || short.ends_with("_hanging_sign")
        || short.ends_with("_sapling")
        || short.ends_with("_fence_gate")
        || short.ends_with("_glass_pane")
        || short.ends_with("_skull")
        || short.ends_with("_head")
        // Java variant families: only the Bedrock
        // base names above (`banner`, `bed`,
        // `standing_sign`/`wall_sign`, `torch`) were
        // remapped, so a Java-name reader's
        // `white_banner` / `white_bed` / `oak_sign` /
        // `wall_torch` / `redstone_wall_torch` fell
        // through to sturdy `stone` in the adapter
        // (none is in the veg palette or its alias
        // table), letting a pile stand on a banner,
        // bed, sign or wall torch. `_sign` also
        // covers the standing/wall/hanging suffixes
        // above; no sturdy block ends in any of
        // these. Amethyst buds mirror `is_non_sturdy`
        // (`_amethyst_bud`): palette-present but
        // force-solid there, so without this remap a
        // bud read as sturdy support.
        || short.ends_with("_banner")
        || short.ends_with("_bed")
        || short.ends_with("_sign")
        || short.ends_with("_wall_torch")
        || short.ends_with("_amethyst_bud")
        // Copper/iron variant families of exact
        // names above (`iron_bars`, `chain`,
        // `lantern`, `torch`): only the base
        // spellings were listed, so a reader's
        // `exposed_copper_bars` / `iron_chain` /
        // `waxed_oxidized_copper_lantern` /
        // `copper_torch` fell through to sturdy
        // `stone` in the adapter (none is in the
        // veg palette or its alias table), letting
        // a pile stand on bars, a chain, a lantern
        // or a torch. No sturdy block ends in
        // `_bars`/`_chain`/`_torch`, and
        // `copper_bulb` is a full cube and
        // deliberately unmatched. `_lantern` has
        // two sturdy full-cube exceptions,
        // `sea_lantern` and `jack_o_lantern`,
        // which must stay support; only hanging
        // lantern variants (copper/iron/soul)
        // are non-sturdy.
        || short.ends_with("_bars")
        || short.ends_with("_chain")
        || (short.ends_with("_lantern")
            && !matches!(short,
                "sea_lantern" | "jack_o_lantern"))
        || short.ends_with("_torch")
        // Java filled cauldrons (`water_cauldron`,
        // `lava_cauldron`, `powder_snow_cauldron`)
        // share the empty cauldron's open shape.
        || short.ends_with("_cauldron")
        || short.starts_with("potted_")
        // Categorically non-sturdy support whatever
        // the state (closed trapdoor, double/top
        // slab, straight stairs, fence/wall post,
        // scaffolding): no full sturdy up face for
        // a pile. `_fence` does not match
        // `fence_gate` (already above), `_wall`
        // does not match wall_torch/sign/banner.
        // Bedrock numbered slab families
        // (`stone_block_slab2`..`4` and their
        // `double_` forms) do not end in `_slab`:
        // refuse them by this family rule itself,
        // not merely as unknown names, so a later
        // palette/known-sturdy addition cannot
        // turn them into pile support.
        || short == "scaffolding"
        || short == "slab" || short.ends_with("_slab")
        || short.ends_with("_slab2")
        || short.ends_with("_slab3")
        || short.ends_with("_slab4")
        || short == "stairs" || short.ends_with("_stairs")
        || short == "fence" || short.ends_with("_fence")
        || short == "wall" || short.ends_with("_wall")
        || short == "trapdoor"
        || short.ends_with("_trapdoor")
        || short.ends_with("_leaves");
    if non_sturdy {
        "snow_layer"
    } else if pile_known_sturdy(short) {
        // Bare known name passes verbatim (prefix
        // kept); a stated one (`hay_block[axis=y]`)
        // passes as its bare short name, a slice of
        // the &'static reader answer, so the
        // adapter sees a palette/alias name.
        if state.is_some() { short } else { name }
    } else {
        // Unknown name: fail closed. Returning it
        // would let the adapter default it to
        // sturdy stone; the sentinel refuses
        // support and blocks a candidate cell.
        "snow_layer"
    }
}


#[cfg(all(test, feature = "g1-tests"))]
mod sturdy_classification_tests {
    use super::*;

    pub(super) fn pile_on(support: &'static str)
        -> HorizonFeatureOutcome
    {
        horizon_block_pile_cells(
            "melon", (0, 64, 0),
            &mut LegacyRandom::new(42),
            |_, y, _| match y {
                ..=62 => Some("grass_block"),
                63 => Some(support),
                _ => None,
            },
        ).unwrap()
    }

    #[test]
    fn snow_eight_layers_sturdy_fewer_not() {
        // Snow is sturdy only at a full 8 layers
        // (Java layers=8, Bedrock height=7), for
        // `snow` and `snow_layer` alike -- parity
        // with features.rs height/survives. Bare
        // or fewer-layer snow is not support.
        // Sturdy arms must match grass
        // support cell-for-cell and stream-for-stream.
        for support in [
            "snow_layer[layers=8]", "snow[layers=8]",
            "minecraft:snow[height=7]",
            "minecraft:snow_layer[layers=8]",
            "snow_layer[height=7]",
            "snow_layer[covered_bit=0,height=7]",
            "snow_layer[covered_bit=1,height=7]",
            "snow_layer[layers=8,height=7]",
            "snow_block",
        ] {
            assert_eq!(
                pile_reader_name(support), "snow_block",
                "{support}");
            let mut want_rng = LegacyRandom::new(42);
            let want = horizon_block_pile_cells(
                "melon", (0, 64, 0), &mut want_rng,
                |_, y, _| {
                    if y <= 63 { Some("grass_block") }
                    else { None }
                },
            ).unwrap();
            assert!(!want.cells.is_empty());
            let mut rng = LegacyRandom::new(42);
            let out = horizon_block_pile_cells(
                "melon", (0, 64, 0), &mut rng,
                |_, y, _| {
                    if y <= 63 { Some(support) }
                    else { None }
                },
            ).unwrap();
            assert_eq!(out.cells, want.cells, "{support}");
            assert_eq!(rng.next_long(), want_rng.next_long(),
                       "{support} stream");
        }
        for support in [
            "snow_layer", "snow", "minecraft:snow",
            "snow[layers=1]", "snow[height=0]",
            "snow_layer[layers=1]",
            "snow_layer[layers=7]", "snow_layer[height=0]",
            "snow_layer[height=6]",
            "snow_layer[layers=7,height=6]",
            "powder_snow",
        ] {
            assert_eq!(
                pile_reader_name(support), "snow_layer",
                "{support}");
            let out = pile_on(support);
            assert!(out.placed, "{support}");
            assert!(out.cells.is_empty(),
                    "{support}: {:?}", out.cells);
        }
    }

    #[test]
    fn snow_eight_layers_three_key_order_sturdy_pin() {
        // Three-key order pin: full snow stated
        // redundantly as Java `layers=8` AND
        // Bedrock `height=7` beside `covered_bit`
        // is sturdy in every key order, either
        // snow spelling, covered or not -- the
        // sturdy verdict reads the agreed full
        // state, never key position. The near-full
        // agreed pair (`layers=7,height=6`, seven
        // layers) refuses in every order too, so
        // no ordering promotes it to support.
        for support in [
            "snow_layer[layers=8,height=7,covered_bit=0]",
            "snow_layer[layers=8,covered_bit=1,height=7]",
            "snow_layer[height=7,layers=8,covered_bit=0]",
            "snow_layer[height=7,covered_bit=1,layers=8]",
            "snow_layer[covered_bit=0,layers=8,height=7]",
            "snow_layer[covered_bit=1,height=7,layers=8]",
            "snow[layers=8,height=7,covered_bit=1]",
            "snow[covered_bit=0,height=7,layers=8]",
            "minecraft:snow_layer[height=7,covered_bit=0,layers=8]",
            "minecraft:snow[covered_bit=1,layers=8,height=7]",
        ] {
            assert_eq!(
                pile_reader_name(support), "snow_block",
                "{support} full 8-layer snow not sturdy");
            assert!(!pile_on(support).cells.is_empty(),
                    "{support} full snow refused pile");
        }
        for support in [
            "snow_layer[layers=7,height=6,covered_bit=1]",
            "snow_layer[layers=7,covered_bit=0,height=6]",
            "snow_layer[height=6,layers=7,covered_bit=1]",
            "snow_layer[height=6,covered_bit=0,layers=7]",
            "snow_layer[covered_bit=1,layers=7,height=6]",
            "snow_layer[covered_bit=0,height=6,layers=7]",
            "snow[layers=7,height=6,covered_bit=0]",
            "minecraft:snow[covered_bit=1,height=6,layers=7]",
        ] {
            assert_eq!(
                pile_reader_name(support), "snow_layer",
                "{support} 7-layer snow sturdy");
            let out = pile_on(support);
            assert!(out.placed, "{support}");
            assert!(out.cells.is_empty(),
                    "{support}: {:?}", out.cells);
        }
    }
    #[test]
    fn snow_only_eight_layers_numbered_slabs_refuse() {
        // Exhaustive fewer-layer snow: every Java
        // `layers=1..=7` and Bedrock `height=0..=6`,
        // both spellings, is not support -- only
        // a full 8 layers (`layers=8` /
        // `height=7`, pinned above) is sturdy. A
        // threshold drift (`>= 7` layers,
        // `>= 6` height) or a single-value
        // special case fails here, covered or not.
        for support in [
            "snow[layers=1]", "snow[layers=2]",
            "snow[layers=3]", "snow[layers=4]",
            "snow[layers=5]", "snow[layers=6]",
            "snow[layers=7]",
            "snow_layer[layers=1]",
            "snow_layer[layers=2]",
            "snow_layer[layers=3]",
            "snow_layer[layers=4]",
            "snow_layer[layers=5]",
            "snow_layer[layers=6]",
            "snow_layer[layers=7]",
            "snow[height=0]", "snow[height=1]",
            "snow[height=2]", "snow[height=3]",
            "snow[height=4]", "snow[height=5]",
            "snow[height=6]",
            "snow_layer[height=0]",
            "snow_layer[height=1]",
            "snow_layer[height=2]",
            "snow_layer[height=3]",
            "snow_layer[height=4]",
            "snow_layer[height=5]",
            "snow_layer[height=6]",
            "snow_layer[covered_bit=1,height=6]",
            "snow[layers=7,covered_bit=1]",
        ] {
            assert_eq!(
                pile_reader_name(support), "snow_layer",
                "{support} fewer-layer snow sturdy");
            let out = pile_on(support);
            assert!(out.placed, "{support}");
            assert!(out.cells.is_empty(),
                    "{support}: {:?}", out.cells);
        }
        // Bedrock numbered slab families do not
        // end in `_slab`: refused by the
        // categorical slab rule itself (the
        // sentinel return also blocks a candidate
        // cell), not merely as unknown names.
        // Stated slab/stairs/fence variants refuse
        // whatever their state, prefixed or not.
        for support in [
            "stone_block_slab2", "stone_block_slab3",
            "stone_block_slab4",
            "double_stone_block_slab2",
            "double_stone_block_slab3",
            "double_stone_block_slab4",
            "minecraft:stone_block_slab2",
            "stone_block_slab2[type=double]",
            "oak_slab[type=bottom]",
            "minecraft:oak_slab[type=double]",
            "oak_stairs[half=bottom,shape=straight]",
            "oak_stairs[half=top,shape=inner_left]",
            "oak_fence[north=true,south=true]",
            "fence[wood_type=oak]",
            "minecraft:oak_fence",
        ] {
            assert_eq!(
                pile_reader_name(support), "snow_layer",
                "{support} not refused");
            let out = pile_on(support);
            assert!(out.placed, "{support}");
            assert!(out.cells.is_empty(),
                    "{support}: {:?}", out.cells);
        }
    }

    #[test]
    fn snow_height_survives_state_aware_sturdy_and_stamp() {
        // State-aware snow, height-first key order
        // with `covered_bit` beside it (the covered-
        // first spellings are pinned above): cover
        // never changes the sturdy verdict -- full
        // Bedrock `height=7` is support in either
        // spelling/prefix, `height=6` (7 layers)
        // refuses however it is covered or ordered.
        for support in [
            "snow_layer[height=7,covered_bit=1]",
            "snow[height=7,covered_bit=0]",
            "minecraft:snow_layer[height=7,covered_bit=1]",
        ] {
            assert_eq!(
                pile_reader_name(support), "snow_block",
                "{support} full snow not sturdy");
            assert!(!pile_on(support).cells.is_empty(),
                    "{support} full snow refused pile");
        }
        for support in [
            "snow_layer[height=6,covered_bit=1]",
            "snow[covered_bit=1,height=6]",
            "minecraft:snow[height=6,covered_bit=0]",
        ] {
            assert_eq!(
                pile_reader_name(support), "snow_layer",
                "{support} near-full snow sturdy");
            let out = pile_on(support);
            assert!(out.placed, "{support}");
            assert!(out.cells.is_empty(),
                    "{support}: {:?}", out.cells);
        }
        // The same state-aware height survives the
        // Bedrock stamp: an existing taller/covered
        // cell is never shrunk or uncovered by a
        // fresh 1-layer pile cell merged beside it,
        // and a fresh full pile still raises a
        // near-full existing cell to height 7.
        for (props, covered, height) in [
            (vec![("layers", "1"), ("height", "6"),
                  ("covered_bit", "1")], "1", "6"),
            (vec![("height", "7"), ("layers", "2"),
                  ("covered_bit", "0")], "0", "7"),
            (vec![("layers", "8"), ("height", "6"),
                  ("covered_bit", "1")], "1", "7"),
        ] {
            assert_eq!(
                bedrock_pile_cell("snow_layer", &props),
                Some(("minecraft:snow_layer",
                      vec![("covered_bit".into(),
                            covered.into()),
                           ("height".into(),
                            height.into())])),
                "{props:?} height did not survive");
        }
    }

    #[test]
    fn snow_sturdy_only_eight_layers_slab_stairs_fence_refused() {
        // Combined pin: snow support requires a
        // full 8 layers (Java `layers=8` / Bedrock
        // `height=7`, covered or not); 7 layers /
        // height 6 refuse. Slab/stairs/fence refuse
        // categorically, including the bare family
        // names and stated/prefixed forms, so no
        // state or spelling makes them support.
        for support in [
            "snow[layers=8]",
            "snow_layer[height=7]",
            "snow[covered_bit=1,layers=8]",
        ] {
            assert_eq!(
                pile_reader_name(support), "snow_block",
                "{support} full snow not sturdy");
            assert!(!pile_on(support).cells.is_empty(),
                    "{support} full snow refused pile");
        }
        for support in [
            "snow[layers=7]", "snow_layer[height=6]",
            "slab", "stairs", "fence",
            "minecraft:slab", "minecraft:stairs",
            "minecraft:fence", "slab[type=double]",
            "stairs[half=top]", "fence[north=true]",
        ] {
            assert_eq!(
                pile_reader_name(support), "snow_layer",
                "{support} not refused");
            let out = pile_on(support);
            assert!(out.placed, "{support}");
            assert!(out.cells.is_empty(),
                    "{support}: {:?}", out.cells);
        }
    }

    #[test]
    fn bracket_form_reader_parser_snow_and_malformed() {
        // Well-formed bracket forms split into
        // (short, state); bare names carry no state.
        for (name, want) in [
            ("snow_layer[layers=8]",
             ("snow_layer", Some("layers=8"))),
            ("minecraft:snow_layer[height=7]",
             ("snow_layer", Some("height=7"))),
            ("snow[layers=8]",
             ("snow", Some("layers=8"))),
            ("snow_layer[covered_bit=0,height=7]",
             ("snow_layer",
              Some("covered_bit=0,height=7"))),
            ("hay_block[axis=y]",
             ("hay_block", Some("axis=y"))),
            ("snow_layer[layers=8,height=7]",
             ("snow_layer",
              Some("layers=8,height=7"))),
            ("snow_layer", ("snow_layer", None)),
            ("minecraft:stone", ("stone", None)),
        ] {
            assert_eq!(
                parse_pile_reader_name_state(name),
                Some(want), "{name}");
        }
        // Malformed bracket form fails closed:
        // parser `None`, and the sturdy classifier
        // answers the non-sturdy sentinel, never
        // sturdy stone / full-snow `snow_block`.
        for name in [
            "snow_layer[layers=8",
            "snow_layer[layers=8]]",
            "snow_layer[]",
            "snow_layer[layers]",
            "snow_layer[=8]",
            "snow_layer[layers=]",
            "snow_layer[layers=8,]",
            "snow_layer[,layers=8]",
            "snow_layer[layers=8]extra",
            "snow_layer[layers=8][height=7]",
            "snow_layer[[layers=8]]",
            "[layers=8]",
            "Snow_layer[layers=8]",
            "foo:snow_layer[layers=8]",
            "minecraft:",
            "",
            "stone]",
            // Repeated key is malformed, never
            // last-wins sturdy.
            "snow_layer[layers=8,layers=8]",
            "snow_layer[layers=1,layers=8]",
            "snow_layer[layers=8,layers=1]",
            "stone[axis=y,axis=x]",
            // Contradictory / out-of-range /
            // unknown-key snow state fails closed
            // in parser and classifier alike.
            "snow_layer[layers=1,height=7]",
            "snow_layer[layers=8,height=0]",
            "snow[layers=1,height=7]",
            "snow_layer[layers=9]",
            "snow_layer[layers=0]",
            "snow_layer[height=8]",
            "snow_layer[layers=08]",
            "snow_layer[covered_bit=2,height=7]",
            "snow_layer[foo=bar,layers=8]",
            "snow[axis=y]",
            // Whitespace / doubled `=` drift.
            "snow_layer[layers=8 ]",
            "snow_layer[ layers=8]",
            "snow_layer[layers =8]",
            "stone[axis==y]",
            "stone[a=b=c]",
            " stone",
            "stone ",
            // Bracket-shape drift on a sturdy name:
            // stray/doubled brackets, empty pairs,
            // junk after the closing bracket.
            "]",
            "stone]]",
            "stone[[axis=y]",
            "stone[axis=y]]",
            "stone[,]",
            "stone[axis=y,,foo=bar]",
            "minecraft:stone[axis=y]extra",
            "stone[axis=y]stone[foo=bar]",
            // Explicit bracket-guard forms: doubled /
            // nested / misplaced brackets, a bracket
            // inside a pair, junk bracket groups after
            // a well-formed close.
            "stone[[axis=y]]",
            "stone[axis=[y]]",
            "stone[axis=y[]]",
            "stone][axis=y]",
            "stone]axis=y[",
            "[stone[axis=y]]",
            "minecraft:[axis=y]",
            "minecraft:stone[axis=y]]",
            "stone[axis=y] [foo=bar]",
            "stone[axis=y],foo=bar]",
            "stone[axis=y]extra[foo=bar]",
            "snow_layer[[layers=8]",
            "snow_layer[layers=8][layers=8]",
        ] {
            assert_eq!(
                parse_pile_reader_name_state(name),
                None, "{name} parsed");
            assert_eq!(
                pile_reader_name(name), "snow_layer",
                "{name} not fail-closed");
            // Sentinel is not just a name verdict:
            // as support it must place no pile cell.
            let out = pile_on(name);
            assert!(out.placed, "{name}");
            assert!(out.cells.is_empty(),
                    "{name}: {:?}", out.cells);
        }
        // Snow sturdy classification through the
        // parser: only full 8-layer state supports,
        // for `snow` exactly as for `snow_layer`
        // (height/survives parity); bare snow and
        // contradictory state refuse.
        assert_eq!(
            pile_reader_name("snow_layer[layers=8]"),
            "snow_block");
        assert_eq!(
            pile_reader_name("snow[layers=8]"),
            "snow_block");
        assert_eq!(
            pile_reader_name("snow_layer[layers=7]"),
            "snow_layer");
        assert_eq!(pile_reader_name("snow"),
                   "snow_layer");
        assert_eq!(
            pile_reader_name(
                "snow_layer[layers=1,height=7]"),
            "snow_layer");
    }

    #[test]
    fn bracket_malformed_sentinel_blocks_candidate() {
        // Candidate-cell half of the bracket-malformed
        // pin above (which only puts the malformed
        // name under the pile as support): the
        // sentinel is non-air, so a bracket-malformed
        // answer occupying the candidate layer must
        // block the pile, not stamp through it. This
        // matters most for air-spelled malformations
        // (`air[]`, `minecraft:air[x=y`): only the
        // exact air spellings normalise to `None` in
        // `pile_reader_answer`, so these must reach
        // the adapter as the `snow_layer` sentinel.
        // Treating malformed as air would still pass
        // every support-side empty-pile assert while
        // placing here on sturdy grass.
        for name in [
            "air[]", "air[", "minecraft:air[x=y",
            "cave_air[]", "void_air[foo=bar]]",
            "stone[axis=y", "stone[axis=y]]",
            "stone[[axis=y]", "stone[]",
            "snow_layer[layers=8",
            "snow_layer[layers=8]extra",
            "[axis=y]", "stone]", "]stone[",
            "minecraft:stone[axis=y][foo=bar]",
        ] {
            assert_eq!(
                parse_pile_reader_name_state(name),
                None, "{name} parsed");
            assert_eq!(
                pile_reader_name(name), "snow_layer",
                "{name} not fail-closed");
            // Support side: no pile stands on it.
            assert!(pile_on(name).cells.is_empty(),
                    "{name}: placed on sentinel");
            // Candidate side: no pile stamps
            // through it onto sturdy grass below.
            let out = horizon_block_pile_cells(
                "melon", (0, 64, 0),
                &mut LegacyRandom::new(42),
                |_, y, _| match y {
                    ..=63 => Some("grass_block"),
                    64 => Some(name),
                    _ => None,
                },
            ).unwrap();
            assert!(out.placed, "{name}");
            assert!(out.cells.is_empty(),
                    "candidate {name}: {:?}", out.cells);
        }
        // Controls: exact air spellings (and `None`)
        // at the candidate layer are open and place,
        // so the empty piles above are the sentinel
        // blocking, not a refused pile wholesale.
        for candidate in
            [Some("air"), Some("minecraft:cave_air"), None]
        {
            let out = horizon_block_pile_cells(
                "melon", (0, 64, 0),
                &mut LegacyRandom::new(42),
                |_, y, _| match y {
                    ..=63 => Some("grass_block"),
                    64 => candidate,
                    _ => None,
                },
            ).unwrap();
            assert!(
                !out.cells.is_empty(),
                "air control {candidate:?} refused");
        }
    }

    #[test]
    fn sturdy_bracket_malformed_shapes_fail_closed() {
        // Bracket-shape drift beyond the pins above:
        // a second/trailing bracket group, an empty
        // key or value in any pair position, tab/CR
        // whitespace inside or after the brackets,
        // non-bracket delimiters (curly/paren/
        // fullwidth), `;`/`&` pair separators,
        // quoted keys/values, and `=`/`,`/`.`/`/`
        // or doubled-namespace junk hugging the
        // brackets are all malformed -- never a
        // well-formed unknown for palette routing
        // to default to sturdy `stone`, and never
        // full (sturdy) snow. Parser `None`
        // exactly, sentinel routing, no pile on it
        // as support, no stamp through it as the
        // candidate cell.
        for name in [
            // Second / trailing / leading bracket
            // groups around a well-formed pair.
            "stone[axis=y][]", "stone[axis=y][",
            "stone[axis=y]]extra[", "stone[]axis=y]",
            "stone[axis=y] ]", "][axis=y]",
            "stone] [axis=y]",
            "minecraft:stone[[axis=y]]",
            "snow_layer[layers=8][]",
            "snow_layer[layers=8][covered_bit=0]",
            // Namespace colon drift beside brackets.
            ":stone[axis=y]", "minecraft:stone:[axis=y]",
            "stone:[axis=y]", "snow_layer:[layers=8]",
            "minecraft::stone[axis=y]",
            "minecraft:minecraft:stone[axis=y]",
            // Punctuation hugging the bracket pair:
            // a stray `=`/`,`/`.`/`/` before the
            // name or after the closing bracket.
            "stone[axis=y]=", "stone=[axis=y]",
            "snow_layer[layers=8]=",
            ",stone[axis=y]", "stone[axis=y].",
            "stone.[axis=y]", "stone[axis=y]/",
            // Empty key/value, bare key in a later
            // pair, doubled separators/equals.
            "stone[=]", "stone[,=]", "stone[==y]",
            "stone[axis==]", "stone[axis=,foo=bar]",
            "stone[axis=y,=bar]", "stone[axis=y,foo]",
            "stone[axis,foo=bar]", "stone[axis=y,,]",
            "stone[,,axis=y]",
            "snow_layer[layers=8,covered_bit=]",
            // Tab/CR/LF whitespace: inside the pair,
            // between name and bracket, after `]`.
            "stone[\taxis=y]", "stone[axis=y\t]",
            "stone\t[axis=y]", "stone[axis=y]\t",
            "stone[axis=y]\r", "stone[axis=y\n]",
            "snow_layer[layers=8\t]",
            "snow_layer[layers=8]\n",
            // Wrong delimiters / separators / quotes
            // are not bracket state at all.
            "stone{axis=y}", "stone(axis=y)",
            "stone\u{ff3b}axis=y\u{ff3d}",
            "snow_layer{layers=8}",
            "snow_layer(layers=8)",
            "stone[axis=y;foo=bar]",
            "stone[axis=y&foo=bar]",
            "snow_layer[layers=8;covered_bit=0]",
            "stone[\"axis\"=y]", "stone[axis='y']",
            "snow_layer[layers=\"8\"]",
        ] {
            assert_eq!(
                parse_pile_reader_name_state(name),
                None, "{name:?} parsed");
            assert_eq!(
                pile_reader_name(name), "snow_layer",
                "{name:?} not fail-closed");
            assert!(pile_on(name).cells.is_empty(),
                    "{name:?}: placed on sentinel");
            let out = horizon_block_pile_cells(
                "melon", (0, 64, 0),
                &mut LegacyRandom::new(42),
                |_, y, _| match y {
                    ..=63 => Some("grass_block"),
                    64 => Some(name),
                    _ => None,
                },
            ).unwrap();
            assert!(out.placed, "{name:?}");
            assert!(out.cells.is_empty(),
                    "candidate {name:?}: {:?}", out.cells);
        }
        // Controls: the canonical bracket forms the
        // shapes above drift from still parse and
        // support, so this cannot pass by refusing
        // stated sturdy/full-snow names wholesale.
        for (name, routed) in [
            ("hay_block[axis=y]", "hay_block"),
            ("minecraft:stone", "minecraft:stone"),
            ("snow_layer[layers=8]", "snow_block"),
            ("snow_layer[covered_bit=0,height=7]",
             "snow_block"),
        ] {
            assert!(
                parse_pile_reader_name_state(name)
                    .is_some(),
                "{name} refused");
            assert_eq!(
                pile_reader_name(name), routed, "{name}");
            assert!(
                !pile_on(name).cells.is_empty(),
                "{name} sturdy control refused");
        }
    }

    #[test]
    fn bracket_shape_malformed_routes_to_sentinel() {
        // Shape-malformed name/state used to parse
        // as well-formed: `pile_reader_name` still
        // failed closed (unknown name), but palette
        // routing (`features.rs veg_state_id`, which
        // shares this parser) defaults a well-formed
        // unknown to sturdy `stone`, and a stated
        // sturdy name to its palette default -- so
        // `9stone` / `stone[foo=08]` read as stone
        // support there. Parser `None` is the exact
        // branch that routes palette lookup to the
        // non-sturdy `snow_layer` default and the
        // sturdy adapter to false; pin it, the
        // sentinel, and empty pile cells together.
        for name in [
            "9stone", "_stone", "stone_", "stone__block",
            "123", "minecraft:9stone[axis=y]",
            "stone[_=y]", "stone[axis_=y]",
            "stone[a__b=y]", "stone[axis=_y]",
            "stone[axis=y_]", "stone[axis=_]",
            "stone[axis=8x]", "stone[foo=08]",
            "stone[foo=00]", "hay_block[axis=_]",
            "oak_log[__axis=x]",
            "snow_layer[layers=_8]",
        ] {
            assert_eq!(
                parse_pile_reader_name_state(name),
                None, "{name} parsed");
            assert_eq!(
                pile_reader_name(name), "snow_layer",
                "{name} not fail-closed");
            let out = pile_on(name);
            assert!(out.placed, "{name}");
            assert!(out.cells.is_empty(),
                    "{name}: {:?}", out.cells);
        }
        // Overlong answer: malformed, not unknown.
        let long: &'static str = Box::leak(
            format!("stone[foo={}]", "a".repeat(260))
                .into_boxed_str());
        assert_eq!(
            parse_pile_reader_name_state(long), None);
        assert_eq!(pile_reader_name(long), "snow_layer");
        // digit_key_256_byte_boundary pin: the
        // >256-byte reject is a byte boundary, not
        // a rough cap, and it applies even when
        // every other shape rule passes -- a stated
        // sturdy `chiseled_bookshelf` whose
        // digit-bearing `slot_0_occupied` key parses
        // (pinned exactly below) must still fail
        // closed to the sentinel at 257 bytes,
        // while the identical answer at exactly
        // 256 bytes parses, routes sturdy and
        // supports. Padding rides in a second
        // well-formed pair so length is the only
        // variable; a `< 256` / `>= 256` off-by-one
        // or a digit-key rejection would flip one
        // side of this pair.
        let at_cap: &'static str = Box::leak(
            format!(
                "chiseled_bookshelf[slot_0_occupied=true,foo={}]",
                "a".repeat(211))
                .into_boxed_str());
        assert_eq!(at_cap.len(), 256);
        assert_eq!(
            parse_pile_reader_name_state(at_cap)
                .map(|(short, _)| short),
            Some("chiseled_bookshelf"));
        assert_eq!(
            pile_reader_name(at_cap),
            "chiseled_bookshelf");
        assert!(
            !pile_on(at_cap).cells.is_empty(),
            "256-byte digit-key control refused");
        let over_cap: &'static str = Box::leak(
            format!(
                "chiseled_bookshelf[slot_0_occupied=true,foo={}]",
                "a".repeat(212))
                .into_boxed_str());
        assert_eq!(over_cap.len(), 257);
        assert_eq!(
            parse_pile_reader_name_state(over_cap),
            None, "257-byte answer parsed");
        assert_eq!(
            pile_reader_name(over_cap), "snow_layer",
            "257-byte answer not fail-closed");
        assert!(pile_on(over_cap).cells.is_empty(),
                "placed on 257-byte sentinel");
        // Controls: well-formed stated sturdy names
        // still route to their palette/alias name
        // (enum and canonical-integer values alike),
        // and a well-formed Bedrock alias still
        // parses for the adapter's alias table.
        for (name, routed) in [
            ("hay_block[axis=y]", "hay_block"),
            ("oak_log[axis=x]", "oak_log"),
            ("note_block[note=0]", "note_block"),
            ("snow_layer[layers=8]", "snow_block"),
            ("minecraft:stone", "minecraft:stone"),
            ("melon_block", "melon_block"),
        ] {
            assert!(
                parse_pile_reader_name_state(name)
                    .is_some(),
                "{name} refused");
            assert_eq!(
                pile_reader_name(name), routed, "{name}");
            assert!(
                !pile_on(name).cells.is_empty(),
                "{name} sturdy control refused");
        }
        assert_eq!(
            parse_pile_reader_name_state("deadbush"),
            Some(("deadbush", None)));
        // Digit-bearing state keys are real palette
        // spellings (`slot_0_occupied`..
        // `slot_5_occupied`, `has_bottle_0`): a
        // stated sturdy `chiseled_bookshelf` must
        // parse and support, not fail closed to
        // the sentinel; the non-sturdy
        // `brewing_stand` still refuses by name.
        // A digit-led key stays malformed.
        for (name, routed) in [
            ("chiseled_bookshelf[facing=north,\
              slot_0_occupied=true]",
             "chiseled_bookshelf"),
            ("minecraft:chiseled_bookshelf[\
              slot_5_occupied=false]",
             "chiseled_bookshelf"),
        ] {
            assert_eq!(
                parse_pile_reader_name_state(name)
                    .map(|(short, _)| short),
                Some("chiseled_bookshelf"), "{name}");
            assert_eq!(
                pile_reader_name(name), routed, "{name}");
            assert!(
                !pile_on(name).cells.is_empty(),
                "{name} sturdy control refused");
        }
        assert_eq!(
            pile_reader_name(
                "brewing_stand[has_bottle_0=true]"),
            "snow_layer");
        // Digit-tailed keys (`has_bottle_0`/`_2`)
        // must parse as well-formed, not merely
        // route to the sentinel: `brewing_stand`
        // is non-sturdy by name, so the routed
        // name above is `snow_layer` whether the
        // state parsed or failed closed. Pin the
        // exact parse tuple so a key-shape change
        // rejecting a trailing digit (which would
        // also fail-close a stated sturdy name
        // carrying such a key in the shared
        // features.rs parser) is caught here.
        assert_eq!(
            parse_pile_reader_name_state(
                "brewing_stand[has_bottle_0=true,\
                 has_bottle_2=false]"),
            Some(("brewing_stand", Some(
                "has_bottle_0=true,\
                 has_bottle_2=false"))));
        assert_eq!(
            parse_pile_reader_name_state(
                "chiseled_bookshelf[\
                 slot_0_occupied=true]"),
            Some(("chiseled_bookshelf", Some(
                "slot_0_occupied=true"))));
        for name in [
            "stone[0axis=y]", "stone[axis1__x=y]",
            "chiseled_bookshelf[slot__0_occupied=true]",
            "chiseled_bookshelf[slot_0_occupied_=true]",
        ] {
            assert_eq!(
                parse_pile_reader_name_state(name),
                None, "{name} parsed");
            assert_eq!(
                pile_reader_name(name), "snow_layer",
                "{name} not fail-closed");
        }
        // State-VALUE digit/underscore shape, exact
        // parse tuples (not merely routed name):
        // a canonical integer is all digits with no
        // zero padding (`note=0`, `note=15` parse;
        // `08`/`00` above do not), and an enum word
        // is name-shaped, so an interior underscore
        // (`tip_merge`, a real dripstone thickness)
        // and digits after the leading letter
        // (`a1`, `a_1`: shape only, no palette value
        // is claimed) parse. `pointed_dripstone`
        // is non-sturdy by name, so its routed
        // sentinel alone cannot tell parsed from
        // fail-closed -- the tuple can, exactly as
        // for `brewing_stand` keys above.
        for (name, want) in [
            ("note_block[note=0]",
             ("note_block", Some("note=0"))),
            ("note_block[note=15]",
             ("note_block", Some("note=15"))),
            ("pointed_dripstone[thickness=tip_merge]",
             ("pointed_dripstone",
              Some("thickness=tip_merge"))),
            ("stone[foo=a1]",
             ("stone", Some("foo=a1"))),
            ("stone[foo=a_1]",
             ("stone", Some("foo=a_1"))),
        ] {
            assert_eq!(
                parse_pile_reader_name_state(name),
                Some(want), "{name}");
        }
        assert_eq!(
            pile_reader_name("note_block[note=15]"),
            "note_block");
        assert!(
            !pile_on("note_block[note=15]")
                .cells.is_empty(),
            "note=15 sturdy control refused");
        assert_eq!(
            pile_reader_name(
                "pointed_dripstone[thickness=tip_merge]"),
            "snow_layer");
        // Digit/underscore mixes are neither a
        // canonical integer nor a name-shaped enum:
        // underscore inside/after digits (`1_0`,
        // `1_`, `0_0`), underscore-led (`_1`, `_a1`,
        // `__`), doubled underscore (`a__b`,
        // `a__1`) and trailing underscore after a
        // digit (`a1_`) are malformed, never a
        // palette value -- parser `None`, sentinel
        // routing, no pile cell, even on sturdy
        // `stone`.
        for name in [
            "stone[foo=1_0]", "stone[foo=1_]",
            "stone[foo=0_0]", "stone[foo=_1]",
            "stone[foo=_a1]", "stone[foo=__]",
            "stone[foo=a__b]", "stone[foo=a__1]",
            "stone[foo=a1_]",
        ] {
            assert_eq!(
                parse_pile_reader_name_state(name),
                None, "{name} parsed");
            assert_eq!(
                pile_reader_name(name), "snow_layer",
                "{name} not fail-closed");
            assert!(pile_on(name).cells.is_empty(),
                    "{name}: placed on sentinel");
        }
        // state_value_digit_underscore_shape pin end
        // State-value zero padding, exact tuples:
        // a canonical integer is `0` alone or a
        // non-zero-led digit run, so interior /
        // trailing zeros (`10`, `100`) parse, but
        // any leading zero on a multi-digit value
        // (`00`, `01`, `007`, `010`, `015`) is
        // malformed -- no palette state spells a
        // value that way. This must hold in every
        // pair position and on snow, where
        // `height=07` / `layers=08` would be full
        // (sturdy) snow if read numerically, and
        // `covered_bit=00/01` must not smuggle a
        // full `height=7` past the parser: parser
        // `None` (exact, not merely routed name),
        // sentinel routing, no pile cell, even on
        // known-sturdy `stone` / `note_block`.
        for (name, want) in [
            ("note_block[note=1]",
             ("note_block", Some("note=1"))),
            ("note_block[note=10]",
             ("note_block", Some("note=10"))),
            ("stone[foo=10]",
             ("stone", Some("foo=10"))),
            ("stone[foo=100]",
             ("stone", Some("foo=100"))),
            ("snow_layer[height=0]",
             ("snow_layer", Some("height=0"))),
            ("snow_layer[covered_bit=1,height=7]",
             ("snow_layer",
              Some("covered_bit=1,height=7"))),
        ] {
            assert_eq!(
                parse_pile_reader_name_state(name),
                Some(want), "{name}");
        }
        for name in [
            "note_block[note=1]", "note_block[note=10]",
            "stone[foo=10]", "stone[foo=100]",
            "snow_layer[covered_bit=1,height=7]",
        ] {
            assert!(
                !pile_on(name).cells.is_empty(),
                "{name} sturdy control refused");
        }
        assert_eq!(
            pile_reader_name("snow_layer[height=0]"),
            "snow_layer");
        for name in [
            "note_block[note=00]",
            "note_block[note=01]",
            "note_block[note=015]",
            "stone[foo=01]", "stone[foo=007]",
            "stone[foo=000]", "stone[foo=010]",
            "minecraft:stone[foo=01]",
            "stone[foo=01,axis=y]",
            "hay_block[axis=y,foo=01]",
            "chiseled_bookshelf[\
             slot_0_occupied=true,foo=00]",
            "snow[layers=08]",
            "minecraft:snow_layer[layers=08]",
            "snow_layer[layers=01]",
            "snow_layer[height=07]",
            "snow[height=07]",
            "snow_layer[height=00]",
            "snow_layer[covered_bit=00,height=7]",
            "snow_layer[covered_bit=01,height=7]",
            "snow_layer[covered_bit=0,height=07]",
            "snow_layer[layers=8,height=07]",
            "snow_layer[layers=08,height=7]",
        ] {
            assert_eq!(
                parse_pile_reader_name_state(name),
                None, "{name} parsed");
            assert_eq!(
                pile_reader_name(name), "snow_layer",
                "{name} not fail-closed");
            assert!(pile_on(name).cells.is_empty(),
                    "{name}: placed on sentinel");
        }
        // state_value_zero_pad_malformed pin end
    }

    #[test]
    fn bracket_digit_keys_malformed_sentinel() {
        // Digit keys are malformed, never a palette
        // property: a purely numeric key (`0`, `123`)
        // and any digit-led key (`0axis`, `5_occupied`)
        // fail closed in every pair position, on a
        // known-sturdy name and beside a canonical
        // full-snow pair alike -- parser `None`
        // exactly, non-sturdy `snow_layer` sentinel
        // routing, no pile on it as support, and no
        // stamp through it as the candidate cell.
        // Digits after the leading letter stay
        // well-formed (real keys below), so this
        // cannot pass by refusing digit-bearing
        // keys wholesale.
        for bad in ["0", "1", "123", "0axis", "9_foo"] {
            assert!(
                !pile_state_key_shape(bad), "{bad}");
        }
        for (name, want) in [
            ("stone[a1=y]",
             ("stone", Some("a1=y"))),
            ("stone[a_1=y]",
             ("stone", Some("a_1=y"))),
            ("chiseled_bookshelf[\
             slot_0_occupied=true]",
             ("chiseled_bookshelf", Some(
                 "slot_0_occupied=true"))),
            ("brewing_stand[has_bottle_2=false]",
             ("brewing_stand", Some(
                 "has_bottle_2=false"))),
        ] {
            assert_eq!(
                parse_pile_reader_name_state(name),
                Some(want), "{name}");
        }
        assert!(
            !pile_on("chiseled_bookshelf[\
                      slot_0_occupied=true]")
                .cells.is_empty(),
            "digit-bearing key control refused");
        for name in [
            "stone[0=y]", "stone[1=y]",
            "stone[123=y]", "stone[0axis=y]",
            "stone[9foo=bar]",
            "minecraft:stone[0=y]",
            "hay_block[0=z,axis=y]",
            "hay_block[axis=y,0=z]",
            "chiseled_bookshelf[\
             0slot_occupied=true]",
            "chiseled_bookshelf[5_occupied=true]",
            "snow_layer[8=8]",
            "snow_layer[0layers=8]",
            "snow_layer[layers=8,0=1]",
            "snow[0=8]",
        ] {
            assert_eq!(
                parse_pile_reader_name_state(name),
                None, "{name} parsed");
            assert_eq!(
                pile_reader_name(name), "snow_layer",
                "{name} not fail-closed");
            assert!(pile_on(name).cells.is_empty(),
                    "{name}: placed on sentinel");
            let out = horizon_block_pile_cells(
                "melon", (0, 64, 0),
                &mut LegacyRandom::new(42),
                |_, y, _| match y {
                    ..=63 => Some("grass_block"),
                    64 => Some(name),
                    _ => None,
                },
            ).unwrap();
            assert!(out.cells.is_empty(),
                    "candidate {name}: {:?}", out.cells);
        }
    }

    #[test]
    fn sturdy_shape_charset_malformed_sentinel() {
        // Direct validator pin: name and key share
        // one segment rule, and a value is that
        // rule or a canonical integer. Charset
        // drift (uppercase, `-`/`/`/`.`/`:`/`+`,
        // non-ASCII, signed/decimal numbers) is
        // malformed in every position, never a
        // palette spelling a sturdy name could
        // ride through on.
        for good in [
            "a", "a1", "stone", "hay_block",
            "slot_0_occupied", "has_bottle_0",
        ] {
            assert!(pile_name_shape(good), "{good}");
            assert!(
                pile_state_key_shape(good), "{good}");
        }
        for good in [
            "y", "true", "tip_merge", "a1", "a_1",
            "0", "7", "10", "15",
        ] {
            assert!(
                pile_state_value_shape(good), "{good}");
        }
        for bad in [
            "", "Stone", "STONE", "stone-block",
            "stone/block", "stone.block",
            "stone:block", "stone+block", "st\u{f6}ne",
            "9stone", "_stone", "stone_",
            "stone__block",
        ] {
            assert!(!pile_name_shape(bad), "{bad}");
            assert!(
                !pile_state_key_shape(bad), "{bad}");
        }
        for bad in [
            "", "Y", "y-z", "y/z", "y.z", "y:z",
            "-1", "+1", "1.0", "08", "8x", "_y",
            "y_", "y__z", "\u{ff}",
        ] {
            assert!(
                !pile_state_value_shape(bad), "{bad}");
        }
        // Same malformations in a reader answer on
        // a sturdy/full-snow name: parser `None`
        // exactly, sentinel routing, no pile on it
        // as support, no stamp through it as the
        // candidate cell.
        for name in [
            "Stone", "stone-block", "stone/block",
            "stone.block", "stone:block",
            "minecraft:Stone[axis=y]",
            "stone[Axis=y]", "stone[axis-y=y]",
            "stone[axis/y=y]", "stone[axis.y=y]",
            "stone[axis:y=y]", "hay_block[axis+=y]",
            "stone[axis=Y]", "stone[axis=y-z]",
            "stone[axis=y/z]", "stone[axis=y.z]",
            "stone[axis=y:z]", "stone[foo=-1]",
            "stone[foo=+1]", "stone[foo=1.0]",
            "snow_layer[layers=+8]",
            "snow_layer[layers=8.0]",
            "snow_layer[layers=-8]",
        ] {
            assert_eq!(
                parse_pile_reader_name_state(name),
                None, "{name} parsed");
            assert_eq!(
                pile_reader_name(name), "snow_layer",
                "{name} not fail-closed");
            assert!(pile_on(name).cells.is_empty(),
                    "{name}: placed on sentinel");
            let out = horizon_block_pile_cells(
                "melon", (0, 64, 0),
                &mut LegacyRandom::new(42),
                |_, y, _| match y {
                    ..=63 => Some("grass_block"),
                    64 => Some(name),
                    _ => None,
                },
            ).unwrap();
            assert!(out.cells.is_empty(),
                    "candidate {name}: {:?}", out.cells);
        }
        // Controls: canonical sturdy spellings in
        // each position still parse and support,
        // so the pin cannot pass by refusing
        // stated sturdy names wholesale.
        for name in [
            "hay_block[axis=y]",
            "note_block[note=15]",
            "chiseled_bookshelf[\
             slot_0_occupied=true]",
            "snow_layer[layers=8]",
        ] {
            assert!(
                parse_pile_reader_name_state(name)
                    .is_some(),
                "{name} refused");
            assert!(
                !pile_on(name).cells.is_empty(),
                "{name} sturdy control refused");
        }
    }

    #[test]
    fn snow_layers_zero_pad_cannot_smuggle_full_support() {
        // Zero-padding must not smuggle full (sturdy)
        // snow past either validator, however many
        // zeros, in whichever pair position, and
        // whether the padded pair is the full-making
        // one (`layers=008` / `height=007`) or a
        // bystander beside a canonical full pair
        // (`layers=8,covered_bit=00`): parser `None`
        // exactly, sentinel routing, no pile cell on
        // it as support, and no stamp through it as
        // the candidate cell. Canonical spellings
        // stay sturdy controls, so this cannot pass
        // by refusing snow wholesale.
        for support in [
            "snow_layer[layers=8]",
            "snow_layer[height=7]",
            "snow_layer[covered_bit=0,layers=8]",
            "snow_layer[layers=8,covered_bit=1]",
            "snow_layer[height=7,covered_bit=0]",
        ] {
            assert_eq!(
                pile_reader_name(support), "snow_block",
                "{support} canonical control refused");
            assert!(
                !pile_on(support).cells.is_empty(),
                "{support} canonical control refused");
        }
        for name in [
            "snow_layer[layers=008]",
            "snow_layer[layers=00000008]",
            "snow[layers=008]",
            "minecraft:snow[layers=008]",
            "minecraft:snow_layer[height=007]",
            "snow_layer[height=007]",
            "snow[height=007]",
            "snow_layer[layers=008,height=7]",
            "snow_layer[layers=8,height=007]",
            "snow_layer[layers=008,height=007]",
            "snow_layer[covered_bit=000,height=7]",
            "snow_layer[covered_bit=00,layers=8]",
            "snow_layer[layers=8,covered_bit=00]",
            "snow_layer[layers=8,covered_bit=000]",
            "snow_layer[height=7,covered_bit=01]",
            "snow_block[layers=08]",
            "snow_block[height=07]",
        ] {
            assert_eq!(
                parse_pile_reader_name_state(name),
                None, "{name} parsed");
            assert_eq!(
                pile_reader_name(name), "snow_layer",
                "{name} not fail-closed");
            assert!(pile_on(name).cells.is_empty(),
                    "{name}: placed on sentinel");
            // Candidate layer: still occupied, a pile
            // must not stamp through it either.
            let out = horizon_block_pile_cells(
                "melon", (0, 64, 0),
                &mut LegacyRandom::new(42),
                |_, y, _| match y {
                    ..=63 => Some("grass_block"),
                    64 => Some(name),
                    _ => None,
                },
            ).unwrap();
            assert!(out.cells.is_empty(),
                    "candidate {name}: {:?}", out.cells);
        }
    }

    #[test]
    fn semantic_unknown_state_gap_is_labelled() {
        // GAP pin (see parser doc), NOT desired
        // semantics: shape is validated for every
        // name and snow state is validated
        // semantically, but a well-formed unknown
        // key/value on a known-sturdy non-snow name
        // still routes sturdy. No per-block
        // property schema exists here to tell
        // `foo=bar` / `axis=w` from a real
        // property. When that schema lands, this
        // test must flip these to the sentinel.
        for (name, routed) in [
            ("stone[foo=bar]", "stone"),
            ("hay_block[axis=w]", "hay_block"),
            ("hay_block[foo=bar]", "hay_block"),
            ("oak_log[layers=8]", "oak_log"),
        ] {
            assert!(
                parse_pile_reader_name_state(name)
                    .is_some(),
                "{name} gap pin changed");
            assert_eq!(
                pile_reader_name(name), routed, "{name}");
            assert!(
                !pile_on(name).cells.is_empty(),
                "{name} gap pin changed");
        }
        // Contrast: snow semantic unknowns and an
        // unknown name carrying well-formed state
        // do fail closed to the sentinel.
        for name in [
            "snow_layer[foo=bar,layers=8]",
            "snow[axis=y]",
            "no_such_block[foo=bar]",
        ] {
            assert_eq!(
                pile_reader_name(name), "snow_layer",
                "{name} not fail-closed");
            assert!(pile_on(name).cells.is_empty(),
                    "{name} placed on sentinel");
        }
        // Exact parse tuples pin the boundary the
        // routed name alone cannot: a semantically
        // unknown but well-formed state PARSES
        // (`Some`, state verbatim) on every name
        // class, while a snow semantic unknown is
        // malformed (`None`). Routing then decides
        // by name alone: known-sturdy passes as its
        // bare short name (prefix dropped), every
        // other class -- unknown name, stated air /
        // fluid / path (state voids the bare-name
        // air/fluid/path pass-through, so stated
        // `air` is occupied sentinel, never open
        // air), categorically non-sturdy slab --
        // fails closed to the sentinel.
        for (name, want, routed) in [
            ("minecraft:stone[foo=bar]",
             ("stone", Some("foo=bar")), "stone"),
            ("note_block[note=99]",
             ("note_block", Some("note=99")),
             "note_block"),
            ("oak_log[axis=w]",
             ("oak_log", Some("axis=w")), "oak_log"),
            ("chiseled_bookshelf[\
              slot_0_occupied=maybe]",
             ("chiseled_bookshelf",
              Some("slot_0_occupied=maybe")),
             "chiseled_bookshelf"),
            ("snow_block[layers=1]",
             ("snow_block", Some("layers=1")),
             "snow_block"),
            ("no_such_block[foo=bar]",
             ("no_such_block", Some("foo=bar")),
             "snow_layer"),
            ("air[foo=bar]",
             ("air", Some("foo=bar")), "snow_layer"),
            ("water[foo=bar]",
             ("water", Some("foo=bar")), "snow_layer"),
            ("dirt_path[foo=bar]",
             ("dirt_path", Some("foo=bar")),
             "snow_layer"),
            ("oak_slab[foo=bar]",
             ("oak_slab", Some("foo=bar")),
             "snow_layer"),
        ] {
            assert_eq!(
                parse_pile_reader_name_state(name),
                Some(want), "{name}");
            assert_eq!(
                pile_reader_name(name), routed, "{name}");
            assert_eq!(
                pile_on(name).cells.is_empty(),
                routed == "snow_layer",
                "{name} routed {routed}");
        }
        assert_eq!(
            parse_pile_reader_name_state(
                "snow_layer[foo=bar]"),
            None);
        // Stated air blocks the candidate cell too:
        // it must not stamp through onto grass.
        let out = horizon_block_pile_cells(
            "melon", (0, 64, 0),
            &mut LegacyRandom::new(42),
            |_, y, _| match y {
                ..=63 => Some("grass_block"),
                64 => Some("air[foo=bar]"),
                _ => None,
            },
        ).unwrap();
        assert!(out.cells.is_empty(),
                "candidate air[foo=bar]: {:?}", out.cells);
        // Digit-bearing keys, semantic boundary:
        // real keys parse (`slot_0_occupied`..`_5`,
        // `has_bottle_0`..`_2`), but shape only --
        // out-of-range `slot_6_occupied` /
        // `has_bottle_3` are semantically unknown
        // yet still parse (the GAP above: no
        // per-block schema), routing by name alone:
        // known-sturdy bookshelf supports, while
        // non-sturdy brewing stand and an unknown
        // name fail closed to the sentinel. That
        // sentinel is name routing, not semantic
        // validation of the digit key.
        for (name, want, routed) in [
            ("chiseled_bookshelf[slot_5_occupied=true]",
             ("chiseled_bookshelf",
              Some("slot_5_occupied=true")),
             "chiseled_bookshelf"),
            ("chiseled_bookshelf[slot_6_occupied=true]",
             ("chiseled_bookshelf",
              Some("slot_6_occupied=true")),
             "chiseled_bookshelf"),
            ("brewing_stand[has_bottle_3=true]",
             ("brewing_stand",
              Some("has_bottle_3=true")),
             "snow_layer"),
            ("no_such_block[slot_0_occupied=true]",
             ("no_such_block",
              Some("slot_0_occupied=true")),
             "snow_layer"),
        ] {
            assert_eq!(
                parse_pile_reader_name_state(name),
                Some(want), "{name}");
            assert_eq!(
                pile_reader_name(name), routed, "{name}");
            assert_eq!(
                pile_on(name).cells.is_empty(),
                routed == "snow_layer",
                "{name} routed {routed}");
        }
        // Malformed digit-key forms are not
        // semantic unknowns: a repeated digit key,
        // zero-padded or empty value, digit-led
        // key and trailing comma fail closed --
        // parser `None` exactly, sentinel routing,
        // no pile cell -- even on the known-sturdy
        // bookshelf whose canonical digit keys
        // parse above.
        for name in [
            "chiseled_bookshelf[slot_0_occupied=true,slot_0_occupied=false]",
            "chiseled_bookshelf[slot_0_occupied=01]",
            "chiseled_bookshelf[slot_0_occupied=]",
            "chiseled_bookshelf[0slot_occupied=true]",
            "chiseled_bookshelf[slot_0_occupied=true,]",
        ] {
            assert_eq!(
                parse_pile_reader_name_state(name),
                None, "{name} parsed");
            assert_eq!(
                pile_reader_name(name), "snow_layer",
                "{name} not fail-closed");
            assert!(pile_on(name).cells.is_empty(),
                    "{name}: placed on sentinel");
        }
        // Length bound is exact: a 256-byte
        // semantically unknown well-formed answer
        // still parses and routes sturdy; 257 bytes
        // is malformed and fails closed, however
        // well-shaped the state inside it is.
        let at_bound: &'static str = Box::leak(
            format!("stone[foo={}]", "a".repeat(245))
                .into_boxed_str());
        assert_eq!(at_bound.len(), 256);
        assert_eq!(
            parse_pile_reader_name_state(at_bound)
                .map(|(short, _)| short),
            Some("stone"));
        assert_eq!(pile_reader_name(at_bound), "stone");
        assert!(!pile_on(at_bound).cells.is_empty(),
                "256-byte control refused");
        let over_bound: &'static str = Box::leak(
            format!("stone[foo={}]", "a".repeat(246))
                .into_boxed_str());
        assert_eq!(over_bound.len(), 257);
        assert_eq!(
            parse_pile_reader_name_state(over_bound),
            None);
        assert_eq!(
            pile_reader_name(over_bound), "snow_layer");
        assert!(pile_on(over_bound).cells.is_empty(),
                "257-byte placed on sentinel");
        // Intersection pin (malformed brackets x
        // semantic-unknown x length bound): the
        // semantic-unknown GAP above admits only a
        // well-formed single bracket pair within
        // the bound. A malformed bracket form of
        // the same unknown state fails closed at
        // any length -- short, and at exactly 256
        // bytes where length alone cannot be the
        // reason -- as support and as the
        // candidate cell alike. Exact state length
        // at the bound pins the admitted form too.
        assert_eq!(
            parse_pile_reader_name_state(at_bound)
                .map(|(short, state)| (
                    short,
                    state.map(|state| state.len()))),
            Some(("stone", Some(249))));
        for name in [
            "stone[foo=bar]]",
            "stone[[foo=bar]",
            "stone[foo=bar",
            "hay_block[axis=w]]",
            "hay_block[axis=w][foo=bar]",
            "oak_log[layers=8]]",
        ] {
            assert_eq!(
                parse_pile_reader_name_state(name),
                None, "{name} parsed");
            assert_eq!(
                pile_reader_name(name), "snow_layer",
                "{name} not fail-closed");
            assert!(pile_on(name).cells.is_empty(),
                    "{name}: placed on sentinel");
        }
        let doubled_close: &'static str = Box::leak(
            format!("stone[foo={}]]", "a".repeat(244))
                .into_boxed_str());
        let unclosed: &'static str = Box::leak(
            format!("stone[foo={}", "a".repeat(246))
                .into_boxed_str());
        let doubled_open: &'static str = Box::leak(
            format!("stone[[foo={}]", "a".repeat(244))
                .into_boxed_str());
        let trailing_junk: &'static str = Box::leak(
            format!("stone[foo={}]x", "a".repeat(244))
                .into_boxed_str());
        for name in [
            doubled_close, unclosed,
            doubled_open, trailing_junk,
            over_bound,
        ] {
            // The malformed four sit exactly at
            // the bound; `over_bound` is the
            // well-formed 257-byte control. Both
            // classes fail closed identically.
            assert!(
                name.len() == 256 || name.len() == 257,
                "{} bytes", name.len());
            assert_eq!(
                parse_pile_reader_name_state(name),
                None, "{name} parsed");
            assert_eq!(
                pile_reader_name(name), "snow_layer",
                "{name} not fail-closed");
            assert!(pile_on(name).cells.is_empty(),
                    "{name}: placed on sentinel");
            let out = horizon_block_pile_cells(
                "melon", (0, 64, 0),
                &mut LegacyRandom::new(42),
                |_, y, _| match y {
                    ..=63 => Some("grass_block"),
                    64 => Some(name),
                    _ => None,
                },
            ).unwrap();
            assert!(out.placed, "{name}");
            assert!(out.cells.is_empty(),
                    "candidate {name}: {:?}", out.cells);
        }
        // The bound counts the whole answer,
        // `minecraft:` prefix included (the check
        // precedes prefix stripping): a prefixed
        // semantic-unknown answer parses sturdy
        // at exactly 256 bytes and fails closed
        // at 257, though its stripped form is
        // well under the bound either way.
        let prefixed_at: &'static str = Box::leak(
            format!(
                "minecraft:stone[foo={}]",
                "a".repeat(235))
                .into_boxed_str());
        assert_eq!(prefixed_at.len(), 256);
        assert_eq!(
            parse_pile_reader_name_state(prefixed_at)
                .map(|(short, state)| (
                    short,
                    state.map(|state| state.len()))),
            Some(("stone", Some(239))));
        assert_eq!(
            pile_reader_name(prefixed_at), "stone");
        assert!(
            !pile_on(prefixed_at).cells.is_empty(),
            "256-byte prefixed control refused");
        let prefixed_over: &'static str = Box::leak(
            format!(
                "minecraft:stone[foo={}]",
                "a".repeat(236))
                .into_boxed_str());
        assert_eq!(prefixed_over.len(), 257);
        assert_eq!(
            parse_pile_reader_name_state(prefixed_over),
            None, "257-byte prefixed answer parsed");
        assert_eq!(
            pile_reader_name(prefixed_over),
            "snow_layer",
            "257-byte prefixed not fail-closed");
        assert!(pile_on(prefixed_over).cells.is_empty(),
                "placed on 257-byte prefixed sentinel");
        // Intersection pin (malformed brackets x
        // semantic-unknown x length bound x
        // prefix): neither the `minecraft:` prefix
        // nor the bound rescues a malformed bracket
        // form of the unknown state. Each form sits
        // at exactly 256 bytes -- where the prefixed
        // well-formed control above parses sturdy,
        // so length/prefix cannot be the reason --
        // plus one 257-byte malformed form past the
        // bound; all fail closed as support and as
        // the candidate cell alike. A malformed or
        // foreign prefix on the same unknown state
        // at the bound fails closed identically:
        // only the exact `minecraft:` prefix is
        // stripped, anything else poisons the name.
        let prefixed_doubled_close: &'static str =
            Box::leak(format!(
                "minecraft:stone[foo={}]]",
                "a".repeat(234)).into_boxed_str());
        let prefixed_unclosed: &'static str =
            Box::leak(format!(
                "minecraft:stone[foo={}",
                "a".repeat(236)).into_boxed_str());
        let prefixed_doubled_open: &'static str =
            Box::leak(format!(
                "minecraft:stone[[foo={}]",
                "a".repeat(234)).into_boxed_str());
        let prefixed_trailing_junk: &'static str =
            Box::leak(format!(
                "minecraft:stone[foo={}]x",
                "a".repeat(234)).into_boxed_str());
        let prefixed_second_group: &'static str =
            Box::leak(format!(
                "minecraft:stone[foo={}][x=y]",
                "a".repeat(230)).into_boxed_str());
        let prefixed_over_malformed: &'static str =
            Box::leak(format!(
                "minecraft:stone[foo={}]]",
                "a".repeat(235)).into_boxed_str());
        let foreign_prefix: &'static str = Box::leak(
            format!("foo:stone[foo={}]", "a".repeat(241))
                .into_boxed_str());
        let doubled_colon_prefix: &'static str =
            Box::leak(format!(
                "minecraft::stone[foo={}]",
                "a".repeat(234)).into_boxed_str());
        let uppercase_prefix: &'static str =
            Box::leak(format!(
                "Minecraft:stone[foo={}]",
                "a".repeat(235)).into_boxed_str());
        for name in [
            prefixed_doubled_close, prefixed_unclosed,
            prefixed_doubled_open,
            prefixed_trailing_junk,
            prefixed_second_group,
            prefixed_over_malformed,
            foreign_prefix, doubled_colon_prefix,
            uppercase_prefix,
        ] {
            assert!(
                name.len() == 256 || name.len() == 257,
                "{} bytes", name.len());
            assert_eq!(
                parse_pile_reader_name_state(name),
                None, "{name} parsed");
            assert_eq!(
                pile_reader_name(name), "snow_layer",
                "{name} not fail-closed");
            assert!(pile_on(name).cells.is_empty(),
                    "{name}: placed on sentinel");
            let out = horizon_block_pile_cells(
                "melon", (0, 64, 0),
                &mut LegacyRandom::new(42),
                |_, y, _| match y {
                    ..=63 => Some("grass_block"),
                    64 => Some(name),
                    _ => None,
                },
            ).unwrap();
            assert!(out.placed, "{name}");
            assert!(out.cells.is_empty(),
                    "candidate {name}: {:?}", out.cells);
        }
    }

    #[test]
    fn slab_stairs_fence_wall_trapdoor_scaffold_refuse() {
        // Categorically non-sturdy, state included:
        // a closed trapdoor / double slab must not
        // become support through its state either.
        for support in [
            "oak_slab", "stone_slab", "double_stone_slab",
            "oak_slab[type=double]",
            "oak_slab[type=top]", "minecraft:oak_stairs",
            "cobblestone_stairs", "oak_stairs[half=top]",
            "oak_fence", "nether_brick_fence", "fence",
            "cobblestone_wall", "brick_wall", "wall",
            "oak_trapdoor", "iron_trapdoor",
            "oak_trapdoor[open=false]",
            "scaffolding", "scaffolding[bottom=true]",
        ] {
            assert_eq!(
                pile_reader_name(support), "snow_layer",
                "{support} not remapped");
            let out = pile_on(support);
            assert!(out.placed, "{support}");
            assert!(out.cells.is_empty(),
                    "{support}: {:?}", out.cells);
            // Candidate layer: still occupied, a pile
            // must not stamp through it.
            let out = horizon_block_pile_cells(
                "melon", (0, 64, 0),
                &mut LegacyRandom::new(42),
                |_, y, _| match y {
                    ..=63 => Some("grass_block"),
                    64 => Some(support),
                    _ => None,
                },
            ).unwrap();
            assert!(out.cells.is_empty(),
                    "candidate {support}: {:?}", out.cells);
        }
    }

    #[test]
    fn sturdy_allowlist_bedrock_and_invented() {
        // Bedrock full-cube spellings support exactly
        // like their Java names; invented allowlist
        // combos (stripped planks, bamboo/crimson/
        // warped log/wood, deepslate nether ores) and
        // unknown lookalikes fail closed to the
        // sentinel, never sturdy stone.
        for support in [
            "wool", "minecraft:concrete",
            "stained_glass", "planks", "log", "log2",
            "wood", "stonebrick", "brick_block",
            "nether_brick", "red_nether_brick",
            "end_bricks", "magma", "slime",
            "quartz_ore", "lit_redstone_ore",
            "lit_deepslate_redstone_ore", "lit_furnace",
            "lit_blast_furnace", "lit_smoker",
            "lit_redstone_lamp", "lit_pumpkin",
            "noteblock", "undyed_shulker_box",
            // Real neighbours of the tightened loops.
            "bamboo_planks", "crimson_planks",
            "warped_planks", "oak_planks",
            "stripped_oak_log", "stripped_oak_wood",
            "crimson_stem", "bamboo_block",
            "nether_gold_ore", "nether_quartz_ore",
            "deepslate_diamond_ore",
        ] {
            assert_eq!(
                pile_reader_name(support), support,
                "{support} not sturdy-routed");
            assert!(
                !pile_on(support).cells.is_empty(),
                "{support} sturdy support refused");
        }
        for support in [
            "stripped_oak_planks",
            "stripped_bamboo_planks",
            "stripped_crimson_planks", "bamboo_log",
            "bamboo_wood", "stripped_bamboo_log",
            "crimson_log", "crimson_wood",
            "warped_log", "warped_wood",
            "deepslate_nether_gold_ore",
            "deepslate_nether_quartz_ore",
            "no_such_wool", "lit_no_such_furnace",
            "no_such_brick_block",
        ] {
            assert_eq!(
                pile_reader_name(support), "snow_layer",
                "{support} not fail-closed");
            let out = pile_on(support);
            assert!(out.placed, "{support}");
            assert!(out.cells.is_empty(),
                    "{support}: {:?}", out.cells);
        }
    }

    #[test]
    fn unknown_names_fail_closed_not_stone() {
        // Unknown/malformed must NOT default to
        // sturdy stone in the adapter: refuse
        // support, block the candidate cell.
        for support in [
            "no_such_block", "totally_unknown",
            "no_such_log", "unknown_block",
            "minecraft:no_such_block", "stone[",
            "stone[]", "stone[foo]", "stone[=x]",
            "snow_layer[layers=9x]",
            "snow_layer[layers=]",
        ] {
            assert_eq!(
                pile_reader_name(support), "snow_layer",
                "{support} not fail-closed");
            let out = pile_on(support);
            assert!(out.placed, "{support}");
            assert!(out.cells.is_empty(),
                    "{support}: {:?}", out.cells);
        }
        // Known-sturdy controls, stated and bare,
        // still support exactly like grass.
        for support in [
            "stone", "grass_block", "oak_log",
            "oak_log[axis=x]", "hay_block[axis=y]",
            "white_wool", "deepslate_diamond_ore",
            "waxed_oxidized_copper_block",
        ] {
            let out = pile_on(support);
            assert!(!out.cells.is_empty(),
                    "{support} known sturdy refused");
        }
        assert_eq!(
            pile_reader_name("hay_block[axis=y]"),
            "hay_block");
    }

    #[test]
    fn unknown_namespace_near_miss_fail_closed() {
        // Fail-closed unknown, namespace and
        // near-miss halves the bare-unknown pin
        // above does not reach: a foreign or
        // doubled namespace must not smuggle a
        // sturdy lookalike (`foo:stone`) past the
        // allowlist, and a well-formed near-miss
        // name (`stone_block`, `grass`) is still
        // unknown -- neither may default to
        // sturdy `stone` in the adapter. Both
        // refuse support and block a candidate
        // cell (the sentinel is non-air).
        // Foreign/doubled namespace: malformed,
        // parser `None`, whatever the short name.
        for name in [
            "foo:no_such_block",
            "custom:unknown_block",
            "foo:no_such_block[axis=y]",
            "foo:stone", "foo:grass_block",
            "custom:oak_log[axis=y]",
            "minecraft:minecraft:stone",
            "minecraft:foo:stone",
        ] {
            assert_eq!(
                parse_pile_reader_name_state(name),
                None, "{name} parsed");
            assert_eq!(
                pile_reader_name(name), "snow_layer",
                "{name} not fail-closed");
            let support = pile_on(name);
            assert!(support.placed, "{name}");
            assert!(support.cells.is_empty(),
                    "{name}: placed on sentinel");
            let out = horizon_block_pile_cells(
                "melon", (0, 64, 0),
                &mut LegacyRandom::new(42),
                |_, y, _| match y {
                    ..=63 => Some("grass_block"),
                    64 => Some(name),
                    _ => None,
                },
            ).unwrap();
            assert!(out.placed, "{name}");
            assert!(out.cells.is_empty(),
                    "candidate {name}: {:?}", out.cells);
        }
        // Near-miss well-formed unknowns: these
        // parse (the shape is fine) yet are not
        // on the sturdy allowlist, so the
        // classification -- not the parser --
        // must fail them closed, stated and
        // prefixed alike.
        for name in [
            "stone_block", "dirt_block", "grass",
            "oak", "plank", "cobble",
            "bedrock_block", "minecraft:stone_block",
            "stone_block[axis=y]",
            "minecraft:no_such_block[axis=y]",
        ] {
            assert!(
                parse_pile_reader_name_state(name)
                    .is_some(),
                "{name} not well-formed");
            assert_eq!(
                pile_reader_name(name), "snow_layer",
                "{name} not fail-closed");
            let support = pile_on(name);
            assert!(support.placed, "{name}");
            assert!(support.cells.is_empty(),
                    "{name}: placed on sentinel");
            let out = horizon_block_pile_cells(
                "melon", (0, 64, 0),
                &mut LegacyRandom::new(42),
                |_, y, _| match y {
                    ..=63 => Some("grass_block"),
                    64 => Some(name),
                    _ => None,
                },
            ).unwrap();
            assert!(out.placed, "{name}");
            assert!(out.cells.is_empty(),
                    "candidate {name}: {:?}", out.cells);
        }
        // Controls: the real namespaced sturdy
        // name supports, and exact air at the
        // candidate layer places, so the empty
        // piles above are fail-closed unknown,
        // not a refused pile wholesale.
        assert!(!pile_on("minecraft:stone")
            .cells.is_empty());
        let out = horizon_block_pile_cells(
            "melon", (0, 64, 0),
            &mut LegacyRandom::new(42),
            |_, y, _| match y {
                ..=63 => Some("grass_block"),
                64 => Some("air"),
                _ => None,
            },
        ).unwrap();
        assert!(!out.cells.is_empty(),
                "air control refused");
    }
}

#[cfg(all(test, feature = "g1-tests"))]
mod furniture_support_tests {
    use super::*;
    use super::sturdy_classification_tests::pile_on;

    #[test]
    fn non_sturdy_furniture_refuses_support() {
        // Chest/cauldron/composter/grindstone/
        // lectern/hopper have no sturdy up face
        // but were not remapped (and are absent
        // from `is_non_sturdy`), so they read as
        // sturdy stone in the adapter and a pile
        // floated on them. Every spelling must
        // refuse support; full-cube `barrel`
        // stays sturdy (control: same cells and
        // RNG stream as grass support).
        for support in [
            "chest", "minecraft:trapped_chest",
            "ender_chest", "cauldron",
            "water_cauldron", "lava_cauldron",
            "powder_snow_cauldron", "composter",
            "grindstone", "lectern", "hopper",
            // Inset-top furniture of the same class:
            // anvil variants, enchanting table and
            // decorated pot must refuse too.
            "anvil", "minecraft:chipped_anvil",
            "damaged_anvil", "deprecated_anvil",
            "enchanting_table", "decorated_pot",
        ] {
            assert_eq!(
                pile_reader_name(support), "snow_layer",
                "{support} not remapped"
            );
            let out = horizon_block_pile_cells(
                "melon", (0, 64, 0),
                &mut LegacyRandom::new(42),
                |_, y, _| match y {
                    ..=62 => Some("grass_block"),
                    63 => Some(support),
                    _ => None,
                },
            ).unwrap();
            assert!(out.placed, "{support}");
            assert!(out.cells.is_empty(),
                    "{support}: {:?}", out.cells);
        }
        assert_eq!(pile_reader_name("barrel"), "barrel");
        let mut want_rng = LegacyRandom::new(42);
        let want = horizon_block_pile_cells(
            "melon", (0, 64, 0), &mut want_rng,
            |_, y, _| {
                if y <= 63 { Some("grass_block") }
                else { None }
            },
        ).unwrap();
        assert!(!want.cells.is_empty());
        let mut rng = LegacyRandom::new(42);
        let out = horizon_block_pile_cells(
            "melon", (0, 64, 0), &mut rng,
            |_, y, _| {
                if y <= 63 { Some("barrel") } else { None }
            },
        ).unwrap();
        assert_eq!(out.cells, want.cells, "barrel");
        assert_eq!(rng.next_long(), want_rng.next_long(),
                   "barrel stream");
    }

    #[test]
    fn sturdy_full_cubes_not_in_allowlist_support() {
        // Full cubes absent from `pile_known_sturdy`
        // failed closed to the `snow_layer` sentinel,
        // so a pile refused to stand on a heavy core,
        // creaking heart, honeycomb block, ancient
        // debris or chiseled copper (any oxidation /
        // wax state) exactly as on a torch. They are
        // sturdy up faces in vanilla; pin bare,
        // prefixed and stated spellings, cells and
        // all. Thin neighbours of the same updates
        // (resin clump, moss carpets, eyeblossom)
        // must keep refusing.
        for (support, routed) in [
            ("heavy_core", "heavy_core"),
            ("minecraft:heavy_core", "minecraft:heavy_core"),
            ("creaking_heart", "creaking_heart"),
            ("minecraft:creaking_heart",
             "minecraft:creaking_heart"),
            ("creaking_heart[axis=y]", "creaking_heart"),
            ("creaking_heart[axis=x]", "creaking_heart"),
            ("honeycomb_block", "honeycomb_block"),
            ("minecraft:honeycomb_block",
             "minecraft:honeycomb_block"),
            ("ancient_debris", "ancient_debris"),
            ("minecraft:ancient_debris",
             "minecraft:ancient_debris"),
            // Copper full cubes: every oxidation/wax
            // prefix on chiseled, plus block/cut/bulb
            // bases and both Java (`waxed_copper_block`)
            // and Bedrock (`waxed_copper`) spellings.
            ("chiseled_copper", "chiseled_copper"),
            ("exposed_chiseled_copper",
             "exposed_chiseled_copper"),
            ("weathered_chiseled_copper",
             "weathered_chiseled_copper"),
            ("oxidized_chiseled_copper",
             "oxidized_chiseled_copper"),
            ("waxed_chiseled_copper",
             "waxed_chiseled_copper"),
            ("waxed_exposed_chiseled_copper",
             "waxed_exposed_chiseled_copper"),
            ("waxed_weathered_chiseled_copper",
             "waxed_weathered_chiseled_copper"),
            ("waxed_oxidized_chiseled_copper",
             "waxed_oxidized_chiseled_copper"),
            ("copper_block", "copper_block"),
            ("minecraft:copper_block",
             "minecraft:copper_block"),
            ("exposed_copper_block",
             "exposed_copper_block"),
            ("waxed_copper_block", "waxed_copper_block"),
            ("waxed_oxidized_copper_block",
             "waxed_oxidized_copper_block"),
            ("waxed_copper", "waxed_copper"),
            ("cut_copper", "cut_copper"),
            ("weathered_cut_copper",
             "weathered_cut_copper"),
            ("waxed_exposed_cut_copper",
             "waxed_exposed_cut_copper"),
            ("copper_bulb", "copper_bulb"),
            ("oxidized_copper_bulb",
             "oxidized_copper_bulb"),
            ("waxed_weathered_copper_bulb",
             "waxed_weathered_copper_bulb"),
            ("copper_bulb[lit=true]", "copper_bulb"),
            ("raw_copper_block", "raw_copper_block"),
        ] {
            assert_eq!(
                pile_reader_name(support), routed,
                "{support} not sturdy-routed");
            assert!(
                !pile_on(support).cells.is_empty(),
                "{support} sturdy support refused");
        }
        for support in [
            "resin_clump", "moss_carpet",
            "pale_moss_carpet", "open_eyeblossom",
            "closed_eyeblossom",
            // Invented/thin neighbours of the cubes
            // above fail closed, never suffix-matched
            // into sturdy support.
            "no_such_heavy_core", "honeycomb",
            "ancient_debris_block", "creaking",
            "no_such_copper_block",
            "waxed_no_such_copper", "copper_grate",
            "exposed_copper_door", "copper_trapdoor",
        ] {
            assert_eq!(
                pile_reader_name(support), "snow_layer",
                "{support} not remapped");
            let out = pile_on(support);
            assert!(out.placed, "{support}");
            assert!(out.cells.is_empty(),
                    "{support}: {:?}", out.cells);
        }
    }

    #[test]
    fn sturdy_missing_full_cube_families_support() {
        // Allowlist audit vs the veg palette (whose
        // only full-class rows missing here were
        // `bee_nest`/`beehive`) and the vanilla full
        // cubes: infested stone family, coral blocks
        // (plants/fans stay non-sturdy), packed mud,
        // beacon, redstone lamp, dyed/bare concrete
        // powder, and the Bedrock spellings
        // `exposed_copper`..`waxed_oxidized_copper`
        // (oxidation on bare `copper`, not Java
        // `copper_block`), `dirt_with_roots`,
        // `hardened_clay`/`stained_hardened_clay`.
        // All failed closed to the `snow_layer`
        // sentinel, refusing pile support exactly as
        // on a torch. Pin routed name + real cells;
        // thin neighbours keep refusing.
        for (support, routed) in [
            ("bee_nest", "bee_nest"),
            ("beehive", "beehive"),
            ("minecraft:beehive", "minecraft:beehive"),
            ("beacon", "beacon"),
            ("redstone_lamp", "redstone_lamp"),
            ("packed_mud", "packed_mud"),
            ("infested_stone", "infested_stone"),
            ("infested_cobblestone",
             "infested_cobblestone"),
            ("infested_stone_bricks",
             "infested_stone_bricks"),
            ("infested_mossy_stone_bricks",
             "infested_mossy_stone_bricks"),
            ("infested_cracked_stone_bricks",
             "infested_cracked_stone_bricks"),
            ("infested_chiseled_stone_bricks",
             "infested_chiseled_stone_bricks"),
            ("infested_deepslate", "infested_deepslate"),
            ("tube_coral_block", "tube_coral_block"),
            ("dead_horn_coral_block",
             "dead_horn_coral_block"),
            ("coral_block", "coral_block"),
            ("dead_coral_block", "dead_coral_block"),
            ("white_concrete_powder",
             "white_concrete_powder"),
            ("light_blue_concrete_powder",
             "light_blue_concrete_powder"),
            ("concrete_powder", "concrete_powder"),
            ("exposed_copper", "exposed_copper"),
            ("weathered_copper", "weathered_copper"),
            ("oxidized_copper", "oxidized_copper"),
            ("waxed_copper", "waxed_copper"),
            ("waxed_exposed_copper",
             "waxed_exposed_copper"),
            ("waxed_weathered_copper",
             "waxed_weathered_copper"),
            ("waxed_oxidized_copper",
             "waxed_oxidized_copper"),
            ("dirt_with_roots", "dirt_with_roots"),
            ("hardened_clay", "hardened_clay"),
            ("stained_hardened_clay",
             "stained_hardened_clay"),
        ] {
            assert_eq!(
                pile_reader_name(support), routed,
                "{support} not sturdy-routed");
            assert!(
                !pile_on(support).cells.is_empty(),
                "{support} sturdy support refused");
        }
        for support in [
            "tube_coral", "dead_tube_coral_fan",
            "copper_grate", "exposed_copper_grate",
            "farmland", "mangrove_roots",
            "no_such_coral_block",
            "no_such_concrete_powder",
        ] {
            assert_eq!(
                pile_reader_name(support), "snow_layer",
                "{support} not remapped");
            let out = pile_on(support);
            assert!(out.placed, "{support}");
            assert!(out.cells.is_empty(),
                    "{support}: {:?}", out.cells);
        }
    }

    #[test]
    fn sturdy_lantern_cubes_stay_support() {
        // `_lantern` remapped sturdy full cubes
        // `sea_lantern`/`jack_o_lantern` to
        // `snow_layer`, refusing pile support;
        // hanging copper/iron/soul lanterns must
        // still refuse.
        for support in ["sea_lantern",
                        "minecraft:jack_o_lantern"] {
            assert_eq!(pile_reader_name(support),
                       support, "{support}");
        }
        for support in ["lantern", "soul_lantern",
                        "copper_lantern",
                        "exposed_copper_lantern",
                        "waxed_oxidized_copper_lantern",
                        "iron_lantern"] {
            assert_eq!(pile_reader_name(support),
                       "snow_layer", "{support}");
            let out = horizon_block_pile_cells(
                "melon", (0, 64, 0),
                &mut LegacyRandom::new(42),
                |_, y, _| match y {
                    ..=62 => Some("grass_block"),
                    63 => Some(support),
                    _ => None,
                },
            ).unwrap();
            assert!(out.cells.is_empty(),
                    "{support}: {:?}", out.cells);
        }
        // Sturdy lantern cubes support exactly
        // like grass (same cells and stream).
        let mut want_rng = LegacyRandom::new(42);
        let want = horizon_block_pile_cells(
            "melon", (0, 64, 0), &mut want_rng,
            |_, y, _| {
                if y <= 63 { Some("grass_block") }
                else { None }
            },
        ).unwrap();
        assert!(!want.cells.is_empty());
        let want_next = want_rng.next_long();
        for support in ["sea_lantern", "jack_o_lantern"] {
            let mut rng = LegacyRandom::new(42);
            let out = horizon_block_pile_cells(
                "melon", (0, 64, 0), &mut rng,
                |_, y, _| {
                    if y <= 63 { Some(support) }
                    else { None }
                },
            ).unwrap();
            assert_eq!(out.cells, want.cells, "{support}");
            assert_eq!(rng.next_long(), want_next,
                       "{support} stream");
        }
    }

    #[test]
    fn palette_plants_with_unchecked_names_refuse() {
        // Palette rows `dead_bush` / `small_dripleaf`
        // / `big_dripleaf_stem` / `cave_vines_plant`
        // are not the spellings `is_non_sturdy`
        // checks (`deadbush`, `small_dripleaf_block`,
        // `big_dripleaf`, `cave_vines`), so the
        // adapter read them sturdy and a melon pile
        // floated on a dead bush / dripleaf / cave
        // vine body. Every reader spelling (Java,
        // Bedrock alias, prefixed) must refuse.
        for support in [
            "dead_bush", "deadbush",
            "minecraft:small_dripleaf",
            "small_dripleaf_block", "big_dripleaf_stem",
            "cave_vines_plant",
            "cave_vines_body_with_berries",
        ] {
            assert_eq!(
                pile_reader_name(support), "snow_layer",
                "{support} not remapped"
            );
            let out = horizon_block_pile_cells(
                "melon", (0, 64, 0),
                &mut LegacyRandom::new(42),
                |_, y, _| match y {
                    ..=62 => Some("grass_block"),
                    63 => Some(support),
                    _ => None,
                },
            ).unwrap();
            assert!(out.placed, "{support}");
            assert!(out.cells.is_empty(),
                    "{support}: {:?}", out.cells);
        }
        // Control: the full-cube neighbours of the
        // same families stay sturdy support.
        for support in ["moss_block", "dripstone_block"] {
            assert_eq!(pile_reader_name(support),
                       support, "{support}");
        }
    }

    #[test]
    fn thin_inset_blocks_refuse_support() {
        // Crystal/sensor/stonecutter/dripstone,
        // ground-cover/face-attached plants, thin
        // stalks/vines and fire have no sturdy up
        // face but were not remapped, so the
        // palette-absent ones read as sturdy stone
        // in the adapter and a pile floated on
        // them (e.g. melon on an amethyst cluster
        // or hay on a stonecutter). Every spelling
        // must refuse support; full-cube neighbours
        // stay unremapped (control).
        for support in [
            "amethyst_cluster", "minecraft:sculk_sensor",
            "stonecutter", "pointed_dripstone",
            "pink_petals", "leaf_litter", "wildflowers",
            "glow_lichen", "sculk_vein", "hanging_roots",
            "spore_blossom", "lily_pad", "waterlily",
            "chorus_plant", "chorus_flower", "fire",
            "soul_fire", "sugar_cane", "reeds", "bamboo",
            "cactus", "vine", "twisting_vines_plant",
            "weeping_vines", "kelp_plant", "seagrass",
            "tall_seagrass", "nether_wart",
            "sweet_berry_bush",
        ] {
            assert_eq!(
                pile_reader_name(support), "snow_layer",
                "{support} not remapped"
            );
            let out = horizon_block_pile_cells(
                "melon", (0, 64, 0),
                &mut LegacyRandom::new(42),
                |_, y, _| match y {
                    ..=62 => Some("grass_block"),
                    63 => Some(support),
                    _ => None,
                },
            ).unwrap();
            assert!(out.placed, "{support}");
            assert!(out.cells.is_empty(),
                    "{support}: {:?}", out.cells);
        }
        for support in [
            "amethyst_block", "sculk", "sculk_catalyst",
            "bamboo_block", "stripped_bamboo_block",
        ] {
            assert_eq!(pile_reader_name(support),
                       support, "{support}");
        }
    }
}

/// Re-stamp every emitted hay cell to exactly
/// `hay_block[axis=y]`. The configured JSON
/// already spells `axis=y` explicitly
/// (`block_pile_feature_json`); this is the
/// emitted-cell guarantee behind it: if the
/// palette default or the decoder ever handed
/// back `axis=x`/`axis=z`, a missing axis, or
/// duplicate/stray properties, the cells this
/// module returns still carry the one explicit
/// axis vanilla `pile_hay` places, so the
/// Bedrock stamp (`pillar_axis=y`) never
/// depends on palette value order. A
/// `minecraft:`-prefixed spelling is also
/// canonicalised to the short name this
/// module contracts to return, so every hay
/// cell is exactly `hay_block[axis=y]` --
/// `count("hay_block")` / `final_cells()`
/// consumers must not miss a prefixed bale
/// the stamp gate would have accepted. Non-hay
/// cells, positions, order and `placed` are
/// untouched; no RNG is drawn.
fn explicit_hay_axis_cells(
    outcome: &mut HorizonFeatureOutcome,
) {
    for cell in &mut outcome.cells {
        // One `minecraft:` prefix is the same bale
        // (the stamp gate accepts that spelling);
        // a foreign or doubled namespace is not a
        // pile cell and stays untouched.
        if cell.name.strip_prefix("minecraft:")
            .unwrap_or(cell.name) == "hay_block"
        {
            cell.name = "hay_block";
            cell.properties = vec![("axis", "y")];
        }
    }
}

/// Block-pile cells with explicit dimension bounds, sea
/// level and world seed (Horizon's `min_y + 5` refusal
/// reads `min_y`; non-overworld callers must not pass
/// overworld bounds). Inverted bounds and invalid names
/// error before any RNG draw. Sole implementation
/// under `horizon_block_pile_cells`; zero external
/// callers (src+crates grep 2026-12-16), so private
/// (see module header caller chain). Enters the
/// features.rs dispatcher via its `_pile_owner`
/// entry only: the generic `_in` entry rejects
/// `minecraft:block_pile` (single-owner guard), so
/// the generic call would error every preset.
#[allow(clippy::too_many_arguments)]
fn horizon_block_pile_cells_in(
    state: &str,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: &dyn Fn(i32, i32, i32) -> Option<&'static str>,
    min_y: i32,
    max_y: i32,
    sea_level: i32,
    world_seed: i64,
) -> Result<HorizonFeatureOutcome, String> {
    let json = block_pile_feature_json(state)?;
    // Name-only sturdy remap on every reader answer
    // (support and candidate cells alike); air
    // variants normalise to `None` (the reader
    // contract) instead of leaking a spelling the
    // adapter must re-recognise.
    let reader = |x: i32, y: i32, z: i32| {
        pile_reader_answer(block(x, y, z))
    };
    horizon_configured_feature_cells_in_pile_owner(
        &json, origin, rng, &reader, None, min_y, max_y,
        sea_level, world_seed,
    )
    .map(|mut outcome| {
        // Clip at the generic body, not only in the
        // presets: Horizon's place refuses only
        // `origin.y < min_y + 5` (no upper refusal)
        // and the adapter records writes unclipped,
        // so a direct generic caller at/above the
        // ceiling got cells no chunk can stamp.
        // Post-run filtering keeps the RNG stream
        // and support reads exactly Horizon's;
        // `placed` is Horizon's verdict, unchanged.
        // Bounds are this call's, so a non-overworld
        // caller clips to its own dimension. The
        // presets' `pile_cells_within_build_height`
        // re-retain is now a no-op safeguard.
        outcome.cells.retain(|cell| {
            (min_y..=max_y).contains(&cell.pos.1)
        });
        // Emitted hay axis explicit, never the
        // palette default (see helper doc).
        explicit_hay_axis_cells(&mut outcome);
        outcome
    })
}

/// Block pile of `state` at `origin` (lower layer, air
/// cell above support) in overworld bounds. Horizon's
/// own radii / distance threshold / support / dirt-path
/// coin flip decide every cell; see module doc.
/// `pub(crate)`: zero production caller of its own
/// (presets below + one features.rs test oracle).
pub(crate) fn horizon_block_pile_cells(
    state: &str,
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<HorizonFeatureOutcome, String> {
    horizon_block_pile_cells_in(
        state, origin, rng, &block, MIN_Y, MIN_Y + 383,
        SEA_LEVEL, 0,
    )
}

#[cfg(all(test, feature = "g1-tests"))]
mod pile_owner_dispatch_tests {
    use super::{
        block_pile_feature_json, horizon_block_pile_cells,
        horizon_hay_pile_cells, horizon_melon_pile_cells,
        horizon_snow_pile_cells, LegacyRandom, MIN_Y,
        RandomSource, SEA_LEVEL,
    };
    use crate::features::{
        horizon_configured_feature_cells_in,
        horizon_configured_feature_cells_in_pile_owner,
    };
    use std::cell::Cell;

    /// Single-owner guard pin: the features.rs
    /// generic `horizon_configured_feature_cells_in`
    /// rejects a decoded `minecraft:block_pile`
    /// before any RNG draw, so this body must enter
    /// through `..._pile_owner`, which lifts only
    /// that arm. Rewiring the call (or import) back
    /// to the generic entry makes every preset state
    /// error here with the sole-owner rejection
    /// instead of placing cells.
    #[test]
    fn pile_body_places_via_pile_owner_dispatch() {
        fn flat(
            _x: i32, y: i32, _z: i32,
        ) -> Option<&'static str> {
            if y <= 63 {
                Some("grass_block")
            } else {
                None
            }
        }
        for state in ["melon", "hay_block", "snow_layer"] {
            let out = horizon_block_pile_cells(
                state, (0, 64, 0),
                &mut LegacyRandom::new(42), flat,
            )
            .unwrap_or_else(|e| {
                panic!("{state} via pile-owner dispatch: {e}")
            });
            assert!(out.placed, "{state}");
            assert!(!out.cells.is_empty(), "{state}");
            assert!(
                out.cells.iter().all(|c| c.name == state),
                "{state}"
            );
        }
    }

    /// Preset-level pin (the generic-body pin above
    /// cannot catch a preset spelling its own state
    /// wrong, e.g. snow asking for Java `snow`, which
    /// the palette lacks, or any preset bypassing the
    /// shared body into the generic entry, which
    /// rejects `minecraft:block_pile` at runtime):
    /// each production preset itself must place,
    /// non-empty, exactly its generic body at its
    /// state (same seed/reader; origin y=64 is inside
    /// build height, so the preset clip is a no-op),
    /// and hay cells carry exactly `axis=y`.
    #[test]
    fn pile_presets_place_via_pile_owner_dispatch() {
        fn flat(
            _x: i32, y: i32, _z: i32,
        ) -> Option<&'static str> {
            if y <= 63 {
                Some("grass_block")
            } else {
                None
            }
        }
        type Preset = fn(
            (i32, i32, i32),
            &mut LegacyRandom,
            fn(i32, i32, i32) -> Option<&'static str>,
        ) -> Result<super::HorizonFeatureOutcome, String>;
        for (preset, state) in [
            (horizon_melon_pile_cells as Preset, "melon"),
            (horizon_hay_pile_cells as Preset, "hay_block"),
            (horizon_snow_pile_cells as Preset, "snow_layer"),
        ] {
            let out = preset(
                (0, 64, 0),
                &mut LegacyRandom::new(42), flat,
            )
            .unwrap_or_else(|e| {
                panic!("{state} preset via pile-owner: {e}")
            });
            assert!(out.placed, "{state} preset");
            assert!(!out.cells.is_empty(), "{state} preset");
            assert!(
                out.cells.iter().all(|c| c.name == state),
                "{state} preset: {:?}", out.cells
            );
            let want = horizon_block_pile_cells(
                state, (0, 64, 0),
                &mut LegacyRandom::new(42), flat,
            )
            .unwrap();
            assert_eq!(out.cells, want.cells, "{state} preset");
            if state == "hay_block" {
                assert!(out.cells.iter().all(|c| {
                    c.properties == vec![("axis", "y")]
                }), "hay preset axis: {:?}", out.cells);
            }
        }
    }

    /// Direct dispatch pin (the two pins above are
    /// indirect: they would also pass if the generic
    /// entry stopped rejecting piles, leaving a
    /// second stamp route beside this owner): the
    /// SAME pile JSON the production body builds is
    /// rejected by the generic
    /// `horizon_configured_feature_cells_in` before
    /// any RNG draw or block read, naming this
    /// module sole owner, and places through
    /// `..._pile_owner`. Source pin on the bounded
    /// production slices: the shared body calls the
    /// owner entry exactly once and the generic
    /// entry never, and the production import names
    /// only the owner entry (needles concat!-split
    /// so this test does not self-match).
    #[test]
    fn generic_entry_rejects_pile_owner_entry_places_same_json() {
        for state in ["melon", "hay_block", "snow_layer"] {
            let json = block_pile_feature_json(state)
                .unwrap();
            let reads = Cell::new(0usize);
            let reader = |_: i32, y: i32, _: i32| {
                reads.set(reads.get() + 1);
                if y <= 63 {
                    Some("grass_block")
                } else {
                    None
                }
            };
            let mut rng = LegacyRandom::new(42);
            let err = horizon_configured_feature_cells_in(
                &json, (0, 64, 0), &mut rng, &reader,
                None, MIN_Y, MIN_Y + 383, SEA_LEVEL, 0,
            )
            .expect_err("generic entry must reject pile");
            assert!(
                err.contains(
                    "live48::block_pile is the sole owner"),
                "{state}: {err}");
            assert_eq!(reads.get(), 0,
                       "{state}: generic read blocks");
            assert_eq!(rng.next_long(),
                       LegacyRandom::new(42).next_long(),
                       "{state}: generic drew RNG");
            let out =
                horizon_configured_feature_cells_in_pile_owner(
                    &json, (0, 64, 0),
                    &mut LegacyRandom::new(42), &reader,
                    None, MIN_Y, MIN_Y + 383, SEA_LEVEL, 0,
                )
                .unwrap_or_else(|e| {
                    panic!("{state} via pile-owner: {e}")
                });
            assert!(out.placed, "{state}");
            assert!(!out.cells.is_empty(), "{state}");
            assert!(
                out.cells.iter().all(|c| c.name == state),
                "{state}: {:?}", out.cells);
        }
        let src = include_str!("block_pile.rs");
        let slice = |start: &str, end: &str| {
            let start = src.find(start).expect("slice start");
            let rest = &src[start..];
            &rest[..rest.find(end).expect("slice end")]
        };
        let body = slice(
            concat!("\nfn horizon_block_pile_cells", "_in("),
            concat!("\npub(crate) fn horizon_block_pile",
                    "_cells("));
        assert_eq!(body.matches(concat!(
            "horizon_configured_feature_cells_in",
            "_pile_owner(")).count(), 1);
        assert_eq!(body.matches(concat!(
            "horizon_configured_feature_cells_in",
            "(")).count(), 0);
        let imports = slice(
            "use crate::features::{", "\n};");
        assert_eq!(imports.matches(concat!(
            "horizon_configured_feature_cells_in",
            "_pile_owner,")).count(), 1);
        assert_eq!(imports.matches(concat!(
            "horizon_configured_feature_cells_in",
            ",")).count(), 0);
    }

    /// Nested pin (the pin above covers only the
    /// root object): the owner lift is root-only,
    /// so the production pile JSON nested at any
    /// depth -- inside a private-field container
    /// (vegetation_patch), beside the root pile
    /// itself, or in an array -- is rejected by
    /// BOTH entries before any RNG draw or block
    /// read, naming this module sole owner. The
    /// root production JSON still places through
    /// the owner entry (control: nested rejection
    /// is not a blanket pile breakage), while the
    /// generic entry rejects even that root.
    #[test]
    fn nested_pile_rejected_by_generic_and_owner_entries() {
        for state in ["melon", "hay_block", "snow_layer"] {
            let json = block_pile_feature_json(state)
                .unwrap();
            assert!(json.ends_with('}'), "{state}: {json}");
            let reads = Cell::new(0usize);
            let reader = |_: i32, y: i32, _: i32| {
                reads.set(reads.get() + 1);
                if y <= 63 {
                    Some("grass_block")
                } else {
                    None
                }
            };
            // Control: root production JSON places
            // via the owner entry only.
            let out =
                horizon_configured_feature_cells_in_pile_owner(
                    &json, (0, 64, 0),
                    &mut LegacyRandom::new(42), &reader,
                    None, MIN_Y, MIN_Y + 383, SEA_LEVEL, 0,
                )
                .unwrap_or_else(|e| {
                    panic!("{state} root via pile-owner: {e}")
                });
            assert!(out.placed, "{state} root");
            assert!(!out.cells.is_empty(), "{state} root");
            let mut veg = String::from(
                "{\"type\":\"minecraft:vegetation_patch\",\
                 \"vegetation_feature\":{\"feature\":");
            veg.push_str(&json);
            veg.push_str(",\"placement\":[]}}");
            let mut root_nested =
                json[..json.len() - 1].to_string();
            root_nested.push_str(",\"nested\":");
            root_nested.push_str(&json);
            root_nested.push('}');
            let mut deep = String::from(
                "{\"outer\":[[{\"inner\":");
            deep.push_str(&json);
            deep.push_str("}]]}");
            let cases: Vec<(String, &str)> = vec![
                (veg, "vegetation_patch"),
                (root_nested, "root-with-nested"),
                (format!("[{json}]"), "array"),
                (deep, "deep-object-array"),
            ];
            for (nested, label) in &cases {
                for owner in [false, true] {
                    reads.set(0);
                    let mut rng = LegacyRandom::new(42);
                    let result = if owner {
                        horizon_configured_feature_cells_in_pile_owner(
                            nested, (0, 64, 0), &mut rng,
                            &reader, None, MIN_Y,
                            MIN_Y + 383, SEA_LEVEL, 0,
                        )
                    } else {
                        horizon_configured_feature_cells_in(
                            nested, (0, 64, 0), &mut rng,
                            &reader, None, MIN_Y,
                            MIN_Y + 383, SEA_LEVEL, 0,
                        )
                    };
                    let err = result.expect_err(
                        "nested pile must reject");
                    assert!(
                        err.contains(
                            "live48::block_pile is the sole owner"),
                        "{state} {label} owner={owner}: {err}");
                    assert_eq!(reads.get(), 0,
                        "{state} {label} owner={owner}: read");
                    assert_eq!(rng.next_long(),
                        LegacyRandom::new(42).next_long(),
                        "{state} {label} owner={owner}: RNG");
                }
            }
        }
    }

    /// Disguised nested pin (the nested pin above
    /// uses only the exact production JSON): a
    /// nested pile spelled as a bare or
    /// empty-namespace alias, unicode-escaped in
    /// key, value or colon, and/or hidden behind
    /// a duplicate `type` in either order (a
    /// last-wins collapse would erase a pile-first
    /// entry) is still a nested pile. BOTH
    /// entries reject it before any RNG draw or
    /// block read, naming this module sole owner,
    /// whether nested in a private-field
    /// container, deep in arrays/objects, or
    /// beside the owner's own root pile: the lift
    /// is that root object alone, and only as its
    /// sole `type`, so a disguised duplicate
    /// `type` at the root rejects on the owner
    /// entry too. Control: the undisguised root
    /// production JSON still places via owner.
    #[test]
    fn nested_pile_alias_unicode_duplicate_type_rejected() {
        let reads = Cell::new(0usize);
        let reader = |_: i32, y: i32, _: i32| {
            reads.set(reads.get() + 1);
            if y <= 63 {
                Some("grass_block")
            } else {
                None
            }
        };
        let json = block_pile_feature_json("melon")
            .unwrap();
        assert!(json.ends_with('}'), "{json}");
        let out =
            horizon_configured_feature_cells_in_pile_owner(
                &json, (0, 64, 0),
                &mut LegacyRandom::new(42), &reader,
                None, MIN_Y, MIN_Y + 383, SEA_LEVEL, 0,
            )
            .unwrap_or_else(|e| {
                panic!("root via pile-owner: {e}")
            });
        assert!(out.placed, "root control");
        assert!(!out.cells.is_empty(), "root control");
        let inners: [(&str, &str); 8] = [
            (r#"{"type":"block_pile"}"#,
             "alias-bare"),
            (r#"{"type":":block_pile"}"#,
             "alias-empty-ns"),
            (r#"{"ty\u0070e":"minecraft:block_pile"}"#,
             "unicode-key"),
            (r#"{"type":"minecraft\u003ablock\u005fpile"}"#,
             "unicode-value"),
            (r#"{"type":"\u003ablock_pile"}"#,
             "unicode-alias"),
            (r#"{"ty\u0070e":"block_pile","type":"minecraft:simple_block"}"#,
             "dup-pile-first"),
            (r#"{"type":"minecraft:simple_block","type":"\u003ablock_pile"}"#,
             "dup-pile-last"),
            (r#"{"type":"minecraft:block\u005fpile","ty\u0070e":"minecraft:simple_block"}"#,
             "dup-unicode-pile-first"),
        ];
        let mut cases: Vec<(String, String)> = Vec::new();
        for (inner, label) in inners {
            cases.push((
                format!(
                    r#"{{"type":"minecraft:vegetation_patch","vegetation_feature":{{"feature":{inner},"placement":[]}}}}"#),
                format!("{label}/vegetation_patch"),
            ));
            cases.push((
                format!(
                    r#"{{"outer":[[{{"inner":{inner}}}]]}}"#),
                format!("{label}/deep"),
            ));
            let mut root_nested =
                json[..json.len() - 1].to_string();
            root_nested.push_str(",\"nested\":");
            root_nested.push_str(inner);
            root_nested.push('}');
            cases.push((
                root_nested,
                format!("{label}/root-with-nested"),
            ));
        }
        // Root duplicate `type`: the owner lift is
        // the sole root `type` entry only.
        cases.push((
            r#"{"ty\u0070e":"block_pile","type":"minecraft:simple_block"}"#
                .to_string(),
            "root-dup-pile-first".to_string(),
        ));
        cases.push((
            r#"{"type":"minecraft:simple_block","type":"minecraft:block\u005fpile"}"#
                .to_string(),
            "root-dup-pile-last".to_string(),
        ));
        assert_eq!(cases.len(), 26);
        for (nested, label) in &cases {
            for owner in [false, true] {
                reads.set(0);
                let mut rng = LegacyRandom::new(42);
                let result = if owner {
                    horizon_configured_feature_cells_in_pile_owner(
                        nested, (0, 64, 0), &mut rng,
                        &reader, None, MIN_Y,
                        MIN_Y + 383, SEA_LEVEL, 0,
                    )
                } else {
                    horizon_configured_feature_cells_in(
                        nested, (0, 64, 0), &mut rng,
                        &reader, None, MIN_Y,
                        MIN_Y + 383, SEA_LEVEL, 0,
                    )
                };
                let err = result.expect_err(
                    "disguised nested pile must reject");
                assert!(
                    err.contains(
                        "live48::block_pile is the sole owner"),
                    "{label} owner={owner}: {err}");
                assert_eq!(reads.get(), 0,
                    "{label} owner={owner}: read");
                assert_eq!(rng.next_long(),
                    LegacyRandom::new(42).next_long(),
                    "{label} owner={owner}: RNG");
            }
        }
    }

    /// Fully-escaped / pile-pile duplicate pin
    /// (the disguised nested pin above escapes
    /// only single characters with lowercase hex
    /// and duplicates a pile only against a
    /// benign `type`): a nested pile whose key
    /// AND value are unicode-escaped in every
    /// character, whose escapes use uppercase
    /// hex digits, or which duplicates `type`
    /// pile-against-pile (bare against
    /// empty-namespace, namespaced against a
    /// unicode-keyed bare alias), is still a
    /// nested pile -- as is one sandwiched as
    /// the middle of three `type` entries and
    /// one whose unicode key comes last behind
    /// a benign first entry. BOTH entries
    /// reject every form, in a private-field
    /// container, deep in arrays/objects,
    /// beside the owner's root pile, and as an
    /// array-root element, before any RNG draw
    /// or block read, naming this module sole
    /// owner; a pile-pile duplicate at the
    /// root rejects on the owner entry too
    /// (the lift is the sole root `type`).
    /// Control: the undisguised root
    /// production JSON still places via owner.
    #[test]
    fn nested_pile_fully_escaped_pile_pile_duplicate_rejected() {
        let reads = Cell::new(0usize);
        let reader = |_: i32, y: i32, _: i32| {
            reads.set(reads.get() + 1);
            if y <= 63 {
                Some("grass_block")
            } else {
                None
            }
        };
        let json = block_pile_feature_json("melon")
            .unwrap();
        assert!(json.ends_with('}'), "{json}");
        let out =
            horizon_configured_feature_cells_in_pile_owner(
                &json, (0, 64, 0),
                &mut LegacyRandom::new(42), &reader,
                None, MIN_Y, MIN_Y + 383, SEA_LEVEL, 0,
            )
            .unwrap_or_else(|e| {
                panic!("root via pile-owner: {e}")
            });
        assert!(out.placed, "root control");
        assert!(!out.cells.is_empty(), "root control");
        let inners: [(&str, &str); 6] = [
            (r#"{"\u0074\u0079\u0070\u0065":"\u006d\u0069\u006e\u0065\u0063\u0072\u0061\u0066\u0074\u003a\u0062\u006c\u006f\u0063\u006b\u005f\u0070\u0069\u006c\u0065"}"#,
             "fully-escaped"),
            (r#"{"ty\u0070e":"minecraft\u003Ablock\u005Fpile"}"#,
             "uppercase-hex"),
            (r#"{"type":"block_pile","type":":block_pile"}"#,
             "dup-pile-pile-alias"),
            (r#"{"type":"minecraft:block_pile","ty\u0070e":"block\u005fpile"}"#,
             "dup-pile-pile-unicode"),
            (r#"{"type":"minecraft:simple_block","ty\u0070e":":block_pile","type":"minecraft:simple_block"}"#,
             "triple-pile-middle"),
            (r#"{"type":"minecraft:simple_block","ty\u0070e":"block_pile"}"#,
             "dup-unicode-key-pile-last"),
        ];
        let mut cases: Vec<(String, String)> = Vec::new();
        for (inner, label) in inners {
            cases.push((
                format!(
                    r#"{{"type":"minecraft:vegetation_patch","vegetation_feature":{{"feature":{inner},"placement":[]}}}}"#),
                format!("{label}/vegetation_patch"),
            ));
            cases.push((
                format!(
                    r#"{{"outer":[[{{"inner":{inner}}}]]}}"#),
                format!("{label}/deep"),
            ));
            let mut root_nested =
                json[..json.len() - 1].to_string();
            root_nested.push_str(",\"nested\":");
            root_nested.push_str(inner);
            root_nested.push('}');
            cases.push((
                root_nested,
                format!("{label}/root-with-nested"),
            ));
            cases.push((
                format!("[{inner}]"),
                format!("{label}/array-root"),
            ));
        }
        // Root pile-pile duplicate `type`: the
        // owner lift is the sole root `type`
        // entry only, even when both name piles.
        cases.push((
            r#"{"type":"block_pile","type":"minecraft:block_pile"}"#
                .to_string(),
            "root-dup-pile-pile".to_string(),
        ));
        assert_eq!(cases.len(), 25);
        for (nested, label) in &cases {
            for owner in [false, true] {
                reads.set(0);
                let mut rng = LegacyRandom::new(42);
                let result = if owner {
                    horizon_configured_feature_cells_in_pile_owner(
                        nested, (0, 64, 0), &mut rng,
                        &reader, None, MIN_Y,
                        MIN_Y + 383, SEA_LEVEL, 0,
                    )
                } else {
                    horizon_configured_feature_cells_in(
                        nested, (0, 64, 0), &mut rng,
                        &reader, None, MIN_Y,
                        MIN_Y + 383, SEA_LEVEL, 0,
                    )
                };
                let err = result.expect_err(
                    "fully-escaped/duplicate nested \
                     pile must reject");
                assert!(
                    err.contains(
                        "live48::block_pile is the sole owner"),
                    "{label} owner={owner}: {err}");
                assert_eq!(reads.get(), 0,
                    "{label} owner={owner}: read");
                assert_eq!(rng.next_long(),
                    LegacyRandom::new(42).next_long(),
                    "{label} owner={owner}: RNG");
            }
        }
    }

}

#[cfg(all(test, feature = "g1-tests"))]
mod copper_variant_support_tests {
    use super::*;

    #[test]
    fn copper_variant_families_refuse_support() {
        // Only the base spellings (`iron_bars`,
        // `chain`, `lantern`, `torch`) were remapped,
        // so copper/iron variants read as sturdy
        // stone in the adapter and a pile floated on
        // them. Every variant must refuse support
        // exactly like the base name; the full-cube
        // `copper_bulb` must stay sturdy (control:
        // same cells as grass support).
        for support in [
            "exposed_copper_bars",
            "minecraft:waxed_oxidized_copper_bars",
            "iron_chain", "weathered_copper_chain",
            "copper_lantern",
            "waxed_oxidized_copper_lantern",
            "copper_torch", "copper_wall_torch",
        ] {
            assert_eq!(
                pile_reader_name(support), "snow_layer",
                "{support} not remapped"
            );
            let out = horizon_block_pile_cells(
                "melon", (0, 64, 0),
                &mut LegacyRandom::new(42),
                |_, y, _| match y {
                    ..=62 => Some("grass_block"),
                    63 => Some(support),
                    _ => None,
                },
            ).unwrap();
            assert!(out.placed, "{support}");
            assert!(out.cells.is_empty(),
                    "{support}: {:?}", out.cells);
        }
        assert_eq!(
            pile_reader_name("copper_bulb"), "copper_bulb"
        );
        let mut want_rng = LegacyRandom::new(42);
        let want = horizon_block_pile_cells(
            "melon", (0, 64, 0), &mut want_rng,
            |_, y, _| {
                if y <= 63 { Some("grass_block") }
                else { None }
            },
        ).unwrap();
        assert!(!want.cells.is_empty());
        let mut rng = LegacyRandom::new(42);
        let out = horizon_block_pile_cells(
            "melon", (0, 64, 0), &mut rng,
            |_, y, _| {
                if y <= 63 { Some("copper_bulb") }
                else { None }
            },
        ).unwrap();
        assert_eq!(out.cells, want.cells, "copper_bulb");
        assert_eq!(rng.next_long(), want_rng.next_long(),
                   "copper_bulb stream");
    }
}

#[cfg(all(test, feature = "g1-tests"))]
mod generic_ceiling_clip_tests {
    use super::*;

    #[test]
    fn generic_body_drops_cells_above_ceiling() {
        // The generic entry itself (not only the
        // presets) must not return unstampable
        // cells: origin at the ceiling keeps its
        // lower layer, origin above it keeps
        // nothing, and the clip adds/skips no RNG
        // draw (stream equals a same-seed run whose
        // pile sits wholly in bounds only in draw
        // count, so compare two clipped runs).
        let max_y = MIN_Y + 383;
        let reader = |_: i32, y: i32, _: i32| {
            if y < max_y { Some("stone") } else { None }
        };
        let mut any_lower = false;
        for seed in 0..64i64 {
            let out = horizon_block_pile_cells(
                "melon", (0, max_y, 0),
                &mut LegacyRandom::new(seed), reader)
                .unwrap();
            assert!(out.cells.iter()
                .all(|c| c.pos.1 == max_y),
                "seed {seed} above ceiling: {:?}",
                out.cells);
            any_lower |= !out.cells.is_empty();
        }
        assert!(any_lower, "clip gated the lower layer");
        let above_reader = |_: i32, y: i32, _: i32| {
            if y <= max_y { Some("stone") } else { None }
        };
        let out = horizon_block_pile_cells(
            "melon", (0, max_y + 1, 0),
            &mut LegacyRandom::new(42), above_reader)
            .unwrap();
        assert!(out.cells.is_empty(),
                "generic pile above ceiling survived");
    }

    #[test]
    fn ceiling_clip_keeps_placed_and_rng_stream() {
        // The clip is a post-run filter, not an
        // origin gate: gating the origin at/above
        // the ceiling would skip Horizon's radius
        // and per-cell distance draws and shift
        // every later feature on the stream, and
        // reporting `placed=false` would misread
        // Horizon's verdict (place returns true
        // for any origin at/above `min_y + 5`,
        // cells or not). Horizon draws depend
        // only on the radii/box (stone support
        // draws no dirt-path coin), so a ceiling
        // run must consume exactly the stream of
        // the same-seed surface run.
        let max_y = MIN_Y + 383;
        for seed in 0..64i64 {
            let mut want_rng = LegacyRandom::new(seed);
            let want = horizon_block_pile_cells(
                "melon", (0, 64, 0), &mut want_rng,
                |_, y, _| {
                    if y <= 63 { Some("stone") }
                    else { None }
                },
            ).unwrap();
            assert!(want.placed, "seed {seed}");
            let want_next = want_rng.next_long();
            for origin_y in [max_y, max_y + 1] {
                let mut rng = LegacyRandom::new(seed);
                let out = horizon_block_pile_cells(
                    "melon", (0, origin_y, 0), &mut rng,
                    |_, y, _| {
                        if y < origin_y { Some("stone") }
                        else { None }
                    },
                ).unwrap();
                assert!(out.placed,
                        "seed {seed} origin_y {origin_y}");
                assert!(out.cells.iter()
                    .all(|c| c.pos.1 <= max_y),
                    "seed {seed} origin_y {origin_y}: {:?}",
                    out.cells);
                if origin_y > max_y {
                    assert!(out.cells.is_empty(),
                            "seed {seed}: {:?}", out.cells);
                }
                assert_eq!(rng.next_long(), want_next,
                           "seed {seed} origin_y {origin_y} \
                            stream gated by clip");
            }
        }
    }

    #[test]
    fn generic_clip_uses_caller_max_y_not_overworld() {
        // The generic body's clip bounds are THIS
        // call's (doc above): a non-overworld
        // caller with a lower ceiling must lose
        // its upper layer at its own max_y, not
        // keep it up to the overworld ceiling,
        // and a ceiling below the origin empties
        // the outcome without gating Horizon's
        // draws or verdict. Only the overworld
        // ceiling was pinned before, so a clip
        // hardcoded to MIN_Y + 383 passed.
        for seed in 0..64i64 {
            let mut want_rng = LegacyRandom::new(seed);
            let want = horizon_block_pile_cells(
                "melon", (0, 64, 0), &mut want_rng,
                |_, y, _| {
                    if y <= 63 { Some("stone") }
                    else { None }
                },
            ).unwrap();
            let want_next = want_rng.next_long();
            let lower: Vec<_> = want.cells.iter()
                .filter(|c| c.pos.1 == 64).collect();
            assert!(!lower.is_empty(), "seed {seed}");
            for max_y in [64, 63] {
                let mut rng = LegacyRandom::new(seed);
                let out = horizon_block_pile_cells_in(
                    "melon", (0, 64, 0), &mut rng,
                    &|_, y, _| {
                        if y <= 63 { Some("stone") }
                        else { None }
                    },
                    0, max_y, SEA_LEVEL, 0,
                ).unwrap();
                assert!(out.placed,
                        "seed {seed} max_y {max_y}");
                if max_y == 64 {
                    assert_eq!(
                        out.cells.iter().collect::<Vec<_>>(),
                        lower,
                        "seed {seed} caller ceiling kept \
                         upper layer");
                } else {
                    assert!(out.cells.is_empty(),
                            "seed {seed}: {:?}", out.cells);
                }
                assert_eq!(rng.next_long(), want_next,
                           "seed {seed} max_y {max_y} \
                            stream gated by caller clip");
            }
        }
    }

    #[test]
    fn core_raw_cells_unique_across_height_gates() {
        // `final_cells()` dedups by position, so a
        // core pile that wrote a cell twice would
        // still pass every final-set pin while a
        // caller stamping raw `cells` double-stamps
        // it (only the hay preset pinned raw
        // uniqueness). Pin the generic body itself
        // at every height gate: below `min_y + 5`
        // (refused, no draw), exactly `min_y + 5`,
        // surface, the ceiling (upper layer
        // clipped) and above it (placed, emptied
        // by the clip) -- the clip/gate must never
        // repeat a surviving cell.
        let max_y = MIN_Y + 383;
        let origins = [
            (0, MIN_Y + 4, 0), (0, MIN_Y + 5, 0),
            (0, 64, 0), (15, max_y, 15),
            (0, max_y + 1, 0),
        ];
        let (mut cells, mut upper) = (0usize, 0usize);
        for origin in origins {
            for seed in 0..64i64 {
                let mut rng = LegacyRandom::new(seed);
                let out = horizon_block_pile_cells(
                    "melon", origin, &mut rng,
                    |_, y, _| {
                        if y < origin.1 {
                            Some("stone")
                        } else {
                            None
                        }
                    },
                ).unwrap();
                let ctx = format!(
                    "origin {origin:?} seed {seed}");
                if origin.1 < MIN_Y + 5 {
                    assert!(!out.placed, "{ctx}");
                    assert!(out.cells.is_empty(), "{ctx}");
                    assert_eq!(
                        rng.next_long(),
                        LegacyRandom::new(seed).next_long(),
                        "{ctx}: refused pile drew RNG");
                } else {
                    assert!(out.placed, "{ctx}");
                }
                if origin.1 > max_y {
                    assert!(out.cells.is_empty(), "{ctx}");
                }
                assert!(out.cells.iter().all(|c| {
                    (MIN_Y..=max_y).contains(&c.pos.1)
                        && (c.pos.1 == origin.1
                            || c.pos.1 == origin.1 + 1)
                }), "{ctx}: {:?}", out.cells);
                let mut positions: Vec<_> = out.cells
                    .iter().map(|c| c.pos).collect();
                positions.sort();
                let sorted = positions.clone();
                positions.dedup();
                assert_eq!(
                    positions.len(), out.cells.len(),
                    "{ctx}: duplicate raw core cell \
                     in {:?}", out.cells);
                assert_eq!(
                    out.final_cells().iter()
                        .map(|c| c.pos)
                        .collect::<Vec<_>>(),
                    sorted,
                    "{ctx}: final_cells removed a \
                     raw cell");
                cells += out.cells.len();
                upper += out.cells.iter()
                    .filter(|c| c.pos.1 == origin.1 + 1)
                    .count();
            }
        }
        assert!(cells > 0 && upper > 0,
                "gates stamped nothing: {cells}/{upper}");
    }
}

/// Horizon's `BlockPileFeature::place` radii,
/// delegated to their single owner in the vendored
/// `crates/horizon-world/src/worldgen/block_pile.rs`
/// (`RADIUS_MIN`/`RADIUS_MAX`): each axis radius is
/// drawn independently in that range and the visited
/// box is `(2rx+1) x 2 x (2rz+1)`. Shared by
/// melon/hay/snow (one Horizon feature); re-exported
/// here because the melon attempt's snapshot sizing
/// depends on it.
pub(crate) const BLOCK_PILE_RADIUS_MIN: i32 =
    horizon_world::worldgen::block_pile::RADIUS_MIN;
pub(crate) const BLOCK_PILE_RADIUS_MAX: i32 =
    horizon_world::worldgen::block_pile::RADIUS_MAX;
// Production use of the min pin (not test-only): the
// snapshot radius below is the max, so an inverted
// min/max transcription must fail compilation here
// rather than silently under-snapshot a melon pile.
const _: () = assert!(
    BLOCK_PILE_RADIUS_MIN <= BLOCK_PILE_RADIUS_MAX
);

/// Terrain-snapshot radius a melon attempt must
/// capture around its drawn origin: the MAXIMUM
/// pile radius, not the minimum — an `rx`/`rz` of
/// [`BLOCK_PILE_RADIUS_MAX`] spill cell whose
/// support/air was not snapshotted reads as missing
/// (air) and silently stamps nothing. Production
/// worldgen `decorate_melon` sizes its surface
/// snapshot with this constant (no magic `3`).
pub(crate) const MELON_PILE_SNAPSHOT_RADIUS: i32 =
    BLOCK_PILE_RADIUS_MAX;

/// Drop pile cells outside the overworld build
/// height (`MIN_Y..=MIN_Y + 383`) from a preset
/// outcome. Horizon's `BlockPileFeature::place`
/// refuses only `origin.y < min_y + 5` — it has no
/// upper refusal — and the features.rs adapter's
/// `write` records every write unclipped, so a
/// preset at the build ceiling returned
/// unstampable cells above `max_y`: the upper
/// layer of a pile whose origin is `max_y`, and
/// the whole pile when the origin itself is above
/// it (melon's BDS y draw reaches
/// `2 * heightmap`; hay/snow sit at `height + 1`
/// on a top-block column). Filtering after the
/// Horizon run, not gating the origin, keeps the
/// RNG stream and support reads exactly Horizon's
/// (vanilla still draws for a cell the world then
/// refuses) and drops only cells no chunk can
/// hold; `placed` is Horizon's verdict, unchanged.
/// The lower bound is unreachable today (cells sit
/// at/above an origin Horizon already refused
/// below `min_y + 5`) and is kept so the returned
/// invariant is the whole build height, not half.
fn pile_cells_within_build_height(
    mut outcome: HorizonFeatureOutcome,
) -> HorizonFeatureOutcome {
    outcome.cells.retain(|cell| {
        (MIN_Y..=MIN_Y + 383).contains(&cell.pos.1)
    });
    outcome
}

#[cfg(all(test, feature = "g1-tests"))]
mod build_height_filter_tests {
    use super::{
        pile_cells_within_build_height,
        HorizonFeatureOutcome, MIN_Y,
    };
    use crate::features::HorizonPlacedCell;

    fn cell(y: i32) -> HorizonPlacedCell {
        HorizonPlacedCell {
            pos: (3, y, -2),
            name: "melon",
            properties: Vec::new(),
        }
    }

    #[test]
    fn filter_keeps_exact_bounds_order_and_placed() {
        // Preset tests only reach the ceiling arm
        // through a real pile; the documented
        // invariant is the WHOLE build height, so
        // pin both exact bounds, the just-outside
        // cells and the extremes directly. The
        // filter is a retain, not a sort/dedupe:
        // surviving cells keep Horizon write order,
        // duplicates included, and `placed` is
        // Horizon's verdict even when every cell
        // is dropped (a caller must not read an
        // emptied outcome as a refused attempt).
        let max_y = MIN_Y + 383;
        let ys = [
            max_y, MIN_Y - 1, MIN_Y, max_y + 1,
            MIN_Y, i32::MAX, i32::MIN, max_y,
        ];
        for placed in [true, false] {
            let out = pile_cells_within_build_height(
                HorizonFeatureOutcome {
                    placed,
                    cells: ys.iter().map(|&y| cell(y))
                        .collect(),
                });
            assert_eq!(out.placed, placed);
            assert_eq!(
                out.cells.iter().map(|c| c.pos.1)
                    .collect::<Vec<_>>(),
                vec![max_y, MIN_Y, MIN_Y, max_y],
                "placed={placed}");
        }
        let out = pile_cells_within_build_height(
            HorizonFeatureOutcome {
                placed: true,
                cells: vec![cell(MIN_Y - 1), cell(max_y + 1)],
            });
        assert!(out.placed && out.cells.is_empty());
    }
}

/// Vanilla `pile_melon`: melon pile (jungle). Cells are
/// named `melon`; stamp as `minecraft:melon_block`.
/// Cells above the build ceiling are dropped (see
/// `pile_cells_within_build_height`).
pub(crate) fn horizon_melon_pile_cells(
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<HorizonFeatureOutcome, String> {
    horizon_block_pile_cells("melon", origin, rng, block)
        .map(pile_cells_within_build_height)
}

/// BDS `jungle_after_surface_melon_feature`
/// distribution, transcribed from
/// `tools/bds-compare/bds/definitions/feature_rules/
/// jungle_after_surface_melon_feature.json`
/// (format 1.13.0, `after_surface_pass`, biome tag
/// `jungle`): iterations 1, no scatter_chance, x/z
/// uniform extent [0, 16], y uniform extent
/// [0, `query.heightmap(worldx, worldz) * 2`].
/// There is NO soil gate and NO `y == surface`
/// gate in the rule — both were invented at the
/// worldgen caller (supervisor finding, module
/// header) and are deliberately absent here: most
/// drawn y land inside the ground or floating,
/// where Horizon's pile stamps nothing because
/// the candidate cell is not air or the cell below
/// is not sturdy. That air/sturdy check (plus the
/// dirt-path coin flip) is the only support safety,
/// at the origin and at every spill cell alike —
/// spill already landed on non-soil sturdy blocks
/// under the old gate, so gating only the origin
/// on a 9-soil list skewed density without making
/// placement soil-only.
///
/// One attempt origin for chunk `(cx, cz)` (chunk
/// coordinates, not block): x, then z, each uniform
/// over the inclusive [0, 16] extent (17 values;
/// offset 16 spills into the neighbour column, not
/// clamped), then y uniform over [0, 2*heightmap].
/// Exact stream contract: no rarity/scatter/
/// in_square pre-draw happens here and the
/// integrator must not add one (the BDS row has
/// none); the draws are exactly
/// `next_int_bound(17)` (x), `next_int_bound(17)`
/// (z), `next_int_bound(2*heightmap + 1)` (y), in
/// that order — the rule records no
/// `coordinate_eval_order`, and the y extent needs
/// the drawn column. `height` is called exactly
/// once, with the drawn `(x, z)` (offset-16
/// neighbour column included, so the caller must
/// answer a 17x17 height grid, not 16x16), and
/// answers that column's top-block y; heightmap is
/// read as first-air (`height + 1`, the caller's
/// existing reading). No biome/soil/y/overlay gate
/// is applied here. `None` (never wrapping, never
/// an invented range) with the stream left exactly
/// after: no draw if `cx * 16` overflows; the x
/// draw if `cx * 16 + draw` or `cz * 16` overflows;
/// the x+z draws if `cz * 16 + draw` overflows or
/// `height` is called and the extent inverts
/// (top below y=0, i.e. `height <= -2`) or
/// `height + 1` / `2*heightmap + 1` overflows.
/// Production-reached only through the combined
/// `horizon_melon_pile_attempt_heightmap_surface`
/// below, which worldgen `decorate_melon` runs
/// (the duplicate `melon_attempt` and the
/// non-heightmap combined attempt are deleted);
/// direct external callers are tests only, hence
/// no `dead_code` allow.
pub(crate) fn melon_attempt_origin(
    cx: i32,
    cz: i32,
    rng: &mut LegacyRandom,
    height: impl Fn(i32, i32) -> i32,
) -> Option<(i32, i32, i32)> {
    let x = cx.checked_mul(16)?
        .checked_add(rng.next_int_bound_panic(17))?;
    let z = cz.checked_mul(16)?
        .checked_add(rng.next_int_bound_panic(17))?;
    let heightmap = height(x, z).checked_add(1)?;
    if heightmap < 0 {
        return None;
    }
    let bound = heightmap.checked_mul(2)?.checked_add(1)?;
    Some((x, rng.next_int_bound_panic(bound), z))
}


/// One heightmap-surface melon attempt: the drawn
/// origin, the heightmap surface (top-block) y of
/// the drawn column, Horizon's unclipped outcome,
/// and the border-spill accounting for its cells
/// relative to the dispatch chunk `(cx, cz)`.
/// Spill cells are reported in `spill` and kept in
/// `outcome.cells`, never clipped to the dispatch
/// chunk or dropped for crossing its border.
pub(crate) struct MelonPileAttemptOutcome {
    pub origin: (i32, i32, i32),
    pub heightmap_surface_y: i32,
    pub outcome: HorizonFeatureOutcome,
    pub spill: PileBorderSpillReport,
}

/// Reader answer from the heightmap surface alone:
/// an overlay entry wins (explicit air included),
/// otherwise only the surface cell itself
/// (`y == height`, answered with its real top name)
/// is solid. Below-surface cells are NOT invented
/// `stone` and above-surface cells under sea level
/// are NOT invented `water`: a
/// heightmap knows the surface, not the column
/// interior, so unknown cells read as air and can
/// neither support a pile nor block a candidate.
/// Real interior/canopy blocks reach the pile only
/// through explicit `overlay` entries.
fn melon_heightmap_surface_block(
    surface: Option<(i32, &'static str)>,
    overlay: Option<Option<&'static str>>,
    y: i32,
) -> Option<&'static str> {
    if let Some(entry) = overlay {
        return entry;
    }
    match surface {
        Some((height, top)) if y == height => Some(top),
        _ => None,
    }
}

/// Melon attempt on the heightmap surface, with no
/// invented terrain and no invented soil gate.
/// `surface(x, z)` answers a column's real
/// `(top-block y, top name)` or `None` if the
/// column is unknown; it must be deterministic, as
/// it is consulted for the drawn column's height
/// (feeding [`melon_attempt_origin`]'s BDS
/// `[0, 2*heightmap]` y extent) and again for every
/// candidate/support column the pile reads. An
/// unknown drawn column ends the attempt as
/// `Ok(None)` after the x/z draws, before the gate
/// and any pile RNG -- no substitute height is
/// invented. `overlay(x, y, z)` answers
/// `Some(entry)` for a captured real cell (`entry`
/// itself `None` for explicit air) and `None` for
/// no captured cell; only overlay entries can put
/// support above or below the surface.
///
/// Soil gate, exact: there is none. The BDS rule
/// (see [`melon_attempt_origin`]) has no soil list,
/// so the surface top name reaches Horizon's
/// air/sturdy check (plus the dirt-path coin flip)
/// verbatim at the origin and every spill cell:
/// non-soil sturdy tops (stone, sand, ...) support
/// exactly like grass, and non-sturdy tops refuse
/// whatever family they belong to. Do not add a
/// soil allow-list here; it would skew density
/// without being vanilla. `gate` is the jungle-tag
/// verdict at the drawn column, consulted exactly
/// once iff an origin on a known surface was drawn.
/// Border spill is kept whole in the outcome and
/// accounted in the returned `spill` report.
pub(crate) fn horizon_melon_pile_attempt_heightmap_surface(
    cx: i32,
    cz: i32,
    rng: &mut LegacyRandom,
    surface: impl Fn(i32, i32) -> Option<(i32, &'static str)>,
    mut gate: impl FnMut(i32, i32, i32) -> bool,
    overlay: impl FnMut(
        i32, i32, i32,
    ) -> Option<Option<&'static str>>,
) -> Result<Option<MelonPileAttemptOutcome>, String> {
    let drawn_surface_y = std::cell::Cell::new(None);
    let Some(origin) = melon_attempt_origin(
        cx, cz, rng,
        |x, z| match surface(x, z) {
            Some((height, _)) => {
                drawn_surface_y.set(Some(height));
                height
            }
            // Unknown column: height -2 inverts the
            // y extent, so no origin is drawn and
            // no height is invented.
            None => -2,
        },
    ) else {
        return Ok(None);
    };
    let Some(heightmap_surface_y) = drawn_surface_y.get()
    else {
        return Ok(None);
    };
    if !gate(origin.0, origin.1, origin.2) {
        return Ok(None);
    }
    let overlay = std::cell::RefCell::new(overlay);
    let outcome = horizon_melon_pile_cells(
        origin, rng,
        |x, y, z| {
            melon_heightmap_surface_block(
                surface(x, z),
                overlay.borrow_mut()(x, y, z),
                y,
            )
        },
    )?;
    let spill = pile_border_spill_report(
        (cx, cz),
        outcome.cells.iter().map(|cell| cell.pos),
    );
    Ok(Some(MelonPileAttemptOutcome {
        origin,
        heightmap_surface_y,
        outcome,
        spill,
    }))
}

#[cfg(all(test, feature = "g1-tests"))]
mod melon_heightmap_surface_attempt_tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn surface_reader_invents_no_stone_or_water() {
        // Below the surface is unknown, not stone;
        // above it under sea level is unknown, not
        // water; only the surface cell answers its
        // real top name. Overlay entries (explicit
        // air included) always win.
        let surface = Some((60, "sand"));
        assert_eq!(
            melon_heightmap_surface_block(surface, None, 59),
            None, "invented stone below surface");
        assert_eq!(
            melon_heightmap_surface_block(surface, None, 60),
            Some("sand"));
        assert_eq!(
            melon_heightmap_surface_block(surface, None, 61),
            None, "invented water above surface");
        assert_eq!(
            melon_heightmap_surface_block(surface, None, 62),
            None, "invented water above surface");
        assert_eq!(
            melon_heightmap_surface_block(None, None, 60),
            None, "unknown column invented terrain");
        assert_eq!(
            melon_heightmap_surface_block(
                surface, Some(None), 60),
            None, "explicit air fell through to surface");
        assert_eq!(
            melon_heightmap_surface_block(
                surface, Some(Some("oak_leaves")), 59),
            Some("oak_leaves"),
            "real overlay cell below surface lost");
    }

    #[test]
    fn surface_attempt_radius_bounds_spread_seeds_stepped_heightmap() {
        // Radius bounds through the heightmap path,
        // not just the direct pile: 256 spread seeds
        // (golden-ratio multiplier; consecutive seeds
        // correlate the first LCG draw) over a
        // stepped heightmap (top y 4..=8 by column,
        // low so the BDS y extent [0, 2*heightmap]
        // lands near the surface often enough to
        // stamp). A clone stream predicts each
        // attempt exactly: x/z draws in [0, 16], y
        // in [0, 2*(drawn height + 1)] -- the drawn
        // column's height, not a neighbour's -- then
        // Horizon's rx/rz draws, each in
        // BLOCK_PILE_RADIUS_MIN..=MAX. No cell may
        // exceed its own seed's predicted radius on
        // either axis (a fixed/wider/swapped radius
        // breaks this), layers are origin..=origin+1,
        // every lower cell stands on that column's
        // surface and every upper cell on the surface
        // or a lower melon (no invented support on
        // the steps), and spill accounting covers
        // every cell with overshoot at most the
        // offset-16 origin plus the maximum radius.
        // Exact aggregates (LCG + Horizon-walk
        // simulation, validated against the seed-16
        // and seed-5596 cells/streams pinned above)
        // keep the sweep non-vacuous: all four
        // (rx, rz) combos, 101 stamping attempts,
        // both layers, signed maximum reach in all
        // four directions, and real border spill.
        // Per-combo aggregates (landed / nonempty /
        // cells / spill, layers, signed reach, in
        // (2,2) (2,3) (3,2) (3,3) order) pin the
        // radius spread itself: transposing rx/rz
        // or widening one axis moves cells between
        // combos even when grand totals survive.
        // Origin histograms pin the 17-wide x/z
        // spread (offset-16 column included) and
        // the drawn stepped heights; cells by
        // py - drawn height pin the stepped support
        // window (stamps only -4..=5, well outside
        // the landed 0..=1 band); spill
        // destinations and the max-overshoot
        // histogram pin where the border cells go.
        fn height(x: i32, z: i32) -> i32 {
            4 + (x * 7 + z * 13).rem_euclid(5)
        }
        assert_eq!(BLOCK_PILE_RADIUS_MIN, 2);
        assert_eq!(BLOCK_PILE_RADIUS_MAX, 3);
        assert_eq!(MELON_PILE_SNAPSHOT_RADIUS,
                   BLOCK_PILE_RADIUS_MAX);
        let mut combos =
            std::collections::BTreeMap::new();
        let (mut landed, mut nonempty, mut total) =
            (0usize, 0usize, 0usize);
        let mut reach = [0usize; 4];
        let mut layers = [0usize; 2];
        let mut spill_total = 0usize;
        // Per-(rx, rz) aggregates, index
        // (rx - 2) * 2 + (rz - 2).
        let mut combo_stats = [[0usize; 4]; 4];
        let mut combo_layers = [[0usize; 2]; 4];
        let mut combo_reach = [[0usize; 4]; 4];
        let mut px_hist = [0usize; 17];
        let mut pz_hist = [0usize; 17];
        let mut ph_hist = [0usize; 5];
        // Cells by py - ph, offset +8 (-8..=10).
        let mut rel_cells = [0usize; 19];
        let mut spill_dest =
            std::collections::BTreeMap::new();
        let mut overshoot_hist = [0usize; 5];
        let mut in_origin_total = 0usize;
        for i in 0..256i64 {
            let seed = i.wrapping_mul(2_654_435_761);
            let mut predict = LegacyRandom::new(seed);
            let px = predict.next_int_bound_panic(17);
            let pz = predict.next_int_bound_panic(17);
            let ph = height(px, pz);
            let py = predict
                .next_int_bound_panic(2 * (ph + 1) + 1);
            let span = BLOCK_PILE_RADIUS_MAX
                - BLOCK_PILE_RADIUS_MIN + 1;
            let rx = BLOCK_PILE_RADIUS_MIN
                + predict.next_int_bound_panic(span);
            let rz = BLOCK_PILE_RADIUS_MIN
                + predict.next_int_bound_panic(span);
            assert!((BLOCK_PILE_RADIUS_MIN
                     ..=BLOCK_PILE_RADIUS_MAX)
                        .contains(&rx));
            assert!((BLOCK_PILE_RADIUS_MIN
                     ..=BLOCK_PILE_RADIUS_MAX)
                        .contains(&rz));
            *combos.entry((rx, rz)).or_insert(0) += 1;
            let ci = ((rx - BLOCK_PILE_RADIUS_MIN) * 2
                + (rz - BLOCK_PILE_RADIUS_MIN))
                as usize;
            px_hist[px as usize] += 1;
            pz_hist[pz as usize] += 1;
            ph_hist[(ph - 4) as usize] += 1;
            if py == ph || py == ph + 1 {
                landed += 1;
                combo_stats[ci][0] += 1;
            }
            let mut rng = LegacyRandom::new(seed);
            let attempt =
                horizon_melon_pile_attempt_heightmap_surface(
                    0, 0, &mut rng,
                    |x, z| Some((height(x, z), "stone")),
                    |_, _, _| true,
                    |_, _, _| None,
                ).unwrap()
                .expect("known surface attempts");
            assert_eq!(attempt.origin, (px, py, pz),
                       "seed {seed} origin drifted");
            assert_eq!(attempt.heightmap_surface_y, ph,
                       "seed {seed} drawn height");
            assert!((0..=16).contains(&px)
                    && (0..=16).contains(&pz)
                    && (0..=2 * (ph + 1)).contains(&py),
                    "seed {seed} origin extent");
            assert!(attempt.outcome.placed,
                    "seed {seed}");
            let cells = &attempt.outcome.cells;
            if !cells.is_empty() {
                nonempty += 1;
                combo_stats[ci][1] += 1;
            }
            total += cells.len();
            combo_stats[ci][2] += cells.len();
            rel_cells[(py - ph + 8) as usize] +=
                cells.len();
            spill_total += attempt.spill.spill;
            combo_stats[ci][3] += attempt.spill.spill;
            assert_eq!(attempt.spill.total, cells.len(),
                       "seed {seed} spill total");
            assert_eq!(attempt.spill.in_origin_chunk
                       + attempt.spill.spill,
                       cells.len(), "seed {seed}");
            assert_eq!(
                attempt.spill.spill_chunks.iter()
                    .map(|(_, n)| n).sum::<usize>(),
                attempt.spill.spill, "seed {seed}");
            assert!(attempt.spill.max_overshoot
                    <= 1 + BLOCK_PILE_RADIUS_MAX,
                    "seed {seed} overshoot");
            assert_eq!(attempt.spill.beyond_margin, 0,
                       "seed {seed}");
            in_origin_total +=
                attempt.spill.in_origin_chunk;
            overshoot_hist[attempt.spill
                .max_overshoot as usize] += 1;
            for (dest, n) in &attempt.spill.spill_chunks
            {
                *spill_dest.entry(*dest).or_insert(0)
                    += n;
            }
            let lower: Vec<(i32, i32)> = cells.iter()
                .filter(|c| c.pos.1 == py)
                .map(|c| (c.pos.0, c.pos.2))
                .collect();
            for cell in cells {
                assert_eq!(cell.name, "melon",
                           "seed {seed}: {cell:?}");
                assert!((cell.pos.0 - px).abs() <= rx,
                        "seed {seed} rx {rx}: {cell:?}");
                assert!((cell.pos.2 - pz).abs() <= rz,
                        "seed {seed} rz {rz}: {cell:?}");
                assert!((py..=py + 1)
                            .contains(&cell.pos.1),
                        "seed {seed}: {cell:?}");
                // Candidate is air (not the surface
                // cell itself) and supported by the
                // real stepped surface or, upper
                // layer only, a lower melon.
                assert_ne!(height(cell.pos.0, cell.pos.2),
                           cell.pos.1,
                           "seed {seed}: {cell:?}");
                if cell.pos.1 == py {
                    assert_eq!(
                        height(cell.pos.0, cell.pos.2),
                        py - 1,
                        "seed {seed} lower support:                          {cell:?}");
                } else {
                    assert!(
                        height(cell.pos.0, cell.pos.2)
                            == py
                        || lower.contains(
                            &(cell.pos.0, cell.pos.2)),
                        "seed {seed} upper support:                          {cell:?}");
                }
                layers[(cell.pos.1 - py) as usize] += 1;
                combo_layers[ci]
                    [(cell.pos.1 - py) as usize] += 1;
                if cell.pos.0 - px
                    == -BLOCK_PILE_RADIUS_MAX {
                    reach[0] += 1;
                    combo_reach[ci][0] += 1;
                }
                if cell.pos.0 - px
                    == BLOCK_PILE_RADIUS_MAX {
                    reach[1] += 1;
                    combo_reach[ci][1] += 1;
                }
                if cell.pos.2 - pz
                    == -BLOCK_PILE_RADIUS_MAX {
                    reach[2] += 1;
                    combo_reach[ci][2] += 1;
                }
                if cell.pos.2 - pz
                    == BLOCK_PILE_RADIUS_MAX {
                    reach[3] += 1;
                    combo_reach[ci][3] += 1;
                }
            }
        }
        assert_eq!(
            combos,
            std::collections::BTreeMap::from([
                ((2, 2), 62), ((2, 3), 51),
                ((3, 2), 73), ((3, 3), 70),
            ]),
            "rx/rz combo counts drifted");
        assert_eq!((landed, nonempty, total),
                   (38, 101, 406),
                   "heightmap sweep density drifted");
        assert_eq!(layers, [173, 233],
                   "layer counts drifted");
        assert_eq!(reach, [10, 3, 3, 3],
                   "signed max reach drifted");
        assert_eq!(spill_total, 68,
                   "border spill drifted");
        // Per-combo (landed, nonempty, cells,
        // spill): wider radii stamp and spill
        // more, and (2,3) vs (3,2) differ, so an
        // rx/rz transposition cannot hide behind
        // the grand totals above.
        assert_eq!(
            combo_stats,
            [[8, 20, 79, 5], [8, 31, 127, 22],
             [10, 22, 82, 5], [12, 28, 118, 36]],
            "per-combo aggregates drifted");
        assert_eq!(
            combo_layers,
            [[36, 43], [49, 78], [39, 43], [49, 69]],
            "per-combo layer counts drifted");
        assert_eq!(
            combo_reach,
            [[0, 0, 0, 0], [0, 0, 2, 1],
             [4, 0, 0, 0], [6, 3, 1, 2]],
            "per-combo signed reach drifted");
        assert_eq!(
            px_hist,
            [11, 17, 15, 16, 15, 11, 11, 20, 17,
             16, 13, 18, 12, 16, 18, 14, 16],
            "origin x spread drifted");
        assert_eq!(
            pz_hist,
            [16, 25, 11, 10, 16, 11, 18, 15, 11,
             13, 19, 17, 9, 17, 21, 10, 17],
            "origin z spread drifted");
        assert_eq!(ph_hist, [60, 58, 46, 42, 50],
                   "drawn stepped heights drifted");
        // Cells by py - ph (-8..=10): stamps only
        // in -4..=5, where a stepped neighbour
        // (top 4..=8) can support the pile; the
        // peak at +1 is the drawn surface itself.
        assert_eq!(
            rel_cells,
            [0, 0, 0, 0, 2, 20, 12, 31, 63, 89,
             62, 69, 50, 8, 0, 0, 0, 0, 0],
            "stepped support window drifted");
        assert_eq!(in_origin_total, 338,
                   "in-origin cells drifted");
        assert_eq!(
            spill_dest,
            std::collections::BTreeMap::from([
                ((-1, 0), 8), ((0, -1), 16),
                ((0, 1), 12), ((1, 0), 32),
            ]),
            "spill destinations drifted");
        // Attempts by max overshoot 0..=4: real
        // spill reaches 3 (offset-16 origin plus
        // radius 3), never the asserted cap 4.
        assert_eq!(overshoot_hist, [223, 21, 10, 2, 0],
                   "max-overshoot histogram drifted");
    }

    #[test]
    fn surface_attempt_no_invented_support_across_step() {
        // East columns' real surface sits at y=60;
        // a heightfield reader inventing stone
        // below the top would support y=64 melons
        // there on invented y=63 stone. The surface
        // reader must place only over the west
        // columns whose surface really is y=63.
        let mut found = false;
        for seed in 0..8192i64 {
            let attempt =
                horizon_melon_pile_attempt_heightmap_surface(
                    0, 0, &mut LegacyRandom::new(seed),
                    |x, _| Some(if x < 16 {
                        (63, "grass_block")
                    } else {
                        (60, "grass_block")
                    }),
                    |_, _, _| true,
                    |_, _, _| None,
                ).unwrap();
            let Some(attempt) = attempt else { continue };
            if attempt.origin.1 != 64
                || !attempt.outcome.cells.iter()
                    .any(|c| c.pos.0 < 16)
            {
                continue;
            }
            assert!(
                attempt.outcome.cells.iter()
                    .all(|c| c.pos.0 < 16),
                "seed {seed} melon on invented stone: {:?}",
                attempt.outcome.cells);
            found = true;
            break;
        }
        assert!(found, "no surface-layer step seed");
    }

    #[test]
    fn surface_attempt_soil_gate_exactly_absent() {
        // No soil allow-list: non-soil sturdy tops
        // support exactly like grass (same origin,
        // cells and stream), non-sturdy tops refuse
        // outright. A re-added soil gate would
        // reject stone/sand here.
        let seed = (0..8192i64).find(|&seed| {
            horizon_melon_pile_attempt_heightmap_surface(
                0, 0, &mut LegacyRandom::new(seed),
                |_, _| Some((63, "grass_block")),
                |_, _, _| true,
                |_, _, _| None,
            ).unwrap().is_some_and(|attempt| {
                attempt.origin.1 == 64
                    && !attempt.outcome.cells.is_empty()
            })
        }).expect("a surface-layer seed with cells");
        let run = |top: &'static str| {
            let mut rng = LegacyRandom::new(seed);
            let attempt =
                horizon_melon_pile_attempt_heightmap_surface(
                    0, 0, &mut rng,
                    move |_, _| Some((63, top)),
                    |_, _, _| true,
                    |_, _, _| None,
                ).unwrap().expect("known surface attempts");
            (attempt, rng.next_long())
        };
        let (grass, grass_next) = run("grass_block");
        assert!(!grass.outcome.cells.is_empty());
        for top in ["stone", "sand", "dirt"] {
            let (attempt, next) = run(top);
            assert_eq!(attempt.origin, grass.origin, "{top}");
            assert_eq!(attempt.outcome.cells,
                       grass.outcome.cells,
                       "{top} soil-gated away");
            assert_eq!(next, grass_next, "{top} stream");
        }
        for top in ["torch", "oak_leaves", "carpet"] {
            let (attempt, _) = run(top);
            assert!(attempt.outcome.cells.is_empty(),
                    "{top} supported a pile: {:?}",
                    attempt.outcome.cells);
            assert_eq!(attempt.spill.total, 0, "{top}");
        }
    }

    #[test]
    fn surface_attempt_unknown_column_no_gate_no_invented_height() {
        // Unknown drawn column: no attempt, gate
        // never consulted, stream exactly the x/z
        // draws (no y draw on an invented height).
        let gated = Cell::new(0usize);
        let mut rng = LegacyRandom::new(42);
        let attempt =
            horizon_melon_pile_attempt_heightmap_surface(
                0, 0, &mut rng,
                |_, _| None,
                |_, _, _| {
                    gated.set(gated.get() + 1);
                    true
                },
                |_, _, _| None,
            ).unwrap();
        assert!(attempt.is_none());
        assert_eq!(gated.get(), 0, "gate consulted");
        let mut expect = LegacyRandom::new(42);
        let _ = expect.next_int_bound_panic(17);
        let _ = expect.next_int_bound_panic(17);
        assert_eq!(rng.next_long(), expect.next_long(),
                   "y drawn on invented height");
    }

    #[test]
    fn surface_attempt_gate_reject_no_overlay_no_pile_rng() {
        // Known surface, jungle gate says no: the
        // surface is consulted exactly once, for
        // the drawn column only (its height feeds
        // the y extent), the gate exactly once at
        // the full drawn origin, and the overlay
        // is never read -- no pile runs, so the
        // stream is exactly the origin draws. A
        // wrapper that pre-read the overlay or
        // re-asked the surface for spill columns
        // before the gate would break the counts
        // even though Ok(None) looks the same.
        let want = melon_attempt_origin(
            0, 0, &mut LegacyRandom::new(42), |_, _| 63)
            .unwrap();
        let surface_calls = Cell::new(0usize);
        let surface_seen = Cell::new(None);
        let gated = Cell::new(None);
        let overlay_calls = Cell::new(0usize);
        let mut rng = LegacyRandom::new(42);
        let attempt =
            horizon_melon_pile_attempt_heightmap_surface(
                0, 0, &mut rng,
                |x, z| {
                    surface_calls.set(
                        surface_calls.get() + 1);
                    surface_seen.set(Some((x, z)));
                    Some((63, "stone"))
                },
                |x, y, z| {
                    gated.set(Some((x, y, z)));
                    false
                },
                |_, _, _| {
                    overlay_calls.set(
                        overlay_calls.get() + 1);
                    None
                },
            ).unwrap();
        assert!(attempt.is_none());
        assert_eq!(surface_calls.get(), 1);
        assert_eq!(surface_seen.get(),
                   Some((want.0, want.2)));
        assert_eq!(gated.get(), Some(want));
        assert_eq!(overlay_calls.get(), 0,
                   "overlay read on gate reject");
        let mut expect = LegacyRandom::new(42);
        melon_attempt_origin(0, 0, &mut expect, |_, _| 63);
        assert_eq!(rng.next_long(), expect.next_long(),
                   "pile RNG drawn on gate reject");
    }

    #[test]
    fn surface_attempt_overlay_support_and_explicit_air() {
        // Overlay is the only route to support off
        // the surface (canopy/overlay cells), and
        // explicit-air overlay entries remove the
        // surface support itself. Both must be
        // exactly the manual pile over the reader
        // answers they produce -- same cells, same
        // stream -- not a second placement rule.
        // Canopy: drawn origin well above the
        // y=63 surface, overlay stone only at
        // origin.y - 1.
        let mut found = None;
        for seed in 0..8192i64 {
            let mut manual = LegacyRandom::new(seed);
            let Some(origin) = melon_attempt_origin(
                0, 0, &mut manual, |_, _| 63)
            else { continue };
            if !(66..=120).contains(&origin.1) {
                continue;
            }
            let support_y = origin.1 - 1;
            let out = horizon_melon_pile_cells(
                origin, &mut manual,
                |_, y, _| {
                    if y == support_y {
                        Some("stone")
                    } else {
                        None
                    }
                },
            ).unwrap();
            if !out.cells.is_empty() {
                found = Some((seed, origin, out, manual));
                break;
            }
        }
        let (seed, want, manual_out, mut manual) =
            found.expect("a canopy-supported seed");
        let support_y = want.1 - 1;
        let mut rng = LegacyRandom::new(seed);
        let attempt =
            horizon_melon_pile_attempt_heightmap_surface(
                0, 0, &mut rng,
                |_, _| Some((63, "stone")),
                |_, _, _| true,
                move |_, y, _| {
                    if y == support_y {
                        Some(Some("stone"))
                    } else {
                        None
                    }
                },
            ).unwrap().expect("known surface attempts");
        assert_eq!(attempt.origin, want);
        assert_eq!(attempt.heightmap_surface_y, 63);
        assert!(!attempt.outcome.cells.is_empty(),
                "overlay canopy support lost");
        assert!(attempt.outcome.cells.iter().all(|c| {
            c.name == "melon"
                && (want.1..=want.1 + 1).contains(&c.pos.1)
        }), "canopy cells off-layer: {:?}",
            attempt.outcome.cells);
        assert_eq!(attempt.outcome, manual_out);
        assert_eq!(rng.next_long(), manual.next_long(),
                   "overlay wrapper drew extra RNG");
        // Explicit air over the whole surface:
        // origin on the surface layer, surface top
        // stone, but every y=63 cell is captured
        // air, so nothing can stamp -- exactly
        // the all-air manual pile. Falling through
        // to the surface name would place melons
        // on support the overlay says is gone.
        let mut found = None;
        for seed in 0..8192i64 {
            let mut manual = LegacyRandom::new(seed);
            let Some(origin) = melon_attempt_origin(
                0, 0, &mut manual, |_, _| 63)
            else { continue };
            if origin.1 != 64 {
                continue;
            }
            // Prove this origin really can stamp on
            // the intact surface first, so the empty
            // explicit-air result below is the
            // overlay's doing, not a barren draw.
            let supported = horizon_melon_pile_cells(
                origin, &mut manual,
                |_, y, _| {
                    if y <= 63 { Some("stone") }
                    else { None }
                },
            ).unwrap();
            if supported.cells.is_empty() {
                continue;
            }
            // Stream oracle: replay seed -> origin,
            // then the all-air manual pile.
            let mut manual = LegacyRandom::new(seed);
            melon_attempt_origin(
                0, 0, &mut manual, |_, _| 63);
            let out = horizon_melon_pile_cells(
                origin, &mut manual, |_, _, _| None)
                .unwrap();
            found = Some((seed, origin, out, manual));
            break;
        }
        let (seed, want, manual_out, mut manual) =
            found.expect("a surface-layer seed");
        let mut rng = LegacyRandom::new(seed);
        let attempt =
            horizon_melon_pile_attempt_heightmap_surface(
                0, 0, &mut rng,
                |_, _| Some((63, "stone")),
                |_, _, _| true,
                |_, y, _| {
                    if y == 63 { Some(None) } else { None }
                },
            ).unwrap().expect("known surface attempts");
        assert_eq!(attempt.origin, want);
        assert!(attempt.outcome.cells.is_empty(),
                "melon on explicit-air surface: {:?}",
                attempt.outcome.cells);
        assert_eq!(attempt.spill.total, 0);
        assert_eq!(attempt.outcome, manual_out);
        assert_eq!(rng.next_long(), manual.next_long(),
                   "explicit-air wrapper drew extra RNG");
    }

}

/// Vanilla `pile_hay`: hay pile (plains/village). Cells
/// are named `hay_block` with `axis=y`; stamp as
/// `minecraft:hay_block` with `pillar_axis=y`.
/// Attempt contract (features.rs
/// `decoration_hay_pile_attempt`):
/// rarity draw, then in_square column inside the
/// chunk, then the caller's biome column gate on
/// chunk-local `(lx, lz)`, then this preset at
/// `(chunk_x + lx, height + 1, chunk_z + lz)` on the
/// same stream. Rarity stays caller-supplied; the
/// production value 4 is INVENTED, not vanilla
/// density (module header).
/// Ungated: no rarity draw here — production's
/// decoration attempt already drew rarity +
/// in_square upstream (module header), so gating
/// this preset too would double-gate density.
pub(crate) fn horizon_hay_pile_cells(
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<HorizonFeatureOutcome, String> {
    // Build-ceiling clip as in the melon preset:
    // the upper layer at `max_y + 1` (origin at
    // `max_y`) must not reach the caller's stamp.
    horizon_block_pile_cells("hay_block", origin, rng, block)
        .map(pile_cells_within_build_height)
}

/// Default hay-pile rarity (1-in-N chunks) when a
/// caller configures none. UNPROVEN / INVENTED:
/// no BDS or datapack placed-feature rarity for
/// `pile_hay` is in-repo (module header), so 4
/// is NOT vanilla density until a BDS census
/// replaces it. This constant is the single
/// owner in production too: worldgen's
/// `decorate_pile_hay` passes it directly into
/// features.rs `decoration_hay_pile_attempt`
/// (no worldgen duplicate rarity constant
/// remains to drift from it). Editing it
/// here is therefore a production density
/// change, not a default-only tweak. Do not
/// cite this default as evidence for density.
pub(crate) const HAY_PILE_DEFAULT_RARITY_UNPROVEN: i32 = 4;

#[cfg(all(test, feature = "g1-tests"))]
mod hay_rarity_edge_tests {
    use super::{
        horizon_hay_pile_cells,
        LegacyRandom, MIN_Y,
        HAY_PILE_DEFAULT_RARITY_UNPROVEN,
    };
    use std::cell::Cell;

    #[test]
    fn hay_rarity_single_owner_source_path_pin() {
        // Single-owner SOURCE pin (the value, the
        // one definition, the no-literal drive and
        // None == const are pinned elsewhere; the
        // source path was not): production must
        // name this file's const by its fully
        // qualified `crate::live48::block_pile::`
        // path, inline as the attempt's rarity
        // argument -- not via a `use ... as` alias,
        // a shadowing `let`, a same-named const in
        // another module, or an alias-owner const
        // (`const X: i32 = HAY...;`) that a census
        // correction here would silently leave
        // behind. features.rs must never name the
        // const at all: rarity stays caller-
        // supplied there, so this file is the only
        // place the value can be edited. Needles
        // concat!-split so this test's own source
        // cannot satisfy or break a count.
        let hay_const = concat!(
            "HAY_PILE_DEFAULT_RARITY_", "UNPROVEN");
        let own = include_str!("block_pile.rs");
        let worldgen = include_str!("../worldgen.rs");
        let features = include_str!("../features.rs");
        let n = |s: &str, needle: &str| {
            s.matches(needle).count()
        };
        // Exactly one definition, here, with the
        // invented value; no alias-owner const in
        // any of the three files on the route.
        assert_eq!(n(own, concat!(
            "pub(crate) const ",
            "HAY_PILE_DEFAULT_RARITY_",
            "UNPROVEN: i32 = 4;")), 1);
        for src in [own, worldgen, features] {
            assert_eq!(n(src, concat!(
                ": i32 = ",
                "HAY_PILE_DEFAULT_RARITY_",
                "UNPROVEN")), 0, "alias-owner const");
            assert_eq!(n(src, concat!(
                "HAY_PILE_DEFAULT_RARITY_",
                "UNPROVEN as ")), 0, "renamed import");
        }
        // No same-named duplicate or shadow at the
        // caller, and features never names it.
        for src in [worldgen, features] {
            assert_eq!(n(src, concat!(
                "const HAY_PILE_DEFAULT_",
                "RARITY")), 0, "duplicate owner");
            assert_eq!(n(src, concat!(
                "let HAY_PILE_DEFAULT_",
                "RARITY")), 0, "shadowing binding");
        }
        assert_eq!(n(features, hay_const), 0,
            "features must stay caller-supplied");
        // Production slice: the const is named
        // exactly once, whitespace-stripped it is
        // the qualified path inline as the
        // attempt's rarity argument (no
        // intermediate binding to re-point).
        let start = worldgen
            .find("\n    fn decorate_pile_hay(")
            .expect("hay attempt site");
        let rest = &worldgen[start..];
        // End marker is the next fn's doc after
        // `decorate_pile_hay`: the former
        // `pile_snow` attempt site that used to
        // follow it is deleted with the dead
        // snow-deviation route (module header),
        // so it can no longer bound this slice.
        let end = rest
            .find(concat!(
                "\n    /// `query.noise(trunc",
                "(originx/80)"))
            .expect("hay attempt site end");
        let hay = &rest[..end];
        assert_eq!(n(hay, hay_const), 1);
        let flat: String = hay.chars()
            .filter(|c| !c.is_whitespace())
            .collect();
        assert_eq!(n(&flat, concat!(
            "decoration_hay_pile_attempt(cx,cz,",
            "crate::live48::block_pile::",
            "HAY_PILE_DEFAULT_RARITY_",
            "UNPROVEN,")), 1,
            "rarity argument is not the qualified              single-owner const inline");
    }

}

#[cfg(all(test, feature = "g1-tests"))]
mod hay_axis_exhaustive_tests {
    use super::{
        bedrock_pile_cell, block_pile_feature_json,
        explicit_hay_axis_cells,
        horizon_block_pile_cells, horizon_hay_pile_cells,
        HAY_PILE_DEFAULT_RARITY_UNPROVEN,
        HorizonFeatureOutcome, LegacyRandom, MIN_Y,
    };
    use crate::features::HorizonPlacedCell;

    fn spread(i: i64) -> i64 {
        i.wrapping_mul(2_654_435_761)
    }

    fn ground64(_: i32, y: i32, _: i32)
        -> Option<&'static str>
    {
        if y <= 63 { Some("grass_block") } else { None }
    }

    fn check_cell(cell: &HorizonPlacedCell, ctx: &str) {
        assert_eq!(cell.name, "hay_block", "{ctx}: {cell:?}");
        // Exact property list, not `contains`: a
        // duplicate `axis=x`/`axis=z` beside `axis=y`,
        // or a leaked `pillar_axis`/`layers`/`height`,
        // must fail here even though the stamp's
        // last-key-wins reader might mask it.
        assert_eq!(
            cell.properties,
            vec![("axis", "y")],
            "{ctx}: {cell:?}"
        );
        assert_eq!(
            bedrock_pile_cell(cell.name, &cell.properties),
            Some(("minecraft:hay_block",
                  vec![("pillar_axis".into(),
                        "y".into())])),
            "{ctx}: {cell:?}"
        );
    }

    /// Every raw write AND every final (stamped) cell
    /// is exactly `hay_block[axis=y]` ->
    /// `minecraft:hay_block[pillar_axis=y]`. Returns
    /// (lower, upper) raw-cell counts so callers can
    /// prove both layers were actually exercised.
    fn assert_axis_y(
        out: &HorizonFeatureOutcome,
        origin_y: i32,
        ctx: &str,
    ) -> (usize, usize) {
        let (mut lower, mut upper) = (0usize, 0usize);
        for cell in &out.cells {
            check_cell(cell, ctx);
            if cell.pos.1 == origin_y {
                lower += 1;
            } else if cell.pos.1 == origin_y + 1 {
                upper += 1;
            } else {
                panic!("{ctx}: cell outside pile layers \
                        {cell:?}");
            }
        }
        for cell in &out.final_cells() {
            check_cell(cell, ctx);
        }
        assert_eq!(
            out.count("hay_block"),
            out.final_cells().len(),
            "{ctx}: non-hay final cell"
        );
        (lower, upper)
    }

    #[test]
    fn hay_axis_y_all_cells_origins_and_seeds() {
        // Exhaustive over origin class x spread seed:
        // chunk corner (spill east/south), negative
        // chunk corner (spill west/north), offset-16
        // neighbour origin, far origin at the lowest
        // legal layer, and the build ceiling (upper
        // layer clipped away, lower still axis=y).
        // Prior pins were one seed at (0, 64, 0) with
        // `contains(axis=y)`, which a per-layer,
        // per-border or duplicate-axis regression
        // would have passed.
        let origins = [
            (0, 64, 0),
            (15, 64, 15),
            (-16, 64, -16),
            (16, 70, -33),
            (-1000, MIN_Y + 5, 1000),
            (7, MIN_Y + 383, -7),
        ];
        let (mut total, mut spill) = (0usize, 0usize);
        for origin in origins {
            let (mut lower, mut upper) = (0usize, 0usize);
            for i in 0..128i64 {
                let seed = spread(i);
                let out = horizon_hay_pile_cells(
                    origin,
                    &mut LegacyRandom::new(seed),
                    |_, y, _| {
                        if y < origin.1 {
                            Some("grass_block")
                        } else {
                            None
                        }
                    },
                ).unwrap();
                assert!(out.placed,
                        "origin {origin:?} seed {seed}");
                let ctx = format!(
                    "origin {origin:?} seed {seed}");
                let (lo, up) =
                    assert_axis_y(&out, origin.1, &ctx);
                lower += lo;
                upper += up;
                total += out.cells.len();
                spill += out.cells.iter().filter(|c| {
                    (origin == (15, 64, 15)
                        && (c.pos.0 > 15 || c.pos.2 > 15))
                        || (origin == (-16, 64, -16)
                            && (c.pos.0 < -16
                                || c.pos.2 < -16))
                }).count();
            }
            assert!(lower > 0,
                    "origin {origin:?}: no lower cells");
            if origin.1 < MIN_Y + 383 {
                assert!(upper > 0,
                        "origin {origin:?}: no upper cells");
            } else {
                assert_eq!(upper, 0,
                           "ceiling origin kept upper layer");
            }
        }
        // Non-vacuous: thousands of cells checked and
        // border-spill cells among them, not only
        // in-chunk cells.
        assert!(total > 1000, "only {total} hay cells");
        assert!(spill > 0, "no border-spill hay checked");
        // Extreme seeds at the surface origin.
        for seed in [0, -1, 42, i64::MIN, i64::MAX] {
            let out = horizon_hay_pile_cells(
                (0, 64, 0),
                &mut LegacyRandom::new(seed),
                ground64,
            ).unwrap();
            let ctx = format!("extreme seed {seed}");
            let (lower, _) = assert_axis_y(&out, 64, &ctx);
            assert!(lower > 0, "{ctx}: no lower cells");
        }
    }

    #[test]
    fn hay_axis_y_all_cells_every_support() {
        // Support class must not rotate the bale:
        // sturdy soil/stone, prefixed spellings, the
        // dirt-path coin flip (both spellings), an
        // existing hay bale, and melon fruit. The
        // upper layer stands on lower hay in every
        // arm, so both layers are checked per support.
        for support in [
            "grass_block", "minecraft:grass_block",
            "stone", "dirt_path", "grass_path",
            "hay_block", "minecraft:hay_block",
            "melon", "melon_block",
        ] {
            let (mut lower, mut upper) = (0usize, 0usize);
            for i in 0..96i64 {
                let seed = spread(i);
                let out = horizon_hay_pile_cells(
                    (0, 64, 0),
                    &mut LegacyRandom::new(seed),
                    |_, y, _| match y {
                        ..=62 => Some("grass_block"),
                        63 => Some(support),
                        _ => None,
                    },
                ).unwrap();
                let ctx = format!(
                    "support {support} seed {seed}");
                let (lo, up) = assert_axis_y(&out, 64, &ctx);
                lower += lo;
                upper += up;
            }
            assert!(lower > 0 && upper > 0,
                    "support {support}: lower {lower} \
                     upper {upper}");
        }
    }

    #[test]
    fn hay_axis_explicit_not_palette_default() {
        // Simulate a palette/decoder that handed
        // back every wrong shape: axis=x, axis=z,
        // no axis at all, duplicate axes, and a
        // leaked Bedrock `pillar_axis`. The
        // emitted-cell re-stamp must normalise
        // each to exactly `axis=y` (the JSON
        // spelling is pinned verbatim in
        // `hay_axis_y_all_entry_points`), while
        // non-hay cells, order, positions and
        // `placed` pass through untouched.
        let cell = |pos, name, properties| {
            HorizonPlacedCell { pos, name, properties }
        };
        let mut out = HorizonFeatureOutcome {
            placed: true,
            cells: vec![
                cell((0, 64, 0), "hay_block",
                     vec![("axis", "x")]),
                cell((1, 64, 0), "hay_block",
                     vec![("axis", "z")]),
                cell((2, 64, 0), "hay_block", vec![]),
                cell((3, 64, 0), "hay_block",
                     vec![("axis", "y"), ("axis", "x"),
                          ("pillar_axis", "z")]),
                cell((4, 64, 0), "melon",
                     vec![("axis", "x")]),
            ],
        };
        explicit_hay_axis_cells(&mut out);
        assert!(out.placed);
        assert_eq!(
            out.cells.iter().map(|c| c.pos)
                .collect::<Vec<_>>(),
            vec![(0, 64, 0), (1, 64, 0), (2, 64, 0),
                 (3, 64, 0), (4, 64, 0)]);
        for cell in &out.cells[..4] {
            check_cell(cell, "explicit-axis");
        }
        assert_eq!(out.cells[4].name, "melon");
        assert_eq!(out.cells[4].properties,
                   vec![("axis", "x")]);
    }

    #[test]
    fn hay_axis_prefixed_name_restamped_foreign_not() {
        // The stamp gate accepts the prefixed
        // spelling `minecraft:hay_block`, so the
        // emitted-cell guarantee must too: a
        // decoder handing back that name with
        // `axis=x`/`axis=z`, no properties at
        // all, only a Bedrock `pillar_axis`, or
        // duplicate axes must still leave
        // exactly `hay_block[axis=y]` (short
        // name canonicalised, so
        // `count("hay_block")` sees every bale)
        // -> `pillar_axis=y`, never a rotated
        // or prefix-hidden bale.
        // A foreign or doubled namespace is not a
        // pile cell (exactness pin on
        // `bedrock_pile_block`) and must pass
        // through untouched, properties included.
        let cell = |pos, name, properties| {
            HorizonPlacedCell { pos, name, properties }
        };
        let mut out = HorizonFeatureOutcome {
            placed: true,
            cells: vec![
                cell((0, 64, 0), "minecraft:hay_block",
                     vec![("axis", "x")]),
                cell((1, 64, 0), "minecraft:hay_block",
                     vec![("pillar_axis", "z")]),
                cell((2, 64, 0), "minecraft:hay_block",
                     vec![("axis", "y"), ("axis", "x")]),
                cell((3, 64, 0), "minecraft:hay_block",
                     vec![]),
                cell((4, 64, 0), "minecraft:hay_block",
                     vec![("axis", "z"),
                          ("layers", "8")]),
                cell((5, 64, 0), "foo:hay_block",
                     vec![("axis", "x")]),
                cell((6, 64, 0),
                     "minecraft:minecraft:hay_block",
                     vec![("axis", "z")]),
            ],
        };
        explicit_hay_axis_cells(&mut out);
        assert!(out.placed);
        assert_eq!(
            out.cells.iter().map(|c| c.name)
                .collect::<Vec<_>>(),
            vec!["hay_block", "hay_block",
                 "hay_block", "hay_block",
                 "hay_block", "foo:hay_block",
                 "minecraft:minecraft:hay_block"]);
        // Every canonicalised bale is visible to
        // the short-name counter; the foreign /
        // doubled names are not hay cells.
        assert_eq!(out.count("hay_block"), 5);
        for cell in &out.cells[..5] {
            assert_eq!(cell.properties,
                       vec![("axis", "y")],
                       "{cell:?}");
            assert_eq!(
                bedrock_pile_cell(
                    cell.name, &cell.properties),
                Some(("minecraft:hay_block",
                      vec![("pillar_axis".into(),
                            "y".into())])),
                "{cell:?}");
        }
        assert_eq!(out.cells[5].properties,
                   vec![("axis", "x")]);
        assert_eq!(out.cells[6].properties,
                   vec![("axis", "z")]);
    }

    #[test]
    fn hay_prefixed_canonical_name_count_final_foreign_untouched() {
        // `count` counts FINAL cells (last write
        // per position wins), so canonicalising
        // `minecraft:hay_block` to the short name
        // must compose with duplicate positions:
        // a prefixed bale overwritten by a foreign
        // name leaves no hay count and the foreign
        // cell untouched; a foreign cell
        // overwritten by a prefixed bale counts
        // once as canonical `hay_block` (never
        // under the prefixed spelling); bare /
        // prefixed duplicates at one position
        // count once, not twice. Raw foreign /
        // doubled cells keep name and properties
        // exactly, even when overwritten.
        let cell = |pos, name, properties| {
            HorizonPlacedCell { pos, name, properties }
        };
        for placed in [true, false] {
            let mut out = HorizonFeatureOutcome {
                placed,
                cells: vec![
                    cell((0, 64, 0),
                         "minecraft:hay_block",
                         vec![("axis", "x")]),
                    cell((0, 64, 0), "foo:hay_block",
                         vec![("axis", "z")]),
                    cell((1, 64, 0), "foo:hay_block",
                         vec![("pillar_axis", "x")]),
                    cell((1, 64, 0),
                         "minecraft:hay_block",
                         vec![("axis", "z")]),
                    cell((2, 64, 0),
                         "minecraft:hay_block", vec![]),
                    cell((2, 64, 0), "hay_block",
                         vec![("axis", "x")]),
                    cell((3, 64, 0), "hay_block",
                         vec![("axis", "z")]),
                    cell((3, 64, 0),
                         "minecraft:hay_block",
                         vec![("pillar_axis", "x")]),
                    cell((4, 64, 0),
                         "minecraft:minecraft:hay_block",
                         vec![("axis", "x")]),
                    cell((5, 64, 0),
                         "minecraft:hay_block",
                         vec![("axis", "y")]),
                ],
            };
            explicit_hay_axis_cells(&mut out);
            assert_eq!(out.placed, placed);
            // Raw sequence: every exact hay spelling
            // canonicalised, foreign / doubled raw
            // cells (indices 1, 2, 8) untouched.
            assert_eq!(
                out.cells.iter().map(|c| c.name)
                    .collect::<Vec<_>>(),
                vec!["hay_block", "foo:hay_block",
                     "foo:hay_block", "hay_block",
                     "hay_block", "hay_block",
                     "hay_block", "hay_block",
                     "minecraft:minecraft:hay_block",
                     "hay_block"],
                "placed {placed}");
            assert_eq!(out.cells[1].properties,
                       vec![("axis", "z")]);
            assert_eq!(out.cells[2].properties,
                       vec![("pillar_axis", "x")]);
            assert_eq!(out.cells[8].properties,
                       vec![("axis", "x")]);
            // Final cells: one per position, sorted;
            // position 0 is the foreign overwrite,
            // 1/2/3/5 canonical hay, 4 doubled.
            let finals = out.final_cells();
            assert_eq!(
                finals.iter()
                    .map(|c| (c.pos, c.name))
                    .collect::<Vec<_>>(),
                vec![((0, 64, 0), "foo:hay_block"),
                     ((1, 64, 0), "hay_block"),
                     ((2, 64, 0), "hay_block"),
                     ((3, 64, 0), "hay_block"),
                     ((4, 64, 0),
                      "minecraft:minecraft:hay_block"),
                     ((5, 64, 0), "hay_block")],
                "placed {placed}");
            assert_eq!(finals[0].properties,
                       vec![("axis", "z")]);
            assert_eq!(finals[4].properties,
                       vec![("axis", "x")]);
            for cell in finals.iter()
                .filter(|c| c.name == "hay_block")
            {
                check_cell(cell, "prefixed-count-final");
            }
            // The count contract itself: canonical
            // short name only, duplicates collapsed,
            // foreign / doubled counted under their
            // own untouched names, prefixed zero.
            assert_eq!(out.count("hay_block"), 4,
                       "placed {placed}");
            assert_eq!(out.count("minecraft:hay_block"),
                       0, "placed {placed}");
            assert_eq!(out.count("foo:hay_block"), 1,
                       "placed {placed}");
            assert_eq!(
                out.count(
                    "minecraft:minecraft:hay_block"),
                1, "placed {placed}");
            assert_eq!(finals.len(), 6,
                       "placed {placed}");
            // Idempotent, foreign cells included.
            let once = out.clone();
            explicit_hay_axis_cells(&mut out);
            assert_eq!(out, once, "placed {placed}");
        }
    }

    #[test]
    fn hay_count_final_snow_melon_mixed_duplicates() {
        // Mixed-duplicate composition the foreign/
        // doubled pin above cannot show: hay, snow
        // and melon overwriting EACH OTHER at shared
        // positions. `count` is over final cells
        // (last write per position wins), so a bale
        // buried under snow/melon must not count, a
        // bale burying snow/melon counts once as
        // canonical `hay_block[axis=y]`, and snow /
        // melon self-duplicates collapse to one
        // final cell with the LAST write's exact
        // properties (snow layers preserved, never
        // restamped by the hay pass). Symmetric
        // 3 hay / 3 snow / 3 melon finals: any
        // first-write-wins or raw-count regression
        // breaks the symmetry.
        let cell = |pos, name, properties| {
            HorizonPlacedCell { pos, name, properties }
        };
        for placed in [true, false] {
            let mut out = HorizonFeatureOutcome {
                placed,
                cells: vec![
                    // 0: hay buried by snow.
                    cell((0, 64, 0), "hay_block",
                         vec![("axis", "x")]),
                    cell((0, 64, 0), "snow_layer",
                         vec![("layers", "1")]),
                    // 1: full snow buried by prefixed hay.
                    cell((1, 64, 0), "snow_layer",
                         vec![("layers", "8")]),
                    cell((1, 64, 0),
                         "minecraft:hay_block",
                         vec![("axis", "z")]),
                    // 2: melon, hay, melon again.
                    cell((2, 64, 0), "melon", vec![]),
                    cell((2, 64, 0), "hay_block", vec![]),
                    cell((2, 64, 0), "melon", vec![]),
                    // 3: hay, melon, hay again (counts 1).
                    cell((3, 64, 0), "hay_block",
                         vec![("axis", "z")]),
                    cell((3, 64, 0), "melon", vec![]),
                    cell((3, 64, 0), "hay_block",
                         vec![("axis", "x")]),
                    // 4: snow self-duplicate, last layers.
                    cell((4, 64, 0), "snow_layer",
                         vec![("layers", "3")]),
                    cell((4, 64, 0), "snow_layer",
                         vec![("layers", "1")]),
                    // 5: melon self-duplicate.
                    cell((5, 64, 0), "melon", vec![]),
                    cell((5, 64, 0), "melon", vec![]),
                    // 6: melon buried by snow.
                    cell((6, 64, 0), "melon", vec![]),
                    cell((6, 64, 0), "snow_layer",
                         vec![("layers", "2")]),
                    // 7: snow buried by melon.
                    cell((7, 64, 0), "snow_layer",
                         vec![("layers", "2")]),
                    cell((7, 64, 0), "melon", vec![]),
                    // 8: lone prefixed bale.
                    cell((8, 64, 0),
                         "minecraft:hay_block", vec![]),
                ],
            };
            assert_eq!(out.cells.len(), 19);
            explicit_hay_axis_cells(&mut out);
            assert_eq!(out.placed, placed);
            // Raw sequence untouched in length/order;
            // only hay spellings canonicalised, snow
            // and melon raw names/properties exact.
            assert_eq!(out.cells.len(), 19,
                       "placed {placed}");
            assert_eq!(out.cells[1].properties,
                       vec![("layers", "1")]);
            assert_eq!(out.cells[2].properties,
                       vec![("layers", "8")]);
            assert_eq!(out.cells[10].properties,
                       vec![("layers", "3")]);
            for raw in out.cells.iter()
                .filter(|c| c.name == "melon")
            {
                assert!(raw.properties.is_empty(),
                        "placed {placed}: {raw:?}");
            }
            // Exact finals: sorted, one per position,
            // last write wins across all three names.
            let finals = out.final_cells();
            assert_eq!(
                finals.iter().map(|c| {
                    (c.pos, c.name, c.properties.clone())
                }).collect::<Vec<_>>(),
                vec![
                    ((0, 64, 0), "snow_layer",
                     vec![("layers", "1")]),
                    ((1, 64, 0), "hay_block",
                     vec![("axis", "y")]),
                    ((2, 64, 0), "melon", vec![]),
                    ((3, 64, 0), "hay_block",
                     vec![("axis", "y")]),
                    ((4, 64, 0), "snow_layer",
                     vec![("layers", "1")]),
                    ((5, 64, 0), "melon", vec![]),
                    ((6, 64, 0), "snow_layer",
                     vec![("layers", "2")]),
                    ((7, 64, 0), "melon", vec![]),
                    ((8, 64, 0), "hay_block",
                     vec![("axis", "y")]),
                ],
                "placed {placed}");
            for cell in finals.iter()
                .filter(|c| c.name == "hay_block")
            {
                check_cell(cell, "snow-melon-mixed");
            }
            // Counts are final-cell counts, symmetric
            // despite 6 raw hay / 6 raw snow / 7 raw
            // melon writes; prefixed hay never counts.
            assert_eq!(out.count("hay_block"), 3,
                       "placed {placed}");
            assert_eq!(out.count("snow_layer"), 3,
                       "placed {placed}");
            assert_eq!(out.count("melon"), 3,
                       "placed {placed}");
            assert_eq!(out.count("minecraft:hay_block"),
                       0, "placed {placed}");
            assert_eq!(finals.len(), 9,
                       "placed {placed}");
            // Idempotent with snow/melon present.
            let once = out.clone();
            explicit_hay_axis_cells(&mut out);
            assert_eq!(out, once, "placed {placed}");
        }
    }

    #[test]
    fn hay_axis_prefixed_restamp_exhaustive_property_shapes() {
        // Exhaustive cross of the two exact hay
        // spellings (bare + one `minecraft:` prefix)
        // with every property shape a palette/decoder
        // could hand back: no properties, each axis
        // value, invalid/empty/uppercase axis, a lone
        // Bedrock `pillar_axis` (each value), axis and
        // pillar_axis disagreeing in both orders,
        // duplicate axes in both orders, and stray
        // non-axis properties. Every cell must leave
        // exactly `hay_block[axis=y]` (short name, so
        // `count` sees it) stamping to
        // `pillar_axis=y`; positions, order and
        // `placed` (both verdicts) are preserved, a
        // second re-stamp is a no-op, and prefixed
        // non-hay neighbours pass through untouched.
        let shapes: &[&[(&str, &str)]] = &[
            &[],
            &[("axis", "x")],
            &[("axis", "y")],
            &[("axis", "z")],
            &[("axis", "w")],
            &[("axis", "")],
            &[("axis", "Y")],
            &[("pillar_axis", "x")],
            &[("pillar_axis", "y")],
            &[("pillar_axis", "z")],
            &[("axis", "x"), ("pillar_axis", "z")],
            &[("pillar_axis", "z"), ("axis", "x")],
            &[("axis", "y"), ("axis", "x")],
            &[("axis", "x"), ("axis", "y")],
            &[("axis", "z"), ("layers", "8")],
            &[("height", "7"), ("axis", "x")],
            &[("foo", "bar")],
        ];
        for placed in [true, false] {
            let mut cells = Vec::new();
            for name in ["hay_block", "minecraft:hay_block"] {
                for shape in shapes {
                    let i = cells.len() as i32;
                    cells.push(HorizonPlacedCell {
                        pos: (i, 64, -i),
                        name,
                        properties: shape.to_vec(),
                    });
                }
            }
            let hay = cells.len();
            // Prefixed non-hay neighbours: the prefix
            // alone must not claim a cell.
            for (name, properties) in [
                ("minecraft:melon", vec![("axis", "x")]),
                ("minecraft:snow_layer",
                 vec![("layers", "8")]),
                ("minecraft:stone", vec![]),
            ] {
                let i = cells.len() as i32;
                cells.push(HorizonPlacedCell {
                    pos: (i, 64, -i),
                    name,
                    properties,
                });
            }
            let positions: Vec<_> =
                cells.iter().map(|c| c.pos).collect();
            let mut out = HorizonFeatureOutcome {
                placed, cells,
            };
            explicit_hay_axis_cells(&mut out);
            assert_eq!(out.placed, placed);
            assert_eq!(
                out.cells.iter().map(|c| c.pos)
                    .collect::<Vec<_>>(),
                positions,
                "placed {placed}: order/positions moved");
            assert_eq!(out.count("hay_block"), hay,
                       "placed {placed}");
            for cell in &out.cells[..hay] {
                check_cell(cell, "prefixed-exhaustive");
            }
            assert_eq!(out.cells[hay].name,
                       "minecraft:melon");
            assert_eq!(out.cells[hay].properties,
                       vec![("axis", "x")]);
            assert_eq!(out.cells[hay + 1].name,
                       "minecraft:snow_layer");
            assert_eq!(out.cells[hay + 1].properties,
                       vec![("layers", "8")]);
            assert_eq!(out.cells[hay + 2].name,
                       "minecraft:stone");
            assert!(out.cells[hay + 2].properties.is_empty());
            // Idempotent: re-stamping the canonical
            // outcome changes nothing.
            let once = out.clone();
            explicit_hay_axis_cells(&mut out);
            assert_eq!(out, once, "placed {placed}");
        }
    }

    #[test]
    fn hay_axis_prefixed_shapes_interleaved_neighbours_idempotent() {
        // Prefixed-only complement to the exhaustive
        // cross above: property shapes it does not
        // carry (duplicate `pillar_axis`, correct
        // axis beside a wrong pillar axis, triple /
        // stray-laden lists, miscased or empty keys)
        // on `minecraft:hay_block`, with non-hay
        // neighbours interleaved before, between and
        // after every bale -- not only appended at
        // the tail. Every bale must leave exactly
        // `hay_block[axis=y]`; every neighbour
        // (prefixed non-hay, foreign/doubled hay
        // namespace, plural lookalike, bare melon)
        // must pass through byte-identical, and
        // re-stamping twice more must change nothing
        // at all (idempotent, neighbours included).
        let shapes: &[&[(&str, &str)]] = &[
            &[("pillar_axis", "x"),
              ("pillar_axis", "z")],
            &[("pillar_axis", "z"),
              ("pillar_axis", "x")],
            &[("axis", "y"), ("pillar_axis", "x")],
            &[("pillar_axis", "y"), ("axis", "z")],
            &[("axis", "x"), ("axis", "z"),
              ("axis", "y")],
            &[("axis", "z"), ("pillar_axis", "x"),
              ("layers", "8"), ("height", "7")],
            &[("Axis", "x")],
            &[("", "y"), ("axis", "x")],
            &[("foo", "bar"), ("foo", "baz"),
              ("axis", "z")],
            &[("covered_bit", "1"),
              ("pillar_axis", "z")],
        ];
        let neighbours: &[(&str, &[(&str, &str)])] = &[
            ("minecraft:melon", &[("axis", "x")]),
            ("foo:hay_block", &[("axis", "x")]),
            ("minecraft:minecraft:hay_block",
             &[("axis", "z")]),
            ("minecraft:snow_layer",
             &[("layers", "8")]),
            ("melon", &[("pillar_axis", "z")]),
            ("minecraft:hay_blocks",
             &[("axis", "x")]),
            ("hay_blocks", &[]),
        ];
        for placed in [true, false] {
            let mut cells = Vec::new();
            let mut is_hay = Vec::new();
            let mut push = |cells: &mut Vec<_>,
                            is_hay: &mut Vec<bool>,
                            name, properties, hay| {
                let i = cells.len() as i32;
                cells.push(HorizonPlacedCell {
                    pos: (i, 64, -i),
                    name,
                    properties,
                });
                is_hay.push(hay);
            };
            for (k, shape) in shapes.iter().enumerate() {
                let (nname, nprops) =
                    neighbours[k % neighbours.len()];
                push(&mut cells, &mut is_hay,
                     nname, nprops.to_vec(), false);
                push(&mut cells, &mut is_hay,
                     "minecraft:hay_block",
                     shape.to_vec(), true);
            }
            let (nname, nprops) = neighbours[0];
            push(&mut cells, &mut is_hay,
                 nname, nprops.to_vec(), false);
            let before: Vec<_> = cells.iter()
                .map(|c| (c.pos, c.name,
                          c.properties.clone()))
                .collect();
            let mut out = HorizonFeatureOutcome {
                placed, cells,
            };
            explicit_hay_axis_cells(&mut out);
            assert_eq!(out.placed, placed);
            assert_eq!(out.count("hay_block"),
                       shapes.len(), "placed {placed}");
            for ((cell, hay), want) in out.cells.iter()
                .zip(&is_hay).zip(&before)
            {
                assert_eq!(cell.pos, want.0,
                           "placed {placed}: moved");
                if *hay {
                    check_cell(cell,
                               "prefixed-interleaved");
                } else {
                    assert_eq!(cell.name, want.1,
                               "placed {placed}:                                 neighbour renamed");
                    assert_eq!(cell.properties, want.2,
                               "placed {placed}:                                 neighbour re-stamped");
                }
            }
            // Idempotent: second and third passes
            // are exact no-ops, neighbours included.
            let once = out.clone();
            explicit_hay_axis_cells(&mut out);
            assert_eq!(out, once, "placed {placed}");
            explicit_hay_axis_cells(&mut out);
            assert_eq!(out, once, "placed {placed}");
        }
    }

    #[test]
    fn hay_axis_uppercase_whitespace_name_not_restamped() {
        // Name matching is exact at every hay
        // boundary: an uppercase or whitespace-
        // padded spelling is not a pile bale, so
        // the emitted-cell re-stamp must not
        // accidentally claim it (properties pass
        // through untouched), the Bedrock stamp
        // gate must refuse it (`None`, fail
        // closed -- never a default `pillar_axis`),
        // and the short-name JSON entry must error
        // before any RNG draw. A trim/case-fold
        // loosening in any one arm would desync
        // it from the others: a cell re-stamped
        // `axis=y` here that the stamp gate then
        // refuses, or JSON for a name that can
        // never decode. Exact spellings in the
        // same outcome still re-stamp, so the
        // rejection is exactness, not a dead arm.
        let bad = [
            "HAY_BLOCK", "Hay_Block", "hay_Block",
            "MINECRAFT:hay_block",
            "Minecraft:hay_block",
            "minecraft:HAY_BLOCK",
            " hay_block", "hay_block ",
            "\thay_block", "hay_block\n",
            "minecraft: hay_block",
            "minecraft:hay_block ",
            " minecraft:hay_block",
        ];
        let cell = |pos, name, properties| {
            HorizonPlacedCell { pos, name, properties }
        };
        let mut cells = vec![
            cell((0, 64, 0), "hay_block",
                 vec![("axis", "x")]),
            cell((1, 64, 0), "minecraft:hay_block",
                 vec![("axis", "z")]),
        ];
        for (i, name) in bad.iter().enumerate() {
            cells.push(cell(
                (2 + i as i32, 64, 0), *name,
                vec![("axis", "x"),
                     ("pillar_axis", "z")]));
            assert_eq!(
                bedrock_pile_cell(
                    name, &[("axis", "x")]),
                None, "{name:?} stamp gate");
            // JSON entry takes the short name only,
            // so only bare spellings are its arm.
            if !name.contains(':') {
                assert!(
                    block_pile_feature_json(name)
                        .is_err(),
                    "{name:?} JSON entry");
            }
        }
        let mut out = HorizonFeatureOutcome {
            placed: true, cells,
        };
        explicit_hay_axis_cells(&mut out);
        assert!(out.placed);
        for cell in &out.cells[..2] {
            assert_eq!(cell.properties,
                       vec![("axis", "y")],
                       "exact {:?} must re-stamp",
                       cell.name);
        }
        for (cell, name) in
            out.cells[2..].iter().zip(bad)
        {
            assert_eq!(cell.name, name);
            assert_eq!(
                cell.properties,
                vec![("axis", "x"),
                     ("pillar_axis", "z")],
                "{name:?} must not be re-stamped");
        }
    }

    #[test]
    fn hay_axis_canonical_single_owner_source_pin() {
        // Canonical-form single-owner pin: the
        // behavioural arms above prove emitted
        // cells leave as exactly
        // `hay_block[axis=y]`, but nothing pinned
        // WHERE that canonical form is spelled.
        // A second re-stamp in a preset, a preset
        // spelling `axis=x` into the JSON, or a
        // duplicate assignment beside the helper
        // could drift from the one canonical
        // owner while today's outputs still pass.
        // So: the helper slice holds the only
        // name/property assignments, the JSON
        // slice the only configured
        // `properties:{axis:y}` spelling, and
        // the generic body is the sole
        // production caller (presets inherit
        // canonical cells, never re-stamp).
        // Needles concat!-split so this test's
        // own source cannot satisfy a count.
        let own = include_str!("block_pile.rs");
        let n = |s: &str, needle: &str| {
            s.matches(needle).count()
        };
        let slice = |start: &str, end: &str| {
            let a = own.find(start).unwrap();
            let b = own[a..].find(end).unwrap() + a;
            &own[a..b]
        };
        let helper = slice(
            concat!("fn explicit_hay_", "axis_cells("),
            concat!("fn horizon_block_pile_", "cells_in("),
        );
        assert_eq!(n(helper, concat!(
            "cell.name = ", "\"hay_block\";")), 1);
        assert_eq!(n(helper, concat!(
            "cell.properties = vec![(",
            "\"axis\", \"y\")];")), 1);
        for bad in ["x", "z"] {
            assert_eq!(n(helper, &format!(
                "vec![(\"axis\", \"{bad}\")]")), 0,
                "helper spells axis={bad}");
        }
        let json_fn = slice(
            concat!("pub(crate) fn block_pile_",
                    "feature_json("),
            concat!("fn pile_name_", "shape("),
        );
        assert_eq!(n(json_fn, concat!(
            "\"properties\":{\"axis\":",
            "\"y\"}")), 1);
        for bad in ["x", "z"] {
            assert_eq!(n(json_fn, &format!(
                "\"properties\":{{\"axis\":\"{bad}\"}}")), 0,
                "JSON spells axis={bad}");
        }
        // Sole production caller: tests restamp
        // `&mut out`, production only the
        // generic body's `&mut outcome`, once.
        assert_eq!(n(own, concat!(
            "explicit_hay_axis_cells(&mut ",
            "outcome);")), 1);
        // Rendered canonical form, both exact
        // spellings in, one spelling out.
        let mut out = HorizonFeatureOutcome {
            placed: true,
            cells: vec![
                HorizonPlacedCell {
                    pos: (0, 64, 0),
                    name: "hay_block",
                    properties: vec![("axis", "x")],
                },
                HorizonPlacedCell {
                    pos: (1, 64, 0),
                    name: "minecraft:hay_block",
                    properties: vec![
                        ("pillar_axis", "z")],
                },
            ],
        };
        explicit_hay_axis_cells(&mut out);
        for cell in &out.cells {
            assert_eq!(cell.properties.len(), 1);
            assert_eq!(
                format!("{}[{}={}]", cell.name,
                        cell.properties[0].0,
                        cell.properties[0].1),
                "hay_block[axis=y]");
            check_cell(cell, "canonical-owner");
        }
    }
}

#[cfg(all(test, feature = "g1-tests"))]
mod hay_origin_tests {
    use super::{
        horizon_hay_pile_cells, HorizonFeatureOutcome,
        LegacyRandom, MIN_Y, RandomSource,
    };

    type RelCell = (
        (i32, i32, i32),
        &'static str,
        Vec<(&'static str, &'static str)>,
    );

    fn relative(
        out: &HorizonFeatureOutcome,
        origin: (i32, i32, i32),
    ) -> Vec<RelCell> {
        out.cells
            .iter()
            .map(|cell| {
                (
                    (
                        cell.pos.0 - origin.0,
                        cell.pos.1 - origin.1,
                        cell.pos.2 - origin.2,
                    ),
                    cell.name,
                    cell.properties.clone(),
                )
            })
            .collect()
    }

    /// Hay pile on flat grass whose top is the cell
    /// directly below `origin`, plus the next stream
    /// draw after the attempt.
    fn run(
        origin: (i32, i32, i32),
        seed: i64,
    ) -> (HorizonFeatureOutcome, i64) {
        let mut rng = LegacyRandom::new(seed);
        let out = horizon_hay_pile_cells(
            origin,
            &mut rng,
            |_, y, _| {
                if y < origin.1 {
                    Some("grass_block")
                } else {
                    None
                }
            },
        )
        .unwrap();
        let next = rng.next_long();
        (out, next)
    }

    #[test]
    fn hay_origin_is_pure_translation() {
        // The preset takes its origin verbatim: no
        // chunk-corner snapping, no surface re-seating
        // and no origin-dependent gate. Same seed +
        // same relative terrain at any origin (chunk
        // corner, negative chunk, far origin, lowest
        // legal layer) must give the identical
        // origin-relative cells in the identical
        // order, on the identical RNG stream. Prior
        // pins checked axis/layers per origin, never
        // relative equality across origins, so a
        // snap/re-seat regression would have passed.
        let origins = [
            (3, 65, -5),
            (15, 64, 15),
            (-16, 70, -33),
            (1000, MIN_Y + 5, -1000),
            (-1000, 200, 1000),
        ];
        let (mut lower, mut upper, mut off_origin) =
            (0usize, 0usize, 0usize);
        for i in 0..128i64 {
            let seed = i.wrapping_mul(2_654_435_761);
            let (base, base_next) = run((0, 64, 0), seed);
            assert!(base.placed, "seed {seed}");
            let want = relative(&base, (0, 64, 0));
            for cell in &want {
                assert!(cell.0.0.abs() <= 3
                    && cell.0.2.abs() <= 3
                    && (0..=1).contains(&cell.0.1),
                    "seed {seed}: {cell:?}");
                assert_eq!(cell.1, "hay_block",
                           "seed {seed}: {cell:?}");
                assert_eq!(cell.2, vec![("axis", "y")],
                           "seed {seed}: {cell:?}");
                if cell.0.1 == 0 {
                    lower += 1;
                } else {
                    upper += 1;
                }
                if cell.0.0 != 0 || cell.0.2 != 0 {
                    off_origin += 1;
                }
            }
            for origin in origins {
                let (out, next) = run(origin, seed);
                assert!(out.placed,
                        "origin {origin:?} seed {seed}");
                assert_eq!(
                    relative(&out, origin), want,
                    "origin {origin:?} seed {seed} \
                     not a pure translation"
                );
                assert_eq!(next, base_next,
                           "origin {origin:?} seed \
                            {seed} stream");
            }
            // Ceiling origin: translation still holds
            // for the lower layer; only the upper
            // layer is clipped, stream untouched.
            let ceiling = (7, MIN_Y + 383, -7);
            let (out, next) = run(ceiling, seed);
            assert!(out.placed, "ceiling seed {seed}");
            let lower_want: Vec<_> = want
                .iter()
                .filter(|cell| cell.0.1 == 0)
                .cloned()
                .collect();
            assert_eq!(
                relative(&out, ceiling), lower_want,
                "ceiling seed {seed}"
            );
            assert_eq!(next, base_next,
                       "ceiling seed {seed} stream");
        }
        // Non-vacuous: both layers and off-origin
        // cells were actually compared.
        assert!(lower > 0 && upper > 0 && off_origin > 0,
                "lower {lower} upper {upper} \
                 off-origin {off_origin}");
    }

    #[test]
    fn hay_origin_is_lower_air_layer_not_ground() {
        // Origin is the first air cell above the
        // supporting ground (module header), not the
        // ground cell and not one above the surface.
        // On ground topped at y=63: origin 64 stamps
        // layers 64/65; origin 65 (air below the
        // lower layer) stamps nothing and is NOT
        // re-seated down to the surface; origin 63
        // (lower layer occupied by ground) stamps
        // only the y=64 layer standing on that
        // ground. All three arms consume the
        // identical stream: Horizon's per-cell draws
        // depend on relative distance only, so an
        // off-by-one retry/re-seat would shift it.
        let ground = |_: i32, y: i32, _: i32| {
            if y <= 63 { Some("grass_block") } else { None }
        };
        let (mut lower, mut upper, mut in_ground) =
            (0usize, 0usize, 0usize);
        for i in 0..128i64 {
            let seed = i.wrapping_mul(2_654_435_761);
            let mut rng = LegacyRandom::new(seed);
            let base = horizon_hay_pile_cells(
                (0, 64, 0), &mut rng, ground,
            )
            .unwrap();
            assert!(base.placed, "seed {seed}");
            let base_next = rng.next_long();
            for cell in &base.cells {
                assert!((64..=65).contains(&cell.pos.1),
                        "seed {seed}: {cell:?}");
                if cell.pos.1 == 64 {
                    lower += 1;
                } else {
                    upper += 1;
                }
            }
            let mut rng = LegacyRandom::new(seed);
            let floating = horizon_hay_pile_cells(
                (0, 65, 0), &mut rng, ground,
            )
            .unwrap();
            assert!(floating.placed, "seed {seed}");
            assert!(floating.cells.is_empty(),
                    "seed {seed}: origin above surface \
                     stamped {:?}", floating.cells);
            assert_eq!(rng.next_long(), base_next,
                       "seed {seed} floating stream");
            let mut rng = LegacyRandom::new(seed);
            let buried = horizon_hay_pile_cells(
                (0, 63, 0), &mut rng, ground,
            )
            .unwrap();
            assert!(buried.placed, "seed {seed}");
            for cell in &buried.cells {
                assert_eq!(cell.pos.1, 64,
                           "seed {seed}: {cell:?}");
                assert_eq!(cell.name, "hay_block",
                           "seed {seed}: {cell:?}");
                in_ground += 1;
            }
            assert_eq!(rng.next_long(), base_next,
                       "seed {seed} buried stream");
        }
        assert!(lower > 0 && upper > 0 && in_ground > 0,
                "lower {lower} upper {upper} \
                 in-ground {in_ground}");
    }
}

/// Vanilla `pile_snow`: snow pile, village-only
/// in vanilla (structure placement; there is no
/// vanilla biome-decoration gate for it). This
/// preset is UNGATED — it checks neither village
/// membership nor biome; the former `SNOW_BIOMES`
/// decoration route and its invented rarity are
/// deleted (module header), and [`SnowPileGate`] /
/// [`horizon_snow_pile_cells_gated`] below make
/// the gate an explicit caller parameter, with
/// structures' village route the only production
/// caller.
/// Vanilla state is Java `minecraft:snow[layers=1]`,
/// which the features.rs palette does not carry; the
/// preset asks for palette `snow_layer` instead, whose
/// default state is `layers=1`. Cells are named
/// `snow_layer` with `layers=1`, origin layer only
/// (placed snow is non-sturdy, so no second layer —
/// same as vanilla). Stamp as Bedrock
/// `minecraft:snow_layer` with `height=0`, NOT
/// `layers=1`: see `bedrock_pile_cell`. Production
/// reaches this preset only via the live48
/// gated entry (single snow gate; module
/// header) from structures' village route: no
/// rarity/in_square draw — vanilla reaches
/// `pile_snow` only from village structure
/// placement, and the former `SNOW_BIOMES`
/// decoration route is deleted.
pub(crate) fn horizon_snow_pile_cells(
    origin: (i32, i32, i32),
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<HorizonFeatureOutcome, String> {
    // Build-ceiling clip as in the melon preset:
    // a `height + 1` origin above `max_y` stamps
    // nothing a chunk can hold.
    horizon_block_pile_cells("snow_layer", origin, rng, block)
        .map(pile_cells_within_build_height)
}

#[cfg(all(test, feature = "g1-tests"))]
mod block_pile_build_ceiling_tests {
    use super::{
        horizon_block_pile_cells, horizon_hay_pile_cells,
        horizon_melon_pile_cells, horizon_snow_pile_cells,
        LegacyRandom, MIN_Y, RandomSource,
    };

    #[test]
    fn presets_drop_cells_above_build_ceiling() {
        // Regression: Horizon refuses only
        // `origin.y < min_y + 5` and the adapter
        // records writes unclipped, so presets
        // returned cells above max_y (upper layer
        // of a max_y origin; whole pile above it)
        // for the caller to stamp into no chunk.
        let max_y = MIN_Y + 383;
        // Origin at the ceiling on a top at
        // max_y - 1: lower layer survives at
        // max_y, upper layer (max_y + 1) is gone.
        // The generic body now clips at the
        // ceiling itself, so it is no longer an
        // unclipped oracle: the preset must equal
        // the clipped generic exactly (cells and
        // placed), and the stream must match it
        // (clip is post-run, no draw added/skipped).
        for state in ["melon", "hay_block"] {
            let reader = |_: i32, y: i32, _: i32| {
                if y < max_y { Some("stone") } else { None }
            };
            // A seed whose pile really has both
            // layers, so the clip is what removes
            // the upper one (not the draw). Prove
            // two layers one block lower, where
            // both fit under the ceiling: origin
            // max_y - 1 on a top at max_y - 2 puts
            // layers at max_y - 1 and max_y. The
            // same seed at the ceiling draws the
            // same pile shifted up one.
            let lower_reader = |_: i32, y: i32, _: i32| {
                if y < max_y - 1 { Some("stone") } else { None }
            };
            let seed = (0..256i64).find(|seed| {
                let generic = horizon_block_pile_cells(
                    state, (0, max_y - 1, 0),
                    &mut LegacyRandom::new(*seed),
                    lower_reader)
                    .unwrap();
                generic.cells.iter()
                    .any(|c| c.pos.1 == max_y - 1)
                    && generic.cells.iter()
                        .any(|c| c.pos.1 == max_y)
            }).expect("a two-layer pile seed");
            let mut rng = LegacyRandom::new(seed);
            let out = match state {
                "melon" => horizon_melon_pile_cells(
                    (0, max_y, 0), &mut rng, reader),
                _ => horizon_hay_pile_cells(
                    (0, max_y, 0), &mut rng, reader),
            }
            .unwrap();
            assert!(!out.cells.is_empty(), "{state}");
            assert!(out.cells.iter()
                .all(|c| c.pos.1 == max_y),
                "{state} above ceiling: {:?}", out.cells);
            let mut generic_rng = LegacyRandom::new(seed);
            let generic = horizon_block_pile_cells(
                state, (0, max_y, 0), &mut generic_rng,
                reader).unwrap();
            // Generic is ceiling-clipped too: no
            // max_y + 1 cell survives it either,
            // and the preset is exactly that
            // clipped outcome, not a second clip
            // with different cells or verdict.
            assert!(generic.cells.iter()
                .all(|c| c.pos.1 == max_y),
                "{state} generic above ceiling: {:?}",
                generic.cells);
            assert_eq!(out.cells, generic.cells,
                       "{state} preset != clipped generic");
            assert_eq!(out.placed, generic.placed,
                       "{state} preset verdict != generic");
            assert_eq!(rng.next_long(),
                       generic_rng.next_long(),
                       "{state} clip perturbed the stream");
        }
        // Origin above the ceiling (melon y draw /
        // hay/snow height + 1 on a top column):
        // nothing stampable survives, any preset.
        let reader = |_: i32, y: i32, _: i32| {
            if y <= max_y { Some("stone") } else { None }
        };
        for out in [
            horizon_melon_pile_cells(
                (0, max_y + 1, 0),
                &mut LegacyRandom::new(42), reader),
            horizon_hay_pile_cells(
                (0, max_y + 1, 0),
                &mut LegacyRandom::new(42), reader),
            horizon_snow_pile_cells(
                (0, max_y + 1, 0),
                &mut LegacyRandom::new(42), reader),
        ] {
            assert!(out.unwrap().cells.is_empty(),
                    "pile above ceiling survived");
        }
        // Snow at the ceiling still places its
        // single layer (clip is not a gate).
        let out = horizon_snow_pile_cells(
            (0, max_y, 0), &mut LegacyRandom::new(42),
            |_: i32, y: i32, _: i32| {
                if y < max_y { Some("stone") } else { None }
            }).unwrap();
        assert!(!out.cells.is_empty());
        assert!(out.cells.iter().all(|c| c.pos.1 == max_y));
    }
}

/// Which placement gate authorised a snow pile,
/// as an explicit caller parameter (module
/// header): vanilla `pile_snow` is village-only
/// and the structures village route is the
/// single output owner; the former worldgen
/// `SNOW_BIOMES` decoration route is deleted.
/// The verdict bool is
/// decided by the caller — this module owns
/// neither village bounds nor the `SNOW_BIOMES`
/// table (not duplicated here) — but the caller
/// must name which gate produced it, so the
/// deviation can never pass as vanilla
/// placement. There is deliberately NO
/// `Default` impl (the implicit gate is
/// deleted): every caller names `Village` or
/// `SnowBiomesDeviation` explicitly, so neither
/// vanilla placement nor the deviation can be
/// selected by omission. Gate choice changes
/// placement only, never the pile body: an
/// accepted pile is the ungated preset's cells
/// on the same stream either way (pinned by
/// test).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SnowPileGate {
    /// Vanilla gate: the origin is inside a
    /// village structure placement that calls
    /// for `pile_snow`.
    Village { in_village: bool },
    /// Documented deviation (no production
    /// caller; the worldgen decoration route that
    /// named it is deleted): the origin column's
    /// biome is in a `SNOW_BIOMES` table. Naming
    /// this variant is naming the deviation —
    /// a snowy biome is not a village, and
    /// piles placed this way are not vanilla
    /// placement however vanilla their cells are.
    SnowBiomesDeviation {
        column_in_snow_biomes: bool,
    },
}

impl SnowPileGate {
    /// The caller-decided verdict: may the pile
    /// run at all?
    pub(crate) fn allows(&self) -> bool {
        match *self {
            Self::Village { in_village } => in_village,
            Self::SnowBiomesDeviation {
                column_in_snow_biomes,
            } => column_in_snow_biomes,
        }
    }

    /// True only for the vanilla (village) gate;
    /// false for the `SNOW_BIOMES` deviation,
    /// whatever its verdict.
    pub(crate) fn is_vanilla_gate(&self) -> bool {
        matches!(self, Self::Village { .. })
    }
}

/// Snow pile at a caller-chosen `origin` behind
/// an explicit [`SnowPileGate`]. Return
/// semantics are exactly three-way — do not
/// collapse them:
/// - `Ok(None)`: the explicitly named gate
///   rejected the attempt. Returned before any
///   RNG draw and without reading `block`,
///   whatever the origin; `None` means only "gate said no",
///   never "placement failed".
/// - `Ok(Some(outcome))` with `outcome.cells`
///   empty: the gate accepted and the attempt
///   ran (or was height-refused/clipped), but
///   nothing stampable resulted — no support,
///   both layers occupied, `origin.y` under
///   Horizon's refusal floor, or above the
///   build ceiling. This is an attempted pile,
///   not a rejection: the stream is exactly the
///   ungated preset's, and a caller must not
///   retry or re-gate it as if it were `None`.
/// - `Ok(Some(outcome))` with non-empty
///   `outcome.cells`: the gate accepted and
///   these are the cells to stamp, exactly the
///   ungated preset's on the same stream.
/// `outcome.placed` alone does not discriminate
/// the two `Some` arms (it is Horizon's verdict,
/// unchanged); discriminate on the `Option`
/// first, then on `cells.is_empty()`. An
/// accepted gate propagates a preset error as
/// `Err` instead of swallowing it into `None`.
/// Draw order, pinned: the gate verdict is
/// read FIRST (rejected: zero draws, zero
/// `block` reads); an accepted gate then runs
/// the ungated preset and nothing else — no
/// rarity or in_square draw happens here, so
/// the accepted stream is exactly the preset's
/// (never a rarity float ahead of it). The
/// gated-off decoration caller drew rarity,
/// then in_square, then read its column
/// verdict upstream; vanilla village placement
/// has neither draw.
///
/// Production-called (module header): this
/// live48 gated entry is the single snow gate.
/// Structures village placement passes
/// `Village` explicitly (the single live
/// output owner); `SnowBiomesDeviation` has no
/// production caller and must never be
/// presented as vanilla placement.
pub(crate) fn horizon_snow_pile_cells_gated(
    origin: (i32, i32, i32),
    gate: SnowPileGate,
    rng: &mut LegacyRandom,
    block: impl Fn(i32, i32, i32) -> Option<&'static str>,
) -> Result<Option<HorizonFeatureOutcome>, String> {
    if !gate.allows() {
        // Arm 1: gate rejected. Decided before
        // the preset runs, whatever the terrain
        // would have yielded -- including terrain
        // that yields no cells, where a rejected
        // attempt must still not look like an
        // attempted-but-empty one.
        return Ok(None);
    }
    // Arms 2/3: gate accepted, so the preset's
    // outcome is wrapped in `Some` verbatim --
    // empty cells included. Never filter or
    // flatten an empty outcome into `None`:
    // `Some(empty)` (attempted, nothing to
    // stamp) and `None` (never attempted) are
    // distinct arms, and a preset error stays
    // `Err`, distinct from both.
    match horizon_snow_pile_cells(origin, rng, block) {
        Ok(outcome) => Ok(Some(outcome)),
        Err(e) => Err(e),
    }
}

#[cfg(all(test, feature = "g1-tests"))]
mod snow_pile_gate_error_tests {
    use super::{
        bedrock_pile_cell, horizon_snow_pile_cells,
        horizon_snow_pile_cells_gated, LegacyRandom,
        RandomSource, SnowPileGate, MIN_Y,
    };
    use std::cell::Cell;

    #[test]
    fn snow_gate_explicit_only_no_default_draw_order_pin() {
        // Explicit-caller pin: the implicit gate
        // is deleted, so no caller can select
        // vanilla placement -- or the
        // SnowBiomesDeviation -- by omission.
        // Behaviour cannot see a `Default` nobody
        // calls, hence the source pin (needles
        // concat!-split so this test does not
        // self-match): no Default impl and no
        // `::default()` gate construction anywhere
        // in this file.
        let src = include_str!("block_pile.rs");
        assert_eq!(src.matches(concat!(
            "impl Default for ", "SnowPileGate"))
            .count(), 0);
        assert_eq!(src.matches(concat!(
            "SnowPileGate::", "default()"))
            .count(), 0);
        // Fail-closed by omission, every spelling:
        // a derived Default, a `default`-attribute
        // variant, or a typed Default::default()
        // gate would restore selection by omission
        // with no manual impl above, so pin those
        // too -- the only rejecting gates are the
        // explicit false verdicts exercised below
        // (both routes: Ok(None), zero reads,
        // zero draws), never an implicit default.
        assert_eq!(src.matches(concat!(
            "#[", "default]")).count(), 0);
        assert_eq!(src.matches(concat!(
            "<SnowPileGate as ", "Default>"))
            .count(), 0);
        assert_eq!(src.matches(concat!(
            "unwrap_or_", "default()")).count(), 0);
        let enum_at = src.find(concat!(
            "pub(crate) enum ", "SnowPileGate {"))
            .expect("snow gate enum");
        let attrs = &src[enum_at.saturating_sub(120)
            ..enum_at];
        assert!(!attrs.contains(concat!(
            "Def", "ault")),
            "derived Default on SnowPileGate: {attrs}");
        // Draw-order pin on the gated entry's
        // production slice: verdict (`allows()`)
        // is read before the single preset call,
        // and no rarity / in_square / placement
        // draw is stacked inside it -- an accepted
        // pile's stream is the preset's alone, a
        // rejected one draws nothing (behaviour
        // below; snow has no upstream rarity /
        // in_square route -- the village caller
        // decides, module header).
        let start = src.find(concat!(
            "\npub(crate) fn horizon_snow_pile_",
            "cells_gated("))
            .expect("gated entry");
        let rest = &src[start..];
        let stop = rest.find(concat!(
            "\n#[cfg(all(test, feature = \"g1-tests\"))]",
            "\nmod snow_pile_gate_error_tests"))
            .expect("gated entry end");
        let body = &rest[..stop];
        let verdict = body.find("gate.allows()")
            .expect("verdict read");
        let preset = body.find(concat!(
            "horizon_snow_pile_", "cells(origin"))
            .expect("preset call");
        assert!(verdict < preset,
                "verdict must precede preset draws");
        assert_eq!(body.matches(concat!(
            "horizon_snow_pile_", "cells(origin"))
            .count(), 1);
        for needle in [
            concat!("placement_", "rarity"),
            concat!("In", "Square"),
            concat!("horizon_placement_", "positions"),
            concat!("next_", "float"),
        ] {
            assert_eq!(body.matches(needle).count(), 0,
                       "{needle} draw inside gated entry");
        }
        // Behaviour: explicitly named rejecting
        // gates (village and deviation alike)
        // draw/read nothing; the explicitly named
        // accepted deviation runs exactly the
        // ungated preset stream -- no rarity
        // float consumed ahead of it.
        let flat = |_: i32, y: i32, _: i32| {
            if y < 64 { Some("stone") } else { None }
        };
        for gate in [
            SnowPileGate::Village {
                in_village: false },
            SnowPileGate::SnowBiomesDeviation {
                column_in_snow_biomes: false },
        ] {
            let reads = Cell::new(0usize);
            let mut rng = LegacyRandom::new(42);
            let out = horizon_snow_pile_cells_gated(
                (0, 64, 0), gate, &mut rng,
                |x, y, z| {
                    reads.set(reads.get() + 1);
                    flat(x, y, z)
                },
            ).unwrap();
            assert_eq!(out, None, "{gate:?}");
            assert_eq!(reads.get(), 0, "{gate:?}");
            assert_eq!(rng.next_long(),
                       LegacyRandom::new(42).next_long(),
                       "{gate:?} drew on rejection");
        }
        let mut expect_rng = LegacyRandom::new(42);
        let expect = horizon_snow_pile_cells(
            (0, 64, 0), &mut expect_rng, flat)
            .unwrap();
        let mut rng = LegacyRandom::new(42);
        let out = horizon_snow_pile_cells_gated(
            (0, 64, 0),
            SnowPileGate::SnowBiomesDeviation {
                column_in_snow_biomes: true },
            &mut rng, flat,
        ).unwrap();
        assert_eq!(out, Some(expect));
        // Dual-route identical stamps: the same
        // accepted pile via Village must stamp
        // through bedrock_pile_cell exactly as via
        // SnowBiomesDeviation -- same positions,
        // same minecraft:snow_layer states, same
        // residual stream. Gate provenance changes
        // placement only, never the stamp; only
        // the village route is vanilla (pinned
        // above), however identical the cells.
        let mut village_rng = LegacyRandom::new(42);
        let village = horizon_snow_pile_cells_gated(
            (0, 64, 0),
            SnowPileGate::Village { in_village: true },
            &mut village_rng, flat,
        ).unwrap();
        assert_eq!(village, out,
                   "village vs deviation body drift");
        let deviation_next = rng.next_long();
        assert_eq!(deviation_next,
                   expect_rng.next_long(),
                   "accepted deviation stream drift");
        assert_eq!(village_rng.next_long(),
                   deviation_next,
                   "village vs deviation stream drift");
        let mut stamped_by_route = Vec::new();
        for outcome in [&out, &village] {
            let cells = &outcome.as_ref()
                .expect("accepted gate").cells;
            assert!(!cells.is_empty(),
                    "stamp fixture placed nothing");
            stamped_by_route.push(cells.iter()
                .map(|cell| (cell.pos,
                    bedrock_pile_cell(
                        cell.name, &cell.properties)
                        .expect("snow stamp")))
                .collect::<Vec<_>>());
        }
        assert_eq!(stamped_by_route[0],
                   stamped_by_route[1],
                   "village vs deviation stamp drift");
        assert!(stamped_by_route[0].iter().all(
            |(_, stamp)| stamp == &(
                "minecraft:snow_layer",
                vec![("covered_bit".into(),
                      "0".into()),
                     ("height".into(),
                      "0".into())])),
            "snow stamp states drift: {:?}",
            stamped_by_route[0]);
    }

    #[test]
    fn rejected_gate_masks_edge_origin_accepted_propagates()
    {
        // Gate verdict is decided before the preset
        // validates the origin: a rejected gate at
        // an i32-edge origin (which the ungated
        // preset errors on, before any draw) is
        // still Ok(None) with no reads/draws, while
        // an accepted gate propagates that error
        // instead of swallowing it into Ok(None) --
        // None must mean "gate said no", never
        // "placement failed".
        for (gate, accepted) in [
            (SnowPileGate::Village {
                in_village: false }, false),
            (SnowPileGate::SnowBiomesDeviation {
                column_in_snow_biomes: false }, false),
            (SnowPileGate::Village {
                in_village: true }, true),
            (SnowPileGate::SnowBiomesDeviation {
                column_in_snow_biomes: true }, true),
        ] {
            let reads = Cell::new(0usize);
            let mut rng = LegacyRandom::new(42);
            let out = horizon_snow_pile_cells_gated(
                (i32::MAX, 64, 0), gate, &mut rng,
                |_, _, _| {
                    reads.set(reads.get() + 1);
                    None
                },
            );
            if accepted {
                assert!(out.is_err(),
                        "{gate:?} swallowed preset error");
            } else {
                assert_eq!(out.unwrap(), None,
                           "{gate:?} rejected gate errored");
            }
            assert_eq!(reads.get(), 0, "{gate:?} read block");
            assert_eq!(
                rng.next_long(),
                LegacyRandom::new(42).next_long(),
                "{gate:?} consumed RNG",
            );
        }
    }

    #[test]
    fn accepted_gate_refused_pile_is_some_empty_not_none()
    {
        // None must mean only "gate said no": an
        // accepted gate whose pile places nothing
        // (no support / both pile layers occupied)
        // is Some(empty outcome), exactly the ungated
        // preset on the same stream. Collapsing an
        // empty attempt into None would make the
        // caller unable to tell a gated-out column
        // from an attempted one. The accepted-arm
        // equality pin elsewhere covers only a
        // successful pile, so this arm was open.
        for gate in [
            SnowPileGate::Village { in_village: true },
            SnowPileGate::SnowBiomesDeviation {
                column_in_snow_biomes: true },
        ] {
            for (ctx, reader) in [
                ("no support",
                 (|_, _, _| None)
                     as fn(i32, i32, i32)
                         -> Option<&'static str>),
                // Occupied means BOTH visited layers
                // (origin 64 and origin + 1): stone
                // only through 64 leaves air at 65
                // standing on sturdy stone, and
                // Horizon's two-layer box correctly
                // places the snow there instead.
                ("occupied",
                 (|_, y, _| {
                     if y <= 65 {
                         Some("stone")
                     } else {
                         None
                     }
                 }) as fn(i32, i32, i32)
                     -> Option<&'static str>),
            ] {
                let mut expect_rng = LegacyRandom::new(42);
                let expect = horizon_snow_pile_cells(
                    (0, 64, 0), &mut expect_rng, reader,
                )
                .unwrap();
                assert!(expect.cells.is_empty(),
                        "{ctx}: fixture placed {expect:?}");
                let mut rng = LegacyRandom::new(42);
                let out = horizon_snow_pile_cells_gated(
                    (0, 64, 0), gate, &mut rng, reader,
                )
                .unwrap()
                .expect("accepted gate collapsed to None");
                assert_eq!(out, expect,
                           "{gate:?} {ctx}: body drift");
                assert_eq!(rng.next_long(),
                           expect_rng.next_long(),
                           "{gate:?} {ctx}: stream drift");
            }
        }
    }

    #[test]
    fn gated_snow_height_edges_some_vs_none() {
        // Height refusal/clip is not a gate verdict:
        // an accepted gate at `MIN_Y + 4` (Horizon's
        // strict `origin.y < min_y + 5` refusal) and
        // above the ceiling (`max_y + 1`, clip empties
        // the pile) is still Some(empty), exactly the
        // ungated preset, while the exact boundary
        // `MIN_Y + 5` and the ceiling itself place a
        // single snow layer. A rejected gate
        // at ALL FOUR heights stays None with
        // no reads/draws:
        // at the refused/clipped heights that
        // discriminates None from both Some(empty)
        // arms -- floor refusal placed=false vs
        // ceiling clip placed=true, so neither
        // `placed` value may be read as the gate
        // verdict -- and at the exact placeable
        // boundaries (MIN_Y + 5, ceiling) it
        // discriminates None from Some(placed,
        // cells), so a gate that only rejected
        // where the pile would empty anyway (or
        // placed at a boundary despite rejecting)
        // fails here. Prior pins covered these heights
        // only ungated (ceiling) or on melon/hay
        // (min_y refusal), never through the snow gate,
        // so collapsing a height-empty attempt into
        // None -- or gating the exact boundary -- was
        // open.
        let max_y = MIN_Y + 383;
        for gate in [
            SnowPileGate::Village { in_village: true },
            SnowPileGate::SnowBiomesDeviation {
                column_in_snow_biomes: true },
        ] {
            for origin_y in
                [MIN_Y + 4, MIN_Y + 5, max_y, max_y + 1]
            {
                let reader = move |_: i32, y: i32, _: i32| {
                    if y < origin_y {
                        Some("stone")
                    } else {
                        None
                    }
                };
                let mut expect_rng = LegacyRandom::new(42);
                let expect = horizon_snow_pile_cells(
                    (0, origin_y, 0), &mut expect_rng,
                    reader,
                )
                .unwrap();
                let mut rng = LegacyRandom::new(42);
                let out = horizon_snow_pile_cells_gated(
                    (0, origin_y, 0), gate, &mut rng,
                    reader,
                )
                .unwrap()
                .expect("accepted gate collapsed to None");
                assert_eq!(out, expect,
                           "{gate:?} y={origin_y}: drift");
                if origin_y == MIN_Y + 4 {
                    assert!(!out.placed
                            && out.cells.is_empty(),
                            "{gate:?}: {out:?}");
                    // Refusal is before any draw, gated
                    // and ungated alike.
                    assert_eq!(rng.next_long(),
                        LegacyRandom::new(42).next_long(),
                        "{gate:?}: refusal drew RNG");
                    assert_eq!(expect_rng.next_long(),
                        LegacyRandom::new(42).next_long());
                } else {
                    if origin_y == max_y + 1 {
                        // Some(empty) yet placed: the
                        // clip emptied Horizon's pile,
                        // so `placed` alone must not
                        // be read as "cells to stamp"
                        // (contrast MIN_Y + 4 above:
                        // Some(empty), not placed).
                        assert!(out.placed
                                && out.cells.is_empty(),
                                "{gate:?}: {out:?}");
                    } else {
                        assert!(out.placed
                                && !out.cells.is_empty(),
                                "{gate:?} y={origin_y}: \
                                 {out:?}");
                        assert!(out.cells.iter().all(|c| {
                            c.pos.1 == origin_y
                                && c.name == "snow_layer"
                        }), "{gate:?} y={origin_y}: \
                             {out:?}");
                    }
                    assert_eq!(rng.next_long(),
                               expect_rng.next_long(),
                               "{gate:?} y={origin_y}: \
                                stream drift");
                }
            }
        }
        for gate in [
            SnowPileGate::Village { in_village: false },
            SnowPileGate::SnowBiomesDeviation {
                column_in_snow_biomes: false },
        ] {
            for origin_y in
                [MIN_Y + 4, MIN_Y + 5, max_y, max_y + 1]
            {
                // Placeable terrain, not a None
                // reader: stone below the origin is
                // the same support the accepted arm
                // above places on at the exact
                // boundaries MIN_Y + 5 and max_y
                // (asserted placed + cells there),
                // so a rejected gate that ran the
                // pile anyway would stamp cells and
                // draw pile RNG at those heights --
                // the None/zero-read/zero-RNG asserts
                // below are non-vacuous there, not
                // merely Some(empty) discrimination
                // on supportless terrain.
                let reads = Cell::new(0usize);
                let mut rng = LegacyRandom::new(42);
                let out = horizon_snow_pile_cells_gated(
                    (0, origin_y, 0), gate, &mut rng,
                    |_, y, _| {
                        reads.set(reads.get() + 1);
                        if y < origin_y {
                            Some("stone")
                        } else {
                            None
                        }
                    },
                )
                .unwrap();
                assert_eq!(out, None,
                           "{gate:?} y={origin_y}");
                assert_eq!(reads.get(), 0,
                           "{gate:?} read block");
                assert_eq!(rng.next_long(),
                    LegacyRandom::new(42).next_long(),
                    "{gate:?} consumed RNG");
            }
        }
    }

    #[test]
    fn village_snow_false_on_grass_support() {
        // Grass is placeable support, not the
        // reason for a false verdict: the
        // accepted village gate stamps snow on
        // it, while `in_village: false` over
        // the identical grass returns `None`
        // before any block read or RNG draw --
        // the gate verdict alone owns that
        // false. Separately, an accepted
        // village attempt at Horizon's refusal
        // floor over grass support is
        // `Some(empty)` with `placed=false`:
        // the height refusal, not the gate or
        // the grass, owns that false.
        let grass = |_: i32, y: i32, _: i32| {
            if y <= 63 {
                Some("grass_block")
            } else {
                None
            }
        };
        let mut rng = LegacyRandom::new(42);
        let out = horizon_snow_pile_cells_gated(
            (0, 64, 0),
            SnowPileGate::Village {
                in_village: true },
            &mut rng, grass,
        )
        .unwrap()
        .expect("accepted village gate: None");
        assert!(out.placed && !out.cells.is_empty(),
                "grass control placed nothing: {out:?}");
        assert!(out.cells.iter().all(|c| {
            c.pos.1 == 64 && c.name == "snow_layer"
        }), "grass control cells: {out:?}");
        let reads = Cell::new(0usize);
        let mut rng = LegacyRandom::new(42);
        let out = horizon_snow_pile_cells_gated(
            (0, 64, 0),
            SnowPileGate::Village {
                in_village: false },
            &mut rng,
            |x, y, z| {
                reads.set(reads.get() + 1);
                grass(x, y, z)
            },
        )
        .unwrap();
        assert_eq!(out, None,
                   "village false on grass placed");
        assert_eq!(reads.get(), 0,
                   "village false read block");
        assert_eq!(rng.next_long(),
                   LegacyRandom::new(42).next_long(),
                   "village false consumed RNG");
        let floor = MIN_Y + 4;
        let mut rng = LegacyRandom::new(42);
        let out = horizon_snow_pile_cells_gated(
            (0, floor, 0),
            SnowPileGate::Village {
                in_village: true },
            &mut rng,
            |_: i32, y: i32, _: i32| {
                if y < floor {
                    Some("grass_block")
                } else {
                    None
                }
            },
        )
        .unwrap()
        .expect("accepted village gate: None");
        assert!(!out.placed && out.cells.is_empty(),
                "floor grass not placed=false: {out:?}");
        assert_eq!(rng.next_long(),
                   LegacyRandom::new(42).next_long(),
                   "floor refusal consumed RNG");
    }

    #[test]
    fn gate_semantics_none_some_empty_some_cells() {
        // The whole return contract in one pin
        // (the arms above are also covered
        // separately): None = gate rejected,
        // Some(empty) = gate accepted but the
        // attempt placed nothing stampable,
        // Some(cells) = gate accepted and cells
        // are to stamp. Collapsing Some(empty)
        // into None -- or either into the other
        // -- fails here.
        //
        // No implicit gate: both rejecting
        // verdicts are named explicitly (there
        // is no `Default` to fall back on --
        // pinned by
        // `snow_gate_explicit_only_no_default_
        // draw_order_pin` above).
        // None arm: every rejecting gate over
        // terrain that would place if the pile
        // ran -- no reads, no draws, exactly
        // None.
        for gate in [
            SnowPileGate::Village { in_village: false },
            SnowPileGate::SnowBiomesDeviation {
                column_in_snow_biomes: false },
        ] {
            let reads = Cell::new(0usize);
            let mut rng = LegacyRandom::new(42);
            let out = horizon_snow_pile_cells_gated(
                (0, 64, 0), gate, &mut rng,
                |_, y, _| {
                    reads.set(reads.get() + 1);
                    if y <= 63 { Some("stone") }
                    else { None }
                },
            )
            .unwrap();
            assert_eq!(out, None, "{gate:?} not None");
            assert_eq!(reads.get(), 0,
                       "{gate:?} read block");
            assert_eq!(rng.next_long(),
                LegacyRandom::new(42).next_long(),
                "{gate:?} consumed RNG");
        }
        // Some arms: each accepting gate, empty
        // (no support) vs cells (stone support),
        // each exactly the ungated preset on the
        // same stream. Both arms are placed=true
        // (Horizon's verdict for an origin at or
        // above its refusal floor, cells or not):
        // `placed` does not discriminate Some(empty)
        // from Some(cells) -- discriminate on the
        // Option first, then cells.is_empty(). The
        // placed=false Some(empty) arm (height
        // refusal) is pinned just above.
        for gate in [
            SnowPileGate::Village { in_village: true },
            SnowPileGate::SnowBiomesDeviation {
                column_in_snow_biomes: true },
        ] {
            for (ctx, reader, want_empty, want_placed)
                in [
                ("some-empty",
                 (|_, _, _| None)
                     as fn(i32, i32, i32)
                         -> Option<&'static str>,
                 true, true),
                ("some-cells",
                 (|_, y, _| {
                     if y <= 63 {
                         Some("stone")
                     } else {
                         None
                     }
                 }) as fn(i32, i32, i32)
                     -> Option<&'static str>,
                 false, true),
            ] {
                let mut expect_rng = LegacyRandom::new(42);
                let expect = horizon_snow_pile_cells(
                    (0, 64, 0), &mut expect_rng, reader,
                )
                .unwrap();
                assert_eq!(expect.cells.is_empty(),
                           want_empty,
                           "{ctx}: fixture {expect:?}");
                assert_eq!(expect.placed, want_placed,
                           "{ctx}: fixture {expect:?}");
                let mut rng = LegacyRandom::new(42);
                let out = horizon_snow_pile_cells_gated(
                    (0, 64, 0), gate, &mut rng, reader,
                )
                .unwrap()
                .expect("accepted gate collapsed to None");
                assert_eq!(out.cells.is_empty(),
                           want_empty,
                           "{gate:?} {ctx}: {out:?}");
                assert_eq!(out.placed, want_placed,
                           "{gate:?} {ctx}: {out:?}");
                assert_eq!(out, expect,
                           "{gate:?} {ctx}: body drift");
                assert_eq!(rng.next_long(),
                           expect_rng.next_long(),
                           "{gate:?} {ctx}: stream drift");
                if !want_empty {
                    assert!(out.cells.iter().all(|c| {
                        c.pos.1 == 64
                            && c.name == "snow_layer"
                    }), "{gate:?} {ctx}: {out:?}");
                }
            }
        }
    }

    #[test]
    fn gate_arms_at_far_rejected_heights() {
        // Far-height extension of the height-edge
        // pin above, which stops one step past
        // each boundary (`MIN_Y + 4`, `max_y + 1`):
        // the three arms must not drift further
        // out, where a height-keyed shortcut could
        // collapse them -- e.g. reporting `None`
        // for any origin outside the build range,
        // accepted or not, or letting a rejected
        // gate run (and draw) once the origin is
        // far enough out that its pile would be
        // refused/clipped anyway. Accepted far
        // below Horizon's refusal floor is
        // Some(empty), placed=false, zero draws;
        // accepted far above the ceiling is
        // Some(empty), placed=true (the clip, not
        // a refusal, emptied it), on exactly the
        // ungated preset's stream; the exact floor
        // boundary and the ceiling between them
        // are Some(cells). Rejected at ALL FOUR
        // heights -- same terrain, same seed --
        // is None with zero reads/draws, so the
        // Option alone discriminates a rejected
        // gate from both Some(empty) arms and
        // from Some(cells) at every height.
        let heights: [(&str, i32, bool, bool); 4] = [
            ("far-below-floor", MIN_Y - 64,
             true, false),
            ("floor-boundary", MIN_Y + 5,
             false, true),
            ("ceiling", MIN_Y + 383, false, true),
            ("far-above-ceiling", MIN_Y + 383 + 64,
             true, true),
        ];
        let (mut empty_arms, mut cells_arms) =
            (0usize, 0usize);
        for gate in [
            SnowPileGate::Village { in_village: true },
            SnowPileGate::SnowBiomesDeviation {
                column_in_snow_biomes: true },
        ] {
            for (ctx, origin_y, want_empty,
                 want_placed) in heights
            {
                let reader =
                    move |_: i32, y: i32, _: i32| {
                        if y < origin_y {
                            Some("stone")
                        } else {
                            None
                        }
                    };
                let mut expect_rng =
                    LegacyRandom::new(42);
                let expect = horizon_snow_pile_cells(
                    (0, origin_y, 0), &mut expect_rng,
                    reader,
                )
                .unwrap();
                assert_eq!(expect.cells.is_empty(),
                           want_empty,
                           "{ctx}: fixture {expect:?}");
                assert_eq!(expect.placed, want_placed,
                           "{ctx}: fixture {expect:?}");
                let mut rng = LegacyRandom::new(42);
                let out = horizon_snow_pile_cells_gated(
                    (0, origin_y, 0), gate, &mut rng,
                    reader,
                )
                .unwrap()
                .expect("accepted gate collapsed \
                         to None");
                assert_eq!(out.cells.is_empty(),
                           want_empty,
                           "{gate:?} {ctx}: {out:?}");
                assert_eq!(out.placed, want_placed,
                           "{gate:?} {ctx}: {out:?}");
                assert_eq!(out, expect,
                           "{gate:?} {ctx}: drift");
                if want_empty {
                    empty_arms += 1;
                } else {
                    cells_arms += 1;
                    assert!(out.cells.iter().all(|c| {
                        c.pos.1 == origin_y
                            && c.name == "snow_layer"
                    }), "{gate:?} {ctx}: {out:?}");
                }
                if want_placed {
                    assert_eq!(rng.next_long(),
                               expect_rng.next_long(),
                               "{gate:?} {ctx}: \
                                stream drift");
                } else {
                    // Refusal is before any draw,
                    // gated and ungated alike.
                    assert_eq!(rng.next_long(),
                        LegacyRandom::new(42)
                            .next_long(),
                        "{gate:?} {ctx}: drew RNG");
                    assert_eq!(expect_rng.next_long(),
                        LegacyRandom::new(42)
                            .next_long(),
                        "{ctx}: oracle drew RNG");
                }
            }
        }
        let mut none_arms = 0usize;
        for gate in [
            SnowPileGate::Village {
                in_village: false },
            SnowPileGate::SnowBiomesDeviation {
                column_in_snow_biomes: false },
        ] {
            for (ctx, origin_y, _, _) in heights {
                let reads = Cell::new(0usize);
                let mut rng = LegacyRandom::new(42);
                let out = horizon_snow_pile_cells_gated(
                    (0, origin_y, 0), gate, &mut rng,
                    |_, y, _| {
                        reads.set(reads.get() + 1);
                        if y < origin_y {
                            Some("stone")
                        } else {
                            None
                        }
                    },
                )
                .unwrap();
                assert_eq!(out, None,
                           "{gate:?} {ctx}: not None");
                assert_eq!(reads.get(), 0,
                           "{gate:?} {ctx}: read block");
                assert_eq!(rng.next_long(),
                    LegacyRandom::new(42).next_long(),
                    "{gate:?} {ctx}: consumed RNG");
                none_arms += 1;
            }
        }
        // Non-vacuous: 2 gates x (2 Some(empty) +
        // 2 Some(cells)) accepted, 2 x 4 rejected.
        assert_eq!(
            (none_arms, empty_arms, cells_arms),
            (8, 4, 4));
    }

    #[test]
    fn gate_arms_distinct_same_fixture_verdict_only() {
        // Same-fixture three-arm pin. The contract
        // pin above puts each arm on different
        // terrain (None on placeable stone,
        // Some(empty) on no support, Some(cells)
        // on stone), so it cannot exclude an
        // implementation that keys the arm off
        // the terrain/outcome instead of the gate
        // verdict -- e.g. one that runs the preset
        // first and reports `None` whenever the
        // pile would empty anyway, rejected or
        // not, or `Some(empty)` for a rejected
        // gate on empty-yielding terrain. Here
        // origin, seed and reader are held fixed
        // and ONLY the verdict flips, on
        // empty-yielding fixtures too: rejected
        // is `None` with zero reads/draws even
        // where the accepted pile is empty, and
        // the three arms are pairwise unequal as
        // values. The height-refused fixture is
        // the sharpest case: rejected and
        // accepted-empty both draw no RNG and
        // stamp no cells, so the `Option` alone
        // discriminates them.
        type Reader =
            fn(i32, i32, i32) -> Option<&'static str>;
        let fixtures: [(&str, (i32, i32, i32),
                        Reader, bool, bool); 4] = [
            ("no-support", (0, 64, 0),
             (|_, _, _| None) as Reader, true, true),
            ("occupied", (0, 64, 0),
             (|_, y, _| {
                 if y <= 65 { Some("stone") }
                 else { None }
             }) as Reader, true, true),
            ("height-refused", (0, MIN_Y + 4, 0),
             (|_, y, _| {
                 if y < MIN_Y + 4 { Some("stone") }
                 else { None }
             }) as Reader, true, false),
            ("stone-support", (0, 64, 0),
             (|_, y, _| {
                 if y <= 63 { Some("stone") }
                 else { None }
             }) as Reader, false, true),
        ];
        let (mut empty_arms, mut cells_arms) =
            (0usize, 0usize);
        for (reject, accept) in [
            (SnowPileGate::Village {
                in_village: false },
             SnowPileGate::Village {
                in_village: true }),
            (SnowPileGate::SnowBiomesDeviation {
                column_in_snow_biomes: false },
             SnowPileGate::SnowBiomesDeviation {
                column_in_snow_biomes: true }),
        ] {
            // Verdict-only pair: the two gates are
            // distinct values, provenance
            // (`is_vanilla_gate`) is invariant
            // across the flip, and only `allows`
            // changes -- so any output difference
            // below is the verdict's alone.
            assert_ne!(reject, accept);
            assert_eq!(reject.is_vanilla_gate(),
                       accept.is_vanilla_gate(),
                       "{reject:?} vs {accept:?}");
            assert!(!reject.allows() && accept.allows(),
                    "{reject:?} vs {accept:?}");
            let mut none_arm = None;
            let mut empty_arm = None;
            let mut cells_arm = None;
            for (ctx, origin, reader,
                 want_empty, want_placed) in fixtures {
                // Ungated oracle on this fixture.
                let mut expect_rng =
                    LegacyRandom::new(42);
                let expect = horizon_snow_pile_cells(
                    origin, &mut expect_rng, reader,
                )
                .unwrap();
                assert_eq!(expect.cells.is_empty(),
                           want_empty,
                           "{ctx}: fixture {expect:?}");
                assert_eq!(expect.placed, want_placed,
                           "{ctx}: fixture {expect:?}");
                // Rejected on the SAME fixture:
                // None even where the pile would
                // empty anyway; zero reads/draws.
                let reads = Cell::new(0usize);
                let mut rng = LegacyRandom::new(42);
                let rejected =
                    horizon_snow_pile_cells_gated(
                        origin, reject, &mut rng,
                        |x, y, z| {
                            reads.set(reads.get() + 1);
                            reader(x, y, z)
                        },
                    )
                    .unwrap();
                assert_eq!(rejected, None,
                           "{reject:?} {ctx}: \
                            rejected arm not None");
                assert_eq!(reads.get(), 0,
                           "{reject:?} {ctx}: read");
                assert_eq!(rng.next_long(),
                    LegacyRandom::new(42).next_long(),
                    "{reject:?} {ctx}: drew RNG");
                if ctx == "height-refused" {
                    none_arm = Some(rejected);
                }
                // Accepted on the SAME fixture:
                // Some(oracle), empty or not, same
                // post-call stream.
                let mut rng = LegacyRandom::new(42);
                let accepted =
                    horizon_snow_pile_cells_gated(
                        origin, accept, &mut rng, reader,
                    )
                    .unwrap();
                let outcome = accepted.as_ref().expect(
                    "accepted gate collapsed to None");
                assert_eq!(outcome, &expect,
                           "{accept:?} {ctx}: drift");
                assert_eq!(rng.next_long(),
                           expect_rng.next_long(),
                           "{accept:?} {ctx}: stream");
                if want_empty {
                    empty_arms += 1;
                    // Same fixture as `none_arm`:
                    // height-refused accepted-empty
                    // vs its rejected None differ
                    // only in the Option layer.
                    if ctx == "height-refused" {
                        empty_arm = Some(accepted);
                    }
                } else {
                    cells_arms += 1;
                    if cells_arm.is_none() {
                        cells_arm = Some(accepted);
                    }
                }
            }
            // Pairwise distinct as values: no arm
            // may compare equal to another.
            let none_arm = none_arm.expect("none arm");
            let empty_arm =
                empty_arm.expect("empty arm");
            let cells_arm =
                cells_arm.expect("cells arm");
            assert_ne!(none_arm, empty_arm,
                       "{reject:?}: None == Some(empty)");
            assert_ne!(none_arm, cells_arm,
                       "{reject:?}: None == Some(cells)");
            assert_ne!(empty_arm, cells_arm,
                       "{accept:?}: Some(empty) == \
                        Some(cells)");
        }
        // Non-vacuous: 2 verdict pairs x 3
        // empty-yielding fixtures + 1 cells
        // fixture each.
        assert_eq!((empty_arms, cells_arms), (6, 2));
    }

    #[test]
    fn snow_gate_arms_distinct_same_fixture_output_by_verdict() {
        // Composed same-fixture pin: all four
        // gate values (Village x verdict,
        // SnowBiomesDeviation x verdict) are
        // pairwise DISTINCT as values, yet on
        // one fixed origin/seed/reader their
        // outputs collapse only by verdict --
        // both rejecting arms are exactly
        // Ok(None), both accepting arms are
        // exactly Ok(Some(ungated oracle)) --
        // for a cells fixture AND an empty
        // fixture, and likewise on the Err
        // fixture below. Prior pins held only
        // one side at a time (gate inequality
        // without a fixture, stamp/output
        // equality for the accepting pair,
        // verdict flip within one provenance),
        // so a provenance leak into the pile
        // body, a verdict leak into provenance
        // (`is_vanilla_gate` following
        // `allows`), or two gate arms comparing
        // equal once a caller stores them was
        // open in composition. Distinct gates,
        // verdict-only outputs: neither side
        // may be traded for the other.
        let gates = [
            SnowPileGate::Village {
                in_village: false },
            SnowPileGate::Village {
                in_village: true },
            SnowPileGate::SnowBiomesDeviation {
                column_in_snow_biomes: false },
            SnowPileGate::SnowBiomesDeviation {
                column_in_snow_biomes: true },
        ];
        for i in 0..gates.len() {
            for j in (i + 1)..gates.len() {
                assert_ne!(gates[i], gates[j],
                           "gate arms {i} == {j}");
            }
        }
        assert_eq!(gates.map(|g| g.allows()),
                   [false, true, false, true]);
        assert_eq!(gates.map(|g| g.is_vanilla_gate()),
                   [true, true, false, false]);
        type Reader =
            fn(i32, i32, i32) -> Option<&'static str>;
        let fixtures: [(&str, Reader, bool); 2] = [
            ("stone-support",
             (|_, y, _| {
                 if y <= 63 { Some("stone") }
                 else { None }
             }) as Reader, false),
            ("no-support",
             (|_, _, _| None) as Reader, true),
        ];
        for (ctx, reader, want_empty) in fixtures {
            let mut expect_rng = LegacyRandom::new(42);
            let expect = horizon_snow_pile_cells(
                (0, 64, 0), &mut expect_rng, reader,
            )
            .unwrap();
            assert_eq!(expect.cells.is_empty(),
                       want_empty,
                       "{ctx}: fixture {expect:?}");
            let expect_stream = expect_rng.next_long();
            let mut outs = Vec::new();
            for gate in gates {
                let reads = Cell::new(0usize);
                let mut rng = LegacyRandom::new(42);
                let out = horizon_snow_pile_cells_gated(
                    (0, 64, 0), gate, &mut rng,
                    |x, y, z| {
                        reads.set(reads.get() + 1);
                        reader(x, y, z)
                    },
                );
                if gate.allows() {
                    assert!(reads.get() > 0,
                            "{gate:?} {ctx}: no reads");
                    assert_eq!(rng.next_long(),
                               expect_stream,
                               "{gate:?} {ctx}: stream");
                } else {
                    assert_eq!(reads.get(), 0,
                               "{gate:?} {ctx}: read");
                    assert_eq!(rng.next_long(),
                        LegacyRandom::new(42).next_long(),
                        "{gate:?} {ctx}: drew RNG");
                }
                outs.push(out);
            }
            // Outputs collapse only by verdict,
            // never by provenance; the two
            // verdict arms stay distinct values.
            assert_eq!(outs[0], Ok(None), "{ctx}");
            assert_eq!(outs[2], Ok(None), "{ctx}");
            assert_eq!(outs[1],
                       Ok(Some(expect.clone())), "{ctx}");
            assert_eq!(outs[3],
                       Ok(Some(expect)), "{ctx}");
            assert_ne!(outs[0], outs[1], "{ctx}");
            assert_ne!(outs[2], outs[3], "{ctx}");
        }
        // Err fixture, same composition: on one
        // i32-edge origin/seed/reader both
        // rejecting arms mask the preset error
        // as Ok(None) and both accepting arms
        // propagate the ungated oracle's Err
        // verbatim -- Err distinct from Ok(None)
        // as a value and by discriminant, with
        // zero reads/draws on every arm.
        let mut oracle_rng = LegacyRandom::new(42);
        let oracle_err = horizon_snow_pile_cells(
            (i32::MAX, 64, 0), &mut oracle_rng,
            |_, _, _| None,
        )
        .unwrap_err();
        assert_eq!(oracle_rng.next_long(),
                   LegacyRandom::new(42).next_long(),
                   "oracle Err drew RNG");
        let mut outs = Vec::new();
        for gate in gates {
            let reads = Cell::new(0usize);
            let mut rng = LegacyRandom::new(42);
            let out = horizon_snow_pile_cells_gated(
                (i32::MAX, 64, 0), gate, &mut rng,
                |_, _, _| {
                    reads.set(reads.get() + 1);
                    None
                },
            );
            assert_eq!(reads.get(), 0,
                       "{gate:?} edge: read");
            assert_eq!(rng.next_long(),
                       LegacyRandom::new(42).next_long(),
                       "{gate:?} edge: drew RNG");
            outs.push(out);
        }
        assert_eq!(outs[0], Ok(None));
        assert_eq!(outs[2], Ok(None));
        assert_eq!(outs[1], Err(oracle_err.clone()));
        assert_eq!(outs[3], Err(oracle_err));
        assert_ne!(outs[0], outs[1]);
        assert_ne!(std::mem::discriminant(&outs[0]),
                   std::mem::discriminant(&outs[1]));
    }

    #[test]
    fn height_refused_option_discriminates_verdict_flip() {
        // Sharpest verdict-flip pin, isolated:
        // at a height-refused origin
        // (`MIN_Y + 4`, strict `< MIN_Y + 5`) the
        // accepted pile is Some(empty,
        // placed=false) and draws no RNG --
        // exactly the observables a rejected
        // gate leaves behind (nothing to stamp,
        // stream intact). Projecting the
        // `Option` away -- (placed, cells) with
        // `None` read as (false, 0) -- the two
        // arms are EQUAL; keeping it, they
        // differ and the discriminant itself
        // flips. So the `Option` alone
        // discriminates the verdict here:
        // collapsing height-refused Some(empty)
        // into None (or reporting a rejected
        // gate as Some(empty)) is the only way
        // to fail, and no placed/cells/RNG
        // check can substitute for it. Origin,
        // seed and reader are held fixed; only
        // `allows` flips, provenance invariant,
        // both gates.
        let origin = (0, MIN_Y + 4, 0);
        let mut flips = 0usize;
        for (reject, accept) in [
            (SnowPileGate::Village {
                in_village: false },
             SnowPileGate::Village {
                in_village: true }),
            (SnowPileGate::SnowBiomesDeviation {
                column_in_snow_biomes: false },
             SnowPileGate::SnowBiomesDeviation {
                column_in_snow_biomes: true }),
        ] {
            assert_eq!(reject.is_vanilla_gate(),
                       accept.is_vanilla_gate());
            assert!(!reject.allows()
                    && accept.allows());
            let reads = Cell::new(0usize);
            let mut rng = LegacyRandom::new(42);
            let rejected =
                horizon_snow_pile_cells_gated(
                    origin, reject, &mut rng,
                    |_, y, _| {
                        reads.set(reads.get() + 1);
                        if y < origin.1 {
                            Some("stone")
                        } else {
                            None
                        }
                    },
                )
                .unwrap();
            assert_eq!(rejected, None, "{reject:?}");
            assert_eq!(reads.get(), 0,
                       "{reject:?} read block");
            assert_eq!(rng.next_long(),
                LegacyRandom::new(42).next_long(),
                "{reject:?} drew RNG");
            let mut rng = LegacyRandom::new(42);
            let accepted =
                horizon_snow_pile_cells_gated(
                    origin, accept, &mut rng,
                    |_, y, _| {
                        if y < origin.1 {
                            Some("stone")
                        } else {
                            None
                        }
                    },
                )
                .unwrap();
            let outcome = accepted.as_ref().expect(
                "height-refused accepted gate \
                 collapsed to None");
            assert!(!outcome.placed
                    && outcome.cells.is_empty(),
                    "{accept:?}: {outcome:?}");
            assert_eq!(rng.next_long(),
                LegacyRandom::new(42).next_long(),
                "{accept:?} refusal drew RNG");
            // Option-away projection: equal.
            let project = |arm: &Option<
                super::HorizonFeatureOutcome>| {
                arm.as_ref().map_or(
                    (false, 0usize),
                    |o| (o.placed, o.cells.len()))
            };
            assert_eq!(project(&rejected),
                       project(&accepted),
                       "{reject:?} vs {accept:?}: \
                        projection differs");
            assert_eq!(project(&accepted),
                       (false, 0));
            // Option kept: discriminant flips.
            assert_ne!(
                std::mem::discriminant(&rejected),
                std::mem::discriminant(&accepted),
                "{reject:?} vs {accept:?}");
            assert_ne!(rejected, accepted,
                       "{reject:?} vs {accept:?}");
            flips += 1;
        }
        assert_eq!(flips, 2);
    }

    #[test]
    fn village_and_deviation_snow_stamp_identically() {
        // Dual-route stamp pin: gate provenance is
        // placement only, so cells accepted via the
        // vanilla Village route and via today's
        // SnowBiomesDeviation route must stamp
        // through `bedrock_pile_cell` (the worldgen
        // stamp) identically -- same positions, same
        // `minecraft:snow_layer`, same
        // covered_bit=0,height=0, Java `layers`
        // never leaking -- while only the village
        // route may label itself vanilla. Prior pins
        // covered gated body equality and the ungated
        // stamp separately, never this composition,
        // so a route-specific stamp drift (or the
        // deviation acquiring the vanilla label)
        // was open.
        let mut stamped_by_route = Vec::new();
        for (label, gate, vanilla) in [
            ("village",
             SnowPileGate::Village { in_village: true },
             true),
            ("snow-biomes-deviation",
             SnowPileGate::SnowBiomesDeviation {
                 column_in_snow_biomes: true },
             false),
        ] {
            assert_eq!(gate.is_vanilla_gate(), vanilla,
                       "{label}: vanilla label");
            let mut rng = LegacyRandom::new(42);
            let out = horizon_snow_pile_cells_gated(
                (0, 64, 0), gate, &mut rng,
                |_, y, _| {
                    if y <= 63 { Some("stone") }
                    else { None }
                },
            )
            .unwrap()
            .expect(label);
            assert!(!out.cells.is_empty(),
                    "{label}: fixture placed nothing");
            let stamped: Vec<_> = out.cells.iter()
                .map(|cell| {
                    assert_eq!(cell.name, "snow_layer",
                               "{label}: {cell:?}");
                    assert!(cell.properties
                        .contains(&("layers", "1")),
                        "{label}: {cell:?}");
                    let stamp = bedrock_pile_cell(
                        cell.name, &cell.properties,
                    )
                    .unwrap_or_else(|| panic!(
                        "{label}: unstamped {cell:?}"));
                    assert_eq!(
                        stamp,
                        ("minecraft:snow_layer",
                         vec![("covered_bit".into(),
                               "0".into()),
                              ("height".into(),
                               "0".into())]),
                        "{label}: {cell:?}",
                    );
                    (cell.pos, stamp)
                })
                .collect();
            stamped_by_route.push((label, stamped));
        }
        assert_eq!(stamped_by_route[0].1,
                   stamped_by_route[1].1,
                   "village vs deviation stamp drift");

        // Verify beyond the single seed/origin
        // above: multi-seed/multi-origin stamp
        // identity. Raw outcome, stamped
        // (pos, id, states) list in order, and
        // residual RNG stream must all match
        // between routes; a route that re-drew,
        // recentered, reordered, or re-stamped
        // (e.g. leaking Java `layers`) on some
        // seeds/origins only fails here.
        let (mut total, mut off_origin) = (0usize, 0usize);
        for origin in [(0, 64, 0), (-100, 64, 37),
                       (17, 70, -33)] {
            for i in 0..128i64 {
                let seed = i.wrapping_mul(2_654_435_761);
                let mut route: Option<(_, _, i64)> = None;
                for gate in [
                    SnowPileGate::Village {
                        in_village: true },
                    SnowPileGate::SnowBiomesDeviation {
                        column_in_snow_biomes: true },
                ] {
                    let mut rng = LegacyRandom::new(seed);
                    let out =
                        horizon_snow_pile_cells_gated(
                            origin, gate, &mut rng,
                            |_, y, _| {
                                if y < origin.1 {
                                    Some("stone")
                                } else {
                                    None
                                }
                            },
                        )
                        .unwrap()
                        .expect("accepted gate");
                    assert!(out.placed,
                            "{gate:?} {origin:?}                              seed {seed}: {out:?}");
                    let stamped: Vec<_> =
                        out.cells.iter().map(|cell| {
                            assert_eq!(cell.name,
                                       "snow_layer");
                            assert_eq!(cell.pos.1,
                                       origin.1,
                                       "{cell:?}");
                            assert!((cell.pos.0
                                     - origin.0).abs()
                                    <= 3
                                    && (cell.pos.2
                                        - origin.2)
                                        .abs() <= 3,
                                    "recentered {cell:?}");
                            let stamp = bedrock_pile_cell(
                                cell.name,
                                &cell.properties,
                            )
                            .expect("snow stamp");
                            assert_eq!(
                                stamp,
                                ("minecraft:snow_layer",
                                 vec![("covered_bit"
                                           .into(),
                                       "0".into()),
                                      ("height".into(),
                                       "0".into())]),
                                "{gate:?} {cell:?}");
                            (cell.pos, stamp)
                        }).collect();
                    let got =
                        (out, stamped, rng.next_long());
                    match &route {
                        None => {
                            total += got.1.len();
                            off_origin += got.1.iter()
                                .filter(|(pos, _)| {
                                    pos.0 != origin.0
                                        || pos.2
                                            != origin.2
                                })
                                .count();
                            route = Some(got);
                        }
                        Some(want) => assert_eq!(
                            &got, want,
                            "village vs deviation                              {origin:?} seed {seed}"),
                    }
                }
            }
        }
        // Non-vacuous: many cells, incl.
        // off-origin, were actually compared.
        assert!(total > 384 && off_origin > 0,
                "total {total} off-origin                  {off_origin}");

        // Varied-terrain extension: the flat
        // stone sweep above never exercises the
        // dirt_path coin flip, full/bare snow
        // support, support holes, or an occupied
        // origin layer enabling the upper pile
        // layer, and its origins cross no chunk
        // border. Pure position-hash terrain
        // (same reader both routes, so any
        // route-specific re-draw, recentering,
        // or re-stamp on those supports breaks
        // the equality below), origins on chunk
        // borders of both signs.
        fn varied_terrain(
            origin: (i32, i32, i32),
            x: i32, y: i32, z: i32,
        ) -> Option<&'static str> {
            if y < origin.1 - 1 {
                return Some("stone");
            }
            if y > origin.1 {
                return None;
            }
            if y == origin.1 {
                // Occupied columns block the lower
                // layer; stone ones enable the
                // upper layer, bare snow does not.
                return match (x * 13 + z * 29)
                    .rem_euclid(5)
                {
                    0 => Some("stone"),
                    1 => Some("snow_layer"),
                    _ => None,
                };
            }
            // Support layer (origin.y - 1).
            match (x * 31 + z * 17).rem_euclid(8) {
                0 | 1 => Some("stone"),
                2 => Some("dirt_path"),
                3 => Some("grass_block"),
                4 => Some("snow_layer[layers=8]"),
                5 => Some("snow_layer"),
                6 => None,
                _ => Some("cobblestone"),
            }
        }
        let (mut v_total, mut v_upper, mut v_path,
             mut v_full_snow) =
            (0usize, 0usize, 0usize, 0usize);
        for origin in [(15, 64, 15), (16, 63, -1),
                       (-1, 72, -16), (-100, 64, 37)]
        {
            for i in 0..64i64 {
                let seed = i
                    .wrapping_mul(2_654_435_761)
                    .wrapping_add(0x5eed);
                let mut route: Option<(_, _, i64)> =
                    None;
                for gate in [
                    SnowPileGate::Village {
                        in_village: true },
                    SnowPileGate::SnowBiomesDeviation {
                        column_in_snow_biomes: true },
                ] {
                    let mut rng =
                        LegacyRandom::new(seed);
                    let out =
                        horizon_snow_pile_cells_gated(
                            origin, gate, &mut rng,
                            |x, y, z| {
                                varied_terrain(
                                    origin, x, y, z)
                            },
                        )
                        .unwrap()
                        .expect("accepted gate");
                    assert!(out.placed,
                            "{gate:?} {origin:?} seed {seed}: {out:?}");
                    let stamped: Vec<_> =
                        out.cells.iter().map(|cell| {
                            assert_eq!(cell.name,
                                       "snow_layer",
                                       "{gate:?} {cell:?}");
                            assert!(cell.properties
                                .contains(&("layers",
                                            "1")),
                                "{gate:?} {cell:?}");
                            assert!((origin.1
                                     ..=origin.1 + 1)
                                    .contains(&cell.pos.1),
                                    "{cell:?} vs {origin:?}");
                            assert!((cell.pos.0
                                     - origin.0).abs()
                                    <= 3
                                    && (cell.pos.2
                                        - origin.2)
                                        .abs() <= 3,
                                    "recentered {cell:?}");
                            let stamp = bedrock_pile_cell(
                                cell.name,
                                &cell.properties,
                            )
                            .expect("snow stamp");
                            assert_eq!(
                                stamp,
                                ("minecraft:snow_layer",
                                 vec![("covered_bit"
                                           .into(),
                                       "0".into()),
                                      ("height".into(),
                                       "0".into())]),
                                "{gate:?} {cell:?}");
                            (cell.pos, stamp)
                        }).collect();
                    let got =
                        (out, stamped, rng.next_long());
                    match &route {
                        None => {
                            v_total += got.1.len();
                            for (pos, _) in &got.1 {
                                if pos.1
                                    == origin.1 + 1
                                {
                                    v_upper += 1;
                                }
                                if pos.1 == origin.1 {
                                    match varied_terrain(
                                        origin, pos.0,
                                        origin.1 - 1,
                                        pos.2,
                                    ) {
                                        Some("dirt_path") =>
                                            v_path += 1,
                                        Some("snow_layer[layers=8]") =>
                                            v_full_snow += 1,
                                        _ => {}
                                    }
                                }
                            }
                            route = Some(got);
                        }
                        Some(want) => assert_eq!(
                            &got, want,
                            "village vs deviation varied {origin:?} seed {seed}"),
                    }
                }
            }
        }
        // Non-vacuous: the varied supports and
        // the upper layer were actually stamped
        // and compared, not just visited.
        assert!(v_total > 256 && v_upper > 0
                && v_path > 0 && v_full_snow > 0,
                "varied total {v_total} upper {v_upper} path {v_path} full-snow {v_full_snow}");
    }

    #[test]
    fn village_snow_gate_truthful_only_inside_snowy_village() {
        // Truthfulness pin: the village route
        // hard-codes `in_village: true`, so that
        // verdict is only honest while every fact
        // making it true stays wired -- the prior
        // owner pin counted the gate/verdict but
        // not its preconditions, so dropping the
        // snowy-only guard, the street-piece
        // requirement, or the real village caller
        // (e.g. passing a literal "snowy" from
        // outside a village) would keep it green
        // while the gate lied. Behaviour in this
        // module cannot see structures' caller,
        // hence source pins on its production
        // slices (tests excluded by the bounds).
        let structures = include_str!("../structures.rs");
        let slice = |start: &str, end: &str| {
            let start = structures.find(start)
                .expect("structures slice start");
            let rest = &structures[start..];
            let end = rest.find(end)
                .expect("structures slice end");
            &rest[..end]
        };
        let n = |s: &str, needle: &str| {
            s.matches(needle).count()
        };
        let at = |s: &str, needle: &str| {
            s.find(needle)
                .unwrap_or_else(|| panic!("{needle}"))
        };
        // (1) Inside the attempt: snowy-only and
        // street-piece guards return before any
        // RNG draw or gate construction, the
        // origin is that street piece's centre,
        // and the sole verdict is the true one.
        let village = slice(
            "\nfn village_snow_pile(",
            "\n/// Village assembly");
        let snowy_guard = concat!(
            "if vtype != \"snowy\" {\n",
            "        return 0;\n    }");
        let streets_guard = concat!(
            "if streets.is_empty() {\n",
            "        return 0;\n    }");
        assert_eq!(n(village, snowy_guard), 1);
        assert_eq!(n(village, streets_guard), 1);
        assert_eq!(n(village, concat!(
            ".filter(|piece| piece.template",
            ".contains(\"/streets/\"))")), 1);
        assert_eq!(n(village, "in_village: true"), 1);
        assert_eq!(n(village, "in_village: false"), 0);
        let gate = at(village, "SnowPileGate::Village");
        for needle in [
            snowy_guard,
            streets_guard,
            "rng.randint",
            "let (ox, oz) = ((piece.bbox.0 + piece.bbox.2) / 2,",
            "(piece.bbox.1 + piece.bbox.3) / 2);",
        ] {
            assert!(at(village, needle) < gate,
                    "{needle} must precede the gate");
        }
        assert!(at(village, snowy_guard)
                    < at(village, "rng.randint"),
                "non-snowy village drew RNG");
        assert!(at(village, streets_guard)
                    < at(village, "rng.randint"),
                "streetless village drew RNG");
        assert_eq!(n(village, "(ox, oy, oz),"), 1,
                   "gated origin is not the street centre");
        // (2) The caller: exactly one production
        // call, inside village assembly, passing
        // the assembled pieces and the biome-
        // derived `vtype` itself -- never a
        // literal that could claim "snowy"
        // outside a snowy village -- after the
        // pieces exist and village details ran.
        let caller = slice(
            "\nfn build_village_rec(",
            "\n/// Foundation skirt");
        assert_eq!(n(caller, "village_snow_pile("), 1);
        assert_eq!(n(caller, concat!(
            "village_snow_pile(overlay, bounds, ",
            "&pieces, vtype, rng,")), 1);
        assert_eq!(n(caller, "\"snowy\""), 0,
                   "caller hard-codes the snowy verdict");
        let call = at(caller, "village_snow_pile(");
        for needle in [
            "let vtype = village_type(gen, ox, oz);",
            "let (pieces, junctions) = (output.pieces, output.junctions);",
            "village_details(overlay, bounds, &pieces, vtype, gen,",
        ] {
            assert!(at(caller, needle) < call,
                    "{needle} must precede the call");
        }
        // (3) "snowy" itself is earned only by
        // the snowy-plains biome arm, exactly
        // once, so no other biome can mint the
        // verdict the gate then trusts.
        let vtype = slice(
            "\nfn village_type_for_biome",
            "\n/// Which side");
        assert_eq!(n(vtype,
            "BIOME_SNOWY_PLAINS => \"snowy\","), 1);
        assert_eq!(n(vtype, "\"snowy\""), 1);
        // Semantics the source pins protect: the
        // true verdict allows as the vanilla
        // gate; a false village verdict still
        // names the vanilla gate but allows
        // nothing -- provenance is not permission.
        let yes = SnowPileGate::Village {
            in_village: true };
        let no = SnowPileGate::Village {
            in_village: false };
        assert!(yes.allows() && yes.is_vanilla_gate());
        assert!(!no.allows() && no.is_vanilla_gate());
    }

    #[test]
    fn snow_gate_provenance_distinct_and_rejection_total() {
        // Provenance pin: same verdict from a
        // different gate is a different gate. If
        // `Village` and `SnowBiomesDeviation` ever
        // compare equal (or the default drifts to
        // the deviation), today's deviation could
        // pass as vanilla placement in any caller
        // that stores/compares the gate, however
        // correct `allows()`/`is_vanilla_gate()`
        // stay. Debug naming is pinned for the
        // same reason: logs must name the
        // deviation, never dress it as a village.
        let village_yes = SnowPileGate::Village {
            in_village: true };
        let village_no = SnowPileGate::Village {
            in_village: false };
        let deviation_yes =
            SnowPileGate::SnowBiomesDeviation {
                column_in_snow_biomes: true };
        let deviation_no =
            SnowPileGate::SnowBiomesDeviation {
                column_in_snow_biomes: false };
        assert_ne!(village_yes, deviation_yes);
        assert_ne!(village_no, deviation_no);
        assert_ne!(village_yes, village_no);
        assert_ne!(deviation_yes, deviation_no);
        assert!(village_no.is_vanilla_gate()
                && !village_no.allows());
        assert!(!deviation_no.is_vanilla_gate()
                && !deviation_no.allows());
        assert!(format!("{village_yes:?}")
            .contains("Village"));
        assert!(format!("{deviation_yes:?}")
            .contains("SnowBiomesDeviation"));
        assert!(!format!("{deviation_yes:?}")
            .contains("Village"));
        // Copy: naming/copying a gate must not
        // consume or mutate the caller's verdict.
        let copied = deviation_yes;
        assert_eq!(copied, deviation_yes);
        assert!(deviation_yes.allows()
            && !deviation_yes.is_vanilla_gate());

        // Rejection is total: every explicitly
        // named rejecting gate returns
        // Ok(None) with no reads/draws at extreme
        // origins on every axis (prior pins
        // covered only x = i32::MAX at y = 64 and
        // the build-height edges). A gate that
        // validated/clamped the origin before
        // rejecting would error or draw here.
        for gate in [village_no, deviation_no] {
            for origin in [
                (i32::MIN, i32::MIN, i32::MIN),
                (i32::MAX, i32::MAX, i32::MAX),
                (0, i32::MAX, 0),
                (0, i32::MIN, 0),
                (i32::MIN, 64, i32::MAX),
            ] {
                let reads = Cell::new(0usize);
                let mut rng = LegacyRandom::new(42);
                let out = horizon_snow_pile_cells_gated(
                    origin, gate, &mut rng,
                    |_, _, _| {
                        reads.set(reads.get() + 1);
                        None
                    },
                );
                assert_eq!(out.unwrap(), None,
                           "{gate:?} {origin:?}");
                assert_eq!(reads.get(), 0,
                           "{gate:?} {origin:?} read");
                assert_eq!(rng.next_long(),
                    LegacyRandom::new(42).next_long(),
                    "{gate:?} {origin:?} drew RNG");
            }
        }

        // Accepted gates do not recenter: at a
        // negative/offset origin (every prior
        // gated pin sat at (0, 64, 0)) both
        // routes are exactly the ungated preset,
        // cells within pile radius of THAT
        // origin, same post-call stream.
        fn stone_below(
            _: i32, y: i32, _: i32,
        ) -> Option<&'static str> {
            if y <= 63 { Some("stone") } else { None }
        }
        let origin = (-100, 64, 37);
        let mut expect_rng = LegacyRandom::new(42);
        let expect = horizon_snow_pile_cells(
            origin, &mut expect_rng, stone_below,
        )
        .unwrap();
        assert!(!expect.cells.is_empty(),
                "fixture placed nothing: {expect:?}");
        for gate in [village_yes, deviation_yes] {
            let mut rng = LegacyRandom::new(42);
            let out = horizon_snow_pile_cells_gated(
                origin, gate, &mut rng, stone_below,
            )
            .unwrap()
            .expect("accepted gate collapsed to None");
            assert_eq!(out, expect,
                       "{gate:?}: body drift");
            assert_eq!(rng.next_long(),
                       expect_rng.clone().next_long(),
                       "{gate:?}: stream drift");
            assert!(out.cells.iter().all(|c| {
                c.name == "snow_layer"
                    && c.pos.1 == 64
                    && (c.pos.0 - origin.0).abs() <= 3
                    && (c.pos.2 - origin.2).abs() <= 3
            }), "{gate:?}: recentered {out:?}");
        }
    }

    #[test]
    fn snow_gate_reused_value_sequence_verdict_only_stream() {
        // Reuse/sequence pin: prior sequence pins
        // are Village-only and prior deviation
        // pins are single calls, so a stored
        // gate value that flipped, cached or
        // consumed its verdict across calls --
        // or a rejecting attempt between two
        // accepted ones secretly drawing on the
        // shared stream -- was open for the
        // deviation arm and for gate reuse in
        // general. Here ONE stored accepting
        // value per provenance is moved into
        // the gated entry, a rejecting gate of
        // the same provenance runs between the
        // piles, then the SAME stored value is
        // reused (Copy) at a second origin, all
        // on one stream. The whole sequence
        // must equal two ungated presets run
        // back-to-back on that stream, the
        // rejection must read/draw nothing, the
        // stored gate must be unchanged after,
        // and both provenances must produce the
        // identical sequence (verdict-only)
        // while remaining distinct gates.
        fn stone_below(
            _: i32, y: i32, _: i32,
        ) -> Option<&'static str> {
            if y <= 63 { Some("stone") } else { None }
        }
        let origins = [(0, 64, 0), (16, 64, -16)];
        // Oracle: ungated, ungated, one stream.
        let mut oracle_rng = LegacyRandom::new(42);
        let oracle: Vec<_> = origins
            .iter()
            .map(|&origin| {
                horizon_snow_pile_cells(
                    origin, &mut oracle_rng, stone_below,
                )
                .unwrap()
            })
            .collect();
        assert!(!oracle[0].cells.is_empty(),
                "fixture placed nothing: {oracle:?}");
        let oracle_next = oracle_rng.next_long();
        let arms = [
            (SnowPileGate::Village {
                in_village: true },
             SnowPileGate::Village {
                in_village: false }, true),
            (SnowPileGate::SnowBiomesDeviation {
                column_in_snow_biomes: true },
             SnowPileGate::SnowBiomesDeviation {
                column_in_snow_biomes: false }, false),
        ];
        assert_ne!(arms[0].0, arms[1].0);
        for (accept, reject, vanilla) in arms {
            let mut rng = LegacyRandom::new(42);
            let first = horizon_snow_pile_cells_gated(
                origins[0], accept, &mut rng, stone_below,
            )
            .unwrap()
            .expect("accepted gate collapsed to None");
            assert_eq!(first, oracle[0],
                       "{accept:?}: first pile drift");
            let reads = Cell::new(0usize);
            let between =
                horizon_snow_pile_cells_gated(
                    origins[1], reject, &mut rng,
                    |_, _, _| {
                        reads.set(reads.get() + 1);
                        Some("stone")
                    },
                )
                .unwrap();
            assert_eq!(between, None,
                       "{reject:?} not None");
            assert_eq!(reads.get(), 0,
                       "{reject:?} read block");
            // Same stored value, reused after
            // being moved into the first call.
            let second = horizon_snow_pile_cells_gated(
                origins[1], accept, &mut rng, stone_below,
            )
            .unwrap()
            .expect("reused gate collapsed to None");
            assert_eq!(second, oracle[1],
                       "{accept:?}: reused pile drift");
            assert_eq!(rng.next_long(), oracle_next,
                       "{accept:?}: sequence stream drift");
            assert!(accept.allows(),
                    "{accept:?}: verdict consumed");
            assert_eq!(accept.is_vanilla_gate(), vanilla,
                       "{accept:?}: provenance drift");
            assert!(!reject.allows());
            assert_eq!(reject.is_vanilla_gate(), vanilla);
        }
    }

    #[test]
    fn village_gate_rejection_between_piles_and_path_support() {
        // Village sequence pin: prior village pins
        // are single calls, so a rejected village
        // attempt that secretly drew RNG (or read
        // blocks) between two accepted village
        // piles on one shared stream -- the shape
        // village structure placement would run --
        // was only excluded call-by-call, never in
        // sequence. Here accepted, rejected
        // (explicit Village{false} and the
        // fail-closed default), accepted must equal
        // the two ungated piles back-to-back:
        // outcomes and residual stream identical,
        // rejected attempts reading nothing.
        fn stone_below(
            _: i32, y: i32, _: i32,
        ) -> Option<&'static str> {
            if y <= 63 { Some("stone") } else { None }
        }
        let (mut first_cells, mut second_cells) =
            (0usize, 0usize);
        for i in 0..64i64 {
            let seed = i.wrapping_mul(2_654_435_761);
            let mut oracle = LegacyRandom::new(seed);
            let first = horizon_snow_pile_cells(
                (0, 64, 0), &mut oracle, stone_below,
            )
            .unwrap();
            let second = horizon_snow_pile_cells(
                (32, 64, -16), &mut oracle, stone_below,
            )
            .unwrap();
            first_cells += first.cells.len();
            second_cells += second.cells.len();

            let mut rng = LegacyRandom::new(seed);
            let out = horizon_snow_pile_cells_gated(
                (0, 64, 0),
                SnowPileGate::Village { in_village: true },
                &mut rng, stone_below,
            )
            .unwrap();
            assert_eq!(out, Some(first),
                       "seed {seed}: first village pile");
            for gate in [
                SnowPileGate::Village {
                    in_village: false },
                SnowPileGate::SnowBiomesDeviation {
                    column_in_snow_biomes: false },
            ] {
                let reads = Cell::new(0usize);
                let rejected =
                    horizon_snow_pile_cells_gated(
                        (32, 64, -16), gate, &mut rng,
                        |_, _, _| {
                            reads.set(reads.get() + 1);
                            None
                        },
                    )
                    .unwrap();
                assert_eq!(rejected, None,
                           "seed {seed} {gate:?}");
                assert_eq!(reads.get(), 0,
                           "seed {seed} {gate:?} read");
            }
            let out = horizon_snow_pile_cells_gated(
                (32, 64, -16),
                SnowPileGate::Village { in_village: true },
                &mut rng, stone_below,
            )
            .unwrap();
            assert_eq!(out, Some(second),
                       "seed {seed}: rejection shifted \
                        the next village pile");
            assert_eq!(rng.next_long(), oracle.next_long(),
                       "seed {seed}: sequence stream");
        }
        assert!(first_cells > 0 && second_cells > 0,
                "first {first_cells} second \
                 {second_cells}");

        // Village-typical support through the gate:
        // a snow pile accepted in a village stands
        // on dirt_path only by Horizon's coin flip
        // (prior flip pins are melon/ungated; prior
        // gated pins use stone/no support). The
        // gated pile must equal the ungated pile on
        // path support exactly, cell count in
        // aggregate near half the stone control --
        // the village gate neither sturdy-ifies the
        // path nor refuses it -- and a rejected
        // village gate on path support draws no
        // coin flip at all.
        let (mut path_cells, mut stone_cells) =
            (0usize, 0usize);
        for i in 0..128i64 {
            let seed = i.wrapping_mul(2_654_435_761);
            let path = |_: i32, y: i32, _: i32| {
                if y <= 63 {
                    Some("dirt_path")
                } else {
                    None
                }
            };
            let mut expect_rng = LegacyRandom::new(seed);
            let expect = horizon_snow_pile_cells(
                (0, 64, 0), &mut expect_rng, path,
            )
            .unwrap();
            let mut rng = LegacyRandom::new(seed);
            let out = horizon_snow_pile_cells_gated(
                (0, 64, 0),
                SnowPileGate::Village { in_village: true },
                &mut rng, path,
            )
            .unwrap()
            .expect("accepted village gate");
            assert_eq!(out, expect,
                       "seed {seed}: path body drift");
            assert_eq!(rng.next_long(),
                       expect_rng.next_long(),
                       "seed {seed}: path stream drift");
            for cell in &out.cells {
                assert_eq!(cell.name, "snow_layer",
                           "seed {seed} {cell:?}");
                assert_eq!(cell.pos.1, 64,
                           "seed {seed} {cell:?}");
                assert!(cell.pos.0.abs() <= 3
                        && cell.pos.2.abs() <= 3,
                        "seed {seed} {cell:?}");
                assert!(cell.properties
                    .contains(&("layers", "1")),
                    "seed {seed} {cell:?}");
            }
            path_cells += out.cells.len();
            let stone = horizon_snow_pile_cells(
                (0, 64, 0),
                &mut LegacyRandom::new(seed),
                stone_below,
            )
            .unwrap();
            stone_cells += stone.cells.len();
        }
        assert!(stone_cells > 0, "stone control empty");
        assert!(
            path_cells * 4 > stone_cells
                && path_cells * 4 < stone_cells * 3,
            "village dirt_path {path_cells} vs stone \
             {stone_cells}: not a coin flip"
        );
        let reads = Cell::new(0usize);
        let mut rng = LegacyRandom::new(42);
        let rejected = horizon_snow_pile_cells_gated(
            (0, 64, 0),
            SnowPileGate::Village { in_village: false },
            &mut rng,
            |_, y, _| {
                reads.set(reads.get() + 1);
                if y <= 63 {
                    Some("dirt_path")
                } else {
                    None
                }
            },
        )
        .unwrap();
        assert_eq!(rejected, None);
        assert_eq!(reads.get(), 0, "rejected gate read");
        assert_eq!(rng.next_long(),
                   LegacyRandom::new(42).next_long(),
                   "rejected village gate drew a flip");
    }

    #[test]
    fn village_sequence_path_support_placed_discrimination() {
        // Village-sequence x path-support x placed
        // pin: the between-piles sequence pin runs
        // on stone, the village path pin is single
        // calls, and the placed-discrimination pins
        // are single calls on stone/no support -- so
        // on one shared village stream over path
        // support, collapsing the three arms by
        // `placed` (None rejection vs Some(empty)
        // vs Some(cells)) was never excluded. Here
        // accepted-on-dirt_path, rejected, accepted
        // but occupied over dirt_path, accepted-on-
        // grass_path must equal the three ungated
        // piles back-to-back, residual stream
        // included: the rejected arm is None with
        // zero reads, and BOTH accepted arms are
        // placed=true, so `placed` alone cannot
        // discriminate empty from cells -- only
        // the Option, then cells.is_empty(), can.
        fn path_below(
            _: i32, y: i32, _: i32,
        ) -> Option<&'static str> {
            if y <= 63 { Some("dirt_path") } else { None }
        }
        fn grass_path_below(
            _: i32, y: i32, _: i32,
        ) -> Option<&'static str> {
            if y <= 63 { Some("grass_path") } else { None }
        }
        fn path_occupied(
            _: i32, y: i32, _: i32,
        ) -> Option<&'static str> {
            // Dirt path support, BOTH visited layers
            // (origin 64 and origin + 1) occupied:
            // Horizon's pile box is two layers tall,
            // so stone only at 64 leaves air at 65
            // standing on sturdy stone and the pile
            // correctly stamps snow there instead.
            // Occupying both, the attempt runs (and
            // draws exactly the ungated stream) but
            // stamps nothing.
            if y <= 63 {
                Some("dirt_path")
            } else if y == 64 || y == 65 {
                Some("stone")
            } else {
                None
            }
        }
        let (mut first_cells, mut third_cells) =
            (0usize, 0usize);
        let mut cell_seeds = 0usize;
        for i in 0..64i64 {
            let seed = i.wrapping_mul(2_654_435_761);
            let mut oracle = LegacyRandom::new(seed);
            let first = horizon_snow_pile_cells(
                (0, 64, 0), &mut oracle, path_below,
            )
            .unwrap();
            let middle = horizon_snow_pile_cells(
                (32, 64, -16), &mut oracle, path_occupied,
            )
            .unwrap();
            let third = horizon_snow_pile_cells(
                (-32, 64, 16), &mut oracle,
                grass_path_below,
            )
            .unwrap();
            assert!(middle.placed
                    && middle.cells.is_empty(),
                    "seed {seed}: occupied path arm                      not Some(empty)/placed: {middle:?}");

            let mut rng = LegacyRandom::new(seed);
            let first_out = horizon_snow_pile_cells_gated(
                (0, 64, 0),
                SnowPileGate::Village { in_village: true },
                &mut rng, path_below,
            )
            .unwrap()
            .expect("accepted village path pile");
            assert_eq!(first_out, first,
                       "seed {seed}: first path pile");
            assert!(first_out.placed,
                    "seed {seed}: first not placed");
            // Rejected village arm between accepted
            // path piles: None (no placed to read),
            // zero reads, and the middle equality
            // below proves zero draws -- a rejected
            // coin flip would shift it.
            let reads = Cell::new(0usize);
            let rejected = horizon_snow_pile_cells_gated(
                (32, 64, -16),
                SnowPileGate::Village { in_village: false },
                &mut rng,
                |_, y, _| {
                    reads.set(reads.get() + 1);
                    if y <= 63 {
                        Some("dirt_path")
                    } else {
                        None
                    }
                },
            )
            .unwrap();
            assert_eq!(rejected, None,
                       "seed {seed}: rejected not None");
            assert_eq!(reads.get(), 0,
                       "seed {seed}: rejected read");
            let middle_out = horizon_snow_pile_cells_gated(
                (32, 64, -16),
                SnowPileGate::Village { in_village: true },
                &mut rng, path_occupied,
            )
            .unwrap()
            .expect("occupied path arm collapsed to None");
            assert_eq!(middle_out, middle,
                       "seed {seed}: occupied path pile");
            assert!(middle_out.placed
                    && middle_out.cells.is_empty(),
                    "seed {seed}: placed discriminated                      the empty arm: {middle_out:?}");
            let third_out = horizon_snow_pile_cells_gated(
                (-32, 64, 16),
                SnowPileGate::Village { in_village: true },
                &mut rng, grass_path_below,
            )
            .unwrap()
            .expect("accepted village grass_path pile");
            assert_eq!(third_out, third,
                       "seed {seed}: grass_path pile");
            assert!(third_out.placed,
                    "seed {seed}: third not placed");
            assert_eq!(rng.next_long(), oracle.next_long(),
                       "seed {seed}: sequence stream");
            first_cells += first_out.cells.len();
            third_cells += third_out.cells.len();
            if !first_out.cells.is_empty()
                && !third_out.cells.is_empty()
            {
                cell_seeds += 1;
            }
        }
        // Non-vacuous cells arm on both path
        // spellings, in most seeds -- not only the
        // empty/rejected arms.
        assert!(first_cells > 0 && third_cells > 0
                && cell_seeds > 32,
                "dirt_path {first_cells} grass_path                  {third_cells} cell seeds {cell_seeds}");
    }

    #[test]
    fn village_sequence_placed_false_path_support_discrimination() {
        // Placed-discrimination completion pin: the
        // village-sequence path pin above carries
        // only placed=true arms (cells, occupied
        // empty, cells) plus the None rejection,
        // and the placed=false height refusal is
        // pinned only in single gated calls on
        // stone. So on one shared village stream
        // over path support, all four arms were
        // never discriminated together: None
        // (rejected, zero reads/draws),
        // Some(empty, placed=false) (accepted but
        // height-refused at MIN_Y + 4 despite
        // dirt_path support below, zero draws),
        // Some(empty, placed=true) (accepted,
        // occupied over dirt_path), and
        // Some(cells, placed=true) (accepted on
        // dirt_path, then grass_path). The whole
        // sequence must equal the ungated piles
        // back-to-back, residual stream included:
        // neither empty arm may collapse to None,
        // and `placed` must not be read as the
        // gate verdict in either direction.
        fn path_below(
            _: i32, y: i32, _: i32,
        ) -> Option<&'static str> {
            if y <= 63 { Some("dirt_path") } else { None }
        }
        fn grass_path_below(
            _: i32, y: i32, _: i32,
        ) -> Option<&'static str> {
            if y <= 63 { Some("grass_path") } else { None }
        }
        fn path_occupied(
            _: i32, y: i32, _: i32,
        ) -> Option<&'static str> {
            // Both pile layers occupied: Horizon's
            // box spans origin..=origin + 1, so
            // stone at y == 64 alone is sturdy
            // support for upper-layer snow at 65,
            // not an occupied (empty) arm.
            if y <= 63 {
                Some("dirt_path")
            } else if (64..=65).contains(&y) {
                Some("stone")
            } else {
                None
            }
        }
        fn low_path_below(
            _: i32, y: i32, _: i32,
        ) -> Option<&'static str> {
            // Real path support under the refused
            // origin: refusal is the height rule,
            // not missing support.
            if y < MIN_Y + 4 {
                Some("dirt_path")
            } else {
                None
            }
        }
        let village = SnowPileGate::Village {
            in_village: true };
        let (mut first_cells, mut third_cells) =
            (0usize, 0usize);
        let mut cell_seeds = 0usize;
        for i in 0..64i64 {
            let seed = i.wrapping_mul(2_654_435_761);
            let mut oracle = LegacyRandom::new(seed);
            let first = horizon_snow_pile_cells(
                (0, 64, 0), &mut oracle, path_below,
            )
            .unwrap();
            let refused = horizon_snow_pile_cells(
                (16, MIN_Y + 4, 0), &mut oracle,
                low_path_below,
            )
            .unwrap();
            let occupied = horizon_snow_pile_cells(
                (32, 64, -16), &mut oracle, path_occupied,
            )
            .unwrap();
            let third = horizon_snow_pile_cells(
                (-32, 64, 16), &mut oracle,
                grass_path_below,
            )
            .unwrap();
            assert!(!refused.placed
                    && refused.cells.is_empty(),
                    "seed {seed}: refused oracle \
                     {refused:?}");
            assert!(occupied.placed
                    && occupied.cells.is_empty(),
                    "seed {seed}: occupied oracle \
                     {occupied:?}");

            let mut rng = LegacyRandom::new(seed);
            let first_out = horizon_snow_pile_cells_gated(
                (0, 64, 0), village, &mut rng, path_below,
            )
            .unwrap()
            .expect("accepted village path pile");
            assert_eq!(first_out, first,
                       "seed {seed}: first path pile");
            assert!(first_out.placed,
                    "seed {seed}: first not placed");
            // Rejected arm: None, zero reads, and
            // the refused equality below proves
            // zero draws.
            let reads = Cell::new(0usize);
            let rejected = horizon_snow_pile_cells_gated(
                (16, 64, 0),
                SnowPileGate::Village {
                    in_village: false },
                &mut rng,
                |_, y, _| {
                    reads.set(reads.get() + 1);
                    if y <= 63 {
                        Some("dirt_path")
                    } else {
                        None
                    }
                },
            )
            .unwrap();
            assert_eq!(rejected, None,
                       "seed {seed}: rejected not None");
            assert_eq!(reads.get(), 0,
                       "seed {seed}: rejected read");
            // Accepted but height-refused over path
            // support: Some(empty, placed=false),
            // stream provably untouched -- placed
            // false is not a gate rejection.
            let before = rng.clone().next_long();
            let refused_out =
                horizon_snow_pile_cells_gated(
                    (16, MIN_Y + 4, 0), village, &mut rng,
                    low_path_below,
                )
                .unwrap()
                .expect("refused arm collapsed to None");
            assert_eq!(refused_out, refused,
                       "seed {seed}: refused path pile");
            assert!(!refused_out.placed
                    && refused_out.cells.is_empty(),
                    "seed {seed}: refused arm \
                     {refused_out:?}");
            assert_eq!(rng.clone().next_long(), before,
                       "seed {seed}: refusal drew RNG");
            // Accepted, occupied over dirt_path:
            // Some(empty, placed=true) -- the other
            // empty arm, discriminated from the
            // refused one only by `placed`.
            let occupied_out =
                horizon_snow_pile_cells_gated(
                    (32, 64, -16), village, &mut rng,
                    path_occupied,
                )
                .unwrap()
                .expect("occupied arm collapsed to None");
            assert_eq!(occupied_out, occupied,
                       "seed {seed}: occupied path pile");
            assert!(occupied_out.placed
                    && occupied_out.cells.is_empty(),
                    "seed {seed}: occupied arm \
                     {occupied_out:?}");
            let third_out = horizon_snow_pile_cells_gated(
                (-32, 64, 16), village, &mut rng,
                grass_path_below,
            )
            .unwrap()
            .expect("accepted village grass_path pile");
            assert_eq!(third_out, third,
                       "seed {seed}: grass_path pile");
            assert!(third_out.placed,
                    "seed {seed}: third not placed");
            assert_eq!(rng.next_long(), oracle.next_long(),
                       "seed {seed}: sequence stream");
            first_cells += first_out.cells.len();
            third_cells += third_out.cells.len();
            if !first_out.cells.is_empty()
                && !third_out.cells.is_empty()
            {
                cell_seeds += 1;
            }
        }
        assert!(first_cells > 0 && third_cells > 0
                && cell_seeds > 32,
                "dirt_path {first_cells} grass_path \
                 {third_cells} cell seeds {cell_seeds}");
    }

    #[test]
    fn village_gate_rejection_before_and_after_piles_zero_draw(
    ) {
        // Other-order sequence pin: the between
        // pin covers accepted, rejected, accepted,
        // so a rejected village gate that drew RNG
        // only at the head of a shared stream (or
        // only once the stream was exhausted by
        // trailing attempts) was never excluded in
        // sequence. Here rejected (explicit
        // Village{false} and the fail-closed
        // default) BEFORE the first accepted
        // village pile, then both accepted piles,
        // then both rejected gates trailing, must
        // equal the two ungated piles back-to-back:
        // outcomes and residual stream identical,
        // rejected attempts reading nothing, and
        // the stream provably untouched right
        // after the leading rejections.
        fn stone_below(
            _: i32, y: i32, _: i32,
        ) -> Option<&'static str> {
            if y <= 63 { Some("stone") } else { None }
        }
        fn rejected(
            rng: &mut LegacyRandom,
            gate: SnowPileGate,
            origin: (i32, i32, i32),
            seed: i64,
        ) {
            let reads = Cell::new(0usize);
            let out = horizon_snow_pile_cells_gated(
                origin, gate, rng,
                |_, _, _| {
                    reads.set(reads.get() + 1);
                    None
                },
            )
            .unwrap();
            assert_eq!(out, None, "seed {seed} {gate:?}");
            assert_eq!(reads.get(), 0,
                       "seed {seed} {gate:?} read");
        }
        let rejecting = [
            SnowPileGate::Village {
                in_village: false },
            SnowPileGate::SnowBiomesDeviation {
                column_in_snow_biomes: false },
        ];
        let (mut first_cells, mut second_cells) =
            (0usize, 0usize);
        for i in 0..64i64 {
            let seed = i.wrapping_mul(2_654_435_761);
            let mut oracle = LegacyRandom::new(seed);
            let first = horizon_snow_pile_cells(
                (0, 64, 0), &mut oracle, stone_below,
            )
            .unwrap();
            let second = horizon_snow_pile_cells(
                (32, 64, -16), &mut oracle, stone_below,
            )
            .unwrap();
            first_cells += first.cells.len();
            second_cells += second.cells.len();

            let mut rng = LegacyRandom::new(seed);
            for gate in rejecting {
                rejected(&mut rng, gate, (0, 64, 0), seed);
            }
            assert_eq!(
                rng.clone().next_long(),
                LegacyRandom::new(seed).next_long(),
                "seed {seed}: leading rejection drew RNG"
            );
            let out = horizon_snow_pile_cells_gated(
                (0, 64, 0),
                SnowPileGate::Village { in_village: true },
                &mut rng, stone_below,
            )
            .unwrap();
            assert_eq!(out, Some(first),
                       "seed {seed}: first village pile");
            let out = horizon_snow_pile_cells_gated(
                (32, 64, -16),
                SnowPileGate::Village { in_village: true },
                &mut rng, stone_below,
            )
            .unwrap();
            assert_eq!(out, Some(second),
                       "seed {seed}: second village pile");
            for gate in rejecting {
                rejected(
                    &mut rng, gate, (32, 64, -16), seed);
            }
            assert_eq!(rng.next_long(), oracle.next_long(),
                       "seed {seed}: trailing rejection \
                        shifted the stream");
        }
        assert!(first_cells > 0 && second_cells > 0,
                "first {first_cells} second \
                 {second_cells}");
    }
    #[test]
    fn village_reader_real_terrain_thin_snow_powder_unknown_fail_closed(
    ) {
        // Village reader pin: an accepted village
        // gate must honour the reader's real
        // terrain exactly, never invent support.
        // Real terrain is the surface cell only
        // (y = 63, air/unknown above and below --
        // no invented stone column under it) and
        // places exactly the ungated pile. A thin
        // snow, powder snow, unknown or malformed
        // surface over real stone below fails
        // closed: Some(empty), never a pile
        // floated on the stone underneath, on the
        // thin/powder layer itself, or on an
        // adapter-defaulted unknown. The same
        // answers occupying the origin layer
        // (y = 64) block it and give the layer
        // above no sturdy support, while real
        // terrain there shifts the pile to y = 65
        // instead of being flattened to invented
        // air. Prior village pins used only
        // stone/dirt_path/no-support readers, so
        // this reader classification through the
        // village gate was open.
        let gate = SnowPileGate::Village {
            in_village: true };
        let mut real_cells = 0usize;
        for support in [
            "grass_block", "dirt", "stone",
            "snow_block", "snow_layer[layers=8]",
            "minecraft:snow[height=7]",
        ] {
            for seed in 0..32i64 {
                let reader = move |_: i32, y: i32,
                                   _: i32| {
                    if y == 63 {
                        Some(support)
                    } else {
                        None
                    }
                };
                let mut expect_rng =
                    LegacyRandom::new(seed);
                let expect = horizon_snow_pile_cells(
                    (0, 64, 0), &mut expect_rng,
                    reader,
                )
                .unwrap();
                let mut rng = LegacyRandom::new(seed);
                let out =
                    horizon_snow_pile_cells_gated(
                        (0, 64, 0), gate, &mut rng,
                        reader,
                    )
                    .unwrap()
                    .expect("accepted village gate");
                assert_eq!(out, expect,
                           "{support} seed {seed}");
                assert_eq!(rng.next_long(),
                           expect_rng.next_long(),
                           "{support} seed {seed} stream");
                assert!(out.cells.iter().all(|c| {
                    c.name == "snow_layer"
                        && c.pos.1 == 64
                        && c.properties
                            .contains(&("layers", "1"))
                }), "{support} seed {seed}: {out:?}");
                real_cells += out.cells.len();
            }
        }
        assert!(real_cells > 0,
                "real-terrain fixture placed nothing");
        for support in [
            "snow_layer", "snow",
            "snow_layer[layers=1]", "snow[height=0]",
            "snow_layer[layers=7]",
            "snow_layer[height=6]",
            "powder_snow", "minecraft:powder_snow",
            "no_such_block", "no_such_log",
            "totally_unknown", "stone[",
            "snow_layer[layers=9]",
        ] {
            for seed in 0..32i64 {
                // Fail-closed surface over stone.
                let reader = move |_: i32, y: i32,
                                   _: i32| {
                    if y < 63 {
                        Some("stone")
                    } else if y == 63 {
                        Some(support)
                    } else {
                        None
                    }
                };
                let mut expect_rng =
                    LegacyRandom::new(seed);
                let expect = horizon_snow_pile_cells(
                    (0, 64, 0), &mut expect_rng,
                    reader,
                )
                .unwrap();
                assert!(expect.cells.is_empty(),
                        "{support} seed {seed}: \
                         invented support {expect:?}");
                let mut rng = LegacyRandom::new(seed);
                let out =
                    horizon_snow_pile_cells_gated(
                        (0, 64, 0), gate, &mut rng,
                        reader,
                    )
                    .unwrap()
                    .expect("accepted village gate \
                             collapsed to None");
                assert!(out.placed
                        && out.cells.is_empty(),
                        "{support} seed {seed}: {out:?}");
                assert_eq!(out, expect,
                           "{support} seed {seed}");
                assert_eq!(rng.next_long(),
                           expect_rng.next_long(),
                           "{support} seed {seed} stream");
                // Same answer occupying the origin
                // layer over stone: blocked there,
                // no sturdy support above it.
                let occupied = move |_: i32, y: i32,
                                     _: i32| {
                    if y <= 63 {
                        Some("stone")
                    } else if y == 64 {
                        Some(support)
                    } else {
                        None
                    }
                };
                let out =
                    horizon_snow_pile_cells_gated(
                        (0, 64, 0), gate,
                        &mut LegacyRandom::new(seed),
                        occupied,
                    )
                    .unwrap()
                    .expect("accepted village gate");
                assert!(out.cells.is_empty(),
                        "{support} at origin seed \
                         {seed}: {out:?}");
            }
        }
        // Real terrain occupying the origin layer
        // is honoured, not flattened: the pile
        // stands on it at y = 65, exactly the
        // ungated pile on the same stream.
        let mut shifted_cells = 0usize;
        for seed in 0..32i64 {
            let reader = |_: i32, y: i32, _: i32| {
                if y <= 64 {
                    Some("grass_block")
                } else {
                    None
                }
            };
            let mut expect_rng = LegacyRandom::new(seed);
            let expect = horizon_snow_pile_cells(
                (0, 64, 0), &mut expect_rng, reader,
            )
            .unwrap();
            let mut rng = LegacyRandom::new(seed);
            let out = horizon_snow_pile_cells_gated(
                (0, 64, 0), gate, &mut rng, reader,
            )
            .unwrap()
            .expect("accepted village gate");
            assert_eq!(out, expect, "seed {seed}");
            assert_eq!(rng.next_long(),
                       expect_rng.next_long(),
                       "seed {seed} stream");
            assert!(out.cells.iter().all(|c| {
                c.name == "snow_layer" && c.pos.1 == 65
            }), "seed {seed}: {out:?}");
            shifted_cells += out.cells.len();
        }
        assert!(shifted_cells > 0,
                "origin-terrain fixture placed nothing");
    }
    #[test]
    fn village_terrain_mixed_columns_thin_powder_unknown_origin_layer(
    ) {
        // Village terrain, per-column arm: the
        // uniform village-reader pins answer the
        // same support for every column, so a
        // reader/gate that sampled only the
        // origin column and applied its verdict
        // pile-wide would pass them. Here real
        // terrain, thin snow, powder snow and
        // unknown answers sit side by side in
        // one pile footprint, in both layers:
        // support (y = 63) is grass/stone/full
        // snow only at x <= -2, x = 0, x >= 3,
        // thin at x = -1, powder at x = 1 and
        // unknown at x = 2, over stone below
        // (the invented-support trap); the
        // origin layer (y = 64) is thin at
        // z = -2, powder at z = -1, unknown at
        // the origin column z = 0, real grass
        // at z >= 2, and air elsewhere. Every
        // stamped cell is audited against its
        // own column: a lower cell (y = 64)
        // only on a real-terrain support column
        // whose origin layer is air, an upper
        // cell (y = 65) only on the real grass
        // origin layer, and no cell at all in
        // a thin/powder/unknown origin column
        // -- fail-closed per column, never
        // floated on the stone underneath or
        // on a neighbouring column's terrain.
        fn terrain(
            x: i32, y: i32, z: i32,
        ) -> Option<&'static str> {
            if y < 63 {
                return Some("stone");
            }
            if y == 63 {
                return Some(match x {
                    -1 => "snow_layer[layers=2]",
                    0 => "stone",
                    1 => "powder_snow",
                    2 => "no_such_block",
                    3..=i32::MAX => "snow_block",
                    _ => "grass_block",
                });
            }
            if y == 64 {
                return match z {
                    -2 => Some("snow[height=0]"),
                    -1 => Some("powder_snow"),
                    0 => Some("totally_unknown"),
                    2..=i32::MAX => {
                        Some("grass_block")
                    }
                    _ => None,
                };
            }
            None
        }
        let gate = SnowPileGate::Village {
            in_village: true };
        let (mut lower, mut upper) = (0usize, 0usize);
        for i in 0..128i64 {
            let seed = i.wrapping_mul(2_654_435_761);
            let mut expect_rng = LegacyRandom::new(seed);
            let expect = horizon_snow_pile_cells(
                (0, 64, 0), &mut expect_rng, terrain,
            )
            .unwrap();
            let mut rng = LegacyRandom::new(seed);
            let out = horizon_snow_pile_cells_gated(
                (0, 64, 0), gate, &mut rng, terrain,
            )
            .unwrap()
            .expect("accepted village gate");
            assert_eq!(out, expect, "seed {seed}");
            assert_eq!(rng.next_long(),
                       expect_rng.next_long(),
                       "seed {seed} stream");
            for cell in &out.cells {
                assert_eq!(cell.name, "snow_layer",
                           "seed {seed}: {cell:?}");
                assert!(cell.properties
                    .contains(&("layers", "1")),
                    "seed {seed}: {cell:?}");
                assert!(!matches!(cell.pos.2,
                                  -2 | -1 | 0),
                        "seed {seed}: cell in thin/\
                         powder/unknown origin \
                         column {cell:?}");
                match cell.pos.1 {
                    64 => {
                        lower += 1;
                        assert!(cell.pos.2 <= -3
                                || cell.pos.2 == 1,
                                "seed {seed}: lower \
                                 cell on occupied \
                                 origin layer {cell:?}");
                        assert!(cell.pos.0 <= -2
                                || cell.pos.0 == 0
                                || cell.pos.0 >= 3,
                                "seed {seed}: lower \
                                 cell on thin/powder/\
                                 unknown support \
                                 {cell:?}");
                    }
                    65 => {
                        upper += 1;
                        assert!(cell.pos.2 >= 2,
                                "seed {seed}: upper \
                                 cell without real \
                                 origin-layer terrain \
                                 {cell:?}");
                    }
                    other => panic!(
                        "seed {seed}: cell at y \
                         {other}: {cell:?}"),
                }
            }
        }
        assert!(lower > 0 && upper > 0,
                "mixed terrain lower {lower} \
                 upper {upper}");
        // Non-separable arm: above, support keys
        // on x alone and the origin layer on z
        // alone, so sampling support at
        // (cell x, origin z) or the origin layer
        // at (origin x, cell z) -- or applying
        // the origin column's verdict pile-wide
        // -- would still pass. Here both layers
        // key on the (x, z) pair: class
        // (2x + z) mod 3 splits every column
        // into lower-eligible (1: air origin
        // layer over sturdy support), upper-
        // eligible (0: real grass origin layer
        // over thin snow, so only the grass
        // itself supports y = 65) and blocked
        // (2: thin/powder/unknown origin layer
        // over sturdy grass -- the trap: no
        // cell in either layer, never floated
        // on the support underneath). Changing
        // either coordinate changes the class,
        // so only the cell's own column passes
        // the per-cell audit below.
        fn mixed(
            x: i32, y: i32, z: i32,
        ) -> Option<&'static str> {
            if y < 63 {
                return Some("stone");
            }
            if y == 63 {
                return Some(
                    match (x + 2 * z).rem_euclid(3) {
                        0 => "snow_layer[layers=2]",
                        1 => "grass_block",
                        _ => "snow_block",
                    },
                );
            }
            if y == 64 {
                return match (2 * x + z)
                    .rem_euclid(3)
                {
                    0 => Some("grass_block"),
                    1 => None,
                    _ => Some(
                        match (x + z).rem_euclid(3) {
                            0 => "snow[height=0]",
                            1 => "powder_snow",
                            _ => "totally_unknown",
                        },
                    ),
                };
            }
            None
        }
        let (mut mixed_lower, mut mixed_upper) =
            (0usize, 0usize);
        for i in 0..512i64 {
            let seed = i.wrapping_mul(2_654_435_761);
            let mut expect_rng = LegacyRandom::new(seed);
            let expect = horizon_snow_pile_cells(
                (0, 64, 0), &mut expect_rng, mixed,
            )
            .unwrap();
            let mut rng = LegacyRandom::new(seed);
            let out = horizon_snow_pile_cells_gated(
                (0, 64, 0), gate, &mut rng, mixed,
            )
            .unwrap()
            .expect("accepted village gate");
            assert_eq!(out, expect, "seed {seed}");
            assert_eq!(rng.next_long(),
                       expect_rng.next_long(),
                       "seed {seed} stream");
            for cell in &out.cells {
                assert_eq!(cell.name, "snow_layer",
                           "seed {seed}: {cell:?}");
                assert!(cell.properties
                    .contains(&("layers", "1")),
                    "seed {seed}: {cell:?}");
                let class = (2 * cell.pos.0
                    + cell.pos.2)
                    .rem_euclid(3);
                match cell.pos.1 {
                    64 => {
                        mixed_lower += 1;
                        assert_eq!(class, 1,
                            "seed {seed}: lower \
                             cell outside its own \
                             air/sturdy column \
                             {cell:?}");
                        assert_eq!(
                            mixed(cell.pos.0, 64,
                                  cell.pos.2),
                            None,
                            "seed {seed}: lower \
                             cell on occupied \
                             origin layer {cell:?}");
                        assert!(matches!(
                            mixed(cell.pos.0, 63,
                                  cell.pos.2),
                            Some("grass_block"
                                 | "snow_block")),
                            "seed {seed}: lower \
                             cell without own \
                             sturdy support {cell:?}");
                    }
                    65 => {
                        mixed_upper += 1;
                        assert_eq!(class, 0,
                            "seed {seed}: upper \
                             cell outside its own \
                             grass origin column \
                             {cell:?}");
                        assert_eq!(
                            mixed(cell.pos.0, 64,
                                  cell.pos.2),
                            Some("grass_block"),
                            "seed {seed}: upper \
                             cell without own \
                             origin-layer support \
                             {cell:?}");
                    }
                    other => panic!(
                        "seed {seed}: cell at y \
                         {other}: {cell:?}"),
                }
            }
        }
        assert!(mixed_lower > 0 && mixed_upper > 0,
                "mixed columns lower {mixed_lower} \
                 upper {mixed_upper}");
    }
    #[test]
    fn village_reader_real_material_thin_snow_unknown_fail_closed(
    ) {
        // Village reader, material arm: the prior
        // village-reader pin used real terrain
        // (grass/dirt/stone/full snow) and put
        // thin/unknown surfaces over stone. A
        // village structure reader answers with
        // building materials instead, so pin those
        // through the accepted Village gate: each
        // real material as the surface cell only
        // (y = 63, unknown above and below -- no
        // invented column under it) supports
        // exactly the ungated pile, while a thin
        // snow, unknown material-like or malformed
        // material surface over real cobblestone
        // fails closed -- Some(empty), never a
        // pile floated on the cobblestone below,
        // on the thin layer, or on an unknown
        // name an adapter might default to sturdy
        // stone. The same thin/unknown answers
        // occupying the origin layer block it and
        // give the layer above no support.
        let gate = SnowPileGate::Village {
            in_village: true };
        for material in [
            "cobblestone", "mossy_cobblestone",
            "minecraft:cobblestone", "stone_bricks",
            "oak_planks", "spruce_planks",
            "oak_log[axis=x]", "spruce_log[axis=y]",
            "gravel", "glass", "crafting_table",
            "barrel", "bookshelf",
        ] {
            let mut cells = 0usize;
            for seed in 0..32i64 {
                let reader = move |_: i32, y: i32,
                                   _: i32| {
                    if y == 63 {
                        Some(material)
                    } else {
                        None
                    }
                };
                let mut expect_rng =
                    LegacyRandom::new(seed);
                let expect = horizon_snow_pile_cells(
                    (0, 64, 0), &mut expect_rng,
                    reader,
                )
                .unwrap();
                let mut rng = LegacyRandom::new(seed);
                let out =
                    horizon_snow_pile_cells_gated(
                        (0, 64, 0), gate, &mut rng,
                        reader,
                    )
                    .unwrap()
                    .expect("accepted village gate");
                assert_eq!(out, expect,
                           "{material} seed {seed}");
                assert_eq!(rng.next_long(),
                           expect_rng.next_long(),
                           "{material} seed {seed} stream");
                assert!(out.cells.iter().all(|c| {
                    c.name == "snow_layer"
                        && c.pos.1 == 64
                        && c.properties
                            .contains(&("layers", "1"))
                }), "{material} seed {seed}: {out:?}");
                cells += out.cells.len();
            }
            assert!(cells > 0,
                    "{material} supported no pile");
        }
        for support in [
            // Thin snow: stated layers/height
            // under full, and covered_bit alone
            // (no layer count stated at all).
            "snow_layer[layers=2]",
            "snow[height=3,covered_bit=0]",
            "snow_layer[covered_bit=1]",
            // Unknown material-like names: a
            // suffix/shape guess or an adapter
            // stone default must not sturdy them.
            "oak_plank", "cobble_stone",
            "no_such_planks", "unknown_material",
            "minecraft:no_such_cobblestone",
            // Malformed material answers.
            "oak_planks[", "cobblestone[]",
            "spruce_log[axis=]",
        ] {
            for seed in 0..32i64 {
                // Fail-closed surface over real
                // village material, not stone.
                let reader = move |_: i32, y: i32,
                                   _: i32| {
                    if y < 63 {
                        Some("cobblestone")
                    } else if y == 63 {
                        Some(support)
                    } else {
                        None
                    }
                };
                let mut expect_rng =
                    LegacyRandom::new(seed);
                let expect = horizon_snow_pile_cells(
                    (0, 64, 0), &mut expect_rng,
                    reader,
                )
                .unwrap();
                assert!(expect.cells.is_empty(),
                        "{support} seed {seed}: \
                         invented support {expect:?}");
                let mut rng = LegacyRandom::new(seed);
                let out =
                    horizon_snow_pile_cells_gated(
                        (0, 64, 0), gate, &mut rng,
                        reader,
                    )
                    .unwrap()
                    .expect("accepted village gate \
                             collapsed to None");
                assert!(out.placed
                        && out.cells.is_empty(),
                        "{support} seed {seed}: {out:?}");
                assert_eq!(out, expect,
                           "{support} seed {seed}");
                assert_eq!(rng.next_long(),
                           expect_rng.next_long(),
                           "{support} seed {seed} stream");
                // Same answer occupying the origin
                // layer over cobblestone: blocked
                // there, no sturdy support above.
                let occupied = move |_: i32, y: i32,
                                     _: i32| {
                    if y <= 63 {
                        Some("cobblestone")
                    } else if y == 64 {
                        Some(support)
                    } else {
                        None
                    }
                };
                let out =
                    horizon_snow_pile_cells_gated(
                        (0, 64, 0), gate,
                        &mut LegacyRandom::new(seed),
                        occupied,
                    )
                    .unwrap()
                    .expect("accepted village gate");
                assert!(out.cells.is_empty(),
                        "{support} at origin seed \
                         {seed}: {out:?}");
            }
        }
    }

    #[test]
    fn village_material_real_support_thin_unknown_fail_closed(
    ) {
        // Village-material arm, thin building
        // pieces: the prior material pin covered
        // sturdy village materials plus thin
        // *snow* and unknown names, but no thin
        // village building material through the
        // accepted Village gate. Pin the split
        // here: real full-cube materials not in
        // that pin support exactly the ungated
        // pile as the surface cell only (y = 63,
        // unknown above/below, no invented
        // column), while thin/inset village
        // pieces (even a double slab / closed
        // trapdoor) and unknown or malformed
        // material-like answers over real
        // cobblestone fail closed -- Some(empty),
        // never floated on the cobblestone, the
        // thin piece, or an adapter stone
        // default -- and occupying the origin
        // layer they block it with no support
        // above. Classification is also pinned
        // directly: sturdy passes through (bare
        // verbatim, stated as its short name),
        // thin/unknown remap to the sentinel.
        let gate = SnowPileGate::Village {
            in_village: true };
        for material in [
            "sandstone", "bricks", "birch_planks",
            "stripped_oak_log[axis=z]", "furnace",
            "hay_block[axis=y]", "pumpkin",
            "white_wool", "minecraft:terracotta",
        ] {
            let want_name =
                material.split('[').next().unwrap();
            assert_eq!(
                super::pile_reader_name(material),
                want_name, "{material} not sturdy");
            let mut cells = 0usize;
            for seed in 0..32i64 {
                let reader = move |_: i32, y: i32,
                                   _: i32| {
                    if y == 63 {
                        Some(material)
                    } else {
                        None
                    }
                };
                let mut expect_rng =
                    LegacyRandom::new(seed);
                let expect = horizon_snow_pile_cells(
                    (0, 64, 0), &mut expect_rng,
                    reader,
                )
                .unwrap();
                let mut rng = LegacyRandom::new(seed);
                let out =
                    horizon_snow_pile_cells_gated(
                        (0, 64, 0), gate, &mut rng,
                        reader,
                    )
                    .unwrap()
                    .expect("accepted village gate");
                assert_eq!(out, expect,
                           "{material} seed {seed}");
                assert_eq!(rng.next_long(),
                           expect_rng.next_long(),
                           "{material} seed {seed} stream");
                assert!(out.cells.iter().all(|c| {
                    c.name == "snow_layer"
                        && c.pos.1 == 64
                        && c.properties
                            .contains(&("layers", "1"))
                }), "{material} seed {seed}: {out:?}");
                cells += out.cells.len();
            }
            assert!(cells > 0,
                    "{material} supported no pile");
        }
        for support in [
            // Thin/inset village building pieces:
            // no sturdy up face whatever the state.
            "oak_slab[type=double]",
            "cobblestone_stairs",
            "oak_trapdoor[open=false]", "oak_fence",
            "cobblestone_wall", "white_carpet",
            "oak_door", "torch",
            "oak_pressure_plate", "oak_fence_gate",
            "glass_pane", "chest", "composter",
            "snow_layer[layers=3]",
            // Unknown material-like names and
            // malformed material answers.
            "birch_plank", "oak_planks2",
            "stone_brickz",
            "minecraft:unknown_village_block",
            "bricks[", "sandstone[]",
            "furnace[lit=]",
        ] {
            assert_eq!(
                super::pile_reader_name(support),
                "snow_layer",
                "{support} not fail-closed");
            for seed in 0..32i64 {
                let reader = move |_: i32, y: i32,
                                   _: i32| {
                    if y < 63 {
                        Some("cobblestone")
                    } else if y == 63 {
                        Some(support)
                    } else {
                        None
                    }
                };
                let mut expect_rng =
                    LegacyRandom::new(seed);
                let expect = horizon_snow_pile_cells(
                    (0, 64, 0), &mut expect_rng,
                    reader,
                )
                .unwrap();
                assert!(expect.cells.is_empty(),
                        "{support} seed {seed}: \
                         invented support {expect:?}");
                let mut rng = LegacyRandom::new(seed);
                let out =
                    horizon_snow_pile_cells_gated(
                        (0, 64, 0), gate, &mut rng,
                        reader,
                    )
                    .unwrap()
                    .expect("accepted village gate \
                             collapsed to None");
                assert!(out.placed
                        && out.cells.is_empty(),
                        "{support} seed {seed}: {out:?}");
                assert_eq!(out, expect,
                           "{support} seed {seed}");
                assert_eq!(rng.next_long(),
                           expect_rng.next_long(),
                           "{support} seed {seed} stream");
                // Same answer occupying the origin
                // layer over cobblestone: blocked
                // there, no sturdy support above.
                let occupied = move |_: i32, y: i32,
                                     _: i32| {
                    if y <= 63 {
                        Some("cobblestone")
                    } else if y == 64 {
                        Some(support)
                    } else {
                        None
                    }
                };
                let out =
                    horizon_snow_pile_cells_gated(
                        (0, 64, 0), gate,
                        &mut LegacyRandom::new(seed),
                        occupied,
                    )
                    .unwrap()
                    .expect("accepted village gate");
                assert!(out.cells.is_empty(),
                        "{support} at origin seed \
                         {seed}: {out:?}");
            }
        }
    }
}

/// Bedrock block id for a pile cell's short Java name,
/// or `None` for anything that is not one of the three
/// vanilla piles. Internal gate under
/// `bedrock_pile_cell` (the stamp worldgen calls);
/// no external caller of its own.
fn bedrock_pile_block(name: &str) -> Option<&'static str> {
    // Accept the `minecraft:`-prefixed spelling too:
    // the generic worldgen stamp passes prefixed names
    // through verbatim, which for melon/snow would
    // emit a wrong id / bogus `layers` state if this
    // gate missed them.
    match name.strip_prefix("minecraft:").unwrap_or(name) {
        // `melon_block` is melon's Bedrock form: a cell
        // another feature already stamped that way must
        // still hit this arm, or the generic stamp
        // passes its stray/Java states through verbatim
        // onto a block that has no states.
        "melon" | "melon_block" => {
            Some("minecraft:melon_block")
        }
        "hay_block" => Some("minecraft:hay_block"),
        "snow_layer" => Some("minecraft:snow_layer"),
        _ => None,
    }
}

#[cfg(all(test, feature = "g1-tests"))]
mod bedrock_pile_block_exactness_tests {
    use super::bedrock_pile_block;

    #[test]
    fn pile_block_gate_is_exact_match_only() {
        // The gate decides which cells get the
        // name-aware Bedrock stamp instead of the
        // generic verbatim pass-through. Existing
        // pins cover the exact spellings and plain
        // non-piles (stone/snow/empty); near-misses
        // were unpinned, so loosening the match to
        // prefix/substring or stripping the
        // namespace repeatedly would silently
        // re-stamp blocks no pile produced.
        for (name, want) in [
            ("melon", "minecraft:melon_block"),
            ("melon_block", "minecraft:melon_block"),
            ("minecraft:melon", "minecraft:melon_block"),
            ("minecraft:melon_block",
             "minecraft:melon_block"),
            ("hay_block", "minecraft:hay_block"),
            ("minecraft:hay_block",
             "minecraft:hay_block"),
            ("snow_layer", "minecraft:snow_layer"),
            ("minecraft:snow_layer",
             "minecraft:snow_layer"),
        ] {
            assert_eq!(bedrock_pile_block(name), Some(want),
                       "{name}");
        }
        for name in [
            // Double / foreign namespace: only one
            // leading `minecraft:` may be stripped.
            "minecraft:minecraft:melon",
            "minecraft:minecraft:snow_layer",
            "foo:hay_block",
            ":melon",
            "minecraft:",
            // Case, whitespace and suffix drift.
            "Melon",
            "HAY_BLOCK",
            " melon",
            "melon ",
            "hay_block ",
            "melons",
            "melon_blocks",
            "hay_blocks",
            "snow_layers",
            // Truncated / related-but-not-pile names:
            // `hay` and Java `snow` are not pile
            // cells (snow is the full block).
            "hay",
            "snow",
            "minecraft:snow",
            "melon_stem",
            "attached_melon_stem",
        ] {
            assert_eq!(bedrock_pile_block(name), None,
                       "{name} must not hit the pile gate");
        }
    }
}

/// Snow height in 0..=7 from `value + offset` (Java
/// `layers` passes -1, an existing Bedrock `height`
/// passes 0; unparseable = 0). Single source for
/// `bedrock_pile_cell` below.
fn snow_height(value: &str, offset: i64) -> i64 {
    if let Ok(n) = value.parse::<i64>() {
        return n.saturating_add(offset).clamp(0, 7);
    }
    // A digit string that only failed on i64 overflow
    // is a huge count, not junk: clamp by sign instead
    // of falling back to zero height.
    let digits = value
        .strip_prefix('+')
        .or_else(|| value.strip_prefix('-'))
        .unwrap_or(value);
    if !digits.is_empty()
        && digits.bytes().all(|b| b.is_ascii_digit())
    {
        if value.starts_with('-') { 0 } else { 7 }
    } else {
        0
    }
}

/// Bedrock snow states read from a cell that may carry
/// Java `layers`, Bedrock `height`/`covered_bit`, or
/// both (a reader merging an existing Bedrock cell
/// with a Java pile cell). Height is PRESERVED, never
/// shrunk: the taller of `layers - 1` and `height`
/// (each clamped 0..=7, junk = 0) wins, so a fresh
/// pile cell (`layers=n` only) stamps `height=n-1`
/// while an existing taller cell keeps its height.
/// A covered cell (`covered_bit=1`) is never
/// uncovered by the pile stamp, even when `layers`
/// is also present: a fresh pile is never covered,
/// so `covered_bit=1` can only be an existing cell
/// this arm must not hijack. Duplicated keys: last
/// occurrence wins.
fn snow_bedrock_states(
    properties: &[(&str, &str)],
) -> Vec<(String, String)> {
    let get = |key: &str| {
        properties.iter().rev()
            .find(|(k, _)| *k == key).map(|(_, v)| *v)
    };
    let height = [
        get("layers").map(|v| snow_height(v, -1)),
        get("height").map(|v| snow_height(v, 0)),
    ]
    .into_iter()
    .flatten()
    .max()
    .unwrap_or(0);
    vec![
        ("covered_bit".into(),
         if get("covered_bit") == Some("1") {
             "1".into()
         } else {
             "0".into()
         }),
        ("height".into(), height.to_string()),
    ]
}

/// Complete name-aware Bedrock stamp for one pile cell:
/// `(bedrock_id, states)`, or `None` for a non-pile
/// name. Production caller: worldgen
/// `stamp_feature_cells` pile arm, ahead of its generic
/// mapping (which would emit snow `layers=1` verbatim —
/// an invalid Bedrock state).
/// Melon (Java `melon` or already-Bedrock
/// `melon_block`): no states, stray properties
/// dropped instead of leaking through the generic
/// stamp. Hay: `pillar_axis` from `axis`
/// (x/y/z; invalid falls back to the palette default
/// `y`, never an invalid state). Snow: a fresh pile
/// cell stamps `covered_bit=0,height=layers-1`
/// (layers clamped 1..=8, unparseable = 1; Bedrock
/// `snow_layer` has no `layers` state). Stamp-hijack
/// guard: this arm intercepts every melon/hay/snow
/// cell the generic stamp sees, including cells
/// another feature already put in Bedrock form, so
/// an existing valid Bedrock state is preserved
/// instead of being reset to the pile default. For
/// hay that means `pillar_axis` x/y/z is kept when
/// Java `axis` is absent (Java present wins, even
/// if invalid). For snow the reader
/// (`snow_bedrock_states`) preserves height and
/// cover even when `layers` is also present: height
/// is the taller of `layers - 1` and existing
/// `height`, and `covered_bit=1` is never reset to
/// the pile's uncovered form.
/// Duplicated keys: last occurrence wins. States
/// belonging to another pile block are dropped, not
/// stamped, so no state can appear twice.
pub(crate) fn bedrock_pile_cell(
    name: &str,
    properties: &[(&str, &str)],
) -> Option<(&'static str, Vec<(String, String)>)> {
    let id = bedrock_pile_block(name)?;
    let name = name.strip_prefix("minecraft:").unwrap_or(name);
    let get = |key: &str| {
        properties.iter().rev()
            .find(|(k, _)| *k == key).map(|(_, v)| *v)
    };
    let states = match name {
        // Java `melon` and Bedrock `melon_block` alike:
        // no states, stray properties dropped.
        "melon" | "melon_block" => Vec::new(),
        "hay_block" => {
            // Java `axis` present wins; absent, keep an
            // existing Bedrock `pillar_axis` (hijack
            // guard, see doc above).
            let axis = match get("axis") {
                Some(a @ ("x" | "y" | "z")) => a,
                Some(_) => "y",
                None => match get("pillar_axis") {
                    Some(a @ ("x" | "y" | "z")) => a,
                    _ => "y",
                },
            };
            vec![("pillar_axis".into(), axis.into())]
        }
        // Height/cover preserving reader: fresh pile
        // `layers=n` -> height n-1, covered 0; an
        // existing taller/covered Bedrock cell is
        // never shrunk or uncovered (see
        // `snow_bedrock_states`).
        "snow_layer" => snow_bedrock_states(properties),
        _ => unreachable!("bedrock_pile_block gate"),
    };
    Some((id, states))
}

#[cfg(all(test, feature = "g1-tests"))]
mod block_pile_melon_bedrock_form_tests {
    use super::bedrock_pile_cell;

    #[test]
    fn melon_block_bedrock_form_drops_stray_states() {
        // Regression: the Bedrock form used to miss
        // this arm entirely, so worldgen's generic
        // stamp passed stray/Java states (axis ->
        // pillar_axis, layers, height) verbatim onto
        // stateless `minecraft:melon_block`. The
        // prefixed Java spelling is pinned here too:
        // the gate test above checks its id only, so
        // without this row the cell-level prefix
        // strip + melon arm + stray-state drop were
        // never exercised together for
        // `minecraft:melon` (the spelling the generic
        // worldgen stamp passes through verbatim).
        for name in ["melon_block", "minecraft:melon_block",
                     "minecraft:melon"] {
            assert_eq!(
                bedrock_pile_cell(name, &[]),
                Some(("minecraft:melon_block", Vec::new())),
                "{name}"
            );
            assert_eq!(
                bedrock_pile_cell(
                    name,
                    &[("axis", "x"), ("layers", "3"),
                      ("height", "5"), ("covered_bit", "1")],
                ),
                Some(("minecraft:melon_block", Vec::new())),
                "{name} stray states"
            );
        }
    }

    #[test]
    fn covered_bit_duplicate_last_wins_exact_spelling() {
        // Duplicated `covered_bit`: last occurrence
        // wins (doc on `bedrock_pile_cell`), so a
        // later uncovered spelling uncovers and a
        // later covered one covers — an any-match
        // reader would pin covered=1 forever. Only
        // the exact Bedrock spelling "1" covers:
        // "01"/"+1"/"true"/padded forms are junk and
        // stamp uncovered, never normalised.
        for (props, covered) in [
            (vec![("covered_bit", "1"),
                  ("covered_bit", "0")], "0"),
            (vec![("covered_bit", "0"),
                  ("covered_bit", "1")], "1"),
            (vec![("covered_bit", "1"),
                  ("covered_bit", "junk")], "0"),
            (vec![("covered_bit", "01")], "0"),
            (vec![("covered_bit", "+1")], "0"),
            (vec![("covered_bit", "true")], "0"),
            (vec![("covered_bit", " 1")], "0"),
            (vec![("covered_bit", "1 ")], "0"),
        ] {
            assert_eq!(
                bedrock_pile_cell("snow_layer", &props),
                Some(("minecraft:snow_layer",
                      vec![("covered_bit".into(),
                            covered.into()),
                           ("height".into(),
                            "0".into())])),
                "{props:?}"
            );
        }
    }

    #[test]
    fn snow_interleaved_duplicate_keys_last_wins_per_key() {
        // Duplicates of all three snow keys interleaved
        // with each other: last occurrence wins PER KEY,
        // independently — a reader that stops at the
        // first key it recognises, takes first (not
        // last) occurrences, or lets a later junk
        // duplicate resurrect an earlier tall/covered
        // value fails here. Distinct-key order alone
        // must not matter either.
        for (props, covered, height) in [
            (vec![("covered_bit", "1"), ("height", "2"),
                  ("covered_bit", "0"), ("layers", "8"),
                  ("height", "3")], "0", "7"),
            (vec![("layers", "2"), ("covered_bit", "0"),
                  ("height", "6"), ("layers", "junk"),
                  ("covered_bit", "1"),
                  ("height", "junk")], "1", "0"),
            (vec![("height", "5"), ("layers", "3"),
                  ("covered_bit", "1"), ("height", "4"),
                  ("layers", "7")], "1", "6"),
            (vec![("height", "6"), ("covered_bit", "1"),
                  ("layers", "3")], "1", "6"),
            (vec![("layers", "3"), ("covered_bit", "1"),
                  ("height", "6")], "1", "6"),
        ] {
            assert_eq!(
                bedrock_pile_cell("snow_layer", &props),
                Some(("minecraft:snow_layer",
                      vec![("covered_bit".into(),
                            covered.into()),
                           ("height".into(),
                            height.into())])),
                "{props:?}"
            );
        }
    }

    #[test]
    fn snow_height_signed_overflow_and_leading_zeros() {
        // `snow_height` overflow branch: an explicit
        // `+` or leading zeros must not turn a huge
        // count into junk (height 0), and a long
        // leading-zero spelling of a small count is
        // that count, not a huge one. Sign-only and
        // double-sign spellings stay junk. The exact
        // i64 edges parse successfully (no overflow
        // branch), so `layers=i64::MIN` reaches the
        // saturating offset add instead of panicking
        // or wrapping to a tall height; one past
        // each edge falls into the overflow branch
        // and clamps by sign.
        for (props, height) in [
            (vec![("layers",
                   "+99999999999999999999999")], "7"),
            (vec![("height",
                   "+99999999999999999999999")], "7"),
            (vec![("layers",
                   "00099999999999999999999999")], "7"),
            (vec![("height",
                   "00000000000000000000000005")], "5"),
            (vec![("layers",
                   "00000000000000000000000002")], "1"),
            (vec![("layers", "+")], "0"),
            (vec![("layers", "++8")], "0"),
            (vec![("height", "-+8")], "0"),
            // Exact i64 edges: parse succeeds.
            (vec![("layers",
                   "9223372036854775807")], "7"),
            (vec![("layers",
                   "-9223372036854775808")], "0"),
            (vec![("height",
                   "9223372036854775807")], "7"),
            (vec![("height",
                   "-9223372036854775808")], "0"),
            // One past each edge: overflow branch.
            (vec![("height",
                   "9223372036854775808")], "7"),
            (vec![("layers",
                   "-9223372036854775809")], "0"),
        ] {
            assert_eq!(
                bedrock_pile_cell("snow_layer", &props),
                Some(("minecraft:snow_layer",
                      vec![("covered_bit".into(),
                            "0".into()),
                           ("height".into(),
                            height.into())])),
                "{props:?}"
            );
        }
    }

    #[test]
    fn snow_layer_height_bounds_sweep() {
        // Exhaustive bounds, not spot checks: Java
        // `layers` stamps clamp(layers - 1, 0, 7)
        // and an existing Bedrock `height` stamps
        // clamp(height, 0, 7), each swept past both
        // ends so an off-by-one at either clamp (or
        // the -1 offset applied to `height` too)
        // fails. Signed zero stays at the floor and
        // a signed top value still clamps.
        let stamp = |props: &[(&str, &str)]| {
            bedrock_pile_cell("snow_layer", props)
        };
        let want = |height: i64|
            -> Option<(&'static str,
                       Vec<(String, String)>)>
        {
            Some(("minecraft:snow_layer",
                  vec![("covered_bit".into(),
                        "0".into()),
                       ("height".into(),
                        height.to_string())]))
        };
        for layers in -3..=11i64 {
            let layers_s = layers.to_string();
            assert_eq!(
                stamp(&[("layers", &layers_s)]),
                want((layers - 1).clamp(0, 7)),
                "layers={layers}");
        }
        for height in -3..=10i64 {
            let height_s = height.to_string();
            assert_eq!(
                stamp(&[("height", &height_s)]),
                want(height.clamp(0, 7)),
                "height={height}");
        }
        for (props, height) in [
            (vec![("layers", "-0")], 0),
            (vec![("height", "+0")], 0),
            (vec![("layers", "+8")], 7),
            (vec![("layers", "+7")], 6),
            (vec![("height", "+8")], 7),
            // Both keys at/over opposite bounds: the
            // taller clamped height wins, never the
            // raw over-range value and never a sum.
            (vec![("layers", "0"),
                  ("height", "7")], 7),
            (vec![("layers", "9"),
                  ("height", "0")], 7),
            (vec![("layers", "-1"),
                  ("height", "-1")], 0),
            (vec![("layers", "8"),
                  ("height", "6")], 7),
            (vec![("layers", "7"),
                  ("height", "7")], 7),
        ] {
            assert_eq!(stamp(&props), want(height),
                       "{props:?}");
        }
        // Numeric-looking junk spelling the top
        // bound is junk (height 0), not a huge count
        // clamped to 7: only plain ASCII digit
        // strings take the overflow-clamp branch.
        for junk in ["", "-", "8.0", "8e0", "0x8",
                     "8_0", "8 ", "\u{ff18}",
                     "\u{668}"] {
            for key in ["layers", "height"] {
                assert_eq!(
                    stamp(&[(key, junk)]), want(0),
                    "{key}={junk:?}");
            }
        }
    }

    #[test]
    fn duplicate_layers_last_wins_and_name_edges() {
        // Duplicated `layers`: last occurrence wins
        // (doc on `bedrock_pile_cell`), independently
        // of an existing Bedrock `height` — a later
        // junk/small layers must not resurrect the
        // earlier tall one, and the taller existing
        // height still survives either way.
        for (props, height) in [
            (vec![("layers", "8"), ("layers", "2")],
             "1"),
            (vec![("layers", "2"), ("layers", "8")],
             "7"),
            (vec![("layers", "8"), ("layers", "junk"),
                  ("height", "5")], "5"),
            (vec![("height", "5"), ("height", "junk"),
                  ("layers", "3")], "2"),
        ] {
            assert_eq!(
                bedrock_pile_cell("snow_layer", &props),
                Some(("minecraft:snow_layer",
                      vec![("covered_bit".into(),
                            "0".into()),
                           ("height".into(),
                            height.into())])),
                "{props:?}"
            );
        }
        // Axis spelling is exact: uppercase/padded
        // Java axis is invalid (fallback y, Bedrock
        // twin not preserved), never normalised.
        for axis in ["X", " x", "x ", ""] {
            assert_eq!(
                bedrock_pile_cell(
                    "hay_block",
                    &[("axis", axis),
                      ("pillar_axis", "z")],
                ),
                Some(("minecraft:hay_block",
                      vec![("pillar_axis".into(),
                            "y".into())])),
                "axis={axis:?}"
            );
        }
        // Only the `minecraft:` prefix is stripped:
        // another namespace or a doubled prefix is
        // not a pile cell and must fall through to
        // the generic stamp untouched.
        for name in ["foo:melon", "foo:snow_layer",
                     "minecraft:minecraft:melon",
                     "minecraft: hay_block"] {
            assert_eq!(bedrock_pile_cell(name, &[]),
                       None, "{name}");
        }
    }

    #[test]
    fn hay_duplicate_axis_and_key_spelling_exact() {
        // Duplicated `axis`/`pillar_axis`: last
        // occurrence wins, so a later invalid axis
        // falls back to `y` instead of resurrecting
        // the earlier valid one (or the preserved
        // Bedrock twin), and a later invalid
        // `pillar_axis` likewise loses the earlier
        // preserved value. Property keys are exact:
        // capitalised keys are absent, never
        // normalised — a capitalised `Axis` must not
        // override the preserved twin, and
        // capitalised snow keys stamp the fresh
        // default instead of the tall/covered cell
        // they spell.
        for (props, axis) in [
            (vec![("axis", "x"), ("axis", "z")], "z"),
            (vec![("axis", "x"), ("axis", "junk"),
                  ("pillar_axis", "z")], "y"),
            (vec![("pillar_axis", "x"),
                  ("pillar_axis", "z")], "z"),
            (vec![("pillar_axis", "x"),
                  ("pillar_axis", "junk")], "y"),
            (vec![("Axis", "x"),
                  ("pillar_axis", "z")], "z"),
            (vec![("Pillar_axis", "x")], "y"),
        ] {
            assert_eq!(
                bedrock_pile_cell("hay_block", &props),
                Some(("minecraft:hay_block",
                      vec![("pillar_axis".into(),
                            axis.into())])),
                "{props:?}"
            );
        }
        assert_eq!(
            bedrock_pile_cell(
                "snow_layer",
                &[("Layers", "8"), ("Height", "5"),
                  ("Covered_bit", "1")],
            ),
            Some(("minecraft:snow_layer",
                  vec![("covered_bit".into(),
                        "0".into()),
                       ("height".into(), "0".into())])),
        );
    }

    #[test]
    fn cross_block_states_dropped_covered_kept() {
        // States belonging to another pile block are
        // dropped, not stamped (doc on
        // `bedrock_pile_cell`): hay carrying snow
        // states stamps only `pillar_axis`, snow
        // carrying hay states only
        // `covered_bit`/`height`, so no key can
        // appear twice or leak onto a block whose
        // Bedrock palette lacks it. Also pins the
        // hijack guard with `layers` present: an
        // existing covered cell stays covered and
        // keeps the taller height, never reset to
        // the fresh pile's uncovered form.
        assert_eq!(
            bedrock_pile_cell(
                "hay_block",
                &[("axis", "x"), ("layers", "8"),
                  ("height", "7"), ("covered_bit", "1")],
            ),
            Some(("minecraft:hay_block",
                  vec![("pillar_axis".into(),
                        "x".into())])),
        );
        assert_eq!(
            bedrock_pile_cell(
                "snow_layer",
                &[("axis", "x"), ("pillar_axis", "z"),
                  ("layers", "3"), ("covered_bit", "1"),
                  ("height", "6")],
            ),
            Some(("minecraft:snow_layer",
                  vec![("covered_bit".into(),
                        "1".into()),
                       ("height".into(), "6".into())])),
        );
        // Covered with only a fresh-looking `layers`
        // beside it: cover survives, height is
        // layers - 1.
        assert_eq!(
            bedrock_pile_cell(
                "minecraft:snow_layer",
                &[("covered_bit", "1"),
                  ("layers", "2")],
            ),
            Some(("minecraft:snow_layer",
                  vec![("covered_bit".into(),
                        "1".into()),
                       ("height".into(), "1".into())])),
        );
    }
}

#[cfg(all(test, feature = "g1-tests"))]
mod border_priority_axis_tests {
    use super::pile_border_spill_report;

    #[test]
    fn spill_accounting_ignores_y_entirely() {
        // Chunk membership and overshoot are x/z
        // only: a home cell at y = i32::MAX is still
        // home, and a spill cell at y = i32::MIN
        // overshoots by its x distance alone. A
        // y-aware regression would misreport both.
        let report = pile_border_spill_report(
            (0, 0),
            [(8, i32::MAX, 8), (16, i32::MIN, 8)],
        );
        assert_eq!(
            (report.total, report.in_origin_chunk,
             report.spill, report.max_overshoot,
             report.beyond_margin),
            (2, 1, 1, 1, 0)
        );
        assert_eq!(report.spill_chunks, vec![((1, 0), 1)]);
        assert!(report.within_margin());
    }

}

/// Decoration-overlay margin around a chunk, in
/// blocks (`cached_decoration` bounds
/// `cx*16-12 ..= cx*16+28` in worldgen.rs): pile
/// spill inside it survives into the neighbour
/// chunk's merge; spill beyond it would be
/// dropped by those bounds before any merge.
/// A real pile never gets near it (radius <= 3,
/// origin in-chunk or at melon offset 16, so
/// overshoot <= 4) — the margin is a reporting
/// tripwire for non-pile input, not a clip this
/// module applies.
pub(crate) const PILE_DECORATION_MARGIN: i32 = 12;

/// Border-spill accounting for one pile's cells
/// relative to its origin chunk: how many stayed
/// home, how many spilled into which neighbour
/// chunks, the furthest overshoot past the
/// border, and how many cells lie beyond
/// [`PILE_DECORATION_MARGIN`] (production overlay
/// bounds would silently drop those — reported,
/// never clipped here). Production-called by the
/// melon attempt (module header).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PileBorderSpillReport {
    pub origin_chunk: (i32, i32),
    pub total: usize,
    pub in_origin_chunk: usize,
    pub spill: usize,
    /// `(destination chunk, cell count)`, sorted
    /// by chunk; counts sum to `spill`.
    pub spill_chunks: Vec<((i32, i32), usize)>,
    /// Max blocks past the origin chunk's border
    /// (0 when nothing spilled).
    pub max_overshoot: i32,
    /// Cells with overshoot > the 12 margin.
    pub beyond_margin: usize,
}

impl PileBorderSpillReport {
    /// Every cell is inside the decoration margin,
    /// so production bounds drop none of them.
    pub(crate) fn within_margin(&self) -> bool {
        self.beyond_margin == 0
    }
}

/// Chunk containing a cell (floor division, so
/// negative coordinates land in the right chunk).
fn pile_cell_chunk(pos: (i32, i32, i32)) -> (i32, i32) {
    (pos.0.div_euclid(16), pos.2.div_euclid(16))
}

/// Blocks `pos` lies past `origin_chunk`'s border
/// (0 inside; Chebyshev-style max of the x/z
/// overshoots). i64 math, clamped, so extreme
/// chunk/position inputs cannot wrap.
fn pile_overshoot(
    origin_chunk: (i32, i32),
    pos: (i32, i32, i32),
) -> i32 {
    let axis = |chunk: i32, v: i32| -> i64 {
        let min = chunk as i64 * 16;
        let v = v as i64;
        if v < min {
            min - v
        } else if v >= min + 16 {
            v - (min + 15)
        } else {
            0
        }
    };
    axis(origin_chunk.0, pos.0)
        .max(axis(origin_chunk.1, pos.2))
        .min(i32::MAX as i64) as i32
}

/// Spill report for `positions` generated from
/// `origin_chunk`. Pure accounting: nothing is
/// gated, clipped or dropped, whatever the
/// overshoot — see [`PileBorderSpillReport`].
pub(crate) fn pile_border_spill_report(
    origin_chunk: (i32, i32),
    positions: impl IntoIterator<Item = (i32, i32, i32)>,
) -> PileBorderSpillReport {
    let mut report = PileBorderSpillReport {
        origin_chunk,
        total: 0,
        in_origin_chunk: 0,
        spill: 0,
        spill_chunks: Vec::new(),
        max_overshoot: 0,
        beyond_margin: 0,
    };
    let mut by_chunk: std::collections::BTreeMap<
        (i32, i32),
        usize,
    > = std::collections::BTreeMap::new();
    for pos in positions {
        report.total += 1;
        let overshoot = pile_overshoot(origin_chunk, pos);
        report.max_overshoot =
            report.max_overshoot.max(overshoot);
        if overshoot > PILE_DECORATION_MARGIN {
            report.beyond_margin += 1;
        }
        if pile_cell_chunk(pos) == origin_chunk {
            report.in_origin_chunk += 1;
        } else {
            report.spill += 1;
            *by_chunk.entry(pile_cell_chunk(pos))
                .or_default() += 1;
        }
    }
    report.spill_chunks = by_chunk.into_iter().collect();
    report
}

/// True for every air spelling a pile reader may
/// answer: short or `minecraft:`-prefixed
/// air/cave_air/void_air (Horizon's air set).
fn pile_is_air_name(name: &str) -> bool {
    matches!(
        name.strip_prefix("minecraft:").unwrap_or(name),
        "air" | "cave_air" | "void_air"
    )
}

/// One reader answer under the pile contract
/// (`None` = air): air variants normalise to
/// `None`, everything else gets the name+state
/// sturdy classification. Used by the generic body, so a
/// caller answering `Some("cave_air")` and one
/// answering `None` drive identical cells/RNG.
fn pile_reader_answer(
    name: Option<&'static str>,
) -> Option<&'static str> {
    name.filter(|n| !pile_is_air_name(n))
        .map(pile_reader_name)
}

#[cfg(all(test, feature = "g1-tests"))]
mod tests {
    use super::*;

    /// Flat grass support at y=63, air above: origin
    /// layer y=64 on sturdy ground.
    fn flat(x: i32, y: i32, z: i32) -> Option<&'static str> {
        let _ = (x, z);
        if y <= 63 {
            Some("grass_block")
        } else {
            None
        }
    }

    #[test]
    fn melon_pile_two_layers_within_radius() {
        let mut rng = LegacyRandom::new(42);
        let out = horizon_melon_pile_cells((0, 64, 0), &mut rng, flat)
            .expect("melon pile decodes");
        assert!(out.placed);
        assert!(!out.cells.is_empty(), "pile placed no melons");
        // Horizon box: radii
        // BLOCK_PILE_RADIUS_MIN..=BLOCK_PILE_RADIUS_MAX,
        // layers origin..=origin+1.
        for cell in &out.cells {
            assert_eq!(cell.name, "melon");
            assert!(cell.pos.0.abs()
                        <= BLOCK_PILE_RADIUS_MAX,
                    "{cell:?}");
            assert!(cell.pos.2.abs()
                        <= BLOCK_PILE_RADIUS_MAX,
                    "{cell:?}");
            assert!((64..=65).contains(&cell.pos.1), "{cell:?}");
        }
        // Upper layer only stands on a lower melon.
        let lower: Vec<(i32, i32)> = out
            .cells
            .iter()
            .filter(|c| c.pos.1 == 64)
            .map(|c| (c.pos.0, c.pos.2))
            .collect();
        assert!(!lower.is_empty());
        for cell in out.cells.iter().filter(|c| c.pos.1 == 65) {
            assert!(
                lower.contains(&(cell.pos.0, cell.pos.2)),
                "floating upper melon {cell:?}"
            );
        }
    }

    #[test]
    fn melon_origin_is_pure_translation() {
        // Melon twin of the hay translation pin,
        // and the case hay never draws: the BDS
        // origin extent is [0, 16], so the drawn
        // origin itself can sit in the neighbour
        // chunk (offset 16) or a negative chunk.
        // The preset must take that origin
        // verbatim -- no clamp back into the
        // dispatch chunk, no surface re-seating,
        // no origin-dependent gate -- so same
        // seed + same relative terrain at any
        // origin gives identical origin-relative
        // cells (name and properties included;
        // melon carries no axis/layers state) in
        // identical order, on the identical RNG
        // stream. Prior melon pins checked bounds
        // at one origin, never relative equality
        // across origins, so a clamp/re-seat
        // regression would have passed. Origins
        // stay below the build ceiling: the
        // ceiling clip is pinned separately and
        // is the one place translation breaks
        // (upper layer dropped).
        fn run(
            origin: (i32, i32, i32),
            seed: i64,
        ) -> (HorizonFeatureOutcome, i64) {
            let mut rng = LegacyRandom::new(seed);
            let out = horizon_melon_pile_cells(
                origin,
                &mut rng,
                |_, y, _| {
                    if y < origin.1 {
                        Some("grass_block")
                    } else {
                        None
                    }
                },
            )
            .unwrap();
            (out, rng.next_long())
        }
        fn relative(
            out: &HorizonFeatureOutcome,
            origin: (i32, i32, i32),
        ) -> Vec<((i32, i32, i32), &'static str,
                   Vec<(&'static str, &'static str)>)> {
            out.cells
                .iter()
                .map(|cell| {
                    (
                        (
                            cell.pos.0 - origin.0,
                            cell.pos.1 - origin.1,
                            cell.pos.2 - origin.2,
                        ),
                        cell.name,
                        cell.properties.clone(),
                    )
                })
                .collect()
        }
        let origins = [
            (16, 64, 0),
            (0, 64, 16),
            (16, 64, 16),
            (-1, 65, -1),
            (-16, 70, -33),
            (1000, 200, -1000),
        ];
        let (mut lower, mut upper, mut off_origin) =
            (0usize, 0usize, 0usize);
        for i in 0..64i64 {
            let seed = i.wrapping_mul(2_654_435_761);
            let (base, base_next) = run((0, 64, 0), seed);
            assert!(base.placed, "seed {seed}");
            assert!(!base.cells.is_empty(),
                    "seed {seed} vacuous base");
            let want = relative(&base, (0, 64, 0));
            for cell in &want {
                assert!(cell.0.0.abs()
                            <= BLOCK_PILE_RADIUS_MAX
                        && cell.0.2.abs()
                            <= BLOCK_PILE_RADIUS_MAX
                        && (0..=1).contains(&cell.0.1),
                        "seed {seed}: {cell:?}");
                assert_eq!(cell.1, "melon",
                           "seed {seed}: {cell:?}");
                assert!(cell.2.is_empty(),
                        "seed {seed}: melon state                          {cell:?}");
                if cell.0.1 == 0 {
                    lower += 1;
                } else {
                    upper += 1;
                }
                if cell.0.0 != 0 || cell.0.2 != 0 {
                    off_origin += 1;
                }
            }
            for origin in origins {
                let (out, next) = run(origin, seed);
                assert!(out.placed,
                        "origin {origin:?} seed {seed}");
                assert_eq!(
                    relative(&out, origin), want,
                    "origin {origin:?} seed {seed}                      not a pure translation"
                );
                assert_eq!(next, base_next,
                           "origin {origin:?} seed                             {seed} stream");
            }
        }
        // Non-vacuous: both layers and off-origin
        // cells were actually compared.
        assert!(lower > 0 && upper > 0 && off_origin > 0,
                "lower {lower} upper {upper}                  off-origin {off_origin}");
    }

    #[test]
    fn melon_pile_radius_bounds_rx_rz_2_to_3() {
        // Constant pins: Horizon draws
        // rx = 2 + next_int_bound(2), then rz the
        // same (vendored block_pile.rs place), so
        // each radius is 2..=3 independently. The
        // melon snapshot must cover the maximum.
        assert_eq!(BLOCK_PILE_RADIUS_MIN, 2);
        assert_eq!(BLOCK_PILE_RADIUS_MAX, 3);
        assert_eq!(MELON_PILE_SNAPSHOT_RADIUS,
                   BLOCK_PILE_RADIUS_MAX);
        assert!(MELON_PILE_SNAPSHOT_RADIUS
                > BLOCK_PILE_RADIUS_MIN);
        // Exact bound arithmetic, not just ordering:
        // the snapshot radius is literally 3, the
        // radius span is exactly the two values
        // {2, 3} (a widened span keeping MIN/MAX
        // labels, or a snapshot quietly grown to 4
        // for margin, fails here), and the visited
        // box widths are 5 (minimum radius) and 7
        // (maximum / snapshot radius) per axis.
        assert_eq!(MELON_PILE_SNAPSHOT_RADIUS, 3);
        assert_eq!(BLOCK_PILE_RADIUS_MAX
                   - BLOCK_PILE_RADIUS_MIN, 1);
        assert_eq!(2 * BLOCK_PILE_RADIUS_MIN + 1, 5);
        assert_eq!(2 * BLOCK_PILE_RADIUS_MAX + 1, 7);
        assert_eq!(2 * MELON_PILE_SNAPSHOT_RADIUS + 1, 7);
        // Per-seed bound + reach: the pile's first
        // two draws are rx then rz (no adapter
        // pre-draw on the configured-feature path),
        // so no cell may exceed that seed's own
        // predicted radius on either axis — a fixed
        // radius, a wider radius, or swapped axes
        // all break this over enough seeds — and
        // every (rx, rz) combination plus a cell at
        // each signed maximum offset must actually
        // occur, so a radius capped below the
        // maximum (or a minimum above it) fails too.
        // Seed choice: LegacyRandom is Java's
        // 48-bit LCG, whose first draw is
        // correlated across small consecutive
        // seeds -- every seed in 0..4096 draws
        // rx = 3 (first rx = 2 is seed 4096), so
        // a consecutive range must run to 8192
        // full configured-feature piles (decode +
        // adapter per seed) to see all four
        // combinations; that 8192-pile sweep is
        // what failed under freeze load. Spread
        // seeds (golden-ratio multiplier, as in
        // the hay axis sweep) decorrelate the
        // first draw instead: 256 piles cover
        // all four (rx, rz) combinations and
        // every signed maximum offset, with the
        // exact counts pinned below (simulating
        // the LCG + Horizon walk; the same
        // simulation reproduces the offset-16
        // seed-5596 cells and stream exactly).
        // Exact combo counts also catch swapped
        // rx/rz draws, which a reach-only pin
        // could miss if no edge cell landed.
        let mut combos =
            std::collections::BTreeMap::new();
        let (mut reach_x, mut reach_z) =
            ([0usize; 2], [0usize; 2]);
        // Per-combo signed-edge cells
        // [-rx, +rx, -rz, +rz]: global max reach
        // below could come from (3, 3) alone, so
        // it never proved a (2, 3) pile reaches
        // z = +-3, a (3, 2) pile reaches x = +-3,
        // or a minimum-radius axis reaches +-2 at
        // all (a walk shrunk only on the minimum
        // arm, or one axis borrowing the other's
        // radius, would pass every pin above).
        let mut edge: std::collections::BTreeMap<
            (i32, i32), [usize; 4]> =
            std::collections::BTreeMap::new();
        for i in 0..256i64 {
            let seed = i.wrapping_mul(2_654_435_761);
            let mut predict = LegacyRandom::new(seed);
            let rx = BLOCK_PILE_RADIUS_MIN
                + predict.next_int_bound_panic(
                    BLOCK_PILE_RADIUS_MAX
                        - BLOCK_PILE_RADIUS_MIN + 1);
            let rz = BLOCK_PILE_RADIUS_MIN
                + predict.next_int_bound_panic(
                    BLOCK_PILE_RADIUS_MAX
                        - BLOCK_PILE_RADIUS_MIN + 1);
            assert!((BLOCK_PILE_RADIUS_MIN
                     ..=BLOCK_PILE_RADIUS_MAX)
                        .contains(&rx));
            assert!((BLOCK_PILE_RADIUS_MIN
                     ..=BLOCK_PILE_RADIUS_MAX)
                        .contains(&rz));
            *combos.entry((rx, rz)).or_insert(0) += 1;
            let out = horizon_melon_pile_cells(
                (0, 64, 0),
                &mut LegacyRandom::new(seed),
                flat,
            ).unwrap();
            // Non-vacuous per seed: a refused or
            // empty pile would satisfy every radius
            // bound below without testing it.
            assert!(out.placed && !out.cells.is_empty(),
                    "seed {seed} rx {rx} rz {rz}: {out:?}");
            // Visited-box volume: Horizon visits
            // (2rx+1) x 2 x (2rz+1) candidates once
            // each, so the pile can stamp at most
            // that many cells and never the same
            // position twice (a re-visited column, a
            // third layer, or a box widened past
            // this seed's own radii breaks one of
            // these even if every stamped cell
            // still lies inside the radius bounds).
            assert!(out.cells.len()
                    <= ((2 * rx + 1) * 2 * (2 * rz + 1))
                        as usize,
                    "seed {seed} rx {rx} rz {rz}: {} cells",
                    out.cells.len());
            let mut positions =
                std::collections::BTreeSet::new();
            for cell in &out.cells {
                assert!(positions.insert(cell.pos),
                        "seed {seed} duplicate {cell:?}");
                // Snapshot containment stated against
                // the snapshot constant itself, not
                // only via rx/rz <= MAX: every cell
                // an integrator must have captured
                // lies in the radius-3 box.
                assert!(cell.pos.0.abs()
                        <= MELON_PILE_SNAPSHOT_RADIUS
                        && cell.pos.2.abs()
                        <= MELON_PILE_SNAPSHOT_RADIUS,
                        "seed {seed} outside snapshot: {cell:?}");
                assert_eq!(cell.name, "melon",
                           "seed {seed}: {cell:?}");
                assert!((64..=65).contains(&cell.pos.1),
                        "seed {seed}: {cell:?}");
                assert!(cell.pos.0.abs() <= rx,
                        "seed {seed} rx {rx}: {cell:?}");
                assert!(cell.pos.2.abs() <= rz,
                        "seed {seed} rz {rz}: {cell:?}");
                if cell.pos.0 == BLOCK_PILE_RADIUS_MAX {
                    reach_x[1] += 1;
                }
                if cell.pos.0 == -BLOCK_PILE_RADIUS_MAX {
                    reach_x[0] += 1;
                }
                if cell.pos.2 == BLOCK_PILE_RADIUS_MAX {
                    reach_z[1] += 1;
                }
                if cell.pos.2 == -BLOCK_PILE_RADIUS_MAX {
                    reach_z[0] += 1;
                }
                let e = edge.entry((rx, rz))
                    .or_insert([0; 4]);
                if cell.pos.0 == -rx {
                    e[0] += 1;
                }
                if cell.pos.0 == rx {
                    e[1] += 1;
                }
                if cell.pos.2 == -rz {
                    e[2] += 1;
                }
                if cell.pos.2 == rz {
                    e[3] += 1;
                }
            }
        }
        // Exact spread-seed distribution: every
        // combo occurs, minimum radius included
        // on both axes, and (2, 3) != (3, 2) so
        // swapped radius draws fail here.
        assert_eq!(
            combos,
            std::collections::BTreeMap::from([
                ((2, 2), 55), ((2, 3), 60),
                ((3, 2), 63), ((3, 3), 78),
            ]),
            "rx/rz combo counts drifted");
        // Exact signed-max cells [-max, +max] per
        // axis: the maximum radius is really
        // reached in all four directions, dozens
        // of cells each, not merely allowed.
        assert_eq!(reach_x, [29, 23],
                   "signed max x reach drifted");
        assert_eq!(reach_z, [32, 29],
                   "signed max z reach drifted");
        // Exact per-combo signed-edge counts
        // (same LCG + Horizon-walk simulation,
        // validated against the combo and global
        // reach counts above): every combo
        // reaches both signed edges of BOTH its
        // own radii -- minimum radius included --
        // and the mixed combos are asymmetric, so
        // swapped or shared radii fail here even
        // where the global reach would not.
        assert_eq!(
            edge,
            std::collections::BTreeMap::from([
                ((2, 2), [55, 60, 60, 58]),
                ((2, 3), [73, 79, 6, 13]),
                ((3, 2), [9, 6, 78, 72]),
                ((3, 3), [20, 17, 26, 16]),
            ]),
            "per-combo signed-edge reach drifted");
    }

    #[test]
    fn deterministic_per_seed() {
        // Whole outcome (placed + cells), not cells
        // alone, and the post-call stream: a pile
        // that placed the same cells but drew extra
        // RNG would shift every later feature.
        let mut a_rng = LegacyRandom::new(7);
        let a = horizon_melon_pile_cells(
            (10, 64, -5),
            &mut a_rng,
            flat,
        )
        .unwrap();
        let mut b_rng = LegacyRandom::new(7);
        let b = horizon_melon_pile_cells(
            (10, 64, -5),
            &mut b_rng,
            flat,
        )
        .unwrap();
        assert_eq!(a, b);
        assert_eq!(a_rng.next_long(), b_rng.next_long());
    }

    #[test]
    fn no_support_no_cells() {
        // Air everywhere: support check refuses every cell
        // (Horizon still reports placed=true). The
        // refusal must not short-circuit the pile
        // draws: rx/rz and the per-cell distance
        // floats are consumed exactly as on flat
        // ground (neither air nor sturdy support
        // draws extra RNG; only dirt_path flips),
        // so the next feature sees the same stream
        // whether or not this pile stamped.
        let mut rng = LegacyRandom::new(42);
        let out = horizon_melon_pile_cells(
            (0, 64, 0),
            &mut rng,
            |_, _, _| None,
        )
        .unwrap();
        assert!(out.placed);
        assert!(out.cells.is_empty(), "{:?}", out.cells);
        let mut flat_rng = LegacyRandom::new(42);
        let flat_out = horizon_melon_pile_cells(
            (0, 64, 0),
            &mut flat_rng,
            flat,
        )
        .unwrap();
        assert!(!flat_out.cells.is_empty());
        assert_eq!(rng.next_long(), flat_rng.next_long(),
                   "no-support pile shifted the stream");
    }

    #[test]
    fn occupied_cells_not_replaced() {
        // Solid stone through both layers: air check
        // refuses every candidate. As with no
        // support, Horizon still reports placed=true
        // and consumes the full pile stream (the
        // non-air early return in try_place draws
        // nothing extra), identical to the same
        // pile on flat ground.
        let mut rng = LegacyRandom::new(42);
        let out = horizon_hay_pile_cells(
            (0, 64, 0),
            &mut rng,
            |_, y, _| {
                if y <= 65 {
                    Some("stone")
                } else {
                    None
                }
            },
        )
        .unwrap();
        assert!(out.placed);
        assert!(out.cells.is_empty(), "{:?}", out.cells);
        let mut flat_rng = LegacyRandom::new(42);
        let flat_out = horizon_hay_pile_cells(
            (0, 64, 0),
            &mut flat_rng,
            flat,
        )
        .unwrap();
        assert!(!flat_out.cells.is_empty());
        assert_eq!(rng.next_long(), flat_rng.next_long(),
                   "occupied pile shifted the stream");
    }

    #[test]
    fn hay_pile_axis_y() {
        let out = horizon_hay_pile_cells(
            (0, 64, 0),
            &mut LegacyRandom::new(42),
            flat,
        )
        .unwrap();
        assert!(!out.cells.is_empty());
        for cell in &out.cells {
            assert_eq!(cell.name, "hay_block");
            assert!(
                cell.properties.contains(&("axis", "y")),
                "{cell:?}"
            );
        }
    }

    #[test]
    fn below_min_y_plus_five_refused_without_rng() {
        // Horizon returns Ok(false) before drawing when
        // origin.y < min_y + 5; the stream must be intact.
        let mut rng = LegacyRandom::new(99);
        let out = horizon_block_pile_cells_in(
            "melon",
            (0, MIN_Y + 4, 0),
            &mut rng,
            &flat,
            MIN_Y,
            MIN_Y + 383,
            SEA_LEVEL,
            0,
        )
        .unwrap();
        assert!(!out.placed);
        assert!(out.cells.is_empty());
        assert_eq!(
            rng.next_long(),
            LegacyRandom::new(99).next_long()
        );
    }

    #[test]
    fn exactly_min_y_plus_five_attempts_with_caller_bounds() {
        // The refusal above is strict (< min_y + 5)
        // and reads the CALLER's min_y, not the
        // overworld MIN_Y: with min_y = 59 an origin
        // at y = 64 sits exactly on the boundary and
        // must attempt (placed, cells stamped on the
        // flat support), while min_y = 60 puts the
        // same origin at min_y + 4 and refuses
        // before any draw. A <= gate, or one
        // hardcoded to MIN_Y, fails one arm.
        let mut rng = LegacyRandom::new(42);
        let out = horizon_block_pile_cells_in(
            "melon",
            (0, 64, 0),
            &mut rng,
            &flat,
            59,
            59 + 383,
            SEA_LEVEL,
            0,
        )
        .unwrap();
        assert!(out.placed, "boundary origin refused");
        assert!(!out.cells.is_empty(),
                "boundary pile stamped nothing");
        for cell in &out.cells {
            assert!((64..=65).contains(&cell.pos.1),
                    "{cell:?}");
        }
        let mut rng = LegacyRandom::new(42);
        let out = horizon_block_pile_cells_in(
            "melon",
            (0, 64, 0),
            &mut rng,
            &flat,
            60,
            60 + 383,
            SEA_LEVEL,
            0,
        )
        .unwrap();
        assert!(!out.placed);
        assert!(out.cells.is_empty());
        assert_eq!(
            rng.next_long(),
            LegacyRandom::new(42).next_long(),
            "refused pile consumed RNG"
        );
    }

    #[test]
    fn invalid_name_errors_without_rng() {
        let mut rng = LegacyRandom::new(99);
        assert!(block_pile_feature_json("melon\"}").is_err());
        assert!(block_pile_feature_json("").is_err());
        assert!(horizon_block_pile_cells(
            "Minecraft:Melon",
            (0, 64, 0),
            &mut rng,
            flat,
        )
        .is_err());
        assert_eq!(
            rng.next_long(),
            LegacyRandom::new(99).next_long()
        );
    }

    #[test]
    fn dirt_path_support_is_coin_flip_subset() {
        // Dirt-path support: Horizon flips next_boolean
        // per candidate instead of the sturdy check.
        // Box bounds alone would also pass if dirt_path
        // were misread as never-sturdy (zero cells) or
        // always-sturdy (full pile), so pin the flip in
        // aggregate over spread seeds against the same
        // seeds on sturdy grass: dirt-path lower cells
        // must land near half the grass count (wide
        // quarter..three-quarter band; the extra boolean
        // draws perturb each seed's stream, so this is
        // an aggregate ratio, not a per-seed subset).
        let (mut dirt_lower, mut grass_lower) = (0usize, 0usize);
        for i in 0..128i64 {
            let seed = i.wrapping_mul(2_654_435_761);
            let out = horizon_melon_pile_cells(
                (0, 64, 0),
                &mut LegacyRandom::new(seed),
                |_, y, _| {
                    if y <= 63 {
                        Some("dirt_path")
                    } else {
                        None
                    }
                },
            )
            .unwrap();
            assert!(out.placed, "seed {seed}");
            let lower: Vec<(i32, i32)> = out
                .cells
                .iter()
                .filter(|c| c.pos.1 == 64)
                .map(|c| (c.pos.0, c.pos.2))
                .collect();
            dirt_lower += lower.len();
            for cell in &out.cells {
                assert!(cell.pos.0.abs() <= 3
                        && cell.pos.2.abs() <= 3,
                        "seed {seed} {cell:?}");
                assert!((64..=65).contains(&cell.pos.1),
                        "seed {seed} {cell:?}");
                if cell.pos.1 == 65 {
                    assert!(
                        lower.contains(
                            &(cell.pos.0, cell.pos.2)),
                        "floating upper seed {seed} {cell:?}"
                    );
                }
            }
            let grass = horizon_melon_pile_cells(
                (0, 64, 0),
                &mut LegacyRandom::new(seed),
                flat,
            )
            .unwrap();
            grass_lower += grass
                .cells
                .iter()
                .filter(|c| c.pos.1 == 64)
                .count();
        }
        assert!(grass_lower > 0, "grass control empty");
        assert!(
            dirt_lower * 4 > grass_lower
                && dirt_lower * 4 < grass_lower * 3,
            "dirt_path lower {dirt_lower} vs grass \
             {grass_lower}: not a coin flip"
        );
    }
    #[test]
    fn dirt_path_upper_layer_support_coin_flip() {
        // Pre-existing dirt_path in the origin layer
        // over sturdy ground: lower candidates are
        // blocked as non-air (no flip drawn for
        // them), but upper candidates read the
        // dirt_path below as support and coin-flip
        // per candidate. The lower-layer flip test
        // above cannot catch a support check that
        // only flips at origin y (upper would place
        // nothing) or treats dirt_path as sturdy
        // above origin (upper would match the melon
        // control). Aggregate over spread seeds:
        // upper cells near half the sturdy-melon
        // control, all at y=65.
        let (mut dirt_upper, mut melon_upper) =
            (0usize, 0usize);
        for i in 0..128i64 {
            let seed = i.wrapping_mul(2_654_435_761);
            let out = horizon_melon_pile_cells(
                (0, 64, 0),
                &mut LegacyRandom::new(seed),
                |_, y, _| match y {
                    ..=63 => Some("grass_block"),
                    64 => Some("dirt_path"),
                    _ => None,
                },
            )
            .unwrap();
            assert!(out.placed, "seed {seed}");
            assert!(
                out.cells.iter().all(|c| c.pos.1 == 65),
                "seed {seed} lower stamped through \
                 dirt_path: {:?}",
                out.cells
            );
            dirt_upper += out.cells.len();
            let control = horizon_melon_pile_cells(
                (0, 64, 0),
                &mut LegacyRandom::new(seed),
                |_, y, _| match y {
                    ..=63 => Some("grass_block"),
                    64 => Some("melon"),
                    _ => None,
                },
            )
            .unwrap();
            assert!(
                control.cells.iter().all(|c| c.pos.1 == 65),
                "seed {seed} control: {:?}",
                control.cells
            );
            melon_upper += control.cells.len();
        }
        assert!(melon_upper > 0, "melon control empty");
        assert!(
            dirt_upper * 4 > melon_upper
                && dirt_upper * 4 < melon_upper * 3,
            "dirt_path upper {dirt_upper} vs melon \
             {melon_upper}: not a coin flip"
        );
        // grass_path canonicalises to dirt_path
        // in the upper support layer too: exact
        // cells and
        // stream for the same seed, not just a
        // similar count.
        let mut a_rng = LegacyRandom::new(42);
        let a = horizon_melon_pile_cells(
            (0, 64, 0), &mut a_rng,
            |_, y, _| match y {
                ..=63 => Some("grass_block"),
                64 => Some("dirt_path"),
                _ => None,
            },
        ).unwrap();
        let mut b_rng = LegacyRandom::new(42);
        let b = horizon_melon_pile_cells(
            (0, 64, 0), &mut b_rng,
            |_, y, _| match y {
                ..=63 => Some("grass_block"),
                64 => Some("grass_path"),
                _ => None,
            },
        ).unwrap();
        assert_eq!(a.cells, b.cells, "grass_path upper flip");
        assert_eq!(a_rng.next_long(), b_rng.next_long(),
                   "grass_path upper stream");
    }

    #[test]
    fn json_shape_and_slash_segments() {
        // Exact dispatcher shape, no stray whitespace
        // from the line-continued format string.
        assert_eq!(
            block_pile_feature_json("melon").unwrap(),
            "{\"type\":\"minecraft:block_pile\",\"state_provider\":\
             {\"type\":\"minecraft:simple\",\"state\":\
             {\"id\":\"minecraft:melon\"}}}",
        );
        for bad in ["/melon", "melon/", "a//b", "melon-1"] {
            assert!(
                block_pile_feature_json(bad).is_err(),
                "{bad}"
            );
        }
    }

    #[test]
    fn inverted_bounds_and_unknown_name_no_rng() {
        let mut rng = LegacyRandom::new(99);
        assert!(horizon_block_pile_cells_in(
            "melon",
            (0, 64, 0),
            &mut rng,
            &flat,
            MIN_Y + 383,
            MIN_Y,
            SEA_LEVEL,
            0,
        )
        .is_err());
        // Palette has no such block: decode error, and
        // decode runs before place, so no stream draw.
        assert!(horizon_block_pile_cells(
            "no_such_block",
            (0, 64, 0),
            &mut rng,
            flat,
        )
        .is_err());
        assert_eq!(
            rng.next_long(),
            LegacyRandom::new(99).next_long()
        );
    }

    #[test]
    fn min_y_plus_five_boundary_and_final_unique() {
        // Exactly min_y + 5 is NOT refused (strict <).
        let out = horizon_block_pile_cells_in(
            "melon",
            (0, MIN_Y + 5, 0),
            &mut LegacyRandom::new(42),
            &flat,
            MIN_Y,
            MIN_Y + 383,
            SEA_LEVEL,
            0,
        )
        .unwrap();
        assert!(out.placed);
        // final_cells: one cell per position, sorted.
        let out = horizon_melon_pile_cells(
            (0, 64, 0),
            &mut LegacyRandom::new(42),
            flat,
        )
        .unwrap();
        let finals = out.final_cells();
        let mut positions: Vec<_> =
            finals.iter().map(|c| c.pos).collect();
        let sorted = {
            let mut v = positions.clone();
            v.sort();
            v
        };
        assert_eq!(positions, sorted);
        positions.dedup();
        assert_eq!(positions.len(), finals.len());
        assert_eq!(out.count("melon"), finals.len());
    }

    #[test]
    fn hay_pile_two_layers_upper_on_lower() {
        // Hay contract: like melon, both layers, upper
        // bale only stands on a lower bale, all axis=y.
        let out = horizon_hay_pile_cells(
            (0, 64, 0),
            &mut LegacyRandom::new(42),
            flat,
        )
        .unwrap();
        assert!(out.placed);
        let lower: Vec<(i32, i32)> = out
            .cells
            .iter()
            .filter(|c| c.pos.1 == 64)
            .map(|c| (c.pos.0, c.pos.2))
            .collect();
        assert!(!lower.is_empty());
        for cell in &out.cells {
            assert_eq!(cell.name, "hay_block");
            assert!(cell.pos.0.abs() <= 3 && cell.pos.2.abs() <= 3);
            assert!((64..=65).contains(&cell.pos.1), "{cell:?}");
            assert_eq!(
                bedrock_pile_block(cell.name),
                Some("minecraft:hay_block")
            );
            assert_eq!(
                bedrock_pile_cell(cell.name, &cell.properties),
                Some(("minecraft:hay_block",
                      vec![("pillar_axis".into(),
                            "y".into())]))
            );
            if cell.pos.1 == 65 {
                assert!(
                    lower.contains(&(cell.pos.0, cell.pos.2)),
                    "floating upper hay {cell:?}"
                );
            }
        }
        assert_eq!(out.count("hay_block"), out.final_cells().len());
    }

    #[test]
    fn snow_pile_single_layer_layers_1() {
        // Snow contract: palette snow_layer default is
        // layers=1; placed snow is non-sturdy, so the
        // upper layer never stands — origin layer only.
        let out = horizon_snow_pile_cells(
            (0, 64, 0),
            &mut LegacyRandom::new(42),
            flat,
        )
        .unwrap();
        assert!(out.placed);
        assert!(!out.cells.is_empty(), "pile placed no snow");
        for cell in &out.cells {
            assert_eq!(cell.name, "snow_layer");
            assert_eq!(cell.pos.1, 64, "second snow layer {cell:?}");
            assert!(cell.pos.0.abs() <= 3 && cell.pos.2.abs() <= 3);
            assert!(
                cell.properties.contains(&("layers", "1")),
                "{cell:?}"
            );
            assert_eq!(
                bedrock_pile_block(cell.name),
                Some("minecraft:snow_layer")
            );
            // Bedrock stamp: covered_bit=0,height=0,
            // never layers.
            assert_eq!(
                bedrock_pile_cell(cell.name, &cell.properties),
                Some(("minecraft:snow_layer",
                      vec![("covered_bit".into(), "0".into()),
                           ("height".into(), "0".into())]))
            );
        }
        assert_eq!(out.count("snow_layer"), out.final_cells().len());
    }

    #[test]
    fn snow_pile_deterministic_and_no_replace() {
        let a = horizon_snow_pile_cells(
            (3, 64, -2),
            &mut LegacyRandom::new(7),
            flat,
        )
        .unwrap();
        let b = horizon_snow_pile_cells(
            (3, 64, -2),
            &mut LegacyRandom::new(7),
            flat,
        )
        .unwrap();
        assert_eq!(a.cells, b.cells);
        // Pre-existing snow in the origin layer is not
        // air, so nothing is placed or thickened; the
        // layer above stands on non-sturdy snow: empty.
        let out = horizon_snow_pile_cells(
            (0, 64, 0),
            &mut LegacyRandom::new(42),
            |_, y, _| match y {
                ..=63 => Some("grass_block"),
                64 => Some("snow_layer"),
                _ => None,
            },
        )
        .unwrap();
        assert!(out.cells.is_empty(), "{:?}", out.cells);
    }

    #[test]
    fn snow_pile_gate_village_vs_snow_biomes_deviation() {
        // Supervisor finding, pinned: vanilla
        // pile_snow is village-only; production's
        // SNOW_BIOMES column gate is a documented
        // deviation. The gate is an explicit
        // parameter, so a caller must name which
        // one authorised the pile -- and only the
        // village variant may call itself vanilla,
        // whatever the verdict.
        for (gate, allows, vanilla) in [
            (SnowPileGate::Village { in_village: true },
             true, true),
            (SnowPileGate::Village { in_village: false },
             false, true),
            (SnowPileGate::SnowBiomesDeviation {
                 column_in_snow_biomes: true },
             true, false),
            (SnowPileGate::SnowBiomesDeviation {
                 column_in_snow_biomes: false },
             false, false),
        ] {
            assert_eq!(gate.allows(), allows, "{gate:?}");
            assert_eq!(gate.is_vanilla_gate(), vanilla,
                       "{gate:?}");
        }
        // Rejected, either gate: Ok(None), zero RNG
        // consumed, block never read -- a snowy
        // biome outside a village and a village
        // verdict of false both place nothing, and
        // neither rejection perturbs the stream
        // the next feature draws from.
        for gate in [
            SnowPileGate::Village { in_village: false },
            SnowPileGate::SnowBiomesDeviation {
                column_in_snow_biomes: false },
        ] {
            let reads = std::cell::Cell::new(0usize);
            let mut rng = LegacyRandom::new(42);
            assert_eq!(
                horizon_snow_pile_cells_gated(
                    (0, 64, 0), gate, &mut rng,
                    |x, y, z| {
                        reads.set(reads.get() + 1);
                        flat(x, y, z)
                    },
                )
                .unwrap(),
                None,
                "{gate:?} rejected gate placed",
            );
            assert_eq!(reads.get(), 0, "{gate:?} read block");
            assert_eq!(
                rng.next_long(),
                LegacyRandom::new(42).next_long(),
                "{gate:?} consumed RNG",
            );
        }
        // Accepted, either gate: exactly the
        // ungated preset -- same cells, same
        // post-call stream. Gate provenance is
        // placement only; it must not change the
        // pile body, state or layering, so the
        // deviation cannot hide in the cells.
        let mut expect_rng = LegacyRandom::new(42);
        let expect = horizon_snow_pile_cells(
            (0, 64, 0), &mut expect_rng, flat)
            .unwrap();
        assert!(!expect.cells.is_empty());
        for gate in [
            SnowPileGate::Village { in_village: true },
            SnowPileGate::SnowBiomesDeviation {
                column_in_snow_biomes: true },
        ] {
            let mut rng = LegacyRandom::new(42);
            let out = horizon_snow_pile_cells_gated(
                (0, 64, 0), gate, &mut rng, flat)
                .unwrap()
                .expect("accepted gate must attempt");
            assert_eq!(out, expect, "{gate:?} body drift");
            assert_eq!(rng.next_long(),
                       expect_rng.clone().next_long(),
                       "{gate:?} stream drift");
            for cell in &out.cells {
                assert_eq!(cell.name, "snow_layer");
                assert_eq!(cell.pos.1, 64, "{cell:?}");
                assert!(cell.properties
                    .contains(&("layers", "1")), "{cell:?}");
            }
        }
    }

    #[test]
    fn java_snow_name_still_decode_errors() {
        // Palette has snow_layer/snow_block, not Java
        // snow: the generic name must error (before any
        // RNG draw), which is why the preset uses
        // snow_layer. If features.rs gains a snow alias,
        // this test failing is the signal to revisit.
        let mut rng = LegacyRandom::new(99);
        assert!(horizon_block_pile_cells(
            "snow",
            (0, 64, 0),
            &mut rng,
            flat,
        )
        .is_err());
        assert_eq!(
            rng.next_long(),
            LegacyRandom::new(99).next_long()
        );
    }

    #[test]
    fn bedrock_pile_stamp_contract() {
        assert_eq!(
            bedrock_pile_block("melon"),
            Some("minecraft:melon_block")
        );
        assert_eq!(bedrock_pile_block("stone"), None);
        assert_eq!(bedrock_pile_block("snow"), None);
        // layers 1..=8 -> height 0..=7, clamped outside.
        for (layers, height) in
            [("1", "0"), ("2", "1"), ("8", "7"), ("9", "7"),
             ("0", "0")]
        {
            assert_eq!(
                bedrock_pile_cell(
                    "snow_layer", &[("layers", layers)]),
                Some(("minecraft:snow_layer",
                      vec![("covered_bit".into(),
                            "0".into()),
                           ("height".into(),
                            height.into())]))
            );
        }
        assert_eq!(
            bedrock_pile_cell("hay_block", &[("axis", "x")]),
            Some(("minecraft:hay_block",
                  vec![("pillar_axis".into(), "x".into())]))
        );
        assert_eq!(
            bedrock_pile_cell("melon", &[]),
            Some(("minecraft:melon_block", vec![]))
        );
    }

    #[test]
    fn bedrock_pile_cell_name_aware_contract() {
        // Melon: id only, stray states dropped.
        assert_eq!(
            bedrock_pile_cell("melon", &[("axis", "x")]),
            Some(("minecraft:melon_block", vec![]))
        );
        // Hay: axis preserved, missing/invalid -> y,
        // snow states never leak onto hay.
        for (props, axis) in [
            (vec![("axis", "x")], "x"),
            (vec![("axis", "z")], "z"),
            (vec![], "y"),
            (vec![("axis", "w")], "y"),
            (vec![("layers", "8")], "y"),
        ] {
            assert_eq!(
                bedrock_pile_cell("hay_block", &props),
                Some(("minecraft:hay_block",
                      vec![("pillar_axis".into(), axis.into())])),
                "{props:?}"
            );
        }
        // Snow: height=layers-1 + covered_bit=0; axis
        // dropped; missing/bad layers -> height 0.
        for (props, height) in [
            (vec![("layers", "1")], "0"),
            (vec![("layers", "8"), ("axis", "x")], "7"),
            (vec![], "0"),
            (vec![("layers", "junk")], "0"),
        ] {
            assert_eq!(
                bedrock_pile_cell("snow_layer", &props),
                Some(("minecraft:snow_layer",
                      vec![("covered_bit".into(), "0".into()),
                           ("height".into(), height.into())])),
                "{props:?}"
            );
        }
        // Non-pile names (incl. Java snow) stamp nothing.
        assert_eq!(bedrock_pile_cell("snow", &[]), None);
        assert_eq!(bedrock_pile_cell("stone", &[]), None);
        assert_eq!(bedrock_pile_cell("", &[]), None);
    }

    #[test]
    fn hay_and_snow_piles_stamp_every_cell() {
        // End-to-end contract: every generated hay/snow
        // cell maps through bedrock_pile_cell to a valid
        // Bedrock id+states with no Java state names.
        let hay = horizon_hay_pile_cells(
            (0, 64, 0), &mut LegacyRandom::new(123), flat,
        ).unwrap();
        assert!(!hay.cells.is_empty());
        for cell in &hay.final_cells() {
            let (id, states) =
                bedrock_pile_cell(cell.name, &cell.properties)
                    .expect("hay cell stamps");
            assert_eq!(id, "minecraft:hay_block");
            assert_eq!(states,
                vec![("pillar_axis".into(), "y".into())]);
        }
        let snow = horizon_snow_pile_cells(
            (0, 64, 0), &mut LegacyRandom::new(123), flat,
        ).unwrap();
        assert!(!snow.cells.is_empty());
        for cell in &snow.final_cells() {
            let (id, states) =
                bedrock_pile_cell(cell.name, &cell.properties)
                    .expect("snow cell stamps");
            assert_eq!(id, "minecraft:snow_layer");
            assert!(states.iter().all(|(k, _)| k != "layers"));
            assert_eq!(states,
                vec![("covered_bit".into(), "0".into()),
                     ("height".into(), "0".into())]);
        }
    }

    #[test]
    fn presets_equal_generic_entry() {
        // Production runs all three presets; pin
        // preset == shared generic body at its state
        // (cells, placed, stream) so they never drift.
        for (state, preset) in [
            ("melon", horizon_melon_pile_cells as
                fn((i32, i32, i32), &mut LegacyRandom,
                   fn(i32, i32, i32) -> Option<&'static str>)
                -> Result<HorizonFeatureOutcome, String>),
            ("hay_block", horizon_hay_pile_cells),
            ("snow_layer", horizon_snow_pile_cells),
        ] {
            let mut a_rng = LegacyRandom::new(42);
            let a = preset((0, 64, 0), &mut a_rng, flat)
                .unwrap();
            let mut b_rng = LegacyRandom::new(42);
            let b = horizon_block_pile_cells(
                state, (0, 64, 0), &mut b_rng, flat)
                .unwrap();
            assert_eq!(a.placed, b.placed, "{state}");
            assert_eq!(a.cells, b.cells, "{state}");
            assert_eq!(a_rng.next_long(), b_rng.next_long(),
                       "{state} stream");
            assert!(!a.cells.is_empty(), "{state}");
        }
    }

    #[test]
    fn prefixed_names_and_duplicate_properties() {
        // Prefixed spellings stamp identically to short
        // names (generic stamp would otherwise pass
        // minecraft:melon / snow layers through).
        for (prefixed, short) in [
            ("minecraft:melon", "melon"),
            ("minecraft:hay_block", "hay_block"),
            ("minecraft:snow_layer", "snow_layer"),
        ] {
            assert_eq!(
                bedrock_pile_block(prefixed),
                bedrock_pile_block(short)
            );
            assert_eq!(
                bedrock_pile_cell(prefixed, &[("axis", "z"),
                                              ("layers", "3")]),
                bedrock_pile_cell(short, &[("axis", "z"),
                                           ("layers", "3")]),
                "{prefixed}"
            );
        }
        assert_eq!(bedrock_pile_block("minecraft:snow"), None);
        assert_eq!(bedrock_pile_cell("minecraft:stone", &[]), None);
        // Duplicated keys: last wins, exactly one
        // state each; invalid last axis -> y; unknown
        // keys dropped, never stamped.
        assert_eq!(
            bedrock_pile_cell("hay_block",
                              &[("axis", "x"), ("axis", "w")]),
            Some(("minecraft:hay_block",
                  vec![("pillar_axis".into(), "y".into())]))
        );
        assert_eq!(
            bedrock_pile_cell("hay_block",
                              &[("axis", "x"), ("axis", "z")]),
            Some(("minecraft:hay_block",
                  vec![("pillar_axis".into(), "z".into())]))
        );
        assert_eq!(
            bedrock_pile_cell("snow_layer",
                              &[("layers", "8"),
                                ("layers", "2")]),
            Some(("minecraft:snow_layer",
                  vec![("covered_bit".into(), "0".into()),
                       ("height".into(), "1".into())]))
        );
        assert_eq!(
            bedrock_pile_cell("melon",
                              &[("foo", "1"), ("foo", "2")]),
            Some(("minecraft:melon_block", vec![]))
        );
    }

    #[test]
    fn air_variants_and_prefixed_support_equal_flat() {
        // Horizon air set is air/cave_air/void_air and
        // the reader strips `minecraft:` (features.rs
        // veg_state_id): same seed must give the exact
        // flat-ground cells and stream, not just a
        // similar pile.
        let mut want_rng = LegacyRandom::new(42);
        let want = horizon_melon_pile_cells(
            (0, 64, 0), &mut want_rng, flat).unwrap();
        assert!(!want.cells.is_empty());
        for air in ["cave_air", "void_air"] {
            let mut rng = LegacyRandom::new(42);
            let out = horizon_melon_pile_cells(
                (0, 64, 0), &mut rng,
                |_, y, _| match y {
                    ..=63 => Some("grass_block"),
                    64 => Some(air),
                    _ => None,
                },
            ).unwrap();
            assert_eq!(out.cells, want.cells, "{air}");
            assert_eq!(rng.next_long(), want_rng.next_long(),
                       "{air} stream");
            // Re-seed the reference stream check: both
            // consumed identically, compare fresh pairs
            // next iteration via want_rng clone state.
            want_rng = LegacyRandom::new(42);
            let _ = horizon_melon_pile_cells(
                (0, 64, 0), &mut want_rng, flat).unwrap();
        }
        let mut rng = LegacyRandom::new(42);
        let out = horizon_melon_pile_cells(
            (0, 64, 0), &mut rng,
            |_, y, _| {
                if y <= 63 {
                    Some("minecraft:grass_block")
                } else {
                    None
                }
            },
        ).unwrap();
        assert_eq!(out.cells, want.cells, "prefixed support");
        assert_eq!(rng.next_long(), want_rng.next_long(),
                   "prefixed stream");
    }

    #[test]
    fn non_sturdy_support_places_nothing() {
        // Water / plant / snow-layer support is not
        // sturdy (Bedrock `snow` is the full block and
        // IS sturdy -- pinned in
        // `snow_eight_layers_sturdy_fewer_not`), so
        // every candidate refuses and the upper layer
        // has no lower pile to stand on.
        for support in
            ["water", "short_grass", "snow_layer"]
        {
            let out = horizon_melon_pile_cells(
                (0, 64, 0),
                &mut LegacyRandom::new(42),
                |_, y, _| match y {
                    ..=62 => Some("grass_block"),
                    63 => Some(support),
                    _ => None,
                },
            ).unwrap();
            assert!(out.placed, "{support}");
            assert!(out.cells.is_empty(),
                    "{support}: {:?}", out.cells);
        }
    }

    #[test]
    fn name_only_sturdy_remap_and_limits() {
        // Palette-absent non-sturdy supports used to
        // read as sturdy stone in the adapter, so a
        // pile floated on a door/carpet/torch/...;
        // the reader remap must refuse every one
        // (prefixed spelling included), while the
        // same name in the candidate layer still
        // blocks placement (sentinel is non-air).
        for support in [
            "oak_door", "minecraft:oak_door",
            "white_carpet", "carpet", "torch",
            "oak_button", "oak_pressure_plate",
            "rail", "powered_rail", "ladder", "bed",
            "leaves", "leaves2", "oak_fence_gate",
            "glass_pane", "iron_bars", "flower_pot",
            "potted_oak_sapling", "wheat", "bell",
            "oak_wall_sign", "skeleton_skull",
            // is_non_sturdy palette-absent remainder:
            // these read as sturdy stone before the
            // remap completed the mirror.
            "campfire", "minecraft:soul_campfire",
            "calibrated_sculk_sensor", "frogspawn",
            "nether_portal", "portal", "end_portal",
            "end_gateway", "light_block",
            "structure_void", "candle_cake",
            "red_candle_cake",
            // Java variant families (suffix remap):
            // only the Bedrock base names banner /
            // bed / standing_sign / torch were listed
            // above, so these fell through to sturdy
            // stone; amethyst buds are force-solid in
            // the palette. All must refuse support
            // (and block the candidate layer).
            "white_banner", "white_bed", "oak_sign",
            "wall_torch", "small_amethyst_bud",
        ] {
            let out = horizon_melon_pile_cells(
                (0, 64, 0),
                &mut LegacyRandom::new(42),
                |_, y, _| match y {
                    ..=62 => Some("grass_block"),
                    63 => Some(support),
                    _ => None,
                },
            ).unwrap();
            assert!(out.placed, "{support}");
            assert!(out.cells.is_empty(),
                    "{support}: {:?}", out.cells);
            // Candidate layer occupied by the same
            // non-sturdy block over sturdy ground:
            // nothing places through it either.
            let out = horizon_melon_pile_cells(
                (0, 64, 0),
                &mut LegacyRandom::new(42),
                |_, y, _| match y {
                    ..=63 => Some("grass_block"),
                    64 => Some(support),
                    _ => None,
                },
            ).unwrap();
            assert!(out.cells.is_empty(),
                    "candidate {support}: {:?}", out.cells);
        }
        // Known-sturdy control, pinned exactly
        // (same cells AND stream as flat support).
        // Trapdoor/slab/stairs/unknown refusing
        // support is pinned in
        // `sturdy_classification_tests` below.
        let mut want_rng = LegacyRandom::new(42);
        let want = horizon_melon_pile_cells(
            (0, 64, 0), &mut want_rng, flat).unwrap();
        assert!(!want.cells.is_empty());
        for support in ["grass_block"] {
            let mut rng = LegacyRandom::new(42);
            let out = horizon_melon_pile_cells(
                (0, 64, 0), &mut rng,
                |_, y, _| {
                    if y <= 63 { Some(support) }
                    else { None }
                },
            ).unwrap();
            assert_eq!(out.cells, want.cells, "{support}");
            assert_eq!(rng.next_long(), want_rng.next_long(),
                       "{support} stream");
            want_rng = LegacyRandom::new(42);
            let _ = horizon_melon_pile_cells(
                (0, 64, 0), &mut want_rng, flat).unwrap();
        }
        // Leaves are the adapter's own exclusion:
        // palette oak_leaves support refuses, like
        // the remapped plain Bedrock spellings.
        let out = horizon_melon_pile_cells(
            (0, 64, 0),
            &mut LegacyRandom::new(42),
            |_, y, _| match y {
                ..=62 => Some("grass_block"),
                63 => Some("oak_leaves"),
                _ => None,
            },
        ).unwrap();
        assert!(out.cells.is_empty(), "{:?}", out.cells);
        // grass_path canonicalises to dirt_path
        // here, so it coin-flips identically —
        // not sturdy, not refused (exact cells and
        // stream, not just a subset).
        let mut a_rng = LegacyRandom::new(42);
        let a = horizon_melon_pile_cells(
            (0, 64, 0), &mut a_rng,
            |_, y, _| {
                if y <= 63 { Some("dirt_path") }
                else { None }
            },
        ).unwrap();
        let mut b_rng = LegacyRandom::new(42);
        let b = horizon_melon_pile_cells(
            (0, 64, 0), &mut b_rng,
            |_, y, _| {
                if y <= 63 { Some("grass_path") }
                else { None }
            },
        ).unwrap();
        assert_eq!(a.cells, b.cells, "grass_path coin flip");
        assert_eq!(a_rng.next_long(), b_rng.next_long(),
                   "grass_path stream");
        // Melon audit (see pile_reader_name): the
        // stem is a non-sturdy crop — support
        // refuses, candidate layer blocks — while
        // the fruit (`melon` / Bedrock
        // `melon_block`, prefixed or not) is a
        // sturdy full cube the adapter aliases to
        // palette `melon`: support must give the
        // exact flat-ground cells and stream, and
        // a fruit in the candidate layer blocks
        // that layer but still supports the upper
        // one (no lower cell may stamp through it).
        for stem in ["melon_stem", "minecraft:melon_stem"] {
            let out = horizon_melon_pile_cells(
                (0, 64, 0),
                &mut LegacyRandom::new(42),
                |_, y, _| match y {
                    ..=62 => Some("grass_block"),
                    63 => Some(stem),
                    _ => None,
                },
            ).unwrap();
            assert!(out.placed, "{stem}");
            assert!(out.cells.is_empty(),
                    "{stem} support: {:?}", out.cells);
            let out = horizon_melon_pile_cells(
                (0, 64, 0),
                &mut LegacyRandom::new(42),
                |_, y, _| match y {
                    ..=63 => Some("grass_block"),
                    64 => Some(stem),
                    _ => None,
                },
            ).unwrap();
            assert!(out.cells.is_empty(),
                    "candidate {stem}: {:?}", out.cells);
        }
        for fruit in
            ["melon", "melon_block", "minecraft:melon_block"]
        {
            let mut rng = LegacyRandom::new(42);
            let out = horizon_melon_pile_cells(
                (0, 64, 0), &mut rng,
                |_, y, _| {
                    if y <= 63 { Some(fruit) } else { None }
                },
            ).unwrap();
            assert_eq!(out.cells, want.cells,
                       "{fruit} sturdy support");
            let mut flat_rng = LegacyRandom::new(42);
            let _ = horizon_melon_pile_cells(
                (0, 64, 0), &mut flat_rng, flat).unwrap();
            assert_eq!(rng.next_long(), flat_rng.next_long(),
                       "{fruit} stream");
            let out = horizon_melon_pile_cells(
                (0, 64, 0),
                &mut LegacyRandom::new(42),
                |_, y, _| match y {
                    ..=63 => Some("grass_block"),
                    64 => Some(fruit),
                    _ => None,
                },
            ).unwrap();
            assert!(out.cells.iter().all(|c| c.pos.1 == 65),
                    "candidate {fruit}: {:?}", out.cells);
        }
    }

    #[test]
    fn stepped_terrain_lower_only_on_support() {
        // Support top at y=63 for x<0, y=62 for x>=0:
        // lower cells only where the cell below the
        // origin layer is the sturdy top (x<0); on
        // the low side the below cell is air. Upper
        // cells only on a lower melon.
        let mut total = 0usize;
        for seed in 0..16 {
            let out = horizon_melon_pile_cells(
                (0, 64, 0),
                &mut LegacyRandom::new(seed),
                |x, y, _| {
                    let top = if x < 0 { 63 } else { 62 };
                    if y <= top {
                        Some("grass_block")
                    } else {
                        None
                    }
                },
            ).unwrap();
            total += out.cells.len();
            let lower: Vec<(i32, i32)> = out.cells.iter()
                .filter(|c| c.pos.1 == 64)
                .map(|c| (c.pos.0, c.pos.2)).collect();
            for cell in &out.cells {
                assert!(cell.pos.0 < 0,
                        "seed {seed} pile on low side {cell:?}");
                if cell.pos.1 == 65 {
                    assert!(lower.contains(
                        &(cell.pos.0, cell.pos.2)),
                        "seed {seed} floating {cell:?}");
                }
            }
        }
        assert!(total > 0, "no stepped pile in 16 seeds");
    }

    #[test]
    fn bedrock_state_names_decode_error_without_rng() {
        // Generic state is a Java palette name:
        // Bedrock spellings and slash names are not
        // palette blocks, decode-error before draws.
        let mut rng = LegacyRandom::new(99);
        for state in ["melon_block", "grass_path", "a/b"] {
            assert!(horizon_block_pile_cells(
                state, (0, 64, 0), &mut rng, flat)
                .is_err(), "{state}");
        }
        assert_eq!(
            rng.next_long(),
            LegacyRandom::new(99).next_long()
        );
    }

    #[test]
    fn stamp_key_collisions_overflow_and_name_cap() {
        // Hay Java key present: it wins over its
        // already-Bedrock twin in either order, so the
        // mapped state is the only occurrence (no
        // duplicate-state stamp). Snow is the opposite
        // (below): existing height/cover is preserved.
        for props in [
            vec![("axis", "x"), ("pillar_axis", "z")],
            vec![("pillar_axis", "z"), ("axis", "x")],
        ] {
            assert_eq!(
                bedrock_pile_cell("hay_block", &props),
                Some(("minecraft:hay_block",
                      vec![("pillar_axis".into(),
                            "x".into())])),
                "{props:?}"
            );
        }
        // Snow mixed Java+Bedrock cell (either order):
        // the existing covered, taller Bedrock cell is
        // preserved, never hijacked back to the pile
        // form (covered 0, height layers-1 = 1).
        for props in [
            vec![("layers", "2"), ("height", "5"),
                 ("covered_bit", "1")],
            vec![("height", "5"), ("covered_bit", "1"),
                 ("layers", "2")],
        ] {
            assert_eq!(
                bedrock_pile_cell("snow_layer", &props),
                Some(("minecraft:snow_layer",
                      vec![("covered_bit".into(),
                            "1".into()),
                           ("height".into(),
                            "5".into())])),
                "{props:?}"
            );
        }
        // Java key ABSENT: existing Bedrock states are
        // preserved, not hijacked back to pile
        // defaults (another feature may have stamped
        // this cell in Bedrock form already).
        for (props, axis) in [
            (vec![("pillar_axis", "z")], "z"),
            (vec![("pillar_axis", "x")], "x"),
            (vec![("pillar_axis", "w")], "y"),
            // Duplicated Bedrock key: last wins.
            (vec![("pillar_axis", "z"),
                  ("pillar_axis", "x")], "x"),
            // Java present but invalid still wins:
            // fallback y, Bedrock twin not preserved.
            (vec![("axis", "w"),
                  ("pillar_axis", "z")], "y"),
        ] {
            assert_eq!(
                bedrock_pile_cell("hay_block", &props),
                Some(("minecraft:hay_block",
                      vec![("pillar_axis".into(),
                            axis.into())])),
                "{props:?}"
            );
        }
        for (props, covered, height) in [
            (vec![("height", "5"),
                  ("covered_bit", "1")], "1", "5"),
            (vec![("height", "3")], "0", "3"),
            (vec![("covered_bit", "1")], "1", "0"),
            (vec![("height", "99"),
                  ("covered_bit", "0")], "0", "7"),
            (vec![("height", "-3")], "0", "0"),
            (vec![("height", "junk"),
                  ("covered_bit", "junk")], "0", "0"),
            (vec![("height",
                   "99999999999999999999999")], "0", "7"),
            // Junk Java layers must not erase an
            // existing covered Bedrock cell either.
            (vec![("layers", "junk"),
                  ("height", "5"),
                  ("covered_bit", "1")], "1", "5"),
        ] {
            assert_eq!(
                bedrock_pile_cell("snow_layer", &props),
                Some(("minecraft:snow_layer",
                      vec![("covered_bit".into(),
                            covered.into()),
                           ("height".into(),
                            height.into())])),
                "{props:?}"
            );
        }
        // Overflow layer counts clamp by sign, junk = 1.
        for (layers, height) in [
            ("99999999999999999999999", "7"),
            ("-99999999999999999999999", "0"),
            ("junk", "0"),
        ] {
            assert_eq!(
                bedrock_pile_cell(
                    "snow_layer", &[("layers", layers)]),
                Some(("minecraft:snow_layer",
                      vec![("covered_bit".into(), "0".into()),
                           ("height".into(), height.into())])),
                "{layers}"
            );
        }
        // Over-long names error before any RNG draw.
        let long = "a".repeat(257);
        assert!(block_pile_feature_json(&long).is_err());
        assert!(block_pile_feature_json(&"a".repeat(256))
            .is_ok());
        // i32-edge origin: dispatcher margin rejects
        // before placement, stream intact.
        let mut rng = LegacyRandom::new(99);
        assert!(horizon_melon_pile_cells(
            (i32::MAX, 64, 0), &mut rng, flat).is_err());
        assert_eq!(
            rng.next_long(),
            LegacyRandom::new(99).next_long()
        );
    }

    #[test]
    fn stamp_preservation_roundtrip_and_cross_block() {
        // Round-trip: a stamp fed back through the
        // pile arm (prefixed Bedrock id + its own
        // states, as the generic stamp would see a
        // cell another feature already stamped) is
        // preserved verbatim for hay/snow, never
        // reset to pile defaults.
        for (name, props) in [
            ("hay_block", vec![("pillar_axis", "z")]),
            ("hay_block", vec![("pillar_axis", "x")]),
            ("snow_layer", vec![("covered_bit", "1"),
                                ("height", "5")]),
            ("snow_layer", vec![("covered_bit", "0"),
                                ("height", "7")]),
            ("snow_layer", vec![("covered_bit", "1"),
                                ("height", "0")]),
        ] {
            let (id, states) =
                bedrock_pile_cell(name, &props).unwrap();
            let back: Vec<(&str, &str)> = states.iter()
                .map(|(k, v)| (k.as_str(), v.as_str()))
                .collect();
            assert_eq!(
                bedrock_pile_cell(id, &back),
                Some((id, states.clone())),
                "{name} {props:?} round-trip");
            // Prefixed Java spelling preserves too.
            let prefixed = format!("minecraft:{name}");
            assert_eq!(
                bedrock_pile_cell(&prefixed, &props),
                bedrock_pile_cell(name, &props),
                "{prefixed} {props:?}");
        }
        // Melon in Bedrock form is intercepted too:
        // `minecraft:melon_block` is a pile name, so
        // the arm stamps it stateless (stray states
        // dropped) instead of letting the generic
        // stamp pass it through verbatim.
        assert_eq!(
            bedrock_pile_cell("minecraft:melon_block", &[]),
            Some(("minecraft:melon_block", vec![])));
        // Cross-block Bedrock states never leak:
        // hay ignores snow states, snow ignores
        // pillar_axis, melon drops everything.
        assert_eq!(
            bedrock_pile_cell("hay_block",
                &[("height", "5"), ("covered_bit", "1")]),
            Some(("minecraft:hay_block",
                  vec![("pillar_axis".into(), "y".into())])));
        assert_eq!(
            bedrock_pile_cell("snow_layer",
                              &[("pillar_axis", "z")]),
            Some(("minecraft:snow_layer",
                  vec![("covered_bit".into(), "0".into()),
                       ("height".into(), "0".into())])));
        assert_eq!(
            bedrock_pile_cell("melon",
                &[("pillar_axis", "z"), ("height", "5"),
                  ("covered_bit", "1")]),
            Some(("minecraft:melon_block", vec![])));
        // Duplicated Bedrock keys: last wins for
        // both snow states, exactly one each out.
        assert_eq!(
            bedrock_pile_cell("snow_layer",
                &[("covered_bit", "1"), ("height", "5"),
                  ("covered_bit", "0"), ("height", "2")]),
            Some(("minecraft:snow_layer",
                  vec![("covered_bit".into(), "0".into()),
                       ("height".into(), "2".into())])));
        // Only exact "1" is covered; case/space junk
        // is never a valid preserved state.
        for covered in ["true", "01", "2", " 1", ""] {
            assert_eq!(
                bedrock_pile_cell("snow_layer",
                                  &[("covered_bit", covered)]),
                Some(("minecraft:snow_layer",
                      vec![("covered_bit".into(), "0".into()),
                           ("height".into(), "0".into())])),
                "covered_bit={covered:?}");
        }
        for (name, props, want) in [
            ("hay_block", vec![("pillar_axis", "X")], "y"),
            ("hay_block", vec![("axis", " x")], "y"),
            ("hay_block", vec![("pillar_axis", " z")], "y"),
        ] {
            assert_eq!(
                bedrock_pile_cell(name, &props),
                Some(("minecraft:hay_block",
                      vec![("pillar_axis".into(),
                            want.into())])),
                "{props:?}");
        }
        // Numeric spellings parse as numbers (sign,
        // leading zeros); spaced junk does not.
        for (props, height) in [
            (vec![("height", "+5")], "5"),
            (vec![("height", "007")], "7"),
            (vec![("height", " 5")], "0"),
            (vec![("layers", "08")], "7"),
            (vec![("layers", "+2")], "1"),
            (vec![("layers", " 2")], "0"),
        ] {
            assert_eq!(
                bedrock_pile_cell("snow_layer", &props),
                Some(("minecraft:snow_layer",
                      vec![("covered_bit".into(), "0".into()),
                           ("height".into(),
                            height.into())])),
                "{props:?}");
        }
    }

    #[test]
    fn snow_layers_1_to_8_and_covered_cell_preserved() {
        // Every vanilla layer count: fresh pile cell
        // stamps height = layers - 1, covered_bit = 0.
        for layers in 1..=8i64 {
            let layers_s = layers.to_string();
            let height_s = (layers - 1).to_string();
            assert_eq!(
                bedrock_pile_cell(
                    "snow_layer", &[("layers", &layers_s)]),
                Some(("minecraft:snow_layer",
                      vec![("covered_bit".into(),
                            "0".into()),
                           ("height".into(), height_s)])),
                "layers={layers}"
            );
            // Covered cell: an existing covered Bedrock
            // cell merged with any pile `layers` value
            // keeps its cover and is never shrunk below
            // either representation's height.
            assert_eq!(
                bedrock_pile_cell(
                    "snow_layer",
                    &[("layers", &layers_s),
                      ("covered_bit", "1"),
                      ("height", "5")]),
                Some(("minecraft:snow_layer",
                      vec![("covered_bit".into(),
                            "1".into()),
                           ("height".into(),
                            (layers - 1).max(5)
                                .to_string())])),
                "covered layers={layers}"
            );
        }
        // Height preservation without cover: existing
        // taller height survives a thin pile cell, and
        // a taller pile cell is not shrunk to a stale
        // shorter height; junk on either side erases
        // neither.
        for (props, height) in [
            (vec![("layers", "1"), ("height", "7")], "7"),
            (vec![("layers", "8"), ("height", "0")], "7"),
            (vec![("layers", "junk"),
                  ("height", "3")], "3"),
            (vec![("layers", "4"),
                  ("height", "junk")], "3"),
            (vec![("covered_bit", "1")], "0"),
        ] {
            let covered =
                if props.contains(&("covered_bit", "1")) {
                    "1"
                } else {
                    "0"
                };
            assert_eq!(
                bedrock_pile_cell("snow_layer", &props),
                Some(("minecraft:snow_layer",
                      vec![("covered_bit".into(),
                            covered.into()),
                           ("height".into(),
                            height.into())])),
                "{props:?}"
            );
        }
        // Covered round-trip through the prefixed
        // Bedrock id is verbatim.
        let (id, states) = bedrock_pile_cell(
            "snow_layer",
            &[("layers", "1"), ("covered_bit", "1"),
              ("height", "6")],
        )
        .unwrap();
        let back: Vec<(&str, &str)> = states
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        assert_eq!(
            bedrock_pile_cell(id, &back),
            Some((id, states))
        );
    }

    #[test]
    fn pile_name_and_state_keys_match_exactly() {
        // Regression pin: only one optional exact
        // `minecraft:` prefix is stripped, and name /
        // state-key matching is case- and space-exact.
        // Near-miss names must fall through to the
        // generic stamp (None), never be claimed as a
        // pile cell with default states.
        for name in [
            "minecraft:minecraft:hay_block",
            "foo:hay_block",
            "HAY_BLOCK",
            "Minecraft:hay_block",
            "hay_block ",
            " hay_block",
            "minecraft:",
            "minecraft:melon_block ",
            "SNOW_LAYER",
        ] {
            assert_eq!(
                bedrock_pile_cell(name, &[]),
                None,
                "{name:?} must not match a pile name"
            );
        }
        // Mis-cased / padded state keys are unknown
        // keys: dropped, so each block stamps its
        // exact-key default instead of the near-miss
        // value.
        assert_eq!(
            bedrock_pile_cell(
                "hay_block",
                &[("Axis", "z"), ("PILLAR_AXIS", "x"),
                  ("axis ", "z")],
            ),
            Some(("minecraft:hay_block",
                  vec![("pillar_axis".into(),
                        "y".into())]))
        );
        assert_eq!(
            bedrock_pile_cell(
                "snow_layer",
                &[("LAYERS", "8"), ("Height", "7"),
                  ("Covered_bit", "1"),
                  ("covered_bit ", "1")],
            ),
            Some(("minecraft:snow_layer",
                  vec![("covered_bit".into(),
                        "0".into()),
                       ("height".into(), "0".into())]))
        );
        // The exact spellings still match, so the
        // near-miss rejection above is exactness, not
        // a broken arm.
        assert_eq!(
            bedrock_pile_cell(
                "minecraft:hay_block", &[("axis", "z")]),
            Some(("minecraft:hay_block",
                  vec![("pillar_axis".into(),
                        "z".into())]))
        );
        assert_eq!(
            bedrock_pile_cell(
                "minecraft:snow_layer",
                &[("layers", "8"), ("covered_bit", "1")],
            ),
            Some(("minecraft:snow_layer",
                  vec![("covered_bit".into(),
                        "1".into()),
                       ("height".into(), "7".into())]))
        );
    }

    #[test]
    fn melon_attempt_origin_matches_bds_distribution() {
        // BDS jungle_after_surface_melon_feature:
        // x/z uniform [0,16] (17 values, offset 16
        // spills), y uniform [0, heightmap*2], no
        // y == surface gate, no soil input at all.
        // Exact stream: x draw, z draw, y draw.
        let mut rng = LegacyRandom::new(42);
        let origin =
            melon_attempt_origin(2, -1, &mut rng, |_, _| 63)
                .expect("heightmap 64 inverts nothing");
        let mut expect = LegacyRandom::new(42);
        let expect_x = 32 + expect.next_int_bound_panic(17);
        let expect_z = -16 + expect.next_int_bound_panic(17);
        let expect_y = expect.next_int_bound_panic(2 * 64 + 1);
        assert_eq!(origin, (expect_x, expect_y, expect_z));
        assert_eq!(rng.next_long(), expect.next_long());
        // Exact distribution over seeds 0..512
        // (Java LCG simulated independently):
        // every one of the 17 x and 17 z offsets
        // occurs, offset 16 spills on BOTH axes
        // (34 x / 30 z, not merely one of them),
        // and y covers the whole [0, 128] extent
        // (all 129 values, endpoints included)
        // split 251 below / 4 at / 257 above the
        // surface 64. The old saw-spill/saw-below/
        // saw-above booleans passed under a
        // clamped offset, a swapped x/z draw, or
        // a y extent shrunk around the surface;
        // exact per-offset counts fail all three.
        let (mut xs, mut zs) =
            ([0usize; 17], [0usize; 17]);
        let (mut below, mut at, mut above) =
            (0usize, 0usize, 0usize);
        let mut ys = [false; 129];
        for seed in 0..512 {
            let (x, y, z) = melon_attempt_origin(
                2, -1, &mut LegacyRandom::new(seed), |_, _| 63,
            ).unwrap();
            assert!((32..=48).contains(&x), "x {x}");
            assert!((-16..=0).contains(&z), "z {z}");
            assert!((0..=128).contains(&y), "y {y}");
            xs[(x - 32) as usize] += 1;
            zs[(z + 16) as usize] += 1;
            ys[y as usize] = true;
            match y.cmp(&64) {
                std::cmp::Ordering::Less => below += 1,
                std::cmp::Ordering::Equal => at += 1,
                std::cmp::Ordering::Greater => above += 1,
            }
        }
        assert_eq!(
            xs,
            [26, 33, 28, 30, 31, 28, 33, 28, 31,
             31, 28, 33, 28, 31, 31, 28, 34],
            "melon origin exact counts drifted (x)");
        assert_eq!(
            zs,
            [34, 30, 28, 29, 33, 28, 29, 32, 28,
             30, 33, 33, 29, 27, 32, 27, 30],
            "melon origin exact counts drifted (z)");
        assert_eq!(
            (below, at, above), (251, 4, 257),
            "melon origin y split drifted");
        assert!(ys.iter().all(|seen| *seen),
                "melon y extent not fully covered");
        // Heightmap 0: y extent [0,0]. Top below
        // y=0 inverts the extent: no attempt.
        assert_eq!(
            melon_attempt_origin(
                0, 0, &mut LegacyRandom::new(1), |_, _| -1)
                .map(|o| o.1),
            Some(0));
        assert_eq!(
            melon_attempt_origin(
                0, 0, &mut LegacyRandom::new(1), |_, _| -2),
            None);
    }

    #[test]
    fn melon_heightmap_y_scales_covers_and_is_uniform() {
        // y ~ uniform [0, 2*heightmap] where
        // heightmap = top + 1 (first air), so the
        // bound is 2*(top + 1) + 1 values. Small
        // extents are covered exhaustively: an
        // off-by-one either way (bound 2*heightmap,
        // or 2*top + 1 forgetting the +1) makes
        // the top value(s) unreachable and fails
        // the every-value-seen assert, and a bound
        // one too large escapes the range assert.
        for (top, max_y) in
            [(-1, 0), (0, 2), (1, 4), (2, 6), (4, 10)]
        {
            let mut counts =
                vec![0usize; (max_y + 1) as usize];
            for i in 0..8192i64 {
                let seed = i.wrapping_mul(2_654_435_761);
                let (_, y, _) = melon_attempt_origin(
                    0, 0, &mut LegacyRandom::new(seed),
                    |_, _| top,
                ).unwrap();
                assert!((0..=max_y).contains(&y),
                        "top {top} y {y} > {max_y}");
                counts[y as usize] += 1;
            }
            for (y, count) in counts.iter().enumerate() {
                assert!(*count > 8192 / counts.len() / 2,
                        "top {top} y {y} count {count}");
            }
        }
        // Larger heightmaps scale the same way:
        // draws reach both ends of [0, 2*heightmap]
        // and land on both sides of the heightmap
        // itself (no surface pinning at any scale).
        for (top, max_y) in [(15, 32), (63, 128), (255, 512)]
        {
            let (mut lo, mut hi) = (i32::MAX, i32::MIN);
            let (mut below, mut above) = (0usize, 0usize);
            for i in 0..8192i64 {
                let seed = i.wrapping_mul(2_654_435_761);
                let (_, y, _) = melon_attempt_origin(
                    0, 0, &mut LegacyRandom::new(seed),
                    |_, _| top,
                ).unwrap();
                assert!((0..=max_y).contains(&y),
                        "top {top} y {y} > {max_y}");
                lo = lo.min(y);
                hi = hi.max(y);
                below += usize::from(y < top + 1);
                above += usize::from(y > top + 1);
            }
            assert!(lo <= max_y / 32,
                    "top {top} min y {lo}");
            assert!(hi >= max_y - max_y / 32,
                    "top {top} max y {hi}");
            assert!(below > 8192 / 4 && above > 8192 / 4,
                    "top {top} below {below} above {above}");
        }
        // Uniformity at top 63 (129 values, mean
        // 64): quartile buckets, mean, and the
        // below/surface/above split all sit at
        // their uniform expectations. Tolerances
        // are many sigma wide (bucket sd ~55,
        // mean sd ~0.3), so this pins shape, not
        // a particular stream.
        let mut buckets = [0usize; 4];
        let (mut sum, mut surface) = (0i64, 0usize);
        let (mut below, mut above) = (0usize, 0usize);
        for i in 0..16384i64 {
            let seed = i.wrapping_mul(2_654_435_761);
            let (_, y, _) = melon_attempt_origin(
                2, -1, &mut LegacyRandom::new(seed),
                |_, _| 63,
            ).unwrap();
            buckets[(y * 4 / 129) as usize] += 1;
            sum += i64::from(y);
            surface += usize::from(y == 64);
            below += usize::from(y < 64);
            above += usize::from(y > 64);
        }
        for (bucket, count) in buckets.iter().enumerate() {
            assert!((3500..=4700).contains(count),
                    "quartile {bucket} count {count}");
        }
        assert!((60 * 16384..=68 * 16384).contains(&sum),
                "y sum {sum}, mean off 64");
        // 64 values below, 1 surface, 64 above:
        // below and above match, surface is rare.
        assert!(below.abs_diff(above) < 1024,
                "below {below} above {above}");
        assert!((64..=256).contains(&surface),
                "surface y=64 count {surface}");
    }

    #[test]
    fn melon_heightmap_y_uses_drawn_column_height() {
        use std::cell::Cell;
        // The y bound comes from the DRAWN column's
        // heightmap, asked exactly once: a height
        // varying across the 17x17 extent must
        // reproduce the manual x, z, y stream with
        // each column's own bound. A fixed/chunk-
        // origin height would desync y (and the
        // stream after it) on most seeds.
        let calls = Cell::new(0usize);
        let (mut lo_top, mut hi_top) = (i32::MAX, i32::MIN);
        let mut saw_above_lowest_extent = false;
        for i in 0..2048i64 {
            let seed = i.wrapping_mul(2_654_435_761);
            let top_of = |x: i32, z: i32| {
                10 + (x - 32) * 3 + (z + 16)
            };
            let mut rng = LegacyRandom::new(seed);
            let origin = melon_attempt_origin(
                2, -1, &mut rng,
                |x, z| {
                    calls.set(calls.get() + 1);
                    top_of(x, z)
                },
            ).unwrap();
            let mut expect = LegacyRandom::new(seed);
            let expect_x = 32 + expect.next_int_bound_panic(17);
            let expect_z = -16 + expect.next_int_bound_panic(17);
            let top = top_of(expect_x, expect_z);
            let expect_y =
                expect.next_int_bound_panic(2 * (top + 1) + 1);
            assert_eq!(origin,
                       (expect_x, expect_y, expect_z),
                       "seed {seed}");
            assert_eq!(rng.next_long(), expect.next_long(),
                       "seed {seed}");
            lo_top = lo_top.min(top);
            hi_top = hi_top.max(top);
            // Lowest column extent tops out at 22;
            // taller columns must exceed it.
            saw_above_lowest_extent |= origin.1 > 22;
        }
        assert_eq!(calls.get(), 2048);
        assert!(lo_top <= 15 && hi_top >= 70,
                "tops {lo_top}..={hi_top}");
        assert!(saw_above_lowest_extent);
        // Offset-16 spill columns answer with the
        // NEIGHBOUR column's heightmap: spill
        // columns here are near-empty (top 0, so
        // y <= 2) while home columns are top 63.
        // Clamping the column, or reading the home
        // height for a spill draw, lets spill y
        // escape 2; never drawing spill fails the
        // count.
        let (mut spill, mut home_above) = (0usize, false);
        for i in 0..4096i64 {
            let seed = i.wrapping_mul(2_654_435_761);
            let (x, y, z) = melon_attempt_origin(
                0, 0, &mut LegacyRandom::new(seed),
                |x, z| {
                    if x == 16 || z == 16 { 0 } else { 63 }
                },
            ).unwrap();
            if x == 16 || z == 16 {
                spill += 1;
                assert!(y <= 2,
                        "spill ({x},{z}) y {y} > 2");
            } else {
                assert!(y <= 128, "home y {y}");
                home_above |= y > 2;
            }
        }
        assert!(spill > 200, "spill draws {spill}");
        assert!(home_above);
    }

    #[test]
    fn melon_attempt_origin_none_paths_exact_stream() {
        use std::cell::Cell;
        // cx * 16 overflows: None before any draw,
        // height never called, stream untouched.
        let calls = Cell::new(0usize);
        let mut rng = LegacyRandom::new(7);
        assert_eq!(melon_attempt_origin(
            i32::MAX, 0, &mut rng,
            |_, _| { calls.set(calls.get() + 1); 63 }), None);
        assert_eq!(calls.get(), 0);
        assert_eq!(rng.next_long(),
                   LegacyRandom::new(7).next_long());
        // cz * 16 overflows: x draw consumed only.
        let mut rng = LegacyRandom::new(7);
        assert_eq!(melon_attempt_origin(
            0, i32::MAX, &mut rng, |_, _| 63), None);
        let mut expect = LegacyRandom::new(7);
        expect.next_int_bound_panic(17);
        assert_eq!(rng.next_long(), expect.next_long());
        // cx * 16 + draw overflows (draw 16 at the
        // last in-range chunk): x draw only, no
        // height call.
        let seed = (0..4096).find(|seed|
            LegacyRandom::new(*seed).next_int_bound_panic(17) == 16)
            .expect("a seed draws offset 16");
        let calls = Cell::new(0usize);
        let mut rng = LegacyRandom::new(seed);
        assert_eq!(melon_attempt_origin(
            134_217_727, 0, &mut rng,
            |_, _| { calls.set(calls.get() + 1); 63 }), None);
        assert_eq!(calls.get(), 0);
        let mut expect = LegacyRandom::new(seed);
        expect.next_int_bound_panic(17);
        assert_eq!(rng.next_long(), expect.next_long());
        // Height called exactly once with the drawn
        // column; inverted extent (height -2),
        // height + 1 overflow (i32::MAX) and
        // 2*heightmap + 1 overflow (1 << 30) all
        // yield None after exactly the x+z draws.
        for top in [-2, i32::MAX, 1 << 30] {
            let seen = Cell::new(None);
            let mut rng = LegacyRandom::new(42);
            assert_eq!(melon_attempt_origin(
                2, -1, &mut rng,
                |x, z| { seen.set(Some((x, z))); top }),
                None, "top {top}");
            let mut expect = LegacyRandom::new(42);
            let ex = 32 + expect.next_int_bound_panic(17);
            let ez = -16 + expect.next_int_bound_panic(17);
            assert_eq!(seen.get(), Some((ex, ez)),
                       "top {top}");
            assert_eq!(rng.next_long(), expect.next_long(),
                       "top {top}");
        }
        // Height -1: heightmap 0, y extent [0, 0],
        // y draw still consumed exactly once.
        let mut rng = LegacyRandom::new(1);
        let origin = melon_attempt_origin(
            0, 0, &mut rng, |_, _| -1).unwrap();
        assert_eq!(origin.1, 0);
        let mut expect = LegacyRandom::new(1);
        assert_eq!(origin.0, expect.next_int_bound_panic(17));
        assert_eq!(origin.2, expect.next_int_bound_panic(17));
        assert_eq!(expect.next_int_bound_panic(1), 0);
        assert_eq!(rng.next_long(), expect.next_long());
    }

    #[test]
    fn melon_attempt_origin_z_overflow_and_max_bound() {
        use std::cell::Cell;
        // cz * 16 in range but + draw 16 overflows:
        // x+z draws consumed, height never called.
        // (The x-side twin is pinned above; a fix
        // that only checked x would wrap z here.)
        let seed = (0..8192).find(|seed| {
            let mut rng = LegacyRandom::new(*seed);
            rng.next_int_bound_panic(17);
            rng.next_int_bound_panic(17) == 16
        }).expect("a seed draws z offset 16");
        let calls = Cell::new(0usize);
        let mut rng = LegacyRandom::new(seed);
        assert_eq!(melon_attempt_origin(
            0, 134_217_727, &mut rng,
            |_, _| { calls.set(calls.get() + 1); 63 }),
            None);
        assert_eq!(calls.get(), 0);
        let mut expect = LegacyRandom::new(seed);
        expect.next_int_bound_panic(17);
        expect.next_int_bound_panic(17);
        assert_eq!(rng.next_long(), expect.next_long());
        // One chunk lower the same offset-16 spill
        // lands exactly, stream = x, z, y draws.
        let mut rng = LegacyRandom::new(seed);
        let origin = melon_attempt_origin(
            0, 134_217_726, &mut rng, |_, _| 63).unwrap();
        let mut expect = LegacyRandom::new(seed);
        let expect_x = expect.next_int_bound_panic(17);
        assert_eq!(expect.next_int_bound_panic(17), 16);
        assert_eq!(origin, (
            expect_x,
            expect.next_int_bound_panic(129),
            2_147_483_632));
        // Negative extreme: cx = cz = -2^27 gives
        // base i32::MIN exactly; offsets stay in
        // range and are not rejected as overflow.
        let mut rng = LegacyRandom::new(42);
        let origin = melon_attempt_origin(
            -134_217_728, -134_217_728, &mut rng,
            |_, _| 63).unwrap();
        let mut expect = LegacyRandom::new(42);
        let expect_x =
            i32::MIN + expect.next_int_bound_panic(17);
        let expect_z =
            i32::MIN + expect.next_int_bound_panic(17);
        assert_eq!(origin, (
            expect_x,
            expect.next_int_bound_panic(129),
            expect_z));
        // Height threshold, both sides: top
        // 2^30 - 2 -> bound i32::MAX, the largest
        // valid y draw; top 2^30 - 1 -> bound
        // overflows, None after exactly x+z draws
        // with height consulted once.
        let mut rng = LegacyRandom::new(42);
        let origin = melon_attempt_origin(
            2, -1, &mut rng, |_, _| (1 << 30) - 2)
            .unwrap();
        let mut expect = LegacyRandom::new(42);
        let expect_x = 32 + expect.next_int_bound_panic(17);
        let expect_z = -16 + expect.next_int_bound_panic(17);
        assert_eq!(origin, (
            expect_x,
            expect.next_int_bound_panic(i32::MAX),
            expect_z));
        assert_eq!(rng.next_long(), expect.next_long());
        let calls = Cell::new(0usize);
        let mut rng = LegacyRandom::new(42);
        assert_eq!(melon_attempt_origin(
            2, -1, &mut rng,
            |_, _| { calls.set(calls.get() + 1);
                     (1 << 30) - 1 }),
            None);
        assert_eq!(calls.get(), 1);
        let mut expect = LegacyRandom::new(42);
        expect.next_int_bound_panic(17);
        expect.next_int_bound_panic(17);
        assert_eq!(rng.next_long(), expect.next_long());
    }

}
