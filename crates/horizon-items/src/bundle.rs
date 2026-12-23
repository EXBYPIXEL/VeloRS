//! `BundleContents.Mutable` and generalized custom bundle storage: what a bundle
//! or custom bundle-like container takes in and gives back, by vanilla `Fraction`
//! weight. Upstream, the menus (`menu`, `lan::menu`) run `BundleItem`'s
//! click overrides on it; no such menu caller exists in this tree.
//!
//! Bedrock status: production-live slice under `BundleSpec::VANILLA`
//! only, through the Bedrock view in `src/items.rs`
//! (`items::BundleContents`, called by `src/inventory.rs` bundle
//! insert/pickup and `src/server.rs` bundle air-use): exact
//! `weight`/`weight_fraction`/`is_full`/`shown_count`/`bar`
//! (insert log note) plus `try_insert_with_limit`/`remove_one`/
//! `selected`/`items` — insert/remove list surgery (room gate,
//! merge-to-front, split at the caller-supplied Bedrock stack
//! limit, selected-else-first removal) is decided here, and the
//! view maps the resulting stacks back to Bedrock identity
//! (meta/NBT/stack_id/nested bundle) by provenance `stack_id`
//! tags, so no local duplicate surgery remains. Also live:
//! `valid_contents_weight` (item_data validate_strict) and
//! `max_stack` (loot stack splitter). The contents `capacity`
//! getter is NOT production-live: crafting's
//! `stack_bundle_weight` over-capacity gate compares against
//! the vanilla 1/1 capacity directly (and that wrapper itself
//! has only test callers in `src/` today), so that getter is
//! `#[cfg(test)]` `pub(crate)` test-only.
//! `weight` is also reused by `src/containers.rs`
//! `fullness_signal` (the live comparator path) purely as an
//! exact-`Fraction` calculator, not as bundle logic.
//! `room_for` is NOT production-live either: grep of `src/` +
//! `crates/` shows its only callers are compiled-but-unreached
//! wrappers -- `src/items.rs` `bundle_fits` (only test
//! callers) and `BundleContents::room_for` (reached only via
//! the `#[cfg(test)]` `bundle_room_for` in `src/inventory.rs`)
//! and `src/containers.rs` `slot_room_by_fraction`, whose
//! only non-test caller is `pot_hand_insert` (reached only
//! via the legacy `pot_insert` wrapper and tests; the live
//! decorated-pot path in `src/server.rs` duplicates the pot
//! insert inline and never calls either) -- while the live
//! bundle insert path decides room inside
//! `try_insert_with_limit` and never calls it. It stays `pub`
//! solely because those non-test wrappers in other files name
//! it, so demoting it to `#[cfg(test)]`/`pub(crate)` from this
//! file alone would break their compilation; deleting or
//! test-gating those wrappers (or wiring the server pot path
//! through `pot_hand_insert`, which would make this surface
//! genuinely live) is the prerequisite for demotion.
//! Weight follows vanilla `getWeight` order (non-empty
//! `minecraft:bees` = 1 before any bundle contents); no Bedrock
//! caller sets `bees` today, so that branch is reachable only via
//! crafted component data through `valid_contents_weight`/
//! `from_items`, not the live insert/room path; an empty
//! beehive/bee nest therefore weighs by its Bedrock max stack
//! (`bedrock_weight_divisor`, the live view's divisor owner),
//! not a whole bundle.
//! Also live: the sound surface (`INSERT`/`INSERT_FAIL`/
//! `REMOVE_ONE`, `sound_volume_pitch`, `bedrock_sound_name`) —
//! `src/inventory.rs` queues `INSERT` on a stack-request bundle
//! insert/pickup and `src/server.rs` plays it (plus
//! `REMOVE_ONE`/`INSERT_FAIL` on bundle air-use) as the Bedrock
//! `bundle.*` PlaySound at the player, volume/pitch decided
//! here; no local sound table remains. `DROP_CONTENTS` is only
//! name-mapped: its caller is the demoted destroyed surface
//! below (no item-entity destruction path exists yet).
//! Honest demotions (no Bedrock production surface; Bedrock
//! clients render bundle tooltip/bar themselves): the generalized
//! surface — a non-vanilla component or a capacity multiplier
//! other than 1 (`BundleSpec::new` is `#[cfg(test)]`, fields
//! private, so outside this module only `BundleSpec::VANILLA` is
//! constructible) — and `store`, the `Contents` wrapper,
//! `extract_front`, `shown`, `fullness_display`, the plain
//! `try_insert` wrapper (production inserts only through
//! `try_insert_with_limit`, whose chunk limit is the Bedrock
//! stack limit, not the weight divisor), and the
//! tooltip/destroyed/toggle-selected surface stay
//! `#[cfg(test)]` test-only. `BundleSpec::capacity` and
//! `DROP_CONTENTS` are module-private: grep of `src/` +
//! `crates/` shows no caller outside this file (the former is
//! read only by `from_items`/`of` and the demoted destroyed
//! surface here; the latter only name-mapped by
//! `bedrock_sound_name` above), so neither keeps a `pub(crate)`
//! surface. Every remaining `pub` item except `room_for`
//! (above) has a production caller named above
//! (`CustomBundleError` rides the live signatures; no
//! external caller names it or its variants).
//! Not phone-proven.
#[cfg(test)]
use crate::item_data::BundleSelected;
use crate::items::{ItemInfo, ItemStack, Items};
use horizon_core::nbt::Tag;
use horizon_world::bundle_weight::{ExcessiveWeight, Fraction};
use std::cmp::Ordering;

fn one_sixteenth() -> Fraction {
    Fraction::new(1, 16).expect("1/16 fits i32")
}

/// `Mth.mulAndTruncate(Fraction, int)` for the display scales
/// (bar width, tooltip fill), harmonized to saturate instead of
/// Java's 32-bit wrapping `imul`: a crafted contents weight with
/// a numerator past `i32::MAX / factor` (overfull, or just under
/// full with a huge denominator) wrapped negative, so `bar`
/// reported a negative width and the tooltip fill clamped to 0
/// for a full bundle. The Bedrock view documents the bar width
/// as `1..=13`; exact `i64` scaling clamped to `0..=factor`
/// agrees with vanilla for every non-overflowing weight.
fn mul_and_truncate(fraction: Fraction, factor: i32) -> i32 {
    mul_and_truncate_div(fraction, factor, 1)
}

/// `mul_and_truncate` of `fraction / extra_divisor` (the capacity
/// multiplier in `scaled_fill`), same saturating clamp.
fn mul_and_truncate_div(fraction: Fraction, factor: i32, extra_divisor: i64) -> i32 {
    let scaled = i64::from(fraction.numerator()) * i64::from(factor)
        / (i64::from(fraction.denominator()) * extra_divisor);
    scaled.clamp(0, i64::from(factor.max(0))) as i32
}

/// The sounds of `BundleItem` (`Entity.playSound` at the player): insert
/// and remove one at volume 0.8 and pitch `0.8 + random * 0.4`, a failed
/// insert at 1, 1; the drop of its contents is played at the player's block
/// like remove one.
pub const INSERT: &str = "minecraft:item.bundle.insert";
pub const INSERT_FAIL: &str = "minecraft:item.bundle.insert_fail";
pub const REMOVE_ONE: &str = "minecraft:item.bundle.remove_one";
/// Name-mapped by `bedrock_sound_name` only; no production
/// caller queues it (its destroyed surface is demoted below),
/// so it is module-private, not `pub` like the three live
/// sound ids.
const DROP_CONTENTS: &str = "minecraft:item.bundle.drop_contents";

/// Bedrock harmonization of the sound ids above: the Bedrock
/// resource pack names them `bundle.insert` / `bundle.insert_fail`
/// / `bundle.remove_one` / `bundle.drop_contents` (no `item.`
/// infix, no namespace) on the PlaySound wire. `None` for any
/// other id, so a caller can never put a Java id on the wire.
pub fn bedrock_sound_name(sound: &str) -> Option<&'static str> {
    match sound {
        INSERT => Some("bundle.insert"),
        INSERT_FAIL => Some("bundle.insert_fail"),
        REMOVE_ONE => Some("bundle.remove_one"),
        DROP_CONTENTS => Some("bundle.drop_contents"),
        _ => None,
    }
}

/// Parameterization for bundle-like storage on a data component.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BundleSpec<'a> {
    /// Component id holding the contents list (`minecraft:bundle_contents` or a custom component).
    /// Private: with `new` test-only, a `pub` field would let any
    /// production caller struct-literal a non-vanilla spec and
    /// silently un-demote the generalized surface.
    component: &'a str,
    /// Whole-number multiplier of vanilla's single-stack (`1/1`) capacity; must be in `1..=i32::MAX`.
    capacity_multiplier: u32,
}

impl BundleSpec<'static> {
    /// Vanilla `minecraft:bundle_contents` with capacity `1/1`.
    pub const VANILLA: Self = Self {
        component: "minecraft:bundle_contents",
        capacity_multiplier: 1,
    };
}

impl<'a> BundleSpec<'a> {
    #[cfg(test)]
    const fn new(component: &'a str, capacity_multiplier: u32) -> Self {
        Self {
            component,
            capacity_multiplier,
        }
    }

    fn capacity(self) -> Result<Fraction, ExcessiveWeight> {
        let multiplier = i32::try_from(self.capacity_multiplier).map_err(|_| ExcessiveWeight)?;
        if multiplier <= 0 {
            return Err(ExcessiveWeight);
        }
        Fraction::new(multiplier, 1)
    }

    fn is_vanilla_component(self) -> bool {
        self.component == BundleSpec::VANILLA.component
    }

    /// Component id as stored on `CustomBundleContents`:
    /// borrowed for the vanilla component, owned otherwise.
    fn stored_component(self) -> std::borrow::Cow<'static, str> {
        if self.is_vanilla_component() {
            std::borrow::Cow::Borrowed(BundleSpec::VANILLA.component)
        } else {
            std::borrow::Cow::Owned(self.component.into())
        }
    }
}

/// Why reading or updating a custom bundle component failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CustomBundleError {
    /// The stack does not carry the configured bundle component.
    Missing,
    /// The component payload is not a valid list of registered item stacks,
    /// or a nested bundle component has a malformed payload.
    UnsupportedFormat,
    /// Weight arithmetic overflowed vanilla's `Fraction` bounds, or the
    /// capacity multiplier is outside `1..=i32::MAX`.
    Weight,
}

impl From<ExcessiveWeight> for CustomBundleError {
    fn from(_: ExcessiveWeight) -> Self {
        Self::Weight
    }
}

/// Registry entry for `id`, skipped outright when the registry
/// map is empty: that is the Bedrock view's catalog
/// (`Items::empty()`) on every live insert/remove/read, where
/// the lookup is a guaranteed miss, yet `Items::get` still
/// hashed the id and, on the miss, allocated the normalized
/// id string -- once per content stack per weight walk, plus
/// once for the offered stack per insert. A non-empty
/// registry resolves exactly as before, bare-name fallback
/// included.
fn registry_entry<'a>(items: &'a Items, id: &str) -> Option<&'a ItemInfo> {
    if items.items.is_empty() {
        None
    } else {
        items.get(id)
    }
}

pub(crate) fn max_stack(items: &Items, stack: &ItemStack) -> u32 {
    max_stack_with_info(registry_entry(items, &stack.item), stack)
}

/// `max_stack` with the registry entry already resolved: the
/// weight walk resolves each stack's entry once and reuses it
/// for the bees, nested-contents and leaf-weight checks,
/// instead of paying `Items::get` (hash lookup, plus a
/// normalized-id allocation for a bare name) up to three
/// times per stack on the insert/remove/validate paths.
fn max_stack_with_info(info: Option<&ItemInfo>, stack: &ItemStack) -> u32 {
    if !stack.carries_component(info, "minecraft:max_stack_size") {
        // Not carrying it is not always a removal: the
        // component report omits the default
        // `minecraft:max_stack_size`, so a plain registry
        // stack (stone at the loader's default 64) lists no
        // such component and read as max stack 1 here -- a
        // full bundle per piece in the weight walk, and no
        // merge on insert. Only an explicit
        // `!minecraft:max_stack_size` removal (vanilla's
        // `getOrDefault` default) or no registry entry at
        // all (the Bedrock view's empty catalog, where the
        // stamped divisor patch carries the component
        // instead) reads as 1; otherwise the registry
        // `max_stack` is the prototype value, saturated and
        // floored exactly as the fallback below.
        let removed = stack
            .data()
            .is_some_and(|data| data.other("!minecraft:max_stack_size").is_some());
        if removed {
            return 1;
        }
        return info.map_or(1, |item| {
            i32::try_from(item.max_stack)
                .unwrap_or(i32::MAX)
                .max(1) as u32
        });
    }
    stack
        .data()
        .and_then(|data| data.other("minecraft:max_stack_size"))
        .and_then(|tag| match tag {
            // `component_int` truncates a crafted `Long` modulo
            // 2^32 (past i32::MAX it wraps negative and the
            // `.max(1)` floor weighs a full bundle); saturate
            // like the registry path below instead.
            Tag::Long(n) => Some(
                i32::try_from(*n).unwrap_or(if *n > 0 { i32::MAX } else { i32::MIN }),
            ),
            _ => crate::properties::component_int(tag),
        })
        // A registry `max_stack` past `i32::MAX` must saturate, not
        // wrap negative and collapse to 1 (full-bundle weight).
        .unwrap_or_else(|| {
            info.map_or(1, |item| {
                i32::try_from(item.max_stack).unwrap_or(i32::MAX)
            })
        })
        .max(1) as u32
}

/// `BundleItem.playInsertSound` and `playRemoveOneSound`: volume 0.8, pitch
/// `0.8 + level.getRandom().nextFloat() * 0.4`; `playInsertFailSound` 1, 1 and
/// no draw. Only the four bundle ids above take the insert/
/// remove pitch: an unknown id (which `bedrock_sound_name`
/// already refuses to put on the wire) must not silently draw
/// randomness and report insert volume/pitch, so it reads as
/// the no-draw `1, 1` like `INSERT_FAIL`.
pub fn sound_volume_pitch(sound: &str, next_float: impl FnOnce() -> f32) -> (f32, f32) {
    match sound {
        INSERT | REMOVE_ONE | DROP_CONTENTS => {
            // Vanilla's draw is `nextFloat()` in `[0, 1)`; a
            // caller roll outside it (or NaN/inf) must not put a
            // pitch outside `0.8..=1.2` on the wire.
            let roll = next_float();
            let roll = if roll.is_finite() {
                roll.clamp(0.0, 1.0)
            } else {
                0.0
            };
            (0.8, 0.8 + roll * 0.4)
        }
        _ => (1.0, 1.0),
    }
}

/// Whether the stack's item is a bundle (`BundleItem`): its prototype carries
/// the component.
#[cfg(test)]
fn is_bundle_item(items: &Items, stack: &ItemStack) -> bool {
    registry_entry(items, &stack.item).is_some_and(|i| i.bundle)
}

/// Vanilla `Item.canFitInsideContainerItems`: every stack fits
/// except a shulker box (`ShulkerBoxBlock` items answer false),
/// which is the item half of `BundleContents.canItemBeInBundle`.
/// Exact vanilla identity, harmonized to Bedrock spellings: the
/// bare/`minecraft:` `shulker_box`, Bedrock's
/// `undyed_shulker_box`, and the dyed variants (including
/// Bedrock's legacy `silver`). A foreign-namespace or
/// suffix-lookalike item (`mymod:red_shulker_box`,
/// `minecraft:notshulker_box`) is not a vanilla shulker box;
/// the caller's `fits` answer decides for it.
fn vanilla_fits_inside_container_items(stack: &ItemStack) -> bool {
    vanilla_fits_inside_container_name(&stack.item)
}

/// The sixteen dye colours Bedrock spells into dyed item ids
/// (`red_bundle`, `light_gray_shulker_box`, ...). Legacy
/// `silver` (Bedrock's old light-gray shulker spelling) is not
/// a dye colour here: no `silver_bundle` exists.
const DYE_COLOURS: &[&str] = &[
    "white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray",
    "light_gray", "cyan", "purple", "blue", "brown", "green", "red", "black",
];

/// The vanilla path of a bare or `minecraft:` id, `None` for a
/// foreign namespace. Single owner of the namespace parse:
/// `bedrock_weight_divisor` previously re-parsed the name
/// (`strip_prefix` plus a `contains(':')` scan) after
/// `vanilla_fits_inside_container_name` had already split it,
/// on every divisor lookup the Bedrock view stamps.
fn vanilla_path(name: &str) -> Option<&str> {
    match name.split_once(':') {
        Some(("minecraft", path)) => Some(path),
        Some(_) => None,
        None => Some(name),
    }
}

/// Whether a vanilla path is an exact shulker box (plain,
/// undyed, dyed, or legacy `silver`): the one identity both
/// the insert gate and the weight divisor decide on.
fn is_exact_shulker_path(path: &str) -> bool {
    path == "shulker_box"
        || path == "undyed_shulker_box"
        || path
            .strip_suffix("_shulker_box")
            .is_some_and(|colour| colour == "silver" || DYE_COLOURS.contains(&colour))
}

fn vanilla_fits_inside_container_name(name: &str) -> bool {
    vanilla_path(name).is_none_or(|path| !is_exact_shulker_path(path))
}

/// Vanilla air family (bare or `minecraft:` `air` / `cave_air` /
/// `void_air`): an air stack is the empty stack, however large
/// its count, and a foreign `other:air` is a real item. The
/// other Bedrock bundle carriers (containers/crafting/packets)
/// already drop phantom empty children (`[stone x0]`, `[air x1]`)
/// at their boundaries; this contents carrier did not, so a
/// phantom child weighed, counted in `shown_count`, merged as
/// an insert target and came back out of `remove_one` as a real
/// item, and an offered air stack (the server bundle air-use
/// candidate scan filters only `count > 0`) inserted into the
/// held bundle. Contents therefore normalize empty stacks out
/// at construction/read, weight skips them at every nesting
/// level, and insert refuses an air offer and treats a
/// phantom-only nested bundle as the empty bundle it reads as.
fn is_air_name(name: &str) -> bool {
    matches!(
        name,
        "air" | "minecraft:air" | "cave_air" | "minecraft:cave_air" | "void_air"
            | "minecraft:void_air"
    )
}

fn is_empty_stack(stack: &ItemStack) -> bool {
    stack.count == 0 || is_air_name(&stack.item)
}

/// Drop phantom empty stacks, remapping `selected` onto the
/// same surviving stack (-1 when it named a phantom, was
/// already -1, or was a stale index outside the contents).
/// Compaction is in place (`retain`): `normalize_contents`
/// runs on every `of`/`from_items` read on the live
/// insert/remove path, and the common phantom-free contents
/// previously paid a second allocation plus a move of every
/// stack into it, on top of the clone `from_stack_raw`
/// already made. Reusing the caller's buffer keeps order,
/// capacity and the remap identical with no new allocation.
fn drop_phantoms(mut inside: Vec<ItemStack>, selected: i32) -> (Vec<ItemStack>, i32) {
    let remapped = usize::try_from(selected)
        .ok()
        .filter(|&index| index < inside.len() && !is_empty_stack(&inside[index]))
        .map_or(-1, |index| {
            let phantoms_before = inside[..index]
                .iter()
                .filter(|s| is_empty_stack(s))
                .count();
            i32::try_from(index - phantoms_before).unwrap_or(-1)
        });
    inside.retain(|stack| !is_empty_stack(stack));
    (inside, remapped)
}

fn has_phantom_children(stack: &ItemStack) -> bool {
    stack
        .data()
        .is_some_and(|d| d.bundle_contents.iter().any(is_empty_stack))
}

/// Strip phantom children from a stack's own bundle contents,
/// remapping its nested selection onto the same surviving
/// child. One level only (no recursion into deeper nesting,
/// which is cleaned when that bundle is itself read): a
/// phantom-only bundle inserts as the empty bundle it reads
/// as, so the inserted stack must not keep carrying the
/// `air`/x0 children for a later encode/open to resurrect,
/// and a real nested bundle's selection must not retarget
/// onto the child that slid into a phantom's slot.
/// Stripping to empty must keep the component itself: an
/// explicit empty `bundle_contents` list is the raw marker
/// in `other` (the modelled empty vec alone reads as no
/// component on an item whose prototype does not carry
/// one), so a phantom-only stack on such an item — weighed
/// contents-plus-1/16 on the way in — otherwise stored as
/// the plain item, weighed by its leaf max stack on the
/// way out, and left the difference behind in the
/// maintained weight after `remove_one`.
fn strip_phantom_children(stack: &mut ItemStack) {
    if !has_phantom_children(stack) {
        return;
    }
    {
        let data = stack.data_mut();
        let inside = std::mem::take(&mut data.bundle_contents);
        let (kept, selected) = drop_phantoms(inside, data.bundle_selected.0);
        if kept.is_empty() {
            data.set_other("!minecraft:bundle_contents", None);
            data.set_other("minecraft:bundle_contents", Some(Tag::List(Vec::new())));
        }
        data.bundle_contents = kept;
        data.bundle_selected.0 = selected;
    }
    stack.tidy();
}

/// `drop_phantoms` plus cleaning each surviving stack's own
/// direct bundle children (see `strip_phantom_children`).
fn normalize_contents(inside: Vec<ItemStack>, selected: i32) -> (Vec<ItemStack>, i32) {
    let (mut kept, remapped) = drop_phantoms(inside, selected);
    for stack in &mut kept {
        strip_phantom_children(stack);
    }
    (kept, remapped)
}

/// `clean_stacks` against the item catalog, skipped outright
/// when the catalog is empty: that is the Bedrock view's
/// catalog on every live insert/remove/read, where cleaning
/// is a guaranteed no-op (its stamped weight divisors must
/// survive), yet `clean_stack` still hashed each stack's
/// item id for a `HashMap` lookup that could only miss —
/// once per content stack per read, plus once for the
/// offered stack per insert. A non-empty catalog cleans
/// exactly as before.
fn clean_against_catalog(stacks: &mut [ItemStack], items: &Items) -> bool {
    !items.component_defaults.is_empty()
        && crate::item_data::clean_stacks(stacks, &items.component_defaults)
}

/// Bedrock harmonization of the weight divisor the live view in
/// `src/items.rs` stamps as `minecraft:max_stack_size` on its
/// throwaway Horizon stacks (the view has no loaded catalog, so
/// `getWeight`'s `1 / max_stack` needs the divisor supplied):
/// an exact vanilla shulker box weighs the whole bundle
/// (divisor 1, matching the insert refusal above), a bundle
/// (plain or dyed, bare or `minecraft:` — the Bedrock view's
/// bundle set) weighs 1/16 empty, and everything else weighs
/// by its Bedrock vanilla max stack. In particular an empty
/// beehive/bee nest is NOT divisor 1: vanilla `getWeight`
/// returns 1 only for a non-empty `minecraft:bees` component
/// (see `has_bees`), and no Bedrock caller sets `bees`, so
/// forcing 1 made every reachable beehive fill a bundle.
/// Suffix lookalikes (`minecraft:notshulker_box`,
/// `mymod:red_shulker_box`, `minecraft:fake_bundle`,
/// `minecraft:silver_bundle`) likewise take their vanilla max
/// stack, consistent with the insert gate letting them in:
/// only the plain bundle and the sixteen dyed spellings weigh
/// 1/16, never any `*_bundle` suffix.
pub fn bedrock_weight_divisor(name: &str, vanilla_max_stack: i32) -> i32 {
    // One namespace parse decides all three answers: a
    // foreign id (which the insert gate lets in) weighs by
    // its vanilla max stack, an exact shulker box weighs
    // the whole bundle, and only the plain/dyed bundle
    // spellings weigh 1/16.
    let Some(path) = vanilla_path(name) else {
        return vanilla_max_stack.max(1);
    };
    if is_exact_shulker_path(path) {
        return 1;
    }
    let dyed = path
        .strip_suffix("_bundle")
        .is_some_and(|colour| DYE_COLOURS.contains(&colour));
    if path == "bundle" || dyed {
        16
    } else {
        vanilla_max_stack.max(1)
    }
}

/// `stack.get(BUNDLE_CONTENTS)`: the prototype's empty contents unless a
/// `!minecraft:bundle_contents` patch removed them, or the stack's own.
fn contents_of<'a>(items: &Items, stack: &'a ItemStack) -> Option<&'a [ItemStack]> {
    contents_of_with_info(registry_entry(items, &stack.item), stack)
}

fn contents_of_with_info<'a>(
    info: Option<&ItemInfo>,
    stack: &'a ItemStack,
) -> Option<&'a [ItemStack]> {
    let inside = stack.data().map_or(&[][..], |d| &d.bundle_contents[..]);
    // The registry `bundle` flag is the prototype carrier
    // (`is_bundle_item` reads it as exactly that), so it
    // decides even when the entry's `components` list omits
    // `minecraft:bundle_contents` -- the same report omission
    // `max_stack_with_info` already absorbs for the default
    // `minecraft:max_stack_size`. Reading the list alone made
    // a plain bundle read as `Missing` here (and weigh by its
    // leaf max stack of 1, a whole bundle per empty bundle,
    // in the weight walk) while `Contents::of` had just
    // accepted it as a bundle. Only an explicit removal
    // suppresses the prototype contents; a modelled value
    // beside that removal still wins through
    // `carries_component`, as before.
    let prototype_bundle = info.is_some_and(|item| item.bundle)
        && stack
            .data()
            .is_none_or(|data| data.other("!minecraft:bundle_contents").is_none());
    (prototype_bundle
        || stack.carries_component(info, "minecraft:bundle_contents"))
    .then_some(inside)
}

