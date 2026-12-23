//! `Player.getCooldowns()` (`ItemCooldowns`) component/group
//! resolution for Bedrock: the `use_cooldown` component a stack
//! carries and the group its entry is filed under. The cooldown
//! state itself has one owner, `horizon_world::item_cooldowns::
//! ItemCooldowns` (Horizon copy, Bedrock-harmonized: start/end ticks
//! by group in a Java `HashMap` keyed as vanilla keys it, by
//! `Identifier` — its `31 * namespace + path` hash, not the
//! `String.hashCode` of the canonical spelling, which bucketed
//! e.g. `minecraft:shield` at 2 where vanilla puts it at 5 — so
//! tick expiry and `remaining` iterate in vanilla's bucket
//! order); `Cooldowns` below is only the
//! plain observer-free wrapper over it, not a second state owner.
//! Bedrock status: live in `src/` — `component`/`group` resolve the
//! Bedrock prototype seconds in `items::use_cooldown_*`; the server
//! files and gates every item cooldown under the `group` category
//! (`start_item_cooldown` / the `use_item_air` gate; the packet
//! carries `bedrock_category(group)`), and the world owner's
//! state sits behind `horizon_adapter::BedrockCooldowns`,
//! ticked per player tick.
//! `from_json` is catalog surface (the horizon-items catalog load
//! fills `ItemInfo::use_cooldown` through it; no `items.json`
//! ships, so the Bedrock prototype seconds above are the live
//! defaults). `is_on_cooldown` is Horizon's own definition
//! (`getCooldownPercent(group, 0) > 0`) answered as a boolean
//! in both state shapes, so `percent` itself — like
//! `remove`/`remaining`/`is_empty` — has no production caller
//! (only dead adapter wrappers and tests), so they are
//! `#[cfg(test)]`-only and the adapter wrappers are deleted —
//! the compiler, not this comment, keeps them out of production.
//! Same audit (grep `src/` + `crates/`): `UseCooldown`'s
//! `PartialEq`/`Eq`/`Hash` and `from_tag` also had no production
//! caller (tests / this module's `component` only), so the trait
//! impls are `#[cfg(test)]`-only and `from_tag` is private.
//! Every remaining `pub` surface has a production caller:
//! `component`/`group`/`ticks` via `src/items.rs`
//! (`use_cooldown_ticks`/`use_cooldown_group`, server-gated),
//! `bedrock_category` via `src/server.rs`, `fields_from_tag` via
//! horizon-command's component codec (and this crate's
//! `ingredient_components` equality), `Cooldowns::{add,
//! is_on_cooldown,tick}` via `BedrockCooldowns` (player tick /
//! server gate), the pub fields via construction in `src/` and
//! reads in `ingredient_defaults`, and `Clone`/`Debug` (both
//! types) / `Cooldowns: Default` via the `ItemInfo` /
//! `BedrockCooldowns` derives.
//! Remaining blocker outside this file: `StackData::other`
//! (`item_data.rs`) sorts patch entries by key, so the
//! application order of several spellings of the one
//! `use_cooldown` patch is unrecoverable here; `component`
//! resolves that corrupt multi-spelling patch value-first,
//! then canonical-spelling-first (see its docs), instead of
//! pretending the sorted order is patch order.
use crate::items::ItemStack;
use horizon_core::{
    identifier::Identifier,
    java_hash_map::{java_string_hash, JavaKey},
    nbt::Tag,
};
use horizon_world::item_cooldowns::{self as world_cooldowns, CooldownInstance, ItemCooldowns};
use std::{borrow::Cow, cmp::Ordering, sync::Arc};

/// A stack's `minecraft:use_cooldown` component.
#[derive(Clone, Debug)]
pub struct UseCooldown {
    pub seconds: f32,
    /// `cooldown_group`: the group the entry is filed under, else the item.
    pub group: Option<Arc<str>>,
}
#[cfg(test)]
impl PartialEq for UseCooldown {
    /// Java record equality, via the one owner
    /// (`horizon_world::item_cooldowns::UseCooldown`): NaN equals
    /// NaN and `-0.0` differs from `0.0`, where the derived
    /// `f32` equality said the opposite on both. The group is a
    /// Java `Identifier`, canonical at construction, so bare,
    /// empty-namespace and namespaced spellings of one group
    /// compare equal here too (verbatim they split, the same
    /// split `checked`/`canonical_key` already refuse to file);
    /// a group that is not a valid identifier keeps its spelling.
    fn eq(&self, other: &Self) -> bool {
        self.world() == other.world()
    }
}
/// Test-only (no production caller, see module docs): the record
/// equality above is total (NaN equals NaN), so it is `Eq`, and
/// its hash must agree with it — a Java record's `hashCode`
/// beside its `equals`. A derived hash would have split values
/// `eq` calls one: NaN payloads, and the bare/empty-namespace/
/// namespaced spellings of one group. `-0.0` stays a different
/// value from `0.0`, as in `eq`. If a production caller ever
/// needs equality/hashing, un-gate these impls in that change.
#[cfg(test)]
impl Eq for UseCooldown {}
#[cfg(test)]
impl std::hash::Hash for UseCooldown {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        // Delegate to the world owner, exactly as `eq` above
        // does: its `Hash` is the one owner of the canonical
        // NaN bits `eq` compares (its docs say downstream
        // component types delegate instead of restating the
        // bit pattern), and `world` canonicalises the group
        // spelling the same crossing `eq` compares through.
        // The manual restatement this replaces (canonical
        // bits + a local `canonical_key` hash beside a
        // hand-rolled `Option` tag) agreed today, but any
        // drift in the owner's canonicalisation would have
        // split values `eq` calls one across hash buckets
        // while equality still merged them.
        std::hash::Hash::hash(&self.world(), state);
    }
}
impl UseCooldown {
    /// This component as the world owner's `UseCooldown`, so
    /// equality/group resolution have one implementation
    /// (this type only adds Bedrock component decoding). The
    /// group crosses into Horizon's `Identifier` key here, so it
    /// canonicalises at this boundary (`canonical_key`, the one
    /// canonicalisation owner) exactly as `Identifier`
    /// construction does: a directly built component carrying a
    /// bare `pearls` group resolves, compares and files as
    /// `minecraft:pearls`, not as a second group beside the
    /// spelling `checked` produces. A group that is not a valid
    /// identifier keeps its spelling.
    fn world(&self) -> world_cooldowns::UseCooldown<Arc<str>> {
        world_cooldowns::UseCooldown {
            seconds: self.seconds,
            group: self
                .group
                .as_ref()
                .map(|group| canonical_arc(Arc::clone(group))),
        }
    }
    /// `UseCooldown.ticks`: the seconds in ticks, truncated. A
    /// corrupt duration (NaN, infinite, zero or negative seconds,
    /// as a malformed patch/catalog entry can carry) is no
    /// cooldown, never the raw cast: `+inf` used to become an
    /// `i32::MAX`-tick cooldown and a negative one an
    /// already-expired entry. Identical for every finite
    /// positive duration, truncation included. The duration
    /// is the owner's alone, so the group is not crossed over
    /// with it: routing through `world()` canonicalised the
    /// group on every call — parsing its spelling, cloning
    /// its `Arc`, and allocating the `minecraft:` form of a
    /// bare/empty-namespace group — only to drop it unread,
    /// since no group spelling can change how long the
    /// cooldown runs.
    pub fn ticks(&self) -> i32 {
        world_cooldowns::UseCooldown::<Arc<str>> {
            seconds: self.seconds,
            group: None,
        }
        .ticks()
    }
    /// A `cooldown_group` value as vanilla's `Identifier` codec
    /// reads it, via the one owner (the same canonicalisation
    /// the command lane's `identifier_value` applies): a bare
    /// path or empty namespace defaults to `minecraft`, so
    /// `pearls`, `:pearls` and `minecraft:pearls` are one
    /// group, not three; `..:x`, a trailing `:` and
    /// non-identifier characters fail. Anything else failing
    /// must not silently read as "no group" here either — that
    /// filed the cooldown under the item id, a different group
    /// than the patch named. (The local validator this replaced
    /// kept the raw spelling, splitting bare/namespaced
    /// spellings of one group, rejected `:pearls`, and
    /// accepted the `..` namespace vanilla refuses.) The
    /// owner's borrowed `parse` (`checked_canonical_key`, over
    /// `borrowed_parse_parts` — `None` exactly when
    /// `Identifier::try_parse` refuses) decides validity and
    /// the canonical spelling, so no `Identifier` is built:
    /// routing through `try_parse` allocated its `Arc<Data>`
    /// and boxed canonical string (hash included), then a
    /// second canonical string for `to_string`, on every
    /// patch/catalog decode, only to drop both beside the one
    /// group `Arc` kept. Only that `Arc` allocates now, plus
    /// the `minecraft:` spelling of a defaulted group.
    fn group_id(raw: &str) -> Option<Arc<str>> {
        checked_canonical_key(raw).map(Arc::from)
    }
    /// The component as `items.json` holds it. A present
    /// `cooldown_group` that is not a valid identifier fails the
    /// component (a JSON `null` reads as absent, as generated
    /// catalogs emit it for an unset optional). A non-positive
    /// or non-finite `seconds` fails it too — the codec's
    /// positive-float range (the command lane's `use_cooldown`
    /// decode rejects the same values): a corrupt duration used
    /// to decode as a component with a live custom group and
    /// zero ticks, so the gate filed/checked that group for an
    /// item whose component never validly existed.
    /// The one construction gate every source passes: the codec's
    /// positive-float range on `seconds`, and a `cooldown_group`
    /// canonicalised through `group_id` (a present group that is
    /// not a valid identifier fails the component, never reads as
    /// "no group"). The catalog path builds through here, the
    /// saved-tag path through the same gate over the group's
    /// UTF-16 units (`from_tag`), and the prototype default
    /// through `checked_default`, so none can resurrect a
    /// component the others would refuse or file it under a
    /// non-canonical spelling of its group. The one spelling the
    /// default path additionally accepts is the already-canonical
    /// empty-path group `minecraft:`: it is what this gate itself
    /// produces from the empty group spelling (a catalog entry
    /// stored in `ItemInfo::use_cooldown`, then handed back as
    /// `component`'s default), and what `canonical_key`,
    /// `GroupKey` and `bedrock_category` already treat as that
    /// group — refusing it here dropped a valid component and
    /// filed its cooldown under the item instead. As a codec
    /// spelling it stays refused, as vanilla `parse` refuses a
    /// trailing `:`.
    fn checked(seconds: f32, group: Option<&str>) -> Option<Self> {
        if !seconds.is_finite() || seconds <= 0.0 {
            return None;
        }
        let group = match group {
            None => None,
            Some(raw) => Some(Self::group_id(raw)?),
        };
        Some(Self { seconds, group })
    }
    /// The prototype-default form of the gate above, over the
    /// already-built component the live use gate resolves on
    /// every use: the same duration range and group validity
    /// (`borrowed_parse_parts`, the `Identifier` owner's
    /// borrowed `parse` — `None` exactly when `group_id`'s
    /// `try_parse` refuses, the already-canonical empty-path
    /// `minecraft:` aside), canonicalised through
    /// `checked_canonical_key` instead of `group_id`. The
    /// canonical `minecraft:` spelling — the shape a decoded
    /// or prototype group already carries on this live path,
    /// empty path included — skips that parse through
    /// `vanilla_prefixed_path`: its namespace is already known
    /// valid and vanilla, so only the path's validity decides,
    /// exactly as the parse decided (an invalid path fails the
    /// component, as the parse refused it). Parsing it anyway
    /// re-validated the ten shared prefix bytes and re-split
    /// the spelling on every resolution. Routing
    /// the default through `group_id` rebuilt an `Identifier`,
    /// its canonical string and a fresh `Arc<str>` on every
    /// resolution, discarding the default's own group `Arc`
    /// even when it already held the canonical spelling; a
    /// bare or empty-namespace default group still
    /// canonicalises to the one key, and an invalid one still
    /// fails the component instead of reading as "no group".
    /// The one borrowed parse decides validity and the
    /// canonical spelling together: validating with
    /// `borrowed_parse_parts` first and then handing the
    /// spelling to `canonical_arc` parsed (re-validated) the
    /// same group a second time on every live resolution,
    /// only to learn what the first parse already knew.
    fn checked_default(default: &Self) -> Option<Self> {
        if !default.seconds.is_finite() || default.seconds <= 0.0 {
            return None;
        }
        let group = match &default.group {
            None => None,
            Some(group) => Some(match vanilla_prefixed_path(group) {
                // Already canonical (empty path included):
                // reuse the default's `Arc`.
                Some(Some(_)) => Arc::clone(group),
                // A `minecraft:` prefix over an invalid path is
                // what the parse refused: fail, never file it.
                Some(None) => return None,
                None => match checked_canonical_key(group)? {
                    // Already canonical: reuse the default's `Arc`.
                    Cow::Borrowed(_) => Arc::clone(group),
                    Cow::Owned(canonical) => Arc::from(canonical),
                },
            }),
        };
        Some(Self {
            seconds: default.seconds,
            group,
        })
    }
    pub(crate) fn from_json(v: &serde_json::Value) -> Option<Self> {
        let seconds = v.get("seconds")?.as_f64()? as f32;
        let group = match v.get("cooldown_group") {
            None | Some(serde_json::Value::Null) => None,
            Some(g) => Some(g.as_str()?),
        };
        Self::checked(seconds, group)
    }
    /// The component as a stack's saved `components` holds it.
    /// A present `cooldown_group` that is not a valid identifier
    /// string fails the component, like a malformed `seconds`
    /// (non-positive or non-finite included, as in `from_json`);
    /// a `Tag::End` group is the absent optional (see
    /// `fields_from_tag`), not a present invalid one. The group
    /// is validated and canonicalised over its UTF-16 units
    /// (`Identifier::validated_utf16_parts`, the owner's borrowed
    /// `parse` over a Java string — `None` exactly when
    /// `group_id`'s `try_parse` refuses the decoded spelling,
    /// a lone surrogate included), not decoded lossily first:
    /// the lossy `String` was built on every patched-stack
    /// resolution only to be re-validated and dropped beside
    /// the canonical spelling and the group `Arc` (three
    /// allocations for a valid non-empty group, and the lossy
    /// string alone for an invalid group or a corrupt
    /// `seconds` the gate then refused). The duration gate likewise runs
    /// before the group is touched, as in `checked`. Only the
    /// capacity-exact canonical string and its `Arc` allocate
    /// now, and a refused component allocates neither.
    fn from_tag(t: &Tag) -> Option<Self> {
        let (seconds, group) = Self::fields_from_tag(t)?;
        if !seconds.is_finite() || seconds <= 0.0 {
            return None;
        }
        let group = match group {
            None => None,
            Some(Tag::String(s)) => {
                let (namespace, path) = Identifier::validated_utf16_parts(&s.0)?;
                let mut canonical = String::with_capacity(
                    namespace.map_or(Identifier::DEFAULT_NAMESPACE.len(), |ns| ns.len())
                        + 1
                        + path.len(),
                );
                // Validated identifier units are ASCII, so each
                // unit is its own byte/char.
                match namespace {
                    Some(namespace) => canonical
                        .extend(namespace.iter().map(|&unit| char::from(unit as u8))),
                    None => canonical.push_str(Identifier::DEFAULT_NAMESPACE),
                }
                canonical.push(':');
                canonical.extend(path.iter().map(|&unit| char::from(unit as u8)));
                Some(Arc::from(canonical))
            }
            Some(_) => return None,
        };
        Some(Self { seconds, group })
    }
    /// Borrow the persistent record fields, using `NbtOps`' boxed-number float conversion.
    /// Codec validation belongs to the caller; this also serves existing saved-stack readers.
    /// `cooldown_group` is `optionalFieldOf`, so a `Tag::End`
    /// value (JSON `null` converted to NBT, as `from_json` reads
    /// the same null absent and the sibling optional-field
    /// decoders read it) borrows as no group, not as a present
    /// non-string group: verbatim it failed the whole component
    /// in `from_tag`, the command codec and ingredient equality
    /// for a stack whose only fault was an unset optional
    /// spelled null. `seconds` is required, so its `Tag::End`
    /// still borrows nothing and the component fails.
    /// A NaN `seconds` returns as the canonical NaN: the record's
    /// equality is Java `Float.equals` (`floatToIntBits`; the
    /// world owner's canonical bits, as in `PartialEq` above), under
    /// which every NaN payload is the one value, and the
    /// ingredient-equality caller compares the returned seconds
    /// by bits — verbatim, two stacks whose corrupt NaN seconds
    /// carried different payloads compared unequal though the
    /// component values are equal. Signed zero is untouched:
    /// the record distinguishes `-0.0` from `0.0`. Callers that
    /// validate (`from_tag`, the command codec) still refuse the
    /// non-finite value either way.
    pub fn fields_from_tag(t: &Tag) -> Option<(f32, Option<&Tag>)> {
        // Field lookup is the NBT owner's (`Tag::get`, Java-map
        // key semantics); no local compound scan beside it. A
        // non-compound tag has no fields, as before.
        let seconds =
            horizon_world::datafix::dynamic::as_number(t.get("seconds")?)?.float_value();
        let seconds = if seconds.is_nan() {
            f32::from_bits(0x7fc0_0000)
        } else {
            seconds
        };
        Some((
            seconds,
            t.get("cooldown_group")
                .filter(|group| !matches!(group, Tag::End)),
        ))
    }
}

