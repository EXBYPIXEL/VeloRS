//! Bedrock <-> Horizon adaptation layer.
//!
//! Wired directly (vendored Horizon crates, LGPL-3.0-or-later, see
//! NOTICE.md / PROVENANCE.md): `horizon-core` + `horizon-world`
//! (combat/armor/EPF/Resistance, bundle weight, food, shield,
//! consumable timing, merchant price arithmetic, POI, damage
//! immunity, fall tracking), `horizon-items` (mining
//! speed/progress, enchantment level names, item cooldowns) and
//! `horizon-gameplay` (boat wood / rider-yaw / dimensions / bubble
//! column, the minecart kind / push / seat / destroy / fuel /
//! display-offset / container-slowdown rules, and armor-stand
//! dimensions), plus the mob/generation boundary at the bottom of
//! this file (position/chunk/section/dimension/direction and
//! block-state translation into vendored Horizon types, for the
//! mob and generation lanes to adopt instead of re-deriving them),
//! plus the wave-2 remaining-lane boundary at the bottom
//! ([`MOB_RENAMES`], animations use/arm-pose names, structure
//! rotation/mirror/projection/template transform, redstone facing
//! ids, command dimension parsing, biome climate points).
//! Every
//! function below is a direct call into those crates; the only local
//! logic is Bedrock<->Java name mapping and plain-data trait views.
//!
//! # Single state owner
//!
//! This module owns **no** live state: no statics, no caches, no
//! registries, no second copy of player/world data. Exactly one
//! owner holds each piece of state, and the adapter only borrows it:
//!
//! - Live player/world/entity state: `server.rs` / `player.rs` /
//!   `entities.rs` / `villager.rs` (the Bedrock server), as before.
//! - Per-player Horizon state structs defined here (`BedrockFood`,
//!   `BedrockCooldowns`, `FallTracker`) are *values the caller
//!   stores* in its own player record and passes back by `&mut`;
//!   the adapter never keeps a copy, so there is no adapter-side
//!   shadow to drift from the server's.
//! - No enchantment table crosses this module at all (the old
//!   `Enchantments` re-export had zero callers and zero signature
//!   uses and was deleted in the wave-6 audit; only
//!   [`enchant_level_name`] remains). The live trade
//!   table likewise stays with `villager.rs`; only Horizon's
//!   merchant price arithmetic ([`modified_cost_count`]) runs here.
//!
//! # Per-helper adoption (honest ledger, re-grep before claiming live)
//!
//! Adoption is per-helper, never per-module, and a qualified
//! caller is **not** enough: the caller chain must reach
//! non-test production code. Internal composition, this file's
//! tests, doc references, a same-named local duplicate in
//! another lane, and a `pub` wrapper that only tests call do
//! **not** count as live. Wave-6 re-audit, 2026-12-16 (qualified
//! `horizon_adapter::` grep over `src/` + `tests/` +
//! `examples/`, including the `adapter::` alias in
//! `tests/horizon_gameplay_items_wiring.rs`, then each wrapper
//! chased to its own callers). Integration-test calls through
//! that alias pin behaviour but are not adoption.
//!
//! Deletions ledger (wave-6 audit; independently verified
//! ACCEPT in `docs/SUPERVISOR_C2_ADAPTER_VERIFY.md` §1-§2,
//! 2026-12-16): deleted as proven dead duplicates of a
//! canonical owner (zero qualified/alias callers, internal
//! uses repointed at the owner or nonexistent, no dangling
//! doc reference, no live behaviour change) — (1) the
//! `short_name` wrapper (owner
//! `inventory::gameplay::short_name`, called directly by
//! internal uses; `crafting.rs` likewise imports the owner)
//! and (2) the `Enchantments` re-export (owner
//! `horizon_items::enchant::Enchantments`, named in no
//! signature here; only [`enchant_level_name`] remains).
//! The wiring pins those deletions left stale (§3) have
//! since been corrected, not satisfied by restoring dead
//! code: crafting pins
//! `use crate::inventory::gameplay::short_name;` with
//! `crate::horizon_adapter::short_name(` pinned at zero,
//! and the adapter's
//! `use horizon_items::enchant::Enchantments;` is pinned
//! at zero while `horizon_items::enchant::level_name(`
//! covers the remaining enchant path. Boundary helpers
//! that merely wrap a Horizon call were NOT deleted on
//! deadness alone: they are the adoption surface named in
//! the contract below, and removing them would weaken
//! that path.
//!
//! Game-mode pin resolved by option B (ADAPTER_VERIFY §4,
//! "correct the pin", not option A adoption):
//! `Player::horizon_game_mode` keeps calling
//! `horizon_core::game_mode::GameMode::from_id` directly
//! (as does the clamp path `normalized_game_mode`), and
//! the wiring test now pins that
//! `horizon_core::game_mode::GameMode::from_id(` needle in
//! `player.rs` instead of asserting a
//! `crate::horizon_adapter::horizon_game_mode(` call that
//! never existed. The chains are identical for every
//! `i32` (adapter -> `inventory::gameplay::horizon_game_mode`
//! -> `GameMode::from_id`, strict, `None` outside 0..=3),
//! so this closed a boundary/pin debt only: nothing
//! became live, no gameplay behaviour changed, and
//! [`horizon_game_mode`] stays a dead-but-tested boundary
//! helper in the zero-caller tier below, on the
//! delete-or-wire contract. Ledger:
//!
//! Re-audit 2026-12-16 (adapter lane, qualified grep over
//! `src/` outside this file + wrapper chase, no cargo): the
//! commands dimension-text adoption (step 2 of
//! `docs/ADAPTER_ADOPTION_ORDER.md`) has landed since the
//! previous re-audit — `commands.rs` imports
//! `parse_bedrock_dimension` /
//! `bedrock_dimension_name_or_overworld` /
//! `bedrock_dimension_id` and calls the first two from
//! production code (`cmd_dimension`, `execute in ...`,
//! `execute if/unless dimension ...`); `bedrock_dimension_id`
//! itself is called there only from tests, so it moves to
//! the wrapped-but-not-live tier, not LIVE. Later the same
//! day the redstone adoption (step 4, BH wave15 in that
//! lane) landed too — re-audited 2026-12-16 (adapter lane,
//! qualified grep + wrapper chase, no cargo):
//! `bedrock_facing_direction` / `bedrock_facing_id` /
//! `bedrock_aabb` now have production callers in
//! `redstone.rs` (details at step 4 below), so all three
//! move to LIVE; jigsaw / structures still contain zero
//! `horizon_adapter` references and restate their local
//! tables (re-grepped this pass). Animations (step 3) has
//! since landed too, but its four wrappers are called
//! only from animations tests, so its four helpers move
//! to wrapped-but-not-live, not LIVE (details below), and
//! no other helper gained or lost a production caller.
//! Latest delta, re-audited 2026-12-16 (adapter lane,
//! qualified grep over `src/` + `tests/` + `examples/`
//! outside this file, then wrapper chase, no cargo):
//! animations also swapped its local block-centre copy
//! onto [`bedrock_block_centre`], so that helper leaves
//! the zero-caller tier for wrapped-but-not-live (its
//! wrapper reaches only planner-only emit constructors
//! and animations tests; details in that tier below).
//! Jigsaw / structures still contain zero
//! `horizon_adapter` references. One helper did gain a
//! *production* caller this pass: redstone wave17 closed
//! step 4's residual — `direction_from_cardinal` is now
//! exactly `s.and_then(`[`horizon_direction_from_name`]`)`
//! `.unwrap_or(East)` (east fold kept in the lane
//! wrapper, adapter helper stays strict), reached from
//! production repeater/comparator output
//! (`diode_output_dir`), observer facing reads, and
//! torch/lever attachment via `dir_from_cardinal` — so
//! [`horizon_direction_from_name`] moves from the
//! zero-caller tier to LIVE and the count below rises
//! by one. No other helper gained or lost a production
//! caller this pass.
//! Internal composition, same rule as the POI/redstone
//! notes: [`bedrock_block_centre`] routes through
//! `bedrock_pos_to_horizon` / `horizon_vec_to_bedrock`,
//! which gain planner-only reach thereby but still have
//! no qualified caller outside this file, so they stay
//! in the zero-caller tier.
//! Newest delta, re-audited 2026-12-16 (adapter lane,
//! qualified grep over `src/` + `tests/` + `examples/`
//! outside this file, then wrapper chase, no cargo; this
//! supersedes the "jigsaw still zero" sentences above and
//! below, which are dated history): jigsaw step 5 has
//! landed. [`horizon_rotation`] is imported by
//! `jigsaw.rs` and called from
//! `Connector::rotated_offset`, and
//! [`horizon_direction_rotated`] backs `Dir::rotated`;
//! both are reached from production `assemble_core`
//! (village/ancient-city/trail-ruins/bastion/end-city
//! assembly), so both move from zero-caller to LIVE
//! (+2). The projection pair landed only as wrappers:
//! `Projection::saved_name`/`from_saved_name` delegate
//! to [`horizon_projection_name`] /
//! [`horizon_projection_from_name`], but nothing outside
//! jigsaw tests calls either wrapper, so that pair moves
//! to wrapped-but-not-live, not LIVE. Jigsaw residuals
//! still owed by that lane: `Dir::name`/`from_name` are
//! still local tables ([`bedrock_direction_name`] /
//! [`horizon_direction_from_name`] are the composed
//! forms; the latter is already LIVE via redstone, a
//! different chain) and `rotated_offset`'s local
//! transform+clamp is still not
//! [`bedrock_template_offset`]. Structures step 6 has
//! landed in the same window (re-grepped after the
//! jigsaw delta above, same pass): production stamp
//! sites call [`bedrock_template_local_pos`] and
//! `template_size` calls
//! [`bedrock_rotated_template_size`], and `rotate_props`
//! calls [`horizon_direction_rotated`] (already LIVE
//! via jigsaw), so the template pair moves from
//! zero-caller to LIVE (+2 more). That adoption is a
//! candidate until EXBY's village houses/torches phone
//! test, exactly as its lane states; LIVE here means
//! production-reachable, not phone-proven.
//! [`horizon_mirror_flip_x`] gains only internal
//! composition reach through
//! [`bedrock_template_local_pos`] and still has no
//! qualified caller, so it stays zero-caller, as do
//! [`bedrock_rotation_quarter_turns`] /
//! [`bedrock_mirror_flip_x`] (no duplicate site in
//! either lane). No other helper gained or lost a
//! production caller this pass.
//! Next adoption step, candidate only, re-audited
//! 2026-12-16 (adapter lane, qualified grep over `src/` +
//! `tests/` + `examples/` outside this file, then body
//! comparison against the concurrent jigsaw/structures
//! lanes, no cargo): the two name-table residuals left
//! after steps 5-6 are still local — jigsaw `Dir::name` /
//! `Dir::from_name` and structures `rotate_props`'s
//! `xform` cardinal match pair — and
//! [`bedrock_direction_name`] / [`bedrock_template_offset`]
//! still have zero qualified production callers (one doc
//! mention in redstone is not a caller), so neither moves
//! tier and the live count below is unchanged. The exact
//! composed forms are pinned in this file's tests so the
//! lane swaps are behaviour-identical by construction:
//! `Dir::name` is `bedrock_direction_name(self.horizon())`,
//! `Dir::from_name` is
//! `horizon_direction_from_name(name).map(Dir::from_horizon)`
//! (strict, no fold), and `xform` is the lane's
//! `CARDINALS` guard + east<->west mirror flip (both stay
//! lane-local: Horizon has no mirror-direction entry
//! point, and the guard is what passes non-cardinal
//! values through untouched — the strict name helper
//! alone would refuse them) around
//! `bedrock_direction_name(horizon_direction_rotated(
//! horizon_direction_from_name(mirrored).unwrap(), rot))`,
//! the `unwrap` safe only behind that guard. Until a lane
//! actually calls them this is a candidate, not live, not
//! compiled or phone-proven by this pass. Re-audited
//! 2026-12-16 (adapter lane, qualified grep over `src/` +
//! `tests/` + `examples/` outside this file, no cargo):
//! still zero qualified callers of
//! [`bedrock_direction_name`] / [`bedrock_template_offset`]
//! (one redstone doc mention is not a caller); jigsaw
//! `Dir::name`/`from_name` and `rotate_offset`, and
//! structures `xform`'s two local cardinal matches, are
//! all still local, so the candidate is unchanged and the
//! live count below does not move. This pass only closed
//! pin gaps on that candidate (quarter-turn `i32`
//! extremes on the offset form, namespaced/padded name
//! refusal) and fixed one corrupt-input arm in another
//! zero-caller helper: [`mining_ticks`] reported
//! `Some(0)` for NaN and infinite progress (plain cast);
//! NaN is now `None` and infinite progress one tick,
//! test-pinned, no live behaviour touched (server rides
//! [`mining_progress`], already LIVE). Not compiled, not
//! phone-proven by this pass. Next pass, same candidate
//! re-audited 2026-12-16 (adapter lane, qualified grep over
//! `src/` + `tests/` + `examples/` outside this file, no
//! cargo): [`bedrock_direction_name`] /
//! [`bedrock_template_offset`] still have zero qualified
//! production callers; jigsaw `Dir::name`/`from_name` /
//! `rotate_offset` and structures `xform`'s local cardinal
//! matches are still local, so the candidate is unchanged
//! and the live count below does not move. This pass fixed
//! one corrupt-input arm in another zero-caller pair:
//! `BedrockFood::eat` / `eat_with_modifier` let a corrupt
//! huge nutrition wrap Horizon's `wrapping_add` past the
//! `0..=20` clamp and starve hunger to 0, and a NaN
//! saturation gain poisoned stored saturation to NaN;
//! nutrition/hunger are now clamped before the Horizon
//! call and NaN saturation reads as no gain, identical
//! for every valid state, test-pinned, no live behaviour
//! touched (only `BedrockFood::tick` is LIVE, via
//! gameplay's drain plan). Not compiled, not phone-proven
//! by this pass.
//! Next pass, same candidate re-audited 2026-12-16 (adapter
//! lane, qualified grep over `src/` + `tests/` + `examples/`
//! outside this file, no cargo): [`bedrock_direction_name`] /
//! [`bedrock_template_offset`] still have zero qualified
//! production callers (one redstone doc mention is not a
//! caller); jigsaw `Dir::name`/`from_name` / `rotate_offset`
//! are still local, so the candidate is unchanged and the
//! live count below does not move. This pass fixed one
//! corrupt-input arm in another zero-production-caller pair
//! (integration-test calls only): `BundleView::count` passed
//! a corrupt negative `BundleStack` count through, so
//! `bundle_weight` went negative and
//! `bundle_pieces_that_fit` let a negative stack cancel a
//! full bundle and fit another 64 pieces past capacity;
//! count now clamps at 0 in the view (the clamp
//! `max_stack_size` already had), identical for every valid
//! stack, nested and bees included, test-pinned, no live
//! behaviour touched (crafting/inventory keep their own
//! bundle-weight paths). Not compiled, not phone-proven by
//! this pass. Next pass, same candidate re-audited
//! 2026-12-16 (adapter lane, qualified grep over `src/` +
//! `tests/` + `examples/` outside this file, no cargo):
//! [`bedrock_direction_name`] / [`bedrock_template_offset`]
//! still have zero qualified production callers (one
//! redstone doc mention is not a caller); jigsaw
//! `Dir::name`/`from_name` / `rotate_offset` are still
//! local, so the candidate is unchanged and the live count
//! below does not move. This pass fixed one corrupt-input
//! arm in a LIVE helper instead: [`modified_cost_count`]
//! passed `special_price_diff` raw into Horizon's plain
//! `i32` sum, so a corrupt persisted `i32::MAX` special
//! price (the one offer field the villager lane does not
//! pre-clamp) overflowed it — panic in debug, wrap to a
//! cheap price in release — instead of capping at 64. The
//! adapter now clamps every input to the villager lane's
//! own ranges (base `0..=64`, demand `+-1_000_000`,
//! sensitivity finite `0.0..=1.0` else 0) plus
//! `special_price_diff` to `+-1_000_000`, so the Horizon
//! sum cannot wrap and every legitimate trade price is
//! unchanged, test-pinned at the extremes. Candidate only:
//! not compiled, not phone-proven by this pass, and no new
//! helper became live.
//! Next pass, same candidate re-audited 2026-12-16 (adapter
//! lane, qualified grep over `src/` + `tests/` + `examples/`
//! outside this file, no cargo): [`bedrock_direction_name`] /
//! [`bedrock_template_offset`] still have zero qualified
//! production callers (one redstone doc mention is not a
//! caller); jigsaw `Dir::name`/`from_name` / `rotate_offset`
//! are still local, so the candidate is unchanged and the
//! live count below does not move. This pass fixed one
//! corrupt-input arm in another zero-production-caller pair
//! (integration-test calls only): [`consume_ticks`] passed
//! corrupt seconds raw into Horizon's cast, so `+inf` gave
//! `i32::MAX` ticks and a negative duration negative ticks,
//! and [`consume_should_emit`] fired again past the end at
//! `remaining` -4, -8, ... (and at every negative multiple
//! of 4 for NaN/negative durations). Corrupt durations now
//! read as no duration and `remaining < 0` never emits,
//! identical for every valid duration, test-pinned, no live
//! behaviour touched. Not compiled, not phone-proven by
//! this pass.
//! Next pass, same candidate re-audited 2026-12-16 (adapter
//! lane, qualified grep over `src/` + `tests/` + `examples/`
//! outside this file, no cargo):
//! [`bedrock_direction_name`] / [`bedrock_template_offset`]
//! still have zero qualified production callers (one
//! redstone doc mention is not a caller); jigsaw
//! `Dir::name`/`from_name` / `rotate_offset` are still
//! local, so the candidate is unchanged and the live count
//! below does not move. This pass fixed one corrupt-input
//! arm in another zero-production-caller pair
//! (`BedrockCooldowns::add_seconds` has no caller outside
//! this file, `percent` only an integration-test call; the
//! LIVE `add`/`is_on_cooldown`/`tick` are untouched):
//! `add_seconds` passed corrupt seconds raw into Horizon's
//! `(seconds * 20.0) as i32`, so `+inf` inserted an
//! `i32::MAX`-tick cooldown, and `percent` passed a corrupt
//! `partial_tick` raw, so NaN gave a NaN percent (outside
//! its documented `0.0..=1.0`) and `+-inf` read as fully
//! expired / fully fresh. Non-finite or non-positive
//! seconds now read as no cooldown and `partial_tick`
//! clamps to `0.0..=1.0` (NaN as 0), identical for every
//! finite positive duration and every valid partial tick,
//! test-pinned, no live behaviour touched. Not compiled,
//! not phone-proven by this pass.
//! Next pass, same candidate re-audited 2026-12-16 (adapter
//! lane, qualified grep over `src/` + `tests/` + `examples/`
//! outside this file, no cargo):
//! [`bedrock_direction_name`] / [`bedrock_template_offset`]
//! still have zero qualified production callers (one
//! redstone doc mention is not a caller); jigsaw
//! `Dir::name`/`from_name` / `rotate_offset` are still
//! local, so the candidate is unchanged and the live count
//! below does not move. This pass hardened one corrupt-input
//! arm in a LIVE helper instead: [`shield_blocked_damage`]
//! passed damage/angle raw into Horizon's resolve, whose
//! `angle > threshold` test is false for NaN and `-inf`, so
//! a corrupt angle blocked the full hit, NaN damage
//! returned NaN blocked, negative damage returned negative
//! blocked, and a finite damage past `f32::MAX` blocked
//! `inf`. Non-finite/non-positive damage and a non-finite
//! angle now block nothing, the angle reads as a magnitude
//! (`-180` behind, `-45` as `45`), and the result clamps
//! to `0.0..=damage` — identical for every valid hit (the
//! production caller already fails closed upstream and
//! passes an `acos` magnitude), test-pinned. Candidate
//! only: not compiled, not phone-proven by this pass, and
//! no new helper became live.
//! Next pass, same candidate re-audited 2026-12-16 (adapter
//! lane, qualified grep over `src/` + `tests/` + `examples/`
//! outside this file, no cargo):
//! [`bedrock_direction_name`] / [`bedrock_template_offset`]
//! still have zero qualified production callers (one
//! redstone doc mention is not a caller); jigsaw
//! `Dir::name`/`from_name` / `rotate_offset` are still
//! local, so the candidate is unchanged and the live count
//! below does not move. This pass hardened the boat/cart
//! cluster, likewise zero production callers
//! ([`boat_wood`] has only an integration-test call; the
//! same-named locals in entities/player/gameplay are not
//! adapter calls): [`clamp_boat_rider_yaw`] wrote NaN back
//! into the stored rider yaw for a non-finite yaw/boat
//! yaw, [`cart_push_from`] returned `Some((NaN, NaN))`
//! (Horizon's coincident test is false for NaN),
//! [`cart_seat`] seated at a NaN/infinite height,
//! `+inf` damage/squared-speed alone destroyed/detonated
//! via [`cart_is_destroyed`] /
//! [`tnt_cart_ignites_by_collision`]. (The push-along /
//! container-keep / java-degrees wrappers were later deleted
//! as test-only; those rules are demoted in minecarts.)
//! All now fail closed (no delta/push/offset/destroy/
//! detonate, signal clamped to `0..=15`, heading 0),
//! identical for every valid input — the pinned Java fuel
//! wrap in [`furnace_cart_fuel_after`] is untouched —
//! test-pinned, no live behaviour touched. Not compiled,
//! not phone-proven by this pass. Next pass, same candidate
//! re-audited 2026-12-16 (adapter lane, qualified grep over
//! `src/` + `tests/` + `examples/` outside this file, no
//! cargo): [`bedrock_direction_name`] /
//! [`bedrock_template_offset`] still have zero qualified
//! production callers (one redstone doc mention is not a
//! caller); jigsaw `Dir::name`/`from_name` / `rotate_offset`
//! are still local, so the candidate is unchanged and the
//! live count below does not move. This pass hardened the
//! wrapped-but-not-live [`damage_after_reduction`] cluster
//! (entities wrapper + integration tests only; Bedrock flat
//! player armor stays live): a non-finite amount passed
//! Horizon's chain as `inf` damage, negative armor / a
//! wrapping-huge Resistance level amplified damage past the
//! incoming amount, and NaN toughness or a NaN/>1
//! armor-effectiveness factor collapsed it to immunity.
//! Inputs now sanitize at this owner (non-finite/non-positive
//! amount reads as no damage, finite amount capped at
//! `f32::MAX`, armor floored at 0, toughness non-finite/
//! negative as 0, EPF clamped `0..=20` with NaN as 0,
//! Resistance clamped `0..=5`, effectiveness factor clamped
//! `0..=1` with NaN as the neutral 1) and the result clamps
//! to `0..=amount`, identical for every valid hit,
//! test-pinned, no live behaviour touched. Not compiled,
//! not phone-proven by this pass.
//! Next pass, same candidate re-audited 2026-12-17 (adapter
//! lane, qualified grep over `src/` + `tests/` + `examples/`
//! outside this file, no cargo):
//! [`bedrock_direction_name`] /
//! [`bedrock_template_offset`] still have zero qualified
//! production callers (one redstone doc mention is not a
//! caller), so the candidate is unchanged and the live count
//! below does not move. This pass fixed one corrupt-state
//! arm in the wrapped-but-not-live [`FallTracker::step`]
//! (player wrapper + tests only; peak-Y tracker stays live):
//! Horizon's `check_fall_damage` deliberately leaves a
//! non-finite stored distance for its wrappers' no-fall
//! guards, and this adapter had none, so a stored NaN/`+inf`
//! stayed poisoned through every airborne step and a stored
//! negative distance cancelled a real fall (`-10` then a
//! 3-block drop landed as no fall). Stored state now
//! sanitizes to 0 before the Horizon call — the same guard
//! `bedrock_fall_distance_after_move` applies in the owner
//! crate — identical for every valid stored distance,
//! test-pinned, no live behaviour touched. Not compiled,
//! not phone-proven by this pass. Next pass, 2026-12-18
//! (adapter lane, qualified grep over `src/` + `tests/` +
//! `examples/` outside this file, no cargo):
//! [`bedrock_direction_name`] /
//! [`bedrock_template_offset`] still have zero qualified
//! production callers, so the candidate is unchanged and the
//! live count below does not move. This pass fixed the last
//! namespace slip in a name helper: [`horizon_equipment_slot`]
//! stripped any namespace via gameplay's rsplit `short_name`,
//! so `custom:chest` aliased the vanilla chest slot; it now
//! gates on `minecraft_short` like every other name helper
//! here (bare/`minecraft:` only, aliases unchanged),
//! test-pinned. Integration-test callers only, no live
//! behaviour touched. It also corrected this file's stale
//! mining-fatigue asserts (`0.00081` -> the owner crate's
//! Bedrock cap `0.0081`), which the owner change had left
//! failing. Not compiled, not phone-proven by this pass.
//! Next pass, 2026-12-18 (adapter lane, no cargo): a speed
//! defect in the LIVE `BedrockCooldowns` gate — its
//! upper-bound filed hint overcounted a repeat/refresh add
//! permanently, so after that entry ended every later gate
//! check paid the registry group resolution (hash lookup +
//! `String` allocation, shield gate included) and every
//! tick delegated, for the rest of the session. The hint
//! is now an exact filed-group count (refresh detected by
//! Horizon's own gate answer on the add path only; gate
//! checks and timing unchanged), test-pinned incl.
//! canonical-merged `add_group` spellings. Candidate only:
//! not compiled, not phone-proven by this pass, and no new
//! helper became live.
//! Next pass, 2026-12-18 (adapter lane, no cargo): the
//! LIVE [`shield_blocked_damage`] wide arm had rotted
//! against its owner — a finite damage past `f32::MAX`
//! cast to `inf`, and Horizon's resolve now fail-closes
//! a non-finite damage to 0 blocked, so a head-on
//! `1e300` hit blocked nothing where this file's doc
//! and test pin a full block. Damages past `f32::MAX`
//! now resolve in `f64` over the preset's own reduction
//! fields (same angle fold/threshold/clamp as the
//! owner; the normal arm still delegates), identical
//! for every damage the owner can take, test-pinned at
//! `1e300`/`f64::MAX`. Candidate only: not compiled by
//! cargo, not phone-proven by this pass, and no new
//! helper became live.
//! Next pass, 2026-12-18 (adapter lane, no cargo): the
//! wrapped-but-not-live [`FallTracker::step`] guard had
//! rotted against its owner — `check_fall_damage` now
//! clears a non-finite stored distance itself and skips
//! that tick's accumulation, but the adapter pre-sanitized
//! it to 0, defeating the skip, so a stored NaN/`+-inf`
//! plus a downward landing step reported that step as a
//! fall. The pre-sanitize is deleted (a finite negative
//! still clears and counts the tick, as the owner orders
//! it), test-pinned. Candidate only: not compiled by
//! cargo, not phone-proven by this pass, and no new
//! helper became live.
//! Next pass, 2026-12-18 (adapter lane, no cargo): the
//! Geyser crosswalk's malformed-id gate covered only a
//! second `:` in the Java path, so an invalid identifier
//! spelling (`minecraft:RED_DYE`, `minecraft:red dye`)
//! still classified `Disagree` — a verdict against a Java
//! id Geyser never validly asserted — instead of
//! `Uncovered`. `vanilla_short` now requires a valid
//! identifier path; valid-form ids still agree/disagree
//! exactly as before, test-pinned. The crosswalk is not
//! live gameplay code (see its section note), so no live
//! behaviour touched. Candidate only: not compiled by
//! cargo, not phone-proven by this pass, and no new
//! helper became live.
//! Counting live *functions/methods* only (types excluded),
//! the LIVE tier below is 26: the 22 top-level helpers plus
//! `BedrockFood::tick` and `BedrockCooldowns::{add,
//! is_on_cooldown,tick}`; with the four live types
//! (`HorizonParameterPoint`, `HorizonTargetPoint`,
//! `BedrockFood`, `BedrockCooldowns`) it is 30 of the 133
//! pub fns/methods + 7 pub types + `MOB_RENAMES` + 27
//! re-exported names this file exposes. That count does not
//! change, but one chain behind it was re-verified
//! 2026-12-16 (adapter lane, qualified grep + wrapper chase,
//! no cargo): `gameplay::exhaustion_drain_plan` is no longer
//! a test-only look-alike — it is the production chain that
//! makes `horizon_difficulty` + `BedrockFood::tick` live
//! (server `tick_player_survival` -> `Player::tick_survival`
//! hunger branch -> `exhaustion_drain_plan` ->
//! `BedrockFood::default` / `horizon_difficulty` /
//! `food.tick()`), drain-only as documented at
//! `BedrockFood::tick`. It adds no new live function (both
//! were already counted), it removes the stale test-only
//! claim. One look-alike still does not change the count:
//! `structures::
//! horizon_poi_for_block` is a same-named local duplicate
//! that is **not** identical to [`horizon_poi_for_block`]
//! (it passes Java template names through and folds `lit_*`
//! forms, where the adapter is strict-Bedrock via the
//! registry) — it must not be swapped blind. The adapter
//! POI itself now routes through
//! [`bedrock_block_state_to_horizon_world`] (default state)
//! with both traps preserved, not refused: aux-colour `bed`
//! keeps its `red_bed` synthesis behind the caller's head
//! check, and a `part=head` property on a non-bed still
//! lands on the translated state exactly as the old
//! name-only synthesis put it there. The one deliberate
//! tightening: `custom:bed` no longer resolves as a Bedrock
//! bed (the old `short_name` check stripped any namespace;
//! the registry path never did). That makes
//! `bedrock_block_state_to_horizon_world` reachable from
//! production (`villager::poi_for_block` ->
//! [`horizon_poi_for_block`]) by internal composition; it
//! still has no qualified caller outside this file, so it
//! stays in the zero-caller tier below until a lane adopts
//! it directly. The dimension cluster here was single-sourced
//! ahead of the commands adoption that has now landed:
//! `bedrock_dimension_id` now derives from core `Dimension`,
//! `horizon_dimension_from_name` from
//! [`bedrock_dimension_name`] (aliases only), and
//! `bedrock_dimension_name_end_or_overworld` from
//! `bedrock_dimension_name_or_overworld` (the `end`
//! spelling only) — three local duplicate tables deleted,
//! behaviour identical and test-pinned (aliases + `Custom`
//! included). Animations (step 3 of
//! `docs/ADAPTER_ADOPTION_ORDER.md`) has since landed in
//! exactly the composed forms pre-verified here:
//! `UseKind::horizon_name` is
//! `horizon_use_animation_name(kind.to_horizon())`, its
//! inverse folds unknown names to `UseKind::None`,
//! `ArmPose` is now the Horizon type itself (local mirror
//! deleted 2026-12-16; `ArmPoseExt::horizon_name` folds
//! `Custom`'s missing name to `"empty"`), and its inverse
//! folds to
//! `ArmPose::Empty` — both folds stayed in the lane
//! wrappers, the four local tables (12 use names incl.
//! `none`, 11 arm-pose names incl. `bow_and_arrow`) are
//! deleted, and `"none"`/`"empty"`/`"custom"` compose as
//! pinned in this file's tests. Honest tier, re-audited
//! 2026-12-16 (adapter lane, qualified grep + wrapper
//! chase, no cargo): the four wrappers have **no caller
//! outside `animations.rs` tests** (the only
//! `horizon_name` hits elsewhere are the unrelated
//! `live48::biome` biome-name pair), so step 3 removed
//! duplicate tables but made nothing live — the four
//! helpers sit in the wrapped-but-not-live tier below
//! until a production caller actually calls a wrapper.
//! Earliest open adoption step is now jigsaw (step 5);
//! step 4's `direction_from_cardinal` residual has since
//! closed (redstone wave17, see latest delta above).
//! Step 4 (redstone) re-verified the same pass against
//! `redstone.rs` as it stands now, so the lane swap needs no
//! re-derivation: `horizon_direction(v)` is
//! [`bedrock_facing_direction`]`(v)` body-for-body
//! (`Direction::ALL` order is the face-id order, east fallback
//! for negative / `>= 6` / beyond-`i32` ids alike — the local
//! `v as usize` + range filter and the adapter's `i32::try_from`
//! + strict face helper fold the same inputs to `East`, pinned
//! incl. `i64::MIN`/`i64::MAX` in this file's tests);
//! `horizon_direction_id(dir)` is [`bedrock_facing_id`]`(dir)`
//! (its `unwrap_or(5)` is unreachable — `ALL` holds every
//! variant); `normalize_facing_int(v)` is the composition
//! `bedrock_facing_id(bedrock_facing_direction(v))`;
//! `facing_int_from_dir` keeps its `Pos` shape and swaps only
//! the inner lookup to `pos_dir(d).map(bedrock_facing_id)
//! .unwrap_or(5)`. One duplicate the adoption order did not
//! list: `direction_from_cardinal(s)` is
//! `s.and_then(`[`horizon_direction_from_name`]`)`
//! `.unwrap_or(HorizonDirection::East)` exactly — `None`,
//! `"east"`, bogus and upper-case spellings all fold to `East`
//! in both forms, pinned below; the fold stays in the lane
//! wrapper, the adapter helper stays strict. The entity-AABB
//! construction now has three `Aabb::new(Vec3, Vec3)` sites in
//! `redstone.rs` (sticky selection, fix-within-base, collided
//! amount; `Aabb::unit_cube` stays local, no adapter form),
//! each swapping to [`bedrock_aabb`]`([min.0, min.1, min.2],
//! [max.0, max.1, max.2])` with identical corner ordering.
//! Step 4 has since landed in the redstone lane (BH wave15;
//! re-audited 2026-12-16, qualified grep + wrapper chase, no
//! cargo) in exactly the composed forms above:
//! `horizon_direction`, `normalize_facing_int` and the inner
//! lookup of `facing_int_from_dir` call the facing pair from
//! production code (piston facing/head/push paths), and all
//! three AABB sites call [`bedrock_aabb`] inside
//! `stuck_displacement_at` / `fix_within_base_displacement_at`
//! / `piston_entity_push_amount_dirs`, reached from server
//! via `redstone::piston_entity_push_ctx` — so
//! [`bedrock_facing_direction`], [`bedrock_facing_id`] and
//! [`bedrock_aabb`] are LIVE below. One honest residual
//! remains from that wave: `horizon_direction_id`'s own
//! wrapper is still called only from redstone tests
//! (`bedrock_facing_id` is live through the other two
//! production sites, not through it). The second
//! residual has since closed: redstone wave17 swapped
//! `direction_from_cardinal` to the composed form above
//! (strict [`horizon_direction_from_name`] + east fold in
//! the wrapper), so that helper is LIVE below and step 4
//! has no remaining debt. `horizon_aabb_bounds` likewise
//! still has no redstone site; do not force-fit it.
//! Internal composition note, same rule as the POI above:
//! the three live helpers route through
//! `horizon_direction_from_face` / `bedrock_face_from_direction`
//! / `bedrock_vec_to_horizon`, which gain production reach
//! thereby but still have no qualified caller outside this
//! file, so they stay in the zero-caller tier until a lane
//! adopts them directly. (Step 3 animations has since
//! landed as wrapped-but-not-live, above; earliest open
//! step is jigsaw, step 5.)
//! Steps 5 (jigsaw) and 6
//! (structures) re-verified the same way, 2026-12-16
//! (adapter lane, qualified grep + body comparison, no
//! cargo): jigsaw still contains zero `horizon_adapter`
//! references and structures has only doc references plus
//! a test-only agreement pin (`bh_adapter_step6_prep_
//! agreement`, via an `adapter::` alias in its tests —
//! step-6 prep, adoption deliberately not landed, gated
//! on step 5), so nothing in either cluster is live and
//! the rotation/mirror/template helpers stay in the
//! zero-caller tier below (a test alias is not adoption,
//! same rule as the animations tier). Jigsaw
//! swap, composed forms only: its local `horizon_rotation`
//! is [`horizon_rotation`] body-for-body (`Rotation::ALL`
//! indexed by `rem_euclid(4)`, two call sites —
//! `Dir::rotated` and `rotated_offset`'s transform
//! argument); `Dir::rotated(rot)` is
//! `Dir::from_horizon(horizon_direction_rotated(self.horizon(),
//! rot))` (verticals pass through, pinned for every cardinal
//! x turns -5..=8 below); `Projection::saved_name` is
//! `horizon_projection_name(self.horizon())` and
//! `from_saved_name` is
//! `horizon_projection_from_name(name).map(Projection::from_horizon)`
//! (strict: `"Rigid"`/`""`/bogus refuse, no fold).
//! `Dir::horizon`/`from_horizon` and
//! `Projection::horizon`/`from_horizon` stay lane-owned.
//! Two more step-5 sites found on the 2026-12-16 re-audit
//! (adapter lane, body comparison, no cargo): `Dir::name`
//! is `bedrock_direction_name(self.horizon())` and
//! `Dir::from_name` is
//! `horizon_direction_from_name(name).map(Dir::from_horizon)`
//! — the six name strings are identical and both inverses
//! are strict scans (unknown/upper-case/empty refuse, no
//! fold; scan order differs, names are unique, so the
//! result cannot), exact name table pinned below. That
//! makes [`bedrock_direction_name`] a step-5 adoption
//! candidate; it stays in the zero-caller tier until the
//! jigsaw lane actually calls it (`horizon_direction_from_name`
//! is already LIVE via redstone, a different chain).
//! Trap kept, now with its own helper: `rotated_offset`
//! is **not** covered by [`bedrock_template_local_pos`]
//! (3-D offset, no zero-position term) — do not swap it
//! onto that helper. It is covered exactly by the
//! dedicated [`bedrock_template_offset`] (Horizon
//! `StructureTemplate::transform`, mirror `None`, pivot
//! origin, the lane's `i32::MIN` x/z clamp kept, y
//! untouched), so step 5 deletes the lane's local
//! transform+clamp instead of leaving them behind;
//! values incl. the clamped extremes pinned below. The
//! new helper is dead-but-tested until that swap lands
//! and sits in the zero-caller tier on the delete-or-wire
//! contract, wire path = step 5.
//! Structures swap (step 6, still last, still alone): local
//! `horizon_rotation` is the same `rem_euclid(4)` mapping
//! spelled as a match (identical for every `i32`, extremes
//! pinned below), `horizon_mirror` is
//! [`horizon_mirror_flip_x`], `template_local_pos` is
//! [`bedrock_template_local_pos`] with arg order
//! `x,z,sx,sz,rot,mirror` unchanged (full 7x8 corner+interior
//! table, every rot x mirror, pinned below), and
//! `rotated_template_size` is
//! [`bedrock_rotated_template_size`] (Horizon's size-swap
//! rule, equivalence-pinned to the four-corner bbox over
//! [`bedrock_template_local_pos`] — never the far corner
//! alone, which lands on a min edge under odd rotations). The cardinal
//! `xform` rotate step is
//! `bedrock_direction_name(horizon_direction_rotated(dir,
//! rot))` for its four cardinal inputs; the mirror
//! east<->west flip above it stays local (Horizon has no
//! mirror-direction entry point). One deliberate tightening
//! landed in the adapter ahead of that swap:
//! [`bedrock_template_local_pos`] clamps `i32::MIN`
//! coordinates (the clamp jigsaw already applies) and adds
//! the zero offset saturating, where the structures copy
//! panics in debug / wraps in release — unreachable from
//! template-local call sites, identical for every other
//! input, pinned below. [`bedrock_rotation_quarter_turns`]
//! and [`bedrock_mirror_flip_x`] still have no duplicate
//! site in either lane (`LeftRight` still refuses, never
//! folded); do not invent call sites for them. Step 6's
//! gate is unchanged: both structures tests green **and**
//! EXBY's phone test on village houses/torches before it
//! may be called done.
//!
//! LIVE (production-reachable chain): `bedrock_quart_from_block`
//! + `bedrock_block_from_quart` + `horizon_climate_point` +
//! `horizon_climate_target` + `HorizonParameterPoint`/
//! `HorizonTargetPoint` (biome_params / live48 biome search),
//! `horizon_item_catalog` (entities `BedrockHorizonLevel::new`,
//! catalog lend below; plus, re-verified 2026-12-16, the fox
//! food facts in entities and mob_passive under the default-on
//! `bedrock_horizon_gameplay` cfg — same lend, no new helper),
//! `bedrock_mob_to_horizon` (entities
//! `horizon_mob_id` in the level builder),
//! `horizon_poi_for_block` (villager `poi_for_block`),
//! `modified_cost_count` (villager `TradeOffer::modified_cost`),
//! `shield_rules` + `shield_blocked_damage` (player shield
//! path; `shield_rules` also via inventory
//! `shield_durability_loss` <- `damage_shield_at` <- server,
//! re-verified 2026-12-16), `mining_progress` (server
//! `break_speed`),
//! `horizon_difficulty` + `BedrockFood::tick` (player hunger
//! drain: server `tick_player_survival` ->
//! `Player::tick_survival` -> `gameplay::exhaustion_drain_plan`,
//! drain-only, see `BedrockFood::tick`),
//! `BedrockCooldowns::{add,is_on_cooldown,tick}`
//! (player/server item cooldowns), `parse_bedrock_dimension`
//! + `bedrock_dimension_name_or_overworld` (commands
//! `/dimension`, `execute in`, `execute if/unless
//! dimension`; the `server.rs` `"end"`-spelling
//! `dimension_name` is a different function and was not
//! swapped), `bedrock_facing_direction` + `bedrock_facing_id`
//! + `bedrock_aabb` (redstone step 4 / BH wave15: piston
//! facing/head/push wrappers and the three piston entity-AABB
//! sites, reached from server via
//! `redstone::piston_entity_push_ctx`),
//! `horizon_direction_from_name` (redstone wave17:
//! `direction_from_cardinal` = strict helper + east fold
//! in the wrapper, reached via `dir_from_cardinal` from
//! repeater/comparator output, observer facing, and
//! torch/lever attachment), `horizon_rotation` +
//! `horizon_direction_rotated` (jigsaw step 5:
//! `Connector::rotated_offset` / `Dir::rotated`, reached
//! from production `assemble_core`; structures
//! `rotate_props` too), `bedrock_template_local_pos` +
//! `bedrock_rotated_template_size` (structures step 6:
//! template stamp sites / `template_size`; candidate
//! until EXBY's village phone test). Types named only inside
//! those chains (`BedrockFood`, `BedrockCooldowns`) are live
//! as values, not as a blanket module claim.
//!
//! WRAPPED BUT NOT LIVE (qualified caller exists, but it is a
//! test-only / explicitly-not-swapped wrapper — do not report
//! these as wired): `horizon_entity_loot_table` (entities
//! `horizon_entity_loot_table_id`, tests only),
//! `damage_after_reduction`/`DamageInputs` (entities
//! `horizon_damage_after_reduction`, tests only; Bedrock flat
//! player armor stays live), `destroy_speed_modifiers`
//! (items `dig_speed`, tests only — but it and the live
//! player `mining_modifiers` both construct through
//! Horizon's `DestroySpeedModifiers::from_effects`, so the
//! field formulas are single-owned and live via player;
//! see [`destroy_speed_modifiers`]), `FallTracker::step`
//! (player `horizon_fall_step`, tests only; peak-Y tracker
//! stays live), `BedrockCooldowns::is_empty` (player tests
//! only), `bedrock_dimension_id` (imported by commands.rs
//! but called there only from its tests; its production
//! reach is internal, via the live
//! `parse_bedrock_dimension`),
//! `horizon_use_animation_name` /
//! `horizon_use_animation_from_name` /
//! `horizon_arm_pose_name` / `horizon_arm_pose_from_name`
//! (animations step 3 landed: the four `UseKind`/`ArmPose`
//! wrappers delegate here and the local tables are gone,
//! but the wrappers are called only from animations
//! tests — no production caller yet, re-audited
//! 2026-12-16), `bedrock_block_centre` (animations
//! `block_centre` delegates here, local `pos as f32 + 0.5`
//! deleted; but that wrapper's only callers are the
//! planner-only `emit::door_toggle_edge` /
//! `emit::block_place_fallback` constructors plus
//! animations tests — zero callers of either constructor
//! outside `animations.rs`, and the one landed emit
//! constructor in server, `goat_horn_variant`, does not
//! use it — so nothing became live, re-audited
//! 2026-12-16, qualified grep + wrapper chase, no cargo),
//! `horizon_projection_name` /
//! `horizon_projection_from_name` (jigsaw step 5 landed:
//! `Projection::saved_name`/`from_saved_name` delegate
//! here and the local scan is gone, but the wrappers are
//! called only from jigsaw tests — no production caller
//! yet, re-audited 2026-12-16).
//! The entities copies of `modified_cost_count` /
//! `horizon_poi_for_block` wrappers are likewise test-only;
//! those two helpers are live only through villager.rs.
//!
//! Zero qualified production callers outside this file at
//! wave-6 audit — owed delete-or-wire (contract below), they
//! change no live behaviour until then:
//! `bedrock_item_to_horizon`, `bedrock_block_to_horizon`,
//! `horizon_item_to_bedrock`, `horizon_block_to_bedrock`,
//! `bedrock_item_aux_to_horizon`, `horizon_item_to_bedrock_aux`,
//! `horizon_mob_to_bedrock`, `horizon_block_loot_table`,
//! `horizon_game_mode`, `bedrock_game_mode`,
//! `horizon_game_mode_from_name`, `bedrock_game_mode_name`,
//! `bedrock_difficulty`, `horizon_equipment_slot`,
//! `bedrock_equipment_slot_name`,
//! `bedrock_equipment_inventory_slot`,
//! `horizon_equipment_slot_from_inventory`,
//! `BedrockFood::{eat,eat_with_modifier,needs_food,
//! has_enough_food,enough_food_for_manoeuvres,can_eat,
//! add_exhaustion}`, `consume_ticks`, `consume_should_emit`,
//! `BedrockCooldowns::{add_seconds,percent,remove,remaining}`, `ImmunityInputs`, `player_damage_immune`,
//! `entity_invulnerable`, `base_damage_immune`,
//! `living_damage_immune`, `non_server_player_damage_immune`,
//! `mining_destroy_speed`, `mining_ticks`, `enchant_level_name`,
//! `boat_wood`, `clamp_boat_rider_yaw`, `boat_dimensions`,
//! `boat_chest_slots`,
//! `cart_kind`, `cart_dimensions`, `cart_push_from`, `cart_seat`,
//! `cart_is_destroyed`, `tnt_cart_ignites_by_collision`,
//! `furnace_cart_fuel_after`,
//! `bedrock_pos_to_horizon`,
//! `horizon_pos_to_bedrock`, `bedrock_vec_to_horizon`,
//! `horizon_vec_to_bedrock`, `horizon_block_containing`,
//! `bedrock_chunk_to_horizon`,
//! `horizon_chunk_to_bedrock`, `horizon_chunk_of_block`,
//! `horizon_section_of_block`, `bedrock_chunk_origin`,
//! `horizon_dimension`, `bedrock_dimension_name`,
//! `horizon_dimension_from_name`,
//! `horizon_direction_from_face`, `bedrock_face_from_direction`,
//! `bedrock_direction_name`,
//! `bedrock_pos_offset`, `bedrock_block_state_to_horizon_world`,
//! `horizon_world_block_state_to_bedrock`,
//! `horizon_mob_to_bedrock_strict`, `bedrock_mob_is_horizon_known`,
//! `MOB_RENAMES` (doc reference only), `mob_rename`,
//! `mob_unrename`, `normalize_bedrock_entity_kind`,
//! `normalize_bedrock_entity_kind_expanded`,
//! `bedrock_rotation_quarter_turns`,
//! `horizon_mirror_flip_x`,
//! `bedrock_mirror_flip_x`,
//! `bedrock_template_offset`,
//! `horizon_aabb_bounds`,
//! `bedrock_dimension_name_end_or_overworld` and
//! `bedrock_guardian_shulker_metadata_dirty_keys`
//! (entities lane: wire where owner/target/lead state
//! changes are turned into `MobMetadataDirty`, or delete),
//! plus the re-exported
//! types other than `HorizonParameterPoint`/`HorizonTargetPoint`.
//!
//! # Delete-or-wire contract for dead helpers
//!
//! Every helper above the LIVE tier is on exactly one path,
//! decided by its owning lane + integrator, never by inertia:
//! (a) WIRE: the lane deletes its local duplicate, calls the
//! adapter from production-reachable code, and a test pins
//! identical behaviour (or the deliberate change, named like
//! `normalize_bedrock_entity_kind_expanded`); only then does
//! the helper move to LIVE in this ledger, in the same change.
//! (b) DELETE: integrator removes helper + its tests once a
//! qualified grep shows zero production callers **and** zero
//! doc references pointing at it (the `MOB_RENAMES` dangling-
//! reference lesson); deleting from this file alone while a
//! lane is mid-adoption is forbidden — coordinate first.
//! (c) KEEP-AS-CONTRACT, only with a named reason recorded
//! here: `MOB_RENAMES` (pinned data view, registry decides),
//! `normalize_bedrock_entity_kind{,_expanded}` and
//! `bedrock_dimension_name_end_or_overworld` (behaviour traps
//! awaiting a lane decision), `horizon_item_catalog` lend
//! (live, below). "Might be useful" is not a reason. No new
//! dead helper lands without its lane + wire/delete path
//! named in its doc comment.
//!
//! Horizon is Java-shaped; Bedrock 1.21.50 (protocol 766) values and
//! names win where they differ. All Bedrock<->Horizon name, aux and
//! block-state translation is delegated to `crate::registry` (the
//! single table, validated against `data/`); this module keeps no
//! aux/state tables of its own and no rename table that decides
//! anything — [`MOB_RENAMES`] is a pinned, test-checked view of the
//! registry's entity renames for lanes that need the divergent
//! pairs as data, while every actual translation still goes
//! through the registry — only the `Identifier` /
//! plain-data shapes the vendored crates take. That makes mapping
//! strict: an id that is not a registered Bedrock block/item/entity,
//! a Bedrock-only id, or an aux/meta-carrying legacy id without its
//! aux (`minecraft:dye`, `minecraft:banner`, `minecraft:skull`,
//! `minecraft:bed`, ...) maps to `None` rather than a guessed
//! passthrough; callers resolve aux through `crate::registry`
//! (`bedrock_item_aux_to_horizon`) first. (Generic
//! `standing_sign`/`wall_sign`/`trapdoor`/`fence_gate` are oak in
//! the registry table, not aux-dependent.)
//! - Loot: only the Java loot-table *id* layout is adapted. No
//!   Java datapack loot tables ship in this repo, so no table is loaded or rolled here; Bedrock drop tables in
//!   `items.rs`/`entities.rs` remain the live path.