/// Effective value of a custom component on `stack`, including item prototype defaults
/// and `!component` removals. A patch carrying both `id` and
/// `!id` is one `PatchedDataComponentMap` entry, not two: the
/// value entry sorts after the removal in the patch compound,
/// so the value is the one that landed (the precedence
/// `contents_of` and `max_stack` already apply to their
/// modelled components, and `decode_component_patch` documents
/// for the modelled fields). Checking the removal first here
/// made a stack carrying both a non-empty `minecraft:bees`
/// value and `!minecraft:bees` weigh by its contents instead
/// of a whole bundle, and a custom bundle component with both
/// keys read as missing. The removal still wins over the
/// prototype default when no value entry is present.
fn custom_component_tag<'a>(items: &'a Items, stack: &'a ItemStack, id: &str) -> Option<&'a Tag> {
    custom_component_tag_with_info(registry_entry(items, &stack.item), stack, id)
}

fn custom_component_tag_with_info<'a>(
    info: Option<&'a ItemInfo>,
    stack: &'a ItemStack,
    id: &str,
) -> Option<&'a Tag> {
    if let Some(data) = stack.data() {
        if let Some(value) = data.other(id) {
            return Some(value);
        }
        // The weight walk calls this per stack (bees, then nested
        // contents, then leaf weight again), so the two hot ids
        // use literal removal keys instead of allocating
        // `format!("!{id}")` on every lookup.
        let removed = match id {
            "minecraft:bees" => data.other("!minecraft:bees").is_some(),
            "minecraft:bundle_contents" => {
                data.other("!minecraft:bundle_contents").is_some()
            }
            _ => data.other(&format!("!{id}")).is_some(),
        };
        if removed {
            return None;
        }
    }
    // Same guaranteed-miss skip for the prototype-default
    // map: most registry entries carry no custom components,
    // yet the bees check hashes its id against the empty map
    // for every leaf stack in the weight walk.
    info.and_then(|item| {
        (!item.custom_components.is_empty())
            .then(|| item.custom_components.get(id))
            .flatten()
    })
}

/// Decode a custom bundle component's `Tag::List` of `ItemStack.CODEC` entries,
/// checking each decoded item against the item registry.
fn decode_custom_list(items: &Items, tag: &Tag) -> Result<Vec<ItemStack>, CustomBundleError> {
    let Tag::List(entries) = tag else {
        return Err(CustomBundleError::UnsupportedFormat);
    };
    let mut stacks = Vec::with_capacity(entries.len());
    for entry in entries {
        let stack = crate::item_nbt::item_from_persistent_nbt_in(entry, &items.component_defaults)
            .ok_or(CustomBundleError::UnsupportedFormat)?;
        if registry_entry(items, &stack.item).is_none() {
            return Err(CustomBundleError::UnsupportedFormat);
        }
        stacks.push(stack);
    }
    Ok(stacks)
}

/// Nested bundle contents on `stack` for weighting, with the
/// registry entry already resolved by the caller: checks the
/// custom component first (when
/// `component != "minecraft:bundle_contents"`), then vanilla
/// `minecraft:bundle_contents`. The vanilla contents are
/// already modelled on the stack, so they are borrowed, not
/// cloned: the weight walk and the insert gate only read
/// them, and cloning every nested stack (two `Arc` bumps
/// each) on every weight computation was pure overhead on
/// the live insert/remove/validate paths. Only a decoded
/// custom list is owned.
fn nested_contents_of_with_info<'a>(
    items: &Items,
    info: Option<&ItemInfo>,
    stack: &'a ItemStack,
    component: &str,
) -> Result<Option<std::borrow::Cow<'a, [ItemStack]>>, CustomBundleError> {
    if component != BundleSpec::VANILLA.component
        && let Some(tag) = custom_component_tag_with_info(info, stack, component)
    {
        return Ok(Some(std::borrow::Cow::Owned(decode_custom_list(
            items, tag,
        )?)));
    }
    if let Some(inside) = contents_of_with_info(info, stack) {
        return Ok(Some(std::borrow::Cow::Borrowed(inside)));
    }
    Ok(None)
}

/// `stack.getOrDefault(BEES, List.of())` is non-empty. Vanilla
/// `BundleContents.getWeight` checks this before the bundle
/// component, so a stack carrying both (crafted components)
/// weighs a whole bundle, not its contents plus 1/16.
fn has_bees(info: Option<&ItemInfo>, stack: &ItemStack) -> bool {
    custom_component_tag_with_info(info, stack, "minecraft:bees")
        .is_some_and(|b| matches!(b, Tag::List(l) if !l.is_empty()))
}

/// Single non-bundle item weight `1 / max_stack`. Both callers
/// (`contents_weight_for`, `item_weight_for`) have already run
/// vanilla `getWeight`'s bees check before reaching the leaf,
/// so re-checking `has_bees` here repeated its component scans
/// and registry lookups for every leaf stack in the walk.
fn leaf_item_weight(
    info: Option<&ItemInfo>,
    stack: &ItemStack,
) -> Result<Fraction, CustomBundleError> {
    leaf_weight_from_max(max_stack_with_info(info, stack))
}

/// Leaf weight for an already-resolved max stack: the insert
/// path resolves it once and reuses the same value for the
/// merge stackability gate below, instead of paying
/// `max_stack_with_info`'s component scans a second time.
fn leaf_weight_from_max(max: u32) -> Result<Fraction, CustomBundleError> {
    let max = i32::try_from(max).map_err(|_| CustomBundleError::Weight)?;
    Ok(Fraction::new(1, max)?)
}

/// Iterative `BundleContents.computeContentWeight` with no recursion depth cutoff,
/// preserving vanilla's exact evaluation order and checked `Fraction` arithmetic.
fn contents_weight_for<'a>(
    items: &Items,
    inside: &'a [ItemStack],
    component: &str,
) -> Result<Fraction, CustomBundleError> {
    // Empty contents weigh exactly zero and hold no stack
    // that could error: answer without building the frame
    // stack below. This is the empty-bundle read/insert/remove
    // path (`of`/`from_items` on an empty bundle, and
    // `item_weight_for` on an offered or removed empty
    // bundle, whose nested contents are this empty slice).
    if inside.is_empty() {
        return Ok(Fraction::ZERO);
    }
    struct Frame<'a> {
        /// Borrowed for the root frame (the caller's contents,
        /// read-only here) and for modelled vanilla contents
        /// nested under a borrowed frame, whose stacks live
        /// inside a caller-owned stack for the whole walk;
        /// owned only for a decoded custom list, and for
        /// modelled contents nested under such an owned frame.
        items: std::borrow::Cow<'a, [ItemStack]>,
        index: usize,
        total: Fraction,
        /// Count of the parent stack that owns this nested frame (unused for root frame).
        parent_count: i32,
        prototype: Option<std::sync::Arc<str>>,
    }
    // The root frame lives inline: contents of leaves, bees
    // and empty nested bundles (the only nested bundle the
    // live insert gate lets in) never push a second frame,
    // yet the frame vec allocated on every non-empty weight
    // walk -- every `of`/`from_items` read on the live
    // insert/remove path. The vec is paid only when a filled
    // nested bundle (or an inherited custom list) actually
    // pushes its frame. Storage only: the loop below, its
    // evaluation order and its checked arithmetic are
    // unchanged.
    enum FrameStack<'a> {
        Empty,
        One(Frame<'a>),
        Many(Vec<Frame<'a>>),
    }
    impl<'a> FrameStack<'a> {
        fn frames(&self) -> &[Frame<'a>] {
            match self {
                Self::Empty => &[],
                Self::One(frame) => std::slice::from_ref(frame),
                Self::Many(frames) => frames,
            }
        }
        fn is_empty(&self) -> bool {
            self.frames().is_empty()
        }
        fn last(&self) -> Option<&Frame<'a>> {
            self.frames().last()
        }
        fn last_mut(&mut self) -> Option<&mut Frame<'a>> {
            match self {
                Self::Empty => None,
                Self::One(frame) => Some(frame),
                Self::Many(frames) => frames.last_mut(),
            }
        }
        fn push(&mut self, frame: Frame<'a>) {
            match std::mem::replace(self, Self::Empty) {
                Self::Empty => *self = Self::One(frame),
                Self::One(root) => *self = Self::Many(vec![root, frame]),
                Self::Many(mut frames) => {
                    frames.push(frame);
                    *self = Self::Many(frames);
                }
            }
        }
        fn pop(&mut self) -> Option<Frame<'a>> {
            match std::mem::replace(self, Self::Empty) {
                Self::Empty => None,
                Self::One(frame) => Some(frame),
                Self::Many(mut frames) => {
                    let frame = frames.pop();
                    *self = Self::Many(frames);
                    frame
                }
            }
        }
    }
    let mut stack = FrameStack::One(Frame {
        items: std::borrow::Cow::Borrowed(inside),
        index: 0,
        total: Fraction::ZERO,
        parent_count: 1,
        prototype: None,
    });
    let base = one_sixteenth();
    // Action computed under the top frame's borrow, applied
    // after it ends: pushing/checking the frame stack while
    // `last_mut` is live does not borrow-check.
    enum Action<'a> {
        Skip,
        Add(Fraction),
        Push(Frame<'a>),
    }
    while !stack.is_empty() {
        if stack.last().expect("non-empty").index
            >= stack.last().expect("non-empty").items.len()
        {
            let finished = stack.pop().expect("non-empty frame stack");
            if let Some(parent) = stack.last_mut() {
                let item_w = finished.total.checked_add(base)?;
                let stacked = item_w.checked_multiply(Fraction::new(finished.parent_count, 1)?)?;
                parent.total = parent.total.checked_add(stacked)?;
            } else {
                return Ok(finished.total);
            }
            continue;
        }
        let action = {
            let frame = stack.last_mut().expect("non-empty");
            let index = frame.index;
            frame.index += 1;
            // A borrowed frame's slice is caller-owned for
            // `'a`, so copying it out lets a nested modelled
            // contents slice keep that lifetime and enter its
            // frame borrowed below. The walk previously cloned
            // every filled nested bundle's contents vec (an
            // allocation plus two `Arc` bumps per stack, at
            // every nesting level) into the child frame, even
            // though `nested_contents_of_with_info` had just
            // borrowed it read-only and the parent stack
            // outlives the whole walk. An owned frame (a
            // decoded custom list) keeps the clone, since its
            // stacks have no `'a` owner to borrow from.
            let borrowed_items: Option<&'a [ItemStack]> = match &frame.items {
                std::borrow::Cow::Borrowed(slice) => Some(*slice),
                std::borrow::Cow::Owned(_) => None,
            };
            let item = &frame.items[index];
            if is_empty_stack(item) {
                Action::Skip
            } else {
                let count =
                    i32::try_from(item.count).map_err(|_| CustomBundleError::Weight)?;
                // One registry resolution per stack, reused by
                // the bees, nested-contents, prototype-cycle
                // and leaf-weight checks below.
                let info = registry_entry(items, &item.item);
                if has_bees(info, item) {
                    // getWeight's bees check precedes the bundle
                    // component: contents are not weighed at all.
                    Action::Add(
                        Fraction::ONE.checked_multiply(Fraction::new(count, 1)?)?,
                    )
                } else {
                    // One nested-contents resolution, as before;
                    // only its storage differs by parent frame
                    // (see `borrowed_items` above): borrowed
                    // modelled contents stay borrowed, a decoded
                    // custom list moves, and modelled contents
                    // under an owned frame clone as before.
                    let nested = match borrowed_items {
                        Some(slice) => nested_contents_of_with_info(
                            items,
                            info,
                            &slice[index],
                            component,
                        )?,
                        None => nested_contents_of_with_info(items, info, item, component)?
                            .map(|nested| std::borrow::Cow::Owned(nested.into_owned())),
                    };
                    if let Some(nested) = nested {
                        // Only an inherited custom list can introduce
                        // an unbounded edge.
                        let prototype = (component != BundleSpec::VANILLA.component
                            && item.data().is_none_or(|d| {
                                d.other(component).is_none()
                                    && d.other(&format!("!{component}")).is_none()
                            })
                            && info.is_some_and(|info| {
                                !info.custom_components.is_empty()
                                    && info.custom_components.contains_key(component)
                            }))
                        .then(|| item.item.clone());
                        if nested.is_empty() && prototype.is_none() {
                            // An empty nested bundle (the only nested
                            // bundle the live insert gate lets in)
                            // weighs exactly the 1/16 base per piece:
                            // add it directly instead of pushing a
                            // frame that immediately pops (and cloning
                            // the empty contents into it). The checked
                            // arithmetic is the frame path's own --
                            // `(ZERO + base) * count` -- so overflow
                            // behaviour is unchanged. An inherited
                            // custom empty list (`prototype` set) keeps
                            // the frame path, so the active-cycle
                            // rejection on push is unchanged too.
                            Action::Add(
                                base.checked_multiply(Fraction::new(count, 1)?)?,
                            )
                        } else {
                            Action::Push(Frame {
                                prototype,
                                items: nested,
                                index: 0,
                                total: Fraction::ZERO,
                                parent_count: count,
                            })
                        }
                    } else {
                        let w = leaf_item_weight(info, item)?;
                        Action::Add(w.checked_multiply(Fraction::new(count, 1)?)?)
                    }
                }
            }
        };
        match action {
            Action::Skip => {}
            Action::Add(stacked) => {
                let frame = stack.last_mut().expect("non-empty");
                frame.total = frame.total.checked_add(stacked)?;
            }
            Action::Push(frame) => {
                if frame.prototype.is_some()
                    && stack.frames().iter().any(|f| f.prototype == frame.prototype)
                {
                    return Err(CustomBundleError::UnsupportedFormat);
                }
                stack.push(frame);
            }
        }
    }
    Ok(Fraction::ZERO)
}

/// `BundleContents.getWeight` for one item (excluding its stack count), iterative.
fn item_weight_for(
    items: &Items,
    stack: &ItemStack,
    component: &str,
) -> Result<Fraction, CustomBundleError> {
    let info = registry_entry(items, &stack.item);
    if has_bees(info, stack) {
        return Ok(Fraction::ONE);
    }
    if let Some(nested) = nested_contents_of_with_info(items, info, stack, component)? {
        return Ok(contents_weight_for(items, &nested, component)?.checked_add(one_sixteenth())?);
    }
    leaf_item_weight(info, stack)
}

/// `BundleContents.computeContentWeight` returns an error when its fraction
/// arithmetic exceeds Java's integer bounds. The weight may exceed one.
pub(crate) fn valid_contents_weight(items: &Items, inside: &[ItemStack]) -> bool {
    contents_weight_for(items, inside, BundleSpec::VANILLA.component).is_ok()
}

/// `BundleItem.onDestroyed` (`ItemStack.onDestroyed` for a bundle): the stack
/// is emptied and every stack it held comes back as its own item copy, which
/// `ItemUtils.onContainerDestroyed` drops where the entity lay.
#[cfg(test)]
pub(crate) fn destroyed(stack: &mut ItemStack) -> Vec<ItemStack> {
    // Read first: a write copies the components a clone still shares.
    // Empty contents alone do not skip the `set(EMPTY)` below: a
    // leftover removal or stale selection on an already-empty
    // bundle must still be cleared, or it reads back as `Missing`
    // (and weighs by its leaf max stack when nested) instead of
    // as the empty bundle destruction landed.
    if stack.extra.as_deref().is_none_or(|data| {
        data.bundle_contents.is_empty()
            && data.bundle_selected.0 == -1
            && data.other("!minecraft:bundle_contents").is_none()
    }) {
        return Vec::new();
    }
    let Some(data) = stack.extra.as_mut().map(std::sync::Arc::make_mut) else {
        return Vec::new();
    };
    // `set(BUNDLE_CONTENTS, BundleContents.EMPTY)`: no contents and no
    // selected index left.
    let mut spilled = std::mem::take(&mut data.bundle_contents);
    spilled.retain(|stack| !is_empty_stack(stack));
    for child in &mut spilled {
        strip_phantom_children(child);
    }
    data.bundle_selected = BundleSelected(-1);
    // `set(BUNDLE_CONTENTS, EMPTY)` lands the component: a
    // leftover `!minecraft:bundle_contents` removal would make
    // the emptied bundle read back as `Missing` (and weigh by
    // its leaf max stack, not 1/16, when nested). The explicit
    // empty-list marker is what lands it on an item whose
    // prototype does not carry the component (a crafted
    // carrier): the modelled empty vec alone reads as no
    // component there, so `tidy` dropped the box and the
    // emptied carrier read back `Missing`/leaf-weighted, the
    // same loss `strip_phantom_children` already guards.
    data.set_other("!minecraft:bundle_contents", None);
    data.set_other("minecraft:bundle_contents", Some(Tag::List(Vec::new())));
    stack.tidy();
    spilled
}

/// Parameterized destruction drop for any bundle component: empties the component
/// and returns all contained stacks. Leaves `stack` untouched on error; an
/// already-empty component is still landed (see `destroyed`), including one
/// whose patch only carries the removal entry.
#[cfg(test)]
pub(crate) fn destroyed_for(
    items: &Items,
    stack: &mut ItemStack,
    spec: BundleSpec<'_>,
) -> Result<Vec<ItemStack>, CustomBundleError> {
    let _ = spec.capacity()?;
    if spec.is_vanilla_component() {
        // Parity with the generalized path below (and `of`): a
        // stack that never carried `minecraft:bundle_contents`
        // — no prototype component, no value entry, no modelled
        // contents, and not even the removal entry the empty
        // landing below exists for — is `Missing` and stays
        // untouched. Delegating straight to `destroyed` read it
        // as an already-empty bundle (`Ok`, no spill) and
        // silently cleared a stale selection on a stack `of`
        // refuses to read at all.
        let carried = contents_of(items, stack).is_some()
            || stack
                .data()
                .is_some_and(|d| d.other("!minecraft:bundle_contents").is_some());
        if !carried {
            return Err(CustomBundleError::Missing);
        }
        let mut spilled = destroyed(stack);
        // Parity with the generalized spill, which reaches its
        // contents through `of` and so hands back children
        // cleaned of prototype-equal patches: the vanilla spill
        // read the modelled contents raw, so a child decoded
        // without the registry kept e.g. `max_stack_size: 64`
        // on stone, a patch vanilla's `applyPatch` never lands
        // and a re-read through `of` would silently drop.
        if clean_against_catalog(&mut spilled, items) {
            // Cleaning re-decodes a stack's patch, which can
            // reintroduce phantom bundle children (as in `of`).
            for child in &mut spilled {
                strip_phantom_children(child);
            }
        }
        return Ok(spilled);
    }
    let mut contents = match CustomBundleContents::of(items, stack, spec) {
        Ok(contents) => contents,
        // The removal entry alone reads as `Missing`, but the
        // stack did carry the component: destruction lands the
        // empty contents over it, as the vanilla path does. A
        // stack that never carried it stays `Missing`.
        Err(CustomBundleError::Missing)
            if stack
                .data()
                .is_some_and(|d| d.other(&format!("!{}", spec.component)).is_some()) =>
        {
            CustomBundleContents::from_items(items, Vec::new(), spec)?
        }
        Err(error) => return Err(error),
    };
    let spilled = std::mem::take(&mut contents.items);
    contents.weight = Fraction::ZERO;
    contents.store(items, stack)?;
    Ok(spilled)
}

/// Generalized `BundleContents.Mutable`, parameterized by component id and capacity multiplier.
pub struct CustomBundleContents {
    /// Borrowed for the vanilla component (the only
    /// production spec): `of`/`from_items` run on every live
    /// bundle insert/remove/read, and boxing the constant
    /// `minecraft:bundle_contents` allocated a fresh copy of
    /// it each time. A custom component (test-only spec)
    /// stays owned, since its id may borrow a shorter life.
    component: std::borrow::Cow<'static, str>,
    capacity: Fraction,
    items: Vec<ItemStack>,
    weight: Fraction,
    /// `selectedItem`: an index into `items`, -1 for none. Preserved by
    /// `of` from the stack's `bundle_selected`; the Bedrock view in
    /// `src/items.rs` reads it back via `selected()` after
    /// insert/remove instead of deciding selection locally.
    selected: i32,
}

impl CustomBundleContents {
    /// Build bundle contents from an explicit list of items under `spec`, validating
    /// capacity and computing the initial weight once.
    pub fn from_items(
        items: &Items,
        inside: Vec<ItemStack>,
        spec: BundleSpec<'_>,
    ) -> Result<Self, CustomBundleError> {
        let capacity = spec.capacity()?;
        let (mut inside, _) = normalize_contents(inside, -1);
        // Parity with `of`: children decoded without the item
        // registry can carry a patch entry equal to the item's
        // prototype (e.g. `max_stack_size: 64` on stone), which
        // vanilla's `applyPatch` never lands. Left in place it
        // made the stack a different stack from its plain twin,
        // so a plain offered stack would not merge into it and
        // `remove_one` handed the patch back out. Cleaning is a
        // no-op against the empty catalog the Bedrock view
        // passes, so its stamped weight divisors survive.
        if clean_against_catalog(&mut inside, items) {
            // Cleaning re-decodes a stack's patch, which can
            // reintroduce phantom bundle children the read
            // normalization already stripped (as in `of`).
            for stack in &mut inside {
                strip_phantom_children(stack);
            }
        }
        let weight = contents_weight_for(items, &inside, spec.component)?;
        Ok(Self {
            component: spec.stored_component(),
            capacity,
            items: inside,
            weight,
            selected: -1,
        })
    }

    /// Read and materialize a stack's bundle contents under `spec`.
    pub fn of(
        items: &Items,
        stack: &ItemStack,
        spec: BundleSpec<'_>,
    ) -> Result<Self, CustomBundleError> {
        let mut contents = Self::from_stack_raw(items, stack, spec)?;
        if clean_against_catalog(&mut contents.items, items) {
            // Cleaning re-decodes a stack's patch, which can
            // reintroduce phantom bundle children the read
            // normalization already stripped.
            for stack in &mut contents.items {
                strip_phantom_children(stack);
            }
            contents.weight = contents_weight_for(items, &contents.items, &contents.component)?;
        }
        Ok(contents)
    }

    fn from_stack_raw(
        items: &Items,
        stack: &ItemStack,
        spec: BundleSpec<'_>,
    ) -> Result<Self, CustomBundleError> {
        let capacity = spec.capacity()?;
        let (inside, selected) = if spec.is_vanilla_component() {
            let inside = contents_of(items, stack)
                .ok_or(CustomBundleError::Missing)?
                .to_vec();
            let selected = stack.data().map_or(-1, |d| d.bundle_selected.0);
            (inside, selected)
        } else {
            let tag = custom_component_tag(items, stack, spec.component)
                .ok_or(CustomBundleError::Missing)?;
            let inside = decode_custom_list(items, tag)?;
            (inside, -1)
        };
        // Phantom empty stacks drop out and `selected` remaps
        // onto the same surviving stack: a stale/crafted index
        // outside the contents (or naming a phantom) must not
        // survive `of`, or the Bedrock view would adopt and
        // re-store it after insert/remove and `remove_one`
        // would silently fall back to the front stack while a
        // selection appeared to exist.
        let (inside, selected) = normalize_contents(inside, selected);
        let weight = contents_weight_for(items, &inside, spec.component)?;
        Ok(Self {
            component: spec.stored_component(),
            capacity,
            items: inside,
            weight,
            selected,
        })
    }

    /// `getMaxAmountToAdd` for `stack`'s kind of item against `self.capacity`.
    /// Not production-live (see the module header): retained
    /// `pub` only for compiled-but-unreached wrappers in
    /// `src/items.rs`/`src/containers.rs` (the containers one
    /// via the unreached `pot_hand_insert`/`pot_insert` chain).
    pub fn room_for(&self, items: &Items, stack: &ItemStack) -> Result<u32, CustomBundleError> {
        let weight = item_weight_for(items, stack, &self.component)?;
        self.room_amount(weight)
    }

    /// `getMaxAmountToAdd` quotient for one piece weighing
    /// `weight`: remaining capacity over piece weight, floored
    /// at 0. Single owner for `room_for` and the insert gate.
    fn room_amount(&self, weight: Fraction) -> Result<u32, CustomBundleError> {
        let remaining = self.capacity.checked_subtract(self.weight)?;
        let quotient = remaining.checked_divide_by(weight)?;
        Ok(quotient.int_value().max(0) as u32)
    }

    /// `tryInsert`: what fits moves to the front, merged with its kind and split at `max_stack`
    /// as needed. Leaves contents untouched on error. Test-only:
    /// production inserts through `try_insert_with_limit` (see
    /// the module header), so this wrapper must not stay `pub`
    /// and read as a second live insert path.
    #[cfg(test)]
    pub(crate) fn try_insert(
        &mut self,
        items: &Items,
        stack: &mut ItemStack,
        fits: bool,
    ) -> Result<u32, CustomBundleError> {
        let limit = max_stack(items, stack).max(1);
        Ok(self.try_insert_with_limit(items, stack, fits, limit)?.0)
    }

