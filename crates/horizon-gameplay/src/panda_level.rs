//! Bedrock status: live in code (production callers below; this
//! header claims no snapshot PASS or phone proof). `BedrockHorizonLevel` in `src/entities.rs`
//! implements this trait; production callers dispatch
//! `pandas::tick_pandas` in the loot pass, `pandas::interact_panda`
//! in `interact_mob`, and `pandas::panda_sneezed` in the tick
//! post-phase, with held/sitting/age/love/velocity/seek sync-out in
//! `apply_back`. The local panda ground-food, interact-decision and
//! sneeze-startle duplicates in `src/mob_passive.rs` are deleted;
//! the ground-food list's single authority is
//! [`crate::panda_level::panda_eats_from_ground`] below, and the
//! `apply_back` sitting sync-out in `src/entities.rs` calls it
//! instead of restating bamboo/cake inline.
//! What panda code calls on `ServerLevel` beyond [`MobLevel`]: the food tag, the player's
//! game mode and the parts of `Animal.setInLove` and the held stack that need the game.
//!
//! Visibility audit (grep `src/` + `crates/`): no `pub` surface here is
//! demotable — both `pub` items are used cross-crate by the root
//! crate, so `pub(crate)` would break those callers. The free
//! [`panda_eats_from_ground`] is called from the
//! `apply_back` sitting sync-out in `src/entities.rs`, [`PandaLevel`]
//! is implemented for `BedrockHorizonLevel` there and bounds the
//! `pandas::{tick_pandas, interact_panda, panda_sneezed}` generics,
//! and every trait method is dispatched from `pandas.rs` (food tag,
//! `is_creative`, love decision/in-love, `consume_held` delegating to
//! the adapter's `consume_held_one`). Sole exception in effect, not
//! in reachability: `after_mobs_lifted` is a vendored test seam with
//! no production override — the production `panda_sneezed` caller
//! invokes the inert default, and trait methods carry the trait's
//! visibility, so it cannot be demoted or removed from this file
//! alone without breaking that caller.
use crate::mob_level::MobLevel;
use horizon_client::mobs::{Species, panda};

/// Vanilla `Panda.mobInteract` consumes the fed bamboo only when the
/// player lacks infinite materials (`!instabuild`); `interact_panda`
/// calls `consume_held` unguarded, so the guard lives in the default
/// below rather than in every adapter.
#[inline]
fn should_consume_held(creative: bool) -> bool {
    !creative
}

/// Vanilla `#minecraft:panda_eats_from_ground` (`#minecraft:panda_food`
/// = bamboo, plus cake; Bedrock `behavior.snacking`/`giveable` carry
/// the same bamboo/cake pair). The one authority for the list: the
/// [`PandaLevel::panda_eats_from_ground`] default delegates here, and
/// callers outside the trait (the `apply_back` sitting sync-out)
/// must call this instead of restating bamboo/cake, so the copies
/// cannot drift apart. Ids are namespaced item ids: the bamboo
/// block (`minecraft:bamboo_block`) and bare `bamboo` are not food.
#[must_use]
#[inline]
pub fn panda_eats_from_ground(item: &str) -> bool {
    // Hot path: `tick_pandas` asks this of every dropped item in a
    // panda's wide box each tick, and the root crate's sitting
    // sync-out asks it per panda per tick — hence `#[inline]` for
    // the cross-crate caller. Dispatch on length first (bamboo 16,
    // cake 14) so a non-food id costs one length match and no
    // string compare, instead of probing both literals in turn.
    // A same-length id (`minecraft:dirt` is 14, `minecraft:bucket`
    // 16) is compared tail-first: a whole-id compare scans the
    // ten identical `minecraft:` bytes before it can differ,
    // while the tail carries the food name. Both compares are
    // exactly eight bytes — tail `t:bamboo` / `aft:cake`, head
    // `minecraf` — so each is one word compare: bamboo splits
    // 8|8, and cake's head overlaps its tail by the two bytes
    // `af` (bytes 6..8, checked twice) instead of stopping at
    // byte 6, where the six-byte head cost a 4+2-byte
    // load/shift/or to build before it could compare on the
    // accept path. Sharing the one head literal also lets the
    // compiler merge both lengths' head compares. The head is
    // still checked before accepting, so length plus tail never
    // accepts a foreign namespace (pinned by the wrong-prefix
    // and split-boundary near misses in the tests below). Byte
    // slices, not `str` slices: a same-length id with a
    // multi-byte char straddling a split point must answer
    // `false`, never panic.
    let bytes = item.as_bytes();
    match bytes.len() {
        16 => bytes[8..16] == *b"t:bamboo" && bytes[..8] == *b"minecraf",
        14 => bytes[6..14] == *b"aft:cake" && bytes[..8] == *b"minecraf",
        _ => false,
    }
}