use std::convert::Infallible;

// Types appearing in this module's signatures are re-exported so
// callers need not import the vendored crates directly just to name
// an adapter return value; the types themselves stay Horizon's.
pub use horizon_core::equipment_slot::EquipmentSlot;
pub use horizon_core::game_mode::GameMode;
pub use horizon_core::identifier::Identifier;
pub use horizon_gameplay::minecarts::CartKind;
pub use horizon_items::mining::DestroySpeedModifiers;
pub use horizon_world::blocking_rules::BlockingRules;
pub use horizon_world::food::Difficulty as HorizonDifficulty;
pub use horizon_world::poi::PoiType as HorizonPoiType;
use horizon_world::blocking_rules::TypeMatchWorld;
use horizon_world::chunk::BlockState;
use horizon_world::damage_immunity::{
    DamageRule, ImmunityTag, ImmunityWorld,
};
use horizon_world::damage_reduction::{Bypass, DamageReductionWorld};
use horizon_world::food::{FoodData, FoodWorld};
use horizon_world::player_food::StoredPlayerFood;
use horizon_items::cooldowns::{Cooldowns, UseCooldown};

// ---------------------------------------------------------------------------
// Name / aux / block-state mapping: delegated to crate::registry
// ---------------------------------------------------------------------------

// No `short_name` wrapper here: `inventory::gameplay::short_name`
// is the canonical owner and internal uses call it directly
// (wave-6 audit deleted the dead duplicate wrapper).

/// Registry translation results are full `minecraft:x` strings; the
/// vendored crates take a validated `Identifier`. `parse_namespaced`
/// (not `from_parts`) so an empty namespace/path can never slip in.
fn identifier(full: &str) -> Option<Identifier> {
    Identifier::parse_namespaced(full)
}

/// Horizon (Java) item id for a Bedrock item name, as a validated
/// `horizon_core` identifier. Accepts `minecraft:x` or bare `x`.
/// Item table first, then block table (the two differ, e.g. legacy
/// item `tallgrass` has no same-name block, Bedrock block `reeds`
/// has no same-name item), both in `crate::registry`. Item-first
/// matters where one Bedrock name is both an item and a different
/// block: item `beetroot` is the food (Java `beetroot`), not the
/// crop block (Java `beetroots`), and item `snow` is the layer
/// (Java `snow`), not the full block (Java `snow_block`); block
/// callers use [`bedrock_block_to_horizon`] for those. The registry
/// item lookup falls through to its block-rename table, so those
/// two item ids are pinned here after the item-existence check.
/// Strict: aux-dependent legacy ids, Bedrock-only ids and ids that
/// are not registered at all return `None` (no passthrough guess).
/// Bedrock `*_double_slab` maps to the Java slab (double is a block
/// state in Java; see `crate::registry` block-state translation).
pub fn bedrock_item_to_horizon(name: &str) -> Option<Identifier> {
    bedrock_item_to_horizon_name(name).and_then(|full| identifier(&full))
}

/// String form of [`bedrock_item_to_horizon`] for callers that
/// only need the resolved `minecraft:x` spelling (cooldown
/// group keys, boat/cart name matching): the registry already
/// hands back that string, so routing it through a validated
/// `Identifier` and back with `to_string` allocated an
/// `Arc` plus a second string on every call — including the
/// live shield-cooldown gate, which resolves its group per
/// check. The registry only ever returns `minecraft:` plus a
/// registered/rename-table path, so the spelling is the same
/// one `bedrock_item_to_horizon(..).to_string()` produced
/// (pinned by test); the public wrapper above keeps the
/// `Identifier` validation for callers that need the type.
fn bedrock_item_to_horizon_name(name: &str) -> Option<String> {
    let reg = crate::registry::registry();
    let pinned = match name {
        "beetroot" | "minecraft:beetroot" => Some("minecraft:beetroot"),
        "snow" | "minecraft:snow" => Some("minecraft:snow"),
        _ => None,
    };
    if let Some(full) = pinned {
        if reg.item_by_name.contains_key(full) {
            return Some(full.to_string());
        }
    }
    reg.bedrock_item_to_horizon(name)
        .or_else(|| reg.bedrock_block_to_horizon(name))
}

/// Horizon (Java) block id for a Bedrock block name: the block
/// table first, then the item table as a fallback for item-form
/// names. Separate from [`bedrock_item_to_horizon`] so a block
/// caller never gets the item meaning of a shared name (block
/// `beetroot` -> `beetroots`, block `snow` -> `snow_block`).
pub fn bedrock_block_to_horizon(name: &str) -> Option<Identifier> {
    let reg = crate::registry::registry();
    reg.bedrock_block_to_horizon(name)
        .or_else(|| reg.bedrock_item_to_horizon(name))
        .and_then(|full| identifier(&full))
}

/// Bedrock item/block id (`minecraft:x`) for a Horizon (Java) id,
/// via the registry item table, then block table. Infallible for
/// signature compatibility: a Java id with no Bedrock counterpart at
/// 1.21.50 passes through as `minecraft:<path>` (existence is the
/// caller's problem, as before); registered ids resolve to the
/// canonical Bedrock form (e.g. `dirt_path` -> `grass_path`).
/// A foreign-namespace id (`custom:apple`) is not a vanilla Java
/// id: it passes through verbatim, never re-namespaced onto the
/// Bedrock `minecraft:apple` it merely shares a path with (the
/// reverse of the forward wrappers' strict namespace rule).
pub fn horizon_item_to_bedrock(id: &Identifier) -> String {
    if id.namespace() != "minecraft" {
        return id.to_string();
    }
    let reg = crate::registry::registry();
    reg.horizon_item_to_bedrock(id.path())
        .or_else(|| reg.horizon_block_to_bedrock(id.path()))
        .unwrap_or_else(|| format!("minecraft:{}", id.path()))
}

/// Bedrock block id (`minecraft:x`) for a Horizon (Java) block id,
/// via the registry block table, then item table. Block-first
/// counterpart of [`horizon_item_to_bedrock`]: Java block `snow`
/// is Bedrock `snow_layer` and `snow_block` is Bedrock `snow`,
/// where the item wrapper answers `snow` for both. Infallible for
/// the same signature-compatibility reason as the item wrapper,
/// foreign-namespace verbatim passthrough included.
pub fn horizon_block_to_bedrock(id: &Identifier) -> String {
    if id.namespace() != "minecraft" {
        return id.to_string();
    }
    let reg = crate::registry::registry();
    reg.horizon_block_to_bedrock(id.path())
        .or_else(|| reg.horizon_item_to_bedrock(id.path()))
        .unwrap_or_else(|| format!("minecraft:{}", id.path()))
}

/// Horizon (Java) item id for an aux/meta-carrying legacy Bedrock
/// item (`minecraft:dye` aux 1 -> `minecraft:red_dye`,
/// `minecraft:boat` aux 1 -> `minecraft:spruce_boat`), via the
/// registry aux table. This is the resolution path the strict
/// name-only wrappers above refuse to guess; unknown aux and
/// runtime-id aux families (spawn egg / monster egg) are `None`.
pub fn bedrock_item_aux_to_horizon(name: &str, aux: i32) -> Option<Identifier> {
    crate::registry::registry()
        .bedrock_item_aux_to_horizon(name, aux)
        .and_then(|full| identifier(&full))
}

/// (Bedrock item id, aux) for a Horizon (Java) item id, via the
/// registry aux table: colour/skull families collapse to their
/// legacy aux form, everything else is aux 0 via the name map.
/// `None` when the Java id has no Bedrock item at 1.21.50, and
/// for a foreign-namespace id (`custom:red_dye` is not the
/// vanilla dye family, however its path spells).
pub fn horizon_item_to_bedrock_aux(id: &Identifier) -> Option<(String, i32)> {
    if id.namespace() != "minecraft" {
        return None;
    }
    crate::registry::registry().horizon_item_to_bedrock_aux(id.path())
}

// ---------------------------------------------------------------------------
// GeyserMC mapping crosswalk (registry-aux source S3)
// ---------------------------------------------------------------------------
//
// Geyser's `items.json` (GeyserMC/mappings, MIT) pairs each Java
// item id with a Bedrock identifier **and Bedrock aux data**
// (`bedrock_identifier` + `bedrock_data`) — structurally the exact
// table `crate::registry` asserts, which makes it the independent
// machine-readable crosswalk named as source S3 in
// `docs/audit-freeze/registry-aux.md`. Pinned upstream state when
// this surface landed: commit
// `03224e6f18805cfccff3bea37770320cb62193d2`, generated for Java
// 26.3 / Bedrock 1.26.70. That is **not** this registry's target
// (Bedrock 1.21.50 / protocol 766), so a Geyser pair is a second
// opinion, never ground truth: agreement does not flip
// `registry::AUX_ORDER_VERIFIED`, and a Geyser/registry
// disagreement is adjudicated by the live BDS probe (S2), not by
// either table. No Geyser table is vendored here and this module
// still owns no aux table of its own — the caller (the S3 sourcing
// lane) supplies pairs, this surface only classifies them against
// the registry, in Geyser's own shape. Wire/delete path: when the
// sourcing lane lands its checked-in artifact, either it calls
// [`geyser_item_crosswalk`] per slot or this surface is deleted
// with the lane's verdict recorded; it is not live gameplay code
// and must not be cited as such.

/// One Geyser `items.json` pair, in Geyser's shape: a Java item id
/// (`minecraft:x` or bare `x`) mapped to a Bedrock identifier plus
/// its aux/data value. Plain borrowed data; the caller owns the
/// table it came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GeyserItemMapping<'a> {
    pub java: &'a str,
    pub bedrock: &'a str,
    pub bedrock_data: i32,
}

/// Verdict of one [`GeyserItemMapping`] against the registry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GeyserCrosswalk {
    /// Registry resolves the Bedrock id+data to exactly the Java
    /// id Geyser asserts.
    Agree,
    /// Agreement, but the slot is a labelled unverified guess in
    /// the registry (`registry::AUX_UNVERIFIED_GUESSES`, today
    /// `banner_pattern` aux 8/9 flow/guster). Geyser agreement is
    /// one more opinion for the sourcing lane to weigh; it does
    /// not by itself promote the guess to sourced fact.
    AgreeUnverifiedGuess,
    /// Registry resolves the Bedrock id+data, but to a different
    /// Java id than Geyser asserts. Carries the registry's answer
    /// so the lane can diff without re-resolving. Adjudication is
    /// the BDS probe (S2), per the S3 rule above.
    Disagree { registry_java: String },
    /// Registry cannot resolve the Bedrock id+data at all
    /// (unregistered, Bedrock-only, unknown aux, or a
    /// foreign-namespace Java id): no verdict either way, and
    /// never silently counted as agreement.
    Uncovered,
}

/// Bare path of a `minecraft:x` / `x` id; `None` for a
/// foreign-namespace id, which is not a vanilla pair member.
/// A malformed path is likewise not a vanilla id: a second
/// `:` (`minecraft:red_dye:extra`) used to slip through as
/// the path `red_dye:extra`, and upper-case / space-bearing
/// spellings (`minecraft:RED_DYE`, `minecraft:red dye`) as
/// themselves, so the crosswalk classified the pair
/// `Disagree` — as if Geyser had asserted a real Java id
/// the registry answered differently — instead of
/// `Uncovered` (no verdict on a malformed pair). The path
/// must be a valid identifier path (lower-case letters,
/// digits, `_`, `-`, `.`, `/`); a valid-form id the
/// registry answers differently (`minecraft:red-dye`)
/// still disagrees, exactly as before.
fn vanilla_short(id: &str) -> Option<&str> {
    let path = match id.split_once(':') {
        Some(("minecraft", path)) => path,
        Some(_) => return None,
        None => id,
    };
    (!path.is_empty()
        && path
            .bytes()
            .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-' | b'.' | b'/')))
    .then_some(path)
}

/// Java item id for a Bedrock identifier + data value, in
/// Geyser's shape and strict like Geyser's table: aux-carrying
/// legacy ids resolve through their data value
/// (`dye` data 1 -> `red_dye`), everything else through the name
/// map. `None` when the pair names no registered Bedrock item —
/// no passthrough guess.
pub fn geyser_bedrock_item_to_java(
    bedrock: &str,
    bedrock_data: i32,
) -> Option<Identifier> {
    bedrock_item_aux_to_horizon(bedrock, bedrock_data)
        .or_else(|| {
            (bedrock_data == 0)
                .then(|| bedrock_item_to_horizon(bedrock))
                .flatten()
        })
}

/// (Bedrock identifier, data) for a Java item id, in Geyser's
/// shape: colour/skull families collapse to their legacy aux form
/// (`red_dye` -> (`minecraft:dye`, 1)), everything else is data 0
/// via the name map. Strict counterpart of the infallible
/// [`horizon_item_to_bedrock`]: a Java id with no Bedrock
/// counterpart, or a foreign-namespace id, is `None`, never a
/// passthrough that would fabricate a Geyser pair.
pub fn geyser_java_item_to_bedrock(java: &str) -> Option<(String, i32)> {
    let id = identifier(&format!("minecraft:{}", vanilla_short(java)?))?;
    horizon_item_to_bedrock_aux(&id)
}

/// Classify one Geyser pair against the registry (see the section
/// note for provenance and the second-opinion rule).
pub fn geyser_item_crosswalk(mapping: GeyserItemMapping<'_>) -> GeyserCrosswalk {
    let Some(java_short) = vanilla_short(mapping.java) else {
        return GeyserCrosswalk::Uncovered;
    };
    let Some(registry_java) =
        geyser_bedrock_item_to_java(mapping.bedrock, mapping.bedrock_data)
    else {
        return GeyserCrosswalk::Uncovered;
    };
    if registry_java.path() != java_short {
        return GeyserCrosswalk::Disagree {
            registry_java: registry_java.to_string(),
        };
    }
    let bedrock_short = vanilla_short(mapping.bedrock).unwrap_or(mapping.bedrock);
    if crate::registry::AUX_UNVERIFIED_GUESSES.iter().any(
        |(family, aux, _)| *family == bedrock_short && *aux == mapping.bedrock_data,
    ) {
        return GeyserCrosswalk::AgreeUnverifiedGuess;
    }
    GeyserCrosswalk::Agree
}

/// Horizon (Java) entity id for a Bedrock mob/entity name, via the
/// registry entity table (validated against the 129 actor
/// identifiers). Bedrock-only entities (`player`, `npc`, `agent`,
/// generic `boat`/`chest_boat`, ...) and unregistered names return
/// `None`.
pub fn bedrock_mob_to_horizon(name: &str) -> Option<Identifier> {
    crate::registry::registry()
        .bedrock_entity_to_horizon(name)
        .and_then(|full| identifier(&full))
}

/// Bedrock entity short name for a Horizon (Java) entity id, via the
/// registry entity table (canonical form, e.g. `villager` ->
/// `villager_v2`, `oak_boat` -> `boat`). Infallible: a vanilla
/// id with no Bedrock counterpart passes through as its path; a
/// foreign-namespace id passes through verbatim (`custom:zombie`
/// must not alias the Bedrock `zombie` short name).
pub fn horizon_mob_to_bedrock(id: &Identifier) -> String {
    if id.namespace() != "minecraft" {
        return id.to_string();
    }
    horizon_mob_to_bedrock_strict(id).unwrap_or_else(|| id.path().to_string())
}

/// Java loot-table id layout for a Bedrock mob (`minecraft:entities/
/// zombie`) or block (`minecraft:blocks/stone`). Id mapping only: no
/// loot table is loaded or rolled here (see module docs).
pub fn horizon_entity_loot_table(bedrock_mob: &str) -> Option<String> {
    let id = bedrock_mob_to_horizon(bedrock_mob)?;
    Some(format!("minecraft:entities/{}", id.path()))
}

pub fn horizon_block_loot_table(bedrock_block: &str) -> Option<String> {
    let id = bedrock_block_to_horizon(bedrock_block)?;
    Some(format!("minecraft:blocks/{}", id.path()))
}

// ---------------------------------------------------------------------------
// Game mode / difficulty / equipment slot
// ---------------------------------------------------------------------------

/// Strict Horizon game mode for a Bedrock gamemode id (0..=3). Unlike
/// `gameplay::normalize_gamemode` this does not clamp: an out-of-range
/// id is `None`, so callers that must not invent a privileged mode can
/// tell. Existing clamping call sites keep their semantics.
pub fn horizon_game_mode(bedrock_id: i32) -> Option<GameMode> {
    // Identical strict mapping already owned by gameplay; delegate
    // rather than restate `GameMode::from_id` here.
    crate::inventory::gameplay::horizon_game_mode(bedrock_id)
}

pub fn bedrock_game_mode(mode: GameMode) -> i32 {
    mode.id()
}

/// Horizon game mode for an exact vanilla mode name (`survival`,
/// `creative`, `adventure`, `spectator`), Horizon's
/// `GameMode::from_name` direct: case-sensitive, no numeric or
/// abbreviated forms.
pub fn horizon_game_mode_from_name(name: &str) -> Option<GameMode> {
    GameMode::from_name(name)
}

/// Vanilla mode name for a Horizon game mode, `GameMode::name`
/// direct (the spelling Bedrock commands accept too).
pub fn bedrock_game_mode_name(mode: GameMode) -> &'static str {
    mode.name()
}

