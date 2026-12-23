//! Client-side API records: `mod_api::client::hud_layout` and
//! `mod_api::client::particles`. Copied from Horizon
//! `horizon-mod-vocab/src/client/hud_layout.rs` + `client/particles.rs`
//! with Wire derives removed. Records only — a Bedrock server draws no HUD
//! and spawns no client particles through these; they exist so vendored
//! conversions compile and round-trip.

pub mod hud_layout {
    use crate::text::{Text, TextFormError};
    use crate::Identifier;
    use std::borrow::Cow;

    /// A `Matrix3x2fStack` operation applied to a copy of the current pose.
    #[derive(Clone, Copy, Debug, PartialEq)]
    // exhaustive: a closed set the game matches without a wildcard
    pub enum PoseOp {
        Translate(f32, f32),
        Scale(f32, f32),
        /// `Matrix3x2fStack.rotate(angle)`: radians, a positive angle turning +x toward +y
        /// (clockwise on the screen, whose y grows downward).
        Rotate(f32),
    }
    /// The render pipeline of a texture blit.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    // exhaustive: a closed set the game matches without a wildcard
    pub enum Blend {
        /// `GUI_TEXTURED`.
        Textured,
        /// `VIGNETTE`: `dst * (1 - src)`.
        Vignette,
        /// `GUI_NAUSEA_OVERLAY`: additive.
        Nausea,
        /// `CROSSHAIR`: `BlendFunction.INVERT`, the colour under it inverted.
        Crosshair,
    }
    impl Blend {
        pub fn pipeline(self) -> &'static str {
            match self {
                Blend::Textured => "pipeline/gui_textured",
                Blend::Vignette => "pipeline/vignette",
                Blend::Nausea => "pipeline/gui_nausea_overlay",
                Blend::Crosshair => "pipeline/crosshair",
            }
        }
    }
    /// One corner of a coloured GUI triangle: a position in GUI pixels and a straight-alpha ARGB
    /// colour (`0xAARRGGBB`).
    #[derive(Clone, Copy, Debug, Default, PartialEq)]
    // exhaustive: plain value of two public fields
    pub struct GuiVertex {
        /// Corner position `[x, y]` in GUI pixels.
        pub pos: [f32; 2],
        /// Corner colour as straight-alpha ARGB (`0xAARRGGBB`).
        pub argb: u32,
    }
    /// One `GuiGraphicsExtractor` call.
    /// Text deeper than 512 nodes refuses the whole command buffer at the game boundary.
    #[derive(Clone, Debug, PartialEq)]
    // exhaustive: a closed set the game matches without a wildcard
    pub enum GuiDraw {
        /// `blitSprite(pipeline, sprite, x, y, w, h, color)`; `region` =
        /// (spriteW, spriteH, u, v) for the partial overload.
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
        /// `blitSprite(pipeline, TextureAtlasSprite, ...)` with a block atlas
        /// sprite (the nether portal overlay).
        AtlasSprite {
            sprite: Cow<'static, str>,
            x: i32,
            y: i32,
            w: i32,
            h: i32,
            color: u32,
        },
        /// `blit(pipeline, texture, x, y, u, v, w, h, srcW, srcH, texW, texH,
        /// color)`; `texture` is the path under `textures/` without `.png`.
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
        /// `blit(RenderPipelines.GUI_TEXTURED, id, x, y, uv[0], uv[1], w, h, src[0], src[1], tex[0], tex[1], color)`
        /// for a standalone texture outside the GUI atlas. `id` is the exact resource path
        /// (`assets/<namespace>/<path>`) from the active resource stack, never rewritten;
        /// a missing or undecodable image draws vanilla's missing texture in place.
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
        /// `fill(x0, y0, x1, y1, color)` with the corners sorted.
        Fill {
            x0: i32,
            y0: i32,
            x1: i32,
            y1: i32,
            color: u32,
        },
        /// `fillGradient(x0, y0, x1, y1, top, bottom)`: ARGB `top` along the `y0` edge
        /// blending to `bottom` along the `y1` edge, in the current pose and clip.
        /// Zero area or inversion on exactly one axis draws nothing. With both axes inverted,
        /// bounds are sorted and colours flipped: `top` stays on `y0`, now the lower edge.
        FillGradient {
            x0: i32,
            y0: i32,
            x1: i32,
            y1: i32,
            top: u32,
            bottom: u32,
        },
        /// `text(font, text, x, y, argb, dropShadow)`.
        Text {
            text: Text,
            x: i32,
            y: i32,
            color: u32,
            shadow: bool,
        },
        /// `item(owner, stack, x, y, seed)` for a hotbar slot (0-8, 40 = off hand)
        /// under the pose's x/y scale about (cx, cy) (the pop squeeze).
        Item {
            slot: u32,
            x: i32,
            y: i32,
            seed: i32,
            scale: [f32; 2],
            pivot: [f32; 2],
        },
        /// `pose().pushMatrix()` followed by `ops`.
        Push(Vec<PoseOp>),
        /// `pose().popMatrix()`.
        Pop,
        /// Untextured triangles with a straight-alpha ARGB colour per corner, in the current pose
        /// and clip. Either winding draws. If any corner is non-finite (before or after the pose),
        /// nothing from this command is drawn.
        Triangles(Vec<[GuiVertex; 3]>),
    }

    /// Why [`DrawContext::gui_paint_checked`](crate::DrawContext::gui_paint_checked) refused a
    /// command buffer before applying any draw.
    #[derive(Clone, Debug, PartialEq, Eq)]
    #[non_exhaustive]
    pub enum GuiPaintError {
        /// A [`GuiDraw::Text`] failed text form validation.
        Text(TextFormError),
        /// A [`GuiDraw::Texture`] had a zero texture dimension (`tex[0] == 0` or `tex[1] == 0`)
        /// or a non-finite `uv` coordinate, so its UVs would not be finite.
        TextureSize,
    }
    impl std::fmt::Display for GuiPaintError {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            match self {
                Self::Text(err) => err.fmt(f),
                Self::TextureSize => {
                    f.write_str("texture draw has a zero texture size or non-finite UV")
                }
            }
        }
    }
    impl std::error::Error for GuiPaintError {
        fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
            match self {
                Self::Text(err) => Some(err),
                Self::TextureSize => None,
            }
        }
    }
    impl From<TextFormError> for GuiPaintError {
        fn from(err: TextFormError) -> Self {
            Self::Text(err)
        }
    }
}

