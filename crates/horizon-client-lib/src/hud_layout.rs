//! Engine GUI draw commands (`horizon_client::hud_layout`), mirroring
//! `mod_api::client::hud_layout::GuiDraw` field for field; the `Text`
//! variant carries the engine text type. Blend/PoseOp/GuiVertex are the
//! shared mod-API records. No HUD is drawn in a Bedrock server; these
//! exist so vendored conversions compile and round-trip.
pub use mod_api::client::hud_layout::{Blend, GuiVertex, PoseOp};
use horizon_client_core::text::Text;
use mod_api::Identifier;
use std::borrow::Cow;

/// One `GuiGraphicsExtractor` call.
#[derive(Clone, Debug, PartialEq)]
pub enum GuiDraw {
    Sprite {
        sprite: Cow<'static, str>,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        region: Option<[i32; 4]>,
        color: u32,
        blend: Blend,
    },
    AtlasSprite {
        sprite: Cow<'static, str>,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        color: u32,
    },
    Blit {
        texture: Cow<'static, str>,
        blend: Blend,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        uv: [f32; 2],
        src: [i32; 2],
        tex: [i32; 2],
        color: u32,
    },
    Texture {
        id: Identifier,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        uv: [f32; 2],
        src: [i32; 2],
        tex: [i32; 2],
        color: u32,
    },
    Fill {
        x0: i32,
        y0: i32,
        x1: i32,
        y1: i32,
        color: u32,
    },
    FillGradient {
        x0: i32,
        y0: i32,
        x1: i32,
        y1: i32,
        top: u32,
        bottom: u32,
    },
    Text {
        text: Text,
        x: i32,
        y: i32,
        color: u32,
        shadow: bool,
    },
    Item {
        slot: u32,
        x: i32,
        y: i32,
        seed: i32,
        scale: [f32; 2],
        pivot: [f32; 2],
    },
    Push(Vec<PoseOp>),
    Pop,
    Triangles(Vec<[GuiVertex; 3]>),
}

impl GuiDraw {
    /// Canonical form of this command.
    ///
    /// The mirrored API record documents `Fill` corners as sorted
    /// (vanilla `fill` sorts them), but the raw variant accepts any
    /// order, so an unsorted `Fill` could be built here and only be
    /// repaired — if at all — at a later conversion boundary. Sorting
    /// here restores the invariant at the type that owns it.
    ///
    /// `FillGradient` is deliberately left untouched: its inversion is
    /// meaningful (one inverted axis draws nothing; both inverted sort
    /// the bounds and flip the colours), so sorting it would change
    /// what is drawn. Every other variant is already canonical.
    pub fn normalized(self) -> Self {
        match self {
            GuiDraw::Fill {
                x0,
                y0,
                x1,
                y1,
                color,
            } => GuiDraw::Fill {
                x0: x0.min(x1),
                y0: y0.min(y1),
                x1: x0.max(x1),
                y1: y0.max(y1),
                color,
            },
            other => other,
        }
    }

