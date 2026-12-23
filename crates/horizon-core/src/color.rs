//! Shared vanilla colour calculations.
//!
//! Live production chain: sign dyeing. `src/server.rs`
//! (`try_item_on_block` `SignEdit` arm) stamps a dye item's colour
//! into the sign block entity's persisted `color` field as
//! dye-id + 1 (0 stays the undyed default every pre-existing save
//! already carries, so no migration), and `src/packets.rs`
//! (`block_entity_nbt_bytes` Sign arm) writes the wire
//! `SignTextColor` from `sign_text_argb` below instead of the old
//! hard-coded black, and glow ink sac / ink sac toggle the
//! glow bit packed into that same persisted byte
//! (`sign_stored_with_glow`), which `src/packets.rs` writes as
//! the wire `IgnoreLighting` byte from `sign_text_glows`
//! instead of the old hard-coded 0, and honeycomb waxes the
//! sign (`sign_stored_with_wax`, same byte, bit above glow):
//! `src/packets.rs` writes the wire `IsWaxed` byte from
//! `sign_is_waxed` instead of the old hard-coded 0, and a waxed
//! sign refuses dye/glow writers here (vanilla `SignBlockEntity`
//! waxed lock), so no dye or ink sac is spent on it, and a sign
//! with no text on either side refuses dye/glow too
//! (`sign_applicator_can_apply`, vanilla
//! `SignApplicator.canApplyToSign`: the clicked side must have
//! text; honeycomb waxing has no such gate and still waxes a
//! blank sign); black dye
//! on an undyed sign is likewise a no-op (the default
//! `SignText` colour is already black), so no black dye is
//! spent recolouring it black. The duplicated dye-RGB
//! table that lived in
//! `src/containers.rs` (`stained_glass_color`) is deleted and
//! delegates to `dye_diffuse_rgb_by_name` (beacon beams average
//! the glass dye's texture-diffuse colour, not its text colour;
//! the two Horizon tables below are distinct and must not be
//! conflated — sign text reads the text-colour table,
//! stained glass reads `DYE_DIFFUSE_COLORS`), but that
//! delegate is not
//! output-live: `stained_glass_color`/`beacon_beam_color` have
//! no production caller today (Bedrock clients colour the beam
//! from the glass themselves; the server sends no beam colour),
//! so the diffuse table's only `src/` reach is containers
//! tests. Limits, stated plainly:
//! one stored colour/glow dyes and glows both sign sides
//! (vanilla colours/glows the clicked side only; per-side
//! colour/glow state is still owed; wax is whole-sign in
//! vanilla too, so it is not per-side).
//!
//! Visibility audit (grep `src/` + `crates/`, this file
//! excluded): the sign surfaces above are the only `src/`
//! production-output chain. Every other surface below is
//! vendored-only and now compile-enforced demoted:
//! absent in production (no `horizon-core`-internal caller
//! either, so a `pub(crate)` production copy would be dead
//! surface compiled into the server) and `pub` only under
//! `test`/`test-support` for the gated vendored callers'
//! tests (each caller is `#[cfg(test)]` — an arm with a
//! production fallthrough, or the whole helper where no
//! production behaviour is owed — and each caller crate
//! wires `horizon-core/test-support` in dev-dependencies):
//! `DYE_TEXT_COLORS` — `horizon-world` datafix dye-name
//! lookups (`fixes_a::dye_color`, `fixes_legacy`
//! shulker-box names); `dye_diffuse_rgb_by_name` —
//! `src/containers.rs` `stained_glass_color` (above: only
//! containers tests reach it); `mix_dye_colors` —
//! `src/block_tick.rs` `CauldronState::add_dye` (only
//! block_tick tests call `add_dye` today; cauldron dyed
//! water still has no persisted sidecar or item stamp, so
//! not output-live, and leather dyeing has no verified
//! Bedrock colour NBT key in this tree — wiring either into
//! a live `src/` path today would be a fake caller);
//! `hsv_to_argb` — `horizon-items` `properties::damage_bar`,
//! itself `#[cfg(test)] pub(crate)` and called only by that
//! module's tests (the former `src/items.rs` durability-bar wrapper
//! is deleted; Bedrock clients draw the bar from wire
//! damage values); `rgb_color_from_tag` — `horizon-items`
//! dyed-colour / custom-model-data decoding and
//! `horizon-command` dyed-colour parsing. Those vendored
//! chains do not reach a production `src/` output today:
//! the Java item-component parser is not driven with a
//! colour component by any Bedrock dispatcher (the live
//! `/give` + `/replaceitem` path,
//! `bedrock_item_components_nbt`, accepts only
//! item_lock/keep_on_death/can_place_on/can_destroy),
//! biome and weather colours have no `src/` consumer, and
//! item-model tints are client rendering. The one exception
//! is `as_8bit_channel` below: it is ungated `pub` in
//! production (a pure `f32 -> i32` conversion with no
//! dependencies, so nothing test-only leaks with it), because
//! `horizon-world`'s production biome-effects `decode_color`
//! `[r, g, b]` arm must call it without the `test-support`
//! feature — gating it made that arm refuse in production
//! while passing in tests. Ungating here is only half of
//! that fix: `decode_color`'s own `#[cfg(test)]` /
//! `#[cfg(not(test))]` refusal arms live in
//! `horizon-world/src/worldgen/biome.rs` (outside this
//! file's scope) and still have to be removed by that
//! file's owner/integrator before the array arm actually
//! decodes in production; no Cargo/feature change is
//! needed, since `horizon-world` already depends on
//! `horizon-core` unconditionally. Duplicate
//! remainder outside this file (not deleted here, sole-file
//! scope): `horizon-items` `firework::BEDROCK_DYE_RGB`
//! restates the diffuse values in reversed Bedrock legacy
//! dye-id order for firework-star `customColor`, with white
//! `0xF0F0F0` (the creative-catalog value) instead of the
//! diffuse `0xF9FFFE`; the diffuse table below is therefore
//! single-owner for the sign/containers/beacon chain only,
//! not for that catalog carrier table, and the two whites
//! must not be conflated (pinned by test below).

/// Horizon's `DyeColor` text colours (`getTextColor`, copied from
/// horizon-client-render `signs.rs` `DYE_TEXT`), by dye id
/// (white 0 .. black 15, the order `src/items.rs`
/// `dye_color_index` resolves dye items to). Single owner for
/// sign text: black dye is pure black `0x000000`, the same value
/// an undyed sign carries. This is neither the texture-diffuse
/// table below (white `0xF9FFFE` there, `0xFFFFFF` here) nor
/// `getFireworkColor` (`horizon-items` `DYE_FIREWORK_COLORS`,
/// white `0xF0F0F0`).
const DYE_TEXT_COLORS_TABLE: [(&str, u32); 16] = [
    ("white", 0xFFFFFF),
    ("orange", 0xFF681F),
    ("magenta", 0xFF00FF),
    ("light_blue", 0x9AC0CD),
    ("yellow", 0xFFFF00),
    ("lime", 0xBFFF00),
    ("pink", 0xFF69B4),
    ("gray", 0x808080),
    ("light_gray", 0xD3D3D3),
    ("cyan", 0x00FFFF),
    ("purple", 0xA020F0),
    ("blue", 0x0000FF),
    ("brown", 0x8B4513),
    ("green", 0x00FF00),
    ("red", 0xFF0000),
    ("black", 0x000000),
];
// No production copy: the sign chain never reads a dye name
// or text RGB at runtime (the wire colour is the compile-time
// `SIGN_TEXT_ARGB_BY_STORED_BYTE` table derived from
// `DYE_TEXT_COLORS_TABLE` below, and the dye writer validates
// an id against that table's length), so the name table is
// `pub` only for the cfg(test) datafix arms named in the
// header and the dye names stay out of the production binary.
#[cfg(any(test, feature = "test-support"))]
pub const DYE_TEXT_COLORS: [(&str, u32); 16] = DYE_TEXT_COLORS_TABLE;

/// Horizon's `DyeColor` texture-diffuse colours
/// (`getTextureDiffuseColor`, copied from horizon-client-render
/// `block_entity_render.rs` `DYES`), same dye-id order as
/// `DYE_TEXT_COLORS`. Single owner: the copy in
/// `src/containers.rs` (`stained_glass_color`, feeding beacon
/// beam averaging) is deleted and delegates to
/// `dye_diffuse_rgb_by_name` here.
#[cfg(any(test, feature = "test-support"))]
const DYE_DIFFUSE_COLORS: [(&str, u32); 16] = [
    ("white", 0xF9FFFE),
    ("orange", 0xF9801D),
    ("magenta", 0xC74EBD),
    ("light_blue", 0x3AB3DA),
    ("yellow", 0xFED83D),
    ("lime", 0x80C71F),
    ("pink", 0xF38BAA),
    ("gray", 0x474F52),
    ("light_gray", 0x9D9D97),
    ("cyan", 0x169C9C),
    ("purple", 0x8932B8),
    ("blue", 0x3C44AA),
    ("brown", 0x835432),
    ("green", 0x5E7C16),
    ("red", 0xB02E26),
    ("black", 0x1D1D21),
];

/// `DyeColor.getTextColor` RGB (`0xRRGGBB`) for a dye id
/// (white 0 .. black 15); ids past 15 refuse instead of falling
/// back to a colour. Test-only: production sign dyeing stamps
/// the id and reads the wire colour from the compile-time
/// `SIGN_TEXT_ARGB_BY_STORED_BYTE` table, so no production path
/// needs a runtime text-RGB lookup.
#[cfg(test)]
fn dye_text_rgb(dye_id: u32) -> Option<u32> {
    DYE_TEXT_COLORS.get(dye_id as usize).map(|(_, rgb)| *rgb)
}

/// `DyeColor.getTextColor` RGB for a dye name (`"red"`, not
/// `"red_dye"`); unknown names refuse.
#[cfg(test)]
fn dye_text_rgb_by_name(name: &str) -> Option<u32> {
    dye_rgb_by_name(&DYE_TEXT_COLORS, name)
}

/// The one name lookup behind both dye tables, so the text and
/// diffuse tables can never drift in matching rules (exact
/// dye name only: `"red_dye"` and `"grey"` refuse in both).
/// The name dispatches straight to its dye id instead of
/// scanning the table comparing every preceding row's name
/// (a `"black"` lookup compared all sixteen); the id indexes
/// whichever table the caller passed, and the tests pin every
/// row name against both tables so an id/table drift fails.
#[cfg(any(test, feature = "test-support"))]
fn dye_rgb_by_name(table: &[(&str, u32); 16], name: &str) -> Option<u32> {
    let dye_id = match name {
        "white" => 0,
        "orange" => 1,
        "magenta" => 2,
        "light_blue" => 3,
        "yellow" => 4,
        "lime" => 5,
        "pink" => 6,
        "gray" => 7,
        "light_gray" => 8,
        "cyan" => 9,
        "purple" => 10,
        "blue" => 11,
        "brown" => 12,
        "green" => 13,
        "red" => 14,
        "black" => 15,
        _ => return None,
    };
    Some(table[dye_id].1)
}

/// `DyeColor.getTextureDiffuseColor` RGB for a dye name
/// (`"red"`, not `"red_dye"`); unknown names refuse. Stained
/// glass / beacon-beam colour, not sign text.
#[cfg(any(test, feature = "test-support"))]
pub fn dye_diffuse_rgb_by_name(name: &str) -> Option<u32> {
    dye_rgb_by_name(&DYE_DIFFUSE_COLORS, name)
}

