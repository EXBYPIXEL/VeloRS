//! Entity, living and player damage-immunity predicate ordering.
//!
//! Wiring (live tree, honestly): the only production entry is
//! [`server_player_immunity`], reached via the root crate's
//! `horizon_adapter::player_damage_immune` <-
//! `gameplay::can_take_damage_cause` <- `player::can_take_damage`
//! in the server damage gate. That caller populates only
//! `permanently_invulnerable` (creative/spectator) and the
//! bypasses-invulnerability tag (void/kill); every other input
//! keeps its loaded/rules-on default, so the removed, fire/fall,
//! enchantment, gamerule, dimension-change and client-loaded
//! terms below are not exercised by production today.
//! `server_player_combat` also calls [`server_player_immunity`],
//! but no production `CombatEnvironment`/`ImmunityWorld` impl
//! exists for it. The narrower predicates are chain links under
//! [`server_player_immunity`]; their direct adapter wrappers
//! (`entity_invulnerable`, `base_damage_immune`,
//! `living_damage_immune`, `non_server_player_damage_immune`)
//! have no production caller, only adapter tests, and no
//! production impl overrides
//! [`ImmunityWorld::invulnerability_check`]. They stay `pub`
//! because the adapter names them; do not read them as live
//! surface beyond the chain above.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImmunityTag {
    BypassesInvulnerability,
    Fire,
    Fall,
    Drowning,
    Freezing,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DamageRule {
    Drowning,
    Fall,
    Fire,
    Freeze,
}
pub trait ImmunityWorld {
    type Error;
    fn removed(&self) -> bool;
    fn permanently_invulnerable(&mut self) -> Result<bool, Self::Error>;
    fn temporarily_invulnerable(&mut self) -> Result<bool, Self::Error>;
    fn invulnerable(&mut self) -> Result<bool, Self::Error> {
        entity_invulnerable(self)
    }
    fn tag(&mut self, tag: ImmunityTag) -> Result<bool, Self::Error>;
    fn creative_source(&mut self) -> Result<bool, Self::Error>;
    fn fire_immune(&mut self) -> Result<bool, Self::Error>;
    fn fall_immune(&mut self) -> Result<bool, Self::Error>;
    fn enchantment_immunity(&mut self) -> Result<bool, Self::Error>;
    fn damage_rule(&mut self, rule: DamageRule) -> Result<bool, Self::Error>;
    fn changing_dimension(&mut self) -> Result<bool, Self::Error>;
    fn ender_pearl(&mut self) -> Result<bool, Self::Error>;
    fn client_loaded(&mut self) -> Result<bool, Self::Error>;
    /// Allow the server to override the vanilla per-source immunity
    /// decision. Horizon wraps the whole virtual
    /// `isInvulnerableToBase` chain (entity/living/player/
    /// server-player terms) in this check, so it runs exactly once,
    /// after every vanilla term of the entry predicate has been
    /// evaluated -- an override to `false` also cancels enchantment,
    /// gamerule and dimension-change immunity, not just the base
    /// term. The client-loaded gate is `hurtServer`'s separate
    /// refusal after `isInvulnerableTo`, so it stays outside.
    fn invulnerability_check(&mut self, vanilla: bool) -> Result<bool, Self::Error> {
        Ok(vanilla)
    }
}
// The five pub predicates below are small generic chain entries
// called cross-crate from the adapter; `#[inline]` lets the
// caller crate inline the chain into the damage gate under
// size-oriented profiles too (at opt-level 2 the generated code
// is unchanged, and the callback sequence is untouched).
#[inline]
pub fn entity_invulnerable<W: ImmunityWorld + ?Sized>(w: &mut W) -> Result<bool, W::Error> {
    // Horizon/vanilla `Entity.isInvulnerable` leaf:
    // permanent || temporary, exactly. Do not delegate to the
    // virtual `invulnerable()` here: its default delegates back
    // to this fn, so an impl overriding `invulnerable()` by
    // calling `entity_invulnerable` (the Horizon-shaped
    // delegation) would recurse forever, and this predicate
    // would stop being the plain flag disjunction. An
    // `invulnerable()` override is honored by `base_immunity`,
    // which reads `w.invulnerable()`, not by this leaf.
    Ok(w.permanently_invulnerable()? || w.temporarily_invulnerable()?)
}
#[inline]
pub fn base_immunity<W: ImmunityWorld + ?Sized>(w: &mut W) -> Result<bool, W::Error> {
    let vanilla = vanilla_base_immunity(w)?.immune;
    w.invulnerability_check(vanilla)
}

