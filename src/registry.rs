//! Complete Bedrock 1.21.50 block/item/entity registry (lane N audit).
//! Data extracted verbatim from server.py embedded blobs
//! (PocketMine BedrockData 2.15.0+bedrock-1.21.50): 1253 blocks,
//! 15162 canonical states, 1789 items, 129 actor identifiers.
//! Hashes precomputed in parallel.
//!
//! Bedrock<->Horizon (Java-shaped) translation lives here, next to
//! the data it is validated against (lane9): name mapping for
//! block/item/entity, full block-STATE translation both ways
//! (`bedrock_block_state_to_horizon` / `bedrock_runtime_to_horizon`
//! / `horizon_block_state_to_bedrock`, e.g. Bedrock `lit_furnace`
//! <-> Java `furnace[lit=true]`, `*_double_slab` <-> slab
//! `type=double`, `weirdo_direction` <-> `facing`), aux/meta item
//! resolution (`bedrock_item_aux_to_horizon` /
//! `horizon_item_to_bedrock_aux`, over the `AUX_FAMILIES` table:
//! every `AUX_DEPENDENT` family resolves by aux except the
//! documented refusals -- `spawn_egg` (aux is a legacy entity
//! numeric id), `standing_banner`/`wall_banner` (aux is rotation/
//! facing, colour is block-entity data) and the Bedrock-only
//! `hard_stained_glass*`) and entity spawn-egg crosswalk.
//! Every forward mapping first checks the Bedrock id really exists
//! in `data/`; every reverse mapping checks the Bedrock target
//! exists and the resulting state is a canonical registered state
//! (strict: no silent default/drop fallback like
//! `structures::java_to_bedrock`'s template snap). Aux-dependent
//! legacy ids without aux, and Bedrock-only ids (education /
//! chemistry / `element_*` / `hard_*` / border / deny / ...), map
//! to `None` instead of a guessed variant. Java-only properties
//! Bedrock cannot represent (`waterlogged`, leaf `distance`, stair
//! `shape`, chest `type`, ...) are dropped on the way in and not
//! invented on the way out; Bedrock-only states (`update_bit`,
//! `deprecated`, ...) likewise. `src/horizon_adapter.rs` delegates
//! its name/aux/state/POI mapping onto these functions (no tables
//! of its own); `src/structures.rs` likewise delegates to this
//! strict translator first (mushroom faces included, via the
//! shared `pub(crate)` helpers below) and keeps only a lenient
//! template snap for the entries the strict path refuses
//! (aux-colour bed/banner, malformed/unmappable templates).
//!
//! Aux-order provenance warning: the aux resolution above is
//! mechanical, NOT verified vanilla. `AUX_ORDER_VERIFIED` is
//! `false`: the embedded data has no aux column, and most
//! orders are still only pinned against themselves by tests.
//! `docs/AUX_ORDER_EVIDENCE.md` (BDS 1.21.50.10 behavior packs)
//! sourced part of the table and contradicted specific
//! entries; those sourced contradictions are fixed here
//! (prismarine/slab swaps, reversed `banner`/`dye` colour aux
//! plus dye 16..=19, smooth quartz/sandstone/red-sandstone
//! aux 3), but uncovered/inferred slots remain, `bed`/`concrete`
//! colour application is unproven, and two entries are
//! declared guesses (`AUX_UNVERIFIED_GUESSES`: `banner_pattern`
//! aux 8/9 = flow/guster). Do not quote aux resolution as
//! vanilla-correct, and do not flip `AUX_ORDER_VERIFIED`, until
//! an external aux source or EXBY's phone test (creative menu /
//! legacy item behaviour) confirms the orders.
//!
//! Direction conventions (BH translator-fix; all three translators
//! -- this file, `block_tick`, `structures` -- now agree):
//! * Torch: Bedrock `torch_facing_direction` is the lean, i.e. the
//!   way the torch points away from its support (support is the
//!   opposite cell; `structures::attachment_offsets` and the
//!   placement code in `server.rs`, where the clicked face becomes
//!   the value verbatim). Java wall-torch `facing` is that same
//!   lean, so it crosses DIRECT, never inverted.
//! * Diode (repeater/comparator): Bedrock
//!   `minecraft:cardinal_direction` is the OUTPUT side (placement
//!   stores the placer's look direction, signal flows away from
//!   the placer; `redstone::diode_output_dir`). Java `facing` is
//!   the INPUT side (Horizon `diode_input_signal` reads the cell
//!   at `rel(pos, facing)`), so diode facing crosses INVERTED.
//!   Every other `cardinal_direction` block (chest, furnace, ...)
//!   is a front direction in both editions and crosses direct.
//! * Head/skull floor rotation: Java `rotation` 0=south, 4=west,
//!   8=north, 12=east; Bedrock `facing_direction` is that same
//!   cardinal (2=north, 3=south, 4=west, 5=east). Reverse floor
//!   heads accept only multiples of 4; other rotations are
//!   `None`, never snapped to a cardinal.
//! * Coral wall fan: Bedrock `coral_direction` is NOT the
//!   generic `direction` table (0=south,1=west,2=north,3=east);
//!   it is 0=west,1=east,2=north,3=south (metadata bits
//!   0x4/0x8 over the hang-type/dead bits). Routing it through
//!   `direction_name`/`direction_of` kept only north correct
//!   and rotated the other three facings. The floor fan's
//!   `coral_fan_direction` (east-west vs north-south plane)
//!   has no Java property and is dropped forward.
//! * Huge mushroom: Bedrock `huge_mushroom_bits` is the legacy
//!   0..=15 texture-pattern enum, NOT a 6-bit face mask (unlike
//!   `multi_face_direction_bits`); see `huge_mushroom_pattern`.
//!   Java face booleans map to the nearest pattern for the block
//!   kind (cap 0/1..=9/14, stem 0/10/15), missing faces default
//!   to Java's `true`, and a bare block keeps the Bedrock default
//!   (14 cap / 15 stem). Forward, a pattern expands to its faces
//!   (11..=13 are pore placeholders, all faces false), so
//!   cross-kind patterns (e.g. cap block at 10/15) collapse to
//!   the nearest same-kind pattern on the way back.
//! * Java-valid property names only, both ways: pink petals
//!   `growth` is `flower_amount` (growth+1, saturating at 4 for
//!   the unreachable Bedrock growth 4..=7), never `age`; plain
//!   pressure plates carry `powered` (signal > 0) while only
//!   weighted plates (and wire/daylight detector) carry `power`;
//!   daylight `power` crosses both ways via `redstone_signal`;
//!   jigsaw `facing_direction`+`rotation` is Java `orientation`
//!   (front_top; horizontal fronts are `*_up` and their Bedrock
//!   rotation is unrepresentable, vertical fronts encode the top
//!   cardinal as `rotation` 0=south,1=west,2=north,3=east);
//!   ceiling hanging signs carry `attached`+`rotation` and no
//!   `facing`, wall hanging signs only `facing`; tripwire
//!   `suspended_bit` is Bedrock-only and dropped forward.
//!   Reverse, Java properties Bedrock cannot carry at all --
//!   `power` on target/sculk (calibrated) sensor, `powered` on
//!   note block -- are strict `None`, not accepted-and-dropped
//!   (likewise tripwire `suspended`, jigsaw `facing`/`rotation`,
//!   pink-petals `age`/`segment_amount`, a dripstone
//!   `vertical_direction` with no `thickness`, `level` on
//!   the plain (empty) `cauldron` -- only the filled forms
//!   carry it -- and `age` on `kelp_plant`, which only the
//!   head `kelp` carries).
//!
//! Strictness conventions (which API forgives, which does not):
//! * Strict, `None` on anything unrepresentable -- never a silent
//!   default, coercion or dropped property beyond the documented
//!   Java-only drops: `state_index`, `runtime_id_strict`,
//!   `bedrock_block_state_to_horizon`, `bedrock_runtime_to_horizon`,
//!   `horizon_block_state_to_bedrock`, the name/aux/entity maps and
//!   `HorizonBlockState::parse`. Duplicate state keys/properties
//!   are malformed, not last-one-wins. In reverse translation a
//!   *missing* property default-fills (partial template states
//!   translate), but a *present* property must be representable,
//!   in range, and must not contradict state the resolved Bedrock
//!   name already carries (`powered_repeater[powered=false]`,
//!   `oak_double_slab[type=top]`, `lit_furnace[lit=false]`).
//!   Suffix/prefix families whose Bedrock target cannot
//!   validate the input by existence (Java boat/raft ids ->
//!   generic actor, `potted_*` -> `flower_pot`, Java
//!   `*_sign` -> `*_standing_sign`, where the suffix alone
//!   admitted the hybrid `darkoak_sign`; the `*_wall_sign`
//!   family is exact the same way -- identity for the ten
//!   woods Bedrock spells identically, `unrenamed` for
//!   `oak_wall_sign`/`dark_oak_wall_sign`, existence-checked
//!   either way; the Java wall variants Bedrock folds into
//!   one block -- `*_wall_hanging_sign` (twelve woods) and
//!   `*_wall_head`/`*_wall_skull` (seven heads) -- likewise
//!   resolve name- and state-wise only through the exact
//!   `wall_variant_bedrock` list, never the suffix alone, so
//!   hybrids like `darkoak_wall_hanging_sign` or
//!   `creeper_wall_skull` are `None`, there is no wall-variant
//!   item form on any item path, and a bare wall variant
//!   default-fills Java's north facing instead of the Bedrock
//!   default down, which contradicts the wall name; the
//!   `potted_*` family Bedrock folds into `flower_pot`
//!   likewise resolves name- and state-wise only through
//!   the exact `potted_bedrock` plant list, never the
//!   prefix alone, so hybrids like
//!   `potted_darkoak_sapling`/`potted_azalea` are `None`
//!   and there is no potted item form; the filled
//!   cauldrons Bedrock folds into `cauldron` likewise
//!   resolve name- and state-wise only through the exact
//!   `filled_cauldron_bedrock` list, never the
//!   `_cauldron` suffix alone, so `milk_cauldron` is
//!   `None` and there is no filled-cauldron item form;
//!   the cave vines Bedrock splits by berries likewise
//!   resolve name-, item- and state-wise only through
//!   the exact `cave_vines_bedrock` list to the
//!   berry-less `cave_vines`, never the first
//!   reverse owner match, which sent the body form
//!   `cave_vines_plant` to `cave_vines_body_with_berries`
//!   and invented berries the bare state form refuses,
//!   and every berries decision on the Bedrock side
//!   goes through the exact `is_cave_vines_bedrock`
//!   form list, never a `cave_vines`/`with_berries`
//!   substring, with an explicit `berries=false` on a
//!   with-berries alias spelling refused as a
//!   contradiction instead of silently renaming it
//!   berry-less;
//!   the piston arms Bedrock splits by stickiness
//!   likewise resolve name- and state-wise only through
//!   the exact `piston_arm_bedrock` list
//!   (`piston_head`/`moving_piston`), with Java
//!   `type=sticky`/`normal` carrying the split the name
//!   map canonicalises to the normal arm -- forward, a
//!   sticky arm emits `piston_head[type=sticky]`, never
//!   a bare head that reverse-translates unsticky, and
//!   `short` belongs to `piston_head` alone;
//!   the lit blocks Bedrock splits by name likewise
//!   resolve name- and state-wise only through the
//!   exact `LIT_NAME_SPLIT` table (the six `lit_*`
//!   furnace/lamp/ore forms plus the redstone torch's
//!   `unlit_*` form -- never a `lit_` prefix guess, so
//!   `lit_pumpkin` stays the jack o'lantern with no
//!   `lit` property), with a consistent `lit` on a
//!   registered alias spelling (`lit_furnace[lit=true]`)
//!   crossing like the powered-diode alias and a
//!   contradicting one (`lit_furnace[lit=false]`)
//!   strict `None`;
//!   the daylight detector Bedrock splits by inversion
//!   likewise resolves only through the exact
//!   `daylight_detector` / `daylight_detector_inverted`
//!   pair (`inverted_carried_by_name` -- never an
//!   `_inverted` suffix guess), with a consistent
//!   `inverted` on the registered alias spelling
//!   (`daylight_detector_inverted[inverted=true]`)
//!   crossing the same way and a contradicting one
//!   (`daylight_detector_inverted[inverted=false]`)
//!   strict `None`;
//!   the diodes Bedrock splits by power likewise
//!   resolve only through the exact
//!   `powered_repeater`/`unpowered_repeater` and
//!   `powered_comparator`/`unpowered_comparator`
//!   pairs (`powered_carried_by_name` -- never a
//!   `powered_`/`unpowered_` prefix guess), with a
//!   consistent `powered` on a registered alias
//!   spelling crossing, a contradicting one strict
//!   `None`, and the repeater-only Java `locked`
//!   drop accepted on the repeater aliases exactly
//!   as on the Java id (never on a comparator);
//!   the light blocks Bedrock splits by level likewise
//!   resolve only through the exact
//!   `light_block_0`..=`light_block_15` list
//!   (`light_level_carried_by_name` -- never a
//!   `light_block_` prefix guess), with a consistent
//!   `level` on a registered alias spelling
//!   (`light_block_5[level=5]`) crossing the same way
//!   and a contradicting one
//!   (`light_block_5[level=6]`) strict `None` (the
//!   name-only Java `light` still has no level and
//!   stays `None`);
//!   the double slabs Bedrock splits by name likewise
//!   resolve name-, item- and state-wise only through
//!   the owner's exact double-slab arms (the 62
//!   registered double forms in `data/`, copper's
//!   mid-name `double_` and `normal_stone_double_slab`
//!   -> `stone_slab` included -- never a
//!   `_double_slab` suffix guess), with a consistent
//!   `type=double` on a registered alias spelling
//!   crossing the same way and a contradicting
//!   `type=top`/`bottom` strict `None`;
//!   the aux-generic
//!   `AUX_DEPENDENT` names likewise never identity-map in
//!   reverse -- `wool`/`bed`/`banner` are not Horizon ids,
//!   only their aux-resolved variants are) match the
//!   exact Java id lists, never the suffix alone, and an
//!   empty name never resolves through an unused aux gap.
//!   Identity is not a mapping either: Bedrock spellings Java
//!   spells differently (`slime`, `quartz_ore`,
//!   `red_nether_brick`, `prismarine_bricks_stairs`,
//!   `end_brick_stairs`, `dirt_with_roots`,
//!   `stonecutter_block`) rename through the owner
//!   (`bedrock_java_name`), and
//!   the deprecated/placeholder/education leftovers plus
//!   `moving_block` are exact `BEDROCK_ONLY` entries, never
//!   identity-invented Java ids.
//!   Reverse input may use a registered Bedrock alias spelling
//!   (`lit_furnace`, `snow_layer`) identity-style; that aliasing
//!   is deliberate and pinned by tests, not a guess at an
//!   unregistered id. Identity is not a mapping where the
//!   Bedrock spelling means a different thing, though: the
//!   exact snow/stone-stairs collisions (`snow` item is the
//!   snow block, `stone_stairs` item is the cobblestone
//!   stairs) resolve through the same exact list in the
//!   block and item reverse maps, never identity-first --
//!   the item map lacked the block map's arms and silently
//!   turned Java `snow`/`stone_stairs` items into the wrong
//!   Bedrock item (`stonecutter` is the deliberate exception:
//!   bare is the correct item form).
//! * Lenient, for the many gameplay callers that need a hash no
//!   matter what: `runtime_id` alone. Unknown block -> hash of the
//!   bare name, non-canonical overrides -> the default state.
//!   Validation paths (creative catalog, translation) must use
//!   the strict forms above, not `runtime_id`.
//! * Max stack has exactly one source: `Registry::max_stack_size`
//!   over the `S|` table in `data/block_registry.txt` (221 non-64
//!   stacks; everything else 64, legacy sign/banner block-items
//!   16). `packets::max_stack_size` and `items::vanilla_max_stack`
//!   are wrappers over the same table and must delegate here
//!   rather than restate the rule -- they once disagreed on
//!   `standing_sign`/`wall_banner` (16 vs 64).
//! * Audit surface beyond translation: `completeness` (mapped /
//!   aux-dependent / Bedrock-only split), `creative_entry_is_tidy*`
//!   and `base64_is_canonical` live here too; each is documented
//!   at its definition and pinned by
//!   `bh_registry_completeness_and_creative_tidy`.

use crate::codec::{block_hash, state_byte, state_int, state_str, Writer};
use std::collections::HashMap;
use std::sync::OnceLock;

pub const BLOCK_REGISTRY_TXT: &str = include_str!("../data/block_registry.txt");
pub const ITEM_TABLE_TXT: &str = include_str!("../data/item_table.txt");
// Binary registry/template data is stored base64-encoded as text in
// data/*.b64 so the source tree stays text-only (snapshot pushes and
// code review); decoded once at first use.
/// Base64 decode for embedded data blobs (registry templates and the
/// creative catalog's block-state / item-NBT payloads in
/// inventory.rs). Invalid characters decode as 0; callers that need
/// strictness validate the decoded bytes (the creative tests do).
pub fn decode_base64(text: &str) -> Vec<u8> {
    decode_b64(text)
}

/// Strict canonical-base64 check for embedded payload strings
/// (creative catalog `block_states` / item NBT): standard
/// alphabet only, no whitespace, length a multiple of 4,
/// padding only as a 1- or 2-byte tail, and zero pad bits
/// (so re-encoding the decoded bytes would reproduce the
/// input exactly). `decode_base64` alone is lenient -- invalid
/// characters decode as 0 -- so a corrupted catalog payload
/// could decode to plausible-looking bytes and pass a
/// bytes-only check; validation paths audit the string with
/// this first. Empty input is not a payload and is false.
pub fn base64_is_canonical(text: &str) -> bool {
    if text.is_empty() || text.len() % 4 != 0 {
        return false;
    }
    let bytes = text.as_bytes();
    let pad = bytes.iter().rev().take_while(|b| **b == b'=').count();
    if pad > 2 || bytes[..bytes.len() - pad].contains(&b'=') {
        return false;
    }
    if !bytes[..bytes.len() - pad].iter().all(|b| {
        b.is_ascii_alphanumeric() || *b == b'+' || *b == b'/'
    }) {
        return false;
    }
    // Reject non-zero pad bits (e.g. `QR==` for `A`), which
    // decode identically: with `==` the second sextet carries
    // only its top 2 bits, with `=` the third only its top 4.
    // (Equivalent to decode+re-encode, without either alloc;
    // the alphabet check above already bounds these bytes.)
    fn sextet(c: u8) -> u8 {
        match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            _ => 63, // '/'
        }
    }
    match pad {
        2 => sextet(bytes[bytes.len() - 3]) & 0x0f == 0,
        1 => sextet(bytes[bytes.len() - 2]) & 0x03 == 0,
        _ => true,
    }
}

/// Strict base64 decode for stored creative payloads: `None`
/// unless `base64_is_canonical`. Production creative wiring
/// (`inventory::CreativeEntry::stack` / `block_runtime_id`)
/// uses this -- or `Registry::creative_block_runtime_id`
/// for the block-state form -- instead of `decode_base64`, whose
/// lenient invalid-character-as-0 decode turns a corrupted
/// catalog string into plausible bytes (wrong pose / dropped
/// NBT) instead of a visible failure.
pub fn decode_base64_strict(text: &str) -> Option<Vec<u8>> {
    base64_is_canonical(text).then(|| decode_b64(text))
}

fn decode_b64(text: &str) -> Vec<u8> {
    fn push_group(out: &mut Vec<u8>, chunk: &[u8; 4], len: usize) {
        fn val(c: u8) -> u32 {
            match c {
                b'A'..=b'Z' => (c - b'A') as u32,
                b'a'..=b'z' => (c - b'a' + 26) as u32,
                b'0'..=b'9' => (c - b'0' + 52) as u32,
                b'+' => 62,
                b'/' => 63,
                _ => 0,
            }
        }
        let mut n: u32 = 0;
        for i in 0..4 {
            n = (n << 6) | if i < len && chunk[i] != b'=' { val(chunk[i]) } else { 0 };
        }
        out.push((n >> 16) as u8);
        if len > 2 && chunk[2] != b'=' { out.push((n >> 8) as u8); }
        if len > 3 && chunk[3] != b'=' { out.push(n as u8); }
    }
    // Stream 4-byte groups straight off the input (skipping
    // whitespace) instead of first collecting a filtered copy:
    // the embedded blobs are up to ~234KB and decode at startup.
    // Lenient semantics unchanged, incl. short final groups.
    let mut out = Vec::with_capacity(text.len() / 4 * 3 + 3);
    let mut chunk = [0u8; 4];
    let mut len = 0usize;
    for b in text.bytes().filter(|b| !b.is_ascii_whitespace()) {
        chunk[len] = b;
        len += 1;
        if len == 4 {
            push_group(&mut out, &chunk, len);
            len = 0;
        }
    }
    if len > 0 {
        push_group(&mut out, &chunk, len);
    }
    out
}
macro_rules! b64_data {
    ($name:ident, $file:literal) => {
        pub fn $name() -> &'static [u8] {
            static DATA: OnceLock<Vec<u8>> = OnceLock::new();
            DATA.get_or_init(|| decode_b64(include_str!($file)))
        }
    };
}
b64_data!(biome_definitions_nbt, "../data/biome_definitions.nbt.b64");

/// Biome name/id rows, re-pointed at the one owner
/// table `biome_params::BEDROCK_DEFINITION_BIOMES`
/// (87 shipped Bedrock identifiers, bare name with
/// no namespace). This file previously carried its
/// own one-row duplicate of the 161 row because the
/// main table omitted it; that duplicate is deleted
/// and this name is now a re-export of the owner
/// table itself, not a copy, so registry-side
/// readers and `biome_params` can never disagree.
pub use crate::biome_params::BEDROCK_DEFINITION_BIOMES
    as REGISTRY_BIOME_NAME_IDS;

b64_data!(actor_identifiers_nbt, "../data/actor_identifiers.nbt.b64");
b64_data!(vanilla_templates, "../data/vanilla_templates.bin.b64");
b64_data!(dimension_templates, "../data/dimension_templates.bin.b64");

#[derive(Clone, Debug, PartialEq)]
pub enum StateValue {
    Int(i64),
    Str(String),
}

#[derive(Debug)]
pub struct BlockDef {
    pub name: String,
    pub hardness: f64,
    pub tool: i32,
    pub level: i32,
    pub solid: bool,
    pub default_index: usize,
    pub drops: Vec<String>,
    pub state_keys: Vec<String>,
    pub states: Vec<Vec<StateValue>>, // parallel to state_keys
    pub hashes: Vec<i32>,
}

impl BlockDef {
    pub fn default_hash(&self) -> i32 { self.hashes[self.default_index] }
    pub fn default_states(&self) -> Vec<(String, StateValue)> {
        self.state_keys.iter().cloned()
            .zip(self.states[self.default_index].iter().cloned()).collect()
    }
    /// Index of canonical state matching plain overrides (missing keys
    /// fall back to default), like Python find_state.
    pub fn find_state(&self, plain: &[(String, StateValue)]) -> Option<usize> {
        if plain.is_empty() {
            return Some(self.default_index);
        }
        // Resolve overrides once (unknown keys ignored, a
        // duplicated key keeps its last value -- the lenient
        // contract `runtime_id` documents) and match states
        // against default+overrides in place, instead of
        // cloning the default state (String values included)
        // on every call.
        let mut over: Vec<(usize, &StateValue)> = Vec::with_capacity(plain.len());
        for (k, v) in plain {
            if let Some(i) = self.state_keys.iter().position(|x| x == k) {
                match over.iter_mut().find(|(j, _)| *j == i) {
                    Some(slot) => slot.1 = v,
                    None => over.push((i, v)),
                }
            }
        }
        over.sort_unstable_by_key(|(i, _)| *i);
        self.find_state_resolved(&over)
    }
    /// `find_state` over overrides already resolved to
    /// unique, index-sorted `(key_index, value)` pairs
    /// (the lenient and strict resolvers both produce
    /// exactly that, so the strict path no longer resolves
    /// every key a second time inside `find_state`).
    fn find_state_resolved(
        &self, over: &[(usize, &StateValue)],
    ) -> Option<usize> {
        let default = &self.states[self.default_index];
        // A def whose default state does not carry one
        // value per key is malformed; refuse instead of
        // indexing past it on an override key.
        if default.len() != self.state_keys.len() {
            return None;
        }
        // No effective override (unknown keys only, or every
        // override restates the default value -- the stored
        // creative-catalog default pose): the default state
        // itself matches, so answer in O(overrides) instead
        // of scanning every canonical state up to it. The
        // data carries no duplicate states, so this is the
        // same index the scan returned.
        if over.iter().all(|(i, v)| *v == &default[*i]) {
            return Some(self.default_index);
        }
        // Overridden keys first: they are the few keys a
        // candidate usually disagrees on, so most states
        // are rejected in O(overrides) instead of walking
        // every key and linearly searching `over` for each
        // one (the old inner `find`, O(keys * overrides)
        // per candidate). Survivors then check the
        // remaining keys against the default in one merge
        // pass over the sorted overrides. Same predicate,
        // same first matching index.
        self.states.iter().position(|s| {
            if s.len() != default.len()
                || !over.iter().all(|(i, want)| &s[*i] == *want)
            {
                return false;
            }
            let mut p = 0;
            s.iter().enumerate().all(|(i, v)| {
                if p < over.len() && over[p].0 == i {
                    p += 1;
                    true
                } else {
                    v == &default[i]
                }
            })
        })
    }
    /// Strict `find_state`: an unknown state key is not a
    /// real state, and a duplicated key is malformed, not
    /// last-one-wins (`find_state` alone forgives both,
    /// which let a wrong creative-catalog payload pass
    /// validation). On the already-resolved def, so the
    /// strict entry points that hold one (`runtime_id_strict`,
    /// both state translators) do not re-hash the full block
    /// name through `Registry::state_index` just to get it
    /// back.
    fn strict_state_index(
        &self, plain: &[(String, StateValue)],
    ) -> Option<usize> {
        // Resolve each key once, refusing unknown and
        // duplicated keys on the resolved index (two
        // distinct key strings cannot resolve to the same
        // index), then hand the sorted overrides straight
        // to the scan instead of letting `find_state`
        // re-resolve every key by name a second time.
        let mut over: Vec<(usize, &StateValue)> =
            Vec::with_capacity(plain.len());
        for (k, v) in plain {
            let i = self.state_keys.iter().position(|x| x == k)?;
            if over.iter().any(|(j, _)| *j == i) {
                return None;
            }
            over.push((i, v));
        }
        over.sort_unstable_by_key(|(i, _)| *i);
        self.find_state_resolved(&over)
    }
}

/// One `data/actor_identifiers.nbt.b64` entry, parsed from the
/// network-NBT blob that is also sent verbatim in
/// AvailableActorIdentifiers. `rid` is the Bedrock runtime entity id.
#[derive(Clone, Debug, PartialEq)]
pub struct EntityDef {
    pub id: String,
    pub rid: i32,
    pub bid: String,
    pub summonable: bool,
    pub has_spawn_egg: bool,
}

pub struct Registry {
    pub blocks: HashMap<String, BlockDef>,
    pub block_order: Vec<String>,
    pub by_hash: HashMap<i32, (String, usize)>,
    pub state_count: usize,
    /// Short item name -> max stack, only for non-64 stacks (221).
    /// Raw table; go through `max_stack_size`, the single source
    /// that also covers the legacy sign/banner forms absent here.
    pub item_stack_sizes: HashMap<String, i32>,
    pub items: Vec<(String, i16, bool)>,
    pub item_by_name: HashMap<String, i16>,
    pub item_by_id: HashMap<i16, String>,
    pub state_key_types: HashMap<String, char>,
    pub entities: Vec<EntityDef>,
    pub entity_by_id: HashMap<String, usize>,
    pub entity_by_rid: HashMap<i32, usize>,
    /// Java block short name -> canonical Bedrock short name
    /// for owner-renamed blocks, probed at load from the
    /// single owner (`horizon_items::blocks::bedrock_java_name`)
    /// over `block_order`; double slabs are excluded (see
    /// `java_double_slab_reverse`), so `stone_slab` lands on
    /// `normal_stone_slab`, never the double form. First
    /// registered candidate wins.
    java_block_reverse: HashMap<String, String>,
    /// Java slab short name -> registered Bedrock double
    /// form, probed from the same single owner at load.
    java_double_slab_reverse: HashMap<String, String>,
}

static REGISTRY: OnceLock<Registry> = OnceLock::new();

pub fn registry() -> &'static Registry {
    REGISTRY.get_or_init(Registry::load)
}

impl Registry {
    fn load() -> Self {
        let mut key_names: Vec<String> = Vec::new();
        let mut key_string_values: Vec<Vec<String>> = Vec::new();
        let mut state_key_types: HashMap<String, char> = HashMap::new();
        let mut hardness_values: Vec<f64> = Vec::new();
        let mut item_stack_sizes: HashMap<String, i32> = HashMap::new();
        let mut raw_blocks: Vec<(String, f64, i32, i32, bool, usize, Vec<String>, Vec<String>, Vec<Vec<StateValue>>)> = Vec::new();

        for line in BLOCK_REGISTRY_TXT.lines() {
            if let Some(rest) = line.strip_prefix("K|") {
                for entry in rest.split(';') {
                    let parts: Vec<&str> = entry.split('~').collect();
                    if parts.len() < 2 { continue; }
                    key_names.push(parts[0].to_string());
                    state_key_types.insert(parts[0].to_string(),
                        parts[1].chars().next().unwrap_or('i'));
                    key_string_values.push(if parts.len() > 2 {
                        parts[2].split(',').map(|s| s.to_string()).collect()
                    } else { Vec::new() });
                }
            } else if let Some(rest) = line.strip_prefix("H|") {
                hardness_values = rest.split(',').filter_map(|v| v.parse().ok()).collect();
            } else if let Some(rest) = line.strip_prefix("S|") {
                for entry in rest.split(';') {
                    if let Some((name, size)) = entry.rsplit_once(':') {
                        if let Ok(size) = size.parse() {
                            item_stack_sizes.insert(name.to_string(), size);
                        }
                    }
                }
            } else if !line.is_empty() {
                let f: Vec<&str> = line.split('|').collect();
                if f.len() < 9 { continue; }
                let skey_idx: Vec<usize> = if f[7].is_empty() { Vec::new() }
                    else { f[7].split(',').filter_map(|i| i.parse().ok()).collect() };
                // Malformed row (unknown key index) must not panic the
                // whole registry load; skip it. Data is clean today
                // (bh_n tests pin the exact counts).
                if skey_idx.iter().any(|&i| i >= key_names.len()) { continue; }
                let skeys: Vec<String> = skey_idx.iter().map(|&i| key_names[i].clone()).collect();
                let mut states: Vec<Vec<StateValue>> = Vec::new();
                let mut malformed = false;
                for enc in f[8].split(';') {
                    let mut plain: Vec<StateValue> = Vec::new();
                    if !skeys.is_empty() {
                        if enc.split(',').count() != skeys.len() { malformed = true; break; }
                        for (j, v) in enc.split(',').enumerate() {
                            let ki = skey_idx[j];
                            let k = &skeys[j];
                            if state_key_types.get(k) == Some(&'s') {
                                let idx: usize = v.parse().unwrap_or(0);
                                plain.push(StateValue::Str(
                                    key_string_values[ki].get(idx).cloned().unwrap_or_default()));
                            } else {
                                plain.push(StateValue::Int(v.parse().unwrap_or(0)));
                            }
                        }
                    }
                    states.push(plain);
                }
                let default_index: usize = f[5].parse().unwrap_or(0);
                if malformed || states.is_empty() || default_index >= states.len() { continue; }
                raw_blocks.push((
                    format!("minecraft:{}", f[0]),
                    hardness_values.get(f[1].parse::<usize>().unwrap_or(0)).copied().unwrap_or(0.0),
                    f[2].parse().unwrap_or(0),
                    f[3].parse().unwrap_or(0),
                    f[4] == "1",
                    default_index,
                    if f[6].is_empty() { Vec::new() }
                    else { f[6].split(',').map(|d| format!("minecraft:{}", d)).collect() },
                    skeys,
                    states,
                ));
            }
        }

        // Precompute all 15162 state hashes in parallel.
        use rayon::prelude::*;
        let key_types = &state_key_types;
        let blocks_vec: Vec<BlockDef> = raw_blocks.into_par_iter().map(|(name, hardness, tool, level, solid, default_index, drops, state_keys, states)| {
            let hashes: Vec<i32> = states.iter().map(|st| {
                let enc: Vec<(String, u8, Vec<u8>)> = state_keys.iter().zip(st.iter()).map(|(k, v)| {
                    let (tag, bytes) = match v {
                        StateValue::Str(s) => state_str(s),
                        StateValue::Int(i) => {
                            if key_types.get(k) == Some(&'b') { state_byte(*i) } else { state_int(*i) }
                        }
                    };
                    (k.clone(), tag, bytes)
                }).collect();
                block_hash(&name, &enc)
            }).collect();
            BlockDef { name, hardness, tool, level, solid, default_index, drops, state_keys, states, hashes }
        }).collect();

        let mut blocks: HashMap<String, BlockDef> = HashMap::with_capacity(blocks_vec.len());
        let mut block_order: Vec<String> = Vec::with_capacity(blocks_vec.len());
        let mut by_hash: HashMap<i32, (String, usize)> = HashMap::new();
        let mut state_count = 0usize;
        for b in blocks_vec {
            state_count += b.states.len();
            for (i, h) in b.hashes.iter().enumerate() {
                by_hash.entry(*h).or_insert_with(|| (b.name.clone(), i));
            }
            block_order.push(b.name.clone());
            blocks.insert(b.name.clone(), b);
        }

        let mut items: Vec<(String, i16, bool)> = Vec::new();
        let mut item_by_name: HashMap<String, i16> = HashMap::new();
        let mut item_by_id: HashMap<i16, String> = HashMap::new();
        for line in ITEM_TABLE_TXT.lines() {
            let mut it = line.rsplitn(3, ',');
            let comp = it.next().unwrap_or("0");
            let nid: i16 = it.next().unwrap_or("0").parse().unwrap_or(0);
            let name = it.next().unwrap_or("").to_string();
            if name.is_empty() { continue; }
            item_by_name.insert(name.clone(), nid);
            item_by_id.entry(nid).or_insert_with(|| name.clone());
            items.push((name, nid, comp == "1"));
        }

        // Reverse name maps, derived once from the single
        // owner (`horizon_items::blocks::bedrock_java_name`)
        // probed over the registered Bedrock names -- no
        // local rename table to drift from it.
        let mut java_block_reverse: HashMap<String, String> =
            HashMap::new();
        let mut java_double_slab_reverse: HashMap<String, String> =
            HashMap::new();
        for name in &block_order {
            let short = short_id(name);
            if let Some(java) = double_slab_java(short) {
                java_double_slab_reverse
                    .entry(java.to_string())
                    .or_insert_with(|| short.to_string());
            } else if let Some(java) = renamed_block_java(short) {
                java_block_reverse
                    .entry(java.to_string())
                    .or_insert_with(|| short.to_string());
            }
        }

        let entities = parse_actor_identifiers(actor_identifiers_nbt());
        let entity_by_id: HashMap<String, usize> = entities.iter().enumerate()
            .map(|(i, e)| (e.id.clone(), i)).collect();
        let entity_by_rid: HashMap<i32, usize> = entities.iter().enumerate()
            .map(|(i, e)| (e.rid, i)).collect();

        Registry {
            blocks, block_order, by_hash, state_count, item_stack_sizes,
            items, item_by_name, item_by_id, state_key_types,
            entities, entity_by_id, entity_by_rid,
            java_block_reverse, java_double_slab_reverse,
        }
    }

    pub fn block(&self, name: &str) -> Option<&BlockDef> { self.blocks.get(name) }

    /// Canonical state index matching plain overrides exactly (after
    /// default fill), or None when the override set is not a real
    /// state of the block. `runtime_id` silently falls back to the
    /// default state; creative-catalog validation uses this strict
    /// form so a wrong block-state payload (which renders with the
    /// wrong / missing texture in the creative menu) cannot pass.
    pub fn state_index(&self, name: &str, plain: &[(String, StateValue)]) -> Option<usize> {
        self.blocks.get(name)?.strict_state_index(plain)
    }

    /// Strict runtime hash: `None` for an unknown block, an
    /// unknown/duplicated state key, or a non-canonical override
    /// combination. Empty `plain` is the default state.
    pub fn runtime_id_strict(
        &self, name: &str, plain: &[(String, StateValue)],
    ) -> Option<i32> {
        let def = self.blocks.get(name)?;
        if plain.is_empty() { return Some(def.default_hash()); }
        def.strict_state_index(plain).map(|i| def.hashes[i])
    }

    /// Lenient runtime hash for gameplay callers that need a hash
    /// no matter what: unknown block -> hash of the bare name,
    /// non-canonical/unknown-key overrides -> the default state
    /// (duplicated keys last-one-wins via `find_state`).
    /// Validation paths must use `runtime_id_strict`/`state_index`
    /// instead; see the module strictness conventions.
    pub fn runtime_id(&self, name: &str, plain: &[(String, StateValue)]) -> i32 {
        match self.blocks.get(name) {
            Some(d) => {
                if plain.is_empty() { return d.default_hash(); }
                match d.find_state(plain) {
                    Some(i) => d.hashes[i],
                    None => d.default_hash(),
                }
            }
            None => block_hash(name, &[]),
        }
    }

    pub fn item_table_bytes(&self) -> Vec<u8> {
        let mut w = Writer::with_capacity(40_000);
        w.varuint(self.items.len() as u64);
        for (name, nid, comp) in &self.items {
            w.string(name); w.lei16(*nid); w.bool(*comp);
        }
        w.finish()
    }

    pub fn resolve_item(&self, text: &str) -> Option<String> {
        let name = text.trim().to_lowercase();
        if self.item_by_name.contains_key(&name) { return Some(name); }
        let full = format!("minecraft:{}", name);
        if self.item_by_name.contains_key(&full) { return Some(full); }
        // Accept Horizon/Java spellings (dirt_path, nether_portal...).
        self.horizon_item_to_bedrock(&name)
    }

    /// Vanilla max stack size -- THE single source (module doc).
    /// The `S|` table lists every non-64 stack (221 entries, all
    /// 1 or 16); a registered item absent from it stacks to 64,
    /// except the legacy sign/banner block-item forms
    /// (`standing_sign`, `acacia_wall_sign`, `standing_banner`,
    /// `wall_banner`, ...) which the table omits and which stack
    /// to 16 like their modern `*_sign`/`banner` forms. An
    /// unregistered name also yields 64 (callers stack first and
    /// validate elsewhere); it never inherits the sign/banner 16
    /// from its suffix alone. Accepts full or short names.
    /// `packets::max_stack_size` / `items::vanilla_max_stack`
    /// must delegate here, not restate this rule.
    pub fn max_stack_size(&self, name: &str) -> i32 {
        // Only the `minecraft:` namespace (or a bare short name)
        // resolves: a foreign-namespace id (`foo:egg`,
        // `foo:oak_sign`) is unregistered here and must not
        // inherit a table value or the sign/banner 16 by suffix.
        let short = short_id(name);
        if let Some(s) = self.item_stack_sizes.get(short) {
            return *s;
        }
        if (short.ends_with("_sign") || short.ends_with("_banner"))
            && prefixed_contains(&self.item_by_name, name, short) {
            return 16;
        }
        DEFAULT_MAX_STACK
    }
}

/// Stack size of every item the `S|` table does not list.
pub const DEFAULT_MAX_STACK: i32 = 64;

/// Parse `actor_identifiers` network NBT (varint string lengths,
/// zigzag varint ints -- NOT the LE form of `parse_block_states_nbt`).
/// Only the exact `{idlist:[{bid,hasspawnegg,id,rid,summonable}]}`
/// shape is accepted; anything else yields an empty vec rather than
/// a panic, and bh_n tests pin the real count (129) so a silent
/// parse failure cannot ship unnoticed. That includes a varint
/// overflowing u64, an `rid` outside i32 (it truncated to a
/// different entity's id), a negative list length, a
/// duplicated `idlist` or entity field (appended / last-wins),
/// and an entity missing any of the five fields (it silently
/// defaulted: `rid` 0 -- aliasing `entity_by_rid` -- and
/// `summonable`/`has_spawn_egg` false; `bid` may legitimately
/// be empty, so presence, not non-emptiness, is required).
fn parse_actor_identifiers(bytes: &[u8]) -> Vec<EntityDef> {
    struct Rd<'a> { b: &'a [u8], p: usize }
    impl Rd<'_> {
        fn u8(&mut self) -> Option<u8> { let v = *self.b.get(self.p)?; self.p += 1; Some(v) }
        fn varu(&mut self) -> Option<u64> {
            let (mut v, mut s) = (0u64, 0u32);
            loop {
                let x = self.u8()?;
                // The tenth byte carries only bit 63; a
                // larger payload would shift its high
                // bits away and alias another value.
                if s == 63 && x & 0x7f > 1 { return None; }
                v |= ((x & 0x7f) as u64) << s;
                if x & 0x80 == 0 { return Some(v); }
                s += 7;
                if s > 63 { return None; }
            }
        }
        fn vari(&mut self) -> Option<i64> {
            let v = self.varu()?;
            Some(((v >> 1) as i64) ^ -((v & 1) as i64))
        }
        fn count(&mut self) -> Option<usize> {
            // A negative list length is malformed, not
            // an empty list: `0..-1` iterated zero
            // times and let a corrupt blob parse on.
            usize::try_from(self.vari()?).ok()
        }
        fn text(&mut self) -> Option<String> {
            let n = self.varu()? as usize;
            let s = std::str::from_utf8(self.b.get(self.p..self.p.checked_add(n)?)?).ok()?.to_string();
            self.p += n;
            Some(s)
        }
        /// Skip one payload of `tag` (only tags the blob uses).
        fn skip(&mut self, tag: u8) -> Option<()> {
            match tag {
                1 => { self.u8()?; }
                3 | 4 => { self.vari()?; }
                8 => { self.text()?; }
                9 => {
                    let et = self.u8()?;
                    for _ in 0..self.count()? { self.skip(et)?; }
                }
                10 => loop {
                    let t = self.u8()?;
                    if t == 0 { break; }
                    self.text()?;
                    self.skip(t)?;
                },
                _ => return None,
            }
            Some(())
        }
    }
    let mut r = Rd { b: bytes, p: 0 };
    let parse = |r: &mut Rd| -> Option<Vec<EntityDef>> {
        if r.u8()? != 10 || !r.text()?.is_empty() { return None; }
        let mut out = Vec::new();
        let mut seen_idlist = false;
        loop {
            let tag = r.u8()?;
            if tag == 0 { break; }
            let key = r.text()?;
            if key != "idlist" || tag != 9 { r.skip(tag)?; continue; }
            if seen_idlist { return None; }
            seen_idlist = true;
            if r.u8()? != 10 { return None; }
            for _ in 0..r.count()? {
                let mut e = EntityDef { id: String::new(), rid: 0, bid: String::new(),
                    summonable: false, has_spawn_egg: false };
                let mut seen_fields = 0u8;
                loop {
                    let t = r.u8()?;
                    if t == 0 { break; }
                    let key = r.text()?;
                    let bit = match (key.as_str(), t) {
                        ("id", 8) => 1, ("bid", 8) => 2,
                        ("rid", 3) => 4, ("summonable", 1) => 8,
                        ("hasspawnegg", 1) => 16, _ => 0,
                    };
                    if bit != 0 {
                        if seen_fields & bit != 0 {
                            return None;
                        }
                        seen_fields |= bit;
                    }
                    match (key.as_str(), t) {
                        ("id", 8) => e.id = r.text()?,
                        ("bid", 8) => e.bid = r.text()?,
                        ("rid", 3) => e.rid = i32::try_from(r.vari()?).ok()?,
                        ("summonable", 1) => e.summonable = r.u8()? != 0,
                        ("hasspawnegg", 1) => e.has_spawn_egg = r.u8()? != 0,
                        (_, t) => r.skip(t)?,
                    }
                }
                // All five fields present (bits above), not
                // just a non-empty id: a missing field kept
                // its zero/false default (see fn doc).
                if e.id.is_empty() || seen_fields != 0b1_1111 {
                    return None;
                }
                out.push(e);
            }
        }
        if r.p != r.b.len() { return None; }
        Some(out)
    };
    parse(&mut r).unwrap_or_default()
}

// ---------------------------------------------------------------------
// Bedrock <-> Horizon (Java) name mapping. Short names, no namespace.
// ---------------------------------------------------------------------

/// Bedrock block short name -> Horizon/Java short name,
/// `Some` only when renamed. Single owner:
/// `horizon_items::blocks::bedrock_java_name` -- its exact
/// list carries every former local block/double-slab row,
/// the standing-sign forms and `light_block_<n>`
/// (state-carrying names lose the state in the name; the
/// caller translates it). No local table: forward calls
/// delegate to the owner, reverse calls use the maps
/// probed from it at load (`java_block_reverse` /
/// `java_double_slab_reverse`).
fn renamed_block_java(short: &str) -> Option<&str> {
    let java = horizon_items::blocks::bedrock_java_name(short);
    (java != short).then_some(java)
}
/// The Java slab id a Bedrock double-slab name carries, if
/// any. Discriminator over the owner's exact arms only:
/// double forms are the sole owner renames whose Bedrock
/// name carries `double` and whose Java name is a slab
/// (copper's mid-name `double_` in every oxidation/waxed
/// variant included; `normal_stone_slab` -> `stone_slab`
/// is the single alias, not a double form). A hybrid
/// (`does_not_exist_double_slab`,
/// `oak_double_double_slab`, the legacy aux
/// `double_stone_block_slab*` / `wooden_slab`) is identity
/// in the owner, so it is `None` here -- never a
/// `_double_slab` suffix guess. Shared by the name map,
/// forward `type`, reverse construction, alias
/// contradiction and creative never-shown so they cannot
/// drift.
fn double_slab_java(short: &str) -> Option<&str> {
    let java = renamed_block_java(short)?;
    (short.contains("double") && java.ends_with("_slab"))
        .then_some(java)
}
/// Item renames (superset: legacy `item.*` ids, sign/door item forms).
const ITEM_RENAMES: &[(&str, &str)] = &[
    ("tallgrass", "short_grass"), ("grass_path", "dirt_path"),
    ("azalea_leaves_flowered", "flowering_azalea_leaves"),
    ("item.reeds", "sugar_cane"), ("snow_layer", "snow"),
    ("mob_spawner", "spawner"), ("wooden_slab", "oak_slab"),
    ("wooden_door", "oak_door"), ("item.wooden_door", "oak_door"),
    ("item.frame", "item_frame"), ("item.glow_frame", "glow_item_frame"),
    ("darkoak_standing_sign", "dark_oak_sign"),
    ("zombie_pigman_spawn_egg", "zombified_piglin_spawn_egg"),
    // Legacy item-only spellings (block forms in the owner list).
    ("netherbrick", "nether_brick"), ("empty_map", "map"),
    // Item `beetroot` is the food, not the crop block
    // (Java `beetroots` in the owner list): without this row
    // the block-rename fallthrough in
    // `bedrock_item_to_horizon` sent the food item to
    // the crop, and callers had to pin it back.
    ("beetroot", "beetroot"),
    ("filled_map", "filled_map"), ("light_block", "light"),
    ("item.beetroot", "beetroot"), ("item.kelp", "kelp"),
    ("item.wheat", "wheat"), ("item.nether_wart", "nether_wart"),
    ("item.nether_sprouts", "nether_sprouts"),
    ("item.chain", "chain"), ("item.cake", "cake"),
    ("item.campfire", "campfire"), ("item.soul_campfire", "soul_campfire"),
    ("item.cauldron", "cauldron"), ("item.flower_pot", "flower_pot"),
    ("item.hopper", "hopper"), ("item.brewing_stand", "brewing_stand"),
];
/// Entity renames, verified against the 129 actor identifiers.
/// Note the spawn-egg items already use Java spelling for evoker /
/// tropical_fish, so egg<->entity is NOT a plain suffix strip.
const ENTITY_RENAMES: &[(&str, &str)] = &[
    ("zombie_pigman", "zombified_piglin"),
    ("evocation_illager", "evoker"), ("evocation_fang", "evoker_fangs"),
    ("xp_orb", "experience_orb"), ("xp_bottle", "experience_bottle"),
    ("fireworks_rocket", "firework_rocket"),
    ("thrown_trident", "trident"), ("eye_of_ender_signal", "eye_of_ender"),
    ("fishing_hook", "fishing_bobber"), ("ender_crystal", "end_crystal"),
    ("tropicalfish", "tropical_fish"),
    ("villager_v2", "villager"), ("zombie_villager_v2", "zombie_villager"),
    ("wind_charge_projectile", "wind_charge"),
    ("breeze_wind_charge_projectile", "breeze_wind_charge"),
];
/// Bedrock entities with no Horizon/Java counterpart at 1.21.50.
const BEDROCK_ONLY_ENTITIES: &[&str] = &[
    "player", "tripod_camera", "npc", "balloon", "ice_bomb", "agent",
    "wither_skull_dangerous", "elder_guardian_ghost", "boat", "chest_boat",
];
/// Legacy ids whose variant lives in aux/meta: no single Horizon id
/// without aux (see `bedrock_item_aux_to_horizon`). Generic
/// standing_sign/wall_sign/trapdoor/fence_gate are oak and are NOT
/// here (owner-renamed). `bed`/`standing_banner`/`wall_banner` are
/// colour-carrying blocks: name-only mapping is None, state
/// translation keeps the colour in props only via aux APIs.
const AUX_DEPENDENT: &[&str] = &[
    "dye", "banner", "skull", "bed", "standing_banner", "wall_banner",
    "spawn_egg", "boat", "chest_boat", "monster_egg", "item.bed",
    "banner_pattern", "carpet", "concrete", "concrete_powder",
    "coral", "coral_block", "coral_fan", "coral_fan_dead",
    "double_plant", "fence", "leaves", "leaves2", "log", "log2",
    "planks", "sapling", "stained_glass", "stained_glass_pane",
    "stained_hardened_clay", "stonebrick", "stone_block_slab",
    "stone_block_slab2", "stone_block_slab3", "stone_block_slab4",
    "double_stone_block_slab", "double_stone_block_slab2",
    "double_stone_block_slab3", "double_stone_block_slab4",
    "hard_stained_glass", "hard_stained_glass_pane", "wood", "wool",
    "red_flower",
];
/// Bedrock-only ids (education/chemistry/internal): no Horizon
/// counterpart at 1.21.50. Prefix families checked in
/// `bedrock_only`. Identity-mapping these (old behaviour) invented
/// Java ids that do not exist. The deprecated/placeholder/
/// education leftovers and `moving_block` (Java's moving-piston
/// form is `moving_piston`, which lands on
/// `piston_arm_collision` in reverse) were identity-mapped the
/// same way until the exact-list audit; they are listed
/// explicitly, not by a `deprecated_` prefix guess, so a future
/// registered `deprecated_*` id with a real counterpart cannot
/// be refused by spelling alone. Catalog-shown Bedrock forms
/// with no Java id (`lodestone_compass`, the ender-dragon /
/// wither / iron-golem / snow-golem spawn eggs) are NOT here:
/// `creative_entry_is_tidy` shares this list and the shipped
/// vanilla catalog lists them, so refusing them here would
/// fail the catalog audit instead of the name map.
const BEDROCK_ONLY: &[&str] = &[
    "allow", "deny", "border_block", "invisible_bedrock",
    "info_update", "info_update2", "reserved6", "glowingobsidian",
    "underwater_torch", "underwater_tnt", "colored_torch_blue",
    "colored_torch_green", "colored_torch_purple", "colored_torch_red",
    "colored_torch_bp", "colored_torch_rg", "camera", "item.camera",
    "bleach", "board", "chemistry_table", "compound", "glow_stick",
    "ice_bomb", "medicine", "rapid_fertilizer", "sparkler", "balloon",
    "agent_spawn_egg", "npc_spawn_egg", "compound_creator",
    "material_reducer", "chemical_heat",
    "deprecated_anvil", "deprecated_purpur_block_1",
    "deprecated_purpur_block_2", "chalkboard", "lab_table",
    "netherreactor", "unknown", "client_request_placeholder_block",
    "moving_block",
];
fn bedrock_only(short: &str) -> bool {
    BEDROCK_ONLY.contains(&short)
        || short.starts_with("element_")
        || short.starts_with("hard_")
}
/// Sourced `dye` aux 16..=19 (`*_dye*.json` results in
/// `docs/AUX_ORDER_EVIDENCE.md`): black/brown/blue/white again.
/// The legacy aux for those colours (0 ink sac, 3 cocoa beans,
/// 4 lapis lazuli, 15 bone meal) still resolve forward to the
/// same dye names, but reverse mapping prefers 16..=19, the
/// aux the dye recipes themselves produce.
const DYE_AUX_EXTRA: &[&str] = &["black", "brown", "blue", "white"];

fn short_id(name: &str) -> &str {
    name.strip_prefix("minecraft:").unwrap_or(name)
}
/// `minecraft:{short}` in one exact-sized allocation:
/// `format!` grows its buffer past the prefix and
/// reallocates, so a name map paid that on top of the
/// intermediate candidate `String` it used to build.
fn minecraft_id(short: &str) -> String {
    let mut out = String::with_capacity(
        "minecraft:".len() + short.len());
    out.push_str("minecraft:");
    out.push_str(short);
    out
}
/// `map.contains_key("minecraft:{short}")` without the
/// allocation when `name` is already qualified: there
/// `short_id` stripped exactly that prefix, so the
/// formatted key is `name` itself and can be probed in
/// place (the form every internal caller passes, and
/// the same shortcut `bedrock_block_state_to_horizon`
/// already takes). Bare and foreign-namespace names
/// keep the old route, so `foo:stone` still probes
/// `minecraft:foo:stone` and misses.
fn prefixed_contains<V>(
    map: &HashMap<String, V>, name: &str, short: &str,
) -> bool {
    if name.starts_with("minecraft:") {
        map.contains_key(name)
    } else {
        map.contains_key(&format!("minecraft:{short}"))
    }
}
/// Borrowed rename-table lookup: every caller only builds
/// the returned `minecraft:` id from the result, so the
/// intermediate `String` these used to allocate per name
/// translation was pure waste (the name maps now allocate
/// only the id they return, via `minecraft_id`).
fn renamed<'a>(
    table: &[(&'a str, &'a str)], short: &str,
) -> Option<&'a str> {
    table.iter().find(|(f, _)| *f == short).map(|(_, t)| *t)
}
fn unrenamed<'a>(
    table: &[(&'a str, &'a str)], short: &str,
) -> Option<&'a str> {
    table.iter().find(|(_, t)| *t == short).map(|(f, _)| *f)
}
/// Legacy item-only `item.*` form -> its Java item id
/// (`item.cake` -> `cake`, `item.oak_door` -> `oak_door`:
/// the door form is the same strip, not a rebuild;
/// bed/camera are aux/only and the caller
/// existence-checks the item first). Block renames
/// (double slab, standing sign, ...) are the owner's
/// (`renamed_block_java`), not restated here.
fn legacy_item_rename(short: &str) -> Option<&str> {
    short.strip_prefix("item.")
}
/// Java wall-variant block -> the single Bedrock block that
/// carries both forms (wall-ness is state there: hanging-sign
/// attachment bit, head `facing_direction`). Exact Java
/// 1.21.50 id list only -- the twelve `*_wall_hanging_sign`
/// woods and the seven `*_wall_head`/`*_wall_skull` heads --
/// never the suffix alone: a suffix strip in state
/// translation happened to be existence-checked by the
/// target, but name translation had no arm at all, and a
/// hybrid (`darkoak_wall_hanging_sign`, `creeper_wall_skull`,
/// `skeleton_wall_head`) is neither a Java id nor a
/// registered Bedrock alias. Shared by
/// `horizon_block_to_bedrock` and
/// `horizon_block_state_to_bedrock` so the two cannot drift;
/// callers still existence-check the target. There is no
/// wall-variant item form (the item is `*_hanging_sign` /
/// `*_head`), so the item map deliberately has no arm.
fn wall_variant_bedrock(short: &str) -> Option<&'static str> {
    Some(match short {
        "oak_wall_hanging_sign" => "oak_hanging_sign",
        "spruce_wall_hanging_sign" => "spruce_hanging_sign",
        "birch_wall_hanging_sign" => "birch_hanging_sign",
        "jungle_wall_hanging_sign" => "jungle_hanging_sign",
        "acacia_wall_hanging_sign" => "acacia_hanging_sign",
        "dark_oak_wall_hanging_sign" => "dark_oak_hanging_sign",
        "mangrove_wall_hanging_sign" => "mangrove_hanging_sign",
        "cherry_wall_hanging_sign" => "cherry_hanging_sign",
        "pale_oak_wall_hanging_sign" => "pale_oak_hanging_sign",
        "bamboo_wall_hanging_sign" => "bamboo_hanging_sign",
        "crimson_wall_hanging_sign" => "crimson_hanging_sign",
        "warped_wall_hanging_sign" => "warped_hanging_sign",
        "creeper_wall_head" => "creeper_head",
        "dragon_wall_head" => "dragon_head",
        "piglin_wall_head" => "piglin_head",
        "player_wall_head" => "player_head",
        "zombie_wall_head" => "zombie_head",
        "skeleton_wall_skull" => "skeleton_skull",
        "wither_skeleton_wall_skull" => "wither_skeleton_skull",
        _ => return None,
    })
}
/// Java `potted_*` block -> Bedrock `flower_pot` (the plant
/// is block-entity data there, lost -- documented lossy).
/// Exact Java 1.21.50 plant list only (`POTTED_JAVA_PLANTS`),
/// never the `potted_` prefix alone: state translation had
/// that exact check, but name translation had no arm at
/// all, so a real `potted_oak_sapling` resolved state-wise
/// yet was `None` name-wise, while a prefix arm would have
/// admitted hybrids (`potted_darkoak_sapling`,
/// `potted_azalea` -- Java spells it `potted_azalea_bush`)
/// and invented ids (`potted_stone`). Shared by
/// `horizon_block_to_bedrock` and
/// `horizon_block_state_to_bedrock` so the two cannot
/// drift; there is no potted item form (the items are
/// `flower_pot` and the plant), so the item map
/// deliberately has no arm.
fn potted_bedrock(short: &str) -> Option<&'static str> {
    short.strip_prefix("potted_")
        .is_some_and(|p| POTTED_JAVA_PLANTS.contains(&p))
        .then_some("flower_pot")
}
/// Java filled-cauldron block -> the single Bedrock
/// `cauldron` block (the liquid is `cauldron_liquid` state
/// there, `fill_level` the level). Exact Java 1.21.50 id
/// list only -- `water_cauldron`, `lava_cauldron`,
/// `powder_snow_cauldron`, the three `cauldron_liquid`
/// values in `data/` -- never the `_cauldron` suffix
/// alone: state translation had the exact arm, but name
/// translation had none, so a real `water_cauldron`
/// resolved state-wise yet was `None` name-wise, while a
/// suffix arm would have admitted hybrids/invented ids
/// (`milk_cauldron`, `does_not_exist_cauldron`). Shared
/// by `horizon_block_to_bedrock` and
/// `horizon_block_state_to_bedrock` so the two cannot
/// drift; there is no filled-cauldron item form (the item
/// is `cauldron`), so the item map deliberately has no
/// arm.
fn filled_cauldron_bedrock(short: &str) -> Option<&'static str> {
    match short {
        "water_cauldron" | "lava_cauldron"
        | "powder_snow_cauldron" => Some("cauldron"),
        _ => None,
    }
}
/// Java cave-vine block -> the canonical berry-less
/// Bedrock `cave_vines` block. Exact Java 1.21.50 id
/// list only -- `cave_vines` (head) and
/// `cave_vines_plant` (body), berries a property there
/// and a name split in Bedrock
/// (`cave_vines_head/body_with_berries`) -- never the
/// first reverse owner match: `unrenamed` sent the
/// body form to `cave_vines_body_with_berries`,
/// inventing berries, while bare state translation
/// default-fills `berries=false` onto plain
/// `cave_vines`. Shared by `horizon_block_to_bedrock`,
/// `horizon_item_to_bedrock` and
/// `horizon_block_state_to_bedrock` so the three
/// cannot drift; the state translator still re-derives
/// the with-berries name from an explicit
/// `berries=true`, and the registered Bedrock
/// with-berries spellings still cross as aliases.
fn cave_vines_bedrock(short: &str) -> Option<&'static str> {
    match short {
        "cave_vines" | "cave_vines_plant" => Some("cave_vines"),
        _ => None,
    }
}
/// The exact registered Bedrock cave-vine forms: the
/// berry-less `cave_vines` plus the head/body
/// with-berries name split. Every berries decision
/// (forward property, reverse representability and
/// rename) goes through this list, never a
/// `contains("cave_vines")` / `contains("with_berries")`
/// substring guess, so a hybrid or future data id
/// merely containing the name cannot inherit berries
/// behaviour it was never audited for.
fn is_cave_vines_bedrock(short: &str) -> bool {
    matches!(short, "cave_vines"
        | "cave_vines_body_with_berries"
        | "cave_vines_head_with_berries")
}
/// Java piston-arm block -> the Bedrock arm block.
/// Exact Java 1.21.50 id list only -- `piston_head`
/// (facing/short/type) and `moving_piston`
/// (facing/type), stickiness a `type=normal|sticky`
/// property there and a name split in Bedrock
/// (`piston_arm_collision` /
/// `sticky_piston_arm_collision`) -- never a
/// `piston` substring/suffix guess: name translation
/// canonicalised both ids to the normal arm (kept:
/// name-only has no type, like the unpowered diode),
/// but state translation had no `type` arm at all, so
/// a real `piston_head[type=sticky]` was strict
/// `None`, forward a sticky arm emitted a bare
/// `piston_head` that reverse-translated unsticky,
/// and `moving_piston[short=..]` was accepted though
/// Java gives `short` to the head alone. Shared by
/// `horizon_block_to_bedrock` and
/// `horizon_block_state_to_bedrock` so the two cannot
/// drift.
fn piston_arm_bedrock(short: &str, sticky: bool)
    -> Option<&'static str> {
    match short {
        "piston_head" | "moving_piston" => Some(if sticky {
            "sticky_piston_arm_collision"
        } else {
            "piston_arm_collision"
        }),
        _ => None,
    }
}
/// Java `lit` blocks Bedrock splits by name, as
/// (Java id, unlit Bedrock name, lit Bedrock name).
/// Exact Java 1.21.50 id list only -- the furnace
/// trio, redstone lamp/ore/deepslate ore and the
/// redstone torch (standing and wall forms) -- never
/// a `lit_`/`unlit_` prefix guess: `lit_pumpkin` is
/// the jack o'lantern and carries no Java `lit`
/// property, and a hybrid (`unlit_furnace`,
/// `lit_redstone_wall_torch`) is neither a Java id
/// nor a registered Bedrock alias. Note the plain
/// name carries opposite values across the table:
/// `furnace` is the unlit form, `redstone_torch` the
/// lit one, so name-only translation canonicalises
/// to the plain spelling either way. Shared by
/// `horizon_block_to_bedrock`,
/// `bedrock_block_state_to_horizon` and
/// `horizon_block_state_to_bedrock` (name resolution,
/// representability and the alias-contradiction
/// check) so the paths cannot drift: a consistent
/// `lit` on a registered alias spelling
/// (`lit_furnace[lit=true]`,
/// `unlit_redstone_torch[lit=false]`) crosses like
/// the powered-diode alias, where representability
/// used to refuse it along with the contradicting
/// form, and a contradicting one is strict `None`.
const LIT_NAME_SPLIT: &[(&str, &str, &str)] = &[
    ("furnace", "furnace", "lit_furnace"),
    ("blast_furnace", "blast_furnace", "lit_blast_furnace"),
    ("smoker", "smoker", "lit_smoker"),
    ("redstone_lamp", "redstone_lamp", "lit_redstone_lamp"),
    ("redstone_ore", "redstone_ore", "lit_redstone_ore"),
    ("deepslate_redstone_ore", "deepslate_redstone_ore",
        "lit_deepslate_redstone_ore"),
    ("redstone_torch", "unlit_redstone_torch", "redstone_torch"),
    ("redstone_wall_torch", "unlit_redstone_torch",
        "redstone_torch"),
];
/// Java lit block + `lit` value -> the Bedrock name
/// carrying it (`LIT_NAME_SPLIT` only).
fn lit_bedrock(short: &str, lit: bool) -> Option<&'static str> {
    LIT_NAME_SPLIT.iter()
        .find(|(java, _, _)| *java == short)
        .map(|(_, unlit, lit_name)| {
            if lit { *lit_name } else { *unlit }
        })
}
/// The `lit` value a registered Bedrock name in
/// `LIT_NAME_SPLIT` already carries, if any. The
/// Java wall form is not a Bedrock name and returns
/// `None`; its `lit` resolves through `lit_bedrock`.
fn lit_carried_by_name(short: &str) -> Option<bool> {
    LIT_NAME_SPLIT.iter().find_map(|(_, unlit, lit_name)| {
        if *lit_name == short { Some(true) }
        else if *unlit == short { Some(false) }
        else { None }
    })
}
/// The `inverted` value a registered Bedrock daylight
/// detector name already carries, if any. Exact pair
/// only -- `daylight_detector` (the Java id and the
/// plain Bedrock form) and its registered alias
/// `daylight_detector_inverted`, both in `data/` with
/// `redstone_signal` 0..=15 -- never an `_inverted`
/// suffix guess: a hybrid (`inverted_daylight_detector`,
/// `daylight_detector_inverted_inverted`) is neither a
/// Java id nor a registered Bedrock alias. Shared by
/// `bedrock_block_state_to_horizon` and
/// `horizon_block_state_to_bedrock`
/// (representability and the alias-contradiction
/// check) so the paths cannot drift: a consistent
/// `inverted` on the alias spelling
/// (`daylight_detector_inverted[inverted=true]`)
/// crosses like the lit/powered-diode aliases, where
/// representability used to refuse it along with the
/// contradicting form, and a contradicting one is
/// strict `None`.
fn inverted_carried_by_name(short: &str) -> Option<bool> {
    match short {
        "daylight_detector" => Some(false),
        "daylight_detector_inverted" => Some(true),
        _ => None,
    }
}
/// The `powered` value a registered Bedrock diode
/// name already carries, if any. Exact pairs only --
/// `powered_repeater`/`unpowered_repeater` and
/// `powered_comparator`/`unpowered_comparator`, all
/// four in `data/` (repeater: `cardinal_direction`
/// + `repeater_delay`; comparator:
/// `cardinal_direction` + `output_lit_bit` +
/// `output_subtract_bit`) and no plain
/// `repeater`/`comparator` block -- never a
/// `powered_`/`unpowered_` prefix guess: a hybrid
/// (`powered_daylight_detector`,
/// `unpowered_redstone_torch`) is neither a Java id
/// nor a registered Bedrock alias. Shared by
/// `bedrock_block_state_to_horizon` (the `powered`
/// property and the diode facing inversion) and
/// `horizon_block_state_to_bedrock`
/// (representability, the alias-contradiction check
/// and the facing inversion) so the paths cannot
/// drift: a consistent `powered` on an alias
/// spelling (`powered_repeater[powered=true]`)
/// crosses like the lit/daylight aliases, a
/// contradicting one is strict `None`, and the
/// repeater-only `locked` drop keys off the exact
/// repeater pair, so it crosses on the aliases as
/// on the Java id but never on a comparator.
fn powered_carried_by_name(short: &str) -> Option<bool> {
    match short {
        "powered_repeater" | "powered_comparator" => Some(true),
        "unpowered_repeater" | "unpowered_comparator" => Some(false),
        _ => None,
    }
}
/// The `level` value a registered Bedrock light-block
/// name already carries, if any. Exact list only --
/// `light_block_0`..=`light_block_15`, all sixteen in
/// `data/` with no state keys (the level is the name
/// split; the bare `light_block` is the item form
/// only, no such block) -- never a `light_block_`
/// prefix guess: a hybrid (`light_block_16`,
/// `light_block_05`, `light_block_banana`) is neither
/// a Java id nor a registered Bedrock alias. Shared
/// by `bedrock_block_state_to_horizon` (the forward
/// `level` property, which used to strip the prefix)
/// and `horizon_block_state_to_bedrock`
/// (representability and the alias-contradiction
/// check) so the paths cannot drift: a consistent
/// `level` on an alias spelling
/// (`light_block_5[level=5]`) crosses like the
/// lit/daylight/diode aliases, where
/// representability used to refuse it along with the
/// contradicting form, and a contradicting one is
/// strict `None`.
fn light_level_carried_by_name(short: &str) -> Option<i64> {
    Some(match short {
        "light_block_0" => 0,
        "light_block_1" => 1,
        "light_block_2" => 2,
        "light_block_3" => 3,
        "light_block_4" => 4,
        "light_block_5" => 5,
        "light_block_6" => 6,
        "light_block_7" => 7,
        "light_block_8" => 8,
        "light_block_9" => 9,
        "light_block_10" => 10,
        "light_block_11" => 11,
        "light_block_12" => 12,
        "light_block_13" => 13,
        "light_block_14" => 14,
        "light_block_15" => 15,
        _ => return None,
    })
}

impl Registry {
    pub fn entity(&self, id: &str) -> Option<&EntityDef> {
        let full = horizon_items::recipe_sources::qualified(id);
        self.entity_by_id.get(&full).map(|&i| &self.entities[i])
    }

    /// Canonical Bedrock short name for a renamed Java
    /// block id: reverse of the single owner, probed over
    /// the registered names at load. Double slabs are not
    /// here (a Java slab name-resolves to its single form);
    /// `double_slab_bedrock` owns that direction.
    fn unrenamed_block(&self, java: &str) -> Option<&str> {
        self.java_block_reverse.get(java).map(String::as_str)
    }
    /// Registered Bedrock double form of a Java slab id,
    /// plus the registered single alias `normal_stone_slab`
    /// (the owner maps it to `stone_slab`, whose double
    /// form this returns). `None` for a double alias itself
    /// (it already carries `type=double`; see
    /// `double_slab_java`) and for invented/legacy slab
    /// spellings (identity in the owner, absent from the
    /// probed reverse map).
    fn double_slab_bedrock(&self, short: &str) -> Option<String> {
        if double_slab_java(short).is_some() {
            return None;
        }
        let java = horizon_items::blocks::bedrock_java_name(short);
        self.java_double_slab_reverse.get(java).cloned()
    }

    /// Horizon block id for a Bedrock block that exists in `data/`.
    pub fn bedrock_block_to_horizon(&self, name: &str) -> Option<String> {
        let short = short_id(name);
        if AUX_DEPENDENT.contains(&short) || bedrock_only(short)
            || !prefixed_contains(&self.blocks, name, short) {
            return None;
        }
        let to = horizon_items::blocks::bedrock_java_name(short);
        Some(minecraft_id(to))
    }
    /// Bedrock block id for a Horizon block; `None` when the Bedrock
    /// registry has no such block (Java-only id). Ambiguous Java ids
    /// resolve to the canonical Bedrock form (furnace, not lit_furnace;
    /// snow -> snow_layer, snow_block -> snow).
    pub fn horizon_block_to_bedrock(&self, name: &str) -> Option<String> {
        let short = short_id(name);
        // A Bedrock-only id (allow, element_*, hard_*, education)
        // is not a Horizon block, however real it is in `data/`:
        // identity-mapping it here would invent the Java id the
        // forward map refuses to produce. The aux-generic forms
        // (`bed`, `standing_banner`, `wall_banner` -- the three
        // block entries of `AUX_DEPENDENT`) are the same: no
        // Java block carries the bare generic name (colour is
        // aux/block-entity data), the forward map and the state
        // translator already refuse them, and identity here
        // invented `minecraft:bed` as a Horizon block. Coloured
        // forms cross via the aux APIs, never name-only.
        // Registered Bedrock alias spellings (lit_furnace,
        // snow_layer) still cross identity-style, per the
        // module strictness conventions.
        if bedrock_only(short) || AUX_DEPENDENT.contains(&short) {
            return None;
        }
        let cand = match short {
            "snow" => "snow_layer",
            "snow_block" => "snow",
            // Canonical unpowered forms; powered_* only via state API.
            "repeater" => "unpowered_repeater",
            "comparator" => "unpowered_comparator",
            // Name-only light has no level: state API picks light_block_N.
            "light" => return None,
            // Piston arms Bedrock splits by stickiness:
            // the exact Java list only
            // (`piston_arm_bedrock`); name-only has no
            // `type`, so the canonical normal arm, like
            // the unpowered diode above.
            _ if piston_arm_bedrock(short, false).is_some() =>
                piston_arm_bedrock(short, false).unwrap(),
            "wall_torch" => "torch",
            "redstone_wall_torch" => "redstone_torch",
            "soul_wall_torch" => "soul_torch",
            // Lit name-split blocks (`LIT_NAME_SPLIT`):
            // name-only has no `lit`, so the plain
            // spelling canonicalises -- the unlit form
            // for the furnace/lamp/ore rows, the lit
            // form for `redstone_torch` above. The
            // registered `lit_*`/`unlit_*` alias
            // spellings still cross identity-style via
            // the identity arm below.
            _ if lit_bedrock(short, false).is_some() =>
                short,
            "attached_melon_stem" => "melon_stem",
            "attached_pumpkin_stem" => "pumpkin_stem",
            "tall_seagrass" => "seagrass",
            // Java splits air (cave/void) and kelp (plant body);
            // Bedrock has the single `air` / `kelp` (kelp_age
            // carries the growth the Java split encodes in name).
            "cave_air" | "void_air" => "air",
            "kelp_plant" => "kelp",
            "grass" => "short_grass",
            // Identity would land on Bedrock `stone_stairs`, which
            // is the COBBLESTONE stairs (Java `cobblestone_stairs`
            // via the owner list); Java smooth `stone_stairs` is
            // Bedrock `normal_stone_stairs`.
            "stone_stairs" => "normal_stone_stairs",
            // Identity would land on bare Bedrock `stonecutter`,
            // which carries no state keys; the placed,
            // facing-carrying form (and the creative catalog
            // entry) is `stonecutter_block`, Java `stonecutter`
            // via the owner list.
            "stonecutter" => "stonecutter_block",
            // Wall variants Bedrock folds into one block: the
            // exact Java list only (`wall_variant_bedrock`),
            // never the `*_wall_hanging_sign` / `*_wall_head`
            // suffix alone.
            _ if wall_variant_bedrock(short).is_some() =>
                wall_variant_bedrock(short).unwrap(),
            // Potted plants Bedrock folds into `flower_pot`:
            // the exact Java list only (`potted_bedrock`),
            // never the `potted_` prefix alone.
            _ if potted_bedrock(short).is_some() =>
                potted_bedrock(short).unwrap(),
            // Filled cauldrons Bedrock folds into `cauldron`:
            // the exact Java list only
            // (`filled_cauldron_bedrock`), never the
            // `_cauldron` suffix alone.
            _ if filled_cauldron_bedrock(short).is_some() =>
                filled_cauldron_bedrock(short).unwrap(),
            // Cave vines Bedrock splits by berries: the
            // exact Java list only (`cave_vines_bedrock`)
            // to the berry-less form, never the first
            // reverse owner match (which invented
            // berries on the body form).
            _ if cave_vines_bedrock(short).is_some() =>
                cave_vines_bedrock(short).unwrap(),
            // Identity wins when Bedrock has it too (short_grass,
            // furnace, comparator); renames only fill real gaps.
            _ if prefixed_contains(&self.blocks, name, short) => short,
            // Renamed Java ids (oak/dark-oak and every other
            // wood's `*_sign` included) resolve through the
            // owner reverse probed at load, never a suffix
            // alone: `darkoak_sign` -- neither a Java id
            // (`dark_oak_sign`) nor a registered Bedrock
            // alias (`darkoak_standing_sign`) -- has no
            // reverse entry and fails existence below.
            _ => self.unrenamed_block(short)
                .unwrap_or(short),
        };
        let full = minecraft_id(cand);
        self.blocks.contains_key(&full).then_some(full)
    }
    pub fn bedrock_item_to_horizon(&self, name: &str) -> Option<String> {
        let short = short_id(name);
        if AUX_DEPENDENT.contains(&short) || bedrock_only(short)
            || !prefixed_contains(&self.item_by_name, name, short) {
            return None;
        }
        let to = renamed(ITEM_RENAMES, short)
            .or_else(|| renamed_block_java(short))
            .or_else(|| legacy_item_rename(short))
            .unwrap_or(short);
        Some(minecraft_id(to))
    }
    pub fn horizon_item_to_bedrock(&self, name: &str) -> Option<String> {
        let short = short_id(name);
        // As in `horizon_block_to_bedrock`: Bedrock-only ids and
        // the aux-generic forms (all 44 `AUX_DEPENDENT` items:
        // `wool`, `planks`, `dye`, `banner`, `spawn_egg`,
        // `boat`, ...) are not Horizon items and never
        // identity-map back -- no Java item carries the bare
        // generic name, the variant lives in aux, and the
        // forward map already refuses them name-only. The
        // specific variants (`white_wool`, `oak_planks`,
        // `red_dye`) still cross, and `resolve_item` still
        // accepts the generic spelling as a Bedrock item
        // directly; only the Horizon->Bedrock name claim is
        // refused.
        if bedrock_only(short) || AUX_DEPENDENT.contains(&short) {
            return None;
        }
        // Cave-vine body form: canonical berry-less
        // block-item (`cave_vines_bedrock`), never the
        // first reverse owner match
        // (`cave_vines_body_with_berries`).
        // Identity collisions, exact list only, mirroring
        // `horizon_block_to_bedrock`: Bedrock `snow` item
        // is the snow BLOCK (Java `snow_block`; the Java
        // `snow` layer item is Bedrock `snow_layer`), and
        // Bedrock `stone_stairs` item is the COBBLESTONE
        // stairs (Java smooth `stone_stairs` is Bedrock
        // `normal_stone_stairs`). Identity-first here
        // silently turned both Java items into the wrong
        // Bedrock item, breaking the forward round-trip
        // (`snow_layer` -> `snow` -> `snow`,
        // `normal_stone_stairs` -> `stone_stairs` ->
        // `stone_stairs`). The registered alias spellings
        // (`snow_layer`, `normal_stone_stairs`) still
        // cross identity-style below, and the block map's
        // `stonecutter` arm is deliberately NOT copied:
        // bare `stonecutter` is the correct Bedrock item
        // form (`stonecutter_block` is the placed form).
        let cand = if let Some(c) = cave_vines_bedrock(short) {
            c
        } else if let Some(c) = match short {
            "snow" => Some("snow_layer"),
            "snow_block" => Some("snow"),
            "stone_stairs" => Some("normal_stone_stairs"),
            "cobblestone_stairs" => Some("stone_stairs"),
            _ => None,
        } {
            c
        } else if prefixed_contains(&self.item_by_name, name, short) {
            short
        } else {
            unrenamed(ITEM_RENAMES, short)
                .or_else(|| self.unrenamed_block(short))
                .unwrap_or(short)
        };
        let full = minecraft_id(cand);
        self.item_by_name.contains_key(&full).then_some(full)
    }
    pub fn bedrock_entity_to_horizon(&self, name: &str) -> Option<String> {
        // Judge and render from the canonical registered
        // id, not the caller's spelling: `entity` (via
        // `qualified`) trims/lowercases/defaults the
        // namespace, so judging the raw short let
        // `NPC`/` player ` bypass the Bedrock-only list
        // and rendered non-canonical ids (`minecraft:COW`,
        // `minecraft: cow `) no lookup could match.
        let def = self.entity(name)?;
        let short = short_id(&def.id);
        if BEDROCK_ONLY_ENTITIES.contains(&short) {
            return None;
        }
        let to = renamed(ENTITY_RENAMES, short).unwrap_or(short);
        Some(minecraft_id(to))
    }
    pub fn horizon_entity_to_bedrock(&self, name: &str) -> Option<String> {
        let short = short_id(name);
        // Bedrock-only actors (npc, agent, generic boat, ...) are
        // not Horizon entities; the wood-boat arms below produce
        // the generic Bedrock actor from a real Java id, which is
        // a different, documented lossy mapping.
        if BEDROCK_ONLY_ENTITIES.contains(&short) { return None; }
        // villager/zombie_villager: both v1 and v2 exist in Bedrock;
        // v2 is the live one (has_spawn_egg), prefer it.
        let cand = match short {
            "villager" => "villager_v2",
            "zombie_villager" => "zombie_villager_v2",
            // Java splits boats by wood; Bedrock actor is generic
            // (wood lives in entity data, lossy on purpose). The
            // exact Java 1.21.50 boat/raft ids only (the wood
            // lists of the `boat`/`chest_boat` aux families plus
            // the bamboo rafts): a suffix match alone accepted
            // invented ids (`does_not_exist_boat`, bare
            // `chest_raft`, foreign-namespace `foo:oak_boat`)
            // as the generic actor.
            "oak_chest_boat" | "spruce_chest_boat"
            | "birch_chest_boat" | "jungle_chest_boat"
            | "acacia_chest_boat" | "dark_oak_chest_boat"
            | "mangrove_chest_boat" | "cherry_chest_boat"
            | "pale_oak_chest_boat" | "bamboo_chest_raft" =>
                "chest_boat",
            "oak_boat" | "spruce_boat" | "birch_boat"
            | "jungle_boat" | "acacia_boat" | "dark_oak_boat"
            | "mangrove_boat" | "cherry_boat" | "pale_oak_boat"
            | "bamboo_raft" => "boat",
            _ => unrenamed(ENTITY_RENAMES, short).unwrap_or(short),
        };
        let full = minecraft_id(cand);
        self.entity_by_id.contains_key(&full).then_some(full)
    }
}

// ---------------------------------------------------------------------
// Block-state translation Bedrock <-> Horizon (Java properties)
// ---------------------------------------------------------------------

/// Horizon (Java-shaped) block state: `minecraft:oak_stairs` +
/// sorted `facing=north,half=bottom,...` properties.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HorizonBlockState {
    pub name: String,
    pub props: Vec<(String, String)>,
}
impl HorizonBlockState {
    pub fn get(&self, key: &str) -> Option<&str> {
        self.props.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }
    /// `minecraft:oak_stairs[facing=north,half=bottom]` (bare name
    /// when no properties), the form Horizon templates/commands use.
    pub fn to_key(&self) -> String {
        if self.props.is_empty() { return self.name.clone(); }
        // One exact-sized allocation, written in place:
        // the old form allocated a `String` per property
        // plus the joined inner string and the outer
        // `format!` (props + 2 allocations) for a key
        // templates/commands build repeatedly. Capacity
        // is name + brackets + `k=v` per property +
        // separating commas, so no reallocation either.
        // Byte-for-byte the same key, property order
        // included (sorting stays `parse`/translator
        // business, not this renderer's).
        let cap = self.name.len() + 2
            + self.props.iter()
                .map(|(k, v)| k.len() + v.len() + 1)
                .sum::<usize>()
            + self.props.len() - 1;
        let mut out = String::with_capacity(cap);
        out.push_str(&self.name);
        out.push('[');
        for (i, (k, v)) in self.props.iter().enumerate() {
            if i > 0 { out.push(','); }
            out.push_str(k);
            out.push('=');
            out.push_str(v);
        }
        out.push(']');
        out
    }
    /// Parse `minecraft:x[a=b,c=d]` / bare `x` (bare names gain
    /// the `minecraft:` namespace). Strict: None on malformed
    /// input -- empty `[]`, a duplicated property, whitespace or
    /// uppercase inside the id/key/value, an empty namespace or
    /// path, or stray brackets. Horizon/Java ids and property
    /// keys/values are `[a-z0-9_./-]` / `[a-z0-9_]`; anything
    /// else is not a state string this server emits or accepts
    /// (surrounding whitespace and spaces around `=`/`,` are
    /// still tolerated for hand-written template text).
    pub fn parse(text: &str) -> Option<Self> {
        fn id_ok(s: &str, extra: &str) -> bool {
            !s.is_empty() && s.chars().all(|c| c.is_ascii_lowercase()
                || c.is_ascii_digit() || c == '_' || extra.contains(c))
        }
        let text = text.trim();
        let (name, mut props) = match text.split_once('[') {
            Some((n, rest)) => {
                let rest = rest.strip_suffix(']')?;
                if rest.is_empty() { return None; }
                let mut props: Vec<(String, String)> = Vec::new();
                for pair in rest.split(',') {
                    let (k, v) = pair.split_once('=')?;
                    let (k, v) = (k.trim(), v.trim());
                    if !id_ok(k, "") || !id_ok(v, "")
                        || props.iter().any(|(x, _)| x == k) {
                        return None;
                    }
                    props.push((k.to_string(), v.to_string()));
                }
                (n.trim().to_string(), props)
            }
            None => (text.to_string(), Vec::new()),
        };
        let name = match name.split_once(':') {
            Some((ns, path)) => {
                if !id_ok(ns, ".-") || !id_ok(path, "./-") {
                    return None;
                }
                name
            }
            None => {
                if !id_ok(&name, "./-") { return None; }
                format!("minecraft:{name}")
            }
        };
        // Canonical form is sorted properties (struct doc;
        // the forward translator sorts too): without this,
        // `x[half=top,facing=north]` and
        // `x[facing=north,half=top]` parsed to unequal
        // states with different `to_key()` strings, so a
        // hand-written template state never compared equal
        // to the same state produced by translation.
        props.sort();
        Some(HorizonBlockState { name, props })
    }
}

/// Canonical Bedrock block state produced by reverse translation.
#[derive(Clone, Debug, PartialEq)]
pub struct BedrockBlockState {
    pub name: String,
    /// Full canonical state (every key of the block, default-filled).
    pub states: Vec<(String, StateValue)>,
    pub index: usize,
    pub runtime_id: i32,
}

const CARDINALS: [&str; 4] = ["north", "east", "south", "west"];
/// Per-side Bedrock state keys in `CARDINALS` order, and the
/// chiseled-bookshelf slot keys in slot order. Static tables
/// so both state translators look these up without building
/// a `format!` string per side/slot on every call (the
/// forward wall loop alone allocated eight strings even for
/// a block with no wall keys).
const WALL_CONNECTION_KEYS: [&str; 4] = [
    "wall_connection_type_north", "wall_connection_type_east",
    "wall_connection_type_south", "wall_connection_type_west",
];
const PALE_MOSS_CARPET_SIDE_KEYS: [&str; 4] = [
    "pale_moss_carpet_side_north", "pale_moss_carpet_side_east",
    "pale_moss_carpet_side_south", "pale_moss_carpet_side_west",
];
const SLOT_OCCUPIED_KEYS: [&str; 6] = [
    "slot_0_occupied", "slot_1_occupied", "slot_2_occupied",
    "slot_3_occupied", "slot_4_occupied", "slot_5_occupied",
];
fn face_name(i: i64) -> Option<&'static str> {
    Some(match i { 0 => "down", 1 => "up", 2 => "north", 3 => "south",
        4 => "west", 5 => "east", _ => return None })
}
fn face_of(s: &str) -> Option<i64> {
    Some(match s { "down" => 0, "up" => 1, "north" => 2, "south" => 3,
        "west" => 4, "east" => 5, _ => return None })
}
fn direction_name(i: i64) -> Option<&'static str> {
    Some(match i { 0 => "south", 1 => "west", 2 => "north", 3 => "east",
        _ => return None })
}
fn direction_of(s: &str) -> Option<i64> {
    Some(match s { "south" => 0, "west" => 1, "north" => 2, "east" => 3,
        _ => return None })
}
/// Bedrock `coral_direction` (wall fans only): 0=west,
/// 1=east, 2=north, 3=south -- deliberately not
/// `direction_name` (see module doc).
fn coral_direction_name(i: i64) -> Option<&'static str> {
    Some(match i { 0 => "west", 1 => "east", 2 => "north",
        3 => "south", _ => return None })
}
fn coral_direction_of(s: &str) -> Option<i64> {
    Some(match s { "west" => 0, "east" => 1, "north" => 2,
        "south" => 3, _ => return None })
}
fn weirdo_name(i: i64) -> Option<&'static str> {
    Some(match i { 0 => "east", 1 => "west", 2 => "south", 3 => "north",
        _ => return None })
}
fn weirdo_of(s: &str) -> Option<i64> {
    Some(match s { "east" => 0, "west" => 1, "south" => 2, "north" => 3,
        _ => return None })
}
fn opposite(s: &str) -> &str {
    match s { "north" => "south", "south" => "north",
        "east" => "west", "west" => "east", other => other }
}
fn bool_str(b: bool) -> String { if b { "true".into() } else { "false".into() } }

/// Java mushroom face order used by the pattern tables below.
/// Canonical shared copy (`pub(crate)`): `structures` and
/// `block_tick` import these tables/helpers; no duplicate copy
/// remains in either file.
pub(crate) const HUGE_MUSHROOM_FACES: [&str; 6] =
    ["down", "up", "north", "south", "west", "east"];
/// (pattern, faces carrying cap/stem texture), faces in
/// `HUGE_MUSHROOM_FACES` order. Bedrock `huge_mushroom_bits`
/// is this 0..=15 texture-pattern enum (wiki, Mushroom Block
/// data values), not a face mask: 0 pores everywhere, 1..=9
/// cap on top plus the listed sides, 10 stem sides with pore
/// top/bottom, 14 cap everywhere, 15 stem everywhere, and
/// 11..=13 pore placeholders. This is the single canonical
/// table: the strict translator, the `structures` template
/// snap and `block_tick` all call `huge_mushroom_pattern` /
/// `huge_mushroom_faces` here, so the paths cannot drift.
pub(crate) const HUGE_MUSHROOM_CAP_PATTERNS: &[(i64, [bool; 6])] = &[
    (0, [false, false, false, false, false, false]),
    (1, [false, true, true, false, true, false]),
    (2, [false, true, true, false, false, false]),
    (3, [false, true, true, false, false, true]),
    (4, [false, true, false, false, true, false]),
    (5, [false, true, false, false, false, false]),
    (6, [false, true, false, false, false, true]),
    (7, [false, true, false, true, true, false]),
    (8, [false, true, false, true, false, false]),
    (9, [false, true, false, true, false, true]),
    (14, [true, true, true, true, true, true]),
];
pub(crate) const HUGE_MUSHROOM_STEM_PATTERNS: &[(i64, [bool; 6])] = &[
    (0, [false, false, false, false, false, false]),
    (10, [false, false, true, true, true, true]),
    (15, [true, true, true, true, true, true]),
];

/// Java mushroom face booleans -> Bedrock `huge_mushroom_bits`
/// pattern. Cap blocks only take cap/pore patterns
/// (0, 1..=9, 14), the stem block only pore/stem patterns
/// (0, 10, 15). Java combos Bedrock cannot represent (cap on
/// opposite sides, cap everywhere but the bottom, stem
/// top/bottom only, ...) map to the nearest pattern by
/// weighted face disagreement (side faces weigh 2, top/bottom
/// 1, so an exposed cap side is preserved over the top; ties
/// keep the lower pattern). Never a mask value: all faces
/// true is 14 (cap) / 15 (stem), not 63.
pub(crate) fn huge_mushroom_pattern(stem: bool, faces: [bool; 6]) -> i64 {
    let weight = [1, 1, 2, 2, 2, 2];
    let mut best = (i64::MAX, 0);
    let patterns = if stem { HUGE_MUSHROOM_STEM_PATTERNS }
        else { HUGE_MUSHROOM_CAP_PATTERNS };
    for &(pattern, want) in patterns {
        let cost: i64 = (0..6)
            .filter(|&i| faces[i] != want[i])
            .map(|i| weight[i]).sum();
        if cost < best.0 {
            best = (cost, pattern);
        }
    }
    best.1
}

/// Bedrock `huge_mushroom_bits` pattern -> Java face
/// booleans, the inverse of `huge_mushroom_pattern` for the
/// patterns that block kind can take. The pore placeholders
/// 11..=13 (and any non-canonical value, unreachable from a
/// canonical state) expand to pores on every face, like 0.
pub(crate) fn huge_mushroom_faces(pattern: i64) -> [bool; 6] {
    for &(p, faces) in HUGE_MUSHROOM_CAP_PATTERNS.iter()
        .chain(HUGE_MUSHROOM_STEM_PATTERNS.iter()) {
        if p == pattern {
            return faces;
        }
    }
    [false; 6]
}

/// Java `potted_*` plants at 1.21.50 (the flower-pot contents;
/// `azalea_bush`/`flowering_azalea_bush`/`dead_bush` are the
/// potted spellings, not block ids). Reverse name and state
/// translation map exactly these onto Bedrock `flower_pot`
/// (plant lost, documented lossy, via `potted_bedrock`); a
/// prefix match alone accepted invented ids (`potted_stone`,
/// `potted_does_not_exist`) as a pot.
const POTTED_JAVA_PLANTS: &[&str] = &[
    "oak_sapling", "spruce_sapling", "birch_sapling",
    "jungle_sapling", "acacia_sapling", "dark_oak_sapling",
    "cherry_sapling", "pale_oak_sapling", "mangrove_propagule",
    "azalea_bush", "flowering_azalea_bush", "fern", "dandelion",
    "poppy", "blue_orchid", "allium", "azure_bluet", "red_tulip",
    "orange_tulip", "white_tulip", "pink_tulip", "oxeye_daisy",
    "cornflower", "lily_of_the_valley", "wither_rose",
    "torchflower", "pitcher_plant", "open_eyeblossom",
    "closed_eyeblossom", "red_mushroom", "brown_mushroom",
    "crimson_fungus", "warped_fungus", "crimson_roots",
    "warped_roots", "dead_bush", "cactus", "bamboo",
];

/// One value of a canonical state by key. Linear over
/// `state_keys` (a handful per block): building a `HashMap`
/// of the state on every forward translation allocated and
/// hashed every key just to answer these lookups.
/// `rposition` keeps the former map's last-wins behaviour
/// if data ever carried a duplicated key.
fn canonical_state_value<'a>(
    def: &'a BlockDef, state: &'a [StateValue], key: &str,
) -> Option<&'a StateValue> {
    def.state_keys.iter().rposition(|k| k == key)
        .map(|i| &state[i])
}

impl Registry {
    /// Full Bedrock block state -> Horizon state. `plain` may omit
    /// keys (defaults fill), but unknown keys / non-canonical
    /// combinations / aux-colour blocks (bed, banners) / Bedrock-only
    /// blocks return None. Properties Bedrock cannot represent are
    /// not invented.
    pub fn bedrock_block_state_to_horizon(
        &self, name: &str, plain: &[(String, StateValue)],
    ) -> Option<HorizonBlockState> {
        // A full `minecraft:` id (the form every internal
        // caller passes) is already the map key: look it up
        // in place instead of formatting a fresh copy of it
        // on every translation. Bare and foreign-namespace
        // names keep the old route (`minecraft:{name}`, so
        // `foo:stone` still resolves to nothing).
        let def = if name.starts_with("minecraft:") {
            self.blocks.get(name)?
        } else {
            self.blocks.get(&format!("minecraft:{name}"))?
        };
        let idx = def.strict_state_index(plain)?;
        self.bedrock_state_index_to_horizon(def, idx)
    }

    /// Forward translation of an already-resolved canonical
    /// state. `bedrock_runtime_to_horizon` knows the index
    /// from `by_hash`; routing it through the plain-overrides
    /// entry point cloned every key/value and re-ran
    /// `state_index`'s scan just to rediscover that index.
    fn bedrock_state_index_to_horizon(
        &self, def: &BlockDef, idx: usize,
    ) -> Option<HorizonBlockState> {
        // Borrowed from `def` (no clone): every use below
        // only reads the short name.
        let short = short_id(&def.name);
        let state = &def.states[idx];
        let lookup = |k: &str| canonical_state_value(def, state, k);
        let int = |k: &str| match lookup(k) {
            Some(StateValue::Int(i)) => Some(*i), _ => None };
        let text = |k: &str| match lookup(k) {
            Some(StateValue::Str(s)) => Some(s.as_str()), _ => None };
        let bit = |k: &str| int(k).map(|i| i != 0);

        // Name-split branches rewrite `horizon` directly;
        // a parallel short-name copy was allocated (and
        // re-formatted back) on every translation.
        let mut horizon = self.bedrock_block_to_horizon(&def.name)?;
        let mut props: Vec<(String, String)> = Vec::new();
        let set = |props: &mut Vec<(String, String)>, k: &str, v: String| {
            if let Some(slot) = props.iter_mut().find(|(x, _)| x == k) {
                slot.1 = v;
            } else { props.push((k.to_string(), v)); }
        };

        // Name-carrying state first.
        // Double is a name split in Bedrock, the Java
        // slab `type` property: the exact
        // owner double-slab arms only, never a
        // `_double_slab` suffix guess.
        if double_slab_java(short).is_some() {
            set(&mut props, "type", "double".into());
        }
        // Lit is a name split in Bedrock, a Java
        // property: the exact `LIT_NAME_SPLIT` table
        // only, never a `lit_` prefix (`lit_pumpkin`
        // is the jack o'lantern, no `lit` property).
        if let Some(lit) = lit_carried_by_name(short) {
            set(&mut props, "lit", bool_str(lit));
        }
        // Inversion is a name split in Bedrock, a Java
        // property: the exact daylight pair only
        // (`inverted_carried_by_name`), never an
        // `_inverted` suffix guess.
        if let Some(inverted) = inverted_carried_by_name(short) {
            set(&mut props, "inverted", bool_str(inverted));
        }
        // Power is a name split in Bedrock, a Java
        // property: the exact diode pairs only
        // (`powered_carried_by_name`), never a
        // `powered_`/`unpowered_` prefix guess.
        if let Some(powered) = powered_carried_by_name(short) {
            set(&mut props, "powered", bool_str(powered));
        }
        match short {
            // Stickiness is a name split in Bedrock, the
            // Java `type` property on `piston_head`;
            // without it a sticky arm reverse-translated
            // to the normal arm.
            "piston_arm_collision" =>
                set(&mut props, "type", "normal".into()),
            "sticky_piston_arm_collision" =>
                set(&mut props, "type", "sticky".into()),
            "cauldron" => {
                let fill = int("fill_level").unwrap_or(0);
                if fill > 0 {
                    let liquid = text("cauldron_liquid").unwrap_or("water");
                    horizon = format!("minecraft:{liquid}_cauldron");
                    set(&mut props, "level", ((fill + 1) / 2).clamp(1, 3).to_string());
                }
            }
            "seagrass" => match text("sea_grass_type") {
                Some("double_bot") | Some("double_top") => {
                    horizon = "minecraft:tall_seagrass".into();
                    set(&mut props, "half",
                        if text("sea_grass_type") == Some("double_top") {
                            "upper".into() } else { "lower".into() });
                }
                _ => {}
            },
            // Stem attachment is a name split in Java: Bedrock
            // `melon_stem`/`pumpkin_stem` (data: facing_direction
            // 0..=5 + growth 0..=7, default facing 0) is Java
            // `melon_stem[age=growth]` while unattached
            // (facing 0/1) and `attached_melon_stem[facing=..]`
            // (cardinal facing 2..=5, no age property) once it
            // points at its fruit. Emitting the plain name with
            // both `age` and `facing` (the old generic path)
            // produced a state Java does not have.
            "melon_stem" | "pumpkin_stem" => {
                if let Some(f) = int("facing_direction")
                    .and_then(face_name)
                    .filter(|f| CARDINALS.contains(f)) {
                    horizon = format!("minecraft:attached_{short}");
                    set(&mut props, "facing", f.to_string());
                }
            }
            _ => {}
        }
        // Level is a name split in Bedrock, a Java
        // property: the exact `light_block_0..=15`
        // list only (`light_level_carried_by_name`),
        // never a `light_block_` prefix strip.
        if let Some(level) = light_level_carried_by_name(short) {
            set(&mut props, "level", level.to_string());
        }
        // Torch wall/standing is a name split in Java.
        if matches!(short, "torch" | "redstone_torch"
            | "unlit_redstone_torch" | "soul_torch") {
            match text("torch_facing_direction") {
                Some("top") | None => {}
                Some(f) if CARDINALS.contains(&f) => {
                    // Lean = Java facing, direct (see module doc;
                    // this used to invert, disagreeing with
                    // structures/block_tick and placement).
                    horizon = match short {
                        "torch" => "minecraft:wall_torch".into(),
                        "soul_torch" => "minecraft:soul_wall_torch".into(),
                        _ => "minecraft:redstone_wall_torch".into(),
                    };
                    set(&mut props, "facing", f.to_string());
                }
                _ => {}
            }
        }
        // Hanging sign: Bedrock attachment/hanging vs Java name split.
        if short.ends_with("_hanging_sign") {
            if bit("hanging") == Some(false) {
                horizon = horizon
                    .replace("_hanging_sign", "_wall_hanging_sign");
                // Canonical up/down facing_direction combos are
                // unreachable for a wall sign, but the registry
                // enumerates them: never emit the wall name
                // without its Java `facing` -- default-fill
                // north, Java's default, like the unreachable
                // pink-petals growth saturates. Cardinal values
                // set `facing` in the generic path below.
                if !matches!(int("facing_direction"), Some(2..=5)) {
                    set(&mut props, "facing", "north".into());
                }
            } else {
                set(&mut props, "attached",
                    bool_str(bit("attached_bit").unwrap_or(false)));
            }
            // Ceiling form only: wall hanging signs have Java
            // `facing`, not `rotation` (set below from
            // facing_direction); ceiling signs have no `facing`.
            if bit("hanging") != Some(false) {
                if let Some(r) = int("ground_sign_direction") {
                    set(&mut props, "rotation", r.rem_euclid(16).to_string());
                }
            }
        }

        // Facing, in priority order (only first source wins).
        // Borrowed (state string or static table name):
        // owned only if a `facing` property is actually set.
        let facing: Option<&str> =
            text("minecraft:cardinal_direction")
            .or_else(|| text("minecraft:facing_direction"))
            .or_else(|| int("weirdo_direction").and_then(weirdo_name))
            .or_else(|| int("direction").and_then(direction_name).map(|s| {
                // Cocoa direction is the log face; Java facing points
                // at the trunk (opposite). Bell/grindstone/door etc.
                // use direction directly.
                if short == "cocoa" { opposite(s) } else { s }
            }))
            .or_else(|| text("minecraft:block_face"))
            .or_else(|| int("coral_direction").and_then(coral_direction_name))
            .or_else(|| int("facing_direction").and_then(face_name));
        // Diode cardinal is the output side; Java facing is the
        // input side (module doc), so invert for diodes only.
        let facing = if powered_carried_by_name(short).is_some() {
            facing.map(opposite)
        } else { facing };
        let is_button = short.ends_with("_button");
        let is_head = short.ends_with("_head") || short.ends_with("_skull");
        if is_button {
            // Java button: face=floor/ceiling/wall + cardinal facing.
            match int("facing_direction") {
                Some(0) => { set(&mut props, "face", "ceiling".into());
                             set(&mut props, "facing", "north".into()); }
                Some(1) => { set(&mut props, "face", "floor".into());
                             set(&mut props, "facing", "north".into()); }
                _ => { set(&mut props, "face", "wall".into());
                       if let Some(f) = facing {
                           set(&mut props, "facing", f.to_string()); } }
            }
        } else if is_head {
            // Floor heads carry rotation, wall heads are a name split
            // Bedrock does not have; facing_direction is cardinal here.
            // The canonical up/down values are unreachable for a
            // placed head: they take Java's floor default
            // rotation=0 explicitly, never east via a catch-all.
            if let Some(f) = facing {
                let rot = match f {
                    "south" => 0, "west" => 4, "north" => 8,
                    "east" => 12, _ => 0 };
                set(&mut props, "rotation", rot.to_string());
            }
        } else if short == "lever" {
            match text("lever_direction") {
                Some(d @ ("east" | "west" | "north" | "south")) => {
                    set(&mut props, "face", "wall".into());
                    set(&mut props, "facing", d.to_string());
                }
                Some(d) if d.starts_with("down_") => {
                    set(&mut props, "face", "floor".into());
                    set(&mut props, "facing",
                        if d == "down_east_west" { "east".into() } else { "north".into() });
                }
                Some(d) if d.starts_with("up_") => {
                    set(&mut props, "face", "ceiling".into());
                    set(&mut props, "facing",
                        if d == "up_east_west" { "east".into() } else { "north".into() });
                }
                _ => {}
            }
        } else if props.iter().all(|(k, _)| k != "facing") {
            if let Some(f) = facing {
                // Standing signs/banners use rotation, not facing.
                // Jigsaw facing is folded into `orientation`
                // below. Ceiling hanging signs have no Java
                // `facing`; wall hanging signs are cardinal-only
                // (canonical up/down facing_direction combos are
                // unreachable and drop the property).
                let hanging_sign = short.ends_with("_hanging_sign");
                if !(short.ends_with("_standing_sign") || short == "standing_banner"
                    || short == "jigsaw"
                    // Unattached stems have no Java `facing`
                    // (attached form set it above, name-split).
                    || matches!(short,
                        "melon_stem" | "pumpkin_stem")
                    || (hanging_sign && (bit("hanging") != Some(false)
                        || !CARDINALS.contains(&f)))) {
                    set(&mut props, "facing", f.to_string());
                }
            }
        }
        if let Some(r) = int("ground_sign_direction") {
            if !short.ends_with("_hanging_sign") {
                set(&mut props, "rotation", r.rem_euclid(16).to_string());
            }
        }
        if let Some(axis) = text("pillar_axis") {
            set(&mut props, "axis", axis.to_string());
        }
        if let Some(axis) = text("portal_axis") {
            if axis != "unknown" { set(&mut props, "axis", axis.to_string()); }
        }
        // Half / type.
        if let Some(v) = text("minecraft:vertical_half") {
            // Double slabs also carry vertical_half in Bedrock; the
            // Java type=double already set must not be overwritten.
            if props.iter().all(|(k, _)| k != "type") {
                set(&mut props, "type", v.to_string());
            }
        }
        if bit("upside_down_bit") == Some(true) {
            set(&mut props, "half", "top".into());
        } else if lookup("upside_down_bit").is_some() {
            set(&mut props, "half", "bottom".into());
        }
        if lookup("upper_block_bit").is_some() && !short.ends_with("_hanging_sign") {
            // Doors: half=upper/lower. Double plants: half=upper/lower.
            // Pale moss carpet upper is a Java-less layer flag: skip.
            if short != "pale_moss_carpet" {
                set(&mut props, "half",
                    if bit("upper_block_bit") == Some(true) {
                        "upper".into() } else { "lower".into() });
            }
        }
        // Booleans.
        let bool_map: &[(&str, &str)] = &[
            ("open_bit", "open"), ("powered_bit", "powered"),
            ("button_pressed_bit", "powered"),
            ("door_hinge_bit", "hinge"), ("occupied_bit", "occupied"),
            ("persistent_bit", "persistent"), ("in_wall_bit", "in_wall"),
            ("attached_bit", "attached"), ("disarmed_bit", "disarmed"),
            ("triggered_bit", "triggered"),
            ("conditional_bit", "conditional"), ("active", "active"),
            ("natural", "natural"), ("drag_down", "drag"),
            ("end_portal_eye_bit", "eye"), ("can_summon", "can_summon"),
            ("ominous", "ominous"), ("crafting", "crafting"),
            ("bloom", "bloom"),
            // suspended_bit (tripwire only) is Bedrock-only;
            // Java tripwire has no `suspended` property.
            ("explode_bit", "unstable"), ("tip", "tip"),
        ];
        for (bk, jk) in bool_map {
            if *bk == "attached_bit" && short.ends_with("_hanging_sign") { continue; }
            if let Some(b) = bit(bk) {
                if *jk == "hinge" {
                    set(&mut props, "hinge",
                        if b { "right".into() } else { "left".into() });
                } else {
                    set(&mut props, jk, bool_str(b));
                }
            }
        }
        if short == "lever" {
            if let Some(b) = bit("open_bit") {
                props.retain(|(k, _)| k != "open");
                set(&mut props, "powered", bool_str(b));
            }
        }
        if let Some(b) = bit("head_piece_bit") {
            set(&mut props, "part", if b { "head".into() } else { "foot".into() });
        }
        if let Some(b) = bit("toggle_bit") {
            if short == "hopper" {
                set(&mut props, "enabled", bool_str(!b));
            } else if short == "bell" {
                set(&mut props, "powered", bool_str(b));
            }
        }
        if let Some(b) = bit("extinguished") {
            set(&mut props, "lit", bool_str(!b));
        }
        if let Some(b) = bit("lit") {
            set(&mut props, "lit", bool_str(b));
        }
        if let Some(b) = bit("hanging") {
            if short == "pointed_dripstone" {
                set(&mut props, "vertical_direction",
                    if b { "down".into() } else { "up".into() });
            } else if short == "mangrove_propagule" {
                set(&mut props, "hanging", bool_str(b));
            } else if !short.ends_with("_hanging_sign")
                && short != "suspicious_sand" && short != "suspicious_gravel" {
                set(&mut props, "hanging", bool_str(b));
            }
        }
        // Integers / enums.
        if short == "pink_petals" {
            // Java flower_amount 1..=4, not age. Bedrock growth
            // 4..=7 is canonical but unreachable in vanilla;
            // saturate at 4 rather than emit an invalid amount.
            if let Some(v) = int("growth") {
                set(&mut props, "flower_amount",
                    (v + 1).clamp(1, 4).to_string());
            }
        } else if let Some(v) = int("age").or_else(|| int("growth"))
            .or_else(|| int("kelp_age")).or_else(|| int("growing_plant_age"))
            .or_else(|| int("twisting_vines_age"))
            .or_else(|| int("weeping_vines_age")) {
            // Cave-vine berries are name-carrying in Bedrock, a
            // property in Java: exact Bedrock forms only
            // (`is_cave_vines_bedrock`), never a substring.
            if is_cave_vines_bedrock(short) {
                set(&mut props, "berries", bool_str(matches!(
                    short,
                    "cave_vines_body_with_berries"
                    | "cave_vines_head_with_berries")));
            }
            // Java cave_vines_plant (body) has berries only;
            // age belongs to the head form alone. Attached
            // stems likewise carry facing only, no age (the
            // Bedrock growth of an attached canonical state
            // has nowhere to go in Java).
            if short != "cave_vines_body_with_berries"
                && !horizon.starts_with("minecraft:attached_") {
                set(&mut props, "age", v.to_string());
            }
        }
        if short == "bamboo" {
            // Java bamboo: `age` is stalk thickness
            // (0 thin / 1 thick), `stage` is the growth
            // stage (Bedrock `age_bit`). The old row
            // mapped age_bit -> age and dropped thickness,
            // so thick/age_bit=0 and thin/age_bit=1 both
            // round-tripped lossy (G1 integrator).
            if let Some(t) = text("bamboo_stalk_thickness") {
                set(&mut props, "age",
                    if t == "thick" { "1".into() }
                    else { "0".into() });
            }
            set(&mut props, "leaves", match text("bamboo_leaf_size") {
                Some("small_leaves") => "small".into(),
                Some("large_leaves") => "large".into(),
                _ => "none".into(),
            });
        }
        if let Some(b) = bit("age_bit") {
            set(&mut props, "stage", if b { "1".into() } else { "0".into() });
        }
        for (bk, jk, add) in [
            ("moisturized_amount", "moisture", 0), ("honey_level", "honey_level", 0),
            ("respawn_anchor_charge", "charges", 0),
            ("redstone_signal", "power", 0), ("repeater_delay", "delay", 1),
            ("candles", "candles", 1), ("cluster_count", "pickles", 1),
            ("bite_counter", "bites", 0), ("brushed_progress", "dusted", 0),
            ("propagule_stage", "stage", 0),
            ("composter_fill_level", "level", 0), ("height", "layers", 1),
            ("liquid_depth", "level", 0), ("stability", "distance", 0),
        ] {
            if let Some(v) = int(bk) {
                if bk == "redstone_signal"
                    && short.ends_with("_pressure_plate")
                    && !matches!(short,
                        "light_weighted_pressure_plate"
                        | "heavy_weighted_pressure_plate") {
                    // Plain plates: Java `powered`, not `power`.
                    // Weighted plates, wire and daylight detector
                    // (both forms) carry `power` = the signal.
                    set(&mut props, "powered", bool_str(v > 0));
                    continue;
                }
                set(&mut props, jk, (v + add).to_string());
            }
        }
        if let Some(v) = int("books_stored") {
            // Bitmask, not a count: the canonical range is
            // 0..=63 (six slots), so 32 is slot_5 alone and
            // 42 is slots 1/3/5. Reading it as a count made
            // every value >= 6 claim all six slots occupied
            // and collapsed distinct masks on the way back.
            for (i, key) in SLOT_OCCUPIED_KEYS.iter().enumerate() {
                set(&mut props, key, bool_str(v & (1 << i) != 0));
            }
        }
        if let Some(b) = bit("output_subtract_bit") {
            set(&mut props, "mode",
                if b { "subtract".into() } else { "compare".into() });
        }
        if let Some(b) = bit("output_lit_bit") {
            // Comparator name already carried `powered` above and
            // is the canonical split; output_lit_bit is its front
            // torch. Letting the bit overwrite broke same-name
            // round-trip for the (vanilla-unreachable) mismatched
            // canonical combos powered_comparator+output_lit=0.
            if props.iter().all(|(k, _)| k != "powered") {
                set(&mut props, "powered", bool_str(b));
            }
        }
        if let Some(v) = text("turtle_egg_count") {
            set(&mut props, "eggs", match v {
                "one_egg" => "1", "two_egg" => "2",
                "three_egg" => "3", _ => "4" }.into());
        }
        if let Some(v) = text("cracked_state") {
            set(&mut props, "hatch", match v {
                "no_cracks" => "0", "cracked" => "1", _ => "2" }.into());
        }
        for (bk, jk) in [("brewing_stand_slot_a_bit", "has_bottle_0"),
            ("brewing_stand_slot_b_bit", "has_bottle_1"),
            ("brewing_stand_slot_c_bit", "has_bottle_2")] {
            if let Some(b) = bit(bk) { set(&mut props, jk, bool_str(b)); }
        }
        if let Some(v) = text("attachment") {
            set(&mut props, "attachment", match v {
                "standing" => "floor", "hanging" => "ceiling",
                "side" => "single_wall", _ => "double_wall" }.into());
            // Grindstone uses face= instead of attachment= in Java.
            if short == "grindstone" {
                props.retain(|(k, _)| k != "attachment");
                set(&mut props, "face", match v {
                    "standing" => "floor", "hanging" => "ceiling",
                    _ => "wall" }.into());
            }
        }
        if let Some(v) = text("dripstone_thickness") {
            // Bedrock `merge` is Java `tip_merge`.
            set(&mut props, "thickness",
                if v == "merge" { "tip_merge".into() }
                else { v.to_string() });
        }
        if let Some(v) = text("big_dripleaf_tilt") {
            set(&mut props, "tilt", v.to_string());
        }
        if let Some(v) = int("sculk_sensor_phase") {
            set(&mut props, "phase", match v {
                1 => "active", 2 => "cooldown", _ => "inactive" }.into());
        }
        if let Some(v) = int("trial_spawner_state") {
            set(&mut props, "trial_spawner_state", match v {
                1 => "waiting_for_players", 2 => "active",
                3 => "waiting_for_reward_ejection",
                4 => "ejecting_reward", 5 => "cooldown",
                _ => "inactive" }.into());
        }
        if let Some(v) = text("vault_state") {
            set(&mut props, "vault_state", v.to_string());
        }
        if let Some(v) = text("orientation") {
            set(&mut props, "orientation", v.to_string());
        }
        if let Some(v) = text("structure_block_type") {
            set(&mut props, "mode", v.to_string());
        }
        if short == "jigsaw" {
            // facing_direction (front) + rotation -> Java
            // orientation front_top (module doc). Horizontal
            // fronts are always *_up in Java.
            if let Some(front) = int("facing_direction")
                .and_then(face_name) {
                let top = if CARDINALS.contains(&front) { "up" }
                    else {
                        direction_name(int("rotation").unwrap_or(0))
                            .unwrap_or("south")
                    };
                set(&mut props, "orientation",
                    format!("{front}_{top}"));
            }
        } else if let Some(v) = int("rotation") {
            set(&mut props, "rotation", v.to_string());
        }
        // Walls / pale moss carpet per-side connections.
        for ((side, wall_key), pale_key) in CARDINALS.iter()
            .zip(WALL_CONNECTION_KEYS.iter())
            .zip(PALE_MOSS_CARPET_SIDE_KEYS.iter())
        {
            if let Some(v) = text(wall_key) {
                set(&mut props, side, match v {
                    "short" => "low", other => other }.to_string());
            }
            if let Some(v) = text(pale_key) {
                set(&mut props, side, v.to_string());
            }
        }
        if let Some(b) = bit("wall_post_bit") {
            set(&mut props, "up", bool_str(b));
        }
        // Vines / multi-face bits.
        if let Some(bits) = int("vine_direction_bits") {
            for (side, m) in [("north", 1), ("east", 2), ("south", 4), ("west", 8)] {
                set(&mut props, side, bool_str(bits & m != 0));
            }
            set(&mut props, "up", "false".into());
        }
        if let Some(bits) = int("multi_face_direction_bits") {
            for (side, m) in [("down", 1), ("up", 2), ("north", 4),
                ("south", 8), ("west", 16), ("east", 32)] {
                set(&mut props, side, bool_str(bits & m != 0));
            }
        }
        if let Some(pattern) = int("huge_mushroom_bits") {
            // 0..=15 texture-pattern enum, not a face mask
            // (see `huge_mushroom_pattern`): pattern 6 is cap
            // on top+east, not the mask's up+north.
            for (side, on) in HUGE_MUSHROOM_FACES.iter()
                .zip(huge_mushroom_faces(pattern)) {
                set(&mut props, side, bool_str(on));
            }
        }
        // Rails.
        if let Some(v) = int("rail_direction") {
            set(&mut props, "shape", match v {
                1 => "east_west", 2 => "ascending_east",
                3 => "ascending_west", 4 => "ascending_north",
                5 => "ascending_south", 6 => "south_east",
                7 => "south_west", 8 => "north_west",
                9 => "north_east", _ => "north_south" }.into());
        }
        if let Some(b) = bit("rail_data_bit") {
            set(&mut props, "powered", bool_str(b));
        }
        props.sort();
        props.dedup_by(|a, b| a.0 == b.0);
        Some(HorizonBlockState { name: horizon, props })
    }

    /// Runtime hash (chunk palette id) -> Horizon state.
    pub fn bedrock_runtime_to_horizon(&self, runtime_id: i32)
        -> Option<HorizonBlockState> {
        let (name, idx) = self.by_hash.get(&runtime_id)?;
        let def = self.blocks.get(name)?;
        // The index is already canonical (`by_hash` is built
        // from `states` at load): translate it directly
        // instead of cloning it into plain overrides and
        // re-scanning for the same index.
        self.bedrock_state_index_to_horizon(def, *idx)
    }

    /// Horizon state -> canonical Bedrock state. Strict: unknown
    /// property, a known property this block cannot represent
    /// (e.g. `stone[lit=true]`, `chest[power=3]` -- the shotgun
    /// `seti`/`sets` writers below only write keys the block has,
    /// so representability is validated up front per property),
    /// a malformed/out-of-range value (`lit=banana`, `delay=0`,
    /// `hinge=banana` -- no coercion to a default), a duplicate
    /// property, a Java-only block, or a combination with no
    /// canonical Bedrock state returns None (never a silent
    /// default). Known Java-only properties are dropped:
    /// waterlogged, distance (leaves), shape (stairs), type
    /// (chest), locked (repeater), extended/short (piston/head),
    /// bottom (scaffolding), has_book (lectern),
    /// creaking_heart_state, face handled, powered on
    /// doors/trapdoors/gates (Bedrock derives it), leaves
    /// distance/persistent handled. A vanilla Horizon template
    /// state carrying those must still translate, not fail strict.
    /// Not dropped, strict None instead (Bedrock has nowhere to
    /// carry them; accepting would silently lose the value):
    /// `power` on target/sculk/calibrated sculk sensor,
    /// `powered` on note block, tripwire `suspended`, jigsaw
    /// `facing`/`rotation`, pink-petals `age`/`segment_amount`,
    /// plain-plate `power` / weighted-plate `powered`, a floor
    /// head `rotation` that is not a multiple of 4,
    /// dripstone `vertical_direction` without `thickness`, and
    /// vine `up=true` (`vine_direction_bits` carries only the
    /// four sides; forward always emits `up=false`), `level`
    /// on plain `cauldron` (only the filled forms carry it;
    /// accepting it invented a water fill from the default
    /// `cauldron_liquid`), and `age` on `kelp_plant` (only
    /// the head `kelp` carries it, like `cave_vines_plant`).
    pub fn horizon_block_state_to_bedrock(
        &self, state: &HorizonBlockState,
    ) -> Option<BedrockBlockState> {
        let short = short_id(&state.name).to_string();
        let get = |k: &str| state.get(k);
        let boolean = |k: &str| -> Option<bool> {
            match get(k) { Some("true") => Some(true),
                Some("false") => Some(false), _ => None } };
        let integer = |k: &str| get(k).and_then(|v| v.parse::<i64>().ok());

        // Name resolution with state-carrying splits.
        let mut cand: String = match short.as_str() {
            // Exact lit name-split table, shared with
            // the name map (`lit_bedrock`); an explicit
            // `lit` picks the Bedrock name carrying it,
            // never a `lit_` prefix construction. Bare
            // forms fall through to the name map's plain
            // canonical spelling, and a malformed `lit`
            // value is strict `None` in the
            // representability pass.
            _ if boolean("lit").is_some()
                && lit_bedrock(&short, boolean("lit").unwrap())
                    .is_some() =>
                lit_bedrock(&short, boolean("lit").unwrap())
                    .unwrap().into(),
            "repeater" => if boolean("powered") == Some(true) {
                "powered_repeater".into() } else { "unpowered_repeater".into() },
            "comparator" => if boolean("powered") == Some(true) {
                "powered_comparator".into() } else { "unpowered_comparator".into() },
            // Exact daylight pair, shared with the
            // forward map (`inverted_carried_by_name`);
            // an explicit `inverted` on the Java id
            // picks the Bedrock name carrying it. The
            // registered alias spelling itself falls
            // through to the identity arm below, so a
            // contradicting `inverted=false` on it is
            // rejected below instead of silently
            // renaming it plain, and a malformed value
            // is strict `None` in the representability
            // pass.
            "daylight_detector" if boolean("inverted").is_some() =>
                if boolean("inverted") == Some(true) {
                    "daylight_detector_inverted".into()
                } else { "daylight_detector".into() },
            // Exact filled-cauldron list, shared with the
            // name map (`filled_cauldron_bedrock`); a suffix
            // strip alone would admit hybrids
            // (`milk_cauldron`) whenever the stripped target
            // happened to exist.
            _ if filled_cauldron_bedrock(&short).is_some() =>
                filled_cauldron_bedrock(&short).unwrap().into(),
            // Exact cave-vine list, shared with the name
            // and item maps (`cave_vines_bedrock`); the
            // with-berries name is re-derived below from
            // an explicit `berries=true` only.
            _ if cave_vines_bedrock(&short).is_some() =>
                cave_vines_bedrock(&short).unwrap().into(),
            // Exact piston-arm list, shared with the name
            // map (`piston_arm_bedrock`); `type=sticky`
            // picks the sticky arm, absent/normal the
            // normal one, any other `type` value is
            // strict `None` in the representability pass.
            _ if piston_arm_bedrock(
                    &short, get("type") == Some("sticky")).is_some() =>
                piston_arm_bedrock(
                    &short, get("type") == Some("sticky"))
                    .unwrap().into(),
            "tall_seagrass" => "seagrass".into(),
            // Exact light-block list, shared with the
            // forward map
            // (`light_level_carried_by_name`); an
            // explicit `level` on the Java id picks
            // the Bedrock name carrying it. The
            // registered alias spellings themselves
            // fall through to the identity arm below,
            // so a contradicting `level` on one is
            // rejected below instead of silently
            // renaming it, and a missing/malformed/
            // out-of-range `level` is strict `None`
            // (name-only `light` has no level).
            "light" => format!("light_block_{}",
                integer("level").filter(|l| (0..=15).contains(l))?),
            "wall_torch" => "torch".into(),
            // Bare wall form (explicit `lit` resolved
            // through `lit_bedrock` above): canonical
            // lit torch, lean default-filled below.
            "redstone_wall_torch" => "redstone_torch".into(),
            "soul_wall_torch" => "soul_torch".into(),
            // Fluid name follows depth (identity-name bug: the
            // identity arm below resolved Java water/lava onto
            // the Bedrock source name at every depth). Java has
            // one water/lava name; Bedrock splits source
            // (liquid_depth=0, also the absent-level default)
            // from flowing_* (depth>0, incl. falling levels).
            // Bedrock flowing_* alias spellings normalize the
            // same way, so flowing_*[level=0] lands on the
            // source name. Invalid levels still fail the
            // representability pass below.
            "water" | "flowing_water" =>
                if matches!(integer("level"), Some(d) if d != 0) {
                    "flowing_water".into()
                } else { "water".into() },
            "lava" | "flowing_lava" =>
                if matches!(integer("level"), Some(d) if d != 0) {
                    "flowing_lava".into()
                } else { "lava".into() },
            // Exact wall-variant list, shared with the name
            // map; a suffix strip alone would admit hybrids
            // (`darkoak_wall_hanging_sign`, `creeper_wall_skull`)
            // whenever the stripped target happened to exist.
            _ if wall_variant_bedrock(&short).is_some() =>
                wall_variant_bedrock(&short).unwrap().into(),
            // Exact double-slab table, shared with the
            // name map (owner double-slab arms); a suffix
            // construction alone would admit hybrids
            // whenever the built target happened to
            // exist, and built the nonexistent
            // `oak_double_double_slab` for a registered
            // alias spelling. A registered double alias
            // already carries `type=double` in its name
            // and resolves to itself, like
            // `powered_repeater[powered=true]`; a Java
            // slab (or the `normal_stone_slab` single
            // alias) picks its exact double form.
            // Invented/legacy spellings
            // (`does_not_exist_slab`, `wooden_slab`,
            // `double_stone_block_slab`) have no table
            // row and are strict `None` in the
            // representability pass / name map, never a
            // silent fall-back to the single slab
            // dropping `type=double`.
            _ if get("type") == Some("double")
                && (double_slab_java(&short).is_some()
                    || self.double_slab_bedrock(&short).is_some()) => {
                let cand = if double_slab_java(&short).is_some() {
                    short.clone()
                } else {
                    self.double_slab_bedrock(&short).unwrap().into()
                };
                if self.blocks
                    .contains_key(&format!("minecraft:{cand}")) {
                    cand
                } else { return None; }
            }
            // Exact potted list, shared with the name map
            // (`potted_bedrock`); a prefix match alone would
            // admit hybrids (`potted_darkoak_sapling`,
            // `potted_azalea`) and invented ids.
            _ if potted_bedrock(&short).is_some() =>
                potted_bedrock(&short).unwrap().into(),
            _ => self.horizon_block_to_bedrock(&state.name)
                .map(|n| short_id(&n).to_string())?,
        };
        // Coloured bed/banner: colour is aux in Bedrock, not state;
        // name-only state translation cannot carry it. Suffix
        // strip + colour-table membership, not a `format!`
        // per colour per suffix (48 allocations on every
        // reverse translation that is not a bed/banner).
        if ["_wall_banner", "_banner", "_bed"].iter().any(|suffix| {
            short.strip_suffix(suffix).is_some_and(|colour| {
                horizon_items::items::BEDROCK_COLOR_AUX_NAMES
                    .contains(&colour)
            })
        }) {
            return None;
        }
        // Aux-colour generic forms (bed, standing_banner, ...)
        // and Bedrock-only blocks have no Java state; a Java id
        // landing on one (`bed[...]`, `camera`) is not a guess
        // we make. (Coloured bed/banner already returned above;
        // coloured wool/concrete/etc. land on their own Bedrock
        // blocks, not the aux generic, so they are unaffected.)
        if AUX_DEPENDENT.contains(&cand.as_str())
            || bedrock_only(&cand) {
            return None;
        }
        // A present property must not contradict state the
        // resolved name already carries. Name resolution above
        // picks the lit/powered/double form FROM the property, so
        // a contradiction can only arrive via a Bedrock alias
        // spelling (`powered_repeater[powered=false]`,
        // `oak_double_slab[type=top]`); silently keeping the
        // name's state would drop the property.
        let diode_powered = powered_carried_by_name(&cand);
        if diode_powered.is_some()
            && boolean("powered").is_some()
            && boolean("powered") != diode_powered {
            return None;
        }
        // Same contradiction via a Bedrock arm alias
        // spelling (`sticky_piston_arm_collision
        // [type=normal]`); the Java ids above already
        // resolved `cand` FROM `type`, so this only
        // fires on the alias spellings.
        let arm_sticky =
            horizon_world::level::pistons::bedrock_piston_head_sticky(&cand);
        if arm_sticky.is_some()
            && matches!(get("type"), Some("normal" | "sticky"))
            && (get("type") == Some("sticky")) != arm_sticky.unwrap() {
            return None;
        }
        // Same contradiction via a Bedrock cave-vine
        // alias spelling (`cave_vines_head_with_berries
        // [berries=false]`, body likewise): the name
        // already carries berries, so an explicit
        // `berries=false` must not silently rename it
        // onto berry-less `cave_vines` (losing the
        // head/body split with it). The Java ids
        // resolve `cand` FROM `berries` below and plain
        // `cave_vines[berries=true]` is the Java head
        // form, so only the exact with-berries aliases
        // can contradict.
        if matches!(short.as_str(),
                "cave_vines_body_with_berries"
                | "cave_vines_head_with_berries")
            && boolean("berries") == Some(false) {
            return None;
        }
        // Same contradiction via a Bedrock lit alias
        // spelling (`lit_furnace[lit=false]`,
        // `unlit_redstone_torch[lit=true]`): the name
        // already carries the opposite `lit`, so the
        // property must not be silently dropped. The
        // Java ids resolve `cand` FROM `lit` above
        // (`furnace[lit=true]` lands on `lit_furnace`,
        // `redstone_torch[lit=false]` on the unlit
        // form), so this only fires when resolution
        // kept the alias spelling itself; a consistent
        // `lit` on the alias crosses.
        if cand == short
            && lit_carried_by_name(&short).is_some()
            && boolean("lit").is_some()
            && boolean("lit") != lit_carried_by_name(&short) {
            return None;
        }
        // Same contradiction via the Bedrock daylight
        // alias spelling
        // (`daylight_detector_inverted[inverted=false]`):
        // the name already carries the opposite
        // `inverted`, so the property must not be
        // silently dropped or flipped onto the plain
        // form. The Java id resolves `cand` FROM
        // `inverted` above (`daylight_detector
        // [inverted=true]` lands on the inverted form),
        // so this only fires when resolution kept the
        // alias spelling itself; a consistent
        // `inverted` on the alias crosses.
        if cand == short
            && inverted_carried_by_name(&short).is_some()
            && boolean("inverted").is_some()
            && boolean("inverted")
                != inverted_carried_by_name(&short) {
            return None;
        }
        // Same contradiction via a Bedrock light-block
        // alias spelling (`light_block_5[level=6]`):
        // the name already carries the opposite
        // `level`, so the property must not be
        // silently dropped. The Java id resolves
        // `cand` FROM `level` above (`light[level=5]`
        // lands on `light_block_5`), so this only
        // fires when resolution kept the alias
        // spelling itself; a consistent `level` on
        // the alias crosses, and a malformed value is
        // strict `None` in the representability pass.
        if cand == short
            && light_level_carried_by_name(&short).is_some()
            && integer("level").is_some()
            && integer("level")
                != light_level_carried_by_name(&short) {
            return None;
        }
        let name_is_double_slab =
            double_slab_java(&cand).is_some();
        if name_is_double_slab
            && matches!(get("type"), Some(t) if t != "double") {
            return None;
        }
        let def = self.blocks.get(&format!("minecraft:{cand}"))?;
        let has = |k: &str| def.state_keys.iter().any(|x| x == k);
        let mut out: Vec<(String, StateValue)> = Vec::new();
        let seti = |out: &mut Vec<(String, StateValue)>, k: &str, v: i64| {
            if has(k) {
                if let Some(slot) = out.iter_mut().find(|(x, _)| x == k) {
                    slot.1 = StateValue::Int(v);
                } else { out.push((k.to_string(), StateValue::Int(v))); }
            }
        };
        let sets = |out: &mut Vec<(String, StateValue)>, k: &str, v: &str| {
            if has(k) {
                if let Some(slot) = out.iter_mut().find(|(x, _)| x == k) {
                    slot.1 = StateValue::Str(v.to_string());
                } else { out.push((k.to_string(), StateValue::Str(v.to_string()))); }
            }
        };

        const KNOWN: &[&str] = &[
            "facing", "face", "half", "type", "open", "powered", "hinge",
            "part", "occupied", "persistent", "distance", "waterlogged",
            "shape", "rotation", "hanging", "attached", "lit", "age",
            "moisture", "layers", "level", "honey_level", "charges",
            "power", "delay", "mode", "candles", "pickles", "eggs",
            "hatch", "flower_amount", "dusted", "stage", "leaves",
            "eye", "in_wall", "disarmed", "triggered", "enabled",
            "has_bottle_0", "has_bottle_1", "has_bottle_2", "attachment",
            "thickness", "vertical_direction", "phase", "tilt",
            "orientation", "crafting", "ominous", "trial_spawner_state",
            "vault_state", "active", "natural", "drag", "axis",
            "inverted", "berries", "bites", "books_stored", "slot_0_occupied",
            "slot_1_occupied", "slot_2_occupied", "slot_3_occupied",
            "slot_4_occupied", "slot_5_occupied", "conditional",
            "can_summon", "bloom", "suspended", "unstable", "tip",
            "north", "east", "south", "west", "up", "down", "locked",
            "signal_fire", "snowy", "has_record", "shrieking",
            // Java-only, dropped (see fn doc): piston/head,
            // scaffolding, lectern, petal/litter, creaking heart.
            "extended", "short", "bottom", "has_book",
            "segment_amount", "creaking_heart_state",
        ];
        if state.props.iter().any(|(k, _)| !KNOWN.contains(&k.as_str())) {
            return None;
        }

        // Strict representability + value validation. The shotgun
        // seti/sets writers below write whichever Bedrock keys
        // this block has and silently skip the rest; without this
        // pass a property the block cannot represent at all
        // (stone[lit=true]) or a malformed value the handlers
        // would coerce (hinge=banana -> left, delay=0 -> delay 1,
        // eggs=99 -> four_egg) would silently become a default
        // state. Every property the forward direction can emit
        // for a canonical state passes here (the 15162-state
        // round-trip test pins that), as do the documented
        // Java-only drops, restricted to the blocks Java actually
        // puts them on. Anything else is None.
        for (i, (k, _)) in state.props.iter().enumerate() {
            if state.props[..i].iter().any(|(x, _)| x == k) {
                return None; // duplicate property
            }
        }
        let is_diode = powered_carried_by_name(&cand).is_some();
        let is_head = cand.ends_with("_head")
            || cand.ends_with("_skull");
        for (k, v) in &state.props {
            let (k, v) = (k.as_str(), v.as_str());
            let boolean = matches!(v, "true" | "false");
            let int = v.parse::<i64>().ok();
            let range = |lo: i64, hi: i64| {
                int.map(|n| (lo..=hi).contains(&n)).unwrap_or(false)
            };
            let ok = match k {
                "facing" => face_of(v).is_some()
                    && (has("minecraft:cardinal_direction")
                        || has("minecraft:facing_direction")
                        || has("weirdo_direction") || has("direction")
                        || has("minecraft:block_face")
                        || has("coral_direction")
                        || has("facing_direction")
                        || has("torch_facing_direction")
                        || has("lever_direction"))
                    // Standing torches have no Java facing; only
                    // the wall name split carries one.
                    && (!matches!(cand.as_str(), "torch"
                            | "redstone_torch" | "unlit_redstone_torch"
                            | "soul_torch")
                        || short.contains("wall"))
                    // Jigsaw facing lives in `orientation`;
                    // ceiling hanging signs and floor heads
                    // have no Java `facing` (wall forms do).
                    && cand != "jigsaw"
                    && !(cand.ends_with("_hanging_sign")
                        && !short.contains("_wall_hanging_sign"))
                    && !(is_head && !short.contains("wall"))
                    // Stems: `facing` exists only on the
                    // attached name split, cardinal-only;
                    // plain `melon_stem[facing=..]` is not a
                    // Java state (forward never emits it).
                    && !(matches!(cand.as_str(),
                            "melon_stem" | "pumpkin_stem")
                        && (short.as_str() == cand.as_str()
                            || !CARDINALS.contains(&v)))
                    // Up/down needs a six-way Bedrock key, and
                    // button/lever/head facing is cardinal-only.
                    && (!matches!(v, "up" | "down")
                        || ((has("facing_direction")
                                || has("minecraft:facing_direction")
                                || has("minecraft:block_face"))
                            && !cand.ends_with("_button")
                            && cand != "lever" && !is_head
                            && !cand.ends_with("_hanging_sign"))),
                "face" => matches!(v, "floor" | "wall" | "ceiling")
                    && (cand.ends_with("_button") || cand == "lever"
                        || cand == "grindstone"),
                "half" => (has("upside_down_bit")
                        && matches!(v, "top" | "bottom"))
                    || (has("upper_block_bit")
                        && cand != "pale_moss_carpet"
                        && matches!(v, "upper" | "lower"))
                    || (short == "tall_seagrass"
                        && matches!(v, "upper" | "lower")),
                // Slab `type` on the exact Java slab
                // ids, the registered double alias
                // spellings and the `normal_stone_slab`
                // single alias only (owner double-slab arms
                // both ways), never a `_slab` suffix.
                "type" => ((double_slab_java(short.as_str())
                            .is_some()
                        || self.double_slab_bedrock(short.as_str())
                            .is_some())
                        && matches!(v, "top" | "bottom" | "double"))
                    || (matches!(cand.as_str(),
                            "chest" | "trapped_chest")
                        && matches!(v, "single" | "left" | "right"))
                    // Piston-arm stickiness, Java ids and
                    // Bedrock alias spellings alike (the
                    // alias contradiction is checked above).
                    || (matches!(short.as_str(),
                            "piston_head" | "moving_piston")
                        && matches!(v, "normal" | "sticky"))
                    || (matches!(cand.as_str(),
                            "piston_arm_collision"
                            | "sticky_piston_arm_collision")
                        && matches!(v, "normal" | "sticky")),
                // Lever carries open_bit too, but its Java
                // property is `powered` (forward renames it);
                // `lever[open=true]` is not a Java state.
                "open" => boolean && has("open_bit")
                    && cand != "lever",
                "powered" => boolean
                    && (has("powered_bit")
                        || has("button_pressed_bit")
                        || has("rail_data_bit")
                        || has("output_lit_bit") || is_diode
                        || cand == "lever" || cand == "bell"
                        // note_block powered: strict None (fn doc)
                        || cand.ends_with("_door")
                        || cand.ends_with("trapdoor")
                        || cand.ends_with("fence_gate")
                        // Plain plates only; weighted carry power.
                        || (cand.ends_with("_pressure_plate")
                            && !matches!(cand.as_str(),
                                "light_weighted_pressure_plate"
                                | "heavy_weighted_pressure_plate"))),
                "hinge" => matches!(v, "left" | "right")
                    && has("door_hinge_bit"),
                "part" => matches!(v, "head" | "foot")
                    && has("head_piece_bit"),
                "occupied" => boolean && has("occupied_bit"),
                "persistent" => boolean && has("persistent_bit"),
                "distance" => range(0, 7)
                    && (cand == "scaffolding"
                        || cand.ends_with("_leaves")),
                "waterlogged" => boolean,
                "shape" => (has("rail_direction") && matches!(v,
                        "north_south" | "east_west" | "ascending_east"
                        | "ascending_west" | "ascending_north"
                        | "ascending_south" | "south_east"
                        | "south_west" | "north_west" | "north_east"))
                    || (cand.ends_with("_stairs") && matches!(v,
                        "straight" | "inner_left" | "inner_right"
                        | "outer_left" | "outer_right")),
                // Jigsaw rotation lives in `orientation`; wall
                // hanging signs have facing, not rotation; floor
                // heads accept only cardinal multiples of 4
                // (never snapped).
                "rotation" => range(0, 15)
                    && ((has("ground_sign_direction")
                            && !short.contains("_wall_hanging_sign"))
                        || (is_head && !short.contains("wall")
                            && int.map(|n| n % 4 == 0)
                                .unwrap_or(false))),
                "hanging" => boolean && matches!(cand.as_str(),
                    "lantern" | "soul_lantern" | "mangrove_propagule"),
                "attached" => boolean && has("attached_bit")
                    && !short.contains("_wall_hanging_sign"),
                // Name-split lit blocks carry `lit` in
                // the Bedrock name (`LIT_NAME_SPLIT`,
                // Java ids and registered alias
                // spellings alike; a contradicting
                // alias value is rejected above), the
                // wall torch form included.
                "lit" => boolean && (has("lit") || has("extinguished")
                    || lit_carried_by_name(short.as_str()).is_some()
                    || short == "redstone_wall_torch"),
                "age" => (if cand == "bamboo" { range(0, 1) }
                          else { range(0, 25) })
                    && cand != "pink_petals"
                    // Attached stems carry facing only.
                    && !matches!(short.as_str(),
                        "attached_melon_stem"
                        | "attached_pumpkin_stem")
                    // Body forms carry no age: the
                    // cave-vine and kelp heads alone do
                    // (forward never emits age on
                    // either plant form).
                    && short != "cave_vines_plant"
                    && short != "kelp_plant"
                    && cand != "cave_vines_body_with_berries"
                    && (has("age") || has("growth") || has("kelp_age")
                        || has("growing_plant_age")
                        || has("twisting_vines_age")
                        || has("weeping_vines_age")
                        || cand == "bamboo"),
                "moisture" => range(0, 7) && has("moisturized_amount"),
                "layers" => range(1, 8) && has("height"),
                // Name-split light blocks carry `level`
                // in the Bedrock name (exact
                // `light_block_0..=15` list only, Java
                // id and registered alias spellings
                // alike; a contradicting alias value
                // is rejected above).
                "level" => (if matches!(short.as_str(),
                            "water_cauldron" | "lava_cauldron"
                            | "powder_snow_cauldron") {
                        range(1, 3)
                    } else { range(0, 15) })
                    && (has("liquid_depth")
                        || has("composter_fill_level")
                        // `fill_level` is the filled
                        // cauldrons' `level` only: plain
                        // `cauldron` is the empty Java
                        // form and carries no `level`;
                        // accepting one wrote fill_level
                        // over the default water liquid,
                        // inventing a filled cauldron
                        // the input never named.
                        || (has("fill_level")
                            && filled_cauldron_bedrock(
                                short.as_str()).is_some())
                        || short == "light"
                        || light_level_carried_by_name(
                            short.as_str()).is_some()),
                "honey_level" => range(0, 5) && has("honey_level"),
                "charges" => range(0, 4)
                    && has("respawn_anchor_charge"),
                // Wire, weighted plates, daylight detector.
                // Plain plates carry `powered`; target/sculk
                // power is strict None (fn doc).
                "power" => range(0, 15) && has("redstone_signal")
                    && !(cand.ends_with("_pressure_plate")
                        && !matches!(cand.as_str(),
                            "light_weighted_pressure_plate"
                            | "heavy_weighted_pressure_plate")),
                "delay" => range(1, 4) && has("repeater_delay"),
                "mode" => (has("output_subtract_bit")
                        && matches!(v, "compare" | "subtract"))
                    || (has("structure_block_type") && matches!(v,
                        "load" | "save" | "corner" | "data"
                        // Bedrock-only modes the forward direction
                        // emits verbatim; pass them back through.
                        | "export" | "invalid")),
                "candles" => range(1, 4) && has("candles"),
                "pickles" => range(1, 4) && has("cluster_count"),
                "eggs" => range(1, 4) && has("turtle_egg_count"),
                "hatch" => range(0, 2) && has("cracked_state"),
                "flower_amount" => range(1, 4)
                    && cand == "pink_petals",
                "dusted" => range(0, 3) && has("brushed_progress"),
                "stage" => (has("propagule_stage") && range(0, 4))
                    || (has("age_bit") && range(0, 1)),
                "leaves" => matches!(v, "none" | "small" | "large")
                    && has("bamboo_leaf_size"),
                "eye" => boolean && has("end_portal_eye_bit"),
                "in_wall" => boolean && has("in_wall_bit"),
                "disarmed" => boolean && has("disarmed_bit"),
                "triggered" => boolean && has("triggered_bit"),
                "enabled" => boolean && cand == "hopper",
                "has_bottle_0" => boolean
                    && has("brewing_stand_slot_a_bit"),
                "has_bottle_1" => boolean
                    && has("brewing_stand_slot_b_bit"),
                "has_bottle_2" => boolean
                    && has("brewing_stand_slot_c_bit"),
                "attachment" => cand == "bell" && matches!(v,
                    "floor" | "ceiling" | "single_wall"
                    | "double_wall"),
                "thickness" => has("dripstone_thickness")
                    && matches!(v, "tip" | "tip_merge" | "frustum"
                        | "middle" | "base"),
                "vertical_direction" => cand == "pointed_dripstone"
                    && matches!(v, "up" | "down")
                    // Alone it would be silently dropped: the
                    // hanging bit is written with thickness.
                    && get("thickness").is_some(),
                "phase" => has("sculk_sensor_phase") && matches!(v,
                    "inactive" | "active" | "cooldown"),
                "tilt" => has("big_dripleaf_tilt") && matches!(v,
                    "none" | "unstable" | "partial_tilt"
                    | "full_tilt"),
                "orientation" => (has("orientation")
                        || cand == "jigsaw") && matches!(v,
                    "down_east" | "down_north" | "down_south"
                    | "down_west" | "east_up" | "north_up"
                    | "south_up" | "up_east" | "up_north"
                    | "up_south" | "up_west" | "west_up"),
                "crafting" => boolean && has("crafting"),
                "ominous" => boolean && has("ominous"),
                "trial_spawner_state" => has("trial_spawner_state")
                    && matches!(v, "inactive"
                        | "waiting_for_players" | "active"
                        | "waiting_for_reward_ejection"
                        | "ejecting_reward" | "cooldown"),
                "vault_state" => has("vault_state") && matches!(v,
                    "inactive" | "active" | "unlocking" | "ejecting"),
                "active" => boolean && has("active"),
                "natural" => boolean && has("natural"),
                "drag" => boolean && has("drag_down"),
                "axis" => matches!(v, "x" | "y" | "z")
                    && (has("pillar_axis") || has("portal_axis")),
                // Name-split daylight detector carries
                // `inverted` in the Bedrock name (exact
                // pair only, Java id and registered
                // alias spelling alike; a contradicting
                // alias value is rejected above).
                "inverted" => boolean
                    && inverted_carried_by_name(short.as_str())
                        .is_some(),
                "berries" => boolean
                    && is_cave_vines_bedrock(&cand),
                "bites" => range(0, 6) && has("bite_counter"),
                // Java form is slot_N_occupied; a bare
                // books_stored property is not representable.
                "books_stored" => false,
                "slot_0_occupied" | "slot_1_occupied"
                | "slot_2_occupied" | "slot_3_occupied"
                | "slot_4_occupied" | "slot_5_occupied" =>
                    boolean && has("books_stored"),
                "conditional" => boolean && has("conditional_bit"),
                "can_summon" => boolean && has("can_summon"),
                "bloom" => boolean && has("bloom"),
                // Bedrock-only tripwire bit; no Java property.
                "suspended" => false,
                "unstable" => boolean && has("explode_bit"),
                "tip" => boolean && has("tip"),
                "north" | "east" | "south" | "west" => {
                    let side = match k {
                        "north" => 0, "east" => 1, "south" => 2,
                        _ => 3,
                    };
                    (has(WALL_CONNECTION_KEYS[side])
                        && matches!(v, "none" | "low" | "tall"))
                    || (has(PALE_MOSS_CARPET_SIDE_KEYS[side])
                        && matches!(v, "none" | "short" | "tall"))
                    || ((has("vine_direction_bits")
                            || has("multi_face_direction_bits")
                            || has("huge_mushroom_bits")) && boolean)
                }
                // Vine `up` is not a Bedrock bit:
                // `vine_direction_bits` is sides only and
                // forward always emits `up=false`, so
                // `up=true` is strict None, not silently
                // dropped by the side-bits writer below.
                // Wall post / multi-face / mushroom `up`
                // are real bits and cross both ways.
                "up" => boolean && (has("wall_post_bit")
                    || (has("vine_direction_bits")
                        && v == "false")
                    || has("multi_face_direction_bits")
                    || has("huge_mushroom_bits")),
                "down" => boolean
                    && (has("multi_face_direction_bits")
                        || has("huge_mushroom_bits")),
                // Documented Java-only drops, only where Java
                // actually puts them.
                // Repeater-only drop, exact pair: the
                // Java id resolves `cand` to a repeater
                // alias, and a consistent alias spelling
                // (`powered_repeater[locked=true,
                // powered=true]`) crosses the same way;
                // keying off `short == "repeater"` alone
                // refused the aliases. A comparator
                // (Java or alias) never carries `locked`.
                "locked" => boolean && matches!(cand.as_str(),
                    "powered_repeater" | "unpowered_repeater"),
                "signal_fire" => boolean && matches!(cand.as_str(),
                    "campfire" | "soul_campfire"),
                "snowy" => boolean && matches!(cand.as_str(),
                    "grass_block" | "mycelium" | "podzol"),
                "has_record" => boolean && cand == "jukebox",
                "shrieking" => boolean && cand == "sculk_shrieker",
                "extended" => boolean && matches!(short.as_str(),
                    "piston" | "sticky_piston"),
                // `short` is the head's alone; the moving
                // form carries facing/type only.
                "short" => boolean && short == "piston_head",
                "bottom" => boolean && cand == "scaffolding",
                "has_book" => boolean && cand == "lectern",
                // Newer-Java litter/petal prop; at 1.21.50 pink
                // petals use flower_amount, so strict None.
                "segment_amount" => false,
                "creaking_heart_state" => cand == "creaking_heart"
                    && matches!(v, "uprooted" | "dormant" | "awake"),
                _ => false,
            };
            if !ok { return None; }
        }

        let facing = get("facing");
        if let Some(f) = facing {
            if face_of(f).is_none() { return None; }
            let is_button = cand.ends_with("_button");
            if is_button {
                // face decides; facing only for wall buttons.
                match get("face") {
                    Some("ceiling") => seti(&mut out, "facing_direction", 0),
                    Some("floor") => seti(&mut out, "facing_direction", 1),
                    _ => seti(&mut out, "facing_direction", face_of(f).unwrap()),
                }
            } else if cand == "lever" {
                let d = match get("face") {
                    Some("floor") => if matches!(f, "east" | "west") {
                        "down_east_west" } else { "down_north_south" },
                    Some("ceiling") => if matches!(f, "east" | "west") {
                        "up_east_west" } else { "up_north_south" },
                    _ => f,
                };
                sets(&mut out, "lever_direction", d);
            } else if cand == "cocoa" {
                if let Some(d) = direction_of(opposite(f)) {
                    seti(&mut out, "direction", d);
                }
            } else if matches!(cand.as_str(), "torch" | "redstone_torch"
                | "unlit_redstone_torch" | "soul_torch") {
                // Lean = Java facing, direct (module doc).
                if short.contains("wall") {
                    sets(&mut out, "torch_facing_direction", f);
                } else {
                    sets(&mut out, "torch_facing_direction", "top");
                }
            } else {
                if CARDINALS.contains(&f) {
                    // Diode: Java facing is the input side,
                    // Bedrock cardinal the output (module doc).
                    let cardinal =
                        if powered_carried_by_name(&cand).is_some() {
                        opposite(f)
                    } else { f };
                    sets(&mut out, "minecraft:cardinal_direction",
                         cardinal);
                    if let Some(d) = direction_of(f) { seti(&mut out, "direction", d); }
                    if let Some(w) = weirdo_of(f) { seti(&mut out, "weirdo_direction", w); }
                    sets(&mut out, "torch_facing_direction", f);
                    if let Some(d) = coral_direction_of(f) {
                        seti(&mut out, "coral_direction", d);
                    }
                }
                seti(&mut out, "facing_direction", face_of(f).unwrap());
                sets(&mut out, "minecraft:facing_direction", f);
                sets(&mut out, "minecraft:block_face", f);
            }
        }
        if facing.is_none() {
            // `face` without `facing` still carries the
            // attachment: dropping it silently default-filled
            // a ceiling button/lever to the floor form. The
            // missing cardinal default-fills to Java's north.
            if cand.ends_with("_button") {
                // Bare button keeps the canonical default;
                // only a present `face` writes here.
                if let Some(face) = get("face") {
                    seti(&mut out, "facing_direction",
                        match face {
                            "ceiling" => 0,
                            "wall" => 2,
                            _ => 1,
                        });
                }
            } else if cand == "lever" {
                sets(&mut out, "lever_direction",
                    match get("face") {
                        Some("ceiling") => "up_north_south",
                        Some("wall") => "north",
                        _ => "down_north_south",
                    });
            }
        }
        // Torch family with no facing-derived lean (standing
        // torch, or wall torch with absent facing): the
        // canonical registry default is
        // torch_facing_direction=unknown, which attachment /
        // rendering treat as floating; a Java standing torch
        // is Bedrock `top`. A wall lean set above is kept.
        if matches!(cand.as_str(), "torch" | "redstone_torch"
                | "unlit_redstone_torch" | "soul_torch")
            && out.iter().all(|(k, _)| k != "torch_facing_direction") {
            sets(&mut out, "torch_facing_direction", "top");
        }
        // Attached stem with no `facing`: the Bedrock default
        // facing_direction=0 is the UNattached form, which
        // contradicts the name; default-fill to Java's
        // attached default, north (2), like the torch above.
        // `growth` stays default-filled: attached Java stems
        // carry no age to restore it from.
        if matches!(short.as_str(), "attached_melon_stem"
                | "attached_pumpkin_stem")
            && out.iter().all(|(k, _)| k != "facing_direction") {
            seti(&mut out, "facing_direction", 2);
        }
        // Wall variant with no `facing` (bare
        // `oak_wall_hanging_sign` / `creeper_wall_head`): the
        // Bedrock default facing_direction=0 (down) contradicts
        // the wall name -- an unreachable combo the forward
        // direction cannot emit back -- so default-fill to
        // Java's wall default, north (2), like the attached
        // stem above. A present facing already wrote
        // facing_direction; `rotation`/`attached` on a wall
        // variant are strict None in the pass above.
        if wall_variant_bedrock(&short).is_some()
            && out.iter().all(|(k, _)| k != "facing_direction") {
            seti(&mut out, "facing_direction", 2);
        }
        if let Some(axis) = get("axis") {
            sets(&mut out, "pillar_axis", axis);
            sets(&mut out, "portal_axis", axis);
        }
        match get("half") {
            Some("top") => { seti(&mut out, "upside_down_bit", 1);
                             seti(&mut out, "upper_block_bit", 1); }
            Some("bottom") => { seti(&mut out, "upside_down_bit", 0);
                                seti(&mut out, "upper_block_bit", 0); }
            Some("upper") => seti(&mut out, "upper_block_bit", 1),
            Some("lower") => seti(&mut out, "upper_block_bit", 0),
            Some(_) => return None,
            None => {}
        }
        match get("type") {
            Some(t @ ("top" | "bottom")) =>
                sets(&mut out, "minecraft:vertical_half", t),
            // Name-carrying types: slab double, chest
            // single/left/right (dropped), piston-arm
            // normal/sticky (already in `cand`).
            Some("double") | Some("single") | Some("left")
            | Some("right") | Some("normal") | Some("sticky") => {}
            Some(_) => return None,
            None => {}
        }
        if let Some(b) = boolean("open") { seti(&mut out, "open_bit", b as i64); }
        if let Some(b) = boolean("powered") {
            seti(&mut out, "powered_bit", b as i64);
            seti(&mut out, "button_pressed_bit", b as i64);
            seti(&mut out, "rail_data_bit", b as i64);
            seti(&mut out, "output_lit_bit", b as i64);
            if cand == "lever" { seti(&mut out, "open_bit", b as i64); }
            if cand == "bell" { seti(&mut out, "toggle_bit", b as i64); }
            if cand.ends_with("_pressure_plate") {
                seti(&mut out, "redstone_signal", if b { 15 } else { 0 });
            }
        }
        if let Some(h) = get("hinge") {
            seti(&mut out, "door_hinge_bit", if h == "right" { 1 } else { 0 });
        }
        if let Some(p) = get("part") {
            seti(&mut out, "head_piece_bit", if p == "head" { 1 } else { 0 });
        }
        for (jk, bk) in [("occupied", "occupied_bit"),
            ("persistent", "persistent_bit"), ("in_wall", "in_wall_bit"),
            ("attached", "attached_bit"), ("disarmed", "disarmed_bit"),
            ("triggered", "triggered_bit"), ("conditional", "conditional_bit"),
            ("active", "active"), ("natural", "natural"),
            ("drag", "drag_down"), ("eye", "end_portal_eye_bit"),
            ("can_summon", "can_summon"), ("ominous", "ominous"),
            ("crafting", "crafting"), ("bloom", "bloom"),
            ("unstable", "explode_bit"),
            ("tip", "tip")] {
            if let Some(b) = boolean(jk) { seti(&mut out, bk, b as i64); }
        }
        if has("update_bit") { seti(&mut out, "update_bit", 0); }
        if let Some(r) = integer("rotation") {
            seti(&mut out, "ground_sign_direction", r.rem_euclid(16));
            seti(&mut out, "rotation", r);
            if cand.ends_with("_head") || cand.ends_with("_skull") {
                // rotation 0=south, 4=west, 8=north, 12=east;
                // CARDINALS is [north, east, south, west], so
                // south is index 2 and each +4 steps +1 index.
                // (Was `2 - r/4`, swapping east and west.)
                let idx = (2 + r.div_euclid(4)).rem_euclid(4) as usize;
                seti(&mut out, "facing_direction",
                    face_of(CARDINALS[idx]).unwrap());
            }
        }
        if let Some(b) = boolean("hanging") {
            seti(&mut out, "hanging", b as i64);
        }
        if cand.ends_with("_hanging_sign") {
            seti(&mut out, "hanging",
                if short.contains("_wall_hanging_sign") { 0 } else { 1 });
        }
        if let Some(b) = boolean("lit") {
            seti(&mut out, "lit", b as i64);
            seti(&mut out, "extinguished", if b { 0 } else { 1 });
        }
        if let Some(v) = integer("age") {
            seti(&mut out, "age", v);
            // No clamp: growth>7 has no canonical state and must
            // return None via state_index, not coerce to 7. Safe
            // for the 15162 round-trip: no block carries two
            // age-family keys, so a forward age always lands on
            // the one key it came from.
            seti(&mut out, "growth", v);
            seti(&mut out, "kelp_age", v);
            seti(&mut out, "growing_plant_age", v);
            seti(&mut out, "twisting_vines_age", v);
            seti(&mut out, "weeping_vines_age", v);
            if cand == "bamboo" {
                // Java `age` -> thickness only; `stage`
                // -> `age_bit` below (the old row derived
                // both from age).
                sets(&mut out, "bamboo_stalk_thickness",
                    if v != 0 { "thick" } else { "thin" });
            }
        }
        if is_cave_vines_bedrock(&cand) {
            // Bedrock has no body-without-berries name: plain
            // `cave_vines` is the no-berries form for both head
            // (Java cave_vines) and body (cave_vines_plant).
            // Mapping plant[berries=false] onto
            // cave_vines_body_with_berries (the old name-only
            // resolution) invented berries. A missing berries
            // property default-fills to false, except on the
            // exact Bedrock with-berries alias spellings
            // (an explicit `berries=false` on those is a
            // contradiction, rejected above).
            let body = short == "cave_vines_plant"
                || short == "cave_vines_body_with_berries";
            let berries = boolean("berries").unwrap_or(matches!(
                short.as_str(),
                "cave_vines_body_with_berries"
                | "cave_vines_head_with_berries"));
            cand = match (body, berries) {
                (true, true) => "cave_vines_body_with_berries".into(),
                (false, true) => "cave_vines_head_with_berries".into(),
                (_, false) => "cave_vines".into(),
            };
        }
        if let Some(v) = integer("moisture") {
            seti(&mut out, "moisturized_amount", v);
        }
        if let Some(v) = integer("layers") {
            seti(&mut out, "height", v - 1);
        }
        if let Some(v) = integer("level") {
            seti(&mut out, "liquid_depth", v);
            seti(&mut out, "composter_fill_level", v);
            seti(&mut out, "fill_level", v * 2);
        }
        if matches!(short.as_str(), "water_cauldron" | "lava_cauldron"
            | "powder_snow_cauldron") {
            sets(&mut out, "cauldron_liquid",
                if short == "powder_snow_cauldron" { "powder_snow" }
                else { short.split('_').next().unwrap() });
            seti(&mut out, "fill_level",
                integer("level").unwrap_or(1) * 2);
        }
        if short == "tall_seagrass" {
            sets(&mut out, "sea_grass_type",
                if get("half") == Some("upper") { "double_top" }
                else { "double_bot" });
        }
        for (jk, bk, sub) in [("honey_level", "honey_level", 0),
            ("charges", "respawn_anchor_charge", 0),
            ("power", "redstone_signal", 0), ("delay", "repeater_delay", 1),
            ("candles", "candles", 1), ("pickles", "cluster_count", 1),
            ("bites", "bite_counter", 0), ("dusted", "brushed_progress", 0),
            ("stage", "propagule_stage", 0)] {
            if let Some(v) = integer(jk) { seti(&mut out, bk, v - sub); }
        }
        if let Some(v) = integer("stage") { seti(&mut out, "age_bit", v); }
        {
            // Inverse of the forward bitmask (see there): a
            // lone `slot_5_occupied=true` is mask 32, not
            // count 1. Any present slot property writes the
            // mask (missing slots are Java's default false),
            // so an explicit all-false set is mask 0 rather
            // than a silent default-fill.
            if SLOT_OCCUPIED_KEYS.iter()
                .any(|key| get(key).is_some()) {
                let mask: i64 = SLOT_OCCUPIED_KEYS.iter()
                    .enumerate()
                    .filter(|(_, key)| boolean(key) == Some(true))
                    .map(|(i, _)| 1i64 << i).sum();
                seti(&mut out, "books_stored", mask);
            }
        }
        if let Some(v) = integer("flower_amount") {
            seti(&mut out, "growth", v - 1);
        }
        if let Some(v) = integer("eggs") {
            sets(&mut out, "turtle_egg_count", match v {
                1 => "one_egg", 2 => "two_egg", 3 => "three_egg",
                _ => "four_egg" });
        }
        if let Some(v) = integer("hatch") {
            sets(&mut out, "cracked_state", match v {
                0 => "no_cracks", 1 => "cracked", _ => "max_cracked" });
        }
        if let Some(v) = get("leaves") {
            sets(&mut out, "bamboo_leaf_size", match v {
                "small" => "small_leaves", "large" => "large_leaves",
                _ => "no_leaves" });
        }
        if let Some(b) = boolean("enabled") {
            seti(&mut out, "toggle_bit", if b { 0 } else { 1 });
        }
        for (jk, bk) in [("has_bottle_0", "brewing_stand_slot_a_bit"),
            ("has_bottle_1", "brewing_stand_slot_b_bit"),
            ("has_bottle_2", "brewing_stand_slot_c_bit")] {
            if let Some(b) = boolean(jk) { seti(&mut out, bk, b as i64); }
        }
        if let Some(v) = get("face") {
            if cand == "grindstone" {
                sets(&mut out, "attachment", match v {
                    "floor" => "standing", "ceiling" => "hanging",
                    _ => "side" });
            }
        }
        if let Some(v) = get("attachment") {
            sets(&mut out, "attachment", match v {
                "floor" => "standing", "ceiling" => "hanging",
                "single_wall" => "side", "double_wall" => "multiple",
                other => other });
        }
        if let Some(v) = get("thickness") {
            // Java `tip_merge` is Bedrock `merge`.
            sets(&mut out, "dripstone_thickness",
                 if v == "tip_merge" { "merge" } else { v });
            seti(&mut out, "hanging",
                if get("vertical_direction") == Some("down") { 1 } else { 0 });
        }
        if let Some(v) = get("phase") {
            seti(&mut out, "sculk_sensor_phase", match v {
                "active" => 1, "cooldown" => 2, _ => 0 });
        }
        if let Some(v) = get("tilt") {
            sets(&mut out, "big_dripleaf_tilt", v);
            seti(&mut out, "big_dripleaf_head", 1);
        }
        if let Some(v) = get("orientation") {
            if cand == "jigsaw" {
                // front_top -> facing_direction + rotation
                // (module doc); horizontal fronts rotation 0.
                if let Some((front, top)) = v.split_once('_') {
                    if let Some(f) = face_of(front) {
                        seti(&mut out, "facing_direction", f);
                    }
                    seti(&mut out, "rotation",
                        direction_of(top).unwrap_or(0));
                }
            } else {
                sets(&mut out, "orientation", v);
            }
        }
        if let Some(v) = get("mode") {
            seti(&mut out, "output_subtract_bit",
                if v == "subtract" { 1 } else { 0 });
            sets(&mut out, "structure_block_type", v);
        }
        if let Some(v) = get("trial_spawner_state") {
            seti(&mut out, "trial_spawner_state", match v {
                "waiting_for_players" => 1, "active" => 2,
                "waiting_for_reward_ejection" => 3,
                "ejecting_reward" => 4, "cooldown" => 5, _ => 0 });
        }
        if let Some(v) = get("vault_state") { sets(&mut out, "vault_state", v); }
        if let Some(v) = integer("distance") {
            if cand == "scaffolding" {
                seti(&mut out, "stability", v);
                seti(&mut out, "stability_check", 0);
            }
        }
        // Walls / carpet sides / vine & multi-face bits / mushroom.
        for ((side, wall_key), pale_key) in CARDINALS.iter()
            .zip(WALL_CONNECTION_KEYS.iter())
            .zip(PALE_MOSS_CARPET_SIDE_KEYS.iter())
        {
            if let Some(v) = get(side) {
                if matches!(v, "none" | "low" | "tall") {
                    sets(&mut out, wall_key,
                        if v == "low" { "short" } else { v });
                }
                if matches!(v, "none" | "short" | "tall") {
                    sets(&mut out, pale_key, v);
                }
            }
        }
        if let Some(b) = boolean("up") { seti(&mut out, "wall_post_bit", b as i64); }
        if cand == "vine" {
            let mut bits = 0i64;
            for (side, m) in [("north", 1), ("east", 2), ("south", 4), ("west", 8)] {
                if boolean(side) == Some(true) { bits |= m; }
            }
            seti(&mut out, "vine_direction_bits", bits);
        }
        if matches!(cand.as_str(), "glow_lichen" | "sculk_vein" | "resin_clump") {
            let mut bits = 0i64;
            for (side, m) in [("down", 1), ("up", 2), ("north", 4),
                ("south", 8), ("west", 16), ("east", 32)] {
                if boolean(side) == Some(true) { bits |= m; }
            }
            seti(&mut out, "multi_face_direction_bits", bits);
        }
        if (cand.ends_with("_mushroom_block") || cand == "mushroom_stem")
            && HUGE_MUSHROOM_FACES.iter()
                .any(|side| boolean(side).is_some())
        {
            // Pattern enum, not a 6-bit face mask (see
            // `huge_mushroom_pattern`): all faces true is
            // 14/15, never the non-canonical mask 63. Missing
            // face props default to Java's `true`; no face
            // props at all writes nothing, keeping the
            // Bedrock default (14 cap / 15 stem) instead of
            // forcing pores (0).
            let faces = HUGE_MUSHROOM_FACES
                .map(|side| boolean(side) != Some(false));
            seti(&mut out, "huge_mushroom_bits",
                 huge_mushroom_pattern(cand == "mushroom_stem", faces));
        }
        if let Some(shape) = get("shape") {
            // Shape -> direction owned by rails.rs.
            seti(&mut out, "rail_direction",
                 horizon_world::level::RailShape::parse(shape)
                     .bedrock_direction() as i64);
        }
        // Re-resolve def: cave-vine berry rename may have changed it.
        let def = self.blocks.get(&format!("minecraft:{cand}"))?;
        let idx = def.strict_state_index(&out)?;
        let states: Vec<(String, StateValue)> = def.state_keys.iter().cloned()
            .zip(def.states[idx].iter().cloned()).collect();
        Some(BedrockBlockState {
            name: def.name.clone(), states, index: idx,
            runtime_id: def.hashes[idx],
        })
    }
}

/// Legacy aux/meta families: Bedrock generic id -> Horizon
/// variant ids in aux order (asserted Bedrock data-value /
/// metadata orders: wood oak..dark_oak, coral tube..horn,
/// slab-type tables, banner-pattern 0 creeper..7 globe,
/// monster_egg 0 infested_stone..5
/// infested_chiseled_stone_bricks).
/// Provenance honesty: NO aux order in this table is sourced
/// from the embedded data -- `data/item_table.txt` carries
/// only name/numeric-id/component-flag and the `S|` table in
/// `data/block_registry.txt` only stack sizes; neither has
/// an aux/meta column. The orders are hand-asserted legacy
/// data values, and the tests pin the table against itself
/// (plus spot checks restating it), so they cannot catch a
/// scrambled order. `docs/AUX_ORDER_EVIDENCE.md` checked the
/// table against the BDS 1.21.50.10 behavior packs: its
/// sourced contradictions are fixed here (`prismarine` aux
/// 1/2 and slab2 aux 3/4 swaps; missing smooth aux 3 on
/// `quartz_block`/`sandstone`/`red_sandstone`), and the
/// colour-family contradictions are fixed in the aux APIs
/// below (reversed `banner`/`dye`, dye 16..=19). Uncovered/
/// inferred slots, `bed`/`concrete` colour application and
/// `banner_pattern` aux 8/9 remain unverified, so
/// `AUX_ORDER_VERIFIED` stays `false`.
/// UNVERIFIED, specifically: `banner_pattern` aux 8 `flow` /
/// 9 `guster` are an extrapolation past the asserted
/// 0..=7 range, kept as a labelled guess (an exception to
/// this file's no-guessed-variant rule), not a sourced fact.
/// The only in-repo evidence is that both exist as own items
/// (numeric ids 622/623, right after `globe` 621; stack 1) --
/// and numeric-id order already disagrees with aux order at
/// the head of this family (`flower` id 614 < `creeper` 615,
/// but aux 2 > 0), so id sequence does not prove aux 8/9.
/// Together with the colour families in
/// `bedrock_item_aux_to_horizon` this covers every
/// `AUX_DEPENDENT` id except the documented refusals
/// (`spawn_egg`, `standing_banner`, `wall_banner`,
/// `hard_stained_glass*`); the completeness test pins that
/// accounting so a family cannot silently go missing again.
/// The trailing families (`stone`, `dirt`, `sand`, `coal`,
/// `sponge`, ...) are not in `AUX_DEPENDENT`: aux 0 is the
/// identity variant, so the name-only map stays valid, but
/// their aux variants resolve here too. `red_flower` IS in
/// `AUX_DEPENDENT` (aux 0 is `poppy`; there is no identity
/// Java `red_flower`, so name-only mapping must refuse). `double_stone_block_slab*` shares the single-slab
/// variant table: double is a block state in Java, the item
/// is the slab item. `wood` aux 6/7 are unused (stripped_bit
/// is 0x8, so stripped wood is 8..=13); "" marks the gap.
/// Every variant is a registered Bedrock item id too, except
/// `stone_slab` (Bedrock form is `normal_stone_slab`).
///
/// Machine-readable form of the provenance note above, so
/// callers/reports cannot quietly upgrade these orders to
/// verified fact: `docs/AUX_ORDER_EVIDENCE.md` sourced only
/// part of the table (and its contradictions are fixed), the
/// embedded data has no aux column, and uncovered/inferred
/// slots plus `bed`/`concrete`/`banner_pattern` 8/9 remain
/// unverified. Flip this only together with a complete
/// sourced verification, never on test passage -- the tests
/// pin the table against itself.
pub const AUX_ORDER_VERIFIED: bool = false;
/// The labelled guesses inside `AUX_FAMILIES`: (family, aux,
/// variant) triples extrapolated past the asserted range,
/// kept so the ids resolve, NOT sourced facts. Tests pin
/// that these are exactly the entries this list claims, so
/// a new guess cannot be added without being declared here.
pub const AUX_UNVERIFIED_GUESSES: &[(&str, i32, &str)] = &[
    ("banner_pattern", 8, "flow_banner_pattern"),
    ("banner_pattern", 9, "guster_banner_pattern"),
];
const AUX_FAMILIES: &[(&str, &[&str])] = &[
    ("skull", &["skeleton_skull", "wither_skeleton_skull",
        "zombie_head", "player_head", "creeper_head", "dragon_head",
        "piglin_head"]),
    ("boat", &["oak_boat", "spruce_boat", "birch_boat",
        "jungle_boat", "acacia_boat", "dark_oak_boat",
        "mangrove_boat", "cherry_boat", "pale_oak_boat"]),
    ("chest_boat", &["oak_chest_boat", "spruce_chest_boat",
        "birch_chest_boat", "jungle_chest_boat", "acacia_chest_boat",
        "dark_oak_chest_boat", "mangrove_chest_boat",
        "cherry_chest_boat", "pale_oak_chest_boat"]),
    // Aux 8/9 (flow/guster): UNVERIFIED extrapolation, see the
    // provenance note above -- no aux source in embedded data.
    ("banner_pattern", &["creeper_banner_pattern",
        "skull_banner_pattern", "flower_banner_pattern",
        "mojang_banner_pattern", "field_masoned_banner_pattern",
        "bordure_indented_banner_pattern", "piglin_banner_pattern",
        "globe_banner_pattern", "flow_banner_pattern",
        "guster_banner_pattern"]),
    ("monster_egg", &["infested_stone", "infested_cobblestone",
        "infested_stone_bricks", "infested_mossy_stone_bricks",
        "infested_cracked_stone_bricks",
        "infested_chiseled_stone_bricks"]),
    ("planks", &["oak_planks", "spruce_planks", "birch_planks",
        "jungle_planks", "acacia_planks", "dark_oak_planks"]),
    ("sapling", &["oak_sapling", "spruce_sapling", "birch_sapling",
        "jungle_sapling", "acacia_sapling", "dark_oak_sapling"]),
    ("fence", &["oak_fence", "spruce_fence", "birch_fence",
        "jungle_fence", "acacia_fence", "dark_oak_fence"]),
    ("log", &["oak_log", "spruce_log", "birch_log", "jungle_log"]),
    ("log2", &["acacia_log", "dark_oak_log"]),
    ("leaves", &["oak_leaves", "spruce_leaves", "birch_leaves",
        "jungle_leaves"]),
    ("leaves2", &["acacia_leaves", "dark_oak_leaves"]),
    ("wood", &["oak_wood", "spruce_wood", "birch_wood",
        "jungle_wood", "acacia_wood", "dark_oak_wood", "", "",
        "stripped_oak_wood", "stripped_spruce_wood",
        "stripped_birch_wood", "stripped_jungle_wood",
        "stripped_acacia_wood", "stripped_dark_oak_wood"]),
    ("coral", &["tube_coral", "brain_coral", "bubble_coral",
        "fire_coral", "horn_coral"]),
    ("coral_block", &["tube_coral_block", "brain_coral_block",
        "bubble_coral_block", "fire_coral_block", "horn_coral_block"]),
    ("coral_fan", &["tube_coral_fan", "brain_coral_fan",
        "bubble_coral_fan", "fire_coral_fan", "horn_coral_fan"]),
    ("coral_fan_dead", &["dead_tube_coral_fan", "dead_brain_coral_fan",
        "dead_bubble_coral_fan", "dead_fire_coral_fan",
        "dead_horn_coral_fan"]),
    // Aux 2 is the double tall grass (Java `tall_grass`); the
    // single form is Bedrock `tallgrass` = Java `short_grass`.
    ("double_plant", &["sunflower", "lilac", "tall_grass",
        "large_fern", "rose_bush", "peony"]),
    ("stonebrick", &["stone_bricks", "mossy_stone_bricks",
        "cracked_stone_bricks", "chiseled_stone_bricks"]),
    ("stone_block_slab", &["smooth_stone_slab", "sandstone_slab",
        "petrified_oak_slab", "cobblestone_slab", "brick_slab",
        "stone_brick_slab", "quartz_slab", "nether_brick_slab"]),
    ("stone_block_slab2", &["red_sandstone_slab", "purpur_slab",
        "prismarine_slab", "dark_prismarine_slab",
        "prismarine_brick_slab", "mossy_cobblestone_slab",
        "smooth_sandstone_slab", "red_nether_brick_slab"]),
    ("stone_block_slab3", &["end_stone_brick_slab",
        "smooth_red_sandstone_slab", "polished_andesite_slab",
        "andesite_slab", "diorite_slab", "polished_diorite_slab",
        "granite_slab", "polished_granite_slab"]),
    ("stone_block_slab4", &["mossy_stone_brick_slab",
        "smooth_quartz_slab", "stone_slab", "cut_sandstone_slab",
        "cut_red_sandstone_slab"]),
    ("double_stone_block_slab", &["smooth_stone_slab",
        "sandstone_slab", "petrified_oak_slab", "cobblestone_slab",
        "brick_slab", "stone_brick_slab", "quartz_slab",
        "nether_brick_slab"]),
    ("double_stone_block_slab2", &["red_sandstone_slab",
        "purpur_slab", "prismarine_slab", "dark_prismarine_slab",
        "prismarine_brick_slab", "mossy_cobblestone_slab",
        "smooth_sandstone_slab", "red_nether_brick_slab"]),
    ("double_stone_block_slab3", &["end_stone_brick_slab",
        "smooth_red_sandstone_slab", "polished_andesite_slab",
        "andesite_slab", "diorite_slab", "polished_diorite_slab",
        "granite_slab", "polished_granite_slab"]),
    ("double_stone_block_slab4", &["mossy_stone_brick_slab",
        "smooth_quartz_slab", "stone_slab", "cut_sandstone_slab",
        "cut_red_sandstone_slab"]),
    ("stone", &["stone", "granite", "polished_granite", "diorite",
        "polished_diorite", "andesite", "polished_andesite"]),
    ("dirt", &["dirt", "coarse_dirt", "podzol"]),
    ("sand", &["sand", "red_sand"]),
    ("red_flower", &["poppy", "blue_orchid", "allium", "azure_bluet",
        "red_tulip", "orange_tulip", "white_tulip", "pink_tulip",
        "oxeye_daisy", "cornflower", "lily_of_the_valley"]),
    // Split-aux legacy ids: aux 0 is the identity variant,
    // higher aux are distinct Horizon ids (legacy Bedrock
    // data values). Reverse still prefers the tidy own id.
    ("coal", &["coal", "charcoal"]),
    ("golden_apple", &["golden_apple", "enchanted_golden_apple"]),
    ("sponge", &["sponge", "wet_sponge"]),
    ("prismarine", &["prismarine", "dark_prismarine",
        "prismarine_bricks"]),
    // Aux 3 = smooth variant (furnace result, sourced in
    // docs/AUX_ORDER_EVIDENCE.md extra-aux section).
    ("quartz_block", &["quartz_block", "chiseled_quartz_block",
        "quartz_pillar", "smooth_quartz"]),
    ("sandstone", &["sandstone", "chiseled_sandstone",
        "cut_sandstone", "smooth_sandstone"]),
    ("red_sandstone", &["red_sandstone", "chiseled_red_sandstone",
        "cut_red_sandstone", "smooth_red_sandstone"]),
    ("cobblestone_wall", &["cobblestone_wall",
        "mossy_cobblestone_wall"]),
    ("anvil", &["anvil", "chipped_anvil", "damaged_anvil"]),
    ("wooden_slab", &["oak_slab", "spruce_slab", "birch_slab",
        "jungle_slab", "acacia_slab", "dark_oak_slab"]),
];

impl Registry {
    /// Aux/meta item -> Horizon item. Colour families use
    /// horizon_items::items::BEDROCK_COLOR_AUX_NAMES, except `banner`/`dye`, whose sourced order is
    /// reversed (`horizon_items::items::BEDROCK_BANNER_COLOR_AUX_NAMES`, dye extended to 16..=19;
    /// see `docs/AUX_ORDER_EVIDENCE.md`); `bed`/`concrete` keep
    /// horizon_items::items::BEDROCK_COLOR_AUX_NAMES unproven, unchanged. The rest resolve through
    /// `AUX_FAMILIES` (legacy Bedrock data-value orders). None
    /// for unknown/out-of-range aux and for the documented
    /// refusals (see `AUX_FAMILIES`).
    pub fn bedrock_item_aux_to_horizon(&self, name: &str, aux: i32)
        -> Option<String> {
        let short = short_id(name);
        if !prefixed_contains(&self.item_by_name, name, short) {
            return None;
        }
        let color = || horizon_items::items::BEDROCK_COLOR_AUX_NAMES.get(aux as usize).copied();
        let reversed = || horizon_items::items::BEDROCK_BANNER_COLOR_AUX_NAMES.get(aux as usize).copied();
        let dye_color = || {
            if (16..=19).contains(&aux) {
                DYE_AUX_EXTRA.get((aux - 16) as usize).copied()
            } else {
                reversed()
            }
        };
        let to: String = match short {
            "dye" => format!("{}_dye", dye_color()?),
            "bed" | "item.bed" => format!("{}_bed", color()?),
            "banner" => format!("{}_banner", reversed()?),
            "carpet" => format!("{}_carpet", color()?),
            "wool" => format!("{}_wool", color()?),
            "concrete" => format!("{}_concrete", color()?),
            "concrete_powder" => format!("{}_concrete_powder", color()?),
            "stained_glass" => format!("{}_stained_glass", color()?),
            "stained_glass_pane" => format!("{}_stained_glass_pane", color()?),
            "stained_hardened_clay" => format!("{}_terracotta", color()?),
            // Refusals, never a guessed variant: spawn_egg aux is a
            // legacy entity numeric id; standing/wall banner aux
            // is rotation/facing (colour is block-entity data, the
            // item form is `banner`); hard_stained_glass* is
            // Bedrock-only education glass with no Horizon id.
            "spawn_egg" | "standing_banner" | "wall_banner"
            | "hard_stained_glass" | "hard_stained_glass_pane" =>
                return None,
            _ => match AUX_FAMILIES.iter().find(|(f, _)| *f == short) {
                // "" entries are unused aux values (wood 6/7).
                Some((_, variants)) => variants
                    .get(aux as usize)
                    .filter(|v| !v.is_empty())?
                    .to_string(),
                None if aux == 0 => return self.bedrock_item_to_horizon(name),
                None => return None,
            },
        };
        Some(format!("minecraft:{to}"))
    }

    /// Horizon item -> (Bedrock item, aux). The colour families
    /// collapse to their legacy aux form (pinned behaviour:
    /// `red_wool` -> (`wool`, 14) even though `red_wool` also
    /// exists as an own Bedrock id; `bed`/`banner` have no own
    /// id at all). `banner`/`dye` use the sourced reversed
    /// order (`red_banner` -> (`banner`, 1), `red_dye` ->
    /// (`dye`, 1)); dye colours with a 16..=19 form prefer it
    /// (`black_dye` -> 16, not legacy ink-sac aux 0).
    /// `bed`/`concrete` keep horizon_items::items::BEDROCK_COLOR_AUX_NAMES unproven, unchanged.
    /// Every other variant prefers its modern own
    /// Bedrock id at aux 0 -- the tidy form the vanilla creative
    /// menu shows -- via the name map; the `AUX_FAMILIES` reverse
    /// lookup is only the fallback for a variant with no Bedrock
    /// form of its own. None when the id has no Bedrock item.
    pub fn horizon_item_to_bedrock_aux(&self, name: &str)
        -> Option<(String, i32)> {
        let short = short_id(name);
        for (suffix, bedrock) in [("_dye", "dye"), ("_bed", "bed"),
            ("_banner", "banner"), ("_carpet", "carpet"),
            ("_wool", "wool"), ("_concrete_powder", "concrete_powder"),
            ("_concrete", "concrete"),
            ("_stained_glass_pane", "stained_glass_pane"),
            ("_stained_glass", "stained_glass"),
            ("_terracotta", "stained_hardened_clay")] {
            if let Some(c) = short.strip_suffix(suffix) {
                // banner/dye: sourced reversed order; dye colours
                // with a 16..=19 form prefer it over the legacy
                // reversed aux (see DYE_AUX_EXTRA). All other
                // colour families (bed/concrete included,
                // unproven) keep horizon_items::items::BEDROCK_COLOR_AUX_NAMES.
                let aux = match bedrock {
                    "dye" => DYE_AUX_EXTRA.iter().position(|x| *x == c)
                        .map(|i| 16 + i as i32)
                        .or_else(|| horizon_items::items::BEDROCK_BANNER_COLOR_AUX_NAMES.iter()
                            .position(|x| *x == c).map(|i| i as i32)),
                    "banner" => horizon_items::items::BEDROCK_BANNER_COLOR_AUX_NAMES.iter()
                        .position(|x| *x == c).map(|i| i as i32),
                    _ => horizon_items::items::BEDROCK_COLOR_AUX_NAMES.iter()
                        .position(|x| *x == c).map(|i| i as i32),
                };
                if let Some(aux) = aux {
                    // Plain terracotta is hardened_clay, not aux form,
                    // when the colour prefix is absent (handled below).
                    return Some((format!("minecraft:{bedrock}"), aux));
                }
            }
        }
        if let Some(own) = self.horizon_item_to_bedrock(name) {
            return Some((own, 0));
        }
        for (family, variants) in AUX_FAMILIES {
            // "" entries are unused aux gaps (wood 6/7), not a
            // variant: without the non-empty check an empty
            // name resolved to (`wood`, 6).
            if let Some(i) = variants.iter()
                .position(|v| !v.is_empty() && *v == short) {
                return Some((format!("minecraft:{family}"), i as i32));
            }
        }
        None
    }

    /// Spawn-egg item for an entity, either edition's spelling in,
    /// Bedrock egg id out (None when the entity has no egg).
    /// A Bedrock-only entity with a real egg (`npc`:
    /// `has_spawn_egg` in the actor identifiers and a registered
    /// `npc_spawn_egg` item) still resolves to that egg even
    /// though it has no Horizon name to derive it from; the
    /// Horizon-name form is only the preferred spelling, not a
    /// gate. (The egg stays out of the creative menu:
    /// `creative_entry_is_tidy` refuses `npc_spawn_egg` as
    /// Bedrock-only before its spawn-egg cross-check.)
    pub fn entity_spawn_egg(&self, entity: &str) -> Option<String> {
        let bedrock = self.horizon_entity_to_bedrock(entity)
            .or_else(|| self.entity(entity).map(|e| e.id.clone()))?;
        let def = self.entity(&bedrock)?;
        if !def.has_spawn_egg { return None; }
        if let Some(horizon) = self.bedrock_entity_to_horizon(&bedrock) {
            let egg = format!("{horizon}_spawn_egg");
            // Bedrock egg ids use Java spelling except zombie_pigman.
            if self.item_by_name.contains_key(&egg) { return Some(egg); }
        }
        let legacy = format!("minecraft:{}_spawn_egg", short_id(&bedrock));
        self.item_by_name.contains_key(&legacy).then_some(legacy)
    }
}

/// Registry completeness vs the Horizon (Java-shaped) id space,
/// counted from the live Bedrock data, not restated by hand.
/// `mapped` ids cross by name (`bedrock_*_to_horizon` is `Some`);
/// the rest are exactly the documented non-mappings: aux/meta
/// families (variant only via the `*_aux` APIs) and Bedrock-only
/// ids (education/chemistry/internal, no Horizon counterpart).
/// There is no third bucket: a Bedrock id that is neither mapped,
/// aux, nor Bedrock-only would be a completeness bug, and the
/// counts below are pinned by tests so data/table drift shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RegistryCompleteness {
    pub blocks: usize,
    pub blocks_mapped: usize,
    pub blocks_aux: usize,
    pub blocks_bedrock_only: usize,
    pub items: usize,
    pub items_mapped: usize,
    pub items_aux: usize,
    pub items_bedrock_only: usize,
    pub entities: usize,
    pub entities_mapped: usize,
    pub entities_bedrock_only: usize,
}

/// Registered Bedrock ids the vanilla creative menu never shows
/// under that id, beyond the aux-generic and Bedrock-only
/// buckets: legacy `item.*` duplicates of a modern item form,
/// double slabs (double is a placement state; the menu shows
/// the slab), sign block forms (the menu shows the `*_sign` /
/// `*_hanging_sign` item), state-carrying block forms
/// (`lit_furnace`, `powered_repeater`, ...; `lit_pumpkin` is
/// the exception -- it IS the Bedrock menu id for the jack
/// o'lantern), fluid/portal/fire and other internal block
/// forms, deprecated/placeholder/education leftovers, and
/// growth/placement forms whose menu entry is a different id
/// (`carrots` -> `carrot`, `cave_vines` -> `glow_berries`,
/// `filled_map`/`shulker_box`/`powder_snow` -> the empty /
/// undyed / bucket forms Bedrock actually lists), and
/// `suspicious_stew`: a plain food id, but Bedrock's creative
/// menu does not list it (its brief 1.20.10 appearance was an
/// unintended change, removed in 1.20.30; the shipped 1.21.50
/// catalog has the other three stews and no suspicious stew),
/// so it is not an operator/NBT-carrying remainder either.
/// Before this check, 221 registered ids passed
/// `creative_entry_is_tidy` without being in the shipped
/// catalog; the classes here cut that to the 27
/// operator/NBT-carrying forms documented on
/// `creative_entry_is_tidy`, and the creative test pins the
/// exact remainder so a new false positive cannot slip in.
fn creative_never_shown(short: &str) -> bool {
    const NEVER: &[&str] = &[
        // State-carrying forms (lit_pumpkin excluded, above).
        "powered_repeater", "powered_comparator",
        "unpowered_repeater", "unpowered_comparator",
        "unlit_redstone_torch", "daylight_detector_inverted",
        // Fluid / portal / fire / internal block forms.
        "water", "lava", "flowing_water", "flowing_lava",
        "portal", "end_portal", "end_gateway", "fire",
        "soul_fire", "bubble_column", "moving_block",
        "piston_arm_collision", "sticky_piston_arm_collision",
        "unknown", "client_request_placeholder_block",
        // Education / removed leftovers with no menu entry.
        "chalkboard", "lab_table", "netherreactor",
        // Growth / placement forms; menu id differs.
        "carrots", "potatoes", "cocoa", "melon_stem",
        "pumpkin_stem", "pitcher_crop", "torchflower_crop",
        "sweet_berry_bush", "cave_vines",
        "cave_vines_body_with_berries",
        "cave_vines_head_with_berries", "frosted_ice",
        "redstone_wire", "trip_wire", "tallgrass",
        "wooden_slab", "bamboo_sapling", "petrified_oak_slab",
        "filled_map", "shulker_box", "powder_snow",
        "standing_sign", "wall_sign", "candle_cake",
        // Food the Bedrock creative menu never lists (above);
        // its effect rides the aux/meta, so no meta form of it
        // is a vanilla menu entry either.
        "suspicious_stew",
    ];
    NEVER.contains(&short)
        || short.starts_with("item.")
        || short.starts_with("deprecated_")
        || (short.starts_with("lit_") && short != "lit_pumpkin")
        || double_slab_java(short).is_some()
        || short.ends_with("_standing_sign")
        || short.ends_with("_wall_sign")
        || short.ends_with("_standing_hanging_sign")
        || short.ends_with("_wall_hanging_sign")
        || short.ends_with("_candle_cake")
        || short.ends_with("_coral_wall_fan")
}

impl Registry {
    pub fn completeness(&self) -> RegistryCompleteness {
        // Counted by actually running the forward maps, not by
        // assuming every non-aux/non-Bedrock-only id maps: if a
        // table edit breaks a mapping, `mapped` drops here
        // instead of the bucket arithmetic papering over it.
        // Unmapped ids split into the two documented buckets;
        // the completeness test pins that the split is exact
        // (no unmapped id outside both buckets).
        let mut c = RegistryCompleteness {
            blocks: self.blocks.len(), blocks_mapped: 0,
            blocks_aux: 0, blocks_bedrock_only: 0,
            items: self.items.len(), items_mapped: 0,
            items_aux: 0, items_bedrock_only: 0,
            entities: self.entities.len(), entities_mapped: 0,
            entities_bedrock_only: 0,
        };
        for name in &self.block_order {
            if self.bedrock_block_to_horizon(name).is_some() {
                c.blocks_mapped += 1;
            } else if AUX_DEPENDENT.contains(&short_id(name)) {
                c.blocks_aux += 1;
            } else {
                c.blocks_bedrock_only += 1;
            }
        }
        for (name, _, _) in &self.items {
            if self.bedrock_item_to_horizon(name).is_some() {
                c.items_mapped += 1;
            } else if AUX_DEPENDENT.contains(&short_id(name)) {
                c.items_aux += 1;
            } else {
                c.items_bedrock_only += 1;
            }
        }
        for e in &self.entities {
            if self.bedrock_entity_to_horizon(&e.id).is_some() {
                c.entities_mapped += 1;
            } else {
                c.entities_bedrock_only += 1;
            }
        }
        c
    }

    /// One creative-menu entry is tidy (vanilla-shaped) when it
    /// carries the full `minecraft:` id the catalog stores (a
    /// bare or foreign-namespace name is not a stored menu
    /// entry), the item is registered, is not a
    /// Bedrock-only/internal id (`allow`, `element_*`, `hard_*`,
    /// education, ...), is not a legacy aux-generic form the
    /// vanilla menu never shows (`wool`, `dye`, `spawn_egg`,
    /// ...; the aux-colour `bed` / `banner` forms ARE vanilla
    /// menu entries and pass), is not one of the other
    /// never-shown forms in `creative_never_shown` (legacy
    /// `item.*` duplicates, double slabs, sign block forms,
    /// `lit_*`/powered state forms, fluid/portal/fire blocks,
    /// growth forms), is not `air`, a spawn egg really is the
    /// egg of a registered `has_spawn_egg` entity (cross-checked
    /// through `entity_spawn_egg`, so an egg-shaped id for an
    /// entity with no egg cannot pass), and any block-state
    /// payload decodes to a canonical registered state of that
    /// block (`block_states_runtime_id`: strict parse, registered
    /// NBT tag per key, strict state, so a wrong/textureless
    /// pose cannot pass). Honest limit: operator/NBT-carrying forms
    /// the shipped catalog does not list (`barrier`,
    /// `command_block`, `light_block*`, `structure_block`,
    /// `written_book`, ...) still pass this shape check -- tidy
    /// is not catalog membership, and the creative test pins
    /// that exact 27-id remainder. The catalog itself lives in
    /// `inventory::creative_catalog`; this is the single
    /// registry-side rule it is validated against.
    pub fn creative_entry_is_tidy(
        &self, name: &str, block_states_nbt: Option<&[u8]>,
    ) -> bool {
        let Some(short) = name.strip_prefix("minecraft:") else {
            return false;
        };
        if short == "air" || short.contains(':')
            || bedrock_only(short) || creative_never_shown(short)
            || !self.item_by_name.contains_key(name)
            || (AUX_DEPENDENT.contains(&short)
                && !matches!(short, "bed" | "banner")) {
            return false;
        }
        if short.ends_with("_spawn_egg")
            && !self.entities.iter()
                .any(|e| self.entity_spawn_egg(&e.id).as_deref()
                    == Some(name)) {
            return false;
        }
        match block_states_nbt {
            None => true,
            Some(bytes) => self
                .block_states_runtime_id(name, bytes)
                .is_some(),
        }
    }

    /// Strict block-state payload -> runtime hash, the
    /// production form of the tidy check above: payload must
    /// parse strictly (`parse_block_states_nbt`: empty root
    /// name, no duplicate/empty keys, no trailing bytes),
    /// carry exactly the block's full registered state-key
    /// set (all 441 shipped catalog payloads do; a partial
    /// payload would silently default-fill the missing keys
    /// in `runtime_id_strict`, which is a truncated/corrupt
    /// stored form, not a pose), carry each state under its
    /// registered NBT tag (byte for `b` keys, int for `i`,
    /// string for `s` -- a bool state stored as an int tag
    /// hashed correctly by value alone but is not the
    /// canonical stored form), and resolve to a canonical
    /// registered state (the strict resolved scan, never
    /// the lenient default-state fallback of `runtime_id`;
    /// an empty payload for a keyless block is its default
    /// hash, as `runtime_id_strict` with no overrides).
    pub fn block_states_runtime_id(
        &self, block: &str, block_states_nbt: &[u8],
    ) -> Option<i32> {
        let def = self.blocks.get(block)?;
        let tagged = parse_block_states_nbt_tagged(block_states_nbt)?;
        if tagged.len() != def.state_keys.len() {
            return None;
        }
        // Resolve each key to its index once, on the def
        // already in hand: the old form membership-checked
        // every key with `contains`, built a `(key, value)`
        // vec, then `runtime_id_strict` re-hashed the block
        // name to get this def back and `strict_state_index`
        // re-resolved every key by `position`. Exact key
        // set still holds: duplicates are already malformed
        // in the parser, so equal length plus a resolved
        // index per key is set equality (distinct key
        // strings cannot resolve to the same index).
        let mut over: Vec<(usize, &StateValue)> =
            Vec::with_capacity(tagged.len());
        for (key, tag, value) in &tagged {
            let i = def.state_keys.iter().position(|k| k == key)?;
            let want = match self.state_key_types.get(key) {
                Some('b') => 1,
                Some('i') => 3,
                Some('s') => 8,
                _ => return None,
            };
            if *tag != want {
                return None;
            }
            over.push((i, value));
        }
        if over.is_empty() {
            return Some(def.default_hash());
        }
        over.sort_unstable_by_key(|(i, _)| *i);
        def.find_state_resolved(&over).map(|i| def.hashes[i])
    }

    /// Creative-catalog entry -> block runtime hash, strict
    /// end to end over the stored form: `None` payload is the
    /// block's default state (`runtime_id_strict`, so an
    /// unknown block is `None`, not a bare-name hash); a
    /// present payload must be canonical base64
    /// (`decode_base64_strict`) decoding to a strict canonical
    /// state (`block_states_runtime_id`). This is the call
    /// `inventory::CreativeEntry::block_runtime_id` makes
    /// (with its item->block mapped name), panicking loudly
    /// on `None` instead of falling back to the default pose,
    /// so a corrupted catalog entry fails where it can be
    /// seen rather than rendering wrong/textureless silently.
    pub fn creative_block_runtime_id(
        &self, block: &str, block_states_b64: Option<&str>,
    ) -> Option<i32> {
        match block_states_b64 {
            None => self.runtime_id_strict(block, &[]),
            Some(text) => self.block_states_runtime_id(
                block, &decode_base64_strict(text)?),
        }
    }

    /// Meta-aware form of `creative_entry_is_tidy`: the aux/meta
    /// a menu entry carries must be a real variant, or the entry
    /// renders wrong/textureless even though its id is tidy.
    /// Bounded here are the families whose meta range is a
    /// registry fact: colour-meta entries (`bed`, `banner`,
    /// `firework_star`) 0..=15, `goat_horn` instruments 0..=7,
    /// `ominous_bottle` amplifier 0..=4, `empty_map` 0 (plain)
    /// or 2 (locator), and the potion_type range -- drink /
    /// splash / lingering meta is a contiguous potion_type
    /// aux 0..=46, and `arrow` is 0 (plain) or 6..=47 (tipped:
    /// potion aux + 1, so 1..=5 would be the non-effect
    /// water/mundane/long_mundane/thick/awkward forms, which
    /// are not real arrows). The kind names behind those aux
    /// values stay owned by `items::creative_variant_name`;
    /// only the range is restated, so a registry-only
    /// validation can no longer pass e.g. `potion` meta 99.
    /// Every other tidy id carries meta 0 in the vanilla
    /// catalog; a nonzero meta on one is not a vanilla menu
    /// entry. A block-state payload likewise only ever rides
    /// a meta-0 entry in the stored catalog (441/441), so
    /// payload + nonzero meta is not a vanilla stored form.
    pub fn creative_entry_is_tidy_meta(
        &self, name: &str, meta: u32,
        block_states_nbt: Option<&[u8]>,
    ) -> bool {
        if !self.creative_entry_is_tidy(name, block_states_nbt) {
            return false;
        }
        if block_states_nbt.is_some() && meta != 0 {
            return false;
        }
        match short_id(name) {
            "bed" | "banner" | "firework_star" => meta <= 15,
            "goat_horn" => meta <= 7,
            "ominous_bottle" => meta <= 4,
            "empty_map" => matches!(meta, 0 | 2),
            "potion" | "splash_potion" | "lingering_potion" => {
                meta <= 46
            }
            "arrow" => meta == 0 || (6..=47).contains(&meta),
            _ => meta == 0,
        }
    }

    /// Whole-entry creative audit over the catalog's stored
    /// (base64) form: meta-aware tidy plus both payload
    /// strings canonical base64 (`base64_is_canonical`, so a
    /// corrupted character cannot hide behind the lenient
    /// decoder) decoding to a well-formed, non-empty
    /// little-endian NBT compound with an empty root name
    /// (`horizon_core::nbt::bedrock_le_root_entries`: every tag/length walked,
    /// duplicate keys, negative lengths, truncation and
    /// trailing garbage all rejected -- a payload that is
    /// present but carries nothing, or is corrupt past its
    /// first byte, is not a vanilla stored form). The stored
    /// form carries at most one payload: no shipped entry
    /// has both block-states and item NBT (0/1713), so both
    /// present is rejected outright. Item NBT only ever
    /// rides the four NBT families, each with one exact root
    /// shape in the shipped catalog -- `banner`
    /// `{Type:int}`, `enchanted_book` `{ench:list}`,
    /// `firework_rocket` `{Fireworks:compound}`,
    /// `firework_star` `{FireworksItem:compound,
    /// customColor:int}` -- so NBT on any other id, or a
    /// root key/tag/order drift on those four, is not a
    /// vanilla stored form. The block-state payload is
    /// additionally parsed strictly to a canonical
    /// registered state by `creative_entry_is_tidy_meta`.
    /// Honest limit: the item NBT payload's inner semantics
    /// (enchantment ids/levels inside `ench`, banner pattern
    /// type, firework colours) are owned by
    /// `items`/`inventory`, so this audit proves canonical
    /// encoding + exact root shape + well-formed NBT
    /// structure, not that the inner contents are
    /// vanilla-shaped.
    pub fn creative_entry_payloads_tidy(
        &self, name: &str, meta: u32,
        block_states_b64: Option<&str>, nbt_b64: Option<&str>,
    ) -> bool {
        if block_states_b64.is_some() && nbt_b64.is_some() {
            return false;
        }
        let states_ok = match block_states_b64 {
            None => true,
            Some(text) => base64_is_canonical(text)
                && horizon_core::nbt::bedrock_le_root_entries(
                    &decode_base64(text))
                    .is_some_and(|entries| !entries.is_empty()),
        };
        // Exact (tag, key) root shape per NBT family, in
        // stored order; any other id carries no item NBT.
        let want_root: &[(u8, &str)] = match name {
            "minecraft:banner" => &[(3, "Type")],
            "minecraft:enchanted_book" => &[(9, "ench")],
            "minecraft:firework_rocket" => &[(10, "Fireworks")],
            "minecraft:firework_star" => {
                &[(10, "FireworksItem"), (3, "customColor")]
            }
            _ => &[],
        };
        let nbt_ok = match nbt_b64 {
            None => true,
            Some(text) => base64_is_canonical(text)
                && horizon_core::nbt::bedrock_le_root_entries(
                    &decode_base64(text))
                    .is_some_and(|root| {
                        root.len() == want_root.len()
                            && root.iter().zip(want_root).all(
                                |((tag, key), (want_tag, want_key))| {
                                    tag == want_tag
                                        && &key[..] == want_key.as_bytes()
                                })
                    }),
        };
        if !states_ok || !nbt_ok {
            return false;
        }
        let states = block_states_b64.map(decode_base64);
        self.creative_entry_is_tidy_meta(name, meta, states.as_deref())
    }
}

/// Creative tabs in menu order are tidy when every category is
/// a vanilla tab (1 construction, 2 nature, 3 equipment,
/// 4 items), tabs never interleave (non-decreasing), and all
/// four tabs are actually present -- an empty or partial
/// catalog is not a tidy vanilla menu, however vacuously
/// ordered its categories are.
pub fn creative_categories_tidy(categories: &[i32]) -> bool {
    categories.iter().all(|c| (1..=4).contains(c))
        && categories.windows(2).all(|w| w[0] <= w[1])
        && (1..=4).all(|tab| categories.contains(&tab))
}

pub fn air_hash() -> i32 { block_hash("minecraft:air", &[]) }

/// Parse a little-endian NBT compound of scalar block states — the
/// exact payload PocketMine BedrockData stores base64-encoded in
/// creativeitems.json `block_states`, and the same LE-NBT form the
/// client expects inside item extra data. Only the scalar tags block
/// states use are accepted (byte / int / string); anything else, a
/// truncated buffer, or trailing garbage returns None. Strict like
/// `bedrock_le_root_entries`: the root name must be empty (the
/// stored form) and keys must be non-empty and unique -- a named
/// root or a duplicated key (last-one-wins in the lenient
/// `runtime_id` path) is malformed, not a state payload.
pub fn parse_block_states_nbt(bytes: &[u8]) -> Option<Vec<(String, StateValue)>> {
    parse_block_states_nbt_tagged(bytes).map(|tagged| {
        tagged.into_iter().map(|(k, _, v)| (k, v)).collect()
    })
}

/// `parse_block_states_nbt` keeping each entry's NBT tag, so
/// `Registry::block_states_runtime_id` can check the tag against
/// the key's registered type. Decoded by the single NBT owner
/// (`horizon_core::nbt` Bedrock little-endian): duplicate keys
/// and trailing bytes are refused there, the empty-root-name /
/// non-empty-key / scalar-only rules here. Entries come back in
/// the owner's key order, not stored order; both callers look
/// states up by key, so order carries no meaning.
fn parse_block_states_nbt_tagged(
    bytes: &[u8],
) -> Option<Vec<(String, u8, StateValue)>> {
    use horizon_core::nbt::{Limits, Tag};
    // Scalar compound only: a nested container value is past
    // the depth cap and refused, as the old tag match refused
    // it. Node/byte caps only bound work by the input size.
    let limits = Limits {
        max_bytes: bytes.len(),
        max_nodes: bytes.len() + 1,
        max_depth: 1,
    };
    let (root, used) =
        horizon_core::nbt::read_bedrock_named(bytes, limits)
            .ok()?;
    if used != bytes.len() || !root.name.0.is_empty() {
        return None;
    }
    let Tag::Compound(map) = root.tag else {
        return None;
    };
    let mut out = Vec::with_capacity(map.len());
    for (key, value) in map {
        let key = key.to_string().ok()?;
        if key.is_empty() {
            return None;
        }
        let (tag, value) = match value {
            Tag::Byte(v) => (1, StateValue::Int(i64::from(v))),
            Tag::Int(v) => (3, StateValue::Int(i64::from(v))),
            Tag::String(v) =>
                (8, StateValue::Str(v.to_string().ok()?)),
            _ => return None,
        };
        out.push((key, tag, value));
    }
    Some(out)
}

#[cfg(all(test, feature = "core-tests"))]
mod tests {
    use super::*;
    #[test]
    fn bh_g1_biome_161_redwood_taiga_hills_mutated() {
        // The registry table is the biome_params owner
        // table itself (same allocation), not a copy:
        // the former one-row 161 duplicate is deleted.
        assert!(std::ptr::eq(
            REGISTRY_BIOME_NAME_IDS,
            crate::biome_params::BEDROCK_DEFINITION_BIOMES));
        assert_eq!(REGISTRY_BIOME_NAME_IDS.len(), 87);
        // Exactly one 161 row, resolving through the
        // owner table in both directions.
        assert_eq!(REGISTRY_BIOME_NAME_IDS.iter()
            .filter(|(id, _)| *id == 161).count(), 1);
        // (former duplicate 161 const deleted: zero
        // production/external callers; owner row pins 161.)
        assert_eq!(crate::biome_params::
            bedrock_definition_name(
                161),
            Some("redwood_taiga_hills_mutated"));
        assert_eq!(crate::biome_params::
            bedrock_definition_id(
                "redwood_taiga_hills_mutated"),
            Some(161));
        // Id/name round-trip, exact and strict, via
        // the biome_params owner resolvers (the former
        // registry helpers were deleted: tests-only,
        // zero production callers). Owner semantics:
        // bare or one `minecraft:` prefix resolves.
        assert_eq!(crate::biome_params::
            bedrock_definition_id(
                "redwood_taiga_hills_mutated"), Some(161));
        assert_eq!(crate::biome_params::
            bedrock_definition_name(161),
            Some("redwood_taiga_hills_mutated"));
        assert_eq!(crate::biome_params::
            bedrock_definition_id(
                "minecraft:redwood_taiga_hills_mutated"),
            Some(161));
        assert_eq!(crate::biome_params::
            bedrock_definition_id(
                "redwood_taiga_mutated"), Some(160));
        assert_eq!(crate::biome_params::
            bedrock_definition_name(160),
            Some("redwood_taiga_mutated"));
        assert_eq!(crate::biome_params::
            bedrock_definition_name(50), None);
        assert_eq!(crate::biome_params::
            bedrock_definition_id(""), None);
        // Unknown names fail closed: `None`, never a
        // substituted default (plains/ocean) and never
        // stone-masked -- `stone` is a block, not a
        // biome, in bare or prefixed form. Java names,
        // case/whitespace variants, foreign namespaces
        // and invented mutated forms are likewise
        // unknown to the owner definition resolver
        // (Java names resolve only via its alias lane;
        // `minecraft:plains` is a shipped definition
        // and does resolve under owner semantics).
        for unknown in ["stone", "minecraft:stone",
                        "not_a_biome", "windswept_hills",
                        "foo:plains",
                        "Plains", "plains ", " plains",
                        "stone_beach_mutated",
                        "redwood_taiga_hills"] {
            assert_eq!(crate::biome_params::
                bedrock_definition_id(unknown),
                None, "unknown name {unknown:?}");
        }
        for unknown_id in [-1, 50, 51, 128, 194, 999] {
            assert_eq!(crate::biome_params::
                bedrock_definition_name(unknown_id),
                None, "unknown id {unknown_id}");
        }
        // Every row round-trips through the
        // biome_params owner resolvers; no duplicate
        // id or name rows. Counted
        // explicitly so all 87 rows resolving is
        // pinned, not just each row checked in passing.
        let mut resolved = 0usize;
        for (id, name) in REGISTRY_BIOME_NAME_IDS {
            resolved += 1;
            assert_eq!(crate::biome_params::
                bedrock_definition_name(*id), Some(*name));
            assert_eq!(crate::biome_params::
                bedrock_definition_id(name), Some(*id));
            assert_eq!(REGISTRY_BIOME_NAME_IDS.iter()
                .filter(|(i, _)| i == id).count(), 1,
                "id {id} carried more than once");
            assert_eq!(REGISTRY_BIOME_NAME_IDS.iter()
                .filter(|(_, n)| n == name).count(), 1,
                "name {name:?} carried more than once");
        }
        assert_eq!(resolved, 87);
        // The name really is in the biome-definitions
        // blob sent to clients (BDS provenance above).
        let blob = biome_definitions_nbt();
        assert!(blob.windows(
            b"redwood_taiga_hills_mutated".len())
            .any(|w| w == b"redwood_taiga_hills_mutated"));
    }

    #[test]
    fn registry_counts() {
        let r = registry();
        assert_eq!(r.blocks.len(), 1253);
        assert_eq!(r.state_count, 15162);
        assert_eq!(r.items.len(), 1789);
        assert_eq!(r.runtime_id("minecraft:stone", &[]), -2144268767);
    }

    #[test]
    fn bh_registry_prefixed_contains_no_alloc_route() {
        // `prefixed_contains` probes a qualified name in
        // place instead of formatting `minecraft:{short}`;
        // it must answer exactly what the formatted probe
        // did for qualified, bare, foreign-namespace and
        // double-prefixed names alike.
        let map: HashMap<String, i32> = [
            ("minecraft:stone".to_string(), 1),
            ("minecraft:foo:bar".to_string(), 2),
        ].into_iter().collect();
        for name in ["minecraft:stone", "stone",
                     "minecraft:does_not_exist",
                     "does_not_exist", "foo:stone",
                     "foo:bar", "minecraft:foo:bar",
                     "minecraft:minecraft:stone", ""] {
            assert_eq!(
                prefixed_contains(&map, name, short_id(name)),
                map.contains_key(
                    &format!("minecraft:{}", short_id(name))),
                "{name}");
        }
        // Every caller routed through it keeps its old
        // qualified/bare/foreign answers.
        let r = registry();
        for name in ["stone", "minecraft:stone"] {
            assert_eq!(r.bedrock_block_to_horizon(name).as_deref(),
                Some("minecraft:stone"), "{name}");
            assert_eq!(r.horizon_block_to_bedrock(name).as_deref(),
                Some("minecraft:stone"), "{name}");
        }
        for name in ["stick", "minecraft:stick"] {
            assert_eq!(r.bedrock_item_to_horizon(name).as_deref(),
                Some("minecraft:stick"), "{name}");
            assert_eq!(r.horizon_item_to_bedrock(name).as_deref(),
                Some("minecraft:stick"), "{name}");
        }
        for name in ["dye", "minecraft:dye"] {
            assert_eq!(
                r.bedrock_item_aux_to_horizon(name, 1).as_deref(),
                Some("minecraft:red_dye"), "{name}");
        }
        for name in ["standing_sign", "minecraft:standing_sign"] {
            assert_eq!(r.max_stack_size(name), 16, "{name}");
        }
        assert_eq!(r.bedrock_block_to_horizon("foo:stone"), None);
        assert_eq!(r.horizon_block_to_bedrock("foo:stone"), None);
        assert_eq!(r.bedrock_item_to_horizon("foo:stick"), None);
        assert_eq!(r.horizon_item_to_bedrock("foo:stick"), None);
        assert_eq!(r.bedrock_item_aux_to_horizon("foo:dye", 1), None);
        assert_eq!(r.max_stack_size("foo:standing_sign"), 64);
        assert_eq!(
            r.bedrock_block_to_horizon("minecraft:minecraft:stone"),
            None);
    }

    #[test]
    fn bh_n_entity_registry() {
        let r = registry();
        assert_eq!(r.entities.len(), 129);
        assert_eq!(r.entity_by_id.len(), 129);
        assert_eq!(r.entity_by_rid.len(), 129, "rid collision");
        assert_eq!(r.entity("minecraft:player").unwrap().rid, 257);
        assert!(r.entity("cow").unwrap().has_spawn_egg);
        assert_eq!(r.entities.iter().filter(|e| e.summonable).count(), 104);
        assert_eq!(r.entities.iter().filter(|e| e.has_spawn_egg).count(), 82);
        // Egg items use Java spelling; entity ids do not. Exact
        // mismatch set, so data drift is caught, not papered over.
        let mut no_egg: Vec<&str> = r.entities.iter()
            .filter(|e| e.has_spawn_egg)
            .map(|e| e.id.strip_prefix("minecraft:").unwrap())
            .filter(|s| !r.item_by_name.contains_key(&format!("minecraft:{s}_spawn_egg")))
            .collect();
        no_egg.sort();
        assert_eq!(no_egg, ["evocation_illager", "tropicalfish",
            "villager_v2", "zombie_villager_v2"]);
        for egg in ["evoker_spawn_egg", "tropical_fish_spawn_egg",
                    "villager_spawn_egg", "zombie_villager_spawn_egg"] {
            assert!(r.item_by_name.contains_key(&format!("minecraft:{egg}")), "{egg}");
        }
    }

    #[test]
    fn bh_n_data_integrity() {
        let r = registry();
        assert_eq!(r.by_hash.len(), r.state_count, "block-state hash collision");
        assert_eq!(r.item_by_name.len(), r.items.len(), "dup item name");
        assert_eq!(r.item_by_id.len(), r.items.len(), "dup item network id");
        assert_eq!(r.block_order.len(), r.blocks.len());
        for def in r.blocks.values() {
            assert_eq!(def.states.len(), def.hashes.len(), "{}", def.name);
            assert!(def.default_index < def.states.len(), "{}", def.name);
            for drop in &def.drops {
                assert!(r.item_by_name.contains_key(drop), "{} drops {drop}", def.name);
            }
            for (i, h) in def.hashes.iter().enumerate() {
                assert_eq!(r.by_hash[h], (def.name.clone(), i));
            }
        }
        // Only block with no same-name item: reeds (item is sugar_cane).
        let orphan: Vec<&String> = r.block_order.iter()
            .filter(|b| !r.item_by_name.contains_key(*b)).collect();
        assert_eq!(orphan, ["minecraft:reeds"]);
        for short in r.item_stack_sizes.keys() {
            assert!(r.item_by_name.contains_key(&format!("minecraft:{short}")), "{short}");
        }
        assert_eq!(r.item_stack_sizes.len(), 221);
    }

    #[test]
    fn bh_n_block_item_mapping() {
        let r = registry();
        for (bed, hor) in [
            ("minecraft:grass_path", "minecraft:dirt_path"),
            ("minecraft:portal", "minecraft:nether_portal"),
            ("minecraft:reeds", "minecraft:sugar_cane"),
            ("minecraft:mob_spawner", "minecraft:spawner"),
            ("minecraft:snow", "minecraft:snow_block"),
            ("minecraft:snow_layer", "minecraft:snow"),
            ("minecraft:lit_furnace", "minecraft:furnace"),
            ("minecraft:double_cut_copper_slab", "minecraft:cut_copper_slab"),
            ("minecraft:oak_double_slab", "minecraft:oak_slab"),
            ("minecraft:acacia_standing_sign", "minecraft:acacia_sign"),
            ("minecraft:darkoak_standing_sign", "minecraft:dark_oak_sign"),
            ("minecraft:wooden_door", "minecraft:oak_door"),
        ] {
            assert_eq!(r.bedrock_block_to_horizon(bed).as_deref(), Some(hor), "{bed}");
        }
        for (hor, bed) in [
            ("minecraft:dirt_path", "minecraft:grass_path"),
            ("minecraft:nether_portal", "minecraft:portal"),
            ("minecraft:snow", "minecraft:snow_layer"),
            ("minecraft:snow_block", "minecraft:snow"),
            ("minecraft:furnace", "minecraft:furnace"),
            ("minecraft:short_grass", "minecraft:short_grass"),
            ("minecraft:acacia_sign", "minecraft:acacia_standing_sign"),
            ("minecraft:dark_oak_sign", "minecraft:darkoak_standing_sign"),
        ] {
            assert_eq!(r.horizon_block_to_bedrock(hor).as_deref(), Some(bed), "{hor}");
        }
        assert_eq!(r.bedrock_item_to_horizon("minecraft:tallgrass").as_deref(),
            Some("minecraft:short_grass"));
        assert_eq!(r.bedrock_block_to_horizon("minecraft:tallgrass"), None);
        assert_eq!(r.bedrock_item_to_horizon("minecraft:item.reeds").as_deref(),
            Some("minecraft:sugar_cane"));
        assert_eq!(r.bedrock_item_to_horizon("minecraft:item.frame").as_deref(),
            Some("minecraft:item_frame"));
        assert_eq!(r.bedrock_item_to_horizon("minecraft:zombie_pigman_spawn_egg").as_deref(),
            Some("minecraft:zombified_piglin_spawn_egg"));
        // Aux-dependent / Bedrock-only / unknown: None, never a guess.
        assert_eq!(r.bedrock_block_to_horizon("minecraft:standing_sign").as_deref(),
            Some("minecraft:oak_sign"));
        assert_eq!(r.bedrock_block_to_horizon("minecraft:brick_block").as_deref(),
            Some("minecraft:bricks"));
        assert_eq!(r.horizon_block_to_bedrock("minecraft:bricks").as_deref(),
            Some("minecraft:brick_block"));
        assert_eq!(r.horizon_block_to_bedrock("minecraft:oak_trapdoor").as_deref(),
            Some("minecraft:trapdoor"));
        for bad in ["minecraft:bed", "minecraft:camera", "minecraft:element_1",
                    "minecraft:hard_glass", "minecraft:deny",
                    "minecraft:does_not_exist"] {
            assert_eq!(r.bedrock_block_to_horizon(bad), None, "{bad}");
        }
        for bad in ["minecraft:dye", "minecraft:skull", "minecraft:monster_egg",
                    "minecraft:item.camera", "minecraft:does_not_exist"] {
            assert_eq!(r.bedrock_item_to_horizon(bad), None, "{bad}");
        }
        assert_eq!(r.horizon_block_to_bedrock("minecraft:does_not_exist"), None);
        // Every registered block/item maps or is explicitly aux-only.
        for b in &r.block_order {
            assert!(r.bedrock_block_to_horizon(b).is_some()
                || AUX_DEPENDENT.contains(&short_id(b))
                || bedrock_only(short_id(b)), "{b}");
        }
        for (name, _, _) in &r.items {
            assert!(r.bedrock_item_to_horizon(name).is_some()
                || AUX_DEPENDENT.contains(&short_id(name))
                || bedrock_only(short_id(name)), "{name}");
        }
        assert_eq!(r.resolve_item("dirt_path").as_deref(), Some("minecraft:grass_path"));
    }

    #[test]
    fn bh_n_entity_mapping() {
        let r = registry();
        for (bed, hor) in [
            ("minecraft:zombie_pigman", "minecraft:zombified_piglin"),
            ("minecraft:evocation_illager", "minecraft:evoker"),
            ("minecraft:evocation_fang", "minecraft:evoker_fangs"),
            ("minecraft:xp_orb", "minecraft:experience_orb"),
            ("minecraft:tropicalfish", "minecraft:tropical_fish"),
            ("minecraft:villager_v2", "minecraft:villager"),
            ("minecraft:zombie", "minecraft:zombie"),
        ] {
            assert_eq!(r.bedrock_entity_to_horizon(bed).as_deref(), Some(hor), "{bed}");
            assert_eq!(r.horizon_entity_to_bedrock(hor).as_deref(), Some(bed), "{hor}");
        }
        for only in ["minecraft:agent", "minecraft:npc", "minecraft:balloon",
                     "minecraft:ice_bomb", "minecraft:tripod_camera",
                     "minecraft:elder_guardian_ghost", "minecraft:does_not_exist"] {
            assert_eq!(r.bedrock_entity_to_horizon(only), None, "{only}");
        }
        for e in &r.entities {
            assert!(r.bedrock_entity_to_horizon(&e.id).is_some()
                || BEDROCK_ONLY_ENTITIES.contains(&short_id(&e.id)), "{}", e.id);
        }
    }

    #[test]
    fn bh_n_state_index_strict() {
        let r = registry();
        let bogus = vec![("no_such_key".to_string(), StateValue::Int(0))];
        assert_eq!(r.state_index("minecraft:stone", &bogus), None);
        assert!(r.state_index("minecraft:stone", &[]).is_some());
    }
    #[test]
    fn bh_lane9_state_translation() {
        let r = registry();
        let sv = |k: &str, v: i64| (k.to_string(), StateValue::Int(v));
        // Name-carrying state both ways.
        let h = r.bedrock_block_state_to_horizon("minecraft:lit_furnace",
            &[("minecraft:cardinal_direction".into(),
               StateValue::Str("east".into()))]).unwrap();
        assert_eq!(h.to_key(), "minecraft:furnace[facing=east,lit=true]");
        let b = r.horizon_block_state_to_bedrock(
            &HorizonBlockState::parse("minecraft:furnace[facing=east,lit=true]").unwrap())
            .unwrap();
        assert_eq!(b.name, "minecraft:lit_furnace");
        assert_eq!(b.runtime_id,
            r.runtime_id("minecraft:lit_furnace",
                &[("minecraft:cardinal_direction".into(),
                   StateValue::Str("east".into()))]));
        // Double slab / slab half / stairs weirdo+upside_down.
        let h = r.bedrock_block_state_to_horizon("minecraft:oak_double_slab", &[]).unwrap();
        assert_eq!(h.to_key(), "minecraft:oak_slab[type=double]");
        assert_eq!(r.horizon_block_state_to_bedrock(&h).unwrap().name,
            "minecraft:oak_double_slab");
        let h = r.bedrock_block_state_to_horizon("minecraft:exposed_double_cut_copper_slab", &[]).unwrap();
        assert_eq!(h.to_key(), "minecraft:exposed_cut_copper_slab[type=double]");
        assert_eq!(r.horizon_block_state_to_bedrock(&h).unwrap().name,
            "minecraft:exposed_double_cut_copper_slab");
        let stairs = r.horizon_block_state_to_bedrock(&HorizonBlockState::parse(
            "minecraft:oak_stairs[facing=north,half=top,shape=straight,waterlogged=false]")
            .unwrap()).unwrap();
        let back = r.bedrock_runtime_to_horizon(stairs.runtime_id).unwrap();
        assert_eq!(back.get("facing"), Some("north"));
        assert_eq!(back.get("half"), Some("top"));
        // Repeater/comparator/daylight/cauldron/light/torch splits.
        for (java, bedrock) in [
            ("minecraft:repeater[delay=3,facing=south,locked=false,powered=true]",
             "minecraft:powered_repeater"),
            ("minecraft:comparator[facing=west,mode=subtract,powered=false]",
             "minecraft:unpowered_comparator"),
            ("minecraft:daylight_detector[inverted=true,power=0]",
             "minecraft:daylight_detector_inverted"),
            ("minecraft:lava_cauldron[level=2]", "minecraft:cauldron"),
            ("minecraft:light[level=7,waterlogged=false]", "minecraft:light_block_7"),
            ("minecraft:wall_torch[facing=east]", "minecraft:torch"),
            ("minecraft:tall_seagrass[half=upper]", "minecraft:seagrass"),
            // Java-only props on vanilla template states are
            // dropped, not strict failures (locked/extended/...).
            ("minecraft:piston[extended=true,facing=north]",
             "minecraft:piston"),
            ("minecraft:lectern[facing=south,has_book=true,powered=false]",
             "minecraft:lectern"),
        ] {
            let st = HorizonBlockState::parse(java).unwrap();
            let b = r.horizon_block_state_to_bedrock(&st)
                .unwrap_or_else(|| panic!("{java}"));
            assert_eq!(b.name, bedrock, "{java}");
            assert!(r.bedrock_runtime_to_horizon(b.runtime_id).is_some(), "{java}");
        }
        // Strictness: unknown prop / aux colour / bedrock-only.
        assert!(r.horizon_block_state_to_bedrock(&HorizonBlockState::parse(
            "minecraft:stone[bogus=1]").unwrap()).is_none());
        assert!(r.horizon_block_state_to_bedrock(&HorizonBlockState::parse(
            "minecraft:red_bed[facing=north,occupied=false,part=head]").unwrap()).is_none());
        assert!(r.bedrock_block_state_to_horizon("minecraft:bed", &[]).is_none());
        assert!(r.bedrock_block_state_to_horizon("minecraft:element_1", &[]).is_none());
        assert!(r.bedrock_block_state_to_horizon("minecraft:stone",
            &[sv("nope", 1)]).is_none());
        // Aux items + entity eggs.
        // Sourced reversed dye/banner order (AUX_ORDER_EVIDENCE):
        // red is aux 1, not horizon_items::items::BEDROCK_COLOR_AUX_NAMES 14; dye extends to 16..=19.
        assert_eq!(r.bedrock_item_aux_to_horizon("minecraft:dye", 1).as_deref(),
            Some("minecraft:red_dye"));
        assert_eq!(r.bedrock_item_aux_to_horizon("minecraft:dye", 16).as_deref(),
            Some("minecraft:black_dye"));
        assert_eq!(r.bedrock_item_aux_to_horizon("minecraft:banner", 0).as_deref(),
            Some("minecraft:black_banner"));
        assert_eq!(r.bedrock_item_aux_to_horizon("minecraft:banner", 15).as_deref(),
            Some("minecraft:white_banner"));
        assert_eq!(r.bedrock_item_aux_to_horizon("minecraft:bed", 0).as_deref(),
            Some("minecraft:white_bed"));
        assert_eq!(r.bedrock_item_aux_to_horizon("minecraft:skull", 5).as_deref(),
            Some("minecraft:dragon_head"));
        assert_eq!(r.bedrock_item_aux_to_horizon("minecraft:spawn_egg", 0), None);
        assert_eq!(r.horizon_item_to_bedrock_aux("minecraft:red_dye"),
            Some(("minecraft:dye".into(), 1)));
        assert_eq!(r.horizon_item_to_bedrock_aux("minecraft:black_dye"),
            Some(("minecraft:dye".into(), 16)));
        assert_eq!(r.horizon_item_to_bedrock_aux("minecraft:white_banner"),
            Some(("minecraft:banner".into(), 15)));
        assert_eq!(r.entity_spawn_egg("minecraft:evoker").as_deref(),
            Some("minecraft:evoker_spawn_egg"));
        assert_eq!(r.entity_spawn_egg("minecraft:zombie_pigman").as_deref(),
            Some("minecraft:zombie_pigman_spawn_egg"));
        assert_eq!(r.entity_spawn_egg("minecraft:player"), None);
        // Bedrock-only npc has a real egg (has_spawn_egg in the
        // actor identifiers, registered npc_spawn_egg item) and
        // resolves to it despite having no Horizon name; agent
        // has an egg-shaped item but has_spawn_egg is false, and
        // boat has no egg at all.
        assert_eq!(r.entity_spawn_egg("minecraft:npc").as_deref(),
            Some("minecraft:npc_spawn_egg"));
        assert_eq!(r.entity_spawn_egg("npc").as_deref(),
            Some("minecraft:npc_spawn_egg"));
        assert_eq!(r.entity_spawn_egg("minecraft:agent"), None);
        assert_eq!(r.entity_spawn_egg("minecraft:boat"), None);
        // `entity` normalises case/whitespace, so the
        // forward map must judge/render the canonical id:
        // `NPC` must not bypass the Bedrock-only list and
        // `minecraft:COW` must not render non-canonical.
        assert_eq!(r.bedrock_entity_to_horizon("NPC"), None);
        assert_eq!(r.bedrock_entity_to_horizon(" player "), None);
        assert_eq!(r.bedrock_entity_to_horizon("minecraft:COW")
            .as_deref(), Some("minecraft:cow"));
        assert_eq!(r.bedrock_entity_to_horizon("EVOCATION_ILLAGER")
            .as_deref(), Some("minecraft:evoker"));
        // Resolving the egg does not admit it to the creative
        // menu: it is Bedrock-only, so tidy still refuses it.
        assert!(!r.creative_entry_is_tidy(
            "minecraft:npc_spawn_egg", None));
    }


    #[test]
    fn bh_registry_forward_name_splits_borrowed_short() {
        // Regression for the borrowed-short / direct-`horizon`
        // rewrite in `bedrock_state_index_to_horizon`: every
        // branch that used to build a parallel short-name copy
        // (filled cauldron, tall seagrass, attached stem --
        // including its age suppression -- wall torch, wall
        // hanging sign) and every borrowed-`facing` consumer
        // (button, head, generic) still yields the same state.
        let r = registry();
        let sv = |k: &str, v: &str| {
            (k.to_string(), StateValue::Str(v.to_string()))
        };
        let iv = |k: &str, v: i64| (k.to_string(), StateValue::Int(v));
        let fwd = |name: &str, plain: &[(String, StateValue)]| {
            r.bedrock_block_state_to_horizon(name, plain).unwrap()
        };
        let h = fwd("minecraft:cauldron",
            &[sv("cauldron_liquid", "lava"), iv("fill_level", 6)]);
        assert_eq!(h.name, "minecraft:lava_cauldron");
        assert_eq!(h.get("level"), Some("3"));
        let h = fwd("minecraft:seagrass",
            &[sv("sea_grass_type", "double_top")]);
        assert_eq!(h.name, "minecraft:tall_seagrass");
        assert_eq!(h.get("half"), Some("upper"));
        let h = fwd("minecraft:melon_stem",
            &[iv("facing_direction", 5), iv("growth", 3)]);
        assert_eq!(h.name, "minecraft:attached_melon_stem");
        assert_eq!(h.get("facing"), Some("east"));
        assert_eq!(h.get("age"), None);
        let h = fwd("minecraft:oak_hanging_sign",
            &[iv("hanging", 0), iv("facing_direction", 2)]);
        assert_eq!(h.name, "minecraft:oak_wall_hanging_sign");
        assert_eq!(h.get("facing"), Some("north"));
        let h = fwd("minecraft:acacia_button",
            &[iv("facing_direction", 5)]);
        assert_eq!(h.get("face"), Some("wall"));
        assert_eq!(h.get("facing"), Some("east"));
        let h = fwd("minecraft:creeper_head",
            &[iv("facing_direction", 2)]);
        assert_eq!(h.get("rotation"), Some("8"));
        assert_eq!(h.get("facing"), None);
    }

    #[test]
    fn bh_translator_fix_conventions_and_strictness() {
        let r = registry();
        let sv = |k: &str, v: &str| {
            (k.to_string(), StateValue::Str(v.to_string()))
        };
        let iv = |k: &str, v: i64| (k.to_string(), StateValue::Int(v));
        let fwd = |name: &str, plain: &[(String, StateValue)]| {
            r.bedrock_block_state_to_horizon(name, plain).unwrap()
        };
        let rev = |key: &str| {
            r.horizon_block_state_to_bedrock(
                &HorizonBlockState::parse(key).unwrap())
        };
        // Torch lean crosses direct, both ways, all three kinds.
        assert_eq!(fwd("minecraft:torch",
            &[sv("torch_facing_direction", "east")]).to_key(),
            "minecraft:wall_torch[facing=east]");
        assert_eq!(fwd("minecraft:unlit_redstone_torch",
            &[sv("torch_facing_direction", "west")]).to_key(),
            "minecraft:redstone_wall_torch[facing=west,lit=false]");
        assert_eq!(fwd("minecraft:soul_torch",
            &[sv("torch_facing_direction", "north")]).to_key(),
            "minecraft:soul_wall_torch[facing=north]");
        let b = rev("minecraft:wall_torch[facing=east]").unwrap();
        assert_eq!(b.name, "minecraft:torch");
        assert!(b.states.contains(
            &sv("torch_facing_direction", "east")));
        // Reverse fluid name follows level: depth>0 is
        // flowing_*, depth 0 (or absent level, the depth-0
        // default) is the source name, for both the Java
        // name and the Bedrock flowing_* alias spelling.
        for (java, bedrock) in [
            ("minecraft:water", "minecraft:water"),
            ("minecraft:water[level=0]", "minecraft:water"),
            ("minecraft:water[level=1]", "minecraft:flowing_water"),
            ("minecraft:water[level=8]", "minecraft:flowing_water"),
            ("minecraft:flowing_water[level=0]", "minecraft:water"),
            ("minecraft:flowing_water[level=3]",
             "minecraft:flowing_water"),
            ("minecraft:lava", "minecraft:lava"),
            ("minecraft:lava[level=0]", "minecraft:lava"),
            ("minecraft:lava[level=2]", "minecraft:flowing_lava"),
            ("minecraft:flowing_lava[level=0]", "minecraft:lava"),
            ("minecraft:flowing_lava[level=5]",
             "minecraft:flowing_lava"),
        ] {
            assert_eq!(rev(java).unwrap().name, bedrock, "{java}");
        }
        assert!(rev("minecraft:water[level=3]").unwrap().states
            .contains(&iv("liquid_depth", 3)));
        // Standing torch (and wall torch with absent facing)
        // defaults to top, never the canonical unknown.
        for java in ["minecraft:torch", "minecraft:soul_torch",
                     "minecraft:redstone_torch",
                     "minecraft:redstone_torch[lit=false]",
                     "minecraft:wall_torch",
                     "minecraft:soul_wall_torch",
                     "minecraft:redstone_wall_torch"] {
            let b = rev(java).unwrap();
            assert!(b.states.contains(
                &sv("torch_facing_direction", "top")),
                "{java}: {:?}", b.states);
        }
        assert_eq!(rev("minecraft:redstone_torch[lit=false]")
            .unwrap().name, "minecraft:unlit_redstone_torch");
        // Diode cardinal (output) inverts to Java facing (input);
        // other cardinal blocks (chest) cross direct.
        assert_eq!(fwd("minecraft:powered_repeater",
            &[sv("minecraft:cardinal_direction", "east"),
              iv("repeater_delay", 2)]).to_key(),
            "minecraft:repeater[delay=3,facing=west,powered=true]");
        assert_eq!(fwd("minecraft:unpowered_comparator",
            &[sv("minecraft:cardinal_direction", "north"),
              iv("output_lit_bit", 0),
              iv("output_subtract_bit", 1)]).to_key(),
            "minecraft:comparator[facing=south,mode=subtract,powered=false]");
        assert_eq!(fwd("minecraft:chest",
            &[sv("minecraft:cardinal_direction", "east")]).to_key(),
            "minecraft:chest[facing=east]");
        let b = rev(
            "minecraft:repeater[delay=3,facing=west,locked=false,powered=true]")
            .unwrap();
        assert_eq!(b.name, "minecraft:powered_repeater");
        assert!(b.states.contains(
            &sv("minecraft:cardinal_direction", "east")));
        assert!(b.states.contains(&iv("repeater_delay", 2)));
        let b = rev(
            "minecraft:comparator[facing=south,mode=subtract,powered=false]")
            .unwrap();
        assert_eq!(b.name, "minecraft:unpowered_comparator");
        assert!(b.states.contains(
            &sv("minecraft:cardinal_direction", "north")));
        // Head rotation: south0 west4 north8 east12, no E/W swap.
        for (face, rotation) in [(3, "0"), (4, "4"), (2, "8"),
                                 (5, "12")] {
            let h = fwd("minecraft:creeper_head",
                &[iv("facing_direction", face)]);
            assert_eq!(h.get("rotation"), Some(rotation), "{face}");
            let b = rev(&format!(
                "minecraft:creeper_head[rotation={rotation}]"))
                .unwrap();
            assert!(b.states.contains(&iv("facing_direction", face)),
                "rotation={rotation} -> {:?}", b.states);
        }
        let b = rev("minecraft:creeper_wall_head[facing=east]")
            .unwrap();
        assert_eq!(b.name, "minecraft:creeper_head");
        assert!(b.states.contains(&iv("facing_direction", 5)));
        // Lit redstone ore carries lit forward and back.
        assert_eq!(fwd("minecraft:lit_redstone_ore", &[]).to_key(),
            "minecraft:redstone_ore[lit=true]");
        assert_eq!(fwd("minecraft:redstone_ore", &[]).to_key(),
            "minecraft:redstone_ore[lit=false]");
        assert_eq!(fwd("minecraft:lit_deepslate_redstone_ore", &[])
            .to_key(), "minecraft:deepslate_redstone_ore[lit=true]");
        assert_eq!(fwd("minecraft:deepslate_redstone_ore", &[])
            .to_key(), "minecraft:deepslate_redstone_ore[lit=false]");
        assert_eq!(rev("minecraft:redstone_ore[lit=true]")
            .unwrap().name, "minecraft:lit_redstone_ore");
        assert_eq!(rev("minecraft:redstone_ore[lit=false]")
            .unwrap().name, "minecraft:redstone_ore");
        // Dripstone merge <-> tip_merge.
        assert_eq!(fwd("minecraft:pointed_dripstone",
            &[sv("dripstone_thickness", "merge"),
              iv("hanging", 0)]).get("thickness"),
            Some("tip_merge"));
        let b = rev("minecraft:pointed_dripstone[thickness=tip_merge,vertical_direction=up]")
            .unwrap();
        assert!(b.states.contains(
            &sv("dripstone_thickness", "merge")));
        // Strictness: unrepresentable property, malformed value,
        // out-of-range value, duplicate, aux/Bedrock-only name.
        for bad in [
            "minecraft:stone[lit=true]",
            "minecraft:stone[facing=north]",
            "minecraft:chest[facing=east,power=3,type=single]",
            "minecraft:chest[facing=up,type=single]",
            "minecraft:furnace[facing=north,lit=banana]",
            "minecraft:oak_door[facing=north,half=lower,hinge=banana,open=false,powered=false]",
            "minecraft:repeater[delay=0,facing=north,locked=false,powered=false]",
            "minecraft:repeater[delay=5,facing=north,locked=false,powered=false]",
            "minecraft:turtle_egg[eggs=99,hatch=0]",
            "minecraft:stone[waterlogged=banana]",
            "minecraft:torch[facing=east]",
            "minecraft:camera",
            "minecraft:bed[facing=north,occupied=false,part=foot]",
            "minecraft:wheat[age=99]",
            "minecraft:snow[layers=99]",
        ] {
            assert!(rev(bad).is_none(), "{bad}");
        }
        // Duplicate property: rejected by `parse` itself (so it
        // cannot go through the `rev` closure above, which
        // unwraps parse), and independently by the translator
        // when a duplicated state is built programmatically.
        assert!(HorizonBlockState::parse(
            "minecraft:chest[facing=east,facing=west,type=single]")
            .is_none());
        let dup = HorizonBlockState {
            name: "minecraft:chest".into(),
            props: vec![
                ("facing".into(), "east".into()),
                ("facing".into(), "west".into()),
                ("type".into(), "single".into()),
            ],
        };
        assert!(r.horizon_block_state_to_bedrock(&dup).is_none());
        // Documented Java-only drops still translate, on the
        // blocks Java puts them on.
        for good in [
            "minecraft:oak_stairs[facing=north,half=bottom,shape=straight,waterlogged=false]",
            "minecraft:oak_leaves[distance=3,persistent=false,waterlogged=false]",
            "minecraft:campfire[facing=north,lit=true,signal_fire=false,waterlogged=false]",
            "minecraft:chest[facing=east,type=left,waterlogged=false]",
        ] {
            assert!(rev(good).is_some(), "{good}");
        }
        // Coral wall fan: `coral_direction` is its own table
        // (0=west,1=east,2=north,3=south), not generic
        // `direction` (0=south,1=west,2=north,3=east); all
        // four facings pinned both ways, live and dead.
        for (d, f) in [(0, "west"), (1, "east"), (2, "north"),
                       (3, "south")] {
            assert_eq!(fwd("minecraft:brain_coral_wall_fan",
                &[iv("coral_direction", d)]).to_key(),
                format!("minecraft:brain_coral_wall_fan[facing={f}]"));
            let b = rev(&format!(
                "minecraft:dead_tube_coral_wall_fan[facing={f}]"))
                .unwrap();
            assert_eq!(b.name, "minecraft:dead_tube_coral_wall_fan");
            assert!(b.states.contains(&iv("coral_direction", d)),
                "facing={f}");
        }
        // Floor fan plane (`coral_fan_direction`) has no Java
        // property: dropped forward, default-filled reverse.
        assert_eq!(fwd("minecraft:brain_coral_fan",
            &[iv("coral_fan_direction", 1)]).to_key(),
            "minecraft:brain_coral_fan");
        // Exact wall-fan list from `data/block_registry.txt`
        // (five live + five dead, each carrying only
        // `coral_direction` 0..=3; the floor fans carry only
        // `coral_fan_direction` 0..=1): every wall fan crosses
        // by the coral table both ways, a floor fan has no
        // Java `facing` to accept, a wall fan facing is
        // cardinal-only, and an invented wall fan is None --
        // never a suffix guess.
        for wall_fan in [
            "brain_coral_wall_fan", "bubble_coral_wall_fan",
            "dead_brain_coral_wall_fan",
            "dead_bubble_coral_wall_fan",
            "dead_fire_coral_wall_fan", "dead_horn_coral_wall_fan",
            "dead_tube_coral_wall_fan", "fire_coral_wall_fan",
            "horn_coral_wall_fan", "tube_coral_wall_fan",
        ] {
            for (d, f) in [(0, "west"), (1, "east"), (2, "north"),
                           (3, "south")] {
                assert_eq!(fwd(&format!("minecraft:{wall_fan}"),
                    &[iv("coral_direction", d)]).to_key(),
                    format!("minecraft:{wall_fan}[facing={f}]"),
                    "{wall_fan} {d}");
                let b = rev(&format!(
                    "minecraft:{wall_fan}[facing={f}]")).unwrap();
                assert_eq!(b.name, format!("minecraft:{wall_fan}"));
                assert!(b.states.contains(&iv("coral_direction", d)),
                    "{wall_fan} facing={f}");
            }
        }
        for bad in [
            "minecraft:brain_coral_fan[facing=north]",
            "minecraft:dead_tube_coral_fan[facing=east]",
            "minecraft:brain_coral_wall_fan[facing=up]",
            "minecraft:brain_coral_wall_fan[facing=down]",
            "minecraft:does_not_exist_coral_wall_fan[facing=north]",
        ] {
            assert!(rev(bad).is_none(), "{bad}");
        }
        // Pressure-plate powered maps to the Bedrock signal
        // instead of being silently dropped.
        let b = rev("minecraft:oak_pressure_plate[powered=true]")
            .unwrap();
        assert_eq!(b.name, "minecraft:wooden_pressure_plate");
        assert!(b.states.contains(&iv("redstone_signal", 15)));
    }

    #[test]
    fn bh_translator_audit_java_valid_props_and_strictness() {
        let r = registry();
        let sv = |k: &str, v: &str| {
            (k.to_string(), StateValue::Str(v.to_string()))
        };
        let iv = |k: &str, v: i64| (k.to_string(), StateValue::Int(v));
        let fwd = |name: &str, plain: &[(String, StateValue)]| {
            r.bedrock_block_state_to_horizon(name, plain).unwrap()
        };
        let rev = |key: &str| {
            r.horizon_block_state_to_bedrock(
                &HorizonBlockState::parse(key).unwrap())
        };
        // Pink petals: growth -> flower_amount, never age;
        // unreachable growth 4..=7 saturates at 4.
        for (growth, amount) in [(0, "1"), (2, "3"), (3, "4"),
                                 (7, "4")] {
            let h = fwd("minecraft:pink_petals",
                &[iv("growth", growth),
                  sv("minecraft:cardinal_direction", "east")]);
            assert_eq!(h.get("flower_amount"), Some(amount));
            assert_eq!(h.get("age"), None);
        }
        let b = rev("minecraft:pink_petals[facing=east,flower_amount=3]")
            .unwrap();
        assert!(b.states.contains(&iv("growth", 2)));
        // Hanging sign: ceiling attached+rotation, no facing;
        // wall facing only, no rotation/attached.
        let h = fwd("minecraft:oak_hanging_sign",
            &[iv("attached_bit", 1), iv("facing_direction", 5),
              iv("ground_sign_direction", 6), iv("hanging", 1)]);
        assert_eq!(h.to_key(),
            "minecraft:oak_hanging_sign[attached=true,rotation=6]");
        let h = fwd("minecraft:oak_hanging_sign",
            &[iv("attached_bit", 1), iv("facing_direction", 5),
              iv("ground_sign_direction", 6), iv("hanging", 0)]);
        assert_eq!(h.to_key(),
            "minecraft:oak_wall_hanging_sign[facing=east]");
        let b = rev("minecraft:oak_wall_hanging_sign[facing=east]")
            .unwrap();
        assert_eq!(b.name, "minecraft:oak_hanging_sign");
        assert!(b.states.contains(&iv("hanging", 0)));
        assert!(b.states.contains(&iv("facing_direction", 5)));
        // Ceiling reverse: attached+rotation, hanging=1.
        let b = rev("minecraft:oak_hanging_sign[attached=true,rotation=6]")
            .unwrap();
        assert_eq!(b.name, "minecraft:oak_hanging_sign");
        assert!(b.states.contains(&iv("hanging", 1)));
        assert!(b.states.contains(&iv("attached_bit", 1)));
        assert!(b.states.contains(&iv("ground_sign_direction", 6)));
        // Plain pressure plate power -> powered; weighted keep
        // power. Reverse is the exact split.
        assert_eq!(fwd("minecraft:stone_pressure_plate",
            &[iv("redstone_signal", 7)]).to_key(),
            "minecraft:stone_pressure_plate[powered=true]");
        assert_eq!(fwd("minecraft:wooden_pressure_plate",
            &[iv("redstone_signal", 0)]).to_key(),
            "minecraft:oak_pressure_plate[powered=false]");
        assert_eq!(fwd("minecraft:light_weighted_pressure_plate",
            &[iv("redstone_signal", 7)]).to_key(),
            "minecraft:light_weighted_pressure_plate[power=7]");
        assert_eq!(fwd("minecraft:heavy_weighted_pressure_plate",
            &[iv("redstone_signal", 0)]).to_key(),
            "minecraft:heavy_weighted_pressure_plate[power=0]");
        let b = rev("minecraft:light_weighted_pressure_plate[power=7]")
            .unwrap();
        assert!(b.states.contains(&iv("redstone_signal", 7)));
        // Plain-plate reverse: powered is the whole signal
        // (true -> 15, false -> 0; forward collapses any
        // signal > 0 to powered=true, so 1..=14 do not
        // round-trip exactly -- documented, not a guess).
        let b = rev("minecraft:stone_pressure_plate[powered=true]")
            .unwrap();
        assert!(b.states.contains(&iv("redstone_signal", 15)));
        let b = rev("minecraft:oak_pressure_plate[powered=false]")
            .unwrap();
        assert_eq!(b.name, "minecraft:wooden_pressure_plate");
        assert!(b.states.contains(&iv("redstone_signal", 0)));
        // Jigsaw facing+rotation -> orientation, both ways.
        for (face, rot, orient) in [(2, 0, "north_up"),
                                    (5, 3, "east_up"),
                                    (0, 3, "down_east"),
                                    (1, 2, "up_north"),
                                    (0, 0, "down_south")] {
            let h = fwd("minecraft:jigsaw",
                &[iv("facing_direction", face), iv("rotation", rot)]);
            assert_eq!(h.to_key(),
                format!("minecraft:jigsaw[orientation={orient}]"));
            let b = rev(&h.to_key()).unwrap();
            assert_eq!(b.name, "minecraft:jigsaw");
            assert!(b.states.contains(&iv("facing_direction", face)));
            if face <= 1 {
                assert!(b.states.contains(&iv("rotation", rot)),
                    "{orient} -> {:?}", b.states);
            } else {
                // Horizontal front: Bedrock rotation is
                // unrepresentable in `*_up`; reverse writes 0.
                assert!(b.states.contains(&iv("rotation", 0)),
                    "{orient} -> {:?}", b.states);
            }
        }
        // Tripwire: suspended_bit dropped forward.
        let h = fwd("minecraft:trip_wire",
            &[iv("attached_bit", 1), iv("disarmed_bit", 0),
              iv("powered_bit", 1), iv("suspended_bit", 1)]);
        assert_eq!(h.to_key(),
            "minecraft:tripwire[attached=true,disarmed=false,powered=true]");
        // Daylight detector power carried both ways, both forms.
        assert_eq!(fwd("minecraft:daylight_detector",
            &[iv("redstone_signal", 9)]).to_key(),
            "minecraft:daylight_detector[inverted=false,power=9]");
        assert_eq!(fwd("minecraft:daylight_detector_inverted",
            &[iv("redstone_signal", 9)]).to_key(),
            "minecraft:daylight_detector[inverted=true,power=9]");
        let b = rev("minecraft:daylight_detector[inverted=true,power=9]")
            .unwrap();
        assert_eq!(b.name, "minecraft:daylight_detector_inverted");
        assert!(b.states.contains(&iv("redstone_signal", 9)));
        let b = rev("minecraft:daylight_detector[inverted=false,power=9]")
            .unwrap();
        assert_eq!(b.name, "minecraft:daylight_detector");
        assert!(b.states.contains(&iv("redstone_signal", 9)));
        // Cave vines: plant[berries=false] is plain cave_vines,
        // never the with_berries body; all four combos.
        for (java, bedrock) in [
            ("minecraft:cave_vines[age=3,berries=false]",
             "minecraft:cave_vines"),
            ("minecraft:cave_vines[age=3,berries=true]",
             "minecraft:cave_vines_head_with_berries"),
            ("minecraft:cave_vines_plant[berries=false]",
             "minecraft:cave_vines"),
            ("minecraft:cave_vines_plant[berries=true]",
             "minecraft:cave_vines_body_with_berries"),
            ("minecraft:cave_vines_plant",
             "minecraft:cave_vines"),
        ] {
            let b = rev(java).unwrap();
            assert_eq!(b.name, bedrock, "{java}");
            if java.contains("age=3") {
                assert!(b.states.contains(&iv("growing_plant_age", 3)));
            }
        }
        assert_eq!(fwd("minecraft:cave_vines_body_with_berries",
            &[iv("growing_plant_age", 3)]).to_key(),
            "minecraft:cave_vines_plant[berries=true]");
        assert_eq!(fwd("minecraft:cave_vines",
            &[iv("growing_plant_age", 3)]).to_key(),
            "minecraft:cave_vines[age=3,berries=false]");
        // Dripstone vertical_direction needs thickness.
        let b = rev("minecraft:pointed_dripstone[thickness=tip,vertical_direction=down]")
            .unwrap();
        assert!(b.states.contains(&iv("hanging", 1)));
        // Strict None: uncarryable / Java-invalid properties,
        // never accepted-and-dropped or snapped.
        for bad in [
            "minecraft:target[power=7]",
            "minecraft:target[power=0]",
            "minecraft:sculk_sensor[phase=active,power=7]",
            "minecraft:calibrated_sculk_sensor[facing=north,phase=active,power=7]",
            "minecraft:note_block[powered=true]",
            "minecraft:note_block[powered=false]",
            "minecraft:creeper_head[rotation=1]",
            "minecraft:creeper_head[rotation=6]",
            "minecraft:creeper_head[facing=east]",
            "minecraft:creeper_wall_head[rotation=4]",
            "minecraft:pointed_dripstone[vertical_direction=down]",
            "minecraft:pointed_dripstone[vertical_direction=up]",
            "minecraft:pink_petals[age=2,facing=east]",
            "minecraft:pink_petals[facing=east,segment_amount=2]",
            "minecraft:oak_hanging_sign[attached=true,facing=east,rotation=6]",
            "minecraft:oak_wall_hanging_sign[attached=true,facing=east]",
            "minecraft:oak_wall_hanging_sign[facing=east,rotation=6]",
            "minecraft:oak_wall_hanging_sign[facing=up]",
            "minecraft:stone_pressure_plate[power=7]",
            "minecraft:light_weighted_pressure_plate[powered=true]",
            "minecraft:jigsaw[facing=north]",
            "minecraft:jigsaw[rotation=1]",
            "minecraft:tripwire[attached=true,disarmed=false,powered=true,suspended=true]",
            "minecraft:cave_vines_plant[age=3,berries=true]",
        ] {
            assert!(rev(bad).is_none(), "{bad}");
        }
        // Bare / carryable forms of the strict-None blocks work.
        for good in [
            "minecraft:target",
            "minecraft:sculk_sensor[phase=active]",
            "minecraft:calibrated_sculk_sensor[facing=north,phase=active]",
            "minecraft:note_block",
            "minecraft:creeper_head[rotation=12]",
            "minecraft:pointed_dripstone[thickness=tip]",
        ] {
            assert!(rev(good).is_some(), "{good}");
        }
    }

    #[test]
    fn bh_registry_huge_mushroom_pattern_not_face_mask() {
        // `huge_mushroom_bits` is the 0..=15 texture-pattern
        // enum, not a 6-bit face mask: the old mask writer
        // emitted 62/63 for a full cap (non-canonical, so the
        // strict translator returned None) and the wrong
        // pattern at/below 15 (mask 6 = up+north, pattern 6 =
        // up+east). `structures`/`block_tick` share this exact
        // mapping via the `pub(crate)` helpers (no local copy).
        let r = registry();
        let iv = |k: &str, v: i64| (k.to_string(), StateValue::Int(v));
        let fwd = |name: &str, plain: &[(String, StateValue)]| {
            r.bedrock_block_state_to_horizon(name, plain).unwrap()
        };
        let rev = |key: &str| {
            r.horizon_block_state_to_bedrock(
                &HorizonBlockState::parse(key).unwrap())
        };
        let pattern_of = |key: &str| {
            let b = rev(key).unwrap_or_else(|| panic!("{key}"));
            b.states.iter()
                .find(|(k, _)| k == "huge_mushroom_bits")
                .map(|(_, v)| v.clone())
                .unwrap_or_else(|| panic!("{key}: {:?}", b.states))
        };
        // Reverse: exact cap corner/edge/centre/pore patterns,
        // full cap, and cap everywhere but the bottom (the old
        // mask 62) all land on real patterns.
        for (java, want) in [
            ("minecraft:brown_mushroom_block[down=false,east=false,north=true,south=false,up=true,west=true]", 1),
            ("minecraft:red_mushroom_block[down=false,east=true,north=true,south=false,up=true,west=false]", 3),
            ("minecraft:brown_mushroom_block[down=false,east=false,north=false,south=false,up=true,west=false]", 5),
            ("minecraft:brown_mushroom_block[down=false,east=false,north=false,south=false,up=false,west=false]", 0),
            ("minecraft:red_mushroom_block[down=true,east=true,north=true,south=true,up=true,west=true]", 14),
            ("minecraft:brown_mushroom_block[down=false,east=true,north=true,south=true,up=true,west=true]", 14),
            // Cap on opposite sides is unrepresentable:
            // nearest pattern, tie keeps the lower (2 over 8).
            ("minecraft:red_mushroom_block[down=false,east=false,north=true,south=true,up=true,west=false]", 2),
            // Stem sides / all stem / stem top+bottom only
            // (unrepresentable; nearest is pores).
            ("minecraft:mushroom_stem[down=false,east=true,north=true,south=true,up=false,west=true]", 10),
            ("minecraft:mushroom_stem[down=true,east=true,north=true,south=true,up=true,west=true]", 15),
            ("minecraft:mushroom_stem[down=true,east=false,north=false,south=false,up=true,west=false]", 0),
            // Missing faces default to Java's true; a bare
            // block keeps the Bedrock default, never pores.
            ("minecraft:red_mushroom_block[down=false]", 14),
            ("minecraft:mushroom_stem[down=false]", 10),
            ("minecraft:brown_mushroom_block", 14),
            ("minecraft:red_mushroom_block", 14),
            ("minecraft:mushroom_stem", 15),
        ] {
            assert_eq!(pattern_of(java),
                       StateValue::Int(want), "{java}");
        }
        assert!(rev("minecraft:red_mushroom_block[down=banana]")
            .is_none());
        // Forward: pattern expands to its faces. Pattern 6 is
        // the discriminator (up+east, not mask up+north);
        // 11..=13 are pore placeholders.
        let h = fwd("minecraft:red_mushroom_block",
                    &[iv("huge_mushroom_bits", 6)]);
        assert_eq!(h.to_key(),
            "minecraft:red_mushroom_block[down=false,east=true,north=false,south=false,up=true,west=false]");
        let h = fwd("minecraft:brown_mushroom_block",
                    &[iv("huge_mushroom_bits", 1)]);
        assert_eq!(h.to_key(),
            "minecraft:brown_mushroom_block[down=false,east=false,north=true,south=false,up=true,west=true]");
        let h = fwd("minecraft:mushroom_stem",
                    &[iv("huge_mushroom_bits", 10)]);
        assert_eq!(h.to_key(),
            "minecraft:mushroom_stem[down=false,east=true,north=true,south=true,up=false,west=true]");
        for pattern in [0, 11, 12, 13] {
            let h = fwd("minecraft:red_mushroom_block",
                        &[iv("huge_mushroom_bits", pattern)]);
            assert_eq!(h.to_key(),
                "minecraft:red_mushroom_block[down=false,east=false,north=false,south=false,up=false,west=false]",
                "pattern {pattern}");
        }
        // Defaults fill forward too: bare cap is 14, stem 15,
        // both all faces true.
        for name in ["minecraft:brown_mushroom_block",
                     "minecraft:red_mushroom_block",
                     "minecraft:mushroom_stem"] {
            let h = fwd(name, &[]);
            for side in HUGE_MUSHROOM_FACES {
                assert_eq!(h.get(side), Some("true"), "{name} {side}");
            }
        }
        // Exact round-trip for every pattern the block kind
        // can take; every canonical pattern (0..=15 on all
        // three blocks) at least returns same-name canonical,
        // cross-kind/placeholder patterns collapsing to the
        // nearest same-kind pattern.
        for (name, patterns) in [
            ("minecraft:brown_mushroom_block",
             &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 14][..]),
            ("minecraft:red_mushroom_block",
             &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 14][..]),
            ("minecraft:mushroom_stem", &[0, 10, 15][..]),
        ] {
            for &pattern in patterns {
                let h = fwd(name, &[iv("huge_mushroom_bits", pattern)]);
                let b = r.horizon_block_state_to_bedrock(&h).unwrap();
                assert_eq!(b.name, name, "{name} pattern {pattern}");
                assert!(b.states.contains(
                    &iv("huge_mushroom_bits", pattern)),
                    "{name} pattern {pattern} -> {:?}", b.states);
            }
            for pattern in 0..=15 {
                let h = fwd(name, &[iv("huge_mushroom_bits", pattern)]);
                let b = r.horizon_block_state_to_bedrock(&h)
                    .unwrap_or_else(|| panic!(
                        "{name} pattern {pattern} -> {}", h.to_key()));
                assert_eq!(b.name, name, "{name} pattern {pattern}");
                assert!(r.by_hash.contains_key(&b.runtime_id),
                    "{name} pattern {pattern} not canonical");
            }
        }
    }

    #[test]
    fn bh_registry_huge_mushroom_tables_canonical() {
        // The `pub(crate)` tables/helpers are the single
        // canonical copy other modules dedup onto: pin their
        // shape so a consumer can rely on it.
        assert_eq!(HUGE_MUSHROOM_FACES,
            ["down", "up", "north", "south", "west", "east"]);
        let cap_ids: Vec<i64> = HUGE_MUSHROOM_CAP_PATTERNS
            .iter().map(|&(p, _)| p).collect();
        assert_eq!(cap_ids, [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 14]);
        let stem_ids: Vec<i64> = HUGE_MUSHROOM_STEM_PATTERNS
            .iter().map(|&(p, _)| p).collect();
        assert_eq!(stem_ids, [0, 10, 15]);
        // Shared pattern 0 (pores) agrees in both tables.
        assert_eq!(HUGE_MUSHROOM_CAP_PATTERNS[0],
                   HUGE_MUSHROOM_STEM_PATTERNS[0]);
        // faces() expands every table entry verbatim, and
        // pattern() inverts it for the owning block kind.
        for &(pattern, faces) in HUGE_MUSHROOM_CAP_PATTERNS {
            assert_eq!(huge_mushroom_faces(pattern), faces);
            assert_eq!(huge_mushroom_pattern(false, faces), pattern);
        }
        for &(pattern, faces) in HUGE_MUSHROOM_STEM_PATTERNS {
            assert_eq!(huge_mushroom_faces(pattern), faces);
            assert_eq!(huge_mushroom_pattern(true, faces), pattern);
        }
        // Placeholders / non-canonical values are pores.
        for pattern in [11, 12, 13, 16, 63, -1] {
            assert_eq!(huge_mushroom_faces(pattern), [false; 6],
                "pattern {pattern}");
        }
        // Every one of the 64 Java face combos encodes to a
        // pattern its block kind can take (never a mask).
        for mask in 0..64u32 {
            let faces = [0, 1, 2, 3, 4, 5]
                .map(|i| mask & (1 << i) != 0);
            assert!(cap_ids.contains(
                &huge_mushroom_pattern(false, faces)), "cap {mask}");
            assert!(stem_ids.contains(
                &huge_mushroom_pattern(true, faces)), "stem {mask}");
        }
        assert_eq!(huge_mushroom_pattern(false, [true; 6]), 14);
        assert_eq!(huge_mushroom_pattern(true, [true; 6]), 15);
        assert_eq!(huge_mushroom_pattern(false, [false; 6]), 0);
        assert_eq!(huge_mushroom_pattern(true, [false; 6]), 0);
    }

    #[test]
    fn bh_lane9_every_canonical_state_translates() {
        // Every canonical Bedrock state (15162) either translates to
        // Horizon and back to a canonical Bedrock state OF THE SAME
        // NAME, or is an explicitly aux-colour / Bedrock-only
        // block. Exact runtime round-trip is NOT asserted:
        // Bedrock-only bits (update_bit, covered_bit, deprecated,
        // ...) have no Java property. Same-name exceptions, where
        // Java genuinely has one name for two Bedrock names and
        // no property distinguishes them:
        // * bare stonecutter -> stonecutter -> stonecutter_block
        //   (Java has one name; the facing-carrying Bedrock
        //   form is canonical in reverse);
        // * water/lava with liquid_depth>0 -> flowing_* and
        //   flowing_* with liquid_depth=0 -> water/lava (Java
        //   name follows the level, Bedrock canonical states
        //   enumerate both names at every depth).
        let r = registry();
        let mut translated = 0usize;
        for name in &r.block_order {
            let def = &r.blocks[name];
            for (i, st) in def.states.iter().enumerate() {
                let plain: Vec<(String, StateValue)> = def.state_keys.iter()
                    .cloned().zip(st.iter().cloned()).collect();
                match r.bedrock_block_state_to_horizon(name, &plain) {
                    Some(h) => {
                        translated += 1;
                        let back = r.horizon_block_state_to_bedrock(&h)
                            .unwrap_or_else(|| panic!(
                                "{name}#{i} -> {}", h.to_key()));
                        let depth = plain.iter()
                            .find(|(k, _)| k == "liquid_depth")
                            .and_then(|(_, v)| match v {
                                StateValue::Int(n) => Some(*n),
                                _ => None,
                            });
                        let expected = match short_id(name) {
                            "stonecutter" =>
                                "minecraft:stonecutter_block",
                            "water" if depth != Some(0) =>
                                "minecraft:flowing_water",
                            "lava" if depth != Some(0) =>
                                "minecraft:flowing_lava",
                            "flowing_water" if depth == Some(0) =>
                                "minecraft:water",
                            "flowing_lava" if depth == Some(0) =>
                                "minecraft:lava",
                            _ => name.as_str(),
                        };
                        assert_eq!(back.name, expected,
                            "{name}#{i} -> {}", h.to_key());
                    }
                    None => assert!(AUX_DEPENDENT.contains(&short_id(name))
                        || bedrock_only(short_id(name)), "{name}#{i}"),
                }
            }
        }
        assert!(translated > 14_000, "{translated}");
    }

    #[test]
    fn bh_registry_lane_strictness_and_max_stack() {
        let r = registry();
        // Max stack: the single source. Table values, the 64
        // default, legacy sign/banner forms the table omits, and
        // no suffix-only inheritance for unregistered names.
        for (name, want) in [
            ("minecraft:stone", 64), ("stone", 64),
            ("minecraft:egg", 16), ("minecraft:ender_pearl", 16),
            ("minecraft:written_book", 16), ("written_book", 16),
            ("minecraft:diamond_sword", 1),
            ("minecraft:creeper_banner_pattern", 1),
            ("minecraft:oak_sign", 16), ("minecraft:banner", 16),
            ("minecraft:standing_sign", 16),
            ("minecraft:wall_sign", 16),
            ("minecraft:acacia_wall_sign", 16),
            ("minecraft:standing_banner", 16),
            ("minecraft:wall_banner", 16),
            ("minecraft:does_not_exist", 64),
            ("minecraft:does_not_exist_sign", 64),
            // Foreign namespace never inherits a table value or
            // the sign/banner 16 by suffix alone.
            ("foo:egg", 64), ("foo:oak_sign", 64),
            ("foo:diamond_sword", 64),
        ] {
            assert_eq!(r.max_stack_size(name), want, "{name}");
        }
        assert!(r.item_stack_sizes.values()
            .all(|v| matches!(v, 1 | 16)));
        for (name, _, _) in &r.items {
            let short = short_id(name);
            if short.ends_with("_sign") || short.ends_with("_banner") {
                assert_eq!(r.max_stack_size(name), 16, "{name}");
            }
            // Canonical value always agrees with the raw table
            // where the table speaks.
            if let Some(v) = r.item_stack_sizes.get(short) {
                assert_eq!(r.max_stack_size(name), *v, "{name}");
            }
        }
        // state_index / runtime_id_strict: duplicates and
        // non-canonical overrides are malformed, not forgiven;
        // runtime_id stays the documented lenient form.
        let dup = vec![
            ("torch_facing_direction".to_string(),
             StateValue::Str("east".into())),
            ("torch_facing_direction".to_string(),
             StateValue::Str("west".into())),
        ];
        assert_eq!(r.state_index("minecraft:torch", &dup), None);
        assert_eq!(r.runtime_id_strict("minecraft:torch", &dup), None);
        assert_eq!(r.runtime_id_strict("minecraft:stone", &[]),
            Some(-2144268767));
        assert_eq!(r.runtime_id_strict("minecraft:does_not_exist", &[]),
            None);
        let bogus = vec![("torch_facing_direction".to_string(),
                          StateValue::Str("sideways".into()))];
        assert_eq!(r.runtime_id_strict("minecraft:torch", &bogus), None);
        assert_eq!(r.runtime_id("minecraft:torch", &bogus),
            r.runtime_id("minecraft:torch", &[]));
        // HorizonBlockState::parse strictness.
        for bad in ["", "minecraft:stone[]",
                    "minecraft:chest[facing=east,facing=west]",
                    "Minecraft:Stone", "minecraft:stone[facing=East]",
                    "minecraft:stone[facing=]", "minecraft:stone[=east]",
                    ":stone", "minecraft:", "minecraft:sto ne",
                    "minecraft:stone[facing=east,]",
                    "minecraft:stone[facing=east]]",
                    "minecraft:stone[[facing=east]"] {
            assert!(HorizonBlockState::parse(bad).is_none(), "{bad}");
        }
        assert_eq!(
            HorizonBlockState::parse("oak_stairs[facing=north,half=top]")
                .unwrap().to_key(),
            "minecraft:oak_stairs[facing=north,half=top]");
        // Property order in the text is not meaning: parse
        // canonicalises to the sorted form the translator
        // emits, so both spellings are the same state.
        assert_eq!(
            HorizonBlockState::parse("oak_stairs[half=top,facing=north]")
                .unwrap(),
            HorizonBlockState::parse("oak_stairs[facing=north,half=top]")
                .unwrap());
        assert_eq!(
            HorizonBlockState::parse("oak_stairs[half=top,facing=north]")
                .unwrap().to_key(),
            "minecraft:oak_stairs[facing=north,half=top]");
        // `to_key` edges the multi-property case above
        // cannot pin: bare name stays bracket-free, and
        // a single property gets no separator comma.
        assert_eq!(
            HorizonBlockState::parse("minecraft:stone")
                .unwrap().to_key(),
            "minecraft:stone");
        assert_eq!(
            HorizonBlockState::parse("minecraft:furnace[lit=true]")
                .unwrap().to_key(),
            "minecraft:furnace[lit=true]");
        // Java smooth stone stairs are Bedrock normal_stone_stairs;
        // Bedrock stone_stairs is the cobblestone stairs.
        assert_eq!(r.horizon_block_to_bedrock("minecraft:stone_stairs")
            .as_deref(), Some("minecraft:normal_stone_stairs"));
        assert_eq!(r.horizon_block_to_bedrock(
            "minecraft:cobblestone_stairs").as_deref(),
            Some("minecraft:stone_stairs"));
        assert_eq!(r.bedrock_block_to_horizon(
            "minecraft:normal_stone_stairs").as_deref(),
            Some("minecraft:stone_stairs"));
        assert_eq!(r.bedrock_block_to_horizon("minecraft:stone_stairs")
            .as_deref(), Some("minecraft:cobblestone_stairs"));
        // Same identity collisions in the ITEM map, exact
        // list only: Bedrock `snow`/`stone_stairs` items
        // are the snow block / cobblestone stairs, so
        // identity-first turned Java `snow` (layer) and
        // smooth `stone_stairs` items into the wrong
        // Bedrock item and broke the forward round-trip.
        // Alias spellings still cross identity-style, and
        // bare `stonecutter` stays the item form.
        for (hor, bed) in [
            ("minecraft:snow", "minecraft:snow_layer"),
            ("minecraft:snow_block", "minecraft:snow"),
            ("minecraft:snow_layer", "minecraft:snow_layer"),
            ("minecraft:stone_stairs", "minecraft:normal_stone_stairs"),
            ("minecraft:cobblestone_stairs", "minecraft:stone_stairs"),
            ("minecraft:normal_stone_stairs",
             "minecraft:normal_stone_stairs"),
            ("minecraft:stonecutter", "minecraft:stonecutter"),
        ] {
            assert_eq!(r.horizon_item_to_bedrock(hor).as_deref(),
                Some(bed), "{hor}");
            assert_eq!(r.horizon_item_to_bedrock_aux(hor),
                Some((bed.to_string(), 0)), "{hor}");
        }
        for (bed, hor) in [
            ("minecraft:snow", "minecraft:snow_block"),
            ("minecraft:snow_layer", "minecraft:snow"),
            ("minecraft:stone_stairs", "minecraft:cobblestone_stairs"),
            ("minecraft:normal_stone_stairs", "minecraft:stone_stairs"),
        ] {
            assert_eq!(r.bedrock_item_to_horizon(bed).as_deref(),
                Some(hor), "{bed}");
            // Round-trip lands back on the same Bedrock item.
            assert_eq!(r.horizon_item_to_bedrock(hor).as_deref(),
                Some(bed), "{hor}");
        }
        // Item `beetroot` is the food (Java `beetroot`),
        // not the crop block (Java `beetroots`): the
        // block map keeps the crop meaning.
        assert_eq!(r.bedrock_item_to_horizon("minecraft:beetroot")
            .as_deref(), Some("minecraft:beetroot"));
        assert_eq!(r.bedrock_block_to_horizon("minecraft:beetroot")
            .as_deref(), Some("minecraft:beetroots"));
        assert_eq!(r.horizon_item_to_bedrock("minecraft:beetroot")
            .as_deref(), Some("minecraft:beetroot"));
        // Reverse maps refuse Bedrock-only ids instead of
        // identity-inventing a Horizon id for them; the lossy
        // wood-boat -> generic actor mapping still works, but
        // the generic actor itself is not a Horizon entity.
        for only in ["minecraft:allow", "minecraft:element_1",
                     "minecraft:hard_glass", "minecraft:camera"] {
            assert_eq!(r.horizon_block_to_bedrock(only), None, "{only}");
            assert_eq!(r.horizon_item_to_bedrock(only), None, "{only}");
        }
        assert_eq!(r.horizon_entity_to_bedrock("minecraft:npc"), None);
        assert_eq!(r.horizon_entity_to_bedrock("minecraft:boat"), None);
        assert_eq!(r.horizon_entity_to_bedrock("minecraft:oak_boat")
            .as_deref(), Some("minecraft:boat"));
        // Boat/raft mapping is the exact Java id list, not a
        // suffix guess: invented, bare-raft and
        // foreign-namespace spellings are None, while the
        // bamboo rafts and pale-oak chest boat still cross.
        for fake in ["minecraft:does_not_exist_boat",
                     "minecraft:does_not_exist_chest_boat",
                     "minecraft:chest_raft",
                     "minecraft:oak_raft",
                     "minecraft:oak_chest_raft",
                     "foo:oak_boat"] {
            assert_eq!(r.horizon_entity_to_bedrock(fake), None, "{fake}");
        }
        assert_eq!(r.horizon_entity_to_bedrock("minecraft:bamboo_raft")
            .as_deref(), Some("minecraft:boat"));
        assert_eq!(r.horizon_entity_to_bedrock(
            "minecraft:bamboo_chest_raft").as_deref(),
            Some("minecraft:chest_boat"));
        assert_eq!(r.horizon_entity_to_bedrock(
            "minecraft:pale_oak_chest_boat").as_deref(),
            Some("minecraft:chest_boat"));
        // An empty item name is not the unused wood aux gap.
        assert_eq!(r.horizon_item_to_bedrock_aux(""), None);
        assert_eq!(r.horizon_item_to_bedrock_aux("minecraft:"), None);
        // Present properties must not contradict name-carried
        // state; consistent alias spellings still translate.
        let rev = |key: &str| r.horizon_block_state_to_bedrock(
            &HorizonBlockState::parse(key).unwrap());
        for bad in [
            "minecraft:powered_repeater[facing=north,powered=false]",
            "minecraft:unpowered_repeater[facing=north,powered=true]",
            "minecraft:powered_comparator[facing=north,powered=false]",
            "minecraft:unpowered_comparator[facing=north,powered=true]",
            "minecraft:oak_double_slab[type=top]",
            "minecraft:oak_double_slab[type=bottom]",
            "minecraft:exposed_double_cut_copper_slab[type=bottom]",
            "minecraft:double_cut_copper_slab[type=top]",
            // Invented/legacy double forms stay None: the
            // alias arm is existence-checked against `data/`,
            // never a suffix guess.
            "minecraft:does_not_exist_double_slab[type=double]",
            "minecraft:does_not_exist_double_cut_copper_slab[type=double]",
            "minecraft:wooden_slab[type=double]",
            "minecraft:lit_furnace[facing=north,lit=false]",
            // `locked` is the repeater's alone: neither
            // comparator spelling carries it, and a
            // malformed value on a repeater alias is
            // still strict, never coerced to the drop.
            "minecraft:comparator[facing=north,locked=false,powered=false]",
            "minecraft:powered_comparator[facing=north,locked=true,powered=true]",
            "minecraft:unpowered_comparator[facing=north,locked=false,powered=false]",
            "minecraft:powered_repeater[facing=north,locked=banana,powered=true]",
            // Hybrid diode spellings are neither Java
            // ids nor registered aliases.
            "minecraft:powered_daylight_detector[powered=true]",
            "minecraft:unpowered_redstone_torch[powered=false]",
        ] {
            assert!(rev(bad).is_none(), "{bad}");
        }
        for (good, bedrock) in [
            ("minecraft:powered_repeater[facing=north,powered=true]",
             "minecraft:powered_repeater"),
            // The repeater-only `locked` drop crosses
            // on the exact alias spellings exactly as
            // on the Java id (it used to be refused:
            // representability keyed off
            // `short == "repeater"` alone).
            ("minecraft:powered_repeater[delay=2,facing=north,locked=true,powered=true]",
             "minecraft:powered_repeater"),
            ("minecraft:unpowered_repeater[delay=1,facing=south,locked=false,powered=false]",
             "minecraft:unpowered_repeater"),
            ("minecraft:unpowered_comparator[facing=west,mode=compare,powered=false]",
             "minecraft:unpowered_comparator"),
            ("minecraft:oak_double_slab[type=double]",
             "minecraft:oak_double_slab"),
            // Registered double-slab alias spellings with the
            // consistent `type=double` resolve to themselves
            // (plain, mid-name copper and bare copper forms);
            // the suffix arm used to build a nonexistent
            // `*_double_double_slab` and refuse them.
            ("minecraft:normal_stone_double_slab[type=double]",
             "minecraft:normal_stone_double_slab"),
            ("minecraft:exposed_double_cut_copper_slab[type=double]",
             "minecraft:exposed_double_cut_copper_slab"),
            ("minecraft:double_cut_copper_slab[type=double]",
             "minecraft:double_cut_copper_slab"),
            ("minecraft:cut_copper_slab[type=double]",
             "minecraft:double_cut_copper_slab"),
            ("minecraft:exposed_cut_copper_slab[type=double]",
             "minecraft:exposed_double_cut_copper_slab"),
            ("minecraft:lit_furnace[facing=east]",
             "minecraft:lit_furnace"),
            ("minecraft:repeater[facing=north,powered=true]",
             "minecraft:powered_repeater"),
            ("minecraft:oak_slab[type=double]",
             "minecraft:oak_double_slab"),
        ] {
            assert_eq!(rev(good).unwrap().name, bedrock, "{good}");
        }
        // Potted mapping is the exact Java plant list, not a
        // prefix guess: real potted forms (incl. the
        // bush/dead-bush spellings) land on flower_pot,
        // invented ones are None.
        for good in ["minecraft:potted_oak_sapling",
                     "minecraft:potted_azalea_bush",
                     "minecraft:potted_flowering_azalea_bush",
                     "minecraft:potted_dead_bush",
                     "minecraft:potted_open_eyeblossom"] {
            assert_eq!(rev(good).unwrap().name,
                "minecraft:flower_pot", "{good}");
        }
        for bad in ["minecraft:potted_stone",
                    "minecraft:potted_does_not_exist",
                    "minecraft:potted_"] {
            assert!(rev(bad).is_none(), "{bad}");
        }
        // Standing-sign mapping is the exact Java `*_sign`
        // list, not a suffix guess: all twelve Java signs
        // land on their Bedrock standing form (oak/dark-oak
        // via the owner list), while the hybrid
        // `darkoak_sign` (neither Java nor a registered
        // Bedrock alias), invented, bare and
        // foreign-namespace spellings are None, name and
        // state forms alike.
        for (java, bedrock) in [
            ("oak_sign", "standing_sign"),
            ("spruce_sign", "spruce_standing_sign"),
            ("birch_sign", "birch_standing_sign"),
            ("jungle_sign", "jungle_standing_sign"),
            ("acacia_sign", "acacia_standing_sign"),
            ("dark_oak_sign", "darkoak_standing_sign"),
            ("mangrove_sign", "mangrove_standing_sign"),
            ("cherry_sign", "cherry_standing_sign"),
            ("pale_oak_sign", "pale_oak_standing_sign"),
            ("bamboo_sign", "bamboo_standing_sign"),
            ("crimson_sign", "crimson_standing_sign"),
            ("warped_sign", "warped_standing_sign"),
        ] {
            assert_eq!(r.horizon_block_to_bedrock(
                &format!("minecraft:{java}")).as_deref(),
                Some(format!("minecraft:{bedrock}").as_str()),
                "{java}");
        }
        for fake in ["minecraft:darkoak_sign",
                     "minecraft:does_not_exist_sign",
                     "minecraft:_sign", "minecraft:hanging_sign",
                     "foo:oak_sign"] {
            assert_eq!(r.horizon_block_to_bedrock(fake), None,
                "{fake}");
        }
        assert!(rev("minecraft:darkoak_sign[rotation=0]")
            .is_none());
        assert_eq!(rev("minecraft:spruce_sign[rotation=0]")
            .unwrap().name, "minecraft:spruce_standing_sign");
        // Wall-sign mapping is the exact Java `*_wall_sign`
        // list the same way: all twelve Java wall signs land
        // on their Bedrock form (oak generic `wall_sign` and
        // `darkoak_wall_sign` via the owner list, the other
        // ten identity), while invented, bare-suffix and
        // foreign-namespace spellings are None, name, item
        // and state forms alike. The registered Bedrock
        // spellings themselves (`wall_sign`,
        // `darkoak_wall_sign`) still cross identity-style,
        // per the module alias convention -- unlike
        // `darkoak_sign`, they are real Bedrock ids.
        for (java, bedrock) in [
            ("oak_wall_sign", "wall_sign"),
            ("spruce_wall_sign", "spruce_wall_sign"),
            ("birch_wall_sign", "birch_wall_sign"),
            ("jungle_wall_sign", "jungle_wall_sign"),
            ("acacia_wall_sign", "acacia_wall_sign"),
            ("dark_oak_wall_sign", "darkoak_wall_sign"),
            ("mangrove_wall_sign", "mangrove_wall_sign"),
            ("cherry_wall_sign", "cherry_wall_sign"),
            ("pale_oak_wall_sign", "pale_oak_wall_sign"),
            ("bamboo_wall_sign", "bamboo_wall_sign"),
            ("crimson_wall_sign", "crimson_wall_sign"),
            ("warped_wall_sign", "warped_wall_sign"),
        ] {
            assert_eq!(r.horizon_block_to_bedrock(
                &format!("minecraft:{java}")).as_deref(),
                Some(format!("minecraft:{bedrock}").as_str()),
                "{java}");
            assert_eq!(r.horizon_item_to_bedrock(
                &format!("minecraft:{java}")).as_deref(),
                Some(format!("minecraft:{bedrock}").as_str()),
                "{java} item");
        }
        for fake in ["minecraft:does_not_exist_wall_sign",
                     "minecraft:_wall_sign",
                     "minecraft:wall_hanging_sign",
                     "foo:oak_wall_sign"] {
            assert_eq!(r.horizon_block_to_bedrock(fake), None,
                "{fake}");
            assert_eq!(r.horizon_item_to_bedrock(fake), None,
                "{fake} item");
        }
        for alias in ["wall_sign", "darkoak_wall_sign"] {
            assert_eq!(r.horizon_block_to_bedrock(
                &format!("minecraft:{alias}")).as_deref(),
                Some(format!("minecraft:{alias}").as_str()),
                "{alias}");
        }
        assert!(rev("minecraft:does_not_exist_wall_sign[facing=east]")
            .is_none());
        assert_eq!(rev("minecraft:oak_wall_sign[facing=east]")
            .unwrap().name, "minecraft:wall_sign");
        assert_eq!(rev("minecraft:dark_oak_wall_sign[facing=north]")
            .unwrap().name, "minecraft:darkoak_wall_sign");
        // Wall variants Bedrock folds into one block are the
        // exact Java lists the same way: all twelve
        // `*_wall_hanging_sign` woods and seven
        // `*_wall_head`/`*_wall_skull` heads land on their
        // Bedrock block, name and state forms alike, while
        // hybrids (`darkoak_wall_hanging_sign`,
        // `creeper_wall_skull`, `skeleton_wall_head`),
        // invented, bare-suffix and foreign-namespace
        // spellings are None. There is no wall-variant item
        // form, so the item map refuses them too.
        for (java, bedrock) in [
            ("oak_wall_hanging_sign", "oak_hanging_sign"),
            ("spruce_wall_hanging_sign", "spruce_hanging_sign"),
            ("birch_wall_hanging_sign", "birch_hanging_sign"),
            ("jungle_wall_hanging_sign", "jungle_hanging_sign"),
            ("acacia_wall_hanging_sign", "acacia_hanging_sign"),
            ("dark_oak_wall_hanging_sign", "dark_oak_hanging_sign"),
            ("mangrove_wall_hanging_sign", "mangrove_hanging_sign"),
            ("cherry_wall_hanging_sign", "cherry_hanging_sign"),
            ("pale_oak_wall_hanging_sign", "pale_oak_hanging_sign"),
            ("bamboo_wall_hanging_sign", "bamboo_hanging_sign"),
            ("crimson_wall_hanging_sign", "crimson_hanging_sign"),
            ("warped_wall_hanging_sign", "warped_hanging_sign"),
            ("creeper_wall_head", "creeper_head"),
            ("dragon_wall_head", "dragon_head"),
            ("piglin_wall_head", "piglin_head"),
            ("player_wall_head", "player_head"),
            ("zombie_wall_head", "zombie_head"),
            ("skeleton_wall_skull", "skeleton_skull"),
            ("wither_skeleton_wall_skull", "wither_skeleton_skull"),
        ] {
            assert_eq!(r.horizon_block_to_bedrock(
                &format!("minecraft:{java}")).as_deref(),
                Some(format!("minecraft:{bedrock}").as_str()),
                "{java}");
            assert_eq!(r.horizon_item_to_bedrock(
                &format!("minecraft:{java}")), None,
                "{java} item");
            // No wall-variant item form on any item path, and
            // the wall spelling is not a Bedrock id forward:
            // aux, resolve, forward name maps and the sign
            // max-stack suffix all refuse / do not inherit.
            assert_eq!(r.horizon_item_to_bedrock_aux(
                &format!("minecraft:{java}")), None,
                "{java} aux");
            assert_eq!(r.resolve_item(java), None, "{java} resolve");
            assert_eq!(r.bedrock_block_to_horizon(
                &format!("minecraft:{java}")), None,
                "{java} fwd block");
            assert_eq!(r.bedrock_item_to_horizon(
                &format!("minecraft:{java}")), None,
                "{java} fwd item");
            assert_eq!(r.max_stack_size(
                &format!("minecraft:{java}")), 64,
                "{java} stack");
            // Bare wall variant: missing `facing` default-fills
            // north (2), never the Bedrock default 0 (down),
            // which contradicts the wall name; wall hanging
            // signs also carry hanging=0.
            let b = rev(&format!("minecraft:{java}")).unwrap();
            assert_eq!(b.name, format!("minecraft:{bedrock}"),
                "{java} bare");
            assert!(b.states.contains(
                &("facing_direction".to_string(),
                  StateValue::Int(2))), "{java} bare: {:?}", b.states);
            if java.ends_with("_wall_hanging_sign") {
                assert!(b.states.contains(
                    &("hanging".to_string(), StateValue::Int(0))),
                    "{java} bare hanging: {:?}", b.states);
            }
        }
        for fake in ["minecraft:darkoak_wall_hanging_sign",
                     "minecraft:does_not_exist_wall_hanging_sign",
                     "minecraft:_wall_hanging_sign",
                     "minecraft:wall_hanging_sign",
                     "foo:oak_wall_hanging_sign",
                     "minecraft:creeper_wall_skull",
                     "minecraft:skeleton_wall_head",
                     "minecraft:does_not_exist_wall_head",
                     "minecraft:_wall_head",
                     "foo:creeper_wall_head"] {
            assert_eq!(r.horizon_block_to_bedrock(fake), None,
                "{fake}");
            assert_eq!(r.horizon_item_to_bedrock(fake), None,
                "{fake} item");
            assert_eq!(r.horizon_item_to_bedrock_aux(fake), None,
                "{fake} aux");
        }
        assert!(rev("minecraft:darkoak_wall_hanging_sign[facing=east]")
            .is_none());
        assert!(rev("minecraft:creeper_wall_skull[facing=east]")
            .is_none());
        assert_eq!(rev("minecraft:oak_wall_hanging_sign[facing=east]")
            .unwrap().name, "minecraft:oak_hanging_sign");
        assert_eq!(rev("minecraft:creeper_wall_head[facing=east]")
            .unwrap().name, "minecraft:creeper_head");
        assert_eq!(rev("minecraft:skeleton_wall_skull[facing=east]")
            .unwrap().name, "minecraft:skeleton_skull");
        // Wall-variant state strictness: vertical facing,
        // rotation/attached/powered the wall form cannot
        // carry are None, never dropped or snapped.
        for bad in [
            "minecraft:creeper_wall_head[facing=up]",
            "minecraft:creeper_wall_head[facing=down]",
            "minecraft:skeleton_wall_skull[rotation=0]",
            "minecraft:wither_skeleton_wall_skull[facing=down]",
            "minecraft:oak_wall_hanging_sign[powered=true]",
            "minecraft:creeper_wall_head[powered=true]",
            "minecraft:dark_oak_wall_hanging_sign[attached=false]",
        ] {
            assert!(rev(bad).is_none(), "{bad}");
        }
        // Forward: every hanging-sign wood at hanging=0 is
        // its wall name with cardinal facing, and the
        // unreachable up/down facing_direction combos still
        // emit a Java-valid wall state (facing=north), never
        // the wall name with no facing. Every head at the
        // unreachable up/down values is the floor name at
        // Java's default rotation=0, never east (12).
        let fwd_iv = |name: &str, plain: &[(&str, i64)]| {
            let plain: Vec<(String, StateValue)> = plain.iter()
                .map(|(k, v)| (k.to_string(), StateValue::Int(*v)))
                .collect();
            r.bedrock_block_state_to_horizon(name, &plain).unwrap()
        };
        for wood in ["oak", "spruce", "birch", "jungle", "acacia",
                     "dark_oak", "mangrove", "cherry", "pale_oak",
                     "bamboo", "crimson", "warped"] {
            let bedrock = format!("minecraft:{wood}_hanging_sign");
            for (face, want) in [(0, "north"), (1, "north"),
                                 (2, "north"), (5, "east")] {
                let h = fwd_iv(&bedrock, &[("attached_bit", 0),
                    ("facing_direction", face),
                    ("ground_sign_direction", 0), ("hanging", 0)]);
                assert_eq!(h.to_key(), format!(
                    "minecraft:{wood}_wall_hanging_sign[facing={want}]"),
                    "{wood} face={face}");
            }
        }
        for head in ["creeper_head", "dragon_head", "piglin_head",
                     "player_head", "zombie_head", "skeleton_skull",
                     "wither_skeleton_skull"] {
            for (face, rotation) in [(0, "0"), (1, "0"), (2, "8"),
                                     (3, "0"), (4, "4"), (5, "12")] {
                let h = fwd_iv(&format!("minecraft:{head}"),
                    &[("facing_direction", face)]);
                assert_eq!(h.to_key(), format!(
                    "minecraft:{head}[rotation={rotation}]"),
                    "{head} face={face}");
            }
        }
        // Aux-generic names are not Horizon ids in reverse
        // either: every `AUX_DEPENDENT` entry (44 items, 3 of
        // them also blocks) is None name-only both ways and
        // through the aux API (the generic name carries no
        // variant to resolve), while the specific variants
        // still cross and `resolve_item` still accepts the
        // generic spelling as a Bedrock item directly.
        for generic in AUX_DEPENDENT {
            let full = format!("minecraft:{generic}");
            assert_eq!(r.horizon_block_to_bedrock(&full), None,
                "{full} block");
            assert_eq!(r.horizon_item_to_bedrock(&full), None,
                "{full} item");
            assert_eq!(r.horizon_item_to_bedrock_aux(&full), None,
                "{full} aux");
        }
        for generic in ["minecraft:bed", "minecraft:standing_banner",
                        "minecraft:wall_banner"] {
            assert!(rev(generic).is_none(), "{generic} state");
        }
        assert_eq!(r.horizon_block_to_bedrock("minecraft:white_wool")
            .as_deref(), Some("minecraft:white_wool"));
        assert_eq!(r.horizon_item_to_bedrock("minecraft:oak_planks")
            .as_deref(), Some("minecraft:oak_planks"));
        assert_eq!(r.horizon_item_to_bedrock("minecraft:red_dye")
            .as_deref(), Some("minecraft:red_dye"));
        assert_eq!(r.resolve_item("wool").as_deref(),
            Some("minecraft:wool"));
        // Identity is not a mapping: Bedrock spellings Java
        // spells differently rename exactly (name, item and
        // state forms), never identity-inventing the Bedrock
        // spelling as a Java id. The registered Bedrock
        // spelling itself still crosses reverse identity-style,
        // per the module alias convention.
        for (bedrock, java) in [
            ("slime", "slime_block"),
            ("quartz_ore", "nether_quartz_ore"),
            ("red_nether_brick", "red_nether_bricks"),
            ("prismarine_bricks_stairs", "prismarine_brick_stairs"),
            ("end_brick_stairs", "end_stone_brick_stairs"),
            ("dirt_with_roots", "rooted_dirt"),
            ("stonecutter_block", "stonecutter"),
        ] {
            assert_eq!(r.bedrock_block_to_horizon(
                &format!("minecraft:{bedrock}")).as_deref(),
                Some(format!("minecraft:{java}").as_str()),
                "{bedrock} block");
            assert_eq!(r.bedrock_item_to_horizon(
                &format!("minecraft:{bedrock}")).as_deref(),
                Some(format!("minecraft:{java}").as_str()),
                "{bedrock} item");
            assert_eq!(r.horizon_block_to_bedrock(
                &format!("minecraft:{java}")).as_deref(),
                Some(format!("minecraft:{bedrock}").as_str()),
                "{java} block");
        }
        // Stonecutter state carries facing on the Bedrock
        // `stonecutter_block` form both ways.
        assert_eq!(rev("minecraft:stonecutter[facing=east]")
            .unwrap().name, "minecraft:stonecutter_block");
        assert_eq!(r.bedrock_block_state_to_horizon(
            "minecraft:stonecutter_block",
            &[("minecraft:cardinal_direction".to_string(),
               StateValue::Str("east".into()))])
            .unwrap().to_key(),
            "minecraft:stonecutter[facing=east]");
        // Deprecated/placeholder/education leftovers and
        // moving_block are exact Bedrock-only entries: None
        // name, item, aux and state forms alike, never an
        // identity-invented Java id.
        for only in ["deprecated_anvil", "deprecated_purpur_block_1",
                     "deprecated_purpur_block_2", "chalkboard",
                     "lab_table", "netherreactor", "unknown",
                     "client_request_placeholder_block",
                     "moving_block"] {
            let full = format!("minecraft:{only}");
            assert_eq!(r.bedrock_block_to_horizon(&full), None,
                "{full} block");
            assert_eq!(r.bedrock_item_to_horizon(&full), None,
                "{full} item");
            assert_eq!(r.horizon_block_to_bedrock(&full), None,
                "{full} reverse block");
            assert_eq!(r.horizon_item_to_bedrock(&full), None,
                "{full} reverse item");
            assert_eq!(r.horizon_item_to_bedrock_aux(&full), None,
                "{full} aux");
            assert_eq!(r.bedrock_item_aux_to_horizon(&full, 0), None,
                "{full} aux forward");
            assert!(rev(&full).is_none(), "{full} state");
            assert!(r.bedrock_block_state_to_horizon(&full, &[])
                .is_none(), "{full} state forward");
        }
    }

    #[test]
    fn bh_registry_completeness_and_creative_tidy() {
        let r = registry();
        // Exact buckets (1.21.50 data): mapped + aux + bedrock-only
        // is the whole registry, no unaccounted id.
        assert_eq!(r.completeness(), RegistryCompleteness {
            blocks: 1253, blocks_mapped: 1069, blocks_aux: 3,
            blocks_bedrock_only: 181,
            items: 1789, items_mapped: 1549, items_aux: 44,
            items_bedrock_only: 196,
            entities: 129, entities_mapped: 119,
            entities_bedrock_only: 10,
        }, "completeness buckets");
        // Every mapped id really crosses; every unmapped id is in
        // a documented bucket (never an accidental None).
        for name in &r.block_order {
            let short = short_id(name);
            assert_eq!(r.bedrock_block_to_horizon(name).is_some(),
                !AUX_DEPENDENT.contains(&short) && !bedrock_only(short),
                "{name}");
        }
        for (name, _, _) in &r.items {
            let short = short_id(name);
            assert_eq!(r.bedrock_item_to_horizon(name).is_some(),
                !AUX_DEPENDENT.contains(&short) && !bedrock_only(short),
                "{name}");
        }
        for e in &r.entities {
            assert_eq!(r.bedrock_entity_to_horizon(&e.id).is_some(),
                !BEDROCK_ONLY_ENTITIES.contains(&short_id(&e.id)),
                "{}", e.id);
        }
        // No dead rename/bucket table entries: every source id is
        // a real Bedrock id in its registry.
        // Owner-renamed registered blocks, derived by
        // probing the single owner over `block_order` (no
        // local table row can be dead); the count is pinned
        // so owner drift is a deliberate test change.
        let renamed_blocks: Vec<&str> = r.block_order.iter()
            .map(|name| short_id(name))
            .filter(|short| renamed_block_java(short).is_some())
            .collect();
        assert_eq!(renamed_blocks.len(), 152,
            "owner-renamed registered blocks");
        for from in renamed_blocks {
            assert!(r.blocks.contains_key(&format!("minecraft:{from}")), "{from}");
        }
        for (from, _) in ITEM_RENAMES {
            assert!(r.item_by_name.contains_key(&format!("minecraft:{from}")), "{from}");
        }
        for (from, _) in ENTITY_RENAMES {
            assert!(r.entity(from).is_some(), "{from}");
        }
        for short in AUX_DEPENDENT.iter().chain(BEDROCK_ONLY) {
            assert!(r.item_by_name.contains_key(&format!("minecraft:{short}"))
                || r.blocks.contains_key(&format!("minecraft:{short}")), "{short}");
        }
        // Java-only air/kelp splits land on the single Bedrock id,
        // name and state forms alike.
        for java in ["minecraft:cave_air", "minecraft:void_air"] {
            assert_eq!(r.horizon_block_to_bedrock(java).as_deref(),
                Some("minecraft:air"), "{java}");
            assert_eq!(r.horizon_block_state_to_bedrock(
                &HorizonBlockState::parse(java).unwrap()).unwrap().name,
                "minecraft:air", "{java}");
        }
        assert_eq!(r.horizon_block_to_bedrock("minecraft:kelp_plant")
            .as_deref(), Some("minecraft:kelp"));
        assert_eq!(r.horizon_block_state_to_bedrock(
            &HorizonBlockState::parse("minecraft:kelp_plant")
                .unwrap()).unwrap().name, "minecraft:kelp");
        // Aux colour families round-trip through the aux APIs.
        // bed keeps horizon_items::items::BEDROCK_COLOR_AUX_NAMES (unproven, unchanged); banner/dye
        // use the sourced reversed order (aux 15-i), and dye
        // colours with a 16..=19 form resolve forward from both
        // aux values but reverse to 16..=19 (AUX_ORDER_EVIDENCE).
        assert_eq!(horizon_items::items::BEDROCK_BANNER_COLOR_AUX_NAMES.len(), horizon_items::items::BEDROCK_COLOR_AUX_NAMES.len());
        for (i, color) in horizon_items::items::BEDROCK_COLOR_AUX_NAMES.iter().enumerate() {
            assert_eq!(horizon_items::items::BEDROCK_BANNER_COLOR_AUX_NAMES[15 - i], *color);
            let rev = (15 - i) as i32;
            // bed: horizon_items::items::BEDROCK_COLOR_AUX_NAMES, unproven and unchanged.
            assert_eq!(r.bedrock_item_aux_to_horizon(
                "minecraft:bed", i as i32).as_deref(),
                Some(format!("minecraft:{color}_bed").as_str()), "{color}_bed");
            assert_eq!(r.horizon_item_to_bedrock_aux(
                &format!("minecraft:{color}_bed")),
                Some(("minecraft:bed".into(), i as i32)), "{color}_bed");
            // banner: reversed, exact round-trip.
            assert_eq!(r.bedrock_item_aux_to_horizon(
                "minecraft:banner", rev).as_deref(),
                Some(format!("minecraft:{color}_banner").as_str()),
                "{color}_banner");
            assert_eq!(r.horizon_item_to_bedrock_aux(
                &format!("minecraft:{color}_banner")),
                Some(("minecraft:banner".into(), rev)), "{color}_banner");
            // dye: reversed forward; canonical reverse is the
            // 16..=19 form where one exists.
            assert_eq!(r.bedrock_item_aux_to_horizon(
                "minecraft:dye", rev).as_deref(),
                Some(format!("minecraft:{color}_dye").as_str()),
                "{color}_dye");
            let dye_canonical = match *color {
                "black" => 16, "brown" => 17,
                "blue" => 18, "white" => 19,
                _ => rev,
            };
            if dye_canonical >= 16 {
                assert_eq!(r.bedrock_item_aux_to_horizon(
                    "minecraft:dye", dye_canonical).as_deref(),
                    Some(format!("minecraft:{color}_dye").as_str()),
                    "{color}_dye aux {dye_canonical}");
            }
            assert_eq!(r.horizon_item_to_bedrock_aux(
                &format!("minecraft:{color}_dye")),
                Some(("minecraft:dye".into(), dye_canonical)),
                "{color}_dye");
        }
        // Past the sourced ranges, no guessing.
        assert_eq!(r.bedrock_item_aux_to_horizon("minecraft:dye", 20), None);
        assert_eq!(r.bedrock_item_aux_to_horizon("minecraft:dye", -1), None);
        assert_eq!(r.bedrock_item_aux_to_horizon("minecraft:banner", 16), None);
        assert_eq!(r.bedrock_item_aux_to_horizon("minecraft:banner", -1), None);
        // Aux families: every AUX_DEPENDENT id is accounted for
        // -- colour family, AUX_FAMILIES table, or a documented
        // refusal -- and every table variant resolves forward
        // and back to its tidy own Bedrock id (stone_slab via
        // the normal_stone_slab name map).
        const COLOUR_FAMILIES: &[&str] = &["dye", "bed", "item.bed",
            "banner", "carpet", "wool", "concrete", "concrete_powder",
            "stained_glass", "stained_glass_pane",
            "stained_hardened_clay"];
        const AUX_REFUSALS: &[&str] = &["spawn_egg",
            "standing_banner", "wall_banner", "hard_stained_glass",
            "hard_stained_glass_pane"];
        for short in AUX_DEPENDENT {
            assert!(COLOUR_FAMILIES.contains(short)
                || AUX_REFUSALS.contains(short)
                || AUX_FAMILIES.iter().any(|(f, _)| f == short),
                "unaccounted aux family {short}");
        }
        for refusal in AUX_REFUSALS {
            for aux in [0, 1, 15] {
                assert_eq!(r.bedrock_item_aux_to_horizon(
                    &format!("minecraft:{refusal}"), aux), None,
                    "{refusal} aux {aux}");
            }
        }
        for (family, variants) in AUX_FAMILIES {
            assert!(r.item_by_name
                .contains_key(&format!("minecraft:{family}")), "{family}");
            for (aux, variant) in variants.iter().enumerate() {
                let got = r.bedrock_item_aux_to_horizon(
                    &format!("minecraft:{family}"), aux as i32);
                if variant.is_empty() {
                    assert_eq!(got, None, "{family} aux {aux} is a gap");
                    continue;
                }
                assert_eq!(got.as_deref(),
                    Some(format!("minecraft:{variant}").as_str()),
                    "{family} aux {aux}");
                // Reverse lands on the tidy own id, never back
                // on the legacy generic (except a variant with
                // no own form, which must land on the family).
                let (back, back_aux) = r.horizon_item_to_bedrock_aux(
                    &format!("minecraft:{variant}"))
                    .unwrap_or_else(|| panic!("reverse {variant}"));
                if *variant == "stone_slab" {
                    assert_eq!((back.as_str(), back_aux),
                        ("minecraft:normal_stone_slab", 0));
                } else {
                    assert!(r.item_by_name.contains_key(
                        &format!("minecraft:{variant}")), "{variant}");
                    assert_eq!((back.as_str(), back_aux),
                        (format!("minecraft:{variant}").as_str(), 0),
                        "reverse {variant}");
                }
            }
            // Out-of-range and negative aux never guess.
            assert_eq!(r.bedrock_item_aux_to_horizon(
                &format!("minecraft:{family}"),
                variants.len() as i32), None, "{family} past end");
            assert_eq!(r.bedrock_item_aux_to_horizon(
                &format!("minecraft:{family}"), -1), None,
                "{family} negative");
        }
        // Aux-table shape + honesty pins. Counts are the
        // table as shipped (41 families, 228 aux slots, 2
        // unused gaps, 226 variants -- +3 sourced smooth
        // aux 3 entries); no family repeats and
        // no variant repeats within a family (repeats ACROSS
        // the single/double slab families are intentional).
        // None of this verifies an aux ORDER against a
        // Bedrock source -- AUX_ORDER_VERIFIED stays false
        // until the uncovered/inferred slots are checked, and
        // the declared guesses must match the table exactly.
        assert!(!AUX_ORDER_VERIFIED);
        assert_eq!(AUX_FAMILIES.len(), 41, "aux family count");
        assert_eq!(AUX_FAMILIES.iter()
            .map(|(_, v)| v.len()).sum::<usize>(), 228,
            "aux slot count");
        assert_eq!(AUX_FAMILIES.iter()
            .flat_map(|(_, v)| v.iter())
            .filter(|v| v.is_empty()).count(), 2,
            "aux gap count");
        let mut family_names = std::collections::HashSet::new();
        for (family, variants) in AUX_FAMILIES {
            assert!(family_names.insert(*family), "dup family {family}");
            let mut seen_variants = std::collections::HashSet::new();
            for variant in variants.iter().filter(|v| !v.is_empty()) {
                assert!(seen_variants.insert(*variant),
                    "dup variant {family} {variant}");
            }
        }
        assert_eq!(AUX_UNVERIFIED_GUESSES.len(), 2,
            "aux unverified guess count");
        for (family, aux, variant) in AUX_UNVERIFIED_GUESSES {
            assert_eq!(r.bedrock_item_aux_to_horizon(
                &format!("minecraft:{family}"), *aux).as_deref(),
                Some(format!("minecraft:{variant}").as_str()),
                "declared guess {family} {aux}");
        }
        // Colour families: every colour variant is a
        // registered own item id, EXCEPT bed/banner, whose
        // colour exists only as aux (no `red_bed` item) --
        // the asymmetry the aux APIs and the creative menu
        // both rely on.
        for suffix in ["dye", "carpet", "wool", "concrete",
                       "concrete_powder", "stained_glass",
                       "stained_glass_pane", "terracotta"] {
            for color in horizon_items::items::BEDROCK_COLOR_AUX_NAMES {
                assert!(r.item_by_name.contains_key(
                    &format!("minecraft:{color}_{suffix}")),
                    "{color}_{suffix}");
            }
        }
        for suffix in ["bed", "banner"] {
            for color in horizon_items::items::BEDROCK_COLOR_AUX_NAMES {
                assert!(!r.item_by_name.contains_key(
                    &format!("minecraft:{color}_{suffix}")),
                    "{color}_{suffix} must stay aux-only");
            }
        }
        // Spot checks on the orders a table edit could scramble.
        for (bedrock, aux, java) in [
            ("planks", 4, "acacia_planks"), ("log2", 1, "dark_oak_log"),
            ("leaves2", 0, "acacia_leaves"),
            ("wood", 8, "stripped_oak_wood"),
            ("coral_block", 3, "fire_coral_block"),
            ("coral_fan_dead", 0, "dead_tube_coral_fan"),
            ("double_plant", 2, "tall_grass"),
            ("stone_block_slab4", 2, "stone_slab"),
            ("double_stone_block_slab", 2, "petrified_oak_slab"),
            ("monster_egg", 5, "infested_chiseled_stone_bricks"),
            ("banner_pattern", 6, "piglin_banner_pattern"),
            ("stone", 6, "polished_andesite"),
            ("red_flower", 0, "poppy"),
            ("red_flower", 9, "cornflower"),
            ("coal", 1, "charcoal"),
            ("golden_apple", 1, "enchanted_golden_apple"),
            ("sponge", 1, "wet_sponge"),
            // Sourced swaps/additions (AUX_ORDER_EVIDENCE):
            // prismarine 1 dark / 2 bricks; slab2 3 dark /
            // 4 brick; smooth variants at aux 3.
            ("prismarine", 1, "dark_prismarine"),
            ("prismarine", 2, "prismarine_bricks"),
            ("stone_block_slab2", 3, "dark_prismarine_slab"),
            ("stone_block_slab2", 4, "prismarine_brick_slab"),
            ("double_stone_block_slab2", 3, "dark_prismarine_slab"),
            ("double_stone_block_slab2", 4, "prismarine_brick_slab"),
            ("quartz_block", 1, "chiseled_quartz_block"),
            ("quartz_block", 3, "smooth_quartz"),
            ("sandstone", 2, "cut_sandstone"),
            ("sandstone", 3, "smooth_sandstone"),
            ("red_sandstone", 1, "chiseled_red_sandstone"),
            ("red_sandstone", 3, "smooth_red_sandstone"),
            ("cobblestone_wall", 1, "mossy_cobblestone_wall"),
            ("anvil", 2, "damaged_anvil"),
            ("wooden_slab", 5, "dark_oak_slab"),
            // UNVERIFIED (see AUX_FAMILIES provenance note):
            // these pin the current extrapolated guess for
            // banner_pattern aux 8/9, they do not verify it
            // against any Bedrock aux source.
            ("banner_pattern", 8, "flow_banner_pattern"),
            ("banner_pattern", 9, "guster_banner_pattern"),
        ] {
            assert_eq!(r.bedrock_item_aux_to_horizon(
                &format!("minecraft:{bedrock}"), aux).as_deref(),
                Some(format!("minecraft:{java}").as_str()),
                "{bedrock} aux {aux}");
        }
        assert_eq!(r.bedrock_item_aux_to_horizon("minecraft:wood", 6),
            None);
        // red_flower has no identity Horizon id: name-only
        // mapping refuses, aux resolves (above).
        assert_eq!(r.bedrock_item_to_horizon("minecraft:red_flower"),
            None);
        // Creative menu: the whole vanilla catalog (inventory.rs)
        // is tidy against this registry -- registered items only,
        // no internal/legacy-generic ids, canonical block-state
        // payloads, no exact duplicates, tabs in vanilla order
        // with vanilla counts (473/398/315/527 = 1713).
        let catalog = crate::inventory::creative_catalog();
        assert_eq!(catalog.len(), 1713, "creative catalog len");
        let cats: Vec<i32> = catalog.iter()
            .map(|e| e.category as i32).collect();
        assert!(creative_categories_tidy(&cats),
            "creative tab order");
        for (tab, count) in [(1, 473), (2, 398), (3, 315), (4, 527)] {
            assert_eq!(cats.iter().filter(|c| **c == tab).count(), count,
                "creative tab {tab} count");
        }
        let mut seen = std::collections::HashSet::new();
        for e in catalog {
            let states = e.block_states_b64.map(decode_base64);
            assert!(r.creative_entry_is_tidy(e.name, states.as_deref()),
                "{}", e.name);
            assert!(r.creative_entry_is_tidy_meta(
                e.name, e.meta, states.as_deref()),
                "meta {} {}", e.name, e.meta);
            // Stored form too: canonical base64 payloads with
            // an LE-NBT compound root (item-NBT contents are
            // inventory/items-owned, not proven here).
            assert!(r.creative_entry_payloads_tidy(
                e.name, e.meta, e.block_states_b64, e.nbt_b64),
                "payload {}", e.name);
            assert!(seen.insert((e.name, e.meta,
                e.block_states_b64, e.nbt_b64)), "dup {}", e.name);
        }
        // Catalog shape audit (1713 = 473+398+315+527 above):
        // distinct ids per tab (equipment/items repeat potion,
        // book, banner variants), payload/meta-bearing counts,
        // and the exact meta sets of the variant families.
        // These pin the catalog as shipped; they do not prove
        // the menu matches a real 1.21.50 client (phone test).
        let distinct = |tab: i32| catalog.iter()
            .filter(|e| e.category as i32 == tab)
            .map(|e| e.name)
            .collect::<std::collections::HashSet<_>>().len();
        assert_eq!([distinct(1), distinct(2), distinct(3), distinct(4)],
            [473, 398, 123, 344], "creative distinct ids per tab");
        assert_eq!(catalog.iter().map(|e| e.name)
            .collect::<std::collections::HashSet<_>>().len(), 1338,
            "creative distinct ids");
        assert_eq!(catalog.iter().filter(|e| e.meta != 0).count(), 238,
            "creative meta-bearing count");
        assert_eq!(catalog.iter()
            .filter(|e| e.block_states_b64.is_some()).count(), 441,
            "creative block-state payload count");
        assert_eq!(catalog.iter()
            .filter(|e| e.nbt_b64.is_some()).count(), 172,
            "creative item-NBT payload count");
        assert_eq!(catalog.iter()
            .filter(|e| e.name.ends_with("_spawn_egg")).count(), 81,
            "creative spawn-egg count");
        let metas = |name: &str| {
            let mut v: Vec<u32> = catalog.iter()
                .filter(|e| e.name == name).map(|e| e.meta).collect();
            v.sort_unstable();
            v
        };
        // Colour-meta menu forms: bed exactly 0..=15; banner
        // 0..=15 plus a second meta-15 entry distinguished
        // only by its NBT payload (full-tuple dup check above
        // is what keeps that pair honest).
        assert_eq!(metas("minecraft:bed"), (0..=15).collect::<Vec<_>>());
        let mut banner_metas: Vec<u32> = (0..=15).collect();
        banner_metas.push(15);
        assert_eq!(metas("minecraft:banner"), banner_metas);
        assert_eq!(metas("minecraft:firework_star"),
            (0..=15).collect::<Vec<_>>());
        assert_eq!(metas("minecraft:goat_horn"),
            (0..=7).collect::<Vec<_>>());
        assert_eq!(metas("minecraft:ominous_bottle"),
            (0..=4).collect::<Vec<_>>());
        assert_eq!(metas("minecraft:empty_map"), vec![0, 2]);
        // Potion-family meta range is bounded in tidy_meta
        // (kind names stay items-owned); pin what the catalog
        // actually uses so drift is visible: potions 0..=46
        // contiguous, tipped arrows 0 plus 6..=47 (1..=5
        // unused, the non-effect potion forms).
        for potion in ["minecraft:potion", "minecraft:splash_potion",
                       "minecraft:lingering_potion"] {
            assert_eq!(metas(potion), (0..=46).collect::<Vec<_>>(),
                "{potion}");
        }
        let mut arrow_metas = vec![0];
        arrow_metas.extend(6..=47);
        assert_eq!(metas("minecraft:arrow"), arrow_metas);
        // Canonical-base64 audit rejects what the lenient
        // decoder would silently mangle.
        assert!(base64_is_canonical("CgAA"));
        assert!(!base64_is_canonical(""));
        assert!(!base64_is_canonical("CgA"));
        assert!(!base64_is_canonical("CgA!"));
        assert!(!base64_is_canonical("Cg==AA=="));
        assert!(!base64_is_canonical("QR==")); // non-zero pad bits
        assert!(base64_is_canonical("QQ==")); // "A"
        assert!(base64_is_canonical("QUE=")); // "AA"
        assert!(!base64_is_canonical("QUF=")); // pad bits, 1-pad tail
        assert_eq!(decode_base64(" Q Q ==\n"), vec![b'A']);
        assert_eq!(decode_base64("QUE="), vec![b'A', b'A']);
        assert_eq!(decode_base64("QQ"), vec![b'A']); // short group
        assert!(!r.creative_entry_payloads_tidy(
            "minecraft:stone", 0, None, Some("!!!!")));
        assert!(!r.creative_entry_payloads_tidy(
            "minecraft:stone", 0, None, Some("AQAA"))); // not compound
        for bad in ["minecraft:air", "minecraft:allow",
                    "minecraft:element_1", "minecraft:hard_glass",
                    "minecraft:wool", "minecraft:dye",
                    "minecraft:spawn_egg", "minecraft:red_flower",
                    "minecraft:does_not_exist"] {
            assert!(!r.creative_entry_is_tidy(bad, None), "{bad}");
        }
        assert!(r.creative_entry_is_tidy("minecraft:bed", None));
        assert!(r.creative_entry_is_tidy("minecraft:banner", None));
        // Meta-aware tidy: out-of-range variant meta and stray
        // meta on a plain entry are not vanilla menu entries.
        assert!(r.creative_entry_is_tidy_meta("minecraft:bed", 15, None));
        assert!(!r.creative_entry_is_tidy_meta("minecraft:bed", 16, None));
        assert!(!r.creative_entry_is_tidy_meta(
            "minecraft:banner", 16, None));
        assert!(!r.creative_entry_is_tidy_meta(
            "minecraft:goat_horn", 8, None));
        assert!(!r.creative_entry_is_tidy_meta(
            "minecraft:empty_map", 1, None));
        assert!(r.creative_entry_is_tidy_meta(
            "minecraft:empty_map", 2, None));
        assert!(!r.creative_entry_is_tidy_meta(
            "minecraft:stone", 1, None));
        assert!(!r.creative_entry_is_tidy_meta(
            "minecraft:wool", 0, None));
        // Potion/arrow meta is range-bounded here too, not
        // waved through to items: potion_type aux ends at
        // 46, tipped arrows are 0 or 6..=47 (1..=5 are the
        // non-effect potion forms, not real arrows).
        for potion in ["minecraft:potion", "minecraft:splash_potion",
                       "minecraft:lingering_potion"] {
            assert!(r.creative_entry_is_tidy_meta(potion, 46, None),
                "{potion}");
            assert!(!r.creative_entry_is_tidy_meta(potion, 47, None),
                "{potion}");
            assert!(!r.creative_entry_is_tidy_meta(potion, 99, None),
                "{potion}");
        }
        for meta in [0, 6, 47] {
            assert!(r.creative_entry_is_tidy_meta(
                "minecraft:arrow", meta, None), "arrow {meta}");
        }
        for meta in [1, 5, 48, 99] {
            assert!(!r.creative_entry_is_tidy_meta(
                "minecraft:arrow", meta, None), "arrow {meta}");
        }
        assert!(!creative_categories_tidy(&[1, 3, 2]));
        assert!(!creative_categories_tidy(&[5]));
        // All four tabs must be present: an empty/partial
        // catalog is not a tidy vanilla menu.
        assert!(!creative_categories_tidy(&[]));
        assert!(!creative_categories_tidy(&[1, 2, 3]));
        assert!(creative_categories_tidy(&[1, 1, 2, 3, 4, 4]));
        // Never-shown forms (creative_never_shown): legacy
        // item.* duplicates, double slabs, sign block forms,
        // state-carrying lit_*/powered forms, fluid/portal/
        // fire/internal blocks and growth forms are registered
        // items, but no vanilla menu entry carries that id.
        for bad in ["minecraft:item.cake", "minecraft:item.wooden_door",
                    "minecraft:oak_double_slab",
                    "minecraft:double_cut_copper_slab",
                    "minecraft:standing_sign", "minecraft:wall_sign",
                    "minecraft:acacia_standing_sign",
                    "minecraft:acacia_wall_sign",
                    "minecraft:lit_furnace", "minecraft:lit_redstone_ore",
                    "minecraft:powered_repeater",
                    "minecraft:unpowered_comparator",
                    "minecraft:unlit_redstone_torch",
                    "minecraft:daylight_detector_inverted",
                    "minecraft:water", "minecraft:flowing_lava",
                    "minecraft:portal", "minecraft:end_portal",
                    "minecraft:fire", "minecraft:moving_block",
                    "minecraft:piston_arm_collision",
                    "minecraft:unknown",
                    "minecraft:client_request_placeholder_block",
                    "minecraft:deprecated_anvil",
                    "minecraft:chalkboard", "minecraft:lab_table",
                    "minecraft:carrots", "minecraft:cave_vines",
                    "minecraft:redstone_wire", "minecraft:trip_wire",
                    "minecraft:tallgrass", "minecraft:wooden_slab",
                    "minecraft:candle_cake",
                    "minecraft:brain_coral_wall_fan",
                    "minecraft:filled_map", "minecraft:shulker_box",
                    "minecraft:powder_snow",
                    // Bedrock creative menu never lists it
                    // (1.20.10 appearance was unintended,
                    // removed 1.20.30), unlike the other stews.
                    "minecraft:suspicious_stew",
                    // Stored form is the full minecraft: id only.
                    "stone", "foo:stone", "minecraft:stone:extra"] {
            assert!(!r.creative_entry_is_tidy(bad, None), "{bad}");
        }
        // Suspicious stew's effect rides its aux/meta; no meta
        // form is a menu entry, and no item NBT makes it one.
        for meta in [0, 1, 13] {
            assert!(!r.creative_entry_is_tidy_meta(
                "minecraft:suspicious_stew", meta, None),
                "suspicious_stew meta {meta}");
            assert!(!r.creative_entry_payloads_tidy(
                "minecraft:suspicious_stew", meta, None, None),
                "suspicious_stew payload meta {meta}");
        }
        // Bedrock menu ids that merely look legacy stay tidy:
        // lit_pumpkin is the jack o'lantern entry and trapdoor /
        // fence_gate / wooden_door are the oak forms.
        for good in ["minecraft:lit_pumpkin", "minecraft:trapdoor",
                     "minecraft:fence_gate", "minecraft:wooden_door",
                     "minecraft:wooden_button", "minecraft:grass_path",
                     "minecraft:snow_layer", "minecraft:mob_spawner",
                     "minecraft:frame", "minecraft:golden_rail",
                     "minecraft:oak_sign", "minecraft:oak_hanging_sign",
                     "minecraft:red_wool",
                     "minecraft:zombie_pigman_spawn_egg",
                     "minecraft:evoker_spawn_egg"] {
            assert!(r.creative_entry_is_tidy(good, None), "{good}");
        }
        // Tidy is a shape check, not catalog membership: the
        // exact remainder of tidy-passing ids the shipped
        // catalog does not list is the documented operator /
        // NBT-carrying set (27), pinned so a new false
        // positive shows up here instead of passing silently.
        let catalog_names: std::collections::HashSet<&str> =
            catalog.iter().map(|e| e.name).collect();
        let mut remainder: Vec<&str> = r.items.iter()
            .map(|(name, _, _)| name.as_str())
            .filter(|name| !catalog_names.contains(name)
                && r.creative_entry_is_tidy(name, None))
            .collect();
        remainder.sort();
        assert_eq!(remainder, [
            "minecraft:barrier", "minecraft:chain_command_block",
            "minecraft:command_block",
            "minecraft:command_block_minecart", "minecraft:jigsaw",
            "minecraft:light_block", "minecraft:light_block_0",
            "minecraft:light_block_1", "minecraft:light_block_10",
            "minecraft:light_block_11", "minecraft:light_block_12",
            "minecraft:light_block_13", "minecraft:light_block_14",
            "minecraft:light_block_15", "minecraft:light_block_2",
            "minecraft:light_block_3", "minecraft:light_block_4",
            "minecraft:light_block_5", "minecraft:light_block_6",
            "minecraft:light_block_7", "minecraft:light_block_8",
            "minecraft:light_block_9",
            "minecraft:repeating_command_block",
            "minecraft:stonecutter", "minecraft:structure_block",
            "minecraft:structure_void", "minecraft:written_book",
        ]);
        // Payload audit walks the whole NBT, not just the root
        // byte: empty compound, truncation, trailing garbage,
        // duplicate keys and a named root all fail, however
        // canonical their base64 is. Fixtures are LE-NBT like
        // the shipped catalog: a 1-byte key length is `01 00`,
        // not the big-endian `00 01` (which reads as 256 and
        // made every fixture fail as truncated, the positive
        // one included).
        assert!(!r.creative_entry_payloads_tidy(
            "minecraft:stone", 0, None, Some("CgAAAA=="))); // {}
        assert!(!r.creative_entry_payloads_tidy(
            "minecraft:stone", 0, Some("CgAAAA=="), None));
        assert!(!r.creative_entry_payloads_tidy(
            "minecraft:stone", 0, None, Some("CgAAAQEAeA==")));
        assert!(!r.creative_entry_payloads_tidy(
            "minecraft:stone", 0, None, Some("CgAAAQEAeAcAAA==")));
        assert!(!r.creative_entry_payloads_tidy(
            "minecraft:stone", 0, None, Some("CgAAAQEAeAEBAQB4AgA=")));
        assert!(!r.creative_entry_payloads_tidy(
            "minecraft:stone", 0, None, Some("CgEAcgEBAHgHAA==")));
        // Item NBT rides only the four NBT families, each
        // with its exact root shape: a well-formed `{x:byte}`
        // compound is not a stored form on stone, nor on
        // banner (whose root is exactly `{Type:int}`), and
        // banner's own shape does not transfer to
        // enchanted_book (`{ench:list}`).
        assert!(!r.creative_entry_payloads_tidy(
            "minecraft:stone", 0, None, Some("CgAAAQEAeAcA")));
        assert!(!r.creative_entry_payloads_tidy(
            "minecraft:banner", 0, None, Some("CgAAAQEAeAcA")));
        assert!(r.creative_entry_payloads_tidy(
            "minecraft:banner", 0, None,
            Some("CgAAAwQAVHlwZQAAAAAA"))); // {Type: 0}
        assert!(!r.creative_entry_payloads_tidy(
            "minecraft:enchanted_book", 0, None,
            Some("CgAAAwQAVHlwZQAAAAAA")));
        // At most one payload: block-states + item NBT
        // together is not a stored form (0/1713 shipped),
        // however valid each half is alone. The block-state
        // half is cobblestone_wall's shipped payload.
        assert!(!r.creative_entry_payloads_tidy(
            "minecraft:cobblestone_wall", 0,
            Some("CgAACBkAd2FsbF9jb25uZWN0aW9uX3R5cGVfZWFzdAQAbm9uZQgaAHdhbGxfY29ubmVjdGlvbl90eXBlX25vcnRoBABub25lCBoAd2FsbF9jb25uZWN0aW9uX3R5cGVfc291dGgEAG5vbmUIGQB3YWxsX2Nvbm5lY3Rpb25fdHlwZV93ZXN0BABub25lAQ0Ad2FsbF9wb3N0X2JpdAAA"),
            Some("CgAAAwQAVHlwZQAAAAAA")));
        assert_eq!(
            horizon_core::nbt::bedrock_le_root_entries(&[10, 0, 0, 0]),
            Some(vec![]));
        assert_eq!(
            horizon_core::nbt::bedrock_le_root_entries(&[]), None);
        assert_eq!(
            horizon_core::nbt::bedrock_le_root_entries(
                &[10, 0, 0, 9, 1, 0, b'x', 3, 255, 255, 255, 255, 0]),
            None); // negative list len
        // Strict production form: every shipped block-state
        // entry resolves through `creative_block_runtime_id`
        // to exactly the hash the inventory production path
        // currently sends (441 entries, item name == block
        // name for all of them), and a payload-free block
        // entry is its strict default state.
        let mut bs_count = 0;
        for e in catalog {
            if e.block_states_b64.is_some() {
                bs_count += 1;
                assert_eq!(
                    r.creative_block_runtime_id(
                        e.name, e.block_states_b64),
                    Some(e.block_runtime_id()), "{}", e.name);
            }
        }
        assert_eq!(bs_count, 441, "creative block-state entries walked");
        assert_eq!(r.creative_block_runtime_id(
            "minecraft:stone", None),
            r.runtime_id_strict("minecraft:stone", &[]));
        assert_eq!(r.creative_block_runtime_id(
            "minecraft:does_not_exist", None), None);
        // Corrupted stored forms fail closed instead of the
        // lenient default-pose fallback: non-canonical base64,
        // empty compound, unknown/non-canonical state.
        assert_eq!(decode_base64_strict("CgAA"), Some(vec![10, 0, 0]));
        assert_eq!(decode_base64_strict("CgA!"), None);
        assert_eq!(decode_base64_strict(""), None);
        assert_eq!(r.creative_block_runtime_id(
            "minecraft:stone", Some("!!!!")), None);
        assert_eq!(r.creative_block_runtime_id(
            "minecraft:stone", Some("CgAAAA==")), None); // {}
        // Parser strictness: named root, duplicate key and
        // empty key are malformed, however valid the values.
        assert_eq!(parse_block_states_nbt(
            &[10, 1, 0, b'r', 0]), None);
        assert_eq!(parse_block_states_nbt(&[10, 0, 0,
            1, 1, 0, b'x', 1, 1, 1, 0, b'x', 0, 0]), None);
        assert_eq!(parse_block_states_nbt(
            &[10, 0, 0, 1, 0, 0, 1, 0]), None);
        assert_eq!(parse_block_states_nbt(&[10, 0, 0, 0]),
            Some(Vec::new()));
        // Tag-type + completeness strictness: cobblestone_wall
        // has five state keys, and the stored payload carries
        // all five (441/441 shipped payloads carry their
        // block's full key set). `wall_post_bit` is a
        // registered byte (`b`) key; storing it as an int tag
        // is not the canonical form even at a canonical value,
        // and a partial payload carrying only it must not
        // silently default-fill the four connection types.
        let wall_payload = |post_tag: u8| {
            let mut b = vec![10, 0, 0];
            for side in ["east", "north", "south", "west"] {
                let k = format!("wall_connection_type_{side}");
                b.push(8);
                b.extend_from_slice(
                    &(k.len() as u16).to_le_bytes());
                b.extend_from_slice(k.as_bytes());
                b.extend_from_slice(&[4, 0]);
                b.extend_from_slice(b"none");
            }
            let key = b"wall_post_bit";
            b.push(post_tag);
            b.extend_from_slice(&(key.len() as u16).to_le_bytes());
            b.extend_from_slice(key);
            if post_tag == 1 {
                b.push(0);
            } else {
                b.extend_from_slice(&[0, 0, 0, 0]);
            }
            b.push(0);
            b
        };
        let byte_form = wall_payload(1);
        assert!(r.block_states_runtime_id(
            "minecraft:cobblestone_wall", &byte_form).is_some());
        // Block-state payload rides meta 0 only.
        assert!(r.creative_entry_is_tidy_meta(
            "minecraft:cobblestone_wall", 0, Some(&byte_form)));
        assert!(!r.creative_entry_is_tidy_meta(
            "minecraft:cobblestone_wall", 1, Some(&byte_form)));
        let int_form = wall_payload(3);
        assert_eq!(r.block_states_runtime_id(
            "minecraft:cobblestone_wall", &int_form), None);
        assert!(!r.creative_entry_is_tidy(
            "minecraft:cobblestone_wall", Some(&int_form)));
        // Partial payload: only `wall_post_bit`, however
        // canonical its tag/value, is truncated, not a pose.
        let key = b"wall_post_bit";
        let mut partial = vec![10, 0, 0, 1];
        partial.extend_from_slice(&(key.len() as u16).to_le_bytes());
        partial.extend_from_slice(key);
        partial.extend_from_slice(&[0, 0]);
        assert_eq!(r.block_states_runtime_id(
            "minecraft:cobblestone_wall", &partial), None);
        assert!(!r.creative_entry_is_tidy(
            "minecraft:cobblestone_wall", Some(&partial)));
    }

    #[test]
    fn bh_registry_books_bitmask_face_and_open_strictness() {
        let r = registry();
        let rev = |key: &str| r.horizon_block_state_to_bedrock(
            &HorizonBlockState::parse(key).unwrap());
        let state_int = |b: &BedrockBlockState, k: &str| {
            b.states.iter().find(|(x, _)| x == k)
                .map(|(_, v)| v.clone())
        };
        // books_stored is a 0..=63 slot bitmask, not a count:
        // 32 is slot_5 alone, 42 is slots 1/3/5, and each
        // mask round-trips exactly.
        for mask in [0i64, 1, 32, 42, 63] {
            let plain = vec![("books_stored".to_string(),
                StateValue::Int(mask))];
            let h = r.bedrock_block_state_to_horizon(
                "minecraft:chiseled_bookshelf", &plain).unwrap();
            for i in 0..6 {
                assert_eq!(h.get(&format!("slot_{i}_occupied")),
                    Some(if mask & (1 << i) != 0 {
                        "true" } else { "false" }),
                    "mask {mask} slot {i}");
            }
            let back = r.horizon_block_state_to_bedrock(&h).unwrap();
            assert_eq!(state_int(&back, "books_stored"),
                Some(StateValue::Int(mask)), "mask {mask}");
        }
        // A lone high slot is its mask bit, not count 1.
        let b = rev("minecraft:chiseled_bookshelf\
            [facing=north,slot_5_occupied=true]").unwrap();
        assert_eq!(state_int(&b, "books_stored"),
            Some(StateValue::Int(32)));
        // `face` without `facing` keeps the attachment
        // (cardinal default-fills to north); it used to
        // default-fill a ceiling button/lever to the floor.
        for (key, want) in [
            ("minecraft:oak_button[face=ceiling]", 0i64),
            ("minecraft:oak_button[face=floor]", 1),
            ("minecraft:oak_button[face=wall]", 2),
        ] {
            let b = rev(key).unwrap();
            assert_eq!(b.name, "minecraft:wooden_button", "{key}");
            assert_eq!(state_int(&b, "facing_direction"),
                Some(StateValue::Int(want)), "{key}");
        }
        for (key, want) in [
            ("minecraft:lever[face=ceiling]", "up_north_south"),
            ("minecraft:lever[face=floor]", "down_north_south"),
            ("minecraft:lever[face=wall]", "north"),
        ] {
            let b = rev(key).unwrap();
            assert_eq!(state_int(&b, "lever_direction"),
                Some(StateValue::Str(want.into())), "{key}");
        }
        // Lever's Java property is `powered`, never `open`.
        assert!(rev("minecraft:lever[open=true]").is_none());
        assert!(rev("minecraft:lever[powered=true]").is_some());
        // type=double with no double form is None, not a
        // silent single slab.
        assert!(rev("minecraft:wooden_slab[type=double]").is_none());
        assert_eq!(rev("minecraft:oak_slab[type=double]")
            .unwrap().name, "minecraft:oak_double_slab");
    }

    #[test]
    fn bh_registry_stem_attached_name_split() {
        // Data: Bedrock melon_stem/pumpkin_stem carry
        // facing_direction 0..=5 + growth 0..=7 (default
        // facing 0). Java splits the name: unattached
        // `melon_stem[age]`, attached
        // `attached_melon_stem[facing]` (cardinal, no age).
        // The generic path used to emit the plain name with
        // both age and facing, a state Java does not have,
        // and reverse accepted it back.
        let r = registry();
        let fwd = |name: &str, facing: i64, growth: i64| {
            r.bedrock_block_state_to_horizon(name, &[
                ("facing_direction".to_string(),
                    StateValue::Int(facing)),
                ("growth".to_string(), StateValue::Int(growth)),
            ]).unwrap()
        };
        let rev = |key: &str| r.horizon_block_state_to_bedrock(
            &HorizonBlockState::parse(key).unwrap());
        let state_int = |b: &BedrockBlockState, k: &str| {
            b.states.iter().find(|(x, _)| x == k)
                .map(|(_, v)| v.clone())
        };
        for (bedrock, plain, attached) in [
            ("minecraft:melon_stem", "minecraft:melon_stem",
                "minecraft:attached_melon_stem"),
            ("minecraft:pumpkin_stem", "minecraft:pumpkin_stem",
                "minecraft:attached_pumpkin_stem"),
        ] {
            // Unattached (facing 0/1): plain name, age only.
            for facing in [0, 1] {
                let h = fwd(bedrock, facing, 3);
                assert_eq!(h.name, plain, "{bedrock} f{facing}");
                assert_eq!(h.get("age"), Some("3"));
                assert_eq!(h.get("facing"), None);
            }
            // Attached (cardinal 2..=5): attached name,
            // facing only, growth dropped.
            for (facing, want) in [(2, "north"), (3, "south"),
                (4, "west"), (5, "east")] {
                let h = fwd(bedrock, facing, 7);
                assert_eq!(h.name, attached, "{bedrock} f{facing}");
                assert_eq!(h.get("facing"), Some(want));
                assert_eq!(h.get("age"), None);
                let back = r.horizon_block_state_to_bedrock(&h)
                    .unwrap();
                assert_eq!(back.name, bedrock);
                assert_eq!(state_int(&back, "facing_direction"),
                    Some(StateValue::Int(facing)));
            }
            // Reverse strictness: facing on the plain name
            // and age / vertical facing on the attached name
            // are not Java states.
            assert!(rev(&format!("{plain}[age=3,facing=north]"))
                .is_none(), "{plain} facing");
            assert!(rev(&format!("{attached}[age=7,facing=north]"))
                .is_none(), "{attached} age");
            assert!(rev(&format!("{attached}[facing=up]"))
                .is_none(), "{attached} up");
            // Attached with no facing default-fills north,
            // never the unattached Bedrock default 0.
            let b = rev(attached).unwrap();
            assert_eq!(b.name, bedrock);
            assert_eq!(state_int(&b, "facing_direction"),
                Some(StateValue::Int(2)));
            // Plain stem age lands on growth, unattached.
            let b = rev(&format!("{plain}[age=5]")).unwrap();
            assert_eq!(state_int(&b, "growth"),
                Some(StateValue::Int(5)));
            assert_eq!(state_int(&b, "facing_direction"),
                Some(StateValue::Int(0)));
        }
    }

    #[test]
    fn bh_registry_potted_exact_list_name_and_state() {
        // Exact-list audit: state translation mapped the
        // exact Java `potted_*` plant list onto Bedrock
        // `flower_pot`, but name translation had no arm, so
        // a real potted id resolved state-wise yet was
        // `None` name-wise. Both paths now share
        // `potted_bedrock`; the prefix alone must never
        // admit a hybrid/invented plant, and there is no
        // potted item form on any item path.
        let r = registry();
        let rev = |key: &str| r.horizon_block_state_to_bedrock(
            &HorizonBlockState::parse(key).unwrap());
        assert_eq!(POTTED_JAVA_PLANTS.len(), 38);
        for plant in POTTED_JAVA_PLANTS {
            let java = format!("minecraft:potted_{plant}");
            assert_eq!(r.horizon_block_to_bedrock(&java).as_deref(),
                Some("minecraft:flower_pot"), "{java} name");
            assert_eq!(rev(&java).unwrap().name,
                "minecraft:flower_pot", "{java} state");
            assert_eq!(r.horizon_item_to_bedrock(&java), None,
                "{java} item");
            assert_eq!(r.horizon_item_to_bedrock_aux(&java), None,
                "{java} item aux");
        }
        // Hybrids (neither Java ids nor registered Bedrock
        // aliases), invented, bare and foreign-namespace
        // spellings are None, name and state forms alike.
        for bad in ["minecraft:potted_darkoak_sapling",
                    "minecraft:potted_azalea",
                    "minecraft:potted_flowering_azalea",
                    "minecraft:potted_stone",
                    "minecraft:potted_does_not_exist",
                    "minecraft:potted_",
                    "foo:potted_oak_sapling"] {
            assert_eq!(r.horizon_block_to_bedrock(bad), None,
                "{bad} name");
            assert!(rev(bad).is_none(), "{bad} state");
        }
        // The Bedrock target itself still crosses both
        // ways; the plant is not invented on the way out.
        assert_eq!(r.bedrock_block_to_horizon(
            "minecraft:flower_pot").as_deref(),
            Some("minecraft:flower_pot"));
        assert_eq!(r.horizon_block_to_bedrock(
            "minecraft:flower_pot").as_deref(),
            Some("minecraft:flower_pot"));
    }

    #[test]
    fn bh_registry_filled_cauldron_exact_list_name_and_state() {
        // Exact-list audit: state translation mapped the
        // exact Java filled-cauldron ids onto Bedrock
        // `cauldron`, but name translation had no arm, so
        // a real `water_cauldron` resolved state-wise yet
        // was `None` name-wise. Both paths now share
        // `filled_cauldron_bedrock`; the `_cauldron`
        // suffix alone must never admit a hybrid/invented
        // liquid, and there is no filled-cauldron item
        // form on any item path.
        let r = registry();
        let rev = |key: &str| r.horizon_block_state_to_bedrock(
            &HorizonBlockState::parse(key).unwrap());
        for (java, liquid) in [
            ("water_cauldron", "water"),
            ("lava_cauldron", "lava"),
            ("powder_snow_cauldron", "powder_snow"),
        ] {
            let full = format!("minecraft:{java}");
            assert_eq!(r.horizon_block_to_bedrock(&full).as_deref(),
                Some("minecraft:cauldron"), "{full} name");
            // Bare filled form default-fills level 1
            // (fill_level 2), never the empty cauldron.
            let b = rev(&full).unwrap();
            assert_eq!(b.name, "minecraft:cauldron", "{full} state");
            assert!(b.states.contains(&("cauldron_liquid".to_string(),
                StateValue::Str(liquid.to_string()))), "{full} liquid");
            assert!(b.states.contains(&("fill_level".to_string(),
                StateValue::Int(2))), "{full} fill");
            // Level crosses both ways (fill_level = 2*level).
            let b = rev(&format!("{full}[level=3]")).unwrap();
            assert!(b.states.contains(&("fill_level".to_string(),
                StateValue::Int(6))), "{full} level 3");
            let back = r.bedrock_runtime_to_horizon(b.runtime_id)
                .unwrap();
            assert_eq!(back.name, full, "{full} round-trip name");
            assert_eq!(back.get("level"), Some("3"),
                "{full} round-trip level");
            assert_eq!(r.horizon_item_to_bedrock(&full), None,
                "{full} item");
            assert_eq!(r.horizon_item_to_bedrock_aux(&full), None,
                "{full} item aux");
        }
        // Hybrids (neither Java ids nor registered Bedrock
        // aliases), invented, bare-suffix and
        // foreign-namespace spellings are None, name and
        // state forms alike.
        for bad in ["minecraft:milk_cauldron",
                    "minecraft:snow_cauldron",
                    "minecraft:powder_cauldron",
                    "minecraft:does_not_exist_cauldron",
                    "minecraft:_cauldron",
                    "foo:water_cauldron"] {
            assert_eq!(r.horizon_block_to_bedrock(bad), None,
                "{bad} name");
            assert!(rev(bad).is_none(), "{bad} state");
            assert!(rev(&format!("{bad}[level=2]")).is_none(),
                "{bad} state level");
        }
        // The Bedrock target itself still crosses both
        // ways; no liquid is invented on the way out.
        assert_eq!(r.bedrock_block_to_horizon(
            "minecraft:cauldron").as_deref(),
            Some("minecraft:cauldron"));
        assert_eq!(r.horizon_block_to_bedrock(
            "minecraft:cauldron").as_deref(),
            Some("minecraft:cauldron"));
        assert_eq!(r.horizon_item_to_bedrock(
            "minecraft:cauldron").as_deref(),
            Some("minecraft:cauldron"));
    }

    #[test]
    fn bh_registry_cave_vines_exact_list_name_and_state() {
        // Exact-list audit: bare state translation mapped
        // the exact Java cave-vine ids onto berry-less
        // Bedrock `cave_vines` (berries default false),
        // but name/item translation fell through to the
        // first reverse owner match, sending the body
        // form `cave_vines_plant` to
        // `cave_vines_body_with_berries` and inventing
        // berries. All three paths now share
        // `cave_vines_bedrock`; only an explicit
        // `berries=true` earns a with-berries name.
        let r = registry();
        let rev = |key: &str| r.horizon_block_state_to_bedrock(
            &HorizonBlockState::parse(key).unwrap());
        for java in ["minecraft:cave_vines",
                     "minecraft:cave_vines_plant"] {
            assert_eq!(r.horizon_block_to_bedrock(java).as_deref(),
                Some("minecraft:cave_vines"), "{java} name");
            assert_eq!(rev(java).unwrap().name,
                "minecraft:cave_vines", "{java} bare state");
            assert_eq!(rev(&format!("{java}[berries=false]"))
                .unwrap().name, "minecraft:cave_vines",
                "{java} berries=false");
            assert_eq!(r.horizon_item_to_bedrock(java).as_deref(),
                Some("minecraft:cave_vines"), "{java} item");
            assert_eq!(r.horizon_item_to_bedrock_aux(java),
                Some(("minecraft:cave_vines".to_string(), 0)),
                "{java} item aux");
        }
        // Explicit berries pick the head/body split, and
        // round-trip back to the Java form they came from.
        for (java, bedrock) in [
            ("minecraft:cave_vines[age=3,berries=true]",
             "minecraft:cave_vines_head_with_berries"),
            ("minecraft:cave_vines_plant[berries=true]",
             "minecraft:cave_vines_body_with_berries"),
        ] {
            let b = rev(java).unwrap();
            assert_eq!(b.name, bedrock, "{java} berries=true");
            let back = r.bedrock_runtime_to_horizon(b.runtime_id)
                .unwrap();
            assert_eq!(back.get("berries"), Some("true"),
                "{java} round-trip berries");
        }
        // Age belongs to the head form alone.
        assert_eq!(rev("minecraft:cave_vines[age=3,berries=false]")
            .unwrap().name, "minecraft:cave_vines");
        assert!(rev("minecraft:cave_vines_plant[age=3]").is_none(),
            "plant age");
        // Hybrids (neither Java ids nor registered Bedrock
        // aliases), invented and foreign-namespace
        // spellings are None, name, item and state alike.
        for bad in ["minecraft:cave_vines_plant_with_berries",
                    "minecraft:cave_vine_plant",
                    "minecraft:does_not_exist_cave_vines_plant",
                    "foo:cave_vines_plant"] {
            assert_eq!(r.horizon_block_to_bedrock(bad), None,
                "{bad} name");
            assert_eq!(r.horizon_item_to_bedrock(bad), None,
                "{bad} item");
            assert!(rev(bad).is_none(), "{bad} state");
            assert!(rev(&format!("{bad}[berries=true]")).is_none(),
                "{bad} state berries");
        }
        // Forward with-berries forms still name their Java
        // head/body form; no berries are invented or lost
        // name-wise beyond the documented name-only loss.
        assert_eq!(r.bedrock_block_to_horizon(
            "minecraft:cave_vines_body_with_berries").as_deref(),
            Some("minecraft:cave_vines_plant"));
        assert_eq!(r.bedrock_block_to_horizon(
            "minecraft:cave_vines_head_with_berries").as_deref(),
            Some("minecraft:cave_vines"));
        assert_eq!(r.bedrock_block_to_horizon(
            "minecraft:cave_vines").as_deref(),
            Some("minecraft:cave_vines"));
        assert_eq!(r.bedrock_item_to_horizon(
            "minecraft:cave_vines_body_with_berries").as_deref(),
            Some("minecraft:cave_vines_plant"));
        assert_eq!(r.bedrock_item_to_horizon(
            "minecraft:cave_vines_head_with_berries").as_deref(),
            Some("minecraft:cave_vines"));
        // Forward state: berries come from the exact
        // Bedrock form, age from the head forms alone.
        let iv = |k: &str, v: i64|
            (k.to_string(), StateValue::Int(v));
        for (bedrock, java) in [
            ("minecraft:cave_vines",
             "minecraft:cave_vines[age=3,berries=false]"),
            ("minecraft:cave_vines_head_with_berries",
             "minecraft:cave_vines[age=3,berries=true]"),
            ("minecraft:cave_vines_body_with_berries",
             "minecraft:cave_vines_plant[berries=true]"),
        ] {
            assert_eq!(r.bedrock_block_state_to_horizon(
                bedrock, &[iv("growing_plant_age", 3)])
                .unwrap().to_key(), java, "{bedrock} forward");
        }
        // Registered with-berries alias spellings resolve
        // bare and with explicit berries=true, but an
        // explicit berries=false contradicts the name
        // and is strict None -- never a silent rename
        // onto berry-less `cave_vines` (the old substring
        // rename did exactly that, head/body split lost).
        for alias in ["minecraft:cave_vines_head_with_berries",
                      "minecraft:cave_vines_body_with_berries"] {
            assert_eq!(rev(alias).unwrap().name, alias,
                "{alias} bare alias");
            assert_eq!(rev(&format!("{alias}[berries=true]"))
                .unwrap().name, alias, "{alias} berries=true");
            assert!(rev(&format!("{alias}[berries=false]"))
                .is_none(), "{alias} berries=false");
        }
        assert!(rev("minecraft:cave_vines_head_with_berries\
            [age=3,berries=false]").is_none(),
            "head alias age+berries=false");
        // Berries belong to the exact cave-vine forms
        // alone, not to any other growing plant.
        assert!(rev("minecraft:kelp[berries=true]").is_none(),
            "kelp berries");
        assert!(rev("minecraft:twisting_vines[berries=true]")
            .is_none(), "twisting vines berries");
    }

    #[test]
    fn bh_registry_piston_arm_exact_list_name_and_state() {
        // Exact-list audit: Java carries piston-arm
        // stickiness as `type=normal|sticky` on the exact
        // ids `piston_head`/`moving_piston`, Bedrock as
        // the `piston_arm_collision` /
        // `sticky_piston_arm_collision` name split. Name
        // translation canonicalised both ids to the
        // normal arm, but state translation had no
        // `type` arm -- a real
        // `piston_head[type=sticky]` was strict `None`,
        // forward a sticky arm emitted a bare
        // `piston_head` that reverse-translated
        // unsticky, and `moving_piston[short=..]` was
        // accepted though `short` is the head's alone.
        // Both paths now share `piston_arm_bedrock`.
        let r = registry();
        let rev = |key: &str| r.horizon_block_state_to_bedrock(
            &HorizonBlockState::parse(key).unwrap());
        for java in ["minecraft:piston_head",
                     "minecraft:moving_piston"] {
            // Name-only has no type: canonical normal arm.
            assert_eq!(r.horizon_block_to_bedrock(java).as_deref(),
                Some("minecraft:piston_arm_collision"),
                "{java} name");
            assert_eq!(rev(java).unwrap().name,
                "minecraft:piston_arm_collision", "{java} bare");
            assert_eq!(rev(&format!("{java}[type=normal]"))
                .unwrap().name, "minecraft:piston_arm_collision",
                "{java} normal");
            // Explicit sticky picks the sticky arm and
            // round-trips as `piston_head[type=sticky]`
            // (the moving form's forward name is the
            // head, per bedrock_java_name).
            let b = rev(&format!(
                "{java}[facing=east,type=sticky]")).unwrap();
            assert_eq!(b.name,
                "minecraft:sticky_piston_arm_collision",
                "{java} sticky");
            let back = r.bedrock_runtime_to_horizon(b.runtime_id)
                .unwrap();
            assert_eq!(back.name, "minecraft:piston_head",
                "{java} round-trip name");
            assert_eq!(back.get("type"), Some("sticky"),
                "{java} round-trip type");
            assert_eq!(back.get("facing"), Some("east"),
                "{java} round-trip facing");
            // No other `type` value is a Java arm state.
            for bad_type in ["double", "single", "left", "bogus"] {
                assert!(rev(&format!("{java}[type={bad_type}]"))
                    .is_none(), "{java} type={bad_type}");
            }
        }
        // `short` belongs to the head alone.
        assert_eq!(rev("minecraft:piston_head[short=true]")
            .unwrap().name, "minecraft:piston_arm_collision");
        assert_eq!(rev(
            "minecraft:piston_head[short=false,type=sticky]")
            .unwrap().name, "minecraft:sticky_piston_arm_collision");
        assert!(rev("minecraft:moving_piston[short=true]").is_none(),
            "moving short=true");
        assert!(rev("minecraft:moving_piston[short=false]").is_none(),
            "moving short=false");
        // Bedrock alias spellings: a consistent `type`
        // crosses, a contradicting one is strict None,
        // never silently kept or flipped.
        assert_eq!(rev(
            "minecraft:sticky_piston_arm_collision[type=sticky]")
            .unwrap().name, "minecraft:sticky_piston_arm_collision");
        assert_eq!(rev(
            "minecraft:piston_arm_collision[type=normal]")
            .unwrap().name, "minecraft:piston_arm_collision");
        assert!(rev(
            "minecraft:sticky_piston_arm_collision[type=normal]")
            .is_none(), "sticky alias type=normal");
        assert!(rev(
            "minecraft:piston_arm_collision[type=sticky]")
            .is_none(), "normal alias type=sticky");
        // Forward: each arm names its stickiness.
        for (bedrock, want_type) in [
            ("minecraft:piston_arm_collision", "normal"),
            ("minecraft:sticky_piston_arm_collision", "sticky"),
        ] {
            let h = r.bedrock_block_state_to_horizon(bedrock, &[
                ("facing_direction".to_string(), StateValue::Int(5)),
            ]).unwrap();
            assert_eq!(h.name, "minecraft:piston_head", "{bedrock}");
            assert_eq!(h.get("type"), Some(want_type), "{bedrock}");
            assert_eq!(h.get("facing"), Some("east"), "{bedrock}");
            assert_eq!(r.bedrock_block_to_horizon(bedrock).as_deref(),
                Some("minecraft:piston_head"), "{bedrock} name");
        }
        // Hybrids (neither Java ids nor registered
        // Bedrock aliases), invented and
        // foreign-namespace spellings are None, name
        // and state alike -- `type=sticky` does not
        // rescue a non-listed id.
        for bad in ["minecraft:sticky_piston_head",
                    "minecraft:piston_arm",
                    "minecraft:moving_piston_head",
                    "minecraft:does_not_exist_piston_head",
                    "foo:piston_head"] {
            assert_eq!(r.horizon_block_to_bedrock(bad), None,
                "{bad} name");
            assert!(rev(bad).is_none(), "{bad} state");
            assert!(rev(&format!("{bad}[type=sticky]")).is_none(),
                "{bad} state sticky");
        }
        // Item paths unchanged: the head crosses as the
        // Bedrock block-item alias, the moving form has
        // no item form at all.
        assert_eq!(r.horizon_item_to_bedrock(
            "minecraft:piston_head").as_deref(),
            Some("minecraft:piston_arm_collision"));
        assert_eq!(r.horizon_item_to_bedrock_aux(
            "minecraft:piston_head"),
            Some(("minecraft:piston_arm_collision".to_string(), 0)));
        assert_eq!(r.horizon_item_to_bedrock(
            "minecraft:moving_piston"), None);
        assert_eq!(r.horizon_item_to_bedrock_aux(
            "minecraft:moving_piston"), None);
    }

    #[test]
    fn bh_registry_lit_exact_list_name_and_state() {
        // Exact-list audit: Java carries `lit` as a
        // property, Bedrock as a name split. Name and
        // state resolution already crossed both ways,
        // but representability refused `lit` on the
        // registered alias spellings outright, so a
        // consistent `lit_furnace[lit=true]` was strict
        // `None` while the powered-diode / double-slab
        // / piston-arm aliases cross with their
        // consistent property. All paths now share
        // `LIT_NAME_SPLIT`; never a `lit_` prefix
        // guess (`lit_pumpkin` is the jack o'lantern).
        let r = registry();
        let rev = |key: &str| r.horizon_block_state_to_bedrock(
            &HorizonBlockState::parse(key).unwrap());
        assert_eq!(LIT_NAME_SPLIT.len(), 8);
        // (Java id, unlit Bedrock name, lit Bedrock
        // name, name-only canonical Bedrock name). The
        // plain spelling is canonical either way: the
        // unlit form for furnace/lamp/ore, the lit
        // form for the redstone torch.
        for (java, unlit, lit_name, canonical) in [
            ("furnace", "furnace", "lit_furnace", "furnace"),
            ("blast_furnace", "blast_furnace",
                "lit_blast_furnace", "blast_furnace"),
            ("smoker", "smoker", "lit_smoker", "smoker"),
            ("redstone_lamp", "redstone_lamp",
                "lit_redstone_lamp", "redstone_lamp"),
            ("redstone_ore", "redstone_ore",
                "lit_redstone_ore", "redstone_ore"),
            ("deepslate_redstone_ore", "deepslate_redstone_ore",
                "lit_deepslate_redstone_ore",
                "deepslate_redstone_ore"),
            ("redstone_torch", "unlit_redstone_torch",
                "redstone_torch", "redstone_torch"),
            ("redstone_wall_torch", "unlit_redstone_torch",
                "redstone_torch", "redstone_torch"),
        ] {
            let full = format!("minecraft:{java}");
            assert_eq!(r.horizon_block_to_bedrock(&full).as_deref(),
                Some(format!("minecraft:{canonical}").as_str()),
                "{full} name");
            assert_eq!(rev(&full).unwrap().name,
                format!("minecraft:{canonical}"), "{full} bare");
            for (lit, bedrock) in
                [("true", lit_name), ("false", unlit)] {
                // The wall form needs its facing to
                // round-trip as a wall torch; the bare
                // form's top lean is pinned elsewhere.
                let key = if java == "redstone_wall_torch" {
                    format!("{full}[facing=east,lit={lit}]")
                } else {
                    format!("{full}[lit={lit}]")
                };
                let b = rev(&key).unwrap();
                assert_eq!(b.name, format!("minecraft:{bedrock}"),
                    "{key}");
                let back = r.bedrock_runtime_to_horizon(
                    b.runtime_id).unwrap();
                assert_eq!(back.name, full, "{key} round-trip name");
                assert_eq!(back.get("lit"), Some(lit),
                    "{key} round-trip lit");
            }
            assert!(rev(&format!("{full}[lit=banana]")).is_none(),
                "{full} lit=banana");
        }
        // Registered alias spellings: bare and with a
        // consistent `lit` they cross as themselves, a
        // contradicting `lit` is strict `None`, never
        // silently dropped or flipped.
        for (alias, java, carried) in [
            ("lit_furnace", "furnace", "true"),
            ("lit_blast_furnace", "blast_furnace", "true"),
            ("lit_smoker", "smoker", "true"),
            ("lit_redstone_lamp", "redstone_lamp", "true"),
            ("lit_redstone_ore", "redstone_ore", "true"),
            ("lit_deepslate_redstone_ore",
                "deepslate_redstone_ore", "true"),
            ("unlit_redstone_torch", "redstone_torch", "false"),
        ] {
            let full = format!("minecraft:{alias}");
            let opposite = if carried == "true" {
                "false" } else { "true" };
            assert_eq!(r.horizon_block_to_bedrock(&full).as_deref(),
                Some(full.as_str()), "{full} name");
            assert_eq!(rev(&full).unwrap().name, full,
                "{full} bare");
            assert_eq!(rev(&format!("{full}[lit={carried}]"))
                .unwrap().name, full, "{full} consistent lit");
            assert!(rev(&format!("{full}[lit={opposite}]"))
                .is_none(), "{full} contradicting lit");
            assert!(rev(&format!("{full}[lit=banana]")).is_none(),
                "{full} lit=banana");
            assert_eq!(r.bedrock_block_to_horizon(&full).as_deref(),
                Some(format!("minecraft:{java}").as_str()),
                "{full} forward name");
            let h = r.bedrock_block_state_to_horizon(&full, &[])
                .unwrap();
            assert_eq!(h.name, format!("minecraft:{java}"),
                "{full} forward state name");
            assert_eq!(h.get("lit"), Some(carried),
                "{full} forward lit");
            assert_eq!(r.horizon_item_to_bedrock(&full).as_deref(),
                Some(full.as_str()), "{full} item");
            assert_eq!(r.bedrock_item_to_horizon(&full).as_deref(),
                Some(format!("minecraft:{java}").as_str()),
                "{full} forward item");
        }
        // `lit_pumpkin` is not in the table: it is the
        // jack o'lantern and carries no `lit` property
        // on either spelling.
        assert_eq!(r.bedrock_block_to_horizon(
            "minecraft:lit_pumpkin").as_deref(),
            Some("minecraft:jack_o_lantern"));
        assert_eq!(rev("minecraft:jack_o_lantern").unwrap().name,
            "minecraft:lit_pumpkin");
        for bad in ["minecraft:lit_pumpkin[lit=true]",
                    "minecraft:lit_pumpkin[lit=false]",
                    "minecraft:jack_o_lantern[lit=true]"] {
            assert!(rev(bad).is_none(), "{bad}");
        }
        // Hybrids (neither Java ids nor registered
        // Bedrock aliases), invented and
        // foreign-namespace spellings are None, name
        // and state alike -- an explicit `lit` does
        // not rescue a non-listed id.
        for bad in ["minecraft:unlit_furnace",
                    "minecraft:unlit_redstone_lamp",
                    "minecraft:lit_redstone_wall_torch",
                    "minecraft:lit_stone",
                    "minecraft:lit_does_not_exist",
                    "foo:furnace",
                    "foo:lit_furnace"] {
            assert_eq!(r.horizon_block_to_bedrock(bad), None,
                "{bad} name");
            assert!(rev(bad).is_none(), "{bad} state");
            assert!(rev(&format!("{bad}[lit=true]")).is_none(),
                "{bad} state lit=true");
            assert!(rev(&format!("{bad}[lit=false]")).is_none(),
                "{bad} state lit=false");
        }
    }
    #[test]
    fn bh_registry_daylight_detector_inverted_exact_pair() {
        // Exact-pair audit: Java carries `inverted` as
        // a property, Bedrock as a name split
        // (`daylight_detector` /
        // `daylight_detector_inverted`, both registered
        // in `data/` with `redstone_signal` 0..=15).
        // Name and state resolution already crossed
        // both ways, but representability refused
        // `inverted` on the registered alias spelling
        // outright, so a consistent
        // `daylight_detector_inverted[inverted=true]`
        // was strict `None` while the lit / powered-
        // diode / double-slab / piston-arm aliases
        // cross with their consistent property. All
        // paths now share `inverted_carried_by_name`;
        // never an `_inverted` suffix guess.
        let r = registry();
        let iv = |k: &str, v: i64| (k.to_string(), StateValue::Int(v));
        let rev = |key: &str| r.horizon_block_state_to_bedrock(
            &HorizonBlockState::parse(key).unwrap());
        assert_eq!(inverted_carried_by_name("daylight_detector"),
            Some(false));
        assert_eq!(inverted_carried_by_name(
            "daylight_detector_inverted"), Some(true));
        assert_eq!(inverted_carried_by_name(
            "inverted_daylight_detector"), None);
        // Name-only: the Java id canonicalises to the
        // plain (un-inverted) Bedrock form; the
        // registered alias crosses identity-style, and
        // both Bedrock forms forward to the Java id.
        assert_eq!(r.horizon_block_to_bedrock(
            "minecraft:daylight_detector").as_deref(),
            Some("minecraft:daylight_detector"));
        assert_eq!(r.horizon_block_to_bedrock(
            "minecraft:daylight_detector_inverted").as_deref(),
            Some("minecraft:daylight_detector_inverted"));
        for bedrock in ["minecraft:daylight_detector",
                        "minecraft:daylight_detector_inverted"] {
            assert_eq!(r.bedrock_block_to_horizon(bedrock).as_deref(),
                Some("minecraft:daylight_detector"), "{bedrock} name");
            assert_eq!(r.bedrock_item_to_horizon(bedrock).as_deref(),
                Some("minecraft:daylight_detector"), "{bedrock} item");
            assert_eq!(r.horizon_item_to_bedrock(bedrock).as_deref(),
                Some(bedrock), "{bedrock} item back");
            assert_eq!(r.horizon_item_to_bedrock_aux(bedrock),
                Some((bedrock.to_string(), 0)), "{bedrock} item aux");
            assert_eq!(r.bedrock_item_aux_to_horizon(bedrock, 0)
                .as_deref(), Some("minecraft:daylight_detector"),
                "{bedrock} aux 0");
            assert_eq!(r.bedrock_item_aux_to_horizon(bedrock, 1),
                None, "{bedrock} aux 1");
        }
        // Java state: bare default-fills the plain
        // form at power 0; an explicit `inverted`
        // picks the Bedrock name carrying it, `power`
        // riding `redstone_signal` both ways.
        let b = rev("minecraft:daylight_detector").unwrap();
        assert_eq!(b.name, "minecraft:daylight_detector");
        assert!(b.states.contains(&iv("redstone_signal", 0)));
        for (inverted, bedrock) in
            [("false", "minecraft:daylight_detector"),
             ("true", "minecraft:daylight_detector_inverted")] {
            for power in [0, 9, 15] {
                let key = format!(
                    "minecraft:daylight_detector[inverted={inverted},power={power}]");
                let b = rev(&key).unwrap();
                assert_eq!(b.name, bedrock, "{key}");
                assert!(b.states.contains(
                    &iv("redstone_signal", power)), "{key}");
                let back = r.bedrock_runtime_to_horizon(
                    b.runtime_id).unwrap();
                assert_eq!(back.to_key(), key, "{key} round-trip");
            }
            let h = r.bedrock_block_state_to_horizon(bedrock,
                &[iv("redstone_signal", 9)]).unwrap();
            assert_eq!(h.to_key(), format!(
                "minecraft:daylight_detector[inverted={inverted},power=9]"),
                "{bedrock} forward");
        }
        assert!(rev("minecraft:daylight_detector[inverted=banana]")
            .is_none());
        assert!(rev("minecraft:daylight_detector[power=16]").is_none());
        assert!(HorizonBlockState::parse(
            "minecraft:daylight_detector[power=-1]").is_none());
        // Registered alias spelling: bare and with a
        // consistent `inverted` it crosses as itself
        // (power included); a contradicting
        // `inverted=false` is strict `None`, never
        // silently dropped or flipped onto the plain
        // form, and a malformed value likewise.
        let alias = "minecraft:daylight_detector_inverted";
        assert_eq!(rev(alias).unwrap().name, alias);
        let b = rev(&format!("{alias}[inverted=true,power=9]"))
            .unwrap();
        assert_eq!(b.name, alias);
        assert!(b.states.contains(&iv("redstone_signal", 9)));
        assert_eq!(r.bedrock_runtime_to_horizon(b.runtime_id)
            .unwrap().to_key(),
            "minecraft:daylight_detector[inverted=true,power=9]");
        for bad in [format!("{alias}[inverted=false]"),
                    format!("{alias}[inverted=false,power=9]"),
                    format!("{alias}[inverted=banana]"),
                    format!("{alias}[inverted=true,power=16]")] {
            assert!(rev(&bad).is_none(), "{bad}");
        }
        // `inverted` belongs to the exact pair alone.
        for bad in ["minecraft:stone[inverted=true]",
                    "minecraft:stone[inverted=false]",
                    "minecraft:redstone_lamp[inverted=true]"] {
            assert!(rev(bad).is_none(), "{bad}");
        }
        // Hybrids (neither Java ids nor registered
        // Bedrock aliases), invented and
        // foreign-namespace spellings are None, name
        // and state alike -- an explicit `inverted`
        // does not rescue a non-listed id.
        for bad in ["minecraft:inverted_daylight_detector",
                    "minecraft:daylight_detector_inverted_inverted",
                    "minecraft:daylight_detector_inverted_detector",
                    "minecraft:does_not_exist_inverted",
                    "foo:daylight_detector",
                    "foo:daylight_detector_inverted"] {
            assert_eq!(r.horizon_block_to_bedrock(bad), None,
                "{bad} name");
            assert!(rev(bad).is_none(), "{bad} state");
            assert!(rev(&format!("{bad}[inverted=true]")).is_none(),
                "{bad} state inverted=true");
            assert!(rev(&format!("{bad}[inverted=false]")).is_none(),
                "{bad} state inverted=false");
        }
    }
    #[test]
    fn bh_registry_light_block_level_exact_list() {
        // Exact-list audit: Java carries `level` as a
        // property, Bedrock as a name split
        // (`light_block_0`..=`light_block_15`, all
        // sixteen registered in `data/` with no state
        // keys; the bare `light_block` is the item
        // form only). Name and state resolution
        // already crossed both ways, but
        // representability refused `level` on the
        // registered alias spellings outright, so a
        // consistent `light_block_5[level=5]` was
        // strict `None` while the lit / daylight /
        // diode / double-slab / piston-arm aliases
        // cross with their consistent property, and
        // the forward direction stripped a
        // `light_block_` prefix instead of consulting
        // the exact list. All paths now share
        // `light_level_carried_by_name`; never a
        // prefix guess.
        let r = registry();
        let rev = |key: &str| r.horizon_block_state_to_bedrock(
            &HorizonBlockState::parse(key).unwrap());
        assert_eq!(light_level_carried_by_name("light_block_0"),
            Some(0));
        assert_eq!(light_level_carried_by_name("light_block_15"),
            Some(15));
        assert_eq!(light_level_carried_by_name("light_block_16"),
            None);
        assert_eq!(light_level_carried_by_name("light_block_05"),
            None);
        assert_eq!(light_level_carried_by_name("light_block"),
            None);
        assert_eq!(light_level_carried_by_name("light"), None);
        // Name-only: the Java id has no level and
        // stays `None` (the state API picks the
        // name); every registered alias crosses
        // identity-style and forwards to the Java id,
        // item paths included (the bare item form
        // `light_block` is the Java item's Bedrock
        // spelling).
        assert_eq!(r.horizon_block_to_bedrock(
            "minecraft:light"), None);
        assert_eq!(r.bedrock_block_to_horizon(
            "minecraft:light"), None);
        assert_eq!(r.bedrock_block_to_horizon(
            "minecraft:light_block"), None);
        assert_eq!(r.horizon_block_to_bedrock(
            "minecraft:light_block"), None);
        assert_eq!(r.bedrock_item_to_horizon(
            "minecraft:light_block").as_deref(),
            Some("minecraft:light"));
        assert_eq!(r.horizon_item_to_bedrock(
            "minecraft:light").as_deref(),
            Some("minecraft:light_block"));
        assert_eq!(r.horizon_item_to_bedrock_aux(
            "minecraft:light"),
            Some(("minecraft:light_block".to_string(), 0)));
        assert_eq!(r.bedrock_item_aux_to_horizon(
            "minecraft:light_block", 0).as_deref(),
            Some("minecraft:light"));
        assert_eq!(r.bedrock_item_aux_to_horizon(
            "minecraft:light_block", 1), None);
        for level in 0..=15 {
            let bedrock = format!("minecraft:light_block_{level}");
            assert_eq!(light_level_carried_by_name(
                &format!("light_block_{level}")), Some(level));
            assert_eq!(r.horizon_block_to_bedrock(&bedrock)
                .as_deref(), Some(bedrock.as_str()),
                "{bedrock} name");
            assert_eq!(r.bedrock_block_to_horizon(&bedrock)
                .as_deref(), Some("minecraft:light"),
                "{bedrock} forward name");
            assert_eq!(r.bedrock_item_to_horizon(&bedrock)
                .as_deref(), Some("minecraft:light"),
                "{bedrock} item");
            assert_eq!(r.horizon_item_to_bedrock(&bedrock)
                .as_deref(), Some(bedrock.as_str()),
                "{bedrock} item back");
            assert_eq!(r.horizon_item_to_bedrock_aux(&bedrock),
                Some((bedrock.clone(), 0)),
                "{bedrock} item aux");
            assert_eq!(r.bedrock_item_aux_to_horizon(&bedrock, 0)
                .as_deref(), Some("minecraft:light"),
                "{bedrock} aux 0");
            assert_eq!(r.bedrock_item_aux_to_horizon(&bedrock, 1),
                None, "{bedrock} aux 1");
            // Java state: an explicit `level` picks
            // the Bedrock name carrying it, and the
            // forward direction emits it back.
            let key = format!("minecraft:light[level={level}]");
            let b = rev(&key).unwrap();
            assert_eq!(b.name, bedrock, "{key}");
            assert!(b.states.is_empty(), "{key} states");
            assert_eq!(r.bedrock_runtime_to_horizon(b.runtime_id)
                .unwrap().to_key(), key, "{key} round-trip");
            let h = r.bedrock_block_state_to_horizon(
                &bedrock, &[]).unwrap();
            assert_eq!(h.to_key(), key, "{bedrock} forward");
            // Registered alias spelling: bare and
            // with a consistent `level` it crosses as
            // itself; a contradicting `level` is
            // strict `None`, never silently dropped
            // or renamed onto the name carrying it.
            assert_eq!(rev(&bedrock).unwrap().name, bedrock,
                "{bedrock} bare alias");
            let b = rev(&format!("{bedrock}[level={level}]"))
                .unwrap();
            assert_eq!(b.name, bedrock,
                "{bedrock} consistent level");
            assert_eq!(r.bedrock_runtime_to_horizon(b.runtime_id)
                .unwrap().to_key(), key,
                "{bedrock} alias round-trip");
            let wrong = (level + 1) % 16;
            assert!(rev(&format!("{bedrock}[level={wrong}]"))
                .is_none(), "{bedrock} level={wrong}");
        }
        // `waterlogged` is the documented Java-only
        // drop on the Java id and the alias alike; a
        // missing, malformed or out-of-range `level`
        // on the Java id is strict `None`, never a
        // default-filled guess.
        assert_eq!(rev(
            "minecraft:light[level=7,waterlogged=true]")
            .unwrap().name, "minecraft:light_block_7");
        assert_eq!(rev(
            "minecraft:light_block_7[level=7,waterlogged=false]")
            .unwrap().name, "minecraft:light_block_7");
        for bad in ["minecraft:light",
                    "minecraft:light[waterlogged=false]",
                    "minecraft:light[level=banana]",
                    "minecraft:light[level=16]",
                    "minecraft:light_block_7[level=banana]",
                    "minecraft:light_block_7[level=16]",
                    "minecraft:light_block_7[level=6,waterlogged=false]"] {
            assert!(rev(bad).is_none(), "{bad}");
        }
        assert!(HorizonBlockState::parse(
            "minecraft:light[level=-1]").is_none());
        // `level` on a block with no level family
        // stays strict `None`.
        for bad in ["minecraft:stone[level=5]",
                    "minecraft:redstone_lamp[level=5]"] {
            assert!(rev(bad).is_none(), "{bad}");
        }
        // Hybrids (neither Java ids nor registered
        // Bedrock aliases), invented and
        // foreign-namespace spellings are None, name
        // and state alike -- an explicit `level`
        // does not rescue a non-listed id.
        for bad in ["minecraft:light_block_16",
                    "minecraft:light_block_99",
                    "minecraft:light_block_05",
                    "minecraft:light_block_banana",
                    "minecraft:light_block_",
                    "foo:light",
                    "foo:light_block_5"] {
            assert_eq!(r.horizon_block_to_bedrock(bad), None,
                "{bad} name");
            assert!(rev(bad).is_none(), "{bad} state");
            assert!(rev(&format!("{bad}[level=5]")).is_none(),
                "{bad} state level=5");
            assert!(rev(&format!("{bad}[level=16]")).is_none(),
                "{bad} state level=16");
        }
    }
    #[test]
    fn bh_registry_double_slab_exact_list_name_and_state() {
        // Exact-list audit: Java carries slab
        // doubleness as `type=double`, Bedrock as a
        // name split (62 registered double forms in
        // `data/`, copper mid-name `double_` and
        // `normal_stone_double_slab` included). The
        // suffix rule was restated in five places
        // (name rename, forward `type`, reverse
        // construction, alias contradiction,
        // creative never-shown) plus a `_slab`
        // suffix in representability; all paths now
        // share `double_slab_java`, never a suffix
        // guess, so a hybrid cannot inherit slab
        // behaviour it was never audited for.
        let r = registry();
        let rev = |key: &str| r.horizon_block_state_to_bedrock(
            &HorizonBlockState::parse(key).unwrap());
        let double_slabs: Vec<(&str, &str)> = r.block_order.iter()
            .map(|name| short_id(name))
            .filter_map(|bedrock| double_slab_java(bedrock)
                .map(|java| (bedrock, java)))
            .collect();
        assert_eq!(double_slabs.len(), 62,
            "double slab count");
        assert_eq!(double_slab_java("oak_double_slab"),
            Some("oak_slab"));
        assert_eq!(double_slab_java(
            "waxed_exposed_double_cut_copper_slab"),
            Some("waxed_exposed_cut_copper_slab"));
        assert_eq!(double_slab_java(
            "normal_stone_double_slab"), Some("stone_slab"));
        assert_eq!(double_slab_java("oak_slab"), None);
        assert_eq!(r.double_slab_bedrock("stone_slab").as_deref(),
            Some("normal_stone_double_slab"));
        assert_eq!(r.double_slab_bedrock("normal_stone_slab").as_deref(),
            Some("normal_stone_double_slab"));
        assert_eq!(r.double_slab_bedrock("oak_double_slab").as_deref(),
            None);
        for (bedrock, java) in double_slabs {
            let bfull = format!("minecraft:{bedrock}");
            let jfull = format!("minecraft:{java}");
            // Name and item paths, both ways: the
            // double form forwards to the Java slab,
            // the Java slab name-resolves to its
            // single Bedrock form, and the double
            // alias spelling crosses identity-style.
            assert_eq!(r.bedrock_block_to_horizon(&bfull)
                .as_deref(), Some(jfull.as_str()),
                "{bedrock} forward name");
            assert_eq!(r.bedrock_item_to_horizon(&bfull)
                .as_deref(), Some(jfull.as_str()),
                "{bedrock} forward item");
            assert_eq!(r.horizon_block_to_bedrock(&bfull)
                .as_deref(), Some(bfull.as_str()),
                "{bedrock} alias name");
            assert_eq!(r.horizon_item_to_bedrock(&bfull)
                .as_deref(), Some(bfull.as_str()),
                "{bedrock} alias item");
            let single = r.horizon_block_to_bedrock(&jfull)
                .unwrap();
            assert_ne!(single, bfull, "{java} single");
            // State: `type=double` on the Java id
            // picks the exact double form and
            // round-trips; the alias bare and with a
            // consistent `type=double` crosses as
            // itself; a contradicting type is strict
            // `None`, never silently dropped.
            let key = format!("{jfull}[type=double]");
            let b = rev(&key).unwrap();
            assert_eq!(b.name, bfull, "{key}");
            assert_eq!(r.bedrock_runtime_to_horizon(
                b.runtime_id).unwrap().to_key(), key,
                "{key} round-trip");
            let h = r.bedrock_block_state_to_horizon(
                &bfull, &[]).unwrap();
            assert_eq!(h.to_key(), key, "{bedrock} forward");
            assert_eq!(rev(&bfull).unwrap().name, bfull,
                "{bedrock} bare alias");
            assert_eq!(rev(&format!("{bfull}[type=double]"))
                .unwrap().name, bfull,
                "{bedrock} consistent type");
            for bad_type in ["top", "bottom"] {
                assert!(rev(&format!(
                    "{bfull}[type={bad_type}]")).is_none(),
                    "{bedrock} type={bad_type}");
            }
            // Single forms carry top/bottom, and the
            // double form is never a creative entry
            // (the menu shows the slab).
            for t in ["top", "bottom"] {
                let b = rev(&format!("{jfull}[type={t}]"))
                    .unwrap();
                assert_eq!(b.name, single, "{java} type={t}");
                assert_eq!(r.bedrock_runtime_to_horizon(
                    b.runtime_id).unwrap().to_key(),
                    format!("{jfull}[type={t}]"),
                    "{java} type={t} round-trip");
            }
            assert!(!r.creative_entry_is_tidy(&bfull, None),
                "{bedrock} creative");
        }
        // The registered single alias crosses with
        // its type exactly as the Java id does.
        assert_eq!(rev("minecraft:normal_stone_slab[type=double]")
            .unwrap().name, "minecraft:normal_stone_double_slab");
        assert_eq!(rev("minecraft:normal_stone_slab[type=top]")
            .unwrap().name, "minecraft:normal_stone_slab");
        // `waterlogged` is the documented Java-only
        // drop on the Java id and the alias alike; a
        // malformed `type` is strict `None`.
        assert_eq!(rev(
            "minecraft:oak_slab[type=double,waterlogged=true]")
            .unwrap().name, "minecraft:oak_double_slab");
        assert_eq!(rev(
            "minecraft:oak_double_slab[type=double,waterlogged=false]")
            .unwrap().name, "minecraft:oak_double_slab");
        for bad in ["minecraft:oak_slab[type=banana]",
                    "minecraft:oak_double_slab[type=banana]",
                    "minecraft:stone[type=double]"] {
            assert!(rev(bad).is_none(), "{bad}");
        }
        // Hybrids, invented, legacy aux and
        // foreign-namespace spellings are None,
        // name and state alike -- an explicit
        // `type=double` does not rescue a
        // non-listed id.
        for bad in ["minecraft:does_not_exist_double_slab",
                    "minecraft:does_not_exist_slab",
                    "minecraft:oak_double_double_slab",
                    "minecraft:double_oak_slab",
                    "minecraft:wooden_slab",
                    "minecraft:double_stone_block_slab",
                    "minecraft:stone_block_slab",
                    "foo:oak_slab",
                    "foo:oak_double_slab"] {
            assert!(rev(&format!("{bad}[type=double]"))
                .is_none(), "{bad} state double");
            assert!(rev(&format!("{bad}[type=top]"))
                .is_none(), "{bad} state top");
        }
        for bad in ["minecraft:does_not_exist_double_slab",
                    "minecraft:does_not_exist_slab",
                    "minecraft:oak_double_double_slab",
                    "foo:oak_double_slab"] {
            assert_eq!(r.horizon_block_to_bedrock(bad), None,
                "{bad} name");
            assert!(rev(bad).is_none(), "{bad} state");
        }
    }

    #[test]
    fn bh_registry_bamboo_age_thickness_not_conflated() {
        // Java bamboo: `age` is stalk thickness
        // (0 thin / 1 thick), `stage` is growth
        // (Bedrock `age_bit`), `leaves` is leaf size.
        // The two bits are independent: thick/stage=0
        // and thin/stage=1 must not collapse. All
        // 2 x 2 x 3 canonical states, both ways.
        let r = registry();
        let rev = |key: &str| r.horizon_block_state_to_bedrock(
            &HorizonBlockState::parse(key).unwrap());
        let state_val = |b: &BedrockBlockState, k: &str| {
            b.states.iter().find(|(x, _)| x == k)
                .map(|(_, v)| v.clone())
        };
        let mut indices = Vec::new();
        let mut runtimes = Vec::new();
        let mut keys = Vec::new();
        for (thickness, age) in [("thin", "0"), ("thick", "1")] {
            for age_bit in [0i64, 1] {
                for (leaf, leaves) in [("no_leaves", "none"),
                    ("small_leaves", "small"),
                    ("large_leaves", "large")] {
                    let plain = vec![
                        ("age_bit".to_string(),
                            StateValue::Int(age_bit)),
                        ("bamboo_leaf_size".to_string(),
                            StateValue::Str(leaf.into())),
                        ("bamboo_stalk_thickness".to_string(),
                            StateValue::Str(thickness.into())),
                    ];
                    let h = r.bedrock_block_state_to_horizon(
                        "minecraft:bamboo", &plain)
                        .unwrap_or_else(|| panic!(
                            "{thickness} age_bit={age_bit} {leaf}"));
                    assert_eq!(h.name, "minecraft:bamboo");
                    assert_eq!(h.props.len(), 3, "{}", h.to_key());
                    assert_eq!(h.get("age"), Some(age),
                        "{thickness} age_bit={age_bit}");
                    assert_eq!(h.get("stage"),
                        Some(age_bit.to_string().as_str()),
                        "{thickness} age_bit={age_bit}");
                    assert_eq!(h.get("leaves"), Some(leaves));
                    keys.push(h.to_key());
                    // Reverse from the Java spelling, not
                    // only via the forward result.
                    let java = format!("minecraft:bamboo\
                        [age={age},leaves={leaves},\
                        stage={age_bit}]");
                    for b in [r.horizon_block_state_to_bedrock(&h),
                              rev(&java)] {
                        let b = b.unwrap_or_else(||
                            panic!("{java}"));
                        assert_eq!(b.name, "minecraft:bamboo");
                        assert_eq!(b.states.len(), 3);
                        assert_eq!(state_val(&b, "age_bit"),
                            Some(StateValue::Int(age_bit)),
                            "{java}");
                        assert_eq!(state_val(&b,
                            "bamboo_stalk_thickness"),
                            Some(StateValue::Str(
                                thickness.into())), "{java}");
                        assert_eq!(state_val(&b,
                            "bamboo_leaf_size"),
                            Some(StateValue::Str(leaf.into())),
                            "{java}");
                        // Strict runtime, not the lenient
                        // `runtime_id` default fallback:
                        // age=thickness and stage=age_bit
                        // must land on this exact hash.
                        assert_eq!(r.runtime_id_strict(
                            "minecraft:bamboo", &plain),
                            Some(b.runtime_id), "{java}");
                        assert_eq!(r.state_index(
                            "minecraft:bamboo", &plain),
                            Some(b.index), "{java}");
                        indices.push(b.index);
                        runtimes.push(b.runtime_id);
                    }
                }
            }
        }
        indices.sort_unstable();
        indices.dedup();
        assert_eq!(indices.len(), 12);
        runtimes.sort_unstable();
        runtimes.dedup();
        assert_eq!(runtimes.len(), 12,
            "12 bamboo states, 12 runtime hashes");
        // Exhaustive, not just sampled: the 12 indices
        // are all of bamboo's states and the 12 strict
        // runtime hashes are all of its hashes.
        assert_eq!(indices, (0..12).collect::<Vec<_>>());
        let def = r.block("minecraft:bamboo").unwrap();
        assert_eq!(def.states.len(), 12);
        assert_eq!(def.hashes.len(), 12);
        let mut def_hashes = def.hashes.clone();
        def_hashes.sort_unstable();
        def_hashes.dedup();
        assert_eq!(def_hashes, runtimes);
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), 12);
        // Partial states: each property moves only its
        // own Bedrock key; the rest default-fill
        // (thin / age_bit=0 / no_leaves).
        for (java, thickness, age_bit, leaf) in [
            ("minecraft:bamboo[age=1]", "thick", 0, "no_leaves"),
            ("minecraft:bamboo[age=0]", "thin", 0, "no_leaves"),
            ("minecraft:bamboo[stage=1]", "thin", 1, "no_leaves"),
            ("minecraft:bamboo[stage=0]", "thin", 0, "no_leaves"),
            ("minecraft:bamboo[leaves=large]",
                "thin", 0, "large_leaves"),
        ] {
            let b = rev(java).unwrap_or_else(|| panic!("{java}"));
            assert_eq!(state_val(&b, "bamboo_stalk_thickness"),
                Some(StateValue::Str(thickness.into())), "{java}");
            assert_eq!(state_val(&b, "age_bit"),
                Some(StateValue::Int(age_bit)), "{java}");
            assert_eq!(state_val(&b, "bamboo_leaf_size"),
                Some(StateValue::Str(leaf.into())), "{java}");
        }
        let h = r.bedrock_block_state_to_horizon(
            "minecraft:bamboo",
            &[("bamboo_stalk_thickness".to_string(),
               StateValue::Str("thick".into()))]).unwrap();
        assert_eq!((h.get("age"), h.get("stage"), h.get("leaves")),
            (Some("1"), Some("0"), Some("none")));
        let h = r.bedrock_block_state_to_horizon(
            "minecraft:bamboo",
            &[("age_bit".to_string(), StateValue::Int(1))])
            .unwrap();
        assert_eq!((h.get("age"), h.get("stage"), h.get("leaves")),
            (Some("0"), Some("1"), Some("none")));
        // Out-of-range / unrepresentable values are
        // strict None, never coerced onto the other
        // bit: `thickness` is dripstone-only (Java
        // bamboo thickness is `age`), `age_bit` is
        // the Bedrock spelling, the sapling carries
        // `stage` only (no thickness/leaves), and a
        // foreign namespace or duplicated property
        // never resolves. Negative values fail
        // `parse` itself (values are `[a-z0-9_]`), so
        // assert parse-or-translate is None rather
        // than unwrapping the parse.
        for bad in ["minecraft:bamboo[age=2]",
                    "minecraft:bamboo[age=-1]",
                    "minecraft:bamboo[age=true]",
                    "minecraft:bamboo[stage=2]",
                    "minecraft:bamboo[stage=-1]",
                    "minecraft:bamboo[stage=true]",
                    "minecraft:bamboo[leaves=huge]",
                    "minecraft:bamboo[thickness=thick]",
                    "minecraft:bamboo[age_bit=1]",
                    "minecraft:bamboo[age=1,age=0]",
                    "minecraft:bamboo_sapling[age=1]",
                    "minecraft:bamboo_sapling[leaves=large]",
                    "foo:bamboo[age=1]"] {
            assert!(HorizonBlockState::parse(bad)
                .and_then(|st| r
                    .horizon_block_state_to_bedrock(&st))
                .is_none(), "{bad}");
        }
        // Sapling: `stage` alone crosses to `age_bit`
        // both ways; no `age`/`leaves` is invented.
        let b = rev("minecraft:bamboo_sapling[stage=1]")
            .unwrap();
        assert_eq!(b.name, "minecraft:bamboo_sapling");
        assert_eq!(b.states.len(), 1);
        assert_eq!(state_val(&b, "age_bit"),
            Some(StateValue::Int(1)));
        let h = r.bedrock_block_state_to_horizon(
            "minecraft:bamboo_sapling",
            &[("age_bit".to_string(), StateValue::Int(1))])
            .unwrap();
        assert_eq!(h.name, "minecraft:bamboo_sapling");
        assert_eq!(h.props.len(), 1, "{}", h.to_key());
        assert_eq!(h.get("stage"), Some("1"));
        // Forward strictness: a non-canonical Bedrock
        // override set is None, never default-filled
        // onto thin/stage=0 -- bad thickness value,
        // duplicated thickness, the Java `age`
        // spelling on the Bedrock side, age_bit=2.
        for plain in [
            vec![("bamboo_stalk_thickness".to_string(),
                  StateValue::Str("huge".into()))],
            vec![("bamboo_stalk_thickness".to_string(),
                  StateValue::Str("thick".into())),
                 ("bamboo_stalk_thickness".to_string(),
                  StateValue::Str("thin".into()))],
            vec![("age".to_string(), StateValue::Int(1))],
            vec![("age_bit".to_string(), StateValue::Int(2))],
        ] {
            assert!(r.bedrock_block_state_to_horizon(
                "minecraft:bamboo", &plain).is_none(),
                "{plain:?}");
        }
        // Strict runtime pins: bare/default is thin
        // (age=0) + stage=0 + no_leaves, and the two
        // bits hash differently (thick/stage=0 is not
        // thin/stage=1). Type-mismatched or invented
        // Bedrock keys are None under
        // `runtime_id_strict`, never the lenient
        // default hash.
        let bare = rev("minecraft:bamboo").unwrap();
        assert_eq!(state_val(&bare, "bamboo_stalk_thickness"),
            Some(StateValue::Str("thin".into())));
        assert_eq!(state_val(&bare, "age_bit"),
            Some(StateValue::Int(0)));
        assert_eq!(state_val(&bare, "bamboo_leaf_size"),
            Some(StateValue::Str("no_leaves".into())));
        assert_eq!(r.runtime_id_strict("minecraft:bamboo", &[]),
            Some(bare.runtime_id));
        let h = r.bedrock_block_state_to_horizon(
            "minecraft:bamboo", &[]).unwrap();
        assert_eq!((h.get("age"), h.get("stage"), h.get("leaves")),
            (Some("0"), Some("0"), Some("none")));
        let thick = rev("minecraft:bamboo[age=1]").unwrap();
        let staged = rev("minecraft:bamboo[stage=1]").unwrap();
        assert_ne!(thick.runtime_id, staged.runtime_id);
        assert_ne!(thick.runtime_id, bare.runtime_id);
        assert_ne!(staged.runtime_id, bare.runtime_id);
        for plain in [
            vec![("bamboo_stalk_thickness".to_string(),
                  StateValue::Int(1))],
            vec![("bamboo_stalk_thickness".to_string(),
                  StateValue::Str("1".into()))],
            vec![("age_bit".to_string(),
                  StateValue::Str("1".into()))],
            vec![("bamboo_leaf_size".to_string(),
                  StateValue::Int(0))],
            vec![("bamboo_leaf_size".to_string(),
                  StateValue::Str("huge".into()))],
            vec![("age".to_string(), StateValue::Int(1))],
            vec![("stage".to_string(), StateValue::Int(1))],
            vec![("age_bit".to_string(), StateValue::Int(2))],
            vec![("age_bit".to_string(), StateValue::Int(-1))],
            vec![("bamboo_stalk_thickness".to_string(),
                  StateValue::Str("huge".into()))],
            // Java leaf spellings are not Bedrock values.
            vec![("bamboo_leaf_size".to_string(),
                  StateValue::Str("none".into()))],
            vec![("bamboo_leaf_size".to_string(),
                  StateValue::Str("small".into()))],
            vec![("bamboo_leaf_size".to_string(),
                  StateValue::Str("large".into()))],
            // Duplicated key: strict None, not last-wins.
            vec![("bamboo_stalk_thickness".to_string(),
                  StateValue::Str("thick".into())),
                 ("bamboo_stalk_thickness".to_string(),
                  StateValue::Str("thin".into()))],
            // One type flipped in an otherwise canonical
            // full set (thick/stage=1/large) is still
            // strict None, never snapped to that state.
            vec![("age_bit".to_string(),
                  StateValue::Str("1".into())),
                 ("bamboo_stalk_thickness".to_string(),
                  StateValue::Str("thick".into())),
                 ("bamboo_leaf_size".to_string(),
                  StateValue::Str("large_leaves".into()))],
            vec![("age_bit".to_string(), StateValue::Int(1)),
                 ("bamboo_stalk_thickness".to_string(),
                  StateValue::Int(1)),
                 ("bamboo_leaf_size".to_string(),
                  StateValue::Str("large_leaves".into()))],
            vec![("age_bit".to_string(), StateValue::Int(1)),
                 ("bamboo_stalk_thickness".to_string(),
                  StateValue::Str("thick".into())),
                 ("bamboo_leaf_size".to_string(),
                  StateValue::Int(2))],
        ] {
            assert_eq!(r.runtime_id_strict(
                "minecraft:bamboo", &plain), None, "{plain:?}");
            assert_eq!(r.state_index(
                "minecraft:bamboo", &plain), None, "{plain:?}");
            // Contrast pin: lenient `runtime_id` alone
            // falls back to the bare/default hash here;
            // strict must never be that fallback.
            assert_eq!(r.runtime_id(
                "minecraft:bamboo", &plain),
                bare.runtime_id, "{plain:?}");
        }
        for plain in [
            vec![("bamboo_stalk_thickness".to_string(),
                  StateValue::Str("thick".into()))],
            vec![("bamboo_leaf_size".to_string(),
                  StateValue::Str("large_leaves".into()))],
            vec![("age".to_string(), StateValue::Int(1))],
            vec![("age_bit".to_string(),
                  StateValue::Str("1".into()))],
            vec![("age_bit".to_string(), StateValue::Int(2))],
            vec![("age_bit".to_string(), StateValue::Int(0)),
                 ("age_bit".to_string(), StateValue::Int(1))],
        ] {
            assert_eq!(r.runtime_id_strict(
                "minecraft:bamboo_sapling", &plain), None,
                "{plain:?}");
            assert_eq!(r.state_index(
                "minecraft:bamboo_sapling", &plain), None,
                "{plain:?}");
        }
        // Literal strict-runtime pins (G1): the relative
        // checks above would still pass if every hash
        // shifted together (e.g. age_bit encoded as NBT
        // int instead of byte, or a leaf/thickness string
        // respelled). Pin all 12 bamboo hashes and both
        // sapling hashes exactly, each resolving back
        // through `by_hash` to its own state index, and
        // pin that key order in the override set does
        // not change the strict hash.
        for (thickness, age_bit, leaf, hash) in [
            ("thin", 0, "no_leaves", 1993764742),
            ("thin", 0, "small_leaves", -789501227),
            ("thin", 0, "large_leaves", 729447961),
            ("thin", 1, "no_leaves", 331964203),
            ("thin", 1, "small_leaves", -482468410),
            ("thin", 1, "large_leaves", -2055659590),
            ("thick", 0, "no_leaves", 494219781),
            ("thick", 0, "small_leaves", -440051020),
            ("thick", 0, "large_leaves", -1424576104),
            ("thick", 1, "no_leaves", 155909154),
            ("thick", 1, "small_leaves", -1902995643),
            ("thick", 1, "large_leaves", -1171418455),
        ] {
            let plain = vec![
                ("age_bit".to_string(), StateValue::Int(age_bit)),
                ("bamboo_leaf_size".to_string(),
                    StateValue::Str(leaf.into())),
                ("bamboo_stalk_thickness".to_string(),
                    StateValue::Str(thickness.into())),
            ];
            assert_eq!(r.runtime_id_strict(
                "minecraft:bamboo", &plain), Some(hash),
                "{thickness} age_bit={age_bit} {leaf}");
            let mut permuted = plain.clone();
            permuted.reverse();
            assert_eq!(r.runtime_id_strict(
                "minecraft:bamboo", &permuted), Some(hash),
                "permuted {thickness} age_bit={age_bit} {leaf}");
            let idx = r.state_index(
                "minecraft:bamboo", &plain).unwrap();
            assert_eq!(r.by_hash.get(&hash),
                Some(&("minecraft:bamboo".to_string(), idx)),
                "{thickness} age_bit={age_bit} {leaf}");
        }
        for (age_bit, hash) in
            [(0, -1386168417), (1, 1853492308)] {
            let plain = vec![("age_bit".to_string(),
                StateValue::Int(age_bit))];
            assert_eq!(r.runtime_id_strict(
                "minecraft:bamboo_sapling", &plain),
                Some(hash), "sapling age_bit={age_bit}");
            let idx = r.state_index(
                "minecraft:bamboo_sapling", &plain).unwrap();
            assert_eq!(r.by_hash.get(&hash), Some(
                &("minecraft:bamboo_sapling".to_string(), idx)),
                "sapling age_bit={age_bit}");
        }
        // Empty override set is exactly the bare/default
        // literal for both, and a bamboo-like unknown
        // name is strict None (never a bare-name hash).
        assert_eq!(r.runtime_id_strict(
            "minecraft:bamboo", &[]), Some(1993764742));
        assert_eq!(r.runtime_id_strict(
            "minecraft:bamboo_sapling", &[]),
            Some(-1386168417));
        for name in ["minecraft:bambooo",
                     "foo:bamboo", "bamboo"] {
            assert_eq!(r.runtime_id_strict(name, &[]), None,
                "{name}");
            assert_eq!(r.state_index(name, &[]), None,
                "{name}");
        }
    }

    #[test]
    fn bh_registry_vine_up_true_strict_none() {
        // Bedrock `vine_direction_bits` carries only the
        // four sides (0..=15); forward always emits Java
        // `up=false`. Reverse used to accept `up=true`
        // in the representability pass and then silently
        // drop it in the side-bits writer, so a ceiling
        // vine collapsed onto the side-only state.
        // Strict: `up=true` is None, `up=false` (the
        // forward form) crosses, all 16 side masks
        // round-trip exactly.
        let r = registry();
        let rev = |key: &str| r.horizon_block_state_to_bedrock(
            &HorizonBlockState::parse(key).unwrap());
        let mut indices = Vec::new();
        for bits in 0i64..=15 {
            let plain = vec![("vine_direction_bits".to_string(),
                StateValue::Int(bits))];
            let h = r.bedrock_block_state_to_horizon(
                "minecraft:vine", &plain)
                .unwrap_or_else(|| panic!("vine bits={bits}"));
            assert_eq!(h.get("up"), Some("false"), "bits={bits}");
            for (side, m) in [("north", 1), ("east", 2),
                              ("south", 4), ("west", 8)] {
                assert_eq!(h.get(side),
                    Some(if bits & m != 0 { "true" }
                         else { "false" }),
                    "bits={bits} {side}");
            }
            let b = r.horizon_block_state_to_bedrock(&h)
                .unwrap_or_else(|| panic!("{}", h.to_key()));
            assert_eq!(b.name, "minecraft:vine");
            assert_eq!(b.states, plain, "bits={bits}");
            assert_eq!(Some(b.runtime_id),
                r.runtime_id_strict("minecraft:vine", &plain));
            indices.push(b.index);
            // Same side mask with `up=true` appended:
            // strict None, never the side-only state.
            let mut up_true = h.clone();
            for slot in up_true.props.iter_mut() {
                if slot.0 == "up" { slot.1 = "true".into(); }
            }
            assert_eq!(
                r.horizon_block_state_to_bedrock(&up_true),
                None, "bits={bits} up=true");
        }
        indices.sort_unstable();
        indices.dedup();
        assert_eq!(indices, (0..16).collect::<Vec<_>>());
        // Bare / partial forms: `up=false` alone is the
        // default state, `up=true` alone is None, and a
        // malformed value stays None.
        assert!(rev("minecraft:vine[up=false]").is_some());
        assert_eq!(rev("minecraft:vine[up=true]"), None);
        assert_eq!(rev("minecraft:vine[north=true,up=true]"),
            None);
        assert_eq!(rev("minecraft:vine[up=banana]"), None);
        assert_eq!(rev("minecraft:vine[down=true]"), None);
        // The restriction is vine-only: real `up` bits
        // (multi-face, wall post) still cross.
        let lichen = rev("minecraft:glow_lichen[up=true]")
            .unwrap();
        assert!(lichen.states.contains(
            &("multi_face_direction_bits".to_string(),
              StateValue::Int(2))));
        assert!(rev("minecraft:cobblestone_wall[up=true]")
            .is_some());
    }

    #[test]
    fn bh_registry_plain_cauldron_level_and_kelp_plant_age_strict_none() {
        // Name-split property on the wrong name: Java
        // `level` belongs to the filled cauldrons alone
        // (plain `cauldron` is the empty form, no
        // properties) and `age` to the kelp head alone
        // (`kelp_plant` body has none, like
        // `cave_vines_plant`). The representability pass
        // keyed only off the Bedrock keys (`fill_level` /
        // `kelp_age` on the resolved candidate), so
        // `cauldron[level=3]` wrote fill_level=6 over the
        // default water liquid -- inventing a
        // `water_cauldron` the input never named -- and
        // `kelp_plant[age=7]` silently became the head.
        // Both are strict None now; the carrying forms
        // and the other `level` owners still cross.
        let r = registry();
        let rev = |key: &str| r.horizon_block_state_to_bedrock(
            &HorizonBlockState::parse(key).unwrap());
        let state_val = |b: &BedrockBlockState, k: &str| {
            b.states.iter().find(|(x, _)| x == k)
                .map(|(_, v)| v.clone())
        };
        // Plain cauldron: bare is the empty form, any
        // `level` (even 0) is not a Java state.
        let b = rev("minecraft:cauldron").unwrap();
        assert_eq!(b.name, "minecraft:cauldron");
        assert_eq!(state_val(&b, "fill_level"),
            Some(StateValue::Int(0)));
        for bad in ["minecraft:cauldron[level=0]",
                    "minecraft:cauldron[level=1]",
                    "minecraft:cauldron[level=3]",
                    "minecraft:cauldron[level=15]"] {
            assert!(rev(bad).is_none(), "{bad}");
        }
        // Filled forms still carry level both ways.
        let b = rev("minecraft:water_cauldron[level=2]")
            .unwrap();
        assert_eq!(state_val(&b, "fill_level"),
            Some(StateValue::Int(4)));
        assert_eq!(state_val(&b, "cauldron_liquid"),
            Some(StateValue::Str("water".into())));
        let back = r.bedrock_runtime_to_horizon(b.runtime_id)
            .unwrap();
        assert_eq!(back.name, "minecraft:water_cauldron");
        assert_eq!(back.get("level"), Some("2"));
        // Other `level` owners are not over-restricted.
        assert!(rev("minecraft:composter[level=3]").is_some());
        assert!(rev("minecraft:water[level=3]").is_some());
        assert!(rev("minecraft:light[level=7]").is_some());
        // Kelp head carries age; the body form does not.
        let b = rev("minecraft:kelp[age=7]").unwrap();
        assert_eq!(b.name, "minecraft:kelp");
        assert_eq!(state_val(&b, "kelp_age"),
            Some(StateValue::Int(7)));
        let back = r.bedrock_runtime_to_horizon(b.runtime_id)
            .unwrap();
        assert_eq!(back.name, "minecraft:kelp");
        assert_eq!(back.get("age"), Some("7"));
        assert_eq!(rev("minecraft:kelp_plant").unwrap().name,
            "minecraft:kelp");
        for bad in ["minecraft:kelp_plant[age=0]",
                    "minecraft:kelp_plant[age=7]",
                    "minecraft:kelp_plant[age=25]"] {
            assert!(rev(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn bh_registry_find_state_default_fast_path() {
        // Regression: empty / unknown-key-only / explicit-
        // default overrides resolve to `default_index`
        // directly instead of scanning canonical states for
        // a copy of the default. Pin the index (not just the
        // hash) for every registered block, and that a real
        // non-default override still scans to its own state.
        let r = registry();
        let unknown = vec![("no_such_state_key".to_string(),
                            StateValue::Int(1))];
        for name in &r.block_order {
            let def = &r.blocks[name];
            assert_eq!(def.find_state(&[]),
                Some(def.default_index), "{name} empty");
            assert_eq!(def.find_state(&unknown),
                Some(def.default_index), "{name} unknown-only");
            assert_eq!(def.find_state(&def.default_states()),
                Some(def.default_index), "{name} explicit default");
            assert_eq!(r.state_index(name, &[]),
                Some(def.default_index), "{name} state_index");
        }
        // Torch facing west is a non-default canonical state:
        // the fast path must not swallow real overrides.
        let torch = &r.blocks["minecraft:torch"];
        let west = vec![("torch_facing_direction".to_string(),
                         StateValue::Str("west".into()))];
        let idx = torch.find_state(&west).unwrap();
        assert_ne!(idx, torch.default_index);
        assert_eq!(torch.states[idx],
            vec![StateValue::Str("west".into())]);
    }

    #[test]
    fn bh_registry_runtime_translation_direct_index() {
        // Regression (speed): `bedrock_runtime_to_horizon`
        // translates the `by_hash` index directly instead of
        // cloning the state into plain overrides and
        // re-scanning `state_index` for the same index, and
        // the forward translator looks state values up
        // linearly instead of building a HashMap per call.
        // Pin exact equivalence with the plain-overrides
        // entry point for every block's default and last
        // canonical state (skipping a hash another state
        // registered first in `by_hash`), aux/Bedrock-only
        // `None`s included.
        let r = registry();
        let mut checked = 0usize;
        for name in &r.block_order {
            let def = &r.blocks[name];
            for idx in [def.default_index, def.states.len() - 1] {
                if r.by_hash.get(&def.hashes[idx])
                    != Some(&(name.clone(), idx)) {
                    continue;
                }
                let plain: Vec<(String, StateValue)> =
                    def.state_keys.iter().cloned()
                        .zip(def.states[idx].iter().cloned())
                        .collect();
                assert_eq!(
                    r.bedrock_runtime_to_horizon(def.hashes[idx]),
                    r.bedrock_block_state_to_horizon(name, &plain),
                    "{name}#{idx}");
                checked += 1;
            }
        }
        assert!(checked >= 2400, "{checked}");
        let missing = (0..).find(|h| !r.by_hash.contains_key(h))
            .unwrap();
        assert_eq!(r.bedrock_runtime_to_horizon(missing), None);

        // The static per-side/slot key tables replaced
        // per-call `format!` construction in both
        // translators; pin them against the constructed
        // forms so a table edit cannot rotate a side.
        for (side, wall_key, pale_key) in CARDINALS.iter()
            .zip(WALL_CONNECTION_KEYS.iter())
            .zip(PALE_MOSS_CARPET_SIDE_KEYS.iter())
            .map(|((s, w), p)| (s, w, p))
        {
            assert_eq!(*wall_key,
                format!("wall_connection_type_{side}"));
            assert_eq!(*pale_key,
                format!("pale_moss_carpet_side_{side}"));
        }
        for (i, key) in SLOT_OCCUPIED_KEYS.iter().enumerate() {
            assert_eq!(*key, format!("slot_{i}_occupied"));
        }

        // Side order against live canonical data, both
        // ways: a wall/pale-moss state whose sides differ
        // must emit each side under its own Java property
        // (wall `short` -> `low`) and reverse back onto
        // the same Bedrock keys.
        for (block, keys, short_is_low) in [
            ("minecraft:cobblestone_wall",
                &WALL_CONNECTION_KEYS, true),
            ("minecraft:pale_moss_carpet",
                &PALE_MOSS_CARPET_SIDE_KEYS, false),
        ] {
            let def = &r.blocks[block];
            let value = |idx: usize, key: &str| {
                canonical_state_value(def, &def.states[idx], key)
                    .cloned()
            };
            let idx = (0..def.states.len()).find(|&i| {
                keys.iter().any(|k| value(i, k)
                    != value(i, keys[0]))
            }).unwrap_or_else(|| panic!("{block} sides vary"));
            let plain: Vec<(String, StateValue)> =
                def.state_keys.iter().cloned()
                    .zip(def.states[idx].iter().cloned())
                    .collect();
            let h = r.bedrock_block_state_to_horizon(block, &plain)
                .unwrap_or_else(|| panic!("{block}#{idx}"));
            for (side, key) in CARDINALS.iter().zip(keys.iter()) {
                let want = match value(idx, key) {
                    Some(StateValue::Str(v))
                        if short_is_low && v == "short" =>
                        "low".to_string(),
                    Some(StateValue::Str(v)) => v,
                    other => panic!("{block} {key}: {other:?}"),
                };
                assert_eq!(h.get(side), Some(want.as_str()),
                    "{block} {side}");
            }
            let back = r.horizon_block_state_to_bedrock(&h)
                .unwrap_or_else(|| panic!("{block} back {}", h.to_key()));
            for key in keys {
                assert_eq!(
                    back.states.iter().find(|(k, _)| k == key)
                        .map(|(_, v)| v.clone()),
                    value(idx, key), "{block} back {key}");
            }
        }

        // Coloured bed/banner refusal now strips the
        // suffix and checks the colour table instead of
        // formatting every colour: multi-word colours and
        // the wall form still refuse, a coloured wool
        // block still crosses.
        let rev = |key: &str| r.horizon_block_state_to_bedrock(
            &HorizonBlockState::parse(key).unwrap());
        for bad in ["minecraft:red_bed", "minecraft:white_bed",
                    "minecraft:light_blue_banner",
                    "minecraft:red_wall_banner",
                    "minecraft:light_blue_wall_banner"] {
            assert!(rev(bad).is_none(), "{bad}");
        }
        assert_eq!(rev("minecraft:red_wool").unwrap().name,
            "minecraft:red_wool");
    }

    #[test]
    fn bh_registry_strict_state_index_direct_def() {
        // Regression (speed): the strict entry points run
        // `BlockDef::strict_state_index` on the def they
        // already resolved instead of re-hashing the full
        // block name through `state_index`, and the forward
        // translator looks a full `minecraft:` id up in
        // place instead of formatting a copy of it. Pin
        // exact equivalence: every block's default state
        // agrees across `state_index` / `runtime_id_strict`
        // / bare-vs-full forward translation, and the
        // strict refusals (unknown key, duplicated key,
        // non-canonical value, foreign namespace) still
        // refuse on every path.
        let r = registry();
        let mut checked = 0usize;
        for name in &r.block_order {
            let def = &r.blocks[name];
            assert_eq!(r.state_index(name, &[]),
                Some(def.default_index), "{name}");
            assert_eq!(r.runtime_id_strict(name, &[]),
                Some(def.default_hash()), "{name}");
            assert_eq!(
                r.bedrock_block_state_to_horizon(name, &[]),
                r.bedrock_block_state_to_horizon(
                    short_id(name), &[]),
                "{name}");
            checked += 1;
        }
        assert_eq!(checked, 1253);
        let dup = vec![
            ("torch_facing_direction".to_string(),
             StateValue::Str("east".into())),
            ("torch_facing_direction".to_string(),
             StateValue::Str("west".into())),
        ];
        let bogus = vec![("no_such_key".to_string(),
                          StateValue::Int(0))];
        let sideways = vec![("torch_facing_direction".to_string(),
                             StateValue::Str("sideways".into()))];
        for plain in [&dup, &bogus, &sideways] {
            assert_eq!(r.state_index("minecraft:torch", plain),
                None);
            assert_eq!(
                r.runtime_id_strict("minecraft:torch", plain),
                None);
            assert!(r.bedrock_block_state_to_horizon(
                "minecraft:torch", plain).is_none());
            assert!(r.bedrock_block_state_to_horizon(
                "torch", plain).is_none());
        }
        for foreign in ["foo:stone", "minecraft:minecraft:stone",
                        "Minecraft:stone"] {
            assert!(r.bedrock_block_state_to_horizon(
                foreign, &[]).is_none(), "{foreign}");
        }
        // A valid non-default state still crosses both
        // spellings identically, and reverse translation
        // (the other direct-def caller) still lands on it.
        let east = vec![("torch_facing_direction".to_string(),
                         StateValue::Str("east".into()))];
        let h = r.bedrock_block_state_to_horizon(
            "minecraft:torch", &east).unwrap();
        assert_eq!(h.to_key(),
            "minecraft:wall_torch[facing=east]");
        assert_eq!(h, r.bedrock_block_state_to_horizon(
            "torch", &east).unwrap());
        let back = r.horizon_block_state_to_bedrock(&h).unwrap();
        assert_eq!(back.name, "minecraft:torch");
        assert_eq!(Some(back.runtime_id),
            r.runtime_id_strict("minecraft:torch", &east));
    }

    #[test]
    fn bh_registry_find_state_resolved_overrides() {
        // Regression (speed): `find_state` checks the
        // overridden keys first and merges the rest
        // against the default over index-sorted overrides,
        // and `strict_state_index` resolves each key once
        // into that same scan. Pin the predicate it
        // replaced: for sampled canonical states of every
        // block, the partial overrides (only keys that
        // differ from the default, in reverse key order)
        // resolve -- lenient and strict alike -- to a
        // state carrying exactly the sampled values, and
        // the full key set resolves to that same index.
        let r = registry();
        let mut checked = 0usize;
        for name in &r.block_order {
            let def = &r.blocks[name];
            let default = &def.states[def.default_index];
            for idx in [0, def.states.len() / 2,
                        def.states.len() - 1] {
                let target = &def.states[idx];
                let partial: Vec<(String, StateValue)> = def
                    .state_keys.iter().cloned()
                    .zip(target.iter().cloned())
                    .zip(default.iter())
                    .filter(|((_, v), d)| v != *d)
                    .map(|(kv, _)| kv)
                    .rev()
                    .collect();
                let got = def.find_state(&partial)
                    .unwrap_or_else(|| {
                        panic!("{name}#{idx} partial")
                    });
                assert_eq!(&def.states[got], target,
                    "{name}#{idx} partial values");
                assert_eq!(r.state_index(name, &partial),
                    Some(got), "{name}#{idx} strict partial");
                let full: Vec<(String, StateValue)> = def
                    .state_keys.iter().cloned()
                    .zip(target.iter().cloned())
                    .rev()
                    .collect();
                assert_eq!(def.find_state(&full), Some(got),
                    "{name}#{idx} full");
                checked += 1;
            }
        }
        assert_eq!(checked, 1253 * 3);
        // Lenient-only forgiveness is unchanged by the
        // shared resolved scan: a duplicated key keeps
        // its last value and an unknown key beside a real
        // override is ignored, while strict refuses both.
        let torch = &r.blocks["minecraft:torch"];
        let key = "torch_facing_direction".to_string();
        let dup = vec![
            (key.clone(), StateValue::Str("east".into())),
            (key.clone(), StateValue::Str("west".into())),
        ];
        assert_eq!(torch.states[torch.find_state(&dup).unwrap()],
            vec![StateValue::Str("west".into())]);
        assert_eq!(r.state_index("minecraft:torch", &dup), None);
        let mixed = vec![
            ("no_such_state_key".to_string(),
             StateValue::Int(1)),
            (key, StateValue::Str("west".into())),
        ];
        assert_eq!(torch.find_state(&mixed),
            torch.find_state(&dup[1..]));
        assert_eq!(r.state_index("minecraft:torch", &mixed),
            None);
    }

    #[test]
    fn bh_registry_actor_identifiers_strict() {
        // Regression: a malformed actor blob aliased
        // instead of yielding the empty vec the parser
        // documents -- an `rid` of 2^32+5 truncated to
        // 5, a 10-byte varint overflowing u64 aliased
        // to 0, a second `idlist` appended, a duplicated
        // entity field kept its last value, a
        // negative skipped-list length read as empty
        // and let the rest parse, and an entity
        // missing a field silently defaulted it
        // (`rid` 0, `summonable`/`hasspawnegg` false).
        // All refuse now; the well-formed five-field
        // form (the shipped blob's exact shape) still
        // parses, empty `bid` included.
        fn text(s: &str) -> Vec<u8> {
            let mut v = vec![s.len() as u8];
            v.extend_from_slice(s.as_bytes());
            v
        }
        fn varu(mut x: u64) -> Vec<u8> {
            let mut v = Vec::new();
            loop {
                let b = (x & 0x7f) as u8;
                x >>= 7;
                if x == 0 { v.push(b); break; }
                v.push(b | 0x80);
            }
            v
        }
        fn vari(x: i64) -> Vec<u8> {
            varu(((x << 1) ^ (x >> 63)) as u64)
        }
        fn entity(
            rid: &[u8], dup_id: bool, omit: Option<&str>,
        ) -> Vec<u8> {
            // The shipped five-field shape; `omit` drops
            // exactly one field for the missing-field
            // refusals below.
            let mut v = Vec::new();
            let field = |v: &mut Vec<u8>, tag: u8,
                             key: &str, val: &[u8]| {
                if omit != Some(key) {
                    v.push(tag);
                    v.extend(text(key));
                    v.extend_from_slice(val);
                }
            };
            field(&mut v, 8, "bid", &text(""));
            field(&mut v, 1, "hasspawnegg", &[1]);
            field(&mut v, 8, "id", &text("minecraft:pig"));
            if dup_id {
                v.push(8);
                v.extend(text("id"));
                v.extend(text("minecraft:cow"));
            }
            field(&mut v, 3, "rid", rid);
            field(&mut v, 1, "summonable", &[1]);
            v.push(0);
            v
        }
        fn idlist(ents: &[Vec<u8>]) -> Vec<u8> {
            let mut v = vec![9];
            v.extend(text("idlist"));
            v.push(10);
            v.extend(vari(ents.len() as i64));
            for e in ents { v.extend_from_slice(e); }
            v
        }
        fn root(parts: &[Vec<u8>]) -> Vec<u8> {
            let mut v = vec![10, 0];
            for part in parts { v.extend_from_slice(part); }
            v.push(0);
            v
        }
        let valid = root(&[idlist(&[entity(&vari(5), false, None)])]);
        let parsed = parse_actor_identifiers(&valid);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].id, "minecraft:pig");
        assert_eq!(parsed[0].rid, 5);
        assert_eq!(parsed[0].bid, "");
        assert!(parsed[0].summonable);
        assert!(parsed[0].has_spawn_egg);
        let mut overflow = vec![0x80u8; 9];
        overflow.push(0x02);
        let mut neg = vec![9];
        neg.extend(text("x"));
        neg.push(10);
        neg.extend(vari(-1));
        for bad in [
            root(&[idlist(&[entity(
                &vari((1i64 << 32) + 5), false, None)])]),
            root(&[idlist(&[entity(&overflow, false, None)])]),
            root(&[
                idlist(&[entity(&vari(5), false, None)]),
                idlist(&[entity(&vari(6), false, None)]),
            ]),
            root(&[idlist(&[entity(&vari(5), true, None)])]),
            root(&[neg, idlist(&[entity(&vari(5), false, None)])]),
            // Missing any one of the five fields: no
            // zero/false default may stand in for it.
            root(&[idlist(&[entity(
                &vari(5), false, Some("bid"))])]),
            root(&[idlist(&[entity(
                &vari(5), false, Some("hasspawnegg"))])]),
            root(&[idlist(&[entity(
                &vari(5), false, Some("id"))])]),
            root(&[idlist(&[entity(
                &vari(5), false, Some("rid"))])]),
            root(&[idlist(&[entity(
                &vari(5), false, Some("summonable"))])]),
        ] {
            assert!(parse_actor_identifiers(&bad).is_empty(),
                "{bad:?}");
        }
    }

    #[test]
    fn bh_registry_block_states_runtime_id_direct_resolved() {
        // Regression (speed): `block_states_runtime_id`
        // resolves each payload key to its index once on
        // the def it already holds and hands the sorted
        // overrides to `find_state_resolved`, instead of
        // `contains`-checking every key, building a
        // `(key, value)` vec, and letting
        // `runtime_id_strict` re-hash the block name and
        // re-resolve every key. Pin exact equivalence with
        // the strict plain-overrides form, the keyless
        // empty-payload default, and the refusals (wrong
        // tag, unknown key at full arity, partial payload,
        // non-canonical value, unknown block).
        let r = registry();
        fn payload(
            entries: &[(u8, &str, StateValue)],
        ) -> Vec<u8> {
            let mut b = vec![10, 0, 0];
            for (tag, key, value) in entries {
                b.push(*tag);
                b.extend_from_slice(
                    &(key.len() as u16).to_le_bytes());
                b.extend_from_slice(key.as_bytes());
                match value {
                    StateValue::Int(v) if *tag == 1 =>
                        b.push(*v as u8),
                    StateValue::Int(v) => b.extend_from_slice(
                        &(*v as i32).to_le_bytes()),
                    StateValue::Str(s) => {
                        b.extend_from_slice(
                            &(s.len() as u16).to_le_bytes());
                        b.extend_from_slice(s.as_bytes());
                    }
                }
            }
            b.push(0);
            b
        }
        // Keyless blocks: the empty compound is the strict
        // default state, for every such registered block.
        let mut keyless = 0usize;
        for name in &r.block_order {
            let def = &r.blocks[name];
            if def.state_keys.is_empty() {
                assert_eq!(
                    r.block_states_runtime_id(name, &[10, 0, 0, 0]),
                    Some(def.default_hash()), "{name}");
                assert_eq!(
                    r.block_states_runtime_id(name, &[10, 0, 0, 0]),
                    r.runtime_id_strict(name, &[]), "{name}");
                keyless += 1;
            }
        }
        assert!(keyless > 0);
        // Stateful, one string key: payload form lands on
        // exactly the strict plain form's hash.
        let west = vec![("torch_facing_direction".to_string(),
                         StateValue::Str("west".into()))];
        let torch_payload = payload(&[(
            8, "torch_facing_direction",
            StateValue::Str("west".into()))]);
        assert_eq!(
            r.block_states_runtime_id(
                "minecraft:torch", &torch_payload),
            r.runtime_id_strict("minecraft:torch", &west));
        assert!(r.block_states_runtime_id(
            "minecraft:torch", &torch_payload).is_some());
        // Refusals the direct scan must keep: int tag on a
        // string key, unknown key at full arity, empty
        // (partial) payload for a stateful block, and an
        // unknown block.
        assert_eq!(r.block_states_runtime_id(
            "minecraft:torch",
            &payload(&[(3, "torch_facing_direction",
                        StateValue::Int(0))])), None);
        assert_eq!(r.block_states_runtime_id(
            "minecraft:torch",
            &payload(&[(8, "no_such_state_key",
                        StateValue::Str("west".into()))])), None);
        assert_eq!(r.block_states_runtime_id(
            "minecraft:torch", &[10, 0, 0, 0]), None);
        assert_eq!(r.block_states_runtime_id(
            "minecraft:does_not_exist", &[10, 0, 0, 0]), None);
        // Five keys (four strings, one byte) stored out of
        // registry order still resolve to the strict plain
        // form; a non-canonical connection value refuses.
        let wall = |east: &str| payload(&[
            (1, "wall_post_bit", StateValue::Int(0)),
            (8, "wall_connection_type_west",
             StateValue::Str("none".into())),
            (8, "wall_connection_type_south",
             StateValue::Str("none".into())),
            (8, "wall_connection_type_north",
             StateValue::Str("none".into())),
            (8, "wall_connection_type_east",
             StateValue::Str(east.into())),
        ]);
        let wall_plain: Vec<(String, StateValue)> = [
            "wall_connection_type_east",
            "wall_connection_type_north",
            "wall_connection_type_south",
            "wall_connection_type_west",
        ].iter().map(|k| {
            (k.to_string(), StateValue::Str("none".into()))
        }).chain([("wall_post_bit".to_string(),
                   StateValue::Int(0))]).collect();
        assert_eq!(
            r.block_states_runtime_id(
                "minecraft:cobblestone_wall", &wall("none")),
            r.runtime_id_strict(
                "minecraft:cobblestone_wall", &wall_plain));
        assert!(r.block_states_runtime_id(
            "minecraft:cobblestone_wall", &wall("none"))
            .is_some());
        assert_eq!(r.block_states_runtime_id(
            "minecraft:cobblestone_wall", &wall("sideways")),
            None);
    }

    #[test]
    fn bh_registry_name_maps_borrowed_rename_lookup() {
        // Regression (speed): the rename-table helpers and
        // the reverse name maps' candidate used to allocate
        // an intermediate `String` that the caller only
        // built the returned `minecraft:` id from, that
        // `format!` then reallocated growing past the
        // prefix (and `legacy_item_rename` rebuilt a door
        // base with `format!` to get the string it already
        // had). They borrow now and the id is built
        // exact-sized (`minecraft_id`); pin exact
        // equivalence: every
        // table row forward, first-owner reverse (duplicate
        // targets keep the first row, as before), the
        // legacy strip incl. its door/empty edges, and one
        // public representative per map arm kind.
        for table in [ITEM_RENAMES, ENTITY_RENAMES] {
            for (from, to) in table {
                assert_eq!(renamed(table, from), Some(*to),
                    "{from}");
                let back = unrenamed(table, to)
                    .unwrap_or_else(|| panic!("{to} reverse"));
                assert!(table.contains(&(back, *to)),
                    "{to} -> {back}");
            }
            assert_eq!(renamed(table, "does_not_exist"), None);
            assert_eq!(unrenamed(table, "does_not_exist"), None);
        }
        assert_eq!(legacy_item_rename("item.cake"), Some("cake"));
        assert_eq!(legacy_item_rename("item.oak_door"),
            Some("oak_door"));
        assert_eq!(legacy_item_rename("item."), Some(""));
        assert_eq!(legacy_item_rename("cake"), None);
        assert_eq!(legacy_item_rename("item"), None);
        assert_eq!(minecraft_id("stone"), "minecraft:stone");
        assert_eq!(minecraft_id(""), "minecraft:");
        assert!(minecraft_id("stone").capacity()
            >= "minecraft:stone".len());

        let r = registry();
        // Forward: table rename, legacy `item.*`, identity.
        assert_eq!(r.bedrock_item_to_horizon("minecraft:tallgrass")
            .as_deref(), Some("minecraft:short_grass"));
        assert_eq!(r.bedrock_item_to_horizon("minecraft:item.reeds")
            .as_deref(), Some("minecraft:sugar_cane"));
        assert_eq!(r.bedrock_item_to_horizon("minecraft:stick")
            .as_deref(), Some("minecraft:stick"));
        assert_eq!(r.bedrock_entity_to_horizon(
            "minecraft:zombie_pigman").as_deref(),
            Some("minecraft:zombified_piglin"));
        assert_eq!(r.bedrock_entity_to_horizon("minecraft:zombie")
            .as_deref(), Some("minecraft:zombie"));
        // Reverse: exact-list arm, identity, owner reverse,
        // table reverse, boat arm, and the refusals.
        assert_eq!(r.horizon_block_to_bedrock("minecraft:snow")
            .as_deref(), Some("minecraft:snow_layer"));
        assert_eq!(r.horizon_block_to_bedrock("minecraft:stone")
            .as_deref(), Some("minecraft:stone"));
        assert_eq!(r.horizon_block_to_bedrock("minecraft:bricks")
            .as_deref(), Some("minecraft:brick_block"));
        assert_eq!(r.horizon_item_to_bedrock("minecraft:snow")
            .as_deref(), Some("minecraft:snow_layer"));
        assert_eq!(r.horizon_item_to_bedrock("minecraft:stick")
            .as_deref(), Some("minecraft:stick"));
        assert_eq!(r.horizon_entity_to_bedrock("minecraft:evoker")
            .as_deref(), Some("minecraft:evocation_illager"));
        assert_eq!(r.horizon_entity_to_bedrock("minecraft:oak_boat")
            .as_deref(), Some("minecraft:boat"));
        assert_eq!(r.horizon_block_to_bedrock(
            "minecraft:does_not_exist"), None);
        assert_eq!(r.horizon_item_to_bedrock("foo:stick"), None);
        assert_eq!(r.horizon_entity_to_bedrock("minecraft:npc"),
            None);
    }
}