/// Vanilla dye mixing (`DyedItemColor.applyDyes`, the same
/// two-colour step Bedrock cauldron water runs per added dye):
/// average every input's channels, then rescale all three by
/// (average of each input's brightest channel) / (brightest
/// averaged channel), truncating each result — not a plain
/// average, which darkens mixes toward mud (pure red + pure
/// blue is magenta `0xFF00FF`, not `0x7F007F`; red dye +
/// blue dye diffuse colours give `0xAD5398`). An already-dyed
/// piece / dyed water counts its current colour as one more
/// input, so callers pass it in the slice; undyed leather
/// contributes nothing and is simply absent. Alpha bits are
/// ignored (inputs are `0xRRGGBB` dye diffuse colours). An
/// empty slice refuses instead of inventing a colour; all-
/// black inputs stay black (Java's gain is 0/0 there and its
/// `(int)` cast of the NaN product reads 0), and there is no
/// zero-max guard either: after the totals wrap below, a
/// pure-primary mix averages (-254, 0, 0), so the brightest
/// averaged channel is 0 while the average-max is negative,
/// Java divides by that 0, the +inf cast saturates to
/// `i32::MAX`, and the wrapping packing below reads the pure
/// primary back, not the black an early return would give.
/// The running totals are Java `int`s and wrap as Java's do: 8,421,505
/// white inputs push each total past `i32::MAX`, so the mix
/// reads `0xFFFF02`, not the white an exact wider average
/// would give.
#[cfg(any(test, feature = "test-support"))]
pub fn mix_dye_colors(colors: &[u32]) -> Option<u32> {
    // The one caller shape today (cauldron `add_dye`) mixes
    // exactly two colours, and one dye on undyed leather is
    // one; neither needs the general loop, its three
    // runtime-count `idiv`s, or its three float divisions.
    // A single colour is itself with alpha stripped: its
    // averages are its channels and `avg_max == max_avg`,
    // so each channel rescales by `c * max / max`, exact in
    // float for byte channels (product at most 65025,
    // quotient the channel itself); all-black is the 0/0
    // NaN case reading 0, which the masked colour already
    // is. Two colours cannot wrap any total (each channel
    // sums to at most 510, so `/ 2` is the same truncating
    // division the loop path runs with count 2), and their
    // rescale collapses to one shared gain: the exact
    // channel is the rational
    // `avg * total_max / (2 * max_avg)` with denominator at
    // most 510, so a non-integer channel sits at least
    // 1/510 (about 0.00196) from the nearest integer, while
    // Java's own float form truncates to that rational's
    // floor (its numerator `avg * avg_max` is exact in
    // float — a multiple of 0.5 at most 65025 — and the
    // division's rounding is under 0.000008 at values at
    // most 255). The gain form's rounding (gain relative
    // error at most 2^-24 on a product at most 255, plus
    // the multiply's own rounding) stays under 0.000024,
    // so adding 0.0001 crosses an integer exactly when the
    // rational is that integer — the one case a rounded-
    // down gain could otherwise truncate one low — and
    // never when it is not. Both-black is the 0/0 NaN case
    // and reads 0 directly. Three colours (a dyed piece
    // plus two dyes, or three dyes on undyed leather, in
    // `applyDyes`' input list) keep the general loop's
    // float rescale verbatim below — no gain shortcut,
    // whose rounding would need its own proof at count 3 —
    // and only drop the loop and its runtime-count
    // divisions: channel totals reach at most 765, so the
    // plain adds are the loop's wrapping adds, `/ 3` is
    // the same truncating quotient its `/ count` computed
    // (compiled to multiply-shift, not `idiv`), and
    // `avg_max` divides by the same 3.0, so the arm is
    // bit-identical to the general loop, the all-black
    // 0/0 NaN included. Four colours (a dyed piece plus
    // three dyes, or four dyes on undyed leather) get the
    // same treatment for the same reason: totals reach at
    // most 1020, `/ 4` is the truncating quotient `/ count`
    // computed at count 4 (a shift, not `idiv`), and
    // `avg_max` divides by the same 4.0, so that arm too
    // is bit-identical, NaN case included, with the loop
    // and its runtime-count divisions gone. The oracle
    // test below pins all four arms against the general
    // loop restated.
    let (avg, avg_max) = match colors {
        [] => return None,
        [only] => return Some(only & 0x00FF_FFFF),
        [first, second] => {
            let channels = |rgb: u32| {
                (
                    ((rgb >> 16) & 0xFF) as i32,
                    ((rgb >> 8) & 0xFF) as i32,
                    (rgb & 0xFF) as i32,
                )
            };
            let (fr, fg, fb) = channels(*first);
            let (sr, sg, sb) = channels(*second);
            let avg = [(fr + sr) / 2, (fg + sg) / 2, (fb + sb) / 2];
            let max_avg = avg[0].max(avg[1]).max(avg[2]);
            if max_avg == 0 {
                return Some(0);
            }
            let total_max =
                fr.max(fg).max(fb) + sr.max(sg).max(sb);
            let gain =
                (total_max as f32 / 2.0) / max_avg as f32;
            let channel =
                |avg: i32| (avg as f32 * gain + 0.0001) as i32;
            let (r, g, b) = (
                channel(avg[0]),
                channel(avg[1]),
                channel(avg[2]),
            );
            return Some(
                (((r << 16) | (g << 8) | b) as u32)
                    & 0x00FF_FFFF,
            );
        }
        [first, second, third] => {
            let channels = |rgb: u32| {
                (
                    ((rgb >> 16) & 0xFF) as i32,
                    ((rgb >> 8) & 0xFF) as i32,
                    (rgb & 0xFF) as i32,
                )
            };
            let (ar, ag, ab) = channels(*first);
            let (br, bg, bb) = channels(*second);
            let (cr, cg, cb) = channels(*third);
            (
                [
                    (ar + br + cr) / 3,
                    (ag + bg + cg) / 3,
                    (ab + bb + cb) / 3,
                ],
                (ar.max(ag).max(ab)
                    + br.max(bg).max(bb)
                    + cr.max(cg).max(cb)) as f32
                    / 3.0,
            )
        }
        [first, second, third, fourth] => {
            let channels = |rgb: u32| {
                (
                    ((rgb >> 16) & 0xFF) as i32,
                    ((rgb >> 8) & 0xFF) as i32,
                    (rgb & 0xFF) as i32,
                )
            };
            let (ar, ag, ab) = channels(*first);
            let (br, bg, bb) = channels(*second);
            let (cr, cg, cb) = channels(*third);
            let (dr, dg, db) = channels(*fourth);
            (
                [
                    (ar + br + cr + dr) / 4,
                    (ag + bg + cg + dg) / 4,
                    (ab + bb + cb + db) / 4,
                ],
                (ar.max(ag).max(ab)
                    + br.max(bg).max(bb)
                    + cr.max(cg).max(cb)
                    + dr.max(dg).max(db)) as f32
                    / 4.0,
            )
        }
        _ => {
            let count = colors.len() as i32;
            let (mut total_r, mut total_g, mut total_b, mut total_max) =
                (0i32, 0i32, 0i32, 0i32);
            for &rgb in colors {
                let (r, g, b) = (
                    ((rgb >> 16) & 0xFF) as i32,
                    ((rgb >> 8) & 0xFF) as i32,
                    (rgb & 0xFF) as i32,
                );
                total_r = total_r.wrapping_add(r);
                total_g = total_g.wrapping_add(g);
                total_b = total_b.wrapping_add(b);
                total_max =
                    total_max.wrapping_add(r.max(g).max(b));
            }
            // Java divides the int totals by the count first,
            // then rescales in float; keep that order so
            // truncation lands on the same values.
            (
                [total_r / count, total_g / count, total_b / count],
                total_max as f32 / count as f32,
            )
        }
    };
    let max_avg = avg[0].max(avg[1]).max(avg[2]) as f32;
    // No zero-max guard: Java divides by `max_avg` as-is, so
    // all-black reads NaN -> 0 and a wrapped pure-primary mix
    // (brightest average 0, negative average-max) reads +inf
    // -> `i32::MAX`; Rust's saturating float-to-int cast is
    // Java's `(int)` cast for both.
    let channel = |avg: i32| (avg as f32 * avg_max / max_avg) as i32;
    let (r, g, b) = (channel(avg[0]), channel(avg[1]), channel(avg[2]));
    // Java packs the signed channels with `ARGB.color`, so a
    // negative or saturated channel (only after the totals
    // wrap above) bleeds into the higher bytes before the
    // alpha byte this RGB return strips; Java's int shifts
    // wrap, so `wrapping_shl` keeps a saturated channel from
    // panicking a debug build where `<<` would overflow.
    Some(((r.wrapping_shl(16) | g.wrapping_shl(8) | b) as u32)
        & 0x00FF_FFFF)
}

/// Glow bit packed into a sign block entity's persisted `color`
/// byte, above the dye-id + 1 range (0..=16): Horizon's
/// `SignText` glowing flag (glow ink sac sets it, ink sac
/// clears it), harmonised into the one byte Bedrock persistence
/// already saves for the sign, so no save migration. Every
/// pre-glow save carries 0..=16 and reads unglowing.
const SIGN_GLOW_BIT: u8 = 0x20;

/// Wax bit packed into the same persisted `color` byte, above
/// the glow bit: Horizon's `SignBlockEntity` waxed flag
/// (honeycomb sets it; a waxed sign can no longer be dyed,
/// glowed or edited). Every pre-wax save carries only
/// 0..=16 plus the optional glow bit and reads unwaxed.
const SIGN_WAX_BIT: u8 = 0x40;

/// The dye part of a stored sign colour (glow/wax bits
/// stripped); valid storage is 0..=16 (undyed, or dye-id + 1).
const fn sign_dye_part(stored_color: u8) -> u8 {
    stored_color & !(SIGN_GLOW_BIT | SIGN_WAX_BIT)
}

/// Black's dye id, the last `DYE_TEXT_COLORS` row and the
/// default `SignText` colour an undyed sign already carries.
const BLACK_DYE_ID: u8 = 15;

/// Whether a stored sign colour is waxed (wire `IsWaxed`).
/// Out-of-range storage no writer produces reads unwaxed,
/// matching `sign_text_argb` reading it undyed. One compare
/// instead of a bit test plus a separate validity decode:
/// valid waxed bytes are `0x40..=0x50` (undyed/dyed) and
/// `0x60..=0x70` (also glowing), so clearing the glow bit
/// collapses both onto `0x40..=0x50` and subtracting the wax
/// bit lands exactly the valid dye parts on `0..=16`. Every
/// other byte lands past 16: an unwaxed byte wraps below
/// zero, a corrupt dye part (17..=31, or the stray `0x80`
/// bit) stays past 16, and neither can alias a valid range.
/// Pinned byte-for-byte against the bit-plus-validity oracle
/// by `sign_flag_readers_match_range_oracle_for_every_byte`.
#[inline]
pub fn sign_is_waxed(stored_color: u8) -> bool {
    (stored_color & !SIGN_GLOW_BIT).wrapping_sub(SIGN_WAX_BIT) <= 16
}

