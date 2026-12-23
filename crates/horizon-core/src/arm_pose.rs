//! `HumanoidModel.ArmPose`: how a humanoid model poses an arm, and the names an item declaration gives them.
//!
//! Bedrock wiring: protocol 766 has no server-to-client
//! arm-pose/model-angle channel; the client derives the
//! held-use arm pose from the `SetActorData`
//! USING_ITEM/BLOCKING metadata flags plus the
//! `MobEquipment` held item. This module is the single
//! owner of which pose raises which of those flags
//! ([`ArmPose::bedrock_flags`], over the private
//! using-item/blocking tables; `bedrock_using_item` is
//! a `test`/`test-support`-only wrapper over the former
//! for this file's and the `animations` tests): production
//! `animations::PoseState::apply_use` computes the pose
//! via `UseAnimation::bedrock_arm_pose` and both wire
//! flags via `UseAnimation::bedrock_flags`, which
//! delegates to [`ArmPose::bedrock_flags`]
//! (`server::begin_use` /
//! `broadcast_pose` broadcast them in `SetActorData`),
//! and `player::Player::use_item_meta` — the derivation
//! `sync_state` writes into `PlayerState` for the same
//! packet — poses its eating/bow/shield state as
//! `Item`/`Bow`/`Block` and reads the same flags, and
//! `entities::mob_metadata_bytes` poses a drawing ranged
//! mob as `Bow`/`CrossbowCharge` and reads
//! `bedrock_flags(false).0` for its USING_ITEM metadata
//! flag. The one distinction a pose cannot express is
//! eat/drink vs bundle (all three pose as
//! [`ArmPose::Item`], only eat/drink raise USING_ITEM);
//! the two player paths pass that single kind check into
//! `bedrock_flags` (the mob path passes `false`) — there
//! is no second local flag table or eat/drink exception. Declaration names ([`ArmPose::name`] /
//! [`ArmPose::from_name`], also the serde spelling) are
//! read in production only by `horizon-items` loading
//! `horizon-mod-item-arm-poses.json` into `ItemInfo`
//! (that file is still written by nothing and the stored
//! pose is never read back, so a declared mod pose has
//! no output effect yet); the `horizon_adapter`
//! name wrappers and `animations::ArmPoseExt` folds are
//! test-only callers (`name`/`from_name`/`VANILLA` are
//! `pub(crate)` in production, public only under
//! `test`/`test-support`, compile-enforced; the `Deserialize`
//! impl uses them crate-internally and is the production
//! serde surface, while the `Serialize` impl has no
//! production caller — nothing writes a declared pose —
//! and is `test`/`test-support`-gated, compile-enforced),
//! and `horizon-gameplay`'s mod-item
//! conversion is enum-to-enum and never touches names.
//! That conversion's other side is the one duplicate
//! type: `horizon-mod-vocab::ArmPose`, the mod-API
//! vocabulary enum (its own serde derive and
//! `two_handed`/`affects_offhand`, for mods), converted
//! variant-by-variant in `horizon-gameplay`; it is not
//! a second Bedrock flag/name owner — no production
//! path derives wire flags or declaration names from
//! it. `horizon-mod-package::content::Item::arm_pose`
//! carries this type, but nothing loads or reads that
//! record's pose in production either. The client-render helpers —
//! `ArmPose::two_handed`, `ArmPose::affects_offhand`
//! and `application_order` — are `#[cfg(test)]` /
//! `test-support`-gated, compile-enforced (their only
//! callers are tests; the `animations::ArmPoseExt`
//! fold is likewise test-gated);
//! `ArmPose::custom_angles` /
//! `ArmPose::apply_custom_angles` have no caller outside
//! this file's tests at all and are `#[cfg(test)]`-gated
//! private, compile-enforced:
//! `HumanoidModel.setupAnim` logic with no Bedrock
//! server output to change until a client-content path
//! for declared/custom poses exists (a `mod_content`
//! build step writing the arm-poses file plus Bedrock
//! item/attachable animation definitions). The
//! one-use-at-a-time rule that stops an offhand shield
//! blocking during a bow draw is `LivingEntity` use-hand
//! logic owned by `player.rs` `set_blocking` /
//! `start_eating`, not `affects_offhand`, whose truth
//! table deliberately differs.

/// `HumanoidModel.ArmPose`'s constants, the arm poses a humanoid model has.
// exhaustive: vanilla constants and a resolved client registration
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ArmPose {
    Empty,
    Item,
    Block,
    Bow,
    CrossbowHold,
    CrossbowCharge,
    /// Raising a trident to throw it (or to launch with Riptide).
    ThrowTrident,
    /// Playing a goat horn.
    TootHorn,
    /// Looking through a spyglass (`HumanoidModel.ArmPose.SPYGLASS`).
    Spyglass,
    /// A spear held out (`HumanoidModel.ArmPose.SPEAR`), at rest or charging.
    Spear,
    /// A brush being used (`HumanoidModel.ArmPose.BRUSH`).
    Brush,
    /// A client registration resolved before animation. `angles` holds the
    /// right arm's then the left arm's model rotations (radians, x/y/z) as
    /// IEEE bits; non-finite components preserve the base model angle (see
    /// `ArmPose::apply_custom_angles`). It has no declaration name and is
    /// never (de)serialized: a declaration naming a pose names a vanilla one.
    Custom {
        slot: u32,
        both: bool,
        offhand: bool,
        angles: [[u32; 3]; 2],
    },
}

impl ArmPose {
    /// Vanilla's constants, in declaration order: every pose a declaration
    /// can name. `Custom` is a client registration, not a constant, so it is
    /// not listed.
    // The one table both visibilities alias: the
    // test/`test-support` surface and the production
    // `pub(crate)` surface cannot drift apart, because
    // there is no second copy of the list to edit.
    const VANILLA_ALL: [Self; 11] = [
        Self::Empty,
        Self::Item,
        Self::Block,
        Self::Bow,
        Self::CrossbowHold,
        Self::CrossbowCharge,
        Self::ThrowTrident,
        Self::TootHorn,
        Self::Spyglass,
        Self::Spear,
        Self::Brush,
    ];
    #[cfg(any(test, feature = "test-support"))]
    pub const VANILLA: [Self; 11] = Self::VANILLA_ALL;
    #[cfg(not(any(test, feature = "test-support")))]
    pub(crate) const VANILLA: [Self; 11] = Self::VANILLA_ALL;

    /// Variant names for formats that need the hint,
    /// derived from the single spelling table. An
    /// associated const (not a local in the
    /// `Deserialize` impl) so the option-wrapped form's
    /// bounded recursion below re-enters
    /// `deserialize_enum` with the same hint instead of
    /// restarting the whole impl — restarting it is
    /// what made that recursion unbounded.
    const VARIANTS: [&str; 11] = {
        let mut names = [""; 11];
        let mut i = 0;
        while i < names.len() {
            names[i] = match Self::VANILLA_ALL[i].name_table() {
                Some(name) => name,
                None => "",
            };
            i += 1;
        }
        names
    };

    /// How deep the option-wrapped plain forms (the pose
    /// itself and the map form's unit payload) may nest
    /// before the `Deserialize` impl refuses them:
    /// each `Some` layer is one stack frame of
    /// recursion a value tree controls, so unbounded
    /// nesting was a stack-overflow abort, not an
    /// error. 128 mirrors serde_json's own recursion
    /// limit; no declaration nests anywhere near it.
    const MAX_OPTION_DEPTH: u8 = 128;

