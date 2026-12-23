//! BH lane S integration tests: the seams between `containers`,
//! `crafting` and the `packets` wire encoders (the join + heavy
//! stagger wire flow lives in `join_integration.rs`).
//!
//! Regressions pinned here are the ones EXBY hit on his phone:
//! chests that never opened (ContainerOpen must carry actor id -1
//! for block containers and be preceded by BlockActorData in the
//! same batch, 0.7.1), and crafting that broke the packet stream
//! (CraftingData must be the full non-empty packet whose recipe
//! network ids resolve back, 0.7.1).

use pocketrust::containers::{
    chest_blocked_by_above, container_in_range, dynamic_container_id,
    should_auto_close, slot_accepts, BlockPos, ContainerKind,
    ContainerStore, Stack as CStack, CONTAINER_MAX_DISTANCE,
};
use pocketrust::crafting::{
    consume_grid, cook_result, crafting_preview, fuel_ticks,
    match_grid, RecipeKind, Stack,
};
use pocketrust::packets::{
    container_data_packets, container_open_block_packet,
    container_open_block_sequence, crafting_data_empty_packet,
    crafting_data_packet, crafting_data_stats, recipe_by_network_id,
    recipe_network_id, ItemStack,
};

const PK_CONTAINER_OPEN: u8 = 0x2E;
const PK_INVENTORY_CONTENT: u8 = 0x31;
const PK_CONTAINER_SET_DATA: u8 = 0x33;
const PK_CRAFTING_DATA: u8 = 0x34;
const PK_BLOCK_ACTOR_DATA: u8 = 0x38;

fn read_varuint(data: &[u8], pos: &mut usize) -> u64 {
    let mut result: u64 = 0;
    let mut shift = 0;
    loop {
        let b = data[*pos];
        *pos += 1;
        result |= ((b & 0x7F) as u64) << shift;
        if b & 0x80 == 0 {
            return result;
        }
        shift += 7;
    }
}

fn read_varint(data: &[u8], pos: &mut usize) -> i64 {
    let v = read_varuint(data, pos);
    ((v >> 1) as i64) ^ -((v & 1) as i64)
}

/// Decode ContainerOpen: id, window id, window type, UBlockPos,
/// target actor id. Returns (window, type, pos, actor).
fn decode_container_open(pkt: &[u8]) -> (u8, u8, (i32, i32, i32), i64) {
    assert_eq!(pkt[0], PK_CONTAINER_OPEN, "packet id");
    let (window, wtype) = (pkt[1], pkt[2]);
    let mut pos = 3usize;
    let x = read_varint(pkt, &mut pos) as i32;
    let y = read_varuint(pkt, &mut pos) as i32;
    let z = read_varint(pkt, &mut pos) as i32;
    let actor = read_varint(pkt, &mut pos);
    assert_eq!(pos, pkt.len(), "no trailing bytes in ContainerOpen");
    (window, wtype, (x, y, z), actor)
}

fn grid(cells: &[Option<&str>]) -> Vec<Option<Stack>> {
    cells
        .iter()
        .map(|c| c.map(|n| Stack::new(n, 1)))
        .collect()
}

#[test]
fn chest_open_sequence_is_be_data_then_open_actor_minus_one_then_content() {
    let mut store = ContainerStore::new();
    let pos = BlockPos::new(0, 10, 64, -3);
    let chest = store.get_or_create(ContainerKind::Chest, pos);
    chest.slots[0] = Some(CStack::new("minecraft:diamond", 3));
    let view: Vec<Option<ItemStack>> = store
        .chest_slots(&pos)
        .iter()
        .map(|s| s.as_ref().map(|s| ItemStack::new(s.name.clone(), s.count, s.meta)))
        .collect();
    assert_eq!(view.len(), 27, "single chest view");

    let entity = store.get(&pos).unwrap();
    let seq = container_open_block_sequence(
        entity,
        None,
        7,
        &view,
        Some(dynamic_container_id(pos)),
    );
    let ids: Vec<u8> = seq.iter().map(|p| p[0]).collect();
    assert_eq!(
        ids,
        vec![PK_BLOCK_ACTOR_DATA, PK_CONTAINER_OPEN, PK_INVENTORY_CONTENT],
        "BE data first (client ignores open without it), then open, then content"
    );
    let (window, wtype, open_pos, actor) = decode_container_open(&seq[1]);
    assert_eq!(window, 7);
    assert_eq!(wtype, ContainerKind::Chest.window_type() as u8);
    assert_eq!(open_pos, (10, 64, -3));
    // 0.7.1 root cause: the player's runtime id here made the real
    // client silently ignore the block container.
    assert_eq!(actor, -1, "block container actor id must be -1");
}

