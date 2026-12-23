//! FoodData fields in a vanilla player NBT compound.
//!
//! Live wiring: [`BedrockFood`] with [`read_bedrock_food`] /
//! [`write_bedrock_food`] is called by the root server's
//! `src/persistence.rs` (`PlayerRecord::to_nbt` / `from_nbt`), so
//! these three keys in the saved player compound are single-owned
//! here. The Horizon four-field form (`FoodData::read_nbt` /
//! `write_nbt`, including `foodTickTimer`) has no production
//! caller in the live tree yet -- only this file's tests -- so it
//! is demoted to `pub(crate)` and must not be cited as wired; the
//! Bedrock form deliberately leaves any `foodTickTimer` untouched.
use {
    crate::food::FoodData,
    horizon_core::nbt::{Compound, JavaString, Tag},
    std::sync::OnceLock,
};
fn int(tag: Option<&Tag>, default: i32) -> i32 {
    match tag {
        Some(Tag::Byte(v)) => i32::from(*v),
        Some(Tag::Short(v)) => i32::from(*v),
        Some(Tag::Int(v)) => *v,
        Some(Tag::Long(v)) => *v as i32,
        // Java `Number.intValue()` truncates toward zero; flooring
        // read a stored -1.9 back as -2 instead of Horizon's -1.
        Some(Tag::Float(v)) => f32::from_bits(*v) as i32,
        Some(Tag::Double(v)) => f64::from_bits(*v) as i32,
        _ => default,
    }
}
fn float(tag: Option<&Tag>, default: f32) -> f32 {
    let v = match tag {
        Some(Tag::Byte(v)) => f32::from(*v),
        Some(Tag::Short(v)) => f32::from(*v),
        Some(Tag::Int(v)) => *v as f32,
        Some(Tag::Long(v)) => *v as f32,
        Some(Tag::Float(v)) => f32::from_bits(*v),
        Some(Tag::Double(v)) => f64::from_bits(*v) as f32,
        _ => default,
    };
    // Same signed-zero fold `Tag::float` applies on write (and
    // `Tag::as_f64` on the Bedrock read): raw, a stored -0.0
    // saturation/exhaustion loaded as -0.0 but wrote back as
    // +0.0, so the state did not round-trip identically and
    // sign-flipped zero leaked into `FoodData`.
    if v == 0.0 { 0.0 } else { v }
}
impl FoodData {
    /// Missing or nonnumeric values reset each field to its native default.
    /// Numeric values are converted without clamping the resulting food state
    /// (Java `Number` conversion, so a `Long` wraps to its low 32 bits).
    /// Caller-less Horizon copy; see module docs.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn read_nbt(&mut self, tag: &Compound) {
        let keys = food_keys();
        self.food = int(tag.get(&keys[0]), 20);
        self.timer = int(tag.get(&keys[3]), 0);
        self.saturation = float(tag.get(&keys[1]), 5.0);
        self.exhaustion = float(tag.get(&keys[2]), 0.0);
    }
    /// Writes these four fields while preserving other player data.
    /// `Tag::float` is the single owner of the signed-zero fold.
    /// Caller-less Horizon copy; see module docs.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn write_nbt(&self, tag: &mut Compound) {
        let keys = food_keys();
        tag.insert(keys[0].clone(), Tag::Int(self.food));
        tag.insert(keys[3].clone(), Tag::Int(self.timer));
        tag.insert(keys[1].clone(), Tag::float(self.saturation));
        tag.insert(keys[2].clone(), Tag::float(self.exhaustion));
    }
}

