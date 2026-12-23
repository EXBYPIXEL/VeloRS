//! Banner pattern layers (`BannerPatternLayers`) and their NBT form.
//!
//! Bedrock status: this module is the single owner of the Bedrock
//! banner-pattern harmonisation below (`bedrock_pattern_entries` /
//! `bedrock_wire_pattern_entries` / `bedrock_patterns_nbt`: stored
//! pairs are long id + Horizon dye id, wire rows short code +
//! inverted colour, converted only here). Production callers:
//! `crates/horizon-items/src/item_data.rs` `bedrock_stack_nbt_bytes`
//! (item `Patterns` LE-NBT stamped onto inventory/station stacks by
//! `src/server.rs`) and `src/packets.rs`
//! `block_entity_nbt_bytes` (placed-banner `Patterns` network NBT);
//! both deleted their local `(pattern, dye)` -> wire copies in favour
//! of these. `src/server.rs` also routes the loom pattern item
//! (`bedrock_pattern_item_pattern_meta`, its Java-spelling-only local
//! table deleted), the loom selection/dye (`bedrock_loom_selected_pattern`
//! / `bedrock_dye_item_color`, server `LOOM_PATTERNS` + `dye_color`
//! tables deleted) and banner placement (`bedrock_banner_base_color`
//! + `bedrock_pattern_entries` stamped onto the block entity, which
//! previously kept the plain-white default) through this owner.
//! `src/containers.rs` loom slot acceptance (`is_banner_item` /
//! `is_dye_item` / pattern slot) and `src/server.rs` `loom_output`'s
//! banner check likewise delegate here (`bedrock_is_banner_item` /
//! `bedrock_is_dye_item` / `bedrock_is_pattern_item`); their local
//! suffix/colour tables (which admitted foreign namespaces and
//! `fake_banner_pattern`, and in the server any `*_banner` incl.
//! the placed forms) are deleted. Structure-materialised banner
//! block entities likewise take their `Base` from
//! `bedrock_banner_base_color_name` (the server's bed colour table,
//! whose unknown-colour default is red, no longer colours banners).
//! Breaking a placed banner likewise drops through
//! `bedrock_placed_banner_drop` (`src/server.rs` `break_block`
//! captures the entity before discarding it and stamps the drop's
//! meta + patterns; previously the generic block drop was a plain
//! meta-0 banner and the design died with the entity). Held-stack
//! designs resolve through `bedrock_held_banner_pattern_entries`
//! (side table, else stack-NBT `Patterns`, else the raid layers
//! a Bedrock `{Type: 1}` ominous banner implies), which loom
//! cap/output and placement both pass the held stack's NBT to.
//! Explicit stack-NBT `Patterns` outrank even the
//! `ominous_banner` name: that name only implies the raid
//! layers when the stack carries no design of its own, so a
//! customised ominous stack places/looms as written instead
//! of being replaced by the raid design. An empty
//! `Patterns` list is no design at all (like an empty side
//! table), so it does not erase the name / `{Type: 1}`
//! implication either.
//! Stack-NBT `Type`/`Color` are read as integer tags only:
//! a float/double tag is malformed Bedrock banner NBT and
//! invents neither the raid layers nor a pattern colour
//! (the generic numeric coercion truncated `1.9` to `1`).
//! The pattern-id / pattern-item / item-required tables are
//! single-owned here too (`BEDROCK_PATTERN_CODES` and
//! `BEDROCK_PATTERN_ITEMS`; the loom refusal list and both
//! pattern-item lookups derive from them), and dye-item
//! resolution delegates to the `firework` owner, Bedrock
//! legacy dye names included. Named dye / pattern items
//! are aux-0 items (the item table carries no other
//! variant): a nonzero meta on one refuses at loom output
//! instead of painting/applying as the named item, so the
//! generic `dye` / `banner_pattern` metas are the only
//! meta-carried forms. The Java component shape
//! (`layers_to_nbt` / `layers_from_nbt`, crate-visible only)
//! is consumed by horizon-items item_data. `PatternRef`
//! is likewise crate-visible only (no caller outside
//! horizon-items); `BannerLayer` is crate-visible too now
//! that `StackData::banner_patterns` is crate-visible.
//! Visibility audit (grep over `src/` + `crates/`, this file
//! excluded): every `pub` / `pub(crate)` surface has a caller
//! (below), but the two private layer round-trip conversions
//! (`layers_from_bedrock_patterns` /
//! `bedrock_entries_from_layers`, with their
//! `canonical_bedrock_wire_pattern` / `is_bedrock_pattern_code`
//! helpers) have no production caller at all -- only the tests
//! call them, as the reference oracle the direct conversions
//! are pinned against -- so they are `#[cfg(test)]`, not live
//! harmonisation. All twelve `pub` functions have
//! production callers outside the crate -- `src/server.rs`
//! (loom selection/dye/pattern-item, held entries, base
//! colour, placed drop), `src/containers.rs` (loom slot
//! acceptance) and `src/packets.rs` (wire entries) -- and
//! every `pub(crate)` surface (`PatternRef`/`id`,
//! `BannerLayer`/`new`/fields, `layers_to_nbt` /
//! `layers_from_nbt`, `bedrock_patterns_nbt`) is used by
//! `item_data` / `item_data::ingredient_components`.
//! (`PatternRef` is never named outside this file, but it
//! is the type of the crate-visible `BannerLayer::pattern`
//! field and `ingredient_components::ominous_layers`
//! calls `.pattern.id()` / reads `.color` -- that helper
//! is `allow(dead_code)` outside tests (only its cfg(test)
//! component-equality caller is live), so `id`/the fields
//! are test-chain surface, kept crate-visible only because
//! that compiled helper references them; neither can
//! demote further without editing that caller file.)
//! Dye-id inversion (Horizon white 0 .. black 15 <->
//! Bedrock black 0 .. white 15) delegates to the
//! `firework` owner (`bedrock_star_meta`, the same
//! involution); no `15 - x` copy remains here.
//! Not phone-proven; no PASS claim is made here.
use horizon_core::nbt::Tag;
use std::sync::Arc;

/// `BannerPattern`: a `banner_pattern` registry reference, or a direct holder
/// that carries its own `asset_id` and `translation_key`
/// (`BannerPattern.DIRECT_CODEC`, inline definitions allowed).
#[derive(Clone, Debug)]
pub(crate) enum PatternRef {
    /// A registry reference: the pattern's id.
    Id(Arc<str>),
    /// A direct holder: the definition the layer carries itself.
    Inline {
        /// `asset_id`, the texture under `entity/banner` and `entity/shield`.
        asset: Arc<str>,
        /// `translation_key`, the tooltip name's prefix.
        translation_key: Arc<str>,
    },
}
impl PatternRef {
    /// The registry id, when this is a reference (`None` for a direct holder,
    /// which no registry holds).
    pub(crate) fn id(&self) -> Option<&str> {
        match self {
            Self::Id(id) => Some(id),
            Self::Inline { .. } => None,
        }
    }
}

/// Equality/hash are by canonical `Identifier`, not by the stored spelling:
/// the crate-visible fields let a caller build `Id("brick")` (or an inline
/// `asset: "flower"`) while `BannerLayer::new` and `layers_from_nbt` store
/// `minecraft:bricks`, and stacking / ingredient comparison compares these
/// values directly — derived equality would call the same pattern two
/// different layers. A reference's legacy alias spellings (`brick` /
/// `field_masoned`, `bordure_indented`, the `*_charge` names) fold to the
/// canonical pattern id the Bedrock conversion already folds them to, so
/// an alias layer stacks and hashes as the identical canonical layer it
/// converts to on the wire; an inline `asset_id` is a texture path, not a
/// pattern id, and never folds. A codec-invalid id has no canonical form
/// and compares verbatim. A reference and a direct holder are never
/// equal, matching `Holder` (`Reference` vs `Direct`), even for the
/// same asset.
impl PartialEq for PatternRef {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Id(a), Self::Id(b)) => {
                // Identical spelling is trivially the same
                // canonical id, so skip both
                // canonicalisations (charset scan, alias
                // match, namespace strip) per side: the
                // stored form is canonical by construction,
                // so stacking compares usually meet exactly
                // this case, and a cloned layer even shares
                // the `Arc`. Any other spelling pair takes
                // the canonical comparison unchanged.
                Arc::ptr_eq(a, b)
                    || a == b
                    || canonical_pattern_ref_id(a)
                        == canonical_pattern_ref_id(b)
            }
            (
                Self::Inline {
                    asset: a,
                    translation_key: ka,
                },
                Self::Inline {
                    asset: b,
                    translation_key: kb,
                },
            ) => {
                // Same verbatim shortcut for the asset; the
                // key is judged first so a differing key
                // pays no canonicalisation at all.
                ka == kb
                    && (Arc::ptr_eq(a, b)
                        || a == b
                        || canonical_id(a) == canonical_id(b))
            }
            _ => false,
        }
    }
}
impl Eq for PatternRef {}
impl std::hash::Hash for PatternRef {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        // Must agree with `eq`: hash the canonical spelling, with the
        // variant discriminant so a reference never collides by
        // construction with a direct holder of the same asset.
        match self {
            Self::Id(id) => {
                0u8.hash(state);
                canonical_pattern_ref_id(id).hash(state);
            }
            Self::Inline {
                asset,
                translation_key,
            } => {
                1u8.hash(state);
                canonical_id(asset).hash(state);
                translation_key.hash(state);
            }
        }
    }
}

/// Whether `raw` is already in normalized `namespace:path` form
/// (lowercase identifier charset, non-empty namespace and path, one
/// colon): normalization is the identity on such a spelling, so
/// the decoder's guard below can store it as written. Anything
/// else (bare, uppercase, empty path, a second colon) takes the
/// allocating normalize path there. (`canonical_id` no longer
/// needs this scan: see its colon rule below.)
/// One pass over the bytes, not `split_once` plus a rescan
/// of each half: the split scanned for the colon and the
/// namespace check then scanned the namespace again. The state
/// is only whether the colon is behind us -- before it the
/// namespace charset (no `/`), after it the path charset
/// (which also refuses a second colon, as the split form's
/// path check did) -- and both halves must be non-empty.
fn is_canonical_id(raw: &str) -> bool {
    let bytes = raw.as_bytes();
    let mut colon = None;
    for (i, &b) in bytes.iter().enumerate() {
        match colon {
            None if b == b':' => {
                if i == 0 {
                    return false;
                }
                colon = Some(i);
            }
            None => {
                if !matches!(
                    b,
                    b'a'..=b'z' | b'0'..=b'9' | b'_' | b'.' | b'-'
                ) {
                    return false;
                }
            }
            Some(_) => {
                if !matches!(
                    b,
                    b'a'..=b'z' | b'0'..=b'9' | b'_' | b'.' | b'-' | b'/'
                ) {
                    return false;
                }
            }
        }
    }
    matches!(colon, Some(i) if i + 1 < bytes.len())
}

/// Whether a canonical-form spelling is also one the codec
/// accepts as written, so the decoder can store it (or its
/// alias fold) directly instead of allocating the normalized
/// `String` `valid_pattern_id` returns only to copy it into
/// the layer's `Arc` and drop it -- the saved form every
/// writer here emits is canonical, so that was one wasted
/// allocation per decoded layer. The one canonical-form
/// spelling the codec still rejects is the lone `..`
/// namespace (`Identifier` refuses it however valid its
/// bytes read); `canonical_id` above borrows it verbatim
/// either way, which is exact for equality/hash, but the
/// decoder must drop such a layer, so it needs this guard.
fn is_valid_canonical_id(raw: &str) -> bool {
    is_canonical_id(raw) && !raw.starts_with("..:")
}

/// The canonical spelling of a pattern id / `asset_id`, or the raw spelling
/// when `Identifier.CODEC` would reject it (no canonical form exists).
/// A spelling with a `:` past the first byte already IS that
/// canonical-or-verbatim form, so it borrows: `normalize_id`
/// returns an explicit-namespace spelling exactly as written
/// when the codec accepts it, and refuses it (leaving the raw
/// spelling here) when it does not -- either way the result is
/// `raw`. Only a bare or empty-namespace spelling (`border`,
/// `:border`) can gain the default `minecraft:` namespace, so
/// only those take the allocating normalize path. The charset
/// scan this replaces (`is_canonical_id`, still the decoder's
/// validity guard) walked every byte of the stored
/// `namespace:path` form hash/encode run this on, where a
/// `memchr` for the colon decides the same borrow; the
/// regression test pins this against `valid_pattern_id` over
/// every short spelling.
fn canonical_id(raw: &str) -> std::borrow::Cow<'_, str> {
    if matches!(raw.find(':'), Some(i) if i > 0) {
        return std::borrow::Cow::Borrowed(raw);
    }
    match valid_pattern_id(raw) {
        Some(id) => std::borrow::Cow::Owned(id),
        None => std::borrow::Cow::Borrowed(raw),
    }
}

/// The canonical spelling of a pattern *reference* id: `canonical_id`
/// plus the legacy alias fold the Bedrock conversion applies
/// (`canonical_bedrock_pattern`'s alias arms, without its wire-code
/// recognition — a short code is Bedrock wire form, not a Horizon
/// pattern id). Only the `minecraft` namespace folds: a foreign
/// `other:brick` is a datapack pattern of its own, not the vanilla
/// bricks pattern. References only — an inline `asset_id` naming
/// `brick` is a texture path and keeps its spelling.
fn canonical_pattern_ref_id(raw: &str) -> std::borrow::Cow<'_, str> {
    // The exact alias spellings (bare and namespaced) fold
    // to a fixed canonical id, so borrow that static
    // spelling instead of allocating it: equality/hash run
    // this per comparison, and the fold used to pay a
    // `format!` (plus, for the bare form, the normalize
    // allocation in `canonical_id`) only to build one of
    // these five constant strings. Other spellings of an
    // alias (`:brick`) still normalizes below and
    // folds through the same table.
    match raw {
        "brick" | "minecraft:brick" | "field_masoned"
        | "minecraft:field_masoned" => {
            return std::borrow::Cow::Borrowed("minecraft:bricks");
        }
        "bordure_indented" | "minecraft:bordure_indented" => {
            return std::borrow::Cow::Borrowed(
                "minecraft:curly_border",
            );
        }
        "creeper_charge" | "minecraft:creeper_charge" => {
            return std::borrow::Cow::Borrowed("minecraft:creeper");
        }
        "skull_charge" | "minecraft:skull_charge" => {
            return std::borrow::Cow::Borrowed("minecraft:skull");
        }
        "flower_charge" | "minecraft:flower_charge" => {
            return std::borrow::Cow::Borrowed("minecraft:flower");
        }
        _ => {}
    }
    let id = canonical_id(raw);
    let Some(bare) = id.strip_prefix("minecraft:") else {
        return id;
    };
    let folded = match bare {
        "brick" | "field_masoned" => "minecraft:bricks",
        "bordure_indented" => "minecraft:curly_border",
        "creeper_charge" => "minecraft:creeper",
        "skull_charge" => "minecraft:skull",
        "flower_charge" => "minecraft:flower",
        _ => return id,
    };
    std::borrow::Cow::Borrowed(folded)
}

/// `BannerPatternLayers.Layer`: a pattern and the dye name it is painted in.
#[derive(Clone, Debug)]
pub(crate) struct BannerLayer {
    pub(crate) pattern: PatternRef,
    pub(crate) color: Arc<str>,
}

/// Equality/hash are by canonical colour as well as canonical
/// pattern (see `PatternRef`): the legacy Bedrock name `silver`
/// is light gray everywhere else in this module (base colour,
/// dye item, Bedrock entries), but derived equality compared
/// the stored spelling verbatim, so a `silver` layer neither
/// stacked with nor hashed as the identical `light_gray` layer
/// it converts to on the wire.
impl PartialEq for BannerLayer {
    fn eq(&self, other: &Self) -> bool {
        self.pattern == other.pattern
            && fold_silver(&self.color) == fold_silver(&other.color)
    }
}
impl Eq for BannerLayer {}
impl std::hash::Hash for BannerLayer {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.pattern.hash(state);
        fold_silver(&self.color).hash(state);
    }
}
impl BannerLayer {
    /// A layer whose pattern is a registry reference. The id is stored in
    /// the same normalized form `layers_from_nbt` produces (`brick` ->
    /// `minecraft:bricks`, alias spellings folded), and the legacy
    /// Bedrock colour name `silver`
    /// folds to the Horizon dye name `light_gray` the same way, so a
    /// constructed layer equals its NBT round trip (stacking /
    /// ingredient comparison hash and compare these values). Storing
    /// `silver` verbatim made `layers_to_nbt` write a colour name
    /// `layers_from_nbt` then dropped as no dye, losing the layer
    /// on save/load while the Bedrock wire conversion kept it.
    /// An id `Identifier.CODEC` would reject is kept verbatim: this
    /// constructor cannot fail, and `layers_from_nbt` drops such a layer on
    /// read-back exactly as the codec fails it.
    pub(crate) fn new(pattern: &str, color: &str) -> Self {
        // One canonicalisation pass, not validate-then-
        // canonicalise: `canonical_pattern_ref_id` already
        // normalizes a valid id, folds a vanilla alias, and
        // returns a codec-invalid spelling verbatim (an exact
        // alias spelling is itself codec-valid, so no invalid
        // input can fold). The two-pass form allocated the
        // normalized id only to re-validate it.
        let pattern = Arc::from(&*canonical_pattern_ref_id(pattern));
        Self {
            pattern: PatternRef::Id(pattern),
            color: Arc::from(fold_silver(color)),
        }
    }
}

/// `Identifier.CODEC` validity for a pattern id / `asset_id`: normalized
/// (default `minecraft` namespace) with a non-empty path. `normalize_id`
/// alone accepts `""` and `"minecraft:"` (an empty path vacuously passes
/// its byte check); the codec rejects both, so they must fail the layer.
fn valid_pattern_id(raw: &str) -> Option<String> {
    let id = horizon_client_core::identifier::normalize_id(raw)?;
    let path = id.split_once(':').map(|(_, p)| p).unwrap_or("");
    (!path.is_empty()).then_some(id)
}

/// The `banner_patterns` NBT list of layers.
pub(crate) fn layers_to_nbt(layers: &[BannerLayer]) -> Tag {
    // `Identifier.CODEC` encodes the normalized id (`brick` ->
    // `minecraft:bricks`, alias spellings folded for a reference
    // but never for an inline `asset_id`). `BannerLayer::new`
    // already stores that form, but
    // the crate-visible fields let a caller build `PatternRef::Id("brick")` or an
    // inline `asset: "flower"` directly; encode must canonicalize those too,
    // or the saved form differs from what `layers_from_nbt` reads back and
    // from every other writer. The colour canonicalises the same
    // way: a struct-literal `silver` writes `light_gray`, the dye
    // name the decoder (and every Bedrock conversion here) reads,
    // instead of a name the decoder dropped as no dye. An id the
    // codec would reject is kept verbatim (this encode cannot
    // fail); the decoder drops that layer, exactly as the codec
    // fails it.
    let canonical = canonical_id;
    Tag::List(
        layers
            .iter()
            .map(|l| {
                // `Holder`'s encode: a reference writes its id, a direct holder
                // its own definition.
                let pattern = match &l.pattern {
                    PatternRef::Id(id) => {
                        Tag::String((&*canonical_pattern_ref_id(id)).into())
                    }
                    PatternRef::Inline {
                        asset,
                        translation_key,
                    } => Tag::compound([
                        ("asset_id", Tag::String((&*canonical(asset)).into())),
                        ("translation_key", Tag::String((&**translation_key).into())),
                    ]),
                };
                Tag::compound([
                    ("pattern", pattern),
                    ("color", Tag::String(fold_silver(&l.color).into())),
                ])
            })
            .collect(),
    )
}
/// Run `f` on a string tag's lossy text. The saved form
/// every writer here emits is short ASCII (a pattern id, a
/// dye name, a translation key), whose UTF-16 units are
/// their own UTF-8 bytes, so those decode into a stack
/// buffer instead of allocating the `String`
/// `to_string_lossy` built per field per layer only for
/// the caller to copy it into an `Arc` and drop it. A
/// longer or non-ASCII spelling -- an unpaired surrogate
/// included, whose lossy replacement the decoder's
/// validity checks then judge exactly as before -- takes
/// that allocating path unchanged. `None` for a tag that
/// is not a string.
fn with_tag_text<R>(
    tag: &Tag,
    f: impl FnOnce(&str) -> R,
) -> Option<R> {
    let Tag::String(text) = tag else {
        return None;
    };
    if text.0.len() <= 128 {
        let mut buf = [0u8; 128];
        let mut ascii = true;
        for (slot, &unit) in buf.iter_mut().zip(&text.0) {
            if unit > 0x7f {
                ascii = false;
                break;
            }
            *slot = unit as u8;
        }
        if ascii {
            let text =
                std::str::from_utf8(&buf[..text.0.len()])
                    .expect("ASCII units are UTF-8");
            return Some(f(text));
        }
    }
    Some(f(&text.to_string_lossy()))
}