/// The map key for a group spelling, with `Identifier::try_parse`
/// semantics but without building an `Identifier` on the live gate
/// path. The split and both validators are the `Identifier`
/// owner's (`borrowed_parse_parts`, the borrowed `parse`): a valid
/// bare path (including the empty path) or a valid
/// empty-namespace spelling gains `minecraft:`; a spelling already
/// in canonical `namespace:path` form borrows, as does one that is
/// not a valid identifier at all (a trailing `:` included), which
/// keeps its spelling verbatim. The local split/validity copy this
/// replaces could drift from the owner's `parse` — the codec path
/// (`group_id`) files under the owner's canonicalisation, so any
/// drift would split the live gate's key from the filed group.
/// A spelling whose colon sits past the first byte is never parsed
/// here, as in `filed_entry`: only a bare (no colon) or
/// empty-namespace (leading colon) spelling can gain `minecraft:`
/// from canonicalisation, so any other colon shape is already its
/// filed form — a canonical identifier, the empty-path group, or
/// an invalid spelling kept verbatim — and borrows as written.
/// Parsing it anyway re-validated every character of the canonical
/// group/item spelling `group`'s fallback and `world` hand in on
/// every resolution, only to learn the spelling was already
/// canonical (or verbatim either way); only the two shapes that
/// can actually default pay the owner's parse.
fn canonical_key(group: &str) -> Cow<'_, str> {
    if group.find(':').is_some_and(|colon| colon > 0) {
        return Cow::Borrowed(group);
    }
    checked_canonical_key(group).unwrap_or(Cow::Borrowed(group))
}

/// `canonical_key` for a spelling that must be a valid
/// identifier: `None` exactly when the owner's `try_parse`
/// refuses it, where `canonical_key` keeps such a spelling
/// verbatim for the state key. The codec decode (`group_id`)
/// files through this, so validity and the canonical spelling
/// come from the one borrowed parse instead of building an
/// `Identifier` to read its canonical string back out.
fn checked_canonical_key(group: &str) -> Option<Cow<'_, str>> {
    checked_canonical_parts(group).map(|(canonical, _, _)| canonical)
}

/// `checked_canonical_key` with the parse's namespace/path
/// beside the canonical spelling, for a caller that also
/// hashes those parts (`GroupKey::new`): the one borrowed
/// parse decides validity, the canonical spelling and the
/// parts together, instead of the spelling being parsed a
/// second time to recover parts the first parse already knew.
fn checked_canonical_parts<'a>(group: &'a str) -> Option<(Cow<'a, str>, &'a str, &'a str)> {
    match horizon_core::identifier::Identifier::borrowed_parse_parts(group) {
        // Already canonical (`namespace:path` exactly as written):
        // the live gate's spelling, borrowed with no allocation.
        // Length equality alone proves it, as in `filed_key`: a
        // bare path is its own path beside the default namespace
        // and an empty-namespace spelling is one byte longer
        // than its path, so neither can measure
        // `namespace + 1 + path` — only the spelling already
        // carrying its namespace and colon can. Re-checking
        // `starts_with(namespace)` and the colon byte after
        // that re-scanned the namespace the parse had just
        // split off, on every `add`, gate probe and decode.
        Some((namespace, path)) if group.len() == namespace.len() + 1 + path.len() => {
            Some((Cow::Borrowed(group), namespace, path))
        }
        Some((namespace, path)) => {
            // Capacity-exact assembly, not `format!`: this is
            // the one owner of the owned canonical spelling
            // (every bare/empty-namespace group `add`, gate
            // probe and decode files through here), and the
            // formatting machinery allocated repeatedly while
            // growing the string — three allocations for
            // `minecraft:ender_pearl` in a counting-allocator
            // harness, against this shape's one (the caller's
            // `Arc` conversion is one more either way), and
            // the assembled `Arc` took roughly a quarter of
            // the measured time.
            let mut canonical = String::with_capacity(namespace.len() + 1 + path.len());
            canonical.push_str(namespace);
            canonical.push(':');
            canonical.push_str(path);
            Some((Cow::Owned(canonical), namespace, path))
        }
        None => None,
    }
}

/// `canonical_key` for an owned group: the already-canonical (or
/// invalid, kept-verbatim) spelling reuses its `Arc`; only a
/// spelling that gains `minecraft:` allocates. The one owner of
/// this conversion — `world` and `group`'s fallback file
/// through it (`GroupKey::new` reads the same parse with its
/// hash parts, below).
fn canonical_arc(group: Arc<str>) -> Arc<str> {
    match canonical_key(&group) {
        Cow::Borrowed(_) => group,
        Cow::Owned(canonical) => Arc::from(canonical),
    }
}

/// The component a stack carries: its own patch first (`ItemStack.get`), then
/// the item's default from `items.json` (`ItemInfo::use_cooldown`). A
/// `!minecraft:use_cooldown` removal patch leaves the lookup empty, so the
/// prototype default does not come back. A present but malformed patch is
/// the stack's own value too: it resolves to no component rather than
/// resurrecting the prototype default the patch replaced. The default
/// itself passes the same `checked` gate as a patch: callers build it
/// as a plain struct (the Bedrock prototype seconds in `src/`, a
/// loaded catalog's `ItemInfo`), so a corrupt duration or a
/// non-canonical/invalid group in it must not bypass the codec rules
/// the patch path enforces — verbatim, a bare `pearls` default group
/// filed under a different key than the `minecraft:pearls` patch
/// spelling, and a negative-seconds default still lent its custom
/// group to `group` for a component that never validly existed.
/// The already-canonical empty-path group `minecraft:` is the
/// one default spelling that gate accepts as written (see
/// `checked`): it is the form a decoded empty group is stored
/// in, not a codec spelling.
/// The patch key itself is a component-type `Identifier`, read by
/// vanilla's patch codec the same way `group_id` reads a group: a
/// bare `use_cooldown` or empty-namespace `:use_cooldown` key (and
/// the `!use_cooldown` / `!:use_cooldown` removals) name the one
/// component, so they resolve/remove here too — verbatim, such a
/// patch was invisible and the prototype default it replaced (or
/// removed) came back. Several spellings for the one component
/// in one patch are a corrupt representation — vanilla's
/// `PatchedDataComponentMap` holds one entry per component
/// type — and their application order is unrecoverable here:
/// `StackData::other` (`item_data.rs`, the storage owner)
/// sorts entries by key on every write/decode, so the last
/// entry in storage is the lexicographically largest spelling,
/// not the latest patch (reading it as latest let a
/// bare-spelling value beat the canonical one, purely by sort
/// order). So a multi-spelling patch resolves
/// deterministically, as the kinetic-weapon reader resolves
/// its both-entries patch and the storage owner's decode
/// resolves an exact-spelling pair: a value beside a removal
/// marker is the entry that landed, whichever spelling carries
/// each half (the marker is the stale half; reading it as the
/// winner hid a replacement set after a removal under another
/// spelling), and among value spellings the canonical
/// `minecraft:use_cooldown` — the spelling every production
/// writer emits — wins, then the bare, then the
/// empty-namespace spelling. A removal with no value beside
/// it still removes. A single-spelling patch (the only shape
/// production writes) is unaffected.
pub fn component(stack: &ItemStack, default: Option<&UseCooldown>) -> Option<UseCooldown> {
    // One pass over the patch entries, not one scan per spelling
    // plus a removal scan (up to four walks of `other` on every
    // live use-gate resolution, the common no-patch stack
    // included). The canonical value spelling outranks every
    // other entry and a value outranks a removal marker, so it
    // returns on sight — the first canonical entry, as the
    // per-spelling scan found; the bare and empty-namespace
    // values keep their first occurrence each and resolve in
    // that priority after the pass, and a removal marker counts
    // only when no value spelling landed beside it. Exactly the
    // multi-spelling resolution documented above, in one walk.
    // The walk dispatches on key length first: the six spellings
    // measure 12/13/14/22/23 bytes (13 twice), so an unrelated
    // patch entry — the common entry on a patched stack — is
    // refused by the one length match instead of up to six
    // spelling comparisons, and a same-length decoy still faces
    // the full spelling compare in its arm's guard.
    let mut bare = None;
    let mut empty_namespace = None;
    let mut removed = false;
    if let Some(data) = stack.data() {
        for (key, patch) in &data.other {
            let key = key.as_str();
            match key.len() {
                22 if key == "minecraft:use_cooldown" => {
                    return UseCooldown::from_tag(patch);
                }
                12 if key == "use_cooldown" => bare = bare.or(Some(patch)),
                13 if key == ":use_cooldown" => {
                    empty_namespace = empty_namespace.or(Some(patch));
                }
                23 if key == "!minecraft:use_cooldown" => removed = true,
                13 if key == "!use_cooldown" => removed = true,
                14 if key == "!:use_cooldown" => removed = true,
                _ => {}
            }
        }
    }
    match bare.or(empty_namespace) {
        Some(patch) => UseCooldown::from_tag(patch),
        None if removed => None,
        None => default.and_then(UseCooldown::checked_default),
    }
}

/// `ItemCooldowns.getCooldownGroup`: the component's group, else the item id.
/// The fallback is the item's registry key, so it canonicalises through the
/// same `Identifier` owner as a component group: a stack spelled bare
/// (`ender_pearl`) or with an empty namespace (`:ender_pearl`) files under
/// `minecraft:ender_pearl`, the one group the namespaced spelling uses —
/// verbatim, the spellings split into separate cooldowns. A stack item that
/// is not a valid identifier at all keeps its spelling (no registry key
/// exists for it to canonicalise to).
pub fn group(stack: &ItemStack, default: Option<&UseCooldown>) -> Arc<str> {
    // Group-or-item resolution itself is the world owner's
    // (`item_cooldowns::group`); only the Bedrock
    // canonicalisation is local. A component group is already
    // canonical by construction — `component` builds it only
    // through `from_tag`'s UTF-16 gate or `checked_default`,
    // both of which canonicalise — so it returns as-is: routing it
    // through `world()` and then `canonical_arc` re-parsed
    // (re-validated) that same canonical spelling twice more
    // on every resolution. It also returns before the world
    // owner is asked at all: the owner always evaluates its
    // fallback closure (vanilla fetches the item identifier
    // even when the component names a group), so asking it
    // cloned the stack item's `Arc` — an atomic increment and
    // decrement — on every grouped resolution, only to drop
    // that fallback unread beside the group that won.
    // (`world()` keeps its canonicalisation for the directly
    // built components equality/hashing compare, whose group
    // may still be bare.) Only the item fallback, which no
    // gate has canonicalised, goes through the owner and
    // canonicalises here, exactly as before.
    let resolved = component(stack, default).map(|c| world_cooldowns::UseCooldown {
        seconds: c.seconds,
        group: c.group,
    });
    if resolved.as_ref().is_some_and(|c| c.group.is_some()) {
        return resolved.unwrap().group.unwrap();
    }
    canonical_arc(world_cooldowns::group(resolved.as_ref(), || {
        Arc::clone(&stack.item)
    }))
}

/// The Bedrock `PlayerStartItemCooldown` category for a Horizon
/// cooldown group. Bedrock categories are the bare cooldown tag
/// (`ender_pearl`, `shield`, `goat_horn`), not the namespaced
/// Horizon group id the server files and gates under: sending
/// `minecraft:ender_pearl` names a category no Bedrock item
/// carries, so the client overlay never greys the slot even
/// though the authoritative gate blocks reuse. Only the vanilla
/// namespace is stripped — spelled out, or empty (`:shield` is
/// `minecraft:shield`, the same group `group`/`canonical_key`
/// file under, and its category is the bare `shield` tag, not
/// the `:shield` no Bedrock item carries either); a foreign
/// group's category is its group id verbatim, as a Bedrock
/// custom item would name it. The strip only applies when the
/// group is a valid vanilla identifier spelling: a group that is
/// not a valid identifier at all keeps its spelling verbatim, as
/// the state key does (`canonical_key`) — stripping anyway sent
/// `minecraft:mine craft` / `:mine craft` / `:` to the client as
/// `mine craft` / `mine craft` / ``, categories no item carries
/// and not the group the server filed under either. The split and
/// validity are the `Identifier` owner's (`borrowed_parse_parts`,
/// as in `canonical_key`), not a local strip/charset copy that
/// could drift from the key the state filed under. The canonical
/// `minecraft:` spelling — the shape `group` hands the packet
/// path — skips that parse: its namespace is already known valid
/// and vanilla, so only the path's validity (the owner's
/// `is_valid_path`) decides between the bare tag and the verbatim
/// spelling, exactly as the parse decided (a second `:` or any
/// other non-path byte in the suffix is what the parse refused).
/// Parsing it anyway re-validated the ten shared prefix bytes on
/// every packet category. The empty path is a valid path, so the
/// empty-path group (`minecraft:`, the canonical form of the
/// empty bare path, the one spelling the owner's `parse` refuses
/// but `canonical_key` files) returns its empty bare tag through
/// the same arm, with no special case beside it.
pub fn bedrock_category(group: &str) -> &str {
    match vanilla_prefixed_path(group) {
        Some(Some(path)) => path,
        Some(None) => group,
        None => match Identifier::borrowed_parse_parts(group) {
            Some((namespace, path)) if namespace == Identifier::DEFAULT_NAMESPACE => path,
            _ => group,
        },
    }
}

/// The path of a spelling already carrying the canonical
/// `minecraft:` prefix, without the `Identifier` owner's
/// parse: the outer `None` is a spelling with no such prefix
/// (the caller still parses it — a bare, empty-namespace or
/// foreign spelling, or an invalid one), the inner `None` a
/// prefixed spelling whose path is not a valid identifier
/// path, which the parse likewise refuses (a second `:` or
/// any other non-path byte in the suffix is what it refused),
/// so the caller decides verbatim-versus-refused exactly as
/// it did on the parse's `None`. The empty path is a valid
/// path, so the empty-path group (`minecraft:`) reads
/// `Some(Some(""))`: the callers here (`checked_default`,
/// `GroupKey`, `bedrock_category`) all treat that canonical
/// form as the group, where the codec decode (`group_id`)
/// must refuse the spelling and so does not file through
/// this. The one owner of the prefix fast path the live
/// resolution, filing, probe and packet paths share, so
/// they cannot drift on which prefixed spellings are the
/// canonical group.
fn vanilla_prefixed_path(group: &str) -> Option<Option<&str>> {
    let path = group.strip_prefix("minecraft:")?;
    Some(Identifier::is_valid_path(path).then_some(path))
}