/// Horizon difficulty for a Bedrock difficulty id (0 peaceful ..
/// 3 hard, as in `mob_hostile::{PEACEFUL,EASY,NORMAL,HARD}`).
pub fn horizon_difficulty(bedrock_id: i32) -> Option<HorizonDifficulty> {
    Some(match bedrock_id {
        0 => HorizonDifficulty::Peaceful,
        1 => HorizonDifficulty::Easy,
        2 => HorizonDifficulty::Normal,
        3 => HorizonDifficulty::Hard,
        _ => return None,
    })
}

/// Bedrock difficulty id (0 peaceful .. 3 hard) for a Horizon
/// difficulty; exact inverse of [`horizon_difficulty`].
pub fn bedrock_difficulty(difficulty: HorizonDifficulty) -> i32 {
    // Derived from `horizon_difficulty` so the id table has one
    // source; every variant is covered by 0..=3.
    (0..=3)
        .find(|id| horizon_difficulty(*id) == Some(difficulty))
        .expect("every HorizonDifficulty has a Bedrock id")
}

/// Horizon equipment slot for a Bedrock slot name as used across this
/// codebase (`mainhand`, `offhand`, `head`, `chest`, `legs`, `feet`,
/// plus mob `body`/`saddle`), bare or `minecraft:`-prefixed. Names
/// match Horizon's loot `EQUIPMENT_SLOTS` order strings. A foreign
/// namespace (`custom:chest`) is `None`, never stripped to its path —
/// the strict namespace rule every other name helper here follows.
pub fn horizon_equipment_slot(bedrock_name: &str) -> Option<EquipmentSlot> {
    // Canonical names come from `bedrock_equipment_slot_name`
    // (single source); only the aliases live here. The namespace
    // gate is `minecraft_short`, not gameplay's rsplit
    // `short_name`, which aliased any `ns:chest` onto the slot.
    let name = minecraft_short(bedrock_name)?;
    EquipmentSlot::from_name(name)
        .or_else(|| match name {
            "main_hand" | "hand" => Some(EquipmentSlot::MainHand),
            "off_hand" => Some(EquipmentSlot::OffHand),
            "boots" => Some(EquipmentSlot::Feet),
            "leggings" => Some(EquipmentSlot::Legs),
            "chestplate" => Some(EquipmentSlot::Chest),
            "helmet" => Some(EquipmentSlot::Head),
            _ => None,
        })
}

pub fn bedrock_equipment_slot_name(slot: EquipmentSlot) -> &'static str {
    // Names are Horizon's single owner (`EquipmentSlot::NAMES`).
    slot.name()
}

/// Java inventory-menu slot index for a Horizon equipment slot,
/// `EquipmentSlot::inventory_slot` direct (`None` for the main
/// hand, which has no fixed menu index; offhand 40, armor 36..=39,
/// body 41, saddle 42).
pub fn bedrock_equipment_inventory_slot(slot: EquipmentSlot) -> Option<usize> {
    slot.inventory_slot()
}

/// Horizon equipment slot for a Java inventory-menu slot index,
/// `EquipmentSlot::from_inventory_slot` direct; hotbar/main-hand
/// indices and anything outside 36..=42 are `None`.
pub fn horizon_equipment_slot_from_inventory(index: i32) -> Option<EquipmentSlot> {
    EquipmentSlot::from_inventory_slot(index)
}

// ---------------------------------------------------------------------------
// Combat: armor / toughness / EPF / Resistance via Horizon directly
// ---------------------------------------------------------------------------

/// Bedrock-side inputs for Horizon's damage-reduction dispatch:
/// Horizon's plain-data owner type itself
/// (`horizon_world::damage_reduction::PlainDamageInputs`), aliased
/// so existing callers keep one name. The adapter struct and
/// sanitization that used to duplicate it here are deleted.
pub type DamageInputs =
    horizon_world::damage_reduction::PlainDamageInputs;

/// Full vanilla reduction chain (armor+toughness, then Resistance,
/// then protection EPF) computed by Horizon
/// (`damage_reduction::plain_after_reduction` -> copied
/// `after_armor` + `after_magic`). Live through the player path
/// (`gameplay::damage_after_armor`) and the mob path
/// (`entities` damage), which call the same owner directly; this
/// facade keeps the adapter name for its remaining callers/tests.
pub fn damage_after_reduction(amount: f64, inputs: DamageInputs) -> f64 {
    horizon_world::damage_reduction::plain_after_reduction(amount, inputs)
}

// ---------------------------------------------------------------------------
// Food: Horizon FoodData state + tick
// ---------------------------------------------------------------------------

/// Events Horizon's food tick asks the world to perform, collected
/// for the Bedrock caller to apply (heal / starvation damage).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FoodEvent {
    Heal(f32),
    Starve(f32),
}

/// Bedrock player hunger state backed directly by Horizon's
/// `FoodData` (hunger 0..=20, saturation, exhaustion, regen timer).
#[derive(Clone, Debug)]
pub struct BedrockFood {
    pub data: FoodData,
    pub difficulty: HorizonDifficulty,
    pub natural_regeneration: bool,
    pub health: f32,
    pub max_health: f32,
    pub events: Vec<FoodEvent>,
}

impl Default for BedrockFood {
    fn default() -> Self {
        Self {
            data: FoodData::default(),
            difficulty: HorizonDifficulty::Normal,
            natural_regeneration: true,
            health: 20.0,
            max_health: 20.0,
            events: Vec::new(),
        }
    }
}

struct FoodTickWorld<'a> {
    difficulty: HorizonDifficulty,
    natural_regeneration: bool,
    health: f32,
    max_health: f32,
    events: &'a mut Vec<FoodEvent>,
}

impl FoodWorld for FoodTickWorld<'_> {
    type Error = Infallible;
    type Level = ();
    fn level(&mut self, _food: &mut FoodData) -> Result<(), Infallible> {
        Ok(())
    }
    fn difficulty(
        &mut self,
        _level: (),
        _food: &mut FoodData,
    ) -> Result<HorizonDifficulty, Infallible> {
        Ok(self.difficulty)
    }
    fn natural_regeneration(
        &mut self,
        _level: (),
        _food: &mut FoodData,
    ) -> Result<bool, Infallible> {
        Ok(self.natural_regeneration)
    }
    fn is_hurt(&mut self, _food: &mut FoodData) -> Result<bool, Infallible> {
        Ok(self.health < self.max_health)
    }
    fn heal(&mut self, _food: &mut FoodData, amount: f32) -> Result<(), Infallible> {
        self.events.push(FoodEvent::Heal(amount));
        Ok(())
    }
    fn health(&mut self, _food: &mut FoodData) -> Result<f32, Infallible> {
        Ok(self.health)
    }
    fn hurt_starvation(
        &mut self,
        _level: (),
        _food: &mut FoodData,
        amount: f32,
    ) -> Result<(), Infallible> {
        self.events.push(FoodEvent::Starve(amount));
        Ok(())
    }
}

impl BedrockFood {
    /// Shared corrupt-input guard for [`Self::eat`] /
    /// [`Self::eat_with_modifier`] (both zero-caller today, module
    /// ledger). Horizon's `eat_properties` adds nutrition with
    /// `wrapping_add` before clamping to `0..=20`, so a corrupt
    /// huge nutrition (`eat(f32::INFINITY, ..)`,
    /// `eat_with_modifier(i32::MAX, ..)`) wrapped past the cap
    /// and clamped to **0** — eating starved the player — and a
    /// NaN saturation gain (or a NaN saturation already stored)
    /// poisoned saturation to NaN for good. Clamping nutrition
    /// to `-20..=20` and the stored hunger to `0..=20` first is
    /// behaviour-identical for every valid state and nutrition
    /// (the result is clamped to `0..=20` either way), and a
    /// NaN saturation reads as no gain / no stored saturation;
    /// infinite saturation still caps at the new hunger level
    /// in Horizon, exactly as before. Horizon's cap is upper
    /// only, so a corrupt negative gain (`eat(.., -inf)`, or
    /// `eat_with_modifier(i32::MIN, ..)` whose gain is computed
    /// from the unclamped nutrition, about -3.4e9) used to store
    /// a hugely negative saturation no later meal could repay;
    /// the result floors at 0 below, the vanilla saturation
    /// invariant. A finite negative gain still reduces stored
    /// saturation, just never below that floor, and every valid
    /// state is unchanged.
    fn eat_guarded(&mut self, nutrition: i32, saturation: f32) {
        self.data.food = self.data.food.clamp(0, 20);
        if self.data.saturation.is_nan() {
            self.data.saturation = 0.0;
        }
        let saturation = if saturation.is_nan() { 0.0 } else { saturation };
        self.data
            .eat_properties(nutrition.clamp(-20, 20), saturation);
        // Upper cap only in Horizon (see above): floor the
        // stored saturation at 0 so a corrupt negative gain
        // cannot poison it below the vanilla invariant. The
        // negated comparison also catches a NaN result (a
        // stored `+inf` meeting a `-inf` gain).
        if !(self.data.saturation >= 0.0) {
            self.data.saturation = 0.0;
        }
    }

    /// Eat a Bedrock food item's (hunger, saturation) pair through
    /// Horizon's `FoodData::eat_properties` (saturation capped at the
    /// new hunger level, hunger capped at 20).
    pub fn eat(&mut self, hunger: f32, saturation: f32) {
        self.eat_guarded(hunger as i32, saturation);
    }

    /// Eat by (nutrition, saturation *modifier*) through Horizon's
    /// `FoodData::eat` (saturation gained is
    /// `nutrition * modifier * 2`, then capped as in [`Self::eat`]);
    /// the form Java food definitions carry. The saturation gain
    /// is computed from the unclamped nutrition, as Horizon's
    /// `eat` does, so a corrupt huge nutrition still saturates
    /// to the cap instead of wrapping hunger to 0.
    pub fn eat_with_modifier(&mut self, nutrition: i32, saturation_modifier: f32) {
        self.eat_guarded(nutrition, nutrition as f32 * saturation_modifier * 2.0);
    }

    /// Hunger below 20, Horizon's `FoodData::needs_food` direct.
    pub fn needs_food(&self) -> bool {
        self.data.needs_food()
    }

    /// Hunger above 6 (can sprint / natural-regen gate), Horizon's
    /// `FoodData::has_enough_food` direct.
    pub fn has_enough_food(&self) -> bool {
        self.data.has_enough_food()
    }

    /// Horizon's `player_food::enough_food_for_manoeuvres` over the
    /// stored state: enough food, or flight allowed.
    pub fn enough_food_for_manoeuvres(&mut self, may_fly: bool) -> bool {
        let mut stored =
            StoredPlayerFood::server(&mut self.data, false, may_fly);
        horizon_world::player_food::enough_food_for_manoeuvres(&mut stored)
            .unwrap_or(false)
    }

    /// Can this player eat now? Horizon `player_food::can_eat` over
    /// the stored state (invulnerable/creative or always-edible or
    /// actually hungry).
    pub fn can_eat(&mut self, always_edible: bool, invulnerable: bool) -> bool {
        let mut stored =
            StoredPlayerFood::server(&mut self.data, invulnerable, false);
        horizon_world::player_food::can_eat(&mut stored, always_edible).unwrap_or(false)
    }

    pub fn add_exhaustion(&mut self, value: f32, invulnerable: bool) {
        let mut stored =
            StoredPlayerFood::server(&mut self.data, invulnerable, false);
        let _ = horizon_world::player_food::cause_exhaustion(&mut stored, value);
    }

    /// One server tick of hunger/regen/starvation, Horizon's
    /// `FoodData::tick`; heal/starve requests land in `self.events`
    /// for the caller to apply and clear.
    ///
    /// LIVE (re-verified 2026-12-16, no cargo): the production
    /// chain is server `tick_player_survival` ->
    /// `Player::tick_survival` hunger branch ->
    /// `gameplay::exhaustion_drain_plan`, which builds a fresh
    /// `BedrockFood` per exhaustion point, sets
    /// `difficulty` via [`horizon_difficulty`], and calls this
    /// once per 4.0 exhaustion. That use is drain-only by
    /// construction (`natural_regeneration = false`, timer
    /// primed 0, `events` discarded), so no heal/starve event
    /// fires through it; the 80-tick regen/starvation timers
    /// stay with `gameplay::vitals_timer_plan` in the player
    /// lane. Do not widen this claim to the other
    /// `BedrockFood` methods (`eat`, `can_eat`, ...), which
    /// remain in the zero-caller tier of the module ledger.
    pub fn tick(&mut self) {
        let mut world = FoodTickWorld {
            difficulty: self.difficulty,
            natural_regeneration: self.natural_regeneration,
            health: self.health,
            max_health: self.max_health,
            events: &mut self.events,
        };
        let _ = self.data.tick(&mut world);
    }
}

/// A corrupt duration in seconds (NaN, infinite, zero or
/// negative) reads as no duration, never as Horizon's raw
/// cast (`NaN as i32` = 0 by luck, `+inf` = `i32::MAX`
/// ticks, negative = negative ticks). Shared by consumable
/// timing and item cooldowns, whose Horizon conversions are
/// the same `(seconds * 20.0) as i32`; identical for every
/// valid positive duration.
fn finite_positive_seconds(seconds: f32) -> f32 {
    if seconds.is_finite() && seconds > 0.0 {
        seconds
    } else {
        0.0
    }
}

/// Consumable duration in ticks from seconds, Horizon's
/// `consumable::consume_ticks` (1.6s food = 32, 0.8s dried kelp = 16).
/// Corrupt durations are 0 ticks (see `finite_positive_seconds`).
pub fn consume_ticks(seconds: f32) -> i64 {
    i64::from(horizon_world::consumable::consume_ticks(
        finite_positive_seconds(seconds),
    ))
}

/// Whether a consumable of `seconds` emits its eat/drink particles
/// and sound on the tick with `remaining` ticks left, Horizon's
/// `Consumable::should_emit` direct (past 21.875% elapsed, every
/// 4th remaining tick). Only the timing fields of the component
/// are read, so the sound/effect payloads are unit here.
pub fn consume_should_emit(seconds: f32, remaining: i32) -> bool {
    // Past the end (`remaining < 0`) never emits: Horizon's
    // `elapsed > threshold && remaining % 4 == 0` fired again
    // at -4, -8, ... and for a corrupt NaN/negative duration
    // (ticks <= 0) at every negative multiple of 4.
    if remaining < 0 {
        return false;
    }
    horizon_world::consumable::Consumable::<(), ()> {
        seconds: finite_positive_seconds(seconds),
        animation: Default::default(),
        sound: (),
        particles: true,
        effects: Vec::new(),
    }
    .should_emit(remaining)
}

// ---------------------------------------------------------------------------
// Shield blocking: Horizon BlockingRules, preset owned by items.rs
// ---------------------------------------------------------------------------

struct NoTypeMatch;

impl TypeMatchWorld for NoTypeMatch {
    type Error = Infallible;
    type Set = ();
    fn source_in_set(&mut self, _set: ()) -> Result<bool, Infallible> {
        Ok(true)
    }
}

/// Vanilla shield as Horizon `BlockingRules`. The preset has ONE
/// owner: `inventory::items::shield_rules` (canonical pub owner);
/// this wrapper only delegates so existing adapter callers
/// (`player.rs`, `inventory.rs`) keep their path. Do not restate
/// the preset values here.
pub fn shield_rules() -> BlockingRules<()> {
    crate::inventory::items::shield_rules()
}

/// Damage a raised shield blocks for a hit arriving at `angle_degrees`
/// from the blocker's facing (0 = head-on), via Horizon
/// `BlockingRules::resolve`. Piercing projectiles bypass in Bedrock
/// and are the caller's check.
///
/// Corrupt inputs fail closed, never open: Horizon's raw
/// `angle > threshold` test is false for a NaN angle (and for
/// `-inf`), so either used to block the full hit, a NaN damage
/// returned NaN blocked, a negative damage returned negative
/// blocked, and a finite damage past `f32::MAX` cast to `inf`
/// and blocked `inf`. Non-finite / non-positive damage and a
/// non-finite angle now block nothing, the angle is read as
/// the magnitude it is documented as (`-180` is behind, not
/// head-on; `-45` blocks exactly as `45`), and the result
/// clamps to `0.0..=damage`. The wide arm is load-bearing
/// again, not just a clamp: Horizon's resolve now
/// fail-closes a non-finite damage to 0 blocked, so the
/// raw `inf` cast made a head-on `1e300` hit block
/// nothing; past `f32::MAX` the preset's own reduction
/// fields resolve in `f64` instead (below). Identical for
/// every valid hit (the production caller already fails closed upstream on
/// non-finite positions/yaw and passes an `acos` magnitude,
/// so this is defence in depth on a LIVE helper, not a
/// behaviour change).
pub fn shield_blocked_damage(damage: f64, angle_degrees: f64) -> f64 {
    if !damage.is_finite() || damage <= 0.0 || !angle_degrees.is_finite() {
        return 0.0;
    }
    let rules = shield_rules();
    let angle = angle_degrees.abs().to_radians();
    if damage <= f64::from(f32::MAX) {
        let mut world = NoTypeMatch;
        return rules
            .resolve(&mut world, damage as f32, angle)
            .map(f64::from)
            .unwrap_or(0.0)
            .clamp(0.0, damage);
    }
    // Wide arm: the owner's resolve takes `f32` and
    // fail-closes a non-finite damage to 0, so handing it
    // the `inf` cast of a finite `f64` damage past
    // `f32::MAX` blocked nothing, however head-on. The
    // preset's reduction fields are the owner's own data;
    // resolve them in `f64` with the owner's exact angle
    // fold, threshold spelling and per-reduction clamp
    // (`base + factor * damage` clamped to `0..=damage`,
    // summed, clamped again). `types` needs no gate: this
    // adapter's world always matches, as on the normal
    // arm. A non-finite angle (degrees near `f64::MAX`
    // overflowing `to_radians`) blocks nothing, exactly
    // as the owner answers it.
    if !angle.is_finite() {
        return 0.0;
    }
    let angle = if (0.0..=std::f64::consts::PI).contains(&angle) {
        angle
    } else {
        let folded = angle.rem_euclid(std::f64::consts::TAU);
        if folded > std::f64::consts::PI {
            std::f64::consts::TAU - folded
        } else {
            folded
        }
    };
    let mut blocked = 0.0;
    for reduction in &rules.reductions {
        if !reduction.horizontal_angle.is_finite()
            || reduction.horizontal_angle <= 0.0
            || !reduction.base.is_finite()
            || !reduction.factor.is_finite()
            || angle > f64::from(0.017_453_292_f32 * reduction.horizontal_angle)
        {
            continue;
        }
        let term = f64::from(reduction.base) + f64::from(reduction.factor) * damage;
        blocked += term.clamp(0.0, damage);
    }
    blocked.clamp(0.0, damage)
}

// ---------------------------------------------------------------------------
// Item cooldowns: horizon-items Cooldowns keyed by Horizon item id
// ---------------------------------------------------------------------------

/// Per-player item cooldowns backed directly by
/// `horizon_items::cooldowns::Cooldowns` (vanilla `ItemCooldowns`:
/// start/end tick per cooldown group), keyed by the Horizon id of
/// the item name (so renamed ids share one group whichever
/// edition's spelling the caller passes: Bedrock
/// `zombie_pigman_spawn_egg` and Horizon
/// `zombified_piglin_spawn_egg` are the same group, matching the
/// Horizon ids `remaining`/`tick` hand back). This
/// replaces the earlier `horizon_world::item_cooldowns` view: one
/// cooldown state, owned by the caller's player record (see module
/// docs, "Single state owner").
#[derive(Clone, Debug, Default)]
pub struct BedrockCooldowns {
    inner: Cooldowns,
    /// Exact count of groups filed in `inner`: a first add
    /// of a group increments, a repeat or canonical-merged
    /// add (refresh) does not, and [`Self::tick`] subtracts
    /// the ended groups it reports. Zero therefore proves
    /// nothing is filed and the gate checks can answer
    /// without resolving the item's group through the
    /// registry (a hash lookup plus a `String` allocation
    /// on every check, shield gate included, for the common
    /// no-cooldown player). The count used to be an
    /// upper-bound hint that a repeat add overcounted for
    /// good: after that single entry ended the hint stayed
    /// positive forever, so every later gate check paid
    /// the registry resolution and every tick delegated,
    /// for the rest of the player's session. `inner`
    /// remains the sole cooldown state owner: every
    /// positive answer, expiry and ended group is still
    /// Horizon's, never the count's.
    filed_groups: usize,
}

impl BedrockCooldowns {
    pub fn new() -> Self {
        Self::default()
    }

    fn group(bedrock_item: &str) -> Option<String> {
        if let Some(id) = bedrock_item_to_horizon_name(bedrock_item) {
            return Some(id);
        }
        // Not a Bedrock item name: accept the Horizon spelling of
        // a renamed item, resolved back through its Bedrock name
        // so the strict rules still apply (aux-dependent,
        // Bedrock-only, unregistered and foreign-namespace ids
        // stay `None`; the registry lookup is strict, unlike the
        // infallible `horizon_item_to_bedrock` wrapper above).
        // Bedrock interpretation wins first, so a name that is a
        // real Bedrock item never changes meaning.
        let bedrock = crate::registry::registry()
            .horizon_item_to_bedrock(bedrock_item)?;
        bedrock_item_to_horizon_name(&bedrock)
    }

    /// File `group` in `inner`, counting it only when it is
    /// a new entry. A filed entry is on cooldown until the
    /// tick that removes and reports it (the counter moves
    /// only in `tick`), so Horizon's own gate answer before
    /// the add tells a refresh of a filed group — including
    /// a canonical-merged spelling — from a first filing;
    /// the add itself is filed either way, so a refresh
    /// still extends the cooldown exactly as before. The
    /// extra lookup sits on the add path (once per item
    /// use), never on the gate checks the exact count
    /// keeps allocation-free. A zero count proves absence
    /// without asking.
    fn file_group(&mut self, group: &str, ticks: i32) {
        let new_entry =
            self.filed_groups == 0 || !self.inner.is_on_cooldown(group);
        self.inner.add(group.into(), ticks);
        if new_entry {
            self.filed_groups = self.filed_groups.saturating_add(1);
        }
    }

    pub fn add(&mut self, bedrock_item: &str, ticks: i32) {
        // A non-positive cooldown is no cooldown: never insert an
        // already-expired (or negative-length) group.
        if ticks <= 0 {
            return;
        }
        if let Some(group) = Self::group(bedrock_item) {
            self.file_group(&group, ticks);
        }
    }

    /// Add by the item's `use_cooldown` seconds, converted by
    /// Horizon's `UseCooldown::ticks` (truncating, as vanilla).
    /// A corrupt duration (NaN, infinite, zero or negative
    /// seconds) is no cooldown, never Horizon's raw cast:
    /// `+inf` used to insert an `i32::MAX`-tick cooldown.
    /// Identical for every finite positive duration, truncation
    /// included (see `finite_positive_seconds`). Zero qualified
    /// production callers today — dead-but-tested until a lane
    /// adopts the seconds form, not live (the tick form
    /// [`Self::add`] is the LIVE path).
    pub fn add_seconds(&mut self, bedrock_item: &str, seconds: f32) {
        let cooldown = UseCooldown {
            seconds: finite_positive_seconds(seconds),
            group: None,
        };
        self.add(bedrock_item, cooldown.ticks());
    }

    pub fn is_on_cooldown(&self, bedrock_item: &str) -> bool {
        // Nothing filed (exact count on the struct): do
        // not resolve the group through the registry just
        // to ask an empty state.
        if self.filed_groups == 0 {
            return false;
        }
        Self::group(bedrock_item).is_some_and(|g| self.inner.is_on_cooldown(&g))
    }

    /// Add under an already-resolved Horizon cooldown group
    /// (`cooldowns::group`: component group, else item id). A
    /// custom group is not an item name, so it must not go
    /// through the item-id translation above, which would drop
    /// it; the group is the `Cooldowns` key verbatim.
    pub fn add_group(&mut self, group: &str, ticks: i32) {
        if ticks > 0 {
            self.file_group(group, ticks);
        }
    }

    /// Whether a resolved cooldown group is still running.
    pub fn is_group_on_cooldown(&self, group: &str) -> bool {
        self.filed_groups != 0 && self.inner.is_on_cooldown(group)
    }

    /// One tick; returns the Horizon group ids that just ended
    /// (vanilla `onCooldownEnded`).
    pub fn tick(&mut self) -> Vec<String> {
        // Nothing filed: no entry can end, and skipping
        // Horizon's tick changes no later timing — its
        // counter is only read as differences from filed
        // entries, so the next add files relative to
        // wherever it stands and runs its full duration
        // (the same argument Horizon's own empty tick
        // makes; this only avoids delegating to it).
        if self.filed_groups == 0 {
            return Vec::new();
        }
        let ended = self.inner.tick();
        self.filed_groups = self.filed_groups.saturating_sub(ended.len());
        ended.iter().map(|g| g.to_string()).collect()
    }
}

// ---------------------------------------------------------------------------
// POI classification via Horizon
// ---------------------------------------------------------------------------

/// Horizon POI type for a Bedrock block name, via Horizon's
/// `poi::PoiSnapshot::classify_bedrock_state` (the snapshot owner:
/// saved vanilla/mod-extended types first, compiled custom membership
/// after) on the registry-translated block state
/// ([`bedrock_block_state_to_horizon_world`], default state:
/// `portal` -> `nether_portal`, `lit_blast_furnace` ->
/// `blast_furnace[lit=true]`, `cauldron` at its default fill,
/// ...), so POI classification consumes the same Horizon
/// `BlockState` record as the level/worldgen code instead of a
/// name-only synthesis. The one name the translator rightly
/// refuses is aux-colour `bed`, synthesized as `red_bed` only
/// with the caller's head check — and only for the Bedrock
/// spelling (`bed` / `minecraft:bed`): a foreign-namespace
/// `custom:bed` is not a Bedrock bed and is `None`, matching
/// the strict namespace rule of the registry path (the old
/// `short_name` check stripped any namespace). A `bed_head`
/// flag on a non-bed still lands as `part=head` on the state,
/// exactly as before (classification reads it only for beds).
/// Unregistered / Bedrock-only blocks return `None`.
pub fn horizon_poi_for_block(bedrock_block: &str, bed_head: bool) -> Option<HorizonPoiType> {
    let mut state = if minecraft_short(bedrock_block) == Some("bed") {
        if !bed_head {
            return None;
        }
        BlockState {
            name: "minecraft:red_bed".to_string(),
            properties: horizon_world::block_state_properties::BlockProperties::new(),
        }
    } else {
        bedrock_block_state_to_horizon_world(bedrock_block, &[])?
    };
    if bed_head {
        state
            .properties
            .insert("part".to_string(), "head".to_string());
    }
    // Single classification owner: the prepared-snapshot module, not a
    // second direct `vanilla_poi` call. Bedrock's live registry is keyed
    // by vanilla types, so project the identity through `vanilla()`.
    horizon_world::poi::PoiSnapshot::classify_bedrock_state(&state)
        .and_then(|identity| identity.vanilla())
}

// ---------------------------------------------------------------------------
// Damage immunity predicates via Horizon
// ---------------------------------------------------------------------------

/// Plain-data inputs for Horizon's `damage_immunity` predicates
/// (entity/living/player/server-player ordering). Damage-rule flags
/// are the Bedrock gamerule equivalents (`falldamage`, `firedamage`,
/// `drowningdamage`, `freezedamage`); a rule set to false makes the
/// player immune to that cause, exactly as Horizon models it.
#[derive(Clone, Copy, Debug)]
pub struct ImmunityInputs {
    pub removed: bool,
    pub permanently_invulnerable: bool,
    pub temporarily_invulnerable: bool,
    pub creative_source: bool,
    pub fire_immune: bool,
    pub fall_immune: bool,
    pub enchantment_immunity: bool,
    pub changing_dimension: bool,
    pub ender_pearl: bool,
    pub client_loaded: bool,
    pub drowning_damage_rule: bool,
    pub fall_damage_rule: bool,
    pub fire_damage_rule: bool,
    pub freeze_damage_rule: bool,
    /// Damage-source tags of the incoming hit.
    pub bypasses_invulnerability: bool,
    pub is_fire: bool,
    pub is_fall: bool,
    pub is_drowning: bool,
    pub is_freezing: bool,
}

impl Default for ImmunityInputs {
    fn default() -> Self {
        Self {
            removed: false,
            permanently_invulnerable: false,
            temporarily_invulnerable: false,
            creative_source: false,
            fire_immune: false,
            fall_immune: false,
            enchantment_immunity: false,
            changing_dimension: false,
            ender_pearl: false,
            client_loaded: true,
            drowning_damage_rule: true,
            fall_damage_rule: true,
            fire_damage_rule: true,
            freeze_damage_rule: true,
            bypasses_invulnerability: false,
            is_fire: false,
            is_fall: false,
            is_drowning: false,
            is_freezing: false,
        }
    }
}

impl ImmunityWorld for ImmunityInputs {
    type Error = Infallible;
    fn removed(&self) -> bool {
        self.removed
    }
    fn permanently_invulnerable(&mut self) -> Result<bool, Infallible> {
        Ok(self.permanently_invulnerable)
    }
    fn temporarily_invulnerable(&mut self) -> Result<bool, Infallible> {
        Ok(self.temporarily_invulnerable)
    }
    fn tag(&mut self, tag: ImmunityTag) -> Result<bool, Infallible> {
        Ok(match tag {
            ImmunityTag::BypassesInvulnerability => self.bypasses_invulnerability,
            ImmunityTag::Fire => self.is_fire,
            ImmunityTag::Fall => self.is_fall,
            ImmunityTag::Drowning => self.is_drowning,
            ImmunityTag::Freezing => self.is_freezing,
        })
    }
    fn creative_source(&mut self) -> Result<bool, Infallible> {
        Ok(self.creative_source)
    }
    fn fire_immune(&mut self) -> Result<bool, Infallible> {
        Ok(self.fire_immune)
    }
    fn fall_immune(&mut self) -> Result<bool, Infallible> {
        Ok(self.fall_immune)
    }
    fn enchantment_immunity(&mut self) -> Result<bool, Infallible> {
        Ok(self.enchantment_immunity)
    }
    fn damage_rule(&mut self, rule: DamageRule) -> Result<bool, Infallible> {
        Ok(match rule {
            DamageRule::Drowning => self.drowning_damage_rule,
            DamageRule::Fall => self.fall_damage_rule,
            DamageRule::Fire => self.fire_damage_rule,
            DamageRule::Freeze => self.freeze_damage_rule,
        })
    }
    fn changing_dimension(&mut self) -> Result<bool, Infallible> {
        Ok(self.changing_dimension)
    }
    fn ender_pearl(&mut self) -> Result<bool, Infallible> {
        Ok(self.ender_pearl)
    }
    fn client_loaded(&mut self) -> Result<bool, Infallible> {
        Ok(self.client_loaded)
    }
}

/// Is a Bedrock player immune to this hit? Horizon
/// `server_player_immunity` ordering, direct call.
pub fn player_damage_immune(inputs: &mut ImmunityInputs) -> bool {
    horizon_world::damage_immunity::server_player_immunity(inputs).unwrap_or(false)
}