    /// The name an item declaration gives this pose (`bow_and_arrow` for
    /// the bow pose, snake_case otherwise). This table is the single
    /// owner of the spelling: the `Serialize`/`Deserialize` impls below
    /// go through it (and [`ArmPose::from_name`]), so the declaration
    /// spelling `horizon_adapter`/`animations` use and the serialized
    /// spelling `horizon-items` loads
    /// (`horizon-mod-item-arm-poses.json`) cannot drift apart — there is
    /// no second serde rename table. `Custom` has no declaration name.
    // The one spelling table both visibilities delegate
    // to, so the test surface cannot drift from the
    // production spelling `horizon-items` loads.
    const fn name_table(self) -> Option<&'static str> {
        Some(match self {
            Self::Empty => "empty",
            Self::Item => "item",
            Self::Block => "block",
            Self::Bow => "bow_and_arrow",
            Self::CrossbowHold => "crossbow_hold",
            Self::CrossbowCharge => "crossbow_charge",
            Self::ThrowTrident => "throw_trident",
            Self::TootHorn => "toot_horn",
            Self::Spyglass => "spyglass",
            Self::Spear => "spear",
            Self::Brush => "brush",
            Self::Custom { .. } => return None,
        })
    }
    #[cfg(any(test, feature = "test-support"))]
    #[must_use]
    pub const fn name(self) -> Option<&'static str> {
        self.name_table()
    }
    #[cfg(not(any(test, feature = "test-support")))]
    #[must_use]
    pub(crate) const fn name(self) -> Option<&'static str> {
        self.name_table()
    }

    /// The vanilla pose a declaration name gives, the strict inverse of
    /// [`ArmPose::name`]: unknown names (including `"custom"`) are `None`,
    /// never folded to a pose here; a caller wanting a fold applies its own.
    // `const` + `#[inline]`, like the forward direction
    // (`name`/`VANILLA` are const): the former plain `fn`
    // could not resolve a declaration name at compile time
    // at all, and its body was unavailable to the
    // `Deserialize` impl instantiated in `horizon-items`,
    // so every declared pose paid a cross-crate call into
    // an iterator scan. Dispatch on (length, first two
    // bytes) now selects at most one candidate pose —
    // the former scan tested up to eleven candidates,
    // each a `name_table` match, per lookup — and the
    // candidate is then verified byte-for-byte against
    // the one spelling table (`name_table`), so the
    // dispatch can only select or refuse, never spell a
    // pose itself, and no second name list can drift
    // from the table. The regression test below pins
    // every vanilla name plus same-length/same-prefix
    // near misses, so a spelling change that stale-dates
    // the dispatch keys fails there. The dispatch core
    // takes bytes, not `&str`: the `Deserialize`
    // `visit_bytes` arms resolve through it directly,
    // so a bytes-driving format no longer pays a
    // whole-name UTF-8 validation scan before the
    // byte-for-byte verification scan — an exact match
    // against the ASCII spelling table is valid UTF-8
    // by construction, and invalid UTF-8 simply cannot
    // match, so it stays refused, never lossily folded.
    #[inline]
    const fn from_name_table(bytes: &[u8]) -> Option<Self> {
        let first = if bytes.is_empty() { 0 } else { bytes[0] };
        let second = if bytes.len() < 2 { 0 } else { bytes[1] };
        // (length, first, second) is unique per vanilla
        // name: the two `sp` names differ in length and
        // the three length-5 `b`/`s` names in byte two.
        let pose = match (bytes.len(), first, second) {
            (5, b'e', b'm') => Self::Empty,
            (4, b'i', b't') => Self::Item,
            (5, b'b', b'l') => Self::Block,
            (13, b'b', b'o') => Self::Bow,
            (13, b'c', b'r') => Self::CrossbowHold,
            (15, b'c', b'r') => Self::CrossbowCharge,
            (13, b't', b'h') => Self::ThrowTrident,
            (9, b't', b'o') => Self::TootHorn,
            (8, b's', b'p') => Self::Spyglass,
            (5, b's', b'p') => Self::Spear,
            (5, b'b', b'r') => Self::Brush,
            _ => return None,
        };
        let candidate = match pose.name_table() {
            Some(candidate) => candidate.as_bytes(),
            None => return None,
        };
        if candidate.len() != bytes.len() {
            return None;
        }
        let mut offset = 0;
        while offset < candidate.len() {
            if candidate[offset] != bytes[offset] {
                return None;
            }
            offset += 1;
        }
        Some(pose)
    }

    /// The vanilla pose at a serialized variant index, the
    /// index half of the `Serialize`/`Deserialize` contract:
    /// out-of-range indices (including `Custom`'s declaration
    /// position) are `None`, never folded to a pose.
    // One discriminant dispatch on the index itself: the
    // former form converted `u64 -> usize` through
    // `try_from`, bounds-checked into `VANILLA`, and
    // copied the whole enum (the `Custom` payload makes
    // it far wider than a unit variant) out of the table
    // to recover a pose the index already names.
    // `const` + `#[inline]` (like `from_name`): the
    // `Deserialize` impl below is generic, so it is
    // instantiated in the loading crate (`horizon-items`),
    // where a plain private `fn` body is unavailable and
    // every declared pose paid a cross-crate call for
    // this table lookup; a pose table built at compile
    // time now resolves its indices there too. The
    // regression test below pins every index against its
    // `VANILLA` position, so this dispatch cannot drift
    // from the table it replaces.
    #[inline]
    const fn from_index(index: u64) -> Option<Self> {
        match index {
            0 => Some(Self::Empty),
            1 => Some(Self::Item),
            2 => Some(Self::Block),
            3 => Some(Self::Bow),
            4 => Some(Self::CrossbowHold),
            5 => Some(Self::CrossbowCharge),
            6 => Some(Self::ThrowTrident),
            7 => Some(Self::TootHorn),
            8 => Some(Self::Spyglass),
            9 => Some(Self::Spear),
            10 => Some(Self::Brush),
            _ => None,
        }
    }

    /// The vanilla pose at a signed serialized variant
    /// index: a deserializer holding the index signed
    /// presents the same index half of the serialized
    /// form, so it resolves exactly as [`ArmPose::from_index`]
    /// does, with negative indices refused, never folded.
    // Range-check then cast, delegating to the one index
    // dispatch above: the former `u64::try_from` kept
    // this (and the 128-bit forms) out of const contexts
    // and, without `#[inline]`, behind a cross-crate call
    // in the loading crate's `Deserialize` instantiation.
    #[inline]
    const fn from_signed_index(index: i64) -> Option<Self> {
        match index {
            0..=10 => Self::from_index(index as u64),
            _ => None,
        }
    }

    /// The vanilla pose at a 128-bit serialized variant
    /// index: a deserializer holding the index at that
    /// width (serde's `U128Deserializer`, or a generic
    /// value tree storing integers as `u128`) presents
    /// the same index half of the serialized form, so it
    /// resolves exactly as [`ArmPose::from_index`] does,
    /// with indices past `u64` refused, never folded or
    /// truncated to a pose.
    #[inline]
    const fn from_u128_index(index: u128) -> Option<Self> {
        match index {
            0..=10 => Self::from_index(index as u64),
            _ => None,
        }
    }

    /// The vanilla pose at a signed 128-bit serialized
    /// variant index: the signed counterpart of
    /// [`ArmPose::from_u128_index`], with negative
    /// indices refused, never folded.
    #[inline]
    const fn from_i128_index(index: i128) -> Option<Self> {
        match index {
            0..=10 => Self::from_index(index as u64),
            _ => None,
        }
    }

    /// The vanilla pose at a float-stored serialized
    /// variant index: a generic value tree storing
    /// numbers as `f64` (a JSON number written `3.0`
    /// held in a `serde_json::Value`, say) presents the
    /// same index half of the serialized form at that
    /// kind, so an exactly integral index resolves
    /// exactly as [`ArmPose::from_index`] does, while
    /// fractional, negative, out-of-range and
    /// non-finite values are refused, never truncated
    /// or rounded to a pose.
    #[inline]
    const fn from_f64_index(index: f64) -> Option<Self> {
        match index {
            0.0 => Some(Self::Empty),
            1.0 => Some(Self::Item),
            2.0 => Some(Self::Block),
            3.0 => Some(Self::Bow),
            4.0 => Some(Self::CrossbowHold),
            5.0 => Some(Self::CrossbowCharge),
            6.0 => Some(Self::ThrowTrident),
            7.0 => Some(Self::TootHorn),
            8.0 => Some(Self::Spyglass),
            9.0 => Some(Self::Spear),
            10.0 => Some(Self::Brush),
            _ => None,
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    #[must_use]
    #[inline]
    pub const fn from_name(name: &str) -> Option<Self> {
        Self::from_name_table(name.as_bytes())
    }
    #[cfg(not(any(test, feature = "test-support")))]
    #[must_use]
    #[inline]
    pub(crate) const fn from_name(name: &str) -> Option<Self> {
        Self::from_name_table(name.as_bytes())
    }

    /// Bedrock wire flag: this pose raises the
    /// `SetActorData` USING_ITEM metadata flag (the flag
    /// the Bedrock client derives the held-use arm pose
    /// from, together with the held item). Every distinct
    /// held-use pose raises it; `Empty`, the ordinary
    /// `Item` pose and a `Custom` registration (no Bedrock
    /// form) do not. Eat/drink also pose as `Item` yet
    /// raise the flag in vanilla while bundle does not —
    /// that kind distinction is not in the pose, so it is
    /// [`ArmPose::bedrock_flags`]' one non-pose input;
    /// this table is the only pose-to-flag owner.
    /// Absent in production (`bedrock_flags` is the sole
    /// production reader and nothing there calls this);
    /// public only under `test`/`test-support` for this
    /// file's and the `animations` tests, compile-enforced
    /// — ungated, it was dead code in the production build.
    #[cfg(any(test, feature = "test-support"))]
    const fn bedrock_using_item_table(self) -> bool {
        // Delegates to the one flag match in
        // [`ArmPose::bedrock_flags`] so the two flags can
        // never drift from the pair production reads.
        self.bedrock_flags(false).0
    }
    #[cfg(any(test, feature = "test-support"))]
    #[must_use]
    #[inline]
    pub const fn bedrock_using_item(self) -> bool {
        self.bedrock_using_item_table()
    }

    /// Bedrock wire flag: this pose raises the extended
    /// `SetActorData` BLOCKING flag on top of USING_ITEM.
    /// Shield block is the only such pose. Test-only: its
    /// only callers are this file's tests, so ungated it
    /// was dead code in the production build
    /// (`bedrock_flags` derives both flags itself and
    /// never called it), compile-enforced.
    #[cfg(test)]
    const fn bedrock_blocking(self) -> bool {
        self.bedrock_flags(false).1
    }

    /// Both Bedrock wire flags for this pose, `(using_item,
    /// blocking)` — the single derivation every production
    /// caller reads (`animations::PoseState::apply_use` via
    /// `UseAnimation::bedrock_flags`,
    /// `player::Player::use_item_meta`, and
    /// `entities::mob_metadata_bytes` for a drawing ranged
    /// mob). `eat_or_drink` is
    /// the one distinction the pose cannot express:
    /// eat/drink pose as [`ArmPose::Item`] like bundle, but
    /// only they raise USING_ITEM (flag 4 on a plain bundle
    /// open/insert would show a wrong held-use pose). It
    /// only ever lifts the `Item` pose: an `Empty` or
    /// `Custom` pose raises no flag even if a caller passes
    /// `eat_or_drink` for a state whose pose is not `Item`
    /// (e.g. eating state left set while a higher-priority
    /// pose wins in `use_item_meta`).
    // One exhaustive discriminant dispatch for both
    // flags: the former form re-tested the discriminant
    // three times per call (`matches!` for USING_ITEM,
    // `== Item` for the eat/drink lift, `== Block` for
    // BLOCKING) on a path read per pose broadcast /
    // metadata build. Exhaustive (no wildcard) so a new
    // pose cannot silently inherit a flag pair.
    // `const` (like `name`/`from_name`): a pose table
    // built at compile time resolves its wire flags
    // there too, instead of paying the dispatch at
    // runtime for a value already known statically.
    #[must_use]
    #[inline]
    pub const fn bedrock_flags(self, eat_or_drink: bool) -> (bool, bool) {
        match self {
            Self::Empty | Self::Custom { .. } => (false, false),
            Self::Item => (eat_or_drink, false),
            Self::Block => (true, true),
            Self::Bow
            | Self::CrossbowHold
            | Self::CrossbowCharge
            | Self::ThrowTrident
            | Self::TootHorn
            | Self::Spyglass
            | Self::Spear
            | Self::Brush => (true, false),
        }
    }

    /// Both hands hold the item (`BOW_AND_ARROW`'s and the crossbow's two).
    /// Client-render helper with no Bedrock server output; test-only.
    #[cfg(any(test, feature = "test-support"))]
    #[must_use]
    #[inline]
    pub const fn two_handed(self) -> bool {
        matches!(
            self,
            Self::Bow | Self::CrossbowHold | Self::CrossbowCharge | Self::Custom { both: true, .. }
        )
    }

    /// The other hand's pose gives way to this one.
    /// Client-render helper with no Bedrock server output; test-only.
    #[cfg(any(test, feature = "test-support"))]
    // One exhaustive dispatch: the former form called
    // `two_handed()` and then re-tested the discriminant
    // with `== Self::ThrowTrident`, and that derived
    // `PartialEq` compare also kept this (and
    // `application_order`) out of const contexts.
    // Exhaustive (no wildcard) so a new pose cannot
    // silently inherit an offhand verdict; the truth
    // table is unchanged (two-handed poses and
    // `ThrowTrident` affect the offhand, a `Custom`
    // registration answers with its own flag).
    #[must_use]
    #[inline]
    pub const fn affects_offhand(self) -> bool {
        match self {
            Self::Custom { offhand, .. } => offhand,
            Self::Bow
            | Self::CrossbowHold
            | Self::CrossbowCharge
            | Self::ThrowTrident => true,
            Self::Empty
            | Self::Item
            | Self::Block
            | Self::TootHorn
            | Self::Spyglass
            | Self::Spear
            | Self::Brush => false,
        }
    }

    /// A custom pose's resolved rotations for one arm (`true` is right,
    /// `false` is left), decoded from their IEEE bits. `None` for a vanilla
    /// pose, which poses the arm by its own animation instead. Components
    /// may be non-finite; use `ArmPose::apply_custom_angles` to pose with
    /// them.
    #[cfg(test)]
    #[must_use]
    fn custom_angles(self, right_arm: bool) -> Option<[f32; 3]> {
        match self {
            Self::Custom { angles, .. } => {
                Some(angles[usize::from(!right_arm)].map(f32::from_bits))
            }
            _ => None,
        }
    }

    /// Pose one arm (`true` is right, `false` is left) with a custom pose
    /// over the base model angles: each finite component replaces the base
    /// angle, each non-finite component preserves it, as Horizon's client
    /// applies a resolved registration. A vanilla pose returns `base`
    /// unchanged.
    #[cfg(test)]
    #[must_use]
    fn apply_custom_angles(self, right_arm: bool, base: [f32; 3]) -> [f32; 3] {
        let Some(angles) = self.custom_angles(right_arm) else {
            return base;
        };
        let mut posed = base;
        for (angle, slot) in angles.into_iter().zip(&mut posed) {
            if angle.is_finite() {
                *slot = angle;
            }
        }
        posed
    }
}

/// Serialized as the unit variant Horizon derives
/// (`#[serde(rename_all = "snake_case")]`, `Custom`
/// `#[serde(skip)]`): self-describing formats write the
/// declaration name ([`ArmPose::name`], the single
/// spelling owner), index-driving formats write the
/// [`ArmPose::VANILLA`] position. `Custom` has neither,
/// so serializing it is an error rather than a spelling
/// a loader would fold to some vanilla pose. (The
/// former `serialize_str` form broke that derive
/// contract: a binary/index format could neither write
/// nor read back what this wrote.) Test/`test-support`
/// only, compile-enforced: no production caller
/// serializes a pose (the arm-poses file is written by
/// nothing; production only deserializes it, in
/// `horizon-items`), so this impl is not part of the
/// production surface.
#[cfg(any(test, feature = "test-support"))]
impl serde::Serialize for ArmPose {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        // One discriminant dispatch for the variant index:
        // the former form scanned `VANILLA` with
        // `iter().position(...)` (up to eleven derived
        // `PartialEq` compares, each also comparing a
        // `Custom` payload's fields on the error path) to
        // recover an index the discriminant already knows.
        // Exhaustive (no wildcard) so a new pose cannot
        // silently serialize under another pose's index;
        // the spelling still comes from the single
        // `name_table` owner via `name()`, and the
        // regression test below pins each index against
        // its `VANILLA` position so the two cannot drift.
        let index = match self {
            Self::Empty => 0,
            Self::Item => 1,
            Self::Block => 2,
            Self::Bow => 3,
            Self::CrossbowHold => 4,
            Self::CrossbowCharge => 5,
            Self::ThrowTrident => 6,
            Self::TootHorn => 7,
            Self::Spyglass => 8,
            Self::Spear => 9,
            Self::Brush => 10,
            Self::Custom { .. } => {
                return Err(serde::ser::Error::custom(
                    "custom arm pose has no declaration name",
                ));
            }
        };
        match self.name() {
            Some(name) => serializer.serialize_unit_variant("ArmPose", index, name),
            None => Err(serde::ser::Error::custom(
                "custom arm pose has no declaration name",
            )),
        }
    }
}