/// The state map's key: the canonical group spelling the Bedrock
/// surface files and gates under, plus the Java hash vanilla's
/// `ItemCooldowns` map buckets it by. When the spelling is an
/// identifier that is the `Identifier` hash (`31 * namespace +
/// path`, vanilla's `hashCode`), so expiry/`remaining` bucket
/// order is vanilla's; keying by the bare `Arc<str>` hashed the
/// canonical spelling as a Java `String` instead and expired
/// same-tick groups in a different order than vanilla's map. A
/// spelling that is not a valid identifier at all (kept verbatim,
/// as `group`'s fallback keeps it) has no vanilla key; it hashes
/// and compares as its string, beside the identifier keys. Only
/// the hash and the identifier flag are stored beside the
/// spelling: storing the `Identifier` itself allocated its
/// `Arc<Data>` and a second boxed copy of the very canonical
/// string the `Arc<str>` already holds, on every `add` and on
/// every large-state gate probe, and kept both copies per filed
/// entry. The hash/flag derive from the canonical spelling, so
/// `Eq` compares the spelling alone (as `Identifier`'s own `Eq`
/// compares its canonical string alone).
#[derive(Clone, Debug)]
struct GroupKey {
    group: Arc<str>,
    hash: i32,
    identifier: bool,
}
impl PartialEq for GroupKey {
    fn eq(&self, other: &Self) -> bool {
        self.group == other.group
    }
}
impl Eq for GroupKey {}
impl GroupKey {
    fn new(group: Arc<str>) -> Self {
        // Canonicalise here, in the constructor, so the stored
        // spelling is the canonical one this type documents no
        // matter who builds the key: verbatim, `new("shield")`
        // and `new("minecraft:shield")` carried the same
        // identifier hash and comparable order yet compared
        // unequal by the derived `Eq` on the spelling, so the
        // map could file the one group twice — only
        // `Cooldowns::add` canonicalising first kept that
        // unreachable. An already-canonical (or invalid,
        // kept-verbatim) spelling reuses its `Arc`. One
        // borrowed parse decides all three stored fields:
        // routing through `canonical_arc` first parsed the
        // spelling to canonicalise it, then
        // `borrowed_parse_parts` parsed the canonical spelling
        // again for the hash/flag — two full validations of
        // the same group on every `add` and every large-state
        // gate probe, for parts the first parse already knew.
        // `minecraft:` is the canonical empty-path group (the
        // empty bare path canonicalised); the owner's parse
        // refuses the trailing-colon spelling itself, so name
        // its parts for the hash. The canonical `minecraft:`
        // spelling — the shape `add` is handed by `group` on
        // the live path, empty path included — skips the parse
        // through `vanilla_prefixed_path`, as in
        // `checked_default`: only the path's validity decides,
        // and an invalid path is the verbatim spelling the
        // parse's refusal filed. The parts are the
        // `Identifier` owner's split/validation; only
        // vanilla's hash formula over them is applied here,
        // pinned against the owner's `java_hash` in the tests.
        match vanilla_prefixed_path(&group) {
            Some(Some(path)) => {
                // The hash first: the path borrows the spelling
                // the `Arc` move below takes over.
                let hash = Self::identifier_hash(Identifier::DEFAULT_NAMESPACE, path);
                Self::identifier(group, hash)
            }
            Some(None) => Self::verbatim(group),
            None => match checked_canonical_parts(&group) {
                Some((canonical, namespace, path)) => {
                    let hash = Self::identifier_hash(namespace, path);
                    let group = match canonical {
                        Cow::Borrowed(_) => group,
                        Cow::Owned(canonical) => Arc::from(canonical),
                    };
                    Self::identifier(group, hash)
                }
                None => Self::verbatim(group),
            },
        }
    }
    /// The probe key for a borrowed spelling, for a lookup
    /// that files nothing (`Cooldowns::is_on_cooldown` past
    /// its small-state bound): the same key `new` builds from an
    /// owned spelling, canonicalisation, hash and identifier
    /// flag included, but the one `Arc` allocated is the
    /// canonical spelling's own. Routing the probe through
    /// `new(Arc::from(group))` allocated an `Arc` of the
    /// spelling as handed in first, which a bare or
    /// empty-namespace spelling then dropped beside the
    /// canonical string and the key's `Arc` — a throwaway
    /// allocation and copy on every large-state gate check
    /// spelled that way (the held-name shield gate spells it
    /// bare). The shared `identifier`/`verbatim` constructors
    /// keep the two shapes from drifting: one parse decides
    /// the spelling, and the hash/flag come from the same
    /// code `add` files through.
    fn probe(group: &str) -> Self {
        // The canonical `minecraft:` spelling the production
        // gate spells skips the parse through
        // `vanilla_prefixed_path`, exactly as the key `add`
        // files through `new` does, so the probe cannot drift
        // from the filed key on a prefixed spelling.
        match vanilla_prefixed_path(group) {
            Some(Some(path)) => Self::identifier(
                Arc::from(group),
                Self::identifier_hash(Identifier::DEFAULT_NAMESPACE, path),
            ),
            Some(None) => Self::verbatim(Arc::from(group)),
            None => match checked_canonical_parts(group) {
                Some((canonical, namespace, path)) => {
                    let hash = Self::identifier_hash(namespace, path);
                    let group = match canonical {
                        Cow::Borrowed(canonical) => Arc::from(canonical),
                        Cow::Owned(canonical) => Arc::from(canonical),
                    };
                    Self::identifier(group, hash)
                }
                None => Self::verbatim(Arc::from(group)),
            },
        }
    }
    /// Vanilla's `Identifier` hash (`31 * namespace + path`)
    /// over the parse's parts, computed before the spelling's
    /// `Arc` moves into the key those parts borrow from.
    fn identifier_hash(namespace: &str, path: &str) -> i32 {
        java_string_hash(namespace)
            .wrapping_mul(31)
            .wrapping_add(java_string_hash(path))
    }
    /// An identifier key over its canonical spelling and the
    /// hash of its parts.
    fn identifier(group: Arc<str>, hash: i32) -> Self {
        Self {
            group,
            hash,
            identifier: true,
        }
    }
    /// A verbatim (non-identifier) key: the Java string hash of
    /// the spelling it keeps.
    fn verbatim(group: Arc<str>) -> Self {
        Self {
            hash: java_string_hash(&group),
            group,
            identifier: false,
        }
    }
    /// The namespace/path of an identifier key, split from the
    /// canonical spelling it already stores (neither part may
    /// contain the `:` the canonical form carries exactly once,
    /// the empty-path `minecraft:` included).
    fn identifier_parts(&self) -> (&str, &str) {
        debug_assert!(self.identifier);
        self.group.split_once(':').unwrap_or((&self.group, ""))
    }
}
impl JavaKey for GroupKey {
    fn java_hash(&self) -> i32 {
        self.hash
    }
    fn comparable_compare(&self, other: &Self) -> Option<Ordering> {
        // Same Java class only (the `JavaKey` contract): two
        // identifiers by vanilla `Identifier.compareTo` (path
        // first), two verbatim spellings by `String.compareTo`
        // (UTF-16 order, the `Arc<str>` owner's — Rust `str`
        // order put a supplementary character after U+E000,
        // where its high surrogate sorts before it). A mixed
        // pair is `Identifier` vs `String`, which Java never
        // compares: the spelling order this used to return for
        // it was intransitive beside the path-first identifier
        // order (`z:a` < `a:z` by path, yet an invalid `M:m`
        // spelled between them the other way round), so an
        // equal-hash tree bin could descend past a filed key
        // and file it twice. `None` makes the map search both
        // subtrees, as Java does for incomparable keys.
        match (self.identifier, other.identifier) {
            // Path first, then namespace, read off the canonical
            // spellings. Identifier parts are validated ASCII,
            // so `str` order is Java `String.compareTo` order
            // (byte = UTF-16 unit) for them.
            (true, true) => {
                let (namespace, path) = self.identifier_parts();
                let (other_namespace, other_path) = other.identifier_parts();
                Some(
                    path.cmp(other_path)
                        .then_with(|| namespace.cmp(other_namespace)),
                )
            }
            (false, false) => {
                <Arc<str> as JavaKey>::comparable_compare(&self.group, &other.group)
            }
            _ => None,
        }
    }
    fn tie_break(&self, other: &Self) -> Ordering {
        // Never Equal (the `JavaKey` contract). A mixed pair
        // orders by Java class name, as `HashMap.tieBreakOrder`
        // does (`java.lang.String` before the identifier class),
        // so every verbatim spelling sits on one side of every
        // identifier key; within a class the comparable order
        // decides, and equal keys break to Less, as equal
        // identity hashes do.
        match (self.identifier, other.identifier) {
            (true, false) => Ordering::Greater,
            (false, true) => Ordering::Less,
            _ => self
                .comparable_compare(other)
                .unwrap_or(Ordering::Equal)
                .then(Ordering::Less),
        }
    }
}