#[test]
fn double_chest_pairs_into_54_slot_view_with_stable_dynamic_id() {
    let mut store = ContainerStore::new();
    let a = BlockPos::new(0, 5, 64, 5);
    let b = BlockPos::new(0, 6, 64, 5);
    store.get_or_create(ContainerKind::Chest, a).slots[0] =
        Some(CStack::new("minecraft:apple", 1));
    store.get_or_create(ContainerKind::Chest, b).slots[0] =
        Some(CStack::new("minecraft:bread", 2));
    assert_eq!(store.try_pair_chest(a), Some(b));

    // View order is primary-half first whichever half was clicked.
    for clicked in [a, b] {
        let slots = store.chest_slots(&clicked);
        assert_eq!(slots.len(), 54, "double chest view");
        assert_eq!(slots[0].as_ref().unwrap().name, "minecraft:apple");
        assert_eq!(slots[27].as_ref().unwrap().name, "minecraft:bread");
        assert_eq!(store.chest_slot_owner(&clicked, 27), Some((b, 0)));
    }
    // Dynamic id: stable across opens, never 0, differs per position.
    assert_eq!(dynamic_container_id(a), dynamic_container_id(a));
    assert_ne!(dynamic_container_id(a), 0);
    assert_ne!(dynamic_container_id(a), dynamic_container_id(b));

    // Breaking one half unpairs the other and drops only its contents.
    let (_e, drops) = store.break_block(&a).unwrap();
    assert_eq!(drops.len(), 1);
    assert_eq!(store.get(&b).unwrap().paired_with, None);
    assert_eq!(store.chest_slots(&b).len(), 27);
}

#[test]
fn container_reach_and_lid_rules_gate_opening() {
    let pos = BlockPos::new(0, 0, 64, 0);
    assert!(container_in_range((0.5, 64.5, 0.5), 0, pos, CONTAINER_MAX_DISTANCE));
    assert!(!container_in_range((20.5, 64.5, 0.5), 0, pos, CONTAINER_MAX_DISTANCE));
    assert!(
        !container_in_range((0.5, 64.5, 0.5), 1, pos, CONTAINER_MAX_DISTANCE),
        "other dimension is never in range"
    );
    assert!(should_auto_close((0.5, 64.5, 0.5), 0, false, pos), "death closes");
    assert!(!should_auto_close((0.5, 64.5, 0.5), 0, true, pos));
    // Stacked chests / trapdoor above must not block the lid
    // (the old solid-flag check was a "chest didn't open" path).
    for above in ["minecraft:chest", "minecraft:oak_trapdoor", "minecraft:glass", "minecraft:air"] {
        assert!(!chest_blocked_by_above(above), "{above} must not block");
    }
    assert!(chest_blocked_by_above("minecraft:stone"));
}

#[test]
fn crafting_grid_log_to_planks_to_table_and_chest() {
    // 2x2: one oak log -> 4 oak planks (shapeless, any cell).
    let mut g = grid(&[None, None, None, Some("minecraft:oak_log")]);
    let (recipe, out) = match_grid(&g).expect("log -> planks");
    assert_eq!(out.name, "minecraft:oak_planks");
    assert_eq!(out.count, 4);
    consume_grid(&mut g, recipe);
    assert!(g.iter().all(|c| c.is_none()), "ingredient consumed");

    // 2x2: 4 planks -> crafting table; preview counts stacked cells.
    let mut g: Vec<Option<Stack>> = (0..4)
        .map(|_| Some(Stack::new("minecraft:oak_planks", 3)))
        .collect();
    let (recipe, total, times) = crafting_preview(&g).expect("planks -> table");
    assert_eq!(total.name, "minecraft:crafting_table");
    assert_eq!((total.count, times), (3, 3));
    consume_grid(&mut g, recipe);
    assert!(g.iter().all(|c| c.as_ref().unwrap().count == 2));

    // 3x3 shaped chest, and a broken pattern matches nothing.
    let ring = grid(&[
        Some("minecraft:oak_planks"), Some("minecraft:oak_planks"), Some("minecraft:oak_planks"),
        Some("minecraft:oak_planks"), None, Some("minecraft:oak_planks"),
        Some("minecraft:oak_planks"), Some("minecraft:oak_planks"), Some("minecraft:oak_planks"),
    ]);
    let (_, out) = match_grid(&ring).expect("planks ring -> chest");
    assert_eq!(out.name, "minecraft:chest");
    let mut broken = ring.clone();
    broken[4] = Some(Stack::new("minecraft:oak_planks", 1));
    assert!(match_grid(&broken).is_none(), "filled centre is not a chest");
    assert!(match_grid(&grid(&[None, None, None, None])).is_none());
}

