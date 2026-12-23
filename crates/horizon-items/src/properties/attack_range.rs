//! Horizon's `AttackRange` item component, harmonized to Bedrock.
//!
//! Live path: `src/player.rs::Player::view` reads the held stack's
//! `minecraft:attack_range` compound out of its Bedrock LE-NBT via
//! [`AttackRange::from_stack_nbt`] (the same root-compound shape
//! `minecraft:item_lock`/`keep_on_death` ride in), and
//! `src/entities.rs::player_attack_mob` gates the melee hit on
//! [`allows_attack`] instead of its former local flat `7.0` reach
//! duplicate (deleted in the same change; the test-only copy in
//! `src/gameplay.rs::can_attack_mob_at` routes here too).
//!
//! Bedrock 1.21.50 has no native attack-range component and its
//! `/give` components JSON rejects the name, so in practice the
//! compound arrives on stacks created by plugins, creative-client
//! NBT, or restored data. A stack without a valid component keeps
//! the server's historical latency tolerance
//! (`BEDROCK_FALLBACK_REACH`); a stack carrying one is held to
//! the component's own min/max reach. `mob_factor` is decoded and
//! preserved but not applied: no mob-attacker path reads a held
//! item's component yet. The PvP arm is NOT routed here yet:
//! `src/gameplay.rs::can_attack_player` still gates on its own
//! flat `4.5` and receives no held component (integrator-owned
//! caller, owed); `src/entities.rs::interact_mob`'s flat `7.0`
//! is the separate interact reach, not this gate. Nothing here
//! is phone-proven.
use super::resolvable::{Float, float};
use horizon_core::nbt::Tag;

const FIELDS: [(&str, f32, f32); 6] = [
    ("min_reach", 0.0, 64.0),
    ("max_reach", 3.0, 64.0),
    ("min_creative_reach", 0.0, 64.0),
    ("max_creative_reach", 5.0, 64.0),
    ("hitbox_margin", 0.3, 1.0),
    ("mob_factor", 1.0, 2.0),
];

/// Server melee tolerance for a held stack with no valid
/// `minecraft:attack_range` component: the flat reach the Bedrock
/// mob-attack path always used, kept so ordinary items keep their
/// latency behaviour. This is the single owner of that number;
/// private so callers route through [`allows_attack`] instead of
/// restating it (no external caller reads the constant itself).
const BEDROCK_FALLBACK_REACH: f64 = 7.0;

/// `AttackRange`: the decoded component value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AttackRange {
    // Fields are module-private: no caller outside this file
    // reads them (the gate is `allows_attack`); the struct stays
    // `pub` only as the `PlayerView::held_attack_range` type.
    min_reach: f32,
    max_reach: f32,
    min_creative_reach: f32,
    max_creative_reach: f32,
    hitbox_margin: f32,
    // Decoded and preserved, not yet applied (see module docs):
    // no production path reads it, only the codec tests do.
    #[allow(dead_code)]
    mob_factor: f32,
}

impl AttackRange {
    /// The codec defaults (an empty compound decodes to this).
    /// Test-only: production decodes field-by-field in `from_tag`
    /// and no external caller names the default value.
    #[cfg(test)]
    const DEFAULT: Self = Self {
        min_reach: 0.0,
        max_reach: 3.0,
        min_creative_reach: 0.0,
        max_creative_reach: 5.0,
        hitbox_margin: 0.3,
        mob_factor: 1.0,
    };

    /// Decode a component compound; `None` when the codec rejects
    /// it (non-map, out-of-range/negative-zero/NaN field, or a
    /// reference float where the codec wants a constant).
    fn from_tag(value: &Tag) -> Option<Self> {
        let fields = decode(value)?;
        let mut numbers = [0.0f32; 6];
        for (slot, field) in numbers.iter_mut().zip(fields) {
            let Float::Constant(number) = field else {
                return None;
            };
            *slot = number;
        }
        Some(Self {
            min_reach: numbers[0],
            max_reach: numbers[1],
            min_creative_reach: numbers[2],
            max_creative_reach: numbers[3],
            hitbox_margin: numbers[4],
            mob_factor: numbers[5],
        })
    }