/// The narrower Horizon immunity orderings under
/// [`player_damage_immune`], for non-player / non-server callers,
/// each a direct call over the same plain-data inputs:
/// `entity_invulnerable` (permanent or temporary invulnerability
/// only), `base_immunity` (removed / invulnerable / fire- or
/// fall-immune), `living_immunity` (base or enchantment immunity)
/// and the non-server `player_immunity` (living, or a damage
/// gamerule turned off; no dimension-change / client-loaded term).
pub fn entity_invulnerable(inputs: &mut ImmunityInputs) -> bool {
    horizon_world::damage_immunity::entity_invulnerable(inputs).unwrap_or(false)
}

pub fn base_damage_immune(inputs: &mut ImmunityInputs) -> bool {
    horizon_world::damage_immunity::base_immunity(inputs).unwrap_or(false)
}

pub fn living_damage_immune(inputs: &mut ImmunityInputs) -> bool {
    horizon_world::damage_immunity::living_immunity(inputs).unwrap_or(false)
}

pub fn non_server_player_damage_immune(inputs: &mut ImmunityInputs) -> bool {
    horizon_world::damage_immunity::player_immunity(inputs).unwrap_or(false)
}

// ---------------------------------------------------------------------------
// Fall-distance tracking via Horizon
// ---------------------------------------------------------------------------

/// Fall-distance accumulator backed by Horizon's
/// `fall_damage::check_fall_damage` ordering: distance grows while
/// falling outside water, landing reports the accumulated distance
/// once (for the caller's Bedrock fall-damage formula) and resets.
#[derive(Clone, Copy, Debug, Default)]
pub struct FallTracker {
    pub fall_distance: f64,
    pub in_water: bool,
}

struct FallWorld<'a> {
    tracker: &'a mut FallTracker,
    landed_distance: Option<f64>,
}

impl horizon_world::fall_damage::FallDamageWorld for FallWorld<'_> {
    type Error = Infallible;
    type State = ();
    fn is_in_water(&mut self) -> Result<bool, Infallible> {
        Ok(self.tracker.in_water)
    }
    fn fall_distance(&self) -> f64 {
        self.tracker.fall_distance
    }
    fn set_fall_distance(&mut self, distance: f64) {
        self.tracker.fall_distance = distance;
    }
    fn fall_on(
        &mut self,
        _state: (),
        _position: horizon_core::position::BlockPos,
        distance: f64,
    ) -> Result<(), Infallible> {
        self.landed_distance = Some(distance);
        Ok(())
    }
    fn position(&self) -> horizon_core::geometry::Vec3 {
        horizon_core::geometry::Vec3 { x: 0.0, y: 0.0, z: 0.0 }
    }
    fn supporting_block(&self) -> Option<horizon_core::position::BlockPos> {
        None
    }
    fn block_state(
        &mut self,
        _position: horizon_core::position::BlockPos,
    ) -> Result<(), Infallible> {
        Ok(())
    }
    fn hit_ground(
        &mut self,
        _position: horizon_core::geometry::Vec3,
        _state: (),
    ) -> Result<(), Infallible> {
        Ok(())
    }
    fn reset_fall_distance(&mut self) -> Result<(), Infallible> {
        self.tracker.fall_distance = 0.0;
        Ok(())
    }
}

impl FallTracker {
    /// Feed one movement step (`dy` = vertical delta this tick).
    /// Returns the accumulated fall distance on the landing tick.
    ///
    /// Corrupt stored state is the owner's call, never
    /// pre-sanitized here: Horizon's `check_fall_damage`
    /// now clears a non-finite stored distance itself and
    /// skips that tick's accumulation (the same no-fall
    /// tick `bedrock_fall_distance_after_move` reports),
    /// while a finite negative distance clears to 0 and
    /// the tick's drop still counts. This adapter used to
    /// sanitize both to 0 first, which defeated the
    /// owner's skip: a stored NaN/`+-inf` plus a downward
    /// landing step accumulated and reported that step as
    /// a fall the owner would never have reported.
    /// Identical for every valid stored distance.
    /// Wrapped-but-not-live (module ledger): the player
    /// peak-Y tracker stays live.
    pub fn step(&mut self, dy: f64, on_ground: bool) -> Option<f64> {
        let mut world = FallWorld { tracker: self, landed_distance: None };
        let _ = horizon_world::fall_damage::check_fall_damage(
            &mut world,
            dy,
            on_ground,
            (),
            horizon_core::position::BlockPos::new(0, 0, 0),
        );
        world.landed_distance
    }
}

// ---------------------------------------------------------------------------
// Merchant price arithmetic via horizon-core
// ---------------------------------------------------------------------------

/// `MerchantOffer.getModifiedCostCount`, direct Horizon call
/// (`horizon_core::trading::modified_cost_count`), Bedrock-clamped to
/// a 64 stack. This is the arithmetic behind
/// `villager::TradeOffer::modified_cost`.
///
/// Inputs are clamped here, at the single adapter owner, to
/// the same ranges the villager lane already applies to its
/// persisted offer fields (buy stack at most 64, demand far
/// below the clamp, vanilla price sensitivity 0.05/0.2 capped
/// at 1.0, non-finite/negative sensitivity reads as no
/// adjustment), plus the one field that lane passed through
/// raw: `special_price_diff`. Horizon's sum is plain `i32`
/// (`base + demand_diff + special`), so a corrupt persisted
/// `special_price_diff = i32::MAX` overflowed it (panic in
/// debug, wrap to a cheap price in release) instead of
/// capping at 64; the same held for a huge base/demand/
/// multiplier reaching this helper through a wrapper that
/// does not pre-clamp. With the clamps below the largest
/// demand term is `64 * 1_000_000 * 1.0`, so the Horizon sum
/// cannot wrap, and every legitimate trade price is
/// unchanged (test-pinned at the extremes).
pub fn modified_cost_count(
    base: i32,
    demand: i32,
    price_multiplier: f32,
    special_price_diff: i32,
) -> i32 {
    let price_multiplier =
        horizon_core::trading::sane_price_multiplier(price_multiplier);
    horizon_core::trading::modified_cost_count(
        base.clamp(0, 64) as u32,
        demand.clamp(-1_000_000, 1_000_000),
        price_multiplier,
        special_price_diff.clamp(-1_000_000, 1_000_000),
        64,
    ) as i32
}


// ---------------------------------------------------------------------------
// Mining: horizon-items mining speed / destroy progress, direct calls
// ---------------------------------------------------------------------------

/// Bedrock player-side mining inputs as Horizon's
/// `DestroySpeedModifiers` (`Player.getDestroySpeed` after the tool
/// speed). `efficiency_level` 0 = no Efficiency enchantment (vanilla
/// mining-efficiency attribute is `level^2 + 1`, read only when the
/// tool speed is above 1); `haste_amplifier` / `fatigue_amplifier`
/// are effect amplifiers (0 = level I, clamped at 0 so a negative
/// amplifier can never invert the factor), `None` = effect absent.
/// Both this builder and player `mining_modifiers` (the live
/// server break path) construct through Horizon's
/// `DestroySpeedModifiers::from_effects`; the field formulas
/// have that single owner and neither wrapper restates them.
/// This wrapper only maps its Bedrock inputs (eyes-in-water
/// bool to the vanilla submerged default 0.2); the player
/// wrapper keeps its edge rules (amplifiers clamped `0..=255`,
/// haste/conduit max, fatigue capped at amp 3, Aqua factor).
pub fn destroy_speed_modifiers(
    efficiency_level: u32,
    haste_amplifier: Option<i32>,
    fatigue_amplifier: Option<i32>,
    on_ground: bool,
    eyes_in_water: bool,
) -> DestroySpeedModifiers {
    DestroySpeedModifiers::from_effects(
        efficiency_level,
        haste_amplifier,
        fatigue_amplifier,
        // Vanilla submerged-mining-speed attribute default.
        eyes_in_water.then_some(0.2),
        on_ground,
    )
}

/// Effective destroy speed for a tool speed under these modifiers,
/// Horizon's `mining::destroy_speed` direct (the speed
/// [`mining_progress`] divides by hardness).
pub fn mining_destroy_speed(tool_speed: f32, modifiers: &DestroySpeedModifiers) -> f32 {
    horizon_items::mining::destroy_speed(tool_speed, modifiers)
}

/// One tick's destroy progress, Horizon's `mining::destroy_speed`
/// then `mining::destroy_progress`. `hardness` is the Bedrock block
/// hardness (Java agrees at 1.21.50); -1 = unbreakable, and
/// hardness 0 is instant at a positive speed: progress 1 (one
/// tick, finite, so `mining_ticks` never reports 0 ticks for
/// torches/grass). No local hardness-0 shortcut: it returned 1
/// even for a zero/negative/NaN tool speed (or modifiers zeroing
/// the speed), instant-breaking the block for exactly the corrupt
/// speed Horizon's `destroy_progress` refuses; the owner already
/// answers the finite 1 for every valid positive speed.
pub fn mining_progress(
    tool_speed: f32,
    modifiers: &DestroySpeedModifiers,
    hardness: f32,
    harvest: bool,
) -> f32 {
    let speed = mining_destroy_speed(tool_speed, modifiers);
    horizon_items::mining::destroy_progress(hardness, harvest, speed)
}

/// Ticks to break the block at this progress (`ceil(1 / progress)`,
/// vanilla's break-time tables); `None` when it never breaks
/// (unbreakable hardness or zero progress). Corrupt progress
/// never reports 0 ticks: NaN (NaN hardness / tool speed) is
/// `None`, like zero, and infinite progress (infinite tool
/// speed) is one tick, like hardness 0 — the plain cast
/// reported `Some(0)` for both, i.e. instant break for
/// exactly the inputs that must not break. A merely tiny
/// positive progress saturates at `u32::MAX` ticks. Zero
/// qualified production callers today (server rides
/// [`mining_progress`] directly) — dead-but-tested until a
/// lane adopts the break-time form, not live.
pub fn mining_ticks(
    tool_speed: f32,
    modifiers: &DestroySpeedModifiers,
    hardness: f32,
    harvest: bool,
) -> Option<u32> {
    let progress = mining_progress(tool_speed, modifiers, hardness, harvest);
    if !(progress > 0.0) {
        // Zero, negative (hardness below -1) and NaN alike.
        None
    } else {
        Some(((1.0 / progress).ceil() as u32).max(1))
    }
}

// ---------------------------------------------------------------------------
// Enchantments: horizon-items level names, direct call
// ---------------------------------------------------------------------------

/// Roman-numeral level name (`enchantment.level.N`), Horizon direct.
pub fn enchant_level_name(level: u32) -> String {
    horizon_items::enchant::level_name(level)
}

// ---------------------------------------------------------------------------
// Boats: horizon-gameplay boat rules, direct calls
// ---------------------------------------------------------------------------

/// Wood + chest flag of a Bedrock boat/chest-boat item, via the
/// registry item mapping then Horizon's
/// `horizon_gameplay::boats::any_boat_wood`. The generic aux-carrying
/// `minecraft:boat` / `minecraft:chest_boat` ids map to `None`
/// (strict mapping: resolve aux through `crate::registry` first);
/// per-wood ids (`minecraft:oak_boat`, `minecraft:spruce_chest_boat`,
/// rafts) answer directly. Stateless: the boat entity and its riders
/// stay owned by `entities.rs`.
pub fn boat_wood(bedrock_item: &str) -> Option<(&'static str, bool)> {
    // any_boat_wood borrows its input; the wood names are a closed
    // vanilla set, so return the matching static name.
    let id = bedrock_item_to_horizon_name(bedrock_item)?;
    let (wood, chest) = horizon_gameplay::boats::any_boat_wood(&id)?;
    let wood = match wood {
        "oak" => "oak",
        "spruce" => "spruce",
        "birch" => "birch",
        "jungle" => "jungle",
        "acacia" => "acacia",
        "dark_oak" => "dark_oak",
        "mangrove" => "mangrove",
        "cherry" => "cherry",
        "bamboo" => "bamboo",
        "pale_oak" => "pale_oak",
        _ => return None,
    };
    Some((wood, chest))
}

/// `AbstractBoat.clampRotation` for a player rider, Horizon's
/// `horizon_gameplay::boats::clamp_rider_yaw` direct: wraps/clamps
/// the yaw offset to +/-105 degrees, updates `yaw` in vanilla's
/// order and returns the target delta for `yRotO`. The rider's yaw
/// itself stays owned by the caller (`player.rs`/`entities.rs`).
pub fn clamp_boat_rider_yaw(yaw: &mut f32, boat_yaw: f32) -> f32 {
    // Corrupt-input guard: a non-finite yaw/boat yaw fed raw
    // into Horizon's wrap/clamp writes NaN back into the
    // caller's stored rider yaw, poisoning it for good.
    // Leave the yaw untouched and report no delta instead;
    // identical for every finite pair.
    if !yaw.is_finite() || !boat_yaw.is_finite() {
        return 0.0;
    }
    horizon_gameplay::boats::clamp_rider_yaw(yaw, boat_yaw)
}

/// Boat hitbox (width, height), Horizon's `boats::{WIDTH,HEIGHT}`
/// direct (1.375 x 0.5625, chest boats included).
pub fn boat_dimensions() -> (f64, f64) {
    (horizon_gameplay::boats::WIDTH, horizon_gameplay::boats::HEIGHT)
}

/// Chest-boat container size, Horizon's `boats::CHEST_SLOTS` direct.
pub fn boat_chest_slots() -> usize {
    horizon_gameplay::boats::CHEST_SLOTS
}


// ---------------------------------------------------------------------------
// Minecarts: horizon-gameplay minecart rules, direct calls
// ---------------------------------------------------------------------------

/// Minecart kind of a Bedrock minecart item name, via the registry
/// item mapping then Horizon's `CartKind::from_id` (re-exported
/// above, so `id` / `item` / `slots` / `interact_passes` are
/// Horizon's own). Non-cart items and unregistered names are
/// `None`; the spawner cart has no item, so it is unreachable here.
pub fn cart_kind(bedrock_item: &str) -> Option<CartKind> {
    let id = bedrock_item_to_horizon_name(bedrock_item)?;
    CartKind::from_id(&id)
}

/// Minecart hitbox (width, height), Horizon's
/// `minecarts::{WIDTH,HEIGHT}` direct (0.98 x 0.7, every kind).
pub fn cart_dimensions() -> (f64, f64) {
    (
        horizon_gameplay::minecarts::WIDTH,
        horizon_gameplay::minecarts::HEIGHT,
    )
}

/// Push a cart at `cart` loses to a non-cart entity whose feet are
/// at `feet` (`AbstractMinecart.push`), Horizon's
/// `minecarts::cart_push_from` direct; `None` when the entity is
/// (near-)coincident horizontally. Plain `[x, y, z]` positions;
/// the cart/entity state stays owned by `entities.rs`.
pub fn cart_push_from(feet: [f64; 3], cart: [f64; 3]) -> Option<(f64, f64)> {
    // Corrupt-input guard: Horizon's coincident test
    // (`dd < 1e-4`) is false for NaN, so a non-finite x/z
    // would come back as `Some((NaN, NaN))` push velocity.
    // No push instead; y is not read by the rule, so a
    // corrupt y alone keeps the valid horizontal push.
    if ![feet[0], feet[2], cart[0], cart[2]]
        .iter()
        .all(|v| v.is_finite())
    {
        return None;
    }
    horizon_gameplay::minecarts::cart_push_from(
        bedrock_vec_to_horizon(feet),
        bedrock_vec_to_horizon(cart),
    )
}

/// Rider seat position for a cart at `cart` with this seat offset,
/// Horizon's `minecarts::cart_seat` direct.
pub fn cart_seat(cart: [f64; 3], seat_offset: f64) -> [f64; 3] {
    // Corrupt-input guard: a non-finite seat offset reads
    // as no offset (seat at the cart origin) instead of
    // seating the rider at a NaN/infinite height.
    let seat_offset = if seat_offset.is_finite() {
        seat_offset
    } else {
        0.0
    };
    horizon_vec_to_bedrock(horizon_gameplay::minecarts::cart_seat(
        bedrock_vec_to_horizon(cart),
        seat_offset,
    ))
}

/// Whether a hit destroys the cart (`VehicleEntity.hurtServer`:
/// creative attacker, damage past 40, or a TNT-igniting source on
/// a TNT cart), Horizon's `minecarts::cart_is_destroyed` direct.
pub fn cart_is_destroyed(creative: bool, damage: f32, ignites_tnt: bool) -> bool {
    // Corrupt-input guard: non-finite damage reads as no
    // damage (`+inf` alone must not destroy the cart); the
    // creative / TNT-igniting flags still decide on their
    // own, exactly as Horizon orders them.
    let damage = if damage.is_finite() { damage } else { 0.0 };
    horizon_gameplay::minecarts::cart_is_destroyed(creative, damage, ignites_tnt)
}

/// Whether a horizontal collision detonates a TNT cart at this
/// squared speed, Horizon's `minecarts::tnt_ignites_by_collision`
/// direct.
pub fn tnt_cart_ignites_by_collision(horizontal_collision: bool, speed_sqr: f64) -> bool {
    // Corrupt-input guard: a non-finite squared speed
    // reads as stopped (`+inf` alone must not detonate);
    // NaN/negative already failed Horizon's threshold.
    let speed_sqr = if speed_sqr.is_finite() {
        speed_sqr
    } else {
        0.0
    };
    horizon_gameplay::minecarts::tnt_ignites_by_collision(horizontal_collision, speed_sqr)
}

/// Furnace-cart fuel after adding one fuel item
/// (`MinecartFurnace.addFuel`, +3600 capped at 32000, Java int
/// wrap included), Horizon's `minecarts::furnace_fuel_after`
/// direct; `None` when the cart takes no more fuel.
pub fn furnace_cart_fuel_after(fuel: i32) -> Option<i32> {
    horizon_gameplay::minecarts::furnace_fuel_after(fuel)
}

// Demoted minecart rules (display offset, furnace push-along,
// container keep, Java seat offset, TNT explosion defaults,
// java_degrees) have no Bedrock production caller; their
// test-only wrappers here are deleted and the rules are
// #[cfg(test)] in horizon_gameplay::minecarts.

// ---------------------------------------------------------------------------
// Mob / generation boundary: positions, chunks, dimension, direction,
// block states (additive; stateless, one state owner stays the caller)
// ---------------------------------------------------------------------------
//
// The mob lanes (`mob_ai`/`mob_hostile`/`mob_passive`, plain
// `[f64; 3]` / local `Vec3`/`BlockPos`) and the generation lanes
// (`worldgen`/`density`/`biome_params`/`features`/`structures`/
// `dimensions`, chunk/block coordinates) each re-derive the same
// Bedrock<->Horizon coordinate, dimension, facing and block-state
// translations, some by calling the vendored crates directly. The
// helpers below are the single adapter boundary for those
// translations: they only convert plain Bedrock data to/from the
// vendored Horizon types (re-exported here so lanes need not import
// the crates to name them) and delegate name/state tables to
// `crate::registry`, exactly like the wrappers above. They hold no
// state and cache nothing: the live mob/chunk/world state stays
// owned by `entities.rs`/`server.rs`/`worldgen.rs`, so routing a
// lane through here cannot create a second, drifting copy.
// Adoption is the lanes' call (this module cannot edit them); until
// a lane adopts, its direct Horizon calls remain its own.

pub use horizon_core::dimension::Dimension as HorizonDimension;
pub use horizon_core::geometry::{Direction as HorizonDirection, Vec3 as HorizonVec3};
pub use horizon_core::position::{
    BlockPos as HorizonBlockPos, ChunkPos as HorizonChunkPos,
    SectionPos as HorizonSectionPos,
};
/// Horizon's world block-state record (`horizon_world::chunk`),
/// the shape `poi::vanilla_poi` and the worldgen/level code take.
pub use horizon_world::chunk::BlockState as HorizonWorldBlockState;
/// Registry plain-data state types crossing
/// [`bedrock_block_state_to_horizon_world`] /
/// [`horizon_world_block_state_to_bedrock`]; the registry table
/// itself stays the single owner of the translation.
pub use crate::registry::{BedrockBlockState, StateValue};

/// Horizon block position for a Bedrock `[x, y, z]` block
/// coordinate (the shape mob/generation lanes pass around).
pub const fn bedrock_pos_to_horizon(pos: [i32; 3]) -> HorizonBlockPos {
    HorizonBlockPos::new(pos[0], pos[1], pos[2])
}

/// Bedrock `[x, y, z]` for a Horizon block position; exact inverse
/// of [`bedrock_pos_to_horizon`].
pub const fn horizon_pos_to_bedrock(pos: HorizonBlockPos) -> [i32; 3] {
    [pos.x, pos.y, pos.z]
}

/// Horizon vector for a Bedrock `[x, y, z]` position/velocity.
pub const fn bedrock_vec_to_horizon(vec: [f64; 3]) -> HorizonVec3 {
    HorizonVec3::new(vec[0], vec[1], vec[2])
}

/// Bedrock `[x, y, z]` for a Horizon vector; exact inverse of
/// [`bedrock_vec_to_horizon`].
pub const fn horizon_vec_to_bedrock(vec: HorizonVec3) -> [f64; 3] {
    vec.components()
}

/// Block containing a Bedrock `[x, y, z]` entity position, floored
/// the Java way (`horizon_core::jmath::floor_i32`, so negative
/// coordinates floor, never truncate toward zero). The one
/// containing-block rule for mob navigation / generation lookups.
pub fn horizon_block_containing(pos: [f64; 3]) -> HorizonBlockPos {
    HorizonBlockPos::new(
        horizon_core::jmath::floor_i32(pos[0]),
        horizon_core::jmath::floor_i32(pos[1]),
        horizon_core::jmath::floor_i32(pos[2]),
    )
}

/// Centre of a block as a Bedrock position (`pos + 0.5` per axis),
/// via Horizon's `Vec3::from_block`. Exact in `f64` for every
/// `i32` coordinate (pinned at the extremes below); a lane that
/// narrows to `f32` must do so only at its Bedrock boundary —
/// that narrowing rounds the true centre, where the deleted
/// animations local form (`pos as f32 + 0.5`) rounded the
/// coordinate first and differed for `|pos| >= 2^23`
/// (16_777_217 -> 16_777_218.0, not 16_777_216.0; identical
/// below that). Adoption: animations `block_centre` delegates
/// here, but only planner-only emit constructors call it, so
/// this helper is wrapped-but-not-live (module ledger).
pub fn bedrock_block_centre(pos: [i32; 3]) -> [f64; 3] {
    horizon_vec_to_bedrock(HorizonVec3::from_block(bedrock_pos_to_horizon(pos)))
        .map(|component| component + 0.5)
}

/// Horizon chunk position for Bedrock chunk `[x, z]`.
pub const fn bedrock_chunk_to_horizon(chunk: [i32; 2]) -> HorizonChunkPos {
    HorizonChunkPos::new(chunk[0], chunk[1])
}

/// Bedrock chunk `[x, z]` for a Horizon chunk position; exact
/// inverse of [`bedrock_chunk_to_horizon`].
pub const fn horizon_chunk_to_bedrock(chunk: HorizonChunkPos) -> [i32; 2] {
    [chunk.x, chunk.z]
}

/// Chunk containing a Bedrock block coordinate, Horizon's
/// `BlockPos::chunk` direct (arithmetic shift: block -1 is chunk
/// -1, not 0). Generation and mob-spawn chunk keys must agree on
/// this, so neither lane re-derives it.
pub const fn horizon_chunk_of_block(pos: [i32; 3]) -> HorizonChunkPos {
    bedrock_pos_to_horizon(pos).chunk()
}

/// Section (16^3) containing a Bedrock block coordinate, Horizon's
/// `BlockPos::section` direct.
pub const fn horizon_section_of_block(pos: [i32; 3]) -> HorizonSectionPos {
    bedrock_pos_to_horizon(pos).section()
}

/// North-west block column of a chunk (`chunk * 16`), wrapping
/// like vanilla int arithmetic at the world border.
pub const fn bedrock_chunk_origin(chunk: [i32; 2]) -> [i32; 2] {
    [chunk[0].wrapping_mul(16), chunk[1].wrapping_mul(16)]
}

/// Horizon dimension for a Bedrock dimension id (0 overworld,
/// 1 nether, 2 end). Strict: any other id is `None`, never a
/// guessed overworld. The id table itself is owned by
/// `horizon_core::dimension::Dimension`; this only forwards.
pub fn horizon_dimension(bedrock_id: i32) -> Option<HorizonDimension> {
    HorizonDimension::from_bedrock_id(bedrock_id)
}

/// Bedrock dimension id for a Horizon dimension; a custom
/// (datapack/mod) level has no Bedrock id and is `None`. A
/// `Custom` spelling of a built-in key names that built-in
/// level (core identity is the key), so it answers its id.
pub fn bedrock_dimension_id(dimension: HorizonDimension) -> Option<i32> {
    dimension.bedrock_id()
}

/// Bedrock dimension name (`overworld`/`nether`/`the_end`) for a
/// Horizon dimension; a custom level is `None`.
pub fn bedrock_dimension_name(dimension: HorizonDimension) -> Option<&'static str> {
    dimension.bedrock_name()
}

/// Horizon dimension for a Bedrock dimension name, accepting the
/// spellings Bedrock commands use (`overworld`, `nether`/
/// `the_nether`, `end`/`the_end`, optional `minecraft:` prefix).
/// Exact lower-case names only; a foreign namespace
/// (`custom:the_nether`) or anything else is `None` — the
/// namespace is never stripped to its path, matching strict
/// [`mob_rename`] / `parse_bedrock_dimension` below.
pub fn horizon_dimension_from_name(name: &str) -> Option<HorizonDimension> {
    // The name/alias table is owned by core `Dimension`; forward only.
    HorizonDimension::from_bedrock_name(name)
}

/// Horizon direction for a Bedrock face id (0 down, 1 up, 2 north,
/// 3 south, 4 west, 5 east — the registry face table order).
/// Strict: ids outside 0..=5 are `None`.
pub fn horizon_direction_from_face(face: i32) -> Option<HorizonDirection> {
    // Horizon's `Direction::ALL` order is the face-id order
    // (down, up, north, south, west, east); one source.
    usize::try_from(face)
        .ok()
        .and_then(|index| HorizonDirection::ALL.get(index).copied())
}

/// Bedrock face id for a Horizon direction; exact inverse of
/// [`horizon_direction_from_face`].
pub const fn bedrock_face_from_direction(direction: HorizonDirection) -> i32 {
    // Horizon's declaration order is `Direction::ALL` order, so
    // the discriminant is the face id; inverse of
    // `horizon_direction_from_face` by construction.
    direction as i32
}

/// Horizon direction for a vanilla facing name (`down`..`east`,
/// the spelling block-state `facing` properties carry). Strict:
/// unknown / upper-case / empty names are `None` — the east
/// fold for corrupt spellings stays in the lane wrapper
/// (redstone `direction_from_cardinal`, LIVE via
/// `dir_from_cardinal`; module ledger).
pub fn horizon_direction_from_name(name: &str) -> Option<HorizonDirection> {
    // Derived from `bedrock_direction_name` (single name table).
    HorizonDirection::ALL
        .into_iter()
        .find(|direction| bedrock_direction_name(*direction) == name)
}

/// Vanilla facing name for a Horizon direction; exact inverse of
/// [`horizon_direction_from_name`]. Next adoption candidate
/// (module ledger): jigsaw `Dir::name` and structures
/// `rotate_props`'s `xform` output match are this table
/// restated locally; both composed forms are pinned below.
/// Zero qualified production callers today — dead-but-tested
/// until a lane swaps, not live.
pub const fn bedrock_direction_name(direction: HorizonDirection) -> &'static str {
    match direction {
        HorizonDirection::Down => "down",
        HorizonDirection::Up => "up",
        HorizonDirection::North => "north",
        HorizonDirection::South => "south",
        HorizonDirection::West => "west",
        HorizonDirection::East => "east",
    }
}

/// Neighbouring Bedrock block coordinate one step in `direction`,
/// via Horizon's `Direction::normal` + `BlockPos::offset`
/// (wrapping, as vanilla). Mob navigation and generation feature
/// placement share this instead of open-coding normal tables.
pub const fn bedrock_pos_offset(pos: [i32; 3], direction: HorizonDirection) -> [i32; 3] {
    let n = direction.normal();
    horizon_pos_to_bedrock(bedrock_pos_to_horizon(pos).offset(n[0], n[1], n[2]))
}

/// Full Bedrock block state -> Horizon's world block-state record,
/// through the registry translator (the single table; strict —
/// aux-colour, Bedrock-only and unknown-state blocks are `None`,
/// never a guessed passthrough). This is the record
/// `horizon_world` POI/level/worldgen code consumes, so generation
/// and mob lanes cross in one shape instead of synthesizing
/// `BlockState` values ad hoc. [`horizon_poi_for_block`] is the
/// first production consumer (default state, aux-colour `bed`
/// excepted — see its doc).
pub fn bedrock_block_state_to_horizon_world(
    bedrock_block: &str,
    states: &[(String, StateValue)],
) -> Option<HorizonWorldBlockState> {
    let translated = crate::registry::registry()
        .bedrock_block_state_to_horizon(bedrock_block, states)?;
    let mut properties = horizon_world::block_state_properties::BlockProperties::new();
    for (key, value) in translated.props {
        properties.insert(key, value);
    }
    Some(BlockState { name: translated.name, properties })
}

/// Horizon world block-state record -> canonical Bedrock block
/// state (name, full default-filled states, runtime id), through
/// the same registry translator. Strict in the registry's sense:
/// a state Bedrock cannot represent is `None`, not silently
/// lossy. The structure/generation stamper's crossing point.
pub fn horizon_world_block_state_to_bedrock(
    state: &HorizonWorldBlockState,
) -> Option<BedrockBlockState> {
    let translated = crate::registry::HorizonBlockState {
        name: state.name.clone(),
        props: state
            .properties
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect(),
    };
    crate::registry::registry().horizon_block_state_to_bedrock(&translated)
}

/// Strict Bedrock mob short name for a Horizon entity id: `None`
/// when the Java entity has no Bedrock counterpart at 1.21.50,
/// where [`horizon_mob_to_bedrock`] passes the path through for
/// signature compatibility. Mob lanes keying behaviour tables by
/// species should use this so a Java-only species cannot silently
/// alias a Bedrock one — a foreign-namespace id (`custom:zombie`)
/// is `None` for the same reason, never the Bedrock `zombie`.
pub fn horizon_mob_to_bedrock_strict(id: &Identifier) -> Option<String> {
    if id.namespace() != "minecraft" {
        return None;
    }
    crate::registry::registry()
        .horizon_entity_to_bedrock(id.path())
        .map(|mut full| {
            // Reuse the registry string's allocation: deleting
            // through the last ':' (the rsplit short-name rule)
            // in place yields the same short name without the
            // second allocation `short_name(..).to_string()`
            // paid on every call.
            if let Some(colon) = full.rfind(':') {
                full.replace_range(..=colon, "");
            }
            full
        })
}

/// Whether a Bedrock mob name is a registered species with a
/// Horizon counterpart (the strict rule of
/// [`bedrock_mob_to_horizon`], as a predicate for spawn/behaviour
/// table validation).
pub fn bedrock_mob_is_horizon_known(bedrock_mob: &str) -> bool {
    bedrock_mob_to_horizon(bedrock_mob).is_some()
}

// ---------------------------------------------------------------------------
// Wave-2 remaining-lane boundary: MOB_RENAMES + the translations the
// animations / structures / jigsaw / redstone / commands / plugins /
// biome_params lanes still re-derive locally (additive; stateless)
// ---------------------------------------------------------------------------
//
// Same contract as the boundary above: plain Bedrock data in,
// vendored Horizon types (re-exported here) or plain data out, no
// state held, live state stays with the lane that owns it. This
// module cannot edit those lanes, so each helper names the local
// duplicate it replaces; until a lane adopts it, that lane's local
// copy remains its own and nothing here changes gameplay.

/// Divergent Bedrock -> Horizon (Java) mob/entity short names at
/// 1.21.50: the pairs whose spelling differs, identity species
/// omitted. This is the table `mob_passive.rs`'s header has long
/// pointed at (`horizon_adapter::MOB_RENAMES`) and which did not
/// exist — the dangling reference is the bug this fixes.
///
/// `crate::registry` remains the single owner that *decides*
/// entity translation (its private `ENTITY_RENAMES`, validated
/// against the 129 actor identifiers); this constant is only a
/// data view for lanes that need the divergent pairs themselves
/// (species tables, spawn-egg checks). It must never be used to
/// translate in place of [`bedrock_mob_to_horizon`] /
/// [`horizon_mob_to_bedrock_strict`], which also enforce
/// registration and refuse Bedrock-only entities. The test below
/// pins every pair against the registry in both directions, so
/// the view cannot silently drift from the owner; adding a pair
/// here without the registry agreeing fails that test.
pub const MOB_RENAMES: &[(&str, &str)] = &[
    ("zombie_pigman", "zombified_piglin"),
    ("evocation_illager", "evoker"),
    ("evocation_fang", "evoker_fangs"),
    ("xp_orb", "experience_orb"),
    ("xp_bottle", "experience_bottle"),
    ("fireworks_rocket", "firework_rocket"),
    ("thrown_trident", "trident"),
    ("eye_of_ender_signal", "eye_of_ender"),
    ("fishing_hook", "fishing_bobber"),
    ("ender_crystal", "end_crystal"),
    ("tropicalfish", "tropical_fish"),
    ("villager_v2", "villager"),
    ("zombie_villager_v2", "zombie_villager"),
    ("wind_charge_projectile", "wind_charge"),
    ("breeze_wind_charge_projectile", "breeze_wind_charge"),
];

