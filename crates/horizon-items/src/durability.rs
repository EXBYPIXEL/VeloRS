//! A stack's damage capacity, as `ItemStack.getMaxDamage` and
//! `ItemStack.isDamageableItem` read it.

//! Bedrock status: live in `src/` — `items::item_max_durability` reads
//! the live Route B catalog prototype (built by
//! `horizon_item_definition` from the Bedrock 1.21.50 table
//! `inventory::max_durability` plus Bedrock overrides, boundary data)
//! back through `stack_max_damage`, falling back on a catalog miss to
//! that same table carried as stack components over an empty catalog.
//! So this module owns the damageable/max-damage decision and the
//! local table is data, not a duplicate decision.
//! Production output paths (server anvil/grindstone/dispense/
//! held-damage/elytra glide, inventory wear, container loot
//! damage) all read max durability through that wrapper; the
//! table's only production reader is that wrapper's catalog-free
//! data feed (plus tests), never a second capacity decision.
//! The loot `set_damage` modifier in `items.rs` also delegates
//! here (`Items::stack_max_damage`), so its damageability/cap
//! decision is this one, not a local re-derivation. The former
//! caller-less second reader `ItemStack::max_damage`
//! (`item_data.rs`, no UNBREAKABLE/DAMAGE/empty gate) is deleted:
//! this is the single max-damage owner.
//!
//! Visibility: `stack_max_damage` is this module's sole `pub`
//! surface, and it is not vendored-only — production callers
//! outside this crate read it directly (`src/items.rs`
//! `item_max_durability` and its catalog-free form, feeding the
//! server/inventory/gameplay/container paths above), besides
//! the crate-internal `Items::stack_max_damage` wrapper. It
//! therefore stays `pub`; demoting it to `pub(crate)` would
//! break those `src/` callers, so no narrower visibility is
//! compile-enforceable for it.
//!
//! Remaining blocker outside this file: a catalog prototype's
//! component payloads are not retained (`items.rs` loader keeps
//! the component keys plus the `max_damage`/`damage` fields), so
//! a junk prototype UNBREAKABLE payload in catalog JSON, and a
//! junk DAMAGE payload whose retained `damage` field reads as
//! the default zero (a non-numeric payload), still read as
//! present here; refusing those needs payload validation in
//! that loader, not a second guess in this module. A negative
//! DAMAGE payload is retained in that field, so it is refused
//! below instead of reading present through its component key.
//! Stack-side junk payloads are refused below, except a junk
//! DAMAGE decoded straight into the modelled flags
//! (`decode_components` sets `explicit_zero_damage` for any
//! present DAMAGE payload and keeps no `other` entry to refuse
//! it by); refusing that needs the same validation in
//! `item_data`'s decode, not a guess here.
use crate::items::{ItemStack, Items};