/// Bedrock harmonization of the copied Horizon keys/defaults above.
/// Production Bedrock state carries hunger/saturation/exhaustion as
/// `f64` attributes (hunger may be fractional in a saved record) and
/// splits Java's single `foodTickTimer` into separate regen/starve/
/// peaceful timers, so the Bedrock form persists exactly these three
/// fields as `Double` tags under the Horizon key names and leaves any
/// `foodTickTimer` (or other player key) in the compound untouched.
/// This is the single owner of that mapping: `PlayerRecord::to_nbt` /
/// `from_nbt` in the root server's `src/persistence.rs` call these
/// instead of open-coding the three keys. (Not the root server's
/// `horizon_adapter::BedrockFood`, the tick-state struct of the same
/// name; this is only its persisted three-field projection.)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BedrockFood {
    pub hunger: f64,
    pub saturation: f64,
    pub exhaustion: f64,
}
impl Default for BedrockFood {
    fn default() -> Self {
        Self {
            hunger: 20.0,
            saturation: 5.0,
            exhaustion: 0.0,
        }
    }
}
/// The four food keys, encoded once. Speed: `get_str`
/// re-encodes its `&str` key into a thread-local UTF-16 buffer
/// (TLS access, a `RefCell` borrow and a byte-to-unit widening
/// pass) on every lookup, and `"key".into()` on write pays the
/// same widening on top of the key allocation the map insert
/// needs anyway. These cached keys are exactly the
/// `JavaString`s those spellings build, so lookups and inserts
/// address the identical entries -- near-miss keys (case or
/// whitespace variants) stay other entries, as before -- and
/// cloning one for an insert is a plain unit copy. Both forms
/// use them; the production Bedrock form addresses only the
/// first three and never touches the `foodTickTimer` key.
fn food_keys() -> &'static [JavaString; 4] {
    static KEYS: OnceLock<[JavaString; 4]> = OnceLock::new();
    KEYS.get_or_init(|| {
        [
            "foodLevel".into(),
            "foodSaturationLevel".into(),
            "foodExhaustionLevel".into(),
            "foodTickTimer".into(),
        ]
    })
}
/// Reads the three Bedrock fields: any numeric tag widens, a missing
/// or non-numeric value resets that field to its Horizon default, and
/// each result is clamped to its Bedrock attribute range
/// (hunger 0..=20, exhaustion 0..=40). Saturation is additionally
/// capped at the sanitized hunger level: vanilla saturation never
/// exceeds the food level (`eat_properties` caps it there and the
/// live exhaustion drain clamps `0..=hunger`), so clamping it only
/// to 20 restored phantom saturation (e.g. hunger 0 / saturation 20
/// from a corrupt or hand-edited record) that absorbed exhaustion
/// drains the player never earned. A numeric but non-finite value
/// follows the live Bedrock drain instead of the missing-field
/// default: non-finite hunger reads full (20) and non-finite
/// exhaustion reads 0, but non-finite saturation also reads 0 --
/// resetting it to the spawn default 5 granted phantom saturation
/// on relog that the live drain (which treats non-finite
/// saturation as 0) had never given the player.
pub fn read_bedrock_food(tag: &Compound) -> BedrockFood {
    let keys = food_keys();
    let field = |key: &JavaString, default: f64, non_finite: f64, max: f64| {
        match tag.get(key).and_then(Tag::as_f64) {
            Some(v) if v.is_finite() => v.clamp(0.0, max),
            Some(_) => non_finite.min(max),
            None => default.clamp(0.0, max),
        }
    };
    let hunger = field(&keys[0], 20.0, 20.0, 20.0);
    BedrockFood {
        hunger,
        saturation: field(&keys[1], 5.0, 0.0, hunger),
        exhaustion: field(&keys[2], 0.0, 0.0, 40.0),
    }
}
/// Writes the three Bedrock fields as `Double` tags, preserving every
/// other entry already in the player compound. Values are sanitized
/// with the same policy [`read_bedrock_food`] applies (non-finite
/// hunger -> 20, non-finite saturation/exhaustion -> 0, finite ->
/// clamped to the attribute range, and saturation capped at the
/// sanitized hunger level), so a
/// corrupt in-memory state can never be persisted as a NaN/infinity
/// tag that the next load would silently reset to a different value:
/// what is written is exactly what reads back.
pub fn write_bedrock_food(tag: &mut Compound, food: BedrockFood) {
    let field = |v: f64, default: f64, max: f64| {
        if v.is_finite() {
            v.clamp(0.0, max)
        } else {
            default.min(max)
        }
    };
    let keys = food_keys();
    let hunger = field(food.hunger, 20.0, 20.0);
    tag.insert(keys[0].clone(), Tag::double(hunger));
    tag.insert(
        keys[1].clone(),
        Tag::double(field(food.saturation, 0.0, hunger)),
    );
    tag.insert(
        keys[2].clone(),
        Tag::double(field(food.exhaustion, 0.0, 40.0)),
    );
}
#[cfg(test)]
mod tests {
    use {super::*, horizon_core::nbt::CompoundExt};
    fn get<'a>(tag: &'a Compound, key: &str) -> Option<&'a Tag> {
        tag.get_str(key)
    }
    #[test]
    fn bedrock_roundtrip_preserves_other_keys() {
        let mut tag = Compound::new();
        tag.insert("unrelated".into(), Tag::Int(42));
        tag.insert("foodTickTimer".into(), Tag::Int(7));
        let food = BedrockFood {
            hunger: 19.5,
            saturation: 3.25,
            exhaustion: 1.5,
        };
        write_bedrock_food(&mut tag, food);
        assert_eq!(get(&tag, "unrelated"), Some(&Tag::Int(42)));
        assert_eq!(get(&tag, "foodTickTimer"), Some(&Tag::Int(7)));
        assert_eq!(get(&tag, "foodLevel"), Some(&Tag::double(19.5)));
        assert_eq!(read_bedrock_food(&tag), food);
    }
    #[test]
    fn bedrock_read_defaults_and_clamps() {
        assert_eq!(
            read_bedrock_food(&Compound::new()),
            BedrockFood::default()
        );
        let mut tag = Compound::new();
        tag.insert("foodLevel".into(), Tag::Int(99));
        tag.insert("foodSaturationLevel".into(), Tag::string("full"));
        tag.insert(
            "foodExhaustionLevel".into(),
            Tag::Double(f64::INFINITY.to_bits()),
        );
        assert_eq!(
            read_bedrock_food(&tag),
            BedrockFood {
                hunger: 20.0,
                saturation: 5.0,
                exhaustion: 0.0,
            }
        );
        tag.insert("foodLevel".into(), Tag::Float((-1.9f32).to_bits()));
        tag.insert("foodExhaustionLevel".into(), Tag::Long(41));
        let food = read_bedrock_food(&tag);
        assert_eq!(food.hunger, 0.0);
        assert_eq!(food.exhaustion, 40.0);
    }
    #[test]
    fn horizon_form_roundtrips_all_four_fields() {
        let mut tag = Compound::new();
        tag.insert("unrelated".into(), Tag::Int(42));
        let mut food = FoodData {
            food: 13,
            saturation: 2.5,
            exhaustion: 0.25,
            timer: 79,
        };
        food.write_nbt(&mut tag);
        assert_eq!(get(&tag, "foodLevel"), Some(&Tag::Int(13)));
        assert_eq!(get(&tag, "foodTickTimer"), Some(&Tag::Int(79)));
        food = FoodData::default();
        food.read_nbt(&tag);
        assert_eq!(
            (food.food, food.saturation, food.exhaustion, food.timer),
            (13, 2.5, 0.25, 79)
        );
        assert_eq!(get(&tag, "unrelated"), Some(&Tag::Int(42)));
    }
    #[test]
    fn horizon_int_read_truncates_toward_zero_like_java() {
        let mut tag = Compound::new();
        tag.insert("foodLevel".into(), Tag::Double((-1.9f64).to_bits()));
        tag.insert(
            "foodTickTimer".into(),
            Tag::Float((-2.9f32).to_bits()),
        );
        let mut food = FoodData::default();
        food.read_nbt(&tag);
        assert_eq!((food.food, food.timer), (-1, -2));
    }
    #[test]
    fn bedrock_write_sanitizes_so_it_reads_back_identically() {
        let mut tag = Compound::new();
        write_bedrock_food(
            &mut tag,
            BedrockFood {
                hunger: f64::NAN,
                saturation: f64::INFINITY,
                exhaustion: -3.0,
            },
        );
        assert_eq!(
            read_bedrock_food(&tag),
            BedrockFood {
                hunger: 20.0,
                saturation: 0.0,
                exhaustion: 0.0,
            }
        );
        write_bedrock_food(
            &mut tag,
            BedrockFood {
                hunger: 25.0,
                saturation: 19.5,
                exhaustion: 99.0,
            },
        );
        assert_eq!(
            read_bedrock_food(&tag),
            BedrockFood {
                hunger: 20.0,
                saturation: 19.5,
                exhaustion: 40.0,
            }
        );
    }
    #[test]
    fn bedrock_read_widens_every_numeric_tag_and_defaults_per_field() {
        // The wired decoder must accept the integer/float spellings a
        // hand-edited or legacy compound can carry, and a corrupt
        // field resets only itself, never its neighbours.
        let mut tag = Compound::new();
        tag.insert("foodLevel".into(), Tag::Byte(17));
        tag.insert("foodSaturationLevel".into(), Tag::Float(f32::NAN.to_bits()));
        tag.insert("foodExhaustionLevel".into(), Tag::Short(3));
        assert_eq!(
            read_bedrock_food(&tag),
            BedrockFood {
                hunger: 17.0,
                saturation: 0.0,
                exhaustion: 3.0,
            }
        );
        tag.insert("foodLevel".into(), Tag::Int(-4));
        assert_eq!(read_bedrock_food(&tag).hunger, 0.0);
    }
    #[test]
    fn bedrock_write_folds_negative_zero_and_overwrites_stale_keys() {
        // Stale keys already in the compound (e.g. re-emitted from a
        // player's extra data) must lose to the live values, and
        // -0.0 persists as the positive zero the decoder returns.
        let mut tag = Compound::new();
        tag.insert("foodLevel".into(), Tag::Int(1));
        tag.insert("foodExhaustionLevel".into(), Tag::double(9.0));
        write_bedrock_food(
            &mut tag,
            BedrockFood {
                hunger: -0.0,
                saturation: -0.0,
                exhaustion: -0.0,
            },
        );
        for key in ["foodLevel", "foodSaturationLevel", "foodExhaustionLevel"] {
            assert_eq!(get(&tag, key), Some(&Tag::Double(0)), "{key}");
        }
        let read = read_bedrock_food(&tag);
        assert_eq!(read.hunger.to_bits(), 0.0f64.to_bits());
    }
    #[test]
    fn bedrock_saturation_never_exceeds_hunger() {
        // Vanilla saturation is capped at the food level; a corrupt
        // record (or corrupt in-memory state) must not restore or
        // persist phantom saturation above hunger.
        let mut tag = Compound::new();
        tag.insert("foodLevel".into(), Tag::double(4.0));
        tag.insert("foodSaturationLevel".into(), Tag::double(20.0));
        assert_eq!(read_bedrock_food(&tag).saturation, 4.0);
        // Missing saturation defaults to 5, still capped by hunger.
        tag.insert("foodLevel".into(), Tag::double(0.0));
        tag.insert("foodSaturationLevel".into(), Tag::string("full"));
        assert_eq!(read_bedrock_food(&tag).saturation, 0.0);
        write_bedrock_food(
            &mut tag,
            BedrockFood {
                hunger: 3.0,
                saturation: f64::INFINITY,
                exhaustion: 0.0,
            },
        );
        assert_eq!(get(&tag, "foodSaturationLevel"), Some(&Tag::double(0.0)));
        assert_eq!(read_bedrock_food(&tag).saturation, 0.0);
    }
    #[test]
    fn bedrock_non_finite_saturation_reads_zero_not_spawn_default() {
        // The live Bedrock drain treats non-finite saturation as
        // 0; resetting a stored/in-memory NaN or infinity to the
        // spawn default 5 (capped by hunger) granted phantom
        // saturation on relog. Missing/non-numeric saturation
        // still defaults to 5, and non-finite hunger/exhaustion
        // keep their live readings (full / 0).
        let mut tag = Compound::new();
        tag.insert("foodLevel".into(), Tag::double(17.0));
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            tag.insert("foodSaturationLevel".into(), Tag::Double(bad.to_bits()));
            assert_eq!(read_bedrock_food(&tag).saturation, 0.0, "{bad}");
            write_bedrock_food(
                &mut tag,
                BedrockFood {
                    hunger: 17.0,
                    saturation: bad,
                    exhaustion: bad,
                },
            );
            assert_eq!(get(&tag, "foodSaturationLevel"), Some(&Tag::double(0.0)));
            assert_eq!(read_bedrock_food(&tag).saturation, 0.0, "{bad}");
            assert_eq!(read_bedrock_food(&tag).exhaustion, 0.0, "{bad}");
        }
        tag.insert("foodSaturationLevel".into(), Tag::string("full"));
        assert_eq!(read_bedrock_food(&tag).saturation, 5.0);
        tag.insert("foodLevel".into(), Tag::Double(f64::NAN.to_bits()));
        assert_eq!(read_bedrock_food(&tag).hunger, 20.0);
    }
    #[test]
    fn horizon_float_read_folds_negative_zero_like_write() {
        // A stored -0.0 (either float spelling) must load as the
        // +0.0 `write_nbt` persists, not sign-flipped zero; a
        // nonzero negative still loads unclamped, as documented.
        let mut tag = Compound::new();
        tag.insert(
            "foodSaturationLevel".into(),
            Tag::Float((-0.0f32).to_bits()),
        );
        tag.insert(
            "foodExhaustionLevel".into(),
            Tag::Double((-0.0f64).to_bits()),
        );
        let mut food = FoodData::default();
        food.read_nbt(&tag);
        assert_eq!(food.saturation.to_bits(), 0.0f32.to_bits());
        assert_eq!(food.exhaustion.to_bits(), 0.0f32.to_bits());
        tag.insert("foodSaturationLevel".into(), Tag::float(-1.5));
        food.read_nbt(&tag);
        assert_eq!(food.saturation, -1.5);
    }
    #[test]
    fn horizon_long_wraps_like_java_int_value() {
        let mut tag = Compound::new();
        tag.insert("foodLevel".into(), Tag::Long(0x1_0000_0005));
        let mut food = FoodData::default();
        food.read_nbt(&tag);
        assert_eq!(food.food, 5);
    }
    #[test]
    fn bedrock_keys_match_exactly_not_near_misses() {
        // The cached Bedrock keys must address exactly the three
        // Horizon spellings: case/whitespace near-misses a
        // hand-edited compound can carry are other entries --
        // they neither feed the decoder (defaults apply) nor are
        // overwritten by the encoder, which writes the exact
        // keys beside them, and a second read over the now
        // populated compound still returns the written values.
        let mut tag = Compound::new();
        tag.insert("foodlevel".into(), Tag::double(1.0));
        tag.insert("foodLevel ".into(), Tag::double(2.0));
        tag.insert("foodSaturationlevel".into(), Tag::double(3.0));
        tag.insert("foodExhaustionLevel\t".into(), Tag::double(4.0));
        assert_eq!(read_bedrock_food(&tag), BedrockFood::default());
        let food = BedrockFood {
            hunger: 10.0,
            saturation: 2.0,
            exhaustion: 1.0,
        };
        write_bedrock_food(&mut tag, food);
        assert_eq!(get(&tag, "foodlevel"), Some(&Tag::double(1.0)));
        assert_eq!(get(&tag, "foodLevel "), Some(&Tag::double(2.0)));
        assert_eq!(get(&tag, "foodSaturationlevel"), Some(&Tag::double(3.0)));
        assert_eq!(get(&tag, "foodExhaustionLevel\t"), Some(&Tag::double(4.0)));
        assert_eq!(read_bedrock_food(&tag), food);
        assert_eq!(read_bedrock_food(&tag), food);
    }
    #[test]
    fn horizon_keys_match_exactly_not_near_misses() {
        // The cached keys the Horizon form now shares with the
        // Bedrock form must address exactly the four Horizon
        // spellings, timer included: case/whitespace near-misses
        // neither feed the decoder (defaults apply) nor are
        // overwritten by the encoder, which writes the exact
        // keys beside them and reads its own values back.
        let mut tag = Compound::new();
        tag.insert("foodlevel".into(), Tag::Int(1));
        tag.insert("foodTickTimer ".into(), Tag::Int(2));
        tag.insert("foodSaturationlevel".into(), Tag::float(3.0));
        tag.insert("foodExhaustionLevel\t".into(), Tag::float(4.0));
        let mut food = FoodData {
            food: 13,
            saturation: 2.5,
            exhaustion: 0.25,
            timer: 79,
        };
        food.read_nbt(&tag);
        assert_eq!(
            (food.food, food.saturation, food.exhaustion, food.timer),
            (20, 5.0, 0.0, 0)
        );
        food = FoodData {
            food: 13,
            saturation: 2.5,
            exhaustion: 0.25,
            timer: 79,
        };
        food.write_nbt(&mut tag);
        assert_eq!(get(&tag, "foodlevel"), Some(&Tag::Int(1)));
        assert_eq!(get(&tag, "foodTickTimer "), Some(&Tag::Int(2)));
        assert_eq!(get(&tag, "foodSaturationlevel"), Some(&Tag::float(3.0)));
        assert_eq!(
            get(&tag, "foodExhaustionLevel\t"),
            Some(&Tag::float(4.0))
        );
        food = FoodData::default();
        food.read_nbt(&tag);
        assert_eq!(
            (food.food, food.saturation, food.exhaustion, food.timer),
            (13, 2.5, 0.25, 79)
        );
    }
}