pub(crate) fn layers_from_nbt(tag: Option<&Tag>) -> Vec<BannerLayer> {
    let Some(Tag::List(list)) = tag else {
        return Vec::new();
    };
    // The list codec's partial value keeps layers that decoded successfully;
    // `TagValueInput.read` returns that partial value on an error.
    let layer = |e: &Tag| -> Option<BannerLayer> {
        // One pass over the compound for both fields, not a
        // keyed lookup per field: each `Tag::get` encoded
        // its key into the owner's thread-local buffer and
        // searched the `BTreeMap`, and the saved layer
        // carries exactly `pattern` + `color`, so the pass
        // stops once both are in hand. Extra keys are
        // ignored and a non-compound entry drops, exactly
        // as the lookups judged them.
        let Tag::Compound(map) = e else {
            return None;
        };
        let mut pattern_tag = None;
        let mut color_tag = None;
        for (key, value) in map {
            if key == "pattern" {
                pattern_tag = Some(value);
            } else if key == "color" {
                color_tag = Some(value);
            }
            if pattern_tag.is_some() && color_tag.is_some() {
                break;
            }
        }
        let pattern_tag = pattern_tag?;
        // `RegistryFileCodec`: an identifier is a registry reference; anything
        // else is decoded with `BannerPattern.DIRECT_CODEC` (`asset_id`, then
        // `translation_key`) and becomes a direct holder.
        let pattern = match pattern_tag {
            // `Identifier.CODEC` rejects an invalid id, which fails the layer.
            // A legacy alias spelling folds to the canonical pattern
            // id, as in `BannerLayer::new` / encode / equality: a
            // saved `field_masoned` layer (the old loom's spelling)
            // reads back as the `bricks` layer it converts to on
            // the wire, not a distinct layer that neither stacks
            // with nor re-encodes as it.
            Tag::String(_) => PatternRef::Id(with_tag_text(
                pattern_tag,
                |id| -> Option<Arc<str>> {
                    // A codec-valid canonical spelling (the
                    // saved form) normalizes to itself, so
                    // store its alias fold directly; only a
                    // bare / defaulted / uppercase / invalid
                    // spelling pays the allocating
                    // normalize, whose refusal still fails
                    // the layer.
                    Some(if is_valid_canonical_id(id) {
                        Arc::from(
                            &*canonical_pattern_ref_id(id),
                        )
                    } else {
                        Arc::from(
                            &*canonical_pattern_ref_id(
                                &valid_pattern_id(id)?,
                            ),
                        )
                    })
                },
            )??),
            Tag::Compound(c) => {
                // The same one pass for the direct holder's
                // two fields, in place of two `get_str`
                // lookups (key encode + tree search each).
                let mut asset_tag = None;
                let mut key_tag = None;
                for (key, value) in c {
                    if key == "asset_id" {
                        asset_tag = Some(value);
                    } else if key == "translation_key" {
                        key_tag = Some(value);
                    }
                    if asset_tag.is_some()
                        && key_tag.is_some()
                    {
                        break;
                    }
                }
                // `Identifier.CODEC` rejects an invalid
                // `asset_id`; a canonical one stores as
                // written, without the normalized `String`
                // in between (see above). An inline asset
                // never alias-folds.
                let asset = with_tag_text(
                    asset_tag?,
                    |asset| -> Option<Arc<str>> {
                        Some(if is_valid_canonical_id(asset)
                        {
                            Arc::from(asset)
                        } else {
                            Arc::from(
                                valid_pattern_id(asset)?
                                    .as_str(),
                            )
                        })
                    },
                )??;
                PatternRef::Inline {
                    asset,
                    translation_key: with_tag_text(
                        key_tag?,
                        |key| Arc::from(key),
                    )?,
                }
            }
            _ => return None,
        };
        let color = with_tag_text(
            color_tag?,
            |color| -> Option<Arc<str>> {
                // The legacy Bedrock name `silver` folds
                // to light gray before validation, as at
                // every other entry point here: layers
                // this module itself encoded before the
                // fold (and Bedrock-shaped saves) carry
                // it, and dropping them lost a layer the
                // wire conversion would have kept. Any
                // other non-dye name still fails the
                // layer, as the codec does.
                let color = fold_silver(color);
                // The dye owner's direct match, not a
                // scan of its 16-row table: a non-dye
                // colour paid every string compare before
                // failing the layer, and a late dye
                // (`black`) nearly all of them. Its arms
                // are exactly the table's names (plus the
                // `silver` already folded above); the
                // regression test decodes every table
                // name so the two cannot drift apart here.
                if crate::firework::horizon_dye_id(color)
                    .is_none()
                {
                    return None;
                }
                Some(Arc::from(color))
            },
        )??;
        Some(BannerLayer { pattern, color })
    };
    // At most one layer per list entry, so size the output
    // once: collecting the `filter_map` (whose size hint's
    // lower bound is zero) grew the `Vec` from empty,
    // reallocating and copying the layers already decoded.
    let mut layers = Vec::with_capacity(list.len());
    layers.extend(list.iter().filter_map(layer));
    layers
}

// ---------------------------------------------------------------------------
// Bedrock harmonisation (single owner; the local copies in the
// former `src/server.rs` stack-NBT writer and `src/packets.rs`
// `block_entity_nbt_bytes` were deleted in favour of this).
//
// Stored pairs are `(long pattern id, Horizon dye id)` in
// application order: the bare path (`border`, `stripe_top`; saves
// also carry `minecraft:stripe_top`) and the `DYE_FIREWORK_COLORS`
// (Horizon `DyeColor`) order white 0 .. black 15. That is NOT the
// Bedrock wire form: on the item `Patterns` list and the placed
// banner block entity alike, `Pattern` is the short Bedrock code
// (`bo`, `ts`; PocketMine `BannerPatternTypeIdMap`) and `Color` /
// `Base` are the INVERTED dye id, black 0 .. white 15
// (`DyeColorIdMap::toInvertedId`). Writing the stored pair verbatim
// (the old copies, and this module before the wire split) sent
// pattern ids no Bedrock client knows in the opposite colour.
// `bedrock_wire_pattern_entries` / `bedrock_patterns_nbt` are the
// single stored->wire conversion both writers share; a stored pair
// already in wire form (short code) is recognised by its code and
// its colour un-inverted on the way in, so the conversion is
// idempotent. This module owns validation/canonicalisation
// for every pair form: a layer whose pattern
// is not a codec-valid `minecraft:` id (empty, malformed, or a
// foreign namespace), or whose dye id is past 15, drops instead
// of riding onto the wire verbatim. Application order is kept.
// ---------------------------------------------------------------------------

/// Long pattern id -> the short code the Bedrock `Patterns` NBT
/// actually carries (`Pattern: "bo"` for a border): the 42 loom
/// patterns, the 32 free plus the ten pattern-item ones. The
/// commands-only field pattern (`base`, wire `b`; the Horizon
/// datafix `PATTERN_IDS` table) is deliberately not in this
/// table, which also drives loom selection: it is a real layer
/// a command / structure / persisted banner can carry, so the
/// stored/wire conversion preserves it
/// (`canonical_bedrock_wire_pattern`), but it must never become
/// loom-selectable. Dropping it with the non-patterns deleted
/// that layer at held / placement / break-drop / wire time
/// even though persistence had kept it. A layer naming
/// anything else (`stone`, a plugin-invented id) is not a
/// banner pattern the client knows and must not ride the
/// wire verbatim.
/// Diagonal codes are `diagonal_left` = `ld`,
/// `diagonal_right` = `rud`, `diagonal_up_left` = `lud`,
/// `diagonal_up_right` = `rd` -- the same mapping the
/// Horizon datafix table carries (`crates/horizon-world`
/// `PATTERN_IDS`: `ld`/`rud`/`lud`/`rd`); this table
/// previously rotated all four, so every diagonal layer
/// rendered as a different diagonal on the Bedrock client
/// and wire rows read back as the wrong stored pattern.
const BEDROCK_PATTERN_CODES: [(&str, &str); 42] = [
    ("border", "bo"), ("bricks", "bri"), ("circle", "mc"),
    ("creeper", "cre"), ("cross", "cr"), ("curly_border", "cbo"),
    ("diagonal_left", "ld"), ("diagonal_right", "rud"),
    ("diagonal_up_left", "lud"), ("diagonal_up_right", "rd"),
    ("flower", "flo"), ("gradient", "gra"),
    ("gradient_up", "gru"), ("half_horizontal", "hh"),
    ("half_horizontal_bottom", "hhb"), ("half_vertical", "vh"),
    ("half_vertical_right", "vhr"), ("mojang", "moj"),
    ("rhombus", "mr"), ("skull", "sku"), ("small_stripes", "ss"),
    ("square_bottom_left", "bl"), ("square_bottom_right", "br"),
    ("square_top_left", "tl"), ("square_top_right", "tr"),
    ("straight_cross", "sc"), ("stripe_bottom", "bs"),
    ("stripe_center", "cs"), ("stripe_downleft", "dls"),
    ("stripe_downright", "drs"), ("stripe_left", "ls"),
    ("stripe_middle", "ms"), ("stripe_right", "rs"),
    ("stripe_top", "ts"), ("triangle_bottom", "bt"),
    ("triangle_top", "tt"), ("triangles_bottom", "bts"),
    ("triangles_top", "tts"), ("globe", "glb"), ("piglin", "pig"),
    ("flow", "flw"), ("guster", "gus"),
];

/// `BEDROCK_PATTERN_CODES` sorted by wire code, derived at
/// compile time from the single table above (no second
/// hand-kept copy to drift): wire-code resolution binary
/// searches this instead of scanning all 42 rows, the same
/// lookup the long-id form gets from the table's sorted
/// prefix (see `bedrock_pattern_row_by_long`).
const BEDROCK_PATTERN_CODES_BY_CODE: [(&str, &str); 42] = {
    let mut out = BEDROCK_PATTERN_CODES;
    let mut i = 0;
    while i < out.len() {
        let mut j = 0;
        while j + 1 < out.len() - i {
            // Byte-wise `str` order, spelled out: `Ord` for
            // `str` is not callable in a const context.
            let a = out[j].1.as_bytes();
            let b = out[j + 1].1.as_bytes();
            let mut k = 0;
            let mut greater = false;
            let mut decided = false;
            while k < a.len() && k < b.len() {
                if a[k] != b[k] {
                    greater = a[k] > b[k];
                    decided = true;
                    break;
                }
                k += 1;
            }
            if !decided {
                greater = a.len() > b.len();
            }
            if greater {
                let tmp = out[j];
                out[j] = out[j + 1];
                out[j + 1] = tmp;
            }
            j += 1;
        }
        i += 1;
    }
    out
};

/// The ten registry pattern items in legacy generic
/// `banner_pattern` aux order (creeper 0 .. globe 7, then
/// flow 8 / guster 9 -- the same order `src/registry.rs`
/// `AUX_FAMILIES` asserts for this family, 8/9 there labelled
/// unverified): `(Bedrock item name, pattern id it applies)`.
/// The single owner of that mapping: the named-item lookup,
/// the generic item's meta lookup and the loom's
/// item-required refusal list all derive from this table
/// instead of re-spelling it (three hand-kept copies before,
/// and the old server refusal list spelled
/// `field_masoned` / `bordure_indented` where the client
/// selects `bricks` / `curly_border`, letting those two
/// through item-free). Pattern ids, not item names: the
/// field-masoned item applies `bricks`, the
/// bordure-indented item `curly_border`.
const BEDROCK_PATTERN_ITEMS: [(&str, &str); 10] = [
    ("creeper_banner_pattern", "creeper"),
    ("skull_banner_pattern", "skull"),
    ("flower_banner_pattern", "flower"),
    ("mojang_banner_pattern", "mojang"),
    ("field_masoned_banner_pattern", "bricks"),
    ("bordure_indented_banner_pattern", "curly_border"),
    ("piglin_banner_pattern", "piglin"),
    ("globe_banner_pattern", "globe"),
    ("flow_banner_pattern", "flow"),
    ("guster_banner_pattern", "guster"),
];

/// The ten pattern ids that need their pattern item in the
/// loom's third slot; selecting one without the item produces
/// nothing. Keyed by long id, not item name (see above).
const ITEM_REQUIRED_PATTERNS: [&str; 10] = {
    let mut out = [""; 10];
    let mut i = 0;
    while i < out.len() {
        out[i] = BEDROCK_PATTERN_ITEMS[i].1;
        i += 1;
    }
    out
};

/// The pattern a pattern item applies, by bare item name:
/// the ten registry pattern items in both spellings the
/// server can hold (Bedrock `creeper_banner_pattern` and
/// the Java/Horizon `creeper_charge_banner_pattern`,
/// likewise skull/flower; the other seven agree), derived
/// from the single `BEDROCK_PATTERN_ITEMS` table. Exact
/// names only: a near-miss suffix (`evilbanner_pattern`)
/// or the generic `banner_pattern` (whose pattern rides
/// in the meta) is not a named pattern item. Shared by
/// the loom pattern-item lookup below and by
/// `canonical_bedrock_pattern`, so the item-name fold has
/// one owner.
fn pattern_item_pattern_bare(bare: &str) -> Option<&'static str> {
    // Java/Horizon charge spellings fold to the Bedrock
    // item names the single table carries.
    let bare = match bare {
        "creeper_charge_banner_pattern" => "creeper_banner_pattern",
        "skull_charge_banner_pattern" => "skull_banner_pattern",
        "flower_charge_banner_pattern" => "flower_banner_pattern",
        other => other,
    };
    BEDROCK_PATTERN_ITEMS
        .iter()
        .find(|(item, _)| *item == bare)
        .map(|(_, pattern)| *pattern)
}

/// Canonical long pattern id for a stored/selected pattern
/// spelling (pattern-item names, legacy charge spellings and
/// the short Bedrock wire codes all fold to the long id), or
/// `None` when it is not a Bedrock banner pattern at all.
/// `brick` is a legacy alias only: the Horizon registry id
/// (datafix `bri`) and the Bedrock long id are both `bricks`.
/// The full item names fold here at the Bedrock boundary
/// only, like the short codes: a selection naming the item
/// (`creeper_banner_pattern`) names the item-required
/// pattern it applies, so the loom refusal list catches it
/// instead of the caller falling through to its border
/// default, and a stored layer under the item name
/// canonicalises instead of dropping. As a Horizon layer
/// id the same spelling stays the distinct registry id it
/// names (equality/encode do not fold it).
fn canonical_bedrock_pattern(bare: &str) -> Option<&'static str> {
    // The alias / item-name fold and the table scan are
    // single-owned by `canonical_bedrock_wire_pattern_code`
    // below; this loom-facing form differs only in refusing
    // the commands-only field pattern (`base` / `b`), which
    // must never become loom-selectable. (The fold used to be
    // spelled out in both places, free to drift apart.)
    match bare {
        "base" | "b" => None,
        other => canonical_bedrock_wire_pattern_code(other)
            .map(|(long, _)| long),
    }
}

/// Canonical long pattern id for a stored/wire spelling,
/// including the commands-only field pattern (`base` stored,
/// `b` on the wire) the loom table above excludes: stored,
/// held, placed and dropped banners keep that layer, while
/// loom selection (which uses `canonical_bedrock_pattern`
/// alone) still refuses it. Test-oracle only (see the header
/// audit): production resolves through
/// `canonical_bedrock_wire_pattern_code` directly.
#[cfg(test)]
fn canonical_bedrock_wire_pattern(bare: &str) -> Option<&'static str> {
    canonical_bedrock_wire_pattern_code(bare).map(|(long, _)| long)
}

/// The table row for a long pattern id, by binary search:
/// the first 38 rows of `BEDROCK_PATTERN_CODES` are in
/// long-id order (the regression test pins that prefix
/// sorted), and only the four later patterns appended after
/// them (`globe` / `piglin` / `flow` / `guster`) sit outside
/// it, so they are the short linear tail. A stored long id
/// (the steady-state form every wire write resolves) used
/// to scan the table from `border` down -- the tail four
/// paid all 39-42 row comparisons, a miss all 42 -- where
/// the binary search plus tail needs at most ten. A future
/// pattern appended to the table lands in the tail and
/// still resolves; one inserted into the prefix must keep
/// it sorted or the pin fails.
fn bedrock_pattern_row_by_long(
    bare: &str,
) -> Option<(&'static str, &'static str)> {
    let (sorted, tail) = BEDROCK_PATTERN_CODES.split_at(38);
    if let Ok(i) =
        sorted.binary_search_by(|(long, _)| (*long).cmp(bare))
    {
        return Some(sorted[i]);
    }
    tail.iter().find(|(long, _)| *long == bare).copied()
}

/// The table row for a short wire code, by binary search
/// over the compile-time code-sorted copy above, instead
/// of scanning all 42 rows for a held stack's wire-form
/// `Patterns` rows.
fn bedrock_pattern_row_by_code(
    bare: &str,
) -> Option<(&'static str, &'static str)> {
    BEDROCK_PATTERN_CODES_BY_CODE
        .binary_search_by(|(_, code)| (*code).cmp(bare))
        .ok()
        .map(|i| BEDROCK_PATTERN_CODES_BY_CODE[i])
}

/// As above, with the short wire code beside the long id, in one
/// table lookup: the stored->wire writers need the code, and
/// resolving the long id first only to scan the table again for
/// its code (the old `bedrock_wire_pattern_entries`, over an
/// intermediate `Vec` of owned long ids) paid both scans plus a
/// `String` allocation per layer. A pattern-item name resolves
/// through its pattern's row; every other spelling (long id,
/// alias, wire code) matches its row directly. The input is
/// wire form exactly when it is spelled as the returned code:
/// no alias, item name or long id equals any code (the
/// regression test pins that over every row), so callers read
/// the colour direction off that equality instead of scanning
/// the table a second time for `is_bedrock_pattern_code`.
/// The spelling's form is known before the scan, so only the
/// column that can match is compared: every wire code is at
/// most three bytes and every long id, alias and pattern-item
/// name is longer (the regression test pins both sides of
/// that split over the tables), and only a pattern-item name
/// ends in `_banner_pattern`. The scan this replaces first
/// walked the ten pattern items for every layer, then
/// compared each row's long id AND code, so a stored long id
/// (the steady-state form) paid the item scan plus a code
/// comparison per row that its length already ruled out, and
/// a wire code paid the item scan plus a long-id comparison
/// per row likewise. Each column then resolves by binary
/// search (see the row helpers above) instead of scanning
/// its 42 rows.
fn canonical_bedrock_wire_pattern_code(
    bare: &str,
) -> Option<(&'static str, &'static str)> {
    match bare {
        "base" | "b" => return Some(("base", "b")),
        _ => {}
    }
    // Wire-code form: no long id, alias or item name is this
    // short, so only the code column can match.
    if bare.len() <= 3 {
        return bedrock_pattern_row_by_code(bare);
    }
    // Pattern-item form: no long id, alias or code carries
    // this suffix, so a miss here is a miss outright.
    if bare.ends_with("_banner_pattern") {
        let pattern = pattern_item_pattern_bare(bare)?;
        return bedrock_pattern_row_by_long(pattern);
    }
    let bare = match bare {
        "brick" | "field_masoned" => "bricks",
        "bordure_indented" => "curly_border",
        "creeper_charge" => "creeper",
        "skull_charge" => "skull",
        "flower_charge" => "flower",
        other => other,
    };
    bedrock_pattern_row_by_long(bare)
}