    /// `tryInsert` with an explicit chunk stack limit, returning
    /// `(inserted, merged_index)` where `merged_index` is the
    /// pre-insert index in `items()` of the stack merged into
    /// (`None` for a fresh kind). Bedrock harmonization: the
    /// caller's view weighs an empty nested bundle 1/16 via a
    /// `max_stack_size` of 16 while its real stack limit is 1, so
    /// weight divisor and chunk limit must not be conflated; the
    /// merge index lets the caller keep the merged stack's
    /// Bedrock identity for the inserted chunks. `fits` is the
    /// caller's extra gate (mod hook answer); vanilla's own
    /// `canItemBeInBundle` is decided here in full, so a shulker
    /// box and a stack carrying non-empty bundle contents are
    /// refused even when the caller passes `fits: true`
    /// — the Bedrock view in `src/items.rs` does exactly that,
    /// and a shulker's full-bundle weight alone let one in,
    /// while a non-empty nested bundle's contents-plus-1/16
    /// weight fit an empty bundle and only the view's own
    /// pre-check kept it out.
    pub fn try_insert_with_limit(
        &mut self,
        items: &Items,
        stack: &mut ItemStack,
        fits: bool,
        stack_limit: u32,
    ) -> Result<(u32, Option<usize>), CustomBundleError> {
        if is_empty_stack(stack) || !fits || !vanilla_fits_inside_container_items(stack) {
            return Ok((0, None));
        }
        // Parity with `from_items`/`of`, which clean the stacks
        // already inside: an offered stack decoded without the
        // registry can carry a patch entry equal to its
        // prototype (e.g. `max_stack_size: 64` on stone), which
        // vanilla's `applyPatch` never lands. Uncleaned, it
        // would not merge into its plain twin already inside
        // and the inserted chunks would store (and `remove_one`
        // hand back) a patch a re-read through `of` then
        // silently drops. Clean a clone for the gate, weight,
        // merge identity and inserted chunks; the offered
        // remainder itself stays untouched apart from its
        // count. Cleaning is a no-op against the empty catalog
        // the Bedrock view passes, so its stamped weight
        // divisors and provenance tags survive.
        // The clone is only paid when cleaning or stripping
        // can actually change the offered stack: against the
        // empty catalog cleaning is a guaranteed no-op, and a
        // stack with no phantom children strips to itself, so
        // on the Bedrock view's path the gate, weight and
        // merge identity borrow the offered stack directly
        // and a refused or single-chunk merge insert clones
        // nothing (the clone's two `Arc` bumps were paid on
        // every click, full-bundle refusals included). A
        // fresh or multi-chunk insert materializes the
        // template once, below.
        let offered: std::borrow::Cow<'_, ItemStack> =
            if items.component_defaults.is_empty() && !has_phantom_children(stack) {
                std::borrow::Cow::Borrowed(stack)
            } else {
                let mut offered = stack.clone();
                let _ = clean_against_catalog(std::slice::from_mut(&mut offered), items);
                // Phantom children strip unconditionally, not only when
                // cleaning changed something: the stacks already inside
                // were normalized at construction (phantom children
                // dropped, the explicit-empty marker landed), so an
                // offered twin still carrying its `air`/x0 children read
                // as a different stack to the same-components merge
                // below and landed beside its identical twin instead of
                // merging into it. Cleaning is a no-op against the
                // Bedrock view's empty catalog, so gating the strip on
                // it left the phantoms in the merge identity on exactly
                // that path; stripping after cleaning also covers the
                // phantom children cleaning's patch re-decode can
                // reintroduce (as in `of`). The gate and weight already
                // read a phantom-only carrier as the empty component,
                // and the marker keeps that weight, so only the merge
                // identity changes.
                strip_phantom_children(&mut offered);
                std::borrow::Cow::Owned(offered)
            };
        // One resolution of the offered stack for the gate,
        // the weight and the merge stackability check below:
        // the gate resolved the registry entry and the nested
        // contents, `item_weight_for` then resolved both
        // again (plus the bees scans), and the merge check
        // resolved the entry a third time and re-ran
        // `max_stack_with_info` the leaf weight had just run
        // -- up to three `Items::get` lookups (each allocating
        // a normalized id for a bare name) and two
        // `carries_component` scan sets per insert click.
        // The evaluation order is unchanged: the vanilla gate
        // still refuses a filled bundle before any weight is
        // computed (a bees carrier included), and under a
        // custom spec a bees carrier still weighs a whole
        // bundle without its custom list being decoded, so a
        // malformed custom payload beside non-empty bees
        // cannot error the insert.
        let info = registry_entry(items, &offered.item);
        let vanilla = &*self.component == BundleSpec::VANILLA.component;
        let bees = has_bees(info, &offered);
        let nested = if vanilla || !bees {
            nested_contents_of_with_info(items, info, &offered, &self.component)?
        } else {
            None
        };
        // `canItemBeInBundle`'s second half, under the vanilla
        // spec (the only production spec): the offered stack's
        // own `minecraft:bundle_contents` must be empty — an
        // empty bundle inserts at 1/16, a filled one never
        // does, whatever item carries the component. The
        // demoted generalized surface keeps its nested-custom-
        // bundle inserts, so the gate is vanilla-only.
        if vanilla
            && nested
                .as_deref()
                .is_some_and(|inside| inside.iter().any(|s| !is_empty_stack(s)))
        {
            return Ok((0, None));
        }
        // `getWeight` order, as `item_weight_for`: bees first,
        // then nested contents plus 1/16, then the leaf. The
        // leaf's max stack is kept for the merge gate; the
        // bees/nested branches never resolve it here, exactly
        // as before (the merge gate resolves it only once the
        // room check below has passed).
        let mut offered_max_stack = None;
        let weight = if bees {
            Fraction::ONE
        } else if let Some(nested) = &nested {
            contents_weight_for(items, nested, &self.component)?
                .checked_add(one_sixteenth())?
        } else {
            let max = max_stack_with_info(info, &offered);
            offered_max_stack = Some(max);
            leaf_weight_from_max(max)?
        };
        let room = self.room_amount(weight)?;
        let amount = offered.count.min(room);
        if amount == 0 {
            return Ok((0, None));
        }
        let mut limit = stack_limit.max(1);
        if !vanilla {
            limit = limit.min(99);
        }
        // Vanilla `findStackIndex` merges exactly when
        // `ItemStack.isStackable()`: max stack > 1 and (not
        // damageable or not damaged), where damageable is
        // `has(MAX_DAMAGE) && !has(UNBREAKABLE)`. The chunk
        // limit alone is not stackability: a caller limit past
        // an unstackable stack's own max of 1 must not merge
        // it into its twin, while limit 1 still never merges,
        // keeping the Bedrock view's empty nested bundles
        // (divisor 16, real limit 1) apart. An undamaged
        // damageable stack with a raised `max_stack_size`
        // therefore DOES merge, as does a damaged stack that is
        // not damageable at all (crafted `damage` on stone) or is
        // unbreakable; only a damaged damageable one is refused.
        // The Bedrock view's empty catalog reports no damage, so
        // its limit gate (vanilla max-stack, 1 for tools) keeps
        // deciding there. `findStackIndex` also has no
        // count-below-limit gate: the FIRST same-components stack
        // is the merge target even when it already sits at/over
        // the chunk limit (weight divisor above the limit, or
        // crafted overfull contents) — the split below re-chunks
        // the total, and the merge index keeps the existing
        // stack's Bedrock identity for the inserted chunks.
        // The damageable scans run only once the limit and
        // max-stack gates pass: at limit 1 (the Bedrock
        // view's empty nested bundles, every such insert) or
        // max stack 1 they were paid for a merge that could
        // never happen. Pure checks, so the answer is the
        // same in either order.
        let merge = if limit > 1
            && offered_max_stack
                .unwrap_or_else(|| max_stack_with_info(info, &offered))
                > 1
            && (offered.damage == 0
                || !offered.carries_component(info, "minecraft:max_damage")
                || offered.carries_component(info, "minecraft:unbreakable"))
        {
            self.items
                .iter()
                .position(|s| s.same_item_same_components(&offered))
        } else {
            None
        };
        let existing = merge.map_or(0, |i| self.items[i].count);
        let total = u64::from(amount) + u64::from(existing);
        let chunks = total.div_ceil(u64::from(limit));
        let front = ((total - 1) % u64::from(limit)) as u32 + 1;
        // Vanilla `Mutable.tryInsert` maintains the weight
        // incrementally (`weight.add(getWeight(stack) * amount)`);
        // recomputing from the chunk list in prepend order would
        // re-sum in a different order, and checked `Fraction`
        // overflow is order-sensitive, so an insert vanilla
        // accepts could fail here. Merge/split does not change
        // the total count, so the delta is exactly `amount`.
        let amount_i32 = i32::try_from(amount).map_err(|_| CustomBundleError::Weight)?;
        let new_weight = self
            .weight
            .checked_add(weight.checked_multiply(Fraction::new(amount_i32, 1)?)?)?;
        // Reserve the chunk slots before mutating anything: a
        // crafted tiny weight (huge `max_stack_size`) with a
        // chunk limit of 1 can ask for billions of chunks, and
        // a panicking `reserve` after the weight update would
        // leave contents and weight disagreeing (and the merge
        // stack already removed). Allocation failure is a
        // clean refusal with contents and offered stack intact,
        // like the weight-overflow refusals above. Only the
        // net growth needs slots: a merge removes its target
        // before the chunks land, so reserving all `chunks`
        // slots reallocates (and can spuriously refuse) a
        // merge insert whose final length fits the capacity
        // already held -- the common front-merge below needs
        // no new slot at all.
        let chunks = usize::try_from(chunks).map_err(|_| CustomBundleError::Weight)?;
        self.items
            .try_reserve(chunks - usize::from(merge.is_some()))
            .map_err(|_| CustomBundleError::Weight)?;
        self.weight = new_weight;
        // Front merge into a single chunk (the common insert):
        // the merged stack is already at the front with the
        // exact components the gate read, so growing it in
        // place is the whole surgery. The general path below
        // removed it, cloned the offered template over it and
        // rotated the whole contents back -- two full shifts
        // plus a clone per insert, and the surviving stack
        // silently took the offered stack's provenance
        // `stack_id` instead of keeping the merged stack's
        // identity the merge index exists to preserve.
        // Selection needs no remap: the selected stack either
        // is this front stack or shifts by one chunk less the
        // removed merge target before it, a net zero.
        if merge == Some(0) && chunks == 1 {
            self.items[0].count = front;
            stack.count -= amount;
            return Ok((amount, merge));
        }
        // Keep `selected` naming the same stack across the
        // front-insert: the Bedrock view preserves the selection
        // through insert (`adopt_horizon` reads `selected()`
        // back), and this insert splits into `chunks` front
        // stacks (Bedrock harmonization, not vanilla's single
        // merged stack), so keeping the numeric index would
        // silently retarget the selection onto an inserted chunk
        // (or, when the merge target itself was selected, onto
        // whatever slid into its old slot) and the next
        // `remove_one` would output the wrong stack. The merged
        // stack lands as the front chunks, so a selected merge
        // target selects chunk 0; any other selected stack
        // shifts by the chunk count, less one when the removed
        // merge target sat before it.
        if self.selected >= 0 {
            self.selected = match merge {
                Some(i) if i as i64 == i64::from(self.selected) => 0,
                _ => {
                    let shift = chunks as i64
                        - i64::from(
                            merge.is_some_and(|i| (i as i64) < i64::from(self.selected)),
                        );
                    i32::try_from(i64::from(self.selected) + shift).unwrap_or(-1)
                }
            };
        }
        // Single-chunk merge into a stack behind the front
        // (the front case returned above): growing the merge
        // target in place and rotating only the prefix up to
        // it lands it in front with the stacks behind it
        // unmoved. The general path below removed the target
        // (shifting the tail left), pushed it back and
        // rotated the whole contents right -- every stack
        // moved, however near the front the target sat. Order,
        // selection (remapped above), weight and the merged
        // stack's provenance identity are exactly the general
        // path's; no slot is reserved for a merge, so the
        // buffer neither grows nor moves.
        if chunks == 1
            && let Some(i) = merge
        {
            self.items[i].count = front;
            self.items[..=i].rotate_right(1);
            stack.count -= amount;
            return Ok((amount, merge));
        }
        // A single fresh chunk is the materialized template
        // itself, moved to the front: cloning it for the
        // chunk and dropping the template paid a second clone
        // on the common fresh-kind insert. Selection was
        // remapped above exactly as the general path leaves
        // it, and the chunk keeps the offered stack's
        // components and provenance `stack_id`, as the clone
        // did.
        if merge.is_none() && chunks == 1 {
            let mut first = offered.into_owned();
            first.count = front;
            self.items.push(first);
            self.items.rotate_right(1);
            stack.count -= amount;
            return Ok((amount, merge));
        }
        let merged = merge.map(|i| self.items.remove(i));
        // The inserted chunks are the empty/clean bundle the
        // gate and weight read, not the offered stack's phantom
        // children or prototype-equal patch (`offered` was
        // cleaned and stripped above, before the gate); the
        // offered remainder itself is untouched. A merge
        // target matched those exact components, so it is
        // already that clean stack: reuse it as the front
        // chunk instead of cloning the template over it, so
        // the merged stack keeps its provenance `stack_id`
        // (and one clone per merge insert is saved).
        let template = offered.into_owned();
        let mut first = merged.unwrap_or_else(|| template.clone());
        first.count = front;
        self.items.push(first);
        // The template itself is the last chunk, moved
        // instead of cloned-and-dropped: `chunks >= 2` here
        // (a single chunk merged above or returned as the
        // fresh template), so the middle clones plus the
        // moved template are exactly the remaining chunks,
        // in the same order and with the same provenance.
        for _ in 1..chunks - 1 {
            let mut part = template.clone();
            part.count = limit;
            self.items.push(part);
        }
        let mut last = template;
        last.count = limit;
        self.items.push(last);
        self.items.rotate_right(chunks);
        stack.count -= amount;
        Ok((amount, merge))
    }

    /// Maintained weight after removing `count` pieces of
    /// `stack`: subtract exactly that stack's weight (vanilla
    /// `Mutable` incremental maintenance; re-summing the
    /// remainder could overflow checked `Fraction` arithmetic
    /// in an order vanilla never sums).
    fn subtract_stack_weight(
        &self,
        items: &Items,
        stack: &ItemStack,
        count: u32,
    ) -> Result<Fraction, CustomBundleError> {
        let count = i32::try_from(count).map_err(|_| CustomBundleError::Weight)?;
        let delta = item_weight_for(items, stack, &self.component)?
            .checked_multiply(Fraction::new(count, 1)?)?;
        Ok(self.weight.checked_subtract(delta)?)
    }

    /// `removeOne`: the selected stack, else the first; nothing is selected after.
    pub fn remove_one(&mut self, items: &Items) -> Result<Option<ItemStack>, CustomBundleError> {
        if self.items.is_empty() {
            return Ok(None);
        }
        let at =
            usize::try_from(self.selected).map_or(0, |i| if i < self.items.len() { i } else { 0 });
        let new_weight =
            self.subtract_stack_weight(items, &self.items[at], self.items[at].count)?;
        let stack = self.items.remove(at);
        self.weight = new_weight;
        self.selected = -1;
        Ok(Some(stack))
    }

    /// Automation extraction from slot 0: takes up to `max` items from the front stack,
    /// ignoring UI selection and preserving any remainder (including overfull stacks).
    #[cfg(test)]
    pub(crate) fn extract_front(
        &mut self,
        items: &Items,
        max: u32,
    ) -> Result<Option<ItemStack>, CustomBundleError> {
        if self.items.is_empty() || max == 0 {
            return Ok(None);
        }
        let take = self.items[0].count.min(max);
        // Incremental weight, as in `remove_one`.
        let new_weight = self.subtract_stack_weight(items, &self.items[0], take)?;
        let mut out = self.items[0].clone();
        out.count = take;
        if take == self.items[0].count {
            self.items.remove(0);
        } else {
            self.items[0].count -= take;
        }
        self.weight = new_weight;
        self.selected = -1;
        Ok(Some(out))
    }

    /// `getSelectedItemIndex`: the index `of` preserved from the
    /// stack's `bundle_selected`, read back by the Bedrock view
    /// in `src/items.rs` after insert/remove.
    pub fn selected(&self) -> i32 {
        self.selected
    }

    /// The stacks inside, in display order (the first is the next out).
    pub fn items(&self) -> &[ItemStack] {
        &self.items
    }

    /// Exact occupied weight as vanilla's `Fraction`.
    pub fn weight(&self) -> Fraction {
        self.weight
    }

    /// Configured total capacity as `Fraction` (`multiplier / 1`).
    /// Not production-live (see the module header): no
    /// production caller reads it, so it is test-only.
    #[cfg(test)]
    pub(crate) fn capacity(&self) -> Fraction {
        self.capacity
    }

    /// `getNumberOfItemsToShow`: a full grid shows 11 and a `+N`, so the last
    /// row keeps its fourth cell for the count.
    pub fn shown_count(&self) -> usize {
        let count = self.items.len();
        let available: usize = if count > 12 { 11 } else { 12 };
        let on_last_row = count % 4;
        let empty = if on_last_row == 0 { 0 } else { 4 - on_last_row };
        count.min(available.saturating_sub(empty))
    }

    /// The items the tooltip shows, and how many sit beyond them.
    #[cfg(test)]
    pub(crate) fn shown(&self) -> (&[ItemStack], u32) {
        let n = self.shown_count();
        // Crafted counts past `u32::MAX` in total saturate the
        // `+N` instead of wrapping/panicking the tooltip count.
        let hidden = self.items[n..]
            .iter()
            .fold(0u32, |total, s| total.saturating_add(s.count));
        (&self.items[..n], hidden)
    }

    fn normalized_weight(&self) -> Result<Fraction, ExcessiveWeight> {
        if self.capacity == Fraction::ONE {
            Ok(self.weight)
        } else {
            self.weight.checked_divide_by(self.capacity)
        }
    }

    /// Occupied weight divided by capacity as `f32`.
    pub fn weight_fraction(&self) -> f32 {
        match self.normalized_weight() {
            Ok(w) => w.float_value(),
            Err(_) => self.weight.float_value() / self.capacity.float_value(),
        }
    }

    /// `BundleItem.getFullnessDisplay`: normalized fill clamped to `0.0..=1.0`.
    #[cfg(test)]
    pub(crate) fn fullness_display(&self) -> f32 {
        self.weight_fraction().clamp(0.0, 1.0)
    }

    /// Whether occupied weight has reached or exceeded capacity.
    pub fn is_full(&self) -> bool {
        self.weight.compare_to(self.capacity) != Ordering::Less
    }

    fn scaled_fill(&self, factor: i32) -> i32 {
        // Capacity is always `multiplier / 1` (`BundleSpec::capacity`),
        // so normalized fill is the weight scaled by `factor` over
        // the multiplier, for the vanilla and generalized specs alike.
        mul_and_truncate_div(self.weight, factor, i64::from(self.capacity.numerator()))
    }

    /// `BundleItem.isBarVisible`, `getBarWidth` and `getBarColor`: the fullness bar
    /// (width, RGB), blue until full, then red.
    pub fn bar(&self) -> Option<(i32, u32)> {
        if self.weight.numerator() <= 0 {
            return None;
        }
        let width = (1 + self.scaled_fill(12)).min(13);
        let color = if self.is_full() { 0xFF5454 } else { 0x7087FF };
        Some((width, color))
    }

    /// Build `ClientBundleTooltip` geometry from these decoded contents.
    #[cfg(test)]
    pub(crate) fn tooltip_layout(
        &self,
        x: f32,
        y: f32,
        box_width: f32,
        description_lines: usize,
    ) -> TooltipLayout {
        let offset = ((box_width - 96.0) / 2.0).floor();
        if self.items.is_empty() {
            let description_height = 9.0 * description_lines as f32;
            return TooltipLayout {
                width: 96.0,
                height: description_height + 13.0 + 8.0,
                slots: Vec::new(),
                selected: None,
                overflow: None,
                bar: [x + offset, y + description_height + 4.0],
                fill: 0.0,
                full: false,
                label: Some("item.minecraft.bundle.empty"),
                empty_description: Some([x + offset, y]),
            };
        }
        let (shown, hidden) = self.shown();
        let rows = self.items.len().min(12).div_ceil(4).max(1);
        let grid_height = rows as f32 * 24.0;
        let x_start = x + offset + 96.0;
        let y_start = y + grid_height;
        let mut slots = Vec::with_capacity(shown.len());
        let mut selected = None;
        let mut overflow = None;
        let mut slot = 0;
        for row in 1..=rows {
            for column in 1..=4 {
                let at = [x_start - column as f32 * 24.0, y_start - row as f32 * 24.0];
                if hidden > 0 && row == 1 && column == 1 {
                    overflow = Some((at, hidden));
                } else if slot < shown.len() {
                    let index = shown.len() - 1 - slot;
                    if usize::try_from(self.selected) == Ok(index) {
                        selected = Some(slots.len());
                    }
                    slots.push((at, shown[index].clone()));
                    slot += 1;
                }
            }
        }
        let fill = self.scaled_fill(94).clamp(0, 94) as f32;
        let full = self.is_full();
        TooltipLayout {
            width: 96.0,
            height: grid_height + 13.0 + 8.0,
            slots,
            selected,
            overflow,
            bar: [x + offset, y + grid_height + 4.0],
            fill,
            full,
            label: if full {
                Some("item.minecraft.bundle.full")
            } else {
                None
            },
            empty_description: None,
        }
    }

    /// Write these contents back into the configured component on `bundle`.
    #[cfg(test)]
    pub(crate) fn store(self, items: &Items, bundle: &mut ItemStack) -> Result<(), CustomBundleError> {
        if &*self.component == BundleSpec::VANILLA.component {
            store_vanilla(self.items, self.selected, bundle);
            return Ok(());
        }
        if self
            .items
            .iter()
            .any(|entry| {
                !(1..=99).contains(&entry.count)
                    || registry_entry(items, &entry.item).is_none()
            })
        {
            return Err(CustomBundleError::UnsupportedFormat);
        }
        let encoded = Tag::List(
            self.items
                .iter()
                .map(|stack| crate::item_nbt::item_to_nbt_with_items(stack, items))
                .collect(),
        );
        horizon_core::nbt::validate_component_value(&encoded)
            .map_err(|_| CustomBundleError::UnsupportedFormat)?;
        let default = registry_entry(items, &bundle.item).and_then(|item| {
            (!item.custom_components.is_empty())
                .then(|| item.custom_components.get(&*self.component))
                .flatten()
        });
        let value = (default != Some(&encoded)).then_some(encoded);
        let removed = format!("!{}", self.component);
        let data = bundle.data_mut();
        data.set_other(&removed, None);
        data.set_other(&self.component, value);
        bundle.tidy();
        Ok(())
    }
}

/// Write vanilla contents + selection back onto a bundle stack
/// (`toImmutable`): single owner for both test-only `store`
/// surfaces below/above.
#[cfg(test)]
fn store_vanilla(items: Vec<ItemStack>, selected: i32, bundle: &mut ItemStack) {
    let empty = items.is_empty();
    let data = bundle.data_mut();
    // Storing lands the component (as the custom `store`
    // already does): a leftover removal would make an empty
    // store read back as `Missing` instead of an empty bundle.
    data.set_other("!minecraft:bundle_contents", None);
    // The modelled vec alone does not land the component on
    // an item whose prototype lacks it: an empty store onto
    // such a carrier read back `Missing` (and weighed by its
    // leaf max stack nested) once `tidy` dropped the box, so
    // land the explicit empty-list marker `strip_phantom_children`
    // uses; a non-empty store instead clears any stale marker
    // so the modelled contents are the only entry. Both go
    // through `set_other` before the modelled assignment,
    // which it would otherwise clear/reset.
    if empty {
        data.set_other("minecraft:bundle_contents", Some(Tag::List(Vec::new())));
    } else {
        data.set_other("minecraft:bundle_contents", None);
    }
    data.bundle_contents = items;
    data.bundle_selected = BundleSelected(selected);
    bundle.tidy();
}

/// Vanilla `BundleContents.Mutable`: thin wrapper over [`CustomBundleContents`]
/// with [`BundleSpec::VANILLA`].
#[cfg(test)]
pub(crate) struct Contents(CustomBundleContents);

#[cfg(test)]
impl Contents {
    /// A component collection may belong to any item, including an item with
    /// no previous bundle_contents component. Returns `None` when weight overflows
    /// vanilla's `Fraction` bounds.
    pub(crate) fn from_items(items: &Items, inside: Vec<ItemStack>) -> Option<Self> {
        CustomBundleContents::from_items(items, inside, BundleSpec::VANILLA)
            .ok()
            .map(Self)
    }

    /// The bundle's contents; None when the stack is no bundle or its weight
    /// overflows vanilla's `Fraction` bounds.
    pub(crate) fn of(items: &Items, stack: &ItemStack) -> Option<Self> {
        if !is_bundle_item(items, stack) {
            return None;
        }
        CustomBundleContents::of(items, stack, BundleSpec::VANILLA)
            .ok()
            .map(Self)
    }

