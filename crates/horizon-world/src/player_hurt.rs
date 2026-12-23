//! Player difficulty/ability gates and server PvP dispatch before living hurt.
//!
//! Bedrock harmonization: mob/projectile/explosion amounts reach the
//! Bedrock damage path already scaled by Bedrock's difficulty tables,
//! so the generic difficulty scaling below is not re-applied there
//! (that would scale twice). The server PvP gate is live through
//! [`bedrock_pvp_allows`] for direct player hits and
//! [`bedrock_abstract_arrow_pvp_allows`] for player-owned arrows and
//! thrown tridents; reach/gamemode validation stays with the caller.
use crate::{
    food::Difficulty,
    living_hurt::{self, HurtState, HurtWorld, PendingHurt},
};
pub trait PlayerHurtWorld: HurtWorld {
    fn ability_invulnerable(&self) -> bool;
    fn bypasses_invulnerability(
        &mut self,
        s: &mut HurtState<Self::Source>,
    ) -> Result<bool, Self::Error>;
    fn remove_shoulders(&mut self, s: &mut HurtState<Self::Source>) -> Result<(), Self::Error>;
    fn scales_with_difficulty(
        &mut self,
        s: &mut HurtState<Self::Source>,
    ) -> Result<bool, Self::Error>;
    fn difficulty(&mut self, s: &mut HurtState<Self::Source>) -> Result<Difficulty, Self::Error>;
    /// Horizon's zero-damage weapon exception: the source's weapon
    /// item is present and in
    /// `ItemTags.KNOCKS_BACK_PLAYERS_EVEN_WITH_ZERO_DAMAGE`, so a
    /// hit scaled/dealt to exactly 0 still reaches living hurt for
    /// its knockback instead of being refused. Only queried when
    /// the (possibly difficulty-scaled) damage is exactly 0, as in
    /// Horizon. Defaults to no such weapon, preserving existing
    /// implementors until their weapon source is wired.
    fn weapon_knocks_back_even_with_zero_damage(
        &mut self,
        _s: &mut HurtState<Self::Source>,
    ) -> Result<bool, Self::Error> {
        Ok(false)
    }
}
fn min(a: f32, b: f32) -> f32 {
    if a.is_nan() || b.is_nan() {
        f32::NAN
    } else if a == 0.0 && b == 0.0 {
        f32::from_bits(a.to_bits() | b.to_bits())
    } else {
        a.min(b)
    }
}
pub fn player_hurt_server<W: PlayerHurtWorld>(
    s: &mut HurtState<W::Source>,
    w: &mut W,
    damage: f32,
) -> Result<bool, W::Error> {
    let hit = player_hurt_until_helmet(s, w, damage)?;
    living_hurt::hurt_from_helmet(s, w, hit)
}
/// [`player_hurt_server`] up to `hurtHelmet`; none for a hit refused on the way.
pub fn player_hurt_until_helmet<W: PlayerHurtWorld>(
    s: &mut HurtState<W::Source>,
    w: &mut W,
    mut damage: f32,
) -> Result<Option<PendingHurt<W::UseItem>>, W::Error> {
    if w.invulnerable(s)? {
        return Ok(None);
    }
    if w.ability_invulnerable() && !w.bypasses_invulnerability(s)? {
        return Ok(None);
    }
    s.no_action_time = 0;
    if w.dead_or_dying(s)? {
        return Ok(None);
    }
    w.remove_shoulders(s)?;
    if w.scales_with_difficulty(s)? {
        damage = scale_damage_for_difficulty(damage, || w.difficulty(s))?;
    }
    if damage == 0.0 && !w.weapon_knocks_back_even_with_zero_damage(s)? {
        return Ok(None);
    }
    living_hurt::hurt_until_helmet(s, w, damage)
}
/// Horizon's difficulty scaling, preserving its three difficulty
/// queries in order (peaceful, then easy, then hard).
fn scale_damage_for_difficulty<E>(
    mut damage: f32,
    mut difficulty: impl FnMut() -> Result<Difficulty, E>,
) -> Result<f32, E> {
    if difficulty()? == Difficulty::Peaceful {
        damage = 0.0;
    }
    if difficulty()? == Difficulty::Easy {
        damage = min(damage / 2.0 + 1.0, damage);
    }
    if difficulty()? == Difficulty::Hard {
        damage = damage * 3.0 / 2.0;
    }
    Ok(damage)
}
#[derive(Clone, Copy, Debug)]
pub enum CausingEntity<P, A> {
    Other,
    Player(P),
    Arrow(A),
}
pub trait ServerPlayerHurtWorld: PlayerHurtWorld {
    type Player: Copy;
    type Arrow: Copy;
    fn causing_entity(
        &mut self,
        s: &mut HurtState<Self::Source>,
    ) -> Result<CausingEntity<Self::Player, Self::Arrow>, Self::Error>;
    fn arrow_player_owner(
        &mut self,
        s: &mut HurtState<Self::Source>,
        arrow: Self::Arrow,
    ) -> Result<Option<Self::Player>, Self::Error>;
    fn can_harm_player(
        &mut self,
        s: &mut HurtState<Self::Source>,
        player: Self::Player,
    ) -> Result<bool, Self::Error>;
}
pub fn server_player_hurt_server<W: ServerPlayerHurtWorld>(
    s: &mut HurtState<W::Source>,
    w: &mut W,
    damage: f32,
) -> Result<bool, W::Error> {
    let hit = server_player_hurt_until_helmet(s, w, damage)?;
    living_hurt::hurt_from_helmet(s, w, hit)
}
/// [`server_player_hurt_server`] up to `hurtHelmet`; none for a hit refused on the way.
pub fn server_player_hurt_until_helmet<W: ServerPlayerHurtWorld>(
    s: &mut HurtState<W::Source>,
    w: &mut W,
    damage: f32,
) -> Result<Option<PendingHurt<W::UseItem>>, W::Error> {
    if w.invulnerable(s)? {
        return Ok(None);
    }
    let (causing_player, arrow_owner_player, can_harm) =
        match w.causing_entity(s)? {
            CausingEntity::Player(p) => {
                (true, false, w.can_harm_player(s, p)?)
            }
            CausingEntity::Arrow(a) => match w.arrow_player_owner(s, a)? {
                Some(p) => (false, true, w.can_harm_player(s, p)?),
                None => (false, false, false),
            },
            CausingEntity::Other => (false, false, false),
        };
    if !pvp_decision(causing_player, arrow_owner_player, can_harm) {
        return Ok(None);
    }
    player_hurt_until_helmet(s, w, damage)
}