/// Plain `ItemCooldowns` surface over the one state owner,
/// `horizon_world::item_cooldowns::ItemCooldowns<GroupKey>`:
/// every operation delegates, so expiry, percent and wrap
/// handling live only there. Horizon keys the map by
/// `Identifier`, whose construction canonicalises a bare path or
/// empty namespace to `minecraft`; the Bedrock string surface does
/// the same at this boundary (via `canonical_key`, the one
/// canonicalisation owner), so filing under `shield` and gating on
/// `minecraft:shield` — the axe-disable start and the held-name
/// use gate spell it both ways — hit the one entry instead of
/// splitting into two. A key that is not a valid identifier at all
/// keeps its spelling, as `group`'s fallback does.
#[derive(Clone, Debug, Default)]
pub struct Cooldowns {
    inner: ItemCooldowns<GroupKey>,
    /// The most groups ever filed at once. The owner's bucket
    /// table grows to hold them and expiry/removal never
    /// shrinks it (the same table `tick`'s empty shortcut
    /// avoids scanning), and the spelling scan walks that
    /// table bucket by bucket — so after a large churn the
    /// scan's cost is the table's, not the handful of groups
    /// still filed. The live count alone called that state
    /// small again and paid a full table walk on every gate
    /// check (a miss, or a hit in a late bucket) forever.
    peak_len: usize,
}
impl Cooldowns {
    /// Filed groups at or below this count are matched by the
    /// spelling scan (`filed_entry`); past it, gate lookups
    /// probe by hash instead (see `is_on_cooldown`).
    const SCAN_LIMIT: usize = 32;
    /// Past this peak the retained bucket table holds at
    /// least 512 buckets (the table doubles past its
    /// three-quarter threshold: 193 filed groups grow the
    /// 256-bucket table), so walking it per gate check costs
    /// more than the probe key's one allocation even when
    /// nearly everything filed has since expired.
    const PEAK_SCAN_LIMIT: usize = 192;
    /// Whether lookups probe by hash instead of scanning:
    /// many groups filed now, or a retained table grown by
    /// many groups filed once (see `peak_len`). Both shapes
    /// resolve the same entry; this only picks the cheaper.
    /// An emptied state never probes, however large its peak:
    /// the scan it would avoid walks nothing there
    /// (`filed_entry` answers an empty state before parsing
    /// or scanning, as `tick` answers it before delegating),
    /// so probing only built the probe key — parse, hash and
    /// its `Arc`, plus the canonical string of a bare or
    /// empty-namespace spelling — to hash-lookup an empty
    /// table on every gate check after a large churn expired
    /// away. `peak_len` itself is kept, so refiling even one
    /// group probes again instead of walking the retained
    /// table.
    fn probe_by_hash(&self) -> bool {
        !self.inner.is_empty()
            && (self.inner.len() > Self::SCAN_LIMIT || self.peak_len > Self::PEAK_SCAN_LIMIT)
    }
    #[cfg(test)]
    fn at_tick_count(tick_count: i32) -> Self {
        Self {
            inner: ItemCooldowns::with_tick_count(tick_count),
            peak_len: 0,
        }
    }
    /// `getCooldownPercent`: what is left of the entry, from 1 to 0.
    /// Test-only: no production caller (see module docs) — the
    /// gate answers Horizon's boolean directly in both state
    /// shapes (`is_on_cooldown`), and this stays as the oracle
    /// the regression tests pin that boolean against.
    /// On a small state the lookup matches the filed key by
    /// spelling without building the canonical spelling (see
    /// `filed_key`), so the lookup builds neither an
    /// `Identifier`, a fresh `Arc<str>` nor a canonical `String`
    /// — whichever spelling it was handed. That scan is linear
    /// in the filed groups, though, and it is followed by the
    /// world owner's own hash lookup through the key it found:
    /// a player carrying many custom groups (one per custom
    /// item/datapack group, all filed through `add_group`)
    /// would pay a full scan of every group per lookup. Past a
    /// small-state bound the probe key
    /// is built instead (`GroupKey::probe` canonicalises it
    /// exactly as `add` filed it, invalid and empty-path
    /// spellings included, without first allocating an `Arc`
    /// of the spelling as handed in — a bare or
    /// empty-namespace spelling then allocated that throwaway
    /// `Arc`, the canonical string and the filed key's `Arc`,
    /// three allocations for one lookup) and the owner's
    /// percent answers in one hash lookup; the bound only
    /// chooses the cheaper shape, both resolve the same entry.
    /// The percent itself is the world owner's either way.
    #[cfg(test)]
    fn percent(&self, group: &str, partial_tick: f32) -> f32 {
        if self.probe_by_hash() {
            return self.inner.percent(&GroupKey::probe(group), partial_tick);
        }
        match self.filed_key(group) {
            Some(key) => self.inner.percent(key, partial_tick),
            None => 0.0,
        }
    }
    /// The filed entry for a group spelling, canonicalised the
    /// same way `add` filed it — the small-state lookup
    /// `is_on_cooldown` shares with the test-only `percent`
    /// and `remove` (a large state probes by hash instead, see
    /// `is_on_cooldown`). The entry rides along so `is_on_cooldown`
    /// answers from the scan alone instead of hash-looking-up
    /// the key the scan just found. The
    /// canonical spelling is matched, never built: routing the lookup through
    /// `canonical_key` allocated its `minecraft:` spelling on
    /// every gate check handed a bare or empty-namespace group
    /// (the held-name gate spells a shield, and every
    /// non-cooldown item beside it, bare), only to compare it
    /// against the filed keys and drop it. A defaulted spelling
    /// (bare or empty-namespace, the only ones whose canonical
    /// form differs from the spelling as written — length
    /// equality with `namespace:path` proves the rest already
    /// canonical, as in `canonical_key`) matches the filed key
    /// whose `minecraft:` prefix strips to its path; a
    /// canonical or invalid spelling matches verbatim, the
    /// empty-path group included (`""` finds `minecraft:`,
    /// `":"` finds only itself). An empty state — the common
    /// gate check — answers before the spelling is even parsed
    /// or the map's buckets scanned. A spelling whose colon
    /// sits past the first byte is likewise never parsed here:
    /// only a bare (no colon) or empty-namespace (leading
    /// colon) spelling can gain `minecraft:` from
    /// canonicalisation, so any other colon shape is already
    /// its filed form — a canonical identifier, the
    /// empty-path group, or an invalid spelling kept verbatim
    /// — and matches verbatim as written. Parsing it anyway
    /// re-validated every character of the canonical group
    /// the production gate spells (the group `group`
    /// resolved) on every gate check, only to learn the
    /// spelling was already canonical; only the two shapes
    /// that can actually default pay the owner's parse, and
    /// its length guard still decides defaulting there. The
    /// defaulted match likewise compares lengths first, then
    /// the path suffix, and only then the prefix: a filed key
    /// can only be this group when it is exactly `minecraft:`
    /// plus the path, so a key of any other length is refused
    /// by one integer compare, and a same-length key by its
    /// discriminating path bytes. Stripping the prefix first
    /// compared the ten bytes every `minecraft:` key shares
    /// on each same-length candidate, only to then fail on
    /// the path — the scan the bare held-name gate spelling
    /// pays over every filed group. Length plus suffix plus
    /// the remaining prefix is the same exact spelling (the
    /// empty path included: the key is then the prefix
    /// alone), so no foreign same-length key ending in the
    /// path matches either.
    fn filed_entry(&self, group: &str) -> Option<(&GroupKey, &CooldownInstance)> {
        if self.inner.is_empty() {
            return None;
        }
        let defaulted_path = match group.find(':') {
            Some(0) | None => match Identifier::borrowed_parse_parts(group) {
                Some((namespace, path))
                    if group.len() != namespace.len() + 1 + path.len() =>
                {
                    Some(path)
                }
                _ => None,
            },
            Some(_) => None,
        };
        self.inner.entries().find(|(key, _)| match defaulted_path {
            Some(path) => {
                key.group.len() == path.len() + "minecraft:".len()
                    && key.group.strip_suffix(path) == Some("minecraft:")
            }
            None => &*key.group == group,
        })
    }
    /// The filed key alone, for the test-only lookups that hand
    /// it back to the owner (`percent`, `remove`).
    #[cfg(test)]
    fn filed_key(&self, group: &str) -> Option<&GroupKey> {
        self.filed_entry(group).map(|(key, _)| key)
    }
    /// `isOnCooldown`: whether the group still has time to run.
    /// Horizon's own definition — `getCooldownPercent(group, 0)
    /// > 0` — answered as a boolean in both state shapes, so
    /// neither pays for the percent itself. Past the scan bound
    /// — filed now, or retained as bucket table from a peak
    /// long expired (`peak_len`) — the probe key goes to the
    /// world owner's own boolean
    /// (`ItemCooldowns::is_on_cooldown`, the integer half of its
    /// percent): routing it through `percent` first divided out
    /// and clamped a fraction on every large-state gate check
    /// only to compare it against zero. On a small state the
    /// gate check (the server use gate and the shield raise
    /// check reach it through here, spelling the canonical
    /// group) likewise used to pay for that percent in full:
    /// the spelling scan found the filed key, then the owner's
    /// percent hash-looked-up that same key and divided. The
    /// scan already holds the entry, so the boolean reads off
    /// it directly: at partial tick 0 the owner's percent is
    /// positive exactly when the entry's duration and its
    /// wrapping ticks left are both positive (the same pair
    /// the owner's `remaining` reports), tick wrap included.
    /// The regression tests pin both shapes against the
    /// test-only `percent(group, 0.0) > 0.0` oracle across
    /// spellings, the countdown, the wrap and both sides of
    /// the scan bound, so they cannot drift apart silently.
    pub fn is_on_cooldown(&self, group: &str) -> bool {
        if self.probe_by_hash() {
            return self.inner.is_on_cooldown(&GroupKey::probe(group));
        }
        match self.filed_entry(group) {
            Some((_, instance)) => {
                instance.end.wrapping_sub(instance.start) > 0
                    && instance.end.wrapping_sub(self.inner.tick_count) > 0
            }
            None => false,
        }
    }
    /// `addCooldown`. A non-positive duration is no cooldown.
    pub fn add(&mut self, group: Arc<str>, ticks: i32) {
        // The guard runs before the key is built: the world
        // owner refuses a non-positive duration too, but only
        // after `GroupKey::new` has canonicalised the spelling
        // (allocating the `minecraft:` form of a bare group)
        // for an entry that is then dropped.
        if ticks <= 0 {
            return;
        }
        // `GroupKey::new` canonicalises the spelling itself.
        self.inner.add_plain(GroupKey::new(group), ticks);
        self.peak_len = self.peak_len.max(self.inner.len());
    }
    /// `ItemCooldowns.tick`: the counter, then every entry that has
    /// run out, handed back (`onCooldownEnded`) in Java bucket order.
    /// An empty state answers without delegating: this runs every
    /// player tick, and once a first cooldown has allocated the
    /// owner's bucket table (which expiry never shrinks), the
    /// delegated tick scanned every bucket of that table on every
    /// tick forever, only to expire nothing. Skipping it changes
    /// no timing a caller can read — percent, remaining and
    /// expiry are all wrapping differences from the counter, so
    /// a counter left standing while nothing is filed is the
    /// same state shifted whole: the next `add` files relative
    /// to wherever it stands and runs its full duration, tick
    /// wrap included.
    pub fn tick(&mut self) -> Vec<Arc<str>> {
        if self.inner.is_empty() {
            return Vec::new();
        }
        self.inner
            .tick_plain()
            .into_iter()
            .map(|key| key.group)
            .collect()
    }
    /// `removeCooldown`: whether an entry was actually removed.
    /// Test-only: no production caller (see module docs).
    #[cfg(test)]
    fn remove(&mut self, group: &str) -> bool {
        if self.probe_by_hash() {
            return self.inner.remove_plain(GroupKey::probe(group));
        }
        let key = self.filed_key(group).cloned();
        match key {
            Some(key) => self.inner.remove_plain(key),
            None => false,
        }
    }
    #[cfg(test)]
    fn is_empty(&self) -> bool {
        self.inner.is_empty()
    }
    /// Each group still cooling down and its ticks left, in Java
    /// `HashMap` bucket order (vanilla's map iteration order).
    /// Test-only: no production caller (see module docs).
    #[cfg(test)]
    fn remaining(&self) -> impl Iterator<Item = (&Arc<str>, i32)> {
        self.inner
            .remaining()
            .map(|(key, ticks)| (&key.group, ticks))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn stack(item: &str) -> ItemStack {
        ItemStack::new(item, 1)
    }

    #[test]
    fn the_percent_falls_from_one_to_zero_over_the_entry() {
        let mut c = Cooldowns::default();
        c.add(Arc::from("minecraft:ender_pearl"), 20);
        assert!(c.is_on_cooldown("minecraft:ender_pearl"));
        assert_eq!(c.percent("minecraft:ender_pearl", 0.0), 1.0);
        for _ in 0..10 {
            assert!(c.tick().is_empty());
        }
        assert_eq!(c.percent("minecraft:ender_pearl", 0.0), 0.5);
        // The partial tick moves it within the tick.
        assert_eq!(c.percent("minecraft:ender_pearl", 0.5), 0.475);
        for _ in 0..9 {
            c.tick();
        }
        assert!(c.is_on_cooldown("minecraft:ender_pearl"));
        // ItemCooldowns.tick drops the entry at its end tick, and says so.
        assert_eq!(c.tick(), [Arc::<str>::from("minecraft:ender_pearl")]);
        assert!(!c.is_on_cooldown("minecraft:ender_pearl"));
        assert!(c.is_empty());
        assert_eq!(c.percent("minecraft:ender_pearl", 0.0), 0.0);
    }

    #[test]
    fn an_entry_spanning_the_tick_wrap_still_counts_down_and_ends() {
        let mut c = Cooldowns::at_tick_count(i32::MAX - 5);
        c.add(Arc::from("minecraft:ender_pearl"), 20);
        assert!(c.is_on_cooldown("minecraft:ender_pearl"));
        assert_eq!(c.percent("minecraft:ender_pearl", 0.0), 1.0);
        assert_eq!(c.remaining().next().map(|(_, ticks)| ticks), Some(20));
        for _ in 0..10 {
            assert!(c.tick().is_empty());
        }
        // The counter has wrapped; half the entry is left.
        assert_eq!(c.percent("minecraft:ender_pearl", 0.0), 0.5);
        for _ in 0..9 {
            assert!(c.tick().is_empty());
        }
        assert_eq!(c.tick(), [Arc::<str>::from("minecraft:ender_pearl")]);
        assert!(c.is_empty());
    }

    #[test]
    fn empty_ticks_never_shift_the_next_cooldowns_timing() {
        // `tick` runs every player tick; on an empty state it
        // used to delegate into the owner's bucket scan (the
        // table a first cooldown allocated is never shrunk by
        // expiry) only to expire nothing. It now answers empty
        // directly, leaving the counter standing — every
        // readout is a wrapping difference from that counter,
        // so pin that an empty stretch before the first entry,
        // after an expiry (the allocated-table shape), and
        // across the tick wrap shifts no later timing: each
        // entry still runs its full duration and ends on its
        // exact tick.
        let run = |c: &mut Cooldowns| {
            for _ in 0..50 {
                assert!(c.tick().is_empty());
            }
            assert!(c.is_empty());
            assert_eq!(c.percent("minecraft:ender_pearl", 0.0), 0.0);
            c.add(Arc::from("minecraft:ender_pearl"), 20);
            assert_eq!(c.percent("minecraft:ender_pearl", 0.0), 1.0);
            assert_eq!(c.remaining().next().map(|(_, ticks)| ticks), Some(20));
            for _ in 0..10 {
                assert!(c.tick().is_empty());
            }
            assert_eq!(c.percent("minecraft:ender_pearl", 0.0), 0.5);
            for _ in 0..9 {
                assert!(c.tick().is_empty());
            }
            assert!(c.is_on_cooldown("minecraft:ender_pearl"));
            assert_eq!(c.tick(), [Arc::<str>::from("minecraft:ender_pearl")]);
            assert!(c.is_empty());
        };
        let mut c = Cooldowns::default();
        run(&mut c);
        // Again on the same state, whose bucket table the first
        // entry allocated and its expiry left behind.
        run(&mut c);
        // And with the counter left standing just before the
        // wrap through the empty stretch.
        run(&mut Cooldowns::at_tick_count(i32::MAX - 5));
    }

    #[test]
    fn the_group_comes_from_the_stack_then_the_item() {
        let pearl = stack("minecraft:ender_pearl");
        let default = UseCooldown::from_json(&json!({"seconds": 1.0})).expect("the component");
        assert_eq!(&*group(&pearl, Some(&default)), "minecraft:ender_pearl");
        // A stack's own component overrides the item's, group included.
        let mut grouped = stack("minecraft:ender_pearl");
        grouped.data_mut().set_other(
            "minecraft:use_cooldown",
            Some(Tag::compound([
                ("seconds", Tag::Float(2.0f32.to_bits())),
                ("cooldown_group", Tag::String("minecraft:pearls".into())),
            ])),
        );
        let c = component(&grouped, Some(&default)).expect("the stack's component");
        assert_eq!(c.ticks(), 40);
        assert_eq!(&*group(&grouped, Some(&default)), "minecraft:pearls");
        // An item without the component has no cooldown.
        assert!(component(&stack("minecraft:dirt"), None).is_none());
    }

    #[test]
    fn a_component_group_wins_without_the_item_fallback_beside_it() {
        // `group` returns a component group before asking the
        // world owner, whose fallback closure it always
        // evaluates: asking anyway cloned the stack item's
        // `Arc` on every grouped resolution only to drop it.
        // Pin the branch against every fallback shape it must
        // not merge with — a bare/empty-namespace item id
        // (whose canonical fallback differs from the group), a
        // non-identifier item spelling kept verbatim, and the
        // empty-path group — and that the fallback still
        // resolves (and canonicalises) exactly as before when
        // no component group lands: no group, no component, a
        // removal patch and a malformed patch.
        let grouped = UseCooldown {
            seconds: 1.0,
            group: Some(Arc::from("pearls")),
        };
        let ungrouped = UseCooldown {
            seconds: 1.0,
            group: None,
        };
        for item in ["ender_pearl", ":ender_pearl", "minecraft:ender_pearl"] {
            assert_eq!(
                &*group(&stack(item), Some(&grouped)),
                "minecraft:pearls",
                "{item}"
            );
            assert_eq!(
                &*group(&stack(item), Some(&ungrouped)),
                "minecraft:ender_pearl",
                "{item}"
            );
            assert_eq!(&*group(&stack(item), None), "minecraft:ender_pearl", "{item}");
        }
        assert_eq!(&*group(&stack("Mine Craft"), Some(&grouped)), "minecraft:pearls");
        assert_eq!(&*group(&stack("Mine Craft"), Some(&ungrouped)), "Mine Craft");
        let empty_path = UseCooldown {
            seconds: 1.0,
            group: Some(Arc::from("")),
        };
        assert_eq!(&*group(&stack("ender_pearl"), Some(&empty_path)), "minecraft:");
        // A patch group wins over the bare item id; a removal
        // or malformed patch leaves the item fallback.
        let mut patched = stack("ender_pearl");
        patched.data_mut().set_other(
            "minecraft:use_cooldown",
            Some(Tag::compound([
                ("seconds", Tag::Float(2.0f32.to_bits())),
                ("cooldown_group", Tag::String("custom:pearls".into())),
            ])),
        );
        assert_eq!(&*group(&patched, Some(&ungrouped)), "custom:pearls");
        let mut removed = stack("ender_pearl");
        removed.data_mut().set_other(
            "!minecraft:use_cooldown",
            Some(Tag::compound([] as [(&str, Tag); 0])),
        );
        assert_eq!(&*group(&removed, Some(&grouped)), "minecraft:ender_pearl");
        let mut malformed = stack("ender_pearl");
        malformed.data_mut().set_other(
            "minecraft:use_cooldown",
            Some(Tag::compound([(
                "cooldown_group",
                Tag::String("minecraft:pearls".into()),
            )])),
        );
        assert_eq!(&*group(&malformed, Some(&grouped)), "minecraft:ender_pearl");
    }

    #[test]
    fn canonical_length_equality_alone_decides_the_borrowed_spelling() {
        // `checked_canonical_parts` decides the borrowed
        // (already-canonical) spelling by length equality
        // alone, without re-scanning the namespace or the
        // colon byte: pin the shapes whose lengths could
        // coincide with a canonical spelling — a bare path as
        // long as the default namespace, that path behind an
        // empty namespace, a foreign namespace of the default
        // namespace's length, and the default namespace as a
        // path — so a defaulted spelling can never borrow
        // verbatim (filing beside its canonical group) and a
        // canonical one can never allocate its own copy.
        for (spelling, canonical, borrowed) in [
            ("minecraft", "minecraft:minecraft", false),
            (":minecraft", "minecraft:minecraft", false),
            ("minecraft:minecraft", "minecraft:minecraft", true),
            ("customxxx:shield", "customxxx:shield", true),
            ("customxxx", "minecraft:customxxx", false),
            (":customxxx", "minecraft:customxxx", false),
            ("a:b", "a:b", true),
            ("b", "minecraft:b", false),
            (":b", "minecraft:b", false),
        ] {
            let key = canonical_key(spelling);
            assert_eq!(&*key, canonical, "{spelling}");
            assert_eq!(matches!(key, Cow::Borrowed(_)), borrowed, "{spelling}");
            // The key `add` files agrees, spelling and hash.
            let filed = GroupKey::new(Arc::from(spelling));
            assert_eq!(&*filed.group, canonical, "{spelling}");
            assert_eq!(
                filed.java_hash(),
                GroupKey::new(Arc::from(canonical)).java_hash(),
                "{spelling}"
            );
        }
    }

    #[test]
    fn a_malformed_patch_does_not_resurrect_the_prototype_default() {
        let default = UseCooldown::from_json(&json!({"seconds": 1.0})).expect("the component");
        // No patch: the prototype default applies.
        assert_eq!(
            component(&stack("minecraft:ender_pearl"), Some(&default)),
            Some(default.clone())
        );
        // A patch without `seconds` replaced the default; it must not
        // fall back to it (the removal patch's sibling case).
        let mut malformed = stack("minecraft:ender_pearl");
        malformed.data_mut().set_other(
            "minecraft:use_cooldown",
            Some(Tag::compound([(
                "cooldown_group",
                Tag::String("minecraft:pearls".into()),
            )])),
        );
        assert_eq!(component(&malformed, Some(&default)), None);
        // A non-compound patch likewise.
        let mut scalar = stack("minecraft:ender_pearl");
        scalar
            .data_mut()
            .set_other("minecraft:use_cooldown", Some(Tag::Float(1.0f32.to_bits())));
        assert_eq!(component(&scalar, Some(&default)), None);
    }

    #[test]
    fn a_patch_key_spelling_names_the_one_component() {
        // The patch key is a component-type Identifier: bare and
        // empty-namespace spellings are the one component the
        // canonical key names (verbatim they were invisible, so
        // the prototype default the patch replaced came back,
        // and a bare removal removed nothing).
        let default = UseCooldown::from_json(&json!({"seconds": 1.0})).expect("the component");
        for key in ["minecraft:use_cooldown", "use_cooldown", ":use_cooldown"] {
            let mut patched = stack("minecraft:ender_pearl");
            patched.data_mut().set_other(
                key,
                Some(Tag::compound([
                    ("seconds", Tag::Float(2.0f32.to_bits())),
                    ("cooldown_group", Tag::String("minecraft:pearls".into())),
                ])),
            );
            let c = component(&patched, Some(&default)).expect("the stack's component");
            assert_eq!(c.ticks(), 40, "{key}");
            assert_eq!(&*group(&patched, Some(&default)), "minecraft:pearls", "{key}");
        }
        for key in ["!minecraft:use_cooldown", "!use_cooldown", "!:use_cooldown"] {
            let mut removed = stack("minecraft:ender_pearl");
            removed
                .data_mut()
                .set_other(key, Some(Tag::compound([] as [(&str, Tag); 0])));
            assert_eq!(component(&removed, Some(&default)), None, "{key}");
        }
        // Several spellings in one corrupt patch: storage is
        // key-sorted, so patch order is gone; the canonical
        // spelling is authoritative whichever was set last.
        let mut both = stack("minecraft:ender_pearl");
        both.data_mut().set_other(
            "use_cooldown",
            Some(Tag::compound([("seconds", Tag::Float(9.0f32.to_bits()))])),
        );
        both.data_mut().set_other(
            "minecraft:use_cooldown",
            Some(Tag::compound([("seconds", Tag::Float(2.0f32.to_bits()))])),
        );
        assert_eq!(component(&both, Some(&default)).unwrap().ticks(), 40);
        // Set in the opposite order, the same canonical value
        // wins (sort order must not decide).
        let mut both = stack("minecraft:ender_pearl");
        both.data_mut().set_other(
            "minecraft:use_cooldown",
            Some(Tag::compound([("seconds", Tag::Float(2.0f32.to_bits()))])),
        );
        both.data_mut().set_other(
            "use_cooldown",
            Some(Tag::compound([("seconds", Tag::Float(9.0f32.to_bits()))])),
        );
        assert_eq!(component(&both, Some(&default)).unwrap().ticks(), 40);
    }

    #[test]
    fn same_length_decoy_patch_keys_never_name_the_component() {
        // `component` dispatches on key length before comparing
        // spellings (12/13/14/22/23 bytes, 13 twice): a decoy of
        // a spelling's exact length must still fail the full
        // compare — neither landing as a value nor counting as
        // a removal — and the real spellings beside the decoys
        // keep their priority (canonical value, then bare, then
        // empty-namespace, a lone removal still removing).
        let default = UseCooldown::from_json(&json!({"seconds": 1.0})).expect("the component");
        let value = |seconds: f32| {
            Tag::compound([("seconds", Tag::Float(seconds.to_bits()))])
        };
        // One decoy per spelling length, each a value-shaped
        // patch: alone, they leave the prototype default.
        let mut decoys = stack("minecraft:ender_pearl");
        for key in [
            "use_cooldowX",
            ":use_cooldowX",
            "!use_cooldowX",
            "!:use_cooldowX",
            "minecraft:use_cooldowX",
            "!minecraft:use_cooldowX",
        ] {
            decoys.data_mut().set_other(key, Some(value(9.0)));
        }
        assert_eq!(component(&decoys, Some(&default)), Some(default.clone()));
        // The real spellings land beside their decoys: bare
        // beats empty-namespace and the removal marker, and
        // the canonical value beats both.
        let mut bare = stack("minecraft:ender_pearl");
        bare.data_mut().set_other("use_cooldowX", Some(value(9.0)));
        bare.data_mut().set_other(":use_cooldown", Some(value(9.0)));
        bare.data_mut()
            .set_other("!use_cooldown", Some(Tag::compound([] as [(&str, Tag); 0])));
        bare.data_mut().set_other("use_cooldown", Some(value(3.0)));
        assert_eq!(component(&bare, Some(&default)).unwrap().ticks(), 60);
        let mut canonical = stack("minecraft:ender_pearl");
        canonical
            .data_mut()
            .set_other("minecraft:use_cooldowX", Some(value(9.0)));
        canonical.data_mut().set_other("use_cooldown", Some(value(3.0)));
        canonical
            .data_mut()
            .set_other("minecraft:use_cooldown", Some(value(2.0)));
        assert_eq!(component(&canonical, Some(&default)).unwrap().ticks(), 40);
        // A lone real removal beside its decoy still removes.
        let mut removed = stack("minecraft:ender_pearl");
        removed
            .data_mut()
            .set_other("!:use_cooldowX", Some(value(9.0)));
        removed
            .data_mut()
            .set_other("!:use_cooldown", Some(Tag::compound([] as [(&str, Tag); 0])));
        assert_eq!(component(&removed, Some(&default)), None);
    }

    #[test]
    fn patch_resolution_keeps_spelling_priority_among_unrelated_entries() {
        // Resolution walks the patch entries once (it used to
        // rescan `other` per value spelling plus once for a
        // removal marker): a naive first-match walk would let
        // whichever spelling storage sorted first win, so pin
        // the priority with every value spelling buried among
        // unrelated entries — canonical value, then bare, then
        // empty-namespace, a value beside a removal marker
        // (a mismatched spelling, the both-entries shape
        // storage keeps), and a lone removal still removing.
        let default = UseCooldown::from_json(&json!({"seconds": 1.0})).expect("the component");
        let value = |seconds: f32| {
            Tag::compound([
                ("seconds", Tag::Float(seconds.to_bits())),
                ("cooldown_group", Tag::String("minecraft:pearls".into())),
            ])
        };
        let unrelated = |stack: &mut ItemStack| {
            for key in ["custom:alpha", "custom:beta", "minecraft:zzz_unknown"] {
                stack.data_mut().set_other(key, Some(Tag::Int(1)));
            }
        };
        let mut all = stack("minecraft:ender_pearl");
        unrelated(&mut all);
        all.data_mut().set_other(":use_cooldown", Some(value(9.0)));
        all.data_mut().set_other("use_cooldown", Some(value(3.0)));
        all.data_mut()
            .set_other("minecraft:use_cooldown", Some(value(2.0)));
        assert_eq!(component(&all, Some(&default)).unwrap().ticks(), 40);
        assert_eq!(&*group(&all, Some(&default)), "minecraft:pearls");
        // No canonical spelling: bare beats empty-namespace and
        // the removal marker beside them.
        let mut bare = stack("minecraft:ender_pearl");
        unrelated(&mut bare);
        bare.data_mut().set_other(":use_cooldown", Some(value(9.0)));
        bare.data_mut()
            .set_other("!minecraft:use_cooldown", Some(Tag::compound([] as [(&str, Tag); 0])));
        bare.data_mut().set_other("use_cooldown", Some(value(3.0)));
        assert_eq!(component(&bare, Some(&default)).unwrap().ticks(), 60);
        // Empty-namespace alone beside a removal still lands.
        let mut empty = stack("minecraft:ender_pearl");
        unrelated(&mut empty);
        empty
            .data_mut()
            .set_other("!use_cooldown", Some(Tag::compound([] as [(&str, Tag); 0])));
        empty.data_mut().set_other(":use_cooldown", Some(value(9.0)));
        assert_eq!(component(&empty, Some(&default)).unwrap().ticks(), 180);
        // A lone removal among unrelated entries removes, and
        // unrelated entries alone leave the prototype default.
        let mut removed = stack("minecraft:ender_pearl");
        unrelated(&mut removed);
        removed
            .data_mut()
            .set_other("!use_cooldown", Some(Tag::compound([] as [(&str, Tag); 0])));
        assert_eq!(component(&removed, Some(&default)), None);
        let mut plain = stack("minecraft:ender_pearl");
        unrelated(&mut plain);
        assert_eq!(component(&plain, Some(&default)), Some(default.clone()));
    }

    #[test]
    fn a_value_beside_a_removal_spelling_is_the_entry_that_landed() {
        // `StackData::other` sorts patch entries by key, so a
        // patch carrying several spellings of the one component
        // has lost its application order. Deterministic instead,
        // as the kinetic-weapon reader and the storage owner's
        // decode resolve a both-entries patch: a value beside a
        // removal marker is the entry that landed, whichever
        // spelling carries each half, then
        // canonical-spelling-first among values. (Removal-first
        // here hid a replacement set after a removal under
        // another spelling, the opposite of that rule.)
        let default = UseCooldown::from_json(&json!({"seconds": 1.0})).expect("the component");
        let value = |seconds: f32| {
            Tag::compound([
                ("seconds", Tag::Float(seconds.to_bits())),
                ("cooldown_group", Tag::String("minecraft:pearls".into())),
            ])
        };
        let mut restored = stack("minecraft:ender_pearl");
        restored.data_mut().set_other(
            "!minecraft:use_cooldown",
            Some(Tag::compound([] as [(&str, Tag); 0])),
        );
        restored
            .data_mut()
            .set_other("use_cooldown", Some(value(2.0)));
        assert_eq!(
            component(&restored, Some(&default)).unwrap().ticks(),
            40
        );
        assert_eq!(&*group(&restored, Some(&default)), "minecraft:pearls");
        // The reverse set order lands the same value (order is
        // unrecoverable in storage), and the canonical value
        // spelling beats a bare/empty-namespace one set after
        // it (and before it).
        let mut removed = stack("minecraft:ender_pearl");
        removed
            .data_mut()
            .set_other("minecraft:use_cooldown", Some(value(2.0)));
        removed.data_mut().set_other(
            "!use_cooldown",
            Some(Tag::compound([] as [(&str, Tag); 0])),
        );
        assert_eq!(
            component(&removed, Some(&default)).unwrap().ticks(),
            40
        );
        assert_eq!(&*group(&removed, Some(&default)), "minecraft:pearls");
        // A removal with no value beside it still removes, and
        // a malformed value beside a removal is the landed
        // entry: no component, and no prototype resurrection.
        let mut only_removed = stack("minecraft:ender_pearl");
        only_removed.data_mut().set_other(
            "!use_cooldown",
            Some(Tag::compound([] as [(&str, Tag); 0])),
        );
        assert_eq!(component(&only_removed, Some(&default)), None);
        let mut malformed = stack("minecraft:ender_pearl");
        malformed.data_mut().set_other(
            "!minecraft:use_cooldown",
            Some(Tag::compound([] as [(&str, Tag); 0])),
        );
        malformed
            .data_mut()
            .set_other("use_cooldown", Some(Tag::Float(1.0f32.to_bits())));
        assert_eq!(component(&malformed, Some(&default)), None);
        let mut superseded = stack("minecraft:ender_pearl");
        superseded
            .data_mut()
            .set_other("minecraft:use_cooldown", Some(value(9.0)));
        superseded
            .data_mut()
            .set_other(":use_cooldown", Some(value(2.0)));
        assert_eq!(
            component(&superseded, Some(&default)).unwrap().ticks(),
            180
        );
        // No canonical spelling: bare beats empty-namespace,
        // either set order.
        for order in [0, 1] {
            let mut both = stack("minecraft:ender_pearl");
            let entries = [("use_cooldown", 2.0f32), (":use_cooldown", 9.0f32)];
            for (key, seconds) in if order == 0 {
                entries
            } else {
                [entries[1], entries[0]]
            } {
                both.data_mut().set_other(key, Some(value(seconds)));
            }
            assert_eq!(
                component(&both, Some(&default)).unwrap().ticks(),
                40,
                "order {order}"
            );
        }
    }

    #[test]
    fn an_invalid_cooldown_group_fails_the_component() {
        // A present group that is not a valid identifier used to
        // read as "no group", filing the cooldown under the item
        // id (or, for "", one group every such item shared).
        let from = |group: Tag| {
            UseCooldown::from_tag(&Tag::compound([
                ("seconds", Tag::Float(1.0f32.to_bits())),
                ("cooldown_group", group),
            ]))
        };
        assert_eq!(from(Tag::Int(3)), None);
        // `cooldown_group` is `optionalFieldOf`: a `Tag::End`
        // group (JSON `null` converted to NBT, the spelling
        // `from_json` already reads absent) is no group,
        // not a present invalid one failing the component --
        // and `fields_from_tag` borrows it absent too, so the
        // command codec and ingredient equality agree.
        let nulled = from(Tag::End).expect("the component");
        assert_eq!(nulled.seconds, 1.0);
        assert_eq!(nulled.group, None);
        assert_eq!(
            UseCooldown::fields_from_tag(&Tag::compound([
                ("seconds", Tag::Float(1.0f32.to_bits())),
                ("cooldown_group", Tag::End),
            ])),
            Some((1.0, None))
        );
        // A required `seconds` spelled the same null is still
        // malformed: the optional covers the group only.
        assert_eq!(
            UseCooldown::from_tag(&Tag::compound([
                ("seconds", Tag::End),
                ("cooldown_group", Tag::String("minecraft:pearls".into())),
            ])),
            None
        );
        assert_eq!(from(Tag::String("Minecraft:Pearls".into())), None);
        assert_eq!(from(Tag::String("minecraft:".into())), None);
        assert_eq!(from(Tag::String("..:pearls".into())), None);
        assert_eq!(from(Tag::String("mine craft:pearls".into())), None);
        // Valid groups canonicalise through the Identifier
        // owner: bare, empty-namespace and namespaced spellings
        // of one group file under the one key (they used to
        // split, or fail, under the local validator).
        for spelling in ["minecraft:pearls", "pearls", ":pearls"] {
            assert_eq!(
                from(Tag::String(spelling.into()))
                    .unwrap()
                    .group
                    .as_deref(),
                Some("minecraft:pearls"),
                "{spelling}"
            );
        }
        // An empty path is a valid vanilla identifier
        // (`minecraft:`), as the command lane reads it too.
        assert_eq!(
            from(Tag::String("".into())).unwrap().group.as_deref(),
            Some("minecraft:")
        );
        // The catalog form agrees; a null group is just absent.
        assert_eq!(
            UseCooldown::from_json(&json!({"seconds": 1.0, "cooldown_group": 3})),
            None
        );
        assert_eq!(
            UseCooldown::from_json(&json!({"seconds": 1.0, "cooldown_group": "..:pearls"})),
            None
        );
        assert_eq!(
            UseCooldown::from_json(&json!({"seconds": 1.0, "cooldown_group": "pearls"}))
                .unwrap()
                .group
                .as_deref(),
            Some("minecraft:pearls")
        );
        assert_eq!(
            UseCooldown::from_json(&json!({"seconds": 1.0, "cooldown_group": null}))
                .unwrap()
                .group,
            None
        );
        // And a stack patch with a bad group does not resurrect
        // the prototype default, like a malformed `seconds`.
        let default = UseCooldown::from_json(&json!({"seconds": 1.0})).expect("the component");
        let mut bad = stack("minecraft:ender_pearl");
        bad.data_mut().set_other(
            "minecraft:use_cooldown",
            Some(Tag::compound([
                ("seconds", Tag::Float(2.0f32.to_bits())),
                ("cooldown_group", Tag::String("..:pearls".into())),
            ])),
        );
        assert_eq!(component(&bad, Some(&default)), None);
        // The same patch with the group spelled null lands as
        // its own component (its seconds, the item fallback
        // group), not as a malformed patch dropping to no
        // component and not as the prototype default.
        let mut nulled = stack("minecraft:ender_pearl");
        nulled.data_mut().set_other(
            "minecraft:use_cooldown",
            Some(Tag::compound([
                ("seconds", Tag::Float(2.0f32.to_bits())),
                ("cooldown_group", Tag::End),
            ])),
        );
        assert_eq!(component(&nulled, Some(&default)).unwrap().ticks(), 40);
        assert_eq!(
            &*group(&nulled, Some(&default)),
            "minecraft:ender_pearl"
        );
    }

    #[test]
    fn a_tag_group_decodes_from_its_utf16_units_without_a_lossy_spelling() {
        // `from_tag` used to decode the group lossily into a
        // `String`, then re-validate that spelling through
        // `checked`/`group_id` and drop it beside the canonical
        // string and the group `Arc`. It now validates and
        // canonicalises over the Java string's UTF-16 units
        // (`validated_utf16_parts`): pin that the unit gate is
        // exactly the spelling gate — every valid spelling
        // canonicalises as `from_json` files it, and units no
        // `&str` can spell (a lone surrogate, a supplementary
        // character) or that decode to a non-identifier
        // character fail the component instead of reading as
        // no group through the lossy replacement character.
        let from_units = |seconds: f32, units: Vec<u16>| {
            UseCooldown::from_tag(&Tag::compound([
                ("seconds", Tag::Float(seconds.to_bits())),
                (
                    "cooldown_group",
                    Tag::String(horizon_core::nbt::JavaString(units)),
                ),
            ]))
        };
        for spelling in [
            "minecraft:pearls",
            "pearls",
            ":pearls",
            "",
            "custom:pearls",
            "foo/bar",
            "-._:a-b_c.d/e",
        ] {
            let units: Vec<u16> = spelling.encode_utf16().collect();
            assert_eq!(
                from_units(1.0, units),
                UseCooldown::from_json(
                    &json!({"seconds": 1.0, "cooldown_group": spelling})
                ),
                "{spelling}"
            );
        }
        for units in [
            vec![0xd800],
            vec![0x61, 0xd800, 0x62],
            vec![0xd83d, 0xde00],
            vec![0xfffd],
            "minecraft:é".encode_utf16().collect(),
            "minecraft:".encode_utf16().collect(),
            ":".encode_utf16().collect(),
            "..:pearls".encode_utf16().collect(),
        ] {
            assert_eq!(from_units(1.0, units.clone()), None, "{units:?}");
        }
        // The duration gate runs before the group either way:
        // a corrupt `seconds` fails with a valid group and
        // with an unspellable one alike, never lending the
        // group to a component that never validly existed.
        for seconds in [0.0, -1.0, f32::INFINITY, f32::NAN] {
            assert_eq!(
                from_units(seconds, "pearls".encode_utf16().collect()),
                None,
                "{seconds}"
            );
            assert_eq!(from_units(seconds, vec![0xd800]), None, "{seconds}");
        }
    }

    #[test]
    fn the_seconds_read_from_any_numeric_tag() {
        let from = |seconds: Tag| UseCooldown::from_tag(&Tag::compound([("seconds", seconds)]));
        // An integer tag was dropped before (#7638); seconds: 5 is 100 ticks.
        let int = from(Tag::Int(5)).expect("the component");
        assert_eq!(int.seconds, 5.0);
        assert_eq!(int.ticks(), 100);
        // The other numeric tags read the same way.
        assert_eq!(from(Tag::Byte(5)).unwrap().seconds, 5.0);
        assert_eq!(from(Tag::Long(5)).unwrap().seconds, 5.0);
        assert_eq!(from(Tag::Double(2.5f64.to_bits())).unwrap().seconds, 2.5);
        // The float path keeps working.
        assert_eq!(from(Tag::Float(5.0f32.to_bits())).unwrap().seconds, 5.0);
    }

    #[test]
    fn fields_from_tag_canonicalises_nan_seconds_like_float_equals() {
        // Ingredient equality compares the returned seconds by
        // bits; Java `Float`/record equality (`floatToIntBits`)
        // treats every NaN payload as one value, so payloads
        // must not split equal components. Signed zero stays
        // distinct, as the record equality distinguishes it,
        // and finite values pass through unchanged.
        let fields = |seconds: Tag| {
            UseCooldown::fields_from_tag(&Tag::compound([("seconds", seconds)]))
                .map(|(seconds, _)| seconds.to_bits())
        };
        assert_eq!(fields(Tag::Float(0x7fc0_0001)), Some(0x7fc0_0000));
        assert_eq!(fields(Tag::Float(0xffc0_0000)), Some(0x7fc0_0000));
        assert_eq!(
            fields(Tag::Double(0x7ff8_0000_0000_0001)),
            Some(0x7fc0_0000)
        );
        assert_eq!(
            fields(Tag::Float((-0.0f32).to_bits())),
            Some((-0.0f32).to_bits())
        );
        assert_eq!(
            fields(Tag::Float(1.0f32.to_bits())),
            Some(1.0f32.to_bits())
        );
    }

    #[test]
    fn a_corrupt_duration_is_no_cooldown() {
        // Raw cast before: +inf was i32::MAX ticks, negatives an
        // already-expired entry.
        for seconds in [f32::INFINITY, f32::NEG_INFINITY, f32::NAN, 0.0, -1.0] {
            let c = UseCooldown {
                seconds,
                group: None,
            };
            assert_eq!(c.ticks(), 0, "{seconds}");
        }
        // Finite positive durations truncate exactly as before.
        let c = UseCooldown {
            seconds: 0.5,
            group: None,
        };
        assert_eq!(c.ticks(), 10);
        // A non-positive add inserts nothing and fires no ended.
        let mut cd = Cooldowns::default();
        cd.add(Arc::from("minecraft:ender_pearl"), 0);
        cd.add(Arc::from("minecraft:ender_pearl"), -20);
        assert!(cd.is_empty());
        assert!(cd.tick().is_empty());
        // Nor does it disturb a live entry.
        cd.add(Arc::from("minecraft:ender_pearl"), 20);
        cd.add(Arc::from("minecraft:ender_pearl"), 0);
        assert_eq!(cd.remaining().next().map(|(_, t)| t), Some(20));
    }
    #[test]
    fn ticks_depend_only_on_the_seconds_not_the_group_spelling() {
        // `ticks` used to cross the whole component through
        // `world()`, canonicalising (and, for a bare group,
        // allocating) a group spelling the duration never
        // reads. It now hands the owner the seconds alone;
        // pin that no group shape — absent, bare,
        // empty-namespace, canonical, foreign, empty-path or
        // not an identifier at all — can move the result, for
        // a truncating duration and a corrupt one alike, and
        // that the component itself is left untouched.
        for (seconds, expected) in [(1.999, 39), (0.05, 1), (0.049, 0), (-1.0, 0)] {
            for group in [
                None,
                Some("pearls"),
                Some(":pearls"),
                Some("minecraft:pearls"),
                Some("custom:pearls"),
                Some(""),
                Some("minecraft:"),
                Some("Mine Craft:Pearls"),
            ] {
                let c = UseCooldown {
                    seconds,
                    group: group.map(Arc::from),
                };
                assert_eq!(c.ticks(), expected, "{seconds} {group:?}");
                assert_eq!(c.group.as_deref(), group, "{seconds} {group:?}");
            }
        }
    }

    #[test]
    fn a_corrupt_seconds_fails_the_component_decode() {
        // The codec's positive-float range: a non-positive or
        // non-finite seconds used to decode with its custom
        // group live and zero ticks, so the gate checked that
        // group for a component that never validly existed.
        for seconds in [0.0, -1.0, f32::INFINITY, f32::NAN] {
            let tag = Tag::compound([
                ("seconds", Tag::Float(seconds.to_bits())),
                ("cooldown_group", Tag::String("minecraft:pearls".into())),
            ]);
            assert_eq!(UseCooldown::from_tag(&tag), None, "{seconds}");
        }
        for seconds in [json!(0.0), json!(-1.0), json!(1e300)] {
            let v = json!({"seconds": seconds, "cooldown_group": "minecraft:pearls"});
            assert_eq!(UseCooldown::from_json(&v), None, "{seconds}");
        }
        // A stack patch with a corrupt duration does not
        // resurrect the prototype default, and its group falls
        // back to the item, not the patch's custom group.
        let default = UseCooldown::from_json(&json!({"seconds": 1.0})).expect("the component");
        let mut bad = stack("minecraft:ender_pearl");
        bad.data_mut().set_other(
            "minecraft:use_cooldown",
            Some(Tag::compound([
                ("seconds", Tag::Float((-1.0f32).to_bits())),
                ("cooldown_group", Tag::String("minecraft:pearls".into())),
            ])),
        );
        assert_eq!(component(&bad, Some(&default)), None);
        assert_eq!(&*group(&bad, Some(&default)), "minecraft:ender_pearl");
    }

    #[test]
    fn a_corrupt_partial_tick_never_leaves_the_percent_range() {
        let mut c = Cooldowns::default();
        c.add(Arc::from("minecraft:ender_pearl"), 20);
        // NaN reads as the tick boundary, not a NaN percent.
        assert_eq!(c.percent("minecraft:ender_pearl", f32::NAN), 1.0);
        // Out-of-range clamps to the nearer end of the tick.
        assert_eq!(c.percent("minecraft:ender_pearl", f32::NEG_INFINITY), 1.0);
        assert_eq!(c.percent("minecraft:ender_pearl", -5.0), 1.0);
        assert_eq!(c.percent("minecraft:ender_pearl", f32::INFINITY), 0.95);
        assert_eq!(c.percent("minecraft:ender_pearl", 5.0), 0.95);
        assert_eq!(c.percent("minecraft:chorus_fruit", f32::NAN), 0.0);
    }

    #[test]
    fn groups_ending_on_one_tick_expire_in_java_bucket_order() {
        // Vanilla ItemCooldowns is a Java HashMap keyed by
        // Identifier: capacity 16 buckets by the spread
        // Identifier hash (31 * namespace + path), not the
        // String.hashCode of the canonical spelling (which put
        // ender_pearl/wind_charge in bucket 0, shield 2,
        // chorus_fruit 9, goat_horn 10) — shield bucket 5,
        // ender_pearl/wind_charge 10 (insertion order),
        // goat_horn 12, chorus_fruit 13.
        let mut c = Cooldowns::default();
        for name in [
            "minecraft:ender_pearl",
            "minecraft:chorus_fruit",
            "minecraft:shield",
            "minecraft:goat_horn",
            "minecraft:wind_charge",
        ] {
            c.add(Arc::from(name), 1);
        }
        // Owned: `remaining` borrows the state, and `tick`
        // below needs it mutably.
        let remaining: Vec<String> =
            c.remaining().map(|(g, _)| g.to_string()).collect();
        assert_eq!(
            remaining,
            [
                "minecraft:shield",
                "minecraft:ender_pearl",
                "minecraft:wind_charge",
                "minecraft:goat_horn",
                "minecraft:chorus_fruit",
            ]
        );
        let done: Vec<String> = c.tick().iter().map(|g| g.to_string()).collect();
        assert_eq!(done, remaining);
        assert!(c.is_empty());
    }

    #[test]
    fn the_fallback_group_canonicalises_the_item_spelling() {
        // No component group: the fallback is the item's registry
        // key, so bare and empty-namespace spellings file under
        // the one namespaced group (verbatim they split).
        let default = UseCooldown::from_json(&json!({"seconds": 1.0})).expect("the component");
        for spelling in ["minecraft:ender_pearl", "ender_pearl", ":ender_pearl"] {
            assert_eq!(
                &*group(&stack(spelling), Some(&default)),
                "minecraft:ender_pearl",
                "{spelling}"
            );
        }
        // A foreign namespace is kept; a non-identifier item
        // spelling has no registry key and stays verbatim.
        assert_eq!(&*group(&stack("custom:pearl"), None), "custom:pearl");
        assert_eq!(
            &*group(&stack("Minecraft:Pearl"), None),
            "Minecraft:Pearl"
        );
    }

    #[test]
    fn remove_reports_whether_an_entry_ended() {
        // Vanilla `removeCooldown` fires `onCooldownEnded` only
        // when the group was present.
        let mut c = Cooldowns::default();
        assert!(!c.remove("minecraft:ender_pearl"));
        c.add(Arc::from("minecraft:ender_pearl"), 20);
        c.add(Arc::from("minecraft:chorus_fruit"), 20);
        assert!(c.remove("minecraft:ender_pearl"));
        assert!(!c.is_on_cooldown("minecraft:ender_pearl"));
        // A second removal, and an absent group, end nothing and
        // disturb nothing.
        assert!(!c.remove("minecraft:ender_pearl"));
        assert!(!c.remove("minecraft:goat_horn"));
        assert!(c.is_on_cooldown("minecraft:chorus_fruit"));
    }

    #[test]
    fn a_prototype_default_passes_the_same_gate_as_a_patch() {
        let pearl = stack("minecraft:ender_pearl");
        // A bare default group canonicalises to the one key the
        // patch spelling files under (verbatim they split).
        let bare = UseCooldown {
            seconds: 1.0,
            group: Some(Arc::from("pearls")),
        };
        assert_eq!(
            component(&pearl, Some(&bare)).unwrap().group.as_deref(),
            Some("minecraft:pearls")
        );
        assert_eq!(&*group(&pearl, Some(&bare)), "minecraft:pearls");
        // An invalid default group fails the component instead of
        // filing under the raw spelling, and `group` falls back
        // to the item, exactly as for a malformed patch.
        let invalid = UseCooldown {
            seconds: 1.0,
            group: Some(Arc::from("..:pearls")),
        };
        assert_eq!(component(&pearl, Some(&invalid)), None);
        assert_eq!(&*group(&pearl, Some(&invalid)), "minecraft:ender_pearl");
        // A corrupt default duration likewise lends no custom
        // group to a component that never validly existed.
        for seconds in [0.0, -1.0, f32::INFINITY, f32::NAN] {
            let corrupt = UseCooldown {
                seconds,
                group: Some(Arc::from("minecraft:pearls")),
            };
            assert_eq!(component(&pearl, Some(&corrupt)), None, "{seconds}");
            assert_eq!(
                &*group(&pearl, Some(&corrupt)),
                "minecraft:ender_pearl",
                "{seconds}"
            );
        }
        // The canonical empty-path group is what decoding an
        // empty group produces, so a default carrying it (a
        // catalog component handed back) must survive the gate
        // instead of dropping to the item fallback — while the
        // same spelling as a codec input stays refused, and a
        // corrupt duration still fails with it.
        let empty_path =
            UseCooldown::from_json(&json!({"seconds": 1.0, "cooldown_group": ""}))
                .expect("the component");
        assert_eq!(empty_path.group.as_deref(), Some("minecraft:"));
        assert_eq!(
            component(&pearl, Some(&empty_path)),
            Some(empty_path.clone())
        );
        assert_eq!(&*group(&pearl, Some(&empty_path)), "minecraft:");
        assert_eq!(
            UseCooldown::from_json(
                &json!({"seconds": 1.0, "cooldown_group": "minecraft:"})
            ),
            None
        );
        let corrupt_empty_path = UseCooldown {
            seconds: 0.0,
            group: Some(Arc::from("minecraft:")),
        };
        assert_eq!(component(&pearl, Some(&corrupt_empty_path)), None);
        // A valid default is unchanged.
        let valid = UseCooldown {
            seconds: 0.5,
            group: Some(Arc::from("minecraft:pearls")),
        };
        assert_eq!(component(&pearl, Some(&valid)), Some(valid));
    }

    #[test]
    fn a_canonical_default_group_arc_is_reused_not_rebuilt() {
        // The live use gate resolves the prototype default on
        // every use. Routing it through `group_id` rebuilt an
        // `Identifier`, its canonical string and a fresh group
        // `Arc` each time, discarding the default's own `Arc`
        // even when it already held the canonical spelling;
        // `group` likewise canonicalised (allocated) a bare
        // item fallback the component group then discarded.
        // The resolved component and group now carry the
        // default's very `Arc`, canonical empty-path included,
        // while a bare default group still canonicalises to
        // the one key and an invalid one still fails.
        let bare_item = stack("ender_pearl");
        for spelling in ["minecraft:pearls", "custom:pearls", "minecraft:"] {
            let default = UseCooldown {
                seconds: 1.0,
                group: Some(Arc::from(spelling)),
            };
            let resolved = component(&bare_item, Some(&default)).expect("the component");
            assert!(
                Arc::ptr_eq(
                    resolved.group.as_ref().unwrap(),
                    default.group.as_ref().unwrap()
                ),
                "{spelling}"
            );
            assert!(
                Arc::ptr_eq(
                    &group(&bare_item, Some(&default)),
                    default.group.as_ref().unwrap()
                ),
                "{spelling}"
            );
        }
        let bare_group = UseCooldown {
            seconds: 1.0,
            group: Some(Arc::from("pearls")),
        };
        assert_eq!(
            component(&bare_item, Some(&bare_group))
                .unwrap()
                .group
                .as_deref(),
            Some("minecraft:pearls")
        );
        assert_eq!(&*group(&bare_item, Some(&bare_group)), "minecraft:pearls");
        let invalid = UseCooldown {
            seconds: 1.0,
            group: Some(Arc::from("custom:")),
        };
        assert_eq!(component(&bare_item, Some(&invalid)), None);
        assert_eq!(&*group(&bare_item, Some(&invalid)), "minecraft:ender_pearl");
    }

    #[test]
    fn group_resolution_trusts_the_component_groups_canonical_spelling() {
        // `group` no longer re-canonicalises a component group
        // (nor `checked_default` re-parses it): the spelling
        // `component` hands over is canonical by construction,
        // so every default spelling must still resolve to the
        // one canonical key here — bare, empty-namespace and
        // empty groups included — while a component with no
        // group, and an invalid default group, still fall back
        // to the canonicalised item id.
        let pearl = stack("ender_pearl");
        for (spelling, expected) in [
            ("minecraft:pearls", "minecraft:pearls"),
            ("custom:pearls", "custom:pearls"),
            ("pearls", "minecraft:pearls"),
            (":pearls", "minecraft:pearls"),
            ("", "minecraft:"),
            (":", "minecraft:ender_pearl"),
            ("custom:", "minecraft:ender_pearl"),
            ("..:pearls", "minecraft:ender_pearl"),
            // The canonical `minecraft:` prefix fast path
            // (`vanilla_prefixed_path`) decides on the path
            // alone, exactly as the parse did: a `/` or `..`
            // path still resolves, an invalid path (space, a
            // second colon, uppercase) fails the component to
            // the item fallback, and a namespace merely
            // starting with the vanilla name is foreign.
            ("minecraft:foo/bar", "minecraft:foo/bar"),
            ("minecraft:..", "minecraft:.."),
            ("minecraft:mine craft", "minecraft:ender_pearl"),
            ("minecraft:a:b", "minecraft:ender_pearl"),
            ("minecraft:Shield", "minecraft:ender_pearl"),
            ("minecraftx:shield", "minecraftx:shield"),
        ] {
            let default = UseCooldown {
                seconds: 1.0,
                group: Some(Arc::from(spelling)),
            };
            assert_eq!(&*group(&pearl, Some(&default)), expected, "{spelling}");
        }
        let groupless = UseCooldown {
            seconds: 1.0,
            group: None,
        };
        assert_eq!(&*group(&pearl, Some(&groupless)), "minecraft:ender_pearl");
        assert_eq!(&*group(&pearl, None), "minecraft:ender_pearl");
    }

    #[test]
    fn state_keys_canonicalise_like_horizon_identifier_keys() {
        // Horizon keys ItemCooldowns by Identifier, so bare,
        // empty-namespace and namespaced spellings are one entry.
        // Verbatim string keys split them: the axe-disable start
        // files `minecraft:shield` while the held-name use gate
        // can check bare `shield`, and the gate missed.
        let mut c = Cooldowns::default();
        c.add(Arc::from("minecraft:shield"), 20);
        for spelling in ["minecraft:shield", "shield", ":shield"] {
            assert!(c.is_on_cooldown(spelling), "{spelling}");
            assert_eq!(c.percent(spelling, 0.0), 1.0, "{spelling}");
        }
        // Re-adding under another spelling replaces the one entry,
        // and remaining/tick hand back the canonical group.
        c.add(Arc::from("shield"), 5);
        let remaining: Vec<(&str, i32)> =
            c.remaining().map(|(g, t)| (&**g, t)).collect();
        assert_eq!(remaining, [("minecraft:shield", 5)]);
        // Removal through any spelling ends that entry.
        assert!(c.remove(":shield"));
        assert!(c.is_empty());
        // A foreign namespace is kept, and a non-identifier key
        // stays verbatim (no registry key to canonicalise to).
        c.add(Arc::from("custom:pearl"), 20);
        c.add(Arc::from("Minecraft:Pearl"), 20);
        assert!(c.is_on_cooldown("custom:pearl"));
        assert!(!c.is_on_cooldown("pearl"));
        assert!(c.is_on_cooldown("Minecraft:Pearl"));
        assert!(!c.is_on_cooldown("minecraft:Pearl"));
    }

    #[test]
    fn lookup_spellings_match_the_filed_key_without_a_canonical_copy() {
        // The gate lookup matches the canonical spelling
        // without building it (it used to allocate the
        // `minecraft:` spelling of every bare/empty-namespace
        // group just to compare and drop it): every spelling
        // of one group finds the filed entry, and no spelling
        // finds a different group that merely ends with its
        // path or shares its prefix.
        let mut c = Cooldowns::default();
        // An empty state answers every spelling alike.
        for spelling in ["shield", ":shield", "minecraft:shield", "", ":"] {
            assert!(!c.is_on_cooldown(spelling), "{spelling}");
            assert_eq!(c.percent(spelling, 0.0), 0.0, "{spelling}");
        }
        c.add(Arc::from("minecraft:xshield"), 20);
        c.add(Arc::from("custom:shield"), 20);
        // Neither the suffix nor the foreign namespace is the
        // bare group.
        assert!(!c.is_on_cooldown("shield"));
        assert!(!c.is_on_cooldown(":shield"));
        assert!(c.is_on_cooldown("xshield"));
        assert!(c.is_on_cooldown("custom:shield"));
        c.add(Arc::from("shield"), 20);
        for spelling in ["shield", ":shield", "minecraft:shield"] {
            assert!(c.is_on_cooldown(spelling), "{spelling}");
            assert_eq!(c.percent(spelling, 0.0), 1.0, "{spelling}");
        }
        // Paths with `/` and `..` default the same way.
        c.add(Arc::from("minecraft:foo/bar"), 20);
        c.add(Arc::from("minecraft:.."), 20);
        for spelling in ["foo/bar", ":foo/bar", "minecraft:foo/bar"] {
            assert!(c.is_on_cooldown(spelling), "{spelling}");
        }
        for spelling in ["..", ":..", "minecraft:.."] {
            assert!(c.is_on_cooldown(spelling), "{spelling}");
        }
        // The empty-path group is found by either of its
        // spellings, never by the invalid `:` beside it; the
        // verbatim `:` entry is found only by itself.
        c.add(Arc::from(""), 20);
        c.add(Arc::from(":"), 20);
        assert!(c.is_on_cooldown(""));
        assert!(c.is_on_cooldown("minecraft:"));
        assert!(c.is_on_cooldown(":"));
        assert!(c.remove(""));
        assert!(!c.is_on_cooldown("minecraft:"));
        assert!(c.is_on_cooldown(":"));
        assert!(c.remove(":"));
        assert!(!c.is_on_cooldown(":"));
        // Removal through a defaulted spelling ends the entry
        // the canonical spelling filed, and nothing beside it.
        assert!(c.remove(":shield"));
        assert!(!c.is_on_cooldown("minecraft:shield"));
        assert!(c.is_on_cooldown("minecraft:xshield"));
        assert!(c.is_on_cooldown("custom:shield"));
    }

    #[test]
    fn bare_lookup_length_guard_finds_only_the_canonical_group() {
        // The defaulted-spelling scan refuses a filed key by
        // length, then by its path suffix, before comparing
        // the `minecraft:` prefix (it used to compare that
        // shared prefix on every same-length filed group,
        // then fail on the path): pin that the guard is
        // exact — same-length neighbours (a different
        // path, a foreign namespace padded to the canonical
        // length) still do not match, different-length
        // neighbours (a suffix/prefix extension of the path)
        // still do not match, and the canonical group is
        // still found under every spelling, the empty-path
        // group (path length zero, key exactly the prefix)
        // included.
        let mut c = Cooldowns::default();
        c.add(Arc::from("minecraft:shielx"), 20);
        c.add(Arc::from("customxxx:shield"), 20);
        c.add(Arc::from("minecraft:xshield"), 20);
        c.add(Arc::from("minecraft:shieldx"), 20);
        c.add(Arc::from("minecraft:x"), 20);
        assert!(!c.is_on_cooldown("shield"));
        assert!(!c.is_on_cooldown(":shield"));
        assert!(!c.is_on_cooldown(""));
        assert!(c.is_on_cooldown("shielx"));
        assert!(c.is_on_cooldown("customxxx:shield"));
        // The percent/remove lookups share the scan, so the
        // same-length foreign key ending in the path is
        // neither read nor removed through the bare spelling.
        assert_eq!(c.percent("shield", 0.0), 0.0);
        assert!(!c.remove("shield"));
        assert!(c.is_on_cooldown("customxxx:shield"));
        c.add(Arc::from("minecraft:shield"), 20);
        c.add(Arc::from(""), 20);
        for spelling in ["shield", ":shield", "minecraft:shield", ""] {
            assert!(c.is_on_cooldown(spelling), "{spelling}");
            assert_eq!(c.percent(spelling, 0.0), 1.0, "{spelling}");
        }
        // An absent path of a filed path's length, and the
        // invalid `:` beside the empty-path group, stay absent.
        assert!(!c.is_on_cooldown("shield_"));
        assert!(!c.is_on_cooldown(":"));
        assert!(c.remove("shield"));
        assert!(!c.is_on_cooldown(":shield"));
        assert!(c.is_on_cooldown("shielx"));
        assert!(c.is_on_cooldown(""));
    }

    #[test]
    fn colon_shaped_lookup_spellings_match_verbatim_without_a_parse() {
        // `filed_key` no longer parses a spelling whose colon
        // sits past the first byte: only a bare or
        // empty-namespace spelling can gain `minecraft:` from
        // canonicalisation, so every other colon shape is
        // already its filed form and matches verbatim. Pin
        // that shortcut against the shapes it must not merge:
        // a canonical group beside a foreign group sharing
        // its path, verbatim neighbours that merely carry the
        // looked-up spelling behind a `minecraft:` prefix or
        // differ by case/spacing, a second colon, and the
        // empty-path group — while the bare and
        // empty-namespace spellings that do default still
        // find the canonical entry through the parse.
        let mut c = Cooldowns::default();
        c.add(Arc::from("minecraft:shield"), 20);
        c.add(Arc::from("custom:shield"), 20);
        c.add(Arc::from("Minecraft:Shield"), 20);
        c.add(Arc::from("minecraft:custom:shield"), 20);
        c.add(Arc::from("minecraft:mine craft"), 20);
        c.add(Arc::from("a:b:c"), 20);
        c.add(Arc::from(""), 20);
        // The defaulting shapes still resolve through the
        // owner's parse to the one canonical entry.
        for spelling in ["shield", ":shield", "minecraft:shield", ""] {
            assert!(c.is_on_cooldown(spelling), "{spelling}");
        }
        // Colon shapes match only themselves: the foreign
        // group, the verbatim case/spacing/second-colon
        // neighbours and the empty-path group each answer
        // under their own spelling alone.
        for spelling in [
            "custom:shield",
            "Minecraft:Shield",
            "minecraft:custom:shield",
            "minecraft:mine craft",
            "a:b:c",
            "minecraft:",
        ] {
            assert!(c.is_on_cooldown(spelling), "{spelling}");
            assert_eq!(c.percent(spelling, 0.0), 1.0, "{spelling}");
        }
        for spelling in [
            "minecraft:goat_horn",
            "custom:goat_horn",
            "minecraft:Shield",
            "mine craft",
            ":mine craft",
            "b:c",
            ":b:c",
            ":",
        ] {
            assert!(!c.is_on_cooldown(spelling), "{spelling}");
            assert_eq!(c.percent(spelling, 0.0), 0.0, "{spelling}");
        }
        // Removing the foreign group under its own spelling
        // ends that entry, not the verbatim neighbour that
        // carries it behind a `minecraft:` prefix.
        assert!(c.remove("custom:shield"));
        assert!(!c.is_on_cooldown("custom:shield"));
        assert!(c.is_on_cooldown("minecraft:custom:shield"));
        assert!(c.is_on_cooldown("minecraft:shield"));
    }

    #[test]
    fn a_large_cooldown_state_answers_the_gate_by_hash_lookup() {
        // The gate lookup used to scan every filed group and
        // then hash-lookup through the key it found, so its
        // cost grew with every custom group a player carried.
        // Past the small-state bound the gate probes with a
        // built `GroupKey` in one hash lookup instead; pin
        // that the probe resolves exactly the entries the scan
        // did — every spelling of a group, the empty-path
        // group beside the invalid `:` , a verbatim
        // non-identifier group, and absent groups that merely
        // share a path or a prefix.
        let mut c = Cooldowns::default();
        for i in 0..40 {
            c.add(Arc::from(format!("custom:group_{i}")), 20);
        }
        c.add(Arc::from("minecraft:shield"), 20);
        c.add(Arc::from(""), 20);
        c.add(Arc::from(":"), 20);
        c.add(Arc::from("Minecraft:Pearl"), 20);
        for spelling in ["shield", ":shield", "minecraft:shield"] {
            assert!(c.is_on_cooldown(spelling), "{spelling}");
            assert_eq!(c.percent(spelling, 0.0), 1.0, "{spelling}");
        }
        assert!(c.is_on_cooldown("custom:group_39"));
        assert!(!c.is_on_cooldown("group_39"));
        assert!(!c.is_on_cooldown("custom:group_40"));
        assert!(c.is_on_cooldown(""));
        assert!(c.is_on_cooldown("minecraft:"));
        assert!(c.is_on_cooldown(":"));
        assert!(c.is_on_cooldown("Minecraft:Pearl"));
        assert!(!c.is_on_cooldown("minecraft:Pearl"));
        assert_eq!(c.percent("minecraft:goat_horn", 0.0), 0.0);
        // The percent still falls through the owner's entry,
        // not a probe-side copy of it.
        for _ in 0..10 {
            assert!(c.tick().is_empty());
        }
        assert_eq!(c.percent(":shield", 0.0), 0.5);
        assert_eq!(c.percent("custom:group_0", 0.5), 0.475);
    }

    #[test]
    fn the_large_state_probe_key_is_the_key_add_files() {
        // Past the small-state bound the gate probes by hash
        // with `GroupKey::probe`, built straight from the
        // borrowed spelling: routing it through
        // `new(Arc::from(group))` allocated a throwaway `Arc`
        // of a bare/empty-namespace spelling beside the
        // canonical string and the key's own `Arc`. The probe
        // must stay exactly the key `add` files through `new`
        // — canonical spelling, Java hash, identifier flag and
        // comparable order — for every spelling shape, or the
        // hash lookup would miss the filed entry (or land on a
        // verbatim neighbour) only once a state grows large.
        for spelling in [
            "shield",
            ":shield",
            "minecraft:shield",
            "custom:pearl",
            "foo/bar",
            ":foo/bar",
            "..",
            "",
            "minecraft:",
            "custom:",
            ":",
            "..:shield",
            "M:m",
            "mine craft",
            ":mine craft",
        ] {
            let probe = GroupKey::probe(spelling);
            let filed = GroupKey::new(Arc::from(spelling));
            assert_eq!(probe, filed, "{spelling}");
            assert_eq!(&*probe.group, &*filed.group, "{spelling}");
            assert_eq!(probe.java_hash(), filed.java_hash(), "{spelling}");
            assert_eq!(probe.identifier, filed.identifier, "{spelling}");
            assert_eq!(
                probe.comparable_compare(&filed),
                filed.comparable_compare(&filed),
                "{spelling}"
            );
        }
        // And through the gate itself, on a state past the
        // bound: a bare spelling finds the entry the canonical
        // spelling filed, at its live percent.
        let mut c = Cooldowns::default();
        for i in 0..40 {
            c.add(Arc::from(format!("custom:group_{i}")), 20);
        }
        c.add(Arc::from("minecraft:shield"), 20);
        for _ in 0..10 {
            assert!(c.tick().is_empty());
        }
        assert_eq!(c.percent("shield", 0.0), 0.5);
        assert_eq!(c.percent(":shield", 0.0), 0.5);
        assert!(c.is_on_cooldown("shield"));
    }

    #[test]
    fn the_small_state_gate_reads_the_filed_entry_without_a_second_lookup() {
        // `is_on_cooldown` on a small state used to scan for
        // the filed key and then pay the owner's percent in
        // full — a second hash lookup through that key plus a
        // float division — only to compare the fraction
        // against zero, on every use-gate and shield-raise
        // check. It now reads the boolean off the entry the
        // scan already holds (duration and wrapping ticks
        // left both positive); pin it against Horizon's own
        // definition, `percent(group, 0.0) > 0.0` through the
        // world owner, so the shortcut can never drift from
        // the percent it replaces: every spelling shape, the
        // whole countdown to expiry, an entry spanning the
        // tick wrap, and both sides of the scan bound (past
        // it the gate answers through the owner's boolean).
        let spellings = [
            "shield",
            ":shield",
            "minecraft:shield",
            "custom:pearl",
            "pearl",
            "",
            "minecraft:",
            ":",
            "Minecraft:Pearl",
            "minecraft:goat_horn",
        ];
        let check = |c: &Cooldowns| {
            for spelling in spellings {
                assert_eq!(
                    c.is_on_cooldown(spelling),
                    c.percent(spelling, 0.0) > 0.0,
                    "{spelling}"
                );
            }
        };
        // Empty, then a small state counted down to expiry,
        // last tick included.
        let mut c = Cooldowns::default();
        check(&c);
        c.add(Arc::from("minecraft:shield"), 20);
        c.add(Arc::from("custom:pearl"), 5);
        c.add(Arc::from(""), 3);
        c.add(Arc::from(":"), 3);
        c.add(Arc::from("Minecraft:Pearl"), 2);
        while !c.is_empty() {
            check(&c);
            c.tick();
        }
        check(&c);
        // Re-adding under another spelling with a shorter
        // duration, and removal, move both readouts together.
        c.add(Arc::from("minecraft:shield"), 20);
        c.add(Arc::from("shield"), 1);
        check(&c);
        assert!(c.is_on_cooldown("minecraft:shield"));
        c.tick();
        check(&c);
        assert!(!c.is_on_cooldown("minecraft:shield"));
        // Across the tick wrap: the wrapping ticks-left
        // difference, not an absolute end comparison.
        let mut wrapped = Cooldowns::at_tick_count(i32::MAX - 5);
        wrapped.add(Arc::from("minecraft:shield"), 20);
        for _ in 0..20 {
            check(&wrapped);
            wrapped.tick();
        }
        check(&wrapped);
        assert!(wrapped.is_empty());
        // Exactly at the scan bound the entry shape answers;
        // one group past it the probe/percent shape does, and
        // the two agree through the countdown either way.
        let mut large = Cooldowns::default();
        for i in 0..31 {
            large.add(Arc::from(format!("custom:group_{i}")), 20);
        }
        large.add(Arc::from("minecraft:shield"), 20);
        check(&large);
        large.add(Arc::from("custom:group_31"), 20);
        check(&large);
        for _ in 0..20 {
            large.tick();
            check(&large);
        }
        assert!(large.is_empty());
    }

    #[test]
    fn the_large_state_gate_answers_the_boolean_without_the_percent() {
        // Past the scan bound the gate used to route its probe
        // through `percent(group, 0.0) > 0.0`, dividing out and
        // clamping a fraction on every large-state check only
        // to compare it against zero; it now asks the world
        // owner's boolean through the same probe, and `percent`
        // is the test-only oracle. Pin the two together on a
        // state that stays past the bound the whole time (the
        // filler groups outlive the entries under test): every
        // spelling shape, the countdown to the last tick,
        // expiry, a one-tick re-add, and an entry spanning the
        // tick wrap.
        let spellings = [
            "shield",
            ":shield",
            "minecraft:shield",
            "custom:group_39",
            "group_39",
            "",
            "minecraft:",
            ":",
            "Minecraft:Pearl",
            "minecraft:Pearl",
            "minecraft:goat_horn",
        ];
        let check = |c: &Cooldowns| {
            assert!(c.inner.len() > Cooldowns::SCAN_LIMIT);
            for spelling in spellings {
                assert_eq!(
                    c.is_on_cooldown(spelling),
                    c.percent(spelling, 0.0) > 0.0,
                    "{spelling}"
                );
            }
        };
        let mut c = Cooldowns::default();
        for i in 0..40 {
            c.add(Arc::from(format!("custom:group_{i}")), 100);
        }
        c.add(Arc::from("minecraft:shield"), 20);
        c.add(Arc::from(""), 20);
        c.add(Arc::from(":"), 20);
        c.add(Arc::from("Minecraft:Pearl"), 20);
        check(&c);
        for _ in 0..19 {
            c.tick();
            check(&c);
        }
        // The last tick: a small positive percent is still on.
        assert!(c.is_on_cooldown("shield"));
        assert_eq!(c.percent("shield", 0.0), 0.05);
        c.tick();
        check(&c);
        assert!(!c.is_on_cooldown("minecraft:shield"));
        // A one-tick re-add under the bare spelling, expiring
        // while the state is still large.
        c.add(Arc::from("shield"), 1);
        check(&c);
        assert!(c.is_on_cooldown(":shield"));
        c.tick();
        check(&c);
        assert!(!c.is_on_cooldown("shield"));
        // Across the tick wrap, still past the bound.
        let mut wrapped = Cooldowns::at_tick_count(i32::MAX - 5);
        for i in 0..40 {
            wrapped.add(Arc::from(format!("custom:group_{i}")), 100);
        }
        wrapped.add(Arc::from("minecraft:shield"), 20);
        for _ in 0..20 {
            check(&wrapped);
            wrapped.tick();
        }
        check(&wrapped);
        assert!(!wrapped.is_on_cooldown("shield"));
    }

    #[test]
    fn canonical_key_matches_identifier_parse_without_rebuilding_it() {
        // The borrowed fast path must be exactly `try_parse`
        // canonicalisation, or the live gate would file/check a
        // different group than the codec path: only a valid bare
        // or empty-namespace path gains `minecraft:` (the empty
        // bare path included); namespaced, foreign, invalid and
        // trailing-colon spellings borrow verbatim.
        for (spelling, canonical) in [
            ("minecraft:shield", "minecraft:shield"),
            ("custom:pearl", "custom:pearl"),
            ("shield", "minecraft:shield"),
            (":shield", "minecraft:shield"),
            ("", "minecraft:"),
            ("..", "minecraft:.."),
            (":..", "minecraft:.."),
            ("foo/bar", "minecraft:foo/bar"),
            (":", ":"),
            ("minecraft:", "minecraft:"),
            ("..:shield", "..:shield"),
            ("Minecraft:Shield", "Minecraft:Shield"),
            ("mine craft", "mine craft"),
            (":mine craft", ":mine craft"),
            ("custom:", "custom:"),
            ("a:b:c", "a:b:c"),
            ("minecraft:mine craft", "minecraft:mine craft"),
        ] {
            assert_eq!(&*canonical_key(spelling), canonical, "{spelling}");
            let parsed = horizon_core::identifier::Identifier::try_parse(spelling)
                .map(|id| id.to_string())
                .unwrap_or_else(|| spelling.to_owned());
            assert_eq!(&*canonical_key(spelling), parsed, "{spelling}");
        }
        assert!(matches!(
            canonical_key("minecraft:shield"),
            Cow::Borrowed("minecraft:shield")
        ));
        assert!(matches!(
            canonical_key("custom:pearl"),
            Cow::Borrowed("custom:pearl")
        ));
        assert!(matches!(canonical_key("shield"), Cow::Owned(_)));
        // A colon past the first byte borrows without the
        // owner's parse (only bare/empty-namespace spellings can
        // gain `minecraft:`), canonical and invalid alike; the
        // two defaulting shapes still pay it, and an invalid
        // one of those borrows verbatim through it.
        for spelling in [
            "minecraft:",
            "custom:",
            "..:shield",
            "Minecraft:Shield",
            "a:b:c",
            "minecraft:mine craft",
        ] {
            assert!(
                matches!(canonical_key(spelling), Cow::Borrowed(s) if s == spelling),
                "{spelling}"
            );
            let owned: Arc<str> = Arc::from(spelling);
            assert!(
                Arc::ptr_eq(&canonical_arc(Arc::clone(&owned)), &owned),
                "{spelling}"
            );
        }
        assert!(matches!(canonical_key(":shield"), Cow::Owned(_)));
        assert!(matches!(canonical_key(""), Cow::Owned(_)));
        assert!(matches!(
            canonical_key("mine craft"),
            Cow::Borrowed("mine craft")
        ));
        assert!(matches!(canonical_key(":"), Cow::Borrowed(":")));
        assert_eq!(&*canonical_arc(Arc::from("shield")), "minecraft:shield");
    }

    #[test]
    fn the_bedrock_packet_category_is_the_bare_cooldown_tag() {
        // The server files/gates under the Horizon group id; the
        // Bedrock packet category is the bare tag the client
        // item carries, or the overlay never shows.
        for (group_name, category) in [
            ("minecraft:ender_pearl", "ender_pearl"),
            ("minecraft:shield", "shield"),
            ("minecraft:goat_horn", "goat_horn"),
            ("minecraft:pearls", "pearls"),
            ("custom:pearls", "custom:pearls"),
            ("shield", "shield"),
            // Empty namespace is the vanilla namespace: the
            // category is the bare tag, not `:shield`.
            (":shield", "shield"),
            // A group that is not a valid identifier keeps its
            // spelling verbatim, as the state key does: stripping
            // sent a category no item carries and not the group
            // the server filed under.
            ("minecraft:mine craft", "minecraft:mine craft"),
            (":mine craft", ":mine craft"),
            (":", ":"),
            ("custom:", "custom:"),
            // Bare paths the state key files under `minecraft:`
            // carry their own spelling as the bare tag.
            ("..", ".."),
            (":..", ".."),
            ("foo/bar", "foo/bar"),
            // The empty path is a valid vanilla identifier, so
            // its category is the empty bare tag, under either
            // spelling of the empty-path group.
            ("minecraft:", ""),
            ("", ""),
            // The canonical `minecraft:` spelling takes the
            // prefix fast path (only the suffix's path validity
            // is checked, not the shared prefix re-parsed): pin
            // it against the shapes that decide that check — a
            // path carrying `/`, `..` or `-._` still strips, a
            // second colon, an uppercase or other non-path byte
            // in the suffix keeps the whole spelling verbatim,
            // and a namespace merely starting with the vanilla
            // name is foreign, not the prefix.
            ("minecraft:foo/bar", "foo/bar"),
            ("minecraft:..", ".."),
            ("minecraft:-._", "-._"),
            ("minecraft:a:b", "minecraft:a:b"),
            ("minecraft:Shield", "minecraft:Shield"),
            ("minecraft:shield~", "minecraft:shield~"),
            ("minecraftx:shield", "minecraftx:shield"),
            // The bare vanilla name is a path under the default
            // namespace, so its category is itself.
            ("minecraft", "minecraft"),
        ] {
            assert_eq!(bedrock_category(group_name), category, "{group_name}");
            // The category is the bare tag of the very key the
            // state files under (`canonical_key`) when that key
            // is a valid identifier (the empty-path group
            // included): the packet and the gate can never name
            // two different groups. A filed key that is not a
            // valid identifier keeps its spelling verbatim, so
            // stripping `minecraft:` from it here would name a
            // category the state never filed under.
            let filed = canonical_key(group_name);
            let bare = if horizon_core::identifier::Identifier::borrowed_parse_parts(&*filed)
                .is_some()
                || &*filed == "minecraft:"
            {
                filed.strip_prefix("minecraft:").unwrap_or(&*filed)
            } else {
                &*filed
            };
            assert_eq!(bedrock_category(group_name), bare, "{group_name}");
        }
        // The group a live use resolves maps to that category.
        let default = UseCooldown::from_json(&json!({"seconds": 1.0})).expect("the component");
        let resolved = group(&stack("minecraft:ender_pearl"), Some(&default));
        assert_eq!(bedrock_category(&resolved), "ender_pearl");
    }

    #[test]
    fn equality_is_the_java_record_equality_of_the_owner() {
        // Derived f32 equality: NaN != NaN and -0.0 == 0.0; a Java
        // record (and the world owner) says the opposite on both.
        let nan = UseCooldown { seconds: f32::NAN, group: None };
        assert_eq!(nan, nan.clone());
        assert_ne!(
            UseCooldown { seconds: -0.0, group: None },
            UseCooldown { seconds: 0.0, group: None }
        );
        assert_eq!(
            UseCooldown { seconds: 1.0, group: Some(Arc::from("minecraft:pearls")) },
            UseCooldown { seconds: 1.0, group: Some(Arc::from("minecraft:pearls")) }
        );
        // The group is a Java Identifier: every spelling of one
        // group is the same record value (verbatim string
        // equality split them, as the state keys once did).
        for spelling in ["pearls", ":pearls"] {
            assert_eq!(
                UseCooldown { seconds: 1.0, group: Some(Arc::from(spelling)) },
                UseCooldown {
                    seconds: 1.0,
                    group: Some(Arc::from("minecraft:pearls")),
                },
                "{spelling}"
            );
        }
        // A different group, and a non-identifier spelling kept
        // verbatim, stay different values.
        assert_ne!(
            UseCooldown { seconds: 1.0, group: Some(Arc::from("custom:pearls")) },
            UseCooldown { seconds: 1.0, group: Some(Arc::from("minecraft:pearls")) }
        );
        assert_ne!(
            UseCooldown { seconds: 1.0, group: Some(Arc::from("Minecraft:Pearls")) },
            UseCooldown { seconds: 1.0, group: Some(Arc::from("minecraft:pearls")) }
        );
        assert_ne!(
            UseCooldown { seconds: 1.0, group: Some(Arc::from("pearls")) },
            UseCooldown { seconds: 1.0, group: None }
        );
        // The world-owner crossing itself canonicalises, so a
        // directly built component resolves/files under the one
        // group `checked` would have produced, not beside it.
        for spelling in ["pearls", ":pearls", "minecraft:pearls"] {
            let built = UseCooldown {
                seconds: 1.0,
                group: Some(Arc::from(spelling)),
            };
            assert_eq!(
                built.world().group.as_deref(),
                Some("minecraft:pearls"),
                "{spelling}"
            );
        }
    }

    #[test]
    fn hashing_agrees_with_the_record_equality() {
        // `eq` is total, so the component is `Eq` + `Hash` like
        // the Java record: values `eq` calls one must dedup to
        // one hash-collection entry (before, it could not be
        // hashed at all, and a derived hash would have split
        // NaN payloads and group spellings `eq` merges).
        use std::collections::HashSet;
        let mut set = HashSet::new();
        for spelling in ["pearls", ":pearls", "minecraft:pearls"] {
            set.insert(UseCooldown {
                seconds: 1.0,
                group: Some(Arc::from(spelling)),
            });
        }
        assert_eq!(set.len(), 1);
        // Every NaN payload is the one record value.
        set.insert(UseCooldown { seconds: f32::NAN, group: None });
        set.insert(UseCooldown {
            seconds: f32::from_bits(0x7fc0_0001),
            group: None,
        });
        assert_eq!(set.len(), 2);
        // `-0.0` and `0.0` stay different values, and no group
        // stays different from the empty-path group.
        set.insert(UseCooldown { seconds: -0.0, group: None });
        set.insert(UseCooldown { seconds: 0.0, group: None });
        set.insert(UseCooldown {
            seconds: 0.0,
            group: Some(Arc::from("")),
        });
        set.insert(UseCooldown {
            seconds: 0.0,
            group: Some(Arc::from("minecraft:")),
        });
        assert_eq!(set.len(), 5);
        // The hash is the world owner's own, not a local
        // restatement of its canonical NaN bits / group
        // canonicalisation: every spelling `eq` merges (and
        // the values it keeps apart) hashes exactly as the
        // owner's record does, so the two cannot drift.
        use std::hash::{Hash, Hasher};
        fn hash_of<T: Hash>(value: &T) -> u64 {
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            value.hash(&mut hasher);
            hasher.finish()
        }
        for component in [
            UseCooldown { seconds: 1.0, group: Some(Arc::from("pearls")) },
            UseCooldown { seconds: 1.0, group: Some(Arc::from(":pearls")) },
            UseCooldown {
                seconds: f32::from_bits(0x7fc0_0001),
                group: None,
            },
            UseCooldown { seconds: -0.0, group: Some(Arc::from("")) },
            UseCooldown {
                seconds: 0.0,
                group: Some(Arc::from("Minecraft:Pearls")),
            },
        ] {
            assert_eq!(
                hash_of(&component),
                hash_of(&component.world()),
                "{component:?}"
            );
        }
    }

    #[test]
    fn group_key_order_is_same_class_only_and_never_intransitive() {
        let key = |group: &str| GroupKey::new(Arc::from(group));
        // Identifier order is path-first: `z:a` before `a:z`.
        let (za, az) = (key("z:a"), key("a:z"));
        assert_eq!(za.comparable_compare(&az), Some(Ordering::Less));
        // The invalid spelling `M:m` sits between them by
        // spelling, so a spelling order for mixed pairs cycled
        // (`M:m` < `z:a` < `a:z` < `M:m`) and an equal-hash
        // tree bin could miss a filed key. Mixed pairs are
        // incomparable instead, and the tie-break puts the
        // String-class key on one side of both identifiers.
        let invalid = key("M:m");
        assert_eq!(invalid.comparable_compare(&za), None);
        assert_eq!(za.comparable_compare(&invalid), None);
        assert_eq!(invalid.tie_break(&za), Ordering::Less);
        assert_eq!(invalid.tie_break(&az), Ordering::Less);
        assert_eq!(za.tie_break(&invalid), Ordering::Greater);
        // Two verbatim spellings compare as Java strings
        // (UTF-16 units): U+10000's high surrogate sorts
        // before U+E000, where Rust `str` order reverses them.
        assert_eq!(
            key("\u{10000}").comparable_compare(&key("\u{e000}")),
            Some(Ordering::Less)
        );
        // Equal keys never tie-break Equal.
        assert_eq!(za.tie_break(&key("z:a")), Ordering::Less);
        assert_eq!(invalid.tie_break(&key("M:m")), Ordering::Less);
    }

    #[test]
    fn group_key_canonicalises_its_spelling_at_construction() {
        // The constructor owns the canonical spelling it
        // documents: every spelling of one group is the one
        // key, by `Eq` as well as by hash and comparable order
        // (verbatim storage split `Eq` from the other two, so
        // only the caller's pre-canonicalisation kept the map
        // from filing the group twice).
        let canonical = GroupKey::new(Arc::from("minecraft:shield"));
        for spelling in ["shield", ":shield", "minecraft:shield"] {
            let key = GroupKey::new(Arc::from(spelling));
            assert_eq!(&*key.group, "minecraft:shield", "{spelling}");
            assert_eq!(key, canonical, "{spelling}");
            assert_eq!(key.java_hash(), canonical.java_hash(), "{spelling}");
            assert_eq!(
                key.comparable_compare(&canonical),
                Some(Ordering::Equal),
                "{spelling}"
            );
        }
        // The empty-path group likewise, under either spelling.
        assert_eq!(
            GroupKey::new(Arc::from("")),
            GroupKey::new(Arc::from("minecraft:"))
        );
        assert_eq!(&*GroupKey::new(Arc::from("")).group, "minecraft:");
        // An already-canonical spelling reuses its `Arc`; a
        // foreign namespace and a non-identifier spelling stay
        // verbatim, as the state key keeps them.
        let filed: Arc<str> = Arc::from("minecraft:shield");
        assert!(Arc::ptr_eq(
            &GroupKey::new(Arc::clone(&filed)).group,
            &filed
        ));
        assert_eq!(&*GroupKey::new(Arc::from("custom:pearl")).group, "custom:pearl");
        assert_eq!(&*GroupKey::new(Arc::from("M:m")).group, "M:m");
    }

    #[test]
    fn group_key_construction_agrees_with_the_canonicalisation_and_hash_owners() {
        // Construction reads the canonical spelling, the
        // identifier flag and the hash parts from one borrowed
        // parse (it used to canonicalise through one parse,
        // then parse the canonical spelling again for the
        // hash/flag, on every `add` and large-state gate
        // probe). Pin the fused result against the two owners
        // it must not drift from — `canonical_key` for the
        // stored spelling and the `Identifier` owner's
        // `java_hash` (the Java string hash for a verbatim
        // spelling) — for every spelling shape, the
        // empty-path group included, and pin which shapes
        // reuse the handed-in `Arc` instead of allocating the
        // canonical spelling.
        for spelling in [
            "shield",
            ":shield",
            "minecraft:shield",
            "custom:pearl",
            "foo/bar",
            "minecraft:foo/bar",
            "..",
            "",
            "minecraft:",
            "custom:",
            ":",
            "..:shield",
            "a/b:shield",
            "M:m",
            "mine craft",
            // The canonical `minecraft:` prefix fast path
            // (`vanilla_prefixed_path`) in `new`/`probe`
            // decides on the path alone, exactly as the parse
            // did: an invalid path (space, a second colon,
            // uppercase) is the verbatim spelling, and a
            // namespace merely starting with the vanilla name
            // is a foreign identifier.
            "minecraft:mine craft",
            "minecraft:a:b",
            "minecraft:Shield",
            "minecraftx:shield",
            "minecraft:..",
        ] {
            let input: Arc<str> = Arc::from(spelling);
            let key = GroupKey::new(Arc::clone(&input));
            // The probe key a large-state gate lookup builds
            // is the very key `add` files, prefixed spellings
            // included.
            let probe = GroupKey::probe(spelling);
            assert_eq!(probe.group, key.group, "{spelling}");
            assert_eq!(probe.identifier, key.identifier, "{spelling}");
            assert_eq!(probe.java_hash(), key.java_hash(), "{spelling}");
            let canonical = canonical_key(spelling);
            assert_eq!(&*key.group, &*canonical, "{spelling}");
            assert_eq!(
                Arc::ptr_eq(&key.group, &input),
                matches!(canonical, Cow::Borrowed(_)),
                "{spelling}"
            );
            let (identifier, hash) = match Identifier::try_parse(spelling) {
                Some(owner) => (true, owner.java_hash()),
                None if spelling == "minecraft:" => (
                    true,
                    Identifier::from_parts("minecraft", "")
                        .expect("the empty-path identifier")
                        .java_hash(),
                ),
                None => (false, java_string_hash(spelling)),
            };
            assert_eq!(key.identifier, identifier, "{spelling}");
            assert_eq!(key.java_hash(), hash, "{spelling}");
        }
    }

    #[test]
    fn group_key_hash_and_order_match_the_identifier_owner() {
        // The key stores only the hash and the identifier flag
        // beside its canonical spelling (storing the
        // `Identifier` allocated its `Arc` and a second boxed
        // copy of that spelling on every `add`/gate probe), so
        // pin both against the owner: the hash is the owner's
        // `java_hash` for every spelling of a group, the
        // empty-path group included, and the comparable order
        // is the owner's path-first order. A verbatim spelling
        // keeps the Java string hash and no identifier flag.
        for spelling in [
            "shield",
            ":shield",
            "minecraft:shield",
            "custom:pearl",
            "minecraft:foo/bar",
            "..",
            "",
        ] {
            let key = GroupKey::new(Arc::from(spelling));
            assert!(key.identifier, "{spelling}");
            let owner = Identifier::try_parse(spelling).expect(spelling);
            assert_eq!(key.java_hash(), owner.java_hash(), "{spelling}");
        }
        let empty_path = GroupKey::new(Arc::from("minecraft:"));
        assert!(empty_path.identifier);
        assert_eq!(
            empty_path.java_hash(),
            Identifier::from_parts("minecraft", "")
                .expect("the empty-path identifier")
                .java_hash()
        );
        for (a, b) in [
            ("z:a", "a:z"),
            ("custom:shield", "minecraft:shield"),
            ("minecraft:", "minecraft:a"),
            ("minecraft:foo/bar", "minecraft:foo"),
        ] {
            let owner_order = Identifier::from_parts(
                a.split_once(':').map_or("minecraft", |(ns, _)| ns),
                a.split_once(':').map_or(a, |(_, path)| path),
            )
            .expect(a)
            .cmp(
                &Identifier::from_parts(
                    b.split_once(':').map_or("minecraft", |(ns, _)| ns),
                    b.split_once(':').map_or(b, |(_, path)| path),
                )
                .expect(b),
            );
            assert_eq!(
                GroupKey::new(Arc::from(a))
                    .comparable_compare(&GroupKey::new(Arc::from(b))),
                Some(owner_order),
                "{a} vs {b}"
            );
        }
        for spelling in ["M:m", "mine craft", ":", "custom:"] {
            let key = GroupKey::new(Arc::from(spelling));
            assert!(!key.identifier, "{spelling}");
            assert_eq!(key.java_hash(), java_string_hash(spelling), "{spelling}");
        }
    }

    #[test]
    fn group_id_is_try_parse_canonicalisation_without_building_the_identifier() {
        // The codec decode used to build the owner's
        // `Identifier` (its `Arc` and boxed canonical string,
        // hash included) plus a second canonical string, only
        // to keep the group `Arc` beside them. It now reads
        // validity and the canonical spelling from the owner's
        // borrowed `parse`; pin it against `try_parse` itself
        // for every spelling shape, so the borrowed path can
        // never file a group the codec would refuse, or refuse
        // one it files, or canonicalise it differently.
        for spelling in [
            "minecraft:pearls",
            "pearls",
            ":pearls",
            "",
            "custom:pearls",
            "foo/bar",
            "custom:foo/bar",
            "..",
            ":..",
            "-._:a-b_c.d/e",
            // Refused by `try_parse`: trailing colon (the
            // empty-path group is only ever the canonical
            // form decoding produces, never a codec spelling),
            // the lone `..` or a `/` in the namespace, a second
            // colon, uppercase and non-identifier characters.
            "minecraft:",
            "custom:",
            ":",
            "..:pearls",
            "a/b:pearls",
            "a:b:c",
            "Minecraft:Pearls",
            "mine craft",
            ":mine craft",
            "minecraft:mine craft",
        ] {
            let owner = horizon_core::identifier::Identifier::try_parse(spelling)
                .map(|id| id.to_string());
            assert_eq!(
                UseCooldown::group_id(spelling).as_deref(),
                owner.as_deref(),
                "{spelling}"
            );
            // And through both decode surfaces that file
            // through `group_id`, so a refused spelling still
            // fails the whole component instead of reading as
            // no group.
            let decoded = UseCooldown::from_json(
                &json!({"seconds": 1.0, "cooldown_group": spelling}),
            );
            assert_eq!(
                decoded.as_ref().and_then(|c| c.group.as_deref()),
                owner.as_deref(),
                "{spelling}"
            );
            assert_eq!(decoded.is_some(), owner.is_some(), "{spelling}");
            let tagged = UseCooldown::from_tag(&Tag::compound([
                ("seconds", Tag::Float(1.0f32.to_bits())),
                ("cooldown_group", Tag::String(spelling.into())),
            ]));
            assert_eq!(
                tagged.as_ref().and_then(|c| c.group.as_deref()),
                owner.as_deref(),
                "{spelling}"
            );
            assert_eq!(tagged.is_some(), owner.is_some(), "{spelling}");
        }
    }
    #[test]
    fn a_churned_state_probes_by_hash_instead_of_walking_its_retained_table() {
        // The spelling scan walks the owner's bucket table,
        // which grows for a peak filing and never shrinks on
        // expiry: keyed on the live count alone, a state that
        // once filed hundreds of groups and expired down to
        // one scanned the whole retained table on every gate
        // check forever. Past the peak bound it probes by
        // hash instead; pin the switch and that every lookup
        // shape still resolves the same entry afterwards.
        let mut c = Cooldowns::default();
        assert!(!c.probe_by_hash());
        for i in 0..200 {
            c.add(Arc::from(format!("minecraft:churn_{i}")), 1);
        }
        assert!(c.probe_by_hash());
        assert_eq!(c.tick().len(), 200);
        // Emptied by expiry, the retained table is not walked
        // and no probe key is built for it either: the gate
        // answers from the empty state alone, whatever the
        // peak was.
        assert!(c.is_empty());
        assert!(!c.probe_by_hash());
        assert!(!c.is_on_cooldown("shield"));
        assert_eq!(c.percent("shield", 0.0), 0.0);
        c.add(Arc::from("minecraft:shield"), 20);
        // One group left filed, in a table grown for 200.
        assert!(c.probe_by_hash());
        for spelling in ["shield", ":shield", "minecraft:shield"] {
            assert!(c.is_on_cooldown(spelling), "{spelling}");
            assert_eq!(c.percent(spelling, 0.0), 1.0, "{spelling}");
        }
        assert!(!c.is_on_cooldown("minecraft:ender_pearl"));
        assert_eq!(c.percent("ender_pearl", 0.0), 0.0);
        // A clone retains the table, so it retains the probe.
        assert!(c.clone().probe_by_hash());
        assert!(c.remove("shield"));
        assert!(!c.remove("minecraft:shield"));
        assert!(c.is_empty());
        // Emptied by removal, likewise: no probe on the empty
        // state (a clone of it included), for any spelling.
        assert!(!c.probe_by_hash());
        assert!(!c.clone().probe_by_hash());
        for spelling in ["shield", ":shield", "minecraft:shield", ""] {
            assert!(!c.is_on_cooldown(spelling), "{spelling}");
            assert_eq!(c.percent(spelling, 0.0), 0.0, "{spelling}");
        }
        // The peak is retained across the empty spell, so
        // refiling one group probes by hash again instead of
        // walking the table grown for the churn.
        c.add(Arc::from("minecraft:shield"), 20);
        assert!(c.probe_by_hash());
        assert!(c.is_on_cooldown("shield"));
    }
}
