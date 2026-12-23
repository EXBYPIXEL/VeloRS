//! Bedrock adaptation shim for Horizon `horizon_client::mobs`.
//!
//! Species/flags tables are copied (see `species.rs`/`flags.rs`); the
//! record shapes below mirror upstream `mobs.rs`, but the live Java-client
//! mob tick, goals/brains, renderer model loading and full hurt pipeline
//! are not present in a Bedrock server. Pure helpers gameplay names are
//! implemented from upstream logic; stateful AI entry points are documented
//! adaptation stubs that only maintain the shim records. Not wired into
//! `src/`; see PROVENANCE.md.
use crate::first_person::SwingAnimation;
use crate::gossip::Gossips;
use crate::health::DamageLevel;
use crate::join_seq::{JoinList, JoinSeq, Joined};
use horizon_client_core::who::Who as CoreWho;
use horizon_core::fast_hash::FxHashMap;
use horizon_core::geometry::{Aabb, Vec3};
use horizon_core::nbt::Tag;
use horizon_core::random::{EntityRandom, RandomSource};
use horizon_items::equipment::Equipment;
use horizon_items::item_data::Levels;
use horizon_items::item_data::ModifierRow;
use horizon_items::items::{ItemStack, Items};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

pub mod anim;
pub mod flags;
pub mod model;
pub mod species;
pub use anim::Anim;
pub use flags::Flags;
pub use model::{Part, Polygon};
pub use species::Species;
pub type Who = CoreWho;