#[test]
fn furnace_smelt_end_to_end_via_crafting_lookups() {
    // The exact closures server.rs injects into tick_furnace.
    let cook = |kind: ContainerKind, item: &str| {
        let rk = match kind {
            ContainerKind::BlastFurnace => RecipeKind::Blasting,
            ContainerKind::Smoker => RecipeKind::Smoking,
            _ => RecipeKind::Smelting,
        };
        cook_result(rk, item).map(|r| (r.output.name.clone(), r.cook_ticks, r.xp))
    };
    let fuel = |item: &str| fuel_ticks(item);
    assert!(fuel_ticks("minecraft:coal") > 0);
    assert_eq!(fuel_ticks("minecraft:stone"), 0);
    // Slot rules agree with the lookups: fuel slot takes coal, not
    // stone; result slot is output-only.
    assert!(slot_accepts(ContainerKind::Furnace, 1, "minecraft:coal"));
    assert!(!slot_accepts(ContainerKind::Furnace, 1, "minecraft:stone"));
    assert!(!slot_accepts(ContainerKind::Furnace, 2, "minecraft:iron_ingot"));

    let mut store = ContainerStore::new();
    let pos = BlockPos::new(0, 0, 64, 0);
    let furnace = store.get_or_create(ContainerKind::Furnace, pos);
    furnace.slots[0] = Some(CStack::new("minecraft:raw_iron", 1));
    furnace.slots[1] = Some(CStack::new("minecraft:coal", 1));
    for _ in 0..400 {
        furnace.tick_furnace(&cook, &fuel, &|_| 64);
        if furnace.slots[2].is_some() {
            break;
        }
    }
    let out = furnace.slots[2].as_ref().expect("raw iron smelted");
    assert_eq!((out.name.as_str(), out.count), ("minecraft:iron_ingot", 1));
    assert!(furnace.slots[0].is_none(), "input consumed");
    assert!(furnace.slots[1].is_none(), "one coal consumed");
    assert!(furnace.xp_stored > 0.0, "smelt xp stored");

    // Open sequence + progress data for the same furnace window.
    let view: Vec<Option<ItemStack>> = furnace
        .slots
        .iter()
        .map(|s| s.as_ref().map(|s| ItemStack::new(s.name.clone(), s.count, s.meta)))
        .collect();
    let seq = container_open_block_sequence(furnace, None, 3, &view, None);
    let ids: Vec<u8> = seq.iter().map(|p| p[0]).collect();
    assert_eq!(ids[0], PK_BLOCK_ACTOR_DATA);
    assert_eq!(ids[1], PK_CONTAINER_OPEN);
    assert!(
        ids[2..].iter().all(|id| *id == PK_INVENTORY_CONTENT) && ids.len() == 5,
        "one InventoryContent per furnace sub-container, got {ids:?}"
    );
    let (_, wtype, _, actor) = decode_container_open(&seq[1]);
    assert_eq!(wtype, 2, "furnace window type");
    assert_eq!(actor, -1);
    let data = container_data_packets(3, furnace);
    assert_eq!(data.len(), 4, "furnace progress keys 0/1/2/4");
    assert!(data.iter().all(|p| p[0] == PK_CONTAINER_SET_DATA && p[1] == 3));
}

#[test]
fn crafting_data_packet_is_full_and_network_ids_round_trip() {
    let pkt = crafting_data_packet();
    assert_eq!(pkt[0], PK_CRAFTING_DATA);
    assert!(
        pkt.len() > 10_000,
        "full CraftingData, not the empty stub ({} bytes)",
        pkt.len()
    );
    let (encoded, _skipped) = crafting_data_stats();
    assert!(encoded > 500, "recipes encoded: {encoded}");
    // Empty form stays the exact 6-byte stub (diagnostic builds).
    assert_eq!(
        crafting_data_empty_packet(),
        vec![PK_CRAFTING_DATA, 0, 0, 0, 0, 1]
    );
    // A grid recipe the client can click in the recipe book must
    // resolve back from its network id to the same recipe.
    let g = grid(&[
        Some("minecraft:oak_planks"), Some("minecraft:oak_planks"),
        Some("minecraft:oak_planks"), Some("minecraft:oak_planks"),
    ]);
    let (recipe, _) = match_grid(&g).unwrap();
    let nid = recipe_network_id(recipe).expect("crafting table has a network id");
    assert!(nid >= 1);
    let back = recipe_by_network_id(nid).expect("network id resolves");
    assert_eq!(back.id, recipe.id);
    assert!(recipe_by_network_id(0).is_none());
}

#[test]
fn crafting_table_open_has_no_be_data_but_actor_minus_one() {
    // Stations without a block entity open directly; the actor id
    // rule still applies.
    let pkt = container_open_block_packet(
        9,
        ContainerKind::CraftingTable.window_type(),
        (1, 65, 2),
    );
    let (window, wtype, pos, actor) = decode_container_open(&pkt);
    assert_eq!((window, wtype, pos, actor), (9, 1, (1, 65, 2), -1));
    assert_eq!(ContainerKind::CraftingTable.slot_count(), 9);
    assert!(ContainerKind::CraftingTable.block_entity_id().is_none());
    assert_eq!(ContainerKind::Chest.block_entity_id(), Some("Chest"));
}
