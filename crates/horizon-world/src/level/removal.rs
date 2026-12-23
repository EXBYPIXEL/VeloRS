//! What vanilla's `BlockEntity.preRemoveSideEffects` does when a block with a
//! block entity is replaced by another block (`LevelChunk.setBlockState`
//! without `UPDATE_SKIP_BLOCK_ENTITY_SIDEEFFECTS`), and the item spill of
//! `Containers.dropItemStack` those side effects use.
use horizon_core::{position::BlockPos, random::RandomSource};

/// `preRemoveSideEffects` of the block entity of a block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreRemove {
    /// No side effect (signs, banners, beacons, skulls, ...).
    Nothing,
    /// `Containers.dropContents(level, pos, container)`: every slot, empty or
    /// not, through `Containers.dropItemStack` (chests, barrels, hoppers,
    /// dispensers, droppers, brewing stands, crafters, chiseled bookshelves,
    /// shelves, decorated pots). Furnaces also award their recipes' experience.
    Contents { slots: usize, furnace: bool },
    /// `CampfireBlockEntity`: `Containers.dropContents(level, pos, items)`.
    Campfire,
    /// `ShulkerBoxBlockEntity`: keeps its contents for the dropped box.
    ShulkerBox,
    /// `JukeboxBlockEntity.popOutTheItem`.
    Jukebox,
    /// `LecternBlockEntity`: the book, when the state has one.
    Lectern,
    /// `SculkShriekerBlockEntity.tryRespond` while shrieking.
    SculkShrieker,
    /// `CreakingHeartBlockEntity.removeProtector`.
    CreakingHeart,
    /// No side effect, but `BeaconBlockEntity.setRemoved` plays the
    /// deactivation sound whenever it goes.
    Beacon,
}

/// The side effect of removing the block entity of block `name` (a
/// `minecraft:` identifier).
pub fn pre_remove(name: &str) -> PreRemove {
    let n = name.strip_prefix("minecraft:").unwrap_or(name);
    let contents = |slots| PreRemove::Contents {
        slots,
        furnace: false,
    };
    match n {
        "chest" | "trapped_chest" | "barrel" => contents(27),
        _ if n.ends_with("copper_chest") => contents(27),
        _ if n.ends_with("shulker_box") => PreRemove::ShulkerBox,
        "hopper" => contents(5),
        "dispenser" | "dropper" | "crafter" => contents(9),
        "brewing_stand" => contents(5),
        "chiseled_bookshelf" => contents(6),
        _ if n.ends_with("_shelf") => contents(3),
        "decorated_pot" => contents(1),
        "furnace" | "blast_furnace" | "smoker" => PreRemove::Contents {
            slots: 3,
            furnace: true,
        },
        "campfire" | "soul_campfire" => PreRemove::Campfire,
        "jukebox" => PreRemove::Jukebox,
        "lectern" => PreRemove::Lectern,
        "sculk_shrieker" => PreRemove::SculkShrieker,
        "creaking_heart" => PreRemove::CreakingHeart,
        "beacon" => PreRemove::Beacon,
        _ => PreRemove::Nothing,
    }
}

/// One item entity of a spill: position, stack size and motion.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spilled {
    pub pos: [f64; 3],
    pub count: u32,
    pub motion: [f64; 3],
}

/// `Containers.dropItemStack(level, pos.x, pos.y, pos.z, stack)` for a stack
/// of `count` items: the spot inside the block, then pieces of 10 to 30 items
/// with triangular motions, all from the level random. An empty stack still
/// draws the spot.
pub fn drop_item_stack<R: RandomSource>(random: &mut R, pos: BlockPos, count: u32) -> Vec<Spilled> {
    drop_item_stack_at(
        random,
        [f64::from(pos.x), f64::from(pos.y), f64::from(pos.z)],
        count,
    )
}

/// `Containers.dropItemStack(Level, double, double, double, ItemStack)`:
/// entity origins are floored before the same per-slot random draws.
pub fn drop_item_stack_at<R: RandomSource>(
    random: &mut R,
    pos: [f64; 3],
    count: u32,
) -> Vec<Spilled> {
    // EntityTypes.ITEM is 0.25 wide.
    let size = f64::from(0.25f32);
    let center_range = 1.0 - size;
    let half = size / 2.0;
    let x = pos[0].floor() + random.next_double() * center_range + half;
    let y = pos[1].floor() + random.next_double() * center_range;
    let z = pos[2].floor() + random.next_double() * center_range + half;
    let mut left = count;
    let mut out = Vec::new();
    while left > 0 {
        let piece = (random.next_int_bound(21).unwrap_or(0) + 10) as u32;
        let piece = piece.min(left);
        left -= piece;
        let deviation = 0.114_850_001_711_398_36;
        let motion = [
            random.triangle(0.0, deviation),
            random.triangle(0.2, deviation),
            random.triangle(0.0, deviation),
        ];
        out.push(Spilled {
            pos: [x, y, z],
            count: piece,
            motion,
        });
    }
    out
}