    /// The held stack's component out of its Bedrock LE-NBT root
    /// compound (`ItemStack.nbt`), mirroring how
    /// `bedrock_stack_components` reads `minecraft:item_lock`.
    /// Absent, malformed, trailing-byte, or codec-invalid data is
    /// `None` (no component), never a guessed reach.
    pub fn from_stack_nbt(nbt: Option<&[u8]>) -> Option<Self> {
        let root = horizon_core::nbt::read_bedrock_named_exact(
            nbt?,
            horizon_core::nbt::Limits::default(),
        )
        .ok()?;
        Self::from_tag(root.tag.get("minecraft:attack_range")?)
    }

    /// May an attacker at centre-to-centre `distance` land a hit
    /// with this component? The creative pair replaces the survival
    /// pair in creative; `hitbox_margin` inflates the target
    /// hitbox, so it widens both edges of the centre-to-centre
    /// band: the far edge grows by the margin and the near edge
    /// (a spear-style dead zone) shrinks by it, since the inflated
    /// hitbox surface sits that much closer to the attacker.
    /// A non-finite or negative distance never lands.
    fn allows(self, distance: f64, creative: bool) -> bool {
        if !distance.is_finite() || distance < 0.0 {
            return false;
        }
        let (min, max) = if creative {
            (self.min_creative_reach, self.max_creative_reach)
        } else {
            (self.min_reach, self.max_reach)
        };
        distance >= f64::from(min) - f64::from(self.hitbox_margin)
            && distance <= f64::from(max) + f64::from(self.hitbox_margin)
    }
}

/// The melee reach gate for a held stack: its component when it
/// carries a valid one, else `BEDROCK_FALLBACK_REACH`.
pub fn allows_attack(range: Option<AttackRange>, distance: f64, creative: bool) -> bool {
    match range {
        Some(range) => range.allows(distance, creative),
        None => distance.is_finite() && (0.0..=BEDROCK_FALLBACK_REACH).contains(&distance),
    }
}

/// `AttackRange.CODEC`: six optional boxed floats, with inclusive field bounds.
/// Both `ExtraCodecs.floatRange` and `Codec.floatRange` use Float.compareTo:
/// negative zero, NaNs and infinities fail these nonnegative finite ranges.
/// There is no minimum/maximum ordering constraint and no reference union.
/// Unknown map fields do not participate in the record value.
/// Crate-private in production (only `item_data` inside this crate);
/// public under `test-support` for horizon-command's Java
/// component-codec tests, compile-enforced.
#[cfg(any(test, feature = "test-support"))]
pub fn decode(value: &Tag) -> Option<[Float<'static>; 6]> {
    decode_impl(value)
}

#[cfg(not(any(test, feature = "test-support")))]
pub(crate) fn decode(value: &Tag) -> Option<[Float<'static>; 6]> {
    decode_impl(value)
}

fn decode_impl(value: &Tag) -> Option<[Float<'static>; 6]> {
    let Tag::Compound(map) = value else {
        return None;
    };
    let mut fields = [Float::Constant(0.0); 6];
    for (index, (name, default, maximum)) in FIELDS.into_iter().enumerate() {
        // Avoid Tag::get's thread-local UTF-16 buffer, including its first-use allocation.
        let value = map.iter().find_map(|(key, value)| {
            key.0
                .iter()
                .copied()
                .eq(name.encode_utf16())
                .then_some(value)
        });
        let decoded = match value {
            Some(Tag::End) | None => Float::Constant(default),
            Some(value) => float(value)?,
        };
        let Float::Constant(number) = decoded else {
            return None;
        };
        if number.is_sign_negative() || !(0.0..=maximum).contains(&number) {
            return None;
        }
        fields[index] = Float::Constant(number);
    }
    Some(fields)
}

/// Allocate the recipe's canonical payload once, never for live candidates.
/// Crate-private in production; public under `test-support` for
/// horizon-command's Java component-codec tests, compile-enforced.
#[cfg(any(test, feature = "test-support"))]
pub fn normalized(value: &Tag) -> Option<Tag> {
    normalized_impl(value)
}

#[cfg(not(any(test, feature = "test-support")))]
pub(crate) fn normalized(value: &Tag) -> Option<Tag> {
    normalized_impl(value)
}

fn normalized_impl(value: &Tag) -> Option<Tag> {
    let fields = decode_impl(value)?;
    Some(Tag::compound(
        FIELDS
            .into_iter()
            .zip(fields)
            .map(|((name, _, _), value)| (name, value.to_tag())),
    ))
}

#[cfg(test)]
mod tests {
    use super::{AttackRange, allows_attack, decode, normalized};
    use horizon_core::nbt::{Limits, NamedTag, Tag, write_bedrock_named};

