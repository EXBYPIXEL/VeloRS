//! Phase C benchmark harness (not part of the server binary).
//! Run: cargo run --release --example bench
//!
//! Measures, on fresh (uncached) coordinates each round:
//!  - single-thread chunk generation (ms/chunk, worldgen only)
//!  - parallel chunk generation, 100 chunks (rayon)
//!  - LevelChunk packet encoding (ms/chunk, pre-generated chunks)
//!  - join burst: 137 chunks generate+encode via World (structures
//!    included, rayon chunk pool path used on player join)
//!  - 200-mob tick (parallel and single-thread)
//!  - memory: RSS + bytes per cached chunk / packet
//! Each figure is the best of 3 rounds (shared CI CPU is noisy).

use pocketrust::config::WORLD_SEED;
use pocketrust::entities::{
    spawn_mob, tick_mobs, tick_mobs_single, BlockAccess, PlayerView,
    TickContext,
};
use pocketrust::server::World;
use pocketrust::worldgen::{
    generate_chunk, generate_chunks, level_chunk_packet,
};
use std::borrow::Cow;
use std::time::Instant;

fn rss_kb() -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines()
                .find(|l| l.starts_with("VmRSS:"))
                .and_then(|l| {
                    l.split_whitespace().nth(1)?.parse().ok()
                })
        })
        .unwrap_or(0)
}

struct FlatWorld;
impl BlockAccess for FlatWorld {
    fn block_name(&self, _x: i32, y: i32, _z: i32, _d: i32)
        -> Cow<'_, str>
    {
        if y <= 63 { Cow::Borrowed("minecraft:grass_block") }
        else { Cow::Borrowed("minecraft:air") }
    }
    fn surface_height(&self, _x: i32, _z: i32, _d: i32) -> i32 { 63 }
    fn biome_at(&self, _x: i32, _z: i32, _d: i32) -> i32 { 1 }
}

fn main() {
    println!("velors bench ({} rayon threads, seed {})",
             rayon::current_num_threads(), WORLD_SEED);
    // Warm up registry + perm cache.
    let _ = generate_chunk(0, 0, WORLD_SEED);
    println!("rss after warmup: {} KiB", rss_kb());

    // --- single-thread chunk gen: 40 fresh chunks/round
    let mut best = f64::INFINITY;
    let mut checksum: i64 = 0;
    for round in 0..3 {
        let base = 1000 + round * 100;
        let t0 = Instant::now();
        for i in 0..40 {
            let c = generate_chunk(base + i % 8, base + i / 8,
                                   WORLD_SEED);
            checksum = checksum.wrapping_add(c.blocks[12345] as i64);
        }
        best = best.min(t0.elapsed().as_secs_f64() * 1000.0 / 40.0);
    }
    println!("chunk gen single:        {best:.3} ms/chunk");

    // --- parallel chunk gen: 100 fresh chunks/round
    let mut best_par = f64::INFINITY;
    for round in 0..3 {
        let base = 2000 + round * 100;
        let coords: Vec<(i32, i32)> = (0..100)
            .map(|i| (base + i % 10, base + i / 10)).collect();
        let t0 = Instant::now();
        let chunks = generate_chunks(&coords, WORLD_SEED);
        checksum = checksum.wrapping_add(chunks[0].blocks[999] as i64);
        best_par = best_par
            .min(t0.elapsed().as_secs_f64() * 1000.0 / 100.0);
    }
    println!("chunk gen parallel x100: {best_par:.3} ms/chunk \
              (scaling {:.2}x)", best / best_par);

    // --- packet encode: pre-generated chunks, encode only
    let pre: Vec<_> = (0..40)
        .map(|i| generate_chunk(3000 + i % 8, 3000 + i / 8, WORLD_SEED))
        .collect();
    let mut best_enc = f64::INFINITY;
    let mut packet_bytes = 0usize;
    for _ in 0..3 {
        let t0 = Instant::now();
        for c in &pre {
            let p = level_chunk_packet(c, None);
            packet_bytes = p.len();
            checksum = checksum.wrapping_add(p[10] as i64);
        }
        best_enc = best_enc
            .min(t0.elapsed().as_secs_f64() * 1000.0 / 40.0);
    }
    println!("chunk packet encode:     {best_enc:.3} ms/chunk \
              (packet {packet_bytes} B)");

    // --- join burst: 137 chunks via World (structures + encode)
    let mut best_join = f64::INFINITY;
    for round in 0..3 {
        let world = World::new(WORLD_SEED);
        let base = 4000 + round * 100;
        let coords: Vec<(i32, i32, i32)> = (0..137)
            .map(|i| (0, base + i % 12 - 6, base + i / 12 - 6))
            .collect();
        let t0 = Instant::now();
        let packets = world.chunk_packets_parallel(&coords);
        let total: usize = packets.iter().map(|p| p.len()).sum();
        checksum = checksum.wrapping_add(total as i64);
        best_join = best_join.min(t0.elapsed().as_secs_f64() * 1000.0);
        println!("  join round {round}: {:.1} ms, {} packets, \
                  {:.1} KiB wire, rss {} KiB",
                 t0.elapsed().as_secs_f64() * 1000.0, packets.len(),
                 total as f64 / 1024.0, rss_kb());
    }
    println!("join burst 137 chunks:   {best_join:.1} ms total \
              ({:.3} ms/chunk)", best_join / 137.0);

    // --- 200-mob tick
    let world = FlatWorld;
    let player = PlayerView::new(1, [0.5, 64.0, 0.5]);
    let make = || -> Vec<_> {
        (0..200).map(|i| {
            let x = (i % 20) as f64 * 1.5 - 14.0;
            let z = (i / 20) as f64 * 1.5 - 7.0;
            let kind = ["zombie", "skeleton", "spider", "creeper",
                        "pig"][i % 5];
            spawn_mob(1000 + i as i64, kind, [x, 64.0, z], 0,
                      false, false, None, None)
        }).collect()
    };
    let ctx = |t: u64| TickContext {
        tick: t, time_of_day: 18000, difficulty: 2, ..Default::default()
    };
    for parallel in [false, true] {
        let mut best_tick = f64::INFINITY;
        for _ in 0..3 {
            let mut mobs = make();
            let t0 = Instant::now();
            for t in 0..40u64 {
                if parallel {
                    tick_mobs(&mut mobs, &world,
                              std::slice::from_ref(&player), &ctx(t),
                              0.05);
                } else {
                    tick_mobs_single(&mut mobs, &world,
                                     std::slice::from_ref(&player),
                                     &ctx(t), 0.05);
                }
            }
            best_tick = best_tick
                .min(t0.elapsed().as_secs_f64() * 1000.0 / 40.0);
        }
        println!("200-mob tick {}: {:.3} ms/tick",
                 if parallel { "parallel" } else { "single  " },
                 best_tick);
    }

    let chunk_bytes = pre[0].blocks.len() * 4;
    println!("memory: chunk blocks {chunk_bytes} B/chunk, \
              packet {packet_bytes} B/chunk, rss {} KiB, \
              checksum {checksum}", rss_kb());
}