/// `JukeboxBlockEntity.popOutTheItem`: `Vec3.atLowerCornerWithOffset(pos, 0.5,
/// 1.01, 0.5).offsetRandomXZ(level.random, 0.7)`.
pub fn jukebox_pop_position<R: RandomSource>(random: &mut R, pos: BlockPos) -> [f64; 3] {
    let dx = f64::from((random.next_float() - 0.5) * 0.7);
    let dz = f64::from((random.next_float() - 0.5) * 0.7);
    [
        f64::from(pos.x) + 0.5 + dx,
        f64::from(pos.y) + 1.01,
        f64::from(pos.z) + 0.5 + dz,
    ]
}

/// `LecternBlockEntity.preRemoveSideEffects`: the book a quarter block
/// towards the lectern's facing, one block up (`step` is the facing's x and z).
pub fn lectern_book_position(pos: BlockPos, step: [i32; 2]) -> [f64; 3] {
    let xo = 0.25f32 * step[0] as f32;
    let zo = 0.25f32 * step[1] as f32;
    [
        f64::from(pos.x) + 0.5 + f64::from(xo),
        f64::from(pos.y + 1),
        f64::from(pos.z) + 0.5 + f64::from(zo),
    ]
}

/// What a block's `spawnAfterBreak` drops as experience, read from the block's own
/// behaviour facts (its class chain and `xpRange` field), so a content block that copies
/// a template gets the template's experience under its own name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BreakExperience {
    /// `UniformInt.of(min, max)`: draws `nextInt(max - min + 1) + min`.
    Uniform(i32, i32),
    /// `ConstantInt.of(value)`: draws nothing.
    Constant(i32),
    /// `SpawnerBlock.spawnAfterBreak`: `15 + nextInt(15) + nextInt(15)`, whatever the tool.
    Spawner,
}

impl BreakExperience {
    /// The experience a block of class chain `classes` (most derived first) with
    /// `xp_range` (the behaviour facts' `xpRange` field) drops, if any:
    /// `DropExperienceBlock`'s range, `RedStoneOreBlock`'s `UniformInt.of(1, 5)`, the
    /// sculk sensors' and shrieker's `ConstantInt.of(5)` and the spawner's draw.
    pub fn from_behaviour(
        classes: &[&str],
        xp_range: Option<(i32, i32)>,
        xp_value: Option<i32>,
    ) -> Option<Self> {
        let has = |c: &str| classes.contains(&c);
        if has("SpawnerBlock") {
            return Some(Self::Spawner);
        }
        if has("RedStoneOreBlock") {
            return Some(Self::Uniform(1, 5));
        }
        if has("SculkSensorBlock") || has("SculkShriekerBlock") {
            return Some(Self::Constant(5));
        }
        if let Some((min, max)) = xp_range {
            return Some(Self::Uniform(min, max));
        }
        xp_value.map(Self::Constant)
    }
}

/// `BlockBehaviour.spawnAfterBreak`'s experience for a block that drops `kind`,
/// broken with an unenchanted tool. None when it gives none.
pub fn break_experience<R: RandomSource>(
    random: &mut R,
    kind: Option<BreakExperience>,
) -> Option<u32> {
    let xp = match kind? {
        BreakExperience::Uniform(min, max) => {
            // Behaviour data can carry an inverted or full-width
            // range: `max - min + 1` overflowed there (panic in
            // debug, wrap to a non-positive bound in release) and
            // the failed draw then awarded `min` anyway. An empty
            // range awards nothing and draws nothing; a range
            // wider than `i32` draws over the widest bound the
            // random source accepts. Every vanilla range keeps
            // its exact single draw.
            let width = i64::from(max) - i64::from(min) + 1;
            if width <= 0 {
                return None;
            }
            let bound = width.min(i64::from(i32::MAX)) as i32;
            let drawn =
                i64::from(min) + i64::from(random.next_int_bound(bound).unwrap_or(0));
            return (drawn > 0).then_some(drawn as u32);
        }
        BreakExperience::Constant(value) => value,
        BreakExperience::Spawner => {
            let a = random.next_int_bound(15).unwrap_or(0);
            15 + a + random.next_int_bound(15).unwrap_or(0)
        }
    };
    (xp > 0).then_some(xp as u32)
}

