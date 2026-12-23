//! Lane X performance benchmark: chunk / tick / mob.
//! Run: cargo run --release --example perf_bench
//! Env: PERF_LABEL=<name> (default "bedrock-horizon"),
//!      PERF_ROUNDS=<n>   (default 5, best+median reported),
//!      RAYON_NUM_THREADS=<n> (rayon pool size, recorded).
//!
//! Same source builds against velors (lib crate `pocketrust` in
//! both trees), so BH vs velors numbers are apples-to-apples:
//! identical seed, coordinates, mob mix and round structure.
//! Fresh (uncached) chunk coordinates every round; a checksum is
//! printed so a run that silently did less work is visible.
//!
//! Output: human lines, then `RESULT key=value` lines for tooling.
//! See docs/PERF.md for methodology and the BH vs velors 0.7.2 run.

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
                .and_then(|l| l.split_whitespace().nth(1)?.parse().ok())
        })
        .unwrap_or(0)
}

fn load1() -> f64 {
    std::fs::read_to_string("/proc/loadavg")
        .ok()
        .and_then(|s| s.split_whitespace().next()?.parse().ok())
        .unwrap_or(-1.0)
}

struct FlatWorld;
impl BlockAccess for FlatWorld {
    fn block_name(&self, _x: i32, y: i32, _z: i32, _d: i32) -> Cow<'_, str> {
        if y <= 63 {
            Cow::Borrowed("minecraft:grass_block")
        } else {
            Cow::Borrowed("minecraft:air")
        }
    }
    fn surface_height(&self, _x: i32, _z: i32, _d: i32) -> i32 {
        63
    }
    fn biome_at(&self, _x: i32, _z: i32, _d: i32) -> i32 {
        1
    }
}

/// (best, median) of per-round samples.
fn stats(mut v: Vec<f64>) -> (f64, f64) {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let best = v[0];
    let median = if v.len() % 2 == 1 {
        v[v.len() / 2]
    } else {
        (v[v.len() / 2 - 1] + v[v.len() / 2]) / 2.0
    };
    (best, median)
}

fn report(key: &str, unit: &str, samples: Vec<f64>) {
    let (best, median) = stats(samples);
    println!("{key:<28} best {best:>9.3} {unit}   median {median:>9.3} {unit}");
    println!("RESULT {key}_best={best:.4}");
    println!("RESULT {key}_median={median:.4}");
}

fn mob_tick_ms(count: usize, parallel: bool, rounds: usize) -> Vec<f64> {
    let world = FlatWorld;
    let player = PlayerView::new(1, [0.5, 64.0, 0.5]);
    let kinds = ["zombie", "skeleton", "spider", "creeper", "pig"];
    let make = || -> Vec<_> {
        (0..count)
            .map(|i| {
                let x = (i % 40) as f64 * 1.5 - 29.0;
                let z = (i / 40) as f64 * 1.5 - 18.0;
                spawn_mob(
                    1000 + i as i64,
                    kinds[i % kinds.len()],
                    [x, 64.0, z],
                    0,
                    false,
                    false,
                    None,
                    None,
                )
            })
            .collect()
    };
    let mut out = Vec::new();
    for _ in 0..rounds {
        let mut mobs = make();
        let t0 = Instant::now();
        for t in 0..40u64 {
            let ctx = TickContext {
                tick: t,
                time_of_day: 18000,
                difficulty: 2,
                ..Default::default()
            };
            if parallel {
                tick_mobs(&mut mobs, &world, std::slice::from_ref(&player), &ctx, 0.05);
            } else {
                tick_mobs_single(&mut mobs, &world, std::slice::from_ref(&player), &ctx, 0.05);
            }
        }
        out.push(t0.elapsed().as_secs_f64() * 1000.0 / 40.0);
        std::hint::black_box(mobs.len());
    }
    out
}