pub mod particles {
    use crate::crafting::FireworkShape;
    use crate::ParticleKey;

    /// The listener of a vibration signal (`VibrationParticleOption`), independent
    /// of its resolved rendering destination and of the network protocol.
    #[derive(Clone, Debug, PartialEq)]
    #[non_exhaustive]
    pub enum PositionSource {
        /// A block listener, addressed by its block coordinates (not its centre).
        Block([i32; 3]),
        /// An entity listener, addressed by its network id and an offset above its feet.
        Entity {
            /// The entity's network id, preserved as the protocol's signed value.
            id: i32,
            /// The vertical offset from the entity's feet, in blocks.
            y_offset: f32,
        },
    }

    /// `ParticleOptions` with the parameters of the option classes used here.
    #[derive(Clone, Debug, PartialEq)]
    // exhaustive: the game builds it with a literal; mods use the constructors
    pub struct ParticleOptions {
        /// Provider identity issued by `Registrar::particle_key`, never an engine enum.
        pub ty: ParticleKey,
        /// `BlockParticleOption`: the block's particle sprite and terrain tint.
        pub block: Option<(String, u32)>,
        /// RGB(A) for dust, spells, entity effects and tinted leaves.
        pub color: [f32; 4],
        /// `DustParticleOptions.scale`, `PowerParticleOption.power`, `SpellParticleOption.power`,
        /// `SculkChargeParticleOptions.roll`, `ShriekParticleOption.delay`.
        pub scale: f32,
        /// `DustColorTransitionOptions.toColor` (`color` is the from colour).
        pub to_color: [f32; 3],
        /// `TrailParticleOption`: the point it flies to and how many ticks it takes.
        pub trail: Option<([f64; 3], i32)>,
        /// `ItemParticleOption`: the particle sprite of each layer of the item's
        /// model as resolved for the ground.
        pub item: Option<Vec<String>>,
        /// Stack sent by `ServerLevel.sendParticles`; clients resolve its ground model at seed 0.
        /// Invalid, unknown or oversized stacks cause the send to return false.
        pub item_stack: Option<crate::ItemStack>,
        /// `GeyserParticleOptions.waterBlocks` and `GeyserBaseParticleOptions`'
        /// `waterBlocks` and `burstImpulseBase` (0 where the type has none).
        pub geyser: Option<(i32, f32)>,
        /// `VibrationParticleOption`: the listener's position source, the resolved
        /// point the signal flies to and its arrival time in ticks. The source is
        /// sent to clients; the resolved point is used for local rendering
        /// (`ParticleEngine::vibration` is the same particle).
        pub vibration: Option<(PositionSource, [f64; 3], i32)>,
        /// Older entity-effect providers use velocity as RGB; true is ambient.
        pub legacy_entity_effect: Option<bool>,
        /// Older trails choose their lifetime in the provider rather than on the wire.
        pub legacy_trail_lifetime: bool,
    }
    /// The dust constructors' scale clamp, `0.01..=4.0` as vanilla's.
    /// `f32::clamp` passes NaN through unchanged, so a NaN scale would
    /// escape that range and the whole option would later be refused as
    /// non-finite at the conversion boundary; fall back to `simple`'s
    /// default scale instead, keeping the result finite and in range.
    fn clamped_dust_scale(scale: f32) -> f32 {
        if scale.is_nan() {
            1.0
        } else {
            scale.clamp(0.01, 4.0)
        }
    }
    /// A scalar constructor argument with a neutral default: a
    /// non-finite value would make the whole option be refused as
    /// non-finite at the conversion boundary, so fall back to the
    /// default instead; finite values pass through unchanged.
    fn finite_or(value: f32, fallback: f32) -> f32 {
        if value.is_finite() {
            value
        } else {
            fallback
        }
    }