/// `ExperienceOrb.getExperienceValue`: the largest orb size not above `value`.
pub fn orb_value(value: u32) -> u32 {
    [2477, 1237, 617, 307, 149, 73, 37, 17, 7, 3, 1]
        .into_iter()
        .find(|&v| value >= v)
        .unwrap_or(1)
}

// ---------------------------------------------------------------------------
// Bedrock harmonization boundary. The copied Horizon kernels above stay the
// single owner of classification, spill draws, break experience and orb
// sizes; this layer only translates Bedrock spellings / plain slot counts
// into them. Foreign namespaces are never guessed as vanilla (the copied
// suffix arms would otherwise claim e.g. `custom:copper_chest`).

/// Bare or `minecraft:` name -> short name; any other namespace -> None.
/// An embedded Bedrock state suffix (`[facing=...]`) is not identity.
fn bedrock_short(name: &str) -> Option<&str> {
    let name = name.split_once('[').map_or(name, |(bare, _)| bare);
    match name.split_once(':') {
        None => Some(name),
        Some(("minecraft", short)) => Some(short),
        Some(_) => None,
    }
}

/// `pre_remove` for a Bedrock block name: lit furnace spellings are the
/// same block entity as their unlit form in Bedrock, and foreign
/// namespaces have no vanilla side effect.
pub fn bedrock_pre_remove(name: &str) -> PreRemove {
    let Some(short) = bedrock_short(name) else {
        return PreRemove::Nothing;
    };
    match short {
        "lit_furnace" | "lit_blast_furnace" | "lit_smoker" => PreRemove::Contents {
            slots: 3,
            furnace: true,
        },
        _ => pre_remove(short),
    }
}

/// `Containers.dropContents` over plain Bedrock slot counts, in slot
/// order. Empty slots still consume their three position draws, exactly
/// as the copied `drop_item_stack` does; each returned piece carries its
/// slot index so the caller spawns it with that slot stack's identity.
pub fn bedrock_spill_slots<R: RandomSource>(
    random: &mut R,
    pos: BlockPos,
    slot_counts: &[u32],
) -> Vec<(usize, Spilled)> {
    let mut out = Vec::new();
    for (slot, &count) in slot_counts.iter().enumerate() {
        for piece in drop_item_stack(random, pos, count) {
            out.push((slot, piece));
        }
    }
    out
}

/// Break experience of a Bedrock block name (`spawnAfterBreak` ranges),
/// including the Bedrock-only spellings `quartz_ore`, lit redstone ores
/// and `mob_spawner`. Foreign namespaces give none.
pub fn bedrock_break_experience(name: &str) -> Option<BreakExperience> {
    use BreakExperience::{Constant, Spawner, Uniform};
    Some(match bedrock_short(name)? {
        "coal_ore" | "deepslate_coal_ore" => Uniform(0, 2),
        "diamond_ore" | "deepslate_diamond_ore" | "emerald_ore"
        | "deepslate_emerald_ore" => Uniform(3, 7),
        "lapis_ore" | "deepslate_lapis_ore" | "nether_quartz_ore"
        | "quartz_ore" => Uniform(2, 5),
        "redstone_ore" | "deepslate_redstone_ore" | "lit_redstone_ore"
        | "lit_deepslate_redstone_ore" => Uniform(1, 5),
        "nether_gold_ore" => Uniform(0, 1),
        "sculk" => Constant(1),
        "sculk_catalyst" | "sculk_sensor" | "calibrated_sculk_sensor"
        | "sculk_shrieker" => Constant(5),
        "spawner" | "mob_spawner" => Spawner,
        _ => return None,
    })
}

/// Roll-boundary form of `bedrock_break_experience` for callers that
/// already drew one uniform `roll` in [0, 1): silk touch gives none
/// from `DropExperienceBlock` kinds, uniform/constant kinds map the
/// roll onto their range. The spawner's own `spawnAfterBreak`
/// ignores the tool, silk touch included, so it still pays; its
/// exact two-draw form is `break_experience`, here its 15..=43
/// range is mapped from the single roll, as the previous local
/// table did.
pub fn bedrock_ore_xp(name: &str, silk_touch: bool, roll: f64) -> i32 {
    let roll = roll.clamp(0.0, 0.999_999);
    match bedrock_break_experience(name) {
        Some(BreakExperience::Spawner) => 15 + (29.0 * roll) as i32,
        _ if silk_touch => 0,
        Some(BreakExperience::Uniform(min, max)) => {
            min + ((max - min + 1) as f64 * roll) as i32
        }
        Some(BreakExperience::Constant(value)) => value,
        None => 0,
    }
}