    fn from_stack(items: &Items, stack: &ItemStack) -> Option<Self> {
        if !is_bundle_item(items, stack) {
            return None;
        }
        CustomBundleContents::from_stack_raw(items, stack, BundleSpec::VANILLA)
            .ok()
            .map(Self)
    }

    /// Remaining capacity for `offered` in a stack's bundle component.
    pub(crate) fn room_in_stack(items: &Items, bundle: &ItemStack, offered: &ItemStack) -> Option<u32> {
        let contents =
            CustomBundleContents::from_stack_raw(items, bundle, BundleSpec::VANILLA).ok()?;
        contents.room_for(items, offered).ok()
    }

    /// `getMaxAmountToAdd` for `stack`'s kind of item.
    pub(crate) fn room_for(&self, items: &Items, stack: &ItemStack) -> u32 {
        self.0.room_for(items, stack).unwrap_or(0)
    }

    /// `tryInsert`: what fits moves to the front, merged with its kind.
    pub(crate) fn try_insert(&mut self, items: &Items, stack: &mut ItemStack, fits: bool) -> u32 {
        self.0.try_insert(items, stack, fits).unwrap_or(0)
    }

    /// `removeOne`: the selected stack, else the first; nothing is selected after.
    pub(crate) fn remove_one(&mut self, items: &Items) -> Option<ItemStack> {
        self.0.remove_one(items).ok().flatten()
    }

    /// `getSelectedItemIndex`.
    pub(crate) fn selected(&self) -> i32 {
        self.0.selected()
    }

    /// The stacks inside, in display order (the first is the next out).
    pub(crate) fn items(&self) -> &[ItemStack] {
        self.0.items()
    }

    /// `getNumberOfItemsToShow`: a full grid shows 11 and a `+N`, so the last
    /// row keeps its fourth cell for the count.
    pub(crate) fn shown_count(&self) -> usize {
        self.0.shown_count()
    }

    /// The items the tooltip shows, and how many sit beyond them.
    pub(crate) fn shown(&self) -> (&[ItemStack], u32) {
        self.0.shown()
    }

    /// The `Fraction` weight as the float the progress bar reads.
    pub(crate) fn weight_fraction(&self) -> f32 {
        self.0.weight_fraction()
    }

    /// `Fraction.ONE`: a full bundle draws the full bar and says so.
    pub(crate) fn is_full(&self) -> bool {
        self.0.is_full()
    }

    /// `BundleItem.isBarVisible`, `getBarWidth` and `getBarColor`: the fullness bar
    /// (width, RGB), blue until the bundle is full, then red.
    pub(crate) fn bar(&self) -> Option<(i32, u32)> {
        self.0.bar()
    }

    /// `toImmutable`, written back into the bundle's component.
    pub(crate) fn store(self, bundle: &mut ItemStack) {
        store_vanilla(self.0.items, self.0.selected, bundle);
    }
}

/// `BundleItem.toggleSelectedItem`: select `index`, or nothing when it is
/// the selected one already. An index outside the contents that is not
/// the current selection is a no-op: vanilla's `else if` never lands the
/// component, so the existing selection survives a stray toggle instead
/// of being cleared by it.
#[cfg(test)]
pub(crate) fn toggle_selected(bundle: &mut ItemStack, index: i32) {
    let Some(data) = bundle.extra.as_deref() else {
        return;
    };
    let current = data.bundle_selected.0;
    let inside = (0..data.bundle_contents.len() as i32).contains(&index);
    let selected = if current == index {
        -1
    } else if inside {
        index
    } else {
        return;
    };
    if current == selected {
        return;
    }
    if let Some(data) = bundle.extra.as_mut().map(std::sync::Arc::make_mut) {
        data.bundle_selected = BundleSelected(selected);
    }
}

#[cfg(test)]
#[path = "bundle_component_tests.rs"]
mod component_tests;

// ------------------------------------------------------------- the tooltip

/// `ClientBundleTooltip`'s geometry, relative to the tooltip box's top-left:
/// the 96 pixel column of a 4 wide slot grid and the progress bar under it.
#[derive(Clone, Debug, PartialEq)]
#[cfg(test)]
pub(crate) struct TooltipLayout {
    /// The component's own width (96) and height, the text's excluded.
    pub(crate) width: f32,
    pub(crate) height: f32,
    /// Each slot's top-left and the stack in it, in drawing order.
    pub(crate) slots: Vec<([f32; 2], ItemStack)>,
    /// The position in `slots` of the selected item, which is drawn highlighted.
    pub(crate) selected: Option<usize>,
    /// The `+N` of the items past the grid: its top-left and the count.
    pub(crate) overflow: Option<([f32; 2], u32)>,
    /// The progress bar's top-left, its fill's width out of 94, and whether
    /// the weight fills it (the full sprite).
    pub(crate) bar: [f32; 2],
    pub(crate) fill: f32,
    pub(crate) full: bool,
    /// `item.minecraft.bundle.empty` / `.full`, centred over the bar.
    pub(crate) label: Option<&'static str>,
    /// An empty bundle's description, wrapped at `width` from here.
    pub(crate) empty_description: Option<[f32; 2]>,
}

/// Parameterized tooltip layout for any bundle component under `spec`.
#[cfg(test)]
pub(crate) fn tooltip_layout_for(
    items: &Items,
    stack: &ItemStack,
    spec: BundleSpec<'_>,
    x: f32,
    y: f32,
    box_width: f32,
    description_lines: usize,
) -> Result<TooltipLayout, CustomBundleError> {
    let contents = CustomBundleContents::from_stack_raw(items, stack, spec)?;
    Ok(contents.tooltip_layout(x, y, box_width, description_lines))
}

/// The tooltip of a bundle's contents (`ClientBundleTooltip`), or None when
/// the stack is not a bundle. `x`/`y` are the box's top-left, `box_width` the
/// tooltip's width, which the component is centred in. Test-only: Bedrock
/// clients render bundle tooltips; no production caller exists.
#[cfg(test)]
pub(crate) fn tooltip_layout(
    items: &Items,
    stack: &ItemStack,
    x: f32,
    y: f32,
    box_width: f32,
    description_lines: usize,
) -> Option<TooltipLayout> {
    let contents = Contents::from_stack(items, stack)?;
    Some(
        contents
            .0
            .tooltip_layout(x, y, box_width, description_lines),
    )
}

#[cfg(test)]
mod tooltip_tests {
    use super::*;

    /// The prepared resources, when they are on this machine: the tooltip
    /// asks the item registry whether a stack is a bundle.
    fn items() -> Option<Items> {
        crate::items::prepared_items()
    }

    fn bundle_with(counts: &[(&str, u32)]) -> ItemStack {
        let mut bundle = ItemStack::new("minecraft:bundle", 1);
        bundle.data_mut().bundle_contents = counts
            .iter()
            .map(|(item, n)| ItemStack::new(item, *n))
            .collect();
        bundle
    }

    #[test]
    fn a_grid_shows_twelve_stacks_and_counts_the_rest() {
        let Some(items) = items() else { return };
        let twelve: Vec<(&str, u32)> = (0..12).map(|_| ("minecraft:stone", 1)).collect();
        let layout = tooltip_layout(&items, &bundle_with(&twelve), 0.0, 0.0, 96.0, 2).unwrap();
        assert_eq!(layout.slots.len(), 12);
        assert_eq!(layout.overflow, None);
        assert_eq!(layout.height, 3.0 * 24.0 + 13.0 + 8.0);
        // Rows fill bottom-up and columns right-to-left: the twelfth item is in
        // the bottom-right cell, the first in the top-left.
        assert_eq!(layout.slots[0].0, [96.0 - 24.0, 3.0 * 24.0 - 24.0]);
        assert_eq!(&*layout.slots[0].1.item, "minecraft:stone");
        assert_eq!(layout.slots[11].0, [0.0, 0.0]);
        assert_eq!(layout.width, 96.0);
        assert_eq!(layout.selected, None);
        // A wider tooltip centres the 96 pixel column in it.
        let centred = tooltip_layout(&items, &bundle_with(&twelve), 0.0, 0.0, 120.0, 2).unwrap();
        assert_eq!(centred.slots[0].0[0], 12.0 + 96.0 - 24.0);
        // Thirteen stacks: `getNumberOfItemsToShow` leaves the last row room
        // for the count, so 8 slots show and `+6` (four stones and two dirt)
        // takes the first cell.
        let mut counts = twelve;
        counts.push(("minecraft:dirt", 2));
        let layout = tooltip_layout(&items, &bundle_with(&counts), 0.0, 0.0, 96.0, 2).unwrap();
        assert_eq!(layout.slots.len(), 8);
        assert_eq!(layout.overflow, Some(([96.0 - 24.0, 48.0], 6)));
    }

    #[test]
    fn the_bar_fills_with_the_weight_and_an_empty_bundle_explains_itself() {
        let Some(items) = items() else { return };
        let layout = tooltip_layout(&items, &bundle_with(&[]), 4.0, 8.0, 96.0, 2).unwrap();
        assert!(layout.slots.is_empty());
        assert_eq!(layout.fill, 0.0);
        assert_eq!(layout.label, Some("item.minecraft.bundle.empty"));
        assert_eq!(layout.empty_description, Some([4.0, 8.0]));
        assert_eq!(layout.bar, [4.0, 8.0 + 18.0 + 4.0]);
        // A bundle holding one 64 stack is full: the whole bar, the full label.
        let layout = tooltip_layout(
            &items,
            &bundle_with(&[("minecraft:stone", 64)]),
            0.0,
            0.0,
            96.0,
            2,
        )
        .unwrap();
        assert!(layout.full);
        assert_eq!(layout.fill, 94.0);
        assert_eq!(layout.label, Some("item.minecraft.bundle.full"));
        // Something that is not a bundle has no component.
        let dirt = ItemStack::new("minecraft:dirt", 1);
        assert!(tooltip_layout(&items, &dirt, 0.0, 0.0, 96.0, 2).is_none());
    }
    /// `getEmptyBundleBackgroundHeight`: the description's wrapped height (9 a
    /// line) plus the bar's 13 and the tooltip's 8, not a fixed two lines.
    #[test]
    fn an_empty_bundles_height_follows_its_description_lines() {
        let Some(items) = items() else { return };
        let layout = tooltip_layout(&items, &bundle_with(&[]), 4.0, 8.0, 96.0, 3).unwrap();
        assert_eq!(layout.height, 3.0 * 9.0 + 13.0 + 8.0);
        assert_eq!(layout.bar, [4.0, 8.0 + 3.0 * 9.0 + 4.0]);
        assert_eq!(layout.empty_description, Some([4.0, 8.0]));
    }

    #[test]
    fn bundle_sound_and_room_in_stack_pins() {
        assert_eq!(INSERT, "minecraft:item.bundle.insert");
        assert_eq!(REMOVE_ONE, "minecraft:item.bundle.remove_one");
        assert_eq!(DROP_CONTENTS, "minecraft:item.bundle.drop_contents");
        assert_eq!(bedrock_sound_name(INSERT), Some("bundle.insert"));
        assert_eq!(
            bedrock_sound_name(INSERT_FAIL),
            Some("bundle.insert_fail")
        );
        assert_eq!(
            bedrock_sound_name(REMOVE_ONE),
            Some("bundle.remove_one")
        );
        assert_eq!(
            bedrock_sound_name(DROP_CONTENTS),
            Some("bundle.drop_contents")
        );
        assert_eq!(bedrock_sound_name("minecraft:item.bundle.nope"), None);
        assert_eq!(sound_volume_pitch(INSERT_FAIL, || 0.5), (1.0, 1.0));
        // Unknown ids draw no randomness and never read as an
        // insert; the drop-contents id pitches like remove-one.
        assert_eq!(
            sound_volume_pitch("minecraft:item.bundle.nope", || {
                panic!("unknown sound must not draw")
            }),
            (1.0, 1.0)
        );
        let (v, pitch) = sound_volume_pitch(DROP_CONTENTS, || 0.5);
        assert_eq!(v, 0.8);
        assert!((pitch - 1.0).abs() < 1e-6);
        let (v, pitch) = sound_volume_pitch(INSERT, || 0.5);
        assert_eq!(v, 0.8);
        assert!((pitch - 1.0).abs() < 1e-6);
        // A roll outside vanilla's `nextFloat` `[0, 1)` (or
        // NaN/inf) saturates instead of putting a pitch outside
        // `0.8..=1.2` on the wire.
        for (roll, want) in [
            (2.0, 1.2),
            (-1.0, 0.8),
            (f32::INFINITY, 0.8),
            (f32::NAN, 0.8),
        ] {
            let (v, pitch) = sound_volume_pitch(INSERT, || roll);
            assert_eq!(v, 0.8, "roll {roll}");
            assert!((pitch - want).abs() < 1e-6, "roll {roll}: {pitch}");
        }
        let Some(items) = items() else { return };
        let offered = ItemStack::new("minecraft:stone", 1);
        assert_eq!(
            Contents::room_in_stack(&items, &bundle_with(&[]), &offered),
            Some(64)
        );
    }

    #[test]
    fn bundle_removes_selected_item_or_defaults_to_last_inserted() {
        let Some(items) = items() else { return };
        let bundle = bundle_with(&[
            ("minecraft:dirt", 5),
            ("minecraft:stone", 10),
            ("minecraft:apple", 2),
        ]);
        // Initially, selected is -1. remove_one takes index 0 (dirt, first stack).
        let mut contents = Contents::of(&items, &bundle).unwrap();
        assert_eq!(contents.selected(), -1);
        let removed = contents.remove_one(&items).unwrap();
        assert_eq!(&*removed.item, "minecraft:dirt");
        assert_eq!(removed.count, 5);

        // When an item is explicitly selected (e.g. index 2: apple):
        let mut bundle = bundle_with(&[
            ("minecraft:dirt", 5),
            ("minecraft:stone", 10),
            ("minecraft:apple", 2),
        ]);
        toggle_selected(&mut bundle, 2);
        let mut contents = Contents::of(&items, &bundle).unwrap();
        assert_eq!(contents.selected(), 2);
        // Wrapper delegations to CustomBundleContents, pinned here:
        // display order, tooltip grid count/shown split, fullness bar.
        assert_eq!(contents.items().len(), 3);
        assert_eq!(&*contents.items()[0].item, "minecraft:dirt");
        assert_eq!(contents.shown_count(), 3);
        let (shown, hidden) = contents.shown();
        assert_eq!(shown.len(), 3);
        assert_eq!(hidden, 0);
        assert!(contents.bar().is_some());
        // store writes contents+selected back onto the bundle stack.
        let mut stored = bundle_with(&[]);
        Contents::of(&items, &bundle).unwrap().store(&mut stored);
        let stored_data = stored.data().unwrap();
        assert_eq!(stored_data.bundle_contents.len(), 3);
        assert_eq!(stored_data.bundle_selected.0, 2);
        let removed = contents.remove_one(&items).unwrap();
        assert_eq!(&*removed.item, "minecraft:apple");
        assert_eq!(removed.count, 2);
        assert_eq!(contents.selected(), -1);
    }
}

#[cfg(test)]
mod stack_size_tests {
    use super::*;

    /// Stone with its own `max_stack_size`, or with the component removed
    /// (`!minecraft:max_stack_size`).
    fn stone(size: Option<i32>, count: u32) -> ItemStack {
        let mut stack = ItemStack::new("minecraft:stone", count);
        let data = stack.data_mut();
        match size {
            Some(n) => data.set_other("minecraft:max_stack_size", Some(Tag::Int(n))),
            None => data.set_other(
                "!minecraft:max_stack_size",
                Some(Tag::Compound(Default::default())),
            ),
        };
        stack.tidy();
        stack
    }

    /// `BundleContents.getWeight` weighs a stack by
    /// `1 / ItemStack.getMaxStackSize()`: four stones with a `max_stack_size`
    /// of 4 fill a bundle, and one whose component is removed is vanilla's
    /// `getOrDefault` default of 1, which fills it on its own.
    #[test]
    fn a_bundle_weighs_a_stack_by_its_own_max_stack_size() {
        let Some(items) = crate::items::prepared_items() else {
            return;
        };
        let bundle = ItemStack::new("minecraft:bundle", 1);
        let mut four = stone(Some(4), 8);
        let mut contents = Contents::of(&items, &bundle).expect("a bundle");
        assert_eq!(contents.room_for(&items, &four), 4);
        assert_eq!(contents.try_insert(&items, &mut four, true), 4);
        assert_eq!(four.count, 4);
        assert!(contents.is_full());
        let mut one = stone(None, 2);
        let mut contents = Contents::of(&items, &bundle).expect("a bundle");
        assert_eq!(contents.room_for(&items, &one), 1);
        assert_eq!(contents.try_insert(&items, &mut one, true), 1);
        assert_eq!(one.count, 1);
        assert!(contents.is_full());
    }
}

#[cfg(test)]
mod custom_bundle_tests {
    use super::*;
    use crate::items::ItemInfo;
    use horizon_client_core::nbt_value::string;

    const POUCH_COMPONENT: &str = "mymod:pouch_contents";

    fn test_items() -> Items {
        let mut items = Items::empty();
        let map = std::sync::Arc::make_mut(&mut items.items);
        let add = |map: &mut std::collections::HashMap<std::sync::Arc<str>, ItemInfo>,
                   id: &str,
                   max_stack: u32,
                   bundle: bool,
                   custom_default: Option<(&str, Tag)>| {
            let mut info = ItemInfo {
                id: id.into(),
                max_stack,
                bundle,
                components: vec!["minecraft:max_stack_size".into()],
                ..Default::default()
            };
            if bundle {
                info.components.push("minecraft:bundle_contents".into());
            }
            if let Some((k, v)) = custom_default {
                info.custom_components.insert(k.into(), v);
            }
            map.insert(id.into(), info);
        };
        add(map, "minecraft:stone", 64, false, None);
        add(map, "minecraft:arrow", 64, false, None);
        add(map, "minecraft:ender_pearl", 16, false, None);
        add(map, "minecraft:apple", 64, false, None);
        add(map, "minecraft:bundle", 1, true, None);
        add(
            map,
            "mymod:pouch",
            1,
            false,
            Some((POUCH_COMPONENT, Tag::List(vec![]))),
        );
        items
    }

    fn pouch_with_raw(raw: Tag) -> ItemStack {
        let mut stack = ItemStack::new("mymod:pouch", 1);
        stack.data_mut().set_other(POUCH_COMPONENT, Some(raw));
        stack
    }

    #[test]
    fn custom_bundle_multiplier_splits_stacks_and_computes_metrics() {
        let items = test_items();
        let spec = BundleSpec::new(POUCH_COMPONENT, 2);
        let mut pouch = ItemStack::new("mymod:pouch", 1);
        let mut contents = CustomBundleContents::of(&items, &pouch, spec).unwrap();
        assert_eq!(contents.bar(), None);
        assert_eq!(contents.fullness_display().to_bits(), 0.0_f32.to_bits());
        assert!(!contents.is_full());
        assert_eq!(
            contents
                .room_for(&items, &ItemStack::new("minecraft:stone", 1))
                .unwrap(),
            128
        );

        let mut stack1 = ItemStack::new("minecraft:stone", 64);
        assert_eq!(contents.try_insert(&items, &mut stack1, true).unwrap(), 64);
        assert_eq!(stack1.count, 0);
        assert!(!contents.is_full());
        assert_eq!(contents.fullness_display().to_bits(), 0.5_f32.to_bits());
        assert_eq!(contents.bar(), Some((7, 0x7087FF)));

        // Inserting another 64 stone splits at max_stack (64) rather than creating a 128 stack.
        let mut stack2 = ItemStack::new("minecraft:stone", 64);
        assert_eq!(contents.try_insert(&items, &mut stack2, true).unwrap(), 64);
        assert_eq!(contents.items().len(), 2);
        assert_eq!(contents.items()[0].count, 64);
        assert_eq!(contents.items()[1].count, 64);
        assert!(contents.is_full());
        assert_eq!(contents.fullness_display().to_bits(), 1.0_f32.to_bits());
        assert_eq!(contents.bar(), Some((13, 0xFF5454)));

        // Store and reload from custom component NBT.
        contents.store(&items, &mut pouch).unwrap();
        let mut reloaded = CustomBundleContents::of(&items, &pouch, spec).unwrap();
        assert_eq!(reloaded.items().len(), 2);
        assert!(reloaded.is_full());
        let first = reloaded.remove_one(&items).unwrap().unwrap();
        assert_eq!(first, ItemStack::new("minecraft:stone", 64));
        assert!(!reloaded.is_full());
    }

    #[test]
    fn custom_bundle_defaults_only_reject_active_cycles() {
        let mut items = test_items();
        let spec = BundleSpec::new(POUCH_COMPONENT, 2);
        let pouch = ItemStack::new("mymod:pouch", 1);
        let siblings = vec![pouch.clone(), pouch.clone()];
        let contents = CustomBundleContents::from_items(&items, siblings, spec).unwrap();
        assert_eq!(contents.weight(), Fraction::new(1, 8).unwrap());
        std::sync::Arc::make_mut(&mut items.items)
            .get_mut("mymod:pouch")
            .unwrap()
            .custom_components
            .insert(
                POUCH_COMPONENT.into(),
                Tag::List(vec![crate::item_nbt::item_to_nbt(&pouch)]),
            );
        assert_eq!(
            CustomBundleContents::of(&items, &pouch, spec).err(),
            Some(CustomBundleError::UnsupportedFormat)
        );
        assert_eq!(
            CustomBundleContents::of(&items, &pouch_with_raw(Tag::List(vec![])), spec)
                .unwrap()
                .weight(),
            Fraction::ZERO
        );
    }

    #[test]
    fn custom_bundle_checks_prefixes_before_mutation() {
        let items = test_items();
        let spec = BundleSpec::new(POUCH_COMPONENT, 2);
        let entry = |limit, count| {
            let mut stack = ItemStack::new("minecraft:stone", count);
            stack
                .data_mut()
                .set_other("minecraft:max_stack_size", Some(Tag::Int(limit)));
            stack
        };
        let mut list: Vec<_> = [43, 47, 53, 59, 61]
            .into_iter()
            .map(|limit| entry(limit, 1))
            .collect();
        list.push(entry(64, 64));
        let display = CustomBundleContents::from_items(&items, list.clone(), spec).unwrap();
        assert_eq!(display.bar().unwrap().0, 7);
        list.pop();
        list.push(entry(43, 42));
        let mut contents = CustomBundleContents::from_items(&items, list.clone(), spec).unwrap();
        let mut offered = entry(37, 1);
        assert_eq!(
            contents.try_insert(&items, &mut offered, true),
            Err(CustomBundleError::Weight)
        );
        assert_eq!(offered.count, 1);
        assert_eq!(contents.items(), list);
        list.insert(0, entry(37, 1));
        list.insert(0, entry(37, 36));
        let mut contents = CustomBundleContents::from_items(&items, list.clone(), spec).unwrap();
        assert_eq!(contents.remove_one(&items), Err(CustomBundleError::Weight));
        assert_eq!(
            contents.extract_front(&items, 36),
            Err(CustomBundleError::Weight)
        );
        assert_eq!(contents.items(), list);
    }

    #[test]
    fn custom_bundle_store_rejects_unsendable_entries_without_overwriting() {
        let items = test_items();
        let spec = BundleSpec::new(POUCH_COMPONENT, 2);
        let mut pouch = ItemStack::new("mymod:pouch", 1);
        let mut deep = ItemStack::new("minecraft:stone", 1);
        let mut tag = Tag::Int(1);
        for _ in 0..512 {
            tag = Tag::List(vec![tag]);
        }
        deep.data_mut().set_other("mymod:payload", Some(tag));
        for entry in [ItemStack::new("minecraft:stone", 100), deep] {
            let contents = CustomBundleContents::from_items(&items, vec![entry], spec).unwrap();
            assert_eq!(
                contents.store(&items, &mut pouch),
                Err(CustomBundleError::UnsupportedFormat)
            );
            assert_eq!(pouch, ItemStack::new("mymod:pouch", 1));
        }
    }

    #[test]
    fn custom_bundle_supports_40_deep_nesting_iteratively() {
        let items = test_items();
        let spec = BundleSpec::new(POUCH_COMPONENT, 16);
        let mut current = ItemStack::new("mymod:pouch", 1);
        for _ in 0..40 {
            let mut outer = ItemStack::new("mymod:pouch", 1);
            let mut c = CustomBundleContents::of(&items, &outer, spec).unwrap();
            let moved = c.try_insert(&items, &mut current, true).unwrap();
            assert_eq!(moved, 1);
            c.store(&items, &mut outer).unwrap();
            current = outer;
        }
        let contents = CustomBundleContents::of(&items, &current, spec).unwrap();
        // 40 nested pouches, each adding 1/16 -> 40/16 = 5/2.
        assert_eq!(contents.weight(), Fraction::new(5, 2).unwrap());
    }