    fn compound(fields: &[(&str, f32)]) -> Tag {
        Tag::compound(
            fields
                .iter()
                .map(|(name, value)| (*name, Tag::Float(value.to_bits()))),
        )
    }

    #[test]
    fn codec_defaults_and_bounds() {
        assert_eq!(
            AttackRange::from_tag(&Tag::Compound(Default::default())),
            Some(AttackRange::DEFAULT)
        );
        // Negative zero, NaN, over-maximum, and a non-map all fail
        // the codec instead of decoding to a guessed reach.
        for bad in [
            compound(&[("max_reach", -0.0)]),
            compound(&[("max_reach", f32::NAN)]),
            compound(&[("max_reach", 64.5)]),
            compound(&[("hitbox_margin", 1.5)]),
            Tag::Int(3),
        ] {
            assert_eq!(AttackRange::from_tag(&bad), None, "{bad:?}");
            assert_eq!(decode(&bad), None, "{bad:?}");
            assert_eq!(normalized(&bad), None, "{bad:?}");
        }
        // Unknown fields do not participate in the record value.
        let with_unknown = Tag::compound([
            ("max_reach", Tag::Float(4.0f32.to_bits())),
            ("bogus", Tag::String("x".into())),
        ]);
        assert_eq!(AttackRange::from_tag(&with_unknown).unwrap().max_reach, 4.0);
    }

    #[test]
    fn reach_gate_min_max_creative_margin() {
        let spear = AttackRange::from_tag(&compound(&[
            ("min_reach", 2.0),
            ("max_reach", 4.5),
            ("min_creative_reach", 2.0),
            ("max_creative_reach", 6.5),
            ("hitbox_margin", 0.25),
        ]))
        .unwrap();
        // The inflated hitbox shrinks the dead zone by the margin:
        // min 2.0 - margin 0.25 is the exact near edge.
        assert!(!spear.allows(1.74, false), "inside the dead zone");
        assert!(spear.allows(1.75, false), "min - hitbox margin");
        assert!(spear.allows(2.0, false));
        assert!(!spear.allows(1.74, true), "creative dead zone too");
        assert!(spear.allows(1.75, true), "creative min - margin");
        assert!(spear.allows(4.75, false), "max + hitbox margin");
        assert!(!spear.allows(4.76, false));
        assert!(spear.allows(6.75, true), "creative pair + margin");
        assert!(!spear.allows(6.76, true));
        assert!(!spear.allows(f64::NAN, false));
        assert!(!spear.allows(-1.0, false));
        // No component: the historical Bedrock tolerance, exactly.
        assert!(allows_attack(None, 7.0, false));
        assert!(!allows_attack(None, 7.01, false));
        assert!(!allows_attack(None, f64::INFINITY, true));
        // A component replaces the tolerance, it does not widen it.
        assert!(!allows_attack(Some(AttackRange::DEFAULT), 7.0, false));
        assert!(allows_attack(Some(AttackRange::DEFAULT), 3.3, false));
        assert!(allows_attack(Some(AttackRange::DEFAULT), 5.3, true));
    }

    #[test]
    fn stack_nbt_round_trip_and_fail_closed() {
        let root = NamedTag::new(
            "",
            Tag::compound([(
                "minecraft:attack_range",
                compound(&[("max_reach", 9.0), ("mob_factor", 1.5)]),
            )]),
        );
        let bytes = write_bedrock_named(&root, Limits::default()).unwrap();
        let range = AttackRange::from_stack_nbt(Some(&bytes)).unwrap();
        assert_eq!((range.max_reach, range.mob_factor), (9.0, 1.5));
        assert!(allows_attack(Some(range), 9.3, false));
        // Absent / malformed / trailing bytes: no component.
        assert_eq!(AttackRange::from_stack_nbt(None), None);
        assert_eq!(AttackRange::from_stack_nbt(Some(&[])), None);
        assert_eq!(AttackRange::from_stack_nbt(Some(b"junk")), None);
        let mut trailing = bytes.clone();
        trailing.push(0);
        assert_eq!(AttackRange::from_stack_nbt(Some(&trailing)), None);
        // A root without the component is no component, not defaults.
        let plain = write_bedrock_named(
            &NamedTag::new("", Tag::compound([("minecraft:item_lock", Tag::Byte(1))])),
            Limits::default(),
        )
        .unwrap();
        assert_eq!(AttackRange::from_stack_nbt(Some(&plain)), None);
    }
}