/// Split a total XP amount into vanilla orb denominations, largest
/// first, through the copied `orb_value` table. Non-positive totals
/// give no orbs.
pub fn bedrock_orb_split(total: i64) -> Vec<i64> {
    let mut left = total.max(0);
    let mut out = Vec::new();
    while left > 0 {
        let value = i64::from(orb_value(left.min(i64::from(u32::MAX)) as u32));
        out.push(value);
        left -= value;
    }
    out
}

#[cfg(test)]
mod spill_tests {
    use super::*;
    use horizon_core::random::LegacyRandom;

    #[test]
    fn vehicle_origin_preserves_integer_spill_bits_and_random_continuation() {
        // Frozen original BlockPos algorithm: seed42, position(-17,200,9).
        // Empty slots consume their three position draws as well.
        type PieceBits = (u32, [u64; 3], [u64; 3]);
        let cases: &[(u32, &[PieceBits], i32)] = &[
            (0, &[], 1190043011),
            (
                1,
                &[(
                    1,
                    [
                        13848661551541477446,
                        4641258920073644451,
                        4621456881581977702,
                    ],
                    [
                        4589765516860676734,
                        4596661836512424656,
                        13799270309886868587,
                    ],
                )],
                -7822877,
            ),
            (
                64,
                &[
                    (
                        18,
                        [
                            13848661551541477446,
                            4641258920073644451,
                            4621456881581977702,
                        ],
                        [
                            4589765516860676734,
                            4596661836512424656,
                            13799270309886868587,
                        ],
                    ),
                    (
                        12,
                        [
                            13848661551541477446,
                            4641258920073644451,
                            4621456881581977702,
                        ],
                        [
                            4588152557045053524,
                            4597877244100785626,
                            13810434414601853344,
                        ],
                    ),
                    (
                        12,
                        [
                            13848661551541477446,
                            4641258920073644451,
                            4621456881581977702,
                        ],
                        [
                            13802106296524966419,
                            4595895776758635733,
                            4589326486915945234,
                        ],
                    ),
                    (
                        10,
                        [
                            13848661551541477446,
                            4641258920073644451,
                            4621456881581977702,
                        ],
                        [
                            4590632042105960365,
                            4594470851206265552,
                            13812640691644606296,
                        ],
                    ),
                    (
                        12,
                        [
                            13848661551541477446,
                            4641258920073644451,
                            4621456881581977702,
                        ],
                        [
                            13809167752421256496,
                            4594816442179630634,
                            13805308362606670037,
                        ],
                    ),
                ],
                585935003,
            ),
        ];
        for &(count, expected, next) in cases {
            for origin in [None, Some([-17.0, 200.0, 9.0]), Some([-16.75, 200.5, 9.75])] {
                let mut random = LegacyRandom::new(42);
                let pieces = match origin {
                    None => drop_item_stack(&mut random, BlockPos::new(-17, 200, 9), count),
                    Some(pos) => drop_item_stack_at(&mut random, pos, count),
                };
                let bits: Vec<_> = pieces
                    .iter()
                    .map(|p| (p.count, p.pos.map(f64::to_bits), p.motion.map(f64::to_bits)))
                    .collect();
                assert_eq!(bits, expected, "count={count}, origin={origin:?}");
                assert_eq!(random.next_int(), next, "count={count}, origin={origin:?}");
            }
        }
    }

    #[test]
    fn bedrock_names_classify_and_foreign_names_do_not() {
        let furnace = PreRemove::Contents {
            slots: 3,
            furnace: true,
        };
        for name in [
            "furnace",
            "minecraft:lit_furnace",
            "lit_blast_furnace",
            "minecraft:lit_smoker",
        ] {
            assert_eq!(bedrock_pre_remove(name), furnace, "{name}");
        }
        assert_eq!(
            bedrock_pre_remove("minecraft:undyed_shulker_box"),
            PreRemove::ShulkerBox
        );
        assert_eq!(
            bedrock_pre_remove("minecraft:exposed_copper_chest"),
            PreRemove::Contents {
                slots: 27,
                furnace: false
            }
        );
        assert_eq!(bedrock_pre_remove("minecraft:ender_chest"), PreRemove::Nothing);
        for name in ["custom:copper_chest", "custom:chest", "custom:oak_shelf"] {
            assert_eq!(bedrock_pre_remove(name), PreRemove::Nothing, "{name}");
            assert_eq!(bedrock_break_experience(name), None, "{name}");
        }
    }