/// The `ServerPlayer.hurtServer` PvP decision, once the causing
/// entity is resolved: a causing player, or an arrow whose owner is
/// a player, must pass `can_harm_player`; every other causing
/// entity passes this gate.
fn pvp_decision(
    causing_player: bool,
    arrow_owner_player: bool,
    can_harm_player: bool,
) -> bool {
    !(causing_player || arrow_owner_player) || can_harm_player
}
/// Bedrock plain-data form of the PvP dispatch above. Bedrock has no
/// scoreboard-team friendly-fire rule in this path, so
/// `can_harm_player` is exactly the effective PvP toggle (config and
/// the `pvp` gamerule, resolved by the caller). `causing_player` is
/// a direct player hit; `arrow_owner_player` is an `AbstractArrow`
/// owned by a player (including the victim themself, as in Horizon).
pub fn bedrock_pvp_allows(
    causing_player: bool,
    arrow_owner_player: bool,
    pvp_enabled: bool,
) -> bool {
    pvp_decision(causing_player, arrow_owner_player, pvp_enabled)
}
/// Bedrock projectile form of the `AbstractArrow` branch above.
/// Horizon's `AbstractArrow` covers arrows, spectral arrows, and
/// thrown tridents (`SpectralArrow` and `ThrownTrident` both extend
/// `AbstractArrow`), so player-owned spectral arrows and tridents
/// are PvP-gated exactly like player-owned arrows; gating only
/// `minecraft:arrow` let them damage players with PvP off. Every
/// other projectile kind passes this gate (its own
/// causing-player handling, if any, stays with the caller), as does
/// an AbstractArrow whose owner is not a player (mob, dispenser).
pub fn bedrock_abstract_arrow_pvp_allows(
    kind: &str,
    owner_is_player: bool,
    pvp_enabled: bool,
) -> bool {
    // With PvP on, or a non-player owner, this gate always passes,
    // so skip the kind string match entirely on those hot paths.
    if pvp_enabled || !owner_is_player {
        return true;
    }
    // PvP off with a player owner is established above, so an
    // AbstractArrow is blocked and everything else passes. The live
    // caller passes the normalized namespaced entity kind, but the
    // short form and the `trident` item-kind alias (which the entity
    // normalizer rewrites to `thrown_trident`) name the same
    // AbstractArrow; matching only the namespaced spelling would let
    // those spellings slip the PvP gate silently. A foreign namespace
    // is not vanilla's AbstractArrow and still passes: it equals none
    // of the spellings below. Grouping the spellings by length lets
    // the common non-AbstractArrow projectile kinds (snowball, egg,
    // splash potion, ...), which this gate is asked about per player
    // per tick while PvP is off, be rejected by length alone with no
    // byte comparison; a spelling that reaches a comparison needs
    // only that one, where stripping the namespace first compared
    // the prefix and then the short name.
    let abstract_arrow = match kind.len() {
        15 => kind == "minecraft:arrow",
        24 => {
            kind == "minecraft:thrown_trident"
                || kind == "minecraft:spectral_arrow"
        }
        17 => kind == "minecraft:trident",
        5 => kind == "arrow",
        7 => kind == "trident",
        14 => kind == "thrown_trident" || kind == "spectral_arrow",
        _ => false,
    };
    !abstract_arrow
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn difficulty_scaling_matches_horizon() {
        let scale = |damage: f32, difficulty: Difficulty| {
            scale_damage_for_difficulty::<std::convert::Infallible>(
                damage,
                || Ok(difficulty),
            )
            .unwrap()
        };
        assert_eq!(scale(10.0, Difficulty::Peaceful), 0.0);
        assert_eq!(scale(10.0, Difficulty::Easy), 6.0);
        // Easy never raises a small hit: min(d / 2 + 1, d).
        assert_eq!(scale(1.0, Difficulty::Easy), 1.0);
        assert_eq!(scale(10.0, Difficulty::Normal), 10.0);
        assert_eq!(scale(10.0, Difficulty::Hard), 15.0);
    }
    #[test]
    fn difficulty_is_queried_three_times_in_order() {
        let mut queries = 0;
        let damage = scale_damage_for_difficulty::<std::convert::Infallible>(
            10.0,
            || {
                queries += 1;
                Ok(Difficulty::Normal)
            },
        )
        .unwrap();
        assert_eq!(damage, 10.0);
        assert_eq!(queries, 3);
    }
    #[test]
    fn bedrock_pvp_gate_covers_direct_and_arrow_owners() {
        // Direct player hit and player-owned arrow obey the toggle.
        assert!(bedrock_pvp_allows(true, false, true));
        assert!(!bedrock_pvp_allows(true, false, false));
        assert!(bedrock_pvp_allows(false, true, true));
        assert!(!bedrock_pvp_allows(false, true, false));
        // Mob/dispenser arrows and other causes pass this gate.
        assert!(bedrock_pvp_allows(false, false, false));
    }
    #[test]
    fn bedrock_abstract_arrow_gate_covers_tridents() {
        // Player-owned arrow, spectral arrow, and thrown trident
        // (all AbstractArrow) obey the toggle.
        for kind in [
            "minecraft:arrow",
            "minecraft:spectral_arrow",
            "minecraft:thrown_trident",
        ] {
            assert!(bedrock_abstract_arrow_pvp_allows(kind, true, true));
            assert!(!bedrock_abstract_arrow_pvp_allows(kind, true, false));
            // Mob/dispenser-owned: passes even with PvP off.
            assert!(bedrock_abstract_arrow_pvp_allows(kind, false, false));
        }
        // Non-AbstractArrow projectiles pass this gate.
        assert!(bedrock_abstract_arrow_pvp_allows(
            "minecraft:snowball",
            true,
            false
        ));
        // Short spellings and the trident item-kind alias are the
        // same AbstractArrow and must not slip the gate; a foreign
        // namespace is not vanilla's and passes.
        for kind in [
            "arrow",
            "spectral_arrow",
            "thrown_trident",
            "trident",
            "minecraft:trident",
        ] {
            assert!(!bedrock_abstract_arrow_pvp_allows(kind, true, false), "{kind}");
        }
        assert!(bedrock_abstract_arrow_pvp_allows("addon:arrow", true, false));
        assert!(bedrock_abstract_arrow_pvp_allows(
            "minecraft:arrowhead",
            true,
            false
        ));
    }
    #[test]
    fn bedrock_abstract_arrow_gate_matches_reference_for_all_inputs() {
        // Exhaustive equivalence with the un-short-circuited
        // formula, including spellings that must not be treated as
        // vanilla AbstractArrow (foreign/case/whitespace variants).
        const ABSTRACT: [&str; 8] = [
            "arrow",
            "spectral_arrow",
            "thrown_trident",
            "trident",
            "minecraft:arrow",
            "minecraft:spectral_arrow",
            "minecraft:thrown_trident",
            "minecraft:trident",
        ];
        for kind in ABSTRACT.iter().copied().chain([
            "",
            "minecraft:",
            "minecraft:snowball",
            "minecraft:arrowhead",
            "addon:arrow",
            "minecraft:addon:arrow",
            "minecraft:minecraft:arrow",
            "minecraft:arrow:extra",
            "MINECRAFT:arrow",
            "minecraft:Arrow",
            " arrow",
            "arrow ",
        ]) {
            for owner_is_player in [false, true] {
                for pvp_enabled in [false, true] {
                    let expected = !(ABSTRACT.contains(&kind) && owner_is_player)
                        || pvp_enabled;
                    assert_eq!(
                        bedrock_abstract_arrow_pvp_allows(
                            kind,
                            owner_is_player,
                            pvp_enabled
                        ),
                        expected,
                        "{kind} owner={owner_is_player} pvp={pvp_enabled}"
                    );
                }
            }
        }
    }
    #[test]
    fn bedrock_abstract_arrow_gate_rejects_length_collisions() {
        // The length-grouped match must not turn a same-length
        // non-AbstractArrow kind into a blocked one: common
        // player-thrown projectiles pass with PvP off, including
        // the length collisions `minecraft:small_fireball` and
        // `minecraft:shulker_bullet` (both 24, like the namespaced
        // trident/spectral spellings), and near-miss spellings of
        // the abstract kinds.
        for kind in [
            "minecraft:snowball",
            "minecraft:egg",
            "minecraft:ender_pearl",
            "minecraft:splash_potion",
            "minecraft:lingering_potion",
            "minecraft:fireball",
            "minecraft:small_fireball",
            "minecraft:shulker_bullet",
            "minecraft:xp_bottle",
            "minecraft:fireworks_rocket",
            "minecraft:wind_charge_projectile",
            "minecraft:arrowhead",
            "minecraft:arrox",
            "minecraft:thrown_tridenx",
            "minecraft:spectral_arrox",
            "thrown_tridenx",
            "spectral_arrox",
        ] {
            assert!(
                bedrock_abstract_arrow_pvp_allows(kind, true, false),
                "{kind}"
            );
        }
        // And every abstract spelling is still blocked in exactly
        // the PvP-off, player-owner case the length match serves.
        for kind in [
            "minecraft:arrow",
            "minecraft:thrown_trident",
            "minecraft:spectral_arrow",
            "minecraft:trident",
            "arrow",
            "thrown_trident",
            "spectral_arrow",
            "trident",
        ] {
            assert!(
                !bedrock_abstract_arrow_pvp_allows(kind, true, false),
                "{kind}"
            );
        }
    }
    #[test]
    fn difficulty_scaling_edge_amounts_match_java() {
        let scale = |damage: f32, difficulty: Difficulty| {
            scale_damage_for_difficulty::<std::convert::Infallible>(
                damage,
                || Ok(difficulty),
            )
            .unwrap()
        };
        // Peaceful zeroes even a negative amount; hard overflows to
        // infinity exactly as Horizon's float arithmetic does.
        assert_eq!(scale(-5.0, Difficulty::Peaceful), 0.0);
        assert_eq!(scale(f32::MAX, Difficulty::Hard), f32::INFINITY);
        // Math.min propagates NaN, and min(1.0, -0.0) keeps -0.0, so
        // the caller's `damage == 0.0` refusal still fires.
        assert!(scale(f32::NAN, Difficulty::Easy).is_nan());
        assert_eq!(scale(-0.0, Difficulty::Easy).to_bits(), (-0.0f32).to_bits());
        assert_eq!(scale(-10.0, Difficulty::Easy), -10.0);
    }

    use crate::living_damage::DamageContainer;
    use crate::living_hurt::HurtTag;

    #[derive(Clone)]
    struct Mock {
        log: Vec<&'static str>,
        invulnerable: bool,
        ability: bool,
        bypass: bool,
        dead: bool,
        scales: bool,
        difficulty: Difficulty,
        difficulty_calls: usize,
        causing: CausingEntity<u32, u32>,
        owner: Option<u32>,
        can_harm: bool,
        can_harm_calls: usize,
        blocking_damage: f32,
        zero_knockback_weapon: bool,
        zero_weapon_calls: usize,
    }
    impl Default for Mock {
        fn default() -> Self {
            Self {
                log: Vec::new(),
                invulnerable: false,
                ability: false,
                bypass: false,
                dead: false,
                scales: false,
                difficulty: Difficulty::Normal,
                difficulty_calls: 0,
                causing: CausingEntity::Other,
                owner: None,
                can_harm: true,
                can_harm_calls: 0,
                blocking_damage: f32::NAN,
                zero_knockback_weapon: false,
                zero_weapon_calls: 0,
            }
        }
    }
    impl HurtWorld for Mock {
        type Error = ();
        type Source = ();
        type UseItem = ();
        type Blocking = ();
        type Sound = ();
        fn source(&self) -> () {}
        fn is_server_player(&self) -> bool {
            true
        }
        fn invulnerable(&mut self, _s: &mut HurtState<()>) -> Result<bool, ()> {
            self.log.push("invulnerable");
            Ok(self.invulnerable)
        }
        fn dead_or_dying(&mut self, _s: &mut HurtState<()>) -> Result<bool, ()> {
            self.log.push("dead");
            Ok(self.dead)
        }
        fn tag(&mut self, _s: &mut HurtState<()>, _t: HurtTag) -> Result<bool, ()> {
            Ok(false)
        }
        fn fire_resistance(&mut self, _s: &mut HurtState<()>) -> Result<bool, ()> {
            Ok(false)
        }
        fn sleeping(&mut self, _s: &mut HurtState<()>) -> Result<bool, ()> {
            Ok(false)
        }
        fn stop_sleeping(&mut self, _s: &mut HurtState<()>) -> Result<(), ()> {
            Ok(())
        }
        fn use_item(&mut self, _s: &mut HurtState<()>) -> Result<(), ()> {
            Ok(())
        }
        fn apply_blocking(
            &mut self,
            _s: &mut HurtState<()>,
            damage: f32,
        ) -> Result<f32, ()> {
            self.blocking_damage = damage;
            Ok(0.0)
        }
        fn freeze_hurts_extra(&mut self, _s: &mut HurtState<()>) -> Result<bool, ()> {
            Ok(false)
        }
        fn helmet_empty(&mut self, _s: &mut HurtState<()>) -> Result<bool, ()> {
            Ok(true)
        }
        fn hurt_helmet(&mut self, _s: &mut HurtState<()>, _d: f32) -> Result<(), ()> {
            Ok(())
        }
        fn actually_hurt(
            &mut self,
            _s: &mut HurtState<()>,
            _c: &mut DamageContainer,
            _d: f32,
        ) -> Result<(), ()> {
            Ok(())
        }
        fn resolve_mob(&mut self, _s: &mut HurtState<()>) -> Result<(), ()> {
            Ok(())
        }
        fn resolve_player(&mut self, _s: &mut HurtState<()>) -> Result<(), ()> {
            Ok(())
        }
        fn blocking_component(&mut self, _i: ()) -> Option<()> {
            None
        }
        fn on_blocked(&mut self, _s: &mut HurtState<()>, _b: ()) -> Result<(), ()> {
            Ok(())
        }
        fn broadcast_damage(&mut self, _s: &mut HurtState<()>) -> Result<(), ()> {
            Ok(())
        }
        fn mark_hurt(&mut self, _s: &mut HurtState<()>) -> Result<(), ()> {
            Ok(())
        }
        fn knockback(
            &mut self,
            _s: &mut HurtState<()>,
            _d: f32,
            _b: bool,
        ) -> Result<(), ()> {
            Ok(())
        }
        fn death_protection(&mut self, _s: &mut HurtState<()>) -> Result<bool, ()> {
            Ok(false)
        }
        fn death_sound(&mut self, _s: &mut HurtState<()>) -> Result<(), ()> {
            Ok(())
        }
        fn make_sound(&mut self, _s: &mut HurtState<()>, _v: ()) -> Result<(), ()> {
            Ok(())
        }
        fn secondary_sound(&mut self, _s: &mut HurtState<()>) -> Result<(), ()> {
            Ok(())
        }
        fn die(&mut self, _s: &mut HurtState<()>) -> Result<(), ()> {
            Ok(())
        }
        fn hurt_sound(&mut self, _s: &mut HurtState<()>) -> Result<(), ()> {
            Ok(())
        }
        fn game_time(&mut self, _s: &mut HurtState<()>) -> Result<i64, ()> {
            Ok(0)
        }
        fn effects_on_hurt(&mut self, _s: &mut HurtState<()>, _d: f32) -> Result<(), ()> {
            Ok(())
        }
        fn player_hurt_criterion(
            &mut self,
            _s: &mut HurtState<()>,
            _o: f32,
            _d: f32,
            _b: bool,
        ) -> Result<(), ()> {
            Ok(())
        }
        fn award_blocked(&mut self, _s: &mut HurtState<()>, _a: i32) -> Result<(), ()> {
            Ok(())
        }
        fn attacker_criterion(
            &mut self,
            _s: &mut HurtState<()>,
            _o: f32,
            _d: f32,
            _b: bool,
        ) -> Result<(), ()> {
            Ok(())
        }
    }
    impl PlayerHurtWorld for Mock {
        fn ability_invulnerable(&self) -> bool {
            self.ability
        }
        fn bypasses_invulnerability(
            &mut self,
            _s: &mut HurtState<()>,
        ) -> Result<bool, ()> {
            self.log.push("bypasses");
            Ok(self.bypass)
        }
        fn remove_shoulders(&mut self, _s: &mut HurtState<()>) -> Result<(), ()> {
            self.log.push("shoulders");
            Ok(())
        }
        fn scales_with_difficulty(
            &mut self,
            _s: &mut HurtState<()>,
        ) -> Result<bool, ()> {
            Ok(self.scales)
        }
        fn difficulty(&mut self, _s: &mut HurtState<()>) -> Result<Difficulty, ()> {
            self.difficulty_calls += 1;
            Ok(self.difficulty)
        }
        fn weapon_knocks_back_even_with_zero_damage(
            &mut self,
            _s: &mut HurtState<()>,
        ) -> Result<bool, ()> {
            self.zero_weapon_calls += 1;
            Ok(self.zero_knockback_weapon)
        }
    }
    impl ServerPlayerHurtWorld for Mock {
        type Player = u32;
        type Arrow = u32;
        fn causing_entity(
            &mut self,
            _s: &mut HurtState<()>,
        ) -> Result<CausingEntity<u32, u32>, ()> {
            self.log.push("causing");
            Ok(self.causing)
        }
        fn arrow_player_owner(
            &mut self,
            _s: &mut HurtState<()>,
            _a: u32,
        ) -> Result<Option<u32>, ()> {
            Ok(self.owner)
        }
        fn can_harm_player(
            &mut self,
            _s: &mut HurtState<()>,
            _p: u32,
        ) -> Result<bool, ()> {
            self.can_harm_calls += 1;
            Ok(self.can_harm)
        }
    }
    fn state() -> HurtState<()> {
        HurtState {
            no_action_time: 7,
            cooldown: 0,
            last_hurt: 0.0,
            hurt_duration: 0,
            hurt_time: 0,
            last_source: None,
            last_stamp: 0,
        }
    }
    #[test]
    fn player_gates_keep_horizon_order_and_side_effects() {
        // Ability invulnerability refuses before noActionTime resets,
        // and the bypass tag is only queried when the ability is set.
        let mut w = Mock { ability: true, ..Default::default() };
        let mut s = state();
        assert!(player_hurt_until_helmet(&mut s, &mut w, 5.0).unwrap().is_none());
        assert_eq!(s.no_action_time, 7);
        assert_eq!(w.log, ["invulnerable", "bypasses"]);
        let mut w = Mock { ability: true, bypass: true, ..Default::default() };
        let mut s = state();
        assert!(player_hurt_until_helmet(&mut s, &mut w, 5.0).unwrap().is_some());
        assert_eq!(w.blocking_damage, 5.0);
        // Dead: noActionTime still resets, shoulders stay on.
        let mut w = Mock { dead: true, ..Default::default() };
        let mut s = state();
        assert!(player_hurt_until_helmet(&mut s, &mut w, 5.0).unwrap().is_none());
        assert_eq!(s.no_action_time, 0);
        assert!(!w.log.contains(&"shoulders"));
        // Peaceful scaling zeroes the hit after shoulders come off;
        // difficulty is queried three times, living hurt never runs.
        let mut w = Mock {
            scales: true,
            difficulty: Difficulty::Peaceful,
            ..Default::default()
        };
        let mut s = state();
        assert!(player_hurt_until_helmet(&mut s, &mut w, 5.0).unwrap().is_none());
        assert!(w.log.contains(&"shoulders"));
        assert_eq!(w.difficulty_calls, 3);
        assert!(w.blocking_damage.is_nan());
        // Easy scaling reaches the living layer scaled, not raw.
        let mut w = Mock {
            scales: true,
            difficulty: Difficulty::Easy,
            ..Default::default()
        };
        let mut s = state();
        assert!(player_hurt_until_helmet(&mut s, &mut w, 10.0).unwrap().is_some());
        assert_eq!(w.blocking_damage, 6.0);
        // Non-scaling sources never query difficulty.
        let mut w = Mock::default();
        let mut s = state();
        assert!(player_hurt_until_helmet(&mut s, &mut w, 5.0).unwrap().is_some());
        assert_eq!(w.difficulty_calls, 0);
    }
    #[test]
    fn zero_damage_knockback_weapon_exception_matches_horizon() {
        // Exactly-zero damage with no tagged weapon is refused
        // before living hurt, after shoulders come off.
        let mut w = Mock::default();
        let mut s = state();
        assert!(player_hurt_until_helmet(&mut s, &mut w, 0.0).unwrap().is_none());
        assert_eq!(w.zero_weapon_calls, 1);
        assert!(w.log.contains(&"shoulders"));
        assert!(w.blocking_damage.is_nan());
        // A weapon in KNOCKS_BACK_PLAYERS_EVEN_WITH_ZERO_DAMAGE
        // lets the zero hit reach living hurt for its knockback.
        let mut w = Mock { zero_knockback_weapon: true, ..Default::default() };
        let mut s = state();
        assert!(player_hurt_until_helmet(&mut s, &mut w, 0.0).unwrap().is_some());
        assert_eq!(w.zero_weapon_calls, 1);
        assert_eq!(w.blocking_damage, 0.0);
        // The exception also applies after peaceful scaling zeroes
        // the hit: scaling runs first, then the zero check.
        let mut w = Mock {
            scales: true,
            difficulty: Difficulty::Peaceful,
            zero_knockback_weapon: true,
            ..Default::default()
        };
        let mut s = state();
        assert!(player_hurt_until_helmet(&mut s, &mut w, 5.0).unwrap().is_some());
        assert_eq!(w.blocking_damage, 0.0);
        // Nonzero damage never queries the weapon tag.
        let mut w = Mock { zero_knockback_weapon: true, ..Default::default() };
        let mut s = state();
        assert!(player_hurt_until_helmet(&mut s, &mut w, 5.0).unwrap().is_some());
        assert_eq!(w.zero_weapon_calls, 0);
        assert_eq!(w.blocking_damage, 5.0);
    }
    #[test]
    fn server_pvp_gate_short_circuits_like_horizon() {
        // Invulnerable refuses before the causing entity is resolved.
        let mut w = Mock { invulnerable: true, ..Default::default() };
        let mut s = state();
        assert!(server_player_hurt_until_helmet(&mut s, &mut w, 5.0)
            .unwrap()
            .is_none());
        assert_eq!(w.log, ["invulnerable"]);
        // Other causing entity: canHarmPlayer is never consulted.
        let mut w = Mock { can_harm: false, ..Default::default() };
        let mut s = state();
        assert!(server_player_hurt_until_helmet(&mut s, &mut w, 5.0)
            .unwrap()
            .is_some());
        assert_eq!(w.can_harm_calls, 0);
        // Causing player who cannot harm: refused before the player
        // layer (shoulders stay, no second invulnerable query).
        let mut w = Mock {
            causing: CausingEntity::Player(1),
            can_harm: false,
            ..Default::default()
        };
        let mut s = state();
        assert!(server_player_hurt_until_helmet(&mut s, &mut w, 5.0)
            .unwrap()
            .is_none());
        assert_eq!(w.can_harm_calls, 1);
        assert!(!w.log.contains(&"shoulders"));
        assert_eq!(w.log.iter().filter(|e| **e == "invulnerable").count(), 1);
        // Arrow with no player owner passes without canHarmPlayer;
        // a player-owned arrow is gated by it.
        let mut w = Mock {
            causing: CausingEntity::Arrow(2),
            owner: None,
            can_harm: false,
            ..Default::default()
        };
        let mut s = state();
        assert!(server_player_hurt_until_helmet(&mut s, &mut w, 5.0)
            .unwrap()
            .is_some());
        assert_eq!(w.can_harm_calls, 0);
        let mut w = Mock {
            causing: CausingEntity::Arrow(2),
            owner: Some(1),
            can_harm: false,
            ..Default::default()
        };
        let mut s = state();
        assert!(server_player_hurt_until_helmet(&mut s, &mut w, 5.0)
            .unwrap()
            .is_none());
        assert_eq!(w.can_harm_calls, 1);
    }
}