/// The strict inverse of the `Serialize` impl, via
/// [`ArmPose::from_name`] for name-driving formats and
/// the [`ArmPose::VANILLA`] position for index-driving
/// ones — the identifier forms Horizon's derived enum
/// `Deserialize` accepts, byte-array names included
/// (the derive generates a `visit_bytes` identifier
/// arm; without it a format driving identifiers as
/// bytes refused every declared pose the derived impl
/// loads), plus the plain declaration name a
/// string- or bytes-driving deserializer
/// (`StrDeserializer` / `BytesDeserializer` and the
/// generic-value trees built on them, which forward
/// `deserialize_enum` to `visit_str` / `visit_bytes`)
/// presents: the name is this type's serialized form,
/// so refusing it there made a pose unloadable from
/// exactly the value tree its own serialization
/// produces (the bytes form is that same name
/// delivered as bytes, as the identifier arm above
/// already accepts — not a second spelling), and the
/// plain variant index a deserializer forwarding
/// `deserialize_enum` to `deserialize_any` presents as
/// `visit_u32` / `visit_u64` / `visit_u128`, or signed
/// as `visit_i32` / `visit_i64` / `visit_i128` when it
/// holds the index signed, or float-stored as
/// `visit_f32` / `visit_f64` when it holds numbers as
/// floats (the identifier arm accepts the signed,
/// 128-bit and float-stored forms likewise; only an
/// exactly integral float index resolves) —
/// the index half of that
/// same serialized form, which the name/bytes arms alone
/// left unloadable from an index-holding value tree
/// driven that way, and the plain externally-tagged map
/// form (`{"bow_and_arrow": null}`, or index-keyed
/// `{3: null}`) the same forwarding presents as
/// `visit_map` — exactly one entry, key resolved as the
/// variant identifier, payload unit (the option
/// spellings of that unit payload included), and the
/// option-wrapped form of any of those plain forms
/// (`Some` around the name/index/map, as an
/// option-holding value tree forwarding
/// `deserialize_enum` to `deserialize_any` presents it
/// as `visit_some`; `None` is not a pose and stays an
/// error; the option nesting of both that form and
/// the map form's unit payload is depth-bounded, so a
/// deeply wrapped value tree errors instead of
/// overflowing the stack), and the option-wrapped
/// variant identifier itself (`Some` around the name/
/// index a map key or enum access presents, depth-
/// bounded the same way; without it the wrapped key
/// was refused while the wrapped pose and payload
/// loaded). Unknown
/// names (including `"custom"`) and
/// out-of-range (including negative) indices are an
/// error, never folded to
/// a pose here. (The former `deserialize_str` form
/// refused every format that drives
/// `deserialize_enum`, so only plain JSON strings
/// could load a declared pose.)
impl<'de> serde::Deserialize<'de> for ArmPose {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        /// Variant identifier: a declaration name or a
        /// `VANILLA` index, resolved to the pose itself.
        struct Variant(ArmPose);
        impl<'de> serde::Deserialize<'de> for Variant {
            fn deserialize<D: serde::Deserializer<'de>>(
                deserializer: D,
            ) -> Result<Self, D::Error> {
                // `depth` counts the `Some` layers already
                // unwrapped around the identifier, bounded
                // by `ArmPose::MAX_OPTION_DEPTH` (see
                // there), the same guard the plain form
                // and the unit payload below carry: a
                // value tree holding the map key / variant
                // identifier as an option presents
                // `visit_some` around the same name/index
                // the arms below resolve, and the default
                // arm refused it while the option-wrapped
                // pose and payload loaded.
                struct VariantVisitor {
                    depth: u8,
                }
                impl<'de> serde::de::Visitor<'de> for VariantVisitor {
                    type Value = ArmPose;
                    fn expecting(
                        &self,
                        f: &mut std::fmt::Formatter<'_>,
                    ) -> std::fmt::Result {
                        f.write_str("an arm pose declaration name or variant index")
                    }
                    fn visit_str<E: serde::de::Error>(
                        self,
                        name: &str,
                    ) -> Result<ArmPose, E> {
                        ArmPose::from_name(name).ok_or_else(|| {
                            E::custom(format!("unknown arm pose name: {name}"))
                        })
                    }
                    fn visit_bytes<E: serde::de::Error>(
                        self,
                        name: &[u8],
                    ) -> Result<ArmPose, E> {
                        ArmPose::from_name_table(name).ok_or_else(|| {
                            E::custom(format!(
                                "unknown arm pose name: {}",
                                String::from_utf8_lossy(name)
                            ))
                        })
                    }
                    // Index-driving binary formats drive the
                    // identifier at u32 width (the width
                    // `serialize_unit_variant` writes); accept
                    // it explicitly rather than relying on
                    // the visitor's default forwarding.
                    fn visit_u32<E: serde::de::Error>(
                        self,
                        index: u32,
                    ) -> Result<ArmPose, E> {
                        self.visit_u64(u64::from(index))
                    }
                    fn visit_u64<E: serde::de::Error>(
                        self,
                        index: u64,
                    ) -> Result<ArmPose, E> {
                        ArmPose::from_index(index).ok_or_else(|| {
                            E::custom(format!(
                                "unknown arm pose variant index: {index}"
                            ))
                        })
                    }
                    // A format driving the identifier signed
                    // presents the same index at i64 width
                    // (the narrower signed widths forward
                    // here); negative indices are refused.
                    fn visit_i64<E: serde::de::Error>(
                        self,
                        index: i64,
                    ) -> Result<ArmPose, E> {
                        ArmPose::from_signed_index(index).ok_or_else(|| {
                            E::custom(format!(
                                "unknown arm pose variant index: {index}"
                            ))
                        })
                    }
                    // A format driving the identifier at
                    // 128-bit width presents the same index
                    // there; indices past the vanilla range
                    // (including negative signed ones) are
                    // refused, never truncated to a pose.
                    fn visit_u128<E: serde::de::Error>(
                        self,
                        index: u128,
                    ) -> Result<ArmPose, E> {
                        ArmPose::from_u128_index(index).ok_or_else(|| {
                            E::custom(format!(
                                "unknown arm pose variant index: {index}"
                            ))
                        })
                    }
                    fn visit_i128<E: serde::de::Error>(
                        self,
                        index: i128,
                    ) -> Result<ArmPose, E> {
                        ArmPose::from_i128_index(index).ok_or_else(|| {
                            E::custom(format!(
                                "unknown arm pose variant index: {index}"
                            ))
                        })
                    }
                    // A format storing numbers as floats
                    // presents the identifier index at
                    // f64 width (f32 forwards here); only
                    // an exactly integral index resolves,
                    // fractional/out-of-range refused.
                    fn visit_f64<E: serde::de::Error>(
                        self,
                        index: f64,
                    ) -> Result<ArmPose, E> {
                        ArmPose::from_f64_index(index).ok_or_else(|| {
                            E::custom(format!(
                                "unknown arm pose variant index: {index}"
                            ))
                        })
                    }
                    // The option-wrapped identifier: `Some`
                    // around the same name/index the arms
                    // above resolve (recursing through
                    // `deserialize_identifier`, so every
                    // refusal inside `Some` — unknown/
                    // custom name, out-of-range index —
                    // stays refused; `None` keeps the
                    // default invalid-type error, as it
                    // names no pose). Depth-bounded like
                    // the plain form's `visit_some`, so a
                    // deeply wrapped identifier errors
                    // instead of overflowing the stack.
                    fn visit_some<D: serde::Deserializer<'de>>(
                        self,
                        deserializer: D,
                    ) -> Result<ArmPose, D::Error> {
                        if self.depth >= ArmPose::MAX_OPTION_DEPTH {
                            return Err(
                                <D::Error as serde::de::Error>::custom(
                                    "arm pose identifier nested too deeply",
                                ),
                            );
                        }
                        deserializer.deserialize_identifier(VariantVisitor {
                            depth: self.depth + 1,
                        })
                    }
                }
                deserializer
                    .deserialize_identifier(VariantVisitor { depth: 0 })
                    .map(Variant)
            }
        }
        /// Payload of the plain externally-tagged map form
        /// (`{"bow_and_arrow": null}`): a unit variant
        /// carries no data, so only unit/null, the
        /// empty map/seq spellings some formats give it,
        /// and the option spellings of that same unit
        /// payload (`None`, or `Some` wrapping a unit
        /// spelling — a value tree holding the payload as
        /// `Option<()>` presents exactly those, and the
        /// visitor's default arms refused them) are
        /// accepted; any real payload, option-wrapped or
        /// not, is an error, never dropped to fold the
        /// entry to a pose.
        struct UnitPayload;
        impl<'de> serde::Deserialize<'de> for UnitPayload {
            fn deserialize<D: serde::Deserializer<'de>>(
                deserializer: D,
            ) -> Result<Self, D::Error> {
                // `depth` counts the `Some` layers already
                // unwrapped, bounded by
                // `ArmPose::MAX_OPTION_DEPTH` (see there):
                // recursing through a fresh `UnitPayload`
                // deserialize reset the count every layer,
                // so a deeply option-wrapped payload
                // overflowed the stack instead of erroring.
                struct UnitVisitor {
                    depth: u8,
                }
                impl<'de> serde::de::Visitor<'de> for UnitVisitor {
                    type Value = UnitPayload;
                    fn expecting(
                        &self,
                        f: &mut std::fmt::Formatter<'_>,
                    ) -> std::fmt::Result {
                        f.write_str("a unit arm pose payload")
                    }
                    fn visit_unit<E: serde::de::Error>(
                        self,
                    ) -> Result<UnitPayload, E> {
                        Ok(UnitPayload)
                    }
                    // The option spellings of the unit
                    // payload: `None` is the null payload
                    // held as an option, and `Some` wraps
                    // the same unit spellings this visitor
                    // accepts unwrapped (recursing, so a
                    // real payload inside `Some` is still
                    // refused, never dropped).
                    fn visit_none<E: serde::de::Error>(
                        self,
                    ) -> Result<UnitPayload, E> {
                        Ok(UnitPayload)
                    }
                    fn visit_some<D: serde::Deserializer<'de>>(
                        self,
                        deserializer: D,
                    ) -> Result<UnitPayload, D::Error> {
                        if self.depth >= ArmPose::MAX_OPTION_DEPTH {
                            return Err(
                                <D::Error as serde::de::Error>::custom(
                                    "arm pose payload nested too deeply",
                                ),
                            );
                        }
                        deserializer.deserialize_any(UnitVisitor {
                            depth: self.depth + 1,
                        })
                    }
                    fn visit_map<A: serde::de::MapAccess<'de>>(
                        self,
                        mut map: A,
                    ) -> Result<UnitPayload, A::Error> {
                        match map.next_key::<serde::de::IgnoredAny>()? {
                            None => Ok(UnitPayload),
                            Some(_) => Err(serde::de::Error::custom(
                                "arm pose payload must be unit",
                            )),
                        }
                    }
                    fn visit_seq<A: serde::de::SeqAccess<'de>>(
                        self,
                        mut seq: A,
                    ) -> Result<UnitPayload, A::Error> {
                        match seq.next_element::<serde::de::IgnoredAny>()? {
                            None => Ok(UnitPayload),
                            Some(_) => Err(serde::de::Error::custom(
                                "arm pose payload must be unit",
                            )),
                        }
                    }
                }
                deserializer.deserialize_any(UnitVisitor { depth: 0 })
            }
        }
        // `depth` counts the `Some` layers already
        // unwrapped around the plain form, bounded by
        // `ArmPose::MAX_OPTION_DEPTH` (see there), the
        // same guard the unit payload above carries.
        struct Visitor {
            depth: u8,
        }
        impl<'de> serde::de::Visitor<'de> for Visitor {
            type Value = ArmPose;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("an arm pose declaration name or variant index")
            }
            fn visit_str<E: serde::de::Error>(
                self,
                name: &str,
            ) -> Result<ArmPose, E> {
                ArmPose::from_name(name).ok_or_else(|| {
                    E::custom(format!("unknown arm pose name: {name}"))
                })
            }
            // The plain name delivered as bytes (a
            // bytes-driving deserializer forwards
            // `deserialize_enum` here, and the visitor's
            // borrowed/owned byte forms forward to this
            // arm): the same declaration name `visit_str`
            // accepts, never a lossy fold of invalid UTF-8.
            fn visit_bytes<E: serde::de::Error>(
                self,
                name: &[u8],
            ) -> Result<ArmPose, E> {
                ArmPose::from_name_table(name).ok_or_else(|| {
                    E::custom(format!(
                        "unknown arm pose name: {}",
                        String::from_utf8_lossy(name)
                    ))
                })
            }
            // The plain variant index a deserializer
            // forwarding `deserialize_enum` to
            // `deserialize_any` presents as `visit_u32` /
            // `visit_u64`: the index half of this type's
            // serialized form, resolved exactly as the
            // identifier arm resolves it, out-of-range
            // indices refused.
            fn visit_u32<E: serde::de::Error>(
                self,
                index: u32,
            ) -> Result<ArmPose, E> {
                self.visit_u64(u64::from(index))
            }
            fn visit_u64<E: serde::de::Error>(
                self,
                index: u64,
            ) -> Result<ArmPose, E> {
                ArmPose::from_index(index).ok_or_else(|| {
                    E::custom(format!(
                        "unknown arm pose variant index: {index}"
                    ))
                })
            }
            // The same plain index held signed (a
            // deserializer forwarding `deserialize_enum` to
            // `deserialize_any` presents `visit_i32` /
            // `visit_i64`, the narrower signed widths
            // forwarding to the latter): resolved exactly
            // as the unsigned arm, negative indices refused.
            fn visit_i64<E: serde::de::Error>(
                self,
                index: i64,
            ) -> Result<ArmPose, E> {
                ArmPose::from_signed_index(index).ok_or_else(|| {
                    E::custom(format!(
                        "unknown arm pose variant index: {index}"
                    ))
                })
            }
            // The same plain index held at 128-bit width
            // (serde's `U128Deserializer` / `I128Deserializer`
            // forward `deserialize_enum` to
            // `deserialize_any`, presenting `visit_u128` /
            // `visit_i128`; a generic value tree storing
            // integers as `u128`/`i128` does likewise):
            // resolved exactly as the narrower arms, with
            // out-of-range and negative indices refused,
            // never truncated to a pose.
            fn visit_u128<E: serde::de::Error>(
                self,
                index: u128,
            ) -> Result<ArmPose, E> {
                ArmPose::from_u128_index(index).ok_or_else(|| {
                    E::custom(format!(
                        "unknown arm pose variant index: {index}"
                    ))
                })
            }
            fn visit_i128<E: serde::de::Error>(
                self,
                index: i128,
            ) -> Result<ArmPose, E> {
                ArmPose::from_i128_index(index).ok_or_else(|| {
                    E::custom(format!(
                        "unknown arm pose variant index: {index}"
                    ))
                })
            }
            // The same plain index stored as a float (a
            // value tree holding numbers as `f64`
            // presents `visit_f64`, `visit_f32`
            // forwarding here): resolved exactly as the
            // integer arms, with fractional, negative,
            // out-of-range and non-finite values
            // refused, never truncated to a pose.
            fn visit_f64<E: serde::de::Error>(
                self,
                index: f64,
            ) -> Result<ArmPose, E> {
                ArmPose::from_f64_index(index).ok_or_else(|| {
                    E::custom(format!(
                        "unknown arm pose variant index: {index}"
                    ))
                })
            }
            fn visit_enum<A: serde::de::EnumAccess<'de>>(
                self,
                data: A,
            ) -> Result<ArmPose, A::Error> {
                let (Variant(pose), variant) = data.variant::<Variant>()?;
                serde::de::VariantAccess::unit_variant(variant)?;
                Ok(pose)
            }
            // The plain externally-tagged map form a
            // deserializer forwarding `deserialize_enum`
            // to `deserialize_any` presents as `visit_map`
            // (`{"bow_and_arrow": null}`, or the
            // index-keyed `{3: null}`): the map spelling
            // of the same serialized form the name/index
            // arms load, which those arms alone left
            // unloadable from a map-holding value tree
            // driven that way. Exactly one entry, its key
            // resolved as the variant identifier and its
            // payload unit; empty/multi-entry maps and
            // real payloads are refused, never folded to
            // a pose.
            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<ArmPose, A::Error> {
                let Some(Variant(pose)) = map.next_key::<Variant>()? else {
                    return Err(serde::de::Error::custom(
                        "empty arm pose map",
                    ));
                };
                map.next_value::<UnitPayload>()?;
                if map.next_key::<serde::de::IgnoredAny>()?.is_some() {
                    return Err(serde::de::Error::custom(
                        "arm pose map must have one entry",
                    ));
                }
                Ok(pose)
            }
            // The option-wrapped plain form: a value
            // tree holding the pose as an option
            // forwards `deserialize_enum` to
            // `deserialize_any` and presents `visit_some`
            // around the same name/index/map the arms
            // above load (the payload visitor already
            // accepts the option spellings of its unit,
            // so refusing `Some` here made the wrapped
            // pose unloadable while its wrapped payload
            // loaded). Recursing keeps every refusal
            // inside `Some` (unknown/custom name,
            // out-of-range index, real payload); `None`
            // keeps the default invalid-type error, as
            // it names no pose. The recursion is depth-
            // bounded (`ArmPose::MAX_OPTION_DEPTH`):
            // restarting the whole `Deserialize` impl
            // per layer made a deeply option-wrapped
            // value tree overflow the stack (an abort)
            // instead of returning an error.
            fn visit_some<D: serde::Deserializer<'de>>(
                self,
                deserializer: D,
            ) -> Result<ArmPose, D::Error> {
                if self.depth >= ArmPose::MAX_OPTION_DEPTH {
                    return Err(<D::Error as serde::de::Error>::custom(
                        "arm pose nested too deeply",
                    ));
                }
                deserializer.deserialize_enum(
                    "ArmPose",
                    &ArmPose::VARIANTS,
                    Visitor {
                        depth: self.depth + 1,
                    },
                )
            }
        }
        deserializer.deserialize_enum(
            "ArmPose",
            &Self::VARIANTS,
            Visitor { depth: 0 },
        )
    }
}

