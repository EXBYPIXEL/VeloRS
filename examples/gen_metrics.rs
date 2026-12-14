//! Generation metrics for vanilla comparison (BDS black-box QA
//! substitute while minecraft.net is unreachable from the VM):
//! biome census, height distribution and land/ocean/mountain
//! fractions sampled over a wide area for several seeds, plus
//! nether biome census and end island coverage. The same metrics
//! computed from a BDS world dump (tools/bds_diff.py) diff
//! directly against this output.
//!
//! Run: cargo run --release --example gen_metrics [seed ...]

use pocketrust::dimensions::{end_column, nether_biome_at};
use pocketrust::worldgen::{biome_name, Gen};
use std::collections::HashMap;

fn census(name: &str, counts: &HashMap<i32, usize>, total: usize) {
    let mut v: Vec<_> = counts.iter().collect();
    v.sort_by_key(|(_, n)| std::cmp::Reverse(**n));
    println!("{name} census ({} kinds):", v.len());
    for (id, n) in v {
        println!("  {:28} {:6.2}%", biome_name(*id).unwrap_or(match *id {
                     8 => "nether_wastes", 178 => "soul_sand_valley",
                     179 => "crimson_forest", 180 => "warped_forest",
                     181 => "basalt_deltas", _ => "?",
                 }),
                 *n as f64 * 100.0 / total as f64);
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let seeds: Vec<i64> = if args.is_empty() {
        vec![20261214, 1, 42, -12345]
    } else {
        args.iter().filter_map(|a| a.parse().ok()).collect()
    };
    for seed in seeds {
        let mut gen = Gen::new(seed);
        let mut biomes: HashMap<i32, usize> = HashMap::new();
        let mut heights: Vec<i32> = Vec::new();
        let (mut ocean, mut beach, mut mountain) = (0usize, 0, 0);
        // Sample every 16 blocks over +-4096 (513x513 columns).
        for z in (-4096..=4096).step_by(16) {
            for x in (-4096..=4096).step_by(16) {
                let col = gen.column_at(x, z);
                *biomes.entry(col.biome).or_insert(0) += 1;
                heights.push(col.height);
                if col.height < 63 {
                    ocean += 1;
                } else if col.height <= 64 {
                    beach += 1;
                }
                if col.height >= 110 {
                    mountain += 1;
                }
            }
        }
        let total = heights.len();
        heights.sort_unstable();
        let pct = |p: f64| heights[((total as f64 * p) as usize)
            .min(total - 1)];
        let mean = heights.iter().sum::<i32>() as f64 / total as f64;
        println!("== seed {seed}: {total} columns over +-4096");
        println!("height mean {mean:.1} p5 {} p25 {} median {} \
                  p75 {} p95 {} max {}",
                 pct(0.05), pct(0.25), pct(0.5), pct(0.75),
                 pct(0.95), heights[total - 1]);
        println!("ocean {:.1}%  shore(63-64) {:.1}%  \
                  mountain(>=110) {:.1}%",
                 ocean as f64 * 100.0 / total as f64,
                 beach as f64 * 100.0 / total as f64,
                 mountain as f64 * 100.0 / total as f64);
        census("overworld biome", &biomes, total);

        // Nether biome census (sample every 16 over +-2048).
        let mut nether: HashMap<i32, usize> = HashMap::new();
        let mut n = 0usize;
        for z in (-2048..=2048).step_by(16) {
            for x in (-2048..=2048).step_by(16) {
                *nether.entry(nether_biome_at(&gen, x, z))
                    .or_insert(0) += 1;
                n += 1;
            }
        }
        census("nether biome", &nether, n);

        // End island coverage in the outer ring (r 1000..3000).
        let (mut land, mut ring) = (0usize, 0usize);
        for z in (-3000..=3000).step_by(32) {
            for x in (-3000..=3000).step_by(32) {
                let r = ((x * x + z * z) as f64).sqrt();
                if (1000.0..3000.0).contains(&r) {
                    ring += 1;
                    if end_column(&gen, x, z).0 > 0 {
                        land += 1;
                    }
                }
            }
        }
        println!("end outer-ring island coverage {:.1}%",
                 land as f64 * 100.0 / ring.max(1) as f64);
    }
}
