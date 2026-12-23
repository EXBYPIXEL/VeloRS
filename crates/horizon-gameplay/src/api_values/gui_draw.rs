//! Mod API GUI commands to and from the engine's: every variant, field for field.
use super::{TryIntoApi, TryIntoEngine};

macro_rules! gui_draw_value {
    ($draw:expr, $from:ident, $to:ident, $convert:ident($($args:expr),*)) => {
        match $draw {
            $from::Sprite {
                sprite,
                x,
                y,
                w,
                h,
                region,
                color,
                blend,
            } => $to::Sprite {
                sprite: sprite.clone(),
                x: *x,
                y: *y,
                w: *w,
                h: *h,
                region: *region,
                color: *color,
                blend: *blend,
            },
            $from::AtlasSprite {
                sprite,
                x,
                y,
                w,
                h,
                color,
            } => $to::AtlasSprite {
                sprite: sprite.clone(),
                x: *x,
                y: *y,
                w: *w,
                h: *h,
                color: *color,
            },
            $from::Blit {
                texture,
                blend,
                x,
                y,
                w,
                h,
                uv,
                src,
                tex,
                color,
            } => $to::Blit {
                texture: texture.clone(),
                blend: *blend,
                x: *x,
                y: *y,
                w: *w,
                h: *h,
                uv: *uv,
                src: *src,
                tex: *tex,
                color: *color,
            },
            $from::Texture {
                id,
                x,
                y,
                w,
                h,
                uv,
                src,
                tex,
                color,
            } => $to::Texture {
                id: id.clone(),
                x: *x,
                y: *y,
                w: *w,
                h: *h,
                uv: *uv,
                src: *src,
                tex: *tex,
                color: *color,
            },
            $from::Fill {
                x0,
                y0,
                x1,
                y1,
                color,
            // The API record's corners are sorted (vanilla `fill` sorts
            // them); enforce that here so an unsorted raw variant from
            // either side cannot cross the boundary unsorted. Unlike
            // `FillGradient`, `Fill` has no inversion semantics to keep.
            } => $to::Fill {
                x0: (*x0).min(*x1),
                y0: (*y0).min(*y1),
                x1: (*x0).max(*x1),
                y1: (*y0).max(*y1),
                color: *color,
            },
            $from::FillGradient {
                x0,
                y0,
                x1,
                y1,
                top,
                bottom,
            } => $to::FillGradient {
                x0: *x0,
                y0: *y0,
                x1: *x1,
                y1: *y1,
                top: *top,
                bottom: *bottom,
            },
            $from::Text {
                text,
                x,
                y,
                color,
                shadow,
            } => $to::Text {
                text: text.$convert($($args),*)?,
                x: *x,
                y: *y,
                color: *color,
                shadow: *shadow,
            },
            $from::Item {
                slot,
                x,
                y,
                seed,
                scale,
                pivot,
            } => $to::Item {
                slot: *slot,
                x: *x,
                y: *y,
                seed: *seed,
                scale: *scale,
                pivot: *pivot,
            },
            $from::Push(ops) => $to::Push(ops.clone()),
            $from::Pop => $to::Pop,
            $from::Triangles(tris) => $to::Triangles(tris.clone()),
        }
    };
}

impl TryIntoApi for horizon_client::hud_layout::GuiDraw {
    type Api = mod_api::client::hud_layout::GuiDraw;
    type Error = mod_api::text::TextFormError;
    fn try_into_api(&self) -> Result<Self::Api, Self::Error> {
        use horizon_client::hud_layout::GuiDraw as Engine;
        use mod_api::client::hud_layout::GuiDraw as Api;
        Ok(gui_draw_value!(self, Engine, Api, try_into_api()))
    }
}
impl<C: ?Sized> TryIntoEngine<C> for mod_api::client::hud_layout::GuiDraw {
    type Engine = horizon_client::hud_layout::GuiDraw;
    type Error = mod_api::text::TextFormError;
    fn try_into_engine(&self, _: &C) -> Result<Self::Engine, Self::Error> {
        use horizon_client::hud_layout::GuiDraw as Engine;
        use mod_api::client::hud_layout::GuiDraw as Api;
        Ok(gui_draw_value!(self, Api, Engine, try_into_engine(&())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use horizon_client::hud_layout::GuiDraw as Engine;
    use mod_api::client::hud_layout::GuiDraw as Api;

    #[test]
    fn fill_corners_are_sorted_crossing_the_boundary_both_ways() {
        let engine = Engine::Fill {
            x0: 30,
            y0: 40,
            x1: 10,
            y1: 5,
            color: 0xFF11_2233,
        };
        let api = engine.try_into_api().unwrap();
        assert_eq!(
            api,
            Api::Fill {
                x0: 10,
                y0: 5,
                x1: 30,
                y1: 40,
                color: 0xFF11_2233,
            }
        );
        // Already-sorted corners cross back unchanged.
        assert_eq!(
            api.try_into_engine(&()).unwrap(),
            Engine::Fill {
                x0: 10,
                y0: 5,
                x1: 30,
                y1: 40,
                color: 0xFF11_2233,
            }
        );
        // FillGradient inversion is meaningful and must not be sorted away.
        let gradient = Api::FillGradient {
            x0: 30,
            y0: 40,
            x1: 10,
            y1: 5,
            top: 1,
            bottom: 2,
        };
        assert_eq!(
            gradient.try_into_engine(&()).unwrap(),
            Engine::FillGradient {
                x0: 30,
                y0: 40,
                x1: 10,
                y1: 5,
                top: 1,
                bottom: 2,
            }
        );
    }
}