/// Whether a stored sign colour glows (wire `IgnoreLighting`).
/// Out-of-range storage no writer produces reads unglowing,
/// matching `sign_text_argb` reading it undyed. Same single
/// compare as `sign_is_waxed`: valid glowing bytes are
/// `0x20..=0x30` and `0x60..=0x70` (also waxed), clearing the
/// wax bit collapses both onto `0x20..=0x30`, and subtracting
/// the glow bit lands exactly the valid dye parts on
/// `0..=16`; unglowing bytes wrap and corrupt dye parts stay
/// past 16.
#[inline]
pub fn sign_text_glows(stored_color: u8) -> bool {
    (stored_color & !SIGN_WAX_BIT).wrapping_sub(SIGN_GLOW_BIT) <= 16
}

/// Whether a dye / glow ink sac / ink sac applicator applies
/// to this sign at all: Horizon's
/// `SignApplicator.canApplyToSign` requires the clicked side
/// to have text (`!SignText.isEmpty`, a line is text unless it
/// is the empty string — a space counts), so dyeing or
/// glowing a blank sign spends no item and stamps no colour
/// onto text written later. Honeycomb waxing is not a
/// `SignApplicator` colour/glow writer and has no text gate
/// (`HoneycombItem.tryApplyToSign` waxes empty signs too), so
/// `sign_stored_with_wax` does not consult this. Limit, stated
/// plainly: one stored colour/glow covers both sides here
/// (per-side state still owed), so the gate is either side
/// having text, where vanilla checks the clicked side only.
#[inline]
pub fn sign_applicator_can_apply(
    front_lines: &[String; 4],
    back_lines: &[String; 4],
) -> bool {
    // Branchless form of "any line is non-empty": the OR
    // of the eight lengths is non-zero exactly when some
    // line has text (a space-only line has length 1 and
    // counts, as above). The iterator form compiled to
    // eight compare-and-branch rounds whose worst case —
    // the blank sign this gate exists to refuse — walks
    // all eight; this is eight length loads and seven
    // ORs with no branch, so the blank-sign path costs
    // the same as every other. The trade, stated plainly:
    // it also reads all eight lengths when the first line
    // already has text, where the iterator stopped at
    // one; both arrays are the sign's own four-line
    // storage the caller already holds, and the
    // exhaustive empty/non-empty test below pins the
    // equivalence for every combination.
    (front_lines[0].len()
        | front_lines[1].len()
        | front_lines[2].len()
        | front_lines[3].len()
        | back_lines[0].len()
        | back_lines[1].len()
        | back_lines[2].len()
        | back_lines[3].len())
        != 0
}

/// Stored sign colour after dyeing with `dye_id` (white 0 ..
/// black 15): stamps dye-id + 1 and preserves a valid glow bit,
/// so re-dyeing a glowing sign keeps it glowing (vanilla dye
/// and glow are independent `SignText` fields); out-of-range
/// stored bytes normalise to undyed/unglowing first. Dyeing
/// with the colour the sign already reads as returns the
/// stored byte unchanged, so the caller's equality check
/// spends no dye — including black dye on an undyed sign,
/// whose default `SignText` colour is already black (the
/// 0 and 16 encodings are one colour, not a recolour), and
/// black dye on out-of-range storage, which likewise already
/// reads black. An out-of-range dye id refuses instead of
/// inventing a colour, and a waxed sign refuses dye outright
/// (the caller spends no dye on `None`).
#[inline]
pub fn sign_stored_with_dye(stored_color: u8, dye_id: u32) -> Option<u8> {
    // Validate against the table length, not by loading the
    // dye's text RGB and discarding it: the bound stays tied
    // to `DYE_TEXT_COLORS_TABLE` (a row added there widens it
    // with the wire table), folds to one compare, and keeps
    // the name/RGB table out of the production binary. The
    // check runs before every `dye_id as u8` cast below, so
    // an id like 256 refuses instead of truncating to white.
    if dye_id as usize >= DYE_TEXT_COLORS_TABLE.len() {
        return None;
    }
    // One dye-part decode for the whole writer: the previous
    // shape re-derived it in the waxed check, the validity
    // check, normalisation and the effective-id decode (four
    // mask+compare rounds per dye click, none of them
    // `#[inline]`-visible across the crate boundary to the
    // `src/server.rs` caller). The branches below are that
    // same decision tree on the single decode, pinned
    // byte-for-byte by
    // `sign_writers_match_single_decode_oracle_for_every_byte`.
    let dye_part = sign_dye_part(stored_color);
    if dye_part > 16 {
        // Corrupt storage reads undyed black and unglowing:
        // black dye changes nothing visible (byte-identical,
        // no dye spent); any other dye stamps onto the
        // normalised undyed base, resurrecting no stray
        // glow/wax bit the readers were ignoring.
        return Some(if dye_id == u32::from(BLACK_DYE_ID) {
            stored_color
        } else {
            dye_id as u8 + 1
        });
    }
    if stored_color & SIGN_WAX_BIT != 0 {
        return None;
    }
    // Undyed (dye part 0) already reads black; dye parts
    // 1..=16 read as dye-id + 1. Dyeing with that colour is
    // byte-identical, so the caller spends no dye.
    let effective = if dye_part == 0 {
        BLACK_DYE_ID
    } else {
        dye_part - 1
    };
    if effective == dye_id as u8 {
        return Some(stored_color);
    }
    Some((stored_color & SIGN_GLOW_BIT) | (dye_id as u8 + 1))
}

/// Stored sign colour after a glow ink sac (`glow` true) or an
/// ink sac (`glow` false): toggles only the glow bit and
/// preserves a valid dye part, so un-glowing never undyes;
/// out-of-range stored bytes normalise to undyed first. A waxed
/// sign is returned unchanged, so the caller's equality check
/// spends no ink sac on it, and so is out-of-range storage
/// under an ink sac, which already reads unglowing: normalising
/// it would change the byte and spend the sac invisibly.
#[inline]
pub fn sign_stored_with_glow(stored_color: u8, glow: bool) -> u8 {
    // Single dye-part decode, as in `sign_stored_with_dye`:
    // corrupt storage normalises to the undyed base (a glow
    // sac lands visibly glowing; an ink sac already reads
    // unglowing, so it stays byte-identical and unspent),
    // and only valid storage can be waxed-locked.
    if sign_dye_part(stored_color) > 16 {
        return if glow { SIGN_GLOW_BIT } else { stored_color };
    }
    if stored_color & SIGN_WAX_BIT != 0 {
        return stored_color;
    }
    if glow {
        stored_color | SIGN_GLOW_BIT
    } else {
        stored_color & !SIGN_GLOW_BIT
    }
}

/// Stored sign colour after honeycomb waxing: sets only the
/// wax bit and preserves a valid dye part and glow bit, so
/// waxing never undyes or un-glows; out-of-range stored bytes
/// normalise to undyed first. Already-waxed storage is
/// returned unchanged, so the caller's equality check spends
/// no honeycomb on it.
#[inline]
pub fn sign_stored_with_wax(stored_color: u8) -> u8 {
    // Single dye-part decode: corrupt storage waxes as the
    // undyed base it already reads as, valid storage keeps
    // its dye and glow bits under the wax bit.
    if sign_dye_part(stored_color) > 16 {
        SIGN_WAX_BIT
    } else {
        stored_color | SIGN_WAX_BIT
    }
}

/// Wire `SignTextColor` of an undyed sign: opaque pure black,
/// the value the packet sent before sign dyeing existed.
const UNDYED_SIGN_TEXT_ARGB: i32 = -16_777_216; // 0xFF000000

/// Wire ARGB by the whole stored byte, derived at compile
/// time from the single-owner `DYE_TEXT_COLORS_TABLE`: dye
/// parts 1..=16 (dye-id + 1, under either glow/wax bit) read
/// opaque alpha over that dye's text colour, and every other
/// byte — undyed, corrupt dye parts 17..=31, the stray `0x80`
/// bit — keeps the undyed opaque black the table starts
/// filled with. Indexing by the byte itself drops the dye
/// mask and clamp the 17-entry dye-part table needed on the
/// per-sign packet path; the cost is a 1 KiB table instead
/// of 68 bytes, of which only the rows for bytes actually
/// stored are ever touched. This is not a second copy of
/// the colours: editing the dye table rebuilds this table
/// with it, and the corrupt rows are pinned undyed by
/// `sign_text_argb_stored_byte_table_keeps_corrupt_bytes_undyed`.
const SIGN_TEXT_ARGB_BY_STORED_BYTE: [i32; 256] = {
    let mut table = [UNDYED_SIGN_TEXT_ARGB; 256];
    let mut stored = 0usize;
    while stored < 256 {
        let dye_part = sign_dye_part(stored as u8);
        if dye_part >= 1 && dye_part <= 16 {
            table[stored] = (0xFF00_0000
                | DYE_TEXT_COLORS_TABLE[(dye_part - 1) as usize].1)
                as i32;
        }
        stored += 1;
    }
    table
};

/// Wire `SignTextColor` ARGB for a sign block entity's persisted
/// `color` field. The field stores dye-id + 1 so that 0 keeps
/// meaning "undyed" — the value every sign placed or saved before
/// sign dyeing existed already carries, and the default a fresh
/// sign starts with — instead of colliding with white dye (id 0);
/// the glow/wax bits above that range never change the colour.
/// Undyed (and any out-of-range stored value, which no writer
/// produces) is the pure-black ARGB the packet always sent;
/// a dyed sign is opaque alpha over the dye's text colour.
#[inline]
pub fn sign_text_argb(stored_color: u8) -> i32 {
    // One lookup by the stored byte itself: the compile-time
    // table already folds the dye decode, the glow/wax bits
    // and the corrupt-byte undyed reading into its rows, so
    // the per-sign packet path carries no mask, clamp or
    // bounds-check branch.
    SIGN_TEXT_ARGB_BY_STORED_BYTE[usize::from(stored_color)]
}

/// `Mth.hsvToArgb`: packed ARGB via `ARGB.color(alpha, r, g, b)`,
/// so each float channel goes through the single-owner
/// `as_8bit_channel` (`Mth.floor(channel * 255.0F) & 0xFF`), never a
/// local truncation/clamp copy: out-of-range saturation/value/hue
/// fractions floor and mask exactly as Java does.
#[cfg(any(test, feature = "test-support"))]
pub fn hsv_to_argb(hue: f32, saturation: f32, value: f32, alpha: u32) -> u32 {
    let scaled_hue = hue * 6.0;
    // In-range hues (the damage-bar caller passes
    // 0..=1/3, so scaled 0..=2) truncate straight to
    // their sector 0..=5, where `% 6` is the identity;
    // skip that `idiv` for them. The range test is on
    // the scaled value itself, so no rounding argument
    // is needed: scaled in [0, 6) truncates to 0..=5
    // and the modulo cannot change it. Everything else
    // — scaled exactly 6 (hue 1, whose fraction stays 6
    // below), past it, negative, NaN and the infinities
    // (both comparisons false) — keeps Java's saturating
    // cast then `% 6` verbatim, negative-sector panic
    // included.
    let h = if (0.0..6.0).contains(&scaled_hue) {
        scaled_hue as i32
    } else {
        scaled_hue as i32 % 6
    };
    let f = scaled_hue - h as f32;
    let p = value * (1.0 - saturation);
    // Every sector arm is `value`, `p`, and exactly one of
    // Java's `q`/`t` -- even sectors take `t`, odd sectors
    // take `q` -- so only that one is computed; the other
    // was dead float work on every call. The kept
    // expression is Java's own verbatim (no algebraic
    // rearrangement), so its rounding is bit-identical,
    // and an out-of-range sector still panics below after
    // computing whichever arm its parity picks, which has
    // no observable effect.
    let x = if h % 2 == 0 {
        value * (1.0 - (1.0 - f) * saturation)
    } else {
        value * (1.0 - f * saturation)
    };
    let (r, g, b) = match h {
        0 => (value, x, p),
        1 => (x, value, p),
        2 => (p, value, x),
        3 => (p, x, value),
        4 => (x, p, value),
        5 => (value, p, x),
        _ => panic!("invalid HSV hue"),
    };
    let c = |v: f32| as_8bit_channel(v) as u32;
    (alpha & 255) << 24 | c(r) << 16 | c(g) << 8 | c(b)
}