/// Short name of a bare or `minecraft:`-namespaced id; a foreign
/// namespace is `None`, never silently stripped to its path.
fn minecraft_short(name: &str) -> Option<&str> {
    match name.strip_prefix("minecraft:") {
        Some(short) => Some(short),
        None if name.contains(':') => None,
        None => Some(name),
    }
}

/// Horizon short name for a Bedrock mob whose spelling diverges
/// ([`MOB_RENAMES`] lookup only): identity species, Bedrock-only
/// entities and unregistered names are all `None` here — use
/// [`bedrock_mob_to_horizon`] to translate, this only to ask
/// "does this species rename, and to what".
pub fn mob_rename(bedrock_mob: &str) -> Option<&'static str> {
    let short = minecraft_short(bedrock_mob)?;
    MOB_RENAMES
        .iter()
        .find(|(from, _)| *from == short)
        .map(|(_, to)| *to)
}

/// Bedrock short name for a Horizon mob whose spelling diverges;
/// exact inverse of [`mob_rename`] over [`MOB_RENAMES`]. (The
/// registry additionally maps Java boat variants onto the generic
/// Bedrock `boat`/`chest_boat` actors; those are not renames and
/// are not in the table.)
pub fn mob_unrename(horizon_mob: &str) -> Option<&'static str> {
    let short = minecraft_short(horizon_mob)?;
    MOB_RENAMES
        .iter()
        .find(|(_, to)| *to == short)
        .map(|(from, _)| *from)
}

/// Drop-in replacement for `entities::normalize_entity_kind`,
/// byte-identical to that lane's current behaviour — the safe
/// adoption path for the `mob_unrename` trap in
/// `docs/ADAPTER_ADOPTION_MAP.md` §1. Only its five current arms
/// map (`potion` -> `splash_potion`, which is *not* in
/// [`MOB_RENAMES`] and would be lost by a bare `mob_unrename`
/// swap, plus the four rename arms, resolved through
/// [`mob_unrename`] so the table stays single-sourced); every
/// other kind passes through exactly as today: a bare name gains
/// the `minecraft:` prefix, a namespaced name (any namespace —
/// this lane strips via `rsplit(':')`, unlike strict
/// [`mob_unrename`]) is returned verbatim when unmapped and
/// re-prefixed `minecraft:` when mapped. Adopting this changes
/// no actor id; the entities lane keeps its wrapper signature
/// and deletes only its local table.
pub fn normalize_bedrock_entity_kind(kind: &str) -> String {
    normalize_entity_kind(kind, false)
}

/// Shared core of the two normalize helpers: `expanded` selects
/// all fifteen [`MOB_RENAMES`] pairs, otherwise only the four
/// allow-listed rename arms map. The rename data itself has one
/// source, [`MOB_RENAMES`] via [`mob_unrename`]; `potion` is the
/// one non-rename extra both forms keep.
fn normalize_entity_kind(kind: &str, expanded: bool) -> String {
    // One scan, one allocation: `rsplit_once` yields both the
    // short name (after the last ':', exactly the old
    // `rsplit(':').next()`) and whether any namespace was
    // present. The old form scanned twice (`contains` +
    // `rsplit`) and, for a bare name, allocated the prefixed
    // spelling up front only to clone it (unmapped) or drop
    // it for the mapped spelling — two allocations on every
    // bare-name call, one of them always wasted. The result
    // string is now built exactly once, on whichever arm
    // answers; spellings are unchanged (edge forms pinned
    // in `normalize_entity_kind_edge_spellings_unchanged`).
    let (namespaced, short) = match kind.rsplit_once(':') {
        Some((_, short)) => (true, short),
        None => (false, kind),
    };
    let passthrough = || {
        if namespaced {
            kind.to_string()
        } else {
            format!("minecraft:{kind}")
        }
    };
    let mapped = match short {
        "potion" => "splash_potion",
        // The four arms that are renames in the non-expanded
        // form; allow-listed so the other eleven MOB_RENAMES
        // pairs do NOT start mapping there.
        "experience_orb" | "trident" | "evoker" | "experience_bottle" => {
            mob_unrename(short).expect("allow-listed rename arm")
        }
        _ if expanded => match mob_unrename(short) {
            Some(mapped) => mapped,
            None => return passthrough(),
        },
        _ => return passthrough(),
    };
    format!("minecraft:{mapped}")
}

/// Expanded form of [`normalize_bedrock_entity_kind`]: the
/// `potion` extra plus *all fifteen* [`MOB_RENAMES`] pairs, so
/// eleven more Horizon names start mapping to their Bedrock
/// actor (`zombified_piglin` -> `zombie_pigman`, `villager` ->
/// `villager_v2`, `end_crystal` -> `ender_crystal`, ...).
/// This is a **behaviour change, not a refactor**
/// (`docs/ADAPTER_ADOPTION_MAP.md` §1): probably desirable for
/// `/summon`, but it changes which actor ids reach the client,
/// so no lane may adopt it silently — it needs its own decision
/// and phone check. It exists here, explicitly named, so that
/// decision is a one-line swap with the difference test-pinned
/// below instead of an accidental side effect of adopting
/// [`mob_unrename`]. Namespace handling matches
/// [`normalize_bedrock_entity_kind`] (any namespace stripped
/// for mapped names, verbatim passthrough otherwise).
pub fn normalize_bedrock_entity_kind_expanded(kind: &str) -> String {
    normalize_entity_kind(kind, true)
}

// --- Animations lane: use-animation / arm-pose names ----------------

/// Horizon's use-animation enum, re-exported so `animations.rs`
/// need not import `horizon-core` to name it.
pub use horizon_core::use_animation::UseAnimation as HorizonUseAnimation;
/// Horizon's arm-pose enum (incl. its mod-registered `Custom`,
/// which has no Bedrock form), re-exported for the same reason.
pub use horizon_core::arm_pose::ArmPose as HorizonArmPose;

/// Consumable-component `animation` name of a Horizon use
/// animation (`eat`, `toot_horn`, ...; `none` for no animation).
/// The single name table behind
/// `animations::UseKind::horizon_name` (step 3 landed:
/// the lane delegates as
/// `horizon_use_animation_name(kind.to_horizon())`, its
/// local 12-name table deleted; the wrapper is still
/// test-only-called — see the module ledger).
pub const fn horizon_use_animation_name(animation: HorizonUseAnimation) -> &'static str {
    animation.name()
}

/// Horizon use animation for a consumable-component `animation`
/// name; strict inverse of [`horizon_use_animation_name`]
/// (unknown names are `None`; the animations lane folds those to
/// its no-animation kind, which stays that lane's choice).
///
/// Test-only wrapper: its only callers are the animations
/// lane's equally test-only `UseKind::from_horizon_name` and
/// the round-trip test below — production name decoding runs
/// through horizon-items' `animation_name`. Both delegate to
/// the single strict lookup in horizon-core
/// (`UseAnimation::from_name` / `from_name_utf16`); no local
/// scan of the owner table remains here.
#[cfg(all(test, feature = "core-tests"))]
pub fn horizon_use_animation_from_name(name: &str) -> Option<HorizonUseAnimation> {
    HorizonUseAnimation::from_name(name)
}

/// Horizon serde name of an arm pose (`bow_and_arrow` for
/// the bow pose, snake_case otherwise). Delegates to the
/// Horizon inherent `ArmPose::name` — single owner, no
/// adapter table. `Custom` has no declaration name (`None`);
/// the Bedrock fold to `"empty"` lives in
/// `animations::ArmPoseExt::horizon_name`.
/// Test-only wrapper: its only callers are the round-trip
/// test below; no Bedrock production path reads pose names.
#[cfg(all(test, feature = "core-tests"))]
pub const fn horizon_arm_pose_name(pose: HorizonArmPose)
    -> Option<&'static str>
{
    pose.name()
}

/// Horizon arm pose for a declaration name; strict inverse
/// of [`horizon_arm_pose_name`] via Horizon
/// `ArmPose::from_name` (unknown names, incl. `"custom"`,
/// are `None`). Test-only, as above.
#[cfg(all(test, feature = "core-tests"))]
pub fn horizon_arm_pose_from_name(name: &str)
    -> Option<HorizonArmPose>
{
    HorizonArmPose::from_name(name)
}

// --- Structures / jigsaw lanes: rotation, mirror, projection, template

/// Horizon's structure rotation, re-exported so the structures
/// and jigsaw lanes need not import `horizon-world` to name it.
pub use horizon_world::worldgen::structure::Rotation as HorizonRotation;
/// Horizon's structure mirror, re-exported for the same reason.
pub use horizon_world::worldgen::structure::Mirror as HorizonMirror;
/// Horizon's jigsaw projection, re-exported for the same reason.
pub use horizon_world::worldgen::structure::jigsaw::Projection as HorizonProjection;

/// Horizon rotation for a Bedrock quarter-turn count (clockwise,
/// the `structures::place_template` / jigsaw `rot` convention),
/// wrapped with `rem_euclid` exactly as both lanes' local
/// `horizon_rotation` copies do today.
pub fn horizon_rotation(quarter_turns: i32) -> HorizonRotation {
    HorizonRotation::ALL[quarter_turns.rem_euclid(4) as usize]
}

/// Bedrock quarter-turn count (0..=3) for a Horizon rotation;
/// exact inverse of [`horizon_rotation`] on canonical counts.
pub const fn bedrock_rotation_quarter_turns(rotation: HorizonRotation) -> i32 {
    // Horizon's declaration order is `Rotation::ALL` order
    // (none, clockwise90, clockwise180, counterclockwise90), so
    // the discriminant is the quarter-turn count `horizon_rotation`
    // indexes by.
    rotation as i32
}

/// Direction after `quarter_turns` of structure rotation,
/// Horizon's `Rotation::rotate_direction` direct (vertical
/// directions pass through); replaces `jigsaw::Dir::rotated`'s
/// local rotation construction.
pub fn horizon_direction_rotated(
    direction: HorizonDirection,
    quarter_turns: i32,
) -> HorizonDirection {
    horizon_rotation(quarter_turns).rotate_direction(direction)
}

/// Horizon mirror for the structures lane's flip-x flag
/// (`FrontBack` when set, as `structures::horizon_mirror` maps
/// it today).
pub const fn horizon_mirror_flip_x(flip_x: bool) -> HorizonMirror {
    if flip_x {
        HorizonMirror::FrontBack
    } else {
        HorizonMirror::None
    }
}

/// Flip-x flag for a Horizon mirror; `LeftRight` has no flip-x
/// form in the structures lane's convention and is `None`,
/// never silently folded to unmirrored.
pub const fn bedrock_mirror_flip_x(mirror: HorizonMirror) -> Option<bool> {
    match mirror {
        HorizonMirror::None => Some(false),
        HorizonMirror::FrontBack => Some(true),
        HorizonMirror::LeftRight => None,
    }
}

/// Vanilla serialized jigsaw projection name (`rigid` /
/// `terrain_matching`), Horizon's `Projection::saved_name`
/// direct.
pub fn horizon_projection_name(projection: HorizonProjection) -> &'static str {
    projection.saved_name()
}

/// Horizon jigsaw projection for a serialized name; strict
/// inverse of [`horizon_projection_name`], replacing
/// `jigsaw::Projection::from_saved_name`'s local scan.
pub fn horizon_projection_from_name(name: &str) -> Option<HorizonProjection> {
    // Derived from Horizon's `saved_name` via
    // `horizon_projection_name` (single source).
    [HorizonProjection::Rigid, HorizonProjection::TerrainMatching]
        .into_iter()
        .find(|projection| horizon_projection_name(*projection) == name)
}

/// The `i32::MIN` clamp both template transforms share:
/// Horizon's rotation arms negate x/z with plain `-`, which
/// panics in debug / wraps in release at that one value;
/// clamped to `-i32::MAX`, the negation is exact. Every
/// other coordinate is untouched. (The clamp
/// `jigsaw::rotated_offset` already applies locally.)
const fn clamp_template_coord(v: i32) -> i32 {
    if v < -i32::MAX {
        -i32::MAX
    } else {
        v
    }
}

/// Template connector offset `(x, y, z)` after rotation
/// about the origin, computed by Horizon's
/// `StructureTemplate::transform` with mirror `None` and
/// pivot `[0; 3]` — the exact computation
/// `jigsaw::Connector::rotated_offset` performs locally
/// today, including its `i32::MIN` clamp on x/z (y is
/// never negated and passes through untouched, even at
/// `i32::MIN`). This is **not** [`bedrock_template_local_pos`]:
/// a 3-D offset has no footprint and no
/// `zero_position_with_transform` term, so swapping
/// `rotated_offset` onto that helper would shift every
/// connector; swapping it onto this one is
/// behaviour-identical for every input (pinned below,
/// clamped extremes included). Adoption path: step 5 of
/// `docs/ADAPTER_ADOPTION_ORDER.md` (jigsaw lane deletes
/// its local transform+clamp and calls this); until then
/// this helper is dead-but-tested and changes no live
/// behaviour.
pub fn bedrock_template_offset(
    offset: [i32; 3],
    quarter_turns: i32,
) -> [i32; 3] {
    use horizon_world::worldgen::structure::template::StructureTemplate;
    StructureTemplate::transform(
        [
            clamp_template_coord(offset[0]),
            offset[1],
            clamp_template_coord(offset[2]),
        ],
        HorizonMirror::None,
        horizon_rotation(quarter_turns),
        [0; 3],
    )
}

/// Template-local `(x, z)` after mirror+rotation for a template
/// of footprint `size_x` x `size_z`, computed by Horizon's
/// `StructureTemplate::transform` +
/// `zero_position_with_transform` pair (pivot/zero at origin).
/// LIVE (step 6 landed): structures production stamp sites
/// call this in place of the deleted local
/// `template_local_pos`; candidate until EXBY's village
/// houses/torches phone test (module ledger). Template
/// contents stay owned by `structures.rs`; this is
/// coordinate arithmetic only.
///
/// One deliberate tightening over the deleted structures copy, same
/// clamp `jigsaw::rotated_offset` already applies locally:
/// `x`/`z` are clamped to `>= -i32::MAX` before Horizon's
/// transform (its rotation arms negate with plain `-`, which
/// panics in debug / wraps in release at `i32::MIN`), and the
/// zero offset is added saturating. Identical to the local
/// copy for every other input; template-local coordinates are
/// bounded by the footprint at every real call site, so the
/// clamped arm is unreachable in production — it exists so
/// adoption cannot import a panic the jigsaw lane already
/// refused. Negative `size_x`/`size_z` clamp to the empty
/// footprint (0), as in [`bedrock_rotated_template_size`]:
/// Horizon's zero-position term computes `size - 1` with plain
/// subtraction, so a corrupt `i32::MIN` size panicked in debug
/// / wrapped in release even though `x`/`z` were clamped.
/// Identical for every non-negative footprint.
pub fn bedrock_template_local_pos(
    x: i32,
    z: i32,
    size_x: i32,
    size_z: i32,
    quarter_turns: i32,
    flip_x: bool,
) -> (i32, i32) {
    use horizon_world::worldgen::structure::template::StructureTemplate;
    let (mirror, rotation) = (
        horizon_mirror_flip_x(flip_x),
        horizon_rotation(quarter_turns),
    );
    let t = StructureTemplate::transform(
        [clamp_template_coord(x), 0, clamp_template_coord(z)],
        mirror,
        rotation,
        [0; 3],
    );
    let o = StructureTemplate::zero_position_with_transform(
        [0; 3],
        mirror,
        rotation,
        size_x.max(0),
        size_z.max(0),
    );
    (t[0].saturating_add(o[0]), t[2].saturating_add(o[2]))
}

/// Rotated template footprint `(x, y, z)` by Horizon's own
/// `StructureTemplate::size` rule: odd quarter turns swap
/// x/z, even turns keep them. LIVE (step 6 landed):
/// structures `template_size` calls this in place of the
/// deleted local `rotated_template_size`; candidate until
/// EXBY's village phone test (module ledger).
///
/// This used to box all four transformed corners via
/// [`bedrock_template_local_pos`] (eight Horizon calls per
/// stamp-site size query). The box is the swap for every
/// input: unmirrored, each rotation arm maps the footprint
/// rectangle onto `[0, size_x) x [0, size_z)` or its
/// transpose (rot 1: `lx = size_z - 1 - z`, `lz = x`; rot 3
/// symmetric; rot 2 flips both axes inside the same box),
/// so the corner extent is exactly the swapped triple,
/// `i32::MAX` sizes included (no saturating term ever
/// engages: every local coordinate lands in `0..size`).
/// The exhaustive equivalence test below pins the swap
/// against the corner-box definition over
/// [`bedrock_template_local_pos`] itself, so the two
/// cannot drift apart.
///
/// A non-positive dimension is an empty axis, never a
/// footprint: dimensions clamp at 0 first, so an empty
/// template (`0 x 0`, vanilla's default structure size)
/// stays empty at every rotation instead of boxing
/// corners `0` and `-1` into a `2 x 2`, a negative size
/// invents no extent, and `i32::MIN` cannot panic on
/// `size - 1`. The clamped triple then rotates by the
/// same swap (e.g. `0 x 5 x 8` at rot 1 is `8 x 5 x 0`).
pub fn bedrock_rotated_template_size(
    size_x: i32,
    size_y: i32,
    size_z: i32,
    quarter_turns: i32,
) -> (i32, i32, i32) {
    let (size_x, size_y, size_z) =
        (size_x.max(0), size_y.max(0), size_z.max(0));
    if quarter_turns.rem_euclid(2) == 1 {
        (size_z, size_y, size_x)
    } else {
        (size_x, size_y, size_z)
    }
}

// --- Redstone / block-tick lanes: facing ids and AABBs --------------

/// Horizon's axis-aligned bounding box, re-exported so the
/// redstone/player lanes need not import `horizon-core` to name
/// it.
pub use horizon_core::geometry::Aabb as HorizonAabb;

/// Horizon AABB for plain Bedrock `[x, y, z]` min/max corners
/// (Horizon's constructor orders the corners itself, Java
/// min/max semantics, so swapped corners are not an error).
pub fn bedrock_aabb(min: [f64; 3], max: [f64; 3]) -> HorizonAabb {
    HorizonAabb::new(bedrock_vec_to_horizon(min), bedrock_vec_to_horizon(max))
}

/// Plain Bedrock `(min, max)` corners of a Horizon AABB; inverse
/// of [`bedrock_aabb`] for ordered corners.
pub fn horizon_aabb_bounds(aabb: HorizonAabb) -> ([f64; 3], [f64; 3]) {
    (
        horizon_vec_to_bedrock(aabb.min_position()),
        horizon_vec_to_bedrock(aabb.max_position()),
    )
}

/// Horizon direction for a Bedrock `facing_direction` id with
/// the redstone lane's historical east fallback for out-of-range
/// ids (`redstone::horizon_direction` today). Callers that must
/// not invent a facing use the strict
/// [`horizon_direction_from_face`] instead.
pub fn bedrock_facing_direction(face: i64) -> HorizonDirection {
    i32::try_from(face)
        .ok()
        .and_then(horizon_direction_from_face)
        .unwrap_or(HorizonDirection::East)
}

/// Bedrock `facing_direction` id for a Horizon direction, as the
/// `i64` block-state values carry; inverse of
/// [`bedrock_facing_direction`] on 0..=5.
pub const fn bedrock_facing_id(direction: HorizonDirection) -> i64 {
    bedrock_face_from_direction(direction) as i64
}

// --- Commands / plugins lanes: dimension text ------------------------

/// Bedrock dimension id for command/plugin dimension text:
/// `0`/`1`/`2`, the Bedrock short names (`overworld`, `nether`/
/// `the_nether`, `end`/`the_end`), or a namespaced Horizon level
/// key (`minecraft:the_nether`, resolved through Horizon's
/// `LevelKey`/`Dimension`), trimmed and lower-cased first —
/// exactly `commands::parse_dimension`'s contract today, so the
/// commands and plugins lanes share one parser. A custom
/// (datapack/mod) level has no Bedrock id and is `None` — the
/// plugins lane folds unknown/custom dimensions to overworld
/// (`0`) at its own sites and must keep that fold if it adopts
/// this parser for dimension *text*; `None` here is not `0`.
pub fn parse_bedrock_dimension(text: &str) -> Option<i32> {
    // Allocation-free fast path for the common command form
    // (already trimmed, ASCII, no upper-case): `to_lowercase`
    // allocated a fresh `String` on every parse, and the
    // numeric check below allocated another via `to_string`.
    // Anything else (upper-case or non-ASCII, where Unicode
    // lower-casing can differ) takes the exact old path.
    let trimmed = text.trim();
    let lowered;
    let text: &str =
        if trimmed.is_ascii() && !trimmed.bytes().any(|b| b.is_ascii_uppercase()) {
            trimmed
        } else {
            lowered = trimmed.to_lowercase();
            &lowered
        };
    // Numeric ids: exact canonical spelling only (`01`/`+1`/`-0`
    // stay rejected, as before; a canonical id outside 0..=2
    // fell through to the name lookups and refused there, so
    // matching the three valid spellings is the whole rule).
    match text {
        "0" => return Some(0),
        "1" => return Some(1),
        "2" => return Some(2),
        _ => {}
    }
    // Canonical level keys classify through Horizon's `LevelKey`
    // first — never `LevelKey::parse`: this text is unbounded (a
    // command/plugin argument) and `parse` interns every distinct
    // custom id for the process lifetime, while only a built-in
    // level has a Bedrock id here anyway — a custom level is `None`
    // either way, just without the leak. Only the Bedrock short
    // aliases `LevelKey` does not name (`nether`/`end`, bare or
    // `minecraft:`-prefixed) fall through to core
    // `Dimension::from_bedrock_name`, so the canonical spellings
    // have one classifier, not two.
    if let Some(key) = horizon_core::LevelKey::builtin(text) {
        return bedrock_dimension_id(HorizonDimension::of_level(key));
    }
    horizon_dimension_from_name(text).and_then(bedrock_dimension_id)
}

/// Bedrock dimension name for a Bedrock dimension id, with the
/// commands lane's overworld fallback for unknown ids
/// (`commands::dimension_name` today). Strict callers use
/// [`horizon_dimension`] + [`bedrock_dimension_name`].
pub fn bedrock_dimension_name_or_overworld(bedrock_id: i32) -> &'static str {
    // Single owner: core `Dimension` owns the name table, the
    // unknown-id fold and the overworld fallback spelling; no
    // local fold or literal here.
    HorizonDimension::from_bedrock_id_or_overworld(bedrock_id)
        .bedrock_name_or_overworld()
}

/// Bedrock dimension name with the *server lane's* spelling:
/// `end`, not `the_end`, unknown ids folded to `overworld`.
/// This is the dimension-name trap in
/// `docs/ADAPTER_ADOPTION_MAP.md` §5: the server spelling is
/// **not** the commands duplicate, and swapping it to
/// [`bedrock_dimension_name_or_overworld`] would silently
/// rewrite every log/message string consuming it (`end` ->
/// `the_end`). `server::dimension_name` delegates here; only a
/// deliberate string change may move it to the `the_end`
/// spelling. Commands/plugins keep the `the_end` helper above.
pub fn bedrock_dimension_name_end_or_overworld(bedrock_id: i32) -> &'static str {
    // Single owner: core `Dimension` owns the server lane's `end`
    // spelling beside the commands form and the unknown-id fold,
    // so the two helpers cannot drift apart on anything but that
    // spelling; no local fold or literal.
    HorizonDimension::from_bedrock_id_or_overworld(bedrock_id)
        .bedrock_server_name_or_overworld()
}

// --- Item catalog (Route B): type re-export + lend ----------------

/// Horizon's item catalog type, re-exported so catalog
/// consumers need not import `horizon-items` to name it
/// (Route B, `docs/CATALOG_ROUTE_B_PLAN.md` §2.1).
pub use horizon_items::items::Items as HorizonItems;

/// Lend of the shared Route B item catalog: a passthrough to
/// its single owner, `crate::inventory::items::item_catalog`
/// (the builder + `OnceLock` in `src/items.rs`). The adapter
/// holds no state and is not a second catalog owner — it only
/// lends the owner's `&'static` catalog, never builds, clones
/// or caches one. Borrow read-only; a consumer needing extra
/// tags clones and uses `with_tags`/`set_tags` on the clone,
/// never mutates the shared catalog.
///
/// Hardening contract: the return is the owner's catalog
/// itself — pointer-identical on every call and to
/// `inventory::items::item_catalog()` (test-pinned below),
/// never an adapter-built copy, never cloned per tick/pass,
/// and shared read-only (`&'static`, no interior mutation
/// path offered here). A consumer needing different tags
/// clones **once** and uses `with_tags`/`set_tags` on the
/// clone; mutating a clone must never affect the lend
/// (also test-pinned). Discarding the lend is a bug, hence
/// `#[must_use]`.
///
/// Honest adoption state: this lend is **live** — its caller
/// is `BedrockHorizonLevel::new` in `src/entities.rs`
/// (`horizon_adapter::horizon_item_catalog()`; line numbers
/// perish, re-grep the symbol),
/// which stores it as the shadow level's read-only `items`
/// table for the social/loot mob passes, replacing the deleted
/// per-pass `build_items`/`item_info_for` synthesis. That
/// adoption covers this lend only; it does not make every
/// other helper in this module live. Adapter adoption is
/// per-helper: some helpers have live callers (e.g.
/// `mining_progress` from `server.rs`, `modified_cost_count`
/// and `horizon_poi_for_block` from `villager.rs` — the
/// entities wrappers of those two are test-only — the climate
/// points from `biome_params.rs`, and since the commands
/// adoption `parse_bedrock_dimension` /
/// `bedrock_dimension_name_or_overworld` from `commands.rs`),
/// while many others still have no production caller (e.g.
/// `boat_dimensions`, `cart_dimensions`, `horizon_dimension`;
/// `consume_ticks`,
/// `enchant_level_name` and `player_damage_immune` are called
/// only by the integration wiring test), and
/// some with a qualified caller are still not live because
/// that caller is test-only (`damage_after_reduction`,
/// `destroy_speed_modifiers`, `FallTracker::step`,
/// `horizon_entity_loot_table` — see module ledger). They
/// change no live behaviour until wired per that contract —
/// re-grep **and chase the wrapper** before claiming live. Not
/// phone-proven; compile/test-pass is the integrator's build,
/// and EXBY's phone test is ground truth.
#[must_use = "catalog lend is read-only shared state; discarding it does nothing"]
pub fn horizon_item_catalog() -> &'static HorizonItems {
    crate::inventory::items::item_catalog()
}

// --- Biome-params lane: climate points -------------------------------

/// Horizon's quantized climate parameter point, re-exported so
/// `biome_params.rs` need not import `horizon-world` to name it.
pub use horizon_world::worldgen::climate::ParameterPoint as HorizonParameterPoint;
/// Horizon's quantized climate target point, re-exported for the
/// same reason.
pub use horizon_world::worldgen::climate::TargetPoint as HorizonTargetPoint;

/// Horizon climate parameter point for plain Bedrock spans
/// (`[temperature, humidity, continentalness, erosion, depth,
/// weirdness]` `(min, max)` pairs) plus offset, quantized by
/// Horizon's `Parameter::span`/`quantize` — including
/// `biome_params::horizon_point`'s fallback for hand-built
/// inverted spans, which `span` rejects but the lane's local
/// contract accepts (endpoint order preserved, quantized as-is).
/// The biome table itself stays owned by `biome_params.rs`.
pub fn horizon_climate_point(
    spans: [(f32, f32); 6],
    offset: f32,
) -> HorizonParameterPoint {
    use horizon_world::worldgen::climate::{quantize, Parameter};
    HorizonParameterPoint {
        coordinates: spans.map(|(min, max)| {
            Parameter::span(min, max)
                .unwrap_or_else(|_| Parameter::new(quantize(min), quantize(max)))
        }),
        offset: quantize(offset),
    }
}

/// Horizon climate target point for plain quantized Bedrock
/// lanes (`[temperature, humidity, continentalness, erosion,
/// depth, weirdness]`); a seventh local lane, if a caller keeps
/// one, is the constant 0 the offset matches against and is not
/// carried here, exactly as `biome_params::horizon_target`
/// drops it today.
pub const fn horizon_climate_target(lanes: [i64; 6]) -> HorizonTargetPoint {
    HorizonTargetPoint {
        temperature: lanes[0],
        humidity: lanes[1],
        continentalness: lanes[2],
        erosion: lanes[3],
        depth: lanes[4],
        weirdness: lanes[5],
    }
}

/// Quart-cell index of a block coordinate (vanilla
/// `QuartPos.fromBlock`), Horizon's
/// `biome::noise_quart_axis` direct (arithmetic shift:
/// block -1 is quart -1). The rule `biome_params::quart_from_block`
/// and the generation lanes share.
pub const fn bedrock_quart_from_block(block: i32) -> i32 {
    horizon_core::biome::noise_quart_axis(block)
}

/// Block origin of a quart cell (vanilla `QuartPos.toBlock`,
/// wrapping shift as in Horizon climate sampling); inverse of
/// [`bedrock_quart_from_block`] on cell origins.
pub const fn bedrock_block_from_quart(quart: i32) -> i32 {
    horizon_core::biome::block_from_quart_axis(quart)
}

/// Quart-cell origin of one block coordinate, Horizon's
/// `biome::quart_origin_axis` direct.
pub const fn bedrock_quart_origin_axis(block: i32) -> i32 {
    horizon_core::biome::quart_origin_axis(block)
}

/// Quart-cell origin of a block position (vanilla climate sampling
/// point), Horizon's `biome::quart_origin_at_block` direct.
pub fn bedrock_quart_origin(block: [i32; 3]) -> [i32; 3] {
    horizon_core::biome::quart_origin_at_block(
        HorizonBlockPos::new(block[0], block[1], block[2]))
}

// --- Guardian/shulker actor-eid metadata dirty edge ----------------

/// Metadata keys whose actor-eid value changed on this edge
/// for a guardian, elder guardian or shulker, in wire-entry
/// order: owner (`META_KEY_OWNER_EID`, 5), beam target
/// (`META_KEY_TARGET_EID`, 6), lead holder
/// (`META_KEY_LEAD_HOLDER_EID`, 37). `previous` and `next`
/// are `[owner, target, lead_holder]`; a slot is `Some(key)`
/// exactly when that entry's normalized value differs, so a
/// steady state (including `None` vs `Some(-1)`, both the
/// wire "none") is all-`None` and must not raise a metadata
/// dirty, while acquire / clear / swap of any of the three
/// eids marks only its own key. Key numbers are read from
/// `crate::packets`, their single owner, never restated as
/// literals here, so the three cannot rotate apart (the old
/// guardian bug wrote target under 37 and lead under 5).
///
/// Scope is exactly the beam-target kinds `entities.rs`
/// gates `TARGET_EID` to (`guardian` / `elder_guardian` /
/// `shulker`, bare or `minecraft:`-prefixed, strict
/// lower-case; a foreign namespace is not a vanilla kind).
/// Any other kind returns all-`None`: this is not a general
/// mob dirty check and must not suppress owner/lead sync
/// for tamed or leashed mobs of other kinds. Stateless and
/// dead-but-tested until the entities lane wires it where
/// it turns owner/target/lead changes into
/// `MobMetadataDirty` (see module ledger); encoding itself
/// stays with `packets::apply_actor_eid_entries`.
pub fn bedrock_guardian_shulker_metadata_dirty_keys(
    kind: &str,
    previous: [Option<i64>; 3],
    next: [Option<i64>; 3],
) -> [Option<u64>; 3] {
    if !matches!(
        kind,
        "guardian"
            | "minecraft:guardian"
            | "elder_guardian"
            | "minecraft:elder_guardian"
            | "shulker"
            | "minecraft:shulker"
    ) {
        return [None; 3];
    }
    let keys = [
        crate::packets::META_KEY_OWNER_EID,
        crate::packets::META_KEY_TARGET_EID,
        crate::packets::META_KEY_LEAD_HOLDER_EID,
    ];
    let mut dirty = [None; 3];
    for slot in 0..3 {
        if previous[slot].unwrap_or(-1) != next[slot].unwrap_or(-1) {
            dirty[slot] = Some(keys[slot]);
        }
    }
    dirty
}

#[cfg(all(test, feature = "core-tests"))]
mod tests {
    use super::*;