    #[test]
    fn custom_bundle_decoder_accepts_extra_keys_and_float_counts_and_refuses_bad_payloads() {
        let items = test_items();
        let spec = BundleSpec::new(POUCH_COMPONENT, 1);

        // Extra entry keys and float count are accepted; extra keys drop on re-encode.
        let mut pouch = pouch_with_raw(Tag::List(vec![Tag::compound([
            ("id", string("minecraft:stone")),
            ("count", Tag::Float(4.8_f32.to_bits())),
            ("unknown_extra", Tag::Int(99)),
        ])]));
        let contents = CustomBundleContents::of(&items, &pouch, spec).unwrap();
        assert_eq!(contents.items(), &[ItemStack::new("minecraft:stone", 4)]);
        contents.store(&items, &mut pouch).unwrap();
        let Tag::List(entries) = pouch.data().unwrap().other(POUCH_COMPONENT).unwrap() else {
            panic!("expected list");
        };
        assert!(entries[0].get("unknown_extra").is_none());

        // Non-list payload -> UnsupportedFormat.
        assert_eq!(
            CustomBundleContents::of(&items, &pouch_with_raw(Tag::Int(1)), spec).err(),
            Some(CustomBundleError::UnsupportedFormat)
        );
        // Unknown item id -> UnsupportedFormat.
        let unknown = pouch_with_raw(Tag::List(vec![Tag::compound([(
            "id",
            string("mymod:unregistered"),
        )])]));
        assert_eq!(
            CustomBundleContents::of(&items, &unknown, spec).err(),
            Some(CustomBundleError::UnsupportedFormat)
        );
        // Refused consume effect -> UnsupportedFormat.
        let bad_consume = pouch_with_raw(Tag::List(vec![Tag::compound([
            ("id", string("minecraft:apple")),
            (
                "components",
                Tag::compound([(
                    "minecraft:consumable",
                    Tag::compound([(
                        "on_consume_effects",
                        Tag::List(vec![Tag::compound([("type", Tag::Int(1))])]),
                    )]),
                )]),
            ),
        ])]));
        assert_eq!(
            CustomBundleContents::of(&items, &bad_consume, spec).err(),
            Some(CustomBundleError::UnsupportedFormat)
        );
        // Malformed nested custom bundle propagates UnsupportedFormat.
        let bad_nested = pouch_with_raw(Tag::List(vec![Tag::compound([
            ("id", string("mymod:pouch")),
            (
                "components",
                Tag::compound([(POUCH_COMPONENT, Tag::Int(42))]),
            ),
        ])]));
        assert_eq!(
            CustomBundleContents::of(&items, &bad_nested, spec).err(),
            Some(CustomBundleError::UnsupportedFormat)
        );
    }

    #[test]
    fn custom_bundle_destroyed_and_tooltip_layout_work() {
        let items = test_items();
        let spec = BundleSpec::new(POUCH_COMPONENT, 2);
        let mut pouch = ItemStack::new("mymod:pouch", 1);
        let mut contents = CustomBundleContents::of(&items, &pouch, spec).unwrap();
        assert_eq!(
            contents
                .try_insert(&items, &mut ItemStack::new("minecraft:arrow", 64), true)
                .unwrap(),
            64
        );
        contents.store(&items, &mut pouch).unwrap();

        // Half-full 2x pouch: fill is 47 out of 94, not full.
        let layout = tooltip_layout_for(&items, &pouch, spec, 0.0, 0.0, 96.0, 2).unwrap();
        assert_eq!(layout.slots.len(), 1);
        assert_eq!(layout.fill, 47.0);
        assert!(!layout.full);
        assert_eq!(layout.label, None);

        // Destruction empties the custom component and returns spilled stacks.
        let spilled = destroyed_for(&items, &mut pouch, spec).unwrap();
        assert_eq!(spilled, vec![ItemStack::new("minecraft:arrow", 64)]);
        let after = CustomBundleContents::of(&items, &pouch, spec).unwrap();
        assert!(after.items().is_empty());
        assert_eq!(destroyed_for(&items, &mut pouch, spec).unwrap(), vec![]);
    }

    #[test]
    fn custom_bundle_handles_overfull_excessive_weight_and_bad_multipliers() {
        let items = test_items();
        let spec = BundleSpec::new(POUCH_COMPONENT, 1);

        // Invalid multipliers (0 and > i32::MAX) return Weight error.
        let pouch = ItemStack::new("mymod:pouch", 1);
        assert_eq!(
            CustomBundleContents::of(&items, &pouch, BundleSpec::new(POUCH_COMPONENT, 0)).err(),
            Some(CustomBundleError::Weight)
        );
        assert_eq!(
            CustomBundleContents::of(
                &items,
                &pouch,
                BundleSpec::new(POUCH_COMPONENT, i32::MAX as u32 + 1)
            )
            .err(),
            Some(CustomBundleError::Weight)
        );

        // Overfull contents: room is 0, is_full is true, bar is red/13.
        let overfull = CustomBundleContents::from_items(
            &items,
            vec![
                ItemStack::new("minecraft:stone", 64),
                ItemStack::new("minecraft:stone", 32),
            ],
            spec,
        )
        .unwrap();
        assert!(overfull.is_full());
        assert_eq!(
            overfull
                .room_for(&items, &ItemStack::new("minecraft:stone", 1))
                .unwrap(),
            0
        );
        assert_eq!(overfull.bar(), Some((13, 0xFF5454)));

        // Excessive total weight (coprime max_stack_size denominators overflowing i32).
        let stack_with_max = |max: i32| {
            let mut s = ItemStack::new("minecraft:stone", 1);
            s.data_mut()
                .set_other("minecraft:max_stack_size", Some(Tag::Int(max)));
            s
        };
        let huge: Vec<ItemStack> = [97, 89, 83, 79, 73, 71]
            .into_iter()
            .map(stack_with_max)
            .collect();
        assert_eq!(
            CustomBundleContents::from_items(&items, huge.clone(), spec).err(),
            Some(CustomBundleError::Weight)
        );
        // Vanilla Contents::from_items also refuses excessive weight.
        assert!(Contents::from_items(&items, huge).is_none());
    }

    #[test]
    fn vanilla_spec_is_the_only_production_spec() {
        // Fields are private and `new` is test-only, so production
        // callers can only ever pass this exact spec; pin its values
        // so the live weight/room slice cannot drift to a custom
        // component or multiplier unnoticed.
        assert_eq!(BundleSpec::VANILLA.component, "minecraft:bundle_contents");
        assert_eq!(BundleSpec::VANILLA.capacity_multiplier, 1);
        assert_eq!(BundleSpec::VANILLA.capacity(), Ok(Fraction::ONE));
        // `CustomBundleContents::capacity` is the one `pub`
        // getter with no production caller (crafting's
        // test-called wrapper only); pin the vanilla value it
        // reports so that demotion stays a visibility fact,
        // not a behaviour drift.
        let contents =
            CustomBundleContents::from_items(&test_items(), Vec::new(), BundleSpec::VANILLA)
                .unwrap();
        assert_eq!(contents.capacity(), Fraction::ONE);
        // The vanilla component id is borrowed, not boxed:
        // constructing contents on the live insert/remove
        // path allocates no copy of the constant id. A
        // custom component id stays owned.
        assert!(matches!(
            &contents.component,
            std::borrow::Cow::Borrowed(_)
        ));
        assert_eq!(&*contents.component, "minecraft:bundle_contents");
        let custom = CustomBundleContents::from_items(
            &test_items(),
            Vec::new(),
            BundleSpec::new("mymod:pouch_contents", 1),
        )
        .unwrap();
        assert!(matches!(
            &custom.component,
            std::borrow::Cow::Owned(_)
        ));
        assert_eq!(&*custom.component, "mymod:pouch_contents");
    }

    #[test]
    fn undamaged_damageable_stacks_merge_damaged_ones_do_not() {
        // Vanilla `findStackIndex` gates on `ItemStack.isStackable()`:
        // max stack > 1 and (not damageable or not damaged). A sword
        // whose `max_stack_size` was raised past 1 merges while
        // undamaged, and stops merging once damaged.
        let mut items = test_items();
        let sword = ItemInfo {
            id: "minecraft:diamond_sword".into(),
            max_stack: 1,
            max_damage: 1561,
            components: vec![
                "minecraft:max_stack_size".into(),
                "minecraft:max_damage".into(),
                "minecraft:damage".into(),
            ],
            ..Default::default()
        };
        std::sync::Arc::make_mut(&mut items.items).insert(sword.id.clone(), sword);
        let raised = |count, damage| {
            let mut stack = ItemStack::new("minecraft:diamond_sword", count);
            stack.damage = damage;
            stack
                .data_mut()
                .set_other("minecraft:max_stack_size", Some(Tag::Int(64)));
            stack
        };
        let counts = |contents: &CustomBundleContents| {
            contents
                .items()
                .iter()
                .map(|s| s.count)
                .collect::<Vec<_>>()
        };
        // Undamaged: merges into the twin already inside.
        let mut contents =
            CustomBundleContents::from_items(&items, vec![raised(1, 0)], BundleSpec::VANILLA)
                .unwrap();
        let mut offered = raised(2, 0);
        assert_eq!(
            contents.try_insert(&items, &mut offered, true).unwrap(),
            2
        );
        assert_eq!(counts(&contents), vec![3]);
        // Damaged twin inside, undamaged offered: components differ,
        // no merge. Damaged offered onto a damaged twin: same
        // components, but `isStackable` refuses, still no merge.
        for (inside_damage, offered_damage) in [(5, 0), (5, 5)] {
            let mut contents = CustomBundleContents::from_items(
                &items,
                vec![raised(1, inside_damage)],
                BundleSpec::VANILLA,
            )
            .unwrap();
            let mut offered = raised(2, offered_damage);
            assert_eq!(
                contents.try_insert(&items, &mut offered, true).unwrap(),
                2
            );
            assert_eq!(counts(&contents), vec![2, 1]);
        }
    }

    #[test]
    fn bees_outweigh_bundle_contents_in_get_weight_order() {
        let items = test_items();
        // A bundle holding 32 stone (1/2 + 1/16) that also carries
        // non-empty minecraft:bees: vanilla getWeight returns ONE
        // before ever reading the bundle component.
        let mut occupied = ItemStack::new("minecraft:bundle", 1);
        {
            let data = occupied.data_mut();
            data.bundle_contents = vec![ItemStack::new("minecraft:stone", 32)];
            data.set_other(
                "minecraft:bees",
                Some(Tag::List(vec![Tag::compound([(
                    "entity_data",
                    Tag::compound([("id", string("minecraft:bee"))]),
                )])])),
            );
        }
        let contents =
            CustomBundleContents::from_items(&items, vec![occupied.clone()], BundleSpec::VANILLA)
                .unwrap();
        assert_eq!(contents.weight(), Fraction::ONE);
        assert!(contents.is_full());
        // The offered-stack path (room_for) weighs it the same way:
        // exactly one fits an empty bundle, not one-and-a-bit.
        let empty =
            CustomBundleContents::from_items(&items, Vec::new(), BundleSpec::VANILLA).unwrap();
        assert_eq!(empty.room_for(&items, &occupied).unwrap(), 1);
        // Empty bees list does not trigger the rule: contents + 1/16.
        let mut vacant = occupied;
        vacant
            .data_mut()
            .set_other("minecraft:bees", Some(Tag::List(vec![])));
        let contents =
            CustomBundleContents::from_items(&items, vec![vacant], BundleSpec::VANILLA).unwrap();
        assert_eq!(contents.weight(), Fraction::new(9, 16).unwrap());
    }

    #[test]
    fn a_value_entry_wins_over_its_own_removal_entry() {
        // One patch entry per component type: a compound
        // carrying both `id` and `!id` landed the value (it
        // sorts after the removal), as `contents_of` /
        // `max_stack` already read their modelled components.
        // `custom_component_tag` checked the removal first, so
        // both-keys bees weighed by contents and a both-keys
        // custom bundle read as missing; a removal alone must
        // still suppress the prototype default.
        let items = test_items();
        let bees = Tag::List(vec![Tag::compound([(
            "entity_data",
            Tag::compound([("id", string("minecraft:bee"))]),
        )])]);
        let mut occupied = ItemStack::new("minecraft:bundle", 1);
        {
            let data = occupied.data_mut();
            data.bundle_contents = vec![ItemStack::new("minecraft:stone", 32)];
            data.set_other("minecraft:bees", Some(bees));
            data.set_other(
                "!minecraft:bees",
                Some(Tag::Compound(Default::default())),
            );
        }
        let contents =
            CustomBundleContents::from_items(&items, vec![occupied], BundleSpec::VANILLA)
                .unwrap();
        assert_eq!(contents.weight(), Fraction::ONE);
        // Both keys on the custom component: the stored list
        // is read, not `Missing`.
        let spec = BundleSpec::new(POUCH_COMPONENT, 1);
        let mut pouch = pouch_with_raw(Tag::List(vec![Tag::compound([
            ("id", string("minecraft:stone")),
            ("count", Tag::Int(32)),
        ])]));
        pouch.data_mut().set_other(
            &format!("!{POUCH_COMPONENT}"),
            Some(Tag::Compound(Default::default())),
        );
        let contents = CustomBundleContents::of(&items, &pouch, spec).unwrap();
        assert_eq!(contents.items(), &[ItemStack::new("minecraft:stone", 32)]);
        // Removal alone still removes: the pouch prototype's
        // empty-list default must not resurrect the component.
        let mut removed = ItemStack::new("mymod:pouch", 1);
        removed.data_mut().set_other(
            &format!("!{POUCH_COMPONENT}"),
            Some(Tag::Compound(Default::default())),
        );
        assert_eq!(
            CustomBundleContents::of(&items, &removed, spec).err(),
            Some(CustomBundleError::Missing)
        );
    }

    #[test]
    fn registry_max_stack_past_i32_max_saturates_instead_of_wrapping() {
        // `item.max_stack as i32` wrapped u32::MAX to -1, and the
        // `.max(1)` floor then weighed the stack as a full bundle.
        let mut items = test_items();
        let huge = ItemInfo {
            id: "mymod:huge_stack".into(),
            max_stack: u32::MAX,
            components: vec!["minecraft:max_stack_size".into()],
            ..Default::default()
        };
        std::sync::Arc::make_mut(&mut items.items).insert(huge.id.clone(), huge);
        let stack = ItemStack::new("mymod:huge_stack", 1);
        assert_eq!(max_stack(&items, &stack), i32::MAX as u32);
    }

    #[test]
    fn stale_selected_index_normalizes_to_none_on_read() {
        let items = test_items();
        let bundle = |selected: i32| {
            let mut bundle = ItemStack::new("minecraft:bundle", 1);
            let data = bundle.data_mut();
            data.bundle_contents = vec![
                ItemStack::new("minecraft:stone", 10),
                ItemStack::new("minecraft:dirt", 5),
            ];
            data.bundle_selected = BundleSelected(selected);
            bundle
        };
        // A valid index is preserved exactly on read (insert
        // remaps it to the same stack, see
        // `insert_remaps_selected_to_the_same_stack`; remove
        // clears it).
        let contents =
            CustomBundleContents::of(&items, &bundle(1), BundleSpec::VANILLA).unwrap();
        assert_eq!(contents.selected(), 1);
        // Out-of-range indices (past the end, or below -1) read
        // back as no selection instead of being adopted and
        // re-stored by the Bedrock view after insert/remove.
        for stale in [2, 99, -2] {
            let contents =
                CustomBundleContents::of(&items, &bundle(stale), BundleSpec::VANILLA).unwrap();
            assert_eq!(contents.selected(), -1, "selected {stale}");
        }
    }

    #[test]
    fn insert_remaps_selected_to_the_same_stack() {
        // The Bedrock view preserves `selected` through insert
        // and adopts `selected()` back, so the front-insert
        // (chunk-split under the Bedrock stack limit) must keep
        // the selection naming the same stack; keeping the
        // numeric index retargeted it onto an inserted chunk
        // and the next `remove_one` output the wrong stack.
        let items = test_items();
        let contents_with = |inside: Vec<ItemStack>, selected: i32| {
            let mut bundle = ItemStack::new("minecraft:bundle", 1);
            let data = bundle.data_mut();
            data.bundle_contents = inside;
            data.bundle_selected = BundleSelected(selected);
            CustomBundleContents::of(&items, &bundle, BundleSpec::VANILLA).unwrap()
        };
        // Fresh kind lands in front: the selected arrow shifts
        // one slot back and is still what `remove_one` outputs.
        let mut contents = contents_with(
            vec![
                ItemStack::new("minecraft:stone", 10),
                ItemStack::new("minecraft:arrow", 5),
            ],
            1,
        );
        let mut offered = ItemStack::new("minecraft:apple", 1);
        assert_eq!(
            contents
                .try_insert_with_limit(&items, &mut offered, true, 64)
                .unwrap(),
            (1, None)
        );
        assert_eq!(contents.selected(), 2);
        assert_eq!(&*contents.items()[2].item, "minecraft:arrow");
        let removed = contents.remove_one(&items).unwrap().unwrap();
        assert_eq!(&*removed.item, "minecraft:arrow");
        // The selected stack is the merge target: it lands as
        // the front chunk(s), so the selection follows to 0.
        let mut contents = contents_with(
            vec![
                ItemStack::new("minecraft:stone", 10),
                ItemStack::new("minecraft:arrow", 5),
            ],
            0,
        );
        let mut offered = ItemStack::new("minecraft:stone", 1);
        assert_eq!(
            contents
                .try_insert_with_limit(&items, &mut offered, true, 64)
                .unwrap(),
            (1, Some(0))
        );
        assert_eq!(contents.selected(), 0);
        assert_eq!(contents.items()[0].count, 11);
        // Merge target before the selection: removal and the
        // front chunk cancel, the apple stays selected.
        let mut contents = contents_with(
            vec![
                ItemStack::new("minecraft:stone", 10),
                ItemStack::new("minecraft:arrow", 5),
                ItemStack::new("minecraft:apple", 1),
            ],
            2,
        );
        let mut offered = ItemStack::new("minecraft:stone", 1);
        contents
            .try_insert_with_limit(&items, &mut offered, true, 64)
            .unwrap();
        assert_eq!(contents.selected(), 2);
        assert_eq!(&*contents.items()[2].item, "minecraft:apple");
        // Multi-chunk split (limit 16, 59 fit): the selected
        // dirt shifts by all four front chunks.
        let mut contents = contents_with(vec![ItemStack::new("minecraft:arrow", 5)], 0);
        let mut offered = ItemStack::new("minecraft:stone", 64);
        assert_eq!(
            contents
                .try_insert_with_limit(&items, &mut offered, true, 16)
                .unwrap(),
            (59, None)
        );
        assert_eq!(contents.items().len(), 5);
        assert_eq!(contents.selected(), 4);
        assert_eq!(&*contents.items()[4].item, "minecraft:arrow");
    }

    #[test]
    fn try_insert_with_limit_room_gate_merge_index_and_chunk_limit() {
        // The production Bedrock entry (`src/items.rs`
        // `BundleContents::try_insert`): room gate, merge-to-front
        // with the pre-insert merge index, and a chunk limit that
        // is not the weight divisor.
        let items = test_items();
        // Merge: 60 stone inside leaves room for exactly 4 more;
        // the merged stack moves to the front at the limit.
        let mut contents = CustomBundleContents::from_items(
            &items,
            vec![
                ItemStack::new("minecraft:apple", 1),
                ItemStack::new("minecraft:stone", 60),
            ],
            BundleSpec::VANILLA,
        )
        .unwrap();
        let mut offered = ItemStack::new("minecraft:stone", 10);
        assert_eq!(
            contents
                .try_insert_with_limit(&items, &mut offered, true, 64)
                .unwrap(),
            (3, Some(1))
        );
        assert_eq!(offered.count, 7);
        assert_eq!(
            contents
                .items()
                .iter()
                .map(|s| (&*s.item, s.count))
                .collect::<Vec<_>>(),
            vec![("minecraft:stone", 63), ("minecraft:apple", 1)]
        );
        assert!(contents.is_full());
        // Fresh kind, partial room: only what fits moves, to the
        // front, and no merge index is reported.
        let mut contents = CustomBundleContents::from_items(
            &items,
            vec![ItemStack::new("minecraft:stone", 32)],
            BundleSpec::VANILLA,
        )
        .unwrap();
        let mut offered = ItemStack::new("minecraft:apple", 64);
        assert_eq!(
            contents
                .try_insert_with_limit(&items, &mut offered, true, 64)
                .unwrap(),
            (32, None)
        );
        assert_eq!(offered.count, 32);
        assert_eq!(
            contents
                .items()
                .iter()
                .map(|s| (&*s.item, s.count))
                .collect::<Vec<_>>(),
            vec![("minecraft:apple", 32), ("minecraft:stone", 32)]
        );
        // Empty nested bundle: weighs 1/16 (the view's
        // `max_stack_size` of 16) but chunks at the real limit 1,
        // so 16 single bundles fill it and never merge.
        let mut contents =
            CustomBundleContents::from_items(&items, Vec::new(), BundleSpec::VANILLA).unwrap();
        let mut offered = ItemStack::new("minecraft:bundle", 20);
        offered
            .data_mut()
            .set_other("minecraft:max_stack_size", Some(Tag::Int(16)));
        assert_eq!(
            contents
                .try_insert_with_limit(&items, &mut offered, true, 1)
                .unwrap(),
            (16, None)
        );
        assert_eq!(offered.count, 4);
        assert_eq!(contents.items().len(), 16);
        assert!(contents.items().iter().all(|s| s.count == 1));
        assert_eq!(contents.weight(), Fraction::ONE);
        assert!(contents.is_full());
    }

    #[test]
    fn refused_insert_leaves_contents_weight_and_offered_untouched() {
        // The production Bedrock entry must refuse atomically:
        // no room (full bundle) and `fits == false` both leave
        // items, weight, selection and the offered stack exactly
        // as they were, so the view never adopts a half-insert.
        let items = test_items();
        let mut contents = CustomBundleContents::from_items(
            &items,
            vec![ItemStack::new("minecraft:stone", 64)],
            BundleSpec::VANILLA,
        )
        .unwrap();
        let before_items = contents.items().to_vec();
        let before_weight = contents.weight();
        let mut offered = ItemStack::new("minecraft:apple", 10);
        assert_eq!(
            contents
                .try_insert_with_limit(&items, &mut offered, true, 64)
                .unwrap(),
            (0, None)
        );
        assert_eq!(
            contents
                .try_insert_with_limit(&items, &mut offered, false, 64)
                .unwrap(),
            (0, None)
        );
        assert_eq!(contents.items(), before_items);
        assert_eq!(contents.weight(), before_weight);
        assert_eq!(contents.selected(), -1);
        assert_eq!(offered.count, 10);
    }

    #[test]
    fn shulker_boxes_never_insert_even_when_caller_says_fits() {
        // Vanilla `canItemBeInBundle` excludes shulker boxes
        // (`canFitInsideContainerItems` is false for them); the
        // Bedrock view passes `fits: true` unconditionally, and
        // a shulker's weight of exactly 1 otherwise fit an empty
        // bundle. Every vanilla spelling is refused atomically.
        let items = test_items();
        for name in [
            "minecraft:shulker_box",
            "shulker_box",
            "minecraft:undyed_shulker_box",
            "minecraft:red_shulker_box",
            "minecraft:silver_shulker_box",
            "minecraft:light_gray_shulker_box",
        ] {
            let mut contents =
                CustomBundleContents::from_items(&items, Vec::new(), BundleSpec::VANILLA)
                    .unwrap();
            let mut offered = ItemStack::new(name, 1);
            assert_eq!(
                contents
                    .try_insert_with_limit(&items, &mut offered, true, 1)
                    .unwrap(),
                (0, None),
                "{name}"
            );
            assert_eq!(offered.count, 1, "{name}");
            assert!(contents.items().is_empty(), "{name}");
            assert_eq!(contents.weight(), Fraction::ZERO, "{name}");
        }
        // Lookalikes are not vanilla shulker boxes: a foreign
        // namespace and a suffix-only name still insert (the
        // caller's `fits` answer decides for them).
        for name in ["mymod:red_shulker_box", "minecraft:notshulker_box"] {
            let mut contents =
                CustomBundleContents::from_items(&items, Vec::new(), BundleSpec::VANILLA)
                    .unwrap();
            let mut offered = ItemStack::new(name, 1);
            assert_eq!(
                contents
                    .try_insert_with_limit(&items, &mut offered, true, 1)
                    .unwrap(),
                (1, None),
                "{name}"
            );
            assert_eq!(offered.count, 0, "{name}");
        }
    }

    #[test]
    fn non_empty_bundle_never_inserts_even_when_caller_says_fits() {
        // `canItemBeInBundle` also requires the offered stack's
        // bundle contents to be empty: a filled bundle weighs
        // contents + 1/16, which fits an empty bundle, so
        // without this gate only the Bedrock view's pre-check
        // in `src/items.rs` kept bundle-in-bundle out. Refusal
        // is atomic, and it is the component that decides, not
        // the item: a crafted stone carrying contents is
        // refused too, while an empty bundle still inserts
        // (pinned by the 16-empty-bundles case above).
        let items = test_items();
        for name in ["minecraft:bundle", "minecraft:stone"] {
            let mut contents =
                CustomBundleContents::from_items(&items, Vec::new(), BundleSpec::VANILLA)
                    .unwrap();
            let mut offered = ItemStack::new(name, 1);
            offered.data_mut().bundle_contents =
                vec![ItemStack::new("minecraft:stone", 1)];
            assert_eq!(
                contents
                    .try_insert_with_limit(&items, &mut offered, true, 1)
                    .unwrap(),
                (0, None),
                "{name}"
            );
            assert_eq!(offered.count, 1, "{name}");
            assert!(contents.items().is_empty(), "{name}");
            assert_eq!(contents.weight(), Fraction::ZERO, "{name}");
        }
    }