    /// Whether this command provably draws nothing, so a conversion or
    /// draw dispatch can skip it outright.
    ///
    /// Conservative: `true` means nothing is drawn; `false` only means
    /// "not proven empty", never a guarantee of visible output. In
    /// particular alpha is not consulted (some blend pipelines, e.g.
    /// crosshair inversion, act regardless of source alpha), negative
    /// widths/heights are not claimed empty (they flip the quad), and
    /// `Text`/`Item`/`Pop` are never claimed empty (`Pop` mutates the
    /// pose stack even though it paints nothing itself).
    ///
    /// `FillGradient` follows its documented semantics: zero area or
    /// inversion on exactly one axis draws nothing, but inversion on
    /// both axes sorts the bounds and flips the colours — it draws,
    /// so it must not be skipped. A plain inverted `Fill` likewise
    /// draws (vanilla sorts its corners); only zero area is empty.
    pub fn is_noop(&self) -> bool {
        match self {
            GuiDraw::Sprite { w, h, .. }
            | GuiDraw::AtlasSprite { w, h, .. }
            | GuiDraw::Blit { w, h, .. }
            | GuiDraw::Texture { w, h, .. } => *w == 0 || *h == 0,
            GuiDraw::Fill { x0, y0, x1, y1, .. } => x0 == x1 || y0 == y1,
            GuiDraw::FillGradient { x0, y0, x1, y1, .. } => {
                x0 == x1 || y0 == y1 || ((x0 > x1) != (y0 > y1))
            }
            GuiDraw::Push(ops) => ops.is_empty(),
            GuiDraw::Triangles(tris) => tris.is_empty(),
            GuiDraw::Text { .. } | GuiDraw::Item { .. } | GuiDraw::Pop => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Blend, GuiDraw, GuiVertex};
    use std::borrow::Cow;

    #[test]
    fn normalized_sorts_fill_corners_and_preserves_gradient_inversion() {
        // Both axes inverted, and only one axis inverted.
        assert_eq!(
            GuiDraw::Fill {
                x0: 30,
                y0: 40,
                x1: 10,
                y1: 5,
                color: 0xFF11_2233,
            }
            .normalized(),
            GuiDraw::Fill {
                x0: 10,
                y0: 5,
                x1: 30,
                y1: 40,
                color: 0xFF11_2233,
            }
        );
        assert_eq!(
            GuiDraw::Fill {
                x0: 30,
                y0: 5,
                x1: 10,
                y1: 40,
                color: 7,
            }
            .normalized(),
            GuiDraw::Fill {
                x0: 10,
                y0: 5,
                x1: 30,
                y1: 40,
                color: 7,
            }
        );
        // Already sorted (including degenerate zero-area) is unchanged
        // and normalization is idempotent.
        let sorted = GuiDraw::Fill {
            x0: 10,
            y0: 10,
            x1: 10,
            y1: 40,
            color: 7,
        };
        assert_eq!(sorted.clone().normalized(), sorted);
        assert_eq!(sorted.clone().normalized().normalized(), sorted);
        // FillGradient inversion carries draw semantics; never sorted.
        let gradient = GuiDraw::FillGradient {
            x0: 30,
            y0: 40,
            x1: 10,
            y1: 5,
            top: 1,
            bottom: 2,
        };
        assert_eq!(gradient.clone().normalized(), gradient);
        // Other variants pass through untouched.
        assert_eq!(GuiDraw::Pop.normalized(), GuiDraw::Pop);
    }

    #[test]
    fn is_noop_skips_only_provably_empty_draws() {
        // Fill: inverted corners still draw (vanilla sorts them);
        // only zero area is empty.
        assert!(!GuiDraw::Fill {
            x0: 30,
            y0: 40,
            x1: 10,
            y1: 5,
            color: 7,
        }
        .is_noop());
        assert!(GuiDraw::Fill {
            x0: 10,
            y0: 5,
            x1: 10,
            y1: 40,
            color: 7,
        }
        .is_noop());
        assert!(GuiDraw::Fill {
            x0: 10,
            y0: 5,
            x1: 30,
            y1: 5,
            color: 7,
        }
        .is_noop());
        // FillGradient: inversion on exactly one axis draws nothing,
        // but both axes inverted draws with flipped colours and must
        // not be skipped.
        assert!(GuiDraw::FillGradient {
            x0: 30,
            y0: 5,
            x1: 10,
            y1: 40,
            top: 1,
            bottom: 2,
        }
        .is_noop());
        assert!(GuiDraw::FillGradient {
            x0: 10,
            y0: 40,
            x1: 30,
            y1: 5,
            top: 1,
            bottom: 2,
        }
        .is_noop());
        assert!(!GuiDraw::FillGradient {
            x0: 30,
            y0: 40,
            x1: 10,
            y1: 5,
            top: 1,
            bottom: 2,
        }
        .is_noop());
        assert!(!GuiDraw::FillGradient {
            x0: 10,
            y0: 5,
            x1: 30,
            y1: 40,
            top: 1,
            bottom: 2,
        }
        .is_noop());
        // Zero width/height quads draw nothing; a negative size flips
        // the quad and is not claimed empty.
        assert!(GuiDraw::Sprite {
            sprite: Cow::Borrowed("s"),
            x: 0,
            y: 0,
            w: 0,
            h: 8,
            region: None,
            color: 7,
            blend: Blend::Textured,
        }
        .is_noop());
        assert!(!GuiDraw::Sprite {
            sprite: Cow::Borrowed("s"),
            x: 0,
            y: 0,
            w: -8,
            h: 8,
            region: None,
            color: 7,
            blend: Blend::Textured,
        }
        .is_noop());
        assert!(GuiDraw::AtlasSprite {
            sprite: Cow::Borrowed("s"),
            x: 0,
            y: 0,
            w: 8,
            h: 0,
            color: 7,
        }
        .is_noop());
        assert!(GuiDraw::Blit {
            texture: Cow::Borrowed("t"),
            blend: Blend::Textured,
            x: 0,
            y: 0,
            w: 0,
            h: 8,
            uv: [0.0, 0.0],
            src: [8, 8],
            tex: [8, 8],
            color: 7,
        }
        .is_noop());
        // Empty batches draw nothing; Pop mutates the pose stack and
        // a non-empty batch is never claimed empty.
        assert!(GuiDraw::Push(Vec::new()).is_noop());
        assert!(GuiDraw::Triangles(Vec::new()).is_noop());
        assert!(!GuiDraw::Triangles(vec![[GuiVertex::default(); 3]]).is_noop());
        assert!(!GuiDraw::Pop.is_noop());
    }
}