    impl ParticleOptions {
        /// Construct an option for a retained vanilla or custom sprite-provider key.
        pub fn simple(ty: ParticleKey) -> Self {
            Self {
                ty,
                legacy_entity_effect: None,
                legacy_trail_lifetime: false,
                block: None,
                color: [1.0; 4],
                scale: 1.0,
                to_color: [1.0, 0.0, 0.0],
                trail: None,
                item: None,
                item_stack: None,
                geyser: None,
                vibration: None,
            }
        }
        /// `GeyserParticleOptions(type, waterBlocks)`.
        pub fn geyser(ty: ParticleKey, water_blocks: i32) -> Self {
            Self {
                geyser: Some((water_blocks, 0.0)),
                ..Self::simple(ty)
            }
        }
        /// `GeyserBaseParticleOptions(type, waterBlocks, burstImpulseBase)`.
        pub fn geyser_base(ty: ParticleKey, water_blocks: i32, burst_impulse_base: f32) -> Self {
            Self {
                // 0.0 is `geyser`'s impulse for a type that has none.
                geyser: Some((water_blocks, finite_or(burst_impulse_base, 0.0))),
                ..Self::simple(ty)
            }
        }
        /// `VibrationParticleOption(destination, arrivalInTicks)`: the listener's
        /// position source and the resolved point this engine flies the signal to.
        pub fn vibration(ty: ParticleKey, source: PositionSource, dest: [f64; 3], ticks: i32) -> Self {
            Self {
                vibration: Some((source, dest, ticks)),
                ..Self::simple(ty)
            }
        }
        /// `ItemParticleOption`: the stack's layer particle sprites (`BreakingItemParticle`).
        pub fn item(ty: ParticleKey, layers: Vec<String>) -> Self {
            Self {
                item: Some(layers),
                ..Self::simple(ty)
            }
        }
        /// `DustColorTransitionOptions`.
        pub fn dust_transition(ty: ParticleKey, from: [f32; 3], to: [f32; 3], scale: f32) -> Self {
            Self {
                color: [from[0], from[1], from[2], 1.0],
                to_color: to,
                scale: clamped_dust_scale(scale),
                ..Self::simple(ty)
            }
        }
        /// `DustColorTransitionOptions.SCULK_TO_REDSTONE`.
        pub fn sculk_to_redstone(ty: ParticleKey) -> Self {
            let rgb = |c: u32| {
                [
                    ((c >> 16) & 255) as f32 / 255.0,
                    ((c >> 8) & 255) as f32 / 255.0,
                    (c & 255) as f32 / 255.0,
                ]
            };
            Self::dust_transition(ty, rgb(3_790_560), rgb(16_711_680), 1.0)
        }
        /// `SculkChargeParticleOptions(roll)`.
        pub fn sculk_charge(ty: ParticleKey, roll: f32) -> Self {
            Self {
                // The only `scale` constructor that could yield a
                // non-finite scale (the dust ones clamp, `shriek`
                // converts an `i32`); a non-finite roll falls back to
                // unrotated instead of dooming the whole option.
                scale: finite_or(roll, 0.0),
                ..Self::simple(ty)
            }
        }
        /// `ShriekParticleOption(delay)`.
        pub fn shriek(ty: ParticleKey, delay: i32) -> Self {
            Self {
                scale: delay as f32,
                ..Self::simple(ty)
            }
        }
        /// `TrailParticleOption(target, color, duration)`.
        pub fn trail(ty: ParticleKey, target: [f64; 3], rgb: u32, duration: i32) -> Self {
            Self {
                color: [
                    ((rgb >> 16) & 255) as f32 / 255.0,
                    ((rgb >> 8) & 255) as f32 / 255.0,
                    (rgb & 255) as f32 / 255.0,
                    1.0,
                ],
                trail: Some((target, duration)),
                ..Self::simple(ty)
            }
        }
        pub fn block(ty: ParticleKey, sprite: String, tint: u32) -> Self {
            Self {
                block: Some((sprite, tint)),
                ..Self::simple(ty)
            }
        }
        /// `DustParticleOptions(color, scale)`.
        pub fn dust(ty: ParticleKey, rgb: [f32; 3], scale: f32) -> Self {
            Self {
                color: [rgb[0], rgb[1], rgb[2], 1.0],
                scale: clamped_dust_scale(scale),
                ..Self::simple(ty)
            }
        }
        pub fn colored(ty: ParticleKey, rgba: [f32; 4]) -> Self {
            Self {
                color: rgba,
                ..Self::simple(ty)
            }
        }
    }