/// The bare pattern spelling of a stored/wire pair without
/// allocating, when it is already in the shape every writer
/// here emits: bare (`border`, `bo`, `field_masoned`) or
/// `minecraft:`-namespaced, lowercase identifier bytes only.
/// `None` means "take the allocating `valid_pattern_id` path",
/// not "invalid": codec-defaulted (`:circle`), uppercase,
/// dotted/slashed and foreign spellings keep exactly the
/// normalize-then-strip semantics they always had. A fast-path
/// spelling that names no pattern drops at the canonical
/// lookup, exactly as its normalized form did; one that names
/// a pattern is a spelling `valid_pattern_id` accepts as-is.
/// No separate colon scan guards the bare form: `:` is not in
/// the charset below, so the one charset scan already refuses
/// a foreign / defaulted / second-colon spelling (`other:bo`,
/// `:bo`, `minecraft:other:bo` all fail it) -- the bare form
/// every stored pair carries used to be scanned twice, once
/// for the colon and once for the charset.
fn fast_bedrock_bare(pattern: &str) -> Option<&str> {
    let bare = match pattern.strip_prefix("minecraft:") {
        Some(rest) => rest,
        None => pattern,
    };
    (!bare.is_empty()
        && bare
            .bytes()
            .all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'_')))
    .then_some(bare)
}

/// Whether a bare spelling is a short Bedrock wire code (as
/// opposed to a long stored id): wire-form pairs carry the
/// inverted colour, stored pairs the Horizon dye id, and the
/// code is the discriminator between the two. The field
/// pattern's wire code `b` counts, like every loom code.
/// Test-oracle only (see the header audit): production reads
/// the wire form off the resolved code's equality instead.
#[cfg(test)]
fn is_bedrock_pattern_code(bare: &str) -> bool {
    bare == "b" || bedrock_pattern_row_by_code(bare).is_some()
}

/// Bare name at the Bedrock boundary: bare, exactly
/// `minecraft:<name>`, or the empty-namespace spelling
/// `:<name>` -- `Identifier` defaults an empty namespace to
/// `minecraft` exactly as it defaults a bare name (the stored
/// pattern conversion above already accepts `:border` through
/// `valid_pattern_id`), so refusing it here alone made a
/// codec-valid vanilla stack/selection (`:red_banner`,
/// `:border`) a non-banner / unknown pattern at every Bedrock
/// entry point while its bare and namespaced spellings
/// resolved. A foreign namespace (or a second colon,
/// `minecraft:other:red_banner`, `:other:red_banner`) is not
/// a vanilla name, however its suffix reads. The single
/// namespace parser for every Bedrock entry point below (loom
/// selection, dye / pattern / banner items, placed base
/// colour) -- each used to re-spell this match, and the copies
/// that omitted the second-colon guard relied on exact-name
/// matching downstream to refuse.
fn bedrock_short(name: &str) -> Option<&str> {
    match name.split_once(':') {
        Some(("" | "minecraft", rest)) if !rest.contains(':') => {
            Some(rest)
        }
        Some(_) => None,
        None => Some(name),
    }
}

/// Whether a loom selection names one of the ten patterns that
/// need their pattern item slotted (aliases included:
/// `field_masoned` selects `bricks`). The loom refuses such a
/// selection outright when no item is slotted, instead of
/// falling back to its default pattern.
pub fn bedrock_pattern_requires_item(selected: &str) -> bool {
    bedrock_short(selected)
        .and_then(canonical_bedrock_pattern)
        .is_some_and(|p| ITEM_REQUIRED_PATTERNS.contains(&p))
}

/// A loom selection with no pattern item slotted: the free
/// pattern it names (bare or `minecraft:`-namespaced, aliases
/// canonicalised), or `None` for an item-required pattern, an
/// unknown id, or a foreign namespace (the caller then keeps
/// its empty-selection default).
pub fn bedrock_loom_selected_pattern(
    selected: &str,
) -> Option<&'static str> {
    let pattern =
        canonical_bedrock_pattern(bedrock_short(selected)?)?;
    (!ITEM_REQUIRED_PATTERNS.contains(&pattern)).then_some(pattern)
}

/// A dye item -> stored pattern dye id (Horizon order, white 0
/// .. black 15; the wire `Color` inverts it at write time): `{dye}_dye` by name, the dye-source items (bone meal,
/// ink sac, lapis, cocoa, cactus green, rose red, dandelion
/// yellow, silver dye), and the legacy generic `dye`, whose
/// aux is the REVERSED order (black 0 .. white 15, plus the
/// 16..=19 black/brown/blue/white forms) -- passing meta
/// through, as the old server copy did, painted the opposite
/// colour, and meta past 19 invented a dye id the wire then
/// dropped after it had consumed a loom layer slot. The
/// named forms are aux-0 items, so a nonzero meta on one
/// is no vanilla variant and refuses instead of painting
/// as the named dye. Foreign namespaces and non-dyes
/// refuse.
pub fn bedrock_dye_item_color(item_name: &str, meta: u32) -> Option<u32> {
    let short = bedrock_short(item_name)?;
    // Delegate to `firework::horizon_dye_id_for_item_meta`,
    // the single owner of dye-stack resolution: the legacy
    // generic `dye` aux table (0..=15 reversed, 16..=19
    // extras) and the named forms (`{colour}_dye`, bone
    // meal / ink sac / lapis / cocoa, and the Bedrock legacy
    // names cactus_green / rose_red / dandelion_yellow /
    // silver_dye, aux-0 only). The aux table used to be
    // re-spelled here beside that owner (the duplicate
    // remainder `firework.rs` recorded), so the loom and
    // the firework/crafting dye boundaries could drift
    // apart; only the namespace guard is banner-local.
    crate::firework::horizon_dye_id_for_item_meta(short, meta)
}

/// Bedrock `(pattern id, dye id)` pairs -> banner layers, dropping
/// entries the Bedrock wire form cannot represent (see above).
/// Test-only reference oracle (see the header audit): no
/// production caller; the direct entry conversions are pinned
/// against this layer round trip in the tests.
#[cfg(test)]
fn layers_from_bedrock_patterns(
    patterns: &[(String, u32)],
) -> Vec<BannerLayer> {
    patterns
        .iter()
        .filter_map(|(pattern, dye)| {
            let id = valid_pattern_id(pattern)?;
            // A short-code pair is already wire form: its colour
            // is the inverted Bedrock id (black 0 .. white 15),
            // so un-invert it into the Horizon dye id. A long-id
            // pair is stored form and already Horizon-ordered.
            // (Stack-NBT `Patterns` rows, whose colour is wire
            // whatever spelling the pattern carries, resolve
            // through `bedrock_pattern_entries_colored` instead:
            // their consumer wants entries, not layers.)
            let dye = if is_bedrock_pattern_code(
                id.strip_prefix("minecraft:")?,
            ) {
                crate::firework::bedrock_star_meta(*dye)?
            } else {
                *dye
            };
            let color = crate::firework::DYE_FIREWORK_COLORS
                .get(dye as usize)
                .map(|(name, _)| *name)?;
            // The pattern-item names are not pattern ids: the
            // field-masoned item applies `bricks`, the
            // bordure-indented item `curly_border` (the loom's
            // own pattern table carries those ids), and the
            // Java charge items apply `creeper` / `skull` /
            // `flower`. Layers stored under the item names
            // (the old loom wrote them verbatim) canonicalise
            // to the long ids here instead of riding onto the
            // wire as pattern ids no client knows. The legacy
            // `brick` spelling is the same case: the long id
            // is `bricks`, so such a layer must not ride out
            // as `brick`.
            let bare = canonical_bedrock_wire_pattern(
                id.strip_prefix("minecraft:")?)?;
            Some(BannerLayer::new(
                &format!("minecraft:{bare}"), color))
        })
        .collect()
}

/// Horizon banner layers -> canonical stored `(long pattern id,
/// Horizon dye id)` entries, in application order. This is the
/// reverse of [`layers_from_bedrock_patterns`]: legacy
/// spellings fold to the long ids (`brick` -> `bricks`,
/// `bordure_indented` -> `curly_border`), a direct holder
/// contributes its `asset_id` (`flower` -> `flower`), and the
/// legacy Bedrock colour name
/// `silver` folds to light gray. A layer the Bedrock wire form
/// cannot represent drops instead of riding verbatim: a foreign
/// namespace (a datapack pattern texture no Bedrock client holds),
/// a codec-valid id that is not a banner pattern (`stone`), or a
/// colour naming no dye. Test-only reference oracle (see the
/// header audit), like its reverse above.
#[cfg(test)]
fn bedrock_entries_from_layers(
    layers: &[BannerLayer],
) -> Vec<(String, u32)> {
    layers
        .iter()
        .filter_map(|layer| {
            let raw = match &layer.pattern {
                PatternRef::Id(id) => &**id,
                PatternRef::Inline { asset, .. } => &**asset,
            };
            let id = valid_pattern_id(raw)?;
            let bare = canonical_bedrock_wire_pattern(
                id.strip_prefix("minecraft:")?)?;
            let color = fold_silver(&layer.color);
            let dye = crate::firework::horizon_dye_id(color)?;
            Some((bare.to_string(), dye))
        })
        .collect()
}

/// The canonical stored `(long pattern id, Horizon dye id)`
/// entries for `patterns`, in application order; wire-form
/// (short-code) pairs normalise back to stored form here.
/// This is the hot stored->canonical path (every wire write,
/// placed drop and held-banner resolution runs it), so it
/// validates/canonicalises directly instead of round-tripping
/// through the Horizon layer form: that round trip built a
/// `BannerLayer` per entry (`format!` + two `Arc` allocations),
/// re-validated the id it had just canonicalised, and scanned
/// the dye table back to the id it started from, only to
/// return the pair this function already holds. The checks
/// are exactly the round trip's: codec-valid `minecraft:` id,
/// a known pattern (aliases / item names / wire codes / the
/// field pattern fold to the long id), and a dye id naming a
/// dye after un-inverting a wire-form colour; anything else
/// drops, order kept.
fn bedrock_pattern_entries(
    patterns: &[(String, u32)],
) -> Vec<(String, u32)> {
    bedrock_pattern_entries_colored(patterns, false)
}

/// As above, but `color_is_wire` says every pair's colour is
/// the inverted Bedrock id whatever spelling its pattern
/// carries: stack-NBT `Patterns` rows are wire form by
/// definition, so a row spelled with the long id / an alias /
/// a pattern-item name (`border`, `field_masoned`) still
/// carries the inverted `Color`. Judging those rows by the
/// stored-pair discriminator (short code = wire, long id =
/// stored) read their colour in Horizon order and placed /
/// loomed the opposite colour. Held-stack resolution used to
/// run these rows through the layer round trip
/// (`layers_from_bedrock_patterns_colored` +
/// `bedrock_entries_from_layers`) even though it wants
/// entries, paying a `format!`, two `Arc`s and two
/// `valid_pattern_id` allocations per row to return the pair
/// it started from; this is that conversion directly, with
/// exactly the round trip's checks and refusals.
fn bedrock_pattern_entries_colored(
    patterns: &[(String, u32)],
    color_is_wire: bool,
) -> Vec<(String, u32)> {
    // The output holds at most one entry per input pair, so
    // size it once: collecting the `filter_map` (whose size
    // hint's lower bound is zero) grew the `Vec` from empty,
    // reallocating and copying the owned ids already pushed.
    let mut entries = Vec::with_capacity(patterns.len());
    entries.extend(patterns.iter().filter_map(|(pattern, dye)| {
        bedrock_pattern_entry(pattern, *dye, color_is_wire)
    }));
    entries
}

/// One `(pattern, dye)` pair -> its canonical stored entry,
/// or `None` when the Bedrock wire form cannot represent
/// it. Shared by the pair conversion above and by
/// held-stack resolution, which feeds each stack-NBT
/// `Patterns` row's borrowed `Pattern` text straight in:
/// materialising the rows first built an intermediate
/// `Vec<(String, u32)>` only for the conversion to walk
/// it again and drop it, and reading the text with
/// `Tag::as_string` allocated a `String` per row (UTF-16
/// to UTF-8) only for this conversion to judge and drop
/// it -- the writer-shaped row is short ASCII, so
/// `with_tag_text` decodes it on the stack instead. A
/// spelling `as_string` refused outright (an unpaired
/// surrogate) lossy-decodes to the replacement character
/// there, which names no pattern and drops here exactly
/// as the refusal did.
fn bedrock_pattern_entry(
    pattern: &str,
    dye: u32,
    color_is_wire: bool,
) -> Option<(String, u32)> {
    // Borrow the bare spelling when it is already in
    // writer shape; only codec-defaulted / foreign /
    // malformed spellings allocate the normalized id.
    let owned;
    let bare_raw = match fast_bedrock_bare(pattern) {
        Some(bare) => bare,
        None => {
            owned = valid_pattern_id(pattern)?;
            owned.strip_prefix("minecraft:")?
        }
    };
    // One lookup yields the long id and its wire
    // code; the pair is wire form exactly when spelled
    // as that code (see the helper), so the colour
    // direction needs no second lookup.
    let (bare, code) =
        canonical_bedrock_wire_pattern_code(bare_raw)?;
    // A short-code pair is already wire form: its
    // colour is the inverted Bedrock id, so
    // un-invert it (refusing past 15); a long-id
    // pair is stored form, Horizon-ordered, and a
    // dye past 15 names no dye. Wire rows
    // (`color_is_wire`) un-invert whatever spelling
    // the pattern carries.
    let dye = if color_is_wire || bare_raw == code {
        crate::firework::bedrock_star_meta(dye)?
    } else if (dye as usize)
        < crate::firework::DYE_FIREWORK_COLORS.len()
    {
        dye
    } else {
        return None;
    };
    Some((bare.to_string(), dye))
}

/// The canonical stored pattern entries a HELD banner item
/// carries, in priority order: its side-table patterns, else
/// the `Patterns` rows in its own stack NBT (wire form, short
/// code + inverted colour -- a captain's dropped banner and
/// any catalog/give stack carry their design only there),
/// else the eight raid layers an ominous banner implies.
/// Bedrock has no `ominous_banner` item: the creative stack
/// is the plain white `banner` (meta 15) whose item NBT is
/// `{Type: 1}` (`Type: 0` on every other banner), so keying
/// the raid layers off the Java item name alone never fired
/// on a real held stack -- placement stamped a plain white
/// banner and the loom's 6-layer cap counted 0, letting it
/// add a layer over (and, on output, replace) a design it
/// could not see. The name form still resolves for
/// Java-shaped stacks. Explicit patterns win over the
/// implied layers, and a present-but-unrepresentable
/// `Patterns` list does not resurrect them; malformed NBT
/// invents nothing. Production callers: `src/server.rs`
/// banner placement (stamps these onto the block entity)
/// and `loom_output` (cap + output side), both passing the
/// held stack's NBT beside the side table.
pub fn bedrock_held_banner_pattern_entries(
    item_name: &str,
    patterns: &[(String, u32)],
    stack_nbt: Option<&[u8]>,
) -> Vec<(String, u32)> {
    // A non-banner stack carries no banner design, however
    // its side table / stack NBT reads: the `{Type: 1}`
    // branch below already refused a shield, but the
    // side-table and explicit-`Patterns` branches returned
    // a design for any item name, so a shield/stone stack
    // with banner-shaped NBT invented layers placement
    // would stamp onto a banner entity. The placed forms
    // (`standing_banner` / `wall_banner`, dye-named or not)
    // still count as banners here, as at base-colour
    // resolution; only names naming no banner at all refuse.
    // This one predicate gates every branch below (side
    // table, stack `Patterns`, and the `{Type: 1}` raid
    // implication): the `Type` branch used to re-check
    // `bedrock_is_banner_item` alone, so a placed-form stack
    // (`red_wall_banner` / `standing_banner`) kept its side /
    // NBT design yet lost the raid layers its `Type: 1`
    // implies, placing plain where the plain `banner` form
    // of the same stack placed the full design. The
    // base-colour predicate alone is that union:
    // `bedrock_is_banner_item` is a subset of it (the plain
    // and ominous banners and every dye-named banner,
    // `silver_banner` included, all resolve a `Base` at
    // meta 0), and the placed forms are exactly what it
    // adds. Checking both re-parsed the namespace and
    // re-scanned the dye table on every held resolution
    // (placement, loom cap and loom output alike); the
    // regression test pins the subset relation over every
    // dye and banner form so the two cannot drift apart.
    if bedrock_banner_base_color(item_name, 0).is_none() {
        return Vec::new();
    }
    if !patterns.is_empty() {
        return bedrock_pattern_entries(patterns);
    }
    // Explicit stack-NBT `Patterns` are the held design and
    // outrank every implied form below -- including the
    // `ominous_banner` name, which used to be checked first
    // and replaced a customised ominous stack's own layers
    // with the raid design at placement / loom output. The
    // name (and `{Type: 1}`) only imply the raid layers
    // when the stack carries no `Patterns` of its own; a
    // present-but-unrepresentable `Patterns` (bogus rows, or
    // not a list at all) does not resurrect them. Malformed
    // NBT invents nothing, but neither does it erase what
    // the item name alone implies. An empty `Patterns` list
    // likewise carries no design -- the same absence an
    // empty side table is above -- so it falls through to
    // the implied forms instead of suppressing them: a
    // `{Type: 1, Patterns: []}` stack placed plain white
    // and loomed under a cap that counted 0, exactly the
    // failure the `Type` branch exists to prevent.
    // Integer tags only: `Tag::as_i64` also coerces
    // float/double by truncation, so a malformed
    // `{Type: 1.9}` stack (or a `Color: 1.9` pattern row)
    // invented the raid layers / a colour no Bedrock
    // writer emits. Bedrock writes both as ints.
    fn int_tag(tag: &Tag) -> Option<i64> {
        match tag {
            Tag::Byte(v) => Some(i64::from(*v)),
            Tag::Short(v) => Some(i64::from(*v)),
            Tag::Int(v) => Some(i64::from(*v)),
            Tag::Long(v) => Some(*v),
            _ => None,
        }
    }
    let root = stack_nbt
        .filter(|n| !n.is_empty())
        .and_then(|bytes| {
            horizon_core::nbt::read_bedrock_named_exact(
                bytes,
                horizon_core::nbt::Limits::default(),
            )
            .ok()
        });
    if let Some(root) = &root {
        if let Some(patterns_tag) = root.tag.get("Patterns") {
            let Some(rows) = patterns_tag.as_list() else {
                return Vec::new();
            };
            if !rows.is_empty() {
                // Stack-NBT rows are wire form: `Color` is
                // inverted even when `Pattern` is spelled
                // with the long id / an alias instead of
                // the short code. Feed each row's borrowed
                // `Pattern` text straight into the
                // single-pair conversion (output sized
                // once for the row count) instead of
                // materialising an intermediate `Vec` of
                // pairs for it to re-walk and drop, or
                // allocating the text with `as_string`
                // only to judge and drop it (see
                // `bedrock_pattern_entry`).
                let mut entries =
                    Vec::with_capacity(rows.len());
                entries.extend(rows.iter().filter_map(|row| {
                    let color =
                        u32::try_from(int_tag(
                            row.get("Color")?,
                        )?)
                        .ok()?;
                    with_tag_text(
                        row.get("Pattern")?,
                        |pattern| {
                            bedrock_pattern_entry(
                                pattern, color, true,
                            )
                        },
                    )?
                }));
                return entries;
            }
            // Empty list: no design of its own, fall
            // through to the name / `Type` implication.
        }
    }
    // The raid rows are already canonical stored pairs
    // (long id + Horizon dye id), so they return as built:
    // running them through `bedrock_pattern_entries` was
    // the identity conversion, paying a second `Vec`, a
    // charset scan, a table lookup and a fresh `String`
    // per layer to hand back the rows it was given. The
    // regression test pins that identity
    // (`bedrock_pattern_entries` over the raid rows is the
    // rows themselves), so a future non-canonical raid row
    // fails there instead of riding out unconverted here.
    if bedrock_short(item_name) == Some("ominous_banner") {
        return crate::item_data::bedrock_ominous_banner_patterns();
    }
    if let Some(root) = &root {
        // The gate above already refused every non-banner,
        // so the `Type` implication needs no second check.
        if root.tag.get("Type").and_then(int_tag) == Some(1) {
            return crate::item_data::bedrock_ominous_banner_patterns();
        }
    }
    Vec::new()
}