/// Base decision plus the fire/fall source tags already queried to
/// reach it. `fire`/`fall` are exact whenever `immune` is false
/// (both terms were evaluated); on an immune short-circuit they
/// may be unset, but every caller returns on `immune` before
/// reading them. Carrying them lets the player gamerule chain
/// reuse the answers instead of querying the same source tags a
/// second time: `tag` is a pure predicate of the damage source
/// (vanilla `source.is(tag)`), so the decision is unchanged and
/// two callback queries per player hit are saved.
struct BaseImmunity {
    immune: bool,
    fire: bool,
    fall: bool,
}
impl BaseImmunity {
    fn immune() -> Self {
        Self {
            immune: true,
            fire: false,
            fall: false,
        }
    }
}
fn vanilla_base_immunity<W: ImmunityWorld + ?Sized>(
    w: &mut W,
) -> Result<BaseImmunity, W::Error> {
    if w.removed() {
        return Ok(BaseImmunity::immune());
    }
    if w.invulnerable()? && !w.tag(ImmunityTag::BypassesInvulnerability)? && !w.creative_source()? {
        return Ok(BaseImmunity::immune());
    }
    // Horizon `Entity.isInvulnerableToBase` ORs the fire/fall terms:
    // a custom/datapack source carrying both tags grants immunity
    // when either matching immunity holds, so failing the fire term
    // must still reach the fall term.
    let fire = w.tag(ImmunityTag::Fire)?;
    if fire && w.fire_immune()? {
        return Ok(BaseImmunity::immune());
    }
    let fall = w.tag(ImmunityTag::Fall)?;
    Ok(BaseImmunity {
        immune: fall && w.fall_immune()?,
        fire,
        fall,
    })
}
fn vanilla_living_immunity<W: ImmunityWorld + ?Sized>(
    w: &mut W,
) -> Result<BaseImmunity, W::Error> {
    let mut base = vanilla_base_immunity(w)?;
    if !base.immune {
        base.immune = w.enchantment_immunity()?;
    }
    Ok(base)
}
#[inline]
pub fn living_immunity<W: ImmunityWorld + ?Sized>(w: &mut W) -> Result<bool, W::Error> {
    // The check wraps the living decision as a whole (see
    // `invulnerability_check`): composing the public
    // `base_immunity` here instead would run it before the
    // enchantment term, so an override to `false` could not
    // cancel enchantment immunity.
    let vanilla = vanilla_living_immunity(w)?.immune;
    w.invulnerability_check(vanilla)
}
fn vanilla_player_immunity<W: ImmunityWorld + ?Sized>(w: &mut W) -> Result<bool, W::Error> {
    let living = vanilla_living_immunity(w)?;
    if living.immune {
        return Ok(true);
    }
    // Horizon `Player.isInvulnerableTo` is an else-if chain over
    // the four gamerule terms: the first matching tag decides, so
    // a custom/datapack source carrying several of these tags is
    // governed by its earliest tag in this order even when a
    // later tag's rule is off (parity corpus covers mixed tags).
    // The fire/fall tags come from the base evaluation above (see
    // `BaseImmunity`); only drowning/freezing still need querying,
    // in the same chain order. Written as the plain else-if chain
    // it is (no per-hit array iteration / tag match dispatch):
    // the observable callback sequence is unchanged -- drowning
    // queried first, freezing queried only when every earlier
    // tag missed, and a gamerule queried only on its tag match.
    if w.tag(ImmunityTag::Drowning)? {
        return Ok(!w.damage_rule(DamageRule::Drowning)?);
    }
    if living.fall {
        return Ok(!w.damage_rule(DamageRule::Fall)?);
    }
    if living.fire {
        return Ok(!w.damage_rule(DamageRule::Fire)?);
    }
    if w.tag(ImmunityTag::Freezing)? {
        return Ok(!w.damage_rule(DamageRule::Freeze)?);
    }
    Ok(false)
}
#[inline]
pub fn player_immunity<W: ImmunityWorld + ?Sized>(w: &mut W) -> Result<bool, W::Error> {
    let vanilla = vanilla_player_immunity(w)?;
    w.invulnerability_check(vanilla)
}
fn vanilla_server_player_immunity<W: ImmunityWorld + ?Sized>(
    w: &mut W,
) -> Result<bool, W::Error> {
    Ok(vanilla_player_immunity(w)? || (w.changing_dimension()? && !w.ender_pearl()?))
}
#[inline]
pub fn server_player_immunity<W: ImmunityWorld + ?Sized>(w: &mut W) -> Result<bool, W::Error> {
    // `isInvulnerableTo` (check included) first; the
    // client-loaded refusal is `hurtServer`'s next gate, outside
    // the check, so an override to `false` cannot make a
    // not-yet-loaded player take the hit.
    let vanilla = vanilla_server_player_immunity(w)?;
    Ok(w.invulnerability_check(vanilla)? || !w.client_loaded()?)
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::convert::Infallible;
    #[derive(Default)]
    struct World {
        removed: bool,
        permanent: bool,
        temporary: bool,
        bypasses: bool,
        fire: bool,
        fall: bool,
        drowning: bool,
        freezing: bool,
        creative_source: bool,
        fire_immune: bool,
        fall_immune: bool,
        enchantment: bool,
        enchantment_calls: u32,
        fire_tag_calls: u32,
        fall_tag_calls: u32,
        drowning_tag_calls: u32,
        freezing_tag_calls: u32,
        // Damage gamerules, all on unless a test turns one off.
        rules_off: [bool; 4],
        changing_dimension: bool,
        changing_calls: u32,
        ender_pearl: bool,
        client_loaded: bool,
        override_to: Option<bool>,
        check_calls: u32,
        invulnerable_override: Option<bool>,
    }
    impl ImmunityWorld for World {
        type Error = Infallible;
        fn removed(&self) -> bool {
            self.removed
        }
        fn permanently_invulnerable(&mut self) -> Result<bool, Infallible> {
            Ok(self.permanent)
        }
        fn temporarily_invulnerable(&mut self) -> Result<bool, Infallible> {
            Ok(self.temporary)
        }
        fn invulnerable(&mut self) -> Result<bool, Infallible> {
            match self.invulnerable_override {
                Some(v) => Ok(v),
                None => Ok(self.permanent || self.temporary),
            }
        }
        fn tag(&mut self, tag: ImmunityTag) -> Result<bool, Infallible> {
            match tag {
                ImmunityTag::Fire => self.fire_tag_calls += 1,
                ImmunityTag::Fall => self.fall_tag_calls += 1,
                ImmunityTag::Drowning => self.drowning_tag_calls += 1,
                ImmunityTag::Freezing => self.freezing_tag_calls += 1,
                ImmunityTag::BypassesInvulnerability => {}
            }
            Ok(match tag {
                ImmunityTag::BypassesInvulnerability => self.bypasses,
                ImmunityTag::Fire => self.fire,
                ImmunityTag::Fall => self.fall,
                ImmunityTag::Drowning => self.drowning,
                ImmunityTag::Freezing => self.freezing,
            })
        }
        fn creative_source(&mut self) -> Result<bool, Infallible> {
            Ok(self.creative_source)
        }
        fn fire_immune(&mut self) -> Result<bool, Infallible> {
            Ok(self.fire_immune)
        }
        fn fall_immune(&mut self) -> Result<bool, Infallible> {
            Ok(self.fall_immune)
        }
        fn enchantment_immunity(&mut self) -> Result<bool, Infallible> {
            self.enchantment_calls += 1;
            Ok(self.enchantment)
        }
        fn damage_rule(&mut self, rule: DamageRule) -> Result<bool, Infallible> {
            Ok(!self.rules_off[rule as usize])
        }
        fn changing_dimension(&mut self) -> Result<bool, Infallible> {
            self.changing_calls += 1;
            Ok(self.changing_dimension)
        }
        fn ender_pearl(&mut self) -> Result<bool, Infallible> {
            Ok(self.ender_pearl)
        }
        fn client_loaded(&mut self) -> Result<bool, Infallible> {
            Ok(self.client_loaded)
        }
        fn invulnerability_check(&mut self, vanilla: bool) -> Result<bool, Infallible> {
            self.check_calls += 1;
            Ok(self.override_to.unwrap_or(vanilla))
        }
    }
    fn loaded() -> World {
        World {
            client_loaded: true,
            ..Default::default()
        }
    }
    #[test]
    fn entity_ordering() {
        // Removed wins even over a bypassing creative source.
        let mut w = World {
            removed: true,
            permanent: true,
            bypasses: true,
            creative_source: true,
            ..loaded()
        };
        assert!(base_immunity(&mut w).unwrap());
        // Permanent or temporary invulnerability, unless the source
        // bypasses it or comes from a creative player.
        for (permanent, temporary) in [(true, false), (false, true)] {
            let mut w = World {
                permanent,
                temporary,
                ..loaded()
            };
            assert!(entity_invulnerable(&mut w).unwrap());
            assert!(base_immunity(&mut w).unwrap());
            w.bypasses = true;
            assert!(!base_immunity(&mut w).unwrap());
            w.bypasses = false;
            w.creative_source = true;
            assert!(!base_immunity(&mut w).unwrap());
        }
        // Fire/fall immunity only for the matching tag, ORed: a
        // source carrying both tags grants immunity through either
        // matching immunity, so fall immunity rescues a
        // non-fire-immune entity from a combined fire/fall hit.
        let mut w = World {
            fire: true,
            fall: true,
            fall_immune: true,
            ..loaded()
        };
        assert!(base_immunity(&mut w).unwrap());
        w.fall_immune = false;
        assert!(!base_immunity(&mut w).unwrap());
        w.fire_immune = true;
        assert!(base_immunity(&mut w).unwrap());
        w.fall_immune = true;
        w.fire = false;
        assert!(base_immunity(&mut w).unwrap());
        w.fall_immune = false;
        assert!(!base_immunity(&mut w).unwrap());
    }
    #[test]
    fn living_and_player_ordering() {
        let mut w = World {
            enchantment: true,
            ..loaded()
        };
        assert!(living_immunity(&mut w).unwrap());
        // Base immunity short-circuits the enchantment check.
        w.removed = true;
        w.enchantment_calls = 0;
        assert!(living_immunity(&mut w).unwrap());
        assert_eq!(w.enchantment_calls, 0);
        // The gamerule terms are an else-if chain: the first
        // matching tag decides. A source carrying both drowning
        // and fall tags is not immune while the drowning rule is
        // on, even though the later fall rule is off.
        let mut w = World {
            drowning: true,
            fall: true,
            rules_off: [false, true, false, false],
            ..loaded()
        };
        assert!(!player_immunity(&mut w).unwrap());
        // Both matching rules on: no immunity from either term.
        w.rules_off[DamageRule::Fall as usize] = false;
        assert!(!player_immunity(&mut w).unwrap());
        // First matching rule off: immune, later rule irrelevant.
        w.rules_off[DamageRule::Drowning as usize] = true;
        assert!(player_immunity(&mut w).unwrap());
        // Same ordering one step later: fall decides over fire.
        let mut w = World {
            fall: true,
            fire: true,
            rules_off: [false, false, true, false],
            ..loaded()
        };
        assert!(!player_immunity(&mut w).unwrap());
        w.rules_off[DamageRule::Fall as usize] = true;
        w.rules_off[DamageRule::Fire as usize] = false;
        assert!(player_immunity(&mut w).unwrap());
        // Freezing is the last tag checked.
        let mut w = World {
            freezing: true,
            rules_off: [false, false, false, true],
            ..loaded()
        };
        assert!(player_immunity(&mut w).unwrap());
        assert!(!player_immunity(&mut loaded()).unwrap());
    }
    #[test]
    fn server_player_and_override() {
        let mut w = World {
            changing_dimension: true,
            ..loaded()
        };
        assert!(server_player_immunity(&mut w).unwrap());
        w.ender_pearl = true;
        assert!(!server_player_immunity(&mut w).unwrap());
        w.client_loaded = false;
        assert!(server_player_immunity(&mut w).unwrap());
        // Player immunity short-circuits the dimension check.
        let mut w = World {
            removed: true,
            changing_dimension: true,
            ..loaded()
        };
        assert!(server_player_immunity(&mut w).unwrap());
        assert_eq!(w.changing_calls, 0);
        // The server override replaces the vanilla base decision.
        let mut w = World {
            override_to: Some(true),
            ..loaded()
        };
        assert!(base_immunity(&mut w).unwrap());
        w.removed = true;
        w.override_to = Some(false);
        assert!(!base_immunity(&mut w).unwrap());
    }

    #[test]
    fn invulnerability_check_wraps_whole_decision() {
        // Horizon wraps the whole virtual `isInvulnerableToBase`
        // chain in the check: an override to `false` cancels
        // enchantment, gamerule and dimension-change immunity,
        // not just the base term (previously the check ran inside
        // `base_immunity`, so each later term re-granted immunity
        // after it). It still runs exactly once per entry call.
        let mut w = World {
            enchantment: true,
            override_to: Some(false),
            ..loaded()
        };
        assert!(!living_immunity(&mut w).unwrap());
        assert_eq!(w.check_calls, 1);
        let mut w = World {
            drowning: true,
            rules_off: [true, false, false, false],
            override_to: Some(false),
            ..loaded()
        };
        assert!(!player_immunity(&mut w).unwrap());
        assert_eq!(w.check_calls, 1);
        let mut w = World {
            changing_dimension: true,
            override_to: Some(false),
            ..loaded()
        };
        assert!(!server_player_immunity(&mut w).unwrap());
        assert_eq!(w.check_calls, 1);
        // The client-loaded gate is outside the check
        // (`hurtServer` refuses after `isInvulnerableTo`): an
        // override to `false` cannot expose a not-yet-loaded
        // player, and an override to `true` still grants immunity
        // when every vanilla term is false.
        let mut w = World {
            client_loaded: false,
            override_to: Some(false),
            ..loaded()
        };
        assert!(server_player_immunity(&mut w).unwrap());
        let mut w = World {
            override_to: Some(true),
            ..loaded()
        };
        assert!(server_player_immunity(&mut w).unwrap());
        assert_eq!(w.check_calls, 1);
    }

    #[test]
    fn wired_production_shape() {
        // Exactly what gameplay::can_take_damage_cause feeds the
        // adapter: only permanent invulnerability (creative /
        // spectator) and the bypass tag (void/kill) vary; all
        // other inputs keep loaded/rules-on defaults.
        // Survival/adventure: nothing immune, any cause.
        assert!(!server_player_immunity(&mut loaded()).unwrap());
        let mut w = World {
            bypasses: true,
            ..loaded()
        };
        assert!(!server_player_immunity(&mut w).unwrap());
        // Creative/spectator: immune except bypassing causes.
        let mut w = World {
            permanent: true,
            ..loaded()
        };
        assert!(server_player_immunity(&mut w).unwrap());
        w.bypasses = true;
        assert!(!server_player_immunity(&mut w).unwrap());
    }
    #[test]
    fn invulnerable_override_is_base_only() {
        // Horizon shape: `entity_invulnerable` is the plain
        // permanent||temporary leaf and ignores an
        // `invulnerable()` override; `base_immunity` reads the
        // virtual `invulnerable()` and honors it. (Delegating
        // the leaf to `invulnerable()` would also make an
        // override that calls `entity_invulnerable` recurse.)
        let mut w = World {
            invulnerable_override: Some(true),
            ..loaded()
        };
        assert!(!entity_invulnerable(&mut w).unwrap());
        assert!(base_immunity(&mut w).unwrap());
        w.permanent = true;
        w.invulnerable_override = Some(false);
        assert!(entity_invulnerable(&mut w).unwrap());
        assert!(!base_immunity(&mut w).unwrap());
    }

    #[test]
    fn bypass_and_creative_do_not_cancel_elemental_immunity() {
        // Vanilla base immunity is one OR expression: the
        // invulnerable term failing through a bypassing tag or a
        // creative source does not cancel the independent
        // fire/fall terms, so an invulnerable-but-bypassed entity
        // that is fire-immune is still immune to a combined
        // bypassing fire hit. Previously only each term alone was
        // pinned, so an early `return false` on bypass/creative
        // would have passed every test.
        let mut w = World {
            permanent: true,
            bypasses: true,
            fire: true,
            fire_immune: true,
            ..loaded()
        };
        assert!(base_immunity(&mut w).unwrap());
        // Same through the fall term with a creative source.
        let mut w = World {
            permanent: true,
            creative_source: true,
            fall: true,
            fall_immune: true,
            ..loaded()
        };
        assert!(base_immunity(&mut w).unwrap());
        // Bypassed, not fire-immune, but fall-immune on a
        // combined fire/fall source: the fall term still rescues.
        let mut w = World {
            permanent: true,
            bypasses: true,
            fire: true,
            fall: true,
            fall_immune: true,
            ..loaded()
        };
        assert!(base_immunity(&mut w).unwrap());
        // Neither elemental immunity: bypass plus creative really
        // does expose the invulnerable entity.
        let mut w = World {
            permanent: true,
            bypasses: true,
            creative_source: true,
            fire: true,
            fall: true,
            ..loaded()
        };
        assert!(!base_immunity(&mut w).unwrap());
        // Player level: bypassed invulnerability falls through to
        // the gamerule chain, so a bypassing fire source is still
        // blocked while the fire-damage rule is off.
        let mut w = World {
            permanent: true,
            bypasses: true,
            fire: true,
            rules_off: [false, false, true, false],
            ..loaded()
        };
        assert!(player_immunity(&mut w).unwrap());
        w.rules_off[DamageRule::Fire as usize] = false;
        assert!(!player_immunity(&mut w).unwrap());
    }

    #[test]
    fn error_propagation_and_short_circuit() {
        // Callback failures (the parity oracle's fail-at dimension)
        // propagate at the exact query that fails, and no later
        // term in the chain is queried after a failure or after a
        // short-circuiting true. Existing tests are all Infallible,
        // so this ordering was previously unpinned.
        #[derive(Default)]
        struct Failing {
            fail: &'static str,
            calls: Vec<&'static str>,
            permanent: bool,
            bypasses: bool,
            drowning: bool,
            changing: bool,
            pearl: bool,
            loaded: bool,
        }
        impl Failing {
            fn hit(&mut self, name: &'static str) -> Result<(), &'static str> {
                self.calls.push(name);
                if self.fail == name {
                    Err(name)
                } else {
                    Ok(())
                }
            }
        }
        impl ImmunityWorld for Failing {
            type Error = &'static str;
            fn removed(&self) -> bool {
                false
            }
            fn permanently_invulnerable(&mut self) -> Result<bool, &'static str> {
                self.hit("permanent")?;
                Ok(self.permanent)
            }
            fn temporarily_invulnerable(&mut self) -> Result<bool, &'static str> {
                self.hit("temporary")?;
                Ok(false)
            }
            fn tag(&mut self, tag: ImmunityTag) -> Result<bool, &'static str> {
                let name = match tag {
                    ImmunityTag::BypassesInvulnerability => "bypass",
                    ImmunityTag::Fire => "fire",
                    ImmunityTag::Fall => "fall",
                    ImmunityTag::Drowning => "drowning",
                    ImmunityTag::Freezing => "freezing",
                };
                self.hit(name)?;
                Ok((tag == ImmunityTag::Drowning && self.drowning)
                    || (tag == ImmunityTag::BypassesInvulnerability && self.bypasses))
            }
            fn creative_source(&mut self) -> Result<bool, &'static str> {
                self.hit("creative")?;
                Ok(false)
            }
            fn fire_immune(&mut self) -> Result<bool, &'static str> {
                self.hit("fire-immune")?;
                Ok(false)
            }
            fn fall_immune(&mut self) -> Result<bool, &'static str> {
                self.hit("fall-immune")?;
                Ok(false)
            }
            fn enchantment_immunity(&mut self) -> Result<bool, &'static str> {
                self.hit("enchantment")?;
                Ok(false)
            }
            fn damage_rule(&mut self, _rule: DamageRule) -> Result<bool, &'static str> {
                self.hit("rule")?;
                Ok(true)
            }
            fn changing_dimension(&mut self) -> Result<bool, &'static str> {
                self.hit("changing")?;
                Ok(self.changing)
            }
            fn ender_pearl(&mut self) -> Result<bool, &'static str> {
                self.hit("pearl")?;
                Ok(self.pearl)
            }
            fn client_loaded(&mut self) -> Result<bool, &'static str> {
                self.hit("loaded")?;
                Ok(self.loaded)
            }
            fn invulnerability_check(&mut self, vanilla: bool) -> Result<bool, &'static str> {
                self.hit("check")?;
                Ok(vanilla)
            }
        }
        // Permanent failure: temporary is never queried.
        let mut w = Failing {
            fail: "permanent",
            ..Default::default()
        };
        assert_eq!(entity_invulnerable(&mut w), Err("permanent"));
        assert_eq!(w.calls, ["permanent"]);
        // Bypass-tag failure while invulnerable: creative and the
        // fire/fall terms are never queried.
        let mut w = Failing {
            fail: "bypass",
            permanent: true,
            ..Default::default()
        };
        assert_eq!(base_immunity(&mut w), Err("bypass"));
        assert_eq!(w.calls, ["permanent", "bypass"]);
        // Check failure: the check wraps the whole living
        // decision, so the enchantment term is evaluated first
        // and the check is the last query.
        let mut w = Failing {
            fail: "check",
            ..Default::default()
        };
        assert_eq!(living_immunity(&mut w), Err("check"));
        assert!(w.calls.contains(&"enchantment"));
        assert_eq!(w.calls.last(), Some(&"check"));
        // Enchantment failure only surfaces when base is false;
        // a true base short-circuits it entirely.
        let mut w = Failing {
            fail: "enchantment",
            ..Default::default()
        };
        assert_eq!(living_immunity(&mut w), Err("enchantment"));
        let mut w = Failing {
            fail: "enchantment",
            permanent: true,
            ..Default::default()
        };
        assert_eq!(living_immunity(&mut w), Ok(true));
        assert!(!w.calls.contains(&"enchantment"));
        // Rule failure on the first matching tag: later gamerule
        // tags are never queried.
        let mut w = Failing {
            fail: "rule",
            drowning: true,
            ..Default::default()
        };
        assert_eq!(player_immunity(&mut w), Err("rule"));
        // "fall" appears once (the base fall term); the gamerule
        // chain never reaches its fall/freezing tags.
        assert_eq!(w.calls.iter().filter(|c| **c == "fall").count(), 1);
        assert!(!w.calls.contains(&"freezing"));
        // Client-loaded failure surfaces only when the dimension
        // term does not already grant immunity.
        let mut w = Failing {
            fail: "loaded",
            ..Default::default()
        };
        assert_eq!(server_player_immunity(&mut w), Err("loaded"));
        let mut w = Failing {
            fail: "loaded",
            changing: true,
            ..Default::default()
        };
        assert_eq!(server_player_immunity(&mut w), Ok(true));
        assert!(!w.calls.contains(&"loaded"));
        // The remaining short-circuits in the chain: a query whose
        // guard already decided must not run at all, so its
        // failure cannot surface (and no query is wasted per hit).
        // Eagerly evaluating any of these passed every test above:
        // creative source after a bypassing tag already exposed
        // the invulnerable entity...
        let mut w = Failing {
            fail: "creative",
            permanent: true,
            bypasses: true,
            ..Default::default()
        };
        assert_eq!(base_immunity(&mut w), Ok(false));
        assert!(!w.calls.contains(&"creative"));
        // ...fire/fall immunity when the source carries neither
        // tag...
        for fail in ["fire-immune", "fall-immune"] {
            let mut w = Failing {
                fail,
                ..Default::default()
            };
            assert_eq!(base_immunity(&mut w), Ok(false));
            assert!(!w.calls.contains(&fail));
        }
        // ...and the ender-pearl exception when no dimension
        // change is in progress.
        let mut w = Failing {
            fail: "pearl",
            loaded: true,
            ..Default::default()
        };
        assert_eq!(server_player_immunity(&mut w), Ok(false));
        assert!(!w.calls.contains(&"pearl"));
    }

    #[test]
    fn player_chain_reuses_base_fire_fall_tags() {
        // Speed regression: base immunity already queries the
        // fire/fall source tags, so the player gamerule chain must
        // reuse those answers instead of querying each tag a
        // second time (previously 2 calls each per player hit),
        // with the decision unchanged.
        let mut w = loaded();
        assert!(!player_immunity(&mut w).unwrap());
        assert_eq!(w.fire_tag_calls, 1);
        assert_eq!(w.fall_tag_calls, 1);
        // The fall rule decides through the cached fall tag.
        let mut w = World {
            fall: true,
            rules_off: [false, true, false, false],
            ..loaded()
        };
        assert!(player_immunity(&mut w).unwrap());
        assert_eq!(w.fire_tag_calls, 1);
        assert_eq!(w.fall_tag_calls, 1);
        // The fire rule decides through the cached fire tag after
        // the cached fall tag misses.
        let mut w = World {
            fire: true,
            rules_off: [false, false, true, false],
            ..loaded()
        };
        assert!(server_player_immunity(&mut w).unwrap());
        assert_eq!(w.fire_tag_calls, 1);
        assert_eq!(w.fall_tag_calls, 1);
    }

    #[test]
    fn player_chain_queries_only_until_first_matching_tag() {
        // The unrolled else-if gamerule chain must keep the exact
        // query sequence: drowning always queried first, freezing
        // queried only when drowning/fall/fire all missed, and no
        // later tag queried once an earlier tag has decided --
        // even when that decision is "not immune" and a later
        // tag's rule is off.
        let mut w = loaded();
        assert!(!player_immunity(&mut w).unwrap());
        assert_eq!(w.drowning_tag_calls, 1);
        assert_eq!(w.freezing_tag_calls, 1);
        // Drowning decides (rule off): freezing never queried.
        let mut w = World {
            drowning: true,
            freezing: true,
            rules_off: [true, false, false, true],
            ..loaded()
        };
        assert!(player_immunity(&mut w).unwrap());
        assert_eq!(w.drowning_tag_calls, 1);
        assert_eq!(w.freezing_tag_calls, 0);
        // Fall decides against immunity (rule on) over a fire tag
        // whose rule is off: freezing never queried.
        let mut w = World {
            fall: true,
            fire: true,
            freezing: true,
            rules_off: [false, false, true, true],
            ..loaded()
        };
        assert!(!player_immunity(&mut w).unwrap());
        assert_eq!(w.freezing_tag_calls, 0);
        // Fire decides against immunity (rule on) over a freezing
        // tag whose rule is off: freezing tag never queried.
        let mut w = World {
            fire: true,
            freezing: true,
            rules_off: [false, false, false, true],
            ..loaded()
        };
        assert!(!player_immunity(&mut w).unwrap());
        assert_eq!(w.drowning_tag_calls, 1);
        assert_eq!(w.freezing_tag_calls, 0);
        // Freezing reached only after every earlier tag missed.
        let mut w = World {
            freezing: true,
            rules_off: [false, false, false, true],
            ..loaded()
        };
        assert!(player_immunity(&mut w).unwrap());
        assert_eq!(w.drowning_tag_calls, 1);
        assert_eq!(w.freezing_tag_calls, 1);
    }

    #[test]
    fn gamerule_false_still_reaches_dimension_term_and_check() {
        // The gamerule else-if chain returning early with "not
        // immune" (first matching tag, its rule on) is only the
        // player term: at server level the dimension-change OR
        // term must still be evaluated after it, and the
        // invulnerability check must still wrap that early false
        // exactly once. Previously only the immune direction of
        // each was pinned, so returning the gamerule decision
        // directly from the server/player entries would have
        // passed every test.
        let mut w = World {
            drowning: true,
            changing_dimension: true,
            ..loaded()
        };
        assert!(server_player_immunity(&mut w).unwrap());
        assert_eq!(w.changing_calls, 1);
        assert_eq!(w.check_calls, 1);
        // The ender-pearl exception still applies on that path.
        w.ender_pearl = true;
        assert!(!server_player_immunity(&mut w).unwrap());
        assert_eq!(w.changing_calls, 2);
        assert_eq!(w.check_calls, 2);
        // Player level: an override to `true` replaces the early
        // gamerule false, with the check running exactly once.
        let mut w = World {
            drowning: true,
            override_to: Some(true),
            ..loaded()
        };
        assert!(player_immunity(&mut w).unwrap());
        assert_eq!(w.check_calls, 1);
        // Base level: the check likewise runs exactly once on
        // both the plain-false and removed-true vanilla paths.
        let mut w = World {
            override_to: Some(true),
            ..loaded()
        };
        assert!(base_immunity(&mut w).unwrap());
        assert_eq!(w.check_calls, 1);
        let mut w = World {
            removed: true,
            override_to: Some(false),
            ..loaded()
        };
        assert!(!base_immunity(&mut w).unwrap());
        assert_eq!(w.check_calls, 1);
    }
}