pub trait PandaLevel: MobLevel {
    /// `Panda.canPickUpAndEat`'s tag (`#minecraft:panda_eats_from_ground`):
    /// the vanilla contents, from the single authority
    /// [`crate::panda_level::panda_eats_from_ground`]. Do not override:
    /// callers outside the trait (the `apply_back` sitting sync-out)
    /// read the free function, so an overriding level would pick up
    /// and eat by one list while its sitting state synced out by
    /// another. A real tag table must replace both together.
    #[must_use]
    #[inline]
    fn panda_eats_from_ground(&self, item: &str) -> bool {
        crate::panda_level::panda_eats_from_ground(item)
    }
    /// Whether the player who clicked has infinite materials
    /// (vanilla `instabuild`, which Bedrock creative mode carries;
    /// not merely a non-survival mode — a spectator never reaches
    /// `mobInteract`). Must answer for the same acting player for
    /// the whole click: `interact_panda` reads it once for the
    /// dropped-held branch and `consume_held` re-reads it after the
    /// love/sit side effects, so a flipping answer would drop the
    /// old held stack as one mode and consume as the other.
    #[must_use]
    fn is_creative(&self) -> bool;
    /// The panda's current index and whether love mode may start
    /// (vanilla `Animal.canFallInLove`: `age == 0 && inLove <= 0`).
    /// `None` when the animal left the interaction (stale index,
    /// wrong species, dead, removed, scared or on its back —
    /// vanilla `Panda.mobInteract` PASSes a scared panda and gets
    /// an on-back panda up, both before the food/love branches),
    /// which passes the click without consuming the bamboo:
    /// scared must not answer `Some((index, false))`, or the
    /// caller routes it to sit-and-eat and consumes bamboo it
    /// never took. A baby that can still age up is likewise
    /// `None`: its bamboo belongs to the age-up branch that
    /// precedes love/sit in `mobInteract`, never to sit-and-eat.
    /// So is a panda love refuses (`age != 0` or already in love)
    /// that is sitting or in water: `tryToSit` fails there and
    /// vanilla PASSes the click unconsumed. A love-ready
    /// sitting/in-water panda still answers `Some((index,
    /// true))`: the love branch precedes `tryToSit`. The default
    /// re-checks this against [`MobLevel::mobs`] at `index`, so
    /// an adapter whose index space is that list need not
    /// implement it; override only to remap the index or answer
    /// a mod's enter-love hook.
    #[must_use]
    fn panda_love_decision(&mut self, index: usize) -> Option<(usize, bool)> {
        let m = self.mobs().get(index)?;
        // Inline fields first, the `Arc` species deref after
        // them: every term is a pure read and the answer is
        // the same `None` whichever fails, so a dead, removed
        // or can-age-up baby mob (the inline `age` gate below)
        // passes without chasing `kind` for a species answer
        // that cannot resurrect it.
        if m.removed || !m.alive() {
            return None;
        }
        // Vanilla `Panda.mobInteract` order is scared
        // PASS, then on-back get-up, then baby age-up,
        // love and sit-and-eat: an on-back adult must not
        // answer `Some((index, true))` here, or a caller
        // consulting this decision without its own get-up
        // gate arms love and consumes the bamboo the
        // get-up click never takes. `None` is the
        // caller's taken-but-unconsumed answer, which is
        // exactly the get-up outcome. Only the on-back
        // bit gates unconditionally; the roll/sneeze bits
        // never do, and the sit bit only below (pinned
        // below). The gate itself sits after the baby
        // gate below, with the boxed-state deref it reads.
        // A baby that can age up (`canAgeUp`, i.e. not
        // age-locked) must not answer `Some((index,
        // false))` here, or a caller consulting this
        // decision without its own baby gate routes it to
        // sit-and-eat and consumes the bamboo the age-up
        // branch owns. An age-locked baby does fall
        // through to sit-and-eat in vanilla, so it keeps
        // the `Some((index, false))` answer unless a gate
        // below (scared/on-back, then sit) passes it. This
        // gate runs before the species deref below: `None`
        // is the same answer a non-panda gets there, so a
        // can-age-up cub passes on the inline `age` alone,
        // while an age-locked baby or an adult non-panda
        // still falls through to that check and is rejected
        // by it (pinned below). For the panda that reaches
        // the later gates, `age < 0` is `is_baby()` here, not
        // a shortcut around it: Panda is a species
        // `can_be_a_baby` admits, so re-deriving it would
        // only repeat that table lookup per click.
        // `age` read once into a local: the baby gate here and
        // `can_love` below both test it, so neither re-walks
        // `m.extra` for the second test. `age_locked` and
        // `in_love` stay behind their short-circuits, loaded
        // only on the paths that read them.
        let age = m.extra.age;
        if age < 0 && !m.extra.age_locked {
            return None;
        }
        if m.species() != Species::Panda {
            return None;
        }
        // One deref of the boxed state for every flag gate
        // below, read once into locals instead of
        // `panda::scared` plus repeated `extra.panda`
        // `Option` walks per gate. It sits after the baby
        // gate above: `age`/`age_locked` are inline in
        // `extra`, so a cub that can age up passes on those
        // alone without chasing the boxed panda state for
        // scared/on-back answers that are the same `None`
        // (the overlap cases are pinned in the tests). A
        // missing state is the calm, flagless panda every
        // gate below assumes.
        let (scared, flags) = m
            .extra
            .panda
            .as_deref()
            .map_or((false, 0), |st| (st.scared, st.flags));
        if scared || flags & panda::FLAG_ON_BACK != 0 {
            return None;
        }
        // When love refuses (`canFallInLove` false: a
        // cooldown/in-love adult or an age-locked baby),
        // the click falls to `tryToSit`, which fails for
        // a sitting or in-water panda and PASSes
        // unconsumed: answering `Some((index, false))`
        // routed such a panda to sit-and-eat and consumed
        // bamboo it never took, for any caller without
        // its own sit gate. The gate is conditional on
        // love refusing, because a love-ready panda
        // enters love before `tryToSit` is ever reached,
        // sitting or in water or not. Rolling/eating do
        // not gate: that sit failure still eats standing
        // and consumes, so `Some((index, false))` stands.
        // `canFallInLove` computed once: the sit gate below
        // and the answer below both read it, instead of a
        // filter deciding love was refused and a helper
        // re-deriving the same `age`/`in_love` test from a
        // tuple on every click.
        let can_love = age == 0 && m.extra.in_love <= 0;
        // Sit bit first: `flags` is already in a local, so a
        // sitting panda short-circuits without loading `fluids`.
        if !can_love
            && (flags & panda::FLAG_SIT != 0 || m.fluids.in_water)
        {
            return None;
        }
        Some((index, can_love))
    }
    /// The parts of `Animal.setInLove` the caller cannot do for the
    /// panda fed by the acting player: who gets the credit, the
    /// mods' enter-love hook, and the love hearts (Java entity
    /// event 18; Bedrock harmonization emits ActorEvent 21, as
    /// `interact_mob` does — never 18 on the Bedrock wire).
    /// `interact_panda` has already armed the state itself
    /// (`in_love = 600`, `love_player = true`) before calling this,
    /// so an adapter must not re-arm or reset the timer here — only
    /// emit the credit/hook/hearts, or a second feeding would restart
    /// the 600-tick window vanilla counts from the first.
    fn panda_in_love(&mut self, index: usize);
    /// `ItemStack.consume(1)` on the held stack of the player who
    /// clicked, skipped for infinite materials as in vanilla. The
    /// default applies that guard; adapters implement only the actual
    /// decrement in [`PandaLevel::consume_held_one`] and must not
    /// override this unless they re-apply the guard.
    #[inline]
    fn consume_held(&mut self) {
        if should_consume_held(self.is_creative()) {
            self.consume_held_one();
        }
    }
    /// Decrement the acting player's held stack by one (never called
    /// for a creative player through the default `consume_held`).
    fn consume_held_one(&mut self);
    /// Called after the mobs were lifted out of the level for a pass and before the pass
    /// reads the level: the game's tests spawn a mob here.
    /// Inlined like the other defaults here, so the inert
    /// production seam costs no call when not overridden.
    #[inline]
    fn after_mobs_lifted(&mut self) {}
}