    /// One explosion of a [`FireworksRequest`] (a firework star's `FireworkExplosion`): the
    /// pattern its sparks fly out in and how they look.
    #[derive(Clone, Debug, Default, PartialEq)]
    // exhaustive: mods build it with a literal, as a firework star's components spell it
    pub struct FireworkExplosion {
        /// The pattern the sparks fly out in.
        pub shape: FireworkShape,
        /// The sparks' colours as `0xRRGGBB`, one picked at random for each spark; none draws
        /// black sparks, as vanilla's (`DyeColor.BLACK.getFireworkColor`).
        pub colors: Vec<u32>,
        /// The colours the sparks fade to as `0xRRGGBB`, one picked at random for each spark;
        /// none keeps their colour.
        pub fade_colors: Vec<u32>,
        /// Each spark leaves a trail of smaller sparks (`hasTrail`).
        pub trail: bool,
        /// The sparks flicker, and a crackle follows the burst (`hasTwinkle`).
        pub twinkle: bool,
    }

    /// A firework's explosions drawn in this client's world, for
    /// [`crate::ClientHost::create_fireworks`] (`ClientLevel.createFireworks`): the picture and
    /// the sound of a rocket bursting, with no rocket.
    #[derive(Clone, Debug, Default, PartialEq)]
    // exhaustive: mods build it with a literal
    pub struct FireworksRequest {
        /// Where it bursts, in blocks.
        pub at: [f64; 3],
        /// The rocket's velocity in blocks per tick, which the sparks carry.
        pub velocity: [f64; 3],
        /// The explosions, one every other tick in this order; none puffs a little smoke, as a
        /// rocket without stars does. At most 256, as vanilla's fireworks component.
        pub explosions: Vec<FireworkExplosion>,
        /// The blast, and the crackle of a twinkling explosion, play; false bursts silently, as a
        /// silent rocket does (`!FireworkRocketEntity.isSilent()`).
        pub audible: bool,
    }