    #[test]
    fn insert_and_remove_maintain_weight_incrementally() {
        // Vanilla `Mutable` adds/subtracts the moved stack's
        // weight instead of re-summing the contents: a merge
        // insert that fills the bundle, then `remove_one` of
        // that merged front stack, lands exactly on the weight
        // of what remains.
        let items = test_items();
        let mut contents = CustomBundleContents::from_items(
            &items,
            vec![
                ItemStack::new("minecraft:apple", 16),
                ItemStack::new("minecraft:stone", 32),
            ],
            BundleSpec::VANILLA,
        )
        .unwrap();
        assert_eq!(contents.weight(), Fraction::new(3, 4).unwrap());
        let mut offered = ItemStack::new("minecraft:stone", 32);
        assert_eq!(
            contents
                .try_insert_with_limit(&items, &mut offered, true, 64)
                .unwrap(),
            (16, Some(1))
        );
        assert_eq!(contents.weight(), Fraction::ONE);
        let removed = contents.remove_one(&items).unwrap().unwrap();
        assert_eq!(&*removed.item, "minecraft:stone");
        assert_eq!(removed.count, 48);
        assert_eq!(contents.weight(), Fraction::new(1, 4).unwrap());
        assert_eq!(contents.items().len(), 1);
    }

    #[test]
    fn merge_target_is_first_same_stack_and_damageable_gate_is_exact() {
        // Vanilla `findStackIndex` has no count-below-limit gate
        // and `isStackable` refuses only a damaged DAMAGEABLE
        // stack (`has(MAX_DAMAGE) && !has(UNBREAKABLE)`).
        let items = test_items();
        let counts = |contents: &CustomBundleContents| {
            contents
                .items()
                .iter()
                .map(|s| s.count)
                .collect::<Vec<_>>()
        };
        // Weight divisor (99) above the chunk limit (64): the
        // inside stack already sits AT the limit with room to
        // spare, and is still the merge target; the total
        // re-chunks to front remainder + full chunk.
        let raised = |count| {
            let mut stack = ItemStack::new("minecraft:stone", count);
            stack
                .data_mut()
                .set_other("minecraft:max_stack_size", Some(Tag::Int(99)));
            stack
        };
        let mut contents =
            CustomBundleContents::from_items(&items, vec![raised(64)], BundleSpec::VANILLA)
                .unwrap();
        let mut offered = raised(10);
        assert_eq!(
            contents
                .try_insert_with_limit(&items, &mut offered, true, 64)
                .unwrap(),
            (10, Some(0))
        );
        assert_eq!(counts(&contents), vec![10, 64]);
        // Crafted damage on a non-damageable item merges: stone
        // has no `max_damage`, so `isDamaged` is false however
        // large the damage value.
        let hurt = |count| {
            let mut stack = ItemStack::new("minecraft:stone", count);
            stack.damage = 5;
            stack
        };
        let mut contents =
            CustomBundleContents::from_items(&items, vec![hurt(1)], BundleSpec::VANILLA)
                .unwrap();
        let mut offered = hurt(2);
        assert_eq!(
            contents
                .try_insert(&items, &mut offered, true)
                .unwrap(),
            2
        );
        assert_eq!(counts(&contents), vec![3]);
        // A damaged damageable stack carrying `unbreakable` is
        // not damageable either, so it merges too (the plain
        // damaged sword refusal is pinned above).
        let mut items = test_items();
        let sword = ItemInfo {
            id: "minecraft:diamond_sword".into(),
            max_stack: 1,
            max_damage: 1561,
            components: vec![
                "minecraft:max_stack_size".into(),
                "minecraft:max_damage".into(),
                "minecraft:damage".into(),
            ],
            ..Default::default()
        };
        std::sync::Arc::make_mut(&mut items.items).insert(sword.id.clone(), sword);
        let unbreakable = |count| {
            let mut stack = ItemStack::new("minecraft:diamond_sword", count);
            stack.damage = 5;
            let data = stack.data_mut();
            data.set_other("minecraft:max_stack_size", Some(Tag::Int(64)));
            data.set_other(
                "minecraft:unbreakable",
                Some(Tag::Compound(Default::default())),
            );
            stack
        };
        let mut contents =
            CustomBundleContents::from_items(&items, vec![unbreakable(1)], BundleSpec::VANILLA)
                .unwrap();
        let mut offered = unbreakable(2);
        assert_eq!(
            contents
                .try_insert(&items, &mut offered, true)
                .unwrap(),
            2
        );
        assert_eq!(counts(&contents), vec![3]);
    }

    #[test]
    fn unstackable_stack_never_merges_whatever_the_chunk_limit() {
        // Vanilla `findStackIndex` gates on `isStackable()` --
        // the stack's own max stack > 1 -- not on the chunk
        // limit the caller supplies for splitting: a
        // `max_stack_size` 1 stack offered at limit 64 must
        // land as its own stack, not merge into its twin
        // (capacity 2 so the second whole-bundle-weight
        // piece has room at all).
        let items = test_items();
        let spec = BundleSpec::new(POUCH_COMPONENT, 2);
        let single = |count| {
            let mut stack = ItemStack::new("minecraft:stone", count);
            stack
                .data_mut()
                .set_other("minecraft:max_stack_size", Some(Tag::Int(1)));
            stack
        };
        let mut contents =
            CustomBundleContents::from_items(&items, vec![single(1)], spec).unwrap();
        let mut offered = single(1);
        assert_eq!(
            contents
                .try_insert_with_limit(&items, &mut offered, true, 64)
                .unwrap(),
            (1, None)
        );
        assert_eq!(offered.count, 0);
        assert_eq!(
            contents
                .items()
                .iter()
                .map(|s| s.count)
                .collect::<Vec<_>>(),
            vec![1, 1]
        );
    }

    #[test]
    fn bedrock_weight_divisor_is_exact_not_suffix_based() {
        // Exact vanilla shulker boxes weigh the whole bundle;
        // bundles (plain/dyed, bare or namespaced) weigh 1/16.
        for name in [
            "minecraft:shulker_box",
            "red_shulker_box",
            "minecraft:silver_shulker_box",
            "undyed_shulker_box",
            "minecraft:undyed_shulker_box",
        ] {
            assert_eq!(bedrock_weight_divisor(name, 64), 1, "{name}");
        }
        for name in [
            "minecraft:bundle",
            "bundle",
            "minecraft:red_bundle",
            "light_gray_bundle",
        ] {
            assert_eq!(bedrock_weight_divisor(name, 1), 16, "{name}");
        }
        // Empty beehive/bee nest and shulker lookalikes weigh by
        // their vanilla max stack: only a non-empty `bees`
        // component (which no Bedrock caller sets) weighs 1,
        // and the insert gate above lets lookalikes in.
        for name in [
            "minecraft:beehive",
            "minecraft:bee_nest",
            "minecraft:notshulker_box",
            "mymod:red_shulker_box",
            "mymod:bundle",
            "minecraft:_bundle",
            // A `*_bundle` suffix alone is not a bundle: only
            // the plain and sixteen dyed spellings weigh 1/16,
            // and Bedrock has no legacy `silver_bundle`.
            "minecraft:fake_bundle",
            "fake_bundle",
            "minecraft:silver_bundle",
            "minecraft:stone",
            // The single namespace parse: an empty or foreign
            // namespace is never vanilla, however exact the
            // path after the colon reads, and an empty vanilla
            // path is no bundle either.
            ":bundle",
            ":red_shulker_box",
            "red_shulker_box:extra",
            "minecraft:",
            "minecraft:red_bundle:extra",
        ] {
            assert_eq!(bedrock_weight_divisor(name, 64), 64, "{name}");
        }
        assert_eq!(bedrock_weight_divisor("minecraft:ender_pearl", 16), 16);
        assert_eq!(bedrock_weight_divisor("minecraft:stone", 0), 1);
    }

    #[test]
    fn display_scaling_saturates_instead_of_wrapping_on_crafted_weights() {
        // Just under full with a huge numerator/denominator:
        // Java's wrapping `imul` turned the bar scale negative.
        let near_full = Fraction::new(i32::MAX - 1, i32::MAX).unwrap();
        assert_eq!(mul_and_truncate(near_full, 12), 11);
        assert_eq!(mul_and_truncate(near_full, 94), 93);
        // Crafted overfull contents (one stack of `i32::MAX`
        // stone): the bar is the full red 13 the Bedrock view
        // documents (`1..=13`), never a wrapped negative width.
        let items = test_items();
        let contents = CustomBundleContents::from_items(
            &items,
            vec![ItemStack::new("minecraft:stone", i32::MAX as u32)],
            BundleSpec::VANILLA,
        )
        .unwrap();
        assert!(contents.is_full());
        assert_eq!(contents.bar(), Some((13, 0xFF5454)));
        assert_eq!(contents.scaled_fill(94), 94);
    }

    #[test]
    fn crafted_long_max_stack_size_saturates_and_shown_hidden_count_saturates() {
        // A crafted `Long` max_stack_size past i32::MAX saturates
        // to i32::MAX instead of truncating modulo 2^32 to a
        // small divisor that would fill the bundle.
        let items = test_items();
        let mut stack = ItemStack::new("minecraft:stone", 1);
        stack.data_mut().set_other(
            "minecraft:max_stack_size",
            Some(Tag::Long(i64::from(i32::MAX) + 64)),
        );
        assert_eq!(max_stack(&items, &stack), i32::MAX as u32);
        // Thirteen crafted stacks: 8 shown, the hidden `+N`
        // saturates at u32::MAX instead of wrapping.
        let contents = CustomBundleContents {
            component: BundleSpec::VANILLA.component.into(),
            capacity: Fraction::ONE,
            items: (0..13)
                .map(|_| ItemStack::new("minecraft:stone", u32::MAX))
                .collect(),
            weight: Fraction::ZERO,
            selected: -1,
        };
        let (shown, hidden) = contents.shown();
        assert_eq!(shown.len(), 8);
        assert_eq!(hidden, u32::MAX);
    }

    #[test]
    fn phantom_empty_stacks_are_not_bundle_contents() {
        // `[air x1]` / `[stone x0]` children are empty slots,
        // not items: they must not weigh, show, merge or come
        // back out of `remove_one`, however the contents were
        // built. A foreign `other:air` is a real item.
        let items = test_items();
        let mut contents = CustomBundleContents::from_items(
            &items,
            vec![
                ItemStack::new("minecraft:air", 1),
                ItemStack::new("minecraft:stone", 0),
                ItemStack::new("cave_air", 64),
                ItemStack::new("minecraft:stone", 32),
            ],
            BundleSpec::VANILLA,
        )
        .unwrap();
        assert_eq!(contents.items().len(), 1);
        assert_eq!(contents.weight(), Fraction::new(1, 2).unwrap());
        assert_eq!(contents.shown_count(), 1);
        let removed = contents.remove_one(&items).unwrap().unwrap();
        assert_eq!((&*removed.item, removed.count), ("minecraft:stone", 32));
        // A phantom count past i32::MAX is skipped, not a
        // weight-overflow error.
        let contents = CustomBundleContents::from_items(
            &items,
            vec![ItemStack::new("minecraft:void_air", u32::MAX)],
            BundleSpec::VANILLA,
        )
        .unwrap();
        assert!(contents.items().is_empty());
        assert_eq!(contents.weight(), Fraction::ZERO);
        let contents = CustomBundleContents::from_items(
            &items,
            vec![ItemStack::new("other:air", 1)],
            BundleSpec::VANILLA,
        )
        .unwrap();
        assert_eq!(contents.items().len(), 1);

        // `of` drops phantoms and remaps `selected` onto the
        // same surviving stack; a selection naming a phantom
        // clears instead of retargeting.
        let bundle_with = |selected: i32| {
            let mut bundle = ItemStack::new("minecraft:bundle", 1);
            let data = bundle.data_mut();
            data.bundle_contents = vec![
                ItemStack::new("minecraft:air", 1),
                ItemStack::new("minecraft:stone", 10),
                ItemStack::new("minecraft:arrow", 5),
            ];
            data.bundle_selected = BundleSelected(selected);
            CustomBundleContents::of(&items, &bundle, BundleSpec::VANILLA).unwrap()
        };
        let mut contents = bundle_with(2);
        assert_eq!(contents.items().len(), 2);
        assert_eq!(contents.selected(), 1);
        assert_eq!(&*contents.remove_one(&items).unwrap().unwrap().item, "minecraft:arrow");
        let contents = bundle_with(0);
        assert_eq!(contents.selected(), -1);
        assert_eq!(&*contents.items()[0].item, "minecraft:stone");

        // An offered air stack never inserts (the Bedrock
        // air-use candidate scan filters only `count > 0`),
        // and a bundle holding only phantoms is the empty
        // bundle: it weighs 1/16 and inserts as one.
        let mut contents =
            CustomBundleContents::from_items(&items, Vec::new(), BundleSpec::VANILLA).unwrap();
        let mut offered = ItemStack::new("minecraft:air", 64);
        assert_eq!(
            contents.try_insert_with_limit(&items, &mut offered, true, 64).unwrap(),
            (0, None)
        );
        assert_eq!(offered.count, 64);
        assert!(contents.items().is_empty());
        let mut phantom_filled = ItemStack::new("minecraft:bundle", 1);
        phantom_filled.data_mut().bundle_contents =
            vec![ItemStack::new("minecraft:air", 1)];
        assert_eq!(
            contents.try_insert_with_limit(&items, &mut phantom_filled, true, 1).unwrap(),
            (1, None)
        );
        assert_eq!(contents.weight(), Fraction::new(1, 16).unwrap());
        // The inserted stack is the empty bundle it read as:
        // its phantom child does not ride along to be
        // resurrected by a later encode/open, while the
        // offered remainder keeps its own data untouched.
        assert!(
            contents.items()[0]
                .data()
                .is_none_or(|d| d.bundle_contents.is_empty())
        );
        // A surviving stack's direct children are cleaned at
        // construction too, with the nested selection remapped
        // onto the same child (arrow, index 2 -> 1).
        let mut inner = ItemStack::new("minecraft:bundle", 1);
        {
            let data = inner.data_mut();
            data.bundle_contents = vec![
                ItemStack::new("minecraft:air", 1),
                ItemStack::new("minecraft:stone", 10),
                ItemStack::new("minecraft:arrow", 5),
            ];
            data.bundle_selected = BundleSelected(2);
        }
        let contents =
            CustomBundleContents::from_items(&items, vec![inner], BundleSpec::VANILLA).unwrap();
        let data = contents.items()[0].data().unwrap();
        assert_eq!(
            data.bundle_contents
                .iter()
                .map(|s| &*s.item)
                .collect::<Vec<_>>(),
            vec!["minecraft:stone", "minecraft:arrow"]
        );
        assert_eq!(data.bundle_selected.0, 1);
    }

    #[test]
    fn phantom_only_contents_keep_the_empty_component_weight() {
        // A non-bundle item carrying phantom-only contents
        // reads as carrying an empty `bundle_contents`
        // component: vanilla `getWeight` weighs it 1/16, not
        // by its leaf max stack. Stripping the phantoms
        // without landing the explicit-empty marker stored
        // the plain item instead, so `from_items` weighed it
        // 1/64 and an insert (weighed 1/16 on the way in)
        // left 3/64 of maintained weight behind after
        // `remove_one` subtracted the leaf weight.
        let items = test_items();
        let phantom_carrier = || {
            let mut stack = ItemStack::new("minecraft:stone", 1);
            stack.data_mut().bundle_contents = vec![ItemStack::new("minecraft:air", 1)];
            stack
        };
        let contents =
            CustomBundleContents::from_items(&items, vec![phantom_carrier()], BundleSpec::VANILLA)
                .unwrap();
        assert_eq!(contents.weight(), Fraction::new(1, 16).unwrap());
        assert_eq!(
            contents_of(&items, &contents.items()[0]),
            Some(&[][..])
        );
        // Insert and remove round-trip the same 1/16: the
        // room gate, the maintained weight and the removal
        // subtraction all read the empty component.
        let mut contents =
            CustomBundleContents::from_items(&items, Vec::new(), BundleSpec::VANILLA).unwrap();
        assert_eq!(contents.room_for(&items, &phantom_carrier()).unwrap(), 16);
        let mut offered = phantom_carrier();
        assert_eq!(
            contents
                .try_insert_with_limit(&items, &mut offered, true, 64)
                .unwrap(),
            (1, None)
        );
        assert_eq!(contents.weight(), Fraction::new(1, 16).unwrap());
        let removed = contents.remove_one(&items).unwrap().unwrap();
        assert_eq!(&*removed.item, "minecraft:stone");
        assert_eq!(contents_of(&items, &removed), Some(&[][..]));
        assert!(contents.items().is_empty());
        assert_eq!(contents.weight(), Fraction::ZERO);
    }

    #[test]
    fn offered_phantom_children_merge_into_the_normalized_twin_inside() {
        // The stack already inside was normalized at
        // construction: its phantom child dropped and the
        // explicit-empty marker landed. The offered twin's
        // phantom children were stripped only when prototype
        // cleaning changed something -- a no-op against an
        // empty catalog -- so the same-components merge read
        // the two identical empty carriers as different stacks
        // and the insert landed beside its twin instead of
        // merging into it.
        let items = test_items();
        let phantom_carrier = || {
            let mut stack = ItemStack::new("minecraft:stone", 1);
            stack.data_mut().bundle_contents = vec![ItemStack::new("minecraft:air", 1)];
            stack
        };
        let mut contents =
            CustomBundleContents::from_items(&items, vec![phantom_carrier()], BundleSpec::VANILLA)
                .unwrap();
        assert_eq!(contents.weight(), Fraction::new(1, 16).unwrap());
        let mut offered = phantom_carrier();
        assert_eq!(
            contents
                .try_insert_with_limit(&items, &mut offered, true, 64)
                .unwrap(),
            (1, Some(0))
        );
        assert_eq!(contents.items().len(), 1);
        assert_eq!(contents.items()[0].count, 2);
        assert_eq!(contents.weight(), Fraction::new(1, 8).unwrap());
        // Only the inserted clone was normalized: the offered
        // remainder keeps its phantom child, apart from its
        // count.
        assert_eq!(offered.count, 0);
        assert_eq!(offered.data().unwrap().bundle_contents.len(), 1);
        let removed = contents.remove_one(&items).unwrap().unwrap();
        assert_eq!(removed.count, 2);
        assert_eq!(contents_of(&items, &removed), Some(&[][..]));
        assert_eq!(contents.weight(), Fraction::ZERO);
    }

    #[test]
    fn empty_store_and_destroyed_clear_the_contents_removal() {
        // Storing/emptying lands `minecraft:bundle_contents`:
        // a leftover `!minecraft:bundle_contents` removal made
        // the emptied bundle read back as `Missing` instead of
        // an empty bundle (and weigh as a leaf when nested).
        let items = test_items();
        let removal = |bundle: &mut ItemStack| {
            bundle.data_mut().set_other(
                "!minecraft:bundle_contents",
                Some(Tag::Compound(Default::default())),
            );
        };
        // Empty store onto a removed-component bundle.
        let mut bundle = ItemStack::new("minecraft:bundle", 1);
        removal(&mut bundle);
        CustomBundleContents::from_items(&items, Vec::new(), BundleSpec::VANILLA)
            .unwrap()
            .store(&items, &mut bundle)
            .unwrap();
        let contents =
            CustomBundleContents::of(&items, &bundle, BundleSpec::VANILLA).unwrap();
        assert!(contents.items().is_empty());
        assert_eq!(contents.weight(), Fraction::ZERO);
        // Destroyed spill, then the emptied bundle reads empty.
        let mut bundle = ItemStack::new("minecraft:bundle", 1);
        bundle.data_mut().bundle_contents = vec![ItemStack::new("minecraft:stone", 3)];
        removal(&mut bundle);
        assert_eq!(
            destroyed(&mut bundle),
            vec![ItemStack::new("minecraft:stone", 3)]
        );
        let contents =
            CustomBundleContents::of(&items, &bundle, BundleSpec::VANILLA).unwrap();
        assert!(contents.items().is_empty());
        // Already-empty destruction still lands `EMPTY`: the
        // removal and a stale selection do not survive it.
        let mut bundle = ItemStack::new("minecraft:bundle", 1);
        removal(&mut bundle);
        bundle.data_mut().bundle_selected = BundleSelected(3);
        assert_eq!(destroyed(&mut bundle), Vec::<ItemStack>::new());
        let contents =
            CustomBundleContents::of(&items, &bundle, BundleSpec::VANILLA).unwrap();
        assert!(contents.items().is_empty());
        assert_eq!(contents.selected(), -1);
        // The generalized path likewise: a pouch whose patch
        // only removes its (default-empty) component spills
        // nothing and reads back empty, not `Missing`.
        let mut pouch = ItemStack::new("mymod:pouch", 1);
        pouch.data_mut().set_other(
            &format!("!{POUCH_COMPONENT}"),
            Some(Tag::Compound(Default::default())),
        );
        let spec = BundleSpec::new(POUCH_COMPONENT, 1);
        assert_eq!(
            destroyed_for(&items, &mut pouch, spec).unwrap(),
            Vec::<ItemStack>::new()
        );
        let contents = CustomBundleContents::of(&items, &pouch, spec).unwrap();
        assert!(contents.items().is_empty());
        // The same landing on an item whose prototype does not
        // carry `bundle_contents` at all (a crafted carrier):
        // the modelled empty vec alone is no component there,
        // so an empty store and a destruction both read back
        // `Missing` (and weighed by the leaf max stack nested,
        // 1/64 for stone) instead of the empty bundle's 1/16.
        let mut carrier = ItemStack::new("minecraft:stone", 1);
        CustomBundleContents::from_items(&items, Vec::new(), BundleSpec::VANILLA)
            .unwrap()
            .store(&items, &mut carrier)
            .unwrap();
        let contents =
            CustomBundleContents::of(&items, &carrier, BundleSpec::VANILLA).unwrap();
        assert!(contents.items().is_empty());
        let outer =
            CustomBundleContents::from_items(&items, vec![carrier], BundleSpec::VANILLA)
                .unwrap();
        assert_eq!(outer.weight(), Fraction::new(1, 16).unwrap());
        let mut carrier = ItemStack::new("minecraft:stone", 1);
        carrier.data_mut().bundle_contents = vec![ItemStack::new("minecraft:arrow", 3)];
        assert_eq!(
            destroyed_for(&items, &mut carrier, BundleSpec::VANILLA).unwrap(),
            vec![ItemStack::new("minecraft:arrow", 3)]
        );
        let contents =
            CustomBundleContents::of(&items, &carrier, BundleSpec::VANILLA).unwrap();
        assert!(contents.items().is_empty());
        let outer =
            CustomBundleContents::from_items(&items, vec![carrier], BundleSpec::VANILLA)
                .unwrap();
        assert_eq!(outer.weight(), Fraction::new(1, 16).unwrap());
        // A non-empty store onto a carrier still holding the
        // explicit empty marker leaves the modelled contents
        // as the only entry, not the stale empty list beside
        // them.
        let mut carrier = ItemStack::new("minecraft:stone", 1);
        carrier
            .data_mut()
            .set_other("minecraft:bundle_contents", Some(Tag::List(Vec::new())));
        CustomBundleContents::from_items(
            &items,
            vec![ItemStack::new("minecraft:arrow", 3)],
            BundleSpec::VANILLA,
        )
        .unwrap()
        .store(&items, &mut carrier)
        .unwrap();
        assert!(
            carrier
                .data()
                .is_some_and(|d| d.other("minecraft:bundle_contents").is_none()),
            "stale empty marker survived a non-empty store: {carrier:?}"
        );
        let contents =
            CustomBundleContents::of(&items, &carrier, BundleSpec::VANILLA).unwrap();
        assert_eq!(contents.items(), &[ItemStack::new("minecraft:arrow", 3)]);
    }

    #[test]
    fn toggle_selected_outside_the_contents_keeps_the_selection() {
        // Vanilla `toggleSelectedItem` only lands the component
        // when the index is the current selection (clearing it)
        // or inside the contents (selecting it); any other
        // out-of-range toggle is a no-op. Clearing on a stray
        // index lost the player's selection to a click vanilla
        // ignores.
        let mut bundle = ItemStack::new("minecraft:bundle", 1);
        bundle.data_mut().bundle_contents = vec![
            ItemStack::new("minecraft:stone", 10),
            ItemStack::new("minecraft:arrow", 5),
            ItemStack::new("minecraft:apple", 2),
        ];
        toggle_selected(&mut bundle, 2);
        assert_eq!(bundle.data().unwrap().bundle_selected.0, 2);
        for stray in [3, 99, -2] {
            toggle_selected(&mut bundle, stray);
            assert_eq!(
                bundle.data().unwrap().bundle_selected.0,
                2,
                "toggle {stray}"
            );
        }
        // Toggling the selected index itself still clears, and a
        // stray toggle with nothing selected stays unselected.
        toggle_selected(&mut bundle, 2);
        assert_eq!(bundle.data().unwrap().bundle_selected.0, -1);
        toggle_selected(&mut bundle, 99);
        assert_eq!(bundle.data().unwrap().bundle_selected.0, -1);
        // A stale selection naming no stack is likewise only
        // cleared by toggling that exact index, not by an
        // unrelated out-of-range one.
        let mut bundle = ItemStack::new("minecraft:bundle", 1);
        bundle.data_mut().bundle_selected = BundleSelected(3);
        toggle_selected(&mut bundle, 0);
        assert_eq!(bundle.data().unwrap().bundle_selected.0, 3);
        toggle_selected(&mut bundle, 3);
        assert_eq!(bundle.data().unwrap().bundle_selected.0, -1);
    }