/// The exact rows both Bedrock `Patterns` writers emit (item NBT
/// via `bedrock_patterns_nbt`, placed-banner block entity in
/// `src/packets.rs`): `(short pattern code, inverted colour id
/// black 0 .. white 15)` in application order. This is the only
/// stored->wire conversion; writing stored entries directly sent
/// long ids (`border`) no client knows, in the opposite colour.
pub fn bedrock_wire_pattern_entries(
    patterns: &[(String, u32)],
) -> Vec<(String, u32)> {
    // The output is sized once, as in
    // `bedrock_pattern_entries_colored`: collecting the
    // `filter_map` grew it from empty, reallocating and
    // copying the owned codes already pushed.
    let mut entries = Vec::with_capacity(patterns.len());
    entries.extend(
        bedrock_wire_code_entries(patterns)
            .map(|(code, dye)| (code.to_string(), dye)),
    );
    entries
}

/// The stored->wire conversion as borrowed rows
/// `(short code, inverted colour)`, shared by both writers
/// above/below: `bedrock_wire_pattern_entries` owns the code
/// per row for its caller, `bedrock_patterns_nbt` writes it
/// straight into the tag. The NBT writer used to run the
/// owned conversion first, building an intermediate `Vec`
/// holding a `String` per layer only to copy each code into
/// its compound and drop the `Vec`.
/// Fused, not a round trip through
/// `bedrock_pattern_entries`: that built an intermediate
/// `Vec` holding an owned long id per layer, then scanned
/// the code table again for each and un-inverted a wire
/// colour only to re-invert it. Here one scan yields the
/// code directly and the colour converts once -- a pair
/// already spelled as its wire code keeps its (validated)
/// inverted colour, every other spelling (long id, alias,
/// pattern-item name, the field pattern's `base`) inverts
/// its Horizon dye id. Same checks and refusals as the
/// round trip: codec-valid `minecraft:` id, a known
/// pattern, a dye id naming a dye; order kept. The
/// regression tests pin this against the stored entries
/// over every row, alias and refusal, and the NBT rows
/// against the owned wire entries.
fn bedrock_wire_code_entries<'a>(
    patterns: &'a [(String, u32)],
) -> impl Iterator<Item = (&'static str, u32)> + 'a {
    patterns.iter().filter_map(|(pattern, dye)| {
        let owned;
        let bare_raw = match fast_bedrock_bare(pattern) {
            Some(bare) => bare,
            None => {
                owned = valid_pattern_id(pattern)?;
                owned.strip_prefix("minecraft:")?
            }
        };
        let (_, code) =
            canonical_bedrock_wire_pattern_code(bare_raw)?;
        let wire_dye = if bare_raw == code {
            ((*dye as usize)
                < crate::firework::DYE_FIREWORK_COLORS.len())
            .then_some(*dye)?
        } else {
            crate::firework::bedrock_star_meta(*dye)?
        };
        Some((code, wire_dye))
    })
}

/// The Bedrock item `Patterns` list tag: `{Color: int, Pattern:
/// string}` compounds in wire form (short code, inverted colour)
/// and application order (empty list when no entry survives
/// validation; callers omit the tag then). Rows come from the
/// borrowed conversion directly (see
/// `bedrock_wire_code_entries`), sized once for the input.
pub(crate) fn bedrock_patterns_nbt(patterns: &[(String, u32)]) -> Tag {
    let mut rows = Vec::with_capacity(patterns.len());
    rows.extend(bedrock_wire_code_entries(patterns).map(
        |(code, dye)| {
            Tag::compound([
                ("Color", Tag::Int(dye as i32)),
                ("Pattern", Tag::String(code.into())),
            ])
        },
    ));
    Tag::List(rows)
}

/// The pattern a loom pattern item applies, by item name and
/// meta: the ten registry pattern items, in both spellings the
/// server can hold -- Bedrock `creeper_banner_pattern` (what
/// the client/inventory table carries) and the Java/Horizon
/// `creeper_charge_banner_pattern` (likewise `skull_charge_` /
/// `flower_charge_`; the other seven agree) -- plus the legacy
/// generic `banner_pattern` item, whose pattern rides in the
/// item meta (aux order creeper 0 .. globe 7, then flow 8 /
/// guster 9 -- the same order `src/registry.rs` `AUX_FAMILIES`
/// asserts for this family, 8/9 there labelled unverified).
/// Exact names only, `minecraft:` or bare: a foreign namespace
/// or a near-miss suffix (`evilbanner_pattern`) is not a
/// pattern item. The old server-local copy knew only the Java
/// charge spellings and missed `bordure_indented` /
/// `field_masoned`, so no Bedrock pattern item ever matched in
/// the loom; it was deleted in favour of this owner. The loom
/// slot accepts the generic item (`src/containers.rs` slot 2),
/// but the name-only lookup refused it, so a generic pattern
/// item could be parked in the loom yet never produce output.
/// A named pattern item is an aux-0 item (its name already
/// carries the pattern), so a nonzero meta on one is no
/// vanilla variant and refuses; meta past 9 on the generic
/// item likewise refuses instead of inventing a pattern.
pub fn bedrock_pattern_item_pattern_meta(
    item_name: &str,
    meta: u32,
) -> Option<&'static str> {
    // The namespace is parsed once: the named-item lookup and
    // the generic-item check both judge the same bare name,
    // and each used to re-run `bedrock_short` (a split plus a
    // second-colon scan) on it.
    let short = bedrock_short(item_name)?;
    if let Some(pattern) = pattern_item_pattern_bare(short) {
        return (meta == 0).then_some(pattern);
    }
    if short != "banner_pattern" {
        return None;
    }
    // Aux order is the single pattern-item table's order.
    BEDROCK_PATTERN_ITEMS
        .get(meta as usize)
        .map(|(_, pattern)| *pattern)
}

/// Whether an item can sit in the loom's banner slot (and be
/// loom-patterned): the plain Bedrock `banner` (colour by
/// meta), a `{dye}_banner` (the legacy `silver_banner` is
/// light gray), or the `ominous_banner`. The placed-block
/// forms (`standing_banner` / `wall_banner`, dye-named or
/// not) and invented `*_banner` names refuse -- the server's
/// old `ends_with("_banner")` check loom-patterned all of
/// those, and the containers copy admitted any namespace
/// (`other:red_banner`) via a suffix split.
pub fn bedrock_is_banner_item(item_name: &str) -> bool {
    let Some(short) = bedrock_short(item_name) else {
        return false;
    };
    if matches!(short, "banner" | "ominous_banner") {
        return true;
    }
    match short.strip_suffix("_banner") {
        Some(dye) => {
            crate::firework::horizon_dye_id(fold_silver(dye)).is_some()
        }
        None => false,
    }
}

/// Whether an item can sit in the loom's dye slot, by name
/// (meta is judged by [`bedrock_dye_item_color`] at output
/// time, so the legacy generic `dye` parks here and a meta
/// past 19 -- or any nonzero meta on a named dye -- refuses
/// there). Exactly the names that colour a layer; foreign
/// namespaces refuse.
pub fn bedrock_is_dye_item(item_name: &str) -> bool {
    bedrock_dye_item_color(item_name, 0).is_some()
}

/// Whether an item can sit in the loom's pattern slot, by
/// name: the ten named pattern items (both spellings) plus
/// the legacy generic `banner_pattern` (meta is judged by
/// [`bedrock_pattern_item_pattern_meta`] at output time:
/// the generic item's aux selects the pattern, a named
/// item's nonzero meta refuses).
/// The old slot check took any `*_banner_pattern`, so
/// `fake_banner_pattern` parked in the loom and then never
/// produced output.
pub fn bedrock_is_pattern_item(item_name: &str) -> bool {
    // One namespace parse for both checks, as in
    // `bedrock_pattern_item_pattern_meta` above.
    match bedrock_short(item_name) {
        Some(short) => {
            short == "banner_pattern"
                || pattern_item_pattern_bare(short).is_some()
        }
        None => false,
    }
}

/// The legacy Bedrock colour name `silver` is light gray;
/// every Bedrock entry point that takes a colour name folds
/// it through here instead of re-spelling the match.
fn fold_silver(color: &str) -> &str {
    if color == "silver" { "light_gray" } else { color }
}

/// A dye colour name -> banner `Base` id: the INVERTED Bedrock
/// dye id, black 0 .. white 15 (the same order as pattern
/// `Color`; PocketMine `DyeColorIdMap::toInvertedId`), the
/// legacy Bedrock `silver` folding to light gray. Returning the
/// Horizon id here rendered every placed banner the opposite
/// colour. `None` for anything naming no dye, so the
/// caller leaves the entity default instead of inventing a
/// colour: structure banner records carry a bare colour name,
/// and routing them through the server's bed colour table
/// painted an unknown colour red (that table's bed default).
pub fn bedrock_banner_base_color_name(color: &str) -> Option<u8> {
    crate::firework::horizon_dye_id(fold_silver(color))
        .and_then(crate::firework::bedrock_star_meta)
        .map(|id| id as u8)
}

/// The placed banner block entity's `Base` dye id (inverted
/// Bedrock order, black 0 .. white 15, the pattern-`Color`
/// order) for a held banner item: a `{dye}_banner` name carries
/// its colour, the plain Bedrock `banner` (and the placed
/// `standing_banner` / `wall_banner` forms) carries it in the
/// item meta -- and banner aux is already that same inverted
/// order (black 0 .. white 15; the creative ominous banner is
/// meta 15, white), so meta IS `Base`. Inverting it (the old
/// copy) rendered every placed plain banner the opposite
/// colour. `None` when
/// neither names a dye (meta past 15, foreign namespace, not a
/// banner), so the caller leaves the entity default instead of
/// inventing a colour. Placement previously stamped neither this
/// nor the item's patterns onto the block entity, so every placed
/// banner rendered plain white whatever was held.
pub fn bedrock_banner_base_color(item_name: &str, meta: u32) -> Option<u8> {
    let short = bedrock_short(item_name)?;
    // The ominous banner is a white banner wearing the raid
    // layers; its name carries no dye, so it fell through to
    // `None` and placement kept whatever `Base` a stale entity
    // on the cell already had instead of white.
    if short == "ominous_banner" {
        return Some(15); // white, inverted order
    }
    if let Some(dye) = short.strip_suffix("_banner") {
        // `silver` is the legacy Bedrock name for light gray
        // (`silver_banner` / `silver_dye` occur in Bedrock
        // data); the colour-name owner above folds it, so a
        // placed silver banner is light gray, not the white
        // default.
        let dye_id = bedrock_banner_base_color_name;
        if let Some(id) = dye_id(dye) {
            return Some(id);
        }
        // The dye-named placed forms (`red_wall_banner`,
        // `red_standing_banner`, as structures carry them)
        // name their colour the same way; without this they
        // fell through to `None` and kept the white default.
        if let Some(dye) = dye
            .strip_suffix("_wall")
            .or_else(|| dye.strip_suffix("_standing"))
        {
            if let Some(id) = dye_id(dye) {
                return Some(id);
            }
            return None;
        }
        if !matches!(dye, "standing" | "wall") {
            return None;
        }
    } else if short != "banner" {
        return None;
    }
    (meta <= 15).then_some(meta as u8)
}