    #[test]
    fn bedrock_spill_keeps_slot_order_and_empty_slot_draws() {
        // Same stream as dropping each slot by hand, empties included.
        let counts = [0, 64, 0, 1];
        let mut a = LegacyRandom::new(42);
        let spilled = bedrock_spill_slots(&mut a, BlockPos::new(-17, 200, 9), &counts);
        let mut b = LegacyRandom::new(42);
        let mut manual = Vec::new();
        for (slot, &count) in counts.iter().enumerate() {
            for piece in drop_item_stack(&mut b, BlockPos::new(-17, 200, 9), count) {
                manual.push((slot, piece));
            }
        }
        assert_eq!(spilled, manual);
        assert_eq!(a.next_int(), b.next_int());
        let per_slot: Vec<u32> = counts
            .iter()
            .enumerate()
            .map(|(slot, _)| {
                spilled
                    .iter()
                    .filter(|(s, _)| *s == slot)
                    .map(|(_, p)| p.count)
                    .sum()
            })
            .collect();
        assert_eq!(per_slot, counts);
    }

    #[test]
    fn bedrock_break_experience_and_orb_split() {
        assert_eq!(
            bedrock_break_experience("minecraft:quartz_ore"),
            Some(BreakExperience::Uniform(2, 5))
        );
        assert_eq!(
            bedrock_break_experience("lit_deepslate_redstone_ore"),
            Some(BreakExperience::Uniform(1, 5))
        );
        assert_eq!(
            bedrock_break_experience("minecraft:mob_spawner"),
            Some(BreakExperience::Spawner)
        );
        assert_eq!(bedrock_ore_xp("minecraft:diamond_ore", true, 0.5), 0);
        assert_eq!(bedrock_ore_xp("minecraft:diamond_ore", false, 0.0), 3);
        assert_eq!(bedrock_ore_xp("minecraft:diamond_ore", false, 0.999), 7);
        assert_eq!(bedrock_ore_xp("minecraft:sculk", false, 0.5), 1);
        assert_eq!(bedrock_ore_xp("minecraft:sculk_vein", false, 0.5), 0);
        // The spawner's spawnAfterBreak ignores the tool: silk
        // touch still pays its 15..=43, unlike every ore/sculk kind.
        assert_eq!(bedrock_ore_xp("minecraft:mob_spawner", true, 0.0), 15);
        assert_eq!(bedrock_ore_xp("minecraft:spawner", true, 0.999), 43);
        assert_eq!(bedrock_ore_xp("minecraft:sculk_sensor", true, 0.5), 0);
        // Embedded state is not identity, foreign namespaces are.
        assert_eq!(
            bedrock_pre_remove("minecraft:chest[facing_direction=2]"),
            PreRemove::Contents {
                slots: 27,
                furnace: false
            }
        );
        assert_eq!(
            bedrock_ore_xp("minecraft:diamond_ore[foo=1]", false, 0.0),
            3
        );
        assert_eq!(bedrock_ore_xp("custom:diamond_ore[foo=1]", false, 0.0), 0);
        assert_eq!(bedrock_orb_split(0), Vec::<i64>::new());
        assert_eq!(bedrock_orb_split(-5), Vec::<i64>::new());
        assert_eq!(bedrock_orb_split(100), vec![73, 17, 7, 3]);
        assert_eq!(bedrock_orb_split(2478), vec![2477, 1]);
    }

    #[test]
    fn break_experience_inverted_or_full_width_uniform_range() {
        // Inverted range: no award (previously the failed draw
        // awarded `min`), and the random stream is untouched.
        let mut random = LegacyRandom::new(42);
        assert_eq!(
            break_experience(&mut random, Some(BreakExperience::Uniform(5, 3))),
            None
        );
        assert_eq!(random.next_int(), LegacyRandom::new(42).next_int());
        // Full-width range: `max - min + 1` overflowed; the widest
        // accepted bound still lands below zero from `i32::MIN`.
        let mut random = LegacyRandom::new(42);
        assert_eq!(
            break_experience(
                &mut random,
                Some(BreakExperience::Uniform(i32::MIN, i32::MAX))
            ),
            None
        );
        // Ordinary ranges keep drawing inside their bounds.
        for seed in 0..16 {
            let mut random = LegacyRandom::new(seed);
            let xp = break_experience(&mut random, Some(BreakExperience::Uniform(3, 7)))
                .expect("diamond range always awards");
            assert!((3..=7).contains(&xp), "seed={seed} xp={xp}");
        }
    }
}
