//! Offline generation dump for BDS comparison: same JSON shape as
//! tools/bds-compare harvest/leveldb_parse. Usage:
//!   gen_dump <seed> <radius_chunks> <out.json>
//! Chunks in [-radius, radius] around origin, generated through the
//! real server chunk path (structures included), no server/spawn.
use pocketrust::registry::{air_hash, registry};
use pocketrust::structures::generate_chunk_with_structures;
use pocketrust::worldgen::{MAX_Y, MIN_Y};
use rayon::prelude::*;
use std::collections::HashMap;
use std::io::Write;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let seed: i64 = args[1].parse().unwrap();
    let radius: i32 = args[2].parse().unwrap();
    let out_path = &args[3];
    let coords: Vec<(i32, i32)> = (-radius..=radius)
        .flat_map(|cx| (-radius..=radius).map(move |cz| (cx, cz)))
        .collect();
    let _ = pocketrust::registry::registry();
    let chunks: Vec<_> = coords
        .par_iter()
        .map(|&(cx, cz)| generate_chunk_with_structures(cx, cz, seed))
        .collect();
    let air = air_hash();
    let mut out = String::from("{\"addr\":\"gen-dump\",\"chunks\":[");
    for (ci, chunk) in chunks.iter().enumerate() {
        if ci > 0 { out.push(','); }
        let mut heights = [-65i32; 256];
        let mut top = [air; 256];
        let mut hist: HashMap<i32, u64> = HashMap::new();
        for lx in 0..16 {
            for lz in 0..16 {
                for y in MIN_Y..=MAX_Y {
                    let b = chunk.block_at(lx, y, lz);
                    if b == air { continue; }
                    *hist.entry(b).or_default() += 1;
                    let col = (lx * 16 + lz) as usize;
                    if y > heights[col] {
                        heights[col] = y;
                        top[col] = b;
                    }
                }
            }
        }
        let fmt_arr = |a: &[i32]| a.iter()
            .map(|v| v.to_string()).collect::<Vec<_>>().join(",");
        let hist_str = hist.iter()
            .map(|(k, v)| format!("\"{k}\":{v}"))
            .collect::<Vec<_>>().join(",");
        let reg = registry();
        let mut names: HashMap<String, u64> = HashMap::new();
        for (k, v) in &hist {
            let n = reg.by_hash.get(k).map(|(n, _)| n.clone())
                .unwrap_or_else(|| format!("hash:{k}"));
            *names.entry(n).or_default() += v;
        }
        let names_str = names.iter()
            .map(|(k, v)| format!("\"{k}\":{v}"))
            .collect::<Vec<_>>().join(",");
        out.push_str(&format!(
            "{{\"cx\":{},\"cz\":{},\"heights\":[{}],\"topBlock\":[{}],\"biomes\":[{}],\"hist\":{{{}}},\"histNames\":{{{}}},\"decodeOk\":true}}",
            chunk.cx, chunk.cz, fmt_arr(&heights), fmt_arr(&top),
            fmt_arr(&chunk.biomes), hist_str, names_str));
    }
    out.push_str("]}");
    std::fs::File::create(out_path).unwrap()
        .write_all(out.as_bytes()).unwrap();
    eprintln!("dumped {} chunks seed {}", chunks.len(), seed);
}