/// `ItemStack.getMaxDamage` when `ItemStack.isDamageableItem`, else 0:
/// MAX_DAMAGE present, no UNBREAKABLE and DAMAGE present, each read
/// from the stack patch or the prototype's component list
/// (`carries_component`) — a prototype MAX_DAMAGE alone does not
/// supply DAMAGE, and a prototype UNBREAKABLE vetoes the stack.
/// Precedence is `carries_component`'s, the same one
/// `ItemStack::effective_damage` reads: a component the
/// stack itself sets beats a `!component` removal entry beside it,
/// and a removal with no own set beats the prototype. So there is
/// no separate removal veto here: `!minecraft:max_damage`/
/// `!minecraft:damage` only take away what the prototype supplied,
/// never the stack's own MAX_DAMAGE/DAMAGE.
/// DAMAGE presence is read once below, in one patch pass:
/// the scalar `damage > 0`, `explicit_zero_damage`/`damage_set`
/// (through `sets_component`, as `carries_component` reads
/// them), and a loot-set `minecraft:damage` kept in `other`
/// under any spelling, so no second presence check belongs
/// here to drift from it.
pub fn stack_max_damage(items: &Items, stack: &ItemStack) -> u32 {
    // Bedrock harmonization of `ItemStack.isEmpty` / the registry
    // lookup: Bedrock stacks routinely carry the bare id, and
    // vanilla `Identifier.parse` reads a bare (or `:path`) id in
    // the default `minecraft` namespace — so bare `air` is the
    // empty stack and bare `diamond_pickaxe` resolves to the
    // `minecraft:diamond_pickaxe` prototype first, even if a
    // Bedrock-keyed catalog also carries a bare entry. That bare
    // entry (keyed by the path alone, whichever bare spelling the
    // stack carried) is only the fallback when the canonical id
    // misses. The canonical spelling is the same identifier,
    // so `minecraft:bare_only` falls back to that bare entry
    // too when no canonical prototype exists; a foreign
    // namespace never falls back to the bare
    // (default-namespace) entry. The split and
    // validation are Horizon's own `Identifier::borrowed_parse_parts`
    // (`parse`/`bySeparator`), not a local copy: an id it refuses —
    // uppercase, or a trailing `:` (`test:`), which vanilla
    // leaves in the path and then rejects — has no prototype to
    // read, even if the catalog keys that spelling (its own
    // MAX_DAMAGE/DAMAGE patch below still counts). The absent
    // Bedrock spellings are the exception: an empty path (`""`,
    // `:`, `minecraft:`, any `namespace:`) and the `minecraft`
    // air variants
    // (`cave_air`/`void_air`, bare forms included) are no item in
    // Bedrock (`item_nbt::is_present_stack`), so neither a catalog
    // prototype nor an own patch gives them a capacity for the
    // loot/mining callers to wear. A foreign namespace's
    // `cave_air` stays a real item.
    // The empty stack answers before the id is parsed at
    // all: air and count-0 stacks sit in every inventory/loot
    // scan this feeds, and neither scan below can lift them.
    if stack.is_empty() {
        return 0;
    }
    // The patch pass runs before the id is parsed: a valid own
    // UNBREAKABLE, a MAX_DAMAGE removal with no valid own cap,
    // and a DAMAGE removal with no own/modelled DAMAGE each
    // decide 0 without the id (an absent spelling answers 0
    // too, so no capacity leaks past it), and those stacks
    // must not pay the parse's per-byte validation. The parse
    // and absent check still stand before the prototype lookup
    // below, so an absent
    // spelling carrying its own cap/DAMAGE beside an
    // UNBREAKABLE removal still answers 0, never the shortcut
    // cap.
    // The damageable decision itself is Horizon's single predicate
    // (`properties::damageable`, `ItemStack.isDamageableItem`:
    // MAX_DAMAGE and DAMAGE present, no UNBREAKABLE), fed with this
    // stack's effective component presence — not a second copy of
    // that rule re-derived here. `carries_component` covers the
    // stack's own patch under its canonical key, but a patch key
    // is a component-type `Identifier`: the bare (`max_damage`)
    // and empty-namespace (`:max_damage`) spellings name the same
    // component (as `cooldowns::component` reads its patch), yet
    // the decoder stores them verbatim in `other`, where the
    // canonical-only lookup made them — and bare removals
    // (`!damage`) — invisible: a bare MAX_DAMAGE/DAMAGE pair read
    // undamageable, a bare UNBREAKABLE vetoed nothing, and a bare
    // removal removed nothing. The single patch pass below
    // therefore reads all three spellings, canonical first (the
    // authoritative spelling when a corrupt patch carries
    // several, storage being key-sorted with patch order gone).
    // Three payloads are checked
    // here, though. UNBREAKABLE's: the patch decoder validates
    // MAX_DAMAGE/DAMAGE values but lets any UNBREAKABLE payload
    // land in `other`, where bare key presence would veto wear —
    // while only the shapes a codec produces count: Java
    // `Unit.CODEC` (`MapCodec.unitCodec`, as horizon-command's
    // component validator reads it) requires a map and ignores
    // its fields, so any compound vetoes — including the
    // pre-tooltip-display `{show_in_tooltip:…}` shape datafix
    // strips to the empty compound — beside Bedrock's nonzero
    // byte; a non-compound, non-byte payload (or a zero byte)
    // is junk and fails closed. DAMAGE's likewise: a junk
    // own payload in `other` (non-numeric, or negative after
    // Java's `Number.intValue` — exactly what the decoder's
    // NON_NEGATIVE_INT guard refuses) is no component the codec
    // produced, so bare key presence must not make a stack
    // damageable. A junk own payload of either kind therefore
    // supplies nothing here; it also removes nothing, so the
    // prototype's component still counts unless a removal entry
    // takes it away, exactly as `carries_component` precedence
    // reads the remaining entries. It likewise does not shadow a
    // valid payload under another spelling of the same key: the
    // canonical spelling is authoritative only among valid
    // payloads, so a junk canonical DAMAGE/UNBREAKABLE beside a
    // valid bare one still supplies and removes nothing.
    // MAX_DAMAGE's payload is checked the same way for the cap
    // read below: a junk canonical cap (non-numeric, or outside
    // the codec's 1..=Integer.MAX_VALUE after truncation) beside
    // a valid bare one must not shadow it into no capacity, and
    // junk MAX_DAMAGE alone likewise supplies and removes
    // nothing, exactly as junk DAMAGE/UNBREAKABLE above: the
    // prototype's cap still counts unless a removal entry
    // takes it away. (It previously counted as the stack's own
    // set with a 0 cap, so a pickaxe carrying a junk cap read
    // undamageable while the same stack with a junk DAMAGE or
    // UNBREAKABLE kept its prototype cap.)
    // Modelled DAMAGE presence
    // (scalar `damage > 0`, `explicit_zero_damage`, or the
    // decoder's `damage_set` — read through `sets_component`
    // where no canonical entry in `other` could be supplying
    // that answer instead, since `damage_set` itself is
    // private to `item_data`) is unaffected by junk under a
    // bare/empty-namespace spelling; a junk canonical entry is
    // the exception, since the modelled flags beside it are
    // that payload's own decode (see `modelled_damage`).
    // `carries_component` precedence with no own set: a removal
    // entry beats the prototype, else the prototype decides.
    // One pass over the stack's own patch (this runs on the
    // wear/loot hot path through `item_max_durability`, where
    // the previous per-component closures rescanned `other`
    // up to seven times and the prototype's component list
    // three more): for each of MAX_DAMAGE / UNBREAKABLE /
    // DAMAGE (indices 0/1/2) record whether any spelling sets
    // it, whether a payload the component's codec could have
    // produced sets it (see above; junk-only spellings supply
    // and remove nothing), and whether a removal entry under
    // any spelling stands beside it. Spellings rank canonical
    // 0, bare 1, empty-namespace 2; only the cap read needs
    // the winning cap, so the lowest-ranked valid
    // MAX_DAMAGE cap is kept (first of its rank, as the
    // per-spelling scan found) as the value judged here:
    // the cap read below then answers it directly instead
    // of re-converting the payload a second time. The first
    // canonical DAMAGE entry's validity is kept too, for
    // `modelled_damage` below: it is judged once, here, so the
    // modelled read does not re-derive it a second time.
    let mut own_any = [false; 3];
    let mut own_valid = [false; 3];
    let mut own_removed = [false; 3];
    let mut cap_held: Option<(u8, u32)> = None;
    let mut canonical_damage: Option<bool> = None;
    if let Some(data) = stack.data() {
        for (key, value) in &data.other {
            let (removed, key) = match key.strip_prefix('!') {
                Some(rest) => (true, rest),
                None => (false, key.as_str()),
            };
            let (index, rank) = match key {
                "minecraft:max_damage" => (0, 0),
                "max_damage" => (0, 1),
                ":max_damage" => (0, 2),
                "minecraft:unbreakable" => (1, 0),
                "unbreakable" => (1, 1),
                ":unbreakable" => (1, 2),
                "minecraft:damage" => (2, 0),
                "damage" => (2, 1),
                ":damage" => (2, 2),
                _ => continue,
            };
            if removed {
                own_removed[index] = true;
                continue;
            }
            // A settled cap/DAMAGE cannot be unsettled by a later
            // duplicate, so its payload is not re-judged
            // (`component_int` per duplicate): a MAX_DAMAGE
            // spelling ranked no better than the valid cap already
            // held never replaces it (a better-ranked spelling
            // still can, and is not skipped), and once a valid
            // DAMAGE stands, `own_valid[2]` answers every DAMAGE
            // question before `canonical_damage`/modelled presence
            // is read, so a later DAMAGE payload's validity --
            // junk canonical included -- changes nothing. Both
            // shapes already set `own_any`/`own_valid` when they
            // settled; removals above and a later valid
            // UNBREAKABLE below still decide exactly as before.
            if (index == 0 && cap_held.is_some_and(|(held, _)| rank >= held))
                || (index == 2 && own_valid[2])
            {
                continue;
            }
            own_any[index] = true;
            // The judged cap value, set only by a valid
            // MAX_DAMAGE arm below and read only then.
            let mut judged_cap = 0u32;
            let valid = match (index, value) {
                // `Unit.CODEC`: a map is required, its
                // fields are ignored (see above).
                (1, horizon_core::nbt::Tag::Compound(_)) => true,
                (1, horizon_core::nbt::Tag::Byte(byte)) => *byte != 0,
                (1, _) => false,
                // Like a `Long` cap below, a `Long` damage is
                // judged on the long itself: `component_int`
                // wraps it through `Number.intValue`, so a
                // hugely negative damage read as a positive
                // component and a hugely positive one as junk.
                (2, horizon_core::nbt::Tag::Long(damage)) => *damage >= 0,
                (2, _) => crate::properties::component_int(value)
                    .is_some_and(|damage| damage >= 0),
                // `component_int` wraps a `Long` through
                // `Number.intValue`, so a huge positive cap
                // is judged on the long itself and kept
                // clamped to Horizon's int ceiling (a
                // fractional cap's `component_int` saturates
                // the same way), never on the wrapped int:
                // a huge own MAX_DAMAGE must not wrap
                // negative and read as no capacity in the
                // i32 Bedrock caller, while the same value
                // on the prototype clamps.
                (0, horizon_core::nbt::Tag::Long(cap)) => {
                    judged_cap = (*cap).clamp(0, i64::from(i32::MAX)) as u32;
                    *cap >= 1
                }
                (0, _) => match crate::properties::component_int(value) {
                    Some(cap) if cap >= 1 => {
                        judged_cap = cap as u32;
                        true
                    }
                    _ => false,
                },
                _ => unreachable!(),
            };
            if index == 2 && rank == 0 && canonical_damage.is_none() {
                canonical_damage = Some(valid);
            }
            if valid {
                // A valid own UNBREAKABLE vetoes damageability
                // outright: an own set beats a removal entry
                // beside it and junk beside it removes nothing,
                // so no later patch entry, modelled flag, or
                // prototype component can lift it — answer now
                // instead of finishing the scans below.
                if index == 1 {
                    return 0;
                }
                own_valid[index] = true;
                if index == 0 && cap_held.is_none_or(|(held, _)| rank < held) {
                    cap_held = Some((rank, judged_cap));
                }
            }
        }
    }
    // A removal entry with no valid own MAX_DAMAGE beside it
    // decides the answer on its own (`has` below can only
    // answer false for it: junk supplies nothing and modelled
    // presence is DAMAGE-only), so neither the modelled read
    // nor the prototype scan below belongs on this path.
    if !own_valid[0] && own_removed[0] {
        return 0;
    }
    // Modelled DAMAGE presence, read once so the shortcut,
    // the prototype scan, and the junk-payload / removal
    // branches below cannot drift apart. `sets_component`
    // also answers for a canonical entry in `other`, so it only
    // proves the modelled `damage_set` when no such entry exists
    // (a bare/empty-namespace entry does not feed it); without
    // this, a stack whose explicit zero was cleared after decode
    // (`damage_set` standing alone, as `carries_component` reads
    // it) lost its own DAMAGE to a removal entry here. The
    // explicit zero is likewise no modelled presence beside a
    // junk canonical DAMAGE entry: `set_other` transplants
    // `explicit_zero_damage`/`damage_set` from decoding that very
    // payload (a non-numeric or negative DAMAGE decodes to a
    // zero scalar with both flags set), so counting it made the
    // junk payload supply DAMAGE through the flags it left
    // behind. A junk entry under a bare/empty-namespace spelling
    // transplants nothing, so modelled presence beside it (and
    // the scalar) still counts.
    // Read lazily, and only where it can still change the
    // outcome: `sets_component` rescans `other` for the
    // canonical DAMAGE key the patch pass above already proved
    // absent (that branch only runs when `canonical_damage` is
    // None), so evaluating this eagerly paid a second full
    // patch scan on every stack carrying unrelated patch
    // entries — even when the prototype already supplied
    // DAMAGE, or MAX_DAMAGE absence / an UNBREAKABLE veto had
    // already decided the answer before `damageable` ever
    // asked for DAMAGE. The full read is therefore asked
    // only in the narrow shapes below where a true answer
    // skips work dearer than that rescan — the
    // DAMAGE-removal exit and the patch-alone shortcut
    // (each skipping the hash lookup and the prototype
    // scan) — and in the `has` branches, which ask the
    // prototype first, so a prototype DAMAGE entry (or a
    // veto found in the scan) answers before the rescan is
    // ever paid; the cached answer is reused across all of
    // them, so the rescan is paid at most once and only
    // where `damage_set` alone can still change the
    // outcome. The prototype scan's `damage_decided` asks
    // only the cheap half (scalar / explicit zero, no
    // rescan): asking the full read there paid the rescan
    // on every patched durable stack whose scalar and
    // explicit zero were both absent — a lore-only pickaxe
    // rescanned its patch only for the scan and `has` to
    // answer from the prototype anyway. A `damage_set`
    // standing alone no longer narrows that scan, but it
    // is still consulted by `has` exactly when the scan
    // found no prototype DAMAGE to answer with.
    let modelled_cheap = || {
        stack.damage > 0
            || stack.data().is_some_and(|d| {
                // The first canonical entry's validity was
                // judged in the patch pass above (a `Long`
                // on the long itself, never its wrapped int),
                // so a junk canonical entry negates the
                // explicit zero beside it without this read
                // re-deriving that judgement from the payload.
                d.explicit_zero_damage
                    && canonical_damage.is_none_or(|valid| valid)
            })
    };
    let modelled_cache = std::cell::Cell::new(None::<bool>);
    let modelled_damage = || {
        if let Some(modelled) = modelled_cache.get() {
            return modelled;
        }
        let modelled = modelled_cheap()
            || (canonical_damage.is_none()
                && stack
                    .data()
                    .is_some_and(|d| d.sets_component("minecraft:damage")));
        modelled_cache.set(Some(modelled));
        modelled
    };
    // A DAMAGE removal with no valid own DAMAGE beside it
    // decides the answer on its own, exactly as the
    // MAX_DAMAGE removal above does: `has` below can only
    // answer DAMAGE from modelled presence there (junk
    // supplies nothing, and the removal beats the
    // prototype's DAMAGE), so with no modelled presence
    // either, neither the prototype lookup nor its
    // component scan can lift the stack to damageable.
    // Modelled presence is asked only once that removal
    // already stands and no valid own entry decides, and
    // a true answer is cached for the shortcut and `has`
    // below, so no shape pays the `sets_component` rescan
    // twice for it.
    if own_removed[2] && !own_valid[2] && !modelled_damage() {
        return 0;
    }
    // Two shapes the patch alone decides, answered before the
    // id is parsed at all: an empty catalog (the catalog-free
    // production form reads an own MAX_DAMAGE/explicit-zero
    // stack back over one on every call, with no UNBREAKABLE
    // removal to take the second shape), and a valid own
    // MAX_DAMAGE and DAMAGE beside an UNBREAKABLE removal.
    // Neither can be lifted or vetoed by a prototype — there
    // is none, or the removal takes its veto away while a
    // valid own UNBREAKABLE already returned in the patch
    // pass and junk beside the removal vetoes nothing — so
    // `damageable` there is exactly DAMAGE presence (own, or
    // modelled scalar/explicit-zero/`damage_set`, with the
    // junk-canonical negation inside `modelled_damage`)
    // beside the own cap, and no own cap over an empty
    // catalog is no capacity at all. Both shapes previously
    // still paid the parse's per-byte validation below (the
    // empty catalog then answered the lookup on its length
    // check, the shortcut skipped it), for an absent check
    // the spellings enumerated here answer exactly:
    // `borrowed_parse_parts` reports (`minecraft`,
    // `""`/`air`/`cave_air`/`void_air`) for precisely those
    // spellings (bare, `:path`, and canonical; `""` alone for
    // the empty path), and it refuses every trailing-`:` id,
    // so a trailing colon that is the id's only colon is the
    // absent empty path whatever namespace precedes it (`:`,
    // `minecraft:`, a foreign `test:`), while a second colon
    // (`a:b:`) is merely an invalid path whose own patch
    // still counts. The enumeration is length-gated and paid
    // only inside this branch, so the lookup path below is
    // unchanged; asking `modelled_damage` in the branch
    // condition is what lets the `damage_set` shape take it
    // too, asked only once an own cap and the removal already
    // stand and no valid own DAMAGE entry decides (and
    // cached for `has` when it answers false and the lookup
    // runs after all). `ends_with` reads the last byte only,
    // and the earlier-colon scan runs only for an id ending
    // in `:`.
    if items.items.is_empty()
        || (own_valid[0] && own_removed[1] && (own_valid[2] || modelled_damage()))
    {
        let Some((_, cap)) = cap_held else {
            return 0;
        };
        let absent = (matches!(stack.item.len(), 0 | 3 | 4 | 8 | 9 | 13 | 18)
            && matches!(
                &*stack.item,
                "" | "air"
                    | ":air"
                    | "minecraft:air"
                    | "cave_air"
                    | ":cave_air"
                    | "minecraft:cave_air"
                    | "void_air"
                    | ":void_air"
                    | "minecraft:void_air"
            ))
            || (stack.item.ends_with(':')
                && !stack.item[..stack.item.len() - 1].contains(':'));
        if absent || !(own_valid[2] || modelled_damage()) {
            return 0;
        }
        return cap;
    }
    // No `split_once(':')` beside the parse: the parse already
    // visited every byte to find and validate the colon, so
    // splitting first rescanned the id up to that colon — the
    // whole id for a bare spelling, which Bedrock stacks carry
    // routinely — only to re-derive what `parsed` reports.
    // The bare/canonical spelling distinction the lookup
    // needs is read there, deferred with it (below), and the
    // empty-path check needs no split either.
    let parsed =
        horizon_core::identifier::Identifier::borrowed_parse_parts(&stack.item);
    // `borrowed_parse_parts` refuses a trailing `:` (it leaves it
    // in the path), so the empty-path spellings it cannot report
    // — `:`, `minecraft:`, and equally a foreign `test:` — are
    // recognised on the refusal alone: a trailing colon that is
    // the id's only colon is an empty path whatever namespace
    // precedes it, never a real item whose own patch could
    // grant it a capacity, while a second colon (`a:b:`) is
    // merely an invalid path whose own patch still counts.
    // `ends_with` reads the last byte only, and the
    // earlier-colon scan runs only for an id ending in `:`.
    let absent = matches!(
        parsed,
        Some(("minecraft", "" | "air" | "cave_air" | "void_air"))
    ) || (parsed.is_none()
        && stack.item.ends_with(':')
        && !stack.item[..stack.item.len() - 1].contains(':'));
    if absent {
        return 0;
    }
    // Every shape reaching here resolves the prototype: the
    // patch-decided exits and the patch-alone/empty-catalog
    // branch above already answered the stacks that must not
    // pay the id parse, the hash lookup, nor the bare-id
    // canonical key assembly at all.
    // Direct map reads, not `Items::get`: that wrapper
    // re-normalizes on a miss (allocating the normalized id)
    // and its bare fallback re-tries the canonical key this
    // lookup already missed, while every spelling resolved
    // here is already canonical, bare-fallback, or
    // foreign-exact — so the map answers identically with no
    // allocation and no second hash on the wear/loot path.
    // The bare spelling's canonical key is assembled in a
    // stack buffer for that reason: `format!` heap-allocated
    // it on every bare-id call, which Bedrock stacks carry
    // routinely. Its namespace is the default `minecraft`
    // by the parse above, so the prefix is a constant copy
    // and only the bare path itself is copied from the id.
    // Only an id too long for the buffer (no real item id
    // is) falls back to the allocating form. Which spelling
    // the stack carried is read here, not by a split before
    // the patch pass: under the default namespace the only
    // spellings are bare (the path alone), `:path` (one byte
    // longer), and canonical `minecraft:path` (ten bytes
    // longer), and every non-canonical one has the parsed
    // path itself as its bare form. The parse has already
    // validated the namespace, so the id's length against
    // the path's answers which spelling it is — no prefix
    // memcmp re-reading the `minecraft:` bytes the parse
    // just validated on every canonical stack, and the
    // check is paid only when the lookup actually runs,
    // and only under the default namespace.
    let lookup_prototype = || {
        parsed.and_then(|(namespace, path)| {
            if namespace != "minecraft" {
                items.items.get(&*stack.item)
            } else if stack.item.len() == path.len() + "minecraft:".len() {
                items
                    .items
                    .get(&*stack.item)
                    .or_else(|| items.items.get(path))
            } else {
                let mut key = [0u8; 128];
                let len = "minecraft:".len() + path.len();
                if len <= key.len() {
                    key[.."minecraft:".len()].copy_from_slice(b"minecraft:");
                    key["minecraft:".len()..len].copy_from_slice(path.as_bytes());
                    // The prefix is ASCII and the bare path came
                    // from the stack's own `&str` id, split at an
                    // ASCII boundary, so the assembled key is
                    // valid UTF-8.
                    let key = std::str::from_utf8(&key[..len]).unwrap_or("");
                    items.items.get(key).or_else(|| items.items.get(path))
                } else {
                    items
                        .items
                        .get(format!("minecraft:{path}").as_str())
                        .or_else(|| items.items.get(path))
                }
            }
        })
    };
    // The patch-alone and empty-catalog shapes already
    // returned above, so every shape reaching here resolves
    // the prototype exactly as before: beside a junk
    // canonical DAMAGE entry the modelled flags answer false
    // and the prototype's DAMAGE can still decide, so the
    // lookup must happen.
    let info = lookup_prototype();
    // No cap source, no capacity: the cap read at the end
    // answers the own valid MAX_DAMAGE payload or the
    // prototype's `max_damage` field, and nothing else — a
    // prototype merely declaring the MAX_DAMAGE component
    // with a zero field already read 0 there. So when
    // neither source holds a cap, DAMAGE/UNBREAKABLE
    // presence cannot lift the answer, and the prototype
    // component scan below does not belong on this path
    // (with no own cap the branch above short-circuits before
    // asking the modelled read, which only the
    // DAMAGE-removal exit above may already have asked).
    // That is the common inventory/
    // loot scan shape (every non-durable stack, and every
    // unknown id carrying patch entries), which previously
    // paid both scans only to return the zero cap.
    if cap_held.is_none() && info.is_none_or(|info| info.max_damage == 0) {
        return 0;
    }
    // A prototype component id is an `Identifier` too: the bare
    // and empty-namespace spellings in its component list name
    // the same component as the canonical key, exactly as the
    // stack's own patch spellings above do. Reading only the
    // canonical spelling made a prototype declaring bare
    // `max_damage`/`damage` undamageable and a bare
    // `unbreakable` veto nothing, whenever the catalog was built
    // without the loader's key normalization (a hand-built
    // `ItemInfo`, or the defaults binder unioning a bare custom
    // component name into the list). The prototype's cached
    // fields are presence proof of the same kind: the defaults
    // binder's projection (`catalog_prototype`) binds
    // `minecraft:max_damage` from `info.max_damage > 0` and
    // `minecraft:damage` from a nonzero cached `info.damage`
    // even when the component list lacks the entry, so a
    // catalog that binder has not run over (or a hand-built
    // prototype carrying only the fields) must not read
    // undamageable here while the bound catalog reads
    // damageable. A zero cached damage proves nothing (it is
    // the loader default, and MAX_DAMAGE alone does not supply
    // DAMAGE, above), and a negative one is a payload the
    // NON_NEGATIVE_INT codec would not have produced, so it
    // supplies nothing, exactly as a junk own DAMAGE payload —
    // including through the component entry beside it: the
    // retained field is that entry's payload, so a negative
    // field negates the entry the loader kept for it (the
    // catalog-JSON shape, which previously read damageable
    // through the entry while the same junk payload on the
    // stack supplied nothing). Own/modelled DAMAGE still
    // supplies the component beside it, and a prototype
    // UNBREAKABLE beside it still vetoes, so the scan below
    // only stops counting the DAMAGE entry itself.
    // Removal entries still beat a field-proved prototype:
    // they are read before this in `has`, and the junk-payload
    // branch gates on them too. The scan below answers only
    // DAMAGE presence and the UNBREAKABLE veto: MAX_DAMAGE
    // presence is already decided by the cap source that
    // reached here (a valid own cap, or `info.max_damage > 0`
    // — with neither, the cap-source exit above returned, and
    // a MAX_DAMAGE removal with no valid own cap returned
    // earlier still), so a prototype MAX_DAMAGE entry cannot
    // change `has` and is not matched at all. A prototype
    // UNBREAKABLE entry likewise needs no presence bit: with
    // no removal beside it it vetoes outright, and with one
    // `has` answers UNBREAKABLE false either way.
    let mut prototype_has = [false; 3];
    if let Some(info) = info {
        prototype_has[0] = info.max_damage > 0;
        prototype_has[2] = info.damage > 0;
        // A negative cached DAMAGE negates its component entry
        // too (see above); a zero field beside the entry is the
        // loader's explicit-zero shape and still counts.
        let prototype_damage_counts = info.damage >= 0;
        // DAMAGE is already decided without the list when
        // cheap modelled presence (scalar or explicit zero,
        // with the junk-canonical negation inside
        // `modelled_cheap`) supplies it, when a valid own
        // payload or the cached field supplies it, or when a
        // DAMAGE removal stands with no valid own payload
        // beside it (that removal already asked the full
        // modelled read at its exit above, so reaching here
        // means modelled presence supplies DAMAGE): then
        // `has` answers DAMAGE without a prototype DAMAGE
        // entry deciding anything. `modelled_cheap` is the
        // last disjunct and never rescans the patch; a
        // `damage_set` standing alone is left for `has` to
        // probe only if this scan finds no prototype DAMAGE
        // (see `modelled_damage`). Each branch
        // below therefore matches only the entries that can
        // still change the decision, instead of rescanning
        // every trailing component against all three
        // components' spellings: with UNBREAKABLE removed
        // only a DAMAGE entry matters (and none at all when
        // DAMAGE is decided, so the scan is skipped whole);
        // with DAMAGE decided and no removal only the veto
        // matters; otherwise both matter, but once DAMAGE is
        // found the remaining entries are read for the veto
        // alone. A prototype UNBREAKABLE with no removal
        // beside it vetoes outright in either veto branch (a
        // valid own one already returned in the patch pass,
        // and junk removes nothing).
        let damage_decided =
            own_valid[2] || prototype_has[2] || own_removed[2] || modelled_cheap();
        if own_removed[1] {
            if !damage_decided && prototype_damage_counts {
                for component in &info.components {
                    if matches!(
                        component.as_str(),
                        "minecraft:damage" | "damage" | ":damage"
                    ) {
                        prototype_has[2] = true;
                        break;
                    }
                }
            }
        } else if damage_decided {
            for component in &info.components {
                if matches!(
                    component.as_str(),
                    "minecraft:unbreakable" | "unbreakable" | ":unbreakable"
                ) {
                    return 0;
                }
            }
        } else {
            let mut components = info.components.iter();
            for component in &mut components {
                match component.as_str() {
                    "minecraft:unbreakable" | "unbreakable" | ":unbreakable" => {
                        return 0;
                    }
                    // A negated entry (negative cached field,
                    // above) is skipped, not a break: a later
                    // UNBREAKABLE entry must still veto a
                    // `damage_set`-only stack `has` would
                    // otherwise lift.
                    "minecraft:damage" | "damage" | ":damage"
                        if prototype_damage_counts =>
                    {
                        prototype_has[2] = true;
                        break;
                    }
                    _ => {}
                }
            }
            if prototype_has[2] {
                for component in components {
                    if matches!(
                        component.as_str(),
                        "minecraft:unbreakable" | "unbreakable" | ":unbreakable"
                    ) {
                        return 0;
                    }
                }
            }
        }
    }
    let has = |id: &str| {
        // `damageable` asks exactly three ids, of distinct
        // lengths (`minecraft:max_damage` 20,
        // `minecraft:unbreakable` 21, `minecraft:damage` 16),
        // so dispatch on the length alone instead of
        // memcmp-ing the two longer spellings on every
        // wear/loot call; the assert keeps a future fourth
        // question from silently landing on DAMAGE.
        debug_assert!(matches!(
            id,
            "minecraft:max_damage" | "minecraft:unbreakable" | "minecraft:damage"
        ));
        let index = match id.len() {
            20 => 0,
            21 => 1,
            _ => 2,
        };
        // A valid payload under any spelling is the stack's
        // own set, beating a removal entry beside it.
        if own_valid[index] {
            return true;
        }
        // Junk-only payloads supply/remove nothing (modelled
        // DAMAGE beside junk DAMAGE still counts as the
        // stack's own set), so the prototype decides unless
        // a removal entry takes it away.
        if own_any[index] {
            return (!own_removed[index] && prototype_has[index])
                || (index == 2 && modelled_damage());
        }
        // A removal under any spelling with no own set beats
        // the prototype, but never modelled DAMAGE presence
        // (the scalar/explicit zero/`damage_set` is the
        // stack's own set, as `carries_component` reads it).
        if own_removed[index] {
            return index == 2 && modelled_damage();
        }
        // No own set and no removal: `carries_component`
        // would answer modelled DAMAGE presence or the
        // prototype's canonical spelling here, both already
        // read above (`modelled_damage` through
        // `sets_component`, the canonical spelling inside
        // `prototype_has`), so no second scan belongs here.
        prototype_has[index] || (index == 2 && modelled_damage())
    };
    if !crate::properties::damageable(has) {
        return 0;
    }
    // A valid cap under any spelling wins over a junk one under
    // a higher-ranked spelling, and junk-only spellings supply
    // and remove nothing (as for DAMAGE/UNBREAKABLE above), so
    // the prototype's cap is the fallback; a removal entry
    // already made the stack undamageable above when no valid
    // own cap stood beside it. The own cap was judged (and a
    // `Long` clamped) in the patch pass, so it is answered
    // as held, with no second conversion of its payload.
    match cap_held {
        Some((_, cap)) => cap,
        // Horizon's MAX_DAMAGE is an int (`getMaxDamage`
        // returns `int`, codec range 1..=Integer.MAX_VALUE)
        // and the Bedrock production caller
        // (`items::item_max_durability`) reads this cap back
        // as i32: a catalog prototype above i32::MAX (the
        // JSON loader keeps it in a u32) must clamp, not
        // wrap negative there and read as undamageable.
        None => info.map_or(0, |info| info.max_damage.min(i32::MAX as u32)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::item_data::{command_components, decode_components, encode_components_with_items};
    use crate::item_nbt::{item_from_nbt, item_to_nbt};
    use horizon_core::nbt::Tag;
    use horizon_world::loot::PackOverlay;
    use std::fs;

    /// A normally non-durable item type becomes damageable when the stack
    /// supplies DAMAGE as well: `ItemStack.isDamageableItem` asks for the
    /// component, not for the prototype's durability. A removal entry
    /// beside the stack's own set does not take that away (own set beats
    /// removal, as `carries_component` reads it), while a removal with
    /// no own set takes away the prototype's component. An explicit
    /// zero DAMAGE survives saving.
    #[test]
    fn a_non_durable_stack_can_carry_its_own_durability() {
        let root = std::env::temp_dir().join(format!("horizon-durability-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("data/minecraft/loot_table")).unwrap();
        fs::write(
            root.join("items.json"),
            r#"{"minecraft:stick":{},"minecraft:diamond_pickaxe":{"minecraft:max_damage":1561,"minecraft:damage":0},"diamond_pickaxe":{"minecraft:max_damage":20,"minecraft:damage":0},"bare_only":{"minecraft:max_damage":20,"minecraft:damage":0},"minecraft:Diamond_Pickaxe":{"minecraft:max_damage":20,"minecraft:damage":0},"test:max_only":{"minecraft:max_damage":20},"test:damaged":{"minecraft:max_damage":20,"minecraft:damage":3},"test:unbreakable":{"minecraft:max_damage":20,"minecraft:damage":0,"minecraft:unbreakable":{}},"test:zero_max":{"minecraft:max_damage":0,"minecraft:damage":0},"test:":{"minecraft:max_damage":20,"minecraft:damage":0},":":{"minecraft:max_damage":20,"minecraft:damage":0},":colon_only":{"minecraft:max_damage":20,"minecraft:damage":0},"test:huge_max":{"minecraft:max_damage":3000000000,"minecraft:damage":0},"minecraft:cave_air":{"minecraft:max_damage":20,"minecraft:damage":0},"minecraft:void_air":{"minecraft:max_damage":20,"minecraft:damage":0},"minecraft:":{"minecraft:max_damage":20,"minecraft:damage":0}}"#,
        )
        .unwrap();
        let defaults = horizon_world::item_defaults::read(&root).unwrap();
        let mut items = Items::catalog(&root, &PackOverlay::NONE, &defaults).unwrap();
        let mut stick = ItemStack::new("minecraft:stick", 1);
        // `set_other` is latest-wins (a removal supersedes the
        // value beside it, a value supersedes its removal, and
        // a canonical removal clears the modelled DAMAGE
        // flags), so it cannot build the corrupt patch where
        // an own set and its removal coexist in `other` — the
        // shape the precedence assertions below read. Push
        // those entries directly instead.
        let push_entry = |stack: &mut ItemStack, key: &str, value: Tag| {
            stack.data_mut().other.push((key.to_owned(), value));
        };
        let push_removal = |stack: &mut ItemStack, key: &str| {
            push_entry(stack, key, Tag::Compound(Default::default()));
        };

        let durable = command_components(
            r#"[tool={rules:[{blocks:"stone",speed:7.0f,correct_for_drops:true}],damage_per_block:3},max_damage=20,damage=0]"#,
        )
        .unwrap();
        (stick.damage, stick.extra) = decode_components(Some(&durable));
        assert_eq!(stack_max_damage(&items, &stick), 20);
        assert_eq!(items.mining_damage_capacity(&stick), 20);
        let restored = item_from_nbt(&item_to_nbt(&stick)).unwrap();
        assert_eq!(
            stack_max_damage(&items, &restored),
            20,
            "the explicit zero DAMAGE survives saving"
        );
        // Own set beats a removal entry for the same component: the
        // stick sets both MAX_DAMAGE and DAMAGE itself, so neither
        // `!minecraft:damage` nor `!minecraft:max_damage` beside them
        // makes it undamageable again.
        for patch in [",!minecraft:damage", ",!minecraft:max_damage", ""] {
            let components = command_components(&format!(
                r#"[tool={{rules:[],damage_per_block:3}},max_damage=20,damage=0{patch}]"#
            ))
            .unwrap();
            (stick.damage, stick.extra) = decode_components(Some(&components));
            assert_eq!(stack_max_damage(&items, &stick), 20, "{patch:?}");
        }

        // Removal beats the prototype: the pickaxe sets neither
        // component itself, so removing either prototype component
        // makes it undamageable.
        for patch in ["[!minecraft:damage]", "[!minecraft:max_damage]"] {
            let components = command_components(patch).unwrap();
            let mut removed = ItemStack::new("minecraft:diamond_pickaxe", 1);
            (removed.damage, removed.extra) = decode_components(Some(&components));
            assert_eq!(stack_max_damage(&items, &removed), 0, "{patch:?}");
        }
        // ...but an own set on that same pickaxe beats the removal:
        // own MAX_DAMAGE beside `!minecraft:max_damage` is the cap,
        // and own DAMAGE beside `!minecraft:damage` keeps the
        // prototype's cap.
        for (patch, wanted) in [
            ("[max_damage=20,!minecraft:max_damage]", 20),
            ("[damage=0,!minecraft:damage]", 1561),
        ] {
            let components = command_components(patch).unwrap();
            let mut own = ItemStack::new("minecraft:diamond_pickaxe", 1);
            (own.damage, own.extra) = decode_components(Some(&components));
            assert_eq!(stack_max_damage(&items, &own), wanted, "{patch:?}");
        }

        // Saved against the prototype, the stick keeps its zero DAMAGE, while a durable
        // items explicit zero equals its prototypes DAMAGE and is dropped (`fromPatch`).
        let zero = command_components("[max_damage=20,damage=0]").unwrap();
        (stick.damage, stick.extra) = decode_components(Some(&zero));
        let saved = encode_components_with_items(&stick, &items).unwrap();
        assert_eq!(saved.get("minecraft:damage"), Some(&Tag::Int(0)));
        let mut pickaxe = ItemStack::new("minecraft:diamond_pickaxe", 1);
        (pickaxe.damage, pickaxe.extra) = decode_components(Some(&zero));
        let saved = encode_components_with_items(&pickaxe, &items).unwrap();
        assert_eq!(saved.get("minecraft:damage"), None);
        assert_eq!(saved.get("minecraft:max_damage"), Some(&Tag::Int(20)));
        assert_eq!(stack_max_damage(&items, &pickaxe), 20);
        // Neither prototype's DAMAGE is 0, so the explicit zero is the stack's own.
        for id in ["test:max_only", "test:damaged"] {
            let mut stack = ItemStack::new(id, 1);
            (stack.damage, stack.extra) = decode_components(Some(&zero));
            let saved = encode_components_with_items(&stack, &items).unwrap();
            assert_eq!(saved.get("minecraft:damage"), Some(&Tag::Int(0)), "{id}");
        }

        // MAX_DAMAGE alone does not supply DAMAGE.
        let only = command_components("[max_damage=20]").unwrap();
        (stick.damage, stick.extra) = decode_components(Some(&only));
        assert_eq!(stack_max_damage(&items, &stick), 0);

        // Nor does a prototype's MAX_DAMAGE: `test:max_only` has no
        // DAMAGE component, while `test:damaged` carries both.
        assert_eq!(
            stack_max_damage(&items, &ItemStack::new("test:max_only", 1)),
            0
        );
        assert_eq!(
            stack_max_damage(&items, &ItemStack::new("test:damaged", 1)),
            20
        );

        // The scalar alone is DAMAGE presence too (`carries_component`
        // reads `damage > 0` as the component): a worn max-only
        // prototype, and a worn stick carrying its own MAX_DAMAGE,
        // both keep their cap with no DAMAGE entry anywhere.
        let mut worn = ItemStack::new("test:max_only", 1);
        worn.damage = 3;
        assert_eq!(stack_max_damage(&items, &worn), 20);
        let mut worn_stick = ItemStack::new("minecraft:stick", 1);
        worn_stick.damage = 3;
        worn_stick
            .data_mut()
            .set_other("minecraft:max_damage", Some(Tag::Int(20)));
        assert_eq!(stack_max_damage(&items, &worn_stick), 20);

        // A loot-set DAMAGE lives in `other`, not the scalar: it still
        // makes a non-durable stack with MAX_DAMAGE damageable.
        let mut looted = ItemStack::new("minecraft:stick", 1);
        looted
            .data_mut()
            .set_loot_component("minecraft:max_damage", &Some(Tag::Int(20)));
        looted
            .data_mut()
            .set_loot_component("minecraft:damage", &Some(Tag::Int(3)));
        assert_eq!(stack_max_damage(&items, &looted), 20);
        // Those loot-set own components likewise beat removal entries.
        push_removal(&mut looted, "!minecraft:damage");
        push_removal(&mut looted, "!minecraft:max_damage");
        assert_eq!(stack_max_damage(&items, &looted), 20);

        // UNBREAKABLE vetoes damageability wherever it effectively
        // sits: on the prototype, or set by the stack itself. A
        // removal entry takes away only the prototype's, never the
        // stack's own (own set beats removal, as above).
        assert_eq!(
            stack_max_damage(&items, &ItemStack::new("test:unbreakable", 1)),
            0,
            "prototype UNBREAKABLE"
        );
        let components = command_components("[!minecraft:unbreakable]").unwrap();
        let mut freed = ItemStack::new("test:unbreakable", 1);
        (freed.damage, freed.extra) = decode_components(Some(&components));
        assert_eq!(
            stack_max_damage(&items, &freed),
            20,
            "removing the prototype UNBREAKABLE restores the cap"
        );
        push_entry(
            &mut freed,
            "minecraft:unbreakable",
            Tag::Compound(Default::default()),
        );
        assert_eq!(
            stack_max_damage(&items, &freed),
            0,
            "own UNBREAKABLE beats its removal entry"
        );
        let mut pickaxe = ItemStack::new("minecraft:diamond_pickaxe", 1);
        pickaxe.data_mut().set_other(
            "minecraft:unbreakable",
            Some(Tag::Compound(Default::default())),
        );
        assert_eq!(
            stack_max_damage(&items, &pickaxe),
            0,
            "own UNBREAKABLE on a normally durable stack"
        );

        // A junk UNBREAKABLE payload is no component the codec
        // would have produced (the patch decoder does not validate
        // it), so it vetoes nothing, while Bedrock's nonzero-byte
        // shape vetoes like Java's compound. Junk also
        // removes nothing: the prototype veto below stands until
        // a removal entry takes it away.
        for junk in [Tag::Byte(0), Tag::String("yes".into())] {
            let mut stack = ItemStack::new("minecraft:diamond_pickaxe", 1);
            stack
                .data_mut()
                .set_other("minecraft:unbreakable", Some(junk.clone()));
            assert_eq!(stack_max_damage(&items, &stack), 1561, "{junk:?}");
            let mut vetoed = ItemStack::new("test:unbreakable", 1);
            vetoed
                .data_mut()
                .set_other("minecraft:unbreakable", Some(junk.clone()));
            assert_eq!(stack_max_damage(&items, &vetoed), 0, "{junk:?}");
            push_removal(&mut vetoed, "!minecraft:unbreakable");
            assert_eq!(stack_max_damage(&items, &vetoed), 20, "{junk:?}");
        }
        let mut bedrock_unbreakable = ItemStack::new("minecraft:diamond_pickaxe", 1);
        bedrock_unbreakable
            .data_mut()
            .set_other("minecraft:unbreakable", Some(Tag::Byte(1)));
        assert_eq!(stack_max_damage(&items, &bedrock_unbreakable), 0);
        // `Unit.CODEC` ignores a map's fields, so a non-empty
        // compound — the pre-tooltip-display
        // `{show_in_tooltip:…}` shape included — vetoes exactly
        // like the empty compound; it is not junk.
        let mut legacy_unbreakable = ItemStack::new("minecraft:diamond_pickaxe", 1);
        legacy_unbreakable.data_mut().set_other(
            "minecraft:unbreakable",
            Some(Tag::compound([("show_in_tooltip", Tag::Byte(0))])),
        );
        assert_eq!(stack_max_damage(&items, &legacy_unbreakable), 0);

        // A junk DAMAGE payload in `other` is likewise no
        // component the codec produced (non-numeric, or negative
        // after `Number.intValue`): it makes nothing damageable,
        // removes nothing (the pickaxe prototype's DAMAGE still
        // counts until a removal entry takes it away). The
        // modelled flags `set_other` transplants from decoding
        // the junk payload itself are no presence either; the
        // scalar, and an explicit zero once the junk entry is
        // gone, still count.
        for junk in [
            Tag::String("yes".into()),
            Tag::Int(-5),
            Tag::Compound(Default::default()),
        ] {
            let mut stack = ItemStack::new("minecraft:stick", 1);
            stack
                .data_mut()
                .set_other("minecraft:max_damage", Some(Tag::Int(20)));
            stack
                .data_mut()
                .set_other("minecraft:damage", Some(junk.clone()));
            assert_eq!(stack_max_damage(&items, &stack), 0, "{junk:?}");
            // `set_other` already transplanted the junk decode's
            // explicit zero; it counts only once the junk entry
            // it came from is gone.
            stack
                .data_mut()
                .other
                .retain(|(key, _)| key != "minecraft:damage");
            stack.data_mut().explicit_zero_damage = true;
            assert_eq!(stack_max_damage(&items, &stack), 20, "{junk:?}");
            let mut worn = ItemStack::new("minecraft:stick", 1);
            worn.damage = 3;
            worn.data_mut()
                .set_other("minecraft:max_damage", Some(Tag::Int(20)));
            worn.data_mut()
                .set_other("minecraft:damage", Some(junk.clone()));
            assert_eq!(stack_max_damage(&items, &worn), 20, "{junk:?}");
            let mut pickaxe = ItemStack::new("minecraft:diamond_pickaxe", 1);
            pickaxe
                .data_mut()
                .set_other("minecraft:damage", Some(junk.clone()));
            assert_eq!(stack_max_damage(&items, &pickaxe), 1561, "{junk:?}");
            push_removal(&mut pickaxe, "!minecraft:damage");
            assert_eq!(stack_max_damage(&items, &pickaxe), 0, "{junk:?}");
        }

        // A `Long` DAMAGE is judged on the long itself, like a
        // `Long` MAX_DAMAGE below: wrapping it through
        // `Number.intValue` made a hugely negative damage a
        // positive component (damageable) and a hugely positive
        // one junk (undamageable). The explicit zero beside the
        // junk canonical entry supplies nothing either.
        for (damage, wanted) in [
            (Tag::Long(-3_000_000_000), 0),
            (Tag::Long(3_000_000_000), 20),
        ] {
            let mut stack = ItemStack::new("minecraft:stick", 1);
            stack
                .data_mut()
                .set_other("minecraft:max_damage", Some(Tag::Int(20)));
            stack
                .data_mut()
                .set_other("minecraft:damage", Some(damage.clone()));
            stack.data_mut().explicit_zero_damage = true;
            assert_eq!(stack_max_damage(&items, &stack), wanted, "{damage:?}");
        }

        // Bedrock bare ids read in the default namespace
        // (`Identifier.parse`): the bare pickaxe finds the
        // canonical prototype (1561), not the bare-keyed catalog
        // entry beside it (20), as does the `:path` form. The
        // bare entry is only the fallback when no canonical
        // prototype exists (`bare_only`), a bare unknown id stays
        // undamageable, and an id `Identifier` refuses reads no
        // prototype even when the catalog keys that spelling.
        for id in ["diamond_pickaxe", ":diamond_pickaxe"] {
            assert_eq!(
                stack_max_damage(&items, &ItemStack::new(id, 1)),
                1561,
                "{id}"
            );
        }
        // The bare fallback is keyed by the path alone, so the
        // `:path` spelling reaches the same bare entry when no
        // canonical prototype exists.
        for id in ["bare_only", ":bare_only"] {
            assert_eq!(stack_max_damage(&items, &ItemStack::new(id, 1)), 20, "{id}");
        }
        // The canonical spelling names that same bare-keyed
        // prototype when no canonical entry exists, while a
        // foreign namespace never reaches the bare entry.
        assert_eq!(
            stack_max_damage(&items, &ItemStack::new("minecraft:bare_only", 1)),
            20
        );
        assert_eq!(
            stack_max_damage(&items, &ItemStack::new("test:bare_only", 1)),
            0
        );
        // A trailing `:` is no identifier (`Identifier.parse`
        // leaves it in the path and refuses it): no prototype is
        // read even though the catalog keys both spellings.
        for id in ["test:", ":"] {
            assert_eq!(stack_max_damage(&items, &ItemStack::new(id, 1)), 0, "{id}");
        }
        // A catalog entry keyed by the `:path` spelling itself is
        // no prototype: only the canonical id, then the bare path,
        // resolve.
        assert_eq!(
            stack_max_damage(&items, &ItemStack::new(":colon_only", 1)),
            0
        );
        // A prototype cap above i32::MAX clamps to Horizon's int
        // ceiling instead of wrapping negative in i32 callers.
        assert_eq!(
            stack_max_damage(&items, &ItemStack::new("test:huge_max", 1)),
            i32::MAX as u32
        );
        assert_eq!(
            stack_max_damage(&items, &ItemStack::new("no_such_item", 1)),
            0
        );
        assert_eq!(
            stack_max_damage(&items, &ItemStack::new("Diamond_Pickaxe", 1)),
            0
        );

        // An empty stack has no capacity whatever components it
        // carries (`ItemStack.isEmpty`: air, or count reached 0),
        // and neither do Bedrock's absent spellings — the
        // `minecraft` cave/void air variants and an empty path —
        // even though the catalog keys durable prototypes for
        // them and each stack below carries its own patch too.
        for mut empty in [
            ItemStack::new("minecraft:air", 1),
            ItemStack::new("air", 1),
            ItemStack::new(":air", 1),
            ItemStack::new("minecraft:cave_air", 1),
            ItemStack::new("cave_air", 1),
            ItemStack::new(":void_air", 1),
            ItemStack::new("minecraft:void_air", 1),
            ItemStack::new("", 1),
            ItemStack::new(":", 1),
            ItemStack::new("minecraft:", 1),
            // A foreign namespace's empty path is absent too:
            // the catalog keys a durable `test:` prototype and
            // the stack carries its own patch, yet neither
            // grants a capacity (unlike `test:air` below).
            ItemStack::new("test:", 1),
            ItemStack::new("minecraft:diamond_pickaxe", 0),
        ] {
            empty.data_mut().explicit_zero_damage = true;
            empty
                .data_mut()
                .set_other("minecraft:max_damage", Some(Tag::Int(20)));
            assert_eq!(stack_max_damage(&items, &empty), 0, "{}", empty.item);
        }
        // The durable catalog prototypes keyed by those absent
        // spellings are not read either.
        for id in ["minecraft:cave_air", "minecraft:void_air", ""] {
            assert_eq!(stack_max_damage(&items, &ItemStack::new(id, 1)), 0, "{id}");
        }
        // The patch pass runs before the id is parsed (see
        // there), so the absent check must still stand before
        // the patch-alone shortcut: an absent spelling carrying
        // its own MAX_DAMAGE/DAMAGE beside an UNBREAKABLE
        // removal — the exact shortcut shape — answers 0, never
        // the own cap, while a foreign namespace's `cave_air`
        // in that same shape is a real item and keeps it. The
        // patch-decided exits before the parse likewise answer
        // 0 on absent/invalid ids exactly as on real ones.
        for id in ["minecraft:cave_air", "cave_air", "minecraft:", "test:"] {
            let mut absent_shortcut = ItemStack::new(id, 1);
            push_entry(&mut absent_shortcut, "minecraft:max_damage", Tag::Int(20));
            push_entry(&mut absent_shortcut, "minecraft:damage", Tag::Int(0));
            push_removal(&mut absent_shortcut, "!minecraft:unbreakable");
            assert_eq!(stack_max_damage(&items, &absent_shortcut), 0, "{id}");
        }
        let mut foreign_shortcut = ItemStack::new("test:cave_air", 1);
        push_entry(&mut foreign_shortcut, "minecraft:max_damage", Tag::Int(20));
        push_entry(&mut foreign_shortcut, "minecraft:damage", Tag::Int(0));
        push_removal(&mut foreign_shortcut, "!minecraft:unbreakable");
        assert_eq!(stack_max_damage(&items, &foreign_shortcut), 20);
        for (id, key, value) in [
            (
                "minecraft:cave_air",
                "minecraft:unbreakable",
                Tag::Compound(Default::default()),
            ),
            (
                "test:",
                "!minecraft:max_damage",
                Tag::Compound(Default::default()),
            ),
            (
                "Diamond:",
                "!minecraft:damage",
                Tag::Compound(Default::default()),
            ),
        ] {
            let mut decided = ItemStack::new(id, 1);
            push_entry(&mut decided, key, value);
            assert_eq!(stack_max_damage(&items, &decided), 0, "{id} {key}");
        }

        // A stack MAX_DAMAGE of 0 or below is outside the codec's
        // range, so it is junk that supplies nothing; the stick's
        // prototype has no cap to fall back to, so there is no
        // capacity (the Bedrock adapter only patches a positive
        // cap beside its explicit-zero DAMAGE).
        for cap in [0, -5] {
            let mut stack = ItemStack::new("minecraft:stick", 1);
            stack.data_mut().explicit_zero_damage = true;
            stack
                .data_mut()
                .set_other("minecraft:max_damage", Some(Tag::Int(cap)));
            assert_eq!(stack_max_damage(&items, &stack), 0, "cap {cap}");
        }
        // An id `Identifier` refuses reads no prototype (above),
        // but its own MAX_DAMAGE/DAMAGE patch still counts, and a
        // foreign namespace's `air`/`cave_air` is a real item, not
        // an absent stack: only the `minecraft` forms are.
        for id in ["Diamond_Pickaxe", "test:air", "test:cave_air"] {
            let mut stack = ItemStack::new(id, 1);
            stack.data_mut().explicit_zero_damage = true;
            stack
                .data_mut()
                .set_other("minecraft:max_damage", Some(Tag::Int(20)));
            assert_eq!(stack_max_damage(&items, &stack), 20, "{id}");
        }
        // A prototype MAX_DAMAGE of 0 is present-but-no-capacity,
        // and an own MAX_DAMAGE patch does not lift a prototype
        // UNBREAKABLE veto; a `!minecraft:unbreakable` removal on
        // a stack that never had one vetoes nothing either.
        assert_eq!(
            stack_max_damage(&items, &ItemStack::new("test:zero_max", 1)),
            0
        );
        let mut vetoed = ItemStack::new("test:unbreakable", 1);
        vetoed
            .data_mut()
            .set_other("minecraft:max_damage", Some(Tag::Int(99)));
        assert_eq!(stack_max_damage(&items, &vetoed), 0);
        let mut plain = ItemStack::new("minecraft:stick", 1);
        plain.data_mut().explicit_zero_damage = true;
        plain
            .data_mut()
            .set_other("minecraft:max_damage", Some(Tag::Int(20)));
        plain.data_mut().set_other(
            "!minecraft:unbreakable",
            Some(Tag::Compound(Default::default())),
        );
        assert_eq!(stack_max_damage(&items, &plain), 20);
        // `Codec.INT` truncates any numeric tag: a long or
        // fractional MAX_DAMAGE patch reads as its int, the
        // value judged in the patch pass and answered as held.
        for cap in [
            Tag::Long(20),
            Tag::Double(20.9f64.to_bits()),
            Tag::Float(20.9f32.to_bits()),
        ] {
            let mut stack = ItemStack::new("minecraft:stick", 1);
            stack.data_mut().explicit_zero_damage = true;
            stack
                .data_mut()
                .set_other("minecraft:max_damage", Some(cap));
            assert_eq!(stack_max_damage(&items, &stack), 20);
        }
        // A `Long` cap past i32::MAX clamps to Horizon's int
        // ceiling like the prototype cap, instead of wrapping
        // negative through `Number.intValue` and reading as no
        // capacity; a hugely negative one is still no capacity.
        // A fractional cap past the ceiling saturates to it
        // the same way, judged and held as that value.
        for (cap, wanted) in [
            (Tag::Long(3_000_000_000), i32::MAX as u32),
            (Tag::Long(-3_000_000_000), 0),
            (Tag::Double(3_000_000_000.0f64.to_bits()), i32::MAX as u32),
            (Tag::Float(3_000_000_000.0f32.to_bits()), i32::MAX as u32),
        ] {
            let mut stack = ItemStack::new("minecraft:stick", 1);
            stack.data_mut().explicit_zero_damage = true;
            stack
                .data_mut()
                .set_other("minecraft:max_damage", Some(cap));
            assert_eq!(stack_max_damage(&items, &stack), wanted);
        }
        // A junk MAX_DAMAGE patch (non-numeric, or outside the
        // codec's 1..=Integer.MAX_VALUE after truncation) is no
        // component the codec produced: like junk DAMAGE and
        // UNBREAKABLE above it supplies and removes nothing, so
        // the pickaxe prototype's cap still counts until a
        // removal entry takes it away, and junk alone on a
        // stick with explicit DAMAGE makes nothing damageable.
        for cap in [
            Tag::String("20".into()),
            Tag::Compound(Default::default()),
            Tag::Int(0),
            Tag::Int(-5),
            Tag::Double(0.5f64.to_bits()),
        ] {
            let mut stack = ItemStack::new("minecraft:diamond_pickaxe", 1);
            stack
                .data_mut()
                .set_other("minecraft:max_damage", Some(cap.clone()));
            assert_eq!(stack_max_damage(&items, &stack), 1561, "{cap:?}");
            push_removal(&mut stack, "!minecraft:max_damage");
            assert_eq!(stack_max_damage(&items, &stack), 0, "{cap:?}");
            let mut stick = ItemStack::new("minecraft:stick", 1);
            stick.data_mut().explicit_zero_damage = true;
            stick
                .data_mut()
                .set_other("minecraft:max_damage", Some(cap.clone()));
            assert_eq!(stack_max_damage(&items, &stick), 0, "{cap:?}");
        }
        // Junk under a bare spelling beside a canonical removal
        // likewise beats nothing: the removal still takes the
        // prototype's cap away.
        let mut removed = ItemStack::new("minecraft:diamond_pickaxe", 1);
        removed.data_mut().set_other(
            "!minecraft:max_damage",
            Some(Tag::Compound(Default::default())),
        );
        push_entry(&mut removed, "max_damage", Tag::String("20".into()));
        assert_eq!(stack_max_damage(&items, &removed), 0);
        // A patch key is a component-type Identifier: bare and
        // empty-namespace spellings name the same component as
        // the canonical key (the decoder stores them verbatim,
        // where a canonical-only lookup made them invisible).
        for (max_key, damage_key) in [
            ("max_damage", "damage"),
            (":max_damage", ":damage"),
            ("max_damage", ":damage"),
        ] {
            let mut stack = ItemStack::new("minecraft:stick", 1);
            stack
                .data_mut()
                .set_other(max_key, Some(Tag::Int(20)));
            stack
                .data_mut()
                .set_other(damage_key, Some(Tag::Int(0)));
            assert_eq!(stack_max_damage(&items, &stack), 20, "{max_key} {damage_key}");
        }
        // Bare removals remove, bare UNBREAKABLE vetoes, and the
        // payload checks read the bare spellings too (junk
        // supplies/vetoes nothing under any spelling).
        for removal in ["!damage", "!:max_damage"] {
            let mut stack = ItemStack::new("minecraft:diamond_pickaxe", 1);
            stack.data_mut().set_other(
                removal,
                Some(Tag::Compound(Default::default())),
            );
            assert_eq!(stack_max_damage(&items, &stack), 0, "{removal}");
        }
        let mut freed = ItemStack::new("test:unbreakable", 1);
        freed.data_mut().set_other(
            "!unbreakable",
            Some(Tag::Compound(Default::default())),
        );
        assert_eq!(stack_max_damage(&items, &freed), 20);
        let mut vetoed = ItemStack::new("minecraft:diamond_pickaxe", 1);
        vetoed.data_mut().set_other(
            "unbreakable",
            Some(Tag::Compound(Default::default())),
        );
        assert_eq!(stack_max_damage(&items, &vetoed), 0);
        let mut junk_veto = ItemStack::new("minecraft:diamond_pickaxe", 1);
        junk_veto
            .data_mut()
            .set_other("unbreakable", Some(Tag::String("yes".into())));
        assert_eq!(stack_max_damage(&items, &junk_veto), 1561);
        let mut junk = ItemStack::new("minecraft:stick", 1);
        junk.data_mut()
            .set_other("max_damage", Some(Tag::Int(20)));
        junk.data_mut()
            .set_other("damage", Some(Tag::String("yes".into())));
        assert_eq!(stack_max_damage(&items, &junk), 0);
        // An own bare set beats a bare removal beside it, modelled
        // DAMAGE beats a bare removal, and the canonical spelling
        // is authoritative when several spellings coexist.
        let mut own = ItemStack::new("minecraft:stick", 1);
        own.data_mut().set_other("max_damage", Some(Tag::Int(20)));
        own.data_mut().set_other("damage", Some(Tag::Int(0)));
        push_removal(&mut own, "!damage");
        push_removal(&mut own, "!max_damage");
        assert_eq!(stack_max_damage(&items, &own), 20);
        let mut modelled = ItemStack::new("minecraft:diamond_pickaxe", 1);
        modelled.data_mut().explicit_zero_damage = true;
        push_removal(&mut modelled, "!damage");
        assert_eq!(stack_max_damage(&items, &modelled), 1561);
        // A junk canonical payload does not shadow a valid bare
        // spelling of the same component: junk supplies/removes
        // nothing, so the valid bare DAMAGE makes the stick
        // damageable and the valid bare UNBREAKABLE vetoes the
        // pickaxe, exactly as if the junk entry were absent.
        let mut shadowed = ItemStack::new("minecraft:stick", 1);
        shadowed
            .data_mut()
            .set_other("minecraft:max_damage", Some(Tag::Int(20)));
        shadowed
            .data_mut()
            .set_other("minecraft:damage", Some(Tag::String("yes".into())));
        shadowed.data_mut().set_other("damage", Some(Tag::Int(0)));
        assert_eq!(stack_max_damage(&items, &shadowed), 20);
        let mut shadowed = ItemStack::new("minecraft:diamond_pickaxe", 1);
        shadowed
            .data_mut()
            .set_other("minecraft:unbreakable", Some(Tag::String("yes".into())));
        shadowed.data_mut().set_other(
            ":unbreakable",
            Some(Tag::Compound(Default::default())),
        );
        assert_eq!(stack_max_damage(&items, &shadowed), 0);
        let mut both = ItemStack::new("minecraft:stick", 1);
        both.data_mut().explicit_zero_damage = true;
        both.data_mut()
            .set_other("minecraft:max_damage", Some(Tag::Int(20)));
        both.data_mut().set_other("max_damage", Some(Tag::Int(99)));
        assert_eq!(stack_max_damage(&items, &both), 20);
        // A junk MAX_DAMAGE payload does not shadow a valid bare
        // spelling either (non-numeric, or outside the codec's
        // 1..=Integer.MAX_VALUE): the valid cap is the stack's
        // own, beating the prototype's and a removal beside it,
        // exactly as junk DAMAGE/UNBREAKABLE above. A huge
        // positive `Long` bare cap is valid and clamps, never
        // judged on its wrapped int.
        for junk in [
            Tag::String("20".into()),
            Tag::Int(0),
            Tag::Int(-5),
            Tag::Long(-3_000_000_000),
            Tag::Compound(Default::default()),
        ] {
            let mut stack = ItemStack::new("minecraft:diamond_pickaxe", 1);
            stack
                .data_mut()
                .set_other("minecraft:max_damage", Some(junk.clone()));
            stack.data_mut().set_other("max_damage", Some(Tag::Int(20)));
            assert_eq!(stack_max_damage(&items, &stack), 20, "{junk:?}");
            push_removal(&mut stack, "!max_damage");
            assert_eq!(stack_max_damage(&items, &stack), 20, "{junk:?}");
        }
        let mut huge_bare = ItemStack::new("minecraft:stick", 1);
        huge_bare.data_mut().explicit_zero_damage = true;
        huge_bare
            .data_mut()
            .set_other("minecraft:max_damage", Some(Tag::String("20".into())));
        huge_bare
            .data_mut()
            .set_other(":max_damage", Some(Tag::Long(3_000_000_000)));
        assert_eq!(stack_max_damage(&items, &huge_bare), i32::MAX as u32);
        // Modelled DAMAGE standing as `damage_set` alone (the
        // explicit zero cleared after decode) is still the
        // stack's own set, as `carries_component` reads it: it
        // beats a removal entry, and junk DAMAGE under a bare
        // spelling beside it changes nothing.
        let zero_damage = command_components("[damage=0]").unwrap();
        let mut modelled_only = ItemStack::new("minecraft:diamond_pickaxe", 1);
        (modelled_only.damage, modelled_only.extra) =
            decode_components(Some(&zero_damage));
        modelled_only.data_mut().explicit_zero_damage = false;
        push_removal(&mut modelled_only, "!minecraft:damage");
        assert_eq!(stack_max_damage(&items, &modelled_only), 1561);
        push_entry(
            &mut modelled_only,
            "damage",
            Tag::String("yes".into()),
        );
        assert_eq!(stack_max_damage(&items, &modelled_only), 1561);
        // A prototype component id is an Identifier too: bare and
        // empty-namespace spellings in its component list (a
        // hand-built catalog the loader never normalized) name
        // the same components as the canonical keys, as the
        // stack's own patch spellings do. Bare MAX_DAMAGE/DAMAGE
        // make the prototype damageable, a bare UNBREAKABLE
        // vetoes it, and junk own DAMAGE still leaves the bare
        // prototype DAMAGE counting until a removal takes it away.
        for (id, components) in [
            ("test:bare_proto", vec!["max_damage", ":damage"]),
            (
                "test:bare_unbreakable",
                vec!["minecraft:max_damage", "minecraft:damage", "unbreakable"],
            ),
        ] {
            std::sync::Arc::make_mut(&mut items.items).insert(
                id.into(),
                crate::items::ItemInfo {
                    id: id.into(),
                    max_damage: 20,
                    components: components.into_iter().map(str::to_owned).collect(),
                    ..Default::default()
                },
            );
        }
        assert_eq!(
            stack_max_damage(&items, &ItemStack::new("test:bare_proto", 1)),
            20
        );
        assert_eq!(
            stack_max_damage(&items, &ItemStack::new("test:bare_unbreakable", 1)),
            0
        );
        let mut junk_own = ItemStack::new("test:bare_proto", 1);
        junk_own
            .data_mut()
            .set_other("minecraft:damage", Some(Tag::String("yes".into())));
        assert_eq!(stack_max_damage(&items, &junk_own), 20);
        push_removal(&mut junk_own, "!minecraft:damage");
        assert_eq!(stack_max_damage(&items, &junk_own), 0);
        // The prototype's cached fields prove presence even
        // when its component list lacks the entry (a hand-built
        // or not-yet-bound catalog; the defaults binder binds
        // both components from exactly these fields): a
        // field-only MAX_DAMAGE beside a declared DAMAGE is
        // the cap, and a field-only DAMAGE beside an own
        // MAX_DAMAGE patch makes the stack damageable. A
        // field-only MAX_DAMAGE alone still supplies no
        // DAMAGE (the cached zero is the loader default), a
        // worn scalar beside it keeps the cap, a removal entry
        // beats the field-proved prototype, junk own
        // MAX_DAMAGE beside it removes nothing, and a negative
        // cached DAMAGE is junk that supplies nothing — even
        // through the component entry the loader kept beside
        // it, while own/modelled DAMAGE beside that entry
        // still counts and a prototype UNBREAKABLE beside it
        // still vetoes.
        for (id, max_damage, damage, components) in [
            ("test:field_max", 20, 0, vec!["minecraft:damage"]),
            ("test:field_damage", 0, 3, vec![]),
            ("test:field_only", 20, 0, vec![]),
            ("test:field_neg_damage", 20, -3, vec!["minecraft:max_damage"]),
            (
                "test:field_neg_damage_entry",
                20,
                -3,
                vec!["minecraft:max_damage", "minecraft:damage"],
            ),
            (
                "test:field_neg_damage_veto",
                20,
                -3,
                vec![
                    "minecraft:max_damage",
                    "minecraft:damage",
                    "minecraft:unbreakable",
                ],
            ),
        ] {
            std::sync::Arc::make_mut(&mut items.items).insert(
                id.into(),
                crate::items::ItemInfo {
                    id: id.into(),
                    max_damage,
                    damage,
                    components: components.into_iter().map(str::to_owned).collect(),
                    ..Default::default()
                },
            );
        }
        assert_eq!(
            stack_max_damage(&items, &ItemStack::new("test:field_max", 1)),
            20
        );
        let mut field_damage = ItemStack::new("test:field_damage", 1);
        assert_eq!(stack_max_damage(&items, &field_damage), 0);
        field_damage
            .data_mut()
            .set_other("minecraft:max_damage", Some(Tag::Int(20)));
        assert_eq!(stack_max_damage(&items, &field_damage), 20);
        field_damage.data_mut().set_other(
            "!minecraft:damage",
            Some(Tag::Compound(Default::default())),
        );
        assert_eq!(stack_max_damage(&items, &field_damage), 0);
        let mut field_only = ItemStack::new("test:field_only", 1);
        assert_eq!(stack_max_damage(&items, &field_only), 0);
        field_only.damage = 3;
        assert_eq!(stack_max_damage(&items, &field_only), 20);
        field_only
            .data_mut()
            .set_other("minecraft:max_damage", Some(Tag::String("20".into())));
        assert_eq!(stack_max_damage(&items, &field_only), 20);
        field_only.data_mut().set_other(
            "!minecraft:max_damage",
            Some(Tag::Compound(Default::default())),
        );
        assert_eq!(stack_max_damage(&items, &field_only), 0);
        assert_eq!(
            stack_max_damage(&items, &ItemStack::new("test:field_neg_damage", 1)),
            0
        );
        // The negated entry supplies nothing on its own, under
        // an UNBREAKABLE removal, or beside junk own DAMAGE;
        // a valid own entry and the worn scalar beside it
        // still supply DAMAGE against the prototype cap.
        let mut neg_entry = ItemStack::new("test:field_neg_damage_entry", 1);
        assert_eq!(stack_max_damage(&items, &neg_entry), 0);
        push_removal(&mut neg_entry, "!minecraft:unbreakable");
        assert_eq!(stack_max_damage(&items, &neg_entry), 0);
        push_entry(
            &mut neg_entry,
            "minecraft:damage",
            Tag::String("yes".into()),
        );
        assert_eq!(stack_max_damage(&items, &neg_entry), 0);
        let mut neg_entry_own = ItemStack::new("test:field_neg_damage_entry", 1);
        push_entry(&mut neg_entry_own, "minecraft:damage", Tag::Int(0));
        assert_eq!(stack_max_damage(&items, &neg_entry_own), 20);
        let mut neg_entry_worn = ItemStack::new("test:field_neg_damage_entry", 1);
        neg_entry_worn.damage = 3;
        assert_eq!(stack_max_damage(&items, &neg_entry_worn), 20);
        // `damage_set` alone beside the negated entry is still
        // vetoed by the prototype UNBREAKABLE after it, and
        // still counts once that veto is removed.
        let mut neg_entry_vetoed = ItemStack::new("test:field_neg_damage_veto", 1);
        (neg_entry_vetoed.damage, neg_entry_vetoed.extra) =
            decode_components(Some(&zero_damage));
        neg_entry_vetoed.data_mut().explicit_zero_damage = false;
        assert_eq!(stack_max_damage(&items, &neg_entry_vetoed), 0);
        push_removal(&mut neg_entry_vetoed, "!minecraft:unbreakable");
        assert_eq!(stack_max_damage(&items, &neg_entry_vetoed), 20);
        // A corrupt patch carrying every component at once —
        // junk and valid payloads and removals across
        // spellings, in either storage order — resolves per
        // component, not per entry position: the valid
        // canonical DAMAGE beats its removal and the junk
        // bare spelling beside it, the empty-namespace cap
        // is the cap, and junk UNBREAKABLE vetoes nothing.
        for entries in [
            vec![
                (":max_damage", Tag::Int(99)),
                ("!damage", Tag::Compound(Default::default())),
                ("damage", Tag::String("yes".into())),
                ("minecraft:damage", Tag::Int(0)),
                ("unbreakable", Tag::String("yes".into())),
                ("!unbreakable", Tag::Compound(Default::default())),
            ],
            vec![
                ("!unbreakable", Tag::Compound(Default::default())),
                ("unbreakable", Tag::String("yes".into())),
                ("minecraft:damage", Tag::Int(0)),
                ("damage", Tag::String("yes".into())),
                ("!damage", Tag::Compound(Default::default())),
                (":max_damage", Tag::Int(99)),
            ],
        ] {
            let mut stack = ItemStack::new("minecraft:stick", 1);
            for (key, value) in entries {
                push_entry(&mut stack, key, value);
            }
            assert_eq!(stack_max_damage(&items, &stack), 99);
        }
        // Duplicate entries under one spelling: the first
        // valid cap of the winning rank is the cap, and a
        // valid DAMAGE beside a junk duplicate under the
        // same canonical key supplies the component in
        // either order.
        for (first, second, wanted) in [(20, 99, 20), (99, 20, 99)] {
            let mut stack = ItemStack::new("minecraft:stick", 1);
            stack.data_mut().explicit_zero_damage = true;
            push_entry(&mut stack, "minecraft:max_damage", Tag::Int(first));
            push_entry(&mut stack, "minecraft:max_damage", Tag::Int(second));
            assert_eq!(stack_max_damage(&items, &stack), wanted);
        }
        for entries in [
            [Tag::String("yes".into()), Tag::Int(0)],
            [Tag::Int(0), Tag::String("yes".into())],
        ] {
            let mut stack = ItemStack::new("minecraft:stick", 1);
            stack
                .data_mut()
                .set_other("minecraft:max_damage", Some(Tag::Int(20)));
            for value in entries {
                push_entry(&mut stack, "minecraft:damage", value);
            }
            assert_eq!(stack_max_damage(&items, &stack), 20);
        }
        // Duplicate junk canonical DAMAGE entries beside the
        // explicit zero they negated: neither supplies the
        // component, so the stick stays undamageable.
        let mut stack = ItemStack::new("minecraft:stick", 1);
        stack.data_mut().explicit_zero_damage = true;
        stack
            .data_mut()
            .set_other("minecraft:max_damage", Some(Tag::Int(20)));
        push_entry(&mut stack, "minecraft:damage", Tag::Long(-4_294_967_296));
        push_entry(&mut stack, "minecraft:damage", Tag::String("yes".into()));
        assert_eq!(stack_max_damage(&items, &stack), 0);
        // Settled duplicates are not re-judged (see the patch
        // pass): a cap spelling ranked no better than the valid
        // cap held never replaces it, a junk canonical DAMAGE
        // after a valid bare DAMAGE (beside the explicit zero)
        // negates nothing, the scan still reaches a later valid
        // UNBREAKABLE past those duplicates, and a better-ranked
        // cap spelling arriving later still replaces the held cap.
        for (entries, wanted) in [
            (
                vec![
                    ("minecraft:max_damage", Tag::Int(20)),
                    ("max_damage", Tag::Int(99)),
                    (":max_damage", Tag::String("99".into())),
                    ("minecraft:damage", Tag::Int(0)),
                    ("damage", Tag::String("yes".into())),
                    (":damage", Tag::Int(5)),
                ],
                20,
            ),
            (
                vec![
                    ("max_damage", Tag::Int(33)),
                    (":max_damage", Tag::Int(99)),
                    ("max_damage", Tag::Int(44)),
                    ("damage", Tag::Int(0)),
                    ("minecraft:damage", Tag::String("yes".into())),
                    (":damage", Tag::String("yes".into())),
                ],
                33,
            ),
            (
                vec![
                    ("max_damage", Tag::Int(33)),
                    (":max_damage", Tag::Int(99)),
                    ("damage", Tag::Int(0)),
                    ("minecraft:damage", Tag::String("yes".into())),
                    (":unbreakable", Tag::Byte(1)),
                ],
                0,
            ),
            (
                vec![
                    ("max_damage", Tag::Int(33)),
                    ("damage", Tag::Int(0)),
                    ("minecraft:max_damage", Tag::Int(20)),
                ],
                20,
            ),
        ] {
            let mut stack = ItemStack::new("minecraft:stick", 1);
            stack.data_mut().explicit_zero_damage = true;
            for (key, value) in entries {
                push_entry(&mut stack, key, value);
            }
            assert_eq!(stack_max_damage(&items, &stack), wanted);
        }
        // Junk payloads for all three components beside
        // removals: junk supplies/removes nothing, so the
        // removals still take the prototype's MAX_DAMAGE
        // and DAMAGE away and the stack is undamageable.
        let mut stack = ItemStack::new("minecraft:diamond_pickaxe", 1);
        for (key, value) in [
            ("minecraft:max_damage", Tag::String("20".into())),
            ("minecraft:damage", Tag::String("yes".into())),
            ("minecraft:unbreakable", Tag::String("yes".into())),
        ] {
            push_entry(&mut stack, key, value);
        }
        push_removal(&mut stack, "!max_damage");
        push_removal(&mut stack, "!damage");
        assert_eq!(stack_max_damage(&items, &stack), 0);
        // A valid own UNBREAKABLE vetoes in any patch position:
        // first, before its own removal entry and the valid
        // MAX_DAMAGE/DAMAGE beside it, and after a junk
        // UNBREAKABLE spelling that vetoes nothing by itself.
        for entries in [
            vec![
                ("minecraft:unbreakable", Tag::Compound(Default::default())),
                ("!unbreakable", Tag::Compound(Default::default())),
                ("minecraft:max_damage", Tag::Int(20)),
                ("minecraft:damage", Tag::Int(0)),
            ],
            vec![
                ("unbreakable", Tag::String("yes".into())),
                ("minecraft:max_damage", Tag::Int(20)),
                ("minecraft:damage", Tag::Int(0)),
                (":unbreakable", Tag::Byte(1)),
            ],
        ] {
            let mut stack = ItemStack::new("minecraft:stick", 1);
            for (key, value) in entries {
                push_entry(&mut stack, key, value);
            }
            assert_eq!(stack_max_damage(&items, &stack), 0);
        }
        // A prototype declaring all three components up front
        // (trailing entries after them change nothing) is
        // vetoed exactly like the bare-spelling one above.
        std::sync::Arc::make_mut(&mut items.items).insert(
            "test:all_three".into(),
            crate::items::ItemInfo {
                id: "test:all_three".into(),
                max_damage: 20,
                components: [
                    "minecraft:max_damage",
                    "minecraft:damage",
                    "minecraft:unbreakable",
                    "minecraft:custom_data",
                ]
                .into_iter()
                .map(str::to_owned)
                .collect(),
                ..Default::default()
            },
        );
        assert_eq!(
            stack_max_damage(&items, &ItemStack::new("test:all_three", 1)),
            0
        );
        // A bare id too long for the stack-buffer canonical
        // key still resolves: the canonical prototype first,
        // and the bare-keyed entry as the fallback, exactly
        // as the short spellings above do.
        for (key, stack_id) in [
            (
                format!("minecraft:{}", "a".repeat(200)),
                "a".repeat(200),
            ),
            ("b".repeat(200), "b".repeat(200)),
        ] {
            std::sync::Arc::make_mut(&mut items.items).insert(
                key.as_str().into(),
                crate::items::ItemInfo {
                    id: key.as_str().into(),
                    max_damage: 20,
                    components: ["minecraft:max_damage", "minecraft:damage"]
                        .into_iter()
                        .map(str::to_owned)
                        .collect(),
                    ..Default::default()
                },
            );
            assert_eq!(
                stack_max_damage(&items, &ItemStack::new(&stack_id, 1)),
                20,
                "{stack_id}"
            );
        }
        // Modelled DAMAGE is read lazily (see `modelled_damage`):
        // unrelated patch entries beside a prototype-supplied
        // DAMAGE keep the cap without the modelled read deciding
        // anything, while the cases where modelled presence is
        // the decider — a removal entry, or no prototype DAMAGE
        // at all — still consult it exactly as before, and a
        // prototype UNBREAKABLE veto stands either way.
        let mut unrelated = ItemStack::new("minecraft:diamond_pickaxe", 1);
        for key in ["minecraft:lore", "minecraft:custom_data", "minecraft:item_name"] {
            push_entry(&mut unrelated, key, Tag::String("x".into()));
        }
        assert_eq!(stack_max_damage(&items, &unrelated), 1561);
        let mut modelled_decides = ItemStack::new("minecraft:diamond_pickaxe", 1);
        (modelled_decides.damage, modelled_decides.extra) =
            decode_components(Some(&zero_damage));
        modelled_decides.data_mut().explicit_zero_damage = false;
        push_entry(
            &mut modelled_decides,
            "minecraft:lore",
            Tag::String("x".into()),
        );
        push_removal(&mut modelled_decides, "!minecraft:damage");
        assert_eq!(
            stack_max_damage(&items, &modelled_decides),
            1561,
            "damage_set alone still beats the removal when it is the decider"
        );
        let mut modelled_only_stick = ItemStack::new("minecraft:stick", 1);
        (modelled_only_stick.damage, modelled_only_stick.extra) =
            decode_components(Some(&zero_damage));
        modelled_only_stick.data_mut().explicit_zero_damage = false;
        modelled_only_stick
            .data_mut()
            .set_other("minecraft:max_damage", Some(Tag::Int(20)));
        assert_eq!(stack_max_damage(&items, &modelled_only_stick), 20);
        let mut no_modelled_stick = ItemStack::new("minecraft:stick", 1);
        push_entry(
            &mut no_modelled_stick,
            "minecraft:lore",
            Tag::String("x".into()),
        );
        no_modelled_stick
            .data_mut()
            .set_other("minecraft:max_damage", Some(Tag::Int(20)));
        assert_eq!(stack_max_damage(&items, &no_modelled_stick), 0);
        let mut vetoed_modelled = ItemStack::new("test:unbreakable", 1);
        (vetoed_modelled.damage, vetoed_modelled.extra) =
            decode_components(Some(&zero_damage));
        assert_eq!(stack_max_damage(&items, &vetoed_modelled), 0);
        // The prototype scan stops once the decision is made
        // (see `prototype_has`): a prototype UNBREAKABLE
        // vetoes without reading the entries after it, a
        // removal beside it still reads the MAX_DAMAGE /
        // DAMAGE declared after it, MAX_DAMAGE + DAMAGE
        // known with UNBREAKABLE removed makes a trailing
        // prototype UNBREAKABLE decide nothing (without the
        // removal it still vetoes), an own MAX_DAMAGE /
        // DAMAGE pair with the removal needs no prototype
        // scan at all, and a MAX_DAMAGE removal with no
        // valid own cap beside it is undamageable however
        // much DAMAGE the stack itself sets.
        for (id, components) in [
            (
                "test:early_veto",
                vec!["unbreakable", "minecraft:custom_data", "max_damage", ":damage"],
            ),
            (
                "test:trailing_veto",
                vec![
                    "minecraft:max_damage",
                    "minecraft:damage",
                    "unbreakable",
                    "minecraft:custom_data",
                ],
            ),
        ] {
            std::sync::Arc::make_mut(&mut items.items).insert(
                id.into(),
                crate::items::ItemInfo {
                    id: id.into(),
                    max_damage: 20,
                    components: components.into_iter().map(str::to_owned).collect(),
                    ..Default::default()
                },
            );
            assert_eq!(stack_max_damage(&items, &ItemStack::new(id, 1)), 0, "{id}");
            let mut freed = ItemStack::new(id, 1);
            push_removal(&mut freed, "!unbreakable");
            assert_eq!(stack_max_damage(&items, &freed), 20, "{id}");
        }
        let mut own = ItemStack::new("test:unbreakable", 1);
        own.data_mut()
            .set_other("minecraft:max_damage", Some(Tag::Int(99)));
        own.data_mut()
            .set_other("minecraft:damage", Some(Tag::Int(0)));
        push_removal(&mut own, "!minecraft:unbreakable");
        assert_eq!(stack_max_damage(&items, &own), 99);
        let mut removed_max = ItemStack::new("minecraft:diamond_pickaxe", 1);
        removed_max
            .data_mut()
            .set_other("minecraft:damage", Some(Tag::Int(0)));
        push_removal(&mut removed_max, "!minecraft:max_damage");
        assert_eq!(stack_max_damage(&items, &removed_max), 0);
        // The prototype lookup is deferred past the patch pass
        // (see the patch-alone branch): an own MAX_DAMAGE beside a
        // worn scalar and an UNBREAKABLE removal is the cap
        // even on an unbreakable prototype, junk UNBREAKABLE
        // beside that removal vetoes nothing, and without the
        // removal the prototype's veto still decides. A bare
        // id's own UNBREAKABLE / MAX_DAMAGE removal likewise
        // decide 0 on their own.
        let mut scalar_own = ItemStack::new("test:unbreakable", 1);
        scalar_own.damage = 3;
        scalar_own
            .data_mut()
            .set_other("minecraft:max_damage", Some(Tag::Int(99)));
        push_entry(&mut scalar_own, "unbreakable", Tag::String("yes".into()));
        push_removal(&mut scalar_own, "!minecraft:unbreakable");
        assert_eq!(stack_max_damage(&items, &scalar_own), 99);
        let mut scalar_vetoed = ItemStack::new("test:unbreakable", 1);
        scalar_vetoed.damage = 3;
        scalar_vetoed
            .data_mut()
            .set_other("minecraft:max_damage", Some(Tag::Int(99)));
        push_entry(
            &mut scalar_vetoed,
            "unbreakable",
            Tag::String("yes".into()),
        );
        assert_eq!(stack_max_damage(&items, &scalar_vetoed), 0);
        let mut bare_veto = ItemStack::new("diamond_pickaxe", 1);
        push_entry(
            &mut bare_veto,
            "minecraft:unbreakable",
            Tag::Compound(Default::default()),
        );
        assert_eq!(stack_max_damage(&items, &bare_veto), 0);
        let mut bare_removed = ItemStack::new("diamond_pickaxe", 1);
        bare_removed.damage = 3;
        push_removal(&mut bare_removed, "!max_damage");
        assert_eq!(stack_max_damage(&items, &bare_removed), 0);
        // The modelled explicit zero beside an own cap and an
        // UNBREAKABLE removal decides without the prototype,
        // exactly as an own DAMAGE entry or the scalar does
        // above: the unbreakable prototype's veto is removed,
        // its cap loses to the own cap, and the explicit zero
        // is the DAMAGE presence, under either removal
        // spelling. `damage_set` standing alone is the same
        // modelled presence and takes the same shortcut.
        for removal in ["!minecraft:unbreakable", "!unbreakable"] {
            let mut modelled_own = ItemStack::new("test:unbreakable", 1);
            modelled_own.data_mut().explicit_zero_damage = true;
            modelled_own
                .data_mut()
                .set_other("minecraft:max_damage", Some(Tag::Int(99)));
            push_removal(&mut modelled_own, removal);
            assert_eq!(stack_max_damage(&items, &modelled_own), 99, "{removal}");
        }
        let mut damage_set_own = ItemStack::new("test:unbreakable", 1);
        (damage_set_own.damage, damage_set_own.extra) =
            decode_components(Some(&zero_damage));
        damage_set_own.data_mut().explicit_zero_damage = false;
        damage_set_own
            .data_mut()
            .set_other("minecraft:max_damage", Some(Tag::Int(99)));
        push_removal(&mut damage_set_own, "!minecraft:unbreakable");
        assert_eq!(stack_max_damage(&items, &damage_set_own), 99);
        // The `damage_set` shortcut and `damage_decided`
        // modelled disjunct, against a prototype that can
        // supply neither DAMAGE nor a liftable veto: an
        // UNBREAKABLE prototype with no DAMAGE entry. With an
        // own cap and the removal, `damage_set` alone is the
        // DAMAGE presence (99); with no modelled presence the
        // same patch stays undamageable, and a junk canonical
        // DAMAGE negating the modelled flags does too — the
        // shortcut must not read either as presence. Without
        // an own cap, `damage_set` beside the removal still
        // stands on the prototype cap (20), while without the
        // removal the prototype veto still answers 0.
        std::sync::Arc::make_mut(&mut items.items).insert(
            "test:veto_no_damage".into(),
            crate::items::ItemInfo {
                id: "test:veto_no_damage".into(),
                max_damage: 20,
                components: ["minecraft:max_damage", "minecraft:unbreakable"]
                    .into_iter()
                    .map(str::to_owned)
                    .collect(),
                ..Default::default()
            },
        );
        let mut damage_set_veto = ItemStack::new("test:veto_no_damage", 1);
        (damage_set_veto.damage, damage_set_veto.extra) =
            decode_components(Some(&zero_damage));
        damage_set_veto.data_mut().explicit_zero_damage = false;
        damage_set_veto
            .data_mut()
            .set_other("minecraft:max_damage", Some(Tag::Int(99)));
        push_removal(&mut damage_set_veto, "!minecraft:unbreakable");
        assert_eq!(stack_max_damage(&items, &damage_set_veto), 99);
        let mut unmodelled_veto = ItemStack::new("test:veto_no_damage", 1);
        unmodelled_veto
            .data_mut()
            .set_other("minecraft:max_damage", Some(Tag::Int(99)));
        push_removal(&mut unmodelled_veto, "!minecraft:unbreakable");
        assert_eq!(stack_max_damage(&items, &unmodelled_veto), 0);
        let mut junk_damage_set = ItemStack::new("test:veto_no_damage", 1);
        (junk_damage_set.damage, junk_damage_set.extra) =
            decode_components(Some(&zero_damage));
        junk_damage_set.data_mut().explicit_zero_damage = false;
        junk_damage_set
            .data_mut()
            .set_other("minecraft:max_damage", Some(Tag::Int(99)));
        push_entry(
            &mut junk_damage_set,
            "minecraft:damage",
            Tag::String("yes".into()),
        );
        push_removal(&mut junk_damage_set, "!minecraft:unbreakable");
        assert_eq!(stack_max_damage(&items, &junk_damage_set), 0);
        let mut damage_set_proto_cap = ItemStack::new("test:veto_no_damage", 1);
        (damage_set_proto_cap.damage, damage_set_proto_cap.extra) =
            decode_components(Some(&zero_damage));
        damage_set_proto_cap.data_mut().explicit_zero_damage = false;
        push_removal(&mut damage_set_proto_cap, "!minecraft:unbreakable");
        assert_eq!(stack_max_damage(&items, &damage_set_proto_cap), 20);
        let mut damage_set_vetoed = ItemStack::new("test:veto_no_damage", 1);
        (damage_set_vetoed.damage, damage_set_vetoed.extra) =
            decode_components(Some(&zero_damage));
        damage_set_vetoed.data_mut().explicit_zero_damage = false;
        assert_eq!(stack_max_damage(&items, &damage_set_vetoed), 0);
        // A junk canonical DAMAGE beside the explicit zero
        // negates it, so the prototype must still be read:
        // the unbreakable prototype's own DAMAGE supplies the
        // component (junk supplies/removes nothing) and the
        // own cap stands, while the stick, with no prototype
        // DAMAGE to fall back on, stays undamageable.
        let mut junk_modelled = ItemStack::new("test:unbreakable", 1);
        junk_modelled.data_mut().explicit_zero_damage = true;
        junk_modelled
            .data_mut()
            .set_other("minecraft:max_damage", Some(Tag::Int(99)));
        push_entry(
            &mut junk_modelled,
            "minecraft:damage",
            Tag::String("yes".into()),
        );
        push_removal(&mut junk_modelled, "!minecraft:unbreakable");
        assert_eq!(stack_max_damage(&items, &junk_modelled), 99);
        let mut junk_stick = ItemStack::new("minecraft:stick", 1);
        junk_stick.data_mut().explicit_zero_damage = true;
        junk_stick
            .data_mut()
            .set_other("minecraft:max_damage", Some(Tag::Int(20)));
        push_entry(
            &mut junk_stick,
            "minecraft:damage",
            Tag::String("yes".into()),
        );
        push_removal(&mut junk_stick, "!minecraft:unbreakable");
        assert_eq!(stack_max_damage(&items, &junk_stick), 0);
        // No cap source reads 0 without the scans below it
        // (see the cap-source exit): a prototype declaring
        // MAX_DAMAGE/DAMAGE with a zero cap field, a stack
        // setting DAMAGE (and removing UNBREAKABLE) with no
        // cap anywhere, a junk cap beside modelled DAMAGE,
        // and an unknown id carrying patch entries are all
        // undamageable, while an own valid cap on that same
        // capless prototype is still the cap.
        std::sync::Arc::make_mut(&mut items.items).insert(
            "test:capless_components".into(),
            crate::items::ItemInfo {
                id: "test:capless_components".into(),
                max_damage: 0,
                damage: 3,
                components: ["minecraft:max_damage", "minecraft:damage"]
                    .into_iter()
                    .map(str::to_owned)
                    .collect(),
                ..Default::default()
            },
        );
        assert_eq!(
            stack_max_damage(&items, &ItemStack::new("test:capless_components", 1)),
            0
        );
        let mut capless = ItemStack::new("test:capless_components", 1);
        capless
            .data_mut()
            .set_other("minecraft:max_damage", Some(Tag::Int(20)));
        assert_eq!(stack_max_damage(&items, &capless), 20);
        let mut damage_only = ItemStack::new("minecraft:stick", 1);
        damage_only
            .data_mut()
            .set_other("minecraft:damage", Some(Tag::Int(3)));
        push_removal(&mut damage_only, "!minecraft:unbreakable");
        assert_eq!(stack_max_damage(&items, &damage_only), 0);
        let mut junk_cap = ItemStack::new("minecraft:stick", 1);
        junk_cap.data_mut().explicit_zero_damage = true;
        junk_cap
            .data_mut()
            .set_other("minecraft:max_damage", Some(Tag::String("20".into())));
        assert_eq!(stack_max_damage(&items, &junk_cap), 0);
        let mut unknown = ItemStack::new("test:no_such_item", 1);
        unknown
            .data_mut()
            .set_other("minecraft:damage", Some(Tag::Int(3)));
        push_entry(
            &mut unknown,
            "minecraft:lore",
            Tag::String("x".into()),
        );
        assert_eq!(stack_max_damage(&items, &unknown), 0);
        // DAMAGE decided without the prototype list (see
        // `damage_decided`): with UNBREAKABLE removed, a
        // DAMAGE removal beside it leaves modelled presence
        // as the only DAMAGE source — the prototype's own
        // DAMAGE entry lifts nothing — while the scalar,
        // the explicit zero, and `damage_set` alone each
        // still supply it. The explicit zero likewise
        // decides beside the prototype cap with no own
        // MAX_DAMAGE/DAMAGE entry at all, but a junk
        // canonical DAMAGE beside it negates it, so there
        // the prototype's DAMAGE entry must still be read.
        let mut removed_both = ItemStack::new("test:unbreakable", 1);
        push_removal(&mut removed_both, "!minecraft:unbreakable");
        push_removal(&mut removed_both, "!minecraft:damage");
        assert_eq!(stack_max_damage(&items, &removed_both), 0);
        removed_both.damage = 3;
        assert_eq!(stack_max_damage(&items, &removed_both), 20);
        removed_both.damage = 0;
        removed_both.data_mut().explicit_zero_damage = true;
        assert_eq!(stack_max_damage(&items, &removed_both), 20);
        let mut modelled_removed = ItemStack::new("minecraft:diamond_pickaxe", 1);
        (modelled_removed.damage, modelled_removed.extra) =
            decode_components(Some(&zero_damage));
        modelled_removed.data_mut().explicit_zero_damage = false;
        push_removal(&mut modelled_removed, "!minecraft:unbreakable");
        push_removal(&mut modelled_removed, "!minecraft:damage");
        assert_eq!(stack_max_damage(&items, &modelled_removed), 1561);
        let mut explicit_only = ItemStack::new("minecraft:diamond_pickaxe", 1);
        explicit_only.data_mut().explicit_zero_damage = true;
        push_removal(&mut explicit_only, "!minecraft:unbreakable");
        assert_eq!(stack_max_damage(&items, &explicit_only), 1561);
        let mut junk_explicit = ItemStack::new("test:unbreakable", 1);
        junk_explicit.data_mut().explicit_zero_damage = true;
        push_entry(
            &mut junk_explicit,
            "minecraft:damage",
            Tag::String("yes".into()),
        );
        push_removal(&mut junk_explicit, "!minecraft:unbreakable");
        assert_eq!(stack_max_damage(&items, &junk_explicit), 20);
        // The prototype scan's branches (see `prototype_has`):
        // DAMAGE declared before a trailing UNBREAKABLE still
        // vetoes a plain stack (the remaining entries are read
        // for the veto alone) and a worn one (DAMAGE decided
        // by the scalar, so only the veto is read), while an
        // UNBREAKABLE removal reads only the DAMAGE entry and
        // ignores that trailing veto. A MAX_DAMAGE component
        // entry with a zero cap field supplies no cap of its
        // own, and an own cap beside it still stands on the
        // prototype's DAMAGE entry.
        for (id, max_damage, components) in [
            (
                "test:scan_order",
                20,
                vec![
                    "damage",
                    "minecraft:custom_data",
                    "minecraft:lore",
                    "unbreakable",
                ],
            ),
            (
                "test:scan_capless",
                0,
                vec!["minecraft:max_damage", "minecraft:damage"],
            ),
        ] {
            std::sync::Arc::make_mut(&mut items.items).insert(
                id.into(),
                crate::items::ItemInfo {
                    id: id.into(),
                    max_damage,
                    components: components.into_iter().map(str::to_owned).collect(),
                    ..Default::default()
                },
            );
        }
        assert_eq!(
            stack_max_damage(&items, &ItemStack::new("test:scan_order", 1)),
            0
        );
        let mut worn_scan = ItemStack::new("test:scan_order", 1);
        worn_scan.damage = 3;
        assert_eq!(stack_max_damage(&items, &worn_scan), 0);
        let mut freed_scan = ItemStack::new("test:scan_order", 1);
        push_removal(&mut freed_scan, "!unbreakable");
        assert_eq!(stack_max_damage(&items, &freed_scan), 20);
        assert_eq!(
            stack_max_damage(&items, &ItemStack::new("test:scan_capless", 1)),
            0
        );
        let mut own_cap_scan = ItemStack::new("test:scan_capless", 1);
        own_cap_scan
            .data_mut()
            .set_other("minecraft:max_damage", Some(Tag::Int(20)));
        assert_eq!(stack_max_damage(&items, &own_cap_scan), 20);
        // The bare-id canonical key buffer boundary: a bare
        // path filling the stack buffer exactly (118 bytes
        // beside the `minecraft:` prefix) and one past it
        // (the allocating form) both resolve to the canonical
        // prototype, exactly as the short and long spellings
        // above do.
        for (fill, len) in [('a', 118), ('b', 119)] {
            let bare = fill.to_string().repeat(len);
            let key = format!("minecraft:{bare}");
            std::sync::Arc::make_mut(&mut items.items).insert(
                key.as_str().into(),
                crate::items::ItemInfo {
                    id: key.as_str().into(),
                    max_damage: 20,
                    components: ["minecraft:max_damage", "minecraft:damage"]
                        .into_iter()
                        .map(str::to_owned)
                        .collect(),
                    ..Default::default()
                },
            );
            assert_eq!(
                stack_max_damage(&items, &ItemStack::new(&bare, 1)),
                20,
                "{len}"
            );
        }
        // The id is read with no split beside the absent check
        // (see there): a trailing colon that is
        // the only colon is the absent empty path even under
        // a namespace the parse refuses (`Diamond:`), while a
        // second colon (`a:b:`) is merely an invalid path
        // whose own patch still counts; and a bare path
        // spelling the default namespace itself (`minecraft`,
        // `:minecraft`) is still the bare form, resolving to
        // the canonical `minecraft:minecraft` prototype, not
        // mistaken for the canonical spelling by its prefix.
        for (id, wanted) in [("Diamond:", 0), ("a:b:", 20)] {
            let mut stack = ItemStack::new(id, 1);
            stack.data_mut().explicit_zero_damage = true;
            stack
                .data_mut()
                .set_other("minecraft:max_damage", Some(Tag::Int(20)));
            assert_eq!(stack_max_damage(&items, &stack), wanted, "{id}");
        }
        std::sync::Arc::make_mut(&mut items.items).insert(
            "minecraft:minecraft".into(),
            crate::items::ItemInfo {
                id: "minecraft:minecraft".into(),
                max_damage: 20,
                components: ["minecraft:max_damage", "minecraft:damage"]
                    .into_iter()
                    .map(str::to_owned)
                    .collect(),
                ..Default::default()
            },
        );
        for id in ["minecraft", ":minecraft"] {
            assert_eq!(
                stack_max_damage(&items, &ItemStack::new(id, 1)),
                20,
                "{id}"
            );
        }
        // A DAMAGE removal with no valid own DAMAGE and no
        // modelled presence decides 0 on its own (see the
        // DAMAGE-removal exit), exactly as a MAX_DAMAGE
        // removal does: the prototype's DAMAGE, cap, or
        // veto and an own cap beside it lift nothing, junk
        // DAMAGE under any spelling supplies nothing, and
        // the explicit zero a junk canonical entry negates
        // is no modelled presence. Modelled presence beside
        // that same removal — the worn scalar, or the
        // explicit zero beside junk under a bare spelling —
        // still stands, on the prototype cap or the own cap.
        let mut junk_removed = ItemStack::new("minecraft:diamond_pickaxe", 1);
        junk_removed.data_mut().explicit_zero_damage = true;
        push_entry(
            &mut junk_removed,
            "minecraft:damage",
            Tag::String("yes".into()),
        );
        push_removal(&mut junk_removed, "!minecraft:damage");
        assert_eq!(stack_max_damage(&items, &junk_removed), 0);
        let mut bare_junk_removed = ItemStack::new("minecraft:stick", 1);
        bare_junk_removed
            .data_mut()
            .set_other("minecraft:max_damage", Some(Tag::Int(20)));
        push_entry(
            &mut bare_junk_removed,
            "damage",
            Tag::String("yes".into()),
        );
        push_removal(&mut bare_junk_removed, "!:damage");
        assert_eq!(stack_max_damage(&items, &bare_junk_removed), 0);
        bare_junk_removed.data_mut().explicit_zero_damage = true;
        assert_eq!(stack_max_damage(&items, &bare_junk_removed), 20);
        for id in ["test:unbreakable", "test:no_such_item"] {
            let mut removed = ItemStack::new(id, 1);
            removed
                .data_mut()
                .set_other("minecraft:max_damage", Some(Tag::Int(99)));
            push_removal(&mut removed, "!minecraft:damage");
            assert_eq!(stack_max_damage(&items, &removed), 0, "{id}");
            removed.damage = 3;
            let wanted = if id == "test:unbreakable" { 0 } else { 99 };
            assert_eq!(stack_max_damage(&items, &removed), wanted, "{id}");
        }
        let mut worn_removed = ItemStack::new("minecraft:diamond_pickaxe", 1);
        worn_removed.damage = 3;
        push_removal(&mut worn_removed, "!damage");
        assert_eq!(stack_max_damage(&items, &worn_removed), 1561);
        // `damage_decided` asks only cheap modelled presence
        // (see `modelled_cheap`): a `damage_set` standing
        // alone no longer narrows the prototype scan, so the
        // scan itself must still find the prototype DAMAGE
        // and the trailing veto behind it, an UNBREAKABLE
        // removal beside it still reads that DAMAGE entry
        // for the prototype cap, and where the prototype
        // declares no DAMAGE at all `has` still probes the
        // full modelled read and finds `damage_set` — while
        // the same lore-only patch without it stays
        // undamageable on that max-only prototype.
        let mut damage_set_scan = ItemStack::new("test:unbreakable", 1);
        (damage_set_scan.damage, damage_set_scan.extra) =
            decode_components(Some(&zero_damage));
        damage_set_scan.data_mut().explicit_zero_damage = false;
        assert_eq!(stack_max_damage(&items, &damage_set_scan), 0);
        push_removal(&mut damage_set_scan, "!minecraft:unbreakable");
        assert_eq!(stack_max_damage(&items, &damage_set_scan), 20);
        let mut damage_set_probe = ItemStack::new("test:max_only", 1);
        (damage_set_probe.damage, damage_set_probe.extra) =
            decode_components(Some(&zero_damage));
        damage_set_probe.data_mut().explicit_zero_damage = false;
        push_entry(
            &mut damage_set_probe,
            "minecraft:lore",
            Tag::String("x".into()),
        );
        assert_eq!(stack_max_damage(&items, &damage_set_probe), 20);
        let mut lore_only = ItemStack::new("test:max_only", 1);
        push_entry(&mut lore_only, "minecraft:lore", Tag::String("x".into()));
        assert_eq!(stack_max_damage(&items, &lore_only), 0);
        // An empty catalog has no prototype to resolve (see
        // the patch-alone/empty-catalog branch): the catalog-free production
        // shape — own MAX_DAMAGE beside the explicit zero,
        // no UNBREAKABLE removal — is still its own cap
        // under the canonical and bare spellings, an own
        // DAMAGE entry beside the cap likewise, a plain
        // durable id with no own patch stays undamageable,
        // and an own UNBREAKABLE still vetoes.
        let empty_catalog = Items::empty();
        for id in ["minecraft:diamond_pickaxe", "diamond_pickaxe"] {
            let mut stack = ItemStack::new(id, 1);
            stack.data_mut().explicit_zero_damage = true;
            stack
                .data_mut()
                .set_other("minecraft:max_damage", Some(Tag::Int(20)));
            assert_eq!(stack_max_damage(&empty_catalog, &stack), 20, "{id}");
            assert_eq!(
                stack_max_damage(&empty_catalog, &ItemStack::new(id, 1)),
                0,
                "{id}"
            );
            push_entry(
                &mut stack,
                "minecraft:unbreakable",
                Tag::Compound(Default::default()),
            );
            assert_eq!(stack_max_damage(&empty_catalog, &stack), 0, "{id}");
        }
        let mut own_pair = ItemStack::new("minecraft:stick", 1);
        own_pair
            .data_mut()
            .set_other("minecraft:max_damage", Some(Tag::Int(20)));
        own_pair
            .data_mut()
            .set_other("minecraft:damage", Some(Tag::Int(0)));
        assert_eq!(stack_max_damage(&empty_catalog, &own_pair), 20);
        // The absent spellings are recognised without parsing
        // the id (see there), on the empty-catalog path above
        // and on the patch-alone shortcut alike: every
        // enumerated spelling — and every trailing-colon empty
        // path, `..:`/`/:` included — answers 0 with its own
        // cap/DAMAGE beside it, while lookalikes that are real
        // or merely invalid ids (`test:air`, `a:b:`, an
        // uppercase id) keep the own cap exactly as the parsed
        // absent check read them.
        for id in [
            "",
            ":",
            "minecraft:",
            "test:",
            "..:",
            "/:",
            "air",
            ":air",
            "minecraft:air",
            "cave_air",
            ":cave_air",
            "minecraft:cave_air",
            "void_air",
            ":void_air",
            "minecraft:void_air",
        ] {
            let mut stack = ItemStack::new(id, 1);
            stack.data_mut().explicit_zero_damage = true;
            stack
                .data_mut()
                .set_other("minecraft:max_damage", Some(Tag::Int(20)));
            assert_eq!(stack_max_damage(&empty_catalog, &stack), 0, "{id}");
            push_entry(&mut stack, "minecraft:damage", Tag::Int(0));
            push_removal(&mut stack, "!minecraft:unbreakable");
            assert_eq!(stack_max_damage(&items, &stack), 0, "{id}");
        }
        for id in [
            "test:air",
            "test:cave_air",
            "test:void_air",
            "a:b:",
            "Diamond_Pickaxe",
            "minecraft:air2",
            "void_air2",
        ] {
            let mut stack = ItemStack::new(id, 1);
            stack.data_mut().explicit_zero_damage = true;
            stack
                .data_mut()
                .set_other("minecraft:max_damage", Some(Tag::Int(20)));
            assert_eq!(stack_max_damage(&empty_catalog, &stack), 20, "{id}");
            push_entry(&mut stack, "minecraft:damage", Tag::Int(0));
            push_removal(&mut stack, "!minecraft:unbreakable");
            assert_eq!(stack_max_damage(&items, &stack), 20, "{id}");
        }
        // The empty-catalog branch answers `damageable` from
        // the patch alone (see there), so its shapes pin
        // exactly that: a cap with no DAMAGE is undamageable,
        // junk UNBREAKABLE beside the pair vetoes nothing, a
        // MAX_DAMAGE removal beside a valid own cap removes
        // nothing, a junk cap beside DAMAGE is no capacity,
        // and modelled DAMAGE beside its removal still counts
        // while an own DAMAGE entry beside that removal does
        // not need it.
        let mut cap_only = ItemStack::new("minecraft:stick", 1);
        push_entry(&mut cap_only, "minecraft:max_damage", Tag::Int(20));
        assert_eq!(stack_max_damage(&empty_catalog, &cap_only), 0);
        let mut junk_veto = ItemStack::new("minecraft:stick", 1);
        push_entry(&mut junk_veto, "minecraft:max_damage", Tag::Int(20));
        push_entry(&mut junk_veto, "minecraft:damage", Tag::Int(0));
        push_entry(&mut junk_veto, "minecraft:unbreakable", Tag::Byte(0));
        assert_eq!(stack_max_damage(&empty_catalog, &junk_veto), 20);
        push_removal(&mut junk_veto, "!minecraft:max_damage");
        assert_eq!(stack_max_damage(&empty_catalog, &junk_veto), 20);
        let mut junk_cap = ItemStack::new("minecraft:stick", 1);
        push_entry(
            &mut junk_cap,
            "minecraft:max_damage",
            Tag::String("20".into()),
        );
        push_entry(&mut junk_cap, "minecraft:damage", Tag::Int(0));
        assert_eq!(stack_max_damage(&empty_catalog, &junk_cap), 0);
        let mut modelled_removed = ItemStack::new("minecraft:stick", 1);
        modelled_removed.data_mut().explicit_zero_damage = true;
        push_entry(
            &mut modelled_removed,
            "minecraft:max_damage",
            Tag::Int(20),
        );
        push_removal(&mut modelled_removed, "!minecraft:damage");
        assert_eq!(stack_max_damage(&empty_catalog, &modelled_removed), 20);
        // All three `damageable` questions at once, answered
        // through junk own payloads for every component (see
        // `has`): junk MAX_DAMAGE/UNBREAKABLE/DAMAGE supply
        // and remove nothing, so the pickaxe prototype's cap
        // and DAMAGE stand and no veto lands; a DAMAGE
        // removal beside the junk takes the prototype DAMAGE
        // away, and a valid UNBREAKABLE beside it vetoes.
        let mut junk_trio = ItemStack::new("minecraft:diamond_pickaxe", 1);
        push_entry(
            &mut junk_trio,
            "minecraft:max_damage",
            Tag::String("20".into()),
        );
        push_entry(&mut junk_trio, "minecraft:unbreakable", Tag::Byte(0));
        push_entry(
            &mut junk_trio,
            "minecraft:damage",
            Tag::String("yes".into()),
        );
        assert_eq!(stack_max_damage(&items, &junk_trio), 1561);
        push_removal(&mut junk_trio, "!minecraft:damage");
        assert_eq!(stack_max_damage(&items, &junk_trio), 0);
        let mut junk_trio_vetoed = ItemStack::new("minecraft:diamond_pickaxe", 1);
        push_entry(
            &mut junk_trio_vetoed,
            "minecraft:max_damage",
            Tag::String("20".into()),
        );
        push_entry(
            &mut junk_trio_vetoed,
            "minecraft:damage",
            Tag::String("yes".into()),
        );
        push_entry(
            &mut junk_trio_vetoed,
            "minecraft:unbreakable",
            Tag::Compound(Default::default()),
        );
        assert_eq!(stack_max_damage(&items, &junk_trio_vetoed), 0);
        // The default-namespace spelling is read from the id's
        // length against the parsed path's (see
        // `lookup_prototype`): canonical, bare, and `:path`
        // spellings of one item all resolve to the canonical
        // prototype when it exists (never the bare-keyed entry
        // beside it), and all three fall back to that bare
        // entry when no canonical prototype does.
        for (key, max_damage) in [
            ("minecraft:len_check", 20),
            ("len_check", 99),
            ("len_fallback", 33),
        ] {
            std::sync::Arc::make_mut(&mut items.items).insert(
                key.into(),
                crate::items::ItemInfo {
                    id: key.into(),
                    max_damage,
                    components: ["minecraft:max_damage", "minecraft:damage"]
                        .into_iter()
                        .map(str::to_owned)
                        .collect(),
                    ..Default::default()
                },
            );
        }
        for (id, wanted) in [
            ("minecraft:len_check", 20),
            ("len_check", 20),
            (":len_check", 20),
            ("minecraft:len_fallback", 33),
            ("len_fallback", 33),
            (":len_fallback", 33),
        ] {
            assert_eq!(stack_max_damage(&items, &ItemStack::new(id, 1)), wanted, "{id}");
        }
        fs::remove_dir_all(root).unwrap();
    }
}