/// A placed banner block entity -> the banner item it drops
/// when broken: `(item meta, canonical stored pattern
/// entries)`. The reverse of placement
/// ([`bedrock_banner_base_color`] + `bedrock_pattern_entries`
/// stamped onto the entity): banner aux IS the entity `Base`
/// (both the inverted Bedrock order, black 0 .. white 15), so
/// meta is `Base` verbatim -- inverting it here would drop
/// the opposite colour from the one that was placed, and the
/// old generic block drop (plain meta-0 banner, no patterns)
/// lost both the base colour and every layer. Patterns
/// canonicalise through `bedrock_pattern_entries` like
/// every other stored form. `None` for a `Base` past 15 (no
/// dye names it), so the caller keeps its generic drop
/// instead of inventing a colour.
pub fn bedrock_placed_banner_drop(
    base: u8,
    patterns: &[(String, u32)],
) -> Option<(u32, Vec<(String, u32)>)> {
    (base <= 15).then(|| {
        (u32::from(base), bedrock_pattern_entries(patterns))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layer(pattern: &str, color: &str) -> Tag {
        Tag::compound([
            ("pattern", Tag::String(pattern.into())),
            ("color", Tag::String(color.into())),
        ])
    }

    #[test]
    fn invalid_layers_are_dropped_from_saved_layers() {
        let mixed = Tag::List(vec![
            layer("brick", "red"),
            layer("brick", "not_a_color"),
            Tag::compound([("pattern", Tag::String("brick".into()))]),
            layer("globe", "blue"),
        ]);
        assert_eq!(
            layers_from_nbt(Some(&mixed)),
            vec![
                BannerLayer::new("minecraft:brick", "red"),
                BannerLayer::new("minecraft:globe", "blue")
            ]
        );
        let valid = Tag::List(vec![layer("brick", "red"), layer("globe", "blue")]);
        let layers = layers_from_nbt(Some(&valid));
        assert_eq!(layers.len(), 2, "both valid layers are kept");
        assert_eq!(layers[0], BannerLayer::new("minecraft:brick", "red"));
        // And the round trip of a valid list is unchanged.
        assert_eq!(layers_from_nbt(Some(&layers_to_nbt(&layers))), layers);
    }

    #[test]
    fn decode_canonical_ids_and_dye_names_match_the_slow_path() {
        // The decoder stores a codec-valid canonical spelling
        // directly instead of allocating its normalized form,
        // and validates the colour through the dye owner's
        // match instead of scanning its table; pin both
        // against the semantics they replaced. Canonical
        // spellings keep exactly their value: the alias fold
        // still applies to a reference, a foreign namespace
        // never folds, and a lone-dot namespace (valid,
        // unlike `..`) survives.
        let saved = Tag::List(vec![
            layer("minecraft:border", "red"),
            layer("minecraft:brick", "red"),
            layer("other:brick", "red"),
            layer(".:border", "red"),
            // The one canonical-form spelling the codec
            // rejects: the lone `..` namespace drops the
            // layer, reference and inline asset alike,
            // instead of riding the fast path in.
            layer("..:border", "red"),
            layer("..:brick", "red"),
        ]);
        let decoded = layers_from_nbt(Some(&saved));
        let ids: Vec<Option<&str>> =
            decoded.iter().map(|l| l.pattern.id()).collect();
        assert_eq!(
            ids,
            vec![
                Some("minecraft:border"),
                Some("minecraft:bricks"),
                Some("other:brick"),
                Some(".:border"),
            ]
        );
        let inline = |asset: &str| {
            Tag::compound([
                (
                    "pattern",
                    Tag::compound([
                        ("asset_id", Tag::String(asset.into())),
                        ("translation_key", Tag::String("x".into())),
                    ]),
                ),
                ("color", Tag::String("red".into())),
            ])
        };
        let saved = Tag::List(vec![
            inline("minecraft:flower"),
            inline("other:flower"),
            inline("..:flower"),
            // A bare inline asset still normalizes (and never
            // alias-folds: `brick` the texture, not `bricks`).
            inline("brick"),
        ]);
        let decoded = layers_from_nbt(Some(&saved));
        let assets: Vec<&str> = decoded
            .iter()
            .map(|l| match &l.pattern {
                PatternRef::Inline { asset, .. } => &**asset,
                PatternRef::Id(_) => panic!("inline layer"),
            })
            .collect();
        assert_eq!(
            assets,
            vec!["minecraft:flower", "other:flower", "minecraft:brick"]
        );
        // Every dye-table name decodes as itself through the
        // match, `silver` folds to light gray, and a non-dye
        // (including an uppercase spelling) still drops.
        for (name, _) in crate::firework::DYE_FIREWORK_COLORS {
            let decoded = layers_from_nbt(Some(&Tag::List(vec![
                layer("minecraft:border", name),
            ])));
            assert_eq!(decoded.len(), 1, "{name}");
            assert_eq!(&*decoded[0].color, name, "{name}");
        }
        let decoded = layers_from_nbt(Some(&Tag::List(vec![
            layer("minecraft:border", "silver"),
            layer("minecraft:border", "SILVER"),
            layer("minecraft:border", "not_a_color"),
            layer("minecraft:border", ""),
        ])));
        assert_eq!(decoded.len(), 1);
        assert_eq!(&*decoded[0].color, "light_gray");
    }

    #[test]
    fn constructed_layer_matches_its_nbt_round_trip_and_empty_ids_fail() {
        // `new` normalizes like the codec, so equality survives a round trip.
        let built = BannerLayer::new("brick", "red");
        assert_eq!(built.pattern.id(), Some("minecraft:bricks"));
        assert_eq!(
            layers_from_nbt(Some(&layers_to_nbt(std::slice::from_ref(&built)))),
            vec![built]
        );
        // Empty pattern / empty path are codec-invalid and drop the layer,
        // for both the registry reference and the inline `asset_id`.
        let bad = Tag::List(vec![
            layer("", "red"),
            layer("minecraft:", "red"),
            Tag::compound([
                (
                    "pattern",
                    Tag::compound([
                        ("asset_id", Tag::String("".into())),
                        ("translation_key", Tag::String("x".into())),
                    ]),
                ),
                ("color", Tag::String("red".into())),
            ]),
            layer("globe", "blue"),
        ]);
        assert_eq!(
            layers_from_nbt(Some(&bad)),
            vec![BannerLayer::new("globe", "blue")]
        );
    }

    #[test]
    fn encode_canonicalizes_ids_built_via_public_fields() {
        // Struct literals bypass `new`'s normalization; the codec encode
        // still writes the normalized id, for a reference and for an inline
        // `asset_id` alike, so the saved form matches the read-back value.
        let raw = vec![
            BannerLayer {
                pattern: PatternRef::Id(Arc::from("brick")),
                color: Arc::from("red"),
            },
            BannerLayer {
                pattern: PatternRef::Inline {
                    asset: Arc::from("flower"),
                    translation_key: Arc::from("block.minecraft.banner.flower"),
                },
                color: Arc::from("black"),
            },
        ];
        let encoded = layers_to_nbt(&raw);
        assert_eq!(
            encoded,
            Tag::List(vec![
                layer("minecraft:bricks", "red"),
                Tag::compound([
                    (
                        "pattern",
                        Tag::compound([
                            ("asset_id", Tag::String("minecraft:flower".into())),
                            (
                                "translation_key",
                                Tag::String("block.minecraft.banner.flower".into())
                            ),
                        ]),
                    ),
                    ("color", Tag::String("black".into())),
                ]),
            ])
        );
        assert_eq!(
            layers_from_nbt(Some(&encoded)),
            vec![
                BannerLayer::new("brick", "red"),
                BannerLayer {
                    pattern: PatternRef::Inline {
                        asset: Arc::from("minecraft:flower"),
                        translation_key: Arc::from("block.minecraft.banner.flower"),
                    },
                    color: Arc::from("black"),
                },
            ]
        );
        // A codec-invalid id is kept verbatim on encode (it cannot fail)
        // and dropped on read-back, not silently rewritten.
        let invalid = BannerLayer {
            pattern: PatternRef::Id(Arc::from("")),
            color: Arc::from("red"),
        };
        let encoded = layers_to_nbt(std::slice::from_ref(&invalid));
        assert_eq!(encoded, Tag::List(vec![layer("", "red")]));
        assert!(layers_from_nbt(Some(&encoded)).is_empty());
    }

    #[test]
    fn equality_and_hash_use_the_canonical_id() {
        // A struct literal's un-namespaced spelling is the same layer as
        // the canonical one `new` / the decoder produce, in a hash set too.
        let raw = BannerLayer {
            pattern: PatternRef::Id(Arc::from("brick")),
            color: Arc::from("red"),
        };
        let canonical = BannerLayer::new("minecraft:brick", "red");
        assert_eq!(raw, canonical);
        let set: std::collections::HashSet<&BannerLayer> = [&raw, &canonical].into();
        assert_eq!(set.len(), 1);
        // Same for an inline `asset_id`.
        let inline = |asset: &str| BannerLayer {
            pattern: PatternRef::Inline {
                asset: Arc::from(asset),
                translation_key: Arc::from("block.minecraft.banner.flower"),
            },
            color: Arc::from("black"),
        };
        assert_eq!(inline("flower"), inline("minecraft:flower"));
        let set: std::collections::HashSet<BannerLayer> =
            [inline("flower"), inline("minecraft:flower")].into();
        assert_eq!(set.len(), 1);
        // A reference is not a direct holder of the same asset, a different
        // translation key differs, and codec-invalid ids (no canonical
        // form) still compare verbatim rather than collapsing together.
        assert_ne!(inline("flower").pattern, PatternRef::Id(Arc::from("flower")));
        assert_ne!(
            PatternRef::Id(Arc::from("")),
            PatternRef::Id(Arc::from("minecraft:"))
        );
        assert_ne!(raw, BannerLayer::new("brick", "blue"));
        // The legacy Bedrock colour name is the same layer as
        // its Horizon dye name, however it was built: `new`
        // folds it, a struct literal compares/hashes folded,
        // encode writes the dye name, and a saved `silver`
        // layer (this module's own pre-fold encode) reads back
        // instead of dropping as no dye.
        let silver = BannerLayer {
            pattern: PatternRef::Id(Arc::from("border")),
            color: Arc::from("silver"),
        };
        let light_gray = BannerLayer::new("border", "light_gray");
        assert_eq!(&*BannerLayer::new("border", "silver").color, "light_gray");
        assert_eq!(silver, light_gray);
        let set: std::collections::HashSet<BannerLayer> =
            [silver.clone(), light_gray.clone()].into();
        assert_eq!(set.len(), 1);
        assert_eq!(
            layers_to_nbt(std::slice::from_ref(&silver)),
            Tag::List(vec![layer("minecraft:border", "light_gray")])
        );
        assert_eq!(
            layers_from_nbt(Some(&Tag::List(vec![
                layer("minecraft:border", "silver")
            ]))),
            vec![light_gray]
        );
    }

    #[test]
    fn equality_verbatim_fast_path_keeps_canonical_semantics() {
        // Identical spellings (a clone shares the `Arc`)
        // short-circuit equality without canonicalising;
        // that must not widen it: a codec-invalid id still
        // equals only itself verbatim, an alias still
        // equals its canonical layer through the slow
        // path, a foreign alias does not fold, and an
        // inline holder still needs its exact key.
        let invalid = PatternRef::Id(Arc::from("NOT AN ID!"));
        assert_eq!(invalid, invalid.clone());
        assert_eq!(invalid, PatternRef::Id(Arc::from("NOT AN ID!")));
        assert_ne!(invalid, PatternRef::Id(Arc::from("not an id!")));
        assert_eq!(
            PatternRef::Id(Arc::from("brick")),
            PatternRef::Id(Arc::from("minecraft:bricks"))
        );
        assert_ne!(
            PatternRef::Id(Arc::from("other:brick")),
            PatternRef::Id(Arc::from("minecraft:bricks"))
        );
        let inline = |asset: &str, key: &str| PatternRef::Inline {
            asset: Arc::from(asset),
            translation_key: Arc::from(key),
        };
        assert_eq!(
            inline("flower", "block.minecraft.banner.flower"),
            inline("flower", "block.minecraft.banner.flower")
        );
        assert_eq!(
            inline("flower", "block.minecraft.banner.flower"),
            inline("minecraft:flower", "block.minecraft.banner.flower")
        );
        assert_ne!(
            inline("flower", "block.minecraft.banner.flower"),
            inline("flower", "block.minecraft.banner.other")
        );
        assert_ne!(
            inline("flower", "block.minecraft.banner.flower"),
            PatternRef::Id(Arc::from("flower"))
        );
    }

    #[test]
    fn pattern_alias_spellings_are_the_canonical_layer() {
        // The legacy alias spellings the Bedrock conversion folds
        // (`brick` / `field_masoned` -> `bricks`, `bordure_indented`
        // -> `curly_border`, the `*_charge` names) are the same
        // Horizon layer as the canonical id, however built: `new`
        // and the decoder store the canonical id, a struct literal
        // compares/hashes folded, and encode writes the canonical
        // id. Before the fold an alias layer neither stacked with
        // nor re-encoded as the identical layer it converted to
        // on the wire.
        for (alias, canonical) in [
            ("brick", "minecraft:bricks"),
            ("minecraft:field_masoned", "minecraft:bricks"),
            ("bordure_indented", "minecraft:curly_border"),
            ("creeper_charge", "minecraft:creeper"),
            ("minecraft:skull_charge", "minecraft:skull"),
            ("flower_charge", "minecraft:flower"),
        ] {
            let built = BannerLayer::new(alias, "red");
            assert_eq!(built.pattern.id(), Some(canonical), "{alias}");
            let raw = BannerLayer {
                pattern: PatternRef::Id(Arc::from(alias)),
                color: Arc::from("red"),
            };
            assert_eq!(raw, built, "{alias}");
            let set: std::collections::HashSet<BannerLayer> =
                [raw.clone(), built.clone()].into();
            assert_eq!(set.len(), 1, "{alias}");
            assert_eq!(
                layers_to_nbt(std::slice::from_ref(&raw)),
                Tag::List(vec![layer(canonical, "red")]),
                "{alias}"
            );
            assert_eq!(
                layers_from_nbt(Some(&Tag::List(vec![
                    layer(alias, "red")
                ]))),
                vec![built],
                "{alias}"
            );
        }
        // Only the vanilla namespace folds, and an inline
        // `asset_id` is a texture path, not a pattern id: both
        // keep their spelling and stay distinct layers.
        assert_eq!(
            BannerLayer::new("other:brick", "red").pattern.id(),
            Some("other:brick")
        );
        assert_ne!(
            BannerLayer::new("other:brick", "red"),
            BannerLayer::new("bricks", "red")
        );
        let inline = BannerLayer {
            pattern: PatternRef::Inline {
                asset: Arc::from("brick"),
                translation_key: Arc::from("block.minecraft.banner.bricks"),
            },
            color: Arc::from("red"),
        };
        assert_eq!(
            layers_to_nbt(std::slice::from_ref(&inline)),
            Tag::List(vec![Tag::compound([
                (
                    "pattern",
                    Tag::compound([
                        ("asset_id", Tag::String("minecraft:brick".into())),
                        (
                            "translation_key",
                            Tag::String(
                                "block.minecraft.banner.bricks".into()
                            ),
                        ),
                    ]),
                ),
                ("color", Tag::String("red".into())),
            ])])
        );
        // A pattern-item name folds only at the Bedrock
        // boundary (`canonical_bedrock_pattern`): as a
        // Horizon layer id it stays the distinct registry
        // id it names, in storage and equality alike.
        assert_eq!(
            BannerLayer::new("creeper_banner_pattern", "red")
                .pattern
                .id(),
            Some("minecraft:creeper_banner_pattern")
        );
        assert_ne!(
            BannerLayer::new("creeper_banner_pattern", "red"),
            BannerLayer::new("creeper", "red")
        );
    }

    #[test]
    fn bedrock_patterns_canonicalise_and_drop_unrepresentable() {
        // Bare and namespaced spellings both emit the bare Bedrock
        // id, exact spelling kept (`bricks`, not Java `brick`), dye
        // ids in stored Horizon order (white 0, red 14, black 15), order
        // preserved.
        let patterns = vec![
            ("border".to_string(), 0),
            ("minecraft:stripe_top".to_string(), 14),
            ("bricks".to_string(), 15),
        ];
        assert_eq!(
            bedrock_pattern_entries(&patterns),
            vec![
                ("border".to_string(), 0),
                ("stripe_top".to_string(), 14),
                ("bricks".to_string(), 15),
            ]
        );
        assert_eq!(
            layers_from_bedrock_patterns(&patterns),
            vec![
                BannerLayer::new("minecraft:border", "white"),
                BannerLayer::new("minecraft:stripe_top", "red"),
                BannerLayer::new("minecraft:bricks", "black"),
            ]
        );
        // The item wire shape: {Color: int, Pattern: string}
        // rows in WIRE form -- short code, inverted colour
        // (stored border/white-0 -> "bo"/15; the long id and
        // Horizon colour sent verbatim were unknown to the
        // client and the opposite colour).
        assert_eq!(
            bedrock_patterns_nbt(&patterns[..1]),
            Tag::List(vec![Tag::compound([
                ("Color", Tag::Int(15)),
                ("Pattern", Tag::String("bo".into())),
            ])])
        );
        assert_eq!(
            bedrock_wire_pattern_entries(&patterns),
            vec![
                ("bo".to_string(), 15),
                ("ts".to_string(), 1),
                ("bri".to_string(), 0),
            ]
        );
        // Wire-form pairs normalise back to stored form (code
        // recognised, colour un-inverted), so feeding a writer's
        // rows back in is idempotent, never a double inversion.
        assert_eq!(
            bedrock_pattern_entries(
                &bedrock_wire_pattern_entries(&patterns)),
            bedrock_pattern_entries(&patterns)
        );
        assert_eq!(
            layers_from_bedrock_patterns(&[("bo".to_string(), 15)]),
            vec![BannerLayer::new("minecraft:border", "white")]
        );
        // The code table is the whole id list: 42 ids, every
        // long id and every short code exactly once.
        assert_eq!(BEDROCK_PATTERN_CODES.len(), 42);
        // The item-required list is the pattern-item table's
        // patterns, in aux order.
        for (i, (_, pattern)) in BEDROCK_PATTERN_ITEMS.iter().enumerate() {
            assert_eq!(ITEM_REQUIRED_PATTERNS[i], *pattern);
            assert!(bedrock_pattern_requires_item(pattern), "{pattern}");
        }
        for (long, code) in BEDROCK_PATTERN_CODES {
            assert_eq!(
                BEDROCK_PATTERN_CODES.iter()
                    .filter(|(l, _)| *l == long).count(), 1, "{long}");
            assert_eq!(
                BEDROCK_PATTERN_CODES.iter()
                    .filter(|(_, c)| *c == code).count(), 1, "{code}");
        }
        // The four diagonal codes agree with the Horizon
        // datafix `PATTERN_IDS` table, not a rotation of it:
        // stored diagonals emit ld/rud/lud/rd and those wire
        // rows read back as the same stored patterns (colour
        // un-inverted), so a placed/held diagonal renders as
        // the diagonal that was loomed.
        let diagonals = vec![
            ("diagonal_left".to_string(), 0),
            ("diagonal_right".to_string(), 14),
            ("diagonal_up_left".to_string(), 15),
            ("diagonal_up_right".to_string(), 11),
        ];
        assert_eq!(
            bedrock_wire_pattern_entries(&diagonals),
            vec![
                ("ld".to_string(), 15),
                ("rud".to_string(), 1),
                ("lud".to_string(), 0),
                ("rd".to_string(), 4),
            ]
        );
        assert_eq!(
            bedrock_pattern_entries(
                &bedrock_wire_pattern_entries(&diagonals)),
            diagonals
        );
        // Loom selections in short-code form resolve too, and
        // item-required codes refuse item-free.
        assert_eq!(bedrock_loom_selected_pattern("bo"), Some("border"));
        assert_eq!(
            bedrock_loom_selected_pattern("lud"),
            Some("diagonal_up_left")
        );
        assert_eq!(
            bedrock_loom_selected_pattern("ld"),
            Some("diagonal_left")
        );
        assert_eq!(bedrock_loom_selected_pattern("cre"), None);
        assert!(bedrock_pattern_requires_item("bri"));
        // The commands-only field pattern is a real stored /
        // wire layer (`base` stored, `b` on the wire, colour
        // inverted like every wire row) that persistence,
        // held, placement and break-drop must keep -- it used
        // to drop with the non-patterns -- but it is not
        // loom-selectable and needs no pattern item.
        assert_eq!(
            bedrock_pattern_entries(&[
                ("base".to_string(), 14),
                ("minecraft:base".to_string(), 0),
                ("b".to_string(), 15),
            ]),
            vec![
                ("base".to_string(), 14),
                ("base".to_string(), 0),
                ("base".to_string(), 0),
            ]
        );
        assert_eq!(
            bedrock_wire_pattern_entries(
                &[("base".to_string(), 14)]),
            vec![("b".to_string(), 1)]
        );
        assert_eq!(
            bedrock_pattern_entries(
                &bedrock_wire_pattern_entries(
                    &[("base".to_string(), 14)])),
            vec![("base".to_string(), 14)]
        );
        assert_eq!(
            layers_from_bedrock_patterns(&[("b".to_string(), 1)]),
            vec![BannerLayer::new("minecraft:base", "red")]
        );
        assert_eq!(bedrock_loom_selected_pattern("base"), None);
        assert_eq!(bedrock_loom_selected_pattern("b"), None);
        assert!(!bedrock_pattern_requires_item("base"));
        assert!(!bedrock_pattern_requires_item("b"));
        // Unrepresentable entries drop instead of riding the wire:
        // empty/malformed/foreign pattern ids and dye ids past 15
        // (the old local copies wrote them verbatim / cast to i32).
        let bad = vec![
            ("".to_string(), 1),
            ("minecraft:".to_string(), 1),
            ("other:stripe_top".to_string(), 1),
            ("stripe top".to_string(), 1),
            ("border".to_string(), 16),
            ("border".to_string(), u32::MAX),
            ("a".repeat(u16::MAX as usize + 1), 1),
            // A codec-valid id that is not a banner pattern.
            ("stone".to_string(), 1),
            ("circle".to_string(), 9),
        ];
        assert_eq!(
            bedrock_pattern_entries(&bad),
            vec![("circle".to_string(), 9)]
        );
        assert_eq!(
            bedrock_patterns_nbt(&bad[..8]),
            Tag::List(Vec::new())
        );
    }

    #[test]
    fn horizon_layers_convert_to_bedrock_entries() {
        // Java registry spellings fold to the long ids, a
        // direct holder contributes its asset_id, and the legacy
        // `silver` colour name folds to light gray (8); dye ids
        // are white 0 .. black 15, application order kept.
        let layers = vec![
            BannerLayer::new("minecraft:brick", "red"),
            BannerLayer::new("bordure_indented", "silver"),
            BannerLayer {
                pattern: PatternRef::Inline {
                    asset: Arc::from("flower"),
                    translation_key: Arc::from(
                        "block.minecraft.banner.flower"),
                },
                color: Arc::from("black"),
            },
            BannerLayer::new("minecraft:stripe_top", "blue"),
            // The commands-only field layer converts too.
            BannerLayer::new("minecraft:base", "red"),
            // Unrepresentable layers drop, never ride verbatim:
            // foreign-namespace (datapack) pattern, a codec-valid
            // non-pattern id, and a colour naming no dye.
            BannerLayer::new("other:flower", "red"),
            BannerLayer::new("minecraft:stone", "red"),
            BannerLayer::new("border", "not_a_color"),
        ];
        let entries = bedrock_entries_from_layers(&layers);
        assert_eq!(
            entries,
            vec![
                ("bricks".to_string(), 14),
                ("curly_border".to_string(), 8),
                ("flower".to_string(), 15),
                ("stripe_top".to_string(), 11),
                ("base".to_string(), 14),
            ]
        );
        // The two directions agree: entries -> layers -> entries
        // is the identity on canonical rows (the tuple writers'
        // round trip through the Horizon form).
        assert_eq!(
            bedrock_entries_from_layers(
                &layers_from_bedrock_patterns(&entries)),
            entries
        );
        // And the item wire shape over converted layers is the
        // same wire rows the tuple path emits (bricks/red ->
        // "bri" / inverted 1).
        assert_eq!(
            bedrock_patterns_nbt(&entries[..1]),
            Tag::List(vec![Tag::compound([
                ("Color", Tag::Int(1)),
                ("Pattern", Tag::String("bri".into())),
            ])])
        );
    }

    #[test]
    fn pattern_items_and_base_color_resolve_bedrock_names() {
        // All ten registry pattern items in Bedrock spelling (the
        // old server table knew only Java charge names, so none of
        // these matched), plus the Java charge spellings.
        for (item, pattern) in [
            ("minecraft:creeper_banner_pattern", "creeper"),
            ("minecraft:skull_banner_pattern", "skull"),
            ("minecraft:flower_banner_pattern", "flower"),
            ("minecraft:mojang_banner_pattern", "mojang"),
            ("minecraft:field_masoned_banner_pattern", "bricks"),
            ("minecraft:bordure_indented_banner_pattern", "curly_border"),
            ("minecraft:piglin_banner_pattern", "piglin"),
            ("minecraft:globe_banner_pattern", "globe"),
            ("minecraft:flow_banner_pattern", "flow"),
            ("minecraft:guster_banner_pattern", "guster"),
            ("creeper_charge_banner_pattern", "creeper"),
            ("minecraft:skull_charge_banner_pattern", "skull"),
            ("minecraft:flower_charge_banner_pattern", "flower"),
        ] {
            assert_eq!(
                bedrock_pattern_item_pattern_meta(item, 0),
                Some(pattern),
                "{item}"
            );
        }
        // The generic item resolves by meta, not by name alone
        // (meta 0 is creeper, pinned with the aux table below);
        // near-miss and foreign names refuse at any meta.
        assert_eq!(
            bedrock_pattern_item_pattern_meta("minecraft:banner_pattern", 0),
            Some("creeper")
        );
        for item in [
            "minecraft:evilbanner_pattern",
            "minecraft:fake_banner_pattern",
            "other:creeper_banner_pattern",
            "minecraft:banner",
        ] {
            assert_eq!(
                bedrock_pattern_item_pattern_meta(item, 0),
                None,
                "{item}"
            );
        }
        // Base colour is the inverted Bedrock id (black 0 ..
        // white 15): dye-named item wins (red -> 1, light blue
        // -> 12); plain banner meta is already that order, so
        // meta IS Base (white meta 15 -> Base 15, not black).
        assert_eq!(bedrock_banner_base_color("minecraft:red_banner", 0), Some(1));
        assert_eq!(bedrock_banner_base_color("light_blue_banner", 15), Some(12));
        assert_eq!(bedrock_banner_base_color("minecraft:banner", 15), Some(15));
        assert_eq!(bedrock_banner_base_color("minecraft:banner", 0), Some(0));
        assert_eq!(bedrock_banner_base_color("minecraft:banner", 11), Some(11));
        assert_eq!(bedrock_banner_base_color("minecraft:wall_banner", 15), Some(15));
        // Layers stored under pattern-item names canonicalise
        // to the wire pattern ids.
        assert_eq!(
            bedrock_pattern_entries(&[
                ("field_masoned".to_string(), 14),
                ("minecraft:bordure_indented".to_string(), 0),
                ("creeper_charge".to_string(), 15),
                ("minecraft:skull_charge".to_string(), 0),
                ("flower_charge".to_string(), 14),
                // The legacy alias spelling of the bricks pattern.
                ("minecraft:brick".to_string(), 9),
                // Full pattern-item names (Bedrock and Java
                // charge spellings) name the pattern they
                // apply, like the stems above: stored under
                // the item name they used to drop as no
                // pattern at all.
                ("creeper_banner_pattern".to_string(), 15),
                ("minecraft:field_masoned_banner_pattern".to_string(), 14),
                ("flower_charge_banner_pattern".to_string(), 14),
            ]),
            vec![
                ("bricks".to_string(), 14),
                ("curly_border".to_string(), 0),
                ("creeper".to_string(), 15),
                ("skull".to_string(), 0),
                ("flower".to_string(), 14),
                ("bricks".to_string(), 9),
                ("creeper".to_string(), 15),
                ("bricks".to_string(), 14),
                ("flower".to_string(), 14),
            ]
        );
        // Dye-named placed forms name their colour too.
        assert_eq!(
            bedrock_banner_base_color("minecraft:red_wall_banner", 15),
            Some(1)
        );
        assert_eq!(
            bedrock_banner_base_color("light_blue_standing_banner", 0),
            Some(12)
        );
        assert_eq!(
            bedrock_banner_base_color("minecraft:fake_wall_banner", 15),
            None
        );
        // The generic legacy `banner_pattern` item carries its
        // pattern in meta (aux order as registry asserts it);
        // the loom slot accepts it, so the output lookup must
        // too. Named items are aux-0: a nonzero meta is no
        // vanilla variant and refuses, as does meta past 9
        // on the generic item.
        for (meta, pattern) in [
            (0, "creeper"),
            (1, "skull"),
            (2, "flower"),
            (3, "mojang"),
            (4, "bricks"),
            (5, "curly_border"),
            (6, "piglin"),
            (7, "globe"),
            (8, "flow"),
            (9, "guster"),
        ] {
            assert_eq!(
                bedrock_pattern_item_pattern_meta(
                    "minecraft:banner_pattern", meta),
                Some(pattern),
                "meta {meta}"
            );
        }
        assert_eq!(
            bedrock_pattern_item_pattern_meta("banner_pattern", 10),
            None
        );
        assert_eq!(
            bedrock_pattern_item_pattern_meta(
                "other:banner_pattern", 0),
            None
        );
        assert_eq!(
            bedrock_pattern_item_pattern_meta(
                "minecraft:creeper_banner_pattern", 0),
            Some("creeper")
        );
        assert_eq!(
            bedrock_pattern_item_pattern_meta(
                "minecraft:creeper_banner_pattern", 9),
            None
        );
        // Ominous banner base is white (inverted 15), whatever
        // the meta.
        assert_eq!(
            bedrock_banner_base_color("minecraft:ominous_banner", 15),
            Some(15)
        );
        assert_eq!(bedrock_banner_base_color("minecraft:banner", 16), None);
        assert_eq!(bedrock_banner_base_color("minecraft:fake_banner", 1), None);
        assert_eq!(bedrock_banner_base_color("other:red_banner", 1), None);
        assert_eq!(bedrock_banner_base_color("minecraft:stone", 1), None);
        // Loom selection without a pattern item: free patterns
        // resolve, the ten item patterns refuse by long id AND
        // by item-name alias (bricks/curly_border previously
        // slipped through item-free), unknowns refuse.
        assert_eq!(bedrock_loom_selected_pattern("border"), Some("border"));
        assert_eq!(
            bedrock_loom_selected_pattern("minecraft:stripe_top"),
            Some("stripe_top")
        );
        for selected in [
            "creeper", "skull", "flower", "mojang", "bricks",
            "curly_border", "piglin", "globe", "flow", "guster",
            "field_masoned", "bordure_indented", "brick",
            "creeper_charge", "stone", "other:border", "",
        ] {
            assert_eq!(
                bedrock_loom_selected_pattern(selected), None, "{selected}"
            );
        }
        assert!(bedrock_pattern_requires_item("bricks"));
        assert!(bedrock_pattern_requires_item("field_masoned"));
        assert!(!bedrock_pattern_requires_item("border"));
        assert!(!bedrock_pattern_requires_item("stone"));
        // A selection naming the pattern item itself (either
        // spelling) is the item-required pattern it applies:
        // it used to miss the refusal list entirely, so the
        // loom caller fell through to its border default and
        // applied a free pattern instead of refusing.
        for selected in [
            "creeper_banner_pattern",
            "minecraft:field_masoned_banner_pattern",
            "bordure_indented_banner_pattern",
            "flower_charge_banner_pattern",
            "minecraft:guster_banner_pattern",
        ] {
            assert!(
                bedrock_pattern_requires_item(selected), "{selected}");
            assert_eq!(
                bedrock_loom_selected_pattern(selected), None,
                "{selected}");
        }
        // Dye items: named/alias dyes by colour; legacy `dye`
        // aux is reversed (0 black .. 15 white) with 16..=19
        // forms, past that refuses instead of inventing a dye.
        assert_eq!(bedrock_dye_item_color("minecraft:red_dye", 0), Some(14));
        assert_eq!(bedrock_dye_item_color("bone_meal", 0), Some(0));
        assert_eq!(bedrock_dye_item_color("minecraft:ink_sac", 0), Some(15));
        assert_eq!(bedrock_dye_item_color("silver_dye", 0), Some(8));
        // Bedrock legacy dye names resolve through the
        // firework owner like every other dye item, and
        // agree with it exactly (no local alias copy).
        assert_eq!(bedrock_dye_item_color("cactus_green", 0), Some(13));
        assert_eq!(bedrock_dye_item_color("rose_red", 0), Some(14));
        assert_eq!(
            bedrock_dye_item_color("dandelion_yellow", 0), Some(4));
        for item in ["red_dye", "bone_meal", "ink_sac",
                     "lapis_lazuli", "cocoa_beans", "plaid_dye",
                     "cactus_green", "rose_red",
                     "dandelion_yellow", "silver_dye"] {
            assert_eq!(
                bedrock_dye_item_color(item, 0),
                crate::firework::horizon_dye_id_for_item(item),
                "{item}");
        }
        assert_eq!(bedrock_dye_item_color("minecraft:dye", 0), Some(15));
        assert_eq!(bedrock_dye_item_color("minecraft:dye", 15), Some(0));
        assert_eq!(bedrock_dye_item_color("minecraft:dye", 1), Some(14));
        assert_eq!(bedrock_dye_item_color("minecraft:dye", 16), Some(15));
        assert_eq!(bedrock_dye_item_color("minecraft:dye", 17), Some(12));
        assert_eq!(bedrock_dye_item_color("minecraft:dye", 18), Some(11));
        assert_eq!(bedrock_dye_item_color("minecraft:dye", 19), Some(0));
        assert_eq!(bedrock_dye_item_color("minecraft:dye", 20), None);
        assert_eq!(bedrock_dye_item_color("other:red_dye", 0), None);
        assert_eq!(bedrock_dye_item_color("minecraft:stone", 0), None);
        // Named dyes are aux-0 items: a nonzero meta is no
        // vanilla variant and refuses instead of painting
        // as the named dye (the generic `dye` above is the
        // only meta-carried form).
        assert_eq!(bedrock_dye_item_color("minecraft:red_dye", 1), None);
        assert_eq!(bedrock_dye_item_color("bone_meal", 1), None);
        assert_eq!(bedrock_dye_item_color("silver_dye", 1), None);
        // Loom slot acceptance, single-owned here: real
        // banners/dyes/pattern items park; placed forms,
        // invented suffixes and foreign namespaces refuse
        // (the containers/server copies admitted all three).
        for item in [
            "minecraft:banner", "banner", "minecraft:red_banner",
            "light_blue_banner", "minecraft:silver_banner",
            "minecraft:ominous_banner",
        ] {
            assert!(bedrock_is_banner_item(item), "{item}");
        }
        for item in [
            "minecraft:standing_banner", "minecraft:wall_banner",
            "minecraft:red_wall_banner", "minecraft:fake_banner",
            "minecraft:evilbanner", "other:red_banner",
            "minecraft:other:red_banner", "minecraft:banner_pattern",
        ] {
            assert!(!bedrock_is_banner_item(item), "{item}");
        }
        // Structure banner records carry a bare colour name:
        // it resolves in Base (inverted) order (white 15 ..
        // black 0, silver = light gray 7) and an unknown name
        // refuses instead of taking the bed table's red default.
        assert_eq!(bedrock_banner_base_color_name("white"), Some(15));
        assert_eq!(bedrock_banner_base_color_name("red"), Some(1));
        assert_eq!(bedrock_banner_base_color_name("black"), Some(0));
        assert_eq!(bedrock_banner_base_color_name("silver"), Some(7));
        assert_eq!(
            bedrock_banner_base_color_name("light_gray"), Some(7));
        for color in ["", "plaid", "red_banner", "minecraft:red"] {
            assert_eq!(
                bedrock_banner_base_color_name(color), None, "{color}");
        }
        // Silver is light gray (inverted 7) as a placed base too.
        assert_eq!(
            bedrock_banner_base_color("minecraft:silver_banner", 0),
            Some(7));
        assert_eq!(
            bedrock_banner_base_color("silver_wall_banner", 0),
            Some(7));
        for item in [
            "minecraft:red_dye", "silver_dye", "minecraft:dye",
            "bone_meal", "minecraft:ink_sac", "lapis_lazuli",
            "cocoa_beans", "cactus_green", "rose_red",
            "dandelion_yellow",
        ] {
            assert!(bedrock_is_dye_item(item), "{item}");
        }
        for item in [
            "minecraft:plaid_dye", "other:red_dye",
            "minecraft:glow_ink_sac", "minecraft:dirt",
        ] {
            assert!(!bedrock_is_dye_item(item), "{item}");
        }
        for item in [
            "minecraft:creeper_banner_pattern",
            "field_masoned_banner_pattern",
            "minecraft:banner_pattern", "banner_pattern",
        ] {
            assert!(bedrock_is_pattern_item(item), "{item}");
        }
        for item in [
            "minecraft:fake_banner_pattern",
            "minecraft:evilbanner_pattern",
            "other:creeper_banner_pattern", "other:banner_pattern",
            "minecraft:banner",
        ] {
            assert!(!bedrock_is_pattern_item(item), "{item}");
        }
        // Second-colon foreign forms refuse at every Bedrock
        // entry point through the one namespace parser, not by
        // exact-name luck downstream.
        assert_eq!(bedrock_dye_item_color("minecraft:other:red_dye", 0), None);
        assert_eq!(
            bedrock_pattern_item_pattern_meta(
                "minecraft:other:creeper_banner_pattern", 0),
            None);
        assert!(!bedrock_is_pattern_item(
            "minecraft:other:creeper_banner_pattern"));
        assert_eq!(
            bedrock_pattern_item_pattern_meta("minecraft:other:banner_pattern", 0),
            None);
        assert_eq!(
            bedrock_banner_base_color("minecraft:other:red_banner", 15), None);
        assert_eq!(bedrock_loom_selected_pattern("minecraft:other:border"), None);
        assert!(!bedrock_pattern_requires_item("minecraft:other:bricks"));
        assert!(!bedrock_is_dye_item("minecraft:other:red_dye"));
        // The empty-namespace spelling defaults to
        // `minecraft` (as `Identifier` and the stored-pattern
        // conversion already read it), so it resolves at
        // every Bedrock entry point exactly as the bare and
        // namespaced spellings do; a second colon after it
        // still refuses.
        assert_eq!(bedrock_loom_selected_pattern(":border"), Some("border"));
        assert!(bedrock_pattern_requires_item(":bricks"));
        assert_eq!(bedrock_dye_item_color(":red_dye", 0), Some(14));
        assert!(bedrock_is_dye_item(":red_dye"));
        assert_eq!(
            bedrock_pattern_item_pattern_meta(
                ":creeper_banner_pattern", 0),
            Some("creeper"));
        assert!(bedrock_is_pattern_item(":banner_pattern"));
        assert!(bedrock_is_banner_item(":red_banner"));
        assert_eq!(bedrock_banner_base_color(":red_wall_banner", 15), Some(1));
        assert_eq!(
            bedrock_held_banner_pattern_entries(":ominous_banner", &[], None),
            bedrock_held_banner_pattern_entries(
                "minecraft:ominous_banner", &[], None));
        assert_eq!(bedrock_loom_selected_pattern(":other:border"), None);
        assert_eq!(bedrock_banner_base_color(":other:red_banner", 15), None);
        assert!(!bedrock_is_banner_item(":other:red_banner"));
        // Breaking a placed banner drops the banner that was
        // placed: meta IS Base (inverted order, white 15 /
        // red 1 / black 0 -- inverting again would drop the
        // opposite colour), patterns canonicalise to stored
        // form, and a Base past 15 refuses so the caller
        // keeps its generic drop.
        assert_eq!(
            bedrock_placed_banner_drop(15, &[
                ("bo".to_string(), 15),
                ("field_masoned".to_string(), 14),
                ("stone".to_string(), 1),
            ]),
            Some((15, vec![
                ("border".to_string(), 0),
                ("bricks".to_string(), 14),
            ]))
        );
        assert_eq!(
            bedrock_placed_banner_drop(1, &[]),
            Some((1, Vec::new()))
        );
        assert_eq!(bedrock_placed_banner_drop(0, &[]).unwrap().0, 0);
        assert_eq!(bedrock_placed_banner_drop(16, &[]), None);
        // Placement -> break is the identity on meta: the
        // held banner's Base comes back as the drop's meta.
        for (item, meta) in [
            ("minecraft:red_banner", 0),
            ("minecraft:banner", 11),
            ("minecraft:ominous_banner", 15),
        ] {
            let base = bedrock_banner_base_color(item, meta).unwrap();
            assert_eq!(
                bedrock_placed_banner_drop(base, &[]).unwrap().0,
                u32::from(base),
                "{item}"
            );
        }
    }

    #[test]
    fn held_ominous_banner_carries_its_implied_layers() {
        // The raid layers are implied by the item name, not
        // the side table: an ominous banner with no side
        // patterns still places/looms as its eight layers
        // (over the loom's 6-layer cap), in stored form.
        let held = bedrock_held_banner_pattern_entries(
            "minecraft:ominous_banner", &[], None);
        assert_eq!(held.len(), 8);
        assert_eq!(held[0], ("rhombus".to_string(), 9));
        assert_eq!(held[7], ("border".to_string(), 15));
        assert_eq!(
            held,
            crate::item_data::bedrock_ominous_banner_patterns());
        // The held path returns the raid rows as built
        // instead of re-canonicalising them, so pin the
        // premise that makes that the same answer: the
        // rows are already canonical stored pairs, i.e.
        // `bedrock_pattern_entries` over them is the
        // identity (no wire code, alias, item name or
        // out-of-range dye among them). A raid row that
        // stops being canonical fails here, where the
        // conversion can be restored, instead of silently
        // reaching placement / the loom unconverted.
        let raid =
            crate::item_data::bedrock_ominous_banner_patterns();
        assert_eq!(bedrock_pattern_entries(&raid), raid);
        assert_eq!(held, raid);
        // Explicit side patterns win (customised stack), and
        // raw-but-unrepresentable ones do not resurrect the
        // raid design.
        assert_eq!(
            bedrock_held_banner_pattern_entries(
                "ominous_banner",
                &[("bo".to_string(), 15)], None),
            vec![("border".to_string(), 0)]);
        assert!(bedrock_held_banner_pattern_entries(
            "minecraft:ominous_banner",
            &[("stone".to_string(), 1)], None).is_empty());
        // Ordinary and foreign banners gain nothing.
        assert!(bedrock_held_banner_pattern_entries(
            "minecraft:red_banner", &[], None).is_empty());
        assert!(bedrock_held_banner_pattern_entries(
            "other:ominous_banner", &[], None).is_empty());
        assert!(bedrock_held_banner_pattern_entries(
            "minecraft:other:ominous_banner", &[], None).is_empty());
        // The real Bedrock held form: plain white `banner`
        // whose stack NBT is `{Type: 1}` (the creative
        // catalog's ominous entry; every other banner
        // carries `Type: 0`). Name-only detection never
        // fired on it, so it placed plain white and loomed
        // under a cap that counted 0.
        let nbt = |tag: Tag| {
            horizon_core::nbt::write_bedrock_named(
                &horizon_core::nbt::NamedTag::new("", tag),
                horizon_core::nbt::Limits::default(),
            )
            .unwrap()
        };
        let ominous = nbt(Tag::compound([("Type", Tag::Int(1))]));
        assert_eq!(
            bedrock_held_banner_pattern_entries(
                "minecraft:banner", &[], Some(&ominous)),
            held);
        let plain = nbt(Tag::compound([("Type", Tag::Int(0))]));
        assert!(bedrock_held_banner_pattern_entries(
            "minecraft:banner", &[], Some(&plain)).is_empty());
        // The placed forms count as banners for the `Type`
        // implication too, as they already did for the side
        // table / stack `Patterns` branches: a
        // `standing_banner` / dye-named `red_wall_banner`
        // stack carrying `{Type: 1}` is the same ominous
        // stack as the plain `banner` form above, not a
        // plain banner that lost its raid layers (the `Type`
        // branch re-checked the loom-item predicate alone,
        // which refuses placed forms).
        for item in [
            "minecraft:standing_banner",
            "minecraft:wall_banner",
            "minecraft:red_wall_banner",
            "light_blue_standing_banner",
        ] {
            assert_eq!(
                bedrock_held_banner_pattern_entries(
                    item, &[], Some(&ominous)),
                held,
                "{item}");
            assert!(bedrock_held_banner_pattern_entries(
                item, &[], Some(&plain)).is_empty(), "{item}");
        }
        // A non-banner stack's `Type: 1` invents nothing,
        // and malformed NBT neither. Nor do a non-banner's
        // side patterns: that branch used to return a
        // design for any item name while only the `Type`
        // branch checked.
        assert!(bedrock_held_banner_pattern_entries(
            "minecraft:shield", &[], Some(&ominous)).is_empty());
        assert!(bedrock_held_banner_pattern_entries(
            "minecraft:shield",
            &[("circle".to_string(), 9)], None).is_empty());
        assert!(bedrock_held_banner_pattern_entries(
            "minecraft:banner", &[], Some(&[0x0a, 0x00])).is_empty());
        // Stack-NBT `Patterns` rows (captain drop / catalog
        // form, wire code + inverted colour) are the design
        // when the side table is empty, and they win over
        // the implied raid layers; a present-but-bogus list
        // does not resurrect them.
        let patterned = nbt(Tag::compound([
            ("Type", Tag::Int(1)),
            ("Patterns", bedrock_patterns_nbt(&[
                ("border".to_string(), 0),
                ("stripe_top".to_string(), 14),
            ])),
        ]));
        assert_eq!(
            bedrock_held_banner_pattern_entries(
                "minecraft:banner", &[], Some(&patterned)),
            vec![
                ("border".to_string(), 0),
                ("stripe_top".to_string(), 14),
            ]);
        // Stack-NBT `Color` is inverted whatever spelling
        // `Pattern` carries: a long-id / alias / item-name
        // row is still a wire row, not a stored pair, so
        // border/15 is white, field_masoned/1 is bricks in
        // red, and creeper_banner_pattern/0 is black --
        // reading those colours in Horizon order placed
        // the opposite colour.
        let long_form = nbt(Tag::compound([
            ("Patterns", Tag::List(vec![
                Tag::compound([
                    ("Color", Tag::Int(15)),
                    ("Pattern", Tag::String("border".into())),
                ]),
                Tag::compound([
                    ("Color", Tag::Int(1)),
                    ("Pattern", Tag::String(
                        "minecraft:field_masoned".into())),
                ]),
                Tag::compound([
                    ("Color", Tag::Int(0)),
                    ("Pattern", Tag::String(
                        "creeper_banner_pattern".into())),
                ]),
            ])),
        ]));
        assert_eq!(
            bedrock_held_banner_pattern_entries(
                "minecraft:banner", &[], Some(&long_form)),
            vec![
                ("border".to_string(), 0),
                ("bricks".to_string(), 14),
                ("creeper".to_string(), 15),
            ]);
        let bogus = nbt(Tag::compound([
            ("Type", Tag::Int(1)),
            ("Patterns", Tag::List(vec![Tag::compound([
                ("Color", Tag::Int(1)),
                ("Pattern", Tag::String("stone".into())),
            ])])),
        ]));
        assert!(bedrock_held_banner_pattern_entries(
            "minecraft:banner", &[], Some(&bogus)).is_empty());
        // The stack-NBT rows feed the conversion directly,
        // sized once for the row count: with seven of eight
        // rows dropping (non-pattern, missing / float /
        // negative / past-15 `Color`, non-string `Pattern`,
        // foreign namespace) the one survivor is unchanged
        // and the returned `Vec` still carries all eight
        // rows' capacity. Materialising the surviving rows
        // into an intermediate `Vec` first sized the output
        // for that filtered count instead (and paid the
        // intermediate allocation plus a second walk).
        let mostly_bogus = nbt(Tag::compound([
            ("Patterns", Tag::List(vec![
                Tag::compound([
                    ("Color", Tag::Int(1)),
                    ("Pattern", Tag::String("stone".into())),
                ]),
                Tag::compound([
                    ("Pattern", Tag::String("bo".into())),
                ]),
                Tag::compound([
                    ("Color", Tag::Float(15.9f32.to_bits())),
                    ("Pattern", Tag::String("bo".into())),
                ]),
                Tag::compound([
                    ("Color", Tag::Int(-1)),
                    ("Pattern", Tag::String("bo".into())),
                ]),
                Tag::compound([
                    ("Color", Tag::Int(16)),
                    ("Pattern", Tag::String("bo".into())),
                ]),
                Tag::compound([
                    ("Color", Tag::Int(15)),
                    ("Pattern", Tag::Int(1)),
                ]),
                Tag::compound([
                    ("Color", Tag::Int(15)),
                    ("Pattern", Tag::String(
                        "other:border".into())),
                ]),
                Tag::compound([
                    ("Color", Tag::Int(15)),
                    ("Pattern", Tag::String("bo".into())),
                ]),
            ])),
        ]));
        let survived = bedrock_held_banner_pattern_entries(
            "minecraft:banner", &[], Some(&mostly_bogus));
        assert_eq!(survived, vec![("border".to_string(), 0)]);
        assert_eq!(survived.capacity(), 8);
        // The rows' `Pattern` text is judged borrowed off
        // the stack (`with_tag_text`) instead of allocated
        // with `as_string` per row; pin that the borrowed
        // reading judges exactly what the allocating one
        // did. Extra keys in a row are ignored, a
        // non-compound row drops only itself, and a
        // pattern past the stack buffer or off ASCII --
        // which takes the allocating lossy path -- still
        // drops as the non-pattern it is, with the
        // survivors keeping order and the output still
        // sized once for the row count.
        let borrowed_text = nbt(Tag::compound([
            ("Patterns", Tag::List(vec![
                Tag::compound([
                    ("Color", Tag::Int(15)),
                    ("Extra", Tag::Int(1)),
                    ("Pattern", Tag::String("bo".into())),
                ]),
                Tag::Int(1),
                Tag::compound([
                    ("Color", Tag::Int(15)),
                    ("Pattern", Tag::String(
                        format!("minecraft:{}", "a".repeat(200))
                            .as_str()
                            .into(),
                    )),
                ]),
                Tag::compound([
                    ("Color", Tag::Int(15)),
                    ("Pattern", Tag::String(
                        "caf\u{e9}".into(),
                    )),
                ]),
                Tag::compound([
                    ("Color", Tag::Int(0)),
                    ("Pattern", Tag::String("ts".into())),
                ]),
            ])),
        ]));
        let survived = bedrock_held_banner_pattern_entries(
            "minecraft:banner", &[], Some(&borrowed_text));
        assert_eq!(
            survived,
            vec![
                ("border".to_string(), 0),
                ("stripe_top".to_string(), 15),
            ]);
        assert_eq!(survived.capacity(), 5);
        // Explicit stack-NBT `Patterns` on a non-banner
        // invent nothing either (same guard as above).
        assert!(bedrock_held_banner_pattern_entries(
            "minecraft:stone", &[], Some(&patterned)).is_empty());
        // Side patterns still outrank stack NBT.
        assert_eq!(
            bedrock_held_banner_pattern_entries(
                "minecraft:banner",
                &[("circle".to_string(), 9)],
                Some(&ominous)),
            vec![("circle".to_string(), 9)]);
        // Explicit stack-NBT `Patterns` outrank the
        // `ominous_banner` name too: the name only implies
        // the raid layers when the stack carries no design
        // of its own (checking the name first replaced a
        // customised ominous stack's layers with the raid
        // design at placement / loom output). A present
        // but unrepresentable `Patterns` -- bogus rows or
        // not a list at all -- does not resurrect them,
        // while malformed NBT does not erase the name's
        // implication.
        assert_eq!(
            bedrock_held_banner_pattern_entries(
                "minecraft:ominous_banner", &[], Some(&patterned)),
            vec![
                ("border".to_string(), 0),
                ("stripe_top".to_string(), 14),
            ]);
        assert!(bedrock_held_banner_pattern_entries(
            "minecraft:ominous_banner", &[], Some(&bogus)).is_empty());
        let not_a_list = nbt(Tag::compound([
            ("Type", Tag::Int(1)),
            ("Patterns", Tag::Int(1)),
        ]));
        assert!(bedrock_held_banner_pattern_entries(
            "minecraft:ominous_banner", &[], Some(&not_a_list))
            .is_empty());
        assert!(bedrock_held_banner_pattern_entries(
            "minecraft:banner", &[], Some(&not_a_list)).is_empty());
        assert_eq!(
            bedrock_held_banner_pattern_entries(
                "minecraft:ominous_banner", &[],
                Some(&[0x0a, 0x00])),
            held);
        // Float/double `Type`/`Color` tags are malformed
        // Bedrock banner NBT, not integers: the generic
        // numeric coercion truncated 1.9 to 1, inventing
        // the raid layers on a plain banner and a colour
        // for a pattern row. Integer tags (byte/short/int/
        // long) still read.
        let float_type = nbt(Tag::compound([
            ("Type", Tag::Float(1.9f32.to_bits())),
        ]));
        assert!(bedrock_held_banner_pattern_entries(
            "minecraft:banner", &[], Some(&float_type)).is_empty());
        let float_color = nbt(Tag::compound([
            ("Type", Tag::Int(1)),
            ("Patterns", Tag::List(vec![Tag::compound([
                ("Color", Tag::Float(15.9f32.to_bits())),
                ("Pattern", Tag::String("bo".into())),
            ])])),
        ]));
        assert!(bedrock_held_banner_pattern_entries(
            "minecraft:banner", &[], Some(&float_color)).is_empty());
        let byte_type = nbt(Tag::compound([("Type", Tag::Byte(1))]));
        assert_eq!(
            bedrock_held_banner_pattern_entries(
                "minecraft:banner", &[], Some(&byte_type)),
            held);
        // An empty `Patterns` list is no design, not an
        // explicit plain design: it must not erase the
        // `{Type: 1}` / `ominous_banner` implication (the
        // stack placed plain white and loomed under a cap
        // that counted 0), while on a plain banner it still
        // invents nothing.
        let empty_patterns = nbt(Tag::compound([
            ("Type", Tag::Int(1)),
            ("Patterns", Tag::List(Vec::new())),
        ]));
        assert_eq!(
            bedrock_held_banner_pattern_entries(
                "minecraft:banner", &[], Some(&empty_patterns)),
            held);
        assert_eq!(
            bedrock_held_banner_pattern_entries(
                "minecraft:ominous_banner", &[],
                Some(&empty_patterns)),
            held);
        let empty_plain = nbt(Tag::compound([
            ("Type", Tag::Int(0)),
            ("Patterns", Tag::List(Vec::new())),
        ]));
        assert!(bedrock_held_banner_pattern_entries(
            "minecraft:banner", &[], Some(&empty_plain)).is_empty());
    }

    #[test]
    fn direct_pattern_entries_match_the_layer_round_trip() {
        // `bedrock_pattern_entries` canonicalises directly
        // (no `BannerLayer` round trip); pin it against that
        // round trip over every spelling form and refusal,
        // so the fast path cannot drift from the layer form.
        // The wire-coloured variant the held-stack path uses
        // for stack-NBT `Patterns` rows is pinned below
        // against the exact entries the layer round trip
        // produced for those rows.
        let cases: Vec<(String, u32)> = vec![
            ("border".into(), 0),
            ("minecraft:stripe_top".into(), 14),
            // Codec-defaulted namespace, as `valid_pattern_id`
            // has always accepted it.
            (":circle".into(), 9),
            // Wire form: code recognised, colour un-inverted.
            ("bo".into(), 15),
            ("minecraft:ts".into(), 1),
            // Aliases and pattern-item names fold.
            ("field_masoned".into(), 14),
            ("minecraft:brick".into(), 9),
            ("creeper_banner_pattern".into(), 15),
            ("flower_charge_banner_pattern".into(), 14),
            // The commands-only field pattern, both forms.
            ("base".into(), 14),
            ("b".into(), 15),
            // Refusals: foreign/malformed/non-pattern ids and
            // dye ids past 15 in stored and wire form alike.
            ("other:border".into(), 1),
            ("stripe top".into(), 1),
            ("stone".into(), 1),
            ("".into(), 1),
            ("border".into(), 16),
            ("border".into(), u32::MAX),
            ("bo".into(), 16),
            ("b".into(), u32::MAX),
        ];
        assert_eq!(
            bedrock_pattern_entries(&cases),
            bedrock_entries_from_layers(
                &layers_from_bedrock_patterns(&cases))
        );
        assert_eq!(
            bedrock_pattern_entries(&cases),
            vec![
                ("border".to_string(), 0),
                ("stripe_top".to_string(), 14),
                ("circle".to_string(), 9),
                ("border".to_string(), 0),
                ("stripe_top".to_string(), 14),
                ("bricks".to_string(), 14),
                ("bricks".to_string(), 9),
                ("creeper".to_string(), 15),
                ("flower".to_string(), 14),
                ("base".to_string(), 14),
                ("base".to_string(), 0),
            ]
        );
        // Wire-coloured rows (stack-NBT `Patterns`): the
        // colour un-inverts whatever spelling the pattern
        // carries -- long id, alias, pattern-item name and
        // the field pattern included, not just short codes
        // -- and the same refusals drop (foreign/malformed/
        // non-pattern ids, a wire colour past 15). This is
        // the held-stack conversion that used to round-trip
        // through `BannerLayer`s; the expected entries are
        // exactly that round trip's output.
        let wire_rows: Vec<(String, u32)> = vec![
            ("border".into(), 15),
            ("minecraft:field_masoned".into(), 1),
            ("creeper_banner_pattern".into(), 0),
            ("bo".into(), 15),
            ("base".into(), 1),
            ("b".into(), 15),
            (":circle".into(), 6),
            ("other:border".into(), 15),
            ("stripe top".into(), 15),
            ("stone".into(), 15),
            ("".into(), 15),
            ("border".into(), 16),
            ("bo".into(), u32::MAX),
        ];
        assert_eq!(
            bedrock_pattern_entries_colored(&wire_rows, true),
            vec![
                ("border".to_string(), 0),
                ("bricks".to_string(), 14),
                ("creeper".to_string(), 15),
                ("border".to_string(), 0),
                ("base".to_string(), 14),
                ("base".to_string(), 0),
                ("circle".to_string(), 9),
            ]
        );
        // The stored-form entry point over the same rows
        // must NOT un-invert the long spellings: the two
        // colour readings stay distinct, so a caller mixing
        // them up is caught here, not on the wire.
        assert_eq!(
            bedrock_pattern_entries(&wire_rows[..3]),
            vec![
                ("border".to_string(), 15),
                ("bricks".to_string(), 1),
                ("creeper".to_string(), 0),
            ]
        );
    }

    #[test]
    fn fused_wire_conversion_matches_stored_entries() {
        // `bedrock_wire_pattern_entries` converts directly
        // (one table scan, no intermediate owned long ids, no
        // un-invert-then-re-invert of a wire colour) and
        // `bedrock_pattern_entries_colored` reads the colour
        // direction off the returned code; pin both against
        // the stored form over every table row and dye, so
        // the fused paths cannot drift from the round trip
        // they replaced. This also pins the discriminator
        // they rely on: no long id, alias or item name is
        // spelled as any wire code.
        let rows: Vec<(&str, &str)> = BEDROCK_PATTERN_CODES
            .iter()
            .copied()
            .chain([("base", "b")])
            .collect();
        for (long, code) in &rows {
            assert_ne!(long, code, "{long}");
            for dye in 0..=15u32 {
                let stored = vec![(long.to_string(), dye)];
                let wire = vec![(code.to_string(), 15 - dye)];
                assert_eq!(
                    bedrock_wire_pattern_entries(&stored), wire,
                    "{long}/{dye}");
                // Wire form in is wire form out (idempotent,
                // colour kept, never double-inverted), and
                // normalises back to the stored pair.
                assert_eq!(
                    bedrock_wire_pattern_entries(&wire), wire,
                    "{code}/{dye}");
                assert_eq!(
                    bedrock_pattern_entries(&wire), stored,
                    "{code}/{dye}");
                // Namespaced spellings take the same path.
                assert_eq!(
                    bedrock_wire_pattern_entries(&[(
                        format!("minecraft:{long}"), dye)]),
                    wire, "minecraft:{long}/{dye}");
                assert_eq!(
                    bedrock_pattern_entries(&[(
                        format!("minecraft:{code}"), 15 - dye)]),
                    stored, "minecraft:{code}/{dye}");
            }
            // A dye past 15 drops in both forms.
            for bad in [16, u32::MAX] {
                assert!(bedrock_wire_pattern_entries(
                    &[(long.to_string(), bad)]).is_empty(), "{long}");
                assert!(bedrock_wire_pattern_entries(
                    &[(code.to_string(), bad)]).is_empty(), "{code}");
                assert!(bedrock_pattern_entries(
                    &[(code.to_string(), bad)]).is_empty(), "{code}");
            }
        }
        // Alias and pattern-item spellings are stored form,
        // never wire form: their Horizon dye inverts on the
        // way out, exactly as the long id's does.
        for (spelling, code) in [
            ("brick", "bri"),
            ("field_masoned", "bri"),
            ("bordure_indented", "cbo"),
            ("creeper_charge", "cre"),
            ("skull_charge", "sku"),
            ("flower_charge", "flo"),
            ("creeper_banner_pattern", "cre"),
            ("field_masoned_banner_pattern", "bri"),
            ("flower_charge_banner_pattern", "flo"),
            ("guster_banner_pattern", "gus"),
        ] {
            assert_eq!(
                bedrock_wire_pattern_entries(
                    &[(spelling.to_string(), 14)]),
                vec![(code.to_string(), 1)],
                "{spelling}");
            assert_eq!(
                bedrock_pattern_entries(
                    &[(spelling.to_string(), 14)]).len(),
                1, "{spelling}");
        }
        // The allocating fallback spellings keep their old
        // semantics beside the borrowed fast path:
        // codec-defaulted `:border` resolves, foreign and
        // second-colon namespaces and non-patterns drop.
        assert_eq!(
            bedrock_wire_pattern_entries(
                &[(":border".to_string(), 0)]),
            vec![("bo".to_string(), 15)]);
        assert_eq!(
            bedrock_pattern_entries(&[(":bo".to_string(), 15)]),
            vec![("border".to_string(), 0)]);
        for spelling in [
            "other:border", "minecraft:other:border", "stone",
            "", "minecraft:", "border.foo", "border/top",
        ] {
            assert!(bedrock_wire_pattern_entries(
                &[(spelling.to_string(), 0)]).is_empty(),
                "{spelling}");
            assert!(bedrock_pattern_entries(
                &[(spelling.to_string(), 0)]).is_empty(),
                "{spelling}");
        }
        // The canonical-id fast path borrows an
        // already-canonical spelling (eq/hash allocate
        // nothing for the stored form). An exact alias
        // spelling, bare or namespaced, likewise borrows
        // its fixed canonical id instead of allocating it
        // with `format!` per comparison; a bare non-alias
        // spelling still allocates the normalized form.
        assert!(matches!(
            canonical_id("minecraft:border"),
            std::borrow::Cow::Borrowed("minecraft:border")));
        assert!(matches!(
            canonical_pattern_ref_id("minecraft:border"),
            std::borrow::Cow::Borrowed("minecraft:border")));
        for (alias, canonical) in [
            ("brick", "minecraft:bricks"),
            ("minecraft:brick", "minecraft:bricks"),
            ("field_masoned", "minecraft:bricks"),
            ("minecraft:field_masoned", "minecraft:bricks"),
            ("bordure_indented", "minecraft:curly_border"),
            ("minecraft:bordure_indented", "minecraft:curly_border"),
            ("creeper_charge", "minecraft:creeper"),
            ("minecraft:creeper_charge", "minecraft:creeper"),
            ("skull_charge", "minecraft:skull"),
            ("minecraft:skull_charge", "minecraft:skull"),
            ("flower_charge", "minecraft:flower"),
            ("minecraft:flower_charge", "minecraft:flower"),
        ] {
            assert!(
                matches!(
                    canonical_pattern_ref_id(alias),
                    std::borrow::Cow::Borrowed(id) if id == canonical),
                "{alias}");
        }
        // Non-exact alias spellings keep folding by value
        // through the normalize path, and a foreign
        // namespace never folds.
        assert_eq!(
            &*canonical_pattern_ref_id(":brick"),
            "minecraft:bricks");
        assert_eq!(
            &*canonical_pattern_ref_id("other:brick"),
            "other:brick");
        assert_eq!(
            &*canonical_pattern_ref_id("border"),
            "minecraft:border");
        // `BannerLayer::new`'s single canonicalisation pass
        // keeps the two-pass semantics: alias and
        // codec-defaulted spellings fold, a foreign
        // namespace does not, and a codec-invalid spelling
        // is stored verbatim.
        assert_eq!(
            BannerLayer::new(":brick", "red").pattern.id(),
            Some("minecraft:bricks"));
        assert_eq!(
            BannerLayer::new("other:brick", "red").pattern.id(),
            Some("other:brick"));
        assert_eq!(
            BannerLayer::new("", "red").pattern.id(), Some(""));
        assert_eq!(
            BannerLayer::new("minecraft:", "red").pattern.id(),
            Some("minecraft:"));
        assert_eq!(
            BannerLayer::new("brick ", "red").pattern.id(),
            Some("brick "));
    }

    #[test]
    fn canonicalisation_form_split_and_output_capacity() {
        // `canonical_bedrock_wire_pattern_code` compares only
        // the column the spelling's form can match: wire
        // codes are at most three bytes, every long id,
        // alias and pattern-item name is longer, and only a
        // pattern-item name ends in `_banner_pattern`. Pin
        // both sides of that split over the tables, so a
        // future pattern breaking it fails here instead of
        // silently resolving through the wrong column.
        for (long, code) in BEDROCK_PATTERN_CODES {
            assert!(code.len() <= 3, "{code}");
            assert!(long.len() > 3, "{long}");
            assert!(
                !long.ends_with("_banner_pattern"), "{long}");
            assert!(
                !code.ends_with("_banner_pattern"), "{code}");
            // Both spellings still resolve to the same row.
            assert_eq!(
                canonical_bedrock_wire_pattern_code(long),
                Some((long, code)), "{long}");
            assert_eq!(
                canonical_bedrock_wire_pattern_code(code),
                Some((long, code)), "{code}");
        }
        assert_eq!(
            canonical_bedrock_wire_pattern_code("base"),
            Some(("base", "b")));
        assert_eq!(
            canonical_bedrock_wire_pattern_code("b"),
            Some(("base", "b")));
        for (item, pattern) in BEDROCK_PATTERN_ITEMS {
            assert!(item.len() > 3, "{item}");
            assert!(
                item.ends_with("_banner_pattern"), "{item}");
            let row = BEDROCK_PATTERN_CODES
                .iter()
                .find(|(long, _)| *long == pattern)
                .copied();
            assert_eq!(
                canonical_bedrock_wire_pattern_code(item),
                row, "{item}");
        }
        // The Java charge item spellings take the same
        // suffix branch, and the alias stems the long-id
        // branch, exactly as the unsplit scan resolved them.
        for (spelling, long) in [
            ("creeper_charge_banner_pattern", "creeper"),
            ("skull_charge_banner_pattern", "skull"),
            ("flower_charge_banner_pattern", "flower"),
            ("brick", "bricks"),
            ("field_masoned", "bricks"),
            ("bordure_indented", "curly_border"),
            ("creeper_charge", "creeper"),
            ("skull_charge", "skull"),
            ("flower_charge", "flower"),
        ] {
            assert!(spelling.len() > 3, "{spelling}");
            assert_eq!(
                canonical_bedrock_wire_pattern_code(spelling)
                    .map(|(long, _)| long),
                Some(long), "{spelling}");
        }
        // The binary searches' premises: the table's first
        // 38 rows are in long-id order (only the appended
        // tail sits outside it, resolved linearly -- the
        // row loop above resolves those four too), and the
        // compile-time code-sorted copy is exactly the same
        // rows in code order. A row inserted unsorted into
        // the prefix, or a derivation that dropped or
        // duplicated a row, fails here instead of silently
        // missing a pattern at lookup time.
        assert!(BEDROCK_PATTERN_CODES[..38]
            .windows(2)
            .all(|w| w[0].0 < w[1].0));
        assert!(BEDROCK_PATTERN_CODES_BY_CODE
            .windows(2)
            .all(|w| w[0].1 < w[1].1));
        assert_eq!(
            BEDROCK_PATTERN_CODES_BY_CODE.len(),
            BEDROCK_PATTERN_CODES.len());
        for row in BEDROCK_PATTERN_CODES {
            assert!(
                BEDROCK_PATTERN_CODES_BY_CODE.contains(&row),
                "{row:?}");
        }
        // Misses in each form stay misses: a short spelling
        // naming no code, a long spelling naming no pattern,
        // a `_banner_pattern` suffix naming no pattern
        // item (the generic item included) -- the suffix
        // branch must not invent a row for them -- and the
        // near-misses of a prefix row, a tail row and a
        // wire code the binary searches must not round to
        // their neighbour.
        for spelling in [
            "", "x", "zz", "abc", "stone", "banner",
            "fake_banner_pattern", "banner_pattern",
            "evilbanner_pattern", "bordere", "glob",
            "flowx", "gusterx", "piglinx", "bo1",
        ] {
            assert_eq!(
                canonical_bedrock_wire_pattern_code(spelling),
                None, "{spelling}");
        }
        // Both hot conversions size their output once for
        // the input instead of growing it from empty: with
        // seven of eight pairs dropping, the returned `Vec`
        // still carries the input's capacity, and the one
        // surviving entry is unchanged in each form.
        let mut cases: Vec<(String, u32)> = (0..7)
            .map(|_| ("stone".to_string(), 1))
            .collect();
        cases.push(("border".to_string(), 0));
        let stored = bedrock_pattern_entries(&cases);
        assert_eq!(stored, vec![("border".to_string(), 0)]);
        assert_eq!(stored.capacity(), cases.len());
        let wire = bedrock_wire_pattern_entries(&cases);
        assert_eq!(wire, vec![("bo".to_string(), 15)]);
        assert_eq!(wire.capacity(), cases.len());
    }

    #[test]
    fn fast_bedrock_bare_single_scan_keeps_fallback_spellings() {
        // `fast_bedrock_bare` no longer scans a bare spelling
        // for a colon before scanning its charset: `:` fails
        // the charset, so foreign, codec-defaulted and
        // second-colon spellings still take the allocating
        // `valid_pattern_id` path (`None` here), exactly as
        // the two-scan form routed them. Pin both sides, so
        // a charset change admitting `:` fails here instead
        // of letting a foreign namespace ride the fast path
        // as a bare pattern.
        for (pattern, bare) in [
            ("border", Some("border")),
            ("bo", Some("bo")),
            ("field_masoned", Some("field_masoned")),
            ("minecraft:border", Some("border")),
            ("minecraft:bo", Some("bo")),
            // Writer-shaped but no pattern: the canonical
            // lookup, not this shape check, drops it.
            ("pattern_2", Some("pattern_2")),
            ("", None),
            ("minecraft:", None),
            (":border", None),
            ("other:border", None),
            ("minecraft:other:border", None),
            ("border:", None),
            ("Border", None),
            ("minecraft:Border", None),
            ("border.foo", None),
            ("border/top", None),
            ("minecraft:border.foo", None),
        ] {
            assert_eq!(
                fast_bedrock_bare(pattern), bare, "{pattern}");
        }
        // The fallback spellings keep their semantics
        // through the conversion: codec-defaulted resolves,
        // a foreign namespace drops.
        assert_eq!(
            bedrock_pattern_entries(
                &[(":border".to_string(), 0)]),
            vec![("border".to_string(), 0)]);
        assert!(bedrock_pattern_entries(
            &[("other:border".to_string(), 0)]).is_empty());
    }

    #[test]
    fn patterns_nbt_rows_match_wire_entries_and_size_once() {
        // `bedrock_patterns_nbt` writes the borrowed wire
        // rows straight into compounds instead of building
        // the owned `bedrock_wire_pattern_entries` Vec (a
        // `String` per layer) only to copy each code into
        // its tag; pin the tag rows against that owned
        // conversion over every table row, the alias /
        // item-name / field spellings and the refusals, so
        // the borrowed path cannot drift from it.
        let mut cases: Vec<(String, u32)> = BEDROCK_PATTERN_CODES
            .iter()
            .enumerate()
            .map(|(i, (long, _))| {
                (long.to_string(), (i % 16) as u32)
            })
            .collect();
        cases.extend([
            ("bo".to_string(), 15),
            ("minecraft:field_masoned".to_string(), 14),
            ("creeper_banner_pattern".to_string(), 0),
            ("base".to_string(), 14),
            ("b".to_string(), 15),
            (":circle".to_string(), 9),
            ("other:border".to_string(), 1),
            ("stone".to_string(), 1),
            ("border".to_string(), 16),
            ("bo".to_string(), u32::MAX),
        ]);
        let expected = Tag::List(
            bedrock_wire_pattern_entries(&cases)
                .into_iter()
                .map(|(pattern, dye)| {
                    Tag::compound([
                        ("Color", Tag::Int(dye as i32)),
                        (
                            "Pattern",
                            Tag::String(pattern.as_str().into()),
                        ),
                    ])
                })
                .collect(),
        );
        assert_eq!(bedrock_patterns_nbt(&cases), expected);
        // Both NBT directions size their output once for
        // the input instead of growing it from empty: with
        // seven of eight entries dropping, the returned
        // list / layer Vec still carries the input's
        // capacity, and the survivor is unchanged.
        let mut dropping: Vec<(String, u32)> = (0..7)
            .map(|_| ("stone".to_string(), 1))
            .collect();
        dropping.push(("border".to_string(), 0));
        let Tag::List(rows) = bedrock_patterns_nbt(&dropping)
        else {
            panic!("patterns NBT is a list");
        };
        assert_eq!(rows.len(), 1);
        assert_eq!(rows.capacity(), dropping.len());
        assert_eq!(
            rows[0],
            Tag::compound([
                ("Color", Tag::Int(15)),
                ("Pattern", Tag::String("bo".into())),
            ])
        );
        let mut saved: Vec<Tag> = (0..7)
            .map(|_| layer("stone", "not_a_color"))
            .collect();
        saved.push(layer("border", "white"));
        let decoded = layers_from_nbt(Some(&Tag::List(saved)));
        assert_eq!(
            decoded,
            vec![BannerLayer::new("border", "white")]
        );
        assert_eq!(decoded.capacity(), 8);
    }

    #[test]
    fn held_banner_gate_is_the_base_color_predicate() {
        // Held resolution gates on
        // `bedrock_banner_base_color(item, 0)` alone instead
        // of also calling `bedrock_is_banner_item`: pin the
        // subset relation that makes the single check the
        // same union (every loom banner resolves a `Base`
        // at meta 0; the placed forms are the only
        // addition), over every dye and banner form, and
        // pin the gate's observable behaviour -- a side
        // design survives exactly for the banner forms and
        // is refused for everything else.
        let side = [("border".to_string(), 0)];
        let kept = vec![("border".to_string(), 0)];
        let mut accepted: Vec<String> = vec![
            "banner".into(),
            "minecraft:banner".into(),
            "ominous_banner".into(),
            "minecraft:ominous_banner".into(),
            "standing_banner".into(),
            "wall_banner".into(),
            "silver_banner".into(),
            "silver_wall_banner".into(),
            "silver_standing_banner".into(),
        ];
        for (dye, _) in
            crate::firework::DYE_FIREWORK_COLORS.iter()
        {
            accepted.push(format!("{dye}_banner"));
            accepted.push(format!("minecraft:{dye}_banner"));
            accepted.push(format!("{dye}_wall_banner"));
            accepted.push(format!("{dye}_standing_banner"));
        }
        for item in &accepted {
            assert!(
                !bedrock_is_banner_item(item)
                    || bedrock_banner_base_color(item, 0)
                        .is_some(),
                "{item}");
            assert!(
                bedrock_banner_base_color(item, 0).is_some(),
                "{item}");
            assert_eq!(
                bedrock_held_banner_pattern_entries(
                    item, &side, None),
                kept, "{item}");
        }
        for item in [
            "stone", "shield", "fake_banner",
            "fake_wall_banner", "fake_standing_banner",
            "other:red_banner", "minecraft:other:red_banner",
            "", "_banner", "banner_banner",
            "ominous_wall_banner",
        ] {
            assert!(
                !bedrock_is_banner_item(item)
                    || bedrock_banner_base_color(item, 0)
                        .is_some(),
                "{item}");
            assert_eq!(
                bedrock_banner_base_color(item, 0), None,
                "{item}");
            assert!(
                bedrock_held_banner_pattern_entries(
                    item, &side, None)
                .is_empty(),
                "{item}");
        }
    }

    #[test]
    fn decode_single_pass_and_stack_text_keep_semantics() {
        // The decoder reads a layer compound in one pass
        // and decodes short ASCII fields off the stack
        // instead of two keyed lookups plus a `String` per
        // field; pin the semantics both replaced. Extra
        // keys (sorting before, between and after the two
        // fields) are ignored, a non-compound entry and
        // wrong-typed fields drop only their own layer,
        // and the survivors keep order and value.
        let saved = Tag::List(vec![
            Tag::compound([
                ("aaa", Tag::Int(1)),
                ("color", Tag::String("silver".into())),
                ("extra", Tag::String("x".into())),
                (
                    "pattern",
                    Tag::String("minecraft:brick".into()),
                ),
                ("zzz", Tag::Int(2)),
            ]),
            Tag::String("not a layer".into()),
            Tag::compound([
                ("pattern", Tag::Int(3)),
                ("color", Tag::String("red".into())),
            ]),
            Tag::compound([
                (
                    "pattern",
                    Tag::String("minecraft:border".into()),
                ),
                ("color", Tag::Int(14)),
            ]),
            layer("minecraft:globe", "blue"),
        ]);
        assert_eq!(
            layers_from_nbt(Some(&saved)),
            vec![
                BannerLayer::new("bricks", "light_gray"),
                BannerLayer::new("globe", "blue"),
            ]
        );
        // The inline holder likewise: extra keys ignored,
        // a missing or wrong-typed field drops the layer.
        let inline = |fields: Vec<(&str, Tag)>| {
            Tag::compound([
                ("pattern", Tag::compound(fields)),
                ("color", Tag::String("red".into())),
            ])
        };
        let saved = Tag::List(vec![
            inline(vec![
                ("asset_id", Tag::String("flower".into())),
                ("extra", Tag::Int(1)),
                (
                    "translation_key",
                    Tag::String("k".into()),
                ),
            ]),
            inline(vec![(
                "asset_id",
                Tag::String("flower".into()),
            )]),
            inline(vec![
                ("asset_id", Tag::Int(1)),
                (
                    "translation_key",
                    Tag::String("k".into()),
                ),
            ]),
        ]);
        let decoded = layers_from_nbt(Some(&saved));
        assert_eq!(decoded.len(), 1);
        assert!(matches!(
            &decoded[0].pattern,
            PatternRef::Inline { asset, .. }
                if &**asset == "minecraft:flower"
        ));
        // Past the stack buffer, and off ASCII, the exact
        // lossy text is what gets judged and stored: a
        // long foreign id and a long / non-ASCII
        // translation key survive verbatim, while an
        // unpaired surrogate lossy-decodes to the
        // replacement character and fails as the non-dye /
        // invalid id it always was.
        let long_id =
            format!("other:{}", "a".repeat(200));
        let long_key = "k".repeat(200);
        let saved = Tag::List(vec![
            layer(&long_id, "red"),
            Tag::compound([
                (
                    "pattern",
                    Tag::compound([
                        (
                            "asset_id",
                            Tag::String("flower".into()),
                        ),
                        (
                            "translation_key",
                            Tag::String(
                                long_key.as_str().into(),
                            ),
                        ),
                    ]),
                ),
                ("color", Tag::String("red".into())),
            ]),
            Tag::compound([
                (
                    "pattern",
                    Tag::compound([
                        (
                            "asset_id",
                            Tag::String("flower".into()),
                        ),
                        (
                            "translation_key",
                            Tag::String("caf\u{e9}".into()),
                        ),
                    ]),
                ),
                ("color", Tag::String("red".into())),
            ]),
            Tag::compound([
                (
                    "pattern",
                    Tag::String("minecraft:border".into()),
                ),
                (
                    "color",
                    Tag::String(
                        horizon_core::nbt::JavaString(
                            vec![0xd800],
                        ),
                    ),
                ),
            ]),
            Tag::compound([
                (
                    "pattern",
                    Tag::String(
                        horizon_core::nbt::JavaString(
                            "minecraft:bord"
                                .encode_utf16()
                                .chain([0xd800])
                                .chain("er".encode_utf16())
                                .collect(),
                        ),
                    ),
                ),
                ("color", Tag::String("red".into())),
            ]),
        ]);
        let decoded = layers_from_nbt(Some(&saved));
        assert_eq!(decoded.len(), 3);
        assert_eq!(
            decoded[0].pattern.id(),
            Some(long_id.as_str())
        );
        let keys: Vec<&str> = decoded[1..]
            .iter()
            .map(|l| match &l.pattern {
                PatternRef::Inline {
                    translation_key,
                    ..
                } => &**translation_key,
                PatternRef::Id(_) => {
                    panic!("inline layer")
                }
            })
            .collect();
        assert_eq!(keys, vec![long_key.as_str(), "caf\u{e9}"]);
    }

    /// The single-pass `is_canonical_id` must agree with the
    /// split-and-rescan form it replaced on every short
    /// spelling over an alphabet covering both charsets'
    /// difference (`/`), the separator, the shared bytes and
    /// an uppercase refusal: empty halves, a second colon
    /// and a slash in the namespace included, so the fused
    /// state machine cannot drift from the semantics
    /// equality/hash and the decoder's fast path rely on.
    #[test]
    fn canonical_id_single_pass_matches_split_form() {
        fn reference(raw: &str) -> bool {
            let Some((namespace, path)) = raw.split_once(':')
            else {
                return false;
            };
            !namespace.is_empty()
                && !path.is_empty()
                && namespace.bytes().all(|b| {
                    matches!(
                        b,
                        b'a'..=b'z' | b'0'..=b'9' | b'_' | b'.' | b'-'
                    )
                })
                && path.bytes().all(|b| {
                    matches!(
                        b,
                        b'a'..=b'z'
                            | b'0'..=b'9'
                            | b'_'
                            | b'.'
                            | b'-'
                            | b'/'
                    )
                })
        }
        const ALPHABET: &[u8] = b"a:/._-A0";
        // Every string of length 0..=5, generated by counting
        // in base `ALPHABET.len()` so no spelling is skipped.
        for len in 0..=5usize {
            for mut code in 0..ALPHABET.len().pow(len as u32) {
                let mut raw = String::with_capacity(len);
                for _ in 0..len {
                    raw.push(
                        ALPHABET[code % ALPHABET.len()] as char,
                    );
                    code /= ALPHABET.len();
                }
                assert_eq!(
                    is_canonical_id(&raw),
                    reference(&raw),
                    "{raw:?}"
                );
                // `canonical_id`'s colon rule must land on
                // exactly the normalize-or-verbatim result:
                // an explicit-namespace spelling is its own
                // canonical form when the codec accepts it
                // and stays verbatim when it refuses, so
                // only bare / empty-namespace spellings may
                // change (by gaining `minecraft:`).
                let expected = match valid_pattern_id(&raw) {
                    Some(id) => {
                        std::borrow::Cow::Owned(id)
                    }
                    None => std::borrow::Cow::Borrowed(
                        raw.as_str(),
                    ),
                };
                assert_eq!(
                    &*canonical_id(&raw),
                    &*expected,
                    "{raw:?}"
                );
            }
        }
        // The spellings the fast paths actually meet, plus
        // the lone `..` namespace the decoder guard adds.
        for (raw, canonical) in [
            ("minecraft:bricks", true),
            ("minecraft:dir/stone", true),
            ("..:x", true),
            ("brick", false),
            (":brick", false),
            ("minecraft:", false),
            ("minecraft:a:b", false),
            ("a/b:c", false),
            ("Minecraft:brick", false),
            ("", false),
        ] {
            assert_eq!(is_canonical_id(raw), canonical, "{raw}");
            assert_eq!(
                is_valid_canonical_id(raw),
                canonical && raw != "..:x",
                "{raw}"
            );
        }
        // The colon rule on the spellings hash/encode meet:
        // explicit namespaces borrow verbatim (valid, foreign,
        // codec-refused and non-ASCII alike), bare and
        // empty-namespace forms gain the default namespace,
        // and no alias fold happens at this layer (`brick`
        // gains a namespace, never an `s`).
        for (raw, canonical) in [
            ("minecraft:bricks", "minecraft:bricks"),
            ("other:flower", "other:flower"),
            ("..:x", "..:x"),
            ("Minecraft:brick", "Minecraft:brick"),
            ("minecraft:a:b", "minecraft:a:b"),
            ("minecraft:", "minecraft:"),
            ("caf\u{e9}:x", "caf\u{e9}:x"),
            ("brick", "minecraft:brick"),
            (":brick", "minecraft:brick"),
            ("", ""),
            (":", ":"),
        ] {
            assert_eq!(&*canonical_id(raw), canonical, "{raw}");
        }
    }
}