/// `ARGB.as8BitChannel`: `Mth.floor(channel * 255.0F) & 0xFF`.
/// The multiplication stays in Java `float` arithmetic (widening
/// the channel to `double` first would change channels whose
/// float product rounds across an integer), and the floor is
/// Java's own `int i = (int) value; value < i ? i - 1 : i` run
/// in `float` (NaN is 0, the cast saturates at the `int` ends):
/// every `f32` product at or past 2^24 in magnitude is already
/// an integer the cast returns exactly (or saturates past the
/// ends), so the `float` comparison steps down exactly where
/// the widened-`double` floor did, with no `f64` widening and
/// no branch. Below `i32::MIN` (huge-negative / `-inf`
/// channels) the saturating cast reads `i32::MIN`, the
/// comparison still holds, and Java's `i - 1` wraps to
/// `i32::MAX`, masking to 255, not the 0 a saturating floor
/// gives; `wrapping_sub` keeps that wrap here, the single
/// owner, rather than in every caller. Single owner for every
/// float-channel colour codec in the tree (this module's
/// `rgb_color_from_tag`, horizon-world biome effects and
/// weather byte channels, horizon-assets item-model tint RGB
/// and shadow-colour canonicalisation); local copies of this
/// conversion are duplicates and must call this instead.
///
/// Deliberately NOT gated on `test`/`test-support`, unlike
/// the vendored surfaces around it: this is a pure
/// conversion with no test-only dependencies, and
/// production callers (horizon-world biome-effects
/// `decode_color`'s `[r, g, b]` arm) need it without the
/// `test-support` feature. Gating it made that arm error
/// in production while its tests passed.
#[inline]
pub fn as_8bit_channel(channel: f32) -> i32 {
    let product = channel * 255.0;
    let truncated = product as i32;
    truncated.wrapping_sub(i32::from(product < truncated as f32)) & 255
}

// Regression guard for the ungating above: this reference
// is compiled in every configuration, so re-gating
// `as_8bit_channel` on `test`/`test-support` breaks the
// production build here instead of silently returning
// `decode_color`'s `[r, g, b]` arm to test-only. (A
// `#[cfg(test)]` test alone cannot catch that: the test
// build always has the helper.)
const _: fn(f32) -> i32 = as_8bit_channel;

/// `ExtraCodecs.RGB_COLOR_CODEC`: boxed int or exactly three float channels.
/// Integers retain all bits; vector channels are floored and masked, not clamped.
#[cfg(any(test, feature = "test-support"))]
pub fn rgb_color_from_tag(value: &crate::nbt::Tag) -> Option<i32> {
    use crate::nbt::Tag;
    let float = |value: &Tag| {
        Some(match value {
            Tag::Byte(n) => f32::from(*n),
            Tag::Short(n) => f32::from(*n),
            Tag::Int(n) => *n as f32,
            Tag::Long(n) => *n as f32,
            Tag::Float(n) => f32::from_bits(*n),
            Tag::Double(n) => f64::from_bits(*n) as f32,
            _ => return None,
        })
    };
    let channels = match value {
        Tag::Byte(n) => return Some(i32::from(*n)),
        Tag::Short(n) => return Some(i32::from(*n)),
        Tag::Int(n) => return Some(*n),
        Tag::Long(n) => return Some(*n as i32),
        Tag::Float(n) => return Some(f32::from_bits(*n) as i32),
        Tag::Double(n) => return Some(f64::from_bits(*n) as i32),
        Tag::List(values) if values.len() == 3 => {
            [float(&values[0])?, float(&values[1])?, float(&values[2])?]
        }
        Tag::ByteArray(values) if values.len() == 3 => {
            [values[0], values[1], values[2]].map(|n| f32::from(n as i8))
        }
        Tag::IntArray(values) if values.len() == 3 => {
            [values[0] as f32, values[1] as f32, values[2] as f32]
        }
        Tag::LongArray(values) if values.len() == 3 => {
            [values[0] as f32, values[1] as f32, values[2] as f32]
        }
        _ => return None,
    };
    let [red, green, blue] = channels.map(as_8bit_channel);
    Some((255 << 24) | (red << 16) | (green << 8) | blue)
}

#[cfg(test)]
mod tests {
    use super::{
        as_8bit_channel, dye_diffuse_rgb_by_name, dye_text_rgb,
        dye_text_rgb_by_name, hsv_to_argb, mix_dye_colors,
        rgb_color_from_tag,
        sign_applicator_can_apply, sign_is_waxed,
        sign_stored_with_dye,
        sign_stored_with_glow, sign_stored_with_wax,
        sign_text_argb, sign_text_glows, DYE_DIFFUSE_COLORS,
        DYE_TEXT_COLORS, SIGN_GLOW_BIT, SIGN_WAX_BIT,
    };

    #[test]
    fn dye_text_colours_and_sign_storage() {
        // White 0 .. black 15, Horizon's DyeColor text colours;
        // name and id lookups agree, past-the-end refuses.
        for (id, (name, rgb)) in DYE_TEXT_COLORS.iter().enumerate() {
            assert_eq!(dye_text_rgb(id as u32), Some(*rgb), "{name}");
            assert_eq!(dye_text_rgb_by_name(name), Some(*rgb), "{name}");
        }
        // Text colours are Horizon's getTextColor, not the
        // texture-diffuse table: white/red/black differ.
        assert_eq!(dye_text_rgb(0), Some(0xFFFFFF));
        assert_eq!(dye_text_rgb(14), Some(0xFF0000));
        assert_eq!(dye_text_rgb(15), Some(0x000000));
        assert_eq!(dye_text_rgb(16), None);
        assert_eq!(dye_text_rgb_by_name("red_dye"), None);
        assert_eq!(dye_text_rgb_by_name("grey"), None);
        // Diffuse colours keep the muted values stained glass /
        // beacon beams average, in the same dye order.
        for ((name, rgb), (text_name, _)) in DYE_DIFFUSE_COLORS
            .iter()
            .zip(DYE_TEXT_COLORS.iter())
        {
            assert_eq!(name, text_name);
            assert_eq!(dye_diffuse_rgb_by_name(name), Some(*rgb), "{name}");
        }
        assert_eq!(dye_diffuse_rgb_by_name("white"), Some(0xF9FFFE));
        assert_eq!(dye_diffuse_rgb_by_name("red"), Some(0xB02E26));
        assert_eq!(dye_diffuse_rgb_by_name("black"), Some(0x1D1D21));
        assert_eq!(dye_diffuse_rgb_by_name("red_dye"), None);
        // Stored sign colour is dye-id + 1: 0 is the undyed
        // default every old save carries (pure black, the value
        // the packet always sent), 1 is white dye, 15 is red
        // (id 14), 16 is black dye (id 15, pure black again —
        // getTextColor, not the diffuse 0x1D1D21), and
        // out-of-range storage reads undyed instead of
        // inventing a colour.
        assert_eq!(sign_text_argb(0), -16_777_216);
        assert_eq!(sign_text_argb(1), -1); // 0xFFFFFFFF
        assert_eq!(sign_text_argb(15), 0xFFFF_0000u32 as i32);
        assert_eq!(sign_text_argb(16), -16_777_216);
        assert_eq!(sign_text_argb(17), -16_777_216);
        assert_eq!(sign_text_argb(255), -16_777_216);
        // Glow bit packs above the dye range: old saves
        // (0..=16) never glow, glow preserves dye and dyeing
        // preserves glow, un-glow never undyes, and the wire
        // colour is identical glowing or not.
        assert!(!sign_text_glows(0));
        assert!(!sign_text_glows(16));
        let glowing_red = sign_stored_with_glow(15, true);
        assert_eq!(glowing_red, 15 | SIGN_GLOW_BIT);
        assert!(sign_text_glows(glowing_red));
        assert_eq!(sign_text_argb(glowing_red), sign_text_argb(15));
        assert_eq!(sign_stored_with_glow(glowing_red, false), 15);
        assert_eq!(sign_stored_with_glow(0, true), SIGN_GLOW_BIT);
        assert!(sign_text_glows(SIGN_GLOW_BIT));
        assert_eq!(sign_text_argb(SIGN_GLOW_BIT), -16_777_216);
        assert_eq!(sign_stored_with_dye(glowing_red, 11),
            Some(12 | SIGN_GLOW_BIT));
        assert_eq!(sign_stored_with_dye(0, 0), Some(1));
        assert_eq!(sign_stored_with_dye(0, 16), None);
        // Black dye on an undyed sign is a no-op, not a
        // recolour: the default SignText colour is already
        // black, so the stored byte is unchanged and the
        // caller spends no dye (glowing undyed likewise, and
        // black-dyed storage re-dyed black). Dyeing a red
        // sign black still stamps 16, and corrupt storage
        // already reads black, so black dye is byte-identical
        // there too instead of spending dye on a repair.
        assert_eq!(sign_stored_with_dye(0, 15), Some(0));
        assert_eq!(sign_stored_with_dye(SIGN_GLOW_BIT, 15),
            Some(SIGN_GLOW_BIT));
        assert_eq!(sign_stored_with_dye(16, 15), Some(16));
        assert_eq!(sign_stored_with_dye(15, 15), Some(16));
        assert_eq!(sign_stored_with_dye(255, 15), Some(255));
        // Out-of-range storage reads undyed and unglowing.
        assert!(!sign_text_glows(17 | SIGN_GLOW_BIT));
        assert!(!sign_text_glows(255));
        // Writers that change the visible state normalise
        // out-of-range storage to undyed first: a glow ink sac
        // on a corrupt byte produces a visibly glowing undyed
        // sign (never a spent item with no effect), and dyeing
        // never resurrects a stray glow bit the readers were
        // ignoring. An ink sac on corrupt storage already
        // reads unglowing, so it is byte-identical instead of
        // spending the sac on an invisible repair.
        assert_eq!(sign_stored_with_glow(17, true), SIGN_GLOW_BIT);
        assert!(sign_text_glows(sign_stored_with_glow(17, true)));
        assert_eq!(sign_stored_with_glow(255, false), 255);
        assert_eq!(sign_stored_with_dye(17 | SIGN_GLOW_BIT, 11),
            Some(12));
        assert_eq!(sign_stored_with_dye(255, 14), Some(15));
        // Wax bit packs above glow: old saves never read waxed,
        // waxing preserves dye+glow and the wire colour, and a
        // waxed sign refuses dye (None: no dye spent) and glow
        // toggling (unchanged: no ink sac spent), exactly the
        // vanilla waxed lock; re-waxing is a no-op (no second
        // honeycomb spent). Corrupt storage waxes as undyed.
        assert!(!sign_is_waxed(0));
        assert!(!sign_is_waxed(glowing_red));
        let waxed = sign_stored_with_wax(glowing_red);
        assert_eq!(waxed, glowing_red | SIGN_WAX_BIT);
        assert!(sign_is_waxed(waxed));
        assert!(sign_text_glows(waxed));
        assert_eq!(sign_text_argb(waxed), sign_text_argb(15));
        assert_eq!(sign_stored_with_wax(waxed), waxed);
        assert_eq!(sign_stored_with_dye(waxed, 11), None);
        assert_eq!(sign_stored_with_glow(waxed, false), waxed);
        assert_eq!(sign_stored_with_wax(255), SIGN_WAX_BIT);
        assert!(!sign_is_waxed(17 | SIGN_WAX_BIT));
        // SignApplicator.canApplyToSign: dye/glow refuse a sign
        // with no text on either side (no item spent, no colour
        // pre-stamped for later text); text on either side
        // applies under the one-colour both-sides model, and a
        // space-only line is text, not empty.
        let blank: [String; 4] = Default::default();
        let front = ["hi".to_string(), String::new(),
            String::new(), String::new()];
        let back = [String::new(), String::new(),
            " ".to_string(), String::new()];
        assert!(!sign_applicator_can_apply(&blank, &blank));
        assert!(sign_applicator_can_apply(&front, &blank));
        assert!(sign_applicator_can_apply(&blank, &back));
    }
    use crate::nbt::Tag;

