//! A mob's baked model record (shim; upstream `horizon-client/src/mobs/model.rs`
//! also packs normals for the renderer, which the Bedrock server has none of).

/// Plain-old-data quad: every field is `Copy`, so it must be `Copy` too —
/// otherwise a polygon cannot be read out of a borrowed `Part` without a
/// clone. `PartialEq` (here and on `Part`) lets baked models be compared
/// and deduplicated, like the other record types in `mobs`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Polygon {
    pub normal: [f32; 3],
    pub vertices: [[f32; 5]; 4],
    /// The model's render type culls back faces (`entityCutoutCull`: the bat,
    /// the baby turtle).
    pub cull_back: bool,
}

/// One named part of a mob model, with its pose and children.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub name: String,
    pub pose: [f32; 9],
    pub polygons: Vec<Polygon>,
    pub children: Vec<Part>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quad(cull_back: bool) -> Polygon {
        Polygon {
            normal: [0.0, 0.0, 1.0],
            vertices: [
                [0.0, 0.0, 0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0, 1.0, 0.0],
                [1.0, 1.0, 0.0, 1.0, 1.0],
                [0.0, 1.0, 0.0, 0.0, 1.0],
            ],
            cull_back,
        }
    }

    #[test]
    fn polygon_is_copy_and_model_trees_compare_by_value() {
        let root = Part {
            name: "root".into(),
            pose: [0.0; 9],
            polygons: vec![quad(true)],
            children: vec![Part {
                name: "head".into(),
                pose: [0.0; 9],
                polygons: vec![quad(false)],
                children: Vec::new(),
            }],
        };
        // Copy out of a borrowed part; the original stays usable.
        let copied: Polygon = root.polygons[0];
        assert_eq!(copied, quad(true));
        assert_eq!(root.polygons.len(), 1);
        // Whole-tree value equality, including the cull flag on children.
        assert_eq!(root, root.clone());
        let mut flipped = root.clone();
        flipped.children[0].polygons[0].cull_back = true;
        assert_ne!(root, flipped);
    }
}