#[cfg(test)]
mod tests {
    use super::{PandaLevel, should_consume_held};
    use crate::mob_level::{MobLevel, MobParts};
    use horizon_client::{
        entities::ItemEntity,
        items::ItemStack,
        mobs::{
            Anim, Brain, Mob, MobType, MobWorld, Part, Species,
            equip::{Facts, Slot},
        },
    };
    use horizon_core::geometry::Vec3;
    use std::sync::Arc;

    fn test_mob(species: Species, age: i32, in_love: i32) -> Mob {
        let kind = Arc::new(MobType {
            shadow: None,
            // The id must name the species under test: a fox mob
            // carrying a panda id would pass a species check that
            // read the id instead of `kind.species`.
            id: match species {
                Species::Panda => "minecraft:panda",
                Species::Fox => "minecraft:fox",
                _ => "minecraft:pig",
            }
            .into(),
            species,
            width: 1.3,
            height: 1.25,
            eye_height: 1.0,
            category: "creature".into(),
            max_health: 20.0,
            speed: 0.15,
            flying_speed: 0.0,
            attack_damage: 6.0,
            attack_knockback: 0.0,
            follow_range: 16.0,
            step_height: 0.6,
            armor: 0.0,
            armor_toughness: 0.0,
            knockback_resistance: 0.0,
            jump_strength: 0.42,
            attributes: Arc::default(),
            item_stack_limits: Arc::default(),
            attribute_bounds: Default::default(),
            gravity: 0.08,
            safe_fall_distance: 3.0,
            fall_damage_multiplier: 1.0,
            water_efficiency: 0.0,
            water_slowdown: 0.8,
            air_speed: 0.02,
            baby_scale: 0.5,
            head_rot_speed: 10.0,
            max_head_x_rot: 40.0,
            max_head_y_rot: 75.0,
            ambient_interval: 80,
            flags: Default::default(),
            model: Arc::new(Part {
                name: "root".into(),
                pose: [0.0; 9],
                polygons: Vec::new(),
                children: Vec::new(),
            }),
            layers: Default::default(),
            texture: String::new(),
            brain: Brain::Passive,
            anim: Anim::Quadruped,
            sounds: ["entity.panda.ambient"; 3],
            sound_overrides: Default::default(),
            food: Arc::default(),
            tempt: Arc::default(),
            passenger_attachments: Vec::new(),
        });
        let mut mob = Mob::new(1, kind, Vec3::ZERO, 0.0);
        mob.extra.age = age;
        mob.extra.in_love = in_love;
        mob
    }

