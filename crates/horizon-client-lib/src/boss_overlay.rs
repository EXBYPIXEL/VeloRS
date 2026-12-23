//! Engine boss-bar record (`horizon_client::boss_overlay::ModBar`),
//! mirroring `mod_api::ClientBossBar` with the engine text type.
//! No boss overlay is drawn in a Bedrock server.
use horizon_client_core::text::Text;
use mod_api::{BossBarColor, BossBarOverlay};

/// One boss bar as the engine holds it.
#[derive(Clone, Debug, PartialEq)]
pub struct ModBar {
    pub uuid: u128,
    pub name: Text,
    /// The fill drawn, 0 to 1 (as `mod_api::ClientBossBar::progress`
    /// documents it). Build through [`ModBar::new`] and change through
    /// [`ModBar::set_progress`] so the range holds; a raw struct
    /// literal can still store an out-of-range value.
    pub progress: f32,
    pub color: BossBarColor,
    pub overlay: BossBarOverlay,
    pub darken_screen: bool,
    pub play_boss_music: bool,
    pub create_world_fog: bool,
}

impl ModBar {
    /// A bar with `progress` clamped to the drawn fill's 0-to-1 range,
    /// as vanilla's `BossEvent.setProgress` clamps with `Mth.clamp`:
    /// values past either end (infinities included) land on that end,
    /// and NaN passes through, as `Mth.clamp` leaves it.
    #[allow(clippy::too_many_arguments)]
    #[inline]
    pub fn new(
        uuid: u128,
        name: Text,
        progress: f32,
        color: BossBarColor,
        overlay: BossBarOverlay,
        darken_screen: bool,
        play_boss_music: bool,
        create_world_fog: bool,
    ) -> Self {
        Self {
            uuid,
            name,
            progress: progress.clamp(0.0, 1.0),
            color,
            overlay,
            darken_screen,
            play_boss_music,
            create_world_fog,
        }
    }

    /// Sets the fill, clamped to 0 to 1 as in [`ModBar::new`].
    #[inline]
    pub fn set_progress(&mut self, progress: f32) {
        self.progress = progress.clamp(0.0, 1.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bar(progress: f32) -> ModBar {
        ModBar::new(
            7,
            Text::literal("Ender Dragon"),
            progress,
            BossBarColor::Purple,
            BossBarOverlay::Progress,
            false,
            false,
            false,
        )
    }

    /// An out-of-range fill used to be stored verbatim and copied
    /// field-for-field into `ClientBossBar`, whose progress is the
    /// 0-to-1 fill drawn; construction and update now clamp it.
    #[test]
    fn progress_is_clamped_to_the_drawn_fill() {
        assert_eq!(bar(0.25).progress, 0.25);
        assert_eq!(bar(1.5).progress, 1.0);
        assert_eq!(bar(-0.5).progress, 0.0);
        assert_eq!(bar(f32::INFINITY).progress, 1.0);
        assert_eq!(bar(f32::NEG_INFINITY).progress, 0.0);
        // `Mth.clamp` leaves NaN alone, and so does this.
        assert!(bar(f32::NAN).progress.is_nan());

        let mut bar = bar(0.25);
        bar.set_progress(2.0);
        assert_eq!(bar.progress, 1.0);
        bar.set_progress(-1.0);
        assert_eq!(bar.progress, 0.0);
    }

    /// The clamp is `Mth.clamp` (`value < min ? min : Math.min(value,
    /// max)`), not a Rust `f32::max`/`min` pair, which would drop a
    /// NaN fill to 0: the exact ends pass through, `-0.0` keeps its
    /// sign (`Math.min(-0.0, 1)` is `-0.0`), and `set_progress`
    /// treats NaN and the infinities as construction does.
    #[test]
    fn clamp_matches_mth_clamp_at_the_edges() {
        assert_eq!(bar(0.0).progress.to_bits(), 0.0f32.to_bits());
        assert_eq!(bar(1.0).progress, 1.0);
        assert_eq!(bar(-0.0).progress.to_bits(), (-0.0f32).to_bits());

        let mut bar = bar(0.25);
        bar.set_progress(f32::INFINITY);
        assert_eq!(bar.progress, 1.0);
        bar.set_progress(f32::NEG_INFINITY);
        assert_eq!(bar.progress, 0.0);
        bar.set_progress(f32::NAN);
        assert!(bar.progress.is_nan());
        bar.set_progress(-0.0);
        assert_eq!(bar.progress.to_bits(), (-0.0f32).to_bits());
    }
}