    #[test]
    fn sign_applicator_branchless_len_or_matches_any_oracle() {
        // Regression for the branchless length-OR gate:
        // every empty/non-empty combination of the eight
        // lines (front 0..=3, back 0..=3) must read
        // exactly as the iterator `any` oracle does, so a
        // dropped or duplicated line in the OR chain —
        // the one drift this form can have — fails here.
        // Non-empty lines alternate a space (length 1,
        // still text) and a word, so length-1 lines are
        // pinned as text in every position too.
        for mask in 0..256u32 {
            let line = |bit: u32| {
                if mask & (1 << bit) == 0 {
                    String::new()
                } else if bit % 2 == 0 {
                    " ".to_string()
                } else {
                    "text".to_string()
                }
            };
            let front = [line(0), line(1), line(2), line(3)];
            let back = [line(4), line(5), line(6), line(7)];
            let expected = front
                .iter()
                .chain(back.iter())
                .any(|line| !line.is_empty());
            assert_eq!(
                sign_applicator_can_apply(&front, &back),
                expected,
                "mask {mask:08b}"
            );
            assert_eq!(expected, mask != 0, "mask {mask:08b}");
        }
    }

    #[test]
    fn every_stored_sign_byte_reads_and_writes_consistently() {
        // All 256 persisted bytes (valid dye+glow, and every
        // corrupt/hand-edited value no writer produces): the
        // wire colour is always opaque, glow only ever reads
        // true inside the valid dye range, and every writer
        // that changes the visible state lands back inside
        // valid storage (dye-id + 1, plus the optional glow
        // bit) so a corrupt byte is repaired by the next
        // visible dye/ink use. The two no-visible-change
        // writers on corrupt storage (black dye, ink sac) are
        // byte-identical instead, so no item is spent.
        for stored in 0..=u8::MAX {
            let argb = sign_text_argb(stored) as u32;
            assert_eq!(argb >> 24, 0xFF, "stored {stored}");
            if sign_text_glows(stored) || sign_is_waxed(stored) {
                assert!(stored & !(SIGN_GLOW_BIT | SIGN_WAX_BIT) <= 16,
                    "stored {stored}");
            }
            for glow in [false, true] {
                let written = sign_stored_with_glow(stored, glow);
                if !glow
                    && stored & !(SIGN_GLOW_BIT | SIGN_WAX_BIT) > 16
                {
                    // Ink sac on corrupt storage: already reads
                    // unglowing, byte-identical, no sac spent.
                    assert_eq!(written, stored);
                } else {
                    assert!(written
                        & !(SIGN_GLOW_BIT | SIGN_WAX_BIT) <= 16);
                }
                // Waxed signs refuse glow toggling unchanged;
                // every other byte lands on the requested glow.
                if sign_is_waxed(stored) {
                    assert_eq!(written, stored);
                } else {
                    assert_eq!(sign_text_glows(written), glow);
                    assert!(!sign_is_waxed(written));
                }
                // Glow toggling never changes the wire colour.
                assert_eq!(sign_text_argb(written),
                    sign_text_argb(written & !SIGN_GLOW_BIT));
            }
            // Waxing always lands valid, waxed, colour-identical,
            // and preserves exactly the glow readers reported.
            let waxed = sign_stored_with_wax(stored);
            assert!(sign_is_waxed(waxed));
            assert_eq!(sign_text_glows(waxed), sign_text_glows(stored));
            assert_eq!(sign_text_argb(waxed), sign_text_argb(stored));
            for dye_id in 0..16u32 {
                // Waxed signs refuse dye outright.
                if sign_is_waxed(stored) {
                    assert_eq!(sign_stored_with_dye(stored, dye_id), None);
                    continue;
                }
                let written = sign_stored_with_dye(stored, dye_id)
                    .expect("in-range dye id");
                // Dyeing with the colour already read (black
                // on undyed or corrupt storage included) is a
                // byte-identical no-op, so the caller spends
                // no dye; every other dye stamps dye-id + 1.
                let dye_part = stored & !(SIGN_GLOW_BIT | SIGN_WAX_BIT);
                let already = (dye_part <= 16
                    && (dye_part == dye_id as u8 + 1
                        || (dye_part == 0 && dye_id == 15)))
                    || (dye_part > 16 && dye_id == 15);
                if already {
                    assert_eq!(written, stored);
                } else {
                    assert_eq!(written & !(SIGN_GLOW_BIT | SIGN_WAX_BIT),
                        dye_id as u8 + 1);
                }
                // Dyeing preserves exactly the glow the readers
                // reported, never a stray ignored bit.
                assert_eq!(sign_text_glows(written),
                    sign_text_glows(stored));
                assert!(!sign_is_waxed(written));
                assert_eq!(sign_text_argb(written) as u32,
                    0xFF00_0000 | dye_text_rgb(dye_id).unwrap());
            }
        }
    }

    #[test]
    fn corrupt_sign_no_visible_change_writers_spend_nothing() {
        // Out-of-range storage already reads black, unglowing
        // and unwaxed, so black dye and an ink sac change
        // nothing visible: both must return the byte identical
        // or the caller's equality check spends the item on an
        // invisible repair. Writers that do change the visible
        // state still normalise the corrupt byte away.
        for stored in [
            17,
            17 | SIGN_GLOW_BIT,
            17 | SIGN_WAX_BIT,
            0x80 | 15,
            u8::MAX,
        ] {
            assert_eq!(sign_text_argb(stored), sign_text_argb(0));
            assert!(!sign_text_glows(stored), "stored {stored}");
            assert!(!sign_is_waxed(stored), "stored {stored}");
            assert_eq!(sign_stored_with_dye(stored, 15),
                Some(stored), "stored {stored}");
            assert_eq!(sign_stored_with_glow(stored, false),
                stored, "stored {stored}");
            assert_eq!(sign_stored_with_dye(stored, 14),
                Some(15), "stored {stored}");
            assert_eq!(sign_stored_with_glow(stored, true),
                SIGN_GLOW_BIT, "stored {stored}");
            assert_eq!(sign_stored_with_wax(stored),
                SIGN_WAX_BIT, "stored {stored}");
        }
    }

    #[test]
    fn out_of_range_dye_ids_refuse_before_any_u8_cast() {
        // Regression for validating the dye id against the
        // table length instead of loading its text RGB: the
        // bound must refuse every id past black on every
        // stored shape (undyed, glowing, waxed, corrupt), and
        // in particular ids whose low byte is a valid dye
        // (256 -> white, 271 -> black) must not truncate
        // through the writer's `dye_id as u8` casts into a
        // stamp the caller would spend a dye on. The valid
        // boundary ids still behave: white stamps 1, black
        // on undyed stays the byte-identical no-op.
        for stored in [
            0,
            15,
            SIGN_GLOW_BIT,
            15 | SIGN_GLOW_BIT | SIGN_WAX_BIT,
            17,
            u8::MAX,
        ] {
            for dye_id in [16, 255, 256, 271, 65_536, u32::MAX] {
                assert_eq!(sign_stored_with_dye(stored, dye_id),
                    None, "stored {stored} dye {dye_id}");
            }
        }
        assert_eq!(sign_stored_with_dye(0, 0), Some(1));
        assert_eq!(sign_stored_with_dye(0, 15), Some(0));
        assert_eq!(sign_stored_with_dye(1, 15), Some(16));
    }

    #[test]
    fn sign_writers_match_single_decode_oracle_for_every_byte() {
        // Regression for collapsing each sign writer to one
        // dye-part decode (and `#[inline]`, so the
        // `src/server.rs` caller inlines across the crate
        // boundary like the readers already did): the oracle
        // below restates the pre-collapse decision tree from
        // the stored byte alone — valid dye part 0..=16,
        // waxed only when valid, corrupt storage reading
        // undyed black/unglowing/unwaxed, no-visible-change
        // writers byte-identical — for every persisted byte,
        // every dye id and the refusing ids past black.
        for stored in 0..=u8::MAX {
            let dye_part = stored & !(SIGN_GLOW_BIT | SIGN_WAX_BIT);
            let valid = dye_part <= 16;
            let waxed = valid && stored & SIGN_WAX_BIT != 0;
            for dye_id in (0..16u32).chain([16, 256, u32::MAX]) {
                let expected = if dye_id >= 16 || waxed {
                    None
                } else if !valid && dye_id == 15 {
                    Some(stored)
                } else if !valid {
                    Some(dye_id as u8 + 1)
                } else if (dye_part == 0 && dye_id == 15)
                    || dye_part == dye_id as u8 + 1
                {
                    Some(stored)
                } else {
                    Some((stored & SIGN_GLOW_BIT)
                        | (dye_id as u8 + 1))
                };
                assert_eq!(sign_stored_with_dye(stored, dye_id),
                    expected, "stored {stored} dye {dye_id}");
            }
            for glow in [false, true] {
                let expected = if waxed || (!glow && !valid) {
                    stored
                } else if !valid {
                    SIGN_GLOW_BIT
                } else if glow {
                    stored | SIGN_GLOW_BIT
                } else {
                    stored & !SIGN_GLOW_BIT
                };
                assert_eq!(sign_stored_with_glow(stored, glow),
                    expected, "stored {stored} glow {glow}");
            }
            assert_eq!(sign_stored_with_wax(stored),
                if valid {
                    stored | SIGN_WAX_BIT
                } else {
                    SIGN_WAX_BIT
                },
                "stored {stored}");
        }
    }

    #[test]
    fn sign_text_argb_table_matches_every_stored_byte() {
        // Regression for the precomputed wire-colour table:
        // every persisted byte must read exactly as the old
        // effective-dye-id decode did — undyed and corrupt
        // dye parts are opaque black, dye parts 1..=16 are
        // opaque alpha over that dye's text colour, and the
        // glow/wax bits never change the colour. An off-by-one
        // in the table build (dye part indexing dye-id rows)
        // fails here for every dyed byte.
        for stored in 0..=u8::MAX {
            let dye_part = stored & !(SIGN_GLOW_BIT | SIGN_WAX_BIT);
            let expected = match dye_part {
                1..=16 => (0xFF00_0000
                    | DYE_TEXT_COLORS[usize::from(dye_part - 1)].1)
                    as i32,
                _ => -16_777_216,
            };
            assert_eq!(sign_text_argb(stored), expected,
                "stored {stored}");
        }
    }

