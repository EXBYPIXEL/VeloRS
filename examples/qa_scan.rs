//! Phase D generation QA scan: floating / misplaced feature audit
//! + biome/height map (PPM).
//!
//! Run: cargo run --release --example qa_scan [-- <radius_chunks> <seed>]
//! Generates a (2r+1)^2 chunk grid around spawn with structures
//! (the server path), audits the interior with
//! `worldgen::audit_features`, prints violation counts by kind and
//! block with examples, writes qa/phase_d_map.ppm, and exits
//! non-zero if any violation is found (floating features must be 0).

use pocketrust::config::{GenOptions, WORLD_SEED};
use pocketrust::structures::generate_chunk_with_options;
use pocketrust::worldgen::{audit_features, biome_name};
use std::collections::HashMap;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let radius: i32 = args.get(1).and_then(|a| a.parse().ok()).unwrap_or(6);
    let seed: i64 = args.get(2).and_then(|a| a.parse().ok())
        .unwrap_or(WORLD_SEED);
    let with_structures = args.get(3).map(|a| a != "nostructures")
        .unwrap_or(true);
    let (ocx, ocz): (i32, i32) = (args.get(4).and_then(|a| a.parse().ok()).unwrap_or(0),
                                  args.get(5).and_then(|a| a.parse().ok()).unwrap_or(0));
    let opts = GenOptions::default();
    let mut coords = Vec::new();
    for cx in -radius..=radius {
        for cz in -radius..=radius {
            coords.push((cx + ocx, cz + ocz));
        }
    }
    println!("qa_scan: {} chunks (radius {}), seed {}, structures {}",
             coords.len(), radius, seed, with_structures);
    let chunks: Vec<_> = coords.iter().map(|&(cx, cz)| {
        if with_structures {
            generate_chunk_with_options(cx, cz, seed, opts)
        } else {
            pocketrust::worldgen::generate_chunk(cx, cz, seed)
        }
    }).collect();

    // Biome / height census.
    let mut biomes: HashMap<i32, usize> = HashMap::new();
    for c in &chunks {
        for b in c.biomes {
            *biomes.entry(b).or_insert(0) += 1;
        }
    }
    let mut bl: Vec<_> = biomes.iter().collect();
    bl.sort_by_key(|(_, n)| std::cmp::Reverse(**n));
    println!("biomes ({}): {}", bl.len(), bl.iter()
        .map(|(id, n)| format!("{}={}", biome_name(**id).unwrap_or("?"), n))
        .collect::<Vec<_>>().join(" "));

    // Map: one pixel per column, colour by height/biome-ish.
    let size = ((2 * radius + 1) * 16) as usize;
    let mut ppm = format!("P6\n{size} {size}\n255\n").into_bytes();
    let mut grid: HashMap<(i32, i32), (i32, i32)> = HashMap::new();
    for c in &chunks {
        for lx in 0..16 {
            for lz in 0..16 {
                grid.insert((c.cx * 16 + lx, c.cz * 16 + lz),
                            (c.heights[(lx * 16 + lz) as usize],
                             c.biomes[(lx * 16 + lz) as usize]));
            }
        }
    }
    for z in ocz * 16 - radius * 16..=ocz * 16 + radius * 16 + 15 {
        for x in ocx * 16 - radius * 16..=ocx * 16 + radius * 16 + 15 {
            let (h, _b) = grid.get(&(x, z)).copied().unwrap_or((63, 0));
            let (r, g, b) = if h < 63 {
                let d = ((63 - h) as f64 / 40.0).clamp(0.0, 1.0);
                (30, (80.0 + 60.0 * (1.0 - d)) as u8, 180)
            } else if h > 110 {
                (240, 240, 245)
            } else if h > 85 {
                (150, 140, 130)
            } else {
                (60, (140 + (h - 63) * 2).min(220) as u8, 60)
            };
            ppm.extend_from_slice(&[r, g, b]);
        }
    }
    let _ = std::fs::create_dir_all("qa");
    std::fs::write("qa/phase_d_map.ppm", &ppm).unwrap();
    println!("map: qa/phase_d_map.ppm ({size}x{size})");

    let violations = audit_features(&chunks);
    let mut by_kind: HashMap<&str, usize> = HashMap::new();
    let mut by_block: HashMap<&str, usize> = HashMap::new();
    for v in &violations {
        *by_kind.entry(v.kind).or_insert(0) += 1;
        *by_block.entry(v.block.as_str()).or_insert(0) += 1;
    }
    println!("violations total: {}", violations.len());
    let mut kinds: Vec<_> = by_kind.iter().collect();
    kinds.sort_by_key(|(_, n)| std::cmp::Reverse(**n));
    for (k, n) in &kinds {
        println!("  {k}: {n}");
    }
    let mut blocks: Vec<_> = by_block.iter().collect();
    blocks.sort_by_key(|(_, n)| std::cmp::Reverse(**n));
    for (b, n) in blocks.iter().take(25) {
        println!("  block {b}: {n}");
    }
    for (k, _) in &kinds {
        for v in violations.iter().filter(|v| v.kind == **k).take(6) {
            println!("  e.g. {} {} at {:?} {}", v.kind, v.block, v.pos,
                     v.detail);
        }
    }
    if violations.is_empty() {
        println!("QA PASS: floating/misplaced features = 0");
    } else {
        println!("QA FAIL: floating/misplaced features = {}",
                 violations.len());
        std::process::exit(1);
    }
}