    /// A level overriding no `PandaLevel` default: what it does is
    /// exactly the defaults an integrator inherits, so these tests
    /// pin the food tag, the creative consume guard's dispatch and
    /// the stale-index love answer at trait level.
    #[derive(Default)]
    struct DefaultsOnly {
        creative: bool,
        consumed: u32,
        loved: Vec<usize>,
        mobs: Vec<Mob>,
    }

    impl MobLevel for DefaultsOnly {
        type Equip = ();
        fn parts(&mut self) -> MobParts<'_> {
            unimplemented!("the defaults under test never borrow parts")
        }
        fn mobs(&self) -> &[Mob] {
            &self.mobs
        }
        fn dropped(&self) -> &[ItemEntity] {
            &[]
        }
        fn mob_world(&self) -> MobWorld<'_> {
            MobWorld::new(&[])
        }
        fn dimension(&self) -> &'static str {
            "minecraft:overworld"
        }
        fn player_by_uuid(&self, _uuid: [i32; 4]) -> Option<(Vec3, [f64; 3])> {
            None
        }
        fn rule(&self, _name: &str) -> bool {
            false
        }
        fn spawn_item_own(
            &mut self,
            _stack: ItemStack,
            _at: [f64; 3],
            _pickup_delay: u32,
        ) -> Option<u32> {
            None
        }
        fn spawn_item(
            &mut self,
            _stack: ItemStack,
            _at: [f64; 3],
            _velocity: [f64; 3],
            _pickup_delay: u32,
            _thrower: Option<[i32; 4]>,
        ) -> Option<u32> {
            None
        }
        fn item_entity_mut(&mut self, _id: u32) -> Option<&mut ItemEntity> {
            None
        }
        fn mob_uuid(&mut self, id: u32) -> [i32; 4] {
            [0, 0, 0, id as i32]
        }
        fn play_sound(&mut self, _event: &str, _at: [f64; 3], _volume: f32, _pitch: f32) {}
        fn take(&mut self, _collector: u32, _item: ItemEntity) {}
        fn discard_item(&mut self, _index: usize) -> ItemEntity {
            unimplemented!("no item entities in this level")
        }
        fn on_equip_item(&mut self, _id: u32, _at: [f64; 3], _equip: bool) {}
        fn equip_prepare(&self, _index: usize, _stack: &ItemStack) -> Self::Equip {}
        fn equip_item_if_possible(&mut self, _index: usize, _stack: &ItemStack) -> Option<u32> {
            None
        }
        fn stack_facts(&self, _m: &Mob, _stack: &ItemStack, _slot: Slot) -> Facts {
            Facts::default()
        }
    }

    impl PandaLevel for DefaultsOnly {
        fn is_creative(&self) -> bool {
            self.creative
        }
        fn panda_in_love(&mut self, index: usize) {
            self.loved.push(index);
        }
        fn consume_held_one(&mut self) {
            self.consumed += 1;
        }
    }

    #[test]
    fn creative_feeding_never_consumes_the_bamboo() {
        assert!(should_consume_held(false));
        assert!(!should_consume_held(true));
    }

    #[test]
    fn default_food_tag_is_exactly_bamboo_and_cake() {
        let level = DefaultsOnly::default();
        assert!(level.panda_eats_from_ground("minecraft:bamboo"));
        assert!(level.panda_eats_from_ground("minecraft:cake"));
        // The tag holds the bamboo item, not the block, and ids are
        // namespaced: a bare or block id must not feed the panda.
        assert!(!level.panda_eats_from_ground("minecraft:bamboo_block"));
        assert!(!level.panda_eats_from_ground("bamboo"));
        assert!(!level.panda_eats_from_ground("minecraft:wheat"));
        assert!(!level.panda_eats_from_ground(""));
        // One byte short/long of a food id (13/15/17 bytes):
        // the length dispatch rejects before any compare, so a
        // truncated or padded food name never feeds the panda.
        assert!(!level.panda_eats_from_ground("minecraft:cak"));
        assert!(!level.panda_eats_from_ground("minecraft:bambo"));
        assert!(!level.panda_eats_from_ground("minecraft:cakee"));
        assert!(!level.panda_eats_from_ground("minecraft:bamboo "));
        // Same-length near misses (16/14 bytes like bamboo/cake):
        // the length dispatch must never accept on length alone,
        // and ids are case-sensitive.
        assert!(!level.panda_eats_from_ground("minecraft:bamboX"));
        assert!(!level.panda_eats_from_ground("minecraft:BAMBOO"));
        assert!(!level.panda_eats_from_ground("minecraft:caks"));
        assert!(!level.panda_eats_from_ground("minecraft:CAKE"));
        // Same length and same suffix, wrong namespace prefix:
        // the tail-first compare must still check the head
        // before accepting, or a foreign `...bamboo`/`...cake`
        // id would feed the panda.
        assert!(!level.panda_eats_from_ground("minecraftXbamboo"));
        assert!(!level.panda_eats_from_ground("xxxxxxxxxxcake"));
        assert!(!level.panda_eats_from_ground("minecraftXcake"));
        // Split-boundary near misses: the eight-byte tail/head
        // compares (bamboo split at byte 8; cake tail from byte
        // 6, head to byte 8, overlapping bytes 6..8) must cover
        // every byte — a byte wrong on either side of either
        // split, inside cake's overlap, just past it, or at the
        // head's first byte still answers `false`, never a
        // tail-only accept.
        assert!(!level.panda_eats_from_ground("minecraXt:bamboo"));
        assert!(!level.panda_eats_from_ground("minecrafX:bamboo"));
        assert!(!level.panda_eats_from_ground("Xinecraft:bamboo"));
        assert!(!level.panda_eats_from_ground("minecXaft:cake"));
        assert!(!level.panda_eats_from_ground("minecrXft:cake"));
        assert!(!level.panda_eats_from_ground("minecraXt:cake"));
        assert!(!level.panda_eats_from_ground("minecrafX:cake"));
        assert!(!level.panda_eats_from_ground("Xinecraft:cake"));
        // A multi-byte char straddling byte 10 at food length
        // (9 ASCII + 2-byte `é` + 5 ASCII = 16 bytes) answers
        // `false`, never panics on a `str` slice boundary.
        assert!(!level.panda_eats_from_ground("minecraft\u{e9}bambo"));
        // The free function is the same authority the default
        // delegates to, for callers outside the trait.
        for item in [
            "minecraft:bamboo",
            "minecraft:cake",
            "minecraft:bamboo_block",
            "bamboo",
            "minecraft:wheat",
            "",
            "minecraft:cak",
            "minecraft:bambo",
            "minecraft:cakee",
            "minecraft:bamboo ",
            "minecraft:bamboX",
            "minecraft:BAMBOO",
            "minecraft:caks",
            "minecraft:CAKE",
            "minecraftXbamboo",
            "xxxxxxxxxxcake",
            "minecraftXcake",
            "minecraXt:bamboo",
            "minecrafX:bamboo",
            "Xinecraft:bamboo",
            "minecXaft:cake",
            "minecrXft:cake",
            "minecraXt:cake",
            "minecrafX:cake",
            "Xinecraft:cake",
            "minecraft\u{e9}bambo",
        ] {
            assert_eq!(
                super::panda_eats_from_ground(item),
                level.panda_eats_from_ground(item),
                "{item}"
            );
        }
    }

    #[test]
    fn default_consume_held_dispatches_only_without_infinite_materials() {
        let mut level = DefaultsOnly::default();
        level.consume_held();
        assert_eq!(level.consumed, 1);
        level.creative = true;
        level.consume_held();
        // Creative feeding leaves the held stack untouched.
        assert_eq!(level.consumed, 1);
    }

    #[test]
    fn default_love_decision_passes_a_stale_index() {
        let mut level = DefaultsOnly::default();
        // No mobs: any index is stale, so the click passes with no
        // decision and `panda_in_love` is never reached through it.
        assert_eq!(level.panda_love_decision(0), None);
        assert_eq!(level.panda_love_decision(usize::MAX), None);
        assert!(level.loved.is_empty());
        // The test seam's default is inert, not panicking.
        level.after_mobs_lifted();
    }

    #[test]
    fn default_love_decision_reads_the_live_panda_at_the_index() {
        // The production bridge inherits this default, so pin it
        // against real mobs: a live adult
        // panda may fall in love; cooldown/in-love refuse but keep
        // the click unless sitting/in water (the failed
        // `tryToSit` PASS); dead, removed, non-panda, scared and
        // a baby that can age up and an on-back adult pass it,
        // while a standing age-locked baby falls through to
        // sit-and-eat as in vanilla `mobInteract`.
        let mut dead = test_mob(Species::Panda, 0, 0);
        dead.health = 0.0;
        let mut removed = test_mob(Species::Panda, 0, 0);
        removed.removed = true;
        // Corrupt persisted health is not alive either: `alive()`
        // is `health > 0.0`, so NaN and negative health pass the
        // click like the dead panda above, never arming love.
        let mut nan_health = test_mob(Species::Panda, 0, 0);
        nan_health.health = f32::NAN;
        let mut negative_health = test_mob(Species::Panda, 0, 0);
        negative_health.health = -1.0;
        // A scared adult (worried gene in a thunderstorm) is
        // otherwise love-ready, but vanilla `Panda.mobInteract`
        // PASSes it before the food/love branches: the decision
        // passes the click unconsumed, never arms love and never
        // routes it to sit-and-eat.
        let mut scared = test_mob(Species::Panda, 0, 0);
        scared
            .extra
            .panda
            .get_or_insert_with(Box::default)
            .scared = true;
        // Age-locked baby: `canAgeUp` is false, so vanilla falls
        // past the age-up and love branches to sit-and-eat.
        let mut age_locked_baby = test_mob(Species::Panda, -24000, 0);
        age_locked_baby.extra.age_locked = true;
        // On-back adult, otherwise love-ready: vanilla gets it up
        // before the love branch and takes no bamboo, so the
        // decision passes the click unconsumed instead of arming
        // love (regression: this used to answer `Some((11, true))`).
        let mut on_back = test_mob(Species::Panda, 0, 0);
        on_back
            .extra
            .panda
            .get_or_insert_with(Box::default)
            .flags |= horizon_client::mobs::panda::FLAG_ON_BACK;
        // Every other panda flag at once (sitting, rolling,
        // sneezing) on a calm adult, plus every unnamed bit
        // a corrupt persisted flags byte could carry: only
        // the on-back bit and `scared` gate the decision, so
        // the combined state check must not widen into a
        // `flags == 0` test or start reading unnamed bits.
        let mut other_flags = test_mob(Species::Panda, 0, 0);
        other_flags
            .extra
            .panda
            .get_or_insert_with(Box::default)
            .flags |= horizon_client::mobs::panda::FLAG_SIT
            | horizon_client::mobs::panda::FLAG_ROLL
            | horizon_client::mobs::panda::FLAG_SNEEZE
            | 1
            | 32
            | 64
            | 128;
        // Scared and on-back together still pass, never love.
        let mut scared_on_back = test_mob(Species::Panda, 0, 0);
        {
            let st = scared_on_back
                .extra
                .panda
                .get_or_insert_with(Box::default);
            st.scared = true;
            st.flags |= horizon_client::mobs::panda::FLAG_ON_BACK;
        }
        // Baby boundary: age -1 is the last baby tick, so the
        // `age < 0` form of `is_baby()` must still route a
        // can-age-up cub to `None` and an age-locked one to
        // sit-and-eat, exactly as at -24000 above.
        let mut age_locked_last_tick = test_mob(Species::Panda, -1, 0);
        age_locked_last_tick.extra.age_locked = true;
        // Sit gate (regression): when love refuses, a sitting or
        // in-water panda's `tryToSit` fails and vanilla PASSes
        // unconsumed, so the decision must be `None`, never the
        // `Some((index, false))` that routes to sit-and-eat and
        // consumes the bamboo. The same sitting/in-water state on
        // a love-ready panda must stay `Some((index, true))`: the
        // love branch precedes `tryToSit`. A rolling cooldown
        // panda keeps `Some((index, false))`: its failed sit
        // still eats standing and consumes.
        let mut sitting_cooldown = test_mob(Species::Panda, 6000, 0);
        sitting_cooldown
            .extra
            .panda
            .get_or_insert_with(Box::default)
            .flags |= horizon_client::mobs::panda::FLAG_SIT;
        let mut sitting_love_ready = test_mob(Species::Panda, 0, 0);
        sitting_love_ready
            .extra
            .panda
            .get_or_insert_with(Box::default)
            .flags |= horizon_client::mobs::panda::FLAG_SIT;
        let mut in_water_in_love = test_mob(Species::Panda, 0, 600);
        in_water_in_love.fluids.in_water = true;
        let mut in_water_love_ready = test_mob(Species::Panda, 0, 0);
        in_water_love_ready.fluids.in_water = true;
        // Age-locked baby sitting: love refuses (age != 0) and
        // the sit gate passes the click, unlike the standing
        // age-locked baby at index 10.
        let mut sitting_age_locked_baby = test_mob(Species::Panda, -24000, 0);
        sitting_age_locked_baby.extra.age_locked = true;
        sitting_age_locked_baby
            .extra
            .panda
            .get_or_insert_with(Box::default)
            .flags |= horizon_client::mobs::panda::FLAG_SIT;
        let mut rolling_cooldown = test_mob(Species::Panda, 6000, 0);
        rolling_cooldown
            .extra
            .panda
            .get_or_insert_with(Box::default)
            .flags |= horizon_client::mobs::panda::FLAG_ROLL;
        // Eating mid-meal (`eat` counter running, as
        // `start_eating` leaves it): the default's comment has
        // always claimed rolling/eating do not gate, but only
        // rolling was pinned. Vanilla `canFallInLove` ignores
        // the meal, and a cooldown panda's failed `tryToSit`
        // still eats standing and consumes, so eating must
        // answer exactly like the rolling cooldown above and
        // the plain love-ready adult at index 0 — never `None`
        // from a widened `canPerformAction`-style gate.
        let mut eating_love_ready = test_mob(Species::Panda, 0, 0);
        eating_love_ready
            .extra
            .panda
            .get_or_insert_with(Box::default)
            .eat = 50;
        let mut eating_cooldown = test_mob(Species::Panda, 6000, 0);
        eating_cooldown
            .extra
            .panda
            .get_or_insert_with(Box::default)
            .eat = 50;
        // Sit-gate pairings not pinned above: a cooldown
        // adult in water (index 16 is the sitting one), an
        // in-love adult sitting (index 18 is the in-water
        // one) and an age-locked baby in water (index 20 is
        // the sitting one). Each `tryToSit` fails, so each
        // click passes unconsumed.
        let mut in_water_cooldown = test_mob(Species::Panda, 6000, 0);
        in_water_cooldown.fluids.in_water = true;
        let mut sitting_in_love = test_mob(Species::Panda, 0, 600);
        sitting_in_love
            .extra
            .panda
            .get_or_insert_with(Box::default)
            .flags |= horizon_client::mobs::panda::FLAG_SIT;
        let mut in_water_age_locked_baby = test_mob(Species::Panda, -24000, 0);
        in_water_age_locked_baby.extra.age_locked = true;
        in_water_age_locked_baby.fluids.in_water = true;
        // Gate overlaps the baby-first gate order must not
        // resurrect: the baby gate now runs before the
        // boxed scared/on-back state is read, so a scared
        // or on-back cub passes as `None` whether it can
        // age up (baby gate) or is age-locked and falls
        // through it (scared/on-back gate) — never the
        // age-locked baby's standing `Some((index, false))`
        // at index 10, and never love.
        let mut scared_baby = test_mob(Species::Panda, -24000, 0);
        scared_baby
            .extra
            .panda
            .get_or_insert_with(Box::default)
            .scared = true;
        let mut on_back_baby = test_mob(Species::Panda, -24000, 0);
        on_back_baby
            .extra
            .panda
            .get_or_insert_with(Box::default)
            .flags |= horizon_client::mobs::panda::FLAG_ON_BACK;
        let mut scared_age_locked_baby = test_mob(Species::Panda, -24000, 0);
        scared_age_locked_baby.extra.age_locked = true;
        scared_age_locked_baby
            .extra
            .panda
            .get_or_insert_with(Box::default)
            .scared = true;
        let mut on_back_age_locked_baby = test_mob(Species::Panda, -24000, 0);
        on_back_age_locked_baby.extra.age_locked = true;
        on_back_age_locked_baby
            .extra
            .panda
            .get_or_insert_with(Box::default)
            .flags |= horizon_client::mobs::panda::FLAG_ON_BACK;
        // Missing boxed state: `Mob::new` inserts it for a
        // panda, so every mob above carries `Some(..)` and the
        // default's `map_or((false, 0), ..)` calm/flagless
        // answer for a panda whose state was never inserted
        // (a default/loaded `Extra`) was never exercised. It
        // must answer exactly like the calm adult at index 0
        // and the standing cooldown adult at index 2 — never
        // panic, and never invent a scared/on-back/sitting
        // gate from the absent state.
        let mut missing_state_love_ready = test_mob(Species::Panda, 0, 0);
        missing_state_love_ready.extra.panda = None;
        let mut missing_state_cooldown = test_mob(Species::Panda, 6000, 0);
        missing_state_cooldown.extra.panda = None;
        // Non-panda babies against the baby gate running
        // before the species deref: a can-age-up fox cub is
        // passed by that inline gate and an age-locked one
        // falls through it to the species check, but both
        // answers stay `None` — the reorder must never let
        // a non-panda reach the panda gates below it.
        let mut age_locked_fox_baby = test_mob(Species::Fox, -24000, 0);
        age_locked_fox_baby.extra.age_locked = true;
        let mut level = DefaultsOnly {
            mobs: vec![
                test_mob(Species::Panda, 0, 0),
                test_mob(Species::Panda, -24000, 0),
                test_mob(Species::Panda, 6000, 0),
                test_mob(Species::Panda, 0, 600),
                dead,
                removed,
                test_mob(Species::Fox, 0, 0),
                nan_health,
                negative_health,
                scared,
                age_locked_baby,
                on_back,
                other_flags,
                scared_on_back,
                test_mob(Species::Panda, -1, 0),
                age_locked_last_tick,
                sitting_cooldown,
                sitting_love_ready,
                in_water_in_love,
                in_water_love_ready,
                sitting_age_locked_baby,
                rolling_cooldown,
                eating_love_ready,
                eating_cooldown,
                // `in_love` below zero is not in love:
                // `canFallInLove` is `inLove <= 0`, so a
                // negative timer (never armed, or counted past
                // zero) still arms love like index 0.
                test_mob(Species::Panda, 0, -1),
                // The sit gate's remaining cause/blocker
                // pairings (see the three mobs below): love
                // refusal has three causes (cooldown age,
                // in-love timer, age-locked baby) and two
                // blockers (sitting, in water); indices
                // 16/18/20 pin one pairing per cause, these
                // pin the other blocker for each cause, so a
                // refactor special-casing one cause or one
                // blocker cannot reopen sit-and-eat for the
                // rest.
                in_water_cooldown,
                sitting_in_love,
                in_water_age_locked_baby,
                // Love-refusal boundaries, one tick in: the
                // first cooldown tick (`age == 1`, against the
                // love-ready `age == 0` at index 0) and the
                // last in-love tick (`in_love == 1`, against
                // the ready `in_love == 0`/`-1` at indices
                // 0/24) both refuse love but keep the click,
                // exactly like the 6000/600 cases at indices
                // 2/3 — the cached-`age` form must not widen
                // `age == 0` into `age <= 1` or the timer test
                // into `in_love <= 1`.
                test_mob(Species::Panda, 1, 0),
                test_mob(Species::Panda, 0, 1),
                scared_baby,
                on_back_baby,
                scared_age_locked_baby,
                on_back_age_locked_baby,
                missing_state_love_ready,
                missing_state_cooldown,
                test_mob(Species::Fox, -24000, 0),
                age_locked_fox_baby,
            ],
            ..Default::default()
        };
        assert_eq!(level.panda_love_decision(0), Some((0, true)));
        // Baby that can age up: no love decision, so no caller can
        // route it to sit-and-eat off this answer.
        assert_eq!(level.panda_love_decision(1), None);
        assert_eq!(level.panda_love_decision(2), Some((2, false)));
        assert_eq!(level.panda_love_decision(3), Some((3, false)));
        assert_eq!(level.panda_love_decision(4), None);
        assert_eq!(level.panda_love_decision(5), None);
        assert_eq!(level.panda_love_decision(6), None);
        assert_eq!(level.panda_love_decision(7), None);
        assert_eq!(level.panda_love_decision(8), None);
        assert_eq!(level.panda_love_decision(9), None);
        assert_eq!(level.panda_love_decision(10), Some((10, false)));
        assert_eq!(level.panda_love_decision(11), None);
        assert_eq!(level.panda_love_decision(12), Some((12, true)));
        assert_eq!(level.panda_love_decision(13), None);
        assert_eq!(level.panda_love_decision(14), None);
        assert_eq!(level.panda_love_decision(15), Some((15, false)));
        // Sit gate: love-refused sitting/in-water passes the
        // click unconsumed; love-ready sitting/in-water still
        // arms love; rolling cooldown still routes to eat.
        assert_eq!(level.panda_love_decision(16), None);
        assert_eq!(level.panda_love_decision(17), Some((17, true)));
        assert_eq!(level.panda_love_decision(18), None);
        assert_eq!(level.panda_love_decision(19), Some((19, true)));
        assert_eq!(level.panda_love_decision(20), None);
        assert_eq!(level.panda_love_decision(21), Some((21, false)));
        // Eating gates neither branch, and a negative
        // `in_love` timer is love-ready.
        assert_eq!(level.panda_love_decision(22), Some((22, true)));
        assert_eq!(level.panda_love_decision(23), Some((23, false)));
        assert_eq!(level.panda_love_decision(24), Some((24, true)));
        // The sit gate's other blocker for each love-refusal
        // cause: cooldown in water, in-love sitting and
        // age-locked baby in water all pass unconsumed.
        assert_eq!(level.panda_love_decision(25), None);
        assert_eq!(level.panda_love_decision(26), None);
        assert_eq!(level.panda_love_decision(27), None);
        // One tick into cooldown / one tick left in love:
        // love refuses, the standing click is kept.
        assert_eq!(level.panda_love_decision(28), Some((28, false)));
        assert_eq!(level.panda_love_decision(29), Some((29, false)));
        // Scared/on-back cubs pass unconsumed, can-age-up
        // and age-locked alike (gate-order overlaps above).
        assert_eq!(level.panda_love_decision(30), None);
        assert_eq!(level.panda_love_decision(31), None);
        assert_eq!(level.panda_love_decision(32), None);
        assert_eq!(level.panda_love_decision(33), None);
        // Missing boxed state answers calm and flagless:
        // love-ready arms love, cooldown keeps the standing
        // sit-and-eat click.
        assert_eq!(level.panda_love_decision(34), Some((34, true)));
        assert_eq!(level.panda_love_decision(35), Some((35, false)));
        // Non-panda babies pass unconsumed on both sides of
        // the baby gate (see the fox cubs above).
        assert_eq!(level.panda_love_decision(36), None);
        assert_eq!(level.panda_love_decision(37), None);
    }
}