    #[test]
    fn sign_text_argb_stored_byte_table_keeps_corrupt_bytes_undyed() {
        // Regression for indexing the wire-colour table by
        // the whole stored byte instead of masking out the
        // dye part and clamping it: the corrupt rows are
        // filled undyed at compile time, and black dye (dye
        // part 16) and undyed (dye part 0) are the same
        // opaque black, so pin that alias first — a table
        // build breaking either must fail here, not recolour
        // corrupt storage.
        assert_eq!(sign_text_argb(16), sign_text_argb(0));
        // Every corrupt dye part (17..=31, and the stray
        // high bit 0x80 no writer produces, alone or over a
        // valid dye part) reads that same undyed black,
        // whatever glow/wax bits ride along; in particular
        // 0x80 over red's dye part must not read red.
        for stored in 0..=u8::MAX {
            let dye_part = stored & !(SIGN_GLOW_BIT | SIGN_WAX_BIT);
            if dye_part > 16 {
                assert_eq!(sign_text_argb(stored),
                    sign_text_argb(0), "stored {stored}");
            }
        }
        assert_eq!(sign_text_argb(0x80 | 15), sign_text_argb(0));
        assert_ne!(sign_text_argb(0x80 | 15), sign_text_argb(15));
        assert_eq!(sign_text_argb(17), sign_text_argb(0));
        assert_eq!(sign_text_argb(u8::MAX), sign_text_argb(0));
    }

    #[test]
    fn sign_flag_readers_match_range_oracle_for_every_byte() {
        // Regression for collapsing each flag reader to one
        // compare (clear the other flag bit, subtract its
        // own, bound by 16) instead of a bit test plus a
        // separate validity decode: the oracle restates that
        // old decision from the stored byte alone — a flag
        // reads set only inside the valid dye range — for
        // every persisted byte, so a range edge drifting
        // (undyed/dyed boundary, glow+wax overlap, corrupt
        // dye parts, the stray 0x80 bit wrapping back into
        // range) fails here instead of on the packet path.
        for stored in 0..=u8::MAX {
            let valid =
                stored & !(SIGN_GLOW_BIT | SIGN_WAX_BIT) <= 16;
            assert_eq!(sign_is_waxed(stored),
                valid && stored & SIGN_WAX_BIT != 0,
                "stored {stored}");
            assert_eq!(sign_text_glows(stored),
                valid && stored & SIGN_GLOW_BIT != 0,
                "stored {stored}");
        }
        // The four range corners of each reader, spelled out:
        // undyed and black-dyed ends of both valid ranges
        // read set, one dye part past black reads unset
        // under either flag, and the stray high bit over a
        // valid dye part reads unset.
        assert!(sign_is_waxed(SIGN_WAX_BIT));
        assert!(sign_is_waxed(SIGN_WAX_BIT | 16));
        assert!(sign_is_waxed(SIGN_WAX_BIT | SIGN_GLOW_BIT | 16));
        assert!(!sign_is_waxed(SIGN_WAX_BIT | 17));
        assert!(!sign_is_waxed(0x80 | SIGN_WAX_BIT | 15));
        assert!(sign_text_glows(SIGN_GLOW_BIT));
        assert!(sign_text_glows(SIGN_GLOW_BIT | 16));
        assert!(sign_text_glows(SIGN_GLOW_BIT | SIGN_WAX_BIT | 16));
        assert!(!sign_text_glows(SIGN_GLOW_BIT | 17));
        assert!(!sign_text_glows(0x80 | SIGN_GLOW_BIT | 15));
    }

    #[test]
    fn diffuse_reversed_is_bedrock_legacy_order_except_white() {
        // Bedrock legacy dye ids are the exact reverse of the
        // Horizon order (black 0 .. white 15), so reversing the
        // diffuse table must land black first and white last;
        // horizon-items' firework BEDROCK_DYE_RGB restates this
        // reversed row for star customColor but with catalog
        // white 0xF0F0F0, not diffuse white 0xF9FFFE — pin both
        // so neither white is ever "harmonised" into the other.
        let legacy: Vec<u32> = DYE_DIFFUSE_COLORS
            .iter()
            .rev()
            .map(|(_, rgb)| *rgb)
            .collect();
        assert_eq!(legacy[0], 0x1D1D21); // black, legacy id 0
        assert_eq!(legacy[4], 0x3C44AA); // blue, legacy id 4
        assert_eq!(legacy[15], 0xF9FFFE); // diffuse white
        assert_ne!(legacy[15], 0xF0F0F0); // catalog/firework white
        // Every dyed sign wire colour is opaque and distinct
        // per dye id; only undyed aliases black dye.
        let mut seen = std::collections::HashSet::new();
        for dye_id in 0..16u8 {
            let argb = sign_text_argb(dye_id + 1);
            assert_eq!(argb as u32 >> 24, 0xFF);
            assert!(seen.insert(argb), "dye {dye_id}");
            // Wax+glow packing never changes the wire colour.
            let packed = sign_stored_with_wax(
                sign_stored_with_glow(dye_id + 1, true));
            assert_eq!(sign_text_argb(packed), argb);
            assert!(sign_is_waxed(packed) && sign_text_glows(packed));
        }
        assert_eq!(sign_text_argb(0), sign_text_argb(16));
    }

    #[test]
    fn dye_name_dispatch_matches_both_tables_and_refuses_near_misses() {
        // The name-to-dye-id dispatch behind both tables: every
        // row name must land on its own row in the text table
        // and on the same-index row in the diffuse table, so a
        // dispatch arm drifting from the table order (the risk
        // the old linear scan did not have) fails here.
        for (dye_id, (name, rgb)) in DYE_TEXT_COLORS.iter().enumerate() {
            assert_eq!(dye_text_rgb_by_name(name), Some(*rgb), "{name}");
            assert_eq!(DYE_DIFFUSE_COLORS[dye_id].0, *name);
            assert_eq!(dye_diffuse_rgb_by_name(name),
                Some(DYE_DIFFUSE_COLORS[dye_id].1), "{name}");
        }
        // Near misses refuse in both tables: prefixes of the
        // two `light_*` names, item-id and British spellings,
        // case and surrounding-space variants, and the empty
        // name are not dye names, however close the dispatch
        // match arms sit to them.
        for name in [
            "",
            "light",
            "light_",
            "light-blue",
            "lightblue",
            "red_dye",
            "black_dye",
            "white_dye",
            "grey",
            "Gray",
            "GRAY",
            " gray",
            "gray ",
        ] {
            assert_eq!(dye_text_rgb_by_name(name), None, "{name:?}");
            assert_eq!(dye_diffuse_rgb_by_name(name), None, "{name:?}");
        }
    }

    #[test]
    fn dye_mixing_rescales_brightness_not_plain_average() {
        // DyedItemColor.applyDyes: channel averages rescaled
        // by average-max / max-average, truncated. Pure red +
        // pure blue is full magenta, where the deleted plain
        // average in block_tick gave 0x7F007F.
        assert_eq!(mix_dye_colors(&[0xFF0000, 0x0000FF]),
            Some(0xFF00FF));
        // Red dye + blue dye (texture-diffuse colours, the
        // inputs applyDyes reads) is the known 0xAD5398.
        let red = dye_diffuse_rgb_by_name("red").unwrap();
        let blue = dye_diffuse_rgb_by_name("blue").unwrap();
        assert_eq!(mix_dye_colors(&[red, blue]), Some(0xAD5398));
        // Order never matters for a single mix step, and a
        // repeated dye weights the mix toward itself.
        assert_eq!(mix_dye_colors(&[blue, red]), Some(0xAD5398));
        assert_eq!(mix_dye_colors(&[red, red, blue]),
            mix_dye_colors(&[blue, red, red]));
        // One dye is itself; black stays black (no 0/0 gain);
        // white + black diffuse rescale to 0x8B8E90, brighter
        // than the plain average 0x8B8E8F in blue only.
        assert_eq!(mix_dye_colors(&[red]), Some(red));
        assert_eq!(mix_dye_colors(&[0, 0]), Some(0));
        let white = dye_diffuse_rgb_by_name("white").unwrap();
        let black = dye_diffuse_rgb_by_name("black").unwrap();
        assert_eq!(mix_dye_colors(&[white, black]),
            Some(0x8B8E90));
        // No inputs refuse; alpha bits are not a channel.
        assert_eq!(mix_dye_colors(&[]), None);
        assert_eq!(mix_dye_colors(&[0xFFFF0000]), Some(0xFF0000));
        // Java's int running totals wrap: 8,421,505 white
        // inputs total 2,147,483,775 per channel, past
        // i32::MAX, so each average reads -254 and the signed
        // ARGB packing bleeds to 0xFFFF02. An exact wider
        // average returned white here instead.
        let many_white = vec![0xFFFFFF; 8_421_505];
        assert_eq!(mix_dye_colors(&many_white), Some(0xFFFF02));
        // Same wrap with a pure primary: the averages are
        // (-254, 0, 0), so the brightest averaged channel is
        // 0 while the average-max is negative. Java has no
        // zero-max guard: the lit channel's rescale divides
        // by 0 to +inf, its `(int)` cast saturates to
        // `i32::MAX`, the dark channels read NaN -> 0, and
        // the wrapping ARGB packing bleeds the saturated
        // channel upward (red reads pure red, green
        // `0xFFFF00`, blue `0xFFFFFF`). A `max_avg == 0`
        // early return read every one of these as black.
        drop(many_white);
        let mut many = vec![0xFF0000; 8_421_505];
        assert_eq!(mix_dye_colors(&many), Some(0xFF0000));
        many.fill(0x00FF00);
        assert_eq!(mix_dye_colors(&many), Some(0xFFFF00));
        many.fill(0x0000FF);
        assert_eq!(mix_dye_colors(&many), Some(0xFFFFFF));
    }