fn main() {
    let label = std::env::var("PERF_LABEL").unwrap_or_else(|_| "bedrock-horizon".into());
    let rounds: usize = std::env::var("PERF_ROUNDS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(5);
    println!(
        "perf_bench label={label} rounds={rounds} rayon_threads={} seed={WORLD_SEED} load1={:.2}",
        rayon::current_num_threads(),
        load1()
    );
    println!("RESULT label={label}");
    println!("RESULT rayon_threads={}", rayon::current_num_threads());
    println!("RESULT load1_start={:.2}", load1());

    // Warm up registry + perm cache (not timed).
    let _ = generate_chunk(0, 0, WORLD_SEED);
    let rss_warm = rss_kb();
    println!("rss after warmup: {rss_warm} KiB");
    println!("RESULT rss_warm_kb={rss_warm}");

    let mut checksum: i64 = 0;

    // --- chunk gen, single thread: 40 fresh chunks/round
    let mut s = Vec::new();
    for round in 0..rounds {
        let base = 1000 + round as i32 * 100;
        let t0 = Instant::now();
        for i in 0..40 {
            let c = generate_chunk(base + i % 8, base + i / 8, WORLD_SEED);
            checksum = checksum.wrapping_add(c.blocks[12345] as i64);
        }
        s.push(t0.elapsed().as_secs_f64() * 1000.0 / 40.0);
    }
    report("chunk_gen_single_ms", "ms/chunk", s);

    // --- chunk gen, parallel: 100 fresh chunks/round (rayon pool)
    let mut s = Vec::new();
    for round in 0..rounds {
        let base = 2000 + round as i32 * 100;
        let coords: Vec<(i32, i32)> =
            (0..100).map(|i| (base + i % 10, base + i / 10)).collect();
        let t0 = Instant::now();
        let chunks = generate_chunks(&coords, WORLD_SEED);
        checksum = checksum.wrapping_add(chunks[0].blocks[999] as i64);
        s.push(t0.elapsed().as_secs_f64() * 1000.0 / 100.0);
    }
    report("chunk_gen_parallel_ms", "ms/chunk", s);

    // --- LevelChunk packet encode only: 40 pre-generated chunks
    let pre: Vec<_> = (0..40)
        .map(|i| generate_chunk(3000 + i % 8, 3000 + i / 8, WORLD_SEED))
        .collect();
    let mut packet_bytes = 0usize;
    let mut s = Vec::new();
    for _ in 0..rounds {
        let t0 = Instant::now();
        for c in &pre {
            let p = level_chunk_packet(c, None);
            packet_bytes = p.len();
            checksum = checksum.wrapping_add(p[10] as i64);
        }
        s.push(t0.elapsed().as_secs_f64() * 1000.0 / 40.0);
    }
    report("chunk_encode_ms", "ms/chunk", s);
    println!("RESULT packet_bytes={packet_bytes}");
    println!("RESULT chunk_block_bytes={}", pre[0].blocks.len() * 4);

    // --- join burst: 137 chunks via World (structures + encode,
    //     the rayon path a joining player triggers)
    let mut s = Vec::new();
    let mut wire_kib = 0.0f64;
    for round in 0..rounds {
        let world = World::new(WORLD_SEED);
        let base = 4000 + round as i32 * 100;
        let coords: Vec<(i32, i32, i32)> = (0..137)
            .map(|i| (0, base + i % 12 - 6, base + i / 12 - 6))
            .collect();
        let t0 = Instant::now();
        let packets = world.chunk_packets_parallel(&coords);
        let total: usize = packets.iter().map(|p| p.len()).sum();
        checksum = checksum.wrapping_add(total as i64);
        wire_kib = total as f64 / 1024.0;
        s.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    report("join_burst_137_ms", "ms total", s);
    println!("RESULT join_wire_kib={wire_kib:.1}");

    // --- mob tick: 200 and 1000 mobs, single vs parallel.
    //     40 ticks/round, night, difficulty 2, one player at origin.
    report("mob200_tick_single_ms", "ms/tick", mob_tick_ms(200, false, rounds));
    report("mob200_tick_parallel_ms", "ms/tick", mob_tick_ms(200, true, rounds));
    report("mob1000_tick_single_ms", "ms/tick", mob_tick_ms(1000, false, rounds));
    report("mob1000_tick_parallel_ms", "ms/tick", mob_tick_ms(1000, true, rounds));

    // --- synthetic server tick: 200-mob parallel tick + encode of
    //     2 streamed chunks per tick, 100 ticks/round. NOT the real
    //     tick_world (no players/network/redstone); it sizes the
    //     two known hot paths against the 50 ms/tick TPS budget.
    let world = FlatWorld;
    let player = PlayerView::new(1, [0.5, 64.0, 0.5]);
    let mut s = Vec::new();
    for _ in 0..rounds {
        let mut mobs: Vec<_> = (0..200)
            .map(|i| {
                let kinds = ["zombie", "skeleton", "spider", "creeper", "pig"];
                spawn_mob(
                    5000 + i as i64,
                    kinds[i % 5],
                    [(i % 20) as f64 * 1.5 - 14.0, 64.0, (i / 20) as f64 * 1.5 - 7.0],
                    0,
                    false,
                    false,
                    None,
                    None,
                )
            })
            .collect();
        let t0 = Instant::now();
        for t in 0..100u64 {
            let ctx = TickContext {
                tick: t,
                time_of_day: 18000,
                difficulty: 2,
                ..Default::default()
            };
            tick_mobs(&mut mobs, &world, std::slice::from_ref(&player), &ctx, 0.05);
            for k in 0..2 {
                let p = level_chunk_packet(&pre[(t as usize * 2 + k) % pre.len()], None);
                checksum = checksum.wrapping_add(p[10] as i64);
            }
        }
        s.push(t0.elapsed().as_secs_f64() * 1000.0 / 100.0);
    }
    report("tick_synthetic_ms", "ms/tick", s);

    println!("RESULT rss_end_kb={}", rss_kb());
    println!("RESULT load1_end={:.2}", load1());
    println!("RESULT checksum={checksum}");
}
