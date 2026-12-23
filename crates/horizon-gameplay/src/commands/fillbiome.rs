//! `/fillbiome`.
//! Demoted (2026-12-18): no Bedrock production caller — declared
//! `#[cfg(test)] pub(crate)` in `mod.rs`, so not compiled into
//! production, not public API, and not live/PASS; kept only
//! under its unit tests. See the honest header in `mod.rs`.
use super::host::{CommandHost, R};
use horizon_client::{
    command::{Arg, Context},
    text::Text,
};

/// What `/fillbiome` needs from the game: the world's biome cells and its position arguments.
pub trait FillbiomeHost: CommandHost {
    /// `BlockPosArgument.getLoadedBlockPos`.
    fn block_pos_arg(&self, ctx: &Context, name: &str) -> R<[i32; 3]>;
    /// The `max_block_modifications` game rule.
    fn max_block_modifications(&mut self) -> i32;
    /// The index of the biome named `name` in the world's biome table.
    fn biome_index(&self, name: &str) -> Option<usize>;
    /// Whether the column `key` is loaded.
    fn column_loaded(&self, key: (i32, i32)) -> bool;
    /// The biome index of the cell holding `(x, y, z)`; none when its column is not loaded.
    fn biome_cell_at(&self, x: i32, y: i32, z: i32) -> Option<u16>;
    /// Whether the biome `current` (an index) matches the `filter` argument.
    fn biome_matches_filter(&self, filter: &str, current: u16) -> bool;
    /// Sets the biome cell holding `(x, y, z)` to the biome index `target`.
    fn set_biome_cell_at(&mut self, x: i32, y: i32, z: i32, target: usize);
    /// The tail of a biome change: save, re-mesh and resend the `touched` columns.
    fn commit_biome_columns(
        &mut self,
        touched: &std::collections::HashSet<(i32, i32)>,
        columns: &[(i32, i32)],
    );
}

fn num(n: impl std::fmt::Display) -> Text {
    Text::literal(n.to_string())
}

/// The block volume of the region the corners specify, before it is
/// quantized to biome cells: vanilla measures the `max_block_modifications`
/// limit against this box, so a 32-block span that starts inside a cell
/// is at the default limit, not over it. `i128` keeps extreme corners
/// from overflowing the span or the product.
fn box_volume(a: [i32; 3], b: [i32; 3]) -> i128 {
    (0..3)
        .map(|axis| (i128::from(a[axis]) - i128::from(b[axis])).abs() + 1)
        .product()
}

/// `/fillbiome <from> <to> <biome> [replace <filter>]`.
pub fn fillbiome(host: &mut dyn FillbiomeHost, ctx: &Context) -> R<i32> {
    let Some(Arg::Resource(biome)) = ctx.get("biome").cloned() else {
        return Ok(0);
    };
    // BlockPosArgument.getLoadedBlockPos on both corners first.
    let (a, b) = (
        host.block_pos_arg(ctx, "from")?,
        host.block_pos_arg(ctx, "to")?,
    );
    // The specified box, for the volume limit and the success message.
    let lo = [a[0].min(b[0]), a[1].min(b[1]), a[2].min(b[2])];
    let hi = [a[0].max(b[0]), a[1].max(b[1]), a[2].max(b[2])];
    let volume = box_volume(a, b);
    let limit = host.max_block_modifications();
    if volume > i128::from(limit) {
        return Err(host.error("commands.fillbiome.toobig", &[&limit, &volume]));
    }
    let Some(target) = host.biome_index(&biome) else {
        return Err(host.error(
            "argument.resource.not_found",
            &[&biome, &"minecraft:worldgen/biome"],
        ));
    };
    let filter = match ctx.get("filter") {
        Some(Arg::Resource(f)) => Some(f.clone()),
        _ => None,
    };
    // Quantize to biome cells (`QuartPos`, horizon-core biome
    // single owner) for the cells actually written.
    let q = horizon_core::biome::quart_origin_axis;
    let qlo = [q(lo[0]), q(lo[1]), q(lo[2])];
    let qhi = [q(hi[0]), q(hi[1]), q(hi[2])];
    for cz in (qlo[2] >> 4)..=(qhi[2] >> 4) {
        for cx in (qlo[0] >> 4)..=(qhi[0] >> 4) {
            if !host.column_loaded((cx, cz)) {
                return Err(host.error("argument.pos.unloaded", &[]));
            }
        }
    }
    let mut changed = 0;
    let mut touched = std::collections::HashSet::new();
    for z in (qlo[2]..=qhi[2]).step_by(4) {
        for y in (qlo[1]..=qhi[1]).step_by(4) {
            for x in (qlo[0]..=qhi[0]).step_by(4) {
                let key = (x >> 4, z >> 4);
                let Some(current) = host.biome_cell_at(x, y, z) else {
                    continue;
                };
                if let Some(f) = &filter
                    && !host.biome_matches_filter(f, current)
                {
                    continue;
                }
                if usize::from(current) == target {
                    continue;
                }
                host.set_biome_cell_at(x, y, z, target);
                touched.insert(key);
                changed += 1;
            }
        }
    }
    if changed == 0 {
        return Err(host.error("commands.fillbiome.no_changes", &[]));
    }
    let columns: Vec<(i32, i32)> = ((qlo[2] >> 4)..=(qhi[2] >> 4))
        .flat_map(|cz| ((qlo[0] >> 4)..=(qhi[0] >> 4)).map(move |cx| (cx, cz)))
        .filter(|key| touched.contains(key))
        .collect();
    host.commit_biome_columns(&touched, &columns);
    host.feedback(Text::translate(
        "commands.fillbiome.success.count",
        &[
            num(changed),
            num(lo[0]),
            num(lo[1]),
            num(lo[2]),
            num(hi[0]),
            num(hi[1]),
            num(hi[2]),
        ],
    ));
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::box_volume;

    /// The limit is measured on the specified box, not the quantized
    /// biome-cell box: 1..=32 on each axis is exactly the default
    /// 32768 limit, even though its cells span 0..=32.
    #[test]
    fn volume_is_the_specified_box_not_the_quantized_cells() {
        assert_eq!(box_volume([1, 1, 1], [32, 32, 32]), 32768);
        assert_eq!(box_volume([32, 32, 32], [1, 1, 1]), 32768);
        assert_eq!(box_volume([0, 0, 0], [0, 0, 0]), 1);
    }

    /// Extreme corners neither overflow nor wrap under the limit.
    #[test]
    fn volume_of_extreme_corners_does_not_overflow() {
        let span = i128::from(i32::MAX) - i128::from(i32::MIN) + 1;
        assert_eq!(box_volume([i32::MIN; 3], [i32::MAX; 3]), span * span * span);
    }
}