    #[test]
    fn dye_mixing_one_to_four_colour_fast_paths_match_general_oracle(
    ) {
        // Regression for the one-/two-/three-/four-colour
        // fast paths (the cauldron caller mixes exactly
        // two; one dye on undyed leather is one; a dyed
        // piece plus two or three dyes is three or four):
        // all must read exactly as
        // the general loop did, so the oracle below restates
        // that loop from the inputs alone — wrapping int
        // totals, int division by the count, float rescale
        // by average-max / max-average, signed packing —
        // with no fast path in it. A fast arm drifting (a
        // rounded instead of truncating pair/triple average,
        // alpha leaking into a channel, black's 0/0 reading
        // non-zero) fails here.
        let general = |colors: &[u32]| -> Option<u32> {
            if colors.is_empty() {
                return None;
            }
            let count = colors.len() as i32;
            let (mut tr, mut tg, mut tb, mut tm) =
                (0i32, 0i32, 0i32, 0i32);
            for &rgb in colors {
                let (r, g, b) = (
                    ((rgb >> 16) & 0xFF) as i32,
                    ((rgb >> 8) & 0xFF) as i32,
                    (rgb & 0xFF) as i32,
                );
                tr = tr.wrapping_add(r);
                tg = tg.wrapping_add(g);
                tb = tb.wrapping_add(b);
                tm = tm.wrapping_add(r.max(g).max(b));
            }
            let avg = [tr / count, tg / count, tb / count];
            let avg_max = tm as f32 / count as f32;
            let max_avg = avg[0].max(avg[1]).max(avg[2]) as f32;
            let channel =
                |avg: i32| (avg as f32 * avg_max / max_avg) as i32;
            let (r, g, b) = (
                channel(avg[0]),
                channel(avg[1]),
                channel(avg[2]),
            );
            Some(
                ((r.wrapping_shl(16) | g.wrapping_shl(8) | b)
                    as u32)
                    & 0x00FF_FFFF,
            )
        };
        // One colour is itself, alpha stripped, black
        // included: every channel value in every position,
        // every grey, and alpha-carrying shapes.
        for value in 0..=255u32 {
            for rgb in [
                value << 16,
                value << 8,
                value,
                value * 0x01_0101,
                0xFF00_0000 | (value << 16) | 0x00_3412,
            ] {
                assert_eq!(
                    mix_dye_colors(&[rgb]),
                    general(&[rgb]),
                    "single {rgb:#010x}"
                );
                assert_eq!(
                    mix_dye_colors(&[rgb]),
                    Some(rgb & 0x00FF_FFFF),
                    "single {rgb:#010x}"
                );
            }
        }
        // Two colours: every diffuse dye pair (the real
        // inputs), the black/white/primary corners, odd
        // channel sums that pin truncating pair averages,
        // and pseudo-random pairs with alpha bits set.
        for (_, first) in DYE_DIFFUSE_COLORS {
            for (_, second) in DYE_DIFFUSE_COLORS {
                assert_eq!(
                    mix_dye_colors(&[first, second]),
                    general(&[first, second]),
                    "pair {first:#08x} {second:#08x}"
                );
            }
        }
        for pair in [
            [0, 0],
            [0xFF_FFFF, 0xFF_FFFF],
            [0xFF_0000, 0x00_FF00],
            [0x00_0001, 0x00_0000],
            [0x01_0203, 0x04_0506],
            [0xFFFF_0000, 0xFF00_00FF],
            [0x0000_0000, 0xFFFF_FFFF],
        ] {
            assert_eq!(
                mix_dye_colors(&pair),
                general(&pair),
                "pair {pair:#010x?}"
            );
        }
        let mut bits = 0x8765_4321u32;
        for _ in 0..20_000 {
            bits = bits
                .wrapping_mul(1_664_525)
                .wrapping_add(1_013_904_223);
            let first = bits;
            bits = bits
                .wrapping_mul(1_664_525)
                .wrapping_add(1_013_904_223);
            let pair = [first, bits];
            assert_eq!(
                mix_dye_colors(&pair),
                general(&pair),
                "pair {pair:#010x?}"
            );
        }
        // Three colours: every diffuse dye triple (a dyed
        // piece plus two dyes, in every order), the
        // black/white/primary corners, odd channel sums
        // that pin truncating triple averages, and
        // pseudo-random triples with alpha bits set.
        for (_, first) in DYE_DIFFUSE_COLORS {
            for (_, second) in DYE_DIFFUSE_COLORS {
                for (_, third) in DYE_DIFFUSE_COLORS {
                    assert_eq!(
                        mix_dye_colors(&[first, second, third]),
                        general(&[first, second, third]),
                        "triple {first:#08x} {second:#08x} \
                         {third:#08x}"
                    );
                }
            }
        }
        for triple in [
            [0, 0, 0],
            [0xFF_FFFF, 0xFF_FFFF, 0xFF_FFFF],
            [0xFF_0000, 0x00_FF00, 0x00_00FF],
            [0x00_0001, 0x00_0000, 0x00_0000],
            [0x01_0203, 0x04_0506, 0x07_0809],
            [0xFFFF_0000, 0xFF00_FF00, 0xFF00_00FF],
            [0x0000_0000, 0xFFFF_FFFF, 0x8080_8080],
        ] {
            assert_eq!(
                mix_dye_colors(&triple),
                general(&triple),
                "triple {triple:#010x?}"
            );
        }
        let mut bits = 0x1357_9BDFu32;
        for _ in 0..20_000 {
            let mut triple = [0u32; 3];
            for slot in &mut triple {
                bits = bits
                    .wrapping_mul(1_664_525)
                    .wrapping_add(1_013_904_223);
                *slot = bits;
            }
            assert_eq!(
                mix_dye_colors(&triple),
                general(&triple),
                "triple {triple:#010x?}"
            );
        }
        // Four colours: every diffuse dye quadruple (a
        // dyed piece plus three dyes, in every order), the
        // black/white/primary corners, odd channel sums
        // that pin truncating quadruple averages, and
        // pseudo-random quadruples with alpha bits set.
        for (_, first) in DYE_DIFFUSE_COLORS {
            for (_, second) in DYE_DIFFUSE_COLORS {
                for (_, third) in DYE_DIFFUSE_COLORS {
                    for (_, fourth) in DYE_DIFFUSE_COLORS {
                        assert_eq!(
                            mix_dye_colors(
                                &[first, second, third, fourth]
                            ),
                            general(
                                &[first, second, third, fourth]
                            ),
                            "quad {first:#08x} {second:#08x} \
                             {third:#08x} {fourth:#08x}"
                        );
                    }
                }
            }
        }
        for quad in [
            [0, 0, 0, 0],
            [0xFF_FFFF, 0xFF_FFFF, 0xFF_FFFF, 0xFF_FFFF],
            [0xFF_0000, 0x00_FF00, 0x00_00FF, 0xFF_FFFF],
            [0x00_0001, 0x00_0000, 0x00_0000, 0x00_0000],
            [0x01_0203, 0x04_0506, 0x07_0809, 0x0A_0B0C],
            [0xFFFF_0000, 0xFF00_FF00, 0xFF00_00FF, 0x1234_5678],
            [0x0000_0000, 0xFFFF_FFFF, 0x8080_8080, 0x0101_0101],
        ] {
            assert_eq!(
                mix_dye_colors(&quad),
                general(&quad),
                "quad {quad:#010x?}"
            );
        }
        let mut bits = 0x2468_ACE0u32;
        for _ in 0..20_000 {
            let mut quad = [0u32; 4];
            for slot in &mut quad {
                bits = bits
                    .wrapping_mul(1_664_525)
                    .wrapping_add(1_013_904_223);
                *slot = bits;
            }
            assert_eq!(
                mix_dye_colors(&quad),
                general(&quad),
                "quad {quad:#010x?}"
            );
        }
    }

    #[test]
    fn hsv_channels_floor_and_mask_through_as_8bit_channel() {
        assert_eq!(hsv_to_argb(0.0, 1.0, 1.0, 255), 0xFFFF_0000);
        assert_eq!(hsv_to_argb(1.0 / 3.0, 1.0, 1.0, 0), 0x0000_FF00);
        // Alpha is masked by ARGB.color, not clamped.
        assert_eq!(hsv_to_argb(0.0, 1.0, 1.0, 0x1FF), 0xFFFF_0000);
        // Saturation 2 makes the off channels -1.0:
        // floor(-255) & 255 = 1 (truncation/clamping gave 0).
        assert_eq!(hsv_to_argb(0.0, 2.0, 1.0, 255), 0xFFFF_0101);
        // Value 2 makes the peak channel 2.0:
        // floor(510) & 255 = 254 (clamping gave 255).
        assert_eq!(hsv_to_argb(0.0, 1.0, 2.0, 255), 0xFFFE_0000);
        // A small negative hue keeps sector 0 with a negative
        // fraction, so green is -0.6: floor(-153) & 255 = 103.
        assert_eq!(hsv_to_argb(-0.1, 1.0, 1.0, 255), 0xFFFF_6700);
        // NaN hue: Java's `(int) (hue * 6.0F)` saturating cast reads
        // NaN as sector 0, so red is still `value` (255) and blue is
        // `p` (0); only the fraction-derived green channel is NaN
        // and reads as 0 through `as_8bit_channel`.
        assert_eq!(hsv_to_argb(f32::NAN, 1.0, 1.0, 255), 0xFFFF_0000);
    }

    #[test]
    fn hsv_sectors_three_to_five_and_hue_one_java_fraction() {
        // Sectors 3/4/5 were uncovered (existing tests reach
        // 0 and 2): exact binary hues keep the fraction exact,
        // so cyan (hue 1/2), half-red blue (3/4, red channel
        // floors 127.5 to 127) and three-quarter-blue magenta
        // (7/8, blue floors 191.25 to 191) pin the channel
        // rotation of `Mth.hsvToArgb`'s switch arms.
        assert_eq!(hsv_to_argb(0.5, 1.0, 1.0, 255), 0xFF00_FFFF);
        assert_eq!(hsv_to_argb(0.75, 1.0, 1.0, 255), 0xFF7F_00FF);
        assert_eq!(hsv_to_argb(0.875, 1.0, 1.0, 255), 0xFFFF_00BF);
        // Hue exactly 1 is not red in Java: the sector wraps
        // (`(int) 6.0F % 6 == 0`) but the fraction does not
        // (`6.0F - 0`), so green is `t == 6.0` and masks to
        // floor(1530) & 255 = 250, not the 0 a fraction-first
        // (`hue * 6 - floor(hue * 6)`) rewrite would give.
        // Callers keep hue below 1; this pins parity so the
        // quirk is never silently "fixed" away from Horizon.
        assert_eq!(hsv_to_argb(1.0, 1.0, 1.0, 255), 0xFFFF_FA00);
    }

    #[test]
    fn hsv_single_q_or_t_matches_both_computed_oracle() {
        // Regression for computing only the sector's own
        // `q`/`t` (even sectors `t`, odd sectors `q`): the
        // oracle restates Java's shape with both computed
        // and the sector switch picking between them, so a
        // parity arm drifting (or an algebraic rewrite of
        // the kept expression changing its rounding) fails
        // here. The sweep crosses every sector repeatedly,
        // past hue 1 where the fraction stops wrapping,
        // with out-of-range saturation/value shapes whose
        // channels floor and mask instead of clamping.
        let oracle = |hue: f32, saturation: f32, value: f32| {
            let scaled_hue = hue * 6.0;
            let h = scaled_hue as i32 % 6;
            let f = scaled_hue - h as f32;
            let p = value * (1.0 - saturation);
            let q = value * (1.0 - f * saturation);
            let t = value * (1.0 - (1.0 - f) * saturation);
            let (r, g, b) = match h {
                0 => (value, t, p),
                1 => (q, value, p),
                2 => (p, value, t),
                3 => (p, q, value),
                4 => (t, p, value),
                5 => (value, p, q),
                _ => panic!("invalid HSV hue"),
            };
            let c = |v: f32| as_8bit_channel(v) as u32;
            0xFF00_0000 | c(r) << 16 | c(g) << 8 | c(b)
        };
        for step in -16..=194 {
            let hue = step as f32 / 97.0;
            for saturation in [0.0, 0.25, 0.5, 1.0, 2.0, -0.5] {
                for value in [0.0, 0.5, 1.0, 2.0] {
                    assert_eq!(
                        hsv_to_argb(hue, saturation, value, 255),
                        oracle(hue, saturation, value),
                        "hue {hue} sat {saturation} val {value}"
                    );
                }
            }
        }
        // Non-finite hues land on a sector through the
        // saturating cast (NaN sector 0, +inf sector 1) and
        // must read through the same kept expression.
        for hue in [f32::NAN, f32::INFINITY] {
            for saturation in [0.0, 1.0] {
                assert_eq!(
                    hsv_to_argb(hue, saturation, 1.0, 255),
                    oracle(hue, saturation, 1.0),
                    "hue {hue} sat {saturation}"
                );
            }
        }
    }