/// Physical arm call order in `HumanoidModel.setupAnim`, omitting the arm whose
/// pose gives way. `true` is right, `false` is left.
/// Client-render helper with no Bedrock server output; test-only.
#[cfg(any(test, feature = "test-support"))]
#[must_use]
#[inline]
pub const fn application_order(right: ArmPose, left: ArmPose) -> [Option<bool>; 2] {
    // `if`/`else`, not `bool::then_some`: the latter is
    // not yet stable as a const fn, so it kept this
    // order out of const contexts.
    if left.two_handed() {
        [
            Some(true),
            if right.affects_offhand() {
                None
            } else {
                Some(false)
            },
        ]
    } else {
        [
            Some(false),
            if left.affects_offhand() {
                None
            } else {
                Some(true)
            },
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::ArmPose;
    #[test]
    fn custom_flags_select_only_the_arms_vanilla_applies_and_keep_their_order() {
        let custom = |both, offhand| ArmPose::Custom {
            slot: 0,
            both,
            offhand,
            angles: [[0; 3]; 2],
        };
        assert_eq!(
            super::application_order(custom(false, false), custom(false, true)),
            [Some(false), None]
        );
        assert_eq!(
            super::application_order(custom(false, true), custom(true, false)),
            [Some(true), None]
        );
        assert_eq!(
            super::application_order(custom(false, false), custom(true, false)),
            [Some(true), Some(false)]
        );
        assert_eq!(
            super::application_order(custom(false, false), custom(false, false)),
            [Some(false), Some(true)]
        );
    }

    #[test]
    fn pose_flags_and_order_resolve_at_compile_time() {
        // `bedrock_flags`/`two_handed`/`affects_offhand`/
        // `application_order` are const, so a pose table
        // built at compile time resolves its wire flags
        // and arm order there (this test does not compile
        // against the former plain-`fn` forms, whose
        // `affects_offhand` also re-tested the discriminant
        // through derived `PartialEq`). The truth tables
        // are the runtime ones pinned below, unchanged.
        const BLOCK_FLAGS: (bool, bool) = ArmPose::Block.bedrock_flags(false);
        const EAT_FLAGS: (bool, bool) = ArmPose::Item.bedrock_flags(true);
        const BUNDLE_FLAGS: (bool, bool) = ArmPose::Item.bedrock_flags(false);
        const BOW_TWO_HANDED: bool = ArmPose::Bow.two_handed();
        const TRIDENT_TWO_HANDED: bool = ArmPose::ThrowTrident.two_handed();
        const TRIDENT_OFFHAND: bool = ArmPose::ThrowTrident.affects_offhand();
        const BRUSH_OFFHAND: bool = ArmPose::Brush.affects_offhand();
        const CUSTOM_OFFHAND: bool = ArmPose::Custom {
            slot: 0,
            both: true,
            offhand: false,
            angles: [[0; 3]; 2],
        }
        .affects_offhand();
        const ORDER: [Option<bool>; 2] =
            super::application_order(ArmPose::Empty, ArmPose::Bow);
        assert_eq!(BLOCK_FLAGS, (true, true));
        assert_eq!(EAT_FLAGS, (true, false));
        assert_eq!(BUNDLE_FLAGS, (false, false));
        assert!(BOW_TWO_HANDED);
        assert!(!TRIDENT_TWO_HANDED);
        assert!(TRIDENT_OFFHAND);
        assert!(!BRUSH_OFFHAND);
        assert!(!CUSTOM_OFFHAND);
        assert_eq!(ORDER, [Some(true), Some(false)]);
        // Exhaustively at runtime too: affects_offhand is
        // exactly two_handed-or-ThrowTrident for vanilla
        // poses, and the registration's own flag for
        // Custom, whatever its `both` flag says.
        for pose in ArmPose::VANILLA {
            assert_eq!(
                pose.affects_offhand(),
                pose.two_handed() || pose == ArmPose::ThrowTrident,
                "{pose:?}"
            );
        }
        for both in [false, true] {
            for offhand in [false, true] {
                let pose = ArmPose::Custom {
                    slot: 0,
                    both,
                    offhand,
                    angles: [[0; 3]; 2],
                };
                assert_eq!(pose.affects_offhand(), offhand);
                assert_eq!(pose.two_handed(), both);
            }
        }
    }

    #[test]
    fn declaration_names_are_the_serialized_spelling() {
        // The production load shape (`horizon-items` reading
        // `horizon-mod-item-arm-poses.json`): item id to pose name.
        let loaded: std::collections::HashMap<String, ArmPose> =
            serde_json::from_str(r#"{"mod:bow":"bow_and_arrow","mod:brush":"brush"}"#).unwrap();
        assert_eq!(loaded["mod:bow"], ArmPose::Bow);
        assert_eq!(loaded["mod:brush"], ArmPose::Brush);
        for pose in ArmPose::VANILLA {
            let name = pose.name().unwrap();
            assert_eq!(ArmPose::from_name(name), Some(pose));
            assert_eq!(serde_json::to_string(&pose).unwrap(), format!("\"{name}\""));
            assert_eq!(
                serde_json::from_str::<ArmPose>(&format!("\"{name}\"")).unwrap(),
                pose
            );
        }
        // The derived-enum contract: a `Value` round-trip
        // (enum-driving deserializer) reads the same name
        // form, and a bare JSON number is not a pose.
        assert_eq!(
            serde_json::to_value(ArmPose::Bow).unwrap(),
            serde_json::Value::String("bow_and_arrow".into())
        );
        assert_eq!(
            serde_json::from_value::<ArmPose>(serde_json::json!("crossbow_hold"))
                .unwrap(),
            ArmPose::CrossbowHold
        );
        assert!(serde_json::from_str::<ArmPose>("3").is_err());
        // Unknown and custom names are refused, never folded.
        assert!(serde_json::from_str::<ArmPose>("\"custom\"").is_err());
        assert!(serde_json::from_str::<ArmPose>("\"bogus\"").is_err());
        assert_eq!(ArmPose::from_name("custom"), None);
        let custom = ArmPose::Custom {
            slot: 0,
            both: false,
            offhand: false,
            angles: [[0; 3]; 2],
        };
        assert_eq!(custom.name(), None);
        assert!(serde_json::to_string(&custom).is_err());
    }

    #[test]
    fn serialized_variant_index_matches_vanilla_position() {
        // The index half of the serialized form, which the
        // JSON tests above cannot see (a self-describing
        // format writes only the name): `Serialize`
        // resolves the index by discriminant dispatch, so
        // pin every pose's recorded `(enum name, index,
        // variant name)` against its `VANILLA` position
        // and declaration name — a reordered `VANILLA` or
        // a wrong dispatch arm fails here instead of
        // silently writing another pose's index to an
        // index-driving format. `Custom` must error
        // without the serializer seeing a variant at all.
        use serde::Serialize as _;
        struct Recording;
        type Recorded = (&'static str, u32, &'static str);
        // Every other serializer entry point is a
        // contract break for a unit variant: refuse it
        // rather than recording a form `Serialize`
        // must never produce.
        macro_rules! unexpected {
            ($($method:ident($($arg:ident: $ty:ty),*) -> $ret:ty;)*) => {$(
                fn $method(self, $($arg: $ty),*) -> Result<$ret, Self::Error> {
                    $(let _ = $arg;)*
                    Err(serde::ser::Error::custom(
                        "arm pose must serialize as a unit variant",
                    ))
                }
            )*};
        }
        impl serde::Serializer for Recording {
            type Ok = Recorded;
            type Error = serde::de::value::Error;
            type SerializeSeq = serde::ser::Impossible<Recorded, Self::Error>;
            type SerializeTuple = serde::ser::Impossible<Recorded, Self::Error>;
            type SerializeTupleStruct = serde::ser::Impossible<Recorded, Self::Error>;
            type SerializeTupleVariant = serde::ser::Impossible<Recorded, Self::Error>;
            type SerializeMap = serde::ser::Impossible<Recorded, Self::Error>;
            type SerializeStruct = serde::ser::Impossible<Recorded, Self::Error>;
            type SerializeStructVariant = serde::ser::Impossible<Recorded, Self::Error>;
            fn serialize_unit_variant(
                self,
                name: &'static str,
                variant_index: u32,
                variant: &'static str,
            ) -> Result<Recorded, Self::Error> {
                Ok((name, variant_index, variant))
            }
            unexpected! {
                serialize_bool(v: bool) -> Recorded;
                serialize_i8(v: i8) -> Recorded;
                serialize_i16(v: i16) -> Recorded;
                serialize_i32(v: i32) -> Recorded;
                serialize_i64(v: i64) -> Recorded;
                serialize_i128(v: i128) -> Recorded;
                serialize_u8(v: u8) -> Recorded;
                serialize_u16(v: u16) -> Recorded;
                serialize_u32(v: u32) -> Recorded;
                serialize_u64(v: u64) -> Recorded;
                serialize_u128(v: u128) -> Recorded;
                serialize_f32(v: f32) -> Recorded;
                serialize_f64(v: f64) -> Recorded;
                serialize_char(v: char) -> Recorded;
                serialize_str(v: &str) -> Recorded;
                serialize_bytes(v: &[u8]) -> Recorded;
                serialize_none() -> Recorded;
                serialize_unit() -> Recorded;
                serialize_unit_struct(name: &'static str) -> Recorded;
                serialize_seq(len: Option<usize>) -> Self::SerializeSeq;
                serialize_tuple(len: usize) -> Self::SerializeTuple;
                serialize_tuple_struct(
                    name: &'static str, len: usize
                ) -> Self::SerializeTupleStruct;
                serialize_tuple_variant(
                    name: &'static str, index: u32, variant: &'static str, len: usize
                ) -> Self::SerializeTupleVariant;
                serialize_map(len: Option<usize>) -> Self::SerializeMap;
                serialize_struct(
                    name: &'static str, len: usize
                ) -> Self::SerializeStruct;
                serialize_struct_variant(
                    name: &'static str, index: u32, variant: &'static str, len: usize
                ) -> Self::SerializeStructVariant;
            }
            fn serialize_some<T: ?Sized + serde::Serialize>(
                self,
                _value: &T,
            ) -> Result<Recorded, Self::Error> {
                Err(serde::ser::Error::custom(
                    "arm pose must serialize as a unit variant",
                ))
            }
            fn serialize_newtype_struct<T: ?Sized + serde::Serialize>(
                self,
                _name: &'static str,
                _value: &T,
            ) -> Result<Recorded, Self::Error> {
                Err(serde::ser::Error::custom(
                    "arm pose must serialize as a unit variant",
                ))
            }
            fn serialize_newtype_variant<T: ?Sized + serde::Serialize>(
                self,
                _name: &'static str,
                _variant_index: u32,
                _variant: &'static str,
                _value: &T,
            ) -> Result<Recorded, Self::Error> {
                Err(serde::ser::Error::custom(
                    "arm pose must serialize as a unit variant",
                ))
            }
        }
        for (index, pose) in ArmPose::VANILLA.into_iter().enumerate() {
            assert_eq!(
                pose.serialize(Recording).unwrap(),
                ("ArmPose", index as u32, pose.name().unwrap()),
                "{pose:?}"
            );
        }
        let custom = ArmPose::Custom {
            slot: 0,
            both: false,
            offhand: false,
            angles: [[0; 3]; 2],
        };
        assert!(custom.serialize(Recording).is_err());
    }

    #[test]
    fn declaration_names_resolve_at_compile_time() {
        // `name` and `VANILLA` are const, so the inverse
        // lookup is too: a pose table built from declaration
        // names resolves in a const context (this test does
        // not compile against the former plain-`fn`
        // `from_name`), while unknown, custom and near-miss
        // names are still refused there, never folded.
        const BOW: Option<ArmPose> = ArmPose::from_name("bow_and_arrow");
        const BRUSH: Option<ArmPose> = ArmPose::from_name("brush");
        const CUSTOM: Option<ArmPose> = ArmPose::from_name("custom");
        const PREFIX: Option<ArmPose> = ArmPose::from_name("bow");
        const EMPTY_NAME: Option<ArmPose> = ArmPose::from_name("");
        assert_eq!(BOW, Some(ArmPose::Bow));
        assert_eq!(BRUSH, Some(ArmPose::Brush));
        assert_eq!(CUSTOM, None);
        assert_eq!(PREFIX, None);
        assert_eq!(EMPTY_NAME, None);
        // Every vanilla name round-trips through the const
        // scan, and a same-length near miss is refused at
        // the first, middle and last byte alike: the byte
        // compare must not stop at the length check.
        for pose in ArmPose::VANILLA {
            assert_eq!(
                ArmPose::from_name(pose.name().unwrap()),
                Some(pose),
                "{pose:?}"
            );
        }
        for name in ["xrush", "brxsh", "brusx", "bow_and_arrox", "emptx"] {
            assert_eq!(ArmPose::from_name(name), None, "{name:?}");
        }
    }

    #[test]
    fn declaration_name_dispatch_refuses_same_prefix_near_misses() {
        // Regression for the (length, first-two-bytes)
        // candidate dispatch in `from_name_table`: it may
        // only select the one candidate the spelling
        // table then verifies byte-for-byte. Every
        // vanilla name still resolves to its own pose
        // (a stale dispatch key after a spelling change
        // fails here), and a near miss sharing a pose's
        // length and first two bytes — so it selects
        // that pose as candidate — is still refused,
        // including the length-5 `bl`/`br` pair selecting
        // each other's candidate (`brock`/`blush`).
        const BROCK: Option<ArmPose> = ArmPose::from_name("brock");
        const BLUSH: Option<ArmPose> = ArmPose::from_name("blush");
        assert_eq!(BROCK, None);
        assert_eq!(BLUSH, None);
        for pose in ArmPose::VANILLA {
            assert_eq!(
                ArmPose::from_name(pose.name().unwrap()),
                Some(pose),
                "{pose:?}"
            );
        }
        for name in [
            "emxty",
            "itxm",
            "blxck",
            "brock",
            "bow_and_arrox",
            "crxssbow_hold",
            "crxssbow_charge",
            "thxow_trident",
            "toxt_horn",
            "spxglass",
            "spxar",
            "brxsh",
            "blush",
        ] {
            assert_eq!(ArmPose::from_name(name), None, "{name:?}");
        }
    }

    #[test]
    fn variant_index_dispatch_matches_vanilla_and_resolves_at_compile_time() {
        // Regression for the index dispatch in
        // `from_index` (and its signed/128-bit range-check
        // wrappers): it replaced the `try_from` +
        // bounds-checked `VANILLA` table copy, so pin
        // every index against its `VANILLA` position at
        // every width — a reordered `VANILLA` or a wrong
        // dispatch arm fails here instead of silently
        // loading another pose — and resolve in a const
        // context, which the former plain-`fn` forms
        // could not do at all. `Custom`'s declaration
        // position (11), negative indices and indices
        // past `u64` stay refused, never folded or
        // truncated to a pose.
        const BOW: Option<ArmPose> = ArmPose::from_index(3);
        const BRUSH_SIGNED: Option<ArmPose> =
            ArmPose::from_signed_index(10);
        const CUSTOM_POS: Option<ArmPose> = ArmPose::from_index(11);
        const NEGATIVE: Option<ArmPose> =
            ArmPose::from_signed_index(-1);
        const WIDE: Option<ArmPose> =
            ArmPose::from_u128_index(u64::MAX as u128 + 1);
        const WIDE_NEGATIVE: Option<ArmPose> =
            ArmPose::from_i128_index(-1);
        assert_eq!(BOW, Some(ArmPose::Bow));
        assert_eq!(BRUSH_SIGNED, Some(ArmPose::Brush));
        assert_eq!(CUSTOM_POS, None);
        assert_eq!(NEGATIVE, None);
        assert_eq!(WIDE, None);
        assert_eq!(WIDE_NEGATIVE, None);
        for (index, pose) in ArmPose::VANILLA.into_iter().enumerate() {
            assert_eq!(ArmPose::from_index(index as u64), Some(pose));
            assert_eq!(
                ArmPose::from_signed_index(index as i64),
                Some(pose)
            );
            assert_eq!(
                ArmPose::from_u128_index(index as u128),
                Some(pose)
            );
            assert_eq!(
                ArmPose::from_i128_index(index as i128),
                Some(pose)
            );
        }
        assert_eq!(ArmPose::from_index(u64::MAX), None);
        assert_eq!(ArmPose::from_signed_index(i64::MAX), None);
        assert_eq!(ArmPose::from_signed_index(i64::MIN), None);
        assert_eq!(ArmPose::from_u128_index(u128::MAX), None);
        assert_eq!(ArmPose::from_i128_index(i128::MAX), None);
        assert_eq!(ArmPose::from_i128_index(i128::MIN), None);
    }

    #[test]
    fn plain_string_deserializer_loads_the_declaration_name() {
        // A string-driving deserializer forwards
        // `deserialize_enum` to `visit_str`; the name is
        // the serialized form, so every vanilla pose must
        // load from it (unknown/custom names still refused).
        use serde::Deserialize as _;
        use serde::de::value::StrDeserializer;
        for pose in ArmPose::VANILLA {
            let name = pose.name().unwrap();
            assert_eq!(
                ArmPose::deserialize(StrDeserializer::<
                    serde::de::value::Error,
                >::new(name))
                .unwrap(),
                pose
            );
        }
        for name in ["custom", "bogus", ""] {
            assert!(
                ArmPose::deserialize(StrDeserializer::<
                    serde::de::value::Error,
                >::new(name))
                .is_err(),
                "{name:?} must not load"
            );
        }
    }

    #[test]
    fn plain_bytes_deserializer_loads_the_declaration_name() {
        // A bytes-driving deserializer forwards
        // `deserialize_enum` to `visit_bytes` (borrowed
        // bytes to `visit_borrowed_bytes`, which forwards
        // there); the plain name delivered as bytes is
        // the same serialized form the string form loads,
        // so every vanilla pose must load from it, while
        // unknown/custom names and invalid UTF-8 are
        // refused, never lossily folded to a pose —
        // including invalid UTF-8 sharing a pose's
        // length and first two bytes, which selects
        // that pose as the byte-dispatch candidate and
        // must still fail byte-for-byte verification
        // now that no UTF-8 validation scan runs first.
        use serde::Deserialize as _;
        use serde::de::value::{
            BorrowedBytesDeserializer, BytesDeserializer, Error,
        };
        for pose in ArmPose::VANILLA {
            let name = pose.name().unwrap().as_bytes();
            assert_eq!(
                ArmPose::deserialize(BytesDeserializer::<Error>::new(name))
                    .unwrap(),
                pose
            );
            assert_eq!(
                ArmPose::deserialize(
                    BorrowedBytesDeserializer::<Error>::new(name)
                )
                .unwrap(),
                pose
            );
        }
        for name in [
            &b"custom"[..],
            b"bogus",
            b"",
            &[0xff],
            b"br\xffsh",
            b"bow_and_arro\xff",
        ] {
            assert!(
                ArmPose::deserialize(BytesDeserializer::<Error>::new(name))
                    .is_err(),
                "{name:?} must not load"
            );
            assert!(
                ArmPose::deserialize(
                    BorrowedBytesDeserializer::<Error>::new(name)
                )
                .is_err(),
                "{name:?} must not load"
            );
        }
    }

    #[test]
    fn plain_index_deserializer_loads_the_variant_index() {
        // A deserializer forwarding `deserialize_enum` to
        // `deserialize_any` presents the plain variant
        // index as `visit_u32` / `visit_u64` on the main
        // visitor (serde's own `U32Deserializer` /
        // `U64Deserializer` instead drive `visit_enum` plus
        // the identifier arm, so they cannot pin this):
        // the index half of the serialized form, so every
        // vanilla pose must load from it at both widths,
        // while `Custom`'s declaration position (11) and
        // beyond are refused, never folded to a pose.
        use serde::Deserialize as _;
        use serde::de::{self, value::Error};
        struct PlainIndex(u64, bool);
        impl<'de> de::Deserializer<'de> for PlainIndex {
            type Error = Error;
            fn deserialize_any<V: de::Visitor<'de>>(
                self,
                visitor: V,
            ) -> Result<V::Value, Self::Error> {
                if self.1 {
                    visitor.visit_u32(self.0 as u32)
                } else {
                    visitor.visit_u64(self.0)
                }
            }
            fn deserialize_enum<V: de::Visitor<'de>>(
                self,
                _: &'static str,
                _: &'static [&'static str],
                visitor: V,
            ) -> Result<V::Value, Self::Error> {
                self.deserialize_any(visitor)
            }
            serde::forward_to_deserialize_any! {
                bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64
                char str string bytes byte_buf option unit unit_struct
                newtype_struct seq tuple tuple_struct map struct
                identifier ignored_any
            }
        }
        for (index, pose) in ArmPose::VANILLA.into_iter().enumerate() {
            for u32_width in [true, false] {
                assert_eq!(
                    ArmPose::deserialize(PlainIndex(
                        index as u64,
                        u32_width
                    ))
                    .unwrap(),
                    pose,
                    "index {index} u32_width={u32_width}"
                );
            }
        }
        for index in [11u64, 12, u64::from(u32::MAX)] {
            assert!(
                ArmPose::deserialize(PlainIndex(index, true)).is_err(),
                "index {index} must not load"
            );
        }
        for index in [11u64, 12, u64::MAX] {
            assert!(
                ArmPose::deserialize(PlainIndex(index, false)).is_err(),
                "index {index} must not load"
            );
        }
    }

    #[test]
    fn byte_array_variant_identifiers_load_like_the_derived_enum() {
        // A format driving the variant identifier as bytes
        // (the identifier form serde's derive generates a
        // `visit_bytes` arm for) loads the same pose the
        // name form does; unknown bytes are refused.
        use serde::Deserialize as _;
        use serde::de::{
            self, DeserializeSeed, EnumAccess, VariantAccess,
        };
        struct BytesEnum(&'static [u8]);
        struct BytesId(&'static [u8]);
        struct BytesVariant;
        impl<'de> de::Deserializer<'de> for BytesEnum {
            type Error = de::value::Error;
            fn deserialize_any<V: de::Visitor<'de>>(
                self,
                _: V,
            ) -> Result<V::Value, Self::Error> {
                Err(de::Error::custom("enum only"))
            }
            fn deserialize_enum<V: de::Visitor<'de>>(
                self,
                _: &'static str,
                _: &'static [&'static str],
                visitor: V,
            ) -> Result<V::Value, Self::Error> {
                visitor.visit_enum(self)
            }
            serde::forward_to_deserialize_any! {
                bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64
                char str string bytes byte_buf option unit unit_struct
                newtype_struct seq tuple tuple_struct map struct
                identifier ignored_any
            }
        }
        impl<'de> EnumAccess<'de> for BytesEnum {
            type Error = de::value::Error;
            type Variant = BytesVariant;
            fn variant_seed<V: DeserializeSeed<'de>>(
                self,
                seed: V,
            ) -> Result<(V::Value, BytesVariant), Self::Error> {
                Ok((seed.deserialize(BytesId(self.0))?, BytesVariant))
            }
        }
        impl<'de> de::Deserializer<'de> for BytesId {
            type Error = de::value::Error;
            fn deserialize_any<V: de::Visitor<'de>>(
                self,
                visitor: V,
            ) -> Result<V::Value, Self::Error> {
                visitor.visit_bytes(self.0)
            }
            serde::forward_to_deserialize_any! {
                bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64
                char str string bytes byte_buf option unit unit_struct
                newtype_struct seq tuple tuple_struct map struct enum
                identifier ignored_any
            }
        }
        impl<'de> VariantAccess<'de> for BytesVariant {
            type Error = de::value::Error;
            fn unit_variant(self) -> Result<(), Self::Error> {
                Ok(())
            }
            fn newtype_variant_seed<T: DeserializeSeed<'de>>(
                self,
                _: T,
            ) -> Result<T::Value, Self::Error> {
                Err(de::Error::custom("unit only"))
            }
            fn tuple_variant<V: de::Visitor<'de>>(
                self,
                _: usize,
                _: V,
            ) -> Result<V::Value, Self::Error> {
                Err(de::Error::custom("unit only"))
            }
            fn struct_variant<V: de::Visitor<'de>>(
                self,
                _: &'static [&'static str],
                _: V,
            ) -> Result<V::Value, Self::Error> {
                Err(de::Error::custom("unit only"))
            }
        }
        let load = |name: &'static [u8]| {
            ArmPose::deserialize(BytesEnum(name))
        };
        assert_eq!(load(b"bow_and_arrow").unwrap(), ArmPose::Bow);
        assert_eq!(load(b"brush").unwrap(), ArmPose::Brush);
        assert!(load(b"custom").is_err());
        assert!(load(b"bogus").is_err());
        assert!(load(&[0xff]).is_err());
        assert!(load(b"br\xffsh").is_err());
    }

    #[test]
    fn index_variant_identifiers_load_like_the_derived_enum() {
        // A binary/index format drives the variant
        // identifier as an index at u32 width (what
        // `serialize_unit_variant` writes) or u64; both
        // load the `VANILLA` pose at that position, and
        // the `Custom` position (11) and beyond are
        // refused, never folded to a vanilla pose.
        use serde::Deserialize as _;
        use serde::de::{
            self, DeserializeSeed, EnumAccess, VariantAccess,
        };
        struct IndexEnum(u64, bool);
        struct IndexId(u64, bool);
        struct IndexVariant;
        impl<'de> de::Deserializer<'de> for IndexEnum {
            type Error = de::value::Error;
            fn deserialize_any<V: de::Visitor<'de>>(
                self,
                _: V,
            ) -> Result<V::Value, Self::Error> {
                Err(de::Error::custom("enum only"))
            }
            fn deserialize_enum<V: de::Visitor<'de>>(
                self,
                _: &'static str,
                _: &'static [&'static str],
                visitor: V,
            ) -> Result<V::Value, Self::Error> {
                visitor.visit_enum(self)
            }
            serde::forward_to_deserialize_any! {
                bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64
                char str string bytes byte_buf option unit unit_struct
                newtype_struct seq tuple tuple_struct map struct
                identifier ignored_any
            }
        }
        impl<'de> EnumAccess<'de> for IndexEnum {
            type Error = de::value::Error;
            type Variant = IndexVariant;
            fn variant_seed<V: DeserializeSeed<'de>>(
                self,
                seed: V,
            ) -> Result<(V::Value, IndexVariant), Self::Error> {
                Ok((
                    seed.deserialize(IndexId(self.0, self.1))?,
                    IndexVariant,
                ))
            }
        }
        impl<'de> de::Deserializer<'de> for IndexId {
            type Error = de::value::Error;
            fn deserialize_any<V: de::Visitor<'de>>(
                self,
                visitor: V,
            ) -> Result<V::Value, Self::Error> {
                if self.1 {
                    visitor.visit_u32(self.0 as u32)
                } else {
                    visitor.visit_u64(self.0)
                }
            }
            serde::forward_to_deserialize_any! {
                bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64
                char str string bytes byte_buf option unit unit_struct
                newtype_struct seq tuple tuple_struct map struct enum
                identifier ignored_any
            }
        }
        impl<'de> VariantAccess<'de> for IndexVariant {
            type Error = de::value::Error;
            fn unit_variant(self) -> Result<(), Self::Error> {
                Ok(())
            }
            fn newtype_variant_seed<T: DeserializeSeed<'de>>(
                self,
                _: T,
            ) -> Result<T::Value, Self::Error> {
                Err(de::Error::custom("unit only"))
            }
            fn tuple_variant<V: de::Visitor<'de>>(
                self,
                _: usize,
                _: V,
            ) -> Result<V::Value, Self::Error> {
                Err(de::Error::custom("unit only"))
            }
            fn struct_variant<V: de::Visitor<'de>>(
                self,
                _: &'static [&'static str],
                _: V,
            ) -> Result<V::Value, Self::Error> {
                Err(de::Error::custom("unit only"))
            }
        }
        for (index, pose) in ArmPose::VANILLA.into_iter().enumerate() {
            for u32_width in [true, false] {
                assert_eq!(
                    ArmPose::deserialize(IndexEnum(
                        index as u64,
                        u32_width
                    ))
                    .unwrap(),
                    pose,
                    "index {index} u32_width={u32_width}"
                );
            }
        }
        // 11 is `Custom`'s declaration position: skipped
        // in the derived contract, so refused at both
        // widths, as is any larger index.
        for index in [11u64, 12, u64::from(u32::MAX)] {
            assert!(ArmPose::deserialize(IndexEnum(index, false)).is_err());
        }
        assert!(ArmPose::deserialize(IndexEnum(11, true)).is_err());
    }

    #[test]
    fn registered_pose_flags_remain_independent_in_the_engine() {
        let pose = ArmPose::Custom {
            slot: 0,
            both: true,
            offhand: false,
            angles: [[f32::NAN.to_bits(); 3]; 2],
        };
        assert!(pose.two_handed());
        assert!(!pose.affects_offhand());
        let pose = ArmPose::Custom {
            slot: 0,
            both: false,
            offhand: true,
            angles: [[0; 3]; 2],
        };
        assert!(!pose.two_handed());
        assert!(pose.affects_offhand());
    }

    #[test]
    fn custom_angles_pose_each_arm_and_preserve_non_finite_base() {
        // angles[0] is the right arm, angles[1] the left;
        // non-finite components keep the base model angle.
        let pose = ArmPose::Custom {
            slot: 0,
            both: true,
            offhand: true,
            angles: [
                [0.5f32.to_bits(), f32::NAN.to_bits(), (-0.25f32).to_bits()],
                [f32::INFINITY.to_bits(), 1.0f32.to_bits(), 0.0f32.to_bits()],
            ],
        };
        assert_eq!(pose.custom_angles(true).unwrap()[0], 0.5);
        assert!(pose.custom_angles(true).unwrap()[1].is_nan());
        assert_eq!(pose.custom_angles(false).unwrap()[1], 1.0);
        assert_eq!(
            pose.apply_custom_angles(true, [0.1, 0.2, 0.3]),
            [0.5, 0.2, -0.25]
        );
        assert_eq!(
            pose.apply_custom_angles(false, [0.1, 0.2, 0.3]),
            [0.1, 1.0, 0.0]
        );
        // A vanilla pose has no custom angles and poses nothing.
        assert_eq!(ArmPose::Bow.custom_angles(true), None);
        assert_eq!(
            ArmPose::Bow.apply_custom_angles(false, [0.1, 0.2, 0.3]),
            [0.1, 0.2, 0.3]
        );
    }

    #[test]
    fn bedrock_flags_come_from_the_pose() {
        // Distinct held-use poses raise USING_ITEM; only
        // Block also raises BLOCKING.
        for pose in ArmPose::VANILLA {
            let distinct = !matches!(pose, ArmPose::Empty | ArmPose::Item);
            assert_eq!(pose.bedrock_using_item(), distinct, "{pose:?}");
            assert_eq!(pose.bedrock_blocking(), pose == ArmPose::Block, "{pose:?}");
        }
        let custom = ArmPose::Custom {
            slot: 0,
            both: true,
            offhand: true,
            angles: [[0; 3]; 2],
        };
        assert!(!custom.bedrock_using_item());
        assert!(!custom.bedrock_blocking());
        // The combined derivation both production callers
        // read: eat/drink is the only non-pose input, and it
        // raises USING_ITEM without ever raising BLOCKING.
        assert_eq!(ArmPose::Item.bedrock_flags(true), (true, false));
        assert_eq!(ArmPose::Item.bedrock_flags(false), (false, false));
        // eat_or_drink lifts only the Item pose: Empty/Custom
        // never raise USING_ITEM, whatever the caller passes.
        assert_eq!(ArmPose::Empty.bedrock_flags(true), (false, false));
        assert_eq!(custom.bedrock_flags(true), (false, false));
        // Exhaustively: the pair is exactly the two
        // single-flag tables plus the Item-only eat/drink
        // lift, for every pose and both inputs.
        for pose in ArmPose::VANILLA.into_iter().chain([custom]) {
            for eat in [false, true] {
                assert_eq!(
                    pose.bedrock_flags(eat),
                    (
                        pose.bedrock_using_item()
                            || (eat && pose == ArmPose::Item),
                        pose.bedrock_blocking()
                    ),
                    "{pose:?} eat={eat}"
                );
            }
        }
        assert_eq!(ArmPose::Bow.bedrock_flags(false), (true, false));
        assert_eq!(ArmPose::Block.bedrock_flags(false), (true, true));
        assert_eq!(ArmPose::Empty.bedrock_flags(false), (false, false));
    }

    #[test]
    fn signed_index_deserializer_loads_the_variant_index() {
        // A deserializer holding the variant index signed
        // (serde's own `I32Deserializer` / `I64Deserializer`
        // forward `deserialize_enum` to `deserialize_any`,
        // presenting `visit_i32` / `visit_i64`; a format
        // driving the variant identifier signed presents
        // `visit_i64` on the identifier visitor) holds the
        // same index half of the serialized form the
        // unsigned arms load, so every vanilla pose must
        // load from it, while negative indices, `Custom`'s
        // declaration position (11) and beyond are refused,
        // never folded to a pose.
        use serde::Deserialize as _;
        use serde::de::value::{Error, I32Deserializer, I64Deserializer};
        for (index, pose) in ArmPose::VANILLA.into_iter().enumerate() {
            assert_eq!(
                ArmPose::deserialize(I64Deserializer::<Error>::new(
                    index as i64
                ))
                .unwrap(),
                pose,
                "index {index} i64"
            );
            assert_eq!(
                ArmPose::deserialize(I32Deserializer::<Error>::new(
                    index as i32
                ))
                .unwrap(),
                pose,
                "index {index} i32"
            );
        }
        for index in [-1i64, 11, 12, i64::MAX] {
            assert!(
                ArmPose::deserialize(I64Deserializer::<Error>::new(index))
                    .is_err(),
                "index {index} must not load"
            );
        }
        for index in [-1i32, 11, 12, i32::MAX] {
            assert!(
                ArmPose::deserialize(I32Deserializer::<Error>::new(index))
                    .is_err(),
                "index {index} must not load"
            );
        }
        // The identifier arm: an enum access whose variant
        // identifier is driven signed.
        use serde::de::{self, DeserializeSeed, EnumAccess, VariantAccess};
        struct SignedEnum(i64);
        struct SignedVariant;
        impl<'de> de::Deserializer<'de> for SignedEnum {
            type Error = Error;
            fn deserialize_any<V: de::Visitor<'de>>(
                self,
                _: V,
            ) -> Result<V::Value, Self::Error> {
                Err(de::Error::custom("enum only"))
            }
            fn deserialize_enum<V: de::Visitor<'de>>(
                self,
                _: &'static str,
                _: &'static [&'static str],
                visitor: V,
            ) -> Result<V::Value, Self::Error> {
                visitor.visit_enum(self)
            }
            serde::forward_to_deserialize_any! {
                bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64
                char str string bytes byte_buf option unit unit_struct
                newtype_struct seq tuple tuple_struct map struct
                identifier ignored_any
            }
        }
        impl<'de> EnumAccess<'de> for SignedEnum {
            type Error = Error;
            type Variant = SignedVariant;
            fn variant_seed<V: DeserializeSeed<'de>>(
                self,
                seed: V,
            ) -> Result<(V::Value, SignedVariant), Self::Error> {
                Ok((
                    seed.deserialize(I64Deserializer::<Error>::new(self.0))?,
                    SignedVariant,
                ))
            }
        }
        impl<'de> VariantAccess<'de> for SignedVariant {
            type Error = Error;
            fn unit_variant(self) -> Result<(), Self::Error> {
                Ok(())
            }
            fn newtype_variant_seed<T: DeserializeSeed<'de>>(
                self,
                _: T,
            ) -> Result<T::Value, Self::Error> {
                Err(de::Error::custom("unit only"))
            }
            fn tuple_variant<V: de::Visitor<'de>>(
                self,
                _: usize,
                _: V,
            ) -> Result<V::Value, Self::Error> {
                Err(de::Error::custom("unit only"))
            }
            fn struct_variant<V: de::Visitor<'de>>(
                self,
                _: &'static [&'static str],
                _: V,
            ) -> Result<V::Value, Self::Error> {
                Err(de::Error::custom("unit only"))
            }
        }
        for (index, pose) in ArmPose::VANILLA.into_iter().enumerate() {
            assert_eq!(
                ArmPose::deserialize(SignedEnum(index as i64)).unwrap(),
                pose,
                "identifier index {index}"
            );
        }
        for index in [-1i64, 11, 12, i64::MAX] {
            assert!(
                ArmPose::deserialize(SignedEnum(index)).is_err(),
                "identifier index {index} must not load"
            );
        }
    }

    #[test]
    fn wide_index_deserializer_loads_the_variant_index() {
        // A deserializer holding the variant index at
        // 128-bit width (serde's `U128Deserializer` /
        // `I128Deserializer` forward `deserialize_enum` to
        // `deserialize_any`, presenting `visit_u128` /
        // `visit_i128`; a format driving the variant
        // identifier at that width presents them on the
        // identifier visitor) holds the same index half of
        // the serialized form the narrower arms load, so
        // every vanilla pose must load from it, while
        // negative indices, `Custom`'s declaration position
        // (11), indices past `u64` and beyond are refused,
        // never truncated or folded to a pose. (Without
        // the 128-bit visitor arms every one of these was
        // an invalid-type error.)
        use serde::Deserialize as _;
        use serde::de::value::{Error, I128Deserializer, U128Deserializer};
        for (index, pose) in ArmPose::VANILLA.into_iter().enumerate() {
            assert_eq!(
                ArmPose::deserialize(U128Deserializer::<Error>::new(
                    index as u128
                ))
                .unwrap(),
                pose,
                "index {index} u128"
            );
            assert_eq!(
                ArmPose::deserialize(I128Deserializer::<Error>::new(
                    index as i128
                ))
                .unwrap(),
                pose,
                "index {index} i128"
            );
        }
        for index in [11u128, 12, u128::from(u64::MAX) + 1, u128::MAX] {
            assert!(
                ArmPose::deserialize(U128Deserializer::<Error>::new(index))
                    .is_err(),
                "index {index} must not load"
            );
        }
        for index in [-1i128, 11, 12, i128::from(u64::MAX) + 1, i128::MAX] {
            assert!(
                ArmPose::deserialize(I128Deserializer::<Error>::new(index))
                    .is_err(),
                "index {index} must not load"
            );
        }
        // The identifier arm: an enum access whose variant
        // identifier is driven at 128-bit width, signed or
        // unsigned.
        use serde::de::{self, DeserializeSeed, EnumAccess, VariantAccess};
        struct WideEnum(i128, bool);
        struct WideVariant;
        impl<'de> de::Deserializer<'de> for WideEnum {
            type Error = Error;
            fn deserialize_any<V: de::Visitor<'de>>(
                self,
                _: V,
            ) -> Result<V::Value, Self::Error> {
                Err(de::Error::custom("enum only"))
            }
            fn deserialize_enum<V: de::Visitor<'de>>(
                self,
                _: &'static str,
                _: &'static [&'static str],
                visitor: V,
            ) -> Result<V::Value, Self::Error> {
                visitor.visit_enum(self)
            }
            serde::forward_to_deserialize_any! {
                bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64
                char str string bytes byte_buf option unit unit_struct
                newtype_struct seq tuple tuple_struct map struct
                identifier ignored_any
            }
        }
        impl<'de> EnumAccess<'de> for WideEnum {
            type Error = Error;
            type Variant = WideVariant;
            fn variant_seed<V: DeserializeSeed<'de>>(
                self,
                seed: V,
            ) -> Result<(V::Value, WideVariant), Self::Error> {
                let pose = if self.1 {
                    seed.deserialize(I128Deserializer::<Error>::new(self.0))?
                } else {
                    seed.deserialize(U128Deserializer::<Error>::new(
                        self.0 as u128,
                    ))?
                };
                Ok((pose, WideVariant))
            }
        }
        impl<'de> VariantAccess<'de> for WideVariant {
            type Error = Error;
            fn unit_variant(self) -> Result<(), Self::Error> {
                Ok(())
            }
            fn newtype_variant_seed<T: DeserializeSeed<'de>>(
                self,
                _: T,
            ) -> Result<T::Value, Self::Error> {
                Err(de::Error::custom("unit only"))
            }
            fn tuple_variant<V: de::Visitor<'de>>(
                self,
                _: usize,
                _: V,
            ) -> Result<V::Value, Self::Error> {
                Err(de::Error::custom("unit only"))
            }
            fn struct_variant<V: de::Visitor<'de>>(
                self,
                _: &'static [&'static str],
                _: V,
            ) -> Result<V::Value, Self::Error> {
                Err(de::Error::custom("unit only"))
            }
        }
        for (index, pose) in ArmPose::VANILLA.into_iter().enumerate() {
            for signed in [false, true] {
                assert_eq!(
                    ArmPose::deserialize(WideEnum(index as i128, signed))
                        .unwrap(),
                    pose,
                    "identifier index {index} signed={signed}"
                );
            }
        }
        for index in [11i128, 12, i128::MAX] {
            for signed in [false, true] {
                assert!(
                    ArmPose::deserialize(WideEnum(index, signed)).is_err(),
                    "identifier index {index} signed={signed} must not load"
                );
            }
        }
        assert!(ArmPose::deserialize(WideEnum(-1, true)).is_err());
    }

    #[test]
    fn plain_map_deserializer_loads_the_externally_tagged_form() {
        // A deserializer forwarding `deserialize_enum` to
        // `deserialize_any` presents a map-holding value
        // tree's externally-tagged form as `visit_map`
        // (serde's own `MapDeserializer` drives exactly
        // that): `{"bow_and_arrow": null}`, or the
        // index-keyed `{3: null}`. That is the map
        // spelling of the same serialized form the plain
        // name/index arms load, so every vanilla pose
        // must load from it under either key, while an
        // empty map, a second entry, an unknown/custom
        // name, `Custom`'s index (11) and any real
        // payload are refused, never folded to a pose.
        // (Without the `visit_map` arm every one of
        // these was an invalid-type error.)
        use serde::Deserialize as _;
        use serde::de::value::{Error, MapDeserializer, SeqDeserializer};
        for pose in ArmPose::VANILLA {
            let name = pose.name().unwrap();
            assert_eq!(
                ArmPose::deserialize(MapDeserializer::<_, Error>::new(
                    std::iter::once((name, ()))
                ))
                .unwrap(),
                pose,
                "{name:?}"
            );
        }
        for (index, pose) in ArmPose::VANILLA.into_iter().enumerate() {
            assert_eq!(
                ArmPose::deserialize(MapDeserializer::<_, Error>::new(
                    std::iter::once((index as u64, ()))
                ))
                .unwrap(),
                pose,
                "index {index}"
            );
        }
        // The empty map/seq payload spellings some
        // formats give a unit variant load too.
        assert_eq!(
            ArmPose::deserialize(MapDeserializer::<_, Error>::new(
                std::iter::once((
                    "bow_and_arrow",
                    MapDeserializer::<_, Error>::new(
                        std::iter::empty::<(&str, ())>()
                    )
                ))
            ))
            .unwrap(),
            ArmPose::Bow
        );
        assert_eq!(
            ArmPose::deserialize(MapDeserializer::<_, Error>::new(
                std::iter::once((
                    "brush",
                    SeqDeserializer::<_, Error>::new(
                        std::iter::empty::<()>()
                    )
                ))
            ))
            .unwrap(),
            ArmPose::Brush
        );
        assert!(
            ArmPose::deserialize(MapDeserializer::<_, Error>::new(
                std::iter::empty::<(&str, ())>()
            ))
            .is_err()
        );
        for name in ["custom", "bogus", ""] {
            assert!(
                ArmPose::deserialize(MapDeserializer::<_, Error>::new(
                    std::iter::once((name, ()))
                ))
                .is_err(),
                "{name:?} must not load"
            );
        }
        assert!(
            ArmPose::deserialize(MapDeserializer::<_, Error>::new(
                std::iter::once((11u64, ()))
            ))
            .is_err()
        );
        assert!(
            ArmPose::deserialize(MapDeserializer::<_, Error>::new(
                [("bow_and_arrow", ()), ("brush", ())].into_iter()
            ))
            .is_err()
        );
        // A real payload is refused, never dropped.
        assert!(
            ArmPose::deserialize(MapDeserializer::<_, Error>::new(
                std::iter::once(("bow_and_arrow", 123u64))
            ))
            .is_err()
        );
        assert!(
            ArmPose::deserialize(MapDeserializer::<_, Error>::new(
                std::iter::once(("bow_and_arrow", "payload"))
            ))
            .is_err()
        );
        assert!(
            ArmPose::deserialize(MapDeserializer::<_, Error>::new(
                std::iter::once((
                    "bow_and_arrow",
                    MapDeserializer::<_, Error>::new(
                        std::iter::once(("x", ()))
                    )
                ))
            ))
            .is_err()
        );
        assert!(
            ArmPose::deserialize(MapDeserializer::<_, Error>::new(
                std::iter::once((
                    "bow_and_arrow",
                    SeqDeserializer::<_, Error>::new(
                        std::iter::once(())
                    )
                ))
            ))
            .is_err()
        );
        // The option spellings of the unit payload: a
        // value tree holding the payload as an option
        // presents `visit_none` (its null) or `visit_some`
        // wrapping the unit, which the payload visitor's
        // default arms refused even though the unwrapped
        // unit/null loads. Every vanilla pose loads under
        // either, `Some` wrapping a further unit spelling
        // loads too, and a real payload inside `Some` is
        // still refused, never dropped to fold the entry
        // to a pose.
        use serde::de::{self, IntoDeserializer};
        #[derive(Clone, Copy)]
        enum OptionPayload {
            None,
            SomeUnit,
            SomeNone,
            SomeU64,
            SomeStr,
        }
        impl<'de> de::Deserializer<'de> for OptionPayload {
            type Error = Error;
            fn deserialize_any<V: de::Visitor<'de>>(
                self,
                visitor: V,
            ) -> Result<V::Value, Self::Error> {
                match self {
                    Self::None => visitor.visit_none(),
                    Self::SomeUnit => {
                        visitor.visit_some(().into_deserializer())
                    }
                    Self::SomeNone => {
                        visitor.visit_some(OptionPayload::None)
                    }
                    Self::SomeU64 => {
                        visitor.visit_some(123u64.into_deserializer())
                    }
                    Self::SomeStr => {
                        visitor.visit_some("payload".into_deserializer())
                    }
                }
            }
            serde::forward_to_deserialize_any! {
                bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64
                char str string bytes byte_buf option unit unit_struct
                newtype_struct seq tuple tuple_struct map struct
                identifier ignored_any enum
            }
        }
        impl<'de> IntoDeserializer<'de, Error> for OptionPayload {
            type Deserializer = Self;
            fn into_deserializer(self) -> Self {
                self
            }
        }
        for pose in ArmPose::VANILLA {
            let name = pose.name().unwrap();
            for payload in [OptionPayload::None, OptionPayload::SomeUnit] {
                assert_eq!(
                    ArmPose::deserialize(
                        MapDeserializer::<_, Error>::new(
                            std::iter::once((name, payload))
                        )
                    )
                    .unwrap(),
                    pose,
                    "{name:?} option payload"
                );
            }
        }
        assert_eq!(
            ArmPose::deserialize(MapDeserializer::<_, Error>::new(
                std::iter::once((
                    "bow_and_arrow",
                    OptionPayload::SomeNone
                ))
            ))
            .unwrap(),
            ArmPose::Bow
        );
        for payload in [OptionPayload::SomeU64, OptionPayload::SomeStr] {
            assert!(
                ArmPose::deserialize(MapDeserializer::<_, Error>::new(
                    std::iter::once(("bow_and_arrow", payload))
                ))
                .is_err()
            );
        }
    }

    #[test]
    fn option_wrapped_plain_form_loads_the_pose() {
        // A value tree holding the pose as an option
        // forwards `deserialize_enum` to
        // `deserialize_any` and presents `visit_some`
        // around the plain name/index form:
        // every vanilla pose must load wrapped, nested
        // wrapping included, while `None`, an
        // unknown/custom name and `Custom`'s index (11)
        // inside `Some` are still refused, never folded
        // to a pose. (Without the `visit_some` arm every
        // wrapped form was an invalid-type error, even
        // though the option spellings of the map form's
        // unit payload already loaded.)
        use serde::Deserialize as _;
        use serde::de::value::{Error, StrDeserializer, U64Deserializer};
        use serde::de::{self, IntoDeserializer};
        #[derive(Clone, Copy)]
        enum OptionPose {
            None,
            SomeStr(&'static str),
            SomeIndex(u64),
            SomeNested(&'static str),
        }
        impl<'de> de::Deserializer<'de> for OptionPose {
            type Error = Error;
            fn deserialize_any<V: de::Visitor<'de>>(
                self,
                visitor: V,
            ) -> Result<V::Value, Self::Error> {
                match self {
                    Self::None => visitor.visit_none(),
                    Self::SomeStr(name) => {
                        visitor.visit_some(StrDeserializer::<Error>::new(name))
                    }
                    Self::SomeIndex(index) => visitor
                        .visit_some(U64Deserializer::<Error>::new(index)),
                    Self::SomeNested(name) => {
                        visitor.visit_some(OptionPose::SomeStr(name))
                    }
                }
            }
            serde::forward_to_deserialize_any! {
                bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64
                char str string bytes byte_buf option unit unit_struct
                newtype_struct seq tuple tuple_struct map struct
                identifier ignored_any enum
            }
        }
        impl<'de> IntoDeserializer<'de, Error> for OptionPose {
            type Deserializer = Self;
            fn into_deserializer(self) -> Self {
                self
            }
        }
        for (index, pose) in ArmPose::VANILLA.into_iter().enumerate() {
            let name = pose.name().unwrap();
            assert_eq!(
                ArmPose::deserialize(OptionPose::SomeStr(name)).unwrap(),
                pose,
                "{name:?}"
            );
            assert_eq!(
                ArmPose::deserialize(OptionPose::SomeIndex(index as u64))
                    .unwrap(),
                pose,
                "index {index}"
            );
        }
        assert_eq!(
            ArmPose::deserialize(OptionPose::SomeNested("bow_and_arrow"))
                .unwrap(),
            ArmPose::Bow
        );
        assert!(ArmPose::deserialize(OptionPose::None).is_err());
        for name in ["custom", "bogus", ""] {
            assert!(
                ArmPose::deserialize(OptionPose::SomeStr(name)).is_err(),
                "{name:?} must not load"
            );
        }
        assert!(ArmPose::deserialize(OptionPose::SomeIndex(11)).is_err());
    }

    #[test]
    fn deeply_option_wrapped_forms_error_instead_of_overflowing() {
        // Regression: both `visit_some` arms (the plain
        // form and the map form's unit payload) used to
        // restart their whole `Deserialize` impl per
        // `Some` layer with no bound, so a value tree
        // wrapping a pose (or its unit payload) in
        // enough options overflowed the stack — an
        // abort, not an error. Moderate nesting still
        // loads; nesting past the bound is refused.
        use serde::Deserialize as _;
        use serde::de::value::{Error, MapDeserializer};
        use serde::de::{self, IntoDeserializer};
        // `NestedPose(n)`: `n` `Some` layers around the
        // plain name; `NestedPayload(n)`: `n` layers
        // around a unit payload.
        #[derive(Clone, Copy)]
        struct NestedPose(u32);
        impl<'de> de::Deserializer<'de> for NestedPose {
            type Error = Error;
            fn deserialize_any<V: de::Visitor<'de>>(
                self,
                visitor: V,
            ) -> Result<V::Value, Self::Error> {
                if self.0 == 0 {
                    visitor.visit_str("brush")
                } else {
                    visitor.visit_some(NestedPose(self.0 - 1))
                }
            }
            serde::forward_to_deserialize_any! {
                bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64
                char str string bytes byte_buf option unit unit_struct
                newtype_struct seq tuple tuple_struct map struct
                identifier ignored_any enum
            }
        }
        impl<'de> IntoDeserializer<'de, Error> for NestedPose {
            type Deserializer = Self;
            fn into_deserializer(self) -> Self {
                self
            }
        }
        #[derive(Clone, Copy)]
        struct NestedPayload(u32);
        impl<'de> de::Deserializer<'de> for NestedPayload {
            type Error = Error;
            fn deserialize_any<V: de::Visitor<'de>>(
                self,
                visitor: V,
            ) -> Result<V::Value, Self::Error> {
                if self.0 == 0 {
                    visitor.visit_unit()
                } else {
                    visitor.visit_some(NestedPayload(self.0 - 1))
                }
            }
            serde::forward_to_deserialize_any! {
                bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64
                char str string bytes byte_buf option unit unit_struct
                newtype_struct seq tuple tuple_struct map struct
                identifier ignored_any enum
            }
        }
        impl<'de> IntoDeserializer<'de, Error> for NestedPayload {
            type Deserializer = Self;
            fn into_deserializer(self) -> Self {
                self
            }
        }
        assert_eq!(
            ArmPose::deserialize(NestedPose(32)).unwrap(),
            ArmPose::Brush
        );
        assert!(ArmPose::deserialize(NestedPose(1_000)).is_err());
        let wrapped_payload = |depth: u32| {
            ArmPose::deserialize(MapDeserializer::<_, Error>::new(
                std::iter::once(("brush", NestedPayload(depth))),
            ))
        };
        assert_eq!(wrapped_payload(32).unwrap(), ArmPose::Brush);
        assert!(wrapped_payload(1_000).is_err());
    }

    #[test]
    fn float_stored_index_deserializer_loads_the_variant_index() {
        // A value tree storing numbers as floats (a JSON
        // index written `3.0` held in a `serde_json::Value`)
        // forwards `deserialize_enum` to `deserialize_any`
        // and presents `visit_f64` (serde's own
        // `F64Deserializer` drives exactly that; `visit_f32`
        // forwards there): the same index half of the
        // serialized form the integer arms load, so every
        // vanilla pose must load from an exactly integral
        // float, while fractional, negative, `Custom`'s
        // position (11.0) and non-finite values are
        // refused, never truncated or rounded to a pose.
        // (Without the `visit_f64` arms every one of these
        // was an invalid-type error.)
        use serde::Deserialize as _;
        use serde::de::value::{Error, F32Deserializer, F64Deserializer};
        const BOW: Option<ArmPose> = ArmPose::from_f64_index(3.0);
        assert_eq!(BOW, Some(ArmPose::Bow));
        for (index, pose) in ArmPose::VANILLA.into_iter().enumerate() {
            assert_eq!(
                ArmPose::deserialize(F64Deserializer::<Error>::new(
                    index as f64
                ))
                .unwrap(),
                pose,
                "index {index} f64"
            );
            assert_eq!(
                ArmPose::deserialize(F32Deserializer::<Error>::new(
                    index as f32
                ))
                .unwrap(),
                pose,
                "index {index} f32"
            );
        }
        for index in [
            3.5,
            -1.0,
            11.0,
            12.0,
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
        ] {
            assert!(
                ArmPose::deserialize(F64Deserializer::<Error>::new(index))
                    .is_err(),
                "index {index} must not load"
            );
        }
        // The identifier arm: an enum access whose variant
        // identifier is driven float-stored, and the
        // index-keyed map form under a float key.
        use serde::de::value::MapDeserializer;
        use serde::de::{self, DeserializeSeed, EnumAccess, VariantAccess};
        struct FloatEnum(f64);
        struct FloatVariant;
        impl<'de> de::Deserializer<'de> for FloatEnum {
            type Error = Error;
            fn deserialize_any<V: de::Visitor<'de>>(
                self,
                _: V,
            ) -> Result<V::Value, Self::Error> {
                Err(de::Error::custom("enum only"))
            }
            fn deserialize_enum<V: de::Visitor<'de>>(
                self,
                _: &'static str,
                _: &'static [&'static str],
                visitor: V,
            ) -> Result<V::Value, Self::Error> {
                visitor.visit_enum(self)
            }
            serde::forward_to_deserialize_any! {
                bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64
                char str string bytes byte_buf option unit unit_struct
                newtype_struct seq tuple tuple_struct map struct
                identifier ignored_any
            }
        }
        impl<'de> EnumAccess<'de> for FloatEnum {
            type Error = Error;
            type Variant = FloatVariant;
            fn variant_seed<V: DeserializeSeed<'de>>(
                self,
                seed: V,
            ) -> Result<(V::Value, FloatVariant), Self::Error> {
                Ok((
                    seed.deserialize(F64Deserializer::<Error>::new(self.0))?,
                    FloatVariant,
                ))
            }
        }
        impl<'de> VariantAccess<'de> for FloatVariant {
            type Error = Error;
            fn unit_variant(self) -> Result<(), Self::Error> {
                Ok(())
            }
            fn newtype_variant_seed<T: DeserializeSeed<'de>>(
                self,
                _: T,
            ) -> Result<T::Value, Self::Error> {
                Err(de::Error::custom("unit only"))
            }
            fn tuple_variant<V: de::Visitor<'de>>(
                self,
                _: usize,
                _: V,
            ) -> Result<V::Value, Self::Error> {
                Err(de::Error::custom("unit only"))
            }
            fn struct_variant<V: de::Visitor<'de>>(
                self,
                _: &'static [&'static str],
                _: V,
            ) -> Result<V::Value, Self::Error> {
                Err(de::Error::custom("unit only"))
            }
        }
        for (index, pose) in ArmPose::VANILLA.into_iter().enumerate() {
            assert_eq!(
                ArmPose::deserialize(FloatEnum(index as f64)).unwrap(),
                pose,
                "identifier index {index}"
            );
            assert_eq!(
                ArmPose::deserialize(MapDeserializer::<_, Error>::new(
                    std::iter::once((index as f64, ()))
                ))
                .unwrap(),
                pose,
                "map key index {index}"
            );
        }
        for index in [3.5, -1.0, 11.0, f64::NAN] {
            assert!(
                ArmPose::deserialize(FloatEnum(index)).is_err(),
                "identifier index {index} must not load"
            );
            assert!(
                ArmPose::deserialize(MapDeserializer::<_, Error>::new(
                    std::iter::once((index, ()))
                ))
                .is_err(),
                "map key index {index} must not load"
            );
        }
    }

    #[test]
    fn option_wrapped_variant_identifier_loads_the_pose() {
        // A value tree holding the map key / variant
        // identifier as an option presents `visit_some`
        // around the same name/index the identifier arms
        // resolve: every vanilla pose must load under a
        // wrapped key (nested wrapping included), while
        // `None`, an unknown/custom name and `Custom`'s
        // index (11) inside `Some` are still refused,
        // never folded to a pose, and nesting past the
        // bound errors instead of overflowing the stack.
        // (Without the identifier `visit_some` arm every
        // wrapped key was an invalid-type error, even
        // though the option-wrapped pose and payload
        // already loaded.)
        use serde::Deserialize as _;
        use serde::de::value::{
            Error, MapDeserializer, StrDeserializer, U64Deserializer,
        };
        use serde::de::{self, IntoDeserializer};
        #[derive(Clone, Copy)]
        enum OptionKey {
            None,
            SomeStr(&'static str),
            SomeIndex(u64),
            SomeNested(&'static str),
            Deep(u32),
        }
        impl<'de> de::Deserializer<'de> for OptionKey {
            type Error = Error;
            fn deserialize_any<V: de::Visitor<'de>>(
                self,
                visitor: V,
            ) -> Result<V::Value, Self::Error> {
                match self {
                    Self::None => visitor.visit_none(),
                    Self::SomeStr(name) => visitor
                        .visit_some(StrDeserializer::<Error>::new(name)),
                    Self::SomeIndex(index) => visitor
                        .visit_some(U64Deserializer::<Error>::new(index)),
                    Self::SomeNested(name) => {
                        visitor.visit_some(OptionKey::SomeStr(name))
                    }
                    Self::Deep(0) => visitor.visit_str("brush"),
                    Self::Deep(depth) => {
                        visitor.visit_some(OptionKey::Deep(depth - 1))
                    }
                }
            }
            serde::forward_to_deserialize_any! {
                bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64
                char str string bytes byte_buf option unit unit_struct
                newtype_struct seq tuple tuple_struct map struct
                identifier ignored_any enum
            }
        }
        impl<'de> IntoDeserializer<'de, Error> for OptionKey {
            type Deserializer = Self;
            fn into_deserializer(self) -> Self {
                self
            }
        }
        let wrapped_key = |key: OptionKey| {
            ArmPose::deserialize(MapDeserializer::<_, Error>::new(
                std::iter::once((key, ())),
            ))
        };
        for (index, pose) in ArmPose::VANILLA.into_iter().enumerate() {
            let name = pose.name().unwrap();
            assert_eq!(
                wrapped_key(OptionKey::SomeStr(name)).unwrap(),
                pose,
                "{name:?}"
            );
            assert_eq!(
                wrapped_key(OptionKey::SomeIndex(index as u64)).unwrap(),
                pose,
                "index {index}"
            );
        }
        assert_eq!(
            wrapped_key(OptionKey::SomeNested("bow_and_arrow")).unwrap(),
            ArmPose::Bow
        );
        assert!(wrapped_key(OptionKey::None).is_err());
        for name in ["custom", "bogus", ""] {
            assert!(
                wrapped_key(OptionKey::SomeStr(name)).is_err(),
                "{name:?} must not load"
            );
        }
        assert!(wrapped_key(OptionKey::SomeIndex(11)).is_err());
        assert_eq!(
            wrapped_key(OptionKey::Deep(32)).unwrap(),
            ArmPose::Brush
        );
        assert!(wrapped_key(OptionKey::Deep(1_000)).is_err());
    }
}