    #[test]
    fn from_items_cleans_prototype_equal_patches_like_of() {
        // `of` runs `clean_stacks` over the children, so a child
        // decoded without the registry carrying a patch entry
        // equal to its prototype (`max_stack_size: 64` on stone)
        // reads back as the plain stack vanilla's `applyPatch`
        // lands. `from_items` did not, so the same child built
        // from an explicit list would not merge with a plain
        // offered twin and `remove_one` handed the patch back.
        let mut items = test_items();
        items.component_defaults = std::sync::Arc::new(std::collections::HashMap::from([(
            "minecraft:stone".to_owned(),
            [("minecraft:max_stack_size".into(), Tag::Int(64))]
                .into_iter()
                .collect(),
        )]));
        let mut patched = ItemStack::new("minecraft:stone", 10);
        patched
            .data_mut()
            .set_other("minecraft:max_stack_size", Some(Tag::Int(64)));
        // The cleaned child is the plain stack on the way out,
        // at the same weight the explicit divisor weighed.
        let mut contents =
            CustomBundleContents::from_items(&items, vec![patched.clone()], BundleSpec::VANILLA)
                .unwrap();
        assert_eq!(contents.weight(), Fraction::new(5, 32).unwrap());
        let removed = contents.remove_one(&items).unwrap().unwrap();
        assert_eq!(removed.count, 10);
        assert!(
            removed
                .data()
                .is_none_or(|d| d.other("minecraft:max_stack_size").is_none()),
            "prototype-equal patch survived from_items: {removed:?}"
        );
        // And a plain offered twin merges into it instead of
        // landing as a second stack beside it.
        let mut contents =
            CustomBundleContents::from_items(&items, vec![patched], BundleSpec::VANILLA).unwrap();
        let mut offered = ItemStack::new("minecraft:stone", 5);
        assert_eq!(
            contents
                .try_insert_with_limit(&items, &mut offered, true, 64)
                .unwrap(),
            (5, Some(0))
        );
        assert_eq!(contents.items().len(), 1);
        assert_eq!(contents.items()[0].count, 15);
    }

    #[test]
    fn insert_cleans_a_prototype_equal_patch_on_the_offered_stack() {
        // The reverse of the `from_items` cleaning above: the
        // plain twin is already inside and the offered stack
        // carries the prototype-equal patch (`max_stack_size:
        // 64` on stone). Uncleaned, the offered stack did not
        // merge into its twin and the inserted chunks stored a
        // patch `remove_one` handed back, which a re-read
        // through `of` would then silently drop.
        let mut items = test_items();
        items.component_defaults = std::sync::Arc::new(std::collections::HashMap::from([(
            "minecraft:stone".to_owned(),
            [("minecraft:max_stack_size".into(), Tag::Int(64))]
                .into_iter()
                .collect(),
        )]));
        let mut contents = CustomBundleContents::from_items(
            &items,
            vec![ItemStack::new("minecraft:stone", 10)],
            BundleSpec::VANILLA,
        )
        .unwrap();
        let mut offered = ItemStack::new("minecraft:stone", 5);
        offered
            .data_mut()
            .set_other("minecraft:max_stack_size", Some(Tag::Int(64)));
        assert_eq!(
            contents
                .try_insert_with_limit(&items, &mut offered, true, 64)
                .unwrap(),
            (5, Some(0))
        );
        assert_eq!(contents.items().len(), 1);
        assert_eq!(contents.items()[0].count, 15);
        assert_eq!(contents.weight(), Fraction::new(15, 64).unwrap());
        // Only the inserted chunks were cleaned: the offered
        // remainder keeps its patch, apart from its count.
        assert_eq!(offered.count, 0);
        assert!(
            offered
                .data()
                .is_some_and(|d| d.other("minecraft:max_stack_size").is_some()),
            "offered remainder was rewritten: {offered:?}"
        );
        let removed = contents.remove_one(&items).unwrap().unwrap();
        assert_eq!(removed.count, 15);
        assert!(
            removed
                .data()
                .is_none_or(|d| d.other("minecraft:max_stack_size").is_none()),
            "prototype-equal patch survived insert: {removed:?}"
        );
    }

    #[test]
    fn vanilla_destroyed_for_missing_and_cleans_the_spill_like_custom() {
        // The generalized `destroyed_for` reads through `of`:
        // a stack that never carried the component is
        // `Missing` and untouched, and spilled children come
        // back cleaned of prototype-equal patches. The vanilla
        // branch delegated straight to `destroyed`, so a plain
        // stone read as an already-empty bundle (and lost a
        // stale selection `of` would never have read), and a
        // spilled child kept `max_stack_size: 64` on stone.
        let mut items = test_items();
        items.component_defaults = std::sync::Arc::new(std::collections::HashMap::from([(
            "minecraft:stone".to_owned(),
            [("minecraft:max_stack_size".into(), Tag::Int(64))]
                .into_iter()
                .collect(),
        )]));
        // Never carried the component: `Missing`, untouched.
        let mut stone = ItemStack::new("minecraft:stone", 1);
        stone.data_mut().bundle_selected = BundleSelected(3);
        assert_eq!(
            destroyed_for(&items, &mut stone, BundleSpec::VANILLA),
            Err(CustomBundleError::Missing)
        );
        assert_eq!(stone.data().unwrap().bundle_selected.0, 3);
        let mut stone = ItemStack::new("minecraft:stone", 1);
        assert_eq!(
            destroyed_for(&items, &mut stone, BundleSpec::VANILLA),
            Err(CustomBundleError::Missing)
        );
        assert!(stone.data().is_none());
        // A carried bundle spills its child cleaned, and the
        // emptied bundle still reads back empty.
        let mut patched = ItemStack::new("minecraft:stone", 10);
        patched
            .data_mut()
            .set_other("minecraft:max_stack_size", Some(Tag::Int(64)));
        let mut bundle = ItemStack::new("minecraft:bundle", 1);
        bundle.data_mut().bundle_contents = vec![patched];
        let spilled = destroyed_for(&items, &mut bundle, BundleSpec::VANILLA).unwrap();
        assert_eq!(spilled.len(), 1);
        assert_eq!(spilled[0].count, 10);
        assert!(
            spilled[0]
                .data()
                .is_none_or(|d| d.other("minecraft:max_stack_size").is_none()),
            "prototype-equal patch survived destroyed_for spill: {spilled:?}"
        );
        let contents =
            CustomBundleContents::of(&items, &bundle, BundleSpec::VANILLA).unwrap();
        assert!(contents.items().is_empty());
    }

    #[test]
    fn borrowed_weight_walk_reads_nested_contents_without_touching_the_source() {
        // The weight walk borrows the root contents and a
        // nested bundle's modelled contents instead of cloning
        // them; the exact fractions and the source stack must
        // read the same as the cloning walk did, on both the
        // contents path (`from_items`/`valid_contents_weight`)
        // and the offered-stack path (`room_for`), and a
        // decoded custom list (the owned arm) weighs the same.
        let items = test_items();
        let mut inner = ItemStack::new("minecraft:bundle", 1);
        inner.data_mut().bundle_contents = vec![ItemStack::new("minecraft:stone", 16)];
        // Inner bundle: 16/64 contents + 1/16 = 5/16.
        assert!(valid_contents_weight(&items, std::slice::from_ref(&inner)));
        let contents = CustomBundleContents::from_items(
            &items,
            vec![inner.clone(), ItemStack::new("minecraft:stone", 16)],
            BundleSpec::VANILLA,
        )
        .unwrap();
        assert_eq!(contents.weight(), Fraction::new(9, 16).unwrap());
        let empty =
            CustomBundleContents::from_items(&items, Vec::new(), BundleSpec::VANILLA).unwrap();
        assert_eq!(empty.room_for(&items, &inner).unwrap(), 3);
        // The borrowed reads left the source exactly as built.
        let inside = &inner.data().unwrap().bundle_contents;
        assert_eq!(inside.len(), 1);
        assert_eq!(inside[0].count, 16);
        // Owned arm: a custom pouch decoding [stone x32]
        // weighs 32/64 + 1/16 = 9/16 inside another pouch.
        let spec = BundleSpec::new(POUCH_COMPONENT, 1);
        let pouch = pouch_with_raw(Tag::List(vec![crate::item_nbt::item_to_nbt(
            &ItemStack::new("minecraft:stone", 32),
        )]));
        let contents =
            CustomBundleContents::from_items(&items, vec![pouch], spec).unwrap();
        assert_eq!(contents.weight(), Fraction::new(9, 16).unwrap());
    }

    #[test]
    fn borrowed_nested_frames_weigh_deep_vanilla_chains_without_cloning_contents() {
        // Modelled vanilla contents nested under a borrowed
        // frame now enter their child frame as the borrowed
        // slice `nested_contents_of_with_info` already
        // returned, instead of cloning the contents vec (an
        // allocation plus an `Arc` bump per stack) at every
        // nesting level. The walk is read-only, so a deep
        // chain must weigh exactly as the cloning walk did --
        // parent counts, sibling leaves and a phantom-only
        // nested frame included -- and weigh the same again
        // on a second walk over the untouched source.
        let items = test_items();
        // Inner piece: 16/64 contents + 1/16 = 5/16.
        let mut inner = ItemStack::new("minecraft:bundle", 1);
        inner.data_mut().bundle_contents = vec![ItemStack::new("minecraft:stone", 16)];
        // Middle piece: (2 * 5/16 + 16/64) contents + 1/16
        // = 15/16, carried as a single stack.
        let mut middle = ItemStack::new("minecraft:bundle", 1);
        let mut inner_pair = inner.clone();
        inner_pair.count = 2;
        middle.data_mut().bundle_contents =
            vec![inner_pair, ItemStack::new("minecraft:apple", 16)];
        let inside = vec![middle.clone(), ItemStack::new("minecraft:stone", 32)];
        assert!(valid_contents_weight(&items, &inside));
        let contents =
            CustomBundleContents::from_items(&items, inside.clone(), BundleSpec::VANILLA)
                .unwrap();
        // 15/16 + 32/64 = 23/16.
        assert_eq!(contents.weight(), Fraction::new(23, 16).unwrap());
        // Second walk over the same source: identical, and
        // the offered-stack path agrees (one middle piece
        // fits an empty bundle, a second does not).
        let again =
            CustomBundleContents::from_items(&items, inside, BundleSpec::VANILLA).unwrap();
        assert_eq!(again.weight(), Fraction::new(23, 16).unwrap());
        let empty =
            CustomBundleContents::from_items(&items, Vec::new(), BundleSpec::VANILLA).unwrap();
        assert_eq!(empty.room_for(&items, &middle).unwrap(), 1);
        // The borrowed frames left every level as built.
        let middle_inside = &middle.data().unwrap().bundle_contents;
        assert_eq!(middle_inside.len(), 2);
        assert_eq!(middle_inside[0].count, 2);
        assert_eq!(
            middle_inside[0].data().unwrap().bundle_contents[0].count,
            16
        );
        assert_eq!(middle_inside[1].count, 16);
        // A phantom-only nested bundle still pushes its
        // (now borrowed) frame and weighs the empty 1/16.
        let mut carrier = ItemStack::new("minecraft:bundle", 1);
        carrier.data_mut().bundle_contents = vec![
            ItemStack::new("minecraft:air", 1),
            ItemStack::new("minecraft:stone", 0),
        ];
        assert_eq!(
            contents_weight_for(&items, &[carrier], BundleSpec::VANILLA.component).unwrap(),
            Fraction::new(1, 16).unwrap()
        );
    }

    #[test]
    fn weight_walk_reuses_one_registry_entry_without_changing_weights() {
        // The walk resolves each stack's registry entry once
        // and reuses it for the bees, nested-contents and
        // leaf checks (previously up to three `Items::get`
        // lookups per stack, each allocating a normalized id
        // for a bare name). Every branch must weigh exactly
        // as the repeated-lookup walk did: a bare-name leaf
        // (registry fallback), a patched `max_stack_size`
        // leaf, a bees carrier (whole bundle, contents not
        // weighed), and a nested bundle (contents + 1/16).
        let items = test_items();
        let mut patched = ItemStack::new("minecraft:apple", 8);
        patched
            .data_mut()
            .set_other("minecraft:max_stack_size", Some(Tag::Int(16)));
        let mut bees = ItemStack::new("minecraft:stone", 1);
        bees.data_mut().set_other(
            "minecraft:bees",
            Some(Tag::List(vec![Tag::Int(1)])),
        );
        let mut inner = ItemStack::new("minecraft:bundle", 1);
        inner.data_mut().bundle_contents = vec![ItemStack::new("minecraft:stone", 16)];
        let inside = vec![
            ItemStack::new("stone", 32),
            patched,
            bees,
            inner,
        ];
        assert!(valid_contents_weight(&items, &inside));
        let contents =
            CustomBundleContents::from_items(&items, inside, BundleSpec::VANILLA).unwrap();
        // 32/64 + 8/16 + 1 + (16/64 + 1/16) = 37/16.
        assert_eq!(contents.weight(), Fraction::new(37, 16).unwrap());
        // The offered-stack path (`item_weight_for`, behind
        // `room_for`) reuses its entry the same way.
        let empty =
            CustomBundleContents::from_items(&items, Vec::new(), BundleSpec::VANILLA).unwrap();
        assert_eq!(
            empty.room_for(&items, &ItemStack::new("stone", 1)).unwrap(),
            64
        );
    }

    #[test]
    fn insert_resolves_the_offered_stack_once_without_changing_outcomes() {
        // The insert gate, weight and merge check share one
        // registry/nested-contents resolution of the offered
        // stack (previously up to three registry lookups and
        // two nested-contents reads per click). The shared
        // resolution must keep the old evaluation order in
        // every branch: the vanilla filled-bundle gate still
        // refuses before the bees weight is read, a custom
        // bees carrier still inserts at a whole bundle
        // without its malformed custom list being decoded, a
        // bare-name leaf still merges by its registry max
        // stack, an empty bundle at limit 1 still never
        // merges, and the reordered damageable gate still
        // refuses only a damaged damageable stack.
        let items = test_items();
        // Filled bundle carrying bees: gate refusal, nothing
        // moves, the whole-bundle bees weight never lands.
        let mut contents =
            CustomBundleContents::from_items(&items, Vec::new(), BundleSpec::VANILLA).unwrap();
        let mut filled = ItemStack::new("minecraft:bundle", 1);
        filled.data_mut().bundle_contents = vec![ItemStack::new("minecraft:stone", 16)];
        filled
            .data_mut()
            .set_other("minecraft:bees", Some(Tag::List(vec![Tag::Int(1)])));
        assert_eq!(
            contents
                .try_insert_with_limit(&items, &mut filled, true, 1)
                .unwrap(),
            (0, None)
        );
        assert_eq!(filled.count, 1);
        assert!(contents.items().is_empty());
        assert_eq!(contents.weight(), Fraction::ZERO);
        // Custom spec, bees beside a malformed custom list:
        // the list is never decoded, the carrier fills the
        // pouch on its own.
        let spec = BundleSpec::new(POUCH_COMPONENT, 1);
        let mut contents =
            CustomBundleContents::from_items(&items, Vec::new(), spec).unwrap();
        let mut carrier = ItemStack::new("minecraft:stone", 1);
        carrier
            .data_mut()
            .set_other("minecraft:bees", Some(Tag::List(vec![Tag::Int(1)])));
        carrier.data_mut().set_other(POUCH_COMPONENT, Some(Tag::Int(7)));
        assert_eq!(
            contents
                .try_insert_with_limit(&items, &mut carrier, true, 64)
                .unwrap(),
            (1, None)
        );
        assert_eq!(carrier.count, 0);
        assert_eq!(contents.weight(), Fraction::ONE);
        assert!(contents.is_full());
        // Bare-name leaf: registry fallback resolves the max
        // stack once for both the leaf weight and the merge.
        let mut contents = CustomBundleContents::from_items(
            &items,
            vec![ItemStack::new("stone", 10)],
            BundleSpec::VANILLA,
        )
        .unwrap();
        let mut offered = ItemStack::new("stone", 5);
        assert_eq!(
            contents
                .try_insert_with_limit(&items, &mut offered, true, 64)
                .unwrap(),
            (5, Some(0))
        );
        assert_eq!(contents.items()[0].count, 15);
        assert_eq!(contents.weight(), Fraction::new(15, 64).unwrap());
        // Empty nested bundle at its real limit of 1: inserts
        // beside its twin, never into it.
        let mut contents = CustomBundleContents::from_items(
            &items,
            vec![ItemStack::new("minecraft:bundle", 1)],
            BundleSpec::VANILLA,
        )
        .unwrap();
        let mut offered = ItemStack::new("minecraft:bundle", 1);
        assert_eq!(
            contents
                .try_insert_with_limit(&items, &mut offered, true, 1)
                .unwrap(),
            (1, None)
        );
        assert_eq!(contents.items().len(), 2);
        assert_eq!(contents.weight(), Fraction::new(1, 8).unwrap());
        // Damaged damageable: no merge. The same stack made
        // unbreakable merges again.
        let damaged = |count, unbreakable| {
            let mut stack = ItemStack::new("minecraft:stone", count);
            stack.damage = 1;
            stack
                .data_mut()
                .set_other("minecraft:max_damage", Some(Tag::Int(100)));
            if unbreakable {
                stack.data_mut().set_other(
                    "minecraft:unbreakable",
                    Some(Tag::Compound(Default::default())),
                );
            }
            stack
        };
        let mut contents = CustomBundleContents::from_items(
            &items,
            vec![damaged(10, false)],
            BundleSpec::VANILLA,
        )
        .unwrap();
        let mut offered = damaged(5, false);
        assert_eq!(
            contents
                .try_insert_with_limit(&items, &mut offered, true, 64)
                .unwrap(),
            (5, None)
        );
        assert_eq!(contents.items().len(), 2);
        assert_eq!(contents.items()[0].count, 5);
        let mut contents = CustomBundleContents::from_items(
            &items,
            vec![damaged(10, true)],
            BundleSpec::VANILLA,
        )
        .unwrap();
        let mut offered = damaged(5, true);
        assert_eq!(
            contents
                .try_insert_with_limit(&items, &mut offered, true, 64)
                .unwrap(),
            (5, Some(0))
        );
        assert_eq!(contents.items()[0].count, 15);
    }

    #[test]
    fn merge_insert_keeps_the_merged_stacks_identity_without_growing() {
        // A merge insert's surviving front chunk is the stack
        // that was already inside, grown -- not a clone of the
        // offered stack rotated into its place. The clone path
        // silently replaced the merged stack's provenance
        // `stack_id` with the offered stack's (the identity
        // the returned merge index exists to preserve), and
        // reserving a slot for every chunk reallocated the
        // contents even when the merge's final length fit the
        // capacity already held.
        use horizon_core::provenance::StackId;
        let items = test_items();
        let tracked = |count, raw| {
            let mut stack = ItemStack::new("minecraft:stone", count);
            stack.stack_id = StackId::from_raw(raw);
            stack
        };
        // Front merge, single chunk: grown in place, no
        // growth, selection and the stacks behind it unmoved.
        let mut contents = CustomBundleContents {
            component: BundleSpec::VANILLA.component.into(),
            capacity: Fraction::ONE,
            items: vec![tracked(10, 111), ItemStack::new("minecraft:apple", 16)],
            weight: Fraction::new(13, 32).unwrap(),
            selected: 1,
        };
        let capacity = contents.items.capacity();
        let mut offered = tracked(5, 222);
        assert_eq!(
            contents
                .try_insert_with_limit(&items, &mut offered, true, 64)
                .unwrap(),
            (5, Some(0))
        );
        assert_eq!(offered.count, 0);
        assert_eq!(contents.items().len(), 2);
        assert_eq!(contents.items()[0].count, 15);
        assert_eq!(contents.items()[0].stack_id.raw(), 111);
        assert_eq!(&*contents.items()[1].item, "minecraft:apple");
        assert_eq!(contents.selected(), 1);
        assert_eq!(contents.weight(), Fraction::new(31, 64).unwrap());
        assert_eq!(contents.items.capacity(), capacity);
        // Merge that re-chunks (divisor 99 over the limit 64):
        // the front remainder chunk is still the merged
        // stack, only the full chunk behind it is a clone.
        let raised = |count, raw| {
            let mut stack = tracked(count, raw);
            stack
                .data_mut()
                .set_other("minecraft:max_stack_size", Some(Tag::Int(99)));
            stack
        };
        let mut contents =
            CustomBundleContents::from_items(&items, vec![raised(64, 333)], BundleSpec::VANILLA)
                .unwrap();
        let mut offered = raised(10, 444);
        assert_eq!(
            contents
                .try_insert_with_limit(&items, &mut offered, true, 64)
                .unwrap(),
            (10, Some(0))
        );
        assert_eq!(
            contents
                .items()
                .iter()
                .map(|s| s.count)
                .collect::<Vec<_>>(),
            vec![10, 64]
        );
        assert_eq!(contents.items()[0].stack_id.raw(), 333);
    }

    #[test]
    fn drop_phantoms_compacts_in_place_without_a_new_allocation() {
        // `normalize_contents` runs on every contents read;
        // dropping phantoms must reuse the caller's buffer
        // (same pointer and capacity) instead of allocating a
        // second vec and moving every stack into it, while
        // order and the `selected` remap stay exactly as the
        // allocating compaction left them.
        let mut inside = vec![
            ItemStack::new("minecraft:stone", 10),
            ItemStack::new("minecraft:apple", 16),
        ];
        inside.reserve(8);
        let (ptr, capacity) = (inside.as_ptr(), inside.capacity());
        let (kept, selected) = drop_phantoms(inside, 1);
        assert_eq!(kept.as_ptr(), ptr);
        assert_eq!(kept.capacity(), capacity);
        assert_eq!(selected, 1);
        assert_eq!(
            kept.iter().map(|s| s.count).collect::<Vec<_>>(),
            vec![10, 16]
        );
        // With phantoms present the same buffer compacts and
        // a surviving selection shifts past the dropped slots.
        let mut inside = vec![
            ItemStack::new("minecraft:air", 1),
            ItemStack::new("minecraft:stone", 10),
            ItemStack::new("minecraft:apple", 0),
            ItemStack::new("minecraft:apple", 16),
        ];
        inside.reserve(8);
        let (ptr, capacity) = (inside.as_ptr(), inside.capacity());
        let (kept, selected) = drop_phantoms(inside, 3);
        assert_eq!(kept.as_ptr(), ptr);
        assert_eq!(kept.capacity(), capacity);
        assert_eq!(selected, 1);
        assert_eq!(
            kept.iter().map(|s| s.count).collect::<Vec<_>>(),
            vec![10, 16]
        );
        // A selection naming a phantom, or a stale index,
        // still normalizes to none.
        let phantom_selected = vec![
            ItemStack::new("minecraft:air", 1),
            ItemStack::new("minecraft:stone", 10),
        ];
        assert_eq!(drop_phantoms(phantom_selected, 0).1, -1);
        let stale = vec![ItemStack::new("minecraft:stone", 10)];
        assert_eq!(drop_phantoms(stale, 7).1, -1);
    }