    #[test]
    fn hsv_in_range_sector_boundaries_skip_modulo_unchanged() {
        // Regression for truncating scaled hues in [0, 6)
        // straight to their sector instead of `% 6`: the
        // sector edges inside the range, the last hue
        // below 1 (scaled 5.9999995, sector 5 with the
        // fraction just under 1, so blue floors to 0 and
        // it reads red — a sector-0 slip would read the
        // fraction as green instead), and hue exactly 1
        // just outside it (scaled 6 keeps the modulo and
        // the unwrapped fraction, pinned above) must all
        // read as Java's cast-then-modulo shape did.
        assert_eq!(hsv_to_argb(0.0, 1.0, 1.0, 255), 0xFFFF_0000);
        assert_eq!(hsv_to_argb(1.0 / 6.0, 1.0, 1.0, 255),
            0xFFFF_FF00);
        assert_eq!(hsv_to_argb(5.0 / 6.0, 1.0, 1.0, 255),
            0xFFFF_00FF);
        let below_one = f32::from_bits(1.0f32.to_bits() - 1);
        assert_eq!(hsv_to_argb(below_one, 1.0, 1.0, 255),
            0xFFFF_0000);
        assert_eq!(hsv_to_argb(1.0, 1.0, 1.0, 255), 0xFFFF_FA00);
        // Negative zero is in range and reads sector 0
        // with a -0.0 fraction, exactly as the modulo did.
        assert_eq!(hsv_to_argb(-0.0, 1.0, 1.0, 255), 0xFFFF_0000);
    }

    #[test]
    #[should_panic(expected = "invalid HSV hue")]
    fn hsv_sector_outside_zero_to_five_panics_like_java() {
        // Java's switch default throws for a negative sector
        // (hue -0.2 -> (int) -1.2 % 6 == -1); the only caller
        // (damage_bar, hue = health / 3 in 0..=1/3) never
        // reaches it, so this pins parity, not a live path.
        let _ = hsv_to_argb(-0.2, 1.0, 1.0, 255);
    }

    #[test]
    fn byte_channel_round_trip_masks_like_java() {
        // `from8BitChannel(as8BitChannel(v))` (horizon-world weather
        // byte channels): in-range values quantise down, out-of-range
        // values mask instead of escaping 0..=1 as a floor-only copy did.
        assert_eq!(as_8bit_channel(0.48), 122);
        assert_eq!(as_8bit_channel(1.0), 255);
        assert_eq!(as_8bit_channel(2.0), 254);
        assert_eq!(as_8bit_channel(-0.001), 255);
        assert_eq!(as_8bit_channel(f32::NAN), 0);
        // Below `i32::MIN / 255` Java's `Mth.floor` wraps
        // `i32::MIN - 1` to `i32::MAX`, masking to 255; a
        // saturating floor read these channels as 0.
        assert_eq!(as_8bit_channel(-1.0e30), 255);
        assert_eq!(as_8bit_channel(f32::NEG_INFINITY), 255);
        // The wrap boundary itself, in float-product terms:
        // -8421505.0 * 255.0F rounds to exactly `i32::MIN` as
        // an f32, so Java's floor returns `i32::MIN` (the
        // `value < i` step does not fire) and masks to 0 --
        // widening the channel to double before multiplying
        // would floor the exact -2147483775 instead and mask
        // to 129. One channel step lower the float product
        // is the next f32 below `i32::MIN`, the wrap fires,
        // and the mask is 255; a `<=` boundary check would
        // wrongly give 255 for the first case too.
        assert_eq!(as_8bit_channel(-8421505.0), 0);
        assert_eq!(as_8bit_channel(-8421506.0), 255);
        // The positive saturation boundary mirrors it:
        // 8421504.0 * 255.0F is exactly 2147483520.0F, inside
        // the int range, masking to 128; one step up the float
        // product rounds to 2147483648.0F, past i32::MAX, so
        // Java's saturating cast reads i32::MAX and masks to
        // 255 (the `value < i` step does not fire: (float)
        // i32::MAX is that same 2147483648.0F).
        assert_eq!(as_8bit_channel(8421504.0), 128);
        assert_eq!(as_8bit_channel(8421505.0), 255);
        // The branchless float floor must agree with the
        // widened-double Java floor it replaces on every shape
        // of channel: a dense sweep across and past 0..=1, the
        // saturation boundaries, the non-finite ends, and
        // pseudo-random bit patterns across all exponents. The
        // oracle is that double floor written out (saturating
        // cast, step down, wrap below i32::MIN), not the
        // function under test.
        let java_floor_masked = |channel: f32| {
            let product = f64::from(channel * 255.0);
            let truncated = product as i32;
            if product < f64::from(truncated) {
                truncated.wrapping_sub(1) & 255
            } else {
                truncated & 255
            }
        };
        for step in -3000..=3000 {
            let channel = step as f32 / 1000.0;
            assert_eq!(as_8bit_channel(channel),
                java_floor_masked(channel), "channel {channel}");
        }
        for channel in [
            f32::NAN, f32::INFINITY, f32::NEG_INFINITY,
            1.0e30, -1.0e30, f32::MAX, f32::MIN,
            8421504.0, 8421505.0, -8421505.0, -8421506.0,
            -f32::MIN_POSITIVE, f32::MIN_POSITIVE,
        ] {
            assert_eq!(as_8bit_channel(channel),
                java_floor_masked(channel), "channel {channel}");
        }
        let mut bits = 0x1234_5678u32;
        for _ in 0..100_000 {
            bits = bits.wrapping_mul(1_664_525)
                .wrapping_add(1_013_904_223);
            let channel = f32::from_bits(bits);
            assert_eq!(as_8bit_channel(channel),
                java_floor_masked(channel), "bits {bits:#x}");
        }
    }

    #[test]
    fn as_8bit_channel_packs_biome_rgb_vec3_like_decode_color() {
        // Regression: horizon-world biome-effects
        // `decode_color`'s production `[r, g, b]` arm packs
        // exactly these channels through this helper; when
        // the helper was `test-support`-gated that arm
        // refused in production and only this test shape
        // passed. The channels are the biome fog colour
        // `0xC0D8FF` as floats, so the packed result must
        // agree with the integer/`#RRGGBB` arms.
        let [red, green, blue] =
            [0.7529412_f32, 0.84705883, 1.0].map(as_8bit_channel);
        assert_eq!((red << 16) | (green << 8) | blue, 0xC0_D8FF);
        // Out-of-range channels floor and mask, never clamp:
        // 2.0 -> 254, -0.001 -> 255, 0.5 -> 127.
        let [red, green, blue] =
            [2.0_f32, -0.001, 0.5].map(as_8bit_channel);
        assert_eq!((red << 16) | (green << 8) | blue, 0xFE_FF7F);
    }

    fn floats(channels: [f32; 3]) -> Tag {
        Tag::List(channels.map(|n| Tag::Float(n.to_bits())).into())
    }

    #[test]
    fn vector_channels_use_mth_floor_then_mask_not_clamp_or_truncate() {
        // 1.0 -> 255, 0.5 -> floor(127.5) = 127, 0.0 -> 0.
        assert_eq!(
            rgb_color_from_tag(&floats([1.0, 0.5, 0.0])),
            Some(0xFFFF_7F00u32 as i32)
        );
        // Negative fractions floor away from zero before masking:
        // -0.001 -> -1 & 255 = 255 (truncation would give 0),
        // -1.0 -> -255 & 255 = 1, and 2.0 -> 510 & 255 = 254
        // (clamping would give 0 and 255 instead).
        assert_eq!(
            rgb_color_from_tag(&floats([-0.001, -1.0, 2.0])),
            Some(0xFFFF_01FEu32 as i32)
        );
        // Even a tiny negative channel floors to -1, never truncates to 0.
        assert_eq!(
            rgb_color_from_tag(&floats([-f32::MIN_POSITIVE, 0.0, 0.0])),
            Some(0xFFFF_0000u32 as i32)
        );
    }

    #[test]
    fn mth_floor_widens_the_float_product_not_the_channel() {
        // This channel's exact product is 480.99998..., but Java's
        // `channel * 255.0F` float multiplication rounds it to 481.0F,
        // and `Mth.floor(float)` floors that widened float: 481 & 255
        // = 225. Widening the channel to `double` before multiplying
        // would floor 480.99998... to 480 & 255 = 224 instead.
        let channel = f32::from_bits(0x3FF1_7171);
        assert_eq!(
            rgb_color_from_tag(&floats([channel, 0.0, 0.0])),
            Some(0xFFE1_0000u32 as i32)
        );
    }

    #[test]
    fn mth_floor_saturates_like_the_java_cast() {
        // NaN -> 0, +inf/huge -> i32::MAX & 255 = 255, and
        // -inf/huge-negative -> 255 too: Java's `Mth.floor`
        // wraps `i32::MIN - 1` to `i32::MAX` below the `int`
        // range instead of saturating at `i32::MIN & 255 = 0`.
        assert_eq!(
            rgb_color_from_tag(&floats([f32::NAN, f32::INFINITY, f32::NEG_INFINITY])),
            Some(0xFF00_FFFFu32 as i32)
        );
        assert_eq!(
            rgb_color_from_tag(&floats([1.0e30, -1.0e30, f32::MAX])),
            Some(0xFFFF_FFFFu32 as i32)
        );
    }

    #[test]
    fn boxed_numbers_keep_all_bits_and_scalar_floats_truncate() {
        assert_eq!(rgb_color_from_tag(&Tag::Int(-1)), Some(-1));
        assert_eq!(rgb_color_from_tag(&Tag::Long(0x1_0000_0001)), Some(1));
        // A scalar is a plain Java cast, not `Mth.floor`: -1.9 -> -1.
        assert_eq!(
            rgb_color_from_tag(&Tag::Float((-1.9f32).to_bits())),
            Some(-1)
        );
        assert_eq!(
            rgb_color_from_tag(&Tag::Double((-1.9f64).to_bits())),
            Some(-1)
        );
    }

    #[test]
    fn array_channels_and_rejected_shapes() {
        // ByteArray bytes are signed: 255/128 read as -1/-128, giving
        // -255 & 255 = 1 and -32640 & 255 = 128.
        assert_eq!(
            rgb_color_from_tag(&Tag::ByteArray(vec![255, 128, 0])),
            Some(0xFF01_8000u32 as i32)
        );
        assert_eq!(
            rgb_color_from_tag(&Tag::IntArray(vec![1, 0, -1])),
            Some(0xFFFF_0001u32 as i32)
        );
        assert_eq!(
            rgb_color_from_tag(&Tag::List(vec![
                Tag::Double(0.5f64.to_bits()),
                Tag::Int(1),
                Tag::Byte(0),
            ])),
            Some(0xFF7F_FF00u32 as i32)
        );
        assert_eq!(
            rgb_color_from_tag(&floats([0.0, 0.0, 0.0])),
            Some(0xFF00_0000u32 as i32)
        );
        assert_eq!(
            rgb_color_from_tag(&Tag::List(vec![Tag::Int(1), Tag::Int(2)])),
            None
        );
        assert_eq!(
            rgb_color_from_tag(&Tag::List(vec![Tag::Int(1), Tag::End, Tag::Int(3)])),
            None
        );
        assert_eq!(rgb_color_from_tag(&Tag::End), None);
    }
}
