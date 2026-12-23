//! Player-specific hunger guards and virtual/direct state access distinctions.
//!
//! The generic guards are Horizon's `Player` food checks over a
//! [`PlayerFoodWorld`] binding (live caller: `horizon_adapter`'s
//! `BedrockFood` over stored `FoodData`); the `bedrock_*` entry
//! points project the live server's plain f32 hunger/exhaustion
//! state directly, pinned against the same guards by the
//! cross-path tests below (live callers: `gameplay` and
//! `items`). Gamemode/death/spectator gates stay with those
//! Bedrock callers; this module owns only the hunger projection
//! and the guard logic, so no caller rebuilds it by hand.
use crate::food::FoodData;
pub trait PlayerFoodWorld {
    type Error;
    /// Reads the abilities field directly, not the virtual getAbilities method.
    fn invulnerable_direct(&self) -> bool;
    fn level_is_client(&mut self) -> Result<bool, Self::Error>;
    fn add_exhaustion_direct(&mut self, value: f32) -> Result<(), Self::Error>;
    /// Gated-charge hook: `cause_exhaustion` charges nothing for
    /// an invulnerable or client-side player, but a binding over
    /// stored state still invariant-clamps that state here, the
    /// same normalization `bedrock_exhaustion_after` applies on
    /// its gated path. Default is Horizon's plain no-op, so
    /// specialized implementations keep the exact guard.
    fn normalize_exhaustion_direct(&mut self) -> Result<(), Self::Error> {
        Ok(())
    }
    fn needs_food_direct(&mut self) -> Result<bool, Self::Error>;
    fn enough_food_virtual(&mut self) -> Result<bool, Self::Error>;
    fn may_fly_virtual(&mut self) -> Result<bool, Self::Error>;
}
pub fn cause_exhaustion<W: PlayerFoodWorld>(world: &mut W, value: f32) -> Result<(), W::Error> {
    if !world.invulnerable_direct() && !world.level_is_client()? {
        world.add_exhaustion_direct(value)?;
    } else {
        // Gated (invulnerable/client) charges nothing, but must
        // not let a corrupt stored exhaustion survive untouched
        // through the adapter's stored binding: raw, 99/NaN/-5
        // handed back here mass-drained or never drained once
        // survival resumed, the hole `bedrock_exhaustion_after`
        // already closes on its gated path. Identical for every
        // valid state (no accrual either way).
        world.normalize_exhaustion_direct()?;
    }
    Ok(())
}
pub fn can_eat<W: PlayerFoodWorld>(world: &mut W, always_edible: bool) -> Result<bool, W::Error> {
    Ok(world.invulnerable_direct() || always_edible || world.needs_food_direct()?)
}
pub fn enough_food_for_manoeuvres<W: PlayerFoodWorld>(world: &mut W) -> Result<bool, W::Error> {
    Ok(world.enough_food_virtual()? || world.may_fly_virtual()?)
}
/// Invariant-clamp a stored exhaustion: finite clamps to
/// 0..=40 (`+ 0.0` canonicalizing a stored -0.0 to +0.0),
/// non-finite reads 0 — never the 40 cap a raw clamp of
/// +inf would give, so a corrupt restore cannot mass-drain
/// once survival resumes.
#[inline]
fn normalized_exhaustion(stored: f32) -> f32 {
    if stored.is_finite() {
        stored.clamp(0.0, 40.0) + 0.0
    } else {
        0.0
    }
}
/// Stored exhaustion after a Bedrock charge: only a positive
/// amount accrues (non-positive/NaN charges nothing, never
/// reduces or wipes), the stored value is normalized on
/// every path, and the sum caps at 40. Single pass — the
/// stored binding formerly reset non-finite state and then
/// routed through `FoodData::add_exhaustion`, paying its
/// stored-NaN check, a second clamp of the already-normalized
/// value, and a charge-NaN check per call. The charge sum
/// needs only `min(40.0)`, not a full clamp: `current` is
/// already 0..=40 (+0.0-canonical) and `amount > 0.0`, so the
/// sum is > 0.0 (never a -0.0) and an infinite amount caps
/// at 40. Bit-identical for every stored value and amount;
/// the cross-path test below pins the two production routes
/// (this helper via the stored binding, and the plain-state
/// entry point) against each other.
#[inline]
fn exhaustion_after_charge(stored: f32, amount: f32) -> f32 {
    let current = normalized_exhaustion(stored);
    if amount > 0.0 {
        (current + amount).min(40.0)
    } else {
        current
    }
}
/// Binding for ordinary stored player state. Specialized entity implementations
/// can supply their own virtual food/ability lookups through PlayerFoodWorld.
pub struct StoredPlayerFood<'a> {
    food: &'a mut FoodData,
    invulnerable: bool,
    client_side: bool,
    may_fly: bool,
}
impl<'a> StoredPlayerFood<'a> {
    /// Server-side binding: the Bedrock server is never the client
    /// level, so `level_is_client` is always false here.
    pub fn server(food: &'a mut FoodData, invulnerable: bool, may_fly: bool) -> Self {
        Self {
            food,
            invulnerable,
            client_side: false,
            may_fly,
        }
    }
    /// Invariant-clamp stored exhaustion the way
    /// `bedrock_exhaustion_after` and the live drain/charge
    /// plans do (see `normalized_exhaustion`).
    fn normalize_stored_exhaustion(&mut self) {
        self.food.exhaustion = normalized_exhaustion(self.food.exhaustion);
    }
}
impl PlayerFoodWorld for StoredPlayerFood<'_> {
    type Error = std::convert::Infallible;
    fn invulnerable_direct(&self) -> bool {
        self.invulnerable
    }
    fn level_is_client(&mut self) -> Result<bool, Self::Error> {
        Ok(self.client_side)
    }
    fn add_exhaustion_direct(&mut self, value: f32) -> Result<(), Self::Error> {
        // Charges only, the same gate `bedrock_exhaustion_after`
        // applies (the adapter's `BedrockFood` routes through
        // here without its own gate); the shared single-pass
        // helper also normalizes a corrupt restore on the
        // gated no-op path.
        self.food.exhaustion = exhaustion_after_charge(self.food.exhaustion, value);
        Ok(())
    }
    fn normalize_exhaustion_direct(&mut self) -> Result<(), Self::Error> {
        self.normalize_stored_exhaustion();
        Ok(())
    }
    fn needs_food_direct(&mut self) -> Result<bool, Self::Error> {
        Ok(self.food.needs_food())
    }
    fn enough_food_virtual(&mut self) -> Result<bool, Self::Error> {
        Ok(self.food.has_enough_food())
    }
    fn may_fly_virtual(&mut self) -> Result<bool, Self::Error> {
        Ok(self.may_fly)
    }
}