    #[test]
    fn item_name_mapping_renames_only_divergent_ids() {
        assert_eq!(
            bedrock_item_to_horizon("minecraft:apple").unwrap().to_string(),
            "minecraft:apple"
        );
        assert_eq!(
            bedrock_item_to_horizon("minecraft:grass_path").unwrap().path(),
            "dirt_path"
        );
        assert_eq!(
            bedrock_item_to_horizon("tallgrass").unwrap().path(),
            "short_grass"
        );
        assert_eq!(
            bedrock_item_to_horizon("minecraft:oak_double_slab").unwrap().path(),
            "oak_slab"
        );
        assert_eq!(
            bedrock_item_to_horizon("minecraft:zombie_pigman_spawn_egg")
                .unwrap()
                .path(),
            "zombified_piglin_spawn_egg"
        );
        // Aux-dependent legacy ids are not guessed.
        assert!(bedrock_item_to_horizon("minecraft:dye").is_none());
        assert!(bedrock_item_to_horizon("minecraft:bed").is_none());
        // Round trip for renamed ids.
        let id = bedrock_item_to_horizon("minecraft:grass_path").unwrap();
        assert_eq!(horizon_item_to_bedrock(&id), "minecraft:grass_path");
        // Registry delegation is strict (no passthrough guess):
        // unregistered, Bedrock-only and foreign-namespace ids fail,
        // while registry-only renames the old adapter table lacked
        // resolve (generic signs are oak; reeds is block-only).
        assert!(bedrock_item_to_horizon("minecraft:does_not_exist").is_none());
        assert!(bedrock_item_to_horizon("minecraft:element_1").is_none());
        assert!(bedrock_item_to_horizon("custom:apple").is_none());
        assert_eq!(
            bedrock_item_to_horizon("minecraft:standing_sign").unwrap().path(),
            "oak_sign"
        );
        assert_eq!(
            bedrock_item_to_horizon("minecraft:reeds").unwrap().path(),
            "sugar_cane"
        );
        assert_eq!(
            bedrock_item_to_horizon("minecraft:lit_furnace").unwrap().path(),
            "furnace"
        );
        // Shared item/block names keep their item meaning here and
        // their block meaning in the block wrapper.
        assert_eq!(
            bedrock_item_to_horizon("minecraft:beetroot").unwrap().path(),
            "beetroot"
        );
        assert_eq!(
            bedrock_block_to_horizon("minecraft:beetroot").unwrap().path(),
            "beetroots"
        );
        assert_eq!(
            bedrock_item_to_horizon("minecraft:snow").unwrap().path(),
            "snow"
        );
        assert_eq!(
            bedrock_block_to_horizon("minecraft:snow").unwrap().path(),
            "snow_block"
        );
        assert!(bedrock_item_to_horizon("custom:beetroot").is_none());
    }

    #[test]
    fn mob_name_mapping_and_loot_table_ids() {
        assert_eq!(
            bedrock_mob_to_horizon("zombie_pigman").unwrap().path(),
            "zombified_piglin"
        );
        assert_eq!(
            bedrock_mob_to_horizon("minecraft:evocation_illager").unwrap().path(),
            "evoker"
        );
        let id = bedrock_mob_to_horizon("xp_orb").unwrap();
        assert_eq!(horizon_mob_to_bedrock(&id), "xp_orb");
        assert_eq!(
            horizon_entity_loot_table("zombie").as_deref(),
            Some("minecraft:entities/zombie")
        );
        assert_eq!(
            horizon_block_loot_table("minecraft:grass_path").as_deref(),
            Some("minecraft:blocks/dirt_path")
        );
        // Registry entity table is strict: Bedrock-only and
        // unregistered entities do not passthrough.
        assert!(bedrock_mob_to_horizon("player").is_none());
        assert!(bedrock_mob_to_horizon("does_not_exist").is_none());
        assert_eq!(
            bedrock_mob_to_horizon("villager_v2").unwrap().path(),
            "villager"
        );
    }

    #[test]
    fn reverse_translation_never_aliases_foreign_namespace() {
        // Regression: the reverse wrappers keyed the registry by
        // path only, so a foreign-namespace id sharing a vanilla
        // path silently became the Bedrock vanilla id
        // (`custom:apple` -> `minecraft:apple`,
        // `custom:red_dye` -> dye aux 1, `custom:zombie` ->
        // `zombie`), contradicting the forward wrappers' strict
        // namespace rule. Infallible forms pass it through
        // verbatim; strict/aux forms refuse it. Vanilla ids are
        // unchanged.
        let foreign = |path: &str| {
            Identifier::parse_namespaced(&format!("custom:{path}")).unwrap()
        };
        assert_eq!(horizon_item_to_bedrock(&foreign("apple")), "custom:apple");
        assert_eq!(
            horizon_item_to_bedrock(&foreign("dirt_path")),
            "custom:dirt_path"
        );
        assert_eq!(horizon_block_to_bedrock(&foreign("snow")), "custom:snow");
        assert_eq!(horizon_item_to_bedrock_aux(&foreign("red_dye")), None);
        assert_eq!(horizon_mob_to_bedrock(&foreign("zombie")), "custom:zombie");
        assert_eq!(horizon_mob_to_bedrock_strict(&foreign("zombie")), None);
        // Vanilla counterparts still resolve exactly as before.
        let apple = bedrock_item_to_horizon("minecraft:apple").unwrap();
        assert_eq!(horizon_item_to_bedrock(&apple), "minecraft:apple");
        let zombie = bedrock_mob_to_horizon("zombie").unwrap();
        assert_eq!(horizon_mob_to_bedrock(&zombie), "zombie");
        assert_eq!(
            horizon_mob_to_bedrock_strict(&zombie).as_deref(),
            Some("zombie")
        );
    }

    #[test]
    fn geyser_crosswalk_classifies_pairs_without_upgrading_guesses() {
        let pair = |java, bedrock, bedrock_data| {
            geyser_item_crosswalk(GeyserItemMapping {
                java,
                bedrock,
                bedrock_data,
            })
        };
        // Name-map agreement, divergent in both directions.
        assert_eq!(
            pair("minecraft:dirt_path", "minecraft:grass_path", 0),
            GeyserCrosswalk::Agree
        );
        assert_eq!(pair("apple", "apple", 0), GeyserCrosswalk::Agree);
        // Aux agreement: dye uses the sourced reversed order, so
        // red is data 1 (not the Java-order 14).
        assert_eq!(
            pair("minecraft:red_dye", "minecraft:dye", 1),
            GeyserCrosswalk::Agree
        );
        assert_eq!(
            pair("minecraft:red_dye", "minecraft:dye", 14),
            GeyserCrosswalk::Disagree {
                registry_java: "minecraft:orange_dye".to_string(),
            }
        );
        // The labelled guesses agree only as unverified guesses:
        // a Geyser pair must not promote banner_pattern 8/9.
        assert_eq!(
            pair(
                "minecraft:flow_banner_pattern",
                "minecraft:banner_pattern",
                8
            ),
            GeyserCrosswalk::AgreeUnverifiedGuess
        );
        assert_eq!(
            pair(
                "minecraft:guster_banner_pattern",
                "banner_pattern",
                9
            ),
            GeyserCrosswalk::AgreeUnverifiedGuess
        );
        // A sourced slot of the same family is plain agreement.
        assert_eq!(
            pair(
                "minecraft:creeper_banner_pattern",
                "minecraft:banner_pattern",
                0
            ),
            GeyserCrosswalk::Agree
        );
        // Uncovered is never agreement: unregistered, Bedrock-only,
        // unknown aux, foreign-namespace Java id.
        assert_eq!(
            pair("minecraft:apple", "minecraft:does_not_exist", 0),
            GeyserCrosswalk::Uncovered
        );
        assert_eq!(
            pair("minecraft:apple", "minecraft:element_1", 0),
            GeyserCrosswalk::Uncovered
        );
        assert_eq!(
            pair("minecraft:red_dye", "minecraft:dye", 99),
            GeyserCrosswalk::Uncovered
        );
        assert_eq!(
            pair("custom:apple", "minecraft:apple", 0),
            GeyserCrosswalk::Uncovered
        );
        // A malformed Java id (second `:` in the path) is
        // uncovered too, never a disagreement: the registry
        // resolves the Bedrock side to `red_dye`, but Geyser
        // asserted no valid Java id to disagree with. The
        // same holds for every other invalid identifier
        // spelling (upper-case, embedded/trailing space):
        // none of them is a Java id the registry could
        // disagree with.
        for malformed in [
            "minecraft:red_dye:extra",
            "minecraft:RED_DYE",
            "RED_DYE",
            "minecraft:red dye",
            "minecraft:red_dye ",
        ] {
            assert_eq!(
                pair(malformed, "minecraft:dye", 1),
                GeyserCrosswalk::Uncovered,
                "{malformed:?}"
            );
        }
        // A valid-form id the registry answers differently
        // is still a disagreement, not uncovered: the
        // malformed gate must not swallow real verdicts.
        assert_eq!(
            pair("minecraft:red-dye", "minecraft:dye", 1),
            GeyserCrosswalk::Disagree {
                registry_java: "minecraft:red_dye".to_string(),
            }
        );
        // Geyser-shaped strict conversions round-trip, and refuse
        // what the infallible wrappers would pass through.
        assert_eq!(
            geyser_java_item_to_bedrock("minecraft:red_dye"),
            Some(("minecraft:dye".to_string(), 1))
        );
        assert_eq!(
            geyser_java_item_to_bedrock("dirt_path"),
            Some(("minecraft:grass_path".to_string(), 0))
        );
        assert_eq!(geyser_java_item_to_bedrock("custom:red_dye"), None);
        assert_eq!(
            geyser_java_item_to_bedrock("minecraft:red_dye:extra"),
            None
        );
        assert_eq!(geyser_java_item_to_bedrock("minecraft:RED_DYE"), None);
        assert_eq!(
            geyser_java_item_to_bedrock("minecraft:does_not_exist"),
            None
        );
        assert_eq!(
            geyser_bedrock_item_to_java("minecraft:dye", 1)
                .unwrap()
                .to_string(),
            "minecraft:red_dye"
        );
        assert!(geyser_bedrock_item_to_java("minecraft:dye", 99).is_none());
        assert!(geyser_bedrock_item_to_java("custom:apple", 0).is_none());
    }

    #[test]
    fn damage_chain_matches_vanilla_arithmetic() {
        // 10 dmg, 20 armor, 8 toughness: effective = max(4, 20-10/4)=17.5
        // -> 10 * (1 - 17.5/25) = 3.0.
        let inputs = DamageInputs {
            armor_points: 20,
            toughness: 8.0,
            armor_effectiveness_factor: 1.0,
            ..Default::default()
        };
        assert!((damage_after_reduction(10.0, inputs) - 3.0).abs() < 1e-6);
        // EPF 20 caps at 80% reduction; Resistance I is -20%.
        let inputs = DamageInputs {
            epf: 20.0,
            armor_effectiveness_factor: 1.0,
            ..Default::default()
        };
        assert!((damage_after_reduction(10.0, inputs) - 2.0).abs() < 1e-6);
        let inputs = DamageInputs {
            resistance_level: 1,
            armor_effectiveness_factor: 1.0,
            ..Default::default()
        };
        assert!((damage_after_reduction(10.0, inputs) - 8.0).abs() < 1e-6);
        // Resistance V negates fully (Horizon positive() clamp).
        let inputs = DamageInputs {
            resistance_level: 5,
            armor_effectiveness_factor: 1.0,
            ..Default::default()
        };
        assert_eq!(damage_after_reduction(10.0, inputs), 0.0);
        // Bypass armor skips the armor step only.
        let inputs = DamageInputs {
            armor_points: 20,
            bypass_armor: true,
            armor_effectiveness_factor: 1.0,
            ..Default::default()
        };
        assert!((damage_after_reduction(10.0, inputs) - 10.0).abs() < 1e-6);
    }