    #[test]
    fn single_chunk_merge_behind_the_front_rotates_only_the_prefix() {
        // A single-chunk merge into a stack behind the front
        // grows that stack and rotates only the prefix up to
        // it; the general remove/push/rotate-whole-contents
        // path moved every stack behind the target too. The
        // result must read exactly as that path left it:
        // merged stack in front keeping its provenance
        // `stack_id`, the stacks it jumped over behind it in
        // order, the tail unmoved, selection still naming the
        // same stack, and no buffer growth.
        use horizon_core::provenance::StackId;
        let items = test_items();
        let contents_with = |selected: i32| {
            let mut stone = ItemStack::new("minecraft:stone", 10);
            stone.stack_id = StackId::from_raw(111);
            let mut contents = CustomBundleContents::from_items(
                &items,
                vec![
                    ItemStack::new("minecraft:apple", 16),
                    stone,
                    ItemStack::new("minecraft:arrow", 16),
                ],
                BundleSpec::VANILLA,
            )
            .unwrap();
            contents.selected = selected;
            contents
        };
        let offered = || {
            let mut stack = ItemStack::new("minecraft:stone", 5);
            stack.stack_id = StackId::from_raw(222);
            stack
        };
        // Selection behind the merge target: removal and the
        // front chunk cancel, the arrow stays selected.
        let mut contents = contents_with(2);
        let (ptr, capacity) = (contents.items.as_ptr(), contents.items.capacity());
        let mut stack = offered();
        assert_eq!(
            contents
                .try_insert_with_limit(&items, &mut stack, true, 64)
                .unwrap(),
            (5, Some(1))
        );
        assert_eq!(stack.count, 0);
        assert_eq!(
            contents
                .items()
                .iter()
                .map(|s| (&*s.item, s.count))
                .collect::<Vec<_>>(),
            vec![
                ("minecraft:stone", 15),
                ("minecraft:apple", 16),
                ("minecraft:arrow", 16)
            ]
        );
        assert_eq!(contents.items()[0].stack_id.raw(), 111);
        assert_eq!(contents.selected(), 2);
        assert_eq!(contents.weight(), Fraction::new(47, 64).unwrap());
        assert_eq!(contents.items.as_ptr(), ptr);
        assert_eq!(contents.items.capacity(), capacity);
        // Selection on the merge target follows it to the front.
        let mut contents = contents_with(1);
        let mut stack = offered();
        contents
            .try_insert_with_limit(&items, &mut stack, true, 64)
            .unwrap();
        assert_eq!(contents.selected(), 0);
        assert_eq!(&*contents.items()[0].item, "minecraft:stone");
        // Selection before the merge target shifts one slot back.
        let mut contents = contents_with(0);
        let mut stack = offered();
        contents
            .try_insert_with_limit(&items, &mut stack, true, 64)
            .unwrap();
        assert_eq!(contents.selected(), 1);
        assert_eq!(&*contents.items()[1].item, "minecraft:apple");
    }

    #[test]
    fn empty_catalog_skips_cleaning_but_keeps_stamped_divisors() {
        // The Bedrock view's catalog is empty, so cleaning is
        // a guaranteed no-op there; `clean_against_catalog`
        // now skips it instead of hashing every stack's item
        // id for a lookup that can only miss. The skip must
        // not become a clean: a stamped `max_stack_size`
        // divisor survives `from_items`, `of` and insert
        // exactly as the no-op cleaning left it, while a
        // non-empty catalog still cleans prototype-equal
        // patches through the same helper.
        let items = test_items();
        assert!(items.component_defaults.is_empty());
        let stamped = |count| {
            let mut stack = ItemStack::new("minecraft:stone", count);
            stack
                .data_mut()
                .set_other("minecraft:max_stack_size", Some(Tag::Int(16)));
            stack
        };
        let mut probe = vec![stamped(8)];
        assert!(!clean_against_catalog(&mut probe, &items));
        assert!(
            probe[0]
                .data()
                .is_some_and(|d| d.other("minecraft:max_stack_size").is_some()),
            "empty catalog cleaned the stamped divisor: {probe:?}"
        );
        // Read paths weigh by the stamped divisor (8/16),
        // not the registry max stack (8/64).
        let mut contents =
            CustomBundleContents::from_items(&items, vec![stamped(8)], BundleSpec::VANILLA)
                .unwrap();
        assert_eq!(contents.weight(), Fraction::new(1, 2).unwrap());
        let mut bundle = ItemStack::new("minecraft:bundle", 1);
        bundle.data_mut().bundle_contents = vec![stamped(8)];
        let read = CustomBundleContents::of(&items, &bundle, BundleSpec::VANILLA).unwrap();
        assert_eq!(read.weight(), Fraction::new(1, 2).unwrap());
        // Insert merges the stamped twin and keeps its patch.
        let mut offered = stamped(4);
        assert_eq!(
            contents
                .try_insert_with_limit(&items, &mut offered, true, 64)
                .unwrap(),
            (4, Some(0))
        );
        assert_eq!(contents.items().len(), 1);
        assert_eq!(contents.items()[0].count, 12);
        assert_eq!(contents.weight(), Fraction::new(3, 4).unwrap());
        assert!(
            contents.items()[0]
                .data()
                .is_some_and(|d| d.other("minecraft:max_stack_size").is_some()),
            "stamped divisor lost on insert: {:?}",
            contents.items()[0]
        );
        // The same helper with a catalog still cleans.
        let mut catalogued = test_items();
        catalogued.component_defaults = std::sync::Arc::new(std::collections::HashMap::from([(
            "minecraft:stone".to_owned(),
            [("minecraft:max_stack_size".into(), Tag::Int(64))]
                .into_iter()
                .collect(),
        )]));
        let mut patched = ItemStack::new("minecraft:stone", 10);
        patched
            .data_mut()
            .set_other("minecraft:max_stack_size", Some(Tag::Int(64)));
        let mut probe = vec![patched];
        assert!(clean_against_catalog(&mut probe, &catalogued));
        assert!(
            probe[0]
                .data()
                .is_none_or(|d| d.other("minecraft:max_stack_size").is_none()),
            "catalogued cleaning stopped cleaning: {probe:?}"
        );
    }

    #[test]
    fn insert_borrows_a_clean_offered_stack_without_changing_outcomes() {
        // Against the Bedrock view's empty catalog, cleaning
        // is a no-op and a phantom-free offered stack strips
        // to itself, so the insert gate/weight/merge identity
        // now borrow it instead of cloning on every click.
        // Every outcome must read exactly as the cloning
        // insert left it: a full-bundle refusal untouched, a
        // single-chunk merge growing the stack already inside
        // (keeping its provenance), a single fresh chunk
        // landing at the front with the offered components
        // and provenance, and a phantom-carrying offer still
        // taking the owned path and landing stripped.
        use horizon_core::provenance::StackId;
        let items = test_items();
        assert!(items.component_defaults.is_empty());
        let stamped = |count, raw| {
            let mut stack = ItemStack::new("minecraft:stone", count);
            stack
                .data_mut()
                .set_other("minecraft:max_stack_size", Some(Tag::Int(16)));
            stack.stack_id = StackId::from_raw(raw);
            stack
        };
        // Refused: full bundle, offered and contents untouched.
        let mut contents = CustomBundleContents::from_items(
            &items,
            vec![ItemStack::new("minecraft:stone", 64)],
            BundleSpec::VANILLA,
        )
        .unwrap();
        let mut offered = stamped(4, 555);
        assert_eq!(
            contents
                .try_insert_with_limit(&items, &mut offered, true, 64)
                .unwrap(),
            (0, None)
        );
        assert_eq!(offered.count, 4);
        assert_eq!(contents.items().len(), 1);
        assert_eq!(contents.items()[0].count, 64);
        assert_eq!(contents.weight(), Fraction::ONE);
        // Single-chunk front merge: the inside stack grows
        // and keeps its identity; the stamped divisor (8/16
        // + 4/16) still decides the weight.
        let mut contents =
            CustomBundleContents::from_items(&items, vec![stamped(8, 111)], BundleSpec::VANILLA)
                .unwrap();
        let mut offered = stamped(4, 222);
        assert_eq!(
            contents
                .try_insert_with_limit(&items, &mut offered, true, 64)
                .unwrap(),
            (4, Some(0))
        );
        assert_eq!(offered.count, 0);
        assert_eq!(contents.items().len(), 1);
        assert_eq!(contents.items()[0].count, 12);
        assert_eq!(contents.items()[0].stack_id.raw(), 111);
        assert_eq!(contents.weight(), Fraction::new(3, 4).unwrap());
        // Single fresh chunk: lands in front of the existing
        // stack with the offered patch and provenance, and
        // the selection shifts onto the same stack as before.
        let mut contents = CustomBundleContents::from_items(
            &items,
            vec![ItemStack::new("minecraft:apple", 16)],
            BundleSpec::VANILLA,
        )
        .unwrap();
        contents.selected = 0;
        let mut offered = stamped(4, 333);
        assert_eq!(
            contents
                .try_insert_with_limit(&items, &mut offered, true, 64)
                .unwrap(),
            (4, None)
        );
        assert_eq!(offered.count, 0);
        assert_eq!(
            contents
                .items()
                .iter()
                .map(|s| (&*s.item, s.count))
                .collect::<Vec<_>>(),
            vec![("minecraft:stone", 4), ("minecraft:apple", 16)]
        );
        assert_eq!(contents.items()[0].stack_id.raw(), 333);
        assert!(
            contents.items()[0]
                .data()
                .is_some_and(|d| d.other("minecraft:max_stack_size").is_some()),
            "stamped divisor lost on fresh insert: {:?}",
            contents.items()[0]
        );
        assert_eq!(contents.selected(), 1);
        assert_eq!(contents.weight(), Fraction::new(1, 2).unwrap());
        // Phantom-carrying offer: still owned, stripped and
        // landed as the empty bundle the gate weighed.
        let mut contents =
            CustomBundleContents::from_items(&items, Vec::new(), BundleSpec::VANILLA).unwrap();
        let mut offered = ItemStack::new("minecraft:bundle", 1);
        offered
            .data_mut()
            .set_other("minecraft:max_stack_size", Some(Tag::Int(16)));
        offered.data_mut().bundle_contents = vec![ItemStack::new("minecraft:air", 1)];
        assert_eq!(
            contents
                .try_insert_with_limit(&items, &mut offered, true, 1)
                .unwrap(),
            (1, None)
        );
        assert_eq!(offered.count, 0);
        assert_eq!(contents.items().len(), 1);
        assert!(
            contents.items()[0]
                .data()
                .is_some_and(|d| d.bundle_contents.is_empty()),
            "phantom child landed inside: {:?}",
            contents.items()[0]
        );
        assert_eq!(contents.weight(), Fraction::new(1, 16).unwrap());
        // Multi-chunk fresh insert: the template lands as
        // the last chunk instead of being cloned and
        // dropped; chunk order, counts and weight are the
        // cloning path's (16 empty bundles at 1/16 fill it).
        let mut contents =
            CustomBundleContents::from_items(&items, Vec::new(), BundleSpec::VANILLA).unwrap();
        let mut offered = ItemStack::new("minecraft:bundle", 20);
        offered
            .data_mut()
            .set_other("minecraft:max_stack_size", Some(Tag::Int(16)));
        assert_eq!(
            contents
                .try_insert_with_limit(&items, &mut offered, true, 1)
                .unwrap(),
            (16, None)
        );
        assert_eq!(offered.count, 4);
        assert_eq!(contents.items().len(), 16);
        assert!(contents.items().iter().all(|s| s.count == 1));
        assert_eq!(contents.weight(), Fraction::ONE);
    }
    #[test]
    fn empty_registry_skips_guaranteed_miss_lookups_without_inventing_entries() {
        // The Bedrock view passes `Items::empty()` on every
        // live insert/remove/read, so every registry lookup
        // here is a guaranteed miss; `registry_entry` now
        // answers it without hashing the id or allocating
        // `Items::get`'s normalized-id string per stack. The
        // skip must not invent an entry: stamped divisors and
        // modelled contents still decide exactly as the
        // missing-entry walk left them, an unstamped leaf
        // still weighs by the missing-entry max stack of 1,
        // and the custom decode/store registry checks still
        // refuse entries no registry knows. A non-empty
        // registry resolves as before, bare-name fallback and
        // prototype custom defaults (the empty-map guard on
        // `custom_components`) included.
        let empty = Items::empty();
        assert!(empty.items.is_empty());
        let stamped = |count| {
            let mut stack = ItemStack::new("minecraft:stone", count);
            stack
                .data_mut()
                .set_other("minecraft:max_stack_size", Some(Tag::Int(16)));
            stack
        };
        assert_eq!(max_stack(&empty, &stamped(8)), 16);
        assert_eq!(max_stack(&empty, &ItemStack::new("minecraft:stone", 8)), 1);
        let mut bundle = ItemStack::new("minecraft:bundle", 1);
        bundle.data_mut().bundle_contents = vec![stamped(8)];
        let mut contents =
            CustomBundleContents::of(&empty, &bundle, BundleSpec::VANILLA).unwrap();
        assert_eq!(contents.weight(), Fraction::new(1, 2).unwrap());
        let mut offered = stamped(4);
        assert_eq!(
            contents
                .try_insert_with_limit(&empty, &mut offered, true, 64)
                .unwrap(),
            (4, Some(0))
        );
        assert_eq!(contents.weight(), Fraction::new(3, 4).unwrap());
        assert_eq!(contents.remove_one(&empty).unwrap().unwrap().count, 12);
        // A bees patch still outweighs everything with no
        // registry entry behind it, and a bare unstamped leaf
        // still fills the bundle on its own.
        let mut bees = ItemStack::new("minecraft:stone", 1);
        bees.data_mut()
            .set_other("minecraft:bees", Some(Tag::List(vec![Tag::Int(1)])));
        let contents =
            CustomBundleContents::from_items(&empty, vec![bees], BundleSpec::VANILLA).unwrap();
        assert_eq!(contents.weight(), Fraction::ONE);
        let contents =
            CustomBundleContents::from_items(&empty, Vec::new(), BundleSpec::VANILLA).unwrap();
        assert_eq!(
            contents
                .room_for(&empty, &ItemStack::new("stone", 1))
                .unwrap(),
            1
        );
        // Custom decode/store still refuse unregistered entries.
        let spec = BundleSpec::new(POUCH_COMPONENT, 1);
        let pouch = pouch_with_raw(Tag::List(vec![crate::item_nbt::item_to_nbt(
            &ItemStack::new("minecraft:stone", 1),
        )]));
        assert_eq!(
            CustomBundleContents::of(&empty, &pouch, spec).err(),
            Some(CustomBundleError::UnsupportedFormat)
        );
        let contents = CustomBundleContents::from_items(
            &empty,
            vec![ItemStack::new("minecraft:stone", 1)],
            spec,
        )
        .unwrap();
        let mut pouch = ItemStack::new("mymod:pouch", 1);
        assert_eq!(
            contents.store(&empty, &mut pouch),
            Err(CustomBundleError::UnsupportedFormat)
        );
        // Non-empty registry: bare-name fallback, the pouch
        // prototype default, and a prototype `bees` default
        // behind a non-empty `custom_components` map.
        let mut items = test_items();
        let contents =
            CustomBundleContents::from_items(&items, Vec::new(), BundleSpec::VANILLA).unwrap();
        assert_eq!(
            contents
                .room_for(&items, &ItemStack::new("stone", 1))
                .unwrap(),
            64
        );
        let pouch = ItemStack::new("mymod:pouch", 1);
        assert_eq!(
            CustomBundleContents::of(&items, &pouch, spec)
                .unwrap()
                .weight(),
            Fraction::ZERO
        );
        std::sync::Arc::make_mut(&mut items.items)
            .get_mut("minecraft:stone")
            .unwrap()
            .custom_components
            .insert(
                "minecraft:bees".into(),
                Tag::List(vec![Tag::Int(1)]),
            );
        let contents = CustomBundleContents::from_items(
            &items,
            vec![ItemStack::new("minecraft:stone", 1)],
            BundleSpec::VANILLA,
        )
        .unwrap();
        assert_eq!(contents.weight(), Fraction::ONE);
    }

    #[test]
    fn empty_bundle_weight_skips_the_frame_walk_without_changing_weights() {
        // Empty contents weigh zero without the frame-vec
        // allocation, and an empty nested bundle adds its
        // 1/16 base directly instead of pushing a frame that
        // immediately pops. Every weight must read exactly
        // as the frame walk left it: empty alone, sixteen
        // empty bundles filling the bundle whether they sit
        // in one stack or sixteen, mixed with a leaf stack,
        // a phantom-only carrier (still the frame path), a
        // crafted count at the `i32` edge (the same checked
        // `(ZERO + 1/16) * count` multiply), and removal of
        // the empty-bundle stack back to zero. An inherited
        // custom list keeps the frame path, so its
        // active-cycle rejection is unchanged.
        let items = test_items();
        assert_eq!(
            contents_weight_for(&items, &[], BundleSpec::VANILLA.component).unwrap(),
            Fraction::ZERO
        );
        assert!(valid_contents_weight(&items, &[]));
        let empty = CustomBundleContents::from_items(&items, Vec::new(), BundleSpec::VANILLA)
            .unwrap();
        assert_eq!(empty.weight(), Fraction::ZERO);
        assert_eq!(empty.bar(), None);
        assert_eq!(
            empty
                .room_for(&items, &ItemStack::new("minecraft:bundle", 1))
                .unwrap(),
            16
        );
        let one_stack = CustomBundleContents::from_items(
            &items,
            vec![ItemStack::new("minecraft:bundle", 16)],
            BundleSpec::VANILLA,
        )
        .unwrap();
        assert_eq!(one_stack.weight(), Fraction::ONE);
        assert!(one_stack.is_full());
        let sixteen = CustomBundleContents::from_items(
            &items,
            vec![ItemStack::new("minecraft:bundle", 1); 16],
            BundleSpec::VANILLA,
        )
        .unwrap();
        assert_eq!(sixteen.weight(), Fraction::ONE);
        let mixed = CustomBundleContents::from_items(
            &items,
            vec![
                ItemStack::new("minecraft:stone", 32),
                ItemStack::new("minecraft:bundle", 8),
            ],
            BundleSpec::VANILLA,
        )
        .unwrap();
        assert_eq!(mixed.weight(), Fraction::ONE);
        // Phantom-only nested contents are not the empty
        // slice, so they still walk a frame and weigh the
        // same 1/16 per piece.
        let mut carrier = ItemStack::new("minecraft:bundle", 8);
        carrier.data_mut().bundle_contents = vec![ItemStack::new("minecraft:air", 1)];
        assert_eq!(
            contents_weight_for(&items, &[carrier], BundleSpec::VANILLA.component).unwrap(),
            Fraction::new(1, 2).unwrap()
        );
        let huge = CustomBundleContents::from_items(
            &items,
            vec![ItemStack::new("minecraft:bundle", i32::MAX as u32)],
            BundleSpec::VANILLA,
        )
        .unwrap();
        assert_eq!(huge.weight(), Fraction::new(i32::MAX, 16).unwrap());
        let mut contents = CustomBundleContents::from_items(
            &items,
            vec![ItemStack::new("minecraft:bundle", 16)],
            BundleSpec::VANILLA,
        )
        .unwrap();
        assert_eq!(contents.remove_one(&items).unwrap().unwrap().count, 16);
        assert_eq!(contents.weight(), Fraction::ZERO);
        // Inherited custom contents keep the frame path: the
        // pouch prototype default still weighs its empty
        // list at 1/16 per pouch, and a self-containing
        // default is still an active cycle.
        let spec = BundleSpec::new(POUCH_COMPONENT, 1);
        let pouch = ItemStack::new("mymod:pouch", 1);
        let siblings = CustomBundleContents::from_items(
            &items,
            vec![pouch.clone(), pouch.clone()],
            spec,
        )
        .unwrap();
        assert_eq!(siblings.weight(), Fraction::new(1, 8).unwrap());
        let mut cyclic = test_items();
        std::sync::Arc::make_mut(&mut cyclic.items)
            .get_mut("mymod:pouch")
            .unwrap()
            .custom_components
            .insert(
                POUCH_COMPONENT.into(),
                Tag::List(vec![crate::item_nbt::item_to_nbt(&pouch)]),
            );
        assert_eq!(
            CustomBundleContents::of(&cyclic, &pouch, spec).err(),
            Some(CustomBundleError::UnsupportedFormat)
        );
    }

    #[test]
    fn registry_max_stack_applies_when_the_report_omits_the_component() {
        // The component report omits the default
        // `minecraft:max_stack_size`, so the loader defaults
        // `ItemInfo.max_stack` (64 for stone) while the
        // entry's `components` list names no such component.
        // `max_stack_with_info` read that absence as a
        // removal and returned 1: a plain registry stone
        // weighed a whole bundle per piece and never merged
        // on insert. The registry value is the prototype
        // value; only an explicit removal, or no registry
        // entry at all, reads as 1.
        let mut items = test_items();
        {
            let map = std::sync::Arc::make_mut(&mut items.items);
            for id in ["minecraft:stone", "minecraft:ender_pearl"] {
                map.get_mut(id).unwrap().components.clear();
            }
            let huge = ItemInfo {
                id: "mymod:huge_stack".into(),
                max_stack: u32::MAX,
                ..Default::default()
            };
            map.insert(huge.id.clone(), huge);
        }
        assert_eq!(max_stack(&items, &ItemStack::new("minecraft:stone", 1)), 64);
        assert_eq!(
            max_stack(&items, &ItemStack::new("minecraft:ender_pearl", 1)),
            16
        );
        // Saturation holds on this path too, and an item no
        // registry knows still reads as 1.
        assert_eq!(
            max_stack(&items, &ItemStack::new("mymod:huge_stack", 1)),
            i32::MAX as u32
        );
        assert_eq!(max_stack(&items, &ItemStack::new("mymod:unknown", 1)), 1);
        // Weight and room follow the registry divisor:
        // 32 stone is half a bundle, 32 more fit.
        let mut contents = CustomBundleContents::from_items(
            &items,
            vec![ItemStack::new("minecraft:stone", 32)],
            BundleSpec::VANILLA,
        )
        .unwrap();
        assert_eq!(contents.weight(), Fraction::new(1, 2).unwrap());
        assert_eq!(
            contents
                .room_for(&items, &ItemStack::new("minecraft:stone", 1))
                .unwrap(),
            32
        );
        // And the merge gate sees a stackable stack again.
        let mut offered = ItemStack::new("minecraft:stone", 16);
        assert_eq!(
            contents
                .try_insert_with_limit(&items, &mut offered, true, 64)
                .unwrap(),
            (16, Some(0))
        );
        assert_eq!(offered.count, 0);
        assert_eq!(contents.items().len(), 1);
        assert_eq!(contents.items()[0].count, 48);
        assert_eq!(contents.weight(), Fraction::new(3, 4).unwrap());
        // An explicit removal still reads as vanilla's
        // `getOrDefault` 1 and fills the bundle on its own,
        // even with no component listed to remove.
        let mut removed = ItemStack::new("minecraft:stone", 1);
        removed.data_mut().set_other(
            "!minecraft:max_stack_size",
            Some(Tag::Compound(Default::default())),
        );
        assert_eq!(max_stack(&items, &removed), 1);
        let empty =
            CustomBundleContents::from_items(&items, Vec::new(), BundleSpec::VANILLA).unwrap();
        assert_eq!(empty.room_for(&items, &removed).unwrap(), 1);
        // A patch value still wins over the registry, and
        // over its own removal entry beside it.
        let mut patched = ItemStack::new("minecraft:stone", 1);
        patched
            .data_mut()
            .set_other("minecraft:max_stack_size", Some(Tag::Int(16)));
        assert_eq!(max_stack(&items, &patched), 16);
        patched.data_mut().set_other(
            "!minecraft:max_stack_size",
            Some(Tag::Compound(Default::default())),
        );
        assert_eq!(max_stack(&items, &patched), 16);
    }

    #[test]
    fn bundle_flag_carries_the_prototype_contents_when_the_report_omits_them() {
        // The registry `bundle` flag is the prototype carrier,
        // but `contents_of` read only the entry's `components`
        // list: a bundle entry whose report omits
        // `minecraft:bundle_contents` (as it omits the default
        // `minecraft:max_stack_size`) read as `Missing` and
        // weighed by its leaf max stack of 1 -- a whole bundle
        // per empty bundle -- while `Contents::of` accepted
        // the same stack as a bundle.
        let mut items = test_items();
        std::sync::Arc::make_mut(&mut items.items)
            .get_mut("minecraft:bundle")
            .unwrap()
            .components
            .clear();
        let bundle = ItemStack::new("minecraft:bundle", 1);
        let contents =
            CustomBundleContents::of(&items, &bundle, BundleSpec::VANILLA).unwrap();
        assert!(contents.items().is_empty());
        assert_eq!(contents.weight(), Fraction::ZERO);
        assert!(Contents::of(&items, &bundle).is_some());
        // Sixteen empty bundles weigh 1/16 each and fill it,
        // on the weight walk and through the insert gate.
        let contents = CustomBundleContents::from_items(
            &items,
            vec![ItemStack::new("minecraft:bundle", 16)],
            BundleSpec::VANILLA,
        )
        .unwrap();
        assert_eq!(contents.weight(), Fraction::ONE);
        let mut contents =
            CustomBundleContents::from_items(&items, Vec::new(), BundleSpec::VANILLA)
                .unwrap();
        let mut offered = ItemStack::new("minecraft:bundle", 20);
        assert_eq!(
            contents
                .try_insert_with_limit(&items, &mut offered, true, 1)
                .unwrap(),
            (16, None)
        );
        assert_eq!(offered.count, 4);
        assert_eq!(contents.weight(), Fraction::ONE);
        // An explicit removal still suppresses the prototype
        // contents, and a modelled value beside it still wins.
        let mut removed = ItemStack::new("minecraft:bundle", 1);
        removed.data_mut().set_other(
            "!minecraft:bundle_contents",
            Some(Tag::Compound(Default::default())),
        );
        assert_eq!(
            CustomBundleContents::of(&items, &removed, BundleSpec::VANILLA).err(),
            Some(CustomBundleError::Missing)
        );
        removed.data_mut().bundle_contents = vec![ItemStack::new("minecraft:stone", 32)];
        let contents =
            CustomBundleContents::of(&items, &removed, BundleSpec::VANILLA).unwrap();
        assert_eq!(contents.items(), &[ItemStack::new("minecraft:stone", 32)]);
        assert_eq!(contents.weight(), Fraction::new(1, 2).unwrap());
    }
}