/// Bedrock plain-state entry points. The live server stores hunger
/// as an f32 of integer points and exhaustion as a bare f32, not a
/// `FoodData`; these own that projection (truncate + clamp hunger
/// to 0..=20, exactly the invariant the live callers applied), so
/// no caller rebuilds a throwaway `FoodData`/`StoredPlayerFood`
/// by hand. Non-finite hunger reads as full (20), the
/// drain/vitals-plan invariant that writes hunger back to player
/// state: the bare cast read NaN and -inf as 0, so a corrupt
/// restore could eat (consuming the item) and could not sprint
/// in the same tick the drain plan healed hunger to 20.
/// Identical for every finite state.
///
/// Test-only oracle for that projection: the entry points below
/// evaluate the guards directly on the plain f32 instead of
/// building this throwaway `FoodData` per call, and the
/// cross-path test pins them against the stored binding built
/// from it over corrupt/boundary hunger.
#[cfg(test)]
fn bedrock_food(hunger: f32) -> FoodData {
    FoodData {
        food: if hunger.is_finite() {
            (hunger as i32).clamp(0, 20)
        } else {
            20
        },
        ..Default::default()
    }
}
/// Horizon's `can_eat`: invulnerable (creative) or always-edible
/// bypasses the hunger<20 requirement. Mode/death/spectator gates
/// stay with the Bedrock caller.
pub fn bedrock_can_eat(hunger: f32, always_edible: bool, invulnerable: bool) -> bool {
    // Direct form of the guard over the projection above, no
    // throwaway `FoodData` per call: finite hunger truncates +
    // clamps to a level < 20 exactly when `hunger < 20.0`
    // (19.9 -> 19 eats, 20.0/99.0 -> 20 does not, negatives
    // clamp to 0 and eat), and non-finite hunger reads full,
    // so it never needs food. The bypasses short-circuit
    // first, as `can_eat`'s `||` chain already did.
    invulnerable || always_edible || (hunger.is_finite() && hunger < 20.0)
}
/// Exhaustion after charging `amount` with Horizon's
/// `cause_exhaustion` semantics (invulnerable gains none,
/// cap 40; the adapter's stored binding still runs the
/// copied guard itself).
/// Non-positive or NaN amounts charge nothing: Bedrock callers
/// only ever charge, and Horizon's `add_exhaustion` would
/// otherwise poison the value with NaN. The stored value is
/// invariant-clamped first (finite 0..=40, non-finite reads 0,
/// the drain/charge-plan invariant) on every path, gated and
/// no-op included: callers assign the result straight back to
/// player state, so a corrupt restore must not survive a
/// creative (invulnerable) charge or a zero amount and then
/// mass-drain / never drain once survival resumes. A stored
/// -0.0 likewise reads as +0.0 on every path (the drain plan
/// zeroes sub-1e-6 residue and food storage canonicalizes
/// -0.0 on persist), never handed back sign-flipped to state.
/// Identical for every valid state.
pub fn bedrock_exhaustion_after(current: f32, amount: f32, invulnerable: bool) -> f32 {
    // Invulnerable charges nothing but still normalizes;
    // otherwise the shared single-pass charge helper (no
    // throwaway `FoodData` binding per call).
    if invulnerable {
        normalized_exhaustion(current)
    } else {
        exhaustion_after_charge(current, amount)
    }
}
/// Horizon's `enough_food_for_manoeuvres`: hunger > 6, or the
/// may-fly ability (not currently flying).
pub fn bedrock_enough_food_for_manoeuvres(hunger: f32, may_fly: bool) -> bool {
    // Direct form of the guard over the projection above, no
    // throwaway `FoodData` per call: non-finite hunger reads
    // full (20 > 6, manoeuvres open), and finite hunger is
    // past the threshold exactly when `hunger > 6.0` — the
    // fractional band (6, 7) included, which flooring to the
    // integer level 6 used to close and the old path lifted
    // back to 7. Identical for every integer state; `may_fly`
    // short-circuits first (the stored binding's lookups are
    // side-effect-free, so the result is unchanged).
    may_fly || !hunger.is_finite() || hunger > 6.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bedrock_can_eat_guards() {
        assert!(bedrock_can_eat(19.9, false, false));
        assert!(!bedrock_can_eat(20.0, false, false));
        assert!(bedrock_can_eat(20.0, true, false));
        assert!(bedrock_can_eat(20.0, false, true));
        // Corrupt hunger clamps into the vanilla range, never a
        // third state: above 20 reads full, below 0 reads hungry.
        assert!(!bedrock_can_eat(99.0, false, false));
        assert!(bedrock_can_eat(-3.0, false, false));
        // Non-finite hunger reads full (drain/vitals invariant),
        // never hungry: no eating a corrupt restore back to a
        // low bar, always-edible/invulnerable still bypass.
        assert!(!bedrock_can_eat(f32::NAN, false, false));
        assert!(!bedrock_can_eat(f32::NEG_INFINITY, false, false));
        assert!(!bedrock_can_eat(f32::INFINITY, false, false));
        assert!(bedrock_can_eat(f32::NAN, true, false));
    }

    #[test]
    fn bedrock_exhaustion_after_caps_and_gates() {
        assert_eq!(bedrock_exhaustion_after(1.0, 2.5, false), 3.5);
        assert_eq!(bedrock_exhaustion_after(39.0, 5.0, false), 40.0);
        assert_eq!(bedrock_exhaustion_after(1.0, 2.5, true), 1.0);
        assert_eq!(bedrock_exhaustion_after(1.0, 0.0, false), 1.0);
        assert_eq!(bedrock_exhaustion_after(1.0, -2.0, false), 1.0);
        assert_eq!(bedrock_exhaustion_after(1.0, f32::NAN, false), 1.0);
        // Corrupt stored exhaustion is invariant-clamped even
        // when nothing is charged (invulnerable / no-op amount),
        // never handed back to player state untouched.
        assert_eq!(bedrock_exhaustion_after(99.0, 1.0, true), 40.0);
        assert_eq!(bedrock_exhaustion_after(f32::INFINITY, 0.0, false), 0.0);
        assert_eq!(bedrock_exhaustion_after(f32::NAN, 0.0, false), 0.0);
        assert_eq!(bedrock_exhaustion_after(-5.0, -1.0, false), 0.0);
        assert_eq!(bedrock_exhaustion_after(f32::NAN, 2.5, false), 2.5);
        // A stored -0.0 reads as +0.0 even when nothing is
        // charged (invulnerable / no-op amount), never handed
        // back sign-flipped to player state.
        assert_eq!(
            bedrock_exhaustion_after(-0.0, 1.0, true).to_bits(),
            0.0f32.to_bits()
        );
        assert_eq!(
            bedrock_exhaustion_after(-0.0, 0.0, false).to_bits(),
            0.0f32.to_bits()
        );
        // Invulnerable returns the normalized stored value
        // directly: non-finite still reads 0 (never the 40
        // cap a raw clamp of +inf would give) and even an
        // infinite amount accrues nothing, while survival
        // caps an infinite charge at 40.
        assert_eq!(bedrock_exhaustion_after(f32::INFINITY, 2.5, true), 0.0);
        assert_eq!(bedrock_exhaustion_after(f32::NAN, 2.5, true), 0.0);
        assert_eq!(bedrock_exhaustion_after(5.0, f32::INFINITY, true), 5.0);
        assert_eq!(bedrock_exhaustion_after(5.0, f32::INFINITY, false), 40.0);
    }

    #[test]
    fn bedrock_enough_food_boundary_and_flight() {
        assert!(!bedrock_enough_food_for_manoeuvres(6.0, false));
        assert!(bedrock_enough_food_for_manoeuvres(7.0, false));
        assert!(bedrock_enough_food_for_manoeuvres(6.0, true));
        assert!(bedrock_enough_food_for_manoeuvres(99.0, false));
        // Fractional hunger past the >6 threshold stays open:
        // flooring it to 6 must not close manoeuvres, and a
        // fractional level at or below 6 stays closed.
        assert!(bedrock_enough_food_for_manoeuvres(6.5, false));
        assert!(!bedrock_enough_food_for_manoeuvres(5.9, false));
        // Non-finite hunger reads full, so manoeuvres stay open.
        assert!(bedrock_enough_food_for_manoeuvres(f32::NAN, false));
        assert!(bedrock_enough_food_for_manoeuvres(f32::NEG_INFINITY, false));
    }

    #[test]
    fn stored_binding_never_reduces_exhaustion() {
        // Non-positive / NaN amounts charge nothing through
        // the stored binding (adapter path), never reduce or
        // wipe exhaustion; the stored value is still
        // invariant-clamped on the no-op path.
        for amount in [-2.0, f32::NEG_INFINITY, f32::NAN, 0.0] {
            let mut food = FoodData {
                exhaustion: 5.0,
                ..Default::default()
            };
            let mut stored = StoredPlayerFood::server(&mut food, false, false);
            cause_exhaustion(&mut stored, amount).unwrap();
            assert_eq!(food.exhaustion, 5.0);
        }
        let mut food = FoodData {
            exhaustion: 99.0,
            ..Default::default()
        };
        let mut stored = StoredPlayerFood::server(&mut food, false, false);
        cause_exhaustion(&mut stored, -1.0).unwrap();
        assert_eq!(food.exhaustion, 40.0);
        // Positive amounts still charge through the binding.
        let mut food = FoodData {
            exhaustion: 5.0,
            ..Default::default()
        };
        let mut stored = StoredPlayerFood::server(&mut food, false, false);
        cause_exhaustion(&mut stored, 2.5).unwrap();
        assert_eq!(food.exhaustion, 7.5);
        // A stored +inf reads 0 before the charge lands, the
        // same normalization `bedrock_exhaustion_after`
        // applies, never clamp-reading as the 40 cap.
        let mut food = FoodData {
            exhaustion: f32::INFINITY,
            ..Default::default()
        };
        let mut stored = StoredPlayerFood::server(&mut food, false, false);
        cause_exhaustion(&mut stored, 2.5).unwrap();
        assert_eq!(food.exhaustion, 2.5);
        assert_eq!(
            food.exhaustion,
            bedrock_exhaustion_after(f32::INFINITY, 2.5, false)
        );
        // Single-pass charge keeps the non-finite reset: a
        // stored +inf/NaN/-inf with a gated (non-positive)
        // amount reads 0, never clamp-reading +inf as the
        // 40 cap `FoodData::add_exhaustion` alone would give.
        for stored in [f32::INFINITY, f32::NAN, f32::NEG_INFINITY] {
            let mut food = FoodData {
                exhaustion: stored,
                ..Default::default()
            };
            let mut binding = StoredPlayerFood::server(&mut food, false, false);
            cause_exhaustion(&mut binding, -1.0).unwrap();
            assert_eq!(food.exhaustion, 0.0);
        }
        // An infinite charge caps at 40 from any finite
        // stored value, corrupt-high included.
        for stored in [5.0, 99.0] {
            let mut food = FoodData {
                exhaustion: stored,
                ..Default::default()
            };
            let mut binding = StoredPlayerFood::server(&mut food, false, false);
            cause_exhaustion(&mut binding, f32::INFINITY).unwrap();
            assert_eq!(food.exhaustion, 40.0);
        }
        // Single-pass charge pins: a stored -0.0 with a gated
        // amount canonicalizes to +0.0 through the survival
        // binding too (not only the invulnerable normalize
        // path), and a subnormal positive charge survives
        // the `min(40.0)` cap bit-for-bit instead of being
        // clamped or rounded away.
        let mut food = FoodData {
            exhaustion: -0.0,
            ..Default::default()
        };
        let mut binding = StoredPlayerFood::server(&mut food, false, false);
        cause_exhaustion(&mut binding, 0.0).unwrap();
        assert_eq!(food.exhaustion.to_bits(), 0.0f32.to_bits());
        let mut food = FoodData {
            exhaustion: 0.0,
            ..Default::default()
        };
        let mut binding = StoredPlayerFood::server(&mut food, false, false);
        cause_exhaustion(&mut binding, f32::from_bits(1)).unwrap();
        assert_eq!(food.exhaustion.to_bits(), 1);
    }

    #[test]
    fn gated_charge_still_normalizes_stored_exhaustion() {
        // Invulnerable (creative) charges accrue nothing, but a
        // corrupt stored exhaustion must not survive the gated
        // charge untouched through the stored binding, exactly
        // as `bedrock_exhaustion_after` normalizes its gated
        // path; valid state is unchanged.
        // Non-finite reads 0, as on the plain-state path: a
        // stored +inf must not clamp-read as 40 here and then
        // mass-drain once survival resumes.
        for (stored, expected) in [
            (99.0, 40.0),
            (f32::NAN, 0.0),
            (f32::INFINITY, 0.0),
            (f32::NEG_INFINITY, 0.0),
            (-5.0, 0.0),
            (5.0, 5.0),
        ] {
            let mut food = FoodData {
                exhaustion: stored,
                ..Default::default()
            };
            let mut binding = StoredPlayerFood::server(&mut food, true, false);
            cause_exhaustion(&mut binding, 2.5).unwrap();
            assert_eq!(food.exhaustion, expected);
        }
        let mut food = FoodData {
            exhaustion: -0.0,
            ..Default::default()
        };
        let mut binding = StoredPlayerFood::server(&mut food, true, false);
        cause_exhaustion(&mut binding, 2.5).unwrap();
        assert_eq!(food.exhaustion.to_bits(), 0.0f32.to_bits());
        // Client-side gate normalizes the same way, no accrual.
        let mut food = FoodData {
            exhaustion: 99.0,
            ..Default::default()
        };
        let mut binding = StoredPlayerFood {
            food: &mut food,
            invulnerable: false,
            client_side: true,
            may_fly: false,
        };
        cause_exhaustion(&mut binding, 2.5).unwrap();
        assert_eq!(food.exhaustion, 40.0);
    }

    #[test]
    fn plain_state_and_stored_binding_agree_bit_for_bit() {
        // Regression for the direct charge/normalize paths
        // above: gameplay's plain-state entry point and the
        // adapter's stored binding are two production routes
        // to the same Horizon charge, so they must agree
        // bit-for-bit (signed zero included) over corrupt and
        // boundary state, gated and charging alike.
        let currents = [
            -0.0,
            0.0,
            f32::from_bits(1),
            2.5,
            39.0,
            40.0,
            99.0,
            -5.0,
            f32::NAN,
            f32::INFINITY,
            f32::NEG_INFINITY,
        ];
        let amounts = [
            -0.0,
            0.0,
            f32::from_bits(1),
            2.5,
            40.0,
            -1.0,
            f32::NAN,
            f32::INFINITY,
            f32::NEG_INFINITY,
        ];
        for invulnerable in [false, true] {
            for current in currents {
                for amount in amounts {
                    let plain =
                        bedrock_exhaustion_after(current, amount, invulnerable);
                    let mut food = FoodData {
                        exhaustion: current,
                        ..Default::default()
                    };
                    let mut binding =
                        StoredPlayerFood::server(&mut food, invulnerable, false);
                    cause_exhaustion(&mut binding, amount).unwrap();
                    assert_eq!(
                        plain.to_bits(),
                        food.exhaustion.to_bits(),
                        "current={current} amount={amount} invulnerable={invulnerable}"
                    );
                }
            }
        }
    }

    #[test]
    fn plain_state_hunger_guards_agree_with_stored_binding() {
        // Regression for the direct hunger guards above: the
        // plain-state entry points and the stored binding over
        // the projected `FoodData` are two production routes to
        // the same Horizon checks, so they must agree over
        // corrupt and boundary hunger, bypasses included. The
        // manoeuvres oracle keeps the old (6, 7) band lift the
        // direct `hunger > 6.0` form subsumes.
        let hungers = [
            f32::NEG_INFINITY,
            -99.0,
            -3.0,
            -0.5,
            -0.0,
            0.0,
            5.9,
            6.0,
            6.5,
            6.999,
            7.0,
            19.9,
            19.999,
            20.0,
            20.1,
            99.0,
            f32::NAN,
            f32::INFINITY,
        ];
        for hunger in hungers {
            for always_edible in [false, true] {
                for invulnerable in [false, true] {
                    let mut food = bedrock_food(hunger);
                    let mut binding =
                        StoredPlayerFood::server(&mut food, invulnerable, false);
                    assert_eq!(
                        bedrock_can_eat(hunger, always_edible, invulnerable),
                        can_eat(&mut binding, always_edible).unwrap(),
                        "can_eat hunger={hunger} always_edible={always_edible} \
                         invulnerable={invulnerable}"
                    );
                }
            }
            for may_fly in [false, true] {
                let mut food = bedrock_food(hunger);
                if hunger.is_finite() && hunger > 6.0 && food.food < 7 {
                    food.food = 7;
                }
                let mut binding = StoredPlayerFood::server(&mut food, false, may_fly);
                assert_eq!(
                    bedrock_enough_food_for_manoeuvres(hunger, may_fly),
                    enough_food_for_manoeuvres(&mut binding).unwrap(),
                    "manoeuvres hunger={hunger} may_fly={may_fly}"
                );
            }
        }
    }

    #[test]
    fn client_side_never_accrues_exhaustion() {
        let mut food = FoodData::default();
        let mut stored = StoredPlayerFood {
            food: &mut food,
            invulnerable: false,
            client_side: true,
            may_fly: false,
        };
        cause_exhaustion(&mut stored, 5.0).unwrap();
        assert_eq!(food.exhaustion, 0.0);
    }
}