    #[cfg(test)]
    mod tests {
        use super::ParticleOptions;

        #[test]
        fn dust_constructors_never_yield_a_non_finite_or_out_of_range_scale() {
            let ty = crate::__private::particle_vanilla_key(0).expect("vanilla key");
            // NaN used to pass straight through `f32::clamp`, escaping
            // the 0.01..=4.0 range and failing the conversion boundary's
            // finiteness check; it now falls back to the default scale.
            assert_eq!(ParticleOptions::dust(ty, [0.0; 3], f32::NAN).scale, 1.0);
            assert_eq!(
                ParticleOptions::dust_transition(ty, [0.0; 3], [1.0; 3], f32::NAN).scale,
                1.0
            );
            // The clamp itself is unchanged for ordered inputs,
            // infinities included.
            assert_eq!(ParticleOptions::dust(ty, [0.0; 3], 0.0).scale, 0.01);
            assert_eq!(ParticleOptions::dust(ty, [0.0; 3], 99.0).scale, 4.0);
            assert_eq!(
                ParticleOptions::dust(ty, [0.0; 3], f32::INFINITY).scale,
                4.0
            );
            assert_eq!(
                ParticleOptions::dust(ty, [0.0; 3], f32::NEG_INFINITY).scale,
                0.01
            );
            assert_eq!(ParticleOptions::dust(ty, [0.0; 3], 2.5).scale, 2.5);
        }

        #[test]
        fn scalar_constructors_never_yield_a_non_finite_value() {
            let ty = crate::__private::particle_vanilla_key(0).expect("vanilla key");
            // `sculk_charge` used to store the roll raw, so a NaN or
            // infinite roll produced the only non-finite `scale` any
            // constructor can make, and the conversion boundary then
            // refused the whole option; it now falls back to
            // unrotated. Finite rolls pass through unchanged.
            for roll in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
                assert_eq!(ParticleOptions::sculk_charge(ty, roll).scale, 0.0);
            }
            assert_eq!(ParticleOptions::sculk_charge(ty, -1.5).scale, -1.5);
            assert_eq!(
                ParticleOptions::sculk_charge(ty, std::f32::consts::TAU).scale,
                std::f32::consts::TAU
            );
            // Same for `geyser_base`'s burst impulse, whose neutral
            // default is the 0.0 `geyser` stores.
            for impulse in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
                assert_eq!(
                    ParticleOptions::geyser_base(ty, 3, impulse).geyser,
                    Some((3, 0.0))
                );
            }
            assert_eq!(
                ParticleOptions::geyser_base(ty, 3, 0.25).geyser,
                Some((3, 0.25))
            );
            assert_eq!(ParticleOptions::geyser(ty, 3).geyser, Some((3, 0.0)));
        }
    }
}