    #[test]
    fn damage_chain_corrupt_inputs_fail_closed() {
        // Non-finite / non-positive amount is no damage, never inf.
        for amount in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -1.0, 0.0] {
            assert_eq!(
                damage_after_reduction(amount, DamageInputs::default()),
                0.0
            );
        }
        // Negative armor floors at 0 instead of amplifying past 10.
        let inputs = DamageInputs {
            armor_points: -20,
            ..Default::default()
        };
        assert_eq!(damage_after_reduction(10.0, inputs), 10.0);
        // NaN toughness reads as 0: armor-only reduction, not immunity.
        // 10 dmg, 20 armor, 0 toughness: max(4, 20-10/2)=15 -> 4.0.
        let inputs = DamageInputs {
            armor_points: 20,
            toughness: f64::NAN,
            ..Default::default()
        };
        assert!((damage_after_reduction(10.0, inputs) - 4.0).abs() < 1e-6);
        // NaN EPF is no protection; +inf EPF caps at the 20 clamp.
        let inputs = DamageInputs {
            epf: f32::NAN,
            ..Default::default()
        };
        assert_eq!(damage_after_reduction(10.0, inputs), 10.0);
        let inputs = DamageInputs {
            epf: f32::INFINITY,
            ..Default::default()
        };
        assert!((damage_after_reduction(10.0, inputs) - 2.0).abs() < 1e-6);
        // Resistance past V (incl. wrapping-huge) stays full negation,
        // never wraps into amplification; negative is none.
        for level in [6, i32::MAX] {
            let inputs = DamageInputs {
                resistance_level: level,
                ..Default::default()
            };
            assert_eq!(damage_after_reduction(10.0, inputs), 0.0);
        }
        let inputs = DamageInputs {
            resistance_level: i32::MIN,
            ..Default::default()
        };
        assert_eq!(damage_after_reduction(10.0, inputs), 10.0);
        // NaN / >1 effectiveness factor is the neutral 1.0, not immunity:
        // same 3.0 as the valid 20-armor/8-toughness chain above.
        for factor in [f32::NAN, f32::INFINITY, 2.0] {
            let inputs = DamageInputs {
                armor_points: 20,
                toughness: 8.0,
                armor_effectiveness_factor: factor,
                ..Default::default()
            };
            assert!((damage_after_reduction(10.0, inputs) - 3.0).abs() < 1e-6);
        }
        // A finite amount past f32::MAX stays finite and unamplified.
        let result = damage_after_reduction(f64::MAX, DamageInputs::default());
        assert!(result.is_finite() && result > 0.0 && result <= f64::MAX);
    }

    #[test]
    fn food_state_eat_and_tick() {
        let mut food = BedrockFood::default();
        food.data.food = 10;
        food.data.saturation = 0.0;
        assert!(food.can_eat(false, false));
        food.eat(8.0, 12.8); // steak
        assert_eq!(food.data.food, 18);
        assert!((food.data.saturation - 12.8).abs() < 1e-6);
        food.eat(8.0, 12.8);
        assert_eq!(food.data.food, 20);
        assert!(food.data.saturation <= 20.0);
        assert!(!food.can_eat(false, false));
        assert!(food.can_eat(true, false));
        assert_eq!(consume_ticks(1.6), 32);
        assert_eq!(consume_ticks(0.8), 16);
        // Starvation: food 0, hard difficulty, 80 ticks -> one hit.
        let mut food = BedrockFood {
            difficulty: HorizonDifficulty::Hard,
            ..Default::default()
        };
        food.data.food = 0;
        food.data.saturation = 0.0;
        for _ in 0..80 {
            food.tick();
        }
        assert_eq!(food.events, vec![FoodEvent::Starve(1.0)]);
    }

    #[test]
    fn food_eat_corrupt_extremes_never_wrap_or_poison() {
        // Corrupt huge nutrition caps at 20, never wraps to 0
        // (Horizon's wrapping_add + clamp did exactly that).
        let mut food = BedrockFood::default();
        food.data.food = 10;
        food.data.saturation = 0.0;
        food.eat(f32::INFINITY, 5.0);
        assert_eq!(food.data.food, 20);
        assert_eq!(food.data.saturation, 5.0);
        food.data.food = 10;
        food.data.saturation = 0.0;
        food.eat_with_modifier(i32::MAX, 0.8);
        assert_eq!(food.data.food, 20);
        assert_eq!(food.data.saturation, 20.0);
        // Corrupt huge negative nutrition floors at 0.
        food.eat(f32::NEG_INFINITY, 5.0);
        assert_eq!(food.data.food, 0);
        assert_eq!(food.data.saturation, 0.0);
        food.data.food = 20;
        food.eat_with_modifier(i32::MIN, 0.8);
        assert_eq!(food.data.food, 0);
        // The gain is computed from the unclamped nutrition
        // (about -3.4e9); Horizon's upper-only cap stored it
        // as a hugely negative saturation. It floors at 0.
        assert_eq!(food.data.saturation, 0.0);
        // NaN hunger is no nutrition; NaN saturation is no gain
        // and never poisons the stored saturation.
        food.data.food = 10;
        food.data.saturation = 3.0;
        food.eat(f32::NAN, f32::NAN);
        assert_eq!(food.data.food, 10);
        assert_eq!(food.data.saturation, 3.0);
        food.eat_with_modifier(8, f32::NAN);
        assert_eq!(food.data.food, 18);
        assert_eq!(food.data.saturation, 3.0);
        // A NaN saturation already stored heals on the next eat.
        food.data.saturation = f32::NAN;
        food.eat(1.0, 2.0);
        assert_eq!(food.data.food, 19);
        assert_eq!(food.data.saturation, 2.0);
        // A -inf saturation gain floors at 0, never poisons:
        // the next normal meal saturates normally again.
        food.data.food = 10;
        food.data.saturation = 3.0;
        food.eat(0.0, f32::NEG_INFINITY);
        assert_eq!(food.data.saturation, 0.0);
        food.eat(8.0, 12.8);
        assert_eq!(food.data.food, 18);
        assert!((food.data.saturation - 12.8).abs() < 1e-6);
        // A finite negative gain still reduces stored
        // saturation, floored at 0; a negative saturation
        // already stored heals on the next eat.
        food.data.food = 10;
        food.data.saturation = 3.0;
        food.eat(0.0, -1.0);
        assert_eq!(food.data.saturation, 2.0);
        food.data.saturation = -5.0;
        food.eat(1.0, 2.0);
        assert_eq!(food.data.food, 11);
        assert_eq!(food.data.saturation, 0.0);
        // Corrupt stored hunger is clamped before eating, so a
        // normal steak cannot wrap it either.
        food.data.food = i32::MAX;
        food.data.saturation = 0.0;
        food.eat(8.0, 12.8);
        assert_eq!(food.data.food, 20);
        assert!((food.data.saturation - 12.8).abs() < 1e-6);
    }

    #[test]
    fn shield_rules_match_bedrock_values() {
        // Delegation: adapter wrapper must return the canonical
        // items::shield_rules preset field-for-field (BlockingRules
        // has no PartialEq, so compare fields; values below are the
        // Bedrock expectations, not a restated preset).
        let canonical = crate::inventory::items::shield_rules();
        let rules = shield_rules();
        assert_eq!(rules.delay_seconds, canonical.delay_seconds);
        assert_eq!(rules.disable_scale, canonical.disable_scale);
        assert_eq!(rules.reductions.len(), canonical.reductions.len());
        for (got, want) in rules.reductions.iter().zip(&canonical.reductions) {
            assert_eq!(got.horizontal_angle, want.horizontal_angle);
            assert_eq!(got.types, want.types);
            assert_eq!(got.base, want.base);
            assert_eq!(got.factor, want.factor);
        }
        assert_eq!(rules.item_damage.threshold, canonical.item_damage.threshold);
        assert_eq!(rules.item_damage.base, canonical.item_damage.base);
        assert_eq!(rules.item_damage.factor, canonical.item_damage.factor);
        assert_eq!(rules.delay_ticks(), 5);
        assert_eq!(rules.disable_ticks(5.0), 100);
        assert_eq!(rules.item_damage.apply(2.9), 0);
        assert_eq!(rules.item_damage.apply(3.0), 4);
        assert_eq!(rules.item_damage.apply(10.5), 11);
        assert_eq!(shield_blocked_damage(10.0, 0.0), 10.0);
        assert_eq!(shield_blocked_damage(10.0, 180.0), 0.0);
        // Corrupt inputs fail closed: a NaN/-inf angle used to
        // slip past Horizon's `angle > threshold` test and
        // block the full hit, NaN damage returned NaN, and
        // negative damage returned negative blocked.
        assert_eq!(shield_blocked_damage(10.0, f64::NAN), 0.0);
        assert_eq!(shield_blocked_damage(10.0, f64::NEG_INFINITY), 0.0);
        assert_eq!(shield_blocked_damage(10.0, f64::INFINITY), 0.0);
        assert_eq!(shield_blocked_damage(f64::NAN, 0.0), 0.0);
        assert_eq!(shield_blocked_damage(f64::INFINITY, 0.0), 0.0);
        assert_eq!(shield_blocked_damage(-10.0, 0.0), 0.0);
        assert_eq!(shield_blocked_damage(0.0, 0.0), 0.0);
        // The angle is a magnitude: behind stays behind and a
        // signed frontal angle blocks as its absolute value.
        assert_eq!(shield_blocked_damage(10.0, -180.0), 0.0);
        assert_eq!(
            shield_blocked_damage(10.0, -45.0),
            shield_blocked_damage(10.0, 45.0)
        );
        // A finite damage past f32::MAX blocks at most itself,
        // never the `inf` its f32 cast used to produce — and
        // never nothing, either: Horizon's resolve now
        // fail-closes that `inf` cast to 0 blocked, so the
        // wide arm resolves the preset in f64 (head-on and
        // frontal full block, behind nothing, at the cap's
        // edge and at f64::MAX alike).
        assert_eq!(shield_blocked_damage(1e300, 0.0), 1e300);
        assert_eq!(shield_blocked_damage(1e300, 45.0), 1e300);
        assert_eq!(shield_blocked_damage(1e300, 180.0), 0.0);
        assert_eq!(shield_blocked_damage(1e300, -180.0), 0.0);
        let just_past_cap = f64::from(f32::MAX) * 2.0;
        assert_eq!(shield_blocked_damage(just_past_cap, 0.0), just_past_cap);
        assert_eq!(shield_blocked_damage(f64::MAX, 0.0), f64::MAX);
        assert_eq!(shield_blocked_damage(f64::MAX, 180.0), 0.0);
    }

    #[test]
    fn cooldowns_keyed_by_horizon_id() {
        let mut cooldowns = BedrockCooldowns::new();
        cooldowns.add("minecraft:ender_pearl", 20);
        assert!(cooldowns.is_on_cooldown("ender_pearl"));
        for _ in 0..20 {
            cooldowns.tick();
        }
        assert!(!cooldowns.is_on_cooldown("minecraft:ender_pearl"));

        // Renamed ids share one group in both directions: added
        // under the Bedrock spelling, seen under the Horizon
        // spelling (and vice versa), keyed by the Horizon id.
        let mut cooldowns = BedrockCooldowns::new();
        cooldowns.add("minecraft:zombie_pigman_spawn_egg", 20);
        assert!(cooldowns.is_on_cooldown("minecraft:zombified_piglin_spawn_egg"));
        let mut cooldowns = BedrockCooldowns::new();
        cooldowns.add("minecraft:zombified_piglin_spawn_egg", 20);
        assert!(cooldowns.is_on_cooldown("minecraft:zombie_pigman_spawn_egg"));
        // The Horizon-spelling path stays strict.
        cooldowns.add("minecraft:dye", 20);
        cooldowns.add("minecraft:does_not_exist", 20);
        cooldowns.add("custom:zombified_piglin_spawn_egg", 20);
        assert!(!cooldowns.is_on_cooldown("minecraft:dye"));
        let mut ended = Vec::new();
        for _ in 0..20 {
            ended.extend(cooldowns.tick());
        }
        assert_eq!(ended, vec!["minecraft:zombified_piglin_spawn_egg".to_string()]);
    }

    #[test]
    fn cooldown_empty_hint_never_answers_or_loses_timing() {
        // Fresh / nothing filed: the empty-count fast path
        // answers every gate form and tick ends nothing, and
        // an unresolvable add files nothing (count stays
        // zero).
        let mut cooldowns = BedrockCooldowns::new();
        assert_eq!(cooldowns.filed_groups, 0);
        assert!(!cooldowns.is_on_cooldown("minecraft:shield"));
        assert!(!cooldowns.is_group_on_cooldown("minecraft:shield"));
        assert!(cooldowns.tick().is_empty());
        cooldowns.add("minecraft:does_not_exist", 20);
        cooldowns.add_group("minecraft:chorus_fruit", 0);
        assert_eq!(cooldowns.filed_groups, 0);
        assert!(cooldowns.tick().is_empty());

        // A filed cooldown still runs its full duration
        // after those skipped empty ticks, ends exactly
        // once, and the count returns to zero so the fast
        // path resumes.
        cooldowns.add("minecraft:ender_pearl", 2);
        assert!(cooldowns.is_on_cooldown("ender_pearl"));
        assert!(cooldowns.tick().is_empty());
        assert!(cooldowns.is_on_cooldown("minecraft:ender_pearl"));
        assert_eq!(
            cooldowns.tick(),
            vec!["minecraft:ender_pearl".to_string()]
        );
        assert_eq!(cooldowns.filed_groups, 0);
        assert!(!cooldowns.is_on_cooldown("minecraft:ender_pearl"));
        assert!(cooldowns.tick().is_empty());

        // Repeat adds of one group are one filed entry:
        // the count stays exact (the old upper-bound hint
        // stayed positive forever after this, losing the
        // fast path for the rest of the session), a refresh
        // still extends the cooldown, it ends exactly once,
        // and the count returns to zero. Canonical-merged
        // spellings through `add_group` count once too, and
        // later adds still file, run and end normally.
        cooldowns.add("minecraft:shield", 1);
        cooldowns.add("shield", 2);
        assert_eq!(cooldowns.filed_groups, 1);
        assert!(cooldowns.is_on_cooldown("minecraft:shield"));
        assert!(cooldowns.tick().is_empty());
        assert!(cooldowns.is_on_cooldown("minecraft:shield"));
        assert_eq!(cooldowns.tick(), vec!["minecraft:shield".to_string()]);
        assert_eq!(cooldowns.filed_groups, 0);
        assert!(!cooldowns.is_on_cooldown("minecraft:shield"));
        assert!(!cooldowns.is_group_on_cooldown("minecraft:shield"));
        assert!(cooldowns.tick().is_empty());
        cooldowns.add_group("chorus_fruit", 1);
        cooldowns.add_group("minecraft:chorus_fruit", 1);
        assert_eq!(cooldowns.filed_groups, 1);
        assert!(cooldowns.is_group_on_cooldown("minecraft:chorus_fruit"));
        assert_eq!(
            cooldowns.tick(),
            vec!["minecraft:chorus_fruit".to_string()]
        );
        assert_eq!(cooldowns.filed_groups, 0);
        assert!(!cooldowns.is_group_on_cooldown("minecraft:chorus_fruit"));
    }

    #[test]
    fn cooldown_group_name_form_matches_identifier_form() {
        // `BedrockCooldowns::group` resolves through the string
        // form (`bedrock_item_to_horizon_name`) to skip the
        // Identifier + `to_string` round-trip per gate check;
        // it must answer exactly what the Identifier form did:
        // identity, renamed (both spellings), the pinned
        // beetroot/snow item meanings, and strict `None` for
        // aux-dependent / unregistered / foreign-namespace ids.
        for name in [
            "minecraft:shield",
            "shield",
            "minecraft:ender_pearl",
            "minecraft:zombie_pigman_spawn_egg",
            "minecraft:zombified_piglin_spawn_egg",
            "minecraft:beetroot",
            "beetroot",
            "minecraft:snow",
            "snow",
            "minecraft:grass_path",
            "minecraft:oak_boat",
            "minecraft:minecart",
        ] {
            assert_eq!(
                bedrock_item_to_horizon_name(name),
                bedrock_item_to_horizon(name).map(|id| id.to_string()),
                "{name}"
            );
        }
        assert_eq!(
            BedrockCooldowns::group("minecraft:shield").as_deref(),
            Some("minecraft:shield")
        );
        assert_eq!(
            BedrockCooldowns::group("minecraft:zombie_pigman_spawn_egg").as_deref(),
            Some("minecraft:zombified_piglin_spawn_egg")
        );
        assert_eq!(
            BedrockCooldowns::group("minecraft:zombified_piglin_spawn_egg").as_deref(),
            Some("minecraft:zombified_piglin_spawn_egg")
        );
        assert_eq!(
            BedrockCooldowns::group("minecraft:snow").as_deref(),
            Some("minecraft:snow")
        );
        for strict_none in [
            "minecraft:dye",
            "minecraft:does_not_exist",
            "custom:shield",
            "custom:zombified_piglin_spawn_egg",
            "",
        ] {
            assert_eq!(BedrockCooldowns::group(strict_none), None, "{strict_none}");
        }
    }

    #[test]
    fn poi_and_modes_and_slots() {
        assert_eq!(
            horizon_poi_for_block("minecraft:blast_furnace", false),
            Some(HorizonPoiType::Armorer)
        );
        assert_eq!(
            horizon_poi_for_block("minecraft:portal", false),
            Some(HorizonPoiType::NetherPortal)
        );
        assert_eq!(horizon_poi_for_block("minecraft:bed", false), None);
        assert_eq!(
            horizon_poi_for_block("minecraft:bed", true),
            Some(HorizonPoiType::Home)
        );
        assert_eq!(horizon_poi_for_block("minecraft:stone", false), None);
        // State-translated forms classify through the same
        // Horizon record: lit workstation forms, default-fill
        // cauldron, and a stray bed_head flag on a non-bed
        // (part=head lands on the state, classification ignores
        // it outside beds) all resolve as before the routing.
        assert_eq!(
            horizon_poi_for_block("minecraft:lit_blast_furnace", false),
            Some(HorizonPoiType::Armorer)
        );
        assert_eq!(
            horizon_poi_for_block("minecraft:lit_smoker", false),
            Some(HorizonPoiType::Butcher)
        );
        assert_eq!(
            horizon_poi_for_block("minecraft:cauldron", false),
            Some(HorizonPoiType::Leatherworker)
        );
        assert_eq!(
            horizon_poi_for_block("minecraft:bell", true),
            Some(HorizonPoiType::Meeting)
        );
        // Bed spellings: bare and minecraft: resolve behind
        // the head check; a foreign namespace and the Java
        // colour form do not (strict Bedrock, as villager
        // pins for red_bed).
        assert_eq!(
            horizon_poi_for_block("bed", true),
            Some(HorizonPoiType::Home)
        );
        assert_eq!(horizon_poi_for_block("custom:bed", true), None);
        assert_eq!(horizon_poi_for_block("minecraft:red_bed", true), None);
        assert_eq!(horizon_poi_for_block("custom:blast_furnace", false), None);
        assert_eq!(horizon_game_mode(1), Some(GameMode::Creative));
        assert_eq!(horizon_game_mode(99), None);
        // The delegated game-mode duplicate agrees with its
        // canonical owner. (`short_name` has no adapter wrapper
        // to pin any more; the namespaced equipment-slot assert
        // below goes through the strict `minecraft_short` gate.)
        for id in -1..=4 {
            assert_eq!(
                horizon_game_mode(id),
                crate::inventory::gameplay::horizon_game_mode(id)
            );
        }
        assert_eq!(horizon_difficulty(3), Some(HorizonDifficulty::Hard));
        assert_eq!(horizon_difficulty(4), None);
        assert_eq!(
            horizon_equipment_slot("chest"),
            Some(EquipmentSlot::Chest)
        );
        assert_eq!(
            horizon_equipment_slot("minecraft:chest"),
            Some(EquipmentSlot::Chest)
        );
        // A foreign namespace never aliases the vanilla slot
        // (the rsplit `short_name` slip): only bare and
        // `minecraft:` spellings resolve, aliases included.
        assert_eq!(horizon_equipment_slot("custom:chest"), None);
        assert_eq!(horizon_equipment_slot(":chest"), None);
        assert_eq!(horizon_equipment_slot("a:b:chest"), None);
        assert_eq!(
            horizon_equipment_slot("minecraft:helmet"),
            Some(EquipmentSlot::Head)
        );
        assert_eq!(bedrock_equipment_slot_name(EquipmentSlot::MainHand), "mainhand");
    }

    #[test]
    fn immunity_and_fall_and_trade() {
        let mut inputs = ImmunityInputs::default();
        assert!(!player_damage_immune(&mut inputs));
        inputs.is_fall = true;
        inputs.fall_damage_rule = false;
        assert!(player_damage_immune(&mut inputs));
        inputs.fall_damage_rule = true;
        inputs.client_loaded = false;
        assert!(player_damage_immune(&mut inputs));

        let mut fall = FallTracker::default();
        assert_eq!(fall.step(-3.0, false), None);
        assert_eq!(fall.step(-4.0, false), None);
        assert_eq!(fall.step(0.0, true), Some(7.0));
        assert_eq!(fall.fall_distance, 0.0);

        assert_eq!(modified_cost_count(10, 3, 0.2, 0), 16);
        assert_eq!(modified_cost_count(10, -3, 0.2, 0), 10);
        assert_eq!(modified_cost_count(1, 0, 0.05, -5), 1);
        // Corrupt persisted extremes saturate at the 1..=64
        // clamp, never wrap Horizon's i32 sum to a cheap
        // price (or panic in debug): the special-price field
        // the villager lane passed raw, and huge
        // base/demand/multiplier through an unclamping
        // wrapper.
        assert_eq!(modified_cost_count(64, 0, 0.2, i32::MAX), 64);
        assert_eq!(modified_cost_count(64, 0, 0.2, i32::MIN), 1);
        assert_eq!(modified_cost_count(i32::MAX, i32::MAX, f32::INFINITY, i32::MAX), 64);
        assert_eq!(modified_cost_count(i32::MIN, i32::MIN, f32::NAN, i32::MIN), 1);
        assert_eq!(modified_cost_count(10, 3, f32::NAN, 0), 10);
        assert_eq!(modified_cost_count(10, 3, -1.0, 0), 10);
    }

    #[test]
    fn fall_tracker_corrupt_stored_distance_never_poisons() {
        // Non-finite stored state is the owner's corrupt
        // tick: it clears to 0 and that tick's drop does
        // not accumulate (pre-sanitizing here used to
        // defeat the skip, so a downward landing step on
        // NaN/+-inf reported a fall). The next real drop
        // accumulates and lands normally.
        for corrupt in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let mut fall = FallTracker {
                fall_distance: corrupt,
                in_water: false,
            };
            assert_eq!(fall.step(-3.0, false), None);
            assert_eq!(fall.fall_distance, 0.0);
            assert_eq!(fall.step(-3.0, false), None);
            assert_eq!(fall.fall_distance, 3.0);
            assert_eq!(fall.step(0.0, true), Some(3.0));
            assert_eq!(fall.fall_distance, 0.0);
            // Landing on corrupt state, downward step
            // included, reports no fall and resets.
            let mut fall = FallTracker {
                fall_distance: corrupt,
                in_water: false,
            };
            assert_eq!(fall.step(-3.0, true), None);
            assert_eq!(fall.fall_distance, 0.0);
        }
        // A finite negative stored distance clears to 0
        // without skipping the tick: the drop counts in
        // full instead of being cancelled (-10 + 3).
        let mut fall = FallTracker {
            fall_distance: -10.0,
            in_water: false,
        };
        assert_eq!(fall.step(-3.0, false), None);
        assert_eq!(fall.fall_distance, 3.0);
        assert_eq!(fall.step(0.0, true), Some(3.0));
        assert_eq!(fall.fall_distance, 0.0);
        // Valid stored distance is untouched, and a corrupt
        // airborne `dy` keeps it (Horizon skips non-finite
        // movement) instead of poisoning the accumulator.
        let mut fall = FallTracker {
            fall_distance: 2.5,
            in_water: false,
        };
        assert_eq!(fall.step(f64::NAN, false), None);
        assert_eq!(fall.step(f64::NEG_INFINITY, false), None);
        assert_eq!(fall.fall_distance, 2.5);
        assert_eq!(fall.step(-1.5, false), None);
        assert_eq!(fall.step(0.0, true), Some(4.0));
    }

    #[test]
    fn mining_direct_horizon_arithmetic() {
        let ground = destroy_speed_modifiers(0, None, None, true, false);
        // Stone 1.5: fist 150 ticks, diamond-tier speed 8 -> 6 ticks.
        assert_eq!(mining_ticks(1.0, &ground, 1.5, false), Some(150));
        assert_eq!(mining_ticks(8.0, &ground, 1.5, true), Some(6));
        // Unbreakable never progresses.
        assert_eq!(mining_ticks(8.0, &ground, -1.0, true), None);
        assert_eq!(mining_progress(8.0, &ground, -1.0, true), 0.0);
        // Efficiency V adds 26 to a tool speed above 1 only.
        let eff5 = destroy_speed_modifiers(5, None, None, true, false);
        assert_eq!(eff5.mining_efficiency, 26.0);
        assert!(mining_progress(8.0, &eff5, 1.5, true) > mining_progress(8.0, &ground, 1.5, true));
        // Airborne divides by 5; haste I is x1.2; fatigue I is x0.3.
        let air = destroy_speed_modifiers(0, None, None, false, false);
        assert_eq!(mining_ticks(1.0, &air, 0.5, true), Some(75));
        assert_eq!(destroy_speed_modifiers(0, Some(0), None, true, false).haste, 1.2);
        assert_eq!(destroy_speed_modifiers(0, None, Some(0), true, false).mining_fatigue, 0.3);
        // Negative amplifiers clamp to 0 (level I), never invert.
        assert_eq!(destroy_speed_modifiers(0, Some(-3), None, true, false).haste, 1.2);
        assert_eq!(destroy_speed_modifiers(0, None, Some(-3), true, false).mining_fatigue, 0.3);
        // Hardness 0 breaks in exactly one tick, even airborne.
        assert_eq!(mining_progress(0.2, &air, 0.0, true), 1.0);
        assert_eq!(mining_ticks(0.2, &air, 0.0, true), Some(1));
        // ...but only at a positive speed: a zero/negative/NaN
        // tool speed, or modifiers zeroing the speed, never
        // progresses even at hardness 0 (the deleted local
        // shortcut instant-broke torches/grass for all of these,
        // where Horizon's `destroy_progress` answers 0).
        for corrupt_speed in [0.0, -1.0, f32::NAN] {
            assert_eq!(
                mining_progress(corrupt_speed, &ground, 0.0, true),
                0.0
            );
            assert_eq!(
                mining_ticks(corrupt_speed, &ground, 0.0, true),
                None
            );
        }
        let mut zeroed = ground;
        zeroed.haste = 0.0;
        assert_eq!(mining_progress(8.0, &zeroed, 0.0, true), 0.0);
        assert_eq!(mining_ticks(8.0, &zeroed, 0.0, true), None);
        // Corrupt progress never reports 0 ticks (the plain
        // cast did, for both arms): NaN hardness / tool speed
        // never breaks, infinite tool speed breaks in one
        // tick like hardness 0, progress past 1 is one tick,
        // hardness below -1 stays never, and a tiny positive
        // progress saturates instead of wrapping.
        assert_eq!(mining_ticks(8.0, &ground, f32::NAN, true), None);
        assert_eq!(mining_ticks(f32::NAN, &ground, 1.5, true), None);
        assert_eq!(
            mining_ticks(f32::INFINITY, &ground, 1.5, true),
            Some(1)
        );
        assert_eq!(mining_ticks(1000.0, &ground, 0.5, true), Some(1));
        assert_eq!(mining_ticks(8.0, &ground, -2.0, true), None);
        assert_eq!(
            mining_ticks(1e-30, &ground, 1.5, true),
            Some(u32::MAX)
        );
        // Extremes the player duplicate already survives
        // (its corrupt-amplifier test): huge Efficiency must
        // not overflow the square, and `i32::MAX` amplifiers
        // must not overflow `amp + 1`. The composed player
        // form clamps amplifiers to `0..=255` (haste 52.2)
        // and caps fatigue at amp 3 before calling here.
        let huge = destroy_speed_modifiers(
            u32::MAX, Some(i32::MAX), Some(i32::MAX), true, false);
        assert!(huge.mining_efficiency.is_finite());
        assert!(huge.haste.is_finite() && huge.haste > 1.0);
        // Fatigue caps at level IV's Bedrock scale 0.0081
        // (owner `mining_fatigue_factor`), not Java's old
        // ten-times-slower 0.00081 this assert once pinned.
        assert_eq!(huge.mining_fatigue, 0.0081);
        let clamped = destroy_speed_modifiers(
            u32::MAX, Some(255), Some(3), true, false);
        assert!(clamped.mining_efficiency.is_finite());
        assert!((clamped.haste - 52.2).abs() < 1e-4);
        assert_eq!(clamped.mining_fatigue, 0.0081);
    }

    #[test]
    fn enchant_level_names_direct_horizon() {
        assert_eq!(enchant_level_name(1), "I");
        assert_eq!(enchant_level_name(5), "V");
        assert_eq!(enchant_level_name(10), "X");
    }

    #[test]
    fn cooldown_seconds_and_ended_groups() {
        let mut cooldowns = BedrockCooldowns::new();
        cooldowns.add_seconds("minecraft:ender_pearl", 1.0);
        assert!(cooldowns.is_on_cooldown("ender_pearl"));
        let mut ended = Vec::new();
        for _ in 0..20 {
            ended = cooldowns.tick();
        }
        assert_eq!(ended, vec!["minecraft:ender_pearl".to_string()]);
        assert!(!cooldowns.is_on_cooldown("minecraft:ender_pearl"));
        // Non-positive adds are ignored, not inserted expired.
        cooldowns.add("minecraft:ender_pearl", 0);
        cooldowns.add("minecraft:ender_pearl", -5);
        cooldowns.add_seconds("minecraft:ender_pearl", 0.0);
        assert!(!cooldowns.is_on_cooldown("minecraft:ender_pearl"));
        cooldowns.add("minecraft:chorus_fruit", 20);
        assert!(cooldowns.is_on_cooldown("minecraft:chorus_fruit"));
    }

    #[test]
    fn cooldown_corrupt_seconds_never_poison() {
        // Corrupt seconds are no cooldown, never an
        // `i32::MAX`-tick one (`+inf` through Horizon's raw
        // `(seconds * 20.0) as i32` cast did exactly that).
        for seconds in [
            f32::NAN,
            f32::INFINITY,
            f32::NEG_INFINITY,
            0.0,
            -1.0,
        ] {
            let mut cooldowns = BedrockCooldowns::new();
            cooldowns.add_seconds("minecraft:ender_pearl", seconds);
            assert!(
                !cooldowns.is_on_cooldown("minecraft:ender_pearl"),
                "seconds {seconds}"
            );
        }
        // Finite positive durations are unchanged, truncation
        // included: 0.04s is 0 ticks (no cooldown), 0.06s is 1.
        let mut cooldowns = BedrockCooldowns::new();
        cooldowns.add_seconds("minecraft:ender_pearl", 0.04);
        assert!(!cooldowns.is_on_cooldown("minecraft:ender_pearl"));
        cooldowns.add_seconds("minecraft:ender_pearl", 0.06);
        assert!(cooldowns.is_on_cooldown("minecraft:ender_pearl"));
        assert_eq!(cooldowns.tick(), vec!["minecraft:ender_pearl".to_string()]);
    }

    #[test]
    fn boat_wood_and_rider_yaw_direct_gameplay() {
        assert_eq!(boat_wood("minecraft:oak_boat"), Some(("oak", false)));
        assert_eq!(
            boat_wood("minecraft:spruce_chest_boat"),
            Some(("spruce", true))
        );
        assert_eq!(boat_wood("minecraft:bamboo_raft"), Some(("bamboo", false)));
        // Generic aux-carrying ids and non-boats are refused, not guessed.
        assert_eq!(boat_wood("minecraft:boat"), None);
        assert_eq!(boat_wood("minecraft:chest_boat"), None);
        assert_eq!(boat_wood("minecraft:apple"), None);
        // Rider yaw clamps to +/-105 from the boat's facing:
        // offset 200 wraps to -160, clamps to -105, so yaw moves
        // to (200 - 105) + 160 = 255 and the returned yRotO delta
        // is target - wrapped = -105 - (-160) = 55.
        let mut yaw = 200.0f32;
        let delta = clamp_boat_rider_yaw(&mut yaw, 0.0);
        assert!((delta - 55.0).abs() < 1e-4, "delta {delta}");
        assert!((yaw - 255.0).abs() < 1e-4, "yaw {yaw}");
        // Inside the clamp: yaw unchanged, zero delta.
        let mut yaw = 30.0f32;
        let delta = clamp_boat_rider_yaw(&mut yaw, 0.0);
        assert!(delta.abs() < 1e-4, "delta {delta}");
        assert!((yaw - 30.0).abs() < 1e-4, "yaw {yaw}");
        // Dimensions / chest size are Horizon's constants direct.
        assert_eq!(boat_dimensions(), (1.375, 0.5625));
        assert_eq!(boat_chest_slots(), 27);
    }

    #[test]
    fn block_reverse_and_aux_mapping() {
        // Block-first reverse keeps the block meaning of shared
        // names, where the item wrapper keeps the item meaning.
        let snow = bedrock_item_to_horizon("minecraft:snow").unwrap();
        assert_eq!(horizon_item_to_bedrock(&snow), "minecraft:snow");
        assert_eq!(horizon_block_to_bedrock(&snow), "minecraft:snow_layer");
        let snow_block = bedrock_block_to_horizon("minecraft:snow").unwrap();
        assert_eq!(snow_block.path(), "snow_block");
        assert_eq!(horizon_block_to_bedrock(&snow_block), "minecraft:snow");
        let dirt_path = bedrock_block_to_horizon("minecraft:grass_path").unwrap();
        assert_eq!(horizon_block_to_bedrock(&dirt_path), "minecraft:grass_path");
        // Aux families resolve only through the aux wrappers.
        // Dye aux is the sourced reversed (banner) order, not
        // Java colour order: red is aux 1 and aux 14 is orange
        // (Java order would read 14 as red) — regression pin
        // against the stale Java-order expectation this test
        // previously asserted, which contradicted the Geyser
        // crosswalk test above over the same registry table.
        assert_eq!(
            bedrock_item_aux_to_horizon("minecraft:dye", 1).unwrap().path(),
            "red_dye"
        );
        assert_eq!(
            bedrock_item_aux_to_horizon("minecraft:dye", 14).unwrap().path(),
            "orange_dye"
        );
        assert_eq!(
            bedrock_item_aux_to_horizon("minecraft:boat", 1).unwrap().path(),
            "spruce_boat"
        );
        assert!(bedrock_item_aux_to_horizon("minecraft:dye", 99).is_none());
        assert!(bedrock_item_aux_to_horizon("minecraft:spawn_egg", 0).is_none());
        let red_dye = bedrock_item_aux_to_horizon("minecraft:dye", 1).unwrap();
        assert_eq!(
            horizon_item_to_bedrock_aux(&red_dye),
            Some(("minecraft:dye".to_string(), 1))
        );
        let apple = bedrock_item_to_horizon("minecraft:apple").unwrap();
        assert_eq!(
            horizon_item_to_bedrock_aux(&apple),
            Some(("minecraft:apple".to_string(), 0))
        );
    }

    #[test]
    fn mode_difficulty_and_slot_reverses() {
        for (id, mode, name) in [
            (0, GameMode::Survival, "survival"),
            (1, GameMode::Creative, "creative"),
            (2, GameMode::Adventure, "adventure"),
            (3, GameMode::Spectator, "spectator"),
        ] {
            assert_eq!(horizon_game_mode(id), Some(mode));
            assert_eq!(bedrock_game_mode(mode), id);
            assert_eq!(horizon_game_mode_from_name(name), Some(mode));
            assert_eq!(bedrock_game_mode_name(mode), name);
        }
        // Exact names only: no case folding, ids or abbreviations.
        assert_eq!(horizon_game_mode_from_name("Creative"), None);
        assert_eq!(horizon_game_mode_from_name("1"), None);
        for id in 0..=3 {
            assert_eq!(bedrock_difficulty(horizon_difficulty(id).unwrap()), id);
        }
        assert_eq!(bedrock_difficulty(HorizonDifficulty::Peaceful), 0);
        // Every slot round-trips name -> slot -> name, and the
        // menu-index delegation matches Horizon's table.
        for slot in EquipmentSlot::ALL {
            assert_eq!(
                horizon_equipment_slot(bedrock_equipment_slot_name(slot)),
                Some(slot)
            );
            if let Some(index) = bedrock_equipment_inventory_slot(slot) {
                assert_eq!(
                    horizon_equipment_slot_from_inventory(index as i32),
                    Some(slot)
                );
            }
        }
        assert_eq!(bedrock_equipment_inventory_slot(EquipmentSlot::MainHand), None);
        assert_eq!(bedrock_equipment_inventory_slot(EquipmentSlot::OffHand), Some(40));
        assert_eq!(bedrock_equipment_inventory_slot(EquipmentSlot::Head), Some(39));
        assert_eq!(horizon_equipment_slot_from_inventory(0), None);
        assert_eq!(horizon_equipment_slot_from_inventory(43), None);
    }

    #[test]
    fn food_modifier_guards_and_consume_emission() {
        let mut food = BedrockFood::default();
        food.data.food = 10;
        food.data.saturation = 0.0;
        assert!(food.needs_food());
        assert!(food.has_enough_food());
        assert!(food.enough_food_for_manoeuvres(false));
        // Steak by modifier: +8 hunger, 8 * 0.8 * 2 = 12.8 saturation.
        food.eat_with_modifier(8, 0.8);
        assert_eq!(food.data.food, 18);
        assert!((food.data.saturation - 12.8).abs() < 1e-6);
        food.data.food = 6;
        assert!(!food.has_enough_food());
        assert!(!food.enough_food_for_manoeuvres(false));
        assert!(food.enough_food_for_manoeuvres(true));
        food.data.food = 20;
        assert!(!food.needs_food());
        // 1.6s = 32 ticks; emission past 21.875% elapsed (7 ticks),
        // on every 4th remaining tick.
        assert!(!consume_should_emit(1.6, 28));
        assert!(consume_should_emit(1.6, 24));
        assert!(!consume_should_emit(1.6, 23));
        assert!(consume_should_emit(1.6, 20));
        assert!(consume_should_emit(1.6, 0));
    }

    #[test]
    fn consume_corrupt_duration_never_ticks_or_emits() {
        // Valid durations unchanged, truncation included.
        assert_eq!(consume_ticks(1.6), 32);
        assert_eq!(consume_ticks(0.05), 1);
        assert_eq!(consume_ticks(0.049), 0);
        // Corrupt durations are no duration: NaN was 0 only by
        // cast luck, +inf saturated to i32::MAX ticks and a
        // negative duration gave negative ticks.
        for seconds in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 0.0, -1.6] {
            assert_eq!(consume_ticks(seconds), 0, "{seconds}");
            for remaining in [28, 24, 4, 0, -4] {
                assert!(
                    !consume_should_emit(seconds, remaining),
                    "{seconds} {remaining}"
                );
            }
        }
        // Past the end never emits again (Horizon fired at
        // -4, -8, ...), and remaining beyond the whole
        // duration has not started emitting.
        assert!(!consume_should_emit(1.6, -4));
        assert!(!consume_should_emit(1.6, -8));
        assert!(!consume_should_emit(1.6, i32::MIN));
        assert!(!consume_should_emit(1.6, 36));
        assert!(!consume_should_emit(1.6, i32::MAX));
    }

    #[test]
    fn immunity_ordering_levels() {
        let mut inputs = ImmunityInputs::default();
        assert!(!entity_invulnerable(&mut inputs));
        assert!(!base_damage_immune(&mut inputs));
        assert!(!living_damage_immune(&mut inputs));
        assert!(!non_server_player_damage_immune(&mut inputs));
        assert!(!player_damage_immune(&mut inputs));
        // Enchantment immunity is living-level only.
        inputs.enchantment_immunity = true;
        assert!(!base_damage_immune(&mut inputs));
        assert!(living_damage_immune(&mut inputs));
        inputs.enchantment_immunity = false;
        // A disabled damage gamerule is player-level only.
        inputs.is_fall = true;
        inputs.fall_damage_rule = false;
        assert!(!living_damage_immune(&mut inputs));
        assert!(non_server_player_damage_immune(&mut inputs));
        inputs.fall_damage_rule = true;
        inputs.is_fall = false;
        // Client-not-loaded is server-player-level only.
        inputs.client_loaded = false;
        assert!(!non_server_player_damage_immune(&mut inputs));
        assert!(player_damage_immune(&mut inputs));
        inputs.client_loaded = true;
        // Invulnerability: entity level, and base unless bypassed
        // or creative-sourced.
        inputs.permanently_invulnerable = true;
        assert!(entity_invulnerable(&mut inputs));
        assert!(base_damage_immune(&mut inputs));
        inputs.bypasses_invulnerability = true;
        assert!(entity_invulnerable(&mut inputs));
        assert!(!base_damage_immune(&mut inputs));
    }

    #[test]
    fn minecart_rules_direct_gameplay() {
        assert_eq!(cart_kind("minecraft:minecart"), Some(CartKind::Rideable));
        assert_eq!(cart_kind("minecraft:chest_minecart"), Some(CartKind::Chest));
        assert_eq!(cart_kind("tnt_minecart"), Some(CartKind::Tnt));
        assert_eq!(cart_kind("minecraft:apple"), None);
        assert_eq!(cart_kind("minecraft:does_not_exist"), None);
        // Re-exported kind carries Horizon's own facts.
        assert_eq!(CartKind::Chest.slots(), 27);
        assert_eq!(CartKind::Hopper.slots(), 5);
        assert_eq!(CartKind::Spawner.item(), "minecraft:minecart");
        assert_eq!(
            cart_dimensions(),
            (f64::from(0.98f32), f64::from(0.7f32))
        );
        // One block east: push is +x at 0.05 (0.1 * 0.5, pow 1).
        let (px, pz) = cart_push_from([1.0, 64.0, 0.0], [0.0, 64.0, 0.0]).unwrap();
        assert!((px - 0.05).abs() < 1e-6, "px {px}");
        assert!(pz.abs() < 1e-9, "pz {pz}");
        assert_eq!(cart_push_from([0.0, 64.0, 0.0], [0.0, 64.0, 0.0]), None);
        assert_eq!(cart_seat([1.0, 2.0, 3.0], 0.5), [1.0, 2.5, 3.0]);
        assert!(!cart_is_destroyed(false, 40.0, false));
        assert!(cart_is_destroyed(false, 40.1, false));
        assert!(cart_is_destroyed(true, 0.0, false));
        assert!(cart_is_destroyed(false, 0.0, true));
        assert!(tnt_cart_ignites_by_collision(true, 0.01));
        assert!(!tnt_cart_ignites_by_collision(true, 0.009));
        assert!(!tnt_cart_ignites_by_collision(false, 1.0));
        assert_eq!(furnace_cart_fuel_after(0), Some(3600));
        assert_eq!(furnace_cart_fuel_after(28_400), Some(32_000));
        assert_eq!(furnace_cart_fuel_after(28_401), None);
        // Java int wrap near i32::MAX takes more fuel, as Horizon.
        assert_eq!(furnace_cart_fuel_after(i32::MAX), Some(-2_147_480_049));
        // Mining speed delegation agrees with the progress path.
        let ground = destroy_speed_modifiers(0, None, None, true, false);
        assert_eq!(mining_destroy_speed(8.0, &ground), 8.0);
        let air = destroy_speed_modifiers(0, None, None, false, false);
        assert!((mining_destroy_speed(1.0, &air) - 0.2).abs() < 1e-6);
    }

    #[test]
    fn boat_bubble_rules_direct_gameplay() {
        // Armor-stand dimensions: seats is called direct by
        // entities::generic_entity_size; branch coverage lives
        // in horizon_gameplay::seats tests, no wrapper here.
    }

    #[test]
    fn boat_cart_corrupt_inputs_fail_closed() {
        // Rider yaw: a corrupt boat yaw must not write NaN
        // into the stored rider yaw; a corrupt yaw is left
        // as-is (not worsened) with no delta either way.
        for boat_yaw in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let mut yaw = 30.0f32;
            assert_eq!(clamp_boat_rider_yaw(&mut yaw, boat_yaw), 0.0);
            assert_eq!(yaw, 30.0);
        }
        let mut yaw = f32::NAN;
        assert_eq!(clamp_boat_rider_yaw(&mut yaw, 0.0), 0.0);
        assert!(yaw.is_nan());
        // Cart push: non-finite x/z is no push, never
        // Some((NaN, NaN)); a corrupt y alone (unread by
        // the rule) keeps the valid horizontal push.
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(cart_push_from([bad, 64.0, 0.0], [0.0, 64.0, 0.0]), None);
            assert_eq!(cart_push_from([1.0, 64.0, 0.0], [0.0, 64.0, bad]), None);
        }
        assert!(cart_push_from([1.0, f64::NAN, 0.0], [0.0, 64.0, 0.0]).is_some());
        // Seat: a non-finite offset seats at the cart origin.
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(cart_seat([1.0, 2.0, 3.0], bad), [1.0, 2.0, 3.0]);
        }
        // Destroy / detonate: non-finite damage or squared
        // speed alone decides nothing; the flags still do.
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert!(!cart_is_destroyed(false, bad, false));
            assert!(cart_is_destroyed(true, bad, false));
            assert!(cart_is_destroyed(false, bad, true));
        }
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -1.0] {
            assert!(!tnt_cart_ignites_by_collision(true, bad));
        }
    }

    #[test]
    fn mob_generation_boundary_positions_chunks_dimension_direction() {
        // Positions/vectors round-trip; containing block floors.
        assert_eq!(horizon_pos_to_bedrock(bedrock_pos_to_horizon([-3, 64, 7])), [-3, 64, 7]);
        assert_eq!(horizon_vec_to_bedrock(bedrock_vec_to_horizon([1.5, -2.0, 0.25])), [1.5, -2.0, 0.25]);
        assert_eq!(horizon_block_containing([-0.5, 64.9, 3.0]), HorizonBlockPos::new(-1, 64, 3));
        assert_eq!(bedrock_block_centre([0, 64, -1]), [0.5, 64.5, -0.5]);
        // Centre is exact in f64 at the i32 extremes, and the
        // animations narrowing composition (`centre as f32`)
        // rounds the true centre past 2^23 — the one place it
        // differs from the deleted `pos as f32 + 0.5` local
        // form, pinned adapter-side so the lane claim does
        // not rest on the animations test alone.
        assert_eq!(
            bedrock_block_centre([16_777_217, i32::MAX, i32::MIN]),
            [16_777_217.5, 2_147_483_647.5, -2_147_483_647.5]
        );
        assert_eq!(bedrock_block_centre([16_777_217, 64, 0])[0] as f32, 16_777_218.0);
        assert_eq!(bedrock_block_centre([-16_777_217, 64, 0])[0] as f32, -16_777_218.0);
        // Chunk/section keys floor negative blocks (Horizon shift).
        assert_eq!(horizon_chunk_of_block([-1, 64, 16]), HorizonChunkPos::new(-1, 1));
        assert_eq!(horizon_section_of_block([-1, -1, 16]), HorizonSectionPos::new(-1, -1, 1));
        assert_eq!(horizon_chunk_to_bedrock(bedrock_chunk_to_horizon([-2, 3])), [-2, 3]);
        assert_eq!(bedrock_chunk_origin([-2, 3]), [-32, 48]);
        // Dimension ids/names strict both ways.
        for (id, dim, name) in [
            (0, HorizonDimension::Overworld, "overworld"),
            (1, HorizonDimension::Nether, "nether"),
            (2, HorizonDimension::End, "the_end"),
        ] {
            assert_eq!(horizon_dimension(id), Some(dim));
            assert_eq!(bedrock_dimension_id(dim), Some(id));
            assert_eq!(bedrock_dimension_name(dim), Some(name));
            assert_eq!(horizon_dimension_from_name(name), Some(dim));
        }
        assert_eq!(horizon_dimension(3), None);
        assert_eq!(horizon_dimension_from_name("minecraft:the_nether"), Some(HorizonDimension::Nether));
        assert_eq!(horizon_dimension_from_name("minecraft:overworld"), Some(HorizonDimension::Overworld));
        assert_eq!(horizon_dimension_from_name("the_end"), Some(HorizonDimension::End));
        assert_eq!(horizon_dimension_from_name("custom"), None);
        // Foreign namespace is refused, never stripped to its
        // path (the rsplit `short_name` slip): only a bare name
        // or the `minecraft:` prefix resolves.
        assert_eq!(horizon_dimension_from_name("custom:the_nether"), None);
        assert_eq!(horizon_dimension_from_name("custom:overworld"), None);
        assert_eq!(horizon_dimension_from_name("custom:the_end"), None);
        assert_eq!(horizon_dimension_from_name("minecraft:custom:the_nether"), None);
        // Aliases resolve through the same single name table,
        // and a Custom level has neither a Bedrock id nor name.
        assert_eq!(horizon_dimension_from_name("nether"), Some(HorizonDimension::Nether));
        assert_eq!(horizon_dimension_from_name("the_nether"), Some(HorizonDimension::Nether));
        assert_eq!(horizon_dimension_from_name("end"), Some(HorizonDimension::End));
        assert_eq!(horizon_dimension_from_name("minecraft:end"), Some(HorizonDimension::End));
        let custom = HorizonDimension::Custom(
            horizon_core::LevelKey::parse("custom:limbo").unwrap(),
        );
        assert_eq!(bedrock_dimension_id(custom), None);
        assert_eq!(bedrock_dimension_name(custom), None);
        // Face ids, names, normals agree (registry face order).
        for face in 0..=5 {
            let dir = horizon_direction_from_face(face).unwrap();
            assert_eq!(bedrock_face_from_direction(dir), face);
            assert_eq!(horizon_direction_from_name(bedrock_direction_name(dir)), Some(dir));
        }
        assert_eq!(horizon_direction_from_face(6), None);
        assert_eq!(bedrock_pos_offset([0, 64, 0], HorizonDirection::North), [0, 64, -1]);
        assert_eq!(bedrock_pos_offset([0, 64, 0], HorizonDirection::East), [1, 64, 0]);
        assert_eq!(bedrock_pos_offset([0, 64, 0], HorizonDirection::Up), [0, 65, 0]);
    }

    #[test]
    fn mob_generation_boundary_block_state_and_strict_mob() {
        // Registry-proven case (oak double slab) crosses into the
        // horizon_world record shape and back, properties intact.
        let world = bedrock_block_state_to_horizon_world("minecraft:oak_double_slab", &[]).unwrap();
        assert_eq!(world.name, "minecraft:oak_slab");
        assert_eq!(world.properties.get("type").map(String::as_str), Some("double"));
        let back = horizon_world_block_state_to_bedrock(&world).unwrap();
        assert_eq!(back.name, "minecraft:oak_double_slab");
        // Strictness preserved: aux-colour / Bedrock-only refuse.
        assert!(bedrock_block_state_to_horizon_world("minecraft:bed", &[]).is_none());
        assert!(bedrock_block_state_to_horizon_world("minecraft:element_1", &[]).is_none());
        // Strict mob reverse: known species resolve, Java-only do not
        // passthrough-alias a Bedrock species.
        let piglin = bedrock_mob_to_horizon("zombie_pigman").unwrap();
        assert_eq!(horizon_mob_to_bedrock_strict(&piglin).as_deref(), Some("zombie_pigman"));
        assert!(bedrock_mob_is_horizon_known("zombie"));
        assert!(!bedrock_mob_is_horizon_known("player"));
        assert!(!bedrock_mob_is_horizon_known("does_not_exist"));
    }

    #[test]
    fn strict_mob_short_name_reuses_registry_allocation() {
        // Same short name as before, but carried in the
        // registry string's own allocation (capacity still
        // covers the deleted `minecraft:` prefix) instead of
        // a fresh `to_string` allocation.
        let piglin = bedrock_mob_to_horizon("zombie_pigman").unwrap();
        let short = horizon_mob_to_bedrock_strict(&piglin).unwrap();
        assert_eq!(short, "zombie_pigman");
        assert!(short.capacity() > short.len());
        let zombie = bedrock_mob_to_horizon("zombie").unwrap();
        assert_eq!(
            horizon_mob_to_bedrock_strict(&zombie).as_deref(),
            Some("zombie")
        );
    }

    #[test]
    fn mob_renames_pinned_to_registry_both_directions() {
        // Every MOB_RENAMES pair must agree with the registry
        // (the single owner) in both directions, be a real
        // divergence, and appear once per side: the view cannot
        // drift from the owner without failing here.
        for (index, (bedrock, horizon)) in MOB_RENAMES.iter().enumerate() {
            assert_ne!(bedrock, horizon, "{bedrock}");
            assert_eq!(
                bedrock_mob_to_horizon(bedrock).unwrap().path(),
                *horizon,
                "{bedrock}"
            );
            let id = bedrock_mob_to_horizon(bedrock).unwrap();
            assert_eq!(
                horizon_mob_to_bedrock_strict(&id).as_deref(),
                Some(*bedrock),
                "{horizon}"
            );
            assert_eq!(mob_rename(bedrock), Some(*horizon));
            assert_eq!(mob_rename(&format!("minecraft:{bedrock}")), Some(*horizon));
            assert_eq!(mob_unrename(horizon), Some(*bedrock));
            for (other_bedrock, other_horizon) in &MOB_RENAMES[index + 1..] {
                assert_ne!(bedrock, other_bedrock, "duplicate {bedrock}");
                assert_ne!(horizon, other_horizon, "duplicate {horizon}");
            }
        }
        // Identity species, Bedrock-only and foreign namespaces
        // are not renames.
        assert_eq!(mob_rename("zombie"), None);
        assert_eq!(mob_rename("player"), None);
        assert_eq!(mob_rename("custom:zombie_pigman"), None);
        assert_eq!(mob_unrename("zombie"), None);
        assert_eq!(mob_unrename("oak_boat"), None);
        // Full-registry pin: enumerate *every* actor identifier
        // the registry owns and require the divergent set it
        // derives to equal MOB_RENAMES exactly. The per-pair
        // checks above only prove listed pairs agree; this
        // proves completeness — a rename added to the registry
        // (or an actor added/removed) without updating this
        // view fails here instead of drifting silently.
        let registry = crate::registry::registry();
        assert_eq!(registry.entities.len(), 129);
        assert_eq!(MOB_RENAMES.len(), 15);
        let mut divergent: Vec<(&str, String)> = Vec::new();
        let mut bedrock_only = 0usize;
        for entity in &registry.entities {
            let bedrock = entity
                .id
                .strip_prefix("minecraft:")
                .expect("actor ids are minecraft-namespaced");
            match bedrock_mob_to_horizon(bedrock) {
                None => bedrock_only += 1,
                Some(id) if id.path() != bedrock => {
                    divergent.push((bedrock, id.path().to_string()))
                }
                Some(_) => {}
            }
        }
        assert_eq!(bedrock_only, 10, "Bedrock-only actor count");
        divergent.sort();
        let mut pinned: Vec<(&str, String)> = MOB_RENAMES
            .iter()
            .map(|(bedrock, horizon)| (*bedrock, horizon.to_string()))
            .collect();
        pinned.sort();
        assert_eq!(divergent, pinned, "MOB_RENAMES must equal the registry's full divergent set");
    }

    #[test]
    fn normalize_entity_kind_trap_identical_vs_expanded() {
        // Identical form: exactly entities::normalize_entity_kind
        // today — five arms, potion extra kept, foreign
        // namespaces stripped only when mapped, verbatim
        // passthrough (bare names gain the prefix) otherwise.
        for (input, want) in [
            ("experience_orb", "minecraft:xp_orb"),
            ("minecraft:trident", "minecraft:thrown_trident"),
            ("evoker", "minecraft:evocation_illager"),
            ("potion", "minecraft:splash_potion"),
            ("minecraft:experience_bottle", "minecraft:xp_bottle"),
            ("custom:potion", "minecraft:splash_potion"),
            ("zombie", "minecraft:zombie"),
            ("custom:zombie", "custom:zombie"),
            // The eleven pairs a bare mob_unrename swap would
            // newly map must NOT map in the identical form.
            ("zombified_piglin", "minecraft:zombified_piglin"),
            ("villager", "minecraft:villager"),
            ("end_crystal", "minecraft:end_crystal"),
        ] {
            assert_eq!(normalize_bedrock_entity_kind(input), want, "{input}");
        }
        // Expanded form: same contract plus all fifteen renames;
        // the difference is exactly those eleven, pinned here so
        // adopting it is a deliberate, reviewed behaviour change.
        for (input, want) in [
            ("potion", "minecraft:splash_potion"),
            ("experience_orb", "minecraft:xp_orb"),
            ("zombified_piglin", "minecraft:zombie_pigman"),
            ("evoker_fangs", "minecraft:evocation_fang"),
            ("firework_rocket", "minecraft:fireworks_rocket"),
            ("eye_of_ender", "minecraft:eye_of_ender_signal"),
            ("fishing_bobber", "minecraft:fishing_hook"),
            ("end_crystal", "minecraft:ender_crystal"),
            ("tropical_fish", "minecraft:tropicalfish"),
            ("villager", "minecraft:villager_v2"),
            ("zombie_villager", "minecraft:zombie_villager_v2"),
            ("wind_charge", "minecraft:wind_charge_projectile"),
            ("breeze_wind_charge", "minecraft:breeze_wind_charge_projectile"),
            ("zombie", "minecraft:zombie"),
            ("custom:zombie", "custom:zombie"),
        ] {
            assert_eq!(
                normalize_bedrock_entity_kind_expanded(input),
                want,
                "{input}"
            );
        }
    }

    #[test]
    fn normalize_entity_kind_edge_spellings_unchanged() {
        // Regression pin for the one-scan/one-allocation
        // `normalize_entity_kind` core: the edge spellings
        // the old `contains` + `rsplit` form answered must
        // keep answering byte-identically in both forms —
        // empty and colon-only inputs, a trailing colon
        // (empty short name), extra colons (short name is
        // after the *last* one, mapped or verbatim), and a
        // foreign namespace on an expanded-only rename
        // (mapped expanded, verbatim identical-form).
        for (input, identical, expanded) in [
            ("", "minecraft:", "minecraft:"),
            (":", ":", ":"),
            ("potion:", "potion:", "potion:"),
            ("minecraft:", "minecraft:", "minecraft:"),
            (":potion", "minecraft:splash_potion", "minecraft:splash_potion"),
            ("a:b:potion", "minecraft:splash_potion", "minecraft:splash_potion"),
            ("a:b:zombie", "a:b:zombie", "a:b:zombie"),
            ("custom:villager", "custom:villager", "minecraft:villager_v2"),
        ] {
            assert_eq!(normalize_bedrock_entity_kind(input), identical, "{input}");
            assert_eq!(
                normalize_bedrock_entity_kind_expanded(input),
                expanded,
                "{input}"
            );
        }
    }

    #[test]
    fn wave2_animation_and_structure_names_round_trip() {
        for animation in [
            HorizonUseAnimation::None,
            HorizonUseAnimation::Eat,
            HorizonUseAnimation::Drink,
            HorizonUseAnimation::Block,
            HorizonUseAnimation::Bow,
            HorizonUseAnimation::Trident,
            HorizonUseAnimation::Crossbow,
            HorizonUseAnimation::Spyglass,
            HorizonUseAnimation::TootHorn,
            HorizonUseAnimation::Brush,
            HorizonUseAnimation::Bundle,
            HorizonUseAnimation::Spear,
        ] {
            assert_eq!(
                horizon_use_animation_from_name(horizon_use_animation_name(animation)),
                Some(animation)
            );
        }
        assert_eq!(horizon_use_animation_from_name("bogus"), None);
        // Animations-lane fold compositions: the local inverse
        // tables reach these only via their `_` arm, so the
        // composed adapter forms must land on the same values.
        assert_eq!(
            horizon_use_animation_from_name("none"),
            Some(HorizonUseAnimation::None)
        );
        assert_eq!(horizon_use_animation_from_name(""), None);
        for pose in [
            HorizonArmPose::Empty,
            HorizonArmPose::Item,
            HorizonArmPose::Block,
            HorizonArmPose::Bow,
            HorizonArmPose::CrossbowHold,
            HorizonArmPose::CrossbowCharge,
            HorizonArmPose::ThrowTrident,
            HorizonArmPose::TootHorn,
            HorizonArmPose::Spyglass,
            HorizonArmPose::Spear,
            HorizonArmPose::Brush,
        ] {
            assert_eq!(
                horizon_arm_pose_from_name(horizon_arm_pose_name(pose).unwrap()),
                Some(pose)
            );
        }
        assert_eq!(horizon_arm_pose_name(HorizonArmPose::Bow), Some("bow_and_arrow"));
        assert_eq!(horizon_arm_pose_from_name("bogus"), None);
        assert_eq!(
            horizon_arm_pose_from_name("empty"),
            Some(HorizonArmPose::Empty)
        );
        assert_eq!(horizon_arm_pose_from_name("custom"), None);
        assert_eq!(horizon_arm_pose_from_name(""), None);
        // Rotation wraps like both lanes' local copies; mirror and
        // projection round-trip, LeftRight refuses the flip-x form.
        assert_eq!(horizon_rotation(5), HorizonRotation::Clockwise90);
        assert_eq!(horizon_rotation(-1), HorizonRotation::Counterclockwise90);
        for turns in 0..=3 {
            assert_eq!(bedrock_rotation_quarter_turns(horizon_rotation(turns)), turns);
        }
        assert_eq!(
            horizon_direction_rotated(HorizonDirection::North, 1),
            HorizonDirection::East
        );
        assert_eq!(
            horizon_direction_rotated(HorizonDirection::Up, 1),
            HorizonDirection::Up
        );
        assert_eq!(bedrock_mirror_flip_x(horizon_mirror_flip_x(true)), Some(true));
        assert_eq!(bedrock_mirror_flip_x(HorizonMirror::LeftRight), None);
        for projection in [HorizonProjection::Rigid, HorizonProjection::TerrainMatching] {
            assert_eq!(
                horizon_projection_from_name(horizon_projection_name(projection)),
                Some(projection)
            );
        }
        assert_eq!(horizon_projection_from_name("bogus"), None);
        // Template transform: identity at rot 0; a 7x8 footprint
        // swaps to 8x7 at rot 1 (the igloo case from structures).
        assert_eq!(bedrock_template_local_pos(2, 3, 7, 8, 0, false), (2, 3));
        assert_eq!(bedrock_rotated_template_size(7, 5, 8, 0), (7, 5, 8));
        assert_eq!(bedrock_rotated_template_size(7, 5, 8, 1), (8, 5, 7));
        assert_eq!(bedrock_rotated_template_size(7, 5, 8, 2), (7, 5, 8));
        assert_eq!(bedrock_rotated_template_size(7, 5, 8, 3), (8, 5, 7));
        // An empty axis is no footprint, never the 2x2 the
        // raw corners (0 and -1) boxed: dimensions clamp at
        // 0 and rotate by Horizon's size-swap rule, so an
        // empty template stays empty at every rotation and
        // a corrupt negative/`i32::MIN` size cannot invent
        // extent or panic on `size - 1`.
        for rot in 0..4 {
            assert_eq!(bedrock_rotated_template_size(0, 0, 0, rot), (0, 0, 0));
        }
        assert_eq!(bedrock_rotated_template_size(0, 5, 8, 0), (0, 5, 8));
        assert_eq!(bedrock_rotated_template_size(0, 5, 8, 1), (8, 5, 0));
        assert_eq!(bedrock_rotated_template_size(-2, 5, 8, 1), (8, 5, 0));
        assert_eq!(
            bedrock_rotated_template_size(i32::MIN, -1, -3, 1),
            (0, 0, 0)
        );
        assert_eq!(
            bedrock_rotated_template_size(i32::MAX, 1, 1, 1),
            (1, 1, i32::MAX)
        );
        // The size-swap form is the four-corner bbox it
        // replaced, for every input: recompute the old
        // definition here over `bedrock_template_local_pos`
        // (positive footprints) and the clamped swap
        // (empty/negative/extreme sizes, wrapped rotations),
        // so simplifying the production body to the swap
        // can never drift from the corner extent.
        for size_x in -2..=9 {
            for size_z in -2..=9 {
                for rot in -5..=8 {
                    let got =
                        bedrock_rotated_template_size(size_x, 5, size_z, rot);
                    let (cx, cz) = (size_x.max(0), size_z.max(0));
                    let want = if rot.rem_euclid(2) == 1 {
                        (cz, 5, cx)
                    } else {
                        (cx, 5, cz)
                    };
                    assert_eq!(got, want, "{size_x}x{size_z} rot {rot}");
                    if size_x > 0 && size_z > 0 {
                        let corners = [
                            (0, 0),
                            (size_x - 1, 0),
                            (0, size_z - 1),
                            (size_x - 1, size_z - 1),
                        ];
                        let (mut min_x, mut min_z) = (i32::MAX, i32::MAX);
                        let (mut max_x, mut max_z) = (i32::MIN, i32::MIN);
                        for (x, z) in corners {
                            let (lx, lz) = bedrock_template_local_pos(
                                x, z, size_x, size_z, rot, false,
                            );
                            min_x = min_x.min(lx);
                            min_z = min_z.min(lz);
                            max_x = max_x.max(lx);
                            max_z = max_z.max(lz);
                        }
                        assert_eq!(
                            got,
                            (max_x - min_x + 1, 5, max_z - min_z + 1),
                            "corner bbox {size_x}x{size_z} rot {rot}"
                        );
                    }
                }
            }
        }
        for (size_x, size_z) in [
            (i32::MAX, 1),
            (1, i32::MAX),
            (i32::MAX, i32::MAX),
            (i32::MIN, 8),
            (7, i32::MIN),
        ] {
            for rot in [i32::MIN, -1, 0, 1, 2, 3, i32::MAX] {
                let (cx, cz) = (size_x.max(0), size_z.max(0));
                let want = if rot.rem_euclid(2) == 1 {
                    (cz, 5, cx)
                } else {
                    (cx, 5, cz)
                };
                assert_eq!(
                    bedrock_rotated_template_size(size_x, 5, size_z, rot),
                    want,
                    "extreme {size_x}x{size_z} rot {rot}"
                );
            }
        }
        // Step-5/6 composed forms, pinned so the jigsaw and
        // structures swaps are behaviour-identical by
        // construction: rotation wraps at the i32 extremes
        // exactly like both lanes' `rem_euclid(4)` copies,
        // every cardinal cycles N->E->S->W per quarter turn
        // (verticals pass through, `Dir::rotated`'s contract),
        // and projection names are strict (case/bogus refuse,
        // no fold hides in the adapter).
        assert_eq!(horizon_rotation(i32::MIN), HorizonRotation::None);
        assert_eq!(
            horizon_rotation(i32::MAX),
            HorizonRotation::Counterclockwise90
        );
        for (dir, cycle) in [
            (
                HorizonDirection::North,
                [
                    HorizonDirection::North,
                    HorizonDirection::East,
                    HorizonDirection::South,
                    HorizonDirection::West,
                ],
            ),
            (
                HorizonDirection::East,
                [
                    HorizonDirection::East,
                    HorizonDirection::South,
                    HorizonDirection::West,
                    HorizonDirection::North,
                ],
            ),
            (
                HorizonDirection::South,
                [
                    HorizonDirection::South,
                    HorizonDirection::West,
                    HorizonDirection::North,
                    HorizonDirection::East,
                ],
            ),
            (
                HorizonDirection::West,
                [
                    HorizonDirection::West,
                    HorizonDirection::North,
                    HorizonDirection::East,
                    HorizonDirection::South,
                ],
            ),
        ] {
            for turns in -5..=8 {
                assert_eq!(
                    horizon_direction_rotated(dir, turns),
                    cycle[turns.rem_euclid(4) as usize],
                    "{dir:?} rot {turns}"
                );
            }
        }
        for turns in -5..=8 {
            assert_eq!(
                horizon_direction_rotated(HorizonDirection::Down, turns),
                HorizonDirection::Down
            );
        }
        assert_eq!(
            horizon_projection_name(HorizonProjection::Rigid),
            "rigid"
        );
        assert_eq!(
            horizon_projection_name(HorizonProjection::TerrainMatching),
            "terrain_matching"
        );
        assert_eq!(horizon_projection_from_name("Rigid"), None);
        assert_eq!(horizon_projection_from_name(""), None);
        // Full 7x8 corner+interior table, every rot x mirror:
        // the exact values `structures::template_local_pos`
        // produces today (independently recomputed from
        // Horizon's transform + zero pair), all inside the
        // rotated footprint. Arg order x,z,sx,sz,rot,mirror
        // is part of the pin — a transposed swap fails here.
        let points = [(0, 0), (6, 0), (0, 7), (6, 7), (2, 3)];
        let table: [[(i32, i32); 5]; 8] = [
            [(0, 0), (6, 0), (0, 7), (6, 7), (2, 3)], // rot 0
            [(6, 0), (0, 0), (6, 7), (0, 7), (4, 3)], // rot 0, mirror
            [(7, 0), (7, 6), (0, 0), (0, 6), (4, 2)], // rot 1
            [(7, 6), (7, 0), (0, 6), (0, 0), (4, 4)], // rot 1, mirror
            [(6, 7), (0, 7), (6, 0), (0, 0), (4, 4)], // rot 2
            [(0, 7), (6, 7), (0, 0), (6, 0), (2, 4)], // rot 2, mirror
            [(0, 6), (0, 0), (7, 6), (7, 0), (3, 4)], // rot 3
            [(0, 0), (0, 6), (7, 0), (7, 6), (3, 2)], // rot 3, mirror
        ];
        for rot in 0..4 {
            for mirror in [false, true] {
                let row = &table[rot as usize * 2 + mirror as usize];
                for (i, (x, z)) in points.iter().enumerate() {
                    assert_eq!(
                        bedrock_template_local_pos(*x, *z, 7, 8, rot, mirror),
                        row[i],
                        "rot {rot} mirror {mirror} point ({x},{z})"
                    );
                }
            }
        }
        // The one deliberate tightening (see the fn doc):
        // `i32::MIN` clamps instead of panicking/wrapping in
        // Horizon's negation, and the zero add saturates.
        // Unreachable from template-local call sites.
        assert_eq!(
            bedrock_template_local_pos(i32::MIN, 0, 7, 8, 2, false),
            (i32::MAX, 7)
        );
        assert_eq!(
            bedrock_template_local_pos(0, i32::MIN, 7, 8, 2, false),
            (6, i32::MAX)
        );
        // Corrupt negative footprint sizes read as the empty
        // footprint, never Horizon's `size - 1` overflow at
        // `i32::MIN` (debug panic / release wrap), at every
        // rotation and mirror.
        for rot in 0..4 {
            for mirror in [false, true] {
                let empty = bedrock_template_local_pos(2, 3, 0, 0, rot, mirror);
                assert_eq!(
                    bedrock_template_local_pos(2, 3, i32::MIN, -1, rot, mirror),
                    empty,
                    "rot {rot} mirror {mirror}"
                );
            }
        }
        // Step-5 `rotated_offset` composition: the jigsaw
        // lane's own pinned values for connector offset
        // (4, 1, -2) at every rotation (incl. the wrap),
        // reproduced by the dedicated offset helper — no
        // zero-position term, y untouched. A swap onto
        // `bedrock_template_local_pos` instead would fail
        // these; that is the trap this helper exists for.
        for (turns, want) in [
            (0, [4, 1, -2]),
            (1, [2, 1, 4]),
            (2, [-4, 1, 2]),
            (3, [-2, 1, -4]),
            (-1, [-2, 1, -4]),
            (5, [2, 1, 4]),
        ] {
            assert_eq!(
                bedrock_template_offset([4, 1, -2], turns),
                want,
                "offset rot {turns}"
            );
        }
        // The lane's `i32::MIN` clamp, kept: x/z clamp to
        // `-i32::MAX` before Horizon's negation (exact
        // `i32::MAX` out, never a debug panic / release
        // wrap), y passes through even at `i32::MIN`.
        assert_eq!(
            bedrock_template_offset([i32::MIN, i32::MIN, i32::MIN], 2),
            [i32::MAX, i32::MIN, i32::MAX]
        );
        assert_eq!(
            bedrock_template_offset([i32::MIN, i32::MIN, i32::MIN], 1),
            [i32::MAX, i32::MIN, -i32::MAX]
        );
        assert_eq!(
            bedrock_template_offset([i32::MIN, 7, 0], 0),
            [-i32::MAX, 7, 0]
        );
        // Quarter-turn extremes ride the same
        // `horizon_rotation` import the jigsaw lane already
        // calls (`rem_euclid(4)`): `i32::MIN` turns is rot 0,
        // `i32::MAX` is rot 3, clamped offset included.
        assert_eq!(
            bedrock_template_offset([4, 1, -2], i32::MIN),
            [4, 1, -2]
        );
        assert_eq!(
            bedrock_template_offset([4, 1, -2], i32::MAX),
            [-2, 1, -4]
        );
        assert_eq!(
            bedrock_template_offset([i32::MIN, 7, i32::MIN], i32::MAX),
            [-i32::MAX, 7, i32::MAX]
        );
        // Step-5 `Dir::name`/`from_name` composition: the
        // exact six strings the jigsaw lane's local table
        // carries, strict inverse (no fold either way).
        for (dir, name) in [
            (HorizonDirection::East, "east"),
            (HorizonDirection::South, "south"),
            (HorizonDirection::West, "west"),
            (HorizonDirection::North, "north"),
            (HorizonDirection::Up, "up"),
            (HorizonDirection::Down, "down"),
        ] {
            assert_eq!(bedrock_direction_name(dir), name);
            assert_eq!(horizon_direction_from_name(name), Some(dir));
        }
        assert_eq!(horizon_direction_from_name("East"), None);
        assert_eq!(horizon_direction_from_name(""), None);
        // Namespaced spellings refuse too, exactly as
        // `Dir::from_name`'s local scan refuses them (the
        // six bare names are the whole table either way).
        assert_eq!(horizon_direction_from_name("minecraft:east"), None);
        assert_eq!(horizon_direction_from_name(" east"), None);
        // Next-step structures `rotate_props` `xform`
        // composition, pinned whole so that lane swap is
        // behaviour-identical by construction: the lane
        // keeps its `CARDINALS` guard (non-cardinal values
        // pass through untouched — the strict helper alone
        // refuses them, pinned just above) and its
        // east<->west mirror flip, then the adapter pair
        // does name -> rotate -> name. Table is every
        // cardinal x mirror x quarter turn, independently
        // tabulated (mirror first, then N->E->S->W per
        // turn); a transposed mirror/rotate order or a
        // dropped flip fails here.
        let xform = |value: &str, rot: i32, mirror: bool| {
            if !["north", "east", "south", "west"].contains(&value) {
                return value.to_string();
            }
            let mirrored = if mirror {
                match value {
                    "east" => "west",
                    "west" => "east",
                    other => other,
                }
            } else {
                value
            };
            bedrock_direction_name(horizon_direction_rotated(
                horizon_direction_from_name(mirrored).unwrap(),
                rot,
            ))
            .to_string()
        };
        for (value, plain, mirrored) in [
            ("east", ["east", "south", "west", "north"],
                     ["west", "north", "east", "south"]),
            ("south", ["south", "west", "north", "east"],
                      ["south", "west", "north", "east"]),
            ("west", ["west", "north", "east", "south"],
                     ["east", "south", "west", "north"]),
            ("north", ["north", "east", "south", "west"],
                      ["north", "east", "south", "west"]),
        ] {
            for rot in 0..4 {
                assert_eq!(xform(value, rot, false),
                           plain[rot as usize],
                           "xform {value} rot {rot}");
                assert_eq!(xform(value, rot, true),
                           mirrored[rot as usize],
                           "xform {value} rot {rot} mirror");
            }
            // Wrap and extremes ride `horizon_rotation`'s
            // `rem_euclid(4)`, as the lane's local match did.
            assert_eq!(xform(value, -1, false), plain[3]);
            assert_eq!(xform(value, 4, false), plain[0]);
            assert_eq!(xform(value, 5, true), mirrored[1]);
            assert_eq!(xform(value, i32::MIN, false), plain[0]);
            assert_eq!(xform(value, i32::MAX, false), plain[3]);
        }
        // The guard is load-bearing: non-cardinal values
        // (verticals, bogus, case-mismatched) pass through
        // the composed form untouched, never refused or
        // folded — dropping the guard in the lane swap
        // would change exactly these.
        for value in ["up", "down", "sideways", "East", ""] {
            assert_eq!(xform(value, 1, true), value,
                       "xform passthrough {value:?}");
        }
    }

    #[test]
    fn wave2_facing_dimension_and_climate_helpers() {
        // Facing ids round-trip; out-of-range keeps redstone's
        // east fallback here and stays strict in the face helper.
        for face in 0..=5i64 {
            assert_eq!(bedrock_facing_id(bedrock_facing_direction(face)), face);
        }
        assert_eq!(bedrock_facing_direction(99), HorizonDirection::East);
        assert_eq!(bedrock_facing_direction(-1), HorizonDirection::East);
        assert_eq!(horizon_direction_from_face(99), None);
        // Redstone step-4 composed forms, pinned so the lane swap
        // is behaviour-identical by construction, not by eyeball:
        // beyond-i32 ids fold east exactly like the local
        // `v as usize` + range filter, `normalize_facing_int` is
        // the id-of-direction composition, and the cardinal-name
        // fold (`direction_from_cardinal`) is the strict name
        // helper plus an east fold kept in the lane wrapper.
        assert_eq!(bedrock_facing_direction(i64::MAX), HorizonDirection::East);
        assert_eq!(bedrock_facing_direction(i64::MIN), HorizonDirection::East);
        assert_eq!(bedrock_facing_direction(6), HorizonDirection::East);
        for (face, want) in [(0, 0), (5, 5), (6, 5), (-1, 5), (99, 5)] {
            assert_eq!(
                bedrock_facing_id(bedrock_facing_direction(face)),
                want,
                "normalize {face}"
            );
        }
        for (name, want) in [
            (Some("down"), HorizonDirection::Down),
            (Some("up"), HorizonDirection::Up),
            (Some("north"), HorizonDirection::North),
            (Some("south"), HorizonDirection::South),
            (Some("west"), HorizonDirection::West),
            (Some("east"), HorizonDirection::East),
            (Some("East"), HorizonDirection::East),
            (Some("bogus"), HorizonDirection::East),
            (Some(""), HorizonDirection::East),
            (None, HorizonDirection::East),
        ] {
            assert_eq!(
                name.and_then(horizon_direction_from_name)
                    .unwrap_or(HorizonDirection::East),
                want,
                "cardinal {name:?}"
            );
        }
        // The strict helper itself never folds: only the lane
        // wrapper above may turn an unknown name into east.
        assert_eq!(horizon_direction_from_name("bogus"), None);
        assert_eq!(horizon_direction_from_name("East"), None);
        // AABB corners order themselves (Horizon constructor).
        let aabb = bedrock_aabb([2.0, 64.0, 0.0], [0.0, 66.0, 1.0]);
        assert_eq!(
            horizon_aabb_bounds(aabb),
            ([0.0, 64.0, 0.0], [2.0, 66.0, 1.0])
        );
        // Dimension text: ids, short names, level keys, folding;
        // custom levels and junk refuse.
        assert_eq!(parse_bedrock_dimension(" 1 "), Some(1));
        assert_eq!(parse_bedrock_dimension("Nether"), Some(1));
        assert_eq!(parse_bedrock_dimension("the_end"), Some(2));
        assert_eq!(parse_bedrock_dimension("minecraft:the_nether"), Some(1));
        assert_eq!(parse_bedrock_dimension("minecraft:overworld"), Some(0));
        assert_eq!(parse_bedrock_dimension("custom:limbo"), None);
        assert_eq!(parse_bedrock_dimension("bogus"), None);
        // Allocation-free fast path pins: canonical ids and
        // lower-case names parse exactly as before, while
        // non-canonical / out-of-range numeric spellings and
        // upper-case or padded forms keep their old verdicts
        // (upper-case still folds, padding still trims).
        assert_eq!(parse_bedrock_dimension("0"), Some(0));
        assert_eq!(parse_bedrock_dimension("2"), Some(2));
        assert_eq!(parse_bedrock_dimension("  THE_END\t"), Some(2));
        assert_eq!(parse_bedrock_dimension("MINECRAFT:THE_NETHER"), Some(1));
        for rejected in ["3", "-1", "01", "+1", "-0", "", "  ", "1.0"] {
            assert_eq!(parse_bedrock_dimension(rejected), None, "{rejected:?}");
        }
        assert_eq!(bedrock_dimension_name_or_overworld(1), "nether");
        assert_eq!(bedrock_dimension_name_or_overworld(2), "the_end");
        assert_eq!(bedrock_dimension_name_or_overworld(99), "overworld");
        // Server-lane spelling trap: "end", never "the_end",
        // same overworld fold — not interchangeable above.
        assert_eq!(bedrock_dimension_name_end_or_overworld(0), "overworld");
        assert_eq!(bedrock_dimension_name_end_or_overworld(1), "nether");
        assert_eq!(bedrock_dimension_name_end_or_overworld(2), "end");
        assert_eq!(bedrock_dimension_name_end_or_overworld(99), "overworld");
        // Climate: spans quantize (x10000 truncating), inverted
        // spans keep endpoint order, target lanes land in order,
        // and an in-box target has fitness = offset^2 only.
        let point = horizon_climate_point(
            [
                (-1.0, 1.0),
                (0.5, -0.5),
                (-1.0, 1.0),
                (-1.0, 1.0),
                (-1.0, 1.0),
                (-1.0, 1.0),
            ],
            0.0,
        );
        assert_eq!(point.coordinates[0].min, -10_000);
        assert_eq!(point.coordinates[0].max, 10_000);
        assert_eq!(point.coordinates[1].min, 5_000);
        assert_eq!(point.coordinates[1].max, -5_000);
        let target = horizon_climate_target([0, 0, 0, 0, 0, 0]);
        assert_eq!(target.parameters(), [0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(bedrock_quart_from_block(-1), -1);
        assert_eq!(bedrock_quart_from_block(7), 1);
        assert_eq!(bedrock_block_from_quart(-1), -4);
    }

    #[test]
    fn horizon_item_catalog_lends_owner_catalog() {
        // The lend is the owner's catalog itself (same
        // allocation), not an adapter-built copy or an
        // `Items::empty()` fake: pointer-identical to
        // `crate::inventory::items::item_catalog()`, stable
        // across calls, and populated (Route B covers the
        // Bedrock item table, >1500 entries).
        let catalog = horizon_item_catalog();
        assert!(std::ptr::eq(
            catalog,
            crate::inventory::items::item_catalog()
        ));
        assert!(std::ptr::eq(catalog, horizon_item_catalog()));
        assert!(catalog.items.len() > 1500, "{}", catalog.items.len());
        assert!(catalog.get("minecraft:apple").is_some());
        assert!(catalog.get("minecraft:does_not_exist").is_none());
        // Clone isolation: a consumer's tagged/mutated clone
        // must never reach back into the shared lend.
        // `items` is an `Arc<HashMap<..>>`, so the clone shares
        // the map with the lend: `Arc::get_mut` would return
        // `None` here (silently skipping the mutation), while
        // `Arc::make_mut` copy-on-writes — it clones the map
        // first, so clearing the clone's copy loses nothing
        // from the shared catalog asserted intact below.
        let mut clone = catalog.clone();
        std::sync::Arc::make_mut(&mut clone.items).clear();
        assert!(clone.items.is_empty());
        assert!(!std::sync::Arc::ptr_eq(&clone.items, &catalog.items));
        let again = horizon_item_catalog();
        assert!(std::ptr::eq(again, catalog));
        assert!(again.items.len() > 1500, "{}", again.items.len());
        assert!(again.get("minecraft:apple").is_some());
    }

    #[test]
    fn guardian_shulker_metadata_dirty_edge_keys() {
        // Key order is owner 5 / target 6 / lead 37, read
        // from packets (their owner), never rotated.
        assert_eq!(crate::packets::META_KEY_OWNER_EID, 5);
        assert_eq!(crate::packets::META_KEY_TARGET_EID, 6);
        assert_eq!(crate::packets::META_KEY_LEAD_HOLDER_EID, 37);
        for kind in [
            "guardian",
            "minecraft:guardian",
            "elder_guardian",
            "minecraft:elder_guardian",
            "shulker",
            "minecraft:shulker",
        ] {
            // Steady state is not dirty, and None == Some(-1)
            // (both wire "none") on every slot.
            assert_eq!(
                bedrock_guardian_shulker_metadata_dirty_keys(
                    kind,
                    [Some(7), Some(42), Some(99)],
                    [Some(7), Some(42), Some(99)],
                ),
                [None; 3],
                "{kind} steady state"
            );
            assert_eq!(
                bedrock_guardian_shulker_metadata_dirty_keys(
                    kind,
                    [None, Some(-1), None],
                    [Some(-1), None, Some(-1)],
                ),
                [None; 3],
                "{kind} none normalization"
            );
            // Acquire marks only the acquired slot's key.
            assert_eq!(
                bedrock_guardian_shulker_metadata_dirty_keys(
                    kind,
                    [None, None, None],
                    [Some(7), None, None],
                ),
                [Some(5), None, None],
                "{kind} owner acquire"
            );
            assert_eq!(
                bedrock_guardian_shulker_metadata_dirty_keys(
                    kind,
                    [None, None, None],
                    [None, Some(42), None],
                ),
                [None, Some(6), None],
                "{kind} target acquire"
            );
            assert_eq!(
                bedrock_guardian_shulker_metadata_dirty_keys(
                    kind,
                    [None, None, None],
                    [None, None, Some(99)],
                ),
                [None, None, Some(37)],
                "{kind} lead acquire"
            );
            // Clear and swap are edges too; simultaneous
            // changes mark each changed key, in order.
            assert_eq!(
                bedrock_guardian_shulker_metadata_dirty_keys(
                    kind,
                    [Some(7), Some(42), Some(99)],
                    [None, Some(43), Some(99)],
                ),
                [Some(5), Some(6), None],
                "{kind} owner clear + target swap"
            );
            assert_eq!(
                bedrock_guardian_shulker_metadata_dirty_keys(
                    kind,
                    [Some(7), Some(42), Some(99)],
                    [Some(8), None, None],
                ),
                [Some(5), Some(6), Some(37)],
                "{kind} all three change"
            );
        }
        // Out of scope: other kinds (and foreign/upper-case
        // spellings) never report through this helper, so it
        // cannot suppress their owner/lead sync.
        for kind in ["wolf", "minecraft:wolf", "custom:guardian", "Guardian", ""] {
            assert_eq!(
                bedrock_guardian_shulker_metadata_dirty_keys(
                    kind,
                    [None, None, None],
                    [Some(7), Some(42), Some(99)],
                ),
                [None; 3],
                "{kind} out of scope"
            );
        }
    }
}