pub mod happy_ghast {
    pub const FLYING_SPEED: f64 = 0.05;
    pub const AIR_SPEED: f32 = 0.05 * 5.0 / 3.0;
}
pub mod entity_sounds {
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub enum Selection { #[default] Inherit, None, Named(&'static str) }
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub enum StepSelection { #[default] Inherit, None, Named(&'static str) }
    #[derive(Clone, Debug, Default, PartialEq)]
    pub struct Sounds {
        pub ambient: Selection, pub hurt: Selection, pub death: Selection,
        pub step: StepSelection, pub volume: Option<f32>,
        pub voice_pitch: Option<f32>, pub ambient_interval: Option<i32>,
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Brain { Passive, Chicken, Zombie, Skeleton, Spider, Creeper }

pub mod finalize {
    use super::*;
    pub use horizon_items::equipment::{CHEST, FEET, HEAD, LEGS, MAINHAND, OFFHAND};
    pub const DEFAULT_DROP_CHANCE: f32 = 0.085;
    #[derive(Clone, Copy, Debug, Default, PartialEq)]
    pub struct AttrBounds;
    pub mod gear {
        use horizon_items::item_data::{Levels, trim::Trim};
        pub type LevelsAlias = Levels;
        pub const MAIN: usize = 0; pub const OFF: usize = 1;
        pub const HEAD: usize = 2; pub const CHEST: usize = 3;
        pub const LEGS: usize = 4; pub const FEET: usize = 5;
        #[derive(Clone, Debug, Default, PartialEq)]
        pub struct Gear { pub slots: [Levels; 6], pub trims: [Option<Trim>; 6] }
        impl Gear { pub fn is_empty(&self) -> bool { self.slots.iter().all(|s| s.is_empty()) && self.trims.iter().all(|t| t.is_none()) } }
    }
    pub use gear::Gear;
    pub fn gear_slot(slot: usize) -> usize {
        match slot { MAINHAND => gear::MAIN, OFFHAND => gear::OFF, HEAD => gear::HEAD,
            CHEST => gear::CHEST, LEGS => gear::LEGS, FEET => gear::FEET, _ => gear::HEAD }
    }
    pub fn item_stack(m: &Mob, slot: usize) -> Option<ItemStack> {
        let mut stack = m.extra.equipment.get(slot)?.clone();
        if let Some(g) = &m.extra.gear {
            let gs = gear_slot(slot);
            if !g.slots[gs].is_empty() { stack.data_mut().enchantments = g.slots[gs].clone(); }
            if g.trims[gs].is_some() { stack.data_mut().trim = g.trims[gs].clone(); }
        }
        Some(stack)
    }
    pub fn set_item_stack(m: &mut Mob, slot: usize, stack: ItemStack) {
        let levels = stack.enchantments().to_vec();
        let trim = stack.data().and_then(|d| d.trim.clone());
        m.extra.set_slot_stack(slot, Some(stack));
        let gs = gear_slot(slot);
        if levels.is_empty() && trim.is_none() {
            if let Some(g) = &mut m.extra.gear { g.slots[gs].clear(); g.trims[gs] = None; }
        } else {
            let g = m.extra.gear.get_or_insert_with(Box::default);
            g.slots[gs] = levels; g.trims[gs] = trim;
        }
    }
    pub fn set_item(m: &mut Mob, slot: usize, id: &str) {
        if slot == horizon_items::equipment::SADDLE { m.extra.saddled = true; return; }
        if slot > HEAD { return; }
        m.extra.set_slot_stack(slot, Some(ItemStack::new(id, 1)));
        if let Some(g) = &mut m.extra.gear { let gs = gear_slot(slot); g.slots[gs].clear(); g.trims[gs] = None; }
    }
    pub fn set_slot_enchantments(m: &mut Mob, slot: usize, levels: Levels) {
        let gs = gear_slot(slot);
        if levels.is_empty() {
            if let Some(g) = &mut m.extra.gear { g.slots[gs].clear(); g.trims[gs] = None; if g.is_empty() { m.extra.gear = None; } }
        } else {
            let g = m.extra.gear.get_or_insert_with(Box::default);
            g.slots[gs] = levels; g.trims[gs] = None;
        }
    }
    pub fn slot_enchantments(m: &Mob, slot: usize) -> Levels {
        m.extra.gear.as_ref().map_or_else(Vec::new, |g| g.slots[gear_slot(slot)].clone())
    }
    pub fn set_drop_chance(m: &mut Mob, slot: usize, chance: f32) {
        if slot >= 8 { return; }
        let chances = m.extra.drop_chances.get_or_insert_with(|| Box::new([DEFAULT_DROP_CHANCE; 8]));
        chances[slot] = chance;
    }
    pub fn stored_drop_chance(m: &Mob, slot: usize) -> f32 {
        m.extra.drop_chances.as_ref().and_then(|c| c.get(slot).copied()).unwrap_or(DEFAULT_DROP_CHANCE)
    }
    pub fn mob_spawn(m: &mut Mob, random: &mut impl RandomSource) {
        // Adapted: upstream stores a follow-range modifier; shim folds the
        // same triangle draw into attrs and draws left-handedness.
        let bonus = random.triangle(0.0, 0.11485);
        m.attrs.follow_range *= 1.0 + bonus;
        m.extra.left_handed = random.next_float() < 0.05;
    }
}

#[derive(Clone, Debug)]
pub struct MobType {
    pub shadow: Option<(f32, f32)>, pub id: String, pub species: Species,
    pub width: f64, pub height: f64, pub eye_height: f64, pub category: String,
    pub max_health: f32, pub speed: f64, pub flying_speed: f64,
    pub attack_damage: f32, pub attack_knockback: f64, pub follow_range: f64,
    pub step_height: f64, pub armor: f32, pub armor_toughness: f32,
    pub knockback_resistance: f64, pub jump_strength: f64,
    pub attributes: Arc<HashMap<String, f64>>,
    pub item_stack_limits: Arc<HashMap<String, u32>>,
    pub attribute_bounds: finalize::AttrBounds, pub gravity: f64,
    pub safe_fall_distance: f64, pub fall_damage_multiplier: f64,
    pub water_efficiency: f64, pub water_slowdown: f32, pub air_speed: f32,
    pub baby_scale: f64, pub head_rot_speed: f32, pub max_head_x_rot: f32,
    pub max_head_y_rot: f32, pub ambient_interval: i32, pub flags: Flags,
    pub model: Arc<Part>, pub layers: FxHashMap<String, Arc<Part>>,
    pub texture: String, pub brain: Brain, pub anim: Anim,
    pub sounds: [&'static str; 3], pub sound_overrides: entity_sounds::Sounds,
    pub food: Arc<[String]>, pub tempt: Arc<[String]>,
    pub passenger_attachments: Vec<[f32; 3]>,
}
impl MobType {
    pub fn inventory_stack_limit(&self, stack: &ItemStack) -> u32 {
        stack.own_max_stack_size()
            .or_else(|| self.item_stack_limits.get(stack.item.as_ref()).copied())
            .unwrap_or(64)
    }
    pub fn layer(&self, key: &str) -> Option<&Arc<Part>> { self.layers.get(key) }
    pub fn is_enemy(&self) -> bool {
        self.category == "monster" && !matches!(self.species,
            Species::ZombieHorse | Species::CamelHusk | Species::ZombieNautilus | Species::SulfurCube)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Attrs {
    pub speed: f64, pub attack_damage: f32, pub attack_knockback: f64,
    pub max_health: f32, pub follow_range: f64, pub knockback_resistance: f64,
    pub spawn_reinforcements: f64, pub jump_strength: f64,
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Fluids { pub in_water: bool, pub in_lava: bool, pub water: f64, pub lava: f64 }

pub mod ai {
    use super::*;
    #[derive(Clone, Debug, Default, PartialEq)]
    pub struct Ai {
        pub target: Option<Who>, pub last_hurt_by: Option<Who>,
        pub last_hurt_by_time: i32, pub last_hurt_by_player: i32,
        pub zza: f32, pub home: Option<[i32; 3]>, pub home_radius: i32,
        pub nav_target: Option<[i32; 3]>,
    }
    impl Ai {
        pub fn restore_home(&mut self, reference: [i32; 3], radius: i32) {
            self.home = Some(reference); self.home_radius = radius;
        }
    }
    pub fn can_age_up(m: &Mob) -> bool {
        m.is_baby() && !m.extra.age_locked
            && !matches!(m.species(), Species::SkeletonHorse | Species::ZombieHorse)
    }
    pub fn age_up(m: &mut Mob, seconds: i32, forced: bool) {
        let before = m.extra.age;
        let grown = (before + seconds.saturating_mul(20)).min(0);
        m.extra.age = grown;
        if forced {
            m.extra.forced_age += grown - before;
            if m.extra.forced_age_timer == 0 { m.extra.forced_age_timer = 40; }
        }
        if m.extra.age == 0 { m.extra.age = m.extra.forced_age; }
    }
}

pub mod leash {
    use super::*;
    pub const ELASTIC: f64 = 6.0; pub const SNAP: f64 = 12.0;
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Holder { Player, Mob(u32), Boat(u32), Knot([i32; 3]) }
    impl Holder {
        pub fn who(self) -> Option<Who> {
            match self { Self::Player => Some(Who::Player), Self::Mob(id) => Some(Who::Mob(id)), _ => None }
        }
    }
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Pending { Uuid([i32; 4]), Knot([i32; 3]) }
    pub fn to_nbt(holder: Holder, uuid: Option<[i32; 4]>) -> Option<Tag> {
        match holder {
            Holder::Knot(p) => Some(Tag::IntArray(p.to_vec())),
            _ => uuid.map(|u| Tag::compound([("UUID", Tag::IntArray(u.to_vec()))])),
        }
    }
    pub fn pending_from_nbt(tag: &Tag) -> Option<Pending> {
        match tag {
            Tag::IntArray(v) if v.len() == 3 => Some(Pending::Knot([v[0], v[1], v[2]])),
            _ => tag.get("UUID").and_then(|t| match t {
                Tag::IntArray(v) if v.len() == 4 => Some(Pending::Uuid([v[0], v[1], v[2], v[3]])),
                _ => None,
            }),
        }
    }
}

pub mod allay {
    use super::*;
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct GlobalPos { pub dimension: &'static str, pub pos: [i32; 3] }
    impl GlobalPos {
        pub fn is_close_enough(&self, dimension: &str, pos: [i32; 3], max: i32) -> bool {
            self.dimension == dimension && (0..3).all(|i| (self.pos[i] - pos[i]).abs() <= max)
        }
    }
    #[derive(Clone, Debug, Default, PartialEq)]
    pub struct State {
        pub inventory: Option<ItemStack>, pub pickup_cooldown: Option<i32>,
        pub noteblock: Option<GlobalPos>, pub liked_player_ttl: Option<i64>,
        pub jukebox: Option<[i32; 3]>,
    }
    impl State {
        pub fn room(&self, stack: &ItemStack, max: u32) -> u32 {
            let max = max.min(99);
            match &self.inventory {
                None => max,
                Some(held) if held.same_item_same_components(stack) => max.saturating_sub(held.count),
                Some(_) => 0,
            }
        }
        pub fn add(&mut self, stack: ItemStack, max: u32) -> u32 {
            let taken = stack.count.min(self.room(&stack, max));
            if taken == 0 { return 0; }
            match &mut self.inventory {
                Some(held) => held.count += taken,
                None => { let mut s = stack; s.count = taken; self.inventory = Some(s); }
            }
            taken
        }
        pub fn take(&mut self, count: u32) -> Option<ItemStack> {
            let held = self.inventory.as_mut()?;
            let taken = count.min(held.count);
            if taken == 0 { return None; }
            let mut out = held.clone(); out.count = taken;
            held.count -= taken;
            if held.count == 0 { self.inventory = None; }
            Some(out)
        }
    }
    pub fn set_pickup_cooldown(m: &mut Mob, ticks: Option<i32>) {
        if let Some(st) = &mut m.extra.allay { st.pickup_cooldown = ticks; }
    }
    pub fn considers_item_equal(held: &ItemStack, candidate: &ItemStack) -> bool {
        held.item == candidate.item && held.potion() == candidate.potion()
    }
    pub fn pickup_reach(bounds: Aabb) -> Aabb { bounds.inflate(Vec3::new(1.0, 1.0, 1.0)) }
    pub fn inventory(m: &Mob) -> Option<&ItemStack> {
        m.extra.allay.as_ref().and_then(|st| st.inventory.as_ref())
    }
    pub fn noteblock_deposit(m: &mut Mob, dimension: &str, is_note_block: impl Fn([i32; 3]) -> bool) -> Option<[f64; 3]> {
        let st = m.extra.allay.as_mut()?;
        let liked = st.noteblock?;
        let at = [m.position.x.floor() as i32, m.position.y.floor() as i32, m.position.z.floor() as i32];
        if liked.is_close_enough(dimension, at, 1024) && is_note_block(liked.pos) && m.extra.ints[2] > 0 {
            Some([f64::from(liked.pos[0]) + 0.5, f64::from(liked.pos[1]) + 1.5, f64::from(liked.pos[2]) + 0.5])
        } else { st.noteblock = None; None }
    }
}

pub mod panda {
    use super::*;
    pub const LAZY: u8 = 1; pub const WORRIED: u8 = 2; pub const PLAYFUL: u8 = 3;
    pub const WEAK: u8 = 5; pub const AGGRESSIVE: u8 = 6;
    pub const FLAG_SNEEZE: u8 = 2; pub const FLAG_ROLL: u8 = 4;
    pub const FLAG_SIT: u8 = 8; pub const FLAG_ON_BACK: u8 = 16;
    #[derive(Clone, Debug, Default, PartialEq)]
    pub struct State {
        pub flags: u8, pub unhappy: i32, pub sneeze: i32, pub eat: i32,
        pub got_bamboo: bool, pub did_bite: bool, pub roll_counter: i32,
        pub scared: bool, pub food_near: bool, pub food_at: Option<[f64; 3]>,
        pub held_count: u32,
    }
    fn state(m: &mut Mob) -> &mut State { m.extra.panda.get_or_insert_with(Box::default) }
    fn gene(m: &Mob) -> u8 { if m.extra.variant == m.extra.variant2 || m.extra.variant2 == 0 { m.extra.variant } else { m.extra.variant } }
    pub fn is_sitting(m: &Mob) -> bool { m.extra.panda.as_ref().is_some_and(|s| s.flags & FLAG_SIT != 0) }
    pub fn can_perform_action(m: &Mob, thundering: bool) -> bool {
        let Some(s) = &m.extra.panda else { return true };
        s.flags & FLAG_ON_BACK == 0 && !(gene(m) == WORRIED && thundering)
            && s.eat == 0 && s.flags & FLAG_ROLL == 0 && s.flags & FLAG_SIT == 0
    }
    pub fn try_to_sit(m: &mut Mob) {
        if m.fluids.in_water { return; }
        m.ai.zza = 0.0; m.nav_stop(); state(m).flags |= FLAG_SIT;
    }
    pub fn got_bamboo(m: &Mob) -> bool { m.extra.panda.as_ref().is_some_and(|s| s.got_bamboo) }
    pub fn get_up(m: &mut Mob) -> bool {
        let s = state(m); let was = s.flags & FLAG_ON_BACK != 0; s.flags &= !FLAG_ON_BACK; was
    }
    pub fn start_eating(m: &mut Mob) { state(m).eat = 1; }
    pub fn scared(m: &Mob) -> bool { m.extra.panda.as_ref().is_some_and(|s| s.scared) }
    pub fn hold(m: &mut Mob, item: &str, count: u32, guaranteed: bool) {
        finalize::set_item(m, finalize::MAINHAND, item);
        if guaranteed { finalize::set_drop_chance(m, finalize::MAINHAND, 2.0); }
        state(m).held_count = count;
    }
    pub fn set_food(m: &mut Mob, near: bool, at: Option<[f64; 3]>) {
        let s = state(m); s.food_near = near; s.food_at = at;
    }
    pub fn held_count(m: &Mob) -> u32 {
        m.extra.panda.as_ref().map_or(1, |s| s.held_count.max(1))
    }
}

pub mod piglin {
    use super::*;
    pub const ADMIRE: i32 = 119; pub const ATE_RECENTLY: i32 = 200;
    pub const BARTERING_ITEM: &str = "minecraft:gold_ingot";
    #[derive(Clone, Debug, Default, PartialEq)]
    pub struct Memories {
        pub brain_tick: u32, pub seen_admire: i32, pub admire_disabled: i32,
        pub hit_stop: bool, pub ate_recently: i32, pub reach_time: Option<i32>,
        pub walk_off: i32, pub angry_at: Option<Who>, pub cannot_hunt: bool,
        pub hunt_wait: i32, pub hurt_wait: i32,
    }
    impl Memories {
        pub fn admire_seen(&mut self, holding: bool, nearest: Option<f64>, loved: bool) {
            let absent = self.seen_admire == 0;
            if !absent && !holding {
                match nearest {
                    Some(d) if d < 81.0 => match self.reach_time {
                        None => self.reach_time = Some(0),
                        Some(t) if t > 200 => { self.seen_admire = 0; self.reach_time = None; self.walk_off = 200; }
                        Some(t) => self.reach_time = Some(t + 1),
                    },
                    _ => self.seen_admire = 0,
                }
            }
            if absent && loved && self.admire_disabled == 0 && self.walk_off == 0 {
                self.seen_admire = ADMIRE;
            }
        }
    }
    pub fn hold_in_offhand(m: &mut Mob, stack: ItemStack) {
        if stack.item.as_ref() != BARTERING_ITEM { m.persistent = true; }
        finalize::set_item_stack(m, finalize::OFFHAND, stack);
        finalize::set_drop_chance(m, finalize::OFFHAND, 2.0);
    }
    pub fn eat(m: &mut Mob) { m.extra.piglin.ate_recently = ATE_RECENTLY; }
    pub fn has_eaten_recently(m: &Mob) -> bool { m.extra.piglin.ate_recently > 0 }
    pub fn stop_admiring(m: &mut Mob) {
        if m.extra.off_hand_id().is_none() { return; }
        m.extra.using_item = 0; m.extra.piglin.hit_stop = true;
        // Upstream also queues MobEvent::FinishAdmiring; shim has no outbox.
    }
}

pub mod villager {
    use super::*;
    pub const NONE: u8 = 0; pub const NITWIT: u8 = 11;
    #[derive(Clone, Debug, Default, PartialEq, Eq)]
    pub enum ProfessionState {
        #[default] None, Vanilla(u8), Unresolved(String),
        Registered { id: Arc<str>, slot: u16 },
    }
    impl ProfessionState {
        pub fn from_index(index: u8) -> Self { if index == 0 { Self::None } else { Self::Vanilla(index) } }
        pub fn from_id(id: &str) -> Self {
            let bare = id.strip_prefix("minecraft:").unwrap_or(id);
            match ResolvedProfessions::vanilla().find(bare) {
                Some(i) => Self::from_index(i), None => Self::Unresolved(id.to_owned()),
            }
        }
        pub fn index(&self) -> Option<u8> {
            match self { Self::None => Some(0), Self::Vanilla(i) => Some(*i), _ => None }
        }
        pub fn id(&self) -> String {
            match self {
                Self::None => "minecraft:none".into(),
                Self::Vanilla(i) => format!("minecraft:{}", ResolvedProfessions::vanilla().get(*i).id),
                Self::Unresolved(s) => s.clone(),
                Self::Registered { id, .. } => id.to_string(),
            }
        }
    }
    #[derive(Clone, Debug, Default, PartialEq)]
    pub struct Profession {
        pub id: String, pub trade_set: Option<String>, pub render_index: u8,
        pub secondary_blocks: HashSet<String>, pub requested: Vec<String>,
        pub sound: Option<Arc<str>>,
    }
    #[derive(Clone, Debug, PartialEq)]
    pub struct ResolvedProfessions { entries: Vec<Profession> }
    impl Default for ResolvedProfessions { fn default() -> Self { Self::vanilla() } }
    impl ResolvedProfessions {
        pub fn vanilla() -> Self {
            let ids = ["none","armorer","butcher","cartographer","cleric","farmer","fisherman",
                "fletcher","leatherworker","librarian","mason","nitwit","shepherd","toolsmith","weaponsmith"];
            let mut entries: Vec<Profession> = ids.iter().enumerate().map(|(i, id)| Profession {
                id: (*id).into(), render_index: i as u8, ..Default::default()
            }).collect();
            entries[5].requested = ["minecraft:wheat","minecraft:wheat_seeds","minecraft:beetroot_seeds","minecraft:bone_meal"]
                .iter().map(|s| (*s).into()).collect();
            entries[5].secondary_blocks.insert("minecraft:farmland".into());
            Self { entries }
        }
        pub fn entries(&self) -> &[Profession] { &self.entries }
        pub fn get(&self, index: u8) -> &Profession { &self.entries[usize::from(index) % self.entries.len()] }
        pub fn find(&self, name: &str) -> Option<u8> {
            let bare = name.strip_prefix("minecraft:").unwrap_or(name);
            self.entries.iter().position(|p| p.id == bare).map(|i| i as u8)
        }
        pub fn entry(&self, index: usize) -> Option<&Profession> { self.entries.get(index) }
        pub fn resolve(&self, id: &str) -> Option<usize> { self.find(id).map(usize::from) }
        pub fn state_index(&self, state: &ProfessionState) -> Option<usize> {
            match state {
                ProfessionState::None => Some(0),
                ProfessionState::Vanilla(i) if usize::from(*i) < self.entries.len() => Some(usize::from(*i)),
                ProfessionState::Vanilla(_) => None,
                ProfessionState::Unresolved(s) => self.resolve(s),
                ProfessionState::Registered { id, .. } => self.resolve(id),
            }
        }
        pub fn state(&self, index: usize) -> Option<ProfessionState> {
            let p = self.entry(index)?;
            if index < 15 { Some(ProfessionState::from_index(index as u8)) }
            else { Some(ProfessionState::Registered { id: Arc::from(p.id.as_str()), slot: index as u16 }) }
        }
    }
    #[derive(Clone, Debug, Default, PartialEq)]
    pub struct Seen {
        pub invisible: bool, pub crouching: bool, pub armor: [Option<Arc<str>>; 4],
        pub gossips: Gossips, pub last_gossip_time: i64, pub food_points: i32,
        pub last_slept: Option<i64>, pub golem_detected: bool,
    }
    #[derive(Clone, Debug, Default, PartialEq)]
    pub struct Ext {
        pub raid: u8, pub raid_wave: bool, pub gossips: Gossips,
        pub last_traded_player: Option<[i32; 4]>, pub last_gossip_time: i64,
        pub last_gossip_decay: i64, pub food_level: i32, pub inventory: Vec<ItemStack>,
        pub last_slept: Option<i64>, pub sleeping_pos: Option<[i32; 3]>,
        pub golem_until: i64, pub pending_hurt_by: Vec<(Who, Option<[i32; 4]>)>,
        pub may_continue_sleeping: Option<bool>, pub data_finalized: bool,
        pub lobotomized: Option<bool>,
        // Brain-memory adaptation fields (upstream brain memories omitted).
        pub bonemeal_crop: Option<[i32; 3]>, pub bonemeal_next_work: i64,
        pub wanted_item: Option<[f64; 3]>, pub scan_items: bool,
    }
    impl Ext {
        pub fn stamp_pending_hurt_by_player(&mut self, uuid: [i32; 4]) {
            if let Some((_, slot)) = self.pending_hurt_by.iter_mut().rev()
                .find(|(who, slot)| *who == Who::Player && slot.is_none()) { *slot = Some(uuid); }
        }
        pub fn food_in_inventory(&self, items: &Items) -> i32 {
            self.inventory.iter().map(|s| food_points(items, &s.item) * s.count as i32).sum()
        }
        pub fn has_excess_food(&self, items: &Items) -> bool { self.food_in_inventory(items) >= 24 }
        pub fn wants_more_food(&self, items: &Items) -> bool { self.food_in_inventory(items) < 12 }
        pub fn eat_and_digest(&mut self, items: &Items) {
            if self.food_level < 12 {
                let mut i = 0;
                while self.food_level < 12 && i < self.inventory.len() {
                    let points = food_points(items, &self.inventory[i].item);
                    if points <= 0 { i += 1; continue; }
                    self.food_level += points;
                    self.inventory[i].count -= 1;
                    if self.inventory[i].count == 0 { self.inventory.remove(i); } else { i += 1; }
                }
            }
            self.food_level -= 12;
        }
        pub fn can_add(&self, stack: &ItemStack, max_stack: u32) -> bool {
            self.inventory.len() < 8 || self.inventory.iter().any(|s|
                s.same_item_same_components(stack) && s.count < max_stack)
        }
        pub fn add_item(&mut self, mut stack: ItemStack, max_stack: u32) -> Option<ItemStack> {
            for held in &mut self.inventory {
                if stack.count == 0 { break; }
                if held.same_item_same_components(&stack) && held.count < max_stack {
                    let moved = (max_stack - held.count).min(stack.count);
                    held.count += moved; stack.count -= moved;
                }
            }
            while stack.count > 0 && self.inventory.len() < 8 {
                let moved = max_stack.min(stack.count);
                let mut part = stack.clone(); part.count = moved;
                self.inventory.push(part); stack.count -= moved;
            }
            (stack.count > 0).then_some(stack)
        }
        pub fn remove_item(&mut self, item: &str, mut count: u32) {
            let mut i = 0;
            while count > 0 && i < self.inventory.len() {
                if self.inventory[i].item.as_ref() == item {
                    let removed = count.min(self.inventory[i].count);
                    self.inventory[i].count -= removed; count -= removed;
                    if self.inventory[i].count == 0 { self.inventory.remove(i); continue; }
                }
                i += 1;
            }
        }
        pub fn count_item(&self, item: &str) -> u32 {
            self.inventory.iter().filter(|s| s.item.as_ref() == item).map(|s| s.count).sum()
        }
        pub fn take_half_stack(&mut self, wanted: impl Fn(&str) -> bool, max_stack: u32) -> Option<ItemStack> {
            let i = self.inventory.iter().position(|s| wanted(&s.item)
                && (s.count > max_stack / 2 || s.count > 24))?;
            let count = self.inventory[i].count;
            let taken = if count > max_stack / 2 { count / 2 } else { count - 24 };
            let mut out = self.inventory[i].clone(); out.count = taken;
            self.inventory[i].count -= taken;
            if self.inventory[i].count == 0 { self.inventory.remove(i); }
            Some(out)
        }
        pub fn wants_golem(&self, now: i64) -> bool {
            self.last_slept.is_some_and(|t| now - t < 24000) && now >= self.golem_until
        }
        pub fn can_gossip(&self, now: i64) -> bool {
            now < self.last_gossip_time || now >= self.last_gossip_time + 1200
        }
    }
    pub fn sleeping(m: &Mob) -> bool {
        matches!(m.species(), Species::Villager | Species::WanderingTrader) && m.extra.ints[1] != 0
    }
    pub fn ext(m: &Mob) -> Option<&Ext> { m.extra.villager.as_deref() }
    pub fn ext_mut(m: &mut Mob) -> &mut Ext { m.extra.villager.get_or_insert_with(Box::default) }
    pub fn food_points(items: &Items, item: &str) -> i32 { items.villager_food(item).unwrap_or(0) }
    pub fn farmer_items() -> &'static [&'static str] {
        &["minecraft:wheat", "minecraft:wheat_seeds", "minecraft:beetroot_seeds", "minecraft:bone_meal"]
    }
    pub fn requested_items<'a>(m: &Mob, table: &'a ResolvedProfessions) -> &'a [String] {
        table.state_index(&m.extra.profession).and_then(|i| table.entry(i))
            .map_or(&[], |p| p.requested.as_slice())
    }
    pub fn is_farmer(m: &Mob) -> bool { m.extra.profession.id() == "minecraft:farmer" }
    pub struct Meeting {
        pub thrown: Vec<ItemStack>, pub from: Vec3, pub eye: f64, pub to: Vec3,
        pub gossiped: bool, pub new_gossip: usize,
    }
    pub fn meet(mobs: &mut JoinList<Mob>, a: usize, b: usize, now: i64, items: &Items, table: &ResolvedProfessions) -> Meeting {
        let from = mobs[a].position; let eye = mobs[a].eye_y(); let to = mobs[b].position;
        let mut thrown = Vec::new(); let mut gossiped = false; let mut new_gossip = 0;
        if a != b {
            // Gossip transfer b -> a (adapted borrow split via clone of source).
            let can = ext(&mobs[a]).is_none_or(|e| e.can_gossip(now))
                && ext(&mobs[b]).is_none_or(|e| e.can_gossip(now));
            if can {
                let source = ext(&mobs[b]).map(|e| e.gossips.clone()).unwrap_or_default();
                let mut random = mobs[a].random.clone();
                {
                    let ea = ext_mut(&mut mobs[a]);
                    new_gossip = ea.gossips.transfer_from(&source, &mut random, 10);
                    ea.last_gossip_time = now;
                }
                mobs[a].random = random;
                ext_mut(&mut mobs[b]).last_gossip_time = now;
                gossiped = true;
            }
            let a_farmer = is_farmer(&mobs[a]);
            let a_excess = ext(&mobs[a]).is_some_and(|e| e.has_excess_food(items));
            let b_wants = ext(&mobs[b]).is_none_or(|e| e.wants_more_food(items));
            if a_excess && (a_farmer || b_wants) {
                if let Some(s) = ext_mut(&mut mobs[a]).take_half_stack(|id| food_points(items, id) > 0, 64) { thrown.push(s); }
            }
            if a_farmer && ext(&mobs[a]).is_some_and(|e| e.count_item("minecraft:wheat") > 32) {
                if let Some(s) = ext_mut(&mut mobs[a]).take_half_stack(|id| id == "minecraft:wheat", 64) { thrown.push(s); }
            }
            let b_requested: Vec<String> = requested_items(&mobs[b], table).to_vec();
            let a_requested: Vec<String> = requested_items(&mobs[a], table).to_vec();
            if let Some(s) = ext_mut(&mut mobs[a]).take_half_stack(
                |id| b_requested.iter().any(|r| r == id) && !a_requested.iter().any(|r| r == id), 64) {
                thrown.push(s);
            }
        }
        Meeting { thrown, from, eye, to, gossiped, new_gossip }
    }
    pub fn golem_summoners(mobs: &[Mob], i: usize, now: i64, needed: usize) -> Option<Vec<usize>> {
        if !ext(&mobs[i]).is_some_and(|e| e.wants_golem(now)) { return None; }
        let area = mobs[i].bounds().inflate(Vec3::new(10.0, 10.0, 10.0));
        let near: Vec<usize> = mobs.iter().enumerate()
            .filter(|(_, m)| m.species() == Species::Villager && !m.removed && m.bounds().intersects(area))
            .map(|(j, _)| j).collect();
        let wanting = near.iter().filter(|&&j| ext(&mobs[j]).is_some_and(|e| e.wants_golem(now))).count();
        (wanting >= needed).then(|| near.into_iter().take(5).collect())
    }
    pub fn summon_golem<R: RandomSource, T>(_l: &MobWorld, start: [i32; 3], random: &mut R,
        mut create: impl FnMut(&mut R, Vec3, f32) -> T) -> Option<T> {
        // Adaptation stub: shim MobWorld has no blocks/facts, so upstream's
        // floor/obstruction search is omitted; first candidate is created.
        let dx = random.next_int_bound(17).unwrap_or(8) - 8;
        let dz = random.next_int_bound(17).unwrap_or(8) - 8;
        let yaw = random.next_float() * 360.0;
        Some(create(random, Vec3::new(f64::from(start[0] + dx) + 0.5, f64::from(start[1]), f64::from(start[2] + dz) + 0.5), yaw))
    }
    pub fn finalize_summoned_golem(m: &mut Mob, random: &mut impl RandomSource) {
        finalize::mob_spawn(m, random);
    }
}

pub mod villager_brain {
    use super::*;
    pub fn bonemeal_grown(m: &mut Mob, now: i64, crop: Option<[i32; 3]>) {
        let e = villager::ext_mut(m); e.bonemeal_crop = crop;
        if crop.is_some() { e.bonemeal_next_work = now + 40; }
    }
    pub fn golem_detected(m: &mut Mob, now: i64) { villager::ext_mut(m).golem_until = now + 600; }
    pub fn take_item_scan(m: &mut Mob) -> bool {
        match &mut m.extra.villager { Some(e) => std::mem::take(&mut e.scan_items), None => false }
    }
    pub fn set_wanted_item(m: &mut Mob, at: Option<[f64; 3]>) { villager::ext_mut(m).wanted_item = at; }
    pub fn murder_witnesses(m: &mut Mob, w: &MobWorld) -> Vec<u32> {
        // Adaptation: no brain visible-mob list in shim; alive villagers in
        // the snapshot other than the victim are witnesses (no visibility).
        w.others.iter().filter(|s| s.species == Species::Villager && s.alive && !s.removed && s.id != m.id)
            .map(|s| s.id).collect()
    }
}

pub mod equip {
    use super::*;
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub enum Slot { MainHand, OffHand, Feet, Legs, Chest, Head }
    impl Slot {
        /// The `horizon_core::equipment_slot::EquipmentSlot` this
        /// six-slot subset names; that module is the single owner of
        /// slot names, armour membership and slot groups.
        pub fn equipment_slot(self) -> horizon_core::equipment_slot::EquipmentSlot {
            use horizon_core::equipment_slot::EquipmentSlot as E;
            match self { Self::MainHand => E::MainHand, Self::OffHand => E::OffHand,
                Self::Feet => E::Feet, Self::Legs => E::Legs, Self::Chest => E::Chest,
                Self::Head => E::Head }
        }
        pub fn is_armor(self) -> bool { self.equipment_slot().is_armor() }
        pub fn name(self) -> &'static str { self.equipment_slot().name() }
        pub fn index(self) -> usize { self as usize }
    }
    pub struct Equippable<'a> { pub slot: &'static str, allowed: Option<&'a HashSet<String>> }
    impl Equippable<'_> {
        pub fn allows(&self, kind: &str) -> bool {
            self.allowed.is_none_or(|set| set.contains(kind))
        }
    }
    pub fn equippable<'a>(items: &'a Items, stack: &'a ItemStack) -> Option<Equippable<'a>> {
        if stack.carries_component(items.get(&stack.item), "!minecraft:equippable") { return None; }
        if let Some(tag) = stack.data().and_then(|d| d.other("minecraft:equippable")) {
            if let Some(slot) = tag.get("slot") {
                if let Tag::String(s) = slot {
                    if let Some(name) = horizon_items::equipment::canonical_slot_name(
                        &s.to_string_lossy(),
                    ) {
                        return Some(Equippable { slot: name, allowed: None });
                    }
                }
            }
            return None;
        }
        let info = items.get(&stack.item)?;
        let slot = horizon_items::equipment::canonical_slot_name(
            info.equip_slot.as_deref()?,
        )?;
        Some(Equippable { slot, allowed: info.equip_allowed.as_ref() })
    }
    pub fn equippable_in_slot(items: &Items, _tags: &HashMap<String, HashSet<String>>,
        stack: &ItemStack, slot: &str, kind: &str) -> bool {
        match equippable(items, stack) {
            None => slot == "mainhand",
            Some(e) => e.slot == slot && e.allows(kind),
        }
    }
    pub fn slot_for(equip_slot: Option<&str>) -> Option<Slot> {
        use horizon_core::equipment_slot::EquipmentSlot as E;
        // Body/saddle are real equipment slots but outside this
        // six-slot mob subset, so they (and unknown names) map to None.
        match equip_slot {
            None => Some(Slot::MainHand),
            Some(name) => match E::from_name(name)? {
                E::MainHand => Some(Slot::MainHand), E::OffHand => Some(Slot::OffHand),
                E::Feet => Some(Slot::Feet), E::Legs => Some(Slot::Legs),
                E::Chest => Some(Slot::Chest), E::Head => Some(Slot::Head),
                E::Body | E::Saddle => None,
            },
        }
    }
    pub fn attribute_with(modifiers: &[ModifierRow], attribute: &str, base: f64, slot: Slot) -> f64 {
        let mut value = base;
        for m in modifiers.iter().filter(|m| m.attribute == attribute) {
            let applies = slot.equipment_slot().in_group(&m.slot);
            if !applies { continue; }
            value += match m.operation.as_str() {
                "add_multiplied_base" => m.amount * base,
                "add_multiplied_total" => m.amount * value,
                _ => m.amount,
            };
        }
        value
    }
    #[derive(Clone, Copy, Debug, Default, PartialEq)]
    pub struct Facts {
        pub armor: f64, pub armor_toughness: f64, pub attack_damage: f64,
        pub enchantments: usize, pub damage: i32, pub custom_name: bool,
        pub prevents_armor_change: bool,
    }
    fn equal(new: &Facts, cur: &Facts) -> bool {
        if new.enchantments != cur.enchantments { return new.enchantments > cur.enchantments; }
        if new.damage != cur.damage { return new.damage < cur.damage; }
        new.custom_name && !cur.custom_name
    }
    pub fn can_replace_current_item(new: &Facts, current: Option<&Facts>, slot: Slot,
        preferred: Option<(bool, bool)>) -> bool {
        let Some(cur) = current else { return true };
        if slot.is_armor() {
            if cur.prevents_armor_change { return false; }
            if new.armor != cur.armor { return new.armor > cur.armor; }
            if new.armor_toughness != cur.armor_toughness { return new.armor_toughness > cur.armor_toughness; }
            return equal(new, cur);
        }
        if slot == Slot::MainHand {
            if let Some((new_pref, cur_pref)) = preferred {
                if new_pref != cur_pref { return new_pref; }
            }
            if new.attack_damage != cur.attack_damage { return new.attack_damage > cur.attack_damage; }
            return equal(new, cur);
        }
        false
    }
    pub fn preferred_weapon_tag(species: Species) -> Option<&'static str> {
        match species {
            Species::Skeleton | Species::Stray | Species::Bogged | Species::Parched =>
                Some("minecraft:skeleton_preferred_weapons"),
            Species::Drowned => Some("minecraft:drowned_preferred_weapons"),
            _ => None,
        }
    }
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct ItemTags { pub spear: bool, pub egg: bool, pub disliked_weapon: bool }
    pub fn wants_to_pick_up(species: Species, baby: bool, passenger: bool, item: &str, tags: ItemTags) -> bool {
        let zombie = matches!(species, Species::Zombie | Species::Husk | Species::Drowned | Species::ZombieVillager);
        let skeleton = matches!(species, Species::Skeleton | Species::Stray | Species::Bogged | Species::Parched | Species::WitherSkeleton);
        if !(zombie || skeleton || species == Species::ZombifiedPiglin || species == Species::PiglinBrute) { return false; }
        if species == Species::PiglinBrute { return item == "minecraft:golden_axe"; }
        if (skeleton || species == Species::Drowned) && tags.spear { return false; }
        if zombie && item == "minecraft:glow_ink_sac" { return false; }
        if (zombie || species == Species::ZombifiedPiglin) && baby && passenger && tags.egg { return false; }
        if species == Species::WitherSkeleton && tags.disliked_weapon { return false; }
        true
    }
}

pub mod fox {
    use super::*;
    pub fn set_item_at(m: &mut Mob, at: Option<[f64; 3]>) { m.extra.point = at; }
    pub fn can_hold_item(m: &Mob, item_is_food: bool, held_is_food: bool) -> bool {
        m.extra.main_hand_id().is_none() || (m.extra.ints[1] > 0 && item_is_food && !held_is_food)
    }
    pub fn took_item(m: &mut Mob) { m.extra.ints[1] = 0; }
}
pub mod dolphin {
    use super::*;
    pub fn set_item_at(m: &mut Mob, at: Option<[f64; 3]>) { m.extra.point = at; }
}
pub mod riders {
    use horizon_core::geometry::Vec3;
    pub fn seat(attachment: [f64; 3], rider_offset: f64, at: Vec3, yaw: f32) -> Vec3 {
        let rotated = Vec3::new(attachment[0], attachment[1], attachment[2])
            .rotate_y(-yaw * std::f32::consts::PI / 180.0);
        Vec3::new(at.x + rotated.x, at.y + rotated.y - rider_offset, at.z + rotated.z)
    }
}
pub mod spawn_rules {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Reason {
        Natural, ChunkGeneration, Spawner, TrialSpawner, Reinforcement, Patrol,
        Structure, Event, Command, SpawnItemUse, MobSummoned, Conversion,
        Breeding, Triggered, Jockey, Dispenser, Bucket, Load, DimensionTravel,
    }
}
pub mod raider {
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Reason { Natural, Other, Patrol, Event }
}
pub mod farm {
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub enum Climate { #[default] Temperate, Warm, Cold }
}
pub mod spawning {
    use super::farm::Climate;
    #[derive(Clone, Copy, Debug, Default, PartialEq)]
    pub struct BiomeFacts {
        pub climate: Climate, pub temperature: f32, pub snowy: bool,
        pub snow_fox: bool, pub swamp: bool, pub ocean: bool, pub mushroom: bool,
        pub desert: bool, pub jungle: bool, pub frog: u8, pub wolf: u8,
        pub full_moon: bool, pub coral_nautilus: bool, pub white_rabbit: bool,
        pub gold_rabbit: bool,
    }
    pub fn villager_type(b: &BiomeFacts) -> u8 {
        if b.desert { 1 } else if b.jungle { 2 } else if b.snowy { 4 }
        else if b.swamp { 5 } else if b.climate == Climate::Warm { 3 }
        else if b.climate == Climate::Cold && b.temperature < 0.4 { 6 } else { 0 }
    }
}
pub mod trader {
    use super::*;
    pub const DESPAWN_DELAY: i32 = 48000;
    pub fn start_visit(m: &mut Mob, reference: [i32; 3]) {
        m.extra.ints[5] = DESPAWN_DELAY;
        m.extra.point = Some(reference.map(f64::from));
        m.ai.restore_home(reference, 16);
    }
}
pub mod transport_items {
    pub fn chest_hinge_sound(block: &str, open: bool) -> &'static str {
        let name = block.strip_prefix("minecraft:").unwrap_or(block);
        let name = name.strip_prefix("waxed_").unwrap_or(name);
        let copper = name.contains("copper_chest");
        if !copper {
            return if open { "minecraft:block.chest.open" } else { "minecraft:block.chest.close" };
        }
        if name.starts_with("oxidized") {
            if open { "minecraft:block.copper_chest_oxidized.open" } else { "minecraft:block.copper_chest_oxidized.close" }
        } else if name.starts_with("weathered") {
            if open { "minecraft:block.copper_chest_weathered.open" } else { "minecraft:block.copper_chest_weathered.close" }
        } else if open { "minecraft:block.copper_chest.open" } else { "minecraft:block.copper_chest.close" }
    }
}
pub mod seen_grid {
    use horizon_core::geometry::Aabb;
    #[derive(Clone, Debug, Default)]
    pub struct SeenGrid { boxes: Vec<Aabb> }
    impl SeenGrid {
        pub fn new(boxes: impl Iterator<Item = Aabb>) -> Self { Self { boxes: boxes.collect() } }
        pub fn rebuild(&mut self, boxes: impl Iterator<Item = Aabb>) { self.boxes = boxes.collect(); }
        pub fn update(&mut self, i: usize, b: Aabb) { if let Some(cell) = self.boxes.get_mut(i) { *cell = b; } }
        pub fn candidates(&self, area: Aabb, out: &mut Vec<u32>) -> bool {
            out.clear();
            out.extend(self.boxes.iter().enumerate()
                .filter(|(_, b)| b.intersects(area)).map(|(i, _)| i as u32));
            true
        }
    }
}
pub mod spawner {
    use super::*;
    use horizon_client_core::identifier::normalize_id;
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct CustomSpawnRules { pub block: (i32, i32), pub sky: (i32, i32) }
    #[derive(Clone, Debug, Default, PartialEq)]
    pub struct SpawnData {
        pub entity: horizon_core::nbt::Compound,
        pub custom_spawn_rules: Option<CustomSpawnRules>,
        pub equipment: Option<Tag>,
    }
    impl SpawnData {
        pub fn new(mut entity: horizon_core::nbt::Compound, rules: Option<CustomSpawnRules>, equipment: Option<Tag>) -> Self {
            let valid = entity.get(&"id".into()).and_then(|t| match t {
                Tag::String(s) => normalize_id(&s.to_string_lossy()), _ => None,
            });
            match valid {
                Some(id) => { entity.insert("id".into(), Tag::String(id.as_str().into())); }
                None => { entity.remove(&"id".into()); }
            }
            Self { entity, custom_spawn_rules: rules, equipment }
        }
        pub fn id(&self) -> Option<String> {
            match self.entity.get(&"id".into()) {
                Some(Tag::String(s)) => Some(s.to_string_lossy()), _ => None,
            }
        }
        pub fn unconfigured(&self) -> bool { self.id().is_none() }
        pub fn decode(tag: &Tag) -> Option<Self> {
            let Tag::Compound(entity) = tag.get("entity")? else { return None };
            let rules = tag.get("custom_spawn_rules").map(|r| CustomSpawnRules {
                block: (int(r.get("block_light_limit").and_then(|b| b.get("min")), 0),
                        int(r.get("block_light_limit").and_then(|b| b.get("max")), 15)),
                sky: (int(r.get("sky_light_limit").and_then(|b| b.get("min")), 0),
                      int(r.get("sky_light_limit").and_then(|b| b.get("max")), 15)),
            });
            Some(Self::new(entity.clone(), rules, tag.get("equipment").cloned()))
        }
        pub fn encode(&self) -> Tag {
            let mut entries = vec![("entity", Tag::Compound(self.entity.clone()))];
            if let Some(r) = self.custom_spawn_rules {
                if r.block != (0, 15) || r.sky != (0, 15) {
                    entries.push(("custom_spawn_rules", Tag::compound([
                        ("block_light_limit", Tag::compound([("min", Tag::Int(r.block.0)), ("max", Tag::Int(r.block.1))])),
                        ("sky_light_limit", Tag::compound([("min", Tag::Int(r.sky.0)), ("max", Tag::Int(r.sky.1))])),
                    ])));
                }
            }
            if let Some(eq) = &self.equipment { entries.push(("equipment", eq.clone())); }
            Tag::compound(entries)
        }
    }
    fn int(tag: Option<&Tag>, fallback: i32) -> i32 {
        match tag { Some(Tag::Byte(v)) => i32::from(*v), Some(Tag::Short(v)) => i32::from(*v),
            Some(Tag::Int(v)) => *v, Some(Tag::Long(v)) => *v as i32, _ => fallback }
    }
    #[derive(Clone, Debug, PartialEq)]
    pub enum Next { Potential(usize), Own(SpawnData) }
    #[derive(Clone, Debug, PartialEq)]
    pub struct Spawner {
        pub spawn_delay: i32, pub potentials: Vec<(SpawnData, i32)>,
        pub next: Option<Next>, pub min_spawn_delay: i32, pub max_spawn_delay: i32,
        pub spawn_count: i32, pub max_nearby_entities: i32,
        pub required_player_range: i32, pub spawn_range: i32,
        pub client_delay: i32, pub spin: f64, pub o_spin: f64,
    }
    impl Default for Spawner {
        fn default() -> Self {
            Self { spawn_delay: 20, potentials: Vec::new(), next: None,
                min_spawn_delay: 200, max_spawn_delay: 800, spawn_count: 4,
                max_nearby_entities: 6, required_player_range: 16, spawn_range: 4,
                client_delay: 20, spin: 0.0, o_spin: 0.0 }
        }
    }
    pub trait SpawnerExt: Sized {
        fn load(tag: &Tag) -> Self;
        fn save(&self) -> Vec<(&'static str, Tag)>;
        fn next_data(&self) -> Option<&SpawnData>;
    }
    impl SpawnerExt for Spawner {
        fn load(tag: &Tag) -> Self {
            let delay = match tag.get("Delay") { Some(Tag::Short(v)) => i32::from(*v), other => int(other, 20) };
            let own = tag.get("SpawnData").and_then(SpawnData::decode);
            let mut potentials: Vec<(SpawnData, i32)> = match tag.get("SpawnPotentials") {
                Some(Tag::List(list)) => list.iter().filter_map(|entry| {
                    let data = SpawnData::decode(entry.get("data")?)?;
                    let weight = int(entry.get("weight"), 1);
                    (weight >= 0).then_some((data, weight))
                }).collect(),
                _ => Vec::new(),
            };
            let next = if potentials.is_empty() {
                potentials.push((own.clone().unwrap_or_default(), 1));
                if own.is_some() { Some(Next::Potential(0)) } else { None }
            } else { own.map(Next::Own) };
            Spawner {
                spawn_delay: delay, potentials, next,
                min_spawn_delay: int(tag.get("MinSpawnDelay"), 200),
                max_spawn_delay: int(tag.get("MaxSpawnDelay"), 800),
                spawn_count: int(tag.get("SpawnCount"), 4),
                max_nearby_entities: int(tag.get("MaxNearbyEntities"), 6),
                required_player_range: int(tag.get("RequiredPlayerRange"), 16),
                spawn_range: int(tag.get("SpawnRange"), 4),
                client_delay: delay, spin: 0.0, o_spin: 0.0,
            }
        }
        fn save(&self) -> Vec<(&'static str, Tag)> {
            let mut out = vec![
                ("Delay", Tag::Short(self.spawn_delay as i16)),
                ("MinSpawnDelay", Tag::Short(self.min_spawn_delay as i16)),
                ("MaxSpawnDelay", Tag::Short(self.max_spawn_delay as i16)),
                ("SpawnCount", Tag::Short(self.spawn_count as i16)),
                ("MaxNearbyEntities", Tag::Short(self.max_nearby_entities as i16)),
                ("RequiredPlayerRange", Tag::Short(self.required_player_range as i16)),
                ("SpawnRange", Tag::Short(self.spawn_range as i16)),
            ];
            if let Some(data) = self.next_data() { out.push(("SpawnData", data.encode())); }
            out.push(("SpawnPotentials", Tag::List(self.potentials.iter().map(|(data, weight)|
                Tag::compound([("data", data.encode()), ("weight", Tag::Int(*weight))])).collect())));
            out
        }
        fn next_data(&self) -> Option<&SpawnData> {
            match &self.next {
                Some(Next::Own(data)) => Some(data),
                Some(Next::Potential(i)) => self.potentials.get(*i).map(|(d, _)| d),
                None => None,
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NamedDamage { pub name: &'static str, pub tags: u32 }
impl NamedDamage {
    pub const fn bare(name: &'static str) -> Self { Self { name, tags: 0 } }
    pub fn has(&self, tag: u32) -> bool { self.tags & tag != 0 }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DamageKind {
    Named(NamedDamage), PlayerAttack, MaceSmash, Spear, MobAttack, MobAttackNoAggro,
    Arrow, Trident, Thrown, Fireball, Explosion, Fall, FlyIntoWall, FallingBlock,
    FallingStalactite, OnFire, InFire, Campfire, Lava, Drown, DryOut, Magic,
    IndirectMagic, Sting, Cactus, SweetBerryBush, Generic, InWall, Thorns,
    SonicBoom, Freeze, OutOfWorld, Cramming, FallingAnvil, Fireworks, GenericKill,
    LightningBolt, OutsideBorder, Spit, Stalagmite, Starve, HotFloor, SulfurCubeHot,
    WindCharge, Wither, WitherSkull,
}
impl DamageKind {
    pub fn bypasses_invulnerability(self) -> bool { matches!(self, Self::OutOfWorld | Self::GenericKill) }
    pub fn bypasses_effects(self) -> bool { matches!(self, Self::Starve) }
    pub fn bypasses_resistance(self) -> bool { matches!(self, Self::OutOfWorld | Self::GenericKill) }
    pub fn bypasses_wolf_armor(self) -> bool {
        matches!(self, Self::Cramming | Self::Drown | Self::DryOut | Self::Freeze | Self::InWall
            | Self::IndirectMagic | Self::Magic | Self::OutsideBorder | Self::Starve
            | Self::Thorns | Self::Wither)
    }
    pub fn bypasses_enchantments(self) -> bool { matches!(self, Self::SonicBoom) }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aim { pub eye: [f64; 3], pub look: [f64; 3], pub feet: [f64; 3] }
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Damage {
    pub kind: DamageKind, pub attacker: Option<Who>, pub from: Option<[f64; 3]>,
    pub attacker_species: Option<Species>, pub direct: bool, pub direct_on_fire: bool,
}
impl Damage {
    pub fn of(kind: DamageKind) -> Self {
        Self { kind, attacker: None, from: None, attacker_species: None, direct: false, direct_on_fire: false }
    }
    pub fn fall() -> Self { Self::of(DamageKind::Fall) }
    pub fn player(from: [f64; 3]) -> Self {
        Self { kind: DamageKind::PlayerAttack, attacker: Some(Who::Player), from: Some(from),
            attacker_species: None, direct: true, direct_on_fire: false }
    }
    pub fn mace(from: [f64; 3]) -> Self { Self { kind: DamageKind::MaceSmash, ..Self::player(from) } }
    pub fn spear(from: [f64; 3]) -> Self { Self { kind: DamageKind::Spear, ..Self::player(from) } }
    pub fn indirect_magic(attacker: Option<Who>, from: Option<[f64; 3]>) -> Self {
        Self { kind: DamageKind::IndirectMagic, attacker, from, attacker_species: None, direct: true, direct_on_fire: false }
    }
    pub fn fireworks(attacker: Option<Who>, from: Option<[f64; 3]>) -> Self {
        Self { kind: DamageKind::Fireworks, attacker, from, attacker_species: None, direct: true, direct_on_fire: false }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Extra {
    pub equipment: Equipment, pub inventory: Vec<ItemStack>,
    pub profession: villager::ProfessionState,
    pub allay: Option<Box<allay::State>>, pub villager: Option<Box<villager::Ext>>,
    pub panda: Option<Box<panda::State>>, pub piglin: piglin::Memories,
    pub gear: Option<Box<finalize::Gear>>, pub drop_chances: Option<Box<[f32; 8]>>,
    pub variant: u8, pub variant2: u8, pub age: i32, pub bed: Option<[i32; 3]>,
    pub home: Option<[i32; 3]>, pub meeting: Option<[i32; 3]>,
    pub point: Option<[f64; 3]>, pub owner: Option<[i32; 4]>, pub tame: bool,
    pub passenger: bool, pub mount: Option<u32>, pub rider: Option<u32>,
    pub using_item: i32, pub in_love: i32, pub love_player: bool,
    pub leash: Option<leash::Holder>, pub leash_pending: Option<leash::Pending>,
    pub ints: [i32; 6], pub scratch: [i32; 4], pub positions: Vec<[i32; 3]>,
    pub pick_up_loot: bool, pub villager_level: i32, pub left_handed: bool,
    pub main_hand_left: bool, pub age_locked: bool, pub forced_age: i32,
    pub forced_age_timer: i32, pub size: i32, pub color: u8, pub bred: bool,
    pub cannot_be_hunted: bool, pub opened_chest: Option<[i32; 3]>,
    pub leader: Option<u32>, pub followers: i32, pub section: [i32; 3],
    pub section_seq: u64, pub flag: bool, pub flag2: bool, pub sitting: bool,
    pub sitting_pose: bool, pub saddled: bool, pub model_scale: f32,
    pub swing_right_arm: Option<bool>, pub swing_stab: bool,
    pub explosion_radius: i8,
}
impl Extra {
    pub fn slot_id(&self, slot: usize) -> Option<&str> {
        self.equipment.get(slot).map(|s| s.item.as_ref())
    }
    pub fn slot_stack(&self, slot: usize) -> Option<&ItemStack> { self.equipment.get(slot) }
    pub fn set_slot_stack(&mut self, slot: usize, stack: Option<ItemStack>) {
        self.equipment.set(slot, stack);
    }
    pub fn set_slot_id(&mut self, slot: usize, id: Option<Arc<str>>) {
        self.set_slot_stack(slot, id.map(|id| ItemStack::new(&id, 1)));
    }
    pub fn main_hand_id(&self) -> Option<&str> { self.slot_id(finalize::MAINHAND) }
    pub fn off_hand_id(&self) -> Option<&str> { self.slot_id(finalize::OFFHAND) }
    pub fn head_id(&self) -> Option<&str> { self.slot_id(finalize::HEAD) }
    pub fn main_hand_stack(&self) -> Option<&ItemStack> { self.slot_stack(finalize::MAINHAND) }
    pub fn set_main_hand(&mut self, id: Option<Arc<str>>) { self.set_slot_id(finalize::MAINHAND, id); }
    pub fn set_main_hand_stack(&mut self, stack: Option<ItemStack>) {
        self.set_slot_stack(finalize::MAINHAND, stack);
    }
}

#[derive(Clone, Debug)]
pub struct Seen {
    pub kind: Option<Arc<MobType>>, pub in_water: bool, pub playing_dead: bool,
    pub last_damage: Option<Damage>, pub id: u32, pub species: Species,
    pub position: Vec3, pub bounds: Aabb, pub eye_y: f64, pub alive: bool,
    pub removed: bool, pub invulnerable: bool, pub baby: bool, pub in_love: bool,
    pub tame: bool, pub bred: bool, pub owner: Option<[i32; 4]>, pub hostile: bool,
    pub target: Option<Who>, pub health: f32, pub variant: u8, pub size: i32,
    pub color: u8, pub job: Option<[i32; 3]>, pub bed: Option<[i32; 3]>,
    pub yaw: f32, pub velocity: Vec3, pub known_speed: Vec3,
    pub leash: Option<leash::Holder>, pub caravan: u32,
    pub school: (Option<u32>, i32), pub section: ([i32; 3], u64), pub delay: i32,
    pub hurt_by: Option<(Who, i32)>, pub invisible: bool, pub targetable: bool,
    pub panicking: bool, pub active_raid: bool, pub opened_chest: Option<[i32; 3]>,
    pub passenger: bool, pub vehicle: Option<u32>, pub hitbox: Aabb,
    pub pushable: bool, pub sleeping: bool, pub cold_strider: bool,
    pub category: &'static str, pub potential_job: Option<[i32; 3]>,
    pub meeting: Option<[i32; 3]>, pub profession: Option<u8>,
    pub custom_profession: Option<Arc<str>>, pub secondary_variant: u8,
    pub xp: i32, pub villager: Option<Arc<villager::Seen>>, pub stats: [f64; 3],
    pub sitting: bool, pub sitting_pose: bool, pub silent: bool, pub lying: bool,
    pub ridden: bool, pub is_vehicle: bool, pub knockback_resistance: f64,
    pub effects: Vec<&'static str>, pub hunted_recently: bool,
    pub hurt_recently: bool, pub huntable: bool, pub cannot_hunt: bool,
    pub follow_range: f64, pub still: bool, pub armadillo_scared: bool,
    pub carrying: bool, pub collisions: u32,
}
impl Default for Species { fn default() -> Self { Species::Pig } }
impl Seen {
    pub fn may_block_mobs(&self) -> bool { self.alive && !self.removed }
    pub fn blocks_mob(&self, mover: u32) -> bool { self.may_block_mobs() && self.id != mover }
    pub fn has_effect(&self, effect: &str) -> bool { self.effects.contains(&effect) }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct MobWorld<'a> {
    pub others: &'a [Seen],
    pub game_time: i64, pub day_time: i64,
}
impl<'a> MobWorld<'a> {
    pub fn new(others: &'a [Seen]) -> Self { Self { others, game_time: 0, day_time: 1000 } }
    pub fn seen(&self, id: u32) -> Option<&Seen> { self.others.iter().find(|s| s.id == id) }
    pub fn line_of_sight(&self, from_eye: Vec3, to: Vec3) -> bool {
        // Adaptation stub: distance limit only; no block occlusion in shim.
        from_eye.distance_squared(to) <= 128.0 * 128.0
    }
    pub fn line_of_sight_for(&self, _feet_y: Option<f64>, eye: Vec3, at: Vec3) -> bool {
        self.line_of_sight(eye, at)
    }
}

#[derive(Clone)]
pub struct Mob {
    pub join: JoinSeq, pub id: u32, pub kind: Arc<MobType>,
    pub position: Vec3, pub previous: Vec3, pub velocity: Vec3,
    pub yaw: f32, pub previous_yaw: f32, pub body_yaw: f32,
    pub previous_body_yaw: f32, pub head_yaw: f32, pub previous_head_yaw: f32,
    pub head_pitch: f32, pub previous_head_pitch: f32,
    pub on_ground: bool, pub horizontal_collision: bool,
    pub vertical_collision_below: bool, pub needs_sync: bool,
    pub health: f32, pub hurt_time: i32, pub invulnerable: i32,
    pub invulnerable_time: i32, pub death_time: i32, pub age: u32,
    pub fall_distance: f64, pub persistent: bool,
    pub custom_name: Option<String>, pub name_visible: bool, pub invisible: bool,
    pub random: EntityRandom, pub ai: Box<ai::Ai>, pub extra: Extra,
    pub fluids: Fluids, pub no_gravity: bool, pub no_physics: bool,
    pub no_ai: bool, pub silent: bool, pub invulnerable_flag: bool,
    pub climbing: bool, pub on_climbable: bool, pub fire_ticks: i32,
    pub glowing: bool, pub air: i32, pub absorption: f32,
    pub last_damage: Option<(Damage, i64)>, pub removed: bool,
    pub attrs: Attrs, pub rider: Option<u32>,
}
impl Mob {
    pub fn new(id: u32, kind: Arc<MobType>, position: Vec3, yaw: f32) -> Self {
        let species = kind.species;
        let mut extra = Extra { model_scale: 1.0, ..Default::default() };
        extra.pick_up_loot = matches!(species, Species::Villager | Species::Piglin
            | Species::PiglinBrute | Species::Dolphin | Species::Fox | Species::Panda);
        if species == Species::Allay { extra.allay = Some(Box::default()); }
        if species == Species::Panda { extra.panda = Some(Box::default()); }
        if species == Species::Salmon { extra.variant = 1; }
        if species == Species::Creeper { extra.explosion_radius = 3; }
        let attrs = Attrs {
            speed: kind.speed, attack_damage: kind.attack_damage,
            attack_knockback: kind.attack_knockback, max_health: kind.max_health,
            follow_range: kind.follow_range,
            knockback_resistance: kind.knockback_resistance,
            spawn_reinforcements: kind.attributes.get("minecraft:spawn_reinforcements").copied().unwrap_or(0.0),
            jump_strength: kind.jump_strength,
        };
        Self {
            join: JoinSeq::UNJOINED, id, health: kind.max_health, kind,
            position, previous: position, velocity: Vec3::ZERO,
            yaw, previous_yaw: yaw, body_yaw: yaw, previous_body_yaw: yaw,
            head_yaw: yaw, previous_head_yaw: yaw, head_pitch: 0.0,
            previous_head_pitch: 0.0, on_ground: false, horizontal_collision: false,
            vertical_collision_below: false, needs_sync: false, hurt_time: 0,
            invulnerable: 0, invulnerable_time: 0, death_time: 0, age: 0,
            fall_distance: 0.0, persistent: false, custom_name: None,
            name_visible: false, invisible: false,
            random: EntityRandom::own(crate::random_source::entity()),
            ai: Box::default(), extra, fluids: Fluids::default(),
            no_gravity: false, no_physics: false, no_ai: false, silent: false,
            invulnerable_flag: false, climbing: false, on_climbable: false,
            fire_ticks: 0, glowing: false, air: 300, absorption: 0.0,
            last_damage: None, removed: false, attrs, rider: None,
        }
    }
    pub fn species(&self) -> Species { self.kind.species }
    pub fn alive(&self) -> bool { self.health > 0.0 }
    pub fn is_invulnerable(&self) -> bool { self.invulnerable_flag || self.invulnerable_time > 0 }
    pub fn hostile(&self) -> bool { self.kind.category == "monster" }
    pub fn is_enemy(&self) -> bool { self.kind.is_enemy() }
    pub fn is_baby(&self) -> bool {
        self.extra.age < 0 && species::can_be_a_baby(self.kind.species)
    }
    pub fn can_pick_up_loot(&self) -> bool {
        if self.species() == Species::Allay {
            return self.extra.main_hand_id().is_some()
                && self.extra.allay.as_ref().is_none_or(|s| s.pickup_cooldown.is_none_or(|t| t <= 0));
        }
        self.extra.pick_up_loot
    }
    pub fn dims(&self) -> (f64, f64, f64) {
        if villager::sleeping(self) { return (0.2, 0.2, 0.2); }
        let mut width = f64::from(self.kind.width as f32);
        let mut height = f64::from(self.kind.height as f32);
        let mut eye = f64::from(self.kind.eye_height as f32);
        if self.is_baby() {
            let scale = self.kind.baby_scale;
            width *= scale; height *= scale; eye *= scale;
        }
        if self.extra.size > 0 {
            let scale = f64::from(self.extra.size);
            width *= scale; height *= scale; eye *= scale;
        }
        let model = f64::from(self.extra.model_scale);
        if model > 0.0 && model != 1.0 { width *= model; height *= model; eye *= model; }
        (width, height, eye)
    }
    pub fn width(&self) -> f32 { self.dims().0 as f32 }
    pub fn height(&self) -> f32 { self.dims().1 as f32 }
    pub fn eye_height(&self) -> f64 { self.dims().2 }
    pub fn eye_y(&self) -> f64 { self.position.y + self.eye_height() }
    pub fn bounds(&self) -> Aabb { self.bounds_at(self.position) }
    pub fn bounds_at(&self, position: Vec3) -> Aabb {
        let (width, height, _) = self.dims();
        let half = f64::from(width as f32) / 2.0;
        Aabb::new(Vec3::new(position.x - half, position.y, position.z - half),
                  Vec3::new(position.x + half, position.y + height, position.z + half))
    }
    pub fn center(&self) -> [f64; 3] {
        [self.position.x, self.position.y + f64::from(self.height()) / 2.0, self.position.z]
    }
    pub fn view_vector(&self) -> [f64; 3] {
        let v = horizon_world::view_direction::view_vector(
            self.previous_head_pitch, self.previous_head_yaw);
        [v.x, v.y, v.z]
    }
    pub fn jump_power(&self, _w: &MobWorld) -> f32 { self.attrs.jump_strength as f32 }
    pub fn nav_stop(&mut self) { self.ai.nav_target = None; }
    pub fn swing_hand_modified(&mut self, off_hand: bool, animation: SwingAnimation) -> bool {
        self.extra.swing_right_arm = Some(!off_hand != self.extra.main_hand_left);
        self.extra.swing_stab = animation.kind == 2;
        true
    }
    pub fn seen(&self, _player: Option<[i32; 4]>, _items: &Items) -> Seen {
        let bounds = self.bounds();
        Seen {
            kind: Some(self.kind.clone()), in_water: self.fluids.in_water,
            playing_dead: false, last_damage: self.last_damage.map(|(d, _)| d),
            id: self.id, species: self.species(), position: self.position,
            bounds, eye_y: self.eye_y(), alive: self.alive(), removed: self.removed,
            invulnerable: self.is_invulnerable(), baby: self.is_baby(),
            in_love: self.extra.in_love > 0, tame: self.extra.tame,
            bred: self.extra.bred, owner: self.extra.owner, hostile: self.is_enemy(),
            target: self.ai.target, health: self.health, variant: self.extra.variant,
            size: self.extra.size, color: self.extra.color,
            job: (self.species() == Species::Villager).then_some(self.extra.home).flatten(),
            bed: self.extra.bed, yaw: self.yaw, velocity: self.velocity,
            known_speed: self.velocity, leash: self.extra.leash, caravan: 0,
            school: (None, 0), section: (self.extra.section, self.extra.section_seq),
            delay: self.extra.ints[5],
            hurt_by: self.ai.last_hurt_by.map(|w| (w, self.ai.last_hurt_by_time)),
            invisible: self.invisible, targetable: self.alive() && !self.removed,
            panicking: false, active_raid: false, opened_chest: self.extra.opened_chest,
            passenger: self.extra.mount.is_some(), vehicle: self.extra.mount,
            hitbox: bounds, pushable: self.alive(), sleeping: villager::sleeping(self),
            cold_strider: false, category: "misc", potential_job: None,
            meeting: self.extra.meeting,
            profession: (self.species() == Species::Villager)
                .then(|| self.extra.profession.index()).flatten(),
            custom_profession: None, secondary_variant: self.extra.variant2, xp: 0,
            villager: None,
            stats: [f64::from(self.attrs.max_health), self.attrs.jump_strength, self.attrs.speed],
            sitting: self.extra.sitting, sitting_pose: self.extra.sitting_pose,
            silent: self.silent, lying: false, ridden: self.rider.is_some(),
            is_vehicle: self.rider.is_some(),
            knockback_resistance: self.attrs.knockback_resistance, effects: Vec::new(),
            hunted_recently: self.extra.piglin.hunt_wait > 0,
            hurt_recently: self.extra.piglin.hurt_wait > 0,
            huntable: self.species() == Species::Hoglin && !self.is_baby() && !self.extra.cannot_be_hunted,
            cannot_hunt: self.extra.piglin.cannot_hunt,
            follow_range: self.attrs.follow_range, still: self.velocity == Vec3::ZERO,
            armadillo_scared: false, carrying: self.extra.main_hand_id().is_some(),
            collisions: 0,
        }
    }
    pub fn damage(&mut self, _level: &mut DamageLevel<'_>, amount: f32, source: Damage) -> bool {
        // Simplified hurt pipeline: no armor/effects/knockback/death events.
        if amount <= 0.0 || !self.alive() || self.removed { return false; }
        if self.invulnerable_flag && !source.kind.bypasses_invulnerability() { return false; }
        self.health = (self.health - amount).max(0.0);
        self.hurt_time = 10;
        self.last_damage = Some((source, i64::from(self.age)));
        if let Some(attacker) = source.attacker {
            let no_anger = source.kind == DamageKind::MobAttackNoAggro
                || (source.kind == DamageKind::WindCharge && self.kind.flags.no_anger_from_wind_charge);
            if !no_anger {
                self.ai.last_hurt_by = Some(attacker);
                self.ai.last_hurt_by_time = self.age as i32;
                if self.species() == Species::Villager {
                    villager::ext_mut(self).pending_hurt_by.push((attacker, None));
                }
            }
            if attacker == Who::Player { self.ai.last_hurt_by_player = 100; }
        }
        true
    }
}
impl Joined for Mob {
    fn join_seq(&self) -> JoinSeq { self.join }
    fn set_join_seq(&mut self, seq: JoinSeq) { self.join = seq; }
    fn grid_point(&self) -> Option<[f64; 3]> { Some([self.position.x, self.position.y, self.position.z]) }
}

#[derive(Clone, Debug, Default)]
pub struct EntityModelDocument(pub Arc<serde_json::Value>);
impl EntityModelDocument {
    pub fn model(&self, _key: &str) -> Option<Part> { None }
}
